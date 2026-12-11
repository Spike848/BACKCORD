//! Backy Scanner's Presence Lab, off unless turned on: a list of people
//! this account chose to follow, each with their name, avatar, its notes
//! and an Active/Paused switch, and the sessions BACKCORD logs of them from
//! what Discord already sends it. While a person is active, each stretch
//! they're seen in a voice channel (the voice states every snapshot holds,
//! VOICE_STATE_UPDATE's) is a session with its server, channel, start and
//! length; with "Log presence changes" on, each status they change to and
//! each activity they start (the PRESENCE_UPDATE the gateway delivers) is
//! one too. Sessions can also be written in by hand. Nothing is asked of
//! Discord for it: no profile, no member list, no request of its own.
//!
//! The lab lives in memory, up to [`MOST`] sessions, and on disk encrypted
//! for the login (`backcord_discord::cache::presence_lab`); it is never
//! uploaded. The window reads it through [`people`], [`sessions`] and
//! [`version`]; `Application::show_snapshot` hands it each snapshot.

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
use serde_json::Value;

/// The most sessions kept: the oldest go first.
pub const MOST: usize = 20_000;
/// The days the cadence strip counts, today the last.
pub const DAYS: usize = 14;
/// How long changes rest before the lab is written: one write for a burst.
const SAVE_AFTER: Duration = Duration::from_secs(2);

/// Someone followed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    /// Their Discord user id.
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub avatar: Option<String>,
    /// What this account wrote about them.
    #[serde(default)]
    pub notes: String,
    /// Logged while active; paused, nothing new is.
    pub active: bool,
    /// When they were added, in Unix milliseconds.
    #[serde(default)]
    pub added: u64,
}

/// Where a session came from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    /// Seen in a voice channel.
    #[default]
    Voice,
    /// A status changed to, or an activity started.
    Presence,
    /// Written in by hand.
    Manual,
}

/// A session logged.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub id: u64,
    /// Whose, by user id.
    pub user: String,
    pub source: Source,
    /// The server's and channel's names, as BACKCORD knew them then; no
    /// server for a DM call.
    #[serde(default)]
    pub server: String,
    #[serde(default)]
    pub channel: String,
    /// The voice channel a voice session is in, by id.
    #[serde(default)]
    pub channel_id: Option<String>,
    /// When it started, in Unix milliseconds.
    pub start: u64,
    /// How long it lasted, in milliseconds: none while a voice session goes
    /// on, and for a presence change.
    #[serde(default)]
    pub duration: Option<u64>,
    /// A presence change's status, or the activity started.
    #[serde(default)]
    pub detail: String,
    /// The detail is an activity started rather than a status.
    #[serde(default)]
    pub activity: bool,
    #[serde(default)]
    pub notes: String,
}

impl Session {
    /// A voice session still going on.
    pub fn ongoing(&self) -> bool {
        self.source == Source::Voice && self.duration.is_none()
    }

    /// Where it was: `server › channel`, or the one of them there is.
    pub fn place(&self) -> String {
        match (self.server.is_empty(), self.channel.is_empty()) {
            (false, false) => format!("{} › {}", self.server, self.channel),
            (false, true) => self.server.clone(),
            (true, _) => self.channel.clone(),
        }
    }

    /// Whether `words`, in lower case, are in where it was, its detail,
    /// its notes or `name`, its person's.
    pub fn matches(&self, words: &str, name: &str) -> bool {
        let has = |text: &str| text.to_lowercase().contains(words);
        words.is_empty()
            || has(&self.server)
            || has(&self.channel)
            || has(&self.detail)
            || has(&self.notes)
            || has(name)
            || self.user == words
    }
}

/// Where someone is in voice, as a snapshot says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Place {
    pub channel_id: String,
    /// Its server's name; none for a DM call.
    pub server: String,
    pub channel: String,
}

/// The people followed and their sessions, oldest first.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Lab {
    pub people: Vec<Person>,
    pub sessions: Vec<Session>,
    /// The next session's id.
    #[serde(default)]
    next: u64,
    /// Each person's status and activity as last heard, so only changes
    /// are logged; not kept on disk.
    #[serde(skip)]
    last: HashMap<String, (String, Option<String>)>,
}

