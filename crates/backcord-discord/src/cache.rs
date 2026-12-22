//! Discord as BACKCORD last saw it, on disk, so the next start shows it at once
//! while BACKCORD connects, and Discord's answers replace it as they come.
//!
//! - `discord-account.json`: who the account is, its servers and their
//!   channels, its DMs, friends and status; the names BACKCORD learned, which
//!   messages and member lists show people by; the member lists shown
//!   lately; and the unread state with the versions the next IDENTIFY tells
//!   Discord, saved with the servers whose versions go with it (see
//!   [`crate::service::ClientState`]). Calls and who is in voice are left out, since they're over by
//!   then. Written at most every [`SAVE_DELAY`] while connected.
//! - `discord-messages/`: each channel shown lately, its newest
//!   [`CHANNEL_MESSAGES`] messages, for the [`CHANNELS`] used last.
//! - `discord-profiles/`: each profile shown lately, outside servers or in
//!   one, as Discord last gave it, for the [`PROFILES`] shown last. A card
//!   shows it at once while Discord's answer comes.
//! - `discord-media/`: avatars, banners, server icons, emoji and stickers,
//!   and the media proxy's previews of attachments and links, each kept once
//!   for the sizes it serves, in a small and a large tier with budgets of
//!   their own; see [`media`]. Settings › Advanced shows what they take,
//!   sets how much they may and clears them.
//! - `discord-videos/`: the video playing, while it does; see [`videos`].
//! - `discord-build-number`: the web client's build number as its page last
//!   gave it, so a start connects with it at once; see
//!   [`crate::api::Api::learn_build_number`].
//! - `discord-desktop-version`: the desktop app's version as Discord's
//!   update server last gave it, which BACKCORD says it is.
//! - `discord-auto-delete.json`: the messages Auto Delete has yet to
//!   delete, by channel and message id, with when each goes; see
//!   `service/auto_delete.rs`.
//! - `discord-message-log.json` and `discord-message-log/`: Message
//!   Logger's log of deleted and edited messages, and the files of deleted
//!   ones, when Settings keep them; see `backcord_core::message_log`.
//! - `discord-send-trail.json`: Backy Scanner's Send Trail, the messages
//!   this account sent while it recorded; see `backcord_core::send_trail`.
//! - `discord-presence-lab.json` and `discord-mutual-scanner.json`: Backy
//!   Scanner's Presence Lab (the people this account chose to follow, its
//!   notes on them and the sessions logged from what the gateway already
//!   sent) and Mutual Scanner (the mutual servers and friends of the
//!   profiles opened, and its runs); see `backcord_core::presence_lab` and
//!   `backcord_core::mutual_scanner`.
//! - `Stalking/`: Stalking's logs, a folder for each account and in it one
//!   for each person stalked, plain JSON a day, as the Stalker plug-in it
//!   ports writes them; see `backcord_core::stalking`.
//! - `discord-favorite-gifs.json`: the favourite GIFs, as Discord's settings
//!   last gave them, so the picker shows them before Discord answers.
//! - `discord-gifs/`: a thumbnail of each favourite GIF, by its picture's
//!   address, for as long as the GIF is favourited: see
//!   [`retain_gif_thumbnails`]. The least lately shown go past [`GIFS_SIZE`].
//! - `discord-gif-home/`: the home's pictures, each trending term's first GIF,
//!   fetched ahead so the home shows at once; see [`retain_gif_home`].
//! - `discord-gif-home.json`: the home as Discord last answered it, with when,
//!   so a start within [`GIF_HOME_FRESH`] shows it without asking Discord. It
//!   is public — nobody's data — so it is not sealed.
//! - `discord-server-stickers.json`: each server's own stickers, by its id, as
//!   the picker last had them, so it lists them at once next time.
//! - `discord-profile-frames.json`: every profile frame the shop sells, and
//!   each one a profile showed, by SKU, with when the shop was last asked,
//!   so a card shows its frame at once; see [`profile_frames`]. Public —
//!   the shop's own descriptions — so it is not sealed.
//! - `discord-sticker-packs.json`: Discord's default sticker packs, as the
//!   picker last had them and when, so it shows them at once and fetches
//!   their pictures ahead of opening. Public — every account has the same
//!   ones — so it is not sealed.
//!
//! The files name the login they belong to by a hash of the token, so another
//! account linked meanwhile starts empty, and unlinking deletes them all.
//! Switch Accounts unlinks none: the account, its drafts, logs and favourite
//! GIFs of the login switched away from go aside, to
//! `discord-logins/<login>/`, and come back when it's switched back to (see
//! [`load`]), so it shows at once, as at a start; the pictures, every login's,
//! stay.
//! They're readable only by the user. The account, messages, profiles,
//! favourite GIFs, message log and previews are encrypted, with a key kept beside the
//! token in the OS credential store (see [`sealed`]), so a backup or a disk
//! read without it shows none of them. The pictures, public on Discord's
//! CDN, aren't, nor the video playing, gone once it stops.

mod media;
mod sealed;

pub use media::{
    BUDGETS as MEDIA_BUDGETS, DEFAULT_BUDGET as DEFAULT_MEDIA_BUDGET, Usage as MediaUsage,
};

use std::{
    fmt::Write as _,
    io::{Read, Seek, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, RwLock},
    time::Duration,
};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use tokio::sync::watch;

use crate::{
    member_list::MemberList,
    message::{Message, Names, SavedNames},
    profile::Profile,
    service::{ClientState, Snapshot, Status},
};

/// Changes within this long go to disk together.
const SAVE_DELAY: Duration = Duration::from_secs(20);
/// Where on Discord's CDN the pictures BACKCORD keeps live.
const PICTURE_PATHS: [&str; 15] = [
    "/assets/",
    "/app-assets/",
    "/app-icons/",
    "/avatars/",
    "/banners/",
    "/channel-icons/",
    "/clan-badges/",
    "/role-icons/",
    "/splashes/",
    "/embed/avatars/",
    "/guilds/",
    "/icons/",
    "/media/v1/collectibles-shop/",
    "/emojis/",
    "/stickers/",
];
/// The most the favourite GIFs' thumbnails take; the least lately shown go
/// first. A start fetches ahead no further than [`prune`] brings them down to,
/// so it doesn't fetch again what pruning just let go.
const GIFS_SIZE: u64 = 200 * 1024 * 1024;
/// Downloads larger than this aren't kept, such as a file being saved.
const LARGEST_PICTURE: usize = 16 * 1024 * 1024;
/// The most channels whose messages are kept; the least lately used go.
const CHANNELS: usize = 300;
/// Of each channel, the newest messages kept.
pub const CHANNEL_MESSAGES: usize = 100;
/// The most profiles kept; the least lately shown go. One takes 1-5 KB.
const PROFILES: usize = 500;

pub(crate) use sealed::Key;
pub(crate) use sealed::{new_key, read_key, write_key};

static FILE: Mutex<Option<PathBuf>> = Mutex::new(None);
/// The pictures kept, once [`keep_in`] says where.
static MEDIA: Mutex<Option<Arc<media::Media>>> = Mutex::new(None);
/// The login whose files are read and written: a hash of its token.
static LOGIN: Mutex<Option<String>> = Mutex::new(None);
/// The key they're encrypted with, while the credential store gives one.
static KEY: Mutex<Option<Key>> = Mutex::new(None);
/// The member lists to save with the account, as the service last kept them.
static LISTS: Mutex<Vec<MemberList>> = Mutex::new(Vec::new());
/// Held while a login's files come in ([`load`]), and while an account is
/// saved, so a save of the login switched away from, ending after the next
/// one started, goes aside with its files, not in the new one's place.
static SWAPPING: Mutex<()> = Mutex::new(());
/// Counts the logins loaded: a session saves in place while it's the last.
static SESSION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[derive(Deserialize)]
struct Saved {
    snapshot: Arc<Snapshot>,
    #[serde(default)]
    names: SavedNames,
    #[serde(default)]
    lists: Vec<MemberList>,
    /// What the next IDENTIFY tells Discord BACKCORD has, saved with the
    /// servers whose versions it goes with; none in a cache from before.
    #[serde(default)]
    state: Option<ClientState>,
}

/// [`Saved`] as it's written, from what the service holds rather than
/// copies of it.
#[derive(Serialize)]
struct Saving<'a> {
    snapshot: &'a Snapshot,
    names: LockedNames<'a>,
    lists: &'a [MemberList],
    state: Option<&'a ClientState>,
}

/// The names, read only while they're written, so learning names waits
/// for them alone rather than the whole account.
struct LockedNames<'a>(&'a RwLock<Names>);

impl Serialize for LockedNames<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let names = self
            .0
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        names.saving().serialize(serializer)
    }
}

/// What the account file held for this login.
#[derive(Default)]
pub(crate) struct Loaded {
    pub snapshot: Snapshot,
    pub names: Names,
    pub lists: Vec<MemberList>,
    pub state: Option<ClientState>,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Keeps the account in `file` from now on, and the rest beside it.
pub fn keep_in(file: PathBuf) {
    let media = media::Media::open(
        file.with_file_name("discord-media"),
        [
            file.with_file_name("discord-pictures"),
            file.with_file_name("discord-previews"),
        ],
    );
    *lock(&MEDIA) = Some(media.clone());
    *lock(&FILE) = Some(file);
    if let (Some(gifs), Some(messages), Some(profiles), Some(videos)) =
        (gifs(), messages_directory(), profiles_directory(), videos())
    {
        let text = [self::file(), favorite_gifs_file()];
        std::thread::spawn(move || {
            unsealed(text.into_iter().flatten(), [&messages, &profiles]);
            media.scan();
            // Downloads BACKCORD didn't finish before it last closed.
            for_each_file(&gifs, |file| {
                if is_gif_download(file) {
                    let _ = std::fs::remove_file(file);
                }
            });
            prune(&gifs, GIFS_SIZE, usize::MAX);
            prune(&messages, u64::MAX, CHANNELS);
            prune(&profiles, u64::MAX, PROFILES);
            // Videos played before BACKCORD last closed.
            prune(&videos, 0, 0);
        });
    }
}

/// Deletes `files`, and those in `directories`, that BACKCORD kept before it
/// encrypted them.
fn unsealed(files: impl Iterator<Item = PathBuf>, directories: [&Path; 2]) {
    let kept = directories
        .into_iter()
        .filter_map(|directory| std::fs::read_dir(directory).ok())
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path()))
        // Not one being written, which ends in `.partial`.
        .filter(|file| {
            file.extension()
                .is_some_and(|extension| extension == "json")
        });
    for file in files.chain(kept) {
        if file.is_file() && !sealed::is_sealed(&file) {
            let _ = std::fs::remove_file(&file);
        }
    }
}

pub(crate) fn file() -> Option<PathBuf> {
    lock(&FILE).clone()
}

/// Public, account-independent game catalogue, stored beside the account cache.
pub(crate) fn games_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-games.json"))
}

/// The web client's build number as its page last gave it, public and the
/// same for every account, kept beside the account cache. It reads the
/// disk, so the async side calls it off its threads.
pub(crate) fn build_number() -> Option<u64> {
    std::fs::read_to_string(build_number_file()?)
        .ok()?
        .trim()
        .parse()
        .ok()
        .filter(|&number| number > 0)
}

/// Keeps the build number for [`build_number`].
pub(crate) fn keep_build_number(number: u64) {
    let Some(file) = build_number_file() else {
        return;
    };
    if let Err(error) = write_bytes(&file, format!("{number}\n").as_bytes()) {
        tracing::warn!(%error, "could not keep Discord's build number");
    }
}

/// The desktop app's version as Discord's update server last gave it,
/// kept beside the build number. It reads the disk, so the async side
/// calls it off its threads.
pub(crate) fn desktop_version() -> Option<String> {
    let kept = std::fs::read_to_string(file()?.with_file_name("discord-desktop-version")).ok()?;
    Some(kept.trim().to_owned()).filter(|version| !version.is_empty())
}

