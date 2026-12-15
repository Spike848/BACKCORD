//! Names as BACKCORD's searches compare them, and how well one matches.
//!
//! A name is *folded* once: its letters in their plain form and lower
//! case, so a name written in fancy letters (𝖊𝖒𝖆, ᴄᴇɴᴇʀᴇ, Ｅｍａ, 🅴🅼🅰)
//! matches `ema` or `cenere`, accents dropped (`josé` matches `jose`),
//! and whatever isn't a letter or a digit (dashes, emoji, the ꧁ ꧂ round a
//! decorated name) a single space between words. A search folds its query
//! the same way, then ranks a name as Discord's quick switcher does: the
//! whole name, its start, a word's start, within it, every word of the
//! query within it, its letters in order.

use std::ops::Range;

use unicode_normalization::char::{decompose_compatible, is_combining_mark};

/// How well a name matches, best first; each a score a ranking scales.
pub const EXACT: u32 = 10;
pub const PREFIX: u32 = 8;
pub const WORD: u32 = 6;
pub const WITHIN: u32 = 5;
/// The query's letters, one after another, across the name's spaces:
/// `coolguy` in "cool guy".
pub const JOINED: u32 = 4;
pub const WORDS: u32 = 3;
pub const LETTERS: u32 = 1;

/// `text` folded: see the module's documentation.
pub fn fold(text: &str) -> String {
    let mut folded = String::with_capacity(text.len());
    fold_into(text, &mut folded);
    folded
}

