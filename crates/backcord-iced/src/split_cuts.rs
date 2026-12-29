//! Where a message too long for Discord is cut, chosen by hand: from the
//! composer's counter past the limit, with Plugins' Split Long Messages on,
//! a dialog has the text line by line and a bar over each message it goes
//! as. A bar is dragged from line to line, moved a word at a time by its
//! arrows, or taken away; a click on a line starts a message there. Save
//! hands the cuts to the core (`Action::SplitAt`), which has them count for
//! that very text.
//!
//! The lines are cut once, as the dialog opens: a bar moved splits or joins
//! the one it's in, and no other changes under the pointer.

use std::{collections::HashMap, ops::Range, time::Instant};

use backcord_core::{application::Action, split};
use backcord_iced_kit::i18n::{tf, tr};
use iced::{
    Alignment, Element, Length, Padding, Task, mouse,
    widget::{Space, column, container, mouse_area, row, text},
};

use crate::{
    app::{App, Message},
    controls::{Kind, action},
    ctx::Ctx,
    dialog,
    fonts::{BOLD, REGULAR},
    form,
    pictures::Icon,
    style::fill,
    widgets::{GLIDE, Glide, Passing, Rows, Watch, motion::lasts, way_left},
};

const WIDTH: f32 = 560.0;
const PADDING: f32 = 20.0;
/// How wide the text's lines are, a little less than the dialog leaves.
const LINE: f32 = WIDTH - 2.0 * PADDING - 16.0;
const SIZE: f32 = 14.0;
/// How tall a line of the text is, and a message's bar.
const ROW: f32 = 20.0;
const HEAD: f32 = 36.0;

/// The dialog while it's open.
#[derive(Debug)]
pub struct Shown {
    room: String,
    text: String,
    limit: usize,
    /// The lines the text shows in, before the cuts.
    lines: Vec<Range<usize>>,
    /// Where each message but the first starts, in order.
    cuts: Vec<Cut>,
    /// How many characters each message has.
    sizes: Vec<usize>,
    /// The last number a cut had.
    last: u64,
    /// The cut being dragged, by its number.
    dragged: Option<u64>,
    moves: Option<Moves>,
}

/// A cut, by a number that stays its own as it moves among the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cut {
    id: u64,
    at: usize,
}

/// The rows on the way to their places: when they started and from where,
/// by key, and the bars taken away, which fade out.
#[derive(Debug)]
struct Moves {
    start: Instant,
    from: HashMap<u64, f32>,
    gone: Vec<(u64, f32)>,
}

/// A row of the dialog's list.
#[derive(Clone, Debug, PartialEq)]
enum Line {
    /// The bar over the message at this place.
    Head(usize),
    Text(Range<usize>),
}

#[derive(Clone, Debug)]
pub enum Event {
    Open,
    Close,
    /// A message starts at this byte.
    Cut(usize),
    /// The bar of this number is taken, the pointer is this far down the
    /// list, and it's let go.
    Grab(u64),
    Over(f32),
    Drop,
    /// The bar of this number goes a word on, or back.
    Step(u64, bool),
    Remove(u64),
    /// The cuts BACKCORD makes by itself.
    Automatic,
    Save,
}

fn message(event: Event) -> Message {
    Message::SplitCuts(event)
}

impl Shown {
    fn new(
        room: String,
        text: String,
        limit: usize,
        cuts: Vec<usize>,
        wide: impl FnMut(&str) -> f32,
    ) -> Self {
        let mut shown = Self {
            lines: lines(&text, LINE, wide),
            room,
            text,
            limit,
            cuts: Vec::new(),
            sizes: Vec::new(),
            last: 0,
            dragged: None,
            moves: None,
        };
        shown.set(&cuts);
        shown
    }

    /// The cuts are these, new ones.
    fn set(&mut self, cuts: &[usize]) {
        self.cuts.clear();
        for &at in cuts {
            self.last += 1;
            self.cuts.push(Cut { id: self.last, at });
        }
        self.count();
    }

