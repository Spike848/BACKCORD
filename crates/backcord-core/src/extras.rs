//! Extra features the core does itself, each switched by the window as
//! Settings' Extra Features say: atomics, read where they act. Each starts
//! off; the window turns on those its preferences keep on.

use crate::shared::Shared;

use crate::relationship_alerts::Kinds;

static MESSAGE_LOGGER: Shared<bool> = Shared::<bool>::new(false);
/// Split Long Messages: a message over Discord's limit goes as several.
static SPLIT_LONG: Shared<bool> = Shared::<bool>::new(false);
/// Send Queue: a Discord message Discord asks to hold back waits and goes
/// again by itself.
static SEND_QUEUE: Shared<bool> = Shared::<bool>::new(false);
/// Message Logger keeps this account's own messages too.
static LOG_OWN: Shared<bool> = Shared::<bool>::new(false);
/// Anti Antilog: a message edited just before it's deleted is logged
/// with what it said before the edit.
static ANTI_ANTILOG: Shared<bool> = Shared::<bool>::new(false);
/// This account's Discord user id, as the channels last said.
static ME: std::sync::RwLock<String> = std::sync::RwLock::new(String::new());

/// Relationship Notifier's removals told of, as [`Kinds::bits`].
static RELATIONSHIP_ALERTS: Shared<u8> = Shared::<u8>::new(0);

/// Fake Nitro and its settings, as [`FakeNitro`] has them.
static FAKE_NITRO: Shared<bool> = Shared::<bool>::new(false);
static FAKE_NITRO_SIZE: Shared<u16> = Shared::<u16>::new(crate::fake_nitro::DEFAULT_SIZE);
static FAKE_NITRO_MASKED: Shared<bool> = Shared::<bool>::new(true);
static FAKE_NITRO_RECEIVED: Shared<bool> = Shared::<bool>::new(true);

#[cfg(test)]
thread_local! {
    /// A test's own Message Logger, so it doesn't change the others'.
    static TEST_LOGGER: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    /// A test's own Split Long Messages: off unless the test turns it on.
    static TEST_SPLIT_LONG: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// A test's own Search Inside Files: off unless the test turns it on.
    static TEST_SEARCH_FILES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// A test's own Relationship Notifier: off unless the test turns it on,
    /// so the lists the other tests change tell of nothing.
    static TEST_RELATIONSHIPS: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
    /// A test's own Fake Nitro: off unless the test turns it on.
    static TEST_FAKE_NITRO: std::cell::Cell<FakeNitro> = const { std::cell::Cell::new(FakeNitro::OFF) };
}

/// Auto Delete: this account's Discord messages, sent while it's on, are
/// deleted `after_ms` after they're sent; 0 turns it off and forgets those
/// waiting. `since_ms` is when it was last turned on or off. See
/// `backcord_discord::service::set_auto_delete`.
#[cfg(feature = "discord")]
pub fn set_auto_delete(after_ms: u64, since_ms: u64) {
    backcord_discord::service::set_auto_delete(after_ms, since_ms);
}

/// Auto-bump: DISBOARD's `/bump` sent in a channel every two hours and a
/// few minutes, while connected; none turns it off. See
/// [`crate::discord_text::auto_bump`].
#[cfg(feature = "discord")]
pub use crate::discord_text::auto_bump::{AutoBump, set as set_auto_bump};
/// The channel id Auto-bump's field holds, if it's one: 17 to 20 digits.
#[cfg(feature = "discord")]
pub use backcord_discord::auto_bump::channel_id as auto_bump_channel_id;

/// Questify's "Disable all Quest features": Discord's quests aren't read
/// as it connects. See [`crate::application::Questify`].
static QUESTS_OFF: Shared<bool> = Shared::<bool>::new(false);

pub fn set_quests_off(off: bool) {
    QUESTS_OFF.store(off);
}

pub fn quests_off() -> bool {
    !cfg!(test) && QUESTS_OFF.load()
}

/// Anti Group Call: a Discord group DM's call doesn't ring this account
/// (see [`crate::application::Action::AntiGroupCall`], which sets this).
static ANTI_GROUP_CALL: Shared<bool> = Shared::<bool>::new(false);

/// Typing Friends: the Friends list says who's typing in your DM with them.
static TYPING_FRIENDS: Shared<bool> = Shared::<bool>::new(false);

pub fn set_typing_friends(on: bool) {
    TYPING_FRIENDS.store(on);
}

pub fn typing_friends() -> bool {
    TYPING_FRIENDS.load()
}

/// Custom Stream Preview: the picture Discord shows of this account's
/// stream, as a JPEG data URI, in place of what the stream shows.
static STREAM_PREVIEW: std::sync::RwLock<Option<String>> = std::sync::RwLock::new(None);

/// Sets Custom Stream Preview's picture from the file at `path`, or none.
#[cfg(feature = "discord")]
pub fn set_custom_stream_preview(path: Option<&std::path::Path>) -> Result<(), String> {
    use base64::Engine;
    let uri = match path {
        None => None,
        Some(path) => {
            let picture = image::open(path)
                .map_err(|_| "BACKCORD couldn't read that picture.".to_owned())?
                // As Discord's client makes a stream's preview: 512 by 288
                // at most, a JPEG.
                .resize(512, 288, image::imageops::FilterType::Triangle)
                .into_rgb8();
            let mut jpeg = Vec::new();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 92)
                .encode_image(&picture)
                .map_err(|_| "BACKCORD couldn't use that picture.".to_owned())?;
            Some(format!(
                "data:image/jpeg;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(jpeg)
            ))
        }
    };
    *STREAM_PREVIEW
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = uri;
    Ok(())
}

