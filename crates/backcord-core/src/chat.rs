//! The desktop owns presentation; this task owns the networks and voice.
//! Matrix and Discord are Cargo features, so a build carries either or both.
//! Each network runs in its own module beside this one: `matrix_chat` and
//! `discord_text`. This module routes the UI's commands to them.
use std::{collections::HashMap, num::NonZeroU64, path::PathBuf, sync::Arc};

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use crate::{
    network::{Capabilities, Network},
    voice,
};

/// The text limit BACKCORD enforces before queueing a message or an edit.
pub const MAX_MESSAGE_BYTES: usize = 16_000;
/// Larger downloads only get a file card, never an inline preview.
pub(crate) const MAX_PREVIEW_DOWNLOAD_BYTES: usize = 20 * 1024 * 1024;
pub const PREVIEW_WIDTH: u32 = 550;
pub const PREVIEW_HEIGHT: u32 = 400;

/// Tells the previews asked for from now on how many of the display's pixels
/// a unit of the window is, so they come as sharp as they show.
#[cfg(feature = "discord")]
pub fn set_preview_scale(scale: f32) {
    backcord_discord::message::set_picture_scale(scale);
}

/// The pictures a pinned message's or a search result's card shows at
/// most; it names the rest.
pub const FOUND_PICTURES: usize = 4;
/// The image viewer shows pictures up to this size, a still with as many of
/// the display's pixels for each as previews have, so a full-size photo
/// costs at most about 9 MiB, or 35 MiB at twice the scale, while it's open.
pub const VIEW_WIDTH: u32 = 1920;
pub const VIEW_HEIGHT: u32 = 1200;

/// A custom typing indicator (Discord's Nitro perk), the Discord crate's
/// type; a build without Discord has the same type of its own, so the
/// typing line and the profile editor read the same everywhere.
#[cfg(feature = "discord")]
pub use backcord_discord::typing_style::{self, TypingAnimation, TypingEmoji, TypingStyle};
#[cfg(not(feature = "discord"))]
#[path = "../../backcord-discord/src/typing_style.rs"]
pub mod typing_style;
/// What someone is doing on Discord: a game, music, a stream or a Hang
/// status, shared as the gateway parsed it.
pub use backcord_discord::activity::{Activities, Activity, Kind as ActivityKind};
pub use backcord_discord::activity::{
    VoiceActivity, application_icon, application_limit, application_name,
};
#[cfg(not(feature = "discord"))]
pub use typing_style::{TypingAnimation, TypingEmoji, TypingStyle};

mod averaged;
mod billing;
mod moving;
pub use billing::*;
mod community;
pub use community::*;
mod family;
pub use family::*;
mod shop;
pub use shop::*;

pub use backcord_discord::app_directory::{
    Category as DirectoryCategory, Command as DirectoryCommand, Details as DirectoryApp,
    Listing as DirectoryListing, Page as DirectoryPage,
};

pub use backcord_discord::insights::{
    Chart as InsightsChart, Figure as InsightsFigure, Insights, Tab as InsightsTab,
    Table as InsightsTable,
};

pub use backcord_discord::role_check::{Changed as RoleChanged, RoleCheck, RoleCheckAsk};

mod room_template;
mod server_backup;
pub use room_template::*;
pub use server_backup::*;

pub use backcord_discord::app_store::{AppSku, Kind as AppSkuKind, Price as AppSkuPrice};

/// What buying from an app's store, through a premium button, asks
/// Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppPurchaseAsk {
    /// The SKU's listing and the payment methods.
    Load { sku: String },
    /// What buying it through `source` would charge, as the checkout
    /// `load_id`.
    Preview {
        sku: String,
        source: String,
        currency: Option<String>,
        load_id: String,
    },
    /// The purchase, sent once.
    Buy(Box<ShopPurchase>),
}

/// What Discord answered an [`AppPurchaseAsk`] with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppPurchaseAnswer {
    Loaded {
        sku: String,
        result: Result<Box<(AppSku, Vec<PaymentMethod>)>, String>,
    },
    Previewed {
        load_id: String,
        source: String,
        result: Result<ShopInvoice, String>,
    },
    Bought {
        load_id: String,
        outcome: ShopOutcome,
    },
    /// A captcha Discord asks for before the purchase, its page.
    Captcha(String),
}

/// What the App Directory asks Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DirectoryAsk {
    Categories,
    /// A page of the search, by words, in a category or all.
    Search {
        query: String,
        category: Option<u64>,
        page: u32,
    },
    /// An app's page, by its id.
    App(String),
}

/// What Discord answered the App Directory with, each with what it asked.
#[derive(Clone, Debug)]
pub enum DirectoryAnswer {
    Categories(Result<Vec<DirectoryCategory>, String>),
    Searched {
        query: String,
        category: Option<u64>,
        page: u32,
        result: Result<DirectoryPage, String>,
    },
    App {
        id: String,
        result: Box<Result<DirectoryApp, String>>,
    },
}

/// The Discord account's privacy and safety settings, and a change to them.
#[cfg(feature = "discord")]
pub use backcord_discord::{
    message::Sensitive,
    privacy::{self, Change as PrivacyChange, Privacy},
};

/// Only Discord marks media as sensitive.
#[cfg(not(feature = "discord"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Sensitive;

/// Only Discord has privacy settings.
#[cfg(not(feature = "discord"))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrivacyChange {}
#[cfg(not(feature = "discord"))]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Privacy;

/// What the member list's Activity panel shows, from Discord's feed.
#[cfg(feature = "discord")]
pub use backcord_discord::activity_feed::{Entry as FeedEntry, Person as FeedPerson};

/// Only Discord has a feed.
#[cfg(not(feature = "discord"))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FeedEntry {}
#[cfg(not(feature = "discord"))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FeedPerson {}

/// The apps' commands a place offers, as Discord's command indexes list
/// them; see `backcord_discord::commands`.
#[cfg(feature = "discord")]
pub use backcord_discord::commands::CommandIndex;

mod account;
mod emoji;
mod event;
mod files;
mod inbox;
mod joining;
mod media_wall;
mod message;
mod own_profile;
mod people;
mod pictures;
mod profile;
mod rooms;
mod scheduled_events;
mod sending;
mod server_actions;
mod server_settings;
mod text;
mod unfinished;

pub use account::*;
pub use emoji::*;
pub use event::*;
pub use files::*;
pub use inbox::*;
pub use joining::*;
pub use media_wall::*;
pub use message::*;
pub use own_profile::*;
pub use people::*;
pub use pictures::*;
pub use profile::*;
pub use rooms::*;
pub use scheduled_events::*;
pub use sending::*;
pub use server_actions::*;
pub use server_settings::*;
pub use text::*;
pub use unfinished::*;

/// Only Discord has apps' commands.
#[cfg(not(feature = "discord"))]
#[derive(Clone, Debug, PartialEq)]
pub enum CommandIndex {}

/// Makes `list` share `items`, keeping what it held at each place where the
/// item there is the same one, or equal to it. Returns whether it changed.
pub fn sync_list<'a, T: PartialEq + 'a>(
    list: &mut Vec<Arc<T>>,
    items: impl IntoIterator<Item = &'a Arc<T>>,
) -> bool {
    sync_with(
        list,
        items,
        |held, item| Arc::ptr_eq(held, item) || **held == ***item,
        Arc::clone,
    )
}

/// [`sync_list`] for items made afresh: the list keeps what it held where
/// that's equal to the new item, so whoever shares it goes on sharing it.
pub fn share_list<T: PartialEq>(
    list: &mut Vec<Arc<T>>,
    items: impl IntoIterator<Item = T>,
) -> bool {
    sync_with(list, items, |held, item| **held == *item, Arc::new)
}

fn sync_with<T, I>(
    list: &mut Vec<Arc<T>>,
    items: impl IntoIterator<Item = I>,
    same: impl Fn(&Arc<T>, &I) -> bool,
    share: impl Fn(I) -> Arc<T>,
) -> bool {
    let mut changed = false;
    let mut count = 0;
    for item in items {
        match list.get_mut(count) {
            Some(held) if same(held, &item) => {}
            Some(held) => {
                *held = share(item);
                changed = true;
            }
            None => {
                list.push(share(item));
                changed = true;
            }
        }
        count += 1;
    }
    changed |= list.len() > count;
    list.truncate(count);
    // Growing a room at a time can leave room for twice as many.
    if list.capacity() > count + count / 4 {
        list.shrink_to_fit();
    }
    changed
}

/// How loading history ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum History {
    /// It's in the timeline. With `start` the room's first message is
    /// loaded, so there's nothing before it; with `present` its newest is,
    /// so the timeline follows live messages. Without `present` it's a
    /// window of older messages, which live ones don't go in.
    Loaded { start: bool, present: bool },
    /// It failed, and [`Event::RoomError`] said why.
    Failed,
}

/// Which history a page loaded; see [`Event::HistoryLoaded`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// [`Command::Earlier`].
    Earlier,
    /// [`Command::Later`].
    Later,
    /// [`Command::Around`].
    Around,
    /// What's kept of a Discord channel shows, with its newest page on its way,
    /// which may bring messages newer than those: a "New" divider waits for it.
    Kept,
    /// The newest page of a Discord channel, as it opens or loads again:
    /// what shows of it by then is all there is.
    Latest,
}

pub enum Start {
    Restore,
    Login {
        homeserver: String,
        username: String,
        password: String,
    },
}

/// What the UI asks of the networks and voice. [`Command::route`] decides
/// which of them carries out each one.
#[derive(Clone)]
pub enum Command {
    Voice(voice::Command),
    /// For the linked Discord account alone.
    Discord(DiscordCommand),
    /// Show a room. Every network hears it, so each closes its own open room
    /// when another network's room opens.
    Open(String),
    /// Show a Discord thread, by room id, beside the open room, as Discord
    /// opens a thread from its channel; or with none, stop. Its timeline
    /// comes as the open room's does.
    Aside(Option<String>),
    /// Close the open room, on every network.
    CloseRoom,
    /// Queue a Markdown message, optionally replying to an item, with the
    /// files at `files`. Matrix sends each file as its own message, then the
    /// text.
    Send {
        room: String,
        body: String,
        reply: Option<String>,
        options: SendOptions,
        files: Vec<OutgoingFile>,
    },
    /// Edit an item's text; `removed` takes those of its own files off, by
    /// their place among its attachments, and `added` (Discord's alone)
    /// puts more after those it keeps.
    Edit {
        room: String,
        item: String,
        body: String,
        removed: Vec<usize>,
        added: Vec<OutgoingFile>,
    },
    /// Forward an item of the open room to `target`, then send `note` there
    /// as a message of its own, if any. On Discord, `silent` notifies
    /// nobody of either, as `@silent` does.
    Forward {
        room: String,
        /// One or several, forwarded one after another in this order; the
        /// note follows the last.
        items: Vec<String>,
        target: String,
        note: Option<String>,
        silent: bool,
    },
    React {
        room: String,
        item: String,
        key: String,
    },
    /// Adds this account's super reaction to an item, or takes it back.
    SuperReact {
        room: String,
        item: String,
        key: String,
    },
    /// Who reacted to an item with `key`: up to `limit` of them, after the
    /// one with id `after`. [`Event::Reactors`] follows.
    Reactors {
        room: String,
        item: String,
        key: String,
        after: Option<String>,
        limit: u32,
    },
    /// Vote for `answers` of a Discord poll in place of this account's vote;
    /// none takes it back.
    Vote {
        room: String,
        item: String,
        answers: Vec<u64>,
    },
    /// Post a poll in a Discord conversation. [`Event::PollPosted`] follows.
    SendPoll {
        room: String,
        poll: NewPoll,
    },
    /// Close this account's Discord poll now.
    EndPoll {
        room: String,
        item: String,
    },
    /// What was given to the app's command an item answers.
    /// [`Event::UsedOptions`] follows.
    UsedOptions {
        room: String,
        item: String,
    },
    /// Who voted for `answer` of a Discord poll, as [`Command::Reactors`]
    /// asks who reacted. [`Event::Reactors`] follows, with the answer's id
    /// as its key.
    Voters {
        room: String,
        item: String,
        answer: u64,
        after: Option<String>,
        limit: u32,
    },
    /// Remove someone else's reaction to an item, as a Discord moderator.
    RemoveReactor {
        room: String,
        item: String,
        key: String,
        user: String,
    },
    /// Remove every reaction to a Discord message, or with `key` every one
    /// of that reaction, as a moderator.
    RemoveReactions {
        room: String,
        item: String,
        key: Option<String>,
    },
    /// Remove a Discord message's embeds for everyone.
    SuppressEmbeds {
        room: String,
        item: String,
    },
    Delete {
        room: String,
        item: String,
        /// Clean Delete: one's own message is edited to a dot first, so
        /// what logs deleted messages keeps nothing of it.
        scrub: bool,
    },
    /// Pin a Discord message to its channel's pinned messages, or unpin it.
    Pin {
        room: String,
        item: String,
        pinned: bool,
    },
    Retry {
        room: String,
        item: String,
    },
    Cancel {
        room: String,
        item: String,
    },
    /// Save the attachment at `index` in an item's attachments.
    SaveAttachment {
        room: String,
        item: String,
        index: usize,
        path: PathBuf,
    },
    /// Download the picture of the attachment at `index` in an item's
    /// attachments, for the clipboard; it arrives as [`Event::Copied`].
    CopyAttachment {
        room: String,
        item: String,
        index: usize,
    },
    /// Download a text file attachment, within [`FILE_PREVIEW_LIMIT`], for
    /// its card's preview; it arrives as [`Event::FilePreview`].
    PreviewFile {
        room: String,
        item: String,
        index: usize,
    },
    /// Download an image attachment at viewing size; it arrives as
    /// [`Event::Image`]. `ahead`, as the pointer comes onto it, it's only
    /// kept for the viewer, which then opens with it at once.
    ViewImage {
        room: String,
        item: String,
        index: usize,
        ahead: bool,
    },
    /// Play an attachment's video where its poster shows, at most `width`
    /// by `height` pixels, on `speakers`, stopping any other; it goes as
    /// [`Event::Video`].
    PlayVideo {
        room: String,
        item: String,
        index: usize,
        width: u32,
        height: u32,
        speakers: Option<String>,
    },
    /// Ready a video, voice message or sound file the pointer is on, so it
    /// plays at once if pressed: its first bytes download, and a worker waits
    /// for a video.
    WarmVideo {
        room: String,
        item: String,
        index: usize,
    },
    /// Control the video playing.
    Video(VideoCommand),
    /// Play a voice message's recording, or the sound file that's the
    /// message's attachment `index`, on `speakers`, from where it was
    /// paused, or from the start in place of any other; it goes as
    /// [`Event::VoiceMessage`].
    PlayVoiceMessage {
        room: String,
        item: String,
        index: usize,
        speakers: Option<String>,
        tuning: VoiceTuning,
    },
    /// Move a voice message to `at_ms` into its recording, playing or
    /// paused as it was; in place of any other, it loads to wait there
    /// paused on `speakers`.
    MoveVoiceMessage {
        room: String,
        item: String,
        index: usize,
        at_ms: u64,
        speakers: Option<String>,
        tuning: VoiceTuning,
    },
    /// Pause the voice message playing.
    PauseVoiceMessage,
    /// Stop the voice message playing and let go of its file and speakers.
    StopVoiceMessage,
    /// Play the voice message playing as fast and loud as this says.
    TuneVoiceMessage(VoiceTuning),
    /// Play the video and the voice message playing on these speakers from
    /// now on, or on the default ones.
    PlayOn(Option<String>),
    /// Look for people to start a DM with; each network answers with
    /// [`Event::People`].
    FindPeople {
        query: String,
    },
    /// Open the DM with someone [`Event::People`] found, starting it if there's none;
    /// [`Event::DmStarted`] follows.
    StartDm {
        id: String,
        discord: bool,
    },
    /// This account is typing in a room, or stopped. Backends tell others no more
    /// often than their network expects.
    Typing {
        room: String,
        typing: bool,
    },
    /// Mark a room read up to its newest message. Matrix sends a read
    /// receipt; Discord marks it read in BACKCORD, and on Discord with `sync`.
    MarkRead {
        room: String,
        sync: bool,
    },
    /// Store a room's composer text in the encrypted session store; empty text clears it.
    SaveDraft {
        room: String,
        body: String,
    },
    /// Load the page of history before the room's oldest loaded message;
    /// [`Event::HistoryLoaded`] follows. A backend loads one page at a time
    /// per room, and answers at once when the first message is loaded.
    Earlier(String),
    /// Load the page after the newest message of a window of older
    /// messages, which [`Command::Around`] opened; [`Event::HistoryLoaded`]
    /// follows, and says when the window reached the newest message.
    Later(String),
    /// Show the messages around an item of the open room in place of its
    /// timeline: a window of older messages, unless it reaches the newest.
    /// [`Event::HistoryLoaded`] answers first; the timeline follows, the
    /// window or, when loading it failed, what was shown. Any page of
    /// history on its way is dropped.
    Around {
        room: String,
        item: String,
    },
    /// Show the room's newest messages again in place of a window of older
    /// ones, reusing those the backend kept where it can.
    Present(String),
    /// The timeline items in or near the viewport. Only their image previews
    /// need decoding; metadata for other loaded items stays available. While
    /// the timeline follows its newest message, `at_end`, a busy one lets go
    /// of its oldest; rows above go without moving it only then.
    VisibleMessages {
        room: String,
        items: Vec<String>,
        at_end: bool,
    },
    /// Join a Matrix room this account is invited to, or decline.
    AnswerInvitation {
        room: String,
        accept: bool,
    },
    Recover(String),
    RefreshTrust,
    RetrySync,
    Logout,
}