    fn at(&self) -> Vec<usize> {
        self.cuts.iter().map(|cut| cut.at).collect()
    }

    fn count(&mut self) {
        self.sizes = split::pieces(&self.text, &self.at())
            .iter()
            .map(|piece| piece.chars().count())
            .collect();
    }

    /// Whether every message cut at `cuts` has something to say.
    fn says(&self, cuts: &[usize]) -> bool {
        let pieces = split::pieces(&self.text, cuts);
        pieces.len() == cuts.len() + 1 && pieces.iter().all(|piece| !piece.is_empty())
    }

    /// The list's rows, each with its top, and how tall they are.
    fn rows(&self) -> (Vec<(Line, f32)>, f32) {
        let mut rows = vec![(Line::Head(0), 0.0)];
        let mut top = HEAD;
        let mut cuts = self.cuts.iter().enumerate().peekable();
        for line in &self.lines {
            let mut from = line.start;
            while let Some((index, cut)) = cuts.next_if(|(_, cut)| cut.at < line.end) {
                if cut.at > from {
                    rows.push((Line::Text(from..cut.at), top));
                    top += ROW;
                }
                rows.push((Line::Head(index + 1), top));
                top += HEAD;
                from = cut.at;
            }
            rows.push((Line::Text(from..line.end), top));
            top += ROW;
        }
        (rows, top)
    }

    /// What a row is known by as it moves.
    fn key(&self, line: &Line) -> u64 {
        match line {
            Line::Head(0) => u64::MAX,
            Line::Head(index) => u64::MAX - self.cuts[index - 1].id,
            Line::Text(range) => range.start as u64,
        }
    }

    /// Where each row is drawn at `now`, on its way or there.
    fn places(&self, now: Instant) -> HashMap<u64, f32> {
        let left = self
            .moves
            .as_ref()
            .map_or(0.0, |moves| way_left(moves.start, now, lasts(GLIDE)));
        let from = self.moves.as_ref().map(|moves| &moves.from);
        self.rows()
            .0
            .iter()
            .map(|(line, top)| {
                let key = self.key(line);
                let before = from.and_then(|from| from.get(&key)).copied();
                (key, top + (before.unwrap_or(*top) - top) * left)
            })
            .collect()
    }

