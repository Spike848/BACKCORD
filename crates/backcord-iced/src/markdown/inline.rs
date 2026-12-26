//! A block's text read into runs as Discord's client reads it: whole
//! tokens, from left to right, each found by what opens and closes it
//! wherever it stands, so styles work inside words and what doesn't close
//! shows as typed.

use std::ops::Range;

use backcord_core::{
    blocks,
    chat::CustomEmoji,
    links::{self, LEAVE},
    mention::{self, Mentioned, Target},
    spoiler,
};

use super::{Run, could_be_emoji, covered_emoji, emoji_at};

/// How deep styles nest before the rest is text: nothing shows more.
const DEEPEST: u8 = 16;
/// How deep lists nest, as Discord's client reads them.
const DEEPEST_LIST: usize = 11;
/// Shows whole, for all its backslash, as in Discord's client.
const SHRUG: &str = r"¯\_(ツ)_/¯";

/// Reads one block's text.
pub(super) struct Reader<'a> {
    pub text: &'a str,
    /// Its mentions, by where each starts in it, in order.
    pub mentions: Vec<(usize, &'a Mentioned)>,
    /// The message's custom emoji, by the names it has them by.
    pub emoji: &'a [CustomEmoji],
    /// The colour of a mention without one.
    pub link_color: u32,
    /// The message its spoilers are of.
    pub item: &'a str,
    pub revealed: &'a dyn Fn(usize) -> bool,
    /// The message's spoilers read so far, those of earlier blocks too.
    pub spoilers: usize,
    /// Whether its lines may be a list's: a heading's aren't.
    pub lists: bool,
    /// From where on no `~~`, and no `||`, closes in the range being read:
    /// looked for once, not again for each that opens after it, which a
    /// message of nothing but those made of its whole length each time.
    pub unclosed: std::cell::Cell<[Option<usize>; 2]>,
}

/// What the text being read is in.
#[derive(Clone, Default)]
struct Style {
    bold: bool,
    italic: bool,
    strike: bool,
    underline: bool,
    /// Where it leads: a masked link's address, or its covered spoiler's.
    link: Option<String>,
    /// In a covered spoiler.
    hidden: bool,
    /// In a masked link's text, where addresses and escapes are text.
    label: bool,
}

#[derive(Clone, Copy)]
enum Mark {
    Bold,
    Italic,
    Strike,
    Underline,
}

enum Token {
    /// Text whose marks open nothing.
    Text,
    /// Text that shows as typed, no emoji's name in it read.
    Raw(Range<usize>),
    /// By its index among the mentions.
    Mention(usize),
    /// Inline code, or a fenced block that a style or spoiler holds.
    Code(Range<usize>, bool),
    Styled(Range<usize>, Mark),
    Spoiler(Range<usize>),
    /// A web address, or a masked link's text and where it leads.
    Address(Range<usize>),
    Masked(Range<usize>, String),
}

/// What a token holds, and where it ends.
type Held = (Range<usize>, usize);

