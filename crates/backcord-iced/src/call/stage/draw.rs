//! Drawing over what this account shares, while it talks: a press on this
//! account's own large tile draws, and everyone watching sees it, on any
//! client, as it's in the picture. The pen and the sheet are the
//! whiteboard's (`call/board.rs`, `pad.rs`); the worker lays the strokes over
//! the pictures (`backcord_core`'s `stream_worker/over.rs`). Nothing drawn is
//! kept but the tool, its colour and its width.

use std::{
    sync::{Arc, Weak},
    time::Instant,
};

use backcord_core::{
    application::Action,
    frames::Frames,
    ink::{Edit, Sheet, Spot, Stroke, Tool},
    on_air::{INK_LASTS, Ink},
    voice::{Command, SharePhase},
};
use backcord_iced_kit::i18n::tr;
use iced::{
    Element, Length, Padding, Task,
    widget::{container, stack},
};

use super::{BOARD_BAR, Focus, OWN_SCREEN, Straight, pad::Pad, pad::Pen};
use crate::{
    app::{App, Message},
    call::board::{self, Press},
    layout::{Voice, store},
    pictures::Icon,
};

/// The first colour, which reads on a dark screen and a light one.
const ORANGE: u32 = 0x00F0_8A24;
/// The thickest a pen gets, whatever `layout.json` says.
const THICKEST: u16 = 40;

#[derive(Clone, Debug)]
pub enum Event {
    /// Drawing starts, this account's tile large, or is over and all that
    /// was drawn goes.
    Open(bool),
    /// A stroke, whole or begun, and how it goes on.
    Begin(Stroke),
    More(Vec<Spot>),
    Press(Press),
    /// What's drawn stays until it's cleared, or fades a while after.
    Stays(bool),
}

/// What's drawn over this account's stream; as each stream starts, nothing.
#[derive(Default)]
pub struct Drawing {
    pub on: bool,
    /// The eraser is in hand, which isn't kept for the next time.
    erases: bool,
    sheet: Sheet,
    /// When it last changed.
    at: Option<Instant>,
    /// The stream it's on.
    of: Weak<Frames>,
    /// Which of the things that stream showed ([`StreamShowing::changes`]).
    ///
    /// [`StreamShowing::changes`]: backcord_core::voice::StreamShowing::changes
    source: u32,
    /// How the stroke under way goes to the stream.
    pub straight: Straight,
}

impl Drawing {
    /// Takes in what the hand drew since the window last heard of it, which
    /// the stream has.
    fn catch_up(&mut self) {
        if let Some((spots, at)) = self.straight.shut()
            && self.sheet.more(spots).is_some()
        {
            self.at = Some(at);
        }
    }

    /// All of it faded by `now`, as the worker's did.
    fn faded(&self, stays: bool, now: Instant) -> bool {
        !stays
            && self
                .at
                .is_some_and(|at| now.saturating_duration_since(at) >= INK_LASTS)
    }
}

/// This account shares something that can be drawn on: live, and shown as it
/// is. The whiteboard has its own pen.
pub fn offered(app: &App) -> bool {
    let sharing = app.client.state().voice.sharing.as_ref();
    sharing.is_some_and(|sharing| {
        let showing = sharing.showing;
        sharing.phase == SharePhase::Live && !(sharing.blurred || showing.paused || showing.board)
    })
}

/// The pen is out.
pub fn shown(app: &App) -> bool {
    app.call.drawing.on && offered(app)
}

/// The pen is out over the large tile, where it draws.
pub fn at_hand(app: &App) -> bool {
    shown(app) && app.call.focus == Some(Focus::OwnScreen)
}

