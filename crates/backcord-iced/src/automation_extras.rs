//! What the plugins of `settings/pages/automation_extras_page.rs` do in the window:
//! Custom Menu's rows, Share Setup's file and its import, Giveaway
//! Joiner's notices, Import from Other Mods' search, and Soften Messages'
//! start. Channel Bridge, Giveaway Joiner's entries and the rewriting
//! itself run on Discord's side (`service/automations.rs`), set by
//! [`configure`].

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use backcord_core::{
    application::Action,
    backcord_discord::service::automations::{self, Bridge, Giveaways, Llm, Rewrite, Target},
    chat::ChatMessage,
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{Subscription, Task};

use crate::app::{App, Message};
use crate::layout::Prefs;
use crate::menus::{MenuAct, MenuRow};
use crate::pictures::Icon;
use crate::settings::automation_extras_page::{self as plugins, AutomationExtras};

/// What Import from Other Mods last said, for its dialog: for the moment
/// only.
pub const MODS_SAID: &str = "~mods_said";
/// Share Setup's file, in the data folder.
pub const SHARE_FOLDER: &str = "mq9-share";
pub const SHARE_FILE: &str = "backcord-setup.json";

#[derive(Clone, Debug)]
pub enum Event {
    /// A giveaway was seen, or a rewrite went on.
    Tick,
    /// Share Setup: the file made, then staged.
    ShareHere,
    Shared(String, Result<PathBuf, String>),
    /// Import Shared Setup: a file's address, then it read.
    ImportShared(String),
    SharedRead(Result<Arc<crate::settings::backup::Restore>, String>),
    /// Import from Other Mods: look in the usual places, or in a file.
    ScanMods,
    PickModFile,
    Scanned(Vec<Found>),
    ModsApply(usize),
    ModsThemes(usize),
    /// Soften Messages in the open channel, and Stop.
    SoftenHere,
    SoftenStop,
}

/// Another mod's settings found: its name, the plugins it has on, and its
/// themes BACKCORD can take, each a name and the theme as BACKCORD's
/// import reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub name: String,
    pub enabled: usize,
    pub plugins: Vec<String>,
    /// BACKCORD's cards of the same names, as found when read.
    pub matched: Vec<String>,
    pub themes: Vec<(String, String)>,
}

/// What the file chosen held; none when the dialog was cancelled, which
/// leaves what was found before.
fn file_read(found: Option<Vec<Found>>) -> Message {
    found.map_or(Message::Nothing, |found| {
        Message::AutomationExtras(Event::Scanned(found))
    })
}

/// What Import from Other Mods found last, for its dialog.
static FOUND: Mutex<Vec<Found>> = Mutex::new(Vec::new());

pub fn found_mods() -> Vec<Found> {
    FOUND.lock().map(|found| found.clone()).unwrap_or_default()
}

fn on(prefs: &Prefs, plugin: AutomationExtras) -> bool {
    plugins::is_on(prefs, plugin)
}

fn text<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    plugins::text_of(prefs, key)
}

/// Discord ids written apart by anything that isn't a digit.
pub fn ids(written: &str) -> Vec<String> {
    written
        .split(|c: char| !c.is_ascii_digit())
        .filter(|id| id.len() >= 15)
        .map(str::to_owned)
        .collect()
}

