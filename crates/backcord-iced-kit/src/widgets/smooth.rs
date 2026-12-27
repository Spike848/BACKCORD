//! Every list that scrolls: iced's scrollable with BACKCORD's own wheel and
//! touchpad motion ([`scroll_view`], [`flick`]).
//!
//! iced's scrollable moves by each wheel event's whole distance at once.
//! Here a `Smooth` around it takes the wheel's events that nothing inside
//! it took and moves it on the window's frames instead, by
//! [`flick::Flick`]; a `Claim` round what it holds marks those events,
//! after what's inside had them, in place of the scrollable's own handling.
//!
//! No list shows a scroll bar (the user's choice): iced's is left without
//! width ([`no_bar`]).

use std::{
    cell::Cell,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::Instant,
};

use iced::{
    Element, Length, Point, Rectangle, Size, Task, Vector,
    advanced::{
        Shell, layout, mouse,
        widget::{Id, Operation, operation},
    },
    widget::scrollable::{self, AbsoluteOffset, Scrollable, Viewport},
    window,
};

use crate::frames;

use super::{
    At, Hooks, Inner, Wrap,
    motion::{frame_time, moment, next_frame},
};

pub mod flick;

use flick::{Flick, Phase, Room, Rooms};

thread_local! {
    /// Set by a `Claim` as a wheel event goes through what a scrollable
    /// holds untaken, for the `Smooth` round the scrollable to take.
    static CLAIMED: Cell<bool> = const { Cell::new(false) };
    /// Set by a `Smooth` as it draws its scrollable, for the `Claim` in
    /// it: the corner of the part shown, and what iced's rounding took off
    /// where the list is ([`SmoothState::part`]).
    static DRAWN: Cell<Option<(Point, Vector)>> = const { Cell::new(None) };
}

/// The window's pixels to each of the view's, for a touchpad's moves:
/// iced hands them on in the window's pixels.
static PIXEL_SCALE: crate::shared::Shared<u32> = crate::shared::Shared::<u32>::new(0x3f80_0000);

/// Says how many of the window's pixels make one of the view's (the
/// display's scale times the zoom).
pub fn set_pixel_scale(scale: f32) {
    if scale.is_finite() && scale > 0.0 {
        PIXEL_SCALE.store(scale.to_bits());
    }
}

pub(super) fn pixel_scale() -> f32 {
    f32::from_bits(PIXEL_SCALE.load())
}

/// How far what a list holds is drawn from where iced's scrollable puts it,
/// `moved` whole pixels of the view along, for the list to be on a whole
/// pixel of the window: the one nearest to where it is, `part` further.
///
/// iced rounds a list's place to the view's pixels. At 125% or 150% those
/// aren't the window's: each step was a part of a pixel more or less than
/// the last, each row rounded it its own way, and every text was prepared
/// again.
fn onto_pixels(moved: f32, part: f32, scale: f32) -> f32 {
    if (scale - 1.0).abs() < 0.001 {
        return 0.0;
    }
    moved - ((moved + part) * scale).round() / scale
}

/// A list that scrolls: iced's scrollable, whose wheel moves it over a
/// moment, faster spun fast, and whose touchpad follows the fingers and
/// flings as they lift, with no bar. It scrolls down unless it's said to scroll
/// [`across`](ScrollView::across).
pub fn scroll_view<'a, M: 'a>(content: impl Into<Element<'a, M>>) -> ScrollView<'a, M> {
    ScrollView {
        inner: iced::widget::scrollable(Wrap::new(content, Claim))
            .direction(scrollable::Direction::Vertical(no_bar())),
        smooth: Smooth {
            across: false,
            anchored: false,
            held: None,
            id: None,
        },
    }
}

/// A [`scroll_view`] held to its foot ([`ScrollView::anchor_bottom`]),
/// and what it holds, while shorter than the list, laid out at its foot,
/// as a chat's newest message sits over its composer. Worked out as the
/// list is laid out, at the height it's laid out at, so a list that grows
/// while what it holds fits (its composer shrinking, its window growing)
/// never leaves a gap under it. `floor` is told that height.
pub fn held_scroll_view<'a, M: 'a>(
    content: impl Into<Element<'a, M>>,
    floor: &Floor,
) -> ScrollView<'a, M> {
    let mut view = scroll_view(Wrap::new(
        content,
        Hold {
            floor: floor.clone(),
        },
    ));
    view.smooth.held = Some(floor.clone());
    view.anchor_bottom()
}

