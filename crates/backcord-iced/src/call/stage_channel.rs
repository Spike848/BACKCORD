//! A Discord stage the call is on, as Discord's client shows it: over the
//! tiles, its topic (or that nobody started it) with this account's place
//! there: Request to Speak or Lower Hand in the audience, Move to Audience
//! as a speaker, Accept and Decline when invited; and for its moderators
//! Start Stage, Edit Topic and End Stage, each in a dialog
//! (`server_dialogs/stage.rs`). Its buttons are words, then icons, then on a
//! line of their own as the call narrows, so its words are never cut. The
//! tiles are its speakers alone; under them, scrolling with them in one page
//! (`page`), its audience in a grid, the raised hands first, each with
//! Invite to Speak under the pointer for a moderator. A click on one opens
//! their card, a right click their menu, where a speaker is moved to the
//! audience. With nobody speaking the audience has the whole page. The live
//! topic says how many speak, and Invite opens the invite dialog for the
//! stage. Over the audience, its count, the requests to speak waiting (for a
//! moderator a button that lists them, each to invite or dismiss), its
//! search and, for moderators, Allow requests to speak from @everyone; a
//! raised hand tells a moderator how new its person is, and a Stage
//! Moderator wears a shield. The first time in an audience, Welcome to
//! Stages! is a card over it until Got it!. A button waits while Discord
//! hasn't answered it, and while the call isn't connected. The core
//! keeps the stage (`Application::call_stage`, `AppState::stage`); this is
//! its view, with the dock's line of it.

use std::{borrow::Cow, collections::HashMap};

use backcord_core::application::{Action, CallStage, StageInput, StageRole, Standing};
use backcord_core::chat::StageChange;
use backcord_core::voice::Participant;
use iced::{
    Alignment, Element, Length, Padding, Task,
    widget::{Space, column, container, operation, row, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    controls::{Kind, action, field, round_button_of},
    ctx::Ctx,
    fonts::{BOLD, REGULAR},
    pictures::{Face, Icon},
    style::rounded,
    widgets::{At, Hooks, Hover, Inner, RightPress, Stateless, Wrap, scroll_view},
};

/// The bar over the tiles.
const BAR: f32 = 56.0;
/// What its buttons add to it on a line of their own, in a narrow call.
const UNDER: f32 = 40.0;
/// The bar's edges, its glyph, and the room between its parts.
const EDGE: f32 = 16.0;
const GLYPH: f32 = 20.0;
const GAP: f32 = 12.0;
/// A button of its as an icon, and the room a word's button has round it.
const ICON: f32 = 28.0;
const ROUND_WORDS: f32 = 32.0;
/// The least of a long topic beside the bar's buttons.
const TOPIC: f32 = 160.0;
/// The audience's edges and its first line, over its faces.
const HEAD: f32 = 46.0;
/// What each line more over the audience adds to it, in a narrow call.
const HEAD_LINE: f32 = 30.0;
/// About how tall Welcome to Stages! is, over the audience.
const WELCOME: f32 = 130.0;
/// How wide the audience's search is, and the least of it: with less room it
/// goes on a line of its own.
const SEARCH: f32 = 180.0;
const SEARCH_LEAST: f32 = 120.0;
/// The arrow after the requests' words with the gap before it, and a tick's
/// box with the gap after it.
const ARROW: f32 = 14.0 + 4.0;
const TICK: f32 = 18.0 + 6.0;
/// Under this width of the call a request's buttons are icons.
const TIGHT: f32 = 480.0;
/// What an error under the bar's line adds to it.
const ERROR: f32 = 32.0;
/// The least of the audience's width each has, their name cut to it, and
/// how tall each is, the same whatever they show.
const FACE: f32 = 96.0;
const FACE_TALL: f32 = 86.0;
/// Their avatar, and the room over it for its decoration.
const AVATAR: f32 = 52.0;
const OVER: f32 = 6.0;
/// The button on their avatar's corner.
const CORNER: f32 = 24.0;
/// The room between two of them, across and down.
const FACE_GAP: f32 = 12.0;
/// How tall each request to speak is in the moderators' list.
const REQUEST: f32 = 36.0;
/// How much more of the audience is built over what's in view and under it.
const REACH: f32 = 480.0;
/// The topic's field, for focus and the tests.
pub const TOPIC_FIELD: &str = "stage-topic";
/// The audience's search field.
pub const AUDIENCE_SEARCH: &str = "stage-audience-search";

/// What's done on the stage.
#[derive(Clone, Debug)]
pub enum StageEvent {
    EditTopic(bool),
    /// End Stage's question: open, or closed.
    AskEnd(bool),
    Hand(bool),
    Speak,
    ToAudience,
    Invite(String),
    MoveToAudience(String),
    DismissError,
    /// Allow requests to speak from @everyone, as a moderator.
    EveryoneRequests(bool),
    /// What's typed in the audience's search.
    Search(String),
    /// The requests to speak listed in the audience's place, or no more.
    Requests(bool),
    /// How far down the audience is scrolled, told as it nears the end of
    /// the faces built.
    AudienceScrolled(f32),
    /// Invite friends to the stage, from the invite dialog.
    InviteFriends,
    /// The server's events, among them the one the stage is of.
    ViewEvent,
    /// Welcome to Stages! was read: Got it!.
    Welcomed,
}

fn stage(event: StageEvent) -> Message {
    Message::Call(crate::call::Event::Stage(event))
}

pub fn update(app: &mut App, event: StageEvent) -> Task<Message> {
    let focus = match event {
        StageEvent::EditTopic(true) => Some(TOPIC_FIELD),
        StageEvent::AskEnd(true) => Some(crate::app::NOBODY),
        _ => None,
    };
    let input = match event {
        StageEvent::Search(typed) => {
            app.call.audience_search = typed;
            app.call.audience_scrolled = 0.0;
            return app.ask_scrolled(crate::sync::Scrolled::Audience);
        }
        StageEvent::AudienceScrolled(offset) => {
            app.call.audience_scrolled = offset;
            return app.ask_scrolled(crate::sync::Scrolled::Audience);
        }
        StageEvent::Requests(open) => {
            app.call.stage_requests = open;
            app.call.audience_scrolled = 0.0;
            return app.ask_scrolled(crate::sync::Scrolled::Audience);
        }
        StageEvent::Welcomed => {
            app.layout.stage_welcomed = true;
            crate::layout::store(app.client.root(), "stage_welcomed", true);
            return Task::none();
        }
        StageEvent::InviteFriends => {
            let Some(shown) = shown(app) else {
                return Task::none();
            };
            return crate::sidebar::update(app, crate::sidebar::Event::InviteTo(shown.room));
        }
        StageEvent::ViewEvent => {
            let Some(shown) = shown(app) else {
                return Task::none();
            };
            let servers = &app.client.state().servers;
            let server = servers
                .iter()
                .find(|server| server.channels.contains(&shown.room))
                .map(|server| server.id.clone());
            if let Some(server) = server {
                app.client.dispatch(Action::Events(
                    backcord_core::application::EventsAction::Open(server),
                ));
            }
            return Task::none();
        }
        StageEvent::EveryoneRequests(allow) => StageInput::EveryoneRequests(allow),
        StageEvent::EditTopic(open) => StageInput::EditTopic(open),
        StageEvent::AskEnd(ask) => StageInput::AskEnd(ask),
        StageEvent::Hand(raise) => StageInput::Hand(raise),
        StageEvent::Speak => StageInput::Speak,
        StageEvent::ToAudience => StageInput::ToAudience,
        StageEvent::Invite(user) => StageInput::Invite(user),
        StageEvent::MoveToAudience(user) => StageInput::MoveToAudience(user),
        StageEvent::DismissError => StageInput::DismissError,
    };
    app.client.dispatch(Action::StageChannel(input));
    focus.map_or_else(Task::none, operation::focus)
}

/// The stage the call shown is on, while this account is in it.
fn shown(app: &App) -> Option<CallStage> {
    crate::call::stage::voice_here(app)
        .then(|| app.client.app.call_stage())
        .flatten()
}

/// The call is connected: only then does Discord take a change to its stage.
fn connected(ctx: Ctx<'_>) -> bool {
    ctx.state.voice.phase == backcord_core::voice::Phase::Connected
}

/// The press that asks for `change` by `event`: none while Discord hasn't
/// answered it yet, or while the call isn't connected.
fn asks(ctx: Ctx<'_>, change: &StageChange, event: StageEvent) -> Option<Message> {
    (connected(ctx) && !ctx.state.stage.waiting.contains(change)).then(|| stage(event))
}

/// Someone in the audience asking to speak.
fn raised(person: &Participant) -> bool {
    person.audience && person.requested_to_speak.is_some()
}

/// Whether anyone listens, so the audience shows.
fn heard(app: &App) -> bool {
    let people = &app.client.state().voice.participants;
    people.iter().any(Participant::listens)
}

/// The audience, raised hands first, as Discord lists them; one invited is
/// in it until they say yes.
fn audience(app: &App) -> Vec<&Participant> {
    let mut audience: Vec<&Participant> = app
        .client
        .state()
        .voice
        .participants
        .iter()
        .filter(|person| person.listens())
        .collect();
    audience.sort_by_key(|person| !raised(person));
    audience
}

/// Whether the requests to speak are listed in the audience's place, which
/// only its moderators see.
fn requests_listed(app: &App, moderator: bool) -> bool {
    moderator && app.call.stage_requests
}

/// Those listed under the tiles: the requests to speak, or the audience
/// the search leaves.
fn listed<'a>(app: &App, all: Vec<&'a Participant>, moderator: bool) -> Vec<&'a Participant> {
    if requests_listed(app, moderator) {
        all.into_iter().filter(|person| raised(person)).collect()
    } else {
        searched(app, all)
    }
}

