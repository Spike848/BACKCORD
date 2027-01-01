//! The open channel: its loaded messages, sends waiting for Discord, and
//! the messages as the timeline last showed them.

use backcord_discord::{
    api::{Lost, Refused, Span, Stalled},
    marked::MarkedServer,
    ready::Deletes,
};

use std::{ops::Bound, sync::Mutex};

use futures_util::FutureExt;

use crate::chat::SendOptions;

use super::{
    channels::SharedPreviews,
    own_pictures::{Own, OwnPictures},
    render::{
        chat_card, chat_embed, chat_poll, chat_voice, custom_emoji, in_view_first,
        notice as notice_line, rendered, reply_snippet, sent_id, used_command,
    },
    waiting::{self, Sends, Waiting},
    *,
};

/// How long after joining a server Discord marks a member as new.
const NEW_MEMBER_MS: u64 = 7 * 24 * 60 * 60 * 1000;

/// Discord's flag of a message sent without a notification.
const SILENT: u64 = 1 << 12;

/// The large previews nearly in that go on downloading after their rows
/// left the view, each holding one of the previews' eight turns.
const FINISHING: usize = 2;

/// A preview on its way.
pub(super) struct Fetch {
    pub(super) task: tokio::task::AbortHandle,
    /// It's a large one, more than half in.
    pub(super) most_in: Arc<std::sync::atomic::AtomicBool>,
    /// Its first frame, once that came, to show again if its row comes back
    /// before the whole is in.
    pub(super) frame: Option<Arc<Picture>>,
}

/// What a command's option was given, a person or a role by its name. An
/// option that takes either says only its id, as a person's (`<@id>`).
fn option_named(
    value: String,
    person: impl Fn(&str) -> Option<String>,
    role: impl Fn(&str) -> Option<String>,
) -> String {
    let Some(id) = value
        .strip_prefix("<@")
        .and_then(|rest| rest.strip_suffix('>'))
    else {
        return value;
    };
    let name = match id.strip_prefix('&') {
        Some(id) => role(id),
        None => person(id).or_else(|| role(id)),
    };
    name.map_or(value.clone(), |name| format!("@{name}"))
}

/// How long the pointer rests on an image before it's fetched for the viewer.
const AHEAD_WAIT: std::time::Duration = std::time::Duration::from_millis(120);

/// The most an image to view downloads: a screenshot of a large display
/// comes without loss, and at twice the size on a sharp display.
const VIEW_DOWNLOAD_BYTES: usize = 40 * 1024 * 1024;

/// How long an image to view waits before its download goes once more.
const IMAGE_RETRY: std::time::Duration = std::time::Duration::from_secs(1);

/// Whether a download's failure may pass if it goes again: it stalled, or
/// no answer came, or the server failed (5xx); not a refusal (4xx), nor a
/// file too large.
fn passing(error: &anyhow::Error) -> bool {
    if error.is::<Stalled>() {
        return true;
    }
    match error.downcast_ref::<Refused>() {
        Some(Refused(status)) => status.is_server_error(),
        None => !error.is::<backcord_discord::api::TooLarge>(),
    }
}

pub(super) struct Pending {
    pub(super) nonce: String,
    pub(super) body: String,
    pub(super) reply: Option<String>,
    pub(super) options: SendOptions,
    /// Files sent with it.
    pub(super) files: Vec<PendingFile>,
    pub(super) failed: bool,
    /// Until when Send Queue holds it back, as Discord asked.
    pub(super) queued: Option<std::time::SystemTime>,
    /// It found no connection, and goes by itself once there's one.
    pub(super) offline: bool,
    /// Wakes its send from its wait when it's cancelled.
    pub(super) stop: Arc<tokio::sync::Notify>,
    /// Why it wasn't sent, as Discord said.
    pub(super) refused: Option<String>,
    /// How far its files went, while they go.
    pub(super) upload: Option<crate::chat::UploadStage>,
    /// Its turn to go, as `OpenChannel::turn` counts them.
    pub(super) ticket: u64,
}

impl Pending {
    /// Whether Edit may take it back in the composer: it's text alone, and
    /// nothing else hangs on it going.
    fn editable(&self) -> bool {
        let SendOptions {
            tts,
            report,
            replaces,
            ..
        } = self.options;
        self.files.is_empty() && !tts && report.is_none() && replaces.is_none()
    }

    /// Encrypts one written before its chat's password was set, to be sent
    /// again, or says why it can't go: in the clear it never does. `limit`
    /// is the longest message this account may send, in characters.
    pub(super) fn seal(&mut self, room: &str, limit: usize) -> Result<(), &'static str> {
        // A GIF picked goes as its public link.
        if self.options.gif
            || self.body.trim().is_empty()
            || backcord_discord::secret::is_sealed(&self.body)
        {
            return Ok(());
        }
        if let Some(why) = crate::security::unsealed_refusal(room, &self.body) {
            return Err(why);
        }
        let Some(sealing) = crate::security::Sealing::of(room) else {
            return Ok(());
        };
        let sealed = sealing.seal(&self.body);
        if sealed.chars().count() > limit {
            return Err(crate::security::SEALED_TOO_LONG);
        }
        self.body = sealed;
        Ok(())
    }

    /// What it says, or its first file's name.
    fn said(&self) -> &str {
        match (self.body.as_str(), self.files.first()) {
            ("", Some(file)) => &file.name,
            (body, _) => body,
        }
    }
}

pub(super) struct PendingFile {
    pub(super) path: PathBuf,
    pub(super) name: String,
    pub(super) size: u64,
    pub(super) spoiler: bool,
    /// Its description (alt text).
    pub(super) description: Option<String>,
    pub(super) voice: Option<crate::chat::VoiceClip>,
}

/// Messages loaded with no gap between them, and what's known of what's
/// before them.
#[derive(Default)]
pub(super) struct Run {
    /// By snowflake, oldest first.
    pub(super) messages: BTreeMap<u64, Message>,
    /// The channel's first message is loaded.
    pub(super) complete: bool,
    /// The oldest message Discord sent that BACKCORD doesn't show, such as a
    /// boost, when it's older than every loaded message, so earlier history
    /// loads from before it.
    hidden: Option<u64>,
}

impl Run {
    /// About what its messages take, and how many there are: a few, evenly
    /// apart, say what the others weigh, as it's asked on the thread new
    /// messages come through.
    pub(super) fn held(&self) -> (u64, usize) {
        /// The messages weighed of each run.
        const SAMPLE: usize = 10;
        let count = self.messages.len();
        let step = count.div_ceil(SAMPLE).max(1);
        let (bytes, weighed) = self
            .messages
            .values()
            .step_by(step)
            .fold((0, 0u64), |(bytes, weighed), message| {
                (bytes + crate::held::weigh(message), weighed + 1)
            });
        (bytes * count as u64 / weighed.max(1), count)
    }

    /// The oldest message Discord sent, shown or not; earlier history is
    /// before it.
    fn earliest(&self) -> Option<u64> {
        let oldest = self.messages.keys().next().copied();
        self.hidden.into_iter().chain(oldest).min()
    }

    /// Notes where a page that went in started, when that's before every
    /// message, and that it reached the channel's first message when it's
    /// short. Counting only the messages shown would stop at the first page
    /// with a boost.
    fn started(&mut self, page: &Page) {
        if !page.full {
            self.complete = true;
        }
        if let Some(oldest) = page.oldest
            && self
                .messages
                .keys()
                .next()
                .is_none_or(|&first| oldest < first)
        {
            self.hidden = Some(oldest);
        }
    }

    /// The newest message the latest page leaves a gap after: a full one
    /// that starts after all that's kept, or after one of `missed`, the
    /// newest known each time live events stopped. Those that came live
    /// since don't fill it.
    fn gap(&self, page: &Page, missed: &[u64]) -> Option<u64> {
        let since = page.oldest.filter(|_| page.full)?;
        let newest = self.messages.keys().next_back();
        let ends = missed.iter().chain(newest).copied();
        ends.filter(|&end| end < since).max()
    }

    /// Fits the latest page to what's kept: messages kept within its span
    /// that it lacks were deleted while the channel wasn't followed, and
    /// kept ones with a gap after them ([`Self::gap`]) go; returns whether
    /// there was one.
    fn fit(&mut self, page: &Page, missed: &[u64]) -> bool {
        let since = page.oldest.filter(|_| page.full).unwrap_or(0);
        let gap = self.gap(page, missed);
        if let Some(gap) = gap {
            *self = Self {
                messages: self.messages.split_off(&(gap + 1)),
                ..Self::default()
            };
        }
        let gap = gap.is_some();
        let Some(last) = page.messages.last() else {
            // A full page of messages BACKCORD doesn't show says nothing of
            // what's kept; a short one is the whole channel.
            if !page.full {
                self.messages.clear();
                self.hidden = None;
            }
            return gap;
        };
        let until = last.order();
        let listed: HashSet<u64> = page.messages.iter().map(Message::order).collect();
        // Discord's history never has an answer only this account sees, so
        // one stays until it's dismissed or the app closes; nor a deleted
        // one Message Logger keeps, which stays until dismissed too.
        self.messages.retain(|order, message| {
            *order < since
                || *order > until
                || listed.contains(order)
                || message.ephemeral
                || message.deleted
        });
        gap
    }

    /// Keeps only the newest `count`; the older ones load again.
    fn keep_newest(&mut self, count: usize) {
        while self.messages.len() > count {
            self.messages.pop_first();
            self.hidden = None;
            self.complete = false;
        }
    }
}

/// Messages an open channel keeps above the oldest in view, beside the
/// newest [`KEPT_MESSAGES`].
const KEPT_ABOVE_VIEW: usize = 50;
/// How many more messages than it keeps an open channel takes in before it
/// lets go of its oldest, so it doesn't each time one comes.
const LET_GO_AFTER: usize = 100;
/// The most messages a channel read far above its newest holds in one run:
/// past it, the newest wait beside a window of what's read
/// ([`OpenChannel::let_go_below_view`]).
const MOST_IN_A_RUN: usize = 600;
/// Messages a window of older messages keeps below the newest in view.
const KEPT_BELOW_VIEW: usize = 100;

/// Which page of a channel's history a load asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Load {
    /// The newest messages, which fit in with those kept.
    Latest,
    /// The same, asked for while still connecting, so new messages show
    /// without waiting for the account to load. Live events only follow
    /// once it's online, so [`Load::Latest`] is still due then.
    Early,
    /// Those before the oldest shown.
    Earlier,
    /// Those after the newest of a window of older messages.
    Later,
    /// Those around a snowflake, which show as a window in place of the rest.
    Around(u64),
}

/// How long after the latest page first failed it's asked for again, twice
/// as long each time, and the longest between two.
const LATEST_AGAIN: std::time::Duration = std::time::Duration::from_secs(1);
const LATEST_LONGEST: std::time::Duration = std::time::Duration::from_secs(60);
/// The latest page's failures before the channel says so, unless Discord
/// asks to wait longer than [`LATEST_QUIET`].
const LATEST_TRIES: u32 = 3;
const LATEST_QUIET: std::time::Duration = std::time::Duration::from_secs(10);

/// How long to wait before asking for the latest page again after `error`,
/// its `failed`th failure, `first` being the first wait: at least as long as
/// Discord asks. None for a lasting refusal, as of a channel it won't show.
pub(super) fn latest_again(
    error: &anyhow::Error,
    failed: u32,
    first: std::time::Duration,
) -> Option<std::time::Duration> {
    if backcord_discord::api::lasting_refusal(error) {
        return None;
    }
    let wait = first
        .saturating_mul(1 << failed.saturating_sub(1).min(16))
        .min(LATEST_LONGEST);
    let asked = backcord_discord::api::slow_down(error).unwrap_or_default();
    Some(wait.max(asked))
}

/// Asks for the latest page until it comes, Discord refuses it for good or
/// it's no longer `wanted`: live events follow from it alone, so what one
/// that failed would have brought stayed missing. `tell` gets the page, or
/// once why it keeps failing.
pub(super) async fn ask_latest<Asked>(
    first: std::time::Duration,
    ask: impl Fn() -> Asked,
    wanted: impl Fn() -> bool,
    tell: impl Fn(Result<Page, String>),
) where
    Asked: Future<Output = anyhow::Result<Page>>,
{
    let mut failed = 0;
    let mut told = false;
    loop {
        let error = match ask().await {
            Ok(page) => return tell(Ok(page)),
            Err(error) => error,
        };
        if !wanted() {
            return;
        }
        failed += 1;
        let Some(wait) = latest_again(&error, failed, first) else {
            if !told {
                tell(Err(error.to_string()));
            }
            return;
        };
        tracing::debug!(%error, failed, "the latest messages are asked for again");
        if !told && (failed >= LATEST_TRIES || wait > LATEST_QUIET) {
            told = true;
            tell(Err(error.to_string()));
        }
        tokio::time::sleep(wait).await;
        if !wanted() {
            return;
        }
    }
}

impl Load {
    /// Whether it asks for the newest messages.
    pub(super) fn newest(self) -> bool {
        matches!(self, Self::Latest | Self::Early)
    }
}

/// An image fetched at viewing size ahead of the viewer: by its message's
/// item and attachment, with its picture once decoded. One at a time, so it
/// costs at most one picture.
pub(super) struct Ahead {
    pub(super) item: String,
    pub(super) index: usize,
    pub(super) picture: Option<Arc<Picture>>,
    /// The viewer opened on it before it came, and gets it when it does.
    pub(super) wanted: Arc<std::sync::atomic::AtomicBool>,
    /// Has it start at once, rather than after [`AHEAD_WAIT`].
    pub(super) now: Arc<tokio::sync::Notify>,
    /// What fetches it, called off once the pointer is on another.
    pub(super) task: tokio::task::AbortHandle,
}

/// What came of asking Discord who wrote a forward's original.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForwardAuthor {
    /// The answer is on its way.
    Asked,
    By(String),
    /// Discord won't say: the channel is unreadable, or the message gone.
    Unsaid,
    /// No answer came, or Discord failed: it's asked again once the
    /// connection is back or the channel opens again.
    Failed,
}

pub struct OpenChannel {
    pub room: String,
    pub(super) guild: String,
    pub(super) channel: String,
    /// The channel whose member list shows here: a thread's channel, else
    /// this one.
    pub(super) members_of: String,
    /// The loaded messages the timeline shows: the channel's newest, which
    /// live messages join, or while [`Self::latest`] keeps those, a window
    /// of older ones around a message jumped to.
    pub(super) shown: Run,
    /// The channel's newest messages while a window shows in their place.
    /// They follow live events, keeping as many as a closed channel does,
    /// and show again when the window reaches them or on returning to the
    /// present, without asking Discord again.
    pub(super) latest: Option<Run>,
    pub(super) pending: Vec<Pending>,
    /// Nonces of messages sent from here, which keep their row as they arrive.
    pub(super) sent: HashSet<String>,
    /// Messages deleted while the channel is open. A page asked for before
    /// Discord deleted one can still carry it, and mustn't bring it back.
    deleted: HashSet<u64>,
    /// This account's reactions on their way to Discord, by message and
    /// emoji: another click on one waits for it, as Discord's client does,
    /// so a burst of clicks can't race.
    reacting: Arc<Mutex<HashSet<(String, String)>>>,
    /// Sends go to Discord one after another, in the order they were
    /// made, so a long message's parts arrive in order: each takes the
    /// next ticket and waits for its turn.
    turn: Arc<tokio::sync::watch::Sender<u64>>,
    tickets: u64,
    /// A page of earlier history is on its way.
    pub(super) loading_earlier: bool,
    /// A page after the window is on its way.
    pub(super) loading_later: bool,
    /// The messages around one jumped to are on their way; until they come,
    /// the timeline doesn't change.
    pub(super) focusing: bool,
    /// Counts the times what shows was replaced, rather than added to, so a
    /// page asked for before is dropped when it comes.
    pub(super) generation: u64,
    /// A page of messages arrived, or was kept on disk, so there's something
    /// to show.
    pub(super) loaded: bool,
    /// Its first page is on its way, with nothing kept on disk to show
    /// meanwhile ([`Self::holds_back`]).
    pub(super) awaited: bool,
    /// Its newest messages are as Discord has them: the latest page came,
    /// and every live event since went in. Reopened while it is, it shows
    /// what it kept without asking again.
    pub(super) synced: bool,
    /// The newest message known each time live events stopped, until the
    /// latest page comes: what came between it and the next may be missing.
    missed: Vec<u64>,
    /// Held while the latest page is wanted: until the channel closes or
    /// it's asked for anew, which the one before then leaves to it.
    latest_wanted: Arc<()>,
    /// Its messages changed since they last went to disk.
    dirty: bool,
    pub(super) pictures: HashMap<String, Option<Arc<Picture>>>,
    pub(super) requested: HashSet<String>,
    /// The pictures of messages sent from here, from the person's own files.
    pub(super) own: OwnPictures,
    /// The previews on their way, to call off once out of view.
    pub(super) fetching: HashMap<String, Fetch>,
    visible: HashSet<u64>,
    /// The originals of replies on screen being looked up, each asked for
    /// once; true for one Discord didn't answer for, which waits for the
    /// connection to come back or the channel to open again. One that's answered leaves, as its replies then
    /// quote it, and a reply to it that comes later looks it up again.
    originals: HashMap<String, bool>,
    /// Who wrote the originals of forwards on screen, by the original's id,
    /// each asked for once.
    pub(super) sources: HashMap<String, ForwardAuthor>,
    pub(super) previews: SharedPreviews,
    /// The image fetched ahead for the viewer as the pointer came onto it.
    pub(super) ahead: Arc<Mutex<Option<Ahead>>>,
    /// The scale the loaded messages' previews are asked for at.
    scale: f64,
    /// Data Saver was on as it was last published, and what's on its way is
    /// fetched as that has it.
    pub(super) saving: bool,
    /// Shown messages as the timeline last showed them, by snowflake, so a
    /// change renders only the messages it changed. A message leaves when it
    /// changes, and all leave when what they were rendered with changes.
    pub(super) rendered: HashMap<u64, Arc<ChatMessage>>,
    rendered_with: Rendering,
    /// The topic last sent with [`Event::Topic`], and the version of the
    /// names it was rendered with when it mentions someone.
    pub(super) topic_sent: Option<(Option<Arc<str>>, u64)>,
    /// Tells how each message sent from here stands, so those waiting are
    /// kept.
    pub(super) sends: Sends,
    // Loading goes on after the channel closes, and dropping the set when
    // it leaves the recent channels cancels it. What the person did, such
    // as sending, finishes on its own.
    pub(super) tasks: JoinSet<()>,
}

impl OpenChannel {
    /// Opens a channel, or a thread `beside` the open channel, and starts
    /// loading its latest messages. What was kept on disk shows meanwhile,
    /// and the latest page fits in as it does for a channel kept in memory.
    pub(super) fn open(
        discord: &Discord,
        room: &str,
        beside: bool,
        done: &UnboundedSender<Done>,
        previews: SharedPreviews,
        sends: Sends,
    ) -> Option<Self> {
        let mut open = Self::kept(discord, room, previews, sends)?;
        if beside {
            discord.beside(&open.guild, Some(&open.channel));
        } else {
            discord.view(&open.guild, Some(&open.channel));
        }
        open.awaited = !open.loaded;
        open.load(discord, done, Load::Latest);
        Some(open)
    }

    /// Whether what it has isn't yet the conversation: with its first page
    /// on its way, a message that came live would show alone for a moment,
    /// and with none, the channel's start, as if nobody had written there.
    /// What's being sent shows at once.
    pub(super) fn holds_back(&self) -> bool {
        !self.loaded && self.pending.is_empty() && (self.awaited || self.shown.messages.is_empty())
    }

