//! Spellcheck for what's written, as Discord's text areas have it: the
//! words a dictionary doesn't know are marked, a misspelled word offers the
//! dictionary's suggestions, and words added to this device's own
//! dictionary are never marked again.
//!
//! On Windows the system's spell checker answers (the Spell Checking API,
//! `ISpellChecker`, as Chromium and Discord's desktop app use there), for
//! each language Windows has a spell checker for. Elsewhere, and on Windows
//! for a language it lacks, Hunspell's dictionaries are read with
//! `spellbook`: the system's (`/usr/share/hunspell` and the like) or
//! `en_US.aff` and `en_US.dic` (`it_IT` for Italian) in a folder given.
//! A language with neither marks nothing.
//!
//! Only words are checked: code, links, mentions, channels, custom emoji,
//! timestamps, `:emoji:`, and words with digits or written all in capitals
//! (acronyms) never are.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    ops::Range,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

/// A language the spellcheck can check, as its menu offers them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    English,
    Italian,
}

impl Language {
    pub const ALL: [Language; 2] = [Language::English, Language::Italian];

    /// Its BCP 47 tag, as Windows and `layout.json` name it.
    pub fn tag(self) -> &'static str {
        match self {
            Language::English => "en-US",
            Language::Italian => "it-IT",
        }
    }

    /// Its Hunspell dictionary's name.
    fn hunspell(self) -> &'static str {
        match self {
            Language::English => "en_US",
            Language::Italian => "it_IT",
        }
    }

    /// Its name in English, for the menu to translate.
    pub fn name(self) -> &'static str {
        match self {
            Language::English => "English",
            Language::Italian => "Italian",
        }
    }

    pub fn from_tag(tag: &str) -> Option<Language> {
        Language::ALL
            .into_iter()
            .find(|language| language.tag().eq_ignore_ascii_case(tag))
    }
}

/// How many suggestions a misspelled word offers, as Discord's menu shows.
pub const SUGGESTIONS: usize = 5;

/// Each speller made, or changed, has a new generation, so what was marked
/// with another is marked again.
static GENERATION: AtomicU64 = AtomicU64::new(1);

/// How long a dictionary's answer about a word is kept: each key asked again
/// about every word of the draft. No longer, as a word added to Windows'
/// own dictionary in another app is right here too.
const KEPT_FOR: Duration = Duration::from_secs(30);
/// The most answers kept: more words than the longest message has.
const MOST_KEPT: usize = 4096;

/// A word's digest, so that no word written is kept.
fn digest(word: &str) -> u64 {
    use std::hash::{Hash as _, Hasher as _};
    let mut hasher = std::hash::DefaultHasher::new();
    word.hash(&mut hasher);
    hasher.finish()
}

fn next_generation() -> u64 {
    GENERATION.fetch_add(1, Ordering::Relaxed)
}

enum Backend {
    #[cfg(windows)]
    Native(native::Native),
    Hunspell(Box<spellbook::Dictionary>),
}

impl Backend {
    fn check(&self, word: &str) -> bool {
        match self {
            #[cfg(windows)]
            Backend::Native(native) => native.check(word),
            Backend::Hunspell(dictionary) => dictionary.check(word),
        }
    }

    fn suggest(&self, word: &str, out: &mut Vec<String>) {
        match self {
            #[cfg(windows)]
            Backend::Native(native) => native.suggest(word, out),
            Backend::Hunspell(dictionary) => dictionary.suggest(word, out),
        }
    }
}

/// The dictionaries of the languages chosen, and this device's own words.
pub struct Speller {
    dictionaries: Vec<(Language, Backend)>,
    /// The words added to the dictionary, in lower case.
    learned: HashSet<String>,
    generation: u64,
    /// What the dictionaries said of the words asked about lately, by their
    /// [`digest`], and when. The words added aren't in it.
    known: RefCell<HashMap<u64, (bool, Instant)>>,
}

