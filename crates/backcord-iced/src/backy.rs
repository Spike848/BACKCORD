//! Backy Scanner: Settings' page under PLUGINS that gathers the tools
//! ported from Illegalcord's Kamidere, each off unless turned on, each
//! working only from what Discord already sends this client and keeping
//! what it finds on this computer alone.
//!
//! The page goes in order: what it is; Presence Lab (`backy/lab.rs`), the
//! people followed and the sessions logged of them; Mutual Scanner
//! (`backy/mutual.rs`), the cached members of the servers chosen who share
//! more with this account; then Send Trail's switch and settings, and its
//! history (`backcord_core::send_trail`), searched, filtered by
//! destination, kind and period, grouped by where each message went, a page
//! at a time. "Purge selected" deletes the messages picked from Discord
//! through the core's Cancella tutto deletion, one at a time, its progress
//! live on a card with Cancel; what Settings protect is never purged.
//! Clear history empties the trail on this computer alone.
//!
//! Backy activity: a clock on the title bar, by the Inbox, while Settings
//! show it, opens a popout of the tools running or done, each with its
//! progress and Open tool.

mod lab;
mod mutual;

use std::{collections::BTreeSet, time::Duration};

use backcord_core::{
    application::{Action, SentPurge},
    send_trail::{self, Filter, Kind as Sent, Period, Protection, Record, Target},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Subscription, Task,
    widget::{Space, button, column, container, row, text},
};

use crate::{
    app::{App, Message},
    controls::{self, Kind, action, choices_within},
    ctx::{Ctx, Cx, Request, Screen},
    dialog::buttons,
    elide::elide,
    fonts::BOLD,
    form::{self, switch},
    layout::Prefs,
    settings::{Event as SettingsEvent, Pref, Section},
};

/// The most messages a page of the history shows.
pub const PAGE: usize = 50;
/// How often the page looks for changes to the trail while it shows.
const EVERY: Duration = Duration::from_secs(1);
/// The search field's id, and the protections'.
const SEARCH_FIELD: &str = "backy-search";
const CHANNELS_FIELD: &str = "backy-protected-channels";
const USERS_FIELD: &str = "backy-protected-users";
/// The choices' width inside the page.
const CHOICES_WIDTH: f32 = 600.0;
/// The kinds, periods and purge targets as their choices name them, in
/// the order of `Sent::ALL`, `Period::ALL` and `Target::ALL`.
const KINDS: [&str; 5] = ["All", "Text", "With media", "Forwarded", "Replies"];
const PERIODS: [&str; 4] = ["Today", "7 days", "30 days", "All time"];
const TARGETS: [&str; 3] = ["All", "DMs only", "Servers only"];
/// The popout's width.
const POPOUT_WIDTH: f32 = 420.0;

/// Send Trail's history as the page shows it: the trail as last read, and
/// the search, filters, page and messages picked.
#[derive(Debug, Default)]
pub struct Scanner {
    /// The trail, the newest first, as it was read.
    records: Vec<Record>,
    /// The trail's version it was read at; none before it was.
    version: Option<u64>,
    /// Set by tests, which give the history their own records.
    pinned: bool,
    pub query: String,
    /// One destination, as [`Record::destination`] names it.
    pub destination: Option<String>,
    pub kind: Sent,
    pub period: Period,
    pub page: usize,
    /// The messages picked, by id.
    pub selected: BTreeSet<String>,
    /// Clear history asks first.
    clearing: bool,
    /// What the last Purge selected left out.
    note: Option<String>,
    /// Presence Lab's and Mutual Scanner's parts.
    pub lab: lab::Lab,
    pub mutual: mutual::Mutual,
}

impl Scanner {
    /// Reads the trail, the lab and the scanner's runs again.
    pub fn read(&mut self) {
        self.lab.read();
        self.mutual.read();
        if self.pinned {
            return;
        }
        self.version = Some(send_trail::version());
        self.records = send_trail::records();
        self.records.reverse();
        self.forget_gone();
    }

    /// Reads the trail again if it changed.
    fn fresh(&mut self) {
        if self.version != Some(send_trail::version()) {
            self.read();
        }
    }

