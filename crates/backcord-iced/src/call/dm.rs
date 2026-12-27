//! A DM's call: the call's stage above the messages while this account is
//! in it, else who is in it and a way to join or answer (`call_invite`); a
//! call ringing in another conversation, over everything (`incoming_view`);
//! and the question before leaving one call for another (`switch_view`).

use std::{rc::Rc, time::Duration};

use backcord_core::chat::{ChatRoom, VoicePerson};
use iced::{
    Alignment, Border, Color, Element, Length, Padding,
    advanced::{Shell, renderer},
    widget::{Space, column, container, opaque, row, text},
    window,
};
use iced_wgpu::swap::Shape;

use super::{Event, ringing, who_is_here};
use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    controls::{self, Kind, call_button},
    dialog::dialog,
    fonts::BOLD,
    pictures::{Face, Icon},
    style::{card_shadow, fill, rounded},
    widgets::{At, Hooks, Inner, Renderer, Wrap, motion, parts},
};

/// A DM's call panel above its messages: the least it takes while in the
/// call, and its height while offering to join.
const CALL_LEAST: f32 = 260.0;
const INVITE: f32 = 210.0;
/// How much of the room it takes beside the messages', more while a tile
/// shows large.
const SHARE: f32 = 0.8;
const SHARE_FOCUSED: f32 = 1.8;
/// The incoming call's card, and how far under the window's top it shows.
const INCOMING_WIDTH: f32 = 300.0;
const INCOMING_TOP: f32 = 64.0;
/// About how tall the card is, which a short window raises it for.
const INCOMING_TALL: f32 = 290.0;
/// The faces of those in a call offered to join: their side, the room for
/// two decorations side by side, each 6 px out of its avatar, and the most
/// that show, the rest counted.
const FACE: f32 = 56.0;
const FACES_GAP: f32 = 12.0;
const FACES_MOST: usize = 8;

/// The open DM, where it has calls.
pub fn dm_call(app: &App) -> Option<&ChatRoom> {
    app.client
        .state()
        .selected_room()
        .filter(|room| room.direct && room.capabilities.dm_calls)
}

/// The DM's call shows above its messages: this account is in it,
/// someone else is, or it rings.
fn dm_call_shown(app: &App) -> Option<&ChatRoom> {
    dm_call(app).filter(|room| {
        crate::call::stage::voice_here(app) || !room.people.is_empty() || room.incoming
    })
}

/// The DM's call panel's height out of the room between the header
/// and the composer, `below_header` being all below the header.
pub fn dm_panel_height(app: &App, below_header: f32) -> f32 {
    let room = (crate::composer::composer_top(app) - (app.window.height - below_header)).max(0.0);
    if !crate::call::stage::voice_here(app) {
        return INVITE;
    }
    let share = if app.call.focus.is_some() || crate::call::stage::side::shown(app) {
        SHARE_FOCUSED
    } else {
        SHARE
    };
    (room * share / (1.0 + share)).max(CALL_LEAST)
}

/// The DM's call above its messages, while it shows.
pub fn dm_call_view(app: &App) -> Option<Element<'_, Message>> {
    let room = dm_call_shown(app)?;
    // The banners show under the header too, as the stage's size has them.
    let width = crate::conversation::chat_right(app) - crate::free_layout::left_width(&app.layout);
    let banners = crate::banners::height(app.ctx(), width);
    let below_header = app.window.height - crate::header::HEIGHT - 1.0 - banners;
    let height = dm_panel_height(app, below_header);
    let body = if crate::call::stage::voice_here(app) {
        crate::call::stage::call_panel(app)
    } else {
        call_invite(app, room)
    };
    let theme = &app.theme;
    let stage = theme.stage;
    Some(
        column![
            container(body)
                .width(Length::Fill)
                .height(height - 1.0)
                .style(move |_| fill(stage)),
            controls::bar(theme.edge, Length::Fill, 1),
        ]
        .into(),
    )
}

