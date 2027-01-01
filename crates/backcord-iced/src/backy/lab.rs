//! Backy Presence Lab's page (`backcord_core::presence_lab`), a dashboard:
//! its hero and tags; the cadence strip
//! of today's voice time; stat tiles, gauges, the week's activity and the
//! people seen most; the history, searched and grouped by day; the lab's
//! switches and Clear local lab; the people followed (added from a picker
//! of those BACKCORD knows, by id, or from a person's menu, Add to Backy
//! Presence Lab), each with their avatar, Active/Paused, notes and a cadence strip
//! of their sessions per day over the last two weeks; and a session
//! written in by hand.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use backcord_core::presence_lab::{self, DAYS, Known, KnownFrom, Manual, Person, Session, Source};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Task,
    widget::{Space, column, container, row, text},
};

use super::{
    Setting,
    kit::{self, Tone},
    setting, when,
};
use crate::{
    app::{App, Message},
    controls::{Kind, action, choices_within},
    ctx::{Ctx, Cx},
    elide::elide,
    fonts::BOLD,
    form::{self, switch},
    menus::{MenuAct, MenuRow},
    pictures::Icon,
    settings::Event as SettingsEvent,
};

/// The most sessions the history shows.
pub const SHOWN: usize = 100;
/// The most people the picker offers.
pub const PICKS: usize = 6;
const ADD_FIELD: &str = "backy-lab-add";
const SEARCH_FIELD: &str = "backy-lab-search";
const SERVER_FIELD: &str = "backy-lab-server";
const CHANNEL_FIELD: &str = "backy-lab-channel";
const START_FIELD: &str = "backy-lab-start";
const MINUTES_FIELD: &str = "backy-lab-minutes";
const NOTES_FIELD: &str = "backy-lab-notes";
/// The tallest a day's bar on a person's cadence strip stands.
const STRIP: f32 = 24.0;
/// A day, and a week, in milliseconds.
const DAY: u64 = 24 * 60 * 60 * 1000;
const WEEK: u64 = 7 * DAY;
/// The weekly time the Session load gauge measures against, in minutes, as
/// a 4 h ceiling.
const CEILING: u64 = 4 * 60;
/// The choices' width inside a panel.
const CHOICES_WIDTH: f32 = 560.0;
/// How old the picker's offer for a name typed may grow before it's made
/// again though nothing it's known to come from changed.
const OFFER_STANDS: Duration = Duration::from_secs(10);

/// Presence Lab as the page shows it: the lab as last read, the person
/// being added and the picker's offer, the search, and the session being
/// written in.
#[derive(Debug, Default)]
pub struct Lab {
    people: Vec<Person>,
    sessions: Vec<Session>,
    /// The day each session started on, in their order, and how far from UTC
    /// this computer's clock was when they were worked out, in seconds.
    days: Vec<Option<chrono::NaiveDate>>,
    zone: i32,
    /// The places of the sessions [`Lab::query`] finds, the newest first.
    hits: Vec<usize>,
    /// The lab's version it was read at; none before it was.
    version: Option<u64>,
    /// The name or user id typed to add.
    pub adding: String,
    /// The people BACKCORD knows the picker offers for what's typed.
    pub picker: Vec<Known>,
    /// What the picker's offer was made from, and when.
    offered: Option<(Offered, Instant)>,
    query: String,
    /// Whom the session written in is for, by id.
    pub manual_for: String,
    pub server: String,
    pub channel: String,
    /// When it started, as typed: `dd/mm/yyyy hh:mm`, or nothing for now.
    pub start: String,
    pub minutes: String,
    pub notes: String,
    /// What the last Add or Add session said.
    note: Option<String>,
    /// Clear local lab asks first.
    clearing: bool,
}

/// What the picker's offer comes from: the words typed, the lab's version
/// (those followed are left out), the counts of the changes to the people and
/// the rooms, this account, and the names known.
#[derive(Debug, PartialEq, Eq)]
struct Offered {
    typed: String,
    lab: Option<u64>,
    changes: (u64, u64),
    me: Option<String>,
    names: (u64, usize),
}

/// How far from UTC this computer's clock is now, in seconds.
fn zone_now() -> i32 {
    chrono::Local::now().offset().local_minus_utc()
}

impl Lab {
    /// Reads the lab again.
    pub fn read(&mut self) {
        self.version = Some(presence_lab::version());
        self.people = presence_lab::people();
        self.sessions = presence_lab::sessions();
        self.date();
        self.search();
    }

    /// Works out the day of each session, once rather than at each view.
    fn date(&mut self) {
        self.zone = zone_now();
        self.days = self
            .sessions
            .iter()
            .map(|session| presence_lab::day_of(session.start))
            .collect();
    }

    /// Finds the sessions the search asks for, once rather than at each view.
    fn search(&mut self) {
        self.hits = presence_lab::found_at(
            &self.sessions,
            &self.people,
            &self.query.trim().to_lowercase(),
        );
    }

    /// Whom the session written in is for, by their place among the
    /// people: the one the Person choice shows, the first until one is chosen
    /// or once that one isn't followed.
    fn manual_index(&self) -> usize {
        let mut people = self.people.iter();
        people
            .position(|person| person.id == self.manual_for)
            .unwrap_or_default()
    }

    /// Reads the lab again if it changed.
    pub fn fresh(&mut self) {
        if self.version != Some(presence_lab::version()) {
            self.read();
        } else if self.zone != zone_now() {
            self.date();
        }
    }

    #[cfg(test)]
    pub fn people(&self) -> &[Person] {
        &self.people
    }

    /// The sessions the search finds, the newest first.
    pub fn found(&self) -> Vec<&Session> {
        self.hits.iter().map(|at| &self.sessions[*at]).collect()
    }

