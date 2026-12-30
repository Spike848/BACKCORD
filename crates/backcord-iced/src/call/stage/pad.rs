//! Drawing over this account's own stream on the stage: a press and a drag
//! make a stroke ([`backcord_core::ink`]), told as the hand goes. The stream's
//! worker draws it into the picture, which comes back a moment later; until
//! then what was just drawn shows here.

use std::{
    cell::RefCell,
    collections::VecDeque,
    rc::Rc,
    time::{Duration, Instant},
};

use backcord_core::{
    ink::{self, Spot, Stroke, Tool},
    on_air::View,
};
use iced::{
    Border, Color, Element, Event, Length, Point, Rectangle, Size, Theme,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, renderer,
        widget::{Tree, tree},
    },
};

use super::aim::shown;
use crate::{style::hex, widgets::Renderer};

/// How often a stroke says how far it went, at most: a frame of the stream.
const TOLD_EVERY: Duration = Duration::from_millis(16);
/// How long what was drawn shows here, until the picture has it.
const SHOWS: Duration = Duration::from_millis(500);

/// How long a hand may rest before its stroke is told as a message again:
/// what's drawn fades a while after (`on_air::INK_LASTS`), which the window
/// looks at then.
const RESTS: Duration = Duration::from_secs(1);

/// What tells the stream how the stroke under way goes on; whether it took it.
pub type Tells = Box<dyn Fn(Vec<Spot>) -> bool>;

/// The stroke under way told straight to the stream's worker, with no message
/// and so no view built for each piece of it. The window opens it once it
/// knows of the stroke, and takes back what went by here ([`Straight::shut`])
/// before it does anything else to the sheet.
#[derive(Clone, Default)]
pub struct Straight(Rc<RefCell<Went>>);

#[derive(Default)]
struct Went {
    tells: Option<Tells>,
    spots: Vec<Spot>,
    /// When it last went on.
    at: Option<Instant>,
}

impl Straight {
    /// The stroke goes on by here from now on, if there's something to tell.
    pub fn open(&self, tells: Option<Tells>) {
        *self.0.borrow_mut() = Went {
            tells,
            spots: Vec::new(),
            at: Some(Instant::now()),
        };
    }

    /// It goes on by messages from now on: where it went by here, and when
    /// it last did; none if it didn't.
    pub fn shut(&self) -> Option<(Vec<Spot>, Instant)> {
        let went = std::mem::take(&mut *self.0.borrow_mut());
        went.at
            .filter(|_| !went.spots.is_empty())
            .map(|at| (went.spots, at))
    }

    /// Another stroke begins, which the window hasn't heard of yet: none of
    /// it goes by here.
    fn ends(&self) {
        self.0.borrow_mut().tells = None;
    }

    /// Tells of `spots`; whether they went by here.
    pub(crate) fn goes(&self, spots: &[Spot]) -> bool {
        let went = &mut *self.0.borrow_mut();
        let rested = went.at.is_none_or(|at| at.elapsed() >= RESTS);
        let Some(tells) = went.tells.as_ref().filter(|_| !rested) else {
            return false;
        };
        if !tells(spots.to_vec()) {
            return false;
        }
        went.spots.extend_from_slice(spots);
        went.at = Some(Instant::now());
        true
    }
}

/// What the next stroke is drawn with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pen {
    pub tool: Tool,
    pub colour: u32,
    /// In thousandths of the picture's height.
    pub width: u16,
}

pub struct Pad<'a, M> {
    pen: Pen,
    /// The part of the source the picture has (Zoom for viewers).
    view: View,
    /// The picture's size, which shows whole in the tile.
    picture: (u32, u32),
    /// The wheel does nothing here: this window's own zoom would move the
    /// picture from under the pen.
    holds_wheel: bool,
    on_begin: Box<dyn Fn(Stroke) -> M + 'a>,
    on_more: Box<dyn Fn(Vec<Spot>) -> M + 'a>,
    straight: Straight,
}

