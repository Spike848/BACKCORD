//! Bigger click areas (Settings, Accessibility): a press that lands just
//! beside a control presses it, and a finger does what the mouse does.
//!
//! [`Near`] goes round a window's content, and an open popup hears through
//! the same [`Finger`]. A press on nothing, at most [`REACH`] from a control
//! smaller than [`TARGET`], goes to that control; one on anything stays
//! where it is, and none crosses the edge of what's open over the window,
//! so the press outside that closes it still does. What a miss mustn't
//! press (what deletes, leaves or bans) says so with [`exact`], and a
//! control with a trash can on it by that (`Pic::exact`): a press beside one
//! presses nothing, not its neighbour either.
//!
//! A finger is held back until it's known what it does: lifted where it
//! went down it's a click, still for [`HOLD`] a right click, which opens
//! the menus; moved, it's a drag of what follows fingers ([`follows`]: a
//! slider, a picture being cropped), else it scrolls the list under it as a
//! touchpad does. What's dragged with the mouse alone (rows, tiles, a text's
//! selection) isn't by a finger, which scrolls.
//!
//! Nothing runs at rest: the controls are looked for as a press misses, and
//! the one timer is a finger's, while it's down.

use std::{
    cell::Cell,
    time::{Duration, Instant},
};

use iced::{
    Element, Event, Point, Rectangle, Vector,
    advanced::{
        Shell, mouse,
        widget::{Id, Operation, operation},
    },
    touch, window,
};

use super::{
    At, Hooks, Inner, Stateless, Wrap,
    press::{Role, Said},
};

/// How far from a control a press still reaches it, at most.
const REACH: f32 = 12.0;
/// A control with its reach is at most this large each way: one as large
/// already is reached only on it.
const TARGET: f32 = 44.0;
/// How long a finger is still to be a right click.
const HOLD: Duration = Duration::from_millis(500);
/// How far a finger moves before it's a drag.
const SLOP: f32 = 10.0;

/// The container that holds a screen with fields and no dimmed layer.
pub const SCREEN: &str = "focus-start";

/// Off, for fingers, or for fingers and the mouse.
static AREAS: crate::shared::Shared<u8> = crate::shared::Shared::<u8>::new(0);

thread_local! {
    /// Something took the finger going down, to follow it ([`follows`]).
    static FOLLOWED: Cell<bool> = const { Cell::new(false) };
}

/// Takes the choice kept: 0 off, 1 for fingers, 2 for the mouse too.
pub fn set_areas(kept: u8) {
    AREAS.store(kept);
}

/// Whether fingers do what the mouse does.
pub fn fingers() -> bool {
    AREAS.load() > 0
}

fn clicks() -> bool {
    AREAS.load() > 1
}

/// Said by a widget that takes a finger going down to follow its moves: it
/// has them, and the list it's in doesn't scroll.
pub fn follows() {
    FOLLOWED.set(true);
}

/// `child`, which only a press right on it presses.
pub fn exact<'a, M: 'a>(child: impl Into<Element<'a, M>>) -> Element<'a, M> {
    Wrap::new(child, Exact).into()
}

struct Exact;

/// What an operation meets just before an [`exact`] control.
struct Mark;

/// What it meets in one, on its face.
struct Face;

/// Tells `operation` that the control whose face has a picture in `bounds`
/// is an [`exact`] one.
pub(super) fn exact_face(bounds: Rectangle, operation: &mut dyn Operation) {
    operation.custom(None, bounds, &mut Face);
}

impl<M> Hooks<M> for Exact {
    type State = Stateless;

    fn reach(&mut self, _: &mut Stateless, bounds: Rectangle, operation: &mut dyn Operation) {
        operation.custom(None, bounds, &mut Mark);
    }
}

/// What's under a press: where events go on to and controls are looked for.
pub(crate) trait Under<M> {
    fn send(&mut self, event: &Event, cursor: mouse::Cursor, shell: &mut Shell<'_, M>);
    fn operate(&mut self, operation: &mut dyn Operation);
    /// The pointer's look there: none over nothing.
    fn interaction(&self, cursor: mouse::Cursor) -> mouse::Interaction;
}

impl<M> Under<M> for Inner<'_, '_, M> {
    fn send(&mut self, event: &Event, cursor: mouse::Cursor, shell: &mut Shell<'_, M>) {
        Inner::send(self, event, cursor, shell);
    }

    fn operate(&mut self, operation: &mut dyn Operation) {
        Inner::operate(self, operation);
    }

    fn interaction(&self, cursor: mouse::Cursor) -> mouse::Interaction {
        Inner::interaction(self, cursor)
    }
}

/// Round a window's content: presses that miss, and fingers.
pub struct Near;

impl Near {
    pub fn new<'a, M>(child: impl Into<Element<'a, M>>) -> Wrap<'a, Self, M> {
        Wrap::new(child, Self)
    }
}