    /// Each day's sessions of each person followed over the last two weeks,
    /// by user id, as [`presence_lab::cadence`] counts one's.
    fn cadences(&self, now: u64) -> HashMap<&str, [u32; DAYS]> {
        let mut cadences: HashMap<&str, [u32; DAYS]> = self
            .people
            .iter()
            .map(|person| (person.id.as_str(), [0; DAYS]))
            .collect();
        let today = presence_lab::day_of(now);
        for (session, day) in self.sessions.iter().zip(&self.days) {
            if let Some(back) = days_ago(today, *day)
                && let Some(days) = cadences.get_mut(session.user.as_str())
            {
                days[DAYS - 1 - back] += 1;
            }
        }
        cadences
    }

    /// The pictures the lab shows: the people's, and the picker's.
    pub fn pictures(&self) -> impl Iterator<Item = &str> {
        self.people
            .iter()
            .filter_map(|person| person.avatar.as_deref())
            .chain(
                self.picker
                    .iter()
                    .filter_map(|known| known.avatar.as_deref()),
            )
    }

    /// Offers the people BACKCORD knows for what's typed, those followed
    /// left out.
    fn offer(&mut self, app: &backcord_core::application::Application) {
        self.offered = Some((self.offered_from(app), Instant::now()));
        let followed: Vec<String> = self.people.iter().map(|person| person.id.clone()).collect();
        self.picker = app.known_people(&self.adding, &followed, PICKS);
    }

    /// What an offer made now would come from.
    fn offered_from(&self, app: &backcord_core::application::Application) -> Offered {
        let state = &app.state;
        Offered {
            typed: self.adding.clone(),
            lab: self.version,
            changes: (state.people_changes, state.list_changes),
            me: state.discord_user.clone(),
            // With nothing typed, no name is searched.
            names: if self.adding.trim().is_empty() {
                (0, 0)
            } else {
                app.names_known()
            },
        }
    }

    /// Whether the offer made last would come out the same: nothing it
    /// comes from changed, and one that searched the names is recent, as
    /// [`names_known`] doesn't tell of every change to them.
    ///
    /// [`names_known`]: backcord_core::application::Application::names_known
    fn offer_stands(&self, app: &backcord_core::application::Application) -> bool {
        self.offered.as_ref().is_some_and(|(from, at)| {
            (from.typed.trim().is_empty() || at.elapsed() < OFFER_STANDS)
                && *from == self.offered_from(app)
        })
    }
}

/// Something done to Presence Lab on the page.
#[derive(Clone, Debug)]
pub enum Event {
    Adding(String),
    /// Add the person whose id was typed.
    Add,
    /// Add someone the picker offered, by user id.
    Pick(String),
    /// Active or Paused, by user id.
    Toggle(String),
    Remove(String),
    /// A person's notes, as typed.
    Notes(String, String),
    Query(String),
    ManualFor(usize),
    Server(String),
    Channel(String),
    Start(String),
    Minutes(String),
    ManualNotes(String),
    AddSession,
    /// A session's Remove, by its id.
    RemoveSession(u64),
    Clear,
    ConfirmClear(bool),
}

fn message(event: Event) -> Message {
    Message::Settings(SettingsEvent::Backy(super::Event::Lab(event)))
}

/// Follows `user`, as BACKCORD knows them, active: their name, or why
/// not. Someone in voice already has their session opened at once. Off, the
/// lab isn't read, so nobody added would be kept.
pub fn follow(
    app: &backcord_core::application::Application,
    user: &str,
    on: bool,
) -> Result<String, String> {
    if !on {
        return Err(tr("Turn it on to use this.").to_owned());
    }
    let user = user.trim();
    if user.is_empty() || user.parse::<u64>().is_err() {
        return Err(tr("Write a user ID.").to_owned());
    }
    let Some((name, avatar)) = app.known_user(user) else {
        return Err(tr("BACKCORD doesn't know anyone with that ID yet: open their profile or a chat with them first.").to_owned());
    };
    let person = Person {
        id: user.to_owned(),
        name: name.clone(),
        avatar,
        active: true,
        added: backcord_core::clock::now_ms(),
        ..Person::default()
    };
    if presence_lab::change(|lab| lab.follow(person)) {
        // Already in voice: the session opens now.
        app.presence_lab_catch_up();
        Ok(name)
    } else {
        Err(t(format!("{name} is already in the lab.")))
    }
}

pub fn update(lab: &mut Lab, event: Event, cx: &Cx<'_>) -> Task<Message> {
    lab.fresh();
    let now = backcord_core::clock::now_ms();
    let app = &cx.client.app;
    let on = cx.layout.prefs.presence_lab.unwrap_or(false);
    match event {
        Event::Adding(typed) => lab.adding = typed,
        Event::Add => {
            // A name typed is taken as the picker's first; nothing typed
            // is nobody, which says so.
            let typed = lab.adding.trim();
            let user = if !typed.is_empty()
                && typed.parse::<u64>().is_err()
                && let Some(first) = lab.picker.first()
            {
                first.id.clone()
            } else {
                typed.to_owned()
            };
            lab.note = Some(match follow(app, &user, on) {
                Ok(name) => {
                    lab.adding.clear();
                    t(format!("Added {name}."))
                }
                Err(why) => why,
            });
        }
        Event::Pick(user) => {
            lab.note = Some(match follow(app, &user, on) {
                Ok(name) => {
                    lab.adding.clear();
                    t(format!("Added {name}."))
                }
                Err(why) => why,
            });
        }
        Event::Toggle(user) => {
            let active = lab
                .people
                .iter()
                .any(|person| person.id == user && person.active);
            if presence_lab::change(|kept| kept.set_active(&user, !active, now)) && !active && on {
                app.presence_lab_catch_up();
            }
        }
        Event::Remove(user) => {
            presence_lab::change(|kept| kept.unfollow(&user));
        }
        Event::Notes(user, notes) => {
            presence_lab::change(|kept| kept.set_notes(&user, &notes));
        }
        Event::Query(query) => {
            lab.query = query;
            lab.search();
        }
        Event::ManualFor(index) => {
            if let Some(person) = lab.people.get(index) {
                lab.manual_for.clone_from(&person.id);
            }
        }
        Event::Server(typed) => lab.server = typed,
        Event::Channel(typed) => lab.channel = typed,
        Event::Start(typed) => lab.start = typed,
        Event::Minutes(typed) => lab.minutes = typed,
        Event::ManualNotes(typed) => lab.notes = typed,
        Event::AddSession => {
            lab.note = Some(if on {
                add_session(lab, now)
            } else {
                tr("Turn it on to use this.").to_owned()
            });
        }
        Event::RemoveSession(id) => {
            presence_lab::change(|kept| kept.remove_session(id));
        }
        Event::Clear => lab.clearing = true,
        Event::ConfirmClear(clear) => {
            lab.clearing = false;
            if clear {
                presence_lab::clear();
            }
        }
    }
    lab.fresh();
    lab.offer(app);
    Task::none()
}

