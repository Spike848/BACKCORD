//! The account as BACKCORD last saw it: loading it, and saving what changed.

use super::*;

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

#[derive(Deserialize)]
pub(super) struct Saved {
    /// Which whole save it is, for [`Latest::base`]; 0 in one from before.
    #[serde(default)]
    pub(super) stamp: u64,
    pub(super) snapshot: Arc<Snapshot>,
    #[serde(default)]
    pub(super) names: SavedNames,
    #[serde(default)]
    pub(super) lists: Vec<Arc<MemberList>>,
    /// What the next IDENTIFY tells Discord BACKCORD has, saved with the
    /// servers whose versions it goes with; none in a cache from before.
    #[serde(default)]
    pub(super) state: Option<ClientState>,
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
    let Some(saved) = read_account() else {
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

/// The last whole save with what changed since. A start waits for this before
/// it shows anything.
pub(super) fn read_account() -> Option<Saved> {
    let (whole, latest) = (file()?, account_latest_file()?);
    // With only one of them there's nothing to read beside it.
    if [&whole, &latest].iter().all(|file| mine(file).is_file()) {
        side_by_side(&whole, &latest)
    } else {
        one_after_another(&whole, &latest)
    }
}

/// Reads both at once, on two threads: the second may take up to half as long
/// as the first, and neither needs the other before [`Saved::renewed`].
pub(super) fn side_by_side(whole: &Path, latest: &Path) -> Option<Saved> {
    let (saved, latest) = std::thread::scope(|threads| {
        let latest = threads.spawn(|| read_latest(latest));
        let saved = read_whole(whole);
        let latest = latest
            .join()
            .unwrap_or_else(|panicked| std::panic::resume_unwind(panicked));
        (saved, latest)
    });
    put_together(saved?, latest)
}

/// The same on this thread alone.
pub(super) fn one_after_another(whole: &Path, latest: &Path) -> Option<Saved> {
    let saved = read_whole(whole)?;
    put_together(saved, read_latest(latest))
}

fn read_whole(file: &Path) -> Option<Saved> {
    read_sealed(file, "the saved Discord account")
}

fn read_latest(file: &Path) -> Option<Latest> {
    read_sealed(file, "what changed of the Discord account")
}

fn put_together(saved: Saved, latest: Option<Latest>) -> Option<Saved> {
    Some(match latest {
        Some(latest) => saved.renewed(latest),
        None => saved,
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
/// In a chat window: the main window, which saves the account, ended or is on
/// another one, so this one's [`keep`] saves it.
pub(super) static MAIN_GONE: std::sync::LazyLock<watch::Sender<bool>> =
    std::sync::LazyLock::new(|| watch::Sender::new(false));
/// How many [`keep`] go on, and what tells when one ends.
static KEEPING: Mutex<usize> = Mutex::new(0);
static KEPT: std::sync::Condvar = std::sync::Condvar::new();
/// BACKCORD waited long enough for the last save, which stops.
pub(super) static GIVEN_UP: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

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
    if kept_soon_waits() {
        try_key();
    }
    write_waiting_as(true);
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

/// A chat window's main window ended, or is on another account now: the
/// account is this one's to save, unless that one just did.
pub fn main_window_ended() {
    MAIN_GONE.send_replace(true);
}

/// Waits until `told` says so: that BACKCORD closes, or that the main window
/// is gone.
async fn comes(told: &mut watch::Receiver<bool>) {
    told.wait_for(|told| *told).await.ok();
}

/// Whether some BACKCORD here saved this login's account a moment ago, as the
/// main window does on its way out.
fn saved_lately() -> bool {
    [file(), account_latest_file()]
        .into_iter()
        .flatten()
        .filter_map(|file| printed(&mine(&file)))
        .any(|(at, _)| at.elapsed().is_ok_and(|since| since < SAVE_DELAY))
}

/// Saves the account while connected, a while after it changes, and once
/// more as the service ends or BACKCORD closes. Each save asks the session
/// through `asks` for its [`ClientState`], a copy made only to be written and
/// dropped after; a session that ends leaves it in `last` instead. Without
/// one the account is saved without it, which only makes the next READY
/// whole.
///
/// A chat window leaves it to the main window, which has the same account from
/// Discord and lives longer: each that saved too had the others write the
/// whole account again at every save. It saves once the main window is gone
/// ([`main_window_ended`]) without having just saved.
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
    let mut after_main = crate::service::chat_window();
    if after_main {
        let mut gone = MAIN_GONE.subscribe();
        tokio::select! {
            // First: a chat window whose main one ended closes too.
            biased;
            () = comes(&mut gone) => {}
            _ = &mut last => return,
            () = comes(&mut closing) => return,
        }
    }
    while !ended {
        // What the session left, once it ended.
        let mut left = None;
        tokio::select! {
            biased;
            state = &mut last => {
                ended = true;
                left = state.ok();
            }
            () = comes(&mut closing) => ended = true,
            changed = snapshots.changed() => ended = changed.is_err(),
        }
        if !ended {
            tokio::select! {
                biased;
                state = &mut last => {
                    ended = true;
                    left = state.ok();
                }
                () = comes(&mut closing) => ended = true,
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
            // The main window's last save has all this one would write.
            let left_as_is = after_main && saved_lately();
            let saved = if left_as_is {
                Ok(())
            } else {
                save_since(
                    &mut since,
                    session,
                    &login,
                    &snapshot,
                    &names,
                    &lists,
                    state.as_ref(),
                )
            };
            let size = file()
                .and_then(|file| std::fs::metadata(file).ok())
                .map_or(0, |kept| kept.len());
            (saved, size, since, left_as_is)
        })
        .await;
        if let Ok((saved, size, since, left_as_is)) = written {
            base = since;
            after_main = left_as_is;
            delay = save_delay(size);
            if let Err(error) = saved {
                tracing::warn!(%error, "could not save the Discord account");
            }
        }
    }
}

/// The last whole save of the account, as [`keep`] knows it: what's still the
/// same as then isn't written again.
pub(super) struct Base {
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
pub(super) fn printed(file: &Path) -> Option<(std::time::SystemTime, u64)> {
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
pub(super) fn save_since(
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_account_is_saved_less_often() {
        assert_eq!(save_delay(0), SAVE_DELAY);
        assert_eq!(save_delay(1 << 20), SAVE_DELAY);
        assert_eq!(save_delay(3 << 20), SAVE_DELAY * 3);
        assert_eq!(save_delay(500 << 20), LONGEST_SAVE_DELAY);
    }
}
