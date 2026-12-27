//! A line of text cut to the room it has, ending in "…": iced 0.14's text
//! can only wrap or clip.
//!
//! It counts as filling its row, so it should be the row's only part that
//! does: a row's other filling parts share the room with it. To keep
//! something at a row's end, put the text and what follows it in a
//! container that fills, and the end's parts after that.
//!
//! `Elide` is as wide as its text up to the room its row leaves it, so what
//! follows it in a row follows the text, and a name too long for the room
//! is cut at the last glyph that leaves room for the ellipsis. The text is
//! shaped again only when it, its size or its room changes; operations
//! that look for text find what shows of it.

use std::{
    borrow::Cow,
    time::{Duration, Instant},
};

use iced::{
    Color, Element, Event, Font, Length, Pixels, Rectangle, Size, Theme,
    advanced::{
        Clipboard, Layout, Shell, Widget,
        graphics::text::Paragraph,
        layout, mouse, renderer,
        text::{self, LineHeight, Paragraph as _, Renderer as _, Shaping, Wrapping},
        widget::{Operation, Tree, tree},
    },
    window,
};

use iced_wgpu::{ghost::Held, swap::Shape};

use crate::{fonts::REGULAR, tile::Lamp, widgets::parts};

type Renderer = iced::Renderer;

/// `text`'s characters as they're seen, each with the marks and signs that
/// make it: an emoji of several is one.
pub fn clusters(text: &str) -> impl Iterator<Item = &str> {
    use unicode_segmentation::UnicodeSegmentation as _;
    text.graphemes(true)
}

/// What ends a cut line.
const ELLIPSIS: &str = "…";

/// How long a flowing gradient's colours take to run through the text and
/// back.
const FLOW: Duration = Duration::from_secs(3);

/// A line of text that ends in "…" where it doesn't fit.
pub struct Elide<'a> {
    content: Cow<'a, str>,
    size: f32,
    font: Font,
    color: Color,
    line_height: Option<f32>,
    width: Length,
    centred: bool,
    shade: Option<Color>,
    /// Its colour is what it's in's: a button's, which changes under the
    /// pointer.
    inherits: bool,
    /// Room left for what follows it in a row as wide as its content,
    /// which lays it out first.
    reserve: f32,
    /// A neon glow round its letters in its colour, 0 for none to 1.
    glow: f32,
    /// The glow's own colour, if not the text's.
    glow_ink: Option<Color>,
    /// Parts of the text lit in another colour, as byte ranges of it: what
    /// a search matched.
    marks: &'a [std::ops::Range<usize>],
    mark_ink: Color,
    /// Colours the letters run through from its start to its end, as a
    /// gradient or holographic role's name: two or more, or none.
    stops: Vec<Color>,
    /// Those colours run through the letters and back.
    flows: bool,
    /// What lights it, and its ink while it does.
    lamp: Option<(Lamp, Color)>,
}

/// One line of `content`, cut to its room: its line breaks show as spaces.
pub fn elide<'a>(content: impl Into<Cow<'a, str>>) -> Elide<'a> {
    Elide {
        content: one_line(content.into()),
        size: 14.0,
        font: REGULAR,
        color: Color::WHITE,
        line_height: None,
        width: Length::Fill,
        centred: false,
        shade: None,
        inherits: false,
        reserve: 0.0,
        glow: 0.0,
        glow_ink: None,
        marks: &[],
        mark_ink: Color::WHITE,
        stops: Vec::new(),
        flows: false,
        lamp: None,
    }
}

impl<'a> Elide<'a> {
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

    /// In the colour of what it's in, as a button's text.
    pub fn inherit(mut self) -> Self {
        self.inherits = true;
        self
    }

    /// Its line's height, in pixels; iced's 1.3 of the size without.
    pub fn line_height(mut self, height: f32) -> Self {
        self.line_height = Some(height);
        self
    }

    /// Takes the whole room even when its text is shorter, its text in
    /// the middle of it.
    pub fn centred(mut self) -> Self {
        self.width = Length::Fill;
        self.centred = true;
        self
    }

    /// Leaves `room` pixels of its row's width to what follows it, as a
    /// row as wide as its content needs: that row lays out its parts in
    /// order, so this would take the room theirs come after.
    pub fn reserve(mut self, room: f32) -> Self {
        self.reserve = room;
        self
    }

    /// As wide as its text, never cut: a row's other parts give way.
    pub fn shrink(mut self) -> Self {
        self.width = Length::Shrink;
        self
    }