/// Those of the audience the search leaves.
fn searched<'a>(app: &App, all: Vec<&'a Participant>) -> Vec<&'a Participant> {
    let query = app.call.audience_search.trim().to_lowercase();
    all.into_iter()
        .filter(|person| query.is_empty() || person.user.to_lowercase().contains(&query))
        .collect()
}

/// The audience whose faces are built, for their pictures: everyone in it
/// where no stage's row shows.
pub fn audience_near(app: &App) -> Vec<&Participant> {
    let all = audience(app);
    let Some(shown) = shown(app).filter(|_| !all.is_empty()) else {
        return all;
    };
    let mut people = listed(app, all, shown.moderator);
    let near =
        grid(app, shown.moderator).near(people.len(), app.call.audience_scrolled, in_view(app));
    people.drain(near).collect()
}

/// How much of the page of tiles and audience is in view at once.
fn in_view(app: &App) -> f32 {
    crate::call::stage::stage_room(app).height
}

/// How those listed under the tiles are laid out: so many side by side,
/// each so wide, and each line so tall.
#[derive(Clone, Copy, Debug)]
struct Grid {
    columns: usize,
    wide: f32,
    tall: f32,
}

/// The audience's grid as wide as the call, or the requests one a line.
fn grid(app: &App, moderator: bool) -> Grid {
    if requests_listed(app, moderator) {
        Grid {
            columns: 1,
            wide: width(app) - 2.0 * EDGE,
            tall: REQUEST,
        }
    } else {
        faces(app)
    }
}

/// As many side by side as fit, sharing the width out.
fn faces(app: &App) -> Grid {
    let across = width(app) - 2.0 * EDGE + FACE_GAP;
    let columns = (across / (FACE + FACE_GAP)).floor().max(1.0);
    Grid {
        columns: columns as usize,
        wide: (across / columns - FACE_GAP).max(0.0),
        tall: FACE_TALL,
    }
}

impl Grid {
    /// How far a line is from the next.
    fn pitch(self) -> f32 {
        self.tall + FACE_GAP
    }

