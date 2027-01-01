//! The small states the window shows: dialogs, pages, cards and sign-in
//! steps, with what each holds while it is open.

use super::*;

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Navigation {
    #[default]
    DirectMessages,
    Server(String),
    /// The Discord account's Favorites, from any server; see `favorites.rs`.
    Favorites,
}

/// The dialog for starting a DM, while it's open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewDm {
    pub query: String,
    /// Who each network found for the query.
    pub discord: Vec<Contact>,
    pub matrix: Vec<Contact>,
    /// The friends ticked for a new group DM, in the order chosen; with one
    /// alone, their DM.
    pub chosen: Vec<Contact>,
    /// A DM is starting, or a group being made.
    pub starting: bool,
    pub error: Option<String>,
}

/// What [`DiscordLink::Failed`] says when Discord turns the email or phone
/// number and password away, which the sign-in form shows beside both
/// fields, as Discord's does.
pub const INVALID_LOGIN: &str = "Login or password is invalid.";

/// The required action of a password Discord wants changed, as the
/// sign-in's `required_actions` names it.
pub const REQUIRED_PASSWORD: &str = "UPDATE_PASSWORD";

/// A linking's task that ended without its result.
pub const LINK_BROKE: &str = "Something went wrong. Try again.";

/// What a field left empty says, as Discord's forms say it.
pub const FIELD_REQUIRED: &str = "This field is required";

/// The required action that asks the account to agree again to Discord's
/// Terms of Service and Privacy Policy, after they changed; it doesn't stop
/// the account from using Discord. The others start `REQUIRE_`.
pub const REQUIRED_AGREEMENTS: &str = "AGREEMENTS";

/// Linking a Discord account by QR code or token, while it's under way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiscordLink {
    /// Discord is checking a pasted token.
    Checking,
    /// Discord wants a two-factor code to finish a password sign-in: the
    /// ticket it sent, the options of a passkey's request when the account
    /// has one, and what was wrong with the last try.
    Mfa {
        ticket: String,
        passkey: Option<String>,
        error: Option<String>,
        /// The account can get the code by text message, as Discord's
        /// "Receive auth code via SMS" offers; and where it went, partly
        /// hidden, once texted, the code typed then being that one, until
        /// the person turns back to their app's or a backup code.
        sms: bool,
        texted: Option<String>,
        /// The account has an authenticator app's codes; without, a backup
        /// code, a text or a passkey.
        totp: bool,
        /// The sign-in, as Discord named it, which goes back with the code.
        instance: Option<String>,
    },
    /// Its owner disabled the account, or asked for it to be deleted
    /// (`scheduled`): Discord's "Restore Account" signs in again with the
    /// same login and password and restores it.
    Disabled {
        login: String,
        password: Secret,
        scheduled: bool,
    },
    /// Discord wants a captcha solved first, on the page at this address,
    /// open in the browser.
    Captcha(String),
    /// Discord doesn't know the place the password sign-in came from: the
    /// email's link, or for a phone number the code texted to it
    /// (`phone`), confirms it. The sign-in goes again with the same login.
    Location {
        login: String,
        password: Secret,
        phone: Option<String>,
        error: Option<String>,
        /// A new code was texted.
        sent: bool,
    },
    /// Forgotten password and account recovery: the screens that take an
    /// email's link.
    Recover(Recover),
    /// Discord suspended the account: its violations, to ask a review of.
    Suspended(Suspension),
    Failed(String),
}

/// Linking by QR code, beside the sign-in form, as Discord's login page
/// keeps its code beside the form: a password tried, refused or asking for
/// a second factor leaves it, and its news leaves the form's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QrLink {
    /// BACKCORD is asking Discord for a code.
    Starting,
    /// The code to scan, as the address it carries.
    Code(String),
    /// Someone scanned it, by their username and avatar, and confirms on
    /// their phone.
    Scanned { name: String, avatar: String },
    /// They confirmed, and Discord wants a captcha solved first, on the
    /// page at this address, open in the browser.
    Captcha(String),
    /// No code could be had: why, with Try again.
    Failed(String),
}

