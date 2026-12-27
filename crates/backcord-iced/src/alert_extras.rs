//! What the plug-ins of `settings/pages/alert_extras_page.rs` do with the
//! notifications the core raises, which all pass by [`passes`] on their way
//! to `App::alert`: Break Timer holds them for a while and Bundle Alerts a
//! chosen server's, each counting its messages by chat to tell of them once,
//! and Alert History records them (`backcord_core::alert_history`) for the
//! inbox's History. Nothing looks at the time while none is held: a break
//! and a bundle each have one timer, for their end.

use std::time::Duration;

use backcord_core::{
    alert_history::{self, Entry},
    chat::{Alert, OwnNotice},
    clock,
};
use backcord_iced_kit::i18n::{t, tf, tr};
use iced::{
    Alignment, Element, Length, Task,
    widget::{Column, button, column, row, text},
};

use crate::{
    app::{App, Message},
    controls::{Check, Kind, action, lit_style},
    elide::elide,
    fonts::BOLD,
    layout::Prefs,
    menus::{MenuAct, MenuRow},
    settings::alert_extras_page::{self as plugins, AlertExtras},
    widgets::press::key_button,
    window_bar::{self, Tab},
};

/// The room of a break's end: a click on its notification opens the inbox.
pub const WAITING: &str = "backcord:waiting";
/// When the break going ends, in Unix milliseconds: kept with the settings
/// for what draws it, for the moment only.
const BREAK_ENDS: &str = "~break_ends";
/// How long a server's messages gather before they're told of.
const BUNDLE_MINUTES: u64 = 15;
/// The most chats a break or a bundle counts; the first go past them.
const MOST_CHATS: usize = 50;
/// How many of them the notification names.
const NAMED: usize = 3;
/// How many entries History shows at first, and more at each Show more.
const PAGE: usize = 50;
const MINUTE: u64 = 60_000;

#[derive(Clone, Debug)]
pub enum Event {
    /// A break of so many minutes starts; the one going ends.
    Break(u64),
    EndBreak,
    /// A break's or a bundle's time is up, by its number.
    Due(u64),
    /// Alert History's: emptied, more of it shown, read from the disk.
    ClearHistory,
    MoreHistory,
    HistoryRead,
}

/// Whether a person asked for it, which App Lock lets go of while locked; the
/// timers go on.
pub fn asked(event: &Event) -> bool {
    match event {
        Event::Break(_) | Event::EndBreak | Event::ClearHistory | Event::MoreHistory => true,
        Event::Due(_) | Event::HistoryRead => false,
    }
}

/// A chat whose notifications were held, and how many.
#[derive(Debug)]
struct Chat {
    room: String,
    name: String,
    direct: bool,
    messages: u64,
    mentions: u64,
}

/// What gathers until its end.
#[derive(Debug)]
struct Held {
    /// Its timer's number, and when it ends, in Unix milliseconds, so many
    /// minutes after it began.
    number: u64,
    ends: u64,
    minutes: u64,
    chats: Vec<Chat>,
    /// The notifications that were of no message.
    others: u64,
}

impl Held {
    fn new(number: u64, minutes: u64) -> Self {
        Self {
            number,
            ends: clock::now_ms() + minutes * MINUTE,
            minutes,
            chats: Vec::new(),
            others: 0,
        }
    }

    /// Whether it's over by the clock, which a night asleep moves too: or the
    /// clock was put back, and its end is further than it ever was.
    fn over(&self, now: u64) -> bool {
        self.ends <= now || self.ends - now > self.minutes * MINUTE
    }

    /// Counts a message in `chat`.
    fn count(&mut self, alert: &Alert, name: String, direct: bool) {
        let place = self.chats.iter().position(|chat| chat.room == alert.room);
        let place = place.unwrap_or_else(|| {
            self.push(Chat {
                room: alert.room.clone(),
                name,
                direct,
                messages: 0,
                mentions: 0,
            });
            self.chats.len() - 1
        });
        let chat = &mut self.chats[place];
        chat.messages += 1;
        chat.mentions += u64::from(alert.mention);
    }