#[derive(Default)]
pub struct NearState {
    finger: Finger,
    /// Where the button held down was taken to, for its release to go too.
    aimed: Option<Point>,
}

impl<M> Hooks<M> for Near {
    type State = NearState;

    fn update(
        &mut self,
        state: &mut NearState,
        event: &Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if state.finger.hear(event, at.cursor, shell, child, None) {
            return;
        }
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                state.aimed = at
                    .cursor
                    .position()
                    .filter(|_| clicks() && !shell.is_event_captured())
                    .and_then(|at| aim(child, at, None));
                if let Some(to) = state.aimed {
                    child.send(event, mouse::Cursor::Available(to), shell);
                    return;
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if let Some(to) = state.aimed.take() {
                    child.send(event, mouse::Cursor::Available(to), shell);
                    return;
                }
            }
            Event::Window(window::Event::Unfocused) => state.aimed = None,
            _ => {}
        }
        child.update(shell);
    }
}

// ---------------------------------------------------------------------------
// A finger

/// The finger that's down, if one is.
#[derive(Clone, Copy, Default)]
pub(crate) struct Finger {
    down: Option<Down>,
}

#[derive(Clone, Copy)]
struct Down {
    id: touch::Finger,
    from: Point,
    at: Point,
    since: Instant,
    does: Does,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Does {
    /// Not known yet; whether it was held long enough for a menu, and
    /// nothing opened one.
    Waits {
        held: bool,
    },
    /// What it went down on follows it.
    Drags,
    Scrolls,
    /// All it does: a menu opened, or another finger came.
    Done,
}

impl Finger {
    /// Whether a finger it heard going down still is.
    pub(crate) fn is_down(&self) -> bool {
        self.down.is_some()
    }

    /// Hears of an event over `under`; whether it was a finger's and is dealt
    /// with. `edge` is of what the controls looked for are in, for a popup.
    pub(crate) fn hear<M>(
        &mut self,
        event: &Event,
        cursor: mouse::Cursor,
        shell: &mut Shell<'_, M>,
        under: &mut dyn Under<M>,
        edge: Option<Rectangle>,
    ) -> bool {
        if !fingers() {
            self.down = None;
            return false;
        }
        match event {
            Event::Touch(event) => self.touched(event, cursor, shell, under, edge),
            Event::Window(window::Event::RedrawRequested(now)) => {
                if let Some(down) = &mut self.down
                    && down.does == (Does::Waits { held: false })
                {
                    let due = down.since + HOLD;
                    if *now < due {
                        shell.request_redraw_at(due);
                    } else if begin(down, shell, under) == Does::Drags {
                        // A slider's right click resets it: held, it's taken.
                        down.does = Does::Drags;
                    } else {
                        let press = mouse::Event::ButtonPressed(mouse::Button::Right);
                        down.does = if hand(under, shell, &Event::Mouse(press), down.from) {
                            Does::Done
                        } else {
                            Does::Waits { held: true }
                        };
                    }
                }
                false
            }
            Event::Window(window::Event::Unfocused) => {
                self.down = None;
                false
            }
            _ => false,
        }
    }

