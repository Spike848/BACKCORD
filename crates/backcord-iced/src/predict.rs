//! Word Suggestions, in Plugins: as a phone's keyboard does, up to three
//! words over the composer, under Message Preview's box, that finish the
//! word being typed or follow the last one. A click puts the word in, with
//! a space after it. They're learned on this computer from what this
//! account writes, its own messages as the chats show them, over a few
//! common Italian and English words and phrases; nothing is sent anywhere.
//! A word is written as it's being typed: the letters typed stay as they
//! are and the rest follows them, in capitals after two or more typed in
//! capitals; a word learned with capitals inside a sentence (a name,
//! "iPhone") keeps them when it's typed in lower case or comes next.

use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
};

use backcord_core::backcord_discord::kept_file;
use iced::{
    Alignment, Element, Length, Padding, Task,
    widget::{button, container, row, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    composer::{self, COMPOSER, Event, Writing},
    controls::lit_style,
};

/// How many words show at once.
pub const SHOWN: usize = 3;
/// The file the learned words are kept in, in BACKCORD's folder.
const FILE: &str = "word_suggestions.json";
/// What's learned and not in its file yet, by the file.
static WAITING: Mutex<BTreeMap<PathBuf, Kept>> = Mutex::new(BTreeMap::new());
/// Held by the one writing: they share the file written beside it.
static WRITING: Mutex<()> = Mutex::new(());
/// The most words, and pairs of words, kept; the least used go first.
const MOST_WORDS: usize = 4000;
const MOST_PAIRS: usize = 12_000;
/// How many messages are remembered as learned, so none is learned twice.
const MOST_LEARNED: usize = 3000;
/// A word written counts this much more than one it starts with.
const WRITTEN: u32 = 2;
/// A word that followed the last one weighs this much more than one that
/// is only common.
const FOLLOWS: u32 = 6;

/// What it starts with: common words, then common phrases, whose words
/// also teach which follows which.
const WORDS: &str = "il lo la i gli le un una uno di a da in con su per tra fra e o ma \
    che chi non si no sì ci ne mi ti vi se come dove quando perché anche ancora \
    già sempre mai poi ora adesso oggi domani ieri stasera dopo prima molto poco \
    tanto tutto tutti bene male meglio grazie prego ciao buongiorno buonasera \
    buonanotte sono sei è siamo siete hanno ho hai ha abbiamo avete fare faccio \
    fai fa facciamo andiamo vado vai va vieni vengo stai sto sta dire detto \
    visto sapere so sai capito vero proprio niente qualcosa cosa casa lavoro \
    gioco giocare partita server canale messaggio scusa scusate aspetta \
    arrivo comunque allora quindi però infatti forse certo esatto davvero \
    the a an and or but of to in on at for with from by is are was were be \
    been have has had do does did not no yes you your i me my we our they \
    them he she it this that what when where why how who can could would \
    should will just like know think good great thanks thank please sorry \
    hello hi hey okay sure maybe really right now today tomorrow tonight \
    later game play server channel message something nothing everything";
const PHRASES: &[&str] = &[
    "come stai",
    "tutto bene",
    "tutto bene grazie",
    "va bene",
    "a dopo",
    "ci vediamo",
    "ci vediamo dopo",
    "ci sentiamo",
    "grazie mille",
    "non lo so",
    "non ti preoccupare",
    "ho capito",
    "che fai",
    "dove sei",
    "sto arrivando",
    "buona notte",
    "buona giornata",
    "buona serata",
    "a domani",
    "di niente",
    "per favore",
    "how are you",
    "see you later",
    "see you tomorrow",
    "thank you",
    "thank you so much",
    "i don't know",
    "good night",
    "good morning",
    "what are you doing",
    "on my way",
    "no problem",
    "let me know",
];

/// The words learned, how often each came, and which followed which.
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Kept {
    words: Vec<(String, u32)>,
    pairs: Vec<(String, String, u32)>,
    learned: Vec<String>,
    /// The words last written with capitals inside a sentence, by the
    /// word in lower case; a file from before they were kept has none.
    #[serde(default)]
    forms: Vec<(String, String)>,
}

/// Word Suggestions' words, read from its file the first time they're
/// needed.
#[derive(Default)]
pub struct Predict {
    loaded: bool,
    words: HashMap<String, u32>,
    pairs: HashMap<String, HashMap<String, u32>>,
    /// How a word is written when it was last written with capitals
    /// inside a sentence, by the word in lower case.
    forms: HashMap<String, String>,
    /// The messages learned, the newest last.
    learned: VecDeque<String>,
    learned_set: HashSet<String>,
    /// The words last suggested, and the [`digest`] of the text they're for:
    /// every view asks for them, and they change only with that text or with
    /// what's learned.
    made: RefCell<Option<(u64, Vec<String>)>>,
}

/// A text's digest, so that no draft is kept here.
fn digest(text: &str) -> u64 {
    use std::hash::{Hash as _, Hasher as _};
    let mut hasher = std::hash::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Writes the words that wait to be, on this thread: as BACKCORD closes too.
pub(crate) fn flush() {
    let _writing = lock(&WRITING);
    loop {
        // Let go of before it's written: the window's thread adds to it.
        let next = lock(&WAITING).pop_first();
        let Some((path, kept)) = next else {
            return;
        };
        write(&path, &kept);
    }
}

fn write(path: &Path, kept: &Kept) {
    if let Ok(bytes) = serde_json::to_vec(kept)
        && let Err(error) = kept_file::write(path, bytes)
    {
        tracing::debug!(%error, "Word Suggestions couldn't keep its words");
    }
}

/// Whether Word Suggestions is on.
pub fn on(prefs: &crate::layout::Prefs) -> bool {
    prefs.word_suggestions.unwrap_or(false)
}

/// A word as it's written: letters and apostrophes alone; none for
/// anything else (links, mentions, emoji, numbers, code).
fn written(chunk: &str) -> Option<&str> {
    if chunk.contains("://") || chunk.starts_with(['<', ':', '@', '#', '`', '/', '!']) {
        return None;
    }
    let trimmed = chunk.trim_matches(|c: char| !c.is_alphabetic() && c != '\'');
    let trimmed = trimmed.trim_matches('\'');
    (!trimmed.is_empty() && trimmed.chars().all(|c| c.is_alphabetic() || c == '\''))
        .then_some(trimmed)
}

/// A word as it's learned and matched: as written, in lower case.
fn word(chunk: &str) -> Option<String> {
    written(chunk).map(str::to_lowercase)
}

/// Whether letters typed are in capitals: two or more, none in lower case.
fn shouting(typed: &str) -> bool {
    typed.chars().filter(|c| c.is_alphabetic()).count() >= 2
        && !typed.chars().any(char::is_lowercase)
}

/// `candidate`, a word in lower case that starts with `typed` in lower
/// case, written as the typing is: the letters typed stay exactly as they
/// are, and the rest is in capitals when the typed ones are, otherwise as
/// the word was learned (`form`). Typed all in lower case, a word learned
/// with capitals is written as it was learned, as a phone's keyboard
/// writes a name.
fn cased(typed: &str, candidate: &str, form: Option<&str>) -> String {
    // A form whose letters don't line up with the word's is left out.
    let form = form
        .filter(|form| form.chars().count() == candidate.chars().count())
        .unwrap_or(candidate);
    if shouting(typed) {
        return format!(
            "{typed}{}",
            candidate
                .chars()
                .skip(typed.to_lowercase().chars().count())
                .flat_map(char::to_uppercase)
                .collect::<String>()
        );
    }
    if !typed.chars().any(char::is_uppercase) && form != candidate {
        return form.to_owned();
    }
    let rest: String = form
        .chars()
        .skip(typed.to_lowercase().chars().count())
        .collect();
    format!("{typed}{rest}")
}

/// Whether a chunk ends a sentence, so the next word doesn't follow it.
fn ends_sentence(chunk: &str) -> bool {
    chunk.ends_with(['.', '!', '?', ';', ':'])
}

impl Predict {
    /// Ready to use: what it starts with and what's kept in `root`.
    pub fn load(&mut self, root: &Path) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        for each in WORDS.split_whitespace() {
            self.learn_text(each, 1);
        }
        for phrase in PHRASES {
            self.learn_text(phrase, 1);
        }
        let path = root.join(FILE);
        // One that couldn't be read isn't written over by the next save.
        let kept: Kept = kept_file::read(&path);
        // What's kept counts the words it starts with already: it takes
        // their place, so they don't gain a count at each start.
        for (word, count) in kept.words {
            self.words.insert(word, count);
        }
        for (first, then, count) in kept.pairs {
            self.pairs.entry(first).or_default().insert(then, count);
        }
        for item in kept.learned {
            self.note_learned(item);
        }
        self.forms.extend(kept.forms);
        *self.made.get_mut() = None;
    }

    /// Learns the words of `body`, each counting `weight`.
    /// A word written inside a sentence keeps how it's written when that
    /// has capitals, and forgets it when it's in lower case; a word at a
    /// sentence's start, or in a message all in capitals, tells nothing.
    fn learn_text(&mut self, body: &str, weight: u32) {
        let mut last: Option<String> = None;
        let mut start = true;
        let all_capitals = !body.chars().any(char::is_lowercase);
        for chunk in body.split_whitespace() {
            let Some(as_written) = written(chunk) else {
                last = None;
                start |= ends_sentence(chunk);
                continue;
            };
            let word = as_written.to_lowercase();
            if !start && !all_capitals {
                if as_written == word {
                    self.forms.remove(&word);
                } else {
                    self.forms.insert(word.clone(), as_written.to_owned());
                }
            }
            start = ends_sentence(chunk);
            *self.words.entry(word.clone()).or_default() += weight;
            if let Some(last) = &last {
                *self
                    .pairs
                    .entry(last.clone())
                    .or_default()
                    .entry(word.clone())
                    .or_default() += weight;
            }
            last = (!ends_sentence(chunk)).then_some(word);
        }
    }

    fn note_learned(&mut self, item: String) {
        if self.learned_set.insert(item.clone()) {
            self.learned.push_back(item);
        }
        while self.learned.len() > MOST_LEARNED {
            if let Some(old) = self.learned.pop_front() {
                self.learned_set.remove(&old);
            }
        }
    }

    /// Learns the messages of this account's not learned yet, by item and
    /// text; whether any was.
    pub fn learn<'a>(&mut self, own: impl IntoIterator<Item = (&'a str, &'a str)>) -> bool {
        let mut any = false;
        for (item, body) in own {
            if self.learned_set.contains(item) || body.trim().is_empty() {
                continue;
            }
            self.note_learned(item.to_owned());
            self.learn_text(body, WRITTEN);
            any = true;
        }
        if any {
            self.trim();
            *self.made.get_mut() = None;
        }
        any
    }

    /// Keeps the most used words and pairs, past the most kept.
    fn trim(&mut self) {
        if self.words.len() > MOST_WORDS {
            let mut counts: Vec<u32> = self.words.values().copied().collect();
            counts.sort_unstable_by(|a, b| b.cmp(a));
            // As with the pairs below: the most used up to the most kept,
            // and of those as used as the last one kept, the first met, so
            // a vocabulary mostly at the least count isn't emptied.
            let least = counts[MOST_WORDS - 1];
            let mut room = counts
                .iter()
                .take(MOST_WORDS)
                .filter(|count| **count == least)
                .count();
            self.words.retain(|_, count| {
                if *count > least {
                    return true;
                }
                let kept = *count == least && room > 0;
                room -= usize::from(kept);
                kept
            });
        }
        let pairs: usize = self.pairs.values().map(HashMap::len).sum();
        if pairs > MOST_PAIRS {
            // The most used up to the most kept; of those as used as the
            // last one kept, the first met.
            let mut counts: Vec<u32> = self
                .pairs
                .values()
                .flat_map(|then| then.values().copied())
                .collect();
            counts.sort_unstable_by(|a, b| b.cmp(a));
            let least = counts[MOST_PAIRS - 1];
            let mut room = counts
                .iter()
                .take(MOST_PAIRS)
                .filter(|count| **count == least)
                .count();
            for then in self.pairs.values_mut() {
                then.retain(|_, count| {
                    if *count > least {
                        return true;
                    }
                    let kept = *count == least && room > 0;
                    room -= usize::from(kept);
                    kept
                });
            }
            self.pairs.retain(|_, then| !then.is_empty());
        }
        let words = &self.words;
        self.forms.retain(|word, _| words.contains_key(word));
    }

    /// Writes what's learned to its file in `root`, off the window's thread.
    pub fn save(&self, root: &Path) {
        // In place of one that waits: whichever thread comes first writes the
        // newest, and an older one never lands after it.
        lock(&WAITING).insert(root.join(FILE), self.kept());
        backcord_core::backcord_discord::threads::on_its_own("backcord-words", flush);
    }

    /// What's learned, as its file keeps it.
    fn kept(&self) -> Kept {
        Kept {
            words: self.words.iter().map(|(w, c)| (w.clone(), *c)).collect(),
            pairs: self
                .pairs
                .iter()
                .flat_map(|(first, then)| {
                    then.iter()
                        .map(move |(word, count)| (first.clone(), word.clone(), *count))
                })
                .collect(),
            learned: self.learned.iter().cloned().collect(),
            forms: self
                .forms
                .iter()
                .map(|(word, form)| (word.clone(), form.clone()))
                .collect(),
        }
    }

    /// [`Self::suggest`], worked out once for a text.
    pub fn suggested(&self, before: &str) -> Vec<String> {
        let of = digest(before);
        if let Some((made, words)) = &*self.made.borrow()
            && *made == of
        {
            return words.clone();
        }
        let words = self.suggest(before);
        *self.made.borrow_mut() = Some((of, words.clone()));
        words
    }

    /// The words for `before`, the text before the caret: those finishing
    /// the word being typed, or, after a space, those that followed the
    /// last word; the likeliest first, each written as the typing is
    /// ([`cased`]): a next word in lower case, unless it starts a sentence
    /// or was learned with capitals.
    pub fn suggest(&self, before: &str) -> Vec<String> {
        if before.trim().is_empty() {
            return Vec::new();
        }
        let typing = !before.ends_with(char::is_whitespace);
        let mut chunks = before.split_whitespace().rev();
        let partial = if typing { chunks.next() } else { None };
        let previous = chunks.next();
        let last = previous
            .filter(|chunk| !ends_sentence(chunk))
            .and_then(word);
        let follows = last.as_ref().and_then(|last| self.pairs.get(last));
        let score = |candidate: &str, count: u32| {
            count
                + FOLLOWS
                    * follows
                        .and_then(|then| then.get(candidate))
                        .copied()
                        .unwrap_or(0)
        };
        let mut found: Vec<(u32, &str)> = match partial {
            Some(partial) => {
                if word(partial).is_none()
                    || !partial.chars().all(|c| c.is_alphabetic() || c == '\'')
                {
                    return Vec::new();
                }
                let prefix = partial.to_lowercase();
                self.words
                    .iter()
                    .filter(|(candidate, _)| {
                        candidate.len() > prefix.len() && candidate.starts_with(&prefix)
                    })
                    .map(|(candidate, count)| (score(candidate, *count), candidate.as_str()))
                    .collect()
            }
            None => follows
                .map(|then| {
                    then.iter()
                        .map(|(candidate, count)| (score(candidate, *count), candidate.as_str()))
                        .collect()
                })
                .unwrap_or_default(),
        };
        found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
        let sentence = partial.is_none() && previous.is_some_and(ends_sentence);
        found
            .into_iter()
            .take(SHOWN)
            .map(|(_, candidate)| {
                let form = self.forms.get(candidate).map(String::as_str);
                let written = cased(partial.unwrap_or(""), candidate, form);
                if sentence {
                    let mut letters = written.chars();
                    letters.next().map_or_else(String::new, |first| {
                        first.to_uppercase().chain(letters).collect()
                    })
                } else {
                    written
                }
            })
            .collect()
    }
}

