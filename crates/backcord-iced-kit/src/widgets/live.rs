//! What moves while the view stays as it was built: a meter's level and a
//! clock, read as they're drawn and drawn again while they show: a clock on
//! a timer of its own or as it's told ([`told_text`]), what moves
//! ([`each_frame`]) with every frame of the screen. None sends a message, so iced builds and lays out nothing anew
//! for them; tiny-skia repaints only what changed.

use std::{
    borrow::Cow,
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use iced::{
    Color, Element, Font, Length, Pixels, Point, Rectangle, Size, Theme,
    advanced::{
        Layout, Shell, Widget,
        graphics::text::Paragraph,
        layout, mouse, renderer,
        text::{self, LineHeight, Paragraph as _, Renderer as _, Shaping, Wrapping},
        widget::{Operation, Tree, tree},
    },
    window,
};
use iced_wgpu::{ghost::Held, swap::Shape};

use super::{
    Renderer,
    motion::{draw_time, goes_on, next_frame, redraw, reduce_motion},
};
use crate::fonts::REGULAR;

pub mod parts;

/// Game Mode is on: a game runs and BACKCORD isn't in front.
static GAME_MODE: crate::shared::Shared<bool> = crate::shared::Shared::<bool>::new(false);
/// The shortest wait between the timed redraws while Game Mode is on.
const GAME_FRAME: Duration = Duration::from_millis(250);

/// Battery mode spares the battery now: it's on, and the computer runs on
/// its battery.
static SPARING: crate::shared::Shared<bool> = crate::shared::Shared::<bool>::new(false);
/// The shortest wait between the frames of what only decorates while
/// Battery mode spares the battery: thirty a second.
const SPARED_FRAME: Duration = Duration::from_nanos(1_000_000_000 / 30);

/// Has what only decorates move at fewer frames a second, or at all of them.
pub fn set_sparing(on: bool) {
    SPARING.store(on);
}

/// Whether what only decorates moves at fewer frames a second.
pub fn sparing() -> bool {
    SPARING.load()
}

/// How long a decoration waits for its next frame: `every`, or no less than
/// [`SPARED_FRAME`] while Battery mode spares the battery.
pub fn spared(every: Duration) -> Duration {
    if sparing() {
        every.max(SPARED_FRAME)
    } else {
        every
    }
}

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

/// Asks, at a redraw, for the next frame of what moves all the while it
/// shows (a fire, colours that run): the screen's own next one, so it moves
/// as evenly at 60 as at 240 Hz, where a timer beats against the screen's
/// pace; or one each [`GAME_FRAME`] while Game Mode is on, and each
/// [`SPARED_FRAME`] while Battery mode spares the battery.
#[track_caller]
pub fn each_frame<M>(shell: &mut Shell<'_, M>, event: &iced::Event) {
    let iced::Event::Window(window::Event::RedrawRequested(now)) = event else {
        return;
    };
    if game_mode() {
        shell.request_redraw_at(*now + GAME_FRAME);
    } else if sparing() {
        redraw(event);
        shell.request_redraw_at(*now + SPARED_FRAME);
    } else {
        go_on(shell, event);
    }
}

/// [`each_frame`], for the part of the window of `key` alone where it can
/// be ([`parts`]).
#[track_caller]
pub fn each_part_frame<M>(key: &parts::Key, shell: &mut Shell<'_, M>, event: &iced::Event) {
    if let iced::Event::Window(window::Event::RedrawRequested(now)) = event
        && parts::alone()
    {
        let (_, due) = part_frame(*now);
        parts::asks(key, shell, *now, window::RedrawRequest::At(due));
    } else {
        each_frame(shell, event);
    }
}

/// The time to paint a part at that asked through [`each_part_frame`], at
/// the redraw of `now`: on the animations' own clock, which hears of the
/// frame here, as no widget does. And when it's painted next.
pub fn part_frame(now: Instant) -> (Instant, Instant) {
    if game_mode() {
        return (draw_time(), now + GAME_FRAME);
    }
    let event = iced::Event::Window(window::Event::RedrawRequested(now));
    if sparing() {
        redraw(&event);
        return (draw_time(), now + SPARED_FRAME);
    }
    // The clock hears of this frame before the next is asked for.
    redraw(&event);
    goes_on();
    (draw_time(), now)
}

/// Asks, at a redraw, for the screen's next frame, for what moves outside
/// the widgets here: on the animations' own clock
/// ([`super::motion::frame_time`]).
#[track_caller]
pub(crate) fn go_on<M>(shell: &mut Shell<'_, M>, event: &iced::Event) {
    // The clock hears of this frame before it's asked for the next.
    redraw(event);
    next_frame(shell, event);
}

/// Draws into the bounds given.
type Drawing<'a> = dyn Fn(&mut Renderer, Rectangle) + 'a;

/// What paints a [`Gauge`] into its bounds.
enum Paint<'a> {
    /// Drawing there.
    Drawn(Box<Drawing<'a>>),
    /// As a part that's painted again alone, by how it's painted there.
    Part(Box<dyn Fn(Rectangle) -> parts::Paint + 'a>),
}

/// A gauge drawn again sooner than this moves, rather than ticks: it's
/// drawn with every frame of the screen.
const MOVES: Duration = Duration::from_millis(100);

/// A box of its own size painted from what it reads as it's drawn (a
/// meter's level), drawn again every `every` while it shows; one that
/// moves (an `every` under a tenth of a second), with every frame of the
/// screen, unless Reduce Motion or Game Mode holds it to its timer.
pub struct Gauge<'a> {
    paint: Paint<'a>,
    every: Duration,
    /// Drawn every `every` in Game Mode too ([`Gauge::steady`]).
    steady: bool,
    /// Never with every frame, however short its wait ([`Gauge::timed`]).
    timed: bool,
    /// Not drawn again by itself ([`Gauge::held`]).
    held: bool,
    /// Where in the sources it's made, for what it costs ([`parts::cost`]).
    who: &'static str,
    width: Length,
    height: Length,
}

/// A [`Gauge`] that `paint`s its bounds, again every `every`.
#[track_caller]
pub fn gauge<'a>(every: Duration, paint: impl Fn(&mut Renderer, Rectangle) + 'a) -> Gauge<'a> {
    gauge_of(every, Paint::Drawn(Box::new(paint)))
}