/// Those in the call the open DM ([`call_invite`]) or voice channel offers
/// to join, while this account isn't in it.
pub fn offered(app: &App) -> &[VoicePerson] {
    if crate::call::stage::voice_here(app) {
        return &[];
    }
    let room = if crate::call::stage::voice_selected(app) {
        app.client.state().selected_room()
    } else {
        dm_call_shown(app)
    };
    room.map_or(&[][..], |room| room.people.as_slice())
}

/// The addresses of the pictures of the faces that offer shows: their
/// avatars and the decorations they wear.
pub fn offered_pictures(app: &App) -> Vec<&str> {
    let cosmetics = app.client.state().cosmetics;
    offered(app)
        .iter()
        .take(FACES_MOST)
        .flat_map(|person| {
            [
                person.avatar.as_deref(),
                cosmetics.decoration(person.decoration.as_deref()),
            ]
        })
        .flatten()
        .collect()
}

/// How many of `people` show their face in `width`, the last place kept for
/// the count of the others when they don't all fit.
fn faces_fit(people: usize, width: f32) -> usize {
    let places = ((width + FACES_GAP) / (FACE + FACES_GAP)).max(1.0) as usize;
    let places = places.min(FACES_MOST);
    if people <= places { people } else { places - 1 }
}

/// The faces of `people` in a row no wider than `width`, then how many more
/// there are.
pub fn faces<'a>(app: &'a App, people: &'a [VoicePerson], width: f32) -> Element<'a, Message> {
    let theme = &app.theme;
    let cosmetics = app.client.state().cosmetics;
    let fit = faces_fit(people.len(), width);
    let mut faces = row![].spacing(FACES_GAP);
    for person in &people[..fit] {
        faces = faces.push(
            app.ctx().face(
                Face::new(person.avatar.as_deref(), &person.name, FACE)
                    .decoration(cosmetics.decoration(person.decoration.as_deref()), true),
            ),
        );
    }
    if fit < people.len() {
        let raised = theme.raised;
        let more = text(format!("+{}", people.len() - fit))
            .size(16)
            .font(BOLD)
            .color(theme.secondary);
        faces = faces.push(
            container(more)
                .center(FACE)
                .style(move |_| rounded(raised, FACE / 2.0)),
        );
    }
    faces.into()
}

/// A DM's call this account isn't in: who is, and a way to join it, or to
/// answer it when it rings.
fn call_invite<'a>(app: &'a App, room: &'a ChatRoom) -> Element<'a, Message> {
    let theme = &app.theme;
    let width = crate::call::stage::stage_size(app).width - 2.0 * 20.0;
    let incoming = room.incoming;
    let note = match (incoming, room.people.is_empty()) {
        (true, true) => backcord_iced_kit::i18n::tr("Incoming call.").to_owned(),
        (true, false) => who_is_here(
            &room.people,
            "{} is calling you.",
            "{} are calling you.",
            "",
        ),
        (false, _) => who_is_here(
            &room.people,
            "{} is in the call.",
            "{} are in the call.",
            "",
        ),
    };
    let can_join = app.client.state().can_join_voice(&room.id);
    let mut buttons = row![].spacing(16);
    if incoming {
        buttons = buttons.push(crate::widgets::near::exact(call_button(
            app.look().glyph(Icon::PhoneOff, 22, theme.on_danger),
            backcord_iced_kit::i18n::tr("Decline"),
            theme.danger,
            theme,
            Some(Message::Call(Event::Answer(room.id.clone(), false))),
        )));
    }
    buttons = buttons.push(call_button(
        app.look().glyph(Icon::Phone, 22, iced::Color::WHITE),
        if incoming {
            backcord_iced_kit::i18n::tr("Accept")
        } else {
            backcord_iced_kit::i18n::tr("Join the call")
        },
        crate::style::good(theme),
        theme,
        can_join.then(|| Message::Call(Event::Answer(room.id.clone(), true))),
    ));
    if incoming {
        buttons = buttons.push(video_button(app, room, can_join));
    }
    container(
        column![
            faces(app, &room.people, width),
            text(note)
                .size(16)
                .color(theme.secondary)
                .align_x(Alignment::Center),
            buttons,
        ]
        .spacing(12)
        .padding(20)
        .align_x(Alignment::Center),
    )
    .center(Length::Fill)
    .into()
}

