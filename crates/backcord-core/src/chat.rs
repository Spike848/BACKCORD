//! The desktop owns presentation; this task owns the networks and voice.
//! Matrix and Discord are Cargo features, so a build carries either or both.
//! Each network runs in its own module beside this one: `matrix_chat` and
//! `discord_text`. This module routes the UI's commands to them.
use std::{collections::HashMap, fmt::Write as _, num::NonZeroU64, path::PathBuf, sync::Arc};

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

mod billing;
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

/// Only Discord has apps' commands.
#[cfg(not(feature = "discord"))]
#[derive(Clone, Debug, PartialEq)]
pub enum CommandIndex {}

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct ChatRoom {
    pub id: String,
    /// The network it's on, which its id names too.
    pub network: Network,
    /// What its network lets BACKCORD do here.
    pub capabilities: Capabilities,
    pub name: String,
    pub direct: bool,
    pub voice: bool,
    pub encrypted: bool,
    pub members: u64,
    /// How many of its members are online, when its network counts them:
    /// a Discord channel whose member list is on screen.
    pub online: Option<u64>,
    pub unread: u64,
    pub mentions: u64,
    /// How many of a Discord channel's messages are unread, as Unread
    /// Count Badge counted them while it's on and the channel is unread,
    /// and whether there are more than that; none when not counted.
    pub unread_count: Option<(u32, bool)>,
    /// Muted in the network's notification settings: a Discord DM.
    pub muted: bool,
    /// The timeline item of the last message this account read here, which
    /// may not be loaded: a Discord `d:` item, ordered by its snowflake, or
    /// a Matrix `e:` event from its read receipt.
    pub last_read: Option<String>,
    /// Listed, but this account may not read it, such as a Discord channel
    /// its roles keep it out of.
    pub locked: bool,
    /// A voice channel this account may not join, which Discord lists with
    /// a lock; its chat may still be readable.
    pub join_locked: bool,
    /// Readable, but this account may not send here, such as a Discord
    /// announcement channel.
    pub read_only: bool,
    /// What reacting this account may do here, which a Discord channel
    /// decides apart from sending: a read-only channel may still take
    /// reactions.
    pub reacts: Reacts,
    /// A Discord channel or thread whose slowmode this account waits out
    /// between messages.
    pub slowed: bool,
    /// The seconds between this account's messages in a room it's `slowed`
    /// in, as the channel's `rate_limit_per_user` says; 0 elsewhere.
    pub slowmode: u32,
    /// When this account's timeout in the room's Discord server ends, in
    /// Unix milliseconds, while it lasts.
    pub timed_out_until: Option<u64>,
    /// The Discord category the channel is listed under, or for a message
    /// request "Message requests" or "Spam"; empty for none.
    pub category: String,
    /// The room id of that Discord category, which tells it from others of
    /// the same name; shared by its channels.
    pub category_id: Option<Arc<str>>,
    /// A Discord message request: readable, but answered by accepting or
    /// ignoring it before replying.
    pub request: bool,
    /// The other person in a one-to-one DM: their Discord user id or Matrix ID.
    pub person: Option<String>,
    /// Who is in a Discord voice channel or DM call, known without joining it.
    pub people: Vec<VoicePerson>,
    /// Whom a Discord DM call here is ringing, other than this account.
    pub ringing: Vec<VoicePerson>,
    /// A Discord DM call here is ringing this account.
    pub incoming: bool,
    /// The address of a Discord DM's picture: the other person's avatar or
    /// the group's icon. See [`DiscordCommand::Pictures`].
    pub avatar: Option<String>,
    /// The address of the decoration the other person in a one-to-one DM
    /// wears around their avatar, their nameplate, and how they draw their
    /// name.
    pub decoration: Option<Arc<str>>,
    pub nameplate: Option<Arc<Nameplate>>,
    pub style: Option<Arc<NameStyle>>,
    /// The largest file a message here may carry, in bytes.
    pub upload_limit: u64,
    /// This account may send voice messages here: a Discord DM, or a
    /// channel where it may attach files and send voice messages.
    pub voice_messages: bool,
    /// A one-to-one Discord DM's other person: whether they're around, when
    /// Discord says, and their custom status or what they're doing.
    pub presence: Option<Presence>,
    pub activity: Option<String>,
    /// What they're doing, in full, as their profile shows it.
    pub activities: Activities,
    /// A Discord thread's channel, by room id: the thread lists under it.
    pub parent: Option<String>,
    /// A Discord forum, whose posts show in place of messages.
    pub forum: bool,
    /// What a Discord channel's icon shows besides.
    pub mark: ChannelMark,
    /// A Discord server's text channel its channel list leaves out unless
    /// it's open or mentions this account, as Discord's client does with
    /// Show All Channels off for one this account doesn't follow; or a
    /// thread of one.
    pub unlisted: bool,
    /// The server tag the other person in a one-to-one DM wears by their
    /// name, as the DM list shows it.
    pub tag: Option<ServerTag>,
    /// The other person is Discord's official account, which the DM list marks.
    pub official: bool,
    /// A one-to-one DM with no messages yet, where the DM list offers to wave.
    pub empty: bool,
    /// A Discord message request's latest message, when it's known.
    pub preview: Option<Box<RequestPreview>>,
    /// When the session of a Discord voice channel with people in it
    /// started, in Unix seconds, as Discord says; its row counts from it.
    pub voice_started: Option<u64>,
    /// How many people a Discord voice channel takes at most; 0 for no
    /// limit.
    pub voice_limit: u32,
    /// This account may join the voice channel when it's full, as one who
    /// may move members may in Discord.
    pub voice_moves: bool,
    /// A Discord voice channel's status, the line under its name while
    /// people are in it.
    pub voice_status: Option<Arc<str>>,
    /// The custom emoji in `voice_status`, which shows each as its `:name:`:
    /// that, the address of its picture and whether it moves.
    pub voice_status_emoji: Vec<(String, String, bool)>,
    /// The Activities going on in a Discord voice channel; see
    /// [`backcord_discord::activity::VoiceActivity`].
    pub voice_activities: Vec<backcord_discord::activity::VoiceActivity>,
}

impl ChatRoom {
    /// It has messages: every room but a Matrix voice room, as a Discord
    /// voice channel has a chat beside its call.
    pub fn has_text(&self) -> bool {
        !self.voice || self.network == Network::Discord
    }

    /// A voice channel with a chat beside its call that this account may
    /// read.
    pub fn voice_chat(&self) -> bool {
        self.voice && self.has_text() && !self.locked
    }

    /// A call here is end-to-end encrypted: Discord's always are, by DAVE,
    /// and a Matrix room's when the room is.
    pub fn call_encrypted(&self) -> bool {
        self.network == Network::Discord || self.encrypted
    }
}

/// What reacting an account may do in a room, as Discord's client works it
/// out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reacts {
    /// None, as while timed out, or in an archived thread it may not open
    /// again.
    None,
    /// Only add to a reaction someone added already, or take its own back,
    /// as a Discord channel allows without Add Reactions.
    Existing,
    /// Add any reaction too.
    Any,
}

/// What a Discord channel's icon shows besides its being text, voice, a
/// forum or a thread, as Discord's client draws it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ChannelMark {
    pub kind: MarkKind,
    /// @everyone may not see it, or may not connect to a voice channel,
    /// which a lock on the icon shows.
    pub private: bool,
    /// Age-restricted, which a warning sign on the icon shows.
    pub age_restricted: bool,
    /// Marked as a spoiler, which asks before it's shown.
    pub spoiler: bool,
}

/// The kinds of Discord channel with an icon of their own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MarkKind {
    #[default]
    Plain,
    Announcement,
    /// A media channel, a forum of pictures and videos.
    Media,
    Stage,
    /// The server's rules channel, whatever its kind.
    Rules,
}

/// A Discord message request's latest message, as the requests list shows
/// it; with Message Peek on, any DM's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct RequestPreview {
    /// Plain text on one line, its custom emoji as text, and those emoji.
    pub text: String,
    pub emoji: Vec<CustomEmoji>,
    /// How many files it carries, said when it has no text.
    pub files: usize,
    /// When it came, in Unix milliseconds.
    pub at: u64,
    /// This account wrote it: Message Peek's "You: ".
    pub own: bool,
}

/// The most files one message carries, as Discord allows.
pub const MAX_FILES: usize = 10;

/// A Discord custom status: its text and emoji, and when it clears itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CustomStatus {
    pub text: String,
    /// A Unicode emoji, or a custom emoji's name.
    pub emoji: Option<String>,
    /// A custom emoji's id.
    pub emoji_id: Option<String>,
    /// The custom emoji moves.
    pub emoji_animated: bool,
    /// Unix milliseconds when it clears itself; none when it stays.
    pub expires_at_ms: Option<u64>,
}

/// What asked for a change of the custom status, which is told how it went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusFrom {
    /// Its dialog, open until it's saved.
    Dialog,
    /// A Mode picked, with no dialog open.
    Mode,
    /// Status Cycler or the lyrics, which nobody waits for.
    Itself,
}

/// The game the Discord account shows it plays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Playing {
    pub name: String,
    /// When it started, in Unix milliseconds, when the game says.
    pub started_ms: Option<u64>,
}

/// What the Discord account's linked Spotify plays, playing or paused, for
/// BACKCORD's own player (the Dynamic Island).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NowPlaying {
    pub title: String,
    /// The artists, or an episode's show.
    pub artists: String,
    /// The cover's address.
    pub cover: Option<String>,
    pub playing: bool,
    /// Whether it's a song, which may be liked, and whether it is, once
    /// Spotify said.
    pub likeable: bool,
    pub liked: Option<bool>,
}

/// What BACKCORD's player asks of the linked Spotify.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpotifyControl {
    Play,
    Pause,
    Next,
    Previous,
    /// The song added to the liked songs, or taken out.
    Like(bool),
}

/// A Discord friend request waiting for an answer.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FriendRequest {
    /// Their Discord user id.
    pub id: String,
    pub name: String,
    /// Their username, such as `ann`, when their name is a display name.
    pub username: Option<String>,
    /// The address of their avatar; see [`DiscordCommand::Pictures`].
    pub avatar: Option<String>,
    /// Sent to this account, rather than by it.
    pub incoming: bool,
    /// Discord took it for spam.
    pub spam: bool,
    /// When it was sent, in Unix milliseconds, when Discord says.
    pub since: Option<u64>,
}

/// Someone the Discord account blocked, as the blocked list shows them.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Blocked {
    /// Their Discord user id.
    pub id: String,
    pub name: String,
    /// Their username, such as `ann`, when their name is a display name.
    pub username: Option<String>,
    /// The address of their avatar; see [`DiscordCommand::Pictures`].
    pub avatar: Option<String>,
}

/// A Discord friend, as the friends list shows them.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Friend {
    /// Their Discord user id.
    pub id: String,
    /// The nickname this account gave them, else their name.
    pub name: String,
    pub nickname: Option<String>,
    /// The address of their avatar; see [`DiscordCommand::Pictures`].
    pub avatar: Option<String>,
    /// The address of the decoration they wear around it.
    pub decoration: Option<Arc<str>>,
    /// Whether they're around, when Discord says, and their custom status or
    /// what they're doing.
    pub presence: Option<Presence>,
    pub activity: Option<String>,
    pub activities: Activities,
    /// When they became friends, in Unix milliseconds; written out only for
    /// the profile on screen.
    pub since: Option<u64>,
}

/// A file waiting in the composer to go with the next message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Staged {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    /// A picture the composer can preview.
    pub image: bool,
    /// Covered until clicked, where the room's network has spoilers.
    pub spoiler: bool,
    /// Its description (alt text), as Modify Attachment writes it; empty
    /// for none.
    pub description: String,
    /// Encrypted Archives' ZIP of it being made, by its number: until then
    /// it's the file in the clear, and doesn't go.
    pub packing: Option<u64>,
}

impl Staged {
    /// The name it was given, when it isn't its file's own.
    pub fn renamed(&self) -> Option<&str> {
        let own = self.path.file_name().and_then(|name| name.to_str());
        (own != Some(self.name.as_str())).then_some(self.name.as_str())
    }

    /// The file at `path`, if it's one a message here may carry: at most
    /// `limit` bytes.
    pub fn read(path: PathBuf, limit: u64) -> Result<Self, String> {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let metadata = std::fs::metadata(&path)
            .ok()
            .filter(std::fs::Metadata::is_file)
            .ok_or_else(|| format!("BACKCORD could not read {name}."))?;
        if metadata.len() > limit {
            return Err(format!(
                "{name} is {}; files here can be up to {}.",
                file_size(metadata.len()),
                file_size(limit)
            ));
        }
        let image = path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| {
                ["png", "jpg", "jpeg", "gif", "webp"].contains(&extension.to_lowercase().as_str())
            });
        Ok(Self {
            path,
            name,
            size: metadata.len(),
            image,
            spoiler: false,
            description: String::new(),
            packing: None,
        })
    }
}

/// Why files dropped on the window can't go with the next message, in the
/// words of Discord's client, which refuses such a drop whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Something other than files, such as a folder.
    Invalid,
    /// With the files already waiting, more than [`MAX_FILES`].
    TooMany,
    /// One is larger than the conversation's limit, in bytes.
    TooLarge(u64),
}

impl Refusal {
    /// Why files dropped with `staged` waiting and a limit of `limit` bytes
    /// each can't go, if they can't.
    pub fn of(paths: &[PathBuf], staged: usize, limit: u64) -> Option<Self> {
        if paths.is_empty() || !paths.iter().all(|path| path.is_file()) {
            return Some(Self::Invalid);
        }
        if staged + paths.len() > MAX_FILES {
            return Some(Self::TooMany);
        }
        paths
            .iter()
            .any(|path| std::fs::metadata(path).is_ok_and(|metadata| metadata.len() > limit))
            .then_some(Self::TooLarge(limit))
    }

    pub fn title(&self) -> &'static str {
        match self {
            Self::Invalid => "Invalid file type",
            Self::TooMany => "Too many uploads!",
            Self::TooLarge(_) => "Your files are too powerful",
        }
    }

    pub fn help(&self) -> String {
        match self {
            Self::Invalid => "That file type is not supported.".into(),
            Self::TooMany => format!("You can only upload {MAX_FILES} files at a time!"),
            // As Discord's client writes sizes here, to two places.
            Self::TooLarge(limit) => format!(
                "Max file size is {:.2} MB please.",
                *limit as f64 / 1_048_576.
            ),
        }
    }
}

/// A file going with a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutgoingFile {
    pub path: PathBuf,
    /// Marked as a spoiler, which only Discord keeps.
    pub spoiler: bool,
    /// The name it goes under, when it was renamed; else its file's.
    pub name: Option<String>,
    /// Its description (alt text), which only Discord keeps.
    pub description: Option<String>,
    /// A voice message's recording, which the message is alone.
    pub voice: Option<VoiceClip>,
}

/// The item a recording not yet sent plays as, by its file.
pub fn recorded_item(path: &std::path::Path) -> String {
    format!("{RECORDED}{}", path.display())
}

/// What starts [`recorded_item`]'s items.
pub const RECORDED: &str = "recorded:";

/// A voice message's recording, as it goes: how long it plays and its
/// loudness, up to 256 points from 0 to 255.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoiceClip {
    pub duration_ms: u64,
    pub waveform: Vec<u8>,
}

impl From<PathBuf> for OutgoingFile {
    fn from(path: PathBuf) -> Self {
        Self {
            path,
            spoiler: false,
            name: None,
            description: None,
            voice: None,
        }
    }
}

/// A file size as people read it: bytes, KB, then MB.
pub fn file_size(bytes: u64) -> String {
    match bytes {
        0..1_024 => format!("{bytes} B"),
        1_024..1_048_576 => format!("{:.0} KB", bytes as f64 / 1_024.),
        _ => {
            let megabytes = bytes as f64 / 1_048_576.;
            if megabytes.fract() == 0.0 {
                format!("{megabytes:.0} MB")
            } else {
                format!("{megabytes:.1} MB")
            }
        }
    }
}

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

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct VoicePerson {
    pub id: String,
    pub name: String,
    /// The address of their avatar; see [`DiscordCommand::Pictures`].
    pub avatar: Option<String>,
    /// The address of the decoration they wear around it, on Discord.
    pub decoration: Option<Arc<str>>,
    /// Muted or deafened, by themselves or by a Discord server.
    pub muted: bool,
    pub deafened: bool,
    /// Muted or deafened by the Discord server, which shows in red.
    pub server_muted: bool,
    pub server_deafened: bool,
    /// Sharing their screen.
    pub streaming: bool,
    /// Their camera is on.
    pub video: bool,
    /// This account, in the call on another client, as Discord shows it:
    /// dimmed, without its icons.
    pub elsewhere: bool,
    /// The server tag they wear beside their name, on Discord.
    pub tag: Option<ServerTag>,
    /// The display name style they draw their name with, on Discord.
    pub style: Option<Arc<NameStyle>>,
    /// Their name's colour on the server, their highest coloured role's,
    /// which Role Colors Everywhere shows.
    pub color: Option<u32>,
}

#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub struct ChatServer {
    pub id: String,
    pub name: String,
    pub channels: Vec<String>,
    /// A Discord server, reached through the linked Discord account.
    pub discord: bool,
    /// Its unread messages don't mark it in the rail; mentions still do.
    pub muted: bool,
    /// Out of reach in a Discord outage, shown as last known until it's back.
    pub unavailable: bool,
    /// The address of the server's icon; see [`DiscordCommand::Pictures`].
    pub icon: Option<String>,
    /// The tag its members can wear, if it offers one.
    pub tag: Option<ServerTag>,
    /// The folder it sits in on the rail. A folder's servers come one after
    /// another in [`RoomIndex::servers`].
    pub folder: Option<ServerFolder>,
    /// Its muted channels stay out of the channel list, as this account's
    /// Discord notification settings for it say.
    pub hide_muted: bool,
    /// A Discord Community server, whose channel list opens Browse
    /// Channels.
    pub community: bool,
    /// The room id of its inactive (AFK) voice channel, which the rail
    /// leaves out of who is in voice, as Discord's server list does.
    pub afk_channel: Option<String>,
    /// The room ids of the channels this account pinned to the top of its
    /// channel list, a Discord server's, in the order they show there.
    pub pinned: Vec<String>,
    /// The address of its banner, which tops its channel list.
    pub banner: Option<String>,
    /// Verified or partnered, which its name carries a tick for.
    pub verified: bool,
    /// Its scheduled events that haven't ended, soonest first, which its
    /// channel list counts in an "N Events" row.
    pub events: Vec<ServerEvent>,
    /// How many boosts it has, when its owner shows the boost progress bar
    /// above its channels.
    pub boosts: Option<u32>,
    /// Its boost level, 1 to 3, which its header shows as a badge; none
    /// below level 1.
    pub premium_tier: Option<u8>,
}

/// A Discord server's scheduled event, as its events list shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ServerEvent {
    pub id: String,
    pub name: String,
    /// When it starts, and ends for one that says, in seconds since the
    /// epoch.
    pub start: i64,
    pub end: Option<i64>,
    /// Where it is, if it says.
    pub location: Option<String>,
    /// 1 a stage channel, 2 a voice channel, 3 somewhere else.
    pub kind: u8,
    /// The channel it's in, by its room id.
    pub room: Option<String>,
    /// Under way now.
    pub active: bool,
    pub interested: u64,
    /// This account is interested.
    pub mine: bool,
    pub description: Option<String>,
    /// Its cover picture's address.
    pub cover: Option<String>,
    /// Who made it: their Discord id, and their name when Discord gave it.
    pub creator_id: Option<String>,
    pub creator: Option<String>,
    pub repeat: EventRepeat,
    /// This account's own answer for the occurrence a recurring event
    /// shows: interested in it alone, or not interested in it though in
    /// the series; none while it follows the series.
    pub occurrence: Option<bool>,
    /// The occurrences of a recurring one changed or skipped.
    pub exceptions: Vec<EventException>,
}

/// One occurrence of a recurring event changed or skipped.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct EventException {
    /// The occurrence's id, the snowflake of the start it would have had.
    pub id: String,
    pub canceled: bool,
    /// When it starts and ends instead, in Unix seconds.
    pub start: Option<i64>,
    pub end: Option<i64>,
}

impl ServerEvent {
    /// Whether this account is interested in what the event shows: the
    /// occurrence of a recurring one, or the event.
    pub fn interested_here(&self) -> bool {
        self.occurrence.unwrap_or(self.mine)
    }

    /// The id Discord gives the occurrence a recurring event shows: the
    /// snowflake of its start, as its answers for one occurrence use.
    pub fn occurrence_id(&self) -> String {
        occurrence_id(self.start)
    }
}

/// The id Discord gives the occurrence of a recurring event that starts
/// (or would start) at `start`, Unix seconds: the snowflake of that time.
pub fn occurrence_id(start: i64) -> String {
    /// Discord's epoch, the first second of 2015, in Unix seconds.
    const DISCORD_EPOCH: i64 = 1_420_070_400;
    let ms = u64::try_from(start.saturating_sub(DISCORD_EPOCH)).unwrap_or_default() * 1000;
    (ms << 22).to_string()
}

/// How an event repeats, as Discord's Event Frequency offers it: never,
/// weekly or every other week on its weekday, monthly on its weekday's
/// place in the month, yearly on its date, every day, every weekday, or
/// every weekend.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum EventRepeat {
    #[default]
    Never,
    Weekly,
    EveryOtherWeek,
    Monthly,
    Yearly,
    Daily,
    Weekdays,
    Weekends,
}

impl EventRepeat {
    /// Each, in the order Discord's Event Frequency lists them.
    pub const ALL: [Self; 8] = [
        Self::Never,
        Self::Weekly,
        Self::EveryOtherWeek,
        Self::Monthly,
        Self::Yearly,
        Self::Daily,
        Self::Weekdays,
        Self::Weekends,
    ];
}

#[cfg(feature = "discord")]
impl From<backcord_discord::scheduled_event::Repeat> for EventRepeat {
    fn from(repeat: backcord_discord::scheduled_event::Repeat) -> Self {
        use backcord_discord::scheduled_event::Repeat;
        match repeat {
            Repeat::Never => Self::Never,
            Repeat::Weekly => Self::Weekly,
            Repeat::EveryOtherWeek => Self::EveryOtherWeek,
            Repeat::Monthly => Self::Monthly,
            Repeat::Yearly => Self::Yearly,
            Repeat::Daily => Self::Daily,
            Repeat::Weekdays => Self::Weekdays,
            Repeat::Weekends => Self::Weekends,
        }
    }
}

#[cfg(feature = "discord")]
impl From<EventRepeat> for backcord_discord::scheduled_event::Repeat {
    fn from(repeat: EventRepeat) -> Self {
        match repeat {
            EventRepeat::Never => Self::Never,
            EventRepeat::Weekly => Self::Weekly,
            EventRepeat::EveryOtherWeek => Self::EveryOtherWeek,
            EventRepeat::Monthly => Self::Monthly,
            EventRepeat::Yearly => Self::Yearly,
            EventRepeat::Daily => Self::Daily,
            EventRepeat::Weekdays => Self::Weekdays,
            EventRepeat::Weekends => Self::Weekends,
        }
    }
}

/// Where a Discord channel or category goes in its server's channel list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelPlacement {
    pub room: String,
    /// Its position among those it lists with.
    pub position: i64,
    /// For a channel moving to another category, that category's room id,
    /// none for none.
    pub parent: Option<Option<String>>,
}

/// A Discord server's role, as a roles menu lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerRole {
    pub id: String,
    pub name: String,
    /// Higher roles list first, and outrank lower ones.
    pub position: i64,
    /// Its RGB colour, if it has one.
    pub color: Option<u32>,
    /// An integration such as a bot or boosting gives it; nobody grants or
    /// takes it by hand.
    pub managed: bool,
    /// The address of its picture, or the emoji it shows instead, where
    /// the server may give roles icons.
    pub icon: Option<String>,
    pub emoji: Option<String>,
    /// A gradient role's second colour, and a holographic one's third.
    pub gradient: Option<(u32, Option<u32>)>,
}

/// What a Discord server's roles may let this account do, as Discord names
/// it: [`crate::application::Application::may`] asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    CreateInvite,
    Kick,
    Ban,
    /// Time members out.
    Moderate,
    ManageRoles,
    ManageChannels,
    ManageServer,
    /// Change its own nickname.
    ChangeNickname,
    ManageNicknames,
    ViewChannel,
    SendMessages,
    /// Read a channel's earlier messages, which its list of threads needs
    /// for the archived ones and its search, and starting a public thread.
    ReadHistory,
    CreatePublicThreads,
    CreatePrivateThreads,
    /// Remove others' reactions, among more.
    ManageMessages,
    /// Pin messages and unpin them.
    PinMessages,
    /// Post polls, besides sending messages.
    SendPolls,
    /// Manage threads and forum posts, and give posts a forum's moderated
    /// tags.
    ManageThreads,
    /// Join a voice channel.
    Connect,
    /// Start and join Activities: Discord's Use Activities.
    UseActivities,
    /// Set the status of a voice channel this account is connected to.
    SetVoiceStatus,
    /// Any permission that opens the server's settings: Manage Server,
    /// Manage Roles, Ban Members and more, as Discord's client has them.
    Settings,
    /// Mute, deafen, and move or disconnect members in voice channels.
    MuteMembers,
    DeafenMembers,
    MoveMembers,
    ViewAuditLog,
    /// Server Insights: Discord's View Server Insights.
    ViewInsights,
    /// Change and delete any of a server's emoji and stickers, and add
    /// them and change one's own.
    ManageExpressions,
    CreateExpressions,
    /// Using another server's emoji here, in a message or a reaction.
    UseExternalEmojis,
    /// Sending another server's stickers here.
    UseExternalStickers,
    /// Create scheduled events, as Discord's client asks before showing its
    /// Events row: managing them all isn't enough on its own.
    CreateEvents,
    /// Ask to speak on a stage.
    RequestToSpeak,
    /// Change, start, end, cancel and delete anyone's scheduled events.
    ManageEvents,
    /// Make, change and delete the server's webhooks.
    ManageWebhooks,
    /// Every permission; Enable Community takes it.
    Administrator,
}

/// Which messages notify, in a Discord server or channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotifyLevel {
    All,
    /// Discord's "@mentions + Unreads": only mentions notify, and every
    /// message marks it unread. A thread hasn't it.
    Hybrid,
    Mentions,
    Nothing,
}

/// How a Discord server, channel or category notifies this account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Notifications {
    /// Muted itself, at least till `muted_until`. A channel in a muted
    /// category shows muted too ([`ChatRoom::muted`]), but isn't itself.
    pub muted: bool,
    /// When the mute ends, in Unix milliseconds; none while it lasts until
    /// unmuted.
    pub muted_until: Option<u64>,
    /// Its own level; none to follow its category, or for a server, the
    /// server's default.
    pub level: Option<NotifyLevel>,
    /// The level that applies when `level` is none, as a menu's subtitle
    /// shows it.
    pub inherited: NotifyLevel,
}

/// How a Discord server notifies this account, and its switches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ServerNotifications {
    pub own: Notifications,
    /// @everyone and @here don't call on this account.
    pub suppress_everyone: bool,
    /// Role mentions don't call on this account.
    pub suppress_roles: bool,
    /// See [`ChatServer::hide_muted`].
    pub hide_muted: bool,
    /// Its channel list shows every channel, not only those this account
    /// follows; none where it can't choose, outside a Community server.
    pub show_all: Option<bool>,
    /// Discord's highlights from it are turned off.
    pub suppress_highlights: bool,
    /// Its new scheduled events don't notify.
    pub mute_events: bool,
    /// Its notifications reach this account's phone too.
    pub mobile_push: bool,
}

/// A change to a Discord server's, channel's or category's notification
/// settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationChange {
    Mute(Muting),
    /// Which messages notify; none to follow the category's or the server's.
    Level(Option<NotifyLevel>),
    /// A channel's or category's own level and mute taken off, as
    /// Notification Overrides' X does.
    Clear,
    /// The rest are a server's alone.
    HideMuted(bool),
    SuppressEveryone(bool),
    SuppressRoles(bool),
    SuppressHighlights(bool),
    MuteEvents(bool),
    MobilePush(bool),
}

/// What a Discord channel is: a text or voice channel, or a category. One
/// being made may be a forum, an announcement channel or a stage too;
/// once made, a forum and an announcement channel count as text and a
/// stage as voice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChannelKind {
    #[default]
    Text,
    Voice,
    Category,
    Forum,
    Announcement,
    Stage,
}

/// What a Discord channel's dialog sets: its name, and for a text channel
/// its topic, how many seconds its slowmode makes each person wait between
/// messages, whether it's age-restricted, and after how many minutes of
/// quiet its new threads hide (Discord's Hide After Inactivity), 0 while
/// it has none of its own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChannelSettings {
    pub name: String,
    pub topic: String,
    pub slowmode: u32,
    pub nsfw: bool,
    /// Whether a text channel is an announcement channel; none for a
    /// channel of another kind, such as a forum or a voice channel.
    pub announcement: Option<bool>,
    /// A voice channel's: how many people it takes, 0 for no limit; its
    /// bitrate in bits per second; the voice region it's set to, none for
    /// Automatic; and its camera quality, 1 for Auto or 2 for 720p.
    pub user_limit: u32,
    pub bitrate: u32,
    pub region: Option<String>,
    pub video_quality: u8,
    pub archive_after: u32,
    /// Discord's channel flags, all of them, one marking it a spoiler, one
    /// asking a forum's posts for a tag.
    pub flags: u64,
    /// What a forum chooses for its posts; none for another channel.
    pub forum: Option<ForumDefaults>,
}

/// What a forum's settings choose for its posts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ForumDefaults {
    /// A media channel, always a gallery.
    pub media: bool,
    /// The emoji a post without reactions offers to react with.
    pub reaction: Option<PickedEmoji>,
    /// Its posts sort by when they were made, rather than by their latest
    /// message, and show as a gallery, until the person looking chooses.
    pub by_creation: bool,
    pub gallery: bool,
    /// How many seconds each member waits between messages in a new post;
    /// the channel's own slowmode is between posts.
    pub post_slowmode: u32,
}

/// An emoji picked for a forum: a custom one's id and its name, or a
/// Unicode one as its name; and as it shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PickedEmoji {
    pub id: Option<String>,
    pub name: String,
    pub shown: ShownEmoji,
}

/// A voice region a Discord voice channel may be set to: its id and name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VoiceRegion {
    pub id: String,
    pub name: String,
}

/// The most unread channels the inbox lists, each with its newest unread
/// messages, which Discord is asked for one channel after another.
pub const INBOX_ROOMS: usize = 20;

/// What the inbox's Mentions lists, as Discord's filters choose: mentions
/// through `@everyone` and `@here`, through this account's roles, and
/// those of every server or only of `server`, a Discord server's id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentionFilter {
    pub everyone: bool,
    pub roles: bool,
    pub server: Option<String>,
}

impl Default for MentionFilter {
    /// Discord's: everything, from every server.
    fn default() -> Self {
        Self {
            everyone: true,
            roles: true,
            server: None,
        }
    }
}

/// A message as the inbox lists it, under its channel or conversation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InboxMessage {
    pub id: String,
    /// Its room's id, as the list knows it.
    pub room: String,
    pub author: String,
    pub author_id: String,
    pub avatar: Option<String>,
    /// When it was sent, in Unix milliseconds.
    pub at: u64,
    /// Its text, with its mentions, times and emoji written out as names.
    pub text: String,
    /// Whom and what the text mentions.
    pub mentions: Vec<crate::mention::Mentioned>,
    /// What it is, when it's no text or file: a sticker or a poll.
    pub kind: Option<&'static str>,
    /// Its first picture, and that picture's width and height.
    pub picture: Option<(String, u32, u32)>,
    /// How many files it has besides.
    pub files: usize,
}

/// A message bookmarked with Bookmark Message, as the inbox's Bookmarks
/// lists it, or given a reminder with Remind Me, as its Reminders lists it:
/// Discord keeps them for the account, across its devices.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bookmark {
    /// Its room's id, and its item there.
    pub room: String,
    pub item: String,
    /// When it was bookmarked, in Unix milliseconds.
    pub saved_at: u64,
    /// When its reminder is due, in Unix milliseconds; none for a bookmark.
    pub due_at: Option<u64>,
    /// The message; none once it was deleted, or can't be seen any more.
    pub message: Option<InboxMessage>,
}

/// Something of the inbox's For You, an item of Discord's notification
/// center: a friend request, a stream started, an event, a reaction.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ForYou {
    pub id: String,
    /// What it is, as Discord names it (`friend_request_pending`).
    pub kind: String,
    /// Discord's words for it, in the account's language.
    pub body: String,
    /// What the message it's about says; empty for none.
    pub said: String,
    /// Read, here or on another device.
    pub read: bool,
    /// Whom it's about, by their user id, and their name.
    pub user: Option<String>,
    pub name: String,
    pub picture: Option<String>,
    /// The message it's about, by its room and item.
    pub message: Option<(String, String)>,
    /// Where Discord's own client goes for it, on discord.com.
    pub link: Option<String>,
    /// When it came, in Unix milliseconds.
    pub at: u64,
}

/// Where a click on something of For You goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForYouPlace {
    /// The friend requests and suggestions.
    Requests,
    Message {
        room: String,
        item: String,
    },
    Person(String),
    Link(String),
}

