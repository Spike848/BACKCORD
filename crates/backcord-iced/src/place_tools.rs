//! Workspaces and Server Hours (`settings/pages/place_tools_page.rs`): which
//! servers the rail leaves out, by the workspace shown or by the clock. Only
//! what the rail lists changes: Discord's order stays whole in the core, and
//! a drag names the servers it goes between, so those left out keep their
//! places. The quick switcher finds them all.

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::ops::Bound;
use std::time::Duration;

use backcord_core::{
    application::{Action, AppState, Navigation},
    backcord_discord::network,
    chat::ChatServer,
};
use backcord_iced_kit::i18n::{t, tr};
use chrono::{
    DateTime, Datelike as _, Days, Local, MappedLocalTime, NaiveDateTime, TimeDelta, TimeZone,
    Timelike as _,
};
use iced::{
    Color, Element, Subscription, Task,
    widget::{container, row},
};

use crate::{
    app::{App, Message},
    controls::Check,
    ctx::Ctx,
    layout::Prefs,
    menus::{MenuAct, MenuRow},
    pictures::Icon,
    settings::place_tools_page::{
        HOURS, LIT, NAME, PlaceTools, SERVERS, SPACES, is_on, minutes, text, within,
    },
    widgets::RightPress,
};

/// A workspace's button on the rail, and its glyph.
const BUTTON: f32 = 20.0;
const GLYPH: u32 = 14;

#[derive(Clone, Debug)]
pub enum Event {
    /// A workspace's button: its servers alone, or all again.
    Light(&'static str),
    /// A plug-in's settings.
    Open(PlaceTools),
    /// A server's hours began or ended.
    Woke,
    /// A server's channels put in an order of one's own.
    Order(crate::own_order::Event),
}

/// What these plug-ins keep while BACKCORD runs.
#[derive(Default)]
pub struct State {
    /// When the next server hides or comes back, in Unix ms.
    wake: Option<u64>,
    /// The servers there while a workspace shows, and whose: one more is
    /// one just joined.
    known: Option<(Option<String>, Vec<String>)>,
}

/// A server's hours: hidden from a time until another on some days.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hours<'a> {
    pub from: &'a str,
    pub to: &'a str,
    /// Their numbers, Monday's 1.
    pub days: &'a str,
}

impl<'a> Hours<'a> {
    /// What a server just added starts with: each night.
    pub const NIGHT: Hours<'static> = Hours {
        from: "23:00",
        to: "08:00",
        days: "1234567",
    };

    pub fn read(kept: &'a str) -> Self {
        let mut parts = kept.splitn(3, '|');
        let mut next = || parts.next().unwrap_or("");
        Self {
            from: next(),
            to: next(),
            days: next(),
        }
    }

    pub fn kept(&self) -> String {
        let time = |typed: &str| typed.replace('|', "");
        format!("{}|{}|{}", time(self.from), time(self.to), self.days)
    }

    pub fn on_day(&self, day: u8) -> bool {
        self.days.contains(char::from(b'0' + day))
    }

    /// Its days with `day` added, or taken out.
    pub fn with_day(&self, day: u8) -> String {
        (1..=7)
            .filter(|one| self.on_day(*one) != (*one == day))
            .map(|one| char::from(b'0' + one))
            .collect()
    }

    /// Whether it hides at `minute` of `day`. Hours past midnight are the
    /// day's they start on; a time that isn't one hides nothing.
    fn hides(&self, day: u8, minute: u16) -> bool {
        let (Some(from), Some(to)) = (minutes(self.from), minutes(self.to)) else {
            return false;
        };
        let day = match day {
            1 if from > to && minute < to => 7,
            _ if from > to && minute < to => day - 1,
            _ => day,
        };
        within(from, to, minute) && self.on_day(day)
    }
}

