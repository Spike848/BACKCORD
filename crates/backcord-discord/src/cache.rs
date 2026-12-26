//! Discord as BACKCORD last saw it, on disk, so the next start shows it at once
//! while BACKCORD connects, and Discord's answers replace it as they come.
//!
//! - `discord-account.json`: who the account is, its servers and their
//!   channels, its DMs, friends and status; the names BACKCORD learned, which
//!   messages and member lists show people by; the member lists shown
//!   lately; and the unread state with the versions the next IDENTIFY tells
//!   Discord, saved with the servers whose versions go with it (see
//!   [`crate::service::ClientState`]). Calls and who is in voice are left out, since they're over by
//!   then. Compressed, and written at most every [`SAVE_DELAY`] while
//!   connected, less often when it's large. Most saves write only what
//!   changed since the last whole one, to `discord-account-latest.json`,
//!   which names the whole one it goes with.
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
//! - `discord-videos/`: the videos and sounds played lately, until BACKCORD
//!   closes; see [`videos`].
//! - `discord-build-number`: the web client's build number as its page last
//!   gave it, so a start connects with it at once; see
//!   [`crate::api::Api::learn_build_number`].
//! - `discord-desktop-version`: the desktop app's version as Discord's
//!   update server last gave it, which BACKCORD says it is.
//! - `discord-waiting.json`: the messages waiting to be sent, each at most an
//!   hour, by the BACKCORD that holds `discord-waiting.lock`: of several on one
//!   folder only it sends them; see `backcord_core`'s `discord_text/waiting.rs`.
//! - `discord-auto-delete.json`: the messages Auto Delete has yet to
//!   delete, by channel and message id, with when each goes; see
//!   `service/auto_delete.rs`.
//! - `delete-all-dms-<user id>.json` and `delete-in-servers-<user id>.sealed`:
//!   what Delete all DMs and Delete my messages in servers have left to do,
//!   until they end; the second encrypted, as it holds the words looked for.
//!   Beside each, `.lock` is held while it changes and `.run-lock` by the
//!   BACKCORD whose run it is.
//!   See [`crate::wipe_queue`].
//! - `discord-message-log.json`, `discord-message-log-latest.json` and
//!   `discord-message-log/`: Message Logger's log of deleted and edited
//!   messages, its newest entries, and the files of deleted ones, when
//!   Settings keep them; see `backcord_core::message_log`.
//! - `discord-send-trail.json`: Backy Scanner's Send Trail, the messages
//!   this account sent while it recorded, the newest in
//!   `discord-send-trail-latest.json`; see `backcord_core::send_trail`.
//! - `discord-presence-lab.json` and `discord-mutual-scanner.json`: Backy
//!   Scanner's Presence Lab (the people this account chose to follow, its
//!   notes on them and the sessions logged from what the gateway already
//!   sent) and Mutual Scanner (the mutual servers and friends of the
//!   profiles opened, and its runs), what changed since each was written
//!   whole in `discord-presence-lab-latest.json` and
//!   `discord-mutual-scanner-latest.json`; see `backcord_core::presence_lab`
//!   and `backcord_core::mutual_scanner`. What's apart, of these and the two
//!   above, goes in the whole one as BACKCORD closes ([`Halves`]).
//! - `discord-voice-stats.json` and `discord-message-stats.json`: what Voice
//!   Stats and Message Statistics count for this account; see [`counts`] for
//!   `voice-stats.json` and `message-stats.json`, where every account was
//!   counted together before.
//! - `Stalking/`: Stalking's logs, a folder for each account and in it one
//!   for each person stalked, a file a day, each entry sealed on its own as
//!   it's added; see [`entry_log`] and `backcord_core::stalking`. Unlinking
//!   an account leaves them: the person deletes them from there.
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
//! stay. While another BACKCORD on this folder has another account's files in
//! place, each reads, writes and deletes its own login's alone, where they
//! were set aside.
//! They're readable only by the user. The account, messages, profiles,
//! favourite GIFs, message log, Stalking's logs and previews are encrypted, with a key kept beside the
//! token in the OS credential store (see [`sealed`]), so a backup or a disk
//! read without it shows none of them. The pictures, public on Discord's
//! CDN, aren't, nor the videos and sounds played lately, gone once BACKCORD
//! closes.

mod counts;
pub mod entry_log;
mod media;
mod packed;
mod sealed;

pub use counts::{Added as CountsAdded, Counts, CountsOf, joined as joined_counts};
pub use media::{
    BUDGETS as MEDIA_BUDGETS, DEFAULT_BUDGET as DEFAULT_MEDIA_BUDGET, Usage as MediaUsage,
};

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    io::{Read, Seek, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, RwLock, Weak},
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

/// Changes within this long go to disk together, and for each MiB the
/// account takes there, up to [`LONGEST_SAVE_DELAY`]: something changes all
/// the time, so a large one would be written over and over.
const SAVE_DELAY: Duration = Duration::from_secs(20);
const LONGEST_SAVE_DELAY: Duration = Duration::from_secs(120);

/// How long changes to an account of `size` bytes on disk wait to be saved.
fn save_delay(size: u64) -> Duration {
    SAVE_DELAY
        .saturating_mul(u32::try_from(size >> 20).unwrap_or(u32::MAX))
        .clamp(SAVE_DELAY, LONGEST_SAVE_DELAY)
}
/// Where on Discord's CDN the pictures BACKCORD keeps live.
const PICTURE_PATHS: [&str; 16] = [
    "/assets/",
    "/app-assets/",
    "/app-icons/",
    "/avatars/",
    "/avatar-decoration-presets/",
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
/// The most bytes of still pictures shown while their files are written; past
/// it one waits for its file, so a slow disk doesn't fill the memory.
const MOST_WRITING: usize = 8 * 1024 * 1024;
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
/// The still pictures whose files are being written, by their addresses
/// without a signature: until each is on disk, it's read from here.
static WRITING: Mutex<BTreeMap<String, Arc<Vec<u8>>>> = Mutex::new(BTreeMap::new());
/// The login whose files are read and written: a hash of its token.
static LOGIN: Mutex<Option<String>> = Mutex::new(None);
/// The key they're encrypted with, while the credential store gives one.
static KEY: Mutex<Option<Key>> = Mutex::new(None);
/// The member lists to save with the account, as the service last kept them.
static LISTS: Mutex<Vec<Arc<MemberList>>> = Mutex::new(Vec::new());
/// Held while a login's files come in ([`load`]) or go, and for the moment a
/// file takes its place ([`commit`]), so one of the login switched away from,
/// ending after the next one started, goes aside with its files, not in the
/// new one's place. Not while one is written, but for what [`take_back`]
/// joins.
static SWAPPING: Mutex<()> = Mutex::new(());
/// Kept files the system wouldn't read when they were wanted: what they hold
/// was taken for nothing, so nothing is written over them until they read
/// again, or another login's come in their place.
static UNREAD: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());
/// Counts the logins loaded: a session saves in place while it's the last.
static SESSION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// The first session whose files aren't forgotten: one before it, ending
/// late, saves nothing.
static FORGOTTEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[derive(Deserialize)]
struct Saved {
    /// Which whole save it is, for [`Latest::base`]; 0 in one from before.
    #[serde(default)]
    stamp: u64,
    snapshot: Arc<Snapshot>,
    #[serde(default)]
    names: SavedNames,
    #[serde(default)]
    lists: Vec<Arc<MemberList>>,
    /// What the next IDENTIFY tells Discord BACKCORD has, saved with the
    /// servers whose versions it goes with; none in a cache from before.
    #[serde(default)]
    state: Option<ClientState>,
}

/// [`Saved`] as it's written, from what the service holds rather than
/// copies of it.
#[derive(Serialize)]
struct Saving<'a> {
    stamp: u64,
    snapshot: &'a Snapshot,
    names: LockedNames<'a>,
    lists: &'a [Arc<MemberList>],
    state: Option<&'a ClientState>,
}

/// What changed of the account since it was last saved whole
/// ([`account_latest_file`]).
#[derive(Deserialize)]
struct Latest {
    /// The [`Saved::stamp`] of the whole save it goes with.
    base: u64,
    /// The account now, with only the servers that changed.
    snapshot: Arc<Snapshot>,
    /// Every server, in order.
    servers: Vec<PlacedServer>,
    /// Those learned, changed or looked up since, whose names here are all
    /// that's known of them.
    people: Vec<u64>,
    names: SavedNames,
    lists: Vec<PlacedList>,
    state: Option<ClientState>,
}

/// [`Latest`] as it's written.
#[derive(Serialize)]
struct SavingLatest<'a, N> {
    base: u64,
    snapshot: &'a Snapshot,
    servers: Vec<PlacedServer>,
    people: Vec<u64>,
    names: N,
    lists: Vec<PlacedList>,
    state: Option<&'a ClientState>,
}

/// A server's place in [`Latest`]: itself in its snapshot if it changed, else
/// as the whole save has it, with its marks here if they changed.
#[derive(Serialize, Deserialize)]
struct PlacedServer {
    id: String,
    marks: Option<Arc<crate::marked::ServerMarks>>,
}

/// A member list's place in [`Latest`].
#[derive(Serialize, Deserialize)]
enum PlacedList {
    /// That of the whole save at this place.
    Same(usize),
    Now(Arc<MemberList>),
}

impl Saved {
    /// It with what changed since, unless that goes with another whole save:
    /// one written after it, or by another BACKCORD on this folder.
    fn renewed(mut self, latest: Latest) -> Self {
        if self.stamp == 0 || latest.base != self.stamp {
            return self;
        }
        let mut snapshot = Arc::unwrap_or_clone(latest.snapshot);
        let mut known: std::collections::HashMap<String, crate::marked::MarkedServer> = self
            .snapshot
            .servers
            .iter()
            .cloned()
            .chain(std::mem::take(&mut snapshot.servers))
            .map(|server| (server.id.clone(), server))
            .collect();
        for placed in latest.servers {
            let Some(mut server) = known.remove(&placed.id) else {
                tracing::warn!("what changed of the Discord account names a server it hasn't");
                return self;
            };
            if let Some(marks) = placed.marks {
                server.marks = marks;
            }
            snapshot.servers.push(server);
        }
        self.lists = latest
            .lists
            .into_iter()
            .filter_map(|list| match list {
                PlacedList::Same(place) => self.lists.get(place).cloned(),
                PlacedList::Now(list) => Some(list),
            })
            .collect();
        self.names.renew(&latest.people, latest.names);
        self.snapshot = Arc::new(snapshot);
        self.state = latest.state;
        self
    }
}

/// The names, read only while they're written and each list of them on its
/// own, so learning names, and the window as it draws them, waits for one
/// list alone rather than the whole account.
struct LockedNames<'a>(&'a RwLock<Names>);

impl Serialize for LockedNames<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Names::saving_shared(self.0).serialize(serializer)
    }
}

