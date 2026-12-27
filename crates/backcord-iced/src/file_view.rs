//! A text file whole, from its card's View whole file: its lines numbered,
//! coloured as a code block in its language is (or in another, chosen
//! here), wrapped or scrolled across, with Find (Ctrl+F), Copy and Save. Only the lines in
//! view are built, so a file as long as a preview takes
//! (`chat::FILE_PREVIEW_KEPT`) scrolls as a short one does; it's coloured
//! once, as it opens or its language changes, and let go of as it closes.

use std::{ops::Range, sync::Arc};

use backcord_core::application::{FilePreview, file_preview_key};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Padding, Task,
    widget::{Space, column, container, operation, row, scrollable, text},
};

use crate::{
    app::{App, Message},
    controls::{Kind, action},
    ctx::Ctx,
    form,
    highlight::{self, Tint},
    pictures::Icon,
    style::rounded,
    widgets::Rows,
};

/// The widest the dialog is, and what it stays in from the window's edges.
const WIDEST: f32 = 960.0;
const ROOM: f32 = 48.0;
/// What is over and under the lines in it, its padding too.
const CHROME: f32 = 176.0;
/// A line's height, the room one column takes at its size, and the lines'
/// room after their numbers and at their end.
const LINE: f32 = 18.0;
const COLUMN: f32 = 8.0;
const GAP: f32 = 14.0;
/// The longest stretch laid out as one line, wrapped or not: a file of one
/// long line (minified code) would be laid out whole each time it's drawn.
const LONGEST: usize = 1000;
const LINES: &str = "file-view-lines";
/// Find's field, and the height its row takes from the lines.
const FIND: &str = "file-view-find";
const FIND_ROW: f32 = 46.0;

/// The languages it colours, each with the names `highlight` knows it by,
/// a file's extension among them. The first is none.
const LANGUAGES: [(&str, &[&str]); 21] = [
    ("Plain text", &["", "txt", "log"]),
    ("Bash", &["sh", "bash", "zsh", "fish"]),
    ("C / C++", &["cpp", "c", "h", "hpp", "cc", "cxx"]),
    ("C#", &["cs"]),
    ("CSS", &["css", "scss", "less"]),
    ("Diff", &["diff", "patch"]),
    ("Go", &["go"]),
    ("HTML / XML", &["html", "xml", "svg", "vue", "svelte"]),
    ("Java", &["java"]),
    ("JavaScript", &["js", "jsx", "mjs", "cjs"]),
    ("JSON", &["json", "jsonc", "json5"]),
    ("Kotlin", &["kt", "kts"]),
    ("Lua", &["lua", "luau"]),
    ("PHP", &["php"]),
    ("PowerShell", &["ps1"]),
    ("Python", &["py"]),
    ("Ruby", &["rb"]),
    ("Rust", &["rs"]),
    ("SQL", &["sql"]),
    ("TypeScript", &["ts", "tsx"]),
    (
        "YAML / TOML",
        &["yaml", "yml", "toml", "ini", "cfg", "conf", "properties"],
    ),
];

/// The dialog while it's open.
pub struct Shown {
    item: String,
    index: usize,
    name: String,
    text: Arc<str>,
    /// The file goes on past what was kept of it.
    cut: bool,
    language: String,
    tints: Vec<(Range<usize>, Option<Tint>)>,
    lines: Vec<Line>,
    /// How many lines the file has, and the most columns one shown takes.
    count: usize,
    widest: usize,
    pub(crate) wrap: bool,
    /// The columns the lines were last cut at.
    cut_at: usize,
    find: Option<Find>,
    /// The language's list is open.
    picking: bool,
    offset: f32,
}

/// What's looked for in the file, where it is, and which of those it's at.
#[derive(Default)]
struct Find {
    words: String,
    hits: Vec<Range<usize>>,
    at: usize,
}