/// Custom Stream Preview's picture, while one is set.
pub fn custom_stream_preview() -> Option<String> {
    STREAM_PREVIEW
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

/// Silent Calls: starting a call in a DM or group doesn't ring anyone.
static SILENT_CALLS: Shared<bool> = Shared::<bool>::new(false);

pub fn set_silent_calls(on: bool) {
    SILENT_CALLS.store(on);
}

pub fn silent_calls() -> bool {
    SILENT_CALLS.load()
}

/// Copy Anything: people's menus copy their name, username and status.
static COPY_ANYTHING: Shared<bool> = Shared::<bool>::new(false);

pub fn set_copy_anything(on: bool) {
    COPY_ANYTHING.store(on);
}

pub fn copy_anything() -> bool {
    COPY_ANYTHING.load()
}

/// Voice Watch: voice changes in every server, logged.
static VOICE_WATCH: Shared<bool> = Shared::<bool>::new(false);

pub fn set_voice_watch(on: bool) {
    VOICE_WATCH.store(on);
}

pub fn voice_watch() -> bool {
    VOICE_WATCH.load()
}

/// Block Keywords: messages saying one of these words are left out of the
/// timeline, here only. Kept lowercased; none while it's off.
static BLOCKED_WORDS: std::sync::RwLock<Vec<String>> = std::sync::RwLock::new(Vec::new());

/// Block Keywords: on with the words as Settings has them, separated by
/// commas; off, or with none, nothing is hidden.
pub fn set_block_keywords(on: bool, list: &str) {
    let words = if on {
        list.split([',', ';', '\n'])
            .map(|word| word.trim().to_lowercase())
            .filter(|word| !word.is_empty())
            .collect()
    } else {
        Vec::new()
    };
    *BLOCKED_WORDS
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = words;
}

/// Whether Block Keywords hides a message saying `body`: one of its words
/// is in it, whatever the case.
pub fn blocks_text(body: &str) -> bool {
    says_any(&BLOCKED_WORDS, body)
}

/// Whether `body` has one of `words`, kept lowercased, whatever the case.
fn says_any(words: &std::sync::RwLock<Vec<String>>, body: &str) -> bool {
    let words = words
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if words.is_empty() || body.is_empty() {
        return false;
    }
    let body = body.to_lowercase();
    words.iter().any(|word| says(&body, word))
}

/// Whether `body` says `word` as a word, as Discord's keyword filters
/// match: "ass" isn't in "class". A `*` at its start or end lets it be part
/// of a longer word there ("ass*" is in "assets", "*ass" in "class").
fn says(body: &str, word: &str) -> bool {
    let open_start = word.starts_with('*');
    let open_end = word.len() > 1 && word.ends_with('*');
    let word = word.trim_matches('*');
    if word.is_empty() {
        return false;
    }
    let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    body.match_indices(word).any(|(at, _)| {
        (open_start || edge(body[..at].chars().next_back()))
            && (open_end || edge(body[at + word.len()..].chars().next()))
    })
}

/// Client Side Block: people whose messages and member rows are left out,
/// here only, by user id; none while it's off.
static HIDDEN_PEOPLE: std::sync::RwLock<Vec<String>> = std::sync::RwLock::new(Vec::new());

/// Client Side Block: on with the ids as Settings has them.
#[cfg(feature = "discord")]
pub fn set_hidden_people(on: bool, list: &str) {
    let ids = if on {
        crate::message_log::ids(list)
    } else {
        Vec::new()
    };
    *HIDDEN_PEOPLE
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = ids;
}

/// Whether Client Side Block hides anyone.
pub fn hides_anyone() -> bool {
    !HIDDEN_PEOPLE
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_empty()
}

/// Whether Client Side Block hides the user `user` (an id, or a sender).
pub fn hides_person(user: &str) -> bool {
    let people = HIDDEN_PEOPLE
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if people.is_empty() {
        return false;
    }
    let user = crate::discord::sender_user(user).unwrap_or(user);
    people.iter().any(|id| id == user)
}

/// Whether Block Keywords has any word to hide.
pub fn blocks_any() -> bool {
    !BLOCKED_WORDS
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_empty()
}

/// Embedded URLs: links to posts go to the sites that embed them.
static EMBEDDED_URLS: Shared<bool> = Shared::<bool>::new(false);

pub fn set_embedded_urls(on: bool) {
    EMBEDDED_URLS.store(on);
}

pub fn embedded_urls() -> bool {
    EMBEDDED_URLS.load()
}

/// Favorite Media: any picture or video can join the favourite GIFs.
static FAVORITE_MEDIA: Shared<bool> = Shared::<bool>::new(false);

pub fn set_favorite_media(on: bool) {
    FAVORITE_MEDIA.store(on);
}

pub fn favorite_media() -> bool {
    FAVORITE_MEDIA.load()
}

/// No Onboarding (Testcord 490): a server just joined skips its onboarding
/// questions, answering what it requires with its first choices.
static NO_ONBOARDING: Shared<bool> = Shared::<bool>::new(false);

pub fn set_no_onboarding(on: bool) {
    NO_ONBOARDING.store(on);
}

pub fn no_onboarding() -> bool {
    NO_ONBOARDING.load()
}

/// Pause Invites Forever (Testcord 457): Security Actions offers pausing
/// invites with no end.
static PAUSE_FOREVER: Shared<bool> = Shared::<bool>::new(false);

pub fn set_pause_forever(on: bool) {
    PAUSE_FOREVER.store(on);
}

pub fn pause_forever() -> bool {
    PAUSE_FOREVER.load()
}

/// Open in App: Spotify and Steam links open in their apps.
static OPEN_IN_APP: Shared<bool> = Shared::<bool>::new(false);

pub fn set_open_in_app(on: bool) {
    OPEN_IN_APP.store(on);
}

pub fn open_in_app() -> bool {
    OPEN_IN_APP.load()
}

/// Fast PFP: a picture's menu sets it as the avatar or banner.
static FAST_PFP: Shared<bool> = Shared::<bool>::new(false);

pub fn set_fast_pfp(on: bool) {
    FAST_PFP.store(on);
}

pub fn fast_pfp() -> bool {
    FAST_PFP.load()
}

/// New Channel Alerts: a notification when a server gets a channel.
static NEW_CHANNEL_ALERTS: Shared<bool> = Shared::<bool>::new(false);

pub fn set_new_channel_alerts(on: bool) {
    NEW_CHANNEL_ALERTS.store(on);
}

pub fn new_channel_alerts() -> bool {
    NEW_CHANNEL_ALERTS.load()
}

/// Hidden Flags: profiles list the account flags Discord's client
/// doesn't show.
static HIDDEN_FLAGS: Shared<bool> = Shared::<bool>::new(false);

pub fn set_hidden_flags(on: bool) {
    HIDDEN_FLAGS.store(on);
}

pub fn hidden_flags() -> bool {
    HIDDEN_FLAGS.load()
}

/// The names of the account flags in `flags`, those Discord documents
/// and those its client knows but doesn't show, lowest bit first.
pub fn account_flags(flags: u64) -> Vec<&'static str> {
    const NAMES: [(u32, &str); 28] = [
        (0, "Discord Staff"),
        (1, "Partnered Server Owner"),
        (2, "HypeSquad Events"),
        (3, "Bug Hunter"),
        (4, "MFA by SMS"),
        (5, "Premium promo dismissed"),
        (6, "HypeSquad Bravery"),
        (7, "HypeSquad Brilliance"),
        (8, "HypeSquad Balance"),
        (9, "Early Supporter"),
        (10, "Team user"),
        (11, "Internal application"),
        (12, "System user"),
        (13, "Has an unread urgent message"),
        (14, "Bug Hunter Gold"),
        (15, "Underage deleted"),
        (16, "Verified bot"),
        (17, "Early Verified Bot Developer"),
        (18, "Discord Certified Moderator"),
        (19, "Bot using HTTP interactions"),
        (20, "Likely spammer"),
        (21, "Nitro disabled"),
        (22, "Active Developer"),
        (23, "Provisional account"),
        (33, "High global rate limit"),
        (34, "Deleted"),
        (35, "Disabled for suspicious activity"),
        (44, "Quarantined"),
    ];
    let mut names: Vec<&'static str> = NAMES
        .iter()
        .filter(|(bit, _)| flags & (1 << bit) != 0)
        .map(|(_, name)| *name)
        .collect();
    if flags & (1 << 50) != 0 {
        names.push("Collaborator");
    }
    if flags & (1 << 51) != 0 {
        names.push("Restricted collaborator");
    }
    names
}

