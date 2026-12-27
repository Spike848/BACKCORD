//! What the pointer does to a child: the timeline's presses ([`Watch`]),
//! a right press ([`RightPress`]), what shows under it ([`Hover`]), where a
//! button is as it's pressed ([`Spot`]), the wheel with Ctrl
//! ([`CtrlWheel`]), a double press ([`DoublePress`]), and a child that
//! keeps the pointer's moves over it from what it floats over ([`Holds`]).

use iced::{
    Element, Length, Point, Rectangle, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, renderer,
        widget::{Operation, Tree, tree},
    },
    window,
};

use super::{At, Hooks, Inner, Renderer, Stateless, Wrap};

/// Its child, and what a left press nothing in it took and the left
/// button's release say: the timeline's selection is cleared by the first
/// and ends with the second, wherever the pointer is then.
pub struct Watch<M> {
    on_blank: Option<M>,
    on_release: Option<M>,
}

impl<M: Clone> Watch<M> {
    pub fn new<'a>(
        child: impl Into<Element<'a, M>>,
        on_blank: Option<M>,
        on_release: Option<M>,
    ) -> Wrap<'a, Self, M> {
        Wrap::new(
            child,
            Self {
                on_blank,
                on_release,
            },
        )
    }
}

impl<M: Clone> Hooks<M> for Watch<M> {
    type State = Stateless;

    fn update(
        &mut self,
        _: &mut Stateless,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        child.update(shell);
        match event {
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                if !shell.is_event_captured() && at.cursor.is_over(at.bounds) =>
            {
                if let Some(message) = &self.on_blank {
                    shell.publish(message.clone());
                }
            }
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if let Some(message) = &self.on_release {
                    shell.publish(message.clone());
                }
            }
            _ => {}
        }
    }
}

/// Its child, which keeps the pointer's moves over it to itself: what it
/// floats over, drawn before it (a message's row under the hover bar that
/// reaches over it), doesn't take the pointer while it's over the child,
/// nor does what it's in say the pointer left. Lists that overlap so
/// ([`Rows`](super::Rows), iced's stack) hand events to what's drawn last
/// first.
pub struct Holds;

impl Holds {
    pub fn new<'a, M: Clone>(child: impl Into<Element<'a, M>>) -> Wrap<'a, Self, M> {
        Wrap::new(child, Self)
    }
}

impl<M: Clone> Hooks<M> for Holds {
    type State = Stateless;

    fn update(
        &mut self,
        _: &mut Stateless,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        child.update(shell);
        if let iced::Event::Mouse(mouse::Event::CursorMoved { .. }) = event
            && at.cursor.is_over(at.bounds)
        {
            shell.capture_event();
        }
    }
}

/// Its child, and a message with the point a right press on it gives, from
/// the corner of the viewport it's drawn in, for a context menu at the
/// pointer.
pub struct RightPress<'a, M> {
    on: Option<Box<dyn Fn(Point) -> M + 'a>>,
    spot: Option<&'a std::cell::Cell<Point>>,
    /// Sent with each press noted, for an app that acts on where it was.
    told: Option<M>,
    /// The press a key stands for is this window's.
    hears: bool,
}

impl<'a, M: Clone> RightPress<'a, M> {
    pub fn new(
        child: impl Into<Element<'a, M>>,
        on: impl Fn(Point) -> M + 'a,
    ) -> Wrap<'a, Self, M> {
        Wrap::new(
            child,
            Self {
                on: Some(Box::new(on)),
                spot: None,
                told: None,
                hears: true,
            },
        )
    }

    /// Around the whole window: notes where in it each press is, before
    /// what's pressed hears of it, so a button that opens a menu can open
    /// it there without a message for each move of the pointer.
    pub fn spot(
        child: impl Into<Element<'a, M>>,
        spot: &'a std::cell::Cell<Point>,
    ) -> Wrap<'a, Self, M> {
        Wrap::new(
            child,
            Self {
                on: None,
                spot: Some(spot),
                told: None,
                hears: true,
            },
        )
    }
}

impl<M: Clone> Wrap<'_, RightPress<'_, M>, M> {
    /// Sends `message` with each press noted, ahead of what the press
    /// itself sends: a press costs no message without it.
    pub fn telling(mut self, message: Option<M>) -> Self {
        self.hooks.told = message;
        self
    }

    /// Whether the press a key stands for is made in this window: of
    /// several, only in the one with the focus.
    pub fn hears(mut self, hears: bool) -> Self {
        self.hooks.hears = hears;
        self
    }
}

