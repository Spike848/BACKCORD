//! Tools and windows from Testcord's list (368-391), in Plugins: Webhook
//! Send, Embed Builder, Calendar, Member Export, Message Fetch Timer,
//! Message Statistics, OBS Remote Control, Plugin Stars, Recent DM
//! Switcher, Search Utility, Socket, Surveillance and Plugin from URL. Each
//! is off unless turned on. Their switches and settings are kept in
//! `layout.json` as `tools_on` and `tools_text`, by key; what's only for
//! the moment (a key starting with `~`) isn't kept.

use std::{
    collections::HashMap,
    fmt::Write as _,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use backcord_core::backcord_discord::{live_watch, obs, webhook_send};
use backcord_core::{
    calendar, member_collect, member_profiles, message_stats, plugin_url, tool_track,
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Element, Subscription, Task,
    widget::{container, row, text},
};

use super::extras::{Card, Extra, PluginGroup};
use super::{Pref, pref};
use crate::controls::{Kind, action, choices};
use crate::settings::{Event, Page};
use crate::{app::Message, ctx::Cx, form, layout::Prefs};

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    WebhookSend,
    EmbedBuilder,
    Calendar,
    MemberExport,
    FetchTimer,
    MessageStats,
    ObsRemote,
    PluginStars,
    RecentDms,
    SearchUtility,
    Socket,
    Surveillance,
    PluginInstaller,
}

impl Tool {
    pub const ALL: [Tool; 13] = [
        Tool::WebhookSend,
        Tool::EmbedBuilder,
        Tool::Calendar,
        Tool::MemberExport,
        Tool::FetchTimer,
        Tool::MessageStats,
        Tool::ObsRemote,
        Tool::PluginStars,
        Tool::RecentDms,
        Tool::SearchUtility,
        Tool::Socket,
        Tool::Surveillance,
        Tool::PluginInstaller,
    ];

    /// Its key in `tools_on`.
    pub fn key(self) -> &'static str {
        match self {
            Tool::WebhookSend => "webhook_send",
            Tool::EmbedBuilder => "embed_builder",
            Tool::Calendar => "calendar",
            Tool::MemberExport => "member_export",
            Tool::FetchTimer => "fetch_timer",
            Tool::MessageStats => "message_stats",
            Tool::ObsRemote => "obs_remote",
            Tool::PluginStars => "plugin_stars",
            Tool::RecentDms => "recent_dms",
            Tool::SearchUtility => "search_utility",
            Tool::Socket => "socket",
            Tool::Surveillance => "surveillance",
            Tool::PluginInstaller => "plugin_installer",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Tool::WebhookSend => "Webhook Send",
            Tool::EmbedBuilder => "Embed Builder",
            Tool::Calendar => "Calendar",
            Tool::MemberExport => "Member Export",
            Tool::FetchTimer => "Message Fetch Timer",
            Tool::MessageStats => "Message Statistics",
            Tool::ObsRemote => "OBS Remote Control",
            Tool::PluginStars => "Plugin Stars",
            Tool::RecentDms => "Recent DM Switcher",
            Tool::SearchUtility => "Search Utility",
            Tool::Socket => "Socket",
            Tool::Surveillance => "Surveillance",
            Tool::PluginInstaller => "Plugin from URL",
        }
    }

    /// What it does.
    pub fn about(self) -> &'static str {
        match self {
            Tool::WebhookSend => {
                "Posts a message, with an embed if you fill one in, to a Discord webhook's address from its settings, and lists what you sent. Only the webhook's address is used: nothing of your account goes with it."
            }
            Tool::EmbedBuilder => {
                "Builds an embed from its title, text, colour, pictures, author and footer, and copies its JSON for a webhook or a bot."
            }
            Tool::Calendar => {
                "A calendar of your own in its settings: events with a note, once or every day, week, month or year, and a notification when each comes, or the minutes before it you choose."
            }
            Tool::MemberExport => {
                "Saves the open channel's member list, as far as it's loaded, to a JSON or CSV file: ids, names, avatars, roles, status, server tags and boosts; with Include profiles, bios and badges too."
            }
            Tool::FetchTimer => {
                "Beside the channel's name, how long its messages took to come when you opened it: those kept on this PC, then Discord's."
            }
            Tool::MessageStats => {
                "Counts the messages you send each day, from any of your devices: today, this week and this month, your best day, the days in a row, and a daily goal of your own."
            }
            Tool::ObsRemote => {
                "Starts and stops OBS Studio's recording and stream, or changes its scene, from its settings, through OBS's WebSocket server on this PC (OBS 28 or later)."
            }
            Tool::PluginStars => {
                "A star on each plugin's card: the plugins you star show first, under Starred."
            }
            Tool::RecentDms => {
                "Ctrl+Tab goes to the DM you had open before, and again to the one before that; Ctrl+Shift+Tab goes back. Without it, Ctrl+Tab goes round the channel tabs."
            }
            Tool::SearchUtility => {
                "One box, in its settings, to search the web, the open chat's messages or its media, or to jump to a channel or a person, with the same words."
            }
            Tool::Socket => {
                "Sends messages to the chat open from other programs on this PC: a TCP socket on 127.0.0.1 only, which takes them after your secret token."
            }
            Tool::Surveillance => {
                "A panel in its settings of what the people and servers you choose do, as Discord already tells BACKCORD: messages, edits, status, voice, typing, arrivals and departures. Kept only in memory."
            }
            Tool::PluginInstaller => {
                "Installs a custom plugin from a web address (its ZIP or its main.lua): its code shows in full first, and it's saved only if you confirm, off until you turn it on."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            Tool::FetchTimer | Tool::SearchUtility => PluginGroup::Reading,
            Tool::MessageStats | Tool::WebhookSend | Tool::EmbedBuilder => PluginGroup::Writing,
            Tool::Surveillance => PluginGroup::People,
            Tool::RecentDms | Tool::MemberExport => PluginGroup::Servers,
            Tool::Calendar
            | Tool::ObsRemote
            | Tool::PluginStars
            | Tool::Socket
            | Tool::PluginInstaller => PluginGroup::Tools,
        }
    }

    /// Whether its gear opens settings.
    fn has_settings(self) -> bool {
        !matches!(self, Tool::FetchTimer | Tool::PluginStars | Tool::RecentDms)
    }
}

/// Whether `tool` is on.
pub fn is_on(prefs: &Prefs, tool: Tool) -> bool {
    prefs.tools_on.get(tool.key()).copied().unwrap_or(false)
}

/// A setting as written.
fn text_of<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs.tools_text.get(key).map_or("", String::as_str)
}

/// A number setting, or `default` when it isn't one.
fn number(prefs: &Prefs, key: &str, default: u64) -> u64 {
    text_of(prefs, key).trim().parse().unwrap_or(default)
}

/// A port setting, or `default` when it isn't one: past 65535 too, which
/// would wrap to another port.
pub(super) fn port(prefs: &Prefs, key: &str, default: u16) -> u16 {
    text_of(prefs, key).trim().parse().unwrap_or(default)
}

/// Ids written apart by commas or spaces.
fn ids(written: &str) -> Vec<String> {
    written
        .split([',', ' ', ';', '\n'])
        .map(str::trim)
        .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
        .map(str::to_owned)
        .collect()
}

/// A setting changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(Tool, bool),
    Text(&'static str, String),
    /// Plugin Stars: a plugin's card starred, or not, by its name.
    Star(String),
    /// Calendar: the repeat chosen for the event being written, the event
    /// added, or one taken off by its id.
    CalendarRepeat(usize),
    CalendarAdd,
    CalendarRemove(u64),
    /// Message Statistics' counts forgotten.
    ClearStats,
    /// Surveillance's panel emptied.
    ClearSeen,
    /// Webhook Send's list emptied.
    ClearHistory,
    /// Socket: a new secret token.
    NewToken,
}