impl Lab {
    pub fn person(&self, user: &str) -> Option<&Person> {
        self.people.iter().find(|person| person.id == user)
    }

    fn active(&self, user: &str) -> bool {
        self.person(user).is_some_and(|person| person.active)
    }

    /// Follows `person`, unless they are.
    pub fn follow(&mut self, person: Person) -> bool {
        if person.id.is_empty() || self.person(&person.id).is_some() {
            return false;
        }
        self.people.push(person);
        true
    }

    /// Stops following `user`, their sessions going with them.
    pub fn unfollow(&mut self, user: &str) -> bool {
        let before = self.people.len();
        self.people.retain(|person| person.id != user);
        self.sessions.retain(|session| session.user != user);
        self.last.remove(user);
        self.people.len() != before
    }

    /// Makes `user` active or paused at `at`: paused, a voice session
    /// going on ends.
    pub fn set_active(&mut self, user: &str, active: bool, at: u64) -> bool {
        let Some(person) = self.people.iter_mut().find(|person| person.id == user) else {
            return false;
        };
        if person.active == active {
            return false;
        }
        person.active = active;
        if !active {
            self.end_voice(Some(user), at);
            self.last.remove(user);
        }
        true
    }

    pub fn set_notes(&mut self, user: &str, notes: &str) -> bool {
        match self.people.iter_mut().find(|person| person.id == user) {
            Some(person) if person.notes != notes => {
                notes.clone_into(&mut person.notes);
                true
            }
            _ => false,
        }
    }

    /// Adds `session`, giving it its id; the oldest past [`MOST`] go.
    fn push(&mut self, mut session: Session) -> u64 {
        let id = self.next;
        self.next += 1;
        session.id = id;
        self.sessions.push(session);
        let over = self.sessions.len().saturating_sub(MOST);
        self.sessions.drain(..over);
        id
    }

    /// Ends the voice sessions going on at `at`: `user`'s, or everyone's.
    fn end_voice(&mut self, user: Option<&str>, at: u64) -> bool {
        let mut ended = false;
        for session in self
            .sessions
            .iter_mut()
            .filter(|session| session.ongoing() && user.is_none_or(|user| session.user == user))
        {
            session.duration = Some(at.saturating_sub(session.start));
            ended = true;
        }
        ended
    }

    /// Takes in where `user` is in voice at `at`, if anywhere: a new
    /// channel starts a session, leaving ends it. Only an active person's
    /// are logged.
    pub fn voice(&mut self, user: &str, place: Option<&Place>, at: u64) -> bool {
        if !self.active(user) {
            return false;
        }
        let open = self
            .sessions
            .iter()
            .rev()
            .find(|session| session.user == user && session.ongoing())
            .and_then(|session| session.channel_id.clone());
        if let (Some(open), Some(place)) = (&open, place)
            && *open == place.channel_id
        {
            return false;
        }
        let ended = open.is_some() && self.end_voice(Some(user), at);
        let Some(place) = place else {
            return ended;
        };
        self.push(Session {
            user: user.to_owned(),
            source: Source::Voice,
            server: place.server.clone(),
            channel: place.channel.clone(),
            channel_id: Some(place.channel_id.clone()),
            start: at,
            ..Session::default()
        });
        true
    }

    /// Takes in `user`'s presence at `at`: a status they changed to, and
    /// an activity they started, each a session. Only an active person's
    /// are logged.
    pub fn presence(&mut self, user: &str, status: &str, activity: Option<&str>, at: u64) -> bool {
        if !self.active(user) {
            return false;
        }
        let (was, doing) = self.last.get(user).cloned().unwrap_or_default();
        let mut logged = false;
        if !status.is_empty() && status != was {
            self.push(Session {
                user: user.to_owned(),
                source: Source::Presence,
                start: at,
                detail: status.to_owned(),
                ..Session::default()
            });
            logged = true;
        }
        if let Some(activity) = activity.filter(|name| !name.is_empty())
            && doing.as_deref() != Some(activity)
        {
            self.push(Session {
                user: user.to_owned(),
                source: Source::Presence,
                start: at,
                detail: activity.to_owned(),
                activity: true,
                ..Session::default()
            });
            logged = true;
        }
        let status = if status.is_empty() {
            was
        } else {
            status.to_owned()
        };
        self.last
            .insert(user.to_owned(), (status, activity.map(str::to_owned)));
        logged
    }

