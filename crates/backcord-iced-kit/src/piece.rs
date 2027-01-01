//! Text in the timeline that can be selected across messages: a press on a
//! message's text starts a selection, dragging over others extends it
//! through every author, time and text between, and Ctrl+C copies it.
//!
//! iced's text widgets can't be selected at all, so each piece (a message's
//! author, its time, its text) is a `Piece` holding its own shaped paragraph,
//! which hit-tests the pointer and draws the part of the selection that falls
//! in it. The selection itself is the app's: two `Mark`s, ordered by message,
//! piece, line and byte, so a piece is told only the range it shows.

use std::{
    hash::{Hash, Hasher},
    sync::Arc,
};

use iced::{
    Color, Element, Event, Font, Length, Pixels, Point, Rectangle, Size, Theme,
    advanced::{
        Clipboard, Layout, Shell, Widget,
        graphics::text::{Paragraph, cosmic_text},
        layout, mouse, renderer,
        text::{self, LineHeight, Paragraph as _, Span, Wrapping},
        widget::{Operation, Tree, tree},
    },
};

use crate::{
    fonts::REGULAR,
    widgets::press::{self, Parts, Role},
};

type Renderer = iced::Renderer;

/// Which piece of a row's text a mark is in: 0 its author, 1 its time,
/// then its body's parts from [`FIRST_PART`], then its embeds'.
pub type PartNo = u16;

/// Where a body's parts are in a selection: the piece its first part is
/// (0 and 1 are the author and time).
pub const FIRST_PART: PartNo = 2;

/// The text of a span that is room alone, as wide as its size, such as
/// inline code's either side: a space an em wide, and a word joiner, so no
/// line breaks between it and what it's by. See [`Piece::pads`].
pub const PAD: &str = "\u{2003}\u{2060}";

/// A place in the timeline's text: the message (by its place in the
/// timeline), the piece of it (0 author, 1 time, 2 text), and the line and
/// byte in that piece.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Mark {
    pub row: usize,
    pub part: PartNo,
    pub line: usize,
    pub index: usize,
}

/// What a piece reports, with its message's item: the mark's row is the
/// message's place as the view was built, which a batch handled first may
/// have moved.
#[derive(Clone, Debug)]
pub enum Select {
    /// A press on text: a new selection starts here.
    Start(Mark, Arc<str>),
    /// The pointer, dragging, is over this place.
    To(Mark, Arc<str>),
}

/// A picture over a span that moves: a custom emoji that plays. The piece
/// tells it of each of the window's redraws while its span is laid out,
/// and draws it where the span is.
pub trait Moving {
    /// A redraw at `now`, with the picture's top left at `at`: the frame
    /// that fell due is made, if the picture is in `viewport`, and when
    /// the next falls due is said.
    fn redraw(
        &self,
        at: Point,
        viewport: &Rectangle,
        now: std::time::Instant,
    ) -> Option<std::time::Instant>;

    /// Draws the frame showing, its top left at `at`.
    fn draw(&self, renderer: &mut Renderer, at: Point);
}

/// The part of the selection within one piece.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    None,
    All,
    /// From and to, as line and byte.
    Range((usize, usize), (usize, usize)),
}

impl Part {
    /// The part of `from..to` (in order) in the piece `row`, `part`.
    pub fn of(from: Mark, to: Mark, row: usize, part: PartNo) -> Self {
        let here = (row, part);
        let (start, end) = ((from.row, from.part), (to.row, to.part));
        if here < start || here > end {
            return Part::None;
        }
        let first = if here == start {
            (from.line, from.index)
        } else {
            (0, 0)
        };
        let last = if here == end {
            (to.line, to.index)
        } else {
            (usize::MAX, usize::MAX)
        };
        if first == (0, 0) && last == (usize::MAX, usize::MAX) {
            Part::All
        } else if first == last {
            Part::None
        } else {
            Part::Range(first, last)
        }
    }
}

/// A link pressed says where it goes and where the press was
/// (`on_link`); a selection started or dragged over the piece says so
/// (`on_select`); a right press on a link names it (`on_link_menu`) and
/// leaves the press to what's round the piece, which opens the menu.
pub struct Piece<'a, M> {
    on_link: fn(String, Point) -> M,
    on_link_menu: Option<fn(String) -> M>,
    on_select: fn(Select) -> M,
    /// Its text in runs, a link's naming where a click on it goes.
    spans: Vec<Span<'a, &'a str, Font>>,
    /// What the text is, so it's shaped again only when it changes.
    stamp: u64,
    row: usize,
    /// Its message's item; a piece of no message selects nothing.
    item: Option<Arc<str>>,
    part: PartNo,
    size: f32,
    line_height: f32,
    color: Color,
    fill: bool,
    /// One line, cut with "…" where its room ends.
    elided: bool,
    /// A press here starts a selection; the author's starts a click instead.
    starts: bool,
    /// A selection is being dragged: the pointer's place over this piece is
    /// reported.
    dragging: bool,
    selected: Part,
    highlight: Color,
    /// Pictures drawn over spans, by the span's place: custom emoji.
    pictures: Vec<(usize, iced::advanced::image::Handle)>,
    /// Pictures that move, drawn over spans the same way.
    moving: Vec<(usize, Box<dyn Moving + 'a>)>,
    /// The spans that are [`PAD`]s, by place, in order.
    pads: Vec<usize>,
    /// Where the link last pressed is from the press, for a card that
    /// opens under it.
    spot: Option<&'a std::cell::Cell<Rectangle>>,
    /// Links that start so aren't underlined under the pointer.
    unlined: Option<&'static str>,
    /// What shows over a link under the pointer, if anything (a
    /// timestamp's full date), on a tooltip's ground in its ink.
    titles: Option<Titles>,
    /// A span that's no link and has a title: its place, a time in seconds,
    /// and what says that time, asked only under the pointer.
    dated: Option<Dated>,
    /// Where a press on any of its text without a link of its own goes, as
    /// an embed's title does, underlined whole under the pointer.
    leads: Option<String>,
}

/// A span with a title: its place, its time and what says that time.
type Dated = (usize, u64, fn(u64) -> String);

/// What a link's title is, and the ground and ink it shows in.
type Titles = (fn(&str) -> Option<String>, Color, Color);

impl<'a, M> Piece<'a, M> {
    pub fn new(
        spans: Vec<Span<'a, &'a str, Font>>,
        row: usize,
        part: PartNo,
        on_link: fn(String, Point) -> M,
        on_select: fn(Select) -> M,
    ) -> Self {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for span in &spans {
            span.text.hash(&mut hasher);
            span.color.map(|color| color.into_rgba8()).hash(&mut hasher);
            // The whole font, family too: a name style's font loaded later
            // doesn't move the font system's version on.
            span.font.hash(&mut hasher);
            span.size.map(|size| size.0.to_bits()).hash(&mut hasher);
        }
        Self {
            on_link,
            on_link_menu: None,
            on_select,
            spans,
            stamp: hasher.finish(),
            row,
            item: None,
            part,
            size: 16.0,
            line_height: 22.0,
            color: Color::WHITE,
            fill: false,
            elided: false,
            starts: true,
            dragging: false,
            selected: Part::None,
            pictures: Vec::new(),
            moving: Vec::new(),
            pads: Vec::new(),
            highlight: Color::TRANSPARENT,
            spot: None,
            unlined: None,
            titles: None,
            dated: None,
            leads: None,
        }
    }

