//! The open channel: its loaded messages, sends waiting for Discord, and
//! the messages as the timeline last showed them.

use backcord_discord::{
    api::{Refused, Span, Stalled},
    marked::MarkedServer,
    ready::Deletes,
};

use std::sync::Mutex;

use crate::chat::SendOptions;

use super::{
    channels::SharedPreviews,
    render::{
        chat_card, chat_embed, chat_poll, chat_voice, custom_emoji, notice as notice_line,
        rendered, reply_snippet, sent_id, used_command,
    },
    *,
};

/// How long after joining a server Discord marks a member as new.
const NEW_MEMBER_MS: u64 = 7 * 24 * 60 * 60 * 1000;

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
    /// Wakes its send from Send Queue's wait when it's cancelled.
    pub(super) stop: Arc<tokio::sync::Notify>,
    /// Why it wasn't sent, as Discord said.
    pub(super) refused: Option<String>,
    /// How far its files went, while they go.
    pub(super) upload: Option<crate::chat::UploadStage>,
}

pub(super) struct PendingFile {
    path: PathBuf,
    name: String,
    size: u64,
    spoiler: bool,
    /// Its description (alt text).
    description: Option<String>,
    voice: Option<crate::chat::VoiceClip>,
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

    /// Fits the latest page to what's kept: messages kept within its span
    /// that it lacks were deleted while the channel wasn't followed, and
    /// kept ones older than a full page that starts after them leave a gap,
    /// so they go.
    fn fit(&mut self, page: &Page) {
        let since = page.oldest.filter(|_| page.full).unwrap_or(0);
        if page.full
            && self
                .messages
                .keys()
                .next_back()
                .is_some_and(|&newest| newest < since)
        {
            *self = Self::default();
            return;
        }
        let Some(last) = page.messages.last() else {
            // A full page of messages BACKCORD doesn't show says nothing of
            // what's kept; a short one is the whole channel.
            if !page.full {
                self.messages.clear();
                self.hidden = None;
            }
            return;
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

/// Which page of a channel's history a load asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Load {
    /// The newest messages, which fit in with those kept.
    Latest,
    /// Those before the oldest shown.
    Earlier,
    /// Those after the newest of a window of older messages.
    Later,
    /// Those around a snowflake, which show as a window in place of the rest.
    Around(u64),
}

/// An image fetched at viewing size ahead of the viewer: by its message's
/// item and attachment, with its picture once decoded. One at a time, so it
/// costs at most one picture.
struct Ahead {
    item: String,
    index: usize,
    picture: Option<Arc<Picture>>,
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
    /// Its newest messages are as Discord has them: the latest page came,
    /// and every live event since went in. Reopened while it is, it shows
    /// what it kept without asking again.
    pub(super) synced: bool,
    /// Its messages changed since they last went to disk.
    dirty: bool,
    pub(super) pictures: HashMap<String, Option<Arc<Picture>>>,
    pub(super) requested: HashSet<String>,
    visible: HashSet<u64>,
    /// The originals of replies on screen being looked up, each asked for
    /// once; true for one Discord didn't answer for, which waits for the
    /// channel to open again. One that's answered leaves, as its replies then
    /// quote it, and a reply to it that comes later looks it up again.
    originals: HashMap<String, bool>,
    /// Who wrote the originals of forwards on screen, by the original's id,
    /// each asked for once: none while asked, or once Discord didn't say
    /// (the channel unreadable, or the message gone).
    sources: HashMap<String, Option<String>>,
    pub(super) previews: SharedPreviews,
    /// The image fetched ahead for the viewer as the pointer came onto it.
    ahead: Arc<Mutex<Option<Ahead>>>,
    /// Shown messages as the timeline last showed them, by snowflake, so a
    /// change renders only the messages it changed. A message leaves when it
    /// changes, and all leave when what they were rendered with changes.
    pub(super) rendered: HashMap<u64, Arc<ChatMessage>>,
    rendered_with: Rendering,
    /// The topic last sent with [`Event::Topic`], and the version of the
    /// names it was rendered with when it mentions someone.
    pub(super) topic_sent: Option<(Option<Arc<str>>, u64)>,
    // Loading goes on after the channel closes, and dropping the set when
    // it leaves the recent channels cancels it. What the person did, such
    // as sending, finishes on its own.
    tasks: JoinSet<()>,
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
    ) -> Option<Self> {
        let mut open = Self::new(room)?;
        open.previews = previews;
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
        if beside {
            discord.beside(&open.guild, Some(&open.channel));
        } else {
            discord.view(&open.guild, Some(&open.channel));
        }
        open.load(discord, done, Load::Latest);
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
            synced: false,
            dirty: false,
            pictures: HashMap::new(),
            requested: HashSet::new(),
            visible: HashSet::new(),
            originals: HashMap::new(),
            sources: HashMap::new(),
            previews: SharedPreviews::default(),
            ahead: Arc::default(),
            rendered: HashMap::new(),
            rendered_with: Rendering::default(),
            topic_sent: None,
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
        // Offline, as while starting from the saved account, the latest page
        // loads once Discord is back, rather than failing now.
        if load == Load::Latest && discord.snapshots().borrow().status != Status::Online {
            return;
        }
        let anchor = match load {
            Load::Latest => None,
            Load::Earlier => self.earliest(),
            Load::Later => self.shown.messages.keys().next_back().copied(),
            Load::Around(order) => Some(order),
        }
        .map(|order| order.to_string());
        let (discord, done) = (discord.clone(), done.clone());
        let (room, guild, channel) = (self.room.clone(), self.guild.clone(), self.channel.clone());
        let generation = self.generation;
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
        self.dirty = true;
        match load {
            Load::Latest => {
                self.synced = true;
                let run = self.latest.as_mut().unwrap_or(&mut self.shown);
                run.fit(&page);
                // Only a page that's the whole channel says where it starts:
                // older messages kept stay before a full one.
                if !page.full {
                    run.complete = true;
                }
                let detached = self.latest.is_some();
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
                if self.detached() {
                    while self.shown.messages.len() > KEPT_MESSAGES {
                        self.shown.messages.pop_last();
                    }
                }
            }
            Load::Later => {
                self.loading_later = false;
                for message in page.messages {
                    self.insert(message);
                }
                // A short page reaches the newest message. The window keeps
                // its oldest: they're above the rows on screen, which would
                // move if they went.
                if !page.full {
                    self.attach();
                }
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
        self.present();
        self.trim();
        self.pictures.clear();
        self.requested.clear();
        self.visible.clear();
        self.originals.clear();
        // Rendered messages hold their previews; they render again on opening.
        self.rendered = HashMap::new();
    }

    /// Keeps only the newest [`KEPT_MESSAGES`]; the older ones load again.
    pub(super) fn trim(&mut self) {
        self.latest
            .as_mut()
            .unwrap_or(&mut self.shown)
            .keep_newest(KEPT_MESSAGES);
    }

    /// Its newest messages to keep on disk, once they've changed. An answer
    /// only this account sees is never kept: it lives as long as the app.
    pub(super) fn take_changes(&mut self) -> Option<(String, Vec<Message>)> {
        if !std::mem::take(&mut self.dirty) {
            return None;
        }
        let newest = &self.latest.as_ref().unwrap_or(&self.shown).messages;
        let kept = || newest.values().filter(|message| !message.ephemeral);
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

    fn insert(&mut self, mut message: Message) {
        if self.deleted.contains(&message.order()) {
            return;
        }
        self.dirty = true;
        if let Some(nonce) = &message.nonce {
            self.pending.retain(|pending| &pending.nonce != nonce);
        }
        keep_history(self.shown.messages.get_mut(&message.order()), &mut message);
        self.rendered.remove(&message.order());
        self.shown.messages.insert(message.order(), message);
    }

    /// Adds a message to the newest kept while a window shows.
    fn insert_latest(&mut self, mut message: Message) {
        if self.deleted.contains(&message.order()) {
            return;
        }
        if let Some(nonce) = &message.nonce {
            self.pending.retain(|pending| &pending.nonce != nonce);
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

    fn sent_message(&self, item: &str) -> Option<&Message> {
        sent_id(item).and_then(|id| self.message(id.parse().unwrap_or_default()))
    }

    /// Applies a gateway event; returns whether the shown messages changed.
    pub fn live(&mut self, event: &Live) -> bool {
        if let Live::Deleted { channel, id } = event
            && *channel == self.channel
        {
            self.deleted.insert(id.parse().unwrap_or_default());
        }
        // The newest kept behind a window follow it as a closed channel's do.
        if self.latest.is_some() {
            if let Live::Created(message) = event
                && message.channel_id == self.channel
            {
                self.insert_latest(message.clone());
            } else if let Some(latest) = &mut self.latest {
                self.dirty |=
                    change(&mut latest.messages, &self.guild, &self.channel, event).is_some();
            }
            if let Some(latest) = &mut self.latest {
                latest.keep_newest(KEPT_MESSAGES);
            }
        }
        let changed = self.apply_live(event);
        self.dirty |= changed;
        changed
    }

    /// Whether a name, avatar or role its messages show changed since they
    /// were rendered, as a member list teaches them; it's dirty if so.
    pub(super) fn names_changed(&mut self, discord: &Discord) -> bool {
        let changed = discord.names_version_in(&self.guild) != self.rendered_with.names;
        self.dirty |= changed;
        changed
    }

    fn apply_live(&mut self, event: &Live) -> bool {
        match event {
            // A window of older messages takes no new ones.
            Live::Created(message) if message.channel_id == self.channel => {
                if self.detached() {
                    return false;
                }
                self.insert(message.clone());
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

    /// Lets go of the oldest messages well above those in view, once a
    /// busy channel holds [`LET_GO_AFTER`] more than it keeps, so following
    /// it doesn't hold every message that came; returns whether any went.
    /// Only for a timeline that follows its newest message: rows above go
    /// without moving it then. They load again as the timeline nears them.
    pub(super) fn let_go_above_view(&mut self) -> bool {
        let messages = &self.shown.messages;
        if self.detached() || messages.len() <= KEPT_MESSAGES + LET_GO_AFTER {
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
        let nonce = backcord_discord::message::nonce();
        self.sent.insert(nonce.clone());
        self.pending.push(Pending {
            nonce: nonce.clone(),
            body,
            reply,
            options,
            files,
            failed: false,
            queued: None,
            stop: Arc::default(),
            refused: None,
            upload: None,
        });
        self.start_send(discord, done, &nonce);
    }

    fn start_send(&mut self, discord: &Discord, done: &UnboundedSender<Done>, nonce: &str) {
        let Some(pending) = self
            .pending
            .iter_mut()
            .find(|pending| pending.nonce == nonce)
        else {
            return;
        };
        pending.failed = false;
        pending.queued = None;
        pending.stop = Arc::default();
        let stop = pending.stop.clone();
        // Written during a slowmode: Send Queue holds it until it ends.
        let held = pending
            .options
            .not_before
            .filter(|until| *until > std::time::SystemTime::now());
        pending.queued = held;
        pending.refused = None;
        pending.upload = None;
        let (discord, done) = (discord.clone(), done.clone());
        let (room, guild, channel) = (self.room.clone(), self.guild.clone(), self.channel.clone());
        let (nonce, body, reply, options) = (
            nonce.to_owned(),
            pending.body.clone(),
            pending.reply.clone(),
            pending.options,
        );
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
        let ticket = self.tickets;
        self.tickets += 1;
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
        let queue = crate::extras::send_queue();
        tokio::spawn(async move {
            // Its turn: every send made before it has been answered.
            let _ = turn.subscribe().wait_for(|now| *now >= ticket).await;
            // Held for a slowmode: it waits for its end first, and may be
            // cancelled meanwhile, as a message Discord held back.
            let mut cancelled = false;
            if let Some(until) = held {
                let _ = done.send(Done::Queued {
                    room: room.clone(),
                    nonce: nonce.clone(),
                    until: Some(until),
                });
                let wait = until
                    .duration_since(std::time::SystemTime::now())
                    .unwrap_or_default();
                cancelled = tokio::select! {
                    () = tokio::time::sleep(wait) => false,
                    () = stop.notified() => true,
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
            let mut tries = 0;
            let result = loop {
                if cancelled {
                    break Err("Cancelled.".to_owned());
                }
                let sent = send_once(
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
                )
                .await;
                let (error, asked) = match sent {
                    Ok(message) => break Ok(message),
                    Err(failure) => failure,
                };
                let Some(wait) = queue_wait(queue, tries, asked) else {
                    break Err(error);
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
                let cancelled = tokio::select! {
                    () = tokio::time::sleep(wait) => false,
                    () = stop.notified() => true,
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
            turn.send_modify(|now| *now = (*now).max(ticket + 1));
            let _ = done.send(Done::Sent {
                room,
                nonce,
                result,
            });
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
                self.insert(message);
                None
            }
            Err(error) => {
                // One cancelled while Send Queue held it back is gone.
                let pending = self
                    .pending
                    .iter_mut()
                    .find(|pending| pending.nonce == nonce)?;
                tracing::warn!(%error, "Discord didn't take a message");
                pending.failed = true;
                pending.queued = None;
                pending.refused = Some(error.clone());
                let said = match (pending.body.as_str(), pending.files.first()) {
                    ("", Some(file)) => file.name.clone(),
                    (body, _) => body.to_owned(),
                };
                Some((error, said))
            }
        }
    }

    pub fn retry(&mut self, discord: &Discord, done: &UnboundedSender<Done>, item: &str) {
        if let Some(nonce) = item.strip_prefix("n:")
            && self
                .pending
                .iter()
                .any(|pending| pending.nonce == nonce && pending.failed)
        {
            self.start_send(discord, done, nonce);
        }
    }

    /// Drops a message that failed to send, or that Send Queue holds back;
    /// one still sending may arrive anyway.
    pub fn cancel(&mut self, item: &str) -> bool {
        let nonce = item.strip_prefix("n:");
        let count = self.pending.len();
        self.pending.retain(|pending| {
            let cancelled = Some(pending.nonce.as_str()) == nonce
                && (pending.failed || pending.queued.is_some());
            if cancelled && pending.queued.is_some() {
                pending.stop.notify_one();
            }
            !cancelled
        });
        self.pending.len() != count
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
        let ids = self
            .message(id.parse().unwrap_or_default())
            .map(|message| message.attachment_ids.clone())
            .unwrap_or_default();
        let keep: Option<Vec<String>> = (!removed.is_empty() || !added.is_empty()).then(|| {
            ids.iter()
                .enumerate()
                .filter(|(at, id)| !removed.contains(at) && !id.is_empty())
                .map(|(_, id)| id.clone())
                .collect()
        });
        let files_stay = !added.is_empty()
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
            let result = if added.is_empty() {
                discord.edit(&channel, &id, &body, keep.as_deref()).await
            } else {
                // Add Attachments: the files read and uploaded as a new
                // message's are, then named after those kept.
                match read_files(&added).await {
                    Ok(files) => {
                        discord
                            .edit_adding(
                                &channel,
                                &id,
                                &body,
                                keep.as_deref().unwrap_or_default(),
                                files,
                            )
                            .await
                    }
                    Err(why) => Err(anyhow::anyhow!(why)),
                }
            }
            .map_err(|error| error.to_string());
            let _ = done.send(Done::Edited { room, item, result });
        });
        Ok(())
    }

    pub fn edited(&mut self, message: Message) {
        self.live(&Live::Updated(message));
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
        let known = message
            .reactions
            .iter()
            .find(|reaction| reaction.key == key || reaction.emoji == key);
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
        let Some(emoji) = message
            .reactions
            .iter()
            .find(|reaction| reaction.key == key)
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
            Some(key) => match message
                .reactions
                .iter()
                .find(|reaction| reaction.key == key)
            {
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

    /// Who reacted to `item` with `key`: a page of them, as
    /// [`Event::Reactors`].
    pub fn reactors(
        &self,
        discord: &Discord,
        events: &UnboundedSender<Event>,
        item: String,
        key: String,
        after: Option<String>,
        limit: u32,
    ) {
        let emoji = self.sent_message(&item).and_then(|message| {
            let reaction = message
                .reactions
                .iter()
                .find(|reaction| reaction.key == key)?;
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
            let result = discord
                .reactors(&guild, &channel, &id, &emoji, after.as_deref(), limit)
                .await
                .map(chat_reactors)
                .map_err(|error| {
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
        // One that finished after the channel closed and gave it up.
        if !self.requested.contains(&url) {
            return;
        }
        if let Some(picture) = &picture {
            self.previews
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .insert(url.clone(), picture.clone());
        }
        for (order, message) in &self.shown.messages {
            if message.attachments.iter().any(|attachment| {
                attachment.preview_url.as_ref() == Some(&url)
                    || attachment.still_url.as_ref() == Some(&url)
            }) {
                self.rendered.remove(order);
            }
        }
        self.pictures.insert(url, picture);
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
            .filter_map(|order| self.shown.messages.get(order)?.forward_source.clone())
            .filter(|source| !self.sources.contains_key(&source.message))
            .collect();
        if wanted.is_empty() {
            return;
        }
        for source in &wanted {
            self.sources.insert(source.message.clone(), None);
        }
        let (discord, done, room) = (discord.clone(), done.clone(), self.room.clone());
        self.tasks.spawn(async move {
            for source in wanted {
                let guild = source
                    .guild
                    .as_deref()
                    .unwrap_or(backcord_discord::ready::PRIVATE);
                let author = match discord
                    .original(guild, &source.channel, &source.message)
                    .await
                {
                    Ok(Some(DiscordReply::Message {
                        author_id, author, ..
                    })) => Some(discord.name(guild, &author_id).unwrap_or(author)),
                    _ => None,
                };
                let _ = done.send(Done::Source {
                    room: room.clone(),
                    id: source.message,
                    author,
                });
            }
        });
    }

    /// Who wrote a forward's original, as Discord said: its forwards show it.
    pub(super) fn source(&mut self, id: &str, author: Option<String>) {
        if author.is_none() {
            return;
        }
        self.sources.insert(id.to_owned(), author);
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
                self.originals.insert(id.to_owned(), true);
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

    /// A sent message's attachment at `index`.
    pub(super) fn attachment(
        &self,
        item: &str,
        index: usize,
    ) -> Option<&backcord_discord::message::Attachment> {
        self.sent_message(item)
            .and_then(|message| message.attachments.get(index))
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
        let Some(url) = self.attachment(item, index).map(|attachment| {
            attachment
                .still_url
                .as_deref()
                .unwrap_or(&attachment.url)
                .to_owned()
        }) else {
            let _ = done.send(Done::Copied {
                room,
                picture: Err("This picture is no longer available."),
            });
            return;
        };
        let (discord, done) = (discord.clone(), done.clone());
        self.tasks.spawn(async move {
            let picture = discord
                .download_now(&url, MAX_PREVIEW_DOWNLOAD_BYTES)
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
            .filter(|(_, _, _, name)| crate::mq1::is_odd_image(name))
        {
            self.tasks.spawn(async move {
                let pages =
                    match discord
                        .download_now(&url, usize::try_from(most).unwrap_or(usize::MAX))
                        .await
                    {
                        Ok(bytes) => tokio::task::spawn_blocking(move || {
                            crate::mq1::odd_image(&name, &bytes)
                        })
                        .await
                        .ok()
                        .flatten()
                        .map(|picture| (vec![Arc::new(picture)], 1))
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
        if pdf && let Some((url, most, _, _)) = found {
            self.tasks.spawn(async move {
                let pages = match discord
                    .download_now(&url, usize::try_from(most).unwrap_or(usize::MAX))
                    .await
                {
                    Ok(bytes) => tokio::task::spawn_blocking(move || crate::chat::pdf_pages(bytes))
                        .await
                        .ok()
                        .flatten()
                        .map(|(pages, total)| (pages.into_iter().map(Arc::new).collect(), total))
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
                Some((url, most, zip, name)) => discord
                    .download_now(&url, usize::try_from(most).unwrap_or(usize::MAX))
                    .await
                    .map_err(|_| "BACKCORD couldn't load this file's preview.")
                    .and_then(|bytes| {
                        if zip {
                            crate::chat::zip_listing(&bytes)
                        } else if crate::office::is_office_file(&name) {
                            crate::office::office_text(&name, &bytes)
                        } else {
                            crate::chat::file_preview_text(&bytes)
                        }
                        .ok_or("This file can't be previewed.")
                    }),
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
        {
            let mut kept = self
                .ahead
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let this = kept
                .as_ref()
                .is_some_and(|kept| kept.item == item && kept.index == index);
            if ahead {
                if this {
                    return;
                }
                *kept = Some(Ahead {
                    item: item.clone(),
                    index,
                    picture: None,
                });
            } else if this
                && let Some(picture) = kept.as_ref().and_then(|kept| kept.picture.clone())
            {
                let _ = done.send(Done::Image {
                    room,
                    item,
                    index,
                    picture: Ok(picture),
                });
                return;
            }
        }
        let kept = self.ahead.clone();
        let original = crate::extras::original_images();
        let Some(url) = self.attachment(&item, index).and_then(|attachment| {
            let view = attachment.view_url.clone();
            if original && view.is_some() && !attachment.url.is_empty() {
                Some(attachment.url.to_string())
            } else {
                view
            }
        }) else {
            let _ = done.send(Done::Image {
                room,
                item,
                index,
                picture: Err("This image is no longer available."),
            });
            return;
        };
        let (discord, done) = (discord.clone(), done.clone());
        self.tasks.spawn(async move {
            // An original is fetched whole and kept twice as sharp as the
            // proxy's copy, for zooming in.
            let (most, bounds) = if original {
                (
                    ORIGINAL_DOWNLOAD_BYTES,
                    (crate::chat::VIEW_WIDTH * 2, crate::chat::VIEW_HEIGHT * 2),
                )
            } else {
                (
                    MAX_PREVIEW_DOWNLOAD_BYTES,
                    (crate::chat::VIEW_WIDTH, crate::chat::VIEW_HEIGHT),
                )
            };
            // A download that stalled, or failed with no answer or a
            // server error, goes once more after a moment, as a network
            // blip stalled a hundred of them at once; a refusal doesn't.
            let mut fetched = discord.download_now(&url, most).await;
            if fetched.as_ref().err().is_some_and(passing) {
                tokio::time::sleep(IMAGE_RETRY).await;
                fetched = discord.download_now(&url, most).await;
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
            if ahead {
                let mut kept = kept.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                if let Some(kept) = kept
                    .as_mut()
                    .filter(|kept| kept.item == item && kept.index == index)
                {
                    kept.picture = picture.ok();
                }
                return;
            }
            let _ = done.send(Done::Image {
                room,
                item,
                index,
                picture,
            });
        });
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
        self.load_originals(discord, done);
        let snapshot = discord.snapshots().borrow().clone();
        let me = snapshot.user_id.clone().unwrap_or_default();
        let server = snapshot
            .servers
            .iter()
            .find(|server| server.id == self.guild)
            .cloned();
        let may_pin = server.as_ref().is_none_or(|server| {
            server.server.channel(&self.channel).is_some_and(|channel| {
                server.channel_permissions(channel, &me, &server.marks.roles)
                    & backcord_discord::ready::permission::PIN_MESSAGES
                    != 0
            })
        });
        let may_forward = server.as_ref().is_none_or(|server| {
            server
                .server
                .channel(&self.channel)
                .is_some_and(|channel| server.forwards_from(channel, &me, &server.marks.roles))
        });
        let deletes = server.as_ref().map_or(Deletes::Own, |server| {
            server
                .server
                .channel(&self.channel)
                .map_or(Deletes::Own, |channel| {
                    server.deletes(channel, &me, &server.marks.roles)
                })
        });
        let publishes = server.as_ref().map_or(Publishes::None, |server| {
            use backcord_discord::ready::permission;
            let Some(channel) = server
                .server
                .channel(&self.channel)
                .filter(|channel| channel.announcement)
            else {
                return Publishes::None;
            };
            let held = server.channel_permissions(channel, &me, &server.marks.roles);
            if held & permission::MANAGE_MESSAGES != 0 {
                Publishes::Any
            } else if held & permission::SEND_MESSAGES != 0 {
                Publishes::Own
            } else {
                Publishes::None
            }
        });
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
        };
        if !rendering.alike(&self.rendered_with) {
            self.rendered.clear();
        }
        self.rendered_with = rendering;
        let server = server.as_ref();
        let name = |user: &str, fallback: &str| {
            discord
                .name(&self.guild, user)
                .unwrap_or_else(|| fallback.to_owned())
        };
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
                    Arc::new(self.render(discord, &snapshot, server, message, id, &mut wanted))
                }
            };
            self.rendered.insert(*order, Arc::clone(&row));
            rows.push(row);
        }
        let me_name = name(&me, "You");
        let me_avatar = discord.avatar(Some(&self.guild), &me);
        let me_color = server.and_then(|server| discord.color(server, &me));
        for pending in pending {
            let (body, mentions) = rendered(discord, server.map(|server| &**server), &pending.body);
            rows.push(Arc::new(ChatMessage {
                id: format!("n:{}", pending.nonce),
                item: format!("n:{}", pending.nonce),
                author: me_name.clone(),
                sender: discord::sender_id(&me),
                spoilers: true,
                avatar: Some(me_avatar.clone()),
                color: me_color,
                // Sent with its mentions in Discord's form, shown with their names.
                body,
                mentions,
                formatted: true,
                own: true,
                delivery: match (pending.failed, pending.queued) {
                    (true, _) => Delivery::Failed,
                    (false, Some(until)) => Delivery::Queued(until),
                    (false, None) => Delivery::Sending,
                },
                refused: pending.refused.clone(),
                upload: pending
                    .upload
                    .filter(|_| !pending.failed && pending.queued.is_none()),
                reply: pending.reply.as_ref().and_then(|id| {
                    let original = self.message(id.parse().unwrap_or_default())?;
                    let (body, emoji) =
                        reply_snippet(discord, server.map(|server| &**server), &original.content);
                    Some(Reply {
                        author: name(&original.author_id, &original.author),
                        avatar: Some(discord.avatar(Some(&self.guild), &original.author_id)),
                        body,
                        emoji,
                        item: Some(format!("d:{id}")),
                        color: server.and_then(|server| discord.color(server, &original.author_id)),
                        tag: discord::server_tag(discord.server_tag(&original.author_id)),
                    })
                }),
                attachments: pending
                    .files
                    .iter()
                    .map(|file| Attachment {
                        name: file.name.clone(),
                        size: Some(file.size),
                        image: false,
                        dimensions: None,
                        preview: None,
                        preview_failed: false,
                        placement: Placement::Message,
                        gif: None,
                        url: None,
                        spoiler: file.spoiler,
                        video: false,
                        description: file.description.clone(),
                    })
                    .collect(),
                ..Default::default()
            }));
        }
        for url in wanted {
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
            .map(|attachment| {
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
                let mut preview = attachment.preview_url.as_ref().and_then(&mut preview_of);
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
                Attachment {
                    name: attachment.name.clone(),
                    size: attachment.size,
                    image: attachment.image && attachment.preview_url.is_some(),
                    dimensions: attachment.dimensions,
                    // A video with no poster to come plays on black.
                    preview_failed: matches!(preview, Some(None))
                        || (attachment.video_url.is_some() && attachment.preview_url.is_none()),
                    preview: preview.flatten(),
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
                }
            })
            .collect();
        let embeds = message
            .embeds
            .iter()
            .map(|embed| chat_embed(discord, server, embed))
            .collect();
        let cards = message
            .components
            .iter()
            .map(|card| chat_card(discord, server, card))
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
                let place = match &source.guild {
                    Some(guild) => snapshot
                        .servers
                        .iter()
                        .find(|server| server.id == *guild)
                        .map(|server| match server.server.channel_name(&source.channel) {
                            Some(channel) => format!("#{channel} · {}", server.server.name),
                            None => server.server.name.clone(),
                        }),
                    None => snapshot
                        .conversations
                        .iter()
                        .find(|conversation| conversation.id == source.channel)
                        .map(|conversation| conversation.name.clone()),
                };
                crate::chat::ForwardedFrom {
                    author: self.sources.get(&source.message).cloned().flatten(),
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
                    key: reaction.key.clone(),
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
            emoji: custom_emoji(message),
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
            poll: message.poll.as_ref().map(|poll| chat_poll(poll, own)),
            voice: chat_voice(message),
            notice,
            activity: message.activity_instance.clone(),
            game_invite: super::render::game_invite(message, own),
        }
    }

    /// The thread a message leads to, as BACKCORD knows it now if it does: its
    /// name and count change after the message.
    /// Whether a thread a shown message leads to changed apart from it: its
    /// name, its count or whether it's archived, which its link shows.
    pub(super) fn links_changed(&self, snapshot: &backcord_discord::service::Snapshot) -> bool {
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
        self.tasks.spawn(async move {
            let picture = super::render::preview(&discord, &url).await;
            let _ = done.send(Done::Picture { room, url, picture });
        });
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

/// Sends a message once: Discord's message, or why not, with how long
/// Discord asked to wait if it did.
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
    files: &[(PathBuf, String, bool, Option<String>)],
    voice: Option<crate::chat::VoiceClip>,
    progress: Option<&Arc<backcord_discord::upload_progress::Progress>>,
) -> Result<Message, (String, Option<std::time::Duration>)> {
    let failed = |error: anyhow::Error| {
        let wait = backcord_discord::api::slow_down(&error);
        (error.to_string(), wait)
    };
    let mut read = Vec::with_capacity(files.len());
    for (path, name, spoiler, description) in files {
        let data = tokio::fs::read(path)
            .await
            .map_err(|_| (format!("BACKCORD could not read {name}."), None))?;
        let (name, data) = if voice.is_some() {
            (name.clone(), data)
        } else {
            crate::security::outgoing_file(name, data)
        };
        read.push(backcord_discord::api::NewFile {
            name: upload_name(&name, *spoiler),
            data,
            description: description.clone(),
        });
    }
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
    discord
        .send(guild, channel, body, sending, read)
        .await
        .map_err(failed)
}

/// Files to add to a message, read as a new message's are: each under the
/// name it goes by, a spoiler's marked, with its description.
pub(super) async fn read_files(
    files: &[OutgoingFile],
) -> Result<Vec<backcord_discord::api::NewFile>, String> {
    let mut read = Vec::with_capacity(files.len());
    for file in files {
        let own = file
            .path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let name = file.name.clone().unwrap_or(own);
        let data = tokio::fs::read(&file.path)
            .await
            .map_err(|_| format!("BACKCORD could not read {name}."))?;
        let (name, data) = crate::security::outgoing_file(&name, data);
        read.push(backcord_discord::api::NewFile {
            name: upload_name(&name, file.spoiler),
            data,
            description: file.description.clone(),
        });
    }
    Ok(read)
}

/// Downloads the file at `url` from Discord into `path`, as Save does:
/// at most [`MAX_SAVE_BYTES`], with what went wrong said as the person
/// reads it.
pub(super) async fn download_to(
    discord: &Discord,
    url: &str,
    path: &std::path::Path,
) -> Result<(), &'static str> {
    match discord.download_now(url, MAX_SAVE_BYTES).await {
        Ok(data) => tokio::fs::write(path, data)
            .await
            .map_err(|_| "Could not write the file. Choose another folder."),
        Err(_) => Err("Could not download the file from Discord. Try again."),
    }
}

pub(super) fn upload_name(name: &str, spoiler: bool) -> String {
    if spoiler && !name.starts_with(SPOILER) {
        format!("{SPOILER}{name}")
    } else {
        name.to_owned()
    }
}

const SPOILER: &str = "SPOILER_";

/// The most Original Images fetches of a picture to view.
const ORIGINAL_DOWNLOAD_BYTES: usize = 100 * 1024 * 1024;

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

/// Gives a message a page brings again what Message Logger kept of the copy
/// it replaces, the words said before its edits, which Discord's copy never
/// carries.
fn keep_history(known: Option<&mut Message>, message: &mut Message) {
    if let Some(known) = known
        && message.history.is_empty()
    {
        message.history = std::mem::take(&mut known.history);
    }
}

/// Applies an edit, a deletion or a reaction in `channel` of `guild` to
/// the messages it changes; the snowflake of the one it changed, if any.
fn change(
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
            *known = Message {
                reactions,
                poll,
                reply,
                history,
                deleted: known.deleted,
                ..message.clone()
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
            key,
        } if id == channel => {
            let order = message.parse().unwrap_or_default();
            messages
                .get_mut(&order)?
                .reactions
                .retain(|reaction| key.as_ref().is_some_and(|key| &reaction.key != key));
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