    /// A soft neon glow round its letters in its own colour, `strength`
    /// from 0 (none) to 1: faint copies of it a pixel and two round it,
    /// drawn with it, so it costs nothing while nothing changes.
    pub fn glow(mut self, strength: f32) -> Self {
        self.glow = strength.clamp(0.0, 1.0);
        self
    }

    /// Lights `marks`, byte ranges of the text, in `ink`: what a search
    /// matched. A part cut off by the ellipsis isn't lit.
    pub fn marks(mut self, marks: &'a [std::ops::Range<usize>], ink: Color) -> Self {
        self.marks = marks;
        self.mark_ink = ink;
        self
    }

    /// Its letters in colours running from the first of `stops` at its
    /// start to the last at its end, at the text colour's opacity; fewer
    /// than two leave it in its colour.
    pub fn gradient(mut self, stops: Vec<Color>) -> Self {
        self.stops = stops;
        self
    }

    /// The gradient's colours running through the letters and back while
    /// `flows` and it's in view, as its row is pointed at; still, it asks
    /// for no frames.
    pub fn flowing(mut self, flows: bool) -> Self {
        self.flows = flows;
        self
    }

    /// In `ink` while `lamp` is lit, its own colour otherwise: a part of the
    /// window that the lamp has painted alone ([`parts`]). Not for one in a
    /// gradient's colours.
    pub fn lit(mut self, lamp: Lamp, ink: Color) -> Self {
        self.lamp = Some((lamp, ink));
        self
    }

    /// The glow in `ink` rather than the text's own colour.
    pub fn glow_ink(mut self, ink: Color) -> Self {
        self.glow_ink = Some(ink);
        self
    }

    /// A copy in `shade` a pixel down and right under it, which keeps it
    /// readable over video or a light picture.
    pub fn shade(mut self, shade: Color) -> Self {
        self.shade = Some(shade);
        self
    }
}

/// The text as last shaped: what it was, at which room, and what shows.
struct State {
    content: String,
    size: f32,
    line_height: LineHeight,
    font: Font,
    room: f32,
    version: iced::advanced::graphics::text::Version,
    shown: Paragraph,
    /// What shows when it's cut: its start and the ellipsis.
    cut: Option<String>,
    width: f32,
    /// How far the text is drawn down to sit on its font's own baseline:
    /// cosmic-text centres a line on its tallest glyph, so one from a
    /// fallback font with a deeper or taller box (a decorated name's ꧁ or
    /// ⊹) moves the whole line off the baseline the rest of the window's
    /// text has.
    lift: f32,
    /// The whole text's width as last shaped: a new room the whole text
    /// still fits in, as a window or a panel resizes, needs no shaping at
    /// all.
    natural: f32,
    /// The text in its gradient's colours as they stand still, each letter
    /// in its own, so it's drawn once rather than once for each letter.
    tinted: Option<Tinted>,
    /// When its gradient began to flow, and how far through a run it is.
    began: Option<Instant>,
    phase: f32,
    /// Its words, painted alone as what lights them turns, or as their
    /// gradient flows.
    key: parts::Key,
}

/// A gradient's text, its letters' colours in its spans.
struct Tinted {
    stops: Vec<Color>,
    alpha: f32,
    shown: Paragraph,
    /// What it's drawn in: opaque, as the letters have their own alpha,
    /// and never seen. The CPU's renderer tells one drawing from the last
    /// by this colour, not by the spans', so it follows from the stops.
    ink: Color,
}

impl Tinted {
    fn suits(&self, stops: &[Color], alpha: f32) -> bool {
        self.stops == stops && self.alpha == alpha
    }
}

/// What every line in one font at one size is set by: where a line of "A"
/// sits, and how wide the ellipsis is.
#[derive(Clone, Copy)]
struct Plain {
    size: f32,
    line_height: LineHeight,
    font: Font,
    version: iced::advanced::graphics::text::Version,
    baseline: f32,
    tail: f32,
}