impl<M: Clone> Hooks<M> for RightPress<'_, M> {
    type State = Stateless;

    fn update(
        &mut self,
        _: &mut Stateless,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if let Some(spot) = self.spot
            && let iced::Event::Mouse(mouse::Event::ButtonPressed(_)) = event
            && let Some(position) = at.cursor.position()
        {
            spot.set(position);
            if let Some(told) = &self.told {
                shell.publish(told.clone());
            }
        }
        child.update(shell);
        // The press a key stands for, on the control with the keys: the Menu
        // key's right one, or a link's.
        if let Some(spot) = self.spot
            && self.hears
            && let iced::Event::Window(window::Event::RedrawRequested(_)) = event
            && let Some((asked, button)) = super::press::press_asked()
        {
            spot.set(asked);
            super::press::by_key(|| {
                if button == mouse::Button::Left {
                    super::press::click_at(asked, shell, child);
                } else {
                    let press = iced::Event::Mouse(mouse::Event::ButtonPressed(button));
                    child.send(&press, mouse::Cursor::Available(asked), shell);
                }
            });
        }
        if let Some(on) = &self.on
            && let iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) = event
            && !shell.is_event_captured()
            && let Some(position) = at.cursor.position_over(at.bounds)
            && at.viewport.contains(position)
        {
            // From the corner of what shows of the list it's in: a
            // scrollable's children see the pointer in the list's own
            // space, scrolled.
            shell.publish(on(position - Vector::new(at.viewport.x, at.viewport.y)));
            shell.capture_event();
        }
    }
}

/// Its child, and a message a left press with Ctrl held on it sends in
/// place of what the press would do in the child: a message picked among
/// several. `held` is whether Ctrl was held as the view was built; `clear`,
/// sent by a press without it, which the child still has, lets go of
/// those picked.
pub struct CtrlPress<M> {
    pick: M,
    held: bool,
    clear: Option<M>,
}

impl<'a, M: Clone + 'a> CtrlPress<M> {
    pub fn new(
        child: impl Into<Element<'a, M>>,
        held: bool,
        pick: M,
        clear: Option<M>,
    ) -> Wrap<'a, Self, M> {
        Wrap::new(child, Self { pick, held, clear })
    }
}

impl<M: Clone> Hooks<M> for CtrlPress<M> {
    type State = Stateless;

    fn update(
        &mut self,
        _: &mut Stateless,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if let iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event
            && let Some(position) = at.cursor.position_over(at.bounds)
            && at.viewport.contains(position)
        {
            if self.held {
                shell.publish(self.pick.clone());
                shell.capture_event();
                return;
            }
            if let Some(clear) = &self.clear {
                shell.publish(clear.clone());
            }
        }
        child.update(shell);
    }
}

/// Its child, and a message a double left press on it sends after what the
/// press does in the child, unless the child took that press for something
/// of its own: a button pressed (taken, sending nothing yet) or a message
/// `through` doesn't let by, such as a link followed; a text selection
/// starting is let by.
pub struct DoublePress<M> {
    on: M,
    through: fn(&M) -> bool,
}

impl<'a, M: Clone + 'a> DoublePress<M> {
    pub fn new(
        child: impl Into<Element<'a, M>>,
        on: M,
        through: fn(&M) -> bool,
    ) -> Wrap<'a, Self, M> {
        Wrap::new(child, Self { on, through })
    }
}

/// A [`DoublePress`]'s last press, which the next may follow.
#[derive(Default)]
pub struct LastClick(Option<mouse::Click>);

impl<M: Clone> Hooks<M> for DoublePress<M> {
    type State = LastClick;

    fn update(
        &mut self,
        state: &mut LastClick,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        let iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event else {
            return child.update(shell);
        };
        let Some(position) = at
            .cursor
            .position_over(at.bounds)
            .filter(|position| at.viewport.contains(*position))
        else {
            return child.update(shell);
        };
        let click = mouse::Click::new(position, mouse::Button::Left, state.0);
        state.0 = Some(click);
        if click.kind() != mouse::click::Kind::Double || shell.is_event_captured() {
            return child.update(shell);
        }
        let mut published = Vec::new();
        let mut inner = Shell::new(&mut published);
        child.update(&mut inner);
        let (captured, quiet) = (inner.is_event_captured(), inner.is_empty());
        let stopped = std::cell::Cell::new(false);
        let through = self.through;
        shell.merge(inner, |message| {
            if !through(&message) {
                stopped.set(true);
            }
            message
        });
        if !(captured && (quiet || stopped.get())) {
            shell.publish(self.on.clone());
        }
    }
}

// ---------------------------------------------------------------------------
// What shows under the pointer

/// Its child, with `over` laid on it, in a layer of its own, only while
/// the pointer is on it, a control of `over` has the keys, or while `kept`:
/// a tile's buttons, a picture in picture's title, a video's controls. The
/// pointer coming and going costs a redraw, not a message.
pub struct Hover<'a, M> {
    base: Element<'a, M>,
    over: Element<'a, M>,
    kept: bool,
}

