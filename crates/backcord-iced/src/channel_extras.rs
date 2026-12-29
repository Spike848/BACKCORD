//! What the plug-ins of `settings/pages/channel_extras_page.rs` do: Channel
//! Statistics counts the loaded messages of a channel; Channel Preview
//! shows a channel's last kept messages beside its row; Conversation
//! Summaries and Server Hub read Discord and show what came in a dialog;
//! Local Roles reads the roles written in Plugins; Profile Music plays a
//! song while the account's own profile is open. Channel Health's rows
//! (`channel_health.rs`) show in the same dialog.

use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    sync::Arc,
    time::{Duration, Instant},
};

use backcord_core::{
    application::Action,
    chat::{ChatMessage, ProfileRole},
    discord,
};
use backcord_iced_kit::i18n::{t, tf, tr};
use iced::{
    Element, Length, Task,
    widget::{column, container, text},
};

use crate::{
    app::{App, Message},
    controls,
    ctx::Ctx,
    fonts::{BOLD, SEMIBOLD},
    layout::Prefs,
    menus::{MenuAct, MenuRow},
    pictures::Icon,
    settings::channel_extras_page::{self as plugins, ChannelExtras},
};

/// The dialog's width, and the most its list grows to before it scrolls.
const WIDTH: f32 = 480.0;
const TALLEST: f32 = 440.0;
/// The most people Channel Statistics names.
const TOP: usize = 10;
/// How long a channel's preview is kept before it's read again.
const PREVIEW_FRESH: Duration = Duration::from_secs(20);
/// The most previews kept.
const PREVIEWS_KEPT: usize = 40;
/// The largest song Profile Music downloads.
const SONG_LIMIT: usize = 20 * 1024 * 1024;

#[derive(Clone, Debug)]
pub enum Event {
    Close,
    /// Channel Preview read a channel's kept messages: its room, and each
    /// message's author, words as Discord has them and count of files.
    Previewed(String, Vec<(String, String, usize)>),
    /// Profile Music's song was read and decoded: from where, and what.
    SongLoaded(String, Result<Arc<[i16]>, String>),
    /// Undo Moderation Actions' bar (`mod_undo.rs`).
    ModUndo(crate::mod_undo::Event),
    /// Channel Templates' dialog (`channel_templates.rs`).
    Templates(crate::channel_templates::Event),
}

/// A row of the dialog: its words, a smaller line under them, and whether
/// it heads a part.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub words: String,
    pub under: Option<String>,
    pub heading: bool,
}

impl Line {
    pub(crate) fn heading(words: impl Into<String>) -> Self {
        Self {
            words: words.into(),
            under: None,
            heading: true,
        }
    }

    pub(crate) fn plain(words: impl Into<String>, under: Option<String>) -> Self {
        Self {
            words: words.into(),
            under,
            heading: false,
        }
    }
}

/// What the dialog shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Panel {
    /// Channel Statistics: its title and rows, counted as it opened.
    Stats { title: String, lines: Vec<Line> },
    /// Conversation Summaries of a channel: its server's id, its id and
    /// name.
    Summaries {
        guild: String,
        channel: String,
        title: String,
    },
    /// Server Hub of a server: its id and name.
    Hub { guild: String, title: String },
    /// Channel Health of a server: its id, its name, and when its voice
    /// channels were last seen in use, by room, in Unix milliseconds.
    Health {
        guild: String,
        title: String,
        seen: BTreeMap<String, u64>,
    },
}

/// A song read and decoded, or why it couldn't be.
type Song = Result<Arc<[i16]>, String>;
/// A channel's preview: each message's author and words.
type Preview = Vec<(String, String)>;
/// How one's own name looks: its colour and second colour, and its icon.
pub type OwnName = (Option<(u32, Option<u32>)>, Option<String>);

/// What they keep while BACKCORD runs.
#[derive(Default)]
pub struct State {
    pub panel: Option<Panel>,
    /// Profile Music: the song read, from where; whether it's being read;
    /// and the song playing, with what it was started with.
    song: Option<(String, Song)>,
    loading: bool,
    playing: Option<(backcord_core::profile_music::Player, String)>,
    /// Undo Moderation Actions' bar.
    pub undo: crate::mod_undo::State,
    /// Channel Templates' dialog, and its text.
    pub templates: crate::channel_templates::State,
}

thread_local! {
    /// Channel Preview's previews, by room: when read, and the messages.
    static PREVIEWS: RefCell<HashMap<String, (Instant, Preview)>> =
        RefCell::new(HashMap::new());
}

impl State {
    /// The account was left: its channels' statistics, summaries, hubs and
    /// previews go.
    pub(crate) fn account_left(&mut self) {
        let Self {
            panel,
            // Follow the profile showing.
            song: _,
            loading: _,
            playing: _,
            // Shows only what the account signed in did.
            undo: _,
            templates,
        } = self;
        *panel = None;
        *templates = crate::channel_templates::State::default();
        PREVIEWS.with_borrow_mut(HashMap::clear);
    }
}

fn on(prefs: &Prefs, plugin: ChannelExtras) -> bool {
    plugins::is_on(prefs, plugin)
}

fn message(event: Event) -> Message {
    Message::ChannelExtras(event)
}

/// Whether the dialog shows.
pub fn open(state: &State) -> bool {
    state.panel.is_some() || state.templates.is_open()
}

// ---------------------------------------------------------------------------
// Menus

