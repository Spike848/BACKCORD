//! Messages as plain text: snippets for lists, replies and notifications.

use super::*;

/// A Markdown body's pieces, for its plain text: `~~struck~~` loses its
/// marks as bold does, while a lone `~` is text in Discord, and a line of
/// subtext loses its `-# `. What Discord has no rule for shows as typed:
/// HTML's tags and entities, a rule's line (both whole lines come as
/// `Html`), and the shrug keeps its arm.
fn plain_pieces(markdown: &str) -> impl Iterator<Item = pulldown_cmark::Event<'_>> {
    use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
    let mut line_starts = true;
    Parser::new_ext(markdown, Options::ENABLE_STRIKETHROUGH)
        .into_offset_iter()
        .map(move |(event, at)| {
            let starts = line_starts;
            line_starts = matches!(
                event,
                Event::Start(Tag::Paragraph) | Event::SoftBreak | Event::HardBreak
            );
            match event {
                Event::Start(Tag::Strikethrough) | Event::End(TagEnd::Strikethrough)
                    if !markdown[at.start..].starts_with("~~") =>
                {
                    Event::Text("~".into())
                }
                Event::InlineHtml(part) => Event::Text(part),
                Event::Rule => Event::Html(markdown[at].trim_end().into()),
                // An entity's text is what it stands for: as typed instead.
                Event::Text(_)
                    if markdown[at.start..].starts_with('&')
                        && markdown[..at.end].ends_with(';') =>
                {
                    Event::Text(markdown[at].into())
                }
                Event::Text(part)
                    if markdown[..at.start].ends_with("¯\\")
                        && markdown[at.start..].starts_with("_(ツ)_/¯") =>
                {
                    Event::Text(format!("\\{part}").into())
                }
                Event::Text(part) if starts => match part.strip_prefix("-# ") {
                    Some(small) => Event::Text(small.to_owned().into()),
                    None => Event::Text(part),
                },
                event => event,
            }
        })
}

/// What stands for the underscores of a custom emoji's name while its
/// Markdown is read: a character no text has.
const HELD: char = '\u{fdd0}';

/// `markdown` with the underscores of each `:_name_:` held, which
/// CommonMark would read as italics and take away, the emoji's picture with
/// them. [`let_go`] gives them back.
fn held_names(markdown: &str) -> std::borrow::Cow<'_, str> {
    let mut held = String::new();
    // Where the text not copied yet starts.
    let mut from = 0;
    let mut at = 0;
    while let Some(found) = markdown[at..].find(':') {
        let start = at + found + 1;
        let rest = &markdown[start..];
        let length = rest
            .bytes()
            .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
            .count();
        let (name, after) = rest.split_at(length);
        // Another of its name is `:name~1:`.
        let close = after.strip_prefix('~').map_or(after, |place| {
            place.trim_start_matches(|c: char| c.is_ascii_digit())
        });
        if length < 2 || !close.starts_with(':') {
            at = start;
            continue;
        }
        if name.starts_with('_') || name.ends_with('_') {
            held.push_str(&markdown[from..start]);
            held.extend(name.chars().map(|c| if c == '_' { HELD } else { c }));
            from = start + length;
        }
        at = markdown.len() - close.len() + 1;
    }
    if from == 0 {
        return markdown.into();
    }
    held.push_str(&markdown[from..]);
    held.into()
}

/// What stands for the colon of a line such as `[news]: https://a.example`,
/// which CommonMark takes away whole as a link's definition.
const HELD_COLON: char = '\u{fdd1}';
/// What goes before a line of `-` or `=` alone under another, which
/// CommonMark takes away as a heading's line.
const HELD_LINE: char = '\u{fdd2}';

/// `markdown` with what CommonMark would take away held: its emoji's names
/// ([`held_names`]), and lines Discord shows as typed. [`let_go`] gives
/// them back.
fn held(markdown: &str) -> std::borrow::Cow<'_, str> {
    let names = held_names(markdown);
    let ruled = |line: &str| {
        let line = line.trim();
        !line.is_empty()
            && (line.bytes().all(|byte| byte == b'-') || line.bytes().all(|byte| byte == b'='))
    };
    if !names.contains("]:") && !names.split('\n').skip(1).any(ruled) {
        return names;
    }
    let mut out = String::with_capacity(names.len() + 8);
    let mut under = false;
    for (index, line) in names.split('\n').enumerate() {
        if index > 0 {
            out.push('\n');
        }
        if under && ruled(line) {
            out.push(HELD_LINE);
        }
        under = !line.trim().is_empty();
        for (part, piece) in line.split("]:").enumerate() {
            if part > 0 {
                out.push(']');
                out.push(HELD_COLON);
            }
            out.push_str(piece);
        }
    }
    out.into()
}

