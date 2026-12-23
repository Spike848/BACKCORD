//! Status Alerts, in Plugins: a notification on this device alone when a
//! person chosen, or any friend, comes online, goes offline, changes status,
//! starts or stops an activity, or changes their custom status. It reads
//! the presences Discord already sends for friends and the people of DMs;
//! nothing is asked of Discord for it.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError, RwLock};

/// The events someone can be watched for, as bits.
pub const ONLINE: u8 = 1;
pub const OFFLINE: u8 = 1 << 1;
pub const STATUS: u8 = 1 << 2;
pub const ACTIVITY: u8 = 1 << 3;
pub const CUSTOM: u8 = 1 << 4;
pub const EVERY: u8 = ONLINE | OFFLINE | STATUS | ACTIVITY | CUSTOM;

/// The events in the order the settings list them, each with its name.
pub const EVENTS: [(u8, &str); 5] = [
    (ONLINE, "Comes online"),
    (OFFLINE, "Goes offline"),
    (STATUS, "Changes status"),
    (ACTIVITY, "Starts or stops an activity"),
    (CUSTOM, "Changes custom status"),
];

/// How long after Discord connects nothing tells, while presences arrive.
#[cfg_attr(
    not(feature = "discord"),
    allow(dead_code, reason = "only Discord uses it")
)]
const SETTLE_MS: u64 = 15_000;

/// Whom Status Alerts tells of, and of what.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatusAlerts {
    /// The events every friend tells of; 0 for none.
    pub friends: u8,
    /// The events each person chosen tells of, by Discord user id.
    pub people: HashMap<String, u8>,
    /// How long after telling of someone nothing more tells of them, in
    /// milliseconds; 0 for no wait.
    pub cooldown_ms: u64,
    /// Nothing tells while this account is in Do Not Disturb.
    pub quiet_in_dnd: bool,
}

impl StatusAlerts {
    /// The events that tell of `user`, who is a friend or not.
    pub fn events(&self, user: &str, friend: bool) -> u8 {
        let own = self.people.get(user).copied().unwrap_or(0);
        if friend { own | self.friends } else { own }
    }
}

static ALERTS: RwLock<Option<StatusAlerts>> = RwLock::new(None);

/// Sets Status Alerts: none turns it off.
pub fn set(alerts: Option<StatusAlerts>) {
    *ALERTS.write().unwrap_or_else(PoisonError::into_inner) = alerts;
}

/// Whether it's on, so people's menus offer it.
pub fn on() -> bool {
    ALERTS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .is_some()
}

/// Status Alerts as set; none while it's off (and in tests, so the others
/// aren't told of anything).
pub fn alerts() -> Option<StatusAlerts> {
    if cfg!(test) {
        return None;
    }
    ALERTS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// How around someone is, as the alerts tell them apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Around {
    Online,
    Idle,
    DoNotDisturb,
    Offline,
}

/// What is known of someone at one moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub around: Around,
    /// Their custom status, as one line.
    pub custom: Option<String>,
    /// What they're doing, one line each, such as "Playing Factorio".
    pub activities: Vec<String>,
}

/// What someone did between two moments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Online,
    Offline,
    Status(Around),
    Started(String),
    Stopped(String),
    /// Their custom status now; none once cleared.
    Custom(Option<String>),
}

impl Change {
    /// The event whose bit lets it tell.
    pub fn event(&self) -> u8 {
        match self {
            Change::Online => ONLINE,
            Change::Offline => OFFLINE,
            Change::Status(_) => STATUS,
            Change::Started(_) | Change::Stopped(_) => ACTIVITY,
            Change::Custom(_) => CUSTOM,
        }
    }

    /// What it says, in English for the window to translate, with the
    /// person's name put in.
    pub fn words(&self, name: &str) -> String {
        match self {
            Change::Online => format!("{name} came online"),
            Change::Offline => format!("{name} went offline"),
            Change::Status(Around::Idle) => format!("{name} is now idle"),
            Change::Status(Around::DoNotDisturb) => format!("{name} is now on Do Not Disturb"),
            Change::Status(_) => format!("{name} is now online"),
            Change::Started(activity) => format!("{name} started an activity: {activity}"),
            Change::Stopped(activity) => format!("{name} stopped an activity: {activity}"),
            Change::Custom(Some(status)) => format!("{name} changed their custom status: {status}"),
            Change::Custom(None) => format!("{name} cleared their custom status"),
        }
    }
}