/// Each server with hours, by id; none while Server Hours is off.
fn hours(prefs: &Prefs) -> impl Iterator<Item = (&str, Hours<'_>)> {
    let on = is_on(prefs, PlaceTools::ServerHours);
    prefs
        .ms1_text
        .range::<str, _>((Bound::Included(HOURS), Bound::Unbounded))
        .take_while(move |_| on)
        .map_while(|(key, kept)| Some((key.strip_prefix(HOURS)?, Hours::read(kept))))
}

/// The first moment after `now` when a server's hours begin or end, in
/// Unix ms.
fn next_change<Z: TimeZone>(prefs: &Prefs, now: &DateTime<Z>) -> Option<u64> {
    let zone = now.timezone();
    let today = now.date_naive();
    let days = [Some(today), today.checked_add_days(Days::new(1))];
    hours(prefs)
        .flat_map(|(_, hours)| [minutes(hours.from), minutes(hours.to)])
        .flatten()
        .flat_map(|minute| days.into_iter().flatten().map(move |day| (day, minute)))
        .filter_map(|(day, minute)| {
            day.and_hms_opt(u32::from(minute / 60), u32::from(minute % 60), 0)
        })
        .flat_map(|at| moments(&zone, at))
        .filter(|at| *at > now.timestamp_millis())
        .min()
        .and_then(|at| u64::try_from(at).ok())
}

/// When a clock in `zone` comes to `at` or passes over it, in Unix ms. One in
/// the hour the clocks skip comes as they skip it; one in the hour they
/// repeat comes twice, and what it changed is undone as they go back.
fn moments<Z: TimeZone>(zone: &Z, at: NaiveDateTime) -> Vec<i64> {
    const DAY: i64 = 24 * 60;
    let shown = |minutes: i64| zone.from_local_datetime(&(at + TimeDelta::minutes(minutes)));
    match shown(0) {
        MappedLocalTime::Single(one) => vec![one.timestamp_millis()],
        MappedLocalTime::Ambiguous(first, second) => {
            // The first minute shown again.
            let back = (1..DAY)
                .map_while(|minutes| match shown(-minutes) {
                    MappedLocalTime::Ambiguous(_, again) => Some(again.timestamp_millis()),
                    _ => None,
                })
                .last();
            let twice = [first, second].map(|one| one.timestamp_millis());
            twice.into_iter().chain(back).collect()
        }
        MappedLocalTime::None => (1..DAY)
            .find_map(|minutes| shown(minutes).earliest())
            .map(|one| one.timestamp_millis())
            .into_iter()
            .collect(),
    }
}

/// The day, Monday's 1, and the minute of it.
fn moment(now: DateTime<Local>) -> (u8, u16) {
    (
        now.weekday().number_from_monday() as u8,
        (now.hour() * 60 + now.minute()) as u16,
    )
}

/// The workspace `space`'s name: the one given, else its first.
pub fn space_name<'p>(prefs: &'p Prefs, space: &str) -> &'p str {
    let given = text(prefs, &format!("{NAME}{space}")).trim();
    if !given.is_empty() {
        return given;
    }
    SPACES
        .iter()
        .find(|(key, _)| *key == space)
        .map_or("", |&(_, name)| tr(name))
}

/// The servers of the workspace `space`, by id.
pub fn members<'p>(prefs: &'p Prefs, space: &str) -> impl Iterator<Item = &'p str> + use<'p> {
    text(prefs, &format!("{SERVERS}{space}")).split_whitespace()
}

/// The servers of `space` with `id` among them, or not, as they're kept.
pub fn with_member(prefs: &Prefs, space: &str, id: &str, inside: bool) -> String {
    let mut ids: Vec<&str> = members(prefs, space).filter(|one| *one != id).collect();
    if inside {
        ids.push(id);
    }
    ids.join(" ")
}

/// The workspace chosen, by its key; none while Workspaces is off.
fn lit(prefs: &Prefs) -> Option<&'static str> {
    let chosen = is_on(prefs, PlaceTools::Workspaces).then(|| text(prefs, LIT))?;
    SPACES
        .iter()
        .map(|(key, _)| *key)
        .find(|key| *key == chosen)
}