    /// A channel as it was kept on disk, not on screen.
    pub(super) fn kept(
        discord: &Discord,
        room: &str,
        previews: SharedPreviews,
        sends: Sends,
    ) -> Option<Self> {
        let mut open = Self::new(room)?;
        open.previews = previews;
        open.sends = sends;
        if let Some(parent) = discord
            .snapshots()
            .borrow()
            .servers
            .iter()
            .find(|server| server.id == open.guild)
            .and_then(|server| server.channel(&open.channel))
            .filter(|channel| channel.thread.is_some())
            .and_then(|thread| thread.parent.clone())
        {
            open.members_of = parent;
        }
        for message in backcord_discord::cache::messages(&open.channel) {
            open.shown.messages.insert(message.order(), message);
            open.loaded = true;
        }
        open.missed();
        Some(open)
    }

    pub(super) fn new(room: &str) -> Option<Self> {
        let (guild, channel) = discord::parse_room(room)?;
        Some(Self {
            room: room.to_owned(),
            guild: guild.to_owned(),
            channel: channel.to_owned(),
            members_of: channel.to_owned(),
            shown: Run::default(),
            latest: None,
            pending: Vec::new(),
            sent: HashSet::new(),
            deleted: HashSet::new(),
            reacting: Arc::default(),
            turn: Arc::new(tokio::sync::watch::Sender::new(0)),
            tickets: 0,
            loading_earlier: false,
            loading_later: false,
            focusing: false,
            generation: 0,
            loaded: false,
            awaited: false,
            synced: false,
            missed: Vec::new(),
            latest_wanted: Arc::default(),
            dirty: false,
            pictures: HashMap::new(),
            requested: HashSet::new(),
            own: OwnPictures::default(),
            fetching: HashMap::new(),
            visible: HashSet::new(),
            originals: HashMap::new(),
            sources: HashMap::new(),
            previews: SharedPreviews::default(),
            ahead: Arc::default(),
            scale: backcord_discord::message::picture_scale(),
            saving: false,
            rendered: HashMap::new(),
            rendered_with: Rendering::default(),
            topic_sent: None,
            sends: Sends::default(),
            tasks: JoinSet::new(),
        })
    }

    /// A window of older messages shows in place of the newest.
    pub fn detached(&self) -> bool {
        self.latest.is_some()
    }

    /// How the shown messages reach the channel's ends, for
    /// [`Event::HistoryLoaded`].
    pub(super) fn history(&self) -> History {
        History::Loaded {
            start: self.shown.complete,
            present: !self.detached(),
        }
    }

    /// Loads the latest page again, after missing live events.
    pub fn refresh(&mut self, discord: &Discord, done: &UnboundedSender<Done>) {
        self.load(discord, done, Load::Latest);
    }

    /// Its latest page is still to come, so messages newer than those it
    /// kept may be missing. Offline, what's kept is all there is for now.
    pub(super) fn latest_due(&self, discord: &Discord) -> bool {
        !self.synced && !matches!(discord.snapshots().borrow().status, Status::Offline(_))
    }

    /// Live events may have gone by without it: offline, or behind on
    /// them. It loads its latest page again when it next opens.
    pub(super) fn missed(&mut self) {
        self.synced = false;
        let run = self.latest.as_ref().unwrap_or(&self.shown);
        let newest = run.messages.keys().next_back().copied().unwrap_or(0);
        if self.missed.last() != Some(&newest) {
            self.missed.push(newest);
        }
    }

    /// The latest `page` leaves a gap after older messages being read: they
    /// become a window, as a jump's, rather than go from under the reader,
    /// and what was missed loads as it's read down to. Returns whether they
    /// did; following the newest message, the page takes their place. Only
    /// for the channel's own timeline: a thread beside it shows no windows.
    pub(super) fn keep_reading(&mut self, page: &Page) -> bool {
        if self.detached() || self.focusing {
            return false;
        }
        let messages = &self.shown.messages;
        let (Some(gap), Some((_, read))) = (self.shown.gap(page, &self.missed), self.in_view())
        else {
            return false;
        };
        let newest = messages.range(..=gap).next_back();
        // An earlier outage's gap among them would stay.
        let another = messages.first_key_value().is_some_and(|(first, _)| {
            let mut missed = self.missed.iter();
            missed.any(|end| end >= first && *end < gap)
        });
        if another || newest.is_none_or(|(newest, _)| read >= *newest) {
            return false;
        }
        self.latest = Some(Run {
            messages: self.shown.messages.split_off(&(gap + 1)),
            ..Run::default()
        });
        true
    }

    /// Loads the page before the oldest shown message, unless one is on
    /// its way already; `false` when the first message is loaded, so there
    /// is none.
    pub fn earlier(&mut self, discord: &Discord, done: &UnboundedSender<Done>) -> bool {
        if self.shown.complete {
            return false;
        }
        if !std::mem::replace(&mut self.loading_earlier, true) {
            self.load(discord, done, Load::Earlier);
        }
        true
    }

    /// Loads the page after the window's newest message, unless one is on
    /// its way already; `false` when no window shows, or it reached the
    /// newest messages kept, which then show with it.
    pub fn later(&mut self, discord: &Discord, done: &UnboundedSender<Done>) -> bool {
        self.join();
        if !self.detached() {
            return false;
        }
        if !std::mem::replace(&mut self.loading_later, true) {
            self.load(discord, done, Load::Later);
        }
        true
    }

    /// Asks for the messages around the snowflake `order`, which show in
    /// place of the rest once they come. Pages on their way are dropped.
    /// Returns `false` without asking when the newest messages showing
    /// reach back to it, as those kept on disk may when a channel opens
    /// with few unread: they're what shows around it.
    pub fn around(&mut self, discord: &Discord, done: &UnboundedSender<Done>, order: u64) -> bool {
        if self.reaches(order) {
            return false;
        }
        self.replaced();
        self.focusing = true;
        self.load(discord, done, Load::Around(order));
        true
    }

    /// Whether the newest messages show, from before `order` on.
    pub(super) fn reaches(&self, order: u64) -> bool {
        self.loaded
            && !self.detached()
            && !self.focusing
            && (self.shown.complete || self.earliest().is_some_and(|earliest| earliest <= order))
    }

    /// Shows the channel's newest messages again in place of a window, as
    /// they were kept. A window on its way is dropped.
    pub fn present(&mut self) {
        if let Some(latest) = self.latest.take() {
            self.shown = latest;
            self.replaced();
        } else if self.focusing {
            self.replaced();
        }
    }

    /// What shows is replaced: pages on their way are for what showed before.
    fn replaced(&mut self) {
        self.generation += 1;
        self.loading_earlier = false;
        self.loading_later = false;
        self.focusing = false;
    }

    /// The oldest message Discord sent that shows, or not; earlier history
    /// is before it.
    pub(super) fn earliest(&self) -> Option<u64> {
        self.shown.earliest()
    }

    fn load(&mut self, discord: &Discord, done: &UnboundedSender<Done>, load: Load) {
        let load = if load == Load::Latest {
            match discord.snapshots().borrow().status {
                Status::Online => Load::Latest,
                // As while starting from the saved account.
                Status::Connecting => Load::Early,
                // It loads once Discord is back, rather than failing now.
                Status::Offline(_) => return,
            }
        } else {
            load
        };
        let anchor = match load {
            Load::Latest | Load::Early => None,
            Load::Earlier => self.earliest(),
            Load::Later => self.shown.messages.keys().next_back().copied(),
            Load::Around(order) => Some(order),
        }
        .map(|order| order.to_string());
        let (discord, done) = (discord.clone(), done.clone());
        let (room, guild, channel) = (self.room.clone(), self.guild.clone(), self.channel.clone());
        let generation = self.generation;
        if load == Load::Latest {
            self.latest_wanted = Arc::default();
            let latest = Arc::downgrade(&self.latest_wanted);
            self.tasks.spawn(async move {
                ask_latest(
                    LATEST_AGAIN,
                    || discord.history(&guild, &channel, Span::Latest),
                    // Offline, it's asked for anew once back.
                    || {
                        latest.strong_count() > 0
                            && discord.snapshots().borrow().status == Status::Online
                    },
                    |result| {
                        let _ = done.send(Done::History {
                            room: room.clone(),
                            load,
                            generation,
                            result,
                        });
                    },
                )
                .await;
            });
            return;
        }
        self.tasks.spawn(async move {
            let span = match (load, anchor.as_deref()) {
                (Load::Earlier, Some(id)) => Span::Before(id),
                (Load::Later, Some(id)) => Span::After(id),
                (Load::Around(_), Some(id)) => Span::Around(id),
                _ => Span::Latest,
            };
            let result = discord
                .history(&guild, &channel, span)
                .await
                .map_err(|error| error.to_string());
            let _ = done.send(Done::History {
                room,
                load,
                generation,
                result,
            });
        });
    }

    /// Takes in a page that came. A window that reaches the newest messages
    /// kept joins them; one that grows past [`KEPT_MESSAGES`] with earlier
    /// pages lets go of its newest, below the rows on screen, which load
    /// again.
    pub fn loaded(&mut self, load: Load, page: Page) {
        self.loaded = true;
        self.awaited = false;
        self.dirty = true;
        match load {
            Load::Latest | Load::Early => {
                if load == Load::Latest {
                    self.synced = true;
                }
                let run = self.latest.as_mut().unwrap_or(&mut self.shown);
                let gap = run.fit(&page, &self.missed);
                if load == Load::Latest {
                    self.missed.clear();
                } else if let Some(last) = page.messages.last() {
                    // Live events follow only later.
                    self.missed = vec![last.order()];
                }
                // Only a page that's the whole channel says where it starts:
                // older messages kept stay before a full one.
                if !page.full {
                    run.complete = true;
                }
                let detached = self.latest.is_some();
                // An earlier page on its way is from before what went: it
                // would leave a gap nothing fills.
                if gap && !detached && self.loading_earlier && !self.focusing {
                    self.replaced();
                }
                for message in page.messages {
                    if detached {
                        self.insert_latest(message);
                    } else {
                        self.insert(message);
                    }
                }
                let run = self.latest.as_mut().unwrap_or(&mut self.shown);
                if let Some(oldest) = page.oldest
                    && run
                        .messages
                        .keys()
                        .next()
                        .is_none_or(|&first| oldest < first)
                {
                    run.hidden = Some(oldest);
                }
            }
            Load::Earlier => {
                self.loading_earlier = false;
                self.shown.started(&page);
                for message in page.messages {
                    self.insert(message);
                }
                // A later page on its way goes after the newest shown.
                if self.detached() && !self.loading_later {
                    self.let_go_after_view();
                }
            }
            Load::Later => {
                self.loading_later = false;
                for message in page.messages {
                    self.insert(message);
                }
                // A short page reaches the newest message.
                if !page.full {
                    self.attach();
                }
                self.let_go_before_view();
            }
            Load::Around(_) => {
                self.focusing = false;
                let shown = std::mem::take(&mut self.shown);
                if self.latest.is_none() {
                    self.latest = Some(shown);
                }
                self.shown.started(&Page {
                    messages: vec![],
                    ..page
                });
                for message in page.messages {
                    self.insert(message);
                }
                // It reaches the newest message, so it isn't a window: the
                // newest kept, and the latest page when it comes, join it.
                if page.newest {
                    self.attach();
                }
            }
        }
        self.join();
    }

    /// Once the window reaches the newest messages kept, they show with it.
    fn join(&mut self) {
        let reached = self.latest.as_ref().is_some_and(|latest| {
            match (
                self.shown.messages.keys().next_back(),
                latest.messages.keys().next(),
            ) {
                (Some(newest), Some(oldest)) => newest >= oldest,
                _ => false,
            }
        });
        if reached {
            self.attach();
        }
    }

    /// The window reaches the present: the newest messages kept join it,
    /// newer as they are for following live events.
    fn attach(&mut self) {
        if let Some(latest) = self.latest.take() {
            for (order, message) in latest.messages {
                self.rendered.remove(&order);
                self.shown.messages.insert(order, message);
            }
        }
    }

    /// Keeps recent message metadata when closing, of the channel's newest
    /// messages: a window goes. Decoded previews are owned by the shared
    /// byte-bounded cache.
    pub(super) fn shelve(&mut self) {
        // One that fails now isn't asked for again: opening does.
        self.latest_wanted = Arc::default();
        self.present();
        self.trim(KEPT_MESSAGES);
        self.pictures.clear();
        self.requested.clear();
        self.own.shelve();
        for (_, fetch) in self.fetching.drain() {
            fetch.task.abort();
        }
        self.visible.clear();
        self.originals.clear();
        self.sources
            .retain(|_, said| !matches!(said, ForwardAuthor::Failed));
        // The picture the pointer came onto last, at the viewer's size: each
        // of the channels kept would hold its own.
        if let Some(ahead) = self
            .ahead
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
        {
            ahead.task.abort();
        }
        // Rendered messages hold their previews; they render again on opening.
        self.rendered = HashMap::new();
    }

    /// Keeps only the newest `count`; the older ones load again.
    /// An earlier page on its way is dropped then: it's from before those
    /// that go, and would leave a gap nothing fills.
    pub(super) fn trim(&mut self, count: usize) {
        if self.latest.is_none() && self.shown.messages.len() > count {
            self.replaced();
        }
        self.latest
            .as_mut()
            .unwrap_or(&mut self.shown)
            .keep_newest(count);
    }

    /// Whether it changed since [`Self::take_changes`] was last asked.
    pub(super) fn unsaved(&self) -> bool {
        self.dirty
    }

    /// Its newest messages to keep on disk, once they've changed. An answer
    /// only this account sees is never kept: it lives as long as the app.
    pub(super) fn take_changes(&mut self) -> Option<(String, Vec<Message>)> {
        if !std::mem::take(&mut self.dirty) {
            return None;
        }
        let newest = &self.latest.as_ref().unwrap_or(&self.shown).messages;
        // Those before an outage, until the latest page fills what it
        // missed: read again, nothing would tell of the gap.
        let ends = newest.keys().next().zip(newest.keys().next_back());
        let until = ends.and_then(|(first, last)| {
            let missed = self.missed.iter().copied();
            missed.filter(|end| end >= first && end < last).min()
        });
        let newest = newest.range(..=until.unwrap_or(u64::MAX));
        let kept = || {
            let messages = newest.clone().map(|(_, message)| message);
            messages.filter(|message| !message.ephemeral)
        };
        let skip = kept()
            .count()
            .saturating_sub(backcord_discord::cache::CHANNEL_MESSAGES);
        Some((self.channel.clone(), kept().skip(skip).cloned().collect()))
    }

    /// Hides the ephemeral message `item` for good, as Discord's "Dismiss
    /// message" does, asking Discord nothing: there's no endpoint for it.
    /// Returns whether it was here to hide.
    pub fn dismiss(&mut self, item: &str) -> bool {
        let Some(order) = item
            .strip_prefix("d:")
            .and_then(|id| id.parse::<u64>().ok())
        else {
            return false;
        };
        if !self
            .message(order)
            .is_some_and(|message| message.ephemeral || message.deleted)
        {
            return false;
        }
        self.shown.messages.remove(&order);
        if let Some(latest) = &mut self.latest {
            latest.messages.remove(&order);
        }
        self.rendered.remove(&order);
        // An update the app sends after, as to a deferred answer, finds
        // nothing to change; this keeps a page from bringing it back.
        self.deleted.insert(order);
        true
    }

    /// Lets go of every deleted message Message Logger kept, shown or kept
    /// for later, as [`Self::dismiss`] does one; returns whether any went.
    pub fn dismiss_deleted(&mut self) -> bool {
        let gone: Vec<u64> = self
            .shown
            .messages
            .iter()
            .chain(self.latest.iter().flat_map(|latest| latest.messages.iter()))
            .filter(|(_, message)| message.deleted && !message.ephemeral)
            .map(|(order, _)| *order)
            .collect();
        for order in &gone {
            self.shown.messages.remove(order);
            if let Some(latest) = &mut self.latest {
                latest.messages.remove(order);
            }
            self.rendered.remove(order);
            self.deleted.insert(*order);
        }
        !gone.is_empty()
    }

    /// The messages deleted while the channel was followed that aren't shown
    /// marked so: its file may still have them until it's written again.
    pub(super) fn gone(&self) -> HashSet<u64> {
        let shown = |order: &u64| {
            self.shown.messages.contains_key(order)
                || self
                    .latest
                    .as_ref()
                    .is_some_and(|latest| latest.messages.contains_key(order))
        };
        self.deleted
            .iter()
            .copied()
            .filter(|order| !shown(order))
            .collect()
    }

    pub(super) fn insert(&mut self, mut message: Message) {
        if self.deleted.contains(&message.order()) {
            return;
        }
        self.dirty = true;
        self.own_arrived(&message);
        if let Some(nonce) = &message.nonce {
            self.arrived(nonce);
        }
        keep_history(self.shown.messages.get_mut(&message.order()), &mut message);
        self.rendered.remove(&message.order());
        self.shown.messages.insert(message.order(), message);
    }

    /// Discord has the message sent under `nonce`: one that showed as failed
    /// isn't kept to be sent again.
    fn arrived(&mut self, nonce: &str) {
        let sends = &self.sends;
        self.pending.retain(|pending| {
            let arrived = pending.nonce == nonce;
            if arrived && pending.failed {
                sends.done(nonce);
            }
            !arrived
        });
    }

    /// A message that may have been sent from here came: its pictures are the
    /// person's own files', here and wherever else they show.
    fn own_arrived(&mut self, message: &Message) {
        self.own.arrived(message);
        self.share_own(message);
    }

    fn share_own(&self, message: &Message) {
        for (at, attachment) in message.attachments.iter().enumerate() {
            if let Own::Whole(picture) = self.own.of(message, at)
                && let Some(url) = &attachment.preview_url
            {
                self.previews
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .insert(url.clone(), picture.clone());
            }
        }
    }

    /// The picture of a file sent from here was decoded, or can't be:
    /// whether it changed anything.
    pub(super) fn own_picture(
        &mut self,
        nonce: &str,
        at: usize,
        picture: Option<Arc<Picture>>,
    ) -> bool {
        if !self.own.came(nonce, at, picture) {
            return false;
        }
        // The message may have arrived meanwhile.
        let sent = |message: &&Message| message.nonce.as_deref() == Some(nonce);
        if let Some(message) = self.shown.messages.values().find(sent) {
            self.share_own(message);
            self.rendered.remove(&message.order());
        }
        true
    }

    /// Adds a message to the newest kept while a window shows.
    fn insert_latest(&mut self, mut message: Message) {
        if self.deleted.contains(&message.order()) {
            return;
        }
        self.own_arrived(&message);
        if let Some(nonce) = &message.nonce {
            self.arrived(nonce);
        }
        if let Some(latest) = &mut self.latest {
            self.dirty = true;
            keep_history(latest.messages.get_mut(&message.order()), &mut message);
            latest.messages.insert(message.order(), message);
        }
    }

    /// A loaded message, shown or kept.
    pub(super) fn message(&self, order: u64) -> Option<&Message> {
        self.shown
            .messages
            .get(&order)
            .or_else(|| self.latest.as_ref()?.messages.get(&order))
    }

    /// The loaded message a timeline item of Discord's is.
    /// Summon Henchmen's "react with all": the message `item`'s id and its
    /// reactions as Discord's API takes them, those given only as super
    /// reactions left out.
    pub(super) fn plain_reactions(&self, item: &str) -> Option<(String, Vec<String>)> {
        let message = self.sent_message(item)?;
        let emojis = message
            .reactions
            .iter()
            .filter(|reaction| reaction.count > 0)
            .map(|reaction| reaction.emoji.clone())
            .collect();
        Some((message.id.clone(), emojis))
    }

    pub(super) fn sent_message(&self, item: &str) -> Option<&Message> {
        sent_id(item).and_then(|id| self.message(id.parse().unwrap_or_default()))
    }