thread_local! {
    /// Those worked out, a few for each font: a list's rows share them, so
    /// a row that comes into view shapes its own words alone. A font
    /// loaded since makes them again.
    static PLAINS: std::cell::RefCell<Vec<Plain>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
thread_local! {
    /// How many texts were shaped on this thread.
    static SHAPED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Shapes `text` on one line.
fn shape(text: text::Text<&str, Font>) -> Paragraph {
    #[cfg(test)]
    SHAPED.set(SHAPED.get() + 1);
    Paragraph::with_text(text)
}

/// Where `paragraph`'s first line sits.
fn baseline(paragraph: &Paragraph) -> f32 {
    paragraph
        .buffer()
        .layout_runs()
        .next()
        .map_or(0.0, |run| run.line_y)
}

impl State {
    /// Its letters, the text at `x` and cut at `clip`: how far along it
    /// each one's middle is (0 to 1), and where it shows.
    fn letters(&self, x: f32, clip: Rectangle) -> Vec<(f32, Rectangle)> {
        let width = self.width.max(1.0);
        let runs = self.shown.buffer().layout_runs();
        runs.flat_map(|run| run.glyphs)
            .filter_map(|glyph| {
                let along = ((glyph.x + glyph.w / 2.0) / width).clamp(0.0, 1.0);
                let part = Rectangle {
                    x: x + glyph.x,
                    width: glyph.w,
                    ..clip
                };
                Some((along, part.intersection(&clip)?))
            })
            .collect()
    }

    /// What lines in its font at its size share.
    fn plain(&self) -> Plain {
        let known = PLAINS.with_borrow(|plains| {
            plains
                .iter()
                .find(|plain| {
                    plain.size == self.size
                        && plain.line_height == self.line_height
                        && plain.font == self.font
                        && plain.version == self.version
                })
                .copied()
        });
        if let Some(known) = known {
            return known;
        }
        let unbounded = Size::new(f32::INFINITY, f32::INFINITY);
        let made = Plain {
            size: self.size,
            line_height: self.line_height,
            font: self.font,
            version: self.version,
            baseline: baseline(&shape(self.text("A", unbounded, self.line_height))),
            tail: shape(self.text(ELLIPSIS, unbounded, self.line_height)).min_width(),
        };
        PLAINS.with_borrow_mut(|plains| {
            plains.retain(|plain| plain.version == made.version);
            // More sizes than a window shows, as a slider drags one.
            if plains.len() >= 64 {
                plains.clear();
            }
            plains.push(made);
        });
        made
    }

    /// Keeps `content`, as shown, in the colours of `stops` at `alpha`.
    /// Its letters stay the ones shaped: only their colours differ.
    fn tint(&mut self, content: &str, stops: &[Color], alpha: f32) {
        if stops.len() < 2 {
            self.tinted = None;
            return;
        }
        if self
            .tinted
            .as_ref()
            .is_some_and(|tinted| tinted.suits(stops, alpha))
        {
            return;
        }
        self.tinted = None;
        // Letters count from their own line's start.
        if self.shown.buffer().lines.len() != 1 {
            return;
        }
        let content = self.cut.as_deref().unwrap_or(content);
        let width = self.width.max(1.0);
        let mut letters: Vec<(usize, Color)> = Vec::new();
        for run in self.shown.buffer().layout_runs() {
            for glyph in run.glyphs {
                let along = ((glyph.x + glyph.w / 2.0) / width).clamp(0.0, 1.0);
                let ink = Color {
                    a: alpha,
                    ..along_stops(stops, along)
                };
                letters.push((glyph.start, ink));
            }
        }
        letters.sort_by_key(|(start, _)| *start);
        letters.dedup_by_key(|(start, _)| *start);
        let mut spans: Vec<text::Span<'_, (), Font>> = Vec::with_capacity(letters.len());
        for (place, (start, ink)) in letters.iter().enumerate() {
            let from = if place == 0 { 0 } else { *start };
            let to = letters
                .get(place + 1)
                .map_or(content.len(), |(next, _)| *next);
            let Some(letter) = content.get(from..to) else {
                return;
            };
            spans.push(text::Span::new(letter).color(*ink));
        }
        if spans.is_empty() {
            return;
        }
        #[cfg(test)]
        SHAPED.set(SHAPED.get() + 1);
        let shown = Paragraph::with_spans(text::Text {
            content: spans.as_slice(),
            bounds: Size::new(f32::INFINITY, f32::INFINITY),
            size: Pixels(self.size),
            line_height: self.line_height,
            font: self.font,
            align_x: text::Alignment::Default,
            align_y: iced::alignment::Vertical::Top,
            shaping: Shaping::Advanced,
            wrapping: Wrapping::None,
        });
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for stop in stops {
            std::hash::Hash::hash(&stop.into_rgba8(), &mut hasher);
        }
        let [red, green, blue, ..] = std::hash::Hasher::finish(&hasher).to_le_bytes();
        self.tinted = Some(Tinted {
            stops: stops.to_vec(),
            alpha,
            shown,
            ink: Color::from_rgb8(red, green, blue),
        });
    }

    fn text<'t>(
        &self,
        content: &'t str,
        bounds: Size,
        line_height: LineHeight,
    ) -> text::Text<&'t str, Font> {
        text::Text {
            content,
            bounds,
            size: Pixels(self.size),
            line_height,
            font: self.font,
            align_x: text::Alignment::Default,
            align_y: iced::alignment::Vertical::Top,
            shaping: Shaping::Advanced,
            wrapping: Wrapping::None,
        }
    }
}