/// One line as it shows: part of one of the file's, whose number it has
/// when it starts it.
#[derive(Debug, PartialEq, Eq)]
struct Line {
    number: usize,
    starts: bool,
    range: Range<usize>,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// A card's View whole file: its message's item, and its place among
    /// the attachments.
    Open(String, usize),
    Close,
    /// The preview of a message's attachment to the clipboard, all of it.
    Copy(String, usize),
    Wrap(bool),
    /// The language's list opened or closed, or one chosen.
    Languages,
    Language(usize),
    Scrolled(f32),
    /// Find opened (Ctrl+F too), or closed.
    Find(bool),
    Words(String),
    /// The next place found, or the one before.
    Next(bool),
    /// Enter: the next one, or the one before with Shift held.
    Submit,
}

fn message(event: Event) -> Message {
    Message::FileView(event)
}

/// How many columns `character` takes: a tab at most eight, a wide
/// script's two.
fn columns(character: char) -> usize {
    match character {
        '\t' => 8,
        character if u32::from(character) >= 0x1100 => 2,
        _ => 1,
    }
}

/// The lines of `text` cut at `most` columns, how many it has, and the
/// most columns one takes.
fn cut_lines(text: &str, most: usize) -> (Vec<Line>, usize, usize) {
    let mut lines = Vec::new();
    let (mut count, mut widest, mut start): (usize, usize, usize) = (0, 0, 0);
    for whole in text.split_inclusive('\n') {
        let said = whole.trim_end_matches(['\n', '\r']);
        count += 1;
        let (mut from, mut taken): (usize, usize) = (0, 0);
        for (at, character) in said.char_indices() {
            let takes = columns(character);
            if taken + takes > most && at > from {
                lines.push(Line {
                    number: count,
                    starts: from == 0,
                    range: start + from..start + at,
                });
                widest = widest.max(taken);
                (from, taken) = (at, 0);
            }
            taken += takes;
        }
        lines.push(Line {
            number: count,
            starts: from == 0,
            range: start + from..start + said.len(),
        });
        widest = widest.max(taken);
        start += whole.len();
    }
    (lines, count, widest)
}

/// Where `words` are in `text`, whatever their case, each past the one
/// before.
fn find_all(text: &str, words: &str) -> Vec<Range<usize>> {
    let wanted: Vec<char> = words.chars().flat_map(char::to_lowercase).collect();
    let Some(first) = wanted.first() else {
        return Vec::new();
    };
    let mut hits = Vec::new();
    let mut from = 0;
    while let Some(character) = text[from..].chars().next() {
        let met = (character.to_lowercase().next() == Some(*first))
            .then(|| starts_with(&text[from..], &wanted))
            .flatten();
        match met {
            Some(long) => {
                hits.push(from..from + long);
                from += long;
            }
            None => from += character.len_utf8(),
        }
    }
    hits
}

/// How much of `text` its start being `wanted`, in lower case, takes; none
/// when it starts otherwise.
fn starts_with(text: &str, wanted: &[char]) -> Option<usize> {
    let mut left = wanted;
    for (at, character) in text.char_indices() {
        if left.is_empty() {
            return Some(at);
        }
        for lower in character.to_lowercase() {
            let (next, rest) = left.split_first()?;
            if *next != lower {
                return None;
            }
            left = rest;
        }
    }
    left.is_empty().then_some(text.len())
}

/// How many lines a file has, as its card and the dialog say it.
pub fn count_words(count: usize) -> String {
    if count == 1 {
        tr("1 line").to_owned()
    } else {
        t(format!("{count} lines"))
    }
}

/// The room the lines' numbers take.
fn gutter(count: usize) -> f32 {
    (count.max(1).ilog10() + 1) as f32 * COLUMN + 12.0
}

/// The lines' box in a window this big.
fn view_size(window: iced::Size) -> iced::Size {
    iced::Size::new(
        (window.width - ROOM).clamp(240.0, WIDEST) - 40.0,
        (window.height - ROOM - CHROME).max(120.0),
    )
}

impl Shown {
    /// The lines cut again, to the box's width or to their own.
    fn lay(&mut self, window: iced::Size) {
        self.cut_at = self.columns_in(window);
        (self.lines, self.count, self.widest) = cut_lines(&self.text, self.cut_at);
    }

