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

mod names;
mod notices;
mod pictures;
mod text;

pub use names::{Names, SavedNames, Tag, is_official, known_bot};
pub use notices::{NAMED, Named, Notice, PollClosed, PollWinner, Reader, votes_text};
pub use pictures::{
    Attachment, PREVIEW_HEIGHT, PREVIEW_WIDTH, Sensitive, Shown, VIEW_HEIGHT, VIEW_WIDTH,
    picture_scale, set_picture_scale, set_smaller_previews, set_unlock_embeds,
};
pub use text::{
    CustomEmoji, LanguageWords, Mention, MentionTarget, TimestampFormat, colors, custom_emoji,
    date, emoji, render_timestamps, same_emoji, set_floor_relative, set_italian_dates,
    set_keep_image_links, set_language_words, set_timestamp_format, timestamp,
};

use names::author_name;
use notices::notice_of;
use pictures::linked_media;
pub(crate) use pictures::{
    IS_SPOILER, alt_text, animated, fitted, placeholder, plays_as_video, scaled_url, shown_url,
    unlock_embeds, unlocked_media, viewed_url,
};
pub(crate) use text::hide_spoilers;
use text::{
    NAME_MARKS, Part, emoji_tag, escape_markdown, escape_marks, in_language, keep_image_links,
    push_text, read_tags, timestamp_tag,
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

/// Whether a message of this kind was written, by a person or by an app
/// answering one's command, rather than a notice such as a join or a pin.
pub(crate) fn written(kind: u64) -> bool {
    matches!(
        kind,
        DEFAULT | REPLY | CHAT_INPUT_COMMAND | CONTEXT_MENU_COMMAND
    )
}

/// Whether BACKCORD knows a message type, shown or not.
fn known_kind(kind: u64) -> bool {
    matches!(
        kind,
        0..=12 | 14..=32 | 35..=42 | 44 | 46 | 47 | 49 | 52..=55 | 58..=62 | 64 | 65 | 67
    )
}

/// Notes what a message that couldn't be read has that's new: its type, or
/// a field gone or changed. An update may leave out what stayed as it was.
fn changed(value: &Value) {
    use crate::changes::{Shape, fields, kind};
    match value["type"].as_u64() {
        Some(new) if !known_kind(new) => kind("message type", new),
        None if value["author"].is_null() => {}
        _ => {
            let wanted = [
                ("type", Shape::Number),
                ("id", Shape::Text),
                ("author.id", Shape::Text),
            ];
            fields("message", value, &wanted);
        }
    }
}

/// A message object, from the API or the gateway. Kinds BACKCORD doesn't show,
/// such as boosts, give `None`; those it doesn't know are noted
/// ([`crate::changes`]).
pub fn parse(value: &Value) -> Option<Message> {
    let message = shown_message(value);
    if message.is_none() {
        changed(value);
    }
    message
}

fn shown_message(value: &Value) -> Option<Message> {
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

/// A Discord id, a snowflake, as [`Names`] keeps people and servers by:
/// eight bytes, where its text takes 24 and an allocation of its own.
type Id = u64;

fn id(text: &str) -> Option<Id> {
    text.parse().ok()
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

    /// A type Discord added, and fields gone or changed, are noted; the types
    /// BACKCORD knows and an update that leaves things out aren't.
    #[test]
    fn a_message_unlike_those_known_is_noted_by_type_and_field() {
        crate::changes::on_this_thread_alone();
        let author = json!({"id": "2", "username": "ann"});
        for quiet in [
            json!({"id": "1", "type": 14, "author": author}),
            json!({"id": "1", "type": 0, "author": author, "content": "hello"}),
            json!({"id": "1", "channel_id": "3", "embeds": []}),
            json!(null),
        ] {
            parse(&quiet);
        }
        assert!(crate::changes::list().is_empty());
        for changed in [
            json!({"id": "1", "type": 90, "author": author, "content": "hello"}),
            json!({"id": 1, "type": 0, "author": author}),
            json!({"id": "1", "type": 0, "author": {"name": "ann"}}),
        ] {
            assert!(parse(&changed).is_none());
        }
        let mut noted: Vec<String> = crate::changes::list()
            .iter()
            .map(|change| change.what.detail())
            .collect();
        noted.sort();
        assert_eq!(
            noted,
            [
                "message type 90",
                "message: author.id, text -> missing",
                "message: id, text -> number",
            ]
        );
    }
}