impl Reader<'_> {
    /// The runs of `range` of the text.
    pub fn runs(&mut self, range: Range<usize>) -> Vec<Run> {
        let mut runs = Vec::new();
        self.read(range, &Style::default(), 0, &mut runs);
        runs
    }

    fn read(&mut self, range: Range<usize>, style: &Style, depth: u8, runs: &mut Vec<Run>) {
        let text = self.text;
        let end = range.end;
        let mut at = range.start;
        // Where the text no token has taken yet starts.
        let mut from = at;
        // What closes is told by where the range ends, so each has its own.
        let around = self.unclosed.take();
        while at < end && depth < DEEPEST {
            if depth == 0
                && self.lists
                && (at == 0 || text.as_bytes()[at - 1] == b'\n')
                && bullet(text, at).is_some()
            {
                push(runs, style, &text[from..at], false);
                at = self.list(at, style, runs);
                from = at;
                continue;
            }
            let Some((token, next)) = self.token(at, end, style.label) else {
                at += text[at..].chars().next().map_or(1, char::len_utf8);
                continue;
            };
            if !matches!(token, Token::Text) {
                push(runs, style, &text[from..at], false);
                self.draw(token, style, depth, runs);
                from = next;
            }
            at = next;
        }
        self.unclosed.set(around);
        push(runs, style, &text[from..end], false);
    }

    /// The token at `at` of the text up to `end`, and where it ends. In a
    /// masked link's `label` only styles, code and spoilers are.
    fn token(&self, at: usize, end: usize, label: bool) -> Option<(Token, usize)> {
        if let Some(index) = self.mention(at) {
            let next = at + self.mentions[index].1.text.len();
            return (next <= end).then_some((Token::Mention(index), next));
        }
        let text = &self.text[..end];
        let rest = &text[at..];
        let styled = |mark: Mark| move |(range, end): Held| (Token::Styled(range, mark), end);
        // Of two that open here the longer is meant, the italics on a tie.
        let longer =
            |italic: Option<(Token, usize)>, other: Option<(Token, usize)>| match (italic, other) {
                (Some(italic), Some(other)) if other.1 > italic.1 => Some(other),
                (italic, other) => italic.or(other),
            };
        match rest.as_bytes()[0] {
            b':' => self
                .name_length(rest)
                .map(|length| (Token::Text, at + length)),
            b'*' => longer(
                self.stars(at, end).map(styled(Mark::Italic)),
                self.pair(at, end, "**", true, Some(b'*'))
                    .map(styled(Mark::Bold)),
            ),
            b'_' => longer(
                self.underscores(at, end).map(styled(Mark::Italic)),
                self.pair(at, end, "__", true, Some(b'_'))
                    .map(styled(Mark::Underline)),
            ),
            b'~' => self
                .pair(at, end, "~~", false, Some(b'_'))
                .map(styled(Mark::Strike)),
            b'|' => self
                .pair(at, end, "||", false, None)
                .map(|(range, end)| (Token::Spoiler(range), end)),
            b'`' => blocks::fence(text, at)
                .map(|(range, end)| (Token::Code(range, true), end))
                .or_else(|| {
                    blocks::code_span(text, at).map(|(range, end)| (Token::Code(range, false), end))
                })
                // Backticks that open nothing are read past together.
                .or_else(|| Some((Token::Text, blocks::past_code(text, at)))),
            _ if label => None,
            b'\\' => {
                let escaped = &rest[1..];
                let next = escaped.chars().next()?;
                if next.is_ascii_alphanumeric() || next.is_whitespace() {
                    return None;
                }
                // An emoji goes whole.
                let length = backcord_core::emoji::tag_length(escaped)
                    .or_else(|| {
                        could_be_emoji(next)
                            .then(|| emoji_at(escaped))
                            .filter(|&length| length > 0)
                    })
                    .unwrap_or(next.len_utf8());
                Some((Token::Raw(at + 1..at + 1 + length), at + 1 + length))
            }
            b'[' => {
                let link = links::masked_link(text, at)?;
                // Someone's name is no link's text; a time may be.
                let names = self.mentions.iter().any(|(place, mention)| {
                    link.label.contains(place)
                        && !matches!(mention.target, Target::Time { .. } | Target::Tag(_))
                });
                let token = if names || !link.links(text) {
                    Token::Raw(at..link.end)
                } else {
                    Token::Masked(link.label, link.address)
                };
                Some((token, link.end))
            }
            b'<' if rest
                .get(1..5)
                .is_some_and(|scheme| scheme.eq_ignore_ascii_case("http")) =>
            {
                // An address that asks for no embed, without its brackets.
                let close = rest.find(|c: char| c == '>' || c.is_whitespace())?;
                let address = at + 1..at + close;
                (rest[close..].starts_with('>') && links::openable(&text[address.clone()]))
                    .then_some((Token::Address(address), at + close + 1))
            }
            b'h' | b's' => {
                // A mention's tag ended the address as it was sent.
                let bound = self
                    .mentions
                    .iter()
                    .find(|(place, mention)| *place > at && mention.target != Target::Everyone)
                    .map_or(end, |(place, _)| end.min(*place));
                let next = at + links::address_at(&text[at..bound])?;
                let token = if links::openable(&text[at..next]) {
                    Token::Address(at..next)
                } else {
                    Token::Raw(at..next)
                };
                Some((token, next))
            }
            _ => rest
                .starts_with(SHRUG)
                .then(|| (Token::Raw(at..at + SHRUG.len()), at + SHRUG.len())),
        }
    }

    fn draw(&mut self, token: Token, style: &Style, depth: u8, runs: &mut Vec<Run>) {
        let text = self.text;
        let mut inner = style.clone();
        let range = match token {
            Token::Text => return,
            Token::Raw(range) => return push(runs, style, &text[range], true),
            Token::Mention(index) => return self.name(index, style, runs),
            Token::Code(range, block) => {
                // A block has lines of its own: only text next to it needs a
                // break made.
                let after = text[range.end..]
                    .trim_start_matches('\n')
                    .trim_start_matches('`');
                let beside = after.starts_with(|c: char| !"\n|*_~".contains(c));
                if block && runs.last().is_some_and(|last| !last.text.ends_with('\n')) {
                    push(runs, style, "\n", false);
                }
                push_run(runs, style, &text[range], |run| run.code = true);
                if block && beside {
                    push(runs, style, "\n", false);
                }
                return;
            }
            Token::Address(range) => {
                let address = text[range.clone()].to_owned();
                return push_run(runs, style, &text[range], |run| {
                    run.link.get_or_insert(address);
                });
            }
            Token::Masked(range, address) => {
                inner.label = true;
                if !inner.hidden {
                    let shown = text[range.clone()].trim_matches(['*', '_', '~', '`']);
                    inner.link = Some(if links::shows(shown, &address) {
                        address
                    } else {
                        format!("{LEAVE}{address}")
                    });
                }
                range
            }
            Token::Spoiler(range) => {
                let index = self.spoilers;
                self.spoilers += 1;
                if !inner.hidden && !(self.revealed)(index) {
                    inner.hidden = true;
                    inner.link = Some(spoiler::link(self.item, index));
                    let covers = format!("||{}||", &text[range.clone()]);
                    let first = runs.len();
                    self.read(range, &inner, depth + 1, runs);
                    if let Some(run) = runs.get_mut(first) {
                        run.covers = Some(covers.into());
                    }
                    return;
                }
                range
            }
            Token::Styled(range, mark) => {
                match mark {
                    Mark::Bold => inner.bold = true,
                    Mark::Italic => inner.italic = true,
                    Mark::Strike => inner.strike = true,
                    Mark::Underline => inner.underline = true,
                }
                range
            }
        };
        self.read(range, &inner, depth + 1, runs);
    }

    /// A mention by its name, in its colour, or a time as it reads now.
    fn name(&self, index: usize, style: &Style, runs: &mut Vec<Run>) {
        let mention = self.mentions[index].1;
        // A tag that names nothing here is only its text, but one of the
        // server's own pages, which opens. A game's is its tag again for
        // Game Mentions, which names it.
        if let Target::Tag(tag) = &mention.target
            && mention::page(tag).is_none()
        {
            let game = tag.starts_with("<@$") && crate::game_mentions::on();
            let text = if game { tag } else { &mention.text };
            return push(runs, style, text, true);
        }
        let (text, color) = match &mention.target {
            Target::Time { seconds, style } => {
                (backcord_core::clock::timestamp(*seconds, *style), None)
            }
            Target::Channel(_) => (
                mention::without_escapes(&mention.text),
                Some(mention.color.unwrap_or(self.link_color)),
            ),
            _ => (
                mention.text.clone(),
                Some(mention.color.unwrap_or(self.link_color)),
            ),
        };
        push_run(runs, style, &text, |run| {
            run.raw = true;
            run.color = color.map(|color| color & 0xff_ffff);
            run.link
                .get_or_insert_with(|| mention::link(&mention.target));
        });
    }

    /// The mention that starts at `at`.
    fn mention(&self, at: usize) -> Option<usize> {
        self.mentions
            .binary_search_by_key(&at, |(place, _)| *place)
            .ok()
    }

    /// How long the emoji's name at the start of `text` is: one of the
    /// message's custom ones, or what reads as a name.
    fn name_length(&self, text: &str) -> Option<usize> {
        self.emoji
            .iter()
            .map(|emoji| emoji.text.as_str())
            .find(|name| !name.is_empty() && text.starts_with(name))
            .map(str::len)
            .or_else(|| name_length(text))
    }

    /// Past the character at `at`, with the one its backslash escapes when
    /// `escapes`; past a whole mention or emoji's name, whose marks aren't
    /// Markdown's.
    fn past(&self, at: usize, end: usize, escapes: bool) -> Option<usize> {
        let rest = &self.text[at..end];
        let first = rest.chars().next()?;
        let next = if let Some(index) = self.mention(at) {
            at + self.mentions[index].1.text.len()
        } else if escapes && first == '\\' {
            at + 1 + rest[1..].chars().next()?.len_utf8()
        } else if first == ':' {
            at + self.name_length(rest).unwrap_or(1)
        } else {
            at + first.len_utf8()
        };
        (next <= end).then_some(next)
    }

    /// What two of `mark`, at `at` and after, hold: at least a character. The
    /// one that closes isn't followed by `not`.
    fn pair(
        &self,
        at: usize,
        end: usize,
        mark: &str,
        escapes: bool,
        not: Option<u8>,
    ) -> Option<Held> {
        if !self.text[at..end].starts_with(mark) {
            return None;
        }
        let start = at + mark.len();
        // Marks a backslash may escape are read past otherwise than here.
        let kept = match mark {
            "~~" => Some(0),
            "||" => Some(1),
            _ => None,
        };
        let mut unclosed = self.unclosed.get();
        if kept.is_some_and(|kept| unclosed[kept].is_some_and(|from| from <= start)) {
            return None;
        }
        let mut at = start;
        while at < end {
            let rest = &self.text[at..end];
            if at > start
                && rest.starts_with(mark)
                && (not.is_none() || rest.as_bytes().get(mark.len()).copied() != not)
            {
                return Some((start..at, at + mark.len()));
            }
            let Some(next) = self.past(at, end, escapes) else {
                break;
            };
            at = next;
        }
        if let Some(kept) = kept {
            unclosed[kept] = Some(start);
            self.unclosed.set(unclosed);
        }
        None
    }

    /// The italics that the star at `at` opens: not before a space, and closed
    /// by a star alone, one or two spaces before which don't show.
    fn stars(&self, at: usize, end: usize) -> Option<Held> {
        let start = at + 1;
        let mut at = start;
        while at < end {
            let rest = &self.text[at..end];
            if rest.starts_with("**") {
                at += 2;
                continue;
            }
            if rest.starts_with('*') {
                return (at > start).then_some((start..at, at + 1));
            }
            let after = rest.trim_start();
            let spaces = rest.len() - after.len();
            if spaces > 0 {
                if at == start || after.is_empty() {
                    return None;
                }
                if after.starts_with('*') && !after.starts_with("**") {
                    return matches!(&rest[..spaces], " " | "  ")
                        .then_some((start..at, at + spaces + 1));
                }
                at += spaces;
                continue;
            }
            at = self.past(at, end, true)?;
        }
        None
    }

    /// The italics that the underscore at `at` opens, closed by one that ends
    /// a word.
    fn underscores(&self, at: usize, end: usize) -> Option<Held> {
        let start = at + 1;
        let mut at = start;
        while at < end {
            let rest = &self.text[at..end];
            if let Some(after) = rest.strip_prefix('_') {
                let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
                if at > start && !after.starts_with(word) {
                    return Some((start..at, at + 1));
                }
                if !after.starts_with('_') {
                    return None;
                }
                at += 2;
                continue;
            }
            at = self.past(at, end, true)?;
        }
        None
    }

    /// Reads the list whose first line starts at `at`, and gives where it ends:
    /// at a line that neither starts with a space nor is another of its
    /// items. Two spaces more nest an item. A list is numbered, or not, as its
    /// first item is.
    fn list(&mut self, mut at: usize, style: &Style, runs: &mut Vec<Run>) -> usize {
        let text = self.text;
        // Each list open: its items' indent, and its next number.
        let mut levels: Vec<(usize, Option<u64>)> = Vec::new();
        let mut first = true;
        while let Some(item) = bullet(text, at) {
            while levels.len() > 1 && levels.last().is_some_and(|last| item.indent < last.0) {
                levels.pop();
            }
            match levels.last() {
                Some((indent, _)) if item.indent < *indent => break,
                Some((indent, _)) if item.indent < *indent + 2 || levels.len() >= DEEPEST_LIST => {}
                _ => levels.push((item.indent, item.number)),
            }
            let depth = levels.len() - 1;
            let marker = match levels.last_mut() {
                Some((_, Some(number))) => {
                    *number += 1;
                    format!("{}. ", *number - 1)
                }
                _ if depth > 0 => "◦ ".to_owned(),
                _ => "• ".to_owned(),
            };
            if !first {
                push(runs, style, "\n", false);
            }
            first = false;
            push(
                runs,
                style,
                &format!("{}{marker}", "    ".repeat(depth)),
                false,
            );
            // Its text goes on over the lines that start with a space.
            let mut end = item.text;
            loop {
                end += text[end..].find('\n').unwrap_or(text.len() - end);
                let next = end + 1;
                if !text[end..].starts_with("\n ") || bullet(text, next).is_some() {
                    break;
                }
                end = next;
            }
            self.read(item.text..end, style, 1, runs);
            at = end;
            if end == text.len() || bullet(text, end + 1).is_none() {
                break;
            }
            at = end + 1;
        }
        // The line break before a line of another list is text.
        if at > 0 && at < text.len() && text.as_bytes()[at] != b'\n' {
            at -= 1;
        }
        at
    }
}