/// Keeps the desktop version for [`desktop_version`].
pub(crate) fn keep_desktop_version(version: &str) {
    let Some(file) = file().map(|file| file.with_file_name("discord-desktop-version")) else {
        return;
    };
    if let Err(error) = write_bytes(&file, format!("{version}\n").as_bytes()) {
        tracing::warn!(%error, "could not keep Discord's desktop version");
    }
}

/// The desktop app's native build as Discord's update server last gave it,
/// kept beside the desktop version. It reads the disk, so the async side
/// calls it off its threads.
pub(crate) fn native_build_number() -> Option<u64> {
    std::fs::read_to_string(file()?.with_file_name("discord-native-build"))
        .ok()?
        .trim()
        .parse()
        .ok()
        .filter(|&number| number > 0)
}

/// Keeps the native build for [`native_build_number`].
pub(crate) fn keep_native_build_number(number: u64) {
    let Some(file) = file().map(|file| file.with_file_name("discord-native-build")) else {
        return;
    };
    if let Err(error) = write_bytes(&file, format!("{number}\n").as_bytes()) {
        tracing::warn!(%error, "could not keep Discord's native build");
    }
}

/// The id Discord's update server knows this install by, as the desktop
/// app's updater sends it: a random UUID made once and kept beside the
/// account cache, so each start asks as the same install. It names no
/// account. It reads the disk, so the async side calls it off its threads.
pub(crate) fn install_id() -> String {
    let file = file().map(|file| file.with_file_name("discord-install-id"));
    if let Some(kept) = file
        .as_deref()
        .and_then(|file| std::fs::read_to_string(file).ok())
        .map(|kept| kept.trim().to_owned())
        .filter(|kept| kept.len() == 36 && kept.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'))
    {
        return kept;
    }
    let id = crate::client::random_uuid();
    if let Some(file) = file
        && let Err(error) = write_bytes(&file, id.as_bytes())
    {
        tracing::warn!(%error, "could not keep this install's id");
    }
    id
}

fn build_number_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-build-number"))
}

/// This device's purchase token, which Discord's checkout sends with each
/// purchase and Discord may ask to confirm by email the first time: made
/// once, a random UUID, and kept beside the account cache. It names the
/// device, not a card. It reads the disk, so the async side calls it off
/// its threads.
pub(crate) fn purchase_token() -> String {
    let file = file().map(|file| file.with_file_name("discord-purchase-token"));
    if let Some(kept) = file
        .as_deref()
        .and_then(|file| std::fs::read_to_string(file).ok())
        .map(|kept| kept.trim().to_owned())
        .filter(|kept| !kept.is_empty() && kept.len() <= 1024)
    {
        return kept;
    }
    let token = crate::shop::checkout_id();
    if let Some(file) = file
        && let Err(error) = write_bytes(&file, token.as_bytes())
    {
        tracing::warn!(%error, "could not keep the purchase token");
    }
    token
}

/// Where BACKCORD kept the public pictures before [`media`].
fn pictures() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-pictures"))
}

/// Where BACKCORD kept the media proxy's previews before [`media`].
fn previews() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-previews"))
}

fn media() -> Option<Arc<media::Media>> {
    lock(&MEDIA).clone()
}

/// What the kept pictures and previews take on disk; the files kept by
/// BACKCORD before, not moved yet, apart.
pub fn media_usage() -> MediaUsage {
    media().map(|media| media.usage()).unwrap_or_default()
}

/// The bytes the kept pictures and previews may take together.
pub fn media_budget() -> u64 {
    media().map_or(DEFAULT_MEDIA_BUDGET, |media| media.budget())
}

/// Lets the kept pictures and previews take `bytes` from now on, pruning
/// them on a thread of their own if they take more; the next start keeps
/// it. It writes to disk.
pub fn set_media_budget(bytes: u64) {
    if let Some(media) = media() {
        media.set_budget(bytes);
    }
}

/// Deletes every picture and preview kept, at once from the index and on a
/// thread of its own from the disk. They download again as they show.
pub fn clear_media() {
    if let Some(media) = media() {
        media.clear();
    }
}

fn auto_delete_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-auto-delete.json"))
}

/// The messages Auto Delete has yet to delete, for this login. It reads the
/// disk, so the async side calls it off its threads.
pub(crate) fn auto_deletes() -> Vec<crate::service::AutoDeleteWaiting> {
    auto_delete_file()
        .and_then(|file| read_sealed(&file, "the messages to delete"))
        .unwrap_or_default()
}

/// Keeps the messages Auto Delete has yet to delete, as [`auto_deletes`]
/// reads them; none deletes the file.
pub(crate) fn keep_auto_deletes(waiting: &[crate::service::AutoDeleteWaiting]) {
    let Some(file) = auto_delete_file() else {
        return;
    };
    if waiting.is_empty() {
        // Only a login whose files are read: without its key nothing was
        // read, and "none" would delete what it kept.
        if keeps_files() {
            let _ = std::fs::remove_file(&file);
        }
        return;
    }
    if let Err(error) = write_sealed(&file, &waiting) {
        tracing::warn!(%error, "could not keep the messages to delete");
    }
}

fn drafts_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-drafts.json"))
}

/// What was written and not sent in each room, by room id, for this
/// login, as [`keep_drafts`] kept it. It reads the disk, so the async side
/// calls it off its threads.
pub fn drafts() -> std::collections::HashMap<String, String> {
    drafts_file()
        .and_then(|file| read_sealed(&file, "the drafts"))
        .unwrap_or_default()
}

/// Keeps each room's draft for this login, encrypted, as [`drafts`] reads
/// them; none deletes the file.
pub fn keep_drafts(drafts: &std::collections::HashMap<String, String>) {
    let Some(file) = drafts_file() else {
        return;
    };
    if drafts.is_empty() {
        // Only a login whose files are read: without its key nothing was
        // read, and "none" would delete what it kept.
        if keeps_files() {
            let _ = std::fs::remove_file(&file);
        }
        return;
    }
    if let Err(error) = write_sealed(&file, drafts) {
        tracing::warn!(%error, "could not keep the drafts");
    }
}

/// A message bookmarked on this computer only, with Private Bookmarks: what
/// the inbox shows of it, kept even once it's gone from Discord.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct PrivateBookmark {
    pub room: String,
    pub item: String,
    pub saved_at: u64,
    pub id: String,
    pub author: String,
    pub author_id: String,
    pub avatar: Option<String>,
    pub at: u64,
    pub text: String,
    pub files: usize,
}

fn private_bookmarks_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-private-bookmarks.json"))
}

/// Private Bookmarks' messages for this login, as
/// [`keep_private_bookmarks`] kept them.
pub fn private_bookmarks() -> Vec<PrivateBookmark> {
    private_bookmarks_file()
        .and_then(|file| read_sealed(&file, "the private bookmarks"))
        .unwrap_or_default()
}

/// Keeps Private Bookmarks' messages for this login, encrypted; none
/// deletes the file.
pub fn keep_private_bookmarks(bookmarks: &[PrivateBookmark]) {
    let Some(file) = private_bookmarks_file() else {
        return;
    };
    if bookmarks.is_empty() {
        // Only a login whose files are read: without its key nothing was
        // read, and "none" would delete what it kept.
        if keeps_files() {
            let _ = std::fs::remove_file(&file);
        }
        return;
    }
    if let Err(error) = write_sealed(&file, &bookmarks) {
        tracing::warn!(%error, "could not keep the private bookmarks");
    }
}

fn secret_chats_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-secret-chats.json"))
}

/// Encrypted Messages' passwords, by channel id, for this login, as
/// [`keep_secret_chats`] kept them.
pub fn secret_chats() -> std::collections::HashMap<String, crate::secret::Chat> {
    secret_chats_file()
        .and_then(|file| read_sealed(&file, "the encrypted chats"))
        .unwrap_or_default()
}

/// Keeps Encrypted Messages' passwords for this login, encrypted; none
/// deletes the file.
pub fn keep_secret_chats(chats: &std::collections::HashMap<String, crate::secret::Chat>) {
    let Some(file) = secret_chats_file() else {
        return;
    };
    if chats.is_empty() {
        // Only a login whose files are read: without its key nothing was
        // read, and "none" would delete what it kept.
        if keeps_files() {
            let _ = std::fs::remove_file(&file);
        }
        return;
    }
    if let Err(error) = write_sealed(&file, chats) {
        tracing::warn!(%error, "could not keep the encrypted chats");
    }
}

fn message_log_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-message-log.json"))
}

/// Stalking's logs, beside the account cache: a folder for each account,
/// plain JSON as the Stalker plug-in it ports writes them; see
/// `backcord_core::stalking`.
pub fn stalking_folder() -> Option<PathBuf> {
    Some(file()?.with_file_name("Stalking"))
}

fn message_log_folder() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-message-log"))
}

/// Whether a linked login's files are read and kept now: its folder is
/// known and its key read.
pub fn keeps_files() -> bool {
    file().is_some() && current_key().is_some() && current_login().is_some()
}

/// Message Logger's log for this login, as [`keep_message_log`] kept it.
/// It reads the disk, so the async side calls it off its threads.
pub fn message_log<T: DeserializeOwned>() -> Option<T> {
    read_sealed(&message_log_file()?, "the message log")
}

/// Keeps Message Logger's log for this login, encrypted; none deletes it.
pub fn keep_message_log(log: Option<&impl Serialize>) {
    let Some(file) = message_log_file() else {
        return;
    };
    let Some(log) = log else {
        // Only a login whose files are read: without its key nothing was
        // read, and "none" would delete what it kept.
        if keeps_files() {
            let _ = std::fs::remove_file(&file);
        }
        return;
    };
    if let Err(error) = write_sealed(&file, log) {
        tracing::warn!(%error, "could not keep the message log");
    }
}

fn send_trail_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-send-trail.json"))
}

/// Backy Scanner's Send Trail for this login: the messages this account
/// sent while it recorded, as [`keep_send_trail`] kept them. It reads the
/// disk, so the async side calls it off its threads.
pub fn send_trail<T: DeserializeOwned>() -> Option<T> {
    read_sealed(&send_trail_file()?, "the send trail")
}

/// Keeps Send Trail for this login, encrypted; none deletes it.
pub fn keep_send_trail(trail: Option<&impl Serialize>) {
    let Some(file) = send_trail_file() else {
        return;
    };
    let Some(trail) = trail else {
        // Only a login whose files are read: without its key nothing was
        // read, and "none" would delete what it kept.
        if keeps_files() {
            let _ = std::fs::remove_file(&file);
        }
        return;
    };
    if let Err(error) = write_sealed(&file, trail) {
        tracing::warn!(%error, "could not keep the send trail");
    }
}

fn presence_lab_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-presence-lab.json"))
}

/// Backy Scanner's Presence Lab for this login, as [`keep_presence_lab`]
/// kept it. It reads the disk, so callers read it off the async threads.
pub fn presence_lab<T: DeserializeOwned>() -> Option<T> {
    read_sealed(&presence_lab_file()?, "the presence lab")
}

/// Keeps Presence Lab for this login, encrypted; none deletes it.
pub fn keep_presence_lab(lab: Option<&impl Serialize>) {
    let Some(file) = presence_lab_file() else {
        return;
    };
    let Some(lab) = lab else {
        // Only a login whose files are read: without its key nothing was
        // read, and "none" would delete what it kept.
        if keeps_files() {
            let _ = std::fs::remove_file(&file);
        }
        return;
    };
    if let Err(error) = write_sealed(&file, lab) {
        tracing::warn!(%error, "could not keep the presence lab");
    }
}

fn badge_farm_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-badge-farm.json"))
}