/// Their rows in the menu of the server or channel `id`.
pub fn place_rows(app: &App, id: &str, server: bool) -> Vec<MenuRow> {
    let prefs = &app.layout.prefs;
    let mut rows = Vec::new();
    if server {
        if on(prefs, ChannelExtras::ServerHub) && discord::parse_server(id).is_some() {
            rows.push(
                MenuRow {
                    separated: true,
                    ..MenuRow::new(MenuAct::ChannelExtras, tr("Server Hub"), Icon::Community)
                }
                .key(format!("hub:{id}")),
            );
        }
        if on(prefs, ChannelExtras::ChannelHealth) && discord::parse_server(id).is_some() {
            rows.push(
                MenuRow {
                    separated: rows.is_empty(),
                    ..MenuRow::new(MenuAct::ChannelExtras, tr("Channel Health"), Icon::ChartBar)
                }
                .key(format!("health:{id}")),
            );
        }
        if on(prefs, ChannelExtras::ChannelTemplates) && app.client.app.may_make_rooms(id) {
            rows.push(
                MenuRow {
                    separated: rows.is_empty(),
                    ..MenuRow::new(
                        MenuAct::ChannelExtras,
                        tr("Channel Templates"),
                        Icon::ServerGrid,
                    )
                }
                .key(format!("{}{id}", plugins::TEMPLATES)),
            );
        }
        rows.extend(crate::mod_undo::row_of(app, id));
        return rows;
    }
    let state = app.client.state();
    let Some(room) = state.rooms.iter().find(|room| room.id == id) else {
        return rows;
    };
    if room.voice {
        return rows;
    }
    if on(prefs, ChannelExtras::ChannelStats) {
        rows.push(
            MenuRow::new(
                MenuAct::ChannelExtras,
                tr("Channel Statistics"),
                Icon::ChartBar,
            )
            .key(format!("stats:{id}")),
        );
    }
    let guild_channel =
        discord::parse_room(id).is_some_and(|(guild, _)| guild != discord::DM_GUILD);
    if on(prefs, ChannelExtras::Summaries) && guild_channel && !room.direct {
        rows.push(
            MenuRow::new(
                MenuAct::ChannelExtras,
                tr("Conversation Summaries"),
                Icon::Forum,
            )
            .key(format!("summaries:{id}")),
        );
    }
    if let Some(first) = rows.first_mut() {
        first.separated = true;
    }
    rows
}

/// A row of theirs was chosen, by its key; `focus` gives the keys back.
pub fn menu_act(app: &mut App, key: &str, focus: Task<Message>) -> Task<Message> {
    if let Some(undone) = crate::mod_undo::chosen(app, key) {
        return Task::batch([focus, undone]);
    }
    let name_of = |app: &App, id: &str| {
        let state = app.client.state();
        state
            .rooms
            .iter()
            .find(|room| room.id == id)
            .map(|room| room.name.clone())
            .or_else(|| {
                state
                    .servers
                    .iter()
                    .find(|server| server.id == id)
                    .map(|server| server.name.clone())
            })
            .unwrap_or_default()
    };
    if let Some(room) = key.strip_prefix("stats:") {
        let name = name_of(app, room);
        let lines = channel_stats(app, room);
        app.channel_extras.panel = Some(Panel::Stats {
            title: t(format!("Statistics of #{name}")),
            lines,
        });
    } else if let Some(room) = key.strip_prefix("summaries:") {
        let Some((guild, channel)) = discord::parse_room(room) else {
            return focus;
        };
        let (guild, channel) = (guild.to_owned(), channel.to_owned());
        app.client.dispatch(Action::ChannelExtrasRead {
            key: format!("summaries:{channel}"),
            path: format!("/channels/{channel}/summaries"),
        });
        let name = name_of(app, room);
        app.channel_extras.panel = Some(Panel::Summaries {
            guild,
            channel,
            title: t(format!("Summaries of #{name}")),
        });
    } else if let Some(server) = key.strip_prefix("hub:") {
        let Some(guild) = discord::parse_server(server) else {
            return focus;
        };
        let guild = guild.to_owned();
        for (what, path) in [
            ("profile", format!("/guilds/{guild}/profile")),
            ("space", format!("/guilds/{guild}/space")),
        ] {
            app.client.dispatch(Action::ChannelExtrasRead {
                key: format!("hub-{what}:{guild}"),
                path,
            });
        }
        // What the hub's widgets and games need is asked once these come.
        for what in ["data", "games"] {
            app.client
                .app
                .state
                .channel_extras_reads
                .remove(&format!("hub-{what}:{guild}"));
        }
        let name = name_of(app, server);
        app.channel_extras.panel = Some(Panel::Hub { guild, title: name });
    } else if let Some(server) = key.strip_prefix("health:") {
        open_health(app, server);
    } else if let Some(server) = key.strip_prefix(plugins::TEMPLATES) {
        let name = name_of(app, server);
        crate::channel_templates::open(app, server, name);
    }
    Task::batch([focus, app.sync()])
}

/// Opens Channel Health of a server, by its server id: from its menu, or
/// from Roles' list of what nobody uses.
pub fn open_health(app: &mut App, server: &str) {
    let Some(guild) = discord::parse_server(server) else {
        return;
    };
    let name = app
        .client
        .state()
        .servers
        .iter()
        .find(|known| known.id == server)
        .map(|known| known.name.clone())
        .unwrap_or_default();
    crate::channel_health::open(app, guild, tf("Channel health of {}", &[name]));
}

// ---------------------------------------------------------------------------
// Channel Statistics

/// A message as counted: who sent it, their name, when (Unix
/// milliseconds), its length and its files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Counted {
    pub sender: String,
    pub name: String,
    pub at: u64,
    pub length: usize,
    pub files: usize,
}

/// When a Discord id was made, in Unix milliseconds.
fn snowflake_ms(id: &str) -> Option<u64> {
    id.parse::<u64>()
        .ok()
        .map(|id| (id >> 22) + 1_420_070_400_000)
}

fn counted_of(message: &ChatMessage) -> Option<Counted> {
    if message.deleted || message.sender.is_empty() {
        return None;
    }
    let at = if message.timestamp > 0 {
        message.timestamp * 1000
    } else {
        snowflake_ms(&message.id)?
    };
    Some(Counted {
        sender: message.sender.clone(),
        name: message.author.clone(),
        at,
        length: message.body.chars().count(),
        files: message.own_files,
    })
}

/// The messages of `room` loaded: the open channel's as it shows them,
/// another's as BACKCORD keeps them.
fn loaded(app: &App, room: &str) -> Vec<Counted> {
    let state = app.client.state();
    if state.selected.as_deref() == Some(room) {
        return state
            .messages
            .iter()
            .filter_map(|message| counted_of(message))
            .collect();
    }
    let Some((_, channel)) = discord::parse_room(room) else {
        return Vec::new();
    };
    backcord_core::backcord_discord::cache::messages(channel)
        .into_iter()
        .filter_map(|message| {
            Some(Counted {
                at: snowflake_ms(&message.id)?,
                sender: message.author_id,
                name: message.author,
                length: message.content.chars().count(),
                files: message.attachment_ids.len(),
            })
        })
        .collect()
}