    /// Shows what `says` makes of the time `at` over the span at `index`
    /// while the pointer is on it, as [`Self::titles`] shows a link's,
    /// which this needs for its ground and ink.
    pub fn dated(mut self, index: usize, at: u64, says: fn(u64) -> String) -> Self {
        self.dated = Some((index, at, says));
        self
    }

    /// Makes one link to `link` of all its text but its own links.
    pub fn leads(mut self, link: String) -> Self {
        self.leads = Some(link);
        self
    }

    /// Shows what `title` says of a link over it while the pointer is on
    /// it, as a tooltip on `ground` in `ink`.
    pub fn titles(mut self, title: fn(&str) -> Option<String>, ground: Color, ink: Color) -> Self {
        self.titles = Some((title, ground, ink));
        self
    }

    /// Says which link a right press was on, before the menu it opens is
    /// asked for.
    pub fn link_menu(mut self, on: fn(String) -> M) -> Self {
        self.on_link_menu = Some(on);
        self
    }

    /// Leaves links that start with `prefix` without the line the pointer
    /// draws under a link: those that open a card from a picture.
    pub fn unlined(mut self, prefix: &'static str) -> Self {
        self.unlined = Some(prefix);
        self
    }

    /// The message it's a piece of, which a selection started on it names.
    pub fn item(mut self, item: Option<Arc<str>>) -> Self {
        self.item = item;
        self
    }

    /// Keeps the place of a link pressed in `spot`, from the press
    /// (`App::pressed_spot` puts it in the window).
    pub fn spot(mut self, spot: &'a std::cell::Cell<Rectangle>) -> Self {
        self.spot = Some(spot);
        self
    }

    /// Pictures drawn over its spans, by the span's place, each square in
    /// the span's room on its line.
    pub fn pictures(mut self, pictures: Vec<(usize, iced::advanced::image::Handle)>) -> Self {
        self.pictures = pictures;
        self
    }

