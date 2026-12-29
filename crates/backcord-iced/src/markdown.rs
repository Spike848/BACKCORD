//! Message Markdown as Discord's client lays it out, for the timeline and
//! the header's topic: the core's blocks (headings, subtext, quotes, fenced
//! code) apart, and in each the inline styles as runs ([`inline`]): bold,
//! italic, underline, strikethrough, inline code, lists, links, mentions in
//! their colour, and spoilers covered until clicked.
//!
//! The rules are Discord's, not CommonMark's: every line break and blank
//! line shows, `__text__` is underlined, styles open and close inside
//! words, `*text *` is italic, and a masked link that Discord won't make
//! one shows as typed.
//! Custom emoji ([`with_emoji`]) take the room of their picture in the
//! text, which is drawn there. With Messages' Markdown Tables on, GitHub's
//! tables show as tables ([`Table`]), their columns aligned as their row of
//! dashes says; one that isn't well made stays text.

mod inline;

use backcord_core::emoji::table as emojis;
use backcord_core::{
    blocks::{self, Block, Kind},
    chat::{ChatMessage, Notice, NoticeKind},
    links,
    mention::Mentioned,
};
use iced::{
    Color, Element, Font, Length, Padding,
    border::Radius,
    font::Style as FontStyle,
    widget::{Space, column, container, row, span, text::Span},
};

use crate::{
    app::Message,
    fonts::{BOLD, REGULAR},
    piece::Piece,
    widgets::Fold,
};

/// A run of text in one style.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    /// `__text__`, as Discord underlines it.
    pub underline: bool,
    pub code: bool,
    /// Where a click goes: a web address, a mention's target, a spoiler.
    pub link: Option<String>,
    /// A mention's colour, `0xrrggbb`.
    pub color: Option<u32>,
    /// A spoiler not yet revealed: covered, its link reveals it.
    pub hidden: bool,
    /// On the first run of a covered spoiler, all of it as written with its
    /// `||`, which a copy has in place of the cover.
    pub covers: Option<Box<str>>,
    /// A custom emoji: the address of its picture, and its `:name:`. Its
    /// text is [`EMOJI_MARK`], which keeps its picture's room.
    pub emoji: Option<(String, String)>,
    /// A word a search found, which its result highlights.
    pub highlight: bool,
    /// In a code block, what the code is, which colours it.
    pub tint: Option<crate::highlight::Tint>,
    /// ANSI Colours: the ground an `ansi` block's code asks for, `0xrrggbb`.
    pub ground: Option<u32>,
    /// Shown as typed, after a backslash or in a name: no emoji's name in it
    /// is read, and an emoji in it stays small.
    pub raw: bool,
}

/// Whether a coloured link is a mention drawn on a pill: a person's, a
/// role's, a channel's, a command's or everyone's.
fn pilled(link: &str) -> bool {
    link.starts_with("backcord:user/")
        || link.starts_with("backcord:role/")
        || link.starts_with("backcord:channel/")
        || link == "backcord:everyone"
        || link.starts_with("backcord:command/")
        || link.starts_with("backcord:tag/")
        || link.starts_with(crate::game_mentions::LINK)
}

/// Whether a link is a Discord timestamp's, drawn on a grey pill with its
/// full date over it.
pub fn timed(link: &str) -> bool {
    link.starts_with("backcord:time/")
}

/// What shows over a link under the pointer: a timestamp's full date.
pub fn link_title(link: &str) -> Option<String> {
    // Twitch Emotes: an emote's name and where it is from.
    if let Some(title) = backcord_core::emojiplus_emotes::link_title(link) {
        return Some(title);
    }
    match backcord_core::mention::target(link)? {
        backcord_core::mention::Target::Time { seconds, .. } => {
            Some(backcord_core::clock::timestamp(seconds, 'F'))
        }
        _ => None,
    }
}

/// The time `seconds` in full, as the tip over a message's time, "(edited)"
/// or a notice's time says it.
pub fn full_time(seconds: u64) -> String {
    backcord_core::clock::timestamp(i64::try_from(seconds).unwrap_or(i64::MAX), 'F')
}

/// What a message's last line ends with, small and grey: "(edited)", or a
/// notice's time.
#[derive(Clone, Copy, Debug)]
pub struct After<'a> {
    pub words: &'a str,
    pub size: f32,
    /// The time its tip says in full, in seconds; zero for no tip.
    pub at: u64,
}

/// What a body's view has besides its text.
#[derive(Default)]
struct Extra<'a> {
    mark: Option<After<'a>>,
    /// Where all of it leads: an embed's title.
    leads: Option<String>,
    /// Its long code blocks and quotes fold (Fold long code and quotes).
    folds: bool,
}

/// A long code block or quote folded shows its first [`BLOCK_LINES`], once
/// it's more than [`BLOCK_SPARE`] longer, so Show more never uncovers only a
/// line or two.
const BLOCK_LINES: usize = 12;
const BLOCK_SPARE: f32 = 3.0;
/// The room between it and its Show more.
const BLOCK_GAP: f32 = 4.0;

/// Marks the words `words` found in `body`, as a search's results do:
/// everywhere but in code blocks, custom emoji and covered spoilers.
pub fn highlight(body: &mut Body, words: &backcord_core::search_words::Words) {
    if words.is_empty() {
        return;
    }
    for part in &mut body.parts {
        if part.shape == Shape::Code {
            continue;
        }
        for each in each_runs(part) {
            let mut runs = Vec::with_capacity(each.len());
            for run in std::mem::take(each) {
                let marks = if run.emoji.is_some() || run.hidden {
                    Vec::new()
                } else {
                    words.marks(&run.text)
                };
                if marks.is_empty() {
                    runs.push(run);
                    continue;
                }
                let mut at = 0;
                for mark in marks {
                    if mark.start > at {
                        runs.push(Run {
                            text: run.text[at..mark.start].to_owned(),
                            ..run.clone()
                        });
                    }
                    runs.push(Run {
                        text: run.text[mark.clone()].to_owned(),
                        highlight: true,
                        ..run.clone()
                    });
                    at = mark.end;
                }
                if at < run.text.len() {
                    runs.push(Run {
                        text: run.text[at..].to_owned(),
                        ..run
                    });
                }
            }
            *each = runs;
        }
    }
}

/// What stands in a custom emoji's place in text: a space an em wide, its
/// span sized to the picture.
pub const EMOJI_MARK: char = '\u{2003}';
const EMOJI_MARK_STR: &str = "\u{2003}";
/// A custom emoji's picture against its text's size, as Discord's 22 px in
/// 16 px text.
pub const EMOJI_SCALE: f32 = 1.375;
/// Inline code's size against the text's it's in, as Discord's 85%.
const CODE_SCALE: f32 = 0.85;
/// The room at either side of inline code in its box, against the text's
/// size, which moves the text beside it.
const CODE_PAD: f32 = 0.2;
/// How tall inline code's box is against the text's size: 17.5 px in 14 px
/// text, in the middle of its line.
const CODE_TALL: f32 = 1.25;

/// One piece of text: literal text, or a custom emoji found by its `:name:`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InlinePart<'a> {
    Text(&'a str),
    Emoji(&'a backcord_core::chat::CustomEmoji),
}

/// Splits `text` into literal text and the custom `emoji` named in it, the
/// earliest name again and again.
pub fn split_emoji<'a>(
    text: &'a str,
    emoji: &'a [backcord_core::chat::CustomEmoji],
) -> Vec<InlinePart<'a>> {
    if text.is_empty() {
        return Vec::new();
    }
    if emoji.is_empty() {
        return vec![InlinePart::Text(text)];
    }
    // Where each name comes next: looked for again only once passed, not
    // every name through the whole text at each emoji.
    let next = |each: &backcord_core::chat::CustomEmoji, from: usize| {
        let found = text[from..].find(&each.text)?;
        (!each.text.is_empty()).then_some(from + found)
    };
    let mut places: Vec<Option<usize>> = emoji.iter().map(|each| next(each, 0)).collect();
    let mut parts = Vec::new();
    let mut from = 0;
    while let Some((at, index)) = places
        .iter()
        .enumerate()
        .filter_map(|(index, place)| Some(((*place)?, index)))
        .min()
    {
        let found = &emoji[index];
        if at > from {
            parts.push(InlinePart::Text(&text[from..at]));
        }
        parts.push(InlinePart::Emoji(found));
        from = at + found.text.len();
        for (place, each) in places.iter_mut().zip(emoji) {
            if place.is_some_and(|place| place < from) {
                *place = next(each, from);
            }
        }
    }
    if from < text.len() {
        parts.push(InlinePart::Text(&text[from..]));
    }
    parts
}

impl Run {
    fn same_style(&self, other: &Run) -> bool {
        self.bold == other.bold
            && self.italic == other.italic
            && self.strike == other.strike
            && self.underline == other.underline
            && self.code == other.code
            && self.link == other.link
            && self.color == other.color
            && self.hidden == other.hidden
            && self.highlight == other.highlight
            && self.tint == other.tint
            && self.ground == other.ground
            && self.raw == other.raw
            && self.emoji.is_none()
            && other.emoji.is_none()
    }
}

/// What a part is, as Discord sizes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Text,
    /// `#` to `###`.
    Heading(u8),
    Subtext,
    Code,
    /// A GitHub table: its cells are in [`Part::table`].
    Table,
}

/// Messages' Markdown Tables (off unless turned on), read as a body is laid
/// out; the rows are laid out again when it changes.
#[cfg(not(test))]
static TABLES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(test)]
thread_local! {
    /// A test's own Markdown Tables, off unless it turns them on.
    static TEST_TABLES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn set_tables(on: bool) {
    #[cfg(test)]
    TEST_TABLES.set(on);
    #[cfg(not(test))]
    TABLES.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn tables() -> bool {
    #[cfg(test)]
    return TEST_TABLES.get();
    #[cfg(not(test))]
    TABLES.load(std::sync::atomic::Ordering::Relaxed)
}

/// A table laid out: how each column lines up, its rows (its head first),
/// each as many cells as it has columns, and each column's share of the
/// width, by its widest cell's characters.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub aligns: Vec<blocks::Align>,
    pub rows: Vec<Vec<Vec<Run>>>,
    pub weights: Vec<u16>,
}

/// The fewest and most characters a column's share counts.
const COLUMN_SHARE: (u16, u16) = (3, 40);

impl Table {
    /// The table `reader`'s text is: its head, row of dashes and rows, each
    /// cell's inline styles read. A row with too few cells has empty ones
    /// added; one with too many loses those past the head's, as GitHub's.
    fn of(reader: &mut inline::Reader<'_>) -> Self {
        let typed = reader.text;
        let mut lines = typed.split('\n');
        let head = lines.next().unwrap_or_default();
        let aligns = lines
            .next()
            .and_then(blocks::table_aligns)
            .unwrap_or_default();
        let columns = aligns.len().max(1);
        let mut weights = vec![COLUMN_SHARE.0; columns];
        let mut rows = Vec::new();
        for line in std::iter::once(head).chain(lines) {
            let mut cells = Vec::with_capacity(columns);
            for (column, cell) in blocks::table_cells(line)
                .into_iter()
                .take(columns)
                .enumerate()
            {
                let start = cell.as_ptr() as usize - typed.as_ptr() as usize;
                let runs = reader.runs(start..start + cell.len());
                let width: usize = runs.iter().map(|run| run.text.chars().count()).sum();
                let width = u16::try_from(width).unwrap_or(u16::MAX).min(COLUMN_SHARE.1);
                weights[column] = weights[column].max(width);
                cells.push(runs);
            }
            cells.resize(columns, Vec::new());
            rows.push(cells);
        }
        Self {
            aligns,
            rows,
            weights,
        }
    }
}

/// One block of a body, with the space Discord's client leaves above it
/// (`margin`) and above it inside a quote's bar (`padding`).
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub shape: Shape,
    pub quoted: bool,
    pub quote_start: bool,
    pub quote_end: bool,
    pub margin: f32,
    pub padding: f32,
    /// Its text: a table's as typed, which copies and searches.
    pub runs: Vec<Run>,
    /// A table's cells, laid out.
    pub table: Option<Box<Table>>,
    /// A code block whose fence names `regex`: Regex Tester's field goes
    /// under it (`regex_tester.rs`).
    pub regex: bool,
}