    /// `change`s the cuts, the rows gliding to where that has them.
    fn moved(&mut self, change: impl FnOnce(&mut Self)) {
        let start = Instant::now();
        let from = self.places(start);
        #[allow(
            clippy::needless_collect,
            reason = "the cuts there were, which `change` changes"
        )]
        let before: Vec<u64> = self.cuts.iter().map(|cut| cut.id).collect();
        change(self);
        let gone = before
            .into_iter()
            .filter(|id| self.cuts.iter().all(|cut| cut.id != *id))
            .map(|id| u64::MAX - id)
            .filter_map(|key| Some((key, *from.get(&key)?)))
            .collect();
        self.moves = Some(Moves { start, from, gone });
        self.count();
    }

    /// The place of the cut of this number, and how far it can go: past the
    /// one before, short of the one after.
    fn room_of(&self, id: u64) -> Option<(usize, Range<usize>)> {
        let index = self.cuts.iter().position(|cut| cut.id == id)?;
        let from = index
            .checked_sub(1)
            .map_or(0, |before| self.cuts[before].at);
        let to = self.cuts.get(index + 1);
        Some((index, from + 1..to.map_or(self.text.len(), |cut| cut.at)))
    }

    /// The cut at this place goes to the byte `at`, unless a message would
    /// be left with nothing to say: whether it could.
    fn put(&mut self, index: usize, at: usize) -> bool {
        let mut cuts = self.at();
        if cuts[index] == at {
            return true;
        }
        cuts[index] = at;
        if !self.says(&cuts) {
            return false;
        }
        self.moved(|shown| shown.cuts[index].at = at);
        true
    }

    /// The bar dragged goes over the line nearest to the pointer, `y` down
    /// the list.
    fn over(&mut self, y: f32) {
        let Some((index, room)) = self.dragged.and_then(|id| self.room_of(id)) else {
            return;
        };
        let (rows, _) = self.rows();
        let Some((_, head)) = rows.iter().find(|(line, _)| *line == Line::Head(index)) else {
            return;
        };
        // The bar's top were it over each line: under the lines before it.
        let first = head + HEAD;
        let starts = self.lines.iter().map(|line| line.start);
        let nearest = starts
            .filter(|start| room.contains(start))
            .enumerate()
            .map(|(above, start)| {
                let top = first + ROW * (above + 1) as f32;
                (start, (top + HEAD / 2.0 - y).abs())
            })
            .min_by(|(_, a), (_, b)| a.total_cmp(b));
        // Within a line's half of where it is, it stays: a cut inside a line
        // isn't moved by a press.
        let here = rows.iter().find(|(line, _)| *line == Line::Head(index + 1));
        let stays = here.is_some_and(|(_, top)| (top + HEAD / 2.0 - y).abs() <= HEAD / 2.0);
        if let Some((start, _)) = nearest.filter(|_| !stays) {
            self.put(index, start);
        }
    }

    /// The bar of this number goes to the next word's start, or the one
    /// before; a letter inside a word that has no other.
    fn step(&mut self, id: u64, on: bool) {
        let Some((index, room)) = self.room_of(id) else {
            return;
        };
        let at = self.cuts[index].at;
        let letters: Vec<usize> = self
            .text
            .char_indices()
            .map(|(place, _)| place)
            .filter(|place| room.contains(place))
            .filter(|place| if on { *place > at } else { *place < at })
            .collect();
        let words = letters
            .iter()
            .copied()
            .filter(|place| starts_word(&self.text, *place));
        let mut to: Vec<usize> = words.collect();
        if to.is_empty() {
            to = letters;
        }
        if !on {
            to.reverse();
        }
        for place in to {
            if self.put(index, place) {
                return;
            }
        }
    }

    /// A message starts at the byte `at`, unless one would be left with
    /// nothing to say.
    fn cut(&mut self, at: usize) {
        let mut cuts = self.at();
        let Err(index) = cuts.binary_search(&at) else {
            return;
        };
        cuts.insert(index, at);
        if !self.says(&cuts) {
            return;
        }
        self.last += 1;
        let id = self.last;
        self.moved(|shown| shown.cuts.insert(index, Cut { id, at }));
    }
}

/// Whether a word, or a line, starts at the byte `at` of `text`.
fn starts_word(text: &str, at: usize) -> bool {
    let (before, after) = text.split_at(at);
    before.ends_with('\n')
        || (before.ends_with(char::is_whitespace) && !after.starts_with(char::is_whitespace))
}