/// The pen as it was last chosen.
fn pen(voice: &Voice, erases: bool) -> Pen {
    let first = board::FIRST;
    Pen {
        tool: if erases {
            Tool::Eraser
        } else {
            voice.stream_ink_tool.unwrap_or(first.tool)
        },
        colour: voice.stream_ink_colour.unwrap_or(ORANGE) & 0x00FF_FFFF,
        width: voice
            .stream_ink_width
            .unwrap_or(first.width)
            .clamp(1, THICKEST),
    }
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    let now = Instant::now();
    let stays = app.layout.voice.stream_ink_stays;
    let begins = matches!(event, Event::Open(true) | Event::Begin(_));
    let draws = matches!(event, Event::Begin(_) | Event::More(_));
    app.call.drawing.catch_up();
    let inks = match event {
        Event::Open(true) => {
            if !offered(app) {
                return Task::none();
            }
            app.client.dispatch(Action::GoToCall);
            // This window's own zoom would move the picture from under it.
            app.video.zoom_to(OWN_SCREEN, 1.0, (0.0, 0.0));
            app.call.focus = Some(Focus::OwnScreen);
            super::place_videos(app);
            // The boxes would take the pointer.
            app.call.areas.on = false;
            if app.call.drawing.on {
                return app.sync();
            }
            let sharing = app.client.state().voice.sharing.as_ref();
            app.call.drawing = Drawing {
                on: true,
                of: sharing.map_or_else(Weak::new, |sharing| Arc::downgrade(&sharing.frames)),
                source: sharing.map_or(0, |sharing| sharing.showing.changes),
                ..Drawing::default()
            };
            vec![Ink::Open, Ink::Fades(!stays)]
        }
        _ if !app.call.drawing.on => return Task::none(),
        Event::Open(false) => {
            app.call.drawing = Drawing::default();
            vec![Ink::Close]
        }
        Event::Begin(stroke) => {
            let drawing = &mut app.call.drawing;
            let mut inks = Vec::new();
            if drawing.faded(stays, now) {
                drawing.sheet = Sheet::default();
                inks.push(Ink::Draw(Edit::Show(Vec::new())));
            }
            inks.push(Ink::Draw(drawing.sheet.begin(stroke)));
            inks
        }
        Event::More(spots) => {
            let drawing = &mut app.call.drawing;
            if drawing.faded(stays, now) {
                // Held still until it faded: it goes on from there anew.
                let on = drawing.sheet.drawing();
                let last = drawing.sheet.strokes().last().filter(|_| on).cloned();
                let Some(mut last) = last else {
                    return Task::none();
                };
                let from = last.spots.last().copied();
                last.spots = from.into_iter().chain(spots).collect();
                return update(app, Event::Begin(last));
            }
            let more = drawing.sheet.more(spots);
            more.map(Ink::Draw).into_iter().collect()
        }
        Event::Press(press) => {
            let before = pen(&app.layout.voice, app.call.drawing.erases);
            let drawing = &mut app.call.drawing;
            if drawing.faded(stays, now) {
                drawing.sheet = Sheet::default();
            }
            let mut after = before;
            let edit = board::pressed(&mut after, &mut drawing.sheet, press);
            drawing.erases = after.tool == Tool::Eraser;
            keep(app, before, after);
            edit.map(Ink::Draw).into_iter().collect()
        }
        Event::Stays(stays) => {
            let drawing = &mut app.call.drawing;
            let mut inks = Vec::new();
            // What faded doesn't come back.
            if drawing.faded(!stays, now) {
                drawing.sheet = Sheet::default();
                inks.push(Ink::Draw(Edit::Show(Vec::new())));
            }
            app.layout.voice.stream_ink_stays = stays;
            store(app.client.root(), "stream_ink_stays", stays);
            inks.push(Ink::Fades(!stays));
            inks
        }
    };
    if inks.is_empty() {
        return Task::none();
    }
    app.call.drawing.at = Some(now);
    for ink in inks {
        app.client.dispatch(Action::Voice(Command::StreamInk(ink)));
    }
    if draws {
        // The rest of the stroke needs no message.
        let tells = app
            .client
            .tells_ink(|spots| Command::StreamInk(Ink::Draw(Edit::More(spots))));
        app.call.drawing.straight.open(tells);
    }
    let synced = app.sync();
    if begins {
        // Out of the composer: the keys undo here from now on.
        return Task::batch([synced, board::no_field()]);
    }
    synced
}