impl Speller {
    /// The languages' dictionaries, each from the system or `folders`, and
    /// the words already added. Reading a Hunspell dictionary takes a
    /// moment, so it's done once, as spellcheck turns on or the languages
    /// change.
    pub fn new(
        languages: &[Language],
        folders: &[PathBuf],
        learned: impl IntoIterator<Item = String>,
    ) -> Self {
        let dictionaries = languages
            .iter()
            .filter_map(|&language| Some((language, backend(language, folders)?)))
            .collect();
        Self {
            dictionaries,
            learned: learned
                .into_iter()
                .map(|word| word.to_lowercase())
                .collect(),
            generation: next_generation(),
            known: RefCell::default(),
        }
    }

    /// A speller over one Hunspell dictionary given whole, as tests use.
    pub fn from_hunspell(language: Language, aff: &str, dic: &str) -> Option<Self> {
        let dictionary = spellbook::Dictionary::new(aff, dic).ok()?;
        Some(Self {
            dictionaries: vec![(language, Backend::Hunspell(Box::new(dictionary)))],
            learned: HashSet::new(),
            generation: next_generation(),
            known: RefCell::default(),
        })
    }

    /// Changes with every change to what it marks.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Whether `language` has a dictionary here.
    pub fn has(&self, language: Language) -> bool {
        self.dictionaries.iter().any(|(each, _)| *each == language)
    }

    /// Adds `word` to this device's dictionary, or with `false` takes it
    /// out.
    pub fn learn(&mut self, word: &str, learned: bool) {
        let word = word.to_lowercase();
        let changed = if learned {
            self.learned.insert(word)
        } else {
            self.learned.remove(&word)
        };
        if changed {
            self.generation = next_generation();
        }
    }

    /// Whether `word` was added to this device's dictionary.
    pub fn learned(&self, word: &str) -> bool {
        self.learned.contains(&word.to_lowercase())
    }

    /// Whether `word` is spelled right: added, or known in a language
    /// chosen. With no dictionary every word is.
    pub fn is_correct(&self, word: &str) -> bool {
        self.is_correct_at(word, Instant::now())
    }

    /// [`Self::is_correct`], from what the dictionaries said of the word in
    /// the last [`KEPT_FOR`] before `now`, else asking them.
    fn is_correct_at(&self, word: &str, now: Instant) -> bool {
        if self.dictionaries.is_empty() || self.learned(word) {
            return true;
        }
        let of = digest(word);
        if let Some((correct, at)) = self.known.borrow().get(&of)
            && now.duration_since(*at) < KEPT_FOR
        {
            return *correct;
        }
        let correct = self.looked_up(word);
        let mut known = self.known.borrow_mut();
        if known.len() < MOST_KEPT || known.contains_key(&of) {
            known.insert(of, (correct, now));
        }
        correct
    }

    /// Whether a dictionary knows `word`, each asked now.
    fn looked_up(&self, word: &str) -> bool {
        let known = |word: &str| self.dictionaries.iter().any(|(_, each)| each.check(word));
        if known(word) {
            return true;
        }
        // Italian elides with an apostrophe (`dell'anno`, `c'è`): the word
        // after it is checked alone, and what comes before is a short
        // article or preposition, or a word itself.
        match word.char_indices().find(|(_, c)| is_apostrophe(*c)) {
            Some((at, c)) => {
                let (before, after) = word.split_at(at + c.len_utf8());
                let stem = &before[..at];
                !after.is_empty()
                    && known(after)
                    && (stem.chars().count() <= 4 || known(before) || known(stem))
            }
            None => false,
        }
    }

    /// The byte ranges of the words in `text` that are misspelled.
    pub fn misspelled(&self, text: &str) -> Vec<Range<usize>> {
        if self.dictionaries.is_empty() {
            return Vec::new();
        }
        let now = Instant::now();
        self.known
            .borrow_mut()
            .retain(|_, (_, at)| now.duration_since(*at) < KEPT_FOR);
        words(text)
            .into_iter()
            .filter(|range| !self.is_correct_at(&text[range.clone()], now))
            .collect()
    }

