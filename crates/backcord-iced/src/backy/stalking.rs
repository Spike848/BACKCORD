//! Stalking's page (`backcord_core::stalking`), a port of a client mod's
//! Stalker plug-in (credits in THIRD_PARTY.md), laid out as Backy's other
//! pages: its hero and tags; the monitoring warning; Stalker's settings,
//! each with its own words and default, Open Stalking Folder and Export
//! Logs, which saves the logs, sealed on disk, as plain JSON where the
//! person chooses; the targets, written as user ids apart by commas or chosen from a person's
//! menu (Stalk and Unstalk); and the log viewer, its entries searched. The
//! logs are read off the window's thread, the ones read before showing until
//! then, and searched once for each change, not at each view.
//! Turning it on the first time asks first, with the same warning.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use backcord_core::{
    chat,
    stalking::{self, Entry, Settings, Switch},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Task,
    widget::{column, container, row, text},
};

use super::{
    Setting,
    kit::{self, Tone},
    setting, when,
};
use crate::{
    app::{App, Message},
    controls::{Kind, action},
    ctx::{Ctx, Cx},
    elide::elide,
    fonts::BOLD,
    form::{self, switch},
    layout::Prefs,
    menus::{MenuAct, MenuRow},
    pictures::Icon,
    settings::Event as SettingsEvent,
    theme::Theme,
};

/// The most log entries the viewer shows.
pub const SHOWN: usize = 200;
const TARGETS_FIELD: &str = "backy-stalking-targets";
const SEARCH_FIELD: &str = "backy-stalking-search";

/// The monitoring warning, word for word as the plug-in it ports gives it
/// (credits in THIRD_PARTY.md): its title, and its two paragraphs.
pub const WARNING_TITLE: &str = "Authorized and responsible use only.";
pub const WARNING: [&str; 2] = [
    "Use this plugin only with your own account and data or in an expressly authorized moderation, research, or security context. You are responsible for having any required lawful basis, consent or notice, minimizing what is collected, restricting access, and deleting local logs when they are no longer needed.",
    "Do not use it for stalking, harassment, intimidation, doxxing, unauthorized profiling, or monitoring communications you are not entitled to access. Local storage does not make unauthorized monitoring lawful. Nothing in this notice excludes liability that cannot be excluded under applicable law.",
];
/// What the activation warning says of the API for Stalker.
const API_RISK: &str = "This plugin is not flagged for bulk Discord API automation. The safety warning above still applies.";

/// Stalking as the page shows it: the log as last read, its search, and
/// whether turning it on is being asked.
#[derive(Debug, Default)]
pub struct Stalking {
    entries: Arc<Vec<Entry>>,
    /// The logs' version they were last asked for at, and the account's
    /// folder they're of; none before.
    version: Option<u64>,
    folder: Option<PathBuf>,
    /// The ask whose answer is still to come.
    asked: Option<u64>,
    /// This account's logs were read: before, how many there are isn't known.
    known: bool,
    query: String,
    /// Where in `entries` those the search finds are. [`Self::search`]
    /// follows each change of either.
    found: Vec<usize>,
    /// The first turning on waits for the warning's answer.
    pub asking: bool,
}

impl Stalking {
    /// Has the logs read again.
    pub fn read(&mut self) -> Task<Message> {
        self.read_from(stalking::folder())
    }

    /// Has the logs read again if one was written, or the account is another;
    /// one still being read is waited for first.
    fn fresh(&mut self) -> Task<Message> {
        let folder = stalking::folder();
        let same = self.folder == folder;
        if same && (self.asked.is_some() || self.version == Some(stalking::version())) {
            return Task::none();
        }
        self.read_from(folder)
    }

