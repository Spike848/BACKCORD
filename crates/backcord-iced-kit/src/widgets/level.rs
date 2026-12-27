//! A slider's two parts ([`crate::controls::Slider`]): the track with its
//! handle ([`Track`]) and the field its value is typed in ([`Typed`]).
//!
//! Each says where it goes as it goes, and once more when it's left there,
//! which is when what it sets is kept: a drag as the button lifts, wherever
//! the pointer is by then, the wheel and the arrows once they've been still
//! a moment, typing with Enter, as the field loses the keys, or after a
//! pause.

use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use iced::{
    Border, Color, Element, Event, Length, Rectangle, Size, Theme,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, renderer,
        widget::{Operation, Tree, tree},
    },
    keyboard::{self, key::Named},
    touch, window,
};

use super::Renderer;
use crate::field;

/// The handle's radius; its middle goes from this far in at one end to this
/// far in at the other.
const HANDLE: f32 = 7.0;
const HEIGHT: f32 = 18.0;
const RAIL: f32 = 4.0;
/// How near 100% the handle goes to it, in points and in px, whichever is
/// more: on a long range a few points are less than a hand can aim.
const NEAR_POINTS: f32 = 4.0;
const NEAR: f32 = 3.0;
/// How far a touchpad moves for a step.
const NOTCH: f32 = 30.0;
/// How long the wheel and the arrows are still before what they left is
/// kept, and how long nothing is typed.
const STILL: Duration = Duration::from_millis(300);
const TYPED_STILL: Duration = Duration::from_millis(600);

/// Where the handle's middle is for `value`, across a track `width` wide.
fn middle(value: u32, maximum: u32, width: f32) -> f32 {
    let share = value.min(maximum) as f32 / maximum.max(1) as f32;
    HANDLE + (width - 2.0 * HANDLE).max(0.0) * share
}

/// The value whose handle's middle is at `x`, by the step, 100 near it when
/// it's marked; past either end, that end.
fn value_at(x: f32, width: f32, maximum: u32, step: u32, mark: bool) -> u32 {
    if x <= HANDLE || width <= 2.0 * HANDLE {
        return 0;
    }
    if x >= width - HANDLE {
        return maximum;
    }
    let raw = (x - HANDLE) / (width - 2.0 * HANDLE) * maximum as f32;
    if mark
        && maximum >= 100
        && ((raw - 100.0).abs() <= NEAR_POINTS || (x - middle(100, maximum, width)).abs() <= NEAR)
    {
        return 100;
    }
    let step = step.max(1);
    ((raw / step as f32).round() as u32 * step).min(maximum)
}

/// `value` moved `by` steps, held to the range; one that would pass a marked
/// 100 stops there.
pub(crate) fn stepped(value: u32, by: i32, step: u32, maximum: u32, mark: bool) -> u32 {
    let to = (i64::from(value) + i64::from(by) * i64::from(step.max(1)))
        .clamp(0, i64::from(maximum)) as u32;
    if mark && (value < 100 && to > 100 || value > 100 && to < 100) {
        100
    } else {
        to
    }
}

/// The track's colours: what's filled, the rest, the handle, the mark.
pub(crate) struct Paint {
    pub fill: Color,
    pub rest: Color,
    pub handle: Color,
    pub mark: Color,
}

/// The line the handle goes along.
pub(crate) struct Track<'a, M> {
    pub value: u32,
    pub maximum: u32,
    pub step: u32,
    /// Whether 100 is marked and goes light under the handle.
    pub mark: bool,
    /// What a double click, a right click or a click with Ctrl puts back.
    pub reset: Option<u32>,
    /// Whether the wheel turns it without Ctrl.
    pub wheels: bool,
    pub on_change: Rc<dyn Fn(u32) -> M + 'a>,
    pub on_release: Option<M>,
    pub paint: Paint,
    /// It said a change the view it's in was built before.
    pub moved: bool,
}

