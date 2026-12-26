//! Where parts of shaped text are when some of it runs right to left, as
//! Arabic and Hebrew do: a selection's boxes and the caret.
//!
//! cosmic-text's `LayoutRun::highlight` takes a whole line to run its
//! paragraph's way, and iced's `Editor::selection` every line rightwards
//! from its left edge, so in such text a selection was drawn beside its
//! words and the caret away from where the next letter goes.

use iced::{
    Point, Rectangle, Size,
    advanced::{
        graphics::text::{
            Editor,
            cosmic_text::{Buffer, Cursor, LayoutGlyph, LayoutRun},
        },
        text::{Editor as _, editor::Selection},
    },
};

/// Where `glyph`'s edge is that the text comes to first.
fn leading(glyph: &LayoutGlyph) -> f32 {
    if glyph.level.is_rtl() {
        glyph.x + glyph.w
    } else {
        glyph.x
    }
}

/// Where `index` of `text`, in `glyph`'s letters, is across it: a ligature's
/// letters share its width.
fn within(text: &str, glyph: &LayoutGlyph, index: usize) -> f32 {
    let letters = text.get(glyph.start..glyph.end).unwrap_or_default();
    let count = letters.chars().count().max(1) as f32;
    let before = letters
        .char_indices()
        .take_while(|(at, _)| glyph.start + at < index)
        .count() as f32;
    let along = glyph.w * before / count;
    if glyph.level.is_rtl() {
        glyph.x + glyph.w - along
    } else {
        glyph.x + along
    }
}

/// The boxes, each its left edge and width, of what of `run` is between
/// `from` and `to`: one for a run of letters that touch, more where the
/// text's direction turns.
pub fn marked(run: &LayoutRun<'_>, from: Cursor, to: Cursor) -> Vec<(f32, f32)> {
    let mut boxes: Vec<(f32, f32)> = Vec::new();
    if run.line_i < from.line || run.line_i > to.line {
        return boxes;
    }
    let start = if run.line_i == from.line {
        from.index
    } else {
        0
    };
    let end = if run.line_i == to.line {
        to.index
    } else {
        usize::MAX
    };
    for glyph in run.glyphs {
        let (first, last) = (glyph.start.max(start), glyph.end.min(end));
        if first >= last {
            continue;
        }
        let (a, b) = (
            within(run.text, glyph, first),
            within(run.text, glyph, last),
        );
        let (left, right) = (a.min(b), a.max(b));
        match boxes.last_mut() {
            Some((x, width)) if left <= *x + *width + 0.5 && right >= *x - 0.5 => {
                let edge = (*x + *width).max(right);
                *x = x.min(left);
                *width = edge - *x;
            }
            _ => boxes.push((left, right - left)),
        }
    }
    boxes
}

/// Where the caret before the byte `index` is on a line of `glyphs`: at the
/// end of the letter before it, where the text goes on as it's written, else
/// at the start of the one after it.
fn caret_x(text: &str, glyphs: &[LayoutGlyph], index: usize) -> f32 {
    let ends = |glyph: &LayoutGlyph| within(text, glyph, usize::MAX);
    if let Some(before) = glyphs.iter().rfind(|glyph| glyph.end == index) {
        return ends(before);
    }
    if let Some(after) = glyphs.iter().find(|glyph| glyph.start == index) {
        return leading(after);
    }
    if let Some(inside) = glyphs
        .iter()
        .find(|glyph| glyph.start < index && index < glyph.end)
    {
        return within(text, inside, index);
    }
    // Among the blanks that hang at a soft wrap: the line's end.
    glyphs
        .iter()
        .filter(|glyph| glyph.end < index)
        .max_by_key(|glyph| glyph.end)
        .map_or(0.0, ends)
}