    /// Adds a session written in by hand for `user`, followed: none for
    /// someone who isn't.
    pub fn add_manual(&mut self, user: &str, manual: Manual) -> Option<u64> {
        self.person(user)?;
        Some(self.push(Session {
            user: user.to_owned(),
            source: Source::Manual,
            server: manual.server.trim().to_owned(),
            channel: manual.channel.trim().to_owned(),
            start: manual.start,
            duration: Some(manual.duration),
            notes: manual.notes.trim().to_owned(),
            ..Session::default()
        }))
    }

    /// [`cadence`] of `user`'s sessions.
    pub fn cadence(&self, user: &str, now: u64) -> [u32; DAYS] {
        cadence(&self.sessions, user, now)
    }

    /// [`found`] in the lab.
    pub fn found(&self, words: &str) -> Vec<&Session> {
        found(&self.sessions, &self.people, words)
    }
}

/// How many `sessions` `user` had each day of the last [`DAYS`], on this
/// computer's calendar, the oldest first and the day of `now` last.
pub fn cadence(sessions: &[Session], user: &str, now: u64) -> [u32; DAYS] {
    let mut days = [0; DAYS];
    let Some(today) = day_of(now) else {
        return days;
    };
    for session in sessions.iter().filter(|session| session.user == user) {
        let Some(day) = day_of(session.start) else {
            continue;
        };
        let back = (today - day).num_days();
        if (0..DAYS as i64).contains(&back) {
            days[DAYS - 1 - back as usize] += 1;
        }
    }
    days
}

/// The `sessions` `words` (in lower case) find, by what they say or the
/// name of their person among `people`, the newest first.
pub fn found<'a>(sessions: &'a [Session], people: &[Person], words: &str) -> Vec<&'a Session> {
    let name = |user: &str| {
        people
            .iter()
            .find(|person| person.id == user)
            .map_or("", |person| person.name.as_str())
    };
    let mut found: Vec<&Session> = sessions
        .iter()
        .filter(|session| session.matches(words, name(&session.user)))
        .collect();
    found.sort_by(|a, b| b.start.cmp(&a.start).then(b.id.cmp(&a.id)));
    found
}

/// A session written in by hand.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Manual {
    pub server: String,
    pub channel: String,
    /// When it started, in Unix milliseconds, and how long it lasted.
    pub start: u64,
    pub duration: u64,
    pub notes: String,
}

/// The day `ms` falls on, on this computer's calendar.
pub fn day_of(ms: u64) -> Option<chrono::NaiveDate> {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_millis_opt(i64::try_from(ms).ok()?)
        .single()
        .map(|at| at.date_naive())
}

/// Where each of `users` is in voice, as `snapshot` says: the voice
/// channel, its server's name and its own; a DM call by the DM's name.
pub fn places(snapshot: &Snapshot, users: &[String]) -> HashMap<String, Place> {
    let mut found = HashMap::new();
    for (channel, members) in &snapshot.voice {
        for member in members
            .iter()
            .filter(|member| users.contains(&member.user_id))
        {
            let place = snapshot
                .servers
                .iter()
                .find_map(|marked| {
                    let server = &marked.server;
                    server
                        .voice_channels
                        .iter()
                        .find(|each| each.id == *channel)
                        .map(|each| (server.name.clone(), each.name.clone()))
                })
                .unwrap_or_else(|| {
                    let call = snapshot
                        .conversations
                        .iter()
                        .find(|dm| dm.id == *channel)
                        .map(|dm| dm.name.clone())
                        .unwrap_or_default();
                    (String::new(), call)
                });
            found.insert(
                member.user_id.clone(),
                Place {
                    channel_id: channel.clone(),
                    server: place.0,
                    channel: place.1,
                },
            );
        }
    }
    found
}