    /// How tall `lines` of them are.
    fn height(self, lines: usize) -> f32 {
        (lines as f32 * self.pitch() - FACE_GAP).max(0.0)
    }

    /// Which of `count` are built, `offset` down with `view` of them in
    /// view: whole lines, those in view and those within [`REACH`] of it. A
    /// stage may have thousands listening, and each face asks what marks it
    /// wears.
    fn near(self, count: usize, offset: f32, view: f32) -> std::ops::Range<usize> {
        let lines = count.div_ceil(self.columns);
        // Fewer than when it was scrolled there, they're at their end.
        let end = (self.height(lines) - self.tall).max(0.0);
        let offset = offset.clamp(0.0, end);
        let first = ((offset - REACH) / self.pitch()).floor().max(0.0) as usize;
        let last = ((offset + view + REACH) / self.pitch()).ceil() as usize;
        let last = (last * self.columns).min(count);
        (first * self.columns).min(last)..last
    }
}

/// How far down the audience's face `at` is, for the tests.
#[cfg(test)]
pub fn face_down(app: &App, moderator: bool, at: usize) -> f32 {
    let grid = grid(app, moderator);
    (at / grid.columns) as f32 * grid.pitch()
}

/// Whether the audience is on screen: out of it, it's built again from
/// its start.
pub fn row_shown(app: &App) -> bool {
    let state = app.client.state();
    app.shell.window.is_some()
        && state.browse.is_none()
        && state.boosts_page.is_none()
        && heard(app)
        && crowd(app)
}

/// Whether the tiles have the audience under them, in one page that
/// scrolls: full screen shows the tiles alone.
pub fn crowd(app: &App) -> bool {
    shown(app).is_some()
        && !crate::call::stage::theatre_shown(app)
        && !crate::call::stage::full_shown(app)
        && (heard(app) || welcome(app))
}

/// Round the audience's faces: tells where they're scrolled once half of
/// what's built past the view, as it was at `built`, is used up. Told by
/// the grid's own place, as Audit Log's list is, rather than its
/// `on_scroll`, whose every step went through thousands of people.
struct NearEnd {
    built: f32,
}

impl Hooks<Message> for NearEnd {
    type State = Stateless;

    fn update(
        &mut self,
        _: &mut Stateless,
        _: &iced::Event,
        at: At,
        shell: &mut iced::advanced::Shell<'_, Message>,
        child: &mut Inner<'_, '_, Message>,
    ) {
        child.update(shell);
        // Under the tiles, still at its start.
        let from = (at.viewport.y - at.bounds.y).max(0.0);
        if at.viewport.height > 0.0 && (from - self.built).abs() > REACH / 2.0 {
            // Said once until the faces are built anew.
            self.built = from;
            shell.publish(stage(StageEvent::AudienceScrolled(from)));
        }
    }
}

/// Round the tiles over the audience: tells how far they're scrolled away,
/// for which cameras are in sight, and nothing more once they all are.
struct TilesSeen {
    told: f32,
}

impl Hooks<Message> for TilesSeen {
    type State = Stateless;

    fn update(
        &mut self,
        _: &mut Stateless,
        _: &iced::Event,
        at: At,
        shell: &mut iced::advanced::Shell<'_, Message>,
        child: &mut Inner<'_, '_, Message>,
    ) {
        child.update(shell);
        let from = (at.viewport.y - at.bounds.y).clamp(0.0, at.bounds.height);
        if at.viewport.height > 0.0 && (from - self.told).abs() > 0.5 {
            self.told = from;
            shell.publish(Message::Call(crate::call::Event::Scrolled(from)));
        }
    }
}

/// The room `lines` of them take that aren't built, less the gap the grid
/// puts after it.
fn lines_away<'a>(grid: Grid, lines: usize) -> Option<Element<'a, Message>> {
    (lines > 0).then(|| Space::new().height(grid.height(lines)).into())
}

/// What went wrong last, said in the bar.
fn error(app: &App) -> Option<&String> {
    app.client.state().stage.error.as_ref()
}

/// How much of the call's height the stage's bar takes: more while its
/// buttons are under its words, and while it says an error.
pub fn height(app: &App) -> f32 {
    let Some(shown) = shown(app) else {
        return 0.0;
    };
    BAR + if form(app, &shown).under { UNDER } else { 0.0 }
        + if error(app).is_some() { ERROR } else { 0.0 }
}

/// How tall the tiles are in `room`: all of it without an audience, none
/// while nobody speaks, and else about half, more while the audience leaves
/// some, or one of them is large, or streams are side by side.
pub fn tiles_tall(app: &App, room: f32) -> f32 {
    if !crowd(app) {
        return room;
    }
    if crate::call::stage::staged(app).slots().is_empty() {
        return 0.0;
    }
    let large = app.call.focus.is_some() || crate::call::stage::side::shown(app);
    let least = if large { 0.6 } else { 0.45 };
    (room - audience_tall(app)).clamp(room * least, room * 0.6)
}

/// How wide the call is: the conversation's column, less its chat.
fn width(app: &App) -> f32 {
    let column = crate::conversation::column_width(app.window.width, &app.layout);
    if app.client.state().voice_chat {
        column - crate::call::stage::voice_chat_beside(column)
    } else {
        column
    }
}

/// The audience's count, over it.
fn count_words(count: usize) -> String {
    backcord_iced_kit::i18n::t(format!("AUDIENCE — {count}"))
}

/// The requests to speak waiting, or the way back from their list.
fn hands_words(hands: usize) -> String {
    let tr = backcord_iced_kit::i18n::tr;
    match hands {
        0 => tr("Back to the audience").to_owned(),
        1 => tr("1 request to speak pending").to_owned(),
        _ => backcord_iced_kit::i18n::t(format!("{hands} requests to speak pending")),
    }
}

/// The moderators' tick's words.
fn everyone_words() -> &'static str {
    backcord_iced_kit::i18n::tr("Allow requests to speak from @everyone")
}

