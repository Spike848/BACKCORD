//! The pictures BACKCORD keeps on disk, as Discord Phoenix keeps its media:
//! each file named by a hash of its address and the size asked for, in two
//! tiers with budgets of their own, so a few large previews can't push out
//! the thousands of avatars and emoji a window shows.
//!
//! - `discord-media/small/` and `discord-media/large/`: the public pictures
//!   of Discord's CDN (avatars, icons, emoji, stickers, banners), by size:
//!   [`SMALL_FILE`] or less is small. Every login shares them.
//! - `discord-media/accounts/<login>/small/` and `.../large/`: the media
//!   proxy's previews, encrypted for the login (see [`super::sealed`]). A
//!   start with another login deletes the folders of the others, which it
//!   couldn't read.
//! - `discord-media/budget`: the bytes both tiers may take together, as
//!   Settings › Advanced sets it; a quarter is the small tier's.
//!
//! A file is `<key>-<size>`: the key a hash of the address without its
//! signature and without `size`, with the class of the size asked for, a
//! factor of four wide (up to 64 px, 256, 1024...). A class keeps one file,
//! the largest asked for, which serves every smaller size in it and in the
//! class below up to a quarter of its size, so an avatar asked for at 64 px
//! and at 128 px is kept once. Keeping it deletes the smaller files it
//! serves. The previews' `width` and `height` stay in the key: they decode at
//! the size they come, and a larger one would take more memory.
//!
//! The index of what's kept, about 40 bytes a file, is read from the
//! folders' names and modification times off the start's thread. Until it
//! is, a picture is found by its exact name. Showing a picture moves it to
//! the back of its tier's queue; its file's time is set at most hourly. A
//! tier past its budget loses the least lately shown files until it takes
//! three quarters of it, while BACKCORD runs, not only at a start; a file
//! not shown for [`IDLE`] goes at the next start, however much room is left.
//! Clearing it all empties the index at once and the disk on another thread.
//!
//! `discord-media/` may be a folder on another disk instead: see [`place`].
//!
//! Pictures kept by BACKCORD before, in `discord-pictures/` and
//! `discord-previews/`, move here as they're asked for; [`LEGACY_GRACE`] after
//! the first start that found them, the rest go.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use sha2::{Digest, Sha256};

mod kinds;
pub(crate) mod place;

pub use kinds::{Kind, Kinds};

/// Files this long or shorter are the small tier's.
pub const SMALL_FILE: u64 = 64 * 1024;
const MIB: u64 = 1024 * 1024;
/// The bytes both tiers take together unless Settings says otherwise.
pub const DEFAULT_BUDGET: u64 = 512 * MIB;
/// The budgets Settings offers.
pub const BUDGETS: [u64; 5] = [256 * MIB, 512 * MIB, 1024 * MIB, 2048 * MIB, 4096 * MIB];
/// A file not shown for this long goes at the next start.
pub const IDLE: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// How long the pictures kept before stay to be moved here.
pub const LEGACY_GRACE: Duration = Duration::from_secs(14 * 24 * 60 * 60);
/// A file's time is set again once its last is this old.
const TOUCH_EVERY: u32 = 60 * 60;
/// A file serves a size in the class below down to this fraction of its own.
const REUSE: u32 = 4;
/// In the pictures' folder while a clear deletes them one by one.
const CLEARING: &str = "clearing";
/// The smallest class's largest size.
const FIRST_CLASS: u32 = 64;

/// One of the two tiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    Small,
    Large,
}

impl Tier {
    const ALL: [Tier; 2] = [Tier::Small, Tier::Large];

    fn of(bytes: u64) -> Self {
        if bytes <= SMALL_FILE {
            Self::Small
        } else {
            Self::Large
        }
    }

    fn folder(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Large => "large",
        }
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// Where a picture's address puts it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Address {
    /// The hash of the address without its size, with the size's class.
    key: u64,
    /// The same with the class above's and the class below's, whose files
    /// may serve this one or be served by it.
    above: Option<u64>,
    below: Option<u64>,
    /// The size asked for; 0 for none, which only the same address serves.
    size: u32,
    /// Encrypted, in the login's folder: the media proxy's.
    sealed: bool,
}

impl Address {
    /// `url`, already without its signature, kept encrypted or not.
    pub(crate) fn of(url: &str, sealed: bool) -> Self {
        let (bare, size) = without_size(url);
        let class = class(size);
        Self {
            key: key(&bare, class),
            above: (class > 0).then(|| key(&bare, class + 1)),
            below: (class > 1).then(|| key(&bare, class - 1)),
            size,
            sealed,
        }
    }

    /// The file of the same picture with `key` and `size`.
    fn with(self, key: u64, size: u32) -> Self {
        Self {
            key,
            above: None,
            below: None,
            size,
            ..self
        }
    }

    /// Kept encrypted, in the login's folder.
    pub(crate) fn sealed(self) -> bool {
        self.sealed
    }

    fn name(self) -> String {
        format!("{:016x}-{}", self.key, self.size)
    }
}

/// The class of a size: 0 for none, 1 up to [`FIRST_CLASS`], each next one
/// four times as wide.
fn class(size: u32) -> u32 {
    if size == 0 {
        return 0;
    }
    let (mut class, mut top) = (1, FIRST_CLASS);
    while size > top {
        top = top.saturating_mul(4);
        class += 1;
    }
    class
}

fn key(bare: &str, class: u32) -> u64 {
    let mut hasher = Sha256::new();
    hasher.update(class.to_le_bytes());
    hasher.update(bare.as_bytes());
    let digest = hasher.finalize();
    u64::from_be_bytes(digest[..8].try_into().expect("eight bytes"))
}

/// `url` without its `size`, and the size; 0 when there's none.
fn without_size(url: &str) -> (String, u32) {
    let (front, fragment) = match url.find('#') {
        Some(at) => url.split_at(at),
        None => (url, ""),
    };
    let Some((address, query)) = front.split_once('?') else {
        return (url.to_owned(), 0);
    };
    let mut size = 0;
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| match pair.strip_prefix("size=") {
            Some(number) => {
                size = number.parse().unwrap_or(0);
                false
            }
            None => true,
        })
        .collect();
    let bare = if kept.is_empty() {
        format!("{address}{fragment}")
    } else {
        format!("{address}?{}{fragment}", kept.join("&"))
    };
    (bare, size)
}

