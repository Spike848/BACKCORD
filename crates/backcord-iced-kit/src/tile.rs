//! A video tile, the one piece the call's stage, its large tile full
//! screen, the picture in picture and a DM's call are built of: what fills
//! it (a frame, someone's picture, a note), the speaking ring over it, a
//! name chip at its foot, things at its top corners, and controls that show
//! while the pointer is on it.

use iced::{
    Alignment, Border, Color, Element, Length, Point, Size,
    advanced::widget::tree,
    widget::{button, container, mouse_area, pin, row, stack, text, tooltip},
};
use iced_wgpu::swap::Shape;

use crate::look::Look;
use crate::{
    controls::{self, lights},
    fonts::BOLD,
    icons::Icon,
    style::rounded,
    widgets::{Above, Hover, flight, parts, press::key_button},
};

/// The dark glass of a tile's chip and buttons over video (`#000000a6`).
pub const GLASS: Color = Color {
    r: 0.0,
    g: 0.0,
    b: 0.0,
    a: 0xa6 as f32 / 255.0,
};
/// The ground of a tile's name and activity pills, as Phoenix's: dark
/// glass the tile's colour shows through (`#0000008c`).
pub const PILL: Color = Color {
    r: 0.0,
    g: 0.0,
    b: 0.0,
    a: 0x8c as f32 / 255.0,
};
/// The light grey of the marks in a name pill, as Phoenix's.
pub const MARK: Color = Color::from_rgb8(0xdb, 0xde, 0xe1);
/// The foot of the shade under a corner picture's title.
pub const SHADE: Color = Color {
    r: 0.0,
    g: 0.0,
    b: 0.0,
    a: 0xb0 as f32 / 255.0,
};
/// What a tile says over the black of a stream not yet showing, in every
/// theme: the stage is black in all of them.
pub const NOTE: Color = Color::from_rgb8(0xb5, 0xb8, 0xc1);
/// A stream not watched and with no preview, as Discord draws it in every
/// theme: its tile's grey ground, and Watch Stream's button over it, grey
/// in a thin lighter edge, its words light.
pub const STREAM_GROUND: Color = Color::from_rgb8(0x1e, 0x1f, 0x22);
pub const WATCH: Color = Color::from_rgb8(0x2d, 0x2e, 0x31);
pub const WATCH_LIT: Color = Color::from_rgb8(0x38, 0x39, 0x3d);
pub const WATCH_EDGE: Color = Color::from_rgb8(0x3e, 0x3f, 0x43);
pub const WATCH_INK: Color = Color::from_rgb8(0xdb, 0xde, 0xe1);
/// A tile's corners, and how far its parts sit in from its edges.
pub const RADIUS: f32 = 8.0;
const INSET: f32 = 12.0;
/// The same in a tile under [`SMALL`] tall, where there's less room.
const SMALL_INSET: f32 = 8.0;
pub const SMALL: f32 = 160.0;
/// The speaking ring's width.
const RING: f32 = 3.0;
/// Every tile's id, for the tests.
pub const TILE: &str = "call-tile";
/// A pill's height, and a corner button's side.
const CHIP: f32 = 32.0;
/// The size of the words in one.
const CHIP_WORDS: f32 = 16.0;
/// The room LIVE takes after a name, with the gap before it.
const LIVE_ROOM: f32 = 6.0 + 34.0;
/// The corners of a pill, and of the "..." button.
const CHIP_RADIUS: f32 = 8.0;
pub const BUTTON: f32 = 32.0;

/// How far a tile `tall` high has its parts in from its edges.
fn inset(tall: f32) -> f32 {
    if tall < SMALL { SMALL_INSET } else { INSET }
}

/// How far down a tile `tall` high its name's pill starts.
pub fn chip_top(tall: f32) -> f32 {
    tall - CHIP - inset(tall)
}

/// Whether what's drawn for someone speaking (a ring, its glow) is lit, read
/// as it's drawn: their voice comes and goes many times a second, and only a
/// redraw follows it, with nothing built or laid out. Always lit unless it's
/// given something to read.
#[derive(Clone, Default)]
pub struct Lamp(Option<std::rc::Rc<dyn Fn(bool) -> bool>>);

impl Lamp {
    /// Lit as `read` says at each draw.
    pub fn new(read: impl Fn() -> bool + 'static) -> Self {
        Self::told(move |_| read())
    }

    /// Lit as `read` says at each draw, told whether what reads it is a part
    /// of the window painted again alone ([`parts`]): only that need be asked
    /// for as it changes.
    pub fn told(read: impl Fn(bool) -> bool + 'static) -> Self {
        Self(Some(std::rc::Rc::new(read)))
    }

    /// For what's drawn with the whole window.
    pub fn lit(&self) -> bool {
        self.lit_for(false)
    }

    /// For what's painted again `alone`, or isn't.
    pub(crate) fn lit_for(&self, alone: bool) -> bool {
        self.0.as_ref().is_none_or(|read| read(alone))
    }

    /// Whether it changes at all.
    pub(crate) fn changes(&self) -> bool {
        self.0.is_some()
    }
}

/// How something a lamp lights is painted from now on as a part:
/// `shapes`, lit or not.
fn follows(lamp: &Lamp, shapes: impl Fn(bool) -> Vec<Shape> + 'static) -> parts::Paint {
    let lamp = lamp.clone();
    std::rc::Rc::new(move |now| parts::Painted {
        shapes: shapes(lamp.lit_for(true)),
        // It asks for no frame: who turns the lamp does.
        due: Some(now),
    })
}