    /// A message's reaction by the key it shows with
    /// ([`super::render::reaction_key`]), or by its emoji in the API's form.
    fn reaction<'a>(&self, message: &'a Message, key: &str) -> Option<&'a DiscordReaction> {
        let named = message
            .reactions
            .iter()
            .find(|reaction| reaction.emoji == key);
        named.or_else(|| {
            // The emoji counted are those of the message as it's drawn.
            let (opened, _) = crate::security::opened_message(message, &self.channel);
            let drawn = opened.as_ref().unwrap_or(message);
            let shown = crate::fake_nitro::shown_message(drawn);
            let emoji = custom_emoji(shown.as_ref().unwrap_or(drawn));
            message
                .reactions
                .iter()
                .find(|reaction| super::render::reaction_key(reaction, &emoji) == key)
        })
    }

    /// Applies a gateway event; returns whether the shown messages changed.
    pub fn live(&mut self, event: &Live) -> bool {
        let mut unquoted = false;
        if let Live::Deleted { channel, id } = event
            && *channel == self.channel
        {
            self.deleted.insert(id.parse().unwrap_or_default());
            unquoted = self.stop_quoting(id);
        }
        // The newest kept behind a window follow it as a closed channel's do.
        if self.latest.is_some() {
            if let Live::Created(message) = event
                && message.channel_id == self.channel
            {
                self.insert_latest(Message::clone(message));
            } else if let Some(latest) = &mut self.latest {
                self.dirty |=
                    change(&mut latest.messages, &self.guild, &self.channel, event).is_some();
            }
            if let Some(latest) = &mut self.latest {
                latest.keep_newest(KEPT_MESSAGES);
            }
        }
        let changed = self.apply_live(event) || unquoted;
        // A name learned changes how they're drawn, not what's kept on disk:
        // every closed channel's file was written again, unchanged, at each
        // member's change anywhere.
        self.dirty |= changed && !matches!(event, Live::Names);
        changed
    }

    /// The replies to the message `id`, just deleted and not yet taken out,
    /// say it's gone rather than go on showing its words; returns whether
    /// any did. What Message Logger keeps stays quoted, loaded or not.
    fn stop_quoting(&mut self, id: &str) -> bool {
        // A quote doesn't say whether a bot wrote it.
        let bot = self
            .message(id.parse().unwrap_or_default())
            .is_some_and(|original| original.bot);
        let mut changed = false;
        for run in std::iter::once(&mut self.shown).chain(self.latest.as_mut()) {
            for (order, message) in &mut run.messages {
                let quotes = matches!(
                    &message.reply,
                    Some(DiscordReply::Message { id: original, author_id, .. })
                        if original == id
                            && !crate::message_log::keeps_in_chat(
                                &self.guild,
                                &self.channel,
                                author_id,
                                bot,
                            )
                );
                if quotes {
                    message.reply = Some(DiscordReply::Deleted);
                    self.rendered.remove(order);
                    changed = true;
                }
            }
        }
        changed
    }

    /// Whether a name, avatar or role its messages show changed since they
    /// were rendered, as a member list teaches them, or one of the switches
    /// they're drawn with. What's kept on disk has none of them.
    pub(super) fn names_changed(&self, discord: &Discord) -> bool {
        let with = &self.rendered_with;
        discord.names_version_in(&self.guild) != with.names
            || crate::security::scam_version() != with.scams
            || crate::security::secret_version() != with.secrets
            || crate::extras::role_colors_everywhere() != with.role_colors
    }

    fn apply_live(&mut self, event: &Live) -> bool {
        match event {
            // A window of older messages takes no new ones.
            Live::Created(message) if message.channel_id == self.channel => {
                if self.detached() {
                    return false;
                }
                self.insert(Message::clone(message));
                true
            }
            // Rendered with what Names has, which publishing checks.
            Live::Names => true,
            _ => match change(&mut self.shown.messages, &self.guild, &self.channel, event) {
                Some(order) => {
                    self.rendered.remove(&order);
                    true
                }
                None => false,
            },
        }
    }

    /// The oldest and the newest of the messages shown that are in view, as
    /// far as the timeline said.
    fn in_view(&self) -> Option<(u64, u64)> {
        let shown = self
            .visible
            .iter()
            .copied()
            .filter(|order| self.shown.messages.contains_key(order));
        Some((shown.clone().min()?, shown.max()?))
    }

    /// A window's newest messages past what a closed channel keeps go, but
    /// those in view and a few below them; they load again.
    fn let_go_after_view(&mut self) {
        let messages = &self.shown.messages;
        let over = messages.len().saturating_sub(KEPT_MESSAGES);
        if over == 0 {
            return;
        }
        let below = self.in_view().map_or(over, |(_, newest)| {
            messages
                .range((Bound::Excluded(newest), Bound::Unbounded))
                .count()
                .saturating_sub(KEPT_BELOW_VIEW)
        });
        for _ in 0..over.min(below) {
            self.shown.messages.pop_last();
        }
    }

    /// A window read downwards lets go of its oldest messages well above
    /// those in view, some at a time; they load again. The timeline keeps
    /// the row being read where it is. Not while an earlier page is on its
    /// way, which goes before them.
    fn let_go_before_view(&mut self) {
        let messages = &self.shown.messages;
        if !self.detached()
            || self.loading_earlier
            || messages.len() <= KEPT_MESSAGES + LET_GO_AFTER
        {
            return;
        }
        let Some((oldest, _)) = self.in_view() else {
            return;
        };
        let above = messages
            .range(..oldest)
            .count()
            .saturating_sub(KEPT_ABOVE_VIEW);
        let keep = messages.len() - above.min(messages.len() - KEPT_MESSAGES);
        self.shown.keep_newest(keep);
    }

    /// Someone reads far above the newest message of a channel that holds
    /// more than [`MOST_IN_A_RUN`], through the pages scrolled past or the
    /// messages that came since: what's read becomes a window of older
    /// messages, as a jump's, and the newest wait beside it, so neither
    /// grows for as long as it stays there. What was between them loads
    /// again. Returns whether it did. Only for the channel's own timeline:
    /// a thread beside it shows no windows.
    pub(super) fn let_go_below_view(&mut self) -> bool {
        let messages = &self.shown.messages;
        if messages.len() <= MOST_IN_A_RUN
            || self.detached()
            || self.focusing
            || self.loading_earlier
        {
            return false;
        }
        let Some((_, newest)) = self.in_view() else {
            return false;
        };
        // Near enough to them, the newest stay in the run.
        if messages.range(newest..).count() <= KEPT_MESSAGES + KEPT_BELOW_VIEW + LET_GO_AFTER {
            return false;
        }
        let Some(&since) = messages.keys().rev().nth(KEPT_MESSAGES - 1) else {
            return false;
        };
        self.latest = Some(Run {
            messages: self.shown.messages.split_off(&since),
            ..Run::default()
        });
        self.let_go_after_view();
        true
    }

    /// Lets go of the oldest messages well above those in view, once a
    /// busy channel holds [`LET_GO_AFTER`] more than it keeps, so following
    /// it doesn't hold every message that came; returns whether any went.
    /// Only for a timeline that follows its newest message: rows above go
    /// without moving it then. They load again as the timeline nears them.
    /// Not while an earlier page is on its way, which goes before them.
    pub(super) fn let_go_above_view(&mut self) -> bool {
        let messages = &self.shown.messages;
        if self.detached() || self.loading_earlier || messages.len() <= KEPT_MESSAGES + LET_GO_AFTER
        {
            return false;
        }
        // Without a view, nothing is known to be off screen.
        let Some(oldest) = self.visible.iter().min() else {
            return false;
        };
        let in_view = messages.range(oldest..).count();
        let keep = (in_view + KEPT_ABOVE_VIEW).max(KEPT_MESSAGES);
        if messages.len() <= keep + LET_GO_AFTER {
            return false;
        }
        self.shown.keep_newest(keep);
        true
    }

    /// Shows the message at once and sends it in the background.
    pub fn send(
        &mut self,
        discord: &Discord,
        done: &UnboundedSender<Done>,
        body: String,
        reply: Option<String>,
        options: SendOptions,
        files: Vec<OutgoingFile>,
    ) -> Result<(), &'static str> {
        if (body.trim().is_empty() && files.is_empty())
            || body.chars().count() > super::MAX_CHARS_NITRO
        {
            return Err("Discord messages must contain text and be at most 4,000 characters.");
        }
        if files.len() > backcord_discord::api::MAX_FILES {
            return Err("A Discord message carries up to 10 files.");
        }
        let files = files
            .into_iter()
            .map(
                |OutgoingFile {
                     path,
                     spoiler,
                     name: renamed,
                     description,
                     voice,
                 }| {
                    let metadata =
                        std::fs::metadata(&path).map_err(|_| "BACKCORD could not read a file.")?;
                    let name = path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .filter(|_| metadata.is_file())
                        .ok_or("Choose a file to send.")?;
                    Ok(PendingFile {
                        path,
                        name: renamed.unwrap_or(name),
                        size: metadata.len(),
                        spoiler,
                        description,
                        voice,
                    })
                },
            )
            .collect::<Result<Vec<_>, &'static str>>()?;
        let reply = match reply {
            Some(item) => Some(
                sent_id(&item)
                    .ok_or("You can reply once that message has been sent.")?
                    .to_owned(),
            ),
            None => None,
        };
        self.queue(discord, done, body, reply, options, files);
        Ok(())
    }

    fn queue(
        &mut self,
        discord: &Discord,
        done: &UnboundedSender<Done>,
        body: String,
        reply: Option<String>,
        options: SendOptions,
        files: Vec<PendingFile>,
    ) {
        let nonce = self.new_nonce();
        self.pending.push(Pending {
            nonce: nonce.clone(),
            body,
            reply,
            options,
            files,
            failed: false,
            queued: None,
            offline: false,
            stop: Arc::default(),
            refused: None,
            upload: None,
            ticket: self.tickets,
        });
        self.start_send(discord, done, &nonce, None);
    }

    /// A message this process left waiting as its chat started again, which
    /// waits on for the time it has left.
    pub(super) fn wait_on(
        &mut self,
        discord: &Discord,
        done: &UnboundedSender<Done>,
        message: &Waiting,
    ) {
        self.put_left(message, None);
        // None left by now, it fails as its wait starts.
        let left = message.left().unwrap_or_default();
        self.start_send(discord, done, &message.nonce, Some(left));
    }

    /// A message left unsent, which shows as not sent, for `why`, and goes
    /// only once it's sent again. Whether it hadn't failed yet when it was
    /// kept.
    pub(super) fn left_unsent(&mut self, message: &Waiting, why: &str) -> bool {
        self.put_left(message, Some(why));
        self.sends.failed(&message.nonce, why);
        !message.had_failed()
    }

    fn put_left(&mut self, message: &Waiting, why: Option<&str>) {
        self.sent.insert(message.nonce.clone());
        self.own.look(&message.nonce, &message.files());
        self.pending.push(Pending {
            nonce: message.nonce.clone(),
            body: message.body.clone(),
            reply: message.reply.clone(),
            options: message.options(),
            files: message.files(),
            failed: why.is_some(),
            queued: None,
            offline: why.is_none(),
            stop: Arc::default(),
            refused: why.map(str::to_owned),
            upload: None,
            ticket: self.tickets,
        });
    }

    /// A nonce no other message sent from here has: a long message's parts
    /// are queued within the same millisecond, all a nonce tells apart, and
    /// one answered would take the others' rows, and their failures, with it.
    pub(super) fn new_nonce(&mut self) -> String {
        let mut nonce = backcord_discord::message::nonce();
        while !self.sent.insert(nonce.clone()) {
            nonce = (nonce.parse::<u64>().unwrap_or_default() + 1).to_string();
        }
        nonce
    }

    /// Sends a message made before, or, with `left`, has it wait up to then
    /// for a connection first, as it did before the chat started again.
    fn start_send(
        &mut self,
        discord: &Discord,
        done: &UnboundedSender<Done>,
        nonce: &str,
        left: Option<Duration>,
    ) {
        let Some(pending) = self
            .pending
            .iter_mut()
            .find(|pending| pending.nonce == nonce)
        else {
            return;
        };
        self.own.look(nonce, &pending.files);
        pending.failed = false;
        pending.queued = None;
        pending.offline = left.is_some();
        pending.stop = Arc::default();
        let stop = pending.stop.clone();
        // Written during a slowmode: Send Queue holds it until it ends.
        let held = pending
            .options
            .not_before
            .filter(|until| *until > std::time::SystemTime::now());
        pending.queued = held;
        // Sent again after a try with no answer, Discord may still have it.
        let refused = pending.refused.take();
        let unsure = refused.as_deref().is_some_and(crate::chat::may_have_gone);
        pending.upload = None;
        let (discord, done) = (discord.clone(), done.clone());
        let (room, guild, channel) = (self.room.clone(), self.guild.clone(), self.channel.clone());
        let (nonce, body, reply, options) = (
            nonce.to_owned(),
            pending.body.clone(),
            pending.reply.clone(),
            pending.options,
        );
        let mut message = Waiting::new(&self.room, &nonce, &body, reply.as_deref(), options);
        // One whose sender keeps it itself isn't kept, as a scheduled
        // message, nor one with a file the next start couldn't find.
        let keeps = message.with_files(&pending.files) && options.report.is_none();
        if let Some(left) = left {
            message.wait_only(left);
        }
        let ticket = self.tickets;
        pending.ticket = ticket;
        self.tickets += 1;
        let files: Vec<_> = pending
            .files
            .iter()
            .map(|file| {
                (
                    file.path.clone(),
                    file.name.clone(),
                    file.spoiler,
                    file.description.clone(),
                )
            })
            .collect();
        // A voice message is its recording alone.
        let voice = match pending.files.as_slice() {
            [file] => file.voice.clone(),
            _ => None,
        };
        let turn = self.turn.clone();
        // Files other than a voice message are counted as they go, and how
        // far they went is told a few times a second while they go.
        let progress = (voice.is_none() && !files.is_empty()).then(|| {
            let progress = Arc::new(backcord_discord::upload_progress::Progress::new(
                files.len(),
            ));
            watch_upload(&progress, &done, &room, &nonce);
            progress
        });
        // Those that went stay between its tries, and leave with its send
        // however that ends, unless the message took them.
        let kept = progress.is_some().then(|| discord.keep_files());
        let queue = crate::extras::send_queue();
        let sends = self.sends.clone();
        sends.add(message, keeps);
        if unsure {
            sends.lost(&nonce, Lost::Unsure);
        }
        let until = left.map(|left| tokio::time::Instant::now() + left);
        tokio::spawn(async move {
            let next = || turn.send_modify(|now| *now = (*now).max(ticket + 1));
            // Its turn: every send made before it has been answered.
            let _ = turn.subscribe().wait_for(|now| *now >= ticket).await;
            // Cancelled while it waited behind one with no connection.
            let mut cancelled = stop.notified().now_or_never().is_some();
            // Held for a slowmode: it waits for its end first, and may be
            // cancelled meanwhile, as a message Discord held back.
            if let Some(until) = held.filter(|_| !cancelled) {
                let _ = done.send(Done::Queued {
                    room: room.clone(),
                    nonce: nonce.clone(),
                    until: Some(until),
                });
                let wait = until
                    .duration_since(std::time::SystemTime::now())
                    .unwrap_or_default();
                // The time it may wait for a connection starts after.
                let most = left.unwrap_or(waiting::LONGEST.saturating_add(wait));
                sends.waits(&nonce, most, Some(until));
                // A cancel that comes as the wait ends wins.
                cancelled = tokio::select! {
                    biased;
                    () = stop.notified() => true,
                    // The next start shows it as not sent.
                    () = sends.kept_over(&nonce) => {
                        next();
                        return;
                    }
                    // Its sender keeps it and asks about it then.
                    () = sends.over(), if options.report.is_some() => {
                        next();
                        return;
                    }
                    () = tokio::time::sleep(wait) => false,
                };
                if !cancelled {
                    let _ = done.send(Done::Queued {
                        room: room.clone(),
                        nonce: nonce.clone(),
                        until: None,
                    });
                }
            }
            // With Send Queue, a message Discord held back waits as Discord
            // asks and goes again, keeping its turn: the messages after it
            // wait behind it and go in order.
            // One that finds no connection keeps its turn too, and goes once
            // there's one again.
            let mut tries = 0;
            let mut offline = Offline::new(discord.snapshots(), sends.clone());
            if let Some(until) = until {
                offline.until = until;
            }
            // What it waits for a connection for: why its send failed, or
            // the chat that stopped, which left it waiting.
            let mut away = until.map(|_| waiting::TOO_LATE.to_owned());
            let result = loop {
                if cancelled {
                    break Err("Cancelled.".to_owned());
                }
                if let Some(error) = away.take() {
                    let _ = done.send(Done::Offline {
                        room: room.clone(),
                        nonce: nonce.clone(),
                        waiting: true,
                    });
                    sends.waits(&nonce, offline.left(), None);
                    let after = tokio::select! {
                        biased;
                        () = stop.notified() => After::TooLate,
                        after = offline.wait() => after,
                    };
                    match after {
                        After::Again => {}
                        // Cancelled, it's gone from the channel already.
                        After::TooLate => break Err(sends.why_unanswered(&nonce, error)),
                        After::Left => {
                            next();
                            return;
                        }
                    }
                    let _ = done.send(Done::Offline {
                        room: room.clone(),
                        nonce: nonce.clone(),
                        waiting: false,
                    });
                }
                if options.report.is_some() && sends.is_over() || !sends.going(&nonce).await {
                    next();
                    return;
                }
                if offline.too_late() {
                    break Err(sends.why_unanswered(&nonce, waiting::TOO_LATE.to_owned()));
                }
                let attempted = offline.attempt();
                let sending = send_once(
                    &discord,
                    &guild,
                    &channel,
                    &nonce,
                    &body,
                    reply.as_deref(),
                    options,
                    &files,
                    voice.clone(),
                    progress.as_ref(),
                    kept.as_ref(),
                );
                // Cancelled while its files go, the upload stops there.
                let sent = tokio::select! {
                    biased;
                    () = stop.notified() => break Err("Cancelled.".to_owned()),
                    sent = sending => sent,
                };
                let Unsent {
                    error, asked, lost, ..
                } = match sent {
                    Ok(message) => break Ok(message),
                    Err(failure) => failure,
                };
                if let Some(lost) = lost {
                    offline.lost(lost, attempted);
                    sends.lost(&nonce, lost);
                    away = Some(error);
                    continue;
                }
                let Some(wait) = queue_wait(queue, tries, asked).filter(|wait| offline.held(*wait))
                else {
                    // Told only to wait, an earlier try may still be there.
                    break Err(match asked {
                        Some(_) => sends.why_unanswered(&nonce, error),
                        None => error,
                    });
                };
                tries += 1;
                tracing::info!(
                    ?wait,
                    "Discord held a message back; Send Queue sends it after the wait"
                );
                let until = std::time::SystemTime::now() + wait;
                let _ = done.send(Done::Queued {
                    room: room.clone(),
                    nonce: nonce.clone(),
                    until: Some(until),
                });
                sends.waits(&nonce, offline.left(), Some(until));
                let cancelled = tokio::select! {
                    biased;
                    () = stop.notified() => true,
                    // The next start shows it as not sent.
                    () = sends.kept_over(&nonce) => {
                        next();
                        return;
                    }
                    // Its sender keeps it and asks about it then.
                    () = sends.over(), if options.report.is_some() => {
                        next();
                        return;
                    }
                    () = tokio::time::sleep(wait) => false,
                };
                // Cancelled, it's gone from the channel already.
                if cancelled {
                    break Err(error);
                }
                let _ = done.send(Done::Queued {
                    room: room.clone(),
                    nonce: nonce.clone(),
                    until: None,
                });
            };
            match &result {
                Ok(_) => sends.done(&nonce),
                // One cancelled has left already.
                Err(why) => sends.failed(&nonce, why),
            }
            next();
            let replaced = options.replaces.filter(|_| result.is_ok());
            let _ = done.send(Done::Sent {
                room: room.clone(),
                nonce,
                result,
                report: options.report,
            });
            // Silent Edit: the old message goes once Discord took the new
            // one, never before.
            if let Some(id) = replaced.map(|id| id.to_string()) {
                let result = discord
                    .delete(&channel, &id)
                    .await
                    .map_err(|error| format!("Could not delete the message: {error}"));
                let _ = done.send(Done::Deleted { room, id, result });
            }
        });
    }

    /// Whether Send Queue holds a message back, and until when: whether it
    /// shows otherwise now.
    pub fn queued(&mut self, nonce: &str, until: Option<std::time::SystemTime>) -> bool {
        let Some(pending) = self
            .pending
            .iter_mut()
            .find(|pending| pending.nonce == nonce && !pending.failed)
        else {
            return false;
        };
        let changed = pending.queued != until;
        pending.queued = until;
        changed
    }

    /// Whether a message waits for a connection: whether it shows otherwise
    /// now.
    pub fn offline(&mut self, nonce: &str, waiting: bool) -> bool {
        let Some(pending) = self
            .pending
            .iter_mut()
            .find(|pending| pending.nonce == nonce && !pending.failed)
        else {
            return false;
        };
        std::mem::replace(&mut pending.offline, waiting) != waiting
    }

    /// How far a message's files went: whether it shows otherwise now.
    pub fn uploading(
        &mut self,
        nonce: &str,
        stage: backcord_discord::upload_progress::Stage,
    ) -> bool {
        use backcord_discord::upload_progress::Stage;
        let stage = match stage {
            Stage::Processing { prepared, total } => {
                crate::chat::UploadStage::Processing { prepared, total }
            }
            Stage::Uploading { percent } => crate::chat::UploadStage::Uploading { percent },
        };
        let Some(pending) = self
            .pending
            .iter_mut()
            .find(|pending| pending.nonce == nonce && !pending.failed)
        else {
            return false;
        };
        let changed = pending.upload != Some(stage);
        pending.upload = Some(stage);
        changed
    }

    /// Takes in what Discord said of a message sent: the message, or why
    /// it refused it, which this returns with what the message said, or
    /// its first file's name.
    pub fn sent(
        &mut self,
        nonce: &str,
        result: Result<Message, String>,
    ) -> Option<(String, String)> {
        match result {
            Ok(message) => {
                self.pending.retain(|pending| pending.nonce != nonce);
                // While older messages show, it joins the newest kept: in
                // the window, it passed for the messages between them.
                if self.detached() {
                    self.insert_latest(message);
                } else {
                    self.insert(message);
                }
                None
            }
            Err(error) => {
                // One cancelled while it waited or its files went is gone, and
                // so is one that came though its answer was lost: neither is
                // kept as not sent.
                let Some(pending) = self
                    .pending
                    .iter_mut()
                    .find(|pending| pending.nonce == nonce)
                else {
                    self.sends.done(nonce);
                    return None;
                };
                tracing::warn!(%error, "Discord didn't take a message");
                pending.failed = true;
                pending.queued = None;
                pending.offline = false;
                pending.refused = Some(error.clone());
                Some((error, pending.said().to_owned()))
            }
        }
    }

    pub fn retry(&mut self, discord: &Discord, done: &UnboundedSender<Done>, item: &str) {
        let Some(nonce) = item.strip_prefix("n:") else {
            return;
        };
        let Some(pending) = self
            .pending
            .iter_mut()
            .find(|pending| pending.nonce == nonce && pending.failed)
        else {
            return;
        };
        let nitro = discord
            .snapshots()
            .borrow()
            .account
            .as_ref()
            .is_some_and(|account| account.premium_type == 2);
        let limit = if nitro {
            super::MAX_CHARS_NITRO
        } else {
            super::MAX_CHARS
        };
        if let Err(why) = pending.seal(&self.room, limit) {
            // It stays as one that failed, now for this.
            let report = pending.options.report;
            self.sends.failed(nonce, why);
            let _ = done.send(Done::Sent {
                room: self.room.clone(),
                nonce: nonce.to_owned(),
                result: Err(why.to_owned()),
                report,
            });
            return;
        }
        self.start_send(discord, done, nonce, None);
    }

    /// How each message not sent yet stands, in the order they show.
    fn standing(&self) -> Vec<Delivery> {
        // Those after one with no connection wait behind it.
        let mut offline = false;
        self.pending
            .iter()
            .map(|pending| {
                offline |= pending.offline;
                // One whose files go, or that Send Queue holds, may keep
                // those after it waiting long.
                let behind = || {
                    self.pending.iter().any(|before| {
                        !before.failed
                            && before.ticket < pending.ticket
                            && (before.queued.is_some() || !before.files.is_empty())
                    })
                };
                match pending.queued {
                    _ if pending.failed => Delivery::Failed,
                    _ if offline => Delivery::Waiting,
                    Some(until) => Delivery::Queued(until),
                    None if behind() => Delivery::Behind,
                    None => Delivery::Sending,
                }
            })
            .collect()
    }

    /// The messages of this channel not sent yet, for the window's list.
    pub(super) fn unsent(&self, discord: &Discord) -> Vec<crate::chat::UnsentMessage> {
        if self.pending.is_empty() {
            return Vec::new();
        }
        self.standing()
            .into_iter()
            .zip(&self.pending)
            .map(|(delivery, pending)| crate::chat::UnsentMessage {
                room: self.room.clone(),
                item: format!("n:{}", pending.nonce),
                body: match pending.said() {
                    sealed if backcord_discord::secret::is_sealed(sealed) => String::new(),
                    said => super::render::said_in(discord, &self.room, said),
                },
                delivery,
                kept: self.sends.outlives(&pending.nonce),
                editable: pending.editable(),
                report: pending.options.report,
            })
            .collect()
    }

    /// Drops a message that failed to send, that Send Queue holds back, that
    /// waits for a connection, itself or behind one that waits, or whose
    /// files are going, whose upload stops; one Discord already has may
    /// arrive anyway.
    pub fn cancel(&mut self, item: &str) -> bool {
        let nonce = item.strip_prefix("n:");
        let Some(at) = self
            .pending
            .iter()
            .position(|pending| Some(pending.nonce.as_str()) == nonce)
        else {
            return false;
        };
        if self.standing()[at] == Delivery::Sending && self.pending[at].files.is_empty() {
            return false;
        }
        let pending = self.pending.remove(at);
        self.own.forget(&pending.nonce);
        self.sends.done(&pending.nonce);
        if !pending.failed {
            pending.stop.notify_one();
        }
        true
    }

    pub fn edit(
        &mut self,
        discord: &Discord,
        done: &UnboundedSender<Done>,
        item: String,
        body: String,
        removed: &[usize],
        added: Vec<OutgoingFile>,
    ) -> Result<(), &'static str> {
        let id = sent_id(&item)
            .ok_or("Only sent messages can be edited.")?
            .to_owned();
        // The files that stay: all of them unless some are taken off, or
        // more added, when Discord is told the ids of those to keep.
        let message = self.message(id.parse().unwrap_or_default());
        let ids = message
            .map(|message| message.attachment_ids.clone())
            .unwrap_or_default();
        // A sticker always stays, and Discord takes it without text.
        let sticker = message.is_some_and(|message| {
            let mut files = message.attachments.iter();
            files.any(|file| file.shown == Shown::Sticker)
        });
        let keep: Option<Vec<String>> = (!removed.is_empty() || !added.is_empty()).then(|| {
            ids.iter()
                .enumerate()
                .filter(|(at, id)| !removed.contains(at) && !id.is_empty())
                .map(|(_, id)| id.clone())
                .collect()
        });
        let files_stay = sticker
            || !added.is_empty()
            || keep
                .as_ref()
                .map_or(!ids.is_empty(), |keep| !keep.is_empty());
        // As for sending: Discord refuses more than the account may send.
        if (body.trim().is_empty() && !files_stay) || body.chars().count() > super::MAX_CHARS_NITRO
        {
            return Err("Discord messages must contain text and be at most 4,000 characters.");
        }
        if keep.as_ref().map_or(0, Vec::len) + added.len() > backcord_discord::api::MAX_FILES {
            return Err("A Discord message carries up to 10 files.");
        }
        let (discord, done) = (discord.clone(), done.clone());
        let (room, channel) = (self.room.clone(), self.channel.clone());
        tokio::spawn(async move {
            let editing = async {
                if added.is_empty() {
                    return discord.edit(&channel, &id, &body, keep.as_deref()).await;
                }
                // Add Attachments: the files read and uploaded as a new
                // message's are, then named after those kept.
                let files = read_files(&added).await.map_err(anyhow::Error::msg)?;
                discord
                    .edit_adding(
                        &channel,
                        &id,
                        &body,
                        keep.as_deref().unwrap_or_default(),
                        files,
                    )
                    .await
            };
            let result = match crate::security::unless_sealed(&channel, &body, editing).await {
                Ok(edited) => edited.map_err(|error| match backcord_discord::api::lost(&error) {
                    // Discord may have saved it, which a scheduled message
                    // it added is told by.
                    Some(Lost::Unsure) => crate::chat::STOPPED_UNANSWERED.to_owned(),
                    _ => error.to_string(),
                }),
                Err(why) => Err(why.to_owned()),
            };
            let _ = done.send(Done::Edited { room, item, result });
        });
        Ok(())
    }

    pub fn edited(&mut self, message: Message) {
        self.live(&Live::Updated(Arc::new(message)));
    }

    pub fn delete(
        &mut self,
        discord: &Discord,
        done: &UnboundedSender<Done>,
        item: &str,
        scrub: bool,
    ) {
        let Some(id) = sent_id(item).map(str::to_owned) else {
            return;
        };
        let (discord, done) = (discord.clone(), done.clone());
        let (room, channel) = (self.room.clone(), self.channel.clone());
        tokio::spawn(async move {
            // Clean Delete: a dot in its place first, its files kept, so a
            // logger keeps the dot. Deleting goes on either way.
            if scrub && let Err(error) = discord.edit(&channel, &id, ".", None).await {
                tracing::debug!(
                    error = format!("{error:#}"),
                    "Clean Delete couldn't edit first"
                );
            }
            let result = discord
                .delete(&channel, &id)
                .await
                .map_err(|error| format!("Could not delete the message: {error}"));
            let _ = done.send(Done::Deleted { room, id, result });
        });
    }

    /// Pins a message, or unpins it. It shows so once Discord says it did.
    pub fn pin(
        &mut self,
        discord: &Discord,
        done: &UnboundedSender<Done>,
        item: &str,
        pinned: bool,
    ) {
        let Some(id) = sent_id(item).map(str::to_owned) else {
            return;
        };
        let (discord, done) = (discord.clone(), done.clone());
        let (room, channel) = (self.room.clone(), self.channel.clone());
        tokio::spawn(async move {
            let result = discord.pin(&channel, &id, pinned).await.map_err(|error| {
                format!(
                    "Could not {} the message: {error}",
                    if pinned { "pin" } else { "unpin" }
                )
            });
            let _ = done.send(Done::Pinned {
                room,
                id,
                pinned,
                result,
            });
        });
    }

    /// Marks a message pinned or not, as Discord said it now is, ahead of
    /// the gateway's update.
    pub fn pinned(&mut self, id: &str, pinned: bool) {
        let order = id.parse().unwrap_or_default();
        for run in std::iter::once(&mut self.shown).chain(self.latest.as_mut()) {
            if let Some(message) = run.messages.get_mut(&order)
                && message.pinned != pinned
            {
                message.pinned = pinned;
                self.dirty = true;
            }
        }
        self.rendered.remove(&order);
    }

    pub fn deleted(&mut self, id: &str) {
        // Message Logger keeps one's own too, when it's set to.
        if crate::extras::message_logger() && crate::extras::log_own() {
            let event = Live::Deleted {
                channel: self.channel.clone(),
                id: id.to_owned(),
            };
            // `live` marks it dirty when it changes.
            self.live(&event);
            return;
        }
        let order = id.parse().unwrap_or_default();
        self.deleted.insert(order);
        let latest = self
            .latest
            .as_mut()
            .is_some_and(|latest| latest.messages.remove(&order).is_some());
        self.dirty |= self.shown.messages.remove(&order).is_some() || latest;
    }

    /// Adds this account's reaction, or removes it if it is there. The
    /// change shows when the gateway reports it.
    pub fn react(
        &mut self,
        discord: &Discord,
        done: &UnboundedSender<Done>,
        item: &str,
        key: &str,
        burst: bool,
    ) {
        let Some(message) = self.sent_message(item) else {
            return;
        };
        // A custom emoji picked comes as `name:id`, which a reaction shown has
        // as its API form.
        let known = self.reaction(message, key);
        let emoji = known
            .map_or(key, |reaction| reaction.emoji.as_str())
            .to_owned();
        let add = !known.is_some_and(|reaction| {
            if burst {
                reaction.me_burst
            } else {
                reaction.me
            }
        });
        // A super reaction and a plain one of the same emoji go apart.
        let pending = (
            message.id.clone(),
            format!("{}{emoji}", if burst { "+" } else { "" }),
        );
        if !self.reacting.lock().unwrap().insert(pending.clone()) {
            return;
        }
        let (discord, done, reacting) = (discord.clone(), done.clone(), self.reacting.clone());
        let (room, channel, id) = (self.room.clone(), self.channel.clone(), message.id.clone());
        tokio::spawn(async move {
            let result = if burst {
                discord.super_react(&channel, &id, &emoji, add).await
            } else {
                discord.react(&channel, &id, &emoji, add).await
            };
            reacting.lock().unwrap().remove(&pending);
            if let Err(error) = result {
                let _ = done.send(Done::Failed {
                    room,
                    message: error.to_string(),
                });
            }
        });
    }

    /// Removes `user`'s reaction to `item` with `key`, as a moderator.
    pub fn remove_reactor(
        &self,
        discord: &Discord,
        done: &UnboundedSender<Done>,
        item: &str,
        key: &str,
        user: String,
    ) {
        let Some(message) = self.sent_message(item) else {
            return;
        };
        let Some(emoji) = self
            .reaction(message, key)
            .map(|reaction| reaction.emoji.clone())
        else {
            return;
        };
        let (discord, done) = (discord.clone(), done.clone());
        let (room, channel, id) = (self.room.clone(), self.channel.clone(), message.id.clone());
        tokio::spawn(async move {
            if let Err(error) = discord.remove_reaction(&channel, &id, &emoji, &user).await {
                let _ = done.send(Done::Failed {
                    room,
                    message: format!("Couldn't remove the reaction: {error}"),
                });
            }
        });
    }

    /// Removes every reaction to `item`, or every one with `key`, as a
    /// moderator.
    pub fn remove_reactions(
        &self,
        discord: &Discord,
        done: &UnboundedSender<Done>,
        item: &str,
        key: Option<&str>,
    ) {
        let Some(message) = self.sent_message(item) else {
            return;
        };
        let emoji = match key {
            Some(key) => match self.reaction(message, key) {
                Some(reaction) => Some(reaction.emoji.clone()),
                None => return,
            },
            None => None,
        };
        let (discord, done) = (discord.clone(), done.clone());
        let (room, channel, id) = (self.room.clone(), self.channel.clone(), message.id.clone());
        tokio::spawn(async move {
            if let Err(error) = discord
                .remove_reactions(&channel, &id, emoji.as_deref())
                .await
            {
                let _ = done.send(Done::Failed {
                    room,
                    message: format!("Couldn't remove the reactions: {error}"),
                });
            }
        });
    }

    /// Removes `item`'s embeds for everyone.
    pub fn suppress_embeds(&self, discord: &Discord, done: &UnboundedSender<Done>, item: &str) {
        let Some(message) = self.sent_message(item) else {
            return;
        };
        let (discord, done) = (discord.clone(), done.clone());
        let (room, channel, id, flags) = (
            self.room.clone(),
            self.channel.clone(),
            message.id.clone(),
            message.flags,
        );
        tokio::spawn(async move {
            if let Err(error) = discord.suppress_embeds(&channel, &id, flags).await {
                let _ = done.send(Done::Failed {
                    room,
                    message: format!("Couldn't remove the embeds: {error}"),
                });
            }
        });
    }

    /// Who reacted to `item` with `key`, or gave its super reaction
    /// ([`crate::chat::super_of`]): a page of them, as [`Event::Reactors`].
    pub fn reactors(
        &self,
        discord: &Discord,
        events: &UnboundedSender<Event>,
        item: String,
        key: String,
        after: Option<String>,
        limit: u32,
    ) {
        let supers = crate::chat::super_of(&key);
        let (burst, emoji_key) = (supers.is_some(), supers.unwrap_or(&key));
        let emoji = self.sent_message(&item).and_then(|message| {
            let reaction = self.reaction(message, emoji_key)?;
            Some((message.id.clone(), reaction.emoji.clone()))
        });
        let room = self.room.clone();
        let Some((id, emoji)) = emoji else {
            let _ = events.send(Event::Reactors {
                room,
                item,
                key,
                after,
                limit,
                result: Err("That reaction is gone.".into()),
            });
            return;
        };
        let (discord, events) = (discord.clone(), events.clone());
        let (guild, channel) = (self.guild.clone(), self.channel.clone());
        tokio::spawn(async move {
            let after_id = after.as_deref();
            let people = if burst {
                discord
                    .super_reactors(&guild, &channel, &id, &emoji, after_id, limit)
                    .await
            } else {
                discord
                    .reactors(&guild, &channel, &id, &emoji, after_id, limit)
                    .await
            };
            let result = people.map(chat_reactors).map_err(|error| {
                tracing::warn!(error = format!("{error:#}"), "could not list reactions");
                format!("Couldn't load who reacted: {error}")
            });
            let _ = events.send(Event::Reactors {
                room,
                item,
                key,
                after,
                limit,
                result,
            });
        });
    }

    /// Votes for `answers` of `item`'s poll in place of this account's vote,
    /// or takes it back with none. The change shows when the gateway
    /// reports it.
    pub fn vote(
        &self,
        discord: &Discord,
        done: &UnboundedSender<Done>,
        item: &str,
        answers: Vec<u64>,
    ) {
        let Some(message) = self.poll_message(item) else {
            return;
        };
        let (discord, done) = (discord.clone(), done.clone());
        let (room, channel, id) = (self.room.clone(), self.channel.clone(), message.id.clone());
        tokio::spawn(async move {
            if let Err(error) = discord.vote(&channel, &id, &answers).await {
                let _ = done.send(Done::Failed {
                    room,
                    message: format!("Couldn't vote: {error}"),
                });
            }
        });
    }

    /// Closes this account's poll in `item` now.
    pub fn end_poll(&self, discord: &Discord, done: &UnboundedSender<Done>, item: &str) {
        let Some(message) = self.poll_message(item) else {
            return;
        };
        let (discord, done) = (discord.clone(), done.clone());
        let (room, channel, id) = (self.room.clone(), self.channel.clone(), message.id.clone());
        tokio::spawn(async move {
            if let Err(error) = discord.end_poll(&channel, &id).await {
                let _ = done.send(Done::Failed {
                    room,
                    message: format!("Couldn't end the poll: {error}"),
                });
            }
        });
    }

    /// What was given to the command `item` answers, as
    /// [`Event::UsedOptions`], people and roles by their name here.
    pub fn used_options(&self, discord: &Discord, events: &UnboundedSender<Event>, item: String) {
        let Some(id) = self.sent_message(&item).map(|message| message.id.clone()) else {
            let _ = events.send(Event::UsedOptions {
                item,
                result: Err("That message is gone.".into()),
            });
            return;
        };
        let (discord, events) = (discord.clone(), events.clone());
        let (guild, channel) = (self.guild.clone(), self.channel.clone());
        tokio::spawn(async move {
            let person = |user: &str| discord.name(&guild, user);
            let role = |role: &str| {
                let snapshot = discord.snapshots().borrow().clone();
                let server = snapshot.servers.iter().find(|server| server.id == guild)?;
                server.role_names.get(role).cloned()
            };
            let result = discord
                .used_options(&channel, &id)
                .await
                .map(|options| {
                    options
                        .into_iter()
                        .map(|(name, value)| (name, option_named(value, person, role)))
                        .collect()
                })
                .map_err(|error| {
                    tracing::warn!(
                        error = format!("{error:#}"),
                        "could not read a command's use"
                    );
                    format!("Couldn't load its options: {error}")
                });
            let _ = events.send(Event::UsedOptions { item, result });
        });
    }

    /// Who voted for `answer` of `item`'s poll: a page of them, as
    /// [`Event::Reactors`] with the answer's id as its key.
    pub fn voters(
        &self,
        discord: &Discord,
        events: &UnboundedSender<Event>,
        item: String,
        answer: u64,
        after: Option<String>,
        limit: u32,
    ) {
        let room = self.room.clone();
        let key = answer.to_string();
        let Some(id) = self.poll_message(&item).map(|message| message.id.clone()) else {
            let _ = events.send(Event::Reactors {
                room,
                item,
                key,
                after,
                limit,
                result: Err("That poll is gone.".into()),
            });
            return;
        };
        let (discord, events) = (discord.clone(), events.clone());
        let (guild, channel) = (self.guild.clone(), self.channel.clone());
        tokio::spawn(async move {
            let result = discord
                .voters(&guild, &channel, &id, answer, after.as_deref(), limit)
                .await
                .map(chat_reactors)
                .map_err(|error| {
                    tracing::warn!(error = format!("{error:#}"), "could not list voters");
                    format!("Couldn't load who voted: {error}")
                });
            let _ = events.send(Event::Reactors {
                room,
                item,
                key,
                after,
                limit,
                result,
            });
        });
    }

    /// The loaded message `item` names, when it has a poll.
    fn poll_message(&self, item: &str) -> Option<&Message> {
        self.sent_message(item)
            .filter(|message| message.poll.is_some())
    }

    pub fn picture(&mut self, url: String, picture: Option<Arc<Picture>>) {
        self.fetching.remove(&url);
        // One that finished after the channel closed and gave it up.
        if !self.requested.contains(&url) {
            return;
        }
        // A first frame, or one less sharp, stays when the whole fails.
        if picture.is_none() && matches!(self.pictures.get(&url), Some(Some(_))) {
            self.requested.remove(&url);
            return;
        }
        if let Some(picture) = &picture {
            self.previews
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .insert(url.clone(), picture.clone());
        }
        self.render_with(&url);
        self.pictures.insert(url, picture);
    }

    /// As [`Self::picture`], of what Data Saver fetched less of than the
    /// whole. One that comes once it's off shows until the whole does, and
    /// isn't kept in its place; the whole is asked for as the channel is
    /// next published ([`Self::follow_saver`]), or was already.
    pub(super) fn light_picture(&mut self, url: String, picture: Option<Arc<Picture>>) {
        // Else what's on its way is the whole one.
        if self.saving {
            self.fetching.remove(&url);
        }
        if !self.requested.contains(&url) {
            return;
        }
        let shows = matches!(self.pictures.get(&url), Some(Some(_)));
        if !self.saving || !crate::data_saver::on() {
            if picture.is_some() && !shows {
                self.render_with(&url);
                self.pictures.insert(url, picture);
            } else if self.saving && !shows {
                // Held back, not failed.
                self.requested.remove(&url);
            }
            return;
        }
        if picture.is_none() && shows {
            self.requested.remove(&url);
            return;
        }
        if let Some(picture) = &picture {
            self.previews
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .insert_light(url.clone(), picture.clone());
        }
        self.render_with(&url);
        self.pictures.insert(url, picture);
    }

    /// Asks for the previews at the scale of the display the window is on
    /// now, when it's sharper than the one they were asked for at. Those on
    /// screen show as they are until the sharper ones come.
    fn sharpen(&mut self, discord: &Discord, done: &UnboundedSender<Done>) {
        let scale = backcord_discord::message::picture_scale();
        let sharper = scale > self.scale;
        self.scale = scale;
        if !sharper {
            return;
        }
        self.hand_over_own();
        let mut again = Vec::new();
        let kept = self.latest.iter_mut().flat_map(|run| &mut run.messages);
        for (order, message) in self.shown.messages.iter_mut().chain(kept) {
            for attachment in &mut message.attachments {
                let Some((earlier, url)) = attachment.sharpen() else {
                    continue;
                };
                self.rendered.remove(order);
                if self.visible.contains(order)
                    && let Some(Some(picture)) = self.pictures.get(&earlier).cloned()
                {
                    self.pictures.insert(url.clone(), Some(picture));
                    again.push(url);
                }
            }
        }
        for url in again {
            self.fetch_picture(discord, done, url);
        }
    }

    /// The display is sharper: the pictures from the person's own files were
    /// decoded for the one before, so they show only until Discord's come, as
    /// the previews that came from it do. A row whose own is still decoding is
    /// made anew, to ask for Discord's.
    pub(super) fn hand_over_own(&mut self) {
        let mut handed = Vec::new();
        for (order, message) in &self.shown.messages {
            for (at, attachment) in message.attachments.iter().enumerate() {
                if self.own.of(message, at) == Own::Coming {
                    self.rendered.remove(order);
                }
                if let Own::Whole(picture) = self.own.of(message, at)
                    && let Some(url) = &attachment.preview_url
                {
                    handed.push((url.clone(), picture.clone()));
                }
            }
        }
        for (url, picture) in handed {
            self.requested.insert(url.clone());
            self.pictures.insert(url, Some(picture));
        }
        self.own.sharper();
    }

    /// Data Saver went off: the previews on screen, its lighter copies, are
    /// asked for whole, and show as they are until those come.
    fn follow_saver(&mut self, discord: &Discord, done: &UnboundedSender<Done>) {
        for url in self.saver_went_off() {
            self.fetch_picture(discord, done, url);
        }
    }

    /// The previews on screen to ask for whole, once as Data Saver goes off,
    /// each showing as it is until then. What it still fetches is called off,
    /// and the rows are made anew: publishing asks for what they lack.
    pub(super) fn saver_went_off(&mut self) -> HashSet<String> {
        let saving = crate::data_saver::on();
        if !std::mem::replace(&mut self.saving, saving) || saving {
            return HashSet::new();
        }
        for (url, fetch) in self.fetching.drain() {
            fetch.task.abort();
            self.requested.remove(&url);
        }
        let mut again = HashSet::new();
        for (order, message) in &self.shown.messages {
            if !self.visible.contains(order) {
                continue;
            }
            // The message as its row was made from it ([`Self::render`]).
            let (opened, _) = crate::security::opened_message(message, &self.channel);
            let message = opened.as_ref().unwrap_or(message);
            let fake = crate::fake_nitro::shown_message(message);
            let message = fake.as_ref().unwrap_or(message);
            // Made anew, it asks for what it shows nothing of yet.
            let row = self.rendered.remove(order);
            for (index, attachment) in message.attachments.iter().enumerate() {
                // The person's own file is whole.
                if matches!(self.own.of(message, index), Own::Whole(_) | Own::Coming) {
                    continue;
                }
                let (preview, still) = (&attachment.preview_url, &attachment.still_url);
                // One the row took from the shared previews, which let go of
                // it now, shows on as the channel's own.
                let shows = row
                    .as_ref()
                    .and_then(|row| row.attachments.get(index)?.preview.clone());
                if let Some(picture) = shows {
                    let moves = picture.animation.is_some();
                    let of = still.as_ref().filter(|_| !moves).or(preview.as_ref());
                    if let Some(url) = of
                        && !matches!(self.pictures.get(url), Some(Some(_)))
                    {
                        self.pictures.insert(url.clone(), Some(picture));
                    }
                }
                for url in preview.iter().chain(still) {
                    self.requested.remove(url);
                    match self.pictures.get(url) {
                        Some(Some(_)) => {
                            again.insert(url.clone());
                        }
                        // A GIF's video that wasn't fetched isn't one that
                        // failed.
                        Some(None) => {
                            self.pictures.remove(url);
                        }
                        None => {}
                    }
                }
            }
        }
        again
    }

    /// Forgets the previews, and the originals of replies and forwards, that
    /// failed, so those on screen are asked for again the next time it's
    /// published. Whether there were any.
    pub(super) fn retry_failed(&mut self) -> bool {
        let failed: Vec<String> = self
            .pictures
            .iter()
            // One no longer asked for shows its first frame alone.
            .filter(|(url, picture)| picture.is_none() || !self.requested.contains(*url))
            .map(|(url, _)| url.clone())
            .collect();
        for url in &failed {
            self.pictures.remove(url);
            self.requested.remove(url);
            self.render_with(url);
        }
        let before = self.originals.len() + self.sources.len();
        for (order, message) in &self.shown.messages {
            if let Some(DiscordReply::Unknown { id }) = &message.reply
                && self.originals.get(id) == Some(&true)
            {
                self.rendered.remove(order);
            }
        }
        self.originals.retain(|_, failed| !*failed);
        self.sources
            .retain(|_, said| !matches!(said, ForwardAuthor::Failed));
        !failed.is_empty() || self.originals.len() + self.sources.len() < before
    }

    /// The first frame of a moving preview still downloading: it shows
    /// until the whole comes. Whether it changed anything: one whose row
    /// left the view, or that came after the whole, doesn't.
    pub(super) fn first_frame(&mut self, url: String, frame: Arc<Picture>) -> bool {
        if let Some(fetch) = self.fetching.get_mut(&url) {
            fetch.frame = Some(frame.clone());
        }
        if !self.requested.contains(&url) || self.pictures.contains_key(&url) {
            return false;
        }
        self.render_with(&url);
        self.pictures.insert(url, Some(frame));
        true
    }

    /// The messages showing the picture at `url` render again.
    fn render_with(&mut self, url: &str) {
        for (order, message) in &self.shown.messages {
            if message.attachments.iter().any(|attachment| {
                attachment.preview_url.as_deref() == Some(url)
                    || attachment.still_url.as_deref() == Some(url)
            }) {
                self.rendered.remove(order);
            }
        }
    }

    /// Drops the previous view's decoded handles and asks only for media in
    /// the new view. Cached previews can return without reading their files.
    pub(super) fn visible(&mut self, items: Vec<String>) -> bool {
        let visible: HashSet<_> = items
            .iter()
            .filter_map(|item| discord::item_order(item))
            .collect();
        if self.visible == visible {
            return false;
        }
        let before = std::mem::replace(&mut self.visible, visible);
        let shows: HashSet<&str> = self
            .visible
            .iter()
            .filter_map(|order| self.shown.messages.get(order)?.nonce.as_deref())
            .collect();
        let pending = &self.pending;
        self.own.in_view(&shows, |nonce| {
            pending.iter().any(|pending| pending.nonce == nonce)
        });
        let urls: HashSet<_> = self
            .shown
            .messages
            .iter()
            .filter(|(order, _)| self.visible.contains(order))
            .flat_map(|(_, message)| &message.attachments)
            .flat_map(|attachment| attachment.preview_url.iter().chain(&attachment.still_url))
            .collect();
        self.pictures.retain(|url, _| urls.contains(url));
        self.requested.retain(|url| urls.contains(url));
        // Those scrolled past give their turns to those that show, but a few
        // large ones nearly in, which go on to the disk: called off, all
        // that came would download again.
        let mut finishing = 0;
        self.fetching.retain(|url, fetch| {
            if urls.contains(url) {
                return true;
            }
            let goes_on =
                finishing < FINISHING && fetch.most_in.load(std::sync::atomic::Ordering::Relaxed);
            if goes_on {
                finishing += 1;
            } else {
                fetch.task.abort();
            }
            goes_on
        });
        // One of those back in view is waited for, not asked for again.
        for (url, fetch) in &self.fetching {
            if urls.contains(url)
                && self.requested.insert(url.clone())
                && let Some(frame) = &fetch.frame
            {
                self.pictures.insert(url.clone(), Some(frame.clone()));
            }
        }
        // Rows with a preview that came into view or went out of it render
        // again, to take theirs or let it go; the rest show the same
        // wherever the view is. Following a busy channel moves the view at
        // each message, and only the rows at its edges change.
        let moved: HashSet<_> = before
            .symmetric_difference(&self.visible)
            .copied()
            .collect();
        let shown = &self.shown.messages;
        self.rendered.retain(|order, _| {
            !moved.contains(order)
                || !shown.get(order).is_some_and(|message| {
                    message.attachments.iter().any(|attachment| {
                        attachment.preview_url.is_some() || attachment.still_url.is_some()
                    })
                })
        });
        true
    }

    /// The originals to ask Discord for, of the replies on screen Discord
    /// said nothing about. One already loaded, or deleted while the channel
    /// was open, needs no asking.
    pub(super) fn originals_wanted(&mut self) -> Vec<String> {
        let wanted: HashSet<String> = self
            .visible
            .iter()
            .filter_map(|order| match &self.shown.messages.get(order)?.reply {
                Some(DiscordReply::Unknown { id })
                    if !id.is_empty() && !self.originals.contains_key(id) =>
                {
                    Some(id.clone())
                }
                _ => None,
            })
            .collect();
        wanted
            .into_iter()
            .filter(|id| {
                let order = id.parse().unwrap_or_default();
                let known = if self.deleted.contains(&order) {
                    Some(DiscordReply::Deleted)
                } else {
                    self.message(order).map(DiscordReply::quoting)
                };
                self.originals.insert(id.clone(), false);
                match known {
                    Some(known) => {
                        self.original(id, Ok(Some(known)));
                        false
                    }
                    None => true,
                }
            })
            .collect()
    }

    /// Asks Discord who wrote the originals of the forwards on screen, one
    /// after another, each once.
    fn load_sources(&mut self, discord: &Discord, done: &UnboundedSender<Done>) {
        let wanted: Vec<backcord_discord::message::ForwardSource> = self
            .visible
            .iter()
            .filter_map(|order| {
                let message = self.shown.messages.get(order)?;
                message.forward_source.as_deref().cloned()
            })
            .filter(|source| !self.sources.contains_key(&source.message))
            .collect();
        if wanted.is_empty() {
            return;
        }
        for source in &wanted {
            self.sources
                .insert(source.message.clone(), ForwardAuthor::Asked);
        }
        let (discord, done, room) = (discord.clone(), done.clone(), self.room.clone());
        self.tasks.spawn(async move {
            for source in wanted {
                let guild = source
                    .guild
                    .as_deref()
                    .unwrap_or(backcord_discord::ready::PRIVATE);
                let said = match discord
                    .original(guild, &source.channel, &source.message)
                    .await
                {
                    Ok(Some(DiscordReply::Message {
                        author_id, author, ..
                    })) => ForwardAuthor::By(discord.name(guild, &author_id).unwrap_or(author)),
                    Err(error) if !backcord_discord::api::lasting_refusal(&error) => {
                        ForwardAuthor::Failed
                    }
                    _ => ForwardAuthor::Unsaid,
                };
                let _ = done.send(Done::Source {
                    room: room.clone(),
                    id: source.message,
                    said,
                });
            }
        });
    }

    /// Who wrote a forward's original, as Discord said: its forwards show it.
    pub(super) fn source(&mut self, id: &str, said: ForwardAuthor) {
        if matches!(said, ForwardAuthor::Failed) && self.visible.is_empty() {
            // Closed meanwhile: opening it again asks again.
            self.sources.remove(id);
            return;
        }
        let named = matches!(said, ForwardAuthor::By(_));
        self.sources.insert(id.to_owned(), said);
        if !named {
            return;
        }
        let forwards = |message: &Message| {
            message
                .forward_source
                .as_ref()
                .is_some_and(|source| source.message == id)
        };
        for run in std::iter::once(&mut self.shown).chain(self.latest.as_mut()) {
            for (order, _) in run.messages.iter().filter(|(_, message)| forwards(message)) {
                self.rendered.remove(order);
                self.dirty = true;
            }
        }
    }

    /// Asks Discord for the originals of the replies on screen, one after
    /// another.
    fn load_originals(&mut self, discord: &Discord, done: &UnboundedSender<Done>) {
        // Offline, they wait for the publish that comes with Discord back.
        if discord.snapshots().borrow().status != Status::Online {
            return;
        }
        self.load_sources(discord, done);
        let wanted = self.originals_wanted();
        if wanted.is_empty() {
            return;
        }
        let (discord, done) = (discord.clone(), done.clone());
        let (room, guild, channel) = (self.room.clone(), self.guild.clone(), self.channel.clone());
        self.tasks.spawn(async move {
            for id in wanted {
                let result = discord
                    .original(&guild, &channel, &id)
                    .await
                    .map_err(|error| error.to_string());
                let _ = done.send(Done::Original {
                    room: room.clone(),
                    id,
                    result,
                });
            }
        });
    }

    /// What came of looking up an original: the replies quoting it show it,
    /// or that it's gone. Without an answer, they say it couldn't be loaded.
    pub(super) fn original(&mut self, id: &str, result: Result<Option<DiscordReply>, String>) {
        let quote = match result {
            Ok(original) => {
                self.originals.remove(id);
                Some(original.unwrap_or(DiscordReply::Deleted))
            }
            Err(error) => {
                tracing::debug!(%error, "a reply's original didn't load");
                // Closed meanwhile: opening it again asks again.
                if self.visible.is_empty() {
                    self.originals.remove(id);
                } else {
                    self.originals.insert(id.to_owned(), true);
                }
                None
            }
        };
        let quotes = |message: &Message| matches!(&message.reply, Some(DiscordReply::Unknown { id: original }) if original == id);
        for run in std::iter::once(&mut self.shown).chain(self.latest.as_mut()) {
            for (order, message) in run
                .messages
                .iter_mut()
                .filter(|(_, message)| quotes(message))
            {
                self.rendered.remove(order);
                if let Some(quote) = &quote {
                    message.reply = Some(quote.clone());
                    self.dirty = true;
                }
            }
        }
    }

    /// A sent message's attachment at `index` of its row's, which leaves
    /// out the pictures of links Fake Nitro shows as emoji.
    pub(super) fn attachment(
        &self,
        item: &str,
        index: usize,
    ) -> Option<&backcord_discord::message::Attachment> {
        let message = self.sent_message(item)?;
        let Some(row) = crate::fake_nitro::shown_message(message) else {
            return message.attachments.get(index);
        };
        // The row's are the message's, in order, less those left out.
        let wanted = row.attachments.get(index)?;
        let before = row.attachments[..index]
            .iter()
            .filter(|file| file.url == wanted.url)
            .count();
        message
            .attachments
            .iter()
            .filter(|file| file.url == wanted.url)
            .nth(before)
    }

    /// How long a sent voice message plays, when the attachment at `index` is
    /// its recording.
    pub(super) fn recording_ms(&self, item: &str, index: usize) -> Option<u64> {
        let voice = self.sent_message(item)?.voice.as_ref()?;
        (index == 0).then_some(voice.duration_ms)
    }

    pub fn save(
        &mut self,
        discord: &Discord,
        done: &UnboundedSender<Done>,
        item: &str,
        index: usize,
        path: PathBuf,
    ) {
        let attachment = self.attachment(item, index);
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let room = self.room.clone();
        let Some(url) = attachment.map(|attachment| attachment.url.clone()) else {
            let _ = done.send(Done::Saved {
                room,
                name,
                result: Err("That message has no file to save."),
            });
            return;
        };
        let (discord, done) = (discord.clone(), done.clone());
        tokio::spawn(async move {
            let result = download_to(&discord, &url, &path).await;
            let _ = done.send(Done::Saved { room, name, result });
        });
    }

    /// Downloads an attachment's picture for the clipboard: a GIF that plays
    /// from a video gives its still.
    pub fn copy(
        &mut self,
        discord: &Discord,
        done: &UnboundedSender<Done>,
        item: &str,
        index: usize,
    ) {
        let room = self.room.clone();
        let Some(url) = self
            .attachment(item, index)
            .map(|attachment| copied_from(attachment).to_owned())
        else {
            let _ = done.send(Done::Copied {
                room,
                picture: Err("This picture is no longer available."),
            });
            return;
        };
        let (discord, done) = (discord.clone(), done.clone());
        self.tasks.spawn(async move {
            let picture = link::download_now(&discord, &url, ORIGINAL_DOWNLOAD_BYTES)
                .await
                .map_err(|_| "BACKCORD couldn't copy this picture. Save it instead.");
            let _ = done.send(Done::Copied { room, picture });
        });
    }

    /// Downloads a text file attachment within [`chat::FILE_PREVIEW_LIMIT`]
    /// for its card's preview, keeping its start.
    pub fn preview_file(
        &mut self,
        discord: &Discord,
        done: &UnboundedSender<Done>,
        item: String,
        index: usize,
    ) {
        let room = self.room.clone();
        let found = self.attachment(&item, index).and_then(|attachment| {
            let most = crate::chat::preview_limit(&attachment.name)?;
            attachment.size.is_none_or(|size| size <= most).then(|| {
                (
                    attachment.url.clone(),
                    most,
                    crate::chat::is_zip_file(&attachment.name),
                    attachment.name.clone(),
                )
            })
        });
        let (discord, done) = (discord.clone(), done.clone());
        // More Image Formats: an SVG, BMP, ICO or TIFF, drawn as one page.
        if let Some((url, most, _, name)) = found
            .clone()
            .filter(|(_, _, _, name)| crate::image_extras::is_odd_image(name))
        {
            self.tasks.spawn(async move {
                let pages = match link::download_now(
                    &discord,
                    &url,
                    usize::try_from(most).unwrap_or(usize::MAX),
                )
                .await
                {
                    Ok(bytes) => crate::preview_worker::pages(name, bytes)
                        .await
                        .ok_or("BACKCORD can't draw this picture. Save it to open it elsewhere."),
                    Err(_) => Err("BACKCORD couldn't load this file's preview."),
                };
                let _ = done.send(Done::FilePages {
                    room,
                    item,
                    index,
                    pages,
                });
            });
            return;
        }
        let pdf = self
            .attachment(&item, index)
            .is_some_and(|attachment| crate::chat::is_pdf_file(&attachment.name));
        if pdf && let Some((url, most, _, name)) = found {
            self.tasks.spawn(async move {
                let pages = match link::download_now(
                    &discord,
                    &url,
                    usize::try_from(most).unwrap_or(usize::MAX),
                )
                .await
                {
                    Ok(bytes) => crate::preview_worker::pages(name, bytes)
                        .await
                        .ok_or("BACKCORD can't draw this PDF. Save it to open it elsewhere."),
                    Err(_) => Err("BACKCORD couldn't load this file's preview."),
                };
                let _ = done.send(Done::FilePages {
                    room,
                    item,
                    index,
                    pages,
                });
            });
            return;
        }
        self.tasks.spawn(async move {
            let text = match found {
                Some((url, most, zip, name)) => {
                    let most = usize::try_from(most).unwrap_or(usize::MAX);
                    match link::download_now(&discord, &url, most).await {
                        // Unpacked in a process of its own.
                        Ok(bytes) if zip || crate::office::is_office_file(&name) => {
                            match crate::preview_worker::preview(name, bytes).await {
                                Some(crate::preview_worker::Read::Text(text, cut)) => {
                                    Ok((text, cut))
                                }
                                _ => Err("This file can't be previewed."),
                            }
                        }
                        Ok(bytes) => crate::chat::file_preview_text(&bytes)
                            .ok_or("This file can't be previewed."),
                        Err(_) => Err("BACKCORD couldn't load this file's preview."),
                    }
                }
                None => Err("This file can't be previewed."),
            };
            let _ = done.send(Done::FileText {
                room,
                item,
                index,
                text,
            });
        });
    }

    /// Downloads an image attachment at viewing size, through Discord's media
    /// proxy, and decodes it for the viewer. `ahead`, it's kept for the
    /// viewer instead, in place of the one kept before; the viewer opening
    /// on the one kept has it at once.
    pub fn view_image(
        &mut self,
        discord: &Discord,
        done: &UnboundedSender<Done>,
        (item, index): (String, usize),
        ahead: bool,
    ) {
        let room = self.room.clone();
        let original = crate::extras::original_images();
        let url = self.attachment(&item, index).and_then(|attachment| {
            let view = attachment.view_url.clone();
            if original
                && view.is_some()
                && !attachment.url.is_empty()
                && !needs_proxy(&attachment.url)
            {
                Some(attachment.url.to_string())
            } else {
                view
            }
        });
        let slot = self.ahead.clone();
        let mut kept = slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let this = kept
            .as_ref()
            .filter(|kept| kept.item == item && kept.index == index);
        if ahead {
            if this.is_some() {
                return;
            }
            // The one the pointer left gives way, unless the viewer waits
            // for it.
            if let Some(left) = kept.take()
                && !left.wanted.load(std::sync::atomic::Ordering::Relaxed)
            {
                left.task.abort();
            }
        } else if let Some(this) = this {
            if let Some(picture) = this.picture.clone() {
                let _ = done.send(Done::Image {
                    room,
                    item,
                    index,
                    picture: Ok(picture),
                });
            } else {
                // It's on its way already, and goes to the viewer when it
                // comes, rather than downloading twice.
                this.wanted
                    .store(true, std::sync::atomic::Ordering::Relaxed);
                this.now.notify_one();
            }
            return;
        }
        let Some(url) = url else {
            if !ahead {
                let _ = done.send(Done::Image {
                    room,
                    item,
                    index,
                    picture: Err("This image is no longer available."),
                });
            }
            return;
        };
        let wanted = Arc::new(std::sync::atomic::AtomicBool::new(!ahead));
        let now = Arc::new(tokio::sync::Notify::new());
        let (whose, asked, hurry) = ((item.clone(), index), wanted.clone(), now.clone());
        let ahead_slot = slot.clone();
        let (discord, done) = (discord.clone(), done.clone());
        let task = self.tasks.spawn(async move {
            // A pointer only passing over asks for nothing; a click ends
            // the wait.
            if ahead {
                let _ = tokio::time::timeout(AHEAD_WAIT, hurry.notified()).await;
            }
            // An original is fetched whole and kept twice as sharp as the
            // proxy's copy, for zooming in.
            let (most, bounds) = if original {
                (
                    ORIGINAL_DOWNLOAD_BYTES,
                    (crate::chat::VIEW_WIDTH * 2, crate::chat::VIEW_HEIGHT * 2),
                )
            } else {
                let scale = backcord_discord::message::picture_scale();
                let side = |side: u32| (f64::from(side) * scale) as u32;
                (
                    VIEW_DOWNLOAD_BYTES,
                    (
                        side(crate::chat::VIEW_WIDTH),
                        side(crate::chat::VIEW_HEIGHT),
                    ),
                )
            };
            // A download that stalled, or failed with no answer or a
            // server error, goes once more after a moment, as a network
            // blip stalled a hundred of them at once; a refusal doesn't.
            let mut fetched = link::download_now(&discord, &url, most).await;
            if fetched.as_ref().err().is_some_and(passing) {
                tokio::time::sleep(IMAGE_RETRY).await;
                fetched = link::download_now(&discord, &url, most).await;
            }
            let picture = match fetched {
                Ok(data) => tokio::task::spawn_blocking({
                    let url = url.clone();
                    move || super::render::decode(&url, &data, bounds)
                })
                .await
                .ok()
                .flatten()
                .map(Arc::new)
                .ok_or("BACKCORD can't show this image. Save it to open it elsewhere."),
                Err(error) => {
                    // The address stays out of the log: it names the attachment.
                    let status = error
                        .downcast_ref::<Refused>()
                        .map(|Refused(status)| status.as_u16());
                    let stalled = error.is::<Stalled>();
                    tracing::warn!(?status, stalled, "could not download an image to view");
                    Err(if stalled {
                        "Discord stopped sending this image. Try again."
                    } else {
                        "BACKCORD couldn't download this image from Discord. Try again."
                    })
                }
            };
            // Whether the viewer waits is read with the slot locked, so a
            // click finds the picture there, or is answered here.
            let mut kept = ahead_slot
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if ahead
                && let Some(this) = kept
                    .as_mut()
                    .filter(|kept| kept.item == item && kept.index == index)
            {
                match &picture {
                    Ok(picture) => this.picture = Some(picture.clone()),
                    // The next time it's asked for, it downloads again.
                    Err(_) => *kept = None,
                }
            }
            if asked.load(std::sync::atomic::Ordering::Relaxed) {
                let _ = done.send(Done::Image {
                    room,
                    item,
                    index,
                    picture,
                });
            }
        });
        if ahead {
            let (item, index) = whose;
            *kept = Some(Ahead {
                item,
                index,
                picture: None,
                wanted,
                now,
                task,
            });
        }
    }

    /// The channel as BACKCORD's timeline. Starts downloading image previews it
    /// lacks. Messages that didn't change since the last time come from
    /// [`OpenChannel::rendered`].
    pub fn publish(
        &mut self,
        discord: &Discord,
        done: &UnboundedSender<Done>,
    ) -> Vec<Arc<ChatMessage>> {
        while self.tasks.try_join_next().is_some() {}
        self.sharpen(discord, done);
        self.follow_saver(discord, done);
        self.load_originals(discord, done);
        self.own.ask(&self.room, &mut self.tasks, done);
        let snapshot = discord.snapshots().borrow().clone();
        let me = snapshot.user_id.clone().unwrap_or_default();
        let server = snapshot
            .servers
            .iter()
            .find(|server| server.id == self.guild)
            .cloned();
        let (may_pin, may_forward, deletes, publishes) = self.rights(server.as_ref(), &me);
        let rendering = Rendering {
            names: discord.names_version_in(&self.guild),
            me: me.clone(),
            blocked: snapshot.blocked.clone(),
            server: server.clone(),
            may_pin,
            may_forward,
            deletes,
            publishes,
            scams: crate::security::scam_version(),
            secrets: crate::security::secret_version(),
            role_colors: crate::extras::role_colors_everywhere(),
        };
        if !rendering.alike(&self.rendered_with) {
            self.rendered.clear();
        }
        self.rendered_with = rendering;
        let server = server.as_ref();
        let mut wanted = Vec::new();
        // Messages waiting to send show after the newest, not after a window.
        let pending = if self.detached() {
            &[][..]
        } else {
            &self.pending[..]
        };
        let mut rows = Vec::with_capacity(self.shown.messages.len() + pending.len());
        let mut kept = std::mem::take(&mut self.rendered);
        for (order, message) in &self.shown.messages {
            // Its row's id, written out only for a row made anew.
            let (prefix, key) = match &message.nonce {
                Some(nonce) if self.sent.contains(nonce) => ("n:", nonce),
                _ => ("d:", &message.id),
            };
            let row = match kept.remove(order) {
                // A thread it leads to changes apart from the message.
                Some(row)
                    if row.id.strip_prefix(prefix) == Some(key.as_str())
                        && row.thread
                            == self.thread_link(server.map(|server| &**server), message) =>
                {
                    row
                }
                _ => {
                    let id = format!("{prefix}{key}");
                    let mut lacks = Vec::new();
                    let row = self.render(discord, &snapshot, server, message, id, &mut lacks);
                    wanted.extend(lacks.into_iter().map(|url| (*order, url)));
                    Arc::new(row)
                }
            };
            self.rendered.insert(*order, Arc::clone(&row));
            rows.push(row);
        }
        for (pending, delivery) in pending.iter().zip(self.standing()) {
            // Laid out as the message that will come back, so nothing in it
            // changes when it does.
            let sent = Message {
                id: pending.nonce.clone(),
                author_id: me.clone(),
                author: "You".into(),
                content: pending.body.clone(),
                flags: if pending.options.silent { SILENT } else { 0 },
                reply: pending
                    .reply
                    .as_ref()
                    .and_then(|id| self.message(id.parse().unwrap_or_default()))
                    .map(DiscordReply::quoting),
                ..Message::default()
            };
            let id = format!("n:{}", pending.nonce);
            let mut lacks = Vec::new();
            let row = self.render(discord, &snapshot, server, &sent, id.clone(), &mut lacks);
            wanted.extend(lacks.into_iter().map(|url| (sent.order(), url)));
            rows.push(Arc::new(ChatMessage {
                item: id,
                delivery,
                refused: pending.refused.clone(),
                upload: pending.upload.filter(|_| delivery == Delivery::Sending),
                can_reply: false,
                can_delete: false,
                can_react: false,
                can_pin: false,
                can_publish: false,
                attachments: pending
                    .files
                    .iter()
                    .enumerate()
                    .map(|(at, file)| {
                        // A picture shows as it will once Discord has it.
                        let own = self.own.file(&pending.nonce, at);
                        Attachment {
                            name: file.name.clone(),
                            size: Some(file.size),
                            image: own.is_some(),
                            dimensions: own.map(|own| own.size),
                            preview: own.and_then(|own| own.picture.clone()),
                            preview_failed: false,
                            placeholder: None,
                            shown_size: own.map(|own| {
                                let (width, height) = own.size;
                                let (most, tallest) =
                                    (crate::chat::PREVIEW_WIDTH, crate::chat::PREVIEW_HEIGHT);
                                crate::chat::fit(width, height, most, tallest)
                            }),
                            placement: Placement::Message,
                            gif: None,
                            url: None,
                            spoiler: file.spoiler,
                            video: false,
                            description: file.description.clone(),
                            ..Default::default()
                        }
                    })
                    .collect(),
                ..row
            }));
        }
        // Those mentioned with no name yet: the rows show it once it comes.
        discord.ask_unnamed(&self.guild);
        let newest = self
            .shown
            .messages
            .last_key_value()
            .map(|(order, _)| *order);
        for url in in_view_first(wanted, &self.visible, newest) {
            self.fetch_picture(discord, done, url);
        }
        rows
    }

    /// A loaded message as the timeline shows it, with `id` for its row.
    /// Previews it lacks go in `wanted`.
    fn render(
        &self,
        discord: &Discord,
        snapshot: &Snapshot,
        server: Option<&MarkedServer>,
        message: &Message,
        id: String,
        wanted: &mut Vec<String>,
    ) -> ChatMessage {
        // Encrypted Messages opens those its chat's password opens.
        let (opened, sealed) = crate::security::opened_message(message, &self.channel);
        let message = opened.as_ref().unwrap_or(message);
        // Fake Nitro shows links to emoji as emoji.
        let shown = crate::fake_nitro::shown_message(message);
        let message = shown.as_ref().unwrap_or(message);
        let me = snapshot.user_id.as_deref().unwrap_or_default();
        crate::extras::note_me(me);
        let name = |user: &str, fallback: &str| {
            discord
                .name(&self.guild, user)
                .unwrap_or_else(|| fallback.to_owned())
        };
        let own = message.author_id == me;
        let author = name(&message.author_id, &message.author);
        let marks = server.map(|server| &*server.marks);
        let server = server.map(|server| &*server.server);
        let (body, mentions) = rendered(discord, server, &message.content);
        let (body, notice) = match notice_line(
            discord,
            server,
            (!me.is_empty()).then_some(me),
            message,
            &author,
        ) {
            Some((line, notice)) => (line, Some(notice)),
            None => (body, None),
        };
        let attachments = message
            .attachments
            .iter()
            .enumerate()
            .map(|(at, attachment)| {
                let mut preview_of = |url: &String| match self.pictures.get(url) {
                    Some(picture) => Some(picture.clone()),
                    None => {
                        if !self.visible.contains(&message.order()) {
                            return None;
                        }
                        if let Some(picture) = self
                            .previews
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                            .get(url)
                        {
                            return Some(Some(picture));
                        }
                        wanted.push(url.clone());
                        None
                    }
                };
                // One sent from here shows from its own file, and isn't
                // asked for.
                let of_discord = attachment.preview_url.as_ref();
                let mut preview = match self.own.of(message, at) {
                    Own::Whole(picture) => Some(Some(picture.clone())),
                    Own::Coming => None,
                    Own::Frame(frame) => of_discord
                        .and_then(&mut preview_of)
                        .or_else(|| Some(Some(frame.clone()))),
                    Own::No => of_discord.and_then(&mut preview_of),
                };
                // A GIF's video that can't be shown gives way to its
                // picture, which shows while the video comes too, as
                // Discord's poster does: its first picture, often smaller.
                if let Some(still) = &attachment.still_url {
                    match preview {
                        Some(None) => preview = preview_of(still),
                        None if attachment.preview_url.is_some() => {
                            if let Some(Some(picture)) = preview_of(still) {
                                preview = Some(Some(picture));
                            }
                        }
                        _ => {}
                    }
                }
                // Drawn in view alone, as previews are: until its preview
                // comes, and a still's until the copy at its place's size
                // is made.
                let waits = match &preview {
                    None => true,
                    Some(Some(picture)) => picture.animation.is_none(),
                    Some(None) => false,
                };
                let placeholder = attachment
                    .placeholder
                    .as_deref()
                    .filter(|_| waits && self.visible.contains(&message.order()))
                    .and_then(crate::thumbhash::decode)
                    .map(Arc::new);
                Attachment {
                    name: attachment.name.clone(),
                    size: attachment.size,
                    image: attachment.image && attachment.preview_url.is_some(),
                    dimensions: attachment.dimensions,
                    // A video with no poster to come plays on black.
                    preview_failed: matches!(preview, Some(None))
                        || (attachment.video_url.is_some() && attachment.preview_url.is_none()),
                    preview: preview.flatten(),
                    placeholder,
                    shown_size: attachment.shown_size,
                    placement: match attachment.shown {
                        Shown::Message => Placement::Message,
                        Shown::Embed(index) | Shown::Poster(index) => Placement::Embed(index),
                        Shown::Thumbnail(index) => Placement::Thumbnail(index),
                        Shown::Sticker => Placement::Sticker,
                        Shown::Component(slot) => Placement::Component(slot),
                    },
                    spoiler: attachment.spoiler,
                    video: attachment.video_url.is_some(),
                    gif: super::gifs::favorite_gif(attachment),
                    url: Some(
                        attachment
                            .link_url
                            .clone()
                            .unwrap_or_else(|| attachment.url.clone()),
                    ),
                    description: attachment.description.clone(),
                    sensitive: attachment.sensitive,
                }
            })
            .collect();
        let emoji = custom_emoji(message);
        let poll = message
            .poll
            .as_ref()
            .map(|poll| chat_poll(poll, own, &emoji));
        let named = if message.embeds.is_empty() && message.components.is_empty() {
            Vec::new()
        } else {
            super::render::named_emoji(&emoji)
        };
        let embeds = message
            .embeds
            .iter()
            .map(|embed| chat_embed(discord, server, embed, &named))
            .collect();
        let cards = message
            .components
            .iter()
            .map(|card| chat_card(discord, server, card, &named))
            .collect();
        let reply = message.reply.as_ref().map(|reply| match reply {
            DiscordReply::Message {
                id,
                author_id,
                author,
                content,
            } => {
                let (body, emoji) = reply_snippet(discord, server, content);
                Reply {
                    author: name(author_id, author),
                    avatar: Some(discord.avatar(Some(&self.guild), author_id)),
                    body,
                    emoji,
                    item: Some(format!("d:{id}")),
                    color: server.and_then(|server| discord.color(server, author_id)),
                    tag: discord::server_tag(discord.server_tag(author_id)),
                }
            }
            DiscordReply::Deleted => Reply {
                author: String::new(),
                avatar: None,
                body: "The original message was deleted.".into(),
                emoji: Vec::new(),
                item: None,
                color: None,
                tag: None,
            },
            DiscordReply::Unknown { id } => Reply {
                author: String::new(),
                avatar: None,
                body: if id.is_empty() || self.originals.get(id) == Some(&true) {
                    "The original message couldn't be loaded."
                } else {
                    "Loading the original message..."
                }
                .into(),
                emoji: Vec::new(),
                item: (!id.is_empty()).then(|| format!("d:{id}")),
                color: None,
                tag: None,
            },
        });
        let timestamp = message.timestamp();
        let ordinary = message.system.is_none();
        // An answer only this account sees can only be dismissed, as in
        // Discord's client: Discord has no copy to reply to, react to, pin
        // or delete.
        let shared = !message.ephemeral;
        ChatMessage {
            id,
            sealed,
            scam_links: if crate::security::scam_links() {
                backcord_discord::scam_links::found(
                    std::iter::once(message.content.as_str()).chain(
                        message
                            .embeds
                            .iter()
                            .filter_map(|embed| embed.url.as_deref()),
                    ),
                )
            } else {
                Vec::new()
            },
            refused: None,
            upload: None,
            item: format!("d:{}", message.id),
            application_id: message.application_id.clone(),
            interaction: message
                .interaction
                .as_ref()
                .map(|interaction| interaction.id.clone()),
            used: used_command(discord, Some(&self.guild), server, message),
            flags: message.flags,
            author,
            sender: discord::sender_id(&message.author_id),
            spoilers: true,
            avatar: Some(discord.avatar(Some(&self.guild), &message.author_id)),
            decoration: discord.decoration(Some(&self.guild), &message.author_id),
            style: discord
                .style(Some(&self.guild), &message.author_id)
                .map(|style| Arc::new(style.into())),
            color: server.and_then(|server| discord.color(server, &message.author_id)),
            gradient: server.and_then(|server| discord.gradient(server, &message.author_id)),
            bot: message.bot,
            verified_bot: message.verified_bot,
            tag: discord::server_tag(discord.server_tag(&message.author_id)),
            // Discord's client marks a person, not a bot, who joined in the
            // last week, unless the server itself is that new.
            new_member: server.is_some() && !message.bot && {
                let now = crate::clock::now_ms();
                now.saturating_sub(backcord_discord::message::snowflake_ms(&self.guild))
                    >= NEW_MEMBER_MS
                    && discord
                        .joined_at(&self.guild, &message.author_id)
                        .is_some_and(|joined| now.saturating_sub(joined) < NEW_MEMBER_MS)
            },
            forwarded: message.forwarded,
            own_files: message.attachment_ids.len(),
            forwarded_from: message.forward_source.as_ref().map(|source| {
                // Where it is, and whether that opens here.
                let place = match &source.guild {
                    Some(guild) => snapshot
                        .servers
                        .iter()
                        .find(|server| server.id == *guild)
                        .map(|server| match server.server.channel_name(&source.channel) {
                            Some(name) => (format!("#{name} · {}", server.server.name), true),
                            None => (server.server.name.clone(), false),
                        }),
                    None => snapshot
                        .conversations
                        .iter()
                        .find(|conversation| conversation.id == source.channel)
                        .map(|conversation| (conversation.name.clone(), true)),
                };
                let opens = place.as_ref().is_some_and(|(_, opens)| *opens);
                let link = opens.then(|| {
                    discord::MessageLink {
                        guild: source
                            .guild
                            .clone()
                            .unwrap_or_else(|| backcord_discord::ready::PRIVATE.to_owned()),
                        channel: source.channel.clone(),
                        message: source.message.clone(),
                    }
                    .url()
                });
                let place = place.map(|(name, _)| name);
                crate::chat::ForwardedFrom {
                    link,
                    author: match self.sources.get(&source.message) {
                        Some(ForwardAuthor::By(author)) => Some(author.clone()),
                        _ => None,
                    },
                    place,
                    time: crate::clock::time(
                        backcord_discord::message::snowflake_ms(&source.message) / 1000,
                    ),
                }
            }),
            body,
            formatted: ordinary,
            time: crate::clock::time(timestamp),
            timestamp,
            own,
            edited: message.edited,
            edited_at: message.edited_at.map_or(0, |ms| ms / 1000),
            deleted: message.deleted,
            history: message
                .history
                .iter()
                .map(|before| rendered(discord, server, before).0)
                .collect(),
            blocked: snapshot.blocked.contains(&message.author_id),
            mentions_me: message.names_me(me, marks),
            replies_to_me: message.replies_to(me),
            delivery: Delivery::Sent,
            reply,
            reactions: message
                .reactions
                .iter()
                .map(|reaction| Reaction {
                    key: super::render::reaction_key(reaction, &emoji),
                    count: reaction.count,
                    mine: reaction.me,
                    burst: reaction.burst,
                    burst_mine: reaction.me_burst,
                    burst_colors: reaction
                        .burst_colors
                        .iter()
                        .filter_map(|color| burst_color(color))
                        .collect(),
                })
                .collect(),
            attachments,
            embeds,
            cards,
            mentions,
            emoji,
            can_reply: ordinary && shared,
            can_edit: own && message.editable,
            can_delete: shared && self.rendered_with.deletes.allow(message, me),
            can_react: ordinary && shared,
            can_forward: message.forwardable && self.rendered_with.may_forward,
            pinned: message.pinned,
            can_pin: ordinary && shared && self.rendered_with.may_pin,
            can_publish: ordinary
                && shared
                && message.flags & CROSSPOSTS == 0
                && match self.rendered_with.publishes {
                    Publishes::Any => true,
                    Publishes::Own => own,
                    Publishes::None => false,
                },
            thread: self.thread_link(server, message),
            poll,
            voice: chat_voice(message),
            notice,
            activity: message.activity_instance.clone(),
            game_invite: super::render::game_invite(message, own),
            sounds: super::render::sounds(message),
        }
    }

    /// The thread a message leads to, as BACKCORD knows it now if it does: its
    /// name and count change after the message.
    /// Whether a thread a shown message leads to changed apart from it: its
    /// name, its count or whether it's archived, which its link shows.
    fn links_changed(&self, snapshot: &backcord_discord::service::Snapshot) -> bool {
        let server = snapshot
            .servers
            .iter()
            .find(|server| server.id == self.guild)
            .map(|server| &*server.server);
        self.rendered.iter().any(|(order, row)| {
            row.thread.is_some()
                && self
                    .shown
                    .messages
                    .get(order)
                    .is_some_and(|message| row.thread != self.thread_link(server, message))
        })
    }

    /// Whether this account may pin and forward messages here, and whose it
    /// may delete and publish: in a DM, which has no `server`, any may be
    /// pinned and forwarded, and its own deleted.
    fn rights(&self, server: Option<&MarkedServer>, me: &str) -> (bool, bool, Deletes, Publishes) {
        use backcord_discord::ready::permission;
        let Some(server) = server else {
            return (true, true, Deletes::Own, Publishes::None);
        };
        let Some(channel) = server.server.channel(&self.channel) else {
            return (false, false, Deletes::Own, Publishes::None);
        };
        let roles = &server.marks.roles;
        let held = server.channel_permissions(channel, me, roles);
        let publishes = if !channel.announcement {
            Publishes::None
        } else if held & permission::MANAGE_MESSAGES != 0 {
            Publishes::Any
        } else if held & permission::SEND_MESSAGES != 0 {
            Publishes::Own
        } else {
            Publishes::None
        };
        (
            held & permission::PIN_MESSAGES != 0,
            server.forwards_from(channel, me, roles),
            server.deletes(channel, me, roles),
            publishes,
        )
    }

    /// Whether what this account may do with the messages changed since they
    /// were rendered, which their menus follow: a role given or taken, an
    /// overwrite, a timeout, or the thread archived. Every snapshot asks. A
    /// channel the snapshot doesn't have is going, or not known yet.
    pub(super) fn rights_changed(&self, snapshot: &backcord_discord::service::Snapshot) -> bool {
        let me = snapshot.user_id.as_deref().unwrap_or_default();
        let with = &self.rendered_with;
        snapshot
            .servers
            .iter()
            .find(|server| server.id == self.guild)
            .filter(|server| server.server.channel(&self.channel).is_some())
            .is_some_and(|server| {
                self.rights(Some(server), me)
                    != (with.may_pin, with.may_forward, with.deletes, with.publishes)
            })
    }

    /// Whether the messages shown are out of date with `snapshot`, though
    /// none of them changed.
    pub(super) fn outdated(&self, snapshot: &backcord_discord::service::Snapshot) -> bool {
        self.loaded && (self.rights_changed(snapshot) || self.links_changed(snapshot))
    }

    fn thread_link(
        &self,
        server: Option<&backcord_discord::ready::Server>,
        message: &Message,
    ) -> Option<ThreadLink> {
        let link = message.thread.as_ref()?;
        let known =
            server.and_then(|server| server.threads.iter().find(|known| known.id == link.id));
        let details = known.and_then(|known| known.thread.as_deref());
        Some(ThreadLink {
            room: discord::room_id(&self.guild, &link.id),
            name: known.map_or_else(|| link.name.clone(), |known| known.name.clone()),
            // A notice of a thread doesn't carry its count.
            messages: details
                .map(|details| details.messages)
                .or((message.system.is_none()).then_some(link.messages)),
            archived: details.map_or(link.archived, |details| details.archived),
        })
    }

    fn fetch_picture(&mut self, discord: &Discord, done: &UnboundedSender<Done>, url: String) {
        if !self.requested.insert(url.clone()) {
            return;
        }
        let (discord, done) = (discord.clone(), done.clone());
        let room = self.room.clone();
        let asked = url.clone();
        let saving = self.saving;
        let most_in = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let most = most_in.clone();
        let task = self.tasks.spawn(async move {
            let (early, at, whose) = (done.clone(), room.clone(), url.clone());
            let show = move |frame| {
                let _ = early.send(Done::FirstFrame {
                    room: at.clone(),
                    url: whose.clone(),
                    frame,
                });
            };
            let (picture, light) =
                super::render::preview_coming(&discord, &url, saving, &most, show).await;
            let _ = done.send(Done::Picture {
                room,
                url,
                picture,
                light,
            });
        });
        let fetch = Fetch {
            task,
            most_in,
            frame: None,
        };
        self.fetching.insert(asked, fetch);
    }
}