    /// Pictures that move, over its spans as [`Self::pictures`] are.
    pub fn moving(mut self, moving: Vec<(usize, Box<dyn Moving + 'a>)>) -> Self {
        self.moving = moving;
        self
    }

    /// The spans that are [`PAD`]s, by place, in order: they take room, and
    /// are no part of the text it reports, or that a selection counts.
    pub fn pads(mut self, pads: Vec<usize>) -> Self {
        self.pads = pads;
        self
    }

    /// What it's shaped from: its text, and the size and wrapping it's
    /// shaped at, so a change of text size shapes it again.
    fn shaped_stamp(&self) -> u64 {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.stamp.hash(&mut hasher);
        self.size.to_bits().hash(&mut hasher);
        self.line_height.to_bits().hash(&mut hasher);
        self.fill.hash(&mut hasher);
        hasher.finish()
    }

    pub fn size(mut self, size: f32, line_height: f32) -> Self {
        self.size = size;
        self.line_height = line_height;
        self
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    pub fn fill(mut self) -> Self {
        self.fill = true;
        self
    }

    /// One line that ends in "…" where it doesn't fit, as
    /// [`crate::elide`] cuts plain text, its pictures past the cut left
    /// out. As that, it counts as its row's filling part.
    pub fn elided(mut self) -> Self {
        self.elided = true;
        self
    }

    pub fn starts(mut self, starts: bool) -> Self {
        self.starts = starts;
        self
    }

    pub fn selection(mut self, selected: Part, dragging: bool, highlight: Color) -> Self {
        self.selected = selected;
        self.dragging = dragging;
        self.highlight = highlight;
        self
    }

    /// The link under `at`, from the piece's top left.
    fn link_at(&self, state: &State, at: iced::Vector) -> Option<&str> {
        let index = state.span_at(at)?;
        match self.spans.get(index)?.link {
            Some(link) => Some(link),
            None => self.leads.as_deref(),
        }
    }

    /// What the pointer at `cursor` underlines of a piece at `bounds`, but
    /// for a link that's [`Self::unlined`].
    fn lined(&self, state: &State, bounds: Rectangle, cursor: mouse::Cursor) -> Option<Lined> {
        let at = cursor.position_over(bounds)? - state.placed(bounds).position();
        let index = state.span_at(at)?;
        match self.spans.get(index).and_then(|span| span.link) {
            Some(link) => self
                .unlined
                .is_none_or(|prefix| !link.starts_with(prefix))
                .then_some(Lined::Link(index)),
            None => self.leads.is_some().then_some(Lined::Rest),
        }
    }

    /// The tip for what the pointer at `cursor` is over, of a piece at
    /// `bounds`, and its span.
    fn titled(
        &self,
        state: &State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) -> Option<(usize, String)> {
        let (title, ..) = self.titles?;
        let at = cursor
            .position_over(bounds)
            .filter(|at| viewport.contains(*at))?;
        let index = state.span_at(at - state.placed(bounds).position())?;
        if let Some((_, at, says)) = self.dated.filter(|(dated, ..)| *dated == index) {
            return Some((index, says(at)));
        }
        let link = self.spans.get(index)?.link?;
        Some((index, title(link)?))
    }

    /// The spans of the link that starts at `from`: those after it that lead
    /// to the same place, as a link with bold words in it is several, or all
    /// the text of a piece that leads somewhere whole.
    fn link_from(&self, from: usize) -> std::ops::Range<usize> {
        let link = self.spans.get(from).and_then(|span| span.link);
        if link.is_none() && self.leads.is_some() {
            return from..self.spans.len();
        }
        let after = self.spans.iter().skip(from);
        let run = after.take_while(|span| link.is_some() && span.link == link);
        from..from + run.count()
    }

    /// Whether the keys go to a link: not to an emoji's, whose card is its
    /// picture larger.
    fn keys_go(&self, link: &str) -> bool {
        self.unlined.is_none_or(|prefix| !link.starts_with(prefix))
    }

    /// Each link as an operation meets it. Most texts have none, and are
    /// only looked over.
    fn reach_links(&self, state: &mut State, bounds: Rectangle, operation: &mut dyn Operation) {
        let mut from = 0;
        while from < self.spans.len() {
            let run = match self.spans[from].link {
                Some(link) if self.keys_go(link) => self.link_from(from),
                None if self.leads.is_some() && from == 0 => self.link_from(from),
                _ => {
                    from += 1;
                    continue;
                }
            };
            let next = run.end.max(from + 1);
            if let Some(place) = state.starts(bounds, run.clone()) {
                let joined: String;
                let words: &str = match &self.spans[run] {
                    // Said as any other, a spoiler would be out.
                    [span, ..] if covered(span) => crate::i18n::tr("Spoiler"),
                    [span] => &span.text,
                    spans => {
                        joined = spans.iter().map(|span| &*span.text).collect();
                        &joined
                    }
                };
                state.keys.reach(from, Role::Link, words, place, operation);
            }
            from = next;
        }
    }

    /// The ring round the link that starts at `from`, one round each of its
    /// lines, in its own ink.
    fn ring_link(&self, state: &State, from: usize, renderer: &mut Renderer, bounds: Rectangle) {
        let Some(span) = self.spans.get(from) else {
            return;
        };
        // A spoiler's cover is the colour of its text too.
        let ink = span.color.filter(|_| !covered(span)).unwrap_or(self.color);
        let placed = state.placed(bounds).position() - Point::ORIGIN;
        let mut lines: Vec<Rectangle> = Vec::new();
        let regions = self.link_from(from).flat_map(|index| state.regions(index));
        for region in regions.filter(|region| state.shows(bounds, *region)) {
            match lines.last_mut() {
                Some(line) if line.y == region.y => *line = line.union(&region),
                _ => lines.push(region),
            }
        }
        for line in lines {
            if let Some(line) = (line + placed).intersection(&state.seen(bounds)) {
                press::ring(renderer, line, ink, 3.0, 0.5);
            }
        }
    }

    fn mark(&self, paragraph: &Paragraph, at: Point, bounds: Rectangle) -> Mark {
        let buffer = paragraph.buffer();
        let x = (at.x - bounds.x).clamp(0.0, bounds.width);
        let y = at.y - bounds.y;
        let cursor = if y < 0.0 {
            cosmic_text::Cursor::new(0, 0)
        } else if y >= bounds.height {
            let last = buffer.lines.len().saturating_sub(1);
            cosmic_text::Cursor::new(
                last,
                buffer.lines.get(last).map_or(0, |line| line.text().len()),
            )
        } else {
            buffer.hit(x, y).unwrap_or_default()
        };
        Mark {
            row: self.row,
            part: self.part,
            line: cursor.line,
            index: without_pads(&self.spans, &self.pads, cursor.line, cursor.index),
        }
    }
}

/// Whether `span` is drawn all in one colour, its words unseen: a spoiler
/// not shown yet.
fn covered(span: &Span<'_, &str, Font>) -> bool {
    span.color.is_some_and(|ink| {
        span.highlight
            .is_some_and(|highlight| highlight.background == iced::Background::Color(ink))
    })
}

struct State {
    stamp: u64,
    /// The font system's version when shaped: a fallback font loaded since
    /// shapes the text again.
    version: iced::advanced::graphics::text::Version,
    width: f32,
    paragraph: Paragraph,
    /// Where an elided line is cut, and the ellipsis drawn there.
    cut: Option<Cut>,
    /// Where each span's text is, by the span's place, in order: worked out
    /// once as it's shaped, as every redraw asks for it.
    regions: Vec<(usize, Rectangle)>,
    /// The last place reported while dragging, so moving within a glyph
    /// reports nothing.
    reported: Option<Mark>,
    /// The span under the pointer whose link has a title, and the title.
    titled: Option<(usize, String)>,
    /// What the pointer underlines, as last drawn.
    lined: Option<Lined>,
    /// The keys' hold on its links, each by its first span's place.
    keys: Parts,
}

/// What of a piece the pointer underlines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lined {
    /// The link at this span.
    Link(usize),
    /// All its text but its own links: [`Piece::leads`].
    Rest,
}

/// Where an elided line is cut.
struct Cut {
    /// How wide what's kept of the line is.
    kept: f32,
    /// How far left of the piece the line is drawn: right to left its right
    /// end is kept, after the ellipsis.
    shift: f32,
    /// Where the ellipsis is drawn in the piece.
    at: f32,
    tail: Paragraph,
}

/// Where the byte `index` of `line`, as laid out with its [`PAD`]s, is in
/// the text without them.
fn without_pads(
    spans: &[Span<'_, &str, Font>],
    pads: &[usize],
    line: usize,
    index: usize,
) -> usize {
    let mut before = 0;
    for start in pads_in(spans, pads, line) {
        let laid = start + before;
        if index <= laid {
            break;
        }
        if index < laid + PAD.len() {
            return start;
        }
        before += PAD.len();
    }
    index - before
}

/// Where the byte `index` of `line` of the text is as laid out, with the
/// [`PAD`]s before it.
fn with_pads(spans: &[Span<'_, &str, Font>], pads: &[usize], line: usize, index: usize) -> usize {
    let before = pads_in(spans, pads, line)
        .take_while(|start| *start < index)
        .count();
    index.saturating_add(before * PAD.len())
}

/// Where each of `line`'s [`PAD`]s is in the text without them, in order.
fn pads_in(
    spans: &[Span<'_, &str, Font>],
    pads: &[usize],
    line: usize,
) -> impl Iterator<Item = usize> {
    let (mut at, mut index, mut next) = (0, 0, 0);
    pads.iter().filter_map(move |&pad| {
        for span in &spans[next..pad] {
            let text: &str = &span.text;
            at += text.matches('\n').count();
            index = match text.rfind('\n') {
                Some(end) => text.len() - end - 1,
                None => index + text.len(),
            };
        }
        next = pad + 1;
        (at == line).then_some(index)
    })
}

impl State {
    /// Where the text is laid from, in a piece at `bounds`.
    fn placed(&self, bounds: Rectangle) -> Rectangle {
        Rectangle {
            x: bounds.x - self.cut.as_ref().map_or(0.0, |cut| cut.shift),
            ..bounds
        }
    }

    /// The part of the piece its text shows in: up to the cut.
    fn seen(&self, bounds: Rectangle) -> Rectangle {
        match &self.cut {
            Some(cut) => Rectangle {
                x: self.placed(bounds).x + cut.from(),
                width: cut.kept,
                ..bounds
            },
            None => bounds,
        }
    }

    /// Whether what's at `region` of the text shows in a piece at `bounds`.
    fn shows(&self, bounds: Rectangle, region: Rectangle) -> bool {
        let seen = self.seen(bounds);
        let x = self.placed(bounds).x + region.x;
        x < seen.x + seen.width && (self.cut.is_none() || x + region.width > seen.x)
    }

    /// Where the link of `spans` starts in view, in a piece at `bounds`: the
    /// first of its lines that shows. None where the cut hides it.
    fn starts(&self, bounds: Rectangle, spans: std::ops::Range<usize>) -> Option<Rectangle> {
        let placed = self.placed(bounds).position() - Point::ORIGIN;
        spans
            .flat_map(|index| self.regions(index))
            .find(|region| self.shows(bounds, *region))
            .and_then(|region| (region + placed).intersection(&self.seen(bounds)))
    }

    /// The span under `at`, from the piece's top left. The text answers the
    /// last one of a line for the blank after it, which is none's.
    fn span_at(&self, at: iced::Vector) -> Option<usize> {
        /// Lines of one piece may stand a little apart.
        const NEAR: f32 = 3.0;
        let at = Point::ORIGIN + at;
        let index = self.paragraph.hit_span(at)?;
        self.regions(index)
            .any(|region| {
                (region.x..=region.x + region.width).contains(&at.x)
                    && (region.y - NEAR..=region.y + region.height + NEAR).contains(&at.y)
            })
            .then_some(index)
    }

    /// Where the span at `index` is, from the piece's top left: a region
    /// for each of its lines.
    fn regions(&self, index: usize) -> impl Iterator<Item = Rectangle> {
        let start = self.regions.partition_point(|(span, _)| *span < index);
        self.regions[start..]
            .iter()
            .take_while(move |(span, _)| *span == index)
            .map(|(_, region)| *region)
    }
}

/// Where each span's glyphs are, by the span's place, in one walk of the
/// text. iced's own `span_bounds` walks it all for each span, which a
/// message of a thousand code spans made of every frame, and takes glyphs
/// to run rightwards: those of a right-to-left line, which come right to
/// left, got a region beside them, and a span that's in two places on a
/// line, as mixed directions leave one, only its first.
fn span_regions(paragraph: &Paragraph) -> Vec<(usize, Rectangle)> {
    let mut regions: Vec<(usize, Rectangle)> = Vec::new();
    for run in paragraph.buffer().layout_runs() {
        // The glyphs before in the same span and line go on in its region.
        let line = regions.len();
        for glyph in run.glyphs {
            let here = Rectangle::new(
                Point::new(glyph.x, run.line_top + glyph.y),
                Size::new(glyph.w, glyph.line_height_opt.unwrap_or(run.line_height)),
            );
            match regions[line..].last_mut() {
                Some((span, region)) if *span == glyph.metadata && region.y == here.y => {
                    let end = (region.x + region.width).max(here.x + here.width);
                    region.x = region.x.min(here.x);
                    region.width = end - region.x;
                }
                _ => regions.push((glyph.metadata, here)),
            }
        }
    }
    // Stable: a span's own regions stay in their lines' order.
    regions.sort_by_key(|(span, _)| *span);
    regions
}

/// `content` on one line in the piece's own font, never wrapped.
fn one_line(content: &str, size: f32, line_height: f32) -> Paragraph {
    Paragraph::with_text(text::Text {
        content,
        bounds: Size::INFINITE,
        size: Pixels(size),
        line_height: LineHeight::Absolute(Pixels(line_height)),
        font: REGULAR,
        align_x: text::Alignment::Default,
        align_y: iced::alignment::Vertical::Top,
        shaping: text::Shaping::Advanced,
        wrapping: Wrapping::None,
    })
}

/// Where a line shaped in `whole` is cut so that it and an ellipsis
/// `tail` wide fit in `room`: the end of the last glyph that does, from
/// the side the line is read from.
fn cut_across(whole: &Paragraph, room: f32, tail: Paragraph) -> Cut {
    let wide = tail.min_width();
    let mut cut = Cut {
        kept: 0.0,
        shift: 0.0,
        at: 0.0,
        tail,
    };
    if let Some(run) = whole.buffer().layout_runs().next() {
        let ends = run.glyphs.iter().map(|glyph| glyph.x + glyph.w);
        let right = ends.fold(0.0, f32::max);
        for glyph in run.glyphs {
            let kept = if run.rtl {
                right - glyph.x
            } else {
                glyph.x + glyph.w
            };
            if kept > room - wide {
                break;
            }
            cut.kept = kept;
        }
        if run.rtl {
            cut.shift = right - cut.kept - wide;
        } else {
            cut.at = cut.kept;
        }
    }
    cut
}

impl Cut {
    /// Where what's kept begins on the line as it's laid out.
    fn from(&self) -> f32 {
        if self.at < self.kept {
            self.shift + self.tail.min_width()
        } else {
            0.0
        }
    }
}

impl<M> Widget<M, Theme, Renderer> for Piece<'_, M> {
    fn size(&self) -> Size<Length> {
        Size::new(
            if self.fill || self.elided {
                Length::Fill
            } else {
                Length::Shrink
            },
            Length::Shrink,
        )
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            stamp: 0,
            version: Default::default(),
            width: -1.0,
            paragraph: Paragraph::default(),
            cut: None,
            regions: Vec::new(),
            reported: None,
            titled: None,
            lined: None,
            keys: Parts::default(),
        })
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let state = tree.state.downcast_mut::<State>();
        let width = limits.max().width;
        let version = iced::advanced::graphics::text::font_system()
            .read()
            .expect("font system")
            .version();
        let stamp = self.shaped_stamp();
        let same = state.stamp == stamp && state.version == version && state.width == width;
        if state.stamp != stamp || state.version != version {
            state.paragraph = Paragraph::with_spans(text::Text {
                content: self.spans.as_slice(),
                bounds: Size::new(width, f32::INFINITY),
                size: Pixels(self.size),
                line_height: LineHeight::Absolute(Pixels(self.line_height)),
                font: REGULAR,
                align_x: text::Alignment::Default,
                align_y: iced::alignment::Vertical::Top,
                shaping: text::Shaping::Advanced,
                wrapping: if self.fill {
                    Wrapping::WordOrGlyph
                } else {
                    Wrapping::None
                },
            });
            state.stamp = stamp;
            state.version = version;
            state.width = width;
        } else if state.width != width {
            state.paragraph.resize(Size::new(width, f32::INFINITY));
            state.width = width;
        }
        let bounds = state.paragraph.min_bounds();
        if !same {
            state.regions = span_regions(&state.paragraph);
            state.cut = (self.elided && bounds.width > width + 0.5).then(|| {
                let tail = one_line("…", self.size, self.line_height);
                cut_across(&state.paragraph, width, tail)
            });
        }
        let width = if self.fill {
            width
        } else if let Some(cut) = &state.cut {
            (cut.kept + cut.tail.min_width()).min(width)
        } else {
            bounds.width.min(width)
        };
        layout::Node::new(Size::new(width, bounds.height))
    }

    /// Its text, for operations that look for text, as iced's own text
    /// widgets report theirs, and its links, for the keys to go among. A
    /// focus operation follows most messages and walks every piece in view,
    /// so one run's text goes as it is and several are joined in one buffer
    /// kept for it, not a new string each time.
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.reach_links(tree.state.downcast_mut(), layout.bounds(), operation);
        thread_local! {
            static JOINED: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
        }
        if let [span] = &self.spans[..] {
            operation.text(None, layout.bounds(), &span.text);
            return;
        }
        JOINED.with_borrow_mut(|joined| {
            joined.clear();
            let text = self.spans.iter().enumerate();
            joined.extend(
                text.filter(|(index, _)| self.pads.binary_search(index).is_err())
                    .map(|(_, span)| &*span.text),
            );
            operation.text(None, layout.bounds(), joined);
        });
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
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        let placed = state.placed(bounds);
        if let Event::Mouse(mouse::Event::ButtonPressed(_)) = event {
            state.keys.mouse(shell);
        }
        // A redraw draws it as the pointer is; a move asks for one when it
        // changes, as nothing else would: a dragged selection too.
        let moved = matches!(
            event,
            Event::Mouse(mouse::Event::CursorMoved { .. } | mouse::Event::CursorLeft)
        );
        if moved
            || matches!(
                event,
                Event::Window(iced::window::Event::RedrawRequested(_))
            )
        {
            let lined = self.lined(state, bounds, cursor);
            if state.lined != lined {
                state.lined = lined;
                if moved {
                    shell.request_redraw();
                }
            }
        }
        match event {
            // The window presses the link with the keys where it is, so its
            // card opens there; held down, the key does it once.
            Event::Keyboard(_) => {
                if let Some((_, true)) = state.keys.pressing(event) {
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(at) = cursor.position_over(bounds)
                    && viewport.contains(at)
                {
                    // A press on a link follows it.
                    if let Some(link) = self.link_at(state, at - placed.position()) {
                        // Where the pointer is in the window, for a card to open beside.
                        let window = cursor.land().position().unwrap_or(at);
                        if let Some(spot) = self.spot {
                            let local = Point::ORIGIN + (at - placed.position());
                            if let Some(region) =
                                state.paragraph.hit_span(local).and_then(|index| {
                                    state
                                        .regions(index)
                                        .find(|region| region.contains(local))
                                        .or_else(|| state.regions(index).next())
                                })
                            {
                                // From the press, which the window knows the
                                // place of: a list scrolled has moved this.
                                spot.set(region - (local - Point::ORIGIN));
                            }
                        }
                        shell.publish((self.on_link)(link.to_owned(), window));
                        shell.capture_event();
                        return;
                    }
                    let Some(item) = self.item.clone().filter(|_| self.starts) else {
                        return;
                    };
                    let mark = self.mark(&state.paragraph, at, placed);
                    state.reported = Some(mark);
                    shell.publish((self.on_select)(Select::Start(mark, item)));
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
                if let Some(on) = self.on_link_menu
                    && let Some(at) = cursor.position_over(bounds)
                    && viewport.contains(at)
                    && let Some(link) = self.link_at(state, at - placed.position())
                {
                    shell.publish(on(link.to_owned()));
                }
            }
            Event::Window(iced::window::Event::RedrawRequested(now)) => {
                // Scrolled under a pointer that rests, the text moves and no
                // move of the pointer comes.
                if !self.dragging && self.titles.is_some() {
                    let titled = self.titled(state, bounds, cursor, viewport);
                    if state.titled != titled {
                        state.titled = titled;
                        shell.invalidate_layout();
                    }
                }
                for (index, moving) in &self.moving {
                    for region in state.regions(*index) {
                        if !state.shows(bounds, region) {
                            continue;
                        }
                        let at = square_in(placed, region).position();
                        if let Some(due) = moving.redraw(at, viewport, *now) {
                            shell.request_redraw_at(due);
                        }
                    }
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { .. } | mouse::Event::CursorLeft)
                if !self.dragging && self.titles.is_some() =>
            {
                let titled = self.titled(state, bounds, cursor, viewport);
                if state.titled != titled {
                    state.titled = titled;
                    // The tooltip is an overlay, which iced makes again
                    // with the layout.
                    shell.invalidate_layout();
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) if self.dragging => {
                // The pointer as the scrollable translates it (the event's own
                // position is the window's).
                let Some(position) = cursor.land().position() else {
                    return;
                };
                // Over this piece, or beside it at its height: the text
                // fills the row, so it takes the gutter and the margin; the
                // author and time take only what's over them, and the time
                // what's right of it.
                let level = position.y >= bounds.y && position.y < bounds.y + bounds.height;
                let beside = match self.part {
                    part if part >= FIRST_PART => true,
                    0 => position.x < bounds.x + bounds.width,
                    _ => position.x >= bounds.x,
                };
                if level
                    && beside
                    && viewport.contains(position)
                    && let Some(item) = &self.item
                {
                    let mark = self.mark(&state.paragraph, position, placed);
                    if state.reported != Some(mark) {
                        state.reported = Some(mark);
                        shell.publish((self.on_select)(Select::To(mark, item.clone())));
                    }
                }
            }
            _ => {}
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        use iced::advanced::{Renderer as _, text::Renderer as _};
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        let (placed, seen) = (state.placed(bounds), state.seen(bounds));
        let range = match self.selected {
            Part::None => None,
            Part::All => Some((
                cosmic_text::Cursor::new(0, 0),
                cosmic_text::Cursor::new(usize::MAX, usize::MAX),
            )),
            Part::Range(from, to) => {
                let laid = |(line, index)| {
                    let index = with_pads(&self.spans, &self.pads, line, index);
                    cosmic_text::Cursor::new(line, index)
                };
                Some((laid(from), laid(to)))
            }
        };
        if let Some((from, to)) = range {
            for run in state.paragraph.buffer().layout_runs() {
                for (x, width) in crate::bidi::marked(&run, from, to) {
                    let rect = Rectangle::new(
                        Point::new(placed.x + x, bounds.y + run.line_top),
                        Size::new(width, run.line_height),
                    );
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: rect,
                            ..Default::default()
                        },
                        self.highlight,
                    );
                }
                // An empty line in the middle of a selection shows a sliver.
                if run.glyphs.is_empty() && from.line < run.line_i && to.line > run.line_i {
                    let rect = Rectangle::new(
                        Point::new(bounds.x, bounds.y + run.line_top),
                        Size::new(4.0, run.line_height),
                    );
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: rect,
                            ..Default::default()
                        },
                        self.highlight,
                    );
                }
            }
        }
        // Inline code's and spoilers' grounds, struck text's line, and the
        // line under underlined text (Discord's `__text__`) and under the
        // link the pointer is on, as iced's rich text draws them.
        let lined = self.lined(state, bounds, cursor);
        let translation = placed.position() - Point::ORIGIN;
        for (index, span) in self.spans.iter().enumerate() {
            let under = match lined {
                Some(Lined::Link(link)) => link == index,
                Some(Lined::Rest) => span.link.is_none(),
                None => false,
            };
            if span.highlight.is_none() && !span.strikethrough && !span.underline && !under {
                continue;
            }
            // Only what shows of the paragraph: one that doesn't wrap runs
            // on past the piece, which its container clips.
            let shown = match state.cut {
                Some(_) => seen,
                None => bounds.expand(4.0),
            };
            let regions: Vec<Rectangle> = state
                .regions(index)
                .filter_map(|region| {
                    (region + translation)
                        .intersection(&shown)
                        .map(|region| region - translation)
                })
                .collect();
            if let Some(highlight) = span.highlight {
                for (line, region) in regions.iter().enumerate() {
                    // Its sides' padding is where it starts and ends, not
                    // where it wraps.
                    let mut padding = span.padding;
                    if line > 0 {
                        padding.left = 0.0;
                    }
                    if line + 1 < regions.len() {
                        padding.right = 0.0;
                    }
                    let region = Rectangle::new(
                        region.position() - iced::Vector::new(padding.left, padding.top),
                        region.size() + Size::new(padding.x(), padding.y()),
                    );
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: region + translation,
                            border: highlight.border,
                            ..Default::default()
                        },
                        highlight.background,
                    );
                }
            }
            let size = span.size.map_or(self.size, |size| size.0);
            let baseline = size + (self.line_height - size) / 2.0;
            let color = span.color.unwrap_or(self.color);
            for region in &regions {
                let mut line = |y: f32| {
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: Rectangle::new(
                                region.position() + translation + iced::Vector::new(0.0, y),
                                Size::new(region.width, 1.0),
                            ),
                            ..Default::default()
                        },
                        color,
                    );
                };
                if under || span.underline {
                    line(baseline - size * 0.08);
                }
                if span.strikethrough {
                    line(baseline - size / 2.0 + size * 0.2);
                }
            }
        }
        if let Some(cut) = &state.cut {
            // Clipped across to the cut only: marks above or below the
            // line show.
            let kept = Rectangle {
                x: seen.x,
                width: seen.width,
                ..*viewport
            };
            if let Some(kept) = kept.intersection(viewport) {
                renderer.fill_paragraph(&state.paragraph, placed.position(), self.color, kept);
            }
            let after = Point::new(bounds.x + cut.at, bounds.y);
            renderer.fill_paragraph(&cut.tail, after, self.color, *viewport);
        } else {
            renderer.fill_paragraph(&state.paragraph, bounds.position(), self.color, *viewport);
        }
        for (index, picture) in &self.pictures {
            for region in state.regions(*index) {
                if !state.shows(bounds, region) {
                    continue;
                }
                let at = square_in(placed, region);
                crate::widgets::draw_picture(renderer, picture, at, [0.0; 4], 1.0);
            }
        }
        for (index, moving) in &self.moving {
            for region in state.regions(*index) {
                if !state.shows(bounds, region) {
                    continue;
                }
                moving.draw(renderer, square_in(placed, region).position());
            }
        }
        if let Some(held) = state.keys.held() {
            self.ring_link(state, held, renderer, bounds);
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        _renderer: &Renderer,
        _viewport: &Rectangle,
        translation: iced::Vector,
    ) -> Option<iced::advanced::overlay::Element<'b, M, Theme, Renderer>> {
        let (_, ground, ink) = self.titles?;
        let state = tree.state.downcast_ref::<State>();
        let (index, title) = state.titled.as_ref()?;
        let region = state.regions(*index).next()?;
        let placed = state.placed(layout.bounds());
        let anchor = region + (placed.position() - Point::ORIGIN) + translation;
        Some(iced::advanced::overlay::Element::new(Box::new(Title {
            text: title.clone(),
            anchor,
            ground,
            ink,
            paragraph: Paragraph::default(),
        })))
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        let bounds = layout.bounds();
        let state = tree.state.downcast_ref::<State>();
        if let Some(at) = cursor.position_over(bounds)
            && self
                .link_at(state, at - state.placed(bounds).position())
                .is_some()
        {
            return mouse::Interaction::Pointer;
        }
        if self.starts && cursor.is_over(bounds) {
            mouse::Interaction::Text
        } else {
            mouse::Interaction::default()
        }
    }
}