    fn touched<M>(
        &mut self,
        event: &touch::Event,
        cursor: mouse::Cursor,
        shell: &mut Shell<'_, M>,
        under: &mut dyn Under<M>,
        edge: Option<Rectangle>,
    ) -> bool {
        let (touch::Event::FingerPressed { id, .. }
        | touch::Event::FingerMoved { id, .. }
        | touch::Event::FingerLifted { id, .. }
        | touch::Event::FingerLost { id, .. }) = *event;
        // Down again, its lift was never told.
        if matches!(event, touch::Event::FingerPressed { .. }) {
            self.down = self.down.filter(|down| down.id != id);
        }
        let Some(mut down) = self.down.filter(|down| down.id == id) else {
            // Another beside it: neither is a click any more.
            if let Some(down) = &mut self.down {
                if matches!(down.does, Does::Waits { .. }) {
                    down.does = Does::Done;
                }
                shell.capture_event();
                return true;
            }
            let (touch::Event::FingerPressed { .. }, Some(at)) = (event, cursor.position()) else {
                return false;
            };
            let since = Instant::now();
            self.down = Some(Down {
                id,
                from: at,
                at,
                since,
                does: Does::Waits { held: false },
            });
            shell.request_redraw_at(since + HOLD);
            shell.capture_event();
            return true;
        };
        let last = down.at;
        down.at = cursor.land().position().unwrap_or(last);
        let whole = Event::Touch(*event);
        match event {
            touch::Event::FingerPressed { .. } => {}
            touch::Event::FingerMoved { .. } => match down.does {
                Does::Waits { .. } => {
                    let by = down.at - down.from;
                    if by.x.hypot(by.y) > SLOP {
                        down.does = begin(&down, shell, under);
                        if down.does == Does::Drags {
                            under.send(&whole, cursor, shell);
                        } else {
                            // The first only begins it, as a touchpad's.
                            scroll(&down, by * 0.01, shell, under);
                            scroll(&down, by, shell, under);
                        }
                    }
                }
                Does::Drags => under.send(&whole, cursor, shell),
                Does::Scrolls => {
                    let by = down.at - last;
                    // Moved by nothing would say it lifted.
                    if by != Vector::ZERO {
                        scroll(&down, by, shell, under);
                    }
                }
                Does::Done => {}
            },
            touch::Event::FingerLifted { .. } | touch::Event::FingerLost { .. } => {
                match down.does {
                    Does::Waits { .. } => {
                        if matches!(event, touch::Event::FingerLifted { .. }) {
                            let to = aim(under, down.from, edge).unwrap_or(down.from);
                            click(to, shell, under);
                        }
                    }
                    Does::Drags => under.send(&whole, cursor, shell),
                    Does::Scrolls => scroll(&down, Vector::ZERO, shell, under),
                    Does::Done => {}
                }
                self.down = None;
                shell.capture_event();
                return true;
            }
        }
        self.down = Some(down);
        shell.capture_event();
        true
    }
}

/// A finger went far enough to be a drag, or was held: of what it went down
/// on, where something there follows it, else of the list.
fn begin<M>(down: &Down, shell: &mut Shell<'_, M>, under: &mut dyn Under<M>) -> Does {
    let (id, position) = (down.id, down.from);
    let cursor = mouse::Cursor::Available(position);
    let mut said = Vec::new();
    let pressed = Event::Touch(touch::Event::FingerPressed { id, position });
    FOLLOWED.set(false);
    under.send(&pressed, cursor, &mut Shell::new(&mut said));
    if FOLLOWED.replace(false) {
        for message in said {
            shell.publish(message);
        }
        shell.request_redraw();
        return Does::Drags;
    }
    // What only presses isn't pressed: it's told the finger is gone.
    let lost = Event::Touch(touch::Event::FingerLost { id, position });
    under.send(&lost, cursor, &mut Shell::new(&mut said));
    Does::Scrolls
}

/// The list under where the finger went down moves `by` with it; by nothing
/// it's let go of, and goes on as it was going.
fn scroll<M>(down: &Down, by: Vector, shell: &mut Shell<'_, M>, under: &mut dyn Under<M>) {
    let by = by * super::smooth::pixel_scale();
    let delta = mouse::ScrollDelta::Pixels { x: by.x, y: by.y };
    let event = Event::Mouse(mouse::Event::WheelScrolled { delta });
    hand(under, shell, &event, down.from);
}

/// A click of the mouse `at` a place, which it comes to first.
fn click<M>(at: Point, shell: &mut Shell<'_, M>, under: &mut dyn Under<M>) {
    for part in [
        mouse::Event::CursorMoved { position: at },
        mouse::Event::ButtonPressed(mouse::Button::Left),
        mouse::Event::ButtonReleased(mouse::Button::Left),
    ] {
        hand(under, shell, &Event::Mouse(part), at);
    }
}

/// Hands `event` on as if it came by itself, the pointer `at` a place, and
/// says whether anything took it. Whatever it's sent from isn't taken by it:
/// a frame goes on to all that draws in it.
fn hand<M>(under: &mut dyn Under<M>, shell: &mut Shell<'_, M>, event: &Event, at: Point) -> bool {
    let mut said = Vec::new();
    let mut inner = Shell::new(&mut said);
    under.send(event, mouse::Cursor::Available(at), &mut inner);
    let took = inner.is_event_captured();
    let (layout, widgets) = (inner.is_layout_invalid(), inner.are_widgets_invalid());
    if layout {
        shell.invalidate_layout();
    }
    if widgets {
        shell.invalidate_widgets();
    }
    shell.request_redraw();
    let told = !said.is_empty();
    for message in said {
        shell.publish(message);
    }
    took || told
}

// ---------------------------------------------------------------------------
// The nearest control

/// Where a press `at` a place goes instead: onto the nearest control, when
/// there's nothing under it and one within reach, inside `edge` or that of
/// what's topmost.
fn aim<M>(under: &mut dyn Under<M>, at: Point, edge: Option<Rectangle>) -> Option<Point> {
    use mouse::Interaction;
    let shown = under.interaction(mouse::Cursor::Available(at));
    if !matches!(shown, Interaction::None | Interaction::Idle) {
        return None;
    }
    let mut look = Look::default();
    under.operate(&mut look);
    look.nearest(at, edge)
}

/// A control or a field met, where it shows in the window, and what a miss
/// nearest it does.
#[derive(Clone, Copy)]
struct Met {
    bounds: Rectangle,
    miss: Miss,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Miss {
    /// It presses it.
    Presses,
    /// It presses nothing: it may have been meant for an [`exact`] one.
    Stops,
    /// It goes to the next nearest: a field, a link.
    Passes,
}

/// Meets the controls of what's topmost, as the window's Tab finds it
/// (`app/focus.rs`): what opens over the window begins with a container of
/// its own.
#[derive(Default)]
struct Look {
    met: Vec<Met>,
    /// Something is open over the window.
    over: bool,
    /// How far what's met now is scrolled, and what shows of it.
    moved: Vector,
    clip: Option<Rectangle>,
    /// The same inside the scrollable just met.
    inside: Option<(Vector, Rectangle)>,
    exact: Option<Rectangle>,
    said: Option<Role>,
}

impl Look {
    /// The part of `bounds` that shows, in the window's place.
    fn seen(&self, bounds: Rectangle) -> Option<Rectangle> {
        let bounds = bounds - self.moved;
        match &self.clip {
            Some(clip) => bounds.intersection(clip),
            None => Some(bounds),
        }
    }