impl<'a, M> Pad<'a, M> {
    /// `on_begin` takes a stroke as it begins, or whole where it goes from
    /// its first place to its last; `on_more` how it goes on.
    pub fn new(
        pen: Pen,
        view: Option<View>,
        picture: (u32, u32),
        on_begin: impl Fn(Stroke) -> M + 'a,
        on_more: impl Fn(Vec<Spot>) -> M + 'a,
    ) -> Self {
        Self {
            pen,
            view: view.unwrap_or(View::WHOLE),
            picture,
            holds_wheel: view.is_none(),
            on_begin: Box::new(on_begin),
            on_more: Box::new(on_more),
            straight: Straight::default(),
        }
    }

    /// Has a stroke go on by `straight` while it's open, not by `on_more`.
    pub fn straight(mut self, straight: &Straight) -> Self {
        self.straight = straight.clone();
        self
    }

    /// The place in the source under `at`, in a picture shown in `place`.
    fn spot(&self, at: Point, place: Rectangle) -> Spot {
        let along = |at: f32, start: f32, length: f32, middle: f32| {
            let part = ((at - start) / length).clamp(0.0, 1.0);
            middle + (part - 0.5) / self.view.zoom
        };
        ink::spot(
            along(at.x, place.x, place.width, self.view.x),
            along(at.y, place.y, place.height, self.view.y),
        )
    }
}

/// A stroke, or a piece of one, drawn here a while.
struct Piece {
    stroke: Stroke,
    at: Instant,
}

#[derive(Default)]
struct State {
    /// The stroke under way: what it's drawn with, where it is, and where it
    /// began.
    drawing: Option<(Pen, Spot, Spot)>,
    /// Where it went since it was last told.
    owed: Vec<Spot>,
    told: Option<Instant>,
    lately: VecDeque<Piece>,
}

impl State {
    /// Keeps a piece to show until the picture has it.
    fn show(&mut self, pen: Pen, spots: Vec<Spot>) {
        // What's erased goes as the picture comes.
        if pen.tool != Tool::Eraser {
            self.lately.push_back(Piece {
                stroke: made(pen, spots),
                at: Instant::now(),
            });
        }
    }
}

fn made(pen: Pen, spots: Vec<Spot>) -> Stroke {
    Stroke {
        tool: pen.tool,
        colour: pen.colour,
        width: pen.width,
        spots,
    }
}

impl<M> Pad<'_, M> {
    /// Ends the stroke under way where it is; whether there was one.
    fn finish(&self, state: &mut State, shell: &mut Shell<'_, M>) -> bool {
        let Some((pen, first, last)) = state.drawing.take() else {
            return false;
        };
        self.tell(state, shell, true);
        if !pen.tool.follows() && first != last {
            state.show(pen, vec![first, last]);
            shell.publish((self.on_begin)(made(pen, vec![first, last])));
        }
        shell.request_redraw();
        true
    }

    /// Says how far the stroke went once it's due, or `now`.
    fn tell(&self, state: &mut State, shell: &mut Shell<'_, M>, now: bool) {
        if state.owed.is_empty() {
            return;
        }
        if now || state.told.is_none_or(|at| at.elapsed() >= TOLD_EVERY) {
            state.told = Some(Instant::now());
            let spots = std::mem::take(&mut state.owed);
            if !self.straight.goes(&spots) {
                shell.publish((self.on_more)(spots));
            }
        } else {
            shell.request_redraw();
        }
    }
}