/// The height a [`ScrollView::held_down`] list was last laid out at: what
/// it holds is at least that tall, at its foot. Shared with its owner, who
/// learns the list's height from it even while the list fits and says
/// nothing (iced's scrollable reports no viewport while what it holds
/// fits in it).
#[derive(Clone, Default, Debug)]
pub struct Floor(Arc<AtomicU32>);

impl Floor {
    /// The height last laid out at; 0 before the first layout.
    pub fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }

    fn set(&self, height: f32) {
        self.0.store(height.to_bits(), Ordering::Relaxed);
    }
}

/// iced's own bar, without width: nothing of it shows or takes the
/// pointer.
pub fn no_bar() -> scrollable::Scrollbar {
    scrollable::Scrollbar::new().width(0).scroller_width(0)
}

/// A [`scroll_view`] being built.
pub struct ScrollView<'a, M> {
    inner: Scrollable<'a, M>,
    smooth: Smooth,
}

impl<'a, M> ScrollView<'a, M> {
    pub fn id(mut self, id: impl Into<Id>) -> Self {
        let id = id.into();
        self.smooth.id = Some(id.clone());
        self.inner = self.inner.id(id);
        self
    }

    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.inner = self.inner.width(width);
        self
    }

    pub fn height(mut self, height: impl Into<Length>) -> Self {
        self.inner = self.inner.height(height);
        self
    }

    pub fn on_scroll(mut self, on: impl Fn(Viewport) -> M + 'a) -> Self {
        self.inner = self.inner.on_scroll(on);
        self
    }

    /// Scrolls across, not down.
    pub fn across(mut self) -> Self {
        self.smooth.across = true;
        self.inner = self
            .inner
            .direction(scrollable::Direction::Horizontal(no_bar()));
        self
    }

    /// Held to its foot: what it holds grows upwards, and its offset counts
    /// from the end.
    pub fn anchor_bottom(mut self) -> Self {
        self.smooth.anchored = true;
        self.inner = self.inner.anchor_bottom();
        self
    }
}

impl<'a, M: 'a> From<ScrollView<'a, M>> for Element<'a, M> {
    fn from(view: ScrollView<'a, M>) -> Self {
        Wrap::new(view.inner, view.smooth).into()
    }
}

/// Round a scrollable: its motion.
struct Smooth {
    /// Scrolls across; else down.
    across: bool,
    /// Held to its foot, so iced counts its offset from there.
    anchored: bool,
    /// Held down ([`held_scroll_view`]): the [`Floor`] told the height
    /// it's laid out at, which what it holds ([`Hold`]) reads.
    held: Option<Floor>,
    /// The list's name, for [`glide_to`] to find it.
    id: Option<Id>,
}

/// Has the list named `id` scroll to `to` from its start over a wheel
/// notch's time (at once with Reduce Motion). From further than `near` off
/// it jumps to that far first, so a list that builds only the rows round its
/// view never shows a part without them.
pub fn glide_to<M: Send + 'static>(id: impl Into<Id>, to: f32, near: f32) -> Task<M> {
    iced::advanced::widget::operate(GlideTo {
        id: id.into(),
        to,
        near,
    })
    .discard()
}

/// What [`glide_to`] tells the list; it goes on the next frame.
pub(super) struct GlideTo {
    pub(super) id: Id,
    pub(super) to: f32,
    pub(super) near: f32,
}