/// Answers `room`'s ringing call with the camera on.
fn video_button<'a>(app: &'a App, room: &ChatRoom, can_join: bool) -> Element<'a, Message> {
    let theme = &app.theme;
    call_button(
        app.look().glyph(Icon::Video, 22, iced::Color::WHITE),
        backcord_iced_kit::i18n::tr("Video"),
        crate::style::good(theme),
        theme,
        can_join.then(|| Message::Call(Event::AnswerVideo(room.id.clone()))),
    )
}

/// A screen of its own is over the whole window: Settings, but while the
/// theme is tried on the window, a server's or a channel's.
pub fn screen_over(app: &App) -> bool {
    app.win
        .settings
        .get()
        .is_some_and(|settings| !settings.customizing())
        || app.server_screen.get().is_some()
        || app.channel_screen.get().is_some()
}

/// A call ringing this account in a DM that isn't open, or is under another
/// screen, at the window's top until it's answered or stops.
pub fn incoming_view(app: &App) -> Option<Element<'_, Message>> {
    let state = app.client.state();
    // The open DM's own call answers in its panel, while that shows.
    let covered = screen_over(app) || crate::call::stage::full_shown(app);
    let room = ringing(state).find(|room| covered || state.selected.as_ref() != Some(&room.id))?;
    let can_join = state.can_join_voice(&room.id);
    let theme = &app.theme;
    let detail = if room.person.is_some() || room.people.is_empty() {
        backcord_iced_kit::i18n::tr("Incoming call").to_owned()
    } else {
        who_is_here(&room.people, "{} is calling", "{} are calling", "")
    };
    // A ring that pulses while it rings.
    let ring = Pulse::new(
        container(
            app.ctx()
                .avatar(room.avatar.as_deref(), &room.name, 72.0, 36.0, 1.0),
        )
        .center(92),
        crate::style::good(theme),
        3.0,
        crate::pictures::plays(app),
    );
    let answer = |accept: bool| Message::Call(Event::Answer(room.id.clone(), accept));
    let card = column![
        container(ring).center_x(Length::Fill),
        crate::elide::elide(room.name.as_str())
            .size(18)
            .font(BOLD)
            .color(theme.text)
            .centred(),
        text(detail)
            .size(16)
            .color(theme.secondary)
            .width(Length::Fill)
            .align_x(Alignment::Center),
        container(
            row![
                crate::widgets::near::exact(call_button(
                    app.look().glyph(Icon::PhoneOff, 22, theme.on_danger),
                    backcord_iced_kit::i18n::tr("Decline"),
                    theme.danger,
                    theme,
                    Some(answer(false)),
                )),
                call_button(
                    app.look().glyph(Icon::Phone, 22, iced::Color::WHITE),
                    backcord_iced_kit::i18n::tr("Accept"),
                    crate::style::good(theme),
                    theme,
                    can_join.then(|| answer(true)),
                ),
                video_button(app, room, can_join),
            ]
            .spacing(16)
        )
        .padding(Padding {
            top: 6.0,
            ..Padding::ZERO
        })
        .center_x(Length::Fill),
    ]
    .spacing(10)
    .padding(20);
    let (ground, edge) = (theme.raised, theme.edge);
    let card = opaque(
        container(card)
            .width(INCOMING_WIDTH.min(app.window.width - 16.0))
            .style(move |_| container::Style {
                background: Some(ground.into()),
                border: crate::style::edge(edge, 12.0),
                shadow: card_shadow(),
                ..Default::default()
            }),
    );
    let top = INCOMING_TOP.min((app.window.height - INCOMING_TALL).max(8.0));
    let card = motion::pop(card, motion::key(&room.id), None);
    // Over the list: a card's video playing leaves it out.
    let layer = column![Space::new().height(top), crate::web_video::cover(card)];
    Some(container(layer).center_x(Length::Fill).into())
}