/// Keeps what's kept of `tools_text`: not what's only for the moment.
fn keep_text(cx: &Cx<'_>) {
    let kept: std::collections::BTreeMap<&String, &String> = cx
        .layout
        .prefs
        .tools_text
        .iter()
        .filter(|(key, _)| !key.starts_with('~'))
        .collect();
    cx.keep("tools_text", kept);
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::On(tool, on) => {
            prefs.tools_on.insert(tool.key().to_owned(), on);
            cx.keep("tools_on", &cx.layout.prefs.tools_on);
            if tool == Tool::FetchTimer {
                cx.touch();
            }
            if tool == Tool::Calendar {
                // Turned back on, it looks from then: what fell due while
                // it was off isn't sent in a burst.
                *CALENDAR_LOOKED.lock().unwrap_or_else(|p| p.into_inner()) = None;
            }
            if tool == Tool::PluginInstaller && !on {
                // Its download, come or on its way, goes with it.
                forget_download(&mut cx.layout.prefs);
            }
            if tool == Tool::MemberExport && !on && OWN_EXPORT.swap(false, Ordering::Relaxed) {
                // It asks Discord for no more; what came can still be saved.
                stop_export();
            }
        }
        Setting::Text(key, written) => {
            prefs.tools_text.insert(key.to_owned(), written);
            if !key.starts_with('~') {
                keep_text(cx);
            }
        }
        Setting::Star(name) => {
            let mut stars = stars(prefs);
            if let Some(at) = stars.iter().position(|one| *one == name) {
                stars.remove(at);
            } else {
                stars.push(name);
            }
            prefs
                .tools_text
                .insert("plugin_stars".into(), stars.join("\n"));
            keep_text(cx);
        }
        Setting::CalendarRepeat(at) => {
            prefs
                .tools_text
                .insert("~cal_repeat".into(), at.to_string());
        }
        Setting::CalendarAdd => {
            let note = calendar_add(prefs);
            prefs
                .tools_text
                .insert("~cal_status".into(), note.to_owned());
            keep_text(cx);
        }
        Setting::CalendarRemove(id) => {
            let mut events = calendar::parse(text_of(prefs, "calendar_events"));
            events.retain(|event| event.id != id);
            prefs
                .tools_text
                .insert("calendar_events".into(), calendar::to_json(&events));
            keep_text(cx);
        }
        Setting::ClearStats => message_stats::clear(),
        Setting::ClearSeen => live_watch::clear(),
        Setting::ClearHistory => {
            prefs.tools_text.remove("webhook_history");
            keep_text(cx);
        }
        Setting::NewToken => {
            prefs.tools_text.insert("socket_token".into(), new_token());
            keep_text(cx);
        }
    }
    apply(&cx.layout.prefs);
}

/// Hands Discord's side and the core what they do, as `prefs` has them.
pub fn apply(prefs: &Prefs) {
    let on = |tool| is_on(prefs, tool);
    live_watch::set(on(Tool::Surveillance).then(|| live_watch::Watch {
        people: ids(text_of(prefs, "watch_people")),
        servers: ids(text_of(prefs, "watch_servers")),
    }));
    live_watch::on_sent(on(Tool::MessageStats).then_some(message_stats::sent as fn()));
}

/// A token that can't be guessed: 32 hex digits.
fn new_token() -> String {
    backcord_core::browser_share::new_key()
}

// Plugin Stars.

/// The starred plugins' names.
fn stars(prefs: &Prefs) -> Vec<String> {
    text_of(prefs, "plugin_stars")
        .lines()
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Whether the plugin card `name` is starred, with Plugin Stars on; none
/// while it's off.
pub fn starred(prefs: &Prefs, name: &str) -> Option<bool> {
    is_on(prefs, Tool::PluginStars).then(|| {
        text_of(prefs, "plugin_stars")
            .lines()
            .any(|line| line == name)
    })
}

/// Plugin Stars' button on the card `name`.
pub fn star_message(name: &str) -> Message {
    pref(Pref::Tools(Setting::Star(name.to_owned())))
}

// Calendar.

/// Adds the event written in the dialog; what to say of it.
fn calendar_add(prefs: &mut Prefs) -> &'static str {
    let title = text_of(prefs, "~cal_title").trim().to_owned();
    if title.is_empty() {
        return "Give the event a name.";
    }
    let Some(day) = calendar::parse_day(text_of(prefs, "~cal_day")) else {
        return "Write the day as YYYY-MM-DD.";
    };
    let Some(time) = calendar::parse_time(text_of(prefs, "~cal_time")) else {
        return "Write the time as HH:MM.";
    };
    let repeat = calendar::Repeat::ALL
        .get(number(prefs, "~cal_repeat", 0) as usize)
        .copied()
        .unwrap_or_default();
    let mut events = calendar::parse(text_of(prefs, "calendar_events"));
    let id = events.iter().map(|event| event.id).max().unwrap_or(0) + 1;
    events.push(calendar::Event {
        id,
        title,
        note: text_of(prefs, "~cal_note").trim().to_owned(),
        start: day.and_time(time),
        repeat,
    });
    prefs
        .tools_text
        .insert("calendar_events".into(), calendar::to_json(&events));
    for key in ["~cal_title", "~cal_note", "~cal_time"] {
        prefs.tools_text.remove(key);
    }
    "Added."
}

/// When Calendar last looked for reminders due.
static CALENDAR_LOOKED: Mutex<Option<chrono::NaiveDateTime>> = Mutex::new(None);
/// The events it reminded of that are still to come, by id, with the time of
/// each.
static CALENDAR_TOLD: Mutex<Vec<(u64, chrono::NaiveDateTime)>> = Mutex::new(Vec::new());

/// Whether a reminder of Calendar's `events` is due at `now`, for the window
/// to be woken for ([`Job::Tick`]), looked for at `last`; with none, this was
/// the look.
fn calendar_due(
    last: &mut Option<chrono::NaiveDateTime>,
    events: &str,
    before: i64,
    now: chrono::NaiveDateTime,
    told: &[(u64, chrono::NaiveDateTime)],
) -> bool {
    let (since, next) = calendar::looked(*last, now);
    let due = !calendar::due(&calendar::parse(events), since, now, before, told).is_empty();
    if !due {
        *last = Some(next);
    }
    due
}

// Recent DM Switcher.

/// Recent DM Switcher's round: when its key was last pressed, the DMs as
/// they were then, the most recent first, and where it is (none: before
/// the first).
type Round = (Instant, Vec<String>, Option<usize>);

/// The round under way.
static ROUND: Mutex<Option<Round>> = Mutex::new(None);

/// Ctrl+Tab with Recent DM Switcher on: the DM opened before (`forward`),
/// or back the other way; none while it's off.
pub fn recent_dm(app: &crate::app::App, forward: bool) -> Option<Task<Message>> {
    if !is_on(&app.layout.prefs, Tool::RecentDms) {
        return None;
    }
    let state = app.client.state();
    let mut round = ROUND.lock().unwrap_or_else(|p| p.into_inner());
    let fresh = round
        .as_ref()
        .is_none_or(|(when, _, _)| when.elapsed() > Duration::from_millis(1500));
    if fresh {
        let direct: Vec<String> = tool_track::recent()
            .into_iter()
            .filter(|id| state.rooms.iter().any(|room| room.id == *id && room.direct))
            .collect();
        // Where the round starts: the DM open, else before the first.
        let at = (state.selected.as_deref() == direct.first().map(String::as_str)).then_some(0);
        *round = Some((Instant::now(), direct, at));
    }
    let (when, direct, at) = round.as_mut()?;
    *when = Instant::now();
    if direct.is_empty() {
        return Some(Task::none());
    }
    let next = dm_step(*at, direct.len(), forward);
    *at = Some(next);
    let room = direct.get(next)?.clone();
    Some(Task::done(Message::Side(crate::sidebar::Event::Select(
        room,
    ))))
}

/// The DM Ctrl+Tab goes to among `len`, from `at` (none: before the
/// first, so forward is the first and back the last).
fn dm_step(at: Option<usize>, len: usize, forward: bool) -> usize {
    match (at, forward) {
        (None, true) => 0,
        (None, false) => len - 1,
        (Some(at), true) => (at + 1) % len,
        (Some(at), false) => (at + len - 1) % len,
    }
}

// Message Fetch Timer.

/// What Message Fetch Timer shows beside the open channel's name.
pub fn fetch_label(ctx: crate::ctx::Ctx<'_>) -> Option<String> {
    if !is_on(&ctx.layout.prefs, Tool::FetchTimer) {
        return None;
    }
    let fetch = tool_track::fetch_time(ctx.state.selected.as_deref()?)?;
    Some(match fetch.discord {
        Some(discord) => format!("{} ms · {discord} ms", fetch.first),
        None => format!("{} ms", fetch.first),
    })
}

// Socket.

/// What a socket's line may hold, as a message.
const SOCKET_LINE: usize = 4000;
/// When Socket last sent a message: one a second at most.
static SOCKET_SENT: Mutex<Option<Instant>> = Mutex::new(None);

/// The subscriptions they need while on: Calendar's clock and Socket's
/// listener.
pub fn subscriptions(prefs: &Prefs) -> Vec<Subscription<Message>> {
    let mut subscriptions = Vec::new();
    // Member Export's progress, while members or profiles are asked for.
    if exporting() {
        subscriptions.push(export_ticks(export_count()));
    }
    if is_on(prefs, Tool::Calendar) {
        let events = text_of(prefs, "calendar_events").to_owned();
        let before = number(prefs, "calendar_remind", 0) as i64;
        subscriptions.push(
            iced::time::every(Duration::from_secs(20))
                .with((events, before))
                .filter_map(|((events, before), _)| {
                    let mut last = CALENDAR_LOOKED.lock().unwrap_or_else(|p| p.into_inner());
                    let told = CALENDAR_TOLD.lock().unwrap_or_else(|p| p.into_inner());
                    calendar_due(&mut last, &events, before, calendar::now(), &told)
                        .then_some(Message::ToolJob(Job::Tick))
                }),
        );
    }
    let token = text_of(prefs, "socket_token").trim().to_owned();
    if is_on(prefs, Tool::Socket) && listens_with(&token) {
        let port = port(prefs, "socket_port", SOCKET_PORT);
        subscriptions.push(
            Subscription::run_with((port, token), |(port, token)| listen(*port, token.clone()))
                .map(|line| Message::ToolJob(Job::Socket(line))),
        );
    }
    subscriptions
}

