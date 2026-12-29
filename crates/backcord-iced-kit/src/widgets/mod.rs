//! The client's own widgets: pictures drawn one to one (still and moving),
//! a virtualized list's rows kept by key, a member row with its nameplate
//! behind it, overlays placed in the window, a long body folded, a colour
//! pad, and the widgets around one child (a layer of its own, the
//! timeline's presses, drags, the wheel with Ctrl, autoscroll).
//!
//! Those around one child are each a [`Wrap`] with its [`Hooks`]: the
//! child gets everything the hooks don't change, `overlay()` included,
//! where iced collects tooltips. A widget with children of its own
//! forwards `overlay()` to each.

use iced::{
    Background, Border, Color, Element, Length, Point, Rectangle, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget,
        image::{self as raster, Handle},
        layout, mouse, renderer,
        widget::{Operation, Tree, tree},
    },
    gradient,
};

pub type Renderer = iced::Renderer;

/// A picture drawn in `bounds`, scaled to it if it isn't its size.
pub fn draw_picture(
    renderer: &mut Renderer,
    handle: &Handle,
    bounds: Rectangle,
    radius: [f32; 4],
    opacity: f32,
) {
    draw_picture_in(renderer, handle, bounds, bounds, radius, opacity);
}

/// As [`draw_picture`], cut to `room`.
pub fn draw_picture_in(
    renderer: &mut Renderer,
    handle: &Handle,
    bounds: Rectangle,
    room: Rectangle,
    radius: [f32; 4],
    opacity: f32,
) {
    use iced::advanced::image::Renderer as _;
    let opacity = opacity * rail_motion::bright();
    renderer.draw_image(one_to_one(handle.clone(), radius, opacity), bounds, room);
}

/// How [`draw_picture`] draws `handle`, `opacity` all there is of it.
fn one_to_one(handle: Handle, radius: [f32; 4], opacity: f32) -> raster::Image {
    let [top_left, top_right, bottom_right, bottom_left] = radius;
    raster::Image {
        handle,
        filter_method: raster::FilterMethod::Linear,
        rotation: iced::Radians(0.0),
        border_radius: iced::border::Radius {
            top_left,
            top_right,
            bottom_right,
            bottom_left,
        },
        opacity,
        snap: true,
    }
}

/// A quad filled with a gradient at `angle` through `stops`, each offset
/// held to 0..1.
pub fn gradient_quad(
    renderer: &mut Renderer,
    bounds: Rectangle,
    radius: impl Into<iced::border::Radius>,
    angle: f32,
    stops: &[(f32, Color)],
) {
    use iced::advanced::Renderer as _;
    let mut linear = gradient::Linear::new(iced::Degrees(angle));
    for (offset, color) in stops {
        linear = linear.add_stop(offset.clamp(0.0, 1.0), *color);
    }
    renderer.fill_quad(
        renderer::Quad {
            bounds,
            border: Border::default().rounded(radius),
            ..Default::default()
        },
        Background::Gradient(linear.into()),
    );
}

/// Where the pointer moved to, if `event` is a move: from `cursor`, never
/// the event's own position, which is the window's, while a wrapper above
/// ([`Below`], a scrollable) may have moved the space the widget sees. A
/// scrollable lifts the pointer once it's past its edge: what's held still
/// follows it there.
pub fn moved_to(event: &iced::Event, cursor: mouse::Cursor) -> Option<Point> {
    match event {
        iced::Event::Mouse(mouse::Event::CursorMoved { .. }) => cursor.land().position(),
        _ => None,
    }
}

/// Keeps whether the pointer is on what's drawn otherwise under it, as it's
/// `now`, and has the window drawn when that changed: a move no widget asks
/// a redraw for shows nothing, while what plays goes on alone. At a redraw
/// it's drawn as it is.
fn told_lit<M>(lit: &mut bool, now: bool, event: &iced::Event, shell: &mut Shell<'_, M>) {
    if std::mem::replace(lit, now) != now
        && !matches!(
            event,
            iced::Event::Window(iced::window::Event::RedrawRequested(_))
        )
    {
        shell.request_redraw();
    }
}