/// The page's look for changes: the lab read again, and the picker's offer
/// made again, each if it may differ.
pub fn tick(lab: &mut Lab, cx: &Cx<'_>) {
    lab.fresh();
    if !lab.offer_stands(&cx.client.app) {
        lab.offer(&cx.client.app);
    }
}

/// Adds the session written in, for the person chosen: what it did.
fn add_session(lab: &mut Lab, now: u64) -> String {
    let Some(person) = lab.people.get(lab.manual_index()) else {
        return tr("Follow someone first.").to_owned();
    };
    let Some(start) = parse_start(&lab.start, now) else {
        return tr("Write the start as dd/mm/yyyy hh:mm, or leave it empty for now.").to_owned();
    };
    let minutes = lab.minutes.trim();
    let Ok(minutes) = (if minutes.is_empty() {
        Ok(0)
    } else {
        minutes.parse::<u64>()
    }) else {
        return tr("Write the length in minutes.").to_owned();
    };
    let manual = Manual {
        server: lab.server.clone(),
        channel: lab.channel.clone(),
        start,
        duration: minutes.saturating_mul(60_000),
        notes: lab.notes.clone(),
    };
    let user = person.id.clone();
    let name = person.name.clone();
    if presence_lab::change(|kept| kept.add_manual(&user, manual).is_some()) {
        lab.server.clear();
        lab.channel.clear();
        lab.start.clear();
        lab.minutes.clear();
        lab.notes.clear();
        t(format!("Session added for {name}."))
    } else {
        tr("Follow someone first.").to_owned()
    }
}

/// When a session written in started, in Unix milliseconds: `now` for
/// nothing typed, else the local time typed as `dd/mm/yyyy hh:mm` or
/// `yyyy-mm-dd hh:mm`.
pub fn parse_start(typed: &str, now: u64) -> Option<u64> {
    use chrono::TimeZone;
    let typed = typed.trim();
    if typed.is_empty() {
        return Some(now);
    }
    let at = ["%d/%m/%Y %H:%M", "%Y-%m-%d %H:%M"]
        .iter()
        .find_map(|format| chrono::NaiveDateTime::parse_from_str(typed, format).ok())?;
    let at = chrono::Local.from_local_datetime(&at).earliest()?;
    u64::try_from(at.timestamp_millis()).ok()
}

/// A length of minutes, in words.
fn minutes_label(minutes: u64) -> String {
    if minutes >= 60 {
        t(format!("{} h {:02} min", minutes / 60, minutes % 60))
    } else {
        t(format!("{minutes} min"))
    }
}

/// How long a session lasted, in words.
fn length(session: &Session) -> String {
    if session.ongoing() {
        return tr("going on").to_owned();
    }
    let Some(ms) = session.duration else {
        return String::new();
    };
    minutes_label(ms / 60_000)
}

/// The minutes a session in a place lasted by `now`, one going on so far;
/// a presence change has none.
fn minutes(session: &Session, now: u64) -> u64 {
    if session.source == Source::Presence {
        return 0;
    }
    let ms = match session.duration {
        Some(ms) => ms,
        None => now.saturating_sub(session.start),
    };
    ms / 60_000
}

/// What a session was, in words: where, or the status or activity.
fn what(session: &Session) -> String {
    match session.source {
        Source::Presence if session.activity => t(format!("Started {}", session.detail)),
        Source::Presence => {
            let status = match session.detail.as_str() {
                "online" => tr("Online"),
                "idle" => tr("Idle"),
                "dnd" => tr("Do Not Disturb"),
                "offline" | "invisible" => tr("Offline"),
                other => other,
            };
            t(format!("Now {status}"))
        }
        Source::Voice | Source::Manual => {
            let place = session.place();
            if place.is_empty() {
                tr("Somewhere unnamed").to_owned()
            } else {
                place
            }
        }
    }
}

fn source(session: &Session) -> &'static str {
    match session.source {
        Source::Voice => tr("Voice"),
        Source::Presence => tr("Presence"),
        Source::Manual => tr("Manual"),
    }
}

/// What the dashboard counts, at `now`.
struct Overview {
    /// All the minutes logged, and this week's.
    total: u64,
    week: u64,
    /// This week's sessions, and the people seen in them.
    week_sessions: usize,
    seen: usize,
    /// The average session's minutes, of those with a length.
    average: u64,
    last: Option<u64>,
    active: usize,
    /// Today's voice minutes, and the busiest day's of the last two weeks.
    today: u64,
    busiest: u64,
    /// The minutes of each of the last seven days, the oldest first.
    days: [u64; 7],
    /// The people seen most this week: name, sessions, minutes.
    top: Vec<(String, usize, u64)>,
}

/// How many days before `today` `day` was, within the last two weeks.
fn days_ago(today: Option<chrono::NaiveDate>, day: Option<chrono::NaiveDate>) -> Option<usize> {
    let back = (today? - day?).num_days();
    usize::try_from(back).ok().filter(|back| *back < DAYS)
}