    fn nearest(&self, at: Point, edge: Option<Rectangle>) -> Option<Point> {
        if self.met.iter().any(|met| met.bounds.contains(at)) {
            return None;
        }
        // Between a dialog's own controls it's in the dialog for sure.
        let edge = edge.or_else(|| {
            let all = self.met.iter().map(|met| met.bounds);
            all.reduce(|all, one| all.union(&one)).filter(|_| self.over)
        });
        if edge.is_some_and(|edge| !edge.contains(at)) {
            return None;
        }
        let off = |at: f32, from: f32, side: f32| (from - at).max(at - from - side).max(0.0);
        let room = |side: f32| ((TARGET - side) / 2.0).clamp(0.0, REACH);
        self.met
            .iter()
            .filter(|met| met.miss != Miss::Passes)
            .filter_map(|Met { bounds, miss }| {
                let x = off(at.x, bounds.x, bounds.width);
                let y = off(at.y, bounds.y, bounds.height);
                let stops = *miss == Miss::Stops;
                // One that stops it does however large it is.
                let near = if stops {
                    x <= REACH && y <= REACH
                } else {
                    x <= room(bounds.width) && y <= room(bounds.height)
                };
                near.then_some((x.hypot(y), stops, *bounds))
            })
            // As near to both, it's not pressed.
            .min_by(|(one, stops, _), (other, stop, _)| one.total_cmp(other).then(stop.cmp(stops)))
            .filter(|(_, stops, _)| !stops)
            .map(|(_, _, bounds)| {
                // A little in from its edge.
                let onto = |at: f32, from: f32, side: f32| {
                    let inset = (side / 2.0).min(2.0);
                    at.max(from + inset).min(from + side - inset)
                };
                Point::new(
                    onto(at.x, bounds.x, bounds.width),
                    onto(at.y, bounds.y, bounds.height),
                )
            })
    }
}

impl Operation for Look {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        let around = (self.moved, self.clip);
        if let Some((moved, clip)) = self.inside.take() {
            self.moved = moved;
            self.clip = Some(clip);
        }
        operate(self);
        self.inside = None;
        (self.moved, self.clip) = around;
    }