/// What rendering a message depends on besides the message and its
/// previews: the names known, who this account is and blocks, the server's
/// roles and channels, which mentions show by name, and this account's roles
/// there and the mentions it suppresses, which decide which mention it.
#[derive(Default)]
pub(super) struct Rendering {
    pub(super) names: u64,
    pub(super) me: String,
    pub(super) blocked: Arc<[String]>,
    pub(super) server: Option<MarkedServer>,
    /// This account may pin messages here: anyone may in a DM.
    pub(super) may_pin: bool,
    /// This account may forward messages from here: anyone may from a DM.
    pub(super) may_forward: bool,
    /// Whose messages this account may delete here.
    pub(super) deletes: Deletes,
    /// Whose messages this account may publish here.
    pub(super) publishes: Publishes,
    /// Link Scams' list, as [`crate::security::scam_version`] counts it.
    pub(super) scams: u32,
    /// Encrypted Messages' passwords, as
    /// [`crate::security::secret_version`] counts them.
    pub(super) secrets: u32,
    /// Role Colors Everywhere: members' mentions in their role's colour.
    pub(super) role_colors: bool,
}

/// Whose messages this account may publish in an announcement channel, as
/// Discord's client lets it: anyone's with Manage Messages, its own with
/// Send Messages, none elsewhere.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Publishes {
    #[default]
    None,
    Own,
    Any,
}

