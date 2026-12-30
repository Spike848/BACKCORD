//! Message Log: Message Logger's log (`backcord_core::message_log`) in a
//! window, opened from Message Logger's settings: the messages deleted and
//! edited it caught, the newest first, searched by words, people and
//! places, and filtered to the deleted, the edited or the ghost pings.
//! Each shows who wrote it where and when, what it said (and says now, if
//! edited) and its files, those kept on disk with Save, and offers Jump to
//! message, which opens it in its channel, Ignore for its author, channel
//! or server, and Remove; Clear log empties it, files and all, once asked.
//! What it shows is the core's, read again as the log changes, its entries
//! shared with it; the search is worked out then and as it's changed, not at
//! each view.

use std::{sync::Arc, time::Duration};

use backcord_core::{
    application::Action,
    message_log::{self, Entry, Kind as Logged, Settings},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Subscription, Task,
    widget::{Space, column, container, operation, row, text},
};

use crate::{
    app::{App, Message},
    controls::{Kind, action, choices_within},
    ctx::{Ctx, Focus, Request, Screen},
    dialog::buttons,
    fonts::BOLD,
    form,
    layout::Prefs,
};

/// The window's width, and its choices' inside its padding.
const WIDTH: f32 = 640.0;
const CHOICES_WIDTH: f32 = WIDTH - 40.0;
const SEARCH_FIELD: &str = "message-log-search";
/// The most entries shown at once: the newest that match.
const SHOWN: usize = 100;
/// How often an open window looks for changes to the log.
const EVERY: Duration = Duration::from_secs(1);
/// The filters, in order: all, deleted, edited, ghost pings.
const FILTERS: [&str; 4] = ["All", "Deleted", "Edited", "Ghost pings"];

/// An entry, by its message and when it was logged.
pub type Key = (String, u64);

/// Who or where an entry's Ignore leaves out from now on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    User,
    Channel,
    Server,
}

/// The window while it's open.
#[derive(Debug, Default)]
pub struct Shown {
    /// The log, the newest first, as it was read.
    entries: Vec<Arc<Entry>>,
    version: u64,
    query: String,
    filter: usize,
    /// Where in `entries` the newest that the search and the filter leave
    /// are: [`SHOWN`], and one more if there are others. [`Self::search`]
    /// follows each change of the three.
    found: Vec<usize>,
    /// Clear log was pressed: it asks first.
    pub clearing: bool,
    /// What the last Save said went wrong.
    error: Option<String>,
}

impl Shown {
    fn read(&mut self) {
        self.version = message_log::version();
        self.entries = message_log::entries();
        self.entries.reverse();
        self.search();
    }

    /// Works out again which entries the search and the filter leave.
    fn search(&mut self) {
        let words = self.query.trim().to_lowercase();
        let leaves = |entry: &Entry| {
            let kind = match self.filter {
                1 => entry.kind == Logged::Deleted,
                2 => entry.kind == Logged::Edited,
                3 => entry.ghost_ping,
                _ => true,
            };
            kind && entry.matches(&words)
        };
        let entries = self.entries.iter().enumerate();
        self.found = entries
            .filter(|(_, entry)| leaves(entry))
            .map(|(at, _)| at)
            .take(SHOWN + 1)
            .collect();
    }

    /// The newest entries the search and the filter leave, the newest first:
    /// [`SHOWN`], and one more if there are others.
    fn found(&self) -> impl Iterator<Item = &Entry> {
        self.found.iter().map(|at| &*self.entries[*at])
    }

    fn entry(&self, (id, at): &Key) -> Option<&Entry> {
        self.entries
            .iter()
            .find(|entry| entry.id == *id && entry.at == *at)
            .map(|entry| &**entry)
    }
}