/// Has the part of `key` follow `lamp` as the window hears of a redraw, for
/// one in view.
fn follow(key: &parts::Key, lamp: &Lamp, event: &iced::Event) {
    if lamp.changes()
        && matches!(
            event,
            iced::Event::Window(iced::window::Event::RedrawRequested(_))
        )
    {
        parts::told(key);
    }
}

/// What keeps the place of a box that doesn't show, at `bounds`' corner.
fn unlit(bounds: iced::Rectangle) -> Shape {
    let quad = iced::advanced::renderer::Quad {
        bounds: iced::Rectangle::new(bounds.position(), Size::new(1.0, 1.0)),
        ..Default::default()
    };
    Shape::Quad(quad, Color::TRANSPARENT.into())
}

/// A tile being built.
pub struct Tile<'a, M> {
    size: Size,
    radius: f32,
    ground: Option<Color>,
    /// A ground running from its first colour at the top to its second at
    /// the foot, over [`Self::ground`].
    gradient: Option<(Color, Color)>,
    content: Element<'a, M>,
    /// The speaking ring's colours, top and foot (one colour twice).
    ring: Option<(Color, Color)>,
    /// When it shows, and its glow.
    lamp: Lamp,
    /// Its glow drawn only within its bounds, [`Glows`] drawing the rest.
    glow_within: bool,
    chip: Option<Element<'a, M>>,
    top_left: Option<Element<'a, M>>,
    top_right: Vec<Element<'a, M>>,
    bottom_right: Option<Element<'a, M>>,
    hovered: Vec<Element<'a, M>>,
    hover_kept: bool,
    on_point: Option<(M, M)>,
    on_press: Option<M>,
    /// What it's called to the keys, and the ring round it while they're on
    /// it.
    named: Option<(String, Color)>,
    on_double: Option<M>,
    on_right: Option<Box<dyn Fn(Point) -> M + 'a>>,
}

impl<'a, M: Clone + 'a> Tile<'a, M> {
    /// A tile of `size` that `content` fills, on `ground` (none where the
    /// content paints all of it, as a frame does).
    pub fn new(size: Size, content: impl Into<Element<'a, M>>, ground: Option<Color>) -> Self {
        Self {
            size,
            radius: RADIUS,
            ground,
            gradient: None,
            content: content.into(),
            ring: None,
            lamp: Lamp::default(),
            glow_within: false,
            chip: None,
            top_left: None,
            top_right: Vec::new(),
            bottom_right: None,
            hovered: Vec::new(),
            hover_kept: false,
            on_point: None,
            on_press: None,
            named: None,
            on_double: None,
            on_right: None,
        }
    }

    /// Square corners, as the large tile full screen has.
    pub fn square(mut self) -> Self {
        self.radius = 0.0;
        self
    }

    /// A ground running from `top` down to `bottom`, as Phoenix fills the
    /// tile of someone whose profile has a theme.
    pub fn gradient(mut self, top: Color, bottom: Color) -> Self {
        self.gradient = Some((top, bottom));
        self
    }

    /// The ring of someone speaking, in `color`.
    pub fn ring(mut self, color: Option<Color>) -> Self {
        self.ring = color.map(|color| (color, color));
        self
    }

    /// The ring of someone speaking running from `top` down to `bottom`
    /// round the tile ([`Ring`]), and its glow in the two.
    pub fn ring_gradient(mut self, colours: Option<(Color, Color)>) -> Self {
        self.ring = colours;
        self
    }

    /// Its ring and glow show only while `lamp` is lit.
    pub fn lamp(mut self, lamp: Lamp) -> Self {
        self.lamp = lamp;
        self
    }

    /// Its glow drawn only within its bounds, round its corners: what it's
    /// laid out among draws the rest above the tiles beside it
    /// ([`Glows`]), so they don't cover it and it fades out over them.
    pub fn glow_within(mut self) -> Self {
        self.glow_within = true;
        self
    }

    /// The pills at its bottom left: their name and marks ([`chip`]), and
    /// what they're playing ([`activity`]).
    pub fn chip(mut self, chip: Element<'a, M>) -> Self {
        self.chip = Some(chip);
        self
    }

    pub fn top_left(mut self, badge: Element<'a, M>) -> Self {
        self.top_left = Some(badge);
        self
    }

    /// Something at its top right, after those before it.
    pub fn top_right(mut self, corner: Element<'a, M>) -> Self {
        self.top_right.push(corner);
        self
    }

    /// Something at its bottom right, as the large tile's full screen.
    pub fn bottom_right(mut self, corner: Element<'a, M>) -> Self {
        self.bottom_right = Some(corner);
        self
    }

    /// What it says as the pointer comes onto it and leaves, where what
    /// shows over it moves with the pointer (a stage tile's stop shifts its
    /// viewers aside).
    pub fn on_point(mut self, enter: M, exit: M) -> Self {
        self.on_point = Some((enter, exit));
        self
    }

    /// What shows over it while the pointer is on it, filling it, or
    /// always while `kept`.
    pub fn hovered(mut self, over: Element<'a, M>, kept: bool) -> Self {
        self.hovered.push(over);
        self.hover_kept |= kept;
        self
    }

    pub fn on_press(mut self, message: M) -> Self {
        self.on_press = Some(message);
        self
    }

    /// Tab goes to it, where it can be pressed, as `words` and ringed in
    /// `ring`.
    pub fn named(mut self, words: String, ring: Color) -> Self {
        self.named = Some((words, ring));
        self
    }

    pub fn on_double(mut self, message: M) -> Self {
        self.on_double = Some(message);
        self
    }

    /// A right click on it, where in the window.
    pub fn on_right(mut self, message: impl Fn(Point) -> M + 'a) -> Self {
        self.on_right = Some(Box::new(message));
        self
    }
}

