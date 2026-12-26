//! JSON Tree (`settings/pages/compose_extras_page.rs`): a message's ```json blocks
//! as a tree under it. An object or a list folds and unfolds at a click:
//! the outermost starts unfolded and those inside it folded. What's been
//! clicked is the window's, until BACKCORD closes.

use std::{cell::RefCell, collections::HashSet};

use backcord_core::chat::ChatMessage;
use iced::{
    Alignment, Element, Font, Length, Padding,
    widget::{Space, column, container, mouse_area, row, text},
};
use serde_json::Value;

use crate::widgets::press::ByKeys as _;
use crate::{
    app::Message,
    highlight::Tint,
    pictures::Icon,
    settings::compose_extras_page::{ComposeExtras, is_on},
};

/// The most blocks of a message shown as trees, the most rows of one, and
/// the most letters of a string.
const BLOCKS: usize = 3;
const ROWS: usize = 300;
const LETTERS: usize = 160;
/// How far each level is set in.
const INDENT: f32 = 16.0;

thread_local! {
    /// The objects and lists clicked: each is the other way from how it
    /// starts. By message, block and path.
    static FLIPPED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

/// A click on an object or a list: folded if it showed, shown if folded.
pub fn toggle(key: String) {
    FLIPPED.with_borrow_mut(|flipped| {
        if !flipped.remove(&key) {
            // Kept small: what was clicked long ago starts over.
            if flipped.len() >= 2000 {
                flipped.clear();
            }
            flipped.insert(key);
        }
    });
}

/// What the ```json blocks of `body` hold, in order.
pub fn blocks(body: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = body;
    while let Some(start) = rest.find("```") {
        let inside = &rest[start + 3..];
        let Some(end) = inside.find("```") else {
            break;
        };
        let block = &inside[..end];
        let (language, code) = block.split_once('\n').unwrap_or(("", block));
        if language.trim().eq_ignore_ascii_case("json") && !code.trim().is_empty() {
            found.push(code);
        }
        rest = &inside[end + 3..];
    }
    found
}

/// What a row of the tree says after its key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    /// An object or a list unfolded: its bracket.
    Open(char),
    /// One folded: its brackets and how much it holds.
    Folded(String),
    /// A value, and what colours it.
    Leaf(String, Option<Tint>),
    /// The bracket that closes one unfolded.
    Close(char),
    /// Rows left out past the most shown.
    More,
}

/// A row of the tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub depth: usize,
    /// An object's key, or a list's place.
    pub key: Option<String>,
    pub said: Said,
    /// For an object or a list, what a click on it toggles.
    pub path: Option<String>,
}

/// The tree of `value` as rows, with `flipped` saying which objects and
/// lists were clicked; `base` names the block.
pub fn rows(value: &Value, base: &str, flipped: &HashSet<String>) -> Vec<Row> {
    let mut out = Vec::new();
    walk(value, base, flipped, 0, None, &mut out);
    out
}

fn walk(
    value: &Value,
    path: &str,
    flipped: &HashSet<String>,
    depth: usize,
    key: Option<String>,
    out: &mut Vec<Row>,
) {
    if out.len() >= ROWS {
        if out.last().is_some_and(|row| row.said != Said::More) {
            out.push(Row {
                depth,
                key: None,
                said: Said::More,
                path: None,
            });
        }
        return;
    }
    let (open, close, count) = match value {
        Value::Object(map) => ('{', '}', map.len()),
        Value::Array(list) => ('[', ']', list.len()),
        leaf => {
            let said = match leaf {
                Value::String(words) => {
                    let mut shown: String = words.chars().take(LETTERS).collect();
                    if shown.len() < words.len() {
                        shown.push('…');
                    }
                    Said::Leaf(format!("{shown:?}"), Some(Tint::String))
                }
                Value::Null => Said::Leaf("null".into(), Some(Tint::Literal)),
                other => Said::Leaf(other.to_string(), Some(Tint::Literal)),
            };
            out.push(Row {
                depth,
                key,
                said,
                path: None,
            });
            return;
        }
    };
    if count == 0 {
        out.push(Row {
            depth,
            key,
            said: Said::Leaf(format!("{open}{close}"), None),
            path: None,
        });
        return;
    }
    // The outermost starts unfolded, the rest folded; a click flips it.
    let shown = (depth == 0) != flipped.contains(path);
    if !shown {
        let holds = match (value, count) {
            (Value::Object(_), 1) => "1 key".to_owned(),
            (Value::Object(_), count) => format!("{count} keys"),
            (_, 1) => "1 item".to_owned(),
            (_, count) => format!("{count} items"),
        };
        out.push(Row {
            depth,
            key,
            said: Said::Folded(format!("{open}…{close} {holds}")),
            path: Some(path.to_owned()),
        });
        return;
    }
    out.push(Row {
        depth,
        key,
        said: Said::Open(open),
        path: Some(path.to_owned()),
    });
    match value {
        Value::Object(map) => {
            for (key, inner) in map {
                let path = format!("{path}/{key}");
                walk(
                    inner,
                    &path,
                    flipped,
                    depth + 1,
                    Some(format!("{key:?}")),
                    out,
                );
            }
        }
        Value::Array(list) => {
            for (place, inner) in list.iter().enumerate() {
                let path = format!("{path}/{place}");
                walk(
                    inner,
                    &path,
                    flipped,
                    depth + 1,
                    Some(place.to_string()),
                    out,
                );
            }
        }
        _ => {}
    }
    out.push(Row {
        depth,
        key: None,
        said: Said::Close(close),
        path: None,
    });
}

