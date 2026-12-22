//! Message Markdown as Discord's client lays it out, for the timeline and
//! the header's topic: the core's blocks (headings, subtext, quotes, fenced
//! code) apart, and in each the inline styles as runs: bold, italic,
//! strikethrough, inline code, links, mentions in their colour, and
//! spoilers covered until clicked.
//!
//! Discord's rules, not CommonMark's, where they differ: every line break
//! and blank line shows, and what CommonMark would make a heading, a rule
//! or indented code beyond Discord's shows as typed. `__text__` is
//! underlined, as in Discord, and `**text**` bold. `*text *` is italic
//! as in Discord, though CommonMark won't close on a space.
//! Custom emoji ([`with_emoji`]) take the room of their picture in the
//! text, which is drawn there. With Messages' Markdown Tables on, GitHub's
//! tables show as tables ([`Table`]), their columns aligned as their row of
//! dashes says; one that isn't well made stays text.

use std::ops::Range;

use backcord_core::{
    blocks::{self, Block, Kind},
    chat::{ChatMessage, Notice, NoticeKind},
    links,
    mention::{self, Mentioned},
    spoiler,
};
use iced::{
    Color, Element, Font, Length, Padding,
    border::Radius,
    font::Style as FontStyle,
    widget::{Space, column, container, row, span, text::Span},
};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use crate::{
    app::Message,
    fonts::{BOLD, REGULAR},
    piece::Piece,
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
    /// A custom emoji: the address of its picture, and its `:name:`. Its
    /// text is [`EMOJI_MARK`], which keeps its picture's room.
    pub emoji: Option<(String, String)>,
    /// A word a search found, which its result highlights.
    pub highlight: bool,
    /// In a code block, what the code is, which colours it.
    pub tint: Option<crate::highlight::Tint>,
    /// ANSI Colours: the ground an `ansi` block's code asks for, `0xrrggbb`.
    pub ground: Option<u32>,
}