/// A file in the index.
#[derive(Clone, Copy, Debug)]
struct Kept {
    size: u32,
    bytes: u32,
    /// When it was last shown, in seconds since 1970.
    used: u32,
    tier: Tier,
    sealed: bool,
}

#[derive(Default)]
struct Index {
    kept: HashMap<u64, Kept>,
    /// Each tier's bytes and files.
    bytes: [u64; 2],
    files: [u64; 2],
    /// The folders were read.
    ready: bool,
}

impl Index {
    fn insert(&mut self, key: u64, kept: Kept) -> Option<Kept> {
        self.bytes[kept.tier.index()] += u64::from(kept.bytes);
        self.files[kept.tier.index()] += 1;
        let earlier = self.kept.insert(key, kept);
        if let Some(earlier) = earlier {
            self.forget(earlier);
        }
        earlier
    }

    fn remove(&mut self, key: u64) -> Option<Kept> {
        let kept = self.kept.remove(&key)?;
        self.forget(kept);
        Some(kept)
    }

    fn forget(&mut self, kept: Kept) {
        let tier = kept.tier.index();
        self.bytes[tier] = self.bytes[tier].saturating_sub(u64::from(kept.bytes));
        self.files[tier] = self.files[tier].saturating_sub(1);
    }
}

/// What the kept pictures take, for Settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    pub bytes: u64,
    pub files: u64,
    /// Of them, the small tier's.
    pub small_bytes: u64,
    pub small_files: u64,
    /// The pictures kept before, not moved here yet.
    pub legacy_bytes: u64,
}

/// A picture found: its file, and whether it's encrypted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Found {
    pub file: PathBuf,
    pub sealed: bool,
    address: Address,
}

/// What a clear still has to delete, on a thread of its own.
#[derive(Default)]
pub struct Clearing(Option<std::thread::JoinHandle<()>>);

impl Clearing {
    /// Waits until the files are gone: never on the window's thread.
    pub fn wait(self) {
        if self.0.is_some_and(|thread| thread.join().is_err()) {
            tracing::warn!("clearing the pictures stopped halfway");
        }
    }
}

/// The pictures kept under one folder.
pub(crate) struct Media {
    root: PathBuf,
    /// The pictures kept before: the public ones and the previews.
    legacy: [PathBuf; 2],
    /// The login whose previews are kept, by the start of its hash.
    login: Mutex<Option<String>>,
    budget: AtomicU64,
    index: Mutex<Index>,
    pruning: AtomicBool,
    /// Held while a clear deletes from the disk.
    clearing: Mutex<()>,
    /// Legacy pictures found, in bytes, as the last read of them counted.
    legacy_bytes: AtomicU64,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn now() -> u32 {
    seconds(SystemTime::now())
}

fn seconds(time: SystemTime) -> u32 {
    time.duration_since(UNIX_EPOCH)
        .map(|since| since.as_secs().min(u64::from(u32::MAX)) as u32)
        .unwrap_or_default()
}

/// A file's name as `<key>-<size>`.
fn parse(name: &str) -> Option<(u64, u32)> {
    let (key, size) = name.split_once('-')?;
    if key.len() != 16 {
        return None;
    }
    Some((u64::from_str_radix(key, 16).ok()?, size.parse().ok()?))
}

impl Media {
    /// The pictures under `root`, with those kept before in `legacy`: the
    /// public ones' folder, then the previews'. Reads only the budget.
    pub(crate) fn open(root: PathBuf, legacy: [PathBuf; 2]) -> Arc<Self> {
        let budget = std::fs::read_to_string(root.join("budget"))
            .ok()
            .and_then(|text| text.trim().parse().ok())
            .filter(|&bytes| bytes >= BUDGETS[0])
            .unwrap_or(DEFAULT_BUDGET);
        Arc::new(Self {
            root,
            legacy,
            login: Mutex::new(None),
            budget: AtomicU64::new(budget),
            index: Mutex::new(Index::default()),
            pruning: AtomicBool::new(false),
            clearing: Mutex::new(()),
            legacy_bytes: AtomicU64::new(0),
        })
    }

    /// The small tier's folder of public pictures.
    pub(crate) fn small(&self) -> PathBuf {
        self.root.join(Tier::Small.folder())
    }

    /// The bytes both tiers may take together.
    pub(crate) fn budget(&self) -> u64 {
        self.budget.load(Ordering::Relaxed)
    }

    /// A tier's share of [`Self::budget`]: a quarter is the small tier's.
    fn tier_budget(&self, tier: Tier) -> u64 {
        let total = self.budget();
        match tier {
            Tier::Small => total / 4,
            Tier::Large => total - total / 4,
        }
    }

    /// Keeps to `bytes` from now on, and remembers it for the next start.
    pub(crate) fn set_budget(self: &Arc<Self>, bytes: u64) {
        let bytes = bytes.max(BUDGETS[0]);
        self.budget.store(bytes, Ordering::Relaxed);
        let file = self.root.join("budget");
        if let Err(error) = super::write_bytes(&file, format!("{bytes}\n").as_bytes()) {
            tracing::warn!(%error, "could not keep the picture cache's size");
        }
        self.prune_soon();
    }

    fn folder(&self, tier: Tier, sealed: bool) -> Option<PathBuf> {
        if sealed {
            let login = lock(&self.login).clone()?;
            Some(self.root.join("accounts").join(login).join(tier.folder()))
        } else {
            Some(self.root.join(tier.folder()))
        }
    }

    fn file(&self, address: Address, tier: Tier) -> Option<PathBuf> {
        Some(self.folder(tier, address.sealed)?.join(address.name()))
    }

    /// Reads the public tiers' folders into the index, deleting files not
    /// shown for [`IDLE`], unfinished writes and a cleared cache's leftovers,
    /// then prunes each tier to its budget. A start calls it off its thread.
    pub(crate) fn scan(self: &Arc<Self>) {
        let started = std::time::Instant::now();
        self.delete_wiped();
        self.finish_clear();
        let mut found = Vec::new();
        for tier in Tier::ALL {
            read_tier(&self.root.join(tier.folder()), tier, false, &mut found);
        }
        let mut index = lock(&self.index);
        for (key, kept) in found {
            index.insert(key, kept);
        }
        index.ready = true;
        let (files, bytes) = (
            index.files.iter().sum::<u64>(),
            index.bytes.iter().sum::<u64>(),
        );
        drop(index);
        self.legacy_bytes
            .store(self.check_legacy(), Ordering::Relaxed);
        tracing::debug!(
            files,
            bytes,
            ms = started.elapsed().as_millis() as u64,
            "read the picture cache's index"
        );
        self.prune_soon();
    }