    fn container(&mut self, id: Option<&Id>, _: Rectangle) {
        let Some(id) = id else {
            return;
        };
        let over = [
            crate::controls::DIMMED,
            crate::controls::MENU,
            crate::popover::POPUP,
        ]
        .iter()
        .any(|begins| *id == Id::new(begins));
        if over || *id == Id::new(SCREEN) {
            self.met.clear();
            self.over = over;
        }
    }

    fn scrollable(
        &mut self,
        _: Option<&Id>,
        bounds: Rectangle,
        _: Rectangle,
        translation: Vector,
        _: &mut dyn operation::Scrollable,
    ) {
        let shown = self.seen(bounds).unwrap_or_default();
        self.inside = Some((self.moved + translation, shown));
    }

    fn focusable(&mut self, _: Option<&Id>, bounds: Rectangle, _: &mut dyn operation::Focusable) {
        let said = self.said.take();
        if let Some(bounds) = self.seen(bounds) {
            let exact = self
                .exact
                .is_some_and(|exact| exact.contains(bounds.center()));
            let miss = if exact {
                Miss::Stops
            } else if said.is_some_and(|role| role != Role::Link) {
                Miss::Presses
            } else {
                Miss::Passes
            };
            self.met.push(Met { bounds, miss });
        }
    }

    fn custom(&mut self, _: Option<&Id>, bounds: Rectangle, state: &mut dyn std::any::Any) {
        if let Some(said) = state.downcast_ref::<Said>() {
            self.said = Some(said.role);
        } else if state.is::<Mark>() {
            self.exact = self.seen(bounds);
        } else if state.is::<Face>()
            && let Some(face) = self.seen(bounds)
        {
            // The innermost, met last.
            let mut met = self.met.iter_mut().rev();
            if let Some(met) = met.find(|met| met.bounds.contains(face.center())) {
                met.miss = Miss::Stops;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use iced::{
        Color, Length, Settings, Size,
        event::Status,
        widget::{Space, button, column, container, row, stack},
    };
    use iced_test::Simulator;

    use super::{super::press::key_button, *};

    #[derive(Clone, Debug, PartialEq)]
    enum Said {
        One,
        Two,
        Menu,
        Closed,
        Scrolled,
        To(u32),
    }

    fn face<'a>(said: Said) -> Element<'a, Said> {
        let face = button(Space::new().width(24).height(24))
            .padding(0)
            .on_press(said.clone());
        key_button("", Color::WHITE, 4.0, Some(said), face)
    }

    /// Two small buttons at 100 and 140 along, 100 down.
    fn two<'a>(first: Element<'a, Said>) -> Element<'a, Said> {
        container(row![first, face(Said::Two)].spacing(16))
            .padding(100)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    fn ui<'a>(content: Element<'a, Said>) -> Simulator<'a, Said> {
        crate::testing::install_fonts();
        let content = Near::new(content);
        Simulator::with_size(Settings::default(), Size::new(400.0, 400.0), content)
    }

    const LEFT: mouse::Button = mouse::Button::Left;

    /// What a click of the mouse at each place says.
    fn clicked(content: Element<'_, Said>, places: &[(f32, f32)]) -> Vec<Said> {
        let mut ui = ui(content);
        for &(x, y) in places {
            ui.point_at(Point::new(x, y));
            ui.simulate([Event::Mouse(mouse::Event::ButtonPressed(LEFT))]);
            ui.simulate([Event::Mouse(mouse::Event::ButtonReleased(LEFT))]);
        }
        ui.into_messages().collect()
    }

    fn finger(ui: &mut Simulator<'_, Said>, at: Point, event: fn(touch::Finger, Point) -> Touch) {
        ui.point_at(at);
        ui.simulate([Event::Touch(event(touch::Finger(7), at))]);
    }

    type Touch = touch::Event;

    fn down(id: touch::Finger, position: Point) -> Touch {
        touch::Event::FingerPressed { id, position }
    }

    fn moved(id: touch::Finger, position: Point) -> Touch {
        touch::Event::FingerMoved { id, position }
    }

    fn up(id: touch::Finger, position: Point) -> Touch {
        touch::Event::FingerLifted { id, position }
    }

    fn after(ui: &mut Simulator<'_, Said>, time: Duration) -> Vec<Status> {
        let then = Instant::now() + time;
        ui.simulate([Event::Window(window::Event::RedrawRequested(then))])
    }