/// Whether `token` is one Socket and the MCP server listen with: long enough,
/// and not one that didn't open, which a copy of the settings' file says.
pub fn listens_with(token: &str) -> bool {
    token.trim().len() >= 16 && !backcord_core::backcord_discord::kept_secrets::is_sealed(token)
}

/// Socket's port unless set otherwise.
pub const SOCKET_PORT: u16 = 7171;

/// Socket's listener on 127.0.0.1:`port`: each connection's first line
/// must be `token`; each line after it is a message.
fn listen(port: u16, token: String) -> impl iced::futures::Stream<Item = String> {
    iced::stream::channel(16, async move |out| {
        // Tried until it opens: with a new token, the listener before may
        // still hold the port as this one starts.
        let mut told = false;
        let listener = loop {
            match tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
                Ok(listener) => break listener,
                Err(error) if !told => {
                    tracing::warn!(%error, port, "Socket couldn't listen yet");
                    told = true;
                }
                Err(_) => {}
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        };
        loop {
            match listener.accept().await {
                Ok((stream, _)) => {
                    tokio::spawn(connection(stream, token.clone(), out.clone()));
                }
                // One connection that failed, or too many open for now: the
                // next ones are still taken.
                Err(error) => {
                    tracing::warn!(%error, "Socket couldn't take a connection");
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
            }
        }
    })
}

/// One of Socket's connections, until it closes or says the wrong token.
async fn connection(
    stream: tokio::net::TcpStream,
    token: String,
    mut out: iced::futures::channel::mpsc::Sender<String>,
) {
    use iced::futures::SinkExt;
    let mut pending: Vec<u8> = Vec::new();
    let mut signed_in = false;
    let mut buffer = [0u8; 4096];
    loop {
        if stream.readable().await.is_err() {
            return;
        }
        let read = match stream.try_read(&mut buffer) {
            Ok(0) => return,
            Ok(read) => read,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => continue,
            Err(_) => return,
        };
        pending.extend_from_slice(&buffer[..read]);
        while let Some(end) = pending.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = pending.drain(..=end).collect();
            let line = String::from_utf8_lossy(&line)
                .trim_end_matches(['\r', '\n'])
                .to_owned();
            if !signed_in {
                if line.trim() != token {
                    stream.try_write(b"wrong token\n").ok();
                    return;
                }
                signed_in = true;
                stream.try_write(b"ok\n").ok();
                continue;
            }
            if line.trim().is_empty() {
                continue;
            }
            let line: String = line.chars().take(SOCKET_LINE).collect();
            if out.send(line.replace("\\n", "\n")).await.is_err() {
                return;
            }
        }
        if pending.len() > SOCKET_LINE * 4 {
            return;
        }
    }
}

// The jobs.

/// What one of them does beyond a setting: a request, a file, a tick.
#[derive(Clone, Debug)]
pub enum Job {
    /// Webhook Send's Send, and how it went.
    SendWebhook,
    WebhookSent(Result<(), String>),
    /// Member Export's Export; Stop for Include profiles, its progress
    /// shown again, and the members to save.
    ExportMembers,
    /// Every member of the server collected, or why not.
    MembersCollected(Box<Collection>),
    StopProfiles,
    Progress,
    SaveMembers(Box<MembersOut>),
    /// OBS Remote Control: an ask, and OBS's answer.
    Obs(obs::Ask),
    ObsAnswered(Result<String, String>),
    /// Plugin from URL: the download, what came, and Install.
    FetchPlugin,
    /// The address it was asked of, and what came.
    PluginFetched(String, Result<plugin_url::Fetched, String>),
    /// Another page of its code, from 0.
    PluginPage(usize),
    InstallPlugin,
    PluginInstalled(Result<String, String>),
    /// Plugin from URL's Cancel: the download is let go, the dialog empty.
    CancelPlugin,
    /// Search Utility: the words searched where, by its place in
    /// [`SEARCH_PLACES`].
    Search(usize),
    /// Calendar's clock.
    Tick,
    /// A message from Socket for the chat open.
    Socket(String),
}

/// Member Export's collection of a server's members, done: where from,
/// and whether profiles are asked for next.
#[derive(Clone, Debug)]
pub struct Collection {
    guild: String,
    place: String,
    with_profiles: bool,
    collected: Result<member_collect::Collected, String>,
}

/// How far Member Export got: the members found, of about how many, and the
/// profiles done, of how many.
pub(crate) type ExportCount = (Option<(usize, Option<u64>)>, Option<(usize, usize)>);

fn export_count() -> ExportCount {
    (member_collect::progress(), member_profiles::progress())
}

/// Its progress, looked at twice a second: the window, which shows `shown`,
/// is woken once it's something else.
pub(crate) fn export_ticks(shown: ExportCount) -> Subscription<Message> {
    iced::time::every(Duration::from_millis(500))
        .with(shown)
        .filter_map(|(shown, _)| {
            (export_count() != shown).then_some(Message::ToolJob(Job::Progress))
        })
}

/// Whether Member Export is asking for members or profiles.
pub fn exporting() -> bool {
    member_collect::progress().is_some() || member_profiles::progress().is_some()
}

/// What a collection found, against the server's count, and why some may
/// be missing.
pub fn collected_report(collected: &member_collect::Collected) -> String {
    let found = collected.members.len();
    let mut words = vec![match collected.total {
        Some(total) => t(format!("Found {found} members of about {total}.")),
        None => t(format!("Found {found} members.")),
    }];
    let gap = collected.gap();
    if !collected.finished {
        words.push(tr("Stopped before the end: export again to carry on from there.").to_owned());
    } else if gap > 0 && collected.by_name {
        words.push(t(format!(
            "{gap} not found: without Manage Server, Kick, Ban or Manage Roles, Discord searches members only by name and hides some from non-moderators, and its count is approximate."
        )));
    } else if gap > 0 {
        words.push(t(format!(
            "{gap} not listed: Discord's count is approximate and counts members who haven't finished joining."
        )));
    }
    if collected.missed > 0 {
        let missed = collected.missed;
        words.push(t(format!("{missed} searches went unanswered.")));
    }
    words.join(" ")
}

/// Exports `members` of `place`: with their profiles asked for first,
/// when chosen, then saved.
fn export_members(
    members: Vec<backcord_core::chat::ChatMember>,
    place: String,
    guild: Option<String>,
    with_profiles: bool,
) -> Task<Message> {
    if !with_profiles {
        return Task::done(Message::ToolJob(Job::SaveMembers(Box::new(MembersOut {
            members,
            place,
            profiles: None,
            guild,
            report: None,
        }))));
    }
    let users: Vec<String> = members
        .iter()
        .filter(|member| !member.bot)
        .map(|member| member.id.clone())
        .collect();
    Task::perform(
        member_profiles::fetch(users, guild.clone()),
        move |profiles| {
            Message::ToolJob(Job::SaveMembers(Box::new(MembersOut {
                members,
                place,
                profiles: Some(profiles),
                guild,
                report: None,
            })))
        },
    )
}

/// A collection's progress: "N of ~M", the server's count.
pub fn members_found(found: usize, total: Option<u64>) -> String {
    match total {
        Some(total) => t(format!("Members: {found} of ~{total}")),
        None => t(format!("Members: {found}")),
    }
}

/// Plugin from URL's download, until it's installed or let go.
static FETCHED: Mutex<Option<plugin_url::Fetched>> = Mutex::new(None);

/// Lets go of Plugin from URL's download, and of one on its way.
fn forget_download(prefs: &mut Prefs) {
    *FETCHED.lock().unwrap_or_else(|p| p.into_inner()) = None;
    for key in [
        "~plugin_url",
        "~plugin_fetching",
        "~plugin_status",
        "~plugin_page",
    ] {
        prefs.tools_text.remove(key);
    }
}

/// Whether what [`exporting`] says goes on is Member Export's own: Backy
/// Scanner asks through the same two, and isn't its to stop.
static OWN_EXPORT: AtomicBool = AtomicBool::new(false);

fn stop_export() {
    member_collect::stop();
    member_profiles::stop();
}

/// Where Search Utility searches.
pub const SEARCH_PLACES: [&str; 5] = [
    "Search the Web",
    "Search Messages",
    "Search Media",
    "Jump to a Channel",
    "Wikipedia",
];

fn notice(words: impl Into<String>) -> Task<Message> {
    Task::done(Message::RiskyNotice(t(words.into())))
}

/// Notes `status` for one of the dialogs.
fn status(app: &mut crate::app::App, key: &str, words: String) {
    app.layout.prefs.tools_text.insert(key.to_owned(), words);
}

