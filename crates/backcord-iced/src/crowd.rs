//! Move People, from a voice channel's menu or the menu of several picked,
//! for who may move members: those of a role to one channel, teams by chance
//! each to their own, and who sat where saved and put back. It shows who
//! goes where before anything does; Move sends them as a drag of them all
//! does (`picks::send_each`). With it, or by a banner after, the time to
//! bring them back: one sleep until it comes, waking each minute only while
//! its banner shows. The core's `crowd.rs` works out who and where.
//!
//! A plan has several saved places in an order, such as an event night's:
//! Move loads one and goes on to the next. With Preview Group Moves on
//! (`settings/pages/channel_extras_page.rs`), the dialog also asks before any
//! other move of several people at once ([`asks`]).

use std::collections::{BTreeSet, HashMap};

use backcord_core::{
    application::{
        Action, Application, CrowdRoom, Fate, Picked, Seating, Teams, bring_back_wait, shuffle,
    },
    backcord_discord::cache::{
        PLAN_STEPS, SEATS_KEPT, SEATS_NAME, SavedSeats, SeatsChange, change_saved_seats_soon,
        read_saved_seats,
    },
    clock,
    discord::{parse_room, room_id},
};
use backcord_iced_kit::i18n::{t, tf, tr};
use iced::{
    Alignment, Element, Length, Subscription, Task,
    widget::{button, column, container, row, text},
};

use crate::{
    app::{App, Message},
    controls::{self, Kind, action, choices_within},
    ctx::Ctx,
    dialog::buttons,
    elide::elide,
    form,
    moments::{Moment, sleep_until},
    settings::channel_extras_page::{ChannelExtras, is_on},
    widgets::{
        press::{Role, key_row},
        scroll_view,
    },
};

const WIDTH: f32 = 520.0;
/// How tall the list of who goes where is at most, and how many it names.
const LIST: f32 = 220.0;
const NAMED: usize = 100;
const NAME_FIELD: &str = "saved-places-name";
/// How many teams are offered at most, and the sizes of one.
const MOST_TEAMS: usize = 25;
const SIZES: [usize; 13] = [1, 2, 3, 4, 5, 6, 8, 10, 12, 15, 20, 25, 50];
/// The minutes after which people are brought back.
const MINUTES: [u64; 8] = [5, 10, 15, 20, 30, 45, 60, 120];

const NO_KEY: &str = "They weren't saved: BACKCORD can't encrypt them on this computer now.";
const FULL: &str = "You can save at most 20 places for a server. Delete one first.";
const TAKEN: &str = "There are places saved with that name already.";
const PLAN_TAKEN: &str = "There's a plan with that name already.";
const PLANS_FULL: &str = "You can keep at most 20 plans for a server. Delete one first.";
const PLAN_OVER: &str = "That was the plan's last step.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Role,
    Teams,
    Saved,
    Plans,
    /// People to move given with where, which only waits for Move or
    /// Cancel: no tab of its own.
    Given,
}

const TABS: [(Tab, &str); 4] = [
    (Tab::Role, "By role"),
    (Tab::Teams, "Teams"),
    (Tab::Saved, "Saved places"),
    (Tab::Plans, "Plans"),
];

/// What goes with the move of those given, once Move is pressed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Then {
    #[default]
    Nothing,
    /// The picking ends.
    ClearPicks,
    /// The time set to bring them back goes.
    Back,
}

/// Whom it's about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Whom {
    /// Those in the voice channel whose menu it opened from.
    #[default]
    Here,
    /// Everyone in the server's voice channels.
    Everywhere,
    /// Those picked together as it opened.
    Picked,
}

/// Its lists that open under a box, one at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    Whom,
    Roles,
    To,
    Number,
    /// A team's voice channel.
    Team(usize),
    Minutes,
    Back,
    /// The places a plan may have as its next step.
    Step,
}

/// The places saved, read from disk as their tab first shows.
#[derive(Debug, Default)]
enum Kept {
    #[default]
    Unasked,
    Reading,
    /// They couldn't be read now.
    Unread,
    Read(Vec<SavedSeats>),
}

/// What's kept of it: the dialog while it's open, whether closing the
/// window said that a time set ends with it, and the plan under way.
#[derive(Debug, Default)]
pub struct State {
    pub shown: Option<Shown>,
    warned: bool,
    under_way: Option<UnderWay>,
}

/// A plan some of whose steps were loaded, and the one that's next.
#[derive(Debug)]
struct UnderWay {
    server: String,
    plan: String,
    step: usize,
}

impl UnderWay {
    fn is(&self, server: &str, plan: &str) -> bool {
        self.server == server && self.plan == plan
    }
}

/// The dialog while it's open.
#[derive(Debug, Default)]
pub struct Shown {
    /// The voice channel it's about, whose server's they all are.
    place: String,
    tab: Tab,
    whom: Whom,
    picked: Vec<Picked>,
    roles: Vec<String>,
    to: String,
    /// This account moves too.
    me: bool,
    /// Those left where they are, by a click on their row.
    held: BTreeSet<String>,
    /// Teams of so many each, rather than so many teams.
    sized: bool,
    count: usize,
    size: usize,
    /// Everyone in the order of chance the teams are dealt from.
    order: Vec<Picked>,
    /// The open voice channels, the first team's first.
    rooms: Vec<String>,
    kept: Kept,
    /// The places to put back, and those whose name is being changed or
    /// that wait for a second click to go, by name.
    chosen: Option<String>,
    renaming: Option<String>,
    deleting: Option<String>,
    /// The plan chosen, by name, and which of its steps loads next.
    plan: Option<String>,
    step: usize,
    /// Whom [`Tab::Given`] moves to `to`, and what goes with it.
    given: Vec<Picked>,
    then: Then,
    name: String,
    said: Option<&'static str>,
    /// Bring them back, after how many of [`MINUTES`], where, and everyone
    /// in the channels used rather than those moved.
    back: bool,
    after: usize,
    back_to: String,
    back_all: bool,
    list: Option<List>,
}

