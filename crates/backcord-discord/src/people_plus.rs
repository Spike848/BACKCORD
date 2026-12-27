//! People plug-ins from Testcord's list, all kept on this PC and shown only
//! in BACKCORD's window: User PFP and Edit Users (an avatar and a banner of
//! your choice for anyone, yourself too), Disguise (someone shows with
//! another person's name and avatar), Friend Tags (your own tags on
//! friends, which the quick switcher finds with `&`), Streaks (the days in a
//! row you and someone wrote each other in your DM), the pronouns profiles
//! said, for User Messages Pronouns, and I Remember You (everyone and every
//! server this account met, kept in case they're lost). Discord isn't told
//! any of it. Each is off until the window turns it on.

use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
    sync::{
        Mutex, PoisonError, RwLock,
        atomic::{AtomicBool, Ordering},
    },
};

/// A list of texts by user id, kept in a file beside the cache and read
/// the first time it's asked for.
pub struct Texts {
    name: &'static str,
    texts: RwLock<Option<HashMap<u64, String>>>,
    /// The file as another BACKCORD's changes were last taken in.
    seen: crate::cache::OwnSeen,
}

/// User PFP's and Edit Users' avatars, Edit Users' banners: picture links.
pub static AVATARS: Texts = Texts::new("local-avatars.json");
pub static BANNERS: Texts = Texts::new("local-banners.json");
/// Disguise: the id of the person each shows as.
pub static DISGUISES: Texts = Texts::new("local-disguises.json");
/// Friend Tags: each friend's tags, separated by commas.
pub static TAGS: Texts = Texts::new("friend-tags.json");

impl Texts {
    const fn new(name: &'static str) -> Self {
        Self {
            name,
            texts: RwLock::new(None),
            seen: crate::cache::OwnSeen::new(),
        }
    }

    fn file(&self) -> Option<std::path::PathBuf> {
        Some(crate::cache::file()?.with_file_name(self.name))
    }

    fn loaded(&self) {
        if self
            .texts
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
        {
            return;
        }
        let read: HashMap<String, String> = self
            .file()
            .and_then(|file| crate::cache::read_own(&file))
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let mut texts = self.texts.write().unwrap_or_else(PoisonError::into_inner);
        if texts.is_none() {
            *texts = Some(
                read.into_iter()
                    .filter_map(|(user, text)| Some((user.parse().ok()?, text)))
                    .collect(),
            );
        }
    }

    /// The text kept on the user with this id, if any.
    pub fn of(&self, user: &str) -> Option<String> {
        let id: u64 = user.parse().ok()?;
        self.loaded();
        self.texts
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()?
            .get(&id)
            .cloned()
    }

    /// Every user with a text, and theirs.
    pub fn all(&self) -> Vec<(String, String)> {
        self.loaded();
        self.texts
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .flatten()
            .map(|(user, text)| (user.to_string(), text.clone()))
            .collect()
    }

    /// Keeps `text` on `user`, or forgets theirs with an empty one, and
    /// writes it to the file, alone, as another window on the folder may
    /// have written others; what's shown with them is out of date.
    pub fn set(&self, user: &str, text: &str) {
        let Ok(id) = user.parse::<u64>() else {
            return;
        };
        self.loaded();
        let text = text.trim();
        {
            let mut texts = self.texts.write().unwrap_or_else(PoisonError::into_inner);
            let texts = texts.get_or_insert_with(HashMap::new);
            if text.is_empty() {
                texts.remove(&id);
            } else {
                texts.insert(id, text.to_owned());
            }
            // With the texts held, so reading them again doesn't miss it.
            if let Some(file) = self.file() {
                let text = (!text.is_empty()).then(|| text.into());
                crate::cache::change_own(&file, None, &id.to_string(), text);
            }
        }
        changed();
    }
}

/// Takes in what another window on this folder wrote of the avatars,
/// banners, disguises and tags, whether anything; it reads the disk.
pub(crate) fn follow() -> bool {
    let mut news = false;
    for texts in [&AVATARS, &BANNERS, &DISGUISES, &TAGS] {
        let Some(file) = texts.file() else {
            continue;
        };
        news |= texts.seen.follow(&file, &texts.texts, |data, _| {
            let read: HashMap<String, String> = serde_json::from_slice(data).ok()?;
            Some(
                read.into_iter()
                    .filter_map(|(user, text)| Some((user.parse().ok()?, text)))
                    .collect(),
            )
        });
    }
    if news {
        changed();
    }
    news
}