impl ForYou {
    /// Where a click on it goes, if anywhere.
    pub fn place(&self) -> Option<ForYouPlace> {
        let person = || self.user.clone().map(ForYouPlace::Person);
        match self.kind.as_str() {
            "friend_request_pending" | "friend_request_reminder" | "friend_suggestion_created" => {
                return Some(ForYouPlace::Requests);
            }
            "friend_request_accepted" | "game_friend_request_accepted" | "dm_friend_nudge"
                if self.user.is_some() =>
            {
                return person();
            }
            _ => {}
        }
        match (&self.message, &self.link) {
            (Some((room, item)), _) => Some(ForYouPlace::Message {
                room: room.clone(),
                item: item.clone(),
            }),
            (None, Some(link)) => Some(ForYouPlace::Link(link.clone())),
            (None, None) => person(),
        }
    }
}

/// A folder of servers on the rail, as Discord's server list keeps them.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ServerFolder {
    /// Unique across networks, such as `discord-folder:7`.
    pub id: String,
    /// Its name; none when it has none, and the rail names it by its servers.
    pub name: Option<String>,
    /// Its colour as RGB; none for the default.
    pub color: Option<u32>,
}

/// A channel, DM or thread among the Discord account's Favorites, or a
/// category of them, as Discord's settings keep them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Favorite {
    /// Discord's id: the channel's, or the category's own.
    pub id: String,
    pub category: bool,
    /// A category's name; a channel's nickname, empty for none.
    pub name: String,
    /// The category it's in, by Discord's id.
    pub parent: Option<String>,
    /// A category folded.
    pub collapsed: bool,
    /// Discord's type of the channel, kept as its client wrote it.
    pub channel_type: Option<u32>,
}

/// A room's standing from its power levels: Matrix's admin is 100 and moderator 50.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    Admin,
    Moderator,
    Member,
}

/// The server tag a Discord user wears beside their name: a few letters
/// from a server they represent, with that server's badge.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ServerTag {
    pub text: Arc<str>,
    /// The address of the badge's picture; see [`DiscordCommand::Pictures`].
    pub badge: Option<Arc<str>>,
    /// The Discord server it's from, by its guild id, whose card it opens;
    /// none when that isn't known.
    pub guild: Option<NonZeroU64>,
}

/// A nameplate someone equips from Discord's shop: a strip of picture behind
/// their row in a member list or their account card, in a palette's colour.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Nameplate {
    /// The address of its picture; see [`DiscordCommand::Pictures`].
    pub picture: Arc<str>,
    /// The RGB colours its gradient takes from its palette, on a dark theme
    /// and on a light one; none leaves the picture bare.
    pub colors: Option<[u32; 2]>,
}

/// A Discord display name style: how someone's name is drawn, with up to
/// five colours. See `backcord_discord::collectibles::Style` for the ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NameStyle {
    pub font: u8,
    pub effect: u8,
    len: u8,
    colors: [u32; 5],
}

impl NameStyle {
    /// A style with up to five of `colors`.
    pub fn new(font: u8, effect: u8, colors: &[u32]) -> Self {
        let len = colors.len().min(5);
        let mut kept = [0; 5];
        kept[..len].copy_from_slice(&colors[..len]);
        Self {
            font,
            effect,
            len: len as u8,
            colors: kept,
        }
    }

    /// The RGB colours it asks for.
    pub fn colors(&self) -> &[u32] {
        &self.colors[..usize::from(self.len)]
    }
}

#[cfg(feature = "discord")]
impl From<backcord_discord::collectibles::Style> for NameStyle {
    fn from(style: backcord_discord::collectibles::Style) -> Self {
        Self::new(style.font, style.effect, style.colors())
    }
}

#[cfg(feature = "discord")]
impl From<backcord_discord::collectibles::Nameplate> for Nameplate {
    fn from(plate: backcord_discord::collectibles::Nameplate) -> Self {
        Self {
            picture: plate.picture,
            colors: plate.colors,
        }
    }
}

/// One layer of a profile effect: an animated picture laid over a profile
/// card at a place, shown from a time for a duration, and again after a delay
/// when it loops. Times are milliseconds after the card opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectLayer {
    /// The address of its picture; see [`DiscordCommand::Pictures`].
    pub src: String,
    pub x: i32,
    pub y: i32,
    pub start: u32,
    pub duration: u32,
    pub looped: bool,
    pub loop_delay: u32,
}

/// A Discord profile effect, which plays over a profile card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileEffect {
    /// The SKU a profile names it by.
    pub sku: String,
    /// The picture that shows while it doesn't play.
    pub still: Option<String>,
    /// Its layers, the lowest first.
    pub layers: Vec<EffectLayer>,
}

impl ProfileEffect {
    /// The addresses of its pictures.
    pub fn pictures(&self) -> impl Iterator<Item = &str> {
        self.still
            .as_deref()
            .into_iter()
            .chain(self.layers.iter().map(|layer| layer.src.as_str()))
    }
}

/// Whether a picture is a layer of a profile frame,
/// `/collectibles-shop/{sku}/{id}/static`, where a decoration's or
/// nameplate's still is `/collectibles-shop/{sku}/static`.
pub fn is_frame_layer(url: &str) -> bool {
    url.split_once("/collectibles-shop/")
        .is_some_and(|(_, rest)| rest.ends_with("/static") && rest.matches('/').count() == 2)
}

/// The address of a banner's or avatar's moving version: Discord's moving
/// pictures have hashes that start with `a_`. Asked for as an animated
/// WebP, as Discord's client asks, which is a fraction of the GIF's bytes
/// and so comes sooner. The still is the same address without
/// `animated=true`, a WebP as BACKCORD asks for it, or a PNG kept from
/// before; a moving address has no moving version of its own.
pub fn moving_banner(url: &str) -> Option<String> {
    let (start, end) = url
        .split_once(".webp?")
        .or_else(|| url.split_once(".png?"))?;
    let hash = start.rsplit('/').next()?;
    let (query, fragment) = end.split_at(end.find('#').unwrap_or(end.len()));
    let still = !query.split('&').any(|pair| pair.starts_with("animated="));
    (hash.starts_with("a_") && still)
        .then(|| format!("{start}.webp?{query}&animated=true{fragment}"))
}

/// Marks the address of a profile effect's picture, which decodes at the
/// card's size rather than an avatar's.
pub const EFFECT_PICTURE: &str = "#effect";

/// Marks the address of a profile effect's picture as the Shop previews
/// it, at most a couple of hundred pixels tall: it decodes at half the
/// size Discord makes it, rather than a profile card's or a collectible's.
pub const PREVIEW_EFFECT_PICTURE: &str = "#effect-preview";

/// Marks the address of a picture View Icons shows large, which decodes at
/// its own size rather than an avatar's.
pub const VIEW_PICTURE: &str = "#view";

#[cfg(feature = "discord")]
impl From<&backcord_discord::profile_effect::Effect> for ProfileEffect {
    fn from(effect: &backcord_discord::profile_effect::Effect) -> Self {
        Self::marked(effect, EFFECT_PICTURE)
    }
}

#[cfg(feature = "discord")]
impl ProfileEffect {
    /// `effect`, its pictures' addresses marked with `mark`, which says
    /// the size they decode at.
    pub(crate) fn marked(effect: &backcord_discord::profile_effect::Effect, mark: &str) -> Self {
        let marked = |src: &str| format!("{src}{mark}");
        Self {
            sku: effect.sku.clone(),
            still: effect.still.as_deref().map(marked),
            layers: effect
                .layers
                .iter()
                .map(|layer| EffectLayer {
                    src: marked(&layer.src),
                    x: layer.x,
                    y: layer.y,
                    start: layer.start,
                    duration: layer.duration,
                    looped: layer.looped,
                    loop_delay: layer.loop_delay,
                })
                .collect(),
        }
    }
}

/// A person's profile, as their profile card shows it. Matrix gives what the
/// member list knows; Discord adds the rest.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Profile {
    /// Their Discord user id or Matrix ID, as in [`ChatMember::id`].
    pub id: String,
    pub name: String,
    /// Their Discord username or Matrix ID.
    pub handle: String,
    /// The address of their avatar; see [`DiscordCommand::Pictures`].
    pub avatar: Option<String>,
    /// The address of the decoration they wear around it.
    pub decoration: Option<Arc<str>>,
    /// How they draw their name.
    pub style: Option<Arc<NameStyle>>,
    /// The SKU of the profile effect they equip, which
    /// [`Event::ProfileEffect`] describes.
    pub effect: Option<String>,
    /// The layers of the frame around their card, the back ones first; none
    /// without one, or until [`Event::ProfileFrame`] says what it is.
    pub frame: Arc<[ProfileFrameLayer]>,
    /// The two colours of their profile's theme, when they set one.
    pub theme: Option<[u32; 2]>,
    /// Their Discord profile is private: it hides some of what it holds
    /// from those who aren't their friends.
    pub private: bool,
    /// Their Discord account's flags, as the profile sent them.
    pub flags: u64,
    /// The address of their banner, and its colour when there's no picture.
    pub banner: Option<String>,
    pub accent: Option<u32>,
    pub pronouns: String,
    /// Their "About me", as Markdown, its blanks as they wrote them.
    pub bio: String,
    /// The people, channels and times the bio names, by where each is in it.
    pub bio_mentions: Vec<crate::mention::Mentioned>,
    pub presence: Option<Presence>,
    pub activity: Option<String>,
    pub activities: Activities,
    /// Their roles, highest first: Discord roles in this server, or Matrix
    /// room roles above member.
    pub roles: Vec<ProfileRole>,
    /// When they made their Discord account, as a date.
    pub created: Option<String>,
    /// When they joined this server, as a date, and in Unix milliseconds.
    pub joined: Option<String>,
    pub joined_at: Option<u64>,
    /// The server `joined` is of, whose icon shows beside it: its name and
    /// the address of its icon.
    pub server_name: String,
    pub server_icon: Option<String>,
    /// The servers and friends this account shares with them.
    pub servers: Vec<ProfileServer>,
    pub friends: Vec<ProfileFriend>,
    /// The server tag they wear by their name, on Discord.
    pub tag: Option<ServerTag>,
    /// The badges their Discord profile shows, in Discord's order.
    pub badges: Vec<ProfileBadge>,
    /// The custom emoji in their bio, which show as their pictures once
    /// those arrive; the bio names each as `:name:`.
    pub bio_emoji: Vec<CustomEmoji>,
    /// The note this account keeps on them, as the full profile edits it.
    pub note: String,
    /// The accounts on other services their profile shows.
    pub connections: Vec<ProfileConnection>,
    /// The widgets on their Discord board.
    pub widgets: Vec<ProfileWidget>,
    /// Where their Discord wishlist is, if they have one that's said.
    pub wishlist_place: Option<WishlistPlace>,
    /// Their Discord wishlist, as far as it's been asked for.
    pub wishlist: Wishlist,
    /// Their board's games and applications were asked after, and came.
    pub board_asked: bool,
    pub board_named: bool,
    /// What they did lately, once asked for.
    pub recent: Vec<RecentActivity>,
    pub recent_asked: bool,
    /// Discord's answer to it came, even an empty or failed one.
    pub recent_came: bool,
}

/// One picture of a profile frame; see `backcord_discord::profile::FrameLayer`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileFrameLayer {
    pub src: String,
    pub kind: String,
    pub anchor: String,
    pub front: bool,
}

#[cfg(feature = "discord")]
impl From<&backcord_discord::profile::FrameLayer> for ProfileFrameLayer {
    fn from(layer: &backcord_discord::profile::FrameLayer) -> Self {
        Self {
            src: layer.src.clone(),
            kind: layer.kind.clone(),
            anchor: layer.anchor.clone(),
            front: layer.front,
        }
    }
}

/// A past thing on someone's Activity tab.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecentActivity {
    pub title: String,
    pub subtitle: String,
    pub picture: Option<String>,
    pub music: bool,
    /// When it ended, in Unix milliseconds.
    pub at: Option<u64>,
}

/// A widget on a Discord board.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileWidget {
    pub title: String,
    /// The application it shows, whose name is its title once it's asked.
    pub application: Option<String>,
    pub games: Vec<ProfileGame>,
    /// It lists games, rather than something shown only in Discord.
    pub lists_games: bool,
}

/// A game on a widget.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileGame {
    pub id: String,
    pub name: String,
    /// The address of its picture.
    pub icon: Option<String>,
    /// The address of its cover art, tall as a box.
    pub cover: Option<String>,
    /// What they said about it.
    pub comment: Option<String>,
    /// How they play it or feel about it, by Discord's names for the tags
    /// ([`BOARD_TAGS`]).
    pub tags: Vec<String>,
}

/// The tags a game on a board may have, Discord's name for each and its
/// words. A game has one at most of the first [`SKILL_TAGS`], which say how
/// well they play.
pub const BOARD_TAGS: [(&str, &str); 20] = [
    ("noob", "Noob"),
    ("learning_the_ropes", "Learning The Ropes"),
    ("casual", "Casual"),
    ("getting_good", "Getting Good"),
    ("intermediate", "Intermediate"),
    ("expert", "Expert"),
    ("better_than_you", "Better Than You"),
    ("obsessed", "Obsessed"),
    ("love_it", "Love It"),
    ("kind_of_love_it", "Kind of Love it"),
    ("kind_of_hate_it", "Kind of Hate it"),
    ("rage_quitting", "Rage Quitting"),
    ("like_it", "Like It"),
    ("frustrated", "Frustrated"),
    ("too_easy", "Too Easy"),
    ("looking_for_group", "Looking For Group"),
    ("open_to_play", "Open To Play"),
    ("looking_for_tips", "Looking For Tips"),
    ("open_to_teach", "Open To Teach"),
    ("looking_to_discuss", "Looking To Discuss"),
];
pub const SKILL_TAGS: usize = 7;

/// A list of games on a Discord board, in the order Discord's client
/// offers them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BoardList {
    Favorite,
    Current,
    Played,
    WantToPlay,
}

impl BoardList {
    pub const ALL: [Self; 4] = [
        Self::Favorite,
        Self::Current,
        Self::Played,
        Self::WantToPlay,
    ];

    /// Discord's name for it, as the board's body has it.
    pub fn kind(self) -> &'static str {
        match self {
            Self::Favorite => "favorite_games",
            Self::Current => "current_games",
            Self::Played => "played_games",
            Self::WantToPlay => "want_to_play_games",
        }
    }

    /// The title its widget shows, a [`ProfileWidget::title`].
    pub fn title(self) -> &'static str {
        match self {
            Self::Favorite => "Favorite Game",
            Self::Current => "Games in Rotation",
            Self::Played => "Games I Like",
            Self::WantToPlay => "Want to Play",
        }
    }

    /// The most games Discord takes in it.
    pub fn most(self) -> usize {
        match self {
            Self::Favorite => 1,
            Self::Current => 5,
            Self::Played | Self::WantToPlay => 20,
        }
    }

    /// Whether what's said of a game shows with it, as Discord's detailed
    /// lists do.
    pub fn detailed(self) -> bool {
        matches!(self, Self::Favorite | Self::Current)
    }

    /// The list `widget` is; none for one that isn't a list of games.
    pub fn of(widget: &ProfileWidget) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|list| widget.lists_games && widget.title == list.title())
    }
}

/// What a list of games on this account's board is to hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoardChange {
    pub list: BoardList,
    pub games: Vec<ListedGame>,
}

/// A game on such a list: its id, what's said of it and its tags.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListedGame {
    pub id: String,
    pub comment: Option<String>,
    pub tags: Vec<String>,
}

/// One of this account's last avatars.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentAvatar {
    pub id: String,
    /// The address of its picture.
    pub picture: String,
    /// It moves, which takes Nitro to wear.
    pub animated: bool,
    /// Its file and when it was added, as Discord's client noted them.
    pub description: String,
}

/// This account's last avatars, as far as BACKCORD has asked for them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum RecentAvatars {
    #[default]
    Unasked,
    Loading,
    Loaded(Vec<RecentAvatar>),
    Failed(String),
}

/// Someone Discord suggests as a friend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FriendSuggestion {
    /// Their Discord user id.
    pub id: String,
    pub name: String,
    pub username: String,
    /// The address of their avatar.
    pub avatar: String,
    /// How many friends this account shares with them, when Discord says.
    pub mutual_friends: u64,
    /// The name they go by where Discord found them, such as a contact's.
    pub known_as: Option<String>,
}

/// Where a Discord wishlist is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WishlistPlace {
    pub id: String,
    /// Only its owner may see it.
    pub private: bool,
}

/// An item on a Discord wishlist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WishlistItem {
    /// What it is, as the Shop previews it; its price is the catalog's.
    pub product: ShopProduct,
    /// The list says it's owned already.
    pub owned: bool,
}

/// What a Discord collectible is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CollectibleKind {
    Decoration,
    Effect,
    Nameplate,
    Frame,
}

/// A Discord collectible the profile editor offers: one this account owns,
/// which it may wear, or one the shop sells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Collectible {
    pub kind: CollectibleKind,
    /// The SKU it's worn by.
    pub sku: String,
    /// The product the shop sells it as.
    pub product: String,
    pub name: String,
    /// The address of its still picture.
    pub picture: Option<String>,
    /// A frame's layers, which draw it whole.
    pub frame: Vec<ProfileFrameLayer>,
    /// A profile effect's layers, which play it as the Shop previews it,
    /// their pictures marked [`PREVIEW_EFFECT_PICTURE`]: its picture is a
    /// still.
    pub effect: Option<ProfileEffect>,
}

/// One of this account's badges, or one it could earn, as the profile
/// editor arranges them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnBadge {
    pub id: u32,
    pub name: String,
    pub description: String,
    /// What it says of this account, as "10 years, 3 months".
    pub info: String,
    /// The address of its picture.
    pub icon: Option<String>,
    pub owned: bool,
    pub hidden: bool,
    /// Others can still earn it.
    pub earnable: bool,
}

/// This account's badges, as far as BACKCORD has asked for them: every one
/// Discord has, those owned in the order the profile shows them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum OwnBadges {
    #[default]
    Unasked,
    Loading,
    Loaded(Vec<OwnBadge>),
    Failed(String),
}

/// The kind of a field of a Discord server's form for new members.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberFieldKind {
    /// The server's rules, to agree to.
    Rules,
    /// A short answer, up to 150 characters.
    Short,
    /// A paragraph, up to 1000 characters.
    Paragraph,
    /// One of its choices.
    Choice,
    /// That this account's email address is verified: nothing to answer.
    Verification,
    /// One BACKCORD doesn't know.
    Unknown,
}

/// A field of a Discord server's form for new members.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberField {
    pub kind: MemberFieldKind,
    pub label: String,
    pub description: Option<String>,
    pub placeholder: Option<String>,
    pub rules: Vec<String>,
    pub choices: Vec<String>,
    pub required: bool,
}

/// What this account answers to a field of a server's form.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum MemberAnswer {
    #[default]
    Nothing,
    Agreed,
    Text(String),
    Choice(usize),
}

/// A choice of a Discord server's onboarding question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberOption {
    pub id: String,
    pub title: String,
    pub description: Option<String>,
    /// A Unicode emoji, or a custom one's picture.
    pub emoji: Option<String>,
    pub emoji_picture: Option<String>,
    /// The channels picking it adds and the roles it gives, by Discord id.
    pub channels: Vec<String>,
    pub roles: Vec<String>,
}

/// One of a Discord server's onboarding questions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberQuestion {
    pub id: String,
    pub title: String,
    /// Only one choice may be picked.
    pub single: bool,
    pub required: bool,
    /// Its choices are a dropdown list rather than buttons.
    pub dropdown: bool,
    pub options: Vec<MemberOption>,
}

/// What a Discord server asks of this account as a member: its form, while
/// the account still has to fill it in, and its onboarding questions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Membership {
    pub description: Option<String>,
    pub form: Vec<MemberField>,
    pub questions: Vec<MemberQuestion>,
    /// The choices this account picked before.
    pub chosen: Vec<String>,
    /// The channels every new member follows, by Discord id.
    pub defaults: Vec<String>,
}

/// A Discord server DISBOARD lists, for Explore servers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExploreServer {
    /// Its Discord id.
    pub guild: String,
    pub name: String,
    pub icon: Option<String>,
    pub description: String,
    pub tags: Vec<String>,
    /// How many of its members are online, as DISBOARD last counted.
    pub online: Option<u64>,
}

/// The collectibles this account owns and the shop's, as far as BACKCORD
/// has asked for them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Wardrobe {
    #[default]
    Unasked,
    Loading,
    Loaded {
        owned: Vec<Collectible>,
        shop: Vec<Collectible>,
    },
    Failed(String),
}

/// A Discord wishlist, as far as BACKCORD has asked for it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Wishlist {
    /// Nobody opened it yet.
    #[default]
    Unasked,
    /// Discord is being asked.
    Loading,
    Loaded(Vec<WishlistItem>),
    /// Discord won't show it to this account.
    Hidden,
    /// Discord didn't answer or wasn't understood.
    Failed,
}

/// An account on another service on a profile, such as Steam.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileConnection {
    /// The service: `steam`, `twitch`, `github`.
    pub kind: String,
    pub name: String,
    pub verified: bool,
    /// Where the account is, when it can be opened.
    pub url: Option<String>,
    /// When the account was made, as a date, when the service says.
    pub since: Option<String>,
}

/// A badge on a profile, such as HypeSquad Bravery.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileBadge {
    /// Discord's name for it, such as `hypesquad_house_1` or `premium`.
    pub id: String,
    /// What it says on hover.
    pub description: String,
    /// The address of its picture; see [`DiscordCommand::Pictures`].
    pub icon: String,
    /// Where a click on it goes, when it goes anywhere.
    pub link: Option<String>,
    /// What its tooltip shows when it levels up.
    pub level: Option<ProfileBadgeLevel>,
    /// The address of the picture of its level, which names it in
    /// [`DirectoryBadge::simple_icon`].
    pub level_icon: Option<String>,
}

/// A badge as Discord's badge directory shows it, which a click on a
/// profile's badge opens: `GET /users/{id}/badges`, or `GET
/// /users/@me/badges` for this account's own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirectoryBadge {
    pub name: String,
    /// How it's unlocked, in Discord's words.
    pub description: String,
    /// What it says of its owner, such as "Subscriber since 11/19/26".
    pub info: String,
    /// When it was unlocked, in Unix milliseconds.
    pub unlocked_ms: Option<u64>,
    /// The addresses of its small picture, and of the one a profile's badge
    /// names it by.
    pub icon: Option<String>,
    pub simple_icon: Option<String>,
    /// The address of its large picture, an SVG.
    pub picture: Option<String>,
    pub owned: bool,
    /// The key of the tier reached, for one that levels up.
    pub current_tier: Option<String>,
    /// Its tiers, the first first.
    pub tiers: Vec<DirectoryTier>,
}

/// A tier of a badge that levels up, such as Nitro's Bronze.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirectoryTier {
    pub key: String,
    pub name: String,
    pub icon: Option<String>,
    /// What it takes, such as "1 month".
    pub milestone: String,
    pub owned: bool,
}

/// Someone's badges in the directory, or why Discord didn't give them.
pub type BadgesAnswer = Result<Vec<DirectoryBadge>, String>;

/// The level a badge has reached, as its tooltip shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileBadgeLevel {
    /// The kind of badge, above the level's name.
    pub kind: Option<String>,
    /// The level's name.
    pub title: String,
    /// How far along they are.
    pub progress: String,
    /// The address of the large picture of the level.
    pub picture: String,
}

/// A server a profile's person shares with this account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileServer {
    /// As in [`ChatServer::id`].
    pub id: String,
    pub name: String,
    /// The addresses of its icon and banner; see [`DiscordCommand::Pictures`].
    pub icon: Option<String>,
    pub banner: Option<String>,
    /// How many members it has, when known, and channels this account sees.
    pub members: Option<u64>,
    pub channels: usize,
    /// The person's nickname there, when they set one.
    pub nick: Option<String>,
}

/// A friend a profile's person shares with this account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileFriend {
    /// Their Discord user id.
    pub id: String,
    pub name: String,
    /// The address of their avatar; see [`DiscordCommand::Pictures`].
    pub avatar: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileRole {
    /// Its Discord id, empty for a Matrix power level's name.
    pub id: String,
    pub name: String,
    /// Its RGB colour, for a coloured Discord role.
    pub color: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatMember {
    pub id: String,
    /// A Discord application's account, which the list marks APP.
    pub bot: bool,
    /// The display name, or the user ID without one, as on the member's messages.
    pub name: String,
    /// Their Discord username, such as `ann`.
    pub username: Option<String>,
    pub role: Role,
    /// The address of their avatar; see [`DiscordCommand::Pictures`].
    pub avatar: Option<String>,
    /// The address of the decoration they wear around it, and their
    /// nameplate, which a member list draws behind their row.
    pub decoration: Option<Arc<str>>,
    pub nameplate: Option<Nameplate>,
    /// How they draw their name.
    pub style: Option<Arc<NameStyle>>,
    /// The heading Discord lists them under, with its size, such as
    /// `Online — 12`. Matrix members are grouped by `role` instead.
    pub group: Option<String>,
    /// The address of the picture of the role their group is, and of the
    /// highest of their roles that has one, which a member list draws by
    /// the group's heading and by their name.
    pub group_icon: Option<Arc<str>>,
    pub role_icon: Option<Arc<str>>,
    /// Whether they're around; Matrix members have no presence here.
    pub presence: Option<Presence>,
    /// The RGB colour of their name, from their highest coloured Discord role.
    pub color: Option<u32>,
    /// Their custom status, else what they're doing, from Discord, and
    /// what they're doing in full.
    pub activity: Option<String>,
    pub activities: Activities,
    /// Their Discord roles' ids, as far as they're known, shared with what
    /// learned them; empty for Matrix. See [`crate::application::Application::server_roles`].
    pub roles: Arc<[String]>,
    /// When their Discord timeout ends, in Unix milliseconds, while they're
    /// timed out as far as BACKCORD knows.
    pub timed_out_until: Option<u64>,
    /// The server tag they wear by their name, on Discord.
    pub tag: Option<ServerTag>,
    /// Since when they've boosted the Discord server, in Unix milliseconds,
    /// while they do.
    pub boosting_since: Option<u64>,
}

/// Someone to start a DM with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contact {
    /// Their Discord or Matrix user id.
    pub id: String,
    pub name: String,
    /// The address of their avatar; see [`DiscordCommand::Pictures`].
    pub avatar: Option<String>,
    /// Who they are to this account, such as "Discord friend", or their Matrix id.
    pub detail: String,
    pub discord: bool,
}

/// Someone the quick switcher found on Discord: a friend, someone known
/// already, or a member of a server in common.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwitcherPerson {
    /// Their Discord user id.
    pub id: String,
    pub name: String,
    pub username: Option<String>,
    /// The address of their avatar; see [`DiscordCommand::Pictures`].
    pub avatar: Option<String>,
    pub friend: bool,
    /// A server they share with this account, by name.
    pub server: Option<String>,
    /// The server tag they wear beside their name.
    pub tag: Option<ServerTag>,
}

/// A role or group a message can mention, such as a Discord role or @everyone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentionGroup {
    pub name: String,
    /// How a message says it on its network, such as `<@&20>` or `@everyone`.
    pub mention: String,
    /// The RGB colour of the role.
    pub color: Option<u32>,
    /// A channel, which `#` mentions, rather than a role or group.
    pub channel: bool,
    /// A voice channel, which the suggestions mark with a speaker.
    pub voice: bool,
}

/// Whether a Discord member is around, as their status dot shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Presence {
    Online,
    /// Online, and only on a phone.
    Mobile,
    Idle,
    DoNotDisturb,
    Offline,
}

pub struct RoomIndex {
    pub rooms: Vec<ChatRoom>,
    pub servers: Vec<ChatServer>,
}

/// Why a message that was on its way as BACKCORD closed shows as failed:
/// nobody knows whether Discord took it.
pub const UNANSWERED: &str = "BACKCORD closed before Discord answered. It may have been sent.";

/// Where a message is in the SDK's persistent send queue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Delivery {
    #[default]
    Sent,
    Sending,
    /// A connection problem paused the queue; BACKCORD sends it when the connection returns.
    Waiting,
    /// The server refused it; it stays until the user retries or cancels it.
    Failed,
    /// Discord asked to wait (a 429); Send Queue sends it again by itself
    /// then, unless it's cancelled.
    Queued(std::time::SystemTime),
    /// One written before it in its channel is still on its way, with its
    /// files or held back: it goes after it.
    Behind,
}

/// A message this account wrote that Discord doesn't have yet, whether or
/// not its channel shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnsentMessage {
    pub room: String,
    pub item: String,
    /// What it says as a line of text, or its first file's name; empty when
    /// it's encrypted.
    pub body: String,
    pub delivery: Delivery,
    /// It's still there after BACKCORD closes: the next start shows it, and
    /// sends one that waited.
    pub kept: bool,
    /// Its text can go back in the composer.
    pub editable: bool,
    /// The number its sender gave it ([`SendOptions::report`]).
    pub report: Option<u64>,
}

/// Where a message's files are while they go, as Discord's client shows
/// it under the message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UploadStage {
    /// Discord is asked where they go: how many it answered for, of all.
    Processing { prepared: u32, total: u32 },
    /// Their bytes are going: how many hundredths went.
    Uploading { percent: u8 },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reply {
    pub author: String,
    /// The address of the author's avatar, where the network gives one; see
    /// [`DiscordCommand::Pictures`].
    pub avatar: Option<String>,
    pub body: String,
    /// The Discord custom emoji in `body`, which show as pictures once their
    /// pictures arrive.
    pub emoji: Vec<CustomEmoji>,
    /// The original message's item, to jump to it; none when it's gone.
    pub item: Option<String>,
    /// The author's role colour, where the network gives one.
    pub color: Option<u32>,
    /// The author's server tag, which Discord's quote shows after the name.
    pub tag: Option<ServerTag>,
}

/// Who used which Discord app command a message answers, as the line
/// above it says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsedCommand {
    /// Who used it, by name in the conversation, and Matrix-style user id,
    /// which opens their card.
    pub user: String,
    pub sender: String,
    /// The address of their avatar; see [`DiscordCommand::Pictures`].
    pub avatar: Option<String>,
    /// Their role colour, where the network gives one.
    pub color: Option<u32>,
    /// The command as the line names it: `/name sub` for a slash command,
    /// its name for one used from a person's or message's menu.
    pub name: String,
    /// A slash command, which clicking puts in the composer for its picker
    /// to find: its name without the `/` or its subcommands.
    pub slash: Option<String>,
    /// The person a command from their menu was used on, by name.
    pub target: Option<String>,
}

/// A Discord thread a message leads to: the one started from it, or that
/// its notice names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadLink {
    /// The thread's room id, which [`crate::application::Action::Open`] opens.
    pub room: String,
    pub name: String,
    /// Its messages after the first, when BACKCORD knows.
    pub messages: Option<u64>,
    pub archived: bool,
}

/// A Discord thread as a channel's list of its threads shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ListedThread {
    /// Its room id, which [`crate::application::Action::Open`] opens.
    pub room: String,
    pub name: String,
    pub private: bool,
    /// This account is in it.
    pub joined: bool,
    pub archived: bool,
    /// The snowflake of its newest message, else its own: lists order by it.
    pub last: u64,
    /// When it was last active, in Unix milliseconds.
    pub active_ms: u64,
    /// Who started it, as an archived thread's row says.
    pub owner: Option<ThreadPerson>,
    /// Its newest message, as an active thread's row shows it.
    pub recent: Option<RecentMessage>,
    /// How many are in it, as Discord counts them: up to 50.
    pub members: u32,
    /// The avatars of a few of them.
    pub member_avatars: Vec<String>,
    /// A forum post's tags, by id, and whether it's pinned to the top.
    pub tags: Vec<String>,
    pub pinned: bool,
    /// Its messages after the first, as Discord counts them.
    pub replies: u64,
    /// This account opened it, and has messages there to read.
    pub opened: bool,
    pub unread: bool,
    /// When it started, in Unix milliseconds.
    pub created_ms: u64,
}

/// A forum post's first message, as its card shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct PostStarter {
    pub author: ThreadPerson,
    /// Its text on one line, mentions and custom emoji as text, and those
    /// emoji.
    pub text: String,
    pub emoji: Vec<CustomEmoji>,
    /// The reaction most given, and how many gave it.
    pub reaction: Option<(ShownEmoji, u64)>,
    /// The address of its first picture, as a thumbnail, and whether it's a
    /// spoiler.
    pub picture: Option<String>,
    pub spoiler: bool,
    /// What Discord marked that picture as showing.
    pub sensitive: Sensitive,
}

/// Forum posts' first messages, by room id; none where it was deleted.
pub type PostStarters = Vec<(String, Option<PostStarter>)>;

/// An emoji as a forum shows it on a tag or a reaction: a Unicode one's
/// text, or the address of a custom one's picture, with its name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ShownEmoji {
    pub text: String,
    pub picture: Option<String>,
}

/// A tag a Discord forum's posts may take.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ForumTag {
    pub id: String,
    pub name: String,
    pub emoji: Option<ShownEmoji>,
    /// Only those who manage threads may give it.
    pub moderated: bool,
}

/// A forum's tag as Edit Tags changes it: an existing one by its id, or a
/// new one without; its emoji as Discord keeps it, a custom one's id or a
/// Unicode one, and as it shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ForumTagEdit {
    pub id: Option<String>,
    pub name: String,
    pub moderated: bool,
    pub emoji_id: Option<String>,
    pub emoji_name: Option<String>,
    pub shown: Option<ShownEmoji>,
}

/// Someone a thread's row names.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ThreadPerson {
    pub name: String,
    pub avatar: String,
    /// Their role colour, when they have one.
    pub color: Option<u32>,
}

