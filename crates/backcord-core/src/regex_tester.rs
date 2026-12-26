//! Regex Tester's work: a pattern as a regex code block writes it, tried
//! on a text. The regex crate matches in time linear in the text, and
//! the compiled pattern's size is capped, so no pattern hangs or eats the
//! memory; the window still runs it off its own thread.

use regex::RegexBuilder;

/// The largest compiled pattern, in bytes.
const SIZE: usize = 1 << 20;
/// The most matches listed.
pub const MOST: usize = 50;

/// One match: where it starts, in characters, what it took, and its
/// groups after the whole, by number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub at: usize,
    pub whole: String,
    pub groups: Vec<Option<String>>,
}

/// Whether a code block's language asks for a pattern.
pub fn is_regex(language: &str) -> bool {
    ["regex", "regexp", "re"]
        .iter()
        .any(|name| language.eq_ignore_ascii_case(name))
}

/// A pattern as written: /abc/gi is abc with its flags, anything else is
/// the pattern itself.
pub fn written(block: &str) -> (&str, &str) {
    let block = block.trim_matches(['\n', '\r']);
    if let Some(rest) = block.strip_prefix('/')
        && let Some(end) = rest.rfind('/')
        && end > 0
        && rest[end + 1..]
            .bytes()
            .all(|flag| b"gimsuxyUd".contains(&flag))
    {
        return (&rest[..end], &rest[end + 1..]);
    }
    (block, "")
}

/// The block's pattern tried on text: its matches, up to [MOST], and how
/// many there are in all; or why the pattern can't be read.
pub fn test(block: &str, text: &str) -> Result<(Vec<Found>, usize), String> {
    let (pattern, flags) = written(block);
    let regex = RegexBuilder::new(pattern)
        .case_insensitive(flags.contains('i'))
        .multi_line(flags.contains('m'))
        .dot_matches_new_line(flags.contains('s'))
        .ignore_whitespace(flags.contains('x'))
        .swap_greed(flags.contains('U'))
        .size_limit(SIZE)
        .dfa_size_limit(SIZE)
        .build()
        .map_err(|error| match error {
            regex::Error::CompiledTooBig(_) => "The pattern is too large.".to_owned(),
            other => other
                .to_string()
                .lines()
                .last()
                .unwrap_or_default()
                .trim_start_matches("error: ")
                .to_owned(),
        })?;
    let mut found = Vec::new();
    let mut count = 0;
    for captures in regex.captures_iter(text) {
        count += 1;
        if found.len() == MOST {
            continue;
        }
        let Some(whole) = captures.get(0) else {
            continue;
        };
        found.push(Found {
            at: text[..whole.start()].chars().count(),
            whole: whole.as_str().to_owned(),
            groups: captures
                .iter()
                .skip(1)
                .map(|group| group.map(|group| group.as_str().to_owned()))
                .collect(),
        });
    }
    Ok((found, count))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pattern_is_read_with_or_without_slashes() {
        assert_eq!(written("\\d+\n"), ("\\d+", ""));
        assert_eq!(written("/a\\/b/gi"), ("a\\/b", "gi"));
        assert_eq!(written("/tmp/file"), ("/tmp/file", ""));
        assert!(is_regex("Regex") && is_regex("re") && !is_regex("rust"));
    }

    #[test]
    fn matches_come_with_their_groups_and_places() {
        let (found, count) = test("(\\d+)-(x)?", "è 12-x 7-").expect("a pattern");
        assert_eq!(count, 2);
        assert_eq!(found[0].at, 2);
        assert_eq!(found[0].whole, "12-x");
        assert_eq!(
            found[0].groups,
            [Some("12".to_owned()), Some("x".to_owned())]
        );
        assert_eq!(found[1].groups, [Some("7".to_owned()), None]);
        assert_eq!(test("/AB/i", "xab").expect("flags").1, 1);
        assert_eq!(test("a", "bbb").expect("none"), (Vec::new(), 0));
    }

    #[test]
    fn a_bad_or_huge_pattern_says_why() {
        assert!(test("(", "x").is_err());
        assert_eq!(
            test("(?:\\w{1000}){1000}", "x"),
            Err("The pattern is too large.".to_owned())
        );
    }
}