/// A [`Gauge`] whose frames draw nothing else of the window ([`parts`]):
/// `paint` gives how it's painted in its bounds, due again when that says.
#[track_caller]
pub fn part_gauge<'a>(
    every: Duration,
    paint: impl Fn(Rectangle) -> parts::Paint + 'a,
) -> Gauge<'a> {
    gauge_of(every, Paint::Part(Box::new(paint)))
}

/// When a [`part_gauge`] painted at `now` is due again: with the screen's next
/// frame for one that moves, as a [`gauge`] of the same `every` is, else
/// after it.
pub fn gauge_due(now: Instant, every: Duration) -> Instant {
    let every = paced(every);
    if every < MOVES && !reduce_motion() {
        now
    } else {
        now + every
    }
}

#[track_caller]
fn gauge_of(every: Duration, paint: Paint<'_>) -> Gauge<'_> {
    Gauge {
        paint,
        every,
        steady: false,
        timed: false,
        held: false,
        who: std::panic::Location::caller().file(),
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

    /// Drawn each `every` and no more, even one that moves: for what
    /// changes so softly that every frame of the screen would be waste. A
    /// redraw something else asked for in between shows it as it was.
    pub fn timed(mut self) -> Self {
        self.timed = true;
        self
    }

    /// Holds still while `held`, asking for no frame.
    pub fn held(mut self, held: bool) -> Self {
        self.held = held;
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

/// What a [`Gauge`] keeps between redraws.
#[derive(Default)]
struct Beat {
    key: parts::Key,
    /// When a [`Gauge::timed`] one last changed.
    at: Option<Instant>,
}

impl Beat {
    /// At a redraw of `now`, when it changes next: `every` after it last
    /// did, or after now if that has come.
    fn next(&mut self, now: Instant, every: Duration) -> Instant {
        let at = match self.at {
            Some(at) if now < at + every => at,
            _ => now,
        };
        self.at = Some(at);
        at + every
    }
}

impl<M> Widget<M, Theme, Renderer> for Gauge<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Beat>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Beat::default())
    }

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
        tree: &mut Tree,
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
            && !self.held
        {
            let every = if self.steady {
                self.every
            } else {
                paced(self.every)
            };
            let moves = every < MOVES && !self.timed && !reduce_motion();
            match &self.paint {
                Paint::Part(_) => {
                    let beat = tree.state.downcast_mut::<Beat>();
                    let due = if moves {
                        *now
                    } else if self.timed && !parts::alone() {
                        beat.next(*now, every)
                    } else {
                        *now + every
                    };
                    let key = &beat.key;
                    let due = window::RedrawRequest::At(due);
                    // A clock's shows all it reads: nothing has the window
                    // drawn whole now and then for it.
                    if every < MOVES {
                        parts::asks(key, shell, *now, due);
                    } else {
                        parts::ticks(key, shell, *now, due);
                    }
                }
                Paint::Drawn(_) if moves => go_on(shell, event),
                Paint::Drawn(_) => shell.request_redraw_at(*now + every),
            }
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
        _viewport: &Rectangle,
    ) {
        match &self.paint {
            Paint::Drawn(paint) => paint(renderer, layout.bounds()),
            Paint::Part(paint) => {
                let paint = paint(layout.bounds());
                let Beat { key, at } = tree.state.downcast_ref::<Beat>();
                // One painted alone keeps its own time.
                let at = at.filter(|_| self.timed && !parts::drawn_alone(key));
                let shapes = paint(at.unwrap_or_else(Instant::now)).shapes;
                parts::draw_as(self.who, key, renderer, shapes, || paint);
            }
        }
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
    read: Read<'a>,
    /// What it keeps room for, at the least.
    room: Option<&'a str>,
    /// It keeps room for as many figures as it shows, whichever they are
    /// ([`LiveText::figures`]).
    figures: bool,
    /// Its text is at the left end of that room ([`LiveText::leading`]).
    leads: bool,
    /// It takes all the width there is ([`LiveText::filling`]), with this
    /// share of what it spares before it.
    fills: Option<f32>,
    /// None for one that's told ([`told_text`]).
    every: Option<Duration>,
    size: f32,
    font: Font,
    color: Color,
    ink: Option<Ink<'a>>,
    line_height: LineHeight,
}

/// The colour a [`LiveText`] reads.
enum Ink<'a> {
    /// As the window is redrawn whole.
    Whole(Box<dyn Fn() -> Color + 'a>),
    /// With the words of its part.
    Part(Rc<dyn Fn() -> Color>),
}

/// What a [`LiveText`] reads.
enum Read<'a> {
    /// As the window is redrawn whole.
    Whole(Box<dyn Fn() -> String + 'a>),
    /// As a part that's painted again alone.
    Part(Rc<dyn Fn() -> String>),
}

impl Read<'_> {
    fn now(&self) -> String {
        match self {
            Read::Whole(read) => read(),
            Read::Part(read) => read(),
        }
    }
}

/// A [`LiveText`] showing what `read` says, read again each `every`.
pub fn live_text<'a>(every: Duration, read: impl Fn() -> String + 'a) -> LiveText<'a> {
    text_of(Some(every), Read::Whole(Box::new(read)))
}