/// Which of them are on.
static AVATARS_ON: AtomicBool = AtomicBool::new(false);
static BANNERS_ON: AtomicBool = AtomicBool::new(false);
static DISGUISE_ON: AtomicBool = AtomicBool::new(false);
static TAGS_ON: AtomicBool = AtomicBool::new(false);
static STREAKS_ON: AtomicBool = AtomicBool::new(false);
static REMEMBER_ON: AtomicBool = AtomicBool::new(false);
static BIRTHDAYS_ON: AtomicBool = AtomicBool::new(false);
/// Counts the changes to what names and avatars show, which
/// [`crate::message::Names::version`] adds in.
#[cfg(not(test))]
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

// Each test counts its own, so one test's changes don't show in another's
// [`crate::message::Names::version`].
#[cfg(test)]
thread_local! {
    static GENERATION: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[cfg(not(test))]
fn changed() {
    GENERATION.fetch_add(1, Ordering::Relaxed);
}

#[cfg(test)]
fn changed() {
    GENERATION.with(|count| count.set(count.get() + 1));
}

/// How many times what they show changed.
#[cfg(not(test))]
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

/// How many times what they show changed.
#[cfg(test)]
pub fn generation() -> u64 {
    GENERATION.with(std::cell::Cell::get)
}

/// Turns them on or off: local avatars (User PFP or Edit Users), local
/// banners (Edit Users), Disguise, Friend Tags, Streaks and I Remember You.
pub fn set_on(avatars: bool, banners: bool, disguise: bool, tags: bool, streaks: bool) {
    let was = (
        AVATARS_ON.swap(avatars, Ordering::Relaxed),
        BANNERS_ON.swap(banners, Ordering::Relaxed),
        DISGUISE_ON.swap(disguise, Ordering::Relaxed),
    );
    TAGS_ON.store(tags, Ordering::Relaxed);
    STREAKS_ON.store(streaks, Ordering::Relaxed);
    if was != (avatars, banners, disguise) {
        changed();
    }
}

pub fn set_remember(on: bool) {
    REMEMBER_ON.store(on, Ordering::Relaxed);
}

/// Birthdays, whose days the core keeps with the bookmarks' shelf.
pub fn set_birthdays(on: bool) {
    BIRTHDAYS_ON.store(on, Ordering::Relaxed);
}

pub fn birthdays_on() -> bool {
    BIRTHDAYS_ON.load(Ordering::Relaxed)
}

pub fn avatars_on() -> bool {
    AVATARS_ON.load(Ordering::Relaxed)
}

pub fn banners_on() -> bool {
    BANNERS_ON.load(Ordering::Relaxed)
}

pub fn disguise_on() -> bool {
    DISGUISE_ON.load(Ordering::Relaxed)
}

pub fn tags_on() -> bool {
    TAGS_ON.load(Ordering::Relaxed)
}

pub fn streaks_on() -> bool {
    STREAKS_ON.load(Ordering::Relaxed)
}

pub fn remember_on() -> bool {
    REMEMBER_ON.load(Ordering::Relaxed)
}

/// A picture link as written: an `https://` address with no spaces.
pub fn picture_link(text: &str) -> Option<&str> {
    let text = text.trim();
    (text.starts_with("https://") && text.len() > 8 && !text.contains(char::is_whitespace))
        .then_some(text)
}

/// The avatar shown for `user` in place of theirs, while it's on.
pub fn avatar(user: &str) -> Option<String> {
    if !avatars_on() {
        return None;
    }
    AVATARS
        .of(user)
        .and_then(|link| picture_link(&link).map(str::to_owned))
}

/// The banner shown for `user` in place of theirs, while it's on.
pub fn banner(user: &str) -> Option<String> {
    if !banners_on() {
        return None;
    }
    BANNERS
        .of(user)
        .and_then(|link| picture_link(&link).map(str::to_owned))
}

/// Disguise: the id of the person `user` shows as, while it's on.
pub fn disguise(user: &str) -> Option<String> {
    if !disguise_on() {
        return None;
    }
    DISGUISES
        .of(user)
        .map(|other| {
            other
                .trim()
                .trim_start_matches("<@")
                .trim_end_matches('>')
                .to_owned()
        })
        .filter(|other| other != user && other.parse::<u64>().is_ok())
}

/// Whether `url` is a picture chosen here for someone's avatar or banner,
/// which BACKCORD may download from wherever it is: its address was
/// written by this account. Nothing is sent with it.
pub fn picture_allowed(url: &str) -> bool {
    let chosen = |texts: &Texts| {
        texts
            .all()
            .iter()
            .any(|(_, link)| picture_link(link) == Some(url))
    };
    (avatars_on() && chosen(&AVATARS)) || (banners_on() && chosen(&BANNERS))
}

/// Friend Tags' tags as written: separated by commas, lower case, without a
/// leading `&`.
pub fn parse_tags(written: &str) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for tag in written
        .split([',', ';'])
        .map(|tag| tag.trim().trim_start_matches('&').trim().to_lowercase())
    {
        // Each once, where it's first written.
        if !tag.is_empty() && !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    tags
}

/// `user`'s tags, while Friend Tags is on.
pub fn tags(user: &str) -> Vec<String> {
    if !tags_on() {
        return Vec::new();
    }
    TAGS.of(user)
        .map(|written| parse_tags(&written))
        .unwrap_or_default()
}

/// The people with a tag starting with `query` (any case; every tagged
/// person for an empty one), with their tags, while Friend Tags is on.
pub fn tagged(query: &str) -> Vec<(String, Vec<String>)> {
    if !tags_on() {
        return Vec::new();
    }
    let query = query.trim().trim_start_matches('&').to_lowercase();
    let mut found: Vec<(String, Vec<String>)> = TAGS
        .all()
        .into_iter()
        .map(|(user, written)| (user, parse_tags(&written)))
        .filter(|(_, tags)| tags.iter().any(|tag| tag.starts_with(&query)))
        .collect();
    found.sort();
    found
}

/// Pronouns the profiles Discord sent said, by user id, for User Messages
/// Pronouns: only those of the profiles fetched since BACKCORD started.
static PRONOUNS: RwLock<Option<HashMap<u64, String>>> = RwLock::new(None);

/// Keeps what a profile Discord sent says of `user`'s pronouns.
pub fn learn_pronouns(user: &str, pronouns: Option<&str>) {
    let Ok(id) = user.parse::<u64>() else {
        return;
    };
    let mut kept = PRONOUNS.write().unwrap_or_else(PoisonError::into_inner);
    let kept = kept.get_or_insert_with(HashMap::new);
    match pronouns.map(str::trim).filter(|said| !said.is_empty()) {
        Some(said) => kept.insert(id, said.to_owned()),
        None => kept.remove(&id),
    };
}

/// `user`'s pronouns, as their profile last said.
pub fn pronouns(user: &str) -> Option<String> {
    let id: u64 = user.parse().ok()?;
    PRONOUNS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()?
        .get(&id)
        .cloned()
}

/// Streaks: the days on which this account and each person wrote in their
/// DM, by user id: the day's number (local days since 1970) and who wrote,
/// [`MINE`] and [`THEIRS`].
static DAYS: RwLock<Option<HashMap<u64, Days>>> = RwLock::new(None);
/// One person's days: each day's number and who wrote on it.
type Days = Vec<(i64, u8)>;
const MINE: u8 = 1;
const THEIRS: u8 = 2;
/// The days kept for each person, at most.
const KEPT_DAYS: usize = 400;

fn streaks_file() -> Option<std::path::PathBuf> {
    Some(crate::cache::file()?.with_file_name("dm-streaks.json"))
}

fn days_loaded() {
    if DAYS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .is_some()
    {
        return;
    }
    let read: HashMap<String, Days> = streaks_file()
        .and_then(|file| crate::cache::read_own(&file))
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let mut days = DAYS.write().unwrap_or_else(PoisonError::into_inner);
    if days.is_none() {
        *days = Some(
            read.into_iter()
                .filter_map(|(user, days)| Some((user.parse().ok()?, days)))
                .collect(),
        );
    }
}

/// The local day a moment falls on, as days since 1970.
pub fn local_day(ms: u64) -> i64 {
    use chrono::TimeZone;
    let Ok(ms) = i64::try_from(ms) else {
        return 0;
    };
    match chrono::Local.timestamp_millis_opt(ms) {
        chrono::LocalResult::Single(at) | chrono::LocalResult::Ambiguous(at, _) => at
            .date_naive()
            .signed_duration_since(chrono::NaiveDate::default())
            .num_days(),
        chrono::LocalResult::None => ms / 86_400_000,
    }
}

/// Notes a message in the one-to-one DM with `person`, sent at `ms`, by
/// this account or by them, while Streaks is on.
pub fn saw_dm(person: &str, ms: u64, own: bool) {
    if !streaks_on() {
        return;
    }
    let Ok(id) = person.parse::<u64>() else {
        return;
    };
    days_loaded();
    let day = local_day(ms);
    let who = if own { MINE } else { THEIRS };
    let kept: BTreeMap<String, Days> = {
        let mut days = DAYS.write().unwrap_or_else(PoisonError::into_inner);
        let days = days.get_or_insert_with(HashMap::new);
        let theirs = days.entry(id).or_default();
        if !mark(theirs, day, who) {
            return;
        }
        days.iter()
            .map(|(user, days)| (user.to_string(), days.clone()))
            .collect()
    };
    changed();
    if let Some(file) = streaks_file()
        && let Ok(json) = serde_json::to_vec(&kept)
    {
        crate::cache::keep_own(&file, json);
    }
}

/// Marks `who` as having written on `day`, the days in order and the
/// oldest let go past [`KEPT_DAYS`]; whether that changed them.
fn mark(days: &mut Vec<(i64, u8)>, day: i64, who: u8) -> bool {
    match days.binary_search_by_key(&day, |(kept, _)| *kept) {
        Ok(at) if days[at].1 & who == who => false,
        Ok(at) => {
            days[at].1 |= who;
            true
        }
        Err(at) => {
            days.insert(at, (day, who));
            if days.len() > KEPT_DAYS {
                days.remove(0);
            }
            true
        }
    }
}

/// How many days in a row, up to `today` or the day before (today may
/// still come), both wrote in `days`.
pub fn count_streak(days: &[(i64, u8)], today: i64) -> u32 {
    let both = |day: i64| {
        days.binary_search_by_key(&day, |(kept, _)| *kept)
            .is_ok_and(|at| days[at].1 == MINE | THEIRS)
    };
    let mut day = if both(today) { today } else { today - 1 };
    let mut count = 0;
    while both(day) {
        count += 1;
        day -= 1;
    }
    count
}

/// The streak with `person` today, while Streaks is on; none under two days.
pub fn streak(person: &str) -> Option<u32> {
    if !streaks_on() {
        return None;
    }
    let id: u64 = person.parse().ok()?;
    days_loaded();
    let today = local_day(crate::service::now_ms());
    let count = DAYS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()?
        .get(&id)
        .map(|days| count_streak(days, today))?;
    (count >= 2).then_some(count)
}

/// I Remember You: someone or a server this account met, as kept.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Remembered {
    pub name: String,
    #[serde(default)]
    pub username: Option<String>,
    /// When first and last seen, in Unix milliseconds.
    pub first: u64,
    pub last: u64,
    /// A friend, rather than someone only in a DM.
    #[serde(default)]
    pub friend: bool,
}