/// Whether a coloured link is a mention drawn on a pill: a person's, a
/// role's or everyone's.
fn pilled(link: &str) -> bool {
    link.starts_with("backcord:user/")
        || link.starts_with("backcord:role/")
        || link == "backcord:everyone"
        || link.starts_with("backcord:command/")
        || link.starts_with(crate::mq3_games::LINK)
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
    let mut parts = Vec::new();
    let mut rest = text;
    while let Some((at, found)) = emoji
        .iter()
        .filter(|each| !each.text.is_empty())
        .filter_map(|each| rest.find(&each.text).map(|at| (at, each)))
        .min_by_key(|(at, _)| *at)
    {
        if at > 0 {
            parts.push(InlinePart::Text(&rest[..at]));
        }
        parts.push(InlinePart::Emoji(found));
        rest = &rest[at + found.text.len()..];
    }
    if !rest.is_empty() {
        parts.push(InlinePart::Text(rest));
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
    /// The table in `marked`, a table block's Markdown with its mentions
    /// and spoilers marked: its head, row of dashes and rows, each cell's
    /// inline styles read. A row with too few cells has empty ones added;
    /// one with too many loses those past the head's, as GitHub's.
    fn of(marked: &str) -> Self {
        let mut lines = marked.split('\n');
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
                let runs = inline(&discord_emphasis(&links::mark_masked(&links::linkify(
                    cell,
                ))));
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
    /// under it (`mq5_regex.rs`).
    pub regex: bool,
}

impl Part {
    /// Its text as it shows.
    pub fn plain(&self) -> String {
        self.runs.iter().map(|run| run.text.as_str()).collect()
    }

    /// Its custom emoji's names, in order.
    pub fn emoji_names(&self) -> impl Iterator<Item = &str> {
        self.runs
            .iter()
            .filter_map(|run| run.emoji.as_ref().map(|(_, name)| name.as_str()))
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
    /// Whether it has no text at all, as [`Self::plain`] would be empty,
    /// told without making that text: every row on screen asks.
    pub fn is_blank(&self) -> bool {
        match self.parts.as_slice() {
            [] => true,
            [part] => part.runs.iter().all(|run| run.text.is_empty()),
            _ => false,
        }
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
    let split = blocks::split_with(markdown, tables()).unwrap_or_else(|| {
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
            if language.eq_ignore_ascii_case("ansi") && crate::mp2_text::ansi_on() {
                crate::mp2_text::ansi_runs(&typed)
            } else {
                regex = backcord_core::mq5_regex::is_regex(language);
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
            let here: Vec<Mentioned> = mentions
                .iter()
                .filter_map(|mention| {
                    let at: Vec<usize> = mention
                        .at
                        .iter()
                        .filter_map(|&at| block.offset(at, mention.text.len()))
                        .collect();
                    (!at.is_empty()).then(|| Mentioned {
                        at,
                        ..mention.clone()
                    })
                })
                .collect();
            let linked = mention::linked(&typed, &here, link_color);
            let marked = spoiler::mark(&linked, item, spoilers, &revealed);
            spoilers += spoiler::count(&linked);
            if block.kind == Kind::Table {
                table = Some(Box::new(Table::of(&marked)));
                vec![Run {
                    text: typed.into_owned(),
                    ..Run::default()
                }]
            } else {
                inline(&discord_emphasis(&links::mark_masked(&links::linkify(
                    &marked,
                ))))
            }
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
    let body = Body {
        jumbo: false,
        parts,
    };
    Body {
        jumbo: only_emoji(&body.plain()),
        ..body
    }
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
                if run.code || run.hidden {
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
    body.jumbo = only_emoji(&body.plain().replace(EMOJI_MARK, "🙂"));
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
                if run.code || run.hidden || run.link.is_some() || run.emoji.is_some() {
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
    let runs = inline(&links::linkify(&links::escape_markdown(text)));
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
/// messages; then when, which shows in `muted`.
pub fn notice(message: &ChatMessage, notice: &Notice, text: u32, muted: u32) -> Body {
    use crate::links::{AUTHOR_LINK, JUMP_LINK, PINS_LINK};
    let strong = |words: &str, rgb: u32, link: Option<&str>| {
        let words = format!("**{}**", links::escape_markdown(words));
        let words = match link {
            Some(link) => format!("[{words}](<{link}>)"),
            None => words,
        };
        format!("<font color=\"#{:06x}\">{words}</font>", rgb & 0xff_ffff)
    };
    let sender = backcord_core::discord::sender_user(&message.sender).unwrap_or(&message.sender);
    let profile = (!sender.is_empty()).then(|| format!("{AUTHOR_LINK}{sender}"));
    let author = strong(
        &message.author,
        message.color.unwrap_or(text),
        profile.as_deref(),
    );
    let tr = |words: &str| links::escape_markdown(&backcord_iced_kit::i18n::t(words));
    let line = match &notice.kind {
        // Who a notice names goes where its words put them: the person it
        // names after its author's name, opening their card, or else its
        // author.
        kind if notice.text.contains("{}") => {
            let words = backcord_iced_kit::i18n::t(&notice.text);
            let (before, after) = words.split_once("{}").unwrap_or((&words, ""));
            let (lead, named) = match kind {
                NoticeKind::Added { user, name } | NoticeKind::Removed { user, name } => (
                    format!("{author} "),
                    strong(name, text, Some(&format!("{AUTHOR_LINK}{user}"))),
                ),
                _ => (String::new(), author),
            };
            format!(
                "{lead}{}{named}{}",
                links::escape_markdown(before),
                links::escape_markdown(after)
            )
        }
        // The server's own notices have no author.
        kind if kind.authorless() => tr(&notice.text),
        NoticeKind::Pinned(item) => {
            let jump = item.as_ref().map(|item| format!("{JUMP_LINK}{item}"));
            let what = backcord_iced_kit::i18n::t(format!(
                " pinned {} to this channel. See all {}.",
                strong(
                    backcord_iced_kit::i18n::tr("a message"),
                    text,
                    jump.as_deref()
                ),
                strong(
                    backcord_iced_kit::i18n::tr("pinned messages"),
                    text,
                    Some(PINS_LINK)
                ),
            ));
            format!("{author}{what}")
        }
        // A possessive follows the name without a space.
        _ if notice.text.starts_with('\'') => format!("{author}{}", tr(&notice.text)),
        _ => format!("{author} {}", tr(&notice.text)),
    };
    let mut runs = inline(&line);
    runs.push(Run {
        text: format!("  {}", message.time),
        color: Some(muted),
        ..Run::default()
    });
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

/// The style the parser is in.
#[derive(Default)]
struct Style {
    bold: u8,
    italic: u8,
    strike: u8,
    underline: u8,
    links: Vec<String>,
    colors: Vec<u32>,
}

/// Inline Markdown as runs. Paragraphs and list items keep the line breaks
/// between them as typed; block syntax Discord hasn't shows as typed.
/// `markdown` with each `*italic *` that Discord's client closes, but
/// CommonMark doesn't for the space before its last star, written
/// `*italic* `: the same length, the space out of the italics, where it
/// shows the same. A single star followed by more than a space opens, and the
/// next single star on its line closes, as in Discord; code is left as it is.
fn discord_emphasis(markdown: &str) -> std::borrow::Cow<'_, str> {
    let bytes = markdown.as_bytes();
    let single = |at: usize| {
        bytes[at] == b'*'
            && (at == 0 || (bytes[at - 1] != b'*' && bytes[at - 1] != b'\\'))
            && bytes.get(at + 1) != Some(&b'*')
    };
    // Past the inline code starting at `at`, if its backticks close.
    let past_code = |at: usize| {
        let run = bytes[at..].iter().take_while(|&&b| b == b'`').count();
        let fence = &markdown[at..at + run];
        let rest = &markdown[at + run..];
        let line = rest.find('\n').unwrap_or(rest.len());
        rest[..line]
            .find(fence)
            .map_or(at + run, |close| at + run + close + run)
    };
    let mut swaps = Vec::new();
    let mut open: Option<usize> = None;
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'`' => {
                at = past_code(at);
                continue;
            }
            b'\n' => open = None,
            b'*' if single(at) => match open {
                None => {
                    let next = markdown[at + 1..].chars().next();
                    if next.is_some_and(|next| !next.is_whitespace()) {
                        open = Some(at);
                    }
                }
                Some(opened) => {
                    open = None;
                    let before = markdown[opened + 1..at].trim_end();
                    let space = opened + 1 + before.len();
                    if space < at && !before.is_empty() {
                        swaps.push((space, at));
                    }
                }
            },
            _ => {}
        }
        at += 1;
    }
    if swaps.is_empty() {
        return std::borrow::Cow::Borrowed(markdown);
    }
    let mut out = String::with_capacity(markdown.len());
    let mut from = 0;
    for (space, star) in swaps {
        out.push_str(&markdown[from..space]);
        out.push('*');
        out.push_str(&markdown[space..star]);
        from = star + 1;
    }
    out.push_str(&markdown[from..]);
    std::borrow::Cow::Owned(out)
}

fn inline(markdown: &str) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    let mut style = Style::default();
    // Where the last paragraph or item ended in `markdown`, for the line
    // breaks between it and the next.
    let mut ended: Option<usize> = None;
    // Lists open, each with its next number when ordered.
    let mut lists: Vec<Option<u64>> = Vec::new();
    // Inside block syntax shown as typed, until it ends.
    let mut typed: Option<Range<usize>> = None;
    let push = |runs: &mut Vec<Run>, style: &Style, text: &str, code: bool| {
        if text.is_empty() {
            return;
        }
        let link = style.links.last().cloned();
        let run = Run {
            text: String::new(),
            bold: style.bold > 0,
            italic: style.italic > 0,
            strike: style.strike > 0,
            underline: style.underline > 0,
            code,
            hidden: link
                .as_deref()
                .is_some_and(|link| spoiler::target(link).is_some()),
            link,
            color: style.colors.last().copied(),
            emoji: None,
            highlight: false,
            tint: None,
            ground: None,
        };
        match runs.last_mut() {
            Some(last) if last.same_style(&run) => last.text.push_str(text),
            _ => runs.push(Run {
                text: text.to_owned(),
                ..run
            }),
        }
    };
    // The line breaks typed between the end of one paragraph or item and
    // the start of the next, at least one.
    let breaks = |runs: &mut Vec<Run>, ended: Option<usize>, start: usize| {
        if let Some(end) = ended {
            let count = markdown
                .get(end..start)
                .map_or(1, |gap| gap.matches('\n').count().max(1));
            push(runs, &Style::default(), &"\n".repeat(count), false);
        }
    };
    // Where a block's text ends, before the line breaks it takes in.
    let end =
        |range: &Range<usize>| range.start + markdown[range.clone()].trim_end_matches('\n').len();
    // Which of the strong spans open are `__`, Discord's underline, rather
    // than `**`, its bold.
    let mut strong: Vec<bool> = Vec::new();
    let options = Options::ENABLE_STRIKETHROUGH;
    for (event, range) in Parser::new_ext(markdown, options).into_offset_iter() {
        if let Some(shown) = &typed {
            if range.end <= shown.end && range != *shown {
                continue;
            }
            if range == *shown && matches!(event, Event::End(_)) {
                typed = None;
                ended = Some(end(&range));
                continue;
            }
        }
        match event {
            Event::Start(
                Tag::Heading { .. }
                | Tag::CodeBlock(_)
                | Tag::BlockQuote(_)
                | Tag::HtmlBlock
                | Tag::Table(_),
            ) => {
                breaks(&mut runs, ended.take(), range.start);
                let text = markdown[range.clone()].trim_end_matches('\n');
                push(&mut runs, &Style::default(), text, false);
                typed = Some(range);
            }
            Event::Rule => {
                breaks(&mut runs, ended.take(), range.start);
                let text = markdown[range.clone()].trim_end_matches('\n');
                push(&mut runs, &Style::default(), text, false);
                ended = Some(end(&range));
            }
            Event::Start(Tag::Paragraph) => {
                breaks(&mut runs, ended.take(), range.start);
            }
            Event::End(TagEnd::Paragraph) => ended = Some(end(&range)),
            Event::Start(Tag::List(start)) => {
                breaks(&mut runs, ended.take(), range.start);
                lists.push(start);
            }
            Event::End(TagEnd::List(_)) => {
                lists.pop();
                ended = Some(end(&range));
            }
            Event::Start(Tag::Item) => {
                breaks(&mut runs, ended.take(), range.start);
                let depth = lists.len().saturating_sub(1);
                let marker = match lists.last_mut() {
                    Some(Some(number)) => {
                        *number += 1;
                        format!("{}. ", *number - 1)
                    }
                    _ => "• ".to_owned(),
                };
                push(
                    &mut runs,
                    &Style::default(),
                    &format!("{}{marker}", "    ".repeat(depth)),
                    false,
                );
            }
            Event::End(TagEnd::Item) => {
                ended = Some(end(&range));
            }
            Event::Start(Tag::Strong) => {
                let underline = markdown[range.clone()].starts_with("__");
                strong.push(underline);
                if underline {
                    style.underline += 1;
                } else {
                    style.bold += 1;
                }
            }
            Event::End(TagEnd::Strong) => {
                if strong.pop().unwrap_or(false) {
                    style.underline = style.underline.saturating_sub(1);
                } else {
                    style.bold = style.bold.saturating_sub(1);
                }
            }
            Event::Start(Tag::Emphasis) => style.italic += 1,
            Event::End(TagEnd::Emphasis) => style.italic = style.italic.saturating_sub(1),
            Event::Start(Tag::Strikethrough) => style.strike += 1,
            Event::End(TagEnd::Strikethrough) => style.strike = style.strike.saturating_sub(1),
            Event::Start(Tag::Link { dest_url, .. }) => style.links.push(dest_url.into_string()),
            Event::End(TagEnd::Link) => {
                style.links.pop();
            }
            // An image's text shows as typed, as Discord has none.
            Event::Start(Tag::Image { .. }) => {
                push(&mut runs, &style, &markdown[range.clone()], false);
                typed = Some(range);
            }
            Event::Text(text) => push(&mut runs, &style, &text, false),
            Event::Code(code) => push(&mut runs, &style, &code, true),
            Event::SoftBreak | Event::HardBreak => push(&mut runs, &style, "\n", false),
            Event::InlineHtml(html) | Event::Html(html) => {
                if let Some(color) = font_color(&html) {
                    style.colors.push(color);
                } else if html.trim().eq_ignore_ascii_case("</font>") {
                    style.colors.pop();
                } else {
                    push(&mut runs, &style, &html, false);
                }
            }
            _ => {}
        }
    }
    for run in runs.iter_mut().filter(|run| run.hidden) {
        run.text = covered_emoji(&run.text);
    }
    runs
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

/// The colour of a `<font color="#rrggbb">` tag.
fn font_color(html: &str) -> Option<u32> {
    let hex = html
        .trim()
        .strip_prefix("<font color=\"#")?
        .strip_suffix("\">")?;
    u32::from_str_radix(hex, 16).ok()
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

pub use crate::piece::FIRST_PART;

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
            return piece
                .color(theme.sunken)
                .background(theme.sunken)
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
            let color = crate::style::hex(rgb);
            piece = piece.color(color);
            // A mention of a person, a role or everyone, on a translucent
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
            piece = piece.color(theme.link);
        } else {
            piece = piece.color(ink);
        }
        if let Some(tint) = run.tint {
            piece = piece.color(tint.color(theme));
        }
        if run.code {
            // A faint ground of the text's own ink, as Discord's client
            // draws inline code: seen on any ground, an embed's included,
            // where the panel's colour vanished.
            piece = piece
                .background(Color {
                    a: 0.12,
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
        let theme = self.look.theme;
        let mut parts = column![].width(Length::Fill);
        // Animated custom emoji play wherever a body shows, as in Discord:
        // a message's text in the timeline or the thread beside it, a
        // profile's bio, the topic, a search's results, a found card.
        for (index, part) in body.parts.iter().enumerate() {
            let number = first.saturating_add(
                crate::piece::PartNo::try_from(index).unwrap_or(crate::piece::PartNo::MAX),
            );
            let ratio = look.line_height / look.size;
            let (size, ink) = match part.shape {
                Shape::Heading(1) => (look.size * 1.5, theme.text),
                Shape::Heading(2) => (look.size * 1.25, theme.text),
                Shape::Heading(_) => (look.size, theme.text),
                Shape::Subtext => (look.size * 0.875, theme.secondary),
                Shape::Code => (look.size * 0.875, theme.text),
                Shape::Table | Shape::Text if part.quoted => (look.size, theme.secondary),
                Shape::Table => (look.size, look.ink),
                Shape::Text if body.jumbo => (look.size * 2.2, look.ink),
                Shape::Text => (look.size, look.ink),
            };
            let shown: Element<'c, Message> = if let Some(table) = &part.table {
                self.table_view(table, size, (size * ratio).round(), ink)
            } else {
                let side = (size * EMOJI_SCALE).round();
                let mut pictures = Vec::new();
                let mut moving: Vec<(usize, Box<dyn crate::piece::Moving + 'c>)> = Vec::new();
                let spans: Vec<_> = part
                    .runs
                    .iter()
                    .enumerate()
                    .map(|(index, run)| {
                        let span = self.run_span(run, ink);
                        if let Some((url, _)) = &run.emoji {
                            let playing =
                                self.playing_emoji(url, side as u32, &self.pictures.players);
                            if let Some(playing) = playing {
                                moving.push((index, Box::new(playing)));
                            } else if let Some(picture) =
                                self.picture(url, side as u32, side as u32, false)
                            {
                                pictures.push((index, picture));
                            }
                            return span.size(side);
                        }
                        match part.shape {
                            Shape::Heading(_) => emboldened(span),
                            Shape::Code => span.background(
                                run.ground.map_or(Color::TRANSPARENT, crate::style::hex),
                            ),
                            _ => span,
                        }
                    })
                    .collect();
                let piece = Piece::new(spans, row, number, Message::Link, Message::Select)
                    .unlined(backcord_core::emoji::card::LINK)
                    .item(item.clone())
                    .pictures(pictures)
                    .moving(moving)
                    .size(size, (size * ratio).round())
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
                let shown: Element<'c, Message> = if part.shape == Shape::Code {
                    let (ground, line) = (crate::mq10::glass_card(theme, theme.panel), theme.line);
                    let block = container(piece)
                        .padding(size / 2.0)
                        .width(Length::Fill)
                        .style(move |_| container::Style {
                            background: Some(ground.into()),
                            border: crate::style::edge(line, 4.0),
                            ..container::Style::default()
                        });
                    // Copy, at its top right while the pointer is on it.
                    let copy = self
                        .look
                        .icon_button(
                            crate::pictures::Icon::Copy,
                            backcord_iced_kit::i18n::tr("Copy"),
                            Message::Timeline(crate::timeline::Event::CopyCode(part.plain())),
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
                        .then(|| crate::mq5_regex::under(theme, part.plain()))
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
            parts = parts.push(container(shown).padding(Padding {
                top: part.margin,
                ..Padding::ZERO
            }));
        }
        parts.into()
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
                let mut pictures = Vec::new();
                let spans: Vec<_> = runs
                    .iter()
                    .enumerate()
                    .map(|(at, run)| {
                        let span = self.run_span(run, ink);
                        if let Some((url, _)) = &run.emoji {
                            if let Some(picture) =
                                self.picture(url, side as u32, side as u32, false)
                            {
                                pictures.push((at, picture));
                            }
                            return span.size(side);
                        }
                        if index == 0 { emboldened(span) } else { span }
                    })
                    .collect();
                let piece = Piece::new(spans, usize::MAX, 0, Message::Link, Message::Select)
                    .unlined(backcord_core::emoji::card::LINK)
                    .pictures(pictures)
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

    /// Single-line plain text with inline custom emoji pictures (animating
    /// when `plays` is true), falling back cleanly to `:name:` until each
    /// emoji's picture arrives; prefixed by `prefix` spans if any.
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
                        self.picture(&custom.picture, emoji_side, emoji_side, false)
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
            .into()
    }
}

/// The room inside a table's cell, above and below, and at either side.
const TABLE_PAD: (f32, f32) = (4.0, 8.0);

/// A quote's bar, and the room its text keeps from it.
const QUOTE_BAR: f32 = 4.0;
const QUOTE_INSET: f32 = 12.0;

#[cfg(test)]
mod tests {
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
        assert!(find("a").unwrap().italic, "{runs:?}");
        assert!(find("*b *").unwrap().code, "code as typed");
        let plain: String = runs.iter().map(|run| run.text.as_str()).collect();
        assert!(
            plain.ends_with(" 2 * 3 *"),
            "a star before a space opens nothing: {plain:?}"
        );
        assert_eq!(discord_emphasis("*fine*"), "*fine*");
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
}