/// A [`live_text`] whose new words draw nothing else of the window, and the
/// same ones nothing at all ([`parts`]); words of another width still lay the
/// window out again.
pub fn part_text<'a>(every: Duration, read: impl Fn() -> String + 'static) -> LiveText<'a> {
    text_of(Some(every), Read::Part(Rc::new(read)))
}

/// A [`part_text`] that asks for no redraw by itself: whoever changes what
/// `read` says has the window redrawn, for its pictures alone
/// (`iced_runtime::pictures::Ask`).
pub fn told_text<'a>(read: impl Fn() -> String + 'static) -> LiveText<'a> {
    text_of(None, Read::Part(Rc::new(read)))
}

fn text_of(every: Option<Duration>, read: Read<'_>) -> LiveText<'_> {
    LiveText {
        read,
        room: None,
        figures: false,
        leads: false,
        fills: None,
        every,
        size: 14.0,
        font: REGULAR,
        color: Color::WHITE,
        ink: None,
        line_height: LineHeight::default(),
    }
}

impl<'a> LiveText<'a> {
    /// Its colour as it's drawn, read then, with the whole window.
    pub fn ink(mut self, ink: impl Fn() -> Color + 'a) -> Self {
        self.ink = Some(Ink::Whole(Box::new(ink)));
        self
    }

    /// [`LiveText::ink`], read with the words of a [`part_text`], which
    /// stays a part.
    pub fn part_ink(mut self, ink: impl Fn() -> Color + 'static) -> Self {
        self.ink = Some(Ink::Part(Rc::new(ink)));
        self
    }

    /// As wide as `widest` at the least, its text at the right end: what
    /// it reads changes with nothing laid out again.
    pub fn room_for(mut self, widest: &'a str) -> Self {
        self.room = Some(widest);
        self
    }

    /// As wide as its text with the widest figure for each of its own, its
    /// text at the right end: a clock that goes on has nothing laid out
    /// again until it has a figure more, though a 1 is narrower than a 0.
    pub fn figures(mut self) -> Self {
        self.figures = true;
        self
    }

    /// At the left end of the room it keeps, not the right: what comes after
    /// it stays where it is.
    pub fn leading(mut self) -> Self {
        self.leads = true;
        self
    }

    /// As wide as it may be, with `share` of the room it spares before its
    /// text (none has it at the left, a half in the middle): its words
    /// change with nothing laid out again, whatever their width.
    pub fn filling(mut self, share: f32) -> Self {
        self.fills = Some(share);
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
        shaped(content, self.size, self.line_height, self.font)
    }

    fn width(&self) -> Length {
        if self.fills.is_some() {
            Length::Fill
        } else {
            Length::Shrink
        }
    }

    /// The share of the room it spares that's before its text.
    fn share(&self) -> f32 {
        let end = if (self.room.is_some() || self.figures) && !self.leads {
            1.0
        } else {
            0.0
        };
        self.fills.unwrap_or(end)
    }

    /// What it keeps room for as it says `content`: what it was given, or
    /// its figures, each as a 0.
    fn keeps(&self, content: &str) -> Option<Cow<'a, str>> {
        if self.figures {
            let zero = |c: char| if c.is_ascii_digit() { '0' } else { c };
            return Some(Cow::Owned(content.chars().map(zero).collect()));
        }
        self.room.map(Cow::Borrowed)
    }

    /// How wide `kept` ([`LiveText::keeps`]) is, shaped `how`.
    fn room(&self, kept: &str, how: How) -> f32 {
        let width = |content: &str| self.paragraph(content).min_bounds().width;
        if !self.figures {
            return width(kept);
        }
        let known = FIGURES.with_borrow(|figures| {
            let same = figures
                .iter()
                .find(|(shaped, said, _)| *shaped == how && said == kept);
            same.map(|(.., room)| *room)
        });
        if let Some(room) = known {
            return room;
        }
        let room = ('1'..='9')
            .map(|figure| width(&kept.replace('0', figure.encode_utf8(&mut [0; 4]))))
            .fold(width(kept), f32::max);
        FIGURES.with_borrow_mut(|figures| {
            // More kinds of clocks than a window shows.
            if figures.len() >= 32 {
                figures.clear();
            }
            figures.push((how, kept.to_owned(), room));
        });
        room
    }

    /// What it reads as a part painted alone; none for one drawn with the
    /// window, as one whose colour is read is.
    fn part(&self) -> Option<&Rc<dyn Fn() -> String>> {
        match &self.read {
            Read::Part(read) if !matches!(self.ink, Some(Ink::Whole(_))) => Some(read),
            _ => None,
        }
    }

    /// How its part is painted from now on, showing `content` as `shape` in
    /// `bounds`: shaped anew only for other words. `room` is the width it
    /// keeps, and `width` the laid out words'.
    fn paint(
        &self,
        read: Rc<dyn Fn() -> String>,
        (content, shape): (String, Shape),
        (room, width): (f32, f32),
        (bounds, clip): (Rectangle, Rectangle),
    ) -> parts::Paint {
        let (size, line_height, font) = (self.size, self.line_height, self.font);
        let (color, every, share) = (self.color, self.every, self.share());
        let fills = self.fills.is_some();
        let ink = match &self.ink {
            Some(Ink::Part(ink)) => Some(Rc::clone(ink)),
            _ => None,
        };
        let last = RefCell::new((content, shape));
        Rc::new(move |now| {
            let content = read();
            let color = ink.as_ref().map_or(color, |ink| ink());
            let mut last = last.borrow_mut();
            if content != last.0 {
                let paragraph = shaped(&content, size, line_height, font);
                let new = paragraph.min_bounds().width;
                // The window is laid out again for it.
                if !fills && resized(width, new, room) {
                    return parts::Painted {
                        shapes: Vec::new(),
                        due: None,
                    };
                }
                let at = place(share, bounds, new);
                *last = (content, Shape::Text(Held::new(&paragraph), at, color, clip));
            } else if let Shape::Text(_, _, shown, _) = &mut last.1 {
                *shown = color;
            }
            parts::Painted {
                shapes: vec![last.1.clone()],
                due: Some(every.map_or(now, |every| now + paced(every))),
            }
        })
    }
}