impl<'a, M: Clone> Hover<'a, M> {
    pub fn new(base: impl Into<Element<'a, M>>, over: impl Into<Element<'a, M>>) -> Self {
        Self {
            base: base.into(),
            over: over.into(),
            kept: false,
        }
    }

    /// Shows `over` whether the pointer is on it or not.
    pub fn kept(mut self, kept: bool) -> Self {
        self.kept = kept;
        self
    }
}

/// Whether the pointer is on a [`Hover`], and whether a control of what it
/// shows has the keys: Tab reaches one the pointer hasn't shown, which would
/// be pressed unseen, or not at all.
#[derive(Default)]
struct Hovered {
    pointed: bool,
    keyed: bool,
}

/// Looks for a field or a control with the keys.
struct HasKeys(bool);

impl Operation for HasKeys {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn focusable(
        &mut self,
        _: Option<&iced::advanced::widget::Id>,
        _: Rectangle,
        state: &mut dyn iced::advanced::widget::operation::Focusable,
    ) {
        self.0 |= state.is_focused();
    }
}

impl<M: Clone> Hover<'_, M> {
    fn shown(&self, tree: &Tree) -> bool {
        let Hovered { pointed, keyed } = tree.state.downcast_ref();
        self.kept || *pointed || *keyed
    }

    /// Whether a control of `over` has the keys.
    fn has_keys(&mut self, over: &mut Tree, layout: Layout<'_>, renderer: &Renderer) -> bool {
        let mut found = HasKeys(false);
        self.over
            .as_widget_mut()
            .operate(over, layout, renderer, &mut found);
        found.0
    }
}

impl<M: Clone> Widget<M, Theme, Renderer> for Hover<'_, M> {
    fn size(&self) -> Size<Length> {
        self.base.as_widget().size()
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Hovered>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Hovered::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.base), Tree::new(&self.over)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.base, &self.over]);
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let base = self
            .base
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        let size = base.size();
        let over = self.over.as_widget_mut().layout(
            &mut tree.children[1],
            renderer,
            &layout::Limits::new(Size::ZERO, size),
        );
        layout::Node::with_children(size, vec![base, over])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let mut children = layout.children();
        let (base, over) = (
            children.next().expect("base"),
            children.next().expect("over"),
        );
        self.base
            .as_widget_mut()
            .operate(&mut tree.children[0], base, renderer, operation);
        self.over
            .as_widget_mut()
            .operate(&mut tree.children[1], over, renderer, operation);
        let keyed = self.has_keys(&mut tree.children[1], over, renderer);
        tree.state.downcast_mut::<Hovered>().keyed = keyed;
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        // A press of the mouse elsewhere, or a field, took the keys.
        if tree.state.downcast_ref::<Hovered>().keyed
            && let Some(over) = layout.children().nth(1)
            && !self.has_keys(&mut tree.children[1], over, renderer)
        {
            tree.state.downcast_mut::<Hovered>().keyed = false;
            shell.request_redraw();
        }
        let on = match event {
            iced::Event::Mouse(mouse::Event::CursorLeft)
            | iced::Event::Window(window::Event::Unfocused) => Some(false),
            iced::Event::Mouse(_) => Some(cursor.is_over(layout.bounds())),
            _ => None,
        };
        if let Some(on) = on {
            let hovered = tree.state.downcast_mut::<Hovered>();
            if hovered.pointed != on {
                hovered.pointed = on;
                shell.request_redraw();
            }
        }
        let mut children = layout.children();
        let (base, over) = (
            children.next().expect("base"),
            children.next().expect("over"),
        );
        if self.shown(tree) {
            self.over.as_widget_mut().update(
                &mut tree.children[1],
                event,
                over,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
            if shell.is_event_captured() {
                return;
            }
        }
        self.base.as_widget_mut().update(
            &mut tree.children[0],
            event,
            base,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let mut children = layout.children();
        let (base, over) = (
            children.next().expect("base"),
            children.next().expect("over"),
        );
        if self.shown(tree) {
            let interaction = self.over.as_widget().mouse_interaction(
                &tree.children[1],
                over,
                cursor,
                viewport,
                renderer,
            );
            if interaction != mouse::Interaction::None {
                return interaction;
            }
        }
        self.base
            .as_widget()
            .mouse_interaction(&tree.children[0], base, cursor, viewport, renderer)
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
        use iced::advanced::Renderer as _;
        let mut children = layout.children();
        let (base, over) = (
            children.next().expect("base"),
            children.next().expect("over"),
        );
        self.base.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            base,
            cursor,
            viewport,
        );
        // A layer's clip replaces the one around it, so it keeps to what
        // the list it's in shows.
        if self.shown(tree)
            && let Some(shown) = layout.bounds().intersection(viewport)
        {
            renderer.with_layer(shown, |renderer| {
                self.over.as_widget().draw(
                    &tree.children[1],
                    renderer,
                    theme,
                    style,
                    over,
                    cursor,
                    viewport,
                );
            });
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<iced::advanced::overlay::Element<'b, M, Theme, Renderer>> {
        let shown = self.shown(tree);
        let mut children = layout.children();
        let (base, over) = (
            children.next().expect("base"),
            children.next().expect("over"),
        );
        let (base_tree, over_tree) = tree.children.split_at_mut(1);
        let mut overlays = Vec::new();
        if let Some(overlay) = self.base.as_widget_mut().overlay(
            &mut base_tree[0],
            base,
            renderer,
            viewport,
            translation,
        ) {
            overlays.push(overlay);
        }
        if shown
            && let Some(overlay) = self.over.as_widget_mut().overlay(
                &mut over_tree[0],
                over,
                renderer,
                viewport,
                translation,
            )
        {
            overlays.push(overlay);
        }
        (!overlays.is_empty())
            .then(|| iced::advanced::overlay::Group::with_children(overlays).overlay())
    }
}