    /// Has the logs under `folder` read, on a thread of their own. Those
    /// shown stay until they come ([`Self::take`]), but another account's.
    fn read_from(&mut self, folder: Option<PathBuf>) -> Task<Message> {
        /// Counts the asks, those of pages closed since too.
        static ASKS: AtomicU64 = AtomicU64::new(0);
        if self.folder != folder {
            self.entries = Arc::default();
            self.found.clear();
            self.known = false;
        }
        // Before they're read: one written meanwhile has them read again.
        self.version = Some(stalking::version());
        self.folder.clone_from(&folder);
        let Some(folder) = folder else {
            // No account, no logs.
            self.asked = None;
            self.known = true;
            return Task::none();
        };
        let ask = ASKS.fetch_add(1, Ordering::Relaxed);
        self.asked = Some(ask);
        Task::perform(
            async move {
                let read = tokio::task::spawn_blocking(move || stalking::logs_in(&folder));
                match read.await {
                    Ok(entries) => Some(Arc::new(entries)),
                    Err(error) => {
                        tracing::warn!(%error, "could not read Stalking's logs");
                        None
                    }
                }
            },
            move |entries| message(Event::Read(ask, entries)),
        )
    }

    /// Takes in the logs read for `ask`, none if they couldn't be, while
    /// `folder` is the account's. False for an older ask's, or another
    /// account's, which are let go.
    fn take(&mut self, ask: u64, entries: Option<Arc<Vec<Entry>>>, folder: Option<&Path>) -> bool {
        if self.asked != Some(ask) || self.folder.as_deref() != folder {
            return false;
        }
        self.asked = None;
        self.known = true;
        if let Some(entries) = entries {
            self.entries = entries;
            self.search();
        }
        true
    }

    /// Works out again which entries the search finds.
    fn search(&mut self) {
        let words = self.query.trim().to_lowercase();
        let entries = self.entries.iter().enumerate();
        self.found = entries
            .filter(|(_, entry)| entry.matches(&words))
            .map(|(at, _)| at)
            .collect();
    }

    /// The entries the search finds, the newest first.
    fn found(&self) -> impl Iterator<Item = &Entry> {
        self.found.iter().map(|at| &self.entries[*at])
    }
}

/// Something done to Stalking on the page.
#[derive(Clone, Debug)]
pub enum Event {
    /// Its switch: turning it on the first time asks first.
    Turn(bool),
    /// The warning's answer: turn it on, or not.
    Confirm(bool),
    /// A target's Unstalk, by user id.
    Unstalk(String),
    Query(String),
    /// The logs read for the ask with this number, none if they couldn't be.
    Read(u64, Option<Arc<Vec<Entry>>>),
    OpenFolder,
    /// Asks where to save the logs in the clear, and saves them there.
    Export,
    /// How that went, in words; none when it was cancelled.
    Exported(Option<String>),
}

fn message(event: Event) -> Message {
    Message::Settings(SettingsEvent::Backy(super::Event::Stalking(event)))
}

/// Whether Stalking is on, as `prefs` say: off unless turned on.
pub fn on(prefs: &Prefs) -> bool {
    prefs.stalking.unwrap_or(false)
}

/// A Stalker switch as `prefs` say, else its default.
pub fn switched(prefs: &Prefs, switch: Switch) -> bool {
    prefs
        .stalking_switches
        .get(switch.key())
        .copied()
        .unwrap_or_else(|| switch.default_on())
}

/// The targets as `prefs` write them.
pub fn targets(prefs: &Prefs) -> Vec<String> {
    stalking::parse_targets(prefs.stalking_targets.as_deref().unwrap_or_default())
}

/// Stalking's settings for the core, as `prefs` say; none while it's off.
pub fn settings(prefs: &Prefs) -> Option<Settings> {
    if !on(prefs) {
        return None;
    }
    let mut settings = Settings::default();
    settings.targets = targets(prefs);
    for switch in Switch::ALL {
        settings.set(switch, switched(prefs, switch));
    }
    Some(settings)
}