    /// The previews are `login`'s from now on: another login's folders go,
    /// since they don't read with it, and its own join the index.
    pub(crate) fn set_login(self: &Arc<Self>, login: &str) {
        let login: String = login.chars().take(16).collect();
        if lock(&self.login).as_deref() == Some(login.as_str()) {
            return;
        }
        *lock(&self.login) = Some(login.clone());
        lock(&self.index).kept.retain(|_, kept| !kept.sealed);
        self.recount();
        let accounts = self.root.join("accounts");
        if let Ok(entries) = std::fs::read_dir(&accounts) {
            for entry in entries.filter_map(Result::ok) {
                if entry.file_name().to_str() != Some(login.as_str()) {
                    let _ = std::fs::remove_dir_all(entry.path());
                }
            }
        }
        let mut found = Vec::new();
        for tier in Tier::ALL {
            read_tier(
                &accounts.join(&login).join(tier.folder()),
                tier,
                true,
                &mut found,
            );
        }
        let mut index = lock(&self.index);
        for (key, kept) in found {
            index.insert(key, kept);
        }
    }

    /// Discord refreshed the login: its folder takes the new one's name.
    /// The files in it are relabelled by the caller.
    pub(crate) fn rename_login(&self, login: &str) -> Option<PathBuf> {
        let login: String = login.chars().take(16).collect();
        let earlier = lock(&self.login).replace(login.clone())?;
        let accounts = self.root.join("accounts");
        let now = accounts.join(&login);
        if earlier != login && std::fs::rename(accounts.join(&earlier), &now).is_err() {
            return None;
        }
        Some(now)
    }

    /// The login's folders of previews, for relabelling them.
    pub(crate) fn sealed_folders(&self) -> Vec<PathBuf> {
        Tier::ALL
            .into_iter()
            .filter_map(|tier| self.folder(tier, true))
            .chain(std::iter::once(self.legacy[1].clone()))
            .collect()
    }

    fn recount(&self) {
        let mut index = lock(&self.index);
        let (mut bytes, mut files) = ([0; 2], [0; 2]);
        for kept in index.kept.values() {
            bytes[kept.tier.index()] += u64::from(kept.bytes);
            files[kept.tier.index()] += 1;
        }
        (index.bytes, index.files) = (bytes, files);
    }

    /// The file holding the picture at `address`, or one serving it, if
    /// one is kept; `legacy` is where BACKCORD kept it before, which moves
    /// here.
    pub(crate) fn find(&self, address: Address, legacy: Option<&Path>) -> Option<Found> {
        if let Some(found) = self.indexed(address) {
            return Some(found);
        }
        if !lock(&self.index).ready {
            for tier in Tier::ALL {
                let file = self.file(address, tier)?;
                if file.is_file() {
                    return Some(Found {
                        file,
                        sealed: address.sealed,
                        address,
                    });
                }
            }
        }
        self.adopt(address, legacy?)
    }

    /// What the index has for `address`: its class's file when it's as
    /// large, or the class above's up to [`REUSE`] times larger.
    fn indexed(&self, address: Address) -> Option<Found> {
        let index = lock(&self.index);
        let serves = |key: u64, limit: u32| {
            let kept = index.kept.get(&key)?;
            let fits = if address.size == 0 {
                kept.size == 0
            } else {
                kept.size >= address.size && kept.size <= limit
            };
            (fits && kept.sealed == address.sealed).then_some((key, *kept))
        };
        let (key, kept) = serves(address.key, u32::MAX)
            .or_else(|| serves(address.above?, address.size.saturating_mul(REUSE)))?;
        drop(index);
        let holder = address.with(key, kept.size);
        Some(Found {
            file: self.file(holder, kept.tier)?,
            sealed: kept.sealed,
            address: holder,
        })
    }

    /// Moves the picture BACKCORD kept at `legacy` here, as `address`.
    fn adopt(&self, address: Address, legacy: &Path) -> Option<Found> {
        let bytes = std::fs::metadata(legacy).ok()?.len();
        let tier = Tier::of(bytes);
        let file = self.file(address, tier)?;
        std::fs::create_dir_all(file.parent()?).ok()?;
        std::fs::rename(legacy, &file).ok()?;
        self.legacy_bytes.fetch_sub(
            bytes.min(self.legacy_bytes.load(Ordering::Relaxed)),
            Ordering::Relaxed,
        );
        self.note(address, tier, bytes);
        Some(Found {
            file,
            sealed: address.sealed,
            address,
        })
    }

    /// A picture found was shown: it goes to the back of its tier's queue.
    pub(crate) fn shown(&self, found: &Found) {
        let now = now();
        let mut index = lock(&self.index);
        let Some(kept) = index.kept.get_mut(&found.address.key) else {
            return;
        };
        let stale = now.saturating_sub(kept.used) >= TOUCH_EVERY;
        kept.used = now;
        drop(index);
        if stale {
            super::touch(&found.file);
        }
    }

    /// Where to write the picture at `address`, `bytes` long.
    pub(crate) fn place(&self, address: Address, bytes: u64) -> Option<PathBuf> {
        self.file(address, Tier::of(bytes))
    }

    /// The picture at `address`, `bytes` long, was written where
    /// [`Self::place`] said: the index has it, the files it now serves go, and
    /// its tier is pruned once past its budget.
    pub(crate) fn kept(self: &Arc<Self>, address: Address, bytes: u64) {
        let tier = Tier::of(bytes);
        let mut gone = self
            .note(address, tier, bytes)
            .into_iter()
            .collect::<Vec<_>>();
        // A file of the class below that this one serves.
        if let Some(below) = address.below {
            let mut index = lock(&self.index);
            if let Some(kept) = index.kept.get(&below).copied()
                && kept.sealed == address.sealed
                && kept.size > 0
                && kept.size <= address.size
                && kept.size.saturating_mul(REUSE) >= address.size
            {
                index.remove(below);
                gone.push((address.with(below, kept.size), kept.tier));
            }
        }
        for (address, tier) in gone {
            if let Some(file) = self.file(address, tier) {
                let _ = std::fs::remove_file(file);
            }
        }
        self.prune_soon();
    }