/// BadgeFarmer's ledger for this login, as [`keep_badge_farm`] kept it. It
/// reads the disk, so callers read it off the async threads.
pub fn badge_farm<T: DeserializeOwned>() -> Option<T> {
    read_sealed(&badge_farm_file()?, "BadgeFarmer's ledger")
}

/// Keeps BadgeFarmer's ledger for this login, encrypted.
pub fn keep_badge_farm(ledger: &impl Serialize) {
    let Some(file) = badge_farm_file() else {
        return;
    };
    if let Err(error) = write_sealed(&file, ledger) {
        tracing::warn!(%error, "could not keep BadgeFarmer's ledger");
    }
}

fn mutual_scanner_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-mutual-scanner.json"))
}

/// Backy Scanner's Mutual Scanner for this login, as
/// [`keep_mutual_scanner`] kept it. It reads the disk, so callers read it
/// off the async threads.
pub fn mutual_scanner<T: DeserializeOwned>() -> Option<T> {
    read_sealed(&mutual_scanner_file()?, "the mutual scanner")
}

/// Keeps Mutual Scanner for this login, encrypted; none deletes it.
pub fn keep_mutual_scanner(kept: Option<&impl Serialize>) {
    let Some(file) = mutual_scanner_file() else {
        return;
    };
    let Some(kept) = kept else {
        // Only a login whose files are read: without its key nothing was
        // read, and "none" would delete what it kept.
        if keeps_files() {
            let _ = std::fs::remove_file(&file);
        }
        return;
    };
    if let Err(error) = write_sealed(&file, kept) {
        tracing::warn!(%error, "could not keep the mutual scanner");
    }
}

fn scheduled_messages_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-scheduled-messages.json"))
}

/// Scheduled Messages' queue for this login, as [`keep_scheduled_messages`]
/// kept it.
pub fn scheduled_messages<T: DeserializeOwned>() -> Option<T> {
    read_sealed(&scheduled_messages_file()?, "the scheduled messages")
}

/// Keeps Scheduled Messages' queue for this login, encrypted; none
/// deletes the file.
pub fn keep_scheduled_messages(queue: Option<&impl Serialize>) {
    let Some(file) = scheduled_messages_file() else {
        return;
    };
    let Some(queue) = queue else {
        // Only a login whose files are read: without its key nothing was
        // read, and "none" would delete what it kept.
        if keeps_files() {
            let _ = std::fs::remove_file(&file);
        }
        return;
    };
    if let Err(error) = write_sealed(&file, queue) {
        tracing::warn!(%error, "could not keep the scheduled messages");
    }
}

/// Keeps a file of a message Message Logger logged, encrypted, as `name`
/// (digits and `-` alone) in its folder; whether it was kept.
pub fn keep_logged_file(name: &str, data: &[u8]) -> bool {
    let Some(folder) = message_log_folder().filter(|_| logged_name(name)) else {
        return false;
    };
    let kept = write_sealed_with(&folder.join(name), |sealing| {
        sealing.write_all(data)?;
        Ok(())
    });
    match kept {
        Ok(()) => keeps_files(),
        Err(error) => {
            tracing::warn!(%error, "could not keep a logged message's file");
            false
        }
    }
}

/// A file [`keep_logged_file`] kept, as it was.
pub fn logged_file(name: &str) -> Option<Vec<u8>> {
    let folder = message_log_folder().filter(|_| logged_name(name))?;
    let mut data = Vec::new();
    open_sealed(&folder.join(name))
        .ok()?
        .read_to_end(&mut data)
        .ok()?;
    Some(data)
}

/// A name [`keep_logged_file`] gives: no path in it.
fn logged_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'-')
}

/// Whether `file` is sealed as another login's than the one linked.
fn another_login(file: &Path) -> bool {
    let (Some(key), Some(login)) = (current_key(), current_login()) else {
        return false;
    };
    sealed::open(file, &key).is_ok_and(|(owner, _)| owner != login)
}

/// Deletes this login's logged files not named in `kept`, then the oldest
/// until those left take at most `size` bytes; the names of those left.
pub fn retain_logged_files(kept: &std::collections::HashSet<String>, size: u64) -> Vec<String> {
    let Some(folder) = message_log_folder() else {
        return vec![];
    };
    let Ok(entries) = std::fs::read_dir(&folder) else {
        return vec![];
    };
    let mut left: Vec<_> = entries
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let name = entry.file_name().to_str()?.to_owned();
            let path = entry.path();
            // Another account's, kept with its log until it's switched back to.
            if another_login(&path) {
                return None;
            }
            if !kept.contains(&name) {
                let _ = std::fs::remove_file(&path);
                return None;
            }
            let metadata = entry.metadata().ok()?;
            Some((metadata.modified().ok()?, metadata.len(), name, path))
        })
        .collect();
    let mut total: u64 = left.iter().map(|(_, length, ..)| length).sum();
    left.sort();
    let mut at = 0;
    while total > size && at < left.len() {
        if std::fs::remove_file(&left[at].3).is_ok() {
            total -= left[at].1;
        }
        at += 1;
    }
    left.drain(..at);
    left.into_iter().map(|(_, _, name, _)| name).collect()
}

/// Deletes Message Logger's log and its files.
pub fn forget_message_log() {
    keep_message_log(None::<&()>);
    if let Some(folder) = message_log_folder() {
        let _ = std::fs::remove_dir_all(folder);
    }
}

fn favorite_gifs_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-favorite-gifs.json"))
}

/// The favourite GIFs kept for this login. It reads the disk, so the async
/// side calls it off its threads.
pub fn favorite_gifs() -> Option<Vec<crate::gifs::Favorite>> {
    // As Discord's settings carry them: see [`crate::gifs::write_favorites`].
    let settings: String = read_sealed(&favorite_gifs_file()?, "the saved favourite GIFs")?;
    crate::gifs::read_favorites(&settings)
}

/// How many pictures this login has kept, for telling a start that has never
/// shown one from one whose cache was filled before. Until the index is
/// read, the files in the small tier and those kept before.
pub fn pictures_kept() -> usize {
    match media() {
        Some(media) if media.ready() => media.usage().files as usize,
        _ => [
            file().map(|file| file.with_file_name("discord-media").join("small")),
            pictures(),
        ]
        .into_iter()
        .flatten()
        .map(|folder| kept_in(&folder))
        .sum(),
    }
}

/// The files `folder` holds, which is none that isn't there.
fn kept_in(folder: &std::path::Path) -> usize {
    std::fs::read_dir(folder)
        .map(|entries| entries.filter_map(Result::ok).count())
        .unwrap_or(0)
}

/// Keeps the favourite GIFs for this login, as [`favorite_gifs`] reads them.
pub fn keep_favorite_gifs(favorites: &[crate::gifs::Favorite]) {
    let Some(file) = favorite_gifs_file() else {
        return;
    };
    if let Err(error) = write_sealed(&file, &crate::gifs::write_favorites(favorites)) {
        tracing::warn!(%error, "could not save the favourite GIFs");
    }
}

fn gifs() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-gifs"))
}

fn gif_home() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-gif-home"))
}

fn gif_home_answer_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-gif-home.json"))
}

/// How long the home Discord answered is shown before it is asked for again:
/// its terms are trending ones, which move daily.
pub const GIF_HOME_FRESH: u64 = 24 * 60 * 60 * 1000;

/// The GIF picker's home as Discord last answered it: its terms with their first
/// GIF, the Trending GIFs tile's GIF, and when the answer came.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct KeptHome {
    /// When Discord's answer came, in Unix milliseconds.
    pub fetched: u64,
    pub terms: Vec<KeptTerm>,
    pub preview: Option<KeptHomeGif>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct KeptTerm {
    pub name: String,
    pub src: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct KeptHomeGif {
    pub id: Option<String>,
    pub url: String,
    pub src: String,
    pub gif_src: String,
    pub width: u32,
    pub height: u32,
}

/// The home Discord last answered, read from the disk.
pub fn gif_home_answer() -> Option<KeptHome> {
    read_home(&gif_home_answer_file()?)
}

/// [`gif_home_answer`] in the file given, which a test can give it.
fn read_home(file: &std::path::Path) -> Option<KeptHome> {
    serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()
}

/// Keeps the home Discord just answered, stamped with the time, so a start
/// within [`GIF_HOME_FRESH`] shows it without asking again.
pub fn keep_gif_home_answer(home: &KeptHome) {
    let Some(file) = gif_home_answer_file() else {
        return;
    };
    write_home(&file, home);
}

/// [`keep_gif_home_answer`] into the file given, which a test can give it.
fn write_home(file: &std::path::Path, home: &KeptHome) {
    let Ok(text) = serde_json::to_vec(home) else {
        return;
    };
    if let Err(error) = write_bytes(file, &text) {
        tracing::warn!(%error, "could not keep the GIF picker's home");
    }
}

/// Whether an answer that came at `fetched` is still worth showing.
pub fn gif_home_is_fresh(fetched: u64) -> bool {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_millis() as u64)
        .unwrap_or_default();
    now.saturating_sub(fetched) < GIF_HOME_FRESH
}

/// Where the thumbnail of the favourite GIF whose picture is at `url` is
/// kept, and where its picture downloads to first.
fn gif_file(url: &str) -> Option<PathBuf> {
    Some(gifs()?.join(hash(url)))
}

/// The thumbnail kept of the favourite GIF whose picture is at `url`.
pub fn kept_gif(url: &str) -> Option<PathBuf> {
    let file = gif_file(url).filter(|file| file.is_file())?;
    // Shown now, so pruning keeps it longer.
    touch(&file);
    Some(file)
}

/// Whether a thumbnail is kept of the favourite GIF whose picture is at `url`,
/// without counting as showing it.
pub fn has_gif(url: &str) -> bool {
    gif_file(url).is_some_and(|file| file.is_file())
}

/// Remembers that a start shouldn't ask for the favourite GIF at `url` again,
/// being too large to fetch ahead or gone: asking at every start would cost a
/// request each. A tile still asks when it shows.
pub fn skip_gif_ahead(url: &str) {
    if let Some(file) = gif_file(url) {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        let _ = open_in_folder(&options, &file.with_extension("skip"));
    }
}

/// Whether [`skip_gif_ahead`] remembers the favourite GIF at `url`.
pub fn gif_ahead_skipped(url: &str) -> bool {
    gif_file(url).is_some_and(|file| file.with_extension("skip").is_file())
}

/// How many more bytes a start may fetch ahead into `discord-gifs/`.
pub fn gif_room() -> u64 {
    let Some(directory) = gifs() else { return 0 };
    let mut used = 0;
    for_each_file(&directory, |file| {
        used += std::fs::metadata(file).map_or(0, |metadata| metadata.len());
    });
    (GIFS_SIZE / 4 * 3).saturating_sub(used)
}

/// Runs `each` on the files in `directory`.
fn for_each_file(directory: &Path, mut each: impl FnMut(&Path)) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        each(&entry.path());
    }
}

fn is_gif_download(file: &Path) -> bool {
    file.extension()
        .is_some_and(|extension| extension == "download")
}

/// The home's picture kept for the GIF at `url`, which a tile reads.
pub fn kept_gif_home(url: &str) -> Option<PathBuf> {
    let file = gif_home()?.join(hash(url));
    file.is_file().then_some(file)
}

/// Keeps the home's picture at `url`, downloaded to `from`, as it came, for
/// its tile to animate from.
pub fn keep_gif_home(url: &str, from: &Path) -> Option<PathBuf> {
    let file = gif_home()?.join(hash(url));
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).ok()?;
    }
    match std::fs::rename(from, &file) {
        Ok(()) => Some(file),
        Err(error) => {
            tracing::warn!(%error, "could not keep one of the home's GIFs");
            None
        }
    }
}

/// Keeps the home's pictures of exactly the GIFs at `urls`: the home is what it
/// shows now, so a picture it no longer offers goes.
pub fn retain_gif_home(urls: &[String]) {
    if let Some(directory) = gif_home() {
        retain_gifs_in(&directory, urls);
    }
}