    /// What `word` may have meant, each dictionary's best first, taken in
    /// turn so that one language doesn't fill them all, at most
    /// [`SUGGESTIONS`].
    pub fn suggestions(&self, word: &str) -> Vec<String> {
        let mut lists = Vec::new();
        for (_, dictionary) in &self.dictionaries {
            if dictionary.check(word) {
                continue;
            }
            let mut each: Vec<String> = Vec::new();
            dictionary.suggest(word, &mut each);
            lists.push(each);
        }
        let mut found = Vec::new();
        for at in 0..SUGGESTIONS {
            for each in &lists {
                if let Some(suggestion) = each.get(at)
                    && !found.contains(suggestion)
                {
                    found.push(suggestion.clone());
                }
            }
        }
        found.truncate(SUGGESTIONS);
        found
    }
}

fn backend(language: Language, folders: &[PathBuf]) -> Option<Backend> {
    #[cfg(windows)]
    if let Some(native) = native::Native::new(language.tag()) {
        return Some(Backend::Native(native));
    }
    let name = language.hunspell();
    let mut places: Vec<PathBuf> = folders.to_vec();
    places.extend(system_folders());
    places.iter().find_map(|folder| hunspell(folder, name))
}

/// Where Linux and the BSDs keep Hunspell's dictionaries.
fn system_folders() -> Vec<PathBuf> {
    if cfg!(windows) {
        return Vec::new();
    }
    let mut folders = Vec::new();
    let data =
        std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".to_owned());
    for root in data.split(':').filter(|root| !root.is_empty()) {
        for sub in ["hunspell", "myspell", "myspell/dicts"] {
            folders.push(Path::new(root).join(sub));
        }
    }
    folders
}

fn hunspell(folder: &Path, name: &str) -> Option<Backend> {
    let aff = std::fs::read(folder.join(format!("{name}.aff"))).ok()?;
    let dic = std::fs::read(folder.join(format!("{name}.dic"))).ok()?;
    // Older dictionaries are in ISO 8859; their non-ASCII letters are read
    // as Latin-1, as they're written.
    let text = |bytes: Vec<u8>| match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(error) => error
            .into_bytes()
            .iter()
            .map(|&byte| char::from(byte))
            .collect(),
    };
    match spellbook::Dictionary::new(&text(aff), &text(dic)) {
        Ok(dictionary) => Some(Backend::Hunspell(Box::new(dictionary))),
        Err(error) => {
            tracing::warn!(%error, name, "could not read a Hunspell dictionary");
            None
        }
    }
}

fn is_apostrophe(c: char) -> bool {
    matches!(c, '\'' | '\u{2019}')
}

/// The words of `text` a spellcheck looks at, by byte ranges, in order:
/// runs of letters and the apostrophes inside them, outside code, links,
/// Discord's `<...>` tokens and `:emoji:`, leaving out words with digits
/// or underscores, `@` and `#` words, single letters and words in
/// capitals.
pub fn words(text: &str) -> Vec<Range<usize>> {
    let skipped = skipped(text);
    let mut words = Vec::new();
    let mut start: Option<usize> = None;
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let next = chars.peek().map(|&(_, c)| c);
        let inside = c.is_alphabetic()
            || ((c.is_ascii_digit() || c == '_') && start.is_some())
            || (is_apostrophe(c) && start.is_some() && next.is_some_and(char::is_alphabetic));
        match (inside, start) {
            (true, None) => start = Some(at),
            (false, Some(from)) => {
                words.push(from..at);
                start = None;
            }
            _ => {}
        }
    }
    if let Some(from) = start {
        words.push(from..text.len());
    }
    words.retain(|range| {
        let word = &text[range.clone()];
        let before = text[..range.start].chars().next_back();
        let mut rest = text[range.end..].chars();
        let after = rest.next();
        let letters = || word.chars().filter(|c| c.is_alphabetic());
        !skipped
            .iter()
            .any(|skip| skip.start < range.end && range.start < skip.end)
            && letters().count() > 1
            && !word.chars().any(|c| c.is_ascii_digit() || c == '_')
            && !letters().all(char::is_uppercase)
            && !before.is_some_and(|c| c.is_ascii_digit() || matches!(c, '@' | '#' | '/' | '\\' | '.'))
            // An address, a path or a file's name.
            && !matches!(after, Some('@' | '/' | '\\' | '_'))
            && !(after == Some('.') && rest.next().is_some_and(char::is_alphanumeric))
    });
    words
}