/// The hour of the day, here, of a moment in Unix milliseconds.
fn local_hour(ms: u64) -> usize {
    use chrono::Timelike;
    chrono::DateTime::from_timestamp_millis(i64::try_from(ms).unwrap_or(0))
        .map(|when| when.with_timezone(&chrono::Local).hour() as usize)
        .unwrap_or(0)
}

fn local_day(ms: u64) -> String {
    chrono::DateTime::from_timestamp_millis(i64::try_from(ms).unwrap_or(0))
        .map(|when| {
            when.with_timezone(&chrono::Local)
                .format("%Y-%m-%d")
                .to_string()
        })
        .unwrap_or_default()
}

fn channel_stats(app: &App, room: &str) -> Vec<Line> {
    stats_lines(&loaded(app, room), local_hour, local_day)
}

/// Channel Statistics' rows for `messages`: how many, the most active
/// people, and the messages by hour as `hour` reads a moment.
pub fn stats_lines(
    messages: &[Counted],
    hour: impl Fn(u64) -> usize,
    day: impl Fn(u64) -> String,
) -> Vec<Line> {
    if messages.is_empty() {
        return vec![Line::plain(
            tr("No messages of this channel are loaded yet: open it first."),
            None,
        )];
    }
    let total = messages.len();
    let first = messages.iter().map(|counted| counted.at).min().unwrap_or(0);
    let last = messages.iter().map(|counted| counted.at).max().unwrap_or(0);
    let files: usize = messages.iter().map(|counted| counted.files).sum();
    let letters: usize = messages.iter().map(|counted| counted.length).sum();
    let mut lines = vec![
        Line::plain(
            t(format!("{total} messages loaded")),
            Some(t(format!("From {} to {}", day(first), day(last)))),
        ),
        Line::plain(
            t(format!(
                "{files} files · {} characters a message on average",
                letters / total
            )),
            None,
        ),
        Line::heading(tr("MOST ACTIVE")),
    ];
    let mut people: Vec<(&str, &str, usize)> = Vec::new();
    for counted in messages {
        match people
            .iter_mut()
            .find(|(sender, ..)| *sender == counted.sender)
        {
            Some(person) => {
                person.1 = &counted.name;
                person.2 += 1;
            }
            None => people.push((&counted.sender, &counted.name, 1)),
        }
    }
    people.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.1.cmp(b.1)));
    for (index, (_, name, count)) in people.iter().take(TOP).enumerate() {
        lines.push(Line::plain(
            format!("{}. {name}", index + 1),
            Some(t(format!("{count} messages · {}%", count * 100 / total))),
        ));
    }
    if people.len() > TOP {
        lines.push(Line::plain(
            t(format!("and {} more", people.len() - TOP)),
            None,
        ));
    }
    let mut hours = [0usize; 24];
    for counted in messages {
        hours[hour(counted.at).min(23)] += 1;
    }
    let most = hours.iter().copied().max().unwrap_or(0).max(1);
    const BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let bars: String = hours
        .iter()
        .map(|count| {
            if *count == 0 {
                '·'
            } else {
                BARS[(count * 7 / most).min(7)]
            }
        })
        .collect();
    let busiest = hours
        .iter()
        .enumerate()
        .max_by_key(|(at, count)| (**count, std::cmp::Reverse(*at)))
        .map_or(0, |(at, _)| at);
    lines.push(Line::heading(tr("BY HOUR")));
    lines.push(Line::plain(
        bars,
        Some("0h · 6h · 12h · 18h · 23h".to_owned()),
    ));
    lines.push(Line::plain(
        t(format!(
            "Busiest: {busiest:02}:00 to {:02}:00, {} messages",
            (busiest + 1) % 24,
            hours[busiest]
        )),
        None,
    ));
    lines
}

// ---------------------------------------------------------------------------
// Conversation Summaries and Server Hub

/// A read's state: `None` while it hasn't come.
fn read<'s>(
    state: &'s backcord_core::application::AppState,
    key: &str,
) -> Option<&'s Option<Result<serde_json::Value, String>>> {
    state.channel_extras_reads.get(key)
}

/// Someone's name in `guild`, as far as it's known.
fn person_name(state: &backcord_core::application::AppState, guild: &str, user: &str) -> String {
    state
        .discord_names
        .as_ref()
        .and_then(|names| {
            let names = names.read();
            names
                .name(guild, user)
                .or_else(|| names.user_name(user))
                .map(str::to_owned)
        })
        .unwrap_or_else(|| tr("Someone").to_owned())
}

/// Why a read failed, in words for the dialog.
fn failed(error: &str, missing: &'static str) -> String {
    if error.contains("404") || error.contains("403") || error.contains("Unknown") {
        tr(missing).to_owned()
    } else {
        t(format!("Discord didn't answer: {error}"))
    }
}

/// Conversation Summaries' rows for what came.
pub fn summary_lines(
    came: Option<&Option<Result<serde_json::Value, String>>>,
    name: impl Fn(&str) -> String,
) -> Vec<Line> {
    let body = match came {
        None | Some(None) => return vec![Line::plain(tr("Loading…"), None)],
        Some(Some(Err(error))) => {
            return vec![Line::plain(
                failed(
                    error,
                    "This channel has no summaries, or this server doesn't have them.",
                ),
                None,
            )];
        }
        Some(Some(Ok(body))) => body,
    };
    let summaries = body["summaries"].as_array().map_or(&[][..], Vec::as_slice);
    if summaries.is_empty() {
        return vec![Line::plain(
            tr("Discord has no summaries of this channel now."),
            None,
        )];
    }
    let mut lines = Vec::new();
    for summary in summaries {
        let topic = summary["topic"].as_str().unwrap_or_default();
        lines.push(Line::heading(if topic.is_empty() {
            tr("Conversation").to_owned()
        } else {
            topic.to_owned()
        }));
        let count = summary["count"].as_u64().unwrap_or(0);
        let mut people: Vec<String> = summary["people"]
            .as_array()
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .filter_map(serde_json::Value::as_str)
            .map(&name)
            .collect();
        people.dedup();
        let when = summary["start_id"]
            .as_str()
            .and_then(snowflake_ms)
            .map(local_day)
            .unwrap_or_default();
        let mut under = t(format!("{count} messages"));
        if !when.is_empty() {
            under.push_str(" · ");
            under.push_str(&when);
        }
        if !people.is_empty() {
            under.push_str(" · ");
            under.push_str(&people.join(", "));
        }
        lines.push(Line::plain(
            summary["summ_short"].as_str().unwrap_or_default(),
            Some(under),
        ));
    }
    lines
}