/// What I Remember You keeps: people and servers by id.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Memory {
    pub people: BTreeMap<String, Remembered>,
    pub servers: BTreeMap<String, Remembered>,
}

/// The ids last noted, so the same lists aren't written again.
static NOTED: RwLock<u64> = RwLock::new(0);

/// I Remember You's file.
pub fn memory_file() -> Option<std::path::PathBuf> {
    Some(crate::cache::file()?.with_file_name("i-remember-you.json"))
}

/// What I Remember You kept.
pub fn memory() -> Memory {
    memory_file()
        .map(|file| memory_in(&file))
        .unwrap_or_default()
}

fn memory_in(file: &Path) -> Memory {
    crate::cache::read_own(file)
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Adds those met to `memory`: each person as (id, name, username,
/// friend) and each server as (id, name), at `now`; whether it changed.
pub fn remember(
    memory: &mut Memory,
    people: &[(String, String, Option<String>, bool)],
    servers: &[(String, String)],
    now: u64,
) -> bool {
    let mut changed = false;
    let mut meet = |kept: &mut BTreeMap<String, Remembered>,
                    id: &str,
                    name: &str,
                    username: Option<&str>,
                    friend: bool| {
        let entry = kept.entry(id.to_owned()).or_insert_with(|| {
            changed = true;
            Remembered {
                first: now,
                ..Remembered::default()
            }
        });
        let fresh = Remembered {
            name: name.to_owned(),
            username: username
                .map(str::to_owned)
                .or_else(|| entry.username.clone()),
            first: entry.first,
            // Seen again on a later day: a day's sightings are one.
            last: if now.saturating_sub(entry.last) > 86_400_000 {
                now
            } else {
                entry.last
            },
            friend: friend || entry.friend,
        };
        if *entry != fresh {
            *entry = fresh;
            changed = true;
        }
    };
    for (id, name, username, friend) in people {
        meet(&mut memory.people, id, name, username.as_deref(), *friend);
    }
    for (id, name) in servers {
        meet(&mut memory.servers, id, name, None, false);
    }
    changed
}

/// I Remember You: keeps the people and servers this account has now, as
/// [`remember`] takes them, while it's on; the file is written only when
/// something new is met, on a thread of its own: this is called on the
/// window's, which a busy disk would hold.
pub fn note(people: &[(String, String, Option<String>, bool)], servers: &[(String, String)]) {
    use std::hash::{Hash, Hasher};
    if !remember_on() {
        return;
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (people, servers, crate::service::now_ms() / 86_400_000).hash(&mut hasher);
    let print = hasher.finish();
    {
        let mut noted = NOTED.write().unwrap_or_else(PoisonError::into_inner);
        if *noted == print {
            return;
        }
        *noted = print;
    }
    let Some(file) = memory_file() else {
        return;
    };
    drop(note_soon(file, people.to_vec(), servers.to_vec()));
}

/// Whom and which servers a snapshot had, as [`remember`] takes them.
type Met = (
    Vec<(String, String, Option<String>, bool)>,
    Vec<(String, String)>,
);

/// What was met and isn't in the file yet, the oldest first.
static MET: Mutex<Vec<Met>> = Mutex::new(Vec::new());
/// Held while the file is changed.
static CHANGING: Mutex<()> = Mutex::new(());

/// Adds `people` and `servers` to `file` on a thread of its own.
fn note_soon(
    file: std::path::PathBuf,
    people: Vec<(String, String, Option<String>, bool)>,
    servers: Vec<(String, String)>,
) -> Option<std::thread::JoinHandle<()>> {
    MET.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((people, servers));
    std::thread::Builder::new()
        .name("backcord-remember".into())
        .spawn(move || keep_met(&file))
        .inspect_err(|error| tracing::warn!(%error, "could not keep I Remember You's list"))
        .ok()
}

/// Puts what was met in `file`, one thread at a time.
fn keep_met(file: &Path) {
    let _changing = CHANGING.lock().unwrap_or_else(PoisonError::into_inner);
    let met = std::mem::take(&mut *MET.lock().unwrap_or_else(PoisonError::into_inner));
    // Another thread put this one's in with its own.
    if met.is_empty() {
        return;
    }
    let mut kept = memory_in(file);
    let mut changed = false;
    for (people, servers) in &met {
        changed |= remember(&mut kept, people, servers, crate::service::now_ms());
    }
    if changed
        && let Ok(json) = serde_json::to_vec_pretty(&kept)
        && let Err(error) = crate::cache::write_own(file, &json)
    {
        tracing::warn!(%error, "could not keep I Remember You's list");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_streak_counts_the_days_both_wrote_in_a_row() {
        let mut days = Vec::new();
        for day in [10, 11, 12] {
            assert!(mark(&mut days, day, MINE));
            assert!(mark(&mut days, day, THEIRS));
        }
        assert!(!mark(&mut days, 12, MINE), "once a day");
        assert_eq!(count_streak(&days, 12), 3);
        // Today may still come: yesterday's streak holds.
        assert_eq!(count_streak(&days, 13), 3);
        assert_eq!(count_streak(&days, 14), 0, "a day missed");
        // Only one of them wrote today: it doesn't count yet.
        mark(&mut days, 13, MINE);
        assert_eq!(count_streak(&days, 13), 3);
        mark(&mut days, 13, THEIRS);
        assert_eq!(count_streak(&days, 13), 4);
        // Out of order, and kept in order.
        mark(&mut days, 5, MINE);
        assert_eq!(days.first(), Some(&(5, MINE)));
    }

    #[test]
    fn tags_are_read_in_lower_case_without_their_ampersand() {
        assert_eq!(
            parse_tags(" School, &Gaming ,, irl;"),
            ["school", "gaming", "irl"]
        );
        assert_eq!(parse_tags("school, irl, &School"), ["school", "irl"]);
        assert!(parse_tags(" , ").is_empty());
    }

    #[test]
    fn only_links_written_here_are_pictures() {
        assert_eq!(
            picture_link(" https://i.imgur.com/a.gif "),
            Some("https://i.imgur.com/a.gif")
        );
        assert_eq!(picture_link("http://x/a.png"), None);
        assert_eq!(picture_link("https://a b"), None);
        set_on(true, true, true, true, false);
        AVATARS.set("901", "https://example.com/me.gif");
        assert_eq!(avatar("901").as_deref(), Some("https://example.com/me.gif"));
        assert!(picture_allowed("https://example.com/me.gif"));
        assert!(!picture_allowed("https://example.com/other.gif"));
        DISGUISES.set("901", "<@902>");
        assert_eq!(disguise("901").as_deref(), Some("902"));
        DISGUISES.set("903", "903");
        assert_eq!(disguise("903"), None, "not as oneself");
        let before = generation();
        AVATARS.set("901", "");
        assert!(generation() > before);
        assert_eq!(avatar("901"), None);
    }

    /// The window's thread read and wrote the file itself, as a friend or a
    /// server came: a busy disk held the whole window.
    #[test]
    fn i_remember_you_never_waits_for_the_disk() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("i-remember-you.json");
        let person = |id: &str| (id.to_owned(), format!("Person {id}"), None, true);
        // The disk is busy with the last write.
        let busy = CHANGING.lock().unwrap();
        let first = note_soon(file.clone(), vec![person("1")], Vec::new());
        let second = note_soon(file.clone(), vec![person("2")], Vec::new());
        assert!(!file.exists(), "it came back before anything was written");
        drop(busy);
        for thread in [first, second].into_iter().flatten() {
            thread.join().unwrap();
        }
        let kept = memory_in(&file);
        assert_eq!(kept.people.keys().collect::<Vec<_>>(), ["1", "2"]);
    }

    #[test]
    fn i_remember_you_adds_and_never_forgets() {
        let mut memory = Memory::default();
        let people = [(
            "1".to_owned(),
            "Ann".to_owned(),
            Some("ann".to_owned()),
            true,
        )];
        let servers = [("10".to_owned(), "Rust".to_owned())];
        assert!(remember(&mut memory, &people, &servers, 1000));
        assert!(
            !remember(&mut memory, &people, &servers, 2000),
            "the same day"
        );
        assert!(!remember(&mut memory, &[], &[], 3000));
        assert_eq!(memory.people["1"].name, "Ann");
        assert!(memory.people["1"].friend);
        // Renamed, and no longer a friend: the new name, still remembered.
        let renamed = [("1".to_owned(), "Annie".to_owned(), None, false)];
        assert!(remember(&mut memory, &renamed, &[], 4000));
        let ann = &memory.people["1"];
        assert_eq!(
            (ann.name.as_str(), ann.username.as_deref()),
            ("Annie", Some("ann"))
        );
        assert_eq!(ann.first, 1000);
        assert_eq!(memory.servers["10"].name, "Rust");
    }
}