/// The flags of a message published (CROSSPOSTED) or that came from a
/// followed channel (IS_CROSSPOST), which can't be published.
const CROSSPOSTS: u64 = 1 << 0 | 1 << 1;

impl Rendering {
    /// Whether messages render the same with either. A server's marks change
    /// with its channels' unread state, which messages don't show.
    pub(super) fn alike(&self, other: &Self) -> bool {
        fn channels(
            server: &backcord_discord::ready::Server,
        ) -> impl Iterator<Item = (&String, &String)> {
            server
                .text_channels
                .iter()
                .chain(&server.voice_channels)
                .map(|channel| (&channel.id, &channel.name))
        }
        let server = match (&self.server, &other.server) {
            (Some(one), Some(other)) => {
                let (marks, others) = (&one.marks, &other.marks);
                (Arc::ptr_eq(&one.server, &other.server)
                    || (one.role_names == other.role_names
                        && one.role_colors == other.role_colors
                        && one.role_gradients == other.role_gradients
                        && channels(one).eq(channels(other))))
                    && (Arc::ptr_eq(marks, others)
                        || (marks.roles == others.roles
                            && marks.suppress_everyone == others.suppress_everyone
                            && marks.suppress_roles == others.suppress_roles))
            }
            (one, other) => one.is_none() && other.is_none(),
        };
        self.names == other.names
            && self.me == other.me
            && self.blocked == other.blocked
            && self.may_pin == other.may_pin
            && self.may_forward == other.may_forward
            && self.deletes == other.deletes
            && self.publishes == other.publishes
            && self.scams == other.scams
            && self.secrets == other.secrets
            && self.role_colors == other.role_colors
            && server
    }
}