/// Whether any of `buffer`'s lines `from` to `to` has text right to left.
fn turns(buffer: &Buffer, from: usize, to: usize) -> bool {
    buffer
        .lines
        .iter()
        .take(to + 1)
        .skip(from)
        .filter_map(|line| line.layout_opt())
        .flatten()
        .any(|line| line.glyphs.iter().any(|glyph| glyph.level.is_rtl()))
}

/// The selection's boxes, or the caret's place, from the corner of
/// `editor`'s text. iced's own where all of it runs left to right.
pub fn selection(editor: &Editor) -> Selection {
    let buffer = editor.buffer();
    let cursor = editor.cursor();
    let here = (cursor.position.line, cursor.position.column);
    let anchor = cursor
        .selection
        .map(|anchor| (anchor.line, anchor.column))
        .filter(|anchor| *anchor != here);
    let (from, to) = match anchor {
        Some(anchor) => (anchor.min(here), anchor.max(here)),
        None => (here, here),
    };
    if !turns(buffer, from.0, to.0) {
        return editor.selection();
    }
    let height = buffer.metrics().line_height;
    if anchor.is_some() {
        let (from, to) = (Cursor::new(from.0, from.1), Cursor::new(to.0, to.1));
        let boxes = buffer.layout_runs().flat_map(|run| {
            let boxes = marked(&run, from, to).into_iter();
            boxes.map(move |(x, width)| {
                Rectangle::new(Point::new(x, run.line_top), Size::new(width, height))
            })
        });
        return Selection::Range(boxes.collect());
    }
    let (line, index) = here;
    let laid = |line: usize| {
        let line = buffer.lines.get(line).and_then(|line| line.layout_opt());
        line.map(Vec::as_slice).unwrap_or_default()
    };
    // The last of its rows that begins at or before it.
    let rows = laid(line);
    let row = rows
        .iter()
        .rposition(|row| {
            let first = row.glyphs.iter().map(|glyph| glyph.start).min();
            first.is_some_and(|first| first <= index)
        })
        .unwrap_or(0);
    let x = rows.get(row).map_or(0.0, |row| {
        caret_x(buffer.lines[line].text(), &row.glyphs, index)
    });
    let scroll = buffer.scroll();
    let between = |from: usize, to: usize| (from..to).map(|line| laid(line).len()).sum::<usize>();
    let above = between(scroll.line, line) as f32 - between(line, scroll.line) as f32;
    let y = (above + row as f32) * height - scroll.vertical;
    Selection::Caret(Point::new(x, y))
}

#[cfg(test)]
mod tests {
    use iced::{
        Font, Pixels,
        advanced::{
            graphics::text::Paragraph,
            text::{
                self, LineHeight, Paragraph as _, Wrapping,
                editor::{Cursor as At, Position},
                highlighter::PlainText,
            },
        },
    };

    use super::*;
    use crate::{fonts::REGULAR, testing::install_fonts};

    const ROOM: f32 = 300.0;

    fn editor(content: &str) -> Editor {
        install_fonts();
        let mut editor = Editor::with_text(content);
        editor.update(
            Size::new(ROOM, 200.0),
            REGULAR,
            Pixels(16.0),
            LineHeight::Absolute(Pixels(22.0)),
            Wrapping::WordOrGlyph,
            &mut PlainText,
        );
        editor
    }

    fn at(editor: &mut Editor, index: usize, anchor: Option<usize>) -> Selection {
        let place = |column| Position { line: 0, column };
        editor.move_to(At {
            position: place(index),
            selection: anchor.map(place),
        });
        selection(editor)
    }

    fn caret(editor: &mut Editor, index: usize) -> f32 {
        match at(editor, index, None) {
            Selection::Caret(point) => point.x,
            Selection::Range(boxes) => panic!("a selection: {boxes:?}"),
        }
    }

    fn boxes(editor: &mut Editor, from: usize, to: usize) -> Vec<Rectangle> {
        match at(editor, to, Some(from)) {
            Selection::Range(boxes) => boxes,
            Selection::Caret(point) => panic!("a caret: {point:?}"),
        }
    }