/// The word of `text` the byte offset `at` is in or at the end of, as
/// [`words`] finds them.
pub fn word_at(text: &str, at: usize) -> Option<Range<usize>> {
    words(text)
        .into_iter()
        .find(|range| range.start <= at && at <= range.end)
}

/// The parts of `text` no word is looked for in: code, links, Discord's
/// `<...>` tokens and `:emoji:`.
fn skipped(text: &str) -> Vec<Range<usize>> {
    let mut skipped = Vec::new();
    let bytes = text.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        let rest = &text[at..];
        let found = if rest
            .strip_prefix("```")
            .is_some_and(|fenced| !fenced.contains("```"))
        {
            // A block still being written.
            Some(text.len())
        } else if rest.starts_with('`') {
            // As a message reads it: two backticks open code too.
            Some(crate::blocks::past_code(text, at))
        } else if rest.starts_with('<') {
            rest.find(['>', ' ', '\n'])
                .filter(|&end| rest.as_bytes()[end] == b'>')
                .map(|end| at + end + 1)
        } else if rest.starts_with("http://")
            || rest.starts_with("https://")
            || rest.starts_with("www.")
        {
            Some(at + rest.find(char::is_whitespace).unwrap_or(rest.len()))
        } else if let Some(after) = rest.strip_prefix(':') {
            let name = after
                .find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '~' || c == '-'))
                .map(|end| end + 1);
            name.filter(|&end| end > 1 && rest[end..].starts_with(':'))
                .map(|end| at + end + 1)
        } else {
            None
        };
        match found {
            Some(end) => {
                skipped.push(at..end);
                at = end;
            }
            None => at += rest.chars().next().map_or(1, char::len_utf8),
        }
    }
    skipped
}

#[cfg(windows)]
mod native {
    //! Windows' Spell Checking API, on the thread that made it.