pub fn run_job(app: &mut crate::app::App, job: Job) -> Task<Message> {
    let prefs = &app.layout.prefs;
    match job {
        Job::SendWebhook => {
            if !is_on(prefs, Tool::WebhookSend) {
                return Task::none();
            }
            // One going already: a double click doesn't post it twice.
            if text_of(prefs, "~webhook_status") == tr("Sending...") {
                return Task::none();
            }
            let address = text_of(prefs, "webhook_url").trim().to_owned();
            let going = text_of(prefs, "~webhook_content").to_owned();
            let post = webhook_send::Post {
                content: text_of(prefs, "~webhook_content").to_owned(),
                username: text_of(prefs, "webhook_username").to_owned(),
                avatar_url: text_of(prefs, "webhook_avatar").to_owned(),
                embed: embed(prefs),
            };
            status(app, "~webhook_going", going);
            status(app, "~webhook_status", tr("Sending...").to_owned());
            Task::perform(webhook_send::send(address, post), |done| {
                Message::ToolJob(Job::WebhookSent(done))
            })
        }
        Job::WebhookSent(done) => match done {
            Ok(()) => {
                let prefs = &mut app.layout.prefs;
                let address = text_of(prefs, "webhook_url").to_owned();
                let gone = prefs
                    .tools_text
                    .remove("~webhook_going")
                    .unwrap_or_default();
                let content = gone.trim().to_owned();
                let title = text_of(prefs, "embed_title").trim().to_owned();
                let what = if content.is_empty() { title } else { content };
                let mut history: Vec<(u64, String, String)> =
                    serde_json::from_str(text_of(prefs, "webhook_history")).unwrap_or_default();
                history.insert(
                    0,
                    (
                        backcord_core::clock::now_ms(),
                        webhook_send::webhook_id(&address).unwrap_or_default(),
                        what.chars().take(140).collect(),
                    ),
                );
                history.truncate(30);
                prefs.tools_text.insert(
                    "webhook_history".into(),
                    serde_json::to_string(&history).unwrap_or_default(),
                );
                // What was written since stays.
                if text_of(prefs, "~webhook_content") == gone {
                    prefs.tools_text.remove("~webhook_content");
                }
                status(app, "~webhook_status", tr("Sent.").to_owned());
                let cx = crate::ctx::cx!(app);
                keep_text(&cx);
                notice("Sent to the webhook.")
            }
            Err(why) => {
                status(app, "~webhook_status", t(&why));
                notice(why)
            }
        },
        Job::ExportMembers => {
            if !is_on(prefs, Tool::MemberExport) || exporting() {
                return Task::none();
            }
            let with_profiles = !text_of(prefs, "member_export_profiles").is_empty();
            let state = app.client.state();
            let room = state.selected.clone().unwrap_or_default();
            let guild = backcord_core::discord::parse_room(&room)
                .map(|(guild, channel)| (guild.to_owned(), channel.to_owned()))
                .filter(|(guild, _)| guild.bytes().all(|b| b.is_ascii_digit()));
            // A server's: every member this account can get, not only the
            // member list's loaded rows.
            if let Some((guild, channel)) = guild {
                let server = backcord_core::discord::server_id(&guild);
                let place = state
                    .servers
                    .iter()
                    .find(|known| known.id == server)
                    .map(|server| server.name.clone())
                    .unwrap_or_default();
                status(app, "~member_export_status", String::new());
                OWN_EXPORT.store(true, Ordering::Relaxed);
                return Task::perform(
                    member_collect::collect(guild.clone(), Some(channel)),
                    move |collected| {
                        Message::ToolJob(Job::MembersCollected(Box::new(Collection {
                            guild,
                            place,
                            with_profiles,
                            collected,
                        })))
                    },
                );
            }
            let Some(Ok(members)) = state.members.clone() else {
                return notice("Open a channel whose member list has loaded first.");
            };
            let place = state
                .rooms
                .iter()
                .find(|known| known.id == room)
                .map(|room| room.name.clone())
                .unwrap_or_default();
            OWN_EXPORT.store(true, Ordering::Relaxed);
            export_members(members.to_vec(), place, None, with_profiles)
        }
        Job::MembersCollected(collection) => {
            let Collection {
                guild,
                place,
                with_profiles,
                collected,
            } = *collection;
            // Stopped, or turned off, it doesn't go on to ask for every
            // profile.
            let mut with_profiles = with_profiles && is_on(prefs, Tool::MemberExport);
            let (members, words) = match collected {
                Ok(collected) => {
                    let words = collected_report(&collected);
                    with_profiles &= collected.finished;
                    (collected.members, words)
                }
                // Not connected: the member list's loaded rows, as before.
                Err(why) => {
                    let state = app.client.state();
                    // The members listed are the open channel's: another
                    // server's, once that one is left.
                    let here = state
                        .selected
                        .as_deref()
                        .and_then(backcord_core::discord::parse_room)
                        .is_some_and(|(open, _)| open == guild);
                    match state.members.clone() {
                        Some(Ok(members)) if here => (
                            members.to_vec(),
                            t(format!("Couldn't collect every member: {why}")),
                        ),
                        _ => {
                            OWN_EXPORT.store(false, Ordering::Relaxed);
                            return notice(t(format!("Couldn't collect every member: {why}")));
                        }
                    }
                }
            };
            status(app, "~member_export_status", words);
            export_members(members, place, Some(guild), with_profiles)
        }
        Job::StopProfiles => {
            stop_export();
            Task::none()
        }
        Job::Progress => Task::none(),
        Job::SaveMembers(out) => {
            OWN_EXPORT.store(false, Ordering::Relaxed);
            let json = out.json();
            let csv = members_csv(&out.members, out.profiles.as_ref(), out.guild.as_deref());
            let MembersOut { members, place, .. } = *out;
            let count = members.len();
            Task::perform(
                async move {
                    let file = crate::file_dialog::new()
                        .set_title(tr("Export Members"))
                        .set_file_name(format!("members-{}.json", file_safe(&place)))
                        .add_filter("JSON", &["json"])
                        .add_filter("CSV", &["csv"])
                        .save_file()
                        .await?;
                    let path = file.path().to_owned();
                    let csv_chosen = path
                        .extension()
                        .is_some_and(|extension| extension.eq_ignore_ascii_case("csv"));
                    Some(
                        tokio::task::spawn_blocking(move || {
                            crate::small_tools::write_whole(
                                &path,
                                if csv_chosen { csv } else { json },
                            )
                        })
                        .await
                        .map_err(|error| error.to_string())
                        .and_then(|done| done.map_err(|error| error.to_string())),
                    )
                },
                move |done| {
                    Message::RiskyNotice(match done {
                        // Cancelled: an empty notice would show an empty banner.
                        None => return Message::Nothing,
                        Some(Ok(())) => t(format!("Saved {count} members.")),
                        Some(Err(why)) => t(format!("Couldn't save the file: {why}")),
                    })
                },
            )
        }
        Job::Obs(ask) => {
            if !is_on(prefs, Tool::ObsRemote) {
                return Task::none();
            }
            let port = port(prefs, "obs_port", obs::DEFAULT_PORT);
            let password = text_of(prefs, "obs_password").to_owned();
            status(app, "~obs_status", tr("Asking OBS...").to_owned());
            Task::perform(obs::ask(port, password, ask), |done| {
                Message::ToolJob(Job::ObsAnswered(done))
            })
        }
        Job::ObsAnswered(done) => {
            let words = t(done.unwrap_or_else(|why| why));
            status(app, "~obs_status", words.clone());
            Task::done(Message::RiskyNotice(words))
        }
        Job::FetchPlugin => {
            if !is_on(prefs, Tool::PluginInstaller) {
                return Task::none();
            }
            let address = text_of(prefs, "~plugin_url").trim().to_owned();
            if address.is_empty() {
                return Task::none();
            }
            *FETCHED.lock().unwrap_or_else(|p| p.into_inner()) = None;
            app.layout.prefs.tools_text.remove("~plugin_page");
            status(app, "~plugin_status", tr("Downloading...").to_owned());
            status(app, "~plugin_fetching", address.clone());
            Task::perform(plugin_url::fetch(address.clone()), move |done| {
                Message::ToolJob(Job::PluginFetched(address, done))
            })
        }
        Job::PluginFetched(address, done) => {
            // Cancelled, or another asked for since.
            if text_of(prefs, "~plugin_fetching") != address {
                return Task::none();
            }
            app.layout.prefs.tools_text.remove("~plugin_fetching");
            match done {
                Ok(fetched) => {
                    status(
                        app,
                        "~plugin_status",
                        tr("Read it all before installing it: a plugin runs with the permissions it asks for once you turn it on.").to_owned(),
                    );
                    *FETCHED.lock().unwrap_or_else(|p| p.into_inner()) = Some(fetched);
                }
                Err(why) => status(app, "~plugin_status", t(why)),
            }
            app.sync()
        }
        Job::PluginPage(page) => {
            status(app, "~plugin_page", page.to_string());
            app.sync()
        }
        Job::InstallPlugin => {
            if !is_on(prefs, Tool::PluginInstaller) {
                return Task::none();
            }
            let Some(fetched) = FETCHED.lock().unwrap_or_else(|p| p.into_inner()).take() else {
                return Task::none();
            };
            status(
                app,
                "~plugin_status",
                tr("Installing the plugin...").to_owned(),
            );
            app.layout.prefs.tools_text.remove("~plugin_url");
            // It unpacks and copies files: not on the window's thread.
            Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || plugin_url::install(&fetched))
                        .await
                        .unwrap_or_else(|error| Err(error.to_string()))
                },
                |done| Message::ToolJob(Job::PluginInstalled(done)),
            )
        }
        Job::PluginInstalled(done) => {
            let words = match done {
                Ok(id) => t(format!("Installed {id}: turn it on in Custom Plugins.")),
                Err(why) => t(why),
            };
            // Another download asked for meanwhile keeps its own words.
            if text_of(prefs, "~plugin_status") == tr("Installing the plugin...") {
                status(app, "~plugin_status", words.clone());
            }
            Task::done(Message::RiskyNotice(words))
        }
        Job::CancelPlugin => {
            forget_download(&mut app.layout.prefs);
            app.sync()
        }
        Job::Search(place) => {
            if !is_on(prefs, Tool::SearchUtility) {
                return Task::none();
            }
            let words = text_of(prefs, "~search_words").trim().to_owned();
            if words.is_empty() {
                return Task::none();
            }
            let close = Task::done(Message::Settings(Event::Close));
            match place {
                0 | 4 => {
                    let page = if place == 0 { 0 } else { 1 };
                    crate::browser::open(&backcord_core::tweaks::search_page(page, &words));
                    Task::none()
                }
                1 | 2 => {
                    let query = if place == 2 {
                        format!("{words} has:image")
                    } else {
                        words
                    };
                    close.chain(Task::batch([
                        Task::done(Message::Search(crate::search::Event::Text(query))),
                        Task::done(Message::Search(crate::search::Event::Search)),
                    ]))
                }
                _ => close.chain(Task::batch([
                    Task::done(Message::Switcher(crate::switcher::Event::Toggle)),
                    Task::done(Message::Switcher(crate::switcher::Event::Search(words))),
                ])),
            }
        }
        Job::Tick => {
            if !is_on(prefs, Tool::Calendar) {
                return Task::none();
            }
            let now = calendar::now();
            let since = {
                let mut last = CALENDAR_LOOKED.lock().unwrap_or_else(|p| p.into_inner());
                let (since, next) = calendar::looked(*last, now);
                *last = Some(next);
                since
            };
            let events = calendar::parse(text_of(prefs, "calendar_events"));
            let before = number(prefs, "calendar_remind", 0) as i64;
            let due = {
                let mut told = CALENDAR_TOLD.lock().unwrap_or_else(|p| p.into_inner());
                let due = calendar::due(&events, since, now, before, &told);
                told.retain(|(_, when)| *when > since);
                told.extend(due.iter().map(|(when, event)| (event.id, *when)));
                due
            };
            for (when, event) in due {
                let body = if event.note.is_empty() {
                    when.format("%Y-%m-%d %H:%M").to_string()
                } else {
                    format!("{} · {}", when.format("%Y-%m-%d %H:%M"), event.note)
                };
                app.client.notify(backcord_core::chat::Alert {
                    room: String::new(),
                    title: event.title.clone(),
                    body,
                    picture: None,
                    call: false,
                    mention: false,
                    relationship: false,
                    friend: None,
                    event: true,
                    notice: None,
                    english_body: false,
                });
            }
            Task::none()
        }
        Job::Socket(line) => {
            if !is_on(prefs, Tool::Socket) || app.lock.locked {
                return Task::none();
            }
            {
                let mut sent = SOCKET_SENT.lock().unwrap_or_else(|p| p.into_inner());
                if sent.is_some_and(|when| when.elapsed() < Duration::from_secs(1)) {
                    return Task::none();
                }
                *sent = Some(Instant::now());
            }
            let Some(room) = app.client.state().selected.clone() else {
                return Task::none();
            };
            app.client
                .dispatch(backcord_core::application::Action::ReplyFromNotification {
                    room,
                    text: line,
                });
            app.sync()
        }
    }
}