impl Operation for GlideTo {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn custom(&mut self, id: Option<&Id>, _: Rectangle, state: &mut dyn std::any::Any) {
        if id == Some(&self.id)
            && let Some(state) = state.downcast_mut::<SmoothState>()
        {
            state.to = Some((self.to, self.near));
        }
    }
}

#[derive(Default)]
pub struct SmoothState {
    /// Where [`glide_to`] sends it, from no further than that off.
    to: Option<(f32, f32)>,
    flick: Flick,
    phases: Phases,
    shift: bool,
    /// How far past the whole pixel iced put it on the list is.
    part: Vector,
}

/// What the touchpad does, told from its events: iced hands on a wheel's
/// notches as lines and a touchpad's moves as pixels, without winit's
/// phases. On Wayland the fingers' lifting comes as a move of nothing, and
/// the next move after it is their going down again.
#[derive(Default)]
struct Phases {
    touching: bool,
}

impl Phases {
    fn next(&mut self, delta: mouse::ScrollDelta) -> Option<Phase> {
        match delta {
            mouse::ScrollDelta::Lines { .. } => {
                self.touching = false;
                Some(Phase::Moved)
            }
            mouse::ScrollDelta::Pixels { x, y } if x == 0.0 && y == 0.0 => {
                std::mem::take(&mut self.touching).then_some(Phase::Ended)
            }
            mouse::ScrollDelta::Pixels { .. } if self.touching => Some(Phase::Moved),
            mouse::ScrollDelta::Pixels { .. } => {
                self.touching = true;
                Some(Phase::Started)
            }
        }
    }
}

/// How far a wheel event moves the view, down and right positive, in the
/// view's pixels; with Shift, down becomes across.
fn view_delta(delta: mouse::ScrollDelta, shift: bool) -> Vector {
    let delta = match delta {
        mouse::ScrollDelta::Lines { x, y } => Vector::new(x, y) * -flick::WHEEL_NOTCH,
        mouse::ScrollDelta::Pixels { x, y } => Vector::new(x, y) * (-1.0 / pixel_scale()),
    };
    if shift {
        Vector::new(delta.y, delta.x)
    } else {
        delta
    }
}

impl Smooth {
    /// Runs `step` with the scrollable's room and moves it as far as
    /// `step` says; `part` is then what iced rounds off its new place.
    fn drive<M>(
        &self,
        part: &mut Vector,
        child: &mut Inner<'_, '_, M>,
        step: &mut (dyn FnMut(Rooms) -> Vector + Send),
    ) {
        let from = *part;
        let mut place = None;
        child.operate(&mut Drive {
            smooth: self,
            step: &mut |rooms| {
                let by = step(rooms);
                if by != Vector::ZERO {
                    let to = |room: Room, from: f32, by: f32| {
                        (room.offset + from + by).clamp(0.0, room.max.max(0.0))
                    };
                    place = Some(Vector::new(
                        to(rooms.x, from.x, by.x),
                        to(rooms.y, from.y, by.y),
                    ));
                }
                by
            },
            done: false,
        });
        if let Some(place) = place {
            let rooms = self.rooms(child);
            // More than rounding: it isn't where it was thought to be.
            let left = |place: f32, offset: f32| {
                let left = place - offset;
                if left.abs() < 0.51 { left } else { 0.0 }
            };
            *part = Vector::new(left(place.x, rooms.x.offset), left(place.y, rooms.y.offset));
        }
    }

    fn rooms<M>(&self, child: &mut Inner<'_, '_, M>) -> Rooms {
        let mut rooms = Rooms::default();
        child.operate(&mut Drive {
            smooth: self,
            step: &mut |found| {
                rooms = found;
                Vector::ZERO
            },
            done: false,
        });
        rooms
    }

    fn move_by<M>(&self, part: &mut Vector, child: &mut Inner<'_, '_, M>, by: Vector) {
        if by != Vector::ZERO {
            self.drive(part, child, &mut |_| by);
        }
    }

