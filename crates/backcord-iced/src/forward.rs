//! Forwarding a message: choose up to five conversations (a search finds
//! them and friends with no DM yet, those chosen tick, those that can't
//! take it show greyed with why), add a message if you like, and send. Escape or
//! a click outside closes it. What it lists, and the forwarding itself, are
//! the core's (`AppState::forward_places`, `Action::Forward`).

use crate::widgets::scroll_view;
use backcord_core::{
    application::{Action, AppState, FORWARD_LIMIT},
    chat::ChatRoom,
    network::Network,
};
use iced::{
    Alignment, Border, Element, Length, Task,
    widget::{Space, button, column, container, row, text},
};

use crate::{
    app::Message,
    controls::{Kind, action, field},
    ctx::{Ctx, Cx, Focus, Request},
    dialog::dialog,
    fonts::{BOLD, MEDIUM},
    pictures::Icon,
    style::rounded,
    widgets::press::{Role, key_button, key_row},
};

/// The dialog's fields, for focus.
pub const SEARCH: &str = "forward-search";
const NOTE: &str = "forward-note";
/// The dialog's width, a row's height and the list's room.
const WIDTH: f32 = 440.0;
const ROW: f32 = 48.0;
const LIST: f32 = 300.0;

#[derive(Clone, Debug)]
pub enum Event {
    Search(String),
    Choose(String),
    Note(String),
    Send,
    Close,
}

/// The message added to what's forwarded, as it's typed.
#[derive(Default)]
pub struct Forward {
    /// What's typed since the dialog opened or last sent; with nothing
    /// typed, the core's note shows. So a forward that fails and opens the
    /// dialog again shows the note it sent.
    note: Option<String>,
}

/// Opens Forward To for several messages at once, in the timeline's order.
pub fn start_many(app: &mut crate::app::App, items: Vec<String>) -> Task<Message> {
    app.client.dispatch(Action::StartForwardMany(items));
    Task::batch([app.sync(), app.forward.open()])
}

/// Forward shows on messages that can be forwarded: Matrix forwards only
/// from a verified device.
pub fn allowed(state: &AppState) -> bool {
    state.preview
        || state.trusted
        || state
            .selected
            .as_deref()
            .is_some_and(|room| Network::of(room) == Network::Discord)
}

impl Forward {
    /// The message added, as written so far.
    pub fn note<'a>(&'a self, state: &'a AppState) -> &'a str {
        self.note
            .as_deref()
            .or_else(|| {
                state
                    .forwarding
                    .as_ref()
                    .map(|forwarding| forwarding.note.as_str())
            })
            .unwrap_or_default()
    }

    /// The dialog opens: its note starts as the core's, and its search
    /// takes the keys.
    pub fn open(&mut self) -> Task<Message> {
        self.note = None;
        iced::widget::operation::focus(SEARCH)
    }

    pub fn update(&mut self, event: Event, cx: &mut Cx<'_>) -> Task<Message> {
        match event {
            Event::Search(query) => cx.dispatch(Action::SearchForward(query)),
            Event::Choose(id) => cx.dispatch(Action::ChooseForward(id)),
            Event::Note(note) => self.note = Some(note),
            Event::Send => {
                let chosen = cx
                    .state()
                    .forwarding
                    .as_ref()
                    .is_some_and(|forwarding| !forwarding.chosen.is_empty());
                if chosen {
                    let note = self.note(cx.state()).to_owned();
                    self.note = None;
                    cx.dispatch(Action::Forward(note));
                }
            }
            Event::Close => {
                cx.dispatch(Action::CloseForward);
                cx.request(Request::Focus(Focus::Default));
            }
        }
        Task::none()
    }
}

/// The dialog over the dimmed window, while the core is forwarding.
pub fn view<'a>(forward: &'a Forward, cx: Ctx<'a>) -> Option<Element<'a, Message>> {
    View {
        s: forward.note(cx.state),
        cx,
    }
    .view()
}

/// The note typed and what the dialog reads, as its parts draw them.
#[derive(Clone, Copy)]
struct View<'a> {
    s: &'a str,
    cx: Ctx<'a>,
}