/// The ids of the widgets of a hub that need their data asked.
fn hydrated_widgets(space: &serde_json::Value) -> Vec<String> {
    space["widgets"]
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter(|widget| widget["requires_hydration"].as_bool().unwrap_or(false))
        .filter_map(|widget| widget["id"].as_str().map(str::to_owned))
        .collect()
}

/// The games a hub's data and its server's profile name, by id.
fn game_ids(profile: Option<&serde_json::Value>, data: Option<&serde_json::Value>) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    let mut add = |id: Option<&str>| {
        if let Some(id) = id
            && !ids.iter().any(|known| known == id)
        {
            ids.push(id.to_owned());
        }
    };
    for widget in data
        .and_then(|data| data["widgets"].as_array())
        .map_or(&[][..], Vec::as_slice)
    {
        for game in widget["data"]["games"]
            .as_array()
            .map_or(&[][..], Vec::as_slice)
        {
            add(game["application_id"].as_str());
        }
        for entry in widget["data"]["entries"]
            .as_array()
            .map_or(&[][..], Vec::as_slice)
        {
            for game in entry["application_ids"]
                .as_array()
                .map_or(&[][..], Vec::as_slice)
            {
                add(game.as_str());
            }
        }
    }
    for game in profile
        .and_then(|profile| profile["game_application_ids"].as_array())
        .map_or(&[][..], Vec::as_slice)
    {
        add(game.as_str());
    }
    ids.truncate(50);
    ids
}

/// Server Hub's next reads once the first came: its widgets' data, then
/// its games' names; nothing once the games were asked.
fn hub_follow_up(app: &mut App, guild: &str) {
    let games_key = format!("hub-games:{guild}");
    let asks = {
        let reads = &app.client.state().channel_extras_reads;
        let came = |what: &str| reads.get(&format!("hub-{what}:{guild}"));
        let ok = |what: &str| match came(what) {
            Some(Some(Ok(body))) => Some(body),
            _ => None,
        };
        let done = |what: &str| matches!(came(what), Some(Some(_)));
        if reads.contains_key(&games_key) || !done("space") || !done("profile") {
            return;
        }
        let data_key = format!("hub-data:{guild}");
        let widgets = ok("space").map(hydrated_widgets).unwrap_or_default();
        if !widgets.is_empty() && !reads.contains_key(&data_key) {
            vec![(
                data_key,
                format!(
                    "/guilds/{guild}/space/widgets/hydrate?widget_ids={}",
                    widgets.join("&widget_ids=")
                ),
            )]
        } else if widgets.is_empty() || done("data") {
            let ids = game_ids(ok("profile"), ok("data"));
            if ids.is_empty() {
                return;
            }
            vec![(
                games_key,
                format!("/applications/public?application_ids={}", ids.join(",")),
            )]
        } else {
            return;
        }
    };
    for (key, path) in asks {
        app.client.dispatch(Action::ChannelExtrasRead { key, path });
    }
}

/// Server Hub's rows for what came.
pub fn hub_lines(state: &backcord_core::application::AppState, guild: &str) -> Vec<Line> {
    let got = |what: &str| read(state, &format!("hub-{what}:{guild}"));
    let ok = |what: &str| match got(what) {
        Some(Some(Ok(body))) => Some(body),
        _ => None,
    };
    let mut lines = Vec::new();
    if let Some(profile) = ok("profile") {
        let description = profile["description"].as_str().unwrap_or_default();
        if !description.is_empty() {
            lines.push(Line::plain(description, None));
        }
        let members = profile["member_count"].as_u64();
        let online = profile["online_count"].as_u64();
        if let (Some(members), Some(online)) = (members, online) {
            lines.push(Line::plain(
                t(format!("{online} online · {members} members")),
                None,
            ));
        }
    }
    let games: HashMap<&str, &str> = ok("games")
        .and_then(serde_json::Value::as_array)
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter_map(|game| Some((game["id"].as_str()?, game["name"].as_str()?)))
        .collect();
    let game = |id: &str| {
        games
            .get(id)
            .map_or_else(|| tr("A game").to_owned(), |name| (*name).to_owned())
    };
    match got("space") {
        None | Some(None) => lines.push(Line::plain(tr("Loading…"), None)),
        Some(Some(Err(error))) => {
            lines.push(Line::plain(
                failed(error, "This server has no Server Hub."),
                None,
            ));
            // Its profile's games stand in for the hub's.
            let listed = ok("profile")
                .and_then(|profile| profile["game_application_ids"].as_array())
                .map_or(&[][..], Vec::as_slice);
            if !listed.is_empty() {
                lines.push(Line::heading(tr("GAMES")));
                for id in listed.iter().filter_map(serde_json::Value::as_str) {
                    lines.push(Line::plain(game(id), None));
                }
            }
        }
        Some(Some(Ok(space))) => {
            let data = ok("data");
            let mut widgets: Vec<&serde_json::Value> = space["widgets"]
                .as_array()
                .map_or(&[][..], Vec::as_slice)
                .iter()
                .collect();
            widgets.sort_by_key(|widget| {
                (
                    widget["position"]["column"].as_u64().unwrap_or(0),
                    widget["position"]["order"].as_u64().unwrap_or(0),
                )
            });
            if widgets.is_empty() {
                lines.push(Line::plain(tr("The hub shows nothing yet."), None));
            }
            for widget in widgets {
                let title = widget["config"]["title"]
                    .as_str()
                    .or_else(|| widget["default_title"].as_str())
                    .unwrap_or_default();
                lines.push(Line::heading(title.to_uppercase()));
                let id = widget["id"].as_str().unwrap_or_default();
                let filled = data
                    .and_then(|data| data["widgets"].as_array())
                    .and_then(|all| all.iter().find(|one| one["id"].as_str() == Some(id)))
                    .map(|one| &one["data"]);
                match widget["type"].as_str().unwrap_or_default() {
                    "leaderboard" => {
                        let entries = filled
                            .and_then(|data| data["entries"].as_array())
                            .map_or(&[][..], Vec::as_slice);
                        if entries.is_empty() {
                            lines.push(Line::plain(tr("Nobody played this week."), None));
                        }
                        for entry in entries.iter().take(TOP) {
                            let user = entry["user_id"].as_str().unwrap_or_default();
                            let seconds = entry["time_played_seconds"].as_u64().unwrap_or(0);
                            let played: Vec<String> = entry["application_ids"]
                                .as_array()
                                .map_or(&[][..], Vec::as_slice)
                                .iter()
                                .filter_map(serde_json::Value::as_str)
                                .take(3)
                                .map(game)
                                .collect();
                            let mut under = t(format!(
                                "{}h {}m played",
                                seconds / 3600,
                                seconds % 3600 / 60
                            ));
                            if !played.is_empty() {
                                under.push_str(" · ");
                                under.push_str(&played.join(", "));
                            }
                            lines.push(Line::plain(
                                format!(
                                    "{}. {}",
                                    entry["rank"].as_u64().unwrap_or(0),
                                    person_name(state, guild, user)
                                ),
                                Some(under),
                            ));
                        }
                    }
                    "popular_games" => {
                        let listed = filled
                            .and_then(|data| data["games"].as_array())
                            .map_or(&[][..], Vec::as_slice);
                        if listed.is_empty() {
                            lines.push(Line::plain(tr("No games yet."), None));
                        }
                        for one in listed {
                            let players = one["total_users"].as_u64().unwrap_or(0);
                            lines.push(Line::plain(
                                game(one["application_id"].as_str().unwrap_or_default()),
                                Some(t(format!("{players} members play it"))),
                            ));
                        }
                    }
                    _ => {
                        let words = widget["config"]["text"].as_str().unwrap_or_default();
                        lines.push(Line::plain(
                            if words.is_empty() {
                                tr("This part shows only in Discord's app.").to_owned()
                            } else {
                                words.to_owned()
                            },
                            None,
                        ));
                    }
                }
            }
        }
    }
    lines
}

