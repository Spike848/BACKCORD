//! Backy Scanner's Mutual Scanner, off unless turned on: for the servers
//! chosen, the members BACKCORD already holds who share mutual friends or
//! other servers with this account, from what it already has: the members
//! the gateway and the member lists sent (`Names::known_members`, which
//! Mutual Server Members reads too), the friends list, and the mutual
//! servers and friends of each profile opened while it's on, and of the
//! profiles BACKCORD kept on disk from before (`cache::kept_profiles`),
//! read once as it starts. It asks Discord for nothing by itself, no
//! profile and no member list; a match's Load profile opens that one
//! person's profile as clicking their name does, and it gets fuller as
//! more profiles are opened.
//!
//! What profiles said and each run (when, which servers, how many matched)
//! stay in memory and on disk, encrypted for the login
//! (`backcord_discord::cache::mutual_scanner`); nothing is uploaded.
//! `Application::mutual_scan` gathers the members and [`scan`] picks the
//! matches.

use std::{
    collections::{HashMap, HashSet},
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use backcord_discord::{
    cache::{self, FilesOf, Halves},
    service::Snapshot,
};
use serde::{Deserialize, Serialize};

use crate::left_account::Turns;

/// The most profiles remembered: the longest since opened go first.
pub const MOST_PROFILES: usize = 5_000;
/// The most runs kept: the oldest go first.
pub const MOST_RUNS: usize = 50;
/// How long changes rest before they're written: one write for a burst.
const SAVE_AFTER: Duration = Duration::from_secs(2);
/// The most profiles written beside the whole before it's written again.
const LATEST: usize = 250;

/// What a profile opened said this account shares with someone: servers
/// and friends, each by id and name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Learned {
    pub servers: Vec<(String, String)>,
    pub friends: Vec<(String, String)>,
    /// When, in Unix milliseconds.
    pub at: u64,
}

/// A scan done.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    /// When, in Unix milliseconds.
    pub at: u64,
    /// The servers scanned, by name.
    pub servers: Vec<String>,
    pub matches: usize,
}

/// What a scan leaves out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// Bots are listed too.
    pub bots: bool,
    /// Friends already are left out.
    pub skip_friends: bool,
}

/// A member of a server scanned, as BACKCORD already holds them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Member {
    pub id: String,
    /// The first server scanned they're in, by id: the server their
    /// profile opens for.
    pub guild: String,
    pub name: String,
    pub avatar: Option<String>,
    pub bot: bool,
    /// A friend of this account's already.
    pub friend: bool,
    /// The servers of this account's they're known members of, by id and
    /// name.
    pub servers: Vec<(String, String)>,
}

/// Someone a scan found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Match {
    pub id: String,
    /// The first server scanned they're in, by id.
    pub guild: String,
    pub name: String,
    pub avatar: Option<String>,
    /// The servers in common, by name.
    pub servers: Vec<String>,
    /// The mutual friends, by name, once their profile was opened; none
    /// before.
    pub friends: Option<Vec<String>>,
    pub bot: bool,
    pub friend: bool,
}

/// The matches among `members`: those who share another server beyond
/// one, or a mutual friend, as the cache and the profiles `learned` say,
/// in the order of their names.
pub fn scan(
    members: Vec<Member>,
    learned: &HashMap<String, Learned>,
    options: Options,
) -> Vec<Match> {
    let mut found: Vec<Match> = members
        .into_iter()
        .filter(|member| (options.bots || !member.bot) && !(options.skip_friends && member.friend))
        .filter_map(|member| {
            let profile = learned.get(&member.id);
            let mut servers = member.servers;
            for (id, name) in profile.into_iter().flat_map(|profile| &profile.servers) {
                if !servers.iter().any(|(known, _)| known == id) {
                    servers.push((id.clone(), name.clone()));
                }
            }
            let friends: Option<Vec<String>> = profile.map(|profile| {
                profile
                    .friends
                    .iter()
                    .map(|(_, name)| name.clone())
                    .collect()
            });
            let shared = friends.as_ref().is_some_and(|friends| !friends.is_empty());
            (servers.len() > 1 || shared).then(|| Match {
                servers: servers.into_iter().map(|(_, name)| name).collect(),
                friends,
                id: member.id,
                guild: member.guild,
                name: member.name,
                avatar: member.avatar,
                bot: member.bot,
                friend: member.friend,
            })
        })
        .collect();
    found.sort_by_cached_key(|found| found.name.to_lowercase());
    found
}