/// Hands Discord's side Channel Bridge and Giveaway Joiner as `prefs` has
/// them.
pub fn configure(prefs: &Prefs) {
    // Off, Soften Messages stops what it's at.
    if !on(prefs, AutomationExtras::Soften) {
        automations::stop_rewrite();
    }
    let giveaways = on(prefs, AutomationExtras::GiveawayJoiner).then(|| Giveaways {
        join: text(prefs, plugins::GIVEAWAY_ONLY_TELL) != "on",
        servers: ids(text(prefs, plugins::GIVEAWAY_SERVERS)),
    });
    let bridges: Vec<Bridge> = if on(prefs, AutomationExtras::ChannelBridge) {
        plugins::BRIDGE_SOURCES
            .iter()
            .zip(plugins::BRIDGE_WEBHOOKS)
            .filter_map(|(sources, webhook)| {
                let webhook = text(prefs, webhook).trim();
                let sources = ids(text(prefs, sources));
                (!sources.is_empty()
                    && backcord_core::backcord_discord::webhook_send::valid_webhook(webhook))
                .then(|| Bridge {
                    sources,
                    webhook: webhook.to_owned(),
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    automations::configure(|config| {
        config.giveaways = giveaways;
        config.bridges = bridges;
    });
}

pub fn subscriptions(app: &App) -> Vec<Subscription<Message>> {
    let giveaways =
        on(&app.layout.prefs, AutomationExtras::GiveawayJoiner) && !crate::chatwin::is_child();
    let mut subscriptions = Vec::new();
    let rewrite = rewrite_count();
    if rewrite.0 {
        subscriptions.push(rewrite_ticks(rewrite));
    }
    if giveaways {
        // Giveaway Joiner: woken as one is seen, not each second.
        subscriptions.push(
            Subscription::run(giveaways_seen).map(|()| Message::AutomationExtras(Event::Tick)),
        );
    }
    subscriptions
}

/// How Soften Messages' rewriting goes: whether it does, the messages looked
/// at, edited and refused.
pub(crate) type Count = (bool, usize, usize, usize);

fn rewrite_count() -> Count {
    let progress = automations::rewrite_progress();
    (
        progress.running,
        progress.looked,
        progress.changed,
        progress.failed,
    )
}

/// The rewrite's count, looked at each second as it goes: the window, which
/// shows `shown`, is woken once it's something else.
pub(crate) fn rewrite_ticks(shown: Count) -> Subscription<Message> {
    iced::time::every(Duration::from_secs(1))
        .with(shown)
        .filter_map(|(shown, _)| {
            (rewrite_count() != shown).then_some(Message::AutomationExtras(Event::Tick))
        })
}

/// Each time Giveaway Joiner may have giveaways to tell of.
fn giveaways_seen() -> impl iced::futures::Stream<Item = ()> {
    iced::futures::stream::unfold((), |()| async {
        automations::seen_waiting().await;
        Some(((), ()))
    })
}

fn notice(app: &mut App, words: String) -> Task<Message> {
    app.client.dispatch(Action::Notice(words));
    app.sync()
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Tick => {
            let seen = automations::take_seen();
            if seen.is_empty() || !on(&app.layout.prefs, AutomationExtras::GiveawayJoiner) {
                // The rewrite's count shows in its dialog as it goes.
                return if automations::rewrite_progress().running {
                    app.sync()
                } else {
                    Task::none()
                };
            }
            let lines: Vec<String> = seen
                .iter()
                .map(|giveaway| {
                    if giveaway.joining {
                        t(format!("Giveaway entered: {}", giveaway.prize))
                    } else {
                        t(format!("Giveaway seen: {}", giveaway.prize))
                    }
                })
                .collect();
            notice(app, lines.join("\n"))
        }
        Event::ShareHere => {
            let Some(room) = app.client.state().selected.clone() else {
                return notice(app, tr("Open a conversation to attach it to.").to_owned());
            };
            let root = app.client.root().to_owned();
            let pictures = text(&app.layout.prefs, plugins::SHARE_PICTURES) == "on";
            Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || share_file(&root, pictures))
                        .await
                        .unwrap_or_else(|error| Err(error.to_string()))
                },
                move |made| Message::AutomationExtras(Event::Shared(room, made)),
            )
        }
        Event::Shared(room, Ok(path)) => {
            let here = app.client.state().selected.as_deref() == Some(room.as_str());
            app.client.dispatch(Action::StageIn {
                room,
                paths: vec![path],
            });
            // In another conversation, the core says where it waits.
            if !here {
                return app.sync();
            }
            notice(
                app,
                tr("Your setup is in the message box: send it.").to_owned(),
            )
        }
        Event::Shared(_, Err(error)) | Event::SharedRead(Err(error)) => notice(app, t(error)),
        Event::ImportShared(url) => {
            let root = app.client.root().to_owned();
            Task::perform(
                async move {
                    let mut bytes = backcord_core::backcord_discord::plugin_fetch::get(url).await?;
                    tokio::task::spawn_blocking(move || {
                        if let Ok(mut value) = serde_json::from_slice::<serde_json::Value>(&bytes)
                            && let Some(settings) = value.get_mut("settings")
                        {
                            without_paths(settings);
                            let mine = crate::settings::backup::export(&root)
                                .map_err(|error| error.to_string())?;
                            without_private(settings, mine.get("settings"));
                            bytes = value.to_string().into_bytes();
                        }
                        crate::settings::backup::read(&root, &bytes).map(Arc::new)
                    })
                    .await
                    .unwrap_or_else(|error| Err(error.to_string()))
                },
                |read| Message::AutomationExtras(Event::SharedRead(read)),
            )
        }
        Event::SharedRead(Ok(restore)) => {
            use crate::settings::{Event as Settings, Section, backup};
            let open = app.update(Message::Settings(Settings::Open(Section::Advanced)));
            let shown =
                app.settings_apply(Settings::Backup(backup::Event::Read(Some(Ok(restore)))));
            Task::batch([open, shown])
        }
        Event::ScanMods => Task::perform(
            async {
                tokio::task::spawn_blocking(scan_usual)
                    .await
                    .unwrap_or_default()
            },
            |found| Message::AutomationExtras(Event::Scanned(found)),
        ),
        Event::PickModFile => Task::perform(
            async {
                let file = crate::file_dialog::new()
                    .set_title(tr("Another mod's settings or theme"))
                    .add_filter("JSON, CSS", &["json", "css"])
                    .pick_file()
                    .await?;
                let path = file.path().to_owned();
                let found = tokio::task::spawn_blocking(move || read_file(&path))
                    .await
                    .ok()
                    .flatten();
                Some(found.into_iter().collect())
            },
            file_read,
        ),
        Event::Scanned(mut found) => {
            let switches: Vec<String> = crate::settings::plugin_switches(app.ctx())
                .into_iter()
                .map(|switch| switch.name)
                .collect();
            for mod_found in &mut found {
                mod_found.matched = matches(&mod_found.plugins, &switches)
                    .into_iter()
                    .map(|index| switches[index].clone())
                    .collect();
            }
            let said = if found.is_empty() {
                tr("No other mod's settings were found.").to_owned()
            } else {
                String::new()
            };
            app.layout.prefs.mq9_text.insert(MODS_SAID.to_owned(), said);
            if let Ok(mut kept) = FOUND.lock() {
                *kept = found;
            }
            app.sync()
        }
        Event::ModsApply(index) => {
            let Some(found) = found_mods().into_iter().nth(index) else {
                return Task::none();
            };
            let flips: Vec<crate::settings::Pref> = crate::settings::plugin_switches(app.ctx())
                .into_iter()
                .filter(|switch| !switch.on && found.matched.contains(&switch.name))
                .map(|switch| switch.flip)
                .collect();
            let count = flips.len();
            let mut tasks: Vec<Task<Message>> = flips
                .into_iter()
                .map(|flip| app.settings_apply(crate::settings::Event::Pref(flip)))
                .collect();
            tasks.push(notice(app, t(format!("Plugins turned on: {count}"))));
            Task::batch(tasks)
        }
        Event::ModsThemes(index) => {
            let Some(found) = found_mods().into_iter().nth(index) else {
                return Task::none();
            };
            let themes: Vec<serde_json::Value> = found
                .themes
                .iter()
                .filter_map(|(_, json)| serde_json::from_str(json).ok())
                .collect();
            let all = serde_json::Value::Array(themes).to_string();
            app.settings_apply(crate::settings::Event::Theme(
                crate::settings::appearance::Event::Imported(Some((
                    format!("{}.json", found.name),
                    all,
                ))),
            ))
        }
        Event::SoftenHere => {
            let state = app.client.state();
            let channel = state
                .selected
                .as_deref()
                .and_then(backcord_core::discord::parse_room)
                .map(|(_, channel)| channel.to_owned());
            let (Some(channel), Some(me)) = (channel, state.discord_user.clone()) else {
                return notice(app, tr("Open a Discord channel first.").to_owned());
            };
            let count = text(&app.layout.prefs, plugins::SOFTEN_COUNT)
                .trim()
                .parse()
                .unwrap_or(100);
            start_soften(app, channel, Target::Latest { me, count })
        }
        Event::SoftenStop => {
            automations::stop_rewrite();
            Task::none()
        }
    }
}

/// The model Soften Messages asks, if an address is set.
fn llm(prefs: &Prefs) -> Option<Llm> {
    let url = text(prefs, plugins::LLM_URL).trim();
    (!url.is_empty()).then(|| Llm {
        url: url.to_owned(),
        key: text(prefs, plugins::LLM_KEY).trim().to_owned(),
        model: text(prefs, plugins::LLM_MODEL).trim().to_owned(),
        prompt: text(prefs, plugins::LLM_PROMPT).trim().to_owned(),
    })
}

fn start_soften(app: &mut App, channel: String, target: Target) -> Task<Message> {
    let job = Rewrite {
        channel,
        target,
        keywords: Arc::new(|text: &str| backcord_core::text_replace::apply(text).into_owned()),
        llm: llm(&app.layout.prefs),
    };
    let said = if automations::start_rewrite(job) {
        tr("Softening your messages…")
    } else {
        tr("Soften Messages is already at work.")
    };
    notice(app, said.to_owned())
}

// Share Setup.

/// `value` without webhooks' addresses, which carry their token, at any
/// depth: a key naming one, or text holding one.
fn without_webhooks(value: &mut serde_json::Value) {
    use serde_json::Value;
    match value {
        Value::Object(keys) => {
            keys.retain(|key, value| {
                !key.to_ascii_lowercase().contains("webhook")
                    && !value
                        .as_str()
                        .is_some_and(|said| said.contains("/api/webhooks/"))
            });
            keys.values_mut().for_each(without_webhooks);
        }
        Value::Array(items) => {
            items.retain(|item| {
                !item
                    .as_str()
                    .is_some_and(|said| said.contains("/api/webhooks/"))
            });
            items.iter_mut().for_each(without_webhooks);
        }
        _ => {}
    }
}

/// Whether `said` names a place on a computer: a path from its root, or a
/// share on the network, on any line of it.
fn path_here(said: &str) -> bool {
    crate::settings::backup::names_a_place(said)
}

/// `value` without the paths in it, at any depth: one of this computer
/// names its person, and one in someone's setup could have Windows sign in
/// to their server.
fn without_paths(value: &mut serde_json::Value) {
    use serde_json::Value;
    match value {
        Value::Object(keys) => {
            keys.retain(|_, value| !value.as_str().is_some_and(path_here));
            keys.values_mut().for_each(without_paths);
        }
        Value::Array(items) => {
            items.retain(|item| !item.as_str().is_some_and(path_here));
            items.iter_mut().for_each(without_paths);
        }
        _ => {}
    }
}

/// What is the person's own and no one else's setup: notes, a calendar and
/// lists of people. Each by its map in the settings (empty: none) and key.
const PRIVATE: &[(&str, &str)] = &[
    ("", "notes_by_room"),
    ("", "ms1_text"),
    ("", "mt1_text"),
    ("tools_text", "calendar_events"),
    ("tools_text", "watch_people"),
    ("tools_text", "watch_servers"),
    ("", "stalking_targets"),
    ("", "client_blocked"),
    ("", "silenced_people"),
    ("", "notify_people"),
    ("", "solo_people"),
    ("", "ignored_callers"),
    ("", "status_alert_people"),
    ("", "voice_alert_people"),
    ("", "typing_alert_names"),
    ("", "auto_translate_people"),
    ("", "muted_people"),
    ("", "volumes"),
    ("", "pitches"),
    ("", "hidden_servers"),
    ("", "dm_folders"),
    ("", "friends_list"),
    ("", "learned_words"),
];

/// `settings` without [`PRIVATE`], or with this computer's own (`mine`) in
/// its place, so that a friend's setup leaves it as it is.
fn without_private(settings: &mut serde_json::Value, mine: Option<&serde_json::Value>) {
    let Some(top) = settings.as_object_mut() else {
        return;
    };
    for (map, key) in PRIVATE {
        let own = mine
            .and_then(|mine| {
                if map.is_empty() {
                    mine.get(key)
                } else {
                    mine.get(map)?.get(key)
                }
            })
            .cloned();
        let keys = if map.is_empty() {
            Some(&mut *top)
        } else if own.is_none() && !top.contains_key(*map) {
            None
        } else {
            top.entry(*map)
                .or_insert_with(|| serde_json::json!({}))
                .as_object_mut()
        };
        let Some(keys) = keys else {
            continue;
        };
        keys.remove(*key);
        if let Some(own) = own {
            keys.insert((*key).to_owned(), own);
        }
    }
}

/// The setup to share, as Settings Backup writes it, without webhooks, the
/// paths on this computer and, unless `pictures`, without the picture and sound files.
pub fn share_value(root: &Path, pictures: bool) -> std::io::Result<serde_json::Value> {
    let mut value = crate::settings::backup::export(root)?;
    if !pictures && let Some(keys) = value.as_object_mut() {
        keys.insert("pictures".into(), serde_json::json!({}));
        keys.insert("sounds".into(), serde_json::json!({}));
    }
    without_webhooks(&mut value);
    if let Some(settings) = value.get_mut("settings") {
        without_paths(settings);
        without_private(settings, None);
    }
    Ok(value)
}

fn share_file(root: &Path, pictures: bool) -> Result<PathBuf, String> {
    let folder = root.join(SHARE_FOLDER);
    std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    let path = folder.join(SHARE_FILE);
    let value = share_value(root, pictures).map_err(|error| error.to_string())?;
    let bytes = serde_json::to_vec_pretty(&value).map_err(|error| error.to_string())?;
    crate::small_tools::write_whole(&path, bytes).map_err(|error| error.to_string())?;
    Ok(path)
}

// Custom Menu, Import Shared Setup and Soften This Message in a
// message's menu.

const IMPORT: &str = "import:";
const SOFTEN: &str = "soften";
const ROW: &str = "row:";

fn row(key: String, label: impl Into<std::borrow::Cow<'static, str>>, icon: Icon) -> MenuRow {
    MenuRow {
        icon: Some(icon),
        ..MenuRow::plain(MenuAct::AutomationExtras, label).key(key)
    }
}

/// Their rows in `message`'s menu.
pub fn message_rows(app: &App, message: &ChatMessage) -> Vec<MenuRow> {
    let prefs = &app.layout.prefs;
    let mut rows = Vec::new();
    if message.notice.is_some() {
        return rows;
    }
    if on(prefs, AutomationExtras::CustomMenu) {
        for (index, label) in plugins::MENU_LABELS.iter().enumerate() {
            let label = text(prefs, label).trim();
            if !label.is_empty() && !text(prefs, plugins::MENU_ACTIONS[index]).trim().is_empty() {
                rows.push(row(format!("{ROW}{index}"), label.to_owned(), Icon::Pen));
            }
        }
    }
    if on(prefs, AutomationExtras::ShareSetup)
        && let Some(url) = message
            .attachments
            .iter()
            .filter(|file| file.name.to_ascii_lowercase().ends_with(".json"))
            .find_map(|file| file.url.as_deref())
    {
        rows.push(row(
            format!("{IMPORT}{url}"),
            tr("Import Shared Setup"),
            Icon::Download,
        ));
    }
    if on(prefs, AutomationExtras::Soften) && message.own && !message.body.trim().is_empty() {
        rows.push(row(
            SOFTEN.to_owned(),
            tr("Soften This Message"),
            Icon::SquarePen,
        ));
    }
    rows
}

/// What a message gives Custom Menu's {words}.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fill {
    pub content: String,
    pub author: String,
    pub author_id: String,
    pub message_id: String,
    pub channel_id: String,
    pub server_id: String,
    pub link: String,
}