pub mod aside;
mod autoscroll;
pub mod beside;
pub mod blend;
mod colour;
pub mod come;
mod cosmetic;
mod drag;
pub mod flames;
pub mod flight;
mod fold;
pub mod frost;
pub mod ghost;
pub mod hide;
pub mod hold;
mod layers;
pub(crate) mod level;
mod live;
pub mod marquee;
pub mod motion;
pub mod near;
mod picture;
mod pointer;
pub mod press;
pub mod rail_motion;
mod rows;
mod select;
mod settle;
pub mod skeleton;
mod smooth;
pub mod sorted;
pub mod tab_row;
pub mod tile_motion;
pub mod turn;
pub mod unroll;
pub mod unseen;
pub mod veil;
mod zoom;

pub use self::{
    autoscroll::*, colour::*, cosmetic::*, drag::*, fold::*, layers::*, live::*, picture::*,
    pointer::*, rows::*, select::*, settle::*, smooth::*, zoom::*,
};

// ---------------------------------------------------------------------------
// One child, wrapped

/// What a widget around one child adds to it. [`Wrap`] hands the child
/// everything else as it comes (its tree, layout, events, drawing,
/// operations, the pointer's look and its overlay, where iced finds
/// tooltips), so a hook says only what differs.
pub trait Hooks<M> {
    /// What it keeps from frame to frame, beside its child's.
    type State: Default + 'static;

    /// Whether its node holds the child's as its one child (it lays the
    /// child out in room of its own, [`Hooks::layout`]); else the child's
    /// node is its own.
    const NESTS: bool = false;

    fn size(&self, child: Size<Length>) -> Size<Length> {
        child
    }

    /// Its node, `child` laying the child out in the limits it's given.
    fn layout(
        &mut self,
        limits: &layout::Limits,
        child: &mut dyn FnMut(&layout::Limits) -> layout::Node,
    ) -> layout::Node {
        child(limits)
    }

    /// How far down and right the child is drawn from its node, and the
    /// pointer, the viewport and the input method's caret moved to match:
    /// the child sees the room it's in as the whole window.
    fn shift(&self) -> Vector {
        Vector::ZERO
    }

    /// How much further, under a pixel, the child is drawn this frame alone:
    /// what puts a scrolled list on the screen's pixels.
    fn nudge(&self, _at: At) -> Vector {
        Vector::ZERO
    }

    /// The part of the child that shows as it's drawn, where it's drawn:
    /// what draws in layers of its own keeps to it.
    fn seen(&self, at: At) -> Rectangle {
        at.viewport
    }

    /// An event; `child.update` hands it on, when the hook wants it to.
    fn update(
        &mut self,
        _state: &mut Self::State,
        _event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        child.update(shell);
    }

    /// The pointer's look, given the child's.
    fn interaction(
        &self,
        _state: &Self::State,
        _at: At,
        child: mouse::Interaction,
    ) -> mouse::Interaction {
        child
    }

    /// Draws it; `child` draws the child.
    fn draw(
        &self,
        _state: &Self::State,
        renderer: &mut Renderer,
        _at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        child(renderer);
    }

    /// Whether the child's overlay shows.
    fn overlays(&self) -> bool {
        true
    }

    /// An operation over it, before [`Hooks::operate`], for a wrapper that is
    /// something to an operation itself, in its `bounds`.
    fn reach(
        &mut self,
        _state: &mut Self::State,
        _bounds: Rectangle,
        _operation: &mut dyn Operation,
    ) {
    }

    /// An operation over it; `child` runs one over the child.
    fn operate(
        &mut self,
        _state: &mut Self::State,
        operation: &mut dyn Operation,
        child: &mut dyn FnMut(&mut dyn Operation),
    ) {
        child(operation);
    }
}

/// Where a wrapper is as it hears of an event or draws: its bounds, its
/// child's (another only for one that [`Hooks::NESTS`]), the pointer and
/// the viewport, as the wrapper sees them.
#[derive(Clone, Copy)]
pub struct At {
    pub bounds: Rectangle,
    pub child: Rectangle,
    pub cursor: mouse::Cursor,
    pub viewport: Rectangle,
}