#[derive(Clone, Debug)]
pub enum Event {
    Close,
    Tab(usize),
    /// A box pressed: its list opens, or closes.
    List(List),
    Whom(Whom),
    Role(String),
    To(String),
    Me(bool),
    /// Someone's row: they stay where they are, or go after all.
    Hold(String),
    Sized(bool),
    Number(usize),
    Shuffle,
    Team(usize, String),
    /// The places saved came from disk.
    Read(Option<Vec<SavedSeats>>),
    Choose(String),
    Name(String),
    Save,
    Rename(String),
    Delete(String),
    /// A plan's step: chosen, put one place earlier, or taken out, by its
    /// place; and places added as its last.
    Step(usize),
    StepUp(usize),
    StepOut(usize),
    StepIn(String),
    Back(bool),
    After(usize),
    BackTo(String),
    BackAll(bool),
    Move,
    /// A time set may have come.
    Due,
    /// A banner's buttons, by the voice channel people go back to.
    BackNow(String),
    BackLater(String),
    BackCancel(String),
}

fn message(event: Event) -> Message {
    Message::Crowd(event)
}

/// The server's id of a voice channel.
fn server_of(place: &str) -> &str {
    parse_room(place).map_or("", |(server, _)| server)
}

/// Who'd go where, before it's known whether they may.
#[derive(Debug, Default)]
struct Wanted {
    group: Vec<(Picked, String)>,
    /// Those held out of the teams.
    out: Vec<Picked>,
    /// How many are left out as their roles aren't known.
    unknown: usize,
    /// How many came to voice since the teams were made.
    came: usize,
    /// There are fewer channels than teams.
    short: bool,
}

impl Shown {
    fn new(core: &Application, place: &str) -> Self {
        let picked: Vec<Picked> = core
            .in_voice(&core.state.picked)
            .into_iter()
            .map(|(who, _)| who)
            .filter(|who| server_of(&who.place) == server_of(place))
            .collect();
        let rooms: Vec<String> = core
            .crowd_rooms(place)
            .into_iter()
            .filter(|room| room.open)
            .map(|room| room.room)
            .collect();
        let to = rooms.iter().find(|room| *room != place);
        let mut shown = Self {
            place: place.to_owned(),
            whom: if picked.len() > 1 {
                Whom::Picked
            } else {
                Whom::Here
            },
            picked,
            to: to.cloned().unwrap_or_default(),
            back_to: place.to_owned(),
            count: 2,
            size: 5,
            after: 1,
            rooms,
            ..Self::default()
        };
        shown.shuffle(core);
        shown
    }

    /// Those it's about, where each is now.
    fn crowd(&self, core: &Application) -> Vec<Picked> {
        let there = match self.whom {
            Whom::Here => core.crowd(&self.place, Some(&self.place)),
            Whom::Everywhere => core.crowd(&self.place, None),
            Whom::Picked => core.in_voice(&self.picked),
        };
        there.into_iter().map(|(who, _)| who).collect()
    }

    fn shuffle(&mut self, core: &Application) {
        self.order = self.crowd(core);
        shuffle(&mut self.order, None);
    }

    /// The places saved called so, or the plan.
    fn kept(&self, name: &str, plan: bool) -> Option<&SavedSeats> {
        let Kept::Read(kept) = &self.kept else {
            return None;
        };
        kept.iter().find(|seats| {
            seats.server == server_of(&self.place)
                && seats.name == name
                && seats.steps.is_some() == plan
        })
    }

    /// The steps of the plan chosen.
    fn steps(&self) -> &[String] {
        let plan = self.plan.as_deref().and_then(|name| self.kept(name, true));
        plan.and_then(|plan| plan.steps.as_deref())
            .unwrap_or_default()
    }

    /// The places to put back now: those chosen, or the plan's step.
    fn chosen(&self) -> Option<&SavedSeats> {
        let name = if self.tab == Tab::Plans {
            self.steps().get(self.step).map(String::as_str)
        } else {
            self.chosen.as_deref()
        };
        self.kept(name?, false)
    }

    /// Changes the steps of the plan chosen, here and on disk; whether
    /// it's kept.
    fn change_steps(&mut self, change: impl FnOnce(&mut Vec<String>)) -> bool {
        let Some(name) = self.plan.clone() else {
            return false;
        };
        let mut steps = self.steps().to_vec();
        change(&mut steps);
        steps.truncate(PLAN_STEPS);
        let last = steps.len().saturating_sub(1);
        let server = server_of(&self.place).to_owned();
        let kept = self.change(SeatsChange::Steps {
            server,
            name,
            steps,
        });
        if kept {
            self.step = self.step.min(last);
        }
        kept
    }

    fn wanted(&self, core: &Application) -> Wanted {
        let me = core.state.discord_user.as_deref();
        let left = |user: &str| !self.me && Some(user) == me;
        let mut wanted = Wanted::default();
        match self.tab {
            Tab::Role => {
                let mut crowd = self.crowd(core);
                crowd.retain(|who| !left(&who.user));
                if self.roles.is_empty() {
                    return wanted;
                }
                let (held, unknown) = core.with_roles(crowd, &self.roles);
                wanted.unknown = unknown;
                wanted.group = held.into_iter().map(|who| (who, self.to.clone())).collect();
            }
            Tab::Teams => {
                let known: BTreeSet<&str> = self.order.iter().map(|who| &*who.user).collect();
                let crowd = self.crowd(core);
                wanted.came = crowd
                    .iter()
                    .filter(|who| !left(&who.user) && !known.contains(who.user.as_str()))
                    .count();
                let (out, going): (Vec<Picked>, Vec<Picked>) = self
                    .order
                    .iter()
                    .filter(|who| !left(&who.user))
                    .cloned()
                    .partition(|who| self.held.contains(&who.user));
                wanted.out = out;
                let teams = self.teams().of(going.len());
                wanted.short = teams > self.rooms.len();
                if !wanted.short {
                    let dealt = going.into_iter().enumerate();
                    wanted.group = dealt
                        .map(|(at, who)| (who, self.rooms[at % teams].clone()))
                        .collect();
                    // A team's people together, the first's first.
                    let place = |room: &String| self.rooms.iter().position(|known| known == room);
                    wanted.group.sort_by_cached_key(|(_, room)| place(room));
                }
            }
            Tab::Given => {
                let given = self.given.iter();
                wanted.group = given.map(|who| (who.clone(), self.to.clone())).collect();
            }
            Tab::Saved | Tab::Plans => {
                let server = server_of(&self.place);
                let seats = self
                    .chosen()
                    .map_or(&[][..], |saved| saved.seats.as_slice());
                wanted.group = seats
                    .iter()
                    .filter(|(user, _)| !left(user))
                    .map(|(user, channel)| {
                        let who = Picked {
                            place: self.place.clone(),
                            user: user.clone(),
                        };
                        (who, room_id(server, channel))
                    })
                    .collect();
            }
        }
        wanted
    }