/// What a PRESENCE_UPDATE says of whom: their user id, status, and the
/// first activity they're doing beyond a custom status.
pub fn presence_of(data: &Value) -> Option<(&str, &str, Option<&str>)> {
    let user = data["user"]["id"].as_str().filter(|id| !id.is_empty())?;
    let status = data["status"].as_str().unwrap_or_default();
    let activity = data["activities"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|activity| activity["type"].as_u64() != Some(4))
        .and_then(|activity| activity["name"].as_str());
    Some((user, status, activity))
}

/// The lab, and whose it is: the account it was read from disk for.
struct Store {
    lab: Lab,
    owner: Option<String>,
}

static STORE: Mutex<Option<Store>> = Mutex::new(None);
/// Counts the lab's changes, so the window reads it again only then.
static VERSION: AtomicU64 = AtomicU64::new(0);
/// A write is waiting.
static SAVING: AtomicBool = AtomicBool::new(false);
/// Presence Lab is on, as Settings say: off unless turned on.
static ON: AtomicBool = AtomicBool::new(false);
/// The account whose lab was asked to be read.
static ASKED: Mutex<Option<String>> = Mutex::new(None);

fn with<T>(act: impl FnOnce(&mut Lab) -> T) -> T {
    let mut store = STORE.lock().unwrap_or_else(PoisonError::into_inner);
    let store = store.get_or_insert_with(|| Store {
        lab: Lab::default(),
        owner: None,
    });
    act(&mut store.lab)
}

/// Whether it logs.
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Turns it on or off, and the presence changes it logs, as Settings'
/// switches do. Off, the voice sessions going on end.
pub fn set(on: bool, presence: bool) {
    let was = ON.swap(on, Ordering::Relaxed);
    backcord_discord::live_watch::on_presence((on && presence).then_some(heard as fn(&Value)));
    if was && !on && with(|lab| lab.end_voice(None, crate::clock::now_ms())) {
        changed();
    }
}

/// Counts the lab's changes.
pub fn version() -> u64 {
    VERSION.load(Ordering::Relaxed)
}

/// The people followed, in the order they were added.
pub fn people() -> Vec<Person> {
    with(|lab| lab.people.clone())
}

/// The sessions, oldest first.
pub fn sessions() -> Vec<Session> {
    with(|lab| lab.sessions.clone())
}

/// Something done to the lab from the window.
pub fn change(act: impl FnOnce(&mut Lab) -> bool) -> bool {
    let changed_it = with(act);
    if changed_it {
        changed();
    }
    changed_it
}

/// Empties the lab, on disk too. Discord is told nothing.
pub fn clear() {
    with(|lab| *lab = Lab::default());
    VERSION.fetch_add(1, Ordering::Relaxed);
    if cache::keeps_files() {
        std::thread::spawn(|| cache::keep_presence_lab(None::<&()>));
    }
}

/// Takes in a Discord snapshot: where each active person followed is in
/// voice. It reads the voice states the snapshot already holds.
pub fn observe(snapshot: &Snapshot) {
    if !on() {
        return;
    }
    if let Some(me) = snapshot.user_id.as_deref() {
        read(me);
    }
    if snapshot.status != backcord_discord::service::Status::Online {
        return;
    }
    let active: Vec<String> = with(|lab| {
        lab.people
            .iter()
            .filter(|person| person.active)
            .map(|person| person.id.clone())
            .collect()
    });
    if active.is_empty() {
        return;
    }
    let places = places(snapshot, &active);
    let now = crate::clock::now_ms();
    let logged = with(|lab| {
        // Each is taken in, whether those before logged or not.
        active
            .iter()
            .filter(|user| lab.voice(user, places.get(*user), now))
            .count()
            > 0
    });
    if logged {
        changed();
    }
}

/// A PRESENCE_UPDATE as the gateway sent it, while presence changes are
/// logged.
fn heard(data: &Value) {
    if !on() {
        return;
    }
    let Some((user, status, activity)) = presence_of(data) else {
        return;
    };
    if with(|lab| lab.presence(user, status, activity, crate::clock::now_ms())) {
        changed();
    }
}

/// Reads the lab kept for `me` once, off the window's thread.
fn read(me: &str) {
    let mut asked = ASKED.lock().unwrap_or_else(PoisonError::into_inner);
    if asked.as_deref() == Some(me) || !cache::keeps_files() {
        return;
    }
    *asked = Some(me.to_owned());
    let me = me.to_owned();
    std::thread::spawn(move || load(&me));
}