/// The servers the rail leaves out now.
pub struct Out<'a> {
    /// The only ones it lists, while a workspace shows.
    shown: Option<HashSet<&'a str>>,
    asleep: HashSet<&'a str>,
}

impl<'a> Out<'a> {
    pub fn of(prefs: &'a Prefs, state: &AppState) -> Self {
        let asleep = if hours(prefs).next().is_some() {
            let (day, minute) = moment(Local::now());
            asleep(prefs, day, minute).collect()
        } else {
            HashSet::new()
        };
        // A workspace with none of this account's servers would leave its
        // rail empty: another account's.
        let shown = lit(prefs)
            .map(|space| members(prefs, space).collect::<HashSet<&str>>())
            .filter(|ids| {
                let mut servers = state.servers.iter();
                servers.any(|server| ids.contains(server.id.as_str()))
            });
        Self { shown, asleep }
    }

    /// Whether the rail leaves `server` out: never the open one, nor the one
    /// with this account's call.
    pub fn leaves(&self, state: &AppState, server: &ChatServer) -> bool {
        let id = server.id.as_str();
        let out = self.asleep.contains(id)
            || self.shown.as_ref().is_some_and(|shown| !shown.contains(id));
        out && !matches!(&state.navigation, Navigation::Server(open) if open == id)
            && !(state.voice.active()
                && state
                    .voice
                    .room
                    .as_ref()
                    .is_some_and(|room| server.channels.contains(room)))
    }
}

/// The servers whose hours hide them at `minute` of `day`.
fn asleep(prefs: &Prefs, day: u8, minute: u16) -> impl Iterator<Item = &str> {
    hours(prefs)
        .filter(move |(_, hours)| hours.hides(day, minute))
        .map(|(id, _)| id)
}

/// What the rail shows of these plug-ins, for the lists' key: they're made
/// again when it changes. Zero while both are off.
pub fn rail_key(prefs: &Prefs) -> u64 {
    let spaces = is_on(prefs, PlaceTools::Workspaces);
    let timed = hours(prefs).next().is_some();
    if !spaces && !timed {
        return 0;
    }
    let mut hasher = DefaultHasher::new();
    if spaces {
        for (space, _) in SPACES {
            space_name(prefs, space).hash(&mut hasher);
            text(prefs, &format!("{SERVERS}{space}")).hash(&mut hasher);
        }
        lit(prefs).hash(&mut hasher);
    }
    if timed {
        let (day, minute) = moment(Local::now());
        for id in asleep(prefs, day, minute) {
            id.hash(&mut hasher);
        }
    }
    hasher.finish()
}

/// A workspace's button, as the rail shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Space {
    pub key: &'static str,
    pub name: String,
    pub lit: bool,
    /// The mentions in its servers that the rail leaves out now; on the one
    /// shown, those in servers of no workspace.
    pub mentions: u64,
}

/// The workspaces' buttons: none while Workspaces is off.
pub fn spaces(prefs: &Prefs, state: &AppState) -> Vec<Space> {
    if !is_on(prefs, PlaceTools::Workspaces) {
        return Vec::new();
    }
    let out = Out::of(prefs, state);
    let muted = crate::view_extras::MutedBadges::of(prefs);
    // Few rooms mention anyone, so each server left out looks among them.
    let rooms: Vec<_> = state
        .rooms
        .iter()
        .filter(|room| !room.direct && room.mentions > 0)
        .collect();
    let mut away: Vec<(&str, u64)> = Vec::new();
    if !rooms.is_empty() {
        for server in state.servers.iter().filter(|one| out.leaves(state, one)) {
            let mentions: u64 = rooms
                .iter()
                .filter(|room| server.channels.contains(&room.id))
                .filter(|room| !muted.quiet(server.muted, room.muted))
                .map(|room| room.mentions)
                .sum();
            if mentions > 0 {
                away.push((server.id.as_str(), mentions));
            }
        }
    }
    let grouped: HashSet<&str> = SPACES
        .iter()
        .flat_map(|(space, _)| members(prefs, space))
        .collect();
    let chosen = lit(prefs);
    SPACES
        .iter()
        .map(|&(key, _)| {
            let lit = chosen == Some(key);
            let mine: HashSet<&str> = members(prefs, key).collect();
            Space {
                key,
                name: space_name(prefs, key).to_owned(),
                lit,
                mentions: away
                    .iter()
                    .filter(|(id, _)| mine.contains(id) || (lit && !grouped.contains(id)))
                    .map(|(_, mentions)| mentions)
                    .sum(),
            }
        })
        .collect()
}