/// The embed as the fields have it.
fn embed(prefs: &Prefs) -> webhook_send::Embed {
    let field = |key| text_of(prefs, key).to_owned();
    webhook_send::Embed {
        title: field("embed_title"),
        description: field("embed_description"),
        url: field("embed_url"),
        color: field("embed_color"),
        author: field("embed_author"),
        footer: field("embed_footer"),
        image: field("embed_image"),
        thumbnail: field("embed_thumbnail"),
    }
}

/// A name fit for a file's.
fn file_safe(name: &str) -> String {
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let safe = safe.trim_matches('-');
    if safe.is_empty() {
        "channel".into()
    } else {
        safe.to_owned()
    }
}

/// Member Export's members, with their profiles when Include profiles
/// asked for them, and their server's id, to save.
#[derive(Clone, Debug)]
pub struct MembersOut {
    members: Vec<backcord_core::chat::ChatMember>,
    place: String,
    profiles: Option<HashMap<String, member_profiles::Profile>>,
    guild: Option<String>,
    /// How many of the server's members were found, as said when they
    /// were collected.
    report: Option<String>,
}

impl MembersOut {
    /// With what was said of how many were found.
    pub fn reporting(mut self, report: String) -> Self {
        self.report = Some(report);
        self
    }

    /// What was said of how many were found, if anything.
    pub fn report(&self) -> Option<&str> {
        self.report.as_deref()
    }

    /// `members` of `place`, the server `guild`, with their `profiles`, as
    /// Backy Scanner's Export and analyse hands them over.
    pub fn new(
        members: Vec<backcord_core::chat::ChatMember>,
        place: String,
        profiles: Option<HashMap<String, member_profiles::Profile>>,
        guild: Option<String>,
    ) -> Self {
        Self {
            members,
            place,
            profiles,
            guild,
            report: None,
        }
    }

    /// Where they're from: the channel's or server's name.
    pub fn place(&self) -> &str {
        &self.place
    }

    /// The JSON file Member Export saves of them, which Backy Scanner reads
    /// back in.
    pub fn json(&self) -> String {
        members_json(&self.members, self.profiles.as_ref(), self.guild.as_deref())
    }
}

/// What Member Export saves of each member, with its server's id: with
/// `profiles`, their bio and badges too, and the servers (by id) and
/// friends (id and name) they share with this account.
fn member_fields(
    member: &backcord_core::chat::ChatMember,
    profiles: Option<&HashMap<String, member_profiles::Profile>>,
    guild: Option<&str>,
) -> serde_json::Value {
    let mut fields = serde_json::json!({
        "id": member.id,
        "server_id": guild,
        "username": member.username,
        "display_name": member.name,
        "bot": member.bot,
        "avatar": member.avatar,
        "group": member.group,
        "roles": member.roles.to_vec(),
        "colour": member.color.map(|colour| format!("#{colour:06x}")),
        "status": member.presence.map(|presence| format!("{presence:?}").to_lowercase()),
        "activity": member.activity,
        "server_tag": member.tag.as_ref().map(|tag| tag.text.to_string()),
        "boosting_since": member.boosting_since,
        "timed_out_until": member.timed_out_until,
    });
    if let Some(profiles) = profiles {
        let profile = profiles.get(&member.id);
        fields["bio"] = serde_json::json!(profile.map(|profile| profile.bio.clone()));
        fields["badges"] = serde_json::json!(
            profile
                .map(|profile| profile.badges.clone())
                .unwrap_or_default()
        );
        // Null for a member whose profile didn't come: nothing known, not
        // nothing shared.
        fields["mutual_servers"] =
            serde_json::json!(profile.map(|profile| &profile.mutual_servers));
        fields["mutual_friends"] = serde_json::json!(profile.map(|profile| {
            profile
                .mutual_friends
                .iter()
                .map(|(id, name)| serde_json::json!({ "id": id, "name": name }))
                .collect::<Vec<_>>()
        }));
    }
    fields
}

fn members_json(
    members: &[backcord_core::chat::ChatMember],
    profiles: Option<&HashMap<String, member_profiles::Profile>>,
    guild: Option<&str>,
) -> String {
    let list: Vec<serde_json::Value> = members
        .iter()
        .map(|member| member_fields(member, profiles, guild))
        .collect();
    serde_json::to_string_pretty(&list).unwrap_or_default()
}

fn members_csv(
    members: &[backcord_core::chat::ChatMember],
    profiles: Option<&HashMap<String, member_profiles::Profile>>,
    guild: Option<&str>,
) -> String {
    let mut columns = vec![
        "id",
        "server_id",
        "username",
        "display_name",
        "bot",
        "avatar",
        "group",
        "roles",
        "status",
        "server_tag",
        "boosting_since",
    ];
    if profiles.is_some() {
        columns.extend(["bio", "badges", "mutual_servers"]);
    }
    let mut csv = columns.join(",");
    csv.push('\n');
    for member in members {
        let fields = member_fields(member, profiles, guild);
        let line: Vec<String> = columns
            .iter()
            .map(|column| csv_cell(&fields[*column]))
            .collect();
        csv.push_str(&line.join(","));
        csv.push('\n');
    }
    csv
}

/// A CSV cell for `value`: a list's items apart by spaces, quoted when it
/// has a comma, a quote or a line break.
fn csv_cell(value: &serde_json::Value) -> String {
    let plain = match value {
        serde_json::Value::Null => String::new(),
        // Read as a formula by a spreadsheet: ' keeps it text.
        serde_json::Value::String(text) if text.starts_with(['=', '+', '-', '@', '\t', '\r']) => {
            format!("'{text}")
        }
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Array(list) => list
            .iter()
            .filter_map(serde_json::Value::as_str)
            .collect::<Vec<_>>()
            .join(" "),
        other => other.to_string(),
    };
    if plain.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", plain.replace('"', "\"\""))
    } else {
        plain
    }
}