/// What's kept: the profiles' mutuals by user id, and the runs, oldest
/// first. On disk it's whole, or the runs and the profiles learned since it
/// was, which name the whole one they go with.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Kept {
    learned: HashMap<String, Learned>,
    runs: Vec<Run>,
    /// How often it was written whole.
    #[serde(default)]
    stamp: u64,
    /// The profiles the whole on disk hasn't as they are.
    #[serde(skip)]
    fresh: HashSet<String>,
    /// The whole on disk isn't this one's.
    #[serde(skip)]
    rewrite: bool,
    /// A run it hasn't was noted, or some of this is only apart.
    #[serde(skip)]
    apart: bool,
}

/// What a write puts on disk.
#[derive(Debug, PartialEq, Eq)]
enum Part {
    Whole(Kept),
    Latest(Kept),
}

impl Part {
    /// Writes it among the files of the login `of`; whether it's kept.
    fn keep(&self, of: &FilesOf) -> bool {
        match self {
            Self::Whole(kept) => Halves::MutualScanner.keep_whole(kept, of),
            Self::Latest(changes) => Halves::MutualScanner.keep_latest(Some(changes), of),
        }
    }
}

impl Kept {
    /// What's kept as it was on disk: the whole, with what changed since on
    /// top, unless the whole was written after it.
    fn read(whole: Option<Self>, latest: Option<Self>) -> Self {
        // A BACKCORD before 1.9.9 wrote it, without a stamp.
        if whole.as_ref().is_some_and(|whole| whole.stamp == 0)
            && latest.as_ref().is_some_and(|latest| latest.stamp > 0)
        {
            return Self::read_older(whole, latest);
        }
        let mut kept = whole.unwrap_or_default();
        kept.apart = latest.is_some();
        if let Some(latest) = latest.filter(|latest| latest.stamp >= kept.stamp) {
            // The one it goes with isn't there.
            kept.rewrite = latest.stamp > kept.stamp;
            kept.stamp = latest.stamp;
            kept.runs = latest.runs;
            for (user, learned) in latest.learned {
                kept.put(user, learned);
            }
        }
        kept
    }

    /// As [`Self::read`], the whole written after the changes by a BACKCORD
    /// before 1.9.9, which neither read nor deleted them: what either says is
    /// kept, each profile as it was opened last.
    fn read_older(whole: Option<Self>, latest: Option<Self>) -> Self {
        let mut kept = whole.unwrap_or_default();
        let latest = latest.unwrap_or_default();
        kept.stamp = kept.stamp.max(latest.stamp);
        kept.rewrite = true;
        for run in latest.runs {
            if !kept.runs.contains(&run) {
                kept.runs.push(run);
            }
        }
        kept.runs.sort_by_key(|run| run.at);
        let over = kept.runs.len().saturating_sub(MOST_RUNS);
        kept.runs.drain(..over);
        for (user, learned) in latest.learned {
            let known = kept.learned.get(&user);
            if known.is_none_or(|known| known.at < learned.at) {
                kept.put(user, learned);
            }
        }
        kept
    }

    /// Empties it. How often it was written goes on: changes still on disk are
    /// older than the next whole, and stay out.
    fn empty(&mut self) {
        *self = Self {
            stamp: self.stamp,
            rewrite: true,
            ..Self::default()
        };
    }

    /// Has the next write be the whole if it hasn't some of this yet; whether
    /// that is so.
    fn fold(&mut self) -> bool {
        self.rewrite |= self.apart || !self.fresh.is_empty();
        self.rewrite
    }

    /// Keeps what a profile said, the longest since opened going past
    /// [`MOST_PROFILES`].
    fn put(&mut self, user: String, learned: Learned) {
        if self.learned.len() >= MOST_PROFILES
            && !self.learned.contains_key(&user)
            && let Some(oldest) = self
                .learned
                .iter()
                .min_by_key(|(_, known)| known.at)
                .map(|(id, _)| id.clone())
        {
            self.learned.remove(&oldest);
            self.fresh.remove(&oldest);
        }
        self.fresh.insert(user.clone());
        self.learned.insert(user, learned);
    }