/// A use of a bot's control or form, as [`DiscordCommand::Interact`] sends
/// it; `discord_text` turns it into Discord's body.
#[derive(Clone, Debug, PartialEq)]
pub enum Interaction {
    /// A button clicked, or options picked in a select menu, under a message.
    Component {
        nonce: String,
        /// None in a DM.
        guild: Option<String>,
        channel: String,
        message: String,
        message_flags: u64,
        /// The message's `application_id`, or else its author's id, which a
        /// bot's user shares with its app, as Discord's client sends it.
        application: String,
        /// 2 for a button, 3 and 5-8 for the select menus.
        component_type: u64,
        custom_id: String,
        /// The options picked, for a select menu.
        values: Option<Vec<String>>,
    },
    /// A form a bot opened, submitted with what was entered.
    Modal {
        nonce: String,
        guild: Option<String>,
        channel: String,
        application: String,
        id: String,
        custom_id: String,
        /// A file upload's `values` are its files' places in `files`, as
        /// `"0"` for the first.
        components: serde_json::Value,
        /// The files its file uploads carry, which go in the same request.
        files: Vec<PathBuf>,
    },
}

impl Interaction {
    pub fn nonce(&self) -> &str {
        match self {
            Self::Component { nonce, .. } | Self::Modal { nonce, .. } => nonce,
        }
    }
}

/// An app command to run or to complete, with the options entered so far;
/// `discord_text/interactions.rs` sends it.
#[derive(Clone, Debug, PartialEq)]
pub struct CommandRun {
    pub nonce: String,
    pub room: String,
    pub application: String,
    /// The command as Discord's index gives it.
    pub command: Arc<serde_json::Value>,
    /// The options as `/interactions` takes them: `{type, name, value}`
    /// each, a subcommand or group as `{type: 1 or 2, name, options}`. A
    /// file option's `value` is its index in `files` as a string, `"0"`
    /// for the first. For an autocomplete, the option being typed has
    /// `focused: true`.
    pub options: serde_json::Value,
    /// The message or user a context-menu command acts on.
    pub target: Option<String>,
    /// The files of its attachment options, in order, which go in the same
    /// request: an attachment option's `value` is its file's place here, as
    /// `"0"`. An autocomplete sends none.
    pub files: Vec<PathBuf>,
}

/// Game Mentions, in Plugins: what's asked of Discord's games.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GameAsk {
    /// The games whose names match what's typed.
    Search(String),
    /// The games with these ids.
    Named(Vec<String>),
}

/// A game as Discord's catalogue has it: a search gives its id and name,
/// its own object the rest.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GameInfo {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub publishers: Vec<String>,
    pub developers: Vec<String>,
    /// When it first came out, as a date.
    pub released: Option<String>,
    /// Its pages on the web.
    pub links: Vec<String>,
}

/// What an attachment's link is wanted for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkUse {
    /// Opened in the browser.
    Open,
    /// Copied.
    Copy,
    /// Its picture searched for, with the window's search engine at this
    /// place in its list.
    Search(u8),
}