    #[test]
    fn a_miss_presses_the_nearest_and_a_hit_its_own() {
        // On the first, on the second, left of the first, nearer the second.
        let places = [
            (112.0, 112.0),
            (152.0, 112.0),
            (92.0, 112.0),
            (134.0, 112.0),
        ];
        set_areas(0);
        assert_eq!(
            clicked(two(face(Said::One)), &places),
            [Said::One, Said::Two]
        );
        set_areas(1);
        assert_eq!(
            clicked(two(face(Said::One)), &places),
            [Said::One, Said::Two],
            "for touch alone the mouse is as it was"
        );
        set_areas(2);
        assert_eq!(
            clicked(two(face(Said::One)), &places),
            [Said::One, Said::Two, Said::One, Said::Two]
        );
        // Too far: 44 px are 10 each side of 24.
        assert!(clicked(two(face(Said::One)), &[(88.0, 112.0), (112.0, 136.0)]).is_empty());
    }

    #[test]
    fn what_destroys_is_pressed_only_on_it() {
        set_areas(2);
        let places = [(92.0, 112.0), (112.0, 112.0)];
        assert_eq!(clicked(two(exact(face(Said::One))), &places), [Said::One]);
    }

    #[test]
    fn a_miss_nearest_what_destroys_presses_no_neighbour() {
        set_areas(2);
        // Between the two: nearer the first, as near to both, nearer the
        // second.
        let places = [(130.0, 112.0), (132.0, 112.0), (134.0, 112.0)];
        assert_eq!(clicked(two(exact(face(Said::One))), &places), [Said::Two]);
        assert_eq!(
            clicked(two(face(Said::One)), &places[..1]),
            [Said::One],
            "one that destroys nothing takes it"
        );
    }

    #[test]
    fn a_trash_can_makes_its_button_exact() {
        set_areas(2);
        let can = iced::advanced::image::Handle::from_rgba(1, 1, vec![255; 4]);
        let can = super::super::Pic::square(can, 24.0).exact();
        let face = button(can).padding(0).on_press(Said::One);
        let face = key_button("", Color::WHITE, 4.0, Some(Said::One), face);
        let places = [(92.0, 112.0), (130.0, 112.0), (112.0, 112.0)];
        assert_eq!(clicked(two(face), &places), [Said::One]);
    }

    /// Nothing under a finger.
    struct Nothing;

    impl Under<Said> for Nothing {
        fn send(&mut self, _: &Event, _: mouse::Cursor, _: &mut Shell<'_, Said>) {}
        fn operate(&mut self, _: &mut dyn Operation) {}
        fn interaction(&self, _: mouse::Cursor) -> mouse::Interaction {
            mouse::Interaction::None
        }
    }

    #[test]
    fn a_popup_closed_under_a_finger_forgets_it() {
        use super::super::ghost::Popout;
        use crate::popover::{Popover, Side};
        use iced::advanced::widget::Tree;

        set_areas(1);
        let view = |open: bool| -> Element<'static, Said> {
            let popup = open.then(|| Space::new().width(20).height(20).into());
            Popover::new(Space::new().width(20).height(20), popup, Side::Below).into()
        };
        let mut tree = Tree::new(view(true));
        let at = Point::new(5.0, 40.0);
        let mut finger = Finger::default();
        let mut said = Vec::new();
        let went = Event::Touch(down(touch::Finger(7), at));
        let cursor = mouse::Cursor::Available(at);
        let mut shell = Shell::new(&mut said);
        assert!(finger.hear(&went, cursor, &mut shell, &mut Nothing, None));
        let held = |tree: &Tree| tree.state.downcast_ref::<Popout>().finger.get().is_down();
        tree.state.downcast_ref::<Popout>().finger.set(finger);
        tree.diff(view(true));
        assert!(held(&tree), "open, it's still its finger");
        tree.diff(view(false));
        tree.diff(view(true));
        assert!(!held(&tree), "opened again, it hears the next");
    }