/// How many lines the audience's count, requests, tick and search take, none
/// of their words cut and the search no narrower than [`SEARCH_LEAST`]: one,
/// then the tick and the search under the rest, then each on its own.
fn head_lines(app: &App, moderator: bool) -> u8 {
    let people = app.client.state().voice.participants.iter();
    let (count, hands) = people
        .filter(|person| person.listens())
        .fold((0, 0), |(count, hands), person| {
            (count + 1, hands + usize::from(raised(person)))
        });
    let mut first = measured(&count_words(count), 12.0, BOLD);
    if hands > 0 || requests_listed(app, moderator) {
        first += GAP + measured(&hands_words(hands), 12.0, REGULAR);
        first += if moderator { ARROW } else { 0.0 };
    }
    let tick = if moderator {
        TICK + measured(everyone_words(), 12.0, REGULAR) + GAP
    } else {
        0.0
    };
    // What's before the search is pushed from it by a room of its own.
    let search = GAP + SEARCH_LEAST;
    let room = width(app) - 2.0 * EDGE;
    if first + GAP + tick + search <= room {
        1
    } else if !moderator || tick + search <= room {
        2
    } else {
        3
    }
}

/// About how tall the audience is whole, with what's over it.
fn audience_tall(app: &App) -> f32 {
    let moderator = shown(app).is_some_and(|shown| shown.moderator);
    let people = &app.client.state().voice.participants;
    let count = people.iter().filter(|person| person.listens()).count();
    let faces = faces(app);
    let lines = count.div_ceil(faces.columns);
    let welcome = if welcome(app) { WELCOME } else { 0.0 };
    welcome
        + HEAD
        + f32::from(head_lines(app, moderator) - 1) * HEAD_LINE
        + faces.height(lines)
        + EDGE
}

/// How wide `words` are on one line, shaped once rather than each time the
/// bar asks how it fits, and again once the fonts change.
fn measured(words: &str, size: f32, font: iced::Font) -> f32 {
    use iced::advanced::graphics::text::{Version, font_system};
    type Known = (Option<Version>, HashMap<String, (f32, f32)>);
    /// The most kept: the bar's few words, and the topics seen lately.
    const MOST: usize = 64;
    thread_local! {
        static KNOWN: std::cell::RefCell<Known> = std::cell::RefCell::default();
    }
    let version = font_system().read().expect("font system").version();
    KNOWN.with_borrow_mut(|(of, known)| {
        if *of != Some(version) || known.len() >= MOST {
            *of = Some(version);
            known.clear();
        }
        match known.get(words) {
            Some(&(of, wide)) if of == size => wide,
            _ => {
                let wide = crate::message::text_wide(words, size, font).ceil();
                known.insert(words.to_owned(), (size, wide));
                wide
            }
        }
    })
}

/// One of the bar's buttons: an icon with its words, or the icon alone with
/// them under the pointer.
struct Choice {
    icon: Icon,
    label: Cow<'static, str>,
    kind: Kind,
    press: Option<Message>,
    /// Always the icon alone.
    bare: bool,
}

impl Choice {
    fn new(icon: Icon, label: &'static str, kind: Kind, press: Option<Message>) -> Self {
        Self {
            icon,
            label: Cow::Borrowed(label),
            kind,
            press,
            bare: false,
        }
    }

    /// How wide it is, in words or as its icon.
    fn wide(&self, icons: bool) -> f32 {
        if icons || self.bare {
            ICON
        } else {
            measured(&self.label, 15.0, BOLD) + ROUND_WORDS
        }
    }

    fn view(self, app: &App, icons: bool) -> Element<'_, Message> {
        if !icons && !self.bare {
            return action(&app.theme, self.label, self.kind, self.press).into();
        }
        let button = app
            .ctx()
            .look
            .icon_button(self.icon, self.label, self.press);
        if self.kind == Kind::Danger {
            button.danger(None).into()
        } else {
            button.into()
        }
    }
}

/// What this account may do on the stage, as the bar's buttons: quiet ones,
/// but End Stage. An invitation's answers aren't among them.
fn choices(app: &App, shown: &CallStage) -> Vec<Choice> {
    let ctx = app.ctx();
    let tr = backcord_iced_kit::i18n::tr;
    let mut choices = Vec::new();
    if shown.topic.is_some() {
        choices.push(Choice {
            bare: true,
            ..Choice::new(
                Icon::UserPlus,
                tr("Invite friends to Stage"),
                Kind::Ghost,
                Some(stage(StageEvent::InviteFriends)),
            )
        });
    }
    // The scheduled event it's of, named under the pointer.
    if let Some(event) = &shown.event {
        choices.push(Choice {
            bare: true,
            label: event_words(&event.name).into(),
            ..Choice::new(
                Icon::Calendar,
                "",
                Kind::Ghost,
                Some(stage(StageEvent::ViewEvent)),
            )
        });
    }
    let edit = || connected(ctx).then(|| stage(StageEvent::EditTopic(true)));
    if shown.moderator && shown.topic.is_some() {
        choices.push(Choice::new(
            Icon::Pencil,
            tr("Edit Topic"),
            Kind::Ghost,
            edit(),
        ));
        choices.push(Choice::new(
            Icon::X,
            tr("End Stage"),
            Kind::Danger,
            asks(ctx, &StageChange::End, StageEvent::AskEnd(true)),
        ));
    } else if shown.moderator {
        choices.push(Choice::new(
            Icon::Stage,
            tr("Start Stage"),
            Kind::Plain,
            edit(),
        ));
    }
    match shown.role {
        StageRole::Invited => {}
        StageRole::Audience { .. } if shown.moderator => choices.push(Choice::new(
            Icon::Mic,
            tr("Become a Speaker"),
            Kind::Plain,
            asks(ctx, &StageChange::Speak, StageEvent::Speak),
        )),
        StageRole::Audience { hand: true } => choices.push(Choice::new(
            Icon::X,
            tr("Lower Hand"),
            Kind::Plain,
            asks(ctx, &StageChange::Hand(false), StageEvent::Hand(false)),
        )),
        StageRole::Audience { hand: false } => choices.push(Choice::new(
            Icon::Hand,
            tr("Request to Speak"),
            Kind::Plain,
            asks(ctx, &StageChange::Hand(true), StageEvent::Hand(true))
                .filter(|_| shown.may_request),
        )),
        StageRole::Speaker => choices.push(Choice::new(
            Icon::Users,
            tr("Move to Audience"),
            Kind::Ghost,
            asks(ctx, &StageChange::Audience, StageEvent::ToAudience),
        )),
    }
    choices
}