/// Commands only the linked Discord account carries out.
#[derive(Clone)]
pub enum DiscordCommand {
    /// Fetches the Activity panel's feed; [`Event::ActivityFeed`] follows,
    /// and [`Event::ActivityFeedDue`] when it's time to ask again.
    ActivityFeed,
    /// Who of these people a channel's Activity panel may show;
    /// [`Event::ActivityPeople`] follows.
    ActivityPeople {
        room: String,
        users: Vec<Arc<str>>,
    },
    /// Asks where someone's Rich Presence button leads;
    /// [`Event::ActivityButton`] follows with a link.
    ActivityButton {
        user: String,
        session: String,
        application: String,
        at: usize,
    },
    /// Joins the game a Rich Presence invite is for;
    /// [`Event::GameJoined`] follows.
    JoinGame(Arc<GameInvite>),
    /// Listen Along with someone, from their Spotify activity or an invite's
    /// card (its message): [`Event::ListenedAlong`] follows.
    ListenAlong {
        user: String,
        message: Option<String>,
    },
    /// Invites the open conversation to listen along with this account's
    /// Spotify; [`Event::ListenInviteFailed`] follows when it failed.
    InviteToListenAlong {
        room: String,
    },
    /// Asks someone to be invited to their game's party;
    /// [`Event::AskedToJoin`] follows when it failed.
    AskToJoin {
        user: String,
        application: String,
        party: Option<String>,
    },
    /// Downloads these pictures for the disk cache alone, decoding none and
    /// holding none in memory: what a start prefetches so that the picker's
    /// first look finds its emoji kept. See [`Pictures::prefetch`].
    PrefetchPictures(Vec<String>),
    /// Uses a bot's button or select menu, or submits the form it opened,
    /// as the person just did. [`Event::InteractionSucceeded`],
    /// [`Event::InteractionFailed`], [`Event::InteractionModal`] or, with no
    /// word from Discord, [`Event::InteractionSettled`] follows, by its nonce.
    /// See `discord_text/interactions.rs`.
    Interact(Box<Interaction>),
    /// The commands of `room`: its server's command index, or its DM's,
    /// with the user-installed apps'. Sent only once the person types `/`,
    /// never ahead; the service keeps each index until Discord says it
    /// changed. [`Event::CommandIndex`] follows. See
    /// `discord_text/app_commands.rs`.
    CommandIndex {
        room: String,
    },
    /// Runs an app's command in `room`, as typed or chosen from a menu.
    /// [`Event::InteractionCreated`] follows once Discord passed it to the
    /// app, then [`Event::InteractionSucceeded`],
    /// [`Event::InteractionFailed`], [`Event::InteractionModal`] or
    /// [`Event::InteractionSettled`], by its nonce. See
    /// `discord_text/interactions.rs`.
    RunCommand(Box<CommandRun>),
    /// Asks an app for its choices for the option being typed, on a
    /// keystroke in it, once typing pauses for 300 ms.
    /// [`Event::AutocompleteChoices`] follows for the newest alone; an
    /// older one, or one the app didn't answer, gets nothing.
    Autocomplete(Box<CommandRun>),
    /// Hides the ephemeral message `item` in `room`, as Discord's "Dismiss
    /// message" does: only here, with no request, for good.
    DismissEphemeral {
        room: String,
        item: String,
    },
    /// Signs an attachment's link that ran out anew, to use as asked:
    /// [`Event::AttachmentLink`] follows, with the old one when Discord
    /// gives none.
    AttachmentLink(String, LinkUse),
    /// Takes every deleted message Message Logger kept out of `room`'s
    /// chat: only here, with no request, for good.
    DismissDeleted {
        room: String,
    },
    /// What the messages shown are drawn with changed here (a plugin's
    /// switch, someone marked or renamed on this computer): those open are
    /// made again, with no request; nothing when they'd be the same.
    RenderAgain,
    /// Encrypted Messages: sets `room`'s chat password and whether what's
    /// sent there goes encrypted, or with no password forgets them.
    SecretChat {
        room: String,
        password: Option<String>,
        send: bool,
    },
    /// Download `url` from Discord into `path`; [`Event::Saved`] follows,
    /// said in `room`.
    SaveUrl {
        room: String,
        url: String,
        path: std::path::PathBuf,
    },
    /// The GIF picker's home: trending terms with a GIF each, and a GIF for
    /// "Trending GIFs"; [`Event::GifCategories`] follows.
    GifCategories,
    /// Fetches ahead the favourite GIFs at these addresses that are cheap to
    /// keep, videos and small files; a tile makes the others'
    /// thumbnails when it first shows. The list is the whole set: what's kept
    /// of a GIF no longer favourited goes.
    PrefetchFavorites(Vec<String>),
    /// GIFs for a search, or with `None` those trending; [`Event::Gifs`]
    /// follows.
    Gifs(Option<String>),
    /// Terms to search for instead of one; [`Event::GifSuggestions`] follows.
    GifSuggestions(String),
    /// Tell Discord's GIF provider a search for `query` led to the GIF `id`.
    GifPicked {
        id: String,
        query: String,
    },
    /// Fetch the account's favourite GIFs; [`Event::FavoriteGifs`] follows,
    /// after [`Event::DiscordEmojis`], from the same settings.
    FavoriteGifs,
    /// Fetch which servers and channels the account used, and when, as
    /// Discord's clients count them; [`Event::PlacesUsed`] follows.
    PlacesUsed,
    /// Read every room's draft kept on disk, for the quick switcher's
    /// Drafts; an [`Event::Draft`] follows for each.
    Drafts,
    /// Read a room's draft kept on disk again, as the window comes back in
    /// front: another BACKCORD on this login may have changed it
    /// ([`Event::DraftElsewhere`]).
    DraftAgain {
        room: String,
    },
    /// Keep on disk what a room's composer holds beside its draft: the
    /// message it replies to, the edit under way and the files waiting.
    /// Nothing in it clears what was kept. [`Event::Unfinished`] gives it
    /// back the first time the room opens after a start.
    KeepUnfinished {
        room: String,
        what: Box<Unfinished>,
    },
    /// Fetch which app commands the account used, and when, as Discord's
    /// clients count them; [`Event::CommandsUsed`] follows.
    CommandsUsed,
    /// Keep these as the account's favourite GIFs, in place of the old.
    SetFavoriteGifs(Vec<FavoriteGif>),
    /// Keep these as the account's favourite emoji, in place of the old: each
    /// a custom emoji's id or a Unicode emoji's Discord name.
    SetFavoriteEmojis(Vec<String>),
    /// Download a GIF's picture and decode it to fit `width` by `height`;
    /// [`Event::GifPicture`] follows. A favourite's comes from a thumbnail
    /// kept on disk, made the first time.
    GifPicture {
        url: String,
        width: u32,
        height: u32,
        favorite: bool,
    },
    /// Discord's default sticker packs, as its own client offers them;
    /// [`Event::StickerPacks`] follows, and [`Event::KeptStickerPacks`] first
    /// when BACKCORD kept them.
    StickerPacks,
    /// Read the profile frames kept on disk and, once a day, every frame
    /// the shop sells, so a card shows its frame at once.
    ProfileFrames,
    /// Download a sticker's picture and decode it for the picker's tile, a
    /// Lottie one drawn as it animates; [`Event::StickerPicture`] follows.
    StickerPicture {
        url: String,
    },
    /// Post sticker `id` in `room` as a message of its own, as Discord's
    /// client does; the gateway shows it.
    SendSticker {
        room: String,
        id: String,
    },
    /// The members of a Discord role in the room's server, as far as they're known;
    /// [`Event::RoleMembers`] follows.
    RoleMembers {
        room: String,
        role: String,
    },
    /// Look for the room's members whose names start with `query`, beyond those
    /// listed; they arrive as [`Event::MemberMatches`]. Only Discord servers need it.
    SearchMembers {
        room: String,
        query: String,
    },
    /// Look for people whose names start with `query` for the quick
    /// switcher, in every server in common too, as Discord's does; they
    /// arrive as [`Event::SwitcherPeople`].
    SwitcherPeople {
        query: String,
    },
    /// Accept a Discord message request, or ignore it.
    AnswerRequest {
        room: String,
        accept: bool,
    },
    /// Decline a Discord DM call ringing this account.
    DeclineCall {
        room: String,
    },
    /// Send a Discord user a friend request or accept theirs, or with
    /// `add` false, ignore theirs or cancel this account's.
    Friend {
        user: String,
        add: bool,
    },
    /// Send a friend request to whoever has this Discord username;
    /// [`Event::FriendAdded`] follows.
    AddFriend {
        username: String,
    },
    /// Change how this account stands with a Discord user, from `location`
    /// in Discord's client, such as "ContextMenu"; ignoring sends none. The
    /// lists change when Discord confirms it; a failure comes back as
    /// [`Event::Error`].
    Relationship {
        user: String,
        change: RelationshipChange,
        location: &'static str,
    },
    /// Fetch this account's note on a Discord user; [`Event::Note`] follows.
    Note {
        user: String,
    },
    /// The inbox's messages: those that mention this account, as
    /// `filter` picks them, or the unread ones of these rooms, each after
    /// the message last read there; [`Event::InboxRoom`] follows for each
    /// of these rooms as it answers, then [`Event::Inbox`]. Once `wanted`
    /// says nobody waits, no more rooms are asked about and nothing follows.
    Inbox {
        mentions: bool,
        rooms: Vec<(String, Option<String>)>,
        filter: MentionFilter,
        wanted: Wanted,
    },
    /// Reads a room's newest messages for Channel Peek, as the inbox reads its
    /// rooms': nothing opens and nothing is marked read; [`Event::Peeked`]
    /// follows.
    Peek {
        room: String,
    },
    /// Takes a message, by its Discord id, off the account's recent
    /// mentions, as the inbox's Mentions marks its top one read.
    DeleteRecentMention {
        message: String,
    },
    /// Fetches the inbox's For You; [`Event::ForYou`] follows.
    ForYou,
    /// Marks something of For You read, or takes it away, by its id.
    ReadForYou(String),
    RemoveForYou(String),
    /// Fetches this account's bookmarked messages; [`Event::Bookmarks`]
    /// follows.
    Bookmarks,
    /// Reads Private Bookmarks' messages from this computer's disk, for the
    /// login now; [`Event::KeptBookmarks`] follows, with the same number.
    KeptBookmarks(u64),
    /// Reads the bookmarks' folders and Pin for Me's messages from it;
    /// [`Event::KeptShelf`] follows, with the same number.
    KeptShelf(u64),
    /// Reads the saved searches and the inbox's To do from it;
    /// [`Event::KeptToDo`] follows, with the same number.
    KeptToDo(u64),
    /// Reads the scheduled messages' queue from it;
    /// [`Event::KeptScheduled`] follows, with the same number.
    KeptScheduled(u64),
    /// Bookmarks the message `item` of `room`, or with `due_at` (Unix
    /// milliseconds) sets its reminder, or takes either away;
    /// [`Event::Bookmarked`] follows.
    Bookmark {
        room: String,
        item: String,
        saved: bool,
        due_at: Option<u64>,
    },
    /// Set this account's note on a Discord user, or the nickname it gives a
    /// friend; empty clears it. [`Event::PersonSaved`] follows.
    SetNote {
        user: String,
        note: String,
    },
    SetNickname {
        user: String,
        nickname: String,
    },
    /// Learn of a Discord thread, by room id, so it lists while it's open,
    /// in place of the open room or `beside` it: Discord tells a user
    /// account only of the threads it's in. [`Event::ThreadOpened`] follows.
    OpenThread {
        room: String,
        beside: bool,
    },
    /// Close a Discord DM; the DM list changes when Discord confirms it.
    CloseDm {
        room: String,
    },
    /// A Discord DM's or server channel's pinned messages; [`Event::Pins`]
    /// follows.
    Pins {
        room: String,
    },
    /// The message `id` in the room `room`, which a message links to, for
    /// its card under it; [`Event::LinkedMessage`] follows.
    LinkedMessage {
        room: String,
        id: String,
    },
    /// A page of a Discord server channel's threads, by its room id, as its
    /// list of threads shows them: the archived ones from the `offset`th,
    /// or with a `query`, those of any kind whose name it finds.
    /// [`Event::Threads`] follows.
    Threads {
        room: String,
        query: Option<String>,
        offset: u32,
    },
    /// The list of threads closed: forget what it found.
    CloseThreads,
    /// A Discord server pointed at, by its id: hear of its calls live.
    PeekServer {
        server: String,
    },
    /// The Discord servers with a chat window open, by their ids: hear of
    /// their messages live until others are given.
    HearServers {
        servers: Vec<String>,
    },
    /// The member list beside a server's channel is scrolled to its row
    /// `first`: hear of the rows about it.
    ScrollMembers {
        room: String,
        first: usize,
    },
    /// A Discord server channel that opens no messages shows, by its room
    /// id: a voice channel's call, or a channel this account may not read.
    /// Its server is on screen all the same, so the voice channels made and
    /// deleted there, who is in them and their statuses come live, as
    /// Discord's client subscribes to the server of each channel selected.
    ViewServer {
        room: String,
    },
    /// A Discord forum, by its room id, shows: hear of its posts as they
    /// come.
    ViewForum {
        room: String,
    },
    /// The first messages of a Discord forum's posts, by room id, as their
    /// cards show them, at most ten; [`Event::Posts`] follows.
    Posts {
        room: String,
        posts: Vec<String>,
    },
    /// Start a thread in a Discord server channel, by its room id: from its
    /// `message`, by item, or from none, a `private` one or not, from
    /// `location` in Discord's client, such as "Message".
    /// [`Event::ThreadStarted`] follows.
    StartThread {
        room: String,
        message: Option<String>,
        name: String,
        private: bool,
        location: &'static str,
    },
    /// Post in a Discord forum, by its room id: a post named `title` with
    /// the forum's tags by id, and a first message of `body` and `files`.
    /// [`Event::ForumPosted`] follows.
    PostInForum {
        room: String,
        title: String,
        tags: Vec<String>,
        body: String,
        files: Vec<OutgoingFile>,
    },
    /// Look for messages a search box's `query`, filters and all, finds: in
    /// a Discord DM, by its room id, or a server, by its server id; a page
    /// in `sort`'s order from the `offset`th found. [`Event::Found`]
    /// follows, more than once while Discord indexes what's searched.
    Search {
        place: String,
        query: String,
        sort: SearchSort,
        offset: u32,
    },
    /// Look for the files of a conversation for its media wall: the same
    /// search, the newest first, whose pictures aren't downloaded.
    /// [`Event::MediaWall`] follows, as [`Event::Found`] does.
    MediaWall {
        place: String,
        query: String,
        offset: u32,
    },
    /// Stops the media wall's search on its way: the wall closed, or shows
    /// another kind or person. No event follows.
    StopMediaWall,
    /// Search on This PC: look for the same among the messages kept on disk
    /// of these `rooms` of the place, the ones that may show. It asks
    /// Discord nothing; [`Event::FoundKept`] follows, unless another such
    /// search started since. `previews`, with Search Inside Files, are the
    /// texts of the files previewed now, each with its message's item and its
    /// place among the attachments.
    SearchKept {
        place: String,
        query: String,
        sort: SearchSort,
        rooms: Vec<String>,
        previews: Vec<(String, usize, Arc<str>)>,
    },
    /// Make a Discord group DM with these users, or with `room`, add them to
    /// that group; [`Event::GroupChanged`] follows.
    AddToGroup {
        room: Option<String>,
        users: Vec<String>,
        /// Ring them once added: the group's call this account is in.
        ring: bool,
    },
    /// Mute a Discord DM or group DM, or unmute it.
    Mute {
        room: String,
        muting: Muting,
    },
    /// Change this account's notification settings for a Discord server,
    /// by its server id, or a channel or category in it, by its room id.
    /// Snapshots show the change once Discord confirms it; a failure comes
    /// back as [`Event::Error`].
    /// Change this account's notifications in a Discord thread it's in, by
    /// its room id: its mute, or a level of its own. Snapshots show the
    /// change once Discord confirms it; a failure comes back as
    /// [`Event::Error`].
    ThreadNotifications {
        room: String,
        change: NotificationChange,
    },
    /// `flags` are the server's or the override's own flags to write
    /// with a level or [`NotificationChange::Clear`], which choose
    /// "@mentions + Unreads".
    Notifications {
        place: String,
        change: NotificationChange,
        flags: Option<u64>,
    },
    /// Mark a Discord channel, by its room id, unread after the message
    /// `last`, a snowflake, with `mentions` of the messages after it calling
    /// on this account, in BACKCORD and with `sync` on Discord, as Mark
    /// Unread in a message's menu does.
    MarkUnread {
        room: String,
        last: u64,
        mentions: u64,
        sync: bool,
    },
    /// Join a Discord thread, by its room id, or leave it with `join`
    /// false, from the menu Discord's client names `location`; snapshots
    /// show it once Discord confirms it, and a failure comes back as
    /// [`Event::Error`]. With `reopen` it's closed, and opens first, as
    /// Discord lets nobody join a closed one.
    JoinThread {
        room: String,
        join: bool,
        reopen: bool,
        location: &'static str,
    },
    /// Close a Discord thread or forum post, by room id, or open it again
    /// (`archived`); lock or unlock it (`locked`); a field left `None`
    /// stays. Snapshots show it once Discord confirms it, and a failure
    /// comes back as [`Event::Error`].
    ThreadState {
        room: String,
        archived: Option<bool>,
        locked: Option<bool>,
    },
    /// Move a Discord server's channels and categories, by the server's id,
    /// as dragging them in its channel list does, locking the permissions
    /// of the channel `lock` names, by room id, to its new category's.
    /// Snapshots show them moved at once, and as they were again if Discord
    /// refuses, which comes back as [`Event::Error`].
    MoveChannels {
        server: String,
        placements: Vec<ChannelPlacement>,
        lock: Option<String>,
    },
    /// Set the flags of this account's override for a Discord server's
    /// channel, by its room id, which pins it to the top of the channel
    /// list or unpins it; snapshots show it once Discord confirms it, and a
    /// failure comes back as [`Event::Error`].
    PinChannel {
        room: String,
        flags: u64,
    },
    /// Set the flags of this account's override for a Discord server's
    /// channel or category, by its room id, which add it to the channel
    /// list or remove it; snapshots show it once Discord confirms it, and a
    /// failure comes back as [`Event::Error`].
    FollowChannel {
        room: String,
        flags: u64,
    },
    /// Set a Discord server's own flags in this account's settings for it,
    /// by its server id, which turn Show All Channels on or off, with the
    /// flags of the channels it `follow`s by id; snapshots show it once
    /// Discord confirms it, and a failure comes back as [`Event::Error`].
    ShowAllChannels {
        server: String,
        flags: u64,
        follow: Vec<(String, u64)>,
    },
    /// Make an invite to a Discord server's channel, by its room id, that
    /// lasts `max_age` seconds, 0 for good, and works `max_uses` times, 0
    /// for any number, `guest` letting whoever takes it only into its
    /// voice channel (Invite a Guest); [`Event::InviteMade`] follows.
    CreateInvite {
        room: String,
        max_age: u32,
        max_uses: u32,
        /// Discord's "Grant temporary membership": those who join with it
        /// are kicked when they disconnect unless given a role.
        temporary: bool,
        guest: bool,
        /// The ask's number, which its answer has.
        ask: u64,
    },
    /// Make an invite to an Activity, by its application id, in a Discord
    /// server's voice channel, by its room id, lasting `max_age` seconds
    /// and working `max_uses` times as [`DiscordCommand::CreateInvite`]'s;
    /// [`Event::InviteMade`] follows.
    CreateActivityInvite {
        room: String,
        application: String,
        max_age: u32,
        max_uses: u32,
        /// As [`DiscordCommand::CreateInvite`]'s.
        ask: u64,
    },
    /// Send a Discord user an invite link already made, such as an
    /// Activity's, by the room id it invites to, in a message to their DM;
    /// [`Event::InviteSent`] follows.
    SendInviteLink {
        user: String,
        room: String,
        link: String,
    },
    /// Invite a Discord user to a server: make an invite to its channel,
    /// by its room id, that works once and lasts a day, and send its link
    /// in a message to their DM, opening the DM if need be;
    /// [`Event::InviteSent`] follows.
    SendInvite {
        user: String,
        room: String,
        /// A scheduled event the link is to, by its id.
        event: Option<String>,
    },
    /// Look up an invite to a Discord server by its code, before joining
    /// by it; `typed` is what someone typed into Join a Server, if they
    /// did. [`Event::InviteResolved`] follows.
    ResolveInvite {
        code: String,
        typed: Option<String>,
    },
    /// Join a Discord server by the invite `preview` shows, from Join a
    /// Server, or from a clicked invite link with `from_link`.
    /// [`Event::JoinCaptcha`] follows for each captcha Discord asks for
    /// first, and then [`Event::ServerJoined`].
    JoinServer {
        // Boxed: it's the largest command by far.
        preview: Box<InvitePreview>,
        from_link: bool,
    },
    /// Look up a Discord server's scheduled event by its server and
    /// event ids, with whether this account is interested in it.
    /// [`Event::EventResolved`] follows.
    ResolveEvent {
        guild: String,
        event: String,
    },
    /// Mark this account interested in the scheduled event `preview`
    /// shows, or no longer interested in it.
    /// [`Event::EventInterestSet`] follows.
    SetEventInterest {
        preview: Box<EventPreview>,
        interested: bool,
    },
    /// What a server's Events dialog asks.
    Events(EventsCommand),
    /// Making a server.
    NewServer(NewServerCommand),
    /// Look up a Discord gift by its code, before offering to redeem
    /// it. [`Event::GiftResolved`] follows.
    ResolveGift {
        code: String,
    },
    /// Redeem the Discord gift with this code for this account, in the
    /// room `room` names when its link was opened in one.
    /// [`Event::GiftRedeemed`] follows.
    RedeemGift {
        code: String,
        room: Option<String>,
    },
    /// Look up what authorizing a Discord application from the link
    /// whose query this is would do. [`Event::OAuthResolved`] follows.
    ResolveOAuth {
        query: String,
    },
    /// Authorize the application the link whose query this is names,
    /// in the server by its Discord id when it installs to one.
    /// [`Event::OAuthAuthorized`] follows.
    AuthorizeOAuth {
        query: String,
        guild: Option<String>,
    },
    /// Answer the RPC program whose authorization [`RpcAsk::Authorize`]
    /// asked with `id`: the code Discord gave, or why there's none; or an
    /// application [`RpcAsk::Invites`] asked about: any answer but an error
    /// lets it.
    RpcAnswer {
        id: u64,
        answer: Result<String, String>,
    },
    /// Make a channel or category in a Discord server, by its server id,
    /// inside the category `parent` names by its room id, or a copy of
    /// `copy_of`'s channel, by its room id, with these settings, and for
    /// a private one the overwrites that make it so;
    /// [`Event::ChannelSaved`] follows with the new one's room id.
    CreateChannel {
        server: String,
        kind: ChannelKind,
        parent: Option<String>,
        copy_of: Option<String>,
        settings: Box<ChannelSettings>,
        overwrites: Vec<ChannelOverwrite>,
    },
    /// A Discord channel's or category's settings, by its room id, for its
    /// dialog; [`Event::ChannelLoaded`] follows.
    ChannelSettings {
        room: String,
    },
    /// Give a Discord forum, by its room id, these tags, in this order:
    /// those left out are deleted. [`Event::ForumTagsSaved`] follows, and
    /// snapshots show them once Discord confirms it.
    ForumTags {
        room: String,
        tags: Vec<ForumTagEdit>,
    },
    /// Change a Discord channel's or category's settings, or delete it;
    /// [`Event::ChannelSaved`] follows.
    EditChannel {
        room: String,
        kind: ChannelKind,
        /// The settings as Discord had them, so only what changed is sent.
        was: Box<ChannelSettings>,
        settings: Box<ChannelSettings>,
    },
    /// The voice regions a Discord server's voice channels may be set to,
    /// by its server id; [`Event::VoiceRegions`] follows.
    VoiceRegions {
        server: String,
    },
    /// Publish a message of a Discord announcement channel, by its room id
    /// and the message's id, to the servers that follow the channel;
    /// [`Event::Published`] follows.
    Publish {
        room: String,
        message: String,
    },
    /// Follow a Discord announcement channel, by its room id, into a text
    /// channel, by its room id; [`Event::FollowedAnnouncements`] follows.
    FollowAnnouncements {
        room: String,
        into: String,
    },
    DeleteChannel {
        room: String,
    },
    /// Set a Discord voice channel's status, or clear it when empty;
    /// [`Event::ChannelSaved`] follows.
    SetVoiceStatus {
        room: String,
        status: String,
    },
    /// Rename a group DM (its members' names with none; `None` leaves its
    /// name as it is) and, with a file, give it that icon, or with an empty
    /// path take its icon away; [`Event::ChannelSaved`] follows.
    EditGroup {
        room: String,
        name: Option<String>,
        icon: Option<String>,
    },
    /// Change a Discord channel's or category's overwrites, by its room id;
    /// [`Event::OverwritesChanged`] follows.
    ChangeOverwrites {
        room: String,
        change: OverwriteChange,
    },
    /// The names of members a channel's overwrites are for, by their user
    /// ids; [`Event::OverwriteNames`] follows.
    OverwriteNames {
        room: String,
        members: Vec<String>,
    },
    /// Leave a Discord server, by its server id; [`Event::Left`] follows.
    LeaveServer {
        server: String,
    },
    /// Leave a Discord group DM, by its room id, telling its other members
    /// or not; [`Event::Left`] follows, and its CHANNEL_DELETE takes it out
    /// of the DM list.
    LeaveGroup {
        room: String,
        silent: bool,
    },
    /// Leave Discord group DMs, by their room ids, telling none of their
    /// members, as Clean Up Inactive Group DMs does; [`Event::GroupsLeft`]
    /// follows, and their CHANNEL_DELETEs take them out of the DM list.
    LeaveGroups {
        rooms: Vec<String>,
    },
    /// Bulk Actions' steps, one at a time; [`Event::MassDone`] follows.
    Mass {
        steps: Vec<crate::application::MassStep>,
    },
    /// Stop Bulk Actions' steps and its search of closed DMs, as the
    /// account goes; no word of them follows.
    StopMass,
    /// Delete all DMs: delete this account's messages in each chat of the
    /// run, many at once, and in the closed DMs it finds;
    /// [`Event::WipedDms`] follows as it goes, and when it ends.
    WipeDms(Box<crate::application::WipeQueue>),
    /// Stop Delete all DMs after the deletions going on, and forget the
    /// chats `user`'s run left, or with `keep` go on when the account
    /// connects again.
    StopWipeDms {
        user: String,
        keep: bool,
    },
    /// Count this account's messages in the plan's servers that its filter
    /// takes, deleting nothing; [`Event::CountedInServers`] follows.
    CountInServers {
        ask: u64,
        plan: Box<crate::application::ServerPlan>,
    },
    /// Stop that count; no word of it follows.
    StopCountInServers,
    /// Delete my messages in servers: delete those the run's filter takes,
    /// a server at a time; [`Event::WipedServers`] follows as it goes, and
    /// when it ends.
    WipeServers(Box<crate::application::ServerQueue>),
    /// Stop it after the deletion going on, and forget the servers `user`'s
    /// run left, or with `keep` go on when the account connects again.
    StopWipeServers {
        user: String,
        keep: bool,
    },
    /// Search these DMs, by channel id, for the words, one DM at a time;
    /// [`Event::ClosedFound`] follows with each one's hits.
    SearchClosed {
        channels: Vec<String>,
        query: String,
    },
    /// Add these emoji and stickers to a server, by its id, one at a time;
    /// [`Event::ExpressionsCopied`] follows.
    CopyExpressions {
        server: String,
        items: Vec<crate::application::Copyable>,
    },
    /// As a group DM's owner, take someone out of it, by its room id and
    /// their user id; [`Event::GroupMemberChanged`] follows, and its
    /// CHANNEL_RECIPIENT_REMOVE takes them off its member list.
    RemoveFromGroup {
        room: String,
        user: String,
    },
    /// As a group DM's owner, give it to another of its people;
    /// [`Event::GroupMemberChanged`] follows, and its CHANNEL_UPDATE crowns
    /// them.
    MakeGroupOwner {
        room: String,
        user: String,
    },
    /// Cancella tutto: delete every message this account sent in a Discord
    /// DM, by its room id, or server, by its server id, one at a time;
    /// [`Event::DeletedAll`] follows with each one, and when it ends.
    DeleteAll {
        place: String,
    },
    /// Stop the Cancella tutto going on in a DM or server, after the
    /// deletion going on.
    StopDeleteAll {
        place: String,
    },
    /// Backy Scanner's selective purge: delete the messages listed, this
    /// account's own, by channel and message id, one at a time as
    /// Cancella tutto deletes them, [`crate::send_trail::PURGE_GAP`]
    /// apart; [`Event::PurgedSent`] follows with each one, and when it
    /// ends. One runs at a time.
    PurgeSent {
        messages: Vec<(String, String)>,
    },
    /// Stop the selective purge going on, after the deletion going on.
    StopPurgeSent,
    /// A bulk action on many picked things, as one job: its steps one at a
    /// time, paced for `kind` and waiting out Discord's limits, none of
    /// them dropped; jobs asked for while one runs wait their turn. Those
    /// that move people have a turn of their own, and join the one going on.
    /// [`Event::PacedProgress`] follows each step, [`Event::PacedDone`]
    /// the end.
    Paced {
        kind: PacedKind,
        steps: Vec<PacedStep>,
    },
    /// Stop the paced jobs that take this kind's turn, the one going on and
    /// those waiting: people's moves, or all the others.
    StopPaced(PacedKind),
    /// Solo media or Solo testo: one run over the chat `room` that
    /// deletes what `mode` doesn't keep, reading only the messages after
    /// `after` when there is one, others' messages too with `others`;
    /// [`Event::AutoPurged`] follows with each one, and when it ends.
    AutoPurge {
        room: String,
        mode: crate::auto_purge::PurgeMode,
        after: Option<String>,
        others: bool,
    },
    /// Stop the run going on in the chat `room`, after the deletion going
    /// on.
    StopAutoPurge {
        room: String,
    },
    /// Export Chat: fetch a channel's, DM's or group's history a page at a
    /// time and write it to a file; [`Event::ChatExported`] follows after
    /// each page, and when it ends. One goes at a time.
    ExportChat(Box<crate::chat_export::ChatExport>),
    /// Stop the export going on in a room, after the page going on; it
    /// writes nothing.
    StopExport {
        room: String,
    },
    /// Delete a Discord server this account owns, confirming with
    /// two-factor authentication if Discord asks; [`Event::ServerDeleted`]
    /// follows.
    DeleteServer {
        server: String,
    },
    /// Give a Discord server this account owns to a member, by user id,
    /// with the code Discord emailed or none, confirming with two-factor
    /// authentication if Discord asks; [`Event::ServerTransferred`]
    /// follows.
    TransferServer {
        server: String,
        user: String,
        code: Option<String>,
    },
    /// Have Discord email the code that gives a server away;
    /// [`Event::ServerPincodeSent`] follows.
    SendServerPincode {
        server: String,
    },
    /// Set the Discord custom status, or clear it with `None`;
    /// [`Event::CustomStatusSet`] follows.
    SetCustomStatus(Option<CustomStatus>, StatusFrom),
    /// Set the Discord status: `online`, `idle`, `dnd` or `invisible`,
    /// until a time in Unix milliseconds, or until changed with `None`;
    /// [`Event::StatusSet`] follows.
    SetStatus(String, Option<u64>),
    /// Change the Discord account's privacy and safety settings;
    /// [`Event::PrivacySet`] follows.
    Privacy(PrivacyChange),
    /// Share the game the Discord account plays, or stop;
    /// [`Event::ShowGameSet`] follows.
    ShowGame(bool),
    /// Ask the linked Spotify's player to play, pause, skip or like.
    Spotify(SpotifyControl),
    /// Move a server or a folder (Discord's ids) before another, or last,
    /// in the account's server list.
    MoveServer {
        moved: String,
        before: Option<String>,
        /// Dropped onto this server or folder instead: into a folder.
        into: Option<String>,
    },
    /// Name and colour a folder (Discord's id) of the account's server
    /// list: no name, or no colour for Discord's default.
    SetFolder {
        folder: String,
        name: Option<String>,
        color: Option<u32>,
    },
    /// Set the account's Favorites, whole, in order.
    SetFavorites(Vec<Favorite>),
    /// Set how loud the soundboard plays, as Discord keeps it, from 0 to
    /// 100; [`Event::SoundboardVolumeSet`] follows.
    SoundboardVolume(f32),
    /// Download the soundboard sound `id` to `path`;
    /// [`Event::SoundSaved`] follows, with `name`.
    SaveSound {
        id: String,
        name: String,
        path: std::path::PathBuf,
    },
    /// Hide this account's stream previews, or show them again, as its
    /// settings keep it; [`Event::StreamPreviewsSet`] follows.
    HideStreamPreviews(bool),
    /// Allow this account's voice in Clips, or not, as its settings keep it
    /// (Allow my voice to be recorded in Clips); [`Event::ClipsVoiceSet`]
    /// follows.
    ClipsVoice(bool),
    /// Set which reactions to this account's messages notify it, as its
    /// settings keep it (`backcord_discord::settings::REACTIONS_ALL` and
    /// the others); the next snapshot follows.
    ReactionNotifications(u8),
    /// Change HypeSquad: join the house (1 Bravery, 2 Brilliance, 3
    /// Balance), or leave HypeSquad for none; [`Event::HypesquadSet`]
    /// follows.
    Hypesquad(Option<u8>),
    /// Game Mentions: search Discord's games, or fetch some by id;
    /// [`Event::Games`] follows.
    Games(GameAsk),
    /// A request of Developer Portal (`developer_tools`): `method` on `path`, which
    /// `backcord_discord::developer_portal_paths` allows, with `body` for a POST or
    /// PATCH; [`Event::DeveloperToolsDev`] brings the answer back under `key`.
    DeveloperToolsDev {
        key: String,
        method: String,
        path: String,
        body: Option<serde_json::Value>,
    },
    /// A read for the "channel_extras" plug-ins (Summaries, Server Hub): `path`'s
    /// JSON, which [`Event::ChannelExtrasRead`] brings back under `key`; or
    /// with a key of [`crate::discord::NEWEST_MESSAGES`], what BACKCORD knows.
    ChannelExtrasRead {
        key: String,
        path: String,
    },
    /// List every sound the account may join calls with;
    /// [`Event::SoundCatalog`] follows.
    SoundCatalog,
    /// Set the sound that plays as the account joins a voice channel of
    /// `server`, or of every server without one of its own, or take it
    /// away; `sound` is its id and its own server's, none for Discord's
    /// own. [`Event::JoinSoundSet`] follows.
    SetJoinSound {
        server: Option<String>,
        sound: Option<(String, Option<String>)>,
    },
    /// Nobody has used BACKCORD since then, in Unix milliseconds, or someone is
    /// using it again; Discord goes AFK, and idle if `show_idle`, as its web
    /// client does.
    Inactive {
        since: Option<u64>,
        show_idle: bool,
    },
    /// Connect the Discord account that was just linked.
    Start,
    /// Forget the linked Discord account on this device, ending its session
    /// on Discord; [`Event::DiscordUnlinked`] follows.
    Unlink,
    /// The accounts kept to switch to; [`Event::SavedAccounts`] answers, and
    /// [`Event::SignedOutAccounts`].
    Accounts,
    /// Keeps the connected account's login to switch back to, its name and
    /// avatar as they are; [`Event::SavedAccounts`] follows.
    Remember(SavedAccount),
    /// Keeps `current`'s login, then links the saved account `to`, or none
    /// for another to sign in, without ending either's session;
    /// [`Event::AccountSwitched`] follows.
    Switch {
        current: Option<SavedAccount>,
        to: Option<String>,
    },
    /// Forgets a saved account's login, by its id.
    ForgetAccount(String),
    /// Discord ended this account's login: it stays, without one, for the
    /// sign-in screen to offer signing in to it again;
    /// [`Event::SignedOutAccounts`] follows.
    SignedOut(SavedAccount),
    /// Change a member of a Discord server, by its server id; a nickname,
    /// a timeout, a kick or a ban answers with [`Event::PersonSaved`], and
    /// a role with [`Event::Error`] when it fails.
    Member {
        server: String,
        user: String,
        change: MemberChange,
    },
    /// Change this account's nickname in a server, by its server id and
    /// this account's user id, as Discord's `/nick` does; empty resets it.
    /// [`Event::Error`] says how it went, in Discord's words.
    OwnNickname {
        server: String,
        user: String,
        nick: String,
    },
    /// Fetch a Discord user's profile, as a member of a room's server or as
    /// the other person in a DM. It comes back as [`Event::Profile`], and
    /// the effect it names as [`Event::ProfileEffect`] when `effect` asks
    /// for it; without, the shop isn't asked what the effect is made of.
    /// Its frame comes with it, or as [`Event::ProfileFrame`] the first time,
    /// when `frame` asks for it.
    Profile {
        room: String,
        user: String,
        effect: bool,
        frame: bool,
    },
    /// Fetch the profiles of these people in a call, one at a time
    /// with a pause between, for the colours of their call tiles; each that
    /// comes back is an [`Event::ProfileColours`]. A 429 waits and tries
    /// again.
    CallProfiles {
        room: String,
        users: Vec<String>,
    },
    /// Download server icons and avatars by address. Each that arrives comes
    /// back as [`Event::Picture`]; one that fails doesn't.
    Pictures(Vec<String>),
    /// Calls off the downloads of these pictures, asked for with
    /// [`DiscordCommand::Pictures`], that haven't come yet: nothing will show
    /// them.
    CancelPictures(Vec<String>),
    /// Adds what the Discord side's memory is taken by to the sheet, each
    /// part when it's worked out; no event follows. See [`crate::held`].
    Weigh(crate::held::Sheet),
    /// Lets go of the messages' previews nothing used for this long, which
    /// come from the disk again; no event follows.
    RestPreviews(std::time::Duration),
    /// A Discord wishlist by its id; [`Event::Wishlist`] follows.
    Wishlist {
        id: String,
    },
    /// The collectibles this account owns and the shop's;
    /// [`Event::WardrobeOwned`] and [`Event::WardrobeShop`] follow, or
    /// [`Event::Wardrobe`] with why not.
    Wardrobe,
    /// This account's badges; [`Event::OwnBadges`] follows.
    OwnBadges,
    /// This account's last avatars; [`Event::RecentAvatars`] follows.
    RecentAvatars,
    /// Take one of the last avatars off the list;
    /// [`Event::RecentAvatarDeleted`] follows.
    DeleteRecentAvatar {
        id: String,
    },
    /// The games to offer for this account's board: those named like
    /// `query`, or Discord's suggestions with none; [`Event::BoardGames`]
    /// follows.
    BoardGames {
        query: String,
    },
    /// The people Discord suggests as friends; [`Event::FriendSuggestions`]
    /// follows.
    FriendSuggestions,
    /// Send someone suggested a friend request, or take them off the
    /// suggestions; [`Event::SuggestionAnswered`] follows.
    AnswerSuggestion {
        user: String,
        add: bool,
    },
    /// The badges the directory shows of someone, by user id, or of this
    /// account with none: [`Event::Badges`] follows.
    Badges {
        user: Option<String>,
    },
    /// Show this account's badges in `order`, with `hidden` hidden;
    /// [`Event::BadgesArranged`] follows.
    ArrangeBadges {
        order: Vec<u32>,
        hidden: Vec<u32>,
    },
    /// What a server asks of this account as a member; `form` says it has
    /// a form to fill in, as joining learned. [`Event::Membership`]
    /// follows.
    Membership {
        server: String,
        form: bool,
    },
    /// One of DISBOARD's pages of Italian servers, by its index;
    /// [`Event::ExplorePage`] follows.
    ExplorePage {
        source: usize,
    },
    /// The public invite of a server Explore servers lists, by its Discord
    /// id; [`Event::ExploreInvite`] follows.
    ExploreInvite {
        guild: String,
    },
    /// Send this account's answers to a server's form;
    /// [`Event::MemberFormSent`] follows.
    SendMemberForm {
        server: String,
        answers: Vec<MemberAnswer>,
    },
    /// Send this account's choices to a server's onboarding questions;
    /// [`Event::OnboardingAnswered`] follows. Once sent, `follow` puts the
    /// channels they give in the channel list: the server's own flags and
    /// each channel's, as [`Self::ShowAllChannels`] takes them.
    AnswerOnboarding {
        server: String,
        chosen: Vec<String>,
        follow: Option<(u64, Vec<(String, u64)>)>,
    },
    /// Take back this account's application to a server;
    /// [`Event::ApplicationWithdrawn`] follows.
    WithdrawApplication {
        server: String,
    },
    /// A server's Server Guide, with this account's progress;
    /// [`Event::ServerGuide`] follows.
    ServerGuide {
        server: String,
    },
    /// A server's boosts, for its Server Boosts page; [`Event::ServerBoosts`]
    /// follows, again once Discord names those who gave them.
    ServerBoosts {
        server: String,
    },
    /// Mark one of a Server Guide's tasks done, by its channel's Discord
    /// id; nothing follows.
    GuideTaskDone {
        server: String,
        channel: String,
    },
    /// A profile effect by its SKU, to preview it; [`Event::ProfileEffect`]
    /// follows.
    ProfileEffect {
        sku: String,
    },
    /// Wear the collectible `sku` of `kind`, or with none take that kind
    /// off; [`Event::Worn`] follows.
    Wear {
        kind: CollectibleKind,
        sku: Option<String>,
    },
    /// The preview of `user`'s live stream in the call `room`, for their
    /// profile's card; [`Event::StreamPreview`] follows.
    StreamPreview {
        room: String,
        user: String,
    },
    /// Name the games and applications on someone's board, read-only;
    /// [`Event::ProfileBoard`] follows.
    ProfileBoard {
        user: String,
        widgets: Vec<ProfileWidget>,
    },
    /// What someone did lately, read-only; [`Event::ProfileRecent`] follows.
    ProfileRecent {
        user: String,
    },
    /// This account's profile for its editor: in a Discord server, by its
    /// server id, or its main profile; [`Event::OwnProfile`] follows.
    OwnProfile {
        server: Option<String>,
    },
    /// Read the picture at `path` for a profile, as Discord takes it, with
    /// a preview; [`Event::ProfilePicture`] follows.
    ProfilePicture {
        kind: ProfilePicture,
        path: PathBuf,
    },
    /// Change this account's profile in a Discord server, by its server
    /// id, or its main profile; [`Event::ProfileSaved`] follows.
    SaveProfile {
        server: Option<String>,
        change: Box<ProfileChange>,
    },
    /// Confirm a request Discord held back for two-factor authentication,
    /// by its prompt's id, with a code, password or backup code;
    /// [`Event::MfaFinished`] follows, and the request goes again.
    FinishMfa {
        id: u64,
        method: MfaMethod,
        code: String,
    },
    /// Have Discord text a code for a prompt; [`Event::MfaTexted`] follows.
    TextMfa(u64),
    /// Give up on a prompt; the request waiting on it fails.
    CancelMfa(u64),
    /// Change the stage of the voice channel `room`: its topic, who
    /// speaks; [`Event::StageChanged`] follows.
    Stage {
        room: String,
        change: StageChange,
    },
    /// List the devices signed in to this account; [`Event::Devices`]
    /// follows.
    Devices,
    /// Sign devices out of this account by their sessions' hashes, which
    /// Discord may confirm with two-factor authentication first;
    /// [`Event::DevicesLoggedOut`] follows.
    LogOutDevices(Vec<String>),
    /// Ask whether another account has this username;
    /// [`Event::UsernameChecked`] follows.
    CheckUsername(String),
    /// Change the account itself, from My Account; [`Event::AccountChanged`]
    /// follows.
    ChangeAccount(AccountChange),
    /// Read the account as its settings show it; [`Event::AccountInfo`]
    /// follows.
    AccountInfo,
    /// Read the account's standing; [`Event::Standing`] follows.
    Standing,
    /// Something on Privacy & Safety's data section or the email
    /// settings; [`Event::Data`] follows.
    Data(DataAsk),
    /// A report to Discord's Trust & Safety; [`Event::Report`] follows.
    Report(ReportAsk),
    /// Something on Connections or Authorized Apps; [`Event::Linked`]
    /// follows.
    Linked(LinkedAsk),
    /// Something on Family Center; [`Event::Family`] follows.
    Family(FamilyAsk),
    /// Something on Server Boost or Gift Inventory; [`Event::Inventory`]
    /// follows.
    Inventory(InventoryAsk),
    /// Something on Nitro, Subscriptions or Billing; [`Event::Billing`]
    /// follows.
    Billing(BillingAsk),
    /// Something of Discord's Shop; [`Event::Shop`] follows.
    Shop(ShopAsk),
    /// Something of the App Directory; [`Event::AppDirectory`] follows.
    AppDirectory(DirectoryAsk),
    /// Buying from an app's store; [`Event::AppPurchase`] follows.
    AppPurchase(AppPurchaseAsk),
    /// Something on the Quests page; [`Event::Quests`] follows.
    Quests(crate::quests::QuestAsk),
    /// Something BadgeFarmer asks; [`Event::BadgeFarm`] follows.
    BadgeFarm(crate::badge_farm::FarmAsk),
    /// Summon Henchmen; [`Event::Henchmen`] follows.
    Henchmen(crate::henchmen::HenchAsk),
    /// Identity; [`Event::Identity`] follows.
    Identity(crate::identity::IdentityAsk),
    /// A page of a Discord server's settings, by its server id, as it
    /// opens; [`Event::ServerSettingsLoaded`] follows.
    ServerSettings {
        server: String,
        section: SettingsSection,
    },
    /// The same page again a few seconds on, as what it lists changed
    /// elsewhere, so many changes in a row are asked for once;
    /// [`Event::ServerSettingsLoaded`] follows.
    FollowServerSettings {
        server: String,
        section: SettingsSection,
    },
    /// Read the picture at `path` for a server, as Discord takes it, with a
    /// preview; [`Event::ServerPicture`] follows.
    ServerPicture {
        kind: ServerPicture,
        path: PathBuf,
    },
    /// Save what changed on a page of a Discord server's settings;
    /// [`Event::ServerSettingsSaved`] follows.
    SaveServerSettings {
        server: String,
        change: Box<ServerSettingsChange>,
    },
    /// Do something on Roles in a Discord server's settings that Discord's
    /// client does at once, without the bar.
    RoleAction {
        server: String,
        action: RoleAction,
    },
    /// Do something on Bans in a Discord server's settings.
    Bans {
        server: String,
        action: BansAction,
    },
    /// Make, change or delete one of a Discord server's AutoMod rules;
    /// [`Event::AutomodDone`] follows.
    Automod {
        server: String,
        ask: AutomodAsk,
    },
    /// A page of a Discord server's audit log; [`Event::AuditLogLoaded`]
    /// follows.
    AuditLog {
        server: String,
        query: AuditQuery,
    },
    /// Makes a template's channels in a Discord server, one at a time, each
    /// category before its own; [`Event::RoomsMade`] follows after each.
    MakeRooms {
        server: String,
        rooms: Vec<PlannedRoom>,
    },
    /// Makes no more of them; those made stay.
    StopMakingRooms,
    /// Reads a Discord server and saves it to a file, or holds a file
    /// against it; [`Event::ServerBackupDone`] follows. Nothing of the
    /// server's changes.
    ServerBackup {
        server: String,
        work: BackupWork,
    },
    /// A chunk of a Discord server's members, as Members searches them;
    /// [`Event::MembersFound`] follows, after [`Event::MembersIndexing`]
    /// while Discord indexes the server.
    Members {
        server: String,
        query: MembersQuery,
    },
    /// What Mod View shows of a member of a Discord server, by its server
    /// id: how Discord's member search finds them, and their newest
    /// messages there; [`Event::ModViewLoaded`] follows.
    ModView {
        server: String,
        user: String,
    },
    /// Do something to several members at once, as Members' selection
    /// does; [`Event::MembersBulkDone`] follows.
    MembersBulk {
        server: String,
        users: Vec<String>,
        action: BulkAction,
    },
    /// How many members a prune of those not seen for `days` would kick,
    /// counting those holding only `roles` too, or with `prune` kick
    /// them; [`Event::Pruned`] follows.
    Prune {
        server: String,
        days: u8,
        roles: Vec<String>,
        prune: bool,
    },
    /// Find the members a list names, by id or username, as Select by
    /// List does; [`Event::MembersListed`] follows.
    MembersByList {
        server: String,
        entries: Vec<String>,
    },
    /// What Webhooks asks of Discord; [`Event::WebhooksLoaded`] follows,
    /// with the list again.
    Webhooks {
        server: String,
        action: WebhooksAction,
    },
    /// A channel's invites, by its room id, as its settings' Invites lists
    /// them, after revoking the one `revoke` names;
    /// [`Event::ChannelInvitesLoaded`] follows.
    ChannelInvites {
        room: String,
        revoke: Option<String>,
    },
    /// A channel's webhooks, by its room id, as its settings' Integrations
    /// lists them, after what `action` asks;
    /// [`Event::ChannelWebhooksLoaded`] follows.
    ChannelWebhooks {
        room: String,
        action: Option<WebhooksAction>,
    },
    /// A tab of Server Insights; [`Event::InsightsLoaded`] follows.
    Insights {
        server: String,
        tab: InsightsTab,
    },
    /// What Review Applications asks of Discord;
    /// [`Event::ApplicationsLoaded`] follows with the tab's list.
    Applications {
        server: String,
        action: ApplicationsAction,
    },
    /// What Soundboard asks of Discord; [`Event::SoundsLoaded`] follows,
    /// with the list again.
    Sounds {
        server: String,
        action: Box<SoundsAction>,
    },
    /// What Invites asks of Discord; [`Event::InvitesLoaded`],
    /// [`Event::InviteRevoked`] or [`Event::ServerPaused`] follows.
    Invites {
        server: String,
        action: InvitesAction,
    },
    /// What Emoji asks of Discord; [`Event::EmojisChanged`] follows.
    Emoji {
        server: String,
        action: EmojiAction,
    },
    /// A server's preview, for the card that an emoji of it opens: how many of
    /// its members are online, and whether Discover lists it.
    /// [`Event::ServerPreview`] follows.
    ServerPreview {
        server: String,
    },
    /// The profile of the server a server tag is from, for the tag's card.
    /// [`Event::TagServer`] follows.
    TagServer {
        server: String,
    },
    /// What Stickers asks of Discord; [`Event::StickersChanged`] follows.
    Stickers {
        server: String,
        /// Boxed: a new sticker's form and file would make every command
        /// bigger.
        action: Box<StickerAction>,
    },
}