impl Part {
    /// Its text as it shows.
    pub fn plain(&self) -> String {
        self.runs.iter().map(|run| run.text.as_str()).collect()
    }

    /// What a copy has in place of what shows, in order, and where that is
    /// in [`Self::plain`]: a custom emoji's name, as people type its mark's
    /// space too, and a covered spoiler as written, its `||` with it.
    pub fn stand_ins(&self) -> Vec<(std::ops::Range<usize>, &str)> {
        let mut out: Vec<(std::ops::Range<usize>, &str)> = Vec::new();
        // The link of the spoiler the run before is of: each has its own.
        let mut open: Option<&str> = None;
        let mut end = 0;
        for run in &self.runs {
            let at = end;
            end += run.text.len();
            let spoiler = run.link.as_deref().filter(|_| run.hidden);
            if spoiler.is_some() && spoiler == open {
                if let Some((place, _)) = out.last_mut() {
                    place.end = end;
                }
                continue;
            }
            open = None;
            if let Some((_, name)) = &run.emoji {
                out.push((at..end, name.as_str()));
            } else if let Some(written) = run.covers.as_deref() {
                out.push((at..end, written));
                open = spoiler;
            }
        }
        out
    }
}

/// A part's runs, and each of its table's cells'.
pub(crate) fn each_runs(part: &mut Part) -> impl Iterator<Item = &mut Vec<Run>> {
    let cells = part
        .table
        .iter_mut()
        .flat_map(|table| table.rows.iter_mut().flatten());
    std::iter::once(&mut part.runs).chain(cells)
}

/// Every run of a part, its table's cells' included, to read.
pub(crate) fn every_run(part: &Part) -> impl Iterator<Item = &Run> {
    let cells = part
        .table
        .iter()
        .flat_map(|table| table.rows.iter().flatten());
    std::iter::once(&part.runs).chain(cells).flatten()
}

/// A message's or topic's text, laid out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Body {
    pub parts: Vec<Part>,
    /// Nothing but one to thirty emoji: they show large.
    pub jumbo: bool,
}

impl Body {
    /// Which of its parts show as tables.
    pub fn tables(&self) -> Vec<usize> {
        let parts = self.parts.iter().enumerate();
        parts
            .filter(|(_, part)| part.table.is_some())
            .map(|(index, _)| index)
            .collect()
    }

    /// Whether it has no text at all, as [`Self::plain`] would be empty,
    /// told without making that text: every row on screen asks.
    pub fn is_blank(&self) -> bool {
        match self.parts.as_slice() {
            [] => true,
            [part] => part.runs.iter().all(|run| run.text.is_empty()),
            _ => false,
        }
    }

    /// Whether its last part is a line of text, which a mark such as
    /// "(edited)" follows on its line: not a code block, a table or a quote,
    /// which one goes under.
    pub fn ends_inline(&self) -> bool {
        self.parts.last().is_some_and(|part| {
            !part.quoted && matches!(part.shape, Shape::Text | Shape::Heading(_) | Shape::Subtext)
        })
    }

    /// Its text as it shows, parts on lines of their own.
    pub fn plain(&self) -> String {
        self.parts
            .iter()
            .map(Part::plain)
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// `markdown` laid out: mentions linked in their colour (`link_color` for
/// those without one), spoilers covered but those `revealed` says were
/// clicked, counted through the message `item`.
pub fn parse(
    markdown: &str,
    mentions: &[Mentioned],
    link_color: u32,
    item: &str,
    revealed: impl Fn(usize) -> bool,
) -> Body {
    parse_among(markdown, mentions, &[], link_color, item, revealed)
}

/// [`parse`] of a text whose custom emoji are `emoji`, which [`with_emoji`]
/// draws after: the underscores in their names are no Markdown, whatever
/// the name.
pub fn parse_among(
    markdown: &str,
    mentions: &[Mentioned],
    emoji: &[backcord_core::chat::CustomEmoji],
    link_color: u32,
    item: &str,
    revealed: impl Fn(usize) -> bool,
) -> Body {
    parse_in(
        markdown, mentions, emoji, link_color, item, &revealed, false,
    )
}

/// [`parse_among`] of a profile's bio, as Discord's client reads one:
/// lists, headings and subtext are a message's alone, so `- `, `# ` and
/// `-# ` show as typed. Its spoilers show, and emoji alone aren't large.
pub fn parse_bio(
    markdown: &str,
    mentions: &[Mentioned],
    emoji: &[backcord_core::chat::CustomEmoji],
    link_color: u32,
) -> Body {
    let shown = |_: usize| true;
    let mut body = parse_in(markdown, mentions, emoji, link_color, "bio", &shown, true);
    with_emoji(&mut body, emoji);
    body.jumbo = false;
    body
}

/// [`parse_among`] of an embed's title or a field's name, all one line of
/// one kind: a list's, heading's or subtext's mark shows as typed, and
/// "0. Rules" isn't the first of a list.
pub fn parse_name(
    markdown: &str,
    mentions: &[Mentioned],
    emoji: &[backcord_core::chat::CustomEmoji],
    link_color: u32,
    item: &str,
    revealed: impl Fn(usize) -> bool,
) -> Body {
    parse_in(markdown, mentions, emoji, link_color, item, &revealed, true)
}

/// What ends a line besides `\n` as the text is shaped: a selection counts
/// lines, and would copy others than those it's over.
const OTHER_BREAKS: [char; 6] = ['\r', '\u{1c}', '\u{1d}', '\u{1e}', '\u{85}', '\u{2029}'];

/// `run` with no line's end but `\n`: the others show as a space, as
/// Discord's client shows them, and the `\r` of a `\r\n` goes.
fn plain_breaks(run: &mut Run) {
    if run.text.contains(OTHER_BREAKS) {
        run.text = run.text.replace("\r\n", "\n").replace(OTHER_BREAKS, " ");
    }
}

/// [`parse_among`], or [`parse_bio`] of a `bio`.
fn parse_in(
    markdown: &str,
    mentions: &[Mentioned],
    emoji: &[backcord_core::chat::CustomEmoji],
    link_color: u32,
    item: &str,
    revealed: &dyn Fn(usize) -> bool,
    bio: bool,
) -> Body {
    let split = if bio {
        blocks::split_bio(markdown)
    } else {
        blocks::split_with(markdown, tables())
    };
    let split = split.unwrap_or_else(|| {
        vec![Block {
            kind: Kind::Text,
            quoted: false,
            runs: std::iter::once(0..markdown.len()).collect(),
        }]
    });
    let mut spoilers = 0;
    let mut parts = Vec::with_capacity(split.len());
    for (index, block) in split.iter().enumerate() {
        let typed = block.text(markdown);
        // Unindent: a code block without the indent its lines share.
        let typed = if block.kind == Kind::Code && backcord_core::extras::unindent() {
            std::borrow::Cow::Owned(backcord_core::extras::unindented(&typed).into_owned())
        } else {
            typed
        };
        let mut table = None;
        let mut regex = false;
        let runs = if block.kind == Kind::Code {
            let language = block
                .runs
                .first()
                .map_or("", |run| fence_language(markdown, run.start));
            if language.eq_ignore_ascii_case("ansi") && crate::text_extras::ansi_on() {
                crate::text_extras::ansi_runs(&typed)
            } else {
                regex = backcord_core::regex_tester::is_regex(language);
                crate::highlight::stretches(language, &typed)
                    .into_iter()
                    .map(|(range, tint)| Run {
                        text: typed[range].to_owned(),
                        code: true,
                        tint,
                        ..Run::default()
                    })
                    .collect()
            }
        } else {
            // The mentions in this block, at their places in its text.
            let mut here: Vec<(usize, &Mentioned)> = mentions
                .iter()
                .flat_map(|mention| mention.at.iter().map(move |&at| (at, mention)))
                .filter_map(|(at, mention)| {
                    let at = block.offset(at, mention.text.len())?;
                    (!mention.text.is_empty()
                        && typed
                            .get(at..)
                            .is_some_and(|rest| rest.starts_with(&mention.text)))
                    .then_some((at, mention))
                })
                .collect();
            // Where a name starts with another's ("@Alice", "@Al"), the
            // longer is the one written.
            here.sort_by_key(|(at, mention)| (*at, std::cmp::Reverse(mention.text.len())));
            here.dedup_by_key(|(at, _)| *at);
            let mut reader = inline::Reader {
                text: &typed,
                mentions: here,
                emoji,
                link_color,
                item,
                revealed,
                spoilers,
                lists: !bio && block.kind == Kind::Text,
                unclosed: std::cell::Cell::default(),
            };
            let runs = if block.kind == Kind::Table {
                table = Some(Box::new(Table::of(&mut reader)));
                vec![Run {
                    text: typed.to_string(),
                    ..Run::default()
                }]
            } else {
                reader.runs(0..typed.len())
            };
            spoilers = reader.spoilers;
            runs
        };
        let (margin, padding) = spacing(&split, index);
        parts.push(Part {
            shape: match block.kind {
                Kind::Text => Shape::Text,
                Kind::Heading(level) => Shape::Heading(level),
                Kind::Subtext => Shape::Subtext,
                Kind::Code => Shape::Code,
                Kind::Table => Shape::Table,
            },
            quoted: block.quoted,
            quote_start: block.quoted && !(index > 0 && split[index - 1].quoted),
            quote_end: block.quoted && !split.get(index + 1).is_some_and(|next| next.quoted),
            margin,
            padding,
            runs,
            table,
            regex,
        });
    }
    parts
        .iter_mut()
        .flat_map(each_runs)
        .flatten()
        .for_each(plain_breaks);
    let mut body = Body {
        jumbo: false,
        parts,
    };
    body.jumbo = is_jumbo(&body);
    body
}

/// Whether `body` is one to thirty emoji and nothing else, which show
/// large: none styled, quoted, covered or shown as typed, as in Discord's
/// client.
pub fn is_jumbo(body: &Body) -> bool {
    let [part] = body.parts.as_slice() else {
        return false;
    };
    // An emoji links to its card; any other link is a text's.
    let alone = |run: &Run| {
        !(run.bold
            || run.italic
            || run.strike
            || run.underline
            || run.code
            || run.hidden
            || run.raw)
            && (run.emoji.is_some()
                || run
                    .link
                    .as_deref()
                    .is_none_or(|link| link.starts_with(backcord_core::emoji::card::LINK)))
    };
    part.shape == Shape::Text
        && !part.quoted
        && part.runs.iter().all(alone)
        && only_emoji(
            &part
                .runs
                .iter()
                .map(|run| run.emoji.as_ref().map_or(run.text.as_str(), |_| "🙂"))
                .collect::<String>(),
        )
}

/// The language named after the fence that opens the code starting at
/// `start` in `markdown`, or nothing.
fn fence_language(markdown: &str, start: usize) -> &str {
    let before = &markdown[..start];
    let Some(fence) = before.rfind("```") else {
        return "";
    };
    // Only the fence's line: in a quote, the next line's `> ` follows it.
    let named = before[fence + 3..].split('\n').next().unwrap_or_default();
    if named
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"_+-.#".contains(&byte))
    {
        named
    } else {
        ""
    }
}

/// Each of `emoji` (custom emoji, by their `:name:`) in `body`'s text, out
/// of code, in a run of its own that its picture fills; nothing but emoji
/// shows large, as Discord's client does.
pub fn with_emoji(body: &mut Body, emoji: &[backcord_core::chat::CustomEmoji]) {
    if emoji.is_empty() {
        return;
    }
    for part in &mut body.parts {
        if part.shape == Shape::Code {
            continue;
        }
        for each in each_runs(part) {
            let mut runs = Vec::with_capacity(each.len());
            for run in each.drain(..) {
                if run.code || run.hidden || run.raw {
                    runs.push(run);
                    continue;
                }
                let parts = split_emoji(&run.text, emoji);
                if let [InlinePart::Text(_)] = parts[..] {
                    runs.push(run);
                    continue;
                }
                for part in parts {
                    runs.push(match part {
                        InlinePart::Text(text) => Run {
                            text: text.to_owned(),
                            ..run.clone()
                        },
                        InlinePart::Emoji(found) => Run {
                            text: EMOJI_MARK.to_string(),
                            emoji: Some((found.picture.clone(), found.text.clone())),
                            ..run.clone()
                        },
                    });
                }
            }
            *each = runs;
        }
    }
    body.jumbo = is_jumbo(body);
}

/// `markdown` laid out for one line ([`crate::ctx::Ctx::body_line`]): a
/// topic over its messages, a voice channel's status. Its line breaks are
/// spaces, and its custom emoji are pictures.
pub fn one_line(
    markdown: &str,
    mentions: &[Mentioned],
    emoji: &[backcord_core::chat::CustomEmoji],
    link_color: u32,
    item: &str,
) -> Body {
    let words = markdown.split_whitespace().collect::<Vec<_>>().join(" ");
    // The mentions' places are in the text as written; on one line they
    // move, so they're found again by their text.
    let mentions: Vec<_> = mentions
        .iter()
        .map(|mention| Mentioned {
            at: words
                .match_indices(&mention.text)
                .map(|(at, _)| at)
                .collect(),
            ..mention.clone()
        })
        .collect();
    let mut body = parse_among(&words, &mentions, emoji, link_color, item, |_| true);
    with_emoji(&mut body, emoji);
    for run in body.parts.iter_mut().flat_map(|part| &mut part.runs) {
        if run.text.contains('\n') {
            run.text = run.text.replace('\n', " ");
        }
    }
    body
}

/// Reveal Links: after each masked link, whose text isn't its address,
/// the site it really goes to, in the colour of a comment.
pub fn reveal_links(body: &mut Body) {
    for part in &mut body.parts {
        for each in each_runs(part) {
            let mut runs = Vec::with_capacity(each.len());
            let mut index = 0;
            while index < each.len() {
                let link = each[index].link.clone();
                let mut end = index;
                while end + 1 < each.len() && each[end + 1].link == link {
                    end += 1;
                }
                let group = &each[index..=end];
                runs.extend_from_slice(group);
                if let Some(site) = link.as_deref().and_then(|url| masked_site(group, url)) {
                    runs.push(Run {
                        text: format!(" ({site})"),
                        link: None,
                        bold: false,
                        italic: false,
                        underline: false,
                        color: None,
                        emoji: None,
                        tint: Some(crate::highlight::Tint::Comment),
                        ..group[end - index].clone()
                    });
                }
                index = end + 1;
            }
            *each = runs;
        }
    }
}

/// The site of `url` when the text of its runs doesn't show it: a masked
/// link's.
fn masked_site(runs: &[Run], url: &str) -> Option<String> {
    let url = links::masked(url).unwrap_or(url);
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let site = rest.split(['/', '?', '#']).next()?.to_lowercase();
    let site = site.rsplit('@').next()?.to_owned();
    let shown: String = runs.iter().map(|run| run.text.as_str()).collect();
    let shown = shown.trim().to_lowercase();
    let shown = shown
        .strip_prefix("https://")
        .or_else(|| shown.strip_prefix("http://"))
        .unwrap_or(&shown);
    let shown_site = shown.split(['/', '?', '#']).next().unwrap_or_default();
    (!site.is_empty() && shown_site != site).then_some(site)
}

/// Each emoji in `body`'s text, out of code, links and spoilers, linked to
/// its card: a custom one of `custom` ([`with_emoji`] put in runs of their
/// own), and each Unicode one the client `drawn` in a run of its own. A
/// shortcode sent unexpanded, such as `:sob:`, shows as its emoji, as
/// Discord's client draws one.
pub fn link_emoji(
    body: &mut Body,
    custom: &[backcord_core::chat::CustomEmoji],
    drawn: impl Fn(&str) -> bool,
) {
    for part in &mut body.parts {
        if part.shape == Shape::Code {
            continue;
        }
        for each in each_runs(part) {
            let mut runs = Vec::with_capacity(each.len());
            for mut run in each.drain(..) {
                if let Some((_, name)) = &run.emoji
                    && run.link.is_none()
                {
                    run.link = custom
                        .iter()
                        .find(|emoji| &emoji.text == name)
                        .map(|emoji| backcord_core::emoji::card::custom_link(&emoji.id));
                }
                if run.code || run.hidden || run.raw || run.link.is_some() || run.emoji.is_some() {
                    runs.push(run);
                    continue;
                }
                let mut plain = String::new();
                let mut rest = run.text.as_str();
                while let Some(next) = rest.chars().next() {
                    let found = if could_be_emoji(next) {
                        Some(emoji_at(rest))
                            .filter(|&length| length > 0)
                            .map(|length| (length, &rest[..length]))
                    } else if next == ':' {
                        shortcode_at(rest)
                    } else {
                        None
                    };
                    if let Some((length, emoji)) = found.filter(|(_, emoji)| drawn(emoji)) {
                        if !plain.is_empty() {
                            runs.push(Run {
                                text: std::mem::take(&mut plain),
                                ..run.clone()
                            });
                        }
                        runs.push(Run {
                            text: emoji.to_owned(),
                            link: Some(backcord_core::emoji::card::unicode_link(emoji)),
                            ..run.clone()
                        });
                        rest = &rest[length..];
                        continue;
                    }
                    plain.push(next);
                    rest = &rest[next.len_utf8()..];
                }
                if !plain.is_empty() {
                    runs.push(Run { text: plain, ..run });
                }
            }
            *each = runs;
        }
    }
    body.jumbo = is_jumbo(body);
}

/// Whether an emoji could start at `character`: emoji are beyond ASCII,
/// but the digits 0 to 9, `#` and `*` begin keycaps.
fn could_be_emoji(character: char) -> bool {
    !character.is_ascii() || character.is_ascii_digit() || "#*".contains(character)
}

/// The length of the longest emoji `text` starts with, or 0.
fn emoji_at(text: &str) -> usize {
    text.char_indices()
        .map(|(index, character)| index + character.len_utf8())
        .take(12)
        .filter(|&end| emojis::get(&text[..end]).is_some())
        .last()
        .unwrap_or(0)
}

/// The emoji `text` names at its start between colons, such as `:sob:`,
/// and how many bytes that name takes.
fn shortcode_at(text: &str) -> Option<(usize, &'static str)> {
    let rest = text.strip_prefix(':')?;
    let end = rest.find(':')?;
    let name = &rest[..end];
    let shaped = !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "_-+".contains(character));
    if !shaped {
        return None;
    }
    // Discord's own names first, such as `slight_frown`, then GitHub's.
    backcord_core::emoji::discord_key(name, &std::collections::HashMap::new())
        .and_then(|(key, _)| emojis::get(&key))
        .or_else(|| emojis::get_by_shortcode(name))
        .map(|emoji| (end + 2, emoji.as_str()))
}