/// What switching calls asks, while it asks: to leave the call this
/// account is in for another, perhaps to watch someone's stream; and
/// whether it joins one (from none, to watch).
fn switch_prompt(app: &App) -> Option<(String, bool)> {
    let state = app.client.state();
    let id = state.switch_voice.as_ref()?;
    let voice = &state.voice;
    let room = state.rooms.iter().find(|room| &room.id == id);
    let target = room.map_or("the other channel", |room| room.name.as_str());
    let muted = if crate::call::stage::joins_muted(app) {
        " You'll join muted."
    } else {
        ""
    };
    let watch = state
        .pending_watch
        .as_ref()
        .filter(|(watched, _)| watched == id)
        .map(|(_, user)| {
            room.and_then(|room| room.people.iter().find(|person| &person.id == user))
                .map_or("someone", |person| person.name.as_str())
        });
    Some(match watch {
        Some(name) if !voice.active() => (
            backcord_iced_kit::i18n::t(format!("Join {target} to watch {name}'s stream?")),
            true,
        ),
        Some(name) => (
            backcord_iced_kit::i18n::t(format!(
                "You're already in {}. Leave it and join {target} to watch {name}'s stream?{muted}",
                voice.name
            )),
            false,
        ),
        None => (
            backcord_iced_kit::i18n::t(format!(
                "You're already in {}. Leave it and join {target}?{muted}",
                voice.name
            )),
            false,
        ),
    })
}

/// Switching voice channels asks first; Escape cancels and Enter confirms.
pub fn switch_view(app: &App) -> Option<Element<'_, Message>> {
    let (prompt, joins) = switch_prompt(app)?;
    let theme = &app.theme;
    let soft = theme.accent_soft;
    let badge = container(app.look().glyph(Icon::Volume, 20, theme.accent))
        .center(40)
        .style(move |_| rounded(soft, 20));
    let body = column![
        row![
            column![badge],
            column![
                text(if joins {
                    backcord_iced_kit::i18n::tr("Watch stream?")
                } else {
                    backcord_iced_kit::i18n::tr("Switch voice channel?")
                })
                .size(18)
                .font(BOLD)
                .color(theme.text),
                text(prompt).size(16).color(theme.secondary),
            ]
            .spacing(6)
            .width(Length::Fill),
        ]
        .spacing(14),
        if joins {
            Element::from(Space::new())
        } else {
            don_t_show_again(app)
        },
        row![
            Space::new().width(Length::Fill),
            Element::from(controls::action(
                theme,
                backcord_iced_kit::i18n::tr("Cancel"),
                Kind::Ghost,
                Some(Message::Call(Event::Switch(false))),
            )),
            Element::from(controls::action(
                theme,
                if joins {
                    backcord_iced_kit::i18n::tr("Join")
                } else {
                    backcord_iced_kit::i18n::tr("Switch channel")
                },
                Kind::Primary,
                Some(Message::Call(Event::Switch(true))),
            )),
        ]
        .spacing(8),
    ]
    .spacing(18)
    .padding(20);
    let width = 420f32.min(app.window.width - 48.0);
    Some(dialog(
        theme,
        body.into(),
        width,
        Message::Call(Event::Switch(false)),
    ))
}