/// A page of a Discord server's settings, as its sidebar lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsSection {
    Profile,
    /// Server Tag, on a server whose boosts unlock one.
    ServerTag,
    Engagement,
    BoostPerks,
    Emoji,
    Stickers,
    Members,
    Roles,
    Invites,
    /// Access: how people join, the rules they agree to first, and whether
    /// the server is age-restricted.
    Access,
    Safety,
    AutoMod,
    AuditLog,
    Bans,
    /// Discord's Integrations, its Webhooks.
    Webhooks,
    Soundboard,
    /// Discord's Member Applications, where those with Kick Members review
    /// applications to join.
    Applications,
    /// Enable Community, or Community Overview once it's on.
    Community,
    /// A Community server's Onboarding: its default channels and questions.
    Onboarding,
    /// A Community server's Welcome Screen.
    WelcomeScreen,
    /// Server Template.
    Template,
    /// Official Messages, on a verified server: the colour its official
    /// messages show in.
    Official,
    /// Server Insights, read-only, for those with View Server Insights.
    Insights,
    /// BACKCORD's Moderator Board: who joined and left, and what moderators
    /// and AutoMod did.
    ModBoard,
    /// BACKCORD's Server Backup: the server saved to a file, and what
    /// changed since.
    Backup,
}

/// Who carries out a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Route {
    Voice,
    Matrix,
    Discord,
    /// Every network, each for its own rooms.
    Every,
}

