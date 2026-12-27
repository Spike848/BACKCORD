//! What Voice Stats and Message Statistics count, each login's in a file of
//! its own, sealed as the others are. Before, every account of this folder
//! was counted together, in `voice-stats.json` and `message-stats.json`:
//! what those hold goes whole to the first account signed in that finds
//! them. A small file beside each says which (`voice-stats.json.account`),
//! written before anything is copied, so a crash midway leaves it to the same
//! account, and no other ever reads it. The old file stays as it was, for an
//! older BACKCORD opened on this folder.

use std::{
    io::Write as _,
    path::{Path, PathBuf},
    time::Duration,
};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

use super::{
    FilesOf, Owner, beside, commit, current_key, current_login, delete_kept, delete_mine, file,
    hold_file, keep_for, keeps_files, mine, read_for, read_sealed, seal_beside, sealed,
    set_damaged_aside, unread, write_lasting,
};
use crate::kept_file;

/// How long changing the counts waits for another BACKCORD that is.
const WAIT: Duration = Duration::from_secs(1);

/// Whose counts they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Counts {
    Voice,
    Messages,
}

/// The login and account counted for, noted as counting begins: what's
/// counted is theirs however late it's written.
#[derive(Clone, Debug)]
pub struct CountsOf {
    owner: Owner,
    account: String,
}

impl CountsOf {
    /// The account `me`, whose login's files are in place; none while they
    /// aren't kept.
    pub fn now(me: &str) -> Option<Self> {
        if me.is_empty() || !keeps_files() {
            return None;
        }
        Some(Self {
            owner: Owner::now()?,
            account: me.to_owned(),
        })
    }

    /// The account's id.
    pub fn account(&self) -> &str {
        &self.account
    }

    /// Its login's files, for what's written after it's left. Every login's
    /// have this computer's one key.
    pub fn files(&self) -> Option<FilesOf> {
        Some(FilesOf {
            owner: self.owner.clone(),
            key: current_key()?,
        })
    }

    /// Whether its login's files are still those in place.
    pub fn here(&self) -> bool {
        self.owner.here()
    }
}

/// All an account's counts, as [`Counts::add`] leaves them.
#[derive(Debug)]
pub struct Added<T> {
    pub all: T,
    /// Whether they're on disk with what was added.
    pub kept: bool,
}

/// What the file holds.
#[derive(Default, Serialize, Deserialize)]
struct Kept {
    /// What was counted before each account had its own is in it.
    #[serde(default)]
    before: bool,
    #[serde(default)]
    counts: Value,
}

/// Which account the counts from before went to.
#[derive(Serialize, Deserialize)]
struct Taken {
    account: String,
    /// They're in that account's own file.
    #[serde(default)]
    done: bool,
}

/// What an account may do with the counts from before.
enum Before {
    /// They're another's, or can't be told whose now.
    Closed,
    /// They're in this account's own counts already.
    Done,
    /// They're this account's, to copy; or nobody's yet.
    Open { ours: bool },
}