/// `text` folded into `out`, which is cleared first: a search over many
/// names reuses one buffer.
pub fn fold_into(text: &str, out: &mut String) {
    out.clear();
    // Plain ASCII, the most names: no table to look in.
    if text.is_ascii() {
        for byte in text.bytes() {
            push(char::from(byte.to_ascii_lowercase()), out);
        }
    } else {
        for letter in text.chars() {
            fold_char(letter, out);
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
}

/// One character of a name, folded onto the end of `out`.
fn fold_char(letter: char, out: &mut String) {
    decompose_compatible(letter, |part| {
        if is_combining_mark(part) {
            return;
        }
        for lower in part.to_lowercase() {
            match plain(lower) {
                Some(plain) => plain.chars().for_each(|letter| push(letter, out)),
                None => push(lower, out),
            }
        }
    });
}

/// A letter or digit as it is, anything else as one space between words.
fn push(letter: char, out: &mut String) {
    if letter.is_alphanumeric() {
        out.push(letter);
    } else if !out.is_empty() && !out.ends_with(' ') {
        out.push(' ');
    }
}

/// The plain letters for one that has no compatibility form: small
/// capitals, the enclosed letters of emoji fonts, and letters written as
/// one with a stroke.
fn plain(letter: char) -> Option<&'static str> {
    const ALPHABET: [&str; 26] = [
        "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r",
        "s", "t", "u", "v", "w", "x", "y", "z",
    ];
    let from = |first: u32| ALPHABET.get((u32::from(letter) - first) as usize).copied();
    Some(match letter {
        // 🅐 negative circled, 🅰 negative squared, 🄰 squared and 🇦
        // regional indicator letters.
        '\u{1F150}'..='\u{1F169}' => return from(0x1F150),
        '\u{1F170}'..='\u{1F189}' => return from(0x1F170),
        '\u{1F130}'..='\u{1F149}' => return from(0x1F130),
        '\u{1F1E6}'..='\u{1F1FF}' => return from(0x1F1E6),
        'ᴀ' => "a",
        'ʙ' => "b",
        'ᴄ' => "c",
        'ᴅ' => "d",
        'ᴇ' => "e",
        'ꜰ' => "f",
        'ɢ' => "g",
        'ʜ' => "h",
        'ɪ' | 'ı' => "i",
        'ᴊ' => "j",
        'ᴋ' => "k",
        'ʟ' | 'ł' => "l",
        'ᴍ' => "m",
        'ɴ' => "n",
        'ᴏ' | 'ø' => "o",
        'ᴘ' => "p",
        'ʀ' => "r",
        'ꜱ' => "s",
        'ᴛ' => "t",
        'ᴜ' => "u",
        'ᴠ' => "v",
        'ᴡ' => "w",
        'ʏ' => "y",
        'ᴢ' => "z",
        'đ' => "d",
        'ħ' => "h",
        'ß' => "ss",
        'æ' => "ae",
        'œ' => "oe",
        _ => return None,
    })
}

/// How well `name` matches `query`, both folded: one of the scores above,
/// or 0. An empty query matches every name as its start does.
pub fn score(name: &str, query: &str) -> u32 {
    if query.is_empty() {
        return PREFIX;
    }
    if name == query {
        return EXACT;
    }
    let mut best = 0;
    for (at, _) in name.match_indices(query) {
        if at == 0 {
            return PREFIX;
        }
        best = if name.as_bytes()[at - 1] == b' ' {
            WORD
        } else {
            best.max(WITHIN)
        };
        if best == WORD {
            break;
        }
    }
    if best > 0 {
        return best;
    }
    if name.contains(' ') && !query.contains(' ') && joined(name, query) {
        return JOINED;
    }
    if query.contains(' ') && query.split(' ').all(|word| name.contains(word)) {
        return WORDS;
    }
    if in_order(name, query) { LETTERS } else { 0 }
}

/// Whether a list's filter keeps `name`: `query` within it, across its
/// spaces, or each of its words within it; both folded. Unlike a search's
/// [`score`], letters scattered through the name don't count.
pub fn holds(name: &str, query: &str) -> bool {
    name.contains(query)
        || (name.contains(' ') && joined(name, query))
        || (query.contains(' ') && query.split(' ').all(|word| name.contains(word)))
}

/// `query` within `name` with the name's spaces left out.
fn joined(name: &str, query: &str) -> bool {
    joined_at(name, query).is_some()
}

/// Where `query` is within `name` with the name's spaces left out: from
/// its first letter to its last.
fn joined_at(name: &str, query: &str) -> Option<Range<usize>> {
    let first = query.chars().next()?;
    name.match_indices(first).find_map(|(at, _)| {
        let mut letters = name[at..]
            .char_indices()
            .filter(|(_, letter)| *letter != ' ');
        let mut end = at;
        for wanted in query.chars() {
            let (offset, letter) = letters.next()?;
            if letter != wanted {
                return None;
            }
            end = at + offset + letter.len_utf8();
        }
        Some(at..end)
    })
}

/// `query`'s letters all come in `name`, in order; its spaces count for
/// nothing.
pub fn in_order(name: &str, query: &str) -> bool {
    let mut letters = name.chars();
    query
        .chars()
        .filter(|letter| *letter != ' ')
        .all(|wanted| letters.any(|letter| letter == wanted))
}

/// Where `query` (folded) matches `name` as it's written, for showing it
/// lit: byte ranges of `name`, in order and apart, by the same rule
/// [`score`] goes by; none when it doesn't match.
pub fn marks(name: &str, query: &str) -> Vec<Range<usize>> {
    if query.is_empty() {
        return Vec::new();
    }
    // The name folded, and where each of its characters went.
    let mut folded = String::with_capacity(name.len());
    let mut pieces: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    for (at, letter) in name.char_indices() {
        let start = folded.len();
        fold_char(letter, &mut folded);
        pieces.push((at..at + letter.len_utf8(), start..folded.len()));
    }
    // A space at the end is folded away.
    let end = folded.trim_end().len();
    folded.truncate(end);
    let found: Vec<Range<usize>> = match score(&folded, query) {
        0 => return Vec::new(),
        EXACT | PREFIX => std::iter::once(0..query.len()).collect(),
        WORD | WITHIN => {
            let starts = folded.match_indices(query).map(|(at, _)| at);
            let at = starts
                .clone()
                .find(|at| *at == 0 || folded.as_bytes()[at - 1] == b' ')
                .or_else(|| folded.find(query))
                .unwrap_or(0);
            std::iter::once(at..at + query.len()).collect()
        }
        JOINED => joined_at(&folded, query).into_iter().collect(),
        WORDS => query
            .split(' ')
            .filter_map(|word| folded.find(word).map(|at| at..at + word.len()))
            .collect(),
        // Each letter on its own, the first that come.
        _ => {
            let mut found = Vec::new();
            let mut from = 0;
            for wanted in query.chars().filter(|letter| *letter != ' ') {
                let Some(at) = folded[from..].find(wanted) else {
                    break;
                };
                let at = from + at;
                found.push(at..at + wanted.len_utf8());
                from = at + wanted.len_utf8();
            }
            found
        }
    };
    // The name's characters whose folded letters any of those cover,
    // those next to each other as one.
    let mut lit: Vec<Range<usize>> = Vec::new();
    for (written, folded) in pieces {
        let covered = found
            .iter()
            .any(|range| folded.start < range.end && range.start < folded.end);
        if !covered {
            continue;
        }
        match lit.last_mut() {
            Some(last) if last.end == written.start => last.end = written.end,
            _ => lit.push(written),
        }
    }
    lit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fancy_letters_accents_and_case_fold_to_plain_ones() {
        assert_eq!(fold("ᴄᴇɴᴇʀᴇ"), "cenere");
        assert_eq!(fold("𝖊𝖒𝖆"), "ema");
        assert_eq!(fold("Ｅｍａ"), "ema");
        assert_eq!(fold("🅴🅼🅰"), "ema");
        assert_eq!(fold("🇪🇲🇦"), "ema");
        assert_eq!(fold("ⓔⓜⓐ"), "ema");
        assert_eq!(fold("José Ñandú"), "jose nandu");
        assert_eq!(fold("STRAßE Øre"), "strasse ore");
        assert_eq!(fold("꧁★Cenere★꧂"), "cenere");
        assert_eq!(fold("off-topic"), "off topic");
        assert_eq!(fold("  a  --  b  "), "a b");
        assert_eq!(fold("Привет"), "привет");
        assert_eq!(fold("日本語"), "日本語");
    }

    #[test]
    fn names_rank_whole_start_word_within_words_letters() {
        assert_eq!(score("general", "general"), EXACT);
        assert_eq!(score("general", "gen"), PREFIX);
        assert_eq!(score("off topic", "top"), WORD);
        assert_eq!(score("offtopic", "top"), WITHIN);
        assert_eq!(score("cool guy", "coolguy"), JOINED);
        assert_eq!(score("weekend plans", "plans week"), WORDS);
        assert_eq!(score("general", "gnl"), LETTERS);
        assert_eq!(score("general", "xyz"), 0);
        assert_eq!(score("general", ""), PREFIX);
        // Every kind of name, by a plain query.
        assert_eq!(score(&fold("ᴄᴇɴᴇʀᴇ"), "cenere"), EXACT);
        assert_eq!(score(&fold("꧁Cenere꧂ ✨"), "cen"), PREFIX);
        assert_eq!(score(&fold("Café Noir"), &fold("cafe")), PREFIX);
        const {
            assert!(EXACT > PREFIX && PREFIX > WORD && WORD > WITHIN && WITHIN > JOINED);
            assert!(JOINED > WORDS && WORDS > LETTERS);
        }
    }

    #[test]
    fn a_filter_keeps_names_holding_it_but_not_scattered_letters() {
        let holds = |name: &str, query: &str| holds(&fold(name), &fold(query));
        assert!(holds("ᴄᴇɴᴇʀᴇ ✨", "CENER"));
        assert!(holds("Mary-Ann", "ry an"));
        assert!(holds("Mary-Ann", "maryann"));
        assert!(holds("Ann, Bob, Zoë", "zoe ann"));
        assert!(holds("José", "jose"));
        assert!(!holds("general", "gnl"));
        assert!(holds("general", ""));
    }

    #[test]
    fn marks_light_what_matched_in_the_name_as_written() {
        let lit = |name: &str, query: &str| -> Vec<String> {
            marks(name, &fold(query))
                .into_iter()
                .map(|range| name[range].to_owned())
                .collect()
        };
        assert_eq!(lit("General", "gen"), ["Gen"]);
        assert_eq!(lit("off-topic", "top"), ["top"]);
        assert_eq!(lit("ᴄᴇɴᴇʀᴇ", "cen"), ["ᴄᴇɴ"]);
        assert_eq!(lit("José", "jose"), ["José"]);
        assert_eq!(lit("weekend plans", "plans week"), ["week", "plans"]);
        assert_eq!(lit("general", "gnl"), ["g", "n", "l"]);
        assert_eq!(lit("cool guy", "olgu"), ["ol gu"]);
        assert!(lit("general", "xyz").is_empty());
        assert!(lit("general", "").is_empty());
    }
}