fn overview(lab: &Lab, now: u64) -> Overview {
    let today = presence_lab::day_of(now);
    let mut days = [0u64; 7];
    let mut fortnight = [0u64; DAYS];
    let (mut total, mut week, mut week_sessions, mut counted, mut lasted) = (0, 0, 0, 0, 0);
    let mut seen: Vec<&str> = Vec::new();
    let mut top: Vec<(&str, usize, u64)> = Vec::new();
    for (session, day) in lab.sessions.iter().zip(&lab.days) {
        let spent = minutes(session, now);
        total += spent;
        if session.source != Source::Presence {
            counted += 1;
            lasted += spent;
        }
        if let Some(back) = days_ago(today, *day) {
            fortnight[DAYS - 1 - back] += spent;
            if back < 7 {
                days[6 - back] += spent;
            }
        }
        if session.start + WEEK >= now {
            week += spent;
            week_sessions += 1;
            if !seen.contains(&session.user.as_str()) {
                seen.push(&session.user);
            }
            match top.iter_mut().find(|each| each.0 == session.user) {
                Some(each) => {
                    each.1 += 1;
                    each.2 += spent;
                }
                None => top.push((session.user.as_str(), 1, spent)),
            }
        }
    }
    top.sort_by(|a, b| b.2.cmp(&a.2).then(b.1.cmp(&a.1)));
    top.truncate(5);
    Overview {
        total,
        week,
        week_sessions,
        seen: seen.len(),
        average: lasted.checked_div(counted).unwrap_or(0),
        last: lab.sessions.iter().map(|session| session.start).max(),
        active: lab.people.iter().filter(|person| person.active).count(),
        today: fortnight[DAYS - 1],
        busiest: fortnight.iter().copied().max().unwrap_or(0),
        days,
        top: top
            .into_iter()
            .map(|(user, sessions, minutes)| {
                // Two may have the same name.
                let person = lab.people.iter().find(|person| person.id == user);
                let name = person.map_or(user, |person| person.name.as_str());
                (name.to_owned(), sessions, minutes)
            })
            .collect(),
    }
}

/// Backy Presence Lab's page, in order: the
/// hero, the cadence strip, the tiles and gauges, the week and the people
/// seen most, the history, the lab's settings, the people, and a session
/// written in.
pub fn page<'a>(lab: &'a Lab, cx: Ctx<'a>) -> Vec<Element<'a, Message>> {
    let theme = cx.look.theme;
    let look = cx.look;
    let prefs = &cx.layout.prefs;
    let on = prefs.presence_lab.unwrap_or(false);
    let presence = prefs.presence_lab_presence.unwrap_or(false);
    let now = backcord_core::clock::now_ms();
    let sum = overview(lab, now);
    let twelve_hour = prefs.twelve_hour_clock;
    let mut parts = vec![kit::hero(
        look,
        tr("Backy Presence Lab"),
        tr("Local follow log"),
        tr(
            "A dashboard of the people you follow and the voice time BACKCORD sees of them, from what Discord already sends it. The lab stays on this computer and is never uploaded.",
        ),
        vec![
            kit::chip(theme, t(format!("{} people", lab.people.len())), true),
            kit::chip(theme, t(format!("{} active", sum.active)), true),
            kit::chip(theme, t(format!("{} sessions", lab.sessions.len())), true),
            kit::chip(
                theme,
                t(format!("{} this week", minutes_label(sum.week))),
                true,
            ),
        ],
    )];
    parts.push(kit::cadence(
        look,
        tr("Live cadence"),
        tr("Voice time logged today, against the busiest day of the last two weeks."),
        "Local only",
        if sum.busiest == 0 {
            0.0
        } else {
            sum.today as f32 / sum.busiest as f32
        },
        (minutes_label(sum.today), minutes_label(sum.busiest)),
    ));
    let last = sum.last.map_or_else(
        || {
            if on {
                tr("No sessions yet").to_owned()
            } else {
                tr("Turn it on to use this.").to_owned()
            }
        },
        |at| t(format!("Last session {}", when(at, twelve_hour))),
    );
    parts.push(kit::grid(
        vec![
            kit::tile(theme, tr("Observed time"), minutes_label(sum.total), last),
            kit::tile(
                theme,
                tr("Weekly sessions"),
                sum.week_sessions.to_string(),
                t(format!("{} people seen this week", sum.seen)),
            ),
            kit::tile(
                theme,
                tr("Average length"),
                minutes_label(sum.average),
                tr("Across the sessions with a length"),
            ),
            kit::tile(
                theme,
                tr("People followed"),
                lab.people.len().to_string(),
                t(format!("{} active", sum.active)),
            ),
        ],
        2,
    ));
    let ready = [on, presence, !lab.people.is_empty()]
        .iter()
        .filter(|done| **done)
        .count() as f32
        / 3.0;
    parts.push(kit::grid(
        vec![
            kit::gauge(
                theme,
                tr("Lab readiness"),
                ready,
                tr("Setup score"),
                theme.accent,
            ),
            kit::gauge(
                theme,
                tr("Coverage"),
                if sum.active == 0 {
                    0.0
                } else {
                    sum.seen as f32 / sum.active as f32
                },
                tr("Active people seen this week"),
                theme.link,
            ),
            kit::gauge(
                theme,
                tr("Session load"),
                sum.week as f32 / CEILING as f32,
                tr("Against a 4 h weekly ceiling"),
                crate::style::good(theme),
            ),
        ],
        3,
    ));
    parts.push(form::halves(week(&sum, now, cx), top(&sum, cx)));
    parts.push(history(lab, cx));
    parts.push(settings(lab, cx));
    parts.push(people(lab, cx));
    if !lab.people.is_empty() {
        parts.push(manual(lab, cx));
    }
    parts
}

