//! Discord messages as BACKCORD shows them. Parsing keeps the raw content, and
//! rendering replaces mentions with the names known when it runs, so names
//! learned later show on messages already loaded.

use std::{
    collections::{HashMap, HashSet},
    num::NonZeroU64,
    sync::{
        Arc, LazyLock, Mutex, RwLock,
        atomic::{AtomicU32, AtomicU64, Ordering::Relaxed},
    },
};

use serde_json::Value;

use crate::{
    collectibles::{self, Nameplate, Plate, Style},
    components::{self, Card},
    embed::{self, Embed},
    marked::ServerMarks,
    ready::{self, Server},
};

/// Discord counts from the first second of 2015.
pub(crate) const DISCORD_EPOCH_MS: u64 = 1_420_070_400_000;

const DEFAULT: u64 = 0;
const RECIPIENT_ADD: u64 = 1;
const RECIPIENT_REMOVE: u64 = 2;
const CALL: u64 = 3;
const CHANNEL_NAME_CHANGE: u64 = 4;
const CHANNEL_ICON_CHANGE: u64 = 5;
const PINNED: u64 = 6;
const MEMBER_JOIN: u64 = 7;
/// A boost; the three after it are boosts that took the server to level 1,
/// 2 and 3.
const BOOST: u64 = 8;
const BOOST_TIER_3: u64 = 11;
const CHANNEL_FOLLOW_ADD: u64 = 12;
const DISCOVERY_DISQUALIFIED: u64 = 14;
const DISCOVERY_REQUALIFIED: u64 = 15;
const DISCOVERY_INITIAL_WARNING: u64 = 16;
const DISCOVERY_FINAL_WARNING: u64 = 17;
const THREAD_CREATED: u64 = 18;
const AUTO_MODERATION_ACTION: u64 = 24;
const ROLE_SUBSCRIPTION_PURCHASE: u64 = 25;
const STAGE_START: u64 = 27;
const STAGE_END: u64 = 28;
const STAGE_SPEAKER: u64 = 29;
const STAGE_RAISE_HAND: u64 = 30;
const STAGE_TOPIC: u64 = 31;
const APPLICATION_PREMIUM: u64 = 32;
const SECURITY_ON: u64 = 36;
const SECURITY_OFF: u64 = 37;
const REPORT_RAID: u64 = 38;
const REPORT_FALSE_ALARM: u64 = 39;
const PURCHASE_NOTIFICATION: u64 = 44;
const HD_STREAMING_UPGRADED: u64 = 55;
const INVITE_REMINDER: u64 = 22;
const JOIN_REQUEST_ACCEPTED: u64 = 52;
const JOIN_REQUEST_REJECTED: u64 = 53;
const JOIN_REQUEST_WITHDRAWN: u64 = 54;
const REPORT_DELETED: u64 = 58;
const REPORT_TIMED_OUT: u64 = 59;
const REPORT_KICKED: u64 = 60;
const REPORT_BANNED: u64 = 61;
const REPORT_CLOSED: u64 = 62;
const PREMIUM_GROUP_INVITE: u64 = 64;
const VOICE_SESSION: u64 = 65;
const FRIEND_REQUEST_ACCEPTED: u64 = 67;
/// A gift for someone, whose link its first embed has.
const CUSTOM_GIFT: u64 = 41;
/// A Nitro referral.
const PREMIUM_REFERRAL: u64 = 35;
/// Kinds Discord's client shows as their content alone, as it does a
/// person's message: a premium upsell, a Nitro referral, a dead chat's
/// prompt, a gift, a gaming stats prompt, a changelog and a lobby link.
const SHOWN_AS_CONTENT: [u64; 7] = [26, PREMIUM_REFERRAL, 40, CUSTOM_GIFT, 42, 47, 49];
const REPLY: u64 = 19;
const CHAT_INPUT_COMMAND: u64 = 20;
const THREAD_STARTER_MESSAGE: u64 = 21;
const CONTEXT_MENU_COMMAND: u64 = 23;
const POLL_RESULT: u64 = 46;

/// The reference of a forward, which carries a copy of the message it
/// forwards in `message_snapshots`.
const FORWARD: u64 = 1;

/// The key of `authorizing_integration_owners` for an app installed on a
/// user's account rather than in a server.
const USER_INSTALL: &str = "1";

/// The message flag that hides its embeds.
pub const SUPPRESS_EMBEDS: u64 = 1 << 2;
/// The message flag of an app's answer only the person who used the app
/// sees, which Discord keeps out of the channel's history.
pub const EPHEMERAL: u64 = 1 << 6;
/// The message flag of an app's answer still to come: the app is
/// "thinking".
pub const LOADING: u64 = 1 << 7;
/// The message flag of a voice message, whose only attachment is its
/// recording.
const IS_VOICE_MESSAGE: u64 = 1 << 13;
/// The most of a voice message's waveform Discord sends: a byte for each
/// point.
const WAVEFORM_POINTS: usize = 256;
/// The message flags Discord's client forwards a message with: crossposts,
/// hidden embeds, threads, @silent, voice messages, forwards and the like,
/// but not ephemeral or loading messages, or flags it doesn't know.
const FORWARDABLE_FLAGS: u64 = 1 << 0
    | 1 << 1
    | SUPPRESS_EMBEDS
    | 1 << 4
    | 1 << 5
    | 1 << 8
    | 1 << 9
    | 1 << 10
    | 1 << 12
    | IS_VOICE_MESSAGE
    | 1 << 14
    | 1 << 15
    | 1 << 19
    | 1 << 20;

/// Missing sticker formats default to PNG.
const STICKER_PNG: u64 = 1;
/// The size Discord shows stickers at.
use crate::stickers::MESSAGE_SIZE as STICKER_SIZE;

/// The attachment flag that marks a spoiler.
pub(crate) const IS_SPOILER: u64 = 1 << 3;
/// The attachment and embed flags of media Discord marked as sexual, gore
/// and self-harm:
/// <https://docs.discord.food/resources/message#attachment-flags>.
const CONTAINS_EXPLICIT_MEDIA: u64 = 1 << 4;
const CONTAINS_GORE: u64 = 1 << 6;
const CONTAINS_SELF_HARM: u64 = 1 << 7;
/// The flag of an attachment, or an embed's picture, that moves.
const IS_ANIMATED: u64 = 1 << 5;

/// Whether an attachment or an embed's picture moves: Discord marks it
/// animated, or it's a GIF.
/// Whether a file plays in BACKCORD's player, as Discord's own plays it:
/// one Discord types as an MP4, QuickTime, WebM or Matroska video, or, typed
/// as nothing or only as bytes, one named so (`.mp4`, `.m4v`, `.mov`,
/// `.webm`, `.mkv`, in any case). Other videos, such as an AVI, are files.
pub(crate) fn plays_as_video(content_type: Option<&str>, name: &str) -> bool {
    let kind = content_type
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    match kind.as_str() {
        "video/mp4" | "video/quicktime" | "video/webm" | "video/x-matroska" | "video/matroska"
        | "video/x-m4v" => true,
        "" | "application/octet-stream" | "binary/octet-stream" => name
            .rsplit_once('.')
            .map(|(_, extension)| extension.to_ascii_lowercase())
            .is_some_and(|extension| {
                matches!(extension.as_str(), "mp4" | "m4v" | "mov" | "webm" | "mkv")
            }),
        _ => false,
    }
}

pub(crate) fn animated(media: &Value) -> bool {
    media["flags"].as_u64().unwrap_or_default() & IS_ANIMATED != 0
        || media["content_type"].as_str() == Some("image/gif")
}

/// A page of a channel's history, oldest first.
#[derive(Debug)]
pub struct Page {
    /// The messages BACKCORD shows, which may be fewer than Discord sent.
    pub messages: Vec<Message>,
    /// The snowflake of the oldest message Discord sent, shown or not;
    /// earlier history is before it.
    pub oldest: Option<u64>,
    /// Discord sent a whole page, so there may be more beyond it: before
    /// it, or for a page after a snowflake, after it. For a page around a
    /// snowflake, the half before it was whole.
    pub full: bool,
    /// A page around a snowflake reaches the channel's newest message: the
    /// half from the snowflake on wasn't whole.
    pub newest: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Message {
    pub id: String,
    pub channel_id: String,
    #[serde(default)]
    pub application_id: Option<String>,
    /// A Rich Presence invite's action type: 1 to join, 5 asking to join.
    #[serde(default)]
    pub activity: Option<u8>,
    /// The party a Rich Presence invite is for, its `activity.party_id`.
    #[serde(default)]
    pub party_id: Option<String>,
    #[serde(default)]
    pub flags: u64,
    /// The client's nonce, on messages this account sent.
    pub nonce: Option<String>,
    pub author_id: String,
    /// The author's name from the message itself, used until a better one is known.
    pub author: String,
    /// The author is a bot or webhook, which Discord tags.
    #[serde(default)]
    pub bot: bool,
    /// The bot's app is verified: a tick shows in its tag.
    #[serde(default)]
    pub verified_bot: bool,
    /// Discord Markdown with mentions still as `<@id>`.
    pub content: String,
    /// Shown after the author's name instead of content, for joins, pins
    /// and calls.
    pub system: Option<String>,
    /// What such a notice tells of, which its icon and links show.
    #[serde(default)]
    pub notice: Option<Notice>,
    pub edited: bool,
    /// When it was last edited, in Unix milliseconds, when Discord says.
    #[serde(default)]
    pub edited_at: Option<u64>,
    pub reply: Option<Reply>,
    /// Its files, then its embeds' pictures.
    pub attachments: Vec<Attachment>,
    /// Its own files' ids, in order: the first of `attachments`, which an
    /// edit keeps by naming them.
    #[serde(default)]
    pub attachment_ids: Vec<String>,
    pub embeds: Vec<Embed>,
    /// Its buttons and menus, or for a message of components alone, all it
    /// shows; their pictures and files are among `attachments`.
    #[serde(default)]
    pub components: Vec<Card>,
    pub reactions: Vec<Reaction>,
    /// Content can be edited by its author: an ordinary message or reply.
    pub editable: bool,
    /// Who it mentions, by user id, including the author of the message it
    /// replies to when the reply pings them.
    #[serde(default)]
    pub mentions: Vec<String>,
    /// The roles it mentions, by id, as Discord counts them: only those the
    /// author may mention.
    #[serde(default)]
    pub mention_roles: Vec<String>,
    /// It mentions @everyone or @here, and its author may.
    #[serde(default)]
    pub mention_everyone: bool,
    /// The thread started from it, or that a notice of one names. Boxed, as
    /// all few messages have: thousands are kept, each with room for it.
    #[serde(default)]
    pub thread: Option<Box<ThreadLink>>,
    /// Among its channel's pinned messages.
    #[serde(default)]
    pub pinned: bool,
    /// Forwarded from another message, whose content, files and embeds it
    /// shows as its own.
    #[serde(default)]
    pub forwarded: bool,
    /// Where a forward's original is, as its reference names it: Discord
    /// says nothing of who wrote it.
    #[serde(default)]
    pub forward_source: Option<Box<ForwardSource>>,
    /// Can be forwarded, as Discord's client decides from the message
    /// alone: written, and without a poll, a call or an activity.
    #[serde(default)]
    pub forwardable: bool,
    /// Not even its author may delete it: a call's notice, or a thread's
    /// first message, which shows the one it was started from.
    #[serde(default)]
    pub undeletable: bool,
    /// Who ran the command it answers, for an app installed on their
    /// account, who may delete it as their own.
    #[serde(default)]
    pub invoker: Option<String>,
    /// The interaction it answers: whose, and the command they used.
    #[serde(default)]
    pub interaction: Option<Box<Interaction>>,
    /// The poll it asks, if it's one.
    #[serde(default)]
    pub poll: Option<Box<Poll>>,
    /// An app's answer only this account sees ([`EPHEMERAL`]): it isn't in
    /// the channel's history, and it's never kept on disk.
    #[serde(default)]
    pub ephemeral: bool,
    /// An app's answer still to come ([`LOADING`]), shown as the app
    /// thinking until Discord updates it.
    #[serde(default)]
    pub loading: bool,
    /// What a voice message's recording, its first attachment, sounds like.
    #[serde(default)]
    pub voice: Option<VoiceMessage>,
    /// Message Logger: Discord deleted it, but it stays shown, marked.
    #[serde(default)]
    pub deleted: bool,
    /// Message Logger: what it said before each edit, oldest first.
    #[serde(default)]
    pub history: Vec<String>,
    /// The Activity it tells of, by the id its `activity_instance` gives:
    /// one started in the channel, which its card shows while it runs.
    #[serde(default)]
    pub activity_instance: Option<String>,
    /// The Rich Presence invite it carries, as its `activity` and
    /// `application` say, or the Activity it started.
    #[serde(default)]
    pub invite: Option<ActivityInvite>,
    /// The soundboard sounds it carries, which play from it.
    #[serde(default)]
    pub sounds: Vec<MessageSound>,
}

/// A soundboard sound in a message, from its `soundboard_sounds`, or from
/// its `<sound:GUILD:SOUND>` tag alone, which says no more than its id.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MessageSound {
    pub id: String,
    /// Empty when only its tag names it.
    pub name: String,
    /// How loud it plays, from 0 to 100, as whoever added it chose.
    pub volume: u8,
    /// Its custom emoji's id, or its Unicode emoji.
    pub emoji_id: Option<String>,
    pub emoji_name: Option<String>,
}

impl MessageSound {
    /// The sounds of a message's JSON, whose text is `content`.
    fn all(value: &Value, content: &str) -> Vec<Self> {
        let mut found: Vec<Self> = crate::soundboard::parse_all(&value["soundboard_sounds"])
            .into_iter()
            .map(|sound| Self {
                id: sound.id,
                name: sound.name,
                volume: (sound.volume * 100.0).round() as u8,
                emoji_id: sound.emoji_id,
                emoji_name: sound.emoji_name,
            })
            .collect();
        for (_, id) in sound_tags(content) {
            if !found.iter().any(|known| known.id == id) {
                found.push(Self {
                    id: id.to_owned(),
                    volume: 100,
                    ..Self::default()
                });
            }
        }
        found
    }
}

/// The sounds' tags in a message's text, not in its code: where each is,
/// and its sound's id.
pub fn sound_tags(content: &str) -> Vec<(std::ops::Range<usize>, &str)> {
    let mut found = Vec::new();
    if !content.contains("<sound:") {
        return found;
    }
    read_tags(content, |part| {
        let Part::Tag(tag) = part else {
            return false;
        };
        let digits = |id: &str| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit());
        let Some((_, id)) = tag
            .strip_prefix("sound:")
            .and_then(|sound| sound.split_once(':'))
            .filter(|(guild, id)| digits(guild) && digits(id))
        else {
            return false;
        };
        // The tag is a part of `content`, between its angle brackets.
        let at = tag.as_ptr().addr() - content.as_ptr().addr();
        found.push((at - 1..at + tag.len() + 1, id));
        true
    });
    found
}

/// A message's text without its sounds' tags; empty when it's no more.
pub fn without_sound_tags(content: &str) -> std::borrow::Cow<'_, str> {
    let tags = sound_tags(content);
    if tags.is_empty() {
        return content.into();
    }
    let mut bare = content.to_owned();
    for (range, _) in tags.into_iter().rev() {
        bare.replace_range(range, "");
    }
    if bare.trim().is_empty() {
        bare.clear();
    }
    bare.into()
}

/// A message's text with each sound's tag written as a speaker and the
/// name `name` knows its id by, for a quote, which plays nothing.
pub fn naming_sounds(
    content: &str,
    name: impl Fn(&str) -> Option<String>,
) -> std::borrow::Cow<'_, str> {
    let tags = sound_tags(content);
    if tags.is_empty() {
        return content.into();
    }
    let mut named = content.to_owned();
    for (range, id) in tags.into_iter().rev() {
        let sound = match name(id).filter(|name| !name.is_empty()) {
            Some(name) => format!("\u{1f50a} {name}"),
            None => "\u{1f50a}".to_owned(),
        };
        named.replace_range(range, &sound);
    }
    named.into()
}

/// The text a reply quotes of `content`, whose message carries `sounds`.
fn quoted(content: &str, sounds: &[MessageSound]) -> String {
    naming_sounds(content, |id| {
        let sound = sounds.iter().find(|sound| sound.id == id)?;
        Some(sound.name.clone())
    })
    .into_owned()
}

/// What a message's `activity` asks, or that it started an Activity
/// (`activity_instance`): its notification says so in Discord's words.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ActivityInvite {
    /// Type 1: join the game its `application` names.
    Join(String),
    /// Type 5: its author asks to be invited to the game.
    JoinRequest(String),
    /// Type 3: listen along on Spotify.
    Listen,
    /// An Activity started in a call.
    Started,
}

impl ActivityInvite {
    /// The invite a message's JSON carries, if any.
    fn of(value: &Value) -> Option<Self> {
        let game = || {
            value["application"]["name"]
                .as_str()
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
        };
        match value["activity"]["type"].as_u64() {
            Some(1) => game().map(Self::Join),
            Some(5) => game().map(Self::JoinRequest),
            Some(3) => Some(Self::Listen),
            _ if value["activity_instance"].is_object() => Some(Self::Started),
            _ => None,
        }
    }
}

/// The interaction an app's message answers, from its
/// `interaction_metadata`, or the deprecated `interaction` without it.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Interaction {
    /// The id INTERACTION_CREATE gave it.
    pub id: String,
    /// Who used it, by id and the name the interaction carries.
    pub user_id: String,
    pub user: String,
    /// The command used, with its subcommands' names, as `ban user`: for a
    /// form's answer, the command that opened the form. None for a button
    /// or a menu.
    pub name: Option<String>,
    /// [`CHAT_INPUT`], [`USER_COMMAND`] or [`MESSAGE_COMMAND`].
    pub command_type: Option<u64>,
    /// The person a user command was used on, by id and name.
    pub target_user: Option<(String, String)>,
    /// The message a message command was used on.
    pub target_message_id: Option<String>,
    /// The message whose button or menu was used.
    pub interacted_message_id: Option<String>,
}

/// An application command's `command_type`: a slash command.
pub const CHAT_INPUT: u64 = 1;
/// One used on a person, from their menu.
pub const USER_COMMAND: u64 = 2;
/// One used on a message, from its menu.
pub const MESSAGE_COMMAND: u64 = 3;

/// The interaction types whose metadata names what was used.
const COMPONENT_INTERACTION: u64 = 3;
const MODAL_SUBMIT: u64 = 5;

impl Interaction {
    fn of(value: &Value) -> Option<Self> {
        let metadata = match &value["interaction_metadata"] {
            Value::Object(_) => &value["interaction_metadata"],
            _ => &value["interaction"],
        };
        // A form's answer names the command, or the button, that opened it.
        let used = match metadata["triggering_interaction_metadata"] {
            Value::Object(_) if metadata["type"].as_u64() == Some(MODAL_SUBMIT) => {
                &metadata["triggering_interaction_metadata"]
            }
            _ => metadata,
        };
        let user = &metadata["user"];
        let id = |value: &Value| value.as_str().map(str::to_owned);
        Some(Self {
            id: metadata["id"].as_str()?.to_owned(),
            user_id: id(&user["id"]).unwrap_or_default(),
            user: ready::display_name(user)
                .unwrap_or("Discord user")
                .to_owned(),
            name: (used["type"].as_u64() != Some(COMPONENT_INTERACTION))
                .then(|| id(&used["name"]))
                .flatten()
                .filter(|name| !name.is_empty()),
            // The deprecated object has no type; it's for slash commands.
            command_type: used["command_type"].as_u64(),
            target_user: id(&used["target_user"]["id"]).map(|target| {
                let name = ready::display_name(&used["target_user"]).unwrap_or("Discord user");
                (target, name.to_owned())
            }),
            target_message_id: id(&used["target_message_id"]),
            interacted_message_id: id(&used["interacted_message_id"]),
        })
    }
}

/// A voice message's recording as Discord describes it, to show before it's
/// downloaded.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct VoiceMessage {
    /// How long it plays, in milliseconds.
    pub duration_ms: u64,
    /// How loud it is along its length: up to 256 points from 0 to 255.
    pub waveform: Arc<[u8]>,
}

impl VoiceMessage {
    /// A voice message's recording, from its message's flags and its first
    /// attachment's `duration_secs` and base64 `waveform`.
    fn of(message: &Value) -> Option<Self> {
        use base64::Engine;
        if message["flags"].as_u64().unwrap_or_default() & IS_VOICE_MESSAGE == 0 {
            return None;
        }
        let recording = &message["attachments"][0];
        let seconds = recording["duration_secs"].as_f64().unwrap_or_default();
        let mut waveform = recording["waveform"]
            .as_str()
            .and_then(|waveform| {
                base64::engine::general_purpose::STANDARD
                    .decode(waveform)
                    .ok()
            })
            .unwrap_or_default();
        waveform.truncate(WAVEFORM_POINTS);
        Some(Self {
            duration_ms: (seconds.max(0.0) * 1000.0).round() as u64,
            waveform: waveform.into(),
        })
    }
}

/// A message's poll, its votes as Discord counted them when the message
/// came, with those that came live since.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Poll {
    pub question: String,
    pub answers: Vec<PollAnswer>,
    /// When it closes, in Unix milliseconds.
    pub expiry: Option<u64>,
    /// One may pick several answers.
    pub multiselect: bool,
    /// The message carried the votes; without them they aren't known,
    /// rather than none.
    pub counted: bool,
    /// Discord counted the votes for the last time, once it closed.
    pub finalized: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PollAnswer {
    pub id: u64,
    pub text: String,
    /// Its emoji as a reaction's key: the emoji itself, or `:name:` for a
    /// custom one, whose id follows.
    pub emoji: Option<(String, Option<String>)>,
    /// Its custom emoji moves.
    #[serde(default)]
    pub animated: bool,
    pub votes: usize,
    /// This account voted for it.
    pub me: bool,
}

impl Poll {
    /// A message's `poll` object.
    fn of(poll: &Value) -> Option<Self> {
        let counts = poll["results"]["answer_counts"].as_array();
        let answers = poll["answers"]
            .as_array()?
            .iter()
            .filter_map(|answer| {
                let id = answer["answer_id"].as_u64()?;
                let media = &answer["poll_media"];
                let count = counts
                    .into_iter()
                    .flatten()
                    .find(|count| count["id"].as_u64() == Some(id));
                let emoji = &media["emoji"];
                Some(PollAnswer {
                    id,
                    text: media["text"].as_str().unwrap_or_default().to_owned(),
                    emoji: match (emoji["id"].as_str(), emoji["name"].as_str()) {
                        // Discord's client sends a custom one without its name.
                        (Some(id), name) => Some((
                            format!(":{}:", name.filter(|name| !name.is_empty()).unwrap_or(id)),
                            Some(id.to_owned()),
                        )),
                        (None, Some(name)) if !name.is_empty() => Some((name.to_owned(), None)),
                        _ => None,
                    },
                    animated: emoji["animated"] == true,
                    votes: count.and_then(|count| count["count"].as_u64()).unwrap_or(0) as usize,
                    me: count.and_then(|count| count["me_voted"].as_bool()) == Some(true),
                })
            })
            .collect();
        Some(Self {
            question: poll["question"]["text"].as_str()?.to_owned(),
            answers,
            expiry: poll["expiry"].as_str().and_then(iso_ms),
            multiselect: poll["allow_multiselect"].as_bool().unwrap_or(false),
            counted: poll["results"].is_object(),
            finalized: poll["results"]["is_finalized"].as_bool().unwrap_or(false),
        })
    }

    /// Whether it no longer takes votes at `now`, in Unix milliseconds.
    pub fn closed(&self, now: u64) -> bool {
        self.finalized || self.expiry.is_some_and(|expiry| expiry <= now)
    }
}

/// A thread a message leads to, as the message carried it; the thread as
/// BACKCORD knows it now, if it does, is newer.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ThreadLink {
    pub id: String,
    pub name: String,
    /// Its messages after the first.
    pub messages: u64,
    pub archived: bool,
}

impl ThreadLink {
    /// A thread's channel object.
    fn of(thread: &Value) -> Option<Self> {
        Some(Self {
            id: thread["id"].as_str()?.to_owned(),
            name: thread["name"].as_str().unwrap_or_default().to_owned(),
            messages: thread["message_count"].as_u64().unwrap_or_default(),
            archived: thread["thread_metadata"]["archived"]
                .as_bool()
                .unwrap_or(false),
        })
    }
}

/// A forward's original: its server, none for a DM, its channel and its id.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ForwardSource {
    pub guild: Option<String>,
    pub channel: String,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Reply {
    Message {
        /// The original message's id.
        id: String,
        author_id: String,
        author: String,
        content: String,
    },
    Deleted,
    /// Discord didn't look the original up, as in the MESSAGE_UPDATE that
    /// brings a link's preview: it may well still be there.
    Unknown {
        /// The original's id, in the reply's channel, empty when Discord
        /// didn't name it.
        id: String,
    },
}

impl Reply {
    /// The quote of an original message as Discord sends it.
    pub fn of(original: &Value) -> Self {
        Self::Message {
            id: original["id"].as_str().unwrap_or_default().into(),
            author_id: original["author"]["id"].as_str().unwrap_or_default().into(),
            author: author_name(original).into(),
            content: {
                let content = original["content"].as_str().unwrap_or_default();
                quoted(content, &MessageSound::all(original, content))
            },
        }
    }

    /// The quote of an original message already parsed.
    pub fn quoting(original: &Message) -> Self {
        Self::Message {
            id: original.id.clone(),
            author_id: original.author_id.clone(),
            author: original.author.clone(),
            content: quoted(&original.content, &original.sounds),
        }
    }
}

/// What Discord marked a picture or video as showing, in its `flags` or
/// its embed's.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct Sensitive {
    pub sexual: bool,
    pub gore: bool,
    pub self_harm: bool,
}

impl Sensitive {
    /// The marks of an attachment, an embed or an unfurled media item.
    pub(crate) fn of(value: &Value) -> Self {
        let flags = value["flags"].as_u64().unwrap_or_default();
        Self {
            sexual: flags & CONTAINS_EXPLICIT_MEDIA != 0,
            gore: flags & CONTAINS_GORE != 0,
            self_harm: flags & CONTAINS_SELF_HARM != 0,
        }
    }

    /// Whether Discord marked it at all.
    pub fn any(self) -> bool {
        self.sexual || self.gore || self.self_harm
    }

