//! Backy Scanner's Presence Lab, off unless turned on: a list of people
//! this account chose to follow, each with their name, avatar, its notes
//! and an Active/Paused switch, and the sessions BACKCORD logs of them from
//! what Discord already sends it. While a person is active, each stretch
//! they're seen in a voice channel (the voice states every snapshot holds,
//! VOICE_STATE_UPDATE's) is a session with its server, channel, start and
//! length; with "Log presence changes" on, each status they change to and
//! each activity they start is one too: the presences the gateway delivers
//! as a session starts (READY_SUPPLEMENTAL's, GUILD_CREATE's, a member
//! list's) as well as each PRESENCE_UPDATE after, all heard through
//! `backcord_discord::sightings::on_saw`. Someone already in voice when
//! the data comes, or when they're followed or made active, has their
//! session opened then ([`catch_up`]). Sessions can also be written in by
//! hand. Nothing is asked of Discord for it: no profile, no member list,
//! no request of its own.
//!
//! The lab lives in memory, up to [`MOST`] sessions, and on disk encrypted
//! for the login (`backcord_discord::cache::presence_lab`); it is never
//! uploaded. The window reads it through [`people`], [`sessions`] and
//! [`version`]; `Application::show_snapshot` hands it each snapshot.

use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex, PoisonError, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use backcord_discord::{
    cache::{self, FilesOf, Halves},
    service::Snapshot,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::left_account::Turns;

/// The most sessions kept: the oldest go first.
pub const MOST: usize = 20_000;
/// The days the cadence strip counts, today the last.
pub const DAYS: usize = 14;
/// How long changes rest before the lab is written: one write for a burst.
const SAVE_AFTER: Duration = Duration::from_secs(2);
/// The most sessions written beside the whole lab before it's written again.
const LATEST: usize = 250;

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
#[derive(Debug, Default)]
pub struct Lab {
    pub people: Vec<Person>,
    pub sessions: Vec<Session>,
    /// The next session's id.
    next: u64,
    /// Each person's status and activity as last heard, so only changes
    /// are logged; not kept on disk.
    last: HashMap<String, (String, Option<String>)>,
    /// How often the whole lab was written.
    stamp: u64,
    /// The sessions the whole lab on disk hasn't as they are, by id.
    fresh: HashSet<u64>,
    /// One it has went, or it isn't this one, or some of it is only apart.
    rewrite: bool,
}

/// The lab on disk: whole, or the people and the sessions that changed
/// since it was, which name the whole one they go with.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Filed {
    people: Vec<Person>,
    sessions: Vec<Session>,
    #[serde(default)]
    next: u64,
    #[serde(default)]
    stamp: u64,
}

/// What a write puts on disk.
#[derive(Debug, PartialEq, Eq)]
enum Part {
    Whole(Filed),
    Latest(Filed),
}

impl Part {
    /// Writes it among the files of the login `of`; whether it's kept.
    fn keep(&self, of: &FilesOf) -> bool {
        match self {
            Self::Whole(lab) => Halves::PresenceLab.keep_whole(lab, of),
            Self::Latest(changes) => Halves::PresenceLab.keep_latest(Some(changes), of),
        }
    }
}

impl Lab {
    /// The lab as it was on disk: the whole one, with what changed since on
    /// top, unless the whole one was written after it.
    fn read(whole: Option<Filed>, latest: Option<Filed>) -> Self {
        // A BACKCORD before 1.9.9 wrote it, without a stamp.
        if whole.as_ref().is_some_and(|whole| whole.stamp == 0)
            && latest.as_ref().is_some_and(|latest| latest.stamp > 0)
        {
            return Self::read_older(whole, latest);
        }
        let whole = whole.unwrap_or_default();
        let after = |sessions: &[Session]| {
            let last = sessions.iter().map(|session| session.id).max();
            last.map_or(0, |id| id.saturating_add(1))
        };
        let mut lab = Self {
            next: whole.next.max(after(&whole.sessions)),
            people: whole.people,
            sessions: whole.sessions,
            stamp: whole.stamp,
            ..Self::default()
        };
        if let Some(latest) = latest.filter(|latest| latest.stamp >= lab.stamp) {
            // The one they go with isn't there.
            lab.rewrite = latest.stamp > lab.stamp;
            lab.stamp = latest.stamp;
            lab.people = latest.people;
            lab.next = lab.next.max(latest.next).max(after(&latest.sessions));
            for session in latest.sessions {
                lab.put(session);
            }
        }
        lab
    }