    /// Adds a chat. Past [`MOST_CHATS`] the first goes that is neither a
    /// conversation nor mentions this account, or else the first.
    fn push(&mut self, chat: Chat) {
        if self.chats.len() == MOST_CHATS {
            let mut chats = self.chats.iter();
            let least = chats.position(|chat| !chat.direct && chat.mentions == 0);
            self.chats.remove(least.unwrap_or(0));
        }
        self.chats.push(chat);
    }

    /// Counts what another held too.
    fn take_in(&mut self, other: Self) {
        self.others += other.others;
        for chat in other.chats {
            match self.chats.iter_mut().find(|known| known.room == chat.room) {
                Some(known) => {
                    known.messages += chat.messages;
                    known.mentions += chat.mentions;
                }
                None => self.push(chat),
            }
        }
    }

    /// The timer that ends it.
    fn timer(&self) -> Task<Message> {
        let left = self.ends.saturating_sub(clock::now_ms());
        crate::after(
            Duration::from_millis(left),
            Message::AlertExtras(Event::Due(self.number)),
        )
    }
}

/// A break or a bundle that's over, until it's told of.
struct Done {
    held: Held,
    /// The server a bundle was of; none for a break.
    server: Option<String>,
    /// A break's end tells even that nothing came, if it can at once.
    always: bool,
}

/// What they keep while BACKCORD runs.
#[derive(Default)]
pub struct State {
    /// Break Timer: the break going.
    rest: Option<Held>,
    /// Bundle Alerts: the servers with something to tell, by Discord's id.
    bundles: Vec<(String, Held)>,
    /// Those over, which Do Not Disturb, Focus Mode and the like keep from
    /// being told of for now.
    done: Vec<Done>,
    /// The number the last timer took.
    timers: u64,
    history: History,
}

impl State {
    /// The account left takes what was counted for it; a break goes on.
    pub fn account_left(&mut self) {
        if let Some(rest) = &mut self.rest {
            rest.chats.clear();
            rest.others = 0;
        }
        self.bundles.clear();
        self.done.clear();
        self.history = History::default();
    }

    /// Puts what's over with what waits to be told of, a server's together.
    fn finish(&mut self, done: Done) {
        let mut waiting = self.done.iter_mut();
        match waiting.find(|other| other.server == done.server) {
            Some(other) => {
                other.held.take_in(done.held);
                other.always |= done.always;
            }
            None => self.done.push(done),
        }
    }

    fn held(&self, number: u64) -> Option<&Held> {
        self.rest
            .iter()
            .chain(self.bundles.iter().map(|(_, held)| held))
            .find(|held| held.number == number)
    }
}

/// The history as the inbox shows it, while its tab is open.
#[derive(Default)]
struct History {
    /// The one these entries are of ([`alert_history::version`]).
    version: Option<u64>,
    /// How many are shown at most, and how many there are.
    most: usize,
    total: usize,
    entries: Vec<Entry>,
    /// It's being read from the disk.
    loading: bool,
}

fn on(prefs: &Prefs, plugin: AlertExtras) -> bool {
    plugins::is_on(prefs, plugin)
}

/// Whether Alert History is on, and the inbox has its tab.
pub fn has_history(prefs: &Prefs) -> bool {
    on(prefs, AlertExtras::AlertHistory)
}

/// Whether `alert` tells of someone's message, which its chat counts unread.
pub fn is_message(alert: &Alert) -> bool {
    !alert.call
        && !alert.relationship
        && !alert.event
        && alert.friend.is_none()
        && alert.notice.is_none()
}

/// Whether a break holds `alert`: not a call, nor what this account waits
/// for or must see at once (a reminder, an event's start, a spot in a full
/// channel, an invitation to speak, a message of its own that didn't go).
fn rests(alert: &Alert) -> bool {
    !alert.call
        && !alert.event
        && !matches!(
            alert.notice,
            Some(OwnNotice::Reminder | OwnNotice::Spot | OwnNotice::Invited | OwnNotice::Unsent)
        )
}

/// `room` as a notification names it, and whether it's a conversation.
fn named(app: &App, room: &str) -> (String, bool) {
    let known = app.client.state().rooms.iter().find(|one| one.id == room);
    match known {
        Some(known) if known.direct => (known.name.clone(), true),
        Some(known) => (format!("#{}", known.name), false),
        // A thread this account isn't in, or an archived one.
        None => (
            app.client
                .app
                .channel_name(room)
                .map_or_else(|| tr("Thread").to_owned(), |name| format!("#{name}")),
            false,
        ),
    }
}