/// The bar's second line while the stage is live, as Discord's says it.
fn live_line(app: &App) -> String {
    format!(
        "{} · {}",
        backcord_iced_kit::i18n::tr("Live stage"),
        speaking(speakers(app))
    )
}

/// The scheduled event a live stage is of, as its page and its card say it.
pub fn event_words(name: &str) -> String {
    backcord_iced_kit::i18n::t(format!("Event: {name}"))
}

/// How the bar fits the call's width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Form {
    /// Its buttons are their icons alone.
    icons: bool,
    /// An invitation's words and answers stand alone, the rest back once
    /// it's answered.
    alone: bool,
    /// The buttons are on a line under the words.
    under: bool,
}

/// The roomiest form that cuts none of the bar's words: its buttons in
/// words, then as icons, then under them.
fn form(app: &App, shown: &CallStage) -> Form {
    let tr = backcord_iced_kit::i18n::tr;
    let room = width(app) - 2.0 * EDGE;
    let choices = choices(app, shown);
    let buttons = |icons: bool| {
        choices
            .iter()
            .map(|choice| GAP + choice.wide(icons))
            .sum::<f32>()
    };
    let words = GLYPH
        + GAP
        + match &shown.topic {
            Some(topic) => {
                measured(&live_line(app), 12.0, REGULAR).max(measured(topic, 16.0, BOLD).min(TOPIC))
            }
            // It wraps, on two lines.
            None => measured(unstarted(shown), 14.0, REGULAR) / 2.0 + ROUND_WORDS,
        };
    let whole = |icons: bool| Form {
        icons,
        alone: false,
        under: false,
    };
    if shown.role != StageRole::Invited {
        return if words + buttons(false) <= room {
            whole(false)
        } else if words + buttons(true) <= room {
            whole(true)
        } else {
            Form {
                under: true,
                ..whole(buttons(false) - GAP > room)
            }
        };
    }
    let invited = measured(tr("You're invited to speak."), 14.0, BOLD);
    let answers = [tr("Decline"), tr("Accept")]
        .iter()
        .map(|label| GAP + ROUND_WORDS + measured(label, 15.0, BOLD))
        .sum::<f32>();
    if words + buttons(true) + GAP + invited + answers <= room {
        return whole(true);
    }
    Form {
        alone: true,
        under: GLYPH + GAP + invited + answers > room,
        ..whole(true)
    }
}

/// What the bar says while nobody started the stage.
fn unstarted(shown: &CallStage) -> &'static str {
    let tr = backcord_iced_kit::i18n::tr;
    if shown.moderator {
        tr("Nobody started this stage. Start it with a topic for its audience.")
    } else {
        tr("Nobody started this stage yet.")
    }
}

/// Welcome to Stages! shows: this account is in a stage's audience for the
/// first time, as Discord's client tells it once.
fn welcome(app: &App) -> bool {
    !app.layout.stage_welcomed
        && shown(app).is_some_and(|shown| matches!(shown.role, StageRole::Audience { .. }))
}

/// How many speak on the stage.
fn speakers(app: &App) -> usize {
    app.client
        .state()
        .voice
        .participants
        .iter()
        .filter(|person| !person.listens())
        .count()
}

/// "N speaking", as Discord's stage says it.
fn speaking(count: usize) -> String {
    backcord_iced_kit::i18n::t(format!("{count} speaking"))
}

/// What a moderator sees beside a raised hand: how new its person is.
fn standing(standing: Standing) -> &'static str {
    let tr = backcord_iced_kit::i18n::tr;
    match standing {
        Standing::NewToDiscord => tr("New to Discord"),
        Standing::Visitor => tr("Visitor (Non-Member)"),
        Standing::NewMember => tr("New Member"),
        Standing::WithRoles => tr("Member with Role(s)"),
        Standing::Member => tr("Member"),
    }
}

/// A box ticked or not, with its words, pressed as one.
fn tick<'a>(
    app: &'a App,
    ticked: bool,
    words: &'a str,
    press: Option<Message>,
) -> Element<'a, Message> {
    let pressed = press.is_some();
    iced::widget::button(
        row![
            app.ctx().look.checkbox(ticked, false),
            text(words)
                .size(12)
                .color(app.theme.text)
                .wrapping(text::Wrapping::None),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding(0)
    .on_press_maybe(press)
    .style(|_, _| iced::widget::button::Style::default())
    .by_keys_as(
        words,
        crate::widgets::press::Role::Switch(ticked),
        app.theme.text,
        pressed,
    )
}

/// Welcome to Stages!, a card over the audience until Got it!.
fn welcome_card(app: &App) -> Element<'_, Message> {
    let theme = &app.theme;
    let tr = backcord_iced_kit::i18n::tr;
    let raised = theme.raised;
    let bullet = |words: &'static str| {
        row![
            text("•").size(13).color(theme.muted),
            text(tr(words)).size(13).color(theme.secondary),
        ]
        .spacing(6)
    };
    container(
        column![
            row![
                container(
                    text(tr("Welcome to Stages!"))
                        .size(14)
                        .font(BOLD)
                        .color(theme.text)
                )
                .width(Length::Fill),
                action(
                    theme,
                    tr("Got it!"),
                    Kind::Plain,
                    Some(stage(StageEvent::Welcomed)),
                )
                .small(),
            ]
            .spacing(GAP)
            .align_y(Alignment::Center),
            bullet("Your mic will be muted unless you are invited to speak."),
            bullet("You can leave and rejoin anytime without making noise."),
            bullet("Request to speak to join the conversation!"),
        ]
        .spacing(4),
    )
    .padding([8, 12])
    .width(Length::Fill)
    .style(move |_| rounded(raised, 8))
    .into()
}

