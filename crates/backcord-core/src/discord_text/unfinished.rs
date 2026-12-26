//! What each Discord room's composer holds beside its draft, kept on disk
//! encrypted for the login (`backcord_discord::cache::keep_unfinished`): the
//! message it replies to, the edit under way and the files waiting to go. A
//! start finds them again as the room opens, and sends none of them.
//!
//! Of a file only its path, size and time are kept, never a copy: one moved,
//! changed or deleted by then isn't shown again. Of several BACKCORDs on one
//! folder and login, the one holding `discord-unfinished-<login>.lock` keeps
//! them, as with the messages waiting to be sent; another tries again.
//!
//! What a room had on disk is told to the core once, and nothing is written
//! over it before the core has said what the room holds with it ([`Load`]).

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};

use tokio::sync::mpsc::UnboundedSender;

use super::waiting::{stamp, unix_ms};
use crate::chat::{Event, Staged, Unfinished, UnfinishedEdit, UnfinishedReply};

/// How long changes rest before they're written, and the longest they wait
/// for it, as the drafts do.
const SAVE_AFTER: Duration = Duration::from_secs(1);
const SAVE_WITHIN: Duration = Duration::from_secs(5);

/// How often the first room opened asks for the lock again, and how many
/// times: a restart's old BACKCORD may still be closing.
const HOLD_AGAIN: Duration = Duration::from_millis(200);
const HOLD_TRIES: u32 = 10;

/// The most rooms kept; those changed longest ago go.
const ROOMS: usize = 50;
/// How long a room's are kept after they last changed, in milliseconds.
const KEPT_FOR: u64 = 30 * 24 * 60 * 60 * 1000;
/// The longest edit kept, in bytes; Discord takes far less.
const LONGEST_EDIT: usize = 64 * 1024;

/// What's on disk, by room.
type Rooms = HashMap<String, Kept>;

/// A file waiting in a composer: it stays where it is, and what's kept says
/// whether it's still the same.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct KeptFile {
    path: String,
    name: String,
    size: u64,
    /// When it last changed, in Unix milliseconds.
    modified: u64,
    #[serde(default)]
    spoiler: bool,
    #[serde(default)]
    description: String,
}

impl KeptFile {
    /// None for one that's gone or changed already, or that Encrypted
    /// Archives is still packing: it would come back in the clear. One
    /// `before` had keeps the time it was first noted with.
    fn of(file: &Staged, before: &[Self]) -> Option<Self> {
        if file.packing.is_some() {
            return None;
        }
        let path = file.path.to_str()?;
        let noted = before
            .iter()
            .find(|kept| kept.path == path && kept.size == file.size);
        let modified = match noted {
            Some(kept) => kept.modified,
            None => {
                let (size, modified) = stamp(&file.path)?;
                if size != file.size {
                    return None;
                }
                modified
            }
        };
        Some(Self {
            path: path.to_owned(),
            name: file.name.clone(),
            size: file.size,
            modified,
            spoiler: file.spoiler,
            description: file.description.clone(),
        })
    }