/// What becomes of a notification the core raised: it goes on, or it's held
/// and none comes. Recorded either way while Alert History is on, before App
/// Lock hides whose it is. What a held one started goes in `tasks`.
pub fn passes(app: &mut App, alert: Alert, tasks: &mut Vec<Task<Message>>) -> Option<Alert> {
    let prefs = &app.layout.prefs;
    let recording = has_history(prefs);
    let bundling = on(prefs, AlertExtras::BundleAlerts);
    let resting = app.alert_extras.rest.is_some();
    if !recording && !bundling && !resting {
        return Some(alert);
    }
    // Those that `App::alert` tells nobody of, and a chat read right now.
    let told_nowhere = crate::chatwin::hushes(&alert)
        || (alert.notice == Some(OwnNotice::Game) && !prefs.friend_games);
    if told_nowhere || app.reads_now(&alert) {
        return Some(alert);
    }
    let quiet = app.holds_back(&alert) || app.held_while_sharing(&alert);
    // What comes in Do Not Disturb was let through it, to be told at once.
    let through = app.client.state().do_not_disturb();
    let held = if through {
        false
    } else if resting && rests(&alert) {
        rest(app, &alert);
        true
    } else {
        // One kept quiet anyway doesn't come later in a bundle.
        !quiet && bundling && bundle(app, &alert, tasks)
    };
    if recording {
        record(app, &alert, quiet || held);
        // Open, the inbox's History has it at once.
        refresh(app);
    }
    (!held).then_some(alert)
}

/// Counts what the break held.
fn rest(app: &mut App, alert: &Alert) {
    let (name, direct) = named(app, &alert.room);
    let Some(rest) = &mut app.alert_extras.rest else {
        return;
    };
    if is_message(alert) {
        rest.count(alert, name, direct);
    } else {
        rest.others += 1;
    }
}

/// Puts a message of a server chosen in its bundle, which begins with it;
/// whether it did.
fn bundle(app: &mut App, alert: &Alert, tasks: &mut Vec<Task<Message>>) -> bool {
    let prefs = &app.layout.prefs;
    if !is_message(alert)
        || (alert.mention && plugins::mentions_at_once(prefs))
        || watched(prefs, &alert.room)
    {
        return false;
    }
    let Some((server, _)) = backcord_core::discord::parse_room(&alert.room) else {
        return false;
    };
    if !bundled(prefs, server) {
        return false;
    }
    let server = server.to_owned();
    let (name, direct) = named(app, &alert.room);
    let state = &mut app.alert_extras;
    let place = state.bundles.iter().position(|(id, _)| *id == server);
    let place = place.unwrap_or_else(|| {
        state.timers += 1;
        let held = Held::new(state.timers, BUNDLE_MINUTES);
        tasks.push(held.timer());
        state.bundles.push((server, held));
        state.bundles.len() - 1
    });
    state.bundles[place].1.count(alert, name, direct);
    true
}

/// Whether who `room` last notified of is one of Message Notifier's people,
/// whose every message is told of.
fn watched(prefs: &Prefs, room: &str) -> bool {
    prefs.message_notifier == Some(true)
        && backcord_core::last_notified::author(room).is_some_and(|author| {
            let people = prefs.notify_people.as_deref().unwrap_or_default();
            backcord_core::send_trail::ids(people).contains(&author)
        })
}

/// Whether the server with this id of Discord's is one Bundle Alerts gathers.
fn bundled(prefs: &Prefs, server: &str) -> bool {
    backcord_core::send_trail::ids(plugins::text_of(prefs, plugins::BUNDLE_SERVERS))
        .iter()
        .any(|id| id == server)
}

