//! Developer tools in Plugins: Bot Manager runs the person's own bots as
//! local programs, and Developer Portal manages their applications, bots
//! and teams of Discord's developer portal (`developer_tools.rs` does their work). Each
//! is off unless turned on. Their switches and settings are kept in
//! `layout.json` as `mr5_on` and `mr5_text`, by key; what's only for the
//! moment (a key starting with `~`) isn't kept.

use std::time::{Duration, Instant};

use backcord_core::bot_manager::{self, Status};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Element, Length,
    widget::{column, row, text},
};
use serde_json::Value;

use super::extras::{Card, Extra, PluginGroup};
use super::{Pref, pref};
use crate::controls::{Kind, action};
use crate::settings::Page;
use crate::{
    app::Message,
    ctx::Cx,
    developer_tools::{self, Event},
    form::{self, switch},
    layout::Prefs,
};

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeveloperTools {
    BotManager,
    DevPortal,
}

impl DeveloperTools {
    pub const ALL: [DeveloperTools; 2] = [DeveloperTools::BotManager, DeveloperTools::DevPortal];

    /// Its key in `mr5_on`.
    pub fn key(self) -> &'static str {
        match self {
            DeveloperTools::BotManager => "bot_manager",
            DeveloperTools::DevPortal => "dev_portal",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            DeveloperTools::BotManager => "Bot Manager",
            DeveloperTools::DevPortal => "Developer Portal",
        }
    }

    /// What it does.
    pub fn about(self) -> &'static str {
        match self {
            DeveloperTools::BotManager => {
                "Runs your own bots on this PC from BACKCORD: each with its command, working folder and environment, started by hand or with BACKCORD, started again when it crashes, with its output kept in a log."
            }
            DeveloperTools::DevPortal => {
                "Manages your applications, their bots and your teams as Discord's developer portal does: create, rename, move and delete applications, rename a bot or reset its token, and create teams and invite members."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        PluginGroup::Tools
    }
}

/// Whether `plugin` is on.
pub fn is_on(prefs: &Prefs, plugin: DeveloperTools) -> bool {
    prefs.mr5_on.get(plugin.key()).copied().unwrap_or(false)
}

/// A setting as written.
pub fn text_of<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs.mr5_text.get(key).map_or("", String::as_str)
}

/// Bot Manager's bots, kept (`bot_manager::kept`).
pub const BOTS: &str = "bots";
/// Bot Manager's form: the bot being edited (empty: a new one), and its
/// fields as typed.
pub const BOT_EDITING: &str = "~bot_editing";
pub const BOT_NAME: &str = "~bot_name";
pub const BOT_COMMAND: &str = "~bot_command";
pub const BOT_FOLDER: &str = "~bot_folder";
pub const BOT_ENV: &str = "~bot_env";
pub const BOT_AUTOSTART: &str = "~bot_autostart";
pub const BOT_RESTART: &str = "~bot_restart";
/// The bot whose output shows.
pub const BOT_LOGS: &str = "~bot_logs";
/// Developer Portal: the application and team open, and the fields.
pub const DEV_APP: &str = "~dev_app";
pub const DEV_TEAM: &str = "~dev_team";
pub const APP_NEW: &str = "~app_new";
pub const APP_NAME: &str = "~app_name";
pub const APP_DESCRIPTION: &str = "~app_description";
pub const BOT_USERNAME: &str = "~bot_username";
pub const TEAM_NEW: &str = "~team_new";
pub const TEAM_NAME: &str = "~team_name";
pub const INVITE_USER: &str = "~invite_user";
pub const INVITE_ROLE: &str = "~invite_role";

/// A setting changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(DeveloperTools, bool),
    Text(&'static str, String),
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::On(plugin, on) => {
            prefs.mr5_on.insert(plugin.key().to_owned(), on);
            cx.keep("mr5_on", &cx.layout.prefs.mr5_on);
            developer_tools::switched(plugin, on);
        }
        Setting::Text(key, written) => {
            prefs.mr5_text.insert(key.to_owned(), written);
            if !key.starts_with('~') {
                keep_text(cx.client.root(), &cx.layout.prefs);
            }
        }
    }
}