#[derive(Default)]
struct Held {
    /// How far right of the pointer the handle's middle is, while dragged.
    drag: Option<f32>,
    last: Option<mouse::Click>,
    /// The keys it took as it was pressed.
    keys: Option<u64>,
    modifiers: keyboard::Modifiers,
    /// The part of a notch the wheel has turned.
    wheel: f32,
    /// Where the pointer took it, said at the next frame: once, however
    /// many moves came before it, as each has the view built.
    owed: Option<u32>,
    /// It moved, and nothing said it was left there yet.
    changed: bool,
    /// When that's said.
    due: Option<Instant>,
}

impl<M: Clone> Track<'_, M> {
    fn change(&mut self, state: &mut Held, value: u32, shell: &mut Shell<'_, M>) {
        if value == self.value {
            return;
        }
        shell.publish((self.on_change)(value));
        shell.request_redraw();
        self.value = value;
        self.moved = true;
        state.changed = true;
    }

    /// Says it's left where it is. The message was made with the view: one
    /// built before the last move would say where it was, so that waits for
    /// the next frame, whose view has the value now.
    fn let_go(&self, state: &mut Held, shell: &mut Shell<'_, M>) {
        if !state.changed {
            return;
        }
        if self.moved {
            state.due = Some(Instant::now());
            shell.request_redraw();
        } else {
            self.say_left(state, shell);
        }
    }

    fn say_left(&self, state: &mut Held, shell: &mut Shell<'_, M>) {
        state.due = None;
        state.changed = false;
        if let Some(message) = &self.on_release {
            shell.publish(message.clone());
        }
    }

    /// What it's left at is said once it has been still for a moment.
    fn wait(state: &mut Held, shell: &mut Shell<'_, M>) {
        if state.changed {
            let due = Instant::now() + STILL;
            state.due = Some(due);
            shell.request_redraw_at(due);
        }
    }
}

