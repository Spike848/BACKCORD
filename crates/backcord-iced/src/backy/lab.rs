//! Presence Lab's part of Backy Scanner's page (`backcord_core::presence_lab`):
//! its switches, the people followed (added by id among those BACKCORD
//! knows, or from a person's menu, Add to Presence Lab), each with their
//! avatar, Active/Paused, notes and a cadence strip of their sessions per
//! day over the last two weeks; a session written in by hand; the history,
//! searched; and Clear local lab.

use backcord_core::presence_lab::{self, DAYS, Manual, Person, Session, Source};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Task,
    widget::{Space, column, container, row, text},
};

use super::{CHOICES_WIDTH, Setting, setting, when};
use crate::{
    app::{App, Message},
    controls::{Kind, action, choices_within},
    ctx::{Ctx, Cx},
    dialog::buttons,
    elide::elide,
    fonts::BOLD,
    form::{self, switch},
    menus::{MenuAct, MenuRow},
    pictures::Icon,
    settings::Event as SettingsEvent,
};

/// The most sessions the history shows.
pub const SHOWN: usize = 100;
const ADD_FIELD: &str = "backy-lab-add";
const SEARCH_FIELD: &str = "backy-lab-search";
const SERVER_FIELD: &str = "backy-lab-server";
const CHANNEL_FIELD: &str = "backy-lab-channel";
const START_FIELD: &str = "backy-lab-start";
const MINUTES_FIELD: &str = "backy-lab-minutes";
const NOTES_FIELD: &str = "backy-lab-notes";
/// The tallest a day's bar on the cadence strip stands.
const STRIP: f32 = 24.0;

/// Presence Lab as the page shows it: the lab as last read, the person
/// being added, the search, and the session being written in.
#[derive(Debug, Default)]
pub struct Lab {
    people: Vec<Person>,
    sessions: Vec<Session>,
    /// The lab's version it was read at; none before it was.
    version: Option<u64>,
    /// The user id typed to add.
    pub adding: String,
    pub query: String,
    /// Whom the session written in is for, by their place among the people.
    pub manual_for: usize,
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

impl Lab {
    /// Reads the lab again.
    pub fn read(&mut self) {
        self.version = Some(presence_lab::version());
        self.people = presence_lab::people();
        self.sessions = presence_lab::sessions();
    }

    /// Reads the lab again if it changed.
    pub fn fresh(&mut self) {
        if self.version != Some(presence_lab::version()) {
            self.read();
        }
    }

    #[cfg(test)]
    pub fn people(&self) -> &[Person] {
        &self.people
    }

    /// The sessions the search finds, the newest first.
    pub fn found(&self) -> Vec<&Session> {
        presence_lab::found(
            &self.sessions,
            &self.people,
            &self.query.trim().to_lowercase(),
        )
    }

    /// Each day's sessions of `user` over the last two weeks.
    pub fn cadence(&self, user: &str) -> [u32; DAYS] {
        presence_lab::cadence(&self.sessions, user, backcord_core::clock::now_ms())
    }
}

/// Something done to Presence Lab on the page.
#[derive(Clone, Debug)]
pub enum Event {
    Adding(String),
    /// Add the person whose id was typed.
    Add,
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
    Clear,
    ConfirmClear(bool),
}

fn message(event: Event) -> Message {
    Message::Settings(SettingsEvent::Backy(super::Event::Lab(event)))
}

/// Follows `user`, as BACKCORD knows them, active: their name, or why
/// not.
pub fn follow(app: &backcord_core::application::Application, user: &str) -> Result<String, String> {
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
        Ok(name)
    } else {
        Err(t(format!("{name} is already in the lab.")))
    }
}

