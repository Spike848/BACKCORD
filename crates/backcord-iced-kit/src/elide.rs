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

use crate::fonts::REGULAR;

type Renderer = iced::Renderer;

/// What ends a cut line.
const ELLIPSIS: &str = "…";

/// How long a flowing gradient's colours take to run through the text and
/// back.
const FLOW: Duration = Duration::from_secs(3);

/// The time between a flowing gradient's frames.
const FLOW_FRAME: Duration = Duration::from_millis(33);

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
    /// The whole text's width, and where a line of "A" sits, as last
    /// shaped: a new room the whole text still fits in, as a window or a
    /// panel resizes, needs no shaping at all.
    natural: f32,
    plain_baseline: f32,
    /// The ellipsis' width, shaped once per text.
    tail: Option<f32>,
    /// When its gradient began to flow, and how far through a run it is.
    began: Option<Instant>,
    phase: f32,
}

impl State {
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

/// Where to cut `content`, shaped in `whole`, so that it and an ellipsis
/// `tail` wide fit in `room`: the end of the last glyph that does.
fn cut_at(whole: &Paragraph, room: f32, tail: f32) -> usize {
    let mut end = 0;
    for run in whole.buffer().layout_runs() {
        for glyph in run.glyphs {
            if glyph.x + glyph.w > room - tail {
                return end;
            }
            end = end.max(glyph.end);
        }
    }
    end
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
            plain_baseline: 0.0,
            tail: None,
            began: None,
            phase: 0.0,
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
            let unbounded = Size::new(f32::INFINITY, f32::INFINITY);
            let whole = Paragraph::with_text(state.text(&self.content, unbounded, line_height));
            let natural = whole.min_width();
            state.natural = natural;
            state.cut = None;
            state.shown = if natural <= room + 0.5 {
                whole
            } else {
                let tail = match state.tail.filter(|_| !changed) {
                    Some(tail) => tail,
                    None => Paragraph::with_text(state.text(ELLIPSIS, unbounded, line_height))
                        .min_width(),
                };
                state.tail = Some(tail);
                let end = self.content.floor_char_boundary(cut_at(&whole, room, tail));
                let kept = self.content[..end].trim_end();
                let cut = format!("{kept}{ELLIPSIS}");
                let shown = Paragraph::with_text(state.text(&cut, unbounded, line_height));
                state.cut = Some(cut);
                shown
            };
            state.width = state.shown.min_width().min(room);
            let baseline = |paragraph: &Paragraph| {
                paragraph
                    .buffer()
                    .layout_runs()
                    .next()
                    .map_or(0.0, |run| run.line_y)
            };
            if changed || state.plain_baseline == 0.0 {
                let plain = Paragraph::with_text(state.text("A", unbounded, line_height));
                state.plain_baseline = baseline(&plain);
            }
            state.lift = state.plain_baseline - baseline(&state.shown);
        }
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
        if !self.flows || self.stops.len() < 2 || !layout.bounds().intersects(viewport) {
            state.began = None;
            state.phase = 0.0;
            return;
        }
        let began = *state.began.get_or_insert(*now);
        let run = now.saturating_duration_since(began).as_secs_f32() / FLOW.as_secs_f32();
        state.phase = run.fract();
        shell.request_redraw_at(*now + crate::widgets::paced(FLOW_FRAME));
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
            renderer.fill_paragraph(&state.shown, iced::Point::new(x, y), ink, clip);
        } else {
            // Each glyph in the colour where its middle falls, the text drawn
            // again clipped across to it.
            let width = state.width.max(1.0);
            for run in state.shown.buffer().layout_runs() {
                for glyph in run.glyphs {
                    let along = ((glyph.x + glyph.w / 2.0) / width).clamp(0.0, 1.0);
                    let ink = Color {
                        a: self.color.a,
                        ..along_stops(&self.stops, flowed(along, state.phase))
                    };
                    let part = Rectangle {
                        x: x + glyph.x,
                        width: glyph.w,
                        ..clip
                    };
                    if let Some(part) = part.intersection(&clip) {
                        renderer.fill_paragraph(&state.shown, iced::Point::new(x, y), ink, part);
                    }
                }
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