/// The bar over the tiles: the topic and what this account may do.
pub fn bar(app: &App) -> Option<Element<'_, Message>> {
    let shown = shown(app)?;
    let form = form(app, &shown);
    let theme = &app.theme;
    let tr = backcord_iced_kit::i18n::tr;
    let ctx = app.ctx();
    let ink = theme.text;
    let words: Element<'_, Message> = match &shown.topic {
        _ if form.alone => backcord_iced_kit::elide::elide(tr("You're invited to speak."))
            .size(14)
            .font(BOLD)
            .color(ink)
            .into(),
        Some(topic) => column![
            backcord_iced_kit::elide::elide(topic.clone())
                .size(16)
                .font(BOLD)
                .color(ink),
            backcord_iced_kit::elide::elide(live_line(app))
                .size(12)
                .color(theme.live),
        ]
        .spacing(2)
        .into(),
        None => text(unstarted(&shown)).size(14).color(theme.muted).into(),
    };
    let mut buttons = row![].spacing(GAP).align_y(Alignment::Center);
    if !form.alone {
        for choice in choices(app, &shown) {
            buttons = buttons.push(choice.view(app, form.icons));
        }
    }
    if shown.role == StageRole::Invited {
        if !form.alone {
            buttons = buttons.push(
                text(tr("You're invited to speak."))
                    .size(14)
                    .font(BOLD)
                    .color(ink)
                    .wrapping(text::Wrapping::None),
            );
        }
        let (decline, accept) = answers(ctx);
        buttons = buttons.push(decline).push(accept);
    }
    let mut line = row![
        ctx.look.glyph(Icon::Stage, GLYPH as u32, theme.live),
        container(words).width(Length::Fill).clip(true),
    ]
    .spacing(GAP)
    .align_y(Alignment::Center);
    let mut bar = column![].spacing(4);
    if form.under {
        bar = bar.push(line.height(BAR - 16.0)).push(buttons.height(36));
    } else {
        line = line.push(buttons);
        bar = bar.push(line);
    }
    if let Some(error) = error(app) {
        bar = bar.push(row![
            backcord_iced_kit::form::error(theme, backcord_iced_kit::i18n::t(error.clone()))
                .width(Length::Fill),
            ctx.look
                .icon_button(Icon::X, tr("Dismiss"), stage(StageEvent::DismissError)),
        ]);
    }
    Some(
        container(bar)
            .padding(Padding {
                top: 8.0,
                right: 16.0,
                bottom: 8.0,
                left: 16.0,
            })
            .height(height(app))
            .width(Length::Fill)
            .clip(true)
            .into(),
    )
}

/// An invitation's Decline and Accept.
fn answers<'a>(ctx: Ctx<'a>) -> (Element<'a, Message>, Element<'a, Message>) {
    let theme = ctx.look.theme;
    let tr = backcord_iced_kit::i18n::tr;
    let decline = action(
        theme,
        tr("Decline"),
        Kind::Plain,
        asks(ctx, &StageChange::Audience, StageEvent::ToAudience),
    );
    let accept = action(
        theme,
        tr("Accept"),
        Kind::Success,
        asks(ctx, &StageChange::Speak, StageEvent::Speak),
    );
    (decline.into(), accept.into())
}

/// The dock's line of the stage the call is on, wherever the window is: its
/// topic and this account's place there; invited to speak, the answers.
pub fn dock_line<'a>(ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let shown = ctx.app.call_stage()?;
    let theme = ctx.look.theme;
    let tr = backcord_iced_kit::i18n::tr;
    if shown.role == StageRole::Invited {
        let (decline, accept) = answers(ctx);
        return Some(
            column![
                text(tr("You're invited to speak."))
                    .size(14)
                    .font(BOLD)
                    .color(theme.text),
                row![decline, accept].spacing(8).wrap(),
            ]
            .spacing(6)
            .into(),
        );
    }
    let place = match shown.role {
        StageRole::Speaker => tr("You're a speaker"),
        StageRole::Audience { hand: true } => tr("You asked to speak"),
        _ => tr("You're in the audience"),
    };
    let mut words = column![
        backcord_iced_kit::elide::elide(place)
            .size(12)
            .color(theme.secondary)
    ];
    if let Some(topic) = shown.topic {
        words = words.push(
            backcord_iced_kit::elide::elide(topic)
                .size(12)
                .color(theme.muted),
        );
    }
    Some(
        row![ctx.look.glyph(Icon::Stage, 16, theme.live), words]
            .spacing(6)
            .align_y(Alignment::Center)
            .into(),
    )
}

/// The tiles with the audience under them, in one page that scrolls: raised
/// hands first; over it its count, the requests waiting, its search and for
/// a moderator Allow requests to speak from @everyone. A moderator's press
/// on the requests lists them in its place. With nobody speaking it starts
/// at the page's top. Welcome to Stages! is over it the first time. None
/// while the tiles are alone.
pub fn page(app: &App) -> Option<Element<'_, Message>> {
    let shown = shown(app).filter(|_| crowd(app))?;
    let tiles = Wrap::new(
        crate::call::stage::stage_view(app),
        TilesSeen {
            told: app.call.scrolled,
        },
    );
    let mut under = column![].spacing(FACE_GAP).width(Length::Fill);
    if welcome(app) {
        under = under.push(welcome_card(app));
    }
    under = under.extend(audience_under(app, &shown));
    Some(
        scroll_view(column![tiles, container(under).padding([8.0, EDGE])].width(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),
    )
}