impl QrLink {
    /// Whether its connection is under way, so asking again starts nothing.
    pub fn running(&self) -> bool {
        !matches!(self, QrLink::Failed(_))
    }
}

/// The dialog that sends a friend request by Discord username.
#[derive(Clone, Debug, Default)]
pub struct AddFriend {
    pub sending: bool,
    /// The last request's outcome: who it went to, or why it didn't.
    pub outcome: Option<Result<String, String>>,
    /// Whom Discord suggests, below.
    pub suggestions: FriendSuggestions,
}

/// A dialog from a Discord DM's or member's menu about its person: writing
/// a note or a friend nickname, confirming an unfriending or a block, or in
/// a server, their nickname, a timeout, a kick or a ban.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonDialog {
    pub user: String,
    /// Their name, as the DM or the server shows it.
    pub name: String,
    pub ask: PersonAsk,
    /// Where in Discord's client it was asked from, which unfriending and
    /// blocking tell Discord, such as "ContextMenu".
    pub location: &'static str,
    /// The note, nickname or reason as it stands; `None` while the note is
    /// on its way.
    pub text: Option<String>,
    pub saving: bool,
    pub error: Option<String>,
    /// The Discord server, by its server id, for a member's dialog.
    pub server: Option<String>,
    /// Which of a timeout's [`TIMEOUT_TIMES`], or of a ban's
    /// [`BAN_HISTORY`], is chosen; one past a timeout's, its own length.
    pub choice: usize,
    /// A timeout's own length as written, such as "2h 30m", which
    /// [`timeout_length`] reads.
    pub length: String,
    /// The others picked with `user`, whom its answer acts on too.
    pub others: Vec<String>,
    /// How many of a member change's answers are still to come.
    pub pending: usize,
    /// Those of them already changed, whom trying again leaves alone.
    pub done: Vec<String>,
}

/// What a [`PersonDialog`] asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PersonAsk {
    /// Whether to start a call with them, unless told not to ask again.
    Call,
    Note,
    /// The nickname this account gives a friend.
    Nickname,
    /// Local Nicknames: a name only this account sees, for anyone.
    LocalName,
    /// User Notes: a note only this account sees, without Discord's limit.
    LocalNote,
    /// User Flags: a label only this account sees, by their messages.
    LocalFlag,
    /// User PFP, Edit Users, Disguise and Friend Tags: a look of theirs
    /// only this account sees.
    LocalLook(crate::people_plus::LocalLook),
    /// Name History: the names they went by, to read.
    NameHistory,
    Unfriend,
    Block,
    // A server member's, with [`Action::AskMember`].
    /// Their nickname in the server, this account's own included.
    ServerNickname,
    Timeout,
    Kick,
    Ban,
}

/// The dialog that sets the Discord custom status.
#[derive(Clone, Debug, Default)]
pub struct StatusEditor {
    pub saving: bool,
    pub error: Option<String>,
}

/// When a custom status clears itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClearAfter {
    Never,
    Minutes(u32),
    /// At the next local midnight.
    Today,
}

impl ClearAfter {
    /// Unix milliseconds when it clears, from `now`.
    pub(super) fn at(self, now: chrono::DateTime<chrono::Local>) -> Option<u64> {
        let at = match self {
            ClearAfter::Never => return None,
            ClearAfter::Minutes(minutes) => now + chrono::Duration::minutes(minutes.into()),
            ClearAfter::Today => now
                .date_naive()
                .succ_opt()?
                .and_hms_opt(0, 0, 0)?
                .and_local_timezone(chrono::Local)
                .earliest()?,
        };
        u64::try_from(at.timestamp_millis()).ok()
    }
}

impl NewDm {
    /// Everyone found, Discord's first.
    pub fn people(&self) -> impl Iterator<Item = &Contact> {
        self.discord.iter().chain(&self.matrix)
    }

    /// Whether `user` is ticked.
    pub fn has_chosen(&self, user: &str) -> bool {
        self.chosen.iter().any(|person| person.id == user)
    }