pub fn update(lab: &mut Lab, event: Event, cx: &Cx<'_>) -> Task<Message> {
    lab.fresh();
    let now = backcord_core::clock::now_ms();
    match event {
        Event::Adding(typed) => lab.adding = typed,
        Event::Add => {
            lab.note = Some(match follow(&cx.client.app, &lab.adding) {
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
            presence_lab::change(|kept| kept.set_active(&user, !active, now));
        }
        Event::Remove(user) => {
            presence_lab::change(|kept| kept.unfollow(&user));
        }
        Event::Notes(user, notes) => {
            presence_lab::change(|kept| kept.set_notes(&user, &notes));
        }
        Event::Query(query) => lab.query = query,
        Event::ManualFor(index) => lab.manual_for = index,
        Event::Server(typed) => lab.server = typed,
        Event::Channel(typed) => lab.channel = typed,
        Event::Start(typed) => lab.start = typed,
        Event::Minutes(typed) => lab.minutes = typed,
        Event::ManualNotes(typed) => lab.notes = typed,
        Event::AddSession => lab.note = Some(add_session(lab, now)),
        Event::Clear => lab.clearing = true,
        Event::ConfirmClear(clear) => {
            lab.clearing = false;
            if clear {
                presence_lab::clear();
            }
        }
    }
    lab.fresh();
    Task::none()
}

/// Adds the session written in, for the person chosen: what it did.
fn add_session(lab: &mut Lab, now: u64) -> String {
    let Some(person) = lab.people.get(lab.manual_for).or(lab.people.first()) else {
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
        duration: minutes * 60_000,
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

/// How long a session lasted, in words.
fn length(session: &Session) -> String {
    if session.ongoing() {
        return tr("going on").to_owned();
    }
    let Some(ms) = session.duration else {
        return String::new();
    };
    let minutes = ms / 60_000;
    if minutes >= 60 {
        t(format!("{} h {:02} min", minutes / 60, minutes % 60))
    } else {
        t(format!("{minutes} min"))
    }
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

/// Presence Lab's part of the page, in order: its switches, the people,
/// a session written in, the history and Clear local lab.
pub fn page<'a>(lab: &'a Lab, cx: Ctx<'a>) -> Vec<Element<'a, Message>> {
    let theme = cx.look.theme;
    let look = cx.look;
    let prefs = &cx.layout.prefs;
    let on = prefs.presence_lab.unwrap_or(false);
    let presence = prefs.presence_lab_presence.unwrap_or(false);
    let mut parts = vec![
        form::title(theme, tr("Presence Lab")),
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
        .description(tr("Also logs each status they change to and each activity they start, as the gateway already delivers them."))
        .view(look),
        form::heading(theme, tr("PEOPLE")),
        form::beside(
            form::field(theme, ADD_FIELD, tr("User ID of someone BACKCORD knows"), &lab.adding)
                .padding([8.0, 10.0])
                .on_input(|typed| message(Event::Adding(typed)))
                .on_submit(message(Event::Add)),
            action(theme, tr("Add"), Kind::Plain, Some(message(Event::Add))).small(),
        ),
    ];
    if let Some(note) = &lab.note {
        parts.push(form::note_in(note.as_str(), theme.secondary));
    }
    if lab.people.is_empty() {
        parts.push(form::note(
            theme,
            tr("No one followed yet: add someone by ID, or from their menu with Add to Presence Lab."),
        ));
    }
    for person in &lab.people {
        parts.push(person_card(person, lab.cadence(&person.id), cx));
    }
    if !lab.people.is_empty() {
        parts.extend(manual(lab, cx));
    }
    parts.extend(history(lab, cx));
    parts
}

/// A person followed: avatar, name, sessions lately, Active/Paused and
/// Remove; the cadence strip; their notes.
fn person_card<'a>(person: &'a Person, days: [u32; DAYS], cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let total: u32 = days.iter().sum();
    let most = days.iter().copied().max().unwrap_or(0).max(1);
    let accent = theme.accent;
    let raised = theme.raised;
    let strip = row(days.iter().map(|count| {
        let tall = if *count == 0 {
            3.0
        } else {
            (STRIP * *count as f32 / most as f32).max(4.0)
        };
        let ink = if *count == 0 { raised } else { accent };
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
    let toggle = if person.active {
        tr("Active")
    } else {
        tr("Paused")
    };
    let id = person.id.clone();
    let sunken = theme.sunken;
    container(
        column![
            row![
                cx.avatar(person.avatar.as_deref(), &person.name, 32.0, 16.0, 1.0),
                column![
                    elide(person.name.as_str())
                        .size(15)
                        .font(BOLD)
                        .color(theme.text),
                    text(t(format!("{total} sessions in 14 days")))
                        .size(12)
                        .color(theme.muted),
                ]
                .spacing(2)
                .width(Length::Fill),
                action(
                    theme,
                    toggle,
                    if person.active {
                        Kind::Primary
                    } else {
                        Kind::Plain
                    },
                    Some(message(Event::Toggle(person.id.clone()))),
                )
                .small(),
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
        .spacing(8),
    )
    .padding(10)
    .width(Length::Fill)
    .style(move |_| crate::style::rounded(sunken, 8))
    .into()
}

/// A session written in by hand: for whom, where, when, how long, notes.
fn manual<'a>(lab: &'a Lab, cx: Ctx<'a>) -> Vec<Element<'a, Message>> {
    let theme = cx.look.theme;
    let names: Vec<&'a str> = lab
        .people
        .iter()
        .map(|person| person.name.as_str())
        .collect();
    let field =
        |id: &'static str, hint: &'static str, value: &'a str, make: fn(String) -> Event| {
            form::field(theme, id, tr(hint), value)
                .padding([8.0, 10.0])
                .on_input(move |typed| message(make(typed)))
                .into()
        };
    vec![
        form::heading(theme, tr("ADD A SESSION")),
        choices_within(
            theme,
            &names,
            lab.manual_for.min(names.len().saturating_sub(1)),
            CHOICES_WIDTH,
            |index| message(Event::ManualFor(index)),
        ),
        field(SERVER_FIELD, "Server name", &lab.server, Event::Server),
        field(CHANNEL_FIELD, "Channel name", &lab.channel, Event::Channel),
        field(
            START_FIELD,
            "Start, dd/mm/yyyy hh:mm (empty for now)",
            &lab.start,
            Event::Start,
        ),
        field(
            MINUTES_FIELD,
            "Length in minutes",
            &lab.minutes,
            Event::Minutes,
        ),
        field(NOTES_FIELD, "Notes", &lab.notes, Event::ManualNotes),
        buttons([action(
            theme,
            tr("Add session"),
            Kind::Primary,
            Some(message(Event::AddSession)),
        )
        .into()]),
    ]
}

/// The history, searched, the newest first, and Clear local lab.
fn history<'a>(lab: &'a Lab, cx: Ctx<'a>) -> Vec<Element<'a, Message>> {
    let theme = cx.look.theme;
    let twelve_hour = cx.layout.prefs.twelve_hour_clock;
    let found = lab.found();
    let mut parts = vec![
        form::heading(theme, tr("HISTORY")),
        form::note(theme, t(format!("{} sessions logged", lab.sessions.len()))),
        form::field(theme, SEARCH_FIELD, tr("Search sessions"), &lab.query)
            .padding([8.0, 10.0])
            .on_input(|query| message(Event::Query(query)))
            .into(),
    ];
    if found.is_empty() {
        parts.push(form::note(
            theme,
            if lab.sessions.is_empty() {
                tr("No sessions yet.")
            } else {
                tr("No sessions match.")
            },
        ));
    }
    let name = |user: &str| {
        lab.people
            .iter()
            .find(|person| person.id == user)
            .map_or_else(|| user.to_owned(), |person| person.name.clone())
    };
    for session in found.iter().take(SHOWN) {
        let mut tags = vec![source(session).to_owned(), when(session.start, twelve_hour)];
        let length = length(session);
        if !length.is_empty() {
            tags.push(length);
        }
        if !session.notes.is_empty() {
            tags.push(session.notes.clone());
        }
        parts.push(
            column![
                elide(format!("{} · {}", name(&session.user), what(session)))
                    .size(14)
                    .color(theme.text),
                text(tags.join(" · ")).size(12).color(theme.muted),
            ]
            .spacing(2)
            .into(),
        );
    }
    if found.len() > SHOWN {
        parts.push(form::note(
            theme,
            t(format!(
                "{} more: search to narrow them.",
                found.len() - SHOWN
            )),
        ));
    }
    if lab.clearing {
        parts.push(form::note_in(
            tr("Clear the whole lab? The people followed, their notes and sessions leave this computer."),
            theme.text,
        ));
        parts.push(buttons([
            action(
                theme,
                tr("Cancel"),
                Kind::Plain,
                Some(message(Event::ConfirmClear(false))),
            )
            .into(),
            action(
                theme,
                tr("Clear local lab"),
                Kind::Danger,
                Some(message(Event::ConfirmClear(true))),
            )
            .into(),
        ]));
    } else {
        parts.push(buttons([action(
            theme,
            tr("Clear local lab"),
            Kind::Danger,
            (!lab.people.is_empty() || !lab.sessions.is_empty()).then(|| message(Event::Clear)),
        )
        .into()]));
    }
    parts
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
        ..MenuRow::new(MenuAct::PresenceLab, tr("Add to Presence Lab"), Icon::Eye).key(user)
    }]
}

/// Add to Presence Lab chosen, for the user its row's key names.
pub fn menu_act(app: &mut App, user: &str, focus: Task<Message>) -> Task<Message> {
    if follow(&app.client.app, user).is_ok()
        && let Some(settings) = app.win.settings.get_mut()
    {
        settings.backy.lab.fresh();
    }
    focus
}