impl<'a, M: Clone + 'a> From<Hover<'a, M>> for Element<'a, M> {
    fn from(hover: Hover<'a, M>) -> Self {
        Element::new(hover)
    }
}

// ---------------------------------------------------------------------------
// Where a button is

/// Its child, noting its bounds in the window into `spot` as a press lands
/// on it, before the child hears of it: a button that opens a menu above
/// itself (a device toggle's caret, the call's share button) opens it
/// there.
pub struct Spot<'a> {
    spot: &'a std::cell::Cell<Rectangle>,
    from_press: bool,
}

impl<'a> Spot<'a> {
    pub fn new<M: Clone>(
        child: impl Into<Element<'a, M>>,
        spot: &'a std::cell::Cell<Rectangle>,
    ) -> Wrap<'a, Self, M> {
        Wrap::new(
            child,
            Self {
                spot,
                from_press: false,
            },
        )
    }
}

impl<M: Clone> Wrap<'_, Spot<'_>, M> {
    /// Notes its bounds from the press instead, for a child in a list that
    /// scrolls, whose bounds aren't the window's: `App::pressed_spot` puts
    /// them in the window.
    pub fn by_press(mut self) -> Self {
        self.hooks.from_press = true;
        self
    }
}

impl<M: Clone> Hooks<M> for Spot<'_> {
    type State = Stateless;

    fn update(
        &mut self,
        _: &mut Stateless,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if let iced::Event::Mouse(mouse::Event::ButtonPressed(_)) = event
            && let Some(position) = at.cursor.position_over(at.bounds)
        {
            self.spot.set(if self.from_press {
                at.bounds - (position - Point::ORIGIN)
            } else {
                at.bounds
            });
        }
        child.update(shell);
    }
}

// ---------------------------------------------------------------------------
// Ctrl and the wheel

/// Around the whole window: the wheel with Ctrl held zooms, and nothing
/// under it scrolls. What a turn of the wheel or a touchpad's pixels come
/// to is `turn`'s, over a `W` kept from one to the next, which `reset`
/// clears as Ctrl goes up or the window loses the focus: a step, once
/// there's enough for one.
pub struct CtrlWheel<M, W> {
    turn: fn(&mut W, mouse::ScrollDelta) -> Option<M>,
    reset: fn(&mut W),
}

impl<M: Clone, W: Default + 'static> CtrlWheel<M, W> {
    pub fn new<'a>(
        child: impl Into<Element<'a, M>>,
        turn: fn(&mut W, mouse::ScrollDelta) -> Option<M>,
        reset: fn(&mut W),
    ) -> Wrap<'a, Self, M> {
        Wrap::new(child, Self { turn, reset })
    }
}

pub struct CtrlWheelState<W> {
    control: bool,
    wheel: W,
}

impl<W: Default> Default for CtrlWheelState<W> {
    fn default() -> Self {
        Self {
            control: false,
            wheel: W::default(),
        }
    }
}

impl<M: Clone, W: Default + 'static> Hooks<M> for CtrlWheel<M, W> {
    type State = CtrlWheelState<W>;

    fn update(
        &mut self,
        state: &mut CtrlWheelState<W>,
        event: &iced::Event,
        _: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        match event {
            iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(modifiers)) => {
                state.control = modifiers.control();
                if !state.control {
                    (self.reset)(&mut state.wheel);
                }
            }
            iced::Event::Window(window::Event::Unfocused) => {
                // Ctrl may be let go elsewhere.
                state.control = false;
                (self.reset)(&mut state.wheel);
            }
            iced::Event::Mouse(mouse::Event::WheelScrolled { delta }) if state.control => {
                if let Some(message) = (self.turn)(&mut state.wheel, *delta) {
                    shell.publish(message);
                }
                shell.capture_event();
                return;
            }
            _ => {}
        }
        child.update(shell);
    }
}