/// A switch's name on the page.
fn label(switch: Switch) -> &'static str {
    match switch {
        Switch::StalkContext => tr("Stalk in the user menu"),
        Switch::NotifyCallJoin => tr("Notify on voice join"),
        Switch::NotifyCallLeave => tr("Notify on voice leave"),
        Switch::NotifyOffline => tr("Notify when offline"),
        Switch::NotifyOnline => tr("Notify when online"),
        Switch::NotifyDnd => tr("Notify on Do Not Disturb"),
        Switch::NotifyIdle => tr("Notify when idle"),
        Switch::NotifyGoOnline => tr("Notify on logging on"),
        Switch::EnableLogging => tr("Enable logging"),
        Switch::LogMessages => tr("Log messages"),
        Switch::LogMessagePreview => tr("Log message previews"),
        Switch::LogActivities => tr("Log activities"),
        Switch::NotifyActivities => tr("Notify activities"),
        Switch::LogCustomStatus => tr("Log custom status"),
        Switch::LogClientStatus => tr("Log client status"),
        Switch::LogVoiceStateChanges => tr("Log voice state changes"),
    }
}

pub fn update(stalking: &mut Stalking, event: Event, cx: &mut Cx<'_>) -> Task<Message> {
    match event {
        Event::Turn(true) if !cx.layout.prefs.stalking_warned.unwrap_or(false) => {
            stalking.asking = true;
        }
        Event::Turn(on) => super::set(Setting::Stalking(on), cx),
        Event::Confirm(yes) => {
            stalking.asking = false;
            if yes {
                cx.layout.prefs.stalking_warned = Some(true);
                cx.keep("stalking_warned", true);
                super::set(Setting::Stalking(true), cx);
            }
        }
        Event::Unstalk(user) => {
            let left: Vec<String> = targets(&cx.layout.prefs)
                .into_iter()
                .filter(|target| *target != user)
                .collect();
            super::set(Setting::StalkingTargets(left.join(",")), cx);
        }
        Event::Query(query) => {
            stalking.query = query;
            stalking.search();
        }
        // One written since is read at the page's next look.
        Event::Read(ask, entries) => {
            if stalking.take(ask, entries, stalking::folder().as_deref()) {
                return Task::none();
            }
        }
        Event::OpenFolder => {
            if let Some(folder) = stalking::folder() {
                crate::browser::open_folder(&folder);
            }
        }
        Event::Export => return export(),
        Event::Exported(words) => exported(words, cx),
    }
    stalking.fresh()
}

/// Asks where to save the logs, in Downloads unless another folder is
/// chosen, and writes them there as plain JSON.
fn export() -> Task<Message> {
    let folder = backcord_core::chat_export::downloads();
    Task::perform(
        async move {
            let mut asked = crate::file_dialog::new()
                .set_title(tr("Export Stalking logs"))
                .set_file_name("stalking-logs.json")
                .add_filter("JSON", &["json"]);
            if let Some(folder) = folder {
                asked = asked.set_directory(folder);
            }
            let path = asked.save_file().await?.path().to_owned();
            let written = tokio::task::spawn_blocking({
                let path = path.clone();
                move || stalking::export_logs(&path).map_err(|error| error.to_string())
            })
            .await
            .unwrap_or_else(|error| Err(error.to_string()));
            Some(export_words(&path, written))
        },
        |words| message(Event::Exported(words)),
    )
}

/// What's said of an export to `path`: where it is and whether some of the
/// logs couldn't be read, or why there's none.
fn export_words(path: &std::path::Path, written: Result<stalking::Exported, String>) -> String {
    match written {
        Ok(done) => {
            let words = t(format!("Stalking logs exported to {}", path.display()));
            if done.missed == 0 {
                return words;
            }
            let missed = t(format!(
                "{} log files couldn't be read whole: what they lack isn't in it.",
                done.missed
            ));
            format!("{words}. {missed}")
        }
        Err(error) => t(format!("Could not export the Stalking logs: {error}")),
    }
}

/// Tells how an export went, on the page or after it closed.
pub fn exported(words: Option<String>, cx: &mut Cx<'_>) {
    if let Some(words) = words {
        cx.dispatch(backcord_core::application::Action::Notice(words));
    }
}

/// The page's look for changes: the logs read again once written.
pub fn tick(stalking: &mut Stalking) -> Task<Message> {
    stalking.fresh()
}

