//! What the window's thread changes of one login's files and the thread of
//! one's own files writes ([`wake_keeper`]): a disk busy with another
//! program's writes, or asleep, holds the window up no more. Each change is
//! of the login and the key it was made with, however late it's written; it's
//! there for who reads before it's on disk, is tried again when it couldn't
//! be written, and BACKCORD's end writes it first.

use super::*;

/// What couldn't be kept yet, for the window to say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotKept {
    /// The scheduled messages.
    Scheduled,
    /// That none is left: their file couldn't be deleted.
    Unscheduled,
    /// The bookmarks this computer alone keeps, their folders or Pin for Me.
    Bookmarks,
    /// The birthdays written.
    Birthdays,
    /// The saved searches, or the inbox's To do.
    ToDo,
    /// The places saved with Move People.
    Seats,
    /// Nothing the person writes, as the credential store gives no key: it
    /// waits in memory ([`waits_for_key`]).
    NoKey,
    /// Any of these, of a login signed out of before they were written: they
    /// aren't tried again.
    Lost,
}

type Tell = Box<dyn Fn(NotKept) + Send>;

static TELL: Mutex<Option<Tell>> = Mutex::new(None);

/// Has `tell` hear, from whichever thread wrote it, of each change that
/// couldn't be kept, once: it's tried again until it is.
pub fn on_not_kept(tell: impl Fn(NotKept) + Send + 'static) {
    *lock(&TELL) = Some(Box::new(tell));
}

/// Tells the window; whether one hears.
pub(super) fn tell_not_kept(what: NotKept) -> bool {
    let tell = lock(&TELL);
    if let Some(tell) = &*tell {
        tell(what);
    }
    tell.is_some()
}

pub(super) type Change<T> = Arc<dyn Fn(&mut T) + Send + Sync>;

/// A change to a file, and whose it is.
#[derive(Clone)]
struct Waiting<T> {
    number: u64,
    file: PathBuf,
    owner: Owner,
    /// None while it hasn't come: it's written once it has.
    key: Option<Key>,
    change: Change<T>,
    /// The window heard that it couldn't be kept.
    told: bool,
}

/// One of a login's files, a `T`, changed rather than written whole: another
/// BACKCORD on this folder may have changed it too.
pub(super) struct Soon<T> {
    /// What's said of it in the log.
    what: &'static str,
    /// Whether there's nothing to keep, and the file goes.
    empty: fn(&T) -> bool,
    /// One the system wouldn't read goes beside what's written, to go back in
    /// at the next start ([`take_back`]), rather than hold the change up.
    beside_unread: bool,
    /// What the window hears when it can't be written.
    unkept: NotKept,
    waiting: Mutex<Vec<Waiting<T>>>,
    /// Held by the one writing, so an older change never lands last. Taken
    /// before [`SWAPPING`].
    pub(super) writing: Mutex<()>,
}

/// How long a change waits for another BACKCORD that's changing the file.
const SOON_WAIT: Duration = Duration::from_secs(1);

impl<T: Clone + Default + Serialize + DeserializeOwned> Soon<T> {
    pub(super) const fn new(
        what: &'static str,
        empty: fn(&T) -> bool,
        beside_unread: bool,
        unkept: NotKept,
    ) -> Self {
        Self {
            what,
            empty,
            beside_unread,
            unkept,
            waiting: Mutex::new(Vec::new()),
            writing: Mutex::new(()),
        }
    }

    /// Has `file` changed soon, for the login linked now. Made twice,
    /// `change` must do what it does once: who reads makes it too. False
    /// without a login; while its files have no key, it waits for it.
    pub(super) fn change(
        &self,
        file: PathBuf,
        change: impl Fn(&mut T) + Send + Sync + 'static,
    ) -> bool {
        static NUMBERS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let Some(owner) = Owner::now() else {
            return false;
        };
        let key = current_key();
        lock(&self.waiting).push(Waiting {
            number: NUMBERS.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            file,
            owner,
            key,
            change: Arc::new(change),
            told: false,
        });
        wake_keeper();
        true
    }

    /// What `file` holds for this login, with the changes not on disk yet;
    /// none when there may be some that can't be read now.
    pub(super) fn read(&self, file: &Path) -> Option<T> {
        // Before the file is: one written in between is made twice, not lost.
        let changes = self.changes_to(file);
        let read = read_sealed(file, self.what);
        let place = mine(file);
        if unread(&place) || (read.is_none() && place.exists()) {
            return None;
        }
        let mut kept = read.unwrap_or_default();
        for change in changes {
            change(&mut kept);
        }
        Some(kept)
    }

    /// The changes to `file` for this login not on disk yet, in order.
    pub(super) fn changes_to(&self, file: &Path) -> Vec<Change<T>> {
        lock(&self.waiting)
            .iter()
            .filter(|waiting| waiting.file == file && waiting.owner.linked())
            .map(|waiting| waiting.change.clone())
            .collect()
    }

    pub(super) fn waits(&self) -> bool {
        !lock(&self.waiting).is_empty()
    }

    /// Takes back the changes that wait but those of who's `kept`.
    pub(super) fn forget(&self, kept: impl Fn(&Owner) -> bool) {
        lock(&self.waiting).retain(|waiting| kept(&waiting.owner));
    }