/// As the draft changes: learns this account's messages the chat shows
/// that it hasn't yet, and keeps them.
pub fn follow(app: &mut App) {
    if !on(&app.layout.prefs) {
        return;
    }
    let root = app.client.root().to_owned();
    let predict = &mut app.composer.predict;
    predict.load(&root);
    let learned = predict.learn(
        app.timeline
            .messages
            .iter()
            .filter(|message| message.own && message.notice.is_none())
            .map(|message| (message.item.as_str(), message.body.as_str())),
    );
    // The file is written whole: a chat window's copy, read as it opened,
    // would take away what the main window learned since.
    if learned && !crate::chatwin::is_child() {
        predict.save(&root);
    }
}

/// The text before the composer's caret.
fn before_caret(app_draft: &crate::field::Draft) -> String {
    let text = app_draft.text();
    let caret = app_draft.caret().min(text.len());
    let mut at = caret;
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    text[..at].to_owned()
}

/// The words to show over the composer now; none while it's off or
/// another suggestion list is open.
pub fn shown(ctx: crate::ctx::Ctx<'_>) -> Vec<String> {
    if !on(&ctx.layout.prefs) || crate::suggest::any_shown(ctx) {
        return Vec::new();
    }
    let draft = composer::writing(ctx, Writing::Draft);
    ctx.composer.predict.suggested(&before_caret(draft))
}