/// Tells the notices waiting, while Stalking is on and stalks someone: the
/// window is woken as some come, once a second at most.
pub fn subscription(app: &App) -> Option<iced::Subscription<Message>> {
    let prefs = &app.layout.prefs;
    (on(prefs) && !targets(prefs).is_empty())
        .then(|| iced::Subscription::run(notices).map(|()| Message::StalkingTick))
}

fn notices() -> impl iced::futures::Stream<Item = ()> {
    crate::moments::news(stalking::notices_waiting, stalking::notices_come)
}

/// The notices waiting go to BACKCORD's notifications, titled Stalking;
/// none while it's off, nor in Do Not Disturb, as Voice Alerts'. A click
/// opens the voice channel joined, else a DM with them.
pub fn tell(app: &mut App) -> Task<Message> {
    let notices = stalking::take_notices();
    if !on(&app.layout.prefs) || app.client.state().do_not_disturb() {
        return Task::none();
    }
    for notice in notices {
        let room = notice.room.unwrap_or_else(|| {
            app.client
                .state()
                .rooms
                .iter()
                .find(|room| room.direct && room.person.as_deref() == Some(notice.user.as_str()))
                .map(|room| room.id.clone())
                .unwrap_or_default()
        });
        app.client.notify(chat::Alert {
            room,
            title: "Stalking".to_owned(),
            body: notice.words,
            picture: None,
            call: false,
            mention: false,
            relationship: false,
            friend: None,
            event: false,
            notice: Some(chat::OwnNotice::Watched),
            english_body: true,
        });
    }
    Task::none()
}

/// The monitoring warning, as a warning notice.
pub fn warning<'a>(cx: Ctx<'a>) -> Element<'a, Message> {
    kit::warning(
        cx.look,
        tr(WARNING_TITLE),
        WARNING.iter().map(|paragraph| tr(paragraph)).collect(),
    )
}

/// Stalking's part of the page, in order: the hero, the warning, the
/// settings, the targets and the log.
pub fn page<'a>(stalking: &'a Stalking, cx: Ctx<'a>) -> Vec<Element<'a, Message>> {
    let theme = cx.look.theme;
    let prefs = &cx.layout.prefs;
    let on = on(prefs);
    let logging = switched(prefs, Switch::EnableLogging);
    let mut tags = vec![
        kit::chip(theme, t(format!("{} targets", targets(prefs).len())), true),
        kit::chip(
            theme,
            if logging {
                tr("Logging on")
            } else {
                tr("Logging off")
            },
            true,
        ),
    ];
    tags.extend(count(stalking, theme, true));
    vec![
        kit::hero(
            cx.look,
            tr("Stalking"),
            tr("Presence alerts"),
            tr(
                "Notifies you whenever a person you choose does something: comes online, changes status, starts an activity, joins or leaves voice. It only hears what Discord already sends BACKCORD and asks it for nothing; its logs stay on this computer.",
            ),
            tags,
        ),
        warning(cx),
        settings_panel(on, !stalking.entries.is_empty(), cx),
        targets_panel(cx),
        log(stalking, logging, cx),
    ]
}

/// Stalker's settings: its switch, each of its own with its words, Open
/// Stalking Folder and, with something `logged`, Export Logs.
fn settings_panel<'a>(on: bool, logged: bool, cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let look = cx.look;
    let prefs = &cx.layout.prefs;
    let mut body = column![
        kit::head(
            theme,
            tr("Stalking settings"),
            tr("What it tells of and logs. Nothing is asked of Discord for it."),
            Some(kit::badge(
                theme,
                if on { tr("On") } else { tr("Off") },
                if on { Tone::Success } else { Tone::Quiet },
            )),
        ),
        switch(
            tr("Stalk the people chosen"),
            on,
            Some(message(Event::Turn(!on))),
        )
        .description(tr(
            "Tells of what the targets do as the gateway already tells BACKCORD: presences, voice states and messages. The first time, it asks first.",
        ))
        .view(look),
    ]
    .spacing(kit::GAP);
    for each in Switch::ALL {
        let value = switched(prefs, each);
        body = body.push(
            switch(
                label(each),
                value,
                Some(setting(Setting::StalkingSwitch(each, !value))),
            )
            .description(tr(each.about()))
            .view(look),
        );
        if each == Switch::EnableLogging {
            if value && stalking::locked() {
                body = body.push(form::note(
                    theme,
                    tr(
                        "The system's credential store gives no key: nothing is logged now, and the logs kept can't be read.",
                    ),
                ));
            }
            for (words, name, pressed) in [
                (
                    tr("Open the Stalking data folder: its files are encrypted."),
                    tr("Open Stalking Folder"),
                    stalking::folder().map(|_| Event::OpenFolder),
                ),
                (
                    tr("Save the logs as readable JSON, not encrypted, where you choose."),
                    tr("Export Logs"),
                    logged.then_some(Event::Export),
                ),
            ] {
                body = body.push(
                    row![
                        text(words).size(13).color(theme.muted).width(Length::Fill),
                        action(theme, name, Kind::Plain, pressed.map(message)).small(),
                    ]
                    .spacing(14)
                    .align_y(Alignment::Center),
                );
            }
        }
    }
    kit::panel(theme, body)
}

