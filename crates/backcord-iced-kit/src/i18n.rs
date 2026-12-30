//! The interface's words: every label the screens draw goes through
//! `tr`, which looks its English text up in the shown language's table
//! and gives back that language's. A text with no entry stays in English.
//!
//! A language is one file of `English<TAB>translation` lines: Italian's
//! `i18n.tsv` beside this file, which holds every key, and one in `i18n/`
//! for each other. Its table is made the first time it shows, so a
//! language nobody chose takes no memory. docs/client/languages.md says
//! how one is added.
//!
//! The language is chosen at run time ([`set_language`]): in English
//! both give the text back as written, so a view built after the switch
//! reads in the new language.
//!
//! Text made at run time (a count, a name, a time, an error the core or
//! Discord wrote) goes through [`t`]: an entry whose English has `{}` in
//! it is a template, matched against the whole text, each `{}` taking the
//! words in its place, which go into the translation's `{}` in order, or by
//! number as `{0}`, `{1}`, each translated in turn. `{0#membre|membres}`
//! writes the form that place's count takes (`Language::form`).
//! `Medium##level` is the English "Medium" in its meaning of a level, for a
//! word another language says in several ways: see [`MEANING`].
//! `i18n.one.tsv` does the same for English, whose keys have often only the
//! form for several: "1 uses left" shows as "1 use left".

use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};

/// The interface's languages: English as written, and those with a table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    English,
    Italian,
    Spanish,
    French,
}

impl Language {
    /// Those offered, in the order Settings lists them. Only these are
    /// chosen, or taken from the system.
    pub const ALL: [Language; 2] = [Language::English, Language::Italian];

    /// Those whose table isn't whole yet: only the tests read them, and
    /// their files, `i18n/*.partial.tsv`, are in no build a person gets.
    pub const PARTIAL: [Language; 2] = [Language::Spanish, Language::French];

    /// Its locale code, as Discord's `locale` names it.
    pub fn code(self) -> &'static str {
        match self {
            Language::English => "en-US",
            Language::Italian => "it",
            Language::Spanish => "es-ES",
            Language::French => "fr",
        }
    }

    /// The offered language of a locale code ("it", "it-IT",
    /// "it_IT.UTF-8"), whatever its country: English for any other.
    pub fn of_code(code: &str) -> Language {
        let alone = |code: &str| {
            code.split(['-', '_', '.'])
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase()
        };
        let asked = alone(code);
        Language::ALL
            .into_iter()
            .find(|language| alone(language.code()) == asked)
            .unwrap_or(Language::English)
    }

    /// The system's language where it's offered, else English, whose words
    /// every label has.
    pub fn of_system() -> Language {
        sys_locale::get_locale().map_or(Language::English, |code| Language::of_code(&code))
    }

    /// Its name in itself, as Discord's language list shows it.
    pub fn native(self) -> &'static str {
        match self {
            Language::English => "English, US",
            Language::Italian => "Italiano",
            Language::Spanish => "Español",
            Language::French => "Français",
        }
    }

    /// Which of a word's forms `count` of it takes, from 0, in the order
    /// `{0#one|other}` lists them. `whole` is false for a count with
    /// decimals, `count` being what's before them. A language with more
    /// forms (Polish's few, Arabic's six) lists more, and says here which.
    fn form(self, count: u64, whole: bool) -> usize {
        let one = match self {
            // "0 membre", "1,5 membre".
            Language::French => count < 2,
            Language::English | Language::Italian | Language::Spanish => count == 1 && whole,
        };
        usize::from(!one)
    }

    /// What it writes between a count's thousands.
    fn thousands(self) -> char {
        match self {
            Language::English => ',',
            Language::Italian | Language::Spanish => '.',
            Language::French => '\u{a0}',
        }
    }

    /// Whether it sets a count of four digits apart too: Spanish writes
    /// 1234 but 12.345.
    fn parts_four_digits(self) -> bool {
        self != Language::Spanish
    }

    /// Its table; none for English, which is as written.
    fn words(self) -> Option<&'static Words> {
        static ITALIAN: Words = Words::new(Language::Italian, include_str!("i18n.tsv"));
        // The tests' alone until they're whole; see [`Language::PARTIAL`].
        static SPANISH: Words = Words::new(
            Language::Spanish,
            if cfg!(any(test, feature = "english")) {
                include_str!("i18n/es.partial.tsv")
            } else {
                ""
            },
        );
        static FRENCH: Words = Words::new(
            Language::French,
            if cfg!(any(test, feature = "english")) {
                include_str!("i18n/fr.partial.tsv")
            } else {
                ""
            },
        );
        match self {
            Language::English => None,
            Language::Italian => Some(&ITALIAN),
            Language::Spanish => Some(&SPANISH),
            Language::French => Some(&FRENCH),
        }
    }
}