/// The workspaces' buttons in a row `across` wide, under the DM home: the
/// one shown on the accent's ground, and one with mentions out of sight in
/// its ink, their count in its tip.
pub fn buttons<'a>(ctx: Ctx<'a>, spaces: &'a [Space], across: f32) -> Option<Element<'a, Message>> {
    if spaces.is_empty() {
        return None;
    }
    let theme = ctx.look.theme;
    let shown = spaces
        .iter()
        .zip([Icon::Gamepad, Icon::ClipboardList, Icon::Users])
        .map(|(space, icon)| -> Element<'a, Message> {
            let label = if space.mentions > 0 {
                let mentions = t(format!("{} mentions", space.mentions));
                format!("{} · {mentions}", space.name)
            } else {
                space.name.clone()
            };
            let ink = if space.lit || space.mentions > 0 {
                theme.accent
            } else {
                theme.muted
            };
            let ground = if space.lit {
                crate::style::faded(theme.accent, 0.2)
            } else {
                Color::TRANSPARENT
            };
            let button = ctx
                .look
                .icon_button(icon, label, Message::PlaceTools(Event::Light(space.key)))
                .size(BUTTON, GLYPH)
                .ink(ink)
                .below();
            RightPress::new(crate::widgets::motion::ground(button, ground, 6.0), |_| {
                Message::PlaceTools(Event::Open(PlaceTools::Workspaces))
            })
            .into()
        });
    Some(container(row(shown).spacing(2)).center_x(across).into())
}

/// These plug-ins' rows in the menu of the server, channel or DM `id`.
pub fn rows(prefs: &Prefs, id: &str, server: bool) -> Vec<MenuRow> {
    let mut rows = Vec::new();
    if crate::floating_notes::offers(prefs) {
        rows.push(
            MenuRow::new(MenuAct::PlaceTools, tr("Notes"), Icon::StickyNote)
                .key(format!("note|{id}")),
        );
    }
    if server && is_on(prefs, PlaceTools::Workspaces) {
        let submenu = SPACES
            .iter()
            .map(|(space, _)| MenuRow {
                check: Check::Box(members(prefs, space).any(|one| one == id)),
                ..MenuRow::plain(MenuAct::PlaceTools, space_name(prefs, space).to_owned())
                    .key(format!("{space}|{id}"))
            })
            .collect();
        rows.push(MenuRow {
            submenu,
            ..MenuRow::new(MenuAct::PlaceTools, tr("Workspaces"), Icon::Folder)
        });
    }
    if server && is_on(prefs, PlaceTools::ServerHours) {
        let hidden = !text(prefs, &format!("{HOURS}{id}")).is_empty();
        rows.push(MenuRow {
            // A tick, not a checkbox, which would keep the menu open over
            // the hours to choose.
            check: if hidden { Check::Current } else { Check::None },
            ..MenuRow::new(
                MenuAct::PlaceTools,
                tr("Hide at Certain Hours"),
                Icon::Clock,
            )
            .key(format!("hours|{id}"))
        });
    }
    rows
}