/// `text` in lines no wider than `most`, broken between words, or inside
/// one that's wider by itself.
fn lines(text: &str, most: f32, mut wide: impl FnMut(&str) -> f32) -> Vec<Range<usize>> {
    let mut known: HashMap<&str, f32> = HashMap::new();
    let mut lines = Vec::new();
    let mut from = 0;
    let mut at = 0;
    let mut line = 0.0;
    for word in text.split_inclusive(['\n', ' ']) {
        let plain = word.trim_end();
        let width = *known.entry(plain).or_insert_with(|| wide(plain));
        if line > 0.0 && line + width > most {
            lines.push(from..at);
            (from, line) = (at, 0.0);
        }
        if width > most {
            let mut letter = [0; 4];
            for (place, c) in word.char_indices() {
                let width = wide(c.encode_utf8(&mut letter));
                if line > 0.0 && line + width > most {
                    lines.push(from..at + place);
                    (from, line) = (at + place, 0.0);
                }
                line += width;
            }
        } else {
            let space = if word.ends_with(' ') { SIZE / 4.0 } else { 0.0 };
            line += width + space;
        }
        at += word.len();
        if word.ends_with('\n') {
            lines.push(from..at);
            (from, line) = (at, 0.0);
        }
    }
    if from < text.len() {
        lines.push(from..text.len());
    }
    lines
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    if matches!(event, Event::Open) {
        open(app);
        return Task::none();
    }
    let Some(shown) = &mut app.split_cuts else {
        return Task::none();
    };
    match event {
        Event::Open => {}
        Event::Close => {
            app.split_cuts = None;
            return crate::composer::refocus(app);
        }
        Event::Cut(at) => shown.cut(at),
        Event::Grab(id) => shown.dragged = Some(id),
        Event::Over(y) => shown.over(y),
        Event::Drop => shown.dragged = None,
        Event::Step(id, on) => shown.step(id, on),
        Event::Remove(id) => shown.moved(|shown| shown.cuts.retain(|cut| cut.id != id)),
        Event::Automatic => {
            let cuts = split::cuts(&shown.text, shown.limit);
            shown.moved(|shown| shown.set(&cuts));
        }
        Event::Save => {
            let cuts = shown.at();
            let Some(shown) = app.split_cuts.take() else {
                return Task::none();
            };
            app.client.dispatch(Action::SplitAt {
                room: shown.room,
                text: shown.text,
                cuts,
            });
            return Task::batch([app.sync(), crate::composer::refocus(app)]);
        }
    }
    Task::none()
}

/// Opens on what the composer has, where it's too long for one message:
/// with the cuts chosen for it before, else those it would be cut at.
fn open(app: &mut App) {
    let state = app.client.state();
    let Some(room) = state.selected.clone() else {
        return;
    };
    let text = state.draft_in(&room).to_owned();
    let limit = app.client.app.limit_for(&room, &text);
    let Some(limit) = limit.filter(|limit| text.chars().count() > *limit) else {
        return;
    };
    let chosen = app.client.app.chosen_cuts(&room, &text);
    let cuts = match chosen.filter(|cuts| !cuts.is_empty()) {
        Some(cuts) => cuts.to_vec(),
        None => split::cuts(&text, limit),
    };
    app.split_cuts = Some(Shown::new(room, text, limit, cuts, |words| {
        crate::message::text_wide(words, SIZE, REGULAR)
    }));
}

pub fn view<'a>(shown: Option<&'a Shown>, ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let shown = shown?;
    let theme = ctx.look.theme;
    let head = ctx
        .look
        .dialog_head(tr("Choose where the message is cut"), message(Event::Close));
    let note = form::note(
        theme,
        tr("Drag a bar, or click a line to start a message there. The arrows move it a word."),
    );
    let parts = column![head, note, list(shown, ctx)];
    let foot = dialog::buttons([
        action(
            theme,
            tr("Cut automatically"),
            Kind::Ghost,
            Some(message(Event::Automatic)),
        )
        .into(),
        action(
            theme,
            tr("Cancel"),
            Kind::Plain,
            Some(message(Event::Close)),
        )
        .into(),
        action(theme, tr("Save"), Kind::Primary, Some(message(Event::Save))).into(),
    ]);
    Some(dialog::dialog(
        theme,
        dialog::footed(parts, foot, 12.0, PADDING),
        WIDTH,
        message(Event::Close),
    ))
}