    /// The columns a line is cut at in a window this big.
    fn columns_in(&self, window: iced::Size) -> usize {
        if self.wrap {
            let room = view_size(window).width - gutter(self.count) - 2.0 * GAP;
            ((room / COLUMN) as usize).clamp(20, LONGEST)
        } else {
            LONGEST
        }
    }

    /// The lines cut again, the one at the top staying there, however many
    /// it takes now.
    fn lay_again(&mut self, window: iced::Size) -> Task<Message> {
        let top = self
            .lines
            .get((self.offset / LINE) as usize)
            .map_or(1, |line| line.number);
        self.lay(window);
        self.offset = self.lines.partition_point(|line| line.number < top) as f32 * LINE;
        self.scroll(0.0)
    }

    fn scroll(&self, x: f32) -> Task<Message> {
        operation::scroll_to(
            LINES,
            scrollable::AbsoluteOffset {
                x: Some(x),
                y: Some(self.offset),
            },
        )
    }

    /// The lines' box, Find's row over it while it's open.
    fn box_size(&self, window: iced::Size) -> iced::Size {
        let size = view_size(window);
        if self.find.is_some() {
            iced::Size::new(size.width, (size.height - FIND_ROW).max(120.0))
        } else {
            size
        }
    }

    /// Scrolls to the place Find is at, in the middle.
    fn show_found(&mut self, window: iced::Size) -> Task<Message> {
        let Some(hit) = self
            .find
            .as_ref()
            .and_then(|find| find.hits.get(find.at))
            .cloned()
        else {
            return Task::none();
        };
        let size = self.box_size(window);
        let at = self
            .lines
            .partition_point(|line| line.range.end <= hit.start);
        let Some(line) = self.lines.get(at) else {
            return Task::none();
        };
        let before: usize = self.text[line.range.start.min(hit.start)..hit.start]
            .chars()
            .map(columns)
            .sum();
        let across = gutter(self.count) + GAP + before as f32 * COLUMN;
        let most = (self.lines.len() as f32 * LINE - size.height).max(0.0);
        self.offset = (at as f32 * LINE - (size.height - LINE) / 2.0).clamp(0.0, most);
        self.scroll(if across > size.width * 0.8 {
            across - size.width / 2.0
        } else {
            0.0
        })
    }

    /// `part` of the file cut where what Find found starts and ends, each
    /// piece with the place it's of, if it's one.
    fn found_in(&self, part: Range<usize>) -> Vec<(Range<usize>, Option<usize>)> {
        let hits = self
            .find
            .as_ref()
            .map_or(&[][..], |find| find.hits.as_slice());
        let first = hits.partition_point(|hit| hit.end <= part.start);
        let mut pieces = Vec::new();
        let mut from = part.start;
        for (index, hit) in hits.iter().enumerate().skip(first) {
            if hit.start >= part.end {
                break;
            }
            let (start, end) = (hit.start.max(from), hit.end.min(part.end));
            if start > from {
                pieces.push((from..start, None));
            }
            pieces.push((start..end, Some(index)));
            from = end;
        }
        if from < part.end {
            pieces.push((from..part.end, None));
        }
        pieces
    }

    fn colour(&mut self) {
        self.tints = highlight::whole(&self.language, &self.text);
    }

    /// The part of the file `range` is, in its tints.
    fn spans(&self, range: &Range<usize>) -> impl Iterator<Item = (Range<usize>, Option<Tint>)> {
        let first = self
            .tints
            .partition_point(|(stretch, _)| stretch.end <= range.start);
        let range = range.clone();
        self.tints[first..]
            .iter()
            .take_while({
                let end = range.end;
                move |(stretch, _)| stretch.start < end
            })
            .map(move |(stretch, tint)| {
                (
                    stretch.start.max(range.start)..stretch.end.min(range.end),
                    *tint,
                )
            })
    }
}

/// The window's room changed: wrapped lines are cut to it again.
pub fn refit(app: &mut App) -> Task<Message> {
    let window = app.ctx().look.window;
    match &mut app.file_view {
        Some(shown) if shown.columns_in(window) != shown.cut_at => shown.lay_again(window),
        _ => Task::none(),
    }
}

