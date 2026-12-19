//! The interface's Italian: every label the screens draw goes through
//! `tr`, which looks its English text up in the table beside this file
//! and gives back the Italian. A text with no entry stays as written.
//!
//! The language is chosen at run time ([`set_language`]): in English
//! both give the text back as written, so a view built after the switch
//! reads in the new language.
//!
//! Text made at run time (a count, a name, a time, an error the core or
//! Discord wrote) goes through [`t`]: an entry whose English has `{}` in
//! it is a template, matched against the whole text, each `{}` taking the
//! words in its place, which go into the Italian's `{}` in order, or by
//! number as `{0}`, `{1}`, each translated in turn.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

/// The interface's languages: English as written, and the table's Italian.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    English,
    Italian,
}

impl Language {
    /// In the order Settings lists them.
    pub const ALL: [Language; 2] = [Language::English, Language::Italian];

    /// Its locale code, as Discord's `locale` names it.
    pub fn code(self) -> &'static str {
        match self {
            Language::English => "en-US",
            Language::Italian => "it",
        }
    }

    /// The language of a locale code ("it", "it-IT", "it_IT.UTF-8"):
    /// Italian for Italian's, English for any other.
    pub fn of_code(code: &str) -> Language {
        let lowercase = code.to_ascii_lowercase();
        if lowercase == "it" || lowercase.starts_with("it-") || lowercase.starts_with("it_") {
            Language::Italian
        } else {
            Language::English
        }
    }

    /// The system's language: Italian on an Italian system, else English,
    /// whose words every label has.
    pub fn of_system() -> Language {
        sys_locale::get_locale().map_or(Language::English, |code| Language::of_code(&code))
    }

    /// Its name in itself, as Discord's language list shows it.
    pub fn native(self) -> &'static str {
        match self {
            Language::English => "English, US",
            Language::Italian => "Italiano",
        }
    }
}

/// The interface shows English rather than the table's Italian.
static ENGLISH: AtomicBool = AtomicBool::new(false);

/// Shows the interface in `language` from the next view on.
pub fn set_language(language: Language) {
    ENGLISH.store(language == Language::English, Ordering::Relaxed);
}

/// The language the interface shows: always English with the `english`
/// feature.
pub fn language() -> Language {
    if english() {
        Language::English
    } else {
        Language::Italian
    }
}

fn english() -> bool {
    cfg!(feature = "english") || ENGLISH.load(Ordering::Relaxed)
}

const TABLE: &str = include_str!("i18n.tsv");

fn table() -> &'static HashMap<&'static str, &'static str> {
    static TABLE_MAP: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    TABLE_MAP.get_or_init(|| {
        TABLE
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .collect()
    })
}

/// The table's templates: the English's pieces around its `{}`s, and the
/// Italian, longest English first, so the most specific matches first.
fn templates() -> &'static [(Vec<&'static str>, &'static str)] {
    static TEMPLATES: OnceLock<Vec<(Vec<&'static str>, &'static str)>> = OnceLock::new();
    TEMPLATES.get_or_init(|| {
        let mut templates: Vec<(Vec<&'static str>, &'static str)> = table()
            .iter()
            .filter(|(english, _)| english.contains("{}"))
            .map(|(english, italian)| (english.split("{}").collect(), *italian))
            .collect();
        templates.sort_by_key(|(pieces, _)| {
            std::cmp::Reverse(pieces.iter().map(|piece| piece.len()).sum::<usize>())
        });
        templates
    })
}

/// Whether the table has an Italian line for `english`, whatever language
/// shows: for the test that every `tr` label has one.
pub fn known(english: &str) -> bool {
    table().contains_key(english)
}

/// The Italian for an English label, or the label itself when unknown, in
/// English, or with the `english` feature, as the window's tests build it.
pub fn tr(english: &'static str) -> &'static str {
    if self::english() {
        return english;
    }
    table().get(english).copied().unwrap_or(english)
}

/// The Italian for any English text, by the table's entry for it or a
/// template it fits; the text as it is when none does, in English, or
/// with the `english` feature.
pub fn t(english: impl AsRef<str> + Into<String>) -> String {
    // In English the text goes as it came: a `String` made for it moves
    // rather than being copied.
    if self::english() || english.as_ref().is_empty() {
        return english.into();
    }
    let english = english.as_ref();
    // Two generations: past 10,000 the older goes, and what was asked
    // since stays, rather than every translation going at once.
    static KNOWN: OnceLock<Mutex<[HashMap<String, String>; 2]>> = OnceLock::new();
    let known = KNOWN.get_or_init(Mutex::default);
    if let Ok(mut known) = known.lock() {
        if let Some(italian) = known[0].get(english) {
            return italian.clone();
        }
        if let Some(italian) = known[1].remove(english) {
            known[0].insert(english.to_owned(), italian.clone());
            return italian;
        }
    }
    let italian = translate(english, 0);
    if let Ok(mut known) = known.lock() {
        if known[0].len() > 10_000 {
            known[1] = std::mem::take(&mut known[0]);
        }
        known[0].insert(english.to_owned(), italian.clone());
    }
    italian
}

fn translate(english: &str, depth: u8) -> String {
    if let Some(italian) = table().get(english) {
        return (*italian).to_owned();
    }
    if depth > 2 {
        return english.to_owned();
    }
    for (pieces, italian) in templates() {
        if let Some(words) = fit(pieces, english) {
            let words: Vec<String> = words.into_iter().map(|word| filled(word, depth)).collect();
            return fill(italian, &words);
        }
    }
    english.to_owned()
}

/// A word in a template's place, in Italian when it is one of the table's
/// own words ("today", "5 minutes") and as it is when it's a name: one
/// starting with a capital ("Lounge", "Voice", a server's or person's name)
/// is a name, which the table's same English word mustn't turn Italian.
fn filled(word: &str, depth: u8) -> String {
    if word.chars().next().is_some_and(char::is_uppercase) && table().contains_key(word) {
        return word.to_owned();
    }
    translate(word, depth + 1)
}

/// The words in place of each `{}` when `text` fits the template cut into
/// `pieces`: each piece found in turn, the first at the start and the last
/// at the end, and no word empty.
fn fit<'a>(pieces: &[&str], text: &'a str) -> Option<Vec<&'a str>> {
    let (first, rest) = pieces.split_first()?;
    let mut left = text.strip_prefix(first)?;
    let mut words = Vec::with_capacity(rest.len());
    for (index, piece) in rest.iter().enumerate() {
        let last = index + 1 == rest.len();
        let at = if last {
            if !left.ends_with(piece) {
                return None;
            }
            left.len() - piece.len()
        } else if piece.is_empty() {
            return None;
        } else {
            // The first that leaves a word before it: past its first
            // character, whatever its length (a name may start with an emoji).
            let first = left.chars().next()?.len_utf8();
            left[first..].find(piece)? + first
        };
        let word = &left[..at];
        if word.is_empty() {
            return None;
        }
        words.push(word);
        left = &left[at + piece.len()..];
    }
    Some(words)
}

