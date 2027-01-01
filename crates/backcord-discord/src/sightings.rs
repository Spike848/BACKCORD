//! What anyone was last seen doing, from every presence the gateway sends:
//! friends', DM people's and server members', so a profile shows someone's
//! game, stream, music, show or match even when nothing else on screen
//! lists them. Kept apart from the snapshot, which these must not churn.

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
};

use serde_json::Value;

use crate::activity::Activities;

/// The most people whose being online is remembered; past it they're
/// forgotten and seen again.
const MOST: usize = 20_000;
/// The most whose activities are, each of which takes up to a kilobyte:
/// strangers of large servers, whose profiles nobody opens, are most of them.
const MOST_DOING: usize = 4_000;

/// Someone's line under their name, and their activities.
pub type Doing = (Option<String>, Activities);

/// What each person was last seen doing, and when (a count that grows
/// with each sighting), so the oldest go first when there are too many.
static SEEN: LazyLock<Mutex<HashMap<String, (u64, Doing)>>> = LazyLock::new(Mutex::default);
static SIGHTINGS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Past [`MOST`], the older half of `map` by `age` goes: those seen lately,
/// friends and people in DMs among them, stay rather than all going at once.
fn forget_older_half<V>(map: &mut HashMap<String, V>, age: impl Fn(&V) -> u64) {
    let mut ages: Vec<u64> = map.values().map(&age).collect();
    let middle = ages.len() / 2;
    let (_, cut, _) = ages.select_nth_unstable(middle);
    let cut = *cut;
    map.retain(|_, value| age(value) >= cut);
}

fn seen() -> std::sync::MutexGuard<'static, HashMap<String, (u64, Doing)>> {
    SEEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// When each person was last known online, in Unix milliseconds, and
/// whether they still are: Last Online's, kept while BACKCORD runs.
static ONLINE: LazyLock<Mutex<HashMap<String, (bool, u64)>>> = LazyLock::new(Mutex::default);