#[derive(Clone, Debug)]
pub enum Event {
    Open,
    Close,
    /// A look for changes to the log.
    Tick,
    Query(String),
    Filter(usize),
    Jump(Key),
    Ignore(Key, Who),
    Remove(Key),
    Clear,
    /// Clear log's question answered: clear it or not.
    ConfirmClear(bool),
    /// Save for the file at this place of an entry.
    Save(Key, usize),
    /// The file saved, or why not.
    Saved(Result<(), String>),
}

fn message(event: Event) -> Message {
    Message::Logger(event)
}

/// A setting of the log, as Message Logger's settings change it.
#[derive(Clone, Debug)]
pub enum Setting {
    Keep(bool),
    Files(bool),
    /// The space for files, by its place in `FILE_BUDGETS_MB`.
    Space(usize),
    IgnoreBots(bool),
    Users(String),
    Channels(String),
    Servers(String),
    GhostPings(bool),
}

/// What the core's log is to do, as `prefs` say.
pub fn apply(prefs: &Prefs) {
    let ids = |text: &Option<String>| message_log::ids(text.as_deref().unwrap_or_default());
    let space = prefs
        .message_log_space
        .unwrap_or(message_log::DEFAULT_FILE_BUDGET_MB);
    message_log::set_settings(Settings {
        keep: prefs.message_log_keep.unwrap_or(true),
        files: prefs.message_log_files.unwrap_or(true),
        file_budget: space * 1024 * 1024,
        ignore_bots: prefs.message_log_ignore_bots.unwrap_or(false),
        users: ids(&prefs.message_log_users),
        channels: ids(&prefs.message_log_channels),
        servers: ids(&prefs.message_log_servers),
        ghost_pings: prefs.ghost_ping_alert.unwrap_or(true),
    });
}

/// Changes a setting of the log, keeps it in `layout.json` and hands it
/// to the core.
pub fn set(setting: Setting, cx: &mut crate::ctx::Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::Keep(on) => {
            prefs.message_log_keep = Some(on);
            cx.keep("message_log_keep", on);
        }
        Setting::Files(on) => {
            prefs.message_log_files = Some(on);
            cx.keep("message_log_files", on);
        }
        Setting::Space(index) => {
            let space = message_log::FILE_BUDGETS_MB
                .get(index)
                .copied()
                .unwrap_or(message_log::DEFAULT_FILE_BUDGET_MB);
            prefs.message_log_space = Some(space);
            cx.keep("message_log_space", space);
        }
        Setting::IgnoreBots(on) => {
            prefs.message_log_ignore_bots = Some(on);
            cx.keep("message_log_ignore_bots", on);
        }
        Setting::Users(text) => {
            prefs.message_log_users = Some(text.clone());
            cx.keep("message_log_users", text);
        }
        Setting::Channels(text) => {
            prefs.message_log_channels = Some(text.clone());
            cx.keep("message_log_channels", text);
        }
        Setting::Servers(text) => {
            prefs.message_log_servers = Some(text.clone());
            cx.keep("message_log_servers", text);
        }
        Setting::GhostPings(on) => {
            prefs.ghost_ping_alert = Some(on);
            cx.keep("ghost_ping_alert", on);
        }
    }
    apply(&cx.layout.prefs);
}

/// The ids written in an exclusion's field, with `id` added unless it's
/// there.
fn with_id(text: Option<&str>, id: &str) -> String {
    let text = text.unwrap_or_default().trim();
    if message_log::ids(text).iter().any(|each| each == id) {
        text.to_owned()
    } else if text.is_empty() {
        id.to_owned()
    } else {
        format!("{text}, {id}")
    }
}

/// Looks for changes to the log while the window is open: only one has it
/// built again.
pub fn subscription(app: &App) -> Option<Subscription<Message>> {
    let version = app.message_log.as_ref()?.version;
    Some(
        iced::time::every(EVERY)
            .with(version)
            .filter_map(|(shown, _)| looked(shown)),
    )
}