    /// What's to be written now: only what changed, unless that's more than
    /// [`LATEST`] profiles. A whole counts as written from here on.
    fn part(&mut self) -> Part {
        if !self.rewrite && self.fresh.len() <= LATEST {
            self.apart = true;
            let fresh = |user: &String| Some((user.clone(), self.learned.get(user)?.clone()));
            return Part::Latest(Self {
                learned: self.fresh.iter().filter_map(fresh).collect(),
                runs: self.runs.clone(),
                stamp: self.stamp,
                ..Self::default()
            });
        }
        self.stamp += 1;
        self.fresh.clear();
        self.rewrite = false;
        self.apart = false;
        Part::Whole(self.clone())
    }
}

struct Store {
    kept: Kept,
    owner: Option<String>,
}

static STORE: Mutex<Option<Store>> = Mutex::new(None);
/// Whose turn it is to write it, and what the accounts left had to;
/// [`STORE`] isn't held meanwhile, which the window reads.
static TURNS: Turns<(Part, FilesOf)> = Turns::new(
    |(part, of)| part.keep(of),
    |(_, first), (_, then)| first.same_login(then),
);
static VERSION: AtomicU64 = AtomicU64::new(0);
static SAVING: AtomicBool = AtomicBool::new(false);
/// Mutual Scanner is on, as Settings say: off unless turned on.
static ON: crate::shared::Shared<bool> = crate::shared::Shared::<bool>::new(false);
static ASKED: Mutex<Option<String>> = Mutex::new(None);

#[cfg(feature = "test-fixtures")]
thread_local! {
    /// This thread changed what's kept: a test that leaves its account
    /// doesn't drop what another going on beside it learned.
    static CHANGED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn with<T>(act: impl FnOnce(&mut Kept) -> T) -> T {
    let mut store = STORE.lock().unwrap_or_else(PoisonError::into_inner);
    let store = store.get_or_insert_with(|| Store {
        kept: Kept::default(),
        owner: None,
    });
    act(&mut store.kept)
}

pub fn on() -> bool {
    ON.load()
}

/// Turns it on or off, as Settings' switch does.
pub fn set_on(on: bool) {
    ON.store(on);
}

/// Counts the changes to what's kept.
pub fn version() -> u64 {
    VERSION.load(Ordering::Relaxed)
}

/// Keeps what `user`'s profile, opened, says this account shares with
/// them: servers and friends, by id and name. The core calls it while
/// Mutual Scanner is on.
pub fn learn(user: &str, servers: Vec<(String, String)>, friends: Vec<(String, String)>) {
    if user.parse::<u64>().is_err() {
        return;
    }
    let learned = Learned {
        servers,
        friends,
        at: crate::clock::now_ms(),
    };
    let new = with(|kept| {
        let same = kept.learned.get(user).is_some_and(|known| {
            known.servers == learned.servers && known.friends == learned.friends
        });
        if same {
            return false;
        }
        kept.put(user.to_owned(), learned);
        true
    });
    if new {
        changed();
    }
}

/// Reads the profiles' mutuals, as [`scan`] takes them.
pub fn with_learned<T>(act: impl FnOnce(&HashMap<String, Learned>) -> T) -> T {
    with(|kept| act(&kept.learned))
}

/// How many profiles' mutuals are known.
pub fn profiles() -> usize {
    with(|kept| kept.learned.len())
}

/// What each profile said, by user id, the latest learned first: the
/// page's profile cache.
pub fn learned() -> Vec<(String, Learned)> {
    let mut learned: Vec<(String, Learned)> = with(|kept| {
        kept.learned
            .iter()
            .map(|(user, known)| (user.clone(), known.clone()))
            .collect()
    });
    learned.sort_by(|a, b| b.1.at.cmp(&a.1.at).then_with(|| a.0.cmp(&b.0)));
    learned
}

/// Keeps what profiles kept from before said, for those not learned
/// already: a profile opened since says more. Past [`MOST_PROFILES`] the
/// rest are left out. How many were taken.
pub fn learn_kept(found: impl IntoIterator<Item = (String, Learned)>) -> usize {
    let taken = with(|kept| {
        let mut taken = 0;
        for (user, learned) in found {
            if kept.learned.len() >= MOST_PROFILES {
                break;
            }
            if user.parse::<u64>().is_ok() && !kept.learned.contains_key(&user) {
                kept.put(user, learned);
                taken += 1;
            }
        }
        taken
    });
    if taken > 0 {
        changed();
    }
    taken
}

/// What the profiles kept on disk say this account shares with each, the
/// servers by name as `servers` (id to name) has them: one per person,
/// their profiles in servers and outside any together.
fn kept_profiles(servers: &HashMap<String, String>) -> HashMap<String, Learned> {
    let mut found: HashMap<String, Learned> = HashMap::new();
    let at = crate::clock::now_ms();
    cache::kept_profiles(|user, profile| {
        let learned = found.entry(user.to_owned()).or_insert_with(|| Learned {
            at,
            ..Learned::default()
        });
        merge_profile(learned, &profile, servers);
    });
    found
}

/// Adds what `profile` says to `learned`: its mutual servers this account
/// knows, and its mutual friends, each once.
fn merge_profile(
    learned: &mut Learned,
    profile: &backcord_discord::profile::Profile,
    servers: &HashMap<String, String>,
) {
    for mutual in &profile.mutual_servers {
        if let Some(name) = servers.get(&mutual.id)
            && !learned.servers.iter().any(|(id, _)| *id == mutual.id)
        {
            learned.servers.push((mutual.id.clone(), name.clone()));
        }
    }
    for friend in &profile.mutual_friends {
        if !learned.friends.iter().any(|(id, _)| *id == friend.id) {
            learned
                .friends
                .push((friend.id.clone(), friend.name.clone()));
        }
    }
}

/// What an export read in gave: its members, as [`scan`] takes them, and
/// how many had a profile whose mutuals were kept.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Imported {
    pub members: Vec<Member>,
    pub profiles: usize,
}

