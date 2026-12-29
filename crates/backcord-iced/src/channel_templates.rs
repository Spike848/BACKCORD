//! Channel Templates, a plug-in (`settings/pages/channel_extras_page.rs`), in
//! a server's menu where this account may create channels: a set of rooms
//! written a line each, kept under a name on this PC, and made in the server
//! in one go. What it would make shows first, with the server's limits;
//! nothing is made before that page's button. The core reads, checks and
//! makes them (`room_template.rs`).

use backcord_core::{
    application::{
        Action, CATEGORY_ROOMS_MOST, RoomPlan, RoomRun, RoomTemplateInput, SERVER_ROOMS_MOST,
        TemplateProblem,
    },
    chat::ChannelKind,
};
use backcord_iced_kit::i18n::{t, tf, tr};
use iced::{
    Alignment, Border, Color, Element, Length,
    widget::{column, container, row, text, text_editor},
};

use crate::{
    app::{App, Message},
    channel_extras,
    controls::{Kind, action},
    ctx::{Ctx, cx},
    dialog::buttons,
    fonts::SEMIBOLD,
    form,
    layout::Prefs,
    pictures::Icon,
    settings::channel_extras_page::{self as plugins, Setting, TEMPLATES},
    widgets::scroll_view,
};

/// The dialog's width, the text's height, and the most the list of rooms
/// grows to before it scrolls.
const WIDTH: f32 = 520.0;
const TEXT_HEIGHT: f32 = 260.0;
const TALLEST: f32 = 360.0;
/// The longest name a template is kept under.
const NAME_MOST: usize = 60;
const NAME: &str = "channel-template-name";

#[derive(Clone, Debug)]
pub enum Event {
    Edit(text_editor::Action),
    Name(String),
    /// A kept template, by its name.
    Pick(String),
    /// The server's own channels, written as a template.
    FromServer,
    /// The text that a template picked, or the server's, took the place of.
    BringBack,
    Save,
    /// Keeps the template of this name no more; the text stays.
    Remove,
    /// What it would make, and back to the text.
    Check(bool),
    Make,
    Stop,
    /// How it went was read.
    Read,
}

/// What it keeps while BACKCORD runs: the text stays as it closes.
#[derive(Default)]
pub struct State {
    /// The server it's open for, by its server id, and its name.
    open: Option<(String, String)>,
    name: String,
    content: text_editor::Content,
    before: Option<String>,
    checking: bool,
}

impl State {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn close(&mut self) {
        self.open = None;
        self.checking = false;
    }

    fn put(&mut self, words: &str) {
        let old = self.content.text();
        if !old.trim().is_empty() && old.trim() != words.trim() {
            self.before = Some(old);
        }
        self.content = text_editor::Content::with_text(words);
    }
}

fn message(event: Event) -> Message {
    Message::ChannelExtras(channel_extras::Event::Templates(event))
}

fn key(name: &str) -> String {
    format!("{TEMPLATES}{}", name.trim())
}

/// The templates kept, by name, in the alphabet's order.
fn kept(prefs: &Prefs) -> Vec<&str> {
    prefs
        .mq8b_text
        .keys()
        .filter_map(|key| key.strip_prefix(TEMPLATES))
        .collect()
}

/// Opens it for `server`, by its server id, named `title`.
pub fn open(app: &mut App, server: &str, title: String) {
    let state = &mut app.channel_extras.templates;
    state.open = Some((server.to_owned(), title));
    state.checking = false;
}

pub fn update(app: &mut App, event: Event) {
    let state = &mut app.channel_extras.templates;
    let Some((server, _)) = state.open.clone() else {
        return;
    };
    let input = match event {
        Event::Edit(action) => {
            state.content.perform(action);
            return;
        }
        Event::Name(name) => {
            state.name = name.chars().take(NAME_MOST).collect();
            return;
        }
        Event::Pick(name) => {
            let words = plugins::text_of(&app.layout.prefs, &key(&name)).to_owned();
            state.put(&words);
            state.name = name;
            return;
        }
        Event::FromServer => {
            let words = app.client.app.rooms_as_template(&server);
            state.put(&words);
            return;
        }
        Event::BringBack => {
            if let Some(words) = state.before.take() {
                state.put(&words);
            }
            return;
        }
        Event::Save | Event::Remove => {
            let name = state.name.trim().to_owned();
            if name.is_empty() {
                return;
            }
            let words = match event {
                Event::Save => state.content.text().trim().to_owned(),
                _ => String::new(),
            };
            plugins::set(Setting::Text(key(&name), words), &mut cx!(app));
            return;
        }
        Event::Check(checking) => {
            state.checking = checking;
            return;
        }
        Event::Make => {
            state.checking = false;
            RoomTemplateInput::Make {
                server,
                text: state.content.text(),
            }
        }
        Event::Stop => RoomTemplateInput::Stop,
        Event::Read => RoomTemplateInput::Forget,
    };
    app.client.dispatch(Action::RoomTemplate(input));
}