impl Command {
    /// Which network a command is for: the one whose room or account it
    /// names, or every network when it changes which room is open.
    pub(crate) fn route(&self) -> Route {
        let network = |room: &str| match Network::of(room) {
            Network::Discord => Route::Discord,
            Network::Matrix => Route::Matrix,
        };
        match self {
            Command::Voice(_) => Route::Voice,
            // Only Discord's videos and voice messages play for now.
            Command::Discord(_)
            | Command::Video(_)
            | Command::PauseVoiceMessage
            | Command::StopVoiceMessage
            | Command::TuneVoiceMessage(_)
            | Command::PlayOn(_)
            | Command::Aside(_) => Route::Discord,
            Command::Open(_) | Command::CloseRoom | Command::FindPeople { .. } => Route::Every,
            Command::Send { room, .. }
            | Command::Edit { room, .. }
            | Command::React { room, .. }
            | Command::SuperReact { room, .. }
            | Command::Reactors { room, .. }
            | Command::Vote { room, .. }
            | Command::SendPoll { room, .. }
            | Command::EndPoll { room, .. }
            | Command::UsedOptions { room, .. }
            | Command::Voters { room, .. }
            | Command::RemoveReactor { room, .. }
            | Command::RemoveReactions { room, .. }
            | Command::SuppressEmbeds { room, .. }
            | Command::Delete { room, .. }
            | Command::Pin { room, .. }
            | Command::Retry { room, .. }
            | Command::Cancel { room, .. }
            | Command::SaveAttachment { room, .. }
            | Command::CopyAttachment { room, .. }
            | Command::PreviewFile { room, .. }
            | Command::ViewImage { room, .. }
            | Command::PlayVideo { room, .. }
            | Command::WarmVideo { room, .. }
            | Command::PlayVoiceMessage { room, .. }
            | Command::MoveVoiceMessage { room, .. }
            | Command::Typing { room, .. }
            | Command::MarkRead { room, .. }
            | Command::SaveDraft { room, .. }
            | Command::VisibleMessages { room, .. }
            | Command::Earlier(room)
            | Command::Later(room)
            | Command::Around { room, .. }
            | Command::Present(room) => network(room),
            // Forwarding doesn't cross networks; Discord says so.
            Command::Forward { room, target, .. } => match network(room) {
                Route::Matrix => network(target),
                route => route,
            },
            Command::StartDm { discord: true, .. } => Route::Discord,
            Command::StartDm { discord: false, .. } => Route::Matrix,
            // Signing out of a build without Matrix unlinks Discord instead.
            Command::AnswerInvitation { .. }
            | Command::Recover(_)
            | Command::RefreshTrust
            | Command::RetrySync
            | Command::Logout => Route::Matrix,
        }
    }
}

/// What fell short of a forward to one conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForwardFailure {
    /// The message wasn't forwarded there, and why.
    Forward(String),
    /// Of several messages, only those that aren't `left` were, and why.
    Partly { left: Vec<String>, why: String },
    /// It was, but the message added to it wasn't sent, and why.
    Note(String),
}

/// Auto-bump as it stands, for Settings to show: off, or when it last
/// bumped and next will, in Unix milliseconds, and why it can't or what
/// DISBOARD said instead.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AutoBumpStatus {
    pub last_ms: Option<u64>,
    /// None while it's off or stopped.
    pub next_ms: Option<u64>,
    /// Why the last bump failed, or why it can't go to the channel.
    pub error: Option<String>,
    /// DISBOARD's answer, as it wrote it, when it was neither done nor too
    /// early.
    pub answer: Option<String>,
}

/// What a program on this computer asks through Discord's local RPC server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RpcAsk {
    /// discord.com's "Open in app": open this Discord link, the window
    /// coming forward.
    OpenLink(String),
    /// Authorize an application, as its authorization link with this query
    /// would; [`DiscordCommand::RpcAnswer`] answers with `id`.
    Authorize {
        id: u64,
        query: String,
    },
    /// Whether an application, by its id and name, may send game invites
    /// from the account; [`DiscordCommand::RpcAnswer`] answers with `id`.
    Invites {
        id: u64,
        application: String,
        name: String,
    },
    /// Join the voice channel of this room, or leave the call.
    JoinVoice(String),
    LeaveVoice,
    Mute(bool),
    Deafen(bool),
}

/// Whether BACKCORD can start without the sign-in screen: with a saved Matrix
/// session, or always in a build without Matrix, where Discord uses the
/// account linked on this device.
pub fn can_restore(root: &std::path::Path) -> bool {
    #[cfg(feature = "matrix")]
    return root.join("active.json").exists();
    #[cfg(all(not(feature = "matrix"), feature = "discord"))]
    return {
        let _ = root;
        // Only a device with no login linked opens on the sign-in: a
        // credential store that can't be read right now keeps the account,
        // and the start says why it can't connect, rather than looking
        // signed out.
        match backcord_discord::token::check() {
            Ok(()) => true,
            Err(error) => {
                let linked = !error.is::<backcord_discord::token::NotLinked>();
                if linked {
                    tracing::warn!(%error, "the saved login couldn't be read; starting with it anyway");
                }
                linked
            }
        }
    };
    #[cfg(not(any(feature = "matrix", feature = "discord")))]
    {
        let _ = root;
        true
    }
}

/// What woke the actor. Each network's own events are handled by its module.
#[allow(
    clippy::large_enum_variant,
    reason = "one lives at a time, on the actor's stack, so boxing would only add allocations"
)]
enum Wake {
    Command(Option<Command>),
    Voice(bool),
    /// Who speaks in the call changed.
    #[cfg(feature = "discord")]
    Speakers,
    #[cfg(feature = "matrix")]
    Matrix(crate::matrix_chat::Wake),
    #[cfg(feature = "discord")]
    Discord(crate::discord_text::Wake),
}

/// The call as RPC programs, such as Streamkit, show it: who speaks too.
#[cfg(feature = "discord")]
fn rpc_voice(state: &voice::State) -> backcord_discord::service::RpcVoice {
    backcord_discord::service::RpcVoice {
        mute: state.muted,
        deaf: state.deafened,
        speaking: state
            .participants
            .iter()
            .filter(|participant| participant.speaking.now())
            .map(|participant| participant.person.clone())
            .collect(),
    }
}

/// Runs the chat actor once, without starting it again when it stops:
/// [`crate::backend::Backend`] supervises it (see `run_once`). A start
/// that failed says why as [`Event::Error`].
pub async fn run(
    root: PathBuf,
    start: Start,
    commands: UnboundedReceiver<Command>,
    events: UnboundedSender<Event>,
) {
    let commands = Arc::new(tokio::sync::Mutex::new(commands));
    if let Ended::Failed(why) = run_once(root, start, commands, events.clone()).await {
        let _ = events.send(Event::Error(why));
    }
}

/// Why one run of the chat actor ended, which decides whether
/// [`crate::backend::Backend`] starts it again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ended {
    /// It was meant to: the window let go of it, the person signed out, or
    /// an account switch starts another backend.
    Done,
    /// There's no login to start with, or the one given was refused: the
    /// sign-in shows, and [`Event::Error`] already said why.
    SignedOut,
    /// It couldn't start, or stopped, while a login is kept (the
    /// credential store busy as Windows starts, Discord's client failing
    /// to start): it starts again shortly, rather than leaving the person
    /// on the sign-in. Why, in words to show.
    Failed(String),
}