/// What changed from `before` to `now`. Coming online or going offline
/// tells alone: what they do as they arrive, or stop as they leave, comes
/// with it.
pub fn changes(before: &Seen, now: &Seen) -> Vec<Change> {
    match (before.around, now.around) {
        (Around::Offline, Around::Offline) => return Vec::new(),
        (Around::Offline, _) => return vec![Change::Online],
        (_, Around::Offline) => return vec![Change::Offline],
        _ => {}
    }
    let mut changes = Vec::new();
    if before.around != now.around {
        changes.push(Change::Status(now.around));
    }
    for activity in &now.activities {
        if !before.activities.contains(activity) {
            changes.push(Change::Started(activity.clone()));
        }
    }
    for activity in &before.activities {
        if !now.activities.contains(activity) {
            changes.push(Change::Stopped(activity.clone()));
        }
    }
    if before.custom != now.custom {
        changes.push(Change::Custom(now.custom.clone()));
    }
    changes
}

/// Whether `user` may tell at `now`, having last told at what `told`
/// says, with `cooldown` between; and notes that they do.
pub fn due(told: &mut HashMap<String, u64>, user: &str, now: u64, cooldown: u64) -> bool {
    if cooldown > 0
        && told
            .get(user)
            .is_some_and(|last| now.saturating_sub(*last) < cooldown)
    {
        return false;
    }
    if cooldown > 0 {
        told.insert(user.to_owned(), now);
    }
    true
}

/// One thing to tell: whom of, their avatar's address, and the words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Told {
    pub user: String,
    pub avatar: Option<String>,
    pub words: String,
}

/// When each person last told, for the cooldown; and since when Discord
/// has been connected, in Unix milliseconds.
#[cfg_attr(
    not(feature = "discord"),
    allow(dead_code, reason = "only Discord uses it")
)]
static TOLD: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);
#[cfg_attr(
    not(feature = "discord"),
    allow(dead_code, reason = "only Discord uses it")
)]
static CALM_FROM: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[cfg(feature = "discord")]
mod discord {
    use backcord_discord::{
        activity::Activities,
        member_list::Presence,
        service::{Snapshot, Status},
    };

    use super::*;

    fn seen(presence: Option<Presence>, line: Option<&str>, activities: &Activities) -> Seen {
        let activities: Vec<String> = activities
            .iter()
            .filter_map(backcord_discord::activity::Activity::line)
            .fold(Vec::new(), |mut lines, line| {
                if !lines.contains(&line) {
                    lines.push(line);
                }
                lines
            });
        // The line under their name is their custom status unless it's
        // what they're doing.
        let custom = line
            .filter(|line| !activities.iter().any(|activity| activity == line))
            .map(str::to_owned);
        Seen {
            around: match presence {
                Some(Presence::Online | Presence::Mobile) => Around::Online,
                Some(Presence::Idle) => Around::Idle,
                Some(Presence::DoNotDisturb) => Around::DoNotDisturb,
                Some(Presence::Offline) | None => Around::Offline,
            },
            custom,
            activities,
        }
    }

    /// What Status Alerts tells of between two snapshots, at `now` in Unix
    /// milliseconds: nothing while it's off, while Discord isn't connected
    /// in both, or just after it connects.
    pub fn watch(
        earlier: Option<&Snapshot>,
        snapshot: &Snapshot,
        now: u64,
        do_not_disturb: bool,
    ) -> Vec<Told> {
        let Some(alerts) = alerts() else {
            return Vec::new();
        };
        if do_not_disturb && alerts.quiet_in_dnd {
            return Vec::new();
        }
        watch_with(&alerts, earlier, snapshot, now)
    }