    /// What either of the two says.
    pub(crate) fn or(self, other: Self) -> Self {
        Self {
            sexual: self.sexual || other.sexual,
            gore: self.gore || other.gore,
            self_harm: self.self_harm || other.self_harm,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Attachment {
    pub name: String,
    pub size: Option<u64>,
    pub url: Arc<str>,
    pub image: bool,
    /// The image's width and height.
    pub dimensions: Option<(u32, u32)>,
    /// The image scaled down by Discord's media proxy, for previews.
    pub preview_url: Option<String>,
    /// The image scaled down to fit the viewer, by the same proxy.
    pub view_url: Option<String>,
    /// A still picture to show when the preview, a video, can't be shown:
    /// a Tenor or Giphy GIF's first frame.
    #[serde(default)]
    pub still_url: Option<String>,
    /// A tiny blurred copy to show while the preview comes: a thumbhash, in
    /// base64.
    #[serde(default)]
    pub placeholder: Option<String>,
    /// The size its preview shows at, which is fetched at more of the
    /// display's pixels.
    #[serde(default)]
    pub shown_size: Option<(u32, u32)>,
    /// A video that plays in place of the picture, which is its poster: an
    /// attached video, or a link's through the media proxy.
    #[serde(default)]
    pub video_url: Option<String>,
    /// The address a GIF or moving picture linked on its own was sent as,
    /// which Discord's client keeps it among the favourites by: a GIF's page,
    /// or the picture's own address.
    #[serde(default, alias = "page_url")]
    pub link_url: Option<Arc<str>>,
    /// It moves: Discord marks it animated, or it's a GIF.
    #[serde(default)]
    pub animated: bool,
    pub shown: Shown,
    /// Marked as a spoiler: by a name starting `SPOILER_`, or by its flags.
    pub spoiler: bool,
    /// What Discord marked it as showing, which the account's content
    /// filters cover.
    #[serde(default)]
    pub sensitive: Sensitive,
    /// Its alt text, which a screen reader reads in place of the picture.
    #[serde(default)]
    pub description: Option<String>,
}

impl Attachment {
    /// Asks for its pictures at the display's scale now, when that's sharper
    /// than they were asked for at: the preview's address before and after,
    /// when it changed.
    pub fn sharpen(&mut self) -> Option<(String, String)> {
        let (width, height) = self.dimensions?;
        if !self.animated
            && let Some(view) = &mut self.view_url
            && let Some(size) = fit_in(
                (u64::from(width), u64::from(height)),
                at_scale((VIEW_WIDTH, VIEW_HEIGHT)),
            )
            && let Some(sharper) = asked_larger(view, size)
        {
            *view = sharper;
        }
        // Small ones are asked for at twice the size they show at already.
        let shown = self.shown_size?;
        let small = match self.shown {
            Shown::Thumbnail(_) | Shown::Sticker => true,
            Shown::Component(_) => {
                u64::from(shown.0.max(shown.1)) <= crate::components::THUMBNAIL_SIZE
            }
            Shown::Message | Shown::Embed(_) | Shown::Poster(_) => false,
        };
        if small {
            return None;
        }
        let across = f64::from(shown.0) / f64::from(width.max(1));
        let down = f64::from(shown.1) / f64::from(height.max(1));
        let scale = (across.max(down) * picture_scale()).min(1.0);
        let side = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
        let preview = self.preview_url.as_mut()?;
        let sharper = asked_larger(preview, (side(width), side(height)))?;
        Some((std::mem::replace(preview, sharper.clone()), sharper))
    }
}

/// `url`, as [`scaled_url`] made it, asking for `width` by `height` instead,
/// when that's larger by more than rounding.
fn asked_larger(url: &str, (width, height): (u32, u32)) -> Option<String> {
    let (start, size) = url.rsplit_once("width=")?;
    let (across, down) = size.split_once("&height=")?;
    let across: u32 = across.parse().ok()?;
    let down: u32 = down.parse().ok()?;
    (width > across + 2 || height > down + 2)
        .then(|| format!("{start}width={width}&height={height}"))
}

/// Where a message's picture shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Shown {
    /// With the message's attached files and images.
    #[default]
    Message,
    /// Large, in the embed at this index.
    Embed(usize),
    /// Small, beside the text of the embed at this index.
    Thumbnail(usize),
    /// Large, as the poster of the video embed at this index.
    Poster(usize),
    /// On its own, without a frame: a sticker.
    Sticker,
    /// In the component row with this slot: [`crate::components::Row::Media`]
    /// or a section's thumbnail.
    Component(usize),
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Reaction {
    /// What BACKCORD shows: the emoji itself, or `:name:` for a custom one.
    pub key: String,
    /// What Discord's API takes: the emoji itself, or `name:id`.
    pub emoji: String,
    pub count: usize,
    pub me: bool,
    /// A custom emoji that moves, which Discord shows as a GIF; messages
    /// kept before this was known have none.
    #[serde(default)]
    pub animated: bool,
    /// How many gave it as a super reaction, which Discord keeps apart from
    /// `count`, the plain ones.
    #[serde(default)]
    pub burst: usize,
    /// This account gave it as a super reaction.
    #[serde(default)]
    pub me_burst: bool,
    /// The colours Discord has the super reactions glow in, as hex.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub burst_colors: Vec<String>,
}

impl Message {
    /// Whether it calls on this account, `me`, as Discord highlights it: by
    /// name, through one of its roles in a server it has `marks` in, or
    /// with @everyone or @here, unless its notification settings there
    /// suppress those; or as a reply to its message. Its own messages never
    /// do.
    pub fn mentions_me(&self, me: &str, marks: Option<&ServerMarks>) -> bool {
        self.names_me(me, marks) || self.replies_to(me)
    }

    /// Whether it calls on `me` as Discord's client highlights it: by name,
    /// a role or @everyone, as [`Self::mentions_me`] says. A reply that pings
    /// puts the author it replies to in `mentions`, so it counts as a call
    /// on them, as it does in Discord, which tints every reply that pings
    /// you and none that doesn't.
    pub fn names_me(&self, me: &str, marks: Option<&ServerMarks>) -> bool {
        if self.author_id == me {
            return false;
        }
        let named = self.mentions.iter().any(|user| user == me);
        let everyone = self.mention_everyone && marks.is_some_and(|marks| !marks.suppress_everyone);
        let role = marks.is_some_and(|marks| {
            !marks.suppress_roles
                && self
                    .mention_roles
                    .iter()
                    .any(|role| marks.roles.contains(role))
        });
        named || everyone || role
    }

    /// Whether it replies to a message of `me`'s, not being its own.
    pub fn replies_to(&self, me: &str) -> bool {
        self.author_id != me
            && matches!(&self.reply, Some(Reply::Message { author_id, .. }) if author_id == me)
    }

    /// Seconds since the Unix epoch, from the message's snowflake.
    pub fn timestamp(&self) -> u64 {
        snowflake_ms(&self.id) / 1000
    }

    pub fn order(&self) -> u64 {
        self.id.parse().unwrap_or_default()
    }

    /// Adds or removes this account's or someone else's reaction. This
    /// account's reaction counts once: adding it again, or removing it when
    /// it isn't there, changes nothing, as clicks faster than the gateway
    /// can bring such events. `burst` is the colours of a super reaction,
    /// which counts apart from the plain ones.
    pub fn react(
        &mut self,
        key: &str,
        emoji: &str,
        animated: bool,
        me: bool,
        added: bool,
        burst: Option<&[String]>,
    ) {
        // By the emoji itself: two of one name have the same key.
        match self
            .reactions
            .iter()
            .position(|reaction| same_emoji(&reaction.emoji, emoji))
        {
            Some(index) => {
                let reaction = &mut self.reactions[index];
                reaction.animated |= animated;
                if let Some(colors) = burst {
                    if me && reaction.me_burst == added {
                        return;
                    }
                    if added {
                        reaction.burst += 1;
                        reaction.me_burst |= me;
                        if !colors.is_empty() {
                            colors.clone_into(&mut reaction.burst_colors);
                        }
                    } else {
                        reaction.burst = reaction.burst.saturating_sub(1);
                        reaction.me_burst &= !me;
                    }
                } else {
                    if me && reaction.me == added {
                        return;
                    }
                    if added {
                        reaction.count += 1;
                        reaction.me |= me;
                    } else {
                        reaction.count = reaction.count.saturating_sub(1);
                        reaction.me &= !me;
                    }
                }
                if reaction.count == 0 && reaction.burst == 0 {
                    self.reactions.remove(index);
                }
            }
            None if added => self.reactions.push(Reaction {
                key: key.to_owned(),
                emoji: emoji.to_owned(),
                count: usize::from(burst.is_none()),
                me: me && burst.is_none(),
                animated,
                burst: usize::from(burst.is_some()),
                me_burst: me && burst.is_some(),
                burst_colors: burst.map(<[String]>::to_vec).unwrap_or_default(),
            }),
            None => {}
        }
    }

    /// Adds or removes this account's or someone else's vote for `answer`.
    pub fn vote(&mut self, answer: u64, me: bool, added: bool) {
        let Some(answer) = self
            .poll
            .as_mut()
            .and_then(|poll| poll.answers.iter_mut().find(|known| known.id == answer))
        else {
            return;
        };
        if added {
            answer.votes += 1;
            answer.me |= me;
        } else {
            answer.votes = answer.votes.saturating_sub(1);
            answer.me &= !me;
        }
    }
}

pub fn snowflake_ms(id: &str) -> u64 {
    id.parse::<u64>()
        .map_or(0, |id| (id >> 22) + DISCORD_EPOCH_MS)
}

/// The smallest snowflake at a time in Unix milliseconds.
pub fn snowflake_at(ms: u64) -> u64 {
    ms.saturating_sub(DISCORD_EPOCH_MS) << 22
}

/// Unix milliseconds of an ISO 8601 time as Discord writes them, such as
/// `2026-10-06T14:05:00.123000+00:00`.
pub fn iso_ms(text: &str) -> Option<u64> {
    let number = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    let rest = text.get(19..)?;
    let (fraction, zone) = match rest.strip_prefix('.') {
        Some(rest) => {
            let digits = rest
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(rest.len());
            let millis = format!("{:0<3}", &rest[..digits.min(3)]);
            (millis.parse::<i64>().ok()?, &rest[digits..])
        }
        None => (0, rest),
    };
    let offset = match zone {
        "" | "Z" => 0,
        zone => {
            let sign = if zone.starts_with('-') { -1 } else { 1 };
            let hours: i64 = zone.get(1..3)?.parse().ok()?;
            let minutes: i64 = zone.get(4..6)?.parse().ok()?;
            sign * (hours * 60 + minutes) * 60
        }
    };
    // Howard Hinnant's days-from-civil algorithm.
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let seconds = days * 86_400 + hour * 3600 + minute * 60 + second - offset;
    u64::try_from(seconds * 1000 + fraction).ok()
}

/// A nonce like the official client's: a snowflake for the current time, or
/// a millisecond after the last one given, so no two are the same: Discord
/// drops a message whose nonce it already has.
pub fn nonce() -> String {
    static LAST: std::sync::Mutex<u64> = std::sync::Mutex::new(0);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let mut last = LAST.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    *last = snowflake_at(now).max(*last + (1 << 22));
    last.to_string()
}

/// How long a call lasted, as Discord says it.
fn lasted(ms: u64) -> String {
    let minutes = (ms + 30_000) / 60_000;
    match minutes {
        0 => "a few seconds".into(),
        1 => "a minute".into(),
        2..45 => format!("{minutes} minutes"),
        45..90 => "an hour".into(),
        _ => format!("{} hours", (minutes + 30) / 60),
    }
}

/// Whether a message of this kind was written, by a person or by an app
/// answering one's command, rather than a notice such as a join or a pin.
pub(crate) fn written(kind: u64) -> bool {
    matches!(
        kind,
        DEFAULT | REPLY | CHAT_INPUT_COMMAND | CONTEXT_MENU_COMMAND
    )
}

/// What a notice in place of a message tells of, as Discord's client marks
/// it with an icon and links.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Notice {
    /// Its author pinned a message, by id, which the notice links to.
    Pinned(Option<String>),
    Joined,
    ThreadStarted,
    /// A call, as kept before BACKCORD knew who took part.
    Call,
    /// A closed poll, as kept before BACKCORD read its results.
    PollResult,
    /// A closed poll and how it went.
    PollClosed(Box<PollClosed>),
    /// A call: who took part, by id, and how long it lasted once it ended.
    Called {
        participants: Vec<String>,
        lasted: Option<String>,
    },
    /// Its author added someone to the group or thread.
    Added(Named),
    /// Its author removed someone from the group or thread.
    Removed(Named),
    /// Its author left the group or thread.
    Left,
    Renamed,
    IconChanged,
    /// Its author boosted the server, which reached this level, if any.
    Boosted(Option<u8>),
    /// An announcement channel was followed into this one.
    Followed,
    DiscoveryRemoved,
    DiscoveryRelisted,
    DiscoveryWarning,
    /// AutoMod flagged its author's message.
    AutoMod,
    /// Its author joined or renewed a role subscription.
    Subscribed,
    StageStarted,
    StageEnded,
    Speaker,
    RaisedHand,
    StageTopic,
    /// Its author turned the server's security actions on, until this
    /// time (milliseconds since the Unix epoch) when Discord says.
    SecurityOn(Option<u64>),
    SecurityOff,
    Raid,
    FalseAlarm,
    /// Its author bought one of the server's products.
    Purchased,
    /// Its author upgraded an app or their streaming for the server.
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
    /// kicking or banning someone.
    Report(Named),
    /// Its author resolved a report in another way.
    ReportClosed,
    VoiceHangout,
    /// Its author accepted this account's friend request.
    FriendAccepted,
}

/// How a closed poll went, from its result's embed:
/// <https://docs.discord.food/resources/message#poll-result-notifications>.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PollClosed {
    /// The poll's message, by id.
    pub poll: Option<String>,
    pub question: String,
    /// Every vote cast.
    pub total: u64,
    /// None without votes, or when several answers had the most.
    pub winner: Option<PollWinner>,
    /// Several answers had the most votes.
    pub tied: bool,
}

/// The answer a poll closed with the most votes for.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PollWinner {
    pub text: String,
    /// Its emoji's key and a custom one's id, as [`PollAnswer::emoji`].
    pub emoji: Option<(String, Option<String>)>,
    pub animated: bool,
    pub votes: u64,
}

/// Someone a notice names besides its author: a user's id and name.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Named {
    pub id: String,
    pub name: String,
}

/// In a notice's words, where the person it names goes, or its author
/// when their name doesn't lead (a missed call, AutoMod's alert).
pub const NAMED: &str = "{}";
/// In a notice's words, where its server's name goes.
const SERVER: &str = "{server}";

/// How Discord's client greets who joined, picked by when they did.
const JOINS: [&str; 13] = [
    "joined the party.",
    "is here.",
    "Welcome, {}. We hope you brought pizza.",
    "A wild {} appeared.",
    "just landed.",
    "just slid into the server.",
    "just showed up!",
    "Welcome {}. Say hi!",
    "hopped into the server.",
    "Everyone welcome {}!",
    "Glad you're here, {}.",
    "Good to see you, {}.",
    "Yay you made it, {}!",
];

/// A join's words: Discord's by the millisecond it was sent, so everyone
/// reads the same ones; plain ones without its time.
fn joined(value: &Value) -> &'static str {
    value["timestamp"]
        .as_str()
        .and_then(iso_ms)
        .and_then(|ms| JOINS.get((ms % JOINS.len() as u64) as usize))
        .copied()
        .unwrap_or("joined the server.")
}

/// What AutoMod's word of an incident says, by its embed's
/// `notification_type`, a raid without one:
/// <https://docs.discord.food/resources/auto-moderation#automod-incident-notification>.
fn incident(embed: &Value) -> &'static str {
    let field = |name: &str| embed_field(embed, name);
    match field("notification_type").unwrap_or("raid") {
        "activity_alerts_enabled" => "Activity alerts are now on in this server.",
        "interaction_blocked" => "AutoMod blocked an app's answer in this server.",
        "mention_raid" => "AutoMod detected a mention raid in this server.",
        _ if field("raid_type") == Some("MENTION_RAID") => {
            "AutoMod detected a mention raid in this server."
        }
        _ => "AutoMod detected a raid in this server.",
    }
}

/// What a notice reads, by Discord's message type, as Discord's client words
/// it after its author's name, and what it tells of; `None` for a kind
/// BACKCORD doesn't show.
fn notice_of(kind: u64, value: &Value) -> Option<(String, Notice)> {
    let content = inert(value["content"].as_str().unwrap_or_default());
    let content = content.as_str();
    let named = || {
        let user = &value["mentions"][0];
        Some(Named {
            id: user["id"].as_str()?.to_owned(),
            name: ready::display_name(user)
                .unwrap_or("Discord user")
                .to_owned(),
        })
    };
    Some(match kind {
        RECIPIENT_ADD => (format!("added {NAMED} to the group."), Notice::Added(named()?)),
        RECIPIENT_REMOVE => match named()? {
            named if value["author"]["id"].as_str() == Some(named.id.as_str()) => {
                ("left the group.".to_owned(), Notice::Left)
            }
            named => (
                format!("removed {NAMED} from the group."),
                Notice::Removed(named),
            ),
        },
        // Discord updates it with when the call ended.
        CALL => {
            let lasted = value["call"]["ended_timestamp"]
                .as_str()
                .and_then(iso_ms)
                .map(|ended| {
                    let started = value["id"].as_str().map_or(ended, snowflake_ms);
                    lasted(ended.saturating_sub(started))
                });
            (
                match &lasted {
                    Some(lasted) => format!("started a call that lasted {lasted}."),
                    None => "started a call.".to_owned(),
                },
                Notice::Called {
                    participants: ids(&value["call"]["participants"], Value::as_str),
                    lasted,
                },
            )
        }
        CHANNEL_NAME_CHANGE if content.is_empty() => {
            ("removed the custom group name.".to_owned(), Notice::Renamed)
        }
        CHANNEL_NAME_CHANGE => (
            format!("changed the group name: {content}."),
            Notice::Renamed,
        ),
        CHANNEL_ICON_CHANGE => ("changed the group icon.".to_owned(), Notice::IconChanged),
        PINNED => (
            "pinned a message.".to_owned(),
            Notice::Pinned(
                value["message_reference"]["message_id"]
                    .as_str()
                    .map(str::to_owned),
            ),
        ),
        MEMBER_JOIN => (joined(value).to_owned(), Notice::Joined),
        BOOST..=BOOST_TIER_3 => {
            let boosted = match content {
                "" => "just boosted the server!".to_owned(),
                times => format!("just boosted the server {times} times!"),
            };
            let level = u8::try_from(kind - BOOST).ok().filter(|level| *level > 0);
            (
                match level {
                    Some(level) => format!("{boosted} {SERVER} has achieved Level {level}!"),
                    None => boosted,
                },
                Notice::Boosted(level),
            )
        }
        // Its content names the channel followed.
        CHANNEL_FOLLOW_ADD => (
            format!(
                "has added {content} to this channel. Its most important updates will show up here."
            ),
            Notice::Followed,
        ),
        DISCOVERY_DISQUALIFIED => (
            "This server has been removed from Server Discovery because it no longer passes all the requirements. Check Server Settings for more details.".to_owned(),
            Notice::DiscoveryRemoved,
        ),
        DISCOVERY_REQUALIFIED => (
            "This server is eligible for Server Discovery again and has been automatically relisted!".to_owned(),
            Notice::DiscoveryRelisted,
        ),
        DISCOVERY_INITIAL_WARNING => (
            "This server has failed Discovery activity requirements for 1 week. If this server fails for 4 weeks in a row, it will be automatically removed from Discovery.".to_owned(),
            Notice::DiscoveryWarning,
        ),
        DISCOVERY_FINAL_WARNING => (
            "This server has failed Discovery activity requirements for 3 weeks in a row. If this server fails for 1 more week, it will be removed from Discovery.".to_owned(),
            Notice::DiscoveryWarning,
        ),
        THREAD_CREATED => (format!("started a thread: {content}."), Notice::ThreadStarted),
        AUTO_MODERATION_ACTION
            if value["embeds"][0]["type"] == "auto_moderation_notification" =>
        {
            (incident(&value["embeds"][0]).to_owned(), Notice::Incident)
        }
        // The alert's author is who wrote what AutoMod flagged; its embed's
        // fields name the rule.
        AUTO_MODERATION_ACTION => {
            let rule = embed_field(&value["embeds"][0], "rule_name").map(inert);
            (
                match rule {
                    Some(rule) => {
                        format!("AutoMod flagged a message from {NAMED}. Rule: {rule}")
                    }
                    None => format!("AutoMod flagged a message from {NAMED}"),
                },
                Notice::AutoMod,
            )
        }
        ROLE_SUBSCRIPTION_PURCHASE => {
            let data = &value["role_subscription_data"];
            let tier = inert(data["tier_name"].as_str()?);
            let months = data["total_months_subscribed"].as_u64().unwrap_or_default();
            let renewed = data["is_renewal"].as_bool().unwrap_or(false);
            let month = if months == 1 { "month" } else { "months" };
            (
                match (renewed, months) {
                    (false, 0 | 1) => format!("joined {tier} as a subscriber of {SERVER}!"),
                    (true, 0 | 1) => format!("renewed {tier} in their {SERVER} membership!"),
                    (false, _) => format!(
                        "joined {tier} and has been a subscriber of {SERVER} for {months} {month}!"
                    ),
                    (true, _) => format!(
                        "renewed {tier} and has been a subscriber of {SERVER} for {months} {month}!"
                    ),
                },
                Notice::Subscribed,
            )
        }
        // A Stage's notices carry its topic.
        STAGE_START => (format!("started {content}"), Notice::StageStarted),
        STAGE_END => (format!("ended {content}"), Notice::StageEnded),
        STAGE_SPEAKER => ("is now a speaker.".to_owned(), Notice::Speaker),
        STAGE_RAISE_HAND => ("requested to speak.".to_owned(), Notice::RaisedHand),
        STAGE_TOPIC => (
            format!("changed the Stage topic: {content}"),
            Notice::StageTopic,
        ),
        APPLICATION_PREMIUM => (
            format!(
                "upgraded {} to premium for this server!",
                inert(
                    value["application"]["name"]
                        .as_str()
                        .unwrap_or("a deleted application")
                )
            ),
            Notice::Upgraded,
        ),
        // Its content is when the security actions end.
        SECURITY_ON => (
            format!("enabled security actions until {content}."),
            Notice::SecurityOn(iso_ms(content)),
        ),
        SECURITY_OFF => ("disabled security actions.".to_owned(), Notice::SecurityOff),
        REPORT_RAID => (format!("reported a raid in {SERVER}."), Notice::Raid),
        REPORT_FALSE_ALARM => (
            format!("reported a false alarm in {SERVER}."),
            Notice::FalseAlarm,
        ),
        PURCHASE_NOTIFICATION => (
            format!(
                "has purchased {}!",
                inert(
                    value["purchase_notification"]["guild_product_purchase"]["product_name"]
                        .as_str()?
                )
            ),
            Notice::Purchased,
        ),
        // Its author is the poll's.
        POLL_RESULT => {
            let closed = poll_closed(value);
            (
                inert(&poll_result(&closed)),
                Notice::PollClosed(Box::new(closed)),
            )
        }
        HD_STREAMING_UPGRADED => ("activated HD Splash Potion".to_owned(), Notice::Upgraded),
        PREMIUM_GROUP_INVITE => (
            "sent an invite to join a group Nitro subscription.".to_owned(),
            Notice::Upgraded,
        ),
        INVITE_REMINDER => (
            "Wondering who to invite? Start by inviting anyone who can help you build the server!".to_owned(),
            Notice::InviteReminder,
        ),
        // Only when the message it was started from is gone: see `parse`.
        THREAD_STARTER_MESSAGE => (
            "Sorry, we couldn't load the first message in this thread".to_owned(),
            Notice::StarterMissing,
        ),
        // Who applied is only in the request itself; the content names the
        // server.
        JOIN_REQUEST_ACCEPTED => (
            format!("The application to {content} was approved! Welcome!"),
            Notice::JoinRequest,
        ),
        JOIN_REQUEST_REJECTED => (
            format!("The application to {content} was rejected."),
            Notice::JoinRequest,
        ),
        JOIN_REQUEST_WITHDRAWN => (
            format!("The application to {content} has been withdrawn."),
            Notice::JoinRequest,
        ),
        REPORT_DELETED => ("deleted the message".to_owned(), Notice::ReportClosed),
        REPORT_TIMED_OUT => (format!("timed out {NAMED}"), Notice::Report(named()?)),
        REPORT_KICKED => (format!("kicked {NAMED}"), Notice::Report(named()?)),
        REPORT_BANNED => (format!("banned {NAMED}"), Notice::Report(named()?)),
        REPORT_CLOSED => ("resolved this flag".to_owned(), Notice::ReportClosed),
        VOICE_SESSION => ("started a voice hangout.".to_owned(), Notice::VoiceHangout),
        FRIEND_REQUEST_ACCEPTED => (
            "accepted your friend request.".to_owned(),
            Notice::FriendAccepted,
        ),
        _ => return None,
    })
}

/// People's text in a notice (a group's or thread's name, a Stage's topic,
/// a rule's, a tier's), kept from reading as the notice's own words: a word
/// joiner, which doesn't show, breaks [`NAMED`], [`SERVER`] and "the
/// group" in it, which [`Message::notice_words`] and [`Message::said`]
/// replace.
fn inert(text: &str) -> String {
    text.replace('{', "{\u{2060}")
        .replace("the group", "the\u{2060} group")
}

/// Where a notice is read: the name of the server it's in, if any (a
/// thread's notices then speak of the thread, not a group), this account,
/// and how a time reads there.
pub struct Reader<'a> {
    pub server: Option<&'a str>,
    pub me: Option<&'a str>,
    pub time: &'a dyn Fn(u64) -> String,
}

impl Message {
    /// A notice's words where `reader` reads them, as Discord's client words
    /// them: after its author's name, unless [`NAMED`] in them stands for
    /// the author, or the notice is the server's own
    /// ([`Notice::authorless`]). A missed call says so.
    pub fn notice_words(&self, reader: &Reader<'_>) -> Option<String> {
        let system = self.system.as_deref()?;
        let mut words = match &self.notice {
            Some(Notice::Called { lasted, .. }) if self.missed_call(reader.me) => match lasted {
                Some(lasted) => format!("You missed a call from {NAMED} that lasted {lasted}."),
                None => format!("You missed a call from {NAMED}."),
            },
            Some(Notice::SecurityOn(Some(until))) => {
                format!("enabled security actions until {}.", (reader.time)(*until))
            }
            _ => system.to_owned(),
        };
        if reader.server.is_some()
            && matches!(
                self.notice,
                Some(Notice::Added(_) | Notice::Removed(_) | Notice::Left | Notice::Renamed)
            )
        {
            words = words
                .replace("the group name", "the channel name")
                .replace("the group", "the thread");
        }
        Some(words.replace(SERVER, reader.server.unwrap_or("This server")))
    }

    /// A call's notice that `me` neither started nor took part in.
    pub fn missed_call(&self, me: Option<&str>) -> bool {
        match (&self.notice, me) {
            (Some(Notice::Called { participants, .. }), Some(me)) => {
                me != self.author_id && !participants.iter().any(|joined| joined == me)
            }
            _ => false,
        }
    }

    /// Who a notice names besides its author.
    pub fn named(&self) -> Option<&Named> {
        match self.notice.as_ref()? {
            Notice::Added(named) | Notice::Removed(named) | Notice::Report(named) => Some(named),
            _ => None,
        }
    }

    /// A notice's whole line where `reader` reads it: `author` and
    /// `named`, the names of its author and of who it names, in place.
    pub fn said(&self, author: &str, named: Option<&str>, reader: &Reader<'_>) -> Option<String> {
        let words = self.notice_words(reader)?;
        let named = named.or_else(|| self.named().map(|named| named.name.as_str()));
        Some(match named {
            Some(named) if words.contains(NAMED) => {
                format!("{author} {}", words.replacen(NAMED, named, 1))
            }
            None if words.contains(NAMED) => words.replacen(NAMED, author, 1),
            _ if self.notice.as_ref().is_some_and(Notice::authorless) => words,
            // A possessive follows the name without a space.
            _ if words.starts_with('\'') => format!("{author}{words}"),
            _ => format!("{author} {words}"),
        })
    }
}