    fn teams(&self) -> Teams {
        if self.sized {
            Teams::Size(self.size)
        } else {
            Teams::Count(self.count)
        }
    }

    /// Those of `wanted` who aren't held out: whom Move sends.
    fn going(&self, wanted: Wanted) -> Vec<(Picked, String)> {
        let mut group = wanted.group;
        group.retain(|(who, _)| !self.held.contains(&who.user));
        group
    }

    /// Makes a change to the places saved, here and on disk; whether it's
    /// kept.
    fn change(&mut self, change: SeatsChange) -> bool {
        let Kept::Read(kept) = &mut self.kept else {
            return false;
        };
        if !change_saved_seats_soon(change.clone()) {
            self.said = Some(NO_KEY);
            return false;
        }
        change.apply(kept);
        self.said = None;
        true
    }

    /// Save, or the new name of the places being renamed.
    fn save(&mut self, core: &Application) {
        let name: String = self.name.trim().chars().take(SEATS_NAME).collect();
        let name = name.trim_end().to_owned();
        let server = server_of(&self.place).to_owned();
        let Kept::Read(kept) = &self.kept else {
            return;
        };
        if name.is_empty() {
            return;
        }
        let plan = self.tab == Tab::Plans;
        let mut own = kept.iter().filter(|seats| seats.server == server);
        let same = own.clone().filter(|seats| seats.steps.is_some() == plan);
        let count = same.count();
        let taken = own
            .find(|seats| seats.name == name)
            .map(|seats| seats.steps.is_some());
        let change = match self.renaming.clone() {
            Some(from) if from == name => {
                self.renaming = None;
                self.name.clear();
                return;
            }
            _ if taken.is_some() => {
                self.said = Some(if taken == Some(true) {
                    PLAN_TAKEN
                } else {
                    TAKEN
                });
                return;
            }
            Some(from) => SeatsChange::Rename {
                server,
                from,
                to: name.clone(),
            },
            None if count >= SEATS_KEPT => {
                self.said = Some(if plan { PLANS_FULL } else { FULL });
                return;
            }
            None if plan => SeatsChange::Save(SavedSeats {
                server,
                name: name.clone(),
                at: clock::now_ms(),
                seats: Vec::new(),
                steps: Some(Vec::new()),
            }),
            None => SeatsChange::Save(SavedSeats {
                server,
                name: name.clone(),
                at: clock::now_ms(),
                seats: core
                    .crowd(&self.place, None)
                    .into_iter()
                    .filter_map(|(who, _)| {
                        let (_, channel) = parse_room(&who.place)?;
                        Some((who.user, channel.to_owned()))
                    })
                    .collect(),
                steps: None,
            }),
        };
        if self.change(change) {
            if !plan {
                self.chosen = Some(name);
            } else {
                // Renamed, the one chosen stays at its step.
                if self.renaming.is_none() || self.renaming != self.plan {
                    self.step = 0;
                }
                self.plan = Some(name);
            }
            self.renaming = None;
            self.name.clear();
        }
    }
}

/// Opens it for the voice channel `place`, about those picked together if
/// any are.
pub fn open(app: &mut App, place: &str) -> Task<Message> {
    if !app.client.app.moves_people(place) {
        return Task::none();
    }
    let mut shown = Shown::new(&app.client.app, place);
    // A plan under way goes on where it was, unless it's about some picked.
    let under_way = app.crowd.under_way.as_ref();
    let next = under_way
        .filter(|plan| plan.server == server_of(place) && shown.whom != Whom::Picked)
        .map(|plan| (plan.plan.clone(), plan.step));
    let plans = next.is_some();
    if let Some((plan, step)) = next {
        shown.plan = Some(plan);
        shown.step = step;
    }
    app.crowd.shown = Some(shown);
    if !plans {
        return Task::none();
    }
    let tab = TABS.iter().position(|(tab, _)| *tab == Tab::Plans);
    update(app, Event::Tab(tab.unwrap_or_default()))
}

/// Whether it asks first, as Preview Group Moves has it: then nobody of
/// `people` goes to the voice channel `to` before Move is pressed. One alone
/// isn't asked about.
pub fn asks(app: &mut App, people: &[Picked], to: &str, then: Then) -> bool {
    if people.len() < 2 || !previews(app) {
        return false;
    }
    // Wherever they were picked, it's the server of `to` they're moved in.
    let given = people.iter().map(|who| Picked {
        place: to.to_owned(),
        user: who.user.clone(),
    });
    app.crowd.shown = Some(Shown {
        place: to.to_owned(),
        tab: Tab::Given,
        given: given.collect(),
        then,
        to: to.to_owned(),
        me: true,
        ..Shown::default()
    });
    true
}

fn previews(app: &App) -> bool {
    is_on(&app.layout.prefs, ChannelExtras::MovePreview)
}