/// Plain text with each emoji named between colons, such as
/// `:slight_frown:`, as the emoji, as Discord's client shows an embed's
/// author, title and footer. Borrowed when there's none.
pub fn shortcodes(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains(':') {
        return text.into();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut changed = false;
    while let Some(at) = rest.find(':') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        match shortcode_at(rest) {
            Some((taken, emoji)) => {
                out.push_str(emoji);
                rest = &rest[taken..];
                changed = true;
            }
            None => {
                out.push(':');
                rest = &rest[1..];
            }
        }
    }
    if !changed {
        return text.into();
    }
    out.push_str(rest);
    out.into()
}

/// Text without Markdown, as typed, its web addresses linked.
pub fn plain(text: &str) -> Body {
    let run = |text: &str, link: Option<String>| Run {
        text: text.to_owned(),
        link,
        ..Run::default()
    };
    let mut runs = Vec::new();
    // Where the text not yet in a run starts.
    let mut from = 0;
    let mut at = 0;
    while let Some(found) = text[at..].find("http") {
        at += found;
        let length = links::address_at(&text[at..]).unwrap_or(0);
        let address = &text[at..at + length];
        if !links::openable(address) {
            at += "http".len();
            continue;
        }
        if from < at {
            runs.push(run(&text[from..at], None));
        }
        runs.push(run(address, Some(address.to_owned())));
        at += length;
        from = at;
    }
    if from < text.len() {
        runs.push(run(&text[from..], None));
    }
    runs.iter_mut().for_each(plain_breaks);
    Body {
        jumbo: false,
        parts: vec![Part {
            shape: Shape::Text,
            quoted: false,
            quote_start: false,
            quote_end: false,
            margin: 0.0,
            padding: 0.0,
            runs,
            table: None,
            regex: false,
        }],
    }
}

/// A notice as Discord's client words it: its author's name in bold in
/// their colour (`text`, the theme's, without one), opening their card;
/// what it tells of, a pin's with links to the message and to the pinned
/// messages. When goes after it as it's drawn ([`crate::ctx::Ctx::marked_view`]),
/// but for one without a time, whose own words show in `muted`.
pub fn notice(message: &ChatMessage, notice: &Notice, text: u32, muted: u32) -> Body {
    use crate::links::{AUTHOR_LINK, JUMP_LINK, PINS_LINK};
    let strong = |words: &str, rgb: u32, link: Option<String>| Run {
        text: words.to_owned(),
        bold: true,
        color: Some(rgb & 0xff_ffff),
        link,
        ..Run::default()
    };
    let said = |words: &str| Run {
        text: words.to_owned(),
        ..Run::default()
    };
    let tr = |words: &str| backcord_iced_kit::i18n::t(words);
    let sender = backcord_core::discord::sender_user(&message.sender).unwrap_or(&message.sender);
    let profile = (!sender.is_empty()).then(|| format!("{AUTHOR_LINK}{sender}"));
    let author = strong(&message.author, message.color.unwrap_or(text), profile);
    let mut runs = match &notice.kind {
        // Who a notice names goes where its words put them: the person it
        // names after its author's name, opening their card, or else its
        // author.
        kind if notice.text.contains("{}") => {
            let words = tr(&notice.text);
            let (before, after) = words.split_once("{}").unwrap_or((&words, ""));
            match kind {
                NoticeKind::Added { user, name }
                | NoticeKind::Removed { user, name }
                | NoticeKind::Report { user, name } => vec![
                    author,
                    said(&format!(" {before}")),
                    strong(name, text, Some(format!("{AUTHOR_LINK}{user}"))),
                    said(after),
                ],
                _ => vec![said(before), author, said(after)],
            }
        }
        // The server's own notices have no author.
        kind if kind.authorless() => vec![said(&tr(&notice.text))],
        NoticeKind::Pinned(item) => {
            // Where its links go, as no text has these characters.
            const MESSAGE: char = '\u{e000}';
            const PINS: char = '\u{e001}';
            let words = backcord_iced_kit::i18n::t(format!(
                " pinned {} to this channel. See all {}.",
                MESSAGE, PINS
            ));
            let mut runs = vec![author];
            for piece in words.split_inclusive([MESSAGE, PINS]) {
                runs.push(said(piece.trim_end_matches([MESSAGE, PINS])));
                if piece.ends_with(MESSAGE) {
                    runs.push(strong(
                        backcord_iced_kit::i18n::tr("a message"),
                        text,
                        item.as_ref().map(|item| format!("{JUMP_LINK}{item}")),
                    ));
                } else if piece.ends_with(PINS) {
                    runs.push(strong(
                        backcord_iced_kit::i18n::tr("pinned messages"),
                        text,
                        Some(PINS_LINK.to_owned()),
                    ));
                }
            }
            runs
        }
        // The card under it says how it went, and the question leads to
        // the poll, as View Poll does.
        NoticeKind::PollClosed(closed) => {
            const QUESTION: char = '\u{e000}';
            let words = tr(&format!("'s poll {QUESTION} has closed."));
            let (before, after) = words.split_once(QUESTION).unwrap_or((&words, ""));
            let poll = closed
                .poll
                .as_ref()
                .map(|item| format!("{JUMP_LINK}{item}"));
            vec![
                author,
                said(before),
                strong(&closed.question, text, poll),
                said(after),
            ]
        }
        // A possessive follows the name without a space.
        _ if notice.text.starts_with('\'') => vec![author, said(&tr(&notice.text))],
        _ => vec![author, said(&format!(" {}", tr(&notice.text)))],
    };
    runs.retain(|run| !run.text.is_empty());
    // When it was sent goes after it as it's drawn, as an author line says
    // it; the core's own words stand here for one without a time.
    if message.timestamp == 0 {
        runs.push(Run {
            text: format!("  {}", message.time),
            color: Some(muted),
            ..Run::default()
        });
    }
    Body {
        jumbo: false,
        parts: vec![Part {
            shape: Shape::Text,
            quoted: false,
            quote_start: false,
            quote_end: false,
            margin: 0.0,
            padding: 0.0,
            runs,
            table: None,
            regex: false,
        }],
    }
}

