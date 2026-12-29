//! What the developer tools of `settings/pages/developer_tools_page.rs` do: Bot
//! Manager starts, stops and watches the person's bots (`backcord_core::
//! bot_manager`), starting those set to start with BACKCORD; Developer Portal
//! asks Discord for the account's applications and teams and changes them
//! on the developer portal's own routes (`backcord_discord::developer_portal_paths`).

use std::{
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};

use backcord_core::{
    application::{Action as CoreAction, AppState},
    bot_manager::{self, Notice, Spec},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{Subscription, Task};
use serde_json::{Value, json};

use crate::app::{App, Message};
use crate::layout::Prefs;
use crate::settings::developer_tools_page::{self as plugins, DeveloperTools};

/// What their dialogs say, for the moment only.
pub const BOT_SAID: &str = "~bot_said";
pub const DEV_SAID: &str = "~dev_said";
/// "on" while the form holds a new token of Developer Portal's, which goes
/// along to the bot picked.
const BOT_HANDED: &str = "~bot_handed";
/// The token's entry in a bot's environment.
const TOKEN_ENTRY: &str = "DISCORD_TOKEN=";

/// Developer Portal's reads in `AppState::developer_tools_dev`, and its last change.
pub const APPS: &str = "apps";
pub const TEAMS: &str = "teams";
pub const ACT: &str = "act";

/// The read of a team's members.
pub fn members_key(team: &str) -> String {
    format!("members:{team}")
}

/// Bot Manager's log files, in the data folder.
const LOG_FOLDER: &str = "bot-logs";

#[derive(Clone, Debug)]
pub enum Event {
    /// Words to the clipboard.
    Copy(String),
    /// The bots' watch, and Developer Portal's wait for an answer.
    Tick,
    BotStart(String),
    BotStop(String),
    BotRestart(String),
    /// A bot's settings into the form, or the form emptied.
    BotEdit(Option<String>),
    /// The form kept as a new bot, or over the one edited.
    BotSave,
    BotRemove(String),
    /// A bot's output shown; empty, none.
    BotLogs(String),
    BotClearLogs(String),
    DevRefresh,
    /// An application or a team opened, or closed.
    DevApp(Option<String>),
    DevTeam(Option<String>),
    /// A new application, the account's or a team's.
    DevCreateApp(Option<String>),
    DevSaveApp(String),
    DevSaveBot(String),
    DevCreateBot(String),
    DevResetToken(String),
    DevCopyToken,
    DevTokenToBot,
    DevForgetToken,
    /// An application moved to a team.
    DevTransfer(String, String),
    DevDeleteApp(String),
    DevCreateTeam,
    DevRenameTeam(String),
    DevDeleteTeam(String),
    DevInvite(String),
    /// A member of a team given a role.
    DevRole(String, String, String),
    DevRemoveMember(String, String),
}

/// A change asked of Discord, waiting for its answer.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Act {
    CreateApp,
    SaveApp,
    SaveBot,
    /// A new bot or a new token, for this application.
    Token(String),
    Transfer,
    DeleteApp,
    CreateTeam,
    RenameTeam,
    DeleteTeam,
    Invite,
    Member,
}

/// Developer Portal's moment: the change waiting, the danger asked to be
/// confirmed by a second click, and a bot's new token, which is kept in
/// memory only and never written anywhere.
#[derive(Default)]
struct Portal {
    waiting: Option<Act>,
    confirm: Option<String>,
    token: Option<(String, String)>,
}

static PORTAL: Mutex<Portal> = Mutex::new(Portal {
    waiting: None,
    confirm: None,
    token: None,
});

fn portal() -> MutexGuard<'static, Portal> {
    PORTAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Whether a change waits for Discord's answer.
pub fn waiting() -> bool {
    portal().waiting.is_some()
}

/// Whether this danger was asked once and waits for its second click.
pub fn confirming(what: &str) -> bool {
    portal().confirm.as_deref() == Some(what)
}