    /// The file, if it's still there and the same.
    fn staged(self) -> Option<Staged> {
        let path = PathBuf::from(self.path);
        if stamp(&path) != Some((self.size, self.modified)) {
            return None;
        }
        Some(Staged {
            name: self.name,
            spoiler: self.spoiler,
            description: self.description,
            ..Staged::read(path, u64::MAX).ok()?
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct KeptEdit {
    item: String,
    text: String,
    #[serde(default)]
    own_files: usize,
    #[serde(default)]
    removed: Vec<usize>,
    #[serde(default)]
    added: Vec<KeptFile>,
    #[serde(default)]
    silent: bool,
}

/// What a room's composer held, as it's kept on disk.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Kept {
    /// When it last changed, in Unix milliseconds.
    at: u64,
    #[serde(default)]
    reply: Option<UnfinishedReply>,
    #[serde(default)]
    files: Vec<KeptFile>,
    #[serde(default)]
    edit: Option<KeptEdit>,
}

impl Kept {
    /// `what` as it's kept, none when there's nothing to. `before` is what
    /// was kept of the room.
    fn of(what: &Unfinished, before: Option<&Self>, now: u64) -> Option<Self> {
        let files = |files: &[Staged], before: &[KeptFile]| -> Vec<KeptFile> {
            files
                .iter()
                .filter_map(|file| KeptFile::of(file, before))
                .collect()
        };
        let edit = what
            .edit
            .as_ref()
            .filter(|edit| edit.text.len() <= LONGEST_EDIT)
            .map(|edit| KeptEdit {
                item: edit.item.clone(),
                text: edit.text.clone(),
                own_files: edit.own_files,
                removed: edit.removed.clone(),
                added: files(
                    &edit.added,
                    before
                        .and_then(|kept| kept.edit.as_ref())
                        .map(|edit| edit.added.as_slice())
                        .unwrap_or_default(),
                ),
                silent: edit.silent,
            });
        let mut kept = Self {
            at: now,
            reply: what.reply.clone(),
            files: files(
                &what.files,
                before.map(|kept| kept.files.as_slice()).unwrap_or_default(),
            ),
            edit,
        };
        if kept.reply.is_none() && kept.files.is_empty() && kept.edit.is_none() {
            return None;
        }
        // Kept again as it was, it's no newer.
        if let Some(before) = before {
            let at = std::mem::replace(&mut kept.at, before.at);
            if kept != *before {
                kept.at = at;
            }
        }
        Some(kept)
    }

    /// What goes back in the composer, and whether a file of it is gone or
    /// changed.
    fn back(self) -> (Unfinished, bool) {
        let mut gone = false;
        let mut files = |kept: Vec<KeptFile>| -> Vec<Staged> {
            let count = kept.len();
            let there: Vec<Staged> = kept.into_iter().filter_map(KeptFile::staged).collect();
            gone |= there.len() < count;
            there
        };
        let what = Unfinished {
            reply: self.reply,
            files: files(self.files),
            edit: self.edit.map(|edit| UnfinishedEdit {
                item: edit.item,
                text: edit.text,
                own_files: edit.own_files,
                removed: edit.removed,
                added: files(edit.added),
                silent: edit.silent,
            }),
        };
        (what, gone)
    }
}

/// Drops what was kept too long ago, then the oldest over [`ROOMS`].
fn prune(rooms: &mut Rooms, now: u64) {
    rooms.retain(|_, kept| now.saturating_sub(kept.at) < KEPT_FOR);
    while rooms.len() > ROOMS {
        let oldest = rooms
            .iter()
            .min_by_key(|(_, kept)| kept.at)
            .map(|(room, _)| room.clone());
        let Some(oldest) = oldest else {
            return;
        };
        rooms.remove(&oldest);
    }
}

/// Puts what `changed` in what's kept. Whether that made a difference.
fn merge(rooms: &mut Rooms, changed: &HashMap<String, Unfinished>, now: u64) -> bool {
    let before = rooms.clone();
    for (room, what) in changed {
        let was = rooms.remove(room);
        if let Some(kept) = Kept::of(what, was.as_ref(), now) {
            rooms.insert(room.clone(), kept);
        }
    }
    prune(rooms, now);
    *rooms != before
}

/// Takes what was `written` out of `pending`, of which a write `tried` to:
/// how long until the next, none when nothing is left for one.
fn settle(
    pending: &mut HashMap<String, Unfinished>,
    tried: &HashMap<String, Unfinished>,
    written: &HashMap<String, Unfinished>,
) -> Option<Duration> {
    pending.retain(|room, what| written.get(room) != Some(&*what));
    if pending.is_empty() {
        None
    } else if pending
        .iter()
        .all(|(room, what)| tried.get(room) == Some(what))
    {
        Some(SAVE_WITHIN)
    } else {
        Some(Duration::ZERO)
    }
}

/// How far the core knows what's on disk of a room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Load {
    /// Asked for, not read yet.
    Asked,
    /// Told to the core, which hasn't said yet what the room holds with it.
    Told,
    /// What the core says is all the room holds.
    Done,
}

/// What of `room` is on disk and still to be told to the core, noted as
/// told. `changed` is what waits to be written of it: with nothing in it
/// the room was cleared, and what's on disk goes untold.
fn take_in(
    rooms: &Rooms,
    room: &str,
    loads: &mut HashMap<String, Load>,
    changed: Option<&Unfinished>,
) -> Option<Kept> {
    if matches!(loads.get(room), Some(Load::Told | Load::Done)) {
        return None;
    }
    let kept = rooms
        .get(room)
        .filter(|_| changed.is_none_or(|what| *what != Unfinished::default()));
    let load = if kept.is_some() {
        Load::Told
    } else {
        Load::Done
    };
    loads.insert(room.to_owned(), load);
    kept.cloned()
}

/// What stays of a room BACKCORD ends on before the core said what it holds
/// with what's on disk: what was chosen `since`, and what was `kept` beside.
fn beside(since: Kept, kept: Kept) -> Kept {
    let mut files = kept.files;
    for file in since.files {
        if files.iter().all(|other| other.path != file.path) {
            files.push(file);
        }
    }
    Kept {
        at: since.at,
        reply: since.reply.or(kept.reply),
        files,
        edit: since.edit.or(kept.edit),
    }
}

/// What a write made of what's on disk.
#[derive(Default)]
struct Put {
    /// Whether it's to be written.
    made: bool,
    /// What's in it of what changed; the rest waits.
    written: HashMap<String, Unfinished>,
    /// What the core is to be told first, by room.
    told: Vec<(String, Kept)>,
}

/// Puts what `changed` in what's kept, but for the rooms of which the core
/// doesn't know yet what's on disk: those wait, or as BACKCORD is `ending`
/// hold both.
fn put(
    rooms: &mut Rooms,
    changed: &HashMap<String, Unfinished>,
    loads: &mut HashMap<String, Load>,
    ending: bool,
    now: u64,
) -> Put {
    let before = rooms.clone();
    prune(rooms, now);
    let mut done = Put::default();
    let mut unknown = Vec::new();
    for (room, what) in changed {
        if ending {
            let known = loads.get(room) == Some(&Load::Done) || *what == Unfinished::default();
            if !known && let Some(kept) = rooms.get(room) {
                unknown.push((room.clone(), kept.clone()));
            }
        } else {
            if let Some(kept) = take_in(rooms, room, loads, Some(what)) {
                done.told.push((room.clone(), kept));
            }
            if loads.get(room) != Some(&Load::Done) {
                continue;
            }
        }
        done.written.insert(room.clone(), what.clone());
    }
    merge(rooms, &done.written, now);
    for (room, kept) in unknown {
        let both = match rooms.remove(&room) {
            Some(since) => beside(since, kept),
            None => kept,
        };
        rooms.insert(room, both);
    }
    prune(rooms, now);
    done.made = *rooms != before;
    done
}

#[derive(Default)]
struct Hold {
    /// The lock, held while this BACKCORD keeps them.
    lock: Option<std::fs::File>,
    /// The account left: the files are another's now.
    over: bool,
}

impl Hold {
    /// Whether they're this BACKCORD's to keep.
    fn take(&mut self) -> bool {
        if self.lock.is_none() && !self.over {
            self.lock = backcord_discord::cache::hold_unfinished();
        }
        self.lock.is_some()
    }

    /// What's on disk; none while it's another BACKCORD's or can't be read.
    fn read(&mut self) -> Option<Rooms> {
        self.take()
            .then(backcord_discord::cache::read_unfinished::<Rooms>)
            .flatten()
    }
}

#[derive(Default)]
struct Shared {
    /// What changed since it was last written, by room; nothing in one
    /// clears it.
    pending: Mutex<HashMap<String, Unfinished>>,
    /// Locked through a read or a write of the file, before `pending`.
    hold: Mutex<Hold>,
    /// How far each room's are read, locked after `pending`. One not here
    /// is asked for as it next opens, or read as it's next written.
    loads: Mutex<HashMap<String, Load>>,
    /// Where the core is told what was on disk.
    events: Mutex<Option<UnboundedSender<Event>>>,
    /// The lock was waited for once.
    waited: AtomicBool,
    /// When something last changed, so the write waits for it to rest.
    changed: Mutex<Option<Instant>>,
}

impl Shared {
    /// Writes what changed: how long until the next try, if any is due.
    fn write(&self, ending: bool) -> Option<Duration> {
        use backcord_discord::cache;
        let mut hold = lock(&self.hold);
        let changed = lock(&self.pending).clone();
        if changed.is_empty() {
            return None;
        }
        // Their key hasn't come: they wait for it.
        if cache::waits_for_key() && !(ending && cache::try_key()) {
            return settle(&mut lock(&self.pending), &changed, &HashMap::new());
        }
        if !cache::keeps_files() {
            // Without files to keep them in, there's nothing to try again.
            return settle(&mut lock(&self.pending), &changed, &changed);
        }
        let none = HashMap::new();
        let Some(mut rooms) = hold.read() else {
            return settle(&mut lock(&self.pending), &changed, &none);
        };
        // With nobody to tell, both are kept.
        let ending = ending || lock(&self.events).is_none();
        let now = unix_ms(SystemTime::now());
        let done = put(&mut rooms, &changed, &mut lock(&self.loads), ending, now);
        let kept = !done.made || cache::keep_unfinished((!rooms.is_empty()).then_some(&rooms));
        for (room, kept) in done.told {
            self.tell(room, kept);
        }
        let written = if kept { &done.written } else { &none };
        settle(&mut lock(&self.pending), &changed, written)
    }

    /// Writes what changed for the last time: what comes after is another
    /// account's.
    fn leave(&self) {
        self.write(true);
        let mut hold = lock(&self.hold);
        hold.over = true;
        hold.lock = None;
        lock(&self.pending).clear();
    }

    /// `room`'s couldn't be read now: it asks again as it next opens.
    fn unasked(&self, room: &str) {
        let mut loads = lock(&self.loads);
        if loads.get(room) == Some(&Load::Asked) {
            loads.remove(room);
        }
    }

    /// Says what `room`'s composer held as [`Event::Unfinished`].
    fn tell(&self, room: String, kept: Kept) {
        if let Some(events) = &*lock(&self.events) {
            let (what, gone) = kept.back();
            let _ = events.send(Event::Unfinished {
                room,
                what: Box::new(what),
                gone,
            });
        }
    }
}

/// Those with something to write, for [`flush`].
static OPEN: Mutex<Vec<Weak<Shared>>> = Mutex::new(Vec::new());

/// Writes what still waits to be, as BACKCORD ends without closing.
pub(super) fn flush() {
    let open: Vec<_> = lock(&OPEN).iter().filter_map(Weak::upgrade).collect();
    for shared in open {
        shared.write(true);
    }
}

/// Keeps what each room's composer holds beside its draft.
#[derive(Default)]
pub(super) struct Keeper(Arc<Shared>);

/// What changed in the last moment before BACKCORD closes, or the account
/// changes, is written then, and the lock let go of.
impl Drop for Keeper {
    fn drop(&mut self) {
        self.0.leave();
    }
}

impl Keeper {
    /// Keeps what `room`'s composer holds, written a moment after changes
    /// rest.
    pub(super) fn save(&self, room: String, what: Unfinished) {
        *lock(&self.0.changed) = Some(Instant::now());
        {
            let mut pending = lock(&self.0.pending);
            let first = pending.is_empty();
            // The core had what was on disk: this is all of the room's.
            if let Some(load) = lock(&self.0.loads).get_mut(&room)
                && *load == Load::Told
            {
                *load = Load::Done;
            }
            pending.insert(room, what);
            if !first {
                return;
            }
        }
        {
            let mut open = lock(&OPEN);
            open.retain(|other| other.strong_count() > 0);
            let ours = Arc::downgrade(&self.0);
            if !open.iter().any(|other| other.ptr_eq(&ours)) {
                open.push(ours);
            }
        }
        let shared = self.0.clone();
        tokio::spawn(async move {
            // Until none waits: `save` starts another only then.
            loop {
                let by = Instant::now() + SAVE_WITHIN;
                loop {
                    let since = lock(&shared.changed).map_or(SAVE_AFTER, |at| at.elapsed());
                    let left = by.saturating_duration_since(Instant::now());
                    let wait = SAVE_AFTER.saturating_sub(since).min(left);
                    if wait.is_zero() {
                        break;
                    }
                    tokio::time::sleep(wait).await;
                }
                let writer = shared.clone();
                match tokio::task::spawn_blocking(move || writer.write(false)).await {
                    Ok(None) => return,
                    Ok(Some(wait)) => tokio::time::sleep(wait).await,
                    Err(_) => tokio::time::sleep(SAVE_WITHIN).await,
                }
            }
        });
    }

    /// What reads `room`'s, the first time it opens; later the core has
    /// them.
    pub(super) fn first(&self, room: &str, events: &UnboundedSender<Event>) -> Option<Loader> {
        let mut loads = lock(&self.0.loads);
        if loads.contains_key(room) {
            return None;
        }
        loads.insert(room.to_owned(), Load::Asked);
        *lock(&self.0.events) = Some(events.clone());
        Some(Loader(self.0.clone()))
    }
}

pub(super) struct Loader(Arc<Shared>);

impl Loader {
    /// Says what `room`'s composer held as [`Event::Unfinished`], if
    /// anything. It reads the disk and may wait for the lock.
    pub(super) fn load(self, room: &str) {
        let shared = &*self.0;
        if !shared.waited.load(Ordering::Relaxed) {
            for _ in 0..HOLD_TRIES {
                {
                    let mut hold = lock(&shared.hold);
                    if hold.take() || hold.over || !backcord_discord::cache::keeps_files() {
                        break;
                    }
                }
                std::thread::sleep(HOLD_AGAIN);
            }
            shared.waited.store(true, Ordering::Relaxed);
        }
        let told = {
            let mut hold = lock(&shared.hold);
            let Some(mut rooms) = hold.read() else {
                shared.unasked(room);
                return;
            };
            prune(&mut rooms, unix_ms(SystemTime::now()));
            let pending = lock(&shared.pending);
            take_in(&rooms, room, &mut lock(&shared.loads), pending.get(room))
        };
        if let Some(kept) = told {
            shared.tell(room.to_owned(), kept);
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(item: &str) -> Unfinished {
        Unfinished {
            reply: Some(UnfinishedReply {
                item: item.into(),
                author: "Bob".into(),
                body: "Lunch?".into(),
                emoji: Vec::new(),
                ping: false,
            }),
            ..Unfinished::default()
        }
    }

    /// As the file has them, read again.
    fn again(rooms: &Rooms) -> Rooms {
        serde_json::from_slice(&serde_json::to_vec(rooms).unwrap()).unwrap()
    }

    #[test]
    fn a_reply_an_edit_and_files_come_back_as_they_were() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("cat.png");
        std::fs::write(&path, "a cat").unwrap();
        let cat = Staged {
            name: "tabby.png".into(),
            spoiler: true,
            description: "A cat".into(),
            ..Staged::read(path.clone(), 100).unwrap()
        };
        let what = Unfinished {
            files: vec![cat.clone()],
            edit: Some(UnfinishedEdit {
                item: "d:6".into(),
                text: "Half wri".into(),
                own_files: 2,
                removed: vec![1],
                added: vec![cat],
                silent: true,
            }),
            ..reply("d:5")
        };
        let mut rooms = Rooms::new();
        let changed = HashMap::from([("a".to_owned(), what.clone())]);
        assert!(merge(&mut rooms, &changed, 1000));
        let text = serde_json::to_string(&rooms).unwrap();
        assert!(!text.contains("a cat"), "a path, not a copy");
        let kept = again(&rooms).remove("a").unwrap();
        assert_eq!(kept.clone().back(), (what, false));
        // The same again is no write, and no newer.
        assert!(!merge(&mut rooms, &changed, 2000));
        assert_eq!(rooms["a"].at, 1000);

        // Changed since, it's neither shown nor taken for the one noted,
        // while the rest comes back.
        std::fs::write(&path, "another cat").unwrap();
        let (back, gone) = kept.clone().back();
        assert!(gone && back.files.is_empty() && back.reply.is_some());
        assert_eq!(back.edit.map(|edit| edit.added.len()), Some(0));
        std::fs::remove_file(&path).unwrap();
        assert!(kept.back().1);

        // Nothing left in the composer clears the room.
        let cleared = HashMap::from([("a".to_owned(), Unfinished::default())]);
        assert!(merge(&mut rooms, &cleared, 3000));
        assert!(rooms.is_empty());
    }

    #[test]
    fn a_file_changed_after_it_was_noted_keeps_its_first_time() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("notes.txt");
        std::fs::write(&path, "one").unwrap();
        let what = Unfinished {
            files: vec![Staged::read(path, 100).unwrap()],
            ..Unfinished::default()
        };
        let mut rooms = Rooms::new();
        merge(
            &mut rooms,
            &HashMap::from([("a".to_owned(), what.clone())]),
            1,
        );
        // As if noted before the file was written over with as many bytes.
        rooms.get_mut("a").unwrap().files[0].modified -= 5000;
        let more = Unfinished {
            files: what.files,
            ..reply("d:5")
        };
        merge(&mut rooms, &HashMap::from([("a".to_owned(), more)]), 2);
        let (back, gone) = rooms.remove("a").unwrap().back();
        assert!(gone && back.files.is_empty());
    }

    /// Encrypted Archives: brought back, the file would go in the clear.
    #[test]
    fn a_file_still_being_packed_isnt_kept() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("secret.txt");
        std::fs::write(&path, "secret").unwrap();
        let what = Unfinished {
            files: vec![Staged {
                packing: Some(1),
                ..Staged::read(path, 100).unwrap()
            }],
            ..Unfinished::default()
        };
        assert_eq!(Kept::of(&what, None, 1), None);
    }

    #[test]
    fn what_is_kept_is_bounded() {
        let mut rooms = Rooms::new();
        for at in 0..ROOMS as u64 + 5 {
            let room = HashMap::from([(at.to_string(), reply("d:5"))]);
            merge(&mut rooms, &room, at);
        }
        assert_eq!(rooms.len(), ROOMS);
        assert!(!rooms.contains_key("4") && rooms.contains_key("5"));
        prune(&mut rooms, KEPT_FOR + 10);
        assert!(!rooms.contains_key("10") && rooms.contains_key("11"));
        let long = Unfinished {
            edit: Some(UnfinishedEdit {
                item: "d:6".into(),
                text: "a".repeat(LONGEST_EDIT + 1),
                own_files: 0,
                removed: Vec::new(),
                added: Vec::new(),
                silent: false,
            }),
            ..Unfinished::default()
        };
        assert_eq!(Kept::of(&long, None, 1), None);
    }

    #[test]
    fn what_isnt_written_waits_for_the_next_try() {
        let none = HashMap::new();
        let changed = HashMap::from([("a".to_owned(), reply("d:5"))]);
        let mut pending = changed.clone();
        // The lock busy: it stays, for later.
        assert_eq!(settle(&mut pending, &changed, &none), Some(SAVE_WITHIN));
        assert_eq!(pending, changed);
        // Changed again while the write went: that's left.
        pending.insert("a".into(), reply("d:6"));
        assert_eq!(
            settle(&mut pending, &changed, &changed),
            Some(Duration::ZERO)
        );
        assert_eq!(settle(&mut pending.clone(), &pending, &pending), None);
        // One room written, the other held back until it's loaded.
        let mut pending = changed.clone();
        pending.insert("b".into(), reply("d:7"));
        let tried = pending.clone();
        assert_eq!(settle(&mut pending, &tried, &changed), Some(SAVE_WITHIN));
        assert!(!pending.contains_key("a") && pending.contains_key("b"));
    }

    /// `what` as it's on disk for each of `rooms`.
    fn on_disk(rooms: &[&str], what: &Unfinished) -> Rooms {
        let changed = rooms
            .iter()
            .map(|room| ((*room).to_owned(), what.clone()))
            .collect();
        let mut kept = Rooms::new();
        merge(&mut kept, &changed, 1);
        kept
    }

    fn replied(rooms: &Rooms, room: &str) -> Option<String> {
        let reply = rooms.get(room)?.reply.as_ref()?;
        Some(reply.item.clone())
    }

    /// A room asked for while another BACKCORD had the lock stayed asked for
    /// and never loaded: its next change wrote over what was on disk.
    #[test]
    fn a_room_that_couldnt_be_read_asks_again() {
        let keeper = Keeper::default();
        let (events, _told) = tokio::sync::mpsc::unbounded_channel();
        assert!(keeper.first("a", &events).is_some());
        assert!(keeper.first("a", &events).is_none(), "being read");
        keeper.0.unasked("a");
        assert!(keeper.first("a", &events).is_some());
        // One the core has by now stays so.
        lock(&keeper.0.loads).insert("a".into(), Load::Done);
        keeper.0.unasked("a");
        assert!(keeper.first("a", &events).is_none());
    }

    #[test]
    fn a_change_made_before_the_load_waits_for_it() {
        let mut rooms = on_disk(&["a", "b"], &reply("d:1"));
        let disk = rooms.clone();
        let mut loads =
            HashMap::from([("a".to_owned(), Load::Asked), ("b".to_owned(), Load::Asked)]);
        let changed = HashMap::from([
            ("a".to_owned(), reply("d:5")),
            // Cleared, what's on disk goes.
            ("b".to_owned(), Unfinished::default()),
            // Nothing on disk to wait for.
            ("c".to_owned(), reply("d:7")),
        ]);
        let done = put(&mut rooms, &changed, &mut loads, false, 2);
        assert!(done.made);
        let told: Vec<&str> = done.told.iter().map(|(room, _)| room.as_str()).collect();
        assert_eq!(told, ["a"]);
        assert!(!done.written.contains_key("a"));
        assert_eq!(rooms.get("a"), disk.get("a"), "not written over");
        assert!(!rooms.contains_key("b"));
        assert_eq!(replied(&rooms, "c").as_deref(), Some("d:7"));

        // Told once, by whichever came first, and held until the core
        // answers.
        assert_eq!(take_in(&rooms, "a", &mut loads, changed.get("a")), None);
        let again = put(&mut rooms, &changed, &mut loads, false, 3);
        assert!(again.told.is_empty() && !again.written.contains_key("a"));
        loads.insert("a".into(), Load::Done);
        assert!(put(&mut rooms, &changed, &mut loads, false, 4).made);
        assert_eq!(replied(&rooms, "a").as_deref(), Some("d:5"));
    }

    /// What the core says after it was told is all the room holds.
    #[tokio::test]
    async fn the_answer_to_what_was_told_ends_the_load() {
        let keeper = Keeper::default();
        lock(&keeper.0.loads).insert("a".into(), Load::Told);
        lock(&keeper.0.loads).insert("b".into(), Load::Asked);
        keeper.save("a".into(), reply("d:5"));
        keeper.save("b".into(), reply("d:5"));
        assert_eq!(lock(&keeper.0.loads).get("a"), Some(&Load::Done));
        assert_eq!(lock(&keeper.0.loads).get("b"), Some(&Load::Asked));
        // Nothing for the drop to write.
        lock(&keeper.0.pending).clear();
    }

    #[test]
    fn ending_before_the_load_keeps_both() {
        let folder = tempfile::tempdir().unwrap();
        let file = |name: &str| {
            let path = folder.path().join(name);
            std::fs::write(&path, name).unwrap();
            Staged::read(path, 100).unwrap()
        };
        let (old, new) = (file("old.txt"), file("new.txt"));
        let kept = Unfinished {
            files: vec![old.clone()],
            edit: Some(UnfinishedEdit {
                item: "d:6".into(),
                text: "Half wri".into(),
                own_files: 0,
                removed: Vec::new(),
                added: Vec::new(),
                silent: false,
            }),
            ..reply("d:1")
        };
        let mut rooms = on_disk(&["a"], &kept);
        let since = Unfinished {
            files: vec![new.clone(), old.clone()],
            ..reply("d:5")
        };
        let changed = HashMap::from([("a".to_owned(), since)]);
        let mut loads = HashMap::from([("a".to_owned(), Load::Asked)]);
        let done = put(&mut rooms, &changed, &mut loads, true, 2);
        assert!(done.made && done.told.is_empty());
        assert_eq!(done.written, changed);
        // The same again, as BACKCORD flushes and then closes, adds nothing.
        assert!(!put(&mut rooms, &changed, &mut loads, true, 2).made);
        let (back, gone) = rooms.remove("a").unwrap().back();
        assert!(!gone);
        assert_eq!(back.reply, reply("d:5").reply);
        assert_eq!(back.files, [old, new]);
        assert_eq!(back.edit, kept.edit);
    }
}
