//! A Discord stage the call is on, as Discord's client shows it: over the
//! tiles, its topic (or that nobody started it) with this account's place
//! there: Request to Speak or Lower Hand in the audience, Move to Audience
//! as a speaker, Accept and Decline when invited; and for its moderators
//! Start Stage, Edit Topic and End Stage, each in a dialog
//! (`server_dialogs/stage.rs`). The tiles are its speakers alone; under
//! them its audience in a grid that scrolls down, the raised hands first,
//! each with Invite to Speak for a moderator. A click on one opens their
//! card, a right click their menu, where a speaker is moved to the audience.
//! The live topic says how many speak, and Invite opens the invite dialog
//! for the stage. Over the audience, its count, the requests to speak
//! waiting (for a moderator a button that lists them, each to invite or
//! dismiss), its search and, for moderators, Allow requests to speak from
//! @everyone; a raised hand shows a moderator how new its person is, and a
//! Stage Moderator wears a shield. The first time in an audience, Welcome to
//! Stages! takes the audience's place until Got it!. A button waits while
//! Discord hasn't answered it, and while the call isn't connected. The core
//! keeps the stage (`Application::call_stage`, `AppState::stage`); this is
//! its view, with the dock's line of it.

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
    controls::{Kind, action, field},
    ctx::Ctx,
    fonts::BOLD,
    pictures::Icon,
    widgets::{At, Hooks, Inner, RightPress, Stateless, Wrap, scroll_view},
};

/// The bar over the tiles, and Welcome to Stages! under them.
pub const BAR: f32 = 56.0;
pub const AUDIENCE: f32 = 156.0;
/// The audience's edges and its first line, over its faces.
const HEAD: f32 = 46.0;
/// What each line more over the audience adds to it, in a narrow call.
const HEAD_LINE: f32 = 30.0;
/// Under these widths of the call its words don't fit in Italian: some
/// buttons are icons, then all but those an invitation asks for.
const NARROW: f32 = 700.0;
const TIGHT: f32 = 480.0;
/// What an error under the bar's line adds to it.
const ERROR: f32 = 32.0;
/// How wide each of the audience is, their name cut to it.
const FACE: f32 = 84.0;
/// The room between two of them, across and down.
const FACE_GAP: f32 = 12.0;
/// How tall each is, and with what a moderator sees and does under it.
const FACE_TALL: f32 = 56.0;
const MODERATED_TALL: f32 = 120.0;
/// How tall each request to speak is in the moderators' list.
const REQUEST: f32 = 36.0;
/// The most of the audience in view at once, and how much more is built
/// over it and under it.
const IN_VIEW: f32 = 264.0;
const REACH: f32 = 480.0;
/// A window lower than this shows one line of the audience at a time.
const LOW: f32 = 720.0;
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
    let near = grid(app, shown.moderator).near(people.len(), app.call.audience_scrolled);
    people.drain(near).collect()
}

/// How those listed under the tiles are laid out: so many side by side,
/// each line so tall.
#[derive(Clone, Copy, Debug)]
struct Grid {
    columns: usize,
    tall: f32,
}

/// The audience's grid as wide as the call, or the requests one a line.
fn grid(app: &App, moderator: bool) -> Grid {
    if requests_listed(app, moderator) {
        Grid {
            columns: 1,
            tall: REQUEST,
        }
    } else {
        faces(app, moderator)
    }
}

