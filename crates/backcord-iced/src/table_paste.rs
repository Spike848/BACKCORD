//! Paste Tables, in Plugins: cells copied from a spreadsheet or a web page,
//! which every program puts on the clipboard as lines of cells between tabs,
//! are pasted as they are, and a bar over the composer then offers them as a
//! table: lined up in a code block, or as the Markdown table BACKCORD draws.
//! What's typed after, another conversation or the message sent takes the
//! offer away.

use std::ops::Range;

use backcord_iced_kit::i18n::tr;
use iced::{
    Alignment, Element, Length, Task,
    widget::{Space, column, container, operation, row},
};

use crate::{
    app::{App, Message},
    commands::room,
    composer::Writing,
    controls::{Kind, action},
    ctx::Ctx,
    pictures::Icon,
    settings::compose_extras_page::{ComposeExtras, is_on},
    style::rounded,
};

/// The longest text read as a table, and the most rows and columns of one.
const MOST_BYTES: usize = 32 * 1024;
const MOST_ROWS: usize = 200;
const MOST_COLUMNS: usize = 24;

/// A table's rows, each with as many cells.
pub type Rows = Vec<Vec<String>>;

/// The table just pasted, while it can still be made into one.
pub struct Offer {
    which: Writing,
    room: String,
    /// The field's whole text with it, and where it is in that.
    text: String,
    range: Range<usize>,
    rows: Rows,
}

#[derive(Clone, Debug)]
pub enum Event {
    Block,
    Markdown,
    /// It stays as pasted.
    Keep,
}

fn message(event: Event) -> Message {
    Message::ComposeExtras(crate::compose_extras::Event::Table(event))
}

// ---------------------------------------------------------------------------
// Reading