/// Reads a Member Export file's JSON, as Member Export writes it
/// (`tool_plugins.rs`): each member's id, names, avatar, bot and server,
/// and, when Include profiles fetched their profile, the servers (`mutual_servers`,
/// by id) and friends (`mutual_friends`) they share with this account,
/// which are kept as a profile opened's are. `servers` names the servers
/// this account knows, by id; `friends` are its friends. It asks Discord
/// for nothing.
pub fn import(
    text: &str,
    servers: &HashMap<String, String>,
    friends: &std::collections::HashSet<String>,
) -> Result<Imported, String> {
    let list: Vec<serde_json::Value> =
        serde_json::from_str(text).map_err(|error| format!("not a Member Export file: {error}"))?;
    let named = |id: &str| -> (String, String) {
        let name = servers.get(id).cloned().unwrap_or_else(|| id.to_owned());
        (id.to_owned(), name)
    };
    let mut imported = Imported::default();
    for entry in &list {
        let Some(id) = entry["id"].as_str().filter(|id| id.parse::<u64>().is_ok()) else {
            continue;
        };
        let guild = entry["server_id"].as_str().unwrap_or_default().to_owned();
        // A server this account doesn't know is left out, as a kept
        // profile's is.
        let mutual_servers: Vec<(String, String)> = entry["mutual_servers"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|server| server.as_str())
            .filter(|server| servers.contains_key(*server))
            .map(named)
            .collect();
        let mutual_friends: Vec<(String, String)> = entry["mutual_friends"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|friend| {
                let id = friend["id"].as_str()?;
                Some((
                    id.to_owned(),
                    friend["name"].as_str().unwrap_or(id).to_owned(),
                ))
            })
            .collect();
        // A member whose profile didn't come has neither: nothing known.
        if entry["mutual_servers"].is_array() || entry["mutual_friends"].is_array() {
            learn(id, mutual_servers, mutual_friends);
            imported.profiles += 1;
        }
        let name = entry["display_name"]
            .as_str()
            .or_else(|| entry["username"].as_str())
            .unwrap_or(id)
            .to_owned();
        imported.members.push(Member {
            id: id.to_owned(),
            servers: (!guild.is_empty())
                .then(|| named(&guild))
                .into_iter()
                .collect(),
            guild,
            name,
            avatar: entry["avatar"].as_str().map(str::to_owned),
            bot: entry["bot"].as_bool().unwrap_or(false),
            friend: friends.contains(id),
        });
    }
    Ok(imported)
}