/// Escape: Find goes first, then the dialog.
pub fn escape(app: &mut App) -> Task<Message> {
    let finding = app
        .file_view
        .as_ref()
        .is_some_and(|shown| shown.find.is_some());
    update(
        app,
        if finding {
            Event::Find(false)
        } else {
            Event::Close
        },
    )
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    let window = app.ctx().look.window;
    match event {
        Event::Open(item, index) => {
            let state = app.client.state();
            let Some(FilePreview::Shown(text, cut)) =
                state.file_previews.get(&file_preview_key(&item, index))
            else {
                return Task::none();
            };
            let Some(file) = state
                .message(&item)
                .and_then(|message| message.attachments.get(index))
            else {
                return Task::none();
            };
            let name = backcord_core::security::shown_name(&file.name).into_owned();
            let mut shown = Shown {
                language: file
                    .name
                    .rsplit_once('.')
                    .map_or("", |(_, extension)| extension)
                    .to_ascii_lowercase(),
                item,
                index,
                name,
                text: Arc::clone(text),
                cut: *cut,
                tints: Vec::new(),
                lines: Vec::new(),
                count: 0,
                widest: 0,
                wrap: false,
                cut_at: LONGEST,
                find: None,
                picking: false,
                offset: 0.0,
            };
            shown.lay(window);
            shown.colour();
            app.file_view = Some(shown);
            operation::focus(crate::app::NOBODY)
        }
        Event::Close => {
            app.file_view = None;
            crate::composer::refocus(app)
        }
        Event::Copy(item, index) => {
            let previews = &app.client.state().file_previews;
            match previews.get(&file_preview_key(&item, index)) {
                Some(FilePreview::Shown(text, _)) => iced::clipboard::write(text.to_string()),
                _ => match &app.file_view {
                    // Its card folded, or let go of, under the dialog.
                    Some(shown) if shown.item == item && shown.index == index => {
                        iced::clipboard::write(shown.text.to_string())
                    }
                    _ => Task::none(),
                },
            }
        }
        Event::Wrap(on) => {
            let Some(shown) = &mut app.file_view else {
                return Task::none();
            };
            shown.wrap = on;
            shown.lay_again(window)
        }
        Event::Find(open) => {
            let Some(shown) = &mut app.file_view else {
                return Task::none();
            };
            if !open {
                shown.find = None;
                return operation::focus(crate::app::NOBODY);
            }
            shown.find.get_or_insert_default();
            operation::focus(FIND)
        }
        Event::Words(words) => {
            let Some(shown) = &mut app.file_view else {
                return Task::none();
            };
            let hits = find_all(&shown.text, &words);
            // The first from the line at the top on, else the file's first.
            let from = shown
                .lines
                .get((shown.offset / LINE) as usize)
                .map_or(0, |line| line.range.start);
            let at = hits
                .iter()
                .position(|hit| hit.start >= from)
                .unwrap_or_default();
            shown.find = Some(Find { words, hits, at });
            shown.show_found(window)
        }
        Event::Submit => {
            let on = !app.modifiers.shift();
            update(app, Event::Next(on))
        }
        Event::Next(on) => {
            let Some(shown) = &mut app.file_view else {
                return Task::none();
            };
            if let Some(find) = shown.find.as_mut().filter(|find| !find.hits.is_empty()) {
                let count = find.hits.len();
                find.at = (find.at + if on { 1 } else { count - 1 }) % count;
            }
            shown.show_found(window)
        }
        Event::Languages => {
            if let Some(shown) = &mut app.file_view {
                shown.picking = !shown.picking;
            }
            Task::none()
        }
        Event::Language(index) => {
            if let Some(shown) = &mut app.file_view
                && let Some((_, names)) = LANGUAGES.get(index)
            {
                shown.picking = false;
                names[0].clone_into(&mut shown.language);
                shown.colour();
            }
            Task::none()
        }
        Event::Scrolled(offset) => {
            if let Some(shown) = &mut app.file_view {
                shown.offset = offset;
            }
            Task::none()
        }
    }
}