    /// As [`Self::read`], the whole one written after the changes by a BACKCORD
    /// before 1.9.9, which neither read nor deleted them: the lab has what
    /// either says, the people as the whole one, written later, has them.
    fn read_older(whole: Option<Filed>, latest: Option<Filed>) -> Self {
        let mut latest = latest.unwrap_or_default();
        let whole = whole.unwrap_or_default();
        let mut people = whole.people.clone();
        for person in std::mem::take(&mut latest.people) {
            if !people.iter().any(|known| known.id == person.id) {
                people.push(person);
            }
        }
        latest.people = people;
        latest.stamp = latest.stamp.max(1);
        let stamp = latest.stamp;
        let mut lab = Self::read(Some(Filed { stamp, ..whole }), Some(latest));
        lab.sessions.sort_by_key(|session| session.start);
        lab.rewrite = true;
        lab
    }

    /// Adds a session read, in place of the same one there.
    fn put(&mut self, session: Session) {
        let same = self.sessions.iter().rposition(|known| {
            known.id == session.id && known.start == session.start && known.user == session.user
        });
        if let Some(same) = same {
            self.fresh.insert(session.id);
            self.sessions[same] = session;
        } else if self.sessions.iter().any(|known| known.id == session.id) {
            self.push(session);
        } else {
            self.append(session);
        }
    }

    /// Empties it. How often it was written goes on: changes still on disk are
    /// older than the next whole lab, and stay out.
    fn empty(&mut self) {
        *self = Self {
            stamp: self.stamp,
            rewrite: true,
            ..Self::default()
        };
    }

    /// What's to be written now: only what changed, unless that's more than
    /// [`LATEST`] sessions or one written went. A whole lab counts as
    /// written from here on.
    fn part(&mut self) -> Part {
        if !self.rewrite && self.fresh.len() <= LATEST {
            let fresh = |session: &&Session| self.fresh.contains(&session.id);
            return Part::Latest(Filed {
                people: self.people.clone(),
                sessions: self.sessions.iter().filter(fresh).cloned().collect(),
                next: self.next,
                stamp: self.stamp,
            });
        }
        self.stamp += 1;
        self.fresh.clear();
        self.rewrite = false;
        Part::Whole(Filed {
            people: self.people.clone(),
            sessions: self.sessions.clone(),
            next: self.next,
            stamp: self.stamp,
        })
    }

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
        self.retain_sessions(|session| session.user != user);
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
        self.append(session);
        id
    }

    /// Adds `session` with the id it has; the oldest past [`MOST`] go.
    fn append(&mut self, session: Session) {
        self.fresh.insert(session.id);
        self.sessions.push(session);
        let over = self.sessions.len().saturating_sub(MOST);
        self.sessions.drain(..over);
    }

    /// Lets go of the sessions `keep` isn't true of; whether any went.
    fn retain_sessions(&mut self, keep: impl FnMut(&Session) -> bool) -> bool {
        let before = self.sessions.len();
        self.sessions.retain(keep);
        let gone = self.sessions.len() != before;
        self.rewrite |= gone;
        gone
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
            self.fresh.insert(session.id);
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

    /// Takes out the session `id`, as its Remove on the page does.
    pub fn remove_session(&mut self, id: u64) -> bool {
        self.retain_sessions(|session| session.id != id)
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

    /// Takes in where each active person followed is in voice at `at`, as
    /// `snapshot` says, whenever its voice states came: someone there
    /// already has their session opened; whether any was logged.
    pub fn in_voice(&mut self, snapshot: &Snapshot, at: u64) -> bool {
        if snapshot.status != backcord_discord::service::Status::Online {
            return false;
        }
        let active: Vec<String> = self
            .people
            .iter()
            .filter(|person| person.active)
            .map(|person| person.id.clone())
            .collect();
        if active.is_empty() {
            return false;
        }
        let places = places(snapshot, &active);
        // Each is taken in, whether those before logged or not.
        active
            .iter()
            .filter(|user| self.voice(user, places.get(*user), at))
            .count()
            > 0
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
    found_at(sessions, people, words)
        .into_iter()
        .map(|at| &sessions[at])
        .collect()
}

/// [`found`], as their places among `sessions`, to keep beside them.
pub fn found_at(sessions: &[Session], people: &[Person], words: &str) -> Vec<usize> {
    let name = |user: &str| {
        people
            .iter()
            .find(|person| person.id == user)
            .map_or("", |person| person.name.as_str())
    };
    let mut found: Vec<usize> = (0..sessions.len())
        .filter(|at| {
            let session = &sessions[*at];
            session.matches(words, name(&session.user))
        })
        .collect();
    found.sort_by(|a, b| {
        let (a, b) = (&sessions[*a], &sessions[*b]);
        b.start.cmp(&a.start).then(b.id.cmp(&a.id))
    });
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
    let (status, activity) = presence_parts(data);
    Some((user, status, activity))
}

/// What a presence says, whoever's it is: the status, and the first
/// activity beyond a custom status. READY_SUPPLEMENTAL's name their user
/// apart, as `user_id`.
pub fn presence_parts(data: &Value) -> (&str, Option<&str>) {
    let status = data["status"].as_str().unwrap_or_default();
    let activity = data["activities"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|activity| activity["type"].as_u64() != Some(4))
        .and_then(|activity| activity["name"].as_str());
    (status, activity)
}

/// Someone BACKCORD already knows, as Presence Lab's picker offers them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Known {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
    pub from: KnownFrom,
}

/// Where the picker knows someone from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KnownFrom {
    Friend,
    Dm,
    #[default]
    Member,
}