impl<'a> View<'a> {
    fn view(self) -> Option<Element<'a, Message>> {
        let state = self.cx.state;
        let forwarding = state.forwarding.as_ref()?;
        let theme = self.cx.look.theme;
        let chosen = forwarding.chosen.len();
        let send = |event| Message::Forward(event);
        let close = key_button(
            backcord_iced_kit::i18n::tr("Close"),
            theme.text,
            6.0,
            Some(send(Event::Close)),
            button(container(self.cx.look.glyph(Icon::X, 18, theme.secondary)).center(28))
                .padding(0)
                .on_press(send(Event::Close))
                .style(crate::controls::lit_style(None, theme.hover, 6.0)),
        );
        let heading = row![
            column![
                text(backcord_iced_kit::i18n::tr("Forward To"))
                    .size(18)
                    .font(BOLD)
                    .color(theme.text),
                text(if chosen < FORWARD_LIMIT {
                    backcord_iced_kit::i18n::tr("Select where you want to share this message.")
                        .to_owned()
                } else {
                    backcord_iced_kit::i18n::t(format!("Maximum {FORWARD_LIMIT} places at once."))
                })
                .size(14)
                .color(theme.secondary),
            ]
            .spacing(2)
            .width(Length::Fill),
            close
        ]
        .align_y(Alignment::Center);
        let search = field(
            theme,
            SEARCH,
            backcord_iced_kit::i18n::tr("Search"),
            &forwarding.query,
            false,
            true,
        )
        .on_input(|query| Message::Forward(Event::Search(query)));
        let places = state.forward_places();
        let people = state.forward_people();
        let mut list = column![].spacing(2);
        for room in &places {
            list = list.push(self.forward_row(room, forwarding.chosen.contains(&room.id), chosen));
        }
        // Friends with no DM yet, which one is opened with to forward.
        for friend in &people {
            let id = backcord_core::discord::person_target(&friend.id);
            let face = self
                .cx
                .avatar(friend.avatar.as_deref(), &friend.name, 32.0, 16.0, 1.0);
            let ticked = forwarding.chosen.contains(&id);
            list = list.push(self.choice(
                face,
                &friend.name,
                backcord_iced_kit::i18n::tr("Direct message").to_owned(),
                id,
                (ticked, chosen),
                false,
            ));
        }
        if places.is_empty() && people.is_empty() {
            let discord = Network::of(&forwarding.room) == Network::Discord;
            let empty = if discord {
                backcord_iced_kit::i18n::tr(
                    "We searched far and wide. Unfortunately, no results were found.",
                )
            } else if !forwarding.query.is_empty() {
                backcord_iced_kit::i18n::tr("No conversations match.")
            } else {
                backcord_iced_kit::i18n::tr(
                    "There's nowhere to forward to yet. BACKCORD forwards Matrix messages only \
                     into encrypted conversations.",
                )
            };
            list = list.push(container(text(empty).size(14).color(theme.secondary)).padding(8));
        }
        let list = scroll_view(list).height(LIST);
        let line = theme.line;
        let quote = row![
            container(Space::new())
                .width(3)
                .height(20)
                .style(move |_| rounded(line, 1.5)),
            crate::elide::elide(forwarding.quote.clone())
                .size(16)
                .color(theme.secondary),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        let note = field(
            theme,
            NOTE,
            backcord_iced_kit::i18n::tr("Add an optional message..."),
            self.s,
            false,
            true,
        )
        .on_input(|note| Message::Forward(Event::Note(note)))
        .on_submit(send(Event::Send));
        let mut foot = column![container(quote).clip(true), note]
            .spacing(12)
            .padding(iced::Padding::ZERO.top(12));
        // As Discord's client warns, the message added doesn't go where
        // slowmode would hold it.
        let slowed: Vec<String> = forwarding
            .chosen
            .iter()
            .filter_map(|id| state.rooms.iter().find(|room| room.id == *id))
            .filter(|room| room.slowed)
            .map(|room| state.destination(room))
            .collect();
        if !self.s.is_empty() && !slowed.is_empty() {
            let words = match slowed.as_slice() {
                [one] => backcord_iced_kit::i18n::t(format!(
                    "The message you added will not be sent to slowmode channel: {one}."
                )),
                many => backcord_iced_kit::i18n::t(format!(
                    "The message you added will not be sent to slowmode channels: {}.",
                    many.join(", ")
                )),
            };
            foot = foot.push(text(words).size(14).color(theme.secondary));
        }
        if let Some(error) = &forwarding.error {
            foot = foot.push(crate::form::error(theme, backcord_iced_kit::i18n::t(error)));
        }
        // Up to FORWARD_LIMIT, as Discord's button counts them.
        let label = match chosen {
            0 | 1 => backcord_iced_kit::i18n::tr("Send"),
            2 => backcord_iced_kit::i18n::tr("Send (2)"),
            3 => backcord_iced_kit::i18n::tr("Send (3)"),
            4 => backcord_iced_kit::i18n::tr("Send (4)"),
            _ => backcord_iced_kit::i18n::tr("Send (5)"),
        };
        foot = foot.push(
            row![
                Space::new().width(Length::Fill),
                action(
                    theme,
                    label,
                    Kind::Primary,
                    (chosen > 0).then_some(send(Event::Send))
                )
            ]
            .width(Length::Fill),
        );
        // In a short window the list gives way, so Send stays in sight.
        let body = column![heading, search, crate::widgets::beside::footed(list, foot)]
            .spacing(12)
            .padding(20);
        Some(dialog(theme, body.into(), WIDTH, send(Event::Close)))
    }