/// Keeps what changed of the pen for the next time, but the eraser.
fn keep(app: &mut App, before: Pen, after: Pen) {
    let root = app.client.root().to_owned();
    let voice = &mut app.layout.voice;
    if after.tool != before.tool && after.tool != Tool::Eraser {
        voice.stream_ink_tool = Some(after.tool);
        store(&root, "stream_ink_tool", after.tool);
    }
    if after.colour != before.colour {
        voice.stream_ink_colour = Some(after.colour);
        store(&root, "stream_ink_colour", after.colour);
    }
    if after.width != before.width {
        voice.stream_ink_width = Some(after.width);
        store(&root, "stream_ink_width", after.width);
    }
}

/// After the call or its large tile changed: the pen is put away, and what
/// it drew goes for everyone, with the stream it was on, as this account's
/// tile isn't the large one any more, or as the whiteboard is shared in its
/// place. Something else shared starts with nothing on it.
pub fn follow(app: &mut App) {
    if !app.call.drawing.on {
        return;
    }
    let sharing = app.client.state().voice.sharing.as_ref();
    let same = sharing
        .filter(|sharing| Weak::ptr_eq(&Arc::downgrade(&sharing.frames), &app.call.drawing.of));
    let showing = same.map(|sharing| sharing.showing);
    let large = app.call.focus == Some(Focus::OwnScreen);
    let drawing = &mut app.call.drawing;
    if showing.is_none_or(|now| now.board || !large || now.changes != drawing.source) {
        // The pad's hold on it outlives the sheet it was for.
        drawing.catch_up();
    }
    let ink = match showing {
        // Its worker went with it.
        None => {
            *drawing = Drawing::default();
            return;
        }
        Some(showing) if showing.board || !large => {
            *drawing = Drawing::default();
            Ink::Close
        }
        Some(showing) if showing.changes != drawing.source => {
            drawing.source = showing.changes;
            drawing.sheet = Sheet::default();
            drawing.at = None;
            // The worker let go of the rest; this is for what was drawn
            // before this window heard of it.
            Ink::Draw(Edit::Show(Vec::new()))
        }
        Some(_) => return,
    };
    app.client.dispatch(Action::Voice(Command::StreamInk(ink)));
}

/// The large tile's picture with the pen over it, and its tools unless the
/// call's controls are `away`.
pub(super) fn over<'a>(
    app: &'a App,
    framed: Element<'a, Message>,
    width: f32,
    away: bool,
) -> Element<'a, Message> {
    let voice = &app.layout.voice;
    let drawing = &app.call.drawing;
    let told = |event| Message::Call(crate::call::Event::Draw(event));
    let sharing = app.client.state().voice.sharing.as_ref();
    let mut layers = stack![framed];
    if !app.video.zoomed(OWN_SCREEN)
        && let Some((_, picture)) = app.video.frame(OWN_SCREEN)
    {
        layers = layers.push(
            Pad::new(
                board::held(pen(voice, drawing.erases)),
                sharing.and_then(|sharing| sharing.showing.view),
                picture,
                move |stroke| told(Event::Begin(stroke)),
                move |spots| told(Event::More(spots)),
            )
            .straight(&drawing.straight),
        );
    }
    if away {
        return layers.into();
    }
    let look = app.look();
    let stays = voice.stream_ink_stays;
    let pen = pen(voice, drawing.erases);
    let mut buttons = board::tools(look, pen, &drawing.sheet, |press| told(Event::Press(press)));
    let fades = tr("What you draw fades after 5 seconds");
    let stay = Some(told(Event::Stays(!stays)));
    buttons.push(board::icon(look, Icon::Clock, fades, !stays, stay));
    let done = Some(told(Event::Open(false)));
    buttons.push(board::icon(look, Icon::X, tr("Stop drawing"), false, done));
    let bar = container(board::glass(buttons, (width - 32.0).max(80.0)))
        .center_x(Length::Fill)
        .padding(Padding {
            top: BOARD_BAR,
            ..Padding::from([0, 16])
        });
    layers.push(bar).into()
}