/// Said when the voice worker couldn't start: chat goes on without calls,
/// and the next call asked for tries to start it again.
pub const VOICE_DOWN: &str =
    "Voice couldn't start on this device. Try again in a moment, or restart BACKCORD.";

/// How a run ends whose Matrix session didn't open. A saved one whose
/// credential store is locked, as while the system starts, is kept and
/// tried again, as Discord's login is; any other goes to the sign-in.
#[cfg(feature = "matrix")]
fn matrix_ended(restoring: bool, error: &anyhow::Error) -> Ended {
    if restoring && error.is::<crate::session::StoreLocked>() {
        Ended::Failed(error.to_string())
    } else {
        Ended::SignedOut
    }
}

/// One run of the chat actor: it starts the networks from `start`, then
/// carries out `commands` and sends what happens as `events` until it
/// ends, saying why. The commands are shared with the runs after it, so
/// none is lost when it stops; one run at a time reads them.
pub(crate) async fn run_once(
    root: PathBuf,
    start: Start,
    commands: Arc<tokio::sync::Mutex<UnboundedReceiver<Command>>>,
    events: UnboundedSender<Event>,
) -> Ended {
    // Held until this run ends; one that panicked lets go as it unwinds.
    let mut commands = commands.lock_owned().await;
    let remembered = root.join(voice::DEVICES);
    #[cfg(feature = "matrix")]
    let restoring = matches!(start, Start::Restore);
    #[cfg(feature = "matrix")]
    let session = match crate::matrix_chat::open(root, start).await {
        Ok(session) => session,
        Err(error) => {
            let ended = matrix_ended(restoring, &error);
            if ended == Ended::SignedOut {
                let _ = events.send(Event::Error(error.to_string()));
            }
            return ended;
        }
    };
    // Discord connects when this device has a linked account; see docs/discord/README.md.
    // Why a linked account isn't running answers the commands that need it.
    #[cfg(feature = "discord")]
    let (mut discord, mut discord_error) = {
        // A login that couldn't be read (the credential store failing as
        // the system starts) is asked for again a few times, seconds
        // apart, before the start gives up: never read as no login.
        // Only a credential store that failed is asked again: another error
        // (Discord's start itself) stays the same, and waiting for it held
        // every command up some twenty seconds before saying so. Either
        // way the backend starts the actor again later (`Ended::Failed`).
        let mut tries = 0;
        loop {
            match crate::discord_text::Chat::start() {
                Ok(discord) => break (discord, None),
                Err(error) if tries < 3 && format!("{error:#}").contains("OS credential store") => {
                    tries += 1;
                    tracing::warn!(
                        error = format!("{error:#}"),
                        tries,
                        "Discord couldn't start yet; trying again"
                    );
                    tokio::time::sleep(std::time::Duration::from_secs(2 * tries)).await;
                }
                Err(error) => break (None, Some(discord_failed(&error))),
            }
        }
    };
    #[cfg(feature = "discord")]
    if let Some(discord) = &discord {
        discord.tell_of_key(&events);
    }
    #[cfg(feature = "discord")]
    tracing::info!(
        linked = discord.is_some(),
        "BACKCORD's chat starts, Discord with it when linked"
    );
    // Voice reaches Discord through this, so linking and unlinking reach it too.
    #[cfg(feature = "discord")]
    let linked =
        tokio::sync::watch::Sender::new(discord.as_ref().map(crate::discord_text::Chat::service));
    #[cfg(not(feature = "matrix"))]
    {
        // Only a device without a login goes to the sign-in. One whose
        // login is kept but Discord couldn't start with it yet starts
        // again shortly: it used to end here, and the sign-in showed as if
        // the login were gone.
        #[cfg(feature = "discord")]
        if matches!(start, Start::Restore) && discord.is_none() {
            return match discord_error.take() {
                Some(error) => Ended::Failed(error),
                None => {
                    let _ =
                        events.send(Event::Error("Link your Discord account to sign in.".into()));
                    Ended::SignedOut
                }
            };
        }
        let refused = match start {
            Start::Login { .. } => Some("This build of BACKCORD has no Matrix sign-in."),
            #[cfg(not(feature = "discord"))]
            Start::Restore => Some("This build of BACKCORD has no networks."),
            #[allow(
                unreachable_patterns,
                reason = "reached in builds without one of the networks"
            )]
            _ => None,
        };
        if let Some(refused) = refused {
            let _ = events.send(Event::Error(refused.into()));
            return Ended::SignedOut;
        }
    }
    let calls = voice::Calls {
        #[cfg(feature = "matrix")]
        session: session.lease(),
        #[cfg(feature = "discord")]
        discord: linked.subscribe(),
    };
    // Without voice, text chat goes on: the worker failing to start used
    // to end the whole backend, and the person landed on the sign-in.
    let mut voice = start_voice(calls, &remembered);
    // Matrix's calls lease its session, which the worker can't get back
    // later: it starts again whole.
    #[cfg(feature = "matrix")]
    if voice.is_none() {
        return Ended::Failed(VOICE_DOWN.into());
    }
    #[cfg(feature = "matrix")]
    let mut matrix = crate::matrix_chat::Matrix::connect(session, &events).await;
    #[cfg(feature = "discord")]
    if let Some(error) = &discord_error {
        let _ = events.send(Event::Error(error.clone()));
    }
    #[cfg(not(feature = "matrix"))]
    let _ = events.send(Event::Connected {
        user: "Discord".into(),
        trusted: true,
        storage: "The Discord token is stored in the OS credential store.",
    });

    // Why the loop below ended, when it wasn't meant to.
    #[cfg_attr(
        any(feature = "matrix", not(feature = "discord")),
        allow(unused_mut, reason = "only a Discord start that failed sets it")
    )]
    let mut ended = Ended::Done;
    #[cfg(feature = "discord")]
    let mut speakers = voice::turns();
    // The actor waits on network events rather than polling the account or the UI.
    loop {
        #[cfg(feature = "matrix")]
        matrix.restart_sync(&events).await;
        let wake = {
            // Each network's wait is cancel safe, and handling happens outside it.
            #[cfg(feature = "matrix")]
            let matrix_wake = async { Wake::Matrix(matrix.wait().await) };
            #[cfg(not(feature = "matrix"))]
            let matrix_wake = std::future::pending::<Wake>();
            #[cfg(feature = "discord")]
            let discord_wake = async {
                match discord.as_mut() {
                    Some(discord) => Wake::Discord(discord.wait().await),
                    None => std::future::pending().await,
                }
            };
            #[cfg(not(feature = "discord"))]
            let discord_wake = std::future::pending::<Wake>();
            #[cfg(feature = "discord")]
            let speakers_wake = async {
                match speakers.changed().await {
                    Ok(()) => Wake::Speakers,
                    Err(_) => std::future::pending().await,
                }
            };
            #[cfg(not(feature = "discord"))]
            let speakers_wake = std::future::pending::<Wake>();
            // Without a voice worker, or once its states end, voice never wakes it.
            let voice_wake = async {
                match voice.as_mut() {
                    Some(voice) if voice.states.has_changed().is_ok() => {
                        Wake::Voice(voice.states.changed().await.is_ok())
                    }
                    _ => std::future::pending::<Wake>().await,
                }
            };
            tokio::select! {
                command = commands.recv() => Wake::Command(command),
                wake = voice_wake => wake,
                wake = speakers_wake => wake,
                wake = matrix_wake => wake,
                wake = discord_wake => wake,
            }
        };
        match wake {
            Wake::Command(None) => break,
            Wake::Command(Some(command)) => match command.route() {
                Route::Voice => {
                    if let Command::Voice(command) = command {
                        // A worker that couldn't start is tried again when
                        // a call is asked for.
                        #[cfg(not(feature = "matrix"))]
                        if voice.is_none() {
                            voice = start_voice(
                                voice::Calls {
                                    #[cfg(feature = "discord")]
                                    discord: linked.subscribe(),
                                },
                                &remembered,
                            );
                        }
                        match &voice {
                            Some(voice) => {
                                voice.command(command);
                            }
                            None => {
                                let _ = events.send(Event::Voice(voice::State {
                                    error: Some(VOICE_DOWN.into()),
                                    ..Default::default()
                                }));
                            }
                        }
                    }
                }
                Route::Every => {
                    #[cfg(feature = "discord")]
                    if let Some(discord) = discord.as_mut() {
                        discord.command(command.clone(), &events);
                    }
                    #[cfg(feature = "matrix")]
                    if let Some(voice) = voice.as_mut()
                        && !matrix.command(command, voice, &events).await
                    {
                        break;
                    }
                }
                #[cfg(feature = "discord")]
                Route::Discord => match command {
                    Command::Discord(DiscordCommand::Start) => {
                        tracing::info!(
                            running = discord.is_some(),
                            "asked to start Discord after linking"
                        );
                        if discord.is_none() {
                            // Linking saved the login just before.
                            let started = crate::discord_text::Chat::start();
                            // Without Matrix, Discord is all there is: one
                            // that failed to start with the login just
                            // saved (the credential store busy, say) is
                            // started again shortly by the backend, rather
                            // than staying up with nothing to show.
                            #[cfg(not(feature = "matrix"))]
                            if let Err(error) = &started {
                                ended = Ended::Failed(discord_failed(error));
                                break;
                            }
                            let started = started.and_then(|started| {
                                started.ok_or_else(|| anyhow::anyhow!("its login wasn't saved"))
                            });
                            match started {
                                Ok(started) => {
                                    started.tell_of_key(&events);
                                    discord = Some(started);
                                    discord_error = None;
                                }
                                Err(error) => {
                                    let error = discord_failed(&error);
                                    let _ = events.send(Event::Error(error.clone()));
                                    discord_error = Some(error);
                                }
                            }
                            linked.send_replace(
                                discord.as_ref().map(crate::discord_text::Chat::service),
                            );
                        }
                    }
                    Command::Discord(DiscordCommand::Unlink) => {
                        tracing::info!("asked to unlink Discord");
                        unlink_discord(&mut discord, &linked, voice.as_ref());
                        discord_error = None;
                        let _ = events.send(Event::DiscordUnlinked);
                    }
                    Command::Discord(DiscordCommand::Accounts) => {
                        let _ = events.send(Event::SavedAccounts(saved_accounts()));
                        let _ = events.send(Event::SignedOutAccounts(
                            crate::discord_link::signed_out_accounts(),
                        ));
                    }
                    Command::Discord(DiscordCommand::Remember(account)) => {
                        let saved = backcord_discord::token::Saved::from(account);
                        if let Err(error) = backcord_discord::token::remember(&saved, None) {
                            tracing::warn!(%error, "could not keep the Discord account's login");
                        }
                        let _ = events.send(Event::SavedAccounts(saved_accounts()));
                    }
                    Command::Discord(DiscordCommand::ForgetAccount(id)) => {
                        if let Err(error) = backcord_discord::token::forget_saved(&id) {
                            tracing::warn!(%error, "could not forget a saved Discord account");
                        }
                        let _ = events.send(Event::SavedAccounts(saved_accounts()));
                        let _ = events.send(Event::SignedOutAccounts(
                            crate::discord_link::signed_out_accounts(),
                        ));
                    }
                    Command::Discord(DiscordCommand::SignedOut(account)) => {
                        let saved = backcord_discord::token::Saved::from(account);
                        if let Err(error) = backcord_discord::token::ended(&saved) {
                            tracing::warn!(%error, "could not keep the signed-out account");
                        }
                        let _ = events.send(Event::SavedAccounts(saved_accounts()));
                        let _ = events.send(Event::SignedOutAccounts(
                            crate::discord_link::signed_out_accounts(),
                        ));
                    }
                    Command::Discord(DiscordCommand::Switch { current, to }) => {
                        tracing::info!(to = ?to, "asked to switch Discord accounts");
                        let (restart, failed) =
                            switch_account(&mut discord, &linked, voice.as_ref(), current, to);
                        let _ = events.send(Event::AccountSwitched { restart, failed });
                        break;
                    }
                    // Nothing is held for an account that isn't linked.
                    Command::Discord(
                        DiscordCommand::Weigh(_) | DiscordCommand::RestPreviews(_),
                    ) if discord.is_none() => {}
                    command => match discord.as_mut() {
                        Some(discord) => discord.command(command, &events),
                        None => crate::discord_text::without(
                            command,
                            discord_error
                                .as_deref()
                                .unwrap_or(crate::discord_text::NOT_LINKED),
                            &events,
                        ),
                    },
                },
                #[cfg(feature = "matrix")]
                Route::Matrix => {
                    if let Some(voice) = voice.as_mut()
                        && !matrix.command(command, voice, &events).await
                    {
                        break;
                    }
                }
                #[cfg(not(feature = "matrix"))]
                Route::Matrix => {
                    if let Command::Logout = command {
                        #[cfg(feature = "discord")]
                        unlink_discord(&mut discord, &linked, voice.as_ref());
                        let _ = events.send(Event::LoggedOut);
                        break;
                    }
                }
                // This build has no Discord to carry it out.
                #[cfg(not(feature = "discord"))]
                Route::Discord => {}
            },
            Wake::Voice(changed) => {
                if changed && let Some(voice) = voice.as_mut() {
                    let state = voice.states.borrow_and_update().clone();
                    #[cfg(feature = "discord")]
                    if let Some(discord) = discord.as_ref() {
                        discord.service().rpc_voice(rpc_voice(&state));
                    }
                    let _ = events.send(Event::Voice(state));
                }
            }
            // The window reads the lights themselves.
            #[cfg(feature = "discord")]
            Wake::Speakers => {
                if let (Some(discord), Some(voice)) = (discord.as_ref(), voice.as_ref()) {
                    let call = rpc_voice(&voice.states.borrow());
                    discord.service().rpc_voice(call);
                }
            }
            #[cfg(feature = "matrix")]
            Wake::Matrix(wake) => {
                if let Some(voice) = voice.as_ref() {
                    matrix.handle(wake, voice, &events).await;
                }
            }
            #[cfg(feature = "discord")]
            Wake::Discord(wake) => {
                if let Some(discord) = discord.as_mut() {
                    discord.handle(wake, &events);
                }
            }
        }
    }
    if let Some(voice) = voice.as_mut() {
        voice.stop().await;
    }
    #[cfg(feature = "matrix")]
    matrix.stop().await;
    ended
}

/// Starts the voice worker, or logs why it couldn't: chat goes on without
/// calls ([`VOICE_DOWN`]).
fn start_voice(calls: voice::Calls, remembered: &std::path::Path) -> Option<voice::Controller> {
    voice::Controller::start_remembering(calls, Some(remembered.to_owned()))
        .inspect_err(|error| {
            tracing::error!(
                error = format!("{error:#}"),
                "the voice worker couldn't start; chat goes on without calls"
            );
        })
        .ok()
}

/// Logs why Discord couldn't start, and says so as the person sees it.
#[cfg(feature = "discord")]
fn discord_failed(error: &anyhow::Error) -> String {
    tracing::warn!(error = format!("{error:#}"), "could not start Discord");
    format!("Discord couldn't start: {error}")
}

/// The accounts kept to switch to, as the token module keeps them.
#[cfg(feature = "discord")]
fn saved_accounts() -> Vec<SavedAccount> {
    crate::discord_link::saved_accounts()
}

#[cfg(feature = "discord")]
impl From<backcord_discord::token::Saved> for SavedAccount {
    fn from(saved: backcord_discord::token::Saved) -> Self {
        Self {
            id: saved.id,
            name: saved.name,
            avatar: saved.avatar,
        }
    }
}

#[cfg(feature = "discord")]
impl From<SavedAccount> for backcord_discord::token::Saved {
    fn from(account: SavedAccount) -> Self {
        Self {
            id: account.id,
            name: account.name,
            avatar: account.avatar,
        }
    }
}