/// Always Expand Profiles: a profile opens full rather than as a card.
static ALWAYS_EXPAND_PROFILES: Shared<bool> = Shared::<bool>::new(false);

pub fn set_always_expand_profiles(on: bool) {
    ALWAYS_EXPAND_PROFILES.store(on);
}

pub fn always_expand_profiles() -> bool {
    ALWAYS_EXPAND_PROFILES.load()
}

/// User Notes and User Flags: people's menus offer a note and a label
/// only this account sees, here.
static USER_NOTES: Shared<bool> = Shared::<bool>::new(false);
static USER_FLAGS: Shared<bool> = Shared::<bool>::new(false);

pub fn set_user_notes(on: bool) {
    USER_NOTES.store(on);
}

pub fn user_notes() -> bool {
    USER_NOTES.load()
}

pub fn set_user_flags(on: bool) {
    USER_FLAGS.store(on);
}

pub fn user_flags() -> bool {
    USER_FLAGS.load()
}

/// Local Nicknames: people's menus offer a name only this account sees.
static LOCAL_NICKNAMES: Shared<bool> = Shared::<bool>::new(false);

pub fn set_local_nicknames(on: bool) {
    LOCAL_NICKNAMES.store(on);
}

pub fn local_nicknames() -> bool {
    LOCAL_NICKNAMES.load()
}

/// Mark User: people's menus offer to mark them; the window turns it on
/// unless its preferences turned it off.
static MARK_USERS: Shared<bool> = Shared::<bool>::new(false);

pub fn set_mark_users(on: bool) {
    MARK_USERS.store(on);
    #[cfg(feature = "discord")]
    backcord_discord::local_names::set_marks_on(on);
}

pub fn mark_users() -> bool {
    MARK_USERS.load()
}

/// Soundboard Everywhere: every server's sounds in any call; those
/// Discord wouldn't play for this account go through the microphone.
static SOUNDBOARD_EVERYWHERE: Shared<bool> = Shared::<bool>::new(false);

pub fn set_soundboard_everywhere(on: bool) {
    SOUNDBOARD_EVERYWHERE.store(on);
}

pub fn soundboard_everywhere() -> bool {
    SOUNDBOARD_EVERYWHERE.load()
}

/// Free Voice Activity: a channel that denies Use Voice Activity doesn't
/// force push to talk; Discord's client alone holds to that permission.
static FREE_VOICE_ACTIVITY: Shared<bool> = Shared::<bool>::new(false);

pub fn set_free_voice_activity(on: bool) {
    FREE_VOICE_ACTIVITY.store(on);
}

pub fn free_voice_activity() -> bool {
    FREE_VOICE_ACTIVITY.load()
}

/// Screen Share Alert: a notification when someone in the call starts
/// sharing their screen.
static SCREEN_SHARE_ALERT: Shared<bool> = Shared::<bool>::new(false);

pub fn set_screen_share_alert(on: bool) {
    SCREEN_SHARE_ALERT.store(on);
}

pub fn screen_share_alert() -> bool {
    #[cfg(test)]
    return TEST_SCREEN_SHARE_ALERT.with(std::cell::Cell::get);
    #[cfg(not(test))]
    SCREEN_SHARE_ALERT.load()
}

/// Turns this test's Screen Share Alert on or off.
#[cfg(test)]
pub fn test_screen_share_alert(on: bool) {
    TEST_SCREEN_SHARE_ALERT.with(|alert| alert.set(on));
}