// ---------------------------------------------------------------------------
// The dialog

pub fn view<'a>(state: &'a State, ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    if let Some(dialog) = crate::channel_templates::view(&state.templates, ctx) {
        return Some(dialog);
    }
    let panel = state.panel.as_ref()?;
    let theme = ctx.look.theme;
    let (title, lines) = match panel {
        Panel::Stats { title, lines } => (title.clone(), lines.clone()),
        Panel::Summaries {
            guild,
            channel,
            title,
        } => {
            // Named as the summarised channel's server has them, not the
            // open one's.
            (
                title.clone(),
                summary_lines(read(ctx.state, &format!("summaries:{channel}")), |user| {
                    person_name(ctx.state, guild, user)
                }),
            )
        }
        Panel::Hub { guild, title } => (title.clone(), hub_lines(ctx.state, guild)),
        Panel::Health { guild, title, seen } => {
            let rooms = ctx.state.rooms.iter().map(|room| &**room);
            let key = format!("{}{guild}", discord::NEWEST_MESSAGES);
            let lines = crate::channel_health::lines(
                crate::channel_health::channels(rooms, guild),
                read(ctx.state, &key),
                seen,
                backcord_core::extras::voice_watch() || backcord_core::extras::voice_stats(),
                backcord_core::clock::now_ms(),
            );
            (title.clone(), lines)
        }
    };
    let mut list = column![].spacing(6);
    for line in lines {
        let mut item = column![].spacing(2);
        item = item.push(if line.heading {
            text(line.words).size(12).font(BOLD).color(theme.secondary)
        } else {
            text(line.words).size(15).font(SEMIBOLD).color(theme.text)
        });
        if let Some(under) = line.under {
            item = item.push(text(under).size(13).color(theme.muted));
        }
        list = list.push(item);
    }
    let body: Vec<Element<'a, Message>> = vec![
        ctx.look.dialog_head(title, message(Event::Close)),
        container(crate::widgets::scroll_view(list).width(Length::Fill))
            .max_height(TALLEST)
            .into(),
        crate::dialog::buttons(vec![
            controls::action(
                theme,
                tr("Close"),
                controls::Kind::Primary,
                Some(message(Event::Close)),
            )
            .into(),
        ]),
    ];
    Some(ctx.look.framed(body, WIDTH, message(Event::Close)))
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::ModUndo(event) => crate::mod_undo::update(app, event),
        Event::Templates(event) => {
            crate::channel_templates::update(app, event);
            app.sync()
        }
        Event::Close => {
            app.channel_extras.templates.close();
            app.channel_extras.panel = None;
            // Opened again it asks again: what it showed would only stay in
            // memory, a hub's whole answers for each server looked at.
            app.client
                .app
                .state
                .channel_extras_reads
                .retain(|_, read| read.is_none());
            Task::none()
        }
        Event::Previewed(room, messages) => {
            let guild = discord::parse_room(&room).map(|(guild, _)| guild);
            let messages = messages
                .into_iter()
                .map(|(author, words, files)| {
                    let words = app.client.app.written(guild, &words);
                    let words = backcord_core::spoiler::hide(&words);
                    (author, one_line(&words, files))
                })
                .collect();
            PREVIEWS.with_borrow_mut(|previews| {
                if previews.len() >= PREVIEWS_KEPT
                    && let Some(oldest) = previews
                        .iter()
                        .min_by_key(|(_, (when, _))| *when)
                        .map(|(room, _)| room.clone())
                {
                    previews.remove(&oldest);
                }
                previews.insert(room, (Instant::now(), messages));
            });
            Task::none()
        }
        Event::SongLoaded(source, song) => {
            app.channel_extras.loading = false;
            if let Err(error) = &song {
                app.client.dispatch(Action::Notice(t(format!(
                    "Profile Music couldn't play: {error}"
                ))));
            }
            app.channel_extras.song = Some((source, song));
            let playing = music_sync(app);
            Task::batch([playing, app.sync()])
        }
    }
}