/// The child as a wrapper's [`Hooks::update`] has it: the event can go on
/// to it, and an operation can run over it.
pub struct Inner<'c, 'a, M> {
    child: &'c mut Element<'a, M>,
    tree: &'c mut Tree,
    layout: Layout<'c>,
    event: &'c iced::Event,
    cursor: mouse::Cursor,
    renderer: &'c Renderer,
    clipboard: &'c mut dyn Clipboard,
    viewport: Rectangle,
    shift: Vector,
}

impl<M> Inner<'_, '_, M> {
    /// Hands the event on to the child.
    pub fn update(&mut self, shell: &mut Shell<'_, M>) {
        let had_input_method = shell.input_method().is_enabled();
        self.child.as_widget_mut().update(
            self.tree,
            self.event,
            self.layout,
            self.cursor,
            self.renderer,
            self.clipboard,
            shell,
            &self.viewport,
        );
        // The caret the input method follows, back in the window's place.
        if self.shift != Vector::ZERO
            && !had_input_method
            && let iced::advanced::InputMethod::Enabled { cursor, .. } = shell.input_method_mut()
        {
            *cursor = *cursor + self.shift;
        }
    }

    /// Hands the redraw on to the child, as if it came at `now`.
    pub fn redraw(&mut self, now: std::time::Instant, shell: &mut Shell<'_, M>) {
        let event = iced::Event::Window(iced::window::Event::RedrawRequested(now));
        self.send(&event, self.cursor, shell);
    }

    /// Sends the child another `event`, as if the pointer were at `cursor`:
    /// what a key stands for.
    pub fn send(&mut self, event: &iced::Event, cursor: mouse::Cursor, shell: &mut Shell<'_, M>) {
        self.child.as_widget_mut().update(
            self.tree,
            event,
            self.layout,
            cursor,
            self.renderer,
            self.clipboard,
            shell,
            &self.viewport,
        );
    }

    /// The pointer's look over the child, were it at `cursor`.
    pub fn interaction(&self, cursor: mouse::Cursor) -> mouse::Interaction {
        self.child.as_widget().mouse_interaction(
            self.tree,
            self.layout,
            cursor,
            &self.viewport,
            self.renderer,
        )
    }

    /// Runs `operation` over the child.
    pub fn operate(&mut self, operation: &mut dyn Operation) {
        self.child
            .as_widget_mut()
            .operate(self.tree, self.layout, self.renderer, operation);
    }
}

/// A wrapper's state when it keeps none. Not `()`: a tree iced made
/// before it saw the widget has `()`'s tag and no state at all.
#[derive(Default)]
pub struct Stateless;

/// One child and what [`Hooks`] add to it.
pub struct Wrap<'a, H, M> {
    child: Element<'a, M>,
    hooks: H,
}

impl<'a, H: Hooks<M>, M> Wrap<'a, H, M> {
    pub fn new(child: impl Into<Element<'a, M>>, hooks: H) -> Self {
        // `()` has iced's stateless tag: a tree a stateless widget left
        // there would be kept as this one's, with no state, and the first
        // event would panic on it. Hooks that keep none use [`Stateless`].
        debug_assert_ne!(
            std::any::TypeId::of::<H::State>(),
            std::any::TypeId::of::<()>(),
            "Hooks::State is (): use Stateless"
        );
        Self {
            child: child.into(),
            hooks,
        }
    }