impl Counts {
    fn name(self) -> &'static str {
        match self {
            Self::Voice => "voice-stats.json",
            Self::Messages => "message-stats.json",
        }
    }

    fn what(self) -> &'static str {
        match self {
            Self::Voice => "Voice Stats",
            Self::Messages => "Message Statistics",
        }
    }

    /// One of the login's files.
    pub(super) fn file(self) -> Option<PathBuf> {
        Some(file()?.with_file_name(format!("discord-{}", self.name())))
    }

    /// Whether `path` is one of these files.
    pub(super) fn are_in(path: &Path) -> bool {
        [Self::Voice, Self::Messages]
            .into_iter()
            .any(|counts| counts.file().as_deref() == Some(path))
    }

    /// Where every account was counted together.
    fn before_file(self) -> Option<PathBuf> {
        Some(file()?.with_file_name(self.name()))
    }

    /// Says whose those are.
    fn taken_file(self) -> Option<PathBuf> {
        Some(file()?.with_file_name(format!("{}.account", self.name())))
    }

    /// Whose the counts from before are, for `account`.
    fn before(self, account: &str) -> Before {
        let Some(bytes) = self.taken_file().map(|file| kept_file::bytes(&file)) else {
            return Before::Closed;
        };
        match bytes {
            Ok(None) => Before::Open { ours: false },
            Ok(Some(bytes)) => match serde_json::from_slice::<Taken>(&bytes) {
                Ok(taken) if taken.account != account => Before::Closed,
                Ok(taken) if taken.done => Before::Done,
                Ok(_) => Before::Open { ours: true },
                // Somebody's, and nobody knows whose.
                Err(_) => Before::Closed,
            },
            Err(_) => Before::Closed,
        }
    }

    /// Notes that the counts from before are `account`'s; whether it did.
    fn take(self, account: &str, done: bool) -> bool {
        let taken = Taken {
            account: account.to_owned(),
            done,
        };
        let Some(file) = self.taken_file() else {
            return false;
        };
        let written = write_lasting(&file, true, |writer| {
            writer.write_all(&serde_json::to_vec(&taken)?)?;
            Ok(())
        });
        if let Err(error) = &written {
            let what = self.what();
            tracing::warn!(%error, "could not note whose {what}' earlier counts are");
        }
        written.is_ok()
    }

    /// The counts from before; none without them, or while they can't be
    /// read. Their file is only read.
    fn counted_before<T: Serialize + DeserializeOwned>(self) -> Option<Value> {
        let bytes = kept_file::bytes(&self.before_file()?).ok()??;
        let read = serde_json::from_slice::<T>(&bytes).and_then(serde_json::to_value);
        if let Err(error) = &read {
            let what = self.what();
            tracing::warn!(%error, "{what}' earlier counts don't read; they stay as they are");
        }
        read.ok()
    }

    /// Adds `counted` to what's kept for `whose`, on disk, with no other
    /// BACKCORD on this folder doing so in between, and the counts from before
    /// if they're its to take; all of it. None when what's kept can't be read
    /// now, or isn't in place any more: nothing is written then, but at the
    /// `last` chance, when one that can't be read goes beside, to be added at
    /// the next start. It reads and writes the disk, so callers do it off the
    /// window's thread.
    pub fn add<T: Serialize + DeserializeOwned + Default>(
        self,
        whose: &CountsOf,
        counted: Option<&T>,
        last: bool,
    ) -> Option<Added<T>> {
        let file = self.file().filter(|_| keeps_files())?;
        // Until this returns; without the lock, they're added all the same.
        let _held = hold_file(&file.with_extension("lock"), WAIT);
        let read: Option<Kept> = read_sealed(&file, self.what());
        let place = mine(&file);
        // Switched to another account meanwhile: what was read may be its.
        if !whose.here() {
            return None;
        }
        let waits = unread(&place);
        if waits && !last {
            return None;
        }
        // One that doesn't decrypt is kept under another name, not written
        // over.
        if read.is_none() && !waits && place.exists() && !set_damaged_aside(&place) {
            return None;
        }
        let mut kept = read.unwrap_or_default();
        let mut changed = counted.is_some();
        // While its own can't be read, nobody knows whether they're in it.
        let before = if waits {
            Before::Closed
        } else {
            self.before(&whose.account)
        };
        if let Before::Open { ours } = before
            && !kept.before
            && let Some(before) = self.counted_before::<T>()
            && (ours || self.take(&whose.account, false))
        {
            kept.counts = added(before, kept.counts);
            kept.before = true;
            changed = true;
        }
        if let Some(counted) = counted.and_then(|counted| serde_json::to_value(counted).ok()) {
            kept.counts = added(kept.counts, counted);
        }
        let mut on_disk = true;
        if changed {
            let key = current_key()?;
            let written = seal_beside(&file, &kept, &key, &whose.owner.login)
                .and_then(|written| commit(&written, &file, &whose.owner));
            if let Err(error) = &written {
                let what = self.what();
                tracing::warn!(%error, "could not keep {what}");
            }
            on_disk = written.is_ok();
        }
        // Only now that they're in the account's own file.
        if on_disk && kept.before && matches!(before, Before::Open { .. }) {
            self.take(&whose.account, true);
        }
        let all = match kept.counts {
            Value::Null => T::default(),
            counts => serde_json::from_value(counts).unwrap_or_default(),
        };
        Some(Added { all, kept: on_disk })
    }

    /// Adds `counted` to what the login `of` keeps, left meanwhile or not,
    /// wherever its files are by now; whether it's done. One that can't be
    /// read goes beside, to be added at the next start: there's no other
    /// chance. The counts from before stay for the next sign-in. It reads and
    /// writes the disk, as [`Self::add`] does.
    pub fn add_left<T: Serialize>(self, of: &FilesOf, counted: &T) -> bool {
        let Some(file) = self.file() else {
            return false;
        };
        let _held = hold_file(&file.with_extension("lock"), WAIT);
        let (read, place, login) = read_for::<Kept>(&file, self.what(), &of.owner, &of.key);
        if read.is_none() && !unread(&place) && place.exists() {
            let anothers = sealed::owner(&place).is_ok_and(|whose| whose != login);
            if anothers || !set_damaged_aside(&place) {
                return false;
            }
        }
        let mut kept = read.unwrap_or_default();
        let Ok(counted) = serde_json::to_value(counted) else {
            return false;
        };
        kept.counts = added(kept.counts, counted);
        match keep_for(&file, &kept, false, &of.key, &of.owner) {
            Ok(_) => true,
            Err(error) => {
                let what = self.what();
                tracing::warn!(%error, "could not keep {what} of the account left");
                false
            }
        }
    }

    /// Forgets all `whose` counts because the person asked to, those from
    /// before too when they're its own; another account's stay.
    pub fn forget(self, whose: &CountsOf) {
        let (Some(file), Some(before)) = (self.file(), self.before_file()) else {
            return;
        };
        if !keeps_files() || !whose.here() {
            return;
        }
        let _held = hold_file(&file.with_extension("lock"), WAIT);
        // Noted first, so what may be left of them never comes back.
        let ours = match self.before(&whose.account) {
            Before::Closed => false,
            Before::Done => true,
            Before::Open { .. } => before.exists() && self.take(&whose.account, true),
        };
        let what = self.what();
        if ours && let Err(error) = kept_file::forget(&before) {
            tracing::warn!(%error, "could not delete {what}' earlier counts");
        }
        if let Err(error) = delete_mine(&file) {
            tracing::warn!(%error, "could not delete {what}");
        }
        let login = current_login();
        for waiting in beside(&file) {
            if sealed::owner(&waiting).is_ok_and(|owner| Some(owner) == login) {
                delete_kept(&waiting);
            }
        }
    }
}

