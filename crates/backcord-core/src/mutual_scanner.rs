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
    collections::HashMap,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use backcord_discord::{cache, service::Snapshot};
use serde::{Deserialize, Serialize};

/// The most profiles remembered: the longest since opened go first.
pub const MOST_PROFILES: usize = 5_000;
/// The most runs kept: the oldest go first.
pub const MOST_RUNS: usize = 50;
/// How long changes rest before they're written: one write for a burst.
const SAVE_AFTER: Duration = Duration::from_secs(2);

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
/// first.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Kept {
    learned: HashMap<String, Learned>,
    runs: Vec<Run>,
}

struct Store {
    kept: Kept,
    owner: Option<String>,
}

static STORE: Mutex<Option<Store>> = Mutex::new(None);
static VERSION: AtomicU64 = AtomicU64::new(0);
static SAVING: AtomicBool = AtomicBool::new(false);
/// Mutual Scanner is on, as Settings say: off unless turned on.
static ON: crate::shared::Shared<bool> = crate::shared::Shared::<bool>::new(false);
static ASKED: Mutex<Option<String>> = Mutex::new(None);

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
        if kept.learned.len() >= MOST_PROFILES
            && !kept.learned.contains_key(user)
            && let Some(oldest) = kept
                .learned
                .iter()
                .min_by_key(|(_, known)| known.at)
                .map(|(id, _)| id.clone())
        {
            kept.learned.remove(&oldest);
        }
        kept.learned.insert(user.to_owned(), learned);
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
                kept.learned.insert(user, learned);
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
        let over = kept.runs.len().saturating_sub(MOST_RUNS);
        kept.runs.drain(..over);
    });
    changed();
}

/// Forgets the runs and what profiles said, on disk too.
pub fn clear() {
    with(|kept| *kept = Kept::default());
    VERSION.fetch_add(1, Ordering::Relaxed);
    if cache::keeps_files() {
        std::thread::spawn(|| cache::keep_mutual_scanner(None::<&()>));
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
    std::thread::spawn(move || {
        load(&me);
        // The profiles opened before it was on, as BACKCORD kept them.
        learn_kept(kept_profiles(&servers));
    });
}

/// Reads what's kept for the account `me`, unless it was; what was learned
/// meanwhile goes on top. Another account's goes.
fn load(me: &str) {
    let read: Kept = cache::mutual_scanner().unwrap_or_default();
    {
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
            store.kept.learned.extend(caught.learned);
            store.kept.runs.extend(caught.runs);
        }
        store.owner = Some(me.to_owned());
    }
    VERSION.fetch_add(1, Ordering::Relaxed);
}

/// Writes what's kept and lets go of it, as BACKCORD leaves its account: a
/// write still waiting would keep it as the next account's.
pub(crate) fn leave_account() {
    let left = STORE.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some(left) = left.filter(|left| left.owner.is_some()) {
        cache::keep_mutual_scanner(Some(&left.kept));
    }
    *ASKED.lock().unwrap_or_else(PoisonError::into_inner) = None;
    VERSION.fetch_add(1, Ordering::Relaxed);
}

fn changed() {
    VERSION.fetch_add(1, Ordering::Relaxed);
    if !cache::keeps_files() {
        return;
    }
    if !SAVING.swap(true, Ordering::AcqRel) {
        std::thread::spawn(|| {
            std::thread::sleep(SAVE_AFTER);
            SAVING.store(false, Ordering::Release);
            write();
        });
    }
}

/// Writes what's kept at once if a write is waiting, as BACKCORD closes.
pub fn flush() {
    if SAVING.swap(false, Ordering::AcqRel) {
        write();
    }
}

/// Writes what's kept, unless it wasn't read yet.
fn write() {
    let store = STORE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(store) = store.as_ref()
        && store.owner.is_some()
    {
        cache::keep_mutual_scanner(Some(&store.kept));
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