/// The new token of this application's bot, while it's kept.
pub fn token_for(app: &str) -> Option<String> {
    portal()
        .token
        .as_ref()
        .filter(|(id, _)| id == app)
        .map(|(_, token)| token.clone())
}

/// A read of Developer Portal: none if never asked, `Some(None)` on its way.
pub fn answer<'s>(state: &'s AppState, key: &str) -> Option<&'s Option<Result<Value, String>>> {
    state.developer_tools_dev.get(key)
}

fn on(prefs: &Prefs, plugin: DeveloperTools) -> bool {
    plugins::is_on(prefs, plugin)
}

fn say(prefs: &mut Prefs, key: &str, words: String) {
    prefs.mr5_text.insert(key.to_owned(), words);
}

fn text(prefs: &Prefs, key: &str) -> String {
    plugins::text_of(prefs, key).trim().to_owned()
}

/// As the window opens: the log folder set, and the bots that start with
/// BACKCORD started. Not in a chat window, nor in the preview.
pub fn start(root: &std::path::Path, prefs: &Prefs, preview: bool) {
    if crate::chatwin::is_child() || preview {
        return;
    }
    let mut manager = bot_manager::manager();
    manager.set_folder(Some(root.join(LOG_FOLDER)));
    if !on(prefs, DeveloperTools::BotManager) {
        return;
    }
    for spec in bot_manager::specs(plugins::text_of(prefs, plugins::BOTS)) {
        if spec.autostart
            && let Err(error) = manager.start(&spec)
        {
            tracing::warn!(%error, "Bot Manager: a bot didn't start with BACKCORD");
        }
    }
}

/// A switch turned: off, Bot Manager's bots stop.
pub fn switched(plugin: DeveloperTools, on: bool) {
    match plugin {
        DeveloperTools::BotManager if !on => bot_manager::stop_all(),
        DeveloperTools::BotManager | DeveloperTools::DevPortal => {}
    }
}

/// The bots' watch while one runs or waits to start again, or while Bot
/// Manager's dialog shows; Developer Portal's while it waits.
pub fn subscriptions(app: &App) -> Vec<Subscription<Message>> {
    let prefs = &app.layout.prefs;
    let dialog = app
        .win
        .settings
        .get()
        .and_then(|settings| settings.system_tools_extra());
    let bots = on(prefs, DeveloperTools::BotManager) && !crate::chatwin::is_child();
    let shown = bots
        && app.window_shows()
        && dialog
            == Some(crate::settings::Extra::DeveloperTools(
                DeveloperTools::BotManager,
            ));
    let portal = on(prefs, DeveloperTools::DevPortal) && waiting();
    let every = iced::time::every(Duration::from_secs(1));
    if shown || portal {
        vec![every.map(|_| Message::DeveloperTools(Event::Tick))]
    } else if bots && bot_manager::manager().busy() {
        // Nothing shows them: the window wakes only for one that ended or
        // is to start again.
        vec![every.filter_map(|_| {
            bot_manager::manager()
                .needs_poll(Instant::now())
                .then_some(Message::DeveloperTools(Event::Tick))
        })]
    } else {
        Vec::new()
    }
}

/// The bots as kept.
fn bots(prefs: &Prefs) -> Vec<Spec> {
    bot_manager::specs(plugins::text_of(prefs, plugins::BOTS))
}

fn find(prefs: &Prefs, name: &str) -> Option<Spec> {
    bots(prefs).into_iter().find(|bot| bot.name == name)
}