/// Whether a text `new` wide takes another width than one `old` wide, both
/// `room` wide at the least.
fn resized(old: f32, new: f32, room: f32) -> bool {
    (new.max(room) - old.max(room)).abs() > 0.01
}

/// Where a text `width` wide goes in `bounds`, with `share` of the room it
/// spares before it.
fn place(share: f32, bounds: Rectangle, width: f32) -> Point {
    let spare = (bounds.width - width).max(0.0) * share;
    bounds.position() + iced::Vector::new(spare, 0.0)
}

/// `content` in one line.
fn shaped(content: &str, size: f32, line_height: LineHeight, font: Font) -> Paragraph {
    #[cfg(any(test, feature = "test-fixtures"))]
    parts::rehearsal::shaped();
    Paragraph::with_text(text::Text {
        content,
        bounds: Size::new(f32::INFINITY, f32::INFINITY),
        size: Pixels(size),
        line_height,
        font,
        align_x: text::Alignment::Default,
        align_y: iced::alignment::Vertical::Top,
        shaping: Shaping::Advanced,
        wrapping: Wrapping::None,
    })
}

/// The size, line height, font and fonts' version a text is shaped with.
type How = (
    f32,
    text::LineHeight,
    Font,
    iced::advanced::graphics::text::Version,
);

