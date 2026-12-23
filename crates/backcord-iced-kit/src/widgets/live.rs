//! What moves while the view stays as it was built: a meter's level and a
//! clock, read as they're drawn and drawn again on a timer of their own
//! while they show. Neither sends a message, so iced builds and lays out
//! nothing anew for them; tiny-skia repaints only what changed.

use std::time::Duration;

use iced::{
    Color, Element, Font, Length, Pixels, Rectangle, Size, Theme,
    advanced::{
        Layout, Shell, Widget,
        graphics::text::Paragraph,
        layout, mouse, renderer,
        text::{self, LineHeight, Paragraph as _, Renderer as _, Shaping, Wrapping},
        widget::{Operation, Tree, tree},
    },
    window,
};

use super::Renderer;
use crate::fonts::REGULAR;

/// Game Mode is on: a game runs and BACKCORD isn't in front.
static GAME_MODE: crate::shared::Shared<bool> = crate::shared::Shared::<bool>::new(false);
/// The shortest wait between the timed redraws while Game Mode is on.
const GAME_FRAME: Duration = Duration::from_millis(250);

/// Turns Game Mode's slower redraws on or off.
pub fn set_game_mode(on: bool) {
    GAME_MODE.store(on);
}

/// Whether Game Mode's slower redraws are on.
pub fn game_mode() -> bool {
    GAME_MODE.load()
}

/// How long what redraws on a timer waits for its next frame: `every`, or
/// no less than [`GAME_FRAME`] while Game Mode is on, so meters, clocks
/// and glows ask for a few frames a second rather than dozens.
pub fn paced(every: Duration) -> Duration {
    if GAME_MODE.load() {
        every.max(GAME_FRAME)
    } else {
        every
    }
}

/// What paints a [`Gauge`] into its bounds.
type Paint<'a> = dyn Fn(&mut Renderer, Rectangle) + 'a;

/// A box of its own size painted from what it reads as it's drawn (a
/// meter's level), drawn again every `every` while it shows.
pub struct Gauge<'a> {
    paint: Box<Paint<'a>>,
    every: Duration,
    /// Drawn every `every` in Game Mode too ([`Gauge::steady`]).
    steady: bool,
    width: Length,
    height: Length,
}

/// A [`Gauge`] that `paint`s its bounds, again every `every`.
pub fn gauge<'a>(every: Duration, paint: impl Fn(&mut Renderer, Rectangle) + 'a) -> Gauge<'a> {
    Gauge {
        paint: Box::new(paint),
        every,
        steady: false,
        width: Length::Fill,
        height: Length::Shrink,
    }
}

impl Gauge<'_> {
    /// Drawn every `every` even while Game Mode slows the rest
    /// ([`paced`]): for what someone is watching live, as the mic test's
    /// meter while they speak with the window behind another.
    pub fn steady(mut self) -> Self {
        self.steady = true;
        self
    }

    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }

    pub fn height(mut self, height: impl Into<Length>) -> Self {
        self.height = height.into();
        self
    }
}

impl<M> Widget<M, Theme, Renderer> for Gauge<'_> {
    fn size(&self) -> Size<Length> {
        Size::new(self.width, self.height)
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, self.width, self.height)
    }

    fn update(
        &mut self,
        _tree: &mut Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn iced::advanced::Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        // Scrolled out of view it asks for no frames; the scroll that
        // brings it back draws one, which starts them again.
        if let iced::Event::Window(window::Event::RedrawRequested(now)) = event
            && viewport.intersects(&layout.bounds())
        {
            let every = if self.steady {
                self.every
            } else {
                paced(self.every)
            };
            shell.request_redraw_at(*now + every);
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
        (self.paint)(renderer, layout.bounds());
    }
}

impl<'a, M: 'a> From<Gauge<'a>> for Element<'a, M> {
    fn from(gauge: Gauge<'a>) -> Self {
        Element::new(gauge)
    }
}