    /// The picked that left the trail are picked no more.
    fn forget_gone(&mut self) {
        let records = &self.records;
        self.selected
            .retain(|id| records.iter().any(|record| record.id == *id));
    }

    /// The history shows `records`, the newest first, in place of the
    /// trail's.
    #[cfg(test)]
    pub fn pin(&mut self, records: Vec<Record>) {
        self.pinned = true;
        self.records = records;
        self.forget_gone();
    }

    /// What the search and filters ask.
    pub fn filter(&self) -> Filter {
        Filter {
            words: self.query.trim().to_lowercase(),
            destination: self.destination.clone(),
            kind: self.kind,
            period: self.period,
        }
    }

    /// The records the search and filters keep, the newest first.
    pub fn found(&self) -> Vec<&Record> {
        let filter = self.filter();
        let now = backcord_core::clock::now_ms();
        let midnight = send_trail::midnight(now);
        self.records
            .iter()
            .filter(|record| filter.keeps(record, now, midnight))
            .collect()
    }

    /// The records on the page shown, and how many pages there are.
    pub fn shown(&self) -> (Vec<&Record>, usize) {
        let found = self.found();
        let pages = found.len().div_ceil(PAGE).max(1);
        let page = self.page.min(pages - 1);
        let shown = found.into_iter().skip(page * PAGE).take(PAGE).collect();
        (shown, pages)
    }
}

/// A setting of Send Trail or of Backy activity, as the page changes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Setting {
    /// Record what I send.
    Record(bool),
    /// The purge's target, by its place in `Target::ALL`.
    Target(usize),
    ProtectDms(bool),
    Channels(String),
    Users(String),
    /// Show the activity button.
    Button(bool),
    /// Presence Lab, and its Log presence changes.
    Lab(bool),
    LabPresence(bool),
    /// Mutual Scanner, a server chosen or let go (the window's server id),
    /// Include bots and Skip existing friends.
    Mutual(bool),
    MutualServer(String),
    MutualBots(bool),
    MutualSkipFriends(bool),
}

/// What the core is to do, as `prefs` say: record or not, log or not,
/// learn from profiles or not.
pub fn apply(prefs: &Prefs) {
    send_trail::set_recording(prefs.send_trail.unwrap_or(false));
    backcord_core::presence_lab::set(
        prefs.presence_lab.unwrap_or(false),
        prefs.presence_lab_presence.unwrap_or(false),
    );
    backcord_core::mutual_scanner::set_on(prefs.mutual_scanner.unwrap_or(false));
}

/// Changes a setting, keeps it in `layout.json` and hands it to the core.
pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::Record(on) => {
            prefs.send_trail = Some(on);
            cx.keep("send_trail", on);
        }
        Setting::Target(index) => {
            let index = index.min(Target::ALL.len() - 1);
            prefs.send_trail_target = Some(index);
            cx.keep("send_trail_target", index);
        }
        Setting::ProtectDms(on) => {
            prefs.send_trail_protect_dms = Some(on);
            cx.keep("send_trail_protect_dms", on);
        }
        Setting::Channels(written) => {
            prefs.send_trail_protected_channels = Some(written.clone());
            cx.keep("send_trail_protected_channels", written);
        }
        Setting::Users(written) => {
            prefs.send_trail_protected_users = Some(written.clone());
            cx.keep("send_trail_protected_users", written);
        }
        Setting::Button(on) => {
            prefs.backy_activity_button = Some(on);
            cx.keep("backy_activity_button", on);
        }
        Setting::Lab(on) => {
            prefs.presence_lab = Some(on);
            cx.keep("presence_lab", on);
        }
        Setting::LabPresence(on) => {
            prefs.presence_lab_presence = Some(on);
            cx.keep("presence_lab_presence", on);
        }
        Setting::Mutual(on) => {
            prefs.mutual_scanner = Some(on);
            cx.keep("mutual_scanner", on);
        }
        Setting::MutualServer(server) => {
            let servers = &mut prefs.mutual_scanner_servers;
            if let Some(at) = servers.iter().position(|each| *each == server) {
                servers.remove(at);
            } else {
                servers.push(server);
            }
            let servers = servers.clone();
            cx.keep("mutual_scanner_servers", servers);
        }
        Setting::MutualBots(on) => {
            prefs.mutual_scanner_bots = Some(on);
            cx.keep("mutual_scanner_bots", on);
        }
        Setting::MutualSkipFriends(on) => {
            prefs.mutual_scanner_skip_friends = Some(on);
            cx.keep("mutual_scanner_skip_friends", on);
        }
    }
    apply(&cx.layout.prefs);
}