/// A look at the log, whose version `shown` shows. The main window logs, a
/// chat window removes and clears: each shows what the other did.
fn looked(shown: u64) -> Option<Message> {
    message_log::look_again();
    (message_log::version() != shown).then(|| message(Event::Tick))
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Open => {
            // The log kept shows before any message comes, logging or not.
            if let Some(me) = app.client.state().discord_user.as_deref() {
                message_log::start_reading(me);
                // Another window may have removed some since.
                message_log::look_again();
            }
            let mut shown = Shown::default();
            shown.read();
            app.message_log = Some(shown);
            return operation::focus(SEARCH_FIELD);
        }
        Event::Close => {
            app.message_log = None;
            crate::ctx::cx!(app).request(Request::Focus(Focus::Default));
        }
        Event::Tick => {
            if let Some(shown) = &mut app.message_log
                && shown.version != message_log::version()
            {
                shown.read();
            }
        }
        Event::Query(query) => {
            if let Some(shown) = &mut app.message_log {
                shown.query = query;
                shown.search();
            }
        }
        Event::Filter(filter) => {
            if let Some(shown) = &mut app.message_log {
                shown.filter = filter;
                shown.search();
            }
        }
        Event::Jump(key) => {
            let Some(entry) = app.message_log.as_ref().and_then(|shown| shown.entry(&key)) else {
                return Task::none();
            };
            let (room, item) = (entry.room(), entry.item());
            app.message_log = None;
            let mut cx = crate::ctx::cx!(app);
            cx.request(Request::Close(Screen::Settings));
            cx.dispatch(Action::JumpInRoom { room, item });
        }
        Event::Ignore(key, who) => {
            let Some(entry) = app.message_log.as_ref().and_then(|shown| shown.entry(&key)) else {
                return Task::none();
            };
            let prefs = &app.layout.prefs;
            let setting = match who {
                Who::User => Setting::Users(with_id(
                    prefs.message_log_users.as_deref(),
                    &entry.author_id,
                )),
                Who::Channel => Setting::Channels(with_id(
                    prefs.message_log_channels.as_deref(),
                    &entry.channel,
                )),
                Who::Server => {
                    let Some(guild) = &entry.guild else {
                        return Task::none();
                    };
                    Setting::Servers(with_id(prefs.message_log_servers.as_deref(), guild))
                }
            };
            set(setting, &mut crate::ctx::cx!(app));
        }
        Event::Remove((id, at)) => {
            message_log::remove(&id, at);
            if let Some(shown) = &mut app.message_log {
                shown.read();
            }
        }
        Event::Clear => {
            if let Some(shown) = &mut app.message_log {
                shown.clearing = true;
            }
        }
        Event::ConfirmClear(clear) => {
            if clear {
                message_log::clear();
            }
            if let Some(shown) = &mut app.message_log {
                shown.clearing = false;
                shown.read();
            }
        }
        Event::Save(key, index) => {
            let file = app
                .message_log
                .as_ref()
                .and_then(|shown| shown.entry(&key))
                .and_then(|entry| entry.files.get(index));
            let Some((name, Some(saved))) =
                file.map(|file| (file.name.clone(), file.saved.clone()))
            else {
                return Task::none();
            };
            return save(name, saved);
        }
        Event::Saved(result) => {
            if let Some(shown) = &mut app.message_log {
                shown.error = result.err();
            }
        }
    }
    Task::none()
}

/// Asks where to save a logged file, in Downloads under its name, and
/// writes it there as it was.
fn save(name: String, saved: String) -> Task<Message> {
    let name = crate::image_viewer::suggested_name(&name);
    let folder = backcord_core::chat_export::downloads();
    Task::perform(
        async move {
            let mut asked = crate::file_dialog::new()
                .set_title(tr("Save"))
                .set_file_name(name);
            if let Some(folder) = folder {
                asked = asked.set_directory(folder);
            }
            let Some(path) = asked.save_file().await else {
                return Ok(());
            };
            let data = message_log::file_data(&saved)
                .ok_or_else(|| "The file kept could not be read.".to_owned())?;
            backcord_core::saved_files::write(path.path(), data).map_err(|error| error.to_string())
        },
        |result| message(Event::Saved(result)),
    )
}