impl<'a, M: 'a> From<Piece<'a, M>> for Element<'a, M> {
    fn from(piece: Piece<'a, M>) -> Self {
        Element::new(piece)
    }
}

/// A link's title over it, as the window's tooltip shows a label: 14 px
/// bold, 32 px tall, over the link, or under it at the window's top.
struct Title {
    text: String,
    /// The link's first line in the window.
    anchor: Rectangle,
    ground: Color,
    ink: Color,
    paragraph: Paragraph,
}

impl<M> iced::advanced::overlay::Overlay<M, Theme, Renderer> for Title {
    fn layout(&mut self, _renderer: &Renderer, bounds: Size) -> layout::Node {
        const GAP: f32 = 6.0;
        self.paragraph = Paragraph::with_text(text::Text {
            content: self.text.as_str(),
            bounds: Size::INFINITE,
            size: Pixels(14.0),
            line_height: LineHeight::Absolute(Pixels(18.0)),
            font: crate::fonts::BOLD,
            align_x: text::Alignment::Default,
            align_y: iced::alignment::Vertical::Top,
            shaping: text::Shaping::Advanced,
            wrapping: Wrapping::None,
        });
        let size = Size::new(self.paragraph.min_bounds().width + 20.0, 32.0);
        let x = (self.anchor.center_x() - size.width / 2.0)
            .min(bounds.width - size.width - 8.0)
            .max(8.0);
        let above = self.anchor.y - GAP - size.height;
        let y = if above >= 0.0 {
            above
        } else {
            self.anchor.y + self.anchor.height + GAP
        };
        layout::Node::new(size).move_to(Point::new(x, y))
    }