/// What the account file held for this login.
#[derive(Default)]
pub(crate) struct Loaded {
    pub snapshot: Snapshot,
    pub names: Names,
    pub lists: Vec<Arc<MemberList>>,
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
        let written = [
            self::file().and_then(|file| Some(file.parent()?.to_owned())),
            Some(messages.clone()),
            Some(profiles.clone()),
            message_log_folder(),
        ];
        std::thread::spawn(move || {
            for folder in written.into_iter().flatten() {
                delete_partials(&folder, PARTIAL_AGE);
            }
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

/// A write this old that didn't finish never will: BACKCORD was closed, or
/// killed, in the middle of it.
const PARTIAL_AGE: Duration = Duration::from_secs(60 * 60);

/// Deletes the files in `folder` that [`write_with`] began at least `age` ago
/// and didn't finish. Another BACKCORD may be writing the later ones.
fn delete_partials(folder: &Path, age: Duration) {
    for_each_file(folder, |file| {
        if is_partial(file)
            && std::fs::metadata(file)
                .and_then(|metadata| metadata.modified())
                .is_ok_and(|at| at.elapsed().is_ok_and(|since| since >= age))
        {
            let _ = std::fs::remove_file(file);
        }
    });
}

/// Whether `file` is named as [`write_with`] names what it's writing:
/// `….partial-<process>-<write>`.
fn is_partial(file: &Path) -> bool {
    let number = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    file.extension()
        .and_then(|extension| extension.to_str())
        .and_then(|extension| extension.strip_prefix("partial-"))
        .and_then(|numbers| numbers.split_once('-'))
        .is_some_and(|(process, write)| number(process) && number(write))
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
///
/// They're `owner`'s: once another account is switched to, they go with the
/// files set aside for it rather than into the next one's.
pub(crate) fn keep_auto_deletes(waiting: &[crate::service::AutoDeleteWaiting], owner: &Owner) {
    let Some(file) = auto_delete_file() else {
        return;
    };
    if !owner.here() {
        let Some(key) = current_key() else {
            return;
        };
        let kept = seal_beside(&file, &waiting, &key, &owner.login)
            .and_then(|written| commit(&written, &file, owner));
        if let Err(error) = kept {
            tracing::warn!(%error, "could not keep the messages to delete");
        }
        return;
    }
    if waiting.is_empty() {
        // Only a login whose files are read: without its key nothing was
        // read, and "none" would delete what it kept.
        let _ = delete_mine(&file);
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

/// [`drafts`], or none when there may be some that can't be read now, so
/// what's missing isn't taken for sent or cleared.
pub fn read_drafts() -> Option<std::collections::HashMap<String, String>> {
    let file = drafts_file().filter(|_| keeps_files())?;
    let read = read_sealed(&file, "the drafts");
    if read.is_none() && unread(&mine(&file)) {
        return None;
    }
    Some(read.unwrap_or_default())
}

/// How long changing the drafts waits for another BACKCORD that is.
const DRAFTS_WAIT: Duration = Duration::from_secs(1);

/// Changes the drafts kept for this login: read, changed and kept again
/// with no other BACKCORD on this folder doing so in between, which would
/// lose one's. Whether what's on disk is now these.
pub fn change_drafts(change: impl FnOnce(&mut std::collections::HashMap<String, String>)) -> bool {
    // Until this returns; without the lock, they're changed all the same.
    let _held = hold_drafts();
    let mut kept = drafts();
    change(&mut kept);
    keep_drafts(&kept)
}

/// Waits for the drafts to be this process's to change, until the file it
/// returns is dropped.
fn hold_drafts() -> Option<std::fs::File> {
    hold_file(&drafts_file()?.with_extension("lock"), DRAFTS_WAIT).ok()
}

/// Takes the lock `file` for this process, waiting at most `wait` for
/// another BACKCORD that has it, until the file it returns is dropped.
pub(crate) fn hold_file(
    file: &Path,
    wait: Duration,
) -> Result<std::fs::File, std::fs::TryLockError> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let lock = open_in_folder(&options, file).map_err(std::fs::TryLockError::Error)?;
    let by = std::time::Instant::now() + wait;
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(lock),
            Err(std::fs::TryLockError::WouldBlock) if std::time::Instant::now() < by => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(error) => return Err(error),
        }
    }
}

/// Keeps each room's draft for this login, encrypted, as [`drafts`] reads
/// them; none deletes the file. Whether what's on disk is now these.
pub fn keep_drafts(drafts: &std::collections::HashMap<String, String>) -> bool {
    let Some(file) = drafts_file() else {
        return false;
    };
    if drafts.is_empty() {
        // Only a login whose files are read: without its key nothing was
        // read, and "none" would delete what it kept.
        return delete_mine(&file).is_ok() && keeps_files();
    }
    let kept = write_sealed(&file, drafts);
    if let Err(error) = &kept {
        tracing::warn!(%error, "could not keep the drafts");
    }
    kept.is_ok() && keeps_files()
}

fn waiting_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-waiting.json"))
}

/// Takes the messages waiting to be sent for this process, until the file
/// it returns is dropped: of several BACKCORDs on one folder, one keeps and
/// sends them. None while another has them.
pub fn hold_waiting() -> Option<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let lock = open_in_folder(&options, &waiting_file()?.with_extension("lock")).ok()?;
    lock.try_lock().ok()?;
    Some(lock)
}

/// The messages waiting to be sent for this login, as [`keep_waiting`] kept
/// them. It reads the disk, so the async side calls it off its threads.
pub fn waiting<T: DeserializeOwned>() -> Vec<T> {
    waiting_file()
        .and_then(|file| read_sealed(&file, "the messages waiting to be sent"))
        .unwrap_or_default()
}

/// Keeps the messages waiting to be sent for this login, encrypted; none
/// deletes the file. Whether what's on disk is now these.
pub fn keep_waiting(messages: &[impl Serialize]) -> bool {
    let Some(file) = waiting_file().filter(|file| keeps_files() && !unread(file)) else {
        return false;
    };
    let kept: anyhow::Result<()> = if messages.is_empty() {
        delete_mine(&file).map_err(Into::into)
    } else {
        write_sealed(&file, &messages)
    };
    if let Err(error) = &kept {
        tracing::warn!(%error, "could not keep the messages waiting to be sent");
    }
    kept.is_ok()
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
/// [`change_private_bookmarks`] kept them.
pub fn private_bookmarks() -> Vec<PrivateBookmark> {
    private_bookmarks_file()
        .and_then(|file| read_sealed(&file, "the private bookmarks"))
        .unwrap_or_default()
}

/// [`private_bookmarks`], or none when there may be some that can't be read
/// now, so what's missing isn't taken for removed.
pub fn read_private_bookmarks() -> Option<Vec<PrivateBookmark>> {
    let file = private_bookmarks_file().filter(|_| keeps_files())?;
    let read = read_sealed(&file, "the private bookmarks");
    let place = mine(&file);
    if unread(&place) || (read.is_none() && place.exists()) {
        return None;
    }
    Some(read.unwrap_or_default())
}

/// How long changing the private bookmarks waits for another BACKCORD that
/// is: the window's thread changes them.
const PRIVATE_BOOKMARKS_WAIT: Duration = Duration::from_millis(300);

/// Changes the Private Bookmarks kept for this login: read, changed and kept
/// again with no other BACKCORD on this folder doing so in between, as
/// [`change_drafts`]. Whether what's on disk is now these.
pub fn change_private_bookmarks(change: impl FnOnce(&mut Vec<PrivateBookmark>)) -> bool {
    let Some(file) = private_bookmarks_file().filter(|_| keeps_files()) else {
        return false;
    };
    // Until this returns; without the lock, they're changed all the same.
    let _held = hold_file(&file.with_extension("lock"), PRIVATE_BOOKMARKS_WAIT);
    let read = read_sealed(&file, "the private bookmarks");
    let place = mine(&file);
    // One that doesn't decrypt is kept under another name, not written over.
    if read.is_none() && !unread(&place) && place.exists() && !set_damaged_aside(&place) {
        return false;
    }
    let mut kept = read.unwrap_or_default();
    change(&mut kept);
    keep_private_bookmarks(&kept)
}

/// Keeps Private Bookmarks' messages for this login, encrypted; none
/// deletes the file. Whether what's on disk is now these.
fn keep_private_bookmarks(bookmarks: &[PrivateBookmark]) -> bool {
    let Some(file) = private_bookmarks_file() else {
        return false;
    };
    if bookmarks.is_empty() {
        // Only a login whose files are read: without its key nothing was
        // read, and "none" would delete what it kept.
        return delete_mine(&file).is_ok() && keeps_files();
    }
    let kept = write_sealed(&file, &bookmarks);
    if let Err(error) = &kept {
        tracing::warn!(%error, "could not keep the private bookmarks");
    }
    kept.is_ok() && keeps_files()
}

fn secret_chats_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-secret-chats.json"))
}

/// Encrypted Messages' passwords, by channel id, for this login, as
/// [`keep_secret_chats`] kept them. None when there are some the system
/// wouldn't read now: taken for no password, their chats would send in the
/// clear.
pub fn secret_chats() -> Option<std::collections::HashMap<String, crate::secret::Chat>> {
    let Some(file) = secret_chats_file() else {
        return Some(std::collections::HashMap::new());
    };
    let read = read_sealed(&file, "the encrypted chats");
    if read.is_none() && unread(&mine(&file)) {
        return None;
    }
    Some(read.unwrap_or_default())
}

/// Encrypted Messages' passwords as the login of `token` kept them in the
/// data folder `root`, in place or set aside, for a program that keeps none
/// of these files itself (`backcord cli`, headless mode). It only reads. An
/// error when there are some it can't read.
pub fn secret_chats_in(
    root: &Path,
    token: &str,
) -> anyhow::Result<std::collections::HashMap<String, crate::secret::Chat>> {
    const NAME: &str = "discord-secret-chats.json";
    let login = hash(token);
    let short: String = login.chars().take(16).collect();
    for file in [
        root.join(NAME),
        root.join("discord-logins").join(short).join(NAME),
    ] {
        match sealed::owner(&file) {
            Ok(owner) if owner == login => {}
            Err(error) if passing(&error) => return Err(error.into()),
            // Another login's, or none.
            _ => continue,
        }
        // Asked for only now: with no key there, it would make one.
        let (_, opening) = sealed::open(&file, &crate::token::cache_key()?)?;
        let length = opening.length();
        return Ok(serde_json::from_slice(&packed::read(opening, length)?)?);
    }
    Ok(std::collections::HashMap::new())
}

/// Whether a login's files were asked for yet, so what isn't known of them
/// isn't there.
pub fn login_known() -> bool {
    current_login().is_some()
}

/// Whether this login kept Encrypted Messages' passwords and they can't be
/// read, as the key they're encrypted with isn't there.
pub fn secret_chats_locked() -> bool {
    let (Some(file), Some(login)) = (secret_chats_file(), current_login()) else {
        return false;
    };
    current_key().is_none() && sealed::owner(&mine(&file)).is_ok_and(|owner| owner == login)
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
        let _ = delete_mine(&file);
        return;
    }
    if let Err(error) = write_sealed(&file, chats) {
        tracing::warn!(%error, "could not keep the encrypted chats");
    }
}

/// What changed of the account since [`file`] was last written.
fn account_latest_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-account-latest.json"))
}

fn message_log_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-message-log.json"))
}

/// The entries logged since [`message_log_file`] was last written.
fn message_log_latest_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-message-log-latest.json"))
}

/// Stalking's logs, beside the account cache: a folder for each account,
/// their entries sealed ([`entry_log`]); see `backcord_core::stalking`.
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

/// The newest entries of Message Logger's log for this login, as
/// [`keep_message_log_latest`] kept them. It reads the disk, as
/// [`message_log`] does.
pub fn message_log_latest<T: DeserializeOwned>() -> Option<T> {
    read_sealed(
        &message_log_latest_file()?,
        "the message log's newest entries",
    )
}

/// Keeps `file` whole for this login, encrypted, and deletes `latest`, what
/// changed since it was last written, which it has; none deletes both.
/// Whether it's kept.
fn keep_whole(
    file: Option<PathBuf>,
    latest: Option<PathBuf>,
    value: Option<&impl Serialize>,
    what: &str,
) -> bool {
    let (Some(file), Some(latest)) = (file, latest) else {
        return false;
    };
    let Some(value) = value else {
        // Only a login whose files are read: without its key nothing was
        // read, and "none" would delete what it kept.
        let _ = delete_mine(&latest);
        let _ = delete_mine(&file);
        return true;
    };
    let Some(owner) = Owner::now().filter(|_| keeps_files()) else {
        return false;
    };
    if let Err(error) = write_sealed(&file, value) {
        tracing::warn!(%error, "could not keep {what}");
        return false;
    }
    // Only now, so a crash in between loses none: what reads them tells what
    // is in both. After a switch the one in place is another account's.
    let _swapping = lock(&SWAPPING);
    if owner.here() {
        let _ = delete_mine_held(&latest);
    }
    true
}

/// Keeps `file`, what changed since its whole was last written
/// ([`keep_whole`]), encrypted; none deletes it.
fn keep_latest(file: Option<PathBuf>, value: Option<&impl Serialize>, what: &str) {
    let Some(file) = file else {
        return;
    };
    let Some(value) = value else {
        let _ = delete_mine(&file);
        return;
    };
    if let Err(error) = write_sealed(&file, value) {
        tracing::warn!(%error, "could not keep {what}");
    }
}

/// How long writing the message log waits for another BACKCORD that is.
const MESSAGE_LOG_WAIT: Duration = Duration::from_secs(1);

/// Another BACKCORD is still writing the message log.
#[derive(Debug)]
pub struct MessageLogBusy;

/// Waits for the message log to be this process's to write, until the file
/// it returns is dropped: a chat window is another BACKCORD on this folder
/// and login. None when nothing is kept or the system can't say.
///
/// # Errors
///
/// When another has it for longer: a slow disk takes seconds to write.
pub fn hold_message_log() -> Result<Option<std::fs::File>, MessageLogBusy> {
    let Some(file) = message_log_file().filter(|_| keeps_files()) else {
        return Ok(None);
    };
    match hold_file(&file.with_extension("lock"), MESSAGE_LOG_WAIT) {
        Ok(held) => Ok(Some(held)),
        Err(std::fs::TryLockError::WouldBlock) => Err(MessageLogBusy),
        Err(std::fs::TryLockError::Error(_)) => Ok(None),
    }
}

/// When a file was last written and its length: another one after a write.
pub type Written = Option<(std::time::SystemTime, u64)>;

/// The whole message log and its newest entries as they're on disk for this
/// login, which tells a writing by another BACKCORD from none.
pub fn message_log_written() -> [Written; 2] {
    [message_log_file(), message_log_latest_file()].map(|file| printed(&mine(&file?)))
}

/// Keeps Message Logger's whole log for this login, encrypted, and deletes
/// the newest entries kept apart, which it has; none deletes both. Whether
/// it's kept.
pub fn keep_message_log(log: Option<&impl Serialize>) -> bool {
    keep_whole(
        message_log_file(),
        message_log_latest_file(),
        log,
        "the message log",
    )
}

/// Keeps the entries logged since the whole log was last written
/// ([`keep_message_log`]), encrypted; none deletes them.
pub fn keep_message_log_latest(entries: Option<&impl Serialize>) {
    keep_latest(
        message_log_latest_file(),
        entries,
        "the message log's newest entries",
    );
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

/// The records added since [`send_trail_file`] was last written.
fn send_trail_latest_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-send-trail-latest.json"))
}

/// Send Trail's newest records, as [`keep_send_trail_latest`] kept them.
pub fn send_trail_latest<T: DeserializeOwned>() -> Option<T> {
    read_sealed(
        &send_trail_latest_file()?,
        "the send trail's newest records",
    )
}

/// Keeps the whole Send Trail for this login, encrypted, in place of the
/// newest records kept apart too; none deletes both. Whether it's kept.
pub fn keep_send_trail(trail: Option<&impl Serialize>) -> bool {
    keep_whole(
        send_trail_file(),
        send_trail_latest_file(),
        trail,
        "the send trail",
    )
}

/// Keeps the records added since the whole trail was last written,
/// encrypted; none deletes them.
pub fn keep_send_trail_latest(records: Option<&impl Serialize>) {
    keep_latest(
        send_trail_latest_file(),
        records,
        "the send trail's newest records",
    );
}

fn presence_lab_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-presence-lab.json"))
}

/// Backy Scanner's Presence Lab for this login, as [`keep_presence_lab`]
/// kept it. It reads the disk, so callers read it off the async threads.
pub fn presence_lab<T: DeserializeOwned>() -> Option<T> {
    read_sealed(&presence_lab_file()?, "the presence lab")
}

/// What changed since [`presence_lab_file`] was last written.
fn presence_lab_latest_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-presence-lab-latest.json"))
}

/// What Presence Lab changed since it was last written whole, as
/// [`keep_presence_lab_latest`] kept it.
pub fn presence_lab_latest<T: DeserializeOwned>() -> Option<T> {
    read_sealed(
        &presence_lab_latest_file()?,
        "the presence lab's latest changes",
    )
}

/// Keeps the whole Presence Lab for this login, encrypted, in place of what
/// changed since too; none deletes both. Whether it's kept.
pub fn keep_presence_lab(lab: Option<&impl Serialize>) -> bool {
    keep_whole(
        presence_lab_file(),
        presence_lab_latest_file(),
        lab,
        "the presence lab",
    )
}

/// Keeps what Presence Lab changed since it was last written whole,
/// encrypted.
pub fn keep_presence_lab_latest(changes: &impl Serialize) {
    keep_latest(
        presence_lab_latest_file(),
        Some(changes),
        "the presence lab's latest changes",
    );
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

/// What changed since [`mutual_scanner_file`] was last written.
fn mutual_scanner_latest_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-mutual-scanner-latest.json"))
}

/// What Mutual Scanner changed since it was last written whole, as
/// [`keep_mutual_scanner_latest`] kept it.
pub fn mutual_scanner_latest<T: DeserializeOwned>() -> Option<T> {
    read_sealed(
        &mutual_scanner_latest_file()?,
        "the mutual scanner's latest changes",
    )
}

/// Keeps the whole Mutual Scanner for this login, encrypted, in place of
/// what changed since too; none deletes both. Whether it's kept.
pub fn keep_mutual_scanner(kept: Option<&impl Serialize>) -> bool {
    keep_whole(
        mutual_scanner_file(),
        mutual_scanner_latest_file(),
        kept,
        "the mutual scanner",
    )
}

/// Keeps what Mutual Scanner changed since it was last written whole,
/// encrypted.
pub fn keep_mutual_scanner_latest(changes: &impl Serialize) {
    keep_latest(
        mutual_scanner_latest_file(),
        Some(changes),
        "the mutual scanner's latest changes",
    );
}

fn scheduled_messages_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-scheduled-messages.json"))
}

/// Scheduled Messages' queue for this login, as [`keep_scheduled_messages`]
/// kept it.
pub fn scheduled_messages<T: DeserializeOwned>() -> Option<T> {
    read_sealed(&scheduled_messages_file()?, "the scheduled messages")
}

/// [`scheduled_messages`], none kept being an empty queue, or none when there
/// may be some that can't be read now.
pub fn read_scheduled_messages<T: DeserializeOwned + Default>() -> Option<T> {
    let read = scheduled_messages();
    if read.is_none() && scheduled_messages_file().is_some_and(|file| unread(&mine(&file))) {
        return None;
    }
    Some(read.unwrap_or_default())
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
        let _ = delete_mine(&file);
        return;
    };
    if let Err(error) = write_sealed(&file, queue) {
        tracing::warn!(%error, "could not keep the scheduled messages");
    }
}

/// Who has the scheduled messages of an account ([`hold_scheduled`]), or a
/// big deletion of its own ([`crate::wipe_queue`]).
#[derive(Debug)]
pub enum ScheduledHold {
    /// This process, until the file is dropped; none where the system
    /// can't say, and then nobody is known to have them.
    Here(Option<std::fs::File>),
    /// Another BACKCORD on this folder.
    Elsewhere,
}

/// Takes the scheduled messages of the account `user` for this process: of
/// several BACKCORDs on one folder, one keeps and sends them.
pub fn hold_scheduled(user: &str) -> ScheduledHold {
    // The account's own, as two windows may be on two accounts.
    match file()
        .map(|file| file.with_file_name(format!("discord-scheduled-{}.lock", &hash(user)[..16])))
    {
        Some(file) => hold_now(&file),
        None => ScheduledHold::Here(None),
    }
}

/// Takes the lock `file` for this process if no other BACKCORD has it.
pub(crate) fn hold_now(file: &Path) -> ScheduledHold {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let Ok(lock) = open_in_folder(&options, file) else {
        return ScheduledHold::Here(None);
    };
    match lock.try_lock() {
        Ok(()) => ScheduledHold::Here(Some(lock)),
        Err(std::fs::TryLockError::WouldBlock) => ScheduledHold::Elsewhere,
        Err(std::fs::TryLockError::Error(error)) => {
            tracing::warn!(%error, "could not tell whether another BACKCORD has a file");
            ScheduledHold::Here(None)
        }
    }
}