/// The runs, the newest first.
pub fn runs() -> Vec<Run> {
    with(|kept| kept.runs.iter().rev().cloned().collect())
}

/// Keeps a run; the oldest past [`MOST_RUNS`] go.
pub fn note_run(run: Run) {
    with(|kept| {
        kept.runs.push(run);
        kept.apart = true;
        let over = kept.runs.len().saturating_sub(MOST_RUNS);
        kept.runs.drain(..over);
    });
    changed();
}

/// Forgets the runs and what profiles said, on disk too.
pub fn clear() {
    with(Kept::empty);
    VERSION.fetch_add(1, Ordering::Relaxed);
    if let Some(of) = FilesOf::now() {
        backcord_discord::threads::on_its_own("backcord-mutual-clear", move || {
            {
                let _writing = TURNS.turn();
                TURNS.let_go_of(&of);
                Halves::MutualScanner.delete(&of);
                // Those learned meanwhile may have been written, and gone.
                with(|kept| kept.rewrite = true);
            }
            // Written over, should a file not have let itself be deleted.
            changed();
        });
    }
}

/// Takes in a Discord snapshot: whose account it is, to read what's kept
/// for it.
pub fn observe(snapshot: &Snapshot) {
    if !on() {
        return;
    }
    let Some(me) = snapshot.user_id.as_deref() else {
        return;
    };
    let mut asked = ASKED.lock().unwrap_or_else(PoisonError::into_inner);
    if asked.as_deref() == Some(me) || !cache::keeps_files() {
        return;
    }
    *asked = Some(me.to_owned());
    let me = me.to_owned();
    let servers: HashMap<String, String> = snapshot
        .servers
        .iter()
        .map(|marked| (marked.server.id.clone(), marked.server.name.clone()))
        .collect();
    backcord_discord::threads::on_its_own("backcord-mutual-read", move || {
        let session = cache::current_session();
        load(&me);
        // The profiles opened before it was on, as BACKCORD kept them. They
        // take a while to read: an account left meanwhile has no more to learn.
        let found = kept_profiles(&servers);
        let mut asked = ASKED.lock().unwrap_or_else(PoisonError::into_inner);
        let now = cache::current_session();
        if crate::send_trail::still_asked(&mut asked, &me, session, now) {
            learn_kept(found);
        }
    });
}

/// Reads what's kept for the account `me`, unless it was; what was learned
/// meanwhile goes on top. Another account's goes.
fn load(me: &str) {
    let session = cache::current_session();
    // Left and signed in again: what was still to write is read too.
    drop(TURNS.turn());
    let halves = Halves::MutualScanner;
    let older = halves.whole_is_newer();
    let (whole, latest): (Option<Kept>, Option<Kept>) =
        (cache::mutual_scanner(), cache::mutual_scanner_latest());
    // What was written apart goes in the whole at once, when BACKCORD ended
    // without closing; and one without a stamp gets it.
    let fold = halves.all_read([whole.is_some(), latest.is_some()])
        && (latest.is_some() || whole.as_ref().is_some_and(|whole| whole.stamp == 0));
    let mut read = if older && whole.as_ref().is_some_and(|whole| whole.stamp == 0) {
        Kept::read_older(whole, latest)
    } else {
        Kept::read(whole, latest)
    };
    read.rewrite |= fold;
    {
        let mut asked = ASKED.lock().unwrap_or_else(PoisonError::into_inner);
        let now = cache::current_session();
        if !crate::send_trail::still_asked(&mut asked, me, session, now) {
            return;
        }
        let mut store = STORE.lock().unwrap_or_else(PoisonError::into_inner);
        let store = store.get_or_insert_with(|| Store {
            kept: Kept::default(),
            owner: None,
        });
        if store.owner.as_deref() == Some(me) {
            return;
        }
        let caught = std::mem::replace(&mut store.kept, read);
        if store.owner.is_none() {
            for (user, learned) in caught.learned {
                store.kept.put(user, learned);
            }
            store.kept.apart |= !caught.runs.is_empty();
            store.kept.runs.extend(caught.runs);
        }
        store.owner = Some(me.to_owned());
    }
    VERSION.fetch_add(1, Ordering::Relaxed);
    if fold {
        write();
    }
}