/// Keeps `current`'s login and puts the saved account `to` in its place,
/// or none; neither session ends on Discord. Whether BACKCORD connects
/// again: with `to`, or with the account it had when `to` can't be used.
#[cfg(feature = "discord")]
fn switch_account(
    discord: &mut Option<crate::discord_text::Chat>,
    linked: &tokio::sync::watch::Sender<Option<backcord_discord::service::Discord>>,
    voice: Option<&voice::Controller>,
    current: Option<SavedAccount>,
    to: Option<String>,
) -> (bool, Option<String>) {
    use backcord_discord::token;
    // Before Discord said whose the login is, the login itself does.
    let current = match current {
        Some(account) => Some(token::Saved::from(account)),
        // Not told for sure, it isn't written over: it may be the only copy.
        None => match token::linked_account() {
            Ok(linked) => linked,
            Err(error) => {
                tracing::warn!(%error, "could not tell whose the linked Discord login is");
                return (true, Some(SWITCH_UNKEPT.into()));
            }
        },
    };
    if let Some(saved) = current {
        let kept = token::remember(&saved, to.as_deref());
        // Without its login kept, it isn't left behind.
        if let Err(error) = kept {
            tracing::warn!(%error, "could not keep the Discord account's login");
            return (true, Some(SWITCH_UNKEPT.into()));
        }
    }
    leave_discord(voice, linked);
    // Saves what changed to the cache, as this login's, before the next
    // takes its place.
    drop(discord.take());
    let switched = match &to {
        Some(id) => token::use_saved(id),
        None => token::park(),
    };
    match switched {
        // The actor ends to switch, Matrix with it: with Matrix, it starts
        // again however Discord was left, so Matrix's session comes back.
        Ok(()) => (to.is_some() || cfg!(feature = "matrix"), None),
        Err(error) => {
            tracing::warn!(%error, "could not switch Discord accounts");
            (true, Some(SWITCH_FAILED.into()))
        }
    }
}

/// A switch that left the account linked: its login couldn't be kept to
/// come back to.
pub const SWITCH_UNKEPT: &str =
    "Couldn't switch accounts: BACKCORD couldn't keep this account's login to come back to.";
/// A switch whose saved account couldn't be linked.
pub const SWITCH_FAILED: &str = "Couldn't switch to that account. Log in to it again.";

/// Leaves the call on Discord, if one goes on, and stops sharing the
/// Discord account's service, before it's switched or unlinked.
#[cfg(feature = "discord")]
fn leave_discord(
    voice: Option<&voice::Controller>,
    linked: &tokio::sync::watch::Sender<Option<backcord_discord::service::Discord>>,
) {
    if let Some(voice) = voice
        && voice
            .states
            .borrow()
            .room
            .as_deref()
            .is_some_and(|room| Network::of(room) == Network::Discord)
    {
        voice.command(voice::Command::Leave);
    }
    linked.send_replace(None);
}

/// Forgets the linked Discord account on this device: leaves its call, ends
/// its session on Discord, and stops it.
#[cfg(feature = "discord")]
fn unlink_discord(
    discord: &mut Option<crate::discord_text::Chat>,
    linked: &tokio::sync::watch::Sender<Option<backcord_discord::service::Discord>>,
    voice: Option<&voice::Controller>,
) {
    leave_discord(voice, linked);
    if let Some(chat) = discord.take() {
        let service = chat.service();
        tokio::spawn(async move {
            if let Err(error) = service.logout().await {
                tracing::warn!(
                    error = format!("{error:#}"),
                    "could not end the Discord session"
                );
            }
        });
    }
    if let Err(error) = backcord_discord::token::forget() {
        tracing::warn!(%error, "could not forget the Discord login");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "matrix")]
    #[test]
    fn a_saved_matrix_session_behind_a_locked_store_is_tried_again() {
        let locked = || anyhow::Error::from(crate::session::StoreLocked);
        assert!(matches!(
            matrix_ended(true, &locked()),
            Ended::Failed(why) if why.contains("unlock it")
        ));
        assert_eq!(matrix_ended(false, &locked()), Ended::SignedOut);
        let missing = anyhow::anyhow!("no saved session in this directory; sign in first");
        assert_eq!(matrix_ended(true, &missing), Ended::SignedOut);
    }

    /// A server in Discovery that asks for applications too is the former.
    #[test]
    fn a_servers_features_say_how_people_join_it() {
        let way = |features: &[&str]| {
            GuildSettings {
                features: features.iter().map(|name| (*name).to_owned()).collect(),
                ..Default::default()
            }
            .join_way()
        };
        let apply = "MEMBER_VERIFICATION_MANUAL_APPROVAL";
        assert_eq!(way(&["COMMUNITY"]), JoinWay::Invite);
        assert_eq!(way(&[apply]), JoinWay::Apply);
        assert_eq!(way(&[apply, "DISCOVERABLE"]), JoinWay::Discoverable);
    }

    /// The avatars and banners as the Discord service makes their addresses,
    /// WebP since it asks for WebP, have moving versions when their hashes
    /// start with `a_`: before, only a PNG's did, so none moved.
    #[cfg(feature = "discord")]
    #[test]
    fn moving_avatars_and_banners_have_moving_versions() {
        use backcord_discord::ready;
        let avatar = ready::avatar("1", Some("a_abc"));
        let moving = moving_banner(&avatar).expect("a moving avatar moves");
        assert!(
            moving.contains("/avatars/1/a_abc.webp?") && moving.ends_with("&animated=true"),
            "{moving}"
        );
        let banner = moving_banner(&ready::banner("1", "a_abc")).expect("a moving banner moves");
        assert!(
            banner.ends_with("/banners/1/a_abc.webp?size=600&animated=true"),
            "{banner}"
        );
        assert_eq!(moving_banner(&ready::avatar("1", Some("abc"))), None);
        assert_eq!(moving_banner(&ready::banner("1", "abc")), None);
        // A moving address is already the moving version.
        assert_eq!(moving_banner(&moving), None);
        // A PNG kept from before, and a marked address, keep working.
        assert_eq!(
            moving_banner("https://cdn.discordapp.com/banners/1/a_abc.png?size=600#view")
                .as_deref(),
            Some("https://cdn.discordapp.com/banners/1/a_abc.webp?size=600&animated=true#view")
        );
    }

    /// An animated GIF of `count` frames of one colour each, 50 ms apiece.
    fn gif(side: u32, count: u8) -> Vec<u8> {
        gif_sized(side, side, count)
    }

    /// A picture asked for larger than any GPU takes comfortably comes no
    /// larger than `MAX_PICTURE_SIDE`, keeping its shape.
    #[test]
    fn a_huge_picture_is_shrunk_to_the_largest_side_drawn() {
        let mut data = Vec::new();
        image::RgbaImage::from_pixel(5000, 50, image::Rgba([200, 30, 40, 255]))
            .write_to(
                &mut std::io::Cursor::new(&mut data),
                image::ImageFormat::Png,
            )
            .expect("a PNG");
        let picture = decode_picture(&data, u32::MAX, u32::MAX).expect("decoded");
        assert_eq!(picture.width, MAX_PICTURE_SIDE);
        assert!((40..=41).contains(&picture.height), "{}", picture.height);
        let small = decode_picture(&data, 500, 500).expect("decoded");
        assert_eq!(small.width, 500);
    }

    /// A banner PNG whose clear parts are green underneath (as one cut
    /// from a green screen is): a palette with a tRNS chunk, and 16 bits
    /// a channel with alpha. Decoded at its size and shrunk, its clear
    /// pixels stay clear, and none that shows takes any of their green.
    #[test]
    fn a_pngs_see_through_parts_stay_see_through() {
        // 4 by 4: the left half index 0, green and clear; the right half
        // index 1, opaque red, but for one pixel of index 2, blue at half.
        let mut palette_png = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut palette_png, 4, 4);
            encoder.set_color(png::ColorType::Indexed);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_palette(vec![0, 255, 0, 255, 0, 0, 0, 0, 255]);
            encoder.set_trns(vec![0, 255, 128]);
            let mut writer = encoder.write_header().expect("a header");
            let row = [0, 0, 1, 1];
            let mut data: Vec<u8> = row.repeat(4);
            data[3] = 2;
            writer.write_image_data(&data).expect("the pixels");
        }
        let mut deep_png = Vec::new();
        image::ImageBuffer::<image::Rgba<u16>, _>::from_fn(4, 4, |x, _| {
            if x < 2 {
                image::Rgba([0, u16::MAX, 0, 0])
            } else {
                image::Rgba([u16::MAX, 0, 0, u16::MAX])
            }
        })
        .write_to(
            &mut std::io::Cursor::new(&mut deep_png),
            image::ImageFormat::Png,
        )
        .expect("a PNG");
        for (name, data) in [("palette", &palette_png), ("16-bit", &deep_png)] {
            let whole = decode_picture(data, 4, 4).expect("decoded");
            assert_eq!((whole.width, whole.height), (4, 4), "{name}");
            for (at, pixel) in whole.rgba.chunks_exact(4).enumerate() {
                if at % 4 < 2 {
                    assert_eq!(pixel[3], 0, "{name}: clear at {at}: {pixel:?}");
                } else {
                    assert!(pixel[3] > 0, "{name}: shown at {at}: {pixel:?}");
                }
            }
            if name == "palette" {
                assert_eq!(&whole.rgba[12..16], &[0, 0, 255, 128], "half-clear blue");
            }
            let small = decode_picture(data, 2, 2).expect("shrunk");
            assert_eq!((small.width, small.height), (2, 2), "{name}");
            for (at, pixel) in small.rgba.chunks_exact(4).enumerate() {
                if at % 2 == 0 {
                    assert_eq!(pixel[3], 0, "{name}: shrunk clear at {at}: {pixel:?}");
                } else {
                    assert!(pixel[3] > 0, "{name}: shrunk shown at {at}: {pixel:?}");
                    assert_eq!(pixel[1], 0, "{name}: no green at {at}: {pixel:?}");
                }
            }
        }
    }

    fn gif_sized(width: u32, height: u32, count: u8) -> Vec<u8> {
        let mut data = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut data);
            for index in 0..count {
                let shade = image::Rgba([index.wrapping_mul(20), 0, 0, 255]);
                let frame = image::Frame::from_parts(
                    image::RgbaImage::from_pixel(width, height, shade),
                    0,
                    0,
                    image::Delay::from_numer_denom_ms(50, 1),
                );
                encoder.encode_frame(frame).unwrap();
            }
        }
        data
    }

    #[test]
    fn room_changes_reach_every_network_and_the_rest_their_own() {
        let (matrix, discord) = ("!room:test".to_owned(), "discord:10:21".to_owned());
        let send = |room: &String| Command::Send {
            room: room.clone(),
            body: "hi".into(),
            reply: None,
            options: Default::default(),
            files: vec![],
        };
        let forward = |room: &String, target: &String| Command::Forward {
            room: room.clone(),
            items: vec!["1".into()],
            target: target.clone(),
            note: None,
            silent: false,
        };
        for (command, route) in [
            (Command::Open(matrix.clone()), Route::Every),
            (Command::Open(discord.clone()), Route::Every),
            (Command::CloseRoom, Route::Every),
            (send(&matrix), Route::Matrix),
            (send(&discord), Route::Discord),
            (Command::Earlier(discord.clone()), Route::Discord),
            (Command::Later(matrix.clone()), Route::Matrix),
            (
                Command::Around {
                    room: discord.clone(),
                    item: "d:1".into(),
                },
                Route::Discord,
            ),
            (Command::Present(matrix.clone()), Route::Matrix),
            (
                Command::VisibleMessages {
                    room: matrix.clone(),
                    items: vec![],
                    at_end: false,
                },
                Route::Matrix,
            ),
            (
                Command::VisibleMessages {
                    room: discord.clone(),
                    items: vec![],
                    at_end: false,
                },
                Route::Discord,
            ),
            (forward(&matrix, &matrix), Route::Matrix),
            (forward(&matrix, &discord), Route::Discord),
            (forward(&discord, &matrix), Route::Discord),
            (
                Command::MarkRead {
                    room: discord.clone(),
                    sync: true,
                },
                Route::Discord,
            ),
            (
                Command::MarkRead {
                    room: matrix.clone(),
                    sync: true,
                },
                Route::Matrix,
            ),
            (Command::Voice(voice::Command::Leave), Route::Voice),
            (Command::Logout, Route::Matrix),
        ] {
            assert_eq!(command.route(), route);
        }
    }

    #[test]
    fn decodes_animations_a_frame_at_a_time() {
        let picture = decode_picture(&gif(8, 3), 360, 270).unwrap();
        assert_eq!(picture.animation.as_ref().unwrap().delays, [50; 3]);
        let frames: Vec<_> = picture.frames().collect();
        assert_eq!(frames.len(), 3);
        assert_eq!(*picture.rgba, frames[0]);
        assert_eq!(frames[2][0], 40);
        // Shrunk to fit, keeping their shape; again from the start.
        let wide = decode_picture(&gif_sized(600, 300, 30), 360, 270).unwrap();
        assert_eq!((wide.width, wide.height), (360, 180));
        assert_eq!(wide.animation.as_ref().unwrap().delays.len(), 30);
        assert!(wide.frames().all(|frame| frame.len() == 360 * 180 * 4));
        assert_eq!(wide.frames().count(), 30);
        // A still picture has no frames.
        let still = decode_picture(&gif(8, 1), 360, 270).unwrap();
        assert!(still.animation.is_none() && still.frames().next().is_none());
    }

    #[test]
    fn reads_frame_timings_as_the_decoders_give_them() {
        let decoded = |data: &[u8], format: AnimationFormat| -> Vec<u32> {
            let (_, frames) = image_frames(std::io::Cursor::new(data), format).unwrap();
            frames
                .map(|frame| {
                    let (numerator, denominator) = frame.unwrap().delay().numer_denom_ms();
                    shown_for(numerator / denominator)
                })
                .collect()
        };
        // A GIF's, some too short to be meant.
        let mut gif = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut gif);
            for (index, delay) in [0u32, 30, 70, 10, 1000].into_iter().enumerate() {
                let shade = image::Rgba([index as u8 * 40, 0, 0, 255]);
                encoder
                    .encode_frame(image::Frame::from_parts(
                        image::RgbaImage::from_pixel(8, 6, shade),
                        0,
                        0,
                        image::Delay::from_numer_denom_ms(delay, 1),
                    ))
                    .unwrap();
            }
        }
        let delays = frame_delays(&gif, AnimationFormat::Gif).unwrap();
        assert_eq!(delays, [100, 30, 70, 100, 1000]);
        assert_eq!(delays, decoded(&gif, AnimationFormat::Gif));
        // An animated PNG's, as fractions of a second.
        let mut apng = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut apng, 4, 4);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_animated(3, 0).unwrap();
            let mut writer = encoder.write_header().unwrap();
            for (numerator, denominator) in [(1, 3), (7, 0), (1, 100)] {
                writer.set_frame_delay(numerator, denominator).unwrap();
                writer.write_image_data(&[90; 4 * 4 * 4]).unwrap();
            }
            writer.finish().unwrap();
        }
        let delays = frame_delays(&apng, AnimationFormat::Png).unwrap();
        assert_eq!(delays, [333, 70, 100]);
        assert_eq!(delays, decoded(&apng, AnimationFormat::Png));
        // A WebP's, from the fake's GIFs.
        let webp = include_bytes!("../../../testing/fixtures/gifs/wave.webp");
        let delays = frame_delays(webp, AnimationFormat::WebP).unwrap();
        assert_eq!(delays.len(), 8);
        assert_eq!(delays, decoded(webp, AnimationFormat::WebP));
        // A frame that says it's larger than any shown ends it there: a
        // gigabyte was set aside for it.
        let frame = [0x2c, 0, 0, 0, 0, 8, 0, 6, 0];
        let last = gif.windows(9).rposition(|at| at == frame).unwrap();
        let mut huge = gif.clone();
        huge[last + 5..last + 9].fill(0xff);
        let delays = frame_delays(&huge, AnimationFormat::Gif).unwrap();
        assert_eq!(delays, [100, 30, 70, 100]);
        // Something else has none.
        assert!(frame_delays(b"RIFF", AnimationFormat::WebP).is_none());
        assert!(frame_delays(&gif, AnimationFormat::Png).is_none());
        assert!(
            frame_delays(b"GIF89a", AnimationFormat::Gif)
                .unwrap()
                .is_empty()
        );
    }

    /// Art made at 60 frames a second plays at it, not at 10: sixty of
    /// its frames take a second.
    #[test]
    fn sixty_frames_a_second_keep_their_pace() {
        let mut apng = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut apng, 2, 2);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_animated(60, 0).unwrap();
            encoder.set_frame_delay(1, 60).unwrap();
            let mut writer = encoder.write_header().unwrap();
            for shade in 0..60 {
                writer.write_image_data(&[shade; 2 * 2 * 4]).unwrap();
            }
            writer.finish().unwrap();
        }
        let delays = frame_delays(&apng, AnimationFormat::Png).unwrap();
        assert_eq!(delays.len(), 60);
        assert!(delays.iter().all(|delay| (16..=17).contains(delay)));
        assert_eq!(delays.iter().sum::<u32>(), 1000);
        assert_eq!([0, 10, 11, 16, 20].map(shown_for), [100, 100, 11, 16, 20]);
    }

    /// A moving picture still downloading shows its first frame once it's
    /// all there, the very one the whole file gives, and never part of it.
    #[test]
    fn a_first_frame_shows_before_the_rest_of_its_file_comes() {
        let mut apng = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut apng, 8, 8);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_animated(3, 0).unwrap();
            let mut writer = encoder.write_header().unwrap();
            for shade in [40, 90, 140] {
                writer.write_image_data(&[shade; 8 * 8 * 4]).unwrap();
            }
            writer.finish().unwrap();
        }
        let gif = gif_sized(20, 10, 6);
        let webp = include_bytes!("../../../testing/fixtures/gifs/wave.webp");
        for (name, data) in [("gif", &gif[..]), ("apng", &apng[..]), ("webp", &webp[..])] {
            let whole = decode_picture(data, 16, 16).expect("decoded");
            let mut early = 0;
            for end in (0..data.len()).step_by(1 + data.len() / 200) {
                let Some(first) = first_frame(&data[..end], 16, 16) else {
                    continue;
                };
                assert_eq!(
                    (first.width, first.height, &*first.rgba),
                    (whole.width, whole.height, &*whole.rgba),
                    "{name}: with {end} bytes in"
                );
                early += 1;
            }
            // A WebP's decoder may want its file whole; the others don't.
            assert!(early > 0 || name == "webp", "{name}: none came early");
        }
        assert!(!has_first_frame(b"GIF89a"));
        assert!(!has_first_frame(b"not a picture"));
    }

    #[test]
    #[cfg(feature = "discord")]
    fn animations_read_their_frames_from_the_kept_file() {
        use backcord_discord::cache::KeptPicture;
        let data = gif(8, 3);
        let mut picture = decode_picture(&data, 360, 270).unwrap();
        let frames: Vec<_> = picture.frames().collect();
        let directory = tempfile::tempdir().unwrap();
        // Another file isn't the one it came from.
        let other = directory.path().join("other.gif");
        std::fs::write(&other, gif(8, 4)).unwrap();
        picture.read_from(KeptPicture::Plain(other), "");
        let memory = |picture: &Picture| {
            matches!(
                picture.animation.as_ref().unwrap().file,
                AnimationFile::Memory(_)
            )
        };
        assert!(memory(&picture));
        assert_eq!(picture.bytes(), picture.rgba.len() + data.len());
        let kept = directory.path().join("kept.gif");
        std::fs::write(&kept, &data).unwrap();
        picture.read_from(KeptPicture::Plain(kept.clone()), "");
        assert!(!memory(&picture));
        assert_eq!(picture.bytes(), picture.rgba.len());
        assert_eq!(picture.frames().collect::<Vec<_>>(), frames);
        // Gone, it has no frames, and its first stays.
        std::fs::remove_file(&kept).unwrap();
        assert!(picture.frames().next().is_none());
        assert!(picture.stuck(), "it's to be downloaded again");
        assert!(picture.lost() && picture.take_lost() && !picture.take_lost());
    }

    #[test]
    fn sends_custom_emoji_in_discords_form() {
        let emoji = |name: &str, id: &str, animated| CustomEmoji {
            usable: true,
            text: format!(":{name}:"),
            id: id.into(),
            animated,
            picture: String::new(),
        };
        let usable = [
            emoji("pog", "5", false),
            emoji("party", "6", true),
            emoji("pog", "7", false),
        ];
        assert_eq!(
            wire_emoji(
                "gg :pog: :party::pog: `:pog:` <:pog:5> :nope: 10:30:45",
                &usable
            ),
            "gg <:pog:5> <a:party:6><:pog:5> `:pog:` <:pog:5> :nope: 10:30:45"
        );
        // A stray backtick is no code, and a link stays one.
        assert_eq!(
            wire_emoji(
                "it`s :pog: [:pog:](https://a.com) https://a.com/:pog:",
                &usable
            ),
            "it`s <:pog:5> [:pog:](https://a.com) https://a.com/:pog:"
        );
    }

    #[test]
    fn names_custom_emoji_and_gives_them_back() {
        let (named, emoji) = named_emoji("hi <:pog:5> <a:party:6><:pog:5> <:x:1> <3 <:no:pe>");
        assert_eq!(named, "hi :pog: :party::pog: <:x:1> <3 <:no:pe>");
        assert_eq!(emoji.len(), 2);
        assert_eq!(
            wire_emoji(&named, &emoji),
            "hi <:pog:5> <a:party:6><:pog:5> <:x:1> <3 <:no:pe>"
        );
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut data = Vec::new();
        image::RgbaImage::new(width, height)
            .write_to(
                &mut std::io::Cursor::new(&mut data),
                image::ImageFormat::Png,
            )
            .unwrap();
        data
    }

    #[test]
    fn notification_text_keeps_lines_and_cuts_long_messages() {
        assert_eq!(
            notification_text("**Bold** start\n\n- one\n- `two`"),
            "Bold start\none\ntwo"
        );
        let long = "word ".repeat(100);
        let text = notification_text(&long);
        assert!(text.ends_with('…') && text.chars().count() <= 301);
    }

    #[test]
    fn pictures_shrink_to_fit_but_never_grow() {
        let small = decode_view(&png(800, 500)).unwrap();
        assert_eq!((small.width, small.height), (800, 500));
        let large = decode_view(&png(3840, 1200)).unwrap();
        assert_eq!((large.width, large.height), (1920, 600));
        let preview = decode_preview(&png(800, 500)).unwrap();
        // Discord's previews go up to 550 by 400.
        assert_eq!((preview.width, preview.height), (550, 344));
    }

    #[test]
    fn a_see_through_picture_shrunk_keeps_its_alpha_and_no_dark_rim() {
        // White columns between clear black ones, as a PNG's clear pixels
        // often are: each pair shrinks to white half see-through.
        let mut striped = image::RgbaImage::new(1200, 2);
        for (x, _, pixel) in striped.enumerate_pixels_mut() {
            *pixel = if x % 2 == 0 {
                image::Rgba([255, 255, 255, 255])
            } else {
                image::Rgba([0, 0, 0, 0])
            };
        }
        let mut data = Vec::new();
        striped
            .write_to(
                &mut std::io::Cursor::new(&mut data),
                image::ImageFormat::Png,
            )
            .unwrap();
        let small = decode_preview(&data).unwrap();
        assert_eq!((small.width, small.height), (550, 1));
        for pixel in small.rgba.chunks_exact(4) {
            assert!(pixel[3] < 255, "its alpha kept: {pixel:?}");
            assert!(
                pixel[..3].iter().all(|&channel| channel >= 250),
                "white, not greyed by the clear pixels: {pixel:?}"
            );
        }
    }

    #[test]
    fn an_svg_is_drawn_to_fit_keeping_its_shape() {
        let svg = br##"<svg viewBox="0 0 156 100" xmlns="http://www.w3.org/2000/svg" width="156" height="100">
            <rect width="156" height="100" fill="#ff0000"/></svg>"##;
        let picture = decode_svg(svg, 128, 128).unwrap();
        assert_eq!((picture.width, picture.height), (128, 82));
        assert_eq!(&picture.rgba[..4], &[255, 0, 0, 255]);
        assert!(decode_svg(b"<svg", 128, 128).is_none());
        assert!(
            decode_picture(svg, 128, 128).is_none(),
            "only when asked for"
        );
    }

    /// CommonMark took the underscores round an emoji's name for italics,
    /// so a quote and a notification lost them, and the quote its picture.
    #[test]
    fn an_emojis_name_keeps_its_underscores_in_plain_text() {
        let emoji = |text: &str| CustomEmoji {
            text: text.into(),
            id: "5".into(),
            animated: false,
            usable: true,
            picture: String::new(),
        };
        let (text, shown) = reply_snippet("_so_ :_sad_: :__:", vec![emoji(":_sad_:")]);
        assert_eq!((text.as_str(), shown.len()), ("so :_sad_: :__:", 1));
        assert_eq!(notification_text(":_a: *b* :c_~1:"), ":_a: b :c_~1:");
        assert_eq!(plain_snippet("`:_a_:` at 10:_30_"), ":_a_: at 10:30");
    }

    /// Copy text gave a channel's name with BACKCORD's own backslashes.
    #[test]
    fn a_message_copies_its_channels_as_they_read() {
        let message = ChatMessage {
            body: "in #off\\-topic, 1\\*".into(),
            mentions: vec![crate::mention::Mentioned {
                text: "#off\\-topic".into(),
                target: crate::mention::Target::Channel("discord:10:11".into()),
                color: None,
                at: vec![3],
            }],
            ..ChatMessage::default()
        };
        assert_eq!(message.as_text(), "in #off-topic, 1\\*");
    }

    #[test]
    fn reply_snippets_are_the_first_line_without_markdown() {
        assert_eq!(
            plain_snippet(
                "Welcome to **BACKCORD**, with `code` and a [link](https://matrix.org)\nsecond line"
            ),
            "Welcome to BACKCORD, with code and a link"
        );
        assert_eq!(plain_snippet("plain"), "plain");
        // Struck text and subtext lose their marks; a lone `~` is text.
        assert_eq!(plain_snippet("~~no~~ yes"), "no yes");
        assert_eq!(plain_snippet("~maybe~ ~5"), "~maybe~ ~5");
        assert_eq!(notification_text("hi\n-# small **bit**"), "hi\nsmall bit");
        assert_eq!(plain_snippet(""), "");
        // Blocks don't run together: a heading, list items and a code block
        // end the line as a paragraph does.
        assert_eq!(plain_snippet("# Hello\nworld"), "Hello");
        assert_eq!(plain_snippet("- one\n- two"), "one");
        assert_eq!(plain_snippet("- one\n  - inner"), "one");
        assert_eq!(plain_snippet("```\nfirst\nsecond\n```"), "first");
        // What only CommonMark reads shows as typed.
        assert_eq!(plain_snippet("a <b> c"), "a <b> c");
        assert_eq!(plain_snippet("<test>\nmore"), "<test>");
        assert_eq!(notification_text("<div>\nmore\n\nend"), "<div>\nmore\nend");
        assert_eq!(plain_snippet("a &amp; b & c;"), "a &amp; b & c;");
        assert_eq!(plain_snippet("---\nnext"), "---");
        assert_eq!(notification_text("---\nnext"), "---\nnext");
        assert_eq!(plain_snippet(r"¯\_(ツ)_/¯"), r"¯\_(ツ)_/¯");
        let told = ChatMessage {
            body: "it was ||him||".into(),
            spoilers: true,
            ..ChatMessage::default()
        };
        assert_eq!(told.snippet(), "it was (spoiler)");
        #[cfg(feature = "discord")]
        {
            let sound = ChatMessage {
                body: "hey <sound:10:77>".into(),
                sounds: vec![MessageSound {
                    id: "77".into(),
                    name: "quack".into(),
                    ..Default::default()
                }],
                ..ChatMessage::default()
            };
            assert_eq!(sound.snippet(), "hey \u{1f50a} quack");
        }
    }
}