/// The audience with what's over it, as [`page`] has it; none while nobody
/// listens.
fn audience_under<'a>(app: &'a App, shown: &CallStage) -> Option<Element<'a, Message>> {
    let all = audience(app);
    if all.is_empty() {
        return None;
    }
    let theme = &app.theme;
    let requests = requests_listed(app, shown.moderator);
    let head = head(app, shown, &all);
    let people = listed(app, all, shown.moderator);
    let grid = grid(app, shown.moderator);
    let near = grid.near(people.len(), app.call.audience_scrolled, in_view(app));
    // In a crowd its pictures keep their frames, as the call's tiles do.
    let players = &app.ctx().pictures.players;
    let crowded = near.len() >= crate::call::stage::CROWD;
    let _thrifty = crowded.then(|| players.thrifty(crate::call::stage::CROWD_GAP));
    let lines = people.len().div_ceil(grid.columns);
    let (before, after) = (
        near.start / grid.columns,
        lines - near.end.div_ceil(grid.columns),
    );
    let mut list = column![].spacing(FACE_GAP).width(Length::Fill);
    if people.is_empty() {
        let nobody = if requests {
            backcord_iced_kit::i18n::tr("No requests to speak right now.").to_owned()
        } else {
            backcord_iced_kit::i18n::t(format!(
                "No audience members matching \"{}\"",
                app.call.audience_search.trim()
            ))
        };
        list = list.push(text(nobody).size(12).color(theme.muted));
    }
    list = list.extend(lines_away(grid, before));
    for line in people[near].chunks(grid.columns) {
        let mut side = row![].spacing(FACE_GAP).align_y(Alignment::Start);
        for &person in line {
            let one = if requests {
                request(app, shown, person)
            } else {
                face(app, shown, person, grid.wide)
            };
            side = side.push(one);
        }
        list = list.push(container(side).height(grid.tall).clip(true));
    }
    list = list.extend(lines_away(grid, after));
    let list = Wrap::new(
        list,
        NearEnd {
            built: app.call.audience_scrolled,
        },
    );
    Some(column![head, list].spacing(6).width(Length::Fill).into())
}

/// What's over the audience, on as many lines as the call's width asks.
fn head<'a>(app: &'a App, shown: &CallStage, all: &[&'a Participant]) -> Element<'a, Message> {
    let theme = &app.theme;
    let tr = backcord_iced_kit::i18n::tr;
    let count = all.len();
    let hands = all.iter().filter(|person| raised(person)).count();
    let requests = requests_listed(app, shown.moderator);
    let mut head = row![
        text(count_words(count))
            .size(12)
            .font(BOLD)
            .color(theme.muted),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    if hands > 0 || requests {
        let words = hands_words(hands);
        let said = text(words.clone())
            .size(12)
            .color(theme.live)
            .wrapping(text::Wrapping::None);
        head = head.push(if shown.moderator {
            let icon = if requests {
                Icon::ChevronUp
            } else {
                Icon::ChevronDown
            };
            iced::widget::button(
                row![said, app.ctx().look.glyph(icon, 14, theme.live)]
                    .spacing(4)
                    .align_y(Alignment::Center),
            )
            .padding(0)
            .on_press(stage(StageEvent::Requests(!requests)))
            .style(|_, _| iced::widget::button::Style::default())
            .by_keys_as(
                words,
                crate::widgets::press::Role::Switch(requests),
                theme.text,
                true,
            )
        } else {
            said.into()
        });
    }
    // The tick and the search each go on a line of their own as the call
    // leaves no room beside the count.
    let lines = head_lines(app, shown.moderator);
    let mut heads = column![].spacing(6);
    if lines > 1 {
        heads = heads.push(head);
        head = row![].spacing(12).align_y(Alignment::Center);
    } else {
        head = head.push(Space::new().width(Length::Fill));
    }
    if shown.moderator {
        // The same switch waits for its answer whichever way it goes.
        let waits = app
            .client
            .state()
            .stage
            .waiting
            .iter()
            .any(|change| matches!(change, StageChange::EveryoneRequests { .. }));
        head = head.push(tick(
            app,
            shown.everyone_requests,
            everyone_words(),
            (connected(app.ctx()) && !waits)
                .then(|| stage(StageEvent::EveryoneRequests(!shown.everyone_requests))),
        ));
    }
    if lines > 2 {
        heads = heads.push(head);
        head = row![].spacing(12).align_y(Alignment::Center);
    } else if lines > 1 {
        head = head.push(Space::new().width(Length::Fill));
    }
    head = head.push(
        field(
            theme,
            AUDIENCE_SEARCH,
            tr("Search audience"),
            &app.call.audience_search,
            false,
            !requests,
        )
        .size(12)
        .padding([4, 8])
        .width(SEARCH)
        .on_input_maybe((!requests).then_some(|typed| stage(StageEvent::Search(typed)))),
    );
    heads.push(head).into()
}

/// Someone listening, `said` to the keys, whose card a click opens and whose
/// menu a right click.
fn with_menu<'a>(
    app: &'a App,
    shown: &CallStage,
    person: &'a Participant,
    said: String,
    who: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let (room, user) = (shown.room.clone(), person.id.clone());
    let spot = app.ctx().pressed;
    let open = Message::Call(crate::call::Event::Click(room.clone(), user.clone()));
    let who = iced::widget::button(who)
        .padding(0)
        .on_press(open)
        .style(|_, _| iced::widget::button::Style::default())
        .by_keys(said, app.theme.text);
    RightPress::new(who, move |_| {
        Message::Call(crate::call::Event::Person(
            room.clone(),
            user.clone(),
            spot.get(),
        ))
    })
    .into()
}

/// One of the audience, `wide` across: their avatar with its decoration, both
/// playing, and their name in the middle under it, beside it that they
/// moderate and their raised hand, which tells a moderator how new they are.
/// For a moderator Invite to Speak is a button on the avatar's corner under
/// the pointer or with the keys, as it is in their menu; one invited has a
/// mark that says so. Each is as tall as the others.
fn face<'a>(
    app: &'a App,
    shown: &CallStage,
    person: &'a Participant,
    wide: f32,
) -> Element<'a, Message> {
    /// What a mark beside the name takes, and "(Guest)".
    const MARK: f32 = 18.0;
    const GUEST: f32 = 54.0;
    let theme = &app.theme;
    let tr = backcord_iced_kit::i18n::tr;
    let ctx = app.ctx();
    let marked = app.client.app.stage_person(&shown.room, &person.id);
    let mut marks: Vec<Element<'a, Message>> = Vec::new();
    let mut taken = 0.0;
    // The marks' words are said with the name.
    let mut said = person.user.clone();
    let mut say = |words: &str| {
        said.push_str(", ");
        said.push_str(words);
    };
    if app.client.app.discord_guest(&shown.room, &person.id) {
        let guest = text(tr("(Guest)"))
            .size(12)
            .color(theme.muted)
            .wrapping(text::Wrapping::None);
        marks.push(guest.into());
        taken += GUEST;
    }
    if marked.is_some_and(|marked| marked.moderator) {
        say(tr("Stage Moderator"));
        marks.push(moderator_mark(app));
        taken += MARK;
    }
    if raised(person) {
        let hand = ctx.look.glyph(Icon::Hand, 14, theme.live);
        marks.push(match marked.filter(|_| shown.moderator) {
            Some(marked) => {
                say(standing(marked.standing));
                told(app, hand, standing(marked.standing))
            }
            None => hand.into(),
        });
        taken += MARK;
    }
    if person.invited() {
        let mark = ctx.look.glyph(Icon::Mic, 14, theme.live);
        say(tr("Invited"));
        marks.push(told(app, mark, tr("Invited")));
        taken += MARK;
    }
    // A long name is cut with "…" to what they leave.
    let name = row![
        backcord_iced_kit::elide::elide(person.user.as_str())
            .size(12)
            .color(crate::call::stage::marked_ink(person).unwrap_or(theme.text))
            .reserve(taken)
    ]
    .extend(marks)
    .spacing(4)
    .align_y(Alignment::Center)
    .width(Length::Shrink);
    let decoration = ctx.state.cosmetics.decoration(person.decoration.as_deref());
    let avatar = ctx.face(
        Face::new(person.avatar.as_deref(), &person.user, AVATAR).decoration(decoration, true),
    );
    let who = column![avatar, name]
        .spacing(OVER)
        .padding(Padding::ZERO.top(OVER))
        .width(wide)
        .height(FACE_TALL)
        .align_x(Alignment::Center);
    let who = with_menu(app, shown, person, said, who);
    if !shown.moderator || person.local || person.invited() {
        return who;
    }
    let invite = round_button_of(
        ctx.look.glyph(Icon::Mic, 14, theme.text),
        tr("Invite to Speak"),
        theme.raised,
        theme,
        asks(
            ctx,
            &StageChange::Invite(person.id.clone()),
            StageEvent::Invite(person.id.clone()),
        ),
        CORNER,
    );
    // Over the avatar's bottom right.
    let invite = container(invite).padding(Padding {
        top: OVER + AVATAR - CORNER + 2.0,
        left: (wide + AVATAR) / 2.0 - CORNER + 4.0,
        ..Padding::ZERO
    });
    Hover::new(who, invite).into()
}