/// A notice of the bots' watch, as the window says it.
pub fn notice_words(notice: &Notice) -> String {
    match notice {
        Notice::Crashed {
            name,
            code,
            again_in,
        } => {
            let code = code.map_or_else(|| tr("a signal").to_owned(), |code| code.to_string());
            match again_in {
                Some(wait) => t(format!(
                    "Bot {name} crashed ({code}); it starts again in {} s.",
                    wait.as_secs()
                )),
                None => t(format!("Bot {name} crashed ({code}).")),
            }
        }
        Notice::GaveUp { name } => t(format!(
            "Bot {name} crashed too often and isn't started again."
        )),
        Notice::Failed { name, error } => {
            t(format!("Bot {name} couldn't start again: {}", t(error)))
        }
    }
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Copy(words) => iced::clipboard::write(words),
        Event::Tick => tick(app),
        Event::DevRefresh => {
            refresh(app);
            app.sync()
        }
        Event::DevCopyToken => {
            let token = portal().token.clone();
            match token {
                Some((_, token)) if on(&app.layout.prefs, DeveloperTools::DevPortal) => {
                    crate::copy_secret(token)
                }
                _ => Task::none(),
            }
        }
        event @ (Event::BotStart(_)
        | Event::BotStop(_)
        | Event::BotRestart(_)
        | Event::BotEdit(_)
        | Event::BotSave
        | Event::BotRemove(_)
        | Event::BotLogs(_)
        | Event::BotClearLogs(_)) => {
            if on(&app.layout.prefs, DeveloperTools::BotManager) && !crate::chatwin::is_child() {
                bot_event(app, event);
            }
            app.sync()
        }
        event => {
            if on(&app.layout.prefs, DeveloperTools::DevPortal) {
                dev_event(app, event);
            }
            app.sync()
        }
    }
}

/// Watches the bots, telling their crashes, and takes Developer Portal's
/// answer.
fn tick(app: &mut App) -> Task<Message> {
    let notices = bot_manager::manager().poll(Instant::now());
    for notice in &notices {
        tracing::info!(?notice, "Bot Manager");
        app.client
            .dispatch(CoreAction::Notice(notice_words(notice)));
    }
    settle(app);
    app.sync()
}

fn bot_event(app: &mut App, event: Event) {
    let prefs = &mut app.layout.prefs;
    match event {
        event @ (Event::BotStart(_) | Event::BotRestart(_)) => {
            let (Event::BotStart(name) | Event::BotRestart(name)) = &event else {
                return;
            };
            let name = name.clone();
            let restart = matches!(event, Event::BotRestart(_));
            let Some(spec) = find(prefs, &name) else {
                return;
            };
            let started = if restart {
                bot_manager::manager().restart(&spec)
            } else {
                bot_manager::manager().start(&spec)
            };
            let said = match started {
                Ok(_) => String::new(),
                Err(error) => t(format!("{name}: {}", t(error))),
            };
            say(prefs, BOT_SAID, said);
            say(prefs, plugins::BOT_LOGS, name);
        }
        Event::BotStop(name) => bot_manager::manager().stop(&name),
        Event::BotEdit(Some(name)) => {
            let Some(spec) = find(prefs, &name) else {
                return;
            };
            // A new token handed over is for the bot picked: its old one
            // works no more.
            let handed = (plugins::text_of(prefs, BOT_HANDED) == "on")
                .then(|| token_in(plugins::text_of(prefs, plugins::BOT_ENV)))
                .flatten();
            let env = match handed {
                Some(token) => with_token(&spec.env, token),
                None => spec.env,
            };
            say(prefs, plugins::BOT_EDITING, spec.name.clone());
            say(prefs, plugins::BOT_NAME, spec.name);
            say(prefs, plugins::BOT_COMMAND, spec.command);
            say(prefs, plugins::BOT_FOLDER, spec.folder);
            say(prefs, plugins::BOT_ENV, env);
            let flag = |on: bool| if on { "on".to_owned() } else { String::new() };
            say(prefs, plugins::BOT_AUTOSTART, flag(spec.autostart));
            say(prefs, plugins::BOT_RESTART, flag(spec.restart));
            say(prefs, BOT_SAID, String::new());
        }
        Event::BotEdit(None) => clear_form(prefs),
        Event::BotSave => save_bot(app),
        Event::BotRemove(name) => {
            bot_manager::manager().forget(&name);
            let kept: Vec<Spec> = bots(prefs)
                .into_iter()
                .filter(|bot| bot.name != name)
                .collect();
            say(prefs, plugins::BOTS, bot_manager::kept(&kept));
            if plugins::text_of(prefs, plugins::BOT_EDITING) == name {
                clear_form(prefs);
            }
            plugins::keep_text(app.client.root(), &app.layout.prefs);
        }
        Event::BotLogs(name) => say(prefs, plugins::BOT_LOGS, name),
        Event::BotClearLogs(name) => bot_manager::manager().clear_lines(&name),
        _ => {}
    }
}