/// The table's line for a template, `english` with its `{}`s, filled
/// with `words` as they are: for text that changes as it shows (a count
/// going up), which [`t`] would translate, and keep, anew at each count.
pub fn tf(english: &'static str, words: &[String]) -> String {
    fill(tr(english), words)
}

/// `italian` with its `{}`s, or `{0}`, `{1}` and on, filled with `words`.
fn fill(italian: &str, words: &[String]) -> String {
    let mut out = String::with_capacity(italian.len() + 16);
    let mut next = 0;
    let mut rest = italian;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            out.push_str(&rest[open..]);
            return out;
        };
        let inside = &after[..close];
        let index = if inside.is_empty() {
            next += 1;
            Some(next - 1)
        } else {
            inside.parse::<usize>().ok()
        };
        match index.and_then(|index| words.get(index)) {
            Some(word) => out.push_str(word),
            None => out.push_str(&rest[open..open + close + 2]),
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_template_takes_the_words_in_its_place() {
        let pieces: Vec<&str> = "For {} hours".split("{}").collect();
        assert_eq!(fit(&pieces, "For 3 hours"), Some(vec!["3"]));
        assert_eq!(fit(&pieces, "For hours"), None);
        let two: Vec<&str> = "{} and {} are typing...".split("{}").collect();
        assert_eq!(
            fit(&two, "Ann and Bo are typing..."),
            Some(vec!["Ann", "Bo"])
        );
        assert_eq!(
            fill("{1} prima di {0}", &["a".into(), "b".into()]),
            "b prima di a"
        );
        assert_eq!(fill("Per {} ore", &["3".into()]), "Per 3 ore");
    }

    #[test]
    fn a_notices_place_for_a_name_stays_in_its_italian() {
        assert_eq!(
            translate("You missed a call from {} that lasted 5 minutes.", 0),
            "Hai perso una chiamata di {} durata 5 minuti."
        );
        assert_eq!(
            translate("removed {} from the thread.", 0),
            "ha rimosso {} dal thread."
        );
        assert_eq!(
            translate(
                "just boosted the server 2 times! Crew has achieved Level 1!",
                0
            ),
            "ha appena potenziato il server 2 volte! Crew ha raggiunto il Livello 1!"
        );
    }

    /// Each English text has one line in the table: with two, only the
    /// later one's Italian shows, wherever the text is, so a text meant
    /// differently in two places needs English of its own in each.
    /// A name in a template's place stays as it is, even one the table
    /// knows as a word, while the table's own words in it turn Italian.
    #[test]
    fn a_name_in_a_template_stays_a_name() {
        let template = templates()
            .iter()
            .find(|(pieces, _)| pieces.len() == 2 && !pieces[0].is_empty())
            .expect("a template with one place");
        let english = |word: &str| format!("{}{word}{}", template.0[0], template.0[1]);
        // The table's words, not `tr`'s: another test may switch the
        // language while this one runs.
        let (voice, today) = (translate("Voice", 0), translate("today", 0));
        let named = translate(&english("Voice"), 0);
        assert!(named.contains("Voice"), "{named}");
        assert!(!named.contains(&voice) || voice == "Voice", "{named}");
        let worded = translate(&english("today"), 0);
        assert!(worded.contains(&today), "{worded}");
    }

    #[test]
    fn each_english_text_has_one_line() {
        let mut seen = std::collections::HashSet::new();
        let twice: Vec<&str> = TABLE
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .map(|(english, _)| english)
            .filter(|english| !seen.insert(*english))
            .collect();
        assert!(
            twice.is_empty(),
            "English with two lines in i18n.tsv: {twice:?}"
        );
    }

    #[test]
    fn a_locale_code_reads_as_its_language() {
        for italian in ["it", "it-IT", "it_IT.UTF-8", "IT-ch"] {
            assert_eq!(Language::of_code(italian), Language::Italian, "{italian}");
        }
        for english in ["en-US", "en_GB.UTF-8", "fr-FR", "C", "item"] {
            assert_eq!(Language::of_code(english), Language::English, "{english}");
        }
    }
}