/// `mark`, saying `words` under the pointer.
fn told<'a>(
    app: &'a App,
    mark: impl Into<Element<'a, Message>>,
    words: &'static str,
) -> Element<'a, Message> {
    iced::widget::tooltip(
        mark,
        crate::controls::tip(&app.theme, words),
        iced::widget::tooltip::Position::Top,
    )
    .gap(6)
    .into()
}

/// One of the requests to speak, as its moderator answers it: who asks and
/// how new they are, Invite to Speak, and dismissing it, which lowers their
/// hand.
fn request<'a>(app: &'a App, shown: &CallStage, person: &'a Participant) -> Element<'a, Message> {
    let theme = &app.theme;
    let tr = backcord_iced_kit::i18n::tr;
    let ctx = app.ctx();
    let who = row![
        ctx.avatar(person.avatar.as_deref(), &person.user, 24.0, 12.0, 1.0),
        backcord_iced_kit::elide::elide(person.user.as_str())
            .size(14)
            .color(crate::call::stage::marked_ink(person).unwrap_or(theme.text)),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let mut line = row![
        container(with_menu(app, shown, person, person.user.clone(), who))
            .width(Length::Fill)
            .clip(true)
    ]
    .spacing(8)
    .height(REQUEST)
    .align_y(Alignment::Center);
    let tight = width(app) < TIGHT;
    if !tight && let Some(marked) = app.client.app.stage_person(&shown.room, &person.id) {
        line = line.push(
            text(standing(marked.standing))
                .size(12)
                .color(theme.muted)
                .wrapping(text::Wrapping::None),
        );
    }
    let id = || person.id.clone();
    let invite = asks(ctx, &StageChange::Invite(id()), StageEvent::Invite(id()));
    let invite: Element<'_, Message> = if tight {
        ctx.look
            .icon_button(Icon::Check, tr("Invite to Speak"), invite)
            .into()
    } else {
        action(theme, tr("Invite to Speak"), Kind::Plain, invite)
            .small()
            .into()
    };
    line.push(invite)
        .push(ctx.look.icon_button(
            Icon::X,
            tr("Dismiss request"),
            asks(
                ctx,
                &StageChange::ToAudience(id()),
                StageEvent::MoveToAudience(id()),
            ),
        ))
        .into()
}

/// Whether someone on the stage the call shows moderates it.
pub fn moderates(app: &App, user: &str) -> bool {
    shown(app).is_some_and(|shown| {
        app.client
            .app
            .stage_person(&shown.room, user)
            .is_some_and(|person| person.moderator)
    })
}

/// The shield beside a Stage Moderator's name, which says so under the
/// pointer.
pub fn moderator_mark(app: &App) -> Element<'_, Message> {
    told(
        app,
        app.ctx().look.glyph(Icon::Shield, 12, app.theme.muted),
        backcord_iced_kit::i18n::tr("Stage Moderator"),
    )
}