/// `newer` counts added to `older` ones: numbers are summed, and of anything
/// else, as a name, the newer stays.
pub fn joined<T: Serialize + DeserializeOwned>(older: T, newer: T) -> T {
    let (Ok(before), Ok(since)) = (serde_json::to_value(&older), serde_json::to_value(&newer))
    else {
        return newer;
    };
    serde_json::from_value(added(before, since)).unwrap_or(newer)
}

/// [`joined`], as JSON.
pub(super) fn added(older: Value, newer: Value) -> Value {
    match (older, newer) {
        (Value::Object(mut older), Value::Object(newer)) => {
            for (key, value) in newer {
                let before = older.remove(&key).unwrap_or_default();
                older.insert(key, added(before, value));
            }
            Value::Object(older)
        }
        (older, Value::Null) => older,
        (Value::Bool(older), Value::Bool(newer)) => (older || newer).into(),
        (older, newer) => match (older.as_u64(), newer.as_u64()) {
            (Some(older), Some(newer)) => older.saturating_add(newer).into(),
            _ => newer,
        },
    }
}

/// What a login counts is its alone, and what was counted before each had
/// its own goes whole to the first account that finds it. Part of the one
/// test of the cache, since the files' place is the process's.
#[cfg(test)]
pub(super) fn each_accounts_counts_are_its_own(directory: &Path, key: super::Key) {
    use std::collections::BTreeMap;

    use super::{adopt, hash, load};

    type Days = BTreeMap<String, u32>;
    let days = |all: &[(&str, u32)]| -> Days {
        all.iter()
            .map(|(day, sent)| ((*day).to_owned(), *sent))
            .collect()
    };
    let which = Counts::Messages;
    let before = directory.join("message-stats.json");
    let old = br#"{"2026-12-01":5,"2026-12-02":1}"#;
    std::fs::write(&before, old).unwrap();
    let sign_in = |login: &str, me: &str| {
        load(login, Some(key));
        CountsOf::now(me).unwrap()
    };
    let read = |whose: &CountsOf| which.add::<Days>(whose, None, false).unwrap().all;

    // The history, whole, with what was counted since.
    let one = sign_in("counts one", "1");
    let added = which
        .add(&one, Some(&days(&[("2026-12-02", 2)])), false)
        .unwrap();
    let all = days(&[("2026-12-01", 5), ("2026-12-02", 3)]);
    assert!(added.kept);
    assert_eq!(added.all, all);
    assert_eq!(read(&one), all, "once");
    assert_eq!(std::fs::read(&before).unwrap(), old, "an older BACKCORD's");

    // Another account sees none of it; its own come back with each.
    let two = sign_in("counts two", "2");
    assert_eq!(read(&two), Days::new());
    assert!(
        which.add(&one, Some(&all), true).is_none(),
        "one's, late, don't go in two's"
    );
    which.add(&two, Some(&days(&[("2026-12-02", 9)])), false);
    // What one counted last, written once two is in its place, is one's.
    assert!(which.add_left(&one.files().unwrap(), &days(&[("2026-12-02", 1)])));
    assert_eq!(read(&two), days(&[("2026-12-02", 9)]));
    let one = sign_in("counts one", "1");
    let all = days(&[("2026-12-01", 5), ("2026-12-02", 4)]);
    assert_eq!(read(&one), all);

    // A crash after the counts were copied, before that was noted: they
    // aren't added twice.
    assert!(which.take("1", false));
    assert_eq!(read(&one), all);
    assert!(matches!(which.before("1"), Before::Done));
    // One before they were copied: still the same account's, and whole.
    std::fs::remove_file(which.file().unwrap()).unwrap();
    assert!(which.take("1", false));
    let two = sign_in("counts two", "2");
    assert_eq!(read(&two), days(&[("2026-12-02", 9)]));
    let one = sign_in("counts one", "1");
    assert_eq!(read(&one), days(&[("2026-12-01", 5), ("2026-12-02", 1)]));

    // The file that wouldn't read for a while, here a folder in its place:
    // nothing is written over it, and what was counted meanwhile is added to
    // it at the next start.
    let file = which.file().unwrap();
    let aside = file.with_extension("aside");
    std::fs::rename(&file, &aside).unwrap();
    std::fs::create_dir(&file).unwrap();
    let more = days(&[("2026-12-02", 4)]);
    assert!(which.add(&one, Some(&more), false).is_none());
    std::fs::remove_dir(&file).unwrap();
    std::fs::rename(&aside, &file).unwrap();
    super::lock(&super::UNREAD).insert(mine(&file));
    super::commit(
        &seal_beside(
            &file,
            &Kept {
                before: false,
                counts: serde_json::to_value(&more).unwrap(),
            },
            &key,
            &one.owner.login,
        )
        .unwrap(),
        &file,
        &one.owner,
    )
    .unwrap();
    let one = sign_in("counts one", "1");
    let all = days(&[("2026-12-01", 5), ("2026-12-02", 5)]);
    assert_eq!(read(&one), all);

    // The account signs in anew, having counted already.
    let again = sign_in("counts one again", "1");
    assert_eq!(read(&again), Days::new());
    which.add(&again, Some(&days(&[("2026-12-03", 1)])), false);
    load("counts two", Some(key));
    assert!(adopt(&hash("counts one"), "counts one again"));
    let again = sign_in("counts one again", "1");
    let mut all = all;
    all.insert("2026-12-03".into(), 1);
    assert_eq!(read(&again), all);

    // Forgotten by the one they're of, those from before go too; what
    // another forgets is its own alone.
    let two = sign_in("counts two", "2");
    which.forget(&two);
    assert_eq!(read(&two), Days::new());
    assert!(before.exists());
    let again = sign_in("counts one again", "1");
    assert_eq!(read(&again), all);
    which.forget(&again);
    assert_eq!(read(&again), Days::new());
    assert!(!before.exists());
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn counts_are_summed_and_the_last_name_stays() {
        let older = json!({"days": {"a": {"1": 5}, "b": {"1": 1}}, "names": {"1": "Old"}});
        let newer = json!({"days": {"a": {"1": 2, "2": 3}}, "names": {"1": "New"}});
        assert_eq!(
            added(older, newer),
            json!({"days": {"a": {"1": 7, "2": 3}, "b": {"1": 1}}, "names": {"1": "New"}})
        );
        assert_eq!(added(Value::Null, json!({"a": 1})), json!({"a": 1}));
        assert_eq!(added(json!({"a": 1}), Value::Null), json!({"a": 1}));
    }
}