/// `text` with what [`held`] held.
fn let_go(text: String) -> String {
    if text.contains([HELD, HELD_COLON, HELD_LINE]) {
        text.replace(HELD, "_")
            .replace(HELD_COLON, ":")
            .replace(HELD_LINE, "")
    } else {
        text
    }
}

/// The first line of a Markdown body as plain text, for reply quotes.
pub fn plain_snippet(markdown: &str) -> String {
    let mut text = String::new();
    first_line(&held(markdown), |part, _| text.push_str(part));
    let_go(text)
}

/// A reply quote's first line as plain text, as [`plain_snippet`] has it,
/// and those of `emoji` its text shows: each whose `:name:` is in the line
/// out of code, which shows a name as text.
pub fn reply_snippet(markdown: &str, mut emoji: Vec<CustomEmoji>) -> (String, Vec<CustomEmoji>) {
    let mut text = String::new();
    // The line's text with each piece of code as a mark no name holds.
    let mut prose = String::new();
    first_line(&held(markdown), |part, code| {
        text.push_str(part);
        prose.push_str(if code { "\0" } else { part });
    });
    let (text, prose) = (let_go(text), let_go(prose));
    emoji.retain(|each| prose.contains(&each.text));
    (text, emoji)
}

/// Hands `each` the text of a Markdown body's first line, piece by piece,
/// and whether the piece is code.
fn first_line(markdown: &str, mut each: impl FnMut(&str, bool)) {
    use pulldown_cmark::{Event, Tag, TagEnd};
    let mut any = false;
    let mut in_code_block = false;
    for event in plain_pieces(markdown) {
        match event {
            Event::Start(Tag::CodeBlock(_)) => in_code_block = true,
            Event::End(TagEnd::CodeBlock) => in_code_block = false,
            _ => {}
        }
        match event {
            // A code block's text comes whole, newlines and all: only up to
            // its first newline is its first line.
            Event::Text(part) if in_code_block => {
                let (line, more) = match part.split_once('\n') {
                    Some((line, _)) => (line, true),
                    None => (&*part, false),
                };
                any |= !line.is_empty();
                each(line, false);
                if more && any {
                    break;
                }
            }
            Event::Text(part) => {
                any |= !part.is_empty();
                each(&part, false);
            }
            Event::Code(part) => {
                any |= !part.is_empty();
                each(&part, true);
            }
            // A line of its own.
            Event::Html(part) => {
                each(part.lines().next().unwrap_or_default(), false);
                break;
            }
            // Each block ends the line: a heading, a list item (or the
            // list nested in it) and a code block as much as a paragraph.
            Event::SoftBreak
            | Event::HardBreak
            | Event::End(
                TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::Item | TagEnd::CodeBlock,
            )
            | Event::Start(Tag::Item)
                if any =>
            {
                break;
            }
            _ => {}
        }
    }
}

/// A Markdown body as plain text for a notification: its paragraphs and list items on
/// lines of their own, cut at about 300 characters.
pub fn notification_text(markdown: &str) -> String {
    use pulldown_cmark::{Event, TagEnd};
    const LIMIT: usize = 300;
    let mut text = String::new();
    let markdown = held(markdown);
    for event in plain_pieces(&markdown) {
        match event {
            Event::Text(part) | Event::Code(part) => text.push_str(&part),
            Event::Html(line) => {
                text.push_str(line.trim_end());
                text.push('\n');
            }
            Event::SoftBreak
            | Event::HardBreak
            | Event::End(TagEnd::Paragraph | TagEnd::Item | TagEnd::Heading(_))
                if !text.is_empty() && !text.ends_with('\n') =>
            {
                text.push('\n');
            }
            _ => {}
        }
    }
    let text = let_go(text);
    let text = text.trim_end();
    match text.char_indices().nth(LIMIT) {
        Some((cut, _)) => format!("{}…", text[..cut].trim_end()),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CommonMark reads these lines as a link's definition or a heading's
    /// line, and a notification or a reply's quote had nothing of them.
    #[test]
    fn lines_only_commonmark_takes_away_stay() {
        for typed in [
            "[news]: https://a.example",
            "[news]: https://a.example\nmore",
            "Title\n---\nmore",
            "Title\n===",
        ] {
            assert_eq!(notification_text(typed), typed);
        }
        assert_eq!(
            plain_snippet("[a]: https://b.example"),
            "[a]: https://b.example"
        );
        assert_eq!(plain_snippet("**Title**\n---"), "Title");
        assert_eq!(notification_text(":_a_: [x]:_b_:"), ":_a_: [x]:_b_:");
    }
}