/// What a purge leaves alone, as `prefs` say.
pub fn protection(prefs: &Prefs) -> Protection {
    let ids = |written: &Option<String>| send_trail::ids(written.as_deref().unwrap_or_default());
    Protection {
        target: Target::ALL
            .get(prefs.send_trail_target.unwrap_or(0))
            .copied()
            .unwrap_or_default(),
        all_dms: prefs.send_trail_protect_dms.unwrap_or(false),
        channels: ids(&prefs.send_trail_protected_channels),
        users: ids(&prefs.send_trail_protected_users),
    }
}

/// Something done on the page.
#[derive(Clone, Debug)]
pub enum Event {
    /// A look for changes to the trail.
    Tick,
    Query(String),
    /// One destination shown, or all.
    Destination(Option<String>),
    Kind(usize),
    Period(usize),
    Page(usize),
    /// A message picked or let go, by its id.
    Pick(String),
    /// Every message on the page shown picked, or let go.
    PickShown(bool),
    Purge,
    /// Cancel the purge going on.
    Stop,
    Clear,
    ConfirmClear(bool),
    /// Open a message in its channel, by its id.
    Jump(String),
    /// Presence Lab's, and Mutual Scanner's.
    Lab(lab::Event),
    Mutual(mutual::Event),
}

fn message(event: Event) -> Message {
    Message::Settings(SettingsEvent::Backy(event))
}

fn setting(setting: Setting) -> Message {
    Message::Settings(SettingsEvent::Pref(Pref::Backy(setting)))
}

/// Looks for changes to the trail while its page shows.
pub fn subscription(app: &App) -> Option<Subscription<Message>> {
    app.win
        .settings
        .get()
        .is_some_and(|settings| settings.section() == Section::BackyScanner)
        .then(|| iced::time::every(EVERY).map(|_| message(Event::Tick)))
}

pub fn update(scanner: &mut Scanner, event: Event, cx: &mut Cx<'_>) -> Task<Message> {
    scanner.fresh();
    match event {
        Event::Tick => {
            scanner.lab.fresh();
            scanner.mutual.fresh();
        }
        Event::Lab(event) => return lab::update(&mut scanner.lab, event, cx),
        Event::Mutual(event) => return mutual::update(&mut scanner.mutual, event, cx),
        Event::Query(query) => {
            scanner.query = query;
            scanner.page = 0;
        }
        Event::Destination(destination) => {
            scanner.destination = destination;
            scanner.page = 0;
        }
        Event::Kind(kind) => {
            scanner.kind = Sent::ALL.get(kind).copied().unwrap_or_default();
            scanner.page = 0;
        }
        Event::Period(period) => {
            scanner.period = Period::ALL.get(period).copied().unwrap_or_default();
            scanner.page = 0;
        }
        Event::Page(page) => scanner.page = page,
        Event::Pick(id) => {
            if !scanner.selected.remove(&id) {
                scanner.selected.insert(id);
            }
        }
        Event::PickShown(pick) => {
            let shown: Vec<String> = scanner
                .shown()
                .0
                .iter()
                .map(|record| record.id.clone())
                .collect();
            for id in shown {
                if pick {
                    scanner.selected.insert(id);
                } else {
                    scanner.selected.remove(&id);
                }
            }
        }
        Event::Purge => purge(scanner, cx),
        Event::Stop => cx.dispatch(Action::StopPurgeSent),
        Event::Clear => scanner.clearing = true,
        Event::ConfirmClear(clear) => {
            scanner.clearing = false;
            if clear {
                send_trail::clear();
                scanner.selected.clear();
                scanner.read();
            }
        }
        Event::Jump(id) => {
            let Some(record) = scanner.records.iter().find(|record| record.id == id) else {
                return Task::none();
            };
            let (room, item) = (record.room(), record.item());
            cx.request(Request::Close(Screen::Settings));
            cx.dispatch(Action::JumpInRoom { room, item });
        }
    }
    Task::none()
}