    /// Starts it on its way to `to`, from `near` off at most.
    fn glide<M>(
        &self,
        state: &mut SmoothState,
        child: &mut Inner<'_, '_, M>,
        (to, near): (f32, f32),
        now: Instant,
    ) {
        let rooms = self.rooms(child);
        let (room, part) = if self.across {
            (rooms.x, state.part.x)
        } else {
            (rooms.y, state.part.y)
        };
        let along = |by: f32| {
            if self.across {
                Vector::new(by, 0.0)
            } else {
                Vector::new(0.0, by)
            }
        };
        let left = to.clamp(0.0, room.max.max(0.0)) - room.offset - part;
        let glides = left.clamp(-near, near);
        self.move_by(&mut state.part, child, along(left - glides));
        state.flick.glide(now, along(glides));
    }

    /// A wheel event: to the list first while it moves under the
    /// fingers or the pointer stays where it scrolled, else to what it
    /// holds first, and to the list if nothing there took it.
    fn wheel<M>(
        &self,
        state: &mut SmoothState,
        phase: Phase,
        delta: mouse::ScrollDelta,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        let Some(pointer) = at.cursor.position_over(at.bounds) else {
            child.update(shell);
            return;
        };
        if shell.is_event_captured() {
            child.update(shell);
            return;
        }
        let now = moment();
        let delta = view_delta(delta, state.shift);
        let rooms = self.rooms(child);
        let take = if state.flick.intercepts(now, phase, delta, pointer, rooms) {
            true
        } else {
            CLAIMED.set(false);
            child.update(shell);
            // A touchpad's fingers going down or lifting tell every list
            // under them, whatever took the event.
            CLAIMED.replace(false) || phase != Phase::Moved
        };
        if take {
            let outcome = state.flick.wheel(now, delta, phase, pointer, rooms);
            if frames::on() {
                tracing::debug!(
                    target: frames::TARGET,
                    t = frames::micros(now),
                    phase = ?phase,
                    dy = delta.y,
                    moved = outcome.moved.y,
                    offset = rooms.y.offset,
                    "wheel"
                );
            }
            if outcome.moved != Vector::ZERO {
                // Drawn, and said, on the next frame.
                self.move_by(&mut state.part, child, outcome.moved);
                shell.request_redraw();
            }
            if outcome.taken {
                shell.capture_event();
            }
        }
        if state.flick.moving() {
            shell.request_redraw();
        }
    }
}

impl<M> Hooks<M> for Smooth {
    type State = SmoothState;

    /// Held down, the height it's laid out at goes to what it holds
    /// ([`Hold`]), which is laid out inside it right after.
    fn layout(
        &mut self,
        limits: &layout::Limits,
        child: &mut dyn FnMut(&layout::Limits) -> layout::Node,
    ) -> layout::Node {
        if let Some(held) = &self.held {
            let height = limits.max().height;
            let height = if height.is_finite() { height } else { 0.0 };
            held.set(height);
        }
        child(limits)
    }