impl Notice {
    /// The notice is the server's own, read without its author's name.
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

/// A message object, from the API or the gateway. Kinds BACKCORD doesn't show,
/// such as boosts, give `None`.
pub fn parse(value: &Value) -> Option<Message> {
    let kind = value["type"].as_u64().unwrap_or(DEFAULT);
    // A thread's first message shows the one it was started from, as
    // Discord's client does; with that one gone, a notice says so.
    let original = &value["referenced_message"];
    if kind == THREAD_STARTER_MESSAGE && original.is_object() {
        let mut message = parse(original)?;
        message.id = value["id"].as_str()?.into();
        message.channel_id = value["channel_id"].as_str().unwrap_or_default().into();
        message.nonce = None;
        message.editable = false;
        message.forwardable = false;
        message.undeletable = true;
        message.invoker = None;
        message.thread = None;
        return Some(message);
    }
    let (system, notice) = if written(kind) || SHOWN_AS_CONTENT.contains(&kind) {
        (None, None)
    } else {
        let (system, notice) = notice_of(kind, value)?;
        (Some(system), Some(notice))
    };
    let author = &value["author"];
    // A forward's own content is empty: what it shows is the copy of the
    // original it carries.
    let forwarded = value["message_reference"]["type"].as_u64() == Some(FORWARD);
    let shown = match &value["message_snapshots"][0]["message"] {
        snapshot @ Value::Object(_) if forwarded => snapshot,
        _ => value,
    };
    // `null` says the original was deleted; no field at all says nothing.
    // An app's answer to a command used on a message quotes that message,
    // and one to a button or menu the message that has it, when Discord
    // doesn't make it a reply itself. A type 23 answer that names a message
    // replies to it even without the metadata saying it's a message
    // command's (docs.discord.food gives `referenced_message` for type 23).
    let interaction = Interaction::of(value);
    let quoted = interaction
        .as_ref()
        .and_then(|interaction| interaction_quotes(value, interaction));
    let replies = kind == REPLY
        || quoted.is_some()
        || (kind == CONTEXT_MENU_COMMAND && value["message_reference"]["message_id"].is_string());
    let reply = replies.then(|| match value.get("referenced_message") {
        Some(original @ Value::Object(_)) => Reply::of(original),
        Some(_) => Reply::Deleted,
        None => Reply::Unknown {
            id: value["message_reference"]["message_id"]
                .as_str()
                .or(quoted.as_deref())
                .unwrap_or_default()
                .into(),
        },
    });
    let attachment_ids: Vec<String> = shown["attachments"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|attachment| attachment["url"].is_string() && attachment["filename"].is_string())
        .map(|attachment| attachment["id"].as_str().unwrap_or_default().to_owned())
        .collect();
    let attachments = shown["attachments"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|attachment| {
            let kind = attachment["content_type"].as_str().unwrap_or_default();
            let image = kind.starts_with("image/");
            let url: Arc<str> = attachment["url"].as_str()?.into();
            let name = attachment["filename"].as_str()?;
            // The media proxy makes a video's poster from its first frame;
            // one it has no size for plays without.
            let video = plays_as_video(Some(kind), name);
            Some(Attachment {
                name: name.into(),
                size: attachment["size"].as_u64(),
                image,
                dimensions: (image || video)
                    .then(|| {
                        let side = |name: &str| u32::try_from(attachment[name].as_u64()?).ok();
                        Some((side("width")?, side("height")?))
                    })
                    .flatten(),
                preview_url: (image || video)
                    .then(|| shown_url(attachment, PREVIEW_WIDTH, PREVIEW_HEIGHT, image))
                    .flatten(),
                view_url: image.then(|| viewed_url(attachment, true)).flatten(),
                video_url: video.then(|| url.to_string()),
                link_url: None,
                animated: image && animated(attachment),
                url,
                still_url: None,
                placeholder: placeholder(attachment),
                shown_size: fitted(attachment, PREVIEW_WIDTH, PREVIEW_HEIGHT),
                shown: Shown::Message,
                spoiler: name.starts_with("SPOILER_")
                    || attachment["flags"].as_u64().unwrap_or_default() & IS_SPOILER != 0,
                description: alt_text(&attachment["description"]),
                sensitive: Sensitive::of(attachment),
            })
        })
        .collect::<Vec<_>>();
    let reactions = value["reactions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|reaction| {
            let (key, emoji) = emoji(&reaction["emoji"])?;
            // `count` totals both kinds; `count_details` splits them.
            let details = &reaction["count_details"];
            let total = reaction["count"].as_u64().unwrap_or(1) as usize;
            let burst = details["burst"].as_u64().unwrap_or(0) as usize;
            let count = details["normal"]
                .as_u64()
                .map_or(total.saturating_sub(burst), |normal| normal as usize);
            Some(Reaction {
                key,
                emoji,
                count,
                me: reaction["me"].as_bool().unwrap_or(false),
                animated: reaction["emoji"]["animated"].as_bool().unwrap_or(false),
                burst,
                me_burst: reaction["me_burst"].as_bool().unwrap_or(false),
                burst_colors: colors(&reaction["burst_colors"]),
            })
        })
        .collect();
    let mut content = shown["content"].as_str().unwrap_or_default().to_owned();
    // A gift's link is in its embed, and shows as if written.
    if kind == CUSTOM_GIFT
        && let Some(link) = shown["embeds"][0]["url"].as_str()
        && !content.contains(link)
    {
        if !content.is_empty() {
            content.push('\n');
        }
        content.push_str(link);
    }
    // AutoMod's alert shows the words it flagged in a card, as Discord's
    // client does, without the rule's other fields.
    let flagged = (kind == AUTO_MODERATION_ACTION).then(|| {
        let words = &shown["embeds"][0]["description"];
        match (words, automod_context_link(shown)) {
            // AutoMod Context: the card's title goes to the messages
            // around the one flagged.
            (Value::String(_), Some(link)) => serde_json::json!([{
                "title": "Jump to the messages around it",
                "url": link,
                "description": words,
            }]),
            (Value::String(_), None) => serde_json::json!([{"description": words}]),
            _ => Value::Null,
        }
    });
    let embeds = if let Some(flagged) = &flagged {
        embed::parse(flagged)
    } else if kind != CUSTOM_GIFT
        && shown["flags"].as_u64().unwrap_or_default() & SUPPRESS_EMBEDS == 0
    {
        embed::parse(&shown["embeds"])
    } else {
        embed::parse(&Value::Null)
    };
    // ImageLink: the link stays over the picture it shows.
    if !keep_image_links() && embeds.hides.iter().any(|link| link == content.trim()) {
        content.clear();
    }
    // A message of components alone shows its files only where its
    // components place them.
    let components = components::parse(&shown["components"]);
    let mut attachments =
        if shown["flags"].as_u64().unwrap_or_default() & components::IS_COMPONENTS_V2 == 0 {
            attachments
        } else {
            Vec::new()
        };
    // A link in a spoiler spoils its preview too.
    let spoiled = spoils_links(&content);
    let unlocked = embeds.embeds.is_empty() && embeds.pictures.is_empty() && unlock_embeds();
    attachments.extend(embeds.pictures.into_iter().map(|mut picture| {
        picture.spoiler |= spoiled;
        picture
    }));
    // Unlock Embeds: pictures and videos linked where Discord shows no
    // preview, such as a server that doesn't allow embeds.
    if unlocked {
        attachments.extend(linked_media(&content, spoiled));
    }
    // All sticker formats use the picture pipeline, including Lottie JSON.
    for sticker in shown["sticker_items"].as_array().into_iter().flatten() {
        let (Some(id), Some(name)) = (sticker["id"].as_str(), sticker["name"].as_str()) else {
            continue;
        };
        let format = sticker["format_type"].as_u64().unwrap_or(STICKER_PNG);
        let url = ready::sticker(id, format);
        attachments.push(Attachment {
            name: name.into(),
            size: None,
            url: url.as_str().into(),
            image: true,
            dimensions: Some((STICKER_SIZE, STICKER_SIZE)),
            preview_url: Some(url.clone()),
            view_url: Some(url),
            still_url: None,
            placeholder: None,
            shown_size: None,
            video_url: None,
            link_url: None,
            animated: false,
            shown: Shown::Sticker,
            spoiler: false,
            description: None,
            ..Default::default()
        });
    }
    attachments.extend(components.media);
    let sounds = MessageSound::all(shown, &content);
    Some(Message {
        id: value["id"].as_str()?.into(),
        channel_id: value["channel_id"].as_str().unwrap_or_default().into(),
        // A Rich Presence invite names its game in `application` alone.
        application_id: value["application_id"]
            .as_str()
            .or_else(|| value["application"]["id"].as_str())
            .map(str::to_owned),
        activity: value["activity"]["type"]
            .as_u64()
            .and_then(|kind| u8::try_from(kind).ok()),
        party_id: value["activity"]["party_id"]
            .as_str()
            .filter(|party| !party.is_empty())
            .map(str::to_owned),
        flags: value["flags"].as_u64().unwrap_or_default(),
        nonce: match &value["nonce"] {
            Value::String(nonce) => Some(nonce.clone()),
            Value::Number(nonce) => Some(nonce.to_string()),
            _ => None,
        },
        author_id: author["id"].as_str()?.into(),
        author: author_name(value).into(),
        bot: author["bot"].as_bool().unwrap_or(false),
        verified_bot: author["public_flags"].as_u64().unwrap_or_default() & VERIFIED_BOT != 0,
        content,
        notice,
        system,
        edited: value["edited_timestamp"].is_string(),
        edited_at: value["edited_timestamp"].as_str().and_then(iso_ms),
        reply,
        attachments,
        attachment_ids,
        embeds: embeds.embeds,
        components: components.cards,
        reactions,
        // A poll's question and answers stay as they were sent.
        editable: matches!(kind, DEFAULT | REPLY) && !forwarded && value["poll"].is_null(),
        mentions: ids(&value["mentions"], |user| user["id"].as_str()),
        mention_roles: ids(&value["mention_roles"], Value::as_str),
        mention_everyone: value["mention_everyone"].as_bool().unwrap_or(false),
        thread: match kind {
            // The notice names the thread in its reference, and its name
            // in its content.
            THREAD_CREATED => {
                value["message_reference"]["channel_id"]
                    .as_str()
                    .map(|id| ThreadLink {
                        id: id.to_owned(),
                        name: value["content"].as_str().unwrap_or_default().to_owned(),
                        ..Default::default()
                    })
            }
            // A forum post's first message has the post's id, and links
            // to no thread but the one it's in.
            _ => ThreadLink::of(&value["thread"])
                .filter(|thread| value["channel_id"].as_str() != Some(thread.id.as_str())),
        }
        .map(Box::new),
        pinned: value["pinned"].as_bool().unwrap_or(false),
        forwarded,
        forward_source: forwarded
            .then(|| {
                let reference = &value["message_reference"];
                Some(Box::new(ForwardSource {
                    guild: reference["guild_id"].as_str().map(str::to_owned),
                    channel: reference["channel_id"].as_str()?.to_owned(),
                    message: reference["message_id"].as_str()?.to_owned(),
                }))
            })
            .flatten(),
        forwardable: written(kind)
            && value["flags"].as_u64().unwrap_or_default() & !FORWARDABLE_FLAGS == 0
            && [
                "poll",
                "call",
                "activity",
                "activity_instance",
                "shared_client_theme",
            ]
            .iter()
            .all(|field| value[*field].is_null()),
        // Discord keeps a group's or thread's notices of who came and went,
        // calls, and name and icon changes, a thread's start and invites to
        // Nitro.
        undeletable: (RECIPIENT_ADD..=CHANNEL_ICON_CHANGE).contains(&kind)
            || matches!(
                kind,
                THREAD_STARTER_MESSAGE | PREMIUM_REFERRAL | PREMIUM_GROUP_INVITE
            ),
        invoker: invoker(&value["interaction_metadata"]),
        interaction: interaction.map(Box::new),
        poll: Poll::of(&shown["poll"]).map(Box::new),
        ephemeral: value["flags"].as_u64().unwrap_or_default() & EPHEMERAL != 0,
        loading: value["flags"].as_u64().unwrap_or_default() & LOADING != 0,
        voice: VoiceMessage::of(shown),
        deleted: false,
        history: Vec::new(),
        activity_instance: value["activity_instance"]["id"]
            .as_str()
            .filter(|id| !id.is_empty())
            .map(str::to_owned),
        invite: ActivityInvite::of(value),
        sounds,
    })
}

/// The message an app's answer to a message command, a button or a menu
/// quotes: the one it was used on, which a context menu command's answer
/// references, or the one with the button, unless that's the answer itself,
/// which the button updated.
fn interaction_quotes(value: &Value, interaction: &Interaction) -> Option<String> {
    let id = value["id"].as_str();
    if value["type"].as_u64() == Some(CONTEXT_MENU_COMMAND)
        && interaction.command_type == Some(MESSAGE_COMMAND)
    {
        return value["message_reference"]["message_id"]
            .as_str()
            .or(interaction.target_message_id.as_deref())
            .map(str::to_owned);
    }
    interaction
        .interacted_message_id
        .clone()
        .filter(|interacted| Some(interacted.as_str()) != id)
}

/// Who ran the command an app's message answers, when the app answered
/// as installed on their account alone, as Discord's client lets them
/// delete it.
fn invoker(interaction: &Value) -> Option<String> {
    let owners = interaction["authorizing_integration_owners"].as_object()?;
    if owners.len() != 1 || !owners.contains_key(USER_INSTALL) {
        return None;
    }
    interaction["user"]["id"].as_str().map(str::to_owned)
}

/// The value of the field `name` in an embed whose fields are a list of
/// keys and values: AutoMod's or a poll's result.
fn embed_field<'a>(embed: &'a Value, name: &str) -> Option<&'a str> {
    embed["fields"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|field| field["name"] == name)
        .and_then(|field| field["value"].as_str())
}

/// How the poll went whose result `value` tells.
fn poll_closed(value: &Value) -> PollClosed {
    let field = |name: &str| {
        embed_field(&value["embeds"][0], name).filter(|value| !value.trim().is_empty())
    };
    let count = |name: &str| field(name).and_then(|votes| votes.parse::<u64>().ok());
    let votes = count("victor_answer_votes").unwrap_or_default();
    let emoji = match (
        field("victor_answer_emoji_id"),
        field("victor_answer_emoji_name"),
    ) {
        (Some(id), name) => Some((format!(":{}:", name.unwrap_or(id)), Some(id.to_owned()))),
        (None, Some(name)) => Some((name.to_owned(), None)),
        (None, None) => None,
    };
    // An answer may be an emoji alone.
    let text = field("victor_answer_text").unwrap_or_default().to_owned();
    let winner = (votes > 0 && (!text.is_empty() || emoji.is_some())).then(|| PollWinner {
        text,
        emoji,
        animated: field("victor_answer_emoji_animated")
            .is_some_and(|animated| animated.eq_ignore_ascii_case("true")),
        votes,
    });
    let total = count("total_votes").unwrap_or(votes);
    PollClosed {
        poll: value["message_reference"]["message_id"]
            .as_str()
            .map(str::to_owned),
        question: field("poll_question_text").unwrap_or_default().to_owned(),
        total,
        tied: winner.is_none() && total > 0,
        winner,
    }
}

impl PollClosed {
    /// The winner's share of the votes, in hundredths.
    pub fn percent(&self) -> Option<u64> {
        let votes = self.winner.as_ref()?.votes;
        (self.total > 0).then(|| (votes * 100 + self.total / 2) / self.total)
    }
}

/// The notice of a closed poll in one line, said after its author's name as
/// Discord's client says it: "'s poll … has closed."
fn poll_result(closed: &PollClosed) -> String {
    let question = &closed.question;
    let winner = match &closed.winner {
        Some(winner) => {
            // A custom emoji is a picture, which a line of words leaves out.
            let emoji = match &winner.emoji {
                Some((emoji, None)) if winner.text.is_empty() => emoji.clone(),
                Some((emoji, None)) => format!("{emoji} "),
                Some((name, Some(_))) if winner.text.is_empty() => name.clone(),
                _ => String::new(),
            };
            let share = closed
                .percent()
                .map(|percent| format!(" ({percent}%)"))
                .unwrap_or_default();
            format!(
                "Winning answer: {emoji}{}, {}{share}.",
                winner.text,
                votes_text(winner.votes)
            )
        }
        None if closed.tied => "The results were tied.".to_owned(),
        None => "There was no winner.".to_owned(),
    };
    format!("'s poll \u{201c}{question}\u{201d} has closed. {winner}")
}

/// "1 vote", "3 votes".
pub fn votes_text(votes: u64) -> String {
    if votes == 1 {
        "1 vote".to_owned()
    } else {
        format!("{votes} votes")
    }
}

/// The ids `id` finds in a list.
fn ids<'a>(list: &'a Value, id: impl Fn(&'a Value) -> Option<&'a str>) -> Vec<String> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(id)
        .map(str::to_owned)
        .collect()
}

/// The user flag of an app Discord verified.
const VERIFIED_BOT: u64 = 1 << 16;

/// Whether a spoiler in `content` holds a link.
fn spoils_links(content: &str) -> bool {
    let parts: Vec<&str> = content.split("||").collect();
    let pairs = parts.len().saturating_sub(1) / 2;
    parts
        .iter()
        .skip(1)
        .step_by(2)
        .take(pairs)
        .any(|inside| inside.contains("http"))
}

/// The size BACKCORD shows image previews at, at most: Discord's own cap for
/// an attached picture, scaled by its aspect ratio.
pub const PREVIEW_WIDTH: u64 = 550;
pub const PREVIEW_HEIGHT: u64 = 400;

/// The image viewer's largest size.
pub const VIEW_WIDTH: u64 = 1920;
pub const VIEW_HEIGHT: u64 = 1200;

/// How many of the display's pixels a preview has for each it shows at, in
/// quarters: see [`set_picture_scale`].
static PICTURE_SCALE: AtomicU32 = AtomicU32::new(4);

/// Has the previews of messages read from now on asked for at `scale` times
/// the size they show at, the display's scale and the zoom, as Discord's
/// client asks. Rounded up to a quarter, so few sizes of a picture are kept,
/// and at most 2, which bounds their memory.
pub fn set_picture_scale(scale: f32) {
    let quarters = (scale * 4.0).ceil().clamp(4.0, 8.0) as u32;
    PICTURE_SCALE.store(quarters, Relaxed);
}

/// The scale previews are asked for at.
pub fn picture_scale() -> f64 {
    f64::from(PICTURE_SCALE.load(Relaxed)) / 4.0
}

/// The thumbhash Discord sent with a picture, in the one version there is.
pub(crate) fn placeholder(media: &Value) -> Option<String> {
    media["placeholder"]
        .as_str()
        .filter(|hash| media["placeholder_version"] == 1 && hash.len() <= 64)
        .map(str::to_owned)
}

/// Alt text Discord gave a picture or file, when it has any.
pub(crate) fn alt_text(description: &Value) -> Option<String> {
    description
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// A picture's size fitted into `max_width` by `max_height`, never enlarged,
/// when Discord gave its size.
pub(crate) fn fitted(media: &Value, max_width: u64, max_height: u64) -> Option<(u32, u32)> {
    fit_in(
        (media["width"].as_u64()?, media["height"].as_u64()?),
        (max_width, max_height),
    )
}

/// `width` by `height` fitted into `max_width` by `max_height`, never
/// enlarged; none for a side of nothing.
fn fit_in((width, height): (u64, u64), (max_width, max_height): (u64, u64)) -> Option<(u32, u32)> {
    if width == 0 || height == 0 {
        return None;
    }
    let scale = f64::min(
        1.0,
        f64::min(
            max_width as f64 / width as f64,
            max_height as f64 / height as f64,
        ),
    );
    let side = |side: u64| ((side as f64 * scale).round() as u32).max(1);
    Some((side(width), side(height)))
}

/// The address of a picture's preview, which shows within `max_width` by
/// `max_height`: [`scaled_url`] at the display's pixels, a moving picture's
/// too. Only a few of its frames are held at once, so its pixels cost
/// little, and asked for smaller it would be stretched, and blur.
pub(crate) fn shown_url(
    media: &Value,
    max_width: u64,
    max_height: u64,
    moves: bool,
) -> Option<String> {
    let (width, height) = at_scale((max_width, max_height));
    scaled_url(media, width, height, moves)
}

/// The address the viewer shows a picture from, at most [`VIEW_WIDTH`] by
/// [`VIEW_HEIGHT`]: at the display's pixels for a still, as
/// [`shown_url`]'s, but a moving one at that size, as its whole file would
/// grow with it.
pub(crate) fn viewed_url(media: &Value, moves: bool) -> Option<String> {
    let gif = media["proxy_url"].as_str().is_some_and(|url| {
        let path = url.split('?').next().unwrap_or(url);
        path.to_ascii_lowercase().ends_with(".gif")
    });
    let (width, height) = if gif || animated(media) {
        (VIEW_WIDTH, VIEW_HEIGHT)
    } else {
        at_scale((VIEW_WIDTH, VIEW_HEIGHT))
    };
    scaled_url(media, width, height, moves)
}

/// A size at the display's pixels.
fn at_scale((width, height): (u64, u64)) -> (u64, u64) {
    let scale = picture_scale();
    let side = |side: u64| (side as f64 * scale) as u64;
    (side(width), side(height))
}

/// Asks Discord's media proxy for the image fitted into `max_width` by
/// `max_height` and never enlarged, as the official client does, so a phone
/// photo doesn't download in full. It comes as WebP, but a GIF stays a GIF,
/// so it moves. With `moves`, as Discord's client asks, an animated
/// picture, such as an AVIF, comes as an animated WebP rather than its first
/// frame; a video's poster asks without, for its first frame alone. A still
/// PNG comes without loss, as Discord's client asks, so a screenshot's text
/// and flat colours keep their edges.
pub(crate) fn scaled_url(
    attachment: &Value,
    max_width: u64,
    max_height: u64,
    moves: bool,
) -> Option<String> {
    let url = attachment["proxy_url"].as_str()?;
    let (width, height) = fitted(attachment, max_width, max_height)?;
    let separator = if url.contains('?') { '&' } else { '?' };
    let path = url.split('?').next().unwrap_or(url);
    let named = |ending: &str| {
        path.len()
            .checked_sub(ending.len())
            .and_then(|start| path.get(start..))
            .is_some_and(|end| end.eq_ignore_ascii_case(ending))
    };
    let format = if attachment["content_type"] == "image/gif" || named(".gif") {
        ""
    } else if named(".png") && !animated(attachment) {
        "format=webp&quality=lossless&"
    } else if moves {
        "animated=true&format=webp&"
    } else {
        "format=webp&"
    };
    // A GIF at its own size comes as its file is, as Discord's client asks:
    // the proxy would write its colours again.
    if format.is_empty() && attachment["width"] == width && attachment["height"] == height {
        return Some(url.to_owned());
    }
    Some(format!(
        "{url}{separator}{format}width={width}&height={height}"
    ))
}

/// A custom emoji a message shows: in its text as `<:name:id>`, or `<a:name:id>`
/// when animated, or as a reaction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomEmoji {
    pub name: String,
    pub id: String,
    pub animated: bool,
}

/// The custom emoji in a message's text, each once, in order. One in code
/// is text, as is one after a backslash.
pub fn custom_emoji(content: &str) -> Vec<CustomEmoji> {
    let mut found: Vec<CustomEmoji> = Vec::new();
    read_tags(content, |part| {
        if let Part::Tag(tag) = part
            && let Some((name, id, animated)) = emoji_tag(tag)
            && !found.iter().any(|known| known.id == id)
        {
            found.push(CustomEmoji {
                name: name.to_owned(),
                id: id.to_owned(),
                animated,
            });
        }
        false
    });
    found
}

/// The name and id of the custom emoji `tag` is, without its `<` and `>`,
/// and whether it moves.
fn emoji_tag(tag: &str) -> Option<(&str, &str, bool)> {
    let (emoji, animated) = match tag.strip_prefix("a:") {
        Some(emoji) => (emoji, true),
        None => (tag.strip_prefix(':')?, false),
    };
    let (name, id) = emoji.split_once(':')?;
    let word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    (!name.is_empty()
        && name.bytes().all(word)
        && !id.is_empty()
        && id.bytes().all(|byte| byte.is_ascii_digit()))
    .then_some((name, id, animated))
}

/// A stretch of a message's text, as [`read_tags`] tells it apart.
enum Part<'a> {
    Text(&'a str),
    /// Code with its backticks, whose tags are text.
    Code(&'a str),
    /// What's between a `<` and the next `>`, which may be a tag.
    Tag(&'a str),
}

/// Reads `content` through, in order: its text, its code, and each tag it
/// may have, which `read` says whether it took. One it didn't is text, as is
/// one after a backslash.
fn read_tags<'a>(content: &'a str, mut read: impl FnMut(Part<'a>) -> bool) {
    // Where the text not read yet starts.
    let mut from = 0;
    let mut at = 0;
    while let Some(found) = content[at..].find(['<', '`', '\\']) {
        at += found;
        let rest = &content[at..];
        match rest.as_bytes()[0] {
            b'\\' => {
                at += 1 + usize::from(rest[1..].starts_with(|c: char| c.is_ascii_punctuation()));
            }
            b'`' => {
                read(Part::Text(&content[from..at]));
                let end = at + code_length(rest);
                read(Part::Code(&content[at..end]));
                (from, at) = (end, end);
            }
            _ => {
                let Some(end) = rest.find('>') else {
                    at += 1;
                    continue;
                };
                read(Part::Text(&content[from..at]));
                if read(Part::Tag(&rest[1..end])) {
                    from = at + end + 1;
                    at = from;
                } else {
                    from = at;
                    at += 1;
                }
            }
        }
    }
    read(Part::Text(&content[from..]));
}

/// How long the code at the start of `text`, a backtick, is: a fenced block,
/// or inline code, which as many backticks close, or else the most there are
/// of fewer, as Discord's client reads it (the core's `blocks::past_code`,
/// which this crate can't use); its backticks when they open none.
fn code_length(text: &str) -> usize {
    let ticks = |text: &str| text.bytes().take_while(|&byte| byte == b'`').count();
    let run = ticks(text);
    if run >= 3 {
        let inner = text[3..].trim_start_matches('\n');
        let first = inner.chars().next().map_or(0, char::len_utf8);
        if let Some(close) = inner[first..].find("```") {
            return text.len() - inner.len() + first + close + 3;
        }
    }
    let (mut most, mut end) = (0, run);
    let mut from = run;
    while let Some(found) = text[from..].find('`') {
        let close = from + found;
        let length = ticks(&text[close..]);
        if length <= run && length > most {
            (most, end) = (length, close + length);
            if length == run {
                break;
            }
        }
        from = close + length;
    }
    end
}

/// Whether two emoji in the API's form are one: a custom one, `name:id`, by
/// its id, whatever its name is now.
pub fn same_emoji(one: &str, other: &str) -> bool {
    match (one.split_once(':'), other.split_once(':')) {
        (Some((_, one)), Some((_, other))) => one == other,
        (None, None) => one == other,
        _ => false,
    }
}

/// A reaction's emoji object as BACKCORD's key and the API's form.
pub fn emoji(emoji: &Value) -> Option<(String, String)> {
    let name = emoji["name"].as_str()?;
    Some(match emoji["id"].as_str() {
        Some(id) => (format!(":{name}:"), format!("{name}:{id}")),
        None => (name.to_owned(), name.to_owned()),
    })
}

/// A reaction's `burst_colors`: hex strings such as `#f0ca59`.
pub fn colors(colors: &Value) -> Vec<String> {
    colors
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|color| color.as_str().map(str::to_owned))
        .collect()
}

/// The name a message shows for its author: the server nickname it carries,
/// else the display name or username.
fn author_name(message: &Value) -> &str {
    ready::member_name(&message["member"], &message["author"]).unwrap_or("Discord user")
}

/// Whether a user object is one of Discord's own accounts: the `system` user,
/// or one with the SYSTEM public flag (1 << 12).
pub fn is_official(user: &Value) -> bool {
    user["system"].as_bool() == Some(true)
        || user["public_flags"]
            .as_u64()
            .is_some_and(|flags| flags & (1 << 12) != 0)
}

/// The server tag someone wears beside their name, as Discord's `primary_guild`
/// gives it: up to four characters from a server they chose to represent,
/// with that server's badge.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Tag {
    pub text: Arc<str>,
    /// The address of the picture of the server's tag badge, when it has one.
    pub badge: Option<Arc<str>>,
    /// The server it's from, by its id, which its card opens; none in a
    /// profile saved before BACKCORD kept it.
    #[serde(default)]
    pub guild: Option<NonZeroU64>,
}

impl Tag {
    /// A user object's `primary_guild`; none for a person who doesn't wear
    /// it, who turned it off, whose server has no tag, or who hasn't taken up
    /// their server's changed tag yet, for whom `identity_enabled` is null.
    pub fn parse(primary: &Value) -> Option<Self> {
        if primary["identity_enabled"].as_bool() != Some(true) {
            return None;
        }
        let guild = primary["identity_guild_id"].as_str()?;
        let guild_id = guild.parse::<NonZeroU64>().ok()?;
        let text = primary["tag"]
            .as_str()
            .map(str::trim)
            .filter(|t| !t.is_empty())?;
        Some(Self {
            text: text.into(),
            badge: primary["badge"]
                .as_str()
                .filter(|hash| !hash.is_empty())
                .map(|hash| ready::guild_tag_badge(guild, hash).into()),
            guild: Some(guild_id),
        })
    }
}

/// A person's tag as saved: their user id, its server's id, text and badge
/// address.
type SavedTag = (String, Option<String>, Arc<str>, Option<Arc<str>>);

/// [`Names`] as saved to disk, where maps keyed by server and user become
/// lists.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct SavedNames {
    users: Vec<(String, String)>,
    nicknames: Vec<(String, String, String)>,
    members: Vec<(String, String)>,
    avatars: Vec<(String, String)>,
    member_avatars: Vec<(String, String, String)>,
    roles: Vec<(String, String, Vec<String>)>,
    #[serde(default)]
    usernames: Vec<(String, String)>,
    #[serde(default)]
    bots: Vec<String>,
    /// Each person's tag, as saved before its server was kept: user id, text
    /// and badge address. Only read, for tags that show until their server
    /// comes with the next user objects.
    #[serde(default, skip_serializing)]
    tags: Vec<(String, Arc<str>, Option<Arc<str>>)>,
    /// Each person's tag.
    #[serde(default)]
    server_tags: Vec<SavedTag>,
    /// Avatar decorations' SKUs by user id.
    #[serde(default)]
    decorations: Vec<(String, String)>,
    /// Nameplates by user id: their SKU and palette.
    #[serde(default)]
    nameplates: Vec<(String, String, String)>,
    /// The same as members of a server, by server and user id.
    #[serde(default)]
    member_decorations: Vec<(String, String, String)>,
    #[serde(default)]
    member_nameplates: Vec<(String, String, String, String)>,
    /// Display name styles, by user id and by server and user id.
    #[serde(default)]
    styles: Vec<(String, Style)>,
    #[serde(default)]
    member_styles: Vec<(String, String, Style)>,
}

impl SavedNames {
    /// Puts what `latest` says of `people`, all that's known of them by
    /// then, in place of what's here of them.
    pub(crate) fn renew(&mut self, people: &[u64], latest: Self) {
        let people: HashSet<String> = people.iter().map(u64::to_string).collect();
        let stays = |user: &String| !people.contains(user);
        // Every field is named, so a new one has to be renewed too.
        let Self {
            users,
            nicknames,
            members,
            avatars,
            member_avatars,
            roles,
            usernames,
            bots,
            tags,
            server_tags,
            decorations,
            nameplates,
            member_decorations,
            member_nameplates,
            styles,
            member_styles,
        } = self;
        users.retain(|(user, _)| stays(user));
        users.extend(latest.users);
        nicknames.retain(|(_, user, _)| stays(user));
        nicknames.extend(latest.nicknames);
        members.retain(|(_, user)| stays(user));
        members.extend(latest.members);
        avatars.retain(|(user, _)| stays(user));
        avatars.extend(latest.avatars);
        member_avatars.retain(|(_, user, _)| stays(user));
        member_avatars.extend(latest.member_avatars);
        roles.retain(|(_, user, _)| stays(user));
        roles.extend(latest.roles);
        usernames.retain(|(user, _)| stays(user));
        usernames.extend(latest.usernames);
        bots.retain(stays);
        bots.extend(latest.bots);
        tags.retain(|(user, ..)| stays(user));
        tags.extend(latest.tags);
        server_tags.retain(|(user, ..)| stays(user));
        server_tags.extend(latest.server_tags);
        decorations.retain(|(user, _)| stays(user));
        decorations.extend(latest.decorations);
        nameplates.retain(|(user, ..)| stays(user));
        nameplates.extend(latest.nameplates);
        member_decorations.retain(|(_, user, _)| stays(user));
        member_decorations.extend(latest.member_decorations);
        member_nameplates.retain(|(_, user, ..)| stays(user));
        member_nameplates.extend(latest.member_nameplates);
        styles.retain(|(user, _)| stays(user));
        styles.extend(latest.styles);
        member_styles.retain(|(_, user, _)| stays(user));
        member_styles.extend(latest.member_styles);
    }
}

/// [`Names`] serialized as [`SavedNames`], read with `R` for each of its
/// lists; see [`Names::saving`].
struct SavingNames<R> {
    names: R,
    /// Those of these people alone; everyone's for none.
    only: Option<HashSet<Id>>,
}

impl<G: std::ops::Deref<Target = Names>, R: Fn() -> G> serde::Serialize for SavingNames<R> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        const LISTS: [&str; 15] = [
            "users",
            "nicknames",
            "members",
            "avatars",
            "member_avatars",
            "roles",
            "usernames",
            "bots",
            "server_tags",
            "decorations",
            "nameplates",
            "member_decorations",
            "member_nameplates",
            "styles",
            "member_styles",
        ];
        let mut saved = serializer.serialize_struct("SavedNames", LISTS.len())?;
        for list in LISTS {
            saved.serialize_field(
                list,
                &SavingList {
                    names: &self.names,
                    only: self.only.as_ref(),
                    list,
                },
            )?;
        }
        saved.end()
    }
}

/// One of [`SavedNames`]' lists, by its field's name.
struct SavingList<'a, R> {
    names: &'a R,
    only: Option<&'a HashSet<Id>>,
    list: &'static str,
}