impl<'a, M: Clone + 'a> From<Tile<'a, M>> for Element<'a, M> {
    fn from(tile: Tile<'a, M>) -> Self {
        let Size { width, height } = tile.size;
        let radius = tile.radius;
        let inset = inset(height);
        let ground: Option<iced::Background> = match tile.gradient {
            Some((top, bottom)) => Some(
                iced::gradient::Linear::new(iced::Degrees(180.0))
                    .add_stop(0.0, top)
                    .add_stop(1.0, bottom)
                    .into(),
            ),
            None => tile.ground.map(Into::into),
        };
        // Speaking, the tile glows in its ring's colours around its edge.
        let glows = tile
            .ring
            .map(|(top, bottom)| crate::style::glows(top, bottom, width.min(height)))
            .unwrap_or_default();
        // The ring is there, unseen, while they're quiet, so what follows it
        // keeps its place as they start and stop speaking.
        let mut over = stack![Ring::new(RING, radius, tile.ring).lamp(tile.lamp.clone())]
            .width(width)
            .height(height);
        if let Some(chip) = tile.chip {
            over = over.push(
                pin(container(chip)
                    .width(Length::Shrink)
                    .max_width((width - 2.0 * inset).max(0.0)))
                .x(inset)
                .y(chip_top(height)),
            );
        }
        if let Some(badge) = tile.top_left {
            over = over.push(pin(badge).x(inset).y(inset));
        }
        if !tile.top_right.is_empty() {
            over = over.push(
                container(row(tile.top_right).spacing(8).align_y(Alignment::Center))
                    .padding(inset)
                    .align_right(width),
            );
        }
        if let Some(corner) = tile.bottom_right {
            over = over.push(
                container(corner)
                    .padding(inset)
                    .width(width)
                    .height(height)
                    .align_x(Alignment::End)
                    .align_y(Alignment::End),
            );
        }
        let face = container(stack![tile.content, Above::new(flight::extra(over), 0.0)])
            .id(iced::widget::Id::new(TILE))
            .width(width)
            .height(height)
            .clip(true)
            .style(move |_| container::Style {
                background: ground,
                border: Border::default().rounded(radius),
                ..Default::default()
            });
        // The glow goes under the tile, which covers it: the GPU renderer
        // draws no shadow under a gradient, as a themed tile's ground is.
        // It's there whether they speak or not: their voice comes and goes
        // many times a second, and a widget put in and taken out each time
        // changed the tile's shape, so everything in it was made again (its
        // state lost) at every turn.
        let glow = Glow {
            shadows: glows,
            lamp: tile.lamp,
            radius,
            within: tile.glow_within,
            close: false,
        };
        let face = stack![glow, face].width(width).height(height);
        let mut area = mouse_area(face);
        let named = tile.named.filter(|_| tile.on_press.is_some());
        if let Some(press) = tile.on_press {
            area = area.on_press(press);
        }
        if let Some(double) = tile.on_double {
            area = area.on_double_click(double);
        }
        if let Some((enter, exit)) = tile.on_point {
            area = area.on_enter(enter).on_exit(exit);
        }
        let area: Element<'a, M> = match tile.on_right {
            Some(right) => crate::widgets::RightPress::new(area, right).into(),
            None => area.into(),
        };
        let area = match named {
            Some((words, ring)) => crate::widgets::press::click(
                words,
                crate::widgets::press::Role::Button,
                ring,
                radius,
                true,
                area,
            ),
            None => area,
        };
        if tile.hovered.is_empty() {
            return area;
        }
        let over = stack(tile.hovered).width(width).height(height);
        Hover::new(area, over).kept(tile.hover_kept).into()
    }
}

/// A speaking ring `width` px wide over the edge of what it's stacked on,
/// its corners `radius` round, filling it: one colour, or running from a
/// top colour down to a foot one. Iced's borders are one colour, so a
/// gradient ring is drawn as its straight sides filled with the gradient
/// and its rounded top and foot in thin bands, each cut to its height and
/// in the colour there. Quiet (no colours) it draws nothing but keeps its
/// place. It takes no event. It's a part of the window that its lamp has
/// painted alone ([`parts`]), one of two colours in as many pieces as it has
/// bands and sides, each band in a layer of its own.
pub struct Ring {
    width: f32,
    radius: f32,
    colours: Option<(Color, Color)>,
    lamp: Lamp,
}

impl Ring {
    pub fn new(width: f32, radius: f32, colours: Option<(Color, Color)>) -> Self {
        Self {
            width,
            radius,
            colours,
            lamp: Lamp::default(),
        }
    }

    /// Drawn only while `lamp` is lit.
    pub fn lamp(mut self, lamp: Lamp) -> Self {
        self.lamp = lamp;
        self
    }

    /// Draws a piece of it, as part of what `key` is: `shapes`, lit or not.
    fn piece(
        &self,
        key: &parts::Key,
        renderer: &mut iced::Renderer,
        lit: bool,
        shapes: impl Fn(bool) -> Vec<Shape> + 'static,
    ) {
        let now = shapes(lit);
        parts::draw(key, renderer, now, || follows(&self.lamp, shapes));
    }
}