#[cfg(test)]
thread_local! {
    static TEST_SCREEN_SHARE_ALERT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Ignore Calls: the people and groups whose calls don't ring here, by
/// user id or group DM id; none while it's off.
static IGNORED_CALLERS: std::sync::RwLock<Vec<String>> = std::sync::RwLock::new(Vec::new());

/// Ignore Calls: on with the ids as Settings has them.
#[cfg(feature = "discord")]
pub fn set_ignored_callers(on: bool, list: &str) {
    let ids = if on {
        crate::message_log::ids(list)
    } else {
        Vec::new()
    };
    *IGNORED_CALLERS
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = ids;
}

/// Whether Ignore Calls keeps the call in the DM or group `channel`, with
/// `person` when it's a DM, from ringing.
pub fn ignores_call(channel: &str, person: Option<&str>) -> bool {
    let ids = IGNORED_CALLERS
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    ids.iter()
        .any(|id| id == channel || Some(id.as_str()) == person)
}

/// Camera Sounds: a sound when someone else in the call turns their
/// camera on or off.
static CAMERA_SOUNDS: Shared<bool> = Shared::<bool>::new(false);

pub fn set_camera_sounds(on: bool) {
    CAMERA_SOUNDS.store(on);
}

pub fn camera_sounds() -> bool {
    #[cfg(test)]
    return TEST_CAMERA_SOUNDS.with(std::cell::Cell::get);
    #[cfg(not(test))]
    CAMERA_SOUNDS.load()
}

/// Turns this test's Camera Sounds on or off.
#[cfg(test)]
pub fn test_camera_sounds(on: bool) {
    TEST_CAMERA_SOUNDS.with(|sounds| sounds.set(on));
}

#[cfg(test)]
thread_local! {
    static TEST_CAMERA_SOUNDS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn set_anti_group_call(on: bool) {
    ANTI_GROUP_CALL.store(on);
}

pub fn anti_group_call() -> bool {
    !cfg!(test) && ANTI_GROUP_CALL.load()
}

/// Custom Activity: the Rich Presence this account shows as it chooses, or
/// none; see `backcord_discord::custom_activity`.
#[cfg(feature = "discord")]
pub use backcord_discord::custom_activity::{CustomActivity, preview, set_custom_activity};

/// Music Rich Presence: the song Last.fm or ListenBrainz says plays, shown
/// as Listening; see `backcord_discord::music_presence`.
#[cfg(feature = "discord")]
pub use backcord_discord::music_presence::{
    LASTFM, LISTENBRAINZ, MusicPresence, set_music_presence,
};

/// Anti Nickname Change: someone else's change to this account's nickname
/// in a server, where it may change its own, is set back; see
/// `backcord_discord::service::set_keep_nickname`.
#[cfg(feature = "discord")]
pub fn set_keep_nickname(on: bool) {
    backcord_discord::service::set_keep_nickname(on);
}

/// The notification plug-ins' rules, which Discord's side applies to each
/// new message; see `backcord_discord::notify_rules`.
#[cfg(feature = "discord")]
pub use backcord_discord::notify_rules::{
    AntiPing, Bypass, Keywords, NotifyRules, OnePing, set as set_notify_rules,
};
/// New Server Settings: the notification settings set in each server this
/// account joins; see `backcord_discord::service::set_new_server_settings`.
#[cfg(feature = "discord")]
pub use backcord_discord::service::{NewServerSettings, set_new_server_settings};

/// Split Long Messages: a message over Discord's limit is sent as several
/// ([`crate::split`]) instead of refused.
pub fn set_split_long(on: bool) {
    SPLIT_LONG.store(on);
}

pub fn split_long() -> bool {
    #[cfg(test)]
    return TEST_SPLIT_LONG.with(std::cell::Cell::get);
    #[cfg(not(test))]
    SPLIT_LONG.load()
}

/// Turns this test's Split Long Messages on or off.
#[cfg(test)]
pub fn test_split_long(on: bool) {
    TEST_SPLIT_LONG.with(|split| split.set(on));
}

/// Send Queue: a Discord message refused with a 429, or held back longer
/// than BACKCORD waits on its own, waits as long as Discord asks and goes
/// again by itself, in order, instead of failing; see
/// `crate::discord_text::open_channel`. Read when a message starts to go.
pub fn set_send_queue(on: bool) {
    SEND_QUEUE.store(on);
}

pub fn send_queue() -> bool {
    SEND_QUEUE.load()
}

static ORIGINAL_IMAGES: Shared<bool> = Shared::<bool>::new(false);
static ZIP_PREVIEW: Shared<bool> = Shared::<bool>::new(false);
static SPLIT_FILES: Shared<bool> = Shared::<bool>::new(false);
static PDF_PREVIEW: Shared<bool> = Shared::<bool>::new(false);
static LINK_CHECK: Shared<bool> = Shared::<bool>::new(false);
static PICTURE_IN_PICTURE: Shared<bool> = Shared::<bool>::new(false);

/// Picture in Picture: a message's video can play in a window of its own
/// above other apps.
pub fn set_picture_in_picture(on: bool) {
    PICTURE_IN_PICTURE.store(on);
}

pub fn picture_in_picture() -> bool {
    PICTURE_IN_PICTURE.load()
}

/// Link Check: a message's menu follows its links to show where they go.
pub fn set_link_check(on: bool) {
    LINK_CHECK.store(on);
}

pub fn link_check() -> bool {
    LINK_CHECK.load()
}

static OFFICE_PREVIEW: Shared<bool> = Shared::<bool>::new(false);

/// Office Preview: a Word, Excel, PowerPoint or OpenDocument file's card
/// shows its words.
pub fn set_office_preview(on: bool) {
    OFFICE_PREVIEW.store(on);
}

pub fn office_preview() -> bool {
    OFFICE_PREVIEW.load()
}

static FIX_FILE_EXTENSIONS: Shared<bool> = Shared::<bool>::new(false);

/// Fix File Extensions: files sent with an extension Discord doesn't show
/// go named with the one it does for the same format.
pub fn set_fix_file_extensions(on: bool) {
    FIX_FILE_EXTENSIONS.store(on);
}

pub fn fix_file_extensions() -> bool {
    FIX_FILE_EXTENSIONS.load()
}

/// `name` with its extension changed to the one Discord previews for the
/// same format, when it has one of those it doesn't (`.jfif` is a JPEG,
/// `.apng` a PNG…); none when it needs no change.
pub fn fixed_extension(name: &str) -> Option<String> {
    let (stem, extension) = name.rsplit_once('.')?;
    if stem.is_empty() {
        return None;
    }
    let fixed = match extension.to_ascii_lowercase().as_str() {
        "jfif" | "jpe" | "jfi" | "jif" | "pjpeg" | "pjp" => "jpg",
        "apng" => "png",
        "m4v" => "mp4",
        "qt" => "mov",
        "oga" => "ogg",
        "markdown" | "mdown" => "md",
        _ => return None,
    };
    Some(format!("{stem}.{fixed}"))
}

/// PDF Preview: a PDF's card shows its first pages.
pub fn set_pdf_preview(on: bool) {
    PDF_PREVIEW.store(on);
}

pub fn pdf_preview() -> bool {
    PDF_PREVIEW.load()
}
static AUTO_ZIP: std::sync::RwLock<Vec<String>> = std::sync::RwLock::new(Vec::new());

/// The extensions Auto ZIP packs when none are chosen.
pub const AUTO_ZIP_DEFAULT: &str = "exe, dll, bat, cmd, msi, ps1, scr, apk, jar, psd, blend";

/// Auto ZIP: files with these extensions go packed in a ZIP; off with
/// none. `list` is as Settings has it, separated by commas or spaces.
pub fn set_auto_zip(on: bool, list: &str) {
    let extensions = if on {
        list.split([',', ' ', ';'])
            .map(|extension| {
                extension
                    .trim()
                    .trim_start_matches('.')
                    .to_ascii_lowercase()
            })
            .filter(|extension| !extension.is_empty())
            .collect()
    } else {
        Vec::new()
    };
    *AUTO_ZIP
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = extensions;
}

/// Whether Auto ZIP packs a file of this name.
pub fn auto_zips(name: &str) -> bool {
    let Some((_, extension)) = name.rsplit_once('.') else {
        return false;
    };
    AUTO_ZIP
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .any(|listed| listed.eq_ignore_ascii_case(extension))
}

/// Split Large Files: a file larger than the room takes is cut in parts
/// that each fit, sent together.
pub fn set_split_files(on: bool) {
    SPLIT_FILES.store(on);
}

pub fn split_files() -> bool {
    SPLIT_FILES.load()
}

/// ZIP Preview: a ZIP's card lists what's in it, as a text file's shows
/// its start.
pub fn set_zip_preview(on: bool) {
    ZIP_PREVIEW.store(on);
}

pub fn zip_preview() -> bool {
    ZIP_PREVIEW.load()
}
static REVERSE_IMAGE_SEARCH: Shared<bool> = Shared::<bool>::new(false);
static SAVE_ALL_ATTACHMENTS: Shared<bool> = Shared::<bool>::new(false);

/// Original Images: the viewer fetches a picture as it was sent, not the
/// smaller copy Discord's proxy makes; not while Data Saver is on.
pub fn set_original_images(on: bool) {
    ORIGINAL_IMAGES.store(on);
}

pub fn original_images() -> bool {
    ORIGINAL_IMAGES.load() && !crate::data_saver::on()
}

/// Reverse Image Search: a picture's menu searches it on the web.
pub fn set_reverse_image_search(on: bool) {
    REVERSE_IMAGE_SEARCH.store(on);
}

pub fn reverse_image_search() -> bool {
    REVERSE_IMAGE_SEARCH.load()
}

/// Save All Attachments: a message with several files saves them all in a
/// folder, from its menu.
pub fn set_save_all_attachments(on: bool) {
    SAVE_ALL_ATTACHMENTS.store(on);
}

pub fn save_all_attachments() -> bool {
    SAVE_ALL_ATTACHMENTS.load()
}

/// Message Logger: deleted messages stay in a loaded channel, marked, and
/// edited ones keep what they said before.
pub fn set_message_logger(on: bool) {
    MESSAGE_LOGGER.store(on);
}

/// Anti Antilog, with Message Logger (`discord_text::logger`).
pub fn set_anti_antilog(on: bool) {
    ANTI_ANTILOG.store(on);
}

pub fn anti_antilog() -> bool {
    ANTI_ANTILOG.load()
}

pub fn message_logger() -> bool {
    #[cfg(test)]
    if let Some(on) = TEST_LOGGER.with(std::cell::Cell::get) {
        return on;
    }
    MESSAGE_LOGGER.load()
}

/// Message Logger keeps this account's own deleted and edited messages too.
pub fn set_log_own(on: bool) {
    LOG_OWN.store(on);
}

pub fn log_own() -> bool {
    // Tests never log their own.
    !cfg!(test) && LOG_OWN.load()
}

/// Notes this account's user id, for telling its own messages.
pub fn note_me(id: &str) {
    if id.is_empty() {
        return;
    }
    let known = ME.read().map(|me| *me == id).unwrap_or(true);
    if !known && let Ok(mut me) = ME.write() {
        id.clone_into(&mut me);
    }
}

/// Whether a message by `author` is this account's.
pub fn is_me(author: &str) -> bool {
    // In tests no message is this account's.
    !cfg!(test) && ME.read().is_ok_and(|me| !me.is_empty() && *me == author)
}

/// Message Logger keeps what became of a message by `author`.
pub fn logs(author: &str) -> bool {
    message_logger() && (log_own() || !is_me(author))
}

/// Relationship Notifier: which removals of friends, friend requests, group
/// DMs and servers are told of; none while it's off.
pub fn set_relationship_alerts(kinds: Kinds) {
    RELATIONSHIP_ALERTS.store(kinds.bits());
}

pub fn relationship_alerts() -> Kinds {
    Kinds::from_bits(relationship_bits())
}

#[cfg(not(test))]
fn relationship_bits() -> u8 {
    RELATIONSHIP_ALERTS.load()
}

#[cfg(test)]
fn relationship_bits() -> u8 {
    TEST_RELATIONSHIPS.with(std::cell::Cell::get)
}

/// Relationship Notifier for this test's thread alone.
#[cfg(test)]
#[cfg_attr(
    not(feature = "discord"),
    allow(dead_code, reason = "only Discord uses it")
)]
pub(crate) fn test_relationship_alerts(kinds: Kinds) {
    TEST_RELATIONSHIPS.with(|told| told.set(kinds.bits()));
}

