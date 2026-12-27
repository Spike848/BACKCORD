//! What changed between two texts, word by word: Changed Words, Show Changes
//! and Compare (`message_changes.rs`) mark it. Links, mentions, emoji, and
//! each Chinese or Japanese character are one word each.

use std::ops::Range;

use backcord_iced_kit::elide::clusters;

/// What became of some words of the first text in the second.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Same,
    /// In the first text alone.
    Gone,
    /// In the second alone.
    Come,
}

/// The most work a comparison does, in pairs of words. Past it, what's
/// between the texts' common start and end is one change.
const MOST: usize = 250_000;

/// Whether `letter` goes on a word, with the marks written over it.
fn in_word(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_' || matches!(letter, '\u{300}'..='\u{36f}')
}

/// Whether `letter` is of a script written without spaces, where each
/// character is a word: Chinese, and Japanese with its kana.
fn alone(letter: char) -> bool {
    matches!(
        letter,
        '\u{3005}'..='\u{3007}'
            | '\u{3040}'..='\u{30ff}'
            | '\u{31f0}'..='\u{31ff}'
            | '\u{3400}'..='\u{4dbf}'
            | '\u{4e00}'..='\u{9fff}'
            | '\u{f900}'..='\u{faff}'
            | '\u{ff66}'..='\u{ff9f}'
            | '\u{20000}'..='\u{3ffff}'
    )
}

/// Whether `cluster`, one character as it's seen, goes on a word. A number's
/// emoji doesn't.
fn goes_on(cluster: &str) -> bool {
    cluster
        .chars()
        .next()
        .is_some_and(|first| in_word(first) && !alone(first))
        && !cluster.contains(['\u{fe0f}', '\u{20e3}'])
}

/// How long the word at the start of `text`, which isn't empty, is.
fn word(text: &str) -> usize {
    let first = text.chars().next().unwrap_or(' ');
    if first.is_whitespace() {
        return text
            .find(|letter: char| !letter.is_whitespace())
            .unwrap_or(text.len());
    }
    // A mention, a time or a custom emoji: `<@1>`, `<:name:2>`.
    if first == '<'
        && let Some(end) = text.find('>')
        && !text[..end].contains(char::is_whitespace)
    {
        return end + 1;
    }
    if text.starts_with("https://") || text.starts_with("http://") {
        return text.find(char::is_whitespace).unwrap_or(text.len());
    }
    let letters: usize = clusters(text)
        .take_while(|cluster| goes_on(cluster))
        .map(str::len)
        .sum();
    if letters > 0 {
        return letters;
    }
    // A sign, or an emoji with all that makes it.
    clusters(text).next().map_or(first.len_utf8(), str::len)
}

/// Where each word of `text` is: together they are all of it.
fn split(text: &str) -> Vec<Range<usize>> {
    let mut words = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let end = at + word(&text[at..]).max(1);
        words.push(at..end);
        at = end;
    }
    words
}