    fn update(
        &mut self,
        state: &mut SmoothState,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        match event {
            iced::Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                // Every list hears of every event, to tell the phases.
                if let Some(phase) = state.phases.next(*delta) {
                    self.wheel(state, phase, *delta, at, shell, child);
                    return;
                }
            }
            iced::Event::Window(window::Event::RedrawRequested(at)) => {
                let now = frame_time(*at);
                if let Some((to, near)) = state.to.take() {
                    self.glide(state, child, (to, near), now);
                }
                if state.flick.moving() {
                    let flick = &mut state.flick;
                    let trace = frames::on();
                    self.drive(&mut state.part, child, &mut |rooms| {
                        let by = flick.frame(now, rooms);
                        if trace {
                            trace_step(*at, rooms, by);
                        }
                        by
                    });
                    if state.flick.moving() {
                        next_frame(shell, event);
                    }
                }
            }
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                if at.cursor.is_over(at.bounds) =>
            {
                state.flick.stop();
            }
            iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(modifiers)) => {
                state.shift = modifiers.shift();
            }
            _ => {}
        }
        child.update(shell);
    }

    /// The list, told where it's drawn ([`DRAWN`]).
    fn draw(
        &self,
        state: &SmoothState,
        renderer: &mut super::Renderer,
        at: At,
        child: &mut dyn FnMut(&mut super::Renderer),
    ) {
        DRAWN.set(
            at.bounds
                .intersection(&at.viewport)
                .map(|shown| (shown.position(), state.part)),
        );
        child(renderer);
        DRAWN.set(None);
    }

    /// One with a name can be sent somewhere ([`glide_to`]).
    fn reach(&mut self, state: &mut SmoothState, bounds: Rectangle, operation: &mut dyn Operation) {
        if let Some(id) = &self.id {
            operation.custom(Some(id), bounds, state);
        }
    }

    /// Put somewhere (`scroll_to`, `snap_to`), the list stops its motion;
    /// moved by (`scroll_by`, rows measured above what's read), it keeps on.
    fn operate(
        &mut self,
        state: &mut SmoothState,
        operation: &mut dyn Operation,
        child: &mut dyn FnMut(&mut dyn Operation),
    ) {
        let mut put = false;
        child(&mut Watched {
            inner: operation,
            put: &mut put,
            first: true,
        });
        if put {
            state.to = None;
            state.flick.stop();
            state.part = Vector::ZERO;
        }
    }
}

/// A frame's step of a list's motion, for the frame trace: when the frame
/// was asked for and how late its step is taken, where the list was, and
/// how far it moves.
fn trace_step(frame: Instant, rooms: Rooms, by: Vector) {
    tracing::debug!(
        target: frames::TARGET,
        t = frames::micros(frame),
        late_us = frame.elapsed().as_micros() as u64,
        offset = rooms.y.offset,
        step = by.y,
        across = by.x,
        "scrolled"
    );
}

/// Moves the scrollable a [`Smooth`] is round by what `step` makes of
/// its room: the first scrollable its operation meets.
struct Drive<'a> {
    smooth: &'a Smooth,
    step: &'a mut (dyn FnMut(Rooms) -> Vector + Send),
    done: bool,
}

impl Operation for Drive<'_> {
    fn traverse(&mut self, _: &mut dyn FnMut(&mut dyn Operation)) {}

    fn scrollable(
        &mut self,
        _: Option<&Id>,
        bounds: Rectangle,
        content: Rectangle,
        translation: Vector,
        state: &mut dyn operation::Scrollable,
    ) {
        if std::mem::replace(&mut self.done, true) {
            return;
        }
        let room = |on: bool, offset: f32, content: f32, shown: f32| Room {
            offset,
            max: if on { content - shown } else { 0.0 },
        };
        let rooms = Rooms {
            x: room(
                self.smooth.across,
                translation.x,
                content.width,
                bounds.width,
            ),
            y: room(
                !self.smooth.across,
                translation.y,
                content.height,
                bounds.height,
            ),
        };
        let by = (self.step)(rooms);
        if by != Vector::ZERO {
            // A list held to its foot counts its offset up from there.
            let y = if self.smooth.anchored { -by.y } else { by.y };
            state.scroll_by(AbsoluteOffset { x: by.x, y }, bounds, content);
        }
    }
}

/// An operation passed on, noting whether it put the first scrollable it
/// meets somewhere.
struct Watched<'a> {
    inner: &'a mut dyn Operation,
    put: &'a mut bool,
    first: bool,
}