/// A ring of one `color` over the edge of `bounds`.
fn ring_quad(
    bounds: iced::Rectangle,
    width: f32,
    radius: f32,
    color: Color,
) -> iced::advanced::renderer::Quad {
    iced::advanced::renderer::Quad {
        bounds,
        border: Border {
            color,
            width,
            radius: radius.into(),
        },
        ..Default::default()
    }
}

/// A straight side of a gradient ring, `bounds` filled from `upper` down to
/// `lower`, transparent while it isn't `lit`.
fn side_quad(bounds: iced::Rectangle, (upper, lower): (Color, Color), lit: bool) -> Shape {
    let ink = |color: Color| if lit { color } else { Color::TRANSPARENT };
    let linear = iced::gradient::Linear::new(iced::Degrees(180.0))
        .add_stop(0.0, ink(upper))
        .add_stop(1.0, ink(lower));
    let quad = iced::advanced::renderer::Quad {
        bounds,
        ..Default::default()
    };
    Shape::Quad(quad, iced::Background::Gradient(linear.into()))
}

/// The height of the bands a gradient ring's rounded ends are drawn in.
const BAND: f32 = 3.0;

impl<M> iced::advanced::Widget<M, iced::Theme, iced::Renderer> for Ring {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<parts::Key>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(parts::Key::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn update(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        event: &iced::Event,
        layout: iced::advanced::Layout<'_>,
        _cursor: iced::advanced::mouse::Cursor,
        _renderer: &iced::Renderer,
        _clipboard: &mut dyn iced::advanced::Clipboard,
        _shell: &mut iced::advanced::Shell<'_, M>,
        viewport: &iced::Rectangle,
    ) {
        if self.colours.is_some() && layout.bounds().intersects(viewport) {
            follow(tree.state.downcast_ref(), &self.lamp, event);
        }
    }

    fn layout(
        &mut self,
        _tree: &mut iced::advanced::widget::Tree,
        _renderer: &iced::Renderer,
        limits: &iced::advanced::layout::Limits,
    ) -> iced::advanced::layout::Node {
        iced::advanced::layout::Node::new(limits.max())
    }

    fn draw(
        &self,
        tree: &iced::advanced::widget::Tree,
        renderer: &mut iced::Renderer,
        _theme: &iced::Theme,
        _style: &iced::advanced::renderer::Style,
        layout: iced::advanced::Layout<'_>,
        _cursor: iced::advanced::mouse::Cursor,
        viewport: &iced::Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        let bounds = layout.bounds();
        // Out of view it reads no lamp: what isn't seen asks for no redraw.
        if !bounds.intersects(viewport) {
            return;
        }
        let Some((top, bottom)) = self.colours else {
            return;
        };
        let (width, radius) = (self.width, self.radius);
        let key = tree.state.downcast_ref::<parts::Key>();
        let alone = parts::drawn_alone(key);
        let lit = self.lamp.lit_for(alone);
        if !lit && !alone {
            return;
        }
        let ring = |renderer: &mut iced::Renderer, color: Color| {
            self.piece(key, renderer, lit, move |lit| {
                vec![if lit {
                    let quad = ring_quad(bounds, width, radius, color);
                    Shape::Quad(quad, Color::TRANSPARENT.into())
                } else {
                    unlit(bounds)
                }]
            });
        };
        if top == bottom {
            ring(renderer, top);
            return;
        }
        // The colour `y` px down.
        let at = |y: f32| {
            let t = ((y - bounds.y) / bounds.height).clamp(0.0, 1.0);
            let mix = |a: f32, b: f32| a + (b - a) * t;
            Color {
                r: mix(top.r, bottom.r),
                g: mix(top.g, bottom.g),
                b: mix(top.b, bottom.b),
                a: mix(top.a, bottom.a),
            }
        };
        let end = self
            .radius
            .min(bounds.width / 2.0)
            .min(bounds.height / 2.0)
            .max(self.width.min(bounds.height / 2.0));
        let bands = (end / BAND).ceil().max(1.0);
        let step = end / bands;
        for from in [bounds.y, bounds.y + bounds.height - end] {
            for band in 0..bands as u32 {
                let y = from + band as f32 * step;
                let cut = iced::Rectangle {
                    y,
                    height: step,
                    ..bounds
                };
                // A layer's clip replaces the one around it, so each band
                // keeps to what shows of the tile, scrolled under the
                // call's controls.
                if let Some(cut) = cut.intersection(viewport) {
                    renderer.with_layer(cut, |renderer| ring(renderer, at(y + step / 2.0)));
                }
            }
        }
        let side = bounds.height - 2.0 * end;
        if side > 0.0 {
            let (y, upper, lower) = (
                bounds.y + end,
                at(bounds.y + end),
                at(bounds.y + bounds.height - end),
            );
            for x in [bounds.x, bounds.x + bounds.width - self.width] {
                let bounds = iced::Rectangle {
                    x,
                    y,
                    width,
                    height: side,
                };
                self.piece(key, renderer, lit, move |lit| {
                    vec![side_quad(bounds, (upper, lower), lit)]
                });
            }
        }
    }
}

impl<'a, M: 'a> From<Ring> for Element<'a, M> {
    fn from(ring: Ring) -> Self {
        Element::new(ring)
    }
}