/// The dialog, while it's open.
pub fn view<'a>(shown: Option<&'a Shown>, ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let shown = shown?;
    let theme = ctx.look.theme;
    let size = shown.box_size(ctx.look.window);
    let numbers = gutter(shown.count);
    // At least the box's width, and all a line takes beside its number.
    let across = (numbers + 2.0 * GAP + shown.widest as f32 * COLUMN).max(size.width);
    let mut rows = Rows::new(shown.lines.len() as f32 * LINE);
    // Lines that all fit once the window grew report no scrolling.
    let most = (shown.lines.len() as f32 * LINE - size.height).max(0.0);
    let first = ((shown.offset.min(most) / LINE) as usize).saturating_sub(4);
    let built = (size.height / LINE) as usize + 9;
    for (at, line) in shown.lines.iter().enumerate().skip(first).take(built) {
        let number: Element<'a, Message> = if line.starts {
            text(line.number)
                .size(13)
                .line_height(iced::Pixels(LINE))
                .font(iced::Font::MONOSPACE)
                .color(theme.muted)
                .wrapping(text::Wrapping::None)
                .into()
        } else {
            Space::new().into()
        };
        let spans: Vec<iced::advanced::text::Span<'a, (), iced::Font>> = shown
            .spans(&line.range)
            .flat_map(|(part, tint)| {
                shown
                    .found_in(part)
                    .into_iter()
                    .map(move |(piece, hit)| (piece, tint, hit))
            })
            .map(|(piece, tint, hit)| {
                let span = iced::widget::span(&shown.text[piece])
                    .font(iced::Font::MONOSPACE)
                    .color(tint.map_or(theme.text, |tint| tint.color(theme)));
                match hit {
                    // The one Find is at stands out from the others.
                    Some(hit) if shown.find.as_ref().is_some_and(|find| find.at == hit) => {
                        span.color(theme.accent_ink()).background(theme.accent)
                    }
                    Some(_) => span.background(theme.search_highlight),
                    None => span,
                }
            })
            .collect();
        let words = iced::widget::rich_text(spans)
            .size(13)
            .line_height(iced::Pixels(LINE))
            .wrapping(text::Wrapping::None);
        rows.push(
            at as u64,
            at as f32 * LINE,
            LINE,
            row![
                container(number).width(numbers).align_x(Alignment::End),
                words,
            ]
            .spacing(GAP),
        );
    }
    let sunken = theme.sunken;
    let lines = container(
        scrollable(container(rows).width(across))
            .id(LINES)
            .direction(scrollable::Direction::Both {
                vertical: crate::widgets::no_bar(),
                horizontal: crate::widgets::no_bar(),
            })
            .on_scroll(|viewport| message(Event::Scrolled(viewport.absolute_offset().y)))
            .width(Length::Fill)
            .height(size.height),
    )
    .padding([4, 0])
    .style(move |_| rounded(sunken, 6));
    let language = form::dropdown(
        LANGUAGES
            .iter()
            .map(|(name, _)| tr(name).to_owned())
            .collect(),
        Some(
            LANGUAGES
                .iter()
                .position(|(_, names)| names.contains(&shown.language.as_str()))
                .unwrap_or(0),
        ),
        shown.picking,
        message(Event::Languages),
        |index| message(Event::Language(index)),
    )
    .width(180.0)
    .height(34.0)
    .view(ctx.look);
    let wrap = action(
        theme,
        tr("Wrap lines"),
        if shown.wrap {
            Kind::Primary
        } else {
            Kind::Plain
        },
        Some(message(Event::Wrap(!shown.wrap))),
    )
    .small();
    let finds = shown.find.is_some();
    let find = action(
        theme,
        tr("Find"),
        if finds { Kind::Primary } else { Kind::Plain },
        Some(message(Event::Find(!finds))),
    )
    .small();
    let copy = action(
        theme,
        tr("Copy"),
        Kind::Plain,
        Some(message(Event::Copy(shown.item.clone(), shown.index))),
    )
    .small();
    let save = action(
        theme,
        tr("Save"),
        Kind::Plain,
        Some(Message::Image(crate::image_viewer::Event::Save(
            shown.item.clone(),
            shown.index,
        ))),
    )
    .small();
    let count = if shown.cut {
        tr("The file goes on: save it to read the rest.").to_owned()
    } else {
        count_words(shown.count)
    };
    let tools = row![
        language,
        wrap,
        find,
        container(crate::elide::elide(count).size(13).color(theme.muted))
            .width(Length::Fill)
            .padding(Padding::ZERO.left(4)),
        copy,
        save,
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let mut body = column![
        ctx.look
            .dialog_head(shown.name.as_str(), message(Event::Close)),
        tools,
    ]
    .spacing(12)
    .padding(20);
    if let Some(find) = &shown.find {
        body = body.push(find_row(ctx, find));
    }
    let body = body.push(lines);
    Some(crate::dialog::dialog(
        theme,
        body.into(),
        size.width + 40.0,
        message(Event::Close),
    ))
}