impl Fill {
    fn of(app: &App, item: &str) -> Option<Self> {
        let state = app.client.state();
        let message = state.message(item)?;
        let link = state
            .message_link(item)
            .map(|(link, _)| link)
            .unwrap_or_default();
        // A Discord link: …/channels/server/channel/message.
        let mut parts = link.rsplit('/');
        let message_id = parts.next().unwrap_or_default().to_owned();
        let channel_id = parts.next().unwrap_or_default().to_owned();
        let server_id = parts.next().unwrap_or_default().to_owned();
        Some(Self {
            content: message.body.clone(),
            author: message.author.clone(),
            author_id: backcord_core::discord::sender_user(&message.sender)
                .unwrap_or_default()
                .to_owned(),
            message_id,
            channel_id,
            server_id,
            link,
        })
    }
}

/// What a Custom Menu row does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Does {
    Send(String),
    Reply(String),
    Write(String),
    Copy(String),
    Open(String),
}

/// `template` with `fill`'s words put in, each made fit for a web
/// address with `for_url`.
pub fn filled(template: &str, fill: &Fill, for_url: bool) -> String {
    let put = |text: &str| {
        if for_url {
            crate::browser::url_part(text)
        } else {
            text.to_owned()
        }
    };
    template
        .replace("{content}", &put(&fill.content))
        .replace("{author}", &put(&fill.author))
        .replace("{author_id}", &fill.author_id)
        .replace("{message_id}", &fill.message_id)
        .replace("{channel_id}", &fill.channel_id)
        .replace("{server_id}", &fill.server_id)
        .replace("{link}", &put(&fill.link))
}