/// Keeps thumbnails of no GIFs but the favourites at `urls`: one of a GIF
/// nobody favourites any more goes, whatever room is left.
pub fn retain_gif_thumbnails(urls: &[String]) {
    if let Some(directory) = gifs() {
        retain_gifs_in(&directory, urls);
    }
}

/// Deletes the pictures in `directory` of GIFs other than those at `urls`,
/// though not a download, which may be in progress.
fn retain_gifs_in(directory: &Path, urls: &[String]) {
    let keep: std::collections::HashSet<PathBuf> =
        urls.iter().map(|url| directory.join(hash(url))).collect();
    for_each_file(directory, |file| {
        if !keep.contains(&file.with_extension("")) && !is_gif_download(file) {
            let _ = std::fs::remove_file(file);
        }
    });
}

/// A new file to download the picture at `url` into, before it becomes the
/// favourite's thumbnail or makes one. It's this download's alone: two of one
/// GIF at once don't write over each other.
pub fn gif_download(url: &str) -> Option<(PathBuf, std::fs::File)> {
    static DOWNLOADS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let number = DOWNLOADS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let file = gif_file(url)?.with_extension(format!("{number}.download"));
    std::fs::create_dir_all(file.parent()?).ok()?;
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let opened = options.open(&file).ok()?;
    Some((file, opened))
}

/// Keeps `thumbnail` as the favourite's at `url`: a file to move there, as a
/// download from [`gif_download`] is, or bytes to write.
pub fn keep_gif(url: &str, thumbnail: KeptGif<'_>) -> Option<PathBuf> {
    let file = gif_file(url)?;
    let kept = match thumbnail {
        KeptGif::File(from) => std::fs::rename(from, &file).map_err(anyhow::Error::from),
        KeptGif::Bytes(data) => write_bytes(&file, data),
    };
    match kept {
        Ok(()) => Some(file),
        Err(error) => {
            tracing::warn!(%error, "could not keep a favourite GIF's thumbnail");
            None
        }
    }
}

/// A favourite GIF's thumbnail to keep.
pub enum KeptGif<'a> {
    File(&'a Path),
    Bytes(&'a [u8]),
}

fn profile_frames_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-profile-frames.json"))
}

/// How long the shop's list of profile frames is used before it is asked
/// again: it changes when Discord sells new ones.
pub const PROFILE_FRAMES_FRESH: u64 = 24 * 60 * 60 * 1000;

/// The profile frames the shop described, by SKU (none for a SKU that
/// isn't a frame), and when the shop's list last came.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct KeptFrames {
    /// When the shop's list came, in Unix milliseconds; 0 for never.
    pub fetched: u64,
    pub frames: std::collections::HashMap<String, Option<Vec<crate::profile::FrameLayer>>>,
}

/// The profile frames kept. It reads the disk, so the async side calls it
/// off its threads.
pub fn profile_frames() -> Option<KeptFrames> {
    read_frames(&profile_frames_file()?)
}

/// [`profile_frames`] from `file`, which a test can give it.
fn read_frames(file: &Path) -> Option<KeptFrames> {
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

/// Keeps the profile frames, for the next start.
pub fn keep_profile_frames(kept: &KeptFrames) {
    let Some(file) = profile_frames_file() else {
        return;
    };
    write_frames(&file, kept);
}

/// [`keep_profile_frames`] into `file`, which a test can give it.
fn write_frames(file: &Path, kept: &KeptFrames) {
    let Ok(text) = serde_json::to_vec(kept) else {
        return;
    };
    if let Err(error) = write_bytes(file, &text) {
        tracing::warn!(%error, "could not keep the profile frames");
    }
}

/// Whether the shop's list that came at `fetched` is still worth using
/// without asking again.
pub fn profile_frames_are_fresh(fetched: u64) -> bool {
    now().saturating_sub(fetched) < PROFILE_FRAMES_FRESH
}

fn profile_effects_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-profile-effects.json"))
}

/// The profile effect the shop's catalog sold as `sku`, as it was kept: the
/// file holds every effect, read only for one not shown lately. It reads
/// the disk, so the async side calls it off its threads.
pub fn profile_effect(sku: &str) -> Option<crate::profile_effect::Kept> {
    read_effect(&profile_effects_file()?, sku)
}

/// Whether the catalog's profile effects are kept, as they are once it came.
pub fn profile_effects_kept() -> bool {
    profile_effects_file().is_some_and(|file| file.is_file())
}

/// [`profile_effect`] from `file`, which a test can give it.
fn read_effect(file: &Path, sku: &str) -> Option<crate::profile_effect::Kept> {
    let mut effects: std::collections::HashMap<String, crate::profile_effect::Kept> =
        serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    effects.remove(sku)
}

/// Keeps the catalog's profile effects, for the next ones shown.
pub fn keep_profile_effects(effects: &[(String, crate::profile_effect::Kept)]) {
    let Some(file) = profile_effects_file() else {
        return;
    };
    write_effects(&file, effects);
}

/// [`keep_profile_effects`] into `file`, which a test can give it.
fn write_effects(file: &Path, effects: &[(String, crate::profile_effect::Kept)]) {
    let by_sku: std::collections::BTreeMap<&str, &crate::profile_effect::Kept> = effects
        .iter()
        .map(|(sku, effect)| (sku.as_str(), effect))
        .collect();
    let Ok(text) = serde_json::to_vec(&by_sku) else {
        return;
    };
    if let Err(error) = write_bytes(file, &text) {
        tracing::warn!(%error, "could not keep the profile effects");
    }
}

fn shop_catalog_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-shop-catalog.json"))
}

/// How long the Shop's catalog, as Discord last answered it, is used
/// without asking again in the background: Discord changes it when it
/// sells something new, at most a few times a day.
pub const SHOP_CATALOG_FRESH: u64 = 6 * 60 * 60 * 1000;
/// How old a kept catalog may be and still show while the Shop asks for
/// the latest; an older one is deleted rather than shown.
pub const SHOP_CATALOG_EXPIRES: u64 = 7 * 24 * 60 * 60 * 1000;

/// The Shop's catalog as Discord last answered it
/// (`GET /collectibles-categories/v2`), kept as it came, and when.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptShopCatalog {
    /// When it came, in Unix milliseconds.
    pub fetched: u64,
    pub answer: Vec<u8>,
}

impl KeptShopCatalog {
    /// Whether it's recent enough not to ask Discord again in the
    /// background.
    pub fn fresh(&self) -> bool {
        now().saturating_sub(self.fetched) < SHOP_CATALOG_FRESH
    }
}

/// The Shop's catalog kept, unless it has expired. It reads the disk, so
/// the async side calls it off its threads.
pub fn shop_catalog() -> Option<KeptShopCatalog> {
    read_shop_catalog(&shop_catalog_file()?, now())
}

/// [`shop_catalog`] from `file` at `now`, which a test can give it. The
/// file's own time says when it came; one past [`SHOP_CATALOG_EXPIRES`] is
/// deleted.
fn read_shop_catalog(file: &Path, now: u64) -> Option<KeptShopCatalog> {
    let fetched = std::fs::metadata(file)
        .ok()?
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_millis() as u64;
    if now.saturating_sub(fetched) >= SHOP_CATALOG_EXPIRES {
        let _ = std::fs::remove_file(file);
        return None;
    }
    Some(KeptShopCatalog {
        fetched,
        answer: std::fs::read(file).ok()?,
    })
}

/// Keeps the Shop's catalog as Discord just answered it, for the next
/// start's Shop to show at once.
pub fn keep_shop_catalog(answer: &[u8]) {
    let Some(file) = shop_catalog_file() else {
        return;
    };
    if let Err(error) = write_bytes(&file, answer) {
        tracing::warn!(%error, "could not keep the Shop's catalog");
    }
}

/// This moment, in Unix milliseconds, for a list just fetched.
pub fn now_millis() -> u64 {
    now()
}

fn sticker_packs_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-sticker-packs.json"))
}

/// How long Discord's default sticker packs, as it last answered them, are
/// shown before it is asked again: they change when it ships new ones.
pub const STICKER_PACKS_FRESH: u64 = 24 * 60 * 60 * 1000;

/// Discord's default sticker packs as the picker last had them, with when
/// they came.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct KeptStickerPacks {
    /// When Discord's answer came, in Unix milliseconds.
    pub fetched: u64,
    pub packs: Vec<crate::stickers::Collection>,
}

/// Discord's default sticker packs as the picker last had them. It reads the
/// disk, so the async side calls it off its threads.
pub fn sticker_packs() -> Option<KeptStickerPacks> {
    read_packs(&sticker_packs_file()?)
}

/// [`sticker_packs`] from `file`, which a test can give it.
fn read_packs(file: &Path) -> Option<KeptStickerPacks> {
    serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()
}

/// Keeps Discord's default sticker packs as they just came, stamped with the
/// time, so a start shows them without asking.
pub fn keep_sticker_packs(packs: Vec<crate::stickers::Collection>) {
    let Some(file) = sticker_packs_file() else {
        return;
    };
    write_packs(&file, packs);
}

/// [`keep_sticker_packs`] into `file`, which a test can give it.
fn write_packs(file: &Path, packs: Vec<crate::stickers::Collection>) {
    let kept = KeptStickerPacks {
        fetched: now(),
        packs,
    };
    let Ok(text) = serde_json::to_vec(&kept) else {
        return;
    };
    if let Err(error) = write_bytes(file, &text) {
        tracing::warn!(%error, "could not keep Discord's default sticker packs");
    }
}

/// Whether the packs that came at `fetched` are still worth showing as they
/// are, without asking Discord again.
pub fn sticker_packs_are_fresh(fetched: u64) -> bool {
    now().saturating_sub(fetched) < STICKER_PACKS_FRESH
}

/// This moment, in Unix milliseconds.
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_millis() as u64)
        .unwrap_or_default()
}

fn messages_directory() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-messages"))
}

fn profiles_directory() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-profiles"))
}

/// Where a video downloads while it plays, on disk rather than in memory,
/// as the temporary directory may be. The file goes when playing stops.
pub fn videos() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-videos"))
}

/// Where the files of the logins switched away from wait, a folder each.
fn logins_folder() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-logins"))
}

/// The folder `login`'s files wait in while another is linked.
fn set_aside_folder(login: &str) -> Option<PathBuf> {
    let short: String = login.chars().take(16).collect();
    (!short.is_empty()).then(|| logins_folder().map(|folder| folder.join(short)))?
}

/// The files that are one login's alone, beside the account's. Switch
/// Accounts sets them aside, a refreshed login relabels them and unlinking
/// deletes them, so a file left out of here is lost.
fn login_files() -> [Option<PathBuf>; 12] {
    [
        file(),
        favorite_gifs_file(),
        auto_delete_file(),
        drafts_file(),
        message_log_file(),
        send_trail_file(),
        presence_lab_file(),
        mutual_scanner_file(),
        private_bookmarks_file(),
        secret_chats_file(),
        scheduled_messages_file(),
        badge_farm_file(),
    ]
}

/// Switch Accounts: the files of the login linked before go aside, to a
/// folder of their own, and `login`'s, set aside when it was switched away
/// from, come back in their place. Before, a switch deleted every file kept,
/// the pictures too: the account switched to showed no name nor avatar
/// until Discord's READY, then every avatar downloaded again.
fn swap_in(login: &str, key: &Key) {
    let back = set_aside_folder(login);
    for file in login_files().into_iter().flatten() {
        let Some(name) = file.file_name() else {
            continue;
        };
        let kept = back
            .as_ref()
            .map(|folder| folder.join(name))
            .filter(|kept| kept.is_file());
        // Whose it is: the header names it, whatever key it reads with.
        let owner = sealed::open(&file, key).ok().map(|(owner, _)| owner);
        match owner {
            // This login's already: what waited aside is older.
            Some(owner) if owner == login => {
                if let Some(kept) = kept {
                    let _ = std::fs::remove_file(kept);
                }
                continue;
            }
            Some(owner) => {
                if let Some(aside) = set_aside_folder(&owner) {
                    move_file(&file, &aside.join(name));
                }
            }
            None => {}
        }
        if let Some(kept) = kept {
            move_file(&kept, &file);
        }
    }
    if let Some(back) = back {
        // Gone once it's empty.
        let _ = std::fs::remove_dir(back);
    }
}