    /// A conversation to forward to: its avatar, or its server's icon, or
    /// its channel's icon; its name and where it is, or why it's greyed
    /// (`Application::forward_refusal`); the tick.
    fn forward_row(self, room: &'a ChatRoom, ticked: bool, chosen: usize) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let state = self.cx.state;
        let server = state
            .servers
            .iter()
            .find(|server| !room.direct && server.channels.contains(&room.id));
        let face: Element<'a, Message> = match server {
            Some(server) => self
                .cx
                .avatar(server.icon.as_deref(), &server.name, 32.0, 16.0, 1.0),
            None if room.direct => {
                self.cx
                    .avatar(room.avatar.as_deref(), &room.name, 32.0, 16.0, 1.0)
            }
            None => {
                let ground = theme.field;
                container(
                    self.cx
                        .look
                        .glyph(crate::sidebar::room_icon(room), 18, theme.secondary),
                )
                .center(32)
                .style(move |_| rounded(ground, 16))
                .into()
            }
        };
        let refusal = self.cx.app.forward_refusal(room);
        let place = match (refusal, server) {
            (Some(why), _) => backcord_iced_kit::i18n::tr(why).to_owned(),
            _ if room.direct => backcord_iced_kit::i18n::tr("Direct message").to_owned(),
            (_, Some(server)) => server.name.clone(),
            (_, None) => backcord_iced_kit::i18n::tr("Channel").to_owned(),
        };
        self.choice(
            face,
            &room.name,
            place,
            room.id.clone(),
            (ticked, chosen),
            refusal.is_some() && !ticked,
        )
    }

    /// A place's row: its face, its name and the line under it, and the
    /// tick, which a click toggles unless it's `refused` or five are
    /// chosen; a refused one shows greyed.
    fn choice(
        self,
        face: Element<'a, Message>,
        name: &str,
        place: String,
        id: String,
        (ticked, chosen): (bool, usize),
        refused: bool,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let words = format!("{name}, {place}");
        let (accent, faint) = (theme.accent, theme.faint);
        let tick = container(if ticked {
            Element::from(self.cx.look.glyph(Icon::Check, 16, theme.on_accent))
        } else {
            Space::new().into()
        })
        .center(22)
        .style(move |_| container::Style {
            background: ticked.then(|| accent.into()),
            border: Border {
                color: faint,
                width: if ticked { 0.0 } else { 2.0 },
                radius: 6.0.into(),
            },
            ..Default::default()
        });
        let line = row![
            face,
            column![
                crate::elide::elide(name.to_owned())
                    .size(16)
                    .font(MEDIUM)
                    .color(if refused { theme.muted } else { theme.text }),
                crate::elide::elide(place).size(14).color(theme.muted),
            ]
            .width(Length::Fill)
            .clip(true),
            tick
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .height(Length::Fill);
        let can = ticked || (chosen < FORWARD_LIMIT && !refused);
        let hover = theme.hover;
        let choose = can.then(|| Message::Forward(Event::Choose(id)));
        key_row(
            words,
            Role::Switch(ticked),
            theme.text,
            choose.clone(),
            button(line)
                .padding([0, 8])
                .height(ROW)
                .width(Length::Fill)
                .on_press_maybe(choose)
                .style(move |_, status| button::Style {
                    background: (can && crate::controls::lights(status)).then(|| hover.into()),
                    border: crate::style::round(6),
                    ..Default::default()
                }),
        )
    }
}