/// Purge selected: the messages picked that Settings don't protect go to
/// the core's deletion, the newest first; the rest stay, as the note says.
fn purge(scanner: &mut Scanner, cx: &mut Cx<'_>) {
    if cx
        .state()
        .sent_purge
        .as_ref()
        .is_some_and(SentPurge::running)
    {
        return;
    }
    let protection = protection(&cx.layout.prefs);
    let (allowed, kept): (Vec<&Record>, Vec<&Record>) = scanner
        .records
        .iter()
        .filter(|record| scanner.selected.contains(&record.id))
        .partition(|record| protection.allows(record));
    scanner.note =
        (!kept.is_empty()).then(|| t(format!("{} protected messages were left out.", kept.len())));
    let messages: Vec<(String, String)> = allowed
        .iter()
        .map(|record| (record.channel.clone(), record.id.clone()))
        .collect();
    if messages.is_empty() {
        return;
    }
    for (_, id) in &messages {
        scanner.selected.remove(id);
    }
    cx.dispatch(Action::PurgeSent(messages));
}

/// When a message was sent, as the clock shows times.
fn when(at: u64, twelve_hour: bool) -> String {
    let Some(time) = chrono::DateTime::from_timestamp_millis(at as i64) else {
        return String::new();
    };
    let format = if twelve_hour {
        "%d/%m/%Y %I:%M %p"
    } else {
        "%d/%m/%Y %H:%M"
    };
    time.with_timezone(&chrono::Local)
        .format(format)
        .to_string()
}

/// The page, in order: what it is, Presence Lab, Mutual Scanner, then
/// Send Trail and its settings, its history and purge.
pub fn page<'a>(scanner: &'a Scanner, cx: Ctx<'a>) -> Vec<Element<'a, Message>> {
    let theme = cx.look.theme;
    let look = cx.look;
    let prefs = &cx.layout.prefs;
    let recording = prefs.send_trail.unwrap_or(false);
    let protect_dms = prefs.send_trail_protect_dms.unwrap_or(false);
    let button = button_shown(prefs);
    let target = prefs.send_trail_target.unwrap_or(0);
    let mut parts = vec![form::note(
        theme,
        tr(
            "Backy Scanner gathers the Kamidere tools, each off until you turn it on. They work only from what Discord already sends BACKCORD and ask it for nothing; what they keep stays on this computer and is never uploaded.",
        ),
    )];
    parts.extend(lab::page(&scanner.lab, cx));
    parts.extend(mutual::page(&scanner.mutual, cx));
    parts.extend([
        form::title(theme, tr("Send Trail")),
        switch(
            tr("Record what I send"),
            recording,
            Some(setting(Setting::Record(!recording))),
        )
        .description(tr("Keeps each message you send, forwards included: where it went, what it said, its files and a link to it. Deleted messages leave the trail."))
        .view(look),
        form::heading(theme, tr("PURGE TARGET")),
        choices_within(
            theme,
            &TARGETS.map(tr),
            target,
            CHOICES_WIDTH,
            |index| setting(Setting::Target(index)),
        ),
        switch(
            tr("Protect all DMs"),
            protect_dms,
            Some(setting(Setting::ProtectDms(!protect_dms))),
        )
        .description(tr("No message sent in a DM is ever purged."))
        .view(look),
    ]);
    for (id, heading, written, make) in [
        (
            CHANNELS_FIELD,
            "PROTECTED DM CHANNELS",
            &prefs.send_trail_protected_channels,
            Setting::Channels as fn(String) -> Setting,
        ),
        (
            USERS_FIELD,
            "PROTECTED DM USERS",
            &prefs.send_trail_protected_users,
            Setting::Users,
        ),
    ] {
        parts.push(form::heading(theme, tr(heading)));
        parts.push(
            form::field(
                theme,
                id,
                tr("IDs, separated by commas"),
                written.as_deref().unwrap_or_default(),
            )
            .padding([8.0, 10.0])
            .on_input(move |typed| setting(make(typed)))
            .into(),
        );
    }
    parts.push(
        switch(
            tr("Show the activity button"),
            button,
            Some(setting(Setting::Button(!button))),
        )
        .description(tr(
            "A clock on the title bar, by the Inbox, lists the tools running and done.",
        ))
        .view(look),
    );
    parts.extend(history(scanner, cx));
    parts
}