/// The name a file goes to Discord under. Discord marks a spoiler by its name
/// starting `SPOILER_`, as its own client sends one.
/// How many times Send Queue lets a message wait and go again before it
/// fails as it would without it.
pub(super) const QUEUE_TRIES: u32 = 5;
/// The longest Send Queue waits for a message; Discord asking longer fails
/// it at once, as without Send Queue.
pub(super) const QUEUE_LONGEST: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// How long a message Discord held back for `asked` waits before going
/// again, after `tries` waits: none when Send Queue is off, Discord didn't
/// ask to wait, or it shouldn't wait any more.
pub(super) fn queue_wait(
    on: bool,
    tries: u32,
    asked: Option<std::time::Duration>,
) -> Option<std::time::Duration> {
    asked.filter(|wait| on && tries < QUEUE_TRIES && *wait <= QUEUE_LONGEST)
}

/// How long after a send with no answer it may go again. Discord gives back
/// the message it already took for a nonce of the last few minutes; later
/// it could post it twice.
const NONCE_KEPT: std::time::Duration = std::time::Duration::from_secs(2 * 60);

/// A shorter [`NONCE_KEPT`] for the test that waits it out, in milliseconds;
/// 0 for the real one.
#[cfg(test)]
pub(super) static NONCE_KEPT_HERE: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