/// The space above block `index` and inside its quote's bar, as Discord's
/// client spaces them: a heading has 16 px above (less as the first), 8 px
/// below; code 6 px above; a quote 4 px around its bar.
fn spacing(blocks: &[Block], index: usize) -> (f32, f32) {
    const QUOTE: f32 = 4.0;
    let block = &blocks[index];
    let before = index.checked_sub(1).map(|index| &blocks[index]);
    let starts_quote = block.quoted && !before.is_some_and(|before| before.quoted);
    let first = before.is_none() || starts_quote;
    let top = match block.kind {
        Kind::Heading(3) if first => 4.0,
        Kind::Heading(_) if first => 8.0,
        Kind::Heading(_) => 16.0,
        Kind::Code | Kind::Table => 6.0,
        Kind::Text | Kind::Subtext => 0.0,
    };
    let below = |kind: Kind| {
        if matches!(kind, Kind::Heading(_)) {
            8.0
        } else {
            0.0
        }
    };
    match before {
        None if block.quoted => (QUOTE, top),
        None => (top, 0.0),
        Some(before) if starts_quote => (QUOTE.max(below(before.kind)), top),
        Some(before) if block.quoted => (0.0, top.max(below(before.kind))),
        Some(before) if before.quoted => (QUOTE.max(top), 0.0),
        Some(before) => (top.max(below(before.kind)), 0.0),
    }
}

/// A covered spoiler's text with a square for each emoji: they're drawn in
/// their own colours, which the cover's ink would leave showing.
fn covered_emoji(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(next) = rest.chars().next() {
        let length = if could_be_emoji(next) {
            emoji_at(rest)
        } else {
            0
        };
        if length > 0 {
            out.push('\u{25a0}');
            rest = &rest[length..];
        } else {
            out.push(next);
            rest = &rest[next.len_utf8()..];
        }
    }
    out
}

/// Whether `text` is one to thirty emoji and nothing else but spaces, which
/// Discord's client shows large.
pub fn only_emoji(text: &str) -> bool {
    let mut count = 0;
    for word in text.split_whitespace() {
        let mut rest = word;
        while !rest.is_empty() {
            // The longest emoji the rest starts with, such as a family.
            let end = emoji_at(rest);
            if end == 0 {
                return false;
            }
            rest = &rest[end..];
            count += 1;
        }
    }
    (1..=backcord_core::extras::jumbo_limit()).contains(&count)
}

/// Message Colors: after each `#rrggbb` (or `#rgb`) in `body`'s text, out of
/// code blocks and covered spoilers, a square of that colour.
pub fn swatch_colors(body: &mut Body) {
    for part in &mut body.parts {
        if part.shape == Shape::Code {
            continue;
        }
        for each in each_runs(part) {
            if !each.iter().any(|run| run.text.contains('#')) {
                continue;
            }
            let mut runs = Vec::with_capacity(each.len() + 2);
            for run in std::mem::take(each) {
                let found = if run.hidden || run.emoji.is_some() {
                    Vec::new()
                } else {
                    backcord_core::extras::colors_in(&run.text)
                };
                if found.is_empty() {
                    runs.push(run);
                    continue;
                }
                let mut at = 0;
                for (end, rgb) in found {
                    runs.push(Run {
                        text: run.text[at..end].to_owned(),
                        ..run.clone()
                    });
                    runs.push(Run {
                        text: SWATCH.to_owned(),
                        color: Some(rgb),
                        bold: false,
                        code: false,
                        link: None,
                        highlight: false,
                        tint: None,
                        ..run.clone()
                    });
                    at = end;
                }
                if at < run.text.len() {
                    runs.push(Run {
                        text: run.text[at..].to_owned(),
                        ..run
                    });
                }
            }
            *each = runs;
        }
    }
}

/// Whitelisted Emojis: each emoji not on its list shows as its `:name:`
/// in plain text.
pub fn limit_emoji(body: &mut Body) {
    let mut changed = false;
    for part in &mut body.parts {
        if part.shape == Shape::Code {
            continue;
        }
        for each in each_runs(part) {
            for run in each.iter_mut() {
                let named = if let Some((_, name)) = &run.emoji {
                    name.clone()
                } else if run
                    .link
                    .as_deref()
                    .and_then(backcord_core::emoji::card::target)
                    .is_some_and(|target| {
                        matches!(target, backcord_core::emoji::card::Target::Unicode(_))
                    })
                {
                    crate::message::emoji_shortcode(&run.text)
                } else {
                    continue;
                };
                if backcord_core::extras::emoji_allowed(&run.text, &named) {
                    continue;
                }
                run.text = named;
                run.emoji = None;
                run.link = None;
                changed = true;
            }
        }
    }
    if changed {
        body.jumbo = false;
    }
}

/// Message Colors' square, after a thin space.
pub const SWATCH: &str = "\u{2009}\u{25a0}";

