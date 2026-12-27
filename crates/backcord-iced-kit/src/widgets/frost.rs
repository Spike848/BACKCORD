//! Frosted glass under a menu or dialog: [`Frost`] draws the part of a
//! blurred copy of the window's custom background that lies under it, so
//! a see-through panel shows the picture soft behind it. The app hands
//! the copy over with [`set_glass`] as it's made, and where the window
//! shows the picture as it draws.

use std::{
    cell::{Cell, RefCell},
    sync::{Arc, Mutex},
};

use iced::{
    Color, Element, Length, Point, Rectangle, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget,
        image::Handle,
        layout, mouse, overlay, renderer,
        widget::{Operation, Tree, tree},
    },
};

use super::{Renderer, draw_picture};

/// A blurred copy of the background: its pixels in the renderer's format,
/// its size, and a number that changes with each copy.
pub struct Glass {
    pub pixels: Arc<Vec<u8>>,
    pub width: u32,
    pub height: u32,
    pub generation: u64,
}

/// The copy, the part of it the window shows (in its pixels), and the
/// window's size.
type Shown = (Arc<Glass>, Rectangle, Size);

static GLASS: Mutex<Option<Shown>> = Mutex::new(None);
/// The panels' glass, the point it's cut round and the veil over it.
type PanelGlass = (Arc<Glass>, (f32, f32), Color);
thread_local! {
    /// The glass profile cards show, blurred as their own slider says: on
    /// the thread that makes the window's view and draws it, so each
    /// test's window has its own.
    static PROFILE_GLASS: RefCell<Option<Shown>> = const { RefCell::new(None) };
    /// The window's own panels' glass: the background blurred more than
    /// the window shows it, the point it's cut round (0 to 1 across and
    /// down) and the veil over it, as the window's.
    static PANEL_GLASS: RefCell<Option<PanelGlass>> =
        const { RefCell::new(None) };
    /// Where the window drew its background last ([`Frost::area`]).
    static AREA: Cell<Option<Rectangle>> = const { Cell::new(None) };
}

/// The glass the window's panels show over its background, or none (no
/// background, or no panel blur): the copy, its point, the veil over it.
pub fn set_panel_glass(glass: Option<(Arc<Glass>, (f32, f32), Color)>) {
    PANEL_GLASS.set(glass);
}

/// The part of `width` by `height` that fills a box of `size`, cut round
/// `focus`, as the window's background is.
fn cut(width: u32, height: u32, size: Size, focus: (f32, f32)) -> Rectangle {
    let (w, h) = (width as f32, height as f32);
    let shape = (size.width / size.height.max(1.0)).max(0.01);
    let (cut_w, cut_h) = if w / h > shape {
        (h * shape, h)
    } else {
        (w, w / shape)
    };
    Rectangle::new(
        Point::new(
            (w - cut_w) * focus.0.clamp(0.0, 1.0),
            (h - cut_h) * focus.1.clamp(0.0, 1.0),
        ),
        Size::new(cut_w.max(1.0), cut_h.max(1.0)),
    )
}

/// The glass frosted panels show, or none (no background, or no blur).
pub fn set_glass(glass: Option<(Arc<Glass>, Rectangle, Size)>) {
    if let Ok(mut shown) = GLASS.lock() {
        *shown = glass;
    }
}

/// The glass frosted profile cards show, or none (no blur).
pub fn set_profile_glass(glass: Option<(Arc<Glass>, Rectangle, Size)>) {
    PROFILE_GLASS.set(glass);
}

/// What a kind of glass shows: the copy, the part of it the window shows,
/// the box that part fills in the window, and the veil over it.
fn shown(kind: Kind) -> Option<(Arc<Glass>, Rectangle, Rectangle, Option<Color>)> {
    let whole =
        |(glass, crop, window): Shown| (glass, crop, Rectangle::new(Point::ORIGIN, window), None);
    match kind {
        Kind::Menu => GLASS.lock().ok()?.clone().map(whole),
        Kind::Profile => PROFILE_GLASS.with_borrow(Clone::clone).map(whole),
        Kind::Panel => {
            let area = AREA.get()?;
            PANEL_GLASS.with_borrow(|shown| {
                let (glass, focus, veil) = shown.clone()?;
                let crop = cut(glass.width, glass.height, area.size(), focus);
                Some((glass, crop, area, Some(veil)))
            })
        }
        Kind::Area | Kind::Plain => None,
    }
}

/// `kind`, but none in a window beside the main one: the glass is a copy of
/// what the main window shows.
fn here(kind: Kind) -> Kind {
    if super::ghost::building() {
        Kind::Plain
    } else {
        kind
    }
}

/// Whose glass a [`Frost`] shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Menu,
    Profile,
    /// The window's own panels, over its background.
    Panel,
    /// No glass: the background itself, kept where it's drawn.
    Area,
    /// No glass, and nothing kept ([`here`]).
    Plain,
}

/// A panel with the glass under it, filling it, its corners cut round as
/// `radius`: it takes the panel's size and passes everything else to it.
pub struct Frost<'a, M> {
    radius: [f32; 4],
    kind: Kind,
    content: Element<'a, M, Theme, Renderer>,
}

impl<'a, M> Frost<'a, M> {
    pub fn new(radius: [f32; 4], content: impl Into<Element<'a, M, Theme, Renderer>>) -> Self {
        Self {
            radius,
            kind: here(Kind::Menu),
            content: content.into(),
        }
    }

    /// A profile card with its own glass under it ([`set_profile_glass`]).
    pub fn profile(radius: [f32; 4], content: impl Into<Element<'a, M, Theme, Renderer>>) -> Self {
        Self {
            kind: here(Kind::Profile),
            ..Self::new(radius, content)
        }
    }