fn nonce_kept() -> std::time::Duration {
    #[cfg(test)]
    {
        let here = NONCE_KEPT_HERE.load(std::sync::atomic::Ordering::Relaxed);
        if here > 0 {
            return std::time::Duration::from_millis(here);
        }
    }
    NONCE_KEPT
}

/// How long a message waits, after `tries` waits, before it tries the
/// connection again: a second, then twice as long each time, to half a
/// minute.
pub(super) fn offline_pause(tries: u32) -> std::time::Duration {
    std::time::Duration::from_secs(1 << tries.min(5)).min(std::time::Duration::from_secs(30))
}

/// What a message that waited for a connection does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum After {
    /// It goes again.
    Again,
    /// It waited too long, or the connection is gone for good: it fails.
    TooLate,
    /// The account left, as when BACKCORD quits: the next start shows it as
    /// not sent, if it was kept.
    Left,
}

/// A message's wait for a connection.
pub(super) struct Offline {
    states: watch::Receiver<Arc<Snapshot>>,
    sends: Sends,
    /// When it stops waiting.
    until: tokio::time::Instant,
    /// When it last went to Discord, by [`crate::clock::since_boot`].
    went: Duration,
    /// When Discord no longer knows its nonce, by the same clock, once it may
    /// have taken it: Linux's `Instant`, as `until` is, leaves out the time
    /// the computer slept, and Discord doesn't.
    nonce_ends: Option<Duration>,
    tries: u32,
    /// Discord may have taken it already.
    unsure: bool,
    /// How many times its files were lost on their way.
    uploads: u32,
}

/// How many times a message's files go again after they were lost on their
/// way, so a storage that can't be reached isn't sent them for an hour.
const UPLOAD_TRIES: u32 = 5;

impl Offline {
    /// One that waits up to [`waiting::LONGEST`] from now.
    pub(super) fn new(states: watch::Receiver<Arc<Snapshot>>, sends: Sends) -> Self {
        Self {
            states,
            sends,
            until: tokio::time::Instant::now() + waiting::LONGEST,
            went: crate::clock::since_boot(),
            nonce_ends: None,
            tries: 0,
            unsure: false,
            uploads: 0,
        }
    }

    /// It goes to Discord now, at the time given back.
    pub(super) fn attempt(&mut self) -> tokio::time::Instant {
        self.went = crate::clock::since_boot();
        tokio::time::Instant::now()
    }

    /// Its send, made at `attempted`, was `lost`.
    pub(super) fn lost(&mut self, lost: Lost, attempted: tokio::time::Instant) {
        match lost {
            Lost::Unreached => {}
            Lost::Unsure => {
                self.unsure = true;
                self.until = self.until.min(attempted + nonce_kept());
                let ends = self.went + nonce_kept();
                self.nonce_ends = Some(self.nonce_ends.map_or(ends, |before| before.min(ends)));
            }
            Lost::Upload => {
                self.uploads += 1;
                if self.uploads > UPLOAD_TRIES {
                    self.until = tokio::time::Instant::now();
                }
            }
        }
    }

    /// Discord asked to wait for `wait`, which doesn't count as time without
    /// a connection: whether it may go after it. One Discord may have taken
    /// before goes only while its nonce counts.
    pub(super) fn held(&mut self, wait: Duration) -> bool {
        if self.unsure {
            return wait < self.left();
        }
        self.until += wait;
        true
    }

    /// How long it may still wait.
    pub(super) fn left(&self) -> Duration {
        let left = self
            .until
            .saturating_duration_since(tokio::time::Instant::now());
        self.nonce_ends.map_or(left, |ends| {
            left.min(ends.saturating_sub(crate::clock::since_boot()))
        })
    }

    /// Whether Discord may have it and its nonce no longer counts: going
    /// now, it could post it twice. A wait the computer slept through ends
    /// with both its pause and its time over, and the pause is seen first.
    pub(super) fn too_late(&self) -> bool {
        self.unsure && self.left().is_zero()
    }

    /// Waits until the message may go again, or shouldn't any more.
    pub(super) async fn wait(&mut self) -> After {
        let pause = offline_pause(self.tries);
        self.tries += 1;
        let states = &mut self.states;
        let back = async {
            tokio::time::sleep(pause).await;
            // An account that left no longer tells how it is.
            states.has_changed().is_ok()
                && states
                    .wait_for(|snapshot| snapshot.status == Status::Online)
                    .await
                    .is_ok()
        };
        tokio::select! {
            biased;
            () = self.sends.over() => After::Left,
            back = tokio::time::timeout_at(self.until, back) => match back {
                Ok(true) => After::Again,
                Ok(false) | Err(_) => After::TooLate,
            },
        }
    }
}

/// Why a message didn't go.
pub(super) struct Unsent {
    pub(super) error: String,
    /// How long Discord asked to wait, if it did.
    pub(super) asked: Option<std::time::Duration>,
    /// It failed for want of a connection.
    pub(super) lost: Option<Lost>,
    /// Discord may have refused it for the uploads it named.
    files_refused: bool,
}

impl Unsent {
    /// Something here kept it from going.
    fn here(error: String) -> Self {
        Self {
            error,
            asked: None,
            lost: None,
            files_refused: false,
        }
    }
}

/// A file of a message going: its path, its name, whether it's a spoiler and
/// its description.
type GoingFile = (PathBuf, String, bool, Option<String>);