/// The switch question's Don't show again: ticked, switching from then on
/// doesn't ask.
fn don_t_show_again(app: &App) -> Element<'_, Message> {
    let theme = &app.theme;
    let ticked = app.call.switch_ticked;
    let (accent, edge) = (theme.accent, theme.edge);
    let tick = container(if ticked {
        Element::from(app.look().glyph(Icon::Check, 14, theme.on_accent))
    } else {
        Element::from(Space::new())
    })
    .center(18)
    .style(move |_| container::Style {
        background: ticked.then(|| accent.into()),
        border: crate::style::edge(if ticked { accent } else { edge }, 4.0),
        ..Default::default()
    });
    iced::widget::mouse_area(
        row![
            tick,
            text(backcord_iced_kit::i18n::tr("Don't show again"))
                .size(14)
                .color(theme.secondary),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .interaction(iced::mouse::Interaction::Pointer)
    .on_press(Message::Call(Event::SwitchTick))
    .by_keys_as(
        backcord_iced_kit::i18n::tr("Don't show again"),
        crate::widgets::press::Role::Switch(ticked),
        theme.text,
        true,
    )
}

/// The call's layers over the window: the stage full screen, the
/// corner picture, the question before switching, the camera's preview
/// before it goes on. A call ringing is over the screens too, on its own
/// ([`incoming_view`]).
pub fn call_layers(app: &App) -> Vec<Element<'_, Message>> {
    let mut layers = Vec::new();
    // Over the window: a card's video playing leaves them out, which is
    // all of it.
    if let Some(theatre) = crate::call::stage::theatre_view(app) {
        // The tile over it hides it: on its way there or back too, over the
        // window as it was. Its state is kept.
        let theatre = backcord_iced_kit::widgets::hide::Hide::new(
            theatre,
            crate::call::stage::full_shown(app),
        );
        layers.push(crate::web_video::cover(theatre));
    }
    if let Some(full) = crate::call::corner::stage_full_view(app) {
        layers.push(crate::web_video::cover(full));
    }
    if let Some(corner) = crate::call::corner::corner_view(app) {
        layers.push(corner);
    }
    if let Some(switch) = switch_view(app) {
        layers.push(app.switch_popup(switch));
    }
    if let Some(preview) = crate::call::camera_preview::view(app) {
        layers.push(app.camera_preview_popup(preview));
    }
    layers
}

/// A round ring of `color`, `width` px, under its child, its opacity
/// pulsing between 0.05 and 0.85 once a second (`0.45 + 0.4 × sin`), drawn
/// anew in each of the screen's frames while it shows: a call ringing. It stands
/// still at its brightest while moving pictures do.
pub struct Pulse {
    color: Color,
    width: f32,
    plays: bool,
}

impl Pulse {
    pub fn new<'a>(
        child: impl Into<Element<'a, Message>>,
        color: Color,
        width: f32,
        plays: bool,
    ) -> Wrap<'a, Self, Message> {
        Wrap::new(
            child,
            Self {
                color,
                width,
                plays,
            },
        )
    }
}

/// The ring's opacity while it stands still: its pulse's brightest.
const STILL: f32 = 0.85;

/// The time of the frame being drawn, while it pulses, and what has the ring
/// painted without the rest of the window.
#[derive(Default)]
pub struct PulseState {
    now: Option<std::time::Instant>,
    key: parts::Key,
}

/// How far into its second's pulse a ring is at `now`: by the window's one
/// clock, so one made again as the view around it changes goes on.
fn pulsed(now: std::time::Instant) -> Duration {
    Duration::from_nanos(crate::video::loop_time(now).subsec_nanos().into())
}

/// The ring's opacity `elapsed` into its pulse.
pub fn pulse_opacity(elapsed: Duration) -> f32 {
    let degrees = elapsed.as_secs_f32() * 1000.0 * 0.36;
    0.45 + 0.4 * degrees.to_radians().sin()
}

impl Hooks<Message> for Pulse {
    type State = PulseState;

    fn update(
        &mut self,
        state: &mut PulseState,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, Message>,
        child: &mut Inner<'_, '_, Message>,
    ) {
        if !self.plays {
            state.now = None;
        } else if let iced::Event::Window(window::Event::RedrawRequested(now)) = event
            && at.bounds.intersects(&at.viewport)
        {
            state.now = Some(*now);
            let next = crate::video::next_unspared_frame(*now);
            parts::asks(&state.key, shell, *now, next);
        }
        child.update(shell);
    }

