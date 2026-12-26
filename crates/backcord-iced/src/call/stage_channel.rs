//! A Discord stage the call is on, as Discord's client shows it: over the
//! tiles, its topic (or that nobody started it) with this account's place
//! there: Request to Speak or Lower Hand in the audience, Move to Audience
//! as a speaker, Accept and Decline when invited; and for its moderators
//! Start Stage, Edit Topic and End Stage, the topic written in place. The
//! tiles are its speakers alone; under them its audience, the raised hands
//! first, each with Invite to Speak for a moderator, and the speakers'
//! Move to Audience in the same row. Starting it may tell @everyone; the
//! live topic says how many speak, and Invite opens the invite dialog for
//! the stage. Over the audience, its count, the requests to speak waiting,
//! its search and, for moderators, Allow requests to speak from @everyone;
//! a raised hand shows a moderator how new its person is, and a Stage
//! Moderator wears a shield. The first time in an audience, Welcome to
//! Stages! takes the audience's place until Got it!. The core keeps the
//! stage (`Application::call_stage`, `AppState::stage`); this is its view.

use backcord_core::application::{
    Action, CallStage, STAGE_TOPIC_LIMIT, StageInput, StageRole, Standing,
};
use backcord_core::voice::Participant;
use iced::{
    Alignment, Element, Length, Padding, Task,
    widget::{Space, column, container, operation, row, scrollable, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    controls::{Kind, action, field},
    fonts::BOLD,
    pictures::Icon,
};

/// The bar over the tiles, and the audience's row under them.
pub const BAR: f32 = 56.0;
pub const AUDIENCE: f32 = 156.0;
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
/// The topic's field, for focus and the tests.
pub const TOPIC_FIELD: &str = "stage-topic";
/// The audience's search field.
pub const AUDIENCE_SEARCH: &str = "stage-audience-search";

/// What's done on the stage.
#[derive(Clone, Debug)]
pub enum StageEvent {
    EditTopic(bool),
    WriteTopic(String),
    SaveTopic,
    End,
    Hand(bool),
    Speak,
    ToAudience,
    Invite(String),
    MoveToAudience(String),
    DismissError,
    /// Starting tells @everyone, or doesn't.
    Notify(bool),
    /// Allow requests to speak from @everyone, as a moderator.
    EveryoneRequests(bool),
    /// What's typed in the audience's search.
    Search(String),
    /// Invite friends to the stage, from the invite dialog.
    InviteFriends,
    /// Welcome to Stages! was read: Got it!.
    Welcomed,
}

fn stage(event: StageEvent) -> Message {
    Message::Call(crate::call::Event::Stage(event))
}

pub fn update(app: &mut App, event: StageEvent) -> Task<Message> {
    let focus = matches!(event, StageEvent::EditTopic(true));
    let input = match event {
        StageEvent::Search(typed) => {
            app.call.audience_search = typed;
            return Task::none();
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
        StageEvent::Notify(notify) => StageInput::Notify(notify),
        StageEvent::EveryoneRequests(allow) => StageInput::EveryoneRequests(allow),
        StageEvent::EditTopic(open) => StageInput::EditTopic(open),
        StageEvent::WriteTopic(topic) => StageInput::WriteTopic(topic),
        StageEvent::SaveTopic => StageInput::SaveTopic,
        StageEvent::End => StageInput::End,
        StageEvent::Hand(raise) => StageInput::Hand(raise),
        StageEvent::Speak => StageInput::Speak,
        StageEvent::ToAudience => StageInput::ToAudience,
        StageEvent::Invite(user) => StageInput::Invite(user),
        StageEvent::MoveToAudience(user) => StageInput::MoveToAudience(user),
        StageEvent::DismissError => StageInput::DismissError,
    };
    app.client.dispatch(Action::StageChannel(input));
    if focus {
        operation::focus(TOPIC_FIELD)
    } else {
        Task::none()
    }
}

/// The stage the call shown is on, while this account is in it.
fn shown(app: &App) -> Option<CallStage> {
    crate::call::stage::voice_here(app)
        .then(|| app.client.app.call_stage())
        .flatten()
}

/// The audience, raised hands first, as Discord lists them.
fn audience(app: &App) -> Vec<&Participant> {
    let mut audience: Vec<&Participant> = app
        .client
        .state()
        .voice
        .participants
        .iter()
        .filter(|person| person.audience)
        .collect();
    audience.sort_by_key(|person| person.requested_to_speak.is_none());
    audience
}

/// What went wrong last, said in the bar.
fn error(app: &App) -> Option<&String> {
    let state = &app.client.state().stage;
    state
        .editor
        .as_ref()
        .and_then(|editor| editor.error.as_ref())
        .or(state.error.as_ref())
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
        } else if audience(app).is_empty() {
            0.0
        } else {
            audience_height(app, shown.moderator)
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

fn audience_height(app: &App, moderator: bool) -> f32 {
    AUDIENCE + f32::from(head_lines(app, moderator) - 1) * HEAD_LINE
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
        .filter(|person| !person.audience)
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
    let state = &app.client.state().stage;
    let ink = theme.text;
    let mut line = row![app.ctx().look.glyph(Icon::Stage, 20, theme.live)]
        .spacing(12)
        .align_y(Alignment::Center);
    if let Some(editor) = &state.editor {
        let mut input = field(
            theme,
            TOPIC_FIELD,
            tr("What's your stage about?"),
            &editor.topic,
            false,
            !editor.busy,
        )
        .size(14)
        .padding([6, 10])
        .width(Length::Fill);
        if !editor.busy {
            input = input.on_input(|topic| stage(StageEvent::WriteTopic(topic)));
            if editor.ready() {
                input = input.on_submit(stage(StageEvent::SaveTopic));
            }
        }
        line = line.push(input);
        line = line.push(
            text(format!(
                "{}/{STAGE_TOPIC_LIMIT}",
                editor.topic.chars().count()
            ))
            .size(12)
            .color(theme.muted),
        );
        // Gone live meanwhile, it's the topic that changes.
        let starting = editor.starting && shown.topic.is_none();
        if starting && shown.may_notify {
            line = line.push(tick(
                app,
                editor.notify,
                tr("Notify @everyone"),
                (!editor.busy).then(|| stage(StageEvent::Notify(!editor.notify))),
            ));
        }
        line = line.push(action(
            theme,
            tr("Cancel"),
            Kind::Ghost,
            (!editor.busy).then(|| stage(StageEvent::EditTopic(false))),
        ));
        line = line.push(action(
            theme,
            if starting {
                tr("Start Stage")
            } else {
                tr("Save")
            },
            Kind::Primary,
            editor.ready().then(|| stage(StageEvent::SaveTopic)),
        ));
    } else {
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
            line = line.push(app.ctx().look.icon_button(
                Icon::UserPlus,
                tr("Invite friends to Stage"),
                stage(StageEvent::InviteFriends),
            ));
        }
        if shown.moderator && !alone {
            match shown.topic {
                Some(_) => {
                    line = line.push(choice(
                        app,
                        small(Icon::Pencil),
                        tr("Edit Topic"),
                        Kind::Plain,
                        Some(stage(StageEvent::EditTopic(true))),
                    ));
                    line = line.push(choice(
                        app,
                        small(Icon::X),
                        tr("End Stage"),
                        Kind::Danger,
                        Some(stage(StageEvent::End)),
                    ));
                }
                None => {
                    line = line.push(choice(
                        app,
                        least(Icon::Stage),
                        tr("Start Stage"),
                        Kind::Primary,
                        Some(stage(StageEvent::EditTopic(true))),
                    ));
                }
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
                line = line.push(action(
                    theme,
                    tr("Decline"),
                    Kind::Plain,
                    Some(stage(StageEvent::ToAudience)),
                ));
                line = line.push(action(
                    theme,
                    tr("Accept"),
                    Kind::Success,
                    Some(stage(StageEvent::Speak)),
                ));
            }
            StageRole::Audience { .. } if shown.moderator => {
                line = line.push(choice(
                    app,
                    least(Icon::Mic),
                    tr("Become a Speaker"),
                    Kind::Primary,
                    Some(stage(StageEvent::Speak)),
                ));
            }
            StageRole::Audience { hand: true } => {
                line = line.push(choice(
                    app,
                    least(Icon::X),
                    tr("Lower Hand"),
                    Kind::Plain,
                    Some(stage(StageEvent::Hand(false))),
                ));
            }
            StageRole::Audience { hand: false } => {
                line = line.push(choice(
                    app,
                    least(Icon::Hand),
                    tr("Request to Speak"),
                    Kind::Primary,
                    shown.may_request.then(|| stage(StageEvent::Hand(true))),
                ));
            }
            StageRole::Speaker => {
                line = line.push(choice(
                    app,
                    least(Icon::Headphones),
                    tr("Move to Audience"),
                    Kind::Plain,
                    Some(stage(StageEvent::ToAudience)),
                ));
            }
        }
    }
    let mut bar = column![line].spacing(4);
    if let Some(error) = error(app) {
        let mut said = row![
            backcord_iced_kit::form::error(theme, backcord_iced_kit::i18n::t(error.clone()))
                .width(Length::Fill)
        ];
        if state.editor.is_none() {
            said = said.push(app.ctx().look.icon_button(
                Icon::X,
                tr("Dismiss"),
                stage(StageEvent::DismissError),
            ));
        }
        bar = bar.push(said);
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

/// The audience under the tiles, raised hands first, and for a moderator
/// Invite to Speak on each, then the speakers' Move to Audience; over them
/// its count, the requests waiting, its search and for a moderator Allow
/// requests to speak from @everyone. Welcome to Stages! takes its place
/// the first time.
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
    let tr = backcord_iced_kit::i18n::tr;
    let t = backcord_iced_kit::i18n::t;
    let ctx = app.ctx();
    let count = all.len();
    let hands = all
        .iter()
        .filter(|person| person.requested_to_speak.is_some())
        .count();
    let query = app.call.audience_search.trim().to_lowercase();
    let people: Vec<&Participant> = all
        .into_iter()
        .filter(|person| query.is_empty() || person.user.to_lowercase().contains(&query))
        .collect();
    let mut head = row![
        text(t(format!("AUDIENCE — {count}")))
            .size(12)
            .font(BOLD)
            .color(theme.muted),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    if hands > 0 {
        head = head.push(
            text(if hands == 1 {
                tr("1 request to speak pending").to_owned()
            } else {
                t(format!("{hands} requests to speak pending"))
            })
            .size(12)
            .color(theme.live),
        );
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
        head = head.push(tick(
            app,
            shown.everyone_requests,
            tr("Allow requests to speak from @everyone"),
            Some(stage(StageEvent::EveryoneRequests(
                !shown.everyone_requests,
            ))),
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
            true,
        )
        .size(12)
        .padding([4, 8])
        .width(180)
        .on_input(|typed| stage(StageEvent::Search(typed))),
    );
    heads = heads.push(head);
    let mut list = row![].spacing(12).align_y(Alignment::Start);
    if people.is_empty() {
        list = list.push(
            text(t(format!(
                "No audience members matching \"{}\"",
                app.call.audience_search.trim()
            )))
            .size(12)
            .color(theme.muted),
        );
    }
    for person in people {
        // Each as wide as the others, a long name cut with "…", so
        // neighbours never run into each other.
        let mut face = column![ctx.avatar(person.avatar.as_deref(), &person.user, 32.0, 16.0, 1.0)]
            .spacing(4)
            .width(FACE)
            .align_x(Alignment::Center);
        let marked = app.client.app.stage_person(&shown.room, &person.id);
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
        if person.requested_to_speak.is_some() {
            name = name.push(ctx.look.glyph(Icon::Hand, 14, theme.live));
        }
        face = face.push(name);
        if shown.moderator
            && person.requested_to_speak.is_some()
            && let Some(marked) = marked
        {
            face = face.push(
                backcord_iced_kit::elide::elide(standing(marked.standing))
                    .size(11)
                    .color(theme.muted)
                    .centred(),
            );
        }
        if shown.moderator && !person.local {
            face = face.push(
                action(
                    theme,
                    tr("Invite to Speak"),
                    Kind::Plain,
                    Some(stage(StageEvent::Invite(person.id.clone()))),
                )
                .small()
                // Two lines: a face is too narrow for its words on one.
                .height(44.0),
            );
        }
        list = list.push(face);
    }
    let speakers: Vec<&Participant> = app
        .client
        .state()
        .voice
        .participants
        .iter()
        .filter(|person| !person.audience && !person.local && shown.moderator)
        .collect();
    if !speakers.is_empty() {
        list = list.push(Space::new().width(24));
        for person in speakers {
            list = list.push(
                column![
                    backcord_iced_kit::elide::elide(person.user.as_str())
                        .size(12)
                        .color(crate::call::stage::marked_ink(person).unwrap_or(theme.muted))
                        .centred(),
                    action(
                        theme,
                        tr("Move to Audience"),
                        Kind::Ghost,
                        Some(stage(StageEvent::MoveToAudience(person.id.clone()))),
                    )
                    .small()
                    .height(44.0),
                ]
                .spacing(4)
                .width(FACE + 24.0)
                .align_x(Alignment::Center),
            );
        }
    }
    Some(
        container(
            column![
                heads,
                scrollable(list)
                    .direction(scrollable::Direction::Horizontal(crate::widgets::no_bar(),)),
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