/// Sends a message once: Discord's message, or why not. The files `kept` has
/// from an earlier try don't go again, unless Discord no longer has them.
#[allow(
    clippy::too_many_arguments,
    reason = "what a message is made of, as start_send has it"
)]
pub(super) async fn send_once(
    discord: &Discord,
    guild: &str,
    channel: &str,
    nonce: &str,
    body: &str,
    reply: Option<&str>,
    options: SendOptions,
    files: &[GoingFile],
    voice: Option<crate::chat::VoiceClip>,
    progress: Option<&Arc<backcord_discord::upload_progress::Progress>>,
    kept: Option<&backcord_discord::api::Kept>,
) -> Result<Message, Unsent> {
    let mut earlier = kept.filter(|kept| kept.any());
    loop {
        let sent = send_with_files(
            discord,
            guild,
            channel,
            nonce,
            body,
            reply,
            options,
            files,
            voice.clone(),
            progress,
            kept,
        )
        .await;
        match (&sent, earlier.take()) {
            // Once, with all of them sent afresh, as each try used to.
            (Err(failure), Some(kept)) if failure.files_refused => kept.let_go(),
            _ => return sent,
        }
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "what a message is made of, as start_send has it"
)]
async fn send_with_files(
    discord: &Discord,
    guild: &str,
    channel: &str,
    nonce: &str,
    body: &str,
    reply: Option<&str>,
    options: SendOptions,
    files: &[GoingFile],
    voice: Option<crate::chat::VoiceClip>,
    progress: Option<&Arc<backcord_discord::upload_progress::Progress>>,
    kept: Option<&backcord_discord::api::Kept>,
) -> Result<Message, Unsent> {
    let failed = |error: anyhow::Error| Unsent {
        files_refused: backcord_discord::api::files_refused(&error),
        asked: backcord_discord::api::slow_down(&error),
        lost: backcord_discord::api::lost(&error),
        error: error.to_string(),
    };
    let mut preparing = Vec::with_capacity(files.len());
    for (at, file) in files.iter().enumerate() {
        preparing.push(going(at, file, voice.is_some(), kept));
    }
    let mut read = two_at_a_time(preparing).await.map_err(Unsent::here)?;
    let sending = backcord_discord::api::Sending {
        nonce,
        reply,
        ping_reply: !options.quiet_reply,
        silent: options.silent,
        tts: options.tts,
        progress,
    };
    // Only a voice message gives up its file to the recording: the pop is
    // in the condition so other files stay in `read`.
    if let Some(voice) = voice
        && let Some(recording) = read.pop().map(|file| file.data)
    {
        let clip = backcord_discord::api::VoiceClip {
            duration_secs: voice.duration_ms as f32 / 1000.0,
            waveform: {
                use base64::Engine;
                base64::engine::general_purpose::STANDARD.encode(&voice.waveform)
            },
        };
        return discord
            .send_voice_message(guild, channel, sending, recording, clip)
            .await
            .map_err(failed);
    }
    let sending = async {
        match kept {
            Some(kept) => {
                discord
                    .send_keeping(guild, channel, body, sending, read, kept)
                    .await
            }
            None => discord.send(guild, channel, body, sending, read).await,
        }
    };
    if options.gif {
        return sending.await.map_err(failed);
    }
    // It may have waited, for its turn, a slowmode or a connection, since
    // before its chat's password was set, or since the last start, whose
    // passwords this one may not have read.
    crate::security::unless_sealed(channel, body, sending)
        .await
        .map_err(|why| Unsent::here(why.into()))?
        .map_err(failed)
}

/// A message's file `at` its place as it goes, or why it can't. One `kept`
/// has goes without its contents: it's with Discord already.
async fn going(
    at: usize,
    (path, name, spoiler, description): &GoingFile,
    voice: bool,
    kept: Option<&backcord_discord::api::Kept>,
) -> Result<backcord_discord::api::NewFile, String> {
    let prepare = async {
        if !voice {
            return outgoing_from(name, path).await;
        }
        let data = tokio::fs::read(path)
            .await
            .map_err(|_| format!("BACKCORD could not read {name}."))?;
        Ok((name.clone(), data.into()))
    };
    let prepared = match kept {
        Some(kept) => {
            let made = || {
                let (name, path) = (name.clone(), path.clone());
                async move {
                    let unread = format!("BACKCORD could not read {name}.");
                    tokio::task::spawn_blocking(move || made_from(&name, &path))
                        .await
                        .map_err(|_| unread)
                }
            };
            unless_went(|made: &str| kept.has(at, made), made, prepare).await?
        }
        None => Some(prepare.await?),
    };
    let (name, data) = prepared.unwrap_or_else(|| (name.clone(), Default::default()));
    Ok(backcord_discord::api::NewFile {
        name: upload_name(&name, *spoiler),
        data,
        description: description.clone(),
    })
}

/// What `prepare` gives, or none when the file `has` gone already as `made`
/// says it is. A file or a setting changed while it was prepared leaves unsure
/// which of the two goes: it's noted as made from nothing known, so the next
/// try sends it again.
pub(super) async fn unless_went<T, Made: Future<Output = Result<String, String>>>(
    has: impl Fn(&str) -> bool,
    made: impl Fn() -> Made,
    prepare: impl Future<Output = Result<T, String>>,
) -> Result<Option<T>, String> {
    let before = made().await?;
    if has(&before) {
        return Ok(None);
    }
    let prepared = prepare.await?;
    if made().await? != before {
        has("");
    }
    Ok(Some(prepared))
}

/// What a file going under `name` is made from: the file at `path` as it
/// stands, and the settings that change what goes.
pub(super) fn made_from(name: &str, path: &std::path::Path) -> String {
    format!(
        "{:?} {} {} {} {}",
        waiting::stamp(path),
        crate::security::strip_metadata(),
        crate::security::anonymous_names(),
        crate::extras::auto_zips(name),
        crate::extras::fix_file_extensions(),
    )
}

/// What each of `preparing` gives, in their order, two of them at a time: a
/// picture's metadata taken out or a file zipped keeps one processor busy,
/// and holds the file whole, so never all ten at once. The first that fails,
/// in their order, ends it.
pub(super) async fn two_at_a_time<T>(
    preparing: Vec<impl Future<Output = Result<T, String>>>,
) -> Result<Vec<T>, String> {
    use futures_util::{StreamExt as _, TryStreamExt as _};
    futures_util::stream::iter(preparing)
        .buffered(2)
        .try_collect()
        .await
}

/// Files to add to a message, as a new message's go: each under the
/// name it goes by, a spoiler's marked, with its description.
pub(super) async fn read_files(
    files: &[OutgoingFile],
) -> Result<Vec<backcord_discord::api::NewFile>, String> {
    let mut preparing = Vec::with_capacity(files.len());
    for file in files {
        preparing.push(async move {
            let own = file
                .path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let name = file.name.clone().unwrap_or(own);
            let (name, data) = outgoing_from(&name, &file.path).await?;
            Ok::<_, String>(backcord_discord::api::NewFile {
                name: upload_name(&name, file.spoiler),
                data,
                description: file.description.clone(),
            })
        });
    }
    two_at_a_time(preparing).await
}

/// A file as it goes to Discord, as [`crate::security::outgoing_file`] makes
/// it, or why it can't go, off the threads the connection runs on: Auto ZIP
/// packs a large one for seconds.
pub(super) async fn outgoing(name: &str, data: Vec<u8>) -> Result<(String, Vec<u8>), String> {
    let own = name.to_owned();
    tokio::task::spawn_blocking(move || crate::security::outgoing_file(&own, data))
        .await
        .map_err(|_| format!("BACKCORD could not read {name}."))?
}

/// The file at `path` as it goes with a message, as
/// [`crate::security::outgoing_contents`] has it: from the disk as it's
/// sent, unless a setting changes it.
async fn outgoing_from(
    name: &str,
    path: &std::path::Path,
) -> Result<(String, backcord_discord::upload_progress::Contents), String> {
    let (own, path) = (name.to_owned(), path.to_owned());
    tokio::task::spawn_blocking(move || crate::security::outgoing_contents(&own, &path))
        .await
        .map_err(|_| format!("BACKCORD could not read {name}."))?
}

/// Downloads the file at `url` from Discord into `path`, as Save does, with
/// what went wrong said as the person reads it. An attachment, up to
/// [`MAX_ATTACHMENT_BYTES`], goes to disk as it arrives; anything else is
/// at most [`MAX_SAVE_BYTES`]. `path` changes only once all of it came.
pub(super) async fn download_to(
    discord: &Discord,
    url: &str,
    path: &std::path::Path,
) -> Result<(), &'static str> {
    const UNREAD: &str = "Could not download the file from Discord. Try again.";
    let unwritten = |error: &anyhow::Error| {
        if backcord_discord::kept_file::is_full(error) {
            "The disk is full. Free some space, then try again."
        } else {
            "Could not write the file. Choose another folder."
        }
    };
    let data = if url.contains("/attachments/") {
        discord.kept_picture(url, MAX_SAVE_BYTES).await
    } else {
        let data = discord.download_now(url, MAX_SAVE_BYTES).await;
        Some(data.map_err(|_| UNREAD)?)
    };
    if let Some(data) = data {
        return link::write_whole(path, data)
            .await
            .map_err(|error| unwritten(&error.into()));
    }
    let partial = link::partial(path);
    let saved = match link::download_into(discord, url, &partial, MAX_ATTACHMENT_BYTES).await {
        Ok(()) => {
            crate::saved_files::mark(&partial);
            tokio::fs::rename(&partial, path)
                .await
                .map_err(|error| unwritten(&error.into()))
        }
        Err(error) if error.is::<std::io::Error>() => Err(unwritten(&error)),
        Err(_) => Err(UNREAD),
    };
    if saved.is_err() {
        let _ = tokio::fs::remove_file(&partial).await;
    }
    saved
}

pub(super) fn upload_name(name: &str, spoiler: bool) -> String {
    if spoiler && !name.starts_with(SPOILER) {
        format!("{SPOILER}{name}")
    } else {
        name.to_owned()
    }
}

const SPOILER: &str = "SPOILER_";

/// The most Original Images fetches of a picture to view, and Copy Image
/// of one to copy.
const ORIGINAL_DOWNLOAD_BYTES: usize = 100 * 1024 * 1024;

/// Whether the picture at `url` is in a format BACKCORD doesn't decode
/// itself, as an iPhone's HEIC, which the media proxy turns into WebP.
fn needs_proxy(url: &str) -> bool {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    path.rsplit_once('.').is_some_and(|(_, ending)| {
        ["heic", "heif", "avif", "jxl"]
            .iter()
            .any(|format| ending.eq_ignore_ascii_case(format))
    })
}

/// Where Copy Image takes an attachment's picture from: a playing GIF's
/// still, else the file as it was sent, unless only the proxy's copy of it
/// can be read.
fn copied_from(attachment: &backcord_discord::message::Attachment) -> &str {
    if let Some(still) = &attachment.still_url {
        return still;
    }
    match &attachment.view_url {
        Some(view) if needs_proxy(&attachment.url) => view,
        _ => &attachment.url,
    }
}

/// People who reacted or voted, as the chat lists them.
fn chat_reactors(people: Vec<backcord_discord::service::Reactor>) -> Vec<crate::chat::Reactor> {
    people
        .into_iter()
        .map(|person| crate::chat::Reactor {
            id: person.id,
            name: person.name,
            username: person.username,
            avatar: person.avatar,
            me: person.me,
        })
        .collect()
}

/// Gives a message a page brings again what Discord's copy lacks, from the
/// copy it replaces: the words said before its edits, which Message Logger
/// kept, and the nonce it was sent with, which its row goes by, if it's not
/// said again.
fn keep_history(known: Option<&mut Message>, message: &mut Message) {
    let Some(known) = known else {
        return;
    };
    if message.history.is_empty() {
        message.history = std::mem::take(&mut known.history);
    }
    if message.nonce.is_none() {
        message.nonce = known.nonce.take();
    }
}

/// Applies an edit, a deletion or a reaction in `channel` of `guild` to
/// the messages it changes; the snowflake of the one it changed, if any.
pub(super) fn change(
    messages: &mut BTreeMap<u64, Message>,
    guild: &str,
    channel: &str,
    event: &Live,
) -> Option<u64> {
    match event {
        Live::Updated(message) if message.channel_id == channel => {
            let known = messages.get_mut(&message.order())?;
            // Updates don't always carry reactions; keep the counted ones,
            // and a poll's votes unless it carries them, and the original a
            // reply answers unless it says what became of it.
            let reactions = std::mem::take(&mut known.reactions);
            let reply = match &message.reply {
                Some(DiscordReply::Unknown { .. }) => known.reply.take(),
                reply => reply.clone(),
            };
            let poll = match &message.poll {
                Some(poll) if !poll.counted => known.poll.take(),
                poll => poll.clone(),
            };
            // Message Logger keeps what it said before the edit.
            let mut history = std::mem::take(&mut known.history);
            if crate::message_log::keeps_in_chat(guild, channel, &known.author_id, known.bot)
                && !known.content.is_empty()
                && known.content != message.content
            {
                history.push(std::mem::take(&mut known.content));
            }
            // Its row here goes by the nonce it was sent with, which an
            // update may not say.
            let nonce = message.nonce.clone().or_else(|| known.nonce.take());
            *known = Message {
                nonce,
                reactions,
                poll,
                reply,
                history,
                deleted: known.deleted,
                ..Message::clone(message)
            };
            Some(message.order())
        }
        Live::Vote {
            channel: id,
            message,
            answer,
            me,
            added,
        } if id == channel => {
            let order = message.parse().unwrap_or_default();
            messages.get_mut(&order)?.vote(*answer, *me, *added);
            Some(order)
        }
        Live::Deleted {
            channel: id,
            id: message,
        } if id == channel => {
            let order = message.parse().unwrap_or_default();
            // Message Logger leaves it shown, marked deleted, with nothing
            // left to do on it.
            if messages.get(&order).is_some_and(|known| {
                crate::message_log::keeps_in_chat(guild, channel, &known.author_id, known.bot)
            }) {
                let known = messages.get_mut(&order)?;
                known.deleted = true;
                known.editable = false;
                known.undeletable = true;
                return Some(order);
            }
            messages.remove(&order).map(|_| order)
        }
        Live::Reaction {
            channel: id,
            message,
            key,
            emoji,
            animated,
            me,
            added,
            burst,
        } if id == channel => {
            let order = message.parse().unwrap_or_default();
            messages
                .get_mut(&order)?
                .react(key, emoji, *animated, *me, *added, burst.as_deref());
            Some(order)
        }
        Live::ReactionsCleared {
            channel: id,
            message,
            emoji,
        } if id == channel => {
            let order = message.parse().unwrap_or_default();
            messages.get_mut(&order)?.reactions.retain(|reaction| {
                emoji
                    .as_ref()
                    .is_some_and(|emoji| !same_emoji(&reaction.emoji, emoji))
            });
            Some(order)
        }
        _ => None,
    }
}

/// Tells how far `progress` went, a few times a second while it changes,
/// until the send that counts into it lets go of it.
fn watch_upload(
    progress: &Arc<backcord_discord::upload_progress::Progress>,
    done: &UnboundedSender<Done>,
    room: &str,
    nonce: &str,
) {
    const EVERY: std::time::Duration = std::time::Duration::from_millis(250);
    let progress = Arc::downgrade(progress);
    let (done, room, nonce) = (done.clone(), room.to_owned(), nonce.to_owned());
    tokio::spawn(async move {
        let mut told = None;
        loop {
            tokio::time::sleep(EVERY).await;
            let Some(stage) = progress.upgrade().map(|progress| progress.stage()) else {
                return;
            };
            if told != Some(stage) {
                told = Some(stage);
                let sent = done.send(Done::Uploading {
                    room: room.clone(),
                    nonce: nonce.clone(),
                    stage,
                });
                if sent.is_err() {
                    return;
                }
            }
        }
    });
}

/// A super reaction's colour as `0xRRGGBB`, from Discord's `#RRGGBB` or
/// `#RRGGBBAA` (its alpha left out).
pub(super) fn burst_color(color: &str) -> Option<u32> {
    let hex = color.trim_start_matches('#');
    u32::from_str_radix(hex.get(..6)?, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A role given or taken while the channel is open used to reach the
    /// messages' menus only with the next message.
    #[test]
    fn messages_follow_what_this_account_may_do() {
        use backcord_discord::ready::{Channel, Server, permission};
        let snapshot = |bits: u64| Snapshot {
            user_id: Some("1".into()),
            servers: vec![MarkedServer::from(Server {
                id: "10".into(),
                roles: Arc::new(HashMap::from([("10".to_owned(), bits)])),
                text_channels: vec![Channel {
                    id: "11".into(),
                    ..Default::default()
                }],
                ..Default::default()
            })],
            ..Default::default()
        };
        let reads = permission::VIEW_CHANNEL | permission::READ_MESSAGE_HISTORY;
        let member = snapshot(reads);
        let mut open = OpenChannel::new("discord:10:11").unwrap();
        open.loaded = true;
        let (may_pin, may_forward, deletes, publishes) = open.rights(member.servers.first(), "1");
        assert!(!may_pin && may_forward && deletes == Deletes::Own);
        open.rendered_with = Rendering {
            may_pin,
            may_forward,
            deletes,
            publishes,
            ..Default::default()
        };
        assert!(!open.outdated(&member), "nothing changed");
        assert!(
            !open.outdated(&snapshot(reads | permission::KICK_MEMBERS)),
            "a right the messages don't show"
        );
        assert!(open.outdated(&snapshot(reads | permission::MANAGE_MESSAGES)));
        assert!(open.outdated(&snapshot(reads | permission::PIN_MESSAGES)));
        assert!(open.outdated(&snapshot(permission::VIEW_CHANNEL)), "taken");
        assert!(!open.outdated(&Snapshot::default()), "a server left");
    }

    #[test]
    fn an_option_that_takes_a_person_or_a_role_shows_the_name_of_either() {
        let person = |id: &str| (id == "42").then(|| "Bob".to_owned());
        let role = |id: &str| (id == "7").then(|| "Mods".to_owned());
        let named = |value: &str| option_named(value.to_owned(), person, role);
        assert_eq!(named("<@42>"), "@Bob");
        assert_eq!(named("<@7>"), "@Mods");
        assert_eq!(named("<@&7>"), "@Mods");
        assert_eq!(named("<@9>"), "<@9>", "nobody known");
        assert_eq!(named("<#7>"), "<#7>");
        assert_eq!(named("plain"), "plain");
    }

    /// An iPhone's HEIC copies from the proxy's WebP, as it can't be read
    /// itself; other pictures copy as they were sent.
    #[test]
    fn a_picture_only_the_proxy_reads_is_copied_from_it() {
        let mut attachment = backcord_discord::message::Attachment {
            url: "https://cdn.test/1/IMG_1.HEIC?ex=1".into(),
            view_url: Some("https://proxy.test/1/IMG_1.HEIC?format=webp".into()),
            ..Default::default()
        };
        assert_eq!(
            copied_from(&attachment),
            "https://proxy.test/1/IMG_1.HEIC?format=webp"
        );
        attachment.url = "https://cdn.test/1/photo.jpg?ex=1.heic".into();
        assert_eq!(copied_from(&attachment), &*attachment.url);
        attachment.still_url = Some("https://proxy.test/still".into());
        assert_eq!(copied_from(&attachment), "https://proxy.test/still");
    }

    #[test]
    fn a_stalled_or_failed_download_goes_again_a_refused_one_doesnt() {
        assert!(passing(&anyhow::Error::new(Stalled)));
        assert!(passing(&anyhow::anyhow!("connection reset")));
        let refused = |status: u16| {
            anyhow::Error::new(Refused(reqwest::StatusCode::from_u16(status).unwrap()))
        };
        assert!(passing(&refused(503)));
        assert!(!passing(&refused(404)));
        assert!(!passing(&anyhow::Error::new(
            backcord_discord::api::TooLarge
        )));
    }
}