/// What else hears each presence seen, by user id, as it came: Backy
/// Scanner's Presence Lab, while it logs presence changes, and its
/// Stalking, while it stalks someone. They hear those a session starts
/// with (READY_SUPPLEMENTAL's, GUILD_CREATE's, a member list's) as well as
/// each PRESENCE_UPDATE.
type Hears = fn(&str, &Value);
/// Each ear, by the name it was set with, as `hear` set them.
static ON_SAW: std::sync::RwLock<Vec<(&'static str, Hears)>> = std::sync::RwLock::new(Vec::new());

/// What hears each presence seen for Presence Lab: none stops it.
pub fn on_saw(hook: Option<fn(&str, &Value)>) {
    hear("presence_lab", hook);
}

/// What hears each presence seen for `name`, in place of what did: none
/// stops it.
pub fn hear(name: &'static str, hook: Option<Hears>) {
    let mut ears = ON_SAW
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    ears.retain(|(each, _)| *each != name);
    if let Some(hook) = hook {
        ears.push((name, hook));
    }
}

/// Learns from a presence's status whether `user` is online at `at`: going
/// offline keeps when they were last seen online; never seen online, an
/// offline status says nothing.
fn saw_status(user: &str, status: Option<&str>, at: u64) {
    let Some(status) = status else {
        return;
    };
    let mut online = ONLINE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let away = matches!(status, "offline" | "invisible");
    match online.get_mut(user) {
        Some(known) if away => {
            if known.0 {
                *known = (false, at);
            }
        }
        _ if away => {}
        Some(known) => *known = (true, at),
        None => {
            if online.len() >= MOST {
                forget_older_half(&mut online, |(_, at)| *at);
            }
            online.insert(user.to_owned(), (true, at));
        }
    }
}

/// Whether `user` is online, as the presences seen since BACKCORD started
/// say; none for someone never seen online.
pub fn online(user: &str) -> Option<bool> {
    ONLINE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(user)
        .map(|(online, _)| *online)
}

/// When `user` was last seen online, in Unix milliseconds, while they're
/// offline; none while online, or never seen online since BACKCORD started.
pub fn last_online(user: &str) -> Option<u64> {
    ONLINE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(user)
        .and_then(|(online, at)| (!online).then_some(*at))
}

/// Learns what `presence` says `user` is doing; nothing forgets them.
pub(crate) fn saw(user: Option<&str>, presence: &Value) {
    let Some(user) = user else {
        return;
    };
    saw_status(user, presence["status"].as_str(), crate::service::now_ms());
    for (_, hook) in ON_SAW
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .iter()
    {
        hook(user, presence);
    }
    let (line, activities) = crate::member_list::doing(&presence["activities"]);
    let mut seen = seen();
    if line.is_none() && activities.is_empty() {
        seen.remove(user);
        return;
    }
    let when = SIGHTINGS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    // One already known replaces their own, without a new key.
    if let Some(known) = seen.get_mut(user) {
        *known = (when, (line, activities));
        return;
    }
    // Only someone new makes room.
    if seen.len() >= MOST_DOING {
        forget_older_half(&mut seen, |(when, _)| *when);
    }
    seen.insert(user.to_owned(), (when, (line, activities)));
}

/// A new session starts from what it's told.
pub(crate) fn forget() {
    seen().clear();
}

/// What `user` was last seen doing.
pub fn of(user: &str) -> Option<Doing> {
    seen().get(user).map(|(_, doing)| doing.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Too many: the older half goes, the newer stays.
    #[test]
    fn the_older_half_goes_first() {
        let mut map: HashMap<String, u64> = (0..10).map(|at| (format!("u{at}"), at)).collect();
        forget_older_half(&mut map, |at| *at);
        let mut kept: Vec<u64> = map.into_values().collect();
        kept.sort_unstable();
        assert_eq!(kept, [5, 6, 7, 8, 9]);
    }

    #[test]
    fn remembers_what_someone_does_until_they_stop() {
        let playing = json!({"activities": [{"type": 3, "name": "Films"}]});
        saw(Some("sightings-1"), &playing);
        let (line, activities) = of("sightings-1").expect("seen");
        assert_eq!(line.as_deref(), Some("Watching Films"));
        assert_eq!(activities.len(), 1);
        saw(Some("sightings-1"), &json!({"activities": []}));
        assert!(of("sightings-1").is_none());
    }

    #[test]
    fn what_hears_presences_hears_each_one_seen() {
        static HEARD: Mutex<Vec<String>> = Mutex::new(Vec::new());
        fn hear(user: &str, presence: &Value) {
            if user.starts_with("sightings-hook") {
                HEARD.lock().unwrap().push(format!(
                    "{user} {}",
                    presence["status"].as_str().unwrap_or_default()
                ));
            }
        }
        fn hear_too(user: &str, _: &Value) {
            if user.starts_with("sightings-hook") {
                HEARD.lock().unwrap().push(format!("{user} too"));
            }
        }
        on_saw(Some(hear));
        super::hear("sightings-test", Some(hear_too));
        saw(Some("sightings-hook-1"), &json!({"status": "idle"}));
        on_saw(None);
        saw(Some("sightings-hook-1"), &json!({"status": "dnd"}));
        super::hear("sightings-test", None);
        saw(Some("sightings-hook-1"), &json!({"status": "online"}));
        assert_eq!(
            *HEARD.lock().unwrap(),
            [
                "sightings-hook-1 idle",
                "sightings-hook-1 too",
                "sightings-hook-1 too"
            ],
            "each ear hears it, until it's stopped"
        );
        assert_eq!(online("sightings-hook-1"), Some(true));
        assert_eq!(online("sightings-never"), None);
    }

    #[test]
    fn last_online_is_when_they_went_offline() {
        saw_status("sightings-2", Some("offline"), 10);
        assert_eq!(last_online("sightings-2"), None, "never seen online");
        saw_status("sightings-2", Some("dnd"), 20);
        assert_eq!(last_online("sightings-2"), None, "online now");
        saw_status("sightings-2", Some("offline"), 30);
        assert_eq!(last_online("sightings-2"), Some(30));
        saw_status("sightings-2", Some("offline"), 99);
        assert_eq!(last_online("sightings-2"), Some(30), "still the first time");
        saw_status("sightings-2", None, 120);
        assert_eq!(last_online("sightings-2"), Some(30));
    }
}