/// Weekly activity: each of the last seven days' minutes.
fn week<'a>(sum: &Overview, now: u64, cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let days: Vec<(String, u64, String)> = sum
        .days
        .iter()
        .enumerate()
        .map(|(index, minutes)| {
            let name = day_back(now, 6 - index as u64)
                .map(|day| day.format("%d/%m").to_string())
                .unwrap_or_default();
            (format!("{minutes}m"), *minutes, name)
        })
        .collect();
    kit::panel(
        theme,
        column![
            kit::head(
                theme,
                tr("Weekly activity"),
                tr("The last seven days of logged minutes."),
                None,
            ),
            kit::strip(theme, &days),
        ]
        .spacing(kit::GAP),
    )
}

/// The people seen most this week: their sessions and minutes.
fn top<'a>(sum: &Overview, cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let mut list = column![kit::head(
        theme,
        tr("Seen most"),
        tr("This week's sessions, by person."),
        None,
    )]
    .spacing(10);
    if sum.top.is_empty() {
        list = list.push(kit::empty(
            cx.look,
            Icon::Users,
            tr("No one seen this week"),
            tr("Sessions logged show here."),
        ));
    }
    for (name, sessions, minutes) in &sum.top {
        list = list.push(kit::card(
            theme,
            row![
                column![
                    elide(name.clone()).size(14).font(BOLD).color(theme.text),
                    text(t(format!("{sessions} sessions")))
                        .size(12)
                        .color(theme.muted),
                ]
                .spacing(2)
                .width(Length::Fill),
                kit::chip(theme, minutes_label(*minutes), false),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ));
    }
    kit::panel(theme, list)
}

/// The day `back` days before `now`'s on this computer's calendar: by
/// its dates, not 24 hours at a time, which a day of 23 or 25 hours at a
/// change of clocks would miss.
fn day_back(now: u64, back: u64) -> Option<chrono::NaiveDate> {
    presence_lab::day_of(now)?.checked_sub_days(chrono::Days::new(back))
}

/// The day a session is under in the history: Today, Yesterday, or its
/// date.
fn day_name(at: u64, now: u64) -> String {
    let day = presence_lab::day_of(at);
    if day.is_some() && day == presence_lab::day_of(now) {
        tr("Today").to_owned()
    } else if day.is_some() && day == day_back(now, 1) {
        tr("Yesterday").to_owned()
    } else {
        day.map(|day| day.format("%d/%m/%Y").to_string())
            .unwrap_or_default()
    }
}

/// Activity history: its count, the search, and the sessions found under
/// their day, each a card.
fn history<'a>(lab: &'a Lab, cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let twelve_hour = cx.layout.prefs.twelve_hour_clock;
    let now = backcord_core::clock::now_ms();
    let found = lab.found();
    let mut body = column![
        kit::head(
            theme,
            tr("Activity history"),
            t(format!("{} sessions logged", lab.sessions.len())),
            Some(kit::chip(
                theme,
                t(format!("{} total", lab.sessions.len())),
                false
            )),
        ),
        kit::search(
            cx.look,
            SEARCH_FIELD,
            tr("Search people, servers, channels or notes"),
            &lab.query,
            |query| message(Event::Query(query)),
        ),
    ]
    .spacing(kit::GAP);
    if found.is_empty() {
        let on = cx.layout.prefs.presence_lab.unwrap_or(false);
        body = body.push(if lab.sessions.is_empty() && !on {
            kit::off(cx.look, Icon::Mic)
        } else if lab.sessions.is_empty() {
            kit::empty(
                cx.look,
                Icon::Mic,
                tr("No sessions yet."),
                tr("Follow someone and keep the lab on: their time in voice shows here."),
            )
        } else {
            kit::empty(
                cx.look,
                Icon::Search,
                tr("No sessions match."),
                tr("Broaden the search."),
            )
        });
    }
    let mut groups: Vec<(String, Vec<&Session>)> = Vec::new();
    for session in found.iter().take(SHOWN) {
        let day = day_name(session.start, now);
        match groups.iter_mut().find(|(each, _)| *each == day) {
            Some((_, sessions)) => sessions.push(session),
            None => groups.push((day, vec![session])),
        }
    }
    for (day, sessions) in groups {
        let mut group = column![
            row![
                text(day)
                    .size(15)
                    .font(BOLD)
                    .color(theme.text)
                    .width(Length::Fill),
                kit::chip(theme, t(format!("{} entries", sessions.len())), false),
            ]
            .align_y(Alignment::Center)
        ]
        .spacing(10);
        for session in sessions {
            group = group.push(entry(lab, session, twelve_hour, cx));
        }
        body = body.push(group);
    }
    if found.len() > SHOWN {
        body = body.push(form::note(
            theme,
            t(format!(
                "{} more: search to narrow them.",
                found.len() - SHOWN
            )),
        ));
    }
    kit::panel(theme, body)
}

/// A session's card: avatar, name and where or what; its kind and time;
/// its length and notes; Remove.
fn entry<'a>(
    lab: &'a Lab,
    session: &'a Session,
    twelve_hour: bool,
    cx: Ctx<'a>,
) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let person = lab.people.iter().find(|person| person.id == session.user);
    let name = person.map_or(session.user.as_str(), |person| person.name.as_str());
    let avatar = person.and_then(|person| person.avatar.as_deref());
    let length = length(session);
    let notes = if session.notes.is_empty() {
        tr("No notes for this session.").to_owned()
    } else {
        session.notes.clone()
    };
    let mut body = row![].spacing(14).align_y(Alignment::Center);
    if !length.is_empty() {
        body = body.push(kit::chip(theme, length, false));
    }
    body = body.push(text(notes).size(13).color(theme.muted).width(Length::Fill));
    body = body.push(
        action(
            theme,
            tr("Remove"),
            Kind::Ghost,
            Some(message(Event::RemoveSession(session.id))),
        )
        .small(),
    );
    kit::card(
        theme,
        column![
            row![
                cx.avatar(avatar, name, 36.0, 18.0, 1.0),
                column![
                    elide(name).size(14).font(BOLD).color(theme.text),
                    elide(what(session)).size(13).color(theme.muted),
                ]
                .spacing(2)
                .width(Length::Fill),
                kit::badge(theme, source(session), Tone::Plain),
                kit::chip(theme, when(session.start, twelve_hour), false),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            body,
        ]
        .spacing(12),
    )
}