/// A line of text that changes on its own, as a clock does: what `read`
/// says, read again every `every` while it shows, in a colour that may be
/// read too. It's as wide as its text; a text of another width lays the
/// window out again, with no message, unless it has room to spare
/// ([`LiveText::room_for`]).
pub struct LiveText<'a> {
    read: Box<dyn Fn() -> String + 'a>,
    /// What it keeps room for, at the least.
    room: Option<&'a str>,
    every: Duration,
    size: f32,
    font: Font,
    color: Color,
    ink: Option<Box<dyn Fn() -> Color + 'a>>,
    line_height: LineHeight,
}

/// A [`LiveText`] showing what `read` says, read again each `every`.
pub fn live_text<'a>(every: Duration, read: impl Fn() -> String + 'a) -> LiveText<'a> {
    LiveText {
        read: Box::new(read),
        room: None,
        every,
        size: 14.0,
        font: REGULAR,
        color: Color::WHITE,
        ink: None,
        line_height: LineHeight::default(),
    }
}

impl<'a> LiveText<'a> {
    /// Its colour as it's drawn, read then.
    pub fn ink(mut self, ink: impl Fn() -> Color + 'a) -> Self {
        self.ink = Some(Box::new(ink));
        self
    }

    /// As wide as `widest` at the least, its text at the right end: what
    /// it reads changes with nothing laid out again.
    pub fn room_for(mut self, widest: &'a str) -> Self {
        self.room = Some(widest);
        self
    }

    pub fn size(mut self, size: impl Into<Pixels>) -> Self {
        self.size = size.into().0;
        self
    }

    pub fn font(mut self, font: Font) -> Self {
        self.font = font;
        self
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// Its line's height, in pixels; iced's 1.3 of the size without.
    pub fn line_height(mut self, height: f32) -> Self {
        self.line_height = LineHeight::Absolute(Pixels(height));
        self
    }

    fn paragraph(&self, content: &str) -> Paragraph {
        Paragraph::with_text(text::Text {
            content,
            bounds: Size::new(f32::INFINITY, f32::INFINITY),
            size: Pixels(self.size),
            line_height: self.line_height,
            font: self.font,
            align_x: text::Alignment::Default,
            align_y: iced::alignment::Vertical::Top,
            shaping: Shaping::Advanced,
            wrapping: Wrapping::None,
        })
    }
}

/// What the text shows, as last shaped, and how.
#[derive(Default)]
struct Shown {
    content: String,
    paragraph: Option<Paragraph>,
    /// The width it keeps ([`LiveText::room_for`]), and for what.
    room: f32,
    room_for: Option<String>,
    /// The size, line height, font and fonts' version it was shaped with.
    shaped: Option<(
        f32,
        text::LineHeight,
        Font,
        iced::advanced::graphics::text::Version,
    )>,
}

impl<M> Widget<M, Theme, Renderer> for LiveText<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Shown>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Shown::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let shown = tree.state.downcast_mut::<Shown>();
        // Shaped anew only when what it says or how changed with the view;
        // a view built again with the same keeps its shape.
        let content = (self.read)();
        let version = iced::advanced::graphics::text::font_system()
            .read()
            .expect("font system")
            .version();
        let how = Some((self.size, self.line_height, self.font, version));
        if content != shown.content || shown.shaped != how || shown.paragraph.is_none() {
            shown.paragraph = Some(self.paragraph(&content));
            shown.content = content;
        }
        if shown.shaped != how || shown.room_for.as_deref() != self.room {
            shown.room = self
                .room
                .map_or(0.0, |widest| self.paragraph(widest).min_bounds().width);
            shown.room_for = self.room.map(str::to_owned);
        }
        shown.shaped = how;
        let mut size = shown
            .paragraph
            .as_ref()
            .map_or(Size::ZERO, |paragraph| paragraph.min_bounds());
        size.width = size.width.max(shown.room);
        layout::Node::new(limits.resolve(Length::Shrink, Length::Shrink, size))
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn iced::advanced::Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        let iced::Event::Window(window::Event::RedrawRequested(now)) = event else {
            return;
        };
        let shown = tree.state.downcast_mut::<Shown>();
        // Scrolled out of view it rests; the scroll that brings it back
        // draws a frame, which reads it again. One with nothing to say has
        // no bounds to tell by, so it goes on being read.
        if !shown.content.is_empty() && !viewport.intersects(&layout.bounds()) {
            return;
        }
        shell.request_redraw_at(*now + paced(self.every));
        let content = (self.read)();
        if content == shown.content {
            return;
        }
        let before = shown
            .paragraph
            .as_ref()
            .map_or(0.0, |paragraph| paragraph.min_bounds().width);
        let paragraph = self.paragraph(&content);
        let room = shown.room;
        let wider = (paragraph.min_bounds().width.max(room) - before.max(room)).abs() > 0.01;
        shown.content = content;
        shown.paragraph = Some(paragraph);
        if wider {
            shell.invalidate_layout();
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let shown = tree.state.downcast_ref::<Shown>();
        let Some(paragraph) = &shown.paragraph else {
            return;
        };
        let bounds = layout.bounds();
        // At the right end of the room it keeps.
        let spare = if self.room.is_some() {
            (bounds.width - paragraph.min_bounds().width).max(0.0)
        } else {
            0.0
        };
        renderer.fill_paragraph(
            paragraph,
            bounds.position() + iced::Vector::new(spare, 0.0),
            self.ink.as_ref().map_or(self.color, |ink| ink()),
            bounds.intersection(viewport).unwrap_or(bounds),
        );
    }