thread_local! {
    /// How wide the clocks' figures get ([`LiveText::figures`]): the clocks
    /// of a list's rows say as many, in one font.
    static FIGURES: RefCell<Vec<(How, String, f32)>> = const { RefCell::new(Vec::new()) };
}

/// What the text shows, as last shaped, and how.
#[derive(Default)]
struct Shown {
    key: parts::Key,
    content: String,
    paragraph: Option<Paragraph>,
    /// The width it keeps ([`LiveText::room_for`]), and for what.
    room: f32,
    room_for: Option<String>,
    shaped: Option<How>,
}

impl<M> Widget<M, Theme, Renderer> for LiveText<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Shown>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Shown::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.width(), Length::Shrink)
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
        let content = self.read.now();
        let version = iced::advanced::graphics::text::font_system()
            .read()
            .expect("font system")
            .version();
        let shapes: How = (self.size, self.line_height, self.font, version);
        let how = Some(shapes);
        if content != shown.content || shown.shaped != how || shown.paragraph.is_none() {
            shown.paragraph = Some(self.paragraph(&content));
            shown.content = content;
        }
        let kept = self.keeps(&shown.content);
        if shown.shaped != how || shown.room_for.as_deref() != kept.as_deref() {
            shown.room = kept.as_deref().map_or(0.0, |kept| self.room(kept, shapes));
            shown.room_for = kept.map(Cow::into_owned);
        }
        shown.shaped = how;
        let mut size = shown
            .paragraph
            .as_ref()
            .map_or(Size::ZERO, |paragraph| paragraph.min_bounds());
        size.width = size.width.max(shown.room);
        layout::Node::new(limits.resolve(self.width(), Length::Shrink, size))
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
        match self.every.map(|every| *now + paced(every)) {
            Some(due) if self.part().is_some() => {
                parts::ticks(&shown.key, shell, *now, window::RedrawRequest::At(due));
            }
            Some(due) => shell.request_redraw_at(due),
            None if self.part().is_some() => parts::told(&shown.key),
            None => {}
        }
        let content = self.read.now();
        if content == shown.content {
            return;
        }
        let before = shown
            .paragraph
            .as_ref()
            .map_or(0.0, |paragraph| paragraph.min_bounds().width);
        let paragraph = self.paragraph(&content);
        let wider =
            self.fills.is_none() && resized(before, paragraph.min_bounds().width, shown.room);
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
        let width = paragraph.min_bounds().width;
        let at = place(self.share(), bounds, width);
        let clip = bounds.intersection(viewport).unwrap_or(bounds);
        let color = match &self.ink {
            Some(Ink::Whole(ink)) => ink(),
            Some(Ink::Part(ink)) => ink(),
            None => self.color,
        };
        if let Some(read) = self.part() {
            let shape = Shape::Text(Held::new(paragraph), at, color, clip);
            parts::draw(&shown.key, renderer, vec![shape.clone()], || {
                self.paint(
                    read.clone(),
                    (shown.content.clone(), shape),
                    (shown.room, width),
                    (bounds, clip),
                )
            });
            return;
        }
        renderer.fill_paragraph(paragraph, at, color, clip);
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
    use std::{cell::Cell, rc::Rc, time::Instant};

    use iced::{
        Color, Element, Font, Pixels, Rectangle, Settings, Size,
        advanced::renderer::Headless as _,
        window::{self, RedrawRequest},
    };
    use iced_test::{
        Simulator,
        runtime::{
            UserInterface,
            user_interface::{Cache, State},
        },
    };

    use iced::advanced::text::Paragraph as _;
    use iced_wgpu::{
        ghost::Held,
        swap::{Shape, alike},
    };

    use super::{
        GAME_FRAME, SPARED_FRAME, gauge, live_text, part_gauge, part_text, parts, set_game_mode,
        set_sparing, spared, told_text,
    };
    use crate::{
        testing::Message,
        widgets::{flames, motion::set_reduce_motion},
    };

    /// The frame `element` asks for as the window redraws at `now`.
    fn asks(element: Element<'_, Message>, now: std::time::Instant) -> RedrawRequest {
        crate::testing::install_fonts();
        let mut renderer = iced_test::futures::futures::executor::block_on(iced::Renderer::new(
            Font::DEFAULT,
            Pixels(16.0),
            None,
        ))
        .expect("a headless renderer");
        let size = Size::new(200.0, 50.0);
        let mut ui = UserInterface::build(element, size, Cache::default(), &mut renderer);
        let (state, _) = ui.update(
            &[iced::Event::Window(window::Event::RedrawRequested(now))],
            iced::mouse::Cursor::Unavailable,
            &mut renderer,
            &mut iced::advanced::clipboard::Null,
            &mut Vec::new(),
        );
        match state {
            State::Updated { redraw_request, .. } => redraw_request,
            State::Outdated => panic!("laid out as it was"),
        }
    }

    /// What moves goes with the screen's own frames, at any rate, where a
    /// timer of so many milliseconds beats against them; what ticks, and
    /// all of it in Game Mode, waits for its timer.
    #[test]
    fn what_moves_is_drawn_with_every_frame_of_the_screen() {
        let ms = std::time::Duration::from_millis;
        let now = std::time::Instant::now();
        let meter = || gauge(ms(50), |_, _| {}).height(10);
        let burning = || {
            let flame = flames::Flame::new(flames::Tone::Rest, true);
            flames::flames(iced::widget::Space::new().width(40).height(30), flame)
        };
        let flowing = || {
            crate::elide::elide("Riley")
                .gradient(vec![Color::WHITE, Color::BLACK])
                .flowing(true)
        };
        assert_eq!(asks(meter().into(), now), RedrawRequest::NextFrame);
        assert_eq!(asks(burning(), now), RedrawRequest::NextFrame);
        assert_eq!(asks(flowing().into(), now), RedrawRequest::NextFrame);
        let clock = gauge(ms(1000), |_, _| {}).height(10);
        assert_eq!(asks(clock.into(), now), RedrawRequest::At(now + ms(1000)));
        set_reduce_motion(true);
        assert_eq!(asks(meter().into(), now), RedrawRequest::At(now + ms(50)));
        set_reduce_motion(false);
        set_game_mode(true);
        let slow = RedrawRequest::At(now + GAME_FRAME);
        assert_eq!(asks(meter().into(), now), slow);
        assert_eq!(asks(burning(), now), slow);
        assert_eq!(asks(flowing().into(), now), slow);
        let steady = meter().steady();
        assert_eq!(asks(steady.into(), now), RedrawRequest::NextFrame);
        set_game_mode(false);
    }

    /// Redraws that something else asked for, between a timed gauge's own,
    /// show it as it was and don't put its next one off.
    #[test]
    fn a_timed_gauge_keeps_its_beat_whatever_else_is_drawn() {
        let ms = std::time::Duration::from_millis;
        crate::testing::install_fonts();
        let mut renderer = iced_test::futures::futures::executor::block_on(iced::Renderer::new(
            Font::DEFAULT,
            Pixels(16.0),
            None,
        ))
        .expect("a headless renderer");
        let shown = Rc::new(std::cell::RefCell::new(Vec::new()));
        let size = Size::new(200.0, 50.0);
        let start = Instant::now();
        let mut cache = Cache::default();
        for (after, due) in [(0, 50), (6, 50), (48, 50), (53, 103), (60, 103), (400, 450)] {
            let shown = shown.clone();
            let glow: Element<'_, Message> = part_gauge(ms(50), move |_| -> parts::Paint {
                let shown = shown.clone();
                Rc::new(move |at| {
                    shown.borrow_mut().push(at);
                    parts::Painted {
                        shapes: Vec::new(),
                        due: None,
                    }
                })
            })
            .timed()
            .height(10)
            .into();
            let mut ui = UserInterface::build(glow, size, cache, &mut renderer);
            let redraw = window::Event::RedrawRequested(start + ms(after));
            let (state, _) = ui.update(
                &[iced::Event::Window(redraw)],
                iced::mouse::Cursor::Unavailable,
                &mut renderer,
                &mut iced::advanced::clipboard::Null,
                &mut Vec::new(),
            );
            let State::Updated { redraw_request, .. } = state else {
                panic!("laid out as it was");
            };
            assert_eq!(
                redraw_request,
                RedrawRequest::At(start + ms(due)),
                "at {after}"
            );
            let style = iced::advanced::renderer::Style {
                text_color: Color::WHITE,
            };
            let cursor = iced::mouse::Cursor::Unavailable;
            ui.draw(&mut renderer, &iced::Theme::Dark, &style, cursor);
            cache = ui.into_cache();
        }
        let shown: Vec<_> = shown
            .borrow()
            .iter()
            .map(|at| (*at - start).as_millis())
            .collect();
        assert_eq!(shown, [0, 0, 0, 53, 53, 400]);
    }

    /// Battery mode has decorations move at thirty frames a second, never
    /// none; a meter someone watches keeps the screen's.
    #[test]
    fn on_battery_decorations_move_at_fewer_frames() {
        let ms = std::time::Duration::from_millis;
        let now = std::time::Instant::now();
        let burning = || {
            let flame = flames::Flame::new(flames::Tone::Rest, true);
            flames::flames(iced::widget::Space::new().width(40).height(30), flame)
        };
        assert_eq!(spared(ms(1)), ms(1));
        set_sparing(true);
        assert_eq!(asks(burning(), now), RedrawRequest::At(now + SPARED_FRAME));
        let meter = gauge(ms(50), |_, _| {}).height(10);
        assert_eq!(asks(meter.into(), now), RedrawRequest::NextFrame);
        assert_eq!(spared(ms(1)), SPARED_FRAME);
        assert_eq!(spared(ms(100)), ms(100), "a slower one keeps its pace");
        set_sparing(false);
        assert_eq!(asks(burning(), now), RedrawRequest::NextFrame);
    }

    /// Words that didn't change give a part nothing to present; others take
    /// their place, at the same right end, until they need more room.
    #[test]
    fn a_part_of_words_changes_only_with_what_it_reads() {
        crate::testing::install_fonts();
        let says = Rc::new(Cell::new(3));
        let own = says.clone();
        let line = told_text(move || format!("CPU {}%", own.get())).room_for("CPU 100%");
        let read = line.part().expect("a part").clone();
        let room = line.paragraph("CPU 100%").min_bounds().width;
        let bounds = Rectangle::with_size(Size::new(room, 20.0));
        let content = read();
        let paragraph = line.paragraph(&content);
        let width = paragraph.min_bounds().width;
        let at = super::place(1.0, bounds, width);
        let shape = Shape::Text(Held::new(&paragraph), at, Color::WHITE, bounds);
        let paint = line.paint(
            read,
            (content, shape.clone()),
            (room, width),
            (bounds, bounds),
        );
        let now = Instant::now();
        let same = paint(now);
        assert!(same.due.is_some() && same.shapes == [shape.clone()]);
        says.set(42);
        let new = paint(now);
        assert!(new.due.is_some() && alike(std::slice::from_ref(&shape), &new.shapes));
        assert!(new.shapes != [shape], "other words");
        let [Shape::Text(_, moved, ..)] = &new.shapes[..] else {
            panic!("words alone");
        };
        assert!(moved.x < at.x, "longer, they end where the others did");
        assert!(paint(now).shapes == new.shapes, "kept until they change");
        says.set(100_000);
        assert!(paint(now).due.is_none(), "the window is laid out for them");
    }

    /// One that takes all the width there is keeps its place, however wide
    /// what it says becomes.
    #[test]
    fn a_text_that_fills_its_room_is_never_laid_out_again() {
        crate::testing::install_fonts();
        let bounds = Rectangle::with_size(Size::new(200.0, 20.0));
        let line = part_text(GAME_FRAME, || "10:00".to_owned()).filling(0.5);
        let shape = |content: &str| {
            let paragraph = line.paragraph(content);
            let width = paragraph.min_bounds().width;
            let at = super::place(line.share(), bounds, width);
            assert!((at.x + width / 2.0 - 100.0).abs() < 0.01, "in the middle");
            let shape = Shape::Text(Held::new(&paragraph), at, Color::WHITE, bounds);
            (width, shape)
        };
        let (width, old) = shape("9:59");
        let (_, new) = shape("10:00");
        let read = line.part().expect("a part").clone();
        let paint = line.paint(
            read,
            ("9:59".to_owned(), old),
            (0.0, width),
            (bounds, bounds),
        );
        let painted = paint(Instant::now());
        assert!(painted.due.is_some());
        let place = |shape: &Shape| match shape {
            Shape::Text(_, at, ..) => *at,
            _ => panic!("words alone"),
        };
        assert_eq!(place(&painted.shapes[0]), place(&new));
    }

    /// A clock keeps its width from second to second, whichever its figures
    /// are, and ends at the same place; one figure more has the window laid
    /// out again.
    #[test]
    fn a_clock_keeps_its_width_until_it_has_a_figure_more() {
        use super::parts::rehearsal::Rehearsal;

        crate::testing::install_fonts();
        let says = Rc::new(Cell::new("0:00"));
        let read = says.clone();
        let clock = || {
            let read = read.clone();
            part_text(GAME_FRAME, move || read.get().to_owned()).figures()
        };
        let widest = {
            let line = clock();
            let widths = ["0:00", "1:11", "4:44", "8:88"];
            let width = |words: &str| line.paragraph(words).min_bounds().width;
            widths.into_iter().map(width).fold(0.0, f32::max)
        };
        let mut window = Rehearsal::default();
        let drawn = window.draws::<()>(clock(), Size::new(200.0, 50.0), None);
        assert_eq!(drawn.whole, RedrawRequest::Wait);
        let mut ends = Vec::new();
        for (at, words) in ["1:11", "0:48", "9:59"].into_iter().enumerate() {
            says.set(words);
            let now = drawn.now + GAME_FRAME * (at as u32 + 1);
            let (new, next) = window.frame(now).expect("nothing is laid out");
            assert!(next.is_some());
            let [Shape::Text(_, place, ..)] = &new[0][..] else {
                panic!("words alone");
            };
            let width = clock().paragraph(words).min_bounds().width;
            assert!(width <= widest + 0.01 || words == "9:59", "{words}");
            ends.push(place.x + width);
        }
        assert!(
            ends.iter().all(|end| (end - ends[0]).abs() < 0.01),
            "{ends:?}"
        );
        assert!(ends[0] + 0.01 >= widest);
        says.set("10:00");
        assert!(window.frame(drawn.now + GAME_FRAME * 9).is_none(), "wider");
    }

    /// A part's colour is read with its words, and changes with nothing else
    /// of the window drawn; its room is after them where it leads.
    #[test]
    fn a_part_of_words_takes_the_colour_it_reads() {
        use super::parts::rehearsal::Rehearsal;

        crate::testing::install_fonts();
        let lit = Rc::new(Cell::new(false));
        let read = lit.clone();
        let line = part_text(GAME_FRAME, || "On".to_owned())
            .room_for("Not on")
            .leading()
            .part_ink(move || {
                let lit = read.get();
                if lit { Color::WHITE } else { Color::BLACK }
            });
        let mut window = Rehearsal::default();
        let drawn = window.draws::<()>(line, Size::new(200.0, 50.0), None);
        assert_eq!(drawn.whole, RedrawRequest::Wait);
        let (new, _) = window.frame(drawn.now + GAME_FRAME).expect("alone");
        assert!(new.is_empty(), "as it was");
        lit.set(true);
        let after = drawn.now + GAME_FRAME * 2;
        let (new, _) = window.frame(after).expect("alone");
        let [Shape::Text(_, at, ink, _)] = &new[0][..] else {
            panic!("words alone");
        };
        assert_eq!((at.x, *ink), (0.0, Color::WHITE));
    }

    /// One that's told wakes nobody; one that ticks waits for its timer.
    #[test]
    fn a_text_that_is_told_asks_for_no_redraw() {
        let now = Instant::now();
        let told = told_text(|| "CPU 3%".to_owned());
        assert_eq!(asks(told.into(), now), RedrawRequest::Wait);
        let second = std::time::Duration::from_secs(1);
        let clock = part_text(second, || "0:42".to_owned());
        assert_eq!(asks(clock.into(), now), RedrawRequest::At(now + second));
    }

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