/// A thread's newest message, as its row shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct RecentMessage {
    pub author: ThreadPerson,
    /// Its text on one line, mentions and custom emoji as text, and those
    /// emoji.
    pub text: String,
    pub emoji: Vec<CustomEmoji>,
}

/// A Discord custom emoji, which shows as `text` until its picture arrives.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CustomEmoji {
    /// Its name between colons, such as `:pog:`, as message bodies and
    /// reaction keys show it.
    pub text: String,
    pub id: String,
    pub animated: bool,
    /// Whether this account may use it in the room it is looking at: Nitro
    /// reaches every server's, and animated ones; without it, only the room's
    /// own server's still ones. The emoji picker shows the others greyed, as
    /// Discord's does.
    pub usable: bool,
    /// The address of its picture; see [`DiscordCommand::Pictures`].
    pub picture: String,
}

/// A message a search found, and the room it's in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SearchHit {
    pub room: String,
    pub message: ChatMessage,
    /// A thread it's in that isn't listed, as Discord sent it with the
    /// results: its name, and its channel's room id.
    pub thread: Option<(String, Option<String>)>,
}

/// The order a search's results come in, as its Sort menu offers them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchSort {
    #[default]
    Newest,
    Oldest,
    Relevant,
}

/// What a search came to.
#[derive(Clone, Debug, PartialEq)]
pub enum Searched {
    /// A page of the messages found, and how many in all, which may grow
    /// while Discord is still `indexing_older` messages; `words` are what
    /// Discord was asked to find, without the filters.
    Page {
        total: u32,
        hits: Vec<SearchHit>,
        words: String,
        indexing_older: bool,
    },
    /// Discord is indexing what's searched: it'll be asked `again`, or it
    /// was asked as often as its client asks.
    Indexing { again: bool },
}

/// A Discord channel's topic, as its header shows it: Markdown with
/// mentions by name, as a message's body is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Topic {
    pub body: String,
    pub mentions: Vec<crate::mention::Mentioned>,
    pub emoji: Vec<CustomEmoji>,
}

/// The size custom emoji pictures are downloaded at: enough for text's emoji on
/// a doubled display, and for a message of nothing but emoji.
pub const EMOJI_PICTURE_SIZE: u32 = 64;
/// The size one is asked for at where a message shows it large on a sharp
/// display.
pub const LARGE_EMOJI_PICTURE_SIZE: u32 = 128;

/// A server's custom emoji that this account may use where it's writing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmojiSet {
    /// The server, by its server id.
    pub id: String,
    pub server: String,
    /// The address of the server's icon; see [`ChatServer::icon`].
    pub icon: Option<String>,
    pub emoji: Vec<CustomEmoji>,
}

/// `text` with each `:name:` of a usable custom emoji, outside code and links,
/// in Discord's form, `<:name:id>`. The first emoji of a name wins.
pub fn wire_emoji(text: &str, usable: &[CustomEmoji]) -> String {
    crate::emoji::replaced(text, |name| {
        let emoji = usable
            .iter()
            .find(|emoji| emoji.text[1..emoji.text.len() - 1] == *name)?;
        (name.len() >= 2).then(|| crate::emoji::tag(emoji))
    })
}

/// `text` with each custom emoji in Discord's form, `<:name:id>` or
/// `<a:name:id>`, as its `:name:`, and those emoji, for
/// [`wire_emoji`] to give back.
pub fn named_emoji(text: &str) -> (String, Vec<CustomEmoji>) {
    let mut out = String::with_capacity(text.len());
    let mut emoji: Vec<CustomEmoji> = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let inner = rest[1..].split_once('>').map(|(inner, _)| inner);
        let parsed = inner.and_then(|inner| {
            let (animated, inner) = match inner.strip_prefix("a:") {
                Some(inner) => (true, inner),
                None => (false, inner.strip_prefix(':')?),
            };
            let (name, id) = inner.split_once(':')?;
            let named = name.len() >= 2
                && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                && !id.is_empty()
                && id.bytes().all(|b| b.is_ascii_digit());
            named.then_some((animated, name, id, inner.len() + 1 + usize::from(animated)))
        });
        let Some((animated, name, id, len)) = parsed else {
            out.push('<');
            rest = &rest[1..];
            continue;
        };
        let _ = write!(out, ":{name}:");
        if !emoji.iter().any(|known| known.id == id) {
            emoji.push(CustomEmoji {
                usable: true,
                text: format!(":{name}:"),
                id: id.to_owned(),
                animated,
                picture: String::new(),
            });
        }
        rest = &rest[len + 2..];
    }
    out.push_str(rest);
    (out, emoji)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reaction {
    pub key: String,
    /// How many gave it as an ordinary reaction.
    pub count: usize,
    pub mine: bool,
    /// How many gave it as a super reaction (Discord's burst), which shows
    /// as a chip of its own with a glow.
    pub burst: usize,
    /// This account gave it as a super reaction.
    pub burst_mine: bool,
    /// The colours that glow, as `0xRRGGBB`; empty for Discord's default.
    pub burst_colors: Vec<u32>,
}

/// What stands before a reaction's key where its super reactions are meant
/// (the people listed, a tooltip): no emoji starts with it.
const SUPER: &str = "super\0";

/// The key of the super reactions with `key`, as [`Command::Reactors`]
/// and the Reactions window tell them from the ordinary ones.
pub fn super_key(key: &str) -> String {
    format!("{SUPER}{key}")
}

/// The reaction whose super reactions `key` means, if it does.
pub fn super_of(key: &str) -> Option<&str> {
    key.strip_prefix(SUPER)
}

/// Someone who reacted to a message, as a list of them shows them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reactor {
    /// Their user id.
    pub id: String,
    /// Their name where the message is.
    pub name: String,
    /// Their username, or Matrix id; empty when it's their name.
    pub username: String,
    /// Their avatar's address; empty for none.
    pub avatar: String,
    /// It's this account.
    pub me: bool,
}

/// A decoded, size-limited preview. BACKCORD never hands undecoded media to the UI.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// The picture, or an animation's first frame.
    pub rgba: Pixels,
    /// What moves; none for a still.
    pub animation: Option<Animation>,
}

/// A picture's RGBA pixels. Once the UI has said how to make its own buffers
/// ([`set_pixel_buffers`]), they're made in one, which it shows without a
/// copy; until then, and without a UI, they're a plain vector.
pub struct Pixels {
    buffer: Box<dyn PixelBuffer>,
    /// Counts them while they live ([`crate::held`]); none for no picture's.
    _held: Option<crate::held::Held>,
}

/// Memory a picture's RGBA pixels live in.
pub trait PixelBuffer: std::any::Any + Send + Sync {
    fn bytes(&self) -> &[u8];
}

impl PixelBuffer for Vec<u8> {
    fn bytes(&self) -> &[u8] {
        self
    }
}

/// Makes `rgba`, a `width` by `height` picture's pixels, a buffer: it's given
/// them to change where they are rather than in a copy.
pub type MakePixels = fn(u32, u32, Vec<u8>) -> Box<dyn PixelBuffer>;

static MAKE_PIXELS: std::sync::OnceLock<MakePixels> = std::sync::OnceLock::new();

/// Makes every picture's pixels with `make` from now on.
pub fn set_pixel_buffers(make: MakePixels) {
    let _ = MAKE_PIXELS.set(make);
}

impl Pixels {
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Self {
        let buffer = match MAKE_PIXELS.get() {
            Some(make) => make(width, height, rgba),
            None => Box::new(rgba),
        };
        let held = Some(crate::held::PICTURES.hold(buffer.bytes().len()));
        Self {
            buffer,
            _held: held,
        }
    }

    /// The buffer the pixels are in, when it's a `T`.
    pub fn buffer<T: PixelBuffer>(&self) -> Option<&T> {
        (self.buffer.as_ref() as &dyn std::any::Any).downcast_ref()
    }
}

impl Default for Pixels {
    fn default() -> Self {
        Self {
            buffer: Box::new(Vec::new()),
            _held: None,
        }
    }
}

impl std::ops::Deref for Pixels {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        self.buffer.bytes()
    }
}

impl std::fmt::Debug for Pixels {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "Pixels({} bytes)", self.len())
    }
}

impl PartialEq for Pixels {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl Eq for Pixels {}

/// An animation, kept as its file and decoded a frame at a time as it shows:
/// decoded whole, a few seconds of a GIF take tens of megabytes.
#[derive(Debug, PartialEq, Eq)]
pub struct Animation {
    /// How long each frame shows, in milliseconds.
    pub delays: Vec<u32>,
    /// How many times its file says it plays, before holding its last frame;
    /// 0 for ever.
    pub plays: u32,
    file: AnimationFile,
    format: AnimationFormat,
}

/// Where an animation's file is: in memory, or on disk, where BACKCORD keeps
/// the pictures it downloaded, and where it takes no memory.
#[derive(Debug, PartialEq, Eq)]
enum AnimationFile {
    Memory(Arc<[u8]>),
    Disk(PathBuf),
    /// As Discord's cache keeps it, perhaps encrypted, and the address it's
    /// kept for: a larger one of the same picture kept since takes its
    /// place there, and serves as well.
    #[cfg(feature = "discord")]
    Kept(backcord_discord::cache::KeptPicture, Box<str>),
}

impl AnimationFile {
    /// `data`, or `kept` when that's its file.
    fn of(data: &[u8], kept: Option<&std::path::Path>) -> Self {
        kept.map_or_else(
            || Self::Memory(Arc::from(data)),
            |file| Self::Disk(file.to_owned()),
        )
    }

    fn open(&self) -> Option<AnimationReader> {
        match self {
            Self::Memory(data) => Some(AnimationReader::Memory(std::io::Cursor::new(data.clone()))),
            Self::Disk(path) => std::fs::File::open(path)
                .inspect_err(|error| tracing::debug!(%error, "could not read an animation"))
                .ok()
                .map(|file| AnimationReader::Disk(std::io::BufReader::new(file))),
            #[cfg(feature = "discord")]
            Self::Kept(kept, url) => kept
                .open()
                .or_else(|error| {
                    backcord_discord::cache::kept_picture(url)
                        .ok_or(error)
                        .and_then(|kept| kept.open())
                })
                .inspect_err(|error| tracing::debug!(%error, "could not read an animation"))
                .ok()
                .map(|file| AnimationReader::Kept(std::io::BufReader::new(file))),
        }
    }

    /// Whether its file went from Discord's cache since, cleared say.
    fn gone(&self) -> bool {
        match self {
            Self::Memory(_) | Self::Disk(_) => false,
            #[cfg(feature = "discord")]
            Self::Kept(kept, url) => {
                kept.length().is_none() && backcord_discord::cache::kept_picture(url).is_none()
            }
        }
    }
}

/// An animation's file, read from the start.
pub(crate) enum AnimationReader {
    Memory(std::io::Cursor<Arc<[u8]>>),
    Disk(std::io::BufReader<std::fs::File>),
    #[cfg(feature = "discord")]
    Kept(std::io::BufReader<backcord_discord::cache::KeptReader>),
}

impl std::io::Read for AnimationReader {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Memory(reader) => reader.read(buffer),
            Self::Disk(reader) => reader.read(buffer),
            #[cfg(feature = "discord")]
            Self::Kept(reader) => reader.read(buffer),
        }
    }
}

impl std::io::BufRead for AnimationReader {
    fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
        match self {
            Self::Memory(reader) => reader.fill_buf(),
            Self::Disk(reader) => reader.fill_buf(),
            #[cfg(feature = "discord")]
            Self::Kept(reader) => reader.fill_buf(),
        }
    }

    fn consume(&mut self, amount: usize) {
        match self {
            Self::Memory(reader) => reader.consume(amount),
            Self::Disk(reader) => reader.consume(amount),
            #[cfg(feature = "discord")]
            Self::Kept(reader) => reader.consume(amount),
        }
    }
}

impl std::io::Seek for AnimationReader {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        match self {
            Self::Memory(reader) => reader.seek(to),
            Self::Disk(reader) => reader.seek(to),
            #[cfg(feature = "discord")]
            Self::Kept(reader) => reader.seek(to),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AnimationFormat {
    Gif,
    Png,
    WebP,
    #[cfg(feature = "discord")]
    Video,
    #[cfg(feature = "discord")]
    Lottie,
}

impl Picture {
    /// An animation's frames from the first, as RGBA at the picture's size,
    /// each decoded as it's taken; none for a still.
    pub fn frames(&self) -> Box<dyn Iterator<Item = Vec<u8>>> {
        let Some(animation) = &self.animation else {
            return Box::new(std::iter::empty());
        };
        let (width, height) = (self.width, self.height);
        let Some(file) = animation.file.open() else {
            return Box::new(std::iter::empty());
        };
        let frames: Box<dyn Iterator<Item = Vec<u8>>> = match animation.format {
            #[cfg(feature = "discord")]
            AnimationFormat::Lottie => {
                let frames = match file {
                    // The JSON held already, rather than a copy of it.
                    AnimationReader::Memory(data) => {
                        crate::lottie::Frames::new(data.get_ref(), width, height)
                    }
                    file => {
                        use std::io::Read;
                        let mut data = Vec::new();
                        file.take(crate::lottie::MAX_BYTES as u64 + 1)
                            .read_to_end(&mut data)
                            .ok()
                            .and_then(|_| crate::lottie::Frames::new(&data, width, height))
                    }
                };
                match frames {
                    Some(frames) => Box::new(frames),
                    None => Box::new(std::iter::empty()),
                }
            }
            #[cfg(feature = "discord")]
            AnimationFormat::Video => crate::video::frames(file, width, height),
            format => match image_frames(file, format) {
                Some((_, frames)) => Box::new(
                    frames
                        .map_while(Result::ok)
                        .map(move |frame| shrink(frame.into_buffer(), width, height)),
                ),
                None => Box::new(std::iter::empty()),
            },
        };
        Box::new(frames.take(animation.delays.len()))
    }

    /// The bytes it takes in memory: its pixels, and an animation's file
    /// where that isn't on the disk, which can be a hundred times as much.
    pub fn bytes(&self) -> usize {
        let file = match &self.animation {
            Some(Animation {
                file: AnimationFile::Memory(data),
                ..
            }) => data.len(),
            _ => 0,
        };
        self.rgba.len() + file
    }

    /// Whether it can no longer play, as its file went: downloaded again,
    /// it does.
    pub fn stuck(&self) -> bool {
        self.animation
            .as_ref()
            .is_some_and(|animation| animation.file.gone())
    }

    /// Reads an animation's frames from `kept` from now on, rather than
    /// keeping its bytes in memory: `kept` is the picture at `url` it was
    /// decoded from, kept on disk. One of another size isn't, and is left
    /// alone.
    #[cfg(feature = "discord")]
    pub fn read_from(&mut self, kept: backcord_discord::cache::KeptPicture, url: &str) {
        let Some(animation) = &mut self.animation else {
            return;
        };
        let AnimationFile::Memory(data) = &animation.file else {
            return;
        };
        if kept.length() == Some(data.len() as u64) {
            animation.file = AnimationFile::Kept(kept, url.into());
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Attachment {
    pub name: String,
    pub size: Option<u64>,
    pub image: bool,
    /// The full image's width and height, when the sender said.
    pub dimensions: Option<(u32, u32)>,
    pub preview: Option<Arc<Picture>>,
    /// The preview could not be downloaded or decoded; the file can still be saved.
    pub preview_failed: bool,
    /// A tiny blurred copy of the picture ([`crate::thumbhash`]), to show
    /// while the preview comes, and a still's copy is made; none when none
    /// was sent, or it isn't in view.
    pub placeholder: Option<Arc<Picture>>,
    /// The size its preview shows at, when the sender's sizes say: the
    /// preview itself may have more pixels.
    pub shown_size: Option<(u32, u32)>,
    pub placement: Placement,
    /// Marked as a spoiler: its picture is covered until clicked.
    pub spoiler: bool,
    /// What Discord marked it as showing, which the account's content
    /// filters cover; see `AppState::redaction`.
    pub sensitive: Sensitive,
    /// A video that plays in place of its picture, which is its poster:
    /// [`Command::PlayVideo`].
    pub video: bool,
    /// A GIF that can be a favourite: a linked one, or an attached `.gif`.
    pub gif: Option<Gif>,
    /// Its address on the web, which Copy Link and Open Link give, and from
    /// which [`Command::CopyAttachment`] copies its picture. Only Discord's
    /// attachments have one.
    pub url: Option<Arc<str>>,
    /// Its alt text, which a screen reader reads in place of the picture.
    pub description: Option<String>,
}

impl Attachment {
    /// Favorite Media: a picture or video as a favourite GIF, which Discord
    /// keeps whatever it shows; its own GIF when it has one.
    pub fn as_gif(&self) -> Option<Gif> {
        if let Some(gif) = &self.gif {
            return Some(gif.clone());
        }
        if !(self.image || self.video) {
            return None;
        }
        let url = self.url.as_deref()?.to_owned();
        let (width, height) = self.dimensions.unwrap_or((0, 0));
        Some(Gif {
            src: url.clone(),
            gif_src: url.clone(),
            url,
            width,
            height,
            ..Gif::default()
        })
    }
}

/// What [`Command::Video`] tells the video playing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VideoCommand {
    /// Play, from the start once it ended.
    Play,
    Pause,
    /// Move to this many milliseconds in.
    Seek(u64),
    /// Draw it to fit this many pixels, as when the window grows.
    Size {
        width: u32,
        height: u32,
    },
    Mute(bool),
    /// Play it this loud, from 0 to 1 as the slider stands, unmuted; 0
    /// mutes it, keeping the level it had.
    Volume(f32),
    /// Play it this many times as fast.
    Speed(f32),
    Stop,
}

/// The video playing in the conversation view.
#[derive(Clone, Debug)]
pub struct Video {
    pub room: String,
    pub item: String,
    /// Its attachment's index in the item's attachments.
    pub index: usize,
    /// Its pictures, while it plays.
    pub frames: Option<Arc<crate::frames::Frames>>,
    /// How long it plays, once the file says.
    pub duration_ms: Option<u64>,
    /// Its pictures' full width and height, once its file opens.
    pub size: Option<(u32, u32)>,
    /// Until its file opens.
    pub loading: bool,
    pub playing: bool,
    /// It played to its end.
    pub ended: bool,
    /// It has sound that plays.
    pub sound: bool,
    pub muted: bool,
    /// How loud it plays unmuted, from 0 to 1 as the slider stands.
    pub volume: f32,
    /// How many times as fast it plays.
    pub speed: f32,
    /// Why it stopped, for the person: a title, and on the line under it
    /// why, when that's known.
    pub error: Option<String>,
}

/// A voice message's recording as its sender's client described it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VoiceMessage {
    /// How long it plays, in milliseconds.
    pub duration_ms: u64,
    /// How loud it is along its length, from 0 to 255.
    pub waveform: Arc<[u8]>,
}

/// The largest text file whose card previews it: up to this many bytes
/// are downloaded, and the preview keeps the first [`FILE_PREVIEW_KEPT`].
pub const FILE_PREVIEW_LIMIT: u64 = 512 * 1024;
pub const FILE_PREVIEW_KEPT: usize = FILE_PREVIEW_LIMIT as usize;

/// Split Large Files: `path` cut in parts of at most `part` bytes, named
/// as 7-Zip joins them (`name.001`, `name.002`…), written in a fresh
/// folder under `folder`; their paths. At most [`MAX_FILES`] parts.
pub fn split_file(
    path: &std::path::Path,
    part: u64,
    folder: &std::path::Path,
) -> Result<Vec<PathBuf>, String> {
    use std::io::{Read as _, Write as _};
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());
    let failed = |_: std::io::Error| format!("BACKCORD couldn't split {name}.");
    let size = std::fs::metadata(path).map_err(failed)?.len();
    let part = part.max(1);
    let parts = size.div_ceil(part).max(1);
    if parts > MAX_FILES as u64 {
        return Err(format!(
            "{name} would need {parts} parts; a message carries up to {MAX_FILES} files."
        ));
    }
    let folder = folder.join(format!("{:x}", crate::clock::now_ms()));
    std::fs::create_dir_all(&folder).map_err(failed)?;
    let mut input = std::fs::File::open(path).map_err(failed)?;
    let mut written = Vec::new();
    let mut buffer = vec![0; 1024 * 1024];
    for number in 1..=parts {
        let out = folder.join(format!("{name}.{number:03}"));
        let mut output = std::fs::File::create(&out).map_err(failed)?;
        let mut left = part;
        while left > 0 {
            let want = usize::try_from(left.min(buffer.len() as u64)).unwrap_or(buffer.len());
            let read = input.read(&mut buffer[..want]).map_err(failed)?;
            if read == 0 {
                break;
            }
            output.write_all(&buffer[..read]).map_err(failed)?;
            left -= read as u64;
        }
        written.push(out);
    }
    Ok(written)
}

/// The largest ZIP whose card lists what's in it, with ZIP Preview on.
pub const ZIP_PREVIEW_LIMIT: u64 = 64 * 1024 * 1024;

/// How large a file's card downloads it, at most, to preview it: a text
/// file, or a ZIP with ZIP Preview on; none for others.
pub fn preview_limit(name: &str) -> Option<u64> {
    if is_text_file(name) {
        Some(FILE_PREVIEW_LIMIT)
    } else if is_zip_file(name) && crate::extras::zip_preview() {
        Some(ZIP_PREVIEW_LIMIT)
    } else if is_pdf_file(name) && crate::extras::pdf_preview() {
        Some(PDF_PREVIEW_LIMIT)
    } else if crate::office::is_office_file(name) && crate::extras::office_preview() {
        Some(crate::office::OFFICE_PREVIEW_LIMIT)
    } else if crate::image_extras::is_odd_image(name) {
        Some(crate::image_extras::ODD_IMAGE_LIMIT)
    } else {
        None
    }
}

/// The largest PDF whose card shows its first pages, with PDF Preview on.
pub const PDF_PREVIEW_LIMIT: u64 = 32 * 1024 * 1024;
/// How many pages PDF Preview draws, and how wide.
pub const PDF_PREVIEW_PAGES: usize = 3;
const PDF_PAGE_WIDTH: f32 = 640.0;

/// A PDF, by its name's extension.
pub fn is_pdf_file(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("pdf"))
}

/// A PDF's first pages drawn on white, [`PDF_PAGE_WIDTH`] across, and how
/// many pages it has; none when it doesn't read (or is encrypted).
pub fn pdf_pages(bytes: Vec<u8>) -> Option<(Vec<Picture>, usize)> {
    use hayro::hayro_syntax::Pdf;
    let pdf = Pdf::new(bytes).ok()?;
    let pages = pdf.pages();
    let cache = hayro::RenderCache::new();
    let interpreter = hayro::hayro_interpret::InterpreterSettings::default();
    let settings = hayro::RenderSettings::default();
    let mut drawn = Vec::new();
    for page in pages.iter().take(PDF_PREVIEW_PAGES) {
        let (width, height) = page.render_dimensions();
        if width <= 0.0 || height <= 0.0 {
            continue;
        }
        let scale = (PDF_PAGE_WIDTH / width).min(4000.0 / height).min(4.0);
        let pixmap = hayro::render(
            page,
            &cache,
            &interpreter,
            &settings,
            &hayro::PixmapSettings {
                x_scale: scale,
                y_scale: scale,
                bg_color: hayro::vello_cpu::color::palette::css::WHITE,
            },
        );
        let (w, h) = (u32::from(pixmap.width()), u32::from(pixmap.height()));
        if w == 0 || h == 0 {
            // A page that doesn't draw ends the preview; the pages before
            // it still show.
            break;
        }
        // The pixmap keeps premultiplied colour; pictures hold straight alpha.
        let mut rgba = pixmap.data_as_u8_slice().to_vec();
        unpremultiply(&mut rgba);
        drawn.push(Picture {
            width: w,
            height: h,
            rgba: Pixels::new(w, h, rgba),
            animation: None,
        });
    }
    (!drawn.is_empty()).then(|| (drawn, pages.len()))
}

/// A ZIP archive, by its name's extension.
pub fn is_zip_file(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("zip"))
}

/// What a ZIP holds, as its preview lists it: a line of how many files and
/// how large, then each file's size and path, the first 500; whether it
/// was cut. Nothing is unpacked. None when it isn't a ZIP that reads.
pub fn zip_listing(bytes: &[u8]) -> Option<(String, bool)> {
    const MOST: usize = 500;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
    let mut lines = Vec::new();
    let (mut files, mut total, mut locked) = (0usize, 0u64, false);
    for index in 0..archive.len() {
        let Ok(entry) = archive.by_index_raw(index) else {
            continue;
        };
        if entry.is_dir() {
            continue;
        }
        files += 1;
        total = total.saturating_add(entry.size());
        locked |= entry.encrypted();
        if lines.len() < MOST {
            let mark = if entry.encrypted() { " 🔒" } else { "" };
            lines.push(format!(
                "{:>10}  {}{mark}",
                file_size(entry.size()),
                entry.name().unwrap_or_default()
            ));
        }
    }
    let mut text = format!(
        "{files} file · {}{}\n\n",
        file_size(total),
        if locked { " · 🔒" } else { "" }
    );
    text.push_str(&lines.join("\n"));
    Some((text, files > MOST))
}

/// A text or code file, by its name's extension, whose card can show its
/// first lines, as Discord's client previews them.
pub fn is_text_file(name: &str) -> bool {
    let extension = name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase());
    matches!(
        extension.as_deref(),
        Some(
            "txt"
                | "md"
                | "log"
                | "json"
                | "toml"
                | "yaml"
                | "yml"
                | "xml"
                | "csv"
                | "ini"
                | "cfg"
                | "conf"
                | "rs"
                | "py"
                | "js"
                | "mjs"
                | "ts"
                | "tsx"
                | "jsx"
                | "c"
                | "h"
                | "cpp"
                | "hpp"
                | "cc"
                | "cs"
                | "java"
                | "kt"
                | "go"
                | "rb"
                | "php"
                | "sh"
                | "bash"
                | "zsh"
                | "ps1"
                | "bat"
                | "lua"
                | "luau"
                | "sql"
                | "html"
                | "css"
                | "scss"
                | "diff"
                | "patch"
                | "swift"
                | "dart"
                | "zig"
                | "nix"
                | "gradle"
                | "vue"
                | "svelte"
                | "env"
                | "gitignore"
        )
    )
}

/// The start of a downloaded text file as its preview keeps it: at most
/// [`FILE_PREVIEW_KEPT`] bytes, cut at a character, and whether it was
/// cut. One that isn't text has none.
pub fn file_preview_text(bytes: &[u8]) -> Option<(String, bool)> {
    let cut = bytes.len() > FILE_PREVIEW_KEPT;
    let mut kept = &bytes[..bytes.len().min(FILE_PREVIEW_KEPT)];
    // A character cut in two at the end goes.
    let text = loop {
        match std::str::from_utf8(kept) {
            Ok(text) => break text,
            Err(error)
                if cut && kept.len() - error.valid_up_to() < 4 && error.error_len().is_none() =>
            {
                kept = &kept[..error.valid_up_to()];
            }
            Err(_) => return None,
        }
    };
    (!text.contains('\0')).then(|| (text.to_owned(), cut))
}

/// A file that plays as sound, by its name's extension: its card plays it
/// in place, as a voice message's does.
pub fn is_audio_file(name: &str) -> bool {
    let extension = name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase());
    matches!(
        extension.as_deref(),
        Some("mp3" | "ogg" | "oga" | "opus" | "wav" | "flac" | "m4a" | "aac")
    )
}

/// The voice message or sound file playing, or paused, in the conversation
/// view.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VoicePlayback {
    pub room: String,
    pub item: String,
    /// Which of the message's attachments: a voice message's recording is
    /// its first; a sound file sent can be any.
    pub index: usize,
    /// How long it plays, in milliseconds, once its file opened.
    pub duration_ms: Option<u64>,
    /// Until its file downloads.
    pub loading: bool,
    pub playing: bool,
    /// How far it has played, in milliseconds.
    pub position_ms: u64,
    /// Why it stopped, for the person.
    pub error: Option<String>,
}

/// How fast and loud voice messages play, as the person last chose while
/// BACKCORD runs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoiceTuning {
    /// 1, 1.5 or 2 times as fast, at the same pitch.
    pub speed: f32,
    /// From 0 to 1 as the slider stands, kept while muted.
    pub volume: f32,
    pub muted: bool,
}

impl Default for VoiceTuning {
    fn default() -> Self {
        Self {
            speed: 1.0,
            volume: 1.0,
            muted: false,
        }
    }
}

/// Where an attachment's picture shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Placement {
    /// With the message's files and images.
    #[default]
    Message,
    /// Large, in the message's embed at this index.
    Embed(usize),
    /// Small, beside the text of the embed at this index.
    Thumbnail(usize),
    /// On its own, without a frame: a Discord sticker.
    Sticker,
    /// In the Discord component row with this slot: [`CardRow::Media`], or
    /// beside a section's text, [`Beside::Thumbnail`].
    Component(usize),
}

/// A Discord link preview or bot card. Empty texts are left out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Embed {
    /// The RGB colour of the bar down its side.
    pub color: Option<u32>,
    /// The site, such as "YouTube".
    pub provider: String,
    /// Where the site's and the author's names lead, when anywhere.
    pub provider_url: String,
    pub author: String,
    pub author_url: String,
    /// The address of the picture beside the author's name.
    pub author_icon: Option<String>,
    pub title: String,
    /// The channels and times `title` names, as `description_mentions`.
    pub title_mentions: Vec<crate::mention::Mentioned>,
    /// Where the title leads.
    pub url: String,
    /// Markdown.
    pub description: String,
    /// What `description` mentions, as a message's `mentions` do: each a
    /// link, a channel's opening it.
    pub description_mentions: Vec<crate::mention::Mentioned>,
    pub fields: Vec<EmbedField>,
    pub footer: String,
    /// When it says it is from, in Unix seconds, shown after the footer.
    pub timestamp: Option<u64>,
    /// The address of the picture before the footer.
    pub footer_icon: Option<String>,
    /// Its large picture is a video's poster, which opens `url`.
    pub video: bool,
    /// Every address it names, as the site gave them: Block embeds from
    /// unknown sites reads them (`hardening::hidden_embed`).
    pub sources: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmbedField {
    pub name: String,
    /// The channels and times `name` names.
    pub name_mentions: Vec<crate::mention::Mentioned>,
    /// Markdown.
    pub value: String,
    /// What `value` mentions.
    pub value_mentions: Vec<crate::mention::Mentioned>,
    /// Shares a row with the inline fields beside it.
    pub inline: bool,
}

/// A Discord message's container of components, or a run of components
/// outside one, which shows without a frame.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Card {
    pub framed: bool,
    /// The RGB colour of a container's accent bar.
    pub color: Option<u32>,
    pub rows: Vec<CardRow>,
    /// All of it hides under one cover until clicked.
    pub spoiler: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CardRow {
    /// Markdown with what it mentions, as a message's `mentions`, and what
    /// a section shows beside it.
    Text {
        text: String,
        mentions: Vec<crate::mention::Mentioned>,
        beside: Option<Beside>,
    },
    /// The attachments placed [`Placement::Component`] with this slot: a
    /// gallery's pictures, or a file.
    Media(usize),
    /// A gap, and with `divider` a line across it.
    Separator {
        divider: bool,
        large: bool,
    },
    Buttons(Vec<CardButton>),
    /// A menu, by what it shows before it's opened.
    Select {
        text: String,
        disabled: bool,
        kind: u64,
        custom_id: String,
        options: Vec<CardOption>,
        defaults: Vec<String>,
        channel_types: Vec<u64>,
        min_values: u64,
        max_values: u64,
    },
    /// What someone did, from the Activity feed, by the name they show as.
    Activity(Box<CardActivity>),
    /// The account's year in Discord, from Checkpoint, its top emoji's
    /// markup written as text.
    Checkpoint(Box<backcord_discord::components::Checkpoint>),
    /// Components of a kind BACKCORD can't show.
    Unknown,
}

/// A content inventory entry on a message: who, by the name they show as,
/// what they did and to what, with its picture beside.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardActivity {
    pub author: String,
    pub kind: backcord_discord::activity_feed::Kind,
    pub title: String,
    pub live: bool,
    pub hours: Option<u32>,
    pub tracks: Option<u32>,
    /// The picture placed [`Placement::Component`] with this slot.
    pub thumbnail: Option<usize>,
}

/// What a section shows beside its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Beside {
    /// The picture placed [`Placement::Component`] with this slot.
    Thumbnail(usize),
    Button(CardButton),
}

/// An app's button. Only a link's does anything in BACKCORD: the others
/// would ask the app, which BACKCORD can't yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardButton {
    /// Shown before its label: the emoji itself, or a custom one by
    /// `:name:`, whose picture the message's `emoji` has.
    pub emoji: Option<String>,
    pub label: String,
    pub style: ButtonStyle,
    /// Where a link button leads.
    pub url: Option<String>,
    /// What its app knows it by, when using it asks the app.
    pub custom_id: Option<String>,
    /// What a premium button offers in its app's store.
    pub sku_id: Option<String>,
    pub disabled: bool,
}

/// An option of a select menu in an app's message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardOption {
    pub label: String,
    pub value: String,
    pub description: Option<String>,
    pub default: bool,
    /// Shown before its label: the emoji itself, or a custom one by
    /// `:name:`.
    pub emoji: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonStyle {
    Primary,
    Secondary,
    Success,
    Danger,
    Link,
    Premium,
}

