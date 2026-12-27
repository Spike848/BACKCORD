//! Whose files are whose: setting a login's aside, bringing them back and
//! deleting them.

use super::*;

/// Where the files of the logins switched away from wait, a folder each.
fn logins_folder() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-logins"))
}

/// The folder `login`'s files wait in while another is linked.
pub(super) fn set_aside_folder(login: &str) -> Option<PathBuf> {
    let short: String = login.chars().take(16).collect();
    (!short.is_empty()).then(|| logins_folder().map(|folder| folder.join(short)))?
}

/// The files that are one login's alone, beside the account's. Switch
/// Accounts sets them aside, a refreshed login relabels them and unlinking
/// deletes them, so a file left out of here is lost.
fn login_files() -> [Option<PathBuf>; 27] {
    [
        file(),
        account_latest_file(),
        favorite_gifs_file(),
        auto_delete_file(),
        drafts_file(),
        unfinished_file(),
        waiting_file(),
        message_log_file(),
        message_log_latest_file(),
        send_trail_file(),
        send_trail_latest_file(),
        alert_history_file(),
        alert_history_latest_file(),
        presence_lab_file(),
        presence_lab_latest_file(),
        mutual_scanner_file(),
        mutual_scanner_latest_file(),
        private_bookmarks_file(),
        bookmark_shelf_file(),
        birthdays_file(),
        to_do_file(),
        saved_seats_file(),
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
pub(super) fn swap_in(login: &str, key: &Key) {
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
pub(super) fn move_aside(file: &Path, owner: &str) -> bool {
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
pub(super) fn aside_of(file: &Path, login: &str) -> Option<PathBuf> {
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
pub(super) fn place_of(file: &Path, login: &str) -> PathBuf {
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

/// Discord refreshed the login to `token`: the files the one before kept
/// are this one's from now on. Only the login's hash at the start of each
/// is written, in place, since the new one is as long. It writes to disk,
/// so the async side calls it off its threads. Whether all of them are.
pub(crate) fn relogin(old: &str, token: &str) -> bool {
    let login = hash(token);
    // What waits to be written is the replaced login's.
    write_kept_soon(false);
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

/// Deletes what's kept for the login linked now, and for `token`'s, as when
/// logging out, with the pictures and the rest every login shares. What
/// other accounts left stays: their drafts, bookmarks and scheduled
/// messages are nowhere else.
pub fn forget(token: Option<&str>) {
    // A save going on takes its place before this or not at all, or it would
    // put the account back.
    let _swapping = lock(&SWAPPING);
    let ours: Vec<String> = current_login().into_iter().chain(token.map(hash)).collect();
    forget_kept_soon(&ours);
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
    let swapping = lock(&SWAPPING);
    unlinked();
    drop(swapping);
    wake_for_lost();
}

pub(super) fn delete_kept(file: &Path) {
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
pub(super) fn delete_unless_open(folder: &Path) -> std::io::Result<()> {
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
    // Nothing of its session is written once its files are aside, so this is
    // the last time for it.
    write_kept_soon(true);
    let swapping = lock(&SWAPPING);
    for file in login_files().into_iter().flatten() {
        if let Ok(owner) = sealed::owner(&file) {
            // One that can't move stays, still the login's.
            move_aside(&file, &owner);
        }
    }
    unlinked();
    drop(swapping);
    wake_for_lost();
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
    // What waits to be written of the earlier login is the new one's too.
    write_kept_soon(false);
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
pub(super) fn beside(file: &Path) -> Vec<PathBuf> {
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
pub(super) fn put_beside(from: &Path, file: &Path) -> Option<PathBuf> {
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
pub(super) fn take_back(login: &str) {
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