/// A row of [`rows`] was chosen: what it does and the place's id, a bar
/// between. A workspace is named by its key.
pub fn menu_act(app: &mut App, key: &str, focus: Task<Message>) -> Task<Message> {
    let Some((what, id)) = key.split_once('|') else {
        return focus;
    };
    match what {
        "note" => app.notes_event(crate::floating_notes::Event::Open(id.to_owned())),
        "hours" => {
            let key = format!("{HOURS}{id}");
            if text(&app.layout.prefs, &key).is_empty() {
                keep(app, key, Hours::NIGHT.kept());
            }
            open(app, PlaceTools::ServerHours)
        }
        "order" | "order_back" | "order_put" => crate::own_order::menu_act(app, what, id, focus),
        space => {
            let prefs = &app.layout.prefs;
            let inside = members(prefs, space).any(|one| one == id);
            let next = with_member(prefs, space, id, !inside);
            keep(app, format!("{SERVERS}{space}"), next);
            Task::batch([focus, app.sync()])
        }
    }
}

/// Writes `text` under `key`; none forgets it.
pub(crate) fn keep(app: &mut App, key: String, text: String) {
    let kept = &mut app.layout.prefs.ms1_text;
    if !crate::layout::reads(app.client.root(), &key, kept.get_mut(&key)) {
        let why = tr(crate::layout::SEALED).to_owned();
        app.client.dispatch(Action::Notice(why));
        return;
    }
    if text.is_empty() {
        kept.remove(&key);
    } else {
        kept.insert(key, text);
    }
    crate::layout::store(app.client.root(), "ms1_text", &app.layout.prefs.ms1_text);
}

/// Plugins, with `plugin`'s settings over it.
pub(crate) fn open(app: &mut App, plugin: PlaceTools) -> Task<Message> {
    use crate::settings::{Event, Extra, Section};
    let opened = app.open_settings(Section::Extras);
    let shown = app.settings_event(Event::Extra(Some(Extra::PlaceTools(plugin))));
    Task::batch([opened, shown])
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Light(space) => {
            let prefs = &app.layout.prefs;
            let mut servers = app.client.state().servers.iter();
            // One with nothing to show says what to put in it.
            if !servers.any(|server| members(prefs, space).any(|id| id == server.id)) {
                return open(app, PlaceTools::Workspaces);
            }
            let next = if lit(prefs) == Some(space) { "" } else { space };
            keep(app, LIT.to_owned(), next.to_owned());
            // However many come and go, they move.
            app.rail.regrouping = true;
            let synced = app.sync();
            app.rail.regrouping = false;
            synced
        }
        Event::Open(plugin) => open(app, plugin),
        Event::Woke => app.sync(),
        Event::Order(event) => crate::own_order::update(app, event),
    }
}

/// Before the lists are made: when the next server hides or comes back, and
/// a server just joined put in the workspace shown.
pub fn sync(app: &mut App) {
    let prefs = &app.layout.prefs;
    app.place_tools.wake = hours(prefs)
        .next()
        .and_then(|_| next_change(prefs, &Local::now()));
    let Some(space) = lit(prefs) else {
        app.place_tools.known = None;
        return;
    };
    let state = app.client.state();
    let servers = || state.servers.iter().map(|server| &server.id);
    let before = app.place_tools.known.as_ref();
    let before = before.filter(|(account, _)| *account == state.account);
    if before.is_some_and(|(_, ids)| ids.iter().eq(servers())) {
        return;
    }
    // One more, not a list that has just come.
    let joined = before
        .filter(|(_, ids)| !ids.is_empty() && state.discord_online)
        .and_then(|(_, ids)| {
            let mut new = servers().filter(|id| !ids.contains(id));
            let one = new.next()?;
            new.next().is_none().then(|| one.clone())
        });
    let known = (state.account.clone(), servers().cloned().collect());
    app.place_tools.known = Some(known);
    if let Some(id) = joined {
        let next = with_member(&app.layout.prefs, space, &id, true);
        keep(app, format!("{SERVERS}{space}"), next);
    }
}

/// The longest it sleeps: a clock set to another time is noticed by then.
const LONGEST: u64 = 60 * 60 * 1000;