/// After each change: Server Hub's next reads, Undo Moderation Actions' bar,
/// and Profile Music.
pub fn sync(app: &mut App) -> Task<Message> {
    if let Some(Panel::Hub { guild, .. }) = &app.channel_extras.panel {
        let guild = guild.clone();
        hub_follow_up(app, &guild);
    }
    Task::batch([crate::mod_undo::sync(app), music_sync(app)])
}

// ---------------------------------------------------------------------------
// Channel Preview

/// The messages a preview shows.
fn preview_count(prefs: &Prefs) -> usize {
    plugins::text_of(prefs, plugins::PREVIEW_COUNT)
        .trim()
        .parse::<usize>()
        .unwrap_or(5)
        .clamp(1, 15)
}

/// A message's words on one line, its files said when it has no words.
fn one_line(words: &str, files: usize) -> String {
    let words: String = words.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut short: String = words.chars().take(120).collect();
    if words.chars().count() > 120 {
        short.push('…');
    }
    if short.is_empty() && files > 0 {
        return t(format!("[{files} files]"));
    }
    short
}

/// Whether the channel `id` asks before it shows its messages
/// (`age_gate.rs`), which Channel Preview leaves to it.
fn asks_first(
    state: &backcord_core::application::AppState,
    layout: &crate::layout::Layout,
    id: &str,
) -> bool {
    state
        .rooms
        .iter()
        .find(|room| room.id == id)
        .is_some_and(|room| crate::age_gate::asks(state, room, layout))
}

/// What a kept message says, or a notice's words in the server named
/// `server`, whom and what they name in place, without the author's name
/// that leads them: the preview has it on a line of its own.
fn preview_words(
    message: &backcord_core::backcord_discord::message::Message,
    server: Option<&str>,
) -> String {
    let time = |ms: u64| {
        backcord_core::clock::timestamp(i64::try_from(ms / 1000).unwrap_or_default(), 'f')
    };
    let reader = backcord_core::backcord_discord::message::Reader {
        server,
        me: None,
        time: &time,
    };
    match message.said(&message.author, None, &reader) {
        Some(line) => line
            .strip_prefix(message.author.as_str())
            .map_or(line.as_str(), str::trim_start)
            .to_owned(),
        None => message.content.clone(),
    }
}

/// The row `id` of the sidebar was pointed at: Channel Preview reads the
/// channel's kept messages, unless read a moment ago.
pub fn pointed(app: &App, id: &str) -> Task<Message> {
    let prefs = &app.layout.prefs;
    if !on(prefs, ChannelExtras::ChannelPreview)
        || app.client.state().selected.as_deref() == Some(id)
    {
        return Task::none();
    }
    let Some((guild, channel)) = discord::parse_room(id) else {
        return Task::none();
    };
    if guild == discord::DM_GUILD || asks_first(app.client.state(), &app.layout, id) {
        return Task::none();
    }
    let fresh = PREVIEWS.with_borrow(|previews| {
        previews
            .get(id)
            .is_some_and(|(when, _)| when.elapsed() < PREVIEW_FRESH)
    });
    if fresh {
        return Task::none();
    }
    let server = discord::server_id(guild);
    let server = app
        .client
        .state()
        .servers
        .iter()
        .find(|listed| listed.id == server)
        .map(|listed| listed.name.clone());
    let (room, channel, count) = (id.to_owned(), channel.to_owned(), preview_count(prefs));
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                let kept = backcord_core::backcord_discord::cache::messages(&channel);
                kept[kept.len().saturating_sub(count)..]
                    .iter()
                    .map(|message| {
                        (
                            message.author.clone(),
                            preview_words(message, server.as_deref()),
                            message.attachments.len(),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .await
            .unwrap_or_default()
        },
        move |messages| message(Event::Previewed(room, messages)),
    )
}

/// Channel Preview's card beside the pointed row `id`, once read.
pub fn preview_card<'a>(ctx: Ctx<'a>, id: &str) -> Option<Element<'a, Message>> {
    if !on(&ctx.layout.prefs, ChannelExtras::ChannelPreview)
        || ctx.state.selected.as_deref() == Some(id)
        || asks_first(ctx.state, ctx.layout, id)
    {
        return None;
    }
    let messages =
        PREVIEWS.with_borrow(|previews| previews.get(id).map(|(_, kept)| kept.clone()))?;
    let theme = ctx.look.theme;
    let mut card = column![].spacing(6).padding(12).width(280);
    if messages.is_empty() {
        card = card.push(
            text(tr("No messages kept of this channel yet."))
                .size(13)
                .color(theme.muted),
        );
    }
    for (author, words) in messages {
        card = card.push(
            column![
                text(author).size(13).font(BOLD).color(theme.text),
                text(words).size(13).color(theme.secondary),
            ]
            .spacing(1),
        );
    }
    Some(container(card).style(controls::tip_style(theme)).into())
}

// ---------------------------------------------------------------------------
// Local Roles

/// A role written in Local Roles.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LocalRole {
    pub name: String,
    pub colour: Option<u32>,
    pub second: Option<u32>,
    pub icon: Option<String>,
}

fn colour(word: &str) -> Option<u32> {
    let hex = word.strip_prefix('#')?;
    (hex.len() == 6)
        .then(|| u32::from_str_radix(hex, 16).ok())
        .flatten()
}

/// The roles as written: apart by commas, each a name, a colour as
/// `#RRGGBB`, a second for a gradient, and a last word that's no letter
/// or digit as its icon.
pub fn roles(written: &str) -> Vec<LocalRole> {
    written
        .split(',')
        .filter_map(|one| {
            let mut role = LocalRole::default();
            let mut name = Vec::new();
            let words: Vec<&str> = one.split_whitespace().collect();
            for (index, word) in words.iter().enumerate() {
                if let Some(rgb) = colour(word) {
                    if role.colour.is_none() {
                        role.colour = Some(rgb);
                    } else if role.second.is_none() {
                        role.second = Some(rgb);
                    }
                } else if index + 1 == words.len()
                    && index > 0
                    && !word.chars().any(char::is_alphanumeric)
                {
                    role.icon = Some((*word).to_owned());
                } else {
                    name.push(*word);
                }
            }
            role.name = name.join(" ");
            (!role.name.is_empty()).then_some(role)
        })
        .collect()
}