/// The entries of a bot's environment as written.
fn entries(env: &str) -> impl Iterator<Item = &str> {
    env.split(['\n', ';'])
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
}

/// The token in a bot's environment.
fn token_in(env: &str) -> Option<&str> {
    entries(env).find_map(|entry| entry.strip_prefix(TOKEN_ENTRY))
}

/// A bot's environment with `token` in place of the one it had.
fn with_token(env: &str, token: &str) -> String {
    let token = [TOKEN_ENTRY, token].concat();
    entries(env)
        .filter(|entry| !entry.starts_with(TOKEN_ENTRY))
        .chain([token.as_str()])
        .collect::<Vec<_>>()
        .join("; ")
}

fn clear_form(prefs: &mut Prefs) {
    for key in [
        plugins::BOT_EDITING,
        plugins::BOT_NAME,
        plugins::BOT_COMMAND,
        plugins::BOT_FOLDER,
        plugins::BOT_ENV,
        plugins::BOT_AUTOSTART,
        plugins::BOT_RESTART,
        BOT_HANDED,
        BOT_SAID,
    ] {
        prefs.mr5_text.remove(key);
    }
}

/// The form kept: a new bot, or the one edited changed (and, renamed, the
/// old one ended).
fn save_bot(app: &mut App) {
    let prefs = &mut app.layout.prefs;
    let there = prefs.mr5_text.get_mut(plugins::BOTS);
    if !crate::layout::reads(app.client.root(), plugins::BOTS, there) {
        say(prefs, BOT_SAID, tr(crate::layout::SEALED).to_owned());
        return;
    }
    let editing = plugins::text_of(prefs, plugins::BOT_EDITING).to_owned();
    let spec = Spec {
        name: text(prefs, plugins::BOT_NAME),
        command: text(prefs, plugins::BOT_COMMAND),
        folder: text(prefs, plugins::BOT_FOLDER),
        env: plugins::text_of(prefs, plugins::BOT_ENV).to_owned(),
        autostart: plugins::text_of(prefs, plugins::BOT_AUTOSTART) == "on",
        restart: plugins::text_of(prefs, plugins::BOT_RESTART) == "on",
    };
    let mut kept = bots(prefs);
    let others: Vec<Spec> = kept
        .iter()
        .filter(|bot| bot.name != editing)
        .cloned()
        .collect();
    if let Err(error) = bot_manager::check(&spec, &others) {
        say(prefs, BOT_SAID, t(error));
        return;
    }
    match kept
        .iter_mut()
        .find(|bot| bot.name == editing && !editing.is_empty())
    {
        Some(bot) => {
            if bot.name != spec.name {
                bot_manager::manager().forget(&bot.name);
            } else {
                bot_manager::manager().edited(&spec);
            }
            spec.clone_into(bot);
        }
        None => kept.push(spec),
    }
    say(prefs, plugins::BOTS, bot_manager::kept(&kept));
    clear_form(prefs);
    plugins::keep_text(app.client.root(), &app.layout.prefs);
}

/// Asks Discord for one of Developer Portal's reads or changes.
fn ask(app: &mut App, key: &str, method: &str, path: String, body: Option<Value>) {
    app.client.dispatch(CoreAction::DeveloperToolsDev {
        key: key.to_owned(),
        method: method.to_owned(),
        path,
        body,
    });
}

