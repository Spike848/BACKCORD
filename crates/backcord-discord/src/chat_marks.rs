//! What a few chat plug-ins learn from the gateway as it goes, kept while
//! BACKCORD runs: Dead Members' people seen leaving each server, Show
//! Badges in Chat's public flags, and Reaction Tracker's count of who
//! reacted to this account's messages with which emoji. Nothing here is
//! sent anywhere.

use std::{
    collections::{HashMap, HashSet},
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
};

use serde_json::Value;

/// How many people's flags or reactions are kept, at most; past it the
/// oldest knowledge goes all at once, as it's only ever a hint.
const KEPT: usize = 50_000;

/// Dead Members: (server, user) pairs seen leaving, or that Discord said
/// aren't members when asked.
static DEPARTED: Mutex<Option<HashSet<(u64, u64)>>> = Mutex::new(None);
/// Show Badges in Chat: public flags by user id.
static FLAGS: Mutex<Option<HashMap<u64, u64>>> = Mutex::new(None);
/// Reaction Tracker: on, and by user id the emoji they reacted with to
/// this account's messages, each with how many times.
static TRACKING: AtomicBool = AtomicBool::new(false);
static REACTIONS: Mutex<Option<Counted>> = Mutex::new(None);

/// Reaction Tracker's counts: by user id, each emoji and how many times.
type Counted = HashMap<u64, Vec<(String, u32)>>;