/// Wakes as the next server hides or comes back, as the computer wakes or its
/// network changes, and once an hour; none without hours.
pub fn subscription(app: &App) -> Option<Subscription<Message>> {
    let at = app.place_tools.wake?;
    Some(
        Subscription::run_with(at, |&at| {
            iced::futures::stream::unfold(network::changes(), move |mut changes| async move {
                // Woken a moment early, it asks for the same one again.
                let left = at.saturating_sub(backcord_core::clock::now_ms());
                let left = Duration::from_millis(left.clamp(250, LONGEST));
                // Either wakes it.
                drop(tokio::time::timeout(left, network::changed(&mut changes)).await);
                Some(((), changes))
            })
        })
        .map(|()| Message::PlaceTools(Event::Woke)),
    )
}

#[cfg(test)]
mod tests {
    use chrono::{FixedOffset, NaiveDate, NaiveTime};

    use super::*;

    fn prefs(on: PlaceTools, kept: &[(&str, &str)]) -> Prefs {
        let mut prefs = Prefs::default();
        prefs.ms1_on.insert(on.key().into(), true);
        for (key, text) in kept {
            prefs.ms1_text.insert((*key).into(), (*text).into());
        }
        prefs
    }

    #[test]
    fn hours_past_midnight_are_the_day_they_start_on() {
        // Friday's night.
        let night = Hours::read("23:00|08:00|5");
        assert!(night.hides(5, 23 * 60));
        assert!(night.hides(6, 7 * 60 + 59), "Saturday morning");
        assert!(!night.hides(6, 8 * 60), "over");
        assert!(!night.hides(5, 7 * 60), "Thursday's");
        assert!(!night.hides(6, 23 * 60));
        assert!(Hours::read("23:00|08:00|7").hides(1, 60), "Sunday's");
        let day = Hours::read("09:00|17:30|12345");
        assert!(day.hides(1, 9 * 60) && !day.hides(1, 17 * 60 + 30));
        assert!(!day.hides(6, 12 * 60));
        for unread in [
            "",
            "9|17:00|1234567",
            "25:00|08:00|1234567",
            "09:00|09:00|1",
        ] {
            assert!(!Hours::read(unread).hides(1, 9 * 60), "{unread}");
        }
    }

    #[test]
    fn hours_are_kept_as_typed_and_their_days_ticked() {
        let hours = Hours {
            from: "2|2:",
            to: "08:00",
            days: "15",
        };
        assert_eq!(hours.kept(), "22:|08:00|15");
        assert_eq!(hours.with_day(3), "135");
        assert_eq!(hours.with_day(5), "1");
        assert_eq!(Hours::read(&Hours::NIGHT.kept()), Hours::NIGHT);
    }

    #[test]
    fn the_next_change_is_the_first_after_now_and_none_without_hours() {
        let now = Local
            .with_ymd_and_hms(2026, 1, 14, 22, 0, 0)
            .earliest()
            .expect("a time");
        let set = prefs(
            PlaceTools::ServerHours,
            &[("hours:a", "23:00|08:00|1"), ("hours:b", "21:00|nope|1")],
        );
        let at = |minutes: i64| (now + TimeDelta::minutes(minutes)).timestamp_millis() as u64;
        assert_eq!(next_change(&set, &now), Some(at(60)));
        let later = now + TimeDelta::minutes(60);
        assert_eq!(next_change(&set, &later), Some(at(600)), "not the same one");
        let mut off = set;
        off.ms1_on.clear();
        assert_eq!(next_change(&off, &now), None);
        assert_eq!(rail_key(&off), 0);
    }

    /// Rome in 2026: an hour ahead of UTC, two from 29 March to 25 October,
    /// both at 01:00 UTC.
    #[derive(Clone, Debug)]
    struct Rome;

    impl Rome {
        fn ahead(hours: i32) -> FixedOffset {
            FixedOffset::east_opt(hours * 3600).expect("an offset")
        }
    }

    impl TimeZone for Rome {
        type Offset = FixedOffset;