/// The applications and teams asked for again, and the open team's members.
fn refresh(app: &mut App) {
    if !on(&app.layout.prefs, DeveloperTools::DevPortal) {
        return;
    }
    ask(
        app,
        APPS,
        "GET",
        "/applications?with_team_applications=true".to_owned(),
        None,
    );
    ask(app, TEAMS, "GET", "/teams".to_owned(), None);
    let team = text(&app.layout.prefs, plugins::DEV_TEAM);
    if !team.is_empty() {
        ask(
            app,
            &members_key(&team),
            "GET",
            format!("/teams/{team}/members"),
            None,
        );
    }
}

/// A change asked of Discord; its answer comes in [`settle`]. One at a time:
/// another asked for while one waits would be told that one's answer, and a
/// new token would be lost. One whose answer can't come any more (the
/// account changed) holds nothing back.
fn act(app: &mut App, act: Act, method: &str, path: String, body: Option<Value>) {
    let asked = app.client.state().developer_tools_dev.contains_key(ACT);
    {
        let mut portal = portal();
        if portal.waiting.is_some() && asked {
            return;
        }
        portal.waiting = Some(act);
        portal.confirm = None;
    }
    say(&mut app.layout.prefs, DEV_SAID, String::new());
    ask(app, ACT, method, path, body);
}

/// Whether a danger is confirmed: the first click asks for a second.
fn confirmed(what: String) -> bool {
    let mut portal = portal();
    if portal.confirm.as_deref() == Some(what.as_str()) {
        portal.confirm = None;
        true
    } else {
        portal.confirm = Some(what);
        false
    }
}

/// An application as Developer Portal's list has it.
fn listed_app(state: &AppState, id: &str) -> Option<Value> {
    match answer(state, APPS) {
        Some(Some(Ok(apps))) => apps
            .as_array()?
            .iter()
            .find(|app| app["id"].as_str() == Some(id))
            .cloned(),
        _ => None,
    }
}

fn team_name(state: &AppState, id: &str) -> Option<String> {
    match answer(state, TEAMS) {
        Some(Some(Ok(teams))) => teams
            .as_array()?
            .iter()
            .find(|team| team["id"].as_str() == Some(id))
            .and_then(|team| team["name"].as_str())
            .map(str::to_owned),
        _ => None,
    }
}