/// After each change: a break or a bundle that's over, or whose plug-in or
/// server was turned off, is told of; History shows what came.
pub fn sync(app: &mut App) -> Task<Message> {
    let now = clock::now_ms();
    let taking = on(&app.layout.prefs, AlertExtras::BreakTimer);
    let rest = app.alert_extras.rest.as_ref();
    if rest.is_some_and(|rest| !taking || rest.over(now)) {
        end_break(app, taking);
    }
    if !app.alert_extras.bundles.is_empty() {
        let prefs = &app.layout.prefs;
        let bundling = on(prefs, AlertExtras::BundleAlerts);
        let (going, over): (Vec<_>, Vec<_>) = std::mem::take(&mut app.alert_extras.bundles)
            .into_iter()
            .partition(|(server, held)| bundling && !held.over(now) && bundled(prefs, server));
        app.alert_extras.bundles = going;
        for (server, held) in over {
            app.alert_extras.finish(Done {
                held,
                server: Some(server),
                always: false,
            });
        }
    }
    let told = tell_done(app);
    refresh(app);
    told
}

/// Tells of what's over, hidden by App Lock as any other. In a break it goes
/// into the break's count. What Do Not Disturb, Focus Mode and the like hold
/// back waits for the first change after they end.
fn tell_done(app: &mut App) -> Task<Message> {
    let done = std::mem::take(&mut app.alert_extras.done);
    if done.is_empty() {
        return Task::none();
    }
    if let Some(rest) = &mut app.alert_extras.rest {
        for one in done {
            rest.take_in(one.held);
        }
        return Task::none();
    }
    let mut tasks = Vec::new();
    for one in done {
        let told = match &one.server {
            Some(server) => bundle_told(app, server, &one.held),
            None => break_told(app, &one.held, one.always),
        };
        // It was all read.
        let Some(alert) = told else {
            continue;
        };
        if app.client.state().do_not_disturb() || app.holds_back(&alert) {
            app.alert_extras.done.push(Done {
                always: false,
                ..one
            });
            continue;
        }
        let alert = if app.lock.locked {
            crate::app_lock::hidden(alert)
        } else {
            alert
        };
        tasks.push(app.alert(alert));
    }
    Task::batch(tasks)
}

/// A notification of these plug-ins' own, of `chats`: a mention where one
/// of them mentions this account, as what lets only those through asks.
fn summed(room: String, title: &str, body: String, chats: &[&Chat]) -> Alert {
    Alert {
        room,
        title: title.to_owned(),
        body,
        picture: None,
        call: false,
        mention: chats.iter().any(|chat| chat.mentions > 0),
        relationship: false,
        friend: None,
        event: false,
        notice: Some(OwnNotice::Watched),
        english_body: false,
    }
}

/// The chats of `held` not read since.
fn still_unread<'h>(app: &App, held: &'h Held) -> Vec<&'h Chat> {
    let rooms = &app.client.state().rooms;
    held.chats
        .iter()
        .filter(|chat| {
            rooms
                .iter()
                .find(|room| room.id == chat.room)
                .is_none_or(|room| room.unread > 0 || room.mentions > 0)
        })
        .collect()
}

/// The chats with the most messages, named, each with how many. While this
/// account shares its screen, No DM While Streaming leaves out whom it
/// writes with.
fn busiest(app: &App, chats: &[&Chat]) -> String {
    let hides = app.hides_direct();
    let mut chats: Vec<&Chat> = chats
        .iter()
        .copied()
        .filter(|chat| !(chat.direct && hides))
        .collect();
    chats.sort_by_key(|chat| std::cmp::Reverse(chat.messages));
    let names: Vec<String> = chats
        .iter()
        .take(NAMED)
        .map(|chat| format!("{} ({})", chat.name, chat.messages))
        .collect();
    names.join(", ")
}

/// The break ends, and what came is to be told: `always`, or only when
/// something did.
fn end_break(app: &mut App, always: bool) {
    app.layout.prefs.ma1_text.remove(BREAK_ENDS);
    if let Some(held) = app.alert_extras.rest.take() {
        app.alert_extras.finish(Done {
            held,
            server: None,
            always,
        });
    }
}