    /// How many more may be ticked: a group holds [`GROUP_LIMIT`], this
    /// account included.
    pub fn room_left(&self) -> usize {
        (GROUP_LIMIT - 1).saturating_sub(self.chosen.len())
    }

    /// A group of those ticked is being made.
    pub(super) fn grouping(&self) -> bool {
        self.starting && self.chosen.len() > 1
    }
}

/// A DM's pinned messages, while their list is open.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pins {
    pub room: String,
    /// The latest pinned first; `None` while they're on their way.
    pub messages: Option<Result<Vec<ChatMessage>, String>>,
    /// The items unpinned since: an answer still on its way lists them.
    pub unpinned: Vec<String>,
    /// Those of them taken off the list, each with its place among all of
    /// them, to put back should Discord refuse.
    pub removed: Vec<(usize, ChatMessage)>,
}

/// A search, while its results show: of a DM, or of a whole Discord server,
/// which stays open while its channels do.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Search {
    /// Where it looks: a DM's room id, or a Discord server's id.
    pub place: String,
    pub query: String,
    pub sort: chat::SearchSort,
    /// The words Discord was asked for, which the results highlight.
    pub words: String,
    /// How many messages it found in all, and the page of them shown, in
    /// `sort`'s order, from 0.
    pub total: u32,
    pub page: u32,
    pub results: Vec<chat::SearchHit>,
    /// The page those are of, once one came: another's stay on screen until
    /// the page asked for comes. And the pages seen before, without their
    /// pictures, which show at once when gone back to.
    pub results_of: Option<u32>,
    pub seen: Vec<(u32, Vec<chat::SearchHit>)>,
    /// A page of results is on its way.
    pub loading: bool,
    /// Discord is indexing what's searched, before it finds anything.
    pub indexing: bool,
    /// Discord found some but is still indexing older messages.
    pub indexing_older: bool,
    pub error: Option<String>,
    /// The results from people this account blocked or ignores show, as
    /// they don't until asked for.
    pub show_hidden: bool,
    /// Search on This PC: what the messages kept on disk have.
    pub kept: KeptSearch,
}

/// What a search found among the messages kept on this computer, which
/// shows until Discord's own answer does.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeptSearch {
    /// Looked for, or left alone as nothing may be looked through.
    pub asked: bool,
    pub loading: bool,
    /// How many it found in all, and the first of them that may show.
    pub total: u32,
    pub hits: Vec<chat::SearchHit>,
    /// The words looked for, which the results highlight.
    pub words: String,
    /// Search Inside Files: what only the text of files has, which stays
    /// beside Discord's answer, as Discord doesn't look there.
    pub files: chat::FilesFound,
}

/// How many results a page of a search holds, as Discord sends them, and
/// the most pages Discord's client goes to.
pub const SEARCH_PAGE: u32 = 25;
pub const SEARCH_PAGES: u32 = 400;

impl Search {
    /// Whether what this computer has shows: while Discord's first page is
    /// on its way, or didn't come.
    pub fn shows_kept(&self) -> bool {
        self.kept.asked
            && self.results.is_empty()
            && (self.loading || self.indexing || self.error.is_some())
    }

    /// How many pages its results take, at most [`SEARCH_PAGES`].
    pub fn pages(&self) -> u32 {
        self.total
            .min(SEARCH_PAGE * SEARCH_PAGES)
            .div_ceil(SEARCH_PAGE)
    }
}

/// Adding friends to a DM, while the picker is open: to a one-to-one DM
/// it makes a new group, with the other person too.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AddPeople {
    pub room: String,
    pub query: String,
    /// The friends chosen, by user id, in the order chosen.
    pub chosen: Vec<String>,
    pub adding: bool,
    pub error: Option<String>,
    /// The group DM that already holds just the DM's other person and those
    /// chosen, by room id and name.
    pub same: Option<(String, String)>,
    /// A group's invite link, once made with "Or, send an invite link":
    /// being made, the link, or why it wasn't.
    pub making_link: bool,
    pub link: Option<String>,
    pub link_error: Option<String>,
}