/// The lab's settings: its switches, what it
/// keeps, and Clear local lab.
fn settings<'a>(lab: &'a Lab, cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let look = cx.look;
    let prefs = &cx.layout.prefs;
    let on = prefs.presence_lab.unwrap_or(false);
    let presence = prefs.presence_lab_presence.unwrap_or(false);
    let mut body = column![
        kit::head(
            theme,
            tr("Lab settings"),
            tr("What the lab logs. Nothing is asked of Discord for it."),
            Some(kit::badge(
                theme,
                if on { tr("On") } else { tr("Off") },
                if on { Tone::Success } else { Tone::Quiet },
            )),
        ),
        switch(
            tr("Log sessions of the people I follow"),
            on,
            Some(setting(Setting::Lab(!on))),
        )
        .description(tr("While someone you follow is active, BACKCORD logs each time it sees them in a voice channel, from the voice states Discord already sends it. Nothing is asked of Discord, and the lab stays on this computer."))
        .view(look),
        switch(
            tr("Log presence changes"),
            presence,
            Some(setting(Setting::LabPresence(!presence))),
        )
        .description(tr("Also logs each status they change to and each activity they start, as the gateway already delivers them, those it sends as you connect included."))
        .view(look),
    ]
    .spacing(kit::GAP);
    let footnote = text(tr(
        "No requests and no uploads: the lab is a local record of what this client already receives.",
    ))
    .size(12)
    .color(theme.muted)
    .width(Length::Fill);
    if lab.clearing {
        body = body.push(form::note_in(
            tr("Clear the whole lab? The people followed, their notes and sessions leave this computer."),
            theme.text,
        ));
        body = body.push(form::buttons([
            action(
                theme,
                tr("Cancel"),
                Kind::Plain,
                Some(message(Event::ConfirmClear(false))),
            )
            .small()
            .into(),
            action(
                theme,
                tr("Clear local lab"),
                Kind::Danger,
                Some(message(Event::ConfirmClear(true))),
            )
            .small()
            .into(),
        ]));
    } else {
        body = body.push(
            row![
                footnote,
                action(
                    theme,
                    tr("Clear local lab"),
                    Kind::Danger,
                    (!lab.people.is_empty() || !lab.sessions.is_empty())
                        .then(|| message(Event::Clear)),
                )
                .small(),
            ]
            .spacing(14)
            .align_y(Alignment::Center),
        );
    }
    kit::panel(theme, body)
}

/// Where the picker knows someone from, in words.
fn known_from(from: KnownFrom) -> &'static str {
    match from {
        KnownFrom::Friend => tr("Friend"),
        KnownFrom::Dm => tr("DM"),
        KnownFrom::Member => tr("Member"),
    }
}

/// The people followed: the field and its picker,
/// what the last Add said, and a card each.
fn people<'a>(lab: &'a Lab, cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let mut body = column![
        kit::head(
            theme,
            tr("People followed"),
            tr("Pick someone BACKCORD already knows: a friend, a DM, or anyone the member lists, messages and voice channels named."),
            Some(kit::chip(
                theme,
                t(format!("{} stored", lab.people.len())),
                false
            )),
        ),
        kit::field(
            theme,
            tr("Name or user ID"),
            form::beside(
                form::field(theme, ADD_FIELD, tr("Type a name or a user ID"), &lab.adding)
                    .padding([8.0, 10.0])
                    .on_input(|typed| message(Event::Adding(typed)))
                    .on_submit(message(Event::Add)),
                action(theme, tr("Add"), Kind::Primary, Some(message(Event::Add))).small(),
            ),
        ),
    ]
    .spacing(kit::INSIDE);
    if !lab.picker.is_empty() {
        let mut picks = column![kit::label(
            theme,
            if lab.adding.trim().is_empty() {
                tr("Suggestions")
            } else {
                tr("Matches")
            }
        )]
        .spacing(4);
        for known in &lab.picker {
            picks = picks.push(kit::pressable(
                theme,
                &known.name,
                row![
                    cx.avatar(known.avatar.as_deref(), &known.name, 28.0, 14.0, 1.0),
                    column![
                        elide(known.name.as_str()).size(14).color(theme.text),
                        text(known.id.as_str()).size(11).color(theme.muted),
                    ]
                    .spacing(1)
                    .width(Length::Fill),
                    kit::badge(theme, known_from(known.from), Tone::Quiet),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
                message(Event::Pick(known.id.clone())),
            ));
        }
        body = body.push(picks);
    }
    if let Some(note) = &lab.note {
        body = body.push(form::note_in(note.as_str(), theme.secondary));
    }
    if lab.people.is_empty() {
        body = body.push(if cx.layout.prefs.presence_lab.unwrap_or(false) {
            kit::empty(
                cx.look,
                Icon::Clock,
                tr("No one followed yet"),
                tr("No one followed yet: add someone by ID, or from their menu with Add to Backy Presence Lab."),
            )
        } else {
            kit::off(cx.look, Icon::Clock)
        });
    }
    let cadences = lab.cadences(backcord_core::clock::now_ms());
    for person in &lab.people {
        let days = cadences.get(person.id.as_str()).copied();
        body = body.push(person_card(person, days.unwrap_or_default(), cx));
    }
    kit::panel(theme, body)
}

