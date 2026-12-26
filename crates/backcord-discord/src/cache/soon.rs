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
}

type Tell = Box<dyn Fn(NotKept) + Send>;

static TELL: Mutex<Option<Tell>> = Mutex::new(None);

/// Has `tell` hear, from whichever thread wrote it, of each change that
/// couldn't be kept, once: it's tried again until it is.
pub fn on_not_kept(tell: impl Fn(NotKept) + Send + 'static) {
    *lock(&TELL) = Some(Box::new(tell));
}

pub(super) fn tell_not_kept(what: NotKept) {
    if let Some(tell) = &*lock(&TELL) {
        tell(what);
    }
}

type Change<T> = Arc<dyn Fn(&mut T) + Send + Sync>;

/// A change to a file, and whose it is.
#[derive(Clone)]
struct Waiting<T> {
    number: u64,
    file: PathBuf,
    owner: Owner,
    key: Key,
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
    ) -> Self {
        Self {
            what,
            empty,
            beside_unread,
            waiting: Mutex::new(Vec::new()),
            writing: Mutex::new(()),
        }
    }

    /// Has `file` changed soon, for the login linked now. Made twice,
    /// `change` must do what it does once: who reads makes it too. False
    /// without a login whose files are kept.
    pub(super) fn change(
        &self,
        file: PathBuf,
        change: impl Fn(&mut T) + Send + Sync + 'static,
    ) -> bool {
        static NUMBERS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let Some((owner, key)) = keeping() else {
            return false;
        };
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
        let changes: Vec<Change<T>> = lock(&self.waiting)
            .iter()
            .filter(|waiting| waiting.file == file && waiting.owner.linked())
            .map(|waiting| waiting.change.clone())
            .collect();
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

    fn waits(&self) -> bool {
        !lock(&self.waiting).is_empty()
    }

    /// Writes the changes that wait, a file's all at once. Those that can't
    /// be written stay for the next try.
    pub(super) fn write(&self) {
        let _writing = lock(&self.writing);
        let mut left = lock(&self.waiting).clone();
        while let Some(first) = left.first() {
            let (file, session) = (first.file.clone(), first.owner.session);
            let (together, others): (Vec<_>, Vec<_>) = left
                .into_iter()
                .partition(|waiting| waiting.file == file && waiting.owner.session == session);
            left = others;
            // Of one session, refreshed since or not: the last has its login.
            let Some(last) = together.last() else {
                return;
            };
            let written = self.change_now(&file, &last.owner, &last.key, |kept| {
                for waiting in &together {
                    (waiting.change)(kept);
                }
            });
            let among =
                |waiting: &Waiting<T>| together.iter().any(|one| one.number == waiting.number);
            let Err(error) = written else {
                lock(&self.waiting).retain(|waiting| !among(waiting));
                continue;
            };
            tracing::warn!(%error, "could not keep {} yet", self.what);
            let mut news = false;
            for waiting in lock(&self.waiting).iter_mut().filter(|one| among(one)) {
                news |= !std::mem::replace(&mut waiting.told, true);
            }
            if news {
                tell_not_kept(NotKept::Bookmarks);
            }
        }
    }

    /// Changes what `owner` keeps in `file`, wherever its files are by now:
    /// read, changed and kept again, encrypted with `key`, with no other
    /// BACKCORD on this folder doing so in between. What it is then.
    pub(super) fn change_now(
        &self,
        file: &Path,
        owner: &Owner,
        key: &Key,
        change: impl FnOnce(&mut T),
    ) -> anyhow::Result<T> {
        // Logged out of since: nothing of it is kept.
        if owner.session < FORGOTTEN.load(std::sync::atomic::Ordering::Relaxed) {
            return Ok(T::default());
        }
        // Until this returns; without the lock, it's changed all the same.
        let _held = hold_file(&file.with_extension("lock"), SOON_WAIT);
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
        keep_for(file, &kept, (self.empty)(&kept), key, owner)?;
        Ok(kept)
    }
}

/// Whether something kept soon isn't on disk yet.
pub(super) fn kept_soon_waits() -> bool {
    scheduled_unkept() || SHELF.waits() || PRIVATE.waits()
}

/// Writes what's kept soon now, on this thread. Before a login's files go
/// aside or are another's, which would leave a change nowhere to go.
pub(super) fn write_kept_soon() {
    keep_unkept_scheduled();
    SHELF.write();
    PRIVATE.write();
}