/// `content` on one line: what shapes as several lines can't be cut by
/// glyph, whose ends count from their own line's start.
fn one_line(content: Cow<'_, str>) -> Cow<'_, str> {
    if content.contains(['\n', '\r']) {
        Cow::Owned(content.replace(['\n', '\r'], " "))
    } else {
        content
    }
}

/// The colour `along` (0 to 1) the way through `stops`, two or more.
fn along_stops(stops: &[Color], along: f32) -> Color {
    let at = along * (stops.len() - 1) as f32;
    let low = (at.floor() as usize).min(stops.len() - 2);
    let share = at - low as f32;
    let (a, b) = (stops[low], stops[low + 1]);
    let mix = |a: f32, b: f32| a + (b - a) * share;
    Color::from_rgba(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b), mix(a.a, b.a))
}

/// Where along the stops (0 to 1) a letter `along` the text takes its
/// colour with the flow `phase` (0 to 1) through a run: there and back, so
/// the colours never jump, and at 0 as they stand still.
fn flowed(along: f32, phase: f32) -> f32 {
    let at = (along + 2.0 * phase) % 2.0;
    if at > 1.0 { 2.0 - at } else { at }
}

/// How far through a run (0 to 1) a gradient that `began` to flow is `now`.
fn phase_at(began: Instant, now: Instant) -> f32 {
    let run = now.saturating_duration_since(began).as_secs_f32() / FLOW.as_secs_f32();
    run.fract()
}

/// How much of the text shaped in `whole` fits in `room`, read from its
/// start: to the end of the last letter that does. Its glyphs come in the
/// order they stand on the line, which right to left isn't the text's.
fn cut_at(whole: &Paragraph, room: f32) -> usize {
    let Some(run) = whole.buffer().layout_runs().next() else {
        return 0;
    };
    let mut letters: Vec<(usize, usize, f32)> = run
        .glyphs
        .iter()
        .map(|glyph| (glyph.start, glyph.end, glyph.w))
        .collect();
    letters.sort_by_key(|(start, ..)| *start);
    let (mut end, mut width) = (0, 0.0);
    // A letter's glyphs, as its accents, stay together.
    for letter in letters.chunk_by(|a, b| a.0 == b.0) {
        width += letter.iter().map(|(.., wide)| wide).sum::<f32>();
        if width > room {
            break;
        }
        end = letter.iter().fold(end, |end, (_, last, _)| end.max(*last));
    }
    end
}

/// `content`, shaped in `whole` and wider than `room`, cut there with an
/// ellipsis `tail` wide after it, and that as `shape` shapes it. A letter
/// may be wider where the cut ends its word, as Arabic's are, so what is
/// still too wide is cut again.
pub(crate) fn cut_to(
    content: &str,
    whole: &Paragraph,
    room: f32,
    tail: f32,
    shape: impl Fn(&str) -> Paragraph,
) -> (String, Paragraph) {
    let mut left = room - tail;
    loop {
        let end = content.floor_char_boundary(cut_at(whole, left));
        let cut = format!("{}{ELLIPSIS}", content[..end].trim_end());
        let shown = shape(&cut);
        let over = shown.min_width() - room;
        if end == 0 || over <= 0.5 {
            return (cut, shown);
        }
        left -= over;
    }
}