/// A person followed: avatar, name, sessions lately and Active/Paused;
/// their switch and Remove; the cadence strip; their notes.
fn person_card<'a>(person: &'a Person, days: [u32; DAYS], cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let total: u32 = days.iter().sum();
    let most = days.iter().copied().max().unwrap_or(0).max(1);
    let accent = theme.accent;
    let track = theme.wash(0.08);
    let strip = row(days.iter().map(|count| {
        let tall = if *count == 0 {
            3.0
        } else {
            (STRIP * *count as f32 / most as f32).max(4.0)
        };
        let ink = if *count == 0 { track } else { accent };
        column![
            Space::new().height(Length::Fill),
            container(Space::new().height(tall))
                .width(Length::Fill)
                .style(move |_| crate::style::rounded(ink, 2.0)),
        ]
        .width(Length::Fill)
        .height(STRIP)
        .into()
    }))
    .spacing(3);
    let state = if person.active {
        tr("Active")
    } else {
        tr("Paused")
    };
    let id = person.id.clone();
    kit::card(
        theme,
        column![
            row![
                cx.avatar(person.avatar.as_deref(), &person.name, 42.0, 21.0, 1.0),
                column![
                    row![
                        elide(person.name.as_str())
                            .size(15)
                            .font(BOLD)
                            .color(theme.text),
                        kit::chip(theme, state, person.active),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    text(t(format!("{total} sessions in 14 days")))
                        .size(12)
                        .color(theme.muted),
                ]
                .spacing(4)
                .width(Length::Fill),
                form::toggle(
                    theme,
                    person.active,
                    Some(message(Event::Toggle(person.id.clone())))
                ),
                action(
                    theme,
                    tr("Remove"),
                    Kind::Danger,
                    Some(message(Event::Remove(person.id.clone()))),
                )
                .small(),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            strip,
            form::field(
                theme,
                format!("backy-lab-notes-{}", person.id),
                tr("Your notes"),
                &person.notes,
            )
            .padding([6.0, 10.0])
            .on_input(move |typed| message(Event::Notes(id.clone(), typed))),
        ]
        .spacing(10),
    )
}

/// The session logger: a session written in by hand, for whom,
/// where, when, how long, notes.
fn manual<'a>(lab: &'a Lab, cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let names: Vec<&'a str> = lab
        .people
        .iter()
        .map(|person| person.name.as_str())
        .collect();
    let field = |name: &'static str,
                 id: &'static str,
                 hint: &'static str,
                 value: &'a str,
                 make: fn(String) -> Event| {
        kit::field(
            theme,
            tr(name),
            form::field(theme, id, tr(hint), value)
                .padding([8.0, 10.0])
                .on_input(move |typed| message(make(typed))),
        )
    };
    kit::panel(
        theme,
        column![
            kit::head(
                theme,
                tr("Session logger"),
                tr("Write in a session you saw yourself; it counts like the others."),
                Some(kit::chip(theme, tr("Local timeline"), false)),
            ),
            kit::field(
                theme,
                tr("Person"),
                choices_within(theme, &names, lab.manual_index(), CHOICES_WIDTH, |index| {
                    message(Event::ManualFor(index))
                },),
            ),
            kit::grid(
                vec![
                    field(
                        "Server label",
                        SERVER_FIELD,
                        "Server name",
                        &lab.server,
                        Event::Server
                    ),
                    field(
                        "Voice channel",
                        CHANNEL_FIELD,
                        "Channel name",
                        &lab.channel,
                        Event::Channel
                    ),
                    field(
                        "Started at",
                        START_FIELD,
                        "Start, dd/mm/yyyy hh:mm (empty for now)",
                        &lab.start,
                        Event::Start,
                    ),
                    field(
                        "Duration (min)",
                        MINUTES_FIELD,
                        "Length in minutes",
                        &lab.minutes,
                        Event::Minutes,
                    ),
                ],
                2,
            ),
            field(
                "Notes",
                NOTES_FIELD,
                "Notes",
                &lab.notes,
                Event::ManualNotes
            ),
            form::buttons([action(
                theme,
                tr("Add session"),
                Kind::Primary,
                Some(message(Event::AddSession)),
            )
            .small()
            .into()]),
        ]
        .spacing(kit::INSIDE),
    )
}

/// Add to Presence Lab in a person's menu, while it's on, for someone
/// not followed yet.
pub fn person_rows(app: &App, user: &str) -> Vec<MenuRow> {
    let me = app.client.state().discord_user.as_deref();
    if !app.layout.prefs.presence_lab.unwrap_or(false)
        || user.parse::<u64>().is_err()
        || me == Some(user)
        || presence_lab::people()
            .iter()
            .any(|person| person.id == user)
    {
        return Vec::new();
    }
    vec![MenuRow {
        separated: true,
        ..MenuRow::new(
            MenuAct::PresenceLab,
            tr("Add to Backy Presence Lab"),
            Icon::Eye,
        )
        .key(user)
    }]
}