impl<G: std::ops::Deref<Target = Names>, R: Fn() -> G> serde::Serialize for SavingList<'_, R> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let names = (self.names)();
        let names: &Names = &names;
        let one = |user: &Id| self.only.is_none_or(|only| only.contains(user));
        let member = |key: &(Id, Id)| one(&key.1);
        match self.list {
            "users" => {
                let users = names.users.iter().filter(|(user, _)| one(user));
                serializer.collect_seq(users.map(|(user, name)| (Text(*user), name)))
            }
            "nicknames" => serializer.collect_seq(
                names
                    .nicknames
                    .iter()
                    .filter(|(key, _)| member(key))
                    .map(|((guild, user), nick)| (Text(*guild), Text(*user), nick)),
            ),
            "members" => serializer.collect_seq(
                names
                    .members
                    .iter()
                    .filter(|key| member(key))
                    .map(|(guild, user)| (Text(*guild), Text(*user))),
            ),
            "avatars" => {
                let avatars = names.avatars.iter().filter(|(user, _)| one(user));
                serializer.collect_seq(avatars.map(|(user, hash)| (Text(*user), hash)))
            }
            "member_avatars" => serializer.collect_seq(
                names
                    .member_avatars
                    .iter()
                    .filter(|(key, _)| member(key))
                    .map(|((guild, user), avatar)| (Text(*guild), Text(*user), avatar)),
            ),
            "roles" => serializer.collect_seq(
                names
                    .roles
                    .iter()
                    .filter(|(key, _)| member(key))
                    .map(|((guild, user), roles)| (Text(*guild), Text(*user), roles)),
            ),
            "usernames" => serializer.collect_seq(
                names
                    .usernames
                    .iter()
                    .filter(|(user, _)| one(user))
                    .map(|(user, name)| (Text(*user), name)),
            ),
            "bots" => serializer.collect_seq(
                names
                    .bots
                    .iter()
                    .filter(|user| one(user))
                    .copied()
                    .map(Text),
            ),
            "server_tags" => {
                let tags = names.tags.iter().filter(|(user, _)| one(user));
                serializer.collect_seq(tags.map(|(user, tag)| {
                    let guild = tag.guild.map(|guild| Text(guild.get()));
                    (Text(*user), guild, &tag.text, &tag.badge)
                }))
            }
            "decorations" => serializer.collect_seq(
                names
                    .decorations
                    .iter()
                    .filter(|(user, _)| one(user))
                    .map(|(user, sku)| (Text(*user), Text(*sku))),
            ),
            "nameplates" => serializer.collect_seq(
                names
                    .nameplates
                    .iter()
                    .filter(|(user, _)| one(user))
                    .map(|(user, plate)| (Text(*user), Text(plate.sku), plate.palette_name())),
            ),
            "member_decorations" => serializer.collect_seq(
                names
                    .member_decorations
                    .iter()
                    .filter(|(key, _)| member(key))
                    .map(|((guild, user), sku)| (Text(*guild), Text(*user), Text(*sku))),
            ),
            "member_nameplates" => {
                let plates = names.member_nameplates.iter();
                let plates = plates.filter(|(key, _)| member(key));
                serializer.collect_seq(plates.map(|((guild, user), plate)| {
                    (
                        Text(*guild),
                        Text(*user),
                        Text(plate.sku),
                        plate.palette_name(),
                    )
                }))
            }
            "styles" => serializer.collect_seq(
                names
                    .styles
                    .iter()
                    .filter(|(user, _)| one(user))
                    .map(|(user, style)| (Text(*user), style)),
            ),
            "member_styles" => serializer.collect_seq(
                names
                    .member_styles
                    .iter()
                    .filter(|(key, _)| member(key))
                    .map(|((guild, user), style)| (Text(*guild), Text(*user), style)),
            ),
            list => Err(serde::ser::Error::custom(format!("no list {list}"))),
        }
    }
}

/// A Discord id, a snowflake, as [`Names`] keeps people and servers by:
/// eight bytes, where its text takes 24 and an allocation of its own.
type Id = u64;

/// Every bot or app learned in this run, by id, never forgotten: for calls'
/// audio, which looks each voice up as it mixes, away from the names.
static KNOWN_BOTS: LazyLock<RwLock<HashSet<Id>>> = LazyLock::new(RwLock::default);

/// Whether a Discord user is a bot or an app, as far as this run learned.
pub fn known_bot(user: u64) -> bool {
    KNOWN_BOTS.read().unwrap().contains(&user)
}

fn id(text: &str) -> Option<Id> {
    text.parse().ok()
}

/// A server's and a member's ids.
fn member_key(guild: &str, user: &str) -> Option<(Id, Id)> {
    Some((id(guild)?, id(user)?))
}

/// An id saved as the text Discord sends it as, as the file always had it.
struct Text(Id);

impl serde::Serialize for Text {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&self.0)
    }
}

/// How many lists of roles nobody has may stay in [`Names::role_lists`].
const SPARE_ROLE_LISTS: usize = 1_000;

/// `roles`, or the same list in `lists` when it's there already.
fn share_roles(lists: &mut HashSet<Arc<[String]>>, roles: Arc<[String]>) -> Arc<[String]> {
    if let Some(held) = lists.get(&roles) {
        return held.clone();
    }
    lists.insert(roles.clone());
    roles
}

/// Who is who, learned from the gateway and from messages.
#[derive(Default)]
pub struct Names {
    /// Display names by user id.
    users: HashMap<Id, String>,
    /// Usernames by user id, such as `ann` for Ann.
    usernames: HashMap<Id, String>,
    /// The bots and apps among them, which nobody invites to a server.
    bots: HashSet<Id>,
    /// Server nicknames by server and user id.
    nicknames: HashMap<(Id, Id), String>,
    /// Members whose server profile is known, with or without a nickname.
    members: HashSet<(Id, Id)>,
    /// Avatar hashes by user id, of those who set one.
    avatars: HashMap<Id, String>,
    /// The server tags of those who wear one, by user id.
    tags: HashMap<Id, Tag>,
    /// Discord's own accounts, such as the one that sends its official
    /// messages, which a DM list marks.
    officials: HashSet<Id>,
    /// Server avatar hashes by server and user id.
    member_avatars: HashMap<(Id, Id), String>,
    /// The SKUs of the avatar decorations people equip, by user id.
    decorations: HashMap<Id, Id>,
    /// The nameplates people equip, by user id.
    nameplates: HashMap<Id, Plate>,
    /// What a member equips for one server alone, which shows there in place
    /// of what they equip everywhere, by server and user id.
    member_decorations: HashMap<(Id, Id), Id>,
    member_nameplates: HashMap<(Id, Id), Plate>,
    /// Display name styles, of those who have one, everywhere and per server.
    styles: HashMap<Id, Style>,
    member_styles: HashMap<(Id, Id), Style>,
    /// The addresses of collectibles' pictures by SKU, one for all who wear
    /// it and every message and row that shows them. The shop's size bounds it.
    collectible_pictures: Mutex<HashMap<Id, Arc<str>>>,
    /// Members' roles by server and user id, for the colour of their name.
    /// Member lists and the core share each, rather than copying it.
    roles: HashMap<(Id, Id), Arc<[String]>>,
    /// Each list of roles in `roles`, held once for all who have the same:
    /// most members of a server share a few.
    role_lists: HashSet<Arc<[String]>>,
    /// When members' timeouts end, in Unix milliseconds, by server and user
    /// id: only those timed out, while BACKCORD runs.
    timeouts: HashMap<(Id, Id), u64>,
    /// Since when members have boosted their server, in Unix milliseconds,
    /// by server and user id: only those boosting it, while BACKCORD runs.
    boosts: HashMap<(Id, Id), u64>,
    /// When members joined their server, in Unix milliseconds, by server and
    /// user id, where Discord's member objects say; none for one who left
    /// and rejoined.
    joins: HashMap<(Id, Id), u64>,
    /// Guests, by server and user id: members a guest invite let into one
    /// voice channel, until they leave it (flag `IS_GUEST`).
    guests: HashSet<(Id, Id)>,
    /// Changes whenever a name, avatar or role of someone known changes, so
    /// what was shown with them can tell it's out of date. Someone new
    /// changes nothing shown, which was rendered after learning them.
    version: u64,
    /// The part of [`Self::version`] that changes for every server: users'
    /// own names, avatars and looks.
    user_version: u64,
    /// The part that changes with one server's members, by server id, so
    /// what one server shows isn't redone for another's nickname or roles.
    guild_versions: HashMap<Id, u64>,
    /// How often Discord said this account changed, by USER_UPDATE or a
    /// GUILD_MEMBER_UPDATE of its own: its banner, bio and theme among what
    /// may have, which nothing here holds.
    own_changes: u64,
    /// When each person was last learned or looked up, by user id, counted
    /// in `ticks`; those not seen for longest go first once there are too
    /// many. Looking up only reads, so these count atomically.
    seen: HashMap<Id, AtomicU64>,
    ticks: AtomicU64,
}

/// People whose names are kept, at most. BACKCORD shows the authors of the
/// channels it keeps, 41 of up to 200 messages each, and 40 member lists of
/// 100 rows; every message Discord sends from any server teaches it one
/// more. One person in one server, with two roles, takes about 260 bytes.
const KEPT_PEOPLE: usize = 20_000;

/// A guild member's flag `IS_GUEST`: a guest invite's member.
const GUEST: u64 = 1 << 4;

/// Sets `key` to `value`, or removes it for none; whether that changed it.
fn changed<K: std::hash::Hash + Eq, V: PartialEq>(
    map: &mut HashMap<K, V>,
    key: K,
    value: Option<V>,
) -> bool {
    match value {
        Some(value) if map.get(&key) == Some(&value) => false,
        Some(value) => {
            map.insert(key, value);
            true
        }
        None => map.remove(&key).is_some(),
    }
}

impl Names {
    /// About what they take in memory, and how many people have a name here.
    pub fn held(&self) -> (u64, usize) {
        use crate::held::{table, text};
        /// A map of texts: its entries, and the texts.
        fn texts<K>(map: &HashMap<K, String>) -> u64 {
            table::<(K, String)>(map.capacity())
                + map.values().map(|words| text(words)).sum::<u64>()
        }
        /// A map of what's all in its entries, or shared.
        fn plain<K, V>(map: &HashMap<K, V>) -> u64 {
            table::<(K, V)>(map.capacity())
        }
        let lists: u64 = self
            .role_lists
            .iter()
            .map(|roles| {
                let ids: u64 = roles.iter().map(|role| text(role)).sum();
                (roles.len() * size_of::<String>()) as u64 + ids
            })
            .sum();
        let bytes = texts(&self.users)
            + texts(&self.usernames)
            + texts(&self.nicknames)
            + texts(&self.avatars)
            + texts(&self.member_avatars)
            + plain(&self.tags)
            + plain(&self.decorations)
            + plain(&self.nameplates)
            + plain(&self.member_decorations)
            + plain(&self.member_nameplates)
            + plain(&self.styles)
            + plain(&self.member_styles)
            + plain(&self.roles)
            + plain(&self.timeouts)
            + plain(&self.boosts)
            + plain(&self.joins)
            + plain(&self.seen)
            + table::<Id>(self.bots.capacity())
            + table::<Id>(self.officials.capacity())
            + table::<(Id, Id)>(self.members.capacity())
            + table::<(Id, Id)>(self.guests.capacity())
            + table::<Arc<[String]>>(self.role_lists.capacity())
            + lists;
        (bytes, self.users.len())
    }

    /// These names as [`SavedNames`], serialized straight from the maps
    /// rather than from a copy of them: 20,000 people take 17 MiB.
    pub fn saving(&self) -> impl serde::Serialize {
        SavingNames {
            names: move || self,
            only: None,
        }
    }

    /// [`Self::saving`] of names others use meanwhile: they're held for one
    /// list at a time, not until all are written.
    pub fn saving_shared(names: &RwLock<Self>) -> impl serde::Serialize {
        Self::saving_people(names, None)
    }

    /// [`Self::saving_shared`] of what's known of `only` these people.
    pub(crate) fn saving_people(
        names: &RwLock<Self>,
        only: Option<HashSet<u64>>,
    ) -> impl serde::Serialize {
        SavingNames {
            names: move || {
                names
                    .read()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
            },
            only,
        }
    }

    /// Where learning and looking people up is by now, for
    /// [`Self::seen_since`].
    pub(crate) fn ticks(&self) -> u64 {
        self.ticks.load(Relaxed)
    }

    /// Those learned, changed or looked up since [`Self::ticks`] was
    /// `ticks`: what's known of the others is as it was.
    pub(crate) fn seen_since(&self, ticks: u64) -> HashSet<u64> {
        self.seen
            .iter()
            .filter(|(_, at)| at.load(Relaxed) > ticks)
            .map(|(user, _)| *user)
            .collect()
    }

    pub fn restore(saved: SavedNames) -> Self {
        let keyed = |list: Vec<(String, String, String)>| {
            list.into_iter()
                .filter_map(|(guild, user, value)| Some((member_key(&guild, &user)?, value)))
                .collect()
        };
        let by_user = |list: Vec<(String, String)>| {
            list.into_iter()
                .filter_map(|(user, value)| Some((id(&user)?, value)))
                .collect()
        };
        let mut role_lists = HashSet::new();
        let mut names = Self {
            users: by_user(saved.users),
            nicknames: keyed(saved.nicknames),
            members: saved
                .members
                .iter()
                .filter_map(|(guild, user)| member_key(guild, user))
                .collect(),
            avatars: by_user(saved.avatars),
            member_avatars: keyed(saved.member_avatars),
            roles: saved
                .roles
                .into_iter()
                .filter_map(|(guild, user, roles)| {
                    let key = member_key(&guild, &user)?;
                    Some((key, share_roles(&mut role_lists, roles.into())))
                })
                .collect(),
            role_lists,
            usernames: by_user(saved.usernames),
            bots: {
                let bots: HashSet<Id> = saved.bots.iter().filter_map(|user| id(user)).collect();
                KNOWN_BOTS.write().unwrap().extend(bots.iter().copied());
                bots
            },
            tags: saved
                .tags
                .into_iter()
                .map(|(user, text, badge)| (user, None, text, badge))
                .chain(saved.server_tags)
                .filter_map(|(user, guild, text, badge)| {
                    let guild = guild.and_then(|guild| guild.parse().ok());
                    Some((id(&user)?, Tag { text, badge, guild }))
                })
                .collect(),
            decorations: saved
                .decorations
                .iter()
                .filter_map(|(user, sku)| Some((id(user)?, id(sku)?)))
                .collect(),
            nameplates: saved
                .nameplates
                .iter()
                .filter_map(|(user, sku, palette)| {
                    Some((id(user)?, Plate::restore(id(sku)?, palette)))
                })
                .collect(),
            member_decorations: saved
                .member_decorations
                .iter()
                .filter_map(|(guild, user, sku)| Some((member_key(guild, user)?, id(sku)?)))
                .collect(),
            member_nameplates: saved
                .member_nameplates
                .iter()
                .filter_map(|(guild, user, sku, palette)| {
                    Some((member_key(guild, user)?, Plate::restore(id(sku)?, palette)))
                })
                .collect(),
            styles: saved
                .styles
                .into_iter()
                .filter_map(|(user, style)| Some((id(&user)?, style)))
                .collect(),
            member_styles: saved
                .member_styles
                .into_iter()
                .filter_map(|(guild, user, style)| Some((member_key(&guild, &user)?, style)))
                .collect(),
            ..Self::default()
        };
        // Those kept from before go before anyone learned since.
        let people: HashSet<Id> = names
            .users
            .keys()
            .chain(names.avatars.keys())
            .chain(names.usernames.keys())
            .chain(names.members.iter().map(|(_, user)| user))
            .copied()
            .collect();
        names.seen = people
            .into_iter()
            .zip(1..)
            .map(|(user, at)| (user, AtomicU64::new(at)))
            .collect();
        names.ticks = AtomicU64::new(names.seen.len() as u64);
        if names.seen.len() > KEPT_PEOPLE {
            names.forget();
        }
        names
    }

    /// Notes that `user` was looked up just now; whether they were known.
    fn touch(&self, user: Id) -> bool {
        let Some(at) = self.seen.get(&user) else {
            return false;
        };
        at.store(self.ticks.fetch_add(1, Relaxed) + 1, Relaxed);
        true
    }

    /// Notes that `user` was learned just now, and forgets the quarter of
    /// people not seen for longest once there are too many; whether they
    /// were known before.
    fn saw(&mut self, user: Id) -> bool {
        if self.touch(user) {
            return true;
        }
        let now = self.ticks.fetch_add(1, Relaxed) + 1;
        self.seen.insert(user, AtomicU64::new(now));
        if self.seen.len() > KEPT_PEOPLE {
            self.forget();
        }
        false
    }

    /// Forgets the quarter of people not seen for longest. What was shown
    /// with them stays as it was, so the version stays.
    fn forget(&mut self) {
        let mut times: Vec<u64> = self.seen.values().map(|at| at.load(Relaxed)).collect();
        let quarter = times.len() / 4;
        let (_, &mut until, _) = times.select_nth_unstable(quarter);
        self.seen.retain(|_, at| *at.get_mut() > until);
        let seen = &self.seen;
        self.users.retain(|user, _| seen.contains_key(user));
        self.usernames.retain(|user, _| seen.contains_key(user));
        self.bots.retain(|user| seen.contains_key(user));
        self.officials.retain(|user| seen.contains_key(user));
        self.avatars.retain(|user, _| seen.contains_key(user));
        self.tags.retain(|user, _| seen.contains_key(user));
        self.decorations.retain(|user, _| seen.contains_key(user));
        self.nameplates.retain(|user, _| seen.contains_key(user));
        self.styles.retain(|user, _| seen.contains_key(user));
        self.member_decorations
            .retain(|(_, user), _| seen.contains_key(user));
        self.member_nameplates
            .retain(|(_, user), _| seen.contains_key(user));
        self.member_styles
            .retain(|(_, user), _| seen.contains_key(user));
        self.nicknames
            .retain(|(_, user), _| seen.contains_key(user));
        self.members.retain(|(_, user)| seen.contains_key(user));
        self.member_avatars
            .retain(|(_, user), _| seen.contains_key(user));
        self.roles.retain(|(_, user), _| seen.contains_key(user));
        self.role_lists.retain(|list| Arc::strong_count(list) > 1);
        self.timeouts.retain(|(_, user), _| seen.contains_key(user));
        self.boosts.retain(|(_, user), _| seen.contains_key(user));
        self.joins.retain(|(_, user), _| seen.contains_key(user));
        self.guests.retain(|(_, user)| seen.contains_key(user));
    }

    /// Changes whenever what [`Names::name`], [`Names::avatar`],
    /// [`Names::roles`] or [`Names::render`] give may have.
    pub fn version(&self) -> u64 {
        // What the people plug-ins show changes it too.
        self.version
            .wrapping_add(crate::people_plus::generation())
            .wrapping_add(crate::larp::generation())
            .wrapping_add(crate::local_names::generation())
    }

    /// [`Self::version`] and how many people are known: someone new changes
    /// no version, but may show by name where they showed without.
    pub(crate) fn state(&self) -> (u64, usize) {
        (self.version(), self.seen.len())
    }

    /// As [`Self::version`], for what one server shows (or a DM, for no
    /// server): its members' changes and users' own, not other servers'.
    pub fn version_in(&self, guild: &str) -> u64 {
        let members = id(guild)
            .and_then(|guild| self.guild_versions.get(&guild))
            .copied()
            .unwrap_or(0);
        self.user_version
            .wrapping_add(members)
            .wrapping_add(crate::people_plus::generation())
            .wrapping_add(crate::larp::generation())
            .wrapping_add(crate::local_names::generation())
    }