/// The most people in a Discord group DM, this account included.
pub const GROUP_LIMIT: usize = 10;
/// How long a group DM's invite link lasts, in seconds: a day, as
/// Discord's client asks.
pub const GROUP_INVITE_AGE: u32 = 86_400;

/// The most conversations a message is forwarded to at once, as Discord's
/// client allows.
pub const FORWARD_LIMIT: usize = 5;

/// The most messages the inbox's Keywords keeps, Keyword Notify's.
pub const KEYWORD_HITS: usize = 100;

/// A message being forwarded, while its dialog is open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Forwarding {
    /// The room the messages are in, and their items there, in the
    /// timeline's order.
    pub room: String,
    pub items: Vec<String>,
    /// What the dialog shows of it: its text, or its first file's name.
    pub quote: String,
    /// The conversations chosen, in the order chosen, up to
    /// [`FORWARD_LIMIT`].
    pub chosen: Vec<String>,
    /// The message added to it when it was last sent, which the dialog
    /// shows again after a failure.
    pub note: String,
    /// Why it couldn't be forwarded to those chosen, after a try that
    /// failed there.
    pub error: Option<String>,
    /// What the dialog's search looks for.
    pub query: String,
    /// Those chosen when the search last changed, which list first while
    /// it's empty; see [`AppState::forward_places`].
    pub pinned: Vec<String>,
}

/// An image attachment shown large, and the message's other images to step to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Viewer {
    pub item: String,
    /// The attachment shown, by its place in the message.
    pub index: usize,
    /// Images at viewing size by attachment: `None` while one downloads,
    /// else the image or why it can't show.
    pub pictures: HashMap<usize, Option<Result<Arc<Picture>, &'static str>>>,
}

/// The most the viewer's pictures take beside the one shown, but for the
/// nearest [`VIEWED_NEAREST`]: about five at one pixel each. One stepped
/// back to after it went comes from the disk again.
const VIEWED_BYTES: usize = 48 * 1024 * 1024;
/// The pictures beside the one shown that stay however large: a step either
/// way shows its picture at once.
const VIEWED_NEAREST: usize = 2;

impl Viewer {
    /// Keeps the picture that came for the attachment at `index` of `count`,
    /// letting go of those furthest from the one shown past [`VIEWED_BYTES`].
    pub(super) fn keep(
        &mut self,
        index: usize,
        count: usize,
        picture: Result<Arc<Picture>, &'static str>,
    ) {
        self.pictures.insert(index, Some(picture));
        let shown = self.index;
        let mut others: Vec<(usize, usize)> = self
            .pictures
            .iter()
            .filter(|(at, _)| **at != shown)
            .filter_map(|(at, kept)| match kept {
                Some(Ok(picture)) => Some((*at, picture.rgba.len())),
                _ => None,
            })
            .collect();
        // Stepping goes round: the last is beside the first.
        others.sort_by_key(|(at, _)| {
            let apart = at.abs_diff(shown);
            apart.min(count.saturating_sub(apart))
        });
        let mut bytes = 0;
        for (place, (at, size)) in others.into_iter().enumerate() {
            bytes += size;
            if place >= VIEWED_NEAREST && bytes > VIEWED_BYTES {
                self.pictures.remove(&at);
            }
        }
    }
}

/// A person's profile card: beside the member list, or large over the window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileView {
    pub profile: Profile,
    /// The room it was opened in, whose server's profile it shows.
    pub room: Option<String>,
    pub large: bool,
    /// The rest of a Discord profile is on its way.
    pub loading: bool,
    /// It shows the profile BACKCORD kept from before while Discord's comes.
    pub kept: bool,
    /// Why Discord didn't give the rest.
    pub note: Option<String>,
    /// Whether `profile`'s note, this account's on them, is Discord's.
    pub note_load: NoteLoad,
    /// When Discord was last asked for it.
    pub asked: Option<std::time::Instant>,
    /// It's asked for again while it shows, which nothing on screen says.
    pub refreshing: bool,
    /// Its person changed since it was asked for.
    pub changed: bool,
    /// This account's board was put in another order since it was asked for
    /// again: the answer on its way may have the order before.
    pub board_moved: bool,
    /// The full profile's Board, Activity or Wishlist tab has been opened,
    /// so a profile that comes later is asked after in turn.
    pub board_open: bool,
    pub activity_open: bool,
    pub wishlist_open: bool,
}