/// "1 channel" or "12 channels".
fn channels(count: usize) -> String {
    if count == 1 {
        tr("1 channel").to_owned()
    } else {
        tf("{} channels", &[count.to_string()])
    }
}

/// What stands in a template's way, in words.
fn problem(problem: &TemplateProblem) -> String {
    match problem {
        TemplateProblem::Line(line, why) => tf("Line {}: {}", &[line.to_string(), t(*why)]),
        TemplateProblem::CategoryFull(name, count) => tf(
            "{} would have {} channels: a category holds up to {}.",
            &[
                name.clone(),
                count.to_string(),
                CATEGORY_ROOMS_MOST.to_string(),
            ],
        ),
        TemplateProblem::ServerFull(count) => tf(
            "The server would have {} channels: a server holds up to {}, categories included.",
            &[count.to_string(), SERVER_ROOMS_MOST.to_string()],
        ),
    }
}

fn icon(kind: ChannelKind) -> Icon {
    match kind {
        ChannelKind::Text => Icon::Hash,
        ChannelKind::Voice => Icon::Voice,
        ChannelKind::Category => Icon::Folder,
        ChannelKind::Forum => Icon::Forum,
        ChannelKind::Announcement => Icon::Announcement,
        ChannelKind::Stage => Icon::Stage,
    }
}

pub fn view<'a>(state: &'a State, ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let (server, title) = state.open.as_ref()?;
    let run = ctx.state.room_run.as_ref();
    let body = if let Some(run) = run.filter(|run| run.server == *server) {
        running(ctx, run)
    } else if state.checking {
        let going = run.is_some_and(|run| !run.ended);
        checked(
            ctx,
            &ctx.app.room_plan(server, &state.content.text()),
            going,
        )
    } else {
        writing(state, ctx)
    };
    let close = Message::ChannelExtras(channel_extras::Event::Close);
    let title = tf("Channel templates for {}", std::slice::from_ref(title));
    let head = ctx.look.dialog_head(title, close.clone());
    let body = std::iter::once(head).chain(body);
    Some(ctx.look.framed(body, WIDTH, close))
}

/// The templates kept, and the text.
fn writing<'a>(state: &'a State, ctx: Ctx<'a>) -> Vec<Element<'a, Message>> {
    let theme = ctx.look.theme;
    let prefs = &ctx.layout.prefs;
    let mut body = vec![form::note(
        theme,
        tr(
            "One channel a line: = starts a category and = alone ends it, # is text, > voice, ! announcement, * stage, ? forum. After a text channel, | and its topic.",
        ),
    )];
    let kept = kept(prefs);
    if !kept.is_empty() {
        let picks = kept.into_iter().map(|name| {
            let chosen = name == state.name.trim();
            let kind = if chosen { Kind::Primary } else { Kind::Plain };
            action(
                theme,
                name.to_owned(),
                kind,
                Some(message(Event::Pick(name.to_owned()))),
            )
            .small()
            .into()
        });
        body.push(row(picks).spacing(8).wrap().into());
    }
    let (ground, ink, muted, selection, accent) = (
        theme.sunken,
        theme.text,
        theme.muted,
        theme.selection,
        theme.accent,
    );
    body.push(
        text_editor(&state.content)
            .placeholder("= Welcome\n# rules | Read these first\n> Lounge")
            .height(TEXT_HEIGHT)
            .size(15)
            .padding([8, 10])
            .on_action(|action| message(Event::Edit(action)))
            .style(move |_, status| text_editor::Style {
                background: ground.into(),
                border: Border {
                    color: Color { a: 0.8, ..accent },
                    width: if matches!(status, text_editor::Status::Focused { .. }) {
                        1.0
                    } else {
                        0.0
                    },
                    radius: 6.0.into(),
                },
                placeholder: muted,
                value: ink,
                selection,
            })
            .into(),
    );
    let mut takes = vec![
        action(
            theme,
            tr("Write This Server's Channels"),
            Kind::Plain,
            Some(message(Event::FromServer)),
        )
        .small()
        .into(),
    ];
    if state.before.is_some() {
        takes.push(
            action(
                theme,
                tr("Bring Back the Text Before"),
                Kind::Plain,
                Some(message(Event::BringBack)),
            )
            .small()
            .into(),
        );
    }
    body.push(row(takes).spacing(8).wrap().into());
    body.push(
        form::field(theme, NAME, tr("Name to keep it under"), &state.name)
            .on_input(|typed| message(Event::Name(typed)))
            .into(),
    );
    let name = state.name.trim();
    let words = state.content.text();
    let words = words.trim();
    let saved = prefs.mq8b_text.get(&key(name)).map(String::as_str);
    let keeps = !name.is_empty() && !words.is_empty() && saved != Some(words);
    let mut ends = Vec::new();
    if saved.is_some() {
        ends.push(
            action(
                theme,
                tr("Delete Template"),
                Kind::Danger,
                Some(message(Event::Remove)),
            )
            .into(),
        );
    }
    ends.push(
        action(
            theme,
            if saved.is_some() {
                tr("Replace Template")
            } else {
                tr("Save Template")
            },
            Kind::Plain,
            keeps.then(|| message(Event::Save)),
        )
        .into(),
    );
    ends.push(
        action(
            theme,
            tr("Preview"),
            Kind::Primary,
            (!words.is_empty()).then(|| message(Event::Check(true))),
        )
        .into(),
    );
    body.push(buttons(ends));
    body
}