/// A forward's original: who wrote it, once Discord says; where it is,
/// when that's a place this account knows; and when it was written.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ForwardedFrom {
    pub author: Option<String>,
    pub place: Option<String>,
    pub time: String,
    /// Discord's link to it, where this account knows its channel.
    pub link: Option<String>,
}

/// Whether a message came encrypted (Encrypted Messages), and whether its
/// chat's password opened it; a locked one's body is empty.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sealed {
    #[default]
    No,
    Opened,
    Locked,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatMessage {
    /// Stable row key across the local echo and its remote event.
    pub id: String,
    /// Link Scams, in Settings › Security: the listed scam domains its
    /// links go to; none while it's off.
    pub scam_links: Vec<String>,
    /// Encrypted Messages, in Settings › Security: whether it came
    /// encrypted, and opened with its chat's password.
    pub sealed: Sealed,
    /// The timeline item that actions apply to: `e:` event ID or `t:` transaction ID.
    pub item: String,
    /// The Discord app that owns interactive components, when one is known.
    pub application_id: Option<String>,
    /// The Discord interaction it answers, by its id.
    pub interaction: Option<String>,
    /// The command whose answer it is, which shows above it as Discord's
    /// "{user} used /{name}", when it doesn't quote a message instead.
    pub used: Option<UsedCommand>,
    pub flags: u64,
    pub author: String,
    /// The author's Matrix user ID, which tells apart people sharing a display name.
    pub sender: String,
    /// Its text hides what's between `||` until clicked, as Discord's does.
    pub spoilers: bool,
    /// The address of the author's avatar; see [`DiscordCommand::Pictures`].
    pub avatar: Option<String>,
    /// The address of the decoration the author wears around it, and how
    /// they draw their name.
    pub decoration: Option<Arc<str>>,
    pub style: Option<Arc<NameStyle>>,
    /// The RGB colour of the author's name, from their highest coloured
    /// Discord role.
    pub color: Option<u32>,
    /// That role's gradient's second colour, and a holographic one's third.
    pub gradient: Option<(u32, Option<u32>)>,
    /// The author is a Discord bot or webhook.
    pub bot: bool,
    /// An app Discord verified, whose tag has a tick.
    pub verified_bot: bool,
    /// The server tag the author wears by their name, on Discord.
    pub tag: Option<ServerTag>,
    /// Forwarded on Discord: its body, files and embeds are the original's.
    pub forwarded: bool,
    /// Where a forward came from, as far as BACKCORD knows.
    pub forwarded_from: Option<ForwardedFrom>,
    /// How many of `attachments`, from the first, are the message's own
    /// files, which its author's edit may take off; none on Matrix.
    pub own_files: usize,
    /// The author joined the server in the last week, which Discord marks
    /// by their name as a new member.
    pub new_member: bool,
    pub body: String,
    /// The body is Markdown source whose sender also sent formatting.
    pub formatted: bool,
    pub time: String,
    /// Seconds since the Unix epoch; zero when unknown.
    pub timestamp: u64,
    pub own: bool,
    pub edited: bool,
    /// When it was last edited, in seconds since the Unix epoch; zero when
    /// it wasn't, or nobody says.
    pub edited_at: u64,
    pub deleted: bool,
    /// Message Logger: what it said before each edit, oldest first, as
    /// Markdown like `body`.
    pub history: Vec<String>,
    /// From someone this account blocked: it shows collapsed until asked for.
    pub blocked: bool,
    /// Mentions this account or a group it's in, other than as a reply to
    /// its message. The timeline highlights it.
    pub mentions_me: bool,
    /// Replies to this account's message, which the timeline highlights
    /// while it's new; see [`Self::highlighted`].
    pub replies_to_me: bool,
    pub delivery: Delivery,
    /// How far its files went, while a Discord message of one's own sends
    /// them.
    pub upload: Option<UploadStage>,
    /// Why it wasn't sent, as Discord said, while [`Delivery::Failed`].
    pub refused: Option<String>,
    pub reply: Option<Reply>,
    pub reactions: Vec<Reaction>,
    /// Files and images, in the order the sender attached them, then the
    /// pictures of `embeds`. Matrix messages carry at most one.
    pub attachments: Vec<Attachment>,
    pub embeds: Vec<Embed>,
    /// A Discord app's buttons and menus, or for a message made of
    /// components, all it shows.
    pub cards: Vec<Card>,
    /// Who and what the body mentions, which it links to.
    pub mentions: Vec<crate::mention::Mentioned>,
    /// The Discord custom emoji its body and reactions show.
    pub emoji: Vec<CustomEmoji>,
    pub can_reply: bool,
    pub can_edit: bool,
    pub can_delete: bool,
    pub can_react: bool,
    /// A sent message whose content can be sent again to another conversation.
    pub can_forward: bool,
    /// Among its conversation's pinned messages.
    pub pinned: bool,
    /// This account may pin it, or unpin it: [`Command::Pin`].
    pub can_pin: bool,
    /// A message of a Discord announcement channel, not published yet,
    /// that this account may publish: [`DiscordCommand::Publish`].
    pub can_publish: bool,
    /// The Discord thread it started, or that it tells of.
    pub thread: Option<ThreadLink>,
    /// The Discord poll it asks.
    pub poll: Option<Poll>,
    /// A Discord voice message's recording, its first attachment, which
    /// plays in place of a file card: [`Command::PlayVoiceMessage`].
    pub voice: Option<VoiceMessage>,
    /// What it tells of, when it's a notice in place of a message, such as
    /// Discord's that someone pinned one; its body says it after its
    /// author's name.
    pub notice: Option<Notice>,
    /// The Discord Activity it tells of, by the id its `activity_instance`
    /// gives, which its card shows while it runs in the conversation
    /// ([`VoiceActivity::named`]).
    pub activity: Option<String>,
    /// The Discord Rich Presence invite it carries, which its card shows.
    pub game_invite: Option<Arc<GameInvite>>,
    /// The Discord soundboard sounds it carries, each a button that plays
    /// it; their tags stay in `body`, for an edit to keep.
    pub sounds: Vec<MessageSound>,
}

/// A soundboard sound in a message.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MessageSound {
    pub id: String,
    /// Empty when the message says no more than its id.
    pub name: String,
    /// How loud it plays, from 0 to 100, as whoever added it chose.
    pub volume: u8,
    /// Its Unicode emoji, or its custom emoji's picture.
    pub emoji: Option<String>,
    pub picture: Option<String>,
}

/// How joining a Rich Presence invite's game went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameJoin {
    /// The game running here has its join secret.
    Joined,
    /// Its sender no longer plays it.
    Ended,
    /// No game of its application runs here, ready to be joined.
    NotRunning,
}

/// A Discord message's Rich Presence invite, as its card shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameInvite {
    /// Asking to be invited (type 5), rather than inviting (type 1).
    pub request: bool,
    /// Who sent it, and where: the Discord user, channel and message.
    pub user: String,
    pub channel: String,
    pub message: String,
    /// The game's application, and its name.
    pub application: String,
    pub name: String,
    /// This account sent it.
    pub own: bool,
    /// Inviting to listen along on Spotify (type 3), which names no game:
    /// `application` is empty and `name` is "Spotify".
    pub listen: bool,
}

/// How a Listen Along went, as the linked Spotify answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListenAlong {
    /// Spotify plays their song, at their place.
    Playing,
    /// It already plays here.
    Already,
    /// Only a Premium account can be played from elsewhere.
    Premium,
    /// None of the account's Spotify players is open.
    NoDevice,
    /// Spotify refused.
    Refused,
    /// No Spotify is linked, or it didn't answer.
    NoSpotify,
    /// They aren't listening any more.
    Ended,
    /// They're this account.
    Yourself,
}

/// A notice in place of a message, as Discord's client marks it: with an
/// icon, its author's name, and what it tells of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub kind: NoticeKind,
    /// What follows the author's name, such as "joined the server.", in
    /// English. `{}` in it stands for the person it names
    /// (`NoticeKind::Added`, `NoticeKind::Removed`), or else for its author,
    /// whose name then doesn't lead; a notice of the server's own
    /// ([`NoticeKind::authorless`]) has no author's name.
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    /// Its author pinned a message, by item, which it links to.
    Pinned(Option<String>),
    Joined,
    ThreadStarted,
    Call,
    /// A call this account wasn't in.
    MissedCall,
    PollResult,
    /// A closed poll and how it went, which a card under it shows.
    PollClosed(Arc<PollClosed>),
    /// Its author added someone, by user id and name, to the group or thread.
    Added {
        user: String,
        name: String,
    },
    /// Its author removed someone from the group or thread.
    Removed {
        user: String,
        name: String,
    },
    Left,
    Renamed,
    IconChanged,
    Boosted,
    /// An announcement channel was followed into this one.
    Followed,
    DiscoveryRemoved,
    DiscoveryRelisted,
    DiscoveryWarning,
    AutoMod,
    /// A role subscription joined or renewed.
    Subscribed,
    /// A Stage started or ended, or its topic changed.
    Stage,
    Speaker,
    RaisedHand,
    /// The server's security actions turned on or off.
    Security,
    Raid,
    FalseAlarm,
    Purchased,
    Upgraded,
    /// Discord's reminder to invite people to a new server.
    InviteReminder,
    /// The message a thread was started from is gone.
    StarterMissing,
    /// An application to join a server was approved, rejected or withdrawn.
    JoinRequest,
    /// AutoMod's word of a raid, or of its activity alerts.
    Incident,
    /// Its author resolved a report to the moderators by timing out,
    /// kicking or banning someone, by user id and name.
    Report {
        user: String,
        name: String,
    },
    /// Its author resolved a report in another way.
    ReportClosed,
    VoiceHangout,
    FriendAccepted,
}

/// How a closed poll went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PollClosed {
    /// The poll's message, by item, which the notice leads to.
    pub poll: Option<String>,
    pub question: String,
    /// Every vote cast.
    pub total: usize,
    /// None without votes, or when several answers had the most.
    pub winner: Option<PollWinner>,
    /// Several answers had the most votes.
    pub tied: bool,
}

/// The answer a poll closed with the most votes for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PollWinner {
    pub text: String,
    /// Its emoji, as [`PollAnswer::emoji`].
    pub emoji: Option<String>,
    pub votes: usize,
    /// Its share of the votes, in hundredths.
    pub percent: Option<u64>,
}

impl NoticeKind {
    /// A notice of the server's own, read without its author's name.
    pub fn authorless(&self) -> bool {
        matches!(
            self,
            Self::DiscoveryRemoved
                | Self::DiscoveryRelisted
                | Self::DiscoveryWarning
                | Self::InviteReminder
                | Self::StarterMissing
                | Self::JoinRequest
                | Self::Incident
        )
    }
}

/// A Discord poll as a message shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Poll {
    pub question: String,
    pub answers: Vec<PollAnswer>,
    /// When it closes, in seconds since the Unix epoch.
    pub expiry: Option<u64>,
    /// It takes votes no more: Discord counted them for the last time.
    pub finalized: bool,
    /// One may pick several answers.
    pub multiselect: bool,
    /// This account may close it now: its author.
    pub can_end: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PollAnswer {
    pub id: u64,
    pub text: String,
    /// Its emoji, as a reaction's key: the emoji itself, or `:name:` for a
    /// custom one, among the message's [`ChatMessage::emoji`].
    pub emoji: Option<String>,
    pub votes: usize,
    pub mine: bool,
}

/// A Discord poll to post.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewPoll {
    pub question: String,
    pub answers: Vec<NewPollAnswer>,
    /// How long it takes votes, in hours.
    pub hours: u32,
    pub multiselect: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewPollAnswer {
    pub text: String,
    /// The emoji itself, or a custom one's `name:id`, as a reaction takes it.
    pub emoji: Option<String>,
}

impl Poll {
    /// Whether it takes votes no more at `now`, in seconds since the Unix epoch.
    pub fn closed(&self, now: u64) -> bool {
        self.finalized || self.expiry.is_some_and(|expiry| expiry <= now)
    }

    /// This account voted.
    pub fn voted(&self) -> bool {
        self.answers.iter().any(|answer| answer.mine)
    }
}

impl ChatMessage {
    /// Whether the timeline highlights it: a mention always, as Discord's
    /// client does, and a reply to this account's message while it's `new`.
    pub fn highlighted(&self, new: bool) -> bool {
        self.mentions_me || (self.replies_to_me && new)
    }

    /// Its text without what its spoilers hide, for a quote of it.
    pub fn quoted(&self) -> std::borrow::Cow<'_, str> {
        let body = self.naming_sounds(&self.body);
        if self.spoilers {
            crate::spoiler::hide(&body).into()
        } else {
            body
        }
    }

    /// Its text to copy or to show as it is: its sounds, the channels it
    /// links and its times by what they read as, with no tag and no
    /// backslash of BACKCORD's own.
    pub fn as_text(&self) -> String {
        let body = crate::mention::plain(&self.body, &self.mentions);
        self.naming_sounds(&body).into_owned()
    }

    /// Its text `body` with its sounds' names in place of their tags.
    #[cfg(feature = "discord")]
    fn naming_sounds<'a>(&self, body: &'a str) -> std::borrow::Cow<'a, str> {
        if self.sounds.is_empty() {
            return body.into();
        }
        backcord_discord::message::naming_sounds(body, |id| {
            let sound = self.sounds.iter().find(|sound| sound.id == id)?;
            Some(sound.name.clone())
        })
    }

    /// Only Discord's messages carry sounds.
    #[cfg(not(feature = "discord"))]
    #[allow(
        clippy::unused_self,
        reason = "only Discord's build reads the message's sounds"
    )]
    fn naming_sounds<'a>(&self, body: &'a str) -> std::borrow::Cow<'a, str> {
        body.into()
    }

    /// Its first line as plain text ([`plain_snippet`]), its spoilers
    /// hidden: what a dialog about it quotes.
    pub fn snippet(&self) -> String {
        plain_snippet(&self.quoted())
    }

    /// Custom emoji shown by this message's body, reactions and reply quote.
    pub fn all_emoji(&self) -> impl Iterator<Item = &CustomEmoji> {
        self.emoji
            .iter()
            .chain(self.reply.iter().flat_map(|reply| &reply.emoji))
    }
}

/// Where a timeline's new messages start: the index of the first after
/// `seen`, the message last read when it opened or its newest then. A
/// Discord message is after it by its snowflake, which holds even when
/// `seen` isn't loaded, and a Matrix one by its place. It's past the end
/// while `seen` isn't known, or the timeline doesn't have it.
pub fn first_new(messages: &[Arc<ChatMessage>], seen: Option<&str>) -> usize {
    let Some(seen) = seen else {
        return messages.len();
    };
    match crate::discord::item_order(seen) {
        Some(seen) => messages.iter().position(|message| {
            crate::discord::item_order(&message.item).is_some_and(|order| order > seen)
        }),
        None => messages
            .iter()
            .position(|message| message.item == seen)
            .map(|at| at + 1),
    }
    .unwrap_or(messages.len())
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

/// How a message goes, besides what it says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SendOptions {
    /// A reply that doesn't notify the person it replies to.
    pub quiet_reply: bool,
    /// A message that notifies nobody, as Discord's `@silent` sends it.
    pub silent: bool,
    /// Read aloud to those viewing the channel, as Discord's `/tts` sends
    /// it.
    pub tts: bool,
    /// Held back until then, with Send Queue: written during a slowmode,
    /// it goes when the slowmode ends.
    pub not_before: Option<std::time::SystemTime>,
    /// Discord's alone: how it ended is told, under this number, as
    /// [`Event::SendEnded`]. [`Event::SendResult`] comes before Discord
    /// answers.
    pub report: Option<u64>,
    /// Discord's alone: this account's message it takes the place of, by
    /// its id, deleted once Discord took this one.
    pub replaces: Option<u64>,
    /// A GIF picked: its public link goes as it is where Encrypted Messages
    /// encrypts what's written, or it would show as no GIF.
    pub gif: bool,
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
    /// Play the voice message playing as fast and loud as this says.
    TuneVoiceMessage(VoiceTuning),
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
    Recover(String),
    RefreshTrust,
    RetrySync,
    Logout,
}

/// A GIF Discord's picker found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gif {
    /// The provider's id, which a pick is reported by.
    pub id: Option<String>,
    /// Its page, which a message sends and favourites are kept by.
    pub url: String,
    /// Its picture.
    pub src: String,
    /// The same picture as a `.gif`.
    pub gif_src: String,
    pub width: u32,
    pub height: u32,
}

/// A trending search term in the GIF picker, with a GIF of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GifCategory {
    pub name: String,
    pub src: String,
}

/// A sticker the sticker picker offers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sticker {
    pub id: String,
    pub name: String,
    /// Discord's `format_type`: 1 PNG, 2 APNG, 3 Lottie, 4 GIF.
    pub format: u64,
    /// Its picture's address, at the size the picker's tiles show it.
    pub picture: String,
    /// This account may use it where it is looking: another server's sticker
    /// or Discord's own needs Nitro, which the picker marks with a lock.
    pub usable: bool,
}

/// Stickers the picker lists under one heading: a server's own, or one of
/// Discord's default packs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StickerCollection {
    /// The pack's id, or a server's for its own stickers.
    pub id: String,
    pub name: String,
    pub stickers: Vec<Sticker>,
}

/// How often a Discord server or channel was used: in all, and when lately,
/// in Unix milliseconds, oldest first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlaceUses {
    pub total: u32,
    pub recent: Vec<u64>,
}

/// The Discord account's favourite emoji and the emoji it uses, as all its
/// clients share them: each a custom emoji's id or a Unicode emoji's Discord
/// name, such as `skull_crossbones`; `None` for one not known, or in an update,
/// not changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiscordEmojis {
    /// In the order the account favourited them.
    pub favorites: Option<Vec<String>>,
    pub used: Option<Vec<(String, PlaceUses)>>,
    /// Those it reacts with, which its clients count apart.
    pub reactions: Option<Vec<(String, PlaceUses)>>,
}

/// A favourite GIF, as Discord's settings keep it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FavoriteGif {
    /// Its page, by which it's kept.
    pub url: String,
    /// The picture shown for it.
    pub src: String,
    /// The picture is a video rather than an image.
    pub video: bool,
    pub width: u32,
    pub height: u32,
    /// When it was added: one more than the newest before it.
    pub order: u32,
}

impl FavoriteGif {
    /// `gif` as a favourite after those `kept`, as Discord's client adds
    /// one: a video keeps its `.gif` instead, which every client shows.
    pub fn of(gif: &Gif, kept: &[Self]) -> Self {
        let video_src = gif.src.ends_with(".mp4") || gif.src.ends_with(".webm");
        let src = if video_src && !gif.gif_src.is_empty() && gif.gif_src != gif.src {
            gif.gif_src.clone()
        } else {
            gif.src.clone()
        };
        let image = [".webp", ".avif", ".gif"]
            .iter()
            .any(|extension| src.ends_with(extension));
        Self {
            url: gif.url.clone(),
            video: !image && video_src,
            src,
            width: gif.width,
            height: gif.height,
            order: kept.iter().map(|kept| kept.order).max().unwrap_or(0) + 1,
        }
    }
}

/// What an invite to a Discord server shows before joining by it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvitePreview {
    pub code: String,
    /// The server, by its server id, its name and the address of its icon.
    pub server: String,
    pub name: String,
    pub icon: Option<String>,
    /// The channel joining lands in, by its room id, its name, Discord's
    /// type of it, which joining names, and whether it's a voice channel.
    pub room: String,
    pub channel: String,
    pub channel_type: u64,
    pub voice: bool,
    /// How many members the server has, and how many are online, when
    /// Discord counts them.
    pub members: Option<u64>,
    pub online: Option<u64>,
    /// Better Invites: when it runs out, in Unix milliseconds, for one
    /// that does, and the name of who made it, when Discord says.
    pub expires: Option<u64>,
    pub inviter: Option<String>,
    /// What the server says of itself, the address of its invite
    /// background (or its banner), and whether Discord verified it.
    pub description: Option<String>,
    pub background: Option<String>,
    pub verified: bool,
}

/// What the card of a Discord server's emoji shows of it beyond the name and
/// icon BACKCORD already has, as `GET /guilds/{guild.id}/preview` answers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerPreview {
    /// How many of its members are online, when Discord counts them.
    pub online: Option<u64>,
    /// Discover lists it, as the features it lists say.
    pub discoverable: bool,
}

/// What a server tag's card shows of the server it's from, as `GET
/// /guilds/{guild.id}/profile` answers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TagServer {
    pub name: String,
    /// The address of its icon, when it has one.
    pub icon: Option<String>,
    /// What it says of itself; empty without it.
    pub description: String,
    /// How many members it has, and how many are online, when Discord
    /// counts them.
    pub members: Option<u64>,
    pub online: Option<u64>,
    /// When it was made, from its id, in Unix milliseconds.
    pub created_ms: u64,
}

/// What Discord answered for a server tag's card: the server's profile, none
/// for a server that shows it only to its members, or why it failed.
pub type TagServerAnswer = Result<Option<TagServer>, String>;

/// A Discord server joined by an invite.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JoinedServer {
    /// The server, by its server id, and the channel the invite lands in,
    /// by its room id.
    pub server: String,
    pub room: String,
    /// Whether the server asks new members to fill in its form, such as
    /// accepting its rules, before they may talk.
    pub form: bool,
}

/// What a Discord server's scheduled event shows from its link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventPreview {
    /// The event and its server, by their Discord ids.
    pub event: String,
    pub guild: String,
    pub name: String,
    /// What the event says about itself, when it says anything.
    pub description: Option<String>,
    /// When it starts and ends, in Unix seconds.
    pub starts_at: u64,
    pub ends_at: Option<u64>,
    /// The channel it happens in, by its room id, or where it happens
    /// when it happens somewhere else.
    pub room: Option<String>,
    pub location: Option<String>,
    /// Who made the event, when Discord says, and how many people are
    /// interested, when it counts them.
    pub creator: Option<String>,
    pub interested_count: Option<u64>,
    /// The event is going on now, or has ended or was canceled.
    pub active: bool,
    pub over: bool,
    /// This account is interested in the event.
    pub interested: bool,
}

impl EventPreview {
    /// Marks this account interested or not, and counts it.
    pub fn set_interested(&mut self, interested: bool) {
        if self.interested == interested {
            return;
        }
        self.interested = interested;
        if let Some(count) = self.interested_count.as_mut() {
            *count = if interested {
                count.saturating_add(1)
            } else {
                count.saturating_sub(1)
            };
        }
    }
}

/// What a server's Events dialog asks of Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventsCommand {
    /// The server's scheduled and active events, with their counts and
    /// this account's interest, into the server's [`ServerEvent`]s.
    /// [`EventsAnswer::Loaded`] follows.
    Load {
        guild: String,
    },
    /// Who is interested in an event. [`EventsAnswer::Users`] follows.
    Users {
        guild: String,
        event: String,
    },
    /// Make an event, or change the one `event` names.
    /// [`EventsAnswer::Changed`] follows, as for the rest.
    Save {
        guild: String,
        event: Option<String>,
        draft: Box<EventDraft>,
    },
    /// Start (2), end (3) or cancel (4) an event.
    Status {
        guild: String,
        event: String,
        status: u8,
    },
    Delete {
        guild: String,
        event: String,
    },
    /// Answer for a recurring event, step by step: for its series or the
    /// occurrence it shows. [`EventsAnswer::Rsvp`] follows.
    Rsvp {
        guild: String,
        event: String,
        steps: Vec<RsvpStep>,
    },
    /// Change or skip the occurrence of a recurring event that would start
    /// at `original` (Unix seconds), or put it back as the series has it
    /// (none). [`EventsAnswer::Changed`] follows.
    Occurrence {
        guild: String,
        event: String,
        original: i64,
        change: Option<OccurrenceChange>,
    },
}

/// What becomes of one occurrence: skipped, or moved to `start` and `end`
/// (Unix seconds).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OccurrenceChange {
    pub canceled: bool,
    pub start: Option<i64>,
    pub end: Option<i64>,
}

/// One answer an RSVP picker sends, as Discord's client sends it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RsvpStep {
    /// Interested in the whole series, or no longer.
    Series(bool),
    /// For one occurrence, by its id: interested in it, not interested in
    /// it, or no answer of its own (none).
    Occurrence { id: String, answer: Option<bool> },
}

/// What the event form makes or changes an event into.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EventDraft {
    /// 1 a stage channel, 2 a voice channel, 3 somewhere else.
    pub kind: u8,
    /// The channel, by its Discord id, or where it is.
    pub channel: Option<String>,
    pub location: Option<String>,
    pub name: String,
    pub description: String,
    /// When it starts and ends, in Unix seconds.
    pub start: i64,
    pub end: Option<i64>,
    /// A picture file to make its cover; none keeps the one it has.
    pub cover: Option<String>,
    /// How it repeats, from its start's day on this computer's calendar.
    pub repeat: EventRepeat,
    /// An edit leaves the repeat rule Discord has as it is.
    pub keep_repeat: bool,
}

/// What Discord answered an [`EventsCommand`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventsAnswer {
    Loaded {
        guild: String,
        result: Result<(), String>,
    },
    Users {
        event: String,
        result: Result<Vec<EventPerson>, String>,
    },
    /// An event made, changed or deleted, by the id it had; none for one
    /// made.
    Changed {
        guild: String,
        event: Option<String>,
        result: Result<(), String>,
    },
    /// The RSVP picker's answer went, or why it didn't.
    Rsvp {
        event: String,
        result: Result<(), String>,
    },
}

/// Someone interested in an event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventPerson {
    pub id: String,
    pub name: String,
    pub avatar: String,
}

/// What making a server asks of Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NewServerCommand {
    /// Look a template up by its code. [`NewServerAnswer::Template`]
    /// follows.
    Template { code: String },
    /// Make a server named `name`, with the picture file `icon`, from
    /// nothing or from the template `template` names.
    /// [`NewServerAnswer::Created`] follows.
    Create {
        name: String,
        icon: Option<String>,
        template: Option<String>,
    },
}

/// What Discord answered a [`NewServerCommand`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NewServerAnswer {
    Template {
        code: String,
        result: Result<TemplatePreview, String>,
    },
    /// The new server's Discord id.
    Created { result: Result<String, String> },
}

/// A server template, as its preview shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TemplatePreview {
    pub code: String,
    pub name: String,
    pub description: Option<String>,
    pub usage_count: u64,
    /// Its channels in order, each with its type (4 a category, 2 voice)
    /// and name, and its roles' names.
    pub channels: Vec<(u8, String)>,
    pub roles: Vec<String>,
}

/// What a Discord gift, such as Nitro, shows before it is redeemed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GiftPreview {
    /// What the gift grants, such as "Nitro", and the name of the
    /// subscription plan it grants, when it is one.
    pub name: String,
    pub plan: Option<String>,
    /// Who made the gift, by the name Discord shows for them, when it
    /// says.
    pub gifter: Option<String>,
    /// This account has redeemed the gift already.
    pub redeemed: bool,
    /// Every use of the gift has been redeemed, by anyone.
    pub spent: bool,
    /// Only Discord can redeem the gift: it needs a payment source, or
    /// it's from a promotion. BACKCORD offers its link in the browser.
    pub in_discord: bool,
}

impl GiftPreview {
    /// Whether this account may still redeem the gift here.
    pub fn redeemable(&self) -> bool {
        !self.redeemed && !self.spent && !self.in_discord
    }
}

/// A server an application could be added to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OAuthGuild {
    /// The server, by its Discord id, its name and its icon's address.
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    /// This account may add applications to the server.
    pub can_add: bool,
}

/// What authorizing a Discord application from its link shows first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OAuthPreview {
    /// The link's query, which names the dialog the preview is for.
    /// Authorizing reads the link again, so it sends what this shows.
    pub query: String,
    /// The application, what it says about itself, and its icon.
    pub name: String,
    pub about: Option<String>,
    pub icon: Option<String>,
    /// The bot the link would add, when it adds one.
    pub bot: Option<String>,
    /// What each scope it asks for lets it do, in the words of Discord's
    /// authorization page, and a bot's permissions in the server.
    pub wants: Vec<&'static str>,
    pub permissions: Option<u64>,
    /// It asks to control the person's Discord client (the `rpc` scope).
    pub controls_client: bool,
    /// This account authorized it for these scopes before.
    pub authorized: bool,
    /// Where Discord sends the person afterwards, for a sign-in flow.
    pub redirect: Option<String>,
    /// It installs to a server, whose picking the link may lock to
    /// `wanted_guild`; the servers it could go to.
    pub guild_install: bool,
    pub guild_locked: bool,
    pub wanted_guild: Option<String>,
    pub guilds: Vec<OAuthGuild>,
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

/// A Discord account whose login BACKCORD keeps, to switch to.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SavedAccount {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
}

/// An account Discord signed out of this device, as the sign-in screen
/// offers it: Discord's own shows it to sign in to again, its email
/// address or phone number already typed.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SignedOutAccount {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
    /// Its email address or phone number, when Discord gave it.
    pub sign_in_name: Option<String>,
    /// How many accounts to switch to the saved list has before it.
    pub before: usize,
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
    /// the message last read there; [`Event::Inbox`] follows.
    Inbox {
        mentions: bool,
        rooms: Vec<(String, Option<String>)>,
        filter: MentionFilter,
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
    /// [`Event::Error`].
    JoinThread {
        room: String,
        join: bool,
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
    /// them dropped; jobs asked for while one runs wait their turn.
    /// [`Event::PacedProgress`] follows each step, [`Event::PacedDone`]
    /// the end.
    Paced {
        kind: PacedKind,
        steps: Vec<PacedStep>,
    },
    /// Stop the paced jobs, the one going on and those waiting.
    StopPaced,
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
    /// JSON, which [`Event::ChannelExtrasRead`] brings back under `key`.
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
    /// A Discord wishlist by its id; [`Event::Wishlist`] follows.
    Wishlist {
        id: String,
    },
    /// The collectibles this account owns and the shop's;
    /// [`Event::Wardrobe`] follows.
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

/// What Emoji asks of Discord. Each is followed by the server's emoji
/// again, as Discord's client fetches them after GUILD_EMOJIS_UPDATE.
#[derive(Clone, Debug)]
pub enum EmojiAction {
    Reload,
    /// A new emoji: its name and its picture, read for it.
    Upload {
        name: String,
        picture: PickedPicture,
        /// How Emoji Studio cuts a moving picture, whose frames are cut as
        /// it's sent.
        framing: crate::emoji_studio::Framing,
    },
    Rename {
        id: String,
        name: String,
    },
    Delete(String),
}

/// What Stickers asks of Discord; each is followed by the stickers again.
#[derive(Clone, Debug)]
pub enum StickerAction {
    /// A new sticker: what the form says, and its file, read for it.
    Upload {
        form: StickerForm,
        file: PickedPicture,
    },
    Edit {
        id: String,
        form: StickerForm,
    },
    Delete(String),
}

/// A sticker's name, related emoji, as a Unicode emoji or a custom emoji's
/// id, and description, which may be empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StickerForm {
    pub name: String,
    pub tags: String,
    pub description: String,
}

/// Which members Members asks Discord for: those named like `text`, in an
/// order, Discord's `sort`, 0 for its own, after a member's join time in
/// Unix milliseconds and user id, `limit` at most, 0 for Discord's chunk of
/// 250.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MembersQuery {
    pub text: String,
    pub sort: u8,
    pub after: Option<(u64, String)>,
    pub limit: usize,
    /// Members' filters, as Discord's client sends them with the search.
    pub filter: Box<MembersFilter>,
}

/// Members' filters, as Discord's client puts them in its search's
/// `and_query` and `or_query`: the roles members hold (all of them), when
/// they joined the server or Discord, how they joined, and Discord's
/// safety signals (any of them). Times are Unix milliseconds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MembersFilter {
    pub roles: Vec<String>,
    /// Joined the server at this time or later.
    pub joined_since: Option<u64>,
    /// Joined Discord at this time or later.
    pub created_since: Option<u64>,
    /// Discord's `join_source_type`s.
    pub join_methods: Vec<u8>,
    pub signals: Vec<MemberSignal>,
    /// When the search was made, from which a timeout or unusual DMs
    /// still count.
    pub now: u64,
}

impl MembersFilter {
    pub fn is_empty(&self) -> bool {
        self.roles.is_empty()
            && self.joined_since.is_none()
            && self.created_since.is_none()
            && self.join_methods.is_empty()
            && self.signals.is_empty()
    }
}

/// One of Discord's safety signals on a member, which Members filters by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MemberSignal {
    UnusualDms,
    TimedOut,
    Spammer,
    Quarantined,
}

/// What Members does to the members selected, all at once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BulkAction {
    /// Ban them with Discord's bulk ban, deleting what they wrote in the
    /// last `delete_seconds`.
    Ban {
        delete_seconds: u32,
        reason: String,
    },
    Kick {
        reason: String,
    },
    /// Time them out until then, in Unix milliseconds.
    Timeout {
        until_ms: u64,
        reason: String,
    },
    RemoveTimeout,
    /// Give them these roles and take these away.
    Roles {
        add: Vec<String>,
        remove: Vec<String>,
    },
}

/// What Select by List found: the members, and each entry it didn't
/// match, in Discord's words ("bob (no member found)").
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemberLookup {
    pub found: Vec<ListedMember>,
    pub unmatched: Vec<String>,
}

impl MembersQuery {
    /// How many Discord is asked for.
    pub fn chunk(&self) -> usize {
        if self.limit == 0 {
            crate::application::MEMBERS_CHUNK
        } else {
            self.limit
        }
    }
}