/// The targets: the user ids as written, and a card each with Unstalk.
fn targets_panel<'a>(cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let prefs = &cx.layout.prefs;
    let targets = targets(prefs);
    let mut body = column![
        kit::head(
            theme,
            tr("Targets"),
            tr("List of user IDs to stalk, separate with a comma."),
            Some(kit::chip(
                theme,
                t(format!("{} stalked", targets.len())),
                false
            )),
        ),
        kit::field(
            theme,
            tr("User IDs"),
            form::field(
                theme,
                TARGETS_FIELD,
                "1234,5678",
                prefs.stalking_targets.as_deref().unwrap_or_default(),
            )
            .padding([8.0, 10.0])
            .on_input(|typed| setting(Setting::StalkingTargets(typed))),
        ),
    ]
    .spacing(kit::INSIDE);
    if targets.is_empty() {
        body = body.push(kit::empty(
            cx.look,
            Icon::Eye,
            tr("No one stalked yet"),
            tr("Write their user IDs above, or choose Stalk in their menu."),
        ));
    }
    for user in targets {
        let (name, avatar) = cx
            .app
            .known_user(&user)
            .unwrap_or_else(|| (user.clone(), None));
        body = body.push(kit::card(
            theme,
            row![
                cx.avatar(avatar.as_deref(), &name, 36.0, 18.0, 1.0),
                column![
                    elide(name.clone()).size(14).font(BOLD).color(theme.text),
                    text(user.clone()).size(12).color(theme.muted),
                ]
                .spacing(2)
                .width(Length::Fill),
                action(
                    theme,
                    tr("Unstalk"),
                    Kind::Danger,
                    Some(message(Event::Unstalk(user))),
                )
                .small(),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ));
    }
    kit::panel(theme, body)
}

/// An entry's action, in words.
fn action_name(action: &str) -> &'static str {
    match action {
        "activity_start" => tr("Activity started"),
        "activity_stop" => tr("Activity stopped"),
        "activity_update" => tr("Activity changed"),
        "client_status_change" => tr("Client status"),
        "custom_status_change" => tr("Custom status"),
        "message_send" => tr("Message"),
        "status_change" => tr("Status"),
        "voice_join" => tr("Voice join"),
        "voice_leave" => tr("Voice leave"),
        "voice_update" => tr("Voice update"),
        _ => tr("Other"),
    }
}

/// How many entries there are, once they were read.
fn count<'a>(stalking: &Stalking, theme: &Theme, accent: bool) -> Option<Element<'a, Message>> {
    stalking.known.then(|| {
        let words = t(format!("{} entries", stalking.entries.len()));
        kit::chip(theme, words, accent)
    })
}