    /// One of the window's own panels with the background blurred under
    /// it ([`set_panel_glass`]), the window's veil over that.
    pub fn panel(content: impl Into<Element<'a, M, Theme, Renderer>>) -> Self {
        Self {
            kind: here(Kind::Panel),
            ..Self::new([0.0; 4], content)
        }
    }

    /// The window's background as it's drawn: where, kept for its panels'
    /// glass. It draws no glass of its own.
    pub fn area(content: impl Into<Element<'a, M, Theme, Renderer>>) -> Self {
        Self {
            kind: here(Kind::Area),
            ..Self::new([0.0; 4], content)
        }
    }
}

/// The last cut made, by what it was cut from.
#[derive(Default)]
struct Cut(RefCell<Option<([u32; 4], u64, Handle)>>);

impl<M> Widget<M, Theme, Renderer> for Frost<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Cut>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Cut::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let inner = self
            .content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        layout::Node::with_children(inner.size(), vec![inner])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        if let Some(inner) = layout.children().next() {
            self.content
                .as_widget_mut()
                .operate(&mut tree.children[0], inner, renderer, operation);
        }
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
        if let Some(inner) = layout.children().next() {
            self.content.as_widget_mut().update(
                &mut tree.children[0],
                event,
                inner,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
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
        layout
            .children()
            .next()
            .map_or(mouse::Interaction::None, |inner| {
                self.content.as_widget().mouse_interaction(
                    &tree.children[0],
                    inner,
                    cursor,
                    viewport,
                    renderer,
                )
            })
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, M, Theme, Renderer>> {
        let inner = layout.children().next()?;
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            inner,
            renderer,
            viewport,
            translation,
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
        // Each in a layer of its own, the glass first: in one layer the
        // renderer draws pictures over every quad, the content's switches
        // and grounds too.
        if self.kind == Kind::Area {
            AREA.set(Some(layout.bounds()));
        }
        // A layer's clip replaces the one around it, so both keep to what
        // shows of a panel in a list that scrolls (a long menu).
        let within = layout.bounds().intersection(viewport);
        let mut veil = None;
        if let Some(within) = within {
            iced::advanced::Renderer::with_layer(renderer, within, |renderer| {
                veil = self.draw_glass(tree, renderer, layout);
            });
        }
        // The veil over the glass, in a layer of its own for the same reason.
        if let (Some(within), Some(veil)) = (within, veil.filter(|veil| veil.a > 0.0)) {
            iced::advanced::Renderer::with_layer(renderer, within, |renderer| {
                iced::advanced::Renderer::fill_quad(
                    renderer,
                    renderer::Quad {
                        bounds: layout.bounds(),
                        ..renderer::Quad::default()
                    },
                    veil,
                );
            });
        }
        if let Some(inner) = layout.children().next() {
            iced::advanced::Renderer::with_layer(renderer, *viewport, |renderer| {
                self.content.as_widget().draw(
                    &tree.children[0],
                    renderer,
                    theme,
                    style,
                    inner,
                    cursor,
                    viewport,
                );
            });
        }
    }
}

impl<M> Frost<'_, M> {
    /// Draws the glass under the panel; the veil to draw over it, if any.
    fn draw_glass(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        layout: Layout<'_>,
    ) -> Option<Color> {
        let (glass, crop, area, veil) = shown(self.kind)?;
        let window = area.size();
        let bounds = layout.bounds();
        // Where the panel is over the background's box.
        let within = Rectangle::new(
            Point::new(bounds.x - area.x, bounds.y - area.y),
            bounds.size(),
        );
        if window.width <= 0.0
            || window.height <= 0.0
            || bounds.width < 1.0
            || bounds.height < 1.0
            || glass.width == 0
            || glass.height == 0
        {
            return None;
        }
        let (across, down) = (crop.width / window.width, crop.height / window.height);
        let left = (crop.x + within.x * across).clamp(0.0, glass.width as f32 - 1.0);
        let top = (crop.y + within.y * down).clamp(0.0, glass.height as f32 - 1.0);
        let right =
            (crop.x + (within.x + within.width) * across).clamp(left + 1.0, glass.width as f32);
        let bottom =
            (crop.y + (within.y + within.height) * down).clamp(top + 1.0, glass.height as f32);
        let key = [
            left as u32,
            top as u32,
            (right - left).ceil().max(1.0) as u32,
            (bottom - top).ceil().max(1.0) as u32,
        ];
        let key = [
            key[0],
            key[1],
            key[2].min(glass.width - key[0]),
            key[3].min(glass.height - key[1]),
        ];
        let cut = tree.state.downcast_ref::<Cut>();
        let mut made = cut.0.borrow_mut();
        let fresh = made
            .as_ref()
            .is_some_and(|(at, generation, _)| *at == key && *generation == glass.generation);
        if !fresh {
            let [x, y, width, height] = key;
            let row = glass.width as usize * 4;
            let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
            for line in y..y + height {
                let start = line as usize * row + x as usize * 4;
                pixels.extend_from_slice(&glass.pixels[start..start + width as usize * 4]);
            }
            *made = Some((
                key,
                glass.generation,
                Handle::from_rgba(width, height, pixels),
            ));
        }
        if let Some((_, _, handle)) = made.as_ref() {
            // A corner no rounder than half the side, or the path can't close.
            let most = bounds.width.min(bounds.height) / 2.0 - 0.5;
            let radius = self.radius.map(|radius| radius.clamp(0.0, most.max(0.0)));
            draw_picture(renderer, handle, bounds, radius, 1.0);
        }
        veil
    }
}

impl<'a, M: 'a> From<Frost<'a, M>> for Element<'a, M, Theme, Renderer> {
    fn from(frost: Frost<'a, M>) -> Self {
        Element::new(frost)
    }
}