    fn draw(
        &self,
        state: &PulseState,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let opacity = if self.plays {
            pulse_opacity(state.now.map_or(Duration::ZERO, pulsed))
        } else {
            STILL
        };
        let (color, width, bounds) = (self.color, self.width, at.bounds);
        let ring = move |opacity: f32| {
            let quad = renderer::Quad {
                bounds,
                border: Border {
                    color: Color {
                        a: color.a * opacity,
                        ..color
                    },
                    width,
                    radius: (bounds.width.min(bounds.height) / 2.0).into(),
                },
                ..Default::default()
            };
            vec![Shape::Quad(quad, Color::TRANSPARENT.into())]
        };
        parts::draw(&state.key, renderer, ring(opacity), || {
            Rc::new(move |now| parts::Painted {
                shapes: ring(pulse_opacity(pulsed(now))),
                due: parts::due(now, crate::video::next_unspared_frame(now)),
            })
        });
        child(renderer);
    }
}

#[cfg(test)]
mod tests {
    /// The ring of a call that rings pulses with nothing else of the window
    /// drawn, and stands still where moving pictures do.
    #[test]
    fn a_ringing_calls_ring_pulses_with_no_whole_frame() {
        crate::tests::install_fonts();
        use super::{Color, Pulse, Space};
        use crate::widgets::parts::rehearsal::Rehearsal;

        let mut window = Rehearsal::default();
        let mut drawn = |plays| {
            let face = Space::new().width(80).height(80);
            let ring = Pulse::new(face, Color::WHITE, 3.0, plays);
            let played = window.draws(ring, iced::Size::new(100.0, 100.0), None);
            assert_eq!(played.whole, iced::window::RedrawRequest::Wait);
            played.parts.map(|due| {
                let after = due + std::time::Duration::from_millis(100);
                window.frame(after).expect("no whole frame")
            })
        };
        let (_, next) = drawn(true).expect("it pulses");
        assert!(next.is_some(), "it goes on");
        assert!(drawn(false).is_none(), "it stands still");
    }

    /// Battery mode slows what only decorates, not a ringing call's pulse.
    #[test]
    fn battery_mode_leaves_the_ring_every_frame() {
        crate::tests::install_fonts();
        use super::{Color, Pulse, Space};
        use crate::widgets::{parts::rehearsal::Rehearsal, set_sparing, spared};

        set_sparing(true);
        let mut window = Rehearsal::default();
        let ring = Pulse::new(Space::new().width(80).height(80), Color::WHITE, 3.0, true);
        let played = window.draws(ring, iced::Size::new(100.0, 100.0), None);
        let slowed = spared(std::time::Duration::ZERO);
        let due = played.parts.expect("it pulses");
        assert!(due < played.now + slowed, "its first frame");
        let (_, next) = window.frame(due).expect("no whole frame");
        assert!(next.expect("it goes on") < due + slowed, "and the next");
        let typing = crate::video::next_frame(played.now);
        assert_eq!(
            typing,
            iced::window::RedrawRequest::At(played.now + slowed),
            "what decorates waits"
        );
        set_sparing(false);
    }

    /// Everyone's face shows where they fit; else the last place counts the
    /// others, and a row too narrow for any only counts them.
    #[test]
    fn faces_that_dont_fit_are_counted() {
        use super::faces_fit;
        assert_eq!(faces_fit(0, 600.0), 0);
        assert_eq!(faces_fit(4, 4.0 * 68.0 - 12.0), 4);
        assert_eq!(faces_fit(5, 4.0 * 68.0 - 12.0), 3);
        assert_eq!(faces_fit(40, 4000.0), 7);
        assert_eq!(faces_fit(8, 4000.0), 8);
        assert_eq!(faces_fit(3, 20.0), 0);
        assert_eq!(faces_fit(1, -5.0), 1);
    }

    #[test]
    fn the_ring_pulses_once_a_second() {
        use std::time::Duration;
        let at = |ms| super::pulse_opacity(Duration::from_millis(ms));
        assert!((at(0) - 0.45).abs() < 0.001);
        assert!((at(250) - 0.85).abs() < 0.001);
        assert!((at(750) - 0.05).abs() < 0.001);
        assert!((at(1000) - 0.45).abs() < 0.001);
    }
}