/// The moving pictures Discord's Shop plays decode as animations, with
/// their frames' times and how often they play: a decoration's or a
/// nameplate's APNG, a profile effect's layer that plays once, and a
/// bundle's WebM, its alpha kept.
#[cfg(test)]
mod shop_picture_tests {
    use super::*;

    /// An APNG `width` by `height` of `frames` frames, each `delay` ms,
    /// played `plays` times (none: for ever), each frame a shade of its own.
    fn apng(width: u32, height: u32, frames: u8, delay: u16, plays: u32) -> Vec<u8> {
        let mut data = Vec::new();
        let mut encoder = png::Encoder::new(&mut data, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_animated(u32::from(frames), plays).unwrap();
        let mut writer = encoder.write_header().unwrap();
        for frame in 0..frames {
            writer.set_frame_delay(delay, 1000).unwrap();
            let shade = [frame * 40, 0, 0, 255];
            let pixels: Vec<u8> = shade
                .iter()
                .copied()
                .cycle()
                .take(width as usize * height as usize * 4)
                .collect();
            writer.write_image_data(&pixels).unwrap();
        }
        writer.finish().unwrap();
        data
    }

    #[test]
    fn a_nameplates_apng_plays_its_frames_at_their_times_for_ever() {
        // As Discord's: 448 by 84, 24 frames a second, looping.
        let data = apng(448, 84, 4, 42, 0);
        let picture = decode_picture(&data, 448, 160).expect("decoded");
        assert_eq!((picture.width, picture.height), (448, 84));
        let animation = picture.animation.as_ref().expect("it moves");
        assert_eq!(animation.delays, [42, 42, 42, 42]);
        assert_eq!(animation.plays, 0, "for ever");
        let frames: Vec<Vec<u8>> = picture.frames().collect();
        assert_eq!(frames.len(), 4);
        assert_eq!(frames[3][0], 120, "each frame its own");
        // A second pass decodes the same frames again.
        assert_eq!(picture.frames().collect::<Vec<_>>(), frames);
    }

    #[test]
    fn an_effects_layer_that_plays_once_says_so_and_shrinks_to_its_room() {
        // As Discord's: 450 by 880, 12 frames a second, played once.
        let data = apng(450, 880, 3, 83, 1);
        let picture = decode_picture(&data, 230, 450).expect("decoded");
        assert_eq!((picture.width, picture.height), (230, 450));
        let animation = picture.animation.as_ref().expect("it moves");
        assert_eq!(animation.delays, [83, 83, 83]);
        assert_eq!(animation.plays, 1);
        assert!(
            picture.frames().all(|frame| frame.len() == 230 * 450 * 4),
            "each frame at the picture's size"
        );
    }

    #[test]
    #[cfg(feature = "discord")]
    fn a_bundles_webm_moves_and_keeps_its_alpha() {
        let data = include_bytes!("../../../testing/fixtures/gif-vp9-alpha.webm");
        let picture = decode_picture(data, 448, 160).expect("decoded");
        let animation = picture.animation.as_ref().expect("it moves");
        assert_eq!(animation.format, AnimationFormat::Video);
        assert!(animation.delays.len() > 1 && animation.delays.iter().all(|delay| *delay > 0));
        let width = picture.width as usize;
        let alpha = |x: usize| picture.rgba[(9 * width + x) * 4 + 3];
        assert!(
            alpha(4) < 8 && alpha(width - 4) > 247,
            "transparent where it is"
        );
        assert!(picture.frames().count() > 1);
    }
}

/// What an error of Discord's that asking again may change (no connection,
/// a 5xx, a 429's wait) starts with, so a card waits to ask again rather
/// than keeping it: see [`failure_text`].
pub const PASSING: &str = "Try again in a moment: ";

/// A lookup's error as its event carries it: [`PASSING`] first for one
/// that asking again later may change.
pub fn failure_text(error: &anyhow::Error) -> String {
    if backcord_discord::api::lasting_refusal(error) {
        error.to_string()
    } else {
        format!("{PASSING}{error}")
    }
}