/// The log viewer: its count, the search, and a card each entry found.
fn log<'a>(stalking: &'a Stalking, logging: bool, cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let twelve_hour = cx.layout.prefs.twelve_hour_clock;
    let mut body = column![
        kit::head(
            theme,
            tr("Stalking log"),
            tr("What was logged, the newest first, from the files in the Stalking folder."),
            count(stalking, theme, false),
        ),
        kit::search(
            cx.look,
            SEARCH_FIELD,
            tr("Search names, events, channels or servers"),
            &stalking.query,
            |query| message(Event::Query(query)),
        ),
    ]
    .spacing(kit::GAP);
    // Before they were read, it says neither that there are any nor none.
    if stalking.found.is_empty() && stalking.known {
        body = body.push(if !stalking.entries.is_empty() {
            kit::empty(
                cx.look,
                Icon::Search,
                tr("No entries match."),
                tr("Broaden the search."),
            )
        } else if logging {
            kit::empty(
                cx.look,
                Icon::Folder,
                tr("Nothing logged yet."),
                tr("What the targets do shows here once it's logged."),
            )
        } else {
            kit::empty(
                cx.look,
                Icon::Folder,
                tr("Logging is off."),
                tr("Turn on Enable logging to keep what they do in local files."),
            )
        });
    }
    for entry in stalking.found().take(SHOWN) {
        let at = chrono::DateTime::parse_from_rfc3339(&entry.timestamp)
            .map(|at| at.timestamp_millis() as u64)
            .unwrap_or_default();
        let place = match (&entry.channel_name, &entry.guild_name) {
            (Some(channel), Some(guild)) => format!("{guild} › {channel}"),
            (Some(channel), None) => channel.clone(),
            (None, Some(guild)) => guild.clone(),
            (None, None) => String::new(),
        };
        let mut words = column![
            row![
                container(
                    elide(entry.username.as_str())
                        .size(14)
                        .font(BOLD)
                        .color(theme.text)
                )
                .width(Length::Fill),
                kit::badge(theme, action_name(&entry.action), Tone::Plain),
                kit::chip(theme, when(at, twelve_hour), false),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            text(entry.details.as_str()).size(13).color(theme.secondary),
        ]
        .spacing(6);
        if !place.is_empty() {
            words = words.push(text(place).size(12).color(theme.muted));
        }
        body = body.push(kit::card(theme, words));
    }
    let found = stalking.found.len();
    if found > SHOWN {
        body = body.push(form::note(
            theme,
            t(format!("{} more: search to narrow them.", found - SHOWN)),
        ));
    }
    kit::panel(theme, body)
}

/// Asks before Stalking turns on the first time: the monitoring warning, what it says of the API,
/// Cancel and Enable.
pub fn dialog<'a>(stalking: &'a Stalking, cx: Ctx<'a>) -> Option<Element<'a, Message>> {
    if !stalking.asking {
        return None;
    }
    let look = cx.look;
    let theme = look.theme;
    let cancel = message(Event::Confirm(false));
    let parts = vec![
        look.dialog_head(tr("Enable Stalking?"), cancel.clone()),
        warning(cx),
        row![
            text(tr("API abuse risk:"))
                .size(14)
                .font(BOLD)
                .color(theme.text),
            text(tr(API_RISK))
                .size(14)
                .color(theme.secondary)
                .width(Length::Fill),
        ]
        .spacing(6)
        .into(),
        backcord_iced_kit::dialog::buttons(vec![
            action(theme, tr("Cancel"), Kind::Ghost, Some(cancel.clone())).into(),
            action(
                theme,
                tr("Enable Stalking"),
                Kind::Primary,
                Some(message(Event::Confirm(true))),
            )
            .into(),
        ]),
    ];
    let width = (look.window.width - 48.0).min(backcord_iced_kit::dialog::CONFIRM_WIDTH);
    Some(look.framed(parts, width, cancel))
}

/// Stalk or Unstalk in a person's menu, while Stalking is on with its
/// menu item, as Stalker's user context item.
pub fn person_rows(app: &App, user: &str) -> Vec<MenuRow> {
    let prefs = &app.layout.prefs;
    let me = app.client.state().discord_user.as_deref();
    if !on(prefs)
        || !switched(prefs, Switch::StalkContext)
        || user.is_empty()
        || !user.bytes().all(|byte| byte.is_ascii_digit())
        || me == Some(user)
    {
        return Vec::new();
    }
    let stalked = targets(prefs).iter().any(|target| target == user);
    let label = if stalked { tr("Unstalk") } else { tr("Stalk") };
    let icon = if stalked { Icon::EyeOff } else { Icon::Eye };
    vec![MenuRow::new(MenuAct::Stalk, label, icon).key(user)]
}