/// What Invites asks of Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InvitesAction {
    /// The list again, as after making one.
    Reload,
    Revoke(String),
    /// Pause invites, DMs or both for some hours, or resume both. A pause
    /// on already keeps its end, in Unix seconds, when `kept` has it:
    /// invites', then DMs'.
    Pause {
        invites: bool,
        dms: bool,
        hours: u8,
        kept: (Option<u64>, Option<u64>),
    },
}

/// What Bans asks of Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BansAction {
    /// The next batch, after a user's id; [`Event::BansLoaded`] follows.
    More(String),
    /// Bans of users named, or by id, as Discord's search finds them;
    /// [`Event::BansLoaded`] follows.
    Search(String),
    /// Lift a user's ban; [`Event::Unbanned`] follows.
    Unban(String),
}

/// What AutoMod asks of Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AutomodAsk {
    /// Make a rule; Discord gives it its id.
    Create(Box<AutomodRule>),
    /// Change a rule, by its id, to this.
    Edit(Box<AutomodRule>),
    /// Turn a rule on or off, by its id.
    Enable {
        rule: String,
        enabled: bool,
    },
    Delete(String),
}

/// What an [`AutomodAsk`] did, by the rule's id once it has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AutomodDid {
    Created,
    Edited(String),
    Enabled(String),
    Deleted(String),
}

/// What Roles does at once: each but [`RoleAction::Members`] and the
/// searches is followed by [`Event::ServerSettingsSaved`]
/// with the roles as they then stand.
#[derive(Clone, Debug)]
pub enum RoleAction {
    /// Make a role, "new role", and open it.
    Create,
    /// Copy a role, as its draft stands, as `name`, just below it, and
    /// open the copy.
    Duplicate {
        role: Box<RoleChange>,
        name: String,
    },
    Delete(String),
    /// The members holding a role; [`Event::RoleHolders`] follows.
    Members(String),
    /// Members whose names start with a text, for Add Members;
    /// [`Event::RoleCandidates`] follows, or [`Event::RoleFindFailed`].
    FindMembers(String),
    /// Those holding a role that a text finds, past the ones
    /// [`RoleAction::Members`] lists; [`Event::RoleSearched`] follows.
    FindHolders {
        role: String,
        query: String,
    },
    AddMembers {
        role: String,
        members: Vec<String>,
    },
    RemoveMember {
        role: String,
        member: String,
    },
    /// A role's Linked Roles requirements, for its Links tab;
    /// [`Event::RoleLinks`] follows.
    Links(String),
    /// Clear all of a role's Linked Roles requirements;
    /// [`Event::RoleLinks`] follows.
    ClearLinks(String),
}

/// One of a Linked Role's requirements, as the Links tab lists it: the
/// connection (its service's name, or an app's id) and what it must say
/// of the member, when anything.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoleLink {
    pub connection: String,
    /// Its field, operator and value, as "account_age ≥ 30".
    pub test: Option<String>,
}

/// A change to a Discord stage, as its controls make it; see
/// docs/discord/voice.md, "Stages".
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StageChange {
    /// Start it with this topic, as its moderator, and speak; `notify`
    /// tells @everyone.
    Start {
        topic: String,
        notify: bool,
    },
    Topic(String),
    End,
    /// Raise this account's hand, or lower it.
    Hand(bool),
    /// Become a speaker: saying yes to an invitation, or as a moderator.
    Speak,
    /// Go to the audience: from the speakers, or saying no to an
    /// invitation.
    Audience,
    /// Invite someone in the audience to speak, by user id, as a moderator.
    Invite(String),
    /// Move a speaker to the audience, by user id, as a moderator.
    ToAudience(String),
    /// Set @everyone's overwrite on the stage channel to these allowed and
    /// denied permissions: the moderators' Allow requests to speak from
    /// @everyone.
    EveryoneRequests {
        allow: u64,
        deny: u64,
    },
}

/// A device signed in to the Discord account, as its Devices settings
/// list it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// Its session's hash, which signing it out names.
    pub id: String,
    pub os: Option<String>,
    /// Its client or browser.
    pub platform: Option<String>,
    pub location: Option<String>,
    /// When it was last used, roughly, in Unix milliseconds.
    pub last_used: Option<u64>,
    /// It's this device, which Discord's list marks and doesn't sign out.
    pub current: bool,
}

/// What Discord's account settings read of the Discord account, as Account
/// Info and Password & Security show it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AccountInfo {
    pub email: Option<String>,
    /// Its phone number, in E.164.
    pub phone: Option<String>,
    /// Its email address is verified.
    pub verified: bool,
    /// Discord couldn't deliver to its email address.
    pub bounced: bool,
    /// Codes texted to the phone confirm two-factor authentication.
    pub sms: bool,
    pub age: AgeGroup,
    /// Its security keys and passkeys.
    pub keys: Vec<SecurityKey>,
}

impl AccountInfo {
    /// Whether the account has an email or a phone to sign in with: an
    /// unclaimed one, made without, is lost when its login ends.
    pub fn claimed(&self) -> bool {
        self.email.is_some() || self.phone.is_some()
    }
}

/// The account's age group, as Discord keeps it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AgeGroup {
    /// Discord didn't say.
    #[default]
    Unknown,
    Unconfirmed,
    Teen,
    Adult,
    /// An adult by Discord's own signals, not confirmed by the person.
    AssignedAdult,
}

/// A security key or passkey of the Discord account's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecurityKey {
    pub id: String,
    pub name: String,
    /// When it was last used, in Unix milliseconds.
    pub last_used: Option<u64>,
}

/// An account on another service linked to the Discord account, as
/// Connections shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedAccount {
    /// The service, as Discord names it: `steam`, `twitch`, `github`.
    pub kind: String,
    /// The account's id on that service.
    pub id: String,
    pub name: String,
    pub verified: bool,
    /// The service took back Discord's access: it needs connecting again.
    pub revoked: bool,
    /// The profile shows it.
    pub visible: bool,
    /// The profile shows its details, for one that has any.
    pub metadata_visible: Option<bool>,
    /// Its activity shows as the account's status, and its friends are
    /// synced: none where the service has no such choice.
    pub show_activity: Option<bool>,
    pub friend_sync: Option<bool>,
}

impl LinkedAccount {
    /// Whether `setting` is on.
    pub fn on(&self, setting: ConnectionSetting) -> bool {
        match setting {
            ConnectionSetting::Visible => self.visible,
            ConnectionSetting::MetadataVisible => self.metadata_visible == Some(true),
            ConnectionSetting::ShowActivity => self.show_activity == Some(true),
            ConnectionSetting::FriendSync => self.friend_sync == Some(true),
        }
    }

    /// Turns `setting` on or off, where the connection has it.
    pub fn set(&mut self, setting: ConnectionSetting, on: bool) {
        match setting {
            ConnectionSetting::Visible => self.visible = on,
            ConnectionSetting::MetadataVisible => {
                if let Some(shown) = self.metadata_visible.as_mut() {
                    *shown = on;
                }
            }
            ConnectionSetting::ShowActivity => {
                if let Some(shown) = self.show_activity.as_mut() {
                    *shown = on;
                }
            }
            ConnectionSetting::FriendSync => {
                if let Some(synced) = self.friend_sync.as_mut() {
                    *synced = on;
                }
            }
        }
    }
}

/// One of a connection's choices on Connections.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionSetting {
    /// Display on profile.
    Visible,
    /// Display details on profile.
    MetadataVisible,
    /// Display it as your status.
    ShowActivity,
    /// Sync friends to Discord.
    FriendSync,
}

/// An application the Discord account authorized, as Authorized Apps
/// shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthorizedApp {
    /// The authorization's id, which deauthorizing takes.
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    /// The address of its icon; see [`DiscordCommand::Pictures`].
    pub icon: Option<String>,
    /// The scopes granted, such as `identify`.
    pub scopes: Vec<String>,
    /// When it was authorized, in Unix milliseconds.
    pub authorized: Option<u64>,
}

/// What Connections and Authorized Apps ask of Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkedAsk {
    Connections,
    /// Turn one of the connection `id` of `kind`'s choices on or off.
    Set {
        kind: String,
        id: String,
        setting: ConnectionSetting,
        on: bool,
    },
    Disconnect {
        kind: String,
        id: String,
    },
    /// The page on `kind`'s service that links an account of it.
    Connect(String),
    Apps,
    /// Revoke an authorization by its id.
    Deauthorize(String),
}

/// What Discord answered a [`LinkedAsk`] with, by the same names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkedAnswer {
    Connections(Result<Vec<LinkedAccount>, String>),
    Set {
        kind: String,
        id: String,
        setting: ConnectionSetting,
        on: bool,
        result: Result<LinkedAccount, String>,
    },
    Disconnected {
        kind: String,
        id: String,
        result: Result<(), String>,
    },
    Connect {
        kind: String,
        result: Result<String, String>,
    },
    Apps(Result<Vec<AuthorizedApp>, String>),
    Deauthorized {
        id: String,
        result: Result<(), String>,
    },
}

/// A server's boosts, as its Server Boosts page shows them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerBoosts {
    /// How many are spent on its level and perks, when that's known.
    pub spent: Option<u32>,
    /// Discord's features of it, which say what's unlocked.
    pub features: Vec<String>,
    /// Those ending first, then what happened, the latest first.
    pub activity: Vec<BoostEvent>,
    /// Why Recent Activity didn't come, when the rest did.
    pub refused: Option<String>,
    /// When it was read, in Unix milliseconds: an older one arriving late
    /// doesn't take its place.
    pub read: u64,
}

/// A line of Server Boosts' Recent Activity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoostEvent {
    /// Whose boost, by Discord id, their name, and its role's colours.
    pub user: String,
    pub name: String,
    pub color: Option<u32>,
    pub gradient: Option<(u32, Option<u32>)>,
    pub what: BoostWhat,
    /// When, in Unix seconds.
    pub at: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoostWhat {
    Gave,
    Expired,
    /// It ends then.
    Expiring,
}

/// One of the account's Server Boosts, as Server Boost shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoostSlot {
    /// The slot's id, which moving and canceling it take.
    pub id: String,
    /// The server it boosts, by BACKCORD's id for it; none for one unused.
    pub server: Option<String>,
    /// When it was put there, in Unix milliseconds.
    pub since: Option<u64>,
    /// Canceled: it goes at the end of the billing period.
    pub canceled: bool,
    /// When it ends, in Unix milliseconds, when Discord says.
    pub ends: Option<u64>,
    /// Until when it can't move, in Unix milliseconds.
    pub cooldown: Option<u64>,
}

impl BoostSlot {
    /// Whether it can't be moved yet at `now`.
    pub fn cooling(&self, now: u64) -> bool {
        self.cooldown.is_some_and(|until| until > now)
    }
}

/// One kind of gift the account bought, as Gift Inventory shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gift {
    pub sku: String,
    /// The subscription plan, for a subscription's gift.
    pub plan: Option<String>,
    /// What it grants, such as Nitro.
    pub name: String,
    /// A subscription's length: months (1) or years (2), and how many.
    pub interval: Option<(u8, u32)>,
    /// How many of it the account has.
    pub copies: usize,
    /// The links made for it that still work.
    pub codes: Vec<GiftLink>,
}

/// A gift link the account made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GiftLink {
    pub code: String,
    /// When it stops working, in Unix milliseconds.
    pub expires: Option<u64>,
}

/// What Server Boost and Gift Inventory ask of Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InventoryAsk {
    Boosts,
    /// Put the boost `slot` on `server` (BACKCORD's id), from wherever
    /// it was.
    Boost {
        slot: String,
        server: String,
    },
    /// Cancel the boost `slot`, or with `cancel` false keep it again.
    Cancel {
        slot: String,
        cancel: bool,
    },
    Gifts,
    /// Make a link for one of the gifts of `sku` and `plan`.
    MakeLink {
        sku: String,
        plan: Option<String>,
    },
    /// Revoke the gift link `code`.
    Revoke(String),
}

/// What Discord answered an [`InventoryAsk`] with, by the same names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InventoryAnswer {
    Boosts(Result<Vec<BoostSlot>, String>),
    Boosted {
        slot: String,
        server: String,
        result: Result<(), String>,
    },
    Canceled {
        slot: String,
        cancel: bool,
        result: Result<BoostSlot, String>,
    },
    Gifts(Result<Vec<Gift>, String>),
    LinkMade {
        sku: String,
        plan: Option<String>,
        result: Result<GiftLink, String>,
    },
    Revoked {
        code: String,
        result: Result<(), String>,
    },
}

/// What Privacy & Safety's data section or the email settings ask of
/// Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DataAsk {
    /// The account's latest data request.
    Harvest,
    Consents,
    EmailSettings,
    /// Asks for a copy of the account's data: the kinds of
    /// `backcord_discord::data_privacy::BACKENDS` chosen.
    RequestHarvest(Vec<String>),
    SetConsent(Consent, bool),
    SetEmail(String, bool),
}

/// What the report dialog asks of Discord: the menu of questions for a kind
/// of report, and the finished report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReportAsk {
    /// The menu of `message` or `user` reports.
    Menu(String),
    /// Posts a report of a `kind` of menu to the menu's `postback_url`.
    Submit {
        postback: String,
        kind: String,
        body: serde_json::Value,
        /// The report's number, which its answer has.
        ask: u64,
    },
}

/// What Discord answered a [`ReportAsk`] with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReportAnswer {
    /// The menu of a kind, as Discord's JSON.
    Menu {
        kind: String,
        result: Result<serde_json::Value, String>,
    },
    /// Whether Discord took the report of this number.
    Sent {
        ask: u64,
        result: Result<(), String>,
    },
}

/// What Discord answered a [`DataAsk`] with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DataAnswer {
    /// The latest data request; none if the account made none.
    Harvest(Result<Option<Harvest>, String>),
    Consents(Result<Consents, String>),
    EmailSettings(Result<EmailSettings, String>),
    Requested(Result<Harvest, String>),
    ConsentSet {
        consent: Consent,
        on: bool,
        result: Result<Consents, String>,
    },
    EmailSet {
        category: String,
        on: bool,
        result: Result<EmailSettings, String>,
    },
}

/// A copy of the account's data that Discord prepares and emails.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Harvest {
    /// Discord is still preparing it.
    pub pending: bool,
    /// Discord emailed it.
    pub delivered: bool,
    /// The address Discord sends it to.
    pub email: String,
    /// When a new request is taken again, in Unix milliseconds, while this
    /// one holds it off.
    pub again_at: Option<u64>,
    /// A Discord employee's account, which can't ask.
    pub staff: bool,
}

/// What Discord may use the account's data for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Consent {
    /// To personalize Discord.
    Personalization,
    /// To improve Discord.
    UsageStatistics,
}

impl Consent {
    /// What Discord calls it.
    pub fn wire(self) -> &'static str {
        match self {
            Self::Personalization => "personalization",
            Self::UsageStatistics => "usage_statistics",
        }
    }
}

/// The consents to use the account's data.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Consents {
    pub personalization: bool,
    pub usage_statistics: bool,
}

impl Consents {
    pub fn of(self, consent: Consent) -> bool {
        match consent {
            Consent::Personalization => self.personalization,
            Consent::UsageStatistics => self.usage_statistics,
        }
    }

    pub fn set(&mut self, consent: Consent, on: bool) {
        match consent {
            Consent::Personalization => self.personalization = on,
            Consent::UsageStatistics => self.usage_statistics = on,
        }
    }
}

/// The kinds of email Discord sends the account, each on or off.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EmailSettings {
    pub categories: Vec<(String, bool)>,
}

impl EmailSettings {
    /// Whether the category is on; off when Discord didn't say.
    pub fn on(&self, category: &str) -> bool {
        self.categories
            .iter()
            .any(|(name, on)| name == category && *on)
    }

    /// Whether Discord listed the category.
    pub fn has(&self, category: &str) -> bool {
        self.categories.iter().any(|(name, _)| name == category)
    }

    pub fn set(&mut self, category: &str, on: bool) {
        match self
            .categories
            .iter_mut()
            .find(|(name, _)| name == category)
        {
            Some((_, was)) => *was = on,
            None => self.categories.push((category.to_owned(), on)),
        }
    }
}

/// The Discord account's standing, as Account Status shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    pub state: StandingState,
    pub violations: Vec<Violation>,
}

/// How much Discord lets the account do, from all good to suspended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StandingState {
    #[default]
    AllGood,
    Limited,
    VeryLimited,
    AtRisk,
    Suspended,
}

/// A violation Discord found on the account, or a server's it's in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    pub id: String,
    /// The rule broken, as Discord words it.
    pub description: String,
    /// The server that broke it, for a server's.
    pub server: Option<String>,
    /// Discord's page explaining the rule.
    pub explainer: Option<String>,
    /// What Discord did.
    pub actions: Vec<String>,
    /// When it was found, and when it stops counting, in Unix
    /// milliseconds; none for never.
    pub at: Option<u64>,
    pub expires: Option<u64>,
    pub appeal: Appeal,
}

impl Violation {
    /// Whether it still counts against the account at `now`.
    pub fn active(&self, now: u64) -> bool {
        self.expires.is_none_or(|expires| expires > now)
    }
}

/// Whether a review of a violation can be asked for, and how it went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appeal {
    /// Here, with a reason.
    InApp,
    /// On Discord's web form.
    Web,
    /// By confirming the account's age.
    AgeCheck,
    Pending,
    /// Reviewed: kept, or removed.
    Upheld,
    Removed,
    /// Not any more, or never for this kind.
    No,
}

/// One of the account's backup codes for two-factor authentication.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupCode {
    pub code: String,
    /// It was used, and works no more.
    pub consumed: bool,
}

/// A change to the Discord account itself, as My Account makes it. Its
/// passwords and codes never show in logs: its `Debug` names the change
/// alone.
#[derive(Clone, PartialEq, Eq)]
pub enum AccountChange {
    Username {
        username: String,
        password: String,
    },
    Password {
        current: String,
        new: String,
    },
    /// Have Discord email a code to the verified address, to change it.
    SendEmailCode,
    /// Trade the code emailed for the token that changes the address.
    VerifyEmailCode(String),
    Email {
        email: String,
        password: String,
        /// The token the emailed code gave, when the address was verified.
        token: Option<String>,
    },
    /// Check the password before two-factor authentication's setup shows
    /// the secret.
    CheckTotpPassword(String),
    EnableTotp {
        password: String,
        secret: String,
        code: String,
    },
    DisableTotp,
    /// Have Discord email the key that shows the backup codes.
    BackupCodesChallenge(String),
    BackupCodes {
        key: String,
        nonce: String,
    },
    /// Claim an account made without an email: its email and a password.
    Claim {
        email: String,
        password: String,
    },
    /// Have Discord send the link that verifies the email again.
    ResendVerification,
    /// Agree again to Discord's Terms of Service and Privacy Policy, as the
    /// `AGREEMENTS` required action asks; [`Event::AgreementsAccepted`]
    /// follows.
    AcceptAgreements,
    /// Have Discord text a code to a phone number, to add it.
    SendPhoneCode(String),
    /// Trade the code texted for the token that adds the number.
    VerifyPhone {
        phone: String,
        code: String,
    },
    AddPhone {
        token: String,
        password: String,
    },
    RemovePhone(String),
    /// Turn codes texted to the phone on or off for two-factor
    /// authentication.
    Sms {
        on: bool,
        password: String,
    },
    /// Add a passkey or security key, named: Windows' dialog makes it for
    /// Discord's options; [`AccountAnswer::BackupCodes`] follows when it's
    /// the account's first two-factor method.
    AddKey(String),
    /// Remove a security key, by its id.
    RemoveKey(String),
    /// Rename a security key, by its id.
    RenameKey {
        id: String,
        name: String,
    },
    /// Find the login another device's QR code started, by the fingerprint
    /// its link carries; [`AccountAnswer::LoginFound`] follows.
    FindLogin(String),
    /// Approve the login a handshake token stands for, signing the other
    /// device in, or turn it down.
    AnswerLogin {
        handshake: String,
        approve: bool,
    },
    /// Disable the account, or delete it.
    RemoveAccount {
        delete: bool,
        password: String,
    },
    /// Ask Discord to review a violation, by its id, with why (Discord's
    /// appeal signal) and a note.
    RequestReview {
        violation: String,
        signal: u8,
        note: String,
    },
    /// Start confirming the account's age.
    VerifyAge,
}

impl std::fmt::Debug for AccountChange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Username { .. } => "Username",
            Self::Password { .. } => "Password",
            Self::SendEmailCode => "SendEmailCode",
            Self::VerifyEmailCode(_) => "VerifyEmailCode",
            Self::Email { .. } => "Email",
            Self::CheckTotpPassword(_) => "CheckTotpPassword",
            Self::EnableTotp { .. } => "EnableTotp",
            Self::DisableTotp => "DisableTotp",
            Self::BackupCodesChallenge(_) => "BackupCodesChallenge",
            Self::BackupCodes { .. } => "BackupCodes",
            Self::Claim { .. } => "Claim",
            Self::ResendVerification => "ResendVerification",
            Self::AcceptAgreements => "AcceptAgreements",
            Self::SendPhoneCode(_) => "SendPhoneCode",
            Self::VerifyPhone { .. } => "VerifyPhone",
            Self::AddPhone { .. } => "AddPhone",
            Self::RemovePhone(_) => "RemovePhone",
            Self::Sms { .. } => "Sms",
            Self::AddKey(_) => "AddKey",
            Self::RemoveKey(_) => "RemoveKey",
            Self::RenameKey { .. } => "RenameKey",
            Self::FindLogin(_) => "FindLogin",
            Self::AnswerLogin { .. } => "AnswerLogin",
            Self::RemoveAccount { .. } => "RemoveAccount",
            Self::RequestReview { .. } => "RequestReview",
            Self::VerifyAge => "VerifyAge",
        })
    }
}

/// What Discord answered a change to the account with, when it took it.
#[derive(Clone, PartialEq, Eq)]
pub enum AccountAnswer {
    Done,
    /// The token that changes the email address.
    EmailToken(String),
    /// The password is right: the secret for the authenticator app, made
    /// for it.
    PasswordChecked {
        secret: String,
    },
    BackupCodes(Vec<BackupCode>),
    /// The nonce that shows the backup codes with the key emailed.
    BackupNonce(String),
    /// The token that adds the phone number texted.
    PhoneToken(String),
    /// A page to open in the browser, which goes on there.
    Page(String),
    /// The login a QR code started, found: the handshake token that
    /// approves it or turns it down.
    LoginFound(String),
    /// A login found was turned down.
    LoginTurnedDown,
}

impl std::fmt::Debug for AccountAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Done => "Done",
            Self::EmailToken(_) => "EmailToken",
            Self::PasswordChecked { .. } => "PasswordChecked",
            Self::BackupCodes(_) => "BackupCodes",
            Self::BackupNonce(_) => "BackupNonce",
            Self::PhoneToken(_) => "PhoneToken",
            Self::Page(_) => "Page",
            Self::LoginFound(_) => "LoginFound",
            Self::LoginTurnedDown => "LoginTurnedDown",
        })
    }
}

/// Whether this build can confirm with a passkey or security key: on
/// Windows, whose WebAuthn API shows its own dialog. Elsewhere a passkey
/// isn't offered.
pub const PASSKEYS: bool = cfg!(windows);

/// A way to confirm with two-factor authentication, as Discord offers them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MfaMethod {
    /// A passkey or security key, which Windows asks for ([`PASSKEYS`]).
    Passkey,
    /// A code from an authenticator app.
    App,
    /// A code Discord texts.
    Sms,
    Password,
    /// One of the account's backup codes.
    Backup,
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
}

/// A picture of a Discord server's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerPicture {
    Icon,
    Banner,
    /// The invite background.
    Splash,
    /// The icon of the role open on Roles.
    RoleIcon,
    /// The avatar of the webhook open on Integrations.
    Webhook,
    /// A new emoji's or sticker's.
    Emoji,
    Sticker,
}

/// What a page of a Discord server's settings shows, as Discord sent it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerSettingsPage {
    Profile(ServerProfile),
    /// Server Tag's, which the server's profile holds.
    Tag(TagSettings),
    /// Engagement's and Boost Perks', which the guild object holds.
    Guild(GuildSettings),
    Roles(ServerRoles),
    /// The first batch of the server's bans.
    Bans(Vec<Ban>),
    /// The server's AutoMod rules.
    AutoMod(Vec<AutomodRule>),
    /// The audit log's newest page.
    AuditLog(AuditLog),
    /// The newest members, as Members first finds them, and how many there
    /// are in all.
    Members {
        members: Vec<ListedMember>,
        total: Option<u64>,
    },
    /// The server's invites, and its settings, which say whether invites
    /// are paused.
    Invites {
        invites: Vec<ServerInvite>,
        settings: GuildSettings,
    },
    /// The server's emoji or stickers, and its settings, which give its
    /// slots.
    Emoji {
        emojis: Vec<ServerEmoji>,
        settings: GuildSettings,
    },
    Stickers {
        stickers: Vec<ServerSticker>,
        settings: GuildSettings,
    },
    Webhooks(Vec<Webhook>),
    Soundboard(Vec<ServerSound>),
    /// The pending applications to join, and how many there are.
    Applications {
        requests: Vec<JoinRequest>,
        total: u64,
    },
    /// The server's template, if it has one.
    Templates(Vec<ServerTemplate>),
    WelcomeScreen(WelcomeScreen),
    Onboarding(OnboardingSetup),
    Access(AccessSettings),
    /// Server Insights' first tab, Overview.
    Insights(Box<Insights>),
}

/// A page of a Discord server's audit log, as Discord sends it: its
/// entries, newest first, and the names they refer to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuditLog {
    pub entries: Vec<AuditEntry>,
    /// The users the entries name, by id.
    pub users: HashMap<String, AuditUser>,
    /// The names of the webhooks, integrations, threads, events, AutoMod
    /// rules and app commands the entries name, by id.
    pub names: HashMap<String, String>,
}

/// Something done in a Discord server, as its audit log records it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuditEntry {
    /// A snowflake, which holds when.
    pub id: String,
    /// Discord's `action_type`, such as 20 for a kick.
    pub action: u16,
    pub target: Option<String>,
    /// Who did it, by user id.
    pub user: Option<String>,
    pub reason: Option<String>,
    pub changes: Vec<AuditChange>,
    /// What Discord adds for some actions, such as a count or a channel.
    pub options: serde_json::Value,
}

/// A field an entry changed, from and to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuditChange {
    pub key: String,
    pub old: serde_json::Value,
    pub new: serde_json::Value,
}

/// A user an audit log names: their username, as Discord's log shows it,
/// and their avatar's address.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuditUser {
    pub name: String,
    pub avatar: String,
}

/// Which audit log entries to fetch: before an entry's id, by a user, of
/// an action, or done to someone or something, as Mod View asks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuditQuery {
    pub before: Option<String>,
    pub user: Option<String>,
    pub action: Option<u16>,
    pub target: Option<String>,
}

/// Someone banned from a Discord server, as Bans lists them: their name,
/// and their username under it once they have a display name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ban {
    pub user: RoleMember,
    /// Why, as the moderator gave it; none from a ban made while Bans was
    /// open, as in Discord's client.
    pub reason: Option<String>,
}

/// What sets off an AutoMod rule: Discord's trigger type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutomodKind {
    /// Words and regex patterns in a message (1).
    Keyword,
    /// What Discord takes for spam (3).
    Spam,
    /// Discord's lists of commonly flagged words (4).
    Preset,
    /// Too many mentions in a message (5).
    MentionSpam,
    /// Words in a member's names (6), when they join or change them.
    MemberProfile,
    /// A trigger BACKCORD doesn't set up, such as a server policy's.
    Other(u8),
}

impl AutomodKind {
    /// The kinds a rule may be made of, in Discord's order.
    pub const ALL: [Self; 5] = [
        Self::Keyword,
        Self::Preset,
        Self::Spam,
        Self::MentionSpam,
        Self::MemberProfile,
    ];

    pub fn from_trigger(trigger: u8) -> Self {
        match trigger {
            1 => Self::Keyword,
            3 => Self::Spam,
            4 => Self::Preset,
            5 => Self::MentionSpam,
            6 => Self::MemberProfile,
            other => Self::Other(other),
        }
    }

    pub fn trigger(self) -> u8 {
        match self {
            Self::Keyword => 1,
            Self::Spam => 3,
            Self::Preset => 4,
            Self::MentionSpam => 5,
            Self::MemberProfile => 6,
            Self::Other(other) => other,
        }
    }

    /// Discord's event type: 2 for a member's profile, 1 for a message.
    pub fn event(self) -> u8 {
        if self == Self::MemberProfile { 2 } else { 1 }
    }
}

/// What an AutoMod rule does when it's set off.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AutomodAction {
    /// Block the message, saying this to its author if given (1).
    Block { message: Option<String> },
    /// Post an alert in a channel, by its id (2).
    Alert { channel: String },
    /// Time the member out (3).
    Timeout { seconds: u32 },
    /// Keep the member from talking in the server until their names
    /// change (4).
    BlockInteraction,
    /// An action BACKCORD doesn't know, kept as Discord sent it.
    Other {
        kind: u8,
        metadata: serde_json::Value,
    },
}

/// One of a server's AutoMod rules, as AutoMod lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutomodRule {
    pub id: String,
    pub name: String,
    pub kind: AutomodKind,
    pub enabled: bool,
    /// What a Keyword or Member Profile rule looks for, and the words it
    /// lets through (a Preset rule's too).
    pub keywords: Vec<String>,
    pub regex: Vec<String>,
    pub allowed: Vec<String>,
    /// A Preset rule's lists: 1 profanity, 2 sexual content, 3 slurs.
    pub presets: Vec<u8>,
    /// A Mention Spam rule's most mentions, and whether it also watches
    /// for mention raids.
    pub mention_limit: u8,
    pub raid_protection: bool,
    pub actions: Vec<AutomodAction>,
    /// Role and channel ids the rule leaves alone.
    pub exempt_roles: Vec<String>,
    pub exempt_channels: Vec<String>,
}

/// What Roles shows: a server's roles and what they may have.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerRoles {
    /// Highest first, @everyone last.
    pub roles: Vec<RoleDetail>,
    /// The server's boost level or features give roles icons
    /// (`ROLE_ICONS`).
    pub role_icons: bool,
    /// A Community server, whose roles have Stage and Insights permissions.
    pub community: bool,
    /// The server's boosts give roles Gradient and Holographic styles
    /// (`ENHANCED_ROLE_COLORS`).
    pub role_styles: bool,
    /// A role to open, which the action that sent these just made.
    pub open: Option<String>,
}

/// A role of a Discord server in full, as Roles shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoleDetail {
    pub id: String,
    pub name: String,
    pub permissions: u64,
    /// Higher roles list first; @everyone is 0.
    pub position: i64,
    /// Its colour, 0 for none, and a gradient's others, which BACKCORD
    /// keeps as they are.
    pub color: u32,
    pub secondary_color: Option<u32>,
    pub tertiary_color: Option<u32>,
    /// Listed apart from online members.
    pub hoist: bool,
    pub mentionable: bool,
    /// What gives it, when not people.
    pub managed: Option<RoleManager>,
    /// Its icon's address, or a Unicode emoji in its place.
    pub icon: Option<String>,
    pub unicode_emoji: Option<String>,
    /// How many members hold it.
    pub members: u64,
}

/// What moving roles sends: those whose position changes, as `(id,
/// position)`, highest first. `before` is each role but @everyone with its
/// position, highest first, and `order` the ids as they should stand.
///
/// Only the span that moved is placed anew, on the positions it held:
/// deleting a role leaves a gap, and numbering them all again would move
/// roles above this account's too, which Discord refuses. Roles that share
/// a position are told apart, going past the span only where there's no
/// room left.
pub(crate) fn role_moves(before: &[(&str, i64)], order: &[&str]) -> Vec<(String, i64)> {
    let moved = |index: &usize| before[*index].0 != order[*index];
    let count = before.len().min(order.len());
    let (Some(first), Some(last)) = ((0..count).find(moved), (0..count).rev().find(moved)) else {
        return vec![];
    };
    let mut below = before.get(last + 1).map_or(0, |(_, position)| *position);
    let mut moves = Vec::new();
    for index in (0..=last).rev() {
        let slot = before[index].1;
        if index < first && slot > below {
            break;
        }
        let position = slot.max(below + 1);
        below = position;
        let id = order[index];
        if before
            .iter()
            .any(|(known, was)| *known == id && *was != position)
        {
            moves.push((id.to_owned(), position));
        }
    }
    moves.reverse();
    moves
}

/// What gives a role, when people don't.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoleManager {
    Bot,
    Booster,
    Integration,
}

/// A role as saving it sends it: every field, as Discord's client sends
/// them, and its icon only when it changes.
#[derive(Clone, Debug)]
pub struct RoleChange {
    pub id: String,
    pub name: String,
    pub permissions: u64,
    pub color: u32,
    pub secondary_color: Option<u32>,
    pub tertiary_color: Option<u32>,
    pub hoist: bool,
    pub mentionable: bool,
    /// A new icon, or `None` to remove it, which removes the emoji too.
    pub icon: Option<Option<PickedPicture>>,
    pub unicode_emoji: Option<String>,
}

/// A Discord channel's or category's change to what a role or member may
/// do there: the bits it allows and those it denies, over the server's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChannelOverwrite {
    /// The role's id, the server's for @everyone, or the member's user id.
    pub id: String,
    pub member: bool,
    pub allow: u64,
    pub deny: u64,
}

/// What Channel Permissions has Discord do with a channel's overwrites.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OverwriteChange {
    /// Set these, one at a time: a save, or a role or member added.
    Put(Vec<ChannelOverwrite>),
    /// Take a role's or member's off.
    Delete(String),
    /// Replace them all with these, the category's, as Sync Now does.
    Sync(Vec<ChannelOverwrite>),
}