impl<M> Widget<M, Theme, Renderer> for Elide<'_> {
    fn size(&self) -> Size<Length> {
        Size::new(self.width, Length::Shrink)
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            content: String::new(),
            size: 0.0,
            line_height: LineHeight::default(),
            font: REGULAR,
            room: -1.0,
            version: Default::default(),
            shown: Paragraph::default(),
            cut: None,
            width: 0.0,
            lift: 0.0,
            natural: 0.0,
            tinted: None,
            began: None,
            phase: 0.0,
            key: parts::Key::default(),
        })
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let state = tree.state.downcast_mut::<State>();
        let room = if self.width == Length::Shrink {
            f32::INFINITY
        } else {
            (limits.max().width - self.reserve).max(0.0)
        };
        let line_height = match self.line_height {
            Some(height) => LineHeight::Absolute(Pixels(height)),
            None => LineHeight::default(),
        };
        let version = iced::advanced::graphics::text::font_system()
            .read()
            .expect("font system")
            .version();
        let changed = state.content != *self.content
            || state.size != self.size
            || state.line_height != line_height
            || state.font != self.font
            || state.version != version;
        // Shown whole and still fitting: only the room changed.
        if !changed && state.room != room && state.cut.is_none() && state.natural <= room + 0.5 {
            state.room = room;
            state.width = state.natural.min(room);
        } else if changed || state.room != room {
            if changed {
                state.content.clear();
                state.content.push_str(&self.content);
                state.size = self.size;
                state.line_height = line_height;
                state.font = self.font;
                state.version = version;
            }
            state.room = room;
            state.tinted = None;
            let plain = state.plain();
            let unbounded = Size::new(f32::INFINITY, f32::INFINITY);
            let whole = shape(state.text(&self.content, unbounded, line_height));
            let natural = whole.min_width();
            state.natural = natural;
            state.cut = None;
            state.shown = if natural <= room + 0.5 {
                whole
            } else {
                let (cut, shown) = cut_to(&self.content, &whole, room, plain.tail, |cut| {
                    shape(state.text(cut, unbounded, line_height))
                });
                state.cut = Some(cut);
                shown
            };
            state.width = state.shown.min_width().min(room);
            state.lift = plain.baseline - baseline(&state.shown);
        }
        // The same words may have come in other colours.
        state.tint(&self.content, &self.stops, self.color.a);
        let height = state.shown.min_bounds().height;
        let width = if self.centred {
            limits.max().width
        } else {
            state.width
        };
        layout::Node::new(Size::new(width, height))
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        let Event::Window(window::Event::RedrawRequested(now)) = event else {
            return;
        };
        let state = tree.state.downcast_mut::<State>();
        if self.lamp.is_some() && self.stops.len() < 2 && layout.bounds().intersects(viewport) {
            parts::told(&state.key);
        }
        if !self.flows || self.stops.len() < 2 || !layout.bounds().intersects(viewport) {
            state.began = None;
            state.phase = 0.0;
            return;
        }
        // With every frame of the screen, so the colours run evenly; the
        // letters keep their shape, only their inks change.
        let now = crate::widgets::motion::frame_time(*now);
        let began = *state.began.get_or_insert(now);
        state.phase = phase_at(began, now);
        crate::widgets::each_part_frame(&state.key, shell, event);
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        let x = if self.centred {
            bounds.x + (bounds.width - state.width).max(0.0) / 2.0
        } else {
            bounds.x
        };
        // Clipped across to its width only: marks above or below the line
        // (Tibetan vowels, stacked accents) show.
        let across = Rectangle {
            y: viewport.y,
            height: viewport.height,
            ..bounds
        };
        let clip = across.intersection(viewport).unwrap_or(bounds);
        let y = bounds.y + state.lift;
        if self.glow > 0.0 {
            let clip = Rectangle {
                x: clip.x - 3.0,
                width: clip.width + 6.0,
                ..clip
            };
            for (reach, alpha) in [(2.0, 0.06), (1.0, 0.13)] {
                let ink = self.glow_ink.unwrap_or(self.color);
                let color = Color {
                    a: self.color.a * alpha * (0.4 + 0.6 * self.glow),
                    ..ink
                };
                for step in 0..8 {
                    let turn = step as f32 * std::f32::consts::FRAC_PI_4;
                    let at = iced::Point::new(x + reach * turn.cos(), y + reach * turn.sin());
                    renderer.fill_paragraph(&state.shown, at, color, clip);
                }
            }
        }
        if let Some(shade) = self.shade {
            let clip = Rectangle {
                width: clip.width + 1.0,
                ..clip
            };
            renderer.fill_paragraph(
                &state.shown,
                iced::Point::new(x + 1.0, y + 1.0),
                shade,
                clip,
            );
        }
        if self.stops.len() < 2 {
            let ink = if self.inherits {
                style.text_color
            } else {
                self.color
            };
            let at = iced::Point::new(x, y);
            // Out of view it reads no lamp: what isn't seen asks for no redraw.
            let lamp = self.lamp.as_ref().filter(|_| bounds.intersects(viewport));
            if let Some((lamp, lit)) = lamp {
                let (quiet, lit) = (ink, *lit);
                let alone = parts::drawn_alone(&state.key);
                let ink = if lamp.lit_for(alone) { lit } else { quiet };
                if alone {
                    let words = Held::new(&state.shown);
                    let shapes = vec![Shape::Text(words.clone(), at, ink, clip)];
                    parts::draw(&state.key, renderer, shapes, || {
                        let lamp = lamp.clone();
                        std::rc::Rc::new(move |now| {
                            let ink = if lamp.lit_for(true) { lit } else { quiet };
                            parts::Painted {
                                shapes: vec![Shape::Text(words.clone(), at, ink, clip)],
                                // Who turns the lamp asks for the frame.
                                due: Some(now),
                            }
                        })
                    });
                } else {
                    renderer.fill_paragraph(&state.shown, at, ink, clip);
                }
            } else {
                renderer.fill_paragraph(&state.shown, at, ink, clip);
            }
        } else if let Some(began) = state.began.filter(|_| parts::drawn_alone(&state.key)) {
            // Flowing, its letters' inks alone are drawn again.
            let (words, at) = (Held::new(&state.shown), iced::Point::new(x, y));
            let (stops, alpha) = (self.stops.clone(), self.color.a);
            let letters = state.letters(x, clip);
            let inked = move |phase: f32| -> Vec<Shape> {
                let letter = |(along, part): &(f32, Rectangle)| {
                    let ink = Color {
                        a: alpha,
                        ..along_stops(&stops, flowed(*along, phase))
                    };
                    Shape::Text(words.clone(), at, ink, *part)
                };
                letters.iter().map(letter).collect()
            };
            parts::draw(&state.key, renderer, inked(state.phase), || {
                std::rc::Rc::new(move |now| {
                    let (now, due) = crate::widgets::part_frame(now);
                    parts::Painted {
                        shapes: inked(phase_at(began, now)),
                        due: Some(due),
                    }
                })
            });
        } else if let Some(tinted) = state.tinted.as_ref().filter(|tinted| {
            // As its colours flow each frame has others, and while it fades,
            // or is kept to fade once it's gone, the GPU's renderer takes
            // the fade of a text's one colour alone.
            state.phase == 0.0
                && tinted.suits(&self.stops, self.color.a)
                && crate::renderer::plain()
        }) {
            renderer.fill_paragraph(&tinted.shown, iced::Point::new(x, y), tinted.ink, clip);
        } else {
            // Each glyph in the colour where its middle falls, the text drawn
            // again clipped across to it.
            for (along, part) in state.letters(x, clip) {
                let ink = Color {
                    a: self.color.a,
                    ..along_stops(&self.stops, flowed(along, state.phase))
                };
                renderer.fill_paragraph(&state.shown, iced::Point::new(x, y), ink, part);
            }
        }
        // Each part lit: the text drawn again in its ink, clipped across to
        // the glyphs it covers. Only what shows of a cut text counts.
        let kept = state
            .cut
            .as_ref()
            .map_or(self.content.len(), |cut| cut.len() - ELLIPSIS.len());
        for mark in self.marks {
            let (start, end) = (mark.start.min(kept), mark.end.min(kept));
            if start >= end {
                continue;
            }
            let mut across: Option<(f32, f32)> = None;
            for run in state.shown.buffer().layout_runs() {
                for glyph in run.glyphs {
                    if glyph.start < end && start < glyph.end {
                        let (left, right) = across.unwrap_or((f32::MAX, f32::MIN));
                        across = Some((left.min(glyph.x), right.max(glyph.x + glyph.w)));
                    }
                }
            }
            let Some((left, right)) = across else {
                continue;
            };
            let lit = Rectangle {
                x: x + left,
                width: right - left,
                ..clip
            };
            if let Some(lit) = lit.intersection(&clip) {
                renderer.fill_paragraph(&state.shown, iced::Point::new(x, y), self.mark_ink, lit);
            }
        }
    }

    /// What shows of it, for operations that look for text: cut, its
    /// start and the ellipsis.
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let shown = state.cut.as_deref().unwrap_or(&self.content);
        operation.text(None, layout.bounds(), shown);
    }
}