    /// Writes the changes that wait, a file's all at once. Those that can't
    /// be written stay for the next try, unless it's the `last`
    /// ([`Self::change_now`]).
    pub(super) fn write(&self, last: bool) {
        let _writing = lock(&self.writing);
        let mut left = lock(&self.waiting).clone();
        while let Some(first) = left.first() {
            let (file, session) = (first.file.clone(), first.owner.session);
            let (together, others): (Vec<_>, Vec<_>) = left
                .into_iter()
                .partition(|waiting| waiting.file == file && waiting.owner.session == session);
            left = others;
            // Of one session, refreshed since or not: the last has its login.
            let Some(latest) = together.last() else {
                return;
            };
            // Every login's files have this computer's one key.
            let written = match latest.key.or_else(current_key) {
                Some(key) => self.change_now(&file, &latest.owner, &key, last, |kept| {
                    for waiting in &together {
                        (waiting.change)(kept);
                    }
                }),
                None if latest.owner.forgotten() => Ok(None),
                None => continue,
            };
            let among =
                |waiting: &Waiting<T>| together.iter().any(|one| one.number == waiting.number);
            let error = match written {
                Ok(kept) => {
                    let mut waiting = lock(&self.waiting);
                    let before = waiting.len();
                    waiting.retain(|waiting| !among(waiting));
                    // Those [`forget_kept_soon`] took meanwhile are no loss.
                    let took = waiting.len() < before;
                    drop(waiting);
                    if kept.is_none() && took {
                        lost(self.what);
                    }
                    continue;
                }
                Err(error) => error,
            };
            tracing::warn!(%error, "could not keep {} yet", self.what);
            // Another BACKCORD is changing it: over in a moment, and nothing
            // the window could ask for.
            if error.is::<std::fs::TryLockError>() {
                continue;
            }
            let mut news = false;
            for waiting in lock(&self.waiting).iter_mut().filter(|one| among(one)) {
                news |= !std::mem::replace(&mut waiting.told, true);
            }
            if news {
                tell_not_kept(self.unkept);
            }
        }
    }

    /// Changes what `owner` keeps in `file`, wherever its files are by now:
    /// read, changed and kept again, encrypted with `key`, with no other
    /// BACKCORD on this folder doing so in between: while one does, it's for
    /// the next try, unless this is the `last`. What it is then; none when
    /// the login was signed out of, whose files are no longer written.
    pub(super) fn change_now(
        &self,
        file: &Path,
        owner: &Owner,
        key: &Key,
        last: bool,
        change: impl FnOnce(&mut T),
    ) -> anyhow::Result<Option<T>> {
        if owner.forgotten() {
            return Ok(None);
        }
        // Until this returns. A folder that can't be locked is written all
        // the same.
        let held = hold_file(&file.with_extension("lock"), SOON_WAIT);
        if !last && matches!(held, Err(std::fs::TryLockError::WouldBlock)) {
            return Err(std::fs::TryLockError::WouldBlock.into());
        }
        let (read, place, login) = read_for(file, self.what, owner, key);
        if unread(&place) {
            if !self.beside_unread {
                anyhow::bail!("the one kept couldn't be read, so it stays");
            }
        } else if read.is_none() && place.exists() {
            if sealed::owner(&place).is_ok_and(|whose| whose != login) {
                anyhow::bail!("its login is being refreshed or switched");
            }
            // One that doesn't decrypt is kept under another name, not
            // written over.
            if !set_damaged_aside(&place) {
                anyhow::bail!("the one kept is damaged, and couldn't be set aside");
            }
        }
        let mut kept = read.unwrap_or_default();
        change(&mut kept);
        let written = keep_for(file, &kept, (self.empty)(&kept), key, owner)?;
        Ok(written.then_some(kept))
    }
}

/// Whether something kept soon isn't on disk yet.
pub(super) fn kept_soon_waits() -> bool {
    scheduled_unkept()
        || SHELF.waits()
        || BIRTHDAYS.waits()
        || PRIVATE.waits()
        || TO_DO.waits()
        || SEATS.waits()
}

/// Writes what's kept soon now, on this thread. Before a login's files go
/// aside or are another's, which would leave a change nowhere to go. The
/// `last` time there is, another BACKCORD changing a file is waited for no
/// longer than a moment.
pub(super) fn write_kept_soon(last: bool) {
    keep_unkept_scheduled(last);
    SHELF.write(last);
    BIRTHDAYS.write(last);
    PRIVATE.write(last);
    TO_DO.write(last);
    SEATS.write(last);
}

/// Says that a change to `what` was dropped, its login signed out of.
pub(super) fn lost(what: &str) {
    tracing::warn!("signed out before {what} were written: their last changes are lost");
    tell_not_kept(NotKept::Lost);
}

/// Has what waits of a login just signed out of said to be lost, soon.
pub(super) fn wake_for_lost() {
    if kept_soon_waits() {
        wake_keeper();
    }
}

/// Takes back what waits of the login linked now and of those `ours`, whose
/// files are being deleted as asked: there's nothing to say of it.
pub(super) fn forget_kept_soon(ours: &[String]) {
    let kept = |owner: &Owner| !owner.linked() && !ours.contains(&owner.login);
    SHELF.forget(kept);
    BIRTHDAYS.forget(kept);
    PRIVATE.forget(kept);
    TO_DO.forget(kept);
    SEATS.forget(kept);
    forget_scheduled(kept);
}