    fn child_layout(layout: Layout<'_>) -> Layout<'_> {
        if H::NESTS {
            layout.children().next().expect("its child's")
        } else {
            layout
        }
    }

    fn at(layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle) -> At {
        At {
            bounds: layout.bounds(),
            child: Self::child_layout(layout).bounds(),
            cursor,
            viewport: *viewport,
        }
    }
}

impl<H: Hooks<M>, M> Widget<M, Theme, Renderer> for Wrap<'_, H, M> {
    fn size(&self) -> Size<Length> {
        self.hooks.size(self.child.as_widget().size())
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<H::State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(H::State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.child)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.child));
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let Self { child, hooks } = self;
        hooks.layout(limits, &mut |limits| {
            child
                .as_widget_mut()
                .layout(&mut tree.children[0], renderer, limits)
        })
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let child = Self::child_layout(layout);
        let shift = self.hooks.shift();
        let Tree {
            state, children, ..
        } = tree;
        let Self {
            child: element,
            hooks,
        } = self;
        hooks.reach(state.downcast_mut(), layout.bounds(), operation);
        hooks.operate(state.downcast_mut(), operation, &mut |operation| {
            if shift == Vector::ZERO {
                element
                    .as_widget_mut()
                    .operate(&mut children[0], child, renderer, operation);
                return;
            }
            // Told as a scrollable that can't scroll, moved by the shift, so
            // what an operation finds (the tests' clicks, for one) is where it
            // shows.
            operation.scrollable(None, layout.bounds(), child.bounds(), -shift, &mut Still);
            operation.traverse(&mut |operation| {
                element
                    .as_widget_mut()
                    .operate(&mut children[0], child, renderer, operation);
            });
        });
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
        let at = Self::at(layout, cursor, viewport);
        let shift = self.hooks.shift();
        let Tree {
            state, children, ..
        } = tree;
        let mut inner = Inner {
            child: &mut self.child,
            tree: &mut children[0],
            layout: Self::child_layout(layout),
            event,
            cursor: cursor - shift,
            renderer,
            clipboard,
            viewport: *viewport - shift,
            shift,
        };
        self.hooks
            .update(state.downcast_mut(), event, at, shell, &mut inner);
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let shift = self.hooks.shift();
        let child = self.child.as_widget().mouse_interaction(
            &tree.children[0],
            Self::child_layout(layout),
            cursor - shift,
            &(*viewport - shift),
            renderer,
        );
        self.hooks.interaction(
            tree.state.downcast_ref(),
            Self::at(layout, cursor, viewport),
            child,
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
        use iced::advanced::Renderer as _;
        let shift = self.hooks.shift() + self.hooks.nudge(Self::at(layout, cursor, viewport));
        let seen = self.hooks.seen(Self::at(layout, cursor, viewport));
        let child_layout = Self::child_layout(layout);
        let mut child = |renderer: &mut Renderer| {
            let draw = |renderer: &mut Renderer| {
                self.child.as_widget().draw(
                    &tree.children[0],
                    renderer,
                    theme,
                    style,
                    child_layout,
                    cursor - shift,
                    &(seen - shift),
                );
            };
            if shift == Vector::ZERO {
                draw(renderer);
            } else {
                renderer.with_translation(shift, draw);
            }
        };
        self.hooks.draw(
            tree.state.downcast_ref(),
            renderer,
            Self::at(layout, cursor, viewport),
            &mut child,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<iced::advanced::overlay::Element<'b, M, Theme, Renderer>> {
        if !self.hooks.overlays() {
            return None;
        }
        let shift = self.hooks.shift();
        self.child.as_widget_mut().overlay(
            &mut tree.children[0],
            Self::child_layout(layout),
            renderer,
            &(*viewport - shift),
            translation + shift,
        )
    }
}

impl<'a, H: Hooks<M> + 'a, M: 'a> From<Wrap<'a, H, M>> for Element<'a, M> {
    fn from(wrap: Wrap<'a, H, M>) -> Self {
        Element::new(wrap)
    }
}

/// A shifted child ([`Hooks::shift`]) to operations: nothing scrolls it.
struct Still;

impl iced::advanced::widget::operation::Scrollable for Still {
    fn snap_to(
        &mut self,
        _: iced::advanced::widget::operation::scrollable::RelativeOffset<Option<f32>>,
    ) {
    }

    fn scroll_to(
        &mut self,
        _: iced::advanced::widget::operation::scrollable::AbsoluteOffset<Option<f32>>,
    ) {
    }

    fn scroll_by(
        &mut self,
        _: iced::advanced::widget::operation::scrollable::AbsoluteOffset,
        _: Rectangle,
        _: Rectangle,
    ) {
    }
}