/// A member as Members lists them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedMember {
    /// Their name here, username and avatar.
    pub person: RoleMember,
    pub roles: Vec<String>,
    /// When they joined the server, in Unix milliseconds.
    pub joined: u64,
    /// Until when they're timed out, in Unix milliseconds; 0 for not.
    pub timed_out_until: u64,
    /// Discord's safety signals: unusual DMs lately, an account it
    /// suspects of spam, a name AutoMod quarantined.
    pub unusual_dms: bool,
    pub spammer: bool,
    pub quarantined: bool,
    /// They haven't agreed to the server's rules yet (`pending`), or a
    /// moderator let them past its verification (`BYPASSES_VERIFICATION`).
    pub pending: bool,
    pub bypassed: bool,
    pub joined_by: JoinMethod,
    /// A bot, which can't be given the server.
    pub bot: bool,
}

/// How a member joined a server, as Members' Join Method shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum JoinMethod {
    #[default]
    Unknown,
    Bot,
    /// An integration, such as `twitch` or `youtube`.
    Integration(Option<String>),
    Discovery,
    Hub,
    /// An invite's code.
    Invite(String),
    Vanity(String),
    /// Manual verification, with the invite's code if any.
    Manual(Option<String>),
    LinkedChannel,
}

/// A member's messages in a server, as Mod View's Server Activity shows
/// them: how many Discord's search finds, and the newest.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModViewMessages {
    pub total: u32,
    pub recent: Vec<ModViewMessage>,
}

/// One of them, with only what its row shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModViewMessage {
    /// Its channel's room id, and its item there to jump to.
    pub room: String,
    pub item: String,
    pub body: String,
    /// When it was sent, as the timeline words it.
    pub time: String,
    /// How many files it has.
    pub files: usize,
}

/// A server's custom emoji, as Emoji lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerEmoji {
    pub id: String,
    pub name: String,
    pub animated: bool,
    /// Usable: a server that lost boosts keeps emoji past its slots,
    /// unavailable.
    pub available: bool,
    /// Who uploaded it, when Discord says.
    pub user: Option<RoleMember>,
    /// Its picture's address, the one the emoji picker shows.
    pub picture: String,
}

/// A server's sticker, as Stickers lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerSticker {
    pub id: String,
    pub form: StickerForm,
    /// Discord's `format_type`: 1 PNG, 2 APNG, 3 Lottie, 4 GIF.
    pub format: u8,
    pub available: bool,
    /// Who uploaded it, by id, and as a user when Discord says.
    pub user_id: Option<String>,
    pub user: Option<RoleMember>,
    /// Its picture's address, when known.
    pub picture: Option<String>,
}

/// A server's webhook, as Discord's Integrations lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Webhook {
    pub id: String,
    pub name: String,
    /// The channel it posts in, by Discord id.
    pub channel: String,
    /// 1 for an incoming webhook, 2 for a followed channel's, 3 for an
    /// app's.
    pub kind: u8,
    /// The link that posts with it, for an incoming one.
    pub url: Option<String>,
    /// Its avatar's address, or the default one Discord gives it.
    pub avatar: String,
    /// Who made it.
    pub creator: Option<String>,
    /// When it was made, in Unix milliseconds.
    pub created_ms: u64,
    /// A followed channel's: the server and the announcement channel it
    /// brings posts from, by name.
    pub source_guild: Option<String>,
    pub source_channel: Option<String>,
}

/// An app added to a server, as Integrations' Bots and Apps lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerApp {
    /// Its integration's id, which Remove App deletes.
    pub id: String,
    /// The application's id, which its commands' permissions go by.
    pub application: String,
    pub name: String,
    /// Its icon's address.
    pub icon: Option<String>,
    /// Who added it, and when, in Unix milliseconds.
    pub added_by: Option<String>,
    pub added_ms: u64,
    /// The OAuth2 scopes it was added with.
    pub scopes: Vec<String>,
    /// What its bot's role allows; none when it has no bot in the server.
    pub permissions: Option<u64>,
}

/// An application to join a server, as Review Applications lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JoinRequest {
    pub id: String,
    pub user_id: String,
    pub user: String,
    pub username: String,
    /// Their avatar's address.
    pub avatar: String,
    /// When they applied, in Unix milliseconds.
    pub created_ms: u64,
    /// Each of the server's questions and their answer.
    pub answers: Vec<(String, String)>,
    pub rejection_reason: Option<String>,
    /// When it was approved or rejected, in Unix milliseconds, 0 while it
    /// waits, and by whom.
    pub reviewed_ms: u64,
    pub reviewed_by: Option<String>,
}

impl JoinRequest {
    /// The date it's listed with: when it was reviewed, or made.
    pub fn dated(&self) -> u64 {
        if self.reviewed_ms > 0 {
            self.reviewed_ms
        } else {
            self.created_ms
        }
    }
}

/// A tab of Review Applications: those waiting, approved or rejected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ApplicationStatus {
    #[default]
    Pending,
    Approved,
    Rejected,
}

impl ApplicationStatus {
    pub const ALL: [Self; 3] = [Self::Pending, Self::Approved, Self::Rejected];

    /// Discord's `application_status`.
    pub fn discord(self) -> &'static str {
        match self {
            Self::Pending => "SUBMITTED",
            Self::Approved => "APPROVED",
            Self::Rejected => "REJECTED",
        }
    }

    /// The tab for Discord's `application_status`; none for one still
    /// being filled in.
    pub fn of(status: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|known| known.discord() == status)
    }
}

/// What Review Applications asks of Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApplicationsAction {
    /// A tab's applications.
    Load(ApplicationStatus),
    /// Approve or reject a pending one, by id; the pending tab follows.
    Decide { id: String, approve: bool },
}

/// A server's soundboard sound, as Soundboard lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerSound {
    pub id: String,
    pub name: String,
    /// How loud it plays, from 0 to 100.
    pub volume: u8,
    /// Its emoji: a Unicode one, or a custom one's name.
    pub emoji: Option<String>,
    /// A custom emoji's id.
    pub emoji_id: Option<String>,
    /// Who added it: their Discord id, and as a user when Discord says.
    pub user_id: Option<String>,
    pub user: Option<RoleMember>,
}

/// Something made in a server's settings, as Discord's answer has it; see
/// [`Event::Made`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Made {
    Sound(ServerSound),
    Webhook(Webhook),
    Role(RoleDetail),
}

/// What Soundboard asks of Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SoundsAction {
    /// Adds a sound from a file (`id` none), or changes one, by id.
    Save {
        id: Option<String>,
        name: String,
        volume: u8,
        /// A Unicode emoji.
        emoji: Option<String>,
        /// Or a custom one, by id.
        emoji_id: Option<String>,
        file: Option<String>,
    },
    Delete(String),
}

/// A picture to send: its type and its bytes.
pub type TypedBytes = (&'static str, Arc<[u8]>);

/// What Webhooks asks of Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WebhooksAction {
    /// New Webhook, in a channel, by Discord id.
    Create {
        channel: String,
        name: String,
    },
    Edit {
        id: String,
        /// Its new name, and the channel it moves to, by Discord id; none
        /// for what stays.
        name: Option<String>,
        channel: Option<String>,
        /// A new avatar, as its type and bytes, or its own removed; none
        /// while it stays.
        avatar: Option<Option<TypedBytes>>,
    },
    Delete(String),
    /// Lists the apps added to the server, as Bots and Apps does;
    /// [`Event::ServerAppsLoaded`] answers instead.
    LoadApps,
    /// Remove App, by its integration's id; the apps and the webhooks
    /// are listed again.
    RemoveApp(String),
    /// An app's commands and who may use them, by the application's id;
    /// [`Event::AppCommandsLoaded`] answers.
    LoadCommands(String),
    /// Replaces who may use a command of an app, or all of its commands
    /// (`command` is then the application's id);
    /// [`Event::AppCommandsLoaded`] answers with all again.
    SaveCommandPermissions {
        app: String,
        command: String,
        overwrites: Vec<CommandOverwrite>,
    },
}

/// One permission a command gives a role, a member or a channel in a
/// server, as Discord's application command permissions are.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandOverwrite {
    /// The role, user or channel; the server's id is @everyone's, and its
    /// id less one all channels'.
    pub id: String,
    /// 1 for a role, 2 for a user, 3 for a channel.
    pub kind: u8,
    pub allowed: bool,
}

/// A command an app has in a server.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppCommand {
    pub id: String,
    pub name: String,
    pub description: String,
    /// What members need to hold to use it unless overridden.
    pub required: Option<u64>,
}

/// An app's commands in a server and who may use them, for Command
/// Permissions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppCommands {
    pub commands: Vec<AppCommand>,
    /// By command id; the application's id holds all of its commands'.
    pub overwrites: Vec<(String, Vec<CommandOverwrite>)>,
    /// The server's roles, highest first: id, name and position.
    pub roles: Vec<(String, String, i64)>,
    /// The members the overwrites name, by what Discord's client shows.
    pub members: Vec<RoleMember>,
}

/// An invite to a Discord server, as Invites lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerInvite {
    pub code: String,
    pub inviter: Option<RoleMember>,
    /// The channel it leads to, as `#name`.
    pub channel: String,
    pub uses: u64,
    /// Its limit, 0 for none.
    pub max_uses: u64,
    /// When it expires, in Unix seconds; none for never.
    pub expires: Option<u64>,
    /// The roles it gives, by id.
    pub roles: Vec<String>,
    /// New members skip join applications.
    pub bypass: bool,
}

/// A member holding a role, as Manage Members lists them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoleMember {
    pub id: String,
    pub name: String,
    pub username: Option<String>,
    pub avatar: String,
}

/// A Discord server's settings, as its Engagement and Boost Perks pages
/// show them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GuildSettings {
    /// The channel system messages go to, by its Discord id.
    pub system_channel: Option<String>,
    /// Which system messages Discord leaves out, each bit suppressing one:
    /// Discord's `system_channel_flags`.
    pub system_flags: u64,
    /// Whether members who set nothing are notified of every message, 0,
    /// or only of mentions, 1.
    pub default_notifications: u8,
    /// The voice channel idle members move to, by its Discord id, and
    /// after how many seconds.
    pub afk_channel: Option<String>,
    pub afk_timeout: u32,
    /// The addresses of its banner and invite background, when set.
    pub banner: Option<String>,
    pub splash: Option<String>,
    pub progress_bar: bool,
    /// Its boost level, 0 to 3, and Discord's features, which the level
    /// unlocks, such as `BANNER`.
    pub premium_tier: u8,
    pub features: Vec<String>,
    /// Safety Setup's: what members must have done before they may talk,
    /// 0 nothing to 4 a verified phone; whose images Discord filters, 0 no
    /// one, 1 those without roles, 2 everyone's; and whether moderators
    /// need two-factor authentication, 1, or not, 0.
    pub verification_level: u8,
    pub explicit_content_filter: u8,
    pub mfa_level: u8,
    /// When paused invites and DMs resume, in Unix seconds.
    pub invites_paused_until: Option<u64>,
    pub dms_paused_until: Option<u64>,
    /// The emoji slots its boosts add to each kind's 50, when Discord says.
    pub extra_emoji_slots: Option<u16>,
    /// The text channel Activity Alerts go to, by its Discord id.
    pub safety_alerts_channel: Option<String>,
    /// A Community server's rules channel and the channel Discord's
    /// updates go to, by their Discord ids, and its primary language.
    pub rules_channel: Option<String>,
    pub updates_channel: Option<String>,
    pub locale: String,
    /// What its invites' embeds say of it.
    pub description: String,
    /// The widget, as Engagement fetches it beside the rest; none
    /// elsewhere, or when Discord didn't send it.
    pub widget: Option<ServerWidget>,
    /// Its Custom Invite Link's code, and how many joined by it, which
    /// Boost Perks fetches beside the rest when the server has one.
    pub vanity_code: Option<String>,
    pub vanity_uses: Option<u64>,
    /// The colour its official messages show in, 0xrrggbb, when it has
    /// chosen one.
    pub official_color: Option<u32>,
    /// The whole server is age-restricted.
    pub age_restricted: bool,
}

/// The feature of a server whose new members agree to its rules, or fill
/// in its form, before they take part.
pub const RULES_GATE: &str = "MEMBER_VERIFICATION_GATE_ENABLED";

/// How people come into a Discord server.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum JoinWay {
    /// With an invite.
    #[default]
    Invite,
    /// With an application its moderators approve.
    Apply,
    /// Anyone, from Server Discovery.
    Discoverable,
}

/// Access's settings, from the guild object and its member verification.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AccessSettings {
    pub way: JoinWay,
    /// New members agree to `rules` first.
    pub rules_on: bool,
    pub rules: Vec<String>,
    /// How many questions an application asks beside the rules.
    pub questions: usize,
    pub age_restricted: bool,
}

impl GuildSettings {
    /// How people join it, as its features say.
    pub fn join_way(&self) -> JoinWay {
        if self.has("DISCOVERABLE") {
            JoinWay::Discoverable
        } else if self.has("MEMBER_VERIFICATION_MANUAL_APPROVAL") {
            JoinWay::Apply
        } else {
            JoinWay::Invite
        }
    }

    /// Whether Discord gives the server a feature.
    pub fn has(&self, feature: &str) -> bool {
        self.features.iter().any(|known| known == feature)
    }
}

/// A Discord server's profile, as Server Profile shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerProfile {
    pub name: String,
    pub description: String,
    /// The address of its icon, when it has one; see
    /// [`DiscordCommand::Pictures`].
    pub icon: Option<String>,
    /// Its banner's colour, `#rrggbb`; none for its icon's.
    pub banner: Option<String>,
    pub traits: Vec<ServerTrait>,
    /// Who sees the profile: 1 anyone, 2 only members, 3 anyone, with
    /// recruiting on; none when Discord didn't say.
    pub visibility: Option<u8>,
    /// Listed in Server Discovery, which keeps the profile public.
    pub discoverable: bool,
    pub members: Option<u64>,
    pub online: Option<u64>,
    /// When the server was made, in Unix milliseconds.
    pub created_ms: u64,
}

/// A trait of a server's profile: an emoji, a custom one by id or a Unicode
/// one by its shortcode's name, and its words.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerTrait {
    pub emoji_id: Option<String>,
    pub emoji: Option<String>,
    pub animated: bool,
    pub label: String,
}

/// A Discord server's tag, as its settings' Server Tag shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TagSettings {
    /// Its 2 to 4 letters, or none while it has no tag.
    pub tag: Option<String>,
    /// Discord's badge type, 0 for the sword.
    pub badge: u8,
    /// The badge's two colours, as `#rrggbb`, when set.
    pub primary: Option<String>,
    pub secondary: Option<String>,
    /// The address of the badge's picture as Discord drew it; see
    /// [`DiscordCommand::Pictures`].
    pub badge_url: Option<String>,
    /// The badge packs its boosts unlock: its features that start
    /// `GUILD_TAGS_BADGE_PACK_`, from the guild object.
    pub packs: Vec<String>,
    /// The server's profile is private: the tag's card doesn't show it.
    pub private: bool,
}

/// What saving a page of a Discord server's settings changes: each field
/// that does.
#[derive(Clone, Debug)]
pub enum ServerSettingsChange {
    Profile {
        name: Option<String>,
        description: Option<String>,
        /// A new icon, or `None` to remove it.
        icon: Option<Option<PickedPicture>>,
        /// The banner's colour, or `None` for its icon's.
        banner: Option<Option<String>>,
        /// Every trait, in order.
        traits: Option<Vec<ServerTrait>>,
        visibility: Option<u8>,
    },
    /// Engagement's and Boost Perks', saved with `PATCH /guilds/{id}`.
    Guild {
        /// A channel by its Discord id, or `None` for none.
        system_channel: Option<Option<String>>,
        system_flags: Option<u64>,
        default_notifications: Option<u8>,
        afk_channel: Option<Option<String>>,
        afk_timeout: Option<u32>,
        banner: Option<Option<PickedPicture>>,
        splash: Option<Option<PickedPicture>>,
        progress_bar: Option<bool>,
        verification_level: Option<u8>,
        explicit_content_filter: Option<u8>,
        /// Engagement's Server Widget, saved with `PATCH
        /// /guilds/{id}/widget`.
        widget: Option<ServerWidget>,
        /// Boost Perks' Custom Invite Link, `None` to take it off, saved
        /// with `PATCH /guilds/{id}/vanity-url`.
        vanity: Option<Option<String>>,
    },
    /// Server Tag's, saved with `PATCH /guilds/{id}/profile`: the tag with
    /// its badge and colours, or none to take it off.
    Tag(Option<TagChange>),
    /// Official Messages': the colour official messages show in, 0xrrggbb,
    /// or none for Discord's default; saved with `PATCH /guilds/{id}`.
    OfficialColor(Option<u32>),
    /// Enable Community's or Community Overview's, saved with `PATCH
    /// /guilds/{id}`.
    Community(Box<CommunityChange>),
    /// The Welcome Screen whole, saved with `PATCH
    /// /guilds/{id}/welcome-screen`.
    WelcomeScreen(WelcomeScreen),
    /// Onboarding whole, saved with `PUT /guilds/{id}/onboarding`.
    Onboarding(OnboardingSetup),
    /// Access's: whether new members agree to the rules and the rules
    /// whole, saved with `PATCH /guilds/{id}/member-verification`, and
    /// whether the server is age-restricted, with `PATCH /guilds/{id}`.
    Access {
        rules: Option<(bool, Vec<String>)>,
        age_restricted: Option<bool>,
    },
    /// What Server Template does at once.
    Template(TemplateAction),
    /// Whether moderators need two-factor authentication, 1, or not, 0,
    /// saved with `POST /guilds/{id}/mfa`.
    MfaLevel(u8),
    /// What Safety Setup keeps in the server's features (whether Activity
    /// Alerts are on, whether only administrators prune), saved with `PATCH
    /// /guilds/{id}` as the whole list, and the channel the alerts go to,
    /// each when it changes.
    SafetyFeatures {
        features: Option<Vec<String>>,
        channel: Option<String>,
    },
    /// Roles': the roles that move, as `(id, position)`, then the open
    /// role, if it changed.
    Roles {
        positions: Vec<(String, i64)>,
        role: Option<Box<RoleChange>>,
    },
}

/// A server tag as Server Tag saves it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TagChange {
    pub tag: String,
    pub badge: u8,
    /// `#rrggbb`, or none for the badge's own colours.
    pub primary: Option<String>,
    pub secondary: Option<String>,
}

/// This account's profile as its editor shows it, in a Discord server or
/// its main one: what it set, each empty where it goes by `fallback`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnProfile {
    /// The server nickname, or the display name.
    pub name: String,
    pub pronouns: String,
    pub bio: String,
    /// The addresses of its avatar and banner, when set; see
    /// [`DiscordCommand::Pictures`].
    pub avatar: Option<String>,
    pub banner: Option<String>,
    /// The main profile's banner colour; a server has none of its own.
    pub accent: Option<u32>,
    /// What shows where a field is empty: in a server, the main profile;
    /// in the main profile, the username and Discord's default avatar.
    pub fallback: Profile,
}

/// A picture of a profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfilePicture {
    Avatar,
    Banner,
}

/// How the files the profile editor's cropper writes begin.
const CUT: &str = "backcord-cut-";

/// Where the cropper writes a picture, a `kind` ("avatar", "banner") cut
/// just now, until it's read. Those left there unread go first.
pub fn cut_file(kind: &str, extension: &str) -> PathBuf {
    remove_old_cuts(&std::env::temp_dir(), std::time::SystemTime::now());
    cut_path(kind, extension)
}

/// [`cut_file`]'s path alone, for the window's thread: the folder isn't
/// read.
pub(crate) fn cut_path(kind: &str, extension: &str) -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    std::env::temp_dir().join(format!("{CUT}{kind}-{stamp}.{extension}"))
}

/// Removes [`cut_file`]'s in `folder` an hour old: never read, as the cropper
/// or BACKCORD was closed meanwhile, or the disk was full.
fn remove_old_cuts(folder: &std::path::Path, now: std::time::SystemTime) {
    const OLD: std::time::Duration = std::time::Duration::from_secs(60 * 60);
    for file in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let ours = file
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with(CUT));
        let old = || {
            let written = file.metadata().and_then(|file| file.modified());
            written.is_ok_and(|written| now.duration_since(written).is_ok_and(|age| age > OLD))
        };
        if ours && old() {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

#[cfg(test)]
mod cut_file_tests {
    use super::*;

    #[test]
    fn a_cut_left_behind_goes_after_an_hour() {
        let folder = tempfile::tempdir().unwrap();
        let cut = folder.path().join(format!("{CUT}avatar-1.gif"));
        let other = folder.path().join("avatar-1.gif");
        std::fs::write(&cut, "cut").unwrap();
        std::fs::write(&other, "other").unwrap();
        let now = std::time::SystemTime::now();
        remove_old_cuts(folder.path(), now);
        assert!(cut.exists());
        let later = now + std::time::Duration::from_secs(2 * 60 * 60);
        remove_old_cuts(folder.path(), later);
        assert!(!cut.exists() && other.exists());
        assert!(is_cut(&cut_file("avatar", "gif")));
        assert!(!is_cut(&cut), "of another folder");
    }
}

/// Whether `path` is one of [`cut_file`]'s.
pub fn is_cut(path: &std::path::Path) -> bool {
    path.parent() == Some(std::env::temp_dir().as_path())
        && path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with(CUT))
}

/// A picture chosen for a profile: the file Discord takes, by its type and
/// bytes, and a preview at the size the editor shows it.
#[derive(Clone, Debug)]
pub struct PickedPicture {
    pub mime: &'static str,
    pub data: Arc<[u8]>,
    pub preview: Arc<Picture>,
    /// For a new emoji, what its dialog crops, zooms and turns (Emoji
    /// Studio); `data` and `preview` are its first cut.
    pub studio: Option<Arc<crate::emoji_studio::EmojiSource>>,
}

/// What changes in this account's profile: each field that does, a
/// picture to `None` to go by [`OwnProfile::fallback`] again, as an empty
/// text does.
#[derive(Clone, Debug, Default)]
pub struct ProfileChange {
    /// The server nickname, or the display name.
    pub name: Option<String>,
    pub pronouns: Option<String>,
    pub bio: Option<String>,
    pub avatar: Option<Option<PickedPicture>>,
    pub banner: Option<Option<PickedPicture>>,
    /// The main profile's banner colour, `None` for Discord's default.
    pub accent: Option<Option<u32>>,
    /// The main profile's two theme colours, `None` for none.
    pub theme: Option<Option<[u32; 2]>>,
    /// The main profile's name style, `None` for none.
    pub name_style: Option<Option<NameStyle>>,
    /// The server whose tag the main profile wears, `None` for no tag.
    pub primary_server: Option<Option<String>>,
    /// The custom typing indicator (Nitro), `None` for Discord's own line.
    pub typing_style: Option<Option<TypingStyle>>,
    /// One of the last avatars to wear again, by its id: the main profile's.
    pub recent_avatar: Option<String>,
    /// The lists of games that change on the main profile's board.
    pub board: Vec<BoardChange>,
}

/// A change to how the Discord account stands with someone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelationshipChange {
    Unfriend,
    Block,
    Unblock,
    /// Discord hides an ignored user's messages and quiets their DMs, and
    /// doesn't tell them.
    Ignore,
    Unignore,
}

/// A change to a member of a Discord server, which their server's
/// permissions and role hierarchy allow; see
/// [`crate::application::Application::member_choices`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemberChange {
    /// Their nickname in the server; empty resets it.
    Nickname(String),
    /// Give them a role, or take it away.
    Role {
        role: String,
        add: bool,
    },
    /// Time them out until then, in Unix milliseconds, or with none end
    /// their timeout. The reason goes to the server's audit log.
    Timeout {
        until_ms: Option<u64>,
        reason: String,
    },
    Kick {
        reason: String,
    },
    /// Ban them, deleting what they wrote in the last `delete_seconds`.
    Ban {
        delete_seconds: u32,
        reason: String,
    },
    /// Mute or deafen them in the server's voice channels, or undo it.
    ServerMute(bool),
    ServerDeafen(bool),
    /// Move them to another voice channel of the server, by its room id,
    /// or with none disconnect them from voice.
    Move(Option<String>),
}

/// What a paced bulk action ([`DiscordCommand::Paced`]) does, which sets
/// how far apart its steps go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PacedKind {
    /// Deletes messages.
    Delete,
    /// Moves members to another voice channel.
    Move,
    /// Changes members otherwise: mutes, deafens, disconnects them, ends
    /// their timeouts.
    Members,
}

/// One step of a paced bulk action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PacedStep {
    /// Delete a Discord message, by its room and item; `scrub` edits it to
    /// a dot first, as Clean Delete does.
    Delete {
        room: String,
        item: String,
        scrub: bool,
    },
    /// Change a member of a Discord server, by its server id.
    Member {
        server: String,
        user: String,
        change: MemberChange,
    },
}

/// How long a Discord DM, server, channel or category stays muted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Muting {
    Off,
    Minutes(u32),
    /// Until it's unmuted.
    Always,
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
            | Command::TuneVoiceMessage(_)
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
            Command::Recover(_) | Command::RefreshTrust | Command::RetrySync | Command::Logout => {
                Route::Matrix
            }
        }
    }
}

/// What fell short of a forward to one conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForwardFailure {
    /// The message wasn't forwarded there, and why.
    Forward(String),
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