/// The trees under `message`, while JSON Tree is on: one for each of its
/// ```json blocks that is JSON.
pub fn under<'a>(ctx: crate::ctx::Ctx<'a>, message: &'a ChatMessage) -> Vec<Element<'a, Message>> {
    if !is_on(&ctx.layout.prefs, ComposeExtras::JsonTree) || !message.body.contains("```") {
        return Vec::new();
    }
    let theme = ctx.look.theme;
    let mut trees = Vec::new();
    for (place, block) in blocks(&message.body).into_iter().take(BLOCKS).enumerate() {
        let Ok(value) = serde_json::from_str::<Value>(block) else {
            continue;
        };
        let base = format!("{}#{place}", message.item);
        let rows = FLIPPED.with_borrow(|flipped| rows(&value, &base, flipped));
        let mut lines = column![].spacing(1);
        for shown in rows {
            let mut line = row![Space::new().width(shown.depth as f32 * INDENT)]
                .spacing(4)
                .align_y(Alignment::Center);
            let folds = shown.path.is_some();
            line = line.push(if folds {
                let icon = if matches!(shown.said, Said::Open(_)) {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                };
                Element::from(ctx.look.glyph(icon, 12, theme.muted))
            } else {
                Space::new().width(12).into()
            });
            let named = shown.key.clone().unwrap_or_else(|| "JSON".to_owned());
            let word = |words: String, ink: iced::Color| {
                text(words)
                    .size(13)
                    .font(Font::MONOSPACE)
                    .color(ink)
                    .wrapping(text::Wrapping::WordOrGlyph)
            };
            if let Some(key) = shown.key {
                line = line.push(word(format!("{key}:"), Tint::Meta.color(theme)));
            }
            line = line.push(match shown.said {
                Said::Open(bracket) | Said::Close(bracket) => {
                    word(bracket.to_string(), theme.secondary)
                }
                Said::Folded(words) => word(words, theme.muted),
                Said::Leaf(words, tint) => word(
                    words,
                    tint.map_or(theme.secondary, |tint| tint.color(theme)),
                )
                .width(Length::Fill),
                Said::More => word("…".into(), theme.muted),
            });
            lines = lines.push(match shown.path {
                Some(path) => mouse_area(line)
                    .on_press(Message::ComposeExtras(
                        crate::compose_extras::Event::JsonToggle(path),
                    ))
                    .interaction(iced::mouse::Interaction::Pointer)
                    .by_keys(named, theme.text),
                None => line.into(),
            });
        }
        let ground = theme.sunken;
        trees.push(
            container(
                container(lines)
                    .padding(Padding::from([6, 10]))
                    .max_width(640)
                    .style(move |_| crate::style::rounded(ground, 6)),
            )
            .padding(Padding::ZERO.top(4))
            .into(),
        );
    }
    trees
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_json_blocks_alone() {
        let body = "look:\n```json\n{\"a\": 1}\n```\nand\n```rs\nfn x() {}\n```\n```JSON\n[1]\n```";
        assert_eq!(blocks(body), ["{\"a\": 1}\n", "[1]\n"]);
        assert!(blocks("```json\n{\"a\": 1}").is_empty(), "left open");
        assert!(blocks("no blocks").is_empty());
    }

    #[test]
    fn the_outermost_shows_and_those_inside_fold_until_clicked() {
        let value: Value =
            serde_json::from_str(r#"{"name": "x", "tags": ["a", "b"], "none": {}, "n": null}"#)
                .unwrap();
        let mut flipped = HashSet::new();
        let shown = rows(&value, "m#0", &flipped);
        let said: Vec<&Said> = shown.iter().map(|row| &row.said).collect();
        assert_eq!(said[0], &Said::Open('{'));
        assert!(said.contains(&&Said::Leaf("\"x\"".into(), Some(Tint::String))));
        assert!(said.contains(&&Said::Folded("[…] 2 items".into())));
        assert!(
            said.contains(&&Said::Leaf("{}".into(), None)),
            "an empty one has nothing to fold"
        );
        assert!(said.contains(&&Said::Leaf("null".into(), Some(Tint::Literal))));
        assert_eq!(said.last(), Some(&&Said::Close('}')));
        // A click on the list unfolds it; one on the outermost folds all.
        let list = shown
            .iter()
            .find(|row| matches!(row.said, Said::Folded(_)))
            .and_then(|row| row.path.clone())
            .unwrap();
        assert_eq!(list, "m#0/tags");
        flipped.insert(list);
        let shown = rows(&value, "m#0", &flipped);
        assert!(
            shown
                .iter()
                .any(|row| row.key.as_deref() == Some("1") && row.depth == 2)
        );
        flipped.insert("m#0".into());
        let shown = rows(&value, "m#0", &flipped);
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].said, Said::Folded("{…} 4 keys".into()));
    }

    #[test]
    fn a_long_list_stops_at_the_most_rows() {
        let value = Value::Array((0..1000).map(Value::from).collect());
        let shown = rows(&value, "m#0", &HashSet::new());
        assert!(shown.len() <= ROWS + 2);
        assert!(shown.iter().any(|row| row.said == Said::More));
    }
}
