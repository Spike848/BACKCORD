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
/// feature, but where a test asked for Italian (`italian_here`).
pub fn language() -> Language {
    if english() {
        Language::English
    } else {
        Language::Italian
    }
}

#[cfg(not(feature = "english"))]
fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

#[cfg(feature = "english")]
fn english() -> bool {
    !ITALIAN_HERE.get()
}

#[cfg(feature = "english")]
thread_local! {
    /// This thread's test reads in Italian; see [`italian_here`].
    static ITALIAN_HERE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Italian on this thread until it's dropped.
#[cfg(feature = "english")]
#[must_use = "English comes back once it's dropped"]
pub struct ItalianHere(());

/// For a test, which the `english` feature shows English: the table's
/// Italian on its own thread alone while what this gives is kept, so the
/// tests beside it still read English.
#[cfg(feature = "english")]
pub fn italian_here() -> ItalianHere {
    ITALIAN_HERE.set(true);
    ItalianHere(())
}

#[cfg(feature = "english")]
impl Drop for ItalianHere {
    fn drop(&mut self) {
        ITALIAN_HERE.set(false);
    }
}

static TABLE: &str = include_str!("i18n.tsv");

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

/// A label's words in the language that doesn't show: the Italian of an
/// English one, or every English one the table gives that Italian for. For
/// a search that finds a setting by its name in either; made once for many
/// labels, as going back from Italian reads the whole table.
pub fn others() -> impl Fn(&str) -> Vec<&'static str> {
    let back = (!self::english()).then(|| {
        let mut back: HashMap<&'static str, Vec<&'static str>> = HashMap::new();
        for (english, italian) in TABLE.lines().filter_map(|line| line.split_once('\t')) {
            back.entry(italian).or_default().push(english);
        }
        back
    });
    move |shown: &str| match &back {
        Some(back) => back.get(shown).cloned().unwrap_or_default(),
        None => table().get(shown).copied().into_iter().collect(),
    }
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
    static KNOWN: OnceLock<Mutex<Known>> = OnceLock::new();
    let known = KNOWN.get_or_init(Mutex::default);
    if let Ok(mut known) = known.lock()
        && let Some(italian) = known.get(english)
    {
        return italian;
    }
    let italian = translate(english, 0);
    if let Ok(mut known) = known.lock() {
        known.keep(english, italian.clone());
    }
    italian
}

/// The translations [`t`] made lately, in two generations: as the newer
/// fills up the older goes, and what was asked since stays, rather than
/// every translation going at once.
#[derive(Default)]
struct Known {
    newer: HashMap<String, String>,
    older: HashMap<String, String>,
    /// What the newer takes, about.
    bytes: usize,
}

impl Known {
    /// The most bytes a generation takes: some thousands of labels, many
    /// times what a window shows.
    const MOST: usize = 1 << 20;
    /// What an entry takes beside its texts: two `String`s, their
    /// allocations and the map's room.
    const ENTRY: usize = 96;

    fn get(&mut self, english: &str) -> Option<String> {
        if let Some(italian) = self.newer.get(english) {
            return Some(italian.clone());
        }
        let (english, italian) = self.older.remove_entry(english)?;
        self.keep(&english, italian.clone());
        Some(italian)
    }

    fn keep(&mut self, english: &str, italian: String) {
        let bytes = english.len() + italian.len() + Self::ENTRY;
        if self.bytes + bytes > Self::MOST {
            self.older = std::mem::take(&mut self.newer);
            self.bytes = 0;
        }
        if self.newer.insert(english.to_owned(), italian).is_none() {
            self.bytes += bytes;
        }
    }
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
            // "{} days" in another template's place is a count, not a
            // name that ends in the same word ("Happy days").
            if depth > 0 && counts(pieces) && !words[0].contains(|c: char| c.is_ascii_digit()) {
                continue;
            }
            // A name of several words ("League of Legends", "Ori and the
            // Blind Forest") isn't two things joined, unless they're counts
            // ("3 of 10"): who lists people joins them with `tf`.
            if depth > 0 && joins(pieces) && !words[0].starts_with(|c: char| c.is_ascii_digit()) {
                return english.to_owned();
            }
            let last = words.len() - 1;
            let why = tells_why(pieces);
            let several = lists_reasons(pieces);
            let words: Vec<String> = words
                .into_iter()
                .enumerate()
                .map(|(at, word)| {
                    if several && at == last {
                        reasons(word, depth)
                    } else if why && at == last {
                        translate(word, depth + 1)
                    } else {
                        filled(word, depth)
                    }
                })
                .collect();
            return fill(italian, &words);
        }
    }
    english.to_owned()
}

/// Whether a template is a count and what it counts, as in "{} days".
fn counts(pieces: &[&str]) -> bool {
    matches!(pieces, ["", unit] if unit
        .strip_prefix(' ')
        .is_some_and(|unit| !unit.is_empty() && unit.chars().all(char::is_alphabetic)))
}