pub enum Event {
    /// Auto-bump's status changed; see [`AutoBumpStatus`].
    AutoBump(AutoBumpStatus),
    /// A bot answered an interaction with a form, as Discord sent it, with
    /// the interaction's `nonce`.
    InteractionModal(serde_json::Value),
    /// Discord or the bot refused the interaction with this nonce, and why,
    /// in words to show.
    InteractionFailed {
        nonce: String,
        reason: String,
    },
    /// The bot answered the interaction with this nonce.
    InteractionSucceeded(String),
    /// Discord took the interaction with this nonce but said nothing more of
    /// it in time, as across a reconnect.
    InteractionSettled(String),
    /// Discord passed the interaction with this nonce to its app, which gave
    /// it `id`: the answer's message names it in `interaction_metadata`
    /// ([`ChatMessage::interaction`]), which ends a command's "Sending
    /// command…" row.
    InteractionCreated {
        nonce: String,
        id: String,
    },
    /// The commands of `room`'s indexes, its server's or DM's merged with
    /// the account's own, or why they couldn't be fetched. Which of them
    /// the person may use there is `Application::slash_commands`'s to say.
    CommandIndex {
        room: String,
        index: Result<Arc<CommandIndex>, String>,
    },
    /// A server's command index is out of date, and those of the DMs with
    /// its bots, or with none every index: the next use asks again.
    CommandIndexChanged {
        guild: Option<String>,
    },
    /// An app's choices for the option being typed, for the autocomplete
    /// with this nonce, the newest, as Discord sent them: `{name, value}`
    /// each.
    AutocompleteChoices {
        nonce: String,
        choices: serde_json::Value,
    },
    /// The GIF picker's home, or why it couldn't load.
    GifCategories(Result<(Vec<GifCategory>, Option<Gif>), String>),
    /// GIFs for a search, or with `None` those trending, or why not.
    Gifs {
        query: Option<String>,
        result: Result<Vec<Gif>, String>,
    },
    GifSuggestions {
        query: String,
        terms: Vec<String>,
    },
    /// The account's favourite GIFs, all of them, as fetched or as another
    /// client changed them; or why they couldn't be fetched.
    FavoriteGifs(Result<Vec<FavoriteGif>, String>),
    /// The favourite GIFs as BACKCORD last saw them, to show until Discord's
    /// come.
    KeptFavoriteGifs(Vec<FavoriteGif>),
    /// The Discord servers and channels the account used, by id, as fetched
    /// or as another client counted them; or why they couldn't be fetched.
    PlacesUsed(Result<Vec<(String, PlaceUses)>, String>),
    /// The app commands the account used, by Discord's key for each, as
    /// fetched or as another client counted them; or why they couldn't be
    /// fetched.
    CommandsUsed(Result<Vec<(String, PlaceUses)>, String>),
    /// The account's favourite emoji and the emoji it uses, as fetched or as
    /// another client changed them.
    DiscordEmojis(DiscordEmojis),
    /// A GIF's picture, or none when it failed.
    GifPicture {
        url: String,
        picture: Option<Arc<Picture>>,
    },
    /// Discord's default sticker packs, or why they couldn't be fetched.
    StickerPacks(Result<Vec<StickerCollection>, String>),
    /// The default sticker packs BACKCORD kept, to show until Discord's come.
    KeptStickerPacks(Vec<StickerCollection>),
    /// A sticker's picture for the picker's tile, or none when it failed.
    StickerPicture {
        url: String,
        picture: Option<Arc<Picture>>,
    },
    /// A sticker was sent, or why it couldn't be.
    StickerSent {
        room: String,
        result: Result<(), String>,
    },
    Voice(voice::State),
    /// A profile [`DiscordCommand::Profile`] asked for, or why Discord didn't
    /// give it; with the room it was asked for in, whose server's profile it
    /// is. None for this account's main one, which its editor read.
    Profile {
        room: Option<String>,
        user: String,
        result: Result<Profile, String>,
    },
    /// The badges of a profile [`Event::Profile`] brought, now with the levels
    /// their tooltips show, which Discord answers after the profile.
    BadgeLevels {
        user: String,
        badges: Vec<ProfileBadge>,
    },
    /// The layers of a profile effect a [`Profile::effect`] names.
    ProfileEffect(Arc<ProfileEffect>),
    /// The layers of the frame of `user`'s profile, which the shop
    /// described after [`Event::Profile`] came.
    ProfileFrame {
        user: String,
        frame: Arc<[ProfileFrameLayer]>,
    },
    /// The Activity panel's feed, in Discord's order; empty if it can't be had.
    ActivityFeed(Arc<[FeedEntry]>),
    /// It's time to ask for the Activity panel's feed again.
    ActivityFeedDue,
    /// The link [`DiscordCommand::ActivityButton`] asked for.
    ActivityButton(String),
    /// How joining an invite's game went, by the invite's message.
    GameJoined {
        invite: Arc<GameInvite>,
        result: Result<GameJoin, String>,
    },
    /// Asking to join didn't go.
    AskedToJoin(String),
    /// How a Listen Along went, by the invite's message when it came from
    /// a card.
    ListenedAlong {
        message: Option<String>,
        result: Result<ListenAlong, String>,
    },
    /// Inviting to listen along didn't go.
    ListenInviteFailed(String),
    /// What Discord answered [`DiscordCommand::DeveloperToolsDev`], under its key.
    DeveloperToolsDev {
        key: String,
        body: Result<serde_json::Value, String>,
    },
    /// What [`DiscordCommand::ChannelExtrasRead`] read, under its key.
    ChannelExtrasRead {
        key: String,
        body: Result<serde_json::Value, String>,
    },
    /// How [`DiscordCommand::Hypesquad`] went: the house asked for, and
    /// what Discord said when it refused.
    HypesquadSet {
        house: Option<u8>,
        error: Option<String>,
    },
    /// What Discord answered a [`DiscordCommand::Games`]: the games found
    /// or named, without those it doesn't know, or why not.
    Games {
        ask: GameAsk,
        games: Result<Vec<GameInfo>, String>,
    },
    /// The answer to [`DiscordCommand::ActivityPeople`].
    ActivityPeople {
        room: String,
        people: Arc<[FeedPerson]>,
    },
    /// The wishlist [`DiscordCommand::Wishlist`] asked for, as it turned out.
    Wishlist {
        id: String,
        wishlist: Wishlist,
    },
    /// What [`DiscordCommand::Wardrobe`] found.
    Wardrobe(Wardrobe),
    /// What [`DiscordCommand::OwnBadges`] found.
    OwnBadges(OwnBadges),
    /// What [`DiscordCommand::RecentAvatars`] found.
    RecentAvatars(RecentAvatars),
    /// How [`DiscordCommand::DeleteRecentAvatar`] went.
    RecentAvatarDeleted {
        id: String,
        result: Result<(), String>,
    },
    /// What [`DiscordCommand::BoardGames`] found for `query`.
    BoardGames {
        query: String,
        games: Result<Vec<ProfileGame>, String>,
    },
    /// What [`DiscordCommand::FriendSuggestions`] found.
    FriendSuggestions(Result<Vec<FriendSuggestion>, String>),
    /// FRIEND_SUGGESTION_CREATE: Discord suggests someone else as a friend.
    FriendSuggested(FriendSuggestion),
    /// FRIEND_SUGGESTION_DELETE: it no longer suggests them, by user id.
    FriendSuggestionGone(String),
    /// How [`DiscordCommand::AnswerSuggestion`] went.
    SuggestionAnswered {
        user: String,
        add: bool,
        result: Result<(), String>,
    },
    /// What [`DiscordCommand::Badges`] found.
    Badges {
        user: Option<String>,
        result: BadgesAnswer,
    },
    /// How [`DiscordCommand::ArrangeBadges`] went.
    BadgesArranged(Result<(), String>),
    /// What [`DiscordCommand::ExplorePage`] found.
    /// `saved`: DISBOARD didn't answer, and these are the servers kept
    /// from before.
    ExplorePage {
        source: usize,
        result: Result<Vec<ExploreServer>, String>,
        saved: bool,
    },
    /// What [`DiscordCommand::ExploreInvite`] found: an invite's code, or
    /// none when the server offers no public one.
    ExploreInvite {
        guild: String,
        result: Result<Option<String>, String>,
    },
    /// What [`DiscordCommand::Membership`] found.
    Membership {
        server: String,
        result: Result<Membership, String>,
    },
    /// How [`DiscordCommand::SendMemberForm`] went: whether the account is
    /// in now, rather than waiting for the server's moderators.
    MemberFormSent {
        server: String,
        result: Result<bool, String>,
    },
    /// How [`DiscordCommand::AnswerOnboarding`] went.
    OnboardingAnswered {
        server: String,
        result: Result<(), String>,
    },
    /// How [`DiscordCommand::WithdrawApplication`] went.
    ApplicationWithdrawn {
        server: String,
        result: Result<(), String>,
    },
    /// A server's boosts, or why they didn't come.
    ServerBoosts {
        server: String,
        result: Result<ServerBoosts, String>,
    },
    /// A server's Server Guide, none when it has none.
    ServerGuide {
        server: String,
        result: Result<Option<ServerGuide>, String>,
    },
    /// How [`DiscordCommand::Wear`] went.
    Worn {
        kind: CollectibleKind,
        result: Result<(), String>,
    },
    /// The address of `user`'s live stream's preview, or none yet.
    StreamPreview {
        user: String,
        url: Option<String>,
    },
    /// The board [`DiscordCommand::ProfileBoard`] named, with what Discord
    /// didn't say left as it was.
    ProfileBoard {
        user: String,
        widgets: Vec<ProfileWidget>,
    },
    /// What [`DiscordCommand::ProfileRecent`] found; nothing if Discord didn't say.
    ProfileRecent {
        user: String,
        recent: Vec<RecentActivity>,
    },
    /// The profile BACKCORD kept of someone [`DiscordCommand::Profile`] asked
    /// for, to show until [`Event::Profile`] comes.
    KeptProfile {
        user: String,
        profile: Profile,
    },
    /// Someone whose profile was fetched lately changed how they show, or
    /// this account anything of its own: what's open of it is out of date.
    ProfileChanged {
        user: String,
    },
    /// The colours of someone's profile [`DiscordCommand::CallProfiles`]
    /// fetched: its theme's two, or its own one.
    ProfileColours {
        user: String,
        theme: Option<[u32; 2]>,
        accent: Option<u32>,
    },
    /// Discord's servers, voice channels and who is in them.
    #[cfg(feature = "discord")]
    Discord(Arc<backcord_discord::service::Snapshot>),
    /// The video [`Command::PlayVideo`] plays, as it changes; none once it stops.
    Video(Option<Video>),
    /// The voice message [`Command::PlayVoiceMessage`] plays, as it
    /// changes; none once it stops.
    VoiceMessage(Option<VoicePlayback>),
    /// An image [`Command::ViewImage`] asked for, or why it can't show.
    Image {
        room: String,
        item: String,
        index: usize,
        picture: Result<Arc<Picture>, &'static str>,
    },
    /// A new message to notify the person of.
    Notify(Notification),
    /// The author's picture of the [`Event::Notify`] that comes next, which
    /// it waits for; and the end of that wait.
    NotifyPicture(String),
    NotifyDue(String),
    /// Every message of this account's that Discord doesn't have yet, as
    /// that changes.
    Unsent(Arc<Vec<UnsentMessage>>),
    /// A message this account sent in `room` failed to send: what it said.
    SendFailed {
        room: String,
        body: String,
    },
    /// The attachment's link [`DiscordCommand::AttachmentLink`] asked for,
    /// and what for.
    AttachmentLink(String, LinkUse),
    /// A message sent with [`SendOptions::report`] reached Discord, or
    /// didn't.
    SendEnded {
        report: u64,
        sent: bool,
    },
    /// A role's name, colour and the members known to have it.
    RoleMembers {
        room: String,
        role: String,
        name: String,
        color: Option<u32>,
        members: Vec<ChatMember>,
    },
    /// People to start a DM with, from Discord or from Matrix.
    People {
        query: String,
        discord: bool,
        people: Vec<Contact>,
    },
    /// The DM [`Command::StartDm`] asked for, by room id, or why it couldn't start.
    DmStarted(Result<String, String>),
    /// Whether [`DiscordCommand::OpenThread`] learned of the thread, which
    /// lists once the next snapshot comes, or why not.
    ThreadOpened {
        room: String,
        result: Result<(), String>,
    },
    /// Whether [`DiscordCommand::AddFriend`]'s request went: to whom, or why not.
    FriendAdded(Result<String, String>),
    /// [`DiscordCommand::Note`]'s note, empty for none, or why it didn't come.
    Note {
        user: String,
        result: Result<String, String>,
    },
    /// [`DiscordCommand::Inbox`]'s messages, or why they didn't come.
    Inbox {
        mentions: bool,
        filter: MentionFilter,
        result: Result<Vec<InboxMessage>, String>,
    },
    /// [`DiscordCommand::ForYou`]'s items, the newest first, or why they
    /// didn't come.
    ForYou(Result<Vec<ForYou>, String>),
    /// [`DiscordCommand::Bookmarks`]'s bookmarks, the newest first, or why
    /// they didn't come.
    Bookmarks(Result<Vec<Bookmark>, String>),
    /// Whether [`DiscordCommand::Bookmark`] bookmarked `item` (or took its
    /// bookmark away, as `saved` says), or why not.
    Bookmarked {
        item: String,
        saved: bool,
        due_at: Option<u64>,
        result: Result<(), String>,
    },
    /// SAVED_MESSAGE_CREATE or SAVED_MESSAGE_DELETE: the message `item` was
    /// bookmarked or given a reminder (`saved`), or that was taken away,
    /// here or on another of the account's devices.
    SavedMessage {
        item: String,
        saved: Option<Bookmark>,
    },
    /// Whether [`DiscordCommand::SetNote`] or [`DiscordCommand::SetNickname`]
    /// saved it, or why not.
    PersonSaved(Result<(), String>),
    /// Whether [`DiscordCommand::SetCustomStatus`] changed it, or why not,
    /// for what asked for it.
    CustomStatusSet(StatusFrom, Result<(), String>),
    /// Whether [`DiscordCommand::SetStatus`] changed it, or why not.
    StatusSet(Result<(), String>),
    /// Whether [`DiscordCommand::ShowGame`] changed it, or why not.
    ShowGameSet {
        /// What it was to change to.
        shown: bool,
        result: Result<(), String>,
    },
    /// Whether [`DiscordCommand::Privacy`] changed them, or why not.
    PrivacySet(Result<(), String>),
    /// Whether [`DiscordCommand::SoundboardVolume`] changed it, or why not.
    SoundboardVolumeSet(Result<(), String>),
    /// Whether [`DiscordCommand::SaveSound`] saved the sound, by its name.
    SoundSaved {
        name: String,
        result: Result<(), String>,
    },
    /// Whether [`DiscordCommand::HideStreamPreviews`] changed it, or why not.
    StreamPreviewsSet(Result<(), String>),
    /// Whether [`DiscordCommand::ClipsVoice`] changed it, or why not.
    ClipsVoiceSet(Result<(), String>),
    /// [`DiscordCommand::SoundCatalog`]'s sounds, in groups as the
    /// soundboard shows them, or why they didn't come.
    SoundCatalog(Result<Arc<[crate::voice::SoundGroup]>, String>),
    /// Whether [`DiscordCommand::SetJoinSound`] changed it, or why not.
    JoinSoundSet(Result<(), String>),
    /// [`DiscordCommand::Unlink`] forgot the account.
    DiscordUnlinked,
    /// The Discord accounts kept to switch to.
    SavedAccounts(Vec<SavedAccount>),
    /// The Discord accounts Discord signed out of this device, for the
    /// sign-in screen to offer again.
    SignedOutAccounts(Vec<SignedOutAccount>),
    /// [`DiscordCommand::Switch`] put another account in place, which
    /// connects when `restart`; else the sign-in shows.
    AccountSwitched {
        restart: bool,
        /// Why the switch didn't happen, in English, to say once the
        /// account it stayed on is back.
        failed: Option<String>,
    },
    /// [`DiscordCommand::Pins`]'s messages, the latest pinned first, or why
    /// they didn't come.
    Pins {
        room: String,
        result: Result<Vec<ChatMessage>, String>,
    },
    /// Discord didn't unpin `item`, as an [`Event::RoomError`] says: it's
    /// still pinned.
    UnpinRefused {
        room: String,
        item: String,
    },
    /// [`DiscordCommand::StartThread`]'s thread, by room id, in the channel
    /// `room`, or why it didn't start.
    ThreadStarted {
        room: String,
        result: Result<String, String>,
    },
    /// [`DiscordCommand::PostInForum`]'s post, by room id, in the forum
    /// `room`, or why it wasn't made.
    ForumPosted {
        room: String,
        result: Result<String, String>,
    },
    /// [`DiscordCommand::Threads`]'s page, and whether Discord has more
    /// after it, or why it didn't come.
    Threads {
        room: String,
        query: Option<String>,
        offset: u32,
        result: Result<(Vec<ListedThread>, bool), String>,
        /// In a forum, its posts' first messages.
        starters: PostStarters,
    },
    /// [`DiscordCommand::Posts`]'s first messages in the forum `room`, or
    /// why they didn't come, with the `posts` it asked for.
    Posts {
        room: String,
        posts: Vec<String>,
        result: Result<PostStarters, String>,
    },
    /// What [`DiscordCommand::Search`] came to, or why it couldn't search.
    Found {
        place: String,
        query: String,
        sort: SearchSort,
        offset: u32,
        result: Result<Searched, String>,
    },
    /// The open Discord channel's topic, when it opens and when it changes;
    /// none when it has none.
    Topic {
        room: String,
        topic: Option<Arc<Topic>>,
    },
    /// The group [`DiscordCommand::AddToGroup`] made or added to, by room id,
    /// or why it couldn't.
    GroupChanged(Result<String, String>),
    /// A Discord channel's settings [`DiscordCommand::ChannelSettings`]
    /// asked for, by its room id, or why they didn't come.
    ChannelLoaded {
        room: String,
        result: Result<ChannelSettings, String>,
    },
    /// Whether Discord made, changed or deleted the channel a dialog asked
    /// it to: the room id of one it made, or why it didn't.
    ChannelSaved(Result<Option<String>, String>),
    /// Whether Discord published the message [`DiscordCommand::Publish`]
    /// asked it to, or why not.
    Published(Result<(), String>),
    /// Whether Discord followed the announcement channel
    /// [`DiscordCommand::FollowAnnouncements`] asked it to, or why not.
    FollowedAnnouncements(Result<(), String>),
    /// The voice regions [`DiscordCommand::VoiceRegions`] asked for, by
    /// server id; none when Discord didn't say.
    VoiceRegions {
        server: String,
        regions: Vec<VoiceRegion>,
    },
    /// Whether Discord took a forum's tags, by the forum's room id, or why
    /// not.
    ForumTagsSaved {
        room: String,
        result: Result<(), String>,
    },
    /// Whether Discord took a [`DiscordCommand::ChangeOverwrites`], or why
    /// not.
    OverwritesChanged {
        room: String,
        result: Result<(), String>,
    },
    /// The members [`DiscordCommand::OverwriteNames`] asked about, named.
    OverwriteNames {
        room: String,
        members: Vec<RoleMember>,
    },
    /// This account's profile in a Discord server, by its server id, or
    /// its main profile, as [`DiscordCommand::OwnProfile`] asked, or why
    /// Discord didn't give it.
    OwnProfile {
        server: Option<String>,
        result: Result<OwnProfile, String>,
    },
    /// The picture [`DiscordCommand::ProfilePicture`] read, from `path`, or
    /// why it can't be one.
    ProfilePicture {
        kind: ProfilePicture,
        path: PathBuf,
        result: Result<PickedPicture, String>,
    },
    /// Whether Discord took the change to this account's profile in a
    /// server, or its main one, or why not.
    ProfileSaved {
        server: Option<String>,
        result: Result<(), String>,
    },
    /// Discord holds a request back until this account confirms with
    /// two-factor authentication, by one of `methods` in Discord's order;
    /// [`DiscordCommand::FinishMfa`] or [`DiscordCommand::CancelMfa`]
    /// answers it by `id`.
    MfaRequired {
        id: u64,
        methods: Vec<MfaMethod>,
    },
    /// Whether Discord took a confirmation, or why not; the prompt stays
    /// open for another try when it didn't.
    MfaFinished {
        id: u64,
        result: Result<(), String>,
    },
    /// Where Discord texted a code for a prompt, or why it didn't.
    MfaTexted {
        id: u64,
        result: Result<String, String>,
    },
    /// Whether Discord made the change [`DiscordCommand::Stage`] asked.
    StageChanged {
        change: StageChange,
        result: Result<(), String>,
    },
    /// The devices signed in to this account, as
    /// [`DiscordCommand::Devices`] asked, or why Discord didn't list them.
    Devices(Result<Vec<Device>, String>),
    /// Whether Discord signed out the devices
    /// [`DiscordCommand::LogOutDevices`] named.
    DevicesLoggedOut {
        hashes: Vec<String>,
        result: Result<(), String>,
    },
    /// Whether another account has `username`.
    UsernameChecked {
        username: String,
        taken: Result<bool, String>,
    },
    /// What Discord answered [`DiscordCommand::ChangeAccount`] with.
    AccountChanged(Result<AccountAnswer, String>),
    /// What Discord answered [`AccountChange::AcceptAgreements`] with, which
    /// no dialog of My Account sent.
    AgreementsAccepted(Result<(), String>),
    /// The account as [`DiscordCommand::AccountInfo`] read it.
    AccountInfo(Result<AccountInfo, String>),
    /// The account's standing, as [`DiscordCommand::Standing`] read it.
    Standing(Result<Standing, String>),
    /// What Discord answered a [`DiscordCommand::Data`] with.
    Data(DataAnswer),
    /// What Discord answered a [`DiscordCommand::Report`] with.
    Report(ReportAnswer),
    /// What Discord answered a [`DiscordCommand::Linked`] with.
    Linked(LinkedAnswer),
    /// What Discord answered a [`DiscordCommand::Family`] with, or that a
    /// link of Family Center's may have changed.
    Family(FamilyAnswer),
    /// What Discord answered a [`DiscordCommand::Inventory`] with.
    Inventory(InventoryAnswer),
    /// What Discord answered a [`DiscordCommand::Billing`] with.
    Billing(BillingAnswer),
    /// What Discord answered a [`DiscordCommand::Shop`] with.
    Shop(ShopAnswer),
    /// What Discord answered a [`DiscordCommand::AppDirectory`] with.
    AppDirectory(DirectoryAnswer),
    /// What Discord answered a [`DiscordCommand::AppPurchase`] with.
    AppPurchase(AppPurchaseAnswer),
    /// What Discord answered a [`DiscordCommand::Quests`] with, or told of
    /// quests itself.
    Quests(crate::quests::QuestAnswer),
    /// What came of a [`DiscordCommand::BadgeFarm`].
    BadgeFarm(crate::badge_farm::FarmAnswer),
    /// How a henchman of [`DiscordCommand::Henchmen`] stands.
    Henchmen(crate::henchmen::HenchAnswer),
    /// What came of a [`DiscordCommand::Identity`].
    Identity(crate::identity::IdentityAnswer),
    /// A page of a Discord server's settings, by its server id, as
    /// [`DiscordCommand::ServerSettings`] asked, or why Discord didn't give
    /// it.
    ServerSettingsLoaded {
        server: String,
        section: SettingsSection,
        result: Result<ServerSettingsPage, String>,
    },
    /// The picture [`DiscordCommand::ServerPicture`] read, from `path`, or
    /// why it can't be one.
    ServerPicture {
        kind: ServerPicture,
        path: PathBuf,
        result: Result<PickedPicture, String>,
    },
    /// A Discord server's settings changed, by its server id, as
    /// GUILD_UPDATE gives them, for its open settings to follow.
    ServerSettingsChanged {
        server: String,
        settings: Box<GuildSettings>,
    },
    /// The page Discord took the change to a server's settings on, as it
    /// now stands, or why Discord didn't take it.
    ServerSettingsSaved {
        server: String,
        result: Result<ServerSettingsPage, String>,
    },
    /// A role was made or changed elsewhere, or by this account, as
    /// GUILD_ROLE_CREATE and GUILD_ROLE_UPDATE give it, for an open Roles
    /// to follow; its member count isn't known.
    ServerRoleChanged {
        server: String,
        role: Box<RoleDetail>,
    },
    ServerRoleDeleted {
        server: String,
        role: String,
    },
    /// Bans Discord sent for [`BansAction::More`] or [`BansAction::Search`],
    /// or why not.
    BansLoaded {
        server: String,
        searched: bool,
        result: Result<Vec<Ban>, String>,
    },
    /// The audit log page [`DiscordCommand::AuditLog`] asked for, or why
    /// Discord didn't send it.
    AuditLogLoaded {
        server: String,
        query: AuditQuery,
        result: Result<AuditLog, String>,
    },
    /// The members [`DiscordCommand::Members`] asked for, and how many
    /// match in all, or why Discord didn't send them.
    MembersFound {
        server: String,
        query: MembersQuery,
        result: Result<(Vec<ListedMember>, Option<u64>), String>,
    },
    /// Discord is indexing the server before it can search its members.
    MembersIndexing {
        server: String,
        query: MembersQuery,
    },
    /// What [`DiscordCommand::ModView`] found of a member: them as the
    /// member search lists them (none when it doesn't find them), and their
    /// newest messages in the server; or why not.
    ModViewLoaded {
        server: String,
        user: String,
        member: Result<Option<ListedMember>, String>,
        messages: Result<ModViewMessages, String>,
    },
    /// How many of [`DiscordCommand::MembersBulk`]'s members Discord took
    /// it for, those it refused, by id, and why, for the first of them.
    MembersBulkDone {
        server: String,
        action: BulkAction,
        succeeded: usize,
        failed: Vec<String>,
        why: Option<String>,
    },
    /// How many [`DiscordCommand::Prune`] counted, or kicked, or why not.
    Pruned {
        server: String,
        days: u8,
        roles: Vec<String>,
        prune: bool,
        result: Result<Option<u64>, String>,
    },
    /// What [`DiscordCommand::MembersByList`] found for its entries, or why
    /// not.
    MembersListed {
        server: String,
        entries: Vec<String>,
        result: Result<MemberLookup, String>,
    },
    /// A server's webhooks after a change, or why it failed.
    WebhooksLoaded {
        server: String,
        result: Result<Vec<Webhook>, String>,
    },
    /// A server's apps, for Bots and Apps, or why they couldn't be listed
    /// or one removed.
    ServerAppsLoaded {
        server: String,
        result: Result<Vec<ServerApp>, String>,
    },
    /// An app's commands and their permissions, by the application's id,
    /// or why they couldn't be had or saved.
    AppCommandsLoaded {
        server: String,
        app: String,
        result: Result<AppCommands, String>,
    },
    /// A channel's invites and webhooks, by its room id, or why they
    /// couldn't be listed or changed.
    ChannelInvitesLoaded {
        room: String,
        result: Result<Vec<ServerInvite>, String>,
    },
    ChannelWebhooksLoaded {
        room: String,
        result: Result<Vec<Webhook>, String>,
    },
    /// A tab of a server's Server Insights, or why it couldn't be read.
    InsightsLoaded {
        server: String,
        tab: InsightsTab,
        result: Result<Box<Insights>, String>,
    },
    /// A tab of a server's applications to join, with how many it has,
    /// or why it failed.
    ApplicationsLoaded {
        server: String,
        status: ApplicationStatus,
        result: Result<(Vec<JoinRequest>, u64), String>,
    },
    /// A server's soundboard sounds after a change, or why it failed.
    SoundsLoaded {
        server: String,
        result: Result<Vec<ServerSound>, String>,
    },
    /// What Discord made, when it wouldn't list the rest after: the page
    /// that asked, by its server or a channel's room id, adds it.
    Made {
        place: String,
        made: Box<Made>,
    },
    /// A server's invites again, or why not.
    InvitesLoaded {
        server: String,
        result: Result<Vec<ServerInvite>, String>,
    },
    /// Whether Discord revoked an invite.
    InviteRevoked {
        server: String,
        code: String,
        result: Result<(), String>,
    },
    /// When a server's paused invites and DMs now resume, or why Discord
    /// didn't pause or resume them.
    ServerPaused {
        server: String,
        result: Result<(Option<u64>, Option<u64>), String>,
    },
    /// How many of a server's members are online, and whether Discover lists
    /// it, as [`DiscordCommand::ServerPreview`] asked for the card of one of
    /// its emoji; or why Discord didn't answer.
    ServerPreview {
        server: String,
        result: Result<ServerPreview, String>,
    },
    /// What a server tag's card shows of the server it's from, as
    /// [`DiscordCommand::TagServer`] asked.
    TagServer {
        server: String,
        result: TagServerAnswer,
    },
    /// Whether what Emoji asked of Discord went, uploading or not, and the
    /// server's emoji after it, when Discord sent them.
    EmojisChanged {
        server: String,
        upload: bool,
        result: Result<(), String>,
        emojis: Option<Vec<ServerEmoji>>,
    },
    /// The same for Stickers: `form` for an upload or an edit.
    StickersChanged {
        server: String,
        form: bool,
        result: Result<(), String>,
        stickers: Option<Vec<ServerSticker>>,
    },
    /// A server's stickers changed, as GUILD_STICKERS_UPDATE gives them,
    /// for an open Stickers.
    ServerStickers {
        server: String,
        stickers: Vec<ServerSticker>,
    },
    /// What [`DiscordCommand::Automod`] did: the rule as Discord now has
    /// it (none once deleted), or why Discord refused.
    AutomodDone {
        server: String,
        did: AutomodDid,
        result: Result<Option<Box<AutomodRule>>, String>,
    },
    /// Whether Discord lifted a user's ban, or why not.
    Unbanned {
        server: String,
        user: String,
        result: Result<(), String>,
    },
    /// Someone left a server, was kicked or was banned, as
    /// GUILD_MEMBER_REMOVE says: Members in its settings and the people
    /// found by name leave them out.
    MemberLeft {
        server: String,
        user: String,
    },
    /// An application to join a server was made, reviewed or taken back
    /// anywhere, as GUILD_JOIN_REQUEST_* say, for an open Member
    /// Applications to follow: the tab it's on now, none once it's gone,
    /// and itself when Discord gave it.
    ApplicationChanged {
        server: String,
        id: String,
        status: Option<ApplicationStatus>,
        request: Option<Box<JoinRequest>>,
        /// It was just made.
        created: bool,
    },
    /// Someone was banned elsewhere, or unbanned, as GUILD_BAN_ADD and
    /// GUILD_BAN_REMOVE say, for an open Bans to follow.
    ServerBan {
        server: String,
        ban: Box<Ban>,
        banned: bool,
    },
    /// The members [`RoleAction::Members`] found holding a role, or why
    /// not.
    RoleHolders {
        server: String,
        role: String,
        result: Result<Vec<RoleMember>, String>,
        /// How many hold it, after a change to them.
        count: Option<u64>,
    },
    /// Discord refused to give a role to members (`added`), or to take it
    /// from one, and why.
    RoleMembersRefused {
        server: String,
        role: String,
        members: Vec<String>,
        added: bool,
        why: String,
    },
    /// A role's Linked Roles requirements, in their groups (a member meets
    /// any one group in full), or why not.
    RoleLinks {
        server: String,
        role: String,
        result: Result<Vec<Vec<RoleLink>>, String>,
    },
    /// The members [`RoleAction::FindMembers`] found for a text.
    RoleCandidates {
        server: String,
        query: String,
        members: Vec<RoleMember>,
    },
    /// Why [`RoleAction::FindMembers`] found nobody: it wasn't answered.
    RoleFindFailed {
        server: String,
        query: String,
        why: String,
    },
    /// The members [`RoleAction::FindHolders`] found holding a role, or why
    /// not.
    RoleSearched {
        server: String,
        role: String,
        query: String,
        result: Result<Vec<RoleMember>, String>,
    },
    /// Whether Discord unfriended or blocked someone or took a friend request
    /// off, by their user id, or closed a DM, by its room id, or why not.
    Removed {
        place: String,
        result: Result<(), String>,
    },
    /// Whether this account left a Discord server or group DM, by its
    /// server or room id, or why not.
    Left {
        place: String,
        result: Result<(), String>,
    },
    /// How many Discord group DMs [`DiscordCommand::LeaveGroups`] left, or
    /// why it didn't.
    GroupsLeft(Result<usize, String>),
    /// How many of Bulk Actions' steps Discord took, and how many it
    /// didn't.
    /// How many emoji and stickers [`DiscordCommand::CopyExpressions`]
    /// added, and why each other wasn't.
    ExpressionsCopied {
        added: usize,
        failed: Vec<String>,
    },
    /// How Delete all DMs goes.
    WipedDms(crate::application::WipeReport),
    MassDone {
        done: usize,
        failed: usize,
    },
    ClosedFound {
        hits: Vec<crate::application::ClosedHit>,
        ended: bool,
    },
    /// Whether Discord took a [`DiscordCommand::RemoveFromGroup`] or
    /// [`DiscordCommand::MakeGroupOwner`], by the group's room id and the
    /// user's id, or why not.
    GroupMemberChanged {
        room: String,
        user: String,
        result: Result<(), String>,
    },
    /// How Cancella tutto goes in a DM or server: how many of this
    /// account's messages it deleted so far, and once it `ended`, why it
    /// stopped early, if it did.
    DeletedAll {
        place: String,
        deleted: u32,
        ended: bool,
        error: Option<String>,
    },
    /// How a run of Solo media or Solo testo goes in the chat `room`: how
    /// many messages it deleted so far, and once it `ended`, the newest
    /// message it read, whether it read all it was to read, and why it
    /// stopped early, if it did.
    AutoPurged {
        room: String,
        mode: crate::auto_purge::PurgeMode,
        deleted: u32,
        ended: bool,
        newest: Option<String>,
        whole: bool,
        error: Option<String>,
    },
    /// How Backy Scanner's selective purge goes: how many of the messages
    /// listed it deleted and skipped so far, and once it `ended`, why it
    /// stopped early, if it did.
    PurgedSent {
        deleted: u32,
        skipped: u32,
        ended: bool,
        error: Option<String>,
    },
    /// How a paced bulk action ([`DiscordCommand::Paced`]) goes: of its
    /// `total` steps, how many went and how many failed so far.
    PacedProgress {
        kind: PacedKind,
        done: usize,
        failed: usize,
        total: usize,
    },
    /// A paced bulk action ended: how many of its `total` steps went, why
    /// each that failed did, and whether Stop ended it early.
    PacedDone {
        kind: PacedKind,
        done: usize,
        total: usize,
        failures: Vec<String>,
        stopped: bool,
    },
    /// How Export Chat goes in a room: how many messages came so far, and
    /// once it ended, how.
    ChatExported {
        room: String,
        messages: u32,
        end: Option<crate::chat_export::ExportEnd>,
    },
    /// Whether Discord deleted a server, or why not.
    ServerDeleted {
        server: String,
        result: Result<(), String>,
    },
    /// Whether Discord gave a server away, or why not.
    ServerTransferred {
        server: String,
        result: Result<(), String>,
    },
    /// Whether Discord emailed the code to give a server away, or why not.
    ServerPincodeSent {
        server: String,
        result: Result<(), String>,
    },
    /// The code of the invite [`DiscordCommand::CreateInvite`] made to a
    /// channel, by its room id, or why Discord made none; with the number of
    /// what asked.
    InviteMade {
        room: String,
        ask: u64,
        result: Result<String, String>,
    },
    /// Whether [`DiscordCommand::SendInvite`] sent a Discord user an
    /// invite to the channel by its room id, or why not.
    InviteSent {
        user: String,
        room: String,
        result: Result<(), String>,
    },
    /// What the invite [`DiscordCommand::ResolveInvite`] looked up by its
    /// code shows, or why Discord showed nothing.
    /// Its error starts with [`PASSING`] when asking again later may
    /// answer otherwise.
    InviteResolved {
        code: String,
        result: Result<InvitePreview, String>,
    },
    /// The message [`DiscordCommand::LinkedMessage`] looked up by its id,
    /// none when it's gone, or why Discord didn't show it (as for a channel
    /// this account can't read). It comes again once its pictures came.
    LinkedMessage {
        id: String,
        result: Result<Option<Box<ChatMessage>>, String>,
    },
    /// The address of the page with a captcha Discord asked for before
    /// joining by the invite with this code.
    JoinCaptcha {
        code: String,
        page: String,
    },
    /// The server [`DiscordCommand::JoinServer`] joined by the invite with
    /// this code, or why it didn't.
    ServerJoined {
        code: String,
        result: Result<JoinedServer, String>,
    },
    /// What the scheduled event [`DiscordCommand::ResolveEvent`] looked
    /// up by its id shows, or why Discord showed nothing.
    EventResolved {
        event: String,
        result: Result<EventPreview, String>,
    },
    /// Whether [`DiscordCommand::SetEventInterest`] marked this account
    /// `interested` in the event with this id, or why it didn't.
    EventInterestSet {
        event: String,
        interested: bool,
        result: Result<(), String>,
    },
    /// What Discord answered [`DiscordCommand::Events`].
    Events(EventsAnswer),
    /// What Discord answered [`DiscordCommand::NewServer`].
    NewServer(NewServerAnswer),
    /// What the gift [`DiscordCommand::ResolveGift`] looked up by its
    /// code shows, or why Discord showed nothing.
    GiftResolved {
        code: String,
        result: Result<GiftPreview, String>,
    },
    /// Whether [`DiscordCommand::RedeemGift`] redeemed the gift with
    /// this code, or why it didn't.
    GiftRedeemed {
        code: String,
        result: Result<(), String>,
    },
    /// What the authorization [`DiscordCommand::ResolveOAuth`] looked
    /// up by its link's query shows, or why Discord showed nothing.
    OAuthResolved {
        query: String,
        result: Result<OAuthPreview, String>,
    },
    /// The address [`DiscordCommand::AuthorizeOAuth`] sends the person
    /// to next, for the link with this query, or why it didn't.
    OAuthAuthorized {
        query: String,
        result: Result<String, String>,
    },
    /// A program on this computer asks something through Discord's local
    /// RPC server.
    Rpc(RpcAsk),
    /// The roles and groups a message in a room may mention.
    MentionGroups {
        room: String,
        groups: Vec<MentionGroup>,
    },
    /// Members whose names start with `query`, for mentioning.
    MemberMatches {
        room: String,
        query: String,
        members: Vec<ChatMember>,
    },
    /// The people found for the quick switcher's search.
    SwitcherPeople {
        query: String,
        people: Vec<SwitcherPerson>,
    },
    /// Who else is typing in a room now, by name, and the custom typing
    /// indicator of the one who does when only one does.
    Typing {
        room: String,
        names: Vec<String>,
        style: Option<TypingStyle>,
    },
    /// A picture [`DiscordCommand::Pictures`] asked for, decoded.
    Picture {
        url: String,
        picture: Arc<Picture>,
    },
    Connected {
        user: String,
        trusted: bool,
        storage: &'static str,
    },
    Rooms(RoomIndex),
    Timeline {
        room: String,
        /// Shared, so a backend can send rows that didn't change again
        /// without copying them.
        messages: Vec<Arc<ChatMessage>>,
    },
    RoomError {
        room: String,
        message: String,
    },
    /// A page of history [`Command::Earlier`], [`Command::Later`] or
    /// [`Command::Around`] asked for, or a Discord channel's newest, is in
    /// the room's timeline, or why there's none.
    HistoryLoaded {
        room: String,
        direction: Direction,
        history: History,
    },
    /// The open room's joined members, by role and then name.
    Members {
        room: String,
        members: Result<Vec<ChatMember>, &'static str>,
    },
    /// The send queue accepted or refused a message; delivery shows on its timeline item.
    SendResult {
        room: String,
        body: String,
        result: Result<(), &'static str>,
    },
    EditResult {
        room: String,
        item: String,
        result: Result<(), String>,
    },
    /// [`Command::Reactors`]'s page, or [`Command::Voters`]', or why it
    /// didn't come.
    Reactors {
        room: String,
        item: String,
        key: String,
        after: Option<String>,
        limit: u32,
        result: Result<Vec<Reactor>, String>,
    },
    /// [`Command::SendPoll`]'s poll went up in `room`, or why it didn't.
    PollPosted {
        room: String,
        result: Result<(), String>,
    },
    /// A message was forwarded to `room`, with the message added to it, or
    /// what fell short.
    Forwarded {
        room: String,
        result: Result<(), ForwardFailure>,
    },
    /// A draft saved by an earlier run.
    Draft {
        room: String,
        body: String,
    },
    /// Another BACKCORD on this login changed the draft this one knew as
    /// `was`, or with an empty `body` sent or cleared it.
    DraftElsewhere {
        room: String,
        was: String,
        body: String,
    },
    Saved {
        room: String,
        name: String,
        result: Result<(), &'static str>,
    },
    /// The picture [`Command::CopyAttachment`] downloaded: the file as it
    /// came, for the clipboard; or why it couldn't.
    Copied(Result<Vec<u8>, &'static str>),
    /// The start of the file [`Command::PreviewFile`] downloaded, as
    /// [`file_preview_text`] keeps it, or why there's none.
    FilePreview {
        item: String,
        index: usize,
        text: Result<(String, bool), &'static str>,
    },
    /// PDF Preview's pages of the file [`Command::PreviewFile`] downloaded,
    /// and how many it has, or why there are none.
    FilePages {
        item: String,
        index: usize,
        pages: Result<(Vec<Arc<Picture>>, usize), &'static str>,
    },
    Trust {
        trusted: bool,
        error: Option<&'static str>,
    },
    Sync(bool),
    Error(String),
    /// The backend's actor stopped though a login is kept (it panicked, or
    /// Discord couldn't start yet) and starts again by itself shortly:
    /// why, and when, in words to show. What waited on the actor that
    /// stopped gets no answer; the account stays signed in.
    Restarting(String),
    LoggedOut,
}

pub fn sort_members(members: &mut [ChatMember]) {
    // Each name is lowered once, not again on every comparison.
    members
        .sort_by_cached_key(|member| (member.role, member.name.to_lowercase(), member.id.clone()));
}

/// Decode an image with dimension and allocation limits, then shrink it for the timeline.
#[cfg(any(feature = "matrix", test))]
pub(crate) fn decode_preview(data: &[u8]) -> Option<Picture> {
    decode_picture(data, PREVIEW_WIDTH, PREVIEW_HEIGHT)
}

/// Decode an image for the viewer, shrunk to fit a large window.
#[cfg(any(feature = "matrix", test))]
pub(crate) fn decode_view(data: &[u8]) -> Option<Picture> {
    decode_picture(data, VIEW_WIDTH, VIEW_HEIGHT)
}

/// The longest side a decoded picture has, whatever size it's asked at:
/// 4096 px, which every GPU BACKCORD draws with takes as a texture (wgpu's
/// least `max_texture_dimension_2d` is 8192) and which no view of a
/// picture is larger than (`VIEW_WIDTH` by `VIEW_HEIGHT`).
pub const MAX_PICTURE_SIDE: u32 = 4096;

/// Decode an image with dimension and allocation limits, shrunk to fit `width`
/// by `height`. A smaller image keeps its size: enlarging it would blur it
/// and cost memory, and the viewer sizes images from their own dimensions.
pub fn decode_picture(data: &[u8], width: u32, height: u32) -> Option<Picture> {
    decode_kept_picture(data, width, height, None)
}

/// The picture in `file`, as [`decode_picture`] decodes one, read where it
/// is: none of it is copied to memory, and an animation's frames come from
/// the file as they show.
pub fn decode_picture_at(file: &std::path::Path, width: u32, height: u32) -> Option<Picture> {
    let opened = std::fs::File::open(file).ok()?;
    // SAFETY: BACKCORD's own files, which nothing changes while they're read.
    let data = unsafe { memmap2::Mmap::map(&opened) }.ok()?;
    decode_kept_picture(&data, width, height, Some(file))
}

/// A Lottie sticker's JSON, decoded as [`decode_picture`] decodes a picture.
/// Only what [`backcord_discord::ready::lottie_sticker`] names comes here:
/// ThorVG's parser never sees pictures from anyone else.
#[cfg(feature = "discord")]
pub(crate) fn decode_lottie(data: &[u8], width: u32, height: u32) -> Option<Picture> {
    decode_kept_lottie(data, width, height, None)
}

/// [`decode_lottie`] for the JSON in `file`.
#[cfg(all(test, feature = "discord"))]
pub(crate) fn decode_lottie_at(file: &std::path::Path, width: u32, height: u32) -> Option<Picture> {
    decode_kept_lottie(&std::fs::read(file).ok()?, width, height, Some(file))
}

#[cfg(feature = "discord")]
fn decode_kept_lottie(
    data: &[u8],
    width: u32,
    height: u32,
    kept: Option<&std::path::Path>,
) -> Option<Picture> {
    let mut frames = crate::lottie::Frames::new(data, width, height)?;
    Some(Picture {
        width: frames.width,
        height: frames.height,
        rgba: Pixels::new(frames.width, frames.height, frames.next()?),
        animation: Some(Animation {
            delays: std::mem::take(&mut frames.delays),
            plays: 0,
            file: AnimationFile::of(data, kept),
            format: AnimationFormat::Lottie,
        }),
    })
}

/// [`decode_picture`], with an animation reading its frames from `kept`
/// when it's `data`'s file, rather than from a copy of `data`.
fn decode_kept_picture(
    data: &[u8],
    width: u32,
    height: u32,
    kept: Option<&std::path::Path>,
) -> Option<Picture> {
    // Never larger than the GPU takes in one piece with room to spare,
    // whatever size is asked for: a picture is held as it's drawn.
    let (width, height) = (width.min(MAX_PICTURE_SIDE), height.min(MAX_PICTURE_SIDE));
    #[cfg(feature = "discord")]
    if crate::video::is_video(data) {
        return crate::video::decode_kept_animation(data, width, height, kept);
    }
    if let Ok(format) = image::guess_format(data)
        && let Some(animation) = decode_animation(data, format, width, height, kept)
    {
        return Some(animation);
    }
    let picture = crate::still::fitted(data, width, height)?;
    Some(Picture {
        width: picture.width(),
        height: picture.height(),
        rgba: Pixels::new(picture.width(), picture.height(), picture.into_raw()),
        animation: None,
    })
}

/// `picture` shrunk to fit `width` by `height`, keeping its shape. One
/// with see-through parts is averaged premultiplied, as a browser shrinks
/// it: averaged as it comes, the colour of its clear pixels (black, as a
/// PNG's often are) would darken its edges into a rim round it.
pub(crate) fn shrunk(picture: image::DynamicImage, width: u32, height: u32) -> image::RgbaImage {
    if !picture.color().has_alpha() {
        return picture.thumbnail(width, height).into_rgba8();
    }
    let mut rgba = picture.into_rgba8();
    premultiply(&mut rgba);
    let mut small = image::DynamicImage::ImageRgba8(rgba)
        .thumbnail(width, height)
        .into_rgba8();
    unpremultiply(&mut small);
    small
}

/// Multiplies each RGBA pixel's colour by its alpha.
pub(crate) fn premultiply(rgba: &mut [u8]) {
    for pixel in rgba.chunks_exact_mut(4) {
        let alpha = u16::from(pixel[3]);
        for channel in &mut pixel[..3] {
            *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
        }
    }
}

/// Divides each premultiplied RGBA pixel's colour by its alpha again.
pub(crate) fn unpremultiply(rgba: &mut [u8]) {
    for pixel in rgba.chunks_exact_mut(4) {
        let alpha = u16::from(pixel[3]);
        for channel in &mut pixel[..3] {
            *channel = match alpha {
                0 => 0,
                _ => ((u16::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8,
            };
        }
    }
}

/// An SVG drawn to fit `width` by `height`, keeping its shape. Only for Discord's
/// own assets: [`decode_picture`] leaves SVGs out, as anyone can upload a file.
pub fn decode_svg(data: &[u8], width: u32, height: u32) -> Option<Picture> {
    use resvg::{tiny_skia, usvg};
    // Nothing it links to is loaded, though the asset is Discord's own.
    let tree = usvg::Tree::from_data(data, &crate::decode_limits::svg()).ok()?;
    let size = tree.size();
    let scale = (width as f32 / size.width()).min(height as f32 / size.height());
    let (w, h) = (
        ((size.width() * scale).round() as u32).max(1),
        ((size.height() * scale).round() as u32).max(1),
    );
    let mut pixmap = tiny_skia::Pixmap::new(w, h)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    // tiny-skia keeps premultiplied colour; pictures hold straight alpha.
    let rgba: Vec<u8> = pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let pixel = pixel.demultiply();
            [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()]
        })
        .collect();
    Some(Picture {
        width: w,
        height: h,
        rgba: Pixels::new(w, h, rgba),
        animation: None,
    })
}

/// An animated GIF, PNG or WebP, shrunk to fit `width` by `height`; none for
/// a still picture, or when its first frame fails. Only the first frame is
/// decoded: the others' timings come from their headers, so a long GIF opens
/// as fast as a short one, and a frame that fails later leaves the one
/// before it showing.
fn decode_animation(
    data: &[u8],
    format: image::ImageFormat,
    width: u32,
    height: u32,
    kept: Option<&std::path::Path>,
) -> Option<Picture> {
    use image::ImageFormat;
    let format = match format {
        ImageFormat::Gif => AnimationFormat::Gif,
        ImageFormat::Png => AnimationFormat::Png,
        ImageFormat::WebP => AnimationFormat::WebP,
        _ => return None,
    };
    let delays = frame_delays(data, format)?;
    (delays.len() > 1).then_some(())?;
    let ((full_width, full_height), mut frames) = image_frames(std::io::Cursor::new(data), format)?;
    let (width, height) = fit(full_width, full_height, width, height);
    let first = shrink(frames.next()?.ok()?.into_buffer(), width, height);
    Some(Picture {
        width,
        height,
        rgba: Pixels::new(width, height, first),
        animation: Some(Animation {
            delays,
            plays: if format == AnimationFormat::Png {
                apng_plays(data)
            } else {
                0
            },
            file: AnimationFile::of(data, kept),
            format,
        }),
    })
}

/// How long each frame of a GIF, an animated PNG or a WebP shows, in
/// milliseconds, read from the frames' headers without decoding a picture,
/// as the image crate gives them.
fn frame_delays(data: &[u8], format: AnimationFormat) -> Option<Vec<u32>> {
    let delays = match format {
        AnimationFormat::Gif => gif_delays(data),
        AnimationFormat::Png => apng_delays(data)?,
        AnimationFormat::WebP => webp_delays(data)?,
        #[cfg(feature = "discord")]
        AnimationFormat::Video | AnimationFormat::Lottie => return None,
    };
    Some(delays.into_iter().map(shown_for).collect())
}

/// How long a frame its file gives `delay` ms shows: browsers take 10 ms or
/// less as no delay meant, and show such a frame for 100 ms. Any other is
/// kept, so what was made at 60 frames a second plays at 60.
fn shown_for(delay: u32) -> u32 {
    if delay <= 10 { 100 } else { delay }
}

/// Whether `data`, the start of a file still downloading, holds the whole
/// first frame of a moving GIF, PNG or WebP, which [`first_frame`] then
/// decodes.
#[cfg(any(feature = "discord", test))]
pub(crate) fn has_first_frame(data: &[u8]) -> bool {
    first_frame_format(data).is_some()
}

/// The first frame of a moving picture whose file is still downloading, at
/// the size [`decode_picture`] gives the whole file's: `data` is what came
/// so far. None until the frame is all there, and for a still picture.
#[cfg(any(feature = "discord", test))]
pub(crate) fn first_frame(data: &[u8], width: u32, height: u32) -> Option<Picture> {
    let format = first_frame_format(data)?;
    let ((full_width, full_height), mut frames) = image_frames(std::io::Cursor::new(data), format)?;
    let (width, height) = fit(
        full_width,
        full_height,
        width.min(MAX_PICTURE_SIDE),
        height.min(MAX_PICTURE_SIDE),
    );
    let first = shrink(frames.next()?.ok()?.into_buffer(), width, height);
    Some(Picture {
        width,
        height,
        rgba: Pixels::new(width, height, first),
        animation: None,
    })
}

/// The format of a moving picture whose first frame is all in `data`. Read
/// from the file's blocks: a frame cut short must never show half drawn.
#[cfg(any(feature = "discord", test))]
fn first_frame_format(data: &[u8]) -> Option<AnimationFormat> {
    if data.starts_with(b"GIF8") {
        gif_first_frame_ends(data).map(|_| AnimationFormat::Gif)
    } else if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        apng_first_frame_ends(data).map(|_| AnimationFormat::Png)
    } else if data.starts_with(b"RIFF") {
        webp_first_frame_ends(data).map(|_| AnimationFormat::WebP)
    } else {
        None
    }
}