#[allow(clippy::too_many_lines, reason = "one arm for each button, each short")]
fn dev_event(app: &mut App, event: Event) {
    match event {
        Event::DevApp(id) => {
            let found = id
                .as_deref()
                .and_then(|id| listed_app(app.client.state(), id));
            let prefs = &mut app.layout.prefs;
            say(prefs, plugins::DEV_APP, id.unwrap_or_default());
            let field = |app: &Option<Value>, pointer: &str| {
                app.as_ref()
                    .and_then(|app| app.pointer(pointer))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned()
            };
            say(prefs, plugins::APP_NAME, field(&found, "/name"));
            say(
                prefs,
                plugins::APP_DESCRIPTION,
                field(&found, "/description"),
            );
            say(prefs, plugins::BOT_USERNAME, field(&found, "/bot/username"));
            portal().confirm = None;
        }
        Event::DevTeam(id) => {
            let name = id
                .as_deref()
                .and_then(|id| team_name(app.client.state(), id))
                .unwrap_or_default();
            say(&mut app.layout.prefs, plugins::TEAM_NAME, name);
            say(
                &mut app.layout.prefs,
                plugins::DEV_TEAM,
                id.clone().unwrap_or_default(),
            );
            portal().confirm = None;
            if let Some(team) = id {
                ask(
                    app,
                    &members_key(&team),
                    "GET",
                    format!("/teams/{team}/members"),
                    None,
                );
            }
        }
        Event::DevCreateApp(team) => {
            let name = text(&app.layout.prefs, plugins::APP_NEW);
            if name.is_empty() {
                return;
            }
            let mut body = json!({ "name": name });
            if let Some(team) = team {
                body["team_id"] = json!(team);
            }
            act(
                app,
                Act::CreateApp,
                "POST",
                "/applications".to_owned(),
                Some(body),
            );
        }
        Event::DevSaveApp(id) => {
            let prefs = &app.layout.prefs;
            let name = text(prefs, plugins::APP_NAME);
            if name.is_empty() {
                say(
                    &mut app.layout.prefs,
                    DEV_SAID,
                    tr("An application needs a name.").to_owned(),
                );
                return;
            }
            let body = json!({
                "name": name,
                "description": text(prefs, plugins::APP_DESCRIPTION),
            });
            act(
                app,
                Act::SaveApp,
                "PATCH",
                format!("/applications/{id}"),
                Some(body),
            );
        }
        Event::DevSaveBot(id) => {
            let username = text(&app.layout.prefs, plugins::BOT_USERNAME);
            if !(2..=32).contains(&username.chars().count()) {
                say(
                    &mut app.layout.prefs,
                    DEV_SAID,
                    tr("A bot's username has 2 to 32 characters.").to_owned(),
                );
                return;
            }
            act(
                app,
                Act::SaveBot,
                "PATCH",
                format!("/applications/{id}/bot"),
                Some(json!({ "username": username })),
            );
        }
        Event::DevCreateBot(id) => act(
            app,
            Act::Token(id.clone()),
            "POST",
            format!("/applications/{id}/bot"),
            None,
        ),
        Event::DevResetToken(id) => {
            if confirmed(format!("reset:{id}")) {
                act(
                    app,
                    Act::Token(id.clone()),
                    "POST",
                    format!("/applications/{id}/bot/reset"),
                    None,
                );
            }
        }
        Event::DevTokenToBot => {
            let Some((_, token)) = portal().token.clone() else {
                return;
            };
            let prefs = &mut app.layout.prefs;
            let env = with_token(plugins::text_of(prefs, plugins::BOT_ENV), &token);
            say(prefs, plugins::BOT_ENV, env);
            say(prefs, BOT_HANDED, "on".to_owned());
            say(
                prefs,
                DEV_SAID,
                tr("The token is in Bot Manager's form as DISCORD_TOKEN: open Bot Manager to pick or add the bot and save it.").to_owned(),
            );
        }
        Event::DevForgetToken => portal().token = None,
        Event::DevTransfer(id, team) => {
            if confirmed(format!("transfer:{id}:{team}")) {
                act(
                    app,
                    Act::Transfer,
                    "POST",
                    format!("/applications/{id}/transfer"),
                    Some(json!({ "team_id": team })),
                );
            }
        }
        Event::DevDeleteApp(id) => {
            if confirmed(format!("delete-app:{id}")) {
                act(
                    app,
                    Act::DeleteApp,
                    "POST",
                    format!("/applications/{id}/delete"),
                    None,
                );
            }
        }
        Event::DevCreateTeam => {
            let name = text(&app.layout.prefs, plugins::TEAM_NEW);
            if !name.is_empty() {
                act(
                    app,
                    Act::CreateTeam,
                    "POST",
                    "/teams".to_owned(),
                    Some(json!({ "name": name })),
                );
            }
        }
        Event::DevRenameTeam(id) => {
            let name = text(&app.layout.prefs, plugins::TEAM_NAME);
            if !name.is_empty() {
                act(
                    app,
                    Act::RenameTeam,
                    "PATCH",
                    format!("/teams/{id}"),
                    Some(json!({ "name": name })),
                );
            }
        }
        Event::DevDeleteTeam(id) => {
            if confirmed(format!("delete-team:{id}")) {
                act(
                    app,
                    Act::DeleteTeam,
                    "POST",
                    format!("/teams/{id}/delete"),
                    None,
                );
            }
        }
        Event::DevInvite(team) => {
            let typed = text(&app.layout.prefs, plugins::INVITE_USER);
            let role = match plugins::text_of(&app.layout.prefs, plugins::INVITE_ROLE) {
                "" => "developer".to_owned(),
                role => role.to_owned(),
            };
            let Some(body) = invite_body(&typed, &role) else {
                return;
            };
            act(
                app,
                Act::Invite,
                "POST",
                format!("/teams/{team}/members"),
                Some(body),
            );
        }
        Event::DevRole(team, user, role) => act(
            app,
            Act::Member,
            "PATCH",
            format!("/teams/{team}/members/{user}"),
            Some(json!({ "role": role })),
        ),
        Event::DevRemoveMember(team, user) => act(
            app,
            Act::Member,
            "DELETE",
            format!("/teams/{team}/members/{user}"),
            None,
        ),
        _ => {}
    }
}