/// The glow of a speaking tile's ring, under it: a shadow per colour, the
/// top's lifted and the foot's lowered ([`crate::style::glows`]), drawn
/// round plain boxes of the tile's size, all of it or only within the
/// tile (round its corners), [`Glows`] drawing the rest. It takes no
/// event, and is a part of the window that its lamp has painted alone
/// ([`parts`]).
pub struct Glow {
    shadows: [iced::Shadow; 2],
    lamp: Lamp,
    radius: f32,
    within: bool,
    /// It goes with what it's round, once that's out of view.
    close: bool,
}

impl Glow {
    /// The glow under someone's face, `size` wide and tall, with its corners
    /// `radius` round, filling it, of a ring from `top` to `bottom`, while `lamp` is
    /// lit.
    pub fn round((top, bottom): (Color, Color), size: f32, radius: f32, lamp: Lamp) -> Self {
        Self {
            shadows: crate::style::glows(top, bottom, size),
            lamp,
            radius,
            within: false,
            close: true,
        }
    }

    /// Whether any of it shows, round what's at `bounds`.
    fn shows(&self, bounds: iced::Rectangle, viewport: &iced::Rectangle) -> bool {
        let reach = crate::style::glow_reach(&self.shadows);
        let past = if self.within || self.close {
            0.0
        } else {
            reach
        };
        reach > 0.0 && bounds.expand(past).intersects(viewport)
    }
}

/// `shadows` round a plain box of `bounds` with its corners `radius` round,
/// or what keeps their places while they aren't `lit`.
fn shadows(
    bounds: iced::Rectangle,
    radius: f32,
    shadows: &[iced::Shadow],
    lit: bool,
) -> Vec<Shape> {
    shadows
        .iter()
        .filter(|shadow| shadow.color.a > 0.0)
        .map(|&shadow| {
            if !lit {
                return unlit(bounds);
            }
            let quad = iced::advanced::renderer::Quad {
                bounds,
                border: Border::default().rounded(radius),
                shadow,
                ..Default::default()
            };
            Shape::Quad(quad, Color::TRANSPARENT.into())
        })
        .collect()
}

impl<M> iced::advanced::Widget<M, iced::Theme, iced::Renderer> for Glow {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<parts::Key>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(parts::Key::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn update(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        event: &iced::Event,
        layout: iced::advanced::Layout<'_>,
        _cursor: iced::advanced::mouse::Cursor,
        _renderer: &iced::Renderer,
        _clipboard: &mut dyn iced::advanced::Clipboard,
        _shell: &mut iced::advanced::Shell<'_, M>,
        viewport: &iced::Rectangle,
    ) {
        if self.shows(layout.bounds(), viewport) {
            follow(tree.state.downcast_ref(), &self.lamp, event);
        }
    }

    fn layout(
        &mut self,
        _tree: &mut iced::advanced::widget::Tree,
        _renderer: &iced::Renderer,
        limits: &iced::advanced::layout::Limits,
    ) -> iced::advanced::layout::Node {
        iced::advanced::layout::Node::new(limits.max())
    }

    fn draw(
        &self,
        tree: &iced::advanced::widget::Tree,
        renderer: &mut iced::Renderer,
        _theme: &iced::Theme,
        _style: &iced::advanced::renderer::Style,
        layout: iced::advanced::Layout<'_>,
        _cursor: iced::advanced::mouse::Cursor,
        viewport: &iced::Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        let bounds = layout.bounds();
        // Out of view it reads no lamp, as the ring.
        if !self.shows(bounds, viewport) {
            return;
        }
        let key = tree.state.downcast_ref::<parts::Key>();
        let alone = parts::drawn_alone(key);
        let lit = self.lamp.lit_for(alone);
        if !lit && !alone {
            return;
        }
        let (radius, around) = (self.radius, self.shadows);
        let shapes = move |lit: bool| shadows(bounds, radius, &around, lit);
        let paint = || follows(&self.lamp, shapes);
        if !self.within {
            parts::draw(key, renderer, shapes(lit), paint);
        } else if let Some(within) = bounds.intersection(viewport) {
            renderer.with_layer(within, |renderer| {
                parts::draw(key, renderer, shapes(lit), paint);
            });
        }
    }
}

impl<'a, M: 'a> From<Glow> for Element<'a, M> {
    fn from(glow: Glow) -> Self {
        Element::new(glow)
    }
}

/// The glows of the speaking tiles laid out with it, above them all, as
/// a layer over the stage: each outside its tile only (the tile draws it
/// within, round its corners: [`Tile::glow_within`]), so it fades out
/// over the tiles beside it rather than being cut where they begin. Each
/// moves with its tile as it glides to a new place
/// ([`crate::widgets::tile_motion::glide`]). It fills what it's in and
/// takes no event. Their lamps have them painted alone, as [`Glow`]'s.
#[derive(Default)]
pub struct Glows {
    lit: Vec<Lit>,
}

/// A speaking tile's place in [`Glows`] and its ring's colours.
struct Lit {
    bounds: iced::Rectangle,
    radius: f32,
    ring: (Color, Color),
    lamp: Lamp,
    from: crate::widgets::tile_motion::Way,
    since: std::time::Instant,
}

impl Glows {
    /// The glow of the tile at `bounds` (from the layer's top left), its
    /// corners `radius` round, ringed in `ring` (top and foot), gliding
    /// `from` its way off `since` as the tile does, while the lamp is lit.
    pub fn push(
        &mut self,
        bounds: iced::Rectangle,
        radius: f32,
        (ring, lamp): ((Color, Color), Lamp),
        from: crate::widgets::tile_motion::Way,
        since: std::time::Instant,
    ) {
        self.lit.push(Lit {
            bounds,
            radius,
            ring,
            lamp,
            from,
            since,
        });
    }
}