/// What a break that's over tells: what came and wasn't read, or with
/// `always` that nothing did.
fn break_told(app: &App, rest: &Held, always: bool) -> Option<Alert> {
    const TITLE: &str = "Your break is over";
    let chats = still_unread(app, rest);
    if chats.is_empty() && rest.others == 0 {
        let body = tr("Nothing came meanwhile.").to_owned();
        return always.then(|| summed(String::new(), TITLE, body, &[]));
    }
    let mut lines = Vec::new();
    if !chats.is_empty() {
        let sum = |of: fn(&Chat) -> u64| {
            let each = chats.iter().map(|chat| of(chat));
            each.sum::<u64>().to_string()
        };
        lines.push(tf(
            "Messages: {}, chats: {}, mentions: {}",
            &[
                sum(|chat| chat.messages),
                chats.len().to_string(),
                sum(|chat| chat.mentions),
            ],
        ));
        lines.push(busiest(app, &chats));
    }
    if rest.others > 0 {
        lines.push(tf("Other notifications: {}", &[rest.others.to_string()]));
    }
    lines.retain(|line| !line.is_empty());
    // One chat opens itself; many, the inbox.
    let room = match chats.as_slice() {
        [] => String::new(),
        [chat] => chat.room.clone(),
        _ => WAITING.to_owned(),
    };
    Some(summed(room, TITLE, lines.join("\n"), &chats))
}

/// What a server's bundle that's over tells, unless it was all read.
fn bundle_told(app: &App, server: &str, held: &Held) -> Option<Alert> {
    let chats = still_unread(app, held);
    let busy = chats.iter().max_by_key(|chat| chat.messages)?;
    let room = busy.room.clone();
    let id = backcord_core::discord::server_id(server);
    let servers = &app.client.state().servers;
    let name = servers
        .iter()
        .find(|server| server.id == id)
        .map(|server| server.name.clone())
        .unwrap_or_default();
    let messages: u64 = chats.iter().map(|chat| chat.messages).sum();
    let counts = tf(
        "Messages: {}, channels: {}",
        &[messages.to_string(), chats.len().to_string()],
    );
    let lines = [name, counts, busiest(app, &chats)];
    let lines: Vec<String> = lines.into_iter().filter(|line| !line.is_empty()).collect();
    let body = lines.join("\n");
    Some(summed(room, "Bundle Alerts", body, &chats))
}

/// Keeps `alert` in Alert History, in the words it's told in.
fn record(app: &App, alert: &Alert, held: bool) {
    let own = alert.event || alert.notice.is_some();
    let title = if own {
        t(&alert.title)
    } else {
        alert.title.clone()
    };
    let english = alert.event || alert.relationship || alert.friend.is_some() || alert.english_body;
    let body = if english {
        t(&alert.body)
    } else {
        alert.body.clone()
    };
    let noted = is_message(alert)
        .then(|| alert_history::noted(&alert.room, &alert.body))
        .flatten();
    let (item, gone) = noted.map_or((None, false), |(item, gone)| (Some(item), gone));
    alert_history::record(
        app.client.state().discord_user.as_deref(),
        Entry {
            item,
            room: alert.room.clone(),
            title,
            body,
            at: clock::now_ms(),
            mention: alert.mention,
            call: alert.call,
            held,
            gone,
        },
    );
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Break(minutes) => {
            if !on(&app.layout.prefs, AlertExtras::BreakTimer)
                || !plugins::BREAKS.iter().any(|(kept, _)| *kept == minutes)
            {
                return Task::none();
            }
            end_break(app, false);
            let before = tell_done(app);
            app.alert_extras.timers += 1;
            let rest = Held::new(app.alert_extras.timers, minutes);
            let timer = rest.timer();
            let kept = &mut app.layout.prefs.ma1_text;
            kept.insert(BREAK_ENDS.to_owned(), rest.ends.to_string());
            kept.insert(plugins::BREAK_MINUTES.to_owned(), minutes.to_string());
            plugins::keep_text(app.client.root(), &app.layout.prefs);
            app.alert_extras.rest = Some(rest);
            Task::batch([before, timer])
        }
        Event::EndBreak => {
            end_break(app, false);
            tell_done(app)
        }
        Event::Due(number) => {
            let told = sync(app);
            // The clock was put back meanwhile: it isn't time yet.
            match app.alert_extras.held(number) {
                Some(held) => Task::batch([told, held.timer()]),
                None => told,
            }
        }
        Event::ClearHistory => {
            alert_history::clear();
            refresh(app);
            Task::none()
        }
        Event::MoreHistory => {
            let history = &mut app.alert_extras.history;
            history.most += PAGE;
            history.version = None;
            refresh(app);
            Task::none()
        }
        Event::HistoryRead => {
            app.alert_extras.history.loading = false;
            refresh(app);
            Task::none()
        }
    }
}