fn faces(app: &App, moderator: bool) -> Grid {
    let across = (width(app) - 32.0 + FACE_GAP) / (FACE + FACE_GAP);
    Grid {
        columns: across.floor().max(1.0) as usize,
        tall: if moderator { MODERATED_TALL } else { FACE_TALL },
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

    /// Which of `count` are built, `offset` down: whole lines, those in
    /// view and those within [`REACH`] of it. A stage may have thousands
    /// listening, and each face asks what marks it wears.
    fn near(self, count: usize, offset: f32) -> std::ops::Range<usize> {
        let lines = count.div_ceil(self.columns);
        // Fewer than when it was scrolled there, they're at their end.
        let end = (self.height(lines) - self.tall).max(0.0);
        let offset = offset.clamp(0.0, end);
        let first = ((offset - REACH) / self.pitch()).floor().max(0.0) as usize;
        let last = ((offset + IN_VIEW + REACH) / self.pitch()).ceil() as usize;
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
        && shown(app).is_some()
        && !crate::call::stage::theatre_shown(app)
        && state.browse.is_none()
        && state.boosts_page.is_none()
        && !welcome(app)
        && heard(app)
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
        let from = at.viewport.y - at.bounds.y;
        if at.viewport.height > 0.0 && (from - self.built).abs() > REACH / 2.0 {
            // Said once until the faces are built anew.
            self.built = from;
            shell.publish(stage(StageEvent::AudienceScrolled(from)));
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

/// How high the bar is: taller while it says an error.
fn bar_height(app: &App) -> f32 {
    BAR + if error(app).is_some() { ERROR } else { 0.0 }
}

/// How much of the call's height the stage's bar and audience take.
pub fn height(app: &App) -> f32 {
    let Some(shown) = shown(app) else {
        return 0.0;
    };
    bar_height(app)
        + if welcome(app) {
            AUDIENCE
        } else if heard(app) {
            audience_height(app, shown.moderator)
        } else {
            0.0
        }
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

/// How many lines the audience's count, requests, tick and search take.
fn head_lines(app: &App, moderator: bool) -> u8 {
    match (width(app), moderator) {
        (width, true) if width < TIGHT => 3,
        (width, _) if width < TIGHT => 2,
        (width, true) if width < NARROW => 2,
        _ => 1,
    }
}

/// As tall as its faces up to three lines of them, two for a moderator,
/// whose are taller, and one in a low window; the rest scroll. Neither the
/// search nor the requests' list changes it.
fn audience_height(app: &App, moderator: bool) -> f32 {
    let people = &app.client.state().voice.participants;
    let count = people.iter().filter(|person| person.listens()).count();
    let faces = faces(app, moderator);
    let most = match (app.window.height < LOW, moderator) {
        (true, _) => 1,
        (false, true) => 2,
        (false, false) => 3,
    };
    let lines = count.div_ceil(faces.columns).clamp(1, most);
    HEAD + f32::from(head_lines(app, moderator) - 1) * HEAD_LINE + faces.height(lines)
}

/// One of the bar's buttons: `label` in words, or under the pointer on its
/// `icon`.
fn choice<'a>(
    app: &'a App,
    icon: Option<Icon>,
    label: &'static str,
    kind: Kind,
    press: Option<Message>,
) -> Element<'a, Message> {
    match icon {
        Some(icon) => {
            let danger = matches!(kind, Kind::Danger);
            let button = app.ctx().look.icon_button(icon, label, press);
            if danger {
                button.danger(None).into()
            } else {
                button.into()
            }
        }
        None => action(&app.theme, label, kind, press).into(),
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

/// Welcome to Stages!, in the audience's place, with Got it!.
fn welcome_panel(app: &App) -> Element<'_, Message> {
    let theme = &app.theme;
    let tr = backcord_iced_kit::i18n::tr;
    let bullet = |words: &'static str| {
        row![
            text("•").size(13).color(theme.muted),
            text(tr(words)).size(13).color(theme.text),
        ]
        .spacing(6)
    };
    // Longer words, or a narrow call, scroll in the audience's place.
    let page = crate::widgets::scroll_view(
        column![
            text(tr("Welcome to Stages!"))
                .size(16)
                .font(BOLD)
                .color(theme.text),
            bullet("Your mic will be muted unless you are invited to speak."),
            bullet("You can leave and rejoin anytime without making noise."),
            bullet("Request to speak to join the conversation!"),
            action(
                theme,
                tr("Got it!"),
                Kind::Primary,
                Some(stage(StageEvent::Welcomed)),
            ),
        ]
        .width(Length::Fill)
        .padding([8, 16])
        .spacing(6),
    )
    .height(Length::Fill);
    container(page)
        .height(AUDIENCE)
        .width(Length::Fill)
        .clip(true)
        .into()
}

/// The bar over the tiles: the topic and what this account may do.
pub fn bar(app: &App) -> Option<Element<'_, Message>> {
    let shown = shown(app)?;
    let theme = &app.theme;
    let tr = backcord_iced_kit::i18n::tr;
    let ctx = app.ctx();
    let ink = theme.text;
    let mut line = row![ctx.look.glyph(Icon::Stage, 20, theme.live)]
        .spacing(12)
        .align_y(Alignment::Center);
    let width = width(app);
    let tight = width < TIGHT;
    let invited = shown.role == StageRole::Invited;
    // Even as icons the rest would leave its answers no width: it comes
    // back once the invitation is answered.
    let alone = tight && invited;
    // An invitation's words and answers need the room.
    let small = |icon: Icon| (invited || width < NARROW).then_some(icon);
    let least = |icon: Icon| tight.then_some(icon);
    let words: Element<'_, Message> = match &shown.topic {
        _ if alone => backcord_iced_kit::elide::elide(tr("You're invited to speak."))
            .size(14)
            .font(BOLD)
            .color(ink)
            .into(),
        Some(topic) => column![
            backcord_iced_kit::elide::elide(topic.clone())
                .size(16)
                .font(BOLD)
                .color(ink),
            backcord_iced_kit::elide::elide(format!(
                "{} · {}",
                tr("Live stage"),
                speaking(speakers(app))
            ))
            .size(12)
            .color(theme.live),
        ]
        .spacing(2)
        .into(),
        None => text(if shown.moderator {
            tr("Nobody started this stage. Start it with a topic for its audience.")
        } else {
            tr("Nobody started this stage yet.")
        })
        .size(14)
        .color(theme.muted)
        .into(),
    };
    line = line.push(container(words).width(Length::Fill).clip(true));
    if shown.topic.is_some() && !alone {
        line = line.push(ctx.look.icon_button(
            Icon::UserPlus,
            tr("Invite friends to Stage"),
            stage(StageEvent::InviteFriends),
        ));
    }
    if shown.moderator && !alone {
        if shown.topic.is_some() {
            line = line.push(choice(
                app,
                small(Icon::Pencil),
                tr("Edit Topic"),
                Kind::Plain,
                connected(ctx).then(|| stage(StageEvent::EditTopic(true))),
            ));
            line = line.push(choice(
                app,
                small(Icon::X),
                tr("End Stage"),
                Kind::Danger,
                asks(ctx, &StageChange::End, StageEvent::AskEnd(true)),
            ));
        } else {
            line = line.push(choice(
                app,
                least(Icon::Stage),
                tr("Start Stage"),
                Kind::Primary,
                connected(ctx).then(|| stage(StageEvent::EditTopic(true))),
            ));
        }
    }
    match shown.role {
        StageRole::Invited => {
            if !tight {
                line = line.push(
                    text(tr("You're invited to speak."))
                        .size(14)
                        .font(BOLD)
                        .color(ink),
                );
            }
            let (decline, accept) = answers(ctx);
            line = line.push(decline).push(accept);
        }
        StageRole::Audience { .. } if shown.moderator => {
            line = line.push(choice(
                app,
                least(Icon::Mic),
                tr("Become a Speaker"),
                Kind::Primary,
                asks(ctx, &StageChange::Speak, StageEvent::Speak),
            ));
        }
        StageRole::Audience { hand: true } => {
            line = line.push(choice(
                app,
                least(Icon::X),
                tr("Lower Hand"),
                Kind::Plain,
                asks(ctx, &StageChange::Hand(false), StageEvent::Hand(false)),
            ));
        }
        StageRole::Audience { hand: false } => {
            line = line.push(choice(
                app,
                least(Icon::Hand),
                tr("Request to Speak"),
                Kind::Primary,
                asks(ctx, &StageChange::Hand(true), StageEvent::Hand(true))
                    .filter(|_| shown.may_request),
            ));
        }
        StageRole::Speaker => {
            line = line.push(choice(
                app,
                least(Icon::Headphones),
                tr("Move to Audience"),
                Kind::Plain,
                asks(ctx, &StageChange::Audience, StageEvent::ToAudience),
            ));
        }
    }
    let mut bar = column![line].spacing(4);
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
            .height(bar_height(app))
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

/// The audience under the tiles, raised hands first; over it its count, the
/// requests waiting, its search and for a moderator Allow requests to speak
/// from @everyone. A moderator's press on the requests lists them in its
/// place. Welcome to Stages! takes its place the first time.
pub fn audience_row(app: &App) -> Option<Element<'_, Message>> {
    let shown = shown(app)?;
    if welcome(app) {
        return Some(welcome_panel(app));
    }
    let all = audience(app);
    if all.is_empty() {
        return None;
    }
    let theme = &app.theme;
    let requests = requests_listed(app, shown.moderator);
    let head = head(app, &shown, &all);
    let people = listed(app, all, shown.moderator);
    let grid = grid(app, shown.moderator);
    let near = grid.near(people.len(), app.call.audience_scrolled);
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
                request(app, &shown, person)
            } else {
                face(app, &shown, person)
            };
            side = side.push(one);
        }
        list = list.push(container(side).height(grid.tall).clip(true));
    }
    list = list.extend(lines_away(grid, after));
    Some(
        container(
            column![
                head,
                scroll_view(Wrap::new(
                    list,
                    NearEnd {
                        built: app.call.audience_scrolled,
                    },
                ))
                .width(Length::Fill)
                .height(Length::Fill),
            ]
            .spacing(6),
        )
        .padding([8, 16])
        .height(audience_height(app, shown.moderator))
        .width(Length::Fill)
        .clip(true)
        .into(),
    )
}