impl<M> iced::advanced::Widget<M, iced::Theme, iced::Renderer> for Glows {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<parts::Key>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(parts::Key::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn update(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        event: &iced::Event,
        _layout: iced::advanced::Layout<'_>,
        _cursor: iced::advanced::mouse::Cursor,
        _renderer: &iced::Renderer,
        _clipboard: &mut dyn iced::advanced::Clipboard,
        _shell: &mut iced::advanced::Shell<'_, M>,
        _viewport: &iced::Rectangle,
    ) {
        if let Some(lit) = self.lit.iter().find(|lit| lit.lamp.changes()) {
            follow(tree.state.downcast_ref(), &lit.lamp, event);
        }
    }

    fn layout(
        &mut self,
        _tree: &mut iced::advanced::widget::Tree,
        _renderer: &iced::Renderer,
        limits: &iced::advanced::layout::Limits,
    ) -> iced::advanced::layout::Node {
        iced::advanced::layout::Node::new(limits.max())
    }

    fn draw(
        &self,
        tree: &iced::advanced::widget::Tree,
        renderer: &mut iced::Renderer,
        _theme: &iced::Theme,
        _style: &iced::advanced::renderer::Style,
        layout: iced::advanced::Layout<'_>,
        _cursor: iced::advanced::mouse::Cursor,
        viewport: &iced::Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        let origin = layout.bounds().position();
        let now = crate::widgets::motion::draw_time();
        let key = tree.state.downcast_ref::<parts::Key>();
        let alone = parts::drawn_alone(key);
        for lit in &self.lit {
            let (top, bottom) = lit.ring;
            let size = lit.bounds.width.min(lit.bounds.height);
            let glows = crate::style::glows(top, bottom, size);
            let reach = crate::style::glow_reach(&glows);
            if reach <= 0.0 {
                continue;
            }
            let shining = lit.lamp.lit_for(alone);
            if !shining && !alone {
                continue;
            }
            let way = crate::widgets::tile_motion::glided(lit.from, lit.since, now);
            let bounds = way.over(lit.bounds) + (origin - iced::Point::ORIGIN);
            let iced::Rectangle {
                x,
                y,
                width,
                height,
            } = bounds;
            // The bands round the tile, each edge shared with the tile's
            // own or the next band's, so none is drawn twice or missed.
            let bands = [
                iced::Rectangle::new(
                    iced::Point::new(x - reach, y - reach),
                    Size::new(width + 2.0 * reach, reach),
                ),
                iced::Rectangle::new(
                    iced::Point::new(x - reach, y + height),
                    Size::new(width + 2.0 * reach, reach),
                ),
                iced::Rectangle::new(iced::Point::new(x - reach, y), Size::new(reach, height)),
                iced::Rectangle::new(iced::Point::new(x + width, y), Size::new(reach, height)),
            ];
            let radius = lit.radius * way.scale;
            let shapes = move |shining: bool| shadows(bounds, radius, &glows, shining);
            for band in bands {
                if let Some(band) = band.intersection(viewport) {
                    renderer.with_layer(band, |renderer| {
                        parts::draw(key, renderer, shapes(shining), || {
                            follows(&lit.lamp, shapes)
                        });
                    });
                }
            }
        }
    }
}

impl<'a, M: 'a> From<Glows> for Element<'a, M> {
    fn from(glows: Glows) -> Self {
        Element::new(glows)
    }
}

/// A tile's name at its foot, as Phoenix's: a pill of dark glass as wide
/// as what it says, its marks (muted, deafened, on a phone...), each with
/// its tooltip when it has one, before the
/// name in white in `font` (their display name style's, else the usual
/// one), LIVE while it's a stream, and a note of what may be wrong in the
/// accent.
pub fn chip<'a, M: Clone + 'a>(
    look: Look<'a>,
    marks: Vec<(Icon, Color, Option<&'a str>)>,
    name: impl Into<std::borrow::Cow<'a, str>>,
    font: iced::Font,
    live: bool,
    note: Option<&'a str>,
) -> Element<'a, M> {
    tinted_chip(look, marks, name, font, live, note, None)
}

/// [`chip`] with the name in `ink` (a role's colour), white without.
pub fn tinted_chip<'a, M: Clone + 'a>(
    look: Look<'a>,
    marks: Vec<(Icon, Color, Option<&'a str>)>,
    name: impl Into<std::borrow::Cow<'a, str>>,
    font: iced::Font,
    live: bool,
    note: Option<&'a str>,
    ink: Option<Color>,
) -> Element<'a, M> {
    let theme = look.theme;
    let mut face = row![]
        .spacing(6)
        .width(Length::Shrink)
        .align_y(Alignment::Center);
    for (icon, ink, tip) in marks {
        let glyph = look.glyph(icon, 16, ink);
        face = match tip {
            Some(label) => face
                .push(tooltip(glyph, controls::tip(theme, label), tooltip::Position::Top).gap(4)),
            None => face.push(glyph),
        };
    }
    // Cut with "…" where the tile is too narrow for it: the row, as wide
    // as what it holds, lays its parts out in order, so the name leaves
    // LIVE and the note their room (the note's guessed from its length),
    // and it's as wide as its text, so they follow it. Its glyphs from
    // other fonts sit on its baseline (`Elide`), and the pill cuts what
    // hangs below its foot.
    let reserve = if live { LIVE_ROOM } else { 0.0 }
        + note.map_or(0.0, |note| 6.0 + 8.0 * note.chars().count() as f32);
    face = face.push(
        crate::elide::elide(name)
            .size(CHIP_WORDS)
            .font(font)
            .color(ink.unwrap_or(Color::WHITE))
            .reserve(reserve),
    );
    if live {
        face = face.push(controls::live_pill(theme, None));
    }
    if let Some(note) = note {
        face = face.push(
            text(note)
                .size(14)
                .color(theme.accent)
                .wrapping(text::Wrapping::None),
        );
    }
    on_glass(face.into())
}