/// The strip of words, the likeliest in the middle as a phone shows them.
pub fn bar<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let mut words = shown(ctx);
    if words.is_empty() {
        return None;
    }
    if words.len() == SHOWN {
        words.swap(0, 1);
    }
    let theme = ctx.look.theme;
    let ground = theme.sidebar;
    let buttons = words.into_iter().map(|word| {
        button(container(text(word.clone()).size(14).color(theme.text)).center_x(Length::Fill))
            .width(Length::FillPortion(1))
            .padding(Padding::from([5, 10]))
            .on_press(Message::Write(Event::Predict(word.clone())))
            .style(lit_style(Some(ground), theme.wash(0.12), 6.0))
            .by_keys(word, theme.text)
    });
    Some(
        row(buttons)
            .spacing(6)
            .align_y(Alignment::Center)
            .width(Length::Fill)
            .into(),
    )
}

/// A word chosen: it takes the place of the word being typed, or goes
/// after the last one, with a space after it.
pub fn choose(app: &mut App, chosen: &str) -> Task<Message> {
    let draft = composer::writing(app.ctx(), Writing::Draft);
    let text = draft.text();
    let before = before_caret(draft);
    let caret = before.len();
    let start = if before.ends_with(char::is_whitespace) {
        caret
    } else {
        before.rfind(char::is_whitespace).map_or(0, |at| {
            at + before[at..].chars().next().map_or(1, char::len_utf8)
        })
    };
    let mut changed = text;
    let inserted = format!("{chosen} ");
    changed.replace_range(start..caret, &inserted);
    composer::replace_text(app, Writing::Draft, changed, start + inserted.len());
    Task::batch([app.sync(), iced::widget::operation::focus(COMPOSER)])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready() -> Predict {
        let mut predict = Predict {
            loaded: true,
            ..Predict::default()
        };
        for phrase in PHRASES {
            predict.learn_text(phrase, 1);
        }
        predict
    }

    #[test]
    fn it_finishes_a_word_and_offers_the_next() {
        let mut predict = ready();
        assert!(predict.learn([("d:1", "stasera giochiamo a Valorant, ci state?")]));
        assert!(!predict.learn([("d:1", "stasera giochiamo a Valorant, ci state?")]));
        assert_eq!(predict.suggest("gioc"), ["giochiamo"]);
        assert_eq!(predict.suggest("Gioc"), ["Giochiamo"], "written as typed");
        // After a space: what followed the word.
        assert_eq!(predict.suggest("come ")[0], "stai");
        let after = predict.suggest("ci ");
        assert!(after.iter().any(|word| word == "vediamo"), "{after:?}");
        assert!(after.len() <= SHOWN);
        // Nothing for empty text, a mention, a link or an emoji.
        assert!(predict.suggest("").is_empty());
        assert!(predict.suggest("@gi").is_empty());
        assert!(predict.suggest(":gioc").is_empty());
        // What follows a word weighs more than a common word alone.
        predict.learn([
            ("d:2", "tutto bene"),
            ("d:3", "tutto tranquillo"),
            ("d:4", "tranquillo tranquillo"),
        ]);
        assert_eq!(predict.suggest("tutto tr")[0], "tranquillo");
    }

    /// The words kept from the last view are the ones worked out anew, as
    /// the text changes and as more is learned.
    #[test]
    fn the_words_suggested_follow_the_text_and_what_is_learned() {
        let mut predict = ready();
        for before in ["gra", "gra", "grazie ", "GRA", "", "gra", "ok. Gra"] {
            assert_eq!(predict.suggested(before), predict.suggest(before));
        }
        assert!(predict.suggested("zucc").is_empty());
        predict.learn([("d:1", "zucchine")]);
        assert_eq!(predict.suggested("zucc"), ["zucchine"], "learned since");
        // Kept: another view doesn't look for them again.
        *predict.made.get_mut() = Some((digest("zucc"), vec!["kept".into()]));
        assert_eq!(predict.suggested("zucc"), ["kept"]);

        let folder = tempfile::tempdir().unwrap();
        let mut unread = Predict::default();
        assert!(unread.suggested("graz").is_empty());
        unread.load(folder.path());
        assert_eq!(unread.suggested("graz"), ["grazie"], "read since");
    }

    /// What a view asks with the most words learned: worked out at each, as
    /// it was, and kept.
    #[test]
    #[ignore = "measures what Word Suggestions cost; run it by name with --ignored --nocapture"]
    fn suggestions_cost() {
        const VIEWS: u32 = 500;
        let mut predict = Predict::default();
        for at in 0..MOST_WORDS {
            predict.words.insert(format!("g{at}"), at as u32);
        }
        let time = |views: &dyn Fn() -> Vec<String>| {
            let started = std::time::Instant::now();
            for _ in 0..VIEWS {
                std::hint::black_box(views());
            }
            started.elapsed() / VIEWS
        };
        let anew = time(&|| predict.suggest("ci g"));
        let kept = time(&|| predict.suggested("ci g"));
        eprintln!("{MOST_WORDS} words, a view: anew {anew:?}, kept {kept:?}");
    }

    /// Each save had a thread, and whichever came last left its words.
    #[test]
    fn the_newest_words_are_the_ones_kept() {
        let folder = tempfile::tempdir().unwrap();
        let mut predict = ready();
        let busy = lock(&WRITING);
        predict.save(folder.path());
        predict.learn([("d:1", "stasera giochiamo")]);
        predict.save(folder.path());
        let waits = lock(&WAITING)
            .get(&folder.path().join(FILE))
            .map(|kept| kept.words.iter().any(|(word, _)| word == "giochiamo"));
        assert_eq!(waits, Some(true), "the newest, in place of the first");
        drop(busy);
        // As BACKCORD closes: on disk, whatever the threads did by now.
        flush();
        let mut read = Predict::default();
        read.load(folder.path());
        assert!(read.words.contains_key("giochiamo"));
    }

    #[test]
    fn a_word_is_written_as_it_is_typed() {
        let predict = ready();
        assert_eq!(predict.suggest("tutto be")[0], "bene");
        assert_eq!(predict.suggest("Be")[0], "Bene", "a capital first");
        assert_eq!(predict.suggest("BE")[0], "BENE", "all in capitals");
        assert_eq!(
            predict.suggest("tutto BEn")[0],
            "BEne",
            "as typed, then the rest"
        );
        assert!(
            predict.suggest("B").contains(&"Bene".to_owned()),
            "one capital isn't shouting"
        );
        assert_eq!(predict.suggest("GRAZIE MI")[0], "MILLE");
        assert_eq!(
            predict.suggest("grazie ")[0],
            "mille",
            "next, in lower case"
        );
    }

    #[test]
    fn a_word_learned_with_capitals_keeps_them() {
        let mut predict = ready();
        predict.learn([
            ("d:1", "Ho preso un iPhone nuovo"),
            ("d:2", "Proviamo BACKCORD stasera"),
            ("d:3", "Ciao a tutti"),
            ("d:4", "CIAO RAGAZZI COME VA"),
            ("d:5", "giochiamo a Valorant"),
        ]);
        assert_eq!(predict.suggest("un iph")[0], "iPhone");
        assert_eq!(predict.suggest("IPH")[0], "IPHONE");
        assert_eq!(predict.suggest("backc")[0], "BACKCORD");
        assert_eq!(
            predict.suggest("Backc")[0],
            "BackcORD",
            "the letters typed stay"
        );
        let next = predict.suggest("giochiamo a ");
        assert!(
            next.contains(&"Valorant".to_owned()),
            "a name comes next as it is: {next:?}"
        );
        assert_eq!(
            predict.suggest("cia")[0],
            "ciao",
            "a sentence's start is no name"
        );
        assert_eq!(predict.suggest("ragaz")[0], "ragazzi", "nor is shouting");
        // Written in lower case later, the word forgets its capitals.
        predict.learn([("d:6", "ho visto valorant")]);
        assert_eq!(predict.suggest("valo")[0], "valorant");
        // And the file keeps them.
        assert!(
            predict
                .kept()
                .forms
                .contains(&("iphone".into(), "iPhone".into()))
        );
    }

    #[test]
    fn a_sentences_start_is_written_with_a_capital() {
        let predict = ready();
        assert!(
            predict.suggest("ok. ").is_empty(),
            "a new sentence follows nothing"
        );
        assert_eq!(predict.suggest("Grazie mi")[0], "mille");
        assert_eq!(predict.suggest("Ok. Gra")[0], "Grazie");
    }

    #[test]
    fn the_words_it_starts_with_gain_nothing_at_each_start() {
        let folder = tempfile::tempdir().expect("a folder");
        let mut first = Predict::default();
        first.load(folder.path());
        first.learn([("d:1", "come stai oggi")]);
        let bytes = serde_json::to_vec(&first.kept()).expect("kept");
        std::fs::write(folder.path().join(FILE), bytes).expect("written");
        let mut again = Predict::default();
        again.load(folder.path());
        assert_eq!(again.words, first.words);
        assert_eq!(again.pairs, first.pairs);
    }

    /// Words that couldn't be read, or don't read as words, aren't lost to
    /// the next save.
    #[test]
    fn words_that_wont_read_are_not_written_over() {
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join(FILE);
        // A folder in the file's place is an error, not no file.
        std::fs::create_dir(&file).expect("in the way");
        let mut predict = Predict::default();
        predict.load(folder.path());
        std::fs::remove_dir(&file).expect("out of the way");
        std::fs::write(&file, b"the words learned").expect("written");
        write(&file, &predict.kept());
        assert_eq!(std::fs::read(&file).expect("kept"), b"the words learned");

        Predict::default().load(folder.path());
        let aside = std::fs::read(file.with_extension("json.broken")).expect("set aside");
        assert_eq!(aside, b"the words learned");
        write(&file, &predict.kept());
        assert!(file.is_file(), "a new file begins");
    }

    #[test]
    fn pairs_past_the_most_are_cut_to_the_most_used() {
        let mut predict = ready();
        let words: Vec<String> = (0..=MOST_PAIRS).map(|at| format!("w{at}")).collect();
        for word in &words {
            predict
                .pairs
                .entry("a".to_owned())
                .or_default()
                .insert(word.clone(), WRITTEN);
        }
        predict
            .pairs
            .entry("b".to_owned())
            .or_default()
            .insert("c".to_owned(), 9);
        predict.trim();
        let pairs: usize = predict.pairs.values().map(HashMap::len).sum();
        assert_eq!(pairs, MOST_PAIRS);
        assert_eq!(predict.pairs["b"]["c"], 9, "the most used stays");
    }

    #[test]
    fn words_past_the_most_are_cut_to_the_most_not_to_none() {
        let mut predict = Predict::default();
        // Every word at the same count, one past the most kept.
        for at in 0..=MOST_WORDS {
            predict.words.insert(format!("w{at}"), WRITTEN);
        }
        predict.words.insert("often".to_owned(), WRITTEN + 5);
        predict.trim();
        assert_eq!(predict.words.len(), MOST_WORDS);
        assert_eq!(predict.words["often"], WRITTEN + 5, "the most used stays");
    }
}