    /// As [`Self::version`], for what the servers people in `members`
    /// belong to show, each counted once per (server, user) given: users'
    /// own changes, and those servers' members', not others'.
    pub fn version_over<'a>(&self, members: impl Iterator<Item = &'a str>) -> u64 {
        members
            .filter_map(|guild| self.guild_versions.get(&id(guild)?))
            .fold(self.version_in(""), |version, members| {
                version.wrapping_add(*members)
            })
    }

    /// A change of a known member of `guild`: the whole version and that
    /// server's.
    fn member_changed(&mut self, guild: Id) {
        self.version += 1;
        *self.guild_versions.entry(guild).or_default() += 1;
    }

    /// Discord said this account changed, here or in another client.
    pub(crate) fn own_changed(&mut self) {
        self.own_changes += 1;
        self.version += 1;
    }

    /// How often this account changed; see [`Self::own_changed`].
    pub(crate) fn own_changes(&self) -> u64 {
        self.own_changes
    }

    pub fn learn_user(&mut self, user: &Value) {
        let Some(id) = user["id"].as_str().and_then(id) else {
            return;
        };
        let known = self.saw(id);
        let mut learned = false;
        if let Some(name) = ready::display_name(user) {
            learned |= changed(&mut self.users, id, Some(name.to_owned()));
        }
        if let Some(username) = user["username"].as_str() {
            self.usernames.insert(id, username.to_owned());
        }
        crate::chat_marks::saw_user(user);
        crate::name_history::saw(id, ready::display_name(user), user["username"].as_str());
        // Partial user objects leave both out.
        if user.get("system").is_some() || user.get("public_flags").is_some() {
            if is_official(user) {
                self.officials.insert(id);
            } else {
                self.officials.remove(&id);
            }
        }
        // Partial user objects leave it out.
        match user["bot"].as_bool() {
            Some(true) => {
                self.bots.insert(id);
                KNOWN_BOTS.write().unwrap().insert(id);
            }
            Some(false) => {
                self.bots.remove(&id);
                KNOWN_BOTS.write().unwrap().remove(&id);
            }
            None => {}
        }
        // Partial user objects leave the avatar out; null removes it.
        match user.get("avatar") {
            Some(Value::String(hash)) => {
                learned |= changed(&mut self.avatars, id, Some(hash.clone()));
            }
            Some(Value::Null) => learned |= changed(&mut self.avatars, id, None),
            _ => {}
        }
        // Partial user objects leave the tag out; null takes it away, and
        // so does turning it off.
        match user.get("primary_guild") {
            Some(primary @ Value::Object(_)) => {
                learned |= changed(&mut self.tags, id, Tag::parse(primary));
            }
            Some(Value::Null) => learned |= changed(&mut self.tags, id, None),
            _ => {}
        }
        // Partial user objects leave both out; null, or nothing equipped,
        // removes them.
        if let Some(data) = user.get("avatar_decoration_data") {
            learned |= changed(
                &mut self.decorations,
                id,
                collectibles::decoration_sku(data),
            );
        }
        if let Some(equipped) = user.get("collectibles") {
            let plate = Plate::parse(&equipped["nameplate"]);
            learned |= changed(&mut self.nameplates, id, plate);
        }
        if let Some(style) = user.get("display_name_styles") {
            learned |= changed(&mut self.styles, id, Style::parse(style));
        }
        let bump = u64::from(known && learned);
        self.version += bump;
        self.user_version += bump;
    }

    /// Learns a member object; its user id is in `user` or `user_id`.
    pub fn learn_member(&mut self, guild: &str, member: &Value) {
        self.learn_member_as(guild, member, &member["user"]);
    }

    /// Learns a member object as [`Self::learn_member`] does, with `user`
    /// in place of its own: a message's member object comes beside its
    /// author, and needs no copy put together.
    fn learn_member_as(&mut self, guild: &str, member: &Value, user_object: &Value) {
        let user = member["user_id"]
            .as_str()
            .or_else(|| user_object["id"].as_str())
            .and_then(id);
        let known = user.is_some_and(|user| self.seen.contains_key(&user));
        self.learn_user(user_object);
        if let Some(user) = member["user_id"]
            .as_str()
            .or_else(|| user_object["id"].as_str())
        {
            crate::chat_marks::saw_member(guild, user);
        }
        let (Some(user), Some(guild)) = (user, id(guild)) else {
            return;
        };
        self.saw(user);
        let key = (guild, user);
        // What's known already is compared as it came, so a member object
        // that changes nothing (most of a member list's) makes no copies.
        let nick = member["nick"].as_str();
        let mut learned = self.nicknames.get(&key).map(String::as_str) != nick
            && changed(&mut self.nicknames, key, nick.map(str::to_owned));
        let avatar = member["avatar"].as_str();
        learned |= self.member_avatars.get(&key).map(String::as_str) != avatar
            && changed(&mut self.member_avatars, key, avatar.map(str::to_owned));
        // Some member objects leave the roles out.
        if let Some(roles) = member["roles"].as_array() {
            let same = self.roles.get(&key).is_some_and(|known| {
                known.len() == roles.len()
                    && known
                        .iter()
                        .zip(roles)
                        .all(|(known, role)| role.as_str() == Some(known.as_str()))
            });
            if !same {
                let roles: Arc<[String]> = roles
                    .iter()
                    .filter_map(|role| role.as_str().map(str::to_owned))
                    .collect();
                // Lists nobody has any more go once there are many.
                if self.role_lists.len() > self.roles.len() + SPARE_ROLE_LISTS {
                    self.role_lists.retain(|list| Arc::strong_count(list) > 1);
                }
                let roles = share_roles(&mut self.role_lists, roles);
                learned |= changed(&mut self.roles, key, Some(roles));
            }
        }
        // What they equip for this server alone, which is there when they do
        // and null when they don't; a member object that leaves them out says
        // nothing.
        if let Some(data) = member.get("avatar_decoration_data") {
            learned |= changed(
                &mut self.member_decorations,
                key,
                collectibles::decoration_sku(data),
            );
        }
        if let Some(equipped) = member.get("collectibles") {
            let plate = Plate::parse(&equipped["nameplate"]);
            learned |= changed(&mut self.member_nameplates, key, plate);
        }
        if let Some(style) = member.get("display_name_styles") {
            learned |= changed(&mut self.member_styles, key, Style::parse(style));
        }
        // Present when known, null when they aren't timed out; a time past
        // is a timeout that ended.
        if let Some(until) = member.get("communication_disabled_until") {
            let until = until.as_str().and_then(iso_ms);
            changed(&mut self.timeouts, key, until);
        }
        // Present when known, null when they don't boost it.
        if let Some(since) = member.get("premium_since") {
            let since = since.as_str().and_then(iso_ms);
            changed(&mut self.boosts, key, since);
        }
        // One who left and came back (flag DID_REJOIN) isn't new, as
        // Discord's client marks them.
        if let Some(joined) = member.get("joined_at") {
            let rejoined = member["flags"].as_u64().is_some_and(|flags| flags & 1 != 0);
            let joined = joined.as_str().and_then(iso_ms).filter(|_| !rejoined);
            changed(&mut self.joins, key, joined);
        }
        // A guest (flag IS_GUEST, 1 << 4), as Discord's client marks them.
        if let Some(flags) = member["flags"].as_u64() {
            if flags & GUEST != 0 {
                self.guests.insert(key);
            } else {
                self.guests.remove(&key);
            }
        }
        self.members.insert(key);
        if known && learned {
            self.member_changed(key.0);
        }
    }

    /// Forgets what's known of someone as a member of a server they left,
    /// were kicked from or banned from.
    pub fn forget_member(&mut self, guild: &str, user: &str) {
        let Some(key) = member_key(guild, user) else {
            return;
        };
        self.touch(key.1);
        let learned = self.nicknames.remove(&key).is_some()
            | self.member_avatars.remove(&key).is_some()
            | self.roles.remove(&key).is_some()
            | self.member_decorations.remove(&key).is_some()
            | self.member_nameplates.remove(&key).is_some()
            | self.member_styles.remove(&key).is_some();
        self.timeouts.remove(&key);
        self.boosts.remove(&key);
        self.joins.remove(&key);
        self.guests.remove(&key);
        self.members.remove(&key);
        if learned {
            self.member_changed(key.0);
        }
    }

    /// When a member's timeout ends, in Unix milliseconds, if they're timed
    /// out as far as BACKCORD knows; it may have ended already.
    pub fn timed_out_until(&self, guild: &str, user: &str) -> Option<u64> {
        self.timeouts.get(&member_key(guild, user)?).copied()
    }

    /// Since when a member has boosted their server, in Unix milliseconds,
    /// if they do as far as BACKCORD knows.
    pub fn boosting_since(&self, guild: &str, user: &str) -> Option<u64> {
        self.boosts.get(&member_key(guild, user)?).copied()
    }

    /// Boost Counts: the members known to boost `guild`, by user id, with
    /// since when, in Unix milliseconds.
    pub fn boosters(&self, guild: &str) -> Vec<(String, u64)> {
        let Some(guild) = id(guild) else {
            return Vec::new();
        };
        self.boosts
            .iter()
            .filter(|((server, _), _)| *server == guild)
            .map(|((_, user), since)| (user.to_string(), *since))
            .collect()
    }

    /// Mutual Server Members: the members of `guild` BACKCORD knows of, by
    /// user id.
    pub fn known_members(&self, guild: &str) -> Vec<String> {
        let Some(guild) = id(guild) else {
            return Vec::new();
        };
        self.members
            .iter()
            .filter(|(server, _)| *server == guild)
            .map(|(_, user)| user.to_string())
            .collect()
    }

    /// Mutual Scanner: the servers each of `users` is known to be a member
    /// of, by user id and then server id, in one pass over the members
    /// known; one known nowhere isn't there.
    pub fn servers_of(&self, users: &[String]) -> HashMap<String, Vec<String>> {
        let wanted: HashSet<Id> = users.iter().filter_map(|user| id(user)).collect();
        let mut servers: HashMap<String, Vec<String>> = HashMap::new();
        for (guild, user) in &self.members {
            if wanted.contains(user) {
                servers
                    .entry(user.to_string())
                    .or_default()
                    .push(guild.to_string());
            }
        }
        for list in servers.values_mut() {
            list.sort();
        }
        servers
    }

    /// When a member joined their server, in Unix milliseconds, if Discord
    /// has said.
    pub fn joined_at(&self, guild: &str, user: &str) -> Option<u64> {
        self.joins.get(&member_key(guild, user)?).copied()
    }

    /// Whether a member is a guest of their server, let into one voice
    /// channel by a guest invite, as far as BACKCORD knows.
    pub fn is_guest(&self, guild: &str, user: &str) -> bool {
        member_key(guild, user).is_some_and(|key| self.guests.contains(&key))
    }

    /// The members known to hold `role` in a server, by user id.
    pub fn members_with_role(&self, guild: &str, role: &str) -> Vec<String> {
        let Some(guild) = id(guild) else {
            return Vec::new();
        };
        let mut members: Vec<String> = self
            .roles
            .iter()
            .filter(|((server, _), roles)| {
                *server == guild && roles.iter().any(|held| held == role)
            })
            .map(|((_, user), _)| user.to_string())
            .collect();
        members.sort();
        members
    }

    /// A member's roles in a server, as far as they're known.
    pub fn roles(&self, guild: &str, user: &str) -> &[String] {
        self.shared(guild, user).map_or(&[], |roles| roles)
    }

    /// A member's roles in a server, as far as they're known, shared rather
    /// than copied; none when they aren't known.
    pub fn shared_roles(&self, guild: &str, user: &str) -> Option<Arc<[String]>> {
        self.shared(guild, user).cloned()
    }

    fn shared(&self, guild: &str, user: &str) -> Option<&Arc<[String]>> {
        let key = member_key(guild, user)?;
        self.touch(key.1);
        self.roles.get(&key)
    }

    /// Learns the author and the mentioned users of a message object, and
    /// those of the message it replies to.
    ///
    /// A user and their member object are learned together, so someone seen
    /// for the first time doesn't change [`Names::version`]: nothing shown
    /// yet named them.
    pub fn learn_message(&mut self, guild: Option<&str>, message: &Value) {
        self.learn_with_member(guild, &message["author"], &message["member"]);
        // Discord doesn't nest a reply's original inside the original.
        if message["referenced_message"].is_object() {
            self.learn_message(guild, &message["referenced_message"]);
        }
        for user in message["mentions"].as_array().into_iter().flatten() {
            self.learn_with_member(guild, user, &user["member"]);
        }
    }

    /// Learns a user, and their member object in `guild` when there is one.
    fn learn_with_member(&mut self, guild: Option<&str>, user: &Value, member: &Value) {
        match (guild, member) {
            (Some(guild), Value::Object(_)) => self.learn_member_as(guild, member, user),
            _ => self.learn_user(user),
        }
    }

    /// Whether a user is a bot or an app, as far as it's known; see also
    /// [`known_bot`].
    pub fn is_bot(&self, user: &str) -> bool {
        id(user).is_some_and(|user| self.bots.contains(&user))
    }

    pub fn knows_member(&self, guild: &str, user: &str) -> bool {
        member_key(guild, user).is_some_and(|key| self.members.contains(&key))
    }

    /// Known users whose name starts with `query`, or has a later word that does,
    /// by id; any letter case.
    pub fn find_users(&self, query: &str) -> Vec<String> {
        let query = query.to_lowercase();
        let mut found: Vec<(bool, &String, String)> = self
            .users
            .iter()
            .filter_map(|(id, name)| {
                let lower = name.to_lowercase();
                let starts = lower.starts_with(&query);
                let later = lower
                    .split_whitespace()
                    .skip(1)
                    .any(|word| word.starts_with(&query));
                (starts || later).then(|| (!starts, name, id.to_string()))
            })
            .collect();
        found.sort();
        found.into_iter().map(|(_, _, id)| id).collect()
    }

    /// The known users whose usernames start with `query`, any letter case,
    /// the shortest first.
    pub fn find_usernames(&self, query: &str) -> Vec<String> {
        let query = query.to_lowercase();
        let mut found: Vec<(usize, String, String)> = self
            .usernames
            .iter()
            .filter_map(|(user, username)| {
                let username: &str = username;
                let lower = username.to_lowercase();
                lower
                    .starts_with(&query)
                    .then(|| (lower.len(), lower, user.to_string()))
            })
            .collect();
        found.sort();
        found.into_iter().map(|(_, _, user)| user).collect()
    }

    /// The known user whose username is `username`, any letter case, as a
    /// search's `from:` names them.
    pub fn user_called(&self, username: &str) -> Option<String> {
        self.usernames
            .iter()
            .find(|(_, known)| known.eq_ignore_ascii_case(username))
            .map(|(user, _)| user.to_string())
    }

    /// A user's display name or username, outside any server.
    pub fn user_name(&self, user: &str) -> Option<&str> {
        // Disguise: the name of the person they show as.
        match crate::people_plus::disguise(user) {
            Some(other) => self.user_name_of(&other),
            None => self.user_name_of(user),
        }
    }

    fn user_name_of(&self, user: &str) -> Option<&str> {
        let user = id(user)?;
        self.touch(user);
        // LarpCord: the name this computer shows one of its accounts with.
        crate::larp::name(user)
            .or_else(|| crate::local_names::get(user))
            .or_else(|| self.users.get(&user).map(String::as_str))
    }

    /// A user's username, such as `ann`.
    pub fn username(&self, user: &str) -> Option<&str> {
        let user = id(user)?;
        crate::larp::username(user).or_else(|| self.usernames.get(&user).map(String::as_str))
    }

    /// A member's nickname in a server, when they set one: as they set it,
    /// to edit or put back, even when nothing of it shows
    /// ([`ready::blank_name`]); [`Self::name`] is the one to show.
    pub fn nickname(&self, guild: &str, user: &str) -> Option<&str> {
        match crate::people_plus::disguise(user) {
            Some(other) => self.nickname_of(guild, &other),
            None => self.nickname_of(guild, user),
        }
    }

    fn nickname_of(&self, guild: &str, user: &str) -> Option<&str> {
        let key = member_key(guild, user)?;
        crate::larp::name(key.1)
            .or_else(|| crate::local_names::get(key.1))
            .or_else(|| self.nicknames.get(&key).map(String::as_str))
    }

    pub fn name(&self, guild: &str, user: &str) -> Option<&str> {
        match crate::people_plus::disguise(user) {
            Some(other) => self.name_of(guild, &other),
            None => self.name_of(guild, user),
        }
    }

    fn name_of(&self, guild: &str, user: &str) -> Option<&str> {
        let user_id = id(user)?;
        self.touch(user_id);
        if let Some(local) = crate::larp::name(user_id).or_else(|| crate::local_names::get(user_id))
        {
            return Some(local);
        }
        id(guild)
            .and_then(|guild| self.nicknames.get(&(guild, user_id)))
            .filter(|nick| !ready::blank_name(nick))
            .or_else(|| self.users.get(&user_id))
            .map(String::as_str)
    }

    /// The address of the avatar Discord shows for a user: their server
    /// avatar in `guild`, else their own, else a default one.
    pub fn avatar(&self, guild: Option<&str>, user: &str) -> String {
        // LarpCord: the avatar this computer shows one of its accounts with.
        if let Some(larp) = crate::larp::avatar(user) {
            return larp;
        }
        // Disguise: the avatar of the person they show as; User PFP and
        // Edit Users: the one chosen here for them.
        let disguised = crate::people_plus::disguise(user);
        let user = disguised.as_deref().unwrap_or(user);
        if let Some(local) = crate::people_plus::avatar(user) {
            return local;
        }
        let user_id = id(user);
        if let Some(user_id) = user_id {
            self.touch(user_id);
        }
        if let Some(guild) = guild
            && let Some(hash) =
                member_key(guild, user).and_then(|key| self.member_avatars.get(&key))
        {
            return ready::member_avatar(guild, user, hash);
        }
        let hash = user_id.and_then(|user| self.avatars.get(&user));
        ready::avatar(user, hash.map(String::as_str))
    }

    /// Whether a user is one of Discord's own accounts.
    pub fn is_official(&self, user: &str) -> bool {
        id(user).is_some_and(|user| self.officials.contains(&user))
    }

    /// The server tag a user wears beside their name, if they do.
    pub fn server_tag(&self, user: &str) -> Option<&Tag> {
        let user = id(user)?;
        self.touch(user);
        self.tags.get(&user)
    }

    /// The address of the decoration a user wears around their avatar: the
    /// one they set for `guild` where they have one, else their own.
    pub fn decoration(&self, guild: Option<&str>, user: &str) -> Option<Arc<str>> {
        Some(self.collectible_picture(self.decoration_sku(guild, user)?))
    }

    /// The SKU behind [`Self::decoration`], which says when it changes
    /// without making the address.
    pub fn decoration_sku(&self, guild: Option<&str>, user: &str) -> Option<Id> {
        let user_id = id(user)?;
        self.touch(user_id);
        // LarpCord's decoration, then Local Decoration, which only this
        // window shows.
        if let Some(sku) =
            crate::larp::decoration(user_id).or_else(|| crate::local_look::decoration_for(user_id))
        {
            return Some(sku);
        }
        guild
            .and_then(|guild| member_key(guild, user))
            .and_then(|key| self.member_decorations.get(&key))
            .or_else(|| self.decorations.get(&user_id))
            .copied()
    }

    fn collectible_picture(&self, sku: Id) -> Arc<str> {
        self.collectible_pictures
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .entry(sku)
            .or_insert_with(|| collectibles::picture(sku).into())
            .clone()
    }

    /// The nameplate a user equips, in `guild` or everywhere.
    pub fn nameplate(&self, guild: Option<&str>, user: &str) -> Option<Nameplate> {
        let plate = self.plate(guild, user)?;
        Some(plate.shown(self.collectible_picture(plate.sku)))
    }

    /// What [`Self::nameplate`] shows, which says when it changes without
    /// making the address.
    pub fn plate(&self, guild: Option<&str>, user: &str) -> Option<Plate> {
        let user_id = id(user)?;
        self.touch(user_id);
        guild
            .and_then(|guild| member_key(guild, user))
            .and_then(|key| self.member_nameplates.get(&key))
            .or_else(|| self.nameplates.get(&user_id))
            .copied()
    }

    /// The display name style a user draws their name with, in `guild` or
    /// everywhere.
    pub fn style(&self, guild: Option<&str>, user: &str) -> Option<Style> {
        let user_id = id(user)?;
        self.touch(user_id);
        guild
            .and_then(|guild| member_key(guild, user))
            .and_then(|key| self.member_styles.get(&key))
            .or_else(|| self.styles.get(&user_id))
            .copied()
    }

    /// The avatar hash [`Self::avatar`] makes a user's address from outside
    /// servers; none for one who set none.
    pub fn avatar_hash(&self, user: &str) -> Option<&str> {
        let user = id(user)?;
        self.touch(user);
        self.avatars.get(&user).map(String::as_str)
    }

    /// Discord Markdown for BACKCORD: mentions, custom emoji and timestamps
    /// become text. Nothing says where the mentions are, so a person's or a
    /// role's name is escaped, as a channel's always is: `@_Ann_` is no
    /// italics to what reads the Markdown.
    pub fn render(&self, server: Option<&Server>, content: &str) -> String {
        self.render_tags(server, content, &[], true, |_, _, _| {})
    }

    /// [`Names::render`], with the users and roles the message mentions:
    /// each with the text it shows for them and where that text starts, each
    /// time, as Discord's client draws a mention where its tag was, and
    /// where `@everyone` or `@here` is.
    pub fn render_mentions(
        &self,
        server: Option<&Server>,
        content: &str,
    ) -> (String, Vec<Mention>) {
        self.render_mentions_among(server, content, &[])
    }

    /// [`Self::render_mentions`] for one of a message's several texts:
    /// `known` are the message's custom emoji, each its name and id, in
    /// order, so two of one name are told apart across them all.
    pub fn render_mentions_among(
        &self,
        server: Option<&Server>,
        content: &str,
        known: &[(String, String)],
    ) -> (String, Vec<Mention>) {
        let mut mentions: Vec<Mention> = Vec::new();
        let rendered = self.render_tags(server, content, known, false, |tag, at, text| {
            let target = if tag == "@everyone" || tag == "@here" {
                MentionTarget::Everyone
            } else if let Some(id) = tag.strip_prefix("@&") {
                if server.is_some_and(|server| server.role_names.contains_key(id)) {
                    MentionTarget::Role(id.to_owned())
                } else {
                    // One the server doesn't have is only its text.
                    MentionTarget::Tag(format!("<{tag}>"))
                }
            } else if tag.starts_with("@$") || tag.starts_with("id:") {
                // A game's profile, or one of the server's own pages.
                MentionTarget::Tag(format!("<{tag}>"))
            } else if let Some(id) = tag.strip_prefix("@!").or_else(|| tag.strip_prefix('@')) {
                MentionTarget::User(id.to_owned())
            } else if let Some(time) = tag.strip_prefix("t:") {
                let (seconds, style) = time.split_once(':').unwrap_or((time, "f"));
                let (Ok(seconds), Some(style)) = (seconds.parse(), style.chars().next()) else {
                    return;
                };
                MentionTarget::Time { seconds, style }
            } else if let Some(command) = tag.strip_prefix('/') {
                let Some((name, id)) = command.rsplit_once(':') else {
                    return;
                };
                MentionTarget::Command(format!("{}:{}", name.trim(), id.trim()))
            } else if let Some(id) = tag.strip_prefix('#') {
                if server.is_some_and(|server| server.channel_name(id).is_some()) {
                    MentionTarget::Channel(id.to_owned())
                } else {
                    // One the server doesn't list shows as `#unknown`, and
                    // opens nothing.
                    MentionTarget::Tag(format!("<{tag}>"))
                }
            } else {
                return;
            };
            match mentions
                .iter_mut()
                .find(|known| known.target == target && known.text == text)
            {
                Some(known) => known.at.push(at),
                None => mentions.push(Mention {
                    text: text.to_owned(),
                    target,
                    at: vec![at],
                }),
            }
        });
        (rendered, mentions)
    }

    /// The people `content` mentions, outside code, who have no name known
    /// in `guild`: they show as the `<@id>` they're written as.
    pub(crate) fn unnamed(&self, guild: &str, content: &str) -> Vec<u64> {
        let mut found = Vec::new();
        read_tags(content, |part| {
            if let Part::Tag(tag) = part
                && let Some(user) = tag.strip_prefix("@!").or_else(|| tag.strip_prefix('@'))
                && user.bytes().all(|byte| byte.is_ascii_digit())
                && let Some(known) = id(user)
                && self.name(guild, user).is_none()
            {
                found.push(known);
            }
            false
        });
        found
    }

    /// [`Names::render`], telling `rendered` of each tag shown as text: the
    /// tag, where its text starts and the text. `@everyone` and `@here` are
    /// tags of their own, as Discord's client finds them anywhere but after
    /// a backslash. With `escaped`, people's and roles' names have their
    /// Markdown's marks escaped.
    fn render_tags(
        &self,
        server: Option<&Server>,
        content: &str,
        known: &[(String, String)],
        escaped: bool,
        mut rendered_tag: impl FnMut(&str, usize, &str),
    ) -> String {
        let guild = server.map_or("", |server| server.id.as_str());
        let mut rendered = String::with_capacity(content.len());
        // The custom emoji so far, each once: another of one's name is told
        // from it by its place among them, as `:name~1:`.
        let mut emoji: Vec<(&str, &str)> = known
            .iter()
            .map(|(name, id)| (name.as_str(), id.as_str()))
            .collect();
        read_tags(content, |part| {
            let tag = match part {
                Part::Text(text) => {
                    push_text(&mut rendered, text, &mut rendered_tag);
                    return true;
                }
                Part::Code(code) => {
                    rendered.push_str(code);
                    return true;
                }
                Part::Tag(tag) => tag,
            };
            let text = if let Some((name, id, _)) = emoji_tag(tag) {
                // By the name it first came with.
                let first = emoji
                    .iter()
                    .find(|(_, known)| *known == id)
                    .map(|(name, _)| *name);
                let name = first.unwrap_or_else(|| {
                    emoji.push((name, id));
                    name
                });
                let alike = emoji.iter().filter(|(known, _)| *known == name);
                let place = alike.take_while(|(_, known)| *known != id).count();
                match place {
                    0 => format!(":{name}:"),
                    place => format!(":{name}~{place}:"),
                }
            } else if let Some(text) = self.tag(server, guild, tag) {
                if escaped && tag.starts_with('@') && text.contains(NAME_MARKS) {
                    escape_marks(&text)
                } else {
                    text
                }
            } else {
                return false;
            };
            rendered_tag(tag, rendered.len(), &text);
            rendered.push_str(&text);
            true
        });
        rendered
    }

    fn tag(&self, server: Option<&Server>, guild: &str, tag: &str) -> Option<String> {
        let digits = |id: &str| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit());
        if let Some(id) = tag.strip_prefix("@&") {
            digits(id).then(|| {
                let name = server.and_then(|server| server.role_names.get(id));
                let unknown = in_language("unknown-role", "ruolo sconosciuto");
                format!("@{}", name.map_or(unknown, String::as_str))
            })
        } else if let Some(game) = tag.strip_prefix("@$") {
            // A game's profile.
            digits(game).then(|| "@game".to_owned())
        } else if let Some(id) = tag.strip_prefix("@!").or_else(|| tag.strip_prefix('@')) {
            // Someone unknown stays as written, as in Discord's client.
            let name = digits(id).then(|| self.name(guild, id))??;
            Some(format!("@{name}"))
        } else if let Some(id) = tag.strip_prefix('#') {
            digits(id).then(|| {
                // Anyone who may start a thread names it, and the name
                // shows inside others' Markdown: it's escaped to show as
                // typed.
                let name = server.and_then(|server| server.channel_name(id));
                let unknown = in_language("unknown", "sconosciuto");
                format!("#{}", escape_markdown(name.unwrap_or(unknown)))
            })
        } else if let Some(time) = tag.strip_prefix("t:") {
            timestamp_tag(time)
        } else if let Some(command) = tag.strip_prefix('/') {
            // A slash command, with its subcommand and group, as
            // `</name sub:id>`: written as it's typed to run it.
            let (name, id) = command.rsplit_once(':')?;
            (digits(id) && !name.trim().is_empty()).then(|| format!("/{}", name.trim()))
        } else {
            // The server's own pages, as Discord's client names them.
            let page = tag
                .strip_prefix("id:")?
                .split(':')
                .next()
                .unwrap_or_default();
            match page {
                "customize" => Some(in_language("Channels & Roles", "Canali e ruoli")),
                "browse" => Some(in_language("Browse Channels", "Sfoglia i canali")),
                "guide" => Some(in_language("Server Guide", "Guida del server")),
                "linked-roles" => Some(in_language("Linked Roles", "Ruoli collegati")),
                _ => None,
            }
            .map(str::to_owned)
        }
    }
}

/// Pushes text outside tags onto `rendered`, telling `rendered_tag` of each
/// `@everyone` and `@here` in it that no backslash escapes.
fn push_text(rendered: &mut String, text: &str, rendered_tag: &mut impl FnMut(&str, usize, &str)) {
    for (at, _) in text.match_indices('@') {
        let escaped = text[..at]
            .bytes()
            .rev()
            .take_while(|&byte| byte == b'\\')
            .count()
            % 2
            == 1;
        let group = ["@everyone", "@here"]
            .into_iter()
            .find(|group| text[at..].starts_with(group));
        if let Some(group) = group
            && !escaped
        {
            rendered_tag(group, rendered.len() + at, group);
        }
    }
    rendered.push_str(text);
}

/// Someone or something a message mentions, as [`Names::render_mentions`]
/// finds them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mention {
    /// The text the message shows for them, such as `@Ann`.
    pub text: String,
    pub target: MentionTarget,
    /// Where the text starts in the rendered message, a byte offset each
    /// time it mentions them.
    pub at: Vec<usize>,
}

/// Who a [`Mention`] is of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MentionTarget {
    /// A user, by id.
    User(String),
    /// A role, by id.
    Role(String),
    /// A channel of the server the message is in, by id.
    Channel(String),
    /// `@everyone` or `@here`.
    Everyone,
    /// A `<t:SECONDS:STYLE>` timestamp, its style `f` when it names none.
    Time { seconds: i64, style: char },
    /// An app's slash command, `</name:id>`, as `name:id`, its name with
    /// any subcommand, such as `role add:77`.
    Command(String),
    /// Any other tag shown as text, whole, such as `<id:customize>`, or a
    /// channel's or role's the server doesn't have: an edit writes it back.
    Tag(String),
}

/// What in a name would open or close a style, code, a spoiler or a link.
const NAME_MARKS: [char; 8] = ['\\', '*', '_', '~', '`', '|', '[', ']'];