/// A size in bytes as people read it.
fn size_text(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{:.0} KB", bytes as f64 / 1024.0),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}

/// When it was logged, as the clock shows times.
pub(crate) fn when(at: u64, twelve_hour: bool) -> String {
    let Some(time) = chrono::DateTime::from_timestamp_millis(at as i64) else {
        return String::new();
    };
    let time = time.with_timezone(&chrono::Local);
    let format = if twelve_hour {
        "%d/%m/%Y %I:%M %p"
    } else {
        "%d/%m/%Y %H:%M"
    };
    time.format(format).to_string()
}

/// The window over the dimmed window, while it's open.
pub fn view<'a>(shown: Option<&'a Shown>, ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let shown = shown?;
    let theme = ctx.look.theme;
    let mut body = vec![
        ctx.look
            .dialog_head(tr("Message Log"), message(Event::Close)),
        form::note(theme, t(format!("{} messages logged", shown.entries.len()))),
        form::field(theme, SEARCH_FIELD, tr("Search the log"), &shown.query)
            .padding([8.0, 10.0])
            .on_input(|query| message(Event::Query(query)))
            .into(),
        choices_within(
            theme,
            &FILTERS.map(tr),
            shown.filter,
            CHOICES_WIDTH,
            |index| message(Event::Filter(index)),
        ),
    ];
    if shown.found.is_empty() {
        let empty = if shown.entries.is_empty() {
            tr("Nothing logged yet: messages deleted or edited show here.")
        } else {
            tr("No logged messages match.")
        };
        body.push(form::note(theme, empty));
    }
    let twelve_hour = ctx.layout.prefs.twelve_hour_clock;
    for entry in shown.found().take(SHOWN) {
        body.push(entry_view(entry, twelve_hour, ctx));
    }
    if shown.found.len() > SHOWN {
        body.push(form::note(
            theme,
            t(format!(
                "Showing the newest {SHOWN}: search to find older ones."
            )),
        ));
    }
    if let Some(error) = &shown.error {
        body.push(form::note_in(t(error), theme.danger_text));
    }
    if shown.clearing {
        body.push(form::note_in(
            tr("Clear the whole log? The files it kept are deleted too."),
            theme.text,
        ));
        body.push(buttons([
            action(
                theme,
                tr("Cancel"),
                Kind::Plain,
                Some(message(Event::ConfirmClear(false))),
            )
            .into(),
            action(
                theme,
                tr("Clear log"),
                Kind::Danger,
                Some(message(Event::ConfirmClear(true))),
            )
            .into(),
        ]));
    } else {
        body.push(buttons([
            action(
                theme,
                tr("Clear log"),
                Kind::Danger,
                (!shown.entries.is_empty()).then(|| message(Event::Clear)),
            )
            .into(),
            action(
                theme,
                tr("Close"),
                Kind::Primary,
                Some(message(Event::Close)),
            )
            .into(),
        ]));
    }
    Some(ctx.look.framed(body, WIDTH, message(Event::Close)))
}