/// Keeps `mr5_text` but what's only for the moment.
pub fn keep_text(root: &std::path::Path, prefs: &Prefs) {
    let kept: std::collections::BTreeMap<&String, &String> = prefs
        .mr5_text
        .iter()
        .filter(|(key, _)| !key.starts_with('~'))
        .collect();
    crate::layout::store(root, "mr5_text", kept);
}

/// A field of a dialog: its key in `mr5_text`, what it shows empty.
fn field<'a>(
    theme: &crate::theme::Theme,
    prefs: &'a Prefs,
    key: &'static str,
    example: &'a str,
) -> iced::widget::TextInput<'a, Message> {
    form::field(theme, key, example, text_of(prefs, key))
        .on_input(move |typed| pref(Pref::DeveloperTools(Setting::Text(key, typed))))
}

/// A switch of a dialog kept as "on" or empty in `mr5_text`.
fn flag(prefs: &Prefs, key: &'static str) -> (bool, Message) {
    let on = text_of(prefs, key) == "on";
    (
        on,
        pref(Pref::DeveloperTools(Setting::Text(
            key,
            if on { String::new() } else { "on".into() },
        ))),
    )
}

/// A span of time, short: `12 s`, `3 min`, `2 h 5 min`.
pub fn span(duration: Duration) -> String {
    let seconds = duration.as_secs();
    match seconds {
        0..60 => t(format!("{seconds} s")),
        60..3600 => t(format!("{} min", seconds / 60)),
        _ => t(format!("{} h {} min", seconds / 3600, seconds % 3600 / 60)),
    }
}

/// A bot's state as its row says it.
pub fn status_words(view: &bot_manager::View) -> String {
    let mut words = match &view.status {
        Status::Stopped => tr("Stopped").to_owned(),
        Status::Running { pid } => match view.up {
            Some(up) => t(format!("Running for {} (process {pid})", span(up))),
            None => t(format!("Running (process {pid})")),
        },
        Status::Stopping { .. } => tr("Stopping…").to_owned(),
        Status::Exited => tr("Ended by itself").to_owned(),
        Status::Crashed { code } => match code {
            Some(code) => t(format!("Crashed with code {code}")),
            None => tr("Crashed").to_owned(),
        },
        Status::GaveUp { .. } => tr("Crashed too often; not started again").to_owned(),
        Status::Failed(error) => t(format!("Couldn't start: {}", t(error))),
    };
    if let Some(again) = view.again_in {
        words.push_str(" · ");
        words.push_str(&t(format!("starts again in {}", span(again))));
    }
    if view.restarts > 0 {
        words.push_str(" · ");
        words.push_str(&t(format!("started again {} times", view.restarts)));
    }
    words
}

/// A team member's role as the portal names it.
pub fn role_name(role: &str) -> &'static str {
    match role {
        "owner" => "Owner",
        "admin" => "Admin",
        "developer" => "Developer",
        "read_only" => "Read-only",
        _ => "Member",
    }
}

/// The roles a member can be invited with, in the portal's order.
pub const ROLES: [&str; 3] = ["admin", "developer", "read_only"];

/// The role after `role`, as Change Role turns it.
pub fn next_role(role: &str) -> &'static str {
    match role {
        "admin" => "developer",
        "developer" => "read_only",
        _ => "admin",
    }
}

/// A Discord answer's list, or nothing.
fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

/// An object's field as text.
fn words<'v>(value: &'v Value, key: &str) -> &'v str {
    value[key].as_str().unwrap_or_default()
}