    pub(super) fn watch_with(
        alerts: &StatusAlerts,
        earlier: Option<&Snapshot>,
        snapshot: &Snapshot,
        now: u64,
    ) -> Vec<Told> {
        use std::sync::atomic::Ordering;
        let Some(earlier) = earlier.filter(|earlier| {
            earlier.status == Status::Online && snapshot.status == Status::Online
        }) else {
            CALM_FROM.store(now, Ordering::Relaxed);
            return Vec::new();
        };
        if now.saturating_sub(CALM_FROM.load(Ordering::Relaxed)) < SETTLE_MS {
            return Vec::new();
        }
        let mut found: Vec<(String, Option<String>, String, Vec<Change>)> = Vec::new();
        if !std::sync::Arc::ptr_eq(&earlier.friend_list, &snapshot.friend_list) {
            let before: HashMap<&str, &backcord_discord::service::Friend> = earlier
                .friend_list
                .iter()
                .map(|friend| (friend.user_id.as_str(), friend))
                .collect();
            for friend in snapshot.friend_list.iter() {
                let events = alerts.events(&friend.user_id, true);
                let Some(was) = before.get(friend.user_id.as_str()) else {
                    continue;
                };
                if events == 0
                    || (was.presence == friend.presence
                        && was.activity == friend.activity
                        && was.activities == friend.activities)
                {
                    continue;
                }
                let changed = changes(
                    &seen(was.presence, was.activity.as_deref(), &was.activities),
                    &seen(
                        friend.presence,
                        friend.activity.as_deref(),
                        &friend.activities,
                    ),
                );
                found.push((
                    friend.user_id.clone(),
                    Some(friend.avatar.clone()),
                    friend.name.clone(),
                    changed
                        .into_iter()
                        .filter(|change| change.event() & events != 0)
                        .collect(),
                ));
            }
        }
        // The people chosen who aren't friends, by their DMs.
        if !alerts.people.is_empty() {
            for dm in snapshot.conversations.iter().filter(|dm| !dm.group) {
                let Some(person) = dm.person.as_deref() else {
                    continue;
                };
                let events = alerts.events(person, false);
                if events == 0
                    || snapshot
                        .friend_list
                        .iter()
                        .any(|friend| friend.user_id == person)
                {
                    continue;
                }
                let Some(was) = earlier.conversations.iter().find(|was| was.id == dm.id) else {
                    continue;
                };
                if std::sync::Arc::ptr_eq(was, dm) {
                    continue;
                }
                let changed = changes(
                    &seen(was.presence, was.activity.as_deref(), &was.activities),
                    &seen(dm.presence, dm.activity.as_deref(), &dm.activities),
                );
                found.push((
                    person.to_owned(),
                    dm.avatar.clone(),
                    dm.name.clone(),
                    changed
                        .into_iter()
                        .filter(|change| change.event() & events != 0)
                        .collect(),
                ));
            }
        }
        let mut told = TOLD.lock().unwrap_or_else(PoisonError::into_inner);
        let told = told.get_or_insert_with(HashMap::new);
        found
            .into_iter()
            .filter(|(_, _, _, changed)| !changed.is_empty())
            .filter(|(user, ..)| due(told, user, now, alerts.cooldown_ms))
            .flat_map(|(user, avatar, name, changed)| {
                changed.into_iter().map(move |change| Told {
                    user: user.clone(),
                    avatar: avatar.clone(),
                    words: change.words(&name),
                })
            })
            .collect()
    }

    #[cfg(test)]
    mod tests {
        use std::sync::Arc;

        use backcord_discord::service::Friend;

        use super::*;

        fn friend(id: &str, presence: Option<Presence>, line: Option<&str>) -> Friend {
            Friend {
                user_id: id.into(),
                name: format!("Friend {id}"),
                avatar: format!("avatar-{id}"),
                decoration: None,
                nickname: None,
                since: None,
                presence,
                activity: line.map(str::to_owned),
                activities: Arc::from(Vec::new()),
            }
        }

        fn snapshot(friends: Vec<Friend>) -> Snapshot {
            Snapshot {
                status: Status::Online,
                friend_list: friends.into(),
                ..Snapshot::default()
            }
        }