/// Escape: an open list closes first.
pub fn escape(app: &mut App) -> Task<Message> {
    match &mut app.crowd.shown {
        Some(shown) if shown.list.is_some() => shown.list = None,
        shown => *shown = None,
    }
    Task::none()
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Move => return go(app),
        Event::Due => {
            let (now, look) = (clock::now_ms(), clock::look());
            if previews(app) {
                app.client.app.hold_bring_backs(now);
            }
            for group in app.client.app.bring_back_due(now, look) {
                bring(app, &group);
            }
            return app.sync();
        }
        Event::BackNow(to) => {
            if previews(app) {
                let group = app.client.app.bring_back_group(&to);
                let to = group.first().map(|(_, to)| to.clone());
                let people: Vec<Picked> = group.into_iter().map(|(who, _)| who).collect();
                if to.is_some_and(|to| asks(app, &people, &to, Then::Back)) {
                    return app.sync();
                }
            }
            let group = app.client.app.bring_back_now(&to);
            bring(app, &group);
            return app.sync();
        }
        Event::BackLater(to) => {
            app.client.app.later_bring_back(&to, clock::now_ms());
            return app.sync();
        }
        Event::BackCancel(to) => {
            app.client.app.cancel_bring_back(&to);
            return app.sync();
        }
        Event::Close => {
            app.crowd.shown = None;
            return Task::none();
        }
        _ => {}
    }
    let core = &app.client.app;
    let Some(shown) = &mut app.crowd.shown else {
        return Task::none();
    };
    // A choice closes the list it's from; roles are ticked one after another.
    if !matches!(event, Event::List(_) | Event::Role(_) | Event::Read(_)) {
        shown.list = None;
    }
    if !matches!(event, Event::Delete(_)) {
        shown.deleting = None;
    }
    match event {
        Event::Tab(at) => {
            shown.tab = TABS.get(at).map_or(Tab::Role, |(tab, _)| *tab);
            shown.said = None;
            // A name being changed is of the tab it began in.
            if shown.renaming.take().is_some() {
                shown.name.clear();
            }
            let saved = matches!(shown.tab, Tab::Saved | Tab::Plans);
            if saved && matches!(shown.kept, Kept::Unasked) {
                shown.kept = Kept::Reading;
                return Task::perform(
                    async {
                        let read = tokio::task::spawn_blocking(read_saved_seats).await;
                        read.ok().flatten()
                    },
                    |kept| message(Event::Read(kept)),
                );
            }
        }
        Event::List(list) => shown.list = (shown.list != Some(list)).then_some(list),
        Event::Whom(whom) => {
            shown.whom = whom;
            shown.shuffle(core);
        }
        Event::Role(role) => {
            if shown.roles.contains(&role) {
                shown.roles.retain(|known| *known != role);
            } else {
                shown.roles.push(role);
            }
        }
        Event::To(room) => shown.to = room,
        Event::Me(me) => shown.me = me,
        Event::Hold(user) => {
            if !shown.held.remove(&user) {
                shown.held.insert(user);
            }
        }
        Event::Sized(sized) => shown.sized = sized,
        Event::Number(number) if shown.sized => shown.size = number,
        Event::Number(number) => shown.count = number,
        Event::Shuffle => shown.shuffle(core),
        // The team that had that channel takes this one's.
        Event::Team(team, room) => {
            if let Some(at) = shown.rooms.iter().position(|known| *known == room)
                && team < shown.rooms.len()
            {
                shown.rooms.swap(team, at);
            }
        }
        Event::Read(kept) => shown.kept = kept.map_or(Kept::Unread, Kept::Read),
        Event::Choose(name) if shown.tab == Tab::Plans => {
            if shown.plan.as_ref() != Some(&name) {
                let under_way = app.crowd.under_way.as_ref();
                shown.step = under_way
                    .filter(|plan| plan.is(server_of(&shown.place), &name))
                    .map_or(0, |plan| plan.step);
            }
            shown.plan = Some(name);
            shown.said = None;
        }
        Event::Choose(name) => shown.chosen = Some(name),
        Event::Step(step) => {
            shown.step = step;
            shown.said = None;
        }
        // The step that loads next stays the same one.
        Event::StepUp(step) if step > 0 => {
            let kept = shown.change_steps(|steps| {
                if step < steps.len() {
                    steps.swap(step - 1, step);
                }
            });
            if kept && shown.step == step {
                shown.step -= 1;
            } else if kept && shown.step == step - 1 {
                shown.step += 1;
            }
        }
        Event::StepUp(_) => {}
        Event::StepOut(step) => {
            let next = shown.step;
            let kept = shown.change_steps(|steps| {
                if step < steps.len() {
                    steps.remove(step);
                }
            });
            if kept && step < next {
                shown.step = next - 1;
            }
        }
        Event::StepIn(name) => {
            shown.change_steps(|steps| steps.push(name));
        }
        Event::Name(name) => {
            shown.name = name.chars().take(SEATS_NAME).collect();
            shown.said = None;
        }
        Event::Save => {
            let from = shown.renaming.clone();
            shown.save(core);
            // The plan under way keeps its place under its new name.
            if shown.tab == Tab::Plans
                && shown.renaming.is_none()
                && let (Some(from), Some(name)) = (from, &shown.plan)
                && let Some(plan) = &mut app.crowd.under_way
                && plan.is(server_of(&shown.place), &from)
            {
                plan.plan.clone_from(name);
            }
        }
        Event::Rename(name) => {
            shown.name.clone_from(&name);
            shown.renaming = Some(name);
            return iced::widget::operation::focus(NAME_FIELD);
        }
        Event::Delete(name) => {
            if shown.deleting.as_ref() != Some(&name) {
                shown.deleting = Some(name);
            } else if shown.change(SeatsChange::Delete {
                server: server_of(&shown.place).to_owned(),
                name,
            }) {
                shown.deleting = None;
                shown.renaming = None;
            }
        }
        Event::Back(back) => shown.back = back,
        Event::After(after) => shown.after = after,
        Event::BackTo(room) => shown.back_to = room,
        Event::BackAll(all) => shown.back_all = all,
        Event::Move
        | Event::Due
        | Event::BackNow(_)
        | Event::BackLater(_)
        | Event::BackCancel(_)
        | Event::Close => {}
    }
    follow(&mut app.crowd.under_way, shown);
    Task::none()
}

