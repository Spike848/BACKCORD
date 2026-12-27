//! Discord's spoilers: text between a pair of `||`, hidden until clicked. Hidden,
//! a spoiler is a link to `backcord:spoiler/{item}/{index}`, which the message text
//! covers; clicking it reveals that one.

use std::ops::Range;

use crate::mention::Mentioned;

const LINK: &str = "backcord:spoiler/";

/// What a quote or notification shows for a spoiler.
pub const HIDDEN: &str = "(spoiler)";

/// The address a message's spoiler at `index` links to while hidden.
pub fn link(item: &str, index: usize) -> String {
    format!("{LINK}{item}/{index}")
}

/// The message item and spoiler index a clicked link reveals.
pub fn target(link: &str) -> Option<(&str, usize)> {
    let (item, index) = link.strip_prefix(LINK)?.rsplit_once('/')?;
    Some((item, index.parse().ok()?))
}

/// Discord Markdown with each spoiler replaced by [`HIDDEN`], for quotes and
/// notifications.
pub fn hide(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut last = 0;
    for span in spans(markdown) {
        out.push_str(&markdown[last..span.start]);
        out.push_str(HIDDEN);
        last = span.end;
    }
    out.push_str(&markdown[last..]);
    out
}

/// [`hide`], with `mentions`, whose places are `markdown`'s, at their places
/// in what it makes. Those in a spoiler are hidden with it.
pub fn hide_with(markdown: &str, mentions: &[Mentioned]) -> (String, Vec<Mentioned>) {
    let spans = spans(markdown);
    let moved = |at: usize| {
        let mut to = at;
        for span in spans.iter().take_while(|span| span.start <= at) {
            if at < span.end {
                return None;
            }
            to = to + HIDDEN.len() - span.len();
        }
        Some(to)
    };
    let mentions = mentions
        .iter()
        .map(|mention| Mentioned {
            at: mention.at.iter().filter_map(|&at| moved(at)).collect(),
            ..mention.clone()
        })
        .collect();
    (hide(markdown), mentions)
}

/// The byte ranges of the spoilers, each with its `||` pair, as Discord's
/// client finds them: the next `||` after at least a character closes one,
/// over blank lines and code in it too. A pair that opens inside code, or
/// after a backslash, isn't one.
pub(crate) fn spans(markdown: &str) -> Vec<Range<usize>> {
    let bytes = markdown.as_bytes();
    let mut spans = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'`' => index = crate::blocks::past_code(markdown, index),
            b'\\' => index += 2,
            b'|' if bytes.get(index + 1) == Some(&b'|') => {
                let from = index + 2;
                let first = markdown[from..].chars().next().map_or(0, char::len_utf8);
                let Some(length) = markdown[from + first..].find("||") else {
                    break;
                };
                let end = from + first + length + 2;
                spans.push(index..end);
                index = end;
            }
            _ => index += 1,
        }
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hidden_spoilers_link_names_it() {
        assert_eq!(target(&link("d:5", 1)), Some(("d:5", 1)));
        assert_eq!(target("backcord:user/2"), None);
        assert_eq!(hide("Spoiler: ||it was him||!"), "Spoiler: (spoiler)!");
    }

    #[test]
    fn mentions_keep_their_places_past_a_hidden_spoiler() {
        let text = "||a #x and more|| b #x ||c|| #x";
        let mention = Mentioned {
            text: "#x".into(),
            target: crate::mention::Target::Channel("discord:1:2".into()),
            color: None,
            at: text.match_indices("#x").map(|(at, _)| at).collect(),
        };
        let (hidden, mentions) = hide_with(text, &[mention]);
        assert_eq!(hidden, "(spoiler) b #x (spoiler) #x");
        let places: Vec<usize> = hidden.match_indices("#x").map(|(at, _)| at).collect();
        assert_eq!(mentions[0].at, places);
    }

    #[test]
    fn finds_what_discord_hides() {
        let found = |text: &str| -> Vec<String> {
            spans(text)
                .into_iter()
                .map(|span| text[span].to_owned())
                .collect()
        };
        for text in [
            "`a || b || c`",
            "```\n||x||\n```",
            "a |||| b",
            "one || alone",
            r"\||not\||",
        ] {
            assert!(found(text).is_empty(), "{text}");
        }
        assert_eq!(found("|| a\n\nb ||"), ["|| a\n\nb ||"]);
        assert_eq!(found("`||` ||x|| ``a`b``"), ["||x||"]);
        assert_eq!(found("||`a|| b`||"), ["||`a||"]);
        assert_eq!(found("|||é||"), ["|||é||"]);
        // A stray backtick opens no code.
        assert_eq!(found("it`s ||x||"), ["||x||"]);
    }
}