/// What a row's action as written does, for `fill`.
pub fn does(written: &str, fill: &Fill) -> Does {
    let written = written.trim();
    let (kind, rest) = match written.split_once(':') {
        Some((kind, rest))
            if matches!(
                kind.trim().to_ascii_lowercase().as_str(),
                "send" | "reply" | "write" | "copy" | "open"
            ) =>
        {
            (kind.trim().to_ascii_lowercase(), rest.trim_start())
        }
        _ => ("write".to_owned(), written),
    };
    match kind.as_str() {
        "send" => Does::Send(filled(rest, fill, false)),
        "reply" => Does::Reply(filled(rest, fill, false)),
        "copy" => Does::Copy(filled(rest, fill, false)),
        "open" => Does::Open(filled(rest, fill, true)),
        _ => Does::Write(filled(rest, fill, false)),
    }
}

/// Sends `words` in the open conversation, as a reply to `item` with
/// one, keeping what the message box held.
pub(crate) fn send_now(app: &mut App, words: String, reply: Option<String>) {
    // A bot's command runs from the message box alone; anything else goes
    // beside it, taking neither its files nor its reply.
    if !words.trim_start().starts_with('/') {
        app.client
            .dispatch(Action::SendBeside { text: words, reply });
        return;
    }
    let kept = app.client.state().draft().to_owned();
    if let Some(item) = reply {
        app.client.dispatch(Action::Reply(item));
    }
    app.client.dispatch(Action::SetDraft(words));
    app.client.dispatch(Action::Send);
    // Nothing went while the channel's commands load: it stays there for
    // Enter, unless something was written, which comes back.
    let state = app.client.state();
    let room = state.selected.as_deref().unwrap_or_default();
    let waits = state.slash_query().is_some() && state.app_commands.loading(room);
    if waits {
        if kept.trim().is_empty() {
            return;
        }
        let why = tr("Loading commands…").to_owned();
        app.client.dispatch(Action::Notice(why));
    }
    app.client.dispatch(Action::SetDraft(kept));
}