/// Keeps a file of a message Message Logger logged, encrypted, as `name`
/// (digits and `-` alone) in its folder, or, where another account kept its
/// own of the same message, with a number after it; the name it was kept as.
pub fn keep_logged_file(name: &str, data: &[u8]) -> Option<String> {
    /// The most names tried: one for each account here that logged it.
    const NAMES: usize = 100;
    let folder = message_log_folder().filter(|_| logged_name(name) && keeps_files())?;
    let name = std::iter::once(name.to_owned())
        .chain((1..NAMES).map(|more| format!("{name}-{more}")))
        .find(|name| {
            let file = folder.join(name);
            !file.exists() || this_logins(&file)
        })?;
    let kept = write_sealed_with(&folder.join(&name), false, |sealing| {
        sealing.write_all(data)?;
        Ok(())
    });
    if let Err(error) = kept {
        tracing::warn!(%error, "could not keep a logged message's file");
        return None;
    }
    Some(name)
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

/// The names of the logged files written less than `within` ago, whoever's:
/// another BACKCORD on this folder may not have named them in the log yet.
pub fn new_logged_files(within: Duration) -> Vec<String> {
    let Some(folder) = message_log_folder().filter(|_| keeps_files()) else {
        return Vec::new();
    };
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| {
            let written = entry.metadata().and_then(|kept| kept.modified());
            written.is_ok_and(|at| at.elapsed().is_ok_and(|age| age < within))
        })
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect()
}

/// A name [`keep_logged_file`] gives: no path in it.
fn logged_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'-')
}

/// Whether `file` is sealed as the linked login's. One that can't be read
/// now isn't known to be.
fn this_logins(file: &Path) -> bool {
    current_login().is_some_and(|login| sealed::owner(file).is_ok_and(|owner| owner == login))
}

/// Deletes this login's logged files not named in `kept`, then the oldest
/// until those left take at most `size` bytes; the names of those left, or
/// none when that can't be told now. One that can't be read now, as while an
/// antivirus holds it, is left, or its entry would forget it and the next
/// look delete it. Those `waiting` neither go nor count: the log on disk still
/// names them.
pub fn retain_logged_files(
    kept: &std::collections::HashSet<String>,
    waiting: &std::collections::HashSet<String>,
    size: u64,
) -> Option<Vec<String>> {
    let folder = message_log_folder().filter(|_| keeps_files())?;
    let entries = match std::fs::read_dir(&folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Some(vec![]),
        Err(error) => {
            tracing::warn!(%error, "could not look at the logged messages' files");
            return None;
        }
    };
    let login = current_login()?;
    let mut held = Vec::new();
    let mut left = Vec::new();
    for entry in entries {
        // The rest of the folder isn't known.
        let entry = entry.ok()?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if waiting.contains(&name) {
            continue;
        }
        let path = entry.path();
        match sealed::owner(&path) {
            Ok(owner) if owner == login => {}
            Err(error) if passing(&error) => {
                if kept.contains(&name) {
                    held.push(name);
                }
                continue;
            }
            // Another account's, kept with its log until it's switched back
            // to, or damaged.
            _ => continue,
        }
        if !kept.contains(&name) {
            let _ = std::fs::remove_file(&path);
            continue;
        }
        match entry
            .metadata()
            .and_then(|metadata| Ok((metadata.modified()?, metadata.len())))
        {
            Ok((modified, length)) => left.push((modified, length, name, path)),
            Err(_) => held.push(name),
        }
    }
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
    let left = left.into_iter().map(|(_, _, name, _)| name);
    Some(left.chain(held).collect())
}

/// Empties Message Logger's log for this login, and deletes what waits to go
/// back into it ([`take_back`]) and its files: the person emptied it. Whether an
/// empty one is in its place: with none there, another window on this log
/// writes its own whole again, what was cleared with it. One that couldn't be
/// written over is deleted.
pub fn clear_message_log() -> bool {
    if !keeps_files() {
        return false;
    }
    let emptied = keep_message_log(Some(&[(); 0]));
    {
        let _swapping = lock(&SWAPPING);
        let latest = message_log_latest_file().map(|file| (file, true));
        let whole = message_log_file().map(|file| (file, !emptied));
        for (file, gone) in [whole, latest].into_iter().flatten() {
            let kept = gone.then(|| mine(&file));
            for kept in beside(&file).into_iter().chain(kept) {
                if this_logins(&kept) {
                    delete_kept(&kept);
                    lock(&UNREAD).remove(&kept);
                }
            }
        }
    }
    let none = std::collections::HashSet::new();
    retain_logged_files(&none, &none, 0);
    emptied
}

/// What's kept whole in one file and, as it changes, only what changed since
/// in another ([`keep_whole`], [`keep_latest`]). A BACKCORD before 1.9.9 knows
/// the first alone, so the changes go into it as BACKCORD closes or leaves the
/// account, and at the next start when it couldn't.
#[derive(Clone, Copy, Debug)]
pub enum Halves {
    MessageLog,
    SendTrail,
    PresenceLab,
    MutualScanner,
}

impl Halves {
    /// The whole one's file and the changes'.
    fn files(self) -> Option<[PathBuf; 2]> {
        let (whole, latest) = match self {
            Self::MessageLog => (message_log_file(), message_log_latest_file()),
            Self::SendTrail => (send_trail_file(), send_trail_latest_file()),
            Self::PresenceLab => (presence_lab_file(), presence_lab_latest_file()),
            Self::MutualScanner => (mutual_scanner_file(), mutual_scanner_latest_file()),
        };
        Some([whole?, latest?])
    }

    /// Whether all this login kept in them is there as they were read, the
    /// whole one and the changes, each of which gave something or not
    /// (`read`): not when one is there and didn't read, whatever the reason,
    /// nor while part waits beside to go back in ([`take_back`]).
    pub fn all_read(self, read: [bool; 2]) -> bool {
        self.files().is_none_or(|files| {
            files.into_iter().zip(read).all(|(file, read)| {
                let kept = mine(&file);
                let known = read
                    || match sealed::owner(&kept) {
                        Ok(owner) => current_login().is_some_and(|login| login != owner),
                        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
                    };
                known && !unread(&kept) && !beside(&file).iter().any(|waiting| this_logins(waiting))
            })
        })
    }