/// Where a GIF's first frame ends, once `data` reaches there.
#[cfg(any(feature = "discord", test))]
fn gif_first_frame_ends(data: &[u8]) -> Option<usize> {
    // A colour table's bytes, by the flags that announce it.
    let table = |flags: u8| {
        if flags & 0x80 == 0 {
            0
        } else {
            3usize << ((flags & 7) + 1)
        }
    };
    // Past a run of blocks, each its length first, to an empty one.
    let past = |mut at: usize| {
        loop {
            let length = usize::from(*data.get(at)?);
            at += 1 + length;
            if length == 0 {
                return Some(at);
            }
        }
    };
    let mut at = 13 + table(*data.get(10)?);
    loop {
        match *data.get(at)? {
            // An extension: its kind, then its blocks.
            0x21 => at = past(at + 2)?,
            // The frame: its place and flags, its colours, the size its
            // codes start at, then its blocks.
            0x2c => return past(at + 10 + table(*data.get(at + 9)?) + 1),
            _ => return None,
        }
    }
}

/// Where an animated PNG's first frame has surely ended, once `data`
/// reaches there: at its second frame's control chunk, whether or not its
/// default picture is one of its frames.
#[cfg(any(feature = "discord", test))]
fn apng_first_frame_ends(data: &[u8]) -> Option<usize> {
    let (mut at, mut controls) = (8usize, 0);
    loop {
        let header = data.get(at..at + 8)?;
        let size = u32::from_be_bytes(header[..4].try_into().ok()?) as usize;
        at = at.checked_add(size)?.checked_add(12)?;
        if &header[4..] == b"fcTL" && data.len() >= at {
            controls += 1;
            if controls == 2 {
                return Some(at);
            }
        }
    }
}

/// Where an animated WebP's first frame ends, once `data` reaches there.
#[cfg(any(feature = "discord", test))]
fn webp_first_frame_ends(data: &[u8]) -> Option<usize> {
    (data.get(8..12)? == b"WEBP").then_some(())?;
    let mut at = 12usize;
    loop {
        let header = data.get(at..at + 8)?;
        let size = u32::from_le_bytes(header[4..].try_into().ok()?) as usize;
        at = at.checked_add(size)?.checked_add(8 + size % 2)?;
        if &header[..4] == b"ANMF" {
            return (data.len() >= at).then_some(at);
        }
    }
}

/// A GIF's frames' delays, which it gives in hundredths of a second, up to
/// the first that fails.
fn gif_delays(data: &[u8]) -> Vec<u32> {
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::Indexed);
    options.skip_frame_decoding(true);
    let Ok(mut decoder) = options.read_info(data) else {
        return vec![];
    };
    let mut delays = Vec::new();
    while let Ok(Some(frame)) = decoder.read_next_frame() {
        delays.push(u32::from(frame.delay) * 10);
    }
    delays
}

/// An animated PNG's frames' delays, from their `fcTL` chunks, as fractions
/// of a second; as many as its `acTL` says it has. Rounding one to whole
/// milliseconds carries what's left into the next, so a sixtieth of a
/// second plays as 17, 16 and 17 ms, and the whole keeps its length.
fn apng_delays(data: &[u8]) -> Option<Vec<u32>> {
    (data.get(..8)? == b"\x89PNG\r\n\x1a\n").then_some(())?;
    let number = |bytes: &[u8]| u16::from_be_bytes([bytes[0], bytes[1]]);
    let mut count = None;
    let mut delays = Vec::new();
    let mut left = 0.0;
    let mut at = 8usize;
    while let Some(header) = data.get(at..at + 8) {
        let size = u32::from_be_bytes(header[..4].try_into().ok()?) as usize;
        let body = data.get(at + 8..(at + 8).checked_add(size)?)?;
        match &header[4..] {
            b"acTL" => count = Some(u32::from_be_bytes(body.get(..4)?.try_into().ok()?)),
            b"fcTL" => {
                let numerator = u32::from(number(body.get(20..22)?));
                let denominator = match number(body.get(22..24)?) {
                    // As the standard says.
                    0 => 100,
                    denominator => u32::from(denominator),
                };
                left += f64::from(numerator) * 1000.0 / f64::from(denominator);
                let whole = left.round();
                left -= whole;
                delays.push(whole as u32);
            }
            b"IEND" => break,
            _ => {}
        }
        // Then the chunk's checksum.
        at += 12 + size;
    }
    delays.truncate(usize::try_from(count?).ok()?);
    Some(delays)
}

/// How many times an animated PNG says it plays, from its `acTL` chunk; 0
/// for ever, as the standard says.
fn apng_plays(data: &[u8]) -> u32 {
    let mut at = 8usize;
    while let Some(header) = data.get(at..at + 8) {
        let Ok(size) = <[u8; 4]>::try_from(&header[..4]).map(u32::from_be_bytes) else {
            return 0;
        };
        if &header[4..] == b"acTL" {
            return data
                .get(at + 12..at + 16)
                .and_then(|plays| <[u8; 4]>::try_from(plays).ok())
                .map_or(0, u32::from_be_bytes);
        }
        if &header[4..] == b"IDAT" {
            return 0;
        }
        at += 12 + size as usize;
    }
    0
}

#[cfg(test)]
mod apng_plays_tests {
    use super::apng_plays;

    #[test]
    fn an_animated_png_says_how_many_times_it_plays() {
        let chunk = |name: &[u8; 4], body: &[u8]| {
            let mut bytes = (body.len() as u32).to_be_bytes().to_vec();
            bytes.extend_from_slice(name);
            bytes.extend_from_slice(body);
            bytes.extend_from_slice(&[0; 4]);
            bytes
        };
        let png = |plays: u32| {
            let mut data = b"\x89PNG\r\n\x1a\n".to_vec();
            data.extend(chunk(b"IHDR", &[0; 13]));
            let mut control = 2u32.to_be_bytes().to_vec();
            control.extend_from_slice(&plays.to_be_bytes());
            data.extend(chunk(b"acTL", &control));
            data.extend(chunk(b"IDAT", &[0]));
            data
        };
        assert_eq!(apng_plays(&png(1)), 1);
        assert_eq!(apng_plays(&png(0)), 0, "for ever");
        assert_eq!(apng_plays(b"not a picture"), 0);
    }
}

/// An animated WebP's frames' durations, in milliseconds, from their `ANMF`
/// chunks.
fn webp_delays(data: &[u8]) -> Option<Vec<u32>> {
    (data.get(..4)? == b"RIFF" && data.get(8..12)? == b"WEBP").then_some(())?;
    let mut delays = Vec::new();
    let mut at = 12usize;
    while let Some(header) = data.get(at..at + 8) {
        let size = u32::from_le_bytes(header[4..].try_into().ok()?) as usize;
        if &header[..4] == b"ANMF" {
            // After the frame's offset and size, three bytes each.
            let duration = data.get(at + 20..at + 23)?;
            delays.push(u32::from_le_bytes([
                duration[0],
                duration[1],
                duration[2],
                0,
            ]));
        }
        // Chunks are padded to an even size.
        at = at.checked_add(8 + size + size % 2)?;
    }
    Some(delays)
}

/// The size of the animated GIF, PNG or WebP in `data`, how long each of its
/// frames shows in milliseconds, and the frames; none for a still picture.
pub(crate) fn moving_frames(data: &[u8]) -> Option<((u32, u32), Vec<u32>, image::Frames<'_>)> {
    let format = match image::guess_format(data).ok()? {
        image::ImageFormat::Gif => AnimationFormat::Gif,
        image::ImageFormat::Png => AnimationFormat::Png,
        image::ImageFormat::WebP => AnimationFormat::WebP,
        _ => return None,
    };
    let delays = frame_delays(data, format)?;
    (delays.len() > 1).then_some(())?;
    let (size, frames) = image_frames(std::io::Cursor::new(data), format)?;
    Some((size, delays, frames))
}

/// An animated GIF, PNG or WebP's size and frames, which decode as they're
/// taken; none for a still picture.
fn image_frames<'a>(
    cursor: impl std::io::BufRead + std::io::Seek + 'a,
    format: AnimationFormat,
) -> Option<((u32, u32), image::Frames<'a>)> {
    use image::{AnimationDecoder, ImageDecoder, codecs};
    // Every frame is drawn on a canvas of the full size, and a tiny file
    // can claim a huge one: these keep a sent animation from taking
    // gigabytes.
    use crate::decode_limits::SIDE;
    const MAX_PIXELS: u64 = 4096 * 4096;
    let fits = |(w, h): (u32, u32)| {
        (w <= SIDE && h <= SIDE && u64::from(w) * u64::from(h) <= MAX_PIXELS).then_some((w, h))
    };
    let limits = crate::decode_limits::sent();
    match format {
        AnimationFormat::Gif => {
            let mut decoder = codecs::gif::GifDecoder::new(cursor).ok()?;
            let size = fits(decoder.dimensions())?;
            decoder.set_limits(limits).ok()?;
            Some((size, decoder.into_frames()))
        }
        AnimationFormat::Png => {
            let decoder = codecs::png::PngDecoder::with_limits(cursor, limits).ok()?;
            decoder.is_apng().ok()?.then_some(())?;
            let size = fits(decoder.dimensions())?;
            Some((size, decoder.apng().ok()?.into_frames()))
        }
        AnimationFormat::WebP => {
            let mut decoder = codecs::webp::WebPDecoder::new(cursor).ok()?;
            decoder.has_animation().then_some(())?;
            let size = fits(decoder.dimensions())?;
            decoder.set_limits(limits).ok()?;
            Some((size, decoder.into_frames()))
        }
        #[cfg(feature = "discord")]
        AnimationFormat::Video | AnimationFormat::Lottie => None,
    }
}

/// A frame as RGBA at `width` by `height`, which it's no smaller than,
/// averaged premultiplied as [`shrunk`] does so its see-through edges
/// keep no dark rim.
pub(crate) fn shrink(mut frame: image::RgbaImage, width: u32, height: u32) -> Vec<u8> {
    if frame.dimensions() == (width, height) {
        return frame.into_raw();
    }
    premultiply(&mut frame);
    let mut small = image::imageops::thumbnail(&frame, width, height);
    unpremultiply(&mut small);
    small.into_raw()
}

/// `width` by `height` shrunk to fit `max_width` by `max_height`, never
/// enlarged, keeping its shape.
pub fn fit(width: u32, height: u32, max_width: u32, max_height: u32) -> (u32, u32) {
    let scale = f64::min(
        1.0,
        f64::min(
            f64::from(max_width) / f64::from(width),
            f64::from(max_height) / f64::from(height),
        ),
    );
    let side = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
    (side(width), side(height))
}

#[cfg(feature = "discord")]
impl Animation {
    /// A video's, whose frames show for `delays`: `data`, read from `kept`
    /// when that's its file.
    pub(crate) fn video(data: &[u8], kept: Option<&std::path::Path>, delays: Vec<u32>) -> Self {
        Self {
            delays,
            plays: 0,
            file: AnimationFile::of(data, kept),
            format: AnimationFormat::Video,
        }
    }
}

/// A Markdown body's pieces, for its plain text: `~~struck~~` loses its
/// marks as bold does, while a lone `~` is text in Discord, and a line of
/// subtext loses its `-# `. What Discord has no rule for shows as typed:
/// HTML's tags and entities, a rule's line (both whole lines come as
/// `Html`), and the shrug keeps its arm.
fn plain_pieces(markdown: &str) -> impl Iterator<Item = pulldown_cmark::Event<'_>> {
    use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
    let mut line_starts = true;
    Parser::new_ext(markdown, Options::ENABLE_STRIKETHROUGH)
        .into_offset_iter()
        .map(move |(event, at)| {
            let starts = line_starts;
            line_starts = matches!(
                event,
                Event::Start(Tag::Paragraph) | Event::SoftBreak | Event::HardBreak
            );
            match event {
                Event::Start(Tag::Strikethrough) | Event::End(TagEnd::Strikethrough)
                    if !markdown[at.start..].starts_with("~~") =>
                {
                    Event::Text("~".into())
                }
                Event::InlineHtml(part) => Event::Text(part),
                Event::Rule => Event::Html(markdown[at].trim_end().into()),
                // An entity's text is what it stands for: as typed instead.
                Event::Text(_)
                    if markdown[at.start..].starts_with('&')
                        && markdown[..at.end].ends_with(';') =>
                {
                    Event::Text(markdown[at].into())
                }
                Event::Text(part)
                    if markdown[..at.start].ends_with("¯\\")
                        && markdown[at.start..].starts_with("_(ツ)_/¯") =>
                {
                    Event::Text(format!("\\{part}").into())
                }
                Event::Text(part) if starts => match part.strip_prefix("-# ") {
                    Some(small) => Event::Text(small.to_owned().into()),
                    None => Event::Text(part),
                },
                event => event,
            }
        })
}

/// What stands for the underscores of a custom emoji's name while its
/// Markdown is read: a character no text has.
const HELD: char = '\u{fdd0}';

/// `markdown` with the underscores of each `:_name_:` held, which
/// CommonMark would read as italics and take away, the emoji's picture with
/// them. [`let_go`] gives them back.
fn held_names(markdown: &str) -> std::borrow::Cow<'_, str> {
    let mut held = String::new();
    // Where the text not copied yet starts.
    let mut from = 0;
    let mut at = 0;
    while let Some(found) = markdown[at..].find(':') {
        let start = at + found + 1;
        let rest = &markdown[start..];
        let length = rest
            .bytes()
            .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
            .count();
        let (name, after) = rest.split_at(length);
        // Another of its name is `:name~1:`.
        let close = after.strip_prefix('~').map_or(after, |place| {
            place.trim_start_matches(|c: char| c.is_ascii_digit())
        });
        if length < 2 || !close.starts_with(':') {
            at = start;
            continue;
        }
        if name.starts_with('_') || name.ends_with('_') {
            held.push_str(&markdown[from..start]);
            held.extend(name.chars().map(|c| if c == '_' { HELD } else { c }));
            from = start + length;
        }
        at = markdown.len() - close.len() + 1;
    }
    if from == 0 {
        return markdown.into();
    }
    held.push_str(&markdown[from..]);
    held.into()
}

/// `text` with the underscores [`held_names`] held.
fn let_go(text: String) -> String {
    if text.contains(HELD) {
        text.replace(HELD, "_")
    } else {
        text
    }
}

/// The first line of a Markdown body as plain text, for reply quotes.
pub fn plain_snippet(markdown: &str) -> String {
    let mut text = String::new();
    first_line(&held_names(markdown), |part, _| text.push_str(part));
    let_go(text)
}

/// A reply quote's first line as plain text, as [`plain_snippet`] has it,
/// and those of `emoji` its text shows: each whose `:name:` is in the line
/// out of code, which shows a name as text.
pub fn reply_snippet(markdown: &str, mut emoji: Vec<CustomEmoji>) -> (String, Vec<CustomEmoji>) {
    let mut text = String::new();
    // The line's text with each piece of code as a mark no name holds.
    let mut prose = String::new();
    first_line(&held_names(markdown), |part, code| {
        text.push_str(part);
        prose.push_str(if code { "\0" } else { part });
    });
    let (text, prose) = (let_go(text), let_go(prose));
    emoji.retain(|each| prose.contains(&each.text));
    (text, emoji)
}

/// Hands `each` the text of a Markdown body's first line, piece by piece,
/// and whether the piece is code.
fn first_line(markdown: &str, mut each: impl FnMut(&str, bool)) {
    use pulldown_cmark::{Event, Tag, TagEnd};
    let mut any = false;
    let mut in_code_block = false;
    for event in plain_pieces(markdown) {
        match event {
            Event::Start(Tag::CodeBlock(_)) => in_code_block = true,
            Event::End(TagEnd::CodeBlock) => in_code_block = false,
            _ => {}
        }
        match event {
            // A code block's text comes whole, newlines and all: only up to
            // its first newline is its first line.
            Event::Text(part) if in_code_block => {
                let (line, more) = match part.split_once('\n') {
                    Some((line, _)) => (line, true),
                    None => (&*part, false),
                };
                any |= !line.is_empty();
                each(line, false);
                if more && any {
                    break;
                }
            }
            Event::Text(part) => {
                any |= !part.is_empty();
                each(&part, false);
            }
            Event::Code(part) => {
                any |= !part.is_empty();
                each(&part, true);
            }
            // A line of its own.
            Event::Html(part) => {
                each(part.lines().next().unwrap_or_default(), false);
                break;
            }
            // Each block ends the line: a heading, a list item (or the
            // list nested in it) and a code block as much as a paragraph.
            Event::SoftBreak
            | Event::HardBreak
            | Event::End(
                TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::Item | TagEnd::CodeBlock,
            )
            | Event::Start(Tag::Item)
                if any =>
            {
                break;
            }
            _ => {}
        }
    }
}

/// A Markdown body as plain text for a notification: its paragraphs and list items on
/// lines of their own, cut at about 300 characters.
pub fn notification_text(markdown: &str) -> String {
    use pulldown_cmark::{Event, TagEnd};
    const LIMIT: usize = 300;
    let mut text = String::new();
    let markdown = held_names(markdown);
    for event in plain_pieces(&markdown) {
        match event {
            Event::Text(part) | Event::Code(part) => text.push_str(&part),
            Event::Html(line) => {
                text.push_str(line.trim_end());
                text.push('\n');
            }
            Event::SoftBreak
            | Event::HardBreak
            | Event::End(TagEnd::Paragraph | TagEnd::Item | TagEnd::Heading(_))
                if !text.is_empty() && !text.ends_with('\n') =>
            {
                text.push('\n');
            }
            _ => {}
        }
    }
    let text = let_go(text);
    let text = text.trim_end();
    match text.char_indices().nth(LIMIT) {
        Some((cut, _)) => format!("{}…", text[..cut].trim_end()),
        None => text.to_owned(),
    }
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

/// A new message that should notify the person, by their notification settings on its
/// network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    /// The conversation it came in.
    pub room: String,
    pub author: String,
    /// The message as plain text.
    pub body: String,
    /// The address of the author's picture; see [`DiscordCommand::Pictures`].
    pub avatar: Option<String>,
    /// It mentions this account, rather than notifying as any message there does.
    pub mention: bool,
    /// The body is BACKCORD's English, such as an activity invite's, not
    /// what was written: see [`Alert::english_body`].
    pub english_body: bool,
    /// What BACKCORD's own notification rules made of it.
    pub told: Told,
}

/// What BACKCORD's own notification rules made of a Discord message's
/// notification (`backcord_discord::notify_rules`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Told {
    /// Bypass Do Not Disturb lets it notify while the status is Do Not
    /// Disturb.
    pub bypass: bool,
    /// Keyword Notify found one of its words in it: its timeline item, for
    /// the inbox's Keywords.
    pub keyword: Option<String>,
    /// It goes only to the inbox's Keywords, and doesn't notify.
    pub quiet: bool,
}

/// A message Keyword Notify found one of its words in, as the inbox's
/// Keywords lists it: where it is, titled as its notification, what it
/// says, its author's picture, and when it came, in Unix milliseconds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeywordHit {
    pub room: String,
    pub item: String,
    pub title: String,
    pub body: String,
    pub avatar: Option<String>,
    pub at: u64,
}

/// A notification ready to show: its conversation, a title naming who wrote where, the
/// message, and the author's picture when BACKCORD has it.
#[derive(Clone, Debug)]
pub struct Alert {
    pub room: String,
    pub title: String,
    pub body: String,
    pub picture: Option<Arc<Picture>>,
    /// A call ringing this account, rather than a message.
    pub call: bool,
    /// A message mentioning this account.
    pub mention: bool,
    /// Relationship Notifier's: someone removed this account, as
    /// [`crate::relationship_alerts`] tells. The window translates its
    /// English body, and shows it while BACKCORD is in front too.
    pub relationship: bool,
    /// A friend request someone sent this account, by their user id: its
    /// notification offers Accept and Ignore.
    pub friend: Option<String>,
    /// An event this account is interested in started: the window
    /// translates its English title and body, and shows it while
    /// BACKCORD is in front too.
    pub event: bool,
    /// BACKCORD's own notice rather than someone's message, which offers
    /// no reply: the window translates its English title.
    pub notice: Option<OwnNotice>,
    /// Its body is BACKCORD's English rather than what someone wrote, such
    /// as an activity invite's "{} invited you to play {}": the window
    /// translates it.
    pub english_body: bool,
}

/// What BACKCORD itself tells of in a notification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnNotice {
    /// A message of this account's failed to send; its body is the message.
    Unsent,
    /// A friend started playing a game, which notifies only while the
    /// window's Friend Gaming Activity is on; its body is English too.
    Game,
    /// A message's reminder came due; its body is the message.
    Reminder,
    /// Questify's: a quest completed, new quests, new excluded quests. The
    /// window plays the sound chosen for each and notifies as chosen; the
    /// body is English, translated with its `{}`.
    QuestCompleted,
    NewQuests,
    NewExcludedQuests,
    /// A spot opened up in the full voice channel waited on; its body is
    /// the channel's name.
    Spot,
    /// Voice Alerts', Anti Mod's or Typing Alerts': someone watched did
    /// something. Its title is the plug-in's name, English like its body;
    /// it shows in front of its conversation too.
    Watched,
    /// Status Alerts': someone watched came, went or changed what they
    /// show. Like `Watched`, but its sound plays only where the window's
    /// Status Alerts say so.
    Status,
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
                    Command::Discord(DiscordCommand::Weigh(_)) if discord.is_none() => {}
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
    if let Some(current) = current {
        let saved = token::Saved {
            id: current.id,
            name: current.name,
            avatar: current.avatar,
        };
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

#[cfg(test)]
mod split_tests {
    #[test]
    fn a_large_file_splits_in_parts_that_join_back() {
        let folder =
            std::env::temp_dir().join(format!("backcord-split-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("video.mp4");
        let data: Vec<u8> = (0..2500u32).map(|n| (n % 251) as u8).collect();
        std::fs::write(&path, &data).unwrap();
        let parts = super::split_file(&path, 1000, &folder).unwrap();
        let names: Vec<_> = parts
            .iter()
            .map(|part| part.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["video.mp4.001", "video.mp4.002", "video.mp4.003"]);
        let joined: Vec<u8> = parts
            .iter()
            .flat_map(|part| std::fs::read(part).unwrap())
            .collect();
        assert_eq!(joined, data);
        assert!(
            super::split_file(&path, 100, &folder).is_err(),
            "more than ten parts"
        );
        let _ = std::fs::remove_dir_all(&folder);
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