/// Selective outbound purge: the history, its search and filters, the
/// purge's card, the messages grouped by where they went, the pages, and
/// Clear history.
fn history<'a>(scanner: &'a Scanner, cx: Ctx<'a>) -> Vec<Element<'a, Message>> {
    let theme = cx.look.theme;
    let mut parts = vec![
        form::title(theme, tr("Selective outbound purge")),
        form::note(
            theme,
            t(format!("{} messages recorded", scanner.records.len())),
        ),
        form::field(
            theme,
            SEARCH_FIELD,
            tr("Search what you sent"),
            &scanner.query,
        )
        .padding([8.0, 10.0])
        .on_input(|query| message(Event::Query(query)))
        .into(),
        choices_within(
            theme,
            &KINDS.map(tr),
            Sent::ALL
                .iter()
                .position(|kind| *kind == scanner.kind)
                .unwrap_or(0),
            CHOICES_WIDTH,
            |index| message(Event::Kind(index)),
        ),
        choices_within(
            theme,
            &PERIODS.map(tr),
            Period::ALL
                .iter()
                .position(|period| *period == scanner.period)
                .unwrap_or(0),
            CHOICES_WIDTH,
            |index| message(Event::Period(index)),
        ),
    ];
    if let Some(destination) = &scanner.destination {
        parts.push(form::beside(
            text(t(format!("Destination: {destination}")))
                .size(14)
                .color(theme.text),
            action(
                theme,
                tr("All destinations"),
                Kind::Plain,
                Some(message(Event::Destination(None))),
            )
            .small(),
        ));
    }
    if let Some(purge) = &cx.state.sent_purge {
        parts.push(purge_card(purge, true, cx));
    }
    if let Some(note) = &scanner.note {
        parts.push(form::note_in(note.as_str(), theme.secondary));
    }
    let (shown, pages) = scanner.shown();
    if shown.is_empty() {
        let empty = if scanner.records.is_empty() {
            tr("Nothing recorded yet: turn on Record what I send, and what you send shows here.")
        } else {
            tr("No recorded messages match.")
        };
        parts.push(form::note(theme, empty));
    } else {
        let all_picked = shown
            .iter()
            .all(|record| scanner.selected.contains(&record.id));
        let running = cx.state.sent_purge.as_ref().is_some_and(SentPurge::running);
        parts.push(
            row![
                button(
                    row![
                        cx.look.checkbox(all_picked, false),
                        text(tr("Select all in view")).size(14).color(theme.text),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .padding([4, 6])
                .on_press(message(Event::PickShown(!all_picked)))
                .style(controls::lit_style(None, theme.hover, 6.0)),
                text(t(format!("{} selected", scanner.selected.len())))
                    .size(13)
                    .color(theme.muted),
                Space::new().width(Length::Fill),
                action(
                    theme,
                    tr("Purge selected"),
                    Kind::Danger,
                    (!scanner.selected.is_empty() && !running).then(|| message(Event::Purge)),
                )
                .small(),
            ]
            .spacing(12)
            .align_y(Alignment::Center)
            .into(),
        );
        parts.extend(groups(&shown, scanner, cx));
        if pages > 1 {
            let page = scanner.page.min(pages - 1);
            parts.push(
                row![
                    action(
                        theme,
                        tr("Previous"),
                        Kind::Plain,
                        (page > 0).then(|| message(Event::Page(page - 1))),
                    )
                    .small(),
                    text(t(format!("Page {} of {pages}", page + 1)))
                        .size(13)
                        .color(theme.secondary),
                    action(
                        theme,
                        tr("Next"),
                        Kind::Plain,
                        (page + 1 < pages).then(|| message(Event::Page(page + 1))),
                    )
                    .small(),
                ]
                .spacing(12)
                .align_y(Alignment::Center)
                .into(),
            );
        }
    }
    if scanner.clearing {
        parts.push(form::note_in(
            tr("Clear the whole history? Your messages stay on Discord."),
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
                tr("Clear history"),
                Kind::Danger,
                Some(message(Event::ConfirmClear(true))),
            )
            .into(),
        ]));
    } else {
        parts.push(buttons([action(
            theme,
            tr("Clear history"),
            Kind::Danger,
            (!scanner.records.is_empty()).then(|| message(Event::Clear)),
        )
        .into()]));
    }
    parts
}