/// The language the interface shows, by its place in the enum.
static SHOWN: AtomicU8 = AtomicU8::new(Language::Italian as u8);

/// Shows the interface in `language` from the next view on.
pub fn set_language(language: Language) {
    SHOWN.store(language as u8, Ordering::Relaxed);
}

/// The language the interface shows: always English with the `english`
/// feature, but where a test asked for another (`language_here`).
#[cfg(not(feature = "english"))]
pub fn language() -> Language {
    const ITALIAN: u8 = Language::Italian as u8;
    const SPANISH: u8 = Language::Spanish as u8;
    const FRENCH: u8 = Language::French as u8;
    match SHOWN.load(Ordering::Relaxed) {
        ITALIAN => Language::Italian,
        SPANISH => Language::Spanish,
        FRENCH => Language::French,
        _ => Language::English,
    }
}

/// The language the interface shows: always English with the `english`
/// feature, but where a test asked for another (`language_here`).
#[cfg(feature = "english")]
pub fn language() -> Language {
    HERE.get()
}

#[cfg(feature = "english")]
thread_local! {
    /// The language this thread's test reads in; see [`language_here`].
    static HERE: std::cell::Cell<Language> = const { std::cell::Cell::new(Language::English) };
}

/// A language on this thread until it's dropped, when the one before
/// comes back.
#[cfg(feature = "english")]
#[must_use = "the language before comes back once it's dropped"]
pub struct LanguageHere(Language);

/// For a test, which the `english` feature shows English: `language` on
/// its own thread alone while what this gives is kept, so the tests beside
/// it still read English.
#[cfg(feature = "english")]
pub fn language_here(language: Language) -> LanguageHere {
    LanguageHere(HERE.replace(language))
}

/// [`language_here`], in Italian.
#[cfg(feature = "english")]
pub fn italian_here() -> LanguageHere {
    language_here(Language::Italian)
}

#[cfg(feature = "english")]
impl Drop for LanguageHere {
    fn drop(&mut self) {
        HERE.set(self.0);
    }
}

/// A template: the English's pieces around its `{}`s, and the translation.
type Template = (Vec<&'static str>, &'static str);

/// A table's templates, longest English first, so the most specific matches
/// first.
struct Templates {
    all: Vec<Template>,
    /// The places in `all` of those whose English starts with words, by its
    /// first byte, and of those that start with a `{}`; each in order.
    starts: HashMap<u8, Vec<u32>>,
    open: Vec<u32>,
}

impl Templates {
    fn new(all: Vec<Template>) -> Self {
        let mut starts: HashMap<u8, Vec<u32>> = HashMap::new();
        let mut open = Vec::new();
        for (at, (pieces, _)) in (0u32..).zip(&all) {
            match pieces.first().and_then(|first| first.bytes().next()) {
                Some(first) => starts.entry(first).or_default().push(at),
                None => open.push(at),
            }
        }
        Self { all, starts, open }
    }

    /// Those `english` may fit, in order: the rest start with another
    /// letter.
    fn may_fit<'a>(&'a self, english: &str) -> impl Iterator<Item = &'a Template> + use<'a> {
        let first = english.bytes().next();
        let mut starts = first
            .and_then(|first| self.starts.get(&first))
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .peekable();
        let mut open = self.open.iter().peekable();
        std::iter::from_fn(move || {
            let words_first = match (starts.peek(), open.peek()) {
                (Some(start), Some(open)) => start < open,
                (start, _) => start.is_some(),
            };
            let next = if words_first {
                starts.next()
            } else {
                open.next()
            };
            next.map(|&at| &self.all[at as usize])
        })
    }
}

/// Parts an English label from which of its meanings it has, where another
/// language has a word for each: `Medium##size`. It's part of the key, and
/// never shows.
const MEANING: &str = "##";

/// A label without its [`MEANING`], as English shows it.
fn plain(english: &str) -> &str {
    // Looked for by its first letter alone: nearly none has one, and every
    // label of every view comes by here.
    if !english.contains('#') {
        return english;
    }
    english
        .split_once(MEANING)
        .map_or(english, |(words, _)| words)
}

/// A language's table: its file's text, which stays in the program's file
/// until it's read, and what's made of it once it shows.
struct Words {
    language: Language,
    text: &'static str,
    table: OnceLock<HashMap<&'static str, &'static str>>,
    templates: OnceLock<Templates>,
    /// What [`t`] made lately.
    known: OnceLock<Mutex<Known>>,
}

impl Words {
    const fn new(language: Language, text: &'static str) -> Self {
        Self {
            language,
            text,
            table: OnceLock::new(),
            templates: OnceLock::new(),
            known: OnceLock::new(),
        }
    }