/// A row of theirs was chosen, for the message `item`.
pub fn menu_act(
    app: &mut App,
    key: &str,
    item: Option<String>,
    focus: Task<Message>,
) -> Task<Message> {
    let Some(item) = item else {
        return focus;
    };
    if let Some(url) = key.strip_prefix(IMPORT) {
        return Task::batch([focus, update(app, Event::ImportShared(url.to_owned()))]);
    }
    if key == SOFTEN {
        let state = app.client.state();
        let Some(message) = state.message(&item) else {
            return focus;
        };
        let text = message.body.clone();
        let Some(fill) = Fill::of(app, &item) else {
            return focus;
        };
        if fill.channel_id.is_empty() {
            return focus;
        }
        let target = Target::One {
            message: fill.message_id.clone(),
            text,
        };
        return Task::batch([focus, start_soften(app, fill.channel_id, target)]);
    }
    let Some(index) = key
        .strip_prefix(ROW)
        .and_then(|index| index.parse::<usize>().ok())
        .filter(|index| *index < plugins::MENU_ROWS)
    else {
        return focus;
    };
    let Some(fill) = Fill::of(app, &item) else {
        return focus;
    };
    let written = text(&app.layout.prefs, plugins::MENU_ACTIONS[index]).to_owned();
    match does(&written, &fill) {
        Does::Send(words) => {
            send_now(app, words, None);
            Task::batch([focus, app.sync()])
        }
        Does::Reply(words) => {
            send_now(app, words, Some(item));
            Task::batch([focus, app.sync()])
        }
        Does::Write(words) => {
            crate::composer::insert(app, crate::composer::Writing::Draft, &words);
            Task::batch([focus, app.sync()])
        }
        Does::Copy(words) => Task::batch([focus, iced::clipboard::write(words)]),
        Does::Open(address) => {
            if address.starts_with("https://") || address.starts_with("http://") {
                crate::browser::open(&address);
            }
            focus
        }
    }
}

// Import from Other Mods.