// Their cards and dialogs.

/// A field of a dialog: its key in `tools_text`, what it shows empty.
fn field<'a>(
    theme: &crate::theme::Theme,
    prefs: &'a Prefs,
    key: &'static str,
    example: &'static str,
) -> iced::widget::TextInput<'a, Message> {
    form::field(theme, key, tr(example), text_of(prefs, key))
        .on_input(move |typed| pref(Pref::Tools(Setting::Text(key, typed))))
}

impl<'a> Page<'a> {
    /// Their cards.
    pub(super) fn tool_cards(self) -> Vec<Option<Card<'a>>> {
        let prefs = &self.cx.layout.prefs;
        Tool::ALL
            .iter()
            .map(|tool| {
                let on = is_on(prefs, *tool);
                self.plugin(
                    tr(tool.name()),
                    tr(tool.about()),
                    on,
                    Pref::Tools(Setting::On(*tool, !on)),
                    tool.has_settings().then_some(Extra::Tool(*tool)),
                )
            })
            .collect()
    }

    /// One's settings, as its dialog shows them.
    pub(super) fn tool_extra(
        self,
        tool: Tool,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let on = is_on(prefs, tool);
        let job = |job: Job| on.then_some(Message::ToolJob(job));
        let set = |setting: Setting| pref(Pref::Tools(setting));
        let small = |words: String| -> Element<'a, Message> {
            text(words).size(13).color(theme.secondary).into()
        };
        let mut options: Vec<Element<'a, Message>> = Vec::new();
        if !on {
            options.push(form::note(theme, tr("Turn it on to use this.")));
        }
        let embed_fields = |options: &mut Vec<Element<'a, Message>>| {
            options.push(form::heading(theme, tr("EMBED")));
            for (key, example) in [
                ("embed_title", "Title"),
                ("embed_description", "Text (\\n starts a new line)"),
                ("embed_url", "Title's link"),
                ("embed_color", "Colour, as #5865f2"),
                ("embed_author", "Author"),
                ("embed_footer", "Footer"),
                ("embed_image", "Picture's address"),
                ("embed_thumbnail", "Thumbnail's address"),
            ] {
                options.push(field(theme, prefs, key, example).into());
            }
        };
        match tool {
            Tool::WebhookSend => {
                options.push(form::heading(theme, tr("WEBHOOK")));
                options.push(
                    field(
                        theme,
                        prefs,
                        "webhook_url",
                        "https://discord.com/api/webhooks/...",
                    )
                    .secure(true)
                    .into(),
                );
                options.push(form::note(
                    theme,
                    tr("A channel's Integrations › Webhooks › Copy Webhook URL. It's kept on this PC."),
                ));
                options.push(
                    field(
                        theme,
                        prefs,
                        "webhook_username",
                        "Name to post as (optional)",
                    )
                    .into(),
                );
                options.push(
                    field(
                        theme,
                        prefs,
                        "webhook_avatar",
                        "Avatar's address (optional)",
                    )
                    .into(),
                );
                options.push(form::heading(theme, tr("MESSAGE")));
                options.push(
                    field(
                        theme,
                        prefs,
                        "~webhook_content",
                        "Message (\\n starts a new line)",
                    )
                    .into(),
                );
                embed_fields(&mut options);
                let ready = webhook_send::valid_webhook(text_of(prefs, "webhook_url"));
                options.push(
                    action(
                        theme,
                        tr("Send"),
                        Kind::Primary,
                        job(Job::SendWebhook).filter(|_| ready),
                    )
                    .into(),
                );
                let said = text_of(prefs, "~webhook_status");
                if !said.is_empty() {
                    options.push(small(said.to_owned()));
                }
                options.push(form::heading(theme, tr("SENT")));
                let history: Vec<(u64, String, String)> =
                    serde_json::from_str(text_of(prefs, "webhook_history")).unwrap_or_default();
                if history.is_empty() {
                    options.push(form::note(theme, tr("Nothing sent yet.")));
                }
                for (at, hook, what) in history {
                    let when =
                        backcord_core::clock::timestamp(i64::try_from(at / 1000).unwrap_or(0), 'f');
                    options.push(small(format!("{when} · {hook} · {what}")));
                }
                options.push(
                    action(
                        theme,
                        tr("Clear the List"),
                        Kind::Plain,
                        Some(set(Setting::ClearHistory)),
                    )
                    .into(),
                );
            }
            Tool::EmbedBuilder => {
                embed_fields(&mut options);
                let built = embed(prefs);
                let json =
                    serde_json::to_string_pretty(&serde_json::json!({ "embeds": [built.json()] }))
                        .unwrap_or_default();
                options.push(form::heading(theme, tr("JSON")));
                options.push(
                    container(text(json.clone()).size(12).color(theme.text))
                        .padding(10)
                        .style(move |_| crate::style::rounded(theme.sunken, 6))
                        .into(),
                );
                options.push(form::buttons([
                    action(
                        theme,
                        tr("Copy JSON"),
                        Kind::Primary,
                        (!built.is_empty())
                            .then(|| Message::Settings(Event::CopyText(json, "Copied"))),
                    )
                    .into(),
                    action(
                        theme,
                        tr("Copy Embed Only"),
                        Kind::Plain,
                        (!built.is_empty()).then(|| {
                            Message::Settings(Event::CopyText(
                                serde_json::to_string_pretty(&built.json()).unwrap_or_default(),
                                "Copied",
                            ))
                        }),
                    )
                    .into(),
                ]));
            }
            Tool::Calendar => {
                options.push(form::heading(theme, tr("NEW EVENT")));
                options.push(field(theme, prefs, "~cal_title", "Name").into());
                let today = calendar::now().format("%Y-%m-%d").to_string();
                options.push(
                    form::field(theme, "~cal_day", "YYYY-MM-DD", text_of(prefs, "~cal_day"))
                        .on_input(|typed| pref(Pref::Tools(Setting::Text("~cal_day", typed))))
                        .into(),
                );
                options.push(small(t(format!("Today is {today}."))));
                options.push(
                    field(theme, prefs, "~cal_time", "Time, as HH:MM (9:00 if empty)").into(),
                );
                options.push(field(theme, prefs, "~cal_note", "Note (optional)").into());
                let repeat = number(prefs, "~cal_repeat", 0) as usize;
                options.push(choices(
                    theme,
                    &calendar::Repeat::ALL.map(|repeat| tr(repeat.name())),
                    repeat.min(calendar::Repeat::ALL.len() - 1),
                    move |at| set(Setting::CalendarRepeat(at)),
                ));
                options.push(
                    action(
                        theme,
                        tr("Add Event"),
                        Kind::Primary,
                        Some(set(Setting::CalendarAdd)),
                    )
                    .into(),
                );
                let said = text_of(prefs, "~cal_status");
                if !said.is_empty() {
                    options.push(small(t(said)));
                }
                options.push(form::heading(theme, tr("REMIND ME")));
                options.push(
                    field(
                        theme,
                        prefs,
                        "calendar_remind",
                        "Minutes before (0: when it starts)",
                    )
                    .into(),
                );
                options.push(form::heading(theme, tr("COMING UP")));
                let events = calendar::parse(text_of(prefs, "calendar_events"));
                let coming = calendar::upcoming(&events, calendar::now(), 15);
                if coming.is_empty() {
                    options.push(form::note(theme, tr("Nothing on the calendar.")));
                }
                for (when, event) in coming {
                    let mut words =
                        format!("{} · {}", when.format("%a %Y-%m-%d %H:%M"), event.title);
                    if event.repeat != calendar::Repeat::Once {
                        write!(words, " ({})", tr(event.repeat.name())).ok();
                    }
                    if !event.note.is_empty() {
                        write!(words, " — {}", event.note).ok();
                    }
                    options.push(
                        row![
                            text(words)
                                .size(14)
                                .color(theme.text)
                                .width(iced::Length::Fill),
                            action(
                                theme,
                                tr("Remove"),
                                Kind::Plain,
                                Some(set(Setting::CalendarRemove(event.id)))
                            ),
                        ]
                        .spacing(8)
                        .align_y(iced::Alignment::Center)
                        .into(),
                    );
                }
            }
            Tool::MemberExport => {
                options.push(form::note(
                    theme,
                    tr("Open a channel of the server first: every member this account can get is saved. With Manage Server, Kick, Ban or Manage Roles, Discord's list of members for moderators; without, members searched by name a little at a time, within Discord's limits. A run stopped carries on from where it stopped."),
                ));
                let profiles = !text_of(prefs, "member_export_profiles").is_empty();
                options.push(
                    form::switch(
                        tr("Include profiles (bio, badges)"),
                        profiles,
                        Some(set(Setting::Text(
                            "member_export_profiles",
                            if profiles { String::new() } else { "1".to_owned() },
                        ))),
                    )
                    .description(tr(
                        "Asks Discord for each member's profile, one after another, and adds their bio and badges to the file.",
                    ))
                    .view(self.cx.look),
                );
                let running = member_profiles::progress();
                let collecting = member_collect::progress();
                options.push(
                    action(
                        theme,
                        tr("Export Members…"),
                        Kind::Primary,
                        job(Job::ExportMembers).filter(|_| !exporting()),
                    )
                    .into(),
                );
                let said = text_of(prefs, "~member_export_status");
                if !said.is_empty() {
                    options.push(small(said.to_owned()));
                }
                if let Some((found, total)) = collecting {
                    options.push(small(members_found(found, total)));
                }
                if let Some((done, total)) = running {
                    options.push(small(t(format!("Profiles: {done} of {total}"))));
                }
                if collecting.is_some() || running.is_some() {
                    options.push(
                        action(
                            theme,
                            tr("Stop"),
                            Kind::Danger,
                            Some(Message::ToolJob(Job::StopProfiles)),
                        )
                        .into(),
                    );
                }
            }
            Tool::MessageStats => {
                let goal = number(prefs, "message_goal", 0) as u32;
                let summary = message_stats::summary(goal);
                options.push(form::heading(theme, tr("YOUR MESSAGES")));
                for (label, count) in [
                    ("Today", summary.today),
                    ("This week", summary.week),
                    ("This month", summary.month),
                    ("In all", summary.total),
                    ("Days in a row", summary.streak),
                ] {
                    options.push(small(format!("{}: {count}", tr(label))));
                }
                if let Some((day, count)) = &summary.best {
                    options.push(small(t(format!("Best day: {day}, {count}"))));
                }
                let most = summary
                    .last_days
                    .iter()
                    .map(|(_, sent)| *sent)
                    .max()
                    .unwrap_or(0)
                    .max(1);
                for (day, sent) in &summary.last_days {
                    let bar = "█".repeat(((*sent * 20).div_ceil(most)) as usize);
                    options.push(small(format!("{day}  {bar} {sent}")));
                }
                options.push(form::heading(theme, tr("DAILY GOAL")));
                options
                    .push(field(theme, prefs, "message_goal", "Messages a day (0: none)").into());
                if goal > 0 {
                    options.push(small(t(format!(
                        "Today {} of {goal}; days in a row with the goal met: {}",
                        summary.today, summary.goal_streak
                    ))));
                }
                options.push(
                    action(
                        theme,
                        tr("Forget the Counts"),
                        Kind::Danger,
                        Some(set(Setting::ClearStats)),
                    )
                    .into(),
                );
            }
            Tool::ObsRemote => {
                options.push(form::heading(theme, tr("OBS")));
                options.push(field(theme, prefs, "obs_port", "Port (4455)").into());
                options.push(
                    field(theme, prefs, "obs_password", "Password")
                        .secure(true)
                        .into(),
                );
                options.push(form::note(
                    theme,
                    tr("In OBS: Tools › WebSocket Server Settings › Enable WebSocket server; Show Connect Info has the password. Only OBS on this PC is reached."),
                ));
                options.push(form::buttons([
                    action(
                        theme,
                        tr("Check"),
                        Kind::Plain,
                        job(Job::Obs(obs::Ask::Status)),
                    )
                    .into(),
                    action(
                        theme,
                        tr("Record"),
                        Kind::Primary,
                        job(Job::Obs(obs::Ask::ToggleRecord)),
                    )
                    .into(),
                    action(
                        theme,
                        tr("Stream"),
                        Kind::Primary,
                        job(Job::Obs(obs::Ask::ToggleStream)),
                    )
                    .into(),
                ]));
                options.push(form::heading(theme, tr("SCENE")));
                options.push(field(theme, prefs, "obs_scene", "Scene's name").into());
                let scene = text_of(prefs, "obs_scene").trim().to_owned();
                options.push(
                    action(
                        theme,
                        tr("Show Scene"),
                        Kind::Plain,
                        job(Job::Obs(obs::Ask::Scene(scene.clone()))).filter(|_| !scene.is_empty()),
                    )
                    .into(),
                );
                let said = text_of(prefs, "~obs_status");
                if !said.is_empty() {
                    options.push(small(said.to_owned()));
                }
            }
            Tool::SearchUtility => {
                options.push(
                    form::field(
                        theme,
                        "~search_words",
                        tr("Words to search"),
                        text_of(prefs, "~search_words"),
                    )
                    .on_input(|typed| pref(Pref::Tools(Setting::Text("~search_words", typed))))
                    .on_submit_maybe(job(Job::Search(0)))
                    .into(),
                );
                let ready = !text_of(prefs, "~search_words").trim().is_empty();
                let buttons: Vec<Element<'a, Message>> = SEARCH_PLACES
                    .iter()
                    .enumerate()
                    .map(|(at, label)| {
                        action(
                            theme,
                            tr(label),
                            if at == 0 { Kind::Primary } else { Kind::Plain },
                            job(Job::Search(at)).filter(|_| ready),
                        )
                        .into()
                    })
                    .collect();
                options.push(
                    iced::widget::row(buttons)
                        .spacing(8)
                        .wrap()
                        .vertical_spacing(8)
                        .into(),
                );
                options.push(form::note(
                    theme,
                    tr("Enter searches the web, on the engine Search Selection uses. Messages and media are searched in the chat open; Jump opens the quick switcher with the words."),
                ));
            }
            Tool::Socket => {
                options.push(form::heading(theme, tr("SOCKET")));
                options.push(field(theme, prefs, "socket_port", "Port (7171)").into());
                options.push(
                    row![
                        field(
                            theme,
                            prefs,
                            "socket_token",
                            "Secret token, 16 characters at least"
                        )
                        .secure(true)
                        .width(iced::Length::Fill),
                        action(
                            theme,
                            tr("New Token"),
                            Kind::Plain,
                            Some(set(Setting::NewToken))
                        ),
                    ]
                    .spacing(8)
                    .align_y(iced::Alignment::Center)
                    .into(),
                );
                let token = text_of(prefs, "socket_token");
                options.push(
                    action(
                        theme,
                        tr("Copy Token"),
                        Kind::Plain,
                        (!token.is_empty()).then(|| {
                            Message::Settings(Event::CopySecret(token.to_owned(), "Copied"))
                        }),
                    )
                    .into(),
                );
                if !listens_with(token) {
                    options.push(form::note(
                        theme,
                        tr("It listens only once it has a token."),
                    ));
                }
                let port = port(prefs, "socket_port", SOCKET_PORT);
                options.push(small(t(format!(
                    "Send the token as the first line, then a message a line, to 127.0.0.1:{port}; for example: printf 'TOKEN\\nhello\\n' | nc 127.0.0.1 {port}. They go to the chat open, one a second at most."
                ))));
            }
            Tool::Surveillance => {
                options.push(form::heading(theme, tr("WATCH")));
                options.push(
                    field(
                        theme,
                        prefs,
                        "watch_people",
                        "User IDs, separated by commas",
                    )
                    .into(),
                );
                options.push(
                    field(
                        theme,
                        prefs,
                        "watch_servers",
                        "Server IDs, separated by commas",
                    )
                    .into(),
                );
                options.push(form::heading(theme, tr("SEEN")));
                let seen = live_watch::seen();
                if seen.is_empty() {
                    options.push(form::note(
                        theme,
                        tr("Nothing yet: what they do shows from when it's on."),
                    ));
                }
                let state = self.cx.state;
                let place = |server: &str, channel: &str| -> String {
                    let room = (!channel.is_empty())
                        .then(|| {
                            state
                                .rooms
                                .iter()
                                .find(|room| room.id.ends_with(&format!(":{channel}")))
                        })
                        .flatten();
                    let server_name = state
                        .servers
                        .iter()
                        .find(|known| {
                            backcord_core::discord::parse_server(&known.id) == Some(server)
                        })
                        .map(|known| known.name.clone());
                    match (room, server_name) {
                        (Some(room), Some(server)) => format!(" · #{} · {server}", room.name),
                        (Some(room), None) => format!(" · {}", room.name),
                        (None, Some(server)) => format!(" · {server}"),
                        (None, None) => String::new(),
                    }
                };
                for seen in seen.into_iter().take(150) {
                    let when = backcord_core::clock::timestamp(
                        i64::try_from(seen.at / 1000).unwrap_or(0),
                        'T',
                    );
                    let detail = if seen.detail.is_empty() {
                        String::new()
                    } else {
                        format!(": {}", seen.detail)
                    };
                    options.push(small(format!(
                        "{when}  {} {}{detail}{}",
                        seen.who,
                        tr(seen.what),
                        place(&seen.server, &seen.channel)
                    )));
                }
                options.push(
                    action(
                        theme,
                        tr("Clear"),
                        Kind::Plain,
                        Some(set(Setting::ClearSeen)),
                    )
                    .into(),
                );
            }
            Tool::PluginInstaller => {
                options.push(form::heading(theme, tr("ADDRESS")));
                options.push(
                    field(
                        theme,
                        prefs,
                        "~plugin_url",
                        "https://.../main.lua or a plugin's ZIP",
                    )
                    .on_submit_maybe(job(Job::FetchPlugin))
                    .into(),
                );
                options.push(
                    action(
                        theme,
                        tr("Download and Show"),
                        Kind::Primary,
                        job(Job::FetchPlugin)
                            .filter(|_| !text_of(prefs, "~plugin_url").trim().is_empty()),
                    )
                    .into(),
                );
                let said = text_of(prefs, "~plugin_status");
                if !said.is_empty() {
                    options.push(small(said.to_owned()));
                }
                // Only what shows is copied, not the whole download.
                let fetched = FETCHED
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .as_ref()
                    .map(|fetched| {
                        let pages = fetched.pages();
                        let last = pages.len() - 1;
                        let page = text_of(prefs, "~plugin_page")
                            .parse::<usize>()
                            .unwrap_or(0)
                            .min(last);
                        (fetched.address.clone(), pages[page].to_owned(), page, last)
                    });
                if let Some((address, shown, page, last)) = fetched {
                    options.push(form::heading(theme, tr("CODE")));
                    options.push(small(address));
                    options.push(
                        container(text(shown).size(12).color(theme.text))
                            .padding(10)
                            .width(iced::Length::Fill)
                            .style(move |_| crate::style::rounded(theme.sunken, 6))
                            .into(),
                    );
                    // Code nobody was shown isn't installed: Install waits for
                    // the last page.
                    if last > 0 {
                        let (at, of) = (page + 1, last + 1);
                        options.push(small(t(format!("Page {at} of {of}"))));
                        let to = |page: usize| job(Job::PluginPage(page));
                        options.push(form::buttons([
                            action(
                                theme,
                                tr("Previous"),
                                Kind::Plain,
                                page.checked_sub(1).and_then(to),
                            )
                            .into(),
                            action(
                                theme,
                                tr("Next"),
                                Kind::Plain,
                                Some(page + 1).filter(|next| *next <= last).and_then(to),
                            )
                            .into(),
                        ]));
                    }
                    options.push(form::buttons([
                        action(
                            theme,
                            tr("Install"),
                            Kind::Danger,
                            job(Job::InstallPlugin).filter(|_| page == last),
                        )
                        .into(),
                        action(
                            theme,
                            tr("Cancel"),
                            Kind::Plain,
                            Some(Message::ToolJob(Job::CancelPlugin)),
                        )
                        .into(),
                    ]));
                }
            }
            Tool::FetchTimer | Tool::PluginStars | Tool::RecentDms => {}
        }
        (tr(tool.name()), tr(tool.about()), options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window is woken only for a reminder due, which stays due till the
    /// window took it.
    #[test]
    fn calendar_wakes_the_window_only_for_a_reminder() {
        let at = |minute: u32| {
            calendar::parse_day("2026-12-08")
                .and_then(|day| day.and_hms_opt(9, minute, 0))
                .unwrap()
        };
        let events = calendar::to_json(&[calendar::Event {
            id: 1,
            title: "Tea".into(),
            note: String::new(),
            start: at(30),
            repeat: calendar::Repeat::Once,
        }]);
        let mut last = None;
        assert!(
            !calendar_due(&mut last, &events, 5, at(0), &[]),
            "the first"
        );
        assert!(!calendar_due(&mut last, &events, 5, at(24), &[]));
        assert_eq!(last, Some(at(24)), "looked");
        assert!(calendar_due(&mut last, &events, 5, at(25), &[]));
        assert_eq!(last, Some(at(24)), "the window's to take");
        assert!(calendar_due(&mut last, &events, 5, at(26), &[]));
        last = Some(at(26));
        let told = [(1, at(30))];
        assert!(!calendar_due(&mut last, &events, 5, at(27), &told), "once");
        // BACKCORD started, or the event added, with its reminder's time
        // gone by: it's due at once.
        assert!(calendar_due(&mut None, &events, 5, at(27), &[]));
    }

    #[test]
    fn every_tool_starts_off_with_a_key_of_its_own() {
        let mut prefs = Prefs::default();
        let mut keys: Vec<&str> = Tool::ALL.iter().map(|tool| tool.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), Tool::ALL.len());
        for tool in Tool::ALL {
            assert!(!is_on(&prefs, tool), "{tool:?} starts off");
            prefs.tools_on.insert(tool.key().to_owned(), true);
            assert!(is_on(&prefs, tool));
        }
    }

    /// A token sealed on another computer is written in the settings' file,
    /// so anyone with a copy of it could have signed in with it.
    #[test]
    fn a_token_that_didnt_open_lets_no_one_in() {
        assert!(listens_with("0123456789abcdef"));
        assert!(!listens_with("  short  "));
        assert!(!listens_with("bck-sealed-1:AAAAAAAAAAAAAAAA"));
    }

    /// As with a new token, while the listener before still has the port.
    #[test]
    fn socket_listens_once_its_port_is_free() {
        use iced::futures::{StreamExt, future::join};
        use tokio::{io::AsyncWriteExt, net::TcpStream, time::timeout};
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime");
        runtime.block_on(async {
            let before = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("a port");
            let port = before.local_addr().expect("its address").port();
            let mut lines = Box::pin(listen(port, "secret-token-0123".into()));
            let early = timeout(Duration::from_millis(200), lines.next()).await;
            assert!(early.is_err(), "it goes on while the port is taken");
            drop(before);
            let send = async {
                loop {
                    // With nobody there yet, Linux may join a connection to
                    // itself, which would keep the port taken.
                    if let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)).await
                        && stream.local_addr().ok() != stream.peer_addr().ok()
                    {
                        let words = b"secret-token-0123\nhello\n";
                        stream.write_all(words).await.expect("sent");
                        return stream;
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            };
            let (_stream, line) = timeout(Duration::from_secs(20), join(send, lines.next()))
                .await
                .expect("it listens in the end");
            assert_eq!(line.as_deref(), Some("hello"));
        });
    }

    #[test]
    fn stars_show_only_with_the_plugin_on() {
        let mut prefs = Prefs::default();
        prefs
            .tools_text
            .insert("plugin_stars".into(), "Calendar\nSocket".into());
        assert_eq!(starred(&prefs, "Calendar"), None);
        prefs.tools_on.insert(Tool::PluginStars.key().into(), true);
        assert_eq!(starred(&prefs, "Calendar"), Some(true));
        assert_eq!(starred(&prefs, "Surveillance"), Some(false));
    }

    #[test]
    fn a_calendar_event_needs_a_name_and_a_day() {
        let mut prefs = Prefs::default();
        assert_eq!(calendar_add(&mut prefs), "Give the event a name.");
        prefs
            .tools_text
            .insert("~cal_title".into(), "Dentist".into());
        prefs.tools_text.insert("~cal_day".into(), "soon".into());
        assert_eq!(calendar_add(&mut prefs), "Write the day as YYYY-MM-DD.");
        prefs
            .tools_text
            .insert("~cal_day".into(), "2027-01-04".into());
        prefs.tools_text.insert("~cal_time".into(), "15:30".into());
        prefs.tools_text.insert("~cal_repeat".into(), "2".into());
        assert_eq!(calendar_add(&mut prefs), "Added.");
        let events = calendar::parse(text_of(&prefs, "calendar_events"));
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].repeat, calendar::Repeat::Weekly);
        assert!(text_of(&prefs, "~cal_title").is_empty(), "the form empties");
    }

    #[test]
    fn ctrl_tab_from_a_channel_goes_to_the_latest_dm_first() {
        assert_eq!(dm_step(None, 3, true), 0);
        assert_eq!(dm_step(None, 3, false), 2);
        assert_eq!(dm_step(Some(0), 3, true), 1);
        assert_eq!(dm_step(Some(0), 3, false), 2);
        assert_eq!(dm_step(Some(2), 3, true), 0);
    }

    #[test]
    fn a_port_past_the_last_is_the_default_not_another() {
        let mut prefs = Prefs::default();
        prefs
            .tools_text
            .insert("socket_port".into(), "70000".into());
        assert_eq!(port(&prefs, "socket_port", SOCKET_PORT), SOCKET_PORT);
        prefs
            .tools_text
            .insert("socket_port".into(), " 8080 ".into());
        assert_eq!(port(&prefs, "socket_port", SOCKET_PORT), 8080);
    }

    #[test]
    fn ids_and_tokens() {
        assert_eq!(ids("1, 2;x 33\n"), ["1", "2", "33"]);
        let token = new_token();
        assert_eq!(token.len(), 32);
        assert_ne!(token, new_token());
    }

    #[test]
    fn csv_cells_are_quoted_when_they_must_be() {
        assert_eq!(
            csv_cell(&serde_json::json!("Ann, the first")),
            "\"Ann, the first\""
        );
        assert_eq!(
            csv_cell(&serde_json::json!("say \"hi\"")),
            "\"say \"\"hi\"\"\""
        );
        assert_eq!(csv_cell(&serde_json::json!(["1", "2"])), "1 2");
        assert_eq!(csv_cell(&serde_json::Value::Null), "");
        assert_eq!(csv_cell(&serde_json::json!(false)), "false");
        assert!(members_csv(&[], None, None).starts_with("id,server_id,username,display_name"));
        assert!(
            members_csv(&[], Some(&HashMap::new()), None)
                .trim_end()
                .ends_with("bio,badges,mutual_servers")
        );
        assert_eq!(file_safe("général chat!"), "général-chat");
    }
}