    /// What it shows, for operations that look for text.
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let shown = tree.state.downcast_ref::<Shown>();
        operation.text(None, layout.bounds(), &shown.content);
    }
}

impl<'a, M: 'a> From<LiveText<'a>> for Element<'a, M> {
    fn from(text: LiveText<'a>) -> Self {
        Element::new(text)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use iced::{Settings, Size, window};
    use iced_test::Simulator;

    use super::live_text;

    #[test]
    fn a_live_text_shows_what_it_reads_as_the_window_redraws() {
        let count = Cell::new(9);
        let line = live_text(std::time::Duration::from_secs(1), || {
            count.get().to_string()
        });
        let mut ui = Simulator::<crate::testing::Message>::with_size(
            Settings::default(),
            Size::new(200.0, 50.0),
            line,
        );
        assert!(ui.find("9").is_ok());
        // No new view: the next redraw reads it again, wider and all.
        count.set(10);
        let redraw = iced::Event::Window(window::Event::RedrawRequested(std::time::Instant::now()));
        let _ = ui.simulate([redraw]);
        assert!(ui.find("10").is_ok(), "read again as it's drawn");
        assert!(ui.find("9").is_err());
    }

    #[test]
    fn a_live_text_with_room_to_spare_keeps_its_width() {
        let count = Cell::new(9);
        let line = live_text(std::time::Duration::from_secs(1), || {
            count.get().to_string()
        })
        .room_for("1000");
        let mut ui = Simulator::<crate::testing::Message>::with_size(
            Settings::default(),
            Size::new(200.0, 50.0),
            iced::widget::row![line, iced::widget::text("after")],
        );
        let after = |ui: &mut Simulator<'_, crate::testing::Message>| {
            let found = ui.find("after").expect("the text beside");
            found.visible_bounds().expect("in view").x
        };
        let before = after(&mut ui);
        count.set(100);
        let redraw = iced::Event::Window(window::Event::RedrawRequested(std::time::Instant::now()));
        let _ = ui.simulate([redraw]);
        assert!(ui.find("100").is_ok(), "read again");
        assert!((after(&mut ui) - before).abs() < 0.01, "nothing moved");
    }

    #[test]
    fn a_live_text_scrolled_out_of_view_rests() {
        let reads = Cell::new(0);
        let line = live_text(std::time::Duration::from_secs(1), || {
            reads.set(reads.get() + 1);
            "0:42".to_owned()
        });
        let list = iced::widget::scrollable(iced::widget::column![
            iced::widget::Space::new().height(500.0),
            line
        ])
        .height(50.0);
        let mut ui = Simulator::<crate::testing::Message>::with_size(
            Settings::default(),
            Size::new(200.0, 50.0),
            list,
        );
        let before = reads.get();
        let redraw = iced::Event::Window(window::Event::RedrawRequested(std::time::Instant::now()));
        let _ = ui.simulate([redraw]);
        assert_eq!(reads.get(), before, "nothing of it shows");
    }
}