/// The words `old` and `new` have in common, in order, by their places.
fn common(old: &[&str], new: &[&str]) -> Vec<(usize, usize)> {
    if old.is_empty() || new.is_empty() || old.len().saturating_mul(new.len()) > MOST {
        return Vec::new();
    }
    // The most in common from each pair of places on.
    let wide = new.len() + 1;
    let mut most = vec![0_u32; (old.len() + 1) * wide];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            most[i * wide + j] = if old[i] == new[j] {
                most[(i + 1) * wide + j + 1] + 1
            } else {
                most[(i + 1) * wide + j].max(most[i * wide + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut pairs = Vec::new();
    while i < old.len() && j < new.len() {
        if old[i] == new[j] {
            pairs.push((i, j));
            i += 1;
            j += 1;
        } else if most[(i + 1) * wide + j] >= most[i * wide + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    pairs
}

/// What changed from `before` to `after`, in order: what went is before what
/// came in its place. The same and the gone parts together are `before`, the
/// same and the come ones `after`.
pub fn changes<'a>(before: &'a str, after: &'a str) -> Vec<(Change, &'a str)> {
    let (old_at, new_at) = (split(before), split(after));
    let old: Vec<&str> = old_at.iter().map(|at| &before[at.clone()]).collect();
    let new: Vec<&str> = new_at.iter().map(|at| &after[at.clone()]).collect();
    let start = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let end = old[start..]
        .iter()
        .rev()
        .zip(new[start..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let (old_end, new_end) = (old.len() - end, new.len() - end);
    let middle = common(&old[start..old_end], &new[start..new_end]);
    let pairs = (0..start)
        .map(|at| (at, at))
        .chain(middle.into_iter().map(|(i, j)| (i + start, j + start)))
        .chain((0..end).map(|at| (old_end + at, new_end + at)));
    // The words that stay, one run after another: its places and length.
    let mut runs: Vec<(usize, usize, usize)> = Vec::new();
    for (i, j) in pairs {
        match runs.last_mut() {
            Some((from, to, long)) if (*from + *long, *to + *long) == (i, j) => *long += 1,
            _ => runs.push((i, j, 1)),
        }
    }
    // A space alone between two changes is part of them: the words of each
    // read together.
    runs.retain(|&(i, j, long)| {
        let inside = (i, j) != (0, 0) && (i + long, j + long) != (old.len(), new.len());
        !(inside && old[i..i + long].iter().all(|word| word.trim().is_empty()))
    });
    let part = |text: &'a str, at: &[Range<usize>], from: usize, to: usize| -> &'a str {
        if from < to {
            &text[at[from].start..at[to - 1].end]
        } else {
            ""
        }
    };
    let mut parts = Vec::new();
    let (mut i, mut j) = (0, 0);
    for (from, to, long) in runs.into_iter().chain([(old.len(), new.len(), 0)]) {
        for (change, words) in [
            (Change::Gone, part(before, &old_at, i, from)),
            (Change::Come, part(after, &new_at, j, to)),
            (Change::Same, part(before, &old_at, from, from + long)),
        ] {
            if !words.is_empty() {
                parts.push((change, words));
            }
        }
        (i, j) = (from + long, to + long);
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::{Change::*, *};

    /// The parts make both texts again.
    fn whole(before: &str, after: &str) {
        let parts = changes(before, after);
        let side = |left_out: Change| -> String {
            parts
                .iter()
                .filter(|(change, _)| *change != left_out)
                .map(|(_, words)| *words)
                .collect()
        };
        assert_eq!(side(Come), before);
        assert_eq!(side(Gone), after);
    }

    #[test]
    fn only_the_words_that_changed_are_marked() {
        assert_eq!(
            changes("see you at five", "see you at six, ok"),
            [(Same, "see you at "), (Gone, "five"), (Come, "six, ok")]
        );
        assert_eq!(changes("same", "same"), [(Same, "same")]);
        assert_eq!(changes("", "new"), [(Come, "new")]);
        assert_eq!(changes("old", ""), [(Gone, "old")]);
        assert!(changes("", "").is_empty());
    }

    #[test]
    fn words_changed_side_by_side_read_together() {
        assert_eq!(
            changes("a red car", "a blue bike"),
            [(Same, "a "), (Gone, "red car"), (Come, "blue bike")]
        );
    }

    #[test]
    fn a_mention_a_link_and_an_emoji_are_one_word() {
        assert_eq!(
            changes("hi <@1> x", "hi <@2> x"),
            [(Same, "hi "), (Gone, "<@1>"), (Come, "<@2>"), (Same, " x")]
        );
        assert_eq!(
            changes("https://a.b/c?d=1", "https://a.b/c?d=2"),
            [(Gone, "https://a.b/c?d=1"), (Come, "https://a.b/c?d=2")]
        );
        let family = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}";
        assert_eq!(
            changes("\u{1f468}", family),
            [(Gone, "\u{1f468}"), (Come, family)]
        );
    }

    #[test]
    fn each_emoji_is_a_word_with_all_that_makes_it() {
        let italy = "\u{1f1ee}\u{1f1f9}";
        let france = "\u{1f1eb}\u{1f1f7}";
        let (light, dark) = ("\u{1f44d}\u{1f3fb}", "\u{1f44d}\u{1f3ff}");
        let (one, two) = ("1\u{fe0f}\u{20e3}", "2\u{fe0f}\u{20e3}");
        let heart = "\u{2764}\u{fe0f}";
        for (gone, come) in [(italy, france), (light, dark), (one, two), (heart, italy)] {
            // One beside it stays.
            assert_eq!(
                changes(&format!("{heart}{gone}"), &format!("{heart}{come}")),
                [(Same, heart), (Gone, gone), (Come, come)]
            );
        }
    }

    #[test]
    fn each_character_of_a_script_without_spaces_is_a_word() {
        assert_eq!(
            changes(
                "\u{6211}\u{559c}\u{6b22}\u{732b}",
                "\u{6211}\u{559c}\u{6b22}\u{72d7}"
            ),
            [
                (Same, "\u{6211}\u{559c}\u{6b22}"),
                (Gone, "\u{732b}"),
                (Come, "\u{72d7}")
            ]
        );
    }

    #[test]
    fn the_parts_make_both_texts_again() {
        for (before, after) in [
            ("perch\u{e9} no?", "perche\u{301} s\u{ec}!"),
            ("one\ntwo\nthree", "zero\none\nthree"),
            ("a b c d e", "e d c b a"),
            ("< not a tag >", "<not a tag>"),
            ("  ", " x "),
        ] {
            whole(before, after);
        }
    }

    /// Two long texts with nothing in common are one change, not a wait.
    #[test]
    fn very_long_texts_are_not_worked_on_without_end() {
        let old: String = (0..3000)
            .map(|at| format!("a{at} "))
            .collect::<Vec<_>>()
            .concat();
        let new: String = (0..3000)
            .map(|at| format!("b{at} "))
            .collect::<Vec<_>>()
            .concat();
        whole(&old, &new);
        assert!(changes(&old, &new).len() <= 3);
    }
}