/// The text's lines, and the bars between them.
fn list<'a>(shown: &'a Shown, ctx: Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let (lines, total) = shown.rows();
    // What's gone may be under the last line now.
    let whole = (0.0, total + HEAD);
    let mut rows = Rows::new(total);
    for (line, top) in lines {
        let key = shown.key(&line);
        let (height, child) = match line {
            Line::Head(index) => (HEAD, bar(shown, ctx, index)),
            Line::Text(range) => (ROW, words(shown, ctx, range)),
        };
        match &shown.moves {
            None => rows.push(key, top, height, child),
            Some(moves) => {
                let glide = match moves.from.get(&key) {
                    Some(from) => Glide {
                        shift: from - top,
                        ..Glide::default()
                    },
                    None => Glide {
                        within: Some([whole, whole]),
                        passing: Passing::Comes,
                        ..Glide::default()
                    },
                };
                rows.push_gliding(key, top, height, glide, child);
            }
        }
    }
    if let Some(moves) = &shown.moves {
        for (key, top) in &moves.gone {
            let glide = Glide {
                within: Some([whole, whole]),
                passing: Passing::Leaves,
                ..Glide::default()
            };
            let edge = container(Space::new().width(Length::Fill).height(1))
                .style(move |_| fill(theme.edge));
            let line = container(edge).height(HEAD).padding(Padding::ZERO.top(6));
            rows.push_gliding(*key, *top, HEAD, glide, line);
        }
        rows = rows.since(moves.start);
    }
    let mut area = mouse_area(rows);
    if shown.dragged.is_some() {
        area = area
            .on_move(|point| message(Event::Over(point.y)))
            .interaction(mouse::Interaction::Grabbing);
    }
    Watch::new(area, None, shown.dragged.map(|_| message(Event::Drop))).into()
}

/// One line of the text; a click starts a message there.
fn words<'a>(shown: &'a Shown, ctx: Ctx<'a>, range: Range<usize>) -> Element<'a, Message> {
    let start = range.start;
    let line = text(shown.text[range].trim_end())
        .size(SIZE)
        .font(REGULAR)
        .color(ctx.look.theme.text)
        .wrapping(text::Wrapping::None);
    let line = container(line)
        .width(Length::Fill)
        .height(ROW)
        .align_y(Alignment::Center)
        .clip(true);
    // One is there already.
    if start == 0 || shown.dragged.is_some() || shown.cuts.iter().any(|cut| cut.at == start) {
        return line.into();
    }
    mouse_area(line)
        .interaction(mouse::Interaction::Pointer)
        .on_press(message(Event::Cut(start)))
        .into()
}