    /// The file's lines, its comments (which have no tab) left out.
    fn lines(&self) -> impl Iterator<Item = (&'static str, &'static str)> + use<> {
        self.text.lines().filter_map(|line| line.split_once('\t'))
    }

    fn table(&self) -> &HashMap<&'static str, &'static str> {
        self.table.get_or_init(|| self.lines().collect())
    }

    fn templates(&self) -> &Templates {
        self.templates.get_or_init(|| {
            let mut templates: Vec<Template> = self
                .table()
                .iter()
                .filter(|(english, _)| english.contains("{}"))
                .map(|(english, words)| (english.split("{}").collect(), *words))
                .collect();
            templates.sort_by_key(|(pieces, _)| {
                std::cmp::Reverse(pieces.iter().map(|piece| piece.len()).sum::<usize>())
            });
            Templates::new(templates)
        })
    }
}

/// English's lines for a count of one ("1 use left"), read only for a text
/// with a 1 to count: every other shows as written.
static ONES: Words = Words::new(Language::English, include_str!("i18n.one.tsv"));

/// Whether a word of `text` is a 1 alone, as a count of one is.
fn counts_one(text: &str) -> bool {
    text.split([' ', '(', '[']).any(|word| word == "1")
}

/// Italian's table, whose keys are every language's.
fn italian() -> &'static Words {
    Language::Italian.words().expect("Italian has a table")
}

/// Whether the table has an Italian line for `english`, whatever language
/// shows: for the test that every `tr` label has one.
pub fn known(english: &str) -> bool {
    italian().table().contains_key(english)
}

/// A label's words in the language that doesn't show: the Italian of an
/// English one, or every English one the shown language's table gives those
/// words for. For a search that finds a setting by its name in either; made
/// once for many labels, as going back to English reads the whole table.
pub fn others() -> impl Fn(&str) -> Vec<&'static str> {
    let back = language().words().map(|words| {
        let mut back: HashMap<&'static str, Vec<&'static str>> = HashMap::new();
        for (english, shown) in words.lines() {
            back.entry(shown).or_default().push(plain(english));
        }
        back
    });
    move |shown: &str| match &back {
        Some(back) => back.get(shown).cloned().unwrap_or_default(),
        None => italian().table().get(shown).copied().into_iter().collect(),
    }
}

/// Makes `language`'s table and templates now, for a thread beside the
/// start: the first label waits for what's left of them rather than make
/// them on the window's thread.
pub fn read_ahead(language: Language) {
    if let Some(words) = language.words() {
        words.templates();
    }
}

/// The shown language's words for an English label, or the label itself
/// when unknown, in English, or with the `english` feature, as the window's
/// tests build it. One with a meaning ([`MEANING`]) the language has no line
/// for takes the plain label's.
pub fn tr(english: &'static str) -> &'static str {
    let Some(words) = language().words() else {
        return plain(english);
    };
    let table = words.table();
    if let Some(words) = table.get(english) {
        return words;
    }
    let plain = plain(english);
    table.get(plain).copied().unwrap_or(plain)
}

/// The shown language's words for any English text, by the table's entry
/// for it or a template it fits; the text as it is when none does, in
/// English (but for a count of one, see `ONES`), or with the `english`
/// feature.
pub fn t(english: impl AsRef<str> + Into<String>) -> String {
    // In English the text goes as it came: a `String` made for it moves
    // rather than being copied.
    let words = match language().words() {
        Some(words) => words,
        None if counts_one(english.as_ref()) => &ONES,
        None => return english.into(),
    };
    if english.as_ref().is_empty() {
        return english.into();
    }
    let english = english.as_ref();
    let known = words.known.get_or_init(Mutex::default);
    if let Ok(mut known) = known.lock()
        && let Some(made) = known.get(english)
    {
        return made;
    }
    let made = words.translate(english, 0);
    if let Ok(mut known) = known.lock() {
        known.keep(english, made.clone());
    }
    made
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

impl Words {
    fn translate(&self, english: &str, depth: u8) -> String {
        if let Some(translated) = self.table().get(english) {
            return (*translated).to_owned();
        }
        if depth > 2 {
            return english.to_owned();
        }
        for (pieces, translated) in self.templates().may_fit(english) {
            if let Some(words) = fit(pieces, english) {
                // "{} days" in another template's place is a count, not a
                // name that ends in the same word ("Happy days").
                if depth > 0 && counts(pieces) && !words[0].contains(|c: char| c.is_ascii_digit()) {
                    continue;
                }
                // The day of a date goes with the "until" before it, whose
                // own template gives it its article ("Fino al 5 dicembre").
                let until = |word: &str| word.eq_ignore_ascii_case("until");
                if dates(pieces) && words[0].split(' ').any(until) {
                    continue;
                }
                // A name of several words ("League of Legends", "Ori and the
                // Blind Forest") isn't two things joined, unless they're counts
                // ("3 of 10"): who lists people joins them with `tf`. Nor is
                // a sentence with no line of its own, which would turn
                // Italian only at its "or".
                let sentence = english.ends_with('.') && words[0].contains(' ');
                if (depth > 0 || sentence)
                    && joins(pieces)
                    && !words[0].starts_with(|c: char| c.is_ascii_digit())
                {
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
                            self.reasons(word, depth)
                        } else if why && at == last {
                            self.translate(word, depth + 1)
                        } else {
                            self.filled(word, depth)
                        }
                    })
                    .collect();
                return fill(self.language, translated, &words);
            }
        }
        english.to_owned()
    }

    /// A paced job's reasons, "Missing Permissions (×2); Unknown Message",
    /// each translated on its own with its count kept.
    fn reasons(&self, listed: &str, depth: u8) -> String {
        listed
            .split("; ")
            .map(|reason| {
                let (why, count) = match reason.rfind(" (×") {
                    Some(at) if reason.ends_with(')') => reason.split_at(at),
                    _ => (reason, ""),
                };
                format!("{}{count}", self.translate(why, depth + 1))
            })
            .collect::<Vec<_>>()
            .join("; ")
    }

    /// A word in a template's place, translated when it is one of the table's
    /// own words ("today", "5 minutes") and as it is when it's a name: one
    /// starting with a capital ("Lounge", "Voice", a server's or person's name)
    /// is a name, which the table's same English word mustn't translate. A
    /// whole sentence, with its full stop, is no name.
    fn filled(&self, word: &str, depth: u8) -> String {
        if is_grouped(word) {
            return if word.len() == "1,234".len() && !self.language.parts_four_digits() {
                word.replace(',', "")
            } else {
                word.replace(',', self.language.thousands().encode_utf8(&mut [0; 4]))
            };
        }
        let sentence = word.contains(' ') && word.ends_with('.');
        if !sentence
            && word.chars().next().is_some_and(char::is_uppercase)
            && self.table().contains_key(word)
        {
            return word.to_owned();
        }
        self.translate(word, depth + 1)
    }
}