/// The plan under way goes on from the step chosen as it shows, and ends
/// with the plan.
fn follow(under_way: &mut Option<UnderWay>, shown: &Shown) {
    let server = server_of(&shown.place);
    let Some(plan) = under_way.as_mut().filter(|plan| plan.server == server) else {
        return;
    };
    if shown.tab != Tab::Plans || !matches!(shown.kept, Kept::Read(_)) {
        return;
    }
    if shown.kept(&plan.plan, true).is_none() {
        *under_way = None;
    } else if shown.plan.as_ref() == Some(&plan.plan) {
        plan.step = shown.step;
    }
}

/// Move: those shown go, each to their channel, and the time to bring them
/// back is set if asked.
fn go(app: &mut App) -> Task<Message> {
    let core = &app.client.app;
    let Some(shown) = &app.crowd.shown else {
        return Task::none();
    };
    let group = shown.going(shown.wanted(core));
    let moved: Vec<(String, String)> = core
        .seating(&group)
        .seats
        .into_iter()
        .filter(|seat| seat.fate == Fate::Goes)
        .map(|seat| (seat.who.user, seat.to))
        .collect();
    if moved.is_empty() || !core.state.discord_online {
        return Task::none();
    }
    let back = shown.back.then(|| {
        let after = MINUTES.get(shown.after).copied().unwrap_or(MINUTES[0]);
        let until = clock::now_ms() + after * 60_000;
        (shown.back_to.clone(), until, shown.back_all)
    });
    let (tab, then) = (shown.tab, shown.then);
    if tab == Tab::Plans {
        go_on(&mut app.crowd);
    } else {
        app.crowd.shown = None;
    }
    crate::picks::send_each(app, &group);
    if let Some((to, until, everyone)) = back {
        app.client.app.set_bring_back(&to, until, moved, everyone);
        app.crowd.warned = false;
    }
    if let (Then::Back, Some((_, to))) = (then, group.first()) {
        app.client.app.cancel_bring_back(to);
    }
    if tab != Tab::Given || then == Then::ClearPicks {
        app.client.dispatch(Action::ClearPicks);
    }
    app.sync()
}

/// A step of the plan was loaded: the dialog stays for the next, where the
/// plan goes on from as it opens again, until its last.
fn go_on(state: &mut State) {
    let Some(shown) = &mut state.shown else {
        return;
    };
    let next = shown.step + 1;
    let over = next >= shown.steps().len();
    if !over {
        shown.step = next;
    }
    shown.said = over.then_some(PLAN_OVER);
    let plan = shown.plan.clone().filter(|_| !over);
    state.under_way = plan.map(|plan| UnderWay {
        server: server_of(&shown.place).to_owned(),
        plan,
        step: next,
    });
}

fn bring(app: &mut App, group: &[(Picked, String)]) {
    if !group.is_empty() {
        crate::picks::send_each(app, group);
    }
}

/// The window's close button would end BACKCORD, and a time set to bring
/// people back with it: whether a notice says so first. The next press
/// closes it.
pub fn holds_close(app: &mut App) -> bool {
    if app.crowd.warned || app.client.state().bring_backs().next().is_none() {
        return false;
    }
    app.crowd.warned = true;
    app.client.app.state.notice = Some(
        tr("Nobody will be brought back once BACKCORD closes. Close it again to quit.").to_owned(),
    );
    true
}

/// While a time is set, one sleep until it comes, or until its banner counts
/// a minute less while the window shows it.
pub fn subscription(app: &App) -> Option<Subscription<Message>> {
    let backs = app.client.state().bring_backs();
    let until: Vec<u64> = backs
        .filter(|back| !back.late)
        .map(|back| back.until)
        .collect();
    let shown = app.shell.window.is_some() && !app.shell.minimized;
    (!until.is_empty()).then(|| {
        Subscription::run_with((until, shown), |(until, shown)| {
            iced::futures::stream::unfold((until.clone(), *shown), |(until, shown)| async move {
                let now = clock::now_ms();
                let due = now.saturating_add(bring_back_wait(&until, now, shown));
                sleep_until(Moment::Clock(due)).await;
                Some(((), (until, shown)))
            })
        })
        .map(|()| message(Event::Due))
    })
}

/// A box with a list of the voice channels `rooms` under it.
fn room_list<'a>(
    ctx: Ctx<'a>,
    rooms: &[&CrowdRoom],
    current: &str,
    open: bool,
    list: List,
    pick: impl Fn(String) -> Event + 'a,
) -> Element<'a, Message> {
    let ids: Vec<String> = rooms.iter().map(|room| room.room.clone()).collect();
    form::dropdown(
        rooms.iter().map(|room| room.name.clone()).collect(),
        rooms.iter().position(|room| room.room == current),
        open,
        message(Event::List(list)),
        move |at| message(pick(ids[at].clone())),
    )
    .view(ctx.look)
}