/// The server of the open channel, when it's a Discord server's.
fn open_guild(state: &backcord_core::application::AppState) -> Option<&str> {
    state
        .selected
        .as_deref()
        .and_then(discord::parse_room)
        .map(|(guild, _)| guild)
        .filter(|guild| *guild != discord::DM_GUILD)
}

/// The account's local roles in `guild`, while Local Roles is on.
pub fn local_roles(prefs: &Prefs, guild: &str) -> Vec<LocalRole> {
    if !on(prefs, ChannelExtras::LocalRoles) {
        return Vec::new();
    }
    roles(plugins::text_of(
        prefs,
        &format!("{}{guild}", plugins::ROLES),
    ))
}

/// The roles a profile shows before Discord's: the account's own, in the
/// open channel's server.
pub fn profile_roles(ctx: Ctx<'_>, own: bool) -> Vec<ProfileRole> {
    if !own {
        return Vec::new();
    }
    let Some(guild) = open_guild(ctx.state) else {
        return Vec::new();
    };
    local_roles(&ctx.layout.prefs, guild)
        .into_iter()
        .map(|role| ProfileRole {
            id: String::new(),
            name: match role.icon {
                Some(icon) => format!("{icon} {}", role.name),
                None => role.name,
            },
            color: role.colour,
        })
        .collect()
}

/// Local Roles' chips on the account's own profile, drawn as Discord's
/// roles are: a dot of its colour and its name.
pub fn role_chips<'a>(ctx: Ctx<'a>, own: bool, ink: iced::Color) -> Vec<Element<'a, Message>> {
    let faint = ctx.look.theme.faint;
    profile_roles(ctx, own)
        .into_iter()
        .map(|role| {
            let dot = role.color.map_or(faint, crate::style::hex);
            container(
                iced::widget::row![
                    container(iced::widget::Space::new())
                        .width(12)
                        .height(12)
                        .style(move |_| crate::style::rounded(dot, 6)),
                    text(role.name).size(12).font(SEMIBOLD).color(ink),
                ]
                .spacing(6)
                .align_y(iced::Alignment::Center),
            )
            .padding(iced::Padding {
                right: 8.0,
                left: 6.0,
                ..iced::Padding::ZERO
            })
            .height(24)
            .align_y(iced::Alignment::Center)
            .style(move |_| container::Style {
                border: crate::style::edge(crate::style::faded(ink, 0.2), 8.0),
                ..Default::default()
            })
            .into()
        })
        .collect()
}

/// How the account's own name looks in the open channel's server: the
/// highest local role with a colour, its second colour, and the highest
/// role's icon.
pub fn own_name(ctx: Ctx<'_>) -> Option<OwnName> {
    let guild = open_guild(ctx.state)?;
    let roles = local_roles(&ctx.layout.prefs, guild);
    if roles.is_empty() {
        return None;
    }
    let coloured = roles
        .iter()
        .find_map(|role| role.colour.map(|first| (first, role.second)));
    let icon = roles.iter().find_map(|role| role.icon.clone());
    Some((coloured, icon))
}

// ---------------------------------------------------------------------------
// Profile Music

/// Whether the account's own profile shows now.
fn own_profile_open(app: &App) -> bool {
    let profiles = &app.profiles;
    profiles.account.is_some()
        || profiles.shown.as_ref().is_some_and(|shown| shown.look.own)
        || profiles.panel.as_ref().is_some_and(|shown| shown.look.own)
}

/// Profile Music's settings as written.
fn music_settings(prefs: &Prefs) -> backcord_core::profile_music::Settings {
    let number = |key: &str, default: f32| {
        plugins::text_of(prefs, key)
            .trim()
            .replace(',', ".")
            .parse::<f32>()
            .unwrap_or(default)
    };
    let percent = number(plugins::MUSIC_VOLUME, 50.0).clamp(0.0, 100.0);
    backcord_core::profile_music::Settings {
        volume: backcord_core::sounds::gain(percent as u8),
        start: number(plugins::MUSIC_START, 0.0).max(0.0),
        fade: number(plugins::MUSIC_FADE, 1.0).clamp(0.0, 30.0),
        looping: plugins::text_of(prefs, plugins::MUSIC_LOOP) != "off",
    }
}

/// Starts or stops Profile Music as the own profile opens and closes,
/// reading the song first when it isn't yet.
fn music_sync(app: &mut App) -> Task<Message> {
    let prefs = &app.layout.prefs;
    let source = plugins::text_of(prefs, plugins::MUSIC_SOURCE)
        .trim()
        .to_owned();
    let wanted = on(prefs, ChannelExtras::ProfileMusic)
        && !source.is_empty()
        && !crate::chatwin::is_child()
        && own_profile_open(app);
    if !wanted {
        // Off, the song's samples go; one that failed is tried again the
        // next time the profile opens.
        let keeps = on(prefs, ChannelExtras::ProfileMusic)
            && matches!(app.channel_extras.song, Some((_, Ok(_))));
        app.channel_extras.playing = None;
        if !keeps {
            app.channel_extras.song = None;
        }
        return Task::none();
    }
    let settings = music_settings(prefs);
    let playing_as = format!("{source}|{settings:?}");
    if app
        .channel_extras
        .playing
        .as_ref()
        .is_some_and(|(_, started)| *started == playing_as)
    {
        return Task::none();
    }
    match &app.channel_extras.song {
        Some((read, Ok(samples))) if *read == source => {
            let speaker = app.client.state().voice.speaker.clone();
            app.channel_extras.playing = backcord_core::profile_music::Player::start(
                samples.clone(),
                settings,
                speaker.as_deref(),
            )
            .map(|player| (player, playing_as));
            Task::none()
        }
        // A song that wouldn't play isn't read again while the profile
        // stays open.
        Some((read, Err(_))) if *read == source => Task::none(),
        _ if app.channel_extras.loading => Task::none(),
        _ => {
            app.channel_extras.loading = true;
            Task::perform(load_song(source.clone()), move |song| {
                message(Event::SongLoaded(source, song))
            })
        }
    }
}