/// Whether a template only joins what's in its places, as "{} of {}" does.
fn joins(pieces: &[&str]) -> bool {
    matches!(
        pieces,
        ["", " of " | " and " | " or " | " left ", ""] | ["", ", ", " and ", ""]
    )
}

/// Whether a template's last place is why something failed, as in
/// "Couldn't save the rule: {}": Discord's or the core's words, not a name.
fn tells_why(pieces: &[&str]) -> bool {
    matches!(pieces, [.., before, ""] if before.ends_with(": "))
        && pieces.iter().any(|piece| {
            ["n't ", "not ", "refused", "failed"]
                .iter()
                .any(|word| piece.contains(word))
        })
}

/// Whether a template's last place is a paced job's reasons, as in
/// "{} of {} members moved. Not done: {}".
fn lists_reasons(pieces: &[&str]) -> bool {
    matches!(pieces, [.., before, ""] if before.ends_with("Not done: "))
}

/// A paced job's reasons, "Missing Permissions (×2); Unknown Message",
/// each in Italian on its own with its count kept.
fn reasons(listed: &str, depth: u8) -> String {
    listed
        .split("; ")
        .map(|reason| {
            let (why, count) = match reason.rfind(" (×") {
                Some(at) if reason.ends_with(')') => reason.split_at(at),
                _ => (reason, ""),
            };
            format!("{}{count}", translate(why, depth + 1))
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// A word in a template's place, in Italian when it is one of the table's
/// own words ("today", "5 minutes") and as it is when it's a name: one
/// starting with a capital ("Lounge", "Voice", a server's or person's name)
/// is a name, which the table's same English word mustn't turn Italian. A
/// whole sentence, with its full stop, is no name.
fn filled(word: &str, depth: u8) -> String {
    if is_grouped(word) {
        return word.replace(',', ".");
    }
    let sentence = word.contains(' ') && word.ends_with('.');
    if !sentence
        && word.chars().next().is_some_and(char::is_uppercase)
        && table().contains_key(word)
    {
        return word.to_owned();
    }
    translate(word, depth + 1)
}

/// Whether `word` is a number with its thousands apart as English writes
/// them, "1,234".
fn is_grouped(word: &str) -> bool {
    let mut groups = word.split(',');
    let digits = |group: &str| group.bytes().all(|byte| byte.is_ascii_digit());
    groups
        .next()
        .is_some_and(|first| (1..=3).contains(&first.len()) && digits(first))
        && word.contains(',')
        && groups.all(|group| group.len() == 3 && digits(group))
}

/// `count` with its thousands apart as the interface's language writes
/// them: "1,234" in English, "1.234" in Italian.
pub fn grouped(count: u64) -> String {
    apart(count, if english() { ',' } else { '.' })
}

fn apart(count: u64, mark: char) -> String {
    let digits = count.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (at, digit) in digits.char_indices() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(mark);
        }
        out.push(digit);
    }
    out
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
            Some(word) => push_word(&mut out, word),
            None => out.push_str(&rest[open..open + close + 2]),
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out
}

/// A template's word after what `out` says so far. "fino a" joins the
/// article a time or a date takes: "fino alle 21:41", "fino al 5 dicembre",
/// "fino a domani alle 9:00".
fn push_word(out: &mut String, word: &str) {
    const MONTHS: [&str; 12] = [
        "gen", "feb", "mar", "apr", "mag", "giu", "lug", "ago", "set", "ott", "nov", "dic",
    ];
    const DAYS: [&str; 9] = [
        "Oggi",
        "Domani",
        "Lunedì",
        "Martedì",
        "Mercoledì",
        "Giovedì",
        "Venerdì",
        "Sabato",
        "Domenica",
    ];
    if !out.ends_with(" fino a ") {
        out.push_str(word);
        return;
    }
    let mut parts = word.split(' ');
    let (first, second) = (
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
    );
    let number = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let time = first
        .split_once(':')
        .is_some_and(|(hour, minutes)| number(hour) && number(minutes));
    let date = number(first) && MONTHS.iter().any(|month| second.starts_with(month));
    if time || date {
        // "a " gives way to the article.
        out.truncate(out.len() - "a ".len());
        out.push_str(match (time, first) {
            (true, _) if first.starts_with("1:") => "all'",
            (true, _) => "alle ",
            (false, "8" | "11") => "all'",
            (false, _) => "al ",
        });
        out.push_str(word);
    } else if DAYS.contains(&first) && second == "alle" {
        out.push_str(&word.to_lowercase());
    } else {
        out.push_str(word);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// However long the texts, the translations kept stay within two
    /// generations, and one asked for again outlives the older's end.
    #[test]
    fn the_translations_kept_are_bounded_by_bytes() {
        let mut known = Known::default();
        known.keep("asked", "chiesto".to_owned());
        let long = "x".repeat(4000);
        for n in 0..2000 {
            known.keep(&format!("{n} {long}"), long.clone());
            assert_eq!(known.get("asked").as_deref(), Some("chiesto"));
        }
        let held: usize = [&known.newer, &known.older]
            .into_iter()
            .flatten()
            .map(|(english, italian)| english.len() + italian.len())
            .sum();
        assert!(held <= 2 * Known::MOST, "{held} bytes");
        assert!(known.newer.len() + known.older.len() > 100, "still a cache");
    }

    /// "Silenziato fino a 21:41" and "fino a Domani" read wrong.
    #[test]
    fn until_a_time_or_a_date_takes_its_article() {
        for (english, italian) in [
            ("Muted until 21:41", "Silenziato fino alle 21:41"),
            ("Muted until 1:05 PM", "Silenziato fino all'1:05 PM"),
            (
                "Muted until 5 December 2026, 21:41",
                "Silenziato fino al 5 dicembre 2026, 21:41",
            ),
            (
                "Muted until 8 May 2026, 21:41",
                "Silenziato fino all'8 maggio 2026, 21:41",
            ),
            (
                "Muted until Tomorrow at 21:41",
                "Silenziato fino a domani alle 21:41",
            ),
            (
                "A message carries up to 10 files.",
                "Un messaggio può contenere fino a 10 file.",
            ),
        ] {
            assert_eq!(translate(english, 0), italian);
        }
    }

    #[test]
    fn thousands_are_apart_as_italian_writes_them() {
        assert_eq!(translate("1,234 Online", 0), "1.234 online");
        assert_eq!(translate("1,234,567 members", 0), "1.234.567 membri");
        for other in ["12", "1,23", "1,2345", ",123", "1,234,", "1234,567"] {
            assert!(!is_grouped(other), "{other}");
        }
        assert_eq!(apart(999, '.'), "999");
        assert_eq!(apart(3999, '.'), "3.999");
        assert_eq!(apart(1_234_567, ','), "1,234,567");
    }

    /// A name that ends as a count does stays a name; a count of days
    /// with no line of its own turns Italian, and so do Last Online's days.
    #[test]
    fn a_count_in_a_template_is_a_number_and_what_it_counts() {
        assert_eq!(
            translate("Muted until Happy days", 0),
            "Silenziato fino a Happy days"
        );
        assert_eq!(translate("Expires in 2 days", 0), "Scade tra 2 giorni");
        assert_eq!(translate("2 minutes ago", 0), "2 minuti fa");
        assert_eq!(translate("Last online 3 d ago", 0), "Online 3 g fa");
        assert_eq!(translate("Due 2d 3h ago", 0), "Scaduto 2g 3h fa");
    }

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

    /// A game's or a server's name with "of", "and" or "or" in it isn't
    /// taken apart, while counts and people joined on their own are.
    #[test]
    fn a_name_of_several_words_in_a_template_stays_whole() {
        for (english, italian) in [
            (
                "Marco started playing League of Legends!",
                "Marco ha iniziato a giocare a League of Legends!",
            ),
            (
                "Playing Ori and the Blind Forest",
                "Sta giocando a Ori and the Blind Forest",
            ),
            ("Leave 'Ready or Not'", "Esci da 'Ready or Not'"),
            ("Expires in 3 of 10", "Scade tra 3 di 10"),
            ("Ann and Bo", "Ann e Bo"),
        ] {
            assert_eq!(translate(english, 0), italian);
        }
    }

    /// Why something failed reads in Italian after what failed, though it
    /// starts with a capital as a name does.
    #[test]
    fn a_failures_reason_turns_italian_too() {
        for why in [
            "You don't have permission to do that in this server.",
            "Missing Permissions",
        ] {
            let reason = translate(why, 0);
            assert_ne!(reason, why);
            assert_eq!(
                translate(&format!("Could not pin the message: {why}"), 0),
                format!("Impossibile fissare il messaggio: {reason}")
            );
        }
    }

    /// A paced job's reasons turn Italian one by one, their counts kept.
    #[test]
    fn a_paced_jobs_reasons_turn_italian() {
        assert_eq!(
            translate(
                "7 of 10 members moved. Not done: Missing Permissions (×2); Unknown Message; …",
                0
            ),
            "7 di 10 membri spostati. Non riusciti: Permessi mancanti (×2); Messaggio sconosciuto; …"
        );
    }

    #[test]
    fn dates_with_the_day_first_turn_italian() {
        for (english, italian) in [
            ("14 November 2026", "14 novembre 2026"),
            ("3 May 2026, 14:30", "3 maggio 2026, 14:30"),
            ("14 November 2026 at 21:00", "14 novembre 2026 alle 21:00"),
            (
                "November 14, 2026 at 9:00 PM",
                "14 novembre 2026 alle 9:00 PM",
            ),
            (
                "Today at 21:00 – Tomorrow at 02:00",
                "Oggi alle 21:00 – Domani alle 02:00",
            ),
            ("Est. Nov 2026", "Dal nov 2026"),
        ] {
            assert_eq!(translate(english, 0), italian);
        }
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