/// The body that invites `typed` (`name`, or `name#1234` for an account
/// not yet moved to unique names) with `role`.
pub fn invite_body(typed: &str, role: &str) -> Option<Value> {
    let typed = typed.trim().trim_start_matches('@');
    let (name, discriminator) = match typed.rsplit_once('#') {
        Some((name, tag)) if tag.len() == 4 && tag.bytes().all(|b| b.is_ascii_digit()) => {
            (name, Some(tag))
        }
        _ => (typed, None),
    };
    if name.is_empty() || !plugins::ROLES.contains(&role) {
        return None;
    }
    Some(json!({ "username": name, "discriminator": discriminator, "role": role }))
}

/// Takes Discord's answer to the change waiting, if it came: what it says,
/// the token kept in memory, and the lists asked for again.
fn settle(app: &mut App) {
    let Some(waited) = portal().waiting.clone() else {
        return;
    };
    let Some(Some(answer)) = answer(app.client.state(), ACT).cloned() else {
        return;
    };
    // The answer, which may hold a token, doesn't stay in the core's state.
    app.client
        .dispatch(CoreAction::DeveloperToolsDevForget(ACT.to_owned()));
    portal().waiting = None;
    let said = match answer {
        Err(error) => t(format!("Discord refused it: {error}")),
        Ok(body) => {
            let prefs = &mut app.layout.prefs;
            match waited {
                Act::Token(id) => match body["token"].as_str() {
                    Some(token) => {
                        portal().token = Some((id, token.to_owned()));
                        tr("Here is the bot's new token.").to_owned()
                    }
                    None => tr("Done.").to_owned(),
                },
                Act::CreateApp => {
                    say(prefs, plugins::APP_NEW, String::new());
                    if let Some(id) = body["id"].as_str() {
                        say(prefs, plugins::DEV_APP, id.to_owned());
                        say(
                            prefs,
                            plugins::APP_NAME,
                            body["name"].as_str().unwrap_or_default().to_owned(),
                        );
                        say(prefs, plugins::APP_DESCRIPTION, String::new());
                    }
                    tr("Application created.").to_owned()
                }
                Act::DeleteApp => {
                    say(prefs, plugins::DEV_APP, String::new());
                    tr("Application deleted.").to_owned()
                }
                Act::CreateTeam => {
                    say(prefs, plugins::TEAM_NEW, String::new());
                    if let Some(id) = body["id"].as_str() {
                        say(prefs, plugins::DEV_TEAM, id.to_owned());
                        say(
                            prefs,
                            plugins::TEAM_NAME,
                            body["name"].as_str().unwrap_or_default().to_owned(),
                        );
                    }
                    tr("Team created.").to_owned()
                }
                Act::DeleteTeam => {
                    say(prefs, plugins::DEV_TEAM, String::new());
                    tr("Team deleted.").to_owned()
                }
                Act::Invite => {
                    say(prefs, plugins::INVITE_USER, String::new());
                    tr("Invited: they join once they accept from their email.").to_owned()
                }
                Act::SaveApp | Act::SaveBot | Act::Transfer | Act::RenameTeam | Act::Member => {
                    tr("Saved.").to_owned()
                }
            }
        }
    };
    say(&mut app.layout.prefs, DEV_SAID, said);
    refresh(app);
}