/// Reads the lab kept for the account `me`, unless it was; what was
/// logged meanwhile goes after it. Another account's goes.
fn load(me: &str) {
    let kept: Lab = cache::presence_lab().unwrap_or_default();
    {
        let mut store = STORE.lock().unwrap_or_else(PoisonError::into_inner);
        let store = store.get_or_insert_with(|| Store {
            lab: Lab::default(),
            owner: None,
        });
        if store.owner.as_deref() == Some(me) {
            return;
        }
        let caught = std::mem::replace(&mut store.lab, kept);
        if store.owner.is_none() {
            for person in caught.people {
                store.lab.follow(person);
            }
            for session in caught.sessions {
                store.lab.push(session);
            }
        }
        store.owner = Some(me.to_owned());
    }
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

/// Writes the lab, unless it wasn't read yet.
fn write() {
    let store = STORE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(store) = store.as_ref()
        && store.owner.is_some()
    {
        cache::keep_presence_lab(Some(&store.lab));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use backcord_discord::service::{Conversation, VoiceMember};
    use serde_json::json;

    use super::*;

    const DAY: u64 = 24 * 60 * 60 * 1000;

    fn person(id: &str, active: bool) -> Person {
        Person {
            id: id.into(),
            name: format!("Person {id}"),
            active,
            ..Person::default()
        }
    }

    fn lounge() -> Place {
        Place {
            channel_id: "12".into(),
            server: "Test".into(),
            channel: "Lounge".into(),
        }
    }

    /// Noon of a June day on this computer's calendar, which no clock
    /// change is near.
    fn noon() -> u64 {
        use chrono::TimeZone;
        let day = chrono::NaiveDate::from_ymd_opt(2026, 6, 15)
            .and_then(|day| day.and_hms_opt(12, 0, 0))
            .unwrap();
        chrono::Local
            .from_local_datetime(&day)
            .earliest()
            .unwrap()
            .timestamp_millis() as u64
    }

    #[test]
    fn a_followed_active_person_in_voice_is_a_session_a_paused_or_unfollowed_one_isnt() {
        let mut lab = Lab::default();
        assert!(lab.follow(person("1", true)));
        assert!(lab.follow(person("2", false)));
        assert!(!lab.follow(person("1", true)), "once");
        assert!(lab.voice("1", Some(&lounge()), 1_000));
        assert!(!lab.voice("2", Some(&lounge()), 1_000), "paused");
        assert!(!lab.voice("3", Some(&lounge()), 1_000), "not followed");
        assert!(!lab.voice("1", Some(&lounge()), 2_000), "still there");
        assert_eq!(lab.sessions.len(), 1);
        let session = &lab.sessions[0];
        assert_eq!(
            (session.user.as_str(), session.place(), session.start),
            ("1", "Test › Lounge".to_owned(), 1_000)
        );
        assert!(session.ongoing());
        assert!(lab.voice("1", None, 61_000), "left");
        assert_eq!(lab.sessions[0].duration, Some(60_000));

        // Moving starts another; pausing ends the one going on.
        lab.voice("1", Some(&lounge()), 70_000);
        let den = Place {
            channel_id: "13".into(),
            channel: "Den".into(),
            ..lounge()
        };
        assert!(lab.voice("1", Some(&den), 80_000));
        assert_eq!(lab.sessions[1].duration, Some(10_000));
        assert!(lab.set_active("1", false, 90_000));
        assert_eq!(lab.sessions[2].duration, Some(10_000));
        assert!(!lab.voice("1", Some(&lounge()), 95_000));
        assert_eq!(lab.sessions.len(), 3);
        assert!(lab.unfollow("1"));
        assert!(lab.sessions.is_empty(), "their sessions go with them");
    }

    #[test]
    fn presence_changes_log_once_each_for_the_active() {
        let mut lab = Lab::default();
        lab.follow(person("1", true));
        lab.follow(person("2", false));
        assert!(lab.presence("1", "online", None, 1));
        assert!(!lab.presence("1", "online", None, 2), "no change");
        assert!(lab.presence("1", "online", Some("Chess"), 3));
        assert!(!lab.presence("1", "online", Some("Chess"), 4));
        assert!(lab.presence("1", "idle", Some("Chess"), 5));
        assert!(!lab.presence("2", "dnd", Some("Chess"), 5), "paused");
        let details: Vec<(&str, bool)> = lab
            .sessions
            .iter()
            .map(|session| (session.detail.as_str(), session.activity))
            .collect();
        assert_eq!(
            details,
            [("online", false), ("Chess", true), ("idle", false)]
        );
        let update = json!({
            "user": {"id": "1"}, "status": "dnd",
            "activities": [{"type": 4, "name": "Custom Status"}, {"type": 0, "name": "Chess"}]
        });
        assert_eq!(presence_of(&update), Some(("1", "dnd", Some("Chess"))));
    }

    #[test]
    fn a_manual_session_is_added_for_someone_followed() {
        let mut lab = Lab::default();
        lab.follow(person("1", false));
        let manual = Manual {
            server: " Test ".into(),
            channel: "Lounge".into(),
            start: 5_000,
            duration: 30 * 60_000,
            notes: "met there".into(),
        };
        assert!(
            lab.add_manual("9", manual.clone()).is_none(),
            "not followed"
        );
        assert!(lab.add_manual("1", manual).is_some(), "paused or not");
        let session = &lab.sessions[0];
        assert_eq!(session.source, Source::Manual);
        assert_eq!(session.place(), "Test › Lounge");
        assert_eq!(session.duration, Some(30 * 60_000));
        assert_eq!(lab.found("met").len(), 1);
        assert_eq!(lab.found("person 1").len(), 1, "by their name");
        assert!(lab.found("nowhere").is_empty());
    }

    #[test]
    fn the_cadence_counts_sessions_per_day_over_two_weeks() {
        let now = noon();
        let mut lab = Lab::default();
        lab.follow(person("1", true));
        for start in [
            now,
            now - DAY,
            now - DAY + 60_000,
            now - 13 * DAY,
            now - 20 * DAY,
        ] {
            lab.add_manual(
                "1",
                Manual {
                    start,
                    duration: 1,
                    ..Manual::default()
                },
            );
        }
        let days = lab.cadence("1", now);
        assert_eq!(days[DAYS - 1], 1, "today");
        assert_eq!(days[DAYS - 2], 2, "yesterday");
        assert_eq!(days[0], 1, "thirteen days back");
        assert_eq!(days.iter().sum::<u32>(), 4, "twenty days back is out");
        assert_eq!(lab.cadence("2", now), [0; DAYS]);
    }

    #[test]
    fn places_come_from_the_voice_states_a_snapshot_holds() {
        let server = backcord_discord::ready::server(&json!({
            "id": "10", "properties": {"name": "Test"},
            "channels": [{"id": "12", "type": 2, "name": "Lounge", "position": 0}],
        }))
        .unwrap();
        let in_voice = |user: &str| VoiceMember {
            user_id: user.into(),
            name: String::new(),
            avatar: String::new(),
            muted: false,
            deafened: false,
            server_muted: false,
            server_deafened: false,
            streaming: false,
            video: false,
            suppressed: false,
            requested_to_speak: None,
            elsewhere: false,
            tag: None,
            style: None,
            color: None,
        };
        let snapshot = Snapshot {
            servers: vec![backcord_discord::marked::MarkedServer {
                server: Arc::new(server),
                marks: Arc::default(),
            }],
            conversations: vec![Arc::new(Conversation {
                id: "21".into(),
                name: "Sam".into(),
                ..Default::default()
            })],
            voice: HashMap::from([
                ("12".to_owned(), vec![in_voice("1"), in_voice("5")]),
                ("21".to_owned(), vec![in_voice("2")]),
            ]),
            ..Default::default()
        };
        let places = places(&snapshot, &["1".into(), "2".into()]);
        assert_eq!(places.len(), 2, "5 isn't followed");
        assert_eq!(places["1"].server, "Test");
        assert_eq!(places["1"].channel, "Lounge");
        assert_eq!(places["2"].server, "");
        assert_eq!(places["2"].channel, "Sam");
    }
}