impl<'a, M: 'a> From<Elide<'a>> for Element<'a, M> {
    fn from(elide: Elide<'a>) -> Self {
        Element::new(elide)
    }
}

#[cfg(test)]
mod tests {
    use iced::{Settings, Size, widget::container};
    use iced_test::{Simulator, selector::Candidate};

    use super::elide;
    use crate::testing::Message;

    #[test]
    fn a_flowing_gradient_starts_as_it_stands_and_never_jumps() {
        for along in [0.0, 0.25, 0.5, 1.0] {
            assert!((super::flowed(along, 0.0) - along).abs() < 1e-6);
            let mut last = along;
            for step in 1..=100 {
                let at = super::flowed(along, step as f32 / 100.0);
                assert!((0.0..=1.0).contains(&at));
                assert!(
                    (at - last).abs() < 0.021,
                    "{along} at {step}: {last} to {at}"
                );
                last = at;
            }
            assert!((last - along).abs() < 1e-3, "a run ends where it began");
        }
    }

    /// A flowing name's letters take their new inks with nothing else of the
    /// window drawn.
    #[test]
    fn a_flowing_gradient_draws_only_its_letters() {
        use std::time::Duration;

        use iced::{Color, window::RedrawRequest};
        use iced_wgpu::swap::Shape;

        use crate::widgets::parts::rehearsal::Rehearsal;

        crate::testing::install_fonts();
        let name = elide("Riley")
            .size(16)
            .gradient(vec![Color::WHITE, Color::BLACK])
            .flowing(true);
        let mut window = Rehearsal::default();
        let drawn = window.draws::<()>(name, Size::new(200.0, 50.0), None);
        assert_eq!(drawn.whole, RedrawRequest::Wait, "never the whole window");
        assert!(drawn.parts.is_some());
        let mut changed = 0;
        for frame in 1..=20 {
            let now = drawn.now + Duration::from_millis(16) * frame;
            let (new, next) = window.frame(now).expect("no whole frame");
            assert!(next.is_some(), "it goes on");
            for letters in &new {
                changed += 1;
                assert_eq!(letters.len(), "Riley".len());
                let words = |shape: &Shape| matches!(shape, Shape::Text(..));
                assert!(letters.iter().all(words));
            }
        }
        assert!(changed > 10, "{changed} of 20 frames moved it");
    }