impl<M: Clone> Widget<M, Theme, Renderer> for Track<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Held>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Held::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, Length::Fill, HEIGHT)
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
        let state = tree.state.downcast_mut::<Held>();
        let bounds = layout.bounds();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. }) => {
                let Some(at) = cursor.position_over(bounds) else {
                    return;
                };
                let click = mouse::Click::new(at, mouse::Button::Left, state.last);
                state.last = Some(click);
                state.keys = Some(field::take_keys());
                state.due = None;
                state.owed = None;
                let twice = click.kind() == mouse::click::Kind::Double;
                if let Some(reset) = self.reset
                    && (twice || state.modifiers.command())
                {
                    state.drag = None;
                    self.change(state, reset, shell);
                    self.let_go(state, shell);
                } else {
                    let x = at.x - bounds.x;
                    // Taken by its handle it stays put; elsewhere on the
                    // track it comes to the pointer.
                    let off = middle(self.value, self.maximum, bounds.width) - x;
                    state.drag = Some(if off.abs() <= HANDLE {
                        off
                    } else {
                        let to = value_at(x, bounds.width, self.maximum, self.step, self.mark);
                        self.change(state, to, shell);
                        0.0
                    });
                }
                super::near::follows();
                shell.capture_event();
                shell.request_redraw();
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
                if let Some(reset) = self.reset
                    && cursor.is_over(bounds)
                {
                    state.drag = None;
                    state.owed = None;
                    self.change(state, reset, shell);
                    self.let_go(state, shell);
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerLifted { .. } | touch::Event::FingerLost { .. })
            | Event::Window(window::Event::Unfocused) => {
                if state.drag.take().is_some() {
                    if let Some(to) = state.owed.take() {
                        self.change(state, to, shell);
                    }
                    self.let_go(state, shell);
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { .. })
            | Event::Touch(touch::Event::FingerMoved { .. }) => {
                if let Some(off) = state.drag {
                    // Past what holds it the pointer floats: it's followed
                    // there too.
                    if let Some(at) = cursor.land().position() {
                        let x = at.x - bounds.x + off;
                        let to = value_at(x, bounds.width, self.maximum, self.step, self.mark);
                        if to != self.value || state.owed.is_some() {
                            state.owed = Some(to);
                            shell.request_redraw();
                        }
                    }
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                if state.drag.is_some() {
                    // What it's in stays still under a drag.
                    shell.capture_event();
                    return;
                }
                if !cursor.is_over(bounds) || !(self.wheels || state.modifiers.control()) {
                    state.wheel = 0.0;
                    return;
                }
                state.wheel += match delta {
                    mouse::ScrollDelta::Lines { y, .. } => *y,
                    mouse::ScrollDelta::Pixels { y, .. } => *y / NOTCH,
                };
                let notches = state.wheel.trunc();
                state.wheel -= notches;
                let to = stepped(
                    self.value,
                    notches as i32,
                    self.step,
                    self.maximum,
                    self.mark,
                );
                self.change(state, to, shell);
                Self::wait(state, shell);
                shell.capture_event();
            }
            Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                state.modifiers = *modifiers;
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(named),
                modifiers,
                ..
            }) if modifiers.is_empty()
                && state.keys.is_some_and(field::holds_keys)
                && !shell.is_event_captured() =>
            {
                let by = |by| stepped(self.value, by, self.step, self.maximum, self.mark);
                let to = match named {
                    Named::ArrowLeft | Named::ArrowDown => by(-1),
                    Named::ArrowRight | Named::ArrowUp => by(1),
                    Named::Home => 0,
                    Named::End => self.maximum,
                    _ => return,
                };
                self.change(state, to, shell);
                Self::wait(state, shell);
                shell.capture_event();
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                if let Some(to) = state.owed.take() {
                    self.change(state, to, shell);
                }
                if let Some(due) = state.due {
                    if *now >= due {
                        self.say_left(state, shell);
                    } else {
                        shell.request_redraw_at(due);
                    }
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        let held = tree.state.downcast_ref::<Held>().drag.is_some();
        if held || cursor.is_over(layout.bounds()) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        let bounds = layout.bounds();
        let across = bounds.center_y();
        let mut quad = |x: f32, width: f32, height: f32, radius: f32, color: Color| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x: bounds.x + x,
                        y: across - height / 2.0,
                        width,
                        height,
                    },
                    border: Border::default().rounded(radius),
                    ..Default::default()
                },
                color,
            );
        };
        let at = middle(self.value, self.maximum, bounds.width);
        // Under the handle's middle when that's at 100.
        if self.mark && self.maximum >= 100 {
            let mark = middle(100, self.maximum, bounds.width);
            quad(mark - 1.0, 2.0, 10.0, 0.0, self.paint.mark);
        }
        quad(0.0, at, RAIL, RAIL / 2.0, self.paint.fill);
        let rest = (bounds.width - at).max(0.0);
        quad(at, rest, RAIL, RAIL / 2.0, self.paint.rest);
        let side = 2.0 * HANDLE;
        quad(at - HANDLE, side, side, HANDLE, self.paint.handle);
    }
}

impl<'a, M: Clone + 'a> From<Track<'a, M>> for Element<'a, M> {
    fn from(track: Track<'a, M>) -> Self {
        Element::new(track)
    }
}

/// What the field of a [`Typed`] says to it.
#[derive(Clone, Debug)]
pub(crate) enum Typing {
    Text(String),
    Enter,
}

/// The text kept of what's typed: a number, its fraction with it while
/// it's typed, so "12,5" doesn't read as 125; the maximum for more.
fn tidy(typed: &str, maximum: u32) -> String {
    let mut kept = String::new();
    let mut parted = false;
    for letter in typed.chars() {
        if letter.is_ascii_digit() {
            kept.push(letter);
        } else if matches!(letter, ',' | '.') && !parted && !kept.is_empty() {
            parted = true;
            kept.push(letter);
        }
        if kept.len() == 7 {
            break;
        }
    }
    // A digit after the 0 there replaces it.
    while kept.len() > 1 && kept.starts_with('0') && kept.as_bytes()[1].is_ascii_digit() {
        kept.remove(0);
    }
    if read(&kept).is_some_and(|value| value > maximum) {
        return maximum.to_string();
    }
    kept
}