        #[test]
        fn friends_tell_as_chosen_once_discord_has_settled() {
            let alerts = StatusAlerts {
                friends: ONLINE,
                people: HashMap::from([("2".to_owned(), EVERY)]),
                cooldown_ms: 0,
                quiet_in_dnd: true,
            };
            let before = snapshot(vec![
                friend("1", None, None),
                friend("2", Some(Presence::Online), None),
                friend("3", Some(Presence::Online), None),
            ]);
            let after = snapshot(vec![
                friend("1", Some(Presence::Online), None),
                friend("2", Some(Presence::Idle), Some("brb")),
                friend("3", Some(Presence::Offline), None),
            ]);
            // The first snapshot, and those just after it, tell nothing.
            assert!(watch_with(&alerts, None, &before, 1_000_000).is_empty());
            assert!(watch_with(&alerts, Some(&before), &after, 1_000_100).is_empty());
            let told = watch_with(&alerts, Some(&before), &after, 1_000_000 + SETTLE_MS);
            let words: Vec<&str> = told.iter().map(|told| told.words.as_str()).collect();
            assert_eq!(
                words,
                [
                    "Friend 1 came online",
                    "Friend 2 is now idle",
                    "Friend 2 changed their custom status: brb",
                ],
                "3 went offline, which every friend's events leave out"
            );
            assert_eq!(told[0].avatar.as_deref(), Some("avatar-1"));
            // The same list again tells nothing.
            let same = Snapshot {
                friend_list: after.friend_list.clone(),
                ..snapshot(Vec::new())
            };
            assert!(watch_with(&alerts, Some(&after), &same, 2_000_000).is_empty());
        }
    }
}

#[cfg(feature = "discord")]
pub use discord::watch;

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(around: Around, custom: Option<&str>, activities: &[&str]) -> Seen {
        Seen {
            around,
            custom: custom.map(str::to_owned),
            activities: activities
                .iter()
                .map(|&activity| activity.to_owned())
                .collect(),
        }
    }

    #[test]
    fn coming_and_going_tell_alone() {
        let off = seen(Around::Offline, None, &[]);
        let playing = seen(Around::Online, Some("hi"), &["Playing Factorio"]);
        assert_eq!(changes(&off, &playing), [Change::Online]);
        assert_eq!(changes(&playing, &off), [Change::Offline]);
        assert!(changes(&off, &off).is_empty());
        assert!(changes(&playing, &playing).is_empty());
    }

    #[test]
    fn status_activities_and_custom_status_each_tell() {
        let before = seen(Around::Online, Some("hi"), &["Playing Factorio"]);
        let now = seen(Around::DoNotDisturb, None, &["Playing Doom"]);
        assert_eq!(
            changes(&before, &now),
            [
                Change::Status(Around::DoNotDisturb),
                Change::Started("Playing Doom".into()),
                Change::Stopped("Playing Factorio".into()),
                Change::Custom(None),
            ]
        );
        assert_eq!(
            Change::Started("Playing Doom".into()).words("Ann"),
            "Ann started an activity: Playing Doom"
        );
        assert_eq!(Change::Online.words("Ann"), "Ann came online");
        let events: Vec<u8> = changes(&before, &now).iter().map(Change::event).collect();
        assert_eq!(events, [STATUS, ACTIVITY, ACTIVITY, CUSTOM]);
    }

    #[test]
    fn the_events_chosen_are_a_persons_own_and_every_friends() {
        let alerts = StatusAlerts {
            friends: ONLINE | OFFLINE,
            people: HashMap::from([("7".to_owned(), ACTIVITY)]),
            cooldown_ms: 0,
            quiet_in_dnd: true,
        };
        assert_eq!(alerts.events("1", true), ONLINE | OFFLINE);
        assert_eq!(alerts.events("1", false), 0);
        assert_eq!(alerts.events("7", false), ACTIVITY);
        assert_eq!(alerts.events("7", true), ONLINE | OFFLINE | ACTIVITY);
        let mut bits: Vec<u8> = EVENTS.iter().map(|(bit, _)| *bit).collect();
        bits.dedup();
        assert_eq!(bits.iter().fold(0, |all, bit| all | bit), EVERY);
    }

    #[test]
    fn a_cooldown_holds_back_what_follows_too_soon() {
        let mut told = HashMap::new();
        assert!(due(&mut told, "1", 10_000, 60_000));
        assert!(!due(&mut told, "1", 30_000, 60_000), "within the minute");
        assert!(due(&mut told, "2", 30_000, 60_000), "each person apart");
        assert!(due(&mut told, "1", 70_000, 60_000));
        // No cooldown: everything tells, and nothing is noted.
        let mut none = HashMap::new();
        assert!(due(&mut none, "1", 1, 0) && due(&mut none, "1", 2, 0));
        assert!(none.is_empty());
    }
}