    /// Adds `address` to the index; gives the file it replaced, if another.
    fn note(&self, address: Address, tier: Tier, bytes: u64) -> Option<(Address, Tier)> {
        let kept = Kept {
            size: address.size,
            bytes: bytes.min(u64::from(u32::MAX)) as u32,
            used: now(),
            tier,
            sealed: address.sealed,
        };
        let earlier = lock(&self.index).insert(address.key, kept)?;
        (earlier.size != kept.size || earlier.tier != tier)
            .then_some((address.with(address.key, earlier.size), earlier.tier))
    }

    /// Prunes the tiers on a thread of its own once one is past its
    /// budget, unless a prune is running.
    fn prune_soon(self: &Arc<Self>) {
        let index = lock(&self.index);
        let over = Tier::ALL
            .into_iter()
            .any(|tier| index.bytes[tier.index()] > self.tier_budget(tier));
        drop(index);
        if !over || self.pruning.swap(true, Ordering::AcqRel) {
            return;
        }
        let media = self.clone();
        let spawned = std::thread::Builder::new()
            .name("backcord-picture-prune".into())
            .spawn(move || {
                for tier in Tier::ALL {
                    media.prune(tier);
                }
                media.pruning.store(false, Ordering::Release);
            });
        if spawned.is_err() {
            self.pruning.store(false, Ordering::Release);
        }
    }

    /// Deletes `tier`'s least lately shown files until it takes three
    /// quarters of its budget. Gives how many went.
    pub(crate) fn prune(&self, tier: Tier) -> usize {
        let target = self.tier_budget(tier) / 4 * 3;
        let mut index = lock(&self.index);
        if index.bytes[tier.index()] <= self.tier_budget(tier) {
            return 0;
        }
        let mut queue: Vec<(u32, u64)> = index
            .kept
            .iter()
            .filter(|(_, kept)| kept.tier == tier)
            .map(|(&key, kept)| (kept.used, key))
            .collect();
        queue.sort_unstable();
        let mut gone = Vec::new();
        for (_, key) in queue {
            if index.bytes[tier.index()] <= target {
                break;
            }
            if let Some(kept) = index.remove(key) {
                gone.push((
                    Address {
                        key,
                        above: None,
                        below: None,
                        size: kept.size,
                        sealed: kept.sealed,
                    },
                    kept.tier,
                ));
            }
        }
        drop(index);
        for &(address, tier) in &gone {
            if let Some(file) = self.file(address, tier) {
                let _ = std::fs::remove_file(file);
            }
        }
        gone.len()
    }

    /// What the kept pictures take.
    pub(crate) fn usage(&self) -> Usage {
        let index = lock(&self.index);
        Usage {
            bytes: index.bytes.iter().sum(),
            files: index.files.iter().sum(),
            small_bytes: index.bytes[Tier::Small.index()],
            small_files: index.files[Tier::Small.index()],
            legacy_bytes: self.legacy_bytes.load(Ordering::Relaxed),
        }
    }

    /// Whether the index was read, so [`Self::usage`] counts every file.
    pub(crate) fn ready(&self) -> bool {
        lock(&self.index).ready
    }

    /// Empties the index, which stays read.
    fn empty_index(&self) {
        let mut index = lock(&self.index);
        let ready = index.ready;
        *index = Index {
            ready,
            ..Index::default()
        };
    }

    /// Deletes every picture kept, those kept before too: at once from the
    /// index, and from the disk on a thread of its own, as it's the window's
    /// that clears. A picture kept meanwhile stays.
    pub(crate) fn clear(self: &Arc<Self>) -> Clearing {
        let before = SystemTime::now();
        self.empty_index();
        self.legacy_bytes.store(0, Ordering::Relaxed);
        let media = self.clone();
        let spawned = std::thread::Builder::new()
            .name("backcord-picture-clear".into())
            .spawn(move || media.clear_disk(before));
        match spawned {
            Ok(thread) => Clearing(Some(thread)),
            Err(error) => {
                tracing::warn!(%error, "no thread to clear the pictures on");
                self.clear_disk(before);
                Clearing(None)
            }
        }
    }