/// A list's item: the spaces before its marker, its number, and where its
/// text starts.
struct Bullet {
    indent: usize,
    number: Option<u64>,
    text: usize,
}

/// The item on the line at `at`: `-`, `*` or a number and a dot, then a space
/// and its text.
fn bullet(text: &str, at: usize) -> Option<Bullet> {
    let line = &text[at..];
    let marked = line.trim_start_matches(' ');
    let digits = marked.bytes().take_while(u8::is_ascii_digit).count();
    let (after, number) = if digits > 0 {
        let number = marked[..digits].parse().unwrap_or(u64::MAX);
        (
            marked[digits..].strip_prefix('.')?,
            Some(number.clamp(1, 1_000_000_000)),
        )
    } else {
        (marked.strip_prefix(['-', '*'])?, None)
    };
    let item = after.trim_start_matches(' ');
    (item.len() < after.len() && !item.is_empty()).then(|| Bullet {
        indent: line.len() - marked.len(),
        number,
        text: text.len() - item.len(),
    })
}

/// How long the emoji's name at the start of `text` is, such as `:sob:` or
/// `:pog~1:`: its underscores aren't Markdown's. One between two of them is
/// likelier italics.
fn name_length(text: &str) -> Option<usize> {
    let inner = &text[1..];
    let length =
        inner.find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-')))?;
    let name = &inner[..length];
    let mut after = &inner[length..];
    if let Some(place) = after.strip_prefix('~') {
        after = place.trim_start_matches(|c: char| c.is_ascii_digit());
        if after.len() == place.len() {
            return None;
        }
    }
    let after = after.strip_prefix(':')?;
    (!name.is_empty()
        && !(name.starts_with('_') && name.ends_with('_'))
        // An address after a colon.
        && !after.starts_with("//"))
    .then(|| text.len() - after.len())
}

/// Adds `text` in `style`: as typed when `raw`, so no emoji's name in it is
/// read.
fn push(runs: &mut Vec<Run>, style: &Style, text: &str, raw: bool) {
    push_run(runs, style, text, |run| {
        run.raw = raw && (text.contains(':') || !text.is_ascii());
    });
}

/// Adds `text` in `style` with what `more` makes of its run, to the last run
/// when they show alike. In a covered spoiler all is its cover.
fn push_run(runs: &mut Vec<Run>, style: &Style, text: &str, more: impl FnOnce(&mut Run)) {
    if text.is_empty() {
        return;
    }
    let mut run = Run {
        bold: style.bold,
        italic: style.italic,
        strike: style.strike,
        underline: style.underline,
        link: style.link.clone(),
        ..Run::default()
    };
    more(&mut run);
    if style.hidden {
        run = Run {
            bold: run.bold,
            italic: run.italic,
            code: run.code,
            link: style.link.clone(),
            hidden: true,
            text: covered_emoji(text),
            ..Run::default()
        };
    } else {
        text.clone_into(&mut run.text);
    }
    match runs.last_mut() {
        Some(last) if last.same_style(&run) => last.text.push_str(&run.text),
        _ => runs.push(run),
    }
}