/// The messages shown, under where each went, in the order the newest of
/// each came.
fn groups<'a>(
    shown: &[&'a Record],
    scanner: &'a Scanner,
    cx: Ctx<'a>,
) -> Vec<Element<'a, Message>> {
    let theme = cx.look.theme;
    let mut order: Vec<(String, Vec<&'a Record>)> = Vec::new();
    for record in shown {
        let destination = record.destination();
        match order.iter_mut().find(|(each, _)| *each == destination) {
            Some((_, records)) => records.push(record),
            None => order.push((destination, vec![record])),
        }
    }
    let twelve_hour = cx.layout.prefs.twelve_hour_clock;
    order
        .into_iter()
        .map(|(destination, records)| {
            let only = (scanner.destination.as_deref() != Some(destination.as_str()))
                .then(|| message(Event::Destination(Some(destination.clone()))));
            let mut group = column![
                row![
                    container(elide(destination).size(15).font(BOLD).color(theme.text))
                        .width(Length::Fill),
                    action(theme, tr("Only this"), Kind::Ghost, only).small(),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
            ]
            .spacing(4);
            for record in records {
                group = group.push(record_row(
                    record,
                    scanner.selected.contains(&record.id),
                    twelve_hour,
                    cx,
                ));
            }
            let sunken = theme.sunken;
            container(group)
                .padding(10)
                .width(Length::Fill)
                .style(move |_| crate::style::rounded(sunken, 8))
                .into()
        })
        .collect()
}

/// A message: its checkbox, its preview, when it went and what it is, and
/// Jump.
fn record_row<'a>(
    record: &'a Record,
    picked: bool,
    twelve_hour: bool,
    cx: Ctx<'a>,
) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let mut tags = vec![when(record.at, twelve_hour)];
    if record.has_media() {
        tags.push(t(format!("{} files", record.media.len())));
    }
    if record.forwarded {
        tags.push(tr("Forwarded").to_owned());
    }
    if record.reply.is_some() {
        tags.push(tr("In reply").to_owned());
    }
    let preview = if record.preview.is_empty() {
        tr("(no text)")
    } else {
        record.preview.as_str()
    };
    let face = row![
        cx.look.checkbox(picked, false),
        column![
            elide(preview).size(14).color(theme.text),
            text(tags.join(" · ")).size(12).color(theme.muted),
        ]
        .spacing(2)
        .width(Length::Fill),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    row![
        button(face)
            .padding([4, 6])
            .width(Length::Fill)
            .on_press(message(Event::Pick(record.id.clone())))
            .style(controls::lit_style(None, theme.hover, 6.0)),
        action(
            theme,
            tr("Jump"),
            Kind::Ghost,
            Some(message(Event::Jump(record.id.clone()))),
        )
        .small(),
    ]
    .spacing(6)
    .align_y(Alignment::Center)
    .into()
}