/// Writes what's kept and lets go of it, as BACKCORD leaves its account: a
/// write still waiting would keep it as the next account's. It's written on
/// another thread, as that account's whoever is linked by then.
pub(crate) fn leave_account() {
    // First, so one still being read isn't put here after.
    *ASKED.lock().unwrap_or_else(PoisonError::into_inner) = None;
    {
        #[cfg(feature = "test-fixtures")]
        let ours = CHANGED.get();
        #[cfg(not(feature = "test-fixtures"))]
        let ours = true;
        let left = STORE
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take_if(|store| store.owner.is_some() || ours);
        if let Some(mut left) = left.filter(|left| left.owner.is_some())
            && left.kept.fold()
            && let Some(of) = FilesOf::now()
        {
            TURNS.leave((left.kept.part(), of), "backcord-mutual-left");
        }
    }
    VERSION.fetch_add(1, Ordering::Relaxed);
}

fn changed() {
    #[cfg(feature = "test-fixtures")]
    CHANGED.set(true);
    VERSION.fetch_add(1, Ordering::Relaxed);
    if !cache::keeps_files() {
        return;
    }
    if !SAVING.swap(true, Ordering::AcqRel) {
        let started = backcord_discord::threads::on_its_own("backcord-mutual-save", || {
            std::thread::sleep(SAVE_AFTER);
            SAVING.store(false, Ordering::Release);
            write();
        });
        if !started {
            SAVING.store(false, Ordering::Release);
        }
    }
}

/// Writes what the whole on disk hasn't into it at once, as BACKCORD closes: the
/// next BACKCORD may be one that reads nothing else.
pub fn flush() {
    save(true);
}

/// Writes what changed of what's kept.
fn write() {
    save(false);
}