impl<M> Widget<M, Theme, Renderer> for Pad<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        _viewport: &Rectangle,
    ) {
        let place = shown(layout.bounds(), self.picture);
        let state = tree.state.downcast_mut::<State>();
        match event {
            Event::Mouse(mouse::Event::WheelScrolled { .. })
                if self.holds_wheel && cursor.is_over(place) =>
            {
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let Some(at) = cursor.position_over(place) else {
                    return;
                };
                let spot = self.spot(at, place);
                state.drawing = Some((self.pen, spot, spot));
                state.owed.clear();
                self.straight.ends();
                if self.pen.tool.follows() {
                    state.told = Some(Instant::now());
                    state.show(self.pen, vec![spot]);
                    shell.publish((self.on_begin)(made(self.pen, vec![spot])));
                }
                shell.capture_event();
                shell.request_redraw();
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                if cursor.is_over(place) && self.pen.tool == Tool::Eraser {
                    shell.request_redraw();
                }
                let Some((pen, _, last)) = state.drawing else {
                    return;
                };
                let next = self.spot(*position, place);
                if next == last {
                    return;
                }
                if let Some((_, _, last)) = &mut state.drawing {
                    *last = next;
                }
                if pen.tool.follows() {
                    state.show(pen, vec![last, next]);
                    state.owed.push(next);
                    self.tell(state, shell, false);
                }
                shell.request_redraw();
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if self.finish(state, shell) {
                    shell.capture_event();
                }
            }
            // Let go of over another window, the button says nothing here.
            Event::Window(iced::window::Event::Unfocused) => {
                self.finish(state, shell);
            }
            Event::Window(iced::window::Event::RedrawRequested(_)) => {
                self.tell(state, shell, false);
                while state
                    .lately
                    .front()
                    .is_some_and(|piece| piece.at.elapsed() >= SHOWS)
                {
                    state.lately.pop_front();
                }
                // The last goes too, then nothing is asked for.
                if !state.lately.is_empty() {
                    shell.request_redraw();
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        if cursor.is_over(shown(layout.bounds(), self.picture)) {
            mouse::Interaction::Crosshair
        } else {
            mouse::Interaction::None
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        let state = tree.state.downcast_ref::<State>();
        let place = shown(layout.bounds(), self.picture);
        let rubber = (self.pen.tool == Tool::Eraser)
            .then(|| cursor.position_over(place))
            .flatten();
        let shape = state
            .drawing
            .filter(|(pen, first, last)| !pen.tool.follows() && first != last)
            .map(|(pen, first, last)| made(pen, vec![first, last]));
        if state.lately.is_empty() && shape.is_none() && rubber.is_none() {
            return;
        }
        let Some(seen) = place.intersection(viewport) else {
            return;
        };
        renderer.with_layer(seen, |renderer| {
            let strokes = state.lately.iter().map(|piece| &piece.stroke);
            for stroke in strokes.chain(&shape) {
                draw_stroke(renderer, stroke, self.view, place);
            }
            if let Some(at) = rubber {
                let side = f32::from(self.pen.width) / 1000.0 * place.height * self.view.zoom;
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: Rectangle::new(
                            Point::new(at.x - side / 2.0, at.y - side / 2.0),
                            Size::new(side, side),
                        ),
                        border: Border {
                            color: Color::from_rgba(0.0, 0.0, 0.0, 0.6),
                            width: 1.5,
                            radius: (side / 2.0).into(),
                        },
                        ..Default::default()
                    },
                    Color::from_rgba(1.0, 1.0, 1.0, 0.35),
                );
            }
        });
    }
}

/// Draws `stroke` in dots close enough to make its lines, where `view` of
/// the picture shows in `place`.
fn draw_stroke(renderer: &mut Renderer, stroke: &Stroke, view: View, place: Rectangle) {
    use iced::advanced::Renderer as _;
    // The whole picture's size, of which the part shown fills the place.
    let whole = Size::new(place.width * view.zoom, place.height * view.zoom);
    let origin = Point::new(
        place.x + place.width / 2.0 - view.x * whole.width,
        place.y + place.height / 2.0 - view.y * whole.height,
    );
    let size = (whole.width.max(1.0) as u32, whole.height.max(1.0) as u32);
    let (lines, half) = ink::lines(stroke, size, 0);
    let ink = hex(stroke.colour);
    let step = (half * 0.5).max(1.0);
    for ((ax, ay), (bx, by)) in lines {
        let (dx, dy) = (bx - ax, by - ay);
        let steps = (dx.hypot(dy) / step).ceil().max(1.0) as u16;
        for at in 0..=steps {
            let part = f32::from(at) / f32::from(steps);
            let middle = Point::new(origin.x + ax + dx * part, origin.y + ay + dy * part);
            let dot = Rectangle::new(
                Point::new(middle.x - half, middle.y - half),
                Size::new(half * 2.0, half * 2.0),
            );
            if place.intersects(&dot) {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: dot,
                        border: Border::default().rounded(half),
                        ..Default::default()
                    },
                    ink,
                );
            }
        }
    }
}