/// Message Logger for this test's thread alone.
#[cfg(test)]
#[cfg_attr(
    not(feature = "discord"),
    allow(dead_code, reason = "only Discord uses it")
)]
pub(crate) fn test_message_logger(on: bool) {
    TEST_LOGGER.with(|logger| logger.set(Some(on)));
}

/// Fake Nitro: the custom emoji and stickers this account may not use where
/// it writes go as links to their pictures, and such links that come show as
/// the emoji they are. See [`crate::fake_nitro`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FakeNitro {
    pub on: bool,
    /// The size, in pixels, an emoji's picture is linked at.
    pub size: u16,
    /// The links go masked, as `[name](link)`, rather than bare.
    pub masked: bool,
    /// Links to emoji pictures that come show as those emoji.
    pub received: bool,
}

impl FakeNitro {
    /// Off, with its settings as they start.
    pub const OFF: Self = Self {
        on: false,
        size: crate::fake_nitro::DEFAULT_SIZE,
        masked: true,
        received: true,
    };
}

impl Default for FakeNitro {
    fn default() -> Self {
        Self::OFF
    }
}

pub fn set_fake_nitro(settings: FakeNitro) {
    FAKE_NITRO_SIZE.store(settings.size);
    FAKE_NITRO_MASKED.store(settings.masked);
    FAKE_NITRO_RECEIVED.store(settings.received);
    FAKE_NITRO.store(settings.on);
}

#[cfg(not(test))]
pub fn fake_nitro() -> FakeNitro {
    FakeNitro {
        on: FAKE_NITRO.load(),
        size: FAKE_NITRO_SIZE.load(),
        masked: FAKE_NITRO_MASKED.load(),
        received: FAKE_NITRO_RECEIVED.load(),
    }
}

#[cfg(test)]
pub fn fake_nitro() -> FakeNitro {
    TEST_FAKE_NITRO.with(std::cell::Cell::get)
}

/// Fake Nitro for this test's thread alone.
#[cfg(test)]
#[cfg_attr(
    not(feature = "discord"),
    allow(dead_code, reason = "only Discord uses it")
)]
pub(crate) fn test_fake_nitro(settings: FakeNitro) {
    TEST_FAKE_NITRO.with(|fake| fake.set(settings));
}

/// Message Preview: the composer's text shows above it as it'll look sent;
/// on unless turned off in Messages.
static MESSAGE_PREVIEW: Shared<bool> = Shared::<bool>::new(true);

pub fn set_message_preview(on: bool) {
    MESSAGE_PREVIEW.store(on);
}

pub fn message_preview() -> bool {
    MESSAGE_PREVIEW.load()
}