/// Moves `from` to `to`, making its folder first.
fn move_file(from: &Path, to: &Path) {
    if let Some(folder) = to.parent()
        && let Err(error) = std::fs::create_dir_all(folder)
    {
        tracing::warn!(%error, "could not set a Discord login's files aside");
        return;
    }
    if let Err(error) = std::fs::rename(from, to) {
        tracing::warn!(%error, "could not set a Discord login's files aside");
    }
}

fn hash(text: &str) -> String {
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(text.as_bytes()) {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

fn current_login() -> Option<String> {
    lock(&LOGIN).clone()
}

fn current_key() -> Option<Key> {
    *lock(&KEY)
}

/// The session the last [`load`] began.
pub fn current_session() -> u64 {
    SESSION.load(std::sync::atomic::Ordering::Relaxed)
}

/// What was saved for this login, to show while connecting. From now on
/// the files are this login's, encrypted with `key`; without one, nothing is
/// read or kept. Another login's go aside, and this one's, set aside when
/// it was switched away from, come back ([`swap_in`]).
pub(crate) fn load(token: &str, key: Option<Key>) -> Loaded {
    let login = hash(token);
    if let Some(media) = media() {
        media.set_login(&login);
    }
    {
        let _swapping = lock(&SWAPPING);
        SESSION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if let Some(key) = &key {
            swap_in(&login, key);
        }
        *lock(&LOGIN) = Some(login);
        *lock(&KEY) = key;
    }
    // The Encrypted Messages passwords read so far were the login before's.
    crate::secret::forget();
    let Some(saved) =
        file().and_then(|file| read_sealed::<Saved>(&file, "the saved Discord account"))
    else {
        return Loaded::default();
    };
    let mut snapshot = Arc::unwrap_or_clone(saved.snapshot);
    snapshot.status = Status::Connecting;
    for conversation in &mut snapshot.conversations {
        Arc::make_mut(conversation).call = false;
    }
    Loaded {
        snapshot,
        names: Names::restore(saved.names),
        lists: saved.lists,
        state: saved.state,
    }
}

/// Discord refreshed the login to `token`: the files the one before kept
/// are this one's from now on. Only the login's hash at the start of each
/// is written, in place, since the new one is as long. It writes to disk,
/// so the async side calls it off its threads.
pub(crate) fn relogin(old: &str, token: &str) {
    let login = hash(token);
    // Only while the files are still the replaced login's: switched to
    // another account meanwhile (its files loaded in their place), its
    // files would be labelled as the refreshed one's and written as them.
    let _swapping = lock(&SWAPPING);
    let earlier = {
        let mut current = lock(&LOGIN);
        if current.as_deref() != Some(hash(old).as_str()) {
            tracing::info!("the login refreshed is no longer the one whose files are kept");
            return;
        }
        current.replace(login.clone())
    };
    let Some(earlier) = earlier else {
        return;
    };
    let previews = media()
        .map(|media| {
            media.rename_login(&login);
            media.sealed_folders()
        })
        .unwrap_or_default();
    let kept = [
        messages_directory(),
        profiles_directory(),
        message_log_folder(),
    ]
    .into_iter()
    .flatten()
    .chain(previews)
    .filter_map(|directory| std::fs::read_dir(directory).ok())
    .flatten()
    .filter_map(|entry| Some(entry.ok()?.path()));
    for file in login_files().into_iter().flatten().chain(kept) {
        if let Err(error) = sealed::relabel(&file, &earlier, &login)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(%error, "could not keep a Discord file for the refreshed login");
        }
    }
}

/// What `file` holds for this login, as it reads: none when it's missing,
/// another login's, or doesn't read with this key.
fn read_sealed<T: DeserializeOwned>(file: &Path, what: &str) -> Option<T> {
    let opening = match open_sealed(file) {
        Ok(opening) => opening,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(error) => {
            if error.kind() != std::io::ErrorKind::PermissionDenied {
                tracing::warn!(%error, "could not read {what}");
            }
            return None;
        }
    };
    match serde_json::from_reader(opening) {
        Ok(value) => Some(value),
        Err(error) => {
            tracing::warn!(%error, "could not read {what}");
            None
        }
    }
}

/// Opens `file`, encrypted for this login. Another login's, or any without
/// a key, is denied.
fn open_sealed(file: &Path) -> std::io::Result<sealed::Opening<std::fs::File>> {
    let denied = || std::io::Error::from(std::io::ErrorKind::PermissionDenied);
    let (key, login) = (current_key(), current_login());
    let (Some(key), Some(login)) = (key, login) else {
        return Err(denied());
    };
    let (owner, opening) = sealed::open(file, &key)?;
    if owner != login {
        return Err(denied());
    }
    Ok(opening)
}

/// Writes `value` to `file` for this login, encrypted, as it goes. Without
/// a key it isn't kept.
fn write_sealed(file: &Path, value: &impl Serialize) -> anyhow::Result<()> {
    write_sealed_with(file, |sealing| Ok(serde_json::to_writer(sealing, value)?))
}

/// Writes `value` to `file` for `login`, encrypted, as [`write_sealed`] does
/// for the login linked now.
fn write_sealed_for(file: &Path, login: &str, value: &impl Serialize) -> anyhow::Result<()> {
    let Some(key) = current_key() else {
        return Ok(());
    };
    write_with(file, |writer| {
        let mut sealing = sealed::seal(writer, &key, login)?;
        serde_json::to_writer(&mut sealing, value)?;
        sealing.finish()?;
        Ok(())
    })
}

/// Writes what `fill` puts in the writer to `file` as [`write_sealed`] does.
fn write_sealed_with(
    file: &Path,
    fill: impl FnOnce(
        &mut sealed::Sealing<&mut std::io::BufWriter<std::fs::File>>,
    ) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let (Some(key), Some(login)) = (current_key(), current_login()) else {
        return Ok(());
    };
    write_with(file, |writer| {
        let mut sealing = sealed::seal(writer, &key, &login)?;
        fill(&mut sealing)?;
        sealing.finish()?;
        Ok(())
    })
}

/// The member lists to save with the account from now on.
pub(crate) fn keep_lists(lists: Vec<MemberList>) {
    *lock(&LISTS) = lists;
}

/// How long saving waits for the session's [`ClientState`].
const STATE_WAIT: Duration = Duration::from_secs(5);

/// Saves the account while connected, a while after it changes, until the
/// service ends. Each save asks the session through `asks` for its
/// [`ClientState`], a copy made only to be written and dropped after;
/// without an answer the account is saved without one, which only makes the
/// next READY whole.
pub(crate) async fn keep(
    mut snapshots: watch::Receiver<Arc<Snapshot>>,
    names: Arc<RwLock<Names>>,
    asks: tokio::sync::mpsc::UnboundedSender<tokio::sync::oneshot::Sender<ClientState>>,
) {
    // The session it saves for, and its login, even once another is linked.
    let session = current_session();
    let Some(mut login) = current_login() else {
        return;
    };
    let mut ended = false;
    while !ended {
        ended = snapshots.changed().await.is_err();
        if !ended {
            tokio::time::sleep(SAVE_DELAY).await;
        }
        let snapshot = snapshots.borrow_and_update().clone();
        if snapshot.status != Status::Online {
            continue;
        }
        let (reply, answer) = tokio::sync::oneshot::channel();
        let state = if asks.send(reply).is_ok() {
            tokio::time::timeout(STATE_WAIT, answer)
                .await
                .ok()
                .and_then(Result::ok)
        } else {
            None
        };
        // Discord may have refreshed the login meanwhile.
        if current_session() == session
            && let Some(current) = current_login()
        {
            login = current;
        }
        let (names, lists, login) = (names.clone(), lock(&LISTS).clone(), login.clone());
        let written = tokio::task::spawn_blocking(move || {
            save_for(session, &login, &snapshot, &names, &lists, state.as_ref())
        })
        .await;
        if let Ok(Err(error)) = written {
            tracing::warn!(%error, "could not save the Discord account");
        }
    }
}

/// Where a channel's messages are kept. Channel ids are numbers, which keeps
/// the name a plain file name.
fn channel_file(channel: &str) -> Option<PathBuf> {
    if channel.is_empty() || !channel.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(messages_directory()?.join(format!("{channel}.json")))
}

/// The messages kept of a channel for this login, oldest first.
pub fn messages(channel: &str) -> Vec<Message> {
    let Some(file) = channel_file(channel) else {
        return Vec::new();
    };
    let Some(messages) = read_sealed(&file, "a saved Discord channel") else {
        return Vec::new();
    };
    // Used now, so pruning keeps it longer.
    touch(&file);
    messages
}

/// Keeps a channel's newest [`CHANNEL_MESSAGES`] messages, oldest first. It
/// writes to disk, so the async side calls it off its threads.
pub fn save_messages(channel: &str, messages: Vec<Message>) {
    let Some(file) = channel_file(channel) else {
        return;
    };
    let newest = &messages[messages.len().saturating_sub(CHANNEL_MESSAGES)..];
    let written = write_sealed(&file, &newest);
    if let Err(error) = written {
        tracing::warn!(%error, "could not save a Discord channel");
    }
}

/// Where a user's profile in a server is kept, or with [`PRIVATE`] outside
/// any. Ids are numbers, which keeps the name a plain file name.
///
/// [`PRIVATE`]: crate::ready::PRIVATE
fn profile_file(guild: &str, user: &str) -> Option<PathBuf> {
    let number = |id: &str| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit());
    let name = match guild {
        crate::ready::PRIVATE if number(user) => format!("{user}.json"),
        _ if number(user) && number(guild) => format!("{user}-{guild}.json"),
        _ => return None,
    };
    Some(profiles_directory()?.join(name))
}

/// The profile kept of a user in a server, or outside any, for this login.
/// It reads the disk, so the async side calls it off its threads.
pub(crate) fn profile(guild: &str, user: &str) -> Option<Profile> {
    let file = profile_file(guild, user)?;
    let profile = read_sealed(&file, "a saved Discord profile")?;
    // Shown now, so pruning keeps it longer.
    touch(&file);
    Some(profile)
}

/// Each profile kept for this login, outside any server or in one, with
/// the user it is of: what Mutual Scanner reads profiles opened before it
/// was on from. It reads the disk, so it's called off the window's thread;
/// reading doesn't make a profile kept longer.
pub fn kept_profiles(mut each: impl FnMut(&str, Profile)) {
    let Some(entries) = profiles_directory().and_then(|folder| std::fs::read_dir(folder).ok())
    else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some(stem) = name.strip_suffix(".json") else {
            continue;
        };
        let user = stem.split_once('-').map_or(stem, |(user, _)| user);
        if user.is_empty() || !user.bytes().all(|byte| byte.is_ascii_digit()) {
            continue;
        }
        if let Some(profile) = read_sealed::<Profile>(&path, "a saved Discord profile") {
            each(user, profile);
        }
    }
}

/// Keeps a user's profile as [`profile`] reads it. It writes to disk, so the
/// async side calls it off its threads.
pub(crate) fn save_profile(guild: &str, user: &str, profile: &Profile) {
    let Some(file) = profile_file(guild, user) else {
        return;
    };
    let written = write_sealed(&file, profile);
    if let Err(error) = written {
        tracing::warn!(%error, "could not save a Discord profile");
    }
}