/// Writes what changed of what's kept, unless it wasn't read yet. To `fold`
/// is to write all of it when some isn't in the whole, and nothing otherwise.
fn save(fold: bool) {
    let _writing = TURNS.turn();
    let taken = {
        let mut store = STORE.lock().unwrap_or_else(PoisonError::into_inner);
        // Whose it is, while it's the store's: left from here on, it's still
        // written as that login's.
        FilesOf::now().and_then(|of| {
            let store = store.as_mut().filter(|store| store.owner.is_some())?;
            (!fold || store.kept.fold()).then(|| (store.kept.part(), of, store.owner.clone()))
        })
    };
    let Some((part, of, owner)) = taken else {
        return;
    };
    if part.keep(&of) {
        TURNS.let_go_of(&of);
        return;
    }
    let mut store = STORE.lock().unwrap_or_else(PoisonError::into_inner);
    match store.as_mut().filter(|store| store.owner == owner) {
        Some(store) => store.kept.rewrite = true,
        // Left meanwhile, nobody else has it any more.
        None => TURNS.put_back((part, of), "backcord-mutual-left"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(id: &str, servers: &[&str]) -> Member {
        Member {
            id: id.into(),
            name: format!("Member {id}"),
            servers: servers
                .iter()
                .map(|server| ((*server).to_owned(), format!("Server {server}")))
                .collect(),
            ..Member::default()
        }
    }

    /// Each profile opened wrote all 5,000 again, with them locked meanwhile.
    #[test]
    fn only_what_was_learned_since_is_written() {
        let learned = |at: u64| Learned {
            at,
            ..Learned::default()
        };
        let mut kept = Kept::default();
        for user in 0..MOST_PROFILES as u64 {
            kept.put(user.to_string(), learned(user));
        }
        let Part::Whole(whole) = kept.part() else {
            panic!("past so many, all of it");
        };
        // Someone new, for whom the oldest goes; someone opened again.
        kept.put("9000".into(), learned(9000));
        kept.put("7".into(), learned(9001));
        kept.runs.push(Run {
            at: 9002,
            ..Run::default()
        });
        let Part::Latest(latest) = kept.part() else {
            panic!("only what changed");
        };
        assert_eq!(latest.learned.len(), 2);
        // On disk and back, as serde writes them.
        let disk = |kept: &Kept| -> Kept {
            serde_json::from_str(&serde_json::to_string(kept).unwrap()).unwrap()
        };
        let mut read = Kept::read(Some(disk(&whole)), Some(disk(&latest)));
        assert_eq!(read.learned, kept.learned);
        assert_eq!(read.runs, kept.runs);
        assert_eq!(read.part(), Part::Latest(latest.clone()), "still to go");
        // Changes a later whole has already are left out.
        read.rewrite = true;
        let Part::Whole(newer) = read.part() else {
            panic!("all of it");
        };
        let emptied = Kept {
            runs: vec![],
            ..newer
        };
        assert!(
            Kept::read(Some(emptied), Some(latest.clone()))
                .runs
                .is_empty()
        );
        // And without the whole, they're what's left.
        assert_eq!(Kept::read(None, Some(latest)).learned.len(), 2);
    }

    /// BACKCORD 1.9.8 knows only the whole: started in between, it writes that
    /// anew, without a stamp, beside changes it never saw.
    #[test]
    fn what_changed_goes_in_the_whole_and_outlives_an_older_backcord() {
        let learned = |at: u64| Learned {
            at,
            ..Learned::default()
        };
        let run = |at: u64| Run {
            at,
            ..Run::default()
        };
        let mut kept = Kept::default();
        assert!(!kept.fold(), "nothing to write");
        kept.put("1".into(), learned(1));
        assert!(matches!(kept.part(), Part::Latest(_)));
        // As BACKCORD closes, all goes in the whole.
        assert!(kept.fold());
        let Part::Whole(whole) = kept.part() else {
            panic!("all of it");
        };
        assert!(whole.learned.contains_key("1"));
        assert!(!kept.fold(), "it's all there");
        kept.put("2".into(), learned(2));
        kept.runs.push(run(2));
        let Part::Latest(latest) = kept.part() else {
            panic!("only what changed");
        };
        let mut older = Kept { stamp: 0, ..whole };
        older.learned.insert("3".into(), learned(3));
        older.runs.push(run(3));
        let mut read = Kept::read(Some(older), Some(latest.clone()));
        assert_eq!(read.learned.len(), 3);
        let runs: Vec<u64> = read.runs.iter().map(|run| run.at).collect();
        assert_eq!(runs, [2, 3]);
        assert!(matches!(read.part(), Part::Whole(whole) if whole.stamp > latest.stamp));
        // Emptied, changes still on disk stay out.
        kept.empty();
        let Part::Whole(emptied) = kept.part() else {
            panic!("all of it");
        };
        let read = Kept::read(Some(emptied), Some(latest));
        assert!(read.learned.is_empty());
    }

    #[test]
    fn only_members_with_mutuals_match_as_the_options_say() {
        let lone = member("1", &["10"]);
        let two_servers = member("2", &["10", "20"]);
        let befriended = member("3", &["10"]);
        let bot = Member {
            bot: true,
            ..member("4", &["10", "20"])
        };
        let friend = Member {
            friend: true,
            ..member("5", &["10", "20"])
        };
        let learned = HashMap::from([
            (
                "3".to_owned(),
                Learned {
                    friends: vec![("9".into(), "Nia".into())],
                    ..Learned::default()
                },
            ),
            (
                "1".to_owned(),
                Learned {
                    servers: vec![("10".into(), "Server 10".into())],
                    ..Learned::default()
                },
            ),
        ]);
        let members = || {
            vec![
                lone.clone(),
                two_servers.clone(),
                befriended.clone(),
                bot.clone(),
                friend.clone(),
            ]
        };
        let ids = |found: Vec<Match>| found.into_iter().map(|found| found.id).collect::<Vec<_>>();
        assert_eq!(
            ids(scan(members(), &learned, Options::default())),
            ["2", "3", "5"],
            "1 shares only the server scanned; bots are left out"
        );
        let with_bots = Options {
            bots: true,
            ..Options::default()
        };
        assert_eq!(
            ids(scan(members(), &learned, with_bots)),
            ["2", "3", "4", "5"]
        );
        let no_friends = Options {
            skip_friends: true,
            ..Options::default()
        };
        assert_eq!(ids(scan(members(), &learned, no_friends)), ["2", "3"]);
        let found = scan(members(), &learned, Options::default());
        assert_eq!(found[1].friends.as_deref(), Some(&["Nia".to_owned()][..]));
        assert_eq!(
            found[0].friends, None,
            "unknown until the profile is opened"
        );
        assert_eq!(found[0].servers, ["Server 10", "Server 20"]);
        assert!(found[2].friend);
    }

    #[test]
    fn kept_profiles_say_their_mutuals_once_each() {
        use backcord_discord::profile::{MutualFriend, MutualServer, Profile};
        let servers = HashMap::from([("10".to_owned(), "Test".to_owned())]);
        let main = Profile {
            mutual_friends: vec![MutualFriend {
                id: "9".into(),
                name: "Nia".into(),
                ..MutualFriend::default()
            }],
            ..Profile::default()
        };
        let in_test = Profile {
            mutual_servers: vec![
                MutualServer {
                    id: "10".into(),
                    nick: None,
                },
                MutualServer {
                    id: "99".into(),
                    nick: None,
                },
            ],
            ..main.clone()
        };
        let mut learned = Learned::default();
        merge_profile(&mut learned, &main, &servers);
        merge_profile(&mut learned, &in_test, &servers);
        assert_eq!(learned.friends, [("9".to_owned(), "Nia".to_owned())]);
        assert_eq!(
            learned.servers,
            [("10".to_owned(), "Test".to_owned())],
            "a server this account doesn't know is left out"
        );
    }

    /// A Member Export file read in: its members join a scan, and what
    /// their profiles said is kept as an opened profile's is.
    #[test]
    fn an_export_read_in_feeds_the_scan() {
        let servers = HashMap::from([
            ("710".to_owned(), "Test".to_owned()),
            ("720".to_owned(), "Other".to_owned()),
        ]);
        let friends = std::collections::HashSet::from(["7003".to_owned()]);
        let export = serde_json::json!([
            { "id": "7001", "username": "ann", "display_name": "Ann", "bot": false,
              "avatar": "https://cdn.discordapp.com/a.png", "server_id": "710",
              "mutual_servers": ["710", "720", "999"], "mutual_friends": [] },
            { "id": "7002", "username": "bo", "display_name": null, "bot": false,
              "server_id": "710", "mutual_servers": ["710"],
              "mutual_friends": [{ "id": "9", "name": "Nia" }] },
            { "id": "7003", "username": "cy", "bot": false, "server_id": "710" },
            { "id": "not a user" }
        ])
        .to_string();
        let imported = import(&export, &servers, &friends).expect("read");
        assert_eq!(imported.profiles, 2);
        let ids: Vec<&str> = imported
            .members
            .iter()
            .map(|member| member.id.as_str())
            .collect();
        assert_eq!(ids, ["7001", "7002", "7003"]);
        assert_eq!(
            imported.members[1].name, "bo",
            "the username without a name"
        );
        assert!(imported.members[2].friend);
        let found =
            with_learned(|learned| scan(imported.members.clone(), learned, Options::default()));
        let ann = found.iter().find(|found| found.id == "7001").expect("Ann");
        assert_eq!(
            ann.servers,
            ["Test", "Other"],
            "the unknown server left out"
        );
        let bo = found.iter().find(|found| found.id == "7002").expect("Bo");
        assert_eq!(bo.friends.as_deref(), Some(&["Nia".to_owned()][..]));
        assert!(
            found.iter().all(|found| found.id != "7003"),
            "nothing shared"
        );
        assert!(import("not json", &servers, &friends).is_err());
    }

    #[test]
    fn a_profile_s_servers_add_to_the_cache_s() {
        let learned = HashMap::from([(
            "1".to_owned(),
            Learned {
                servers: vec![("30".into(), "Server 30".into())],
                ..Learned::default()
            },
        )]);
        let found = scan(vec![member("1", &["10"])], &learned, Options::default());
        assert_eq!(found[0].servers, ["Server 10", "Server 30"]);
    }
}