/// Words on one line.
fn one_line(words: &str) -> String {
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The rest of a cell in quotes, after its first: a spreadsheet writes so
/// one with a line break, a tab or a quote in it, its quotes doubled. None
/// when the quote is the cell's own.
fn quoted(text: &str) -> Option<(String, &str)> {
    let mut words = String::new();
    let mut rest = text;
    loop {
        let at = rest.find('"')?;
        words.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        if let Some(after) = rest.strip_prefix('"') {
            words.push('"');
            rest = after;
            continue;
        }
        let ends = rest.is_empty() || rest.starts_with(['\t', '\n', '\r']);
        return ends.then(|| (one_line(&words), rest));
    }
}

/// The cell `text` starts with, and what's after it.
fn cell(text: &str) -> (String, &str) {
    if let Some(read) = text.strip_prefix('"').and_then(quoted) {
        return read;
    }
    let end = text.find(['\t', '\n', '\r']).unwrap_or(text.len());
    (one_line(&text[..end]), &text[end..])
}

/// The cells of `text`, line by line.
fn lines(text: &str) -> Rows {
    let (mut rows, mut row) = (Rows::new(), Vec::new());
    let mut rest = text;
    loop {
        let (words, after) = cell(rest);
        row.push(words);
        if let Some(next) = after.strip_prefix('\t') {
            rest = next;
            continue;
        }
        rows.push(std::mem::take(&mut row));
        let next = after
            .strip_prefix("\r\n")
            .or_else(|| after.strip_prefix(['\n', '\r']));
        match next {
            Some(next) => rest = next,
            None => return rows,
        }
    }
}

/// The table `text` is, if it's one: two rows and two columns at least, its
/// blank rows and columns gone. Lines that only start with tabs, as code
/// does, aren't one; a few rows may be short, as a web page's titles are.
pub fn read(text: &str) -> Option<Rows> {
    if text.len() > MOST_BYTES || !text.contains('\t') || text.contains("```") {
        return None;
    }
    let mut rows = lines(text);
    rows.retain(|row| row.iter().any(|cell| !cell.is_empty()));
    let columns = rows.iter().map(Vec::len).max()?;
    let whole = rows.iter().filter(|row| row.len() == columns).count();
    let indented = |row: &Vec<String>| row.first().is_some_and(String::is_empty);
    if whole < rows.len() && (whole * 2 <= rows.len() || rows.iter().any(indented)) {
        return None;
    }
    let kept: Vec<bool> = (0..columns)
        .map(|at| {
            rows.iter()
                .any(|row| row.get(at).is_some_and(|cell| !cell.is_empty()))
        })
        .collect();
    let columns = kept.iter().filter(|kept| **kept).count();
    if !(2..=MOST_ROWS).contains(&rows.len()) || !(2..=MOST_COLUMNS).contains(&columns) {
        return None;
    }
    for row in &mut rows {
        row.resize(kept.len(), String::new());
        let mut kept = kept.iter();
        row.retain(|_| kept.next().copied().unwrap_or_default());
    }
    Some(rows)
}

// ---------------------------------------------------------------------------
// Writing

/// How many places `words` take in a fixed-width font: two for each Chinese,
/// Japanese or Korean letter and emoji, none for a mark on another letter.
fn width(words: &str) -> usize {
    words
        .chars()
        .map(|letter| match u32::from(letter) {
            0x0300..=0x036f | 0x200b..=0x200f | 0xfe00..=0xfe0f => 0,
            0x1100..=0x115f
            | 0x2e80..=0xa4cf
            | 0xac00..=0xd7a3
            | 0xf900..=0xfaff
            | 0xfe30..=0xfe6f
            | 0xff00..=0xff60
            | 0xffe0..=0xffe6
            | 0x1f300..=0x1faff
            | 0x20000..=0x3fffd => 2,
            _ => 1,
        })
        .sum()
}

/// Whether `words` are a number, with its sign, separators, currency or
/// percent.
fn number(words: &str) -> bool {
    words.chars().any(|letter| letter.is_ascii_digit())
        && words.chars().all(|letter| {
            letter.is_ascii_digit() || " .,'+-\u{2212}%()$\u{20ac}\u{a3}\u{a5}".contains(letter)
        })
}

/// A column: how wide it is, at least `least`, and whether what's under its
/// head is numbers, which line up on the right.
struct Column {
    width: usize,
    right: bool,
}

fn columns(rows: &[Vec<String>], least: usize) -> Vec<Column> {
    let count = rows.first().map_or(0, Vec::len);
    (0..count)
        .map(|at| {
            let cells = || rows.iter().filter_map(|row| row.get(at));
            let mut under = cells().skip(1).filter(|cell| !cell.is_empty()).peekable();
            Column {
                width: cells()
                    .map(|cell| width(cell))
                    .max()
                    .unwrap_or(0)
                    .max(least),
                right: under.peek().is_some() && under.all(|cell| number(cell)),
            }
        })
        .collect()
}

/// `words` with the spaces that fill their `column`.
fn filled(words: &str, column: &Column) -> String {
    let spaces = " ".repeat(column.width.saturating_sub(width(words)));
    if column.right {
        format!("{spaces}{words}")
    } else {
        format!("{words}{spaces}")
    }
}

/// `rows` lined up in a code block, a line of dashes under the first.
pub fn block(rows: &[Vec<String>]) -> String {
    let columns = columns(rows, 1);
    let mut out = String::from("```\n");
    for (at, row) in rows.iter().enumerate() {
        let cells: Vec<String> = row
            .iter()
            .zip(&columns)
            .map(|(cell, column)| filled(cell, column))
            .collect();
        out.push_str(cells.join("  ").trim_end());
        out.push('\n');
        if at == 0 {
            let dashes: Vec<String> = columns
                .iter()
                .map(|column| "-".repeat(column.width))
                .collect();
            out.push_str(&dashes.join("  "));
            out.push('\n');
        }
    }
    out.push_str("```");
    out
}

/// A cell in a Markdown table, saying what it said: what would end it or
/// style it is escaped, but for an address, which stays one.
fn escaped(words: &str) -> String {
    let marks = if words.contains("://") {
        "|`"
    } else {
        "\\|`*_~"
    };
    let mut out = String::with_capacity(words.len());
    for letter in words.chars() {
        if marks.contains(letter) {
            out.push('\\');
        }
        out.push(letter);
    }
    out
}

/// `rows` as a Markdown table, the first its head.
pub fn markdown(rows: &[Vec<String>]) -> String {
    let rows: Rows = rows
        .iter()
        .map(|row| row.iter().map(|cell| escaped(cell)).collect())
        .collect();
    // Three dashes at least, one of them a colon where they're numbers.
    let columns = columns(&rows, 3);
    let mut out: Vec<String> = Vec::with_capacity(rows.len() + 1);
    let line = |cells: Vec<String>| format!("| {} |", cells.join(" | "));
    for (at, row) in rows.iter().enumerate() {
        let cells = row.iter().zip(&columns);
        out.push(line(
            cells.map(|(cell, column)| filled(cell, column)).collect(),
        ));
        if at == 0 {
            let dashes = columns.iter().map(|column| {
                if column.right {
                    format!("{}:", "-".repeat(column.width - 1))
                } else {
                    "-".repeat(column.width)
                }
            });
            out.push(line(dashes.collect()));
        }
    }
    out.join("\n")
}

/// `text` with `table` in place of `range`, on lines of its own, and where
/// the caret goes: after it.
fn placed(text: &str, range: Range<usize>, table: &str) -> Option<(String, usize)> {
    let (before, after) = (text.get(..range.start)?, text.get(range.end..)?);
    let lead = if before.is_empty() || before.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    let tail = if after.is_empty() || after.starts_with('\n') {
        ""
    } else {
        "\n"
    };
    let caret = before.len() + lead.len() + table.len();
    Some((format!("{before}{lead}{table}{tail}{after}"), caret))
}

// ---------------------------------------------------------------------------
// The offer

/// The table about to be pasted in the composer `which` after `before`, if
/// it's one to offer: not in a code block left open or a command's option.
pub fn found(app: &App, which: Writing, before: &str, pasted: Option<&str>) -> Option<Rows> {
    let state = app.client.state();
    if !is_on(&app.layout.prefs, ComposeExtras::PasteTables)
        || room(state, which).is_none()
        || crate::commands::command(state, which).is_some()
        || crate::code_paste::in_block(before)
    {
        return None;
    }
    read(pasted?)
}

/// `rows` were pasted in the composer `which`, from `start` to its caret.
/// Code that went in a block of its own is let be.
pub fn offer(app: &mut App, which: Writing, start: usize, rows: Option<Rows>) {
    app.composer.table = rows.and_then(|rows| {
        let room = crate::commands::room(app.client.state(), which)?.to_owned();
        let draft = crate::composer::writing(app.ctx(), which);
        let (text, range) = (draft.text(), start..draft.caret());
        let pasted = text.get(range.clone())?;
        if pasted.trim().is_empty() || pasted.contains("```") {
            return None;
        }
        Some(Offer {
            which,
            room,
            text,
            range,
            rows,
        })
    });
}

/// The composer `which` holds `text` now: another than the offer's ends it.
pub fn follow(app: &mut App, which: Writing, text: &str) {
    let offer = &mut app.composer.table;
    if offer
        .as_ref()
        .is_some_and(|offer| offer.which == which && offer.text != text)
    {
        *offer = None;
    }
}

/// Whether `offer` is of the composer `which` as it is.
fn stands(ctx: Ctx<'_>, offer: &Offer, which: Writing) -> bool {
    offer.which == which
        && room(ctx.state, which) == Some(offer.room.as_str())
        && crate::composer::writing(ctx, which).text() == offer.text
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    let Some(offer) = app.composer.table.take() else {
        return Task::none();
    };
    let which = offer.which;
    let table = match event {
        Event::Block => block(&offer.rows),
        Event::Markdown => markdown(&offer.rows),
        Event::Keep => return operation::focus(crate::thread::field_id(which)),
    };
    if stands(app.ctx(), &offer, which)
        && let Some((text, caret)) = placed(&offer.text, offer.range, &table)
    {
        crate::composer::replace_text(app, which, text, caret);
    }
    Task::batch([app.sync(), operation::focus(crate::thread::field_id(which))])
}

/// The bar over the composer `which` while a table can be made of what was
/// pasted there.
pub fn bar<'a>(ctx: Ctx<'a>, which: Writing) -> Option<Element<'a, Message>> {
    let offer = ctx.composer.table.as_ref()?;
    if !is_on(&ctx.layout.prefs, ComposeExtras::PasteTables) || !stands(ctx, offer, which) {
        return None;
    }
    let theme = ctx.look.theme;
    let head = row![
        ctx.look.glyph(Icon::ServerGrid, 16, theme.muted),
        crate::elide::elide(tr("This looks like a table"))
            .size(14)
            .color(theme.secondary),
    ]
    // As wide as the two, so the buttons follow them.
    .width(Length::Shrink)
    .spacing(8)
    .align_y(Alignment::Center);
    let make = |label: &'static str, event: Event| {
        action(theme, tr(label), Kind::Plain, Some(message(event))).small()
    };
    let mut buttons = row![make("Code Block", Event::Block)].spacing(8);
    // Only where this window would draw one.
    if ctx.layout.prefs.markdown_tables.unwrap_or(true) {
        buttons = buttons.push(make("Markdown Table", Event::Markdown));
    }
    let keep = ctx
        .look
        .icon_button(Icon::X, tr("Keep as Pasted"), message(Event::Keep))
        .size(28.0, 16);
    // On more lines where one is too short, as beside the conversation or
    // in a narrow chat, rather than its words cut.
    let words = row![head, buttons.wrap().vertical_spacing(4)]
        .spacing(8)
        .align_y(Alignment::Center)
        .wrap()
        .vertical_spacing(4);
    let body = row![container(words).width(Length::Fill), keep]
        .spacing(8)
        .align_y(Alignment::Center);
    let ground = theme.sidebar;
    let card = container(body)
        .padding([6, 12])
        .width(Length::Fill)
        .style(move |_| rounded(ground, 10));
    Some(crate::widgets::come::appear(
        column![card, Space::new().height(6)],
        crate::widgets::come::How::Rise(6.0),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(cells: &[&[&str]]) -> Rows {
        cells
            .iter()
            .map(|row| row.iter().map(|cell| (*cell).to_owned()).collect())
            .collect()
    }

    #[test]
    fn a_spreadsheets_cells_are_read_with_their_quotes_and_breaks() {
        let copied = "Name\tNote\r\nTea\t\"two\nlines, \"\"hot\"\"\"\r\nTap\t5\" wide\r\n";
        assert_eq!(
            read(copied),
            Some(rows(&[
                &["Name", "Note"],
                &["Tea", "two lines, \"hot\""],
                &["Tap", "5\" wide"],
            ]))
        );
        // A blank row and a blank column go; a short row is filled.
        assert_eq!(
            read("a\t\tb\n\t\t\nc\t\td\ntotal\n"),
            Some(rows(&[&["a", "b"], &["c", "d"], &["total", ""]]))
        );
    }

    #[test]
    fn what_isnt_a_table_is_let_be() {
        for text in [
            "See you at eight,\nbring the cards.",
            "one\ttwo",
            "a\nb\nc",
            "\tlet a = 1;\n\tlet b = 2;\n",
            "if a:\n\tb()\n\tc()\n\td()\n",
            "```\na\tb\nc\td\n```",
            "",
        ] {
            assert_eq!(read(text), None, "{text:?}");
        }
        let long = "a\tb\n".repeat(MOST_ROWS + 1);
        assert_eq!(read(&long), None);
    }

    #[test]
    fn a_block_lines_its_columns_up_and_numbers_on_the_right() {
        let table = rows(&[&["Item", "Price"], &["茶", "3.50"], &["Coffee", "12.00"]]);
        assert_eq!(
            block(&table),
            "```\nItem    Price\n------  -----\n茶       3.50\nCoffee  12.00\n```"
        );
    }

    #[test]
    fn a_markdown_table_is_one_the_window_reads_back() {
        use backcord_core::blocks::{Align, table_aligns, table_cells};
        let table = rows(&[
            &["A|B", "N"],
            &["*x* `y", "-4%"],
            &["https://a.example/b_c", ""],
        ]);
        let written = markdown(&table);
        let lines: Vec<&str> = written.lines().collect();
        assert_eq!(table_cells(lines[0]), ["A\\|B", "N"]);
        assert_eq!(
            table_aligns(lines[1]),
            Some(vec![Align::Left, Align::Right])
        );
        assert_eq!(table_cells(lines[2]), ["\\*x\\* \\`y", "-4%"]);
        assert_eq!(table_cells(lines[3]), ["https://a.example/b_c", ""]);
    }

    #[test]
    fn a_table_goes_on_lines_of_its_own() {
        assert_eq!(placed("ab", 0..2, "T"), Some(("T".into(), 1)));
        assert_eq!(
            placed("see ab now", 4..6, "T"),
            Some(("see \nT\n now".into(), 6))
        );
        assert_eq!(
            placed("see\nab\nnow", 4..6, "T"),
            Some(("see\nT\nnow".into(), 5))
        );
        assert_eq!(placed("ab", 1..9, "T"), None);
    }
}