    /// Whether the whole one was written after the changes, which go as it's
    /// written: by a BACKCORD that doesn't know them, then.
    pub fn whole_is_newer(self) -> bool {
        let Some([whole, latest]) = self.files() else {
            return false;
        };
        match (printed(&mine(&whole)), printed(&mine(&latest))) {
            (Some((whole, _)), Some((latest, _))) => whole > latest,
            _ => false,
        }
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

/// Where a video or sound downloads while it plays, on disk rather than in
/// memory, as the temporary directory may be. The files stay to play again,
/// within a bound, until BACKCORD closes; those of a BACKCORD that didn't close as
/// it should go at the next start.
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
fn login_files() -> [Option<PathBuf>; 20] {
    [
        file(),
        account_latest_file(),
        favorite_gifs_file(),
        auto_delete_file(),
        drafts_file(),
        waiting_file(),
        message_log_file(),
        message_log_latest_file(),
        send_trail_file(),
        send_trail_latest_file(),
        presence_lab_file(),
        presence_lab_latest_file(),
        mutual_scanner_file(),
        mutual_scanner_latest_file(),
        private_bookmarks_file(),
        secret_chats_file(),
        scheduled_messages_file(),
        badge_farm_file(),
        Counts::Voice.file(),
        Counts::Messages.file(),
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
        let owner = match sealed::open(&file, key) {
            Ok((owner, _)) => Some(owner),
            // Nobody knows whose it is: it stays, and nothing goes over it.
            Err(error) if passing(&error) => {
                tracing::warn!(%error, "could not tell whose a Discord login's file is");
                lock(&UNREAD).insert(file);
                continue;
            }
            Err(_) => None,
        };
        match owner {
            // This login's already. What waited aside is older, unless it
            // couldn't come back the last time: [`take_back`] puts what
            // only it has back in.
            Some(owner) if owner == login => {
                if let Some(kept) = kept {
                    put_beside(&kept, &file);
                }
                continue;
            }
            // One that can't move stays, and nothing goes over it: it may
            // hold the only copy of that login's drafts.
            Some(owner) if !move_aside(&file, &owner) => {
                lock(&UNREAD).insert(file);
                continue;
            }
            Some(_) | None => {}
        }
        // One that can't come back now is read where it is ([`place_of`]).
        if let Some(kept) = kept
            && !move_file(&kept, &file)
        {
            std::thread::sleep(Duration::from_millis(100));
            move_file(&kept, &file);
        }
    }
    if let Some(back) = back {
        // Gone once it's empty.
        let _ = std::fs::remove_dir(back);
    }
}

/// Moves `file`, which is `owner`'s, to the folder its files are set aside
/// to; whether it did. What's there already goes beside first, to go back in
/// ([`take_back`]) rather than be written over.
fn move_aside(file: &Path, owner: &str) -> bool {
    let Some(aside) = aside_of(file, owner) else {
        return false;
    };
    if aside.is_file() && put_beside(&aside, file).is_none() {
        return false;
    }
    move_file(file, &aside)
}

/// Where `login`'s `file` goes while another login's is in its place; none
/// for a file that isn't one of [`login_files`].
fn aside_of(file: &Path, login: &str) -> Option<PathBuf> {
    if file.parent() != self::file()?.parent() {
        return None;
    }
    Some(set_aside_folder(login)?.join(file.file_name()?))
}

/// Where `login`'s `file` is read and written: in its place, unless another
/// login's is there. Another BACKCORD on this folder, a chat window or a
/// second window, may go on with one account while this one switches to
/// another: each then keeps to its own files, and neither writes over the
/// other's, nor deletes them.
fn place_of(file: &Path, login: &str) -> PathBuf {
    let Some(aside) = aside_of(file, login) else {
        return file.to_owned();
    };
    match sealed::owner(file) {
        Ok(owner) if owner != login => aside,
        // It couldn't come back, or went aside under this one.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && aside.is_file() => aside,
        _ => file.to_owned(),
    }
}

/// [`place_of`] for the login linked here.
fn mine(file: &Path) -> PathBuf {
    current_login().map_or_else(|| file.to_owned(), |login| place_of(file, &login))
}

/// Deletes what this login kept as `file`, if it's this login's: there may be
/// another's in its place, or one that couldn't be read when it was wanted,
/// and neither goes for having nothing to keep. Without the login's key
/// nothing was read, so nothing is deleted.
fn delete_mine(file: &Path) -> std::io::Result<()> {
    let _swapping = lock(&SWAPPING);
    delete_mine_held(file)
}

/// [`delete_mine`] with [`SWAPPING`] held.
fn delete_mine_held(file: &Path) -> std::io::Result<()> {
    let Some(login) = current_login().filter(|_| keeps_files()) else {
        return Ok(());
    };
    let kept = place_of(file, &login);
    if unread(&kept) {
        return Err(std::io::Error::other(
            "the one kept couldn't be read, so it stays",
        ));
    }
    match sealed::owner(&kept) {
        Ok(owner) if owner == login => std::fs::remove_file(&kept),
        Err(error) if passing(&error) => Err(error),
        _ => Ok(()),
    }
}

/// Moves `from` to `to`, making its folder first; whether it did.
fn move_file(from: &Path, to: &Path) -> bool {
    if let Some(folder) = to.parent()
        && let Err(error) = std::fs::create_dir_all(folder)
    {
        tracing::warn!(%error, "could not set a Discord login's files aside");
        return false;
    }
    if let Err(error) = std::fs::rename(from, to) {
        tracing::warn!(%error, "could not set a Discord login's files aside");
        return false;
    }
    true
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

/// Writes `bytes` to `file` sealed with this computer's key, as what
/// `owner` names is. Without a key nothing is written, least of all plain.
pub(crate) fn write_owned(file: &Path, owner: &str, bytes: &[u8]) -> anyhow::Result<()> {
    let Some(key) = current_key() else {
        anyhow::bail!("there's no key to encrypt it with");
    };
    seal_owned(file, &key, owner, bytes)
}

pub(crate) fn seal_owned(file: &Path, key: &Key, owner: &str, bytes: &[u8]) -> anyhow::Result<()> {
    write_lasting(file, true, |writer| {
        let mut sealing = sealed::seal(writer, key, &hash(owner))?;
        sealing.write_all(bytes)?;
        sealing.finish()?;
        Ok(())
    })
}

/// What [`write_owned`] kept in `file` for `owner`; none for anyone else.
pub(crate) fn read_owned(file: &Path, owner: &str) -> Option<Vec<u8>> {
    open_owned(file, &current_key()?, owner)
}

pub(crate) fn open_owned(file: &Path, key: &Key, owner: &str) -> Option<Vec<u8>> {
    let (whose, mut opening) = sealed::open(file, key).ok()?;
    if whose != hash(owner) {
        return None;
    }
    let mut bytes = Vec::new();
    opening.read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// The session the last [`load`] began.
pub fn current_session() -> u64 {
    SESSION.load(std::sync::atomic::Ordering::Relaxed)
}

/// The session and login something is kept for, noted as it begins: it's
/// theirs however late it's written.
#[derive(Clone, Debug)]
pub(crate) struct Owner {
    session: u64,
    login: String,
}

impl Owner {
    /// The session and login now, if one is linked.
    pub(crate) fn now() -> Option<Self> {
        let _swapping = lock(&SWAPPING);
        Self::held()
    }

    /// [`Owner::now`] with [`SWAPPING`] held.
    fn held() -> Option<Self> {
        Some(Self {
            session: current_session(),
            login: current_login()?,
        })
    }

    /// Whether its session is still the one whose files are in place.
    pub(crate) fn here(&self) -> bool {
        self.session == current_session()
    }

    #[cfg(test)]
    pub(crate) fn of(session: u64, login: &str) -> Self {
        Self {
            session,
            login: login.to_owned(),
        }
    }

    /// Whether `other` is of the same login.
    pub(crate) fn same_login(&self, other: &Self) -> bool {
        self.login == other.login
    }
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
        if lock(&LOGIN).as_ref() != Some(&login) {
            lock(&UNREAD).clear();
        }
        if let Some(key) = &key {
            swap_in(&login, key);
        }
        let reads = key.is_some();
        *lock(&LOGIN) = Some(login.clone());
        *lock(&KEY) = key;
        if reads {
            take_back(&login);
        }
    }
    // The Encrypted Messages passwords read so far were the login before's.
    crate::secret::forget();
    let Some(saved) =
        file().and_then(|file| read_sealed::<Saved>(&file, "the saved Discord account"))
    else {
        return Loaded::default();
    };
    let latest = account_latest_file()
        .and_then(|file| read_sealed::<Latest>(&file, "what changed of the Discord account"));
    let saved = match latest {
        Some(latest) => saved.renewed(latest),
        None => saved,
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
/// so the async side calls it off its threads. Whether all of them are.
pub(crate) fn relogin(old: &str, token: &str) -> bool {
    let login = hash(token);
    // Only while the files are still the replaced login's: switched to
    // another account meanwhile (its files loaded in their place), its
    // files would be labelled as the refreshed one's and written as them.
    let _swapping = lock(&SWAPPING);
    let earlier = {
        let mut current = lock(&LOGIN);
        if current.as_deref() != Some(hash(old).as_str()) {
            tracing::info!("the login refreshed is no longer the one whose files are kept");
            return false;
        }
        current.replace(login.clone())
    };
    let Some(earlier) = earlier else {
        return false;
    };
    let mut all = true;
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
    let own = login_files().into_iter().flatten().flat_map(|file| {
        let mut all = beside(&file);
        all.push(file);
        all
    });
    // Those it has aside while another BACKCORD here is on another account
    // go to the new login's own folder, where they're looked for now.
    let aside: Vec<PathBuf> = login_files()
        .into_iter()
        .flatten()
        .filter_map(|file| {
            let from = aside_of(&file, &earlier).filter(|from| from.is_file())?;
            let to = aside_of(&file, &login)?;
            if move_file(&from, &to) {
                Some(to)
            } else {
                all = false;
                None
            }
        })
        .collect();
    for file in aside.into_iter().chain(own).chain(kept) {
        if let Err(error) = sealed::relabel(&file, &earlier, &login)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(%error, "could not keep a Discord file for the refreshed login");
            all = false;
        }
    }
    all
}

/// What `file` holds for this login, as it reads: none when it's missing,
/// another login's, or doesn't read with this key. When the system won't
/// read it (an antivirus or a backup holding it), it's asked again for a
/// moment; after that it's none too, and [`write_sealed`] leaves the file
/// alone, since what it holds is still good.
fn read_sealed<T: DeserializeOwned>(file: &Path, what: &str) -> Option<T> {
    let file = &mine(file);
    let mut waits = [50, 150].into_iter().map(Duration::from_millis);
    loop {
        // An error of the system's own comes out of serde_json as it was.
        let read = open_sealed(file)
            .and_then(|opening| {
                let length = opening.length();
                packed::read(opening, length)
            })
            // Whole in memory while it reads, which takes a fraction of the
            // time of reading it a byte at a time.
            .and_then(|json| serde_json::from_slice(&json).map_err(std::io::Error::from));
        let error = match read {
            Ok(value) => {
                lock(&UNREAD).remove(file);
                return Some(value);
            }
            Err(error) => error,
        };
        if passing(&error) {
            if let Some(wait) = waits.next() {
                std::thread::sleep(wait);
                continue;
            }
            tracing::warn!(%error, "could not read {what}; its file stays as it is");
            lock(&UNREAD).insert(file.to_owned());
            return None;
        }
        match error.kind() {
            // Another login's: whether it's to be left alone is as it was.
            std::io::ErrorKind::PermissionDenied => return None,
            std::io::ErrorKind::NotFound => {}
            _ => tracing::warn!(%error, "could not read {what}"),
        }
        lock(&UNREAD).remove(file);
        return None;
    }
}

/// Whether `error` is the system's, which may pass, rather than what a file
/// holds or that there's none.
fn passing(error: &std::io::Error) -> bool {
    error.raw_os_error().is_some() && error.kind() != std::io::ErrorKind::NotFound
}

/// Whether `file` couldn't be read when it was wanted ([`UNREAD`]), so it's
/// neither written nor deleted.
fn unread(file: &Path) -> bool {
    lock(&UNREAD).contains(file)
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
/// a key it isn't kept. A file that couldn't be read when it was wanted
/// ([`read_sealed`]) goes beside it first, to go back in at the next start
/// ([`take_back`]); while it still can't be, nothing is written over it.
/// Switched to another account while it's written, it goes with the files of
/// the one it's of ([`commit`]).
fn write_sealed(file: &Path, value: &impl Serialize) -> anyhow::Result<()> {
    let (Some(key), Some(owner)) = (current_key(), Owner::now()) else {
        return Ok(());
    };
    let written = seal_beside(file, value, &key, &owner.login)?;
    commit(&written, file, &owner)
}

/// [`write_sealed`] with [`SWAPPING`] held.
fn write_sealed_held(file: &Path, value: &impl Serialize) -> anyhow::Result<()> {
    let (Some(key), Some(owner)) = (current_key(), Owner::held()) else {
        return Ok(());
    };
    let written = seal_beside(file, value, &key, &owner.login)?;
    commit_held(&written, file, &owner)
}

/// Writes `value` beside `file`, encrypted for `login`, for [`commit`] to put
/// in its place. On disk for good first: Discord has no copy of most of these.
fn seal_beside(
    file: &Path,
    value: &impl Serialize,
    key: &Key,
    login: &str,
) -> anyhow::Result<Partial> {
    write_partial(file, true, |writer| {
        let mut sealing = sealed::seal(writer, key, login)?;
        serde_json::to_writer(&mut sealing, value)?;
        sealing.finish()?;
        Ok(())
    })
}

/// Puts what `owner` wrote for `file` where it belongs by now: in its place;
/// with the files set aside for its login, once another is switched to;
/// nowhere, once it's logged out of. Files are only swapped between one
/// commit and the next, and a commit is a rename: what's slow, writing it,
/// is over, so nobody waits long for another's.
fn commit(written: &Partial, file: &Path, owner: &Owner) -> anyhow::Result<()> {
    let _swapping = lock(&SWAPPING);
    commit_held(written, file, owner)
}

/// [`commit`] with [`SWAPPING`] held.
fn commit_held(written: &Partial, file: &Path, owner: &Owner) -> anyhow::Result<()> {
    if owner.session < FORGOTTEN.load(std::sync::atomic::Ordering::Relaxed) {
        return Ok(());
    }
    let current = current_login();
    // The login may have been refreshed while it was written.
    let login = match &current {
        Some(current) if owner.here() => current,
        _ => &owner.login,
    };
    if *login != owner.login {
        sealed::relabel(&written.0, &owner.login, login)?;
    }
    let to = if current.as_ref() == Some(login) {
        place_of(file, login)
    } else {
        aside_of(file, login).unwrap_or_else(|| file.to_owned())
    };
    if unread(&to) {
        clear_unread(&to, file)?;
    }
    if let Some(folder) = to.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::rename(&written.0, &to)?;
    Ok(())
}

/// Makes way for `kept`, where this login's `file` is, which couldn't be read
/// when it was wanted.
fn clear_unread(kept: &Path, file: &Path) -> anyhow::Result<()> {
    let cleared = match sealed::owner(kept) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => true,
        Err(error) if passing(&error) => false,
        _ => put_beside(kept, file).is_some(),
    };
    if !cleared {
        anyhow::bail!("the one kept couldn't be read, so it stays");
    }
    lock(&UNREAD).remove(kept);
    Ok(())
}

/// Writes the account to `writer`, encrypted for `login` and compressed first:
/// it's tens of megabytes on one that learned many people.
fn pack(writer: impl Write, key: &Key, login: &str, value: &impl Serialize) -> anyhow::Result<()> {
    let mut packing = packed::Packing::new(sealed::seal(writer, key, login)?)?;
    serde_json::to_writer(UntilGivenUp(&mut packing), value)?;
    packing.finish()?.finish()?;
    Ok(())
}

/// Passes writes on until [`finish_saving`] has waited long enough: the save
/// fails then, which leaves the file as the last one wrote it.
struct UntilGivenUp<W>(W);

impl<W: Write> Write for UntilGivenUp<W> {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        if GIVEN_UP.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(std::io::Error::other("BACKCORD closes"));
        }
        self.0.write(data)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

/// Writes what `fill` puts in the writer to `file`, encrypted for this login:
/// one of many in a folder of theirs, each some login's, rather than one of
/// [`login_files`].
fn write_sealed_with(
    file: &Path,
    lasting: bool,
    fill: impl FnOnce(
        &mut sealed::Sealing<&mut std::io::BufWriter<std::fs::File>>,
    ) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let (Some(key), Some(login)) = (current_key(), current_login()) else {
        return Ok(());
    };
    write_lasting(file, lasting, |writer| {
        let mut sealing = sealed::seal(writer, &key, &login)?;
        fill(&mut sealing)?;
        sealing.finish()?;
        Ok(())
    })
}

/// The member lists to save with the account from now on, shared with the
/// service that keeps them.
pub(crate) fn keep_lists(lists: Vec<Arc<MemberList>>) {
    *lock(&LISTS) = lists;
}

/// Those lists, shared: what they take ([`crate::held`]) is worked out
/// without holding them.
pub(crate) fn kept_lists() -> Vec<Arc<MemberList>> {
    lock(&LISTS).clone()
}

/// How long saving waits for the session's [`ClientState`].
const STATE_WAIT: Duration = Duration::from_secs(5);

/// The same as BACKCORD closes, which waits for the save.
const LAST_STATE_WAIT: Duration = Duration::from_millis(300);

/// BACKCORD closes: each [`keep`] saves now and ends.
static CLOSING: std::sync::LazyLock<watch::Sender<bool>> =
    std::sync::LazyLock::new(|| watch::Sender::new(false));
/// How many [`keep`] go on, and what tells when one ends.
static KEEPING: Mutex<usize> = Mutex::new(0);
static KEPT: std::sync::Condvar = std::sync::Condvar::new();
/// BACKCORD waited long enough for the last save, which stops.
static GIVEN_UP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Counts one [`keep`] for as long as it goes on.
struct Keeping;

impl Keeping {
    fn begin() -> Self {
        *lock(&KEEPING) += 1;
        Self
    }
}

impl Drop for Keeping {
    fn drop(&mut self) {
        *lock(&KEEPING) -= 1;
        KEPT.notify_all();
    }
}

/// As BACKCORD closes, once its window is gone: has the account saved, with
/// what changed since the last save, and waits for that at most `within`. A
/// save that takes longer stops, and the file stays as it was.
pub fn finish_saving(within: Duration) {
    write_waiting();
    write_changes(true);
    CLOSING.send_replace(true);
    let (keeping, _) = KEPT
        .wait_timeout_while(lock(&KEEPING), within, |keeping| *keeping > 0)
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if *keeping > 0 {
        GIVEN_UP.store(true, std::sync::atomic::Ordering::Relaxed);
        tracing::warn!("the Discord account took too long to save as BACKCORD closed");
    }
}

/// Waits until BACKCORD closes.
async fn closes(closing: &mut watch::Receiver<bool>) {
    closing.wait_for(|closing| *closing).await.ok();
}

/// Saves the account while connected, a while after it changes, and once
/// more as the service ends or BACKCORD closes. Each save asks the session
/// through `asks` for its [`ClientState`], a copy made only to be written and
/// dropped after; a session that ends leaves it in `last` instead. Without
/// one the account is saved without it, which only makes the next READY
/// whole.
pub(crate) async fn keep(
    mut snapshots: watch::Receiver<Arc<Snapshot>>,
    names: Arc<RwLock<Names>>,
    asks: tokio::sync::mpsc::UnboundedSender<tokio::sync::oneshot::Sender<ClientState>>,
    mut last: tokio::sync::oneshot::Receiver<ClientState>,
) {
    let _keeping = Keeping::begin();
    let mut closing = CLOSING.subscribe();
    // The session it saves for, and its login, even once another is linked.
    let session = current_session();
    let Some(mut login) = current_login() else {
        return;
    };
    let mut ended = false;
    let mut delay = SAVE_DELAY;
    let mut base = None;
    while !ended {
        // What the session left, once it ended.
        let mut left = None;
        tokio::select! {
            biased;
            state = &mut last => {
                ended = true;
                left = state.ok();
            }
            () = closes(&mut closing) => ended = true,
            changed = snapshots.changed() => ended = changed.is_err(),
        }
        if !ended {
            tokio::select! {
                biased;
                state = &mut last => {
                    ended = true;
                    left = state.ok();
                }
                () = closes(&mut closing) => ended = true,
                () = tokio::time::sleep(delay) => {}
            }
        }
        let snapshot = snapshots.borrow_and_update().clone();
        if snapshot.status != Status::Online {
            continue;
        }
        let (reply, answer) = tokio::sync::oneshot::channel();
        let state = if left.is_some() {
            left
        } else if asks.send(reply).is_ok() {
            let wait = if ended { LAST_STATE_WAIT } else { STATE_WAIT };
            tokio::time::timeout(wait, answer)
                .await
                .ok()
                .and_then(Result::ok)
                // It ended as it was asked.
                .or_else(|| if ended { last.try_recv().ok() } else { None })
        } else if ended {
            last.try_recv().ok()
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
        let mut since = base.take();
        let written = tokio::task::spawn_blocking(move || {
            let saved = save_since(
                &mut since,
                session,
                &login,
                &snapshot,
                &names,
                &lists,
                state.as_ref(),
            );
            let size = file()
                .and_then(|file| std::fs::metadata(file).ok())
                .map_or(0, |kept| kept.len());
            (saved, size, since)
        })
        .await;
        if let Ok((saved, size, since)) = written {
            base = since;
            delay = save_delay(size);
            if let Err(error) = saved {
                tracing::warn!(%error, "could not save the Discord account");
            }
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
/// prefetch checks before asking for one again. One whose file is being
/// written counts. It looks at the disk for one the index lacks, so never
/// on the window's thread for a list of them.
pub fn picture_is_kept(url: &str) -> bool {
    being_written(url).is_some() || find(url).is_some()
}

/// The picture at `url`, while its file is written.
fn being_written(url: &str) -> Option<Arc<Vec<u8>>> {
    lock(&WRITING).get(&unsigned(url)).cloned()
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
            Self::Sealed(file) => {
                write_sealed_with(file, false, |sealing| Ok(sealing.write_all(data)?))
            }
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
    // Looked for before the disk: it leaves here only once it's there.
    if let Some(data) = being_written(url) {
        return Some(Vec::clone(&data));
    }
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

/// Whether `data` is surely a picture that doesn't move: a JPEG, or a WebP or
/// PNG that says so. Anything else may play from its file once it's kept.
fn is_still(data: &[u8]) -> bool {
    if data.starts_with(&[0xff, 0xd8, 0xff]) {
        return true;
    }
    if data.starts_with(b"RIFF") && data.get(8..12) == Some(&b"WEBP"[..]) {
        return match data.get(12..16) {
            Some(b"VP8 " | b"VP8L") => true,
            // Its flags, with one for an animation.
            Some(b"VP8X") => data.get(20).is_some_and(|flags| flags & 2 == 0),
            _ => false,
        };
    }
    let Some(mut chunks) = data.strip_prefix(b"\x89PNG\r\n\x1a\n") else {
        return false;
    };
    // An animated PNG says so before its first picture.
    while let Some((length, rest)) = chunks.split_first_chunk::<4>() {
        match rest.get(..4) {
            Some(b"IDAT") => return true,
            Some(b"acTL") | None => return false,
            Some(_) => {}
        }
        // Past its name, what it holds and its checksum.
        let Some(next) = (u32::from_be_bytes(*length) as usize)
            .checked_add(8)
            .and_then(|end| rest.get(end..))
        else {
            return false;
        };
        chunks = next;
    }
    false
}

/// A still picture's place in [`WRITING`], which it leaves when dropped:
/// written, failed, or never begun as BACKCORD closes.
struct Writing(String);

impl Drop for Writing {
    fn drop(&mut self) {
        lock(&WRITING).remove(&self.0);
    }
}

/// Writes `data` as the picture at `address`, and has the index know it.
fn write_picture(
    media: &Arc<media::Media>,
    address: media::Address,
    data: &[u8],
) -> anyhow::Result<()> {
    let bytes = data.len() as u64;
    // An encrypted one, before there's a login or without a key: it
    // can't be written, so the index mustn't take it for kept.
    let Some(file) = media
        .place(address, bytes)
        .filter(|_| !address.sealed() || current_key().is_some())
    else {
        return Ok(());
    };
    let kept = if address.sealed() {
        KeptPicture::Sealed(file)
    } else {
        KeptPicture::Plain(file)
    };
    kept.write(data)?;
    media.kept(address, bytes);
    Ok(())
}

/// Keeps the picture downloaded from `url`, if it's one BACKCORD keeps, and
/// gives it back; none only when keeping it panicked. A still picture comes
/// back at once, its file written meanwhile; one that may move waits for the
/// file, which its frames are read from.
pub(crate) async fn keep_picture(url: &str, data: Vec<u8>) -> Option<Vec<u8>> {
    let address = picture_address(url)
        .filter(|_| data.len() <= LARGEST_PICTURE)
        .map(|(address, _)| address);
    let (Some(address), Some(media)) = (address, media()) else {
        return Some(data);
    };
    if is_still(&data) {
        let name = unsigned(url);
        let begun = {
            let mut writing = lock(&WRITING);
            // Downloaded twice at once: the first is being written.
            if writing.contains_key(&name) {
                return Some(data);
            }
            let held: usize = writing.values().map(|data| data.len()).sum();
            (held + data.len() <= MOST_WRITING).then(|| {
                let copy = Arc::new(data.clone());
                writing.insert(name.clone(), copy.clone());
                (Writing(name), copy)
            })
        };
        if let Some((place, copy)) = begun {
            tokio::task::spawn_blocking(move || {
                // Leaves once the index has the file, not before.
                let _place = place;
                if let Err(error) = write_picture(&media, address, &copy) {
                    tracing::warn!(%error, "could not keep a Discord picture");
                }
            });
            return Some(data);
        }
    }
    let (data, written) = tokio::task::spawn_blocking(move || {
        let written = write_picture(&media, address, &data);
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

/// Deletes what's kept for the login linked now, and for `token`'s, as when
/// logging out, with the pictures and the rest every login shares. What
/// other accounts left stays: their drafts, bookmarks and scheduled
/// messages are nowhere else.
pub fn forget(token: Option<&str>) {
    // A save going on takes its place before this or not at all, or it would
    // put the account back.
    let _swapping = lock(&SWAPPING);
    let ours: Vec<String> = current_login().into_iter().chain(token.map(hash)).collect();
    for file in login_files().into_iter().flatten() {
        match sealed::owner(&file) {
            // Another account's, which couldn't be moved as it was switched
            // away from: it goes where it should have.
            Ok(owner) if !ours.contains(&owner) => {
                move_aside(&file, &owner);
                continue;
            }
            // It may be another's.
            Err(error) if passing(&error) => {
                tracing::warn!(%error, "could not tell whose a Discord file is; it stays");
                continue;
            }
            _ => {}
        }
        delete_kept(&file);
    }
    for login in &ours {
        delete_aside(login);
    }
    for file in [
        gif_home_answer_file(),
        sticker_packs_file(),
        profile_frames_file(),
        profile_effects_file(),
    ]
    .into_iter()
    .flatten()
    {
        delete_kept(&file);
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
        videos(),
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
    unlinked();
}

/// The login's files are no longer read nor written, nor by its session's
/// last save, which may still come.
fn unlinked() {
    FORGOTTEN.store(current_session() + 1, std::sync::atomic::Ordering::Relaxed);
    lock(&LISTS).clear();
    *lock(&KEY) = None;
    *lock(&LOGIN) = None;
}

/// Another BACKCORD on this folder signed the login out, or Discord ended
/// it: this one writes nothing more of it, or its last save would put back
/// what the other deleted.
pub fn let_go() {
    let _swapping = lock(&SWAPPING);
    unlinked();
}

fn delete_kept(file: &Path) {
    match std::fs::remove_file(file) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => tracing::warn!(%error, "could not delete a kept Discord file"),
    }
}

/// Deletes what `login` left while another is linked: its folder, what
/// waits beside the files to go back into them, and its Message Logger
/// files.
fn delete_aside(login: &str) {
    if let Some(folder) = set_aside_folder(login) {
        match std::fs::remove_dir_all(&folder) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => tracing::warn!(%error, "could not delete an account's files"),
        }
        // Gone with the last.
        if let Some(logins) = folder.parent() {
            let _ = std::fs::remove_dir(logins);
        }
    }
    let owned = |file: &Path| sealed::owner(file).is_ok_and(|owner| owner == login);
    for waiting in login_files()
        .into_iter()
        .flatten()
        .flat_map(|file| beside(&file))
    {
        if owned(&waiting) {
            delete_kept(&waiting);
        }
    }
    if let Some(folder) = message_log_folder() {
        for_each_file(&folder, |file| {
            if owned(file) {
                delete_kept(file);
            }
        });
        // Gone once it's empty.
        let _ = std::fs::remove_dir(folder);
    }
}

/// Forgets what the account whose login's hash is `login` left here, as its
/// saved login goes; the one linked now keeps its files.
pub(crate) fn forget_aside(login: &str) {
    let _swapping = lock(&SWAPPING);
    if current_login().as_deref() != Some(login) {
        delete_aside(login);
    }
}

/// Deletes the data folder of the account `id`'s own window, unless that
/// window is open.
pub(crate) fn forget_window(id: &str) {
    if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) {
        return;
    }
    let Some(folder) = file()
        .and_then(|file| Some(file.parent()?.join("windows").join(id)))
        .filter(|folder| folder.is_dir())
    else {
        return;
    };
    if let Err(error) = delete_unless_open(&folder) {
        tracing::warn!(%error, "could not delete an account window's files");
    }
}

/// Deletes `folder`, a data folder, unless a BACKCORD holds its lock.
fn delete_unless_open(folder: &Path) -> std::io::Result<()> {
    let open = std::fs::File::options()
        .write(true)
        .open(folder.join("instance.lock"))
        .is_ok_and(|lock| lock.try_lock().is_err());
    if open {
        return Ok(());
    }
    std::fs::remove_dir_all(folder)
}

/// What tells the files of `token`'s login from others': its hash.
pub(crate) fn login_of(token: &str) -> String {
    hash(token)
}

/// The login whose files are read and written now.
pub(crate) fn linked_login() -> Option<String> {
    current_login()
}

/// Puts the linked login's files aside rather than deleting them: Discord
/// signed the account out, or its data is to stay on this computer.
/// [`adopt`] gives them to its next login.
pub(crate) fn set_aside() {
    let _swapping = lock(&SWAPPING);
    for file in login_files().into_iter().flatten() {
        if let Ok(owner) = sealed::owner(&file) {
            // One that can't move stays, still the login's.
            move_aside(&file, &owner);
        }
    }
    unlinked();
}

/// Each account file here, in its place or set aside, and the hash of the
/// login it's of.
pub(crate) fn account_files() -> Vec<(PathBuf, String)> {
    let Some(file) = file() else {
        return Vec::new();
    };
    let name = file.file_name().unwrap_or_default().to_owned();
    let aside = std::fs::read_dir(file.with_file_name("discord-logins"))
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path().join(&name)));
    std::iter::once(file)
        .chain(aside)
        .filter_map(|file| {
            let owner = sealed::owner(&file).ok()?;
            Some((file, owner))
        })
        .collect()
}

/// The id of the account an account file holds.
pub(crate) fn account_in(file: &Path, key: &Key) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Holds {
        snapshot: Whose,
    }
    #[derive(serde::Deserialize)]
    struct Whose {
        user_id: Option<String>,
    }
    let (_, opening) = sealed::open(file, key).ok()?;
    let length = opening.length();
    let json = packed::read(opening, length).ok()?;
    serde_json::from_slice::<Holds>(&json)
        .ok()?
        .snapshot
        .user_id
}

/// Gives what the login whose hash is `earlier` kept to `token`, the same
/// account's new one: it's in place once [`load`] reads it. Whether all of
/// it is; what isn't stays as it was, to try again.
pub(crate) fn adopt(earlier: &str, token: &str) -> bool {
    let login = hash(token);
    if login == earlier {
        return true;
    }
    let _swapping = lock(&SWAPPING);
    let Some(aside) = set_aside_folder(earlier) else {
        return false;
    };
    let mut all = true;
    for file in login_files().into_iter().flatten() {
        let Some(name) = file.file_name() else {
            continue;
        };
        let mut found = beside(&file);
        let waiting = found.len();
        found.extend([aside.join(name), file.clone()]);
        for (at, from) in found.into_iter().enumerate() {
            match sealed::owner(&from) {
                Ok(owner) if owner == earlier => {}
                Err(error) if passing(&error) => {
                    all = false;
                    continue;
                }
                _ => continue,
            }
            // Moved first: one moved and not labelled is found here again.
            let moved = if at < waiting {
                Some(from)
            } else {
                put_beside(&from, &file)
            };
            all &= moved.is_some_and(|moved| sealed::relabel(&moved, earlier, &login).is_ok());
        }
    }
    for folder in [
        messages_directory(),
        profiles_directory(),
        message_log_folder(),
    ]
    .into_iter()
    .flatten()
    {
        for_each_file(&folder, |file| {
            if let Err(error) = sealed::relabel(file, earlier, &login) {
                tracing::warn!(%error, "could not give a file to the account's new login");
                all = false;
            }
        });
    }
    // Gone once it's empty.
    let _ = std::fs::remove_dir(aside);
    all
}

/// What waits beside `file` to go back into it ([`take_back`]), the oldest
/// first.
fn beside(file: &Path) -> Vec<PathBuf> {
    let (Some(folder), Some(name)) = (
        file.parent(),
        file.file_name().and_then(|name| name.to_str()),
    ) else {
        return Vec::new();
    };
    let start = format!("{name}.unread-");
    let mut found: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(&start))
        })
        .collect();
    found.sort();
    found
}

/// Moves `from` beside `file`, under a name of its own; where it is now.
fn put_beside(from: &Path, file: &Path) -> Option<PathBuf> {
    static MOVES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let mut name = file.file_name()?.to_owned();
    let count = MOVES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    name.push(format!(".unread-{}-{}-{count}", now(), std::process::id()));
    let to = file.with_file_name(name);
    move_file(from, &to).then_some(to)
}

/// Puts what waits beside `login`'s files back into them: those another
/// login of the account left, and those the system wouldn't read when they
/// were wanted, written anew since. Each goes only once the file has it.
fn take_back(login: &str) {
    for file in login_files().into_iter().flatten() {
        for waiting in beside(&file) {
            if !sealed::owner(&waiting).is_ok_and(|owner| owner == login) {
                continue;
            }
            // Not come back itself: it's read where it is until it has.
            if place_of(&file, login) != file {
                continue;
            }
            match sealed::owner(&file) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    move_file(&waiting, &file);
                    continue;
                }
                Ok(owner) if owner == login && !unread(&file) => {}
                _ => continue,
            }
            if [self::file(), account_latest_file()].contains(&Some(file.clone())) {
                // Discord has it all: the one in place is newer.
                delete_kept(&waiting);
                continue;
            }
            let what = "what an account left";
            let (Some(older), Some(newer)) = (
                read_sealed::<serde_json::Value>(&waiting, what),
                read_sealed::<serde_json::Value>(&file, what),
            ) else {
                continue;
            };
            let both = if Counts::are_in(&file) {
                counts::added(older, newer)
            } else {
                merged(older, newer)
            };
            match write_sealed_held(&file, &both) {
                Ok(()) => delete_kept(&waiting),
                Err(error) => tracing::warn!(%error, "could not put back what an account left"),
            }
        }
    }
}

/// `newer` with what only `older` has: the entries of its lists, and of a
/// map those `newer` doesn't name.
fn merged(older: serde_json::Value, newer: serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    match (older, newer) {
        (Value::Array(older), Value::Array(newer)) => {
            let known: BTreeSet<String> = newer.iter().map(Value::to_string).collect();
            let number = |entry: &Value| entry["id"].as_u64();
            let taken: BTreeSet<u64> = newer.iter().filter_map(number).collect();
            let mut next = older
                .iter()
                .chain(&newer)
                .filter_map(number)
                .max()
                .unwrap_or_default();
            let mut all: Vec<Value> = older
                .into_iter()
                .filter(|entry| !known.contains(&entry.to_string()))
                .collect();
            // Scheduled messages are counted: two can't have one number.
            for entry in &mut all {
                if number(entry).is_some_and(|id| taken.contains(&id)) {
                    next = next.saturating_add(1);
                    entry["id"] = next.into();
                }
            }
            all.extend(newer);
            Value::Array(all)
        }
        (Value::Object(older), Value::Object(mut newer)) => {
            for (key, value) in older {
                match newer.get_mut(&key) {
                    None => {
                        newer.insert(key, value);
                    }
                    Some(held) if value.is_array() && held.is_array() => {
                        *held = merged(value, held.take());
                    }
                    Some(_) => {}
                }
            }
            Value::Object(newer)
        }
        (_, newer) => newer,
    }
}

/// The last whole save of the account, as [`keep`] knows it: what's still the
/// same as then isn't written again.
struct Base {
    stamp: u64,
    /// The file as it was written: another BACKCORD on this folder may have
    /// put its own there since.
    kept: (std::time::SystemTime, u64),
    /// [`Names::ticks`] as it began.
    ticks: u64,
    /// What it had, by address: nothing else takes an address while a weak
    /// reference is held to it.
    servers: std::collections::HashMap<
        String,
        (Weak<crate::ready::Server>, Weak<crate::marked::ServerMarks>),
    >,
    lists: Vec<Weak<MemberList>>,
}

/// When `file` was written and its size.
fn printed(file: &Path) -> Option<(std::time::SystemTime, u64)> {
    let kept = std::fs::metadata(file).ok()?;
    Some((kept.modified().ok()?, kept.len()))
}

/// Whether `now` is the very one `then` was.
fn still<T>(then: &Weak<T>, now: &Arc<T>) -> bool {
    std::ptr::eq(then.as_ptr(), Arc::as_ptr(now))
}

/// Saves the account of `session`, whose login is `login`: in place while
/// it's the last session, else in the folder its files were set aside to,
/// as when the session switched away from ends after the next one started.
/// It's written as it goes, rather than all at once: as JSON in memory, with
/// a copy of the names, saving took 7-11 MiB every 20 s on an account of
/// 3,000 people.
///
/// With `base`, the last whole save, only what changed since goes to disk
/// ([`account_latest_file`]), until that's over half of it: the servers, most
/// of the file, and what's known of people seldom change.
fn save_since(
    base: &mut Option<Base>,
    session: u64,
    login: &str,
    snapshot: &Snapshot,
    names: &RwLock<Names>,
    lists: &[Arc<MemberList>],
    state: Option<&ClientState>,
) -> anyhow::Result<()> {
    let (Some(file), Some(key)) = (file(), current_key()) else {
        return Ok(());
    };
    let owner = {
        let _swapping = lock(&SWAPPING);
        // Logged out of since: it isn't put back.
        if session < FORGOTTEN.load(std::sync::atomic::Ordering::Relaxed) {
            return Ok(());
        }
        let current = current_login();
        let login = if current_session() == session {
            current.unwrap_or_else(|| login.to_owned())
        } else if current.as_deref() == Some(login) {
            // Its login goes on in a later session, which saves newer.
            return Ok(());
        } else {
            login.to_owned()
        };
        Owner { session, login }
    };
    // Servers as Discord has them: Local Edits stay local, else the next
    // start read the edited names as Discord's.
    let shown = &snapshot.servers;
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
    let since = base.take().filter(|base| {
        // Read back from where it is, not from memory: a file someone deleted
        // or replaced is written whole.
        owner.here() && printed(&mine(&file)) == Some(base.kept)
    });
    if let Some(since) = since {
        let Some(latest_file) = account_latest_file() else {
            return Ok(());
        };
        let mut changed = snapshot.clone();
        changed.servers.clear();
        let servers = shown
            .iter()
            .zip(&snapshot.servers)
            .map(|(shown, server)| {
                let then = since.servers.get(&shown.id);
                let marks = match then.filter(|(then, _)| still(then, &shown.server)) {
                    Some((_, marks)) => (!still(marks, &shown.marks)).then(|| shown.marks.clone()),
                    None => {
                        changed.servers.push(server.clone());
                        None
                    }
                };
                PlacedServer {
                    id: shown.id.clone(),
                    marks,
                }
            })
            .collect();
        let lists = lists
            .iter()
            .map(|list| {
                let same = since.lists.iter().position(|then| still(then, list));
                same.map_or_else(|| PlacedList::Now(list.clone()), PlacedList::Same)
            })
            .collect();
        let people = names
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .seen_since(since.ticks);
        let saving = SavingLatest {
            base: since.stamp,
            snapshot: &changed,
            servers,
            people: people.iter().copied().collect(),
            names: Names::saving_people(names, Some(people)),
            lists,
            state,
        };
        let written = write_partial(&latest_file, false, |writer| {
            pack(writer, &key, &owner.login, &saving)
        })?;
        let size = printed(&written.0).map_or(u64::MAX, |(_, size)| size);
        commit(&written, &latest_file, &owner)?;
        if size <= since.kept.1 / 2 {
            *base = Some(since);
        }
        return Ok(());
    }
    // Before any of them is written: whoever is learned meanwhile is written
    // again with what changes.
    let ticks = names
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .ticks();
    let stamp = rand::random::<u64>().max(1);
    let saving = Saving {
        stamp,
        snapshot,
        names: LockedNames(names),
        lists,
        state,
    };
    // Files are swapped only as it takes its place, not all the while: that
    // held up every other file kept, on the window's thread too.
    let written = write_partial(&file, false, |writer| {
        pack(writer, &key, &owner.login, &saving)
    })?;
    let kept = printed(&written.0);
    commit(&written, &file, &owner)?;
    {
        // After a switch the one in place is another account's.
        let _swapping = lock(&SWAPPING);
        if !owner.here() {
            return Ok(());
        }
        // It has what changed before it, which names another save anyway.
        if let Some(latest) = account_latest_file() {
            let _ = delete_mine_held(&latest);
        }
    }
    *base = kept.map(|kept| Base {
        stamp,
        kept,
        ticks,
        servers: shown
            .iter()
            .map(|known| {
                let held = (Arc::downgrade(&known.server), Arc::downgrade(&known.marks));
                (known.id.clone(), held)
            })
            .collect(),
        lists: lists.iter().map(Arc::downgrade).collect(),
    });
    Ok(())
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

/// The files [`read_own`] couldn't read, which [`write_own`] leaves alone.
static UNREAD_OWN: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

/// What `file` holds: one of the person's own beside the cache (notes,
/// nicknames, edits), the same for every login. None without it. One the
/// system won't read, as while an antivirus holds it, is tried twice more;
/// if it still won't, [`write_own`] writes nothing over it until it reads.
/// One that isn't JSON, as each of them is, is kept under another name
/// rather than written over.
pub(crate) fn read_own(file: &Path) -> Option<Vec<u8>> {
    if let Some(waiting) = lock(&OWN_WAITING).get(file) {
        return Some(waiting.clone());
    }
    // Before the disk: one written meanwhile is there or here.
    let changes = lock(&OWN_CHANGES).get(file).cloned();
    let kept = read_own_disk(file);
    match changes {
        Some(changes) => with_changes(kept.as_deref(), &changes).or(kept),
        None => kept,
    }
}

/// [`read_own`], of what's on disk alone.
fn read_own_disk(file: &Path) -> Option<Vec<u8>> {
    let mut waits = [50, 150].into_iter().map(Duration::from_millis);
    loop {
        match std::fs::read(file) {
            Ok(data) => {
                if serde_json::from_slice::<serde::de::IgnoredAny>(&data).is_err() {
                    if !set_damaged_aside(file) {
                        lock(&UNREAD_OWN).insert(file.to_owned());
                        return None;
                    }
                    lock(&UNREAD_OWN).remove(file);
                    return None;
                }
                lock(&UNREAD_OWN).remove(file);
                return Some(data);
            }
            Err(error) if passing(&error) => {
                if let Some(wait) = waits.next() {
                    std::thread::sleep(wait);
                    continue;
                }
                let name = file.display();
                tracing::warn!(%error, file = %name, "a kept file won't read; it stays as it is");
                lock(&UNREAD_OWN).insert(file.to_owned());
                return None;
            }
            Err(_) => {
                lock(&UNREAD_OWN).remove(file);
                return None;
            }
        }
    }
}

/// Puts one's own `file`, damaged, under another name; whether it did.
fn set_damaged_aside(file: &Path) -> bool {
    let Some(name) = file.file_name() else {
        return false;
    };
    let mut name = name.to_owned();
    name.push(format!(".unreadable-{}", now()));
    tracing::warn!(file = %file.display(), "a kept file is damaged; it's set aside");
    move_file(file, &file.with_file_name(name))
}

/// Writes `file` as [`write_bytes`] does, but not over one [`read_own`]
/// couldn't read: what it holds would be lost.
pub(crate) fn write_own(file: &Path, data: &[u8]) -> anyhow::Result<()> {
    if lock(&UNREAD_OWN).contains(file) {
        anyhow::bail!("the one kept couldn't be read, so it stays");
    }
    write_lasting(file, true, |writer| Ok(writer.write_all(data)?))
}

/// One's own files waiting to be written, each as it's to be.
static OWN_WAITING: Mutex<BTreeMap<PathBuf, Vec<u8>>> = Mutex::new(BTreeMap::new());

/// Has `file` written with `data` soon, as [`write_own`] writes it, on a
/// thread of its own: a disk busy with another program's writes takes
/// seconds to have it, and those who change these are the window's thread
/// and the session. Of several waiting for one file the last is written;
/// [`read_own`] gives what waits, and BACKCORD's end writes it first.
pub(crate) fn keep_own(file: &Path, data: Vec<u8>) {
    lock(&OWN_WAITING).insert(file.to_owned(), data);
    wake_keeper();
}

/// How long until changes to one's own files that couldn't be written are
/// tried again.
const OWN_AGAIN: Duration = Duration::from_secs(5);

/// Has the thread that writes one's own files write those waiting.
fn wake_keeper() {
    static KEEPER: std::sync::OnceLock<std::sync::mpsc::Sender<()>> = std::sync::OnceLock::new();
    let keeper = KEEPER.get_or_init(|| {
        let (sender, asked) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("backcord-own".into())
            .spawn(move || {
                loop {
                    let idle = lock(&OWN_CHANGES).is_empty() && lock(&OWN_WAITING).is_empty();
                    let asked_to = if idle {
                        asked.recv().is_ok()
                    } else {
                        !matches!(
                            asked.recv_timeout(OWN_AGAIN),
                            Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
                        )
                    };
                    if !asked_to {
                        return;
                    }
                    write_waiting();
                    write_changes(false);
                }
            });
        if let Err(error) = spawned {
            tracing::warn!(%error, "no thread to keep one's own files; they're written at once");
        }
        sender
    });
    if keeper.send(()).is_err() {
        write_waiting();
        write_changes(false);
    }
}

/// Changes to one of one's own files, a JSON object: by the object in it
/// they're in (none for the file itself) and the key, what's there now, or
/// none for one taken away.
type OwnChanges = BTreeMap<(Option<&'static str>, String), Option<serde_json::Value>>;

/// The changes waiting to be written, by file.
static OWN_CHANGES: Mutex<BTreeMap<PathBuf, OwnChanges>> = Mutex::new(BTreeMap::new());

/// Has one entry of `file` changed soon, on the thread [`keep_own`] writes
/// on: `key`, in the object `part` or in the file itself, is `value` now, or
/// goes with none. The rest stays as the disk has it, which another BACKCORD
/// on this folder (a chat window) may have changed since it was read here.
pub(crate) fn change_own(
    file: &Path,
    part: Option<&'static str>,
    key: &str,
    value: Option<serde_json::Value>,
) {
    lock(&OWN_CHANGES)
        .entry(file.to_owned())
        .or_default()
        .insert((part, key.to_owned()), value);
    wake_keeper();
}

/// `data`, one's own file as it's kept (none without one), with `changes`
/// made. None when it isn't the object it should be.
fn with_changes(data: Option<&[u8]>, changes: &OwnChanges) -> Option<Vec<u8>> {
    use serde_json::{Map, Value};
    let mut kept: Map<String, Value> = match data {
        Some(data) => serde_json::from_slice(data).ok()?,
        None => Map::new(),
    };
    for ((part, key), value) in changes {
        let entries = match part {
            None => &mut kept,
            Some(part) => kept
                .entry(*part)
                .or_insert_with(|| Value::Object(Map::new()))
                .as_object_mut()?,
        };
        match value {
            Some(value) => {
                entries.insert(key.clone(), value.clone());
            }
            None => {
                entries.remove(key);
            }
        }
    }
    serde_json::to_vec_pretty(&kept).ok()
}

/// Writes every change [`change_own`] was given that isn't written yet. One
/// that can't be stays for the next try; the `last`, as BACKCORD ends, is
/// written without waiting further for another BACKCORD.
pub(crate) fn write_changes(last: bool) {
    /// Held by the one writing, so an older one never lands last.
    static WRITING: Mutex<()> = Mutex::new(());
    let _writing = lock(&WRITING);
    let waiting = lock(&OWN_CHANGES).clone();
    for (file, changes) in waiting {
        if let Err(error) = write_changed(&file, &changes, last) {
            tracing::warn!(%error, file = %file.display(), "could not change one's own file yet");
            continue;
        }
        // One that came meanwhile waits for its own turn.
        let mut waiting = lock(&OWN_CHANGES);
        if let Some(left) = waiting.get_mut(&file) {
            left.retain(|key, value| changes.get(key) != Some(&*value));
            if left.is_empty() {
                waiting.remove(&file);
            }
        }
    }
}

/// Makes `changes` in `file` as it's on disk now, with no other BACKCORD on
/// this folder changing it in between.
fn write_changed(file: &Path, changes: &OwnChanges, last: bool) -> anyhow::Result<()> {
    let held = hold_file(&file.with_file_name("own-files.lock"), DRAFTS_WAIT);
    // A folder that can't be locked is written all the same.
    if !last && matches!(held, Err(std::fs::TryLockError::WouldBlock)) {
        anyhow::bail!("another BACKCORD is changing one");
    }
    let kept = read_own_disk(file);
    let unread = || anyhow::anyhow!("the one kept couldn't be read, so it stays");
    if lock(&UNREAD_OWN).contains(file) {
        return Err(unread());
    }
    let data = match with_changes(kept.as_deref(), changes) {
        Some(data) => data,
        // JSON, but not what's kept there.
        None if set_damaged_aside(file) => with_changes(None, changes).ok_or_else(unread)?,
        None => return Err(unread()),
    };
    write_own(file, &data)
}

/// One of one's own files as it was last read again, by its time and size,
/// to take in what another BACKCORD on this folder changed.
pub(crate) struct OwnSeen(Mutex<Option<(Option<std::time::SystemTime>, u64)>>);

impl OwnSeen {
    pub(crate) const fn new() -> Self {
        Self(Mutex::new(None))
    }

    /// Puts in `held` what `file` keeps now, as `parse` reads it given what's
    /// held, if the file changed since the last time; whether that's
    /// something else. What was never read stays so until it's asked for,
    /// and a file that can't be read now is no news. It reads the disk.
    pub(crate) fn follow<T: PartialEq>(
        &self,
        file: &Path,
        held: &RwLock<Option<T>>,
        parse: impl FnOnce(&[u8], &T) -> Option<T>,
    ) -> bool {
        let look = || {
            let found = std::fs::metadata(file).ok()?;
            Some((found.modified().ok(), found.len()))
        };
        let stamp = look();
        if stamp.is_none() || *lock(&self.0) == stamp {
            return false;
        }
        // Read before it's held: the window draws from what's held, and a
        // busy disk takes its time.
        let Ok(data) = std::fs::read(file) else {
            return false;
        };
        let mut held = held
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(before) = held.as_ref() else {
            return false;
        };
        // A change made here meanwhile waits among these, or was written
        // since, and the file is read again the next time.
        let changes = lock(&OWN_CHANGES).get(file).cloned().unwrap_or_default();
        if look() != stamp {
            return false;
        }
        let read = with_changes(Some(&data), &changes).and_then(|data| parse(&data, before));
        let Some(now) = read else {
            return false;
        };
        *lock(&self.0) = stamp;
        if now == *before {
            return false;
        }
        *held = Some(now);
        true
    }
}

/// Writes every file [`keep_own`] was given that isn't written yet. One that
/// can't be stays for the next try.
fn write_waiting() {
    /// Held by the one writing, so an older one never lands last.
    static WRITING: Mutex<()> = Mutex::new(());
    let _writing = lock(&WRITING);
    let waiting = lock(&OWN_WAITING).clone();
    for (file, data) in waiting {
        if let Err(error) = write_own(&file, &data) {
            tracing::warn!(%error, file = %file.display(), "could not keep one's own file");
            // A full disk may have room later. Over one that couldn't be read
            // it's never written, and what's there is wanted again.
            if !lock(&UNREAD_OWN).contains(&file) {
                continue;
            }
        }
        // One that came meanwhile waits for its own turn.
        let mut waiting = lock(&OWN_WAITING);
        if waiting.get(&file) == Some(&data) {
            waiting.remove(&file);
        }
    }
}

/// Writes what `fill` puts in the writer as [`write_bytes`] does.
fn write_with(
    file: &Path,
    fill: impl FnOnce(&mut std::io::BufWriter<std::fs::File>) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    write_lasting(file, false, fill)
}

/// [`write_with`]; a `lasting` one waits for the disk to have it before it
/// takes the last one's place, which a power cut otherwise leaves empty.
fn write_lasting(
    file: &Path,
    lasting: bool,
    fill: impl FnOnce(&mut std::io::BufWriter<std::fs::File>) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let written = write_partial(file, lasting, fill)?;
    Ok(std::fs::rename(&written.0, file)?)
}

/// What's written of a file, beside it. Dropped before it takes the file's
/// place, it's deleted: its name is its write's alone, so nothing else would.
struct Partial(PathBuf);

impl Drop for Partial {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Writes what `fill` puts in the writer beside `file`, for [`write_lasting`].
fn write_partial(
    file: &Path,
    lasting: bool,
    fill: impl FnOnce(&mut std::io::BufWriter<std::fs::File>) -> anyhow::Result<()>,
) -> anyhow::Result<Partial> {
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
    let partial = Partial(partial);
    let filled = fill(&mut writer).and_then(|()| {
        writer.flush()?;
        if lasting {
            writer.get_ref().sync_all()?;
        }
        Ok(())
    });
    // Closed first: Windows neither renames nor deletes an open file.
    drop(writer);
    filled.map(|()| partial)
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

    /// `backcord cli` and headless mode knew no chat's password, so they sent
    /// in the clear where the window sends encrypted.
    #[test]
    fn the_encrypted_chats_are_read_from_a_folder_without_a_window() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let chat = crate::secret::Chat {
            password: "pw".into(),
            send: true,
        };
        let chats = std::collections::HashMap::from([("1".to_owned(), chat)]);
        let login = hash("one");
        let write = |file: &Path, key: &Key| {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            let mut sealing = sealed::seal(Vec::new(), key, &login).unwrap();
            sealing
                .write_all(&serde_json::to_vec(&chats).unwrap())
                .unwrap();
            std::fs::write(file, sealing.finish().unwrap()).unwrap();
        };
        let key = crate::token::cache_key().unwrap();
        let none = std::collections::HashMap::new();
        assert_eq!(secret_chats_in(root, "one").unwrap(), none);
        let kept = root.join("discord-secret-chats.json");
        write(&kept, &key);
        assert_eq!(secret_chats_in(root, "one").unwrap(), chats);
        assert_eq!(secret_chats_in(root, "two").unwrap(), none, "not theirs");
        // Another key's can't be read, which isn't none.
        write(&kept, &[1; 32]);
        assert!(secret_chats_in(root, "one").is_err());
        // Set aside while another account is the window's.
        std::fs::remove_file(&kept).unwrap();
        let aside = root.join("discord-logins").join(&login[..16]);
        write(&aside.join("discord-secret-chats.json"), &key);
        assert_eq!(secret_chats_in(root, "one").unwrap(), chats);
    }

    #[test]
    fn a_large_account_is_saved_less_often() {
        assert_eq!(save_delay(0), SAVE_DELAY);
        assert_eq!(save_delay(1 << 20), SAVE_DELAY);
        assert_eq!(save_delay(3 << 20), SAVE_DELAY * 3);
        assert_eq!(save_delay(500 << 20), LONGEST_SAVE_DELAY);
    }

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
    fn write_sealed_for(file: &Path, login: &str, value: &impl Serialize) -> anyhow::Result<()> {
        write_with(file, |writer| pack(writer, &KEY, login, value))
    }

    /// Each save wrote the whole account again, for one message in a server.
    /// Part of the test below.
    fn only_what_changed_is_saved_between_two_whole_saves(snapshot: &Snapshot) {
        let latest = account_latest_file().unwrap();
        let known = |id: &str, name: &str| {
            let user = json!({"id": id, "global_name": name});
            json!({"user": user, "nick": name, "roles": ["30"]})
        };
        let mut names = Names::default();
        names.learn_member("10", &known("2", "Bobby"));
        let names = RwLock::new(names);
        let mut base = None;
        let mut save = |snapshot: &Snapshot| {
            let session = current_session();
            save_since(
                &mut base,
                session,
                &hash("token"),
                snapshot,
                &names,
                &[],
                None,
            )
            .unwrap();
        };
        let mut now = snapshot.clone();
        for id in 100..140 {
            now.servers.push(MarkedServer::from(Server {
                id: id.to_string(),
                name: format!("Server {}", id * 7919),
                ..Default::default()
            }));
        }
        save(&now);
        let whole = std::fs::read(file().unwrap()).unwrap();
        assert!(!latest.exists());

        // A mark changes, a server is renamed, another goes, someone new
        // writes: the whole file stays, and all of it is read back.
        now.servers[0].marks = Arc::default();
        now.servers[1].server = Arc::new(Server {
            id: "100".into(),
            name: "Renamed".into(),
            ..Default::default()
        });
        now.servers.remove(5);
        now.servers.swap(2, 3);
        names
            .write()
            .unwrap()
            .learn_member("10", &known("3", "Cid"));
        save(&now);
        assert_eq!(std::fs::read(file().unwrap()).unwrap(), whole);
        let changed = std::fs::read(&latest).unwrap();
        assert!(!changed.windows(7).any(|window| window == b"Renamed"));
        let shown = load("token", Some(KEY));
        assert_eq!(shown.snapshot.servers, now.servers);
        assert_eq!(shown.snapshot.account, now.account);
        assert_eq!(shown.names.name("10", "2"), Some("Bobby"));
        assert_eq!(shown.names.name("10", "3"), Some("Cid"));

        // The file replaced meanwhile, as by another BACKCORD here: whole.
        std::fs::write(file().unwrap(), b"another's").unwrap();
        now.servers.truncate(3);
        save(&now);
        assert!(!latest.exists());
        assert_eq!(load("token", Some(KEY)).snapshot.servers, now.servers);
        // What changed before a whole save is never put over it, as after a
        // crash between the two.
        std::fs::write(&latest, &changed).unwrap();
        assert_eq!(load("token", Some(KEY)).snapshot.servers, now.servers);
        std::fs::remove_file(&latest).unwrap();
    }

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
            save_since(
                &mut None,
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
        only_what_changed_is_saved_between_two_whole_saves(&snapshot);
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
        // Changed, the others stay, also after another BACKCORD held them.
        let held = hold_drafts().expect("nobody has them");
        let other = std::thread::spawn(|| {
            change_drafts(|kept| {
                kept.insert("discord:10:41".into(), "Later".into());
            })
        });
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(drafts(), written, "it waits");
        drop(held);
        assert!(other.join().unwrap());
        assert_eq!(read_drafts().map(|kept| kept.len()), Some(2));
        keep_drafts(&std::collections::HashMap::new());
        assert!(!drafts_file().unwrap().exists());

        // The messages waiting to be sent, which one BACKCORD at a time has.
        let hold = hold_waiting().expect("nobody has them");
        assert!(hold_waiting().is_none());
        drop(hold);
        assert!(keep_waiting(&["Secret plan"]));
        assert_eq!(super::waiting::<String>(), ["Secret plan"]);
        let sealed = std::fs::read(waiting_file().unwrap()).unwrap();
        assert!(!sealed.windows(6).any(|window| window == b"Secret"));
        assert!(keep_waiting(&[""; 0]) && keep_waiting(&[""; 0]));
        assert!(!waiting_file().unwrap().exists());

        // Message Logger's log and a deleted message's files, encrypted;
        // those no entry names go, then the oldest past the space.
        assert_eq!(message_log::<Vec<String>>(), None);
        keep_message_log(Some(&vec!["entry".to_owned()]));
        assert_eq!(message_log::<Vec<String>>(), Some(vec!["entry".to_owned()]));
        // Its newest entries are kept apart, until the whole log is written.
        keep_message_log_latest(Some(&["Secret plan"]));
        assert_eq!(
            message_log_latest::<Vec<String>>().unwrap(),
            ["Secret plan"]
        );
        assert_eq!(message_log::<Vec<String>>().unwrap(), ["entry"]);
        let sealed = std::fs::read(message_log_latest_file().unwrap()).unwrap();
        assert!(!sealed.windows(6).any(|window| window == b"Secret"));
        // A writing shows to another window, which waits for this one's.
        let written = message_log_written();
        assert!(written.iter().all(Option::is_some));
        let held = hold_message_log().expect("nobody has it");
        assert!(held.is_some());
        assert!(hold_message_log().is_err(), "it's to be tried again");
        drop(held);
        assert_eq!(message_log_written(), written);
        assert!(keep_message_log(Some(&["entry"])));
        assert!(!message_log_latest_file().unwrap().exists());
        assert_eq!(message_log_written()[1], None);
        keep_message_log_latest(Some(&["newer"]));
        let keep = |name: &str, data: &[u8]| keep_logged_file(name, data).unwrap_or_default();
        assert_eq!(keep_logged_file("../x", b"no"), None);
        assert_eq!(keep("5-0", b"picture"), "5-0");
        assert_eq!(keep("6-0", b"another"), "6-0");
        let mut new = new_logged_files(Duration::from_secs(60));
        new.sort();
        assert_eq!(new, ["5-0", "6-0"]);
        assert!(new_logged_files(Duration::ZERO).is_empty());
        let folder = message_log_folder().unwrap();
        assert_ne!(std::fs::read(folder.join("5-0")).unwrap(), b"picture");
        assert_eq!(logged_file("5-0").as_deref(), Some(&b"picture"[..]));
        let named = std::collections::HashSet::from(["5-0".to_owned()]);
        // Another account's file stays, whatever this one's log names.
        let others = folder.join("8-0");
        write_sealed_for(&others, &hash("another"), &"theirs").unwrap();
        // One the log on disk still names waits for it to be written.
        let none = std::collections::HashSet::new();
        let waiting = std::collections::HashSet::from(["6-0".to_owned()]);
        let retain =
            |kept: &_, waiting: &_, size| retain_logged_files(kept, waiting, size).unwrap();
        assert_eq!(retain(&named, &waiting, u64::MAX), ["5-0"]);
        assert!(logged_file("6-0").is_some());
        assert_eq!(retain(&named, &none, u64::MAX), ["5-0"]);
        assert_eq!(logged_file("6-0"), None);
        // Its own of a message the other account logged too goes beside it.
        assert_eq!(keep("8-0", b"mine"), "8-0-1");
        assert_eq!(keep("8-0", b"mine too"), "8-0-1");
        assert_eq!(logged_file("8-0-1").as_deref(), Some(&b"mine too"[..]));
        assert_eq!(retain(&named, &none, u64::MAX), ["5-0"]);
        // One that can't be read now, here a folder in its place, is still
        // there for the log; a folder that can't be listed says nothing.
        let held = folder.with_extension("held");
        std::fs::rename(folder.join("5-0"), &held).unwrap();
        std::fs::create_dir(folder.join("5-0")).unwrap();
        assert_eq!(retain(&named, &none, u64::MAX), ["5-0"]);
        std::fs::remove_dir(folder.join("5-0")).unwrap();
        std::fs::rename(&held, folder.join("5-0")).unwrap();
        let away = folder.with_extension("away");
        std::fs::rename(&folder, &away).unwrap();
        std::fs::write(&folder, b"").unwrap();
        assert_eq!(retain_logged_files(&named, &none, u64::MAX), None);
        std::fs::remove_file(&folder).unwrap();
        std::fs::rename(&away, &folder).unwrap();
        assert!(retain(&named, &none, 0).is_empty());
        // Cleared, an empty one is there, not none, which another window
        // takes for a log to write again.
        let log = message_log_file().unwrap();
        let good = std::fs::read(&log).unwrap();
        keep_message_log_latest(Some(&["newer"]));
        assert_eq!(keep("5-0", b"picture"), "5-0");
        assert!(clear_message_log());
        assert_eq!(message_log::<Vec<String>>(), Some(vec![]));
        assert_eq!(message_log_latest::<Vec<String>>(), None);
        assert_eq!(logged_file("5-0"), None);
        assert!(others.exists());
        std::fs::write(&log, good).unwrap();
        // The log is all there only when each of its files read, or isn't
        // there.
        assert!(Halves::MessageLog.all_read([true, true]));
        assert!(Halves::SendTrail.all_read([false, false]));
        let log = message_log_file().unwrap();
        let good = std::fs::read(&log).unwrap();
        std::fs::write(&log, b"not a log").unwrap();
        assert_eq!(message_log::<Vec<String>>(), None);
        assert!(!Halves::MessageLog.all_read([false, true]));
        std::fs::write(&log, good).unwrap();
        // Written over by a BACKCORD that doesn't know what changed since.
        keep_message_log_latest(Some(&["newer"]));
        assert!(!Halves::MessageLog.whole_is_newer());
        std::thread::sleep(Duration::from_millis(50));
        write_sealed(&log, &["entry"]).unwrap();
        assert!(Halves::MessageLog.whole_is_newer());
        assert!(others.exists());
        assert_eq!(keep("7-0", b"kept"), "7-0");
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
            // A still picture is there while its file is written, and after.
            let still = "https://cdn.discordapp.com/avatars/1/def.webp?size=128";
            let jpeg = b"\xff\xd8\xff still".to_vec();
            assert_eq!(keep_picture(still, jpeg.clone()).await, Some(jpeg.clone()));
            assert!(picture_is_kept(still));
            assert_eq!(picture(still).await, Some(jpeg.clone()));
            for _ in 0..1000 {
                if being_written(still).is_none() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(being_written(still).is_none());
            assert_eq!(kept_picture(still).unwrap().read().unwrap(), jpeg);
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
        assert_eq!(message_log_latest::<Vec<String>>(), None);
        save("other", others, &other("Olive"), Names::default());
        keep_favorite_gifs(&[]);
        let back = load("token", Some(KEY));
        assert_eq!(back.snapshot.account.unwrap().name, "Alice");
        assert_eq!(back.names.name("10", "2"), Some("Bobby"));
        assert!(favorite_gifs().is_some_and(|gifs| !gifs.is_empty()));
        assert_eq!(message_log::<Vec<String>>(), Some(vec!["entry".to_owned()]));
        assert_eq!(message_log_latest::<Vec<String>>().unwrap(), ["newer"]);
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
        assert_eq!(message_log_latest::<Vec<String>>().unwrap(), ["newer"]);
        assert_eq!(logged_file("7-0").as_deref(), Some(&b"kept"[..]));
        assert_eq!(private_bookmarks(), vec![bookmark]);
        assert_eq!(
            scheduled_messages::<Vec<String>>(),
            Some(vec!["later".to_owned()])
        );
        assert_eq!(badge_farm::<Vec<String>>(), Some(vec!["ledger".to_owned()]));

        // A file the system wouldn't read for a while, here a folder in its
        // place, is neither written over nor deleted until it reads again.
        let kept = private_bookmarks_file().unwrap();
        let aside = kept.with_extension("aside");
        std::fs::rename(&kept, &aside).unwrap();
        std::fs::create_dir(&kept).unwrap();
        assert!(private_bookmarks().is_empty());
        std::fs::remove_dir(&kept).unwrap();
        std::fs::rename(&aside, &kept).unwrap();
        keep_private_bookmarks(&[]);
        keep_private_bookmarks(&[PrivateBookmark {
            text: "new".into(),
            ..Default::default()
        }]);
        let texts = || -> Vec<String> {
            let kept = private_bookmarks();
            kept.into_iter().map(|bookmark| bookmark.text).collect()
        };
        // What's written meanwhile is kept, and the next start has both.
        assert_eq!(texts(), ["new"]);
        load("refreshed", Some(KEY));
        assert_eq!(texts(), ["", "new"]);
        assert!(beside(&kept).is_empty());
        // Two windows adding one at once: neither's is lost.
        let adds = ["main", "chat"].map(|text| {
            std::thread::spawn(move || {
                change_private_bookmarks(|kept| {
                    std::thread::sleep(Duration::from_millis(50));
                    kept.push(PrivateBookmark {
                        text: text.into(),
                        ..Default::default()
                    });
                })
            })
        });
        for add in adds {
            assert!(add.join().unwrap());
        }
        assert_eq!(texts().len(), 4);
        assert_eq!(read_private_bookmarks().map(|kept| kept.len()), Some(4));
        // One that doesn't decrypt isn't taken for empty and written over.
        std::fs::write(&kept, b"damaged").unwrap();
        assert_eq!(read_private_bookmarks(), None);
        assert!(change_private_bookmarks(|kept| {
            kept.push(PrivateBookmark::default());
        }));
        assert_eq!(texts(), [""]);
        let aside: Vec<PathBuf> = std::fs::read_dir(kept.parent().unwrap())
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.to_string_lossy().contains(".unreadable-"))
            .collect();
        assert_eq!(aside.len(), 1);
        assert_eq!(std::fs::read(&aside[0]).unwrap(), b"damaged");
        std::fs::remove_file(&aside[0]).unwrap();
        keep_private_bookmarks(&[]);
        assert!(!kept.exists());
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
        // Another account left its drafts, and a file of its message log.
        let secret = |room: &str, text: &str| {
            std::collections::HashMap::from([(room.to_owned(), text.to_owned())])
        };
        load("ann", Some(KEY));
        keep_drafts(&secret("1", "ann's"));
        assert_eq!(keep("9-0", b"ann's"), "9-0");
        load("token", Some(KEY));
        keep_drafts(&secret("1", "mine"));
        assert_eq!(keep("10-0", b"mine"), "10-0");
        let late = current_session();
        forget(Some("token"));
        assert!(!badge_farm_file().unwrap().exists(), "unlinking deletes it");
        // A save that ends after the account was forgotten doesn't put it back.
        load("ann", Some(KEY));
        save("token", late, &snapshot, Names::default());
        assert!(!set_aside_folder(&hash("token")).unwrap().exists());
        assert_eq!(
            drafts(),
            secret("1", "ann's"),
            "logging out of one keeps the other's"
        );
        assert_eq!(logged_file("9-0").as_deref(), Some(&b"ann's"[..]));
        assert!(!message_log_folder().unwrap().join("10-0").exists());

        // Discord signs the account out: what it kept waits for its next
        // login, whoever uses BACKCORD in between.
        keep_scheduled_messages(Some(&json!([{"id": 1, "text": "ann's"}])));
        set_aside();
        assert!(!keeps_files() && !drafts_file().unwrap().exists());
        load("bob", Some(KEY));
        assert!(drafts().is_empty());
        keep_drafts(&secret("2", "bob's"));
        // It had already written something of its own.
        load("ann again", Some(KEY));
        keep_scheduled_messages(Some(&json!([{"id": 1, "text": "since"}])));
        load("bob", Some(KEY));
        assert!(adopt(&hash("ann"), "ann again"));
        assert_eq!(drafts(), secret("2", "bob's"));
        load("ann again", Some(KEY));
        assert_eq!(drafts(), secret("1", "ann's"));
        assert_eq!(
            scheduled_messages::<serde_json::Value>(),
            Some(json!([{"id": 2, "text": "ann's"}, {"id": 1, "text": "since"}]))
        );
        assert_eq!(logged_file("9-0").as_deref(), Some(&b"ann's"[..]));
        assert!(!set_aside_folder(&hash("ann")).unwrap().exists());

        // Another window on this folder goes on with one account while this
        // one switches to another: each keeps to its own files.
        let window = |name: &str| {
            SESSION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            *lock(&LOGIN) = Some(hash(name));
            lock(&UNREAD).clear();
        };
        let queue = |text: &str| keep_scheduled_messages(Some(&vec![text.to_owned()]));
        let queued = || scheduled_messages::<Vec<String>>().unwrap_or_default();
        let none = std::collections::HashMap::new();
        load("one", Some(KEY));
        keep_drafts(&secret("1", "one's"));
        queue("one's");
        assert!(keep_waiting(&["one's"]));
        load("two", Some(KEY));
        keep_drafts(&secret("2", "two's"));
        queue("two's");
        window("one");
        assert_eq!(drafts(), secret("1", "one's"));
        assert_eq!(queued(), ["one's"]);
        keep_drafts(&secret("1", "one's, later"));
        keep_scheduled_messages(None::<&Vec<String>>);
        assert!(queued().is_empty());
        window("two");
        assert_eq!(drafts(), secret("2", "two's"));
        assert_eq!(queued(), ["two's"], "one's having none left it");
        assert!(keep_waiting(&[""; 0]), "nor does it delete one's");
        keep_drafts(&none);
        window("one");
        assert_eq!(drafts(), secret("1", "one's, later"));
        assert_eq!(super::waiting::<String>(), ["one's"]);
        load("one", Some(KEY));
        assert_eq!(drafts(), secret("1", "one's, later"));
        assert_eq!(super::waiting::<String>(), ["one's"]);
        assert!(queued().is_empty());
        // A queue that can't be read now, here a folder in its place, isn't
        // an empty one.
        let kept = read_scheduled_messages::<Vec<String>>;
        assert_eq!(kept(), Some(vec![]));
        let file = scheduled_messages_file().unwrap();
        std::fs::create_dir(&file).unwrap();
        assert_eq!(kept(), None);
        std::fs::remove_dir(&file).unwrap();
        assert_eq!(kept(), Some(vec![]));

        // Written for a login switched away from meanwhile, it goes with its
        // files; for one refreshed meanwhile, it's the new one's.
        let kept = drafts_file().unwrap();
        let write = |text: &str, owner: &Owner| {
            seal_beside(&kept, &secret("1", text), &KEY, &owner.login).unwrap()
        };
        let left = Owner::now().unwrap();
        let written = write("late", &left);
        load("two", Some(KEY));
        commit(&written, &kept, &left).unwrap();
        assert!(drafts().is_empty());
        load("one", Some(KEY));
        assert_eq!(drafts(), secret("1", "late"));
        let before = Owner::now().unwrap();
        let written = write("refreshed", &before);
        assert!(relogin("one", "one again"));
        commit(&written, &kept, &before).unwrap();
        assert_eq!(drafts(), secret("1", "refreshed"));
        assert_eq!(super::waiting::<String>(), ["one's"]);

        // One that can't come back is where it was, and comes back later.
        load("two", Some(KEY));
        std::fs::create_dir(&kept).unwrap();
        load("one again", Some(KEY));
        assert!(drafts().is_empty());
        keep_drafts(&none);
        keep_drafts(&secret("3", "over it"));
        std::fs::remove_dir(&kept).unwrap();
        assert_eq!(drafts(), secret("1", "refreshed"));
        load("one again", Some(KEY));
        assert_eq!(drafts(), secret("1", "refreshed"));
        assert!(kept.is_file());

        // Encrypted Messages' passwords the system won't read, or without
        // their key, aren't none: their chats would send in the clear.
        {
            let none = std::collections::HashMap::new();
            // Another test's, kept while this one's files are in use.
            keep_secret_chats(&none);
            assert_eq!(secret_chats(), Some(none.clone()));
            let chat = crate::secret::Chat {
                password: "pw".into(),
                send: true,
            };
            let chats = std::collections::HashMap::from([("1".to_owned(), chat)]);
            keep_secret_chats(&chats);
            assert_eq!(secret_chats().as_ref(), Some(&chats));
            let kept = secret_chats_file().unwrap();
            let away = kept.with_extension("away");
            std::fs::rename(&kept, &away).unwrap();
            std::fs::create_dir(&kept).unwrap();
            assert_eq!(secret_chats(), None);
            std::fs::remove_dir(&kept).unwrap();
            std::fs::rename(&away, &kept).unwrap();
            assert_eq!(secret_chats().as_ref(), Some(&chats));
            assert!(!secret_chats_locked());
            let key = lock(&super::KEY).take();
            assert!(secret_chats_locked());
            *lock(&super::KEY) = key;
            keep_secret_chats(&none);
            assert!(!kept.exists());
        }

        // Closed in the middle of a switch, with one file still in place:
        // it stays, and the login switched to has its own.
        queue("one's");
        load("two", Some(KEY));
        let queues = scheduled_messages_file().unwrap();
        assert!(move_aside(&queues, &hash("two")));
        let ones = aside_of(&queues, &hash("one again")).unwrap();
        assert!(move_file(&ones, &queues));
        window("two");
        assert_eq!(queued(), ["two's"]);
        queue("two's, later");
        load("one again", Some(KEY));
        assert_eq!(queued(), ["one's"]);
        load("two", Some(KEY));
        assert_eq!(queued(), ["two's, later"]);

        // Closed in the middle of a refresh, with some files labelled: the
        // account's new login takes the others.
        load("one again", Some(KEY));
        sealed::relabel(&queues, &hash("one again"), &hash("one more")).unwrap();
        load("one more", Some(KEY));
        assert!(drafts().is_empty());
        for _ in 0..2 {
            assert!(adopt(&hash("one again"), "one more"));
        }
        load("one more", Some(KEY));
        assert_eq!(drafts(), secret("1", "refreshed"));
        assert_eq!(queued(), ["one's"]);
        save("one more", current_session(), &snapshot, Names::default());
        let ours = account_files()
            .into_iter()
            .find(|(_, owner)| *owner == hash("one more"));
        let (path, _) = ours.expect("its account file");
        assert_eq!(account_in(&path, &KEY).as_deref(), Some("1"));

        // `token::claim`: files a login nobody noted left go to the account's
        // next one, told by the account file with them; another account's
        // stay, and those of a login still saved.
        let key = crate::token::cache_key().unwrap();
        let theirs = Snapshot {
            user_id: Some("2".into()),
            ..Default::default()
        };
        let left = |login: &str, room: &str, snapshot: &Snapshot| {
            load(login, Some(key));
            keep_drafts(&secret(room, login));
            save(login, current_session(), snapshot, Names::default());
        };
        let login = |id: &str| crate::token::Saved {
            id: id.into(),
            name: "alice".into(),
            avatar: None,
        };
        left("ended", "1", &snapshot);
        left("saved", "3", &snapshot);
        crate::token::keep_saved(&login("3"), "saved").unwrap();
        left("friend", "2", &theirs);
        crate::token::claim(Some("1"), "signed in");
        load("signed in", Some(key));
        assert_eq!(drafts(), secret("1", "ended"));
        for (login, room) in [("saved", "3"), ("friend", "2")] {
            load(login, Some(key));
            assert_eq!(drafts(), secret(room, login));
        }
        // One noted with the account too, whatever its files hold.
        load("noted", Some(key));
        keep_drafts(&secret("4", "noted"));
        crate::token::keep_saved(&login("1"), "noted").unwrap();
        crate::token::claim(Some("1"), "signed in again");
        load("signed in again", Some(key));
        let mut both = secret("1", "ended");
        both.extend(secret("4", "noted"));
        assert_eq!(drafts(), both);

        // The scheduled messages of an account are one window's.
        let ScheduledHold::Here(Some(hold)) = hold_scheduled("1") else {
            panic!("nobody has them");
        };
        assert!(matches!(hold_scheduled("1"), ScheduledHold::Elsewhere));
        assert!(matches!(hold_scheduled("2"), ScheduledHold::Here(Some(_))));
        drop(hold);
        assert!(matches!(hold_scheduled("1"), ScheduledHold::Here(Some(_))));

        // The place of an account's file another left there.
        load("token", Some(KEY));
        let account = super::file().unwrap();
        write_sealed_for(&account, &hash("bob"), &"bob's").unwrap();
        save("token", current_session(), &snapshot, Names::default());
        assert_eq!(sealed::owner(&account).unwrap(), hash("bob"), "it stays");
        let back = load("token", Some(KEY));
        assert_eq!(back.snapshot.account.unwrap().name, "Alice");
        let bobs = set_aside_folder(&hash("bob")).unwrap();
        assert!(bobs.join("discord-account.json").exists());

        // A login another window signed out: this one keeps nothing more.
        keep_drafts(&secret("5", "before"));
        let_go();
        keep_drafts(&secret("5", "after"));
        load("token", Some(KEY));
        assert_eq!(drafts(), secret("5", "before"));

        // Forgetting a saved account takes what it left.
        forget_aside(&hash("bob"));
        assert!(!bobs.exists());
        forget(None);
        assert!(load("token", Some(KEY)).snapshot.servers.is_empty());
        assert!(messages("40").is_empty());
        assert_eq!(favorite_gifs(), None);
        assert_eq!(message_log::<Vec<String>>(), None);
        assert!(!pictures().unwrap().exists() && !previews().unwrap().exists());
        assert_eq!(media_usage(), MediaUsage::default());
        assert!(!directory.join("discord-media").join("small").exists());
        assert!(
            set_aside_folder(&hash("ann again")).unwrap().exists(),
            "another account's stay"
        );
        assert!(!profiles_directory().unwrap().exists());
        assert_eq!(kept_gif(gif), None);
        assert!(!gif_home().unwrap().exists());
        assert_eq!(gif_home_answer(), None);
        assert!(
            sticker_packs().is_none(),
            "unlinking deletes the sticker packs"
        );

        counts::each_accounts_counts_are_its_own(&directory, KEY);

        // Forgetting every saved account, as a reset does, takes their own
        // windows' folders; a name that isn't an id takes nothing.
        let windows = directory.join("windows");
        for id in ["3", "other"] {
            std::fs::create_dir_all(windows.join(id)).unwrap();
        }
        forget_window("other");
        forget_window("../windows");
        assert!(windows.join("3").exists());
        assert!(!crate::token::saved().is_empty());
        crate::token::forget_all_saved();
        assert!(crate::token::saved().is_empty() && crate::token::signed_out().is_empty());
        assert!(!windows.join("3").exists());
        assert!(windows.join("other").exists());
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn a_window_that_is_open_keeps_its_folder() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("7");
        std::fs::create_dir_all(folder.join("cache")).unwrap();
        let held = std::fs::File::create(folder.join("instance.lock")).unwrap();
        held.lock().unwrap();
        delete_unless_open(&folder).unwrap();
        assert!(folder.join("cache").exists());
        drop(held);
        delete_unless_open(&folder).unwrap();
        assert!(!folder.exists());
    }

    #[test]
    fn only_pictures_that_surely_hold_still_skip_waiting_for_their_file() {
        let webp = |kind: &[u8], flags: u8| {
            [&b"RIFF\0\0\0\0WEBP"[..], kind, &[10, 0, 0, 0, flags]].concat()
        };
        let png = |chunks: &[&[u8]]| {
            let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
            for kind in chunks {
                file.extend([0, 0, 0, 2]);
                file.extend(*kind);
                file.extend([0; 6]);
            }
            file
        };
        assert!(is_still(b"\xff\xd8\xff\xe0"));
        assert!(is_still(&webp(b"VP8 ", 0)) && is_still(&webp(b"VP8L", 0)));
        assert!(is_still(&webp(b"VP8X", 0x10)) && !is_still(&webp(b"VP8X", 0x12)));
        assert!(is_still(&png(&[b"IHDR", b"IDAT"])));
        assert!(!is_still(&png(&[b"IHDR", b"acTL", b"IDAT"])));
        assert!(!is_still(&png(&[b"IHDR"])));
        assert!(!is_still(b"GIF89a") && !is_still(b"") && !is_still(b"{}"));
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
    fn a_file_kept_soon_reads_at_once_and_its_last_is_written() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("own.json");
        for step in 1..=50 {
            keep_own(&file, step.to_string().into_bytes());
        }
        assert_eq!(read_own(&file).as_deref(), Some(&b"50"[..]));
        write_waiting();
        assert_eq!(std::fs::read(&file).unwrap(), b"50");
        assert!(!lock(&OWN_WAITING).contains_key(&file), "written");
        // One that can't be written, as on a full disk, waits for room rather
        // than be lost: here a folder is in its place.
        let taken = folder.path().join("taken.json");
        std::fs::create_dir_all(taken.join("inside")).unwrap();
        keep_own(&taken, b"51".to_vec());
        write_waiting();
        assert_eq!(read_own(&taken).as_deref(), Some(&b"51"[..]));
        std::fs::remove_dir_all(&taken).unwrap();
        write_waiting();
        assert_eq!(std::fs::read(&taken).unwrap(), b"51");
    }

    /// A chat window and the main one each wrote their whole copy, erasing
    /// what the other had kept since.
    #[test]
    fn a_change_to_ones_own_file_keeps_what_another_window_wrote() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("edits.json");
        let read = || -> serde_json::Value {
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap()
        };
        change_own(&file, Some("servers"), "1", Some(json!({"name": "Mine"})));
        assert!(read_own(&file).is_some(), "it reads at once");
        write_changes(false);
        // Another window's, written since this one read the file.
        std::fs::write(
            &file,
            br#"{"servers": {"1": {"name": "Mine"}, "2": {"name": "Theirs"}}, "roles": {"3": {}}}"#,
        )
        .unwrap();
        change_own(&file, Some("servers"), "1", None);
        change_own(&file, Some("channels"), "4", Some(json!({"emoji": "x"})));
        write_changes(false);
        let both = json!({
            "servers": {"2": {"name": "Theirs"}},
            "channels": {"4": {"emoji": "x"}},
            "roles": {"3": {}},
        });
        assert_eq!(read(), both);
        // While another window writes one, it waits, and isn't lost.
        let held =
            hold_file(&folder.path().join("own-files.lock"), DRAFTS_WAIT).expect("nobody has it");
        change_own(&file, Some("roles"), "3", None);
        write_changes(false);
        assert_eq!(read(), both);
        drop(held);
        write_changes(false);
        assert_eq!(read()["roles"], json!({}));
        assert!(!lock(&OWN_CHANGES).contains_key(&file), "written");
        // One that won't read, here a folder in its place, isn't taken for
        // empty: the change waits until it does.
        let aside = folder.path().join("aside");
        std::fs::rename(&file, &aside).unwrap();
        std::fs::create_dir(&file).unwrap();
        change_own(&file, Some("roles"), "5", Some(json!({})));
        write_changes(true);
        // Not between the two, which would find no file.
        let held =
            hold_file(&folder.path().join("own-files.lock"), DRAFTS_WAIT).expect("nobody has it");
        std::fs::remove_dir(&file).unwrap();
        std::fs::rename(&aside, &file).unwrap();
        drop(held);
        write_changes(true);
        assert_eq!(read()["servers"], both["servers"]);
        assert_eq!(read()["roles"], json!({"5": {}}));
    }

    #[test]
    fn a_kept_file_that_wont_read_isnt_written_over() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("notes.json");
        assert_eq!(read_own(&file), None);
        write_own(&file, b"[1]").unwrap();
        assert_eq!(read_own(&file).as_deref(), Some(&b"[1]"[..]));
        // A folder in its place is an error of the system's, not no file.
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        assert_eq!(read_own(&file), None);
        std::fs::remove_dir(&file).unwrap();
        assert!(write_own(&file, b"two").is_err());
        assert!(!file.exists());
        // Once it's seen again, it's written again.
        assert_eq!(read_own(&file), None);
        write_own(&file, b"[2]").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"[2]");
        // A damaged one, as after a power cut, is kept under another name.
        std::fs::write(&file, [0; 8]).unwrap();
        assert_eq!(read_own(&file), None);
        write_own(&file, b"[3]").unwrap();
        let kept = std::fs::read_dir(folder.path()).unwrap().flatten();
        let damaged = kept
            .filter(|entry| entry.file_name().to_string_lossy().contains(".unreadable-"))
            .count();
        assert_eq!(damaged, 1);
    }

    #[test]
    fn a_failed_write_leaves_nothing_and_an_unfinished_one_goes_later() {
        let folder = tempfile::tempdir().unwrap();
        let left = || std::fs::read_dir(folder.path()).unwrap().count();
        let file = folder.path().join("kept.json");
        write_bytes(&file, b"good").unwrap();
        assert!(write_with(&file, |_| Err(anyhow::anyhow!("no room"))).is_err());
        assert_eq!(
            (left(), std::fs::read(&file).unwrap()),
            (1, b"good".to_vec())
        );
        // Nor one that can't take its place.
        let taken = folder.path().join("taken");
        std::fs::create_dir_all(taken.join("inside")).unwrap();
        assert!(write_bytes(&taken, b"new").is_err());
        assert_eq!(left(), 2);

        let partial = folder.path().join("kept.partial-12-3");
        std::fs::write(&partial, b"half").unwrap();
        delete_partials(folder.path(), PARTIAL_AGE);
        assert!(partial.exists(), "it may still be being written");
        delete_partials(folder.path(), Duration::ZERO);
        assert!(!partial.exists() && file.exists() && taken.exists());
        assert!(!is_partial(Path::new("a.partial")) && !is_partial(Path::new("a.partial-1-x")));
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