/// What the template would make, and what stands in its way.
fn checked<'a>(ctx: Ctx<'a>, plan: &RoomPlan, going: bool) -> Vec<Element<'a, Message>> {
    let theme = ctx.look.theme;
    let mut body = Vec::new();
    if !plan.allowed {
        let words = tr("You can't create channels in this server right now.");
        body.push(form::error(theme, words).into());
    }
    if going {
        let words = tr("Channels are being made in another server. Wait for them first.");
        body.push(form::error(theme, words).into());
    }
    let mut list = column![].spacing(6).width(Length::Fill);
    for stops in &plan.problems {
        list = list.push(form::error(theme, problem(stops)).width(Length::Fill));
    }
    for room in &plan.rooms {
        let mut words = column![
            text(room.name.clone())
                .size(15)
                .font(SEMIBOLD)
                .color(theme.text)
                .wrapping(text::Wrapping::WordOrGlyph)
        ];
        if !room.topic.is_empty() {
            words = words.push(
                text(room.topic.clone())
                    .size(13)
                    .color(theme.muted)
                    .wrapping(text::Wrapping::WordOrGlyph),
            );
        }
        let inset = if room.category.is_some() { 20.0 } else { 0.0 };
        list = list.push(
            container(
                row![
                    ctx.look.glyph(icon(room.kind), 18, theme.muted),
                    words.width(Length::Fill),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding(iced::Padding::ZERO.left(inset)),
        );
    }
    body.push(container(scroll_view(list)).max_height(TALLEST).into());
    body.push(form::note(
        theme,
        tf(
            "The server has {} of the {} channels it may have, categories included; this adds {}.",
            &[
                plan.have.to_string(),
                SERVER_ROOMS_MOST.to_string(),
                plan.rooms.len().to_string(),
            ],
        ),
    ));
    body.push(form::note(
        theme,
        tr(
            "New channels start with the server's own permissions: a template holds none, so a channel that was private isn't here. Set who sees them after.",
        ),
    ));
    body.push(buttons([
        action(
            theme,
            tr("Back"),
            Kind::Plain,
            Some(message(Event::Check(false))),
        )
        .into(),
        action(
            theme,
            tf("Create {}", &[channels(plan.rooms.len())]),
            Kind::Primary,
            (plan.ready() && !going).then(|| message(Event::Make)),
        )
        .into(),
    ]));
    body
}

/// How far making them is, or how it went.
fn running<'a>(ctx: Ctx<'a>, run: &RoomRun) -> Vec<Element<'a, Message>> {
    let theme = ctx.look.theme;
    let line = |words: String| {
        text(words)
            .size(15)
            .color(theme.secondary)
            .width(Length::Fill)
            .wrapping(text::Wrapping::WordOrGlyph)
    };
    let words = if run.ended {
        "{} of {} created."
    } else {
        "Creating channels: {} of {}…"
    };
    let mut list = column![line(tf(
        words,
        &[run.done.to_string(), run.total.to_string()]
    ))]
    .spacing(6)
    .width(Length::Fill);
    for room in &run.failed {
        list = list.push(line(format!("{}: {}", room.name, t(room.why.as_str()))));
    }
    if run.ended && run.missed() > 0 {
        list = list.push(line(tf(
            "Not reached: {}. Those created stay in the server.",
            &[run.missed().to_string()],
        )));
    }
    let mut body: Vec<Element<'a, Message>> =
        vec![container(scroll_view(list)).max_height(TALLEST).into()];
    if !run.ended {
        body.push(form::note(
            theme,
            tr("One at a time, as fast as Discord allows. You can close this: it goes on."),
        ));
    }
    body.push(buttons([if run.ended {
        action(theme, tr("Done"), Kind::Primary, Some(message(Event::Read)))
    } else {
        action(theme, tr("Stop"), Kind::Danger, Some(message(Event::Stop)))
    }
    .into()]));
    body
}