/// The dialog, while it's open.
pub fn view<'a>(shown: Option<&'a Shown>, ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let shown = shown?;
    let theme = ctx.look.theme;
    let core = ctx.app;
    let rooms = core.crowd_rooms(&shown.place);
    let open: Vec<&CrowdRoom> = rooms.iter().filter(|room| room.open).collect();
    let mut body = vec![
        ctx.look
            .dialog_head(tr("Move people"), message(Event::Close)),
    ];
    if let Some(current) = TABS.iter().position(|(tab, _)| *tab == shown.tab) {
        body.push(choices_within(
            theme,
            &TABS.map(|(_, name)| tr(name)),
            current,
            WIDTH - 40.0,
            |at| message(Event::Tab(at)),
        ));
    }
    match shown.tab {
        Tab::Role => {
            body.push(whom(shown, ctx, &rooms));
            by_role(shown, ctx, &open, &mut body);
        }
        Tab::Teams => {
            body.push(whom(shown, ctx, &rooms));
            teams(shown, ctx, &open, &mut body);
        }
        Tab::Saved | Tab::Plans => saved(shown, ctx, &mut body),
        Tab::Given => {}
    }
    let wanted = shown.wanted(core);
    let seating = core.seating(&wanted.group);
    let count = seating
        .seats
        .iter()
        .filter(|seat| seat.fate == Fate::Goes && !shown.held.contains(&seat.who.user))
        .count();
    let me = core.state.discord_user.as_deref();
    preview(shown, ctx, &rooms, &wanted, &seating, &mut body);
    let given = shown.tab == Tab::Given;
    if !given
        && core
            .crowd(&shown.place, None)
            .iter()
            .any(|(who, _)| Some(who.user.as_str()) == me)
    {
        let to = message(Event::Me(!shown.me));
        body.push(form::switch(tr("Move me too"), shown.me, Some(to)).view(ctx.look));
    }
    if !given {
        bring_back(shown, ctx, &open, &mut body);
    }
    let ready = count > 0 && core.state.discord_online;
    body.push(buttons([
        action(
            theme,
            tr("Cancel"),
            Kind::Ghost,
            Some(message(Event::Close)),
        )
        .into(),
        action(
            theme,
            tf("Move {} people", &[count.to_string()]),
            Kind::Primary,
            ready.then(|| message(Event::Move)),
        )
        .into(),
    ]));
    Some(ctx.look.framed(body, WIDTH, message(Event::Close)))
}

/// Whom it's about: this channel's, the server's, or those picked.
fn whom<'a>(shown: &'a Shown, ctx: Ctx<'a>, rooms: &[CrowdRoom]) -> Element<'a, Message> {
    let here = rooms
        .iter()
        .find(|room| room.room == shown.place)
        .map_or_else(String::new, |room| room.name.clone());
    let mut choices = vec![
        (Whom::Here, here),
        (Whom::Everywhere, tr("All voice channels").to_owned()),
    ];
    if shown.picked.len() > 1 {
        let picked = tf("{} people picked", &[shown.picked.len().to_string()]);
        choices.insert(0, (Whom::Picked, picked));
    }
    let current = choices.iter().position(|(whom, _)| *whom == shown.whom);
    let (kinds, names): (Vec<Whom>, Vec<String>) = choices.into_iter().unzip();
    column![
        form::heading(ctx.look.theme, tr("From")),
        form::dropdown(
            names,
            current,
            shown.list == Some(List::Whom),
            message(Event::List(List::Whom)),
            move |at| message(Event::Whom(kinds[at])),
        )
        .view(ctx.look),
    ]
    .spacing(8)
    .into()
}

fn by_role<'a>(
    shown: &'a Shown,
    ctx: Ctx<'a>,
    open: &[&CrowdRoom],
    body: &mut Vec<Element<'a, Message>>,
) {
    let theme = ctx.look.theme;
    let mut roles: Vec<(String, String, Option<u32>)> = ctx
        .app
        .server_roles(&shown.place)
        .into_iter()
        .map(|role| (role.id, role.name, role.color))
        .collect();
    roles.push((
        server_of(&shown.place).to_owned(),
        "@everyone".to_owned(),
        None,
    ));
    let ticked: Vec<bool> = roles
        .iter()
        .map(|(id, _, _)| shown.roles.contains(id))
        .collect();
    let names: Vec<&str> = roles
        .iter()
        .zip(&ticked)
        .filter(|(_, ticked)| **ticked)
        .map(|((_, name, _), _)| name.as_str())
        .collect();
    let face = if names.is_empty() {
        tr("Choose one or more roles").to_owned()
    } else {
        names.join(", ")
    };
    let ids: Vec<String> = roles.iter().map(|(id, _, _)| id.clone()).collect();
    let marks: Vec<Option<form::Mark>> = roles
        .iter()
        .map(|(_, _, color)| {
            let color = crate::server_settings::roles::role_colour(color.unwrap_or(0));
            Some(form::Mark::Dot(color))
        })
        .collect();
    body.push(form::heading(theme, tr("Roles")));
    body.push(
        form::dropdown(
            roles.into_iter().map(|(_, name, _)| name).collect(),
            None,
            shown.list == Some(List::Roles),
            message(Event::List(List::Roles)),
            move |at| message(Event::Role(ids[at].clone())),
        )
        .ticks(ticked)
        .marks(marks)
        .face(face)
        .view(ctx.look),
    );
    body.push(form::heading(theme, tr("Move to")));
    let list = shown.list == Some(List::To);
    body.push(room_list(ctx, open, &shown.to, list, List::To, Event::To));
}