impl<'a, M: 'a> From<Pad<'a, M>> for Element<'a, M, Theme, Renderer> {
    fn from(pad: Pad<'a, M>) -> Self {
        Element::new(pad)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stroke_ends_as_the_window_loses_the_pointer() {
        let told = |tool| {
            let pen = Pen {
                tool,
                colour: 0,
                width: 6,
            };
            let pad = Pad::new(
                pen,
                None,
                (200, 100),
                |stroke| stroke.spots.len(),
                |spots| spots.len() * 10,
            );
            let mut state = State {
                drawing: Some((pen, (1, 1), (9, 9))),
                owed: if tool.follows() { vec![(9, 9)] } else { vec![] },
                told: Some(Instant::now()),
                ..State::default()
            };
            let mut messages = Vec::new();
            let mut shell = Shell::new(&mut messages);
            assert!(pad.finish(&mut state, &mut shell));
            assert!(!pad.finish(&mut state, &mut shell), "once");
            assert!(state.drawing.is_none() && state.owed.is_empty());
            messages
        };
        assert_eq!(told(Tool::Pen), [10], "the rest of it");
        assert_eq!(told(Tool::Line), [2], "whole");
    }

    /// A stroke goes on by the straight way once it's open, by messages
    /// before that, after a rest, when it isn't taken, and once another
    /// stroke begins.
    #[test]
    fn a_stroke_goes_straight_on_only_while_the_window_knows_of_it() {
        let pen = Pen {
            tool: Tool::Pen,
            colour: 0,
            width: 6,
        };
        let straight = Straight::default();
        let pad = Pad::new(pen, None, (200, 100), |_| vec![], |spots| spots).straight(&straight);
        let tell = |spot: Spot| {
            let mut state = State {
                owed: vec![spot],
                ..State::default()
            };
            let mut messages: Vec<Vec<Spot>> = Vec::new();
            pad.tell(&mut state, &mut Shell::new(&mut messages), true);
            assert!(state.owed.is_empty());
            messages
        };
        assert_eq!(tell((1, 1)), [[(1, 1)]], "not open");
        let sent = Rc::new(RefCell::new(Vec::<Spot>::new()));
        let takes = |taken: bool| -> Tells {
            let sent = sent.clone();
            Box::new(move |spots| {
                sent.borrow_mut().extend(spots);
                taken
            })
        };
        straight.open(Some(takes(true)));
        assert!(tell((2, 2)).is_empty() && tell((3, 3)).is_empty());
        assert_eq!(*sent.borrow(), [(2, 2), (3, 3)]);
        // Another begins: what went is still the last one's.
        straight.ends();
        assert_eq!(tell((4, 4)), [[(4, 4)]]);
        let (went, _) = straight.shut().expect("what went");
        assert_eq!(went, [(2, 2), (3, 3)]);
        assert!(straight.shut().is_none(), "once");
        // The backend is gone, or there's none.
        straight.open(Some(takes(false)));
        assert_eq!(tell((5, 5)), [[(5, 5)]]);
        assert!(straight.shut().is_none());
        straight.open(None);
        assert_eq!(tell((6, 6)), [[(6, 6)]]);
        // It rested.
        straight.open(Some(takes(true)));
        straight.0.borrow_mut().at = Instant::now().checked_sub(RESTS);
        assert_eq!(tell((7, 7)), [[(7, 7)]]);
        assert!(!sent.borrow().contains(&(7, 7)));
    }

    #[test]
    fn a_press_is_taken_where_it_is_in_the_part_shown() {
        let pen = Pen {
            tool: Tool::Pen,
            colour: 0,
            width: 6,
        };
        let place = Rectangle::new(Point::new(10.0, 10.0), Size::new(200.0, 100.0));
        let pad = |view| Pad::new(pen, view, (200, 100), |_| (), |_| ());
        let whole = pad(None);
        assert!(whole.holds_wheel);
        assert_eq!(
            whole.spot(Point::new(110.0, 60.0), place),
            ink::spot(0.5, 0.5)
        );
        assert_eq!(whole.spot(Point::new(-50.0, 900.0), place), (0, u16::MAX));
        // Twice as near, over the picture's last quarter.
        let near = pad(Some(View {
            x: 0.75,
            y: 0.75,
            zoom: 2.0,
        }));
        assert!(!near.holds_wheel, "it's Zoom for viewers'");
        assert_eq!(
            near.spot(Point::new(10.0, 10.0), place),
            ink::spot(0.5, 0.5)
        );
        assert_eq!(
            near.spot(Point::new(210.0, 110.0), place),
            (u16::MAX, u16::MAX)
        );
    }
}