/// When the break going ends, in words; none while there's none.
pub fn break_ends(prefs: &Prefs) -> Option<String> {
    let ends: u64 = prefs.ma1_text.get(BREAK_ENDS)?.parse().ok()?;
    let time = clock::time_on(ends / 1000, prefs.twelve_hour_clock);
    Some(tf("Until {}", &[time]))
}

/// Bundle Alerts' box in the menu of the server `id`.
pub fn server_rows(prefs: &Prefs, id: &str) -> Vec<MenuRow> {
    let Some(server) = id
        .strip_prefix("discord:")
        .filter(|_| on(prefs, AlertExtras::BundleAlerts))
    else {
        return Vec::new();
    };
    vec![MenuRow {
        separated: true,
        check: Check::Box(bundled(prefs, server)),
        key: server.to_owned(),
        ..MenuRow::new(
            MenuAct::BundleAlerts,
            tr("Bundle Alerts"),
            crate::pictures::Icon::Bell,
        )
    }]
}

/// That box was clicked, for the server with this id of Discord's.
pub fn menu_act(app: &mut App, server: &str) {
    let prefs = &mut app.layout.prefs;
    let mut servers =
        backcord_core::send_trail::ids(plugins::text_of(prefs, plugins::BUNDLE_SERVERS));
    let before = servers.len();
    servers.retain(|id| id != server);
    if servers.len() == before {
        servers.push(server.to_owned());
    }
    prefs
        .ma1_text
        .insert(plugins::BUNDLE_SERVERS.to_owned(), servers.join(", "));
    plugins::keep_text(app.client.root(), &app.layout.prefs);
}

// Alert History, in the inbox.

/// History opened: what's on the disk is read, off the window's thread.
pub fn open_history(app: &mut App) -> Task<Message> {
    let Some(me) = app.client.state().discord_user.clone() else {
        return Task::none();
    };
    if alert_history::read_for(&me) {
        return Task::none();
    }
    app.alert_extras.history.loading = true;
    Task::perform(
        async move {
            let read = tokio::task::spawn_blocking(move || alert_history::read(&me));
            if let Err(error) = read.await {
                tracing::warn!(%error, "could not read the alert history");
            }
        },
        |()| Message::AlertExtras(Event::HistoryRead),
    )
}

/// The entries shown follow the history while its tab is open, and go with
/// it; turned off, the inbox goes back to its Unreads.
pub fn refresh(app: &mut App) {
    let shown = match &mut app.inbox {
        Some(inbox) if inbox.tab == Tab::History => {
            let on = has_history(&app.layout.prefs);
            if !on {
                inbox.tab = Tab::default();
            }
            on
        }
        _ => false,
    };
    let history = &mut app.alert_extras.history;
    if !shown {
        if history.version.is_some() {
            *history = History::default();
        }
        return;
    }
    let version = alert_history::version();
    if history.version == Some(version) {
        return;
    }
    history.version = Some(version);
    history.most = history.most.max(PAGE);
    (history.entries, history.total) = alert_history::newest(history.most);
}

/// Whether the history is still being read from the disk.
pub fn history_loading(app: &App) -> bool {
    app.alert_extras.history.loading
}

/// Alert History's entries, the newest first: who wrote where, when, what
/// it said, and what became of it; a click shows the message, or opens its
/// chat. None while there are none.
pub fn history(app: &App) -> Option<Column<'_, Message>> {
    let history = &app.alert_extras.history;
    if history.entries.is_empty() || app.lock.locked {
        return None;
    }
    let mut list = column![].spacing(8).padding(12);
    for entry in &history.entries {
        list = list.push(card(app, entry));
    }
    if history.total > history.entries.len() {
        list = list.push(action(
            &app.theme,
            tr("Show more"),
            Kind::Plain,
            Some(Message::AlertExtras(Event::MoreHistory)),
        ));
    }
    Some(list)
}