/// Where the picture at `url` goes, if it's one BACKCORD keeps: plain when
/// it's public on Discord's CDN, else encrypted; and where BACKCORD kept it
/// before [`media`]. The media proxy signs its addresses for a while; the
/// signature isn't part of the key, so a picture signed again is found.
fn picture_address(url: &str) -> Option<(media::Address, Option<PathBuf>)> {
    let (host, path) = url.split_once("://")?.1.split_once('/')?;
    let path = format!("/{path}");
    // The test server stands in for the media proxy.
    let proxied = host == "media.discordapp.net"
        || host.starts_with("images-ext-") && host.ends_with(".discordapp.net")
        || crate::client::test_server().is_some_and(|server| url.starts_with(server));
    let public = PICTURE_PATHS.iter().any(|kept| path.starts_with(kept));
    if !public && !proxied {
        return None;
    }
    let unsigned = unsigned(url);
    let legacy = if public { pictures() } else { previews() };
    let legacy = legacy.map(|folder| folder.join(hash(&unsigned)));
    Some((media::Address::of(&unsigned, !public), legacy))
}

/// The file kept for the picture at `url`, or one that serves it.
fn find(url: &str) -> Option<(Arc<media::Media>, media::Found)> {
    let (address, legacy) = picture_address(url)?;
    let media = media()?;
    let found = media.find(address, legacy.as_deref())?;
    Some((media, found))
}

/// Whether the picture at `url` is kept on disk, without reading it: what a
/// prefetch checks before asking for one again.
pub fn picture_is_kept(url: &str) -> bool {
    find(url).is_some()
}

/// A picture kept on disk: plain, or encrypted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeptPicture {
    Plain(PathBuf),
    Sealed(PathBuf),
}

impl KeptPicture {
    fn file(&self) -> &Path {
        match self {
            Self::Plain(file) | Self::Sealed(file) => file,
        }
    }

    /// How long the picture is, without its encryption.
    pub fn length(&self) -> Option<u64> {
        let size = std::fs::metadata(self.file()).ok()?.len();
        match self {
            Self::Plain(_) => Some(size),
            Self::Sealed(_) => sealed::length(size),
        }
    }

    /// The picture, read as it's needed, from wherever it seeks.
    pub fn open(&self) -> std::io::Result<KeptReader> {
        Ok(match self {
            Self::Plain(file) => KeptReader::Plain(std::fs::File::open(file)?),
            Self::Sealed(file) => KeptReader::Sealed(open_sealed(file)?),
        })
    }

    /// The whole picture.
    fn read(&self) -> std::io::Result<Vec<u8>> {
        match self {
            Self::Plain(file) => std::fs::read(file),
            Self::Sealed(file) => {
                let mut opening = open_sealed(file)?;
                let mut data = Vec::with_capacity(opening.length() as usize);
                opening.read_to_end(&mut data)?;
                Ok(data)
            }
        }
    }

    /// Keeps `data` as the picture. Without a key, an encrypted one isn't.
    fn write(&self, data: &[u8]) -> anyhow::Result<()> {
        match self {
            Self::Plain(file) => write_bytes(file, data),
            Self::Sealed(file) => write_sealed_with(file, |sealing| Ok(sealing.write_all(data)?)),
        }
    }
}

/// A kept picture as it's read.
pub enum KeptReader {
    Plain(std::fs::File),
    Sealed(sealed::Opening<std::fs::File>),
}

impl KeptReader {
    /// How long the picture is, without its encryption.
    pub fn length(&self) -> Option<u64> {
        match self {
            Self::Plain(file) => file.metadata().ok().map(|kept| kept.len()),
            Self::Sealed(opening) => Some(opening.length()),
        }
    }
}

impl Read for KeptReader {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(file) => file.read(out),
            Self::Sealed(opening) => opening.read(out),
        }
    }
}

impl Seek for KeptReader {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        match self {
            Self::Plain(file) => file.seek(to),
            Self::Sealed(opening) => opening.seek(to),
        }
    }
}

/// `url` without the media proxy's signature: its `ex`, `is` and `hm`.
fn unsigned(url: &str) -> String {
    let Some((address, query)) = url.split_once('?') else {
        return url.to_owned();
    };
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| {
            !["ex=", "is=", "hm="]
                .iter()
                .any(|signed| pair.starts_with(signed))
        })
        .collect();
    if kept.is_empty() {
        address.to_owned()
    } else {
        format!("{address}?{}", kept.join("&"))
    }
}

/// The picture at `url`, if it was kept.
pub(crate) async fn picture(url: &str) -> Option<Vec<u8>> {
    let (media, found) = find(url).or_else(|| find(&as_png(url)?))?;
    tokio::task::spawn_blocking(move || {
        let data = KeptPicture::from(&found).read().ok()?;
        // Shown lately, so pruning keeps it longer.
        media.shown(&found);
        Some(data)
    })
    .await
    .ok()?
}

/// The picture at `url` as it's kept, if it is: for an avatar, icon or
/// banner asked for as WebP, the PNG kept before BACKCORD asked for WebP
/// will do, so updating doesn't download every picture again.
pub fn kept_picture(url: &str) -> Option<KeptPicture> {
    let (_, found) = find(url).or_else(|| find(&as_png(url)?))?;
    Some(KeptPicture::from(&found))
}

impl From<&media::Found> for KeptPicture {
    fn from(found: &media::Found) -> Self {
        if found.sealed {
            Self::Sealed(found.file.clone())
        } else {
            Self::Plain(found.file.clone())
        }
    }
}

/// A WebP avatar's, icon's or banner's address as the PNG BACKCORD asked
/// for until 1.6.3.
fn as_png(url: &str) -> Option<String> {
    let (path, query) = url.split_once(".webp?")?;
    let kinds = [
        "/avatars/",
        "/icons/",
        "/banners/",
        "/splashes/",
        "/role-icons/",
        "/channel-icons/",
        "/app-icons/",
    ];
    (path.starts_with(crate::ready::cdn()) && kinds.iter().any(|kind| path.contains(kind)))
        .then(|| format!("{path}.png?{query}"))
}

/// Keeps the picture downloaded from `url`, if it's one BACKCORD keeps, and
/// gives it back; none only when keeping it panicked.
pub(crate) async fn keep_picture(url: &str, data: Vec<u8>) -> Option<Vec<u8>> {
    let address = picture_address(url)
        .filter(|_| data.len() <= LARGEST_PICTURE)
        .map(|(address, _)| address);
    let (Some(address), Some(media)) = (address, media()) else {
        return Some(data);
    };
    let (data, written) = tokio::task::spawn_blocking(move || {
        let bytes = data.len() as u64;
        // An encrypted one, before there's a login or without a key: it
        // can't be written, so the index mustn't take it for kept.
        let Some(file) = media
            .place(address, bytes)
            .filter(|_| !address.sealed() || current_key().is_some())
        else {
            return (data, Ok(()));
        };
        let kept = if address.sealed() {
            KeptPicture::Sealed(file)
        } else {
            KeptPicture::Plain(file)
        };
        let written = kept.write(&data);
        if written.is_ok() {
            media.kept(address, bytes);
        }
        (data, written)
    })
    .await
    .ok()?;
    if let Err(error) = written {
        tracing::warn!(%error, "could not keep a Discord picture");
    }
    Some(data)
}

fn touch(file: &Path) {
    if let Ok(kept) = std::fs::File::options().write(true).open(file) {
        let _ = kept.set_modified(std::time::SystemTime::now());
    }
}

/// Deletes the least lately used files until those left take under three
/// quarters of `size` and number under three quarters of `count`, once
/// they pass either.
fn prune(directory: &Path, size: u64, count: usize) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    let mut kept: Vec<_> = entries
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let metadata = entry.metadata().ok()?;
            Some((metadata.modified().ok()?, metadata.len(), entry.path()))
        })
        .collect();
    let mut total: u64 = kept.iter().map(|(_, length, _)| length).sum();
    let mut left = kept.len();
    if total <= size && left <= count {
        return;
    }
    kept.sort();
    for (_, length, path) in kept {
        if total <= size / 4 * 3 && left <= count.saturating_mul(3) / 4 {
            break;
        }
        if std::fs::remove_file(path).is_ok() {
            total -= length;
            left -= 1;
        }
    }
}

/// Deletes everything kept, as when unlinking.
pub fn forget() {
    let shared = [
        gif_home_answer_file(),
        sticker_packs_file(),
        profile_frames_file(),
        profile_effects_file(),
    ];
    for file in login_files().into_iter().chain(shared).flatten() {
        match std::fs::remove_file(&file) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => tracing::warn!(%error, "could not delete the saved Discord account"),
        }
    }
    if let Some(media) = media() {
        media.forget_all();
    }
    for directory in [
        pictures(),
        previews(),
        gifs(),
        gif_home(),
        messages_directory(),
        profiles_directory(),
        message_log_folder(),
        videos(),
        logins_folder(),
    ]
    .into_iter()
    .flatten()
    {
        match std::fs::remove_dir_all(&directory) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => tracing::warn!(%error, "could not delete kept Discord files"),
        }
    }
    lock(&LISTS).clear();
    *lock(&KEY) = None;
}

/// Saves the account of `session`, whose login is `login`: in place while
/// it's the last session, else in the folder its files were set aside to,
/// as when the session switched away from ends after the next one started.
/// It's written as it goes, rather than all at once: as JSON in memory, with
/// a copy of the names, saving took 7-11 MiB every 20 s on an account of
/// 3,000 people.
fn save_for(
    session: u64,
    login: &str,
    snapshot: &Snapshot,
    names: &RwLock<Names>,
    lists: &[MemberList],
    state: Option<&ClientState>,
) -> anyhow::Result<()> {
    let _swapping = lock(&SWAPPING);
    let (file, login) = if current_session() == session {
        (file(), current_login().unwrap_or_else(|| login.to_owned()))
    } else {
        let aside = set_aside_folder(login)
            .zip(file())
            .and_then(|(folder, file)| Some(folder.join(file.file_name()?)));
        (aside, login.to_owned())
    };
    let Some(file) = file else {
        return Ok(());
    };
    // Servers as Discord has them: Local Edits stay local, else the next
    // start read the edited names as Discord's.
    let unedited;
    let snapshot = if snapshot
        .servers
        .iter()
        .any(|known| known.server.real.is_some())
    {
        unedited = without_local_edits(snapshot);
        &unedited
    } else {
        snapshot
    };
    let saving = Saving {
        snapshot,
        names: LockedNames(names),
        lists,
        state,
    };
    write_sealed_for(&file, &login, &saving)
}

/// `snapshot` with each server Local Edits lie over as Discord has it,
/// keeping what the snapshot's copy says of this account there.
fn without_local_edits(snapshot: &Snapshot) -> Snapshot {
    let mut unedited = snapshot.clone();
    for known in &mut unedited.servers {
        if let Some(real) = &known.server.real {
            known.server = Arc::new(crate::ready::Server {
                my_timeout: known.server.my_timeout.clone(),
                my_pending: known.server.my_pending,
                ..crate::ready::Server::clone(real)
            });
        }
    }
    unedited
}

/// Writes beside `file`, readable only by this user, then swaps it in, so
/// it's never seen half written.
pub(crate) fn write_bytes(file: &Path, data: &[u8]) -> anyhow::Result<()> {
    write_with(file, |writer| Ok(writer.write_all(data)?))
}