fn lock<T>(mutex: &'static Mutex<Option<T>>) -> MutexGuard<'static, Option<T>> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn ids(guild: &str, user: &str) -> Option<(u64, u64)> {
    Some((guild.parse().ok()?, user.parse().ok()?))
}

/// Someone left `guild`, was kicked or banned from it, or isn't in it as
/// Discord answered a request for them.
pub fn saw_leave(guild: &str, user: &str) {
    let Some(key) = ids(guild, user) else {
        return;
    };
    keep_leave(lock(&DEPARTED).get_or_insert_with(HashSet::new), key);
}

/// Adds `key` to `departed`, emptied first when full and `key` is new.
fn keep_leave(departed: &mut HashSet<(u64, u64)>, key: (u64, u64)) {
    if departed.len() >= KEPT && !departed.contains(&key) {
        departed.clear();
    }
    departed.insert(key);
}

/// Someone is a member of `guild`, as a member object says: back, if they
/// had left.
pub fn saw_member(guild: &str, user: &str) {
    if let Some(key) = ids(guild, user)
        && let Some(departed) = lock(&DEPARTED).as_mut()
    {
        departed.remove(&key);
    }
}

/// Whether `user` was seen leaving `guild` and hasn't come back since.
pub fn left(guild: &str, user: &str) -> bool {
    ids(guild, user).is_some_and(|key| {
        lock(&DEPARTED)
            .as_ref()
            .is_some_and(|departed| departed.contains(&key))
    })
}

/// A user object came: its public flags, when it carries them.
pub fn saw_user(user: &Value) {
    let (Some(id), Some(flags)) = (
        user["id"].as_str().and_then(|id| id.parse::<u64>().ok()),
        user["public_flags"].as_u64(),
    ) else {
        return;
    };
    let mut known = lock(&FLAGS);
    let known = known.get_or_insert_with(HashMap::new);
    if known.len() >= KEPT && !known.contains_key(&id) {
        known.clear();
    }
    known.insert(id, flags);
}

/// Someone's public flags, as last seen.
pub fn public_flags(user: &str) -> Option<u64> {
    let id: u64 = user.parse().ok()?;
    lock(&FLAGS).as_ref()?.get(&id).copied()
}

/// Turns Reaction Tracker on, or off, which forgets what it counted.
pub fn set_reaction_tracker(on: bool) {
    TRACKING.store(on, Ordering::Relaxed);
    if !on {
        *lock(&REACTIONS) = None;
    }
}

/// BACKCORD leaves its account: the reactions counted were to its messages.
/// Reaction Tracker stays on, and counts the next one's.
pub fn leave_account() {
    *lock(&REACTIONS) = None;
}

/// A MESSAGE_REACTION_ADD: counted when it's someone else's reaction to a
/// message of this account's (`me`).
pub fn saw_reaction(data: &Value, me: &str) {
    if !TRACKING.load(Ordering::Relaxed) || me.is_empty() {
        return;
    }
    if data["message_author_id"].as_str() != Some(me) {
        return;
    }
    let Some(user) = data["user_id"]
        .as_str()
        .filter(|user| *user != me)
        .and_then(|user| user.parse::<u64>().ok())
    else {
        return;
    };
    let Some((key, _)) = crate::message::emoji(&data["emoji"]) else {
        return;
    };
    count(user, key);
}

fn count(user: u64, key: String) {
    let mut all = lock(&REACTIONS);
    let all = all.get_or_insert_with(HashMap::new);
    if all.len() >= KEPT && !all.contains_key(&user) {
        all.clear();
    }
    let theirs = all.entry(user).or_default();
    match theirs.iter_mut().find(|(known, _)| *known == key) {
        Some((_, times)) => *times = times.saturating_add(1),
        None => theirs.push((key, 1)),
    }
}

/// Reaction Tracker: the emoji `user` reacted with to this account's
/// messages since it was turned on, the most used first, with how many
/// times each.
pub fn reactions_from(user: &str) -> Vec<(String, u32)> {
    let Ok(id) = user.parse::<u64>() else {
        return Vec::new();
    };
    let mut theirs = lock(&REACTIONS)
        .as_ref()
        .and_then(|all| all.get(&id).cloned())
        .unwrap_or_default();
    theirs.sort_by(|(a, times_a), (b, times_b)| times_b.cmp(times_a).then_with(|| a.cmp(b)));
    theirs
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_member_who_left_is_marked_until_they_come_back() {
        assert!(!left("901", "902"));
        saw_leave("901", "902");
        assert!(left("901", "902"));
        assert!(!left("903", "902"), "only in that server");
        saw_member("901", "902");
        assert!(!left("901", "902"));
        saw_leave("not an id", "902");
    }

    #[test]
    fn one_seen_leaving_again_keeps_the_others() {
        let mut departed: HashSet<(u64, u64)> = (0..KEPT as u64).map(|user| (1, user)).collect();
        keep_leave(&mut departed, (1, 0));
        assert_eq!(departed.len(), KEPT, "the others stay");
        keep_leave(&mut departed, (2, 0));
        assert_eq!(departed.len(), 1, "a new one past the most empties it");
    }

    #[test]
    fn public_flags_are_kept_from_full_user_objects() {
        saw_user(&json!({"id": "904", "public_flags": 64}));
        assert_eq!(public_flags("904"), Some(64));
        saw_user(&json!({"id": "905"}));
        assert_eq!(public_flags("905"), None, "a partial user says nothing");
    }

    #[test]
    fn reactions_to_ones_own_messages_are_counted_while_on() {
        let reaction = |user: &str, author: &str, name: &str| json!({"user_id": user, "message_author_id": author, "emoji": {"id": null, "name": name}});
        saw_reaction(&reaction("906", "1", "👍"), "1");
        assert!(reactions_from("906").is_empty(), "off at first");
        set_reaction_tracker(true);
        saw_reaction(&reaction("906", "1", "👍"), "1");
        saw_reaction(&reaction("906", "1", "👍"), "1");
        saw_reaction(&reaction("906", "1", "🔥"), "1");
        saw_reaction(&reaction("906", "2", "🔥"), "1");
        saw_reaction(&reaction("1", "1", "🔥"), "1");
        let counted = reactions_from("906");
        assert_eq!(counted.len(), 2);
        assert_eq!(counted[0].1, 2, "the most used first");
        assert_eq!(counted[1].1, 1, "someone else's message isn't counted");
        assert!(reactions_from("1").is_empty(), "nor one's own reactions");
        leave_account();
        assert!(
            reactions_from("906").is_empty(),
            "the next account's are new"
        );
        saw_reaction(&reaction("906", "1", "👍"), "1");
        assert_eq!(reactions_from("906").len(), 1, "and counted on");
        set_reaction_tracker(false);
        assert!(reactions_from("906").is_empty(), "forgotten once off");
    }
}