/// Voice Narrator: Windows' voice says who joins and leaves your call.
static VOICE_NARRATOR: Shared<bool> = Shared::<bool>::new(false);

pub fn set_voice_narrator(on: bool) {
    VOICE_NARRATOR.store(on);
}

pub fn voice_narrator() -> bool {
    VOICE_NARRATOR.load()
}

/// Voice Stats: how long this account spends in each voice channel, a day.
static VOICE_STATS: Shared<bool> = Shared::<bool>::new(false);

pub fn set_voice_stats(on: bool) {
    VOICE_STATS.store(on);
}

pub fn voice_stats() -> bool {
    VOICE_STATS.load()
}

/// Role Colors Everywhere: members' mentions take the colour of their role.
static ROLE_COLORS_EVERYWHERE: Shared<bool> = Shared::<bool>::new(false);

pub fn set_role_colors_everywhere(on: bool) {
    ROLE_COLORS_EVERYWHERE.store(on);
}

pub fn role_colors_everywhere() -> bool {
    ROLE_COLORS_EVERYWHERE.load()
}

/// Account Windows: Switch Accounts opens a saved account in a window of its own.
static ACCOUNT_WINDOWS: Shared<bool> = Shared::<bool>::new(false);

pub fn set_account_windows(on: bool) {
    ACCOUNT_WINDOWS.store(on);
}

pub fn account_windows() -> bool {
    ACCOUNT_WINDOWS.load()
}

/// Reveal Links: a masked link shows the site it really goes to.
static REVEAL_LINKS: Shared<bool> = Shared::<bool>::new(false);

pub fn set_reveal_links(on: bool) {
    REVEAL_LINKS.store(on);
}

pub fn reveal_links() -> bool {
    REVEAL_LINKS.load()
}

/// Long Messages as Files: a draft past Discord's limit goes as message.txt.
static LONG_AS_FILE: Shared<bool> = Shared::<bool>::new(false);

pub fn set_long_as_file(on: bool) {
    LONG_AS_FILE.store(on);
}

pub fn long_as_file() -> bool {
    LONG_AS_FILE.load()
}

/// Stream Peek: hovering someone streaming in a voice channel shows their stream's preview.
static STREAM_PEEK: Shared<bool> = Shared::<bool>::new(false);

pub fn set_stream_peek(on: bool) {
    STREAM_PEEK.store(on);
}

pub fn stream_peek() -> bool {
    STREAM_PEEK.load()
}

/// Quote as Image: a message's menu makes a picture of it.
static QUOTE_IMAGE: Shared<bool> = Shared::<bool>::new(false);

pub fn set_quote_image(on: bool) {
    QUOTE_IMAGE.store(on);
}

pub fn quote_image() -> bool {
    QUOTE_IMAGE.load()
}

/// Search on This PC: a search shows what the messages kept on disk have
/// too, first while Discord looks and alone while it can't.
static SEARCH_HERE: Shared<bool> = Shared::<bool>::new(false);

pub fn set_search_here(on: bool) {
    SEARCH_HERE.store(on);
}

pub fn search_here() -> bool {
    SEARCH_HERE.load()
}

/// Search Inside Files: Search on This PC looks in the text of files BACKCORD
/// has already too, their previews open now and those Message Logger saved.
static SEARCH_FILES_HERE: Shared<bool> = Shared::<bool>::new(false);

pub fn set_search_files_here(on: bool) {
    SEARCH_FILES_HERE.store(on);
}

/// Whether it looks there: never while Search on This PC is off.
pub fn search_files_here() -> bool {
    #[cfg(test)]
    return TEST_SEARCH_FILES.with(std::cell::Cell::get);
    #[cfg(not(test))]
    {
        SEARCH_FILES_HERE.load() && search_here()
    }
}

/// Turns this test's Search Inside Files on or off.
#[cfg(test)]
pub fn test_search_files_here(on: bool) {
    TEST_SEARCH_FILES.with(|files| files.set(on));
}

/// Pin for Me: a message's menu pins it on top of its chat for this
/// account alone.
static PIN_FOR_ME: Shared<bool> = Shared::<bool>::new(false);

pub fn set_pin_for_me(on: bool) {
    PIN_FOR_ME.store(on);
}

pub fn pin_for_me() -> bool {
    PIN_FOR_ME.load()
}

/// Bookmark Folders: the inbox's Bookmarks go in folders kept here.
static BOOKMARK_FOLDERS: Shared<bool> = Shared::<bool>::new(false);

pub fn set_bookmark_folders(on: bool) {
    BOOKMARK_FOLDERS.store(on);
}

pub fn bookmark_folders() -> bool {
    BOOKMARK_FOLDERS.load()
}

/// Timed Messages: how long after sending a timed message goes, in ms; 0
/// while the plug-in is off.
static TIMED_AFTER: Shared<u64> = Shared::<u64>::new(0);

pub fn set_timed_messages(after_ms: u64) {
    TIMED_AFTER.store(after_ms);
}

/// Timed Messages' time, while it's on.
pub fn timed_messages() -> Option<u64> {
    Some(TIMED_AFTER.load()).filter(|after| *after > 0)
}

/// What a chat window asks the main one of Timed Messages, whose queue
/// it is: the message about to come in `channel` goes, or wasn't sent.
#[cfg(feature = "discord")]
#[derive(Clone, Copy, Debug)]
pub enum TimedAsk<'a> {
    Arm {
        channel: &'a str,
        after_ms: u64,
        held: std::time::Duration,
    },
    Disarm {
        channel: &'a str,
    },
}

/// Who may take what's asked of Timed Messages in place of this process.
#[cfg(feature = "discord")]
static TIMED_ELSEWHERE: std::sync::OnceLock<fn(TimedAsk<'_>) -> bool> = std::sync::OnceLock::new();

/// Has `take` asked first of each arming: true when another process has it.
#[cfg(feature = "discord")]
pub fn hand_timed(take: fn(TimedAsk<'_>) -> bool) {
    TIMED_ELSEWHERE.set(take).ok();
}

#[cfg(feature = "discord")]
fn timed_elsewhere(ask: TimedAsk<'_>) -> bool {
    TIMED_ELSEWHERE.get().is_some_and(|take| take(ask))
}

/// Timed Messages: the next message this account sends in Discord's
/// `channel` is deleted `after_ms` after it's sent.
#[cfg(feature = "discord")]
pub fn arm_timed(channel: &str, after_ms: u64, held: std::time::Duration) {
    if timed_elsewhere(TimedAsk::Arm {
        channel,
        after_ms,
        held,
    }) {
        return;
    }
    backcord_discord::service::arm_timed(channel, after_ms, held);
}

/// Timed Messages: what was armed for `room` wasn't sent, so its next
/// message isn't deleted in its place.
#[cfg(feature = "discord")]
pub fn disarm_timed(room: &str) {
    if let Some((_, channel)) = crate::discord::parse_room(room)
        && !timed_elsewhere(TimedAsk::Disarm { channel })
    {
        backcord_discord::service::disarm_timed(channel);
    }
}

/// Reply Ping Control: whether a new reply mentions the person it replies
/// to, by who they are and then by its mode; [`ReplyPings::OFF`] leaves
/// it to the usual (Settings' "Ping on reply" and the reply bar's @).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReplyPings {
    pub mode: ReplyPingMode,
    /// Discord user ids always mentioned, and never mentioned; a person in
    /// both is never mentioned.
    pub always: Vec<String>,
    pub never: Vec<String>,
}

/// Reply Ping Control's mode for those in neither list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReplyPingMode {
    /// As Settings' "Ping on reply" says.
    #[default]
    Usual,
    Always,
    Never,
}

