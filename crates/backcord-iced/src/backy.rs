//! Backy's pages under Settings' PLUGINS (credits in THIRD_PARTY.md), each
//! tool off unless turned on, each working only from what Discord already
//! sends this client and keeping what it finds on this computer alone.
//! Each page is a dashboard (`backy/kit.rs`): a hero card with Backy's
//! mark and its tags, then panels of stat tiles, chips, cards, search
//! boxes and tabs, in the theme's colours.
//!
//! The page goes in order: its own hero; Presence Lab (`backy/lab.rs`),
//! the people followed and the sessions logged of them; Mutual Scanner
//! (`backy/mutual.rs`), the cached members of the servers chosen who share
//! more with this account; then Send Trail's hero, its settings, and its
//! history (`backcord_core::send_trail`), searched, filtered by
//! destination, kind and period, grouped by where each message went, a page
//! at a time. "Purge selected" deletes the messages picked from Discord
//! through the core's Cancella tutto deletion, one at a time, its progress
//! live on a card with Cancel; what Settings protect is never purged.
//! Clear history empties the trail on this computer alone. The avatars and
//! icons the page shows are asked for as the member lists' are
//! ([`pictures`]).
//!
//! Stalking (`backy/stalking.rs`) has a page of its own, under this one in
//! the column ([`stalking_page`]): its warning, settings, targets and log.
//!
//! Backy activity: a clock on the title bar, by the Inbox, while Settings
//! show it, opens a popout under it: the tools running or done, each with its state, progress and Open tool.

mod kit;
mod lab;
mod mutual;
mod stalking;

use std::{cell::RefCell, collections::BTreeSet, time::Duration};