    /// The caret was as far from the left edge as it should be from the
    /// right one.
    #[test]
    fn the_caret_goes_leftwards_through_hebrew() {
        let words = "שלום עולם";
        let mut editor = editor(words);
        let width = editor.min_bounds().width;
        assert!((caret(&mut editor, 0) - ROOM).abs() < 0.1);
        assert!((caret(&mut editor, words.len()) - (ROOM - width)).abs() < 0.1);
        let steps: Vec<f32> = (0..=words.len())
            .filter(|index| words.is_char_boundary(*index))
            .map(|index| caret(&mut editor, index))
            .collect();
        assert!(steps.is_sorted_by(|a, b| a > b), "{steps:?}");
    }

    /// iced's own looked for the line before the first, and panicked.
    #[test]
    fn the_caret_stands_before_a_number_that_begins_a_hebrew_line() {
        let mut editor = editor("123 שלום");
        let (first, last) = (caret(&mut editor, 0), caret(&mut editor, 3));
        assert!(first < last && last <= ROOM + 0.1, "{first} {last}");
        assert!(caret(&mut editor, 4) < first, "the word is left of it");
    }

    #[test]
    fn a_selection_covers_the_words_it_holds() {
        let words = "שלום עולם";
        let mut editor = editor(words);
        let first = boxes(&mut editor, 0, "שלום".len());
        assert_eq!(first.len(), 1);
        assert!(
            (first[0].x + first[0].width - ROOM).abs() < 0.1,
            "{first:?}"
        );
        let all = boxes(&mut editor, 0, words.len());
        assert_eq!(all.len(), 1, "{all:?}");
        assert!(all[0].width > first[0].width + 5.0);
    }

    /// Half of an English word and half of the Hebrew one after it are two
    /// boxes: the halves that touch in reading don't on the line.
    #[test]
    fn a_selection_across_a_turn_is_in_two_boxes() {
        let words = "hello שלום";
        let mut editor = editor(words);
        let parts = boxes(&mut editor, 3, words.len() - 4);
        assert_eq!(parts.len(), 2, "{parts:?}");
        assert!(parts[0].x + parts[0].width < parts[1].x);
        let right = editor.min_bounds().width;
        assert!(
            (parts[1].x + parts[1].width - right).abs() < 0.1,
            "{parts:?}"
        );
    }

    #[test]
    fn the_caret_is_on_its_own_row_of_wrapped_hebrew() {
        let words = "שלום עולם ".repeat(12);
        let words = words.trim_end();
        let mut editor = editor(words);
        let Selection::Caret(end) = at(&mut editor, words.len(), None) else {
            panic!("a selection");
        };
        let rows = editor.buffer().layout_runs().count();
        assert!(rows > 1);
        assert_eq!(end.y, (rows - 1) as f32 * 22.0);
    }

    /// Left to right a message's selection is the one box it was.
    #[test]
    fn left_to_right_text_has_one_box_a_line() {
        install_fonts();
        let paragraph = Paragraph::with_text(text::Text {
            content: "hello world",
            bounds: Size::new(ROOM, f32::INFINITY),
            size: Pixels(16.0),
            line_height: LineHeight::Absolute(Pixels(22.0)),
            font: REGULAR as Font,
            align_x: text::Alignment::Default,
            align_y: iced::alignment::Vertical::Top,
            shaping: text::Shaping::Advanced,
            wrapping: Wrapping::WordOrGlyph,
        });
        let run = paragraph.buffer().layout_runs().next().expect("a line");
        let (from, to) = (Cursor::new(0, 2), Cursor::new(0, 8));
        let stock = run.highlight(from, to).expect("some of it");
        let own = marked(&run, from, to);
        assert_eq!(own.len(), 1);
        assert!((own[0].0 - stock.0).abs() < 0.1 && (own[0].1 - stock.1).abs() < 0.1);
    }
}