impl Operation for Watched<'_> {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        self.inner.traverse(operate);
    }

    fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
        self.inner.container(id, bounds);
    }

    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        content: Rectangle,
        translation: Vector,
        state: &mut dyn operation::Scrollable,
    ) {
        if std::mem::replace(&mut self.first, false) {
            let mut state = Puts {
                inner: state,
                put: self.put,
            };
            self.inner
                .scrollable(id, bounds, content, translation, &mut state);
        } else {
            self.inner
                .scrollable(id, bounds, content, translation, state);
        }
    }

    fn focusable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        state: &mut dyn operation::Focusable,
    ) {
        self.inner.focusable(id, bounds, state);
    }

    fn text_input(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        state: &mut dyn operation::TextInput,
    ) {
        self.inner.text_input(id, bounds, state);
    }

    fn text(&mut self, id: Option<&Id>, bounds: Rectangle, text: &str) {
        self.inner.text(id, bounds, text);
    }

    fn custom(&mut self, id: Option<&Id>, bounds: Rectangle, state: &mut dyn std::any::Any) {
        self.inner.custom(id, bounds, state);
    }

    fn finish(&self) -> operation::Outcome<()> {
        self.inner.finish()
    }
}

/// A scrollable's state, noting a move to a place.
struct Puts<'a> {
    inner: &'a mut dyn operation::Scrollable,
    put: &'a mut bool,
}

impl operation::Scrollable for Puts<'_> {
    fn snap_to(&mut self, offset: operation::scrollable::RelativeOffset<Option<f32>>) {
        *self.put = true;
        self.inner.snap_to(offset);
    }

    fn scroll_to(&mut self, offset: AbsoluteOffset<Option<f32>>) {
        *self.put = true;
        self.inner.scroll_to(offset);
    }

    fn scroll_by(&mut self, offset: AbsoluteOffset, bounds: Rectangle, content: Rectangle) {
        self.inner.scroll_by(offset, bounds, content);
    }
}

/// Round what a scrollable holds: a wheel event that nothing in it took,
/// over the part shown and along a way it scrolls, is taken here, before
/// the scrollable would move by it at once, for the [`Smooth`] round it.
struct Claim;

/// What a [`held_scroll_view`] holds: laid out at least as tall as the
/// list, at the foot of that room.
struct Hold {
    floor: Floor,
}

impl<M> Hooks<M> for Hold {
    type State = super::Stateless;

    const NESTS: bool = true;

    fn layout(
        &mut self,
        limits: &layout::Limits,
        child: &mut dyn FnMut(&layout::Limits) -> layout::Node,
    ) -> layout::Node {
        let node = child(limits);
        let size = node.size();
        let height = size.height.max(self.floor.get());
        layout::Node::with_children(
            Size::new(size.width, height),
            vec![node.move_to((0.0, height - size.height))],
        )
    }
}

#[derive(Default)]
pub struct ClaimState {
    shift: bool,
}

impl<M> Hooks<M> for Claim {
    type State = ClaimState;

    /// Onto the window's pixels ([`onto_pixels`]); a list inside this one
    /// has its own.
    fn nudge(&self, at: At) -> Vector {
        let Some((shown, part)) = DRAWN.take() else {
            return Vector::ZERO;
        };
        let scale = pixel_scale();
        // iced moved the part shown by whole pixels of the view.
        let along = |now: f32, was: f32, part: f32| onto_pixels((now - was).round(), part, scale);
        Vector::new(
            along(at.viewport.x, shown.x, part.x),
            along(at.viewport.y, shown.y, part.y),
        )
    }

    fn update(
        &mut self,
        state: &mut ClaimState,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if let iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(modifiers)) = event {
            state.shift = modifiers.shift();
        }
        child.update(shell);
        let iced::Event::Mouse(mouse::Event::WheelScrolled { delta }) = event else {
            return;
        };
        if shell.is_event_captured() {
            return;
        }
        let pointer = match at.cursor {
            mouse::Cursor::Available(at) | mouse::Cursor::Levitating(at) => at,
            mouse::Cursor::Unavailable => return,
        };
        let delta = view_delta(*delta, state.shift);
        let (content, shown) = (at.bounds, at.viewport);
        let along = (delta.y != 0.0 && content.height > shown.height + 0.5)
            || (delta.x != 0.0 && content.width > shown.width + 0.5);
        if shown.contains(pointer) && along {
            CLAIMED.set(true);
            shell.capture_event();
        }
    }
}