/// What someone is playing, in a pill of its own beside their name, as
/// Phoenix's: the game's icon, when it has one, and its name.
pub fn activity<'a, M: Clone + 'a>(icon: Option<Element<'a, M>>, name: &'a str) -> Element<'a, M> {
    let mut face = row![]
        .spacing(6)
        .width(Length::Shrink)
        .align_y(Alignment::Center);
    if let Some(icon) = icon {
        face = face.push(icon);
    }
    face = face.push(
        crate::elide::elide(name)
            .size(CHIP_WORDS)
            .color(Color::WHITE),
    );
    on_glass(face.into())
}

/// A pill of dark glass, as wide as `face`, which takes the tile's
/// colour or picture through it: readable on a light one.
fn on_glass<'a, M: Clone + 'a>(face: Element<'a, M>) -> Element<'a, M> {
    container(face)
        .padding([0, 8])
        .width(Length::Shrink)
        .height(CHIP)
        .align_y(Alignment::Center)
        .clip(true)
        .style(|_| rounded(PILL, CHIP_RADIUS))
        .into()
}

/// The "..." at a tile's bottom right while the pointer is on it, as
/// Phoenix's: a square of glass with rounded corners, a faint edge, which
/// opens the person's menu.
pub fn more_button<'a, M: Clone + 'a>(
    look: Look<'a>,
    label: &'static str,
    message: M,
) -> Element<'a, M> {
    let theme = look.theme;
    let lit = crate::theme::mix(GLASS, theme.overlay, 0.9);
    let edge = Color {
        a: 0.12,
        ..Color::WHITE
    };
    let face = button(look.glyph(Icon::Ellipsis, 20, Color::WHITE).boxed(BUTTON))
        .padding(0)
        .width(BUTTON)
        .height(BUTTON)
        .on_press(message.clone())
        .style(move |_, status| button::Style {
            background: Some(if lights(status) { lit } else { GLASS }.into()),
            border: Border {
                color: edge,
                width: 1.0,
                radius: CHIP_RADIUS.into(),
            },
            ..Default::default()
        });
    let face = key_button(label, Color::WHITE, CHIP_RADIUS, Some(message), face);
    tooltip(face, controls::tip(theme, label), tooltip::Position::Top)
        .gap(6)
        .into()
}

/// A round button over video, as the tiles' and the picture in picture's
/// `IconButton`s: 32 px of glass, its icon in white, its label in a
/// tooltip.
pub fn glass_button<'a, M: Clone + 'a>(
    look: Look<'a>,
    icon: Icon,
    label: &'static str,
    message: M,
) -> Element<'a, M> {
    let theme = look.theme;
    let lit = crate::theme::mix(GLASS, theme.overlay, 0.9);
    let face = button(look.glyph(icon, 20, Color::WHITE).boxed(BUTTON))
        .padding(0)
        .width(BUTTON)
        .height(BUTTON)
        .on_press(message.clone())
        .style(move |_, status| button::Style {
            background: Some(if lights(status) { lit } else { GLASS }.into()),
            border: Border::default().rounded(BUTTON / 2.0),
            ..Default::default()
        });
    let face = key_button(label, Color::WHITE, BUTTON / 2.0, Some(message), face);
    tooltip(face, controls::tip(theme, label), tooltip::Position::Top)
        .gap(6)
        .into()
}