/// The usual mods: their name, their folder in the settings folder
/// (`%APPDATA%` on Windows, `~/.config` elsewhere), and whether it's
/// BetterDiscord's.
const MODS: [(&str, &str, bool); 6] = [
    ("Vencord", "Vencord", false),
    ("Equicord", "Equicord", false),
    ("Vesktop", "vesktop", false),
    ("Equibop", "equibop", false),
    ("Legcord", "legcord", false),
    ("BetterDiscord", "BetterDiscord", true),
];

fn settings_root() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
}

/// The largest settings or theme file read.
const FILE_MOST: u64 = 8 << 20;

fn read_small(path: &Path) -> Option<String> {
    let size = std::fs::metadata(path).ok()?.len();
    if size > FILE_MOST {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

/// Every usual mod's settings found on this computer.
pub fn scan_usual() -> Vec<Found> {
    let Some(root) = settings_root() else {
        return Vec::new();
    };
    MODS.iter()
        .filter_map(|(name, folder, better)| scan_mod(name, &root.join(folder), *better))
        .collect()
}

/// One mod's settings and themes, in its folder.
pub fn scan_mod(name: &str, folder: &Path, better: bool) -> Option<Found> {
    let plugins = if better {
        ["stable", "canary", "ptb"]
            .iter()
            .find_map(|build| read_small(&folder.join("data").join(build).join("plugins.json")))
            .map(|text| enabled_plugins(&text))
            .unwrap_or_default()
    } else {
        read_small(&folder.join("settings").join("settings.json"))
            .map(|text| enabled_plugins(&text))
            .unwrap_or_default()
    };
    let mut themes = Vec::new();
    if let Ok(entries) = std::fs::read_dir(folder.join("themes")) {
        let mut paths: Vec<PathBuf> = entries
            .filter_map(|entry| Some(entry.ok()?.path()))
            .filter(|path| path.extension().is_some_and(|extension| extension == "css"))
            .collect();
        paths.sort();
        for path in paths.into_iter().take(32) {
            if let Some(theme) = read_small(&path).and_then(|css| css_theme(&css, &stem(&path))) {
                themes.push(theme);
            }
        }
    }
    if !better
        && let Some(theme) = read_small(&folder.join("settings").join("quickCss.css"))
            .and_then(|css| css_theme(&css, &format!("{name} QuickCSS")))
    {
        themes.push(theme);
    }
    if plugins.is_empty() && themes.is_empty() {
        return None;
    }
    Some(Found {
        name: name.to_owned(),
        enabled: plugins.len(),
        plugins,
        matched: Vec::new(),
        themes,
    })
}

fn stem(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    name.trim_end_matches(".css")
        .trim_end_matches(".theme")
        .to_owned()
}

/// A file chosen: a mod's settings, BetterDiscord's plugins.json, or a
/// theme's CSS.
fn read_file(path: &Path) -> Option<Found> {
    let text = read_small(path)?;
    let name = stem(path);
    if path.extension().is_some_and(|extension| extension == "css") {
        let theme = css_theme(&text, &name)?;
        return Some(Found {
            name,
            themes: vec![theme],
            ..Found::default()
        });
    }
    let plugins = enabled_plugins(&text);
    (!plugins.is_empty()).then(|| Found {
        name,
        enabled: plugins.len(),
        plugins,
        ..Found::default()
    })
}

/// The plugins a mod's settings have on: Vencord's and its forks'
/// `plugins.Name.enabled`, or BetterDiscord's `{"Name": true}`. Their
/// APIs and the parts always on are left out.
pub fn enabled_plugins(text: &str) -> Vec<String> {
    const ALWAYS: [&str; 8] = [
        "Settings",
        "NoTrack",
        "SupportHelper",
        "CrashHandler",
        "WebContextMenus",
        "WebKeybinds",
        "WebScreenShareFixes",
        "DisableDeepLinks",
    ];
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}'))
    else {
        return Vec::new();
    };
    let listed = value
        .get("plugins")
        .and_then(serde_json::Value::as_object)
        .or_else(|| value.as_object());
    let mut names: Vec<String> = listed
        .into_iter()
        .flatten()
        .filter(|(_, plugin)| plugin.as_bool() == Some(true) || plugin["enabled"] == true)
        .map(|(name, _)| name.clone())
        .filter(|name| !name.ends_with("API") && !ALWAYS.contains(&name.as_str()))
        .collect();
    names.sort();
    names
}

/// A name with only its letters and digits, in lower case.
fn plain(name: &str) -> String {
    name.chars()
        .filter(char::is_ascii_alphanumeric)
        .flat_map(char::to_lowercase)
        .collect()
}

/// `SilentTyping` as `Silent Typing`.
fn spaced(name: &str) -> String {
    let mut out = String::new();
    let mut before: Option<char> = None;
    for c in name.chars() {
        if c.is_uppercase()
            && before.is_some_and(|before| before.is_lowercase() || before.is_ascii_digit())
        {
            out.push(' ');
        }
        out.push(c);
        before = Some(c);
    }
    out
}

/// The places among `switches` of the cards that have the plugins' names,
/// as written or as their English words are translated.
pub fn matches(plugins: &[String], switches: &[String]) -> Vec<usize> {
    let wanted: Vec<(String, String)> = plugins
        .iter()
        .map(|name| (plain(name), plain(&t(spaced(name)))))
        .collect();
    switches
        .iter()
        .enumerate()
        .filter(|(_, switch)| {
            let have = plain(switch);
            !have.is_empty()
                && wanted
                    .iter()
                    .any(|(name, local)| *name == have || *local == have)
        })
        .map(|(index, _)| index)
        .collect()
}

/// A CSS colour, as #rrggbb: #rgb, #rrggbb, #rrggbbaa, rgb()/rgba() and
/// hsl()/hsla().
pub fn css_colour(value: &str) -> Option<String> {
    let value = value.trim().trim_end_matches("!important").trim();
    if let Some(hex) = value.strip_prefix('#') {
        // Hex digits only, so the slice below stays within characters.
        if !hex.bytes().all(|digit| digit.is_ascii_hexdigit()) {
            return None;
        }
        let hex: String = match hex.len() {
            3 | 4 => hex.chars().take(3).flat_map(|c| [c, c]).collect(),
            6 | 8 => hex[..6].to_owned(),
            _ => return None,
        };
        u32::from_str_radix(&hex, 16).ok()?;
        return Some(format!("#{}", hex.to_ascii_lowercase()));
    }
    let (kind, rest) = value.split_once('(')?;
    let inner = rest.strip_suffix(')')?;
    let numbers: Vec<&str> = inner
        .split([',', ' ', '/'])
        .filter(|part| !part.is_empty())
        .collect();
    if numbers.len() < 3 {
        return None;
    }
    let number = |part: &str| {
        part.trim_end_matches(['%', 'g', 'r', 'a', 'd', 'e'])
            .parse::<f32>()
            .ok()
    };
    let (r, g, b) = match kind.trim() {
        "rgb" | "rgba" => (
            number(numbers[0])?,
            number(numbers[1])?,
            number(numbers[2])?,
        ),
        "hsl" | "hsla" => {
            let h = number(numbers[0])? / 360.0;
            let s = number(numbers[1])? / 100.0;
            let l = number(numbers[2])? / 100.0;
            let q = if l < 0.5 {
                l * (1.0 + s)
            } else {
                l + s - l * s
            };
            let p = 2.0 * l - q;
            let hue = |mut t: f32| {
                t = t.rem_euclid(1.0);
                let v = if t < 1.0 / 6.0 {
                    p + (q - p) * 6.0 * t
                } else if t < 0.5 {
                    q
                } else if t < 2.0 / 3.0 {
                    p + (q - p) * (2.0 / 3.0 - t) * 6.0
                } else {
                    p
                };
                v * 255.0
            };
            (hue(h + 1.0 / 3.0), hue(h), hue(h - 1.0 / 3.0))
        }
        _ => return None,
    };
    let byte = |v: f32| v.round().clamp(0.0, 255.0) as u8;
    Some(format!("#{:02x}{:02x}{:02x}", byte(r), byte(g), byte(b)))
}

/// Discord's CSS variables, and BACKCORD's colours they become.
const CSS_COLOURS: [(&str, &[&str]); 12] = [
    ("chat", &["--background-primary", "--bg-base-primary"]),
    (
        "sidebar",
        &["--background-secondary", "--bg-base-secondary"],
    ),
    ("panel", &["--background-secondary-alt"]),
    ("rail", &["--background-tertiary", "--bg-base-tertiary"]),
    ("raised", &["--background-floating"]),
    ("field", &["--channeltextarea-background"]),
    ("text", &["--text-normal", "--text-default"]),
    ("secondary", &["--header-secondary", "--text-secondary"]),
    ("muted", &["--text-muted"]),
    ("accent", &["--brand-experiment", "--brand-500", "--accent"]),
    ("link", &["--text-link"]),
    ("danger", &["--status-danger", "--red-400"]),
];

/// A theme's CSS as a BACKCORD theme: the colours of Discord's variables
/// it sets, when it sets at least two. The theme's name, and it as
/// BACKCORD's import reads it.
pub fn css_theme(css: &str, name: &str) -> Option<(String, String)> {
    let mut variables: std::collections::HashMap<&str, &str> = std::collections::HashMap::new();
    for declaration in css.split([';', '{', '}']) {
        let Some((key, value)) = declaration.split_once(':') else {
            continue;
        };
        let key = key.trim();
        if key.starts_with("--") {
            variables.entry(key).or_insert(value.trim());
        }
    }
    let resolve = |value: &str| -> Option<String> {
        let mut value = value.to_owned();
        // A variable of another, a few steps deep.
        for _ in 0..4 {
            let Some(inner) = value.trim().strip_prefix("var(") else {
                break;
            };
            let named = inner.trim_end_matches(')').split(',').next()?.trim();
            value = (*variables.get(named)?).to_owned();
        }
        css_colour(&value)
    };
    let mut colours = serde_json::Map::new();
    for (token, names) in CSS_COLOURS {
        if let Some(colour) = names
            .iter()
            .find_map(|name| variables.get(name).and_then(|value| resolve(value)))
        {
            colours.insert(token.to_owned(), colour.into());
        }
    }
    if colours.len() < 2 {
        return None;
    }
    let dark = colours
        .get("chat")
        .and_then(|colour| colour.as_str())
        .and_then(|colour| u32::from_str_radix(&colour[1..], 16).ok())
        .is_none_or(|rgb| {
            let (r, g, b) = ((rgb >> 16) & 0xff, (rgb >> 8) & 0xff, rgb & 0xff);
            r * 299 + g * 587 + b * 114 < 128_000
        });
    let theme = serde_json::json!({
        "name": name,
        "base": "backdoor",
        "dark": dark,
        "colours": colours,
    });
    Some((name.to_owned(), theme.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cancelled_file_dialog_leaves_what_was_found() {
        assert!(matches!(file_read(None), Message::Nothing));
        assert!(matches!(
            file_read(Some(Vec::new())),
            Message::AutomationExtras(Event::Scanned(found)) if found.is_empty()
        ));
    }

    #[test]
    fn menu_rows_fill_in_the_message() {
        let fill = Fill {
            content: "hi there".into(),
            author: "Ann".into(),
            author_id: "5".into(),
            message_id: "9".into(),
            channel_id: "8".into(),
            server_id: "7".into(),
            link: "https://discord.com/channels/7/8/9".into(),
        };
        assert_eq!(
            does("send: GG {author}!", &fill),
            Does::Send("GG Ann!".into())
        );
        assert_eq!(does("Reply:ok", &fill), Does::Reply("ok".into()));
        assert_eq!(
            does("open: https://x.y/?q={content}", &fill),
            Does::Open("https://x.y/?q=hi%20there".into())
        );
        assert_eq!(
            does("{author_id}/{message_id}", &fill),
            Does::Write("5/9".into())
        );
        assert_eq!(does("copy: {link}", &fill), Does::Copy(fill.link.clone()));
        // Words before a colon that aren't an action are written as they are.
        assert_eq!(
            does("note: {server_id}", &fill),
            Does::Write("note: 7".into())
        );
    }

    /// A colour with something other than hex digits after `#` isn't one,
    /// and reading it doesn't panic.
    #[test]
    fn a_hex_colour_takes_hex_digits_only() {
        assert_eq!(css_colour("#1E1E2E"), Some("#1e1e2e".to_owned()));
        assert_eq!(css_colour("#abc"), Some("#aabbcc".to_owned()));
        assert_eq!(css_colour("#1e1e2eff"), Some("#1e1e2e".to_owned()));
        assert_eq!(css_colour("#12345é"), None);
        assert_eq!(css_colour("#é1234"), None);
        assert_eq!(css_colour("#+abcde"), None);
    }

    #[test]
    fn other_mods_plugins_and_themes_are_read() {
        let vencord = r#"{"plugins": {"SilentTyping": {"enabled": true}, "FakeNitro": {"enabled": false},
            "BadgeAPI": {"enabled": true}, "NoTrack": {"enabled": true}, "MessageLogger": {"enabled": true}}}"#;
        assert_eq!(enabled_plugins(vencord), ["MessageLogger", "SilentTyping"]);
        let better = r#"{"BetterFormattingRedux": true, "Off": false}"#;
        assert_eq!(enabled_plugins(better), ["BetterFormattingRedux"]);
        assert_eq!(spaced("SilentTyping"), "Silent Typing");
        assert_eq!(plain("Silent Typing"), plain("SilentTyping"));
        let css = ":root { --background-primary: #1e1e2e; --text-normal: rgb(205, 214, 244);
            --brand-experiment: var(--mauve); --mauve: hsl(120deg, 100%, 25%); --other: 1px }";
        let (name, theme) = css_theme(css, "Mocha").expect("a theme");
        assert_eq!(name, "Mocha");
        let theme: serde_json::Value = serde_json::from_str(&theme).expect("JSON");
        assert_eq!(theme["colours"]["chat"], "#1e1e2e");
        assert_eq!(theme["colours"]["text"], "#cdd6f4");
        assert_eq!(theme["colours"]["accent"], "#008000");
        assert_eq!(theme["dark"], true);
        assert!(css_theme(":root { --background-primary: #fff }", "x").is_none());
        // BACKCORD's own import takes it.
        let imported = backcord_core::theme::import(&format!("[{}]", theme), "x.json");
        assert_eq!(imported.len(), 1);
    }

    #[test]
    fn a_shared_setup_holds_no_webhook() {
        let mut value = serde_json::json!({
            "settings": {"mp5_text": {"gift_webhook": "https://discord.com/api/webhooks/1/a", "x": "y"},
                "mq9_text": {"bridge_webhook_1": "https://discord.com/api/webhooks/1/a", "note": "see https://discord.com/api/webhooks/2/b"}},
        });
        without_webhooks(&mut value);
        assert_eq!(value["settings"]["mp5_text"], serde_json::json!({"x": "y"}));
        assert_eq!(value["settings"]["mq9_text"], serde_json::json!({}));
    }

    #[test]
    fn a_shared_setup_holds_no_path() {
        let mut value = serde_json::json!({
            "folder": "C:\\Users\\me\\Pictures", "share": "\\\\server\\share",
            "home": "/home/me/x", "page": "https://example.com/a", "time": "4:3",
            "list": ["D:/x", "y"], "vst": "10 D:\\a.dll\n01 D:\\b.dll",
        });
        without_paths(&mut value);
        assert_eq!(
            value,
            serde_json::json!({"page": "https://example.com/a", "time": "4:3", "list": ["y"]})
        );
    }
}