    use windows::{
        Win32::{
            Foundation::S_OK,
            Globalization::{ISpellChecker, ISpellCheckerFactory, SpellCheckerFactory},
            System::Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoTaskMemFree,
            },
        },
        core::{HSTRING, PWSTR},
    };

    pub struct Native(ISpellChecker);

    impl Native {
        /// Windows' spell checker for `tag`, if Windows has one.
        pub fn new(tag: &str) -> Option<Self> {
            // SAFETY: COM is started on this thread (again, if the window
            // already did, which is harmless), and each call gets a valid
            // string that outlives it.
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                let factory: ISpellCheckerFactory =
                    CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER).ok()?;
                let tag = HSTRING::from(tag);
                if !factory.IsSupported(&tag).ok()?.as_bool() {
                    return None;
                }
                factory.CreateSpellChecker(&tag).ok().map(Native)
            }
        }

        pub fn check(&self, word: &str) -> bool {
            // SAFETY: a valid string for the call; the error, if any, is
            // released with its `Option`.
            unsafe {
                let Ok(errors) = self.0.Check(&HSTRING::from(word)) else {
                    return true;
                };
                let mut error = None;
                !(errors.Next(&mut error) == S_OK && error.is_some())
            }
        }

        pub fn suggest(&self, word: &str, out: &mut Vec<String>) {
            // SAFETY: each string the list hands over is read once and
            // freed with the allocator COM gave it from.
            unsafe {
                let Ok(list) = self.0.Suggest(&HSTRING::from(word)) else {
                    return;
                };
                loop {
                    let mut item = [PWSTR::null()];
                    let mut fetched = 0u32;
                    if list.Next(&mut item, Some(&mut fetched)) != S_OK || fetched == 0 {
                        break;
                    }
                    if let Ok(text) = item[0].to_string() {
                        out.push(text);
                    }
                    CoTaskMemFree(Some(item[0].0 as *const _));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{KEPT_FOR, Language, MOST_KEPT, Speller, digest, word_at, words};

    const AFF: &str = "SET UTF-8\nTRY esianrtolcdugmphbyfvkwz'\n\nSFX S Y 1\nSFX S 0 s .\n";
    const DIC: &str = "6\nhello\nworld/S\nthe\ncat/S\ndog\nsat\n";

    fn speller() -> Speller {
        Speller::from_hunspell(Language::English, AFF, DIC).expect("the dictionary reads")
    }

    fn marked(speller: &Speller, text: &str) -> Vec<String> {
        speller
            .misspelled(text)
            .into_iter()
            .map(|range| text[range].to_owned())
            .collect()
    }

    #[test]
    fn misspelled_words_are_marked_and_known_ones_are_not() {
        let speller = speller();
        assert_eq!(marked(&speller, "hello wrold, the cats sat"), ["wrold"]);
        assert_eq!(marked(&speller, "Hello World"), Vec::<String>::new());
        assert!(speller.suggestions("wrold").contains(&"world".to_owned()));
    }

    #[test]
    fn code_links_mentions_emoji_and_acronyms_are_left_alone() {
        let speller = speller();
        let text = "hello `zzzz` https://exmaple.com/qwer <@123> <:blobz:1> :blobz: @samm #genral NASA x2y ```\nqqqq\n``` dgo";
        assert_eq!(marked(&speller, text), ["dgo"]);
    }

    /// What stands between two backticks on each side was marked.
    #[test]
    fn code_of_two_backticks_is_left_alone() {
        let speller = speller();
        assert_eq!(marked(&speller, "``zzzz ` qqqq`` dgo"), ["dgo"]);
        assert_eq!(marked(&speller, "a ` dgo"), ["dgo"], "one opens none");
        assert!(marked(&speller, "```\nqqqq dgo").is_empty(), "still open");
    }

    #[test]
    fn a_word_added_to_the_dictionary_is_no_longer_marked() {
        let mut speller = speller();
        let before = speller.generation();
        speller.learn("Backcord", true);
        assert_ne!(
            speller.generation(),
            before,
            "what's marked is marked again"
        );
        assert_eq!(marked(&speller, "hello backcord"), Vec::<String>::new());
        speller.learn("backcord", false);
        assert_eq!(marked(&speller, "hello Backcord"), ["Backcord"]);
    }

    /// The second time the dictionaries aren't asked, what's marked is the
    /// same, and a word added or taken out counts at once.
    #[test]
    fn a_word_asked_about_twice_is_looked_up_once() {
        let mut speller = speller();
        let text = "hello wrold, the wrold cats dell'wrold l'hello sat";
        let fresh: Vec<_> = words(text)
            .into_iter()
            .filter(|range| !speller.looked_up(&text[range.clone()]))
            .collect();
        assert_eq!(speller.misspelled(text), fresh);
        assert_eq!(speller.misspelled(text), fresh, "from what's kept");
        assert_eq!(speller.known.borrow().len(), 7, "each word once");

        speller.learn("wrold", true);
        assert_eq!(marked(&speller, text), ["dell'wrold"]);
        speller.learn("wrold", false);
        assert_eq!(speller.misspelled(text), fresh);

        // An answer kept is what's given, until it's too old.
        let now = Instant::now();
        speller
            .known
            .borrow_mut()
            .insert(digest("hello"), (false, now));
        assert!(!speller.is_correct_at("hello", now));
        let later = now + KEPT_FOR;
        assert!(!speller.is_correct_at("hello", later - Duration::from_millis(1)));
        assert!(speller.is_correct_at("hello", later), "asked again");
        assert!(speller.is_correct_at("hello", later), "and kept anew");
    }

    #[test]
    fn a_text_of_more_words_than_are_kept_is_checked_whole() {
        let speller = speller();
        let letter = |at: usize| char::from(b'a' + (at % 26) as u8);
        let text: Vec<String> = (0..MOST_KEPT + 50)
            .map(|at| {
                let name: String = [at / 17_576, at / 676, at / 26, at]
                    .map(letter)
                    .iter()
                    .collect();
                format!("zq{name}")
            })
            .collect();
        let text = text.join(" ");
        assert_eq!(speller.misspelled(&text).len(), MOST_KEPT + 50);
        assert_eq!(speller.known.borrow().len(), MOST_KEPT);
        assert_eq!(speller.misspelled(&text).len(), MOST_KEPT + 50);
    }

    /// What one more word in a draft of 20 and of 300 costs, with this
    /// computer's dictionaries of both languages, or the test's: every word
    /// looked up, as it was at each key, and the new one alone.
    #[test]
    #[ignore = "measures what spellcheck costs; run it by name with --ignored --nocapture"]
    fn spelling_cost() {
        const ROUNDS: usize = 50;
        let system = Speller::new(&Language::ALL, &[], []);
        let (from, speller) = if Language::ALL.iter().all(|language| system.has(*language)) {
            ("this computer's dictionaries", system)
        } else {
            ("the test's dictionary", speller())
        };
        let median = |mut times: Vec<Duration>| {
            times.sort();
            times[times.len() / 2]
        };
        let some = [
            "hello", "wrold", "casa", "the", "perché", "giocare", "serata",
        ];
        for count in [20, 300] {
            // Different words, as a draft's mostly are.
            let draft: String = (0..count)
                .map(|at| {
                    let end = char::from(b'a' + (at / some.len() % 26) as u8);
                    [some[at % some.len()], &end.to_string(), " "].concat()
                })
                .collect();
            let (mut every, mut new) = (Vec::new(), Vec::new());
            speller.misspelled(&draft);
            for round in 0..ROUNDS {
                let last = [round / 26, round % 26].map(|at| char::from(b'a' + at as u8));
                let text = format!("{draft}qu{}{}", last[0], last[1]);
                let started = Instant::now();
                let before: Vec<_> = words(&text)
                    .into_iter()
                    .filter(|range| {
                        let word = &text[range.clone()];
                        !speller.learned(word) && !speller.looked_up(word)
                    })
                    .collect();
                every.push(started.elapsed());
                let started = Instant::now();
                let now = speller.misspelled(&text);
                new.push(started.elapsed());
                assert_eq!(before, now);
            }
            let (every, new) = (median(every), median(new));
            eprintln!("{count} words, {from}: every word {every:?}, the new one {new:?}");
        }
    }

    #[test]
    fn an_elided_word_is_checked_after_its_apostrophe() {
        let speller = speller();
        assert_eq!(marked(&speller, "l'hello dell'wrold"), ["dell'wrold"]);
    }

    #[test]
    fn the_word_under_the_caret_is_found_at_its_end_too() {
        let text = "hello wrold";
        assert_eq!(word_at(text, 8), Some(6..11));
        assert_eq!(word_at(text, 11), Some(6..11));
        assert_eq!(word_at(text, 5), Some(0..5));
        assert_eq!(words("é così"), vec![3..8]);
    }

    /// The first language's suggestions filled the list, and the second's
    /// never showed.
    #[test]
    fn each_languages_suggestions_show() {
        let read = |language, dic| {
            Speller::from_hunspell(language, AFF, dic).expect("the dictionary reads")
        };
        let mut speller = read(Language::English, "6\nbat\ncat\nhat\nmat\nrat\nsat\n");
        assert_eq!(speller.suggestions("zat").len(), super::SUGGESTIONS);
        let italian = read(Language::Italian, "1\nzata\n");
        speller.dictionaries.extend(italian.dictionaries);
        let found = speller.suggestions("zat");
        assert!(found.contains(&"zata".to_owned()), "{found:?}");
        assert_eq!(found.len(), super::SUGGESTIONS);
    }

    #[test]
    fn with_no_dictionary_nothing_is_marked() {
        let speller = Speller::new(&[], &[], []);
        assert!(speller.misspelled("wrold").is_empty());
        assert!(!speller.has(Language::Italian));
    }
}