/// The number a tidied text is, to the nearest whole one; none while it's
/// empty.
fn read(text: &str) -> Option<u32> {
    let value: f32 = text.replace(',', ".").parse().ok()?;
    Some(value.round() as u32)
}

type Input =
    iced::widget::text_input::State<<Renderer as iced::advanced::text::Renderer>::Paragraph>;

/// Makes a number's field with a text in it.
type Build<'a> = Box<dyn Fn(&str) -> Element<'a, Typing> + 'a>;

/// The field a slider's value is typed in. What's typed stays as it's typed
/// until it's done, each number played as it's read; an empty field changes
/// nothing. The value moved by something else, as the slider beside it,
/// shows in place of what was typed. Escape puts back the value typing
/// began at.
pub(crate) struct Typed<'a, M> {
    value: u32,
    maximum: u32,
    step: u32,
    on_change: Rc<dyn Fn(u32) -> M + 'a>,
    on_typed: Box<dyn Fn(u32) -> M + 'a>,
    /// Makes the field with a text in it.
    build: Build<'a>,
    field: Element<'a, Typing>,
    /// The text `field` has.
    has: String,
}

#[derive(Default)]
struct Writing {
    /// What's typed, until it's done.
    draft: Option<String>,
    /// The number it reads as, and the value shown before the view had it.
    read: Option<u32>,
    before: u32,
    focused: bool,
    /// The value as the field took the keys.
    began: u32,
    /// Where the press that gave it the keys was, until it lifts.
    pressed: Option<iced::Point>,
    /// The value moved and isn't kept yet, and when it is.
    changed: bool,
    due: Option<Instant>,
}

impl<'a, M> Typed<'a, M> {
    pub fn new(
        value: u32,
        (maximum, step): (u32, u32),
        on_change: Rc<dyn Fn(u32) -> M + 'a>,
        on_typed: Box<dyn Fn(u32) -> M + 'a>,
        build: impl Fn(&str) -> Element<'a, Typing> + 'a,
    ) -> Self {
        let has = value.to_string();
        Self {
            value,
            maximum,
            step,
            on_change,
            on_typed,
            field: build(&has),
            build: Box::new(build),
            has,
        }
    }

    fn change(&mut self, state: &mut Writing, value: u32, shell: &mut Shell<'_, M>) {
        if value != self.value {
            state.before = self.value;
            shell.publish((self.on_change)(value));
            self.value = value;
            state.changed = true;
        }
        if state.changed {
            let due = Instant::now() + TYPED_STILL;
            state.due = Some(due);
            shell.request_redraw_at(due);
        }
    }

    /// Keeps what was typed, if it changed anything.
    fn keep(&self, state: &mut Writing, shell: &mut Shell<'_, M>) {
        state.due = None;
        if std::mem::take(&mut state.changed) {
            shell.publish((self.on_typed)(self.value));
        }
    }
}