    #[test]
    fn a_slider_held_is_taken_and_not_reset() {
        set_areas(1);
        let theme = crate::theme::Theme::new("test", true);
        let slider = crate::controls::slider("Volume", 0, 100, Said::To).resets(5);
        // At the window's foot, where its track is the last 18 px: a finger
        // beside it would be a tap on it as it lifts, and two of those a
        // double click, which does reset it.
        let foot = container(slider.view(&theme)).width(300).align_bottom(400);
        let mut ui = ui(foot.into());
        let at = Point::new(210.0, 391.0);
        finger(&mut ui, at, down);
        after(&mut ui, HOLD * 2);
        let to = Point::new(150.0, 391.0);
        finger(&mut ui, to, moved);
        after(&mut ui, Duration::ZERO);
        finger(&mut ui, to, up);
        let said: Vec<_> = ui.into_messages().collect();
        assert_eq!(said, [Said::To(70), Said::To(50)], "there, then along");
    }

    #[test]
    fn a_press_outside_what_is_open_closes_it() {
        set_areas(2);
        let open = || -> Element<'static, Said> {
            stack![
                two(face(Said::One)),
                crate::controls::outside(Said::Closed, false),
                crate::controls::placed(face(Said::Two), 200.0, 200.0),
            ]
            .into()
        };
        // Beside a button under it, and beside its own one, past its edge.
        assert_eq!(clicked(open(), &[(92.0, 112.0)]), [Said::Closed]);
        assert_eq!(clicked(open(), &[(192.0, 212.0)]), [Said::Closed]);
        assert_eq!(clicked(open(), &[(212.0, 212.0)]), [Said::Two]);
    }

    #[test]
    fn a_finger_clicks_once_as_it_lifts() {
        for areas in [1, 2] {
            set_areas(areas);
            // On it, and beside it.
            for x in [112.0, 92.0] {
                let mut ui = ui(two(face(Said::One)));
                finger(&mut ui, Point::new(x, 112.0), down);
                finger(&mut ui, Point::new(x + 2.0, 113.0), moved);
                finger(&mut ui, Point::new(x + 2.0, 113.0), up);
                let said: Vec<_> = ui.into_messages().collect();
                assert_eq!(said, [Said::One], "{areas} {x}");
            }
        }
    }

    #[test]
    fn a_finger_held_opens_the_menu_once() {
        set_areas(1);
        let content: Element<'_, Said> =
            super::super::RightPress::new(two(face(Said::One)), |_| Said::Menu).into();
        let mut ui = ui(content);
        let at = Point::new(112.0, 112.0);
        finger(&mut ui, at, down);
        after(&mut ui, Duration::ZERO);
        let frame = after(&mut ui, HOLD * 2);
        assert_eq!(frame, [Status::Ignored], "the frame goes on to the rest");
        after(&mut ui, HOLD * 3);
        finger(&mut ui, at, up);
        assert_eq!(ui.into_messages().collect::<Vec<_>>(), [Said::Menu]);
    }

    #[test]
    fn a_finger_that_moves_scrolls_from_a_button_too() {
        set_areas(1);
        let rows = column![face(Said::One), Space::new().height(3000.0)].width(Length::Fill);
        let list = super::super::scroll_view(rows)
            .on_scroll(|_| Said::Scrolled)
            .width(300)
            .height(400);
        let mut ui = ui(list.into());
        finger(&mut ui, Point::new(12.0, 20.0), down);
        for y in [5.0, -40.0, -90.0] {
            finger(&mut ui, Point::new(12.0, y), moved);
            after(&mut ui, Duration::ZERO);
        }
        finger(&mut ui, Point::new(12.0, -90.0), up);
        after(&mut ui, Duration::ZERO);
        let said: Vec<_> = ui.into_messages().collect();
        assert!(said.contains(&Said::Scrolled), "{said:?}");
        assert!(!said.contains(&Said::One), "{said:?}");
    }

    #[test]
    fn a_slider_follows_a_finger() {
        set_areas(1);
        let theme = crate::theme::Theme::new("test", true);
        let slider = crate::controls::slider("Volume", 0, 100, Said::To).view(&theme);
        let mut ui = ui(container(slider).width(300).into());
        let middle = Point::new(150.0, 0.0);
        // The track is the slider's foot, under its label.
        let mut y = 0.0;
        while y < 80.0 {
            finger(&mut ui, Point::new(middle.x, y), down);
            finger(&mut ui, Point::new(middle.x + 60.0, y), moved);
            after(&mut ui, Duration::ZERO);
            finger(&mut ui, Point::new(middle.x + 60.0, y), up);
            y += 6.0;
        }
        let said: Vec<_> = ui.into_messages().collect();
        let far = |said: &Said| matches!(said, Said::To(value) if *value > 60);
        assert!(said.iter().any(far), "{said:?}");
    }
}