/// Stalk or Unstalk chosen, for the user its row's key names: they join
/// the targets, or leave them.
pub fn menu_act(app: &mut App, user: &str, focus: Task<Message>) -> Task<Message> {
    let mut targets = targets(&app.layout.prefs);
    match targets.iter().position(|target| target == user) {
        Some(at) => {
            targets.remove(at);
        }
        None => targets.push(user.to_owned()),
    }
    let written = targets.join(",");
    crate::layout::store(app.client.root(), "stalking_targets", &written);
    app.layout.prefs.stalking_targets = Some(written);
    super::apply(&app.layout.prefs);
    focus
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use iced::futures::StreamExt;

    use super::*;

    fn entry(user: usize, day: usize, at: usize, details: String) -> Entry {
        Entry {
            timestamp: format!(
                "2025-12-{day:02}T{:02}:{:02}:00.000Z",
                at / 60 % 24,
                at % 60
            ),
            user_id: user.to_string(),
            username: format!("Gus {user}"),
            action: "status_change".into(),
            details,
            channel_name: None,
            guild_name: at.is_multiple_of(2).then(|| "Ferry Fans".into()),
            metadata: Default::default(),
        }
    }

    /// Writes `entries` as `user`'s log of `day` under `folder`, a plain one,
    /// which reads without a key.
    fn write(folder: &Path, user: usize, day: usize, entries: &[Entry]) {
        let target = folder.join(format!("@gus_{user}"));
        std::fs::create_dir_all(&target).expect("the target's folder");
        let file = target.join(format!("stalker-log-2025-12-{day:02}.json"));
        std::fs::write(file, serde_json::to_vec(entries).expect("JSON")).expect("a log");
    }

    /// What the read asked for answers: its number and the entries.
    fn answer(task: Task<Message>) -> (u64, Option<Arc<Vec<Entry>>>) {
        let mut actions = iced_runtime::task::into_stream(task).expect("a read");
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime");
        runtime
            .block_on(async {
                while let Some(action) = actions.next().await {
                    if let iced_runtime::Action::Output(Message::Settings(SettingsEvent::Backy(
                        super::super::Event::Stalking(Event::Read(ask, entries)),
                    ))) = action
                    {
                        return Some((ask, entries));
                    }
                }
                None
            })
            .expect("an answer")
    }

    fn details(stalking: &Stalking) -> Vec<&str> {
        let found = stalking.found();
        found.map(|entry| entry.details.as_str()).collect()
    }

    /// The logs shown stay while they're read again, and only the last ask's
    /// answer, for the account linked now, takes their place.
    #[test]
    fn the_logs_shown_stay_until_the_last_read_of_this_account_comes() {
        let ann = tempfile::tempdir().expect("a folder");
        let bob = tempfile::tempdir().expect("a folder");
        let of = |folder: &tempfile::TempDir| Some(folder.path().to_owned());
        write(ann.path(), 6, 1, &[entry(6, 1, 1, "one".into())]);
        write(bob.path(), 7, 1, &[entry(7, 1, 1, "bob's".into())]);
        let mut stalking = Stalking::default();
        let first = stalking.read_from(of(&ann));
        assert!(!stalking.known, "nothing says there are none yet");
        let (ask, entries) = answer(first);
        assert!(stalking.take(ask, entries, Some(ann.path())));
        assert!(stalking.known);
        assert_eq!(details(&stalking), ["one"]);
        // One more is written: the old list stays while it's read, twice.
        let both = [entry(6, 1, 1, "one".into()), entry(6, 1, 2, "two".into())];
        let older = stalking.read_from(of(&ann));
        let (older, before) = answer(older);
        write(ann.path(), 6, 1, &both);
        let newer = stalking.read_from(of(&ann));
        assert!(stalking.known);
        assert_eq!(details(&stalking), ["one"]);
        assert!(
            !stalking.take(older, before, Some(ann.path())),
            "an older ask"
        );
        assert!(stalking.asked.is_some(), "the newer is still to come");
        let (ask, entries) = answer(newer);
        assert!(stalking.take(ask, entries.clone(), Some(ann.path())));
        assert_eq!(details(&stalking), ["two", "one"]);
        assert!(!stalking.take(ask, entries, Some(ann.path())), "taken once");
        // One that couldn't be read leaves what's there.
        let _failed = stalking.read_from(of(&ann));
        let ask = stalking.asked.expect("asked");
        assert!(stalking.take(ask, None, Some(ann.path())));
        assert_eq!(details(&stalking), ["two", "one"]);
        // Switched to Bob while Ann's are read: hers are let go, and neither
        // they nor what showed is Bob's.
        let (ask, entries) = answer(stalking.read_from(of(&ann)));
        assert!(!stalking.take(ask, entries.clone(), Some(bob.path())));
        let bobs = stalking.read_from(of(&bob));
        assert!(details(&stalking).is_empty() && !stalking.known);
        assert!(!stalking.take(ask, entries, Some(bob.path())));
        let (ask, entries) = answer(bobs);
        assert!(stalking.take(ask, entries, Some(bob.path())));
        assert_eq!(details(&stalking), ["bob's"]);
        // Nobody linked: none, and nothing is asked.
        let none = stalking.read_from(None);
        assert!(iced_runtime::task::into_stream(none).is_none());
        assert!(details(&stalking).is_empty() && stalking.known);
    }

    /// The search follows the query and the logs, as one at each view did.
    #[test]
    fn the_search_kept_finds_what_one_at_each_view_did() {
        let entries = |count: usize| -> Arc<Vec<Entry>> {
            let each = |at| entry(at % 3, 1, at, format!("now online {at}"));
            Arc::new((0..count).map(each).collect())
        };
        let mut stalking = Stalking::default();
        for count in [300, 40] {
            let _read = stalking.read_from(Some("ann".into()));
            let ask = stalking.asked.expect("asked");
            assert!(stalking.take(ask, Some(entries(count)), Some(Path::new("ann"))));
            for query in ["", " GUS 2 ", "online 3", "ferry", "1", "none"] {
                stalking.query = query.to_owned();
                stalking.search();
                let words = query.trim().to_lowercase();
                let all = stalking.entries.iter();
                let anew: Vec<&Entry> = all.filter(|entry| entry.matches(&words)).collect();
                assert_eq!(stalking.found().collect::<Vec<_>>(), anew, "{query:?}");
            }
            // The last query still holds for the logs read next.
            assert!(stalking.found.is_empty());
        }
    }

    /// The newest 2,000 entries of ten people over thirty days read, as the
    /// window's thread did, and what it does now; and the search at a view.
    #[test]
    #[ignore = "measures what Stalking's page costs; run it by name with --ignored --nocapture"]
    fn stalking_page_cost() {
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
        let folder = tempfile::tempdir().expect("a folder");
        for user in 0..10 {
            for day in 1..=30 {
                let each = |at: usize| entry(user, day, at * 60, format!("now online {at}"));
                let entries: Vec<Entry> = (0..8).map(each).collect();
                write(folder.path(), user, day, &entries);
            }
        }
        let read = median(&mut || drop(stalking::logs_in(folder.path())));
        let mut page = Stalking::default();
        let asked = median(&mut || drop(page.read_from(Some(folder.path().to_owned()))));
        page.query = "nothing says this".to_owned();
        page.entries = Arc::new(stalking::logs_in(folder.path()));
        let count = page.entries.len();
        let taken = median(&mut || page.search());
        let shown = median(&mut || {
            std::hint::black_box(page.found().count());
        });
        eprintln!("Stalking's page, {count} entries, on the window's thread (median):");
        eprintln!("  the logs read again: {read:?} before, {asked:?} to ask now");
        eprintln!("  a view's search: {taken:?} before, {shown:?} now");
    }
}