/// Whether a template is a count and what it counts, as in "{} days".
fn counts(pieces: &[&str]) -> bool {
    matches!(pieces, ["", unit] if unit
        .strip_prefix(' ')
        .is_some_and(|unit| !unit.is_empty() && unit.chars().all(char::is_alphabetic)))
}

/// Whether a template is a date with the day first, "{} December {}".
fn dates(pieces: &[&str]) -> bool {
    const MONTHS: [&str; 12] = [
        " January ",
        " February ",
        " March ",
        " April ",
        " May ",
        " June ",
        " July ",
        " August ",
        " September ",
        " October ",
        " November ",
        " December ",
    ];
    matches!(pieces, ["", month, ..] if MONTHS.contains(month))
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
    let language = language();
    if count < 10_000 && !language.parts_four_digits() {
        return count.to_string();
    }
    apart(count, language.thousands())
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
    let language = language();
    let template = if language == Language::English && words.iter().any(|word| word == "1") {
        ONES.table().get(english).copied().unwrap_or(english)
    } else {
        tr(english)
    };
    fill(language, template, words)
}

/// `template`, a line of `language`'s table, with its `{}`s, or `{0}`,
/// `{1}` and on, filled with `words`, and each `{0#one|other}` written in
/// the form that word's count takes.
fn fill(language: Language, template: &str, words: &[String]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut next = 0;
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            out.push_str(&rest[open..]);
            return out;
        };
        let inside = &after[..close];
        rest = &after[close + 1..];
        if let Some((place, forms)) = inside.split_once('#')
            && let Ok(place) = place.parse::<usize>()
        {
            out.push_str(form(language, forms, words.get(place)));
            continue;
        }
        let index = if inside.is_empty() {
            next += 1;
            Some(next - 1)
        } else {
            inside.parse::<usize>().ok()
        };
        match index.and_then(|index| words.get(index)) {
            Some(word) => push_word(language, &mut out, word),
            None => {
                out.push('{');
                out.push_str(inside);
                out.push('}');
            }
        }
    }
    out.push_str(rest);
    out
}

/// Of `forms`, "membre|membres", the one the count in `word` takes: the
/// last where the language has more forms than are listed, or for a word
/// that's no count.
fn form<'a>(language: Language, forms: &'a str, word: Option<&String>) -> &'a str {
    let last = forms.rsplit('|').next().unwrap_or_default();
    match word.and_then(|word| count_of(word)) {
        Some((count, whole)) => forms
            .split('|')
            .nth(language.form(count, whole))
            .unwrap_or(last),
        None => last,
    }
}