/// A touchpad's two moves that scroll a list by `pixels` at once (the
/// first only begins the gesture, and the list holds back the next
/// 8 px), and the frame that shows it, for tests.
pub fn swipe(pixels: f32) -> [iced::Event; 3] {
    let sign = pixels.signum();
    let moved = |y| {
        iced::Event::Mouse(mouse::Event::WheelScrolled {
            delta: mouse::ScrollDelta::Pixels { x: 0.0, y },
        })
    };
    [
        moved(sign),
        moved(pixels + 8.0 * sign),
        iced::Event::Window(window::Event::RedrawRequested(Instant::now())),
    ]
}

#[cfg(test)]
mod tests {
    use crate::testing::Message;
    use std::time::Duration;

    use iced::{
        Event, Settings, Size,
        widget::{Space, column},
    };
    use iced_test::Simulator;

    use super::*;

    fn list<'a>() -> Element<'a, Message> {
        scroll_view(column![Space::new().height(4000.0)].width(Length::Fill))
            .on_scroll(Message::Scrolled)
            .width(300)
            .height(400)
            .into()
    }

    fn offsets(ui: Simulator<'_, Message>) -> Vec<f32> {
        ui.into_messages()
            .filter_map(|message| match message {
                Message::Scrolled(viewport) => Some(viewport.absolute_offset().y),
                _ => None,
            })
            .collect()
    }

    fn frame(at: Instant) -> Event {
        Event::Window(window::Event::RedrawRequested(at))
    }

    #[test]
    fn a_wheel_notch_arrives_over_several_frames() {
        let mut ui = Simulator::with_size(Settings::default(), Size::new(300.0, 400.0), list());
        ui.point_at(Point::new(150.0, 200.0));
        let start = Instant::now();
        ui.simulate([Event::Mouse(mouse::Event::WheelScrolled {
            delta: mouse::ScrollDelta::Lines { x: 0.0, y: -1.0 },
        })]);
        for millis in [16, 32, 48, 64, 96, 128, 200] {
            ui.simulate([frame(start + Duration::from_millis(millis))]);
        }
        let seen = offsets(ui);
        assert!(seen.len() >= 5, "a report each frame it moved: {seen:?}");
        assert!(seen[0] > 0.0 && seen[0] < flick::WHEEL_NOTCH, "{seen:?}");
        assert!(seen.windows(2).all(|pair| pair[1] > pair[0]), "{seen:?}");
        let last = *seen.last().expect("moved");
        assert!((last - flick::WHEEL_NOTCH).abs() < 0.01, "{seen:?}");
    }

    /// At 125% and 150% a list is drawn on whole pixels of the window, the
    /// nearest to where it is, however iced rounded its place: no step of an
    /// even scroll is more than a pixel off the others.
    #[test]
    fn a_list_is_drawn_on_the_windows_own_pixels() {
        for scale in [1.25_f32, 1.5, 1.75, 2.0] {
            let mut last = None;
            for step in 0..500_u16 {
                let place = f32::from(step) * 2.3;
                let moved = place.round();
                let drawn = (moved - onto_pixels(moved, place - moved, scale)) * scale;
                assert!((drawn - drawn.round()).abs() < 0.001, "{drawn} at {scale}");
                assert!((drawn - place * scale).abs() <= 0.501, "{drawn} at {scale}");
                if let Some(last) = last.replace(drawn) {
                    let by: f32 = drawn - last;
                    assert!((by - 2.3 * scale).abs() <= 1.001, "{by} at {scale}");
                }
            }
        }
        // At 100% iced's own rounding does.
        assert_eq!(onto_pixels(12.0, 0.4, 1.0), 0.0);
    }

    #[test]
    fn a_touchpad_moves_the_list_at_once_and_flings_once_lifted() {
        let mut ui = Simulator::with_size(Settings::default(), Size::new(300.0, 400.0), list());
        ui.point_at(Point::new(150.0, 200.0));
        ui.simulate(swipe(-100.0));
        let lifted = Instant::now();
        // The fingers stopped long ago, by the time they lift: no fling.
        ui.simulate([Event::Mouse(mouse::Event::WheelScrolled {
            delta: mouse::ScrollDelta::Pixels { x: 0.0, y: 0.0 },
        })]);
        ui.simulate([frame(lifted + Duration::from_millis(100))]);
        let seen = offsets(ui);
        assert_eq!(seen.last(), Some(&100.0), "{seen:?}");
    }