/// Whether Discord told this account's note on someone. Until it did there
/// may be one, which a note written over it would erase unseen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NoteLoad {
    #[default]
    Loading,
    /// It didn't come, and can be asked for again.
    Failed,
    /// It came, empty for none.
    Came,
}

/// A tab on the full profile that asks Discord for more when it first opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileTab {
    Board,
    Activity,
    Wishlist,
}

/// A screen the top of the DM list opens in place of a conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DmScreen {
    /// The Discord friends list.
    Friends,
    /// Friend requests, message requests and spam.
    Requests,
    /// Discord's Shop.
    Shop,
    /// Discord's App Directory.
    Apps,
    /// Every server's scheduled events.
    Events,
}

/// Somewhere the main area shows, which the title bar's back and forward
/// arrows return to. Settings are not one: they open over the window, as in
/// Discord's client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HistoryPlace {
    /// A conversation, by its room id.
    Room(String),
    /// A screen of the DM list.
    Dm(DmScreen),
    /// Browse Channels, for the server with this id.
    Browse(String),
    /// Server Boosts, for the server with this id.
    Boosts(String),
}

/// A role someone clicked in a message: its name and the members known to have it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoleView {
    pub id: String,
    pub name: String,
    pub color: Option<u32>,
    /// `None` while they're on their way.
    pub members: Option<Vec<ChatMember>>,
}

/// What the composer's next send does in a room, besides sending a new message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Compose {
    Reply {
        item: String,
        author: String,
        body: String,
        emoji: Vec<chat::CustomEmoji>,
        /// Whether the reply notifies the person it replies to.
        ping: bool,
    },
}

/// A message of this account's being edited in place, as Discord's inline
/// editor does: its own field, apart from the room's draft and from a reply
/// the composer has open. One message is edited at a time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Editing {
    /// The room the message is in, which may be the thread beside.
    pub room: String,
    pub item: String,
    /// The text as it stands in the field.
    pub text: String,
    /// The text the field started with, to tell an edit that changed nothing.
    pub original: String,
    /// How many files of its own the message had as the edit opened, which
    /// `removed` counts among.
    pub own_files: usize,
    /// The message's own files taken off, by their place among its
    /// attachments, in the order taken.
    pub removed: Vec<usize>,
    /// Add Attachments: files that go with the edit, after those it keeps.
    pub added: Vec<chat::Staged>,
    /// Silent Edit: saved as a new message with the new text, quietly,
    /// answering what the old one answered, and the old one deleted, so
    /// nobody is notified and no "(edited)" shows.
    pub silent: bool,
}

/// An edit on its way to Discord, as it was saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saving {
    pub edit: Editing,
    /// What was written in the composer and went as this edit, with Message
    /// Burst or Sed Edit: refused, it goes back there.
    pub joined: Option<String>,
}

/// The room Channel Peek last looked into, kept a moment after it's let go
/// of, for the same one looked into again.
#[derive(Clone, Debug)]
pub struct Peek {
    pub room: String,
    /// Its newest messages, the oldest first, or why they didn't come; none
    /// while they're on their way.
    pub messages: Option<Result<Vec<crate::chat::InboxMessage>, String>>,
    pub shown: bool,
    pub asked: std::time::Instant,
}

/// The inbox's messages: those of its Mentions tab, or of its Unreads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inbox {
    /// The mentions marked read here: an answer on its way lists them.
    pub dismissed: Vec<String>,
    pub mentions: bool,
    /// The Mentions tab's filters its messages were asked with.
    pub filter: crate::chat::MentionFilter,
    pub messages: Vec<crate::chat::InboxMessage>,
    /// Asked for, and not come yet.
    pub loading: bool,
    pub error: Option<String>,
}