/// Writes what `fill` puts in the writer as [`write_bytes`] does.
fn write_with(
    file: &Path,
    fill: impl FnOnce(&mut std::io::BufWriter<std::fs::File>) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    // Each write its own: two saves at once (the account's, by the service
    // ending and the one starting after Switch Accounts) took each other's.
    static WRITES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let write = WRITES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let partial = file.with_extension(format!("partial-{}-{write}", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut writer = std::io::BufWriter::new(open_in_folder(&options, &partial)?);
    fill(&mut writer)?;
    writer.flush()?;
    drop(writer);
    std::fs::rename(&partial, file)?;
    Ok(())
}

/// Opens `file` with `options`, making its folder first if it's gone: one
/// made at the start, or the whole data folder, can be deleted while BACKCORD
/// runs, by a cleaner, and every save after would fail.
pub(crate) fn open_in_folder(
    options: &std::fs::OpenOptions,
    file: &Path,
) -> std::io::Result<std::fs::File> {
    match options.open(file) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            if let Some(folder) = file.parent() {
                std::fs::create_dir_all(folder)?;
            }
            options.open(file)
        }
        opened => opened,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn webp_pictures_fall_back_to_the_png_kept_before() {
        let cdn = crate::ready::cdn();
        assert_eq!(
            as_png(&format!("{cdn}/avatars/1/abc.webp?size=128")),
            Some(format!("{cdn}/avatars/1/abc.png?size=128"))
        );
        assert_eq!(as_png(&format!("{cdn}/emojis/1.webp?size=48")), None);
        assert_eq!(
            as_png("https://media.discordapp.net/x/avatars/a.webp?size=1"),
            None
        );
    }
    use crate::{
        marked::{ChannelMarks, MarkedServer, ServerMarks},
        ready::{Channel, Server},
        service::{Account, Conversation},
    };

    const KEY: Key = [1; 32];

    // One test, since the files' place and the login are the process's.
    #[test]
    fn keeps_the_account_messages_and_pictures_for_their_login() {
        let directory =
            std::env::temp_dir().join(format!("backcord-discord-cache-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        keep_in(directory.join("discord-account.json"));
        assert!(
            load("token", Some(KEY)).snapshot.servers.is_empty(),
            "nothing yet"
        );
        let snapshot = Snapshot {
            status: Status::Online,
            user_id: Some("1".into()),
            account: Some(Account {
                username: String::new(),
                name: "Alice".into(),
                avatar: "a.png".into(),
                decoration: None,
                nameplate: None,
                premium_type: 0,
                mfa_enabled: false,
                has_email: true,
                nsfw_allowed: false,
                nsfw_commands_in_dms: false,
                premium_group: 0,
                reaction_notifications: 0,
                convert_emoticons: true,
                email_verified: false,
                required_action: None,
                typing_style: None,
                auth_session: None,
            }),
            servers: vec![MarkedServer::marked(
                Server {
                    id: "10".into(),
                    name: "Server".into(),
                    text_channels: vec![Channel {
                        id: "11".into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
                ServerMarks {
                    muted: true,
                    ..Default::default()
                },
                |_| ChannelMarks {
                    unread: true,
                    mentions: 2,
                    ..Default::default()
                },
            )],
            conversations: vec![Arc::new(Conversation {
                id: "20".into(),
                call: true,
                ..Default::default()
            })],
            ..Default::default()
        };
        let mut names = Names::default();
        names.learn_member(
            "10",
            &json!({"user": {"id": "2", "global_name": "Bob"}, "nick": "Bobby", "roles": ["30"]}),
        );
        let save = |name: &str, session, snapshot: &Snapshot, names| {
            save_for(
                session,
                &hash(name),
                snapshot,
                &RwLock::new(names),
                &[],
                None,
            )
            .unwrap();
        };
        save("token", current_session(), &snapshot, names);
        let shown = load("token", Some(KEY));
        assert_eq!(shown.snapshot.status, Status::Connecting);
        assert_eq!(shown.snapshot.account.unwrap().name, "Alice");
        assert_eq!(shown.snapshot.servers[0].name, "Server");
        // With what's this account's there, in the server's own object.
        assert_eq!(shown.snapshot.servers, snapshot.servers);
        assert!(
            !shown.snapshot.conversations[0].call,
            "calls are over by now"
        );
        assert_eq!(shown.names.name("10", "2"), Some("Bobby"));
        // Encrypted: not readable on disk, nor with another key.
        let written = std::fs::read(file().unwrap()).unwrap();
        assert!(!written.windows(5).any(|window| window == b"Alice"));
        assert!(load("token", Some([2; 32])).snapshot.servers.is_empty());
        assert!(load("token", None).snapshot.servers.is_empty());
        load("token", Some(KEY));

        // A channel's newest messages.
        let message = |id: u64| Message {
            id: id.to_string(),
            channel_id: "40".into(),
            content: format!("message {id}"),
            ..Default::default()
        };
        save_messages(
            "40",
            (1..=CHANNEL_MESSAGES as u64 + 5).map(message).collect(),
        );
        let kept = messages("40");
        assert_eq!(kept.len(), CHANNEL_MESSAGES);
        assert_eq!(kept[0].id, "6", "the oldest go");
        assert!(messages("../40").is_empty() && messages("41").is_empty());
        // A channel kept before BACKCORD encrypted them goes.
        let earlier = messages_directory().unwrap().join("41.json");
        std::fs::write(&earlier, br#"{"login":"","messages":[]}"#).unwrap();
        unsealed(
            std::iter::empty(),
            [&messages_directory().unwrap(), &directory.join("none")],
        );
        assert!(!earlier.exists() && channel_file("40").unwrap().exists());

        // Profiles, in a server and outside any.
        let bob = |name: &str| Profile {
            user_id: "2".into(),
            name: name.into(),
            ..Default::default()
        };
        save_profile("10", "2", &bob("Bobby"));
        save_profile(crate::ready::PRIVATE, "2", &bob("Bob"));
        assert_eq!(profile("10", "2"), Some(bob("Bobby")));
        assert_eq!(profile(crate::ready::PRIVATE, "2"), Some(bob("Bob")));
        assert_eq!(profile("11", "2"), None);
        assert_eq!(profile("10", "../2"), None);
        let mut kept: Vec<(String, String)> = Vec::new();
        kept_profiles(|user, profile| kept.push((user.to_owned(), profile.name)));
        kept.sort();
        assert_eq!(
            kept,
            [("2".into(), "Bob".into()), ("2".into(), "Bobby".into())],
            "each kept profile, with whose it is"
        );

        // The favourite GIFs.
        assert_eq!(favorite_gifs(), None);
        let favorite = crate::gifs::Favorite {
            url: "https://klipy.com/gifs/cat-1".into(),
            src: "https://static.klipy.com/cat.webp".into(),
            width: 200,
            height: 100,
            order: 1,
            ..Default::default()
        };
        keep_favorite_gifs(std::slice::from_ref(&favorite));
        assert_eq!(favorite_gifs(), Some(vec![favorite]));

        // The drafts, encrypted; none left deletes the file.
        assert!(drafts().is_empty());
        let written = std::collections::HashMap::from([(
            "discord:10:40".to_owned(),
            "Secret plan".to_owned(),
        )]);
        keep_drafts(&written);
        assert_eq!(drafts(), written);
        let sealed = std::fs::read(drafts_file().unwrap()).unwrap();
        assert!(!sealed.windows(6).any(|window| window == b"Secret"));
        keep_drafts(&std::collections::HashMap::new());
        assert!(!drafts_file().unwrap().exists());

        // Message Logger's log and a deleted message's files, encrypted;
        // those no entry names go, then the oldest past the space.
        assert_eq!(message_log::<Vec<String>>(), None);
        keep_message_log(Some(&vec!["entry".to_owned()]));
        assert_eq!(message_log::<Vec<String>>(), Some(vec!["entry".to_owned()]));
        assert!(!keep_logged_file("../x", b"no"));
        assert!(keep_logged_file("5-0", b"picture"));
        assert!(keep_logged_file("6-0", b"another"));
        let folder = message_log_folder().unwrap();
        assert_ne!(std::fs::read(folder.join("5-0")).unwrap(), b"picture");
        assert_eq!(logged_file("5-0").as_deref(), Some(&b"picture"[..]));
        let named = std::collections::HashSet::from(["5-0".to_owned()]);
        // Another account's file stays, whatever this one's log names.
        let others = folder.join("8-0");
        write_sealed_for(&others, &hash("another"), &"theirs").unwrap();
        assert_eq!(retain_logged_files(&named, u64::MAX), ["5-0"]);
        assert_eq!(logged_file("6-0"), None);
        assert!(retain_logged_files(&named, 0).is_empty());
        assert!(others.exists());
        assert!(keep_logged_file("7-0", b"kept"));
        // Their thumbnails, made from a download or written.
        let (gif, video) = (
            "https://media.tenor.com/a.gif",
            "https://media.tenor.com/b.mp4",
        );
        assert_eq!(kept_gif(gif), None);
        let (downloaded, mut file) = gif_download(gif).unwrap();
        std::io::Write::write_all(&mut file, b"gif").unwrap();
        drop(file);
        let kept = keep_gif(gif, KeptGif::File(&downloaded)).unwrap();
        assert!(!downloaded.exists());
        assert_eq!(kept_gif(gif), Some(kept.clone()));
        assert_eq!(std::fs::read(&kept).unwrap(), b"gif");
        keep_gif(video, KeptGif::Bytes(b"webm")).unwrap();
        assert_eq!(std::fs::read(kept_gif(video).unwrap()).unwrap(), b"webm");

        // Avatars and the media proxy's previews are kept, whatever their
        // signature; attachments' own files aren't.
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        runtime.block_on(async {
            let avatar = "https://cdn.discordapp.com/avatars/1/abc.webp?size=128";
            let preview =
                "https://media.discordapp.net/attachments/2/3/a.png?ex=1&is=2&hm=3&width=400";
            let resigned =
                "https://media.discordapp.net/attachments/2/3/a.png?ex=7&is=8&hm=9&width=400";
            let original = "https://cdn.discordapp.com/attachments/2/3/a.png";
            keep_picture(avatar, b"avatar".to_vec()).await;
            keep_picture(preview, b"preview".to_vec()).await;
            keep_picture(original, b"original".to_vec()).await;
            assert_eq!(picture(avatar).await.as_deref(), Some(&b"avatar"[..]));
            assert_eq!(picture(resigned).await.as_deref(), Some(&b"preview"[..]));
            assert_eq!(picture(original).await, None);
            // The preview is encrypted; the avatar, public, isn't.
            let (Some(KeptPicture::Plain(avatar)), Some(kept)) =
                (kept_picture(avatar), kept_picture(preview))
            else {
                panic!("the avatar is plain");
            };
            assert_eq!(std::fs::read(avatar).unwrap(), b"avatar");
            assert!(matches!(kept, KeptPicture::Sealed(_)));
            assert!(
                !std::fs::read(kept.file())
                    .unwrap()
                    .windows(7)
                    .any(|window| window == b"preview")
            );
            assert_eq!(kept.length(), Some(7));
            let mut opened = kept.open().unwrap();
            opened.seek(std::io::SeekFrom::Start(3)).unwrap();
            let mut rest = String::new();
            opened.read_to_string(&mut rest).unwrap();
            assert_eq!(rest, "view");
        });

        // Switch Accounts: the account switched to starts with none of this
        // one's, and its own come back when it's switched back to, with
        // the pictures, every login's.
        let other = |name: &str| Snapshot {
            account: Some(Account {
                name: name.into(),
                ..snapshot.account.clone().unwrap()
            }),
            ..Default::default()
        };
        keep_badge_farm(&vec!["ledger".to_owned()]);
        assert!(load("other", Some(KEY)).snapshot.account.is_none());
        let others = current_session();
        assert_eq!(badge_farm::<Vec<String>>(), None);
        assert_eq!(favorite_gifs(), None);
        assert_eq!(message_log::<Vec<String>>(), None);
        save("other", others, &other("Olive"), Names::default());
        keep_favorite_gifs(&[]);
        let back = load("token", Some(KEY));
        assert_eq!(back.snapshot.account.unwrap().name, "Alice");
        assert_eq!(back.names.name("10", "2"), Some("Bobby"));
        assert!(favorite_gifs().is_some_and(|gifs| !gifs.is_empty()));
        assert_eq!(message_log::<Vec<String>>(), Some(vec!["entry".to_owned()]));
        assert_eq!(
            badge_farm::<Vec<String>>(),
            Some(vec!["ledger".to_owned()]),
            "BadgeFarmer's ledger comes back with its login"
        );
        assert_eq!(messages("40").len(), CHANNEL_MESSAGES);
        runtime.block_on(async {
            let avatar = "https://cdn.discordapp.com/avatars/1/abc.webp?size=128";
            assert_eq!(picture(avatar).await.as_deref(), Some(&b"avatar"[..]));
        });
        // A save of the account switched away from, ending after the next
        // started, goes aside with its files.
        save("other", others, &other("Oliver"), Names::default());
        assert_eq!(
            load("token", Some(KEY)).snapshot.account.unwrap().name,
            "Alice"
        );
        assert_eq!(
            load("other", Some(KEY)).snapshot.account.unwrap().name,
            "Oliver"
        );
        assert!(favorite_gifs().is_some_and(|gifs| gifs.is_empty()));
        assert_eq!(
            load("token", Some(KEY)).snapshot.account.unwrap().name,
            "Alice"
        );
        assert!(
            !directory
                .join("discord-logins")
                .join(&hash("token")[..16])
                .exists(),
            "an emptied folder goes"
        );

        // Discord refreshed the login: what's kept is the new one's.
        let bookmark = PrivateBookmark::default();
        keep_private_bookmarks(std::slice::from_ref(&bookmark));
        keep_scheduled_messages(Some(&vec!["later".to_owned()]));
        // A refresh of a login switched away from meanwhile changes nothing.
        relogin("other", "refreshed");
        assert_eq!(current_login(), Some(hash("token")));
        relogin("token", "refreshed");
        assert_eq!(
            load("refreshed", Some(KEY)).snapshot.servers[0].name,
            "Server"
        );
        assert_eq!(messages("40").len(), CHANNEL_MESSAGES);
        assert_eq!(profile("10", "2"), Some(bob("Bobby")));
        assert!(favorite_gifs().is_some());
        assert!(message_log::<Vec<String>>().is_some());
        assert_eq!(logged_file("7-0").as_deref(), Some(&b"kept"[..]));
        assert_eq!(private_bookmarks(), vec![bookmark]);
        assert_eq!(
            scheduled_messages::<Vec<String>>(),
            Some(vec!["later".to_owned()])
        );
        assert_eq!(badge_farm::<Vec<String>>(), Some(vec!["ledger".to_owned()]));
        assert!(load("token", Some(KEY)).snapshot.servers.is_empty());

        // Another login sees none of it.
        assert!(load("another", Some(KEY)).snapshot.servers.is_empty());
        assert!(messages("40").is_empty());
        assert_eq!(profile("10", "2"), None);
        assert_eq!(favorite_gifs(), None);
        // Without a key, a preview isn't written, nor taken for kept.
        load("keyless", None);
        runtime.block_on(async {
            let preview =
                "https://media.discordapp.net/attachments/2/4/b.png?ex=1&is=2&hm=3&width=400";
            keep_picture(preview, b"preview".to_vec()).await;
            assert!(kept_picture(preview).is_none());
        });
        load("token", Some(KEY));
        keep_gif_home_answer(&KeptHome::default());
        keep_sticker_packs(vec![]);
        assert!(sticker_packs().is_some());
        std::fs::create_dir_all(gif_home().unwrap()).unwrap();
        keep_badge_farm(&vec!["ledger".to_owned()]);
        forget();
        assert!(!badge_farm_file().unwrap().exists(), "unlinking deletes it");
        assert!(load("token", Some(KEY)).snapshot.servers.is_empty());
        assert!(messages("40").is_empty());
        assert_eq!(favorite_gifs(), None);
        assert_eq!(message_log::<Vec<String>>(), None);
        assert!(!message_log_folder().unwrap().exists());
        assert!(!pictures().unwrap().exists() && !previews().unwrap().exists());
        assert_eq!(media_usage(), MediaUsage::default());
        assert!(!directory.join("discord-media").join("small").exists());
        assert!(!directory.join("discord-logins").exists());
        assert!(!profiles_directory().unwrap().exists());
        assert_eq!(kept_gif(gif), None);
        assert!(!gif_home().unwrap().exists());
        assert_eq!(gif_home_answer(), None);
        assert!(
            sticker_packs().is_none(),
            "unlinking deletes the sticker packs"
        );
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn keeps_the_home_and_shows_it_for_a_day() {
        let file = std::env::temp_dir().join(format!(
            "backcord-discord-gif-home-{}.json",
            std::process::id()
        ));
        let home = KeptHome {
            fetched: 1_700_000_000_000,
            terms: vec![KeptTerm {
                name: "happy".into(),
                src: "https://static.klipy.com/happy.webp".into(),
            }],
            preview: Some(KeptHomeGif {
                url: "https://klipy.com/gifs/trend".into(),
                src: "https://static.klipy.com/trend.webp".into(),
                ..Default::default()
            }),
        };
        write_home(&file, &home);
        assert_eq!(read_home(&file), Some(home));
        // A day makes it stale; a moment ago does not.
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        assert!(gif_home_is_fresh(now), "an answer from now is fresh");
        assert!(
            !gif_home_is_fresh(now.saturating_sub(GIF_HOME_FRESH)),
            "one from a day ago is not"
        );
        std::fs::remove_file(&file).ok();
    }

    #[test]
    fn keeps_only_the_thumbnails_of_the_favourites_it_is_given() {
        let one = "https://media.tenor.com/one.gif";
        let two = "https://media.tenor.com/two.gif";
        let directory = std::env::temp_dir().join(format!(
            "backcord-discord-favourites-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let kept = |url: &str| directory.join(hash(url));
        std::fs::write(kept(one), [1, 2, 3]).unwrap();
        std::fs::write(kept(two), [4, 5, 6]).unwrap();
        let downloading = kept(one).with_extension("7.download");
        std::fs::write(&downloading, [7]).unwrap();
        std::fs::write(kept(one).with_extension("skip"), []).unwrap();
        std::fs::write(kept(two).with_extension("skip"), []).unwrap();
        // One nobody favourites any more goes; a download in progress doesn't.
        retain_gifs_in(&directory, &[one.to_owned()]);
        assert!(kept(one).is_file(), "a favourite's thumbnail stays");
        assert!(!kept(two).exists(), "an unfavourited one goes");
        assert!(downloading.is_file(), "a download stays");
        assert!(
            kept(one).with_extension("skip").is_file(),
            "a favourite's note stays"
        );
        assert!(
            !kept(two).with_extension("skip").exists(),
            "an unfavourited one's goes"
        );
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn saves_again_after_its_folder_is_deleted() {
        let data =
            std::env::temp_dir().join(format!("backcord-discord-deleted-{}", std::process::id()));
        let file = data.join("discord-pictures").join("picture");
        write_bytes(&file, b"one").unwrap();
        std::fs::remove_dir_all(&data).unwrap();
        write_bytes(&file, b"two").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"two");
        std::fs::remove_dir_all(&data).unwrap();
    }

    #[test]
    fn prunes_the_least_lately_used_files() {
        let directory =
            std::env::temp_dir().join(format!("backcord-discord-pictures-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let now = std::time::SystemTime::now();
        for (index, name) in ["a", "b", "c", "d", "e"].iter().enumerate() {
            let file = directory.join(name);
            std::fs::write(&file, [0; 100]).unwrap();
            std::fs::File::options()
                .write(true)
                .open(&file)
                .unwrap()
                .set_modified(now - Duration::from_secs(100 - index as u64 * 10))
                .unwrap();
        }
        let left = || {
            let mut left: Vec<_> = std::fs::read_dir(&directory)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect();
            left.sort();
            left
        };
        // Over 480 bytes, down to 360: the two oldest go.
        prune(&directory, 480, usize::MAX);
        assert_eq!(left(), ["c", "d", "e"]);
        // Over 2 files, down to 1.
        prune(&directory, u64::MAX, 2);
        assert_eq!(left(), ["e"]);
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn keeps_the_profile_frames_and_tells_when_the_list_goes_stale() {
        let file = std::env::temp_dir().join(format!(
            "backcord-profile-frames-{}.json",
            std::process::id()
        ));
        let layer = crate::profile::FrameLayer {
            src: "https://cdn.discordapp.com/media/v1/collectibles-shop/1/2/static".into(),
            kind: "staple".into(),
            anchor: "top".into(),
            front: true,
        };
        let kept = KeptFrames {
            fetched: now(),
            frames: [("1".to_owned(), Some(vec![layer])), ("9".to_owned(), None)].into(),
        };
        write_frames(&file, &kept);
        assert_eq!(read_frames(&file), Some(kept.clone()));
        assert!(profile_frames_are_fresh(kept.fetched));
        assert!(!profile_frames_are_fresh(0), "never asked is stale");
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn keeps_the_profile_effects_and_reads_back_the_one_asked() {
        let file = std::env::temp_dir().join(format!(
            "backcord-profile-effects-{}.json",
            std::process::id()
        ));
        let effect = crate::profile_effect::Kept {
            layers: vec![crate::profile_effect::KeptLayer {
                sources: vec!["https://cdn.discordapp.com/media/v1/collectibles-shop/a".into()],
                duration: 2000,
                looped: true,
                ..Default::default()
            }],
            still: None,
        };
        write_effects(&file, &[("1".to_owned(), effect.clone())]);
        assert_eq!(read_effect(&file, "1"), Some(effect));
        assert_eq!(read_effect(&file, "2"), None);
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn keeps_the_sticker_packs_and_tells_when_they_go_stale() {
        let file = std::env::temp_dir().join(format!(
            "backcord-discord-sticker-packs-{}.json",
            std::process::id()
        ));
        let packs = vec![crate::stickers::Collection {
            id: "1".into(),
            name: "Wumpus".into(),
            stickers: vec![crate::stickers::Sticker {
                id: "10".into(),
                name: "Wave".into(),
                format: 1,
                unavailable: false,
            }],
        }];
        write_packs(&file, packs.clone());
        let kept = read_packs(&file).expect("the packs read back");
        assert_eq!(kept.packs, packs);
        assert!(
            sticker_packs_are_fresh(kept.fetched),
            "packs from a moment ago are fresh"
        );
        assert!(
            !sticker_packs_are_fresh(kept.fetched.saturating_sub(STICKER_PACKS_FRESH + 1)),
            "one from over a day ago is stale"
        );
        std::fs::remove_file(&file).ok();
    }

    #[test]
    fn keeps_the_shops_catalog_until_it_expires() {
        let file = std::env::temp_dir().join(format!(
            "backcord-discord-shop-catalog-{}.json",
            std::process::id()
        ));
        let answer = br#"{"categories": []}"#;
        write_bytes(&file, answer).unwrap();
        let kept = read_shop_catalog(&file, now()).expect("the catalog reads back");
        assert_eq!(kept.answer, answer);
        assert!(kept.fresh(), "a catalog from a moment ago is fresh");
        let stale = KeptShopCatalog {
            fetched: kept.fetched.saturating_sub(SHOP_CATALOG_FRESH + 1),
            ..kept.clone()
        };
        assert!(!stale.fresh(), "one from hours ago is asked for again");
        assert!(
            read_shop_catalog(&file, kept.fetched + SHOP_CATALOG_EXPIRES - 1).is_some(),
            "still shown a little under a week on"
        );
        assert_eq!(
            read_shop_catalog(&file, kept.fetched + SHOP_CATALOG_EXPIRES),
            None,
            "a week on it has expired"
        );
        assert!(!file.exists(), "and is deleted");
    }
}