impl<M> Widget<M, Theme, Renderer> for Typed<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Writing>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Writing::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.field)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.field));
    }

    fn size(&self) -> Size<Length> {
        self.field.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let state = tree.state.downcast_mut::<Writing>();
        if state.draft.is_some() {
            if state.read == Some(self.value) {
                state.before = self.value;
            } else if state.before != self.value {
                // Something else moved it.
                state.draft = None;
            }
        }
        let text = state
            .draft
            .clone()
            .unwrap_or_else(|| self.value.to_string());
        if text != self.has {
            self.field = (self.build)(&text);
            self.has = text;
        }
        self.field
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.field
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        let Tree {
            state, children, ..
        } = tree;
        let state = state.downcast_mut::<Writing>();
        let child = &mut children[0];
        let named = match event {
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(named),
                modifiers,
                ..
            }) if state.focused && modifiers.is_empty() && !shell.is_event_captured() => {
                Some(*named)
            }
            _ => None,
        };
        match named {
            Some(Named::Escape) => {
                let began = state.began;
                self.change(state, began, shell);
            }
            Some(Named::ArrowUp | Named::ArrowDown) => {
                let by = if named == Some(Named::ArrowUp) { 1 } else { -1 };
                let to = stepped(self.value, by, self.step, self.maximum, self.maximum > 100);
                state.draft = None;
                self.change(state, to, shell);
                shell.invalidate_layout();
                shell.capture_event();
                return;
            }
            _ => {}
        }

        let mut said = Vec::new();
        let mut local = Shell::new(&mut said);
        self.field.as_widget_mut().update(
            child, event, layout, cursor, renderer, clipboard, &mut local, viewport,
        );
        if local.is_event_captured() {
            shell.capture_event();
        }
        if local.is_layout_invalid() {
            shell.invalidate_layout();
        }
        shell.request_redraw_at(local.redraw_request());
        shell.request_input_method(local.input_method());
        for typing in said {
            match typing {
                Typing::Text(typed) => {
                    let draft = tidy(&typed, self.maximum);
                    state.read = read(&draft);
                    state.before = self.value;
                    state.draft = Some(draft);
                    if let Some(value) = state.read {
                        self.change(state, value, shell);
                    }
                    // The field has it as it was typed; laid out again, it
                    // has it tidied.
                    self.has = typed;
                    shell.invalidate_layout();
                    shell.request_redraw();
                }
                Typing::Enter => child.state.downcast_mut::<Input>().unfocus(),
            }
        }

        let focused = child.state.downcast_ref::<Input>().is_focused();
        if focused != state.focused {
            state.focused = focused;
            if focused {
                state.began = self.value;
                state.pressed = cursor.position();
            } else {
                self.keep(state, shell);
                state.draft = None;
                state.pressed = None;
                shell.invalidate_layout();
            }
            shell.request_redraw();
        }
        match event {
            // Pressed and let go where it was, the whole number is picked,
            // so what's typed replaces it.
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if let Some(pressed) = state.pressed.take()
                    && cursor
                        .position()
                        .is_some_and(|at| at.distance(pressed) < NEAR)
                {
                    child.state.downcast_mut::<Input>().select_all();
                    shell.request_redraw();
                }
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                if let Some(due) = state.due {
                    if *now >= due {
                        self.keep(state, shell);
                    } else {
                        shell.request_redraw_at(due);
                    }
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.field.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.field.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }
}

impl<'a, M: 'a> From<Typed<'a, M>> for Element<'a, M> {
    fn from(typed: Typed<'a, M>) -> Self {
        Element::new(typed)
    }
}

#[cfg(test)]
mod tests {
    use iced::{Point, Settings};
    use iced_test::Simulator;

    use super::*;
    use crate::controls::slider;

    /// As tall as a slider with its field; the track is its last 18 px.
    const WINDOW: Size = Size::new(214.0, 60.0);

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Said {
        To(u32),
        Left(u32),
        Typed(u32),
    }