/// A pill on a tile, as "Watch stream" (in the danger colour) and
/// "Starting camera..." (on glass).
pub fn pill<'a, M: Clone + 'a>(label: &'a str, ground: Color, ink: Color) -> Element<'a, M> {
    container(text(label).size(14).font(BOLD).color(ink))
        .padding([0, 10])
        .height(26)
        .align_y(Alignment::Center)
        .style(move |_| rounded(ground, 13))
        .into()
}

/// A note in the middle of a black tile, under an icon, as a stream not yet
/// showing says what it waits for.
pub fn note<'a, M: Clone + 'a>(
    look: Look<'a>,
    icon: Option<Icon>,
    words: impl text::IntoFragment<'a>,
) -> Element<'a, M> {
    let mut column = iced::widget::column![]
        .spacing(10)
        .align_x(Alignment::Center);
    if let Some(icon) = icon {
        column = column.push(look.glyph(icon, 30, NOTE));
    }
    column = column.push(text(words).size(14).color(NOTE).align_x(Alignment::Center));
    container(column)
        .padding([0, 16])
        .center(Length::Fill)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::widget::Tree;
    use iced::widget::Space;

    /// A tree's shape: each widget's kind of state and what it holds.
    fn shape(tree: &Tree) -> String {
        let inner: Vec<String> = tree.children.iter().map(shape).collect();
        format!("{:?}[{}]", tree.tag, inner.join(","))
    }

    fn themed(speaking: bool) -> String {
        let tile: Element<'static, ()> = Tile::new(Size::new(320.0, 180.0), Space::new(), None)
            .gradient(Color::from_rgb8(0xfe, 0x26, 0x00), Color::BLACK)
            .ring(speaking.then_some(Color::from_rgb8(0x23, 0xa5, 0x5a)))
            .into();
        shape(&Tree::new(&tile))
    }

    fn lit(speaking: bool) -> String {
        let ring = (
            Color::from_rgb8(0xff, 0x40, 0x40),
            Color::from_rgb8(0x40, 0x40, 0xff),
        );
        let tile: Element<'static, ()> = Tile::new(Size::new(320.0, 180.0), Space::new(), None)
            .gradient(Color::from_rgb8(0xfe, 0x26, 0x00), Color::BLACK)
            .ring_gradient(speaking.then_some(ring))
            .into();
        shape(&Tree::new(&tile))
    }

    /// A lamp is asked each time it's read; without one, a ring is lit.
    #[test]
    fn a_lamp_is_read_as_it_is_drawn() {
        let on = std::rc::Rc::new(std::cell::Cell::new(false));
        let read = std::rc::Rc::clone(&on);
        let lamp = Lamp::new(move || read.get());
        assert!(!lamp.lit());
        on.set(true);
        assert!(lamp.lit());
        assert!(Lamp::default().lit());
    }

    /// Someone starts and stops speaking: their ring, its glow and their
    /// name are painted again, and nothing else of the window is, their ring
    /// in one colour or two.
    #[test]
    fn who_speaks_redraws_only_the_rings() {
        use crate::widgets::parts::rehearsal::Rehearsal;
        use iced::window::RedrawRequest;
        use std::{cell::Cell, rc::Rc};

        crate::testing::install_fonts();
        let green = Color::from_rgb8(0x23, 0xa5, 0x5a);
        // Whether they speak, and whether all that asked was painted alone.
        let (on, alone) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(true)));
        let view = |bottom: Color| {
            let (read, only) = (Rc::clone(&on), Rc::clone(&alone));
            let lamp = Lamp::told(move |alone| {
                only.set(only.get() && alone);
                read.get()
            });
            let ring = Ring::new(2.0, 11.0, Some((green, bottom))).lamp(lamp.clone());
            let glow = Glow::round((green, bottom), 22.0, 11.0, lamp.clone());
            let name = crate::elide::elide("Sam").lit(lamp, Color::WHITE);
            let face: Element<'static, ()> = iced::widget::column![
                container(glow).width(22).height(22),
                container(ring).width(22).height(22),
                name.color(Color::BLACK),
            ]
            .into();
            face
        };
        let size = Size::new(200.0, 100.0);
        let mut window = Rehearsal::default();
        let quiet = window.draws(view(green), size, None);
        assert_eq!((quiet.whole, quiet.parts), (RedrawRequest::Wait, None));
        for speaks in [true, false, true] {
            on.set(speaks);
            let (new, next) = window.frame(quiet.now).expect("no whole frame");
            assert_eq!((new.len(), next), (3, None), "ring, glow and name");
            let (new, _) = window.frame(quiet.now).expect("no whole frame");
            assert!(new.is_empty(), "once");
        }
        assert!(alone.get(), "none has the window drawn whole");

        // A ring in two colours too: eight bands (four at its top, four at
        // its foot), all of it round at this size.
        on.set(false);
        let quiet = window.draws(view(Color::WHITE), size, None);
        assert_eq!((quiet.whole, quiet.parts), (RedrawRequest::Wait, None));
        for speaks in [true, false, true] {
            on.set(speaks);
            let (new, next) = window.frame(quiet.now).expect("no whole frame");
            assert_eq!((new.len(), next), (8 + 2, None), "bands, glow and name");
        }
        assert!(alone.get(), "none has the window drawn whole");
    }

    /// A tile's ring in two colours has straight sides too: they light and go
    /// out in their place, as the gradients they are.
    #[test]
    fn a_ring_in_two_colours_lights_its_sides_alone() {
        use crate::widgets::parts::rehearsal::Rehearsal;
        use std::{cell::Cell, rc::Rc};

        let on = Rc::new(Cell::new(false));
        let read = Rc::clone(&on);
        let ring = Ring::new(2.0, 8.0, Some((Color::WHITE, Color::BLACK)))
            .lamp(Lamp::told(move |_| read.get()));
        let tile: Element<'static, ()> = container(ring).width(160).height(90).into();
        let mut window = Rehearsal::default();
        let quiet = window.draws(tile, Size::new(200.0, 100.0), None);
        let sides = |new: &[std::sync::Arc<[Shape]>]| {
            new.iter()
                .flat_map(|shapes| shapes.iter())
                .filter(|shape| matches!(shape, Shape::Quad(_, iced::Background::Gradient(_))))
                .cloned()
                .collect::<Vec<_>>()
        };
        let mut seen = Vec::new();
        for speaks in [true, false] {
            on.set(speaks);
            let (new, _) = window.frame(quiet.now).expect("no whole frame");
            // Three bands at each end, and the two sides.
            assert_eq!(new.len(), 3 + 3 + 2);
            seen.push(sides(&new));
        }
        assert_eq!(seen[0].len(), 2);
        assert!(seen[0] != seen[1], "lit, then not");
    }

    /// A themed tile keeps its shape as its person starts and stops
    /// speaking, many times a second: only its ring and glow change, and
    /// what it holds keeps its state.
    #[test]
    fn a_themed_tile_keeps_its_shape_as_they_speak_and_stop() {
        assert_eq!(themed(true), themed(false));
        assert_eq!(lit(true), lit(false), "a ring in two colours too");
        assert_eq!(themed(true), lit(true));
    }
}