impl<'a> Page<'a> {
    /// Their cards.
    pub(super) fn developer_tools_cards(self) -> Vec<Option<Card<'a>>> {
        let prefs = &self.cx.layout.prefs;
        DeveloperTools::ALL
            .iter()
            .map(|plugin| {
                let on = is_on(prefs, *plugin);
                self.plugin(
                    tr(plugin.name()),
                    tr(plugin.about()),
                    on,
                    Pref::DeveloperTools(Setting::On(*plugin, !on)),
                    Some(Extra::DeveloperTools(*plugin)),
                )
            })
            .collect()
    }

    /// One's settings, as its dialog shows them.
    pub(super) fn developer_tools_extra(
        self,
        plugin: DeveloperTools,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let on = is_on(&self.cx.layout.prefs, plugin);
        let mut options: Vec<Element<'a, Message>> = Vec::new();
        if !on {
            options.push(form::note(theme, tr("Turn it on to use this.")));
        }
        match plugin {
            DeveloperTools::BotManager => self.bot_manager(on, &mut options),
            DeveloperTools::DevPortal => self.developer_tools_portal(on, &mut options),
        }
        (tr(plugin.name()), tr(plugin.about()), options)
    }

    fn developer_tools_small(self, words: String) -> Element<'a, Message> {
        text(words)
            .size(13)
            .color(self.cx.look.theme.secondary)
            .into()
    }

    /// Bot Manager's dialog: the bots with their state and buttons, the
    /// form to add or edit one, and the output of the one picked.
    #[allow(
        clippy::too_many_lines,
        reason = "one dialog: the list, the form and the output"
    )]
    fn bot_manager(self, on: bool, options: &mut Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let bots = bot_manager::specs(text_of(prefs, BOTS));
        let now = Instant::now();
        let manager = bot_manager::manager();
        let act = |label: &'static str, kind: Kind, event: Event| {
            action(
                theme,
                tr(label),
                kind,
                on.then_some(Message::DeveloperTools(event)),
            )
        };
        options.push(form::heading(theme, tr("BOTS")));
        if bots.is_empty() {
            options.push(self.developer_tools_small(tr("No bots yet.").to_owned()));
        }
        for bot in &bots {
            let view = manager.view(&bot.name, now);
            let running = manager.running(&bot.name);
            let name = bot.name.clone();
            let mut buttons = row![].spacing(6);
            buttons = if running {
                buttons.push(act("Stop", Kind::Plain, Event::BotStop(name.clone())))
            } else {
                buttons.push(act("Start", Kind::Primary, Event::BotStart(name.clone())))
            };
            buttons = buttons
                .push(act("Restart", Kind::Plain, Event::BotRestart(name.clone())))
                .push(act("Output", Kind::Plain, Event::BotLogs(name.clone())))
                .push(act("Edit", Kind::Ghost, Event::BotEdit(Some(name.clone()))))
                .push(act("Remove", Kind::Danger, Event::BotRemove(name.clone())));
            let mut about = bot.command.clone();
            if bot.autostart {
                about.push_str(" · ");
                about.push_str(tr("with BACKCORD"));
            }
            if bot.restart {
                about.push_str(" · ");
                about.push_str(tr("restarts on crashes"));
            }
            options.push(
                column![
                    row![
                        text(bot.name.clone()).size(15).width(Length::Fill),
                        text(status_words(&view)).size(13).color(if running {
                            theme.text
                        } else {
                            theme.secondary
                        }),
                    ]
                    .spacing(10),
                    self.developer_tools_small(about),
                    buttons,
                ]
                .spacing(4)
                .into(),
            );
        }
        let editing = text_of(prefs, BOT_EDITING);
        options.push(form::heading(
            theme,
            if editing.is_empty() {
                tr("ADD A BOT")
            } else {
                tr("EDIT THE BOT")
            },
        ));
        options.push(field(theme, prefs, BOT_NAME, tr("Name, such as Music Bot")).into());
        options.push(
            field(
                theme,
                prefs,
                BOT_COMMAND,
                tr("Command, such as node index.js or python bot.py"),
            )
            .into(),
        );
        options.push(
            field(
                theme,
                prefs,
                BOT_FOLDER,
                tr("Working folder (empty: BACKCORD's)"),
            )
            .into(),
        );
        options.push(
            field(
                theme,
                prefs,
                BOT_ENV,
                tr("Environment: KEY=VALUE; KEY2=VALUE2"),
            )
            .secure(true)
            .into(),
        );
        for (label, key) in [
            ("Start with BACKCORD", BOT_AUTOSTART),
            ("Start again when it crashes", BOT_RESTART),
        ] {
            let (lit, flip) = flag(prefs, key);
            options.push(switch(tr(label), lit, Some(flip)).view(self.cx.look));
        }
        let said = text_of(prefs, developer_tools::BOT_SAID);
        if !said.is_empty() {
            options.push(self.developer_tools_small(said.to_owned()));
        }
        let mut buttons = row![act(
            if editing.is_empty() { "Add" } else { "Save" },
            Kind::Primary,
            Event::BotSave,
        )]
        .spacing(6);
        if !editing.is_empty() {
            buttons = buttons.push(act("Cancel", Kind::Plain, Event::BotEdit(None)));
        }
        options.push(buttons.into());
        let shown = text_of(prefs, BOT_LOGS);
        if !shown.is_empty() && bots.iter().any(|bot| bot.name == shown) {
            options.push(form::heading(theme, t(format!("OUTPUT OF {shown}"))));
            let lines = manager.lines(shown, 40);
            if lines.is_empty() {
                options.push(self.developer_tools_small(tr("Nothing printed yet.").to_owned()));
            }
            options.push(
                column(lines.iter().map(|line| {
                    text(line.clone())
                        .size(12)
                        .font(iced::Font::MONOSPACE)
                        .into()
                }))
                .spacing(1)
                .into(),
            );
            options.push(
                row![
                    act(
                        "Copy",
                        Kind::Plain,
                        Event::Copy(manager.lines(shown, bot_manager::KEPT_LINES).join("\n")),
                    ),
                    act("Clear", Kind::Plain, Event::BotClearLogs(shown.to_owned())),
                    act("Hide", Kind::Ghost, Event::BotLogs(String::new())),
                ]
                .spacing(6)
                .into(),
            );
            if let Some(path) = manager.log_file(shown) {
                options.push(self.developer_tools_small(t(format!(
                    "Every line is also kept in {}",
                    path.display()
                ))));
            }
        }
        options.push(form::note(
            theme,
            tr("Each bot runs through the system's shell (cmd on Windows, sh elsewhere), so a command can be anything you'd type in a terminal. Stop ends the bot and what it started; every bot stops when BACKCORD closes or this is turned off. A bot that crashes 6 times in 2 minutes isn't started again. The environment is handed only to the bot's own program, but it's kept in BACKCORD's settings file on this PC, encrypted with a key from the system's credential store, where there is one."),
        ));
    }

    /// Developer Portal's dialog: the applications, the one open, a new
    /// one; the teams, the one open with its members, a new one.
    #[allow(
        clippy::too_many_lines,
        reason = "one dialog: the applications and the teams"
    )]
    fn developer_tools_portal(self, on: bool, options: &mut Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let state = self.cx.state;
        let act = |label: std::borrow::Cow<'a, str>, kind: Kind, event: Event| {
            action(
                theme,
                label,
                kind,
                on.then_some(Message::DeveloperTools(event)),
            )
        };
        if state.preview || state.discord_user.is_none() {
            options.push(form::note(
                theme,
                tr("Link a Discord account to manage its applications and teams."),
            ));
            return;
        }
        let waiting = developer_tools::waiting();
        options.push(
            row![
                act(tr("Refresh").into(), Kind::Plain, Event::DevRefresh),
                text(if waiting {
                    tr("Waiting for Discord…")
                } else {
                    ""
                })
                .size(13)
                .color(theme.secondary),
            ]
            .spacing(10)
            .align_y(iced::Alignment::Center)
            .into(),
        );
        let said = text_of(prefs, developer_tools::DEV_SAID);
        if !said.is_empty() {
            options.push(self.developer_tools_small(said.to_owned()));
        }
        let teams = developer_tools::answer(state, developer_tools::TEAMS);
        let team_list: &[Value] = match teams {
            Some(Some(Ok(teams))) => list(teams),
            _ => &[],
        };

        // Applications.
        options.push(form::heading(theme, tr("APPLICATIONS")));
        let apps = match developer_tools::answer(state, developer_tools::APPS) {
            None => {
                options
                    .push(self.developer_tools_small(tr("Press Refresh to load them.").to_owned()));
                &[][..]
            }
            Some(None) => {
                options.push(self.developer_tools_small(tr("Loading…").to_owned()));
                &[][..]
            }
            Some(Some(Err(error))) => {
                options
                    .push(self.developer_tools_small(t(format!("Discord didn't answer: {error}"))));
                &[][..]
            }
            Some(Some(Ok(apps))) => {
                if list(apps).is_empty() {
                    options.push(
                        self.developer_tools_small(tr("You have no applications yet.").to_owned()),
                    );
                }
                list(apps)
            }
        };
        let open_app = text_of(prefs, DEV_APP);
        for app in apps {
            let id = words(app, "id");
            let owner = match app["team"]["name"].as_str() {
                Some(team) => t(format!("Team {team}")),
                None => tr("Yours").to_owned(),
            };
            options.push(
                row![
                    text(words(app, "name").to_owned())
                        .size(15)
                        .width(Length::Fill),
                    text(owner).size(13).color(theme.secondary),
                    act(
                        if id == open_app {
                            tr("Close")
                        } else {
                            tr("Open")
                        }
                        .into(),
                        Kind::Plain,
                        Event::DevApp((id != open_app).then(|| id.to_owned())),
                    ),
                ]
                .spacing(10)
                .align_y(iced::Alignment::Center)
                .into(),
            );
        }
        if let Some(app) = apps.iter().find(|app| words(app, "id") == open_app) {
            let id = open_app.to_owned();
            options.push(form::heading(
                theme,
                t(format!("APPLICATION {}", words(app, "name"))),
            ));
            options.push(self.developer_tools_small(t(format!("Application ID {id}"))));
            options.push(field(theme, prefs, APP_NAME, tr("Name")).into());
            options.push(field(theme, prefs, APP_DESCRIPTION, tr("Description")).into());
            options.push(
                act(
                    tr("Save").into(),
                    Kind::Primary,
                    Event::DevSaveApp(id.clone()),
                )
                .into(),
            );
            options.push(form::heading(theme, tr("BOT")));
            match app["bot"]["username"].as_str() {
                Some(bot) => {
                    options.push(self.developer_tools_small(t(format!("Bot {bot}"))));
                    options.push(field(theme, prefs, BOT_USERNAME, tr("Bot's username")).into());
                    let confirming = developer_tools::confirming(&format!("reset:{id}"));
                    options.push(
                        row![
                            act(
                                tr("Rename the Bot").into(),
                                Kind::Plain,
                                Event::DevSaveBot(id.clone()),
                            ),
                            act(
                                if confirming {
                                    tr("Click again to reset")
                                } else {
                                    tr("Reset Token")
                                }
                                .into(),
                                Kind::Danger,
                                Event::DevResetToken(id.clone()),
                            ),
                        ]
                        .spacing(6)
                        .into(),
                    );
                }
                None => {
                    options.push(self.developer_tools_small(tr("It has no bot.").to_owned()));
                    options.push(
                        act(
                            tr("Add a Bot").into(),
                            Kind::Plain,
                            Event::DevCreateBot(id.clone()),
                        )
                        .into(),
                    );
                }
            }
            if let Some(token) = developer_tools::token_for(&id) {
                let shown: String = token.chars().take(8).collect();
                options.push(self.developer_tools_small(t(format!(
                    "New token: {shown}… It's shown only now and isn't kept; the old one no longer works."
                ))));
                options.push(
                    row![
                        act(tr("Copy").into(), Kind::Primary, Event::DevCopyToken),
                        act(
                            tr("Use in Bot Manager").into(),
                            Kind::Plain,
                            Event::DevTokenToBot,
                        ),
                        act(tr("Forget").into(), Kind::Ghost, Event::DevForgetToken),
                    ]
                    .spacing(6)
                    .into(),
                );
            }
            let current_team = app["team"]["id"].as_str().unwrap_or_default();
            let moves: Vec<&Value> = team_list
                .iter()
                .filter(|team| words(team, "id") != current_team)
                .collect();
            if !moves.is_empty() {
                options.push(form::heading(theme, tr("MOVE TO A TEAM")));
                options.push(
                    row(moves.into_iter().map(|team| {
                        let team_id = words(team, "id").to_owned();
                        let confirming =
                            developer_tools::confirming(&format!("transfer:{id}:{team_id}"));
                        act(
                            if confirming {
                                t(format!("Click again to move to {}", words(team, "name")))
                            } else {
                                words(team, "name").to_owned()
                            }
                            .into(),
                            Kind::Plain,
                            Event::DevTransfer(id.clone(), team_id),
                        )
                        .into()
                    }))
                    .spacing(6)
                    .wrap()
                    .into(),
                );
            }
            let confirming = developer_tools::confirming(&format!("delete-app:{id}"));
            options.push(
                act(
                    if confirming {
                        tr("Click again to delete it for good")
                    } else {
                        tr("Delete the Application")
                    }
                    .into(),
                    Kind::Danger,
                    Event::DevDeleteApp(id),
                )
                .into(),
            );
        }
        options.push(form::heading(theme, tr("NEW APPLICATION")));
        options.push(field(theme, prefs, APP_NEW, tr("Name of the new application")).into());
        let named = !text_of(prefs, APP_NEW).trim().is_empty();
        let mut creates = row![action(
            theme,
            tr("Create"),
            Kind::Primary,
            (on && named).then_some(Message::DeveloperTools(Event::DevCreateApp(None))),
        )]
        .spacing(6);
        for team in team_list {
            creates = creates.push(action(
                theme,
                t(format!("Create in {}", words(team, "name"))),
                Kind::Plain,
                (on && named).then(|| {
                    Message::DeveloperTools(Event::DevCreateApp(Some(words(team, "id").to_owned())))
                }),
            ));
        }
        options.push(creates.wrap().into());

        // Teams.
        options.push(form::heading(theme, tr("TEAMS")));
        match teams {
            None | Some(None) => {}
            Some(Some(Err(error))) => {
                options
                    .push(self.developer_tools_small(t(format!("Discord didn't answer: {error}"))));
            }
            Some(Some(Ok(_))) if team_list.is_empty() => {
                options.push(self.developer_tools_small(tr("You're in no team.").to_owned()));
            }
            Some(Some(Ok(_))) => {}
        }
        let open_team = text_of(prefs, DEV_TEAM);
        for team in team_list {
            let id = words(team, "id");
            options.push(
                row![
                    text(words(team, "name").to_owned())
                        .size(15)
                        .width(Length::Fill),
                    act(
                        if id == open_team {
                            tr("Close")
                        } else {
                            tr("Open")
                        }
                        .into(),
                        Kind::Plain,
                        Event::DevTeam((id != open_team).then(|| id.to_owned())),
                    ),
                ]
                .spacing(10)
                .align_y(iced::Alignment::Center)
                .into(),
            );
        }
        if let Some(team) = team_list.iter().find(|team| words(team, "id") == open_team) {
            let id = open_team.to_owned();
            options.push(form::heading(
                theme,
                t(format!("TEAM {}", words(team, "name"))),
            ));
            options.push(self.developer_tools_small(t(format!("Team ID {id}"))));
            options.push(
                row![
                    field(theme, prefs, TEAM_NAME, tr("Name")).width(Length::Fill),
                    act(
                        tr("Rename").into(),
                        Kind::Plain,
                        Event::DevRenameTeam(id.clone())
                    ),
                ]
                .spacing(6)
                .align_y(iced::Alignment::Center)
                .into(),
            );
            options.push(form::heading(theme, tr("MEMBERS")));
            let owner = words(team, "owner_user_id");
            match developer_tools::answer(state, &developer_tools::members_key(&id)) {
                None | Some(None) => {
                    options.push(self.developer_tools_small(tr("Loading…").to_owned()));
                }
                Some(Some(Err(error))) => {
                    options.push(
                        self.developer_tools_small(t(format!("Discord didn't answer: {error}"))),
                    );
                }
                Some(Some(Ok(members))) => {
                    for member in list(members) {
                        let user = &member["user"];
                        let user_id = words(user, "id").to_owned();
                        let name = user["global_name"]
                            .as_str()
                            .or_else(|| user["username"].as_str())
                            .unwrap_or_default();
                        let role = if user_id == owner {
                            "owner"
                        } else {
                            words(member, "role")
                        };
                        let mut about = tr(role_name(role)).to_owned();
                        if member["membership_state"].as_u64() == Some(1) {
                            about.push_str(" · ");
                            about.push_str(tr("invited"));
                        }
                        let mut line = row![
                            text(name.to_owned()).size(14).width(Length::Fill),
                            text(about).size(13).color(theme.secondary),
                        ]
                        .spacing(8)
                        .align_y(iced::Alignment::Center);
                        if role != "owner" {
                            line = line
                                .push(act(
                                    t(format!("Make {}", tr(role_name(next_role(role))))).into(),
                                    Kind::Plain,
                                    Event::DevRole(
                                        id.clone(),
                                        user_id.clone(),
                                        next_role(role).to_owned(),
                                    ),
                                ))
                                .push(act(
                                    tr("Remove").into(),
                                    Kind::Danger,
                                    Event::DevRemoveMember(id.clone(), user_id),
                                ));
                        }
                        options.push(line.into());
                    }
                }
            }
            options.push(form::heading(theme, tr("INVITE")));
            options.push(
                field(
                    theme,
                    prefs,
                    INVITE_USER,
                    tr("Username of a friend, such as wumpus"),
                )
                .into(),
            );
            let chosen = match text_of(prefs, INVITE_ROLE) {
                "" => "developer",
                role => role,
            };
            let mut roles = row![].spacing(6);
            for role in ROLES {
                roles = roles.push(action(
                    theme,
                    tr(role_name(role)),
                    if role == chosen {
                        Kind::Primary
                    } else {
                        Kind::Plain
                    },
                    Some(pref(Pref::DeveloperTools(Setting::Text(
                        INVITE_ROLE,
                        role.to_owned(),
                    )))),
                ));
            }
            options.push(roles.into());
            options.push(
                action(
                    theme,
                    tr("Invite"),
                    Kind::Primary,
                    (on && !text_of(prefs, INVITE_USER).trim().is_empty())
                        .then(|| Message::DeveloperTools(Event::DevInvite(id.clone()))),
                )
                .into(),
            );
            let confirming = developer_tools::confirming(&format!("delete-team:{id}"));
            options.push(
                act(
                    if confirming {
                        tr("Click again to delete it for good")
                    } else {
                        tr("Delete the Team")
                    }
                    .into(),
                    Kind::Danger,
                    Event::DevDeleteTeam(id),
                )
                .into(),
            );
        }
        options.push(form::heading(theme, tr("NEW TEAM")));
        options.push(
            row![
                field(theme, prefs, TEAM_NEW, tr("Name of the new team")).width(Length::Fill),
                action(
                    theme,
                    tr("Create"),
                    Kind::Primary,
                    (on && !text_of(prefs, TEAM_NEW).trim().is_empty())
                        .then_some(Message::DeveloperTools(Event::DevCreateTeam)),
                ),
            ]
            .spacing(6)
            .align_y(iced::Alignment::Center)
            .into(),
        );
        options.push(form::note(
            theme,
            tr("Everything here goes to Discord only, through the developer portal's own requests, with your account. Discord may ask for two-factor authentication first, as the portal does. A bot's new token is shown once and kept only in memory: copy it, or hand it to a bot of Bot Manager as DISCORD_TOKEN. Inviting someone to a team needs them to be your friend."),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_one_starts_off_with_a_key_of_its_own() {
        let mut prefs = Prefs::default();
        let mut keys: Vec<&str> = DeveloperTools::ALL
            .iter()
            .map(|plugin| plugin.key())
            .collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), DeveloperTools::ALL.len());
        for plugin in DeveloperTools::ALL {
            assert!(!is_on(&prefs, plugin), "{plugin:?} starts off");
            prefs.mr5_on.insert(plugin.key().to_owned(), true);
            assert!(is_on(&prefs, plugin));
        }
    }

    #[test]
    fn spans_and_roles_read_as_the_portal_says_them() {
        assert_eq!(span(Duration::from_secs(12)), "12 s");
        assert_eq!(span(Duration::from_secs(185)), "3 min");
        assert_eq!(span(Duration::from_secs(7500)), "2 h 5 min");
        assert_eq!(next_role("admin"), "developer");
        assert_eq!(next_role("developer"), "read_only");
        assert_eq!(next_role("read_only"), "admin");
        assert_eq!(role_name("read_only"), "Read-only");
        let view = bot_manager::View {
            status: Status::Crashed { code: Some(2) },
            restarts: 3,
            up: None,
            again_in: Some(Duration::from_secs(4)),
        };
        assert_eq!(
            status_words(&view),
            "Crashed with code 2 · starts again in 4 s · started again 3 times"
        );
    }
}