    fn draw(
        &self,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
    ) {
        use iced::advanced::{Renderer as _, text::Renderer as _};
        let bounds = layout.bounds();
        renderer.fill_quad(
            renderer::Quad {
                bounds,
                border: iced::Border {
                    radius: 6.0.into(),
                    ..iced::Border::default()
                },
                shadow: iced::Shadow {
                    color: Color {
                        a: 0.5,
                        ..Color::BLACK
                    },
                    offset: iced::Vector::new(0.0, 3.0),
                    blur_radius: 12.0,
                },
                ..Default::default()
            },
            self.ground,
        );
        renderer.fill_paragraph(
            &self.paragraph,
            Point::new(bounds.x + 10.0, bounds.y + 7.0),
            self.ink,
            bounds,
        );
    }
}

/// The square a span's picture fills: as wide as the span's room on its
/// line, in the middle of the line's height, in a piece at `bounds`.
fn square_in(bounds: Rectangle, region: Rectangle) -> Rectangle {
    let side = region.width;
    Rectangle::new(
        Point::new(
            bounds.x + region.x,
            bounds.y + region.y + (region.height - side) / 2.0,
        ),
        Size::new(side, side),
    )
}

/// The text a piece shows, as lines, for copying: the spans' text joined.
pub fn copied(text: &str, part: Part) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let (from, to) = match part {
        Part::None => return String::new(),
        Part::All => return text.to_owned(),
        Part::Range(from, to) => (from, to),
    };
    let mut out = String::new();
    for (index, line) in lines.iter().enumerate() {
        if index < from.0 || index > to.0 {
            continue;
        }
        let start = if index == from.0 {
            from.1.min(line.len())
        } else {
            0
        };
        let end = if index == to.0 {
            to.1.min(line.len())
        } else {
            line.len()
        };
        if index > from.0 {
            out.push('\n');
        }
        if start < end && line.is_char_boundary(start) && line.is_char_boundary(end) {
            out.push_str(&line[start..end]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(size: f32) -> Piece<'static, ()> {
        Piece::new(vec![Span::new("hello")], 0, 0, |_, _| (), |_| ()).size(size, size + 6.0)
    }

    /// A link's line, and an embed title's, comes and goes with the pointer
    /// even while what plays has only itself drawn: the move asks for it,
    /// with a selection dragged too.
    #[test]
    fn a_link_under_the_pointer_asks_for_its_line() {
        use crate::testing::moves;
        let linked = |link: &'static str| {
            let span = Span::new("hello").link(link);
            Piece::new(vec![span], 0, 0, |_, _| (), |_| ()).fill()
        };
        let size = Size::new(300.0, 40.0);
        let on = Some(Point::new(8.0, 10.0));
        let further = Some(Point::new(14.0, 10.0));
        let beside = Some(Point::new(290.0, 10.0));
        let way = [beside, on, further, beside, on, None];
        let asks = [false, true, false, true, true, true];
        let page = "https://example.com";
        assert_eq!(moves(linked(page), size, &way), asks, "a link");
        let title = piece(16.0).fill().leads(page.to_owned());
        assert_eq!(moves(title, size, &way), asks, "an embed's title");
        let dragged = linked(page).selection(Part::None, true, Color::WHITE);
        assert_eq!(moves(dragged, size, &way), asks, "a selection dragged");
        let card = linked("card:1").unlined("card:");
        assert_eq!(moves(card, size, &way), [false; 6], "no line under it");
        assert_eq!(moves(piece(16.0).fill(), size, &way), [false; 6], "text");
    }

    #[test]
    fn a_new_text_size_shapes_it_again() {
        assert_eq!(piece(16.0).shaped_stamp(), piece(16.0).shaped_stamp());
        assert_ne!(piece(16.0).shaped_stamp(), piece(20.0).shaped_stamp());
    }

    /// `content` wrapped in `width`: where each of its lines starts in it,
    /// and how wide the line is.
    fn wrapped(content: &str, width: f32) -> Vec<(usize, f32)> {
        let paragraph = Paragraph::with_text(text::Text {
            content,
            bounds: Size::new(width, f32::INFINITY),
            size: Pixels(14.0),
            line_height: LineHeight::Absolute(Pixels(18.0)),
            font: REGULAR,
            align_x: text::Alignment::Default,
            align_y: iced::alignment::Vertical::Top,
            shaping: text::Shaping::Advanced,
            wrapping: Wrapping::WordOrGlyph,
        });
        let runs = paragraph.buffer().layout_runs();
        runs.map(|run| {
            assert!(run.glyphs[0].x < 0.01, "{content:?}: a line starts inside");
            (run.glyphs[0].start, run.line_w)
        })
        .collect()
    }

    /// Of a long run of spaces at a soft wrap, all but two began the next
    /// line, which looked indented by as many.
    #[test]
    fn spaces_at_a_soft_wrap_dont_start_the_next_line() {
        let words = "Organismo infettivo pluricellulare";
        let room = one_line(words, 14.0, 18.0).min_width() + 30.0;
        for count in [1, 2, 3, 9, 16, 40, 200] {
            let text = format!("{words}{}discord.gg/backdoor666", " ".repeat(count));
            let lines = wrapped(&text, room);
            let starts: Vec<usize> = lines.iter().map(|(start, _)| *start).collect();
            assert_eq!(starts, [0, words.len() + count], "{count} spaces");
            assert!(lines[0].1 <= room, "{count} spaces: {lines:?} in {room}");
        }
        // After a line break as written they stay, and those that end the
        // text add no line.
        assert_eq!(wrapped("a\n   b", 200.0).len(), 2);
        assert_eq!(wrapped("a\n   b", 200.0)[1].0, 0);
        assert_eq!(
            wrapped(&format!("{words}{}", " ".repeat(200)), room).len(),
            1
        );
    }

    /// Inline code's room at its sides is no part of the text a selection
    /// counts and copies.
    #[test]
    fn a_selection_counts_no_pads() {
        // "a\nb" "[pad]" "code" "[pad]" "c"
        let spans = ["a\nb", PAD, "code", PAD, "c"].map(Span::new);
        let (pads, pad) = ([1, 3], PAD.len());
        for (index, laid) in [(0, 0), (1, 1), (2, 2 + pad), (5, 5 + pad), (6, 6 + 2 * pad)] {
            assert_eq!(with_pads(&spans, &pads, 1, index), laid, "{index}");
            assert_eq!(without_pads(&spans, &pads, 1, laid), index, "{laid}");
        }
        assert_eq!(without_pads(&spans, &pads, 1, 1 + pad), 1, "past the pad");
        assert_eq!(without_pads(&spans, &pads, 1, 2), 1, "in the pad");
        assert_eq!(with_pads(&spans, &pads, 0, 1), 1, "another line");
        assert_eq!(with_pads(&spans, &pads, 1, usize::MAX), usize::MAX);
    }

    /// 4,000 Arabic letters with no space, which the interface's font lacks,
    /// took a time that grew with the square of their number.
    #[test]
    fn a_very_long_arabic_word_is_shaped_at_once() {
        crate::testing::install_fonts();
        let word = "مرحبا".repeat(800);
        assert_eq!(word.chars().count(), 4_000);
        let started = std::time::Instant::now();
        let shaped = one_line(&word, 14.0, 18.0);
        let took = started.elapsed();
        assert!(took.as_secs() < 5, "{took:?}");
        let mut seen = vec![false; word.len()];
        for glyph in shaped.buffer().layout_runs().flat_map(|run| run.glyphs) {
            seen[glyph.start..glyph.end].fill(true);
        }
        assert!(seen.iter().all(|seen| *seen), "every letter has a glyph");
    }

    /// `words` shaped as spans, in `room`.
    fn spanned(words: &[&'static str], room: f32) -> Paragraph {
        let spans: Vec<Span<'_, (), Font>> = words.iter().map(|word| Span::new(*word)).collect();
        Paragraph::with_spans(text::Text {
            content: spans.as_slice(),
            bounds: Size::new(room, f32::INFINITY),
            size: Pixels(14.0),
            line_height: LineHeight::Absolute(Pixels(18.0)),
            font: REGULAR,
            align_x: text::Alignment::Default,
            align_y: iced::alignment::Vertical::Top,
            shaping: text::Shaping::Advanced,
            wrapping: Wrapping::WordOrGlyph,
        })
    }

    /// Left to right they're iced's own, a region for each line.
    #[test]
    fn each_spans_regions_are_where_iced_has_them() {
        let paragraph = spanned(
            &["some ", "words that wrap more than once", "\nand", " on"],
            90.0,
        );
        let regions = span_regions(&paragraph);
        for span in 0..4 {
            let own: Vec<Rectangle> = regions
                .iter()
                .filter(|(place, _)| *place == span)
                .map(|(_, region)| *region)
                .collect();
            let iced = paragraph.span_bounds(span);
            assert_eq!(own.len(), iced.len(), "span {span}");
            for (own, iced) in own.iter().zip(&iced) {
                assert_eq!(own.position(), iced.position(), "span {span}");
                assert!((own.width - iced.width).abs() < 0.05, "{own:?} {iced:?}");
                assert_eq!(own.height, iced.height, "span {span}");
            }
        }
        assert!(regions.iter().filter(|(span, _)| *span == 1).count() > 1);
        assert!(regions.is_sorted_by_key(|(span, _)| *span));
    }

    /// A right-to-left line's glyphs come from its right: a spoiler's cover
    /// or a code's ground lay to the right of its words, past the line.
    #[test]
    fn a_right_to_left_spans_region_is_over_its_words() {
        let paragraph = spanned(&["שלום ", "עולם גדול", " טוב"], 400.0);
        let regions = span_regions(&paragraph);
        for span in 0..3 {
            let (mut left, mut right) = (f32::MAX, f32::MIN);
            for run in paragraph.buffer().layout_runs() {
                assert!(run.rtl);
                for glyph in run.glyphs.iter().filter(|glyph| glyph.metadata == span) {
                    left = left.min(glyph.x);
                    right = right.max(glyph.x + glyph.w);
                }
            }
            let found: Vec<_> = regions.iter().filter(|(place, _)| *place == span).collect();
            let [(_, region)] = found[..] else {
                panic!("one region for span {span}: {found:?}");
            };
            assert!((region.x - left).abs() < 0.05, "{region:?} from {left}");
            assert!(
                (region.x + region.width - right).abs() < 0.05,
                "{region:?} to {right}"
            );
        }
    }

    /// The room is as wide as its size says, and goes to the next line
    /// with its code.
    #[test]
    fn a_pad_takes_its_size_and_stays_by_its_code() {
        let shaped = |room: f32| {
            let pad = || Span::<(), Font>::new(PAD).size(2.8);
            let spans = [Span::new("some "), pad(), Span::new("code"), pad()];
            Paragraph::with_spans(text::Text {
                content: &spans[..],
                bounds: Size::new(room, f32::INFINITY),
                size: Pixels(14.0),
                line_height: LineHeight::Absolute(Pixels(18.0)),
                font: REGULAR,
                align_x: text::Alignment::Default,
                align_y: iced::alignment::Vertical::Top,
                shaping: text::Shaping::Advanced,
                wrapping: Wrapping::WordOrGlyph,
            })
        };
        let line = shaped(f32::INFINITY);
        let before = line.span_bounds(0)[0];
        let code = line.span_bounds(2)[0];
        let gap = code.x - before.x - before.width;
        assert!((gap - 2.8).abs() < 0.05, "{before:?} {code:?}");
        let after = line.min_width() - code.x - code.width;
        assert!((after - 2.8).abs() < 0.05, "{after}");
        assert!((line.min_height() - 18.0).abs() < 0.01, "as tall as text");
        // Room for the pad alone after "some ".
        let code = shaped(before.width + 4.0).span_bounds(2)[0];
        assert!((code.x - 2.8).abs() < 0.05 && code.y > 17.0, "{code:?}");
    }

    #[test]
    fn a_line_is_cut_after_the_last_glyph_the_ellipsis_leaves_room_for() {
        crate::testing::install_fonts();
        let whole = one_line("hello hello", 16.0, 22.0);
        for room in [32.0, 48.0, whole.min_width() - 1.0] {
            let tail = one_line("…", 16.0, 22.0);
            let wide = tail.min_width();
            let cut = cut_across(&whole, room, tail);
            let at = cut.kept;
            assert!(at > 0.0 && at + wide <= room, "cut at {at} in {room}");
            assert_eq!((cut.at, cut.shift, cut.from()), (at, 0.0, 0.0));
        }
        let cut = cut_across(&whole, 5.0, one_line("…", 16.0, 22.0));
        assert_eq!(cut.kept, 0.0);
    }

    /// Its right end, where it's read from, with the ellipsis left of it:
    /// cut from the left there was nothing but the ellipsis.
    #[test]
    fn a_line_right_to_left_keeps_its_right_end() {
        crate::testing::install_fonts();
        let whole = one_line("שלום עולם ושלום לכולם", 16.0, 22.0);
        let full = whole.min_width();
        let tail = one_line("…", 16.0, 22.0);
        let wide = tail.min_width();
        let room = full * 0.6;
        let cut = cut_across(&whole, room, tail);
        assert!(cut.kept > room * 0.5 && cut.kept + wide <= room);
        assert_eq!(cut.at, 0.0, "the ellipsis at the left");
        let glyphs = whole.buffer().layout_runs().next().expect("a line").glyphs;
        let right = glyphs[0].x + glyphs[0].w;
        assert!((cut.from() + cut.kept - right).abs() < 0.1);
        assert!((cut.from() - cut.shift - wide).abs() < 0.1, "after it");
    }

    /// Where the direction turned at a word that didn't fit, the line didn't
    /// end, and the word ran out of the room.
    #[test]
    fn a_word_after_a_turn_of_direction_wraps() {
        crate::testing::install_fonts();
        for text in [
            "hello world and שלום עולם again",
            "שלום עולם hello world ושלום again לכולם",
            "price 20 שלום (hello) עולם, 45 more",
        ] {
            let whole = spanned(&[text], f32::INFINITY).min_width();
            for room in (60..whole as usize).step_by(3) {
                let paragraph = spanned(&[text], room as f32);
                let mut seen = vec![false; text.len()];
                for run in paragraph.buffer().layout_runs() {
                    // Blanks may hang past the edge.
                    let inked = run
                        .glyphs
                        .iter()
                        .filter(|glyph| !text[glyph.start..glyph.end].trim().is_empty());
                    for glyph in inked {
                        assert!(
                            glyph.x > -0.5 && glyph.x + glyph.w < room as f32 + 0.5,
                            "{text:?} in {room}: {} at {}",
                            &text[glyph.start..glyph.end],
                            glyph.x
                        );
                        seen[glyph.start..glyph.end].fill(true);
                    }
                }
                let lost = text
                    .char_indices()
                    .find(|(at, c)| !c.is_whitespace() && !seen[*at]);
                assert_eq!(lost, None, "{text:?} in {room}");
            }
        }
    }

    /// The blank a link leaves at the end of a wrapped line is no part of it.
    #[test]
    fn a_wrapped_lines_blank_isnt_the_link_before_it() {
        let wrapped = || {
            let spans = vec![
                Span::new("hello").link("https://example.com"),
                Span::new(" pluricellularorganism"),
            ];
            Piece::new(spans, 0, 0, |_, _| (), |_| ())
                .size(14.0, 20.0)
                .fill()
        };
        let way = [Some(Point::new(165.0, 10.0)), Some(Point::new(8.0, 10.0))];
        let asks = crate::testing::moves(wrapped(), Size::new(170.0, 60.0), &way);
        assert_eq!(asks, [false, true]);
    }

    /// A list scrolled under a pointer that rests: the tip goes with no move.
    #[test]
    fn a_tip_goes_as_its_text_is_scrolled_away() {
        use iced::mouse::{self, Cursor};
        use iced_runtime::{
            UserInterface,
            core::clipboard,
            user_interface::{Cache, State},
        };
        crate::testing::install_fonts();
        let made = <iced::Renderer as iced::advanced::renderer::Headless>::new(
            Font::DEFAULT,
            Pixels(16.0),
            None,
        );
        let mut renderer = iced::futures::executor::block_on(made).expect("a headless renderer");
        let titled = Piece::new(
            vec![Span::new("hello").link("https://example.com")],
            0,
            0,
            |_, _| (),
            |_| (),
        )
        .fill()
        .titles(|link| Some(link.to_owned()), Color::BLACK, Color::WHITE);
        let size = Size::new(300.0, 40.0);
        let mut ui: UserInterface<'_, (), Theme, iced::Renderer> =
            UserInterface::build(titled, size, Cache::default(), &mut renderer);
        let mut hears = |event, cursor| {
            let null = &mut clipboard::Null;
            let (state, _) = ui.update(&[event], cursor, &mut renderer, null, &mut Vec::new());
            matches!(
                state,
                State::Updated {
                    has_layout_changed: true,
                    ..
                }
            )
        };
        let drawn = || {
            Event::Window(iced::window::Event::RedrawRequested(
                std::time::Instant::now(),
            ))
        };
        let (on, beside) = (Point::new(8.0, 10.0), Point::new(290.0, 10.0));
        let moved = Event::Mouse(mouse::Event::CursorMoved { position: on });
        assert!(hears(moved, Cursor::Available(on)), "the tip shows");
        assert!(!hears(drawn(), Cursor::Available(on)), "and stays");
        assert!(hears(drawn(), Cursor::Available(beside)), "scrolled away");
    }
}
