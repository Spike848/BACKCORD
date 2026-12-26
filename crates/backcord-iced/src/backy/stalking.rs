//! Stalking's page (`backcord_core::stalking`), a port of a client mod's
//! Stalker plug-in (credits in THIRD_PARTY.md), laid out as Backy's other
//! pages: its hero and tags; the monitoring warning; Stalker's settings,
//! each with its own words and default, Open Stalking Folder and Export
//! Logs, which saves the logs, sealed on disk, as plain JSON where the
//! person chooses; the targets, written as user ids apart by commas or chosen from a person's
//! menu (Stalk and Unstalk); and the log viewer, its entries searched.
//! Turning it on the first time asks first, with the same warning.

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
};

/// The most log entries the viewer shows.
pub const SHOWN: usize = 200;
/// How often waiting notices are told, while someone is stalked.
const EVERY: std::time::Duration = std::time::Duration::from_secs(1);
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
    entries: Vec<Entry>,
    /// The logs' version they were read at; none before they were.
    version: Option<u64>,
    pub query: String,
    /// The first turning on waits for the warning's answer.
    pub asking: bool,
}

impl Stalking {
    /// Reads the logs again.
    pub fn read(&mut self) {
        self.version = Some(stalking::version());
        self.entries = stalking::logs();
    }

    /// Reads the logs again if one was written.
    pub fn fresh(&mut self) {
        if self.version != Some(stalking::version()) {
            self.read();
        }
    }

    /// The entries the search finds, the newest first.
    pub fn found(&self) -> Vec<&Entry> {
        let words = self.query.trim().to_lowercase();
        self.entries
            .iter()
            .filter(|entry| entry.matches(&words))
            .collect()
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
        Event::Query(query) => stalking.query = query,
        Event::OpenFolder => {
            if let Some(folder) = stalking::folder() {
                crate::browser::open_folder(&folder);
            }
        }
        Event::Export => return export(),
        Event::Exported(words) => exported(words, cx),
    }
    stalking.fresh();
    Task::none()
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
pub fn tick(stalking: &mut Stalking) {
    stalking.fresh();
}

/// Tells the notices waiting, while Stalking is on and stalks someone. It
/// looks each second, and builds the window again only when there are any.
pub fn subscription(app: &App) -> Option<iced::Subscription<Message>> {
    let prefs = &app.layout.prefs;
    (on(prefs) && !targets(prefs).is_empty()).then(|| {
        iced::time::every(EVERY)
            .filter_map(|_| stalking::notices_waiting().then_some(Message::StalkingTick))
    })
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
    vec![
        kit::hero(
            cx.look,
            tr("Stalking"),
            tr("Presence alerts"),
            tr(
                "Notifies you whenever a person you choose does something: comes online, changes status, starts an activity, joins or leaves voice. It only hears what Discord already sends BACKCORD and asks it for nothing; its logs stay on this computer.",
            ),
            vec![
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
                kit::chip(
                    theme,
                    t(format!("{} entries", stalking.entries.len())),
                    true,
                ),
            ],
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

/// The log viewer: its count, the search, and a card each entry found.
fn log<'a>(stalking: &'a Stalking, logging: bool, cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let twelve_hour = cx.layout.prefs.twelve_hour_clock;
    let found = stalking.found();
    let mut body = column![
        kit::head(
            theme,
            tr("Stalking log"),
            tr("What was logged, the newest first, from the files in the Stalking folder."),
            Some(kit::chip(
                theme,
                t(format!("{} entries", stalking.entries.len())),
                false
            )),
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
    if found.is_empty() {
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
    for entry in found.iter().take(SHOWN) {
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