fn teams<'a>(
    shown: &'a Shown,
    ctx: Ctx<'a>,
    open: &[&CrowdRoom],
    body: &mut Vec<Element<'a, Message>>,
) {
    let theme = ctx.look.theme;
    body.push(choices_within(
        theme,
        &[tr("Number of teams"), tr("People per team")],
        usize::from(shown.sized),
        WIDTH - 40.0,
        |at| message(Event::Sized(at == 1)),
    ));
    let (numbers, current): (Vec<usize>, usize) = if shown.sized {
        (SIZES.to_vec(), shown.size)
    } else {
        let most = shown.rooms.len().clamp(2, MOST_TEAMS);
        ((2..=most).collect(), shown.count)
    };
    let number = form::dropdown(
        numbers.iter().map(ToString::to_string).collect(),
        numbers.iter().position(|number| *number == current),
        shown.list == Some(List::Number),
        message(Event::List(List::Number)),
        move |at| message(Event::Number(numbers[at])),
    )
    .width(120.0)
    .view(ctx.look);
    body.push(
        row![
            number,
            action(
                theme,
                tr("Shuffle again"),
                Kind::Plain,
                Some(message(Event::Shuffle)),
            ),
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .into(),
    );
    let me = ctx.state.discord_user.as_deref();
    let going = shown
        .order
        .iter()
        .filter(|who| !shown.held.contains(&who.user))
        .filter(|who| shown.me || Some(who.user.as_str()) != me)
        .count();
    let count = shown.teams().of(going);
    if count > shown.rooms.len() {
        body.push(form::note(
            theme,
            tf(
                "That makes {} teams, and there are {} voice channels to move people to.",
                &[count.to_string(), shown.rooms.len().to_string()],
            ),
        ));
        return;
    }
    for (team, room) in shown.rooms.iter().take(count).enumerate() {
        let list = List::Team(team);
        body.push(
            row![
                text(tf("Team {}", &[(team + 1).to_string()]))
                    .size(16)
                    .color(theme.text)
                    .width(100.0),
                room_list(ctx, open, room, shown.list == Some(list), list, move |to| {
                    Event::Team(team, to)
                }),
            ]
            .spacing(12)
            .align_y(Alignment::Center)
            .into(),
        );
    }
}

fn saved<'a>(shown: &'a Shown, ctx: Ctx<'a>, body: &mut Vec<Element<'a, Message>>) {
    let theme = ctx.look.theme;
    let kept = match &shown.kept {
        Kept::Unasked | Kept::Reading => {
            body.push(form::note(theme, tr("Loading…")));
            return;
        }
        Kept::Unread => {
            body.push(form::note(
                theme,
                tr("The saved places can't be read on this computer now."),
            ));
            return;
        }
        Kept::Read(kept) => kept,
    };
    let server = server_of(&shown.place);
    let plans = shown.tab == Tab::Plans;
    let current = if plans { &shown.plan } else { &shown.chosen };
    let mut list = column![].spacing(2);
    let mut any = false;
    let own = kept.iter().rev().filter(|seats| seats.server == server);
    for seats in own.filter(|seats| seats.steps.is_some() == plans) {
        any = true;
        let chosen = current.as_ref() == Some(&seats.name);
        let made = seats.at / 1000;
        let holds = match &seats.steps {
            Some(steps) => tf("Steps: {}", &[steps.len().to_string()]),
            None => tf("{} people", &[seats.seats.len().to_string()]),
        };
        let about = format!("{} {} · {holds}", t(clock::day(made)), clock::time(made));
        let choose = message(Event::Choose(seats.name.clone()));
        let face = row![
            form::radio(chosen, theme.accent, theme.muted),
            column![
                elide(seats.name.as_str()).size(15).color(theme.text),
                text(about).size(13).color(theme.muted),
            ]
            .width(Length::Fill),
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        let pick = key_row(
            seats.name.as_str(),
            Role::Option { chosen },
            theme.text,
            Some(choose.clone()),
            button(container(face).padding([4, 8]))
                .padding(0)
                .width(Length::Fill)
                .on_press(choose)
                .style(controls::lit_style(None, theme.hover, 6.0)),
        );
        let sure = shown.deleting.as_ref() == Some(&seats.name);
        list = list.push(
            row![
                pick,
                action(
                    theme,
                    tr("Rename"),
                    Kind::Ghost,
                    Some(message(Event::Rename(seats.name.clone()))),
                )
                .small(),
                action(
                    theme,
                    if sure { tr("Delete?") } else { tr("Delete") },
                    if sure { Kind::Danger } else { Kind::Ghost },
                    Some(message(Event::Delete(seats.name.clone()))),
                )
                .small(),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        );
    }
    if any {
        body.push(list.into());
    }
    if plans {
        steps(shown, ctx, kept, body);
    }
    let ready = !shown.name.trim().is_empty();
    body.push(form::heading(
        theme,
        if shown.renaming.is_some() {
            tr("New name")
        } else if plans {
            tr("Make a plan")
        } else {
            tr("Save who sits where now")
        },
    ));
    body.push(
        row![
            form::field(theme, NAME_FIELD, tr("Name"), &shown.name)
                .padding([8.0, 10.0])
                .on_input(|name| message(Event::Name(name)))
                .on_submit(message(Event::Save)),
            action(
                theme,
                tr("Save"),
                Kind::Plain,
                ready.then(|| message(Event::Save)),
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into(),
    );
    body.push(form::note(
        theme,
        if plans {
            tr("A plan loads saved places one after another: Move loads the step chosen, then the next one is ready.")
        } else {
            tr("Kept encrypted on this computer alone: who and which channel, without names.")
        },
    ));
    if let Some(said) = shown.said {
        body.push(form::note_in(tr(said), theme.text));
    }
}

/// The steps of the plan chosen, the one that loads next marked, and the
/// places saved to add to them.
fn steps<'a>(
    shown: &'a Shown,
    ctx: Ctx<'a>,
    kept: &'a [SavedSeats],
    body: &mut Vec<Element<'a, Message>>,
) {
    let theme = ctx.look.theme;
    let Some(plan) = &shown.plan else {
        return;
    };
    if shown.kept(plan, true).is_none() {
        return;
    }
    body.push(form::heading(
        theme,
        tf("Steps of {}", std::slice::from_ref(plan)),
    ));
    let steps = shown.steps();
    let mut list = column![].spacing(2);
    for (at, name) in steps.iter().enumerate() {
        let chosen = at == shown.step;
        let words = format!("{}. {name}", at + 1);
        let choose = message(Event::Step(at));
        let face = row![
            form::radio(chosen, theme.accent, theme.muted),
            container(elide(words.clone()).size(15).color(theme.text)).width(Length::Fill),
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        let pick = key_row(
            words,
            Role::Option { chosen },
            theme.text,
            Some(choose.clone()),
            button(container(face).padding([4, 8]))
                .padding(0)
                .width(Length::Fill)
                .on_press(choose)
                .style(controls::lit_style(None, theme.hover, 6.0)),
        );
        let earlier = (at > 0).then(|| message(Event::StepUp(at)));
        let out = Some(message(Event::StepOut(at)));
        list = list.push(
            row![
                pick,
                action(theme, tr("Earlier"), Kind::Ghost, earlier).small(),
                action(theme, tr("Remove"), Kind::Ghost, out).small(),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        );
    }
    if !steps.is_empty() {
        body.push(list.into());
    }
    if steps.len() >= PLAN_STEPS {
        return;
    }
    let server = server_of(&shown.place);
    let places: Vec<String> = kept
        .iter()
        .filter(|seats| seats.server == server && seats.steps.is_none())
        .map(|seats| seats.name.clone())
        .collect();
    if places.is_empty() {
        body.push(form::note(
            theme,
            tr("Save who sits where in Saved places first: those are a plan's steps."),
        ));
        return;
    }
    let names = places.clone();
    body.push(
        form::dropdown(
            places,
            None,
            shown.list == Some(List::Step),
            message(Event::List(List::Step)),
            move |at| message(Event::StepIn(names[at].clone())),
        )
        .face(tr("Add a step").to_owned())
        .view(ctx.look),
    );
}

/// Who goes where, each row a click to leave them or not, and what else is
/// to be known of it.
fn preview<'a>(
    shown: &'a Shown,
    ctx: Ctx<'a>,
    rooms: &[CrowdRoom],
    wanted: &Wanted,
    seating: &Seating,
    body: &mut Vec<Element<'a, Message>>,
) {
    let theme = ctx.look.theme;
    let names: HashMap<&str, &CrowdRoom> = rooms
        .iter()
        .map(|room| (room.room.as_str(), room))
        .collect();
    // How many each channel gains and loses.
    let mut change: HashMap<&str, isize> = HashMap::new();
    let mut closed = 0;
    let mut list = column![].spacing(2).width(Length::Fill);
    let mut listed = 0;
    let out = ctx.app.in_voice(&wanted.out);
    let people = seating.seats.iter().map(|seat| {
        let held = shown.held.contains(&seat.who.user);
        (&seat.who, seat.name.as_str(), Some(seat), held)
    });
    let out = out
        .iter()
        .map(|(who, person)| (who, person.name.as_str(), None, true));
    for (who, name, seat, held) in people.chain(out) {
        let goes = seat.is_some_and(|seat| seat.fate == Fate::Goes);
        if let Some(seat) = seat.filter(|seat| seat.fate == Fate::Goes && !held) {
            *change.entry(seat.to.as_str()).or_default() += 1;
            *change.entry(seat.who.place.as_str()).or_default() -= 1;
        }
        closed += usize::from(seat.is_some_and(|seat| seat.fate == Fate::Closed));
        listed += 1;
        if listed > NAMED {
            continue;
        }
        let to = seat
            .and_then(|seat| names.get(seat.to.as_str()))
            .map_or("", |room| room.name.as_str());
        let end = match seat.map(|seat| seat.fate) {
            _ if held => tr("Stays").to_owned(),
            Some(Fate::Goes) => format!("→ {to}"),
            Some(Fate::There) => tr("Already there").to_owned(),
            Some(Fate::Closed) => tf("{} is closed to them", &[to.to_owned()]),
            None => String::new(),
        };
        let hold = (goes || held).then(|| message(Event::Hold(who.user.clone())));
        let face = row![
            ctx.look.checkbox(goes && !held, false),
            container(elide(name.to_owned()).size(15).color(theme.text)).width(Length::Fill),
            container(elide(end).size(14).color(theme.muted)).max_width(200.0),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        list = list.push(key_row(
            name,
            Role::Switch(goes && !held),
            theme.text,
            hold.clone(),
            button(container(face).padding([4, 8]))
                .padding(0)
                .width(Length::Fill)
                .on_press_maybe(hold)
                .style(controls::lit_style(None, theme.hover, 6.0)),
        ));
    }
    body.push(form::heading(theme, tr("Who goes where")));
    if listed == 0 {
        body.push(form::note(theme, tr("Nobody yet.")));
    } else {
        body.push(container(scroll_view(list)).max_height(LIST).into());
    }
    let mut note = |count: usize, words: &'static str| {
        if count > 0 {
            body.push(form::note(theme, tf(words, &[count.to_string()])));
        }
    };
    note(listed.saturating_sub(NAMED), "And {} more.");
    note(closed, "Closed to them: {}. They stay where they are.");
    note(
        wanted.unknown,
        "Roles not known: {}. They stay where they are.",
    );
    note(seating.away, "Not in voice now: {}.");
    note(seating.gone, "Voice channels that are gone: {}.");
    note(
        wanted.came,
        "Joined since: {}. Shuffle again to count them in.",
    );
    for room in rooms.iter().filter(|room| room.limit > 0) {
        let change = change.get(room.room.as_str()).copied().unwrap_or_default();
        if change > 0 && room.people.saturating_add_signed(change) > room.limit {
            body.push(form::note(
                theme,
                tf(
                    "{} would have more people than its limit of {}.",
                    &[room.name.clone(), room.limit.to_string()],
                ),
            ));
        }
    }
}

/// The time to bring them back, off until it's asked for.
fn bring_back<'a>(
    shown: &'a Shown,
    ctx: Ctx<'a>,
    open: &[&CrowdRoom],
    body: &mut Vec<Element<'a, Message>>,
) {
    body.push(
        form::switch(
            tr("Bring them back later"),
            shown.back,
            Some(message(Event::Back(!shown.back))),
        )
        .description(tr("Only while BACKCORD is open."))
        .view(ctx.look),
    );
    if !shown.back {
        return;
    }
    let after = form::dropdown(
        MINUTES
            .iter()
            .map(|minutes| tf("In {} minutes", &[minutes.to_string()]))
            .collect(),
        Some(shown.after),
        shown.list == Some(List::Minutes),
        message(Event::List(List::Minutes)),
        |at| message(Event::After(at)),
    )
    .view(ctx.look);
    let list = shown.list == Some(List::Back);
    let to = room_list(ctx, open, &shown.back_to, list, List::Back, Event::BackTo);
    body.push(row![after, to].spacing(12).into());
    body.push(
        form::switch(
            tr("Everyone in those channels by then"),
            shown.back_all,
            Some(message(Event::BackAll(!shown.back_all))),
        )
        .description(tr("Off, only the people moved now, wherever they are."))
        .view(ctx.look),
    );
}