/// Add to Presence Lab chosen, for the user its row's key names.
pub fn menu_act(app: &mut App, user: &str, focus: Task<Message>) -> Task<Message> {
    let on = app.layout.prefs.presence_lab.unwrap_or(false);
    if follow(&app.client.app, user, on).is_ok()
        && let Some(settings) = app.win.settings.get_mut()
    {
        settings.backy.lab.fresh();
    }
    focus
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The days of a week, two sums, and who was on most.
    type Overview = ([u64; 7], u64, u64, Vec<(String, usize, u64)>);

    /// The overview as it was: each session's date worked out at each view.
    fn overview_anew(lab: &Lab, now: u64) -> Overview {
        let dates: [Option<chrono::NaiveDate>; DAYS] =
            std::array::from_fn(|back| day_back(now, back as u64));
        let mut days = [0u64; 7];
        let mut fortnight = [0u64; DAYS];
        let mut top: Vec<(String, usize, u64)> = Vec::new();
        for session in &lab.sessions {
            let spent = minutes(session, now);
            let day = presence_lab::day_of(session.start);
            for (back, date) in dates.iter().enumerate() {
                if day.is_some() && day == *date {
                    fortnight[DAYS - 1 - back] += spent;
                    if back < 7 {
                        days[6 - back] += spent;
                    }
                }
            }
            if session.start + WEEK >= now {
                match top.iter_mut().find(|each| each.0 == session.user) {
                    Some(each) => {
                        each.1 += 1;
                        each.2 += spent;
                    }
                    None => top.push((session.user.clone(), 1, spent)),
                }
            }
        }
        top.sort_by(|a, b| b.2.cmp(&a.2).then(b.1.cmp(&a.1)));
        top.truncate(5);
        for (user, ..) in &mut top {
            if let Some(person) = lab.people.iter().find(|person| person.id == *user) {
                user.clone_from(&person.name);
            }
        }
        let busiest = fortnight.iter().copied().max().unwrap_or(0);
        (days, fortnight[DAYS - 1], busiest, top)
    }

    /// A lab of `people` people and `count` sessions of theirs and of one
    /// followed no more, over the last thirty days and tomorrow.
    fn busy(people: usize, count: usize, now: u64) -> Lab {
        let mut lab = Lab {
            people: (0..people)
                .map(|at| Person {
                    id: at.to_string(),
                    // Two of each name.
                    name: format!("Person {}", at / 2),
                    ..Person::default()
                })
                .collect(),
            sessions: (0..count)
                .map(|at| {
                    let source = [Source::Voice, Source::Presence, Source::Manual][at % 3];
                    Session {
                        id: at as u64,
                        user: (at % (people + 1)).to_string(),
                        source,
                        start: now + DAY - (at as u64 * 7_919_993) % (31 * DAY),
                        duration: (!at.is_multiple_of(5)).then_some(at as u64 % 90 * 60_000),
                        channel: format!("room {}", at % 11),
                        ..Session::default()
                    }
                })
                .collect(),
            ..Lab::default()
        };
        lab.date();
        lab.search();
        lab
    }

    #[test]
    fn the_dashboard_kept_is_the_one_worked_out_anew() {
        // Around the clock, and over a change of the clocks in Europe.
        let start: u64 = 1_774_656_000_000;
        for now in (0..48).map(|at| start + at * (DAY / 4 + 1)) {
            let mut lab = busy(7, 400, now);
            let sum = overview(&lab, now);
            assert_eq!(
                (sum.days, sum.today, sum.busiest, sum.top),
                overview_anew(&lab, now)
            );
            let cadences = lab.cadences(now);
            assert_eq!(cadences.len(), 7);
            for person in &lab.people {
                let anew = presence_lab::cadence(&lab.sessions, &person.id, now);
                assert_eq!(cadences[person.id.as_str()], anew);
            }
            for query in ["", "Room 3", "person 2", "nowhere"] {
                query.clone_into(&mut lab.query);
                lab.search();
                let words = query.to_lowercase();
                let anew = presence_lab::found(&lab.sessions, &lab.people, &words);
                assert_eq!(lab.found(), anew, "{query:?}");
            }
        }
    }

    /// What a view of a full log costs, worked out anew as it was and from
    /// what's kept: the overview, 20 people's cadences and the history.
    #[test]
    #[ignore = "measures what Presence Lab's page costs; run it by name with --ignored --nocapture"]
    fn presence_lab_cost() {
        let median = |work: &mut dyn FnMut()| {
            let mut times: Vec<Duration> = (0..30)
                .map(|_| {
                    let started = Instant::now();
                    work();
                    started.elapsed()
                })
                .collect();
            times.sort();
            times[times.len() / 2]
        };
        let now = backcord_core::clock::now_ms();
        let mut lab = busy(20, presence_lab::MOST, now);
        let before = median(&mut || {
            std::hint::black_box(overview_anew(&lab, now));
            for person in &lab.people {
                std::hint::black_box(presence_lab::cadence(&lab.sessions, &person.id, now));
            }
            std::hint::black_box(presence_lab::found(&lab.sessions, &lab.people, "").len());
        });
        let after = median(&mut || {
            std::hint::black_box(overview(&lab, now).total);
            std::hint::black_box(lab.cadences(now).len());
            std::hint::black_box(lab.found().len());
        });
        let read = median(&mut || {
            lab.date();
            lab.search();
        });
        eprintln!("Presence Lab, 20,000 sessions of 20 people (median):");
        eprintln!("  a view: {before:?} before, {after:?} now");
        eprintln!("  worked out at a change of the log: {read:?}");
    }

    #[test]
    fn days_back_go_by_the_calendar() {
        // Every six hours through 2026, clock changes and all.
        let mut at: u64 = 1_767_225_600_000;
        for _ in 0..4 * 365 {
            let today = presence_lab::day_of(at).expect("a day");
            assert_eq!(day_back(at, 0), Some(today));
            assert_eq!(day_back(at, 1), today.pred_opt());
            at += DAY / 4;
        }
    }

    #[test]
    fn two_people_of_one_name_are_two_among_those_seen_most() {
        let now = 1_774_656_000_000;
        let person = |id: &str| Person {
            id: id.into(),
            name: "Marco".into(),
            ..Person::default()
        };
        let session = |id, user: &str, minutes: u64| Session {
            id,
            user: user.into(),
            start: now - DAY,
            duration: Some(minutes * 60_000),
            ..Session::default()
        };
        let mut lab = Lab {
            people: vec![person("1"), person("2")],
            sessions: vec![session(1, "1", 30), session(2, "2", 10)],
            ..Lab::default()
        };
        lab.date();
        let top = overview(&lab, now).top;
        assert_eq!(
            top,
            [("Marco".to_owned(), 1, 30), ("Marco".to_owned(), 1, 10)]
        );
    }

    #[test]
    fn who_a_session_is_for_stays_chosen_as_another_is_removed() {
        let person = |id: &str| Person {
            id: id.into(),
            ..Person::default()
        };
        let mut lab = Lab {
            people: vec![person("1"), person("2"), person("3")],
            manual_for: "2".into(),
            ..Lab::default()
        };
        assert_eq!(lab.manual_index(), 1);
        lab.people.remove(0);
        assert_eq!(lab.people[lab.manual_index()].id, "2");
        lab.people.remove(0);
        assert_eq!(lab.manual_index(), 0, "not followed any more");
    }
}