impl ReplyPings {
    pub const OFF: Self = Self {
        mode: ReplyPingMode::Usual,
        always: Vec::new(),
        never: Vec::new(),
    };

    /// Whether a reply to `author` (a Discord user id, if known) mentions
    /// them, `usual` being what it would without the feature.
    pub fn ping(&self, author: Option<&str>, usual: bool) -> bool {
        if let Some(author) = author {
            if self.never.iter().any(|id| id == author) {
                return false;
            }
            if self.always.iter().any(|id| id == author) {
                return true;
            }
        }
        match self.mode {
            ReplyPingMode::Usual => usual,
            ReplyPingMode::Always => true,
            ReplyPingMode::Never => false,
        }
    }
}

static REPLY_PINGS: std::sync::RwLock<ReplyPings> = std::sync::RwLock::new(ReplyPings::OFF);

#[cfg(test)]
thread_local! {
    /// A test's own Reply Ping Control: off unless the test turns it on.
    static TEST_REPLY_PINGS: std::cell::RefCell<ReplyPings> = const { std::cell::RefCell::new(ReplyPings::OFF) };
}

/// Sets Reply Ping Control; [`ReplyPings::OFF`] turns it off.
pub fn set_reply_pings(pings: ReplyPings) {
    #[cfg(test)]
    TEST_REPLY_PINGS.with(|kept| *kept.borrow_mut() = pings.clone());
    *REPLY_PINGS
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = pings;
}

/// Whether a new reply to `author` mentions them, as Reply Ping Control
/// decides; `usual` while it's off.
pub fn reply_ping_for(author: Option<&str>, usual: bool) -> bool {
    #[cfg(test)]
    return TEST_REPLY_PINGS.with(|kept| kept.borrow().ping(author, usual));
    #[cfg(not(test))]
    REPLY_PINGS
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .ping(author, usual)
}

/// The Discord user ids in a list as written: runs of 17 to 20 digits,
/// whatever is between them.
pub fn user_ids(written: &str) -> Vec<String> {
    written
        .split(|c: char| !c.is_ascii_digit())
        .filter(|run| (17..=20).contains(&run.len()))
        .map(str::to_owned)
        .collect()
}

/// Quick Reply: Ctrl+Up and Ctrl+Down pick the message to reply to, and
/// with Shift one of this account's to edit.
static QUICK_REPLY: Shared<bool> = Shared::<bool>::new(false);

pub fn set_quick_reply(on: bool) {
    QUICK_REPLY.store(on);
}

pub fn quick_reply() -> bool {
    QUICK_REPLY.load()
}

/// Unindent: code blocks lose the indent all their lines share.
static UNINDENT: Shared<bool> = Shared::<bool>::new(false);

pub fn set_unindent(on: bool) {
    UNINDENT.store(on);
}

pub fn unindent() -> bool {
    UNINDENT.load()
}

/// `text` without the leading whitespace all its non-blank lines share,
/// tabs counted as one character each.
pub fn unindented(text: &str) -> std::borrow::Cow<'_, str> {
    let shared = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.len() - line.trim_start_matches([' ', '\t']).len())
        .min()
        .unwrap_or(0);
    if shared == 0 {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    for (index, line) in text.split('\n').enumerate() {
        if index > 0 {
            out.push('\n');
        }
        let cut = line
            .char_indices()
            .take_while(|(at, c)| *at < shared && (*c == ' ' || *c == '\t'))
            .count();
        out.push_str(&line[cut..]);
    }
    std::borrow::Cow::Owned(out)
}

/// More Jumbo Emoji: a message of nothing but emoji shows them large up to
/// this many rather than Discord's 30.
static MORE_JUMBO: Shared<bool> = Shared::<bool>::new(false);

pub fn set_more_jumbo(on: bool) {
    MORE_JUMBO.store(on);
}

/// The most emoji a message of nothing but emoji shows large.
pub fn jumbo_limit() -> usize {
    if MORE_JUMBO.load() { 200 } else { 30 }
}

/// Message Colors: a swatch after each `#rrggbb` colour in messages.
static MESSAGE_COLORS: Shared<bool> = Shared::<bool>::new(false);

pub fn set_message_colors(on: bool) {
    MESSAGE_COLORS.store(on);
}

pub fn message_colors() -> bool {
    MESSAGE_COLORS.load()
}

/// The `#rgb` and `#rrggbb` colours written in `text`, each where it ends
/// and its colour as `0xrrggbb`; not inside a longer word or number.
pub fn colors_in(text: &str) -> Vec<(usize, u32)> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(offset) = text[at..].find('#') {
        let start = at + offset;
        at = start + 1;
        if start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'&') {
            continue;
        }
        let digits = bytes[start + 1..]
            .iter()
            .take_while(|byte| byte.is_ascii_hexdigit())
            .count();
        if digits != 6 && digits != 3 {
            continue;
        }
        let end = start + 1 + digits;
        if bytes
            .get(end)
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
        {
            continue;
        }
        let hex = &text[start + 1..end];
        let full: String = if digits == 3 {
            hex.chars().flat_map(|c| [c, c]).collect()
        } else {
            hex.to_owned()
        };
        if let Ok(rgb) = u32::from_str_radix(&full, 16) {
            found.push((end, rgb));
        }
        at = end;
    }
    found
}

/// URL Highlighter: the words links are highlighted for, lowercased; none
/// while it's off.
static URL_PATTERNS: std::sync::RwLock<Vec<String>> = std::sync::RwLock::new(Vec::new());