/// Find's row: its field, which of the places found shows, and the arrows
/// between them.
fn find_row<'a>(ctx: Ctx<'a>, find: &'a Find) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let said = if find.words.is_empty() {
        String::new()
    } else if find.hits.is_empty() {
        tr("No matches").to_owned()
    } else {
        t(format!("{} of {}", find.at + 1, find.hits.len()))
    };
    row![
        form::entry(theme, FIND, tr("Find in this file"), &find.words)
            .size(14)
            .padding([7, 10])
            .on_input(|words| message(Event::Words(words)))
            .on_submit(message(Event::Submit)),
        text(said)
            .size(13)
            .color(theme.muted)
            .wrapping(text::Wrapping::None),
        ctx.look
            .icon_button(
                Icon::ChevronUp,
                tr("Previous match"),
                message(Event::Next(false))
            )
            .size(32.0, 18),
        ctx.look
            .icon_button(
                Icon::ChevronDown,
                tr("Next match"),
                message(Event::Next(true))
            )
            .size(32.0, 18),
    ]
    .spacing(8)
    .height(FIND_ROW - 12.0)
    .align_y(Alignment::Center)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_found_whatever_their_case_and_letters() {
        assert_eq!(find_all("One one ONE", "one"), [0..3, 4..7, 8..11]);
        assert_eq!(find_all("aaaa", "aa"), [0..2, 2..4], "each past the last");
        assert_eq!(find_all("Perché PERCHÉ", "ché"), [3..7, 11..15]);
        assert_eq!(find_all("漢字", "字").first(), Some(&(3..6)));
        assert!(find_all("abc", "").is_empty());
        assert!(find_all("ab", "abc").is_empty());
    }

    fn cut(text: &str, most: usize) -> (Vec<(usize, bool, &str)>, usize, usize) {
        let (lines, count, widest) = cut_lines(text, most);
        let lines = lines
            .into_iter()
            .map(|line| (line.number, line.starts, &text[line.range]))
            .collect();
        (lines, count, widest)
    }

    #[test]
    fn a_files_lines_are_numbered_and_cut_to_the_columns_there_are() {
        assert_eq!(
            cut("one\r\n\nthree\n", 80),
            (
                vec![(1, true, "one"), (2, true, ""), (3, true, "three")],
                3,
                5
            ),
            "the last line's end starts no other"
        );
        assert_eq!(
            cut("abcdefg\nhi", 3),
            (
                vec![
                    (1, true, "abc"),
                    (1, false, "def"),
                    (1, false, "g"),
                    (2, true, "hi"),
                ],
                2,
                3
            )
        );
        // A wide script's letters take two columns, whole.
        assert_eq!(cut("漢字か", 5).0, [(1, true, "漢字"), (1, false, "か")]);
        // One wider than there is room for still shows.
        assert_eq!(cut("\ta", 4).0, [(1, true, "\t"), (1, false, "a")]);
        assert_eq!(cut("", 80), (Vec::new(), 0, 0));
    }

    /// Every language listed but the first is one the highlighter knows,
    /// under each of its names.
    #[test]
    fn every_language_listed_is_coloured() {
        for (name, known) in &LANGUAGES[1..] {
            for language in *known {
                assert!(highlight::knows(language), "{name}: {language}");
            }
        }
    }
}