/// The bar over the message at `index`: which it is and how long, and all
/// but the first's handles.
fn bar<'a>(shown: &'a Shown, ctx: Ctx<'a>, index: usize) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let size = shown.sizes.get(index).copied().unwrap_or_default();
    let counts = [(index + 1).to_string(), size.to_string()];
    let (label, ink) = if size > shown.limit {
        (
            tf("Message {} · {} characters, too long: cut again", &counts),
            theme.text,
        )
    } else {
        (tf("Message {} · {} characters", &counts), theme.secondary)
    };
    let label = container(
        text(label)
            .size(12)
            .font(BOLD)
            .color(ink)
            .wrapping(text::Wrapping::None),
    )
    .width(Length::Fill)
    .clip(true);
    let mut line = row![].spacing(4).align_y(Alignment::Center);
    let cut = index.checked_sub(1).and_then(|cut| shown.cuts.get(cut));
    let Some(id) = cut.map(|cut| cut.id) else {
        return container(line.push(label))
            .height(HEAD)
            .align_y(Alignment::Center)
            .into();
    };
    let held = shown.dragged == Some(id);
    let handle = |icon, label: &'static str, event| {
        ctx.look
            .icon_button(icon, label, message(event))
            .size(24.0, 14)
    };
    line = line
        .push(ctx.look.glyph(Icon::ArrowsUpDown, 14, theme.muted))
        .push(label)
        .push(handle(
            Icon::ChevronLeft,
            tr("Cut a word earlier"),
            Event::Step(id, false),
        ))
        .push(handle(
            Icon::ChevronRight,
            tr("Cut a word later"),
            Event::Step(id, true),
        ))
        .push(handle(Icon::X, tr("Remove this cut"), Event::Remove(id)));
    let edge = if held { theme.accent } else { theme.edge };
    let bar = column![
        Space::new().height(5),
        container(Space::new().width(Length::Fill).height(1)).style(move |_| fill(edge)),
        container(line)
            .height(Length::Fill)
            .align_y(Alignment::Center),
    ]
    .height(HEAD);
    mouse_area(bar)
        .interaction(if held {
            mouse::Interaction::Grabbing
        } else {
            mouse::Interaction::Grab
        })
        .on_press(message(Event::Grab(id)))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `text` cut at `cuts`, each letter 10 px wide.
    fn shown(text: &str, cuts: &[usize]) -> Shown {
        let wide = |words: &str| words.chars().count() as f32 * 10.0;
        Shown::new("room".into(), text.into(), 100, cuts.to_vec(), wide)
    }

    #[test]
    fn lines_break_between_words_and_have_all_the_text() {
        let wide = |words: &str| words.chars().count() as f32 * 10.0;
        let text = "one two three\n\nfour abcdefghijklmno";
        let lines = lines(text, 90.0, wide);
        let words: Vec<&str> = lines.iter().map(|line| &text[line.clone()]).collect();
        assert_eq!(words[..4], ["one two ", "three\n", "\n", "four "]);
        assert_eq!(words[4..], ["abcdefghi", "jklmno"]);
        assert_eq!(words.concat(), text);
    }

    #[test]
    fn a_bar_goes_to_the_line_under_the_pointer() {
        let mut shown = shown("one\ntwo\nthree\nfour\nfive", &[4, 14]);
        let (first, second) = (shown.cuts[0].id, shown.cuts[1].id);
        assert_eq!(shown.sizes, [3, 9, 9]);
        shown.dragged = Some(first);
        // Pressed where it is, it stays.
        shown.over(HEAD + ROW + HEAD / 2.0);
        assert_eq!(shown.at(), [4, 14]);
        shown.over(HEAD + ROW + HEAD - 1.0);
        assert_eq!(shown.at(), [4, 14], "not yet half a bar away");
        shown.over(HEAD + 2.0 * ROW + HEAD);
        assert_eq!(shown.at(), [8, 14]);
        assert_eq!(shown.sizes, [7, 5, 9]);
        // It never passes the next.
        shown.over(1000.0);
        assert_eq!(shown.at(), [8, 14]);
        shown.dragged = Some(second);
        shown.over(1000.0);
        assert_eq!(shown.at(), [8, 19]);
        assert_eq!(shown.cuts[1].id, second);
    }

    #[test]
    fn a_bar_moves_word_by_word_and_leaves_no_message_empty() {
        let mut shown = shown("one two three four", &[8]);
        let id = shown.cuts[0].id;
        shown.step(id, false);
        assert_eq!(shown.at(), [4]);
        shown.step(id, true);
        shown.step(id, true);
        assert_eq!(shown.at(), [14]);
        // In the last word, it goes letter by letter, and stops in it.
        for _ in 0..9 {
            shown.step(id, true);
        }
        assert_eq!(shown.at(), [17]);
        shown.cut(4);
        assert_eq!(shown.at(), [4, 17]);
        shown.cut(4);
        shown.cut(3);
        assert_eq!(shown.at(), [4, 17], "none twice, nor one of a blank");
    }

    /// Those that stay glide from where they were; a line a cut divides is
    /// two rows, and no text is lost.
    #[test]
    fn the_rows_glide_from_where_they_were() {
        let mut shown = shown("one two\nthree", &[8]);
        let before = shown.places(Instant::now());
        shown.cut(4);
        let (rows, total) = shown.rows();
        assert_eq!(rows.len(), 6);
        assert!((total - 3.0 * (HEAD + ROW)).abs() < 0.1);
        let moves = shown.moves.as_ref().expect("on their way");
        assert_eq!(moves.from, before);
        assert!(moves.gone.is_empty());
        let id = shown.cuts[1].id;
        shown.moved(|shown| shown.cuts.retain(|cut| cut.id != id));
        assert_eq!(shown.moves.as_ref().map(|moves| moves.gone.len()), Some(1));
    }
}