/// Reads and decodes a song: a file, or an https:// address downloaded
/// without the account.
async fn load_song(source: String) -> Result<Arc<[i16]>, String> {
    let data = if source.starts_with("https://") || source.starts_with("http://") {
        backcord_core::backcord_discord::plugin_fetch::get_up_to(source, SONG_LIMIT).await?
    } else {
        let path = source.trim_matches('"').to_owned();
        tokio::task::spawn_blocking(move || std::fs::read(path))
            .await
            .map_err(|error| error.to_string())?
            .map_err(|error| error.to_string())?
    };
    tokio::task::spawn_blocking(move || backcord_core::profile_music::decode(&data))
        .await
        .map_err(|error| error.to_string())?
        .map(Arc::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counted(sender: &str, at_hour: u64) -> Counted {
        Counted {
            sender: sender.into(),
            name: sender.to_uppercase(),
            at: at_hour * 3_600_000,
            length: 10,
            files: 1,
        }
    }

    #[test]
    fn statistics_name_the_most_active_and_the_busiest_hour() {
        let messages = [
            counted("a", 9),
            counted("b", 9),
            counted("a", 21),
            counted("a", 21),
            counted("b", 21),
        ];
        let lines = stats_lines(
            &messages,
            |ms| (ms / 3_600_000) as usize % 24,
            |_| "day".into(),
        );
        assert_eq!(lines[0].words, "5 messages loaded");
        assert_eq!(
            lines[1].words,
            "5 files · 10 characters a message on average"
        );
        assert_eq!(lines[3].words, "1. A");
        assert_eq!(lines[3].under.as_deref(), Some("3 messages · 60%"));
        assert_eq!(lines[4].words, "2. B");
        let busiest = lines.last().unwrap();
        assert_eq!(busiest.words, "Busiest: 21:00 to 22:00, 3 messages");
        assert!(
            stats_lines(&[], |_| 0, |_| String::new())[0]
                .words
                .contains("open it first")
        );
    }

    #[test]
    fn local_roles_read_names_colours_and_icons() {
        let read = roles("Owner #e74c3c 👑, VIP #9b59b6 #3498db, Just A Name, , #123456");
        assert_eq!(
            read,
            [
                LocalRole {
                    name: "Owner".into(),
                    colour: Some(0xe74c3c),
                    second: None,
                    icon: Some("👑".into()),
                },
                LocalRole {
                    name: "VIP".into(),
                    colour: Some(0x9b59b6),
                    second: Some(0x3498db),
                    icon: None,
                },
                LocalRole {
                    name: "Just A Name".into(),
                    ..LocalRole::default()
                },
            ]
        );
    }

    #[test]
    fn summaries_show_their_topic_words_and_people() {
        let body = serde_json::json!({"summaries": [{
            "topic": "Cats", "summ_short": "About cats.", "count": 3,
            "people": ["1", "2"], "start_id": "1314941815144845413"
        }]});
        let came = Some(Ok(body));
        let lines = summary_lines(Some(&came), |user| format!("user{user}"));
        assert_eq!(lines[0], Line::heading("Cats"));
        assert_eq!(lines[1].words, "About cats.");
        let under = lines[1].under.as_deref().unwrap();
        assert!(under.starts_with("3 messages · 2024-12-"), "{under}");
        assert!(under.ends_with("user1, user2"), "{under}");
        let refused = Some(Err("Discord answered 403 Forbidden".to_owned()));
        assert!(
            summary_lines(Some(&refused), |_| String::new())[0]
                .words
                .contains("no summaries")
        );
        assert_eq!(summary_lines(None, |_| String::new())[0].words, "Loading…");
    }

    #[test]
    fn a_hub_asks_for_its_widgets_and_games() {
        let space = serde_json::json!({"widgets": [
            {"id": "1", "type": "leaderboard", "requires_hydration": true},
            {"id": "2", "type": "image_text", "requires_hydration": false},
        ]});
        assert_eq!(hydrated_widgets(&space), ["1"]);
        let data = serde_json::json!({"widgets": [
            {"id": "1", "data": {"entries": [{"application_ids": ["7", "8"]}]}},
            {"id": "3", "data": {"games": [{"application_id": "8"}, {"application_id": "9"}]}},
        ]});
        let profile = serde_json::json!({"game_application_ids": ["9", "10"]});
        assert_eq!(game_ids(Some(&profile), Some(&data)), ["7", "8", "9", "10"]);
    }

    #[test]
    fn profile_music_reads_its_settings() {
        let mut prefs = Prefs::default();
        let defaults = music_settings(&prefs);
        assert!((defaults.volume - 0.25).abs() < 1e-6);
        assert_eq!(
            (defaults.start, defaults.fade, defaults.looping),
            (0.0, 1.0, true)
        );
        for (key, value) in [
            (plugins::MUSIC_VOLUME, "100"),
            (plugins::MUSIC_START, "12,5"),
            (plugins::MUSIC_FADE, "99"),
            (plugins::MUSIC_LOOP, "off"),
        ] {
            prefs.mq8b_text.insert(key.into(), value.into());
        }
        let set = music_settings(&prefs);
        assert_eq!(
            (set.volume, set.start, set.fade, set.looping),
            (1.0, 12.5, 30.0, false)
        );
    }

    /// A boost's notice showed "{server}", and one naming someone "{}".
    #[test]
    fn a_previews_notice_names_who_and_where() {
        use backcord_core::backcord_discord::message::{Message, Notice};
        let notice = |words: &str, notice| Message {
            author: "Ann".into(),
            system: Some(words.into()),
            notice: Some(notice),
            ..Message::default()
        };
        let boost = notice(
            "just boosted the server! {server} has achieved Level 1!",
            Notice::Boosted(Some(1)),
        );
        assert_eq!(
            preview_words(&boost, Some("Town")),
            "just boosted the server! Town has achieved Level 1!"
        );
        let flagged = notice("AutoMod flagged a message from {}", Notice::AutoMod);
        assert_eq!(
            preview_words(&flagged, Some("Town")),
            "AutoMod flagged a message from Ann"
        );
    }

    #[test]
    fn a_preview_line_is_short_and_says_its_files() {
        assert_eq!(one_line("  hi\n  there ", 0), "hi there");
        assert_eq!(one_line("", 2), "[2 files]");
        assert_eq!(one_line(&"x".repeat(130), 0).chars().count(), 121);
    }
}
