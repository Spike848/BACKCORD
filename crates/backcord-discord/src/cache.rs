//! Discord as BACKCORD last saw it, on disk, so the next start shows it at once
//! while BACKCORD connects, and Discord's answers replace it as they come.
//!
//! - `discord-account.json`: who the account is, its servers and their
//!   channels, its DMs, friends and status; the names BACKCORD learned, which
//!   messages and member lists show people by; the member lists shown
//!   lately; and the unread state with the versions the next IDENTIFY tells
//!   Discord, saved with the servers whose versions go with it (see
//!   [`crate::service::ClientState`]). Calls and who is in voice are left out, since they're over by
//!   then. Compressed, and written at most every `SAVE_DELAY` while
//!   connected, less often when it's large. Most saves write only what
//!   changed since the last whole one, to `discord-account-latest.json`,
//!   which names the whole one it goes with. The main window alone saves it;
//!   a chat window does once that one is gone.
//! - `discord-messages/`: each channel shown lately, its newest
//!   [`CHANNEL_MESSAGES`] messages, for the [`CHANNELS`] used last. Search on
//!   this PC looks through them; see [`search_kept`].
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
//! - `discord-bookmark-shelf.json`: the folders the bookmarks are in and the
//!   messages pinned with Pin for Me, which only this computer knows; see
//!   [`BookmarkShelf`]. `discord-private-bookmarks.json` has Private
//!   Bookmarks' messages. Beside each, `.lock` is held while it changes.
//! - `discord-birthdays.json`: the birthdays this account wrote of people,
//!   which only this computer knows; see [`KeptBirthdays`]. Beside it,
//!   `.lock` too.
//! - `discord-saved-places.json`: who sat in which voice channel, saved with
//!   Move People, by ids alone, and the plans made of them; see
//!   [`SavedSeats`]. Beside it, `.lock` too.
//! - `discord-to-do.json`: the saved searches and the inbox's To do, which
//!   only this computer knows; see [`KeptToDo`]. Beside it, `.lock` too.
//! - `discord-unfinished.json`: beside the drafts, the message each room's
//!   composer replies to, the edit under way and the paths of the files
//!   attached, never the files, kept by the BACKCORD that holds
//!   `discord-unfinished-<login>.lock`, each login's its own; see
//!   `backcord_core`'s `discord_text/unfinished.rs`.
//! - `discord-waiting.json`: the messages not sent yet, kept by the BACKCORD
//!   that holds `discord-waiting.lock`: of several on one folder only it shows
//!   them after a start, and none goes by itself; see `backcord_core`'s `discord_text/waiting.rs`.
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
//! - `discord-alert-history.json`: Alert History, the notifications raised
//!   while it was on, the newest in `discord-alert-history-latest.json`;
//!   see `backcord_core::alert_history`.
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
//! - `discord-changes.json`: what Discord changed, as BACKCORD noticed it:
//!   names and types alone, for every account; see [`crate::changes`].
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
//! What the window's thread changes of the scheduled messages and the
//! bookmarks is written on another (`soon.rs`), for the login and with the
//! key of when it changed. While the credential store gives no key
//! (`late_key.rs`) nothing is written: it's asked for again, and what the
//! person wrote waits in memory until it comes.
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

mod account_state;
mod counts;
pub mod entry_log;
mod kept_search;
mod late_key;
mod logins;
mod media;
mod own_files;
mod packed;
mod pickers;
mod pictures;
mod sealed;
mod sealed_files;
mod seats;
mod shelf;
mod soon;
mod texts;
mod to_do;
mod tool_logs;