/// The count `word` writes, however it sets its thousands apart, and
/// whether it's whole: only what's before the decimals of "1.5".
fn count_of(word: &str) -> Option<(u64, bool)> {
    let groups: Vec<&str> = word.split([',', '.', '\u{a0}']).collect();
    if !groups.iter().all(|group| is_number(group)) {
        return None;
    }
    if groups[1..].iter().all(|group| group.len() == 3) {
        return Some((groups.concat().parse().ok()?, true));
    }
    match groups[..] {
        [whole, _] => Some((whole.parse().ok()?, false)),
        _ => None,
    }
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// Whether `text` is a clock's time, "21:41".
fn is_time(text: &str) -> bool {
    text.split_once(':')
        .is_some_and(|(hour, minutes)| is_number(hour) && is_number(minutes))
}

/// A template's word after what `out` says so far, which "until" joins as
/// its language does.
fn push_word(language: Language, out: &mut String, word: &str) {
    match language {
        Language::Italian
            if [" fino a ", "Fino a "]
                .iter()
                .any(|until| out.ends_with(until)) =>
        {
            push_italian_until(out, word);
        }
        Language::Spanish
            if [" hasta ", "Hasta "]
                .iter()
                .any(|until| out.ends_with(until)) =>
        {
            push_spanish_until(out, word);
        }
        Language::French
            if [" jusqu'à ", "Jusqu'à "]
                .iter()
                .any(|until| out.ends_with(until)) =>
        {
            push_french_until(out, word);
        }
        _ => out.push_str(word),
    }
}

/// "fino a" joins the article a time or a date takes: "fino alle 21:41",
/// "fino al 5 dicembre", "fino a domani alle 9:00".
fn push_italian_until(out: &mut String, word: &str) {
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
    let mut parts = word.split(' ');
    let (first, second) = (
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
    );
    let time = is_time(first);
    // "2026-12-05" too, as one of the date formats writes it.
    let date = is_number(first) && MONTHS.iter().any(|month| second.starts_with(month))
        || first.split('-').count() == 3 && first.split('-').all(is_number);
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

/// "hasta las 21:41", "hasta la 1:05", "hasta el 5 de diciembre", "hasta
/// mañana a las 9:00".
fn push_spanish_until(out: &mut String, word: &str) {
    let mut parts = word.split(' ');
    let (first, second, third) = (
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
    );
    if is_time(first) {
        let one = first.starts_with("1:") || first.starts_with("01:");
        out.push_str(if one { "la " } else { "las " });
    } else if is_number(first) && second == "de" {
        out.push_str("el ");
    } else if second == "a" && matches!(third, "la" | "las") {
        // A day of the week takes the article; "hoy" and "mañana" don't.
        if !matches!(first, "Hoy" | "Mañana") {
            out.push_str("el ");
        }
        out.push_str(&word.to_lowercase());
        return;
    }
    out.push_str(word);
}

/// "jusqu'à 21:41", "jusqu'au 5 décembre", "jusqu'à demain à 9:00".
fn push_french_until(out: &mut String, word: &str) {
    const MONTHS: [&str; 12] = [
        "janv", "févr", "mars", "avr", "mai", "juin", "juil", "août", "sept", "oct", "nov", "déc",
    ];
    let mut parts = word.split(' ');
    let (first, second) = (
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
    );
    let day = first.strip_suffix("er").unwrap_or(first);
    if is_number(day) && MONTHS.iter().any(|month| second.starts_with(month)) {
        out.truncate(out.len() - "à ".len());
        out.push_str("au ");
    } else if second == "à" {
        out.push_str(&word.to_lowercase());
        return;
    }
    out.push_str(word);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Italian's, which most of these read.
    fn translate(english: &str, depth: u8) -> String {
        italian().translate(english, depth)
    }

    fn fill(template: &str, words: &[String]) -> String {
        super::fill(Language::Italian, template, words)
    }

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
            ("Until 21:41", "Fino alle 21:41"),
            (
                "Until 5 December 2026, 21:41",
                "Fino al 5 dicembre 2026, 21:41",
            ),
            (
                "Until 5 December 2026 at 21:41",
                "Fino al 5 dicembre 2026 alle 21:41",
            ),
            (
                "Muted until 8 September 2026 at 21:41",
                "Silenziato fino all'8 settembre 2026 alle 21:41",
            ),
            ("Until December 5, 2026", "Fino al 5 dicembre 2026"),
            ("Up to 10", "Fino a 10"),
            ("Works until 21:41", "Valido fino alle 21:41"),
            (
                "Works until 11 December 2026",
                "Valido fino all'11 dicembre 2026",
            ),
            ("Paid until 2026-12-05", "Pagato fino al 2026-12-05"),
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
        let template = italian()
            .templates()
            .all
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

    /// The texts every line with a place makes, with a count and with a name
    /// in it, and some no line makes.
    fn made_texts(words: &Words) -> Vec<String> {
        let mut texts: Vec<String> = ["", "{}", "3", "è vero", "Ann and Bo", "No such words."]
            .map(str::to_owned)
            .into();
        for (english, _) in words.lines().filter(|(english, _)| english.contains("{}")) {
            texts.extend(["3", "Ann Lee"].map(|word| english.replace("{}", word)));
        }
        texts
    }

    /// Those left out because they start otherwise never fit: each text of
    /// each table fits the same templates, in the same order, as when all
    /// were tried. A line with no place is found before any template.
    #[test]
    fn a_text_fits_the_same_templates_as_when_all_were_tried() {
        let mut tables = vec![italian(), &ONES];
        tables.extend(Language::PARTIAL.into_iter().filter_map(Language::words));
        for words in tables {
            let templates = words.templates();
            let grouped: usize = templates.starts.values().map(Vec::len).sum();
            assert_eq!(grouped + templates.open.len(), templates.all.len());
            for text in made_texts(words) {
                let fits = |template: &&Template| fit(&template.0, &text).is_some();
                let every: Vec<&Template> = templates.all.iter().filter(fits).collect();
                let tried: Vec<&Template> = templates.may_fit(&text).filter(fits).collect();
                assert_eq!(tried, every, "{:?} {text:?}", words.language);
            }
        }
    }

    /// What finding a new text's template costs in Italian, each tried in
    /// turn as it was and only those that start as the text does.
    #[test]
    #[ignore = "measures what a new text costs; run it by name with --ignored --nocapture"]
    fn template_cost() {
        let templates = italian().templates();
        let texts = made_texts(italian());
        let time = |find: &dyn Fn(&str) -> bool| {
            let started = std::time::Instant::now();
            let found = texts.iter().filter(|text| find(text)).count();
            (found, started.elapsed() / texts.len() as u32)
        };
        let (found, every) = time(&|text| {
            let mut all = templates.all.iter();
            all.any(|(pieces, _)| fit(pieces, text).is_some())
        });
        let (same, grouped) = time(&|text| {
            let mut some = templates.may_fit(text);
            some.any(|(pieces, _)| fit(pieces, text).is_some())
        });
        assert_eq!(found, same);
        let count = templates.all.len();
        eprintln!(
            "a new text, {count} templates: all tried {every:?}, by first letter {grouped:?}"
        );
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

    /// A sentence the table lacks stays whole in English, rather than turn
    /// Italian only at its "or".
    #[test]
    fn a_sentence_without_a_line_stays_whole() {
        for sentence in [
            "The gizmo couldn't start. Try again, or restart it.",
            "The gizmo and its lid don't fit.",
        ] {
            assert_eq!(translate(sentence, 0), sentence);
        }
        assert_eq!(translate("Ann and Bo", 0), "Ann e Bo");
        assert_eq!(translate("3 of 10", 0), "3 di 10");
    }

    /// Texts whose English has only the form for several read right in
    /// Italian with a count of one.
    #[test]
    fn a_count_of_one_takes_the_singular() {
        for (english, italian) in [
            ("1 characters remaining", "1 carattere rimanente"),
            ("1,234 characters remaining", "1.234 caratteri rimanenti"),
            ("1 uses left", "1 utilizzo rimasto"),
            ("3 uses left", "3 utilizzi rimasti"),
            (
                "Delete all DMs done: 1 messages deleted",
                "Cancella tutti i DM finito: 1 messaggio cancellato",
            ),
            (
                "Delete all DMs done: 0 messages deleted",
                "Cancella tutti i DM finito: 0 messaggi cancellati",
            ),
            ("1 settings will change:", "Cambierà 1 impostazione:"),
            (
                "0 servers · 1 mutual friends",
                "0 server · 1 amico in comune",
            ),
            (
                "Saved 1 messages to C:\\chat.html",
                "Salvato 1 messaggio in C:\\chat.html",
            ),
        ] {
            assert_eq!(translate(english, 0), italian);
        }
    }

    /// English's lines for a count of one read right with a 1, and change
    /// nothing else.
    #[test]
    fn english_takes_the_singular_for_one() {
        for (several, one) in [
            ("1 uses left", "1 use left"),
            (
                "Saved 1 messages to C:\\1 files.html",
                "Saved 1 message to C:\\1 files.html",
            ),
            (
                "Last run: 1 of 1 chats done, 1 messages deleted",
                "Last run: 1 of 1 chat done, 1 message deleted",
            ),
            (
                "Gone 1 h · 1 people · 12 messages",
                "Gone 1 h · 1 person · 12 messages",
            ),
            ("4 KB in 1 files", "4 KB in 1 file"),
            // Two counts, each with its own form.
            (
                "0 servers · 1 mutual friends",
                "0 servers · 1 mutual friend",
            ),
            (
                "1 servers · 3 mutual friends",
                "1 server · 3 mutual friends",
            ),
            ("Opus (1 packets)", "Opus (1 packet)"),
            ("[1 files]", "[1 file]"),
        ] {
            assert!(counts_one(several), "{several}");
            assert_eq!(ONES.translate(several, 0), one);
        }
        for same in [
            "11 uses left",
            "1,001 uses left",
            "0 uses left",
            "Level 1",
            "1",
        ] {
            assert_eq!(ONES.translate(same, 0), same);
        }
        for text in ["11 uses left", "1.5 hours", "21 messages", "Settings", ""] {
            assert!(!counts_one(text), "{text}");
        }
        let mut seen = std::collections::HashSet::new();
        for (english, words) in ONES.lines() {
            assert!(known(english), "no such key: {english:?}");
            assert!(seen.insert(english), "twice: {english:?}");
            let several: Vec<String> = (2..9).map(|count: u8| count.to_string()).collect();
            let ones = vec!["1".to_owned(); 7];
            let (key, forms) = (
                super::fill(Language::English, english, &several),
                super::fill(Language::English, words, &several),
            );
            assert_eq!(key, forms, "another text for several");
            let (key, forms) = (
                super::fill(Language::English, english, &ones),
                super::fill(Language::English, words, &ones),
            );
            assert_ne!(key, forms, "nothing for one");
        }
    }

    /// A text that sends someone to a setting, a page or a plugin calls it
    /// what its own label does.
    #[test]
    fn what_a_text_points_at_has_its_own_name() {
        for label in [
            "Push to Talk (Priority)",
            "Bypass Slowmode",
            "Focus Mode",
            "Server Discovery",
            "Account Windows",
            "Message Peek",
            "Custom Activity",
            "Message Logger",
            "Member Export",
            "Pop Out Chat",
            "Activity Privacy",
            "Share the game you play",
        ] {
            let name = italian().table()[label].to_lowercase();
            for (english, words) in italian().lines() {
                assert!(
                    !english.contains(label) || words.to_lowercase().contains(&name),
                    "{label:?} is {name:?}, but {english:?} says {words:?}"
                );
            }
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
        // With those left out of it named first.
        assert_eq!(
            translate(
                "Not moved: Dave, Hal. That channel is closed to them. 1 of 3 members moved. Not done: Missing Permissions (×2)",
                0
            ),
            "Non spostati: Dave, Hal. Quel canale è chiuso per loro. 1 di 3 membri spostati. Non riusciti: Permessi mancanti (×2)"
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
        let twice: Vec<&str> = italian()
            .lines()
            .map(|(english, _)| english)
            .filter(|english| !seen.insert(*english))
            .collect();
        assert!(
            twice.is_empty(),
            "English with two lines in i18n.tsv: {twice:?}"
        );
    }

    /// A label with a meaning is a label of its own beside the plain one,
    /// which a language without a line for the meaning shows; and its line
    /// says something else, or it needn't be there.
    #[test]
    fn a_label_with_a_meaning_has_its_plain_one() {
        let table = italian().table();
        let mut some = 0;
        for (english, words) in italian().lines() {
            let label = plain(english);
            if label != english {
                some += 1;
                assert!(table.contains_key(label), "no plain {label:?}");
                assert_ne!(table[label], words, "{english:?} says the same");
                assert!(!words.contains(MEANING), "{english:?}");
            }
        }
        assert!(some > 0);
        assert_eq!(plain("Medium##size"), "Medium");
        assert_eq!(plain("#general"), "#general");
    }

    /// A language's text by its own table, as [`t`] gives it.
    fn said(language: Language, english: &str) -> String {
        language.words().expect("a table").translate(english, 0)
    }

    /// Only a language offered is chosen, by Settings, a kept choice or the
    /// system; one that isn't whole says so in its file's name and head.
    #[test]
    fn a_partial_language_is_never_offered() {
        for language in Language::PARTIAL {
            assert!(!Language::ALL.contains(&language), "{language:?}");
            assert_eq!(Language::of_code(language.code()), Language::English);
            let words = language.words().expect("a table");
            assert!(words.text.starts_with("# PARTIAL"), "{language:?}");
        }
    }

    /// A table's keys are the Italian's: one left behind when its English
    /// changed would never show. Each translation has a place for each of
    /// its English's words, and none the English lacks.
    #[test]
    fn every_languages_lines_fit_the_keys() {
        let places = |text: &str| {
            let mut next = 0;
            let mut found: Vec<String> = Vec::new();
            for part in text.split('{').skip(1) {
                let inside = part.split('}').next().unwrap_or_default();
                let place = match inside.split_once('#') {
                    Some((place, forms)) => {
                        assert!(forms.contains('|'), "one form alone in {text:?}");
                        place.to_owned()
                    }
                    None if inside.is_empty() => {
                        next += 1;
                        (next - 1).to_string()
                    }
                    None => inside.to_owned(),
                };
                if !found.contains(&place) {
                    found.push(place);
                }
            }
            found.sort();
            found
        };
        for language in Language::PARTIAL {
            let mut seen = std::collections::HashSet::new();
            for (english, words) in language.words().expect("a table").lines() {
                assert!(known(english), "{language:?} has no such key: {english:?}");
                assert!(seen.insert(english), "{language:?} twice: {english:?}");
                assert!(!words.trim().is_empty(), "{language:?} empty: {english:?}");
                assert_eq!(places(english), places(words), "{language:?} {english:?}");
            }
        }
    }

    /// What a table lacks stays in English, whole or in a template's place.
    #[test]
    fn a_missing_line_falls_back_to_english() {
        static BARE: Words = Words::new(Language::Spanish, "# a comment\nUntil {}\tHasta {}\n");
        assert!(BARE.table.get().is_none(), "nothing is made until it shows");
        assert_eq!(BARE.translate("Settings", 0), "Settings");
        assert_eq!(BARE.translate("{} members", 0), "{} members");
        assert_eq!(BARE.translate("Until today", 0), "Hasta today");
        assert_eq!(BARE.table().len(), 1);
    }

    /// French counts nothing and one and a half as one; Spanish doesn't.
    #[test]
    fn a_count_takes_its_languages_form() {
        use Language::{French, Spanish};
        for (language, english, words) in [
            (French, "0 members", "0 membre"),
            (French, "2 members", "2 membres"),
            (French, "1.5 hours", "1.5 heure"),
            (French, "1,234 members", "1\u{a0}234 membres"),
            (Spanish, "0 members", "0 miembros"),
            (Spanish, "1.5 hours", "1.5 horas"),
            (Spanish, "1,234 members", "1234 miembros"),
            (Spanish, "12,345 members", "12.345 miembros"),
            (Spanish, "1 characters remaining", "Queda 1 carácter"),
        ] {
            assert_eq!(said(language, english), words);
        }
        let forms = |word: &str| form(Spanish, "one|other", Some(&word.to_owned())).to_owned();
        assert_eq!(forms("1"), "one");
        assert_eq!(forms("99+"), "other", "no count");
        assert_eq!(form(Spanish, "one|other", None), "other");
        assert_eq!(count_of("1.234.567"), Some((1_234_567, true)));
        assert_eq!(count_of("2,5"), Some((2, false)));
        assert_eq!(count_of("21:41"), None);
    }

    #[test]
    fn dates_and_until_read_in_each_language() {
        use Language::{French, Spanish};
        for (language, english, words) in [
            (Spanish, "14 November 2026", "14 de noviembre de 2026"),
            (Spanish, "October 5, 2026", "5 de octubre de 2026"),
            (Spanish, "5 minutes ago", "hace 5 minutos"),
            (Spanish, "Muted until 21:41", "Silenciado hasta las 21:41"),
            (
                Spanish,
                "Muted until 1:05 PM",
                "Silenciado hasta la 1:05 PM",
            ),
            (
                Spanish,
                "Muted until 5 December 2026, 21:41",
                "Silenciado hasta el 5 de diciembre de 2026, 21:41",
            ),
            (
                Spanish,
                "Until Tomorrow at 21:41",
                "Hasta mañana a las 21:41",
            ),
            (
                Spanish,
                "Until Monday at 21:41",
                "Hasta el lunes a las 21:41",
            ),
            (French, "1 May 2026, 14:30", "1er mai 2026, 14:30"),
            (
                French,
                "14 November 2026 at 21:00",
                "14 novembre 2026 à 21:00",
            ),
            (French, "in 2 days", "dans 2 jours"),
            (French, "Muted until 21:41", "Muet jusqu'à 21:41"),
            (
                French,
                "Muted until 1 December 2026, 21:41",
                "Muet jusqu'au 1er décembre 2026, 21:41",
            ),
            (French, "Until Tomorrow at 21:41", "Jusqu'à demain à 21:41"),
        ] {
            assert_eq!(said(language, english), words);
        }
    }

    #[test]
    fn a_locale_code_reads_as_its_language() {
        for italian in ["it", "it-IT", "it_IT.UTF-8", "IT-ch"] {
            assert_eq!(Language::of_code(italian), Language::Italian, "{italian}");
        }
        for english in ["en-US", "en_GB.UTF-8", "fr-FR", "es_ES", "C", "item"] {
            assert_eq!(Language::of_code(english), Language::English, "{english}");
        }
    }
}