    /// Deletes the files kept until `before`: the folder moved aside whole
    /// where it can be, else one by one.
    fn clear_disk(&self, before: SystemTime) {
        let _clearing = lock(&self.clearing);
        let aside = self.root.with_extension(format!("wiped-{}", now()));
        let moved = std::fs::rename(&self.root, &aside).is_ok();
        if !moved && self.root.is_dir() {
            // Windows moves no folder a file is open in. Stopped halfway, the
            // next start goes on: the pictures left would be back.
            let halfway = self.root.join(CLEARING);
            if let Err(error) = std::fs::write(&halfway, b"") {
                tracing::warn!(%error, "could not note that the pictures are being cleared");
            }
            self.delete_kept(before);
            let _ = std::fs::remove_file(halfway);
        }
        self.forget_missing();
        // The budget stays chosen.
        self.keep_budget();
        if moved {
            let _ = std::fs::remove_dir_all(&aside);
        }
        for folder in &self.legacy {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    /// Goes on with a clear that BACKCORD's end cut short.
    fn finish_clear(&self) {
        let halfway = self.root.join(CLEARING);
        let begun = std::fs::metadata(&halfway).and_then(|metadata| metadata.modified());
        if let Ok(begun) = begun {
            self.delete_kept(begun);
            let _ = std::fs::remove_file(halfway);
        }
    }

    /// Deletes every picture's file written until `before`.
    fn delete_kept(&self, before: SystemTime) {
        for folder in ["small", "large", "accounts"] {
            delete_within(&self.root.join(folder), before);
        }
    }

    /// Takes out of the index the pictures whose file went with a clear: they
    /// were kept as it began, and download again.
    fn forget_missing(&self) {
        let kept: Vec<(u64, Kept)> = lock(&self.index)
            .kept
            .iter()
            .map(|(&key, &kept)| (key, kept))
            .collect();
        for (key, kept) in kept {
            let address = Address {
                key,
                above: None,
                below: None,
                size: kept.size,
                sealed: kept.sealed,
            };
            let gone = || {
                self.file(address, kept.tier)
                    .is_some_and(|file| !file.exists())
            };
            if !gone() {
                continue;
            }
            // Looked at again with the index held: it may have just been
            // kept once more.
            let mut index = lock(&self.index);
            let same = index
                .kept
                .get(&key)
                .is_some_and(|now| now.size == kept.size && now.tier == kept.tier);
            if same && gone() {
                index.remove(key);
            }
        }
    }

    /// Deletes every picture kept, at once, as unlinking does; the budget
    /// chosen stays.
    pub(crate) fn forget_all(&self) {
        self.empty_index();
        *lock(&self.login) = None;
        self.legacy_bytes.store(0, Ordering::Relaxed);
        match std::fs::remove_dir_all(&self.root) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => tracing::warn!(%error, "could not delete the kept pictures"),
        }
        self.keep_budget();
    }

    /// Writes a budget other than the default back after its folder went.
    fn keep_budget(&self) {
        place::mark(&self.root);
        let mut written = DEFAULT_BUDGET;
        // Again if another was chosen meanwhile, which this would undo.
        while self.budget() != written {
            written = self.budget();
            let _ =
                super::write_bytes(&self.root.join("budget"), format!("{written}\n").as_bytes());
        }
    }

    /// Deletes what a clear moved aside and didn't get to delete.
    fn delete_wiped(&self) {
        let (Some(parent), Some(name)) = (
            self.root.parent(),
            self.root.file_name().and_then(|name| name.to_str()),
        ) else {
            return;
        };
        let prefix = format!("{name}.wiped-");
        let Ok(entries) = std::fs::read_dir(parent) else {
            return;
        };
        for entry in entries.filter_map(Result::ok) {
            if entry
                .file_name()
                .to_str()
                .is_some_and(|entry| entry.starts_with(&prefix))
            {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }

    /// The pictures kept before: how many bytes are left to move, once
    /// [`LEGACY_GRACE`] after the first start that found them, none, as they
    /// go.
    fn check_legacy(&self) -> u64 {
        let mut bytes = 0;
        for folder in &self.legacy {
            if let Ok(entries) = std::fs::read_dir(folder) {
                for entry in entries.filter_map(Result::ok) {
                    bytes += entry.metadata().map_or(0, |metadata| metadata.len());
                }
            }
        }
        let since = self.root.join("legacy-since");
        if bytes == 0 {
            let _ = std::fs::remove_file(&since);
            for folder in &self.legacy {
                let _ = std::fs::remove_dir(folder);
            }
            return 0;
        }
        let found = std::fs::metadata(&since).and_then(|metadata| metadata.modified());
        match found {
            Ok(found) if found.elapsed().unwrap_or_default() >= LEGACY_GRACE => {
                for folder in &self.legacy {
                    let _ = std::fs::remove_dir_all(folder);
                }
                let _ = std::fs::remove_file(&since);
                0
            }
            Ok(_) => bytes,
            Err(_) => {
                let _ = super::write_bytes(&since, b"");
                bytes
            }
        }
    }
}

/// Deletes what `folder` holds that was written until `before`, one by one: a
/// file that can't go, open in another place, leaves the others going.
fn delete_within(folder: &Path, before: SystemTime) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            delete_within(&path, before);
            // Only an empty one goes.
            let _ = std::fs::remove_dir(&path);
        } else if !entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            // One from the future is from before the clock was put back.
            .is_ok_and(|at| at > before && at <= SystemTime::now())
        {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// Reads a tier's folder into `found`, deleting what doesn't belong.
fn read_tier(folder: &Path, tier: Tier, sealed: bool, found: &mut Vec<(u64, Kept)>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    let now = now();
    let idle = IDLE.as_secs() as u32;
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let Some((key, size)) = entry.file_name().to_str().and_then(parse) else {
            // A write that didn't finish, or something else.
            let _ = std::fs::remove_file(&path);
            continue;
        };
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        let used = metadata.modified().map(seconds).unwrap_or(now);
        if now.saturating_sub(used) >= idle {
            let _ = std::fs::remove_file(&path);
            continue;
        }
        found.push((
            key,
            Kept {
                size,
                bytes: metadata.len().min(u64::from(u32::MAX)) as u32,
                used,
                tier,
                sealed,
            },
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CDN: &str = "https://cdn.discordapp.com";

    fn media(folder: &Path) -> Arc<Media> {
        let media = Media::open(
            folder.join("discord-media"),
            [
                folder.join("discord-pictures"),
                folder.join("discord-previews"),
            ],
        );
        media.scan();
        media
    }

    /// Writes `bytes` bytes as the picture at `url`, as a download does.
    fn keep(media: &Arc<Media>, url: &str, bytes: usize) -> PathBuf {
        let address = Address::of(url, false);
        let file = media.place(address, bytes as u64).unwrap();
        super::super::write_bytes(&file, &vec![7; bytes]).unwrap();
        media.kept(address, bytes as u64);
        file
    }

    fn find(media: &Media, url: &str) -> Option<PathBuf> {
        media
            .find(Address::of(url, false), None)
            .map(|found| found.file)
    }

    /// Waits for a prune on its thread to end.
    fn settle(media: &Media) {
        for _ in 0..200 {
            if !media.pruning.load(Ordering::Acquire) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_larger_size_serves_a_smaller_one_and_is_kept_once() {
        let folder = tempfile::tempdir().unwrap();
        let media = media(folder.path());
        let avatar = |size: u32| format!("{CDN}/avatars/1/abc.webp?size={size}");
        let at_128 = keep(&media, &avatar(128), 100);
        assert_eq!(find(&media, &avatar(128)), Some(at_128.clone()));
        // 64 and 32 px are in the class below, which 128 px serves down to a
        // quarter of its size; 16 px is past that.
        assert_eq!(find(&media, &avatar(64)), Some(at_128.clone()));
        assert_eq!(find(&media, &avatar(32)), Some(at_128.clone()));
        assert_eq!(find(&media, &avatar(16)), None);
        // A larger one of the same class takes its place.
        let at_256 = keep(&media, &avatar(256), 200);
        assert!(!at_128.exists(), "the smaller file goes");
        assert_eq!(find(&media, &avatar(128)), Some(at_256.clone()));
        assert_eq!(media.usage().files, 1);
        // One kept in the class below goes once a file above serves it.
        let other = |size: u32| format!("{CDN}/avatars/2/def.webp?size={size}");
        let at_48 = keep(&media, &other(48), 50);
        assert_eq!(media.usage().files, 2);
        keep(&media, &other(128), 60);
        assert!(!at_48.exists(), "128 px serves 48 px");
        assert_eq!(media.usage().files, 2);
        // Without a size only the same address serves.
        let bare = keep(&media, &format!("{CDN}/emojis/9.webp"), 10);
        assert_eq!(find(&media, &format!("{CDN}/emojis/9.webp")), Some(bare));
        assert_eq!(find(&media, &format!("{CDN}/emojis/9.webp?size=48")), None);
        // The index read again finds the same.
        let again = super::tests::media(folder.path());
        assert_eq!(find(&again, &avatar(64)), Some(at_256));
    }

    /// A moving avatar's still and its moving version are kept apart: the
    /// still, of any size, never serves the moving one, nor the other way.
    #[test]
    fn a_still_never_serves_a_moving_picture() {
        let folder = tempfile::tempdir().unwrap();
        let media = media(folder.path());
        let still = |size: u32| format!("{CDN}/avatars/1/a_abc.webp?size={size}");
        let moving = |size: u32| format!("{CDN}/avatars/1/a_abc.webp?size={size}&animated=true");
        let kept_still = keep(&media, &still(256), 100);
        assert_eq!(find(&media, &moving(128)), None);
        assert_eq!(find(&media, &moving(256)), None);
        let kept_moving = keep(&media, &moving(128), 300);
        assert_eq!(find(&media, &moving(128)), Some(kept_moving.clone()));
        assert_eq!(find(&media, &moving(80)), Some(kept_moving));
        assert_eq!(find(&media, &still(128)), Some(kept_still));
        assert_eq!(media.usage().files, 2);
    }

    #[test]
    fn each_tier_loses_files_to_its_own_budget_alone() {
        let folder = tempfile::tempdir().unwrap();
        let media = media(folder.path());
        // 4 MiB in all: 1 MiB the small tier's, 3 MiB the large one's.
        media.budget.store(4 * 1024 * 1024, Ordering::Relaxed);
        let small = |n: u32| format!("{CDN}/emojis/{n}.webp?size=48");
        let large = |n: u32| format!("{CDN}/stickers/{n}.png?size=160");
        for n in 0..20 {
            keep(&media, &large(n), 100 * 1024);
            settle(&media);
        }
        assert_eq!(media.usage().files, 20, "2000 KiB fit in 3 MiB");
        // 1800 KiB of thumbnails: the small tier alone goes down to 768 KiB.
        for n in 0..30 {
            let file = keep(&media, &small(n), 60 * 1024);
            assert!(file.starts_with(folder.path().join("discord-media").join("small")));
            settle(&media);
        }
        let usage = media.usage();
        assert!(usage.small_bytes <= media.tier_budget(Tier::Small));
        assert!(usage.small_files >= 12);
        assert_eq!(usage.files - usage.small_files, 20, "no large file went");
        // Large attachments past their budget push out none of the thumbnails.
        let thumbnails = usage.small_files;
        for n in 20..35 {
            keep(&media, &large(n), 200 * 1024);
            settle(&media);
        }
        let usage = media.usage();
        assert_eq!(usage.small_files, thumbnails);
        assert!(usage.bytes - usage.small_bytes <= media.tier_budget(Tier::Large));
    }

    #[test]
    fn prunes_in_the_order_they_were_last_shown() {
        let folder = tempfile::tempdir().unwrap();
        let media = media(folder.path());
        let url = |n: u32| format!("{CDN}/emojis/{n}.webp?size=48");
        for n in 0..4 {
            keep(&media, &url(n), 1024);
        }
        // Shown last to first, so 3 is the least lately shown.
        for (n, used) in [(0, 400), (1, 300), (2, 200), (3, 100)] {
            lock(&media.index)
                .kept
                .get_mut(&Address::of(&url(n), false).key)
                .unwrap()
                .used = used;
        }
        media.budget.store(8 * 1024, Ordering::Relaxed);
        // Small tier: 2 KiB, down to 1.5 KiB: 3 and 2 go.
        assert_eq!(media.prune(Tier::Small), 3);
        assert!(find(&media, &url(0)).is_some());
        assert!(find(&media, &url(1)).is_none() && find(&media, &url(3)).is_none());
        // Showing one sets its time, keeping it longer.
        let found = media.find(Address::of(&url(0), false), None).unwrap();
        media.shown(&found);
        assert!(lock(&media.index).kept[&found.address.key].used > 400);
    }

    #[test]
    fn a_start_deletes_files_not_shown_for_a_month_and_unfinished_ones() {
        let folder = tempfile::tempdir().unwrap();
        let media = media(folder.path());
        let old = keep(&media, &format!("{CDN}/emojis/1.webp?size=48"), 10);
        let fresh = keep(&media, &format!("{CDN}/emojis/2.webp?size=48"), 10);
        std::fs::File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_modified(SystemTime::now() - IDLE - Duration::from_secs(60))
            .unwrap();
        let partial = old.with_extension("partial");
        std::fs::write(&partial, b"half").unwrap();
        let again = super::tests::media(folder.path());
        assert!(!old.exists() && !partial.exists());
        assert!(fresh.exists());
        assert_eq!(again.usage().files, 1);
    }

    #[test]
    fn clearing_deletes_every_picture_and_keeps_the_budget() {
        let folder = tempfile::tempdir().unwrap();
        let media = media(folder.path());
        media.set_budget(BUDGETS[2]);
        let legacy = folder.path().join("discord-pictures").join("old");
        std::fs::create_dir_all(legacy.parent().unwrap()).unwrap();
        std::fs::write(&legacy, b"old").unwrap();
        let file = keep(&media, &format!("{CDN}/emojis/1.webp?size=48"), 10);
        let clearing = media.clear();
        assert_eq!(media.usage(), Usage::default());
        assert_eq!(find(&media, &format!("{CDN}/emojis/1.webp?size=48")), None);
        clearing.wait();
        assert!(!file.exists());
        assert!(!legacy.exists());
        assert_eq!(super::tests::media(folder.path()).budget(), BUDGETS[2]);
    }

    #[test]
    fn clearing_deletes_the_pictures_where_the_folder_cannot_move() {
        let folder = tempfile::tempdir().unwrap();
        let media = media(folder.path());
        media.set_budget(BUDGETS[2]);
        let file = keep(&media, &format!("{CDN}/emojis/1.webp?size=48"), 10);
        let preview = media
            .root
            .join("accounts")
            .join("a")
            .join("small")
            .join("b");
        std::fs::create_dir_all(preview.parent().unwrap()).unwrap();
        std::fs::write(&preview, b"preview").unwrap();
        cannot_move(&media);
        media.clear().wait();
        assert!(media.root.exists(), "it didn't move");
        assert!(!file.exists() && !preview.exists());
        assert!(!media.root.join(CLEARING).exists());
        assert_eq!(super::tests::media(folder.path()).budget(), BUDGETS[2]);
    }

    /// Takes the names a clear would move the folder to, whichever second it
    /// is, as Windows moves none that a file is open in.
    fn cannot_move(media: &Media) {
        let start = now();
        for second in start..start + 30 {
            let taken = media.root.with_extension(format!("wiped-{second}"));
            std::fs::create_dir_all(taken.join("inside")).unwrap();
        }
    }

    /// Where the folder couldn't move, the window's thread deleted every file
    /// itself: it deletes none, however long the disk takes.
    #[test]
    fn clearing_leaves_the_disk_to_another_thread() {
        const FILES: u32 = 200;
        let folder = tempfile::tempdir().unwrap();
        let media = media(folder.path());
        let url = |n: u32| format!("{CDN}/emojis/{n}.webp?size=48");
        let files: Vec<PathBuf> = (0..FILES).map(|n| keep(&media, &url(n), 10)).collect();
        cannot_move(&media);
        // The disk takes its time.
        let busy = lock(&media.clearing);
        let clearing = media.clear();
        assert_eq!(media.usage(), Usage::default(), "gone for the window");
        assert!((0..FILES).all(|n| find(&media, &url(n)).is_none()));
        let left = files.iter().filter(|file| file.exists()).count();
        assert_eq!(left, FILES as usize, "none deleted by who cleared");
        drop(busy);
        clearing.wait();
        assert!(files.iter().all(|file| !file.exists()));
    }

    #[test]
    fn a_picture_kept_while_the_others_are_cleared_stays() {
        let folder = tempfile::tempdir().unwrap();
        let media = media(folder.path());
        let url = |n: u32| format!("{CDN}/emojis/{n}.webp?size=48");
        let old = keep(&media, &url(1), 10);
        let lost = keep(&media, &url(2), 10);
        cannot_move(&media);
        let busy = lock(&media.clearing);
        let clearing = media.clear();
        let fresh = keep(&media, &url(3), 10);
        let later = SystemTime::now() + Duration::from_secs(1);
        // Kept again, but its file went: it downloads again.
        media.kept(Address::of(&url(2), false), 10);
        // A disk's clock is coarser than this one's.
        while SystemTime::now() < later {
            std::thread::sleep(Duration::from_millis(20));
        }
        std::fs::File::options()
            .write(true)
            .open(&fresh)
            .unwrap()
            .set_modified(later - Duration::from_millis(500))
            .unwrap();
        drop(busy);
        clearing.wait();
        assert!(!old.exists() && !lost.exists());
        assert_eq!(find(&media, &url(2)), None);
        assert_eq!(find(&media, &url(3)), Some(fresh.clone()));
        assert!(fresh.exists());
        assert_eq!(media.usage().files, 1);
    }

    /// A clear cut short by BACKCORD's end goes on at the next start.
    #[test]
    fn a_clear_cut_short_ends_at_the_next_start() {
        let folder = tempfile::tempdir().unwrap();
        let media = media(folder.path());
        let url = format!("{CDN}/emojis/1.webp?size=48");
        let file = keep(&media, &url, 10);
        std::fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(60))
            .unwrap();
        let halfway = media.root.join(CLEARING);
        std::fs::write(&halfway, b"").unwrap();
        let again = super::tests::media(folder.path());
        assert!(!file.exists() && !halfway.exists());
        assert_eq!(find(&again, &url), None);
    }

    #[test]
    fn pictures_kept_before_move_in_as_they_are_asked_for() {
        let folder = tempfile::tempdir().unwrap();
        let old = folder.path().join("discord-pictures").join("abc");
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        std::fs::write(&old, vec![1; 70 * 1024]).unwrap();
        let media = media(folder.path());
        assert_eq!(media.usage().legacy_bytes, 70 * 1024);
        let url = format!("{CDN}/banners/1/b.webp?size=600");
        let found = media.find(Address::of(&url, false), Some(&old)).unwrap();
        assert!(!old.exists());
        assert!(
            found
                .file
                .starts_with(folder.path().join("discord-media").join("large"))
        );
        assert_eq!(find(&media, &url), Some(found.file));
        assert_eq!(media.usage().legacy_bytes, 0);
        // The rest go once the grace has passed since they were first found.
        std::fs::write(folder.path().join("discord-pictures").join("def"), b"x").unwrap();
        let since = folder.path().join("discord-media").join("legacy-since");
        std::fs::File::options()
            .write(true)
            .open(&since)
            .unwrap()
            .set_modified(SystemTime::now() - LEGACY_GRACE - Duration::from_secs(60))
            .unwrap();
        super::tests::media(folder.path());
        assert!(!folder.path().join("discord-pictures").exists());
    }

    #[test]
    fn a_login_keeps_its_previews_apart_and_another_logins_go() {
        let folder = tempfile::tempdir().unwrap();
        let media = media(folder.path());
        media.set_login("aaaaaaaaaaaaaaaa-rest");
        let preview = "https://media.discordapp.net/attachments/1/2/a.png?width=400&height=300";
        let address = Address::of(preview, true);
        let file = media.place(address, 10).unwrap();
        assert!(
            file.starts_with(
                folder
                    .path()
                    .join("discord-media/accounts/aaaaaaaaaaaaaaaa/small")
            )
        );
        super::super::write_bytes(&file, b"0123456789").unwrap();
        media.kept(address, 10);
        assert!(media.find(address, None).is_some());
        // A larger width doesn't serve it: previews decode at their size.
        let wider = Address::of(&preview.replace("400", "800"), true);
        assert!(media.find(wider, None).is_none());
        let renamed = media.rename_login("bbbbbbbbbbbbbbbb").unwrap();
        assert!(renamed.join("small").join(address.name()).is_file());
        media.set_login("cccccccccccccccc");
        assert!(!renamed.exists(), "another login's previews go");
        assert!(media.find(address, None).is_none());
    }

    /// Not a check: `cargo test -p backcord-discord --lib measure_ -- --ignored
    /// --nocapture` compares this cache with the one before it, two pools
    /// pruned at a start alone, on a session shaped like a real account's
    /// files (sizes from its `discord-pictures/` and `discord-previews/`),
    /// written as sparse files.
    #[test]
    #[ignore = "a measurement"]
    fn measure_tiers_against_one_pool() {
        const KIB: u64 = 1024;
        // (count, bytes each, public, size asked for), in the order they come.
        let session: &[(u32, u64, bool, u32)] = &[
            (2945, 8 * KIB, true, 128),
            (383, 139 * KIB, true, 160),
            (256, 779 * KIB, true, 160),
            (708, 15 * KIB, false, 0),
            (118, 950 * KIB, false, 0),
            // Browsing on: animated stickers and emoji, then large previews.
            (400, 779 * KIB, true, 160),
            (300, 950 * KIB, false, 0),
        ];
        let sparse = |file: &Path, bytes: u64| {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::File::create(file).unwrap().set_len(bytes).unwrap();
        };
        let walk = |folder: &Path| {
            let (mut files, mut bytes, mut small) = (0u64, 0u64, 0u64);
            for entry in walkdir(folder) {
                let length = std::fs::metadata(&entry).unwrap().len();
                files += 1;
                bytes += length;
                small += u64::from(length <= SMALL_FILE);
            }
            (files, bytes, small)
        };
        let old = tempfile::tempdir().unwrap();
        let new = tempfile::tempdir().unwrap();
        let media = media(new.path());
        media.set_login("0123456789abcdef");
        media.budget.store(448 * 1024 * KIB, Ordering::Relaxed);
        let base = SystemTime::now() - Duration::from_secs(10_000_000);
        let mut tick = 0u64;
        for (group, &(count, bytes, public, size)) in session.iter().enumerate() {
            for n in 0..count {
                tick += 1;
                let url = if public {
                    format!("{CDN}/stickers/{group}-{n}.png?size={size}")
                } else {
                    format!(
                        "https://media.discordapp.net/attachments/{group}/{n}/a.png?width=400&height=300"
                    )
                };
                let pool = if public {
                    "discord-pictures"
                } else {
                    "discord-previews"
                };
                let file = old.path().join(pool).join(super::super::hash(&url));
                sparse(&file, bytes);
                std::fs::File::options()
                    .write(true)
                    .open(&file)
                    .unwrap()
                    .set_modified(base + Duration::from_secs(tick))
                    .unwrap();
                let address = Address::of(&url, !public);
                let placed = media.place(address, bytes).unwrap();
                sparse(&placed, bytes);
                media.kept(address, bytes);
                lock(&media.index).kept.get_mut(&address.key).unwrap().used = tick as u32;
                settle(&media);
            }
        }
        // Stickers shown in the picker at 96 px and in messages at 160 px.
        let (mut old_variants, mut new_variants) = (0, 0);
        let files_before = media.usage().files;
        for n in 0..200 {
            for size in [96, 160] {
                let url = format!("{CDN}/stickers/v{n}.png?size={size}");
                let file = old
                    .path()
                    .join("discord-pictures")
                    .join(super::super::hash(&url));
                sparse(&file, 40 * KIB);
                old_variants += 1;
                let address = Address::of(&url, false);
                if media.find(address, None).map(|found| found.address.size) != Some(160) {
                    let placed = media.place(address, 40 * KIB).unwrap();
                    sparse(&placed, 40 * KIB);
                    media.kept(address, 40 * KIB);
                    new_variants += 1;
                }
            }
        }
        settle(&media);
        eprintln!(
            "200 stickers at 96 and 160 px: before {old_variants} files, now {} (from {new_variants} downloads)",
            media.usage().files - files_before
        );
        let during = walk(old.path());
        eprintln!(
            "before, during the session: {} files, {} MiB, {} of them 64 KiB or less",
            during.0,
            during.1 / 1024 / KIB,
            during.2
        );
        let started = std::time::Instant::now();
        super::super::prune(
            &old.path().join("discord-pictures"),
            256 * 1024 * KIB,
            usize::MAX,
        );
        super::super::prune(
            &old.path().join("discord-previews"),
            192 * 1024 * KIB,
            usize::MAX,
        );
        let old_start = started.elapsed();
        let after = walk(old.path());
        eprintln!(
            "before, after the next start's prune: {} files, {} MiB, {} small ({:?} to prune)",
            after.0,
            after.1 / 1024 / KIB,
            after.2,
            old_start
        );
        let now = walk(&new.path().join("discord-media"));
        let usage = media.usage();
        eprintln!(
            "now, during the session too: {} files, {} MiB, {} small; index {} entries",
            now.0,
            now.1 / 1024 / KIB,
            now.2,
            lock(&media.index).kept.len()
        );
        assert_eq!(usage.files, now.0);
        let index = lock(&media.index);
        let memory = index.kept.capacity() * (std::mem::size_of::<(u64, Kept)>() + 1);
        drop(index);
        eprintln!("index: about {} KiB in memory", memory as u64 / KIB);
        let started = std::time::Instant::now();
        let again = super::tests::media(new.path());
        again.set_login("0123456789abcdef");
        eprintln!(
            "now, a start reads the index of {} files in {:?}",
            again.usage().files,
            started.elapsed()
        );
    }

    /// Every file under `folder`.
    fn walkdir(folder: &Path) -> Vec<PathBuf> {
        let mut files = Vec::new();
        let mut folders = vec![folder.to_owned()];
        while let Some(folder) = folders.pop() {
            let Ok(entries) = std::fs::read_dir(&folder) else {
                continue;
            };
            for entry in entries.filter_map(Result::ok) {
                let path = entry.path();
                if path.is_dir() {
                    folders.push(path);
                } else if path
                    .file_name()
                    .is_some_and(|name| name != "budget" && name != "legacy-since")
                {
                    files.push(path);
                }
            }
        }
        files
    }

    #[test]
    fn sizes_fall_in_classes_four_times_as_wide() {
        assert_eq!(class(0), 0);
        assert_eq!(class(16), 1);
        assert_eq!(class(64), 1);
        assert_eq!(class(65), 2);
        assert_eq!(class(256), 2);
        assert_eq!(class(600), 3);
        assert_eq!(class(4096), 4);
        assert_eq!(
            without_size("https://x/a.webp?size=128&animated=true#view"),
            ("https://x/a.webp?animated=true#view".to_owned(), 128)
        );
        assert_eq!(
            without_size("https://x/a.png"),
            ("https://x/a.png".to_owned(), 0)
        );
        assert_eq!(parse("00000000000000ff-128"), Some((255, 128)));
        assert_eq!(parse("abc.partial"), None);
    }
}