/// The lab, and whose it is: the account it was read from disk for.
struct Store {
    lab: Lab,
    owner: Option<String>,
}

impl Store {
    /// Ends the voice sessions going on, and what's then to be written,
    /// unless the lab wasn't read yet: all of it, for the next BACKCORD may be
    /// one that doesn't read what changed apart.
    fn finish(&mut self) -> Option<Part> {
        self.owner.as_ref()?;
        self.lab.end_voice(None, crate::clock::now_ms());
        self.lab.rewrite = true;
        Some(self.lab.part())
    }
}

/// Whose turn it is to write the lab, and what the accounts left had to;
/// [`STORE`] isn't held meanwhile, which the window reads.
static TURNS: Turns<(Part, FilesOf)> = Turns::new(
    |(part, of)| part.keep(of),
    |(_, first), (_, then)| first.same_login(then),
);

/// Writes what `take` says is to be written.
fn write_part(take: impl FnOnce(&mut Store) -> Option<Part>) {
    let _writing = TURNS.turn();
    let taken = {
        let mut store = STORE.lock().unwrap_or_else(PoisonError::into_inner);
        // Whose it is, while it's the store's: left from here on, it's still
        // written as that login's.
        FilesOf::now().and_then(|of| {
            let store = store.as_mut()?;
            let owner = store.owner.clone();
            Some((take(store)?, of, owner))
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
        Some(store) => store.lab.rewrite = true,
        // Left meanwhile, nobody else has it any more.
        None => TURNS.put_back((part, of), "backcord-lab-left"),
    }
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
/// The last snapshot taken in, while the core holds it: [`catch_up`]
/// reads where people are in voice from it.
static LAST: Mutex<Option<Weak<Snapshot>>> = Mutex::new(None);
/// The presences heard before the lab was read from disk, the latest of
/// each person, with when: they're taken in once it is.
static EARLY: Mutex<Option<HashMap<String, Heard>>> = Mutex::new(None);
/// The most people [`EARLY`] holds; past it, the rest wait for their
/// next change.
const EARLY_MOST: usize = 20_000;

/// A presence heard: status, activity, when.
type Heard = (String, Option<String>, u64);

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
    backcord_discord::sightings::on_saw((on && presence).then_some(saw as fn(&str, &Value)));
    if was && !on && with(|lab| lab.end_voice(None, crate::clock::now_ms())) {
        changed();
    }
    if on && !was {
        catch_up();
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

#[cfg(feature = "test-fixtures")]
thread_local! {
    /// This thread changed the lab: a test that leaves its account doesn't
    /// drop the lab of another going on beside it.
    static CHANGED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Something done to the lab from the window.
pub fn change(act: impl FnOnce(&mut Lab) -> bool) -> bool {
    #[cfg(feature = "test-fixtures")]
    CHANGED.set(true);
    let changed_it = with(act);
    if changed_it {
        changed();
    }
    changed_it
}

/// Empties the lab, on disk too. Discord is told nothing.
pub fn clear() {
    with(Lab::empty);
    VERSION.fetch_add(1, Ordering::Relaxed);
    if let Some(of) = FilesOf::now() {
        backcord_discord::threads::on_its_own("backcord-lab-clear", move || {
            {
                let _writing = TURNS.turn();
                TURNS.let_go_of(&of);
                Halves::PresenceLab.delete(&of);
                // Those logged meanwhile may have been written, and gone.
                with(|lab| lab.rewrite = true);
            }
            // Written over, should a file not have let itself be deleted.
            changed();
        });
    }
}

/// Takes in a Discord snapshot: where each active person followed is in
/// voice. It reads the voice states the snapshot already holds, those of
/// READY and GUILD_CREATE as well as the changes since.
pub fn observe(snapshot: &Arc<Snapshot>) {
    *LAST.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::downgrade(snapshot));
    if !on() {
        return;
    }
    if let Some(me) = snapshot.user_id.as_deref() {
        read(me);
    }
    in_voice(snapshot);
}

/// Opens the session of each active person followed already in voice, as
/// the last snapshot says, and ends those of whoever left: as the lab is
/// read from disk, turned on, or someone is followed or made active, with
/// no need to wait for the next change.
pub fn catch_up() {
    if !on() {
        return;
    }
    let last = LAST
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .and_then(Weak::upgrade);
    if let Some(snapshot) = last {
        in_voice(&snapshot);
    }
}

/// Takes in where each active person followed is in voice, as `snapshot`
/// says: the core hands it the snapshot it holds as someone is followed
/// or made active, so their session opens at once. The window asks only
/// while its Settings have the lab on.
pub fn take_in(snapshot: &Snapshot) {
    in_voice(snapshot);
}

/// Where each active person followed is in voice, as `snapshot` says.
fn in_voice(snapshot: &Snapshot) {
    let now = crate::clock::now_ms();
    if with(|lab| lab.in_voice(snapshot, now)) {
        changed();
    }
}

/// A presence the gateway sent, of `user`, while presence changes are
/// logged: one a session starts with, or a PRESENCE_UPDATE. Before the
/// lab is read from disk, the latest of each person waits in [`EARLY`].
fn saw(user: &str, data: &Value) {
    if !on() || user.is_empty() {
        return;
    }
    let (status, activity) = presence_parts(data);
    let now = crate::clock::now_ms();
    let logged = {
        let mut store = STORE.lock().unwrap_or_else(PoisonError::into_inner);
        let store = store.get_or_insert_with(|| Store {
            lab: Lab::default(),
            owner: None,
        });
        if store.owner.is_none() && cache::keeps_files() {
            let mut early = EARLY.lock().unwrap_or_else(PoisonError::into_inner);
            let early = early.get_or_insert_with(HashMap::new);
            if early.len() < EARLY_MOST || early.contains_key(user) {
                early.insert(
                    user.to_owned(),
                    (status.to_owned(), activity.map(str::to_owned), now),
                );
            }
            false
        } else {
            store.lab.presence(user, status, activity, now)
        }
    };
    if logged {
        changed();
    }
}

/// Takes the presences heard before the lab was read into `lab`: only
/// those of the active people followed are logged.
fn take_early(lab: &mut Lab, early: HashMap<String, Heard>) -> bool {
    let mut logged = false;
    for (user, (status, activity, at)) in early {
        logged |= lab.presence(&user, &status, activity.as_deref(), at);
    }
    logged
}

/// Reads the lab kept for `me` once, off the window's thread.
fn read(me: &str) {
    let mut asked = ASKED.lock().unwrap_or_else(PoisonError::into_inner);
    if asked.as_deref() == Some(me) || !cache::keeps_files() {
        return;
    }
    *asked = Some(me.to_owned());
    let me = me.to_owned();
    backcord_discord::threads::on_its_own("backcord-lab-read", move || load(&me));
}

/// Reads the lab kept for the account `me`, unless it was; what was
/// logged meanwhile goes after it. Another account's goes.
fn load(me: &str) {
    let session = cache::current_session();
    // Left and signed in again: what was still to write is read too.
    drop(TURNS.turn());
    let halves = Halves::PresenceLab;
    let older = halves.whole_is_newer();
    let (whole, latest): (Option<Filed>, Option<Filed>) =
        (cache::presence_lab(), cache::presence_lab_latest());
    // What was written apart goes in the whole lab at once, when BACKCORD ended
    // without closing; and one without a stamp gets it.
    let fold = halves.all_read([whole.is_some(), latest.is_some()])
        && (latest.is_some() || whole.as_ref().is_some_and(|whole| whole.stamp == 0));
    let mut kept = if older && whole.as_ref().is_some_and(|whole| whole.stamp == 0) {
        Lab::read_older(whole, latest)
    } else {
        Lab::read(whole, latest)
    };
    kept.rewrite |= fold;
    {
        let mut asked = ASKED.lock().unwrap_or_else(PoisonError::into_inner);
        let now = cache::current_session();
        if !crate::send_trail::still_asked(&mut asked, me, session, now) {
            return;
        }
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
        let early = EARLY
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .unwrap_or_default();
        if take_early(&mut store.lab, early) {
            changed();
        }
    }
    VERSION.fetch_add(1, Ordering::Relaxed);
    if fold {
        write();
    }
    catch_up();
}

fn changed() {
    VERSION.fetch_add(1, Ordering::Relaxed);
    if !cache::keeps_files() {
        return;
    }
    if !SAVING.swap(true, Ordering::AcqRel) {
        let started = backcord_discord::threads::on_its_own("backcord-lab-save", || {
            std::thread::sleep(SAVE_AFTER);
            SAVING.store(false, Ordering::Release);
            write();
        });
        if !started {
            SAVING.store(false, Ordering::Release);
        }
    }
}

/// Ends the voice sessions going on and writes the lab at once, as BACKCORD
/// closes: left open, the next start would end them only then.
pub fn flush() {
    write_part(Store::finish);
}

/// Writes the lab and lets go of it, as BACKCORD leaves its account: a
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
        // One not read from disk yet is dropped unwritten: left here, it
        // would go into the next account's as that one is read.
        let left = STORE
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take_if(|store| store.owner.is_some() || ours);
        if let Some(part) = left.and_then(|mut left| left.finish())
            && let Some(of) = FilesOf::now()
        {
            TURNS.leave((part, of), "backcord-lab-left");
        }
    }
    *LAST.lock().unwrap_or_else(PoisonError::into_inner) = None;
    *EARLY.lock().unwrap_or_else(PoisonError::into_inner) = None;
    VERSION.fetch_add(1, Ordering::Relaxed);
}

/// Writes what changed of the lab, unless it wasn't read yet.
fn write() {
    write_part(|store| store.owner.is_some().then(|| store.lab.part()));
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
        let id = lab.sessions[0].id;
        assert!(lab.remove_session(id));
        assert!(!lab.remove_session(id), "once");
        assert!(lab.sessions.is_empty());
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
    fn presences_heard_before_the_lab_was_read_are_taken_in_for_the_active() {
        let mut lab = Lab::default();
        lab.follow(person("1", true));
        lab.follow(person("2", false));
        let early = HashMap::from([
            (
                "1".to_owned(),
                ("idle".to_owned(), Some("Chess".to_owned()), 7),
            ),
            ("2".to_owned(), ("dnd".to_owned(), None, 7)),
            ("3".to_owned(), ("online".to_owned(), None, 7)),
        ]);
        assert!(take_early(&mut lab, early));
        let logged: Vec<(&str, &str, u64)> = lab
            .sessions
            .iter()
            .map(|session| {
                (
                    session.user.as_str(),
                    session.detail.as_str(),
                    session.start,
                )
            })
            .collect();
        assert_eq!(logged, [("1", "idle", 7), ("1", "Chess", 7)]);
        // READY_SUPPLEMENTAL's presences name their user apart.
        let merged = json!({"user_id": "1", "status": "online", "activities": []});
        assert_eq!(presence_parts(&merged), ("online", None));
    }

    #[test]
    fn someone_already_in_voice_when_the_data_comes_has_a_session_at_once() {
        let server = backcord_discord::ready::server(&json!({
            "id": "10", "properties": {"name": "Test"},
            "channels": [{"id": "12", "type": 2, "name": "Lounge", "position": 0}],
        }))
        .unwrap();
        // In voice already as READY came: the snapshot holds it.
        let snapshot = Snapshot {
            status: backcord_discord::service::Status::Online,
            servers: vec![backcord_discord::marked::MarkedServer {
                server: Arc::new(server),
                marks: Arc::default(),
            }],
            voice: backcord_discord::service::VoiceMap::from([(
                "12".to_owned(),
                vec![VoiceMember {
                    user_id: "1".into(),
                    ..voice_member()
                }],
            )]),
            ..Default::default()
        };
        let mut lab = Lab::default();
        assert!(!lab.in_voice(&snapshot, 1_000), "no one followed yet");
        lab.follow(person("1", true));
        assert!(lab.in_voice(&snapshot, 2_000), "followed: open at once");
        assert!(!lab.in_voice(&snapshot, 3_000), "once");
        let session = &lab.sessions[0];
        assert_eq!(
            (session.place(), session.start),
            ("Test › Lounge".to_owned(), 2_000)
        );
        assert!(session.ongoing());
        let offline = Snapshot {
            status: backcord_discord::service::Status::Connecting,
            ..Default::default()
        };
        assert!(!lab.in_voice(&offline, 4_000), "not before it's online");
    }

    fn voice_member() -> VoiceMember {
        VoiceMember {
            user_id: String::new(),
            name: String::new(),
            avatar: String::new(),
            decoration: None,
            muted: false,
            deafened: false,
            server_muted: false,
            server_deafened: false,
            streaming: false,
            video: false,
            suppressed: false,
            requested_to_speak: None,
            elsewhere: false,
            session: None,
            tag: None,
            style: None,
            color: None,
        }
    }

    #[test]
    fn a_lab_never_read_goes_with_its_account() {
        let followed = || people().iter().any(|person| person.id == "970041");
        change(|lab| lab.follow(person("970041", true)));
        leave_account();
        assert!(!followed(), "not the next account's");
    }

    /// Each session wrote all 20,000 again, with the lab locked meanwhile.
    #[test]
    fn only_what_changed_is_written_until_something_written_goes() {
        let mut lab = Lab::default();
        lab.follow(person("970050", true));
        for at in 0..=LATEST as u64 {
            lab.push(Session {
                user: "970050".into(),
                start: at,
                // Over: someone is in one voice channel at a time.
                duration: Some(1),
                ..Session::default()
            });
        }
        let Part::Whole(whole) = lab.part() else {
            panic!("past so many, the whole lab");
        };
        // A session starts, another ends, someone gets a note.
        assert!(lab.voice("970050", Some(&lounge()), 1000));
        assert!(lab.voice("970050", None, 3000));
        assert!(lab.set_notes("970050", "a friend"));
        let Part::Latest(latest) = lab.part() else {
            panic!("only what changed");
        };
        assert_eq!(latest.sessions.len(), 1);
        let same = |read: &Lab| {
            assert_eq!(read.sessions, lab.sessions);
            assert_eq!(read.people, lab.people);
            assert_eq!(read.next, lab.next);
        };
        let mut read = Lab::read(Some(whole), Some(latest.clone()));
        same(&read);
        assert_eq!(read.part(), Part::Latest(latest.clone()), "still to go");
        // One written going has the whole lab written without it...
        let gone = lab.sessions[0].id;
        assert!(lab.remove_session(gone));
        let Part::Whole(newer) = lab.part() else {
            panic!("the whole lab");
        };
        assert!(newer.sessions.iter().all(|session| session.id != gone));
        // ...and the changes before it are its already, after a crash too.
        let read = Lab::read(Some(newer.clone()), Some(latest));
        assert_eq!(read.sessions, newer.sessions);
        assert_eq!(read.people, newer.people);
    }

    /// BACKCORD 1.9.8 knows only the whole lab: started in between, it writes
    /// that anew, without a stamp, beside changes it never saw.
    #[test]
    fn what_changed_outlives_an_older_backcord() {
        let mut lab = Lab::default();
        lab.follow(person("970052", true));
        lab.rewrite = true;
        let Part::Whole(whole) = lab.part() else {
            panic!("the whole lab");
        };
        lab.follow(person("970053", true));
        assert!(lab.voice("970053", Some(&lounge()), 1000));
        assert!(lab.voice("970053", None, 2000));
        let Part::Latest(latest) = lab.part() else {
            panic!("only what changed");
        };
        let mut older = Filed { stamp: 0, ..whole };
        older.people[0].notes = "a friend".into();
        older.sessions.push(Session {
            id: older.next,
            user: "970052".into(),
            start: 5000,
            duration: Some(10),
            ..Session::default()
        });
        older.next += 1;
        // The changes, stamped or from a lab never written whole.
        for stamp in [latest.stamp, 0] {
            let latest = Filed {
                stamp,
                ..latest.clone()
            };
            let mut read = Lab::read_older(Some(older.clone()), Some(latest));
            assert_eq!(read.people.len(), 2);
            assert_eq!(read.people[0].notes, "a friend");
            let starts: Vec<u64> = read.sessions.iter().map(|session| session.start).collect();
            assert_eq!(starts, [1000, 5000], "oldest first");
            assert_ne!(read.sessions[0].id, read.sessions[1].id);
            assert!(matches!(read.part(), Part::Whole(whole) if whole.stamp > 0));
        }
        let read = Lab::read(Some(older), Some(latest));
        assert_eq!(read.sessions.len(), 2, "told by the stamp alone");
    }

    #[test]
    fn an_emptied_lab_stays_so_beside_the_changes_before() {
        let mut lab = Lab::default();
        lab.follow(person("970054", true));
        lab.rewrite = true;
        assert!(matches!(lab.part(), Part::Whole(_)));
        assert!(lab.voice("970054", Some(&lounge()), 1000));
        let Part::Latest(latest) = lab.part() else {
            panic!("only what changed");
        };
        lab.empty();
        let Part::Whole(whole) = lab.part() else {
            panic!("the whole lab");
        };
        let read = Lab::read(Some(whole), Some(latest));
        assert!(read.people.is_empty() && read.sessions.is_empty());
    }

    /// The next BACKCORD may be one that reads only the whole lab.
    #[test]
    fn as_backcord_closes_the_whole_lab_has_all() {
        let mut store = Store {
            lab: Lab::default(),
            owner: None,
        };
        store.lab.follow(person("970055", true));
        assert_eq!(store.finish(), None, "not read yet");
        store.owner = Some("1".into());
        assert!(store.lab.voice("970055", Some(&lounge()), 1000));
        let Some(Part::Whole(whole)) = store.finish() else {
            panic!("the whole lab");
        };
        assert_eq!(whole.people.len(), 1);
        assert!(!whole.sessions[0].ongoing());
    }

    /// The whole lab couldn't be read, or was never written.
    #[test]
    fn what_changed_is_read_without_the_whole_lab() {
        let mut lab = Lab::default();
        lab.follow(person("970051", true));
        assert!(lab.voice("970051", Some(&lounge()), 1000));
        let Part::Latest(latest) = lab.part() else {
            panic!("a small lab is written apart");
        };
        assert_eq!(Lab::read(None, Some(latest.clone())).sessions, lab.sessions);
        let later = Filed { stamp: 3, ..latest };
        let mut read = Lab::read(None, Some(later));
        assert_eq!(read.sessions, lab.sessions);
        assert!(matches!(read.part(), Part::Whole(whole) if whole.stamp == 4));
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
            ..voice_member()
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
            voice: backcord_discord::service::VoiceMap::from([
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