/// What a purge has done, and its state, in words.
fn purge_status(purge: &SentPurge) -> String {
    match (&purge.error, purge.ended, purge.stopping) {
        (Some(error), true, _) => t(format!("Stopped after {} deleted: {error}", purge.deleted)),
        (None, true, true) => t(format!("Cancelled: {} deleted.", purge.deleted)),
        (None, true, false) => t(format!(
            "Done: {} deleted, {} skipped.",
            purge.deleted, purge.skipped
        )),
        (_, false, true) => tr("Stopping…").to_owned(),
        (_, false, false) => t(format!("Running: {} of {}", purge.done(), purge.total)),
    }
}

/// A purge's card: its name, state, bar, and Cancel on the page or Open
/// tool in the popout.
fn purge_card<'a>(purge: &SentPurge, on_page: bool, cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let share = if purge.total == 0 {
        1.0
    } else {
        purge.done() as f32 / purge.total as f32
    };
    let filled = (share.clamp(0.0, 1.0) * 1000.0).round() as u16;
    let accent = if purge.error.is_some() {
        theme.danger
    } else {
        theme.accent
    };
    let bar: Element<'a, Message> = if filled == 0 {
        Space::new().width(Length::Fill).height(6).into()
    } else {
        row![
            container(Space::new().height(6))
                .width(Length::FillPortion(filled))
                .style(move |_| crate::style::rounded(accent, 3.0)),
            Space::new().width(Length::FillPortion(1000 - filled)),
        ]
        .into()
    };
    let raised = theme.raised;
    let end: Element<'a, Message> = if on_page {
        action(
            theme,
            tr("Cancel"),
            Kind::Plain,
            (purge.running() && !purge.stopping).then(|| message(Event::Stop)),
        )
        .small()
        .into()
    } else {
        action(
            theme,
            tr("Open tool"),
            Kind::Plain,
            Some(Message::Backy(Popout::OpenTool)),
        )
        .small()
        .into()
    };
    let sunken = theme.sunken;
    container(
        column![
            row![
                text(tr("Send Trail purge"))
                    .size(15)
                    .font(BOLD)
                    .color(theme.text)
                    .width(Length::Fill),
                end,
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            text(purge_status(purge)).size(13).color(theme.secondary),
            text(t(format!("{} of {}", purge.done(), purge.total)))
                .size(12)
                .color(theme.muted),
            container(bar)
                .width(Length::Fill)
                .style(move |_| crate::style::rounded(raised, 3.0)),
        ]
        .spacing(6),
    )
    .padding(12)
    .width(Length::Fill)
    .style(move |_| crate::style::rounded(sunken, 8))
    .into()
}

#[cfg(test)]
pub use lab::Event as LabEvent;
pub use lab::{menu_act as lab_menu_act, person_rows as lab_rows};
#[cfg(test)]
pub use mutual::Event as MutualEvent;

/// Whether Backy activity's clock shows on the title bar.
pub fn button_shown(prefs: &Prefs) -> bool {
    prefs.backy_activity_button.unwrap_or(false)
}

/// Something done to Backy activity's popout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Popout {
    /// The clock: it opens, or closes.
    Toggle,
    Close,
    /// A task's Open tool: Backy Scanner's page.
    OpenTool,
}

pub fn popout(app: &mut App, event: Popout) -> Task<Message> {
    match event {
        Popout::Toggle => app.backy_activity = !app.backy_activity,
        Popout::Close => app.backy_activity = false,
        Popout::OpenTool => {
            app.backy_activity = false;
            return app.update(Message::Settings(SettingsEvent::Open(
                Section::BackyScanner,
            )));
        }
    }
    Task::none()
}

/// The popout over the window, while it's open: each tool running or done,
/// or that none is.
pub fn popout_view<'a>(open: bool, cx: Ctx<'a>) -> Option<Element<'a, Message>> {
    if !open {
        return None;
    }
    let close = Message::Backy(Popout::Close);
    let mut body = vec![cx.look.dialog_head(tr("Backy activity"), close.clone())];
    match &cx.state.sent_purge {
        Some(purge) => body.push(purge_card(purge, false, cx)),
        None => body.push(form::note(cx.look.theme, tr("No tools are running."))),
    }
    Some(cx.look.framed(body, POPOUT_WIDTH, close))
}