/// An entry: who wrote it where and when, what became of it, what it said
/// and its files, and what may be done with it.
fn entry_view<'a>(entry: &'a Entry, twelve_hour: bool, ctx: Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let key = (entry.id.clone(), entry.at);
    let place = match &entry.server {
        Some(server) => format!("{} · {server}", entry.place),
        None => entry.place.clone(),
    };
    let mut tags = vec![match entry.kind {
        Logged::Deleted => tr("Deleted"),
        Logged::Edited => tr("Edited"),
    }];
    if entry.ghost_ping {
        tags.push(tr("Ghost ping"));
    }
    if entry.antilog.is_some() {
        tags.push(tr("Hidden by an edit"));
    }
    let ink = if entry.kind == Logged::Deleted {
        theme.danger_text
    } else {
        theme.secondary
    };
    let mut parts = column![
        row![
            text(entry.author.as_str())
                .size(15)
                .font(BOLD)
                .color(theme.text),
            text(place).size(13).color(theme.secondary),
            Space::new().width(Length::Fill),
            text(when(entry.at, twelve_hour))
                .size(12)
                .color(theme.muted),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        text(tags.join(" · ")).size(12).font(BOLD).color(ink),
    ]
    .spacing(6);
    let written = |raw: &'a str| ctx.app.written(entry.guild.as_deref(), raw);
    match &entry.edited {
        // Changed Words, in Plugins.
        Some(now) if crate::message_changes::marks(&ctx.layout.prefs) => {
            parts = parts.push(crate::message_changes::logged(
                theme,
                &written(&entry.content),
                &written(now),
            ));
        }
        Some(now) => {
            let now = written(now);
            parts = parts
                .push(
                    text(t(format!("Before: {}", written(&entry.content))))
                        .size(14)
                        .color(theme.text),
                )
                .push(
                    text(t(format!("After: {now}")))
                        .size(14)
                        .color(theme.secondary),
                );
        }
        None if !entry.content.is_empty() => {
            parts = parts.push(text(written(&entry.content)).size(14).color(theme.text));
        }
        None => {}
    }
    for (index, file) in entry.files.iter().enumerate() {
        let size = file.size.map(size_text).unwrap_or_default();
        let mut line = row![
            text(format!(
                "{} {size}",
                backcord_core::security::shown_name(&file.name)
            ))
            .size(13)
            .color(theme.secondary)
            .width(Length::Fill)
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        line = match &file.saved {
            Some(_) => line.push(
                action(
                    theme,
                    tr("Save"),
                    Kind::Plain,
                    Some(message(Event::Save(key.clone(), index))),
                )
                .small(),
            ),
            None => line.push(text(tr("Not saved")).size(12).color(theme.muted)),
        };
        parts = parts.push(line);
    }
    let ghost = |label: &'static str, event: Event| -> Element<'a, Message> {
        action(theme, tr(label), Kind::Ghost, Some(message(event)))
            .small()
            .into()
    };
    let mut actions = row![
        ghost("Jump to message", Event::Jump(key.clone())),
        ghost("Ignore user", Event::Ignore(key.clone(), Who::User)),
        ghost("Ignore channel", Event::Ignore(key.clone(), Who::Channel)),
    ]
    .spacing(4);
    if entry.guild.is_some() {
        actions = actions.push(ghost(
            "Ignore server",
            Event::Ignore(key.clone(), Who::Server),
        ));
    }
    actions = actions.push(ghost("Remove", Event::Remove(key)));
    parts = parts.push(actions);
    let sunken = theme.sunken;
    container(parts)
        .padding(12)
        .width(Length::Fill)
        .style(move |_| crate::style::rounded(sunken, 8))
        .into()
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    /// `count` entries, the newest first, of a few people, places and kinds.
    fn logged(count: usize) -> Vec<Arc<Entry>> {
        (0..count)
            .map(|at| {
                Arc::new(Entry {
                    kind: if at % 3 == 0 {
                        Logged::Edited
                    } else {
                        Logged::Deleted
                    },
                    at: (count - at) as u64,
                    id: format!("{}", 9_000_000 + at),
                    channel: format!("{}", 100 + at % 7),
                    guild: (at % 2 == 0).then(|| "10".to_owned()),
                    place: format!("#room-{}", at % 7),
                    server: (at % 2 == 0).then(|| "Ferry Fans".to_owned()),
                    author_id: format!("{}", 20 + at % 5),
                    author: ["Ann", "BEA", "Zoë", "Marlo", "Gus"][at % 5].to_owned(),
                    bot: false,
                    content: format!(
                        "Message {at}: the ferry leaves at nine, bring the map {}",
                        "and some more words ".repeat(at % 5)
                    ),
                    edited: (at % 3 == 0).then(|| format!("It left at {at}")),
                    files: Vec::new(),
                    ghost_ping: at % 11 == 0,
                    antilog: None,
                })
            })
            .collect()
    }

    /// The search as each view made it, through every entry until enough
    /// were found.
    fn anew(shown: &Shown) -> Vec<&Entry> {
        let words = shown.query.trim().to_lowercase();
        let entries = shown.entries.iter().map(|entry| &**entry);
        entries
            .filter(|entry| match shown.filter {
                1 => entry.kind == Logged::Deleted,
                2 => entry.kind == Logged::Edited,
                3 => entry.ghost_ping,
                _ => true,
            })
            .filter(|entry| entry.matches(&words))
            .take(SHOWN + 1)
            .collect()
    }

    #[test]
    fn the_search_kept_finds_what_one_at_each_view_did() {
        let mut shown = Shown {
            entries: logged(700),
            ..Shown::default()
        };
        for query in ["", " FERRY ", "zoë", "room-3", "message 69", "24", "none"] {
            for (filter, name) in FILTERS.iter().enumerate() {
                shown.query = query.to_owned();
                shown.filter = filter;
                shown.search();
                let found: Vec<&Entry> = shown.found().collect();
                assert_eq!(found, anew(&shown), "{query:?}, {name}");
            }
        }
        // More than show are told apart from just as many.
        for (count, found) in [
            (0, 0),
            (SHOWN, SHOWN),
            (SHOWN + 1, SHOWN + 1),
            (SHOWN + 200, SHOWN + 1),
        ] {
            let mut shown = Shown {
                entries: logged(count),
                ..Shown::default()
            };
            shown.search();
            assert_eq!(shown.found().count(), found);
        }
    }

    /// The full log open on a word nothing has: what each view searched, and
    /// each change copied, before the search was kept and the entries shared.
    #[test]
    #[ignore = "measures what the Message Log costs; run it by name with --ignored --nocapture"]
    fn message_log_cost() {
        let median = |work: &mut dyn FnMut()| {
            let mut times: Vec<Duration> = (0..50)
                .map(|_| {
                    let started = Instant::now();
                    work();
                    started.elapsed()
                })
                .collect();
            times.sort();
            times[times.len() / 2]
        };
        let mut shown = Shown {
            entries: logged(message_log::MOST),
            query: "nothing says this".to_owned(),
            ..Shown::default()
        };
        shown.search();
        let before = median(&mut || {
            std::hint::black_box(anew(&shown));
        });
        let now = median(&mut || {
            std::hint::black_box(shown.found().count());
        });
        let copied = median(&mut || {
            let entries = shown.entries.iter();
            let copies: Vec<Entry> = entries.map(|entry| (**entry).clone()).collect();
            std::hint::black_box(copies);
        });
        let shared = median(&mut || {
            std::hint::black_box(shown.entries.clone());
        });
        let once = median(&mut || shown.search());
        eprintln!("Message Log, {} entries (median):", message_log::MOST);
        eprintln!("  a view's search: {before:?} before, {now:?} now");
        eprintln!("  the log read at a change: {copied:?} before, {shared:?} now");
        eprintln!("  the search at a change: {once:?}");
    }

    /// A look that finds the log as it's shown builds nothing again.
    #[test]
    fn only_a_changed_log_is_shown_again() {
        let version = message_log::version();
        assert!(looked(version.wrapping_sub(1)).is_some());
        // Other tests may log meanwhile.
        assert!((0..100).any(|_| looked(message_log::version()).is_none()));
    }

    #[test]
    fn adds_an_id_to_a_field_once() {
        assert_eq!(with_id(None, "5"), "5");
        assert_eq!(with_id(Some("1, 2"), "5"), "1, 2, 5");
        assert_eq!(with_id(Some("1, 5"), "5"), "1, 5");
    }
}