use backcord_core::{
    application::{Action, SentPurge},
    send_trail::{self, Filter, Kind as Sent, Period, Protection, Record, Target},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Subscription, Task,
    widget::{Space, button, column, container, mouse_area, row, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    controls::{self, Kind, action, choices_within},
    ctx::{Ctx, Cx, Request, Screen},
    elide::elide,
    fonts::BOLD,
    form::{self, switch},
    layout::Prefs,
    pictures::Icon,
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
const POPOUT_WIDTH: f32 = 320.0;

/// Send Trail's history as the page shows it: the trail as last read, and
/// the search, filters, page and messages picked.
#[derive(Debug, Default)]
pub struct Scanner {
    /// The trail, the newest first, as it was read.
    records: Vec<Record>,
    /// What the search and filters found of them last, whatever the period.
    kept: RefCell<Option<Kept>>,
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
    /// Purge selected asks first.
    purging: bool,
    /// What the last Purge selected left out.
    note: Option<String>,
    /// Presence Lab's, Mutual Scanner's and Stalking's parts.
    pub lab: lab::Lab,
    pub mutual: mutual::Mutual,
    pub stalking: stalking::Stalking,
}

/// The places of the records that a search and filters keep, but for the
/// period, which goes by the clock.
#[derive(Debug)]
struct Kept {
    filter: Filter,
    places: Vec<usize>,
}

impl Scanner {
    /// Reads again what `section`, one of Backy's pages, shows: the
    /// scanner's runs, the lab, the trail or Stalking's logs, which are on
    /// disk and come later.
    pub fn read(&mut self, section: Section) -> Task<Message> {
        match section {
            Section::BackyScanner => self.mutual.read(),
            Section::BackyPresenceLab => self.lab.read(),
            Section::Stalking => return self.stalking.read(),
            _ => self.read_trail(),
        }
        Task::none()
    }

    /// Reads the trail again.
    fn read_trail(&mut self) {
        if self.pinned {
            return;
        }
        self.version = Some(send_trail::version());
        self.records = send_trail::records();
        self.records.reverse();
        *self.kept.get_mut() = None;
        self.forget_gone();
    }

    /// Reads the trail again if it changed.
    fn fresh(&mut self) {
        if self.version != Some(send_trail::version()) {
            self.read_trail();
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
        *self.kept.get_mut() = None;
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

    /// The records the search and filters keep, the newest first. They're
    /// searched once for the same search and filters, but for the period.
    pub fn found(&self) -> Vec<&Record> {
        let now = backcord_core::clock::now_ms();
        let midnight = send_trail::midnight(now);
        let filter = Filter {
            period: Period::All,
            ..self.filter()
        };
        let mut kept = self.kept.borrow_mut();
        if kept.as_ref().is_none_or(|kept| kept.filter != filter) {
            let places = (0..self.records.len())
                .filter(|at| filter.keeps(&self.records[*at], now, midnight))
                .collect();
            *kept = Some(Kept { filter, places });
        }
        let period = Filter {
            period: self.period,
            ..Filter::default()
        };
        kept.iter()
            .flat_map(|kept| &kept.places)
            .map(|at| &self.records[*at])
            .filter(|record| period.keeps(record, now, midnight))
            .collect()
    }

    /// The records on the page shown, and how many pages there are.
    pub fn shown(&self) -> (Vec<&Record>, usize) {
        self.page_of(self.found())
    }

    /// Those of the records `found` on the page shown, and how many pages
    /// there are.
    fn page_of<'a>(&self, found: Vec<&'a Record>) -> (Vec<&'a Record>, usize) {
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
    /// The servers chosen, all at once: Select visible, and Clear.
    MutualServers(Vec<String>),
    MutualBots(bool),
    MutualSkipFriends(bool),
    /// Stalking, on or off (its page asks first, the first time); one of
    /// Stalker's switches; and the targets as written.
    Stalking(bool),
    StalkingSwitch(backcord_core::stalking::Switch, bool),
    StalkingTargets(String),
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
    backcord_core::stalking::set(stalking::settings(prefs));
}

/// Changes a setting, keeps it in `layout.json` and hands it to the core.
pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let protects = matches!(
        setting,
        Setting::ProtectDms(_) | Setting::Channels(_) | Setting::Users(_)
    );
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
        Setting::MutualServers(servers) => {
            prefs.mutual_scanner_servers.clone_from(&servers);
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
        Setting::Stalking(on) => {
            prefs.stalking = Some(on);
            cx.keep("stalking", on);
        }
        Setting::StalkingSwitch(switch, on) => {
            prefs.stalking_switches.insert(switch.key().to_owned(), on);
            let switches = prefs.stalking_switches.clone();
            cx.keep("stalking_switches", switches);
        }
        Setting::StalkingTargets(written) => {
            prefs.stalking_targets = Some(written.clone());
            cx.keep("stalking_targets", written);
        }
    }
    apply(&cx.layout.prefs);
    // Media Only and Text Only stop at once in a chat protected now.
    if protects && crate::auto_purge::stop_protected(cx.client, &cx.layout.prefs) {
        cx.touch();
    }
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
    /// Purge selected, which asks first, and its answer.
    Purge,
    ConfirmPurge(bool),
    /// Cancel the purge going on.
    Stop,
    Clear,
    ConfirmClear(bool),
    /// Open a message in its channel, by its id.
    Jump(String),
    /// Presence Lab's, Mutual Scanner's and Stalking's.
    Lab(lab::Event),
    Mutual(mutual::Event),
    Stalking(stalking::Event),
}

fn message(event: Event) -> Message {
    Message::Settings(SettingsEvent::Backy(event))
}

fn setting(setting: Setting) -> Message {
    Message::Settings(SettingsEvent::Pref(Pref::Backy(setting)))
}

/// Looks for changes to the trail while its page shows.
pub fn subscription(app: &App) -> Option<Subscription<Message>> {
    look(app).map(|_| iced::time::every(EVERY).map(|_| message(Event::Tick)))
}

/// A look at it, while its page and the window show.
pub fn look(app: &App) -> Option<Message> {
    let settings = app.win.settings.get().filter(|_| app.window_shows())?;
    is_page(settings.section()).then(|| message(Event::Tick))
}

/// One of Backy's events come after Settings closed, its page gone with
/// them: Export and analyse done still reads its members in, keeping its
/// run, and saves its file, rather than losing the profiles it spent
/// minutes asking for; and Stalking's export says how it went. The rest are
/// the page's own, and go with it.
pub fn closed(event: Event, cx: &mut Cx<'_>) -> Task<Message> {
    match event {
        Event::Mutual(event @ (mutual::Event::Collected(..) | mutual::Event::Exported(..))) => {
            mutual::update(&mut mutual::Mutual::default(), event, cx)
        }
        Event::Stalking(stalking::Event::Exported(words)) => {
            stalking::exported(words, cx);
            Task::none()
        }
        _ => Task::none(),
    }
}

pub fn update(scanner: &mut Scanner, event: Event, cx: &mut Cx<'_>) -> Task<Message> {
    scanner.fresh();
    // The avatars and icons shown, asked for as a member list's are.
    cx.request(Request::Ask);
    match event {
        Event::Tick => {
            // The trail kept shows while recording is off too.
            if let Some(me) = cx.state().discord_user.as_deref() {
                send_trail::start_reading(me);
            }
            lab::tick(&mut scanner.lab, cx);
            mutual::tick(&mut scanner.mutual, cx);
            return stalking::tick(&mut scanner.stalking);
        }
        Event::Lab(event) => return lab::update(&mut scanner.lab, event, cx),
        Event::Mutual(event) => return mutual::update(&mut scanner.mutual, event, cx),
        Event::Stalking(event) => return stalking::update(&mut scanner.stalking, event, cx),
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
        Event::Purge => scanner.purging = true,
        Event::ConfirmPurge(go) => {
            scanner.purging = false;
            if go {
                purge(scanner, cx);
            }
        }
        Event::Stop => cx.dispatch(Action::StopPurgeSent),
        Event::Clear => scanner.clearing = true,
        Event::ConfirmClear(clear) => {
            scanner.clearing = false;
            if clear {
                send_trail::clear();
                scanner.selected.clear();
                scanner.read_trail();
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

/// Whether `section` is one of Backy's pages.
pub fn is_page(section: Section) -> bool {
    matches!(
        section,
        Section::BackyScanner
            | Section::BackyPresenceLab
            | Section::BackySendTrail
            | Section::Stalking
    )
}

/// One of Backy's pages: Backy Scanner (`backy/mutual.rs`), Backy Presence
/// Lab (`backy/lab.rs`), Backy Send Trail (its hero, its settings, its
/// history and purge) or Stalking (`backy/stalking.rs`).
pub fn page<'a>(scanner: &'a Scanner, section: Section, cx: Ctx<'a>) -> Vec<Element<'a, Message>> {
    match section {
        Section::BackyScanner => mutual::page(&scanner.mutual, cx),
        Section::BackyPresenceLab => lab::page(&scanner.lab, cx),
        Section::Stalking => stalking::page(&scanner.stalking, cx),
        _ => {
            let found = scanner.found();
            vec![
                trail_hero(scanner, found.len(), cx),
                trail_settings(cx),
                history(scanner, found, cx),
            ]
        }
    }
}

/// Send Trail's hero: what it is, and its counts as tags, `found` of them
/// what the search and filters keep.
fn trail_hero<'a>(scanner: &'a Scanner, found: usize, cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let dms: BTreeSet<&str> = scanner
        .records
        .iter()
        .filter(|record| record.guild.is_none())
        .map(|record| record.channel.as_str())
        .collect();
    kit::hero(
        cx.look,
        tr("Backy Send Trail"),
        tr("Outbound history"),
        tr(
            "Keeps each message you send, forwards included: where it went, what it said, its files and a link to it. Deleted messages leave the trail.",
        ),
        vec![
            kit::chip(theme, t(format!("{} tracked", scanner.records.len())), true),
            kit::chip(theme, t(format!("{found} visible")), true),
            kit::chip(
                theme,
                t(format!("{} selected", scanner.selected.len())),
                true,
            ),
            kit::chip(theme, t(format!("{} DM threads known", dms.len())), true),
        ],
    )
}

/// Send Trail's settings: recording, what a purge leaves alone, and the
/// activity button.
fn trail_settings<'a>(cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let look = cx.look;
    let prefs = &cx.layout.prefs;
    let recording = prefs.send_trail.unwrap_or(false);
    let protect_dms = prefs.send_trail_protect_dms.unwrap_or(false);
    let button = button_shown(prefs);
    let target = prefs.send_trail_target.unwrap_or(0);
    let mut body = column![
        kit::head(
            theme,
            tr("Recording"),
            tr("What is recorded, and what a purge never touches."),
            Some(kit::badge(
                theme,
                if recording { tr("On") } else { tr("Off") },
                if recording {
                    kit::Tone::Success
                } else {
                    kit::Tone::Quiet
                },
            )),
        ),
        switch(
            tr("Record what I send"),
            recording,
            Some(setting(Setting::Record(!recording))),
        )
        .description(tr(
            "Only this account's own messages, on this computer, sealed for the login."
        ))
        .view(look),
        kit::field(
            theme,
            tr("Purge target"),
            choices_within(theme, &TARGETS.map(tr), target, CHOICES_WIDTH, |index| {
                setting(Setting::Target(index))
            },),
        ),
        switch(
            tr("Protect all DMs"),
            protect_dms,
            Some(setting(Setting::ProtectDms(!protect_dms))),
        )
        .description(tr("No message sent in a DM is ever purged."))
        .view(look),
    ]
    .spacing(kit::GAP);
    let mut fields = Vec::new();
    for (id, name, written, make) in [
        (
            CHANNELS_FIELD,
            "Protected DM channels",
            &prefs.send_trail_protected_channels,
            Setting::Channels as fn(String) -> Setting,
        ),
        (
            USERS_FIELD,
            "Protected DM users",
            &prefs.send_trail_protected_users,
            Setting::Users,
        ),
    ] {
        fields.push(kit::field(
            theme,
            tr(name),
            form::field(
                theme,
                id,
                tr("IDs, separated by commas"),
                written.as_deref().unwrap_or_default(),
            )
            .padding([8.0, 10.0])
            .on_input(move |typed| setting(make(typed))),
        ));
    }
    body = body.push(kit::grid(fields, 2));
    body = body.push(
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
    kit::panel(theme, body)
}

/// Selective outbound purge: the history, its search and filters, the
/// purge's card, the messages `found` grouped by where they went, the pages,
/// and Clear history; one panel.
fn history<'a>(scanner: &'a Scanner, found: Vec<&'a Record>, cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let mut body = column![
        kit::head(
            theme,
            tr("Selective outbound purge"),
            tr("Pick what you sent and delete it from Discord, one at a time; what Settings protect stays."),
            Some(kit::chip(
                theme,
                t(format!("{} messages recorded", scanner.records.len())),
                false
            )),
        ),
        kit::search(
            cx.look,
            SEARCH_FIELD,
            tr("Search messages, channels, servers or media"),
            &scanner.query,
            |query| message(Event::Query(query)),
        ),
        kit::grid(
            vec![
                kit::field(
                    theme,
                    tr("Type"),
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
                ),
                kit::field(
                    theme,
                    tr("Period"),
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
                ),
            ],
            1,
        ),
    ]
    .spacing(kit::INSIDE);
    if let Some(destination) = &scanner.destination {
        body = body.push(form::beside(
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
        body = body.push(purge_card(purge, cx));
    }
    if let Some(note) = &scanner.note {
        body = body.push(form::note_in(note.as_str(), theme.secondary));
    }
    let (shown, pages) = scanner.page_of(found);
    if shown.is_empty() {
        body = body.push(if scanner.records.is_empty() {
            kit::empty(
                cx.look,
                Icon::Send,
                tr("No saved sends yet"),
                tr("Nothing recorded yet: turn on Record what I send, and what you send shows here."),
            )
        } else {
            kit::empty(
                cx.look,
                Icon::Search,
                tr("No results match this view"),
                tr("No recorded messages match."),
            )
        });
    } else {
        let all_picked = shown
            .iter()
            .all(|record| scanner.selected.contains(&record.id));
        let running = cx.state.sent_purge.as_ref().is_some_and(SentPurge::running);
        body = body.push(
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
                .style(controls::lit_style(None, theme.hover, 6.0))
                .by_keys_as(
                    tr("Select all in view"),
                    crate::widgets::press::Role::Switch(all_picked),
                    theme.text,
                    true,
                ),
                kit::chip(
                    theme,
                    t(format!("{} selected", scanner.selected.len())),
                    false
                ),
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
            .align_y(Alignment::Center),
        );
        if scanner.purging && !running && !scanner.selected.is_empty() {
            body = body.push(form::note_in(
                t(format!(
                    "Delete the {} selected messages from Discord? The protected ones stay. This can't be undone.",
                    scanner.selected.len()
                )),
                theme.text,
            ));
            body = body.push(form::buttons([
                action(
                    theme,
                    tr("Cancel"),
                    Kind::Plain,
                    Some(message(Event::ConfirmPurge(false))),
                )
                .small()
                .into(),
                action(
                    theme,
                    tr("Delete"),
                    Kind::Danger,
                    Some(message(Event::ConfirmPurge(true))),
                )
                .small()
                .into(),
            ]));
        }
        for group in groups(&shown, scanner, cx) {
            body = body.push(group);
        }
        if pages > 1 {
            let page = scanner.page.min(pages - 1);
            body = body.push(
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
                .align_y(Alignment::Center),
            );
        }
    }
    if scanner.clearing {
        body = body.push(form::note_in(
            tr("Clear the whole history? Your messages stay on Discord."),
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
                tr("Clear history"),
                Kind::Danger,
                Some(message(Event::ConfirmClear(true))),
            )
            .small()
            .into(),
        ]));
    } else {
        body = body.push(form::buttons([action(
            theme,
            tr("Clear history"),
            Kind::Danger,
            (!scanner.records.is_empty()).then(|| message(Event::Clear)),
        )
        .small()
        .into()]));
    }
    kit::panel(theme, body)
}

/// The messages shown, under where each went, in the order the newest of
/// each came: a card each place, its name and count over its messages.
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
            let count = records.len();
            let mut group = column![
                row![
                    container(elide(destination).size(15).font(BOLD).color(theme.text))
                        .width(Length::Fill),
                    kit::chip(theme, t(format!("{count} entries")), false),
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
            kit::card(theme, group)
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
    let preview: std::borrow::Cow<'a, str> = if record.preview.is_empty() {
        tr("(no text)").into()
    } else if record.content.contains('<') {
        // Its emoji and mentions by name, before it's cut.
        let written = cx.app.written(record.guild.as_deref(), &record.content);
        backcord_core::send_trail::preview(&written).into()
    } else {
        record.preview.as_str().into()
    };
    let named = preview.to_string();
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
            .style(controls::lit_style(None, theme.hover, 6.0))
            .by_keys_as(
                named,
                crate::widgets::press::Role::Switch(picked),
                theme.text,
                true,
            ),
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

/// A purge as a running task: its name in bold, its state, how
/// far it is and its bar, and Cancel on the page or Open tool in the
/// popout.
fn purge_task<'a>(purge: &SentPurge, on_page: bool, cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let share = if purge.total == 0 {
        1.0
    } else {
        purge.done() as f32 / purge.total as f32
    };
    let accent = if purge.error.is_some() {
        theme.danger
    } else {
        theme.accent
    };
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
    let state = if purge.running() {
        tr("Running")
    } else if purge.error.is_some() {
        tr("Failed")
    } else if purge.stopping {
        tr("Cancelled")
    } else {
        tr("Completed")
    };
    column![
        row![
            text(tr("Send Trail purge"))
                .size(14)
                .font(BOLD)
                .color(theme.text)
                .width(Length::Fill),
            kit::badge(
                theme,
                state,
                match (purge.running(), purge.error.is_some()) {
                    (true, _) => kit::Tone::Warn,
                    (false, true) => kit::Tone::Danger,
                    (false, false) => kit::Tone::Success,
                },
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        text(purge_status(purge)).size(13).color(theme.secondary),
        text(t(format!("{} of {}", purge.done(), purge.total)))
            .size(12)
            .color(theme.muted),
        kit::meter(share, accent, theme.wash(0.1), 6.0),
        end,
    ]
    .spacing(6)
    .into()
}

/// A purge's card on the page: [`purge_task`] on a card.
fn purge_card<'a>(purge: &SentPurge, cx: Ctx<'a>) -> Element<'a, Message> {
    kit::card(cx.look.theme, purge_task(purge, true, cx))
}

#[cfg(test)]
pub use lab::Event as LabEvent;
pub use lab::{menu_act as lab_menu_act, person_rows as lab_rows};
#[cfg(test)]
pub use mutual::Event as MutualEvent;
#[cfg(test)]
pub use stalking::{Event as StalkingEvent, WARNING as STALKING_WARNING};
pub use stalking::{
    dialog as stalking_dialog, menu_act as stalk_menu_act, person_rows as stalk_rows,
    subscription as stalking_subscription, tell as stalking_tell,
};
#[cfg(test)]
pub use stalking::{settings as stalking_settings, targets as stalking_targets};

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
    /// A task's Open tool: the page of the tool it's from, Backy Send
    /// Trail's for its purge.
    OpenTool,
}

pub fn popout(app: &mut App, event: Popout) -> Task<Message> {
    match event {
        Popout::Toggle => app.backy_activity = !app.backy_activity,
        Popout::Close => app.backy_activity = false,
        Popout::OpenTool => {
            app.backy_activity = false;
            return app.update(Message::Settings(SettingsEvent::Open(
                Section::BackySendTrail,
            )));
        }
    }
    Task::none()
}

/// The popout under the title bar's clock, at the window's right, while
/// it's open: its title, then each tool
/// running or done over a line, or that none is. A click outside closes
/// it.
pub fn popout_view(app: &App) -> Option<Element<'_, Message>> {
    if !app.backy_activity {
        return None;
    }
    let cx = app.ctx();
    let theme = cx.look.theme;
    let mut body = column![
        text(tr("Backy activity"))
            .size(16)
            .font(BOLD)
            .color(theme.text)
    ]
    .spacing(12);
    match &cx.state.sent_purge {
        Some(purge) => {
            body = body.push(controls::bar(theme.line, Length::Fill, 1));
            body = body.push(purge_task(purge, false, cx));
        }
        None => {
            body = body.push(
                text(tr("No tools are running."))
                    .size(13)
                    .color(theme.muted),
            );
        }
    }
    let (raised, line) = (theme.raised, theme.line);
    let panel = container(body)
        .padding(12)
        .width(POPOUT_WIDTH)
        .style(move |_| crate::style::panel(raised, line, 8.0));
    // Under the clock, its right edge by the window's, as the Inbox's.
    let at_x = (app.window.width - POPOUT_WIDTH - 8.0).max(0.0);
    let at_y = crate::window_bar::bar_height(app) + 4.0;
    Some(
        iced::widget::stack![
            controls::outside(Message::Backy(Popout::Close), false),
            controls::placed(mouse_area(panel).on_press(Message::Nothing), at_x, at_y),
        ]
        .into(),
    )
}

/// The avatars and icons Backy Scanner's page shows while it's open: the
/// people followed and offered, the matches, the profile cache's, and the
/// servers to choose; asked for in the batch the member lists' go in.
pub fn pictures(app: &App) -> Vec<String> {
    let Some(settings) = app.win.settings.get().filter(|settings| {
        matches!(
            settings.section(),
            Section::BackyScanner | Section::BackyPresenceLab
        )
    }) else {
        return Vec::new();
    };
    let backy = &settings.backy;
    backy
        .lab
        .pictures()
        .chain(backy.mutual.pictures())
        .map(str::to_owned)
        .chain(
            app.client
                .state()
                .servers
                .iter()
                .filter(|server| server.discord)
                .filter_map(|server| server.icon.clone()),
        )
        .filter(|url| !url.is_empty())
        .collect()
}