/// A name with those of [`NAME_MARKS`] in it escaped by backslashes.
fn escape_marks(name: &str) -> String {
    let mut escaped = String::with_capacity(name.len() + 8);
    for character in name.chars() {
        if NAME_MARKS.contains(&character) {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

/// `text` with Markdown's punctuation escaped by backslashes.
fn escape_markdown(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len() + 8);
    for character in text.chars() {
        if character.is_ascii_punctuation() {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

/// `text` with each `<t:SECONDS>` or `<t:SECONDS:STYLE>` written as the
/// time it names, as [`Names::render`] writes them in messages; for text
/// that isn't rendered otherwise, such as a bio being written.
pub fn render_timestamps(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("<t:") {
        out.push_str(&rest[..start]);
        let tag = &rest[start + 3..];
        let parsed = tag
            .find('>')
            .and_then(|end| Some((timestamp_tag(&tag[..end])?, end)));
        match parsed {
            Some((time, end)) => {
                out.push_str(&time);
                rest = &tag[end + 1..];
            }
            None => {
                out.push_str("<t:");
                rest = tag;
            }
        }
    }
    out.push_str(rest);
    out
}

/// A timestamp tag's inside, `SECONDS` or `SECONDS:STYLE`, as the time it
/// names; none for anything else, which Discord's client shows as written:
/// another style, or a time it can't place.
fn timestamp_tag(tag: &str) -> Option<String> {
    let mut parts = tag.split(':');
    let seconds = parts.next()?;
    let digits = seconds.strip_prefix('-').unwrap_or(seconds);
    if digits.is_empty() || digits.len() > 17 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let seconds = seconds.parse::<i64>().ok()?;
    chrono::DateTime::from_timestamp(seconds, 0)?;
    let style = parts.next();
    if style
        .is_some_and(|style| !matches!(style, "t" | "T" | "d" | "D" | "f" | "F" | "s" | "S" | "R"))
    {
        return None;
    }
    parts.next().is_none().then(|| timestamp(seconds, style))
}

/// How `<t:…>` timestamps write times and dates, as the app's settings
/// say: on a 12-hour clock or not, and a date's short and long forms, as
/// chrono formats such as `%d/%m/%Y` and `%-d %B %Y`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimestampFormat {
    pub twelve_hour: bool,
    pub short_date: &'static str,
    pub long_date: &'static str,
}

impl TimestampFormat {
    /// Until the app says otherwise: day first, on a 24-hour clock.
    const DEFAULT: Self = Self {
        twelve_hour: false,
        short_date: "%d/%m/%Y",
        long_date: "%-d %B %Y",
    };
}

static TIMESTAMP_FORMAT: std::sync::RwLock<TimestampFormat> =
    std::sync::RwLock::new(TimestampFormat::DEFAULT);

/// Writes `<t:…>` timestamps in `format` from now on; the UI sets it at
/// start and when the clock or date format setting changes.
pub fn set_timestamp_format(format: TimestampFormat) {
    *TIMESTAMP_FORMAT
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = format;
}

/// A `<t:SECONDS:STYLE>` timestamp in the local time zone, as Discord's
/// client shows each style, here with dates day first on a 24-hour clock:
/// `t` 14:05, `T` 14:05:09, `d` 06/10/2026, `D` 6 October 2026, `f` (and no
/// style) 6 October 2026 14:05, `F` Tuesday, 6 October 2026 14:05, `s`
/// 06/10/2026 14:05, `S` 06/10/2026 14:05:09, `R` 3 hours ago. A
/// message's text renders once, but the window writes its timestamps again
/// as it lays the text out, and its `R` ones each minute.
pub fn timestamp(seconds: i64, style: Option<&str>) -> String {
    let format = *TIMESTAMP_FORMAT
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let italian = ITALIAN_DATES.load(std::sync::atomic::Ordering::Relaxed);
    timestamp_in(
        seconds,
        style,
        chrono::Local::now().timestamp(),
        format,
        italian,
    )
}

/// Dates written in Italian, as Discord's client writes them in its
/// Italian: `lunedì 14 dicembre 2026 19:08`.
static ITALIAN_DATES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Writes the days' and months' names in Italian from now on, or in
/// English; the UI sets it with its language.
pub fn set_italian_dates(on: bool) {
    ITALIAN_DATES.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// `english`, or Discord's own `italian` while dates are in Italian.
fn in_language(english: &'static str, italian: &'static str) -> &'static str {
    if ITALIAN_DATES.load(std::sync::atomic::Ordering::Relaxed) {
        italian
    } else {
        english
    }
}

#[cfg(test)]
fn timestamp_at(seconds: i64, style: Option<&str>, now: i64, format: TimestampFormat) -> String {
    timestamp_in(seconds, style, now, format, false)
}

/// `pattern` with its days' and months' names written in Italian, for
/// chrono, which knows only English's.
fn in_italian(pattern: &str, at: &chrono::DateTime<chrono::Local>) -> String {
    use chrono::Datelike;
    const DAYS: [&str; 7] = [
        "lunedì",
        "martedì",
        "mercoledì",
        "giovedì",
        "venerdì",
        "sabato",
        "domenica",
    ];
    const MONTHS: [&str; 12] = [
        "gennaio",
        "febbraio",
        "marzo",
        "aprile",
        "maggio",
        "giugno",
        "luglio",
        "agosto",
        "settembre",
        "ottobre",
        "novembre",
        "dicembre",
    ];
    let day = DAYS[at.weekday().num_days_from_monday() as usize];
    let month = MONTHS[at.month0() as usize];
    pattern
        .replace("%A", day)
        .replace("%a", &day[..3])
        .replace("%B", month)
        .replace("%b", &month[..3])
}

fn timestamp_in(
    seconds: i64,
    style: Option<&str>,
    now: i64,
    format: TimestampFormat,
    italian: bool,
) -> String {
    let at = local(seconds);
    // Discord's client writes them in moment's LT, LTS, L, LL, LLL and
    // LLLL, in the user's locale.
    let (time, time_seconds) = if format.twelve_hour {
        ("%-I:%M %p", "%-I:%M:%S %p")
    } else {
        ("%H:%M", "%H:%M:%S")
    };
    let TimestampFormat {
        short_date,
        long_date,
        ..
    } = format;
    let pattern = match style {
        Some("t") => time.to_owned(),
        Some("T") => time_seconds.to_owned(),
        Some("d") => short_date.to_owned(),
        Some("D") => long_date.to_owned(),
        // Italian has no comma after the day: `lunedì 14 dicembre`.
        Some("F") if italian => format!("%A {long_date} {time}"),
        Some("F") => format!("%A, {long_date} {time}"),
        Some("s") => format!("{short_date} {time}"),
        Some("S") => format!("{short_date} {time_seconds}"),
        Some("R") => return relative(seconds - now, italian),
        _ => format!("{long_date} {time}"),
    };
    let pattern = if italian {
        in_italian(&pattern, &at)
    } else {
        pattern
    };
    at.format(&pattern).to_string()
}

/// ImageLink: a message of nothing but a picture's link keeps its link
/// over the picture, rather than Discord's client's leaving it out.
static KEEP_IMAGE_LINKS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_keep_image_links(on: bool) {
    KEEP_IMAGE_LINKS.store(on, std::sync::atomic::Ordering::Relaxed);
}

fn keep_image_links() -> bool {
    KEEP_IMAGE_LINKS.load(std::sync::atomic::Ordering::Relaxed)
}

/// Don't Round My Timestamps: relative times count whole units, rounded
/// down, rather than Discord's rounding.
static FLOOR_RELATIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_floor_relative(on: bool) {
    FLOOR_RELATIVE.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// `seconds` from now in Discord's words: `in 5 minutes`, `2 days ago`.
/// Discord's client asks moment's `fromNow` with its thresholds for seconds
/// and minutes moved up, so minutes count to 59 and seconds don't show:
/// each unit is rounded, and the next one starts where that rounds to its
/// threshold. In Italian: `tra 5 minuti`, `2 giorni fa`.
fn relative(seconds: i64, italian: bool) -> String {
    let span = seconds.unsigned_abs() as f64;
    let days = span / 86_400.0;
    // moment's lengths of a month and a year, in days.
    let floor = FLOOR_RELATIVE.load(std::sync::atomic::Ordering::Relaxed);
    let rounded = |units: f64| {
        if floor {
            units.floor() as u64
        } else {
            units.round() as u64
        }
    };
    let (minutes, hours, whole_days) =
        (rounded(span / 60.0), rounded(span / 3600.0), rounded(days));
    let (months, years) = (rounded(days / 30.436_875), rounded(days / 365.242_5));
    let one =
        |english: &str, in_italian: &str| if italian { in_italian } else { english }.to_owned();
    let many = |count: u64, english: &str, in_italian: &str| {
        format!("{count} {}", if italian { in_italian } else { english })
    };
    let words = if rounded(span) < 60 {
        one("a few seconds", "alcuni secondi")
    } else if minutes <= 1 {
        one("a minute", "un minuto")
    } else if minutes < 60 {
        many(minutes, "minutes", "minuti")
    } else if hours <= 1 {
        one("an hour", "un'ora")
    } else if hours < 22 {
        many(hours, "hours", "ore")
    } else if whole_days <= 1 {
        one("a day", "un giorno")
    } else if whole_days < 26 {
        many(whole_days, "days", "giorni")
    } else if months <= 1 {
        one("a month", "un mese")
    } else if months < 11 {
        many(months, "months", "mesi")
    } else if years <= 1 {
        one("a year", "un anno")
    } else {
        many(years, "years", "anni")
    };
    match (seconds >= 0, italian) {
        (true, false) => format!("in {words}"),
        (false, false) => format!("{words} ago"),
        (true, true) => format!("tra {words}"),
        (false, true) => format!("{words} fa"),
    }
}

/// A day in Unix milliseconds as profiles show it, in the local time zone: `6 Oct 2026`.
pub fn date(ms: u64) -> String {
    local(i64::try_from(ms / 1000).unwrap_or(i64::MAX))
        .format("%-d %b %Y")
        .to_string()
}

fn local(seconds: i64) -> chrono::DateTime<chrono::Local> {
    chrono::DateTime::from_timestamp(seconds, 0)
        .unwrap_or_default()
        .with_timezone(&chrono::Local)
}

/// Unlock Embeds: pictures and videos linked in a message without a
/// preview show anyway, fetched from where they are.
static AUTOMOD_CONTEXT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// AutoMod Context: AutoMod's alerts link to the messages around the one
/// flagged, from the next alert parsed on.
pub fn set_automod_context(on: bool) {
    AUTOMOD_CONTEXT.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The link to where AutoMod flagged a message, from its alert: the
/// channel its embed names, at the message flagged when it was let
/// through, else at the alert's own moment. None while AutoMod Context is
/// off, or the alert doesn't say its server or channel.
fn automod_context_link(alert: &Value) -> Option<String> {
    if !AUTOMOD_CONTEXT.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    let field = |name: &str| {
        alert["embeds"][0]["fields"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|field| field["name"] == name)
            .and_then(|field| field["value"].as_str())
            .filter(|value| !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()))
    };
    let guild = alert["guild_id"].as_str()?;
    let channel = field("channel_id")?;
    let message = field("flagged_message_id").or_else(|| alert["id"].as_str())?;
    Some(format!(
        "https://discord.com/channels/{guild}/{channel}/{message}"
    ))
}

static UNLOCK_EMBEDS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_unlock_embeds(on: bool) {
    UNLOCK_EMBEDS.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn unlock_embeds() -> bool {
    UNLOCK_EMBEDS.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether a link's path, lowercased, ends as a picture's or a video's.
fn media_kind(path: &str) -> (bool, bool) {
    let picture = [".png", ".jpg", ".jpeg", ".gif", ".webp"]
        .iter()
        .any(|end| path.ends_with(end));
    let video = [".mp4", ".webm", ".mov"]
        .iter()
        .any(|end| path.ends_with(end));
    (picture, video)
}

/// A picture or video Unlock Embeds may fetch from outside Discord.
pub(crate) fn unlocked_media(url: &str) -> bool {
    if !unlock_embeds() || !url.starts_with("https://") {
        return false;
    }
    let path = url
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let (picture, video) = media_kind(&path);
    picture || video
}

/// The pictures and videos `content` links to by their own address, at
/// most four, as attachments shown with the message.
fn linked_media(content: &str, spoiler: bool) -> Vec<Attachment> {
    let mut found = Vec::new();
    for word in
        content.split(|c: char| c.is_whitespace() || c == '<' || c == '>' || c == '(' || c == ')')
    {
        if found.len() == 4 {
            break;
        }
        let word = word.trim_matches(|c: char| c == '|' || c == '*' || c == '_');
        if !word.starts_with("https://") {
            continue;
        }
        let path = word
            .split(['?', '#'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let (picture, video) = media_kind(&path);
        if !picture && !video {
            continue;
        }
        let name = path.rsplit('/').next().unwrap_or("link").to_owned();
        found.push(Attachment {
            name,
            size: None,
            url: word.into(),
            image: picture,
            dimensions: None,
            preview_url: picture.then(|| word.to_owned()),
            view_url: picture.then(|| word.to_owned()),
            still_url: None,
            placeholder: None,
            shown_size: None,
            video_url: video.then(|| word.to_owned()),
            link_url: Some(word.into()),
            animated: path.ends_with(".gif"),
            shown: Shown::Message,
            spoiler,
            description: None,
            ..Default::default()
        });
    }
    found
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn nonces_given_at_once_differ_and_grow() {
        let nonces: Vec<u64> = (0..500).map(|_| nonce().parse().unwrap()).collect();
        assert!(nonces.is_sorted_by(|a, b| a < b));
        assert!(nonces.iter().all(|nonce| nonce.trailing_zeros() >= 22));
    }

    #[test]
    fn stills_come_as_webp_a_png_without_loss_and_what_moves_moving() {
        let asked = |name: &str, more: Value, moves: bool| {
            let mut media =
                json!({"proxy_url": format!("https://media/{name}"), "width": 1100, "height": 800});
            for (key, value) in more.as_object().unwrap() {
                media[key] = value.clone();
            }
            let url = scaled_url(&media, 550, 400, moves).unwrap();
            let (_, query) = url.rsplit_once('?').unwrap();
            query
                .strip_suffix("width=550&height=400")
                .unwrap()
                .to_owned()
        };
        assert_eq!(
            asked("a.PNG", json!({}), true),
            "format=webp&quality=lossless&"
        );
        assert_eq!(
            asked("a.png", json!({"flags": 32}), true),
            "animated=true&format=webp&"
        );
        assert_eq!(asked("a.jpg", json!({}), false), "format=webp&");
        assert_eq!(asked("a.gif", json!({}), true), "");
        assert_eq!(asked("a", json!({"content_type": "image/gif"}), true), "");
    }

    #[test]
    fn an_activity_invite_says_what_it_asks() {
        let invite = |extra: serde_json::Value| {
            let mut value = json!({"id": "5", "channel_id": "1", "type": 0, "content": "",
                "author": {"id": "2", "username": "bob"}});
            value
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            parse(&value).unwrap().invite
        };
        assert_eq!(
            invite(json!({"activity": {"type": 1, "party_id": "p"},
                "application": {"id": "9", "name": "Minecraft"}})),
            Some(ActivityInvite::Join("Minecraft".into()))
        );
        assert_eq!(
            invite(json!({"activity": {"type": 3, "party_id": "spotify:2"}})),
            Some(ActivityInvite::Listen)
        );
        assert_eq!(
            invite(json!({"activity_instance": {"id": "i-1"}})),
            Some(ActivityInvite::Started)
        );
        // A join with no game named says nothing it can't.
        assert_eq!(invite(json!({"activity": {"type": 1}})), None);
        assert_eq!(invite(json!({})), None);
    }

    #[test]
    fn notices_read_as_discords_client_words_them() {
        let notice = |kind: u64, extra: Value| {
            let mut value = json!({"id": "5", "channel_id": "1", "type": kind, "content": "",
                "author": {"id": "2", "username": "bob"}});
            if let (Value::Object(value), Value::Object(extra)) = (&mut value, extra) {
                value.extend(extra);
            }
            parse(&value)
        };
        let time = |ms: u64| format!("@{ms}");
        let group = Reader {
            server: None,
            me: Some("9"),
            time: &time,
        };
        let server = Reader {
            server: Some("Crew"),
            ..group
        };
        let said = |kind: u64, extra: Value, reader: &Reader<'_>| {
            notice(kind, extra).and_then(|message| message.said("Bob", None, reader))
        };
        // A name of people's own isn't read as the notice's words.
        let renamed = said(
            4,
            json!({"content": "{} and {server} in the group"}),
            &server,
        )
        .expect("a renamed thread")
        .replace('\u{2060}', "");
        assert_eq!(
            renamed,
            "Bob changed the channel name: {} and {server} in the group."
        );
        let carol = json!({"mentions": [{"id": "3", "username": "carol", "global_name": "Carol"}]});
        assert_eq!(
            said(1, carol.clone(), &group).as_deref(),
            Some("Bob added Carol to the group.")
        );
        assert_eq!(
            said(2, carol.clone(), &server).as_deref(),
            Some("Bob removed Carol from the thread.")
        );
        assert_eq!(
            notice(1, carol).and_then(|message| message.named().cloned()),
            Some(Named {
                id: "3".into(),
                name: "Carol".into()
            })
        );
        let himself = json!({"mentions": [{"id": "2", "username": "bob"}]});
        assert_eq!(
            said(2, himself, &group).as_deref(),
            Some("Bob left the group.")
        );
        // Without the person it names, it isn't shown.
        assert!(notice(1, json!({})).is_none());
        assert_eq!(
            said(4, json!({"content": "Trip"}), &group).as_deref(),
            Some("Bob changed the group name: Trip.")
        );
        assert_eq!(
            said(4, json!({}), &group).as_deref(),
            Some("Bob removed the custom group name.")
        );
        assert_eq!(
            said(5, json!({}), &group).as_deref(),
            Some("Bob changed the group icon.")
        );
        assert_eq!(
            said(8, json!({}), &server).as_deref(),
            Some("Bob just boosted the server!")
        );
        assert_eq!(
            said(10, json!({"content": "3"}), &server).as_deref(),
            Some("Bob just boosted the server 3 times! Crew has achieved Level 2!")
        );
        assert_eq!(
            notice(11, json!({})).and_then(|message| message.notice),
            Some(Notice::Boosted(Some(3)))
        );
        assert_eq!(
            said(12, json!({"content": "News #updates"}), &server).as_deref(),
            Some(
                "Bob has added News #updates to this channel. Its most important updates will show up here."
            )
        );
        // The server's own notice has no author.
        assert_eq!(
            said(15, json!({}), &server).as_deref(),
            Some(
                "This server is eligible for Server Discovery again and has been automatically relisted!"
            )
        );
        let automod = json!({"embeds": [{"description": "bad word", "fields": [
            {"name": "rule_name", "value": "No swearing"},
            {"name": "keyword", "value": "bad"}]}]});
        let flagged = notice(24, automod).unwrap();
        assert_eq!(
            flagged.said("Bob", None, &server).as_deref(),
            Some("AutoMod flagged a message from Bob. Rule: No swearing")
        );
        assert_eq!(flagged.embeds.len(), 1, "the words flagged, in a card");
        // AutoMod Context: off, no link; on, to the message flagged, or to
        // the alert's own moment in the channel when it was blocked.
        let alert = |message: Option<&str>| {
            let mut fields = vec![json!({"name": "channel_id", "value": "11"})];
            if let Some(message) = message {
                fields.push(json!({"name": "flagged_message_id", "value": message}));
            }
            json!({"id": "5", "guild_id": "10",
                "embeds": [{"description": "bad word", "fields": fields}]})
        };
        assert_eq!(automod_context_link(&alert(Some("12"))), None);
        set_automod_context(true);
        assert_eq!(
            automod_context_link(&alert(Some("12"))).as_deref(),
            Some("https://discord.com/channels/10/11/12")
        );
        assert_eq!(
            automod_context_link(&alert(None)).as_deref(),
            Some("https://discord.com/channels/10/11/5")
        );
        assert_eq!(automod_context_link(&json!({"id": "5"})), None);
        set_automod_context(false);
        let subscribed = |months: u64, renewal: bool| {
            said(
                25,
                json!({"role_subscription_data": {"role_subscription_listing_id": "7",
                    "tier_name": "Gold", "total_months_subscribed": months, "is_renewal": renewal}}),
                &server,
            )
        };
        assert_eq!(
            subscribed(1, false).as_deref(),
            Some("Bob joined Gold as a subscriber of Crew!")
        );
        assert_eq!(
            subscribed(4, true).as_deref(),
            Some("Bob renewed Gold and has been a subscriber of Crew for 4 months!")
        );
        let topic = json!({"content": "Town hall"});
        assert_eq!(
            said(27, topic.clone(), &server).as_deref(),
            Some("Bob started Town hall")
        );
        assert_eq!(
            said(28, topic.clone(), &server).as_deref(),
            Some("Bob ended Town hall")
        );
        assert_eq!(
            said(29, json!({}), &server).as_deref(),
            Some("Bob is now a speaker.")
        );
        assert_eq!(
            said(30, json!({}), &server).as_deref(),
            Some("Bob requested to speak.")
        );
        assert_eq!(
            said(31, topic, &server).as_deref(),
            Some("Bob changed the Stage topic: Town hall")
        );
        assert_eq!(
            said(36, json!({"content": "2015-01-01T00:00:01+00:00"}), &server).as_deref(),
            Some("Bob enabled security actions until @1420070401000.")
        );
        assert_eq!(
            said(37, json!({}), &server).as_deref(),
            Some("Bob disabled security actions.")
        );
        assert_eq!(
            said(38, json!({}), &server).as_deref(),
            Some("Bob reported a raid in Crew.")
        );
        assert_eq!(
            said(39, json!({}), &server).as_deref(),
            Some("Bob reported a false alarm in Crew.")
        );
        assert_eq!(
            said(
                44,
                json!({"purchase_notification": {"type": 0,
                    "guild_product_purchase": {"listing_id": "8", "product_name": "Emotes"}}}),
                &server
            )
            .as_deref(),
            Some("Bob has purchased Emotes!")
        );
        // Kinds Discord shows as their content are shown as messages.
        let changelog = notice(47, json!({"content": "What's new"})).unwrap();
        assert_eq!(
            (changelog.system, changelog.content.as_str()),
            (None, "What's new")
        );
        // A gift shows the link its embed has.
        let gift = json!({"embeds": [{"type": "gift", "url": "https://discord.gift/abc"}]});
        let gift = notice(41, gift).unwrap();
        assert_eq!(gift.content, "https://discord.gift/abc");
        assert!(gift.embeds.is_empty());
        // Kinds BACKCORD doesn't show stay hidden.
        assert!(notice(48, json!({})).is_none());
    }

    #[test]
    fn joins_requests_and_reports_read_as_discords_client_words_them() {
        let said = |kind: u64, extra: Value| {
            let mut value = json!({"id": "5", "channel_id": "1", "type": kind, "content": "",
                "author": {"id": "2", "username": "bob"}});
            if let (Value::Object(value), Value::Object(extra)) = (&mut value, extra) {
                value.extend(extra);
            }
            let time = |_| String::new();
            let reader = Reader {
                server: Some("Crew"),
                me: None,
                time: &time,
            };
            parse(&value)?.said("Bob", None, &reader)
        };
        // The Unix epoch's first milliseconds pick the first greetings.
        let joined = |ms: u64| {
            said(
                7,
                json!({"timestamp": format!("1970-01-01T00:00:00.{ms:03}000+00:00")}),
            )
        };
        assert_eq!(joined(0).as_deref(), Some("Bob joined the party."));
        assert_eq!(
            joined(2).as_deref(),
            Some("Welcome, Bob. We hope you brought pizza.")
        );
        assert_eq!(joined(12).as_deref(), Some("Yay you made it, Bob!"));
        assert_eq!(joined(13), joined(0), "round again");
        assert_eq!(
            said(7, json!({})).as_deref(),
            Some("Bob joined the server.")
        );
        let carol = json!({"mentions": [{"id": "3", "username": "carol", "global_name": "Carol"}]});
        for (kind, words) in [
            (58, "Bob deleted the message"),
            (59, "Bob timed out Carol"),
            (60, "Bob kicked Carol"),
            (61, "Bob banned Carol"),
            (62, "Bob resolved this flag"),
            (65, "Bob started a voice hangout."),
            (67, "Bob accepted your friend request."),
        ] {
            assert_eq!(said(kind, carol.clone()).as_deref(), Some(words), "{kind}");
        }
        // Without an author's name.
        assert_eq!(
            said(52, json!({"content": "Crew"})).as_deref(),
            Some("The application to Crew was approved! Welcome!")
        );
        assert_eq!(
            said(22, json!({})).as_deref(),
            Some(
                "Wondering who to invite? Start by inviting anyone who can help you build the server!"
            )
        );
        // AutoMod's word of a raid isn't of a message flagged.
        let raid = json!({"embeds": [{"type": "auto_moderation_notification", "fields": [
            {"name": "raid_type", "value": "MENTION_RAID"}]}]});
        assert_eq!(
            said(24, raid).as_deref(),
            Some("AutoMod detected a mention raid in this server.")
        );
    }

    #[test]
    fn a_call_someone_else_had_without_this_account_was_missed() {
        // Two minutes after Discord's epoch, as a snowflake.
        let id = snowflake_at(DISCORD_EPOCH_MS + 120_000).to_string();
        let call = parse(
            &json!({"id": id, "type": 3, "author": {"id": "1"}, "call": {
                "participants": ["1"], "ended_timestamp": "2015-01-01T00:07:10+00:00",
            }}),
        )
        .unwrap();
        let time = |_| String::new();
        let reader = |me| Reader {
            server: None,
            me,
            time: &time,
        };
        assert!(call.missed_call(Some("9")));
        assert_eq!(
            call.said("Ann", None, &reader(Some("9"))).as_deref(),
            Some("You missed a call from Ann that lasted 5 minutes.")
        );
        assert!(!call.missed_call(Some("1")));
        assert_eq!(
            call.said("Ann", None, &reader(Some("1"))).as_deref(),
            Some("Ann started a call that lasted 5 minutes.")
        );
        assert!(!call.missed_call(None), "nobody to have missed it");
    }

    #[test]
    fn a_pin_notice_links_to_the_message_pinned() {
        let notice = parse(&json!({
            "id": "5", "channel_id": "1", "type": 6, "content": "",
            "author": {"id": "2", "username": "bob"},
            "message_reference": {"channel_id": "1", "message_id": "4"},
        }))
        .unwrap();
        assert_eq!(notice.system.as_deref(), Some("pinned a message."));
        assert_eq!(notice.notice, Some(Notice::Pinned(Some("4".into()))));
        let joined = parse(&json!({
            "id": "6", "channel_id": "1", "type": 7, "content": "",
            "author": {"id": "2", "username": "bob"},
        }))
        .unwrap();
        assert_eq!(joined.notice, Some(Notice::Joined));
    }

    /// What few messages have took 390 bytes of each of the thousands kept.
    #[test]
    fn what_few_messages_have_takes_a_pointer_in_the_rest() {
        let message = Message::default();
        for bytes in [
            size_of_val(&message.interaction),
            size_of_val(&message.poll),
            size_of_val(&message.thread),
            size_of_val(&message.forward_source),
        ] {
            assert_eq!(bytes, size_of::<usize>());
        }
    }

    #[test]
    fn links_threads_and_shows_a_threads_first_message() {
        let started = parse(&json!({"id": "500", "type": 0, "channel_id": "11",
            "author": {"id": "2", "username": "bob"}, "content": "Who's in?",
            "thread": {"id": "500", "type": 11, "name": "Saturday", "message_count": 4,
                       "thread_metadata": {"archived": true}}}))
        .unwrap();
        assert_eq!(
            started.thread,
            Some(Box::new(ThreadLink {
                id: "500".into(),
                name: "Saturday".into(),
                messages: 4,
                archived: true,
            }))
        );
        let notice = parse(&json!({"id": "600", "type": 18, "channel_id": "11",
            "author": {"id": "2", "username": "bob"}, "content": "Sunday",
            "message_reference": {"channel_id": "700", "guild_id": "10"}}))
        .unwrap();
        assert_eq!(notice.system.as_deref(), Some("started a thread: Sunday."));
        assert_eq!(
            notice.thread.map(|thread| thread.id).as_deref(),
            Some("700")
        );
        // In the thread, its first message is the one it was started from.
        let first = parse(&json!({"id": "501", "type": 21, "channel_id": "500",
            "author": {"id": "2", "username": "bob"}, "content": "",
            "message_reference": {"channel_id": "11", "message_id": "500"},
            "referenced_message": {"id": "500", "type": 0, "channel_id": "11",
                "author": {"id": "2", "username": "bob"}, "content": "Who's in?",
                "thread": {"id": "500", "name": "Saturday"}}}))
        .unwrap();
        assert_eq!(
            (first.id.as_str(), first.channel_id.as_str()),
            ("501", "500")
        );
        assert_eq!(first.content, "Who's in?");
        assert!(first.thread.is_none() && !first.editable && first.undeletable);
        // That one deleted, the thread says so, and there's nothing to delete.
        let gone = parse(&json!({"id": "502", "type": 21, "channel_id": "500",
            "author": {"id": "2"}, "referenced_message": null}))
        .unwrap();
        assert_eq!(gone.notice, Some(Notice::StarterMissing));
        assert!(gone.undeletable);
        // A forum post's first message has the post's id, and links to no
        // thread but the one it's in.
        let post = parse(&json!({"id": "800", "type": 0, "channel_id": "800",
            "author": {"id": "2", "username": "bob"}, "content": "An idea",
            "thread": {"id": "800", "name": "Idea"}}))
        .unwrap();
        assert!(post.thread.is_none());
    }

    #[test]
    fn knows_who_may_delete_an_apps_answer_and_a_call() {
        let answer = |owners: Value| {
            parse(&json!({"id": "900", "type": 20, "channel_id": "11",
                "author": {"id": "5", "username": "app", "bot": true}, "content": "Pong",
                "interaction_metadata": {"id": "901", "type": 2,
                    "user": {"id": "1", "username": "me"},
                    "authorizing_integration_owners": owners}}))
            .unwrap()
        };
        let mine = answer(json!({"1": "1"}));
        assert_eq!(mine.invoker.as_deref(), Some("1"));
        assert_eq!(
            mine.interaction
                .map(|interaction| interaction.id)
                .as_deref(),
            Some("901")
        );
        assert!(!mine.undeletable);
        assert_eq!(
            answer(json!({"0": "10", "1": "1"})).invoker,
            None,
            "installed in the server too"
        );
        assert_eq!(answer(json!({"0": "10"})).invoker, None);
        let call = parse(&json!({"id": "902", "type": 3, "channel_id": "11",
            "author": {"id": "1"}, "call": {"participants": ["1"]}}))
        .unwrap();
        assert!(call.undeletable && call.invoker.is_none());
    }

    #[test]
    fn says_how_long_calls_lasted() {
        // Two minutes after Discord's epoch, as a snowflake.
        let id = snowflake_at(DISCORD_EPOCH_MS + 120_000).to_string();
        let call = |ended: Value| {
            parse(
                &json!({"id": id, "type": 3, "author": {"id": "1"}, "call": {
                    "participants": ["1"], "ended_timestamp": ended,
                }}),
            )
            .and_then(|message| message.system)
        };
        assert_eq!(call(Value::Null).as_deref(), Some("started a call."));
        assert_eq!(
            call(json!("2015-01-01T00:07:10+00:00")).as_deref(),
            Some("started a call that lasted 5 minutes.")
        );
        assert_eq!(lasted(10_000), "a few seconds");
        assert_eq!(lasted(50 * 60_000), "an hour");
        assert_eq!(lasted(150 * 60_000), "3 hours");
    }

    #[test]
    fn sensitive_media_is_marked_by_its_flags_or_its_embeds() {
        let message = parse(&json!({
            "id": "1300000000000000000",
            "type": 0,
            "content": "https://example.com/a",
            "author": {"id": "1", "username": "me"},
            "attachments": [
                {"filename": "a.png", "flags": 16, "url": "https://cdn/a.png", "content_type": "image/png"},
                {"filename": "b.png", "flags": 192, "url": "https://cdn/b.png", "content_type": "image/png"},
                {"filename": "c.png", "flags": 32, "url": "https://cdn/c.png", "content_type": "image/png"},
            ],
            "embeds": [{"type": "image", "url": "https://example.com/a", "flags": 16,
                "thumbnail": {"url": "https://example.com/a", "proxy_url": "https://media/a", "width": 100, "height": 100}}],
        }))
        .unwrap();
        let marks: Vec<Sensitive> = message.attachments.iter().map(|a| a.sensitive).collect();
        let sexual = Sensitive {
            sexual: true,
            ..Default::default()
        };
        let graphic = Sensitive {
            gore: true,
            self_harm: true,
            ..Default::default()
        };
        assert_eq!(marks, [sexual, graphic, Sensitive::default(), sexual]);
    }

    #[test]
    fn parses_stickers_and_spoilers() {
        let message = parse(&json!({
            "id": "1300000000000000000",
            "type": 0,
            "content": "look ||https://example.com/cat.gif||",
            "author": {"id": "1", "username": "me"},
            "attachments": [
                {"filename": "SPOILER_cat.png", "url": "https://cdn/c.png", "content_type": "image/png"},
                {"filename": "dog.png", "flags": 8, "url": "https://cdn/d.png", "content_type": "image/png"},
                {"filename": "plain.png", "url": "https://cdn/p.png", "content_type": "image/png"},
            ],
            "embeds": [{"type": "image", "url": "https://example.com/cat.gif",
                "thumbnail": {"url": "https://example.com/cat.gif", "proxy_url": "https://media/cat.gif", "width": 100, "height": 100}}],
            "sticker_items": [
                {"id": "7", "name": "Wave", "format_type": 1},
                {"id": "8", "name": "Dance", "format_type": 4},
                {"id": "9", "name": "Spin", "format_type": 3},
            ],
        }))
        .unwrap();
        let spoilers: Vec<bool> = message.attachments.iter().map(|a| a.spoiler).collect();
        assert_eq!(&spoilers[..3], [true, true, false]);
        assert!(spoilers[3], "a spoiled link's preview is a spoiler too");
        let stickers: Vec<(&str, &str)> = message
            .attachments
            .iter()
            .filter(|attachment| attachment.shown == Shown::Sticker)
            .map(|attachment| (attachment.name.as_str(), &*attachment.url))
            .collect();
        assert_eq!(
            stickers,
            [
                ("Wave", "https://cdn.discordapp.com/stickers/7.png?size=160"),
                (
                    "Dance",
                    "https://media.discordapp.net/stickers/8.gif?size=160"
                ),
                ("Spin", "https://cdn.discordapp.com/stickers/9.json"),
            ]
        );
        assert_eq!(message.content, "look ||https://example.com/cat.gif||");
    }

    #[test]
    fn a_message_of_components_shows_its_files_only_through_them() {
        let file = |name: &str| {
            json!({"url": format!("https://cdn/{name}"), "proxy_url": format!("https://media/{name}"),
                   "width": 10, "height": 10, "content_type": "image/png"})
        };
        let message = parse(&json!({
            "id": "1", "channel_id": "2", "author": {"id": "3", "username": "discord"},
            "content": "", "flags": 1 << 15,
            "attachments": [{"filename": "a.png", "size": 1, "url": "https://cdn/a.png",
                             "proxy_url": "https://media/a.png", "content_type": "image/png"}],
            "components": [{"type": 17, "components": [
                {"type": 10, "content": "Hi"},
                {"type": 12, "items": [{"media": file("a.png")}]},
            ]}],
        }))
        .unwrap();
        assert_eq!(message.components.len(), 1);
        let shown: Vec<_> = message.attachments.iter().map(|a| a.shown).collect();
        assert_eq!(shown, [Shown::Component(0)]);
        // An older message's buttons show under its own files.
        let message = parse(&json!({
            "id": "1", "channel_id": "2", "author": {"id": "3", "username": "bot"},
            "content": "Done",
            "attachments": [{"filename": "a.txt", "size": 1, "url": "https://cdn/a.txt"}],
            "components": [{"type": 1, "components": [
                {"type": 2, "style": 5, "label": "Open", "url": "https://example.com"}]}],
        }))
        .unwrap();
        assert_eq!(message.attachments.len(), 1);
        assert_eq!(message.components[0].rows.len(), 1);
    }

    #[test]
    fn knows_a_video_by_its_type_or_else_its_name() {
        assert!(plays_as_video(Some("video/quicktime"), "IMG_0001.MOV"));
        assert!(plays_as_video(Some("video/mp4; codecs=avc1"), "clip"));
        assert!(plays_as_video(Some("video/x-matroska"), "clip.mkv"));
        assert!(plays_as_video(None, "clip.MKV"));
        assert!(plays_as_video(Some(""), "clip.webm"));
        assert!(plays_as_video(Some("application/octet-stream"), "clip.m4v"));
        // Discord's player has no AVI; nor is text a video by its name.
        assert!(!plays_as_video(Some("video/x-msvideo"), "clip.avi"));
        assert!(!plays_as_video(Some("text/plain"), "notes.mp4"));
        assert!(!plays_as_video(None, "clip"));
        // A file Discord gave no type, nor a size, plays without a poster.
        let message = parse(&json!({
            "id": "1300000000000000000",
            "channel_id": "11",
            "type": 0,
            "content": "",
            "author": {"id": "1", "username": "me"},
            "attachments": [{"filename": "clip.mov", "size": 99, "url": "https://cdn/clip.mov",
                "proxy_url": "https://media/clip.mov"}],
        }))
        .unwrap();
        let video = &message.attachments[0];
        assert_eq!(video.video_url.as_deref(), Some("https://cdn/clip.mov"));
        assert_eq!((video.image, video.preview_url.as_deref()), (false, None));
    }

    #[test]
    fn super_reactions_count_apart_from_plain_ones() {
        let mut message = parse(&json!({
            "id": "1300000000000000000",
            "channel_id": "11",
            "type": 0,
            "content": "pop",
            "author": {"id": "1", "username": "me"},
            "reactions": [{
                "emoji": {"id": null, "name": "🎉"},
                "count": 5,
                "count_details": {"normal": 3, "burst": 2},
                "me": true,
                "me_burst": false,
                "burst_colors": ["#f0ca59", "#4c704f"],
            }],
        }))
        .unwrap();
        let reaction = &message.reactions[0];
        assert_eq!((reaction.count, reaction.burst), (3, 2));
        assert_eq!(reaction.burst_colors, ["#f0ca59", "#4c704f"]);
        // This account's super reaction counts once; the plain ones stay.
        let colors = ["#ff0000".to_owned()];
        message.react("🎉", "🎉", false, true, true, Some(&colors));
        message.react("🎉", "🎉", false, true, true, Some(&colors));
        let reaction = &message.reactions[0];
        assert_eq!(
            (reaction.count, reaction.burst, reaction.me_burst),
            (3, 3, true)
        );
        assert_eq!(reaction.burst_colors, colors);
        // Taking back the last of one kind leaves the other.
        for _ in 0..3 {
            message.react("🎉", "🎉", false, false, false, Some(&[]));
        }
        message.react("🎉", "🎉", false, true, false, Some(&[]));
        assert_eq!(
            (message.reactions[0].count, message.reactions[0].burst),
            (3, 0)
        );
        for _ in 0..2 {
            message.react("🎉", "🎉", false, false, false, None);
        }
        message.react("🎉", "🎉", false, true, false, None);
        assert!(message.reactions.is_empty());
    }

    #[test]
    fn an_address_asks_for_a_larger_picture_only_when_it_shows_larger() {
        let url = "https://media/cat.png?ex=1&format=webp&width=550&height=206";
        assert_eq!(
            asked_larger(url, (825, 309)).as_deref(),
            Some("https://media/cat.png?ex=1&format=webp&width=825&height=309")
        );
        assert_eq!(asked_larger(url, (551, 206)), None, "rounding");
        assert_eq!(asked_larger(url, (275, 103)), None, "never smaller");
        // A GIF at its own size, or a video, says no size.
        assert_eq!(asked_larger("https://media/cat.gif?ex=1", (825, 309)), None);
    }

    #[test]
    fn parses_replies_attachments_and_reactions() {
        let message = parse(&json!({
            "id": "1300000000000000000",
            "channel_id": "11",
            "type": 19,
            "content": "hi <@2>",
            "author": {"id": "1", "username": "me", "global_name": "Me"},
            "member": {"nick": "Captain"},
            "edited_timestamp": "2026-10-06T10:00:00.000000+00:00",
            "referenced_message": {"id": "9", "author": {"id": "2", "username": "ann"}, "content": "hello"},
            "attachments": [{"filename": "cat.png", "size": 10, "url": "https://cdn/cat.png", "content_type": "image/png",
                "proxy_url": "https://media/cat.png?ex=1", "width": 1440, "height": 540},
                {"filename": "clip.mp4", "size": 99, "url": "https://cdn/clip.mp4", "content_type": "video/mp4",
                "proxy_url": "https://media/clip.mp4", "width": 1920, "height": 1080}],
            "reactions": [
                {"emoji": {"id": null, "name": "👍"}, "count": 2, "me": true},
                {"emoji": {"id": "5", "name": "pog"}, "count": 1, "me": false},
            ],
        }))
        .unwrap();
        assert_eq!(message.author, "Captain");
        assert!(message.edited && message.editable);
        assert_eq!(
            message.edited_at,
            iso_ms("2026-10-06T10:00:00.000000+00:00"),
            "when, for the tip on its mark"
        );
        assert_eq!(
            message.reply,
            Some(Reply::Message {
                id: "9".into(),
                author_id: "2".into(),
                author: "ann".into(),
                content: "hello".into()
            })
        );
        assert!(message.attachments[0].image);
        assert_eq!(
            message.attachments[0].preview_url.as_deref(),
            Some("https://media/cat.png?ex=1&format=webp&quality=lossless&width=550&height=206")
        );
        assert_eq!(
            message.attachments[0].view_url.as_deref(),
            Some("https://media/cat.png?ex=1&format=webp&quality=lossless&width=1440&height=540"),
            "a small image isn't enlarged"
        );
        // A video plays from the file, its poster from the media proxy.
        let video = &message.attachments[1];
        assert!(!video.image);
        assert_eq!(video.video_url.as_deref(), Some("https://cdn/clip.mp4"));
        assert_eq!(
            video.preview_url.as_deref(),
            Some("https://media/clip.mp4?format=webp&width=550&height=309")
        );
        assert_eq!(video.dimensions, Some((1920, 1080)));
        assert_eq!(message.attachments[0].video_url, None);
        assert_eq!(message.reactions[1].key, ":pog:");
        assert_eq!(message.reactions[1].emoji, "pog:5");
        assert_eq!(message.timestamp(), 1_730_014_552);

        let mut message = message;
        message.react("👍", "👍", false, true, false, None);
        assert_eq!(
            (message.reactions[0].count, message.reactions[0].me),
            (1, false)
        );
        message.react("pog", "pog:5", false, false, false, None);
        message.react(":pog:", "pog:5", false, false, false, None);
        assert_eq!(message.reactions.len(), 1);
        // Two emoji of one name are two reactions, and one renamed is still
        // the one it was.
        message.react(":pog:", "pog:5", false, false, true, None);
        message.react(":pog:", "pog:7", false, false, true, None);
        message.react(":pogs:", "pogs:5", false, false, true, None);
        assert_eq!(
            message.reactions[1..]
                .iter()
                .map(|reaction| (reaction.emoji.as_str(), reaction.count))
                .collect::<Vec<_>>(),
            [("pog:5", 2), ("pog:7", 1)]
        );
        message.reactions.truncate(1);

        // This account's reaction counts once, however often the gateway
        // says it was added or removed.
        message.react("👍", "👍", false, true, true, None);
        message.react("👍", "👍", false, true, true, None);
        assert_eq!(
            (message.reactions[0].count, message.reactions[0].me),
            (2, true)
        );
        message.react("👍", "👍", false, true, false, None);
        message.react("👍", "👍", false, true, false, None);
        assert_eq!(
            (message.reactions[0].count, message.reactions[0].me),
            (1, false)
        );
        // Others' still count each time.
        message.react("👍", "👍", false, false, true, None);
        assert_eq!(message.reactions[0].count, 2);

        assert!(parse(&json!({"id": "1", "type": 48, "author": {"id": "1"}})).is_none());
        let from_app = |flags: u64| {
            parse(&json!({"id": "1", "type": 0, "content": "hi",
                "author": {"id": "5", "bot": true, "public_flags": flags}}))
        };
        assert!(from_app(1 << 16).unwrap().verified_bot);
        assert!(!from_app(0).unwrap().verified_bot);
        let deleted = parse(
            &json!({"id": "1", "type": 19, "author": {"id": "1"}, "referenced_message": null}),
        );
        assert_eq!(deleted.unwrap().reply, Some(Reply::Deleted));
        // Without the field, Discord didn't look the original up.
        let unknown = parse(&json!({"id": "1", "type": 19, "author": {"id": "1"},
            "message_reference": {"channel_id": "11", "message_id": "500"}}));
        assert_eq!(
            unknown.unwrap().reply,
            Some(Reply::Unknown { id: "500".into() })
        );
    }

    /// A message's sounds come from its own list, and one its text names
    /// that isn't there still plays by its id.
    #[test]
    fn a_message_carries_the_sounds_it_names() {
        let mut value = json!({
            "id": "5", "channel_id": "3", "type": 0,
            "author": {"id": "2", "username": "ann"},
            "content": "listen <sound:10:77> <sound:0:78>",
            "soundboard_sounds": [{
                "sound_id": "77", "name": "quack", "volume": 0.5,
                "emoji_id": null, "emoji_name": "🦆", "guild_id": "10",
                "available": true
            }]
        });
        let message = parse(&value).expect("a message");
        let quack = MessageSound {
            id: "77".into(),
            name: "quack".into(),
            volume: 50,
            emoji_id: None,
            emoji_name: Some("🦆".into()),
        };
        let unnamed = MessageSound {
            id: "78".into(),
            volume: 100,
            ..MessageSound::default()
        };
        assert_eq!(message.sounds, [quack, unnamed]);
        assert_eq!(message.content, "listen <sound:10:77> <sound:0:78>");
        for quote in [Reply::quoting(&message), Reply::of(&value)] {
            let Reply::Message { content, .. } = quote else {
                panic!("a quote");
            };
            assert_eq!(content, "listen \u{1f50a} quack \u{1f50a}");
        }
        assert_eq!(without_sound_tags("a <sound:10:77>b"), "a b");
        assert_eq!(without_sound_tags(" <sound:0:1> "), "");
        for text in ["`<sound:10:77>`", "<sound:x:77>", "<sound:77>", "plain"] {
            assert_eq!(sound_tags(text), [], "{text}");
            assert_eq!(without_sound_tags(text), text);
        }
        value["soundboard_sounds"] = Value::Null;
        value["content"] = "hi".into();
        assert!(parse(&value).expect("a message").sounds.is_empty());
    }

    #[test]
    fn shows_what_a_forward_carries() {
        let message = parse(&json!({
            "id": "1300000000000000000",
            "channel_id": "11",
            "type": 0,
            "content": "",
            "author": {"id": "1", "username": "me"},
            "attachments": [],
            "embeds": [],
            "message_reference": {"type": 1, "channel_id": "12", "message_id": "9", "guild_id": "10"},
            "message_snapshots": [{"message": {
                "type": 0,
                "content": "look",
                "flags": 0,
                "attachments": [{"filename": "clip.mp4", "size": 99, "url": "https://cdn/clip.mp4",
                    "content_type": "video/mp4", "proxy_url": "https://media/clip.mp4", "width": 640, "height": 360}],
                "embeds": [],
                "sticker_items": [{"id": "7", "name": "wave", "format_type": 1}],
            }}],
        }))
        .unwrap();
        assert!(message.forwarded && !message.editable);
        assert_eq!(
            message.forward_source,
            Some(Box::new(ForwardSource {
                guild: Some("10".into()),
                channel: "12".into(),
                message: "9".into(),
            }))
        );
        assert_eq!(message.content, "look");
        assert_eq!(
            message.attachments[0].video_url.as_deref(),
            Some("https://cdn/clip.mp4")
        );
        assert_eq!(message.attachments[1].shown, Shown::Sticker);

        // A reply's reference has the default type, so it shows its own content.
        let reply = parse(&json!({
            "id": "1", "type": 19, "content": "mine", "author": {"id": "1"},
            "message_reference": {"type": 0, "message_id": "9"},
            "referenced_message": {"id": "9", "author": {"id": "2"}, "content": "theirs"},
        }))
        .unwrap();
        assert!(!reply.forwarded);
        assert_eq!(reply.content, "mine");
    }

    #[test]
    fn tells_who_used_which_command_an_apps_answer_answers() {
        let answer = |kind: u64, extra: Value| {
            let mut value = json!({"id": "900", "type": kind, "channel_id": "11",
                "author": {"id": "5", "username": "app", "bot": true}, "content": "Done"});
            value
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            parse(&value).unwrap()
        };
        let alice = json!({"id": "1", "username": "alice", "global_name": "Alice"});
        // A slash command, with its subcommand.
        let slash = answer(
            20,
            json!({"interaction_metadata": {"id": "901", "type": 2,
            "name": "config set", "command_type": 1, "user": alice,
            "authorizing_integration_owners": {"0": "10"}}}),
        );
        let interaction = slash.interaction.unwrap();
        assert_eq!(
            (
                interaction.user_id.as_str(),
                interaction.user.as_str(),
                interaction.name.as_deref(),
                interaction.command_type
            ),
            ("1", "Alice", Some("config set"), Some(CHAT_INPUT))
        );
        assert!(slash.reply.is_none());
        // Only the deprecated object.
        let old = answer(
            20,
            json!({"interaction": {"id": "902", "type": 2, "name": "ping",
            "user": {"id": "1", "username": "alice"}}}),
        );
        let interaction = old.interaction.unwrap();
        assert_eq!(
            (interaction.id.as_str(), interaction.user.as_str()),
            ("902", "alice")
        );
        assert_eq!(interaction.name.as_deref(), Some("ping"));
        // A user command names the person it was used on.
        let user = answer(
            23,
            json!({"interaction_metadata": {"id": "903", "type": 2,
            "name": "High five", "command_type": 2, "user": alice,
            "target_user": {"id": "2", "username": "bob", "global_name": "Bob"}}}),
        );
        let interaction = user.interaction.unwrap();
        assert_eq!(interaction.command_type, Some(USER_COMMAND));
        assert_eq!(
            interaction.target_user,
            Some(("2".to_owned(), "Bob".to_owned()))
        );
        assert!(user.reply.is_none());
        // A message command's answer quotes the message.
        let quote = answer(
            23,
            json!({"interaction_metadata": {"id": "904", "type": 2,
            "name": "Quote", "command_type": 3, "user": alice, "target_message_id": "500"},
            "message_reference": {"message_id": "500", "channel_id": "11"},
            "referenced_message": {"id": "500", "author": {"id": "2", "username": "bob"},
                "content": "Wise words"}}),
        );
        assert_eq!(
            quote.interaction.unwrap().target_message_id.as_deref(),
            Some("500")
        );
        assert!(matches!(quote.reply, Some(Reply::Message { id, .. }) if id == "500"));
        // A button's follow-up quotes the message with the button, by id
        // when Discord doesn't send it.
        let button = |id: &str| {
            answer(
                0,
                json!({"id": id, "interaction_metadata": {"id": "905", "type": 3,
                "user": alice, "interacted_message_id": "600"}}),
            )
        };
        let follow_up = button("900");
        assert!(matches!(&follow_up.reply, Some(Reply::Unknown { id }) if id == "600"));
        assert_eq!(follow_up.interaction.unwrap().name, None);
        // The message the button updated quotes nothing.
        assert!(button("600").reply.is_none());
        // A form's answer names the command that opened the form.
        let form = answer(
            20,
            json!({"interaction_metadata": {"id": "906", "type": 5,
            "user": alice,
            "triggering_interaction_metadata": {"id": "907", "type": 2, "name": "feedback",
                "command_type": 1, "user": alice}}}),
        );
        let interaction = form.interaction.unwrap();
        assert_eq!(
            (interaction.id.as_str(), interaction.name.as_deref()),
            ("906", Some("feedback"))
        );
        // One a button opened quotes the button's message.
        let form = answer(
            0,
            json!({"interaction_metadata": {"id": "908", "type": 5,
            "user": alice,
            "triggering_interaction_metadata": {"id": "909", "type": 3, "user": alice,
                "interacted_message_id": "600"}}}),
        );
        assert_eq!(form.interaction.unwrap().name, None);
        assert!(matches!(&form.reply, Some(Reply::Unknown { id }) if id == "600"));
    }

    #[test]
    fn tells_an_answer_only_this_account_sees_and_one_still_to_come() {
        let answer = |flags: u64| {
            parse(&json!({
                "id": "5", "channel_id": "2", "type": 20, "content": "", "flags": flags,
                "author": {"id": "9", "username": "Status Bot", "bot": true},
                "interaction_metadata": {"id": "7", "type": 2, "user": {"id": "1"}},
            }))
            .unwrap()
        };
        let thinking = answer(EPHEMERAL | LOADING);
        assert!(thinking.ephemeral && thinking.loading);
        let answered = answer(EPHEMERAL);
        assert!(answered.ephemeral && !answered.loading);
        let public = answer(LOADING);
        assert!(!public.ephemeral && public.loading);
        let plain = answer(0);
        assert!(!plain.ephemeral && !plain.loading);
    }

    #[test]
    fn reads_a_voice_messages_length_and_waveform() {
        let voice = |flags: u64, recording: Value| {
            parse(&json!({
                "id": "1", "type": 0, "content": "", "author": {"id": "2"}, "flags": flags,
                "attachments": [recording],
            }))
            .unwrap()
            .voice
        };
        let recording = json!({
            "filename": "voice-message.ogg", "size": 36000, "url": "https://cdn/v.ogg",
            "content_type": "audio/ogg", "duration_secs": 5.48, "waveform": "AAh/gP8=",
        });
        assert_eq!(
            voice(1 << 13, recording.clone()),
            Some(VoiceMessage {
                duration_ms: 5480,
                waveform: [0, 8, 127, 128, 255].into(),
            })
        );
        // Without the flag, an Ogg file is a file.
        assert_eq!(voice(0, recording), None);
        // A waveform that isn't base64 shows flat; one too long is cut.
        let long = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, [9; 300]);
        let odd = voice(
            1 << 13,
            json!({"filename": "a.ogg", "url": "https://cdn/a.ogg", "waveform": "!", "duration_secs": 1}),
        )
        .unwrap();
        assert_eq!((odd.duration_ms, odd.waveform.len()), (1000, 0));
        let cut = voice(
            1 << 13,
            json!({"filename": "a.ogg", "url": "https://cdn/a.ogg", "waveform": long}),
        )
        .unwrap();
        assert_eq!((cut.duration_ms, cut.waveform.len()), (0, 256));
    }

    #[test]
    fn forwards_what_discord_forwards() {
        let forwardable = |extra: Value| {
            let mut value = json!({"id": "1", "type": 0, "content": "hi", "author": {"id": "1"}});
            value
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            parse(&value).unwrap().forwardable
        };
        assert!(forwardable(json!({})));
        assert!(forwardable(json!({"type": 19, "referenced_message": null})));
        // A forward, a voice message and an @silent one forward again.
        assert!(forwardable(
            json!({"flags": (1 << 14) | (1 << 13) | (1 << 12)})
        ));
        // An ephemeral one doesn't, nor a poll, nor a notice.
        assert!(!forwardable(json!({"flags": 1 << 6})));
        assert!(!forwardable(json!({"poll": {"question": {"text": "?"}}})));
        assert!(!forwardable(json!({"type": 6})));
    }

    #[test]
    fn reads_the_activity_a_message_tells_of() {
        let message = parse(&json!({
            "id": "1", "type": 0, "content": "", "author": {"id": "2"},
            "activity_instance": {"id": "i-5-gc-3-4"},
        }))
        .unwrap();
        assert_eq!(message.activity_instance.as_deref(), Some("i-5-gc-3-4"));
        assert!(!message.forwardable, "Discord doesn't forward it");
        let plain = parse(&json!({
            "id": "1", "type": 0, "content": "hi", "author": {"id": "2"},
        }))
        .unwrap();
        assert_eq!(plain.activity_instance, None);
    }

    #[test]
    fn reads_a_poll_and_counts_votes_on_it() {
        let mut message = parse(&json!({
            "id": "1", "type": 0, "content": "", "author": {"id": "2"},
            "poll": {
                "question": {"text": "Lunch?"},
                "answers": [
                    {"answer_id": 1, "poll_media": {"text": "Pizza", "emoji": {"id": null, "name": "🍕"}}},
                    {"answer_id": 2, "poll_media": {"text": "Soup", "emoji": {"id": "77", "name": ""}}},
                    {"answer_id": 3, "poll_media": {"text": "Salad"}},
                ],
                "expiry": "2026-10-20T12:00:00.000000+00:00",
                "allow_multiselect": true,
                "layout_type": 1,
                "results": {"is_finalized": false, "answer_counts": [
                    {"id": 1, "count": 3, "me_voted": true},
                    {"id": 3, "count": 1, "me_voted": false},
                ]},
            },
        }))
        .unwrap();
        assert!(!message.editable, "a poll stays as it was sent");
        let poll = message.poll.as_ref().unwrap();
        assert_eq!(poll.question, "Lunch?");
        assert!(poll.multiselect && poll.counted && !poll.finalized);
        let expiry = iso_ms("2026-10-20T12:00:00Z").unwrap();
        assert_eq!(poll.expiry, Some(expiry));
        assert!(!poll.closed(expiry - 1));
        assert!(poll.closed(expiry));
        let answers: Vec<_> = poll
            .answers
            .iter()
            .map(|answer| {
                (
                    answer.id,
                    answer.text.as_str(),
                    answer.emoji.clone(),
                    answer.votes,
                    answer.me,
                )
            })
            .collect();
        assert_eq!(
            answers,
            [
                (1, "Pizza", Some(("🍕".to_owned(), None)), 3, true),
                (
                    2,
                    "Soup",
                    Some((":77:".to_owned(), Some("77".to_owned()))),
                    0,
                    false
                ),
                (3, "Salad", None, 1, false),
            ]
        );
        message.vote(2, false, true);
        message.vote(1, true, false);
        message.vote(9, false, true);
        let poll = message.poll.as_ref().unwrap();
        assert_eq!((poll.answers[0].votes, poll.answers[0].me), (2, false));
        assert_eq!(poll.answers[1].votes, 1);
    }

    #[test]
    fn tells_of_a_closed_poll_and_its_winner() {
        let notice = |fields: Value| {
            parse(&json!({
                "id": "5", "type": 46, "content": "", "author": {"id": "2"},
                "message_reference": {"message_id": "1"},
                "embeds": [{"type": "poll_result", "fields": fields}],
            }))
            .unwrap()
            .system
            .unwrap()
        };
        let field =
            |name: &str, value: &str| json!({"name": name, "value": value, "inline": false});
        assert_eq!(
            notice(json!([
                field("poll_question_text", "Lunch?"),
                field("victor_answer_votes", "3"),
                field("total_votes", "4"),
                field("victor_answer_id", "1"),
                field("victor_answer_text", "Pizza"),
                field("victor_answer_emoji_name", "🍕"),
            ])),
            "'s poll \u{201c}Lunch?\u{201d} has closed. Winning answer: 🍕 Pizza, 3 votes (75%)."
        );
        assert_eq!(
            notice(json!([
                field("poll_question_text", "Lunch?"),
                field("total_votes", "0")
            ])),
            "'s poll \u{201c}Lunch?\u{201d} has closed. There was no winner."
        );
        assert_eq!(
            notice(json!([
                field("poll_question_text", "Lunch?"),
                field("victor_answer_votes", "2"),
                field("total_votes", "4")
            ])),
            "'s poll \u{201c}Lunch?\u{201d} has closed. The results were tied."
        );
    }

    #[test]
    fn a_closed_poll_keeps_its_winner_and_where_the_poll_is() {
        let result = parse(&json!({
            "id": "5", "type": 46, "content": "", "author": {"id": "2"},
            "message_reference": {"message_id": "1"},
            "embeds": [{"type": "poll_result", "fields": [
                {"name": "poll_question_text", "value": "Lunch?"},
                {"name": "victor_answer_votes", "value": "2"},
                {"name": "total_votes", "value": "3"},
                {"name": "victor_answer_text", "value": "Soup"},
                {"name": "victor_answer_emoji_id", "value": "77"},
                {"name": "victor_answer_emoji_name", "value": "bowl"},
                {"name": "victor_answer_emoji_animated", "value": "true"},
            ]}],
        }))
        .unwrap();
        let Some(Notice::PollClosed(closed)) = result.notice else {
            panic!("a closed poll");
        };
        assert_eq!(closed.poll.as_deref(), Some("1"));
        assert_eq!(closed.percent(), Some(67));
        assert_eq!(
            closed.winner,
            Some(PollWinner {
                text: "Soup".into(),
                emoji: Some((":bowl:".into(), Some("77".into()))),
                animated: true,
                votes: 2,
            })
        );
        // Kept on disk before the results were read, it still reads.
        assert_eq!(
            serde_json::from_value::<Notice>(json!("PollResult")).ok(),
            Some(Notice::PollResult)
        );
    }

    #[test]
    fn a_member_who_rejoined_has_no_join_time_to_be_new_by() {
        let mut names = Names::default();
        let member = |user: &str, flags: u64| {
            json!({"user": {"id": user, "username": user},
                   "joined_at": "2026-11-18T12:00:00.000000+00:00", "flags": flags})
        };
        names.learn_member("10", &member("1", 0));
        names.learn_member("10", &member("2", 1));
        assert!(names.joined_at("10", "1").is_some());
        assert_eq!(names.joined_at("10", "2"), None, "DID_REJOIN");
    }

    #[test]
    fn a_member_flagged_is_guest_is_a_guest_until_a_member_object_says_otherwise() {
        let mut names = Names::default();
        let member = |flags: Option<u64>| {
            let mut member = json!({"user": {"id": "2", "username": "bo"}});
            if let Some(flags) = flags {
                member["flags"] = json!(flags);
            }
            member
        };
        names.learn_member("10", &member(Some(1 << 4 | 1)));
        assert!(names.is_guest("10", "2") && !names.is_guest("11", "2"));
        // A member object without flags says nothing.
        names.learn_member("10", &member(None));
        assert!(names.is_guest("10", "2"));
        names.learn_member("10", &member(Some(0)));
        assert!(!names.is_guest("10", "2"));
        names.learn_member("10", &member(Some(1 << 4)));
        names.forget_member("10", "2");
        assert!(!names.is_guest("10", "2"));
    }

    #[test]
    fn learns_the_author_a_reply_quotes() {
        let mut names = Names::default();
        names.learn_message(
            None,
            &json!({
                "id": "1", "type": 19, "author": {"id": "1", "username": "me"},
                "referenced_message": {
                    "id": "9", "author": {"id": "2", "username": "ann", "avatar": "abc"},
                    "content": "hello",
                },
            }),
        );
        assert!(
            names
                .avatar(None, "2")
                .ends_with("/avatars/2/abc.webp?size=128")
        );
    }

    #[test]
    fn someone_new_posting_keeps_the_names_version() {
        let mut names = Names::default();
        let post = |nick: Option<&str>| {
            json!({
                "author": {"id": "7", "username": "ann", "global_name": "Ann", "avatar": "a"},
                "member": {"roles": ["30"], "nick": nick},
                "mentions": [{"id": "8", "username": "bo", "member": {"roles": ["31"]}}],
            })
        };
        names.learn_message(Some("10"), &post(None));
        assert_eq!(names.version(), 0);
        assert_eq!(names.roles("10", "7"), ["30"]);
        assert_eq!(names.roles("10", "8"), ["31"]);
        names.learn_message(Some("10"), &post(None));
        assert_eq!(names.version(), 0);
        // What they're shown by changing does.
        names.learn_message(Some("10"), &post(Some("Annie")));
        assert_eq!(names.version(), 1);
        assert_eq!(names.name("10", "7"), Some("Annie"));
    }

    #[test]
    fn larpcord_shows_an_own_account_by_its_look_everywhere_names_go() {
        let mut names = Names::default();
        names.learn_user(
            &json!({"id": "9301", "username": "me", "global_name": "Me", "avatar": "m"}),
        );
        let before = names.version();
        crate::larp::set(vec![(
            "9301".into(),
            crate::larp::Look {
                name: Some("Larp Lord".into()),
                username: Some("larp_lord".into()),
                avatar: Some("https://example.com/lord.png".into()),
                decoration: None,
            },
        )]);
        assert_ne!(names.version(), before, "what showed is out of date");
        assert_eq!(names.user_name("9301"), Some("Larp Lord"));
        assert_eq!(names.name("10", "9301"), Some("Larp Lord"));
        assert_eq!(names.username("9301"), Some("larp_lord"));
        assert_eq!(
            names.avatar(Some("10"), "9301"),
            "https://example.com/lord.png"
        );
        crate::larp::set(Vec::new());
        assert_eq!(names.user_name("9301"), Some("Me"));
        assert!(names.avatar(None, "9301").contains("/avatars/9301/m"));
    }

    #[test]
    fn disguise_and_local_avatars_change_what_names_give() {
        use crate::people_plus as plus;
        let mut names = Names::default();
        names.learn_user(
            &json!({"id": "9201", "username": "ann", "global_name": "Ann", "avatar": "a"}),
        );
        names.learn_user(
            &json!({"id": "9202", "username": "bob", "global_name": "Bob", "avatar": "b"}),
        );
        plus::set_on(true, true, true, true, false);
        let before = names.version();
        plus::DISGUISES.set("9201", "9202");
        assert_ne!(names.version(), before, "what showed is out of date");
        assert_eq!(names.user_name("9201"), Some("Bob"));
        assert_eq!(names.name("10", "9201"), Some("Bob"));
        assert!(names.avatar(None, "9201").contains("/avatars/9202/b"));
        plus::DISGUISES.set("9201", "");
        assert_eq!(names.user_name("9201"), Some("Ann"));
        plus::AVATARS.set("9201", "https://i.imgur.com/ann.gif");
        assert_eq!(
            names.avatar(Some("10"), "9201"),
            "https://i.imgur.com/ann.gif"
        );
        plus::AVATARS.set("9201", "");
        assert!(names.avatar(None, "9201").contains("/avatars/9201/a"));
    }

    #[test]
    fn prefers_server_avatars() {
        let mut names = Names::default();
        names.learn_user(&json!({"id": "2", "username": "ann", "avatar": "abc"}));
        names.learn_member("10", &json!({"user_id": "2", "avatar": "def"}));
        assert!(
            names
                .avatar(None, "2")
                .ends_with("/avatars/2/abc.webp?size=128")
        );
        assert!(
            names
                .avatar(Some("10"), "2")
                .ends_with("/guilds/10/users/2/avatars/def.webp?size=128")
        );
        assert!(
            names
                .avatar(Some("11"), "2")
                .ends_with("/avatars/2/abc.webp?size=128")
        );
        // A mention without the avatar keeps it; null removes it.
        names.learn_user(&json!({"id": "2", "username": "ann"}));
        assert!(names.avatar(None, "2").contains("/avatars/2/"));
        names.learn_user(&json!({"id": "2", "username": "ann", "avatar": null}));
        assert!(names.avatar(None, "2").contains("/embed/avatars/"));
    }

    #[test]
    fn reads_iso_times() {
        assert_eq!(iso_ms("2026-10-06T14:05:00+00:00"), Some(1_791_295_500_000));
        assert_eq!(iso_ms("2026-10-06T14:05:00.25Z"), Some(1_791_295_500_250));
        assert_eq!(
            iso_ms("2026-10-06T16:05:00.000000+02:00"),
            Some(1_791_295_500_000)
        );
        assert_eq!(iso_ms("soon"), None);
        assert_eq!(
            snowflake_ms(&snowflake_at(1_791_295_500_000).to_string()),
            1_791_295_500_000
        );
    }

    #[test]
    fn renders_mentions_emoji_and_times() {
        let mut names = Names::default();
        names.learn_message(
            Some("10"),
            &json!({
                "author": {"id": "1", "username": "me"},
                "mentions": [{"id": "2", "username": "ann", "global_name": "Ann", "member": {"nick": "Annie"}}],
            }),
        );
        let server = Server {
            id: "10".into(),
            role_names: HashMap::from([("30".into(), "Mods".into())]).into(),
            text_channels: vec![ready::Channel {
                id: "11".into(),
                name: "general".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(
            names.render(
                Some(&server),
                "<@2> <@!1> <@&30> in <#11> <:pog:5> <a:dance:6> <t:1791295500:t> <@9> a < b"
            ),
            format!(
                "@Annie @me @Mods in #general :pog: :dance: {} <@9> a < b",
                local(1_791_295_500).format("%H:%M")
            )
        );
        // Commands, the server's pages and a game's profile, as Discord's
        // reference writes them; anything else stays as typed.
        assert_eq!(
            names.render(
                Some(&server),
                "</airhorn:816437322781949972> </foo group bar:12> <id:customize> <id:browse> <id:guide> <id:linked-roles:5> <@$14> <id:nope> </x:y>"
            ),
            "/airhorn /foo group bar Channels & Roles Browse Channels Server Guide Linked Roles @game <id:nope> </x:y>"
        );
        assert_eq!(
            custom_emoji("<:pog:5> <a:dance:6> <:pog:5> <@2> <:bad:x> `<:x:>`"),
            [
                CustomEmoji {
                    name: "pog".into(),
                    id: "5".into(),
                    animated: false
                },
                CustomEmoji {
                    name: "dance".into(),
                    id: "6".into(),
                    animated: true
                },
            ]
        );
        // Code shows its tags, as does one after a backslash, and no
        // @everyone in it is a mention. A stray backtick is no code.
        for text in [
            "`<@2> @everyone <:pog:5>`",
            "```\n<@2> @here\n```",
            "`` a`<@2> ``",
            "\\<@2> \\<:pog:5>",
        ] {
            assert_eq!(
                names.render_mentions(Some(&server), text),
                (text.to_owned(), vec![])
            );
            assert_eq!(custom_emoji(text), []);
        }
        assert_eq!(names.render(Some(&server), "it`s <@2>"), "it`s @Annie");
        // Two emoji of one name are told apart.
        assert_eq!(
            names.render(None, "<:pog:5><:pog:7> <:pog:5><a:hi:8><:pog:7>"),
            ":pog::pog~1: :pog::hi::pog~1:"
        );
        // So they are from those of the message's other texts.
        let known = ["5", "7"].map(|id| ("pog".to_owned(), id.to_owned()));
        assert_eq!(
            names
                .render_mentions_among(None, "<:pog:7> <:pog:9>", &known)
                .0,
            ":pog~1: :pog~2:"
        );
        assert!(names.knows_member("10", "2") && !names.knows_member("10", "1"));
        // Those with no name yet, to ask for: no role, game, or one in code.
        assert_eq!(
            names.unnamed("10", "<@9> <@2> <@!8> `<@7>` \\<@6> <@&5> <@$4> <@x> <@>"),
            [9, 8]
        );
        // A sound's tag, `<sound:GUILD:SOUND>`, shows as the text it is.
        assert_eq!(
            names.render_mentions(None, "hi <sound:0:77>"),
            ("hi <sound:0:77>".to_owned(), vec![])
        );
        let mention = |text: &str, target, at: &[usize]| Mention {
            text: text.into(),
            target,
            at: at.to_vec(),
        };
        assert_eq!(
            names.render_mentions(Some(&server), "<@2> and <@!2>, <@&30>, <#11> <@x"),
            (
                "@Annie and @Annie, @Mods, #general <@x".to_owned(),
                vec![
                    mention("@Annie", MentionTarget::User("2".into()), &[0, 11]),
                    mention("@Mods", MentionTarget::Role("30".into()), &[19]),
                    mention("#general", MentionTarget::Channel("11".into()), &[26])
                ]
            )
        );
        // A game's profile shows as `@game` and is no user's mention, and
        // neither it nor one of the server's pages loses its tag.
        let tag = |tag: &str| MentionTarget::Tag(tag.into());
        assert_eq!(
            names.render_mentions(Some(&server), "<@$1234> <id:guide>"),
            (
                "@game Server Guide".to_owned(),
                vec![
                    mention("@game", tag("<@$1234>"), &[0]),
                    mention("Server Guide", tag("<id:guide>"), &[6]),
                ]
            )
        );
        // A channel or role the server doesn't list keeps its tag alone.
        assert_eq!(
            names.render_mentions(Some(&server), "<#99> <@&98>"),
            (
                "#unknown @unknown-role".to_owned(),
                vec![
                    mention("#unknown", tag("<#99>"), &[0]),
                    mention("@unknown-role", tag("<@&98>"), &[9]),
                ]
            )
        );
        assert_eq!(
            names.render_mentions(None, "<#11>"),
            (
                "#unknown".to_owned(),
                vec![mention("#unknown", tag("<#11>"), &[0])]
            )
        );
        assert_eq!(
            names.render_mentions(
                Some(&server),
                "@here <@2>@everyone x@everyones \\@here @heresy"
            ),
            (
                "@here @Annie@everyone x@everyones \\@here @heresy".to_owned(),
                vec![
                    mention("@here", MentionTarget::Everyone, &[0, 41]),
                    mention("@Annie", MentionTarget::User("2".into()), &[6]),
                    mention("@everyone", MentionTarget::Everyone, &[12, 23]),
                ]
            )
        );
        // A timestamp and an app's command are mentions too, which the
        // window draws on a pill: the time with its full date over it, the
        // command written in the composer when clicked.
        let (rendered, found) =
            names.render_mentions(None, "<t:1791295500:R> then </role add:77> <t:1791295500>");
        assert_eq!(
            found.iter().map(|found| &found.target).collect::<Vec<_>>(),
            [
                &MentionTarget::Time {
                    seconds: 1_791_295_500,
                    style: 'R'
                },
                &MentionTarget::Command("role add:77".into()),
                &MentionTarget::Time {
                    seconds: 1_791_295_500,
                    style: 'f'
                },
            ]
        );
        assert_eq!(
            &rendered[found[1].at[0]..],
            "/role add ".to_owned() + &found[2].text
        );
        names.learn_member("10", &json!({"user_id": "2", "roles": ["30"]}));
        names.learn_member("10", &json!({"user_id": "3", "roles": ["31"]}));
        assert_eq!(names.members_with_role("10", "30"), ["2"]);
    }

    /// A name's own marks were read as italics where the text goes without
    /// its mentions' places, such as a notification's: "@_Ann_" lost them.
    #[test]
    fn a_names_marks_are_escaped_where_no_mention_says_its_place() {
        let mut names = Names::default();
        names.learn_message(
            None,
            &json!({"author": {"id": "2", "username": "ann", "global_name": "_Ann_"}}),
        );
        assert_eq!(names.render(None, "hi <@2>"), "hi @\\_Ann\\_");
        assert_eq!(names.render_mentions(None, "hi <@2>").0, "hi @_Ann_");
    }

    #[test]
    fn a_servers_version_changes_with_its_members_and_users_alone() {
        let mut names = Names::default();
        names.learn_member(
            "1",
            &json!({"user": {"id": "5", "username": "sam"}, "nick": "Sam"}),
        );
        names.learn_member(
            "2",
            &json!({"user": {"id": "5", "username": "sam"}, "nick": "Sammy"}),
        );
        let (one, two) = (names.version_in("1"), names.version_in("2"));
        names.learn_member(
            "2",
            &json!({"user": {"id": "5", "username": "sam"}, "nick": "S"}),
        );
        assert_eq!(names.version_in("1"), one, "another server's nickname");
        assert!(names.version_in("2") > two, "its own");
        let (one, dm) = (names.version_in("1"), names.version_in(""));
        names.learn_user(&json!({"id": "5", "username": "sam", "global_name": "Samuel"}));
        assert!(
            names.version_in("1") > one,
            "a user's own name shows everywhere"
        );
        assert!(names.version_in("") > dm, "in DMs too");
        names.forget_member("1", "5");
        assert!(names.version_in("1") > one + 1, "one who left");
    }

    #[test]
    fn the_version_changes_only_with_what_names_show() {
        let mut names = Names::default();
        let ann = json!({"id": "2", "username": "ann", "avatar": "abc"});
        names.learn_user(&ann);
        let learned = names.version();
        assert_eq!(learned, 0, "someone new changes nothing shown");
        names.learn_user(&ann);
        names.learn_member("10", &json!({"user": ann, "nick": null, "roles": []}));
        let member = names.version();
        assert!(
            member > learned,
            "a server profile, though without a nickname"
        );
        names.learn_member("10", &json!({"user": ann, "nick": null, "roles": []}));
        assert_eq!(names.version(), member, "the same again");
        names.learn_member("10", &json!({"user_id": "2", "nick": "Annie", "roles": []}));
        assert!(names.version() > member, "a nickname");
    }

    #[test]
    fn learns_decorations_nameplates_and_styles_and_keeps_them_over_partial_users() {
        let mut names = Names::default();
        let ann = json!({
            "id": "2", "username": "ann",
            "avatar_decoration_data": {"asset": "a_x", "sku_id": "77", "expires_at": null},
            "collectibles": {"nameplate": {"sku_id": "88", "asset": "nameplates/x/",
                                           "label": "X", "palette": "teal"}},
            "display_name_styles": {"font_id": 3, "effect_id": 2, "colors": [16711680, 255]},
        });
        names.learn_user(&ann);
        assert!(
            names
                .decoration(None, "2")
                .unwrap()
                .ends_with("/collectibles-shop/77/static")
        );
        let plate = names.nameplate(None, "2").unwrap();
        assert_eq!(plate.colors, Some([0x086460, 0x7deed7]));
        assert!(plate.picture.ends_with("/collectibles-shop/88/static"));
        let style = names.style(None, "2").unwrap();
        assert_eq!((style.font, style.effect), (3, 2));
        assert_eq!(style.colors(), [0xff0000, 0x0000ff]);
        assert_eq!(names.decoration(None, "3"), None);
        // A partial user, such as a mention in a message, says nothing.
        names.learn_user(&json!({"id": "2", "username": "ann"}));
        assert!(names.decoration(None, "2").is_some() && names.nameplate(None, "2").is_some());
        assert!(names.style(None, "2").is_some());
        // They survive being saved and restored.
        let saved = serde_json::to_string(&names.saving()).unwrap();
        let restored = Names::restore(serde_json::from_str(&saved).unwrap());
        assert_eq!(restored.decoration(None, "2"), names.decoration(None, "2"));
        assert_eq!(restored.nameplate(None, "2"), names.nameplate(None, "2"));
        assert_eq!(restored.style(None, "2"), names.style(None, "2"));
        // Null takes them off; so does no nameplate among the collectibles.
        names.learn_user(
            &json!({"id": "2", "username": "ann", "avatar_decoration_data": null,
            "collectibles": {}, "display_name_styles": null}),
        );
        assert_eq!(names.decoration(None, "2"), None);
        assert_eq!(names.nameplate(None, "2"), None);
        assert_eq!(names.style(None, "2"), None);
    }

    /// What's saved between two whole saves: the people learned since, and
    /// what went of them.
    #[test]
    fn those_seen_since_a_save_renew_it() {
        let mut names = Names::default();
        let ann = |nick: Option<&str>, avatar: Option<&str>| {
            json!({"user": {"id": "2", "username": "ann", "avatar": avatar},
                "nick": nick, "roles": ["30"]})
        };
        names.learn_member("10", &ann(Some("Annie"), Some("a")));
        names.learn_member(
            "10",
            &json!({"user": {"id": "3", "username": "bob"},
            "nick": "Bobby", "roles": ["30"]}),
        );
        names.learn_member(
            "10",
            &json!({"user": {"id": "4", "username": "cid"},
            "nick": "Cid", "roles": []}),
        );
        let whole = serde_json::to_string(&names.saving()).unwrap();
        let ticks = names.ticks();
        assert!(names.seen_since(ticks).is_empty());

        // Someone changed, someone left and someone is new.
        names.learn_member("10", &ann(None, None));
        names.forget_member("10", "4");
        names.learn_user(&json!({"id": "5", "username": "dan", "bot": true}));
        let people = names.seen_since(ticks);
        assert_eq!(people, HashSet::from([2, 4, 5]));
        let names = RwLock::new(names);
        let latest =
            serde_json::to_string(&Names::saving_people(&names, Some(people.clone()))).unwrap();
        assert!(!latest.contains("Bobby"), "only theirs");

        let mut saved: SavedNames = serde_json::from_str(&whole).unwrap();
        let people: Vec<u64> = people.into_iter().collect();
        saved.renew(&people, serde_json::from_str(&latest).unwrap());
        let restored = Names::restore(saved);
        let names = names.into_inner().unwrap();
        for user in ["2", "3", "4", "5"] {
            assert_eq!(restored.name("10", user), names.name("10", user), "{user}");
            assert_eq!(restored.roles("10", user), names.roles("10", user));
        }
        assert_eq!(restored.avatars, names.avatars);
        assert_eq!(restored.members, names.members);
        assert_eq!(restored.bots, names.bots);
    }

    #[test]
    fn what_a_member_equips_for_a_server_wins_there_alone() {
        let mut names = Names::default();
        names.learn_user(&json!({"id": "2", "username": "ann",
            "avatar_decoration_data": {"asset": "a", "sku_id": "77"},
            "display_name_styles": {"font_id": 11, "effect_id": 1, "colors": [1]}}));
        names.learn_member(
            "10",
            &json!({"user": {"id": "2", "username": "ann"}, "roles": [],
            "avatar_decoration_data": {"asset": "b", "sku_id": "78"},
            "collectibles": {"nameplate": {"sku_id": "90", "palette": "sky"}},
            "display_name_styles": {"font_id": 4, "effect_id": 3, "colors": [2]}}),
        );
        let ends = |url: Option<Arc<str>>, sku: &str| {
            url.is_some_and(|url| url.ends_with(&format!("/collectibles-shop/{sku}/static")))
        };
        assert!(
            ends(names.decoration(Some("10"), "2"), "78"),
            "the server's"
        );
        assert!(
            ends(names.decoration(Some("11"), "2"), "77"),
            "elsewhere, their own"
        );
        assert!(ends(names.decoration(None, "2"), "77"));
        assert_eq!(
            names.nameplate(Some("10"), "2").unwrap().colors,
            Some([0x0080b7, 0x56ccff])
        );
        assert_eq!(names.nameplate(Some("11"), "2"), None);
        assert_eq!(names.style(Some("10"), "2").unwrap().font, 4);
        assert_eq!(names.style(None, "2").unwrap().font, 11);
        // A member object that leaves them out changes nothing; null takes
        // the server's off, so their own show again.
        names.learn_member("10", &json!({"user_id": "2", "roles": []}));
        assert!(ends(names.decoration(Some("10"), "2"), "78"));
        let saved = serde_json::to_string(&names.saving()).unwrap();
        let restored = Names::restore(serde_json::from_str(&saved).unwrap());
        assert!(ends(restored.decoration(Some("10"), "2"), "78"));
        assert_eq!(
            restored.style(Some("10"), "2"),
            names.style(Some("10"), "2")
        );
        names.learn_member(
            "10",
            &json!({"user_id": "2", "roles": [],
            "avatar_decoration_data": null, "display_name_styles": null}),
        );
        assert!(ends(names.decoration(Some("10"), "2"), "77"));
        assert_eq!(names.style(Some("10"), "2").unwrap().font, 11);
        names.forget_member("10", "2");
        assert_eq!(names.nameplate(Some("10"), "2"), None);
    }

    /// Members with the same roles hold one list, also once read back, and a
    /// list nobody has any more goes in time.
    #[test]
    fn members_with_the_same_roles_share_one_list() {
        let mut names = Names::default();
        let member = |user: &str, roles: &[&str]| json!({"user": {"id": user}, "roles": roles});
        names.learn_member("10", &member("1", &["5", "6"]));
        names.learn_member("10", &member("2", &["5", "6"]));
        names.learn_member("10", &member("3", &["5"]));
        let shared = |names: &Names| {
            Arc::ptr_eq(
                &names.shared_roles("10", "1").unwrap(),
                &names.shared_roles("10", "2").unwrap(),
            )
        };
        assert!(shared(&names));
        assert_eq!(names.role_lists.len(), 2);
        let saved = serde_json::to_vec(&names.saving()).unwrap();
        let read = Names::restore(serde_json::from_slice(&saved).unwrap());
        assert!(shared(&read));
        assert_eq!(read.roles("10", "3"), ["5"]);
        for n in 0..SPARE_ROLE_LISTS * 2 {
            names.learn_member("10", &member("3", &[n.to_string().as_str()]));
        }
        assert!(names.role_lists.len() <= names.roles.len() + SPARE_ROLE_LISTS + 1);
        assert!(shared(&names));
    }

    #[test]
    fn forgets_those_learned_longest_ago_once_there_are_too_many() {
        let mut names = Names::default();
        let person = |n: usize| json!({"id": n.to_string(), "username": format!("p{n}")});
        names.learn_member(
            "10",
            &json!({"user": person(0), "nick": "Zero", "roles": []}),
        );
        names.learn_user(&person(1));
        for n in 2..=KEPT_PEOPLE {
            names.learn_user(&person(n));
            if n == KEPT_PEOPLE / 2 {
                // Shown, as in a member list, so kept.
                assert_eq!(names.name("10", "0"), Some("Zero"));
            }
        }
        let version = names.version();
        names.learn_user(&person(KEPT_PEOPLE + 1));
        assert_eq!(names.version(), version, "what was shown with them stays");
        assert!(names.seen.len() <= KEPT_PEOPLE * 3 / 4 + 1);
        assert_eq!(names.user_name("1"), None, "learned first");
        assert_eq!(names.name("10", "0"), Some("Zero"));
        assert!(names.knows_member("10", "0"));
        assert!(names.user_name(&KEPT_PEOPLE.to_string()).is_some());
        let saved = serde_json::to_vec(&names.saving()).unwrap();
        let restored = Names::restore(serde_json::from_slice(&saved).unwrap());
        assert_eq!(restored.users.len(), names.users.len());
    }

    #[test]
    fn knows_bots_from_any_full_user_object_and_keeps_them() {
        let mut names = Names::default();
        names.learn_user(&json!({"id": "2", "username": "helper", "bot": true}));
        names.learn_user(&json!({"id": "3", "username": "ann"}));
        // A partial user object says nothing of it.
        names.learn_member("10", &json!({"user": {"id": "2"}, "roles": []}));
        assert!(names.is_bot("2"));
        assert!(!names.is_bot("3"));
        let saved = serde_json::to_vec(&names.saving()).unwrap();
        let restored = Names::restore(serde_json::from_slice(&saved).unwrap());
        assert!(restored.is_bot("2"));
        names.learn_user(&json!({"id": "2", "username": "helper", "bot": false}));
        assert!(!names.is_bot("2"));
    }

    #[test]
    fn learns_server_tags_and_keeps_them_across_partial_objects() {
        let mut names = Names::default();
        let wears = |enabled: bool| {
            json!({"id": "2", "username": "ann", "primary_guild": {
                "identity_guild_id": "10", "identity_enabled": enabled,
                "tag": "CODE", "badge": "abc123"}})
        };
        names.learn_user(&wears(true));
        let tag = names.server_tag("2").unwrap();
        assert_eq!(&*tag.text, "CODE");
        assert_eq!(tag.guild, NonZeroU64::new(10), "its card opens its server");
        assert!(
            tag.badge
                .as_deref()
                .unwrap()
                .ends_with("/clan-badges/10/abc123.png?size=32")
        );
        assert_eq!(names.server_tag("3"), None);

        // A partial user object, as a mention's, says nothing of it.
        names.learn_user(&json!({"id": "2"}));
        assert!(names.server_tag("2").is_some());

        // It survives a restart.
        let saved = serde_json::to_vec(&names.saving()).unwrap();
        let restored = Names::restore(serde_json::from_slice(&saved).unwrap());
        assert_eq!(restored.server_tag("2"), names.server_tag("2"));
        // Names saved before tags kept their server still show them, without
        // it, until the next user objects bring it.
        let earlier = json!({
            "users": [], "nicknames": [], "members": [], "avatars": [],
            "member_avatars": [], "roles": [], "tags": [["2", "CODE", null]]});
        let mut restored = Names::restore(serde_json::from_value(earlier).unwrap());
        let old = restored.server_tag("2").expect("an older saved tag");
        assert_eq!((&*old.text, old.guild), ("CODE", None));
        restored.learn_user(&wears(true));
        assert_eq!(restored.server_tag("2"), names.server_tag("2"));

        // Leaving it off, or taking it away, removes it, and redraws them.
        let version = names.version();
        names.learn_user(&wears(false));
        assert_eq!(names.server_tag("2"), None);
        assert!(names.version() > version);
        names.learn_user(&wears(true));
        names.learn_user(&json!({"id": "2", "primary_guild": null}));
        assert_eq!(names.server_tag("2"), None);

        // Nor does one who hasn't taken up their server's changed tag wear it.
        names.learn_user(&wears(true));
        names.learn_user(&json!({"id": "2", "primary_guild": {
            "identity_guild_id": "10", "identity_enabled": null, "tag": "OLD"}}));
        assert_eq!(names.server_tag("2"), None);

        // A server without a badge, or one with no text, shows as it can.
        names.learn_user(&json!({"id": "2", "primary_guild": {
            "identity_guild_id": "10", "identity_enabled": true, "tag": "AB", "badge": null}}));
        assert_eq!(names.server_tag("2").unwrap().badge, None);
        names.learn_user(&json!({"id": "2", "primary_guild": {
            "identity_guild_id": "10", "identity_enabled": true, "tag": " "}}));
        assert_eq!(names.server_tag("2"), None);
    }

    #[test]
    fn a_nickname_that_draws_nothing_gives_way_to_their_name() {
        let post = json!({
            "id": "5", "channel_id": "11", "type": 0, "content": "hi",
            "author": {"id": "2", "username": "ann"},
            "member": {"nick": "\u{3164}", "roles": []},
        });
        assert_eq!(parse(&post).unwrap().author, "ann");
        let mut names = Names::default();
        names.learn_member(
            "10",
            &json!({"nick": "\u{3164}", "roles": [], "user": {"id": "2", "username": "ann"}}),
        );
        assert_eq!(names.name("10", "2"), Some("ann"));
        assert_eq!(names.nickname("10", "2"), Some("\u{3164}"), "to edit it");
    }

    #[test]
    fn learns_roles_for_name_colours() {
        let mut names = Names::default();
        names.learn_member("10", &json!({"user_id": "2", "roles": ["30", "31"]}));
        let server = Server {
            id: "10".into(),
            role_colors: HashMap::from([
                ("30".into(), (1, 0x3498db)),
                ("31".into(), (2, 0xe91e63)),
            ])
            .into(),
            ..Default::default()
        };
        assert_eq!(
            server.color(names.roles("10", "2")),
            Some(0xe91e63),
            "the highest role's"
        );
        names.learn_member("10", &json!({"user_id": "2", "nick": "Annie"}));
        assert_eq!(
            names.roles("10", "2"),
            ["30", "31"],
            "kept when a member object leaves them out"
        );
        assert!(names.roles("11", "2").is_empty());
    }

    #[test]
    fn mentions_call_on_this_account_as_discord_highlights_them() {
        let me = "1";
        let message = |extra: Value| {
            let mut value = json!({"id": "500", "channel_id": "11", "type": 0,
                "author": {"id": "2", "username": "bob"}, "content": "hi"});
            value
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            parse(&value).unwrap()
        };
        let server = ServerMarks {
            roles: vec!["30".into()],
            ..Default::default()
        };
        let pings = |extra: Value| message(extra).mentions_me(me, Some(&server));
        assert!(!pings(json!({})));
        assert!(pings(
            json!({"mentions": [{"id": "1", "username": "alice"}]})
        ));
        assert!(!pings(
            json!({"mentions": [{"id": "3", "username": "carol"}]})
        ));
        assert!(pings(json!({"mention_roles": ["30"]})), "Alice's role");
        assert!(!pings(json!({"mention_roles": ["31"]})));
        assert!(pings(json!({"mention_everyone": true})));
        let reply = |author: &str| {
            json!({"type": 19, "referenced_message": {"id": "400",
                "author": {"id": author, "username": "someone"}, "content": "plan"}})
        };
        assert!(pings(reply("1")), "a reply to Alice, pinging her or not");
        assert!(!pings(reply("3")));
        // A reply to her calls on her, as Discord tints it, when it pings her
        // (which lists her in `mentions`), and not when its ping is off.
        let names = |extra: Value| message(extra).names_me(me, Some(&server));
        let ping = |content: &str| {
            let mut value = reply("1");
            value["mentions"] = json!([{"id": "1", "username": "alice"}]);
            value["content"] = json!(content);
            value
        };
        assert!(!names(reply("1")));
        assert!(names(ping("sure")), "a ping reply");
        assert!(names(ping("sure <@1>")));
        assert!(names(ping("sure <@!1>")));
        assert!(names(
            json!({"mentions": [{"id": "1", "username": "alice"}]})
        ));
        assert!(message(ping("sure")).replies_to(me));
        assert!(!message(reply("3")).replies_to(me));

        // Her settings can quiet @everyone and roles, but not her name.
        let quiet = ServerMarks {
            suppress_everyone: true,
            suppress_roles: true,
            ..server.clone()
        };
        let quieted = |extra: Value| message(extra).mentions_me(me, Some(&quiet));
        assert!(!quieted(json!({"mention_everyone": true})));
        assert!(!quieted(json!({"mention_roles": ["30"]})));
        assert!(quieted(
            json!({"mentions": [{"id": "1", "username": "alice"}]})
        ));
        // Her own messages don't call on her.
        let own = message(json!({"author": {"id": "1", "username": "alice"},
            "mention_everyone": true}));
        assert!(!own.mentions_me(me, Some(&server)));
        // A DM has no server: @everyone means nothing there.
        assert!(!message(json!({"mention_everyone": true})).mentions_me(me, None));
    }
    #[test]
    fn discords_own_account_is_official_until_a_user_says_otherwise() {
        assert!(is_official(&json!({"id": "1", "system": true})));
        assert!(is_official(&json!({"id": "1", "public_flags": 1 << 12})));
        assert!(!is_official(&json!({"id": "1", "public_flags": 64})));
        let mut names = Names::default();
        names.learn_user(&json!({"id": "1", "username": "Discord", "system": true}));
        assert!(names.is_official("1"));
        // A partial user object says nothing of it.
        names.learn_user(&json!({"id": "1"}));
        assert!(names.is_official("1"));
        names.learn_user(&json!({"id": "1", "public_flags": 0}));
        assert!(!names.is_official("1"));
        assert!(!names.is_official("2"));
    }

    #[test]
    fn an_italian_date_names_its_day_and_month_in_italian() {
        // Monday 14 December 2026, at noon UTC: the same day in any zone
        // but the furthest.
        let at = 1_797_249_600;
        let day = local(at);
        let shown = timestamp_in(at, Some("F"), at, TimestampFormat::DEFAULT, true);
        let names = shown.split_whitespace().take(3).collect::<Vec<_>>();
        if day.format("%-d").to_string() == "14" {
            assert_eq!(names, ["lunedì", "14", "dicembre"], "{shown}");
        }
        assert!(!shown.contains(','), "no comma after the day: {shown}");
        assert!(
            timestamp_in(at, Some("D"), at, TimestampFormat::DEFAULT, true)
                .ends_with("dicembre 2026")
                || day.format("%-d").to_string() != "14"
        );
        assert!(
            timestamp_at(at, Some("F"), at, TimestampFormat::DEFAULT)
                .starts_with(&day.format("%A,").to_string())
        );
    }

    #[test]
    fn timestamps_in_plain_text_become_times() {
        let at = 1_791_295_500;
        let time = timestamp(at, Some("t"));
        assert_eq!(
            render_timestamps(&format!("My 12AM is your <t:{at}:t>!")),
            format!("My 12AM is your {time}!")
        );
        assert_eq!(render_timestamps("<t:nope> and <t:1"), "<t:nope> and <t:1");
        // As Discord's client leaves them: another style, a time past 17
        // digits, or one it can't place.
        for tag in [
            "<t:1:x>",
            "<t:1:R:x>",
            "<t:123456789012345678>",
            "<t:99999999999999999>",
            "<t:+1>",
        ] {
            assert_eq!(render_timestamps(tag), tag);
        }
        assert_ne!(render_timestamps("<t:-86400:d>"), "<t:-86400:d>");
    }

    #[test]
    fn timestamps_show_their_style() {
        let at = 1_791_295_500;
        let local = local(at);
        let day_first = TimestampFormat::DEFAULT;
        let month_first = TimestampFormat {
            twelve_hour: true,
            short_date: "%m/%d/%Y",
            long_date: "%B %-d, %Y",
        };
        let shown = |style, format| timestamp_at(at, style, at, format);
        let written = |pattern: &str| local.format(pattern).to_string();
        assert_eq!(shown(Some("t"), day_first), written("%H:%M"));
        assert_eq!(shown(Some("T"), day_first), written("%H:%M:%S"));
        assert_eq!(shown(Some("d"), day_first), written("%d/%m/%Y"));
        assert_eq!(shown(Some("D"), day_first), written("%-d %B %Y"));
        assert_eq!(shown(Some("f"), day_first), written("%-d %B %Y %H:%M"));
        assert_eq!(shown(None, day_first), shown(Some("f"), day_first));
        assert_eq!(shown(Some("F"), day_first), written("%A, %-d %B %Y %H:%M"));
        assert_eq!(shown(Some("s"), day_first), written("%d/%m/%Y %H:%M"));
        assert_eq!(shown(Some("S"), day_first), written("%d/%m/%Y %H:%M:%S"));
        // As en-US writes them: month first, on a 12-hour clock.
        assert_eq!(shown(Some("t"), month_first), written("%-I:%M %p"));
        assert_eq!(shown(Some("T"), month_first), written("%-I:%M:%S %p"));
        assert_eq!(shown(Some("d"), month_first), written("%m/%d/%Y"));
        assert_eq!(shown(Some("D"), month_first), written("%B %-d, %Y"));
        assert_eq!(
            shown(Some("f"), month_first),
            written("%B %-d, %Y %-I:%M %p")
        );
        assert_eq!(
            shown(Some("F"), month_first),
            written("%A, %B %-d, %Y %-I:%M %p")
        );
        assert_eq!(shown(Some("s"), month_first), written("%m/%d/%Y %-I:%M %p"));
    }

    #[test]
    fn relative_timestamps_use_discords_thresholds() {
        let at = 1_791_295_500;
        let ago =
            |seconds: i64| timestamp_at(at, Some("R"), at + seconds, TimestampFormat::DEFAULT);
        let (minute, hour, day) = (60, 3600, 86_400);
        assert_eq!(ago(10), "a few seconds ago");
        assert_eq!(ago(55), "a few seconds ago", "under a minute");
        assert_eq!(ago(-60), "in a minute");
        assert_eq!(ago(89), "a minute ago");
        assert_eq!(ago(5 * minute), "5 minutes ago");
        assert_eq!(ago(50 * minute), "50 minutes ago", "minutes count to 59");
        assert_eq!(ago(59 * minute), "59 minutes ago");
        assert_eq!(ago(60 * minute), "an hour ago");
        assert_eq!(ago(-3 * hour), "in 3 hours");
        assert_eq!(ago(21 * hour), "21 hours ago");
        assert_eq!(ago(22 * hour), "a day ago");
        assert_eq!(ago(10 * day), "10 days ago");
        assert_eq!(ago(25 * day), "25 days ago");
        assert_eq!(ago(26 * day), "a month ago");
        assert_eq!(ago(-90 * day), "in 3 months");
        assert_eq!(ago(320 * day), "a year ago");
        assert_eq!(ago(3 * 365 * day), "3 years ago");
        let fa = |seconds: i64| {
            timestamp_in(at, Some("R"), at + seconds, TimestampFormat::DEFAULT, true)
        };
        assert_eq!(fa(10), "alcuni secondi fa");
        assert_eq!(fa(-5 * minute), "tra 5 minuti");
        assert_eq!(fa(hour), "un'ora fa");
        assert_eq!(fa(10 * day), "10 giorni fa");
    }

    #[test]
    fn replies_preserve_static_and_animated_custom_emoji_markup() {
        let message = parse(&json!({
            "id": "1300000000000000010",
            "channel_id": "11",
            "type": 19,
            "content": "replying",
            "author": {"id": "1", "username": "me"},
            "referenced_message": {
                "id": "1300000000000000001",
                "author": {"id": "2", "username": "desu"},
                "content": "<:AMkiss:123> and <a:party:7>",
            },
        }))
        .unwrap();
        let Some(Reply::Message { content, .. }) = message.reply else {
            panic!("expected reply message");
        };
        assert_eq!(content, "<:AMkiss:123> and <a:party:7>");
        assert_eq!(
            custom_emoji(&content),
            [
                CustomEmoji {
                    name: "AMkiss".into(),
                    id: "123".into(),
                    animated: false,
                },
                CustomEmoji {
                    name: "party".into(),
                    id: "7".into(),
                    animated: true,
                },
            ]
        );
        let original = Message {
            id: "42".into(),
            author_id: "2".into(),
            author: "desu".into(),
            content,
            ..Default::default()
        };
        assert!(matches!(
            Reply::quoting(&original),
            Reply::Message { content, .. } if content == "<:AMkiss:123> and <a:party:7>"
        ));
    }
}