/// URL Highlighter: the links whose address has one of its words are
/// highlighted, as a search's words are.
pub fn highlight_urls(body: &mut Body) {
    for part in &mut body.parts {
        for each in each_runs(part) {
            for run in each.iter_mut() {
                if run
                    .link
                    .as_deref()
                    .is_some_and(backcord_core::extras::url_highlighted)
                {
                    run.highlight = true;
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Drawn

/// How a body shows: its text's size and line height, and its ink.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub size: f32,
    pub line_height: f32,
    pub ink: Color,
}

impl Look {
    /// A part's text size, by its shape and whether the body is large emoji
    /// alone.
    fn size_of(self, shape: Shape, jumbo: bool) -> f32 {
        match shape {
            Shape::Heading(1) => self.size * 1.5,
            Shape::Heading(2) => self.size * 1.25,
            Shape::Subtext | Shape::Code => self.size * 0.875,
            Shape::Text if jumbo => self.size * 2.2,
            Shape::Heading(_) | Shape::Text | Shape::Table => self.size,
        }
    }

    /// The height of a part's lines.
    pub fn line_of(self, shape: Shape, jumbo: bool) -> f32 {
        let ratio = self.line_height / self.size;
        (self.size_of(shape, jumbo) * ratio).round()
    }
}

pub use crate::piece::FIRST_PART;

/// Runs as a piece takes them: their spans, which of those are the room at
/// inline code's sides, and the custom emoji's pictures, by their spans'
/// places.
#[derive(Default)]
struct Laid<'c> {
    spans: Vec<Span<'c, &'c str, Font>>,
    pads: Vec<usize>,
    pictures: Vec<(usize, iced::advanced::image::Handle)>,
    moving: Vec<(usize, Box<dyn crate::piece::Moving + 'c>)>,
}

impl Laid<'_> {
    fn pad(&mut self, width: f32) {
        self.pads.push(self.spans.len());
        self.spans
            .push(span(crate::piece::PAD).font(REGULAR).size(width));
    }
}

/// A heading's span: bold, its slant and inline code's face kept.
fn emboldened<'a>(span: Span<'a, &'a str, Font>) -> Span<'a, &'a str, Font> {
    let font = Font {
        weight: BOLD.weight,
        ..span.font.unwrap_or(BOLD)
    };
    span.font(font)
}

impl<'c> crate::ctx::Ctx<'c> {
    /// A run as a span: its weight and slant, code in monospace on its
    /// ground, a link or mention in its colour, a covered spoiler blank on
    /// its cover.
    pub fn run_span<'a>(self, run: &'a Run, ink: Color) -> Span<'a, &'a str, Font> {
        let theme = self.look.theme;
        let font = if run.code {
            Font {
                weight: if run.bold {
                    iced::font::Weight::Bold
                } else {
                    Font::MONOSPACE.weight
                },
                ..Font::MONOSPACE
            }
        } else {
            Font {
                style: if run.italic {
                    FontStyle::Italic
                } else {
                    FontStyle::Normal
                },
                ..if run.bold { BOLD } else { REGULAR }
            }
        };
        let mut piece = span(run.text.as_str())
            .font(font)
            .strikethrough(run.strike)
            .underline(run.underline);
        if let Some(link) = run.link.as_deref() {
            piece = piece.link(link);
        }
        if run.hidden {
            // Opaque and apart from the page on every theme, a black one's
            // too: a cover that can't be seen can't be clicked.
            let cover = crate::style::blend(
                theme.chat,
                Color {
                    a: 0.2,
                    ..theme.text
                },
            );
            return piece
                .color(cover)
                .background(cover)
                .border(crate::style::round(3));
        }
        if run.link.as_deref().is_some_and(timed) {
            // In the text's ink, on a faint pill of it, as Discord's client
            // draws a timestamp.
            return piece
                .color(ink)
                .background(Color { a: 0.1, ..ink })
                .border(crate::style::round(3))
                .padding(Padding {
                    top: -1.5,
                    bottom: -1.5,
                    left: 2.0,
                    right: 2.0,
                });
        }
        if let Some(rgb) = run.color {
            let color = crate::style::seen(theme, rgb);
            piece = piece.color(color);
            // A mention of a person, a role, a channel or everyone, on a translucent
            // pill of its colour; other coloured text (a notice's names,
            // links and time) shows in the colour alone.
            if run.link.as_deref().is_some_and(pilled) {
                piece = piece
                    .background(Color { a: 0.16, ..color })
                    .border(crate::style::round(4))
                    .padding(Padding {
                        top: -1.5,
                        bottom: -1.5,
                        left: 2.0,
                        right: 2.0,
                    });
            }
        } else if run.link.is_some() {
            piece = piece
                .color(theme.link)
                .underline(run.underline || backcord_iced_kit::access::underline_links());
        } else {
            piece = piece.color(ink);
        }
        if let Some(tint) = run.tint {
            piece = piece.color(tint.color(theme));
        }
        if run.code {
            // A faint ground of the text's own ink, as Discord's client
            // draws inline code: seen on any ground, an embed's included,
            // where the panel's colour vanished. Its edge and its room are
            // [`Self::laid_runs`]'s.
            piece = piece
                .background(Color {
                    a: 0.03,
                    ..theme.text
                })
                .border(crate::style::round(3))
                .padding(Padding::from([0, 2]));
        }
        if run.highlight {
            piece = piece
                .background(theme.search_highlight)
                .border(crate::style::round(2));
        }
        piece
    }

    /// `runs` as a piece's spans, in text of `size` on lines of
    /// `line_height` with custom emoji `side` across (`sizes`). Inline code
    /// (`boxed`; a block's has the block's) is smaller, in a box with a
    /// thin edge a shade lighter than its ground, whose room at the sides
    /// moves the text by it.
    fn laid_runs(
        self,
        runs: impl Iterator<Item = &'c Run>,
        ink: Color,
        sizes: (f32, f32, f32),
        boxed: bool,
    ) -> Laid<'c> {
        let (size, line_height, side) = sizes;
        let room = size * CODE_PAD;
        let upright = (size * CODE_TALL - line_height) / 2.0;
        let edge = Color {
            a: 0.1,
            ..self.look.theme.text
        };
        let mut laid = Laid::default();
        let mut runs = runs.peekable();
        let mut inside = false;
        let in_box = |run: &Run| boxed && run.code && run.emoji.is_none();
        while let Some(run) = runs.next() {
            let mut shown = self.run_span(run, ink);
            if let Some((url, _)) = &run.emoji {
                let index = laid.spans.len();
                let playing = self.playing_emoji(url, side as u32, &self.pictures.players);
                if let Some(playing) = playing {
                    laid.moving.push((index, Box::new(playing)));
                } else if let Some(picture) = self.sharp_picture(url, side as u32, false) {
                    laid.pictures.push((index, picture));
                }
                shown = shown.size(side);
            }
            if !in_box(run) {
                laid.spans.push(shown);
                inside = false;
                continue;
            }
            // Code in several runs, a search's words marked in it, is in
            // one box.
            let starts = !inside;
            inside = runs.peek().is_some_and(|next| in_box(next));
            if starts {
                laid.pad(room);
            }
            shown = shown.size(size * CODE_SCALE).padding(Padding {
                top: upright,
                bottom: upright,
                left: if starts { room } else { 0.0 },
                right: if inside { 0.0 } else { room },
            });
            if starts && !inside && !run.highlight {
                shown = shown.border(crate::style::edge(edge, 4.0));
            }
            laid.spans.push(shown);
            if !inside {
                laid.pad(room);
            }
        }
        laid
    }

    /// A body's parts, one under another: headings and subtext at their
    /// sizes, code in its box, quoted parts behind a bar. Each part is a
    /// piece of the timeline's selection in `row`, from `first`
    /// ([`FIRST_PART`] for a message's own text).
    pub fn body_view(
        self,
        body: &'c Body,
        row: usize,
        first: crate::piece::PartNo,
        look: Look,
    ) -> Element<'c, Message> {
        let item = self.lanes.row_look(row).map(|look| look.item.clone());
        self.body_view_of(body, row, first, look, item)
    }

    /// [`Self::body_view`] of a message's own text, with `mark` ("(edited)",
    /// or a notice's time) grey after its last word where that is a line of
    /// text ([`Body::ends_inline`]), and its time in full over it under the
    /// pointer. It's no part of the text: copies leave it out.
    pub fn marked_view(
        self,
        body: &'c Body,
        row: usize,
        look: Look,
        mark: Option<After<'c>>,
    ) -> Element<'c, Message> {
        let item = self.lanes.row_look(row).map(|look| look.item.clone());
        let extra = Extra {
            mark,
            leads: None,
            folds: self.layout.prefs.fold_blocks.unwrap_or(false),
        };
        self.parts_view(body, row, FIRST_PART, look, item, extra)
    }

    /// [`Self::body_view`] of an embed's title, all of which leads to
    /// `link` and is underlined under the pointer.
    pub fn title_view(
        self,
        body: &'c Body,
        row: usize,
        first: crate::piece::PartNo,
        look: Look,
        link: String,
    ) -> Element<'c, Message> {
        let item = self.lanes.row_look(row).map(|look| look.item.clone());
        let extra = Extra {
            leads: Some(link),
            ..Extra::default()
        };
        self.parts_view(body, row, first, look, item, extra)
    }

    /// [`Self::body_view`] for text in no timeline, whose selection names
    /// `item`: a profile's bio, by its person. Without one it selects
    /// nothing.
    pub fn body_view_of(
        self,
        body: &'c Body,
        row: usize,
        first: crate::piece::PartNo,
        look: Look,
        item: Option<std::sync::Arc<str>>,
    ) -> Element<'c, Message> {
        self.parts_view(body, row, first, look, item, Extra::default())
    }

    fn parts_view(
        self,
        body: &'c Body,
        row: usize,
        first: crate::piece::PartNo,
        look: Look,
        item: Option<std::sync::Arc<str>>,
        Extra { mark, leads, folds }: Extra<'c>,
    ) -> Element<'c, Message> {
        let theme = self.look.theme;
        let mark = mark.filter(|_| body.ends_inline());
        let lined = leads.is_some() && backcord_iced_kit::access::underline_links();
        let mut parts = column![].width(Length::Fill);
        let folds = item.clone().filter(|_| folds);
        // The quote being laid, while quotes fold: its first part, its
        // parts and their lines' heights.
        let mut quote: Option<(usize, iced::widget::Column<'c, Message>, Vec<f32>)> = None;
        // Animated custom emoji play wherever a body shows, as in Discord:
        // a message's text in the timeline or the thread beside it, a
        // profile's bio, the topic, a search's results, a found card.
        for (index, part) in body.parts.iter().enumerate() {
            let number = first.saturating_add(
                crate::piece::PartNo::try_from(index).unwrap_or(crate::piece::PartNo::MAX),
            );
            let size = look.size_of(part.shape, body.jumbo);
            let line_height = look.line_of(part.shape, body.jumbo);
            let ink = match part.shape {
                Shape::Heading(_) | Shape::Code => theme.text,
                Shape::Subtext => theme.secondary,
                Shape::Table | Shape::Text => look.ink,
            };
            let shown: Element<'c, Message> = if let Some(table) = &part.table {
                self.table_view(table, size, line_height, ink)
            } else {
                let side = (size * EMOJI_SCALE).round();
                let block = part.shape == Shape::Code;
                let sizes = (size, line_height, side);
                let Laid {
                    mut spans,
                    pads,
                    pictures,
                    moving,
                } = self.laid_runs(part.runs.iter(), ink, sizes, !block);
                if matches!(part.shape, Shape::Heading(_)) {
                    spans = spans.into_iter().map(emboldened).collect();
                } else if block {
                    // A block's code has no pads: a span for each run.
                    let runs = spans.into_iter().zip(&part.runs);
                    spans = runs
                        .map(|(span, run)| {
                            let ground = run.ground.map_or(Color::TRANSPARENT, crate::style::hex);
                            span.background(ground)
                        })
                        .collect();
                }
                // Text's own spans keep their places, which pictures go by.
                let mark = mark.filter(|_| index + 1 == body.parts.len());
                if let Some(mark) = mark {
                    spans.push(span(" ").size(mark.size));
                    spans.push(span(mark.words).size(mark.size).color(theme.muted));
                }
                if lined {
                    spans = spans.into_iter().map(|span| span.underline(true)).collect();
                }
                let marked = spans.len().saturating_sub(1);
                let mut piece = Piece::new(spans, row, number, Message::Link, Message::Select)
                    .unlined(backcord_core::emoji::card::LINK)
                    .item(item.clone())
                    .pads(pads)
                    .pictures(pictures)
                    .moving(moving)
                    .size(size, line_height)
                    .color(ink)
                    .fill()
                    // Text in no timeline's row (a found card's) selects
                    // nothing: a press on it is the card's.
                    .starts(row != usize::MAX)
                    .selection(
                        self.lanes.selected(row, number),
                        self.lanes.timeline.selecting,
                        theme.selection,
                    )
                    .spot(self.link_spot)
                    .titles(link_title, theme.tooltip, theme.text)
                    .link_menu(|link| Message::Timeline(crate::timeline::Event::RowLink(link)));
                if let Some(mark) = mark.filter(|mark| mark.at != 0) {
                    piece = piece.dated(marked, mark.at, full_time);
                }
                if let Some(link) = &leads {
                    piece = piece.leads(link.clone());
                }
                let shown: Element<'c, Message> = if part.shape == Shape::Code {
                    let (ground, line) = (
                        crate::look_extras::glass_card(theme, theme.panel),
                        theme.line,
                    );
                    // One in a quote folds with it.
                    let code: Element<'c, Message> = match &folds {
                        Some(item) if !part.quoted => {
                            let lines = BLOCK_LINES as f32 * line_height;
                            let most = lines + BLOCK_SPARE * line_height + 1.0;
                            let (whole, more) = self.block_more(item, index);
                            Fold::new(piece, more, !whole, (most, lines, BLOCK_GAP))
                                .smooth()
                                .into()
                        }
                        _ => piece.into(),
                    };
                    let block = container(code)
                        .padding(size / 2.0)
                        .width(Length::Fill)
                        .style(move |_| container::Style {
                            background: Some(ground.into()),
                            border: crate::style::edge(line, 4.0),
                            ..container::Style::default()
                        });
                    // Copy, at its top right while the pointer is on it.
                    // A tick for a moment once it's copied.
                    let code = part.plain();
                    let copied = self.lanes.timeline.copied_code.as_deref() == Some(code.as_str());
                    let copy = self
                        .look
                        .icon_button(
                            if copied {
                                crate::pictures::Icon::Check
                            } else {
                                crate::pictures::Icon::Copy
                            },
                            if copied {
                                backcord_iced_kit::i18n::tr("Copied")
                            } else {
                                backcord_iced_kit::i18n::tr("Copy")
                            },
                            Message::Timeline(crate::timeline::Event::CopyCode(code)),
                        )
                        .size(24.0, 16);
                    let block = iced::widget::hover(
                        block,
                        container(copy)
                            .width(Length::Fill)
                            .align_x(iced::Alignment::End)
                            .padding(4),
                    );
                    // Regex Tester's field, under a regex block.
                    match part
                        .regex
                        .then(|| crate::regex_tester::under(theme, part.plain()))
                        .flatten()
                    {
                        Some(tester) => column![block, tester].spacing(4).into(),
                        None => block,
                    }
                } else {
                    piece.into()
                };
                shown
            };
            let shown = container(shown).padding(Padding {
                top: part.padding,
                left: if part.quoted {
                    QUOTE_BAR + QUOTE_INSET
                } else {
                    0.0
                },
                ..Padding::ZERO
            });
            let shown: Element<'c, Message> = if part.quoted {
                // Discord's grey bar: the text's ink, faint, so it shows on
                // a message's ground and an embed's alike.
                let spine = Color {
                    a: 0.3,
                    ..theme.text
                };
                let radius = Radius {
                    top_left: if part.quote_start { 2.0 } else { 0.0 },
                    top_right: if part.quote_start { 2.0 } else { 0.0 },
                    bottom_left: if part.quote_end { 2.0 } else { 0.0 },
                    bottom_right: if part.quote_end { 2.0 } else { 0.0 },
                };
                // Laid over the quoted text, which gives the stack its
                // height: in a row as tall as its content a bar of Fill
                // height had none, and never showed.
                let bar = container(Space::new().width(QUOTE_BAR).height(Length::Fill))
                    .style(move |_| crate::style::rounded(spine, radius));
                iced::widget::stack![shown.width(Length::Fill), bar].into()
            } else {
                shown.into()
            };
            let shown = container(shown).padding(Padding {
                top: part.margin,
                ..Padding::ZERO
            });
            let Some(item) = folds.as_ref().filter(|_| part.quoted) else {
                parts = parts.push(shown);
                continue;
            };
            let (start, quoted, mut heights) =
                quote
                    .take()
                    .unwrap_or((index, column![].width(Length::Fill), Vec::new()));
            let quoted = quoted.push(shown);
            heights.push(line_height);
            if !part.quote_end && index + 1 < body.parts.len() {
                quote = Some((start, quoted, heights));
                continue;
            }
            let (whole, more) = self.block_more(item, start);
            // Folded, the text's end is cut off, and the mark with it.
            let mark = mark.filter(|_| !whole && index + 1 == body.parts.len());
            let mark = mark.map(|mark| {
                iced::widget::text(mark.words)
                    .size(mark.size)
                    .color(theme.muted)
                    .into()
            });
            let more = row![more]
                .extend(mark)
                .spacing(6)
                .align_y(iced::Alignment::Center);
            let more = container(more).padding(Padding {
                left: QUOTE_BAR + QUOTE_INSET,
                ..Padding::ZERO
            });
            let line = look.line_of(Shape::Text, body.jumbo);
            parts = parts.push(
                Fold::new(quoted, more, !whole, (0.0, 0.0, BLOCK_GAP))
                    .lines(BLOCK_LINES, heights)
                    .spare(BLOCK_SPARE * line)
                    .smooth(),
            );
        }
        parts.into()
    }

    /// Whether the code block or quote starting at part `part` of `item`'s
    /// text was unfolded, and its Show more or Show less.
    fn block_more(self, item: &std::sync::Arc<str>, part: usize) -> (bool, Element<'c, Message>) {
        let key = crate::message::block_key(item, part);
        let whole = self.lanes.timeline.revealed.contains(&key);
        let pressed = crate::timeline::Event::UnfoldBlock(item.clone(), part);
        (whole, crate::message::show_more(self, whole, pressed))
    }

    /// A table: its head bold on the code's ground, every other row on a
    /// fainter one, each cell aligned as its column says, the columns
    /// sharing the width by their widest cells, inside a thin edge. Its
    /// cells' links and spoilers work; its text isn't selected (Copy Text
    /// copies it as typed).
    fn table_view(
        self,
        table: &'c Table,
        size: f32,
        line_height: f32,
        ink: Color,
    ) -> Element<'c, Message> {
        let theme = self.look.theme;
        let side = (size * EMOJI_SCALE).round();
        let mut rows = column![].width(Length::Fill);
        for (index, cells) in table.rows.iter().enumerate() {
            let mut line = row![].width(Length::Fill);
            for (column, runs) in cells.iter().enumerate() {
                let Laid {
                    mut spans,
                    pads,
                    pictures,
                    moving,
                } = self.laid_runs(runs.iter(), ink, (size, line_height, side), true);
                if index == 0 {
                    spans = spans.into_iter().map(emboldened).collect();
                }
                let piece = Piece::new(spans, usize::MAX, 0, Message::Link, Message::Select)
                    .unlined(backcord_core::emoji::card::LINK)
                    .pads(pads)
                    .pictures(pictures)
                    .moving(moving)
                    .size(size, line_height)
                    .color(ink)
                    .starts(false)
                    .spot(self.link_spot)
                    .titles(link_title, theme.tooltip, theme.text)
                    .link_menu(|link| Message::Timeline(crate::timeline::Event::RowLink(link)));
                let align = match table.aligns.get(column) {
                    Some(blocks::Align::Center) => iced::alignment::Horizontal::Center,
                    Some(blocks::Align::Right) => iced::alignment::Horizontal::Right,
                    _ => iced::alignment::Horizontal::Left,
                };
                line = line.push(
                    container(piece)
                        .padding([TABLE_PAD.0, TABLE_PAD.1])
                        .width(Length::FillPortion(
                            table.weights.get(column).copied().unwrap_or(1),
                        ))
                        .align_x(align),
                );
            }
            let ground = match index {
                0 => Some(theme.panel),
                _ if index % 2 == 0 => Some(Color {
                    a: 0.5,
                    ..theme.panel
                }),
                _ => None,
            };
            rows =
                rows.push(
                    container(line)
                        .width(Length::Fill)
                        .style(move |_| container::Style {
                            background: ground.map(Into::into),
                            ..container::Style::default()
                        }),
                );
        }
        // As wide as its columns' characters ask, up to the message's width.
        let wide: f32 = table
            .weights
            .iter()
            .map(|weight| f32::from(*weight) * size * 0.6 + TABLE_PAD.1 * 2.0)
            .sum();
        let edge = theme.line;
        container(rows)
            .max_width(wide)
            .clip(true)
            .style(move |_| container::Style {
                border: crate::style::edge(edge, 4.0),
                ..container::Style::default()
            })
            .into()
    }

    /// A body made by [`one_line`], on one line that ends in "…" where its
    /// room does: its styles and links, and its custom emoji's pictures,
    /// `emoji_side` big, moving while pictures play.
    pub fn body_line(self, body: &'c Body, look: Look, emoji_side: u32) -> Element<'c, Message> {
        let runs = body.parts.iter().flat_map(|part| &part.runs);
        let sizes = (look.size, look.line_height, emoji_side as f32);
        let Laid {
            spans,
            pads,
            pictures,
            moving,
        } = self.laid_runs(runs, look.ink, sizes, true);
        Piece::new(spans, usize::MAX, 0, Message::Link, Message::Select)
            .unlined(backcord_core::emoji::card::LINK)
            .pads(pads)
            .pictures(pictures)
            .moving(moving)
            .size(look.size, look.line_height)
            .color(look.ink)
            .starts(false)
            .elided()
            .into()
    }

    /// Single-line plain text with inline custom emoji pictures (animating
    /// when `plays` is true), falling back cleanly to `:name:` until each
    /// emoji's picture arrives; prefixed by `prefix` spans if any, and cut
    /// with "…" where its room ends.
    pub fn inline_emoji_line(
        self,
        prefix: &[&'c str],
        text: &'c str,
        emoji: &'c [backcord_core::chat::CustomEmoji],
        look: Look,
        emoji_side: u32,
        plays: bool,
    ) -> Element<'c, Message> {
        let mut spans: Vec<Span<'c, &'c str, Font>> = Vec::new();
        let mut pictures = Vec::new();
        let mut moving: Vec<(usize, Box<dyn crate::piece::Moving + 'c>)> = Vec::new();
        for &part in prefix {
            if !part.is_empty() {
                spans.push(span(part).color(look.ink));
            }
        }
        for part in split_emoji(text, emoji) {
            match part {
                InlinePart::Text(text) => spans.push(span(text).color(look.ink)),
                InlinePart::Emoji(custom) => {
                    let index = spans.len();
                    let playing = plays
                        .then(|| {
                            self.playing_emoji(&custom.picture, emoji_side, &self.pictures.players)
                        })
                        .flatten();
                    if let Some(playing) = playing {
                        moving.push((index, Box::new(playing)));
                        spans.push(span(EMOJI_MARK_STR).size(emoji_side as f32).color(look.ink));
                    } else if let Some(picture) =
                        self.sharp_picture(&custom.picture, emoji_side, false)
                    {
                        pictures.push((index, picture));
                        spans.push(span(EMOJI_MARK_STR).size(emoji_side as f32).color(look.ink));
                    } else {
                        spans.push(span(custom.text.as_str()).color(look.ink));
                    }
                }
            }
        }
        if spans.is_empty() {
            spans.push(span("").color(look.ink));
        }
        Piece::new(spans, usize::MAX, 0, Message::Link, Message::Select)
            .pictures(pictures)
            .moving(moving)
            .size(look.size, look.line_height)
            .color(look.ink)
            .starts(false)
            .elided()
            .into()
    }
}

/// The room inside a table's cell, above and below, and at either side.
pub const TABLE_PAD: (f32, f32) = (4.0, 8.0);

/// A quote's bar, and the room its text keeps from it.
const QUOTE_BAR: f32 = 4.0;
const QUOTE_INSET: f32 = 12.0;

#[cfg(test)]
mod tests {
    use backcord_core::mention;

    use super::*;

    /// A fence in a quote names its language as one out of a quote does,
    /// though the quote's `> ` follows the fence's line.
    #[test]
    fn a_quoted_fence_names_its_language() {
        for markdown in ["```regex\na+b\n```", "> ```regex\n> a+b\n> ```"] {
            let body = parse(markdown, &[], 0x00a8fc, "m", |_| false);
            let code = body
                .parts
                .iter()
                .find(|part| part.shape == Shape::Code)
                .expect("the code block");
            assert!(code.regex, "{markdown:?} is a regex block");
        }
        assert_eq!(fence_language("> ```rust\n> fn", 12), "rust");
        assert_eq!(fence_language("```\nfn", 4), "");
    }

    fn runs(markdown: &str) -> Vec<Run> {
        parse(markdown, &[], 0x00a8fc, "m", |_| false)
            .parts
            .remove(0)
            .runs
    }

    /// A bio's "- " was drawn as a list's bullet; Discord shows it, and a
    /// heading's or subtext's marker, as typed there.
    #[test]
    fn a_bio_has_no_lists_or_headings() {
        let typed = "# a\n-# b\n- https://example.com\n  - d\n1. e";
        let body = parse_bio(&format!("{typed}\n> *f*\n`g`"), &[], &[], 0);
        let shown: Vec<_> = body.parts.iter().map(Part::plain).collect();
        assert_eq!(shown, [typed, "f", "g"]);
        assert!(body.parts[1].quoted && body.parts[1].runs[0].italic);
        assert!(body.parts[2].runs[0].code);
        let link = body.parts[0]
            .runs
            .iter()
            .find_map(|run| run.link.as_deref());
        assert_eq!(link, Some("https://example.com"));
        // A message's stay.
        let body = parse("- a", &[], 0, "m", |_| true);
        assert_eq!(body.plain(), "\u{2022} a");
    }

    /// A name of underscores, as many servers' blank emoji have, or between
    /// two, was read as underlined or in italics, and showed as text.
    #[test]
    fn an_emojis_underscores_are_no_markdown() {
        let emoji = [":__:", ":_sad_:"].map(|text| backcord_core::chat::CustomEmoji {
            text: text.into(),
            id: "42".into(),
            animated: false,
            usable: true,
            picture: "https://example.com/42.png".into(),
        });
        let mut body = parse_among(":__::__: :_sad_: _yes_", &[], &emoji, 0, "m", |_| false);
        with_emoji(&mut body, &emoji);
        let places = body.parts[0].stand_ins();
        let names: Vec<&str> = places.into_iter().map(|(_, name)| name).collect();
        assert_eq!(names, [":__:", ":__:", ":_sad_:"]);
        let last = body.parts[0].runs.last().expect("a run");
        assert!(last.italic && last.text == "yes", "{last:?}");
    }

    #[test]
    fn one_line_keeps_its_styles_and_shows_its_emoji_as_pictures() {
        let emoji = vec![backcord_core::chat::CustomEmoji {
            text: ":pog:".into(),
            id: "42".into(),
            animated: true,
            usable: true,
            picture: "pog.gif".into(),
        }];
        let body = one_line("**Movie**\nnight :pog:", &[], &emoji, 0x00a8fc, "topic");
        let runs: Vec<_> = body.parts.iter().flat_map(|part| &part.runs).collect();
        assert!(runs[0].bold && runs[0].text == "Movie");
        assert_eq!(runs[1].text, " night ");
        assert_eq!(
            runs[2].emoji,
            Some(("pog.gif".to_owned(), ":pog:".to_owned()))
        );
    }

    #[test]
    fn masked_links_show_their_site() {
        let run = |text: &str| Run {
            text: text.to_owned(),
            ..Run::default()
        };
        assert_eq!(
            super::masked_site(&[run("Steam gift")], "https://steamcomrnunity.ru/x"),
            Some("steamcomrnunity.ru".to_owned())
        );
        assert_eq!(
            super::masked_site(&[run("https://example.com/a")], "https://example.com/a"),
            None
        );
        assert_eq!(
            super::masked_site(&[run("example.com")], "https://example.com/"),
            None
        );
    }

    #[test]
    fn emoji_link_to_their_cards_out_of_code_and_links() {
        let custom = vec![backcord_core::chat::CustomEmoji {
            text: ":pog:".into(),
            id: "42".into(),
            animated: false,
            usable: true,
            picture: "https://cdn.discordapp.com/emojis/42.png".into(),
        }];
        let mut body = parse(
            "so 😭 :sob: `😭` [😭](https://example.com) :pog: :nope:",
            &[],
            0x00a8fc,
            "m",
            |_| false,
        );
        with_emoji(&mut body, &custom);
        link_emoji(&mut body, &custom, |_| true);
        let runs = &body.parts[0].runs;
        let linked: Vec<(&str, &str)> = runs
            .iter()
            .filter_map(|run| Some((run.text.as_str(), run.link.as_deref()?)))
            .collect();
        assert_eq!(
            linked,
            [
                ("😭", "backcord:emoji/1f62d"),
                // A shortcode sent unexpanded shows as its emoji.
                ("😭", "backcord:emoji/1f62d"),
                ("😭", "backcord:leave/https://example.com"),
                ("\u{2003}", "backcord:emoji/c/42"),
            ]
        );
        assert!(
            runs.iter().any(|run| run.code && run.text == "😭"),
            "code keeps its emoji as typed"
        );
        assert!(body.plain().ends_with(" :nope:"), "no such shortcode");
        // Discord's own name for an emoji, as a bot's embed sends it.
        let mut body = parse(
            "I have been kicked from the voice channel :slight_frown:",
            &[],
            0x00a8fc,
            "m",
            |_| true,
        );
        link_emoji(&mut body, &[], |_| true);
        assert!(body.plain().ends_with("channel 🙁"), "{}", body.plain());
        assert_eq!(
            shortcodes("Bye :slight_frown: :nope: 10:30"),
            "Bye 🙁 :nope: 10:30"
        );
        assert!(matches!(
            shortcodes("no names"),
            std::borrow::Cow::Borrowed(_)
        ));
        // One the client doesn't draw stays plain text.
        let mut body = parse("😭", &[], 0x00a8fc, "m", |_| false);
        link_emoji(&mut body, &[], |_| false);
        assert!(body.parts[0].runs.iter().all(|run| run.link.is_none()));
    }

    #[test]
    fn inline_styles_come_apart_into_runs() {
        let runs = runs("**bold** _it_ ~~gone~~ `code` __under__");
        let find = |text: &str| runs.iter().find(|run| run.text == text).unwrap().clone();
        assert!(find("bold").bold);
        assert!(find("it").italic);
        assert!(find("gone").strike);
        assert!(find("code").code);
        assert!(find("under").underline && !find("under").bold);
    }

    #[test]
    fn a_space_before_the_closing_star_still_makes_italics_as_in_discord() {
        let runs = runs("*Organismo infettivo pluricellulare *\n*a\u{a0}* `*b *` 2 * 3 *");
        let find = |text: &str| runs.iter().find(|run| run.text == text).cloned();
        assert!(
            find("Organismo infettivo pluricellulare").unwrap().italic,
            "{runs:?}"
        );
        assert!(find("*b *").unwrap().code, "code as typed");
        let plain: String = runs.iter().map(|run| run.text.as_str()).collect();
        assert!(
            plain.ends_with("\n*a\u{a0}* *b * 2 * 3 *"),
            "nor does another space close, nor a star before one open: {plain:?}"
        );
    }

    #[test]
    fn every_line_break_and_blank_line_shows() {
        let body = parse("one\ntwo\n\n\nthree", &[], 0, "m", |_| false);
        assert_eq!(body.plain(), "one\ntwo\n\n\nthree");
    }

    #[test]
    fn lists_show_bullets_and_numbers() {
        let body = parse("- a\n- b\n\n1. x\n2. y", &[], 0, "m", |_| false);
        assert_eq!(body.plain(), "• a\n• b\n\n1. x\n2. y");
    }

    #[test]
    fn syntax_discord_lacks_shows_as_typed() {
        let body = parse("a\n---\n#### four", &[], 0, "m", |_| false);
        assert_eq!(body.plain(), "a\n---\n#### four");
    }

    #[test]
    fn addresses_link_and_spoilers_cover_until_revealed() {
        let runs = runs("see https://example.com and ||secret||");
        let link = runs.iter().find(|run| run.link.is_some()).unwrap();
        assert_eq!(link.text, "https://example.com");
        let secret = runs.iter().find(|run| run.text == "secret").unwrap();
        assert!(secret.hidden);
        let shown = parse("||secret||", &[], 0, "m", |_| true);
        assert!(!shown.parts[0].runs[0].hidden);
    }

    #[test]
    fn a_covered_spoilers_emoji_dont_show_through() {
        let covered = runs("||won 🎉 1st||");
        assert_eq!(covered[0].text, "won \u{25a0} 1st");
        let shown = parse("||won 🎉 1st||", &[], 0, "m", |_| true);
        assert_eq!(shown.plain(), "won 🎉 1st");
    }

    #[test]
    fn a_headings_text_keeps_its_slant() {
        let slanted: Span<'_, &str, Font> = span("x").font(Font {
            style: FontStyle::Italic,
            ..REGULAR
        });
        assert_eq!(
            emboldened(slanted).font,
            Some(Font {
                style: FontStyle::Italic,
                ..BOLD
            })
        );
    }

    #[test]
    fn headings_quotes_and_code_are_parts_of_their_own() {
        let body = parse("# Title\n> quoted\n```\nlet x;\n```", &[], 0, "m", |_| {
            false
        });
        let shapes: Vec<_> = body
            .parts
            .iter()
            .map(|part| (part.shape, part.quoted))
            .collect();
        assert_eq!(
            shapes,
            [
                (Shape::Heading(1), false),
                (Shape::Text, true),
                (Shape::Code, false)
            ]
        );
        assert_eq!(body.parts[2].plain(), "let x;");
    }

    #[test]
    fn code_is_coloured_by_the_language_its_fence_names() {
        let body = parse(
            "```rust
let x = 1;
```",
            &[],
            0,
            "m",
            |_| false,
        );
        let code = &body.parts[0];
        assert_eq!(code.plain(), "let x = 1;");
        assert!(code.runs.iter().all(|run| run.code));
        let tinted: Vec<_> = code
            .runs
            .iter()
            .filter_map(|run| Some((run.text.as_str(), run.tint?)))
            .collect();
        use crate::highlight::Tint;
        assert_eq!(tinted, [("let", Tint::Keyword), ("1", Tint::Literal)]);
        // Without a language it stays plain.
        let plain = parse(
            "```
let x;
```",
            &[],
            0,
            "m",
            |_| false,
        );
        assert!(plain.parts[0].runs.iter().all(|run| run.tint.is_none()));
        // With Messages' code colours off, nothing is.
        crate::highlight::set_on(false);
        let off = parse("```rust\nlet x = 1;\n```", &[], 0, "m", |_| false);
        crate::highlight::set_on(true);
        assert!(off.parts[0].runs.iter().all(|run| run.tint.is_none()));
        assert_eq!(off.parts[0].plain(), "let x = 1;");
    }

    #[test]
    fn a_table_shows_its_cells_in_their_columns_with_markdown_tables_on() {
        let typed = "Scores:\n| Name | **Points** | Note |\n|:-----|:-:|--:|\n| Ann | 3 | [site](https://example.com) |\n| Bob |\nafter";
        let off = parse(typed, &[], 0, "m", |_| false);
        assert!(off.parts.iter().all(|part| part.table.is_none()), "off");
        set_tables(true);
        let mut body = parse(typed, &[], 0, "m", |_| false);
        set_tables(false);
        let shapes: Vec<_> = body.parts.iter().map(|part| part.shape).collect();
        assert_eq!(shapes, [Shape::Text, Shape::Table, Shape::Text]);
        let part = &body.parts[1];
        assert!(part.plain().starts_with("| Name |"), "copied as typed");
        let table = part.table.as_deref().expect("a table");
        use backcord_core::blocks::Align;
        assert_eq!(table.aligns, [Align::Left, Align::Center, Align::Right]);
        let cell = |row: usize, column: usize| -> String {
            table.rows[row][column]
                .iter()
                .map(|run| run.text.as_str())
                .collect()
        };
        assert_eq!(
            (cell(0, 0), cell(0, 1), cell(1, 0), cell(1, 2)),
            ("Name".into(), "Points".into(), "Ann".into(), "site".into())
        );
        assert!(table.rows[0][1][0].bold, "a cell's own styles");
        assert!(table.rows[1][2][0].link.is_some(), "and links");
        assert_eq!(table.rows[2].len(), 3, "a short row is filled out");
        assert!(table.weights.iter().all(|weight| *weight >= 3));
        // A search's marks reach the cells.
        let words = backcord_core::search_words::Words::of("ann");
        highlight(&mut body, &words);
        let table = body.parts[1].table.as_deref().expect("a table");
        assert!(table.rows[1][0].iter().any(|run| run.highlight));
    }

    #[test]
    fn a_mention_is_a_coloured_link() {
        let mentions = [Mentioned {
            text: "@Bob".into(),
            at: vec![3],
            color: Some(0x123456),
            target: mention::Target::User("1".into()),
        }];
        let body = parse("hi @Bob!", &mentions, 0, "m", |_| false);
        let bob = body.parts[0]
            .runs
            .iter()
            .find(|run| run.text == "@Bob")
            .unwrap();
        assert_eq!(bob.color, Some(0x123456));
        assert!(bob.link.as_deref().is_some_and(pilled), "on a pill");
        let channel = mention::link(&mention::Target::Channel("c".into()));
        assert!(pilled(&channel), "a channel's too");
    }

    #[test]
    fn a_mark_follows_the_last_line_but_a_code_block_or_a_quote() {
        let inline = |typed: &str| parse(typed, &[], 0, "m", |_| false).ends_inline();
        for typed in ["hi", "```a```\nhi", "# hi", "-# hi"] {
            assert!(inline(typed), "{typed:?}");
        }
        for typed in ["hi\n```a```", "> hi", ">>> a\nb"] {
            assert!(!inline(typed), "{typed:?}");
        }
    }

    #[test]
    fn a_notices_names_links_and_time_are_coloured_but_not_pilled() {
        use backcord_core::chat::{ChatMessage, Notice, NoticeKind};
        let message = ChatMessage {
            author: "Ann".into(),
            sender: "discord:5".into(),
            time: "12:01".into(),
            ..Default::default()
        };
        let pinned = Notice {
            kind: NoticeKind::Pinned(Some("m1".into())),
            text: String::new(),
        };
        let body = notice(&message, &pinned, 0xffffff, 0x808080);
        let coloured: Vec<_> = body.parts[0]
            .runs
            .iter()
            .filter(|run| run.color.is_some())
            .collect();
        assert!(coloured.len() >= 3, "{coloured:?}");
        assert!(
            coloured
                .iter()
                .all(|run| !run.link.as_deref().is_some_and(pilled)),
            "none on a pill"
        );
    }

    #[test]
    fn a_notice_puts_who_it_names_where_its_words_say() {
        use backcord_core::chat::{ChatMessage, Notice, NoticeKind};
        let message = ChatMessage {
            author: "Ann".into(),
            sender: "discord:5".into(),
            time: "12:01".into(),
            ..Default::default()
        };
        let said = |kind: NoticeKind, text: &str| {
            let shown = Notice {
                kind,
                text: text.into(),
            };
            notice(&message, &shown, 0xffffff, 0x808080).parts[0]
                .runs
                .iter()
                .map(|run| (run.text.clone(), run.link.clone()))
                .collect::<Vec<_>>()
        };
        let added = said(
            NoticeKind::Added {
                user: "7".into(),
                name: "Bob".into(),
            },
            "added {} to the group.",
        );
        let text: String = added.iter().map(|(text, _)| text.as_str()).collect();
        assert_eq!(text, "Ann added Bob to the group.  12:01");
        assert!(
            added
                .iter()
                .any(|(text, link)| text == "Bob" && link.as_deref() == Some("backcord:author/7")),
            "{added:?}"
        );
        let missed = said(NoticeKind::MissedCall, "You missed a call from {}.");
        let text: String = missed.iter().map(|(text, _)| text.as_str()).collect();
        assert_eq!(text, "You missed a call from Ann.  12:01");
        let relisted = said(NoticeKind::DiscoveryRelisted, "This server is back.");
        let text: String = relisted.iter().map(|(text, _)| text.as_str()).collect();
        assert_eq!(text, "This server is back.  12:01");
    }

    #[test]
    fn a_closed_polls_question_leads_to_the_poll() {
        use backcord_core::chat::{ChatMessage, Notice, NoticeKind, PollClosed};
        let message = ChatMessage {
            author: "Ann".into(),
            timestamp: 1_000_000,
            ..Default::default()
        };
        let closed = Notice {
            kind: NoticeKind::PollClosed(std::sync::Arc::new(PollClosed {
                poll: Some("d:1".into()),
                question: "Lunch?".into(),
                ..Default::default()
            })),
            text: "'s poll \u{201c}Lunch?\u{201d} has closed. There was no winner.".into(),
        };
        let body = notice(&message, &closed, 0xffffff, 0x808080);
        assert_eq!(body.plain(), "Ann's poll Lunch? has closed.");
        assert!(
            body.parts[0]
                .runs
                .iter()
                .any(|run| run.text == "Lunch?" && run.link.as_deref() == Some("backcord:jump/d:1"))
        );
    }

    #[test]
    fn a_sent_notice_leaves_its_time_to_be_drawn_after_it() {
        use backcord_core::chat::{ChatMessage, Notice, NoticeKind};
        let message = ChatMessage {
            author: "Ann".into(),
            time: "12:01".into(),
            timestamp: 1_000_000,
            ..Default::default()
        };
        let joined = Notice {
            kind: NoticeKind::Joined,
            text: "joined.".into(),
        };
        let body = notice(&message, &joined, 0xffffff, 0x808080);
        assert_eq!(body.plain(), "Ann joined.");
        assert!(body.ends_inline());
    }

    /// Each text here made the reader go to its end again for every mark in
    /// it, or for every emoji's name: seconds for one message, on the
    /// window's own thread.
    #[test]
    fn a_text_made_to_be_slow_is_read_at_once() {
        let emoji: Vec<_> = (0..400)
            .map(|index| backcord_core::chat::CustomEmoji {
                text: format!(":n{index}:"),
                id: index.to_string(),
                animated: false,
                usable: true,
                picture: "https://example.com/1.png".into(),
            })
            .collect();
        set_tables(true);
        for (piece, length) in [
            ("~~_", 90_000),
            (":n0:", 40_000),
            ("a|b\n-|-\n\n", 20_000),
            ("||a", 20_000),
            ("**a _", 20_000),
            ("*a  _b", 20_000),
            ("`a``", 20_000),
            ("[", 20_000),
            ("[a](b '", 20_000),
            ("<", 20_000),
            ("<http", 20_000),
            ("\\<", 20_000),
            (":a", 20_000),
            ("> # a\n", 5_000),
            ("- a\n  ", 20_000),
        ] {
            let typed = piece.repeat(length / piece.len());
            let started = std::time::Instant::now();
            let mut body = parse_among(&typed, &[], &emoji, 0, "m", |_| false);
            with_emoji(&mut body, &emoji);
            let took = started.elapsed();
            assert!(took.as_secs() < 3, "{piece:?}: {took:?}");
        }
        set_tables(false);
    }

    /// What one style holds unclosed closes nothing after it, and what
    /// doesn't close shows as typed.
    #[test]
    fn an_unclosed_strike_in_a_style_leaves_the_next_alone() {
        let struck = |markdown: &str| -> Vec<(String, bool)> {
            let runs = runs(markdown).into_iter();
            runs.map(|run| (run.text, run.strike)).collect()
        };
        assert_eq!(
            struck("*~~_a* ~~b~~"),
            [
                ("~~_a".to_owned(), false),
                (" ".to_owned(), false),
                ("b".to_owned(), true),
            ]
        );
        assert_eq!(struck("~~_a ~~_b"), [("~~_a ~~_b".to_owned(), false)]);
    }

    /// Text is shaped as lines at these too, so a selection after one
    /// copied other words than those it was over.
    #[test]
    fn a_line_ends_only_at_a_line_break() {
        let shown = |markdown: &str| parse(markdown, &[], 0, "m", |_| false).plain();
        assert_eq!(shown("a\r\nb\u{2029}c\u{85}d"), "a\nb c d");
        assert_eq!(shown("```\na\u{2029}b\n```"), "a b");
        assert_eq!(plain("a\u{2029}b").plain(), "a b");
    }

    #[test]
    fn emoji_alone_show_large() {
        assert!(only_emoji("🎉 👍🏽"));
        assert!(!only_emoji("🎉 yes"));
    }

    #[test]
    fn split_emoji_separates_text_and_custom_emoji_in_order() {
        let emoji = vec![
            backcord_core::chat::CustomEmoji {
                text: ":AMkiss:".into(),
                id: "1".into(),
                animated: false,
                usable: true,
                picture: "https://cdn/emojis/1.png".into(),
            },
            backcord_core::chat::CustomEmoji {
                text: ":party:".into(),
                id: "2".into(),
                animated: true,
                usable: true,
                picture: "https://cdn/emojis/2.gif".into(),
            },
        ];
        assert_eq!(
            split_emoji("hi :AMkiss::party: and :nope:", &emoji),
            vec![
                InlinePart::Text("hi "),
                InlinePart::Emoji(&emoji[0]),
                InlinePart::Emoji(&emoji[1]),
                InlinePart::Text(" and :nope:"),
            ]
        );
        assert!(split_emoji("", &emoji).is_empty());
        assert_eq!(split_emoji("plain", &[]), vec![InlinePart::Text("plain")]);
    }

    #[test]
    fn styles_read_as_discords_underline_bold_italics_and_strike() {
        let body = parse(
            "__under__ **bold** *it* _it_ ~~gone~~ __***all***__ \\*not*",
            &[],
            0,
            "m",
            |_| false,
        );
        let run = |text: &str| {
            body.parts[0]
                .runs
                .iter()
                .find(|run| run.text == text)
                .unwrap_or_else(|| panic!("{text} in {:?}", body.parts[0].runs))
                .clone()
        };
        let under = run("under");
        assert!(under.underline && !under.bold, "__ underlines");
        assert!(run("bold").bold && !run("bold").underline);
        assert!(run("it").italic);
        assert!(run("gone").strike);
        let all = run("all");
        assert!(all.underline && all.bold && all.italic, "{all:?}");
        assert!(body.plain().ends_with("*not*"), "{}", body.plain());
    }

    /// A text's runs, each after the letters of its styles: b, i, u, s, c
    /// (code), h (hidden) and l (a link).
    fn seen(runs: &[Run]) -> String {
        runs.iter()
            .map(|run| {
                let marks: String = [
                    (run.bold, 'b'),
                    (run.italic, 'i'),
                    (run.underline, 'u'),
                    (run.strike, 's'),
                    (run.code, 'c'),
                    (run.hidden, 'h'),
                    (run.link.is_some() && !run.hidden, 'l'),
                ]
                .into_iter()
                .filter_map(|(on, mark)| on.then_some(mark))
                .collect();
                if marks.is_empty() {
                    run.text.clone()
                } else {
                    format!("{marks}<{}>", run.text)
                }
            })
            .collect()
    }

    #[test]
    fn tricky_text_shows_as_in_discord() {
        for (typed, shown) in [
            // Inside words, and what doesn't close.
            ("un*believ*able", "uni<believ>able"),
            ("a**b**c", "ab<b>c"),
            ("snake_case_name", "snake_case_name"),
            ("snake_case_", "snakei<case>"),
            ("2 * 3 * 4", "2 * 3 * 4"),
            ("**open", "**open"),
            ("*", "*"),
            ("****", "i<**>"),
            ("*a **b** c*", "i<a >bi<b>i< c>"),
            ("***a***", "bi<a>"),
            ("**a *b***", "b<a >bi<b>"),
            ("__a_b__", "u<a_b>"),
            ("___a___", "iu<a>"),
            ("**a\n\nb**", "b<a\n\nb>"),
            ("~~a~~_", "~~a~~_"),
            ("~~a **b**~~", "s<a >bs<b>"),
            ("~a~", "~a~"),
            // Escapes.
            (r"\*a\*", "*a*"),
            (r"\a \\", r"\a \"),
            (r"*a\*b*", "i<a*b>"),
            (r"¯\_(ツ)_/¯", r"¯\_(ツ)_/¯"),
            // Code.
            ("`a*b*`", "c<a*b*>"),
            ("``a`b``", "c<a`b>"),
            ("`` ` ``", "c<`>"),
            ("`a", "`a"),
            (r"`\`", r"c<\>"),
            ("**`a`**", "bc<a>"),
            // Spoilers.
            ("||a **b**||", "h<a >bh<b>"),
            ("||a\n\nb||", "h<a\n\nb>"),
            ("||||", "||||"),
            ("`||a||`", "c<||a||>"),
            // Lists, at a line's start and with a space.
            ("- a\n- b", "• a\n• b"),
            ("* a\n  - b\n  - c\n* d", "• a\n    ◦ b\n    ◦ c\n• d"),
            ("3. a\n3. b", "3. a\n4. b"),
            ("0. a", "1. a"),
            ("- a\n1. b", "• a\n• b"),
            ("- a\nb", "• a\nb"),
            ("- a\n b", "• a\n b"),
            ("x\n- **a**\ny", "x\n• b<a>\ny"),
            ("  - a\n- b", "• a\n• b"),
            ("-a", "-a"),
            ("+ a", "+ a"),
            ("1) a", "1) a"),
            ("a - b", "a - b"),
            // Addresses.
            ("<https://a.example/b>", "l<https://a.example/b>"),
            ("https://a.example/b_c_d.", "l<https://a.example/b_c_d>."),
            ("(https://a.example)", "(l<https://a.example>)"),
            ("https://a.example/x_(y)", "l<https://a.example/x_(y)>"),
            ("**https://a.example**", "bl<https://a.example>"),
            ("see:https://a.example", "see:l<https://a.example>"),
            ("<a> &amp; <b>x</b>", "<a> &amp; <b>x</b>"),
            // Masked links, and those Discord leaves as typed.
            ("[a **b**](https://a.example)", "l<a >bl<b>"),
            ("[a](<https://a.example>)", "l<a>"),
            ("[a](https://a.example \"t\")", "l<a>"),
            ("[a](a.example)", "[a](a.example)"),
            ("[a](javascript:b)", "[a](javascript:b)"),
            ("[ ](https://a.example)", "[ ](https://a.example)"),
            (
                "[https://b.example](https://a.example)",
                "[https://b.example](https://a.example)",
            ),
            ("[a] (b)", "[a] (b)"),
            ("![a](https://a.example)", "!l<a>"),
            // An emoji's name keeps its underscores.
            (":a__b__c:", ":a__b__c:"),
            ("*:a_b:*", "i<:a_b:>"),
            ("a\n---\n***\n    b", "a\n---\n***\n    b"),
        ] {
            assert_eq!(seen(&runs(typed)), shown, "{typed:?}");
        }
    }

    #[test]
    fn a_masked_link_asks_unless_its_text_is_where_it_goes() {
        let link = |typed: &str| runs(typed)[0].link.clone().unwrap_or_default();
        assert_eq!(
            link("[a.example](https://a.example/)"),
            "https://a.example/"
        );
        assert_eq!(
            link("[**b.example**](https://a.example/)"),
            "backcord:leave/https://a.example/"
        );
        // Reveal Links says where one that asks goes.
        let mut body = parse("[b](https://a.example/)", &[], 0, "m", |_| false);
        reveal_links(&mut body);
        assert_eq!(body.plain(), "b (a.example)");
    }

    #[test]
    fn a_name_keeps_its_marks_and_ends_an_address() {
        let mention = |text: &str, at: usize, target: mention::Target| Mentioned {
            text: text.into(),
            at: vec![at],
            color: None,
            target,
        };
        let user = || mention::Target::User("1".into());
        let shown = |typed: &str, mentions: &[Mentioned]| {
            seen(&parse(typed, mentions, 7, "m", |_| false).parts[0].runs)
        };
        assert_eq!(
            shown("*@a*b* c*", &[mention("@a*b*", 1, user())]),
            "il<@a*b*>i< c>"
        );
        assert_eq!(
            shown("https://a.example/@x", &[mention("@x", 18, user())]),
            "l<https://a.example/>l<@x>"
        );
        // Someone's name is no masked link's text.
        assert_eq!(
            shown("[@x](https://a.example)", &[mention("@x", 1, user())]),
            "[@x](https://a.example)"
        );
        let channel = mention::Target::Channel("c".into());
        assert_eq!(shown(r"#a\-b", &[mention(r"#a\-b", 0, channel)]), "l<#a-b>");
    }

    #[test]
    fn only_bare_emoji_show_large() {
        let custom = [backcord_core::chat::CustomEmoji {
            text: ":pog:".into(),
            id: "42".into(),
            animated: false,
            usable: true,
            picture: "pog.png".into(),
        }];
        let large = |typed: &str| {
            let mut body = parse(typed, &[], 0, "m", |_| false);
            with_emoji(&mut body, &custom);
            link_emoji(&mut body, &custom, |_| true);
            body.jumbo
        };
        for typed in ["😭", "😭 :pog:\n😭", ":sob:", &"😭".repeat(30)] {
            assert!(large(typed), "{typed:?}");
        }
        for typed in [
            "**😭**",
            "> 😭",
            "# 😭",
            "||😭||",
            "- 😭",
            "`😭`",
            r"\😭",
            r"\:pog:",
            "[😭](https://a.example)",
            "😭 a",
            &"😭".repeat(31),
        ] {
            assert!(!large(typed), "{typed:?}");
        }
    }

    #[test]
    fn a_topic_without_markdown_links_its_addresses_alone() {
        let body = plain("*a* https://a.example/b_c, http");
        assert_eq!(
            seen(&body.parts[0].runs),
            "*a* l<https://a.example/b_c>, http"
        );
    }
}