        fn from_offset(_: &FixedOffset) -> Self {
            Self
        }

        fn offset_from_local_date(&self, day: &NaiveDate) -> MappedLocalTime<FixedOffset> {
            self.offset_from_local_datetime(&day.and_time(NaiveTime::MIN))
        }

        fn offset_from_local_datetime(&self, at: &NaiveDateTime) -> MappedLocalTime<FixedOffset> {
            let suits = |hours: i64| {
                let ahead = Self::ahead(hours as i32);
                let utc = *at - TimeDelta::hours(hours);
                (self.offset_from_utc_datetime(&utc) == ahead).then_some(ahead)
            };
            match (suits(2), suits(1)) {
                (Some(first), Some(second)) => MappedLocalTime::Ambiguous(first, second),
                (Some(one), None) | (None, Some(one)) => MappedLocalTime::Single(one),
                (None, None) => MappedLocalTime::None,
            }
        }

        fn offset_from_utc_date(&self, day: &NaiveDate) -> FixedOffset {
            self.offset_from_utc_datetime(&day.and_time(NaiveTime::MIN))
        }

        fn offset_from_utc_datetime(&self, utc: &NaiveDateTime) -> FixedOffset {
            let turns = |month, day| {
                let day = NaiveDate::from_ymd_opt(2026, month, day).expect("a day");
                day.and_hms_opt(1, 0, 0).expect("a time")
            };
            let summer = *utc >= turns(3, 29) && *utc < turns(10, 25);
            Self::ahead(if summer { 2 } else { 1 })
        }
    }

    /// The changes of hours from 02:30 to 05:00 after `day` begins in Rome, in
    /// minutes from then.
    fn changes_on(month: u32, day: u32, count: usize) -> Vec<i64> {
        let set = prefs(
            PlaceTools::ServerHours,
            &[("hours:a", "02:30|05:00|1234567")],
        );
        let began = Rome
            .with_ymd_and_hms(2026, month, day, 0, 0, 0)
            .single()
            .expect("a midnight");
        let mut now = began;
        (0..count)
            .map(|_| {
                let next = next_change(&set, &now).expect("a change") as i64;
                now = Rome.timestamp_millis_opt(next).single().expect("a time");
                (now - began).num_minutes()
            })
            .collect()
    }

    #[test]
    fn hours_follow_the_clocks_as_they_go_forward_and_back() {
        assert_eq!(changes_on(1, 14, 2), [150, 300]);
        // 02:00 is 03:00: 02:30 is passed over then.
        assert_eq!(changes_on(3, 29, 2), [120, 240]);
        // 03:00 is 02:00 again: hidden at 02:30, back, and hidden again.
        assert_eq!(changes_on(10, 25, 4), [150, 180, 210, 360]);
    }

    #[test]
    fn a_workspace_is_named_and_filled() {
        let mut set = prefs(
            PlaceTools::Workspaces,
            &[
                ("workspace_name:2", " Office "),
                ("workspace_servers:2", "a b"),
            ],
        );
        assert_eq!(space_name(&set, "1"), tr("Games"));
        assert_eq!(space_name(&set, "2"), "Office");
        assert_eq!(with_member(&set, "2", "c", true), "a b c");
        assert_eq!(with_member(&set, "2", "a", true), "b a", "once");
        assert_eq!(with_member(&set, "2", "a", false), "b");
        assert_eq!(lit(&set), None);
        let key = rail_key(&set);
        set.ms1_text.insert(LIT.into(), "2".into());
        assert_eq!(lit(&set), Some("2"));
        assert_ne!(rail_key(&set), key, "the rail is made again");
        // Another computer's: sealed, it's no name and no list.
        for key in ["workspace_name:2", "workspace_servers:2"] {
            set.ms1_text.insert(key.into(), "bck-sealed-1:AAAA".into());
        }
        assert_eq!(space_name(&set, "2"), tr("Work"));
        assert_eq!(members(&set, "2").count(), 0);
    }
}