    /// A list's row that comes into view shapes its own words: where its
    /// font's lines sit and how wide the ellipsis is are known from the
    /// rows before.
    #[test]
    fn a_row_shapes_its_own_words_alone() {
        crate::testing::install_fonts();
        const ROWS: usize = 10;
        let shaped = |room: f32| {
            let before = super::SHAPED.get();
            let rows = (0..ROWS).map(|row| {
                let words = format!("Someone with a long name {row}");
                container(elide(words).size(13.5)).width(room).into()
            });
            let list: iced::Element<'_, Message> = iced::widget::column(rows).into();
            drop(Simulator::with_size(
                Settings::default(),
                Size::new(400.0, 400.0),
                list,
            ));
            super::SHAPED.get() - before
        };
        // A font another test loads meanwhile makes what's shared again:
        // the fewest of a few tries is the rows' own.
        let fewest = |room| (0..5).map(|_| shaped(room)).min().expect("a try");
        assert!(fewest(300.0) <= ROWS + 2, "each once, whole");
        assert!(
            fewest(60.0) <= 2 * ROWS + 2,
            "each whole to see where it's cut, then cut"
        );
    }

    /// A gradient role's name is drawn once, each letter in its colour, in
    /// the places the plain text has them; the letters' colours follow the
    /// stops, and one still name shapes nothing as it's laid out again.
    #[test]
    fn a_gradients_letters_keep_their_places_and_take_their_colours() {
        use iced::{
            Color, Font, Pixels,
            advanced::{Widget, layout::Limits, renderer::Headless as _, widget::Tree},
        };
        type Line = dyn Widget<Message, iced::Theme, iced::Renderer>;
        crate::testing::install_fonts();
        let renderer = iced_test::futures::futures::executor::block_on(iced::Renderer::new(
            Font::DEFAULT,
            Pixels(16.0),
            None,
        ))
        .expect("a headless renderer");
        let red = Color::from_rgb(1.0, 0.0, 0.0);
        let blue = Color::from_rgb(0.0, 0.0, 1.0);
        let green = Color::from_rgb(0.0, 1.0, 0.0);
        let name = |stops: Vec<Color>| elide("Zoë of the ferry").size(16).gradient(stops);
        let limits = Limits::new(Size::ZERO, Size::new(300.0, 40.0));
        let lay = |tree: &mut Tree, mut line: super::Elide<'static>| {
            let line: &mut Line = &mut line;
            line.layout(tree, &renderer, &limits);
        };
        let first = name(vec![red, blue]);
        let line: &Line = &first;
        let mut tree = Tree {
            tag: line.tag(),
            state: line.state(),
            children: Vec::new(),
        };
        lay(&mut tree, first);
        let letters = |paragraph: &super::Paragraph| -> Vec<(usize, f32, Option<[u8; 4]>)> {
            paragraph
                .buffer()
                .layout_runs()
                .flat_map(|run| run.glyphs.iter())
                .map(|glyph| {
                    (
                        glyph.start,
                        glyph.x,
                        glyph.color_opt.map(|color| color.as_rgba()),
                    )
                })
                .collect()
        };
        let state = tree.state.downcast_ref::<super::State>();
        let tinted = state.tinted.as_ref().expect("its letters' colours");
        let (plain, coloured) = (letters(&state.shown), letters(&tinted.shown));
        assert_eq!(plain.len(), coloured.len());
        for (plain, coloured) in plain.iter().zip(&coloured) {
            assert_eq!((plain.0, plain.1), (coloured.0, coloured.1));
            assert!(coloured.2.is_some(), "every letter has its colour");
        }
        let first = coloured[0].2.expect("a colour");
        let last = coloured[coloured.len() - 1].2.expect("a colour");
        assert!(first[0] > first[2] && last[2] > last[0], "red to blue");
        let ink = tinted.ink;
        // Laid out again the same, as after every message.
        let before = super::SHAPED.get();
        let version = tree.state.downcast_ref::<super::State>().version;
        lay(&mut tree, name(vec![red, blue]));
        let state = tree.state.downcast_ref::<super::State>();
        if state.version == version {
            assert_eq!(super::SHAPED.get(), before);
        }
        // Another gradient: the CPU's renderer sees another drawing.
        lay(&mut tree, name(vec![red, green]));
        let state = tree.state.downcast_ref::<super::State>();
        assert_ne!(state.tinted.as_ref().expect("tinted").ink, ink);
        // None: nothing kept.
        lay(&mut tree, name(Vec::new()));
        assert!(tree.state.downcast_ref::<super::State>().tinted.is_none());
    }

    /// Its glyphs come from the right, so the first was past the cut and only
    /// the ellipsis showed.
    #[test]
    fn text_right_to_left_keeps_its_start() {
        crate::testing::install_fonts();
        for content in [
            "مجموعة الأصدقاء والعائلة",
            "שלום עולם ושלום לכולם",
            "abc שלום עולם לכולם",
        ] {
            let line: iced::Element<'_, Message> = container(elide(content)).width(90).into();
            let mut ui = Simulator::with_size(Settings::default(), Size::new(400.0, 100.0), line);
            let kept = ui.find(|candidate: Candidate<'_>| match candidate {
                Candidate::Text { content: shown, .. } => shown
                    .strip_suffix(super::ELLIPSIS)
                    .filter(|start| content.starts_with(*start))
                    .map(|start| start.chars().count()),
                _ => None,
            });
            assert!(kept.is_ok_and(|kept| kept >= 4), "{content}");
        }
    }

    #[test]
    fn text_with_line_breaks_is_cut_on_one_line_at_any_room() {
        // A code block's snippet: a short line, then a long one in CJK.
        let content = "first line\n日本語の二行目がとても長いです";
        for room in (10..200).step_by(3) {
            let line: iced::Element<'_, Message> =
                container(elide(content)).width(room as f32).into();
            let mut ui = Simulator::with_size(Settings::default(), Size::new(400.0, 100.0), line);
            // Whole on one line, or its start and the ellipsis.
            let whole = content.replace('\n', " ");
            let shown = ui.find(|candidate: Candidate<'_>| match candidate {
                Candidate::Text { content, .. }
                    if content == whole
                        || content
                            .strip_suffix(super::ELLIPSIS)
                            .is_some_and(|start| whole.starts_with(start)) =>
                {
                    Some(())
                }
                _ => None,
            });
            assert!(shown.is_ok(), "one line at {room} px");
        }
    }
}