    #[test]
    fn a_held_down_list_keeps_what_it_holds_at_its_foot_at_any_height() {
        // As a window grows under a short chat: each height lays what it
        // holds out at its foot, with no report from the scrollable, which
        // says nothing while what it holds fits.
        for height in [400.0, 650.0] {
            let floor = Floor::default();
            let held: Element<'_, Message> = held_scroll_view(
                column![iced::widget::text("newest")].width(Length::Fill),
                &floor,
            )
            .width(300)
            .height(Length::Fill)
            .into();
            let mut ui = Simulator::with_size(Settings::default(), Size::new(300.0, height), held);
            let newest = ui.find("newest").expect("shown").bounds();
            assert!(
                (newest.y + newest.height - height).abs() < 1.0,
                "at the foot of {height}: {newest:?}"
            );
            assert_eq!(floor.get(), height);
        }
    }

    /// Sent far down, the list jumps to near there and goes the rest over
    /// some frames; with Reduce Motion it's there at once.
    #[test]
    fn a_list_sent_somewhere_glides_the_last_of_its_way() {
        for still in [false, true] {
            crate::widgets::motion::set_reduce_motion(still);
            let named = scroll_view(column![Space::new().height(4000.0)].width(Length::Fill))
                .id("sent")
                .on_scroll(Message::Scrolled)
                .width(300)
                .height(400);
            let mut state = SmoothState::default();
            let mut sent = GlideTo {
                id: Id::new("sent"),
                to: 2000.0,
                near: 300.0,
            };
            sent.custom(Some(&Id::new("other")), Rectangle::default(), &mut state);
            assert_eq!(state.to, None, "another list");
            sent.custom(Some(&Id::new("sent")), Rectangle::default(), &mut state);
            assert_eq!(state.to, Some((2000.0, 300.0)));
            assert_eq!(named.smooth.id, Some(Id::new("sent")));
            // The way itself, as the frames take it.
            let start = Instant::now();
            let mut flick = Flick::default();
            flick.glide(start, Vector::new(0.0, 300.0));
            let mut offset = 1700.0;
            let mut steps = 0;
            for millis in (0..400).step_by(16) {
                if !flick.moving() {
                    break;
                }
                let rooms = Rooms {
                    x: Room::default(),
                    y: Room {
                        offset,
                        max: 3600.0,
                    },
                };
                offset += flick.frame(start + Duration::from_millis(millis), rooms).y;
                steps += 1;
            }
            assert!((offset - 2000.0).abs() < 0.01, "{offset}");
            assert!(if still { steps == 1 } else { steps > 5 }, "{steps}");
        }
        crate::widgets::motion::set_reduce_motion(false);
    }

    #[test]
    fn a_list_put_somewhere_drops_its_motion() {
        let mut ui = Simulator::with_size(Settings::default(), Size::new(300.0, 400.0), list());
        ui.point_at(Point::new(150.0, 200.0));
        let start = Instant::now();
        ui.simulate([Event::Mouse(mouse::Event::WheelScrolled {
            delta: mouse::ScrollDelta::Lines { x: 0.0, y: -1.0 },
        })]);
        ui.simulate([frame(start + Duration::from_millis(16))]);
        // A press on it stops it where it is.
        ui.simulate([Event::Mouse(mouse::Event::ButtonPressed(
            mouse::Button::Left,
        ))]);
        ui.simulate([frame(start + Duration::from_millis(300))]);
        let seen = offsets(ui);
        assert_eq!(seen.len(), 1, "no move after the press: {seen:?}");
        assert!(seen[0] < flick::WHEEL_NOTCH, "{seen:?}");
    }
}