/// What's over the audience, on as many lines as the call's width asks.
fn head<'a>(app: &'a App, shown: &CallStage, all: &[&'a Participant]) -> Element<'a, Message> {
    let theme = &app.theme;
    let tr = backcord_iced_kit::i18n::tr;
    let t = backcord_iced_kit::i18n::t;
    let count = all.len();
    let hands = all.iter().filter(|person| raised(person)).count();
    let requests = requests_listed(app, shown.moderator);
    let mut head = row![
        text(t(format!("AUDIENCE — {count}")))
            .size(12)
            .font(BOLD)
            .color(theme.muted),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    if hands > 0 || requests {
        let words = match hands {
            0 => tr("Back to the audience").to_owned(),
            1 => tr("1 request to speak pending").to_owned(),
            _ => t(format!("{hands} requests to speak pending")),
        };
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
            tr("Allow requests to speak from @everyone"),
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
        .width(180)
        .on_input_maybe((!requests).then_some(|typed| stage(StageEvent::Search(typed)))),
    );
    heads.push(head).into()
}

/// Someone listening, whose card a click opens and whose menu a right click.
fn with_menu<'a>(
    app: &'a App,
    shown: &CallStage,
    person: &'a Participant,
    who: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let (room, user) = (shown.room.clone(), person.id.clone());
    let spot = app.ctx().pressed;
    let open = Message::Call(crate::call::Event::Click(room.clone(), user.clone()));
    let who = iced::widget::button(who)
        .padding(0)
        .on_press(open)
        .style(|_, _| iced::widget::button::Style::default())
        .by_keys(person.user.clone(), app.theme.text);
    RightPress::new(who, move |_| {
        Message::Call(crate::call::Event::Person(
            room.clone(),
            user.clone(),
            spot.get(),
        ))
    })
    .into()
}

/// One of the audience: their picture and name with its marks, and for a
/// moderator how new one who raised a hand is, and Invite to Speak.
fn face<'a>(app: &'a App, shown: &CallStage, person: &'a Participant) -> Element<'a, Message> {
    let theme = &app.theme;
    let tr = backcord_iced_kit::i18n::tr;
    let ctx = app.ctx();
    let marked = app.client.app.stage_person(&shown.room, &person.id);
    // Each as wide as the others, a long name cut with "…", so neighbours
    // never run into each other.
    let mut name = row![
        backcord_iced_kit::elide::elide(person.user.as_str())
            .size(12)
            .color(crate::call::stage::marked_ink(person).unwrap_or(theme.text))
    ]
    .spacing(4)
    .align_y(Alignment::Center);
    if app.client.app.discord_guest(&shown.room, &person.id) {
        name = name.push(text(tr("(Guest)")).size(12).color(theme.muted));
    }
    if marked.is_some_and(|marked| marked.moderator) {
        name = name.push(moderator_mark(app));
    }
    if raised(person) {
        name = name.push(ctx.look.glyph(Icon::Hand, 14, theme.live));
    }
    let who = column![
        ctx.avatar(person.avatar.as_deref(), &person.user, 32.0, 16.0, 1.0),
        name,
    ]
    .spacing(4)
    .width(FACE)
    .align_x(Alignment::Center);
    let mut face = column![with_menu(app, shown, person, who)]
        .spacing(4)
        .width(FACE)
        .align_x(Alignment::Center);
    if !shown.moderator {
        return face.into();
    }
    if raised(person)
        && let Some(marked) = marked
    {
        face = face.push(
            backcord_iced_kit::elide::elide(standing(marked.standing))
                .size(11)
                .color(theme.muted)
                .centred(),
        );
    }
    if person.invited() {
        face = face.push(text(tr("Invited")).size(11).color(theme.live));
    } else if !person.local {
        face = face.push(
            action(
                theme,
                tr("Invite to Speak"),
                Kind::Plain,
                asks(
                    ctx,
                    &StageChange::Invite(person.id.clone()),
                    StageEvent::Invite(person.id.clone()),
                ),
            )
            .small()
            // Two lines: a face is too narrow for its words on one.
            .height(44.0),
        );
    }
    face.into()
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
        container(with_menu(app, shown, person, who))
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
        action(theme, tr("Invite to Speak"), Kind::Primary, invite)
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
    iced::widget::tooltip(
        app.ctx().look.glyph(Icon::Shield, 12, app.theme.muted),
        crate::controls::tip(&app.theme, backcord_iced_kit::i18n::tr("Stage Moderator")),
        iced::widget::tooltip::Position::Top,
    )
    .gap(6)
    .into()
}