    /// A person's volume at `value`, in a view of its own.
    fn volume(value: u32) -> Element<'static, Said> {
        crate::testing::install_fonts();
        slider("Volume", value, 400, Said::To)
            .on_release(Said::Left(value))
            .typed(Said::Typed)
            .resets(100)
            .wheels()
            .view(&crate::theme::Theme::new("test", true))
    }

    fn window(value: u32) -> Simulator<'static, Said> {
        Simulator::with_size(Settings::default(), WINDOW, volume(value))
    }

    /// The track's middle, down the window.
    fn track(ui: &mut Simulator<'static, Said>) -> f32 {
        let mut lowest = 0.0_f32;
        for y in 0..60 {
            ui.point_at(Point::new(100.0, y as f32));
            let taken = ui.simulate([wheel(0.0)]);
            if taken[0] == iced::event::Status::Captured {
                lowest = y as f32;
            }
        }
        lowest - HEIGHT / 2.0
    }

    fn wheel(y: f32) -> Event {
        Event::Mouse(mouse::Event::WheelScrolled {
            delta: mouse::ScrollDelta::Lines { x: 0.0, y },
        })
    }

    fn button(down: bool) -> Event {
        let left = mouse::Button::Left;
        Event::Mouse(if down {
            mouse::Event::ButtonPressed(left)
        } else {
            mouse::Event::ButtonReleased(left)
        })
    }

    fn drag(ui: &mut Simulator<'static, Said>, to: Point) {
        ui.point_at(to);
        ui.simulate([Event::Mouse(mouse::Event::CursorMoved { position: to })]);
    }

    /// A frame long after what came before.
    fn later() -> Event {
        Event::Window(window::Event::RedrawRequested(
            Instant::now() + Duration::from_secs(2),
        ))
    }

    fn said(ui: Simulator<'static, Said>) -> Vec<Said> {
        ui.into_messages().collect()
    }

    #[test]
    fn the_handle_is_under_the_pointer_all_along() {
        for width in [120.0, 214.0, 500.0] {
            assert_eq!(middle(0, 400, width), HANDLE);
            assert_eq!(middle(400, 400, width), width - HANDLE);
            for value in [0, 100, 200, 300, 400] {
                let x = middle(value, 400, width);
                assert_eq!(value_at(x, width, 400, 5, true), value, "at {width}");
            }
            assert_eq!(value_at(-50.0, width, 400, 5, true), 0);
            assert_eq!(value_at(width + 50.0, width, 400, 5, true), 400);
        }
    }

    #[test]
    fn a_hundred_is_near_lightly() {
        let mark = middle(100, 400, 214.0);
        for off in [-3.0, -1.0, 2.0, 3.0] {
            assert_eq!(value_at(mark + off, 214.0, 400, 5, true), 100, "{off}");
        }
        assert_eq!(value_at(mark + 3.5, 214.0, 400, 5, true), 105);
        assert_eq!(value_at(mark - 3.5, 214.0, 400, 5, true), 95);
        assert_eq!(value_at(mark + 2.0, 214.0, 400, 1, false), 104, "unmarked");
        assert_eq!(stepped(98, 1, 5, 400, true), 100, "the keys stop there");
        assert_eq!(stepped(100, 1, 5, 400, true), 105);
        assert_eq!(stepped(2, -1, 5, 400, true), 0);
        assert_eq!(stepped(398, 1, 5, 400, true), 400);
    }

    #[test]
    fn a_drag_goes_on_outside_and_is_said_left_once() {
        let mut ui = window(100);
        let y = track(&mut ui);
        // Taken by the handle's edge, it doesn't move.
        ui.point_at(Point::new(middle(100, 400, 214.0) + 5.0, y));
        ui.simulate([button(true)]);
        drag(&mut ui, Point::new(-300.0, 900.0));
        ui.simulate([button(false), later(), later()]);
        // The simulator keeps the first view: what's said last is made with
        // it, a frame after the button lifted.
        assert_eq!(said(ui), [Said::To(0), Said::Left(100)]);
    }

    #[test]
    fn a_drag_says_its_newest_place_once_a_frame() {
        let mut ui = window(100);
        let y = track(&mut ui);
        ui.point_at(Point::new(middle(100, 400, 214.0), y));
        ui.simulate([button(true)]);
        for value in [150, 200, 250] {
            drag(&mut ui, Point::new(middle(value, 400, 214.0), y));
        }
        ui.simulate([later(), later()]);
        for value in [300, 350] {
            drag(&mut ui, Point::new(middle(value, 400, 214.0), y));
        }
        ui.simulate([button(false)]);
        assert_eq!(said(ui), [Said::To(250), Said::To(350)]);
    }

    #[test]
    fn a_release_waits_for_the_view_with_the_last_move() {
        let mut ui = window(100);
        let y = track(&mut ui);
        ui.point_at(Point::new(middle(300, 400, 214.0), y));
        // Pressed and let go before the window is built again.
        ui.simulate([button(true), button(false)]);
        assert_eq!(said(ui), [Said::To(300)], "not the old view's value");
    }

    #[test]
    fn the_wheel_and_the_arrows_are_kept_once_still() {
        let mut ui = window(100);
        let y = track(&mut ui);
        ui.point_at(Point::new(middle(100, 400, 214.0), y));
        ui.simulate([wheel(1.0), wheel(1.0), wheel(-1.0)]);
        ui.simulate([button(true), button(false)]);
        ui.tap_key(keyboard::Key::Named(Named::ArrowRight));
        ui.tap_key(keyboard::Key::Named(Named::End));
        ui.tap_key(keyboard::Key::Named(Named::Home));
        ui.simulate([later(), later()]);
        assert_eq!(
            said(ui),
            [105, 110, 105, 110, 400, 0]
                .map(Said::To)
                .into_iter()
                .chain([Said::Left(100)])
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_double_click_or_a_right_click_puts_it_back() {
        let mut ui = window(250);
        let y = track(&mut ui);
        ui.point_at(Point::new(middle(300, 400, 214.0), y));
        ui.simulate([button(true), button(false), button(true), button(false)]);
        assert_eq!(said(ui), [Said::To(300), Said::To(100)]);
        let mut ui = window(250);
        ui.point_at(Point::new(30.0, y));
        ui.simulate([Event::Mouse(mouse::Event::ButtonPressed(
            mouse::Button::Right,
        ))]);
        assert_eq!(said(ui), [Said::To(100)]);
    }

    #[test]
    fn what_is_typed_reads_as_its_number() {
        for (typed, text, value) in [
            ("", "", None),
            ("-", "", None),
            ("-5", "5", Some(5)),
            ("007", "7", Some(7)),
            ("0", "0", Some(0)),
            ("12,", "12,", Some(12)),
            ("12,5", "12,5", Some(13)),
            ("12.4", "12.4", Some(12)),
            ("150 %", "150", Some(150)),
            ("1000", "400", Some(400)),
            ("99999999999", "400", Some(400)),
        ] {
            let kept = tidy(typed, 400);
            assert_eq!(kept, text, "{typed}");
            assert_eq!(read(&kept), value, "{typed}");
        }
    }

    /// Clicks the field, picking its number.
    fn pick(ui: &mut Simulator<'static, Said>) {
        // Its box is by the unit, at the top right.
        ui.point_at(Point::new(170.0, 10.0));
        ui.simulate([button(true), button(false)]);
    }

    #[test]
    fn typing_plays_each_number_and_keeps_the_last_once() {
        let mut ui = window(100);
        pick(&mut ui);
        ui.typewrite("250");
        ui.tap_key(keyboard::Key::Named(Named::Enter));
        ui.simulate([later()]);
        assert_eq!(
            said(ui),
            [Said::To(2), Said::To(25), Said::To(250), Said::Typed(250)]
        );
    }

    #[test]
    fn an_empty_field_changes_nothing() {
        let mut ui = window(100);
        pick(&mut ui);
        ui.tap_key(keyboard::Key::Named(Named::Backspace));
        ui.tap_key(keyboard::Key::Named(Named::Enter));
        ui.simulate([later()]);
        assert!(said(ui).is_empty());
    }

    #[test]
    fn escape_puts_back_the_value_and_a_click_away_keeps_it() {
        let mut ui = window(100);
        pick(&mut ui);
        ui.typewrite("7");
        ui.tap_key(keyboard::Key::Named(Named::Escape));
        assert_eq!(said(ui), [Said::To(7), Said::To(100), Said::Typed(100)]);
        let mut ui = window(100);
        pick(&mut ui);
        ui.typewrite("7");
        ui.point_at(Point::new(5.0, 5.0));
        ui.simulate([button(true)]);
        assert_eq!(said(ui), [Said::To(7), Said::Typed(7)]);
    }
}