pub use account_state::{finish_saving, main_window_ended};
pub use counts::{Added as CountsAdded, Counts, CountsOf, joined as joined_counts};
pub use kept_search::{
    FILE_HITS, FileLine, Held, HeldFile, KEPT_HITS, KeptFound, KeptQuery, change_messages,
    search_kept,
};
pub use late_key::{key_comes, try_key, waits_for_key};
pub use logins::{forget, let_go};
pub use media::{
    BUDGETS as MEDIA_BUDGETS, Clearing as MediaClearing, DEFAULT_BUDGET as DEFAULT_MEDIA_BUDGET,
    Kind as MediaKind, Kinds as MediaKinds, Usage as MediaUsage,
    place::{
        NotMoved as MediaNotMoved, Standing as MediaPlace, forget as forget_media_place,
        move_to as move_media, standing as media_place,
    },
};
pub use pickers::{
    GIF_HOME_FRESH, KeptFrames, KeptGif, KeptHome, KeptHomeGif, KeptShopCatalog, KeptStickerPacks,
    KeptTerm, PROFILE_FRAMES_FRESH, SHOP_CATALOG_EXPIRES, SHOP_CATALOG_FRESH, STICKER_PACKS_FRESH,
    favorite_gifs, gif_ahead_skipped, gif_download, gif_home_answer, gif_home_is_fresh, gif_room,
    has_gif, keep_favorite_gifs, keep_gif, keep_gif_home, keep_gif_home_answer,
    keep_profile_effects, keep_profile_frames, keep_shop_catalog, keep_sticker_packs, kept_gif,
    kept_gif_home, now_millis, pictures_kept, profile_effect, profile_effects_kept, profile_frames,
    profile_frames_are_fresh, retain_gif_home, retain_gif_thumbnails, shop_catalog, skip_gif_ahead,
    sticker_packs, sticker_packs_are_fresh,
};
pub use pictures::{
    KeptPicture, KeptReader, clear_media, kept_picture, media_budget, media_kinds, media_usage,
    picture_is_kept, set_media_budget,
};
pub use seats::{
    PLAN_STEPS, SEATS_KEPT, SEATS_NAME, SavedSeats, SeatsChange, change_saved_seats_soon,
    read_saved_seats,
};
pub use shelf::{
    BookmarkShelf, KeptBirthdays, change_birthdays_soon, change_bookmark_shelf_soon,
    read_birthdays, read_bookmark_shelf,
};
pub use soon::{NotKept, on_not_kept};
pub use texts::{
    PrivateBookmark, WaitingHold, change_drafts, change_private_bookmarks_soon, drafts,
    hold_unfinished, hold_waiting, keep_drafts, keep_secret_chats, keep_unfinished, keep_waiting,
    login_known, private_bookmarks, read_drafts, read_private_bookmarks, read_unfinished,
    secret_chats, secret_chats_in, secret_chats_locked, waiting,
};
pub use to_do::{KeptLater, KeptSearch, KeptTask, KeptToDo, change_to_do_soon, read_to_do};
pub use tool_logs::{
    FilesOf, Halves, MessageLogBusy, ScheduledHold, Written, alert_history, alert_history_latest,
    change_scheduled_soon, clear_message_log, hold_message_log, hold_scheduled, keep_badge_farm,
    keep_logged_file, keep_message_log, keep_message_log_latest, keep_scheduled_soon, keeps_files,
    logged_file, message_log, message_log_latest, message_log_written, mutual_scanner,
    mutual_scanner_latest, new_logged_files, presence_lab, presence_lab_latest, read_badge_farm,
    read_scheduled_messages, reads_scheduled, retain_logged_files, scheduled_messages, send_trail,
    send_trail_latest, stalking_folder,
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

use account_state::{GIVEN_UP, printed};
pub(crate) use account_state::{Loaded, keep, keep_lists, kept_lists, load};
#[cfg(test)]
use account_state::{MAIN_GONE, Saved, one_after_another, read_account, save_since, side_by_side};
pub(crate) use late_key::ask_key_again;
#[cfg(test)]
use late_key::key_came;
pub(crate) use logins::{
    account_files, account_in, adopt, forget_aside, forget_window, linked_login, login_of, relogin,
    set_aside,
};
use logins::{aside_of, beside, delete_kept, place_of, put_beside, swap_in, take_back};
#[cfg(test)]
use logins::{delete_unless_open, move_aside, set_aside_folder};
pub(crate) use own_files::{
    OwnSeen, change_own, forget_own, keep_own, open_in_folder, read_own, waiting_own, write_bytes,
    write_changes, write_own,
};
use own_files::{
    Partial, set_damaged_aside, wake_keeper, write_lasting, write_partial, write_waiting_as,
};
#[cfg(test)]
use own_files::{write_waiting, write_with};
use pickers::{
    favorite_gifs_file, for_each_file, gif_home, gif_home_answer_file, gifs, is_gif_download,
    profile_effects_file, profile_frames_file, sticker_packs_file,
};
#[cfg(test)]
use pictures::being_written;
use pictures::{GIFS_SIZE, media, pictures, previews, prune, touch};
pub(crate) use pictures::{keep_picture, picture};
use sealed_files::{
    commit, delete_for, delete_mine, delete_mine_held, keep_for, move_file, open_sealed, pack,
    passing, read_for, read_sealed, seal_beside, unread, write_sealed, write_sealed_held,
    write_sealed_with,
};
#[cfg(test)]
pub(crate) use sealed_files::{open_owned, seal_owned};
pub(crate) use sealed_files::{read_owned, write_owned};
use seats::{SEATS, saved_seats_file};
#[cfg(test)]
use shelf::change_bookmark_shelf;
use shelf::{BIRTHDAYS, SHELF, birthdays_file, bookmark_shelf_file};
use soon::{
    Soon, forget_kept_soon, kept_soon_waits, lost, tell_not_kept, wake_for_lost, write_kept_soon,
};
use texts::{
    DRAFTS_WAIT, PRIVATE, auto_delete_file, drafts_file, private_bookmarks_file, secret_chats_file,
    unfinished_file, waiting_file, waiting_held,
};
pub(crate) use texts::{auto_deletes, hold_file, keep_auto_deletes};
#[cfg(test)]
use texts::{change_private_bookmarks, hold_drafts, keep_private_bookmarks};
use to_do::{TO_DO, to_do_file};
pub(crate) use tool_logs::hold_now;
#[cfg(test)]
use tool_logs::{WRITING_SCHEDULED, keep_scheduled_messages};
use tool_logs::{
    account_latest_file, alert_history_file, alert_history_latest_file, badge_farm_file,
    forget_scheduled, keep_unkept_scheduled, message_log_file, message_log_folder,
    message_log_latest_file, mutual_scanner_file, mutual_scanner_latest_file, presence_lab_file,
    presence_lab_latest_file, scheduled_messages_file, scheduled_unkept, send_trail_file,
    send_trail_latest_file,
};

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
/// Held from a channel's messages being read to be changed until they're
/// written, and while [`save_messages`] writes them, so neither undoes the
/// other. Taken before [`SWAPPING`], never on the window's thread.
static CHANGING_MESSAGES: Mutex<()> = Mutex::new(());
/// Counts the logins loaded: a session saves in place while it's the last.
static SESSION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// The first session whose files aren't forgotten: one before it, ending
/// late, saves nothing.
static FORGOTTEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Keeps the account in `file` from now on, and the rest beside it. A chat
/// window leaves tidying the folder to the main window ([`at_start`]).
pub fn keep_in(file: PathBuf) {
    let data = file.parent().map(Path::to_owned).unwrap_or_default();
    // Held until it's there: a disk that answers late comes after it.
    let mut kept = lock(&MEDIA);
    let media = media::place::open(&data);
    *kept = Some(media.clone());
    drop(kept);
    *lock(&FILE) = Some(file);
    if let (Some(gifs), Some(messages), Some(profiles), Some(videos)) =
        (gifs(), messages_directory(), profiles_directory(), videos())
    {
        let folders = Folders {
            text: [self::file(), favorite_gifs_file()],
            logged: message_log_folder(),
            data,
            gifs,
            messages,
            profiles,
            videos,
        };
        let main = !crate::service::chat_window();
        crate::threads::on_its_own("backcord-tidy-cache", move || {
            at_start(main, &media, &folders);
        });
    }
}

/// What [`at_start`] tidies.
struct Folders {
    data: PathBuf,
    /// The account's file and the favourite GIFs'.
    text: [Option<PathBuf>; 2],
    logged: Option<PathBuf>,
    gifs: PathBuf,
    messages: PathBuf,
    profiles: PathBuf,
    videos: PathBuf,
}

/// Reads which pictures are kept in `media`, and in the `main` window tidies
/// what the last run left. A chat window opens while that one runs: tidying,
/// it deleted the videos played there, which downloaded again to play again,
/// and the GIFs on their way.
fn at_start(main: bool, media: &Arc<media::Media>, folders: &Folders) {
    if !main {
        media.scan();
        return;
    }
    let Folders {
        data,
        text,
        logged,
        gifs,
        messages,
        profiles,
        videos,
    } = folders;
    for folder in [data, messages, profiles].into_iter().chain(logged) {
        delete_partials(folder, PARTIAL_AGE);
    }
    unsealed(text.iter().flatten().cloned(), [messages, profiles]);
    media.scan();
    media::place::tidy(data, media);
    // Downloads BACKCORD didn't finish before it last closed.
    for_each_file(gifs, |file| {
        if is_gif_download(file) {
            let _ = std::fs::remove_file(file);
        }
    });
    prune(gifs, GIFS_SIZE, usize::MAX);
    prune(messages, u64::MAX, CHANNELS);
    prune(profiles, u64::MAX, PROFILES);
    // Videos played before BACKCORD last closed.
    prune(videos, 0, 0);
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

/// [`place_of`] for the login linked here.
fn mine(file: &Path) -> PathBuf {
    current_login().map_or_else(|| file.to_owned(), |login| place_of(file, &login))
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

/// The session and login something is kept for, noted as it begins: it's
/// theirs however late it's written.
#[derive(Clone, Debug)]
pub(crate) struct Owner {
    session: u64,
    login: String,
}

impl Owner {
    /// Whether `other` is of the same login, refreshed since or not.
    pub(crate) fn same_login(&self, other: &Self) -> bool {
        self.session == other.session || self.login == other.login
    }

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

    /// Whether its login was signed out of since: nothing more of it is kept.
    fn forgotten(&self) -> bool {
        self.session < FORGOTTEN.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Whether it's of the login linked now, refreshed since or not.
    fn linked(&self) -> bool {
        current_login().is_some_and(|login| login == self.login || self.here())
    }
}

/// The session and login now with the key of its files, while they're kept.
fn keeping() -> Option<(Owner, Key)> {
    let _swapping = lock(&SWAPPING);
    Some((Owner::held()?, current_key()?))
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
    let _changing = lock(&CHANGING_MESSAGES);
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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    use crate::{
        marked::{ChannelMarks, MarkedServer, ServerMarks},
        ready::{Channel, Server},
        service::{Account, Conversation},
    };

    const KEY: Key = [1; 32];

    /// Search on this PC over the files, and what Discord deleted meanwhile
    /// taken from one. Part of the test below.
    fn what_is_kept_is_searched_and_changed() {
        let said = |id: u64, channel: &str, content: &str| Message {
            id: id.to_string(),
            channel_id: channel.into(),
            author_id: "7".into(),
            content: content.into(),
            ..Message::default()
        };
        save_messages("50", vec![said(1, "50", "plan A"), said(3, "50", "plan C")]);
        save_messages("51", vec![said(2, "51", "plan B"), said(4, "51", "lunch")]);
        let search = |channels: &[&str], sort, shows: &dyn Fn(&Message) -> bool| {
            let channels: Vec<String> = channels.iter().map(|id| (*id).to_owned()).collect();
            let query = KeptQuery::new(vec![("content", "plan".to_owned())]);
            let found = search_kept(&channels, &query, sort, shows, || false).unwrap();
            let ids: Vec<String> = found.messages.into_iter().map(|said| said.id).collect();
            (found.total, ids.join(" "))
        };
        use crate::search::Sort;
        let both = ["50", "51", "52"];
        assert_eq!(search(&both, Sort::Newest, &|_| true), (3, "3 2 1".into()));
        assert_eq!(search(&both, Sort::Oldest, &|_| true), (3, "1 2 3".into()));
        // A channel left out, as a locked one is, isn't read.
        assert_eq!(search(&["51"], Sort::Newest, &|_| true), (1, "2".into()));
        assert_eq!(
            search(&both, Sort::Newest, &|said| said.id != "3"),
            (2, "2 1".into())
        );
        let query = KeptQuery::new(vec![("content", "plan".to_owned())]);
        assert!(search_kept(&["50".into()], &query, Sort::Newest, |_| true, || true).is_none());
        a_saved_files_text_is_searched(&said);
        // Deleted, it's gone from the disk, and the channel is no more
        // lately used than it was.
        let file = channel_file("50").unwrap();
        let long_ago = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        std::fs::File::options()
            .write(true)
            .open(&file)
            .and_then(|kept| kept.set_modified(long_ago))
            .unwrap();
        let changed = change_messages("50", |messages| messages.remove(&3).is_some());
        assert!(changed);
        assert_eq!(search(&both, Sort::Newest, &|_| true), (2, "2 1".into()));
        let used = std::fs::metadata(&file).unwrap().modified().unwrap();
        assert_eq!(used, long_ago);
        a_file_held_by_another_program_says_it_did_not_change(&file);
        a_save_during_a_change_is_not_undone(said);
        for channel in ["50", "51"] {
            std::fs::remove_file(channel_file(channel).unwrap()).unwrap();
        }
    }

    /// Search Inside Files: the text of a file Message Logger saved, sealed,
    /// and of a preview whose message is older than those kept. Part of the
    /// test below.
    fn a_saved_files_text_is_searched(said: &dyn Fn(u64, &str, &str) -> Message) {
        let with_file = |id: u64, channel: &str| Message {
            attachment_ids: vec!["1".into()],
            attachments: vec![crate::message::Attachment {
                name: "notes.txt".into(),
                ..Default::default()
            }],
            ..said(id, channel, "a file")
        };
        save_messages("53", vec![with_file(70, "53"), said(71, "53", "budget")]);
        assert_eq!(
            keep_logged_file("70-0", b"one\nThe budget is 5\n").as_deref(),
            Some("70-0")
        );
        let saved = message_log_folder().unwrap().join("70-0");
        let sealed = std::fs::read(&saved).unwrap();
        assert!(!sealed.windows(6).any(|window| window == b"budget"));
        let search = |channel: &str| {
            let files = std::collections::HashMap::from([
                ("70".to_owned(), vec![(0, HeldFile::Saved("70-0".into()))]),
                (
                    "60".to_owned(),
                    vec![(0, HeldFile::Shown("old budget".into()))],
                ),
            ]);
            let query = KeptQuery::new(vec![("content", "budget".to_owned())]).with_files(Held {
                files,
                messages: vec![with_file(60, "53")],
            });
            let sort = crate::search::Sort::Newest;
            search_kept(&[channel.to_owned()], &query, sort, |_| true, || false).unwrap()
        };
        let found = search("53");
        assert_eq!((found.total, found.in_files), (1, 2));
        assert_eq!(found.messages[0].id, "71");
        let lines: Vec<(&str, &str)> = found
            .files
            .iter()
            .map(|(message, file)| (message.id.as_str(), file.line.as_str()))
            .collect();
        assert_eq!(lines, [("70", "The budget is 5"), ("60", "old budget")]);
        // A channel left out has none of its files read either.
        assert_eq!(search("54").in_files, 0);
        std::fs::remove_file(saved).unwrap();
        assert_eq!(search("53").in_files, 1, "gone from the log's folder");
        std::fs::remove_file(channel_file("53").unwrap()).unwrap();
    }

    /// Held by an antivirus or a backup, channel 50's file doesn't change and
    /// says so, for the change to be made later. Part of the test below.
    fn a_file_held_by_another_program_says_it_did_not_change(file: &Path) {
        #[cfg(windows)]
        let held = std::os::windows::fs::OpenOptionsExt::share_mode(
            std::fs::File::options().read(true),
            0,
        )
        .open(file)
        .unwrap();
        #[cfg(unix)]
        let allow = |mode| {
            let mode = std::os::unix::fs::PermissionsExt::from_mode(mode);
            std::fs::set_permissions(file, mode).unwrap();
        };
        #[cfg(unix)]
        {
            allow(0o000);
            // Nothing is denied to root.
            if std::fs::File::open(file).is_ok() {
                return allow(0o600);
            }
        }
        let remove = || change_messages("50", |messages| messages.remove(&1).is_some());
        assert!(!remove());
        #[cfg(windows)]
        drop(held);
        #[cfg(unix)]
        allow(0o600);
        assert_eq!(messages("50").len(), 1, "as it was");
        assert!(remove());
        assert!(messages("50").is_empty());
        // One not kept has nothing to change later.
        assert!(change_messages("52", |_| true));
    }

    /// Channel 50 saved while a change to it goes on: what's saved stays.
    /// Part of the test below.
    fn a_save_during_a_change_is_not_undone(said: impl Fn(u64, &str, &str) -> Message) {
        save_messages("50", vec![said(1, "50", "old"), said(2, "50", "gone")]);
        let newer = vec![said(1, "50", "old"), said(5, "50", "new")];
        let (done, saved) = std::sync::mpsc::channel();
        let mut saving = None;
        change_messages("50", |messages| {
            saving = Some(std::thread::spawn(move || {
                save_messages("50", newer);
                let _ = done.send(());
            }));
            // Time enough for it to be written, if it could be.
            let early = saved.recv_timeout(Duration::from_millis(300));
            assert!(early.is_err(), "it waits for the change");
            messages.remove(&2).is_some()
        });
        saving.unwrap().join().unwrap();
        let kept: Vec<String> = messages("50").into_iter().map(|said| said.id).collect();
        assert_eq!(kept, ["1", "5"]);
    }

    /// What the window's thread changes: read at once, and written, however
    /// late, for the login it was changed on. Part of the test below.
    fn what_is_kept_soon_stays_its_logins() {
        let folders = || read_bookmark_shelf().unwrap().folders;
        let saved = || read_private_bookmarks().unwrap().len();
        let queued = || read_scheduled_messages::<Vec<String>>().unwrap();
        let folder = |name: &'static str| {
            assert!(change_bookmark_shelf_soon(move |shelf| {
                shelf.folders.retain(|folder| folder != name);
                shelf.folders.push(name.into());
            }));
        };
        let (tell, told) = std::sync::mpsc::channel();
        on_not_kept(move |what| tell.send(what).unwrap_or_default());
        load("soon", Some(KEY));
        // The disk is busy: nothing is written while these are held.
        let busy = (
            lock(&SHELF.writing),
            lock(&PRIVATE.writing),
            lock(&WRITING_SCHEDULED),
        );
        folder("Trips");
        assert!(change_private_bookmarks_soon(|kept| {
            kept.clear();
            kept.push(PrivateBookmark::default());
        }));
        keep_scheduled_soon(Some(&["soon's"]));
        assert_eq!(folders(), ["Trips"], "read before it's written");
        assert_eq!(saved(), 1);
        assert!(kept_soon_waits() && !bookmark_shelf_file().unwrap().exists());
        // Another account is switched to before the disk has them.
        load("soon other", Some(KEY));
        assert!(folders().is_empty() && saved() == 0);
        drop(busy);
        write_kept_soon(false);
        assert!(!kept_soon_waits());
        assert!(folders().is_empty() && saved() == 0 && queued().is_empty());
        load("soon", Some(KEY));
        assert_eq!(folders(), ["Trips"], "its own had them");
        assert_eq!(saved(), 1);
        assert_eq!(queued(), ["soon's"]);
        // Signed out by Discord: what waited goes aside with the rest.
        folder("Work");
        set_aside();
        load("soon", Some(KEY));
        assert_eq!(folders(), ["Trips", "Work"]);
        assert!(told.try_recv().is_err(), "all of it was kept");
        // Let go of: nothing more of it is written, and that's said once.
        let busy = (lock(&SHELF.writing), lock(&WRITING_SCHEDULED));
        folder("Late");
        let_go();
        drop(busy);
        write_kept_soon(false);
        assert!(!kept_soon_waits());
        assert_eq!(told.try_iter().collect::<Vec<_>>(), [NotKept::Lost]);
        load("soon", Some(KEY));
        let busy = (lock(&SHELF.writing), lock(&WRITING_SCHEDULED));
        keep_scheduled_soon(Some(&["late"]));
        let_go();
        drop(busy);
        write_kept_soon(false);
        assert_eq!(told.try_iter().collect::<Vec<_>>(), [NotKept::Lost]);
        // Logged out of, which deletes them: there's nothing to say.
        load("soon leaves", Some(KEY));
        let busy = (lock(&SHELF.writing), lock(&WRITING_SCHEDULED));
        folder("Gone");
        keep_scheduled_soon(Some(&["gone"]));
        forget_kept_soon(&[hash("soon leaves")]);
        assert!(!kept_soon_waits());
        drop(busy);
        assert!(told.try_recv().is_err());
        load("soon", Some(KEY));
        assert_eq!(folders(), ["Trips", "Work"]);
        // Another BACKCORD is changing it: it waits, but for the last write.
        let theirs = hold_file(
            &bookmark_shelf_file().unwrap().with_extension("lock"),
            DRAFTS_WAIT,
        )
        .expect("nobody has it");
        folder("Held");
        write_kept_soon(false);
        assert!(kept_soon_waits(), "not written over theirs");
        assert!(told.try_recv().is_err(), "the disk is fine");
        write_kept_soon(true);
        assert!(!kept_soon_waits(), "BACKCORD ends");
        drop(theirs);
        assert_eq!(folders(), ["Trips", "Work", "Held"]);
        change_bookmark_shelf(|shelf| shelf.folders.truncate(2));
        // One that can't be written waits, and is there once it can be.
        let kept = bookmark_shelf_file().unwrap();
        let aside = kept.with_extension("aside");
        std::fs::rename(&kept, &aside).unwrap();
        std::fs::create_dir(&kept).unwrap();
        folder("Later");
        write_kept_soon(false);
        assert!(kept_soon_waits(), "still waiting");
        // Not tried while the file is on its way back.
        let busy = lock(&SHELF.writing);
        std::fs::remove_dir(&kept).unwrap();
        std::fs::rename(&aside, &kept).unwrap();
        drop(busy);
        write_kept_soon(false);
        assert!(!kept_soon_waits());
        assert_eq!(folders(), ["Trips", "Work", "Later"]);
        change_bookmark_shelf(|shelf| *shelf = BookmarkShelf::default());
        the_to_do_stays_its_logins();
        the_saved_places_stay_their_logins();
        keep_private_bookmarks(&[]);
        keep_scheduled_messages(None::<&Vec<String>>);
        on_not_kept(|_| {});
    }

    /// The places saved with Move People. Part of the test below.
    fn the_saved_places_stay_their_logins() {
        let names = || -> Vec<String> {
            let kept = read_saved_seats().expect("read").into_iter();
            kept.map(|seats| seats.name).collect()
        };
        let file = saved_seats_file().unwrap();
        let raid = SavedSeats {
            server: "10".into(),
            name: "Raid night".into(),
            at: 1,
            seats: vec![("4".into(), "12".into())],
            steps: None,
        };
        assert!(change_saved_seats_soon(SeatsChange::Save(raid.clone())));
        assert_eq!(names(), ["Raid night"], "read before it's written");
        write_kept_soon(false);
        assert_eq!(read_saved_seats(), Some(vec![raid]));
        let bytes = std::fs::read(&file).unwrap();
        assert!(!bytes.windows(4).any(|part| part == b"Raid"), "encrypted");
        load("soon other", Some(KEY));
        assert!(names().is_empty(), "another account sees none");
        load("soon", Some(KEY));
        assert_eq!(names(), ["Raid night"]);
        assert!(change_saved_seats_soon(SeatsChange::Delete {
            server: "10".into(),
            name: "Raid night".into(),
        }));
        write_kept_soon(false);
        assert!(!file.exists(), "gone with the last");
    }

    /// The saved searches and the inbox's To do. Part of the test below.
    fn the_to_do_stays_its_logins() {
        let searches = || read_to_do().unwrap().searches;
        let file = to_do_file().unwrap();
        assert!(change_to_do_soon(|kept| {
            kept.searches = vec![KeptSearch {
                text: "holiday plans".into(),
                ..KeptSearch::default()
            }];
        }));
        assert_eq!(searches().len(), 1, "read before it's written");
        write_kept_soon(false);
        let bytes = std::fs::read(&file).unwrap();
        assert!(
            !bytes.windows(7).any(|part| part == b"holiday"),
            "encrypted"
        );
        load("soon other", Some(KEY));
        assert!(searches().is_empty(), "another account sees none");
        load("soon", Some(KEY));
        assert_eq!(searches()[0].text, "holiday plans");
        assert!(change_to_do_soon(|kept| *kept = KeptToDo::default()));
        write_kept_soon(false);
        assert!(!file.exists(), "gone once it's empty");
    }

    /// What a login's logs had still to write as it was left lands in its own
    /// files, though another's are in place by then. Part of the test below.
    fn what_an_account_left_is_written_as_its_own() {
        let trail = Halves::SendTrail;
        load("left one", Some(KEY));
        let one = FilesOf::now().unwrap();
        trail.keep_latest(Some(&["first"]), &one);
        assert_eq!(send_trail_latest::<Vec<String>>().unwrap(), ["first"]);
        load("left two", Some(KEY));
        let two = FilesOf::now().unwrap();
        assert!(one.same_login(&one.clone()) && !one.same_login(&two));
        trail.keep_latest(Some(&["two's"]), &two);
        assert!(trail.keep_whole(&["first", "last"], &one));
        assert_eq!(send_trail::<Vec<String>>(), None, "not the next one's");
        assert_eq!(send_trail_latest::<Vec<String>>().unwrap(), ["two's"]);
        load("left one", Some(KEY));
        assert_eq!(send_trail::<Vec<String>>().unwrap(), ["first", "last"]);
        assert_eq!(send_trail_latest::<Vec<String>>(), None);
        // Emptied as another's are in place: only its own go.
        load("left two", Some(KEY));
        trail.delete(&one);
        assert_eq!(send_trail_latest::<Vec<String>>().unwrap(), ["two's"]);
        trail.delete(&two);
        load("left one", Some(KEY));
        assert_eq!(send_trail::<Vec<String>>(), None);
    }

    /// A credential store that gives no key at the start lost what was written
    /// until the next one. Part of the test below.
    fn what_waits_for_the_key_is_kept_once_it_comes() {
        let folders = || read_bookmark_shelf().map(|shelf| shelf.folders);
        let queued = || read_scheduled_messages::<Vec<String>>();
        let folder = |name: &'static str| {
            assert!(change_bookmark_shelf_soon(move |shelf| {
                shelf.folders.retain(|folder| folder != name);
                shelf.folders.push(name.into());
            }));
        };
        let draft =
            |room: &str| std::collections::HashMap::from([(room.to_owned(), "a draft".to_owned())]);
        load("late", Some(KEY));
        assert!(!waits_for_key());
        folder("Trips");
        write_kept_soon(false);
        assert!(keep_scheduled_messages(Some(&["queued"])));
        assert!(keep_drafts(&draft("1")));
        assert!(keep_waiting(&["unsent"]));
        // The next start has no key: nothing is written nor taken for empty.
        load("late", None);
        let hold = hold_waiting().expect("nobody has them");
        let session = current_session();
        assert!(waits_for_key() && !keeps_files());
        let shelf = std::fs::read(bookmark_shelf_file().unwrap()).unwrap();
        folder("Work");
        write_kept_soon(false);
        assert!(kept_soon_waits(), "it waits");
        assert_eq!(
            std::fs::read(bookmark_shelf_file().unwrap()).unwrap(),
            shelf
        );
        assert_eq!(folders(), None);
        assert_eq!(queued(), None);
        assert_eq!(read_drafts(), None);
        assert!(!keep_drafts(&draft("2")) && !keep_waiting(&["newer"]));
        // Not for a login loaded before.
        assert!(!key_came(session - 1, KEY));
        assert!(waits_for_key());
        // It comes: what waited is written with what was there.
        assert!(key_came(session, KEY));
        assert!(!waits_for_key() && !key_came(session, KEY));
        write_kept_soon(false);
        assert!(!kept_soon_waits());
        assert_eq!(folders().unwrap(), ["Trips", "Work"]);
        assert_eq!(queued().unwrap(), ["queued"]);
        assert_eq!(drafts(), draft("1"));
        // Read as nothing before, those there aren't written over.
        assert!(keep_waiting(&["newer"]));
        load("late", Some(KEY));
        let mut unsent = waiting::<String>();
        unsent.sort();
        assert_eq!(unsent, ["newer", "unsent"]);
        assert!(keep_waiting(&[] as &[String]));
        drop(hold);
    }

    /// The key coming late to a chat window, or while another BACKCORD has
    /// the messages waiting to be sent, moved its live file away: at the next
    /// start one sent since showed as not sent. Part of the test below.
    fn a_late_key_leaves_another_backcords_lists_in_place() {
        let lists = || [waiting_file().unwrap(), auto_delete_file().unwrap()];
        let there = || lists().map(|file| file.exists() && beside(&file).is_empty());
        load("lists", Some(KEY));
        assert!(keep_waiting(&["unsent"]));
        write_sealed(&auto_delete_file().unwrap(), &["to delete"]).unwrap();
        // A chat window, whether or not the main one has them.
        load("lists", None);
        crate::service::AS_CHAT_WINDOW.set(true);
        assert!(key_came(current_session(), KEY));
        assert_eq!(there(), [true, true]);
        load("lists", None);
        let hold = hold_waiting().expect("nobody has them");
        assert!(key_came(current_session(), KEY));
        assert_eq!(there(), [true, true]);
        assert!(!keep_waiting(&["newer"]), "it read none of them");
        crate::service::AS_CHAT_WINDOW.set(false);
        drop(hold);
        lock(&UNREAD).clear();
        // Another BACKCORD has them: a lock this process doesn't know of.
        load("lists", None);
        let lock_file = waiting_file().unwrap().with_extension("lock");
        let another = hold_file(&lock_file, Duration::ZERO).expect("free");
        assert!(key_came(current_session(), KEY));
        assert_eq!(there(), [true, true]);
        drop(another);
        // Nobody has them: those to send are read as they're taken.
        load("lists", None);
        assert!(key_came(current_session(), KEY));
        assert_eq!(there(), [true, false]);
        assert_eq!(waiting::<String>(), ["unsent"]);
        // This one has: it read none of them, and both go beside.
        load("lists", None);
        let hold = hold_waiting().expect("nobody has them");
        assert!(key_came(current_session(), KEY));
        assert_eq!(there(), [false, false]);
        drop(hold);
        load("lists", Some(KEY));
        assert_eq!(waiting::<String>(), ["unsent"], "back at the next start");
        assert!(keep_waiting(&[] as &[String]));
        delete_mine(&auto_delete_file().unwrap()).unwrap();
    }

    /// Scheduled while the files had no key, a message was gone with a switch
    /// or as BACKCORD closed, and nothing said so. BadgeFarmer's ledger was
    /// set aside for a new one. Part of the test below.
    fn what_is_scheduled_before_the_queue_is_read_joins_it() {
        let ids = || {
            read_scheduled_messages::<Vec<serde_json::Value>>().map(|queue| {
                let ids = queue.iter().filter_map(|message| message["id"].as_u64());
                ids.collect::<Vec<_>>()
            })
        };
        let message = |id: u64| json!({"id": id});
        let (tell, told) = std::sync::mpsc::channel();
        on_not_kept(move |what| tell.send(what).unwrap_or_default());
        load("early", Some(KEY));
        assert!(keep_scheduled_messages(Some(&[message(1)])));
        keep_badge_farm(&["the ledger"]);
        load("early", None);
        assert!(change_scheduled_soon(vec![2, 3], &[message(2), message(3)]));
        // One of them is taken back.
        assert!(change_scheduled_soon(vec![2, 3], &[message(3)]));
        assert!(kept_soon_waits(), "BACKCORD's end counts them");
        assert_eq!(ids(), None);
        assert_eq!(read_badge_farm::<Vec<String>>(), None, "not a new one");
        // Another account is switched to before its key comes.
        load("early other", Some(KEY));
        write_kept_soon(false);
        assert!(!kept_soon_waits());
        assert_eq!(ids().unwrap(), Vec::<u64>::new());
        load("early", None);
        change_scheduled_soon(vec![4], &[message(4)]);
        assert!(key_came(current_session(), KEY));
        assert_eq!(ids().unwrap(), [1, 3, 4]);
        // The ledger is where it was, and nothing waits beside it.
        let ledger = read_badge_farm::<Vec<String>>();
        assert_eq!(ledger, Some(Some(vec!["the ledger".to_owned()])));
        assert!(beside(&badge_farm_file().unwrap()).is_empty());
        // The whole queue, once read, says what's left of them.
        let busy = lock(&WRITING_SCHEDULED);
        change_scheduled_soon(vec![5], &[message(5)]);
        keep_scheduled_soon(Some(&[message(1)]));
        drop(busy);
        write_kept_soon(false);
        assert_eq!(ids().unwrap(), [1]);
        // One scheduled while a whole queue still waits joins that.
        let busy = lock(&WRITING_SCHEDULED);
        keep_scheduled_soon(Some(&[message(1), message(7)]));
        change_scheduled_soon(vec![6], &[message(6)]);
        drop(busy);
        write_kept_soon(false);
        assert!(!kept_soon_waits());
        assert_eq!(ids().unwrap(), [1, 7, 6]);
        assert!(told.try_recv().is_err(), "nothing was lost");
        keep_scheduled_messages(None::<&Vec<String>>);
        delete_mine(&badge_farm_file().unwrap()).unwrap();
        on_not_kept(|_| {});
    }

    /// Between the key and the passwords read with it, a chat's password was
    /// unknown and nothing said so. Part of the test below.
    fn no_message_goes_in_the_clear_as_the_key_comes() {
        use crate::secret;
        let chat = |password: &str| secret::Chat {
            password: password.into(),
            send: true,
        };
        load("gap", Some(KEY));
        keep_secret_chats(&std::collections::HashMap::from([(
            "1".into(),
            chat("one"),
        )]));
        load("gap", None);
        assert!(secret::unread("1") && secret::chat("1").is_none());
        let mut asked = None;
        assert!(secret::key_comes(|| {
            *lock(&super::KEY) = Some(KEY);
            let (tell, told) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let answer = (secret::unread("1"), secret::chat("1").is_some());
                tell.send(answer).unwrap_or_default();
            });
            let early = told.recv_timeout(Duration::from_millis(300));
            assert!(early.is_err(), "nobody is told before they're read");
            asked = Some(told);
            true
        }));
        let (held_back, known) = asked.unwrap().recv().unwrap();
        assert!(held_back, "what was written meanwhile is in the clear");
        assert!(known);
        // One set before the key joins those on disk.
        load("gap", None);
        secret::set("2", Some(chat("two")));
        assert!(!secret::key_comes(|| false), "another login's");
        assert!(key_came(current_session(), KEY));
        let kept = secret_chats().unwrap();
        assert_eq!((&kept["1"], &kept["2"]), (&chat("one"), &chat("two")));
        keep_secret_chats(&std::collections::HashMap::new());
        // With no chat encrypted, nothing is held back.
        load("gap", None);
        assert!(key_came(current_session(), KEY));
        assert!(!secret::unread("1"));
        secret::forget();
    }

    /// Bookmarks' folders and Pin for Me's messages. Part of the test below.
    fn the_shelf_is_kept_until_it_is_empty() {
        let file = bookmark_shelf_file().unwrap();
        assert_eq!(read_bookmark_shelf(), Some(BookmarkShelf::default()));
        let kept = change_bookmark_shelf(|shelf| shelf.folders.push("Trips".into()));
        assert_eq!(kept, read_bookmark_shelf());
        assert_eq!(kept.unwrap().folders, ["Trips"]);
        let bytes = std::fs::read(&file).unwrap();
        assert!(!bytes.windows(5).any(|part| part == b"Trips"), "encrypted");
        assert!(change_bookmark_shelf(|shelf| shelf.folders.clear()).is_some());
        assert!(!file.exists());
    }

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

    /// A chat window's save had the main window write the whole account again,
    /// and the other way round. Part of the test below.
    fn a_chat_window_leaves_the_account_to_the_main_one(snapshot: &Snapshot) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let (whole, latest) = (file().unwrap(), account_latest_file().unwrap());
        // One window's session, from its first snapshot to its end, and what
        // the file is by then.
        let run = |chat_window: bool, main_gone: bool| {
            crate::service::AS_CHAT_WINDOW.set(chat_window);
            MAIN_GONE.send_replace(main_gone);
            let (_snapshots, shown) = watch::channel(Arc::new(snapshot.clone()));
            let (asks, _asked) = tokio::sync::mpsc::unbounded_channel();
            let (last, left) = tokio::sync::oneshot::channel();
            assert!(last.send(ClientState::default()).is_ok());
            runtime.block_on(keep(shown, Arc::default(), asks, left));
            crate::service::AS_CHAT_WINDOW.set(false);
            MAIN_GONE.send_replace(false);
            std::fs::read(&whole).ok()
        };
        let long_ago = || {
            std::fs::File::options()
                .write(true)
                .open(&whole)
                .and_then(|kept| {
                    kept.set_modified(std::time::SystemTime::now() - Duration::from_secs(600))
                })
                .unwrap();
        };
        assert_eq!(run(true, false), None, "the main window saves it");
        assert!(run(false, false).is_some(), "as it does");
        std::fs::remove_file(&whole).unwrap();
        // Gone with nothing saved, the chat window saves it, with what the
        // next IDENTIFY needs.
        let kept = run(true, true);
        assert!(kept.is_some());
        let read = load("token", Some(KEY));
        assert_eq!(read.snapshot.servers, snapshot.servers);
        assert!(read.state.is_some());
        // Gone having just saved, whole or what changed: that stays.
        assert!(run(true, true) == kept);
        long_ago();
        std::fs::write(&latest, b"just now").unwrap();
        assert!(run(true, true) == kept);
        std::fs::remove_file(&latest).unwrap();
        // Killed a while after its last save: the chat window knows more.
        assert!(run(true, false) == kept);
        let newer = run(true, true);
        assert!(newer.is_some() && newer != kept);
        std::fs::remove_file(&whole).unwrap();
    }

    /// The two files of the account, whatever is wrong with either. Part of
    /// the test below.
    fn both_files_read_at_once_as_one_after_the_other(snapshot: &Snapshot) {
        let (whole, latest) = (file().unwrap(), account_latest_file().unwrap());
        // The name of a server and of someone, which only the second has new.
        let read = || {
            let told = |saved: Option<Saved>| {
                saved.map(|saved| {
                    let names = Names::restore(saved.names);
                    (
                        saved.stamp,
                        saved.snapshot.servers.clone(),
                        names.name("10", "3").map(str::to_owned),
                        saved.lists.len(),
                        saved.state.is_some(),
                    )
                })
            };
            let before = told(one_after_another(&whole, &latest));
            assert_eq!(told(side_by_side(&whole, &latest)), before);
            assert_eq!(told(read_account()), before);
            assert!(lock(&UNREAD).is_empty());
            before.map(|(_, servers, name, _, state)| {
                let server = servers.iter().find(|server| server.id == "100");
                (server.map(|server| server.name.clone()), name, state)
            })
        };
        let server = |name: &str| {
            Arc::new(Server {
                id: "100".into(),
                name: name.into(),
                ..Default::default()
            })
        };
        let save = |base: &mut _, snapshot: &Snapshot, names: &_, state: Option<&ClientState>| {
            let session = current_session();
            save_since(base, session, &hash("token"), snapshot, names, &[], state).unwrap();
        };
        let mut now = snapshot.clone();
        now.servers.push(MarkedServer::from(server("Before")));
        let names = RwLock::new(Names::default());
        let mut base = None;
        save(&mut base, &now, &names, None);
        let place = now.servers.len() - 1;
        now.servers[place].server = server("Renamed");
        names.write().unwrap().learn_member(
            "10",
            &json!({"user": {"id": "3", "global_name": "Cid"}, "roles": []}),
        );
        save(&mut base, &now, &names, Some(&ClientState::default()));
        let first = std::fs::read(&whole).unwrap();
        let changed = std::fs::read(&latest).unwrap();
        let old = Some((Some("Before".to_owned()), None, false));
        let new = Some((Some("Renamed".to_owned()), Some("Cid".to_owned()), true));
        assert_eq!(read(), new);
        // The second missing, damaged, or another login's.
        std::fs::remove_file(&latest).unwrap();
        assert_eq!(read(), old);
        std::fs::write(&latest, b"damaged").unwrap();
        assert_eq!(read(), old);
        std::fs::write(&latest, &changed[..changed.len() / 2]).unwrap();
        assert_eq!(read(), old);
        write_sealed_for(&latest, &hash("another"), &"theirs").unwrap();
        assert_eq!(read(), old);
        // The first damaged or missing: the second alone is nothing.
        std::fs::write(&latest, &changed).unwrap();
        std::fs::write(&whole, &first[..first.len() / 2]).unwrap();
        assert_eq!(read(), None);
        std::fs::remove_file(&whole).unwrap();
        assert_eq!(read(), None);
        // The second of another whole save.
        save(&mut None, snapshot, &RwLock::default(), None);
        std::fs::write(&latest, &changed).unwrap();
        assert_eq!(read(), Some((None, None, false)));
        std::fs::write(&whole, &first).unwrap();
        assert_eq!(read(), new, "its own again");
        std::fs::remove_file(&whole).unwrap();
        std::fs::remove_file(&latest).unwrap();
    }

    /// A chat window opened after a video was played deleted it, and it
    /// downloaded again to play again.
    #[test]
    fn a_chat_window_tidies_nothing_as_it_starts() {
        let folder = tempfile::tempdir().unwrap();
        let data = folder.path().to_owned();
        let within = |name: &str| data.join(name);
        let folders = Folders {
            text: [Some(within("discord-account.json")), None],
            logged: Some(within("discord-message-log")),
            data: data.clone(),
            gifs: within("discord-gifs"),
            messages: within("discord-messages"),
            profiles: within("discord-profiles"),
            videos: within("discord-videos"),
        };
        let left = [
            within("discord-account.json"),
            folders.videos.join("played"),
            folders.gifs.join("a.1.download"),
            folders.messages.join("41.json"),
            within("discord-message-log").join("5-0.partial-1-2"),
        ];
        let long_ago = std::time::SystemTime::now() - 2 * PARTIAL_AGE;
        for file in &left {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, b"{}").unwrap();
            std::fs::File::options()
                .write(true)
                .open(file)
                .and_then(|kept| kept.set_modified(long_ago))
                .unwrap();
        }
        let kept = folders.gifs.join("kept");
        std::fs::write(&kept, b"gif").unwrap();
        let there = || left.iter().filter(|file| file.exists()).count();
        let started = |main: bool| {
            let before = [within("discord-pictures"), within("discord-previews")];
            let media = media::Media::open(within("discord-media"), before);
            assert!(!media.ready());
            at_start(main, &media, &folders);
            assert!(media.ready(), "either reads which pictures are kept");
        };
        started(false);
        assert_eq!(there(), left.len(), "the main window's, which runs");
        started(true);
        assert_eq!(there(), 0, "what its last run left");
        assert!(kept.exists());
    }

    /// What a start waits for to read a large account, and what saving it
    /// takes with two chat windows open: the way before beside the one now.
    /// See docs/measurements/README.md.
    #[test]
    #[ignore = "a measurement"]
    fn account_cost() {
        const ROUNDS: usize = 21;
        const SAVES: usize = 8;
        let folder = tempfile::tempdir().unwrap();
        keep_in(folder.path().join("discord-account.json"));
        load("cost", Some(KEY));
        let (whole, latest) = (file().unwrap(), account_latest_file().unwrap());
        let server = |id: u64, turn: u64| {
            let named = |at: u64| (id * 7919 + at * 104_729 + turn).wrapping_mul(0x9E37_79B9);
            Arc::new(Server {
                id: id.to_string(),
                name: format!("Server {:x}", named(0)),
                text_channels: (1..=67)
                    .map(|at| Channel {
                        id: (id * 1000 + at).to_string(),
                        name: format!("channel-{:x}", named(at)),
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            })
        };
        let mut now = Snapshot {
            status: Status::Online,
            servers: (1000..1300)
                .map(|id| MarkedServer::from(server(id, 0)))
                .collect(),
            ..Default::default()
        };
        let names = RwLock::new(Names::default());
        let meet = |people: std::ops::Range<u64>, turn: u64| {
            let mut names = names.write().unwrap();
            for id in people {
                let name = format!("Person {:x}", (id * 31 + turn).wrapping_mul(0x9E37_79B9));
                let user = json!({"id": (id + 1_000_000).to_string(), "global_name": name});
                names.learn_member(
                    "1000",
                    &json!({"user": user, "nick": name, "roles": ["30"]}),
                );
            }
        };
        meet(0..20_000, 0);
        let save = |base: &mut _, snapshot: &Snapshot| {
            let session = current_session();
            save_since(base, session, &hash("cost"), snapshot, &names, &[], None).unwrap();
        };
        let size = |file: &Path| std::fs::metadata(file).map_or(0, |kept| kept.len());

        let mut base = None;
        save(&mut base, &now);
        // About as much changed as goes in the second file.
        for (place, known) in now.servers.iter_mut().enumerate().take(120) {
            known.server = server(1000 + place as u64, 1);
        }
        meet(0..8_000, 1);
        save(&mut base, &now);
        let mut took = [Vec::new(), Vec::new()];
        for round in 0..ROUNDS * 2 {
            let started = std::time::Instant::now();
            let read = if round % 2 == 0 {
                one_after_another(&whole, &latest)
            } else {
                side_by_side(&whole, &latest)
            };
            took[round % 2].push(started.elapsed());
            assert_eq!(read.unwrap().snapshot.servers.len(), 300);
        }
        let [before, after] = took.map(|mut took| {
            took.sort();
            took[ROUNDS / 2]
        });
        eprintln!(
            "read an account of {} KiB and {} KiB changed since: before {before:?}, now {after:?}",
            size(&whole) / 1024,
            size(&latest) / 1024,
        );

        // Each saves in turn as a server and a few people change.
        for (what, windows) in [
            ("before, all three save", 3),
            ("now, the main one saves", 1),
        ] {
            let _ = std::fs::remove_file(&latest);
            let mut bases: Vec<_> = std::iter::repeat_with(|| None).take(windows).collect();
            save(&mut bases[0], &now);
            let (mut wrote, mut wholes) = (0, 0);
            let started = std::time::Instant::now();
            for turn in 2..2 + SAVES as u64 {
                now.servers[0].server = server(1000, turn);
                meet(0..20, turn);
                for base in &mut bases {
                    save(base, &now);
                    // A whole save takes the other file away.
                    let changed = size(&latest);
                    wholes += usize::from(changed == 0);
                    wrote += if changed == 0 { size(&whole) } else { changed };
                }
            }
            eprintln!(
                "{SAVES} saves with two chat windows, {what}: {wholes} whole, {} KiB, {:?}",
                wrote / 1024,
                started.elapsed()
            );
        }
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
        a_chat_window_leaves_the_account_to_the_main_one(&snapshot);
        both_files_read_at_once_as_one_after_the_other(&snapshot);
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

        // What the composers hold beside them, which one BACKCORD at a time
        // has.
        let hold = hold_unfinished().expect("nobody has it");
        assert!(hold_unfinished().is_none());
        // A window on another account has its own.
        let own = lock(&LOGIN).replace(hash("another account"));
        assert!(hold_unfinished().is_some());
        *lock(&LOGIN) = own;
        assert!(hold_unfinished().is_none());
        drop(hold);
        assert_eq!(read_unfinished::<Vec<String>>(), Some(Vec::new()));
        assert!(keep_unfinished(Some(&["Secret reply"])));
        assert_eq!(
            read_unfinished::<Vec<String>>(),
            Some(vec!["Secret reply".to_owned()])
        );
        let sealed = std::fs::read(unfinished_file().unwrap()).unwrap();
        assert!(!sealed.windows(6).any(|window| window == b"Secret"));
        assert!(keep_unfinished(None::<&Vec<String>>));
        assert!(!unfinished_file().unwrap().exists());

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
        assert_eq!(read_badge_farm::<Vec<String>>(), Some(None));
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
            read_badge_farm::<Vec<String>>(),
            Some(Some(vec!["ledger".to_owned()])),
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
        let ledger = read_badge_farm::<Vec<String>>().flatten();
        assert_eq!(ledger, Some(vec!["ledger".to_owned()]));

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
        what_is_kept_is_searched_and_changed();
        the_shelf_is_kept_until_it_is_empty();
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

        // A queue that can't be written, here for a folder in its place, is
        // written once it can be, and read as it's to be meanwhile.
        {
            let kept = scheduled_messages_file().unwrap();
            let block = || {
                std::fs::remove_file(&kept).ok();
                std::fs::create_dir_all(kept.join("in it")).unwrap();
            };
            block();
            assert!(!keep_scheduled_messages(Some(&["unsaved"])));
            write_waiting();
            assert!(scheduled_unkept(), "still waiting");
            let read = read_scheduled_messages::<Vec<String>>;
            assert_eq!(read(), Some(vec!["unsaved".to_owned()]));
            std::fs::remove_dir_all(&kept).unwrap();
            write_waiting();
            assert!(!scheduled_unkept());
            assert_eq!(
                scheduled_messages::<Vec<String>>(),
                Some(vec!["unsaved".to_owned()])
            );
            // Emptied, its file is deleted once it can be.
            block();
            assert!(!keep_scheduled_messages(None::<&Vec<String>>));
            assert_eq!(read(), Some(Vec::new()));
            std::fs::remove_dir_all(&kept).unwrap();
            write_waiting();
            assert!(!scheduled_unkept() && !kept.exists());
        }

        what_is_kept_soon_stays_its_logins();
        what_an_account_left_is_written_as_its_own();
        what_waits_for_the_key_is_kept_once_it_comes();
        a_late_key_leaves_another_backcords_lists_in_place();
        what_is_scheduled_before_the_queue_is_read_joins_it();
        no_message_goes_in_the_clear_as_the_key_comes();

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
}