fn card<'a>(app: &'a App, entry: &'a Entry) -> Element<'a, Message> {
    let theme = &app.theme;
    let twelve = app.layout.prefs.twelve_hour_clock;
    let when = crate::place_menus::until(entry.at / 1000, twelve);
    let mut words = column![
        row![
            elide(entry.title.as_str())
                .size(16)
                .font(BOLD)
                .color(theme.text)
                .shrink(),
            text(when).size(12).color(theme.muted),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ]
    .spacing(2)
    .width(Length::Fill);
    if entry.gone {
        let gone = text(tr("Message deleted")).size(14).color(theme.muted);
        words = words.push(gone);
    } else if !entry.body.is_empty() {
        let body = text(entry.body.as_str()).size(14).color(theme.secondary);
        words = words.push(body);
    }
    let marks: Vec<&str> = [
        entry.mention.then(|| tr("Mentions you")),
        entry.held.then(|| tr("Kept quiet")),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !marks.is_empty() {
        words = words.push(text(marks.join(" · ")).size(12).color(theme.muted));
    }
    let there = || {
        let rooms = &app.client.state().rooms;
        rooms.iter().any(|room| room.id == entry.room)
    };
    let press = match &entry.item {
        // Deleted, there's nothing to jump to.
        Some(item) if !entry.gone => Some(window_bar::Event::InboxJump(
            entry.room.clone(),
            item.clone(),
        )),
        _ => there().then(|| window_bar::Event::InboxOpen(entry.room.clone())),
    }
    .map(Message::Bar);
    let face = app
        .ctx()
        .avatar_tinted(None, &entry.title, &entry.room, 32.0, 16.0, 1.0);
    let ground = theme.wash(0.03);
    key_button(
        entry.title.as_str(),
        theme.text,
        10.0,
        press.clone(),
        button(row![face, words].spacing(12).align_y(Alignment::Center))
            .padding(8)
            .width(Length::Fill)
            .on_press_maybe(press)
            .style(lit_style(Some(ground), theme.wash(0.06), 10.0)),
    )
}

/// Ends what's held now, as its time would.
#[cfg(test)]
pub fn end_all(app: &mut App) -> Task<Message> {
    let state = &mut app.alert_extras;
    let bundles = state.bundles.iter_mut().map(|(_, held)| held);
    for held in state.rest.iter_mut().chain(bundles) {
        held.ends = 0;
    }
    sync(app)
}

/// What the first that waits to be told of would tell.
#[cfg(test)]
pub fn waiting(app: &App) -> Option<Alert> {
    let one = app.alert_extras.done.first()?;
    match &one.server {
        Some(server) => bundle_told(app, server, &one.held),
        None => break_told(app, &one.held, one.always),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The conversations and the chats with a mention outlast the others.
    #[test]
    fn a_chat_too_many_takes_the_place_of_the_least() {
        let chat = |place: usize, direct: bool, mentions: u64| Chat {
            room: format!("room {place}"),
            name: String::new(),
            direct,
            messages: 1,
            mentions,
        };
        let mut held = Held::new(1, 25);
        held.push(chat(0, true, 0));
        held.push(chat(1, false, 1));
        let mut more = Held::new(2, 15);
        more.others = 2;
        more.chats.push(chat(1, false, 3));
        more.chats
            .extend((2..=MOST_CHATS).map(|place| chat(place, false, 0)));
        held.take_in(more);
        assert_eq!((held.chats.len(), held.others), (MOST_CHATS, 2));
        assert_eq!(held.chats[0].room, "room 0");
        assert_eq!((held.chats[1].messages, held.chats[1].mentions), (2, 4));
        assert_eq!(held.chats[2].room, "room 3", "the third went");
    }

    #[test]
    fn a_break_is_over_by_the_clock_wherever_it_goes() {
        let held = Held {
            number: 1,
            ends: 100 * MINUTE,
            minutes: 25,
            chats: Vec::new(),
            others: 0,
        };
        assert!(!held.over(76 * MINUTE));
        assert!(held.over(100 * MINUTE));
        assert!(held.over(900 * MINUTE), "the PC slept");
        assert!(held.over(10 * MINUTE), "the clock was put back");
    }
}