/// URL Highlighter: on with the words as Settings has them, separated by
/// commas or lines.
pub fn set_url_patterns(on: bool, list: &str) {
    let words = if on { word_list(list) } else { Vec::new() };
    *URL_PATTERNS
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = words;
}

/// Whether URL Highlighter highlights the link `url`.
pub fn url_highlighted(url: &str) -> bool {
    let patterns = URL_PATTERNS
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if patterns.is_empty() || !(url.starts_with("http://") || url.starts_with("https://")) {
        return false;
    }
    let url = url.to_lowercase();
    patterns
        .iter()
        .any(|pattern| url.contains(pattern.as_str()))
}

/// Whether URL Highlighter has anything to highlight.
pub fn highlights_urls() -> bool {
    !URL_PATTERNS
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_empty()
}

/// The words of a Settings list: separated by commas or lines, trimmed,
/// lowercased, the empty ones left out.
pub fn word_list(list: &str) -> Vec<String> {
    list.split([',', '\n'])
        .map(|word| word.trim().to_lowercase())
        .filter(|word| !word.is_empty())
        .collect()
}

/// Content Warning: the words that cover a message until it's clicked,
/// lowercased; none while it's off.
static WARNED_WORDS: std::sync::RwLock<Vec<String>> = std::sync::RwLock::new(Vec::new());

/// Content Warning: on with the words as Settings has them.
pub fn set_content_warning(on: bool, list: &str) {
    let words = if on { word_list(list) } else { Vec::new() };
    *WARNED_WORDS
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = words;
}

/// Whether Content Warning covers a message saying `body`.
pub fn content_warned(body: &str) -> bool {
    says_any(&WARNED_WORDS, body)
}

/// Hide Messages: the messages hidden here, by item, until BACKCORD
/// closes.
static HIDDEN_ITEMS: std::sync::RwLock<Vec<String>> = std::sync::RwLock::new(Vec::new());

/// Hide Messages: `item` hidden until BACKCORD closes.
pub fn hide_item(item: &str) {
    let mut hidden = HIDDEN_ITEMS
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if !hidden.iter().any(|known| known == item) {
        hidden.push(item.to_owned());
    }
}

/// Hide Messages: every message hidden shows again.
pub fn unhide_items() {
    HIDDEN_ITEMS
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clear();
}

/// How many messages Hide Messages hides.
pub fn hidden_items() -> usize {
    HIDDEN_ITEMS
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .len()
}

/// Whether Hide Messages hides the message `item`.
pub fn hides_item(item: &str) -> bool {
    HIDDEN_ITEMS
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .any(|known| known == item)
}

/// ImageLink: a message of a picture's link alone keeps its link.
pub fn set_keep_image_links(on: bool) {
    #[cfg(feature = "discord")]
    backcord_discord::message::set_keep_image_links(on);
    #[cfg(not(feature = "discord"))]
    let _ = on;
}

/// Don't Round My Timestamps: Discord's relative times (`<t:…:R>`) count
/// whole units, rounded down, so 7.6 years read as 7.
pub fn set_floor_relative(on: bool) {
    #[cfg(feature = "discord")]
    backcord_discord::message::set_floor_relative(on);
    #[cfg(not(feature = "discord"))]
    let _ = on;
}

#[cfg(test)]
mod tc2_tests {
    use super::*;

    #[test]
    fn unindent_takes_off_the_shared_indent() {
        assert_eq!(unindented("    a\n      b\n\n    c"), "a\n  b\n\nc");
        assert_eq!(unindented("a\n  b"), "a\n  b");
        assert_eq!(unindented("\tx\n\ty"), "x\ny");
    }

    #[test]
    fn colours_are_found_where_they_stand_alone() {
        assert_eq!(colors_in("red #ff0000!"), vec![(11, 0xff0000)]);
        assert_eq!(colors_in("#abc"), vec![(4, 0xaabbcc)]);
        assert!(colors_in("issue#123456 #12345 #ff00001 &#123;").is_empty());
    }

    #[test]
    fn word_lists_split_on_commas_and_lines() {
        assert_eq!(word_list(" Spoiler, gore\n\nX "), ["spoiler", "gore", "x"]);
    }
}

/// Whitelisted Emojis: the emoji that still show as emoji in messages, by
/// their character or name without colons; none while it's off.
static EMOJI_WHITELIST: std::sync::RwLock<Option<Vec<String>>> = std::sync::RwLock::new(None);

/// Whitelisted Emojis: on with the emoji as Settings has them, separated
/// by spaces or commas.
pub fn set_emoji_whitelist(on: bool, list: &str) {
    let allowed = on.then(|| {
        list.split([' ', ',', '\n'])
            .map(|word| word.trim().trim_matches(':').to_owned())
            .filter(|word| !word.is_empty())
            .collect()
    });
    *EMOJI_WHITELIST
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = allowed;
}

/// Whether Whitelisted Emojis leaves any emoji out.
pub fn limits_emoji() -> bool {
    EMOJI_WHITELIST
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_some()
}

/// Whether an emoji, by its character or `:name:` and its shortcode,
/// still shows as an emoji.
pub fn emoji_allowed(emoji: &str, shortcode: &str) -> bool {
    let allowed = EMOJI_WHITELIST
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(allowed) = allowed.as_ref() else {
        return true;
    };
    let (emoji, shortcode) = (emoji.trim_matches(':'), shortcode.trim_matches(':'));
    allowed
        .iter()
        .any(|word| word == emoji || word.eq_ignore_ascii_case(shortcode))
}

#[cfg(all(test, feature = "discord"))]
mod ignore_calls_tests {
    #[test]
    fn ignore_calls_matches_people_and_groups_only_while_on() {
        super::set_ignored_callers(true, "990000000000000001, 990000000000000002");
        let person = super::ignores_call("1", Some("990000000000000001"));
        let group = super::ignores_call("990000000000000002", None);
        let other = super::ignores_call("3", Some("4"));
        super::set_ignored_callers(false, "990000000000000001");
        let off = super::ignores_call("1", Some("990000000000000001"));
        assert!(person && group);
        assert!(!other && !off);
    }
}

#[cfg(test)]
mod keyword_tests {
    /// A word matches as a word, as Discord's keyword filters do; a `*`
    /// lets it be part of a longer one on its side.
    #[test]
    fn a_keyword_is_a_whole_word_unless_starred() {
        assert!(super::says("you ass!", "ass"));
        assert!(!super::says("first class", "ass"));
        assert!(super::says("first class", "*ass"));
        assert!(super::says("assets", "ass*"));
        assert!(!super::says("assets", "*ass"));
        assert!(super::says("bad word here", "bad word"));
        assert!(!super::says("anything", "*"));
    }
}
