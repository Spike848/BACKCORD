//! Settings' search: every page, every setting on it and every plug-in, by
//! its name in English or Italian and by the words people call it, with
//! accents, small words and slips of the fingers forgiven, best first; and
//! what a result's click does: its page, scrolled to it.
//!
//! What there is to find is taken from the pages themselves, laid out once
//! for their names ([`crate::form::listing`]), so a setting or a plug-in
//! added to one is found with nothing else to write: as many
//! pages in one message as go in [`TOGETHER`], a moment after Settings open
//! ([`Settings::gathers`]), and kept while they're open. [`ENTRIES`] adds
//! other words for a setting, and those a page shows only at times.

use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use backcord_core::{
    application::AppState,
    name_search::{self, fold},
    noise::Suppressor,
};
use backcord_iced_kit::i18n::{self, Language, tr};
use iced::{
    Rectangle, Task, Vector,
    advanced::widget::{
        Id, Operation,
        operation::{self, Outcome, scrollable::AbsoluteOffset},
    },
};

use super::{Event, Page, Platform, Pref, Section, Settings, pages::PluginSwitch};
use crate::{
    app::Message,
    ctx::Ctx,
    form::{self, Named},
    layout::{InputMode, Layout},
    themes::Themes,
};

/// A setting: its page, its label or heading as the page has it (in
/// English), and other words for it.
struct Entry {
    section: Section,
    label: &'static str,
    words: &'static str,
    /// The page has it only with its advanced settings shown.
    advanced: bool,
    /// The page has it only at times: found while it does.
    sometimes: bool,
}

/// An [`entry`] among its page's advanced settings.
const fn advanced(section: Section, label: &'static str, words: &'static str) -> Entry {
    Entry {
        advanced: true,
        ..entry(section, label, words)
    }
}

/// An [`entry`] its page has only at times: in a BACKCORD that updates
/// itself, with a translator chosen. Once the page is laid out without it,
/// it isn't found.
const fn sometimes(section: Section, label: &'static str, words: &'static str) -> Entry {
    Entry {
        sometimes: true,
        ..entry(section, label, words)
    }
}

const fn entry(section: Section, label: &'static str, words: &'static str) -> Entry {
    Entry {
        section,
        label,
        words,
        advanced: false,
        sometimes: false,
    }
}

/// The most of a page's settings listed under its row, and of the plug-ins
/// listed under Plugins.
pub const LISTED: usize = 3;
pub const CARDS: usize = 6;

/// How well something matches, best first. A page found by another name of
/// it comes a little under one found by its title.
const EXACT: u32 = 100;
const WORDS: u32 = 30;
/// The start of one of the other words for it, anywhere in them, and
/// another word for what was typed.
const CALLED: u32 = 45;
const TOLD: u32 = 25;
const LIKE: u32 = 20;
/// Only what a plug-in does says it.
const ABOUT: u32 = 12;
const ABOUT_LIKE: u32 = 8;
/// How much under its title another name of a page is.
const RENAMED: u32 = 15;

/// Words that say nothing of what's looked for, unless nothing else was
/// typed: "cambiare il tema" looks for "cambiare tema".
const SMALL: &[&str] = &[
    "a", "an", "the", "of", "to", "in", "on", "my", "how", "do", "i", "for", "il", "lo", "la",
    "le", "gli", "un", "una", "di", "del", "della", "dei", "delle", "dal", "da", "al", "ai",
    "alla", "per", "con", "mio", "mia", "miei", "come", "e", "and", "change", "cambia", "cambiare",
];

/// Words people use for one another, by how they start, folded: any of a
/// row finds what has another of it.
const ALIKE: &[&[&str]] = &[
    &[
        "delet", "remov", "eras", "purge", "clear", "wipe", "cancell", "elimin", "rimuov", "svuot",
        "pulisc", "pulizi",
    ],
    &["font", "caratter", "typeface"],
    &["noise", "rumor", "krisp", "suppress", "fruscio"],
    &["mic", "microphon", "microfon"],
    &["speaker", "headphon", "altoparlant", "cuffi", "casse"],
    &["overlay", "sovrappos", "sovrimpress"],
    &["keybind", "hotkey", "shortcut", "scorciatoi", "tasti"],
    &["notific", "avvis", "toast", "alert"],
    &["theme", "tema", "temi", "skin"],
    &["color", "colour", "tint"],
    &["mute", "muting", "silenzi", "zitt"],
    &["picture", "image", "photo", "foto", "immagin"],
    &["avatar", "pfp", "profile picture", "foto profilo"],
    &["languag", "lingu"],
    &["translat", "traduz", "tradu"],
    &["track", "tracciament", "telemetr", "analytic"],
    &["startup", "autostart", "avvio"],
    &["updat", "aggiorn", "upgrade"],
    &["messag", "msg"],
    &["friend", "amic"],
    &["server", "guild"],
    &["voice", "voce", "vocal"],
    &["call", "chiamat", "telefon"],
    &[
        "stream",
        "screen shar",
        "share screen",
        "condivision",
        "go live",
    ],
    &["camera", "webcam", "telecamer"],
    &["performanc", "prestazion", "lag", "fps", "veloc", "speed"],
    &["background", "backdrop", "wallpaper", "sfond"],
    &["sound", "suon", "ringtone"],
    &["emoji", "emote", "faccin"],
    &["hide", "hidden", "nascond"],
    &["backup", "export", "esport", "ripristin", "restor"],
    &["size", "dimension", "grandezz", "zoom", "bigger", "ingrand"],
    &["animat", "animaz", "motion", "moviment"],
    &["proxy", "vpn", "vless", "tunnel"],
    &["password", "passcode", "parola d ordine"],
    &["typing", "scrittur", "sta scrivendo"],
];

/// What the search can find: a page, one of its settings, or a plug-in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Thing {
    Page(Section),
    Row(Row),
    Card(Card),
}

/// A setting found: its page and its name, as the page shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub section: Section,
    pub label: String,
    /// The page has it only with its advanced settings shown.
    pub advanced: bool,
}

/// A plug-in found: its name as its card shows it, the page it's at home
/// on, and the key of its section in Plugins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub name: String,
    pub home: Option<Section>,
    pub group: &'static str,
}

/// Something to find and the words it's found by, all folded.
struct Known {
    thing: Thing,
    /// Its name, in both languages.
    names: Vec<String>,
    /// Other names a page goes by.
    also: Vec<String>,
    /// Other words for it, and what it does.
    words: String,
    about: String,
    /// What it does, as its page or its card says it, for Help.
    says: Option<Box<str>>,
    from: Source,
}

/// Where a [`Known`] comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    /// A page as it was laid out, or Plugins' cards.
    Laid,
    /// [`ENTRIES`], or the pages' own names.
    Listed,
    /// One of [`ENTRIES`] its page has only at times, and whether it has it
    /// as it was last laid out: found only then.
    AtTimes(bool),
}

/// A word typed, and the starts of others for it.
struct Wanted {
    word: String,
    like: Vec<&'static str>,
}

/// What's typed, folded, and as its words without the [`SMALL`] ones.
struct Query {
    whole: String,
    short: String,
    words: Vec<Wanted>,
}

impl Query {
    /// `typed` as it's looked for; `loose`, a word mistyped still brings the
    /// others for it. None with nothing to look for.
    fn new(typed: &str, loose: bool) -> Option<Self> {
        let whole = fold(typed);
        let all: Vec<&str> = whole.split_whitespace().collect();
        let mut words: Vec<&str> = all
            .iter()
            .copied()
            .filter(|word| !SMALL.contains(word))
            .collect();
        if words.is_empty() {
            words = all;
        }
        if words.is_empty() {
            return None;
        }
        Some(Self {
            short: words.join(" "),
            words: words
                .into_iter()
                .map(|word| Wanted {
                    word: word.to_owned(),
                    like: alike(word, loose),
                })
                .collect(),
            whole,
        })
    }
}

/// `typed` folded and without the [`SMALL`] words, as the search reads it.
pub fn plain(typed: &str) -> String {
    Query::new(typed, false).map_or_else(String::new, |query| query.short)
}

/// The starts of the other words for `word` ([`ALIKE`]); of one `loose`ly
/// typed too.
fn alike(word: &str, loose: bool) -> Vec<&'static str> {
    let is = |start: &str| {
        (word.starts_with(start) && word.len() <= start.len() + 4)
            || (word.len() >= 4 && start.starts_with(word))
            || (loose && start.len() >= 5 && apart(start, word).is_some())
    };
    ALIKE
        .iter()
        .filter(|row| row.iter().any(|start| is(start)))
        .flat_map(|row| row.iter().copied())
        .collect()
}

/// Whether a word of `text` starts with `start`.
fn starts(text: &str, start: &str) -> bool {
    text.match_indices(start)
        .any(|(at, _)| at == 0 || text.as_bytes()[at - 1] == b' ')
}

/// How many letters `typed` is from `word` or from its start: one missing,
/// too many, wrong, or swapped with the next. None past what a slip of the
/// fingers is, one letter in a word of four and two in one of eight.
fn apart(typed: &str, word: &str) -> Option<u32> {
    let typed: Vec<char> = typed.chars().collect();
    let most = match typed.len() {
        0..=3 => return None,
        4..=7 => 1,
        _ => 2,
    };
    let word: Vec<char> = word.chars().take(typed.len() + most + 1).collect();
    if word.len() + most < typed.len() {
        return None;
    }
    // The usual table of distances, its last three rows.
    let mut before: Vec<usize> = Vec::new();
    let mut last: Vec<usize> = (0..=word.len()).collect();
    for (row, letter) in typed.iter().enumerate() {
        let mut now = vec![row + 1];
        for (column, other) in word.iter().enumerate() {
            let mut least = (last[column + 1] + 1)
                .min(now[column] + 1)
                .min(last[column] + usize::from(letter != other));
            if row > 0 && column > 0 && *letter == word[column - 1] && typed[row - 1] == *other {
                least = least.min(before[column - 1] + 1);
            }
            now.push(least);
        }
        before = std::mem::replace(&mut last, now);
    }
    // A short word whole; a longer one may be only its start so far.
    let least = if typed.len() < 5 {
        last.last().copied()
    } else {
        last.iter().min().copied()
    }?;
    (least <= most).then_some(least as u32)
}

/// How well `name` matches as the searches rank it, out of [`EXACT`]: letters
/// scattered through it don't count.
fn ranked(name: &str, query: &Query) -> u32 {
    let of = |typed: &str| match name_search::score(name, typed) {
        name_search::LETTERS => 0,
        score => score * EXACT / name_search::EXACT,
    };
    of(&query.whole).max(of(&query.short))
}

impl Known {
    /// Whether it's a setting of the page `section`.
    fn is_on(&self, section: Section) -> bool {
        matches!(&self.thing, Thing::Row(row) if row.section == section)
    }

    /// How well it matches `query` as it's written, 0 when it doesn't.
    fn score(&self, query: &Query) -> u32 {
        let names = self.names.iter().map(|name| ranked(name, query)).max();
        let also = self
            .also
            .iter()
            .map(|name| ranked(name, query).saturating_sub(RENAMED))
            .max();
        let best = names.max(also).unwrap_or(0);
        if best >= WORDS {
            return best;
        }
        let named = |word: &str| {
            self.names
                .iter()
                .chain(&self.also)
                .any(|name| name.contains(word))
        };
        let told = |word: &str| named(word) || self.words.contains(word);
        let like = |wanted: &Wanted| {
            wanted.like.iter().any(|start| {
                self.names
                    .iter()
                    .chain(&self.also)
                    .any(|name| starts(name, start))
                    || starts(&self.words, start)
            })
        };
        let every = |holds: &dyn Fn(&Wanted) -> bool| query.words.iter().all(holds);
        let told_here = if starts(&self.words, &query.short) {
            CALLED
        } else if every(&|wanted| told(&wanted.word)) {
            TOLD
        } else if every(&|wanted| told(&wanted.word) || like(wanted)) {
            LIKE
        } else if every(&|wanted| told(&wanted.word) || self.about.contains(&wanted.word)) {
            ABOUT
        } else if every(&|wanted| {
            told(&wanted.word)
                || like(wanted)
                || self.about.contains(&wanted.word)
                || wanted.like.iter().any(|start| starts(&self.about, start))
        }) {
            ABOUT_LIKE
        } else {
            0
        };
        best.max(told_here)
    }

    /// How well it matches `query` with its slips forgiven, for when nothing
    /// matches it as it's written.
    fn near(&self, query: &Query) -> u32 {
        let mut slips = 0;
        for wanted in &query.words {
            let word = wanted.word.as_str();
            let least = |text: &str| text.split(' ').filter_map(|token| apart(word, token)).min();
            let mut names = self.names.iter().chain(&self.also);
            let cost = if names.clone().any(|name| name.contains(word)) {
                0
            } else if let Some(cost) = names.clone().filter_map(|name| least(name)).min() {
                cost
            } else if self.words.contains(word)
                || names.any(|name| wanted.like.iter().any(|start| starts(name, start)))
            {
                2
            } else if let Some(cost) = least(&self.words) {
                cost + 1
            } else if self.about.contains(word)
                || wanted.like.iter().any(|start| starts(&self.about, start))
            {
                3
            } else {
                return 0;
            };
            slips += cost;
        }
        // Of those as near, the page itself.
        let page = u32::from(matches!(self.thing, Thing::Page(_)));
        20_u32.saturating_sub(4 * slips).max(1) + page
    }
}

/// What a search found, each best first with how well it matches: pages,
/// settings, no more than [`LISTED`] of a page, and plug-ins, no more than
/// [`CARDS`].
#[derive(Debug, Default)]
pub struct Found {
    pub pages: Vec<(u32, Section)>,
    pub rows: Vec<(u32, Row)>,
    pub cards: Vec<(u32, Card)>,
    /// Nothing went by the words as typed: this is with their slips
    /// forgiven.
    pub slips: bool,
}

impl Found {
    /// How well `section` matches, by itself or by what's found on it, its
    /// plug-ins for Plugins; 0 when nothing does.
    pub fn score(&self, section: Section) -> u32 {
        let page = self.pages.iter().find(|(_, page)| *page == section);
        let row = self.rows.iter().find(|(_, row)| row.section == section);
        let card = self.cards.first().filter(|_| section == Section::Extras);
        page.map_or(0, |(score, _)| *score)
            .max(row.map_or(0, |(score, _)| *score))
            .max(card.map_or(0, |(score, _)| *score))
    }

    /// Where Enter goes: the best of what's on a page `listed` here: a setting before a page
    /// as good, and that before a plug-in.
    pub fn best(&self, listed: impl Fn(Section) -> bool) -> Option<Thing> {
        let row = self.rows.iter().find(|(_, row)| listed(row.section));
        let page = self.pages.iter().find(|(_, page)| listed(*page));
        let row_score = row.map_or(0, |(score, _)| *score);
        let page_score = page.map_or(0, |(score, _)| *score);
        if let Some((score, card)) = self.cards.first()
            && *score > row_score.max(page_score)
        {
            return Some(Thing::Card(card.clone()));
        }
        match (row, page) {
            (Some((_, row)), _) if row_score >= page_score => Some(Thing::Row(row.clone())),
            (_, Some((_, page))) => Some(Thing::Page(*page)),
            _ => None,
        }
    }
}

/// How long after Settings open their first page is laid out for the
/// search, once they're in and at rest, and how long between two pages:
/// frames in between go on as they would.
const OPENING: Duration = Duration::from_millis(400);
const EVERY: Duration = Duration::from_millis(30);
/// How long pages are laid out for in one message, one at least: each message
/// has the whole window built again, which many of them take longer than. In
/// the tests, one page a message.
pub const TOGETHER: Duration = if cfg!(test) {
    Duration::ZERO
} else {
    Duration::from_millis(3)
};

/// What the search has yet to look among, laid out in one go: a page, what
/// it has only in its advanced mode, or Plugins' cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Page(Section),
    Advanced(Section),
    Cards,
}

/// A [`Part`] as it was laid out.
pub struct Brought {
    part: Part,
    names: Vec<Named>,
    switches: Vec<Switched>,
    cards: Vec<PluginSwitch>,
    /// What its page had [`unfolded`].
    unfolded: u32,
}

/// A setting's switch that only sets a preference: its page and label,
/// whether it was on as its page was laid out, and what flips it.
struct Switched {
    section: Section,
    label: String,
    on: bool,
    flip: Pref,
}

/// The switches of `section` among `flips` that only set a preference: the
/// others ask first, or do something with Discord, on their page alone. One
/// whose label another of the page has too is left to its page.
fn switched(section: Section, flips: Vec<form::Flip>) -> Vec<Switched> {
    let mut met: HashMap<String, usize> = HashMap::new();
    for flip in &flips {
        *met.entry(flip.words.clone()).or_default() += 1;
    }
    flips
        .into_iter()
        .filter(|flip| met.get(&flip.words) == Some(&1))
        .filter_map(|flip| {
            let message = *flip.message.downcast::<Message>().ok()?;
            let Message::Settings(Event::Pref(pref)) = message else {
                return None;
            };
            Some(Switched {
                section,
                label: flip.words,
                on: flip.on,
                flip: pref,
            })
        })
        .collect()
}

/// A label's words in the other language ([`i18n::others`]).
type Others = Box<dyn Fn(&str) -> Vec<&'static str> + Send + Sync>;

/// What shows or hides settings of `section` now, a bit each, for the pages
/// where that changes while Settings are open: another value tells cheaply
/// that one is to be laid out again. Always 0 for the others.
fn unfolded(section: Section, state: &AppState, layout: &Layout, themes: &Themes) -> u32 {
    let prefs = &layout.prefs;
    let voice = &layout.voice;
    let bits = |shown: &[bool]| {
        shown
            .iter()
            .fold(0, |bits: u32, on| (bits << 1) | u32::from(*on))
    };
    match section {
        Section::Account => bits(&[state.custom_status.is_some()]),
        Section::Discord => bits(&[!state.discord_blocked.is_empty()]),
        Section::Messages => bits(&[crate::spelling::on(prefs)]),
        Section::Overlay => bits(&[layout.overlay.enabled]),
        Section::Language => bits(&[
            crate::translate::service(prefs).is_some(),
            prefs.translate_sent,
            // A LibreTranslate server's address, and any one's key.
            prefs.translator == Some(1),
            prefs.translator.is_some_and(|service| service > 1),
        ]),
        Section::StreamerMode => bits(&[prefs.stream_proof.unwrap_or(true)]),
        Section::Notifications => bits(&[voice.preset().is_some()]),
        Section::Security => bits(&[
            prefs.proxy_on.unwrap_or(false),
            prefs.anonli.unwrap_or(false),
            prefs.app_lock.unwrap_or(false),
            prefs.app_lock_password_hash.is_some(),
            crate::tunnel::changed(prefs),
        ]),
        Section::Appearance => bits(&[
            crate::look_extras::glass_theme(themes, themes.chosen_id()),
            crate::backdrop::pictured(prefs),
            prefs.neon_icons_on(),
            prefs.neon_icons_mono.unwrap_or(false),
            prefs.avatar_neon.unwrap_or(false),
            prefs.avatar_neon_mono.unwrap_or(false),
            prefs.island == Some(true),
            prefs.island_style.unwrap_or(0) == 0,
        ]),
        Section::Voice => bits(&[
            voice.input_mode == InputMode::PushToTalk,
            voice.studio_voice,
            voice.noise_per_microphone,
            voice.noise_suppression == Suppressor::Off,
            voice.microphone_wide(),
            voice.attenuation.unwrap_or(0) > 0,
            voice.stream_attenuation.unwrap_or(0) > 0,
        ]),
        _ => 0,
    }
}

/// Everything Settings' search finds, in the language that shows: made
/// part by part, and kept while Settings are open.
pub struct Index {
    known: Vec<Known>,
    /// The switches the command palette flips by their names.
    switches: Vec<Switched>,
    language: Language,
    /// The pages it looks among, those listed as it was begun.
    pages: Vec<Section>,
    /// What's still to come, the next one last.
    left: Vec<Part>,
    /// The pages laid out so far, and what each had [`unfolded`] then.
    laid: Vec<(Section, u32)>,
    /// Kept only until it's whole.
    others: Option<Others>,
}

/// `shown` and its words in the other language, folded.
fn named(shown: &str, others: &Others) -> Vec<String> {
    let mut names = vec![fold(shown)];
    for other in others(shown) {
        let other = fold(other);
        if !names.contains(&other) {
            names.push(other);
        }
    }
    names
}

/// Buttons whose words, in English, say nothing away from where they are.
const PLAIN_BUTTONS: &[&str] = &[
    "Show more",
    "Learn more",
    "Try again",
    "Try Again",
    "Open on Discord",
    "Choose a Picture",
    "No, take me back!",
    "Yes, I'm sure",
    "Use This",
    "Turn Off",
    "Forget It",
];

impl Index {
    /// What finds the `pages` and the settings of [`ENTRIES`], whose other
    /// words find them too; what the pages have is [taken](Self::take) after.
    fn new(pages: Vec<Section>) -> Self {
        let others: Others = Box::new(i18n::others());
        let mut known: Vec<Known> = pages
            .iter()
            .map(|&page| Known {
                thing: Thing::Page(page),
                names: named(page.title(), &others),
                also: page
                    .other_names()
                    .flat_map(|name| [fold(tr(name)), fold(name)])
                    .collect(),
                words: String::new(),
                about: String::new(),
                says: None,
                from: Source::Listed,
            })
            .collect();
        for entry in ENTRIES
            .iter()
            .filter(|entry| pages.contains(&entry.section))
        {
            let label = tr(entry.label);
            let mut names = named(label, &others);
            let english = fold(entry.label);
            if !names.contains(&english) {
                names.push(english);
            }
            known.push(Known {
                thing: Thing::Row(Row {
                    section: entry.section,
                    label: label.to_owned(),
                    advanced: entry.advanced,
                }),
                names,
                also: Vec::new(),
                words: fold(entry.words),
                about: String::new(),
                says: None,
                from: if entry.sometimes {
                    Source::AtTimes(true)
                } else {
                    Source::Listed
                },
            });
        }
        let mut left = vec![Part::Cards];
        for &page in pages.iter().rev() {
            // Voice has more in its advanced mode, laid out after it so only
            // what it alone has counts as advanced.
            if page == Section::Voice {
                left.push(Part::Advanced(page));
            }
            left.push(Part::Page(page));
        }
        Self {
            known,
            switches: Vec::new(),
            language: i18n::language(),
            pages,
            left,
            laid: Vec::new(),
            others: Some(others),
        }
    }

    /// Takes in the next part; one it doesn't wait for, laid out before it
    /// was begun anew, is let go.
    fn take(&mut self, brought: Brought) {
        if self.left.last() != Some(&brought.part) {
            return;
        }
        self.left.pop();
        // Whole, it let go of them; a page laid out again needs them again.
        let others = self
            .others
            .take()
            .unwrap_or_else(|| Box::new(i18n::others()));
        match brought.part {
            Part::Page(section) => {
                self.switches.retain(|one| one.section != section);
                self.switches.extend(brought.switches);
                let before = self.laid.len();
                self.laid.retain(|(page, _)| *page != section);
                let again = self.laid.len() < before;
                self.laid.push((section, brought.unfolded));
                if again {
                    self.known
                        .retain(|known| known.from != Source::Laid || !known.is_on(section));
                }
                self.mark_missing(section, &brought.names);
                self.take_names(section, brought.names, false, &others);
                if again {
                    self.put_in_order();
                }
            }
            Part::Advanced(section) => {
                // With them come the page's own again.
                self.switches.retain(|one| one.section != section);
                self.switches.extend(brought.switches);
                self.take_names(section, brought.names, true, &others);
                // They may come again, after the pages past theirs.
                self.put_in_order();
            }
            Part::Cards => self.take_cards(brought.cards, &others),
        }
        if !self.left.is_empty() {
            self.others = Some(others);
        }
    }

    /// Has the pages laid out again whose settings there at times came or
    /// went since: `state`, `layout` and `themes` are as they are now.
    fn look_again(&mut self, state: &AppState, layout: &Layout, themes: &Themes) {
        for &(section, was) in &self.laid {
            let part = Part::Page(section);
            if unfolded(section, state, layout, themes) != was && !self.left.contains(&part) {
                // Laid out again, it lets go of its advanced settings too.
                let advanced = Part::Advanced(section);
                if section == Section::Voice && !self.left.contains(&advanced) {
                    self.left.push(advanced);
                }
                self.left.push(part);
            }
        }
    }

    /// Notes which of the settings the page `section` has only at times are
    /// there, `laid` out as it is now: a result always leads to something.
    fn mark_missing(&mut self, section: Section, laid: &[Named]) {
        for known in &mut self.known {
            if let (Source::AtTimes(there), Thing::Row(row)) = (&mut known.from, &known.thing)
                && row.section == section
            {
                *there = laid.iter().any(|one| one.words == row.label);
            }
        }
    }

    /// What a page laid out again brought goes back to its place among the
    /// pages', where [`Self::find`] has those as good stay.
    fn put_in_order(&mut self) {
        let pages = &self.pages;
        self.known
            .sort_by_key(|known| match (&known.thing, known.from) {
                (Thing::Page(_), _) => 0,
                (Thing::Row(row), Source::Laid) => {
                    let at = pages.iter().position(|page| *page == row.section);
                    2 + at.unwrap_or(pages.len())
                }
                (Thing::Row(_), _) => 1,
                (Thing::Card(_), _) => usize::MAX,
            });
    }

    fn take_names(&mut self, section: Section, laid: Vec<Named>, advanced: bool, others: &Others) {
        // Each is there once, whatever lays it out twice.
        let mut met: HashSet<String> = self
            .known
            .iter()
            .filter(|known| known.is_on(section))
            .filter_map(|known| known.names.first().cloned())
            .chain([fold(section.title()), fold(tr("Plugins"))])
            .collect();
        for name in laid {
            let folded = fold(&name.words);
            if folded.is_empty() || (name.button && !tells(&name.words, others)) {
                continue;
            }
            if !met.insert(folded) {
                // One of [`ENTRIES`], there already: the page alone says
                // what it does.
                if name.about.is_some()
                    && let Some(known) = self.known.iter_mut().find(|known| {
                        matches!(&known.thing, Thing::Row(row)
                            if row.section == section && row.label == name.words)
                    })
                {
                    known.says = name.about;
                }
                continue;
            }
            self.known.push(Known {
                names: named(&name.words, others),
                thing: Thing::Row(Row {
                    section,
                    label: name.words,
                    advanced,
                }),
                also: Vec::new(),
                words: String::new(),
                about: String::new(),
                says: name.about,
                from: Source::Laid,
            });
        }
    }

    fn take_cards(&mut self, cards: Vec<PluginSwitch>, others: &Others) {
        self.known.extend(cards.into_iter().map(|card| {
            let mut about = fold(&card.about);
            for other in others(&card.about) {
                about.push(' ');
                about.push_str(&fold(other));
            }
            Known {
                names: named(&card.name, others),
                also: Vec::new(),
                words: coded(&format!("{:?}", card.flip)),
                about,
                says: (!card.about.is_empty()).then(|| card.about.into()),
                from: Source::Laid,
                thing: Thing::Card(Card {
                    name: card.name,
                    home: card.home,
                    group: card.group,
                }),
            }
        }));
    }

    /// Whether it's of these `pages`, in the language that shows now.
    fn is_of(&self, pages: &[Section]) -> bool {
        self.language == i18n::language() && self.pages == pages
    }

    /// Whether `label` is among the advanced settings of the page `section`,
    /// which has it only while they show.
    pub fn is_advanced(&self, section: Section, label: &str) -> bool {
        self.known.iter().any(|known| {
            matches!(&known.thing, Thing::Row(row)
                if row.advanced && row.section == section && row.label == label)
        })
    }

    /// What `thing` does, as its page or its card says it, where it does.
    pub fn says(&self, thing: &Thing) -> Option<&str> {
        self.known
            .iter()
            .find(|known| known.thing == *thing)?
            .says
            .as_deref()
    }

    /// What `query` finds, best first: by its names, by other words for it,
    /// by what a plug-in does; and only when none of that does, with its
    /// slips forgiven.
    pub fn find(&self, query: &str) -> Found {
        let Some(wanted) = Query::new(query, false) else {
            return Found::default();
        };
        let mut slips = false;
        let mut hits = self.hits(|known| known.score(&wanted));
        if hits.is_empty()
            && let Some(loose) = Query::new(query, true)
        {
            hits = self.hits(|known| known.near(&loose));
            slips = true;
        }
        // Those as good stay in the pages' order.
        hits.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        let mut found = Found {
            slips,
            ..Found::default()
        };
        for (score, known) in hits {
            match &known.thing {
                Thing::Page(page) => found.pages.push((score, *page)),
                Thing::Row(row) => {
                    let same = |(_, other): &&(u32, Row)| other.section == row.section;
                    if found.rows.iter().filter(same).count() < LISTED {
                        found.rows.push((score, row.clone()));
                    }
                }
                Thing::Card(card) => {
                    if found.cards.len() < CARDS {
                        found.cards.push((score, card.clone()));
                    }
                }
            }
        }
        found
    }

    fn hits(&self, score: impl Fn(&Known) -> u32) -> Vec<(u32, &Known)> {
        self.known
            .iter()
            .filter(|known| known.from != Source::AtTimes(false))
            .map(|known| (score(known), known))
            .filter(|(score, _)| *score > 0)
            .collect()
    }

    /// Whether it looks among pages with `section`, for the tests.
    #[cfg(test)]
    pub fn finds(&self, section: Section) -> bool {
        self.known
            .iter()
            .any(|known| known.thing == Thing::Page(section))
    }

    /// Every setting it finds, for the tests that look for each.
    #[cfg(test)]
    pub fn rows(&self) -> Vec<Row> {
        self.known
            .iter()
            .filter(|known| known.from != Source::AtTimes(false))
            .filter_map(|known| match &known.thing {
                Thing::Row(row) => Some(row.clone()),
                _ => None,
            })
            .collect()
    }

    /// Every plug-in it finds, for the same tests.
    #[cfg(test)]
    pub fn cards(&self) -> Vec<Card> {
        self.known
            .iter()
            .filter_map(|known| match &known.thing {
                Thing::Card(card) => Some(card.clone()),
                _ => None,
            })
            .collect()
    }
}

/// Whether a button's words say by themselves what it does: two or more in
/// English, and not among the [`PLAIN_BUTTONS`].
fn tells(words: &str, others: &impl Fn(&str) -> Vec<&'static str>) -> bool {
    let tells = |english: &str| english.contains(' ') && !PLAIN_BUTTONS.contains(&english);
    match i18n::language() {
        Language::English => tells(words),
        _ => {
            let english = others(words);
            if english.is_empty() {
                tells(words)
            } else {
                english.into_iter().any(tells)
            }
        }
    }
}

/// The words of a preference's name in the code, `FakeNitro(true)` as "fake
/// nitro fakenitro": the English name a plug-in may have been read of by.
fn coded(flip: &str) -> String {
    let mut words = String::new();
    for part in flip.split(|letter: char| !letter.is_alphanumeric()) {
        if matches!(part, "" | "true" | "false" | "Setting") {
            continue;
        }
        let mut apart = String::with_capacity(part.len() + 4);
        for letter in part.chars() {
            if letter.is_uppercase() {
                apart.push(' ');
            }
            apart.push(letter);
        }
        for each in [apart.trim(), part] {
            if !words.is_empty() {
                words.push(' ');
            }
            words.push_str(&fold(each));
        }
    }
    words
}

/// A label as a result reads it: a heading in capitals as a sentence, its
/// initials kept.
pub fn quiet(label: &str) -> String {
    if label.chars().any(char::is_lowercase) {
        return label.to_owned();
    }
    let mut quiet = String::with_capacity(label.len());
    for (index, word) in label.split(' ').enumerate() {
        if index > 0 {
            quiet.push(' ');
        }
        if matches!(word, "DNS" | "SMS" | "GIF" | "DISCORD" | "GPU") {
            quiet.push_str(if word == "DISCORD" { "Discord" } else { word });
            continue;
        }
        let word = word.to_lowercase();
        let mut letters = word.chars();
        match letters.next() {
            Some(first) if index == 0 => {
                quiet.extend(first.to_uppercase());
                quiet.push_str(letters.as_str());
            }
            _ => quiet.push_str(&word),
        }
    }
    quiet
}

/// The pages the column lists now, in its order.
fn listed_pages(state: &AppState) -> Vec<Section> {
    super::pages()
        .map(|(section, ..)| section)
        .filter(|section| super::listed(*section, state))
        .collect()
}

/// `part` laid out for its names alone, and dropped: with no picture made
/// or played for it (`form::is_listing`). `platform` is what the open
/// Settings know of the desktop.
fn lay_out(part: Part, platform: Platform, cx: Ctx<'_>) -> Brought {
    let cx = Ctx { plays: false, ..cx };
    let unfolded = match part {
        Part::Page(section) => unfolded(section, cx.state, cx.layout, cx.themes),
        Part::Advanced(_) | Part::Cards => 0,
    };
    let mut cards = Vec::new();
    let names = |section: Section, all: bool| {
        // Themes and Performance are one page that asks which it is.
        let scratch = Settings {
            section: Some(section),
            plugin_search: "\0".to_owned(),
            platform,
            ..Settings::default()
        };
        let (names, flips) = form::listing_switches(all, || {
            let _ = Page { s: &scratch, cx }.page_of(section);
        });
        (names, switched(section, flips))
    };
    let (names, switches) = match part {
        Part::Page(section) => names(section, false),
        Part::Advanced(section) => names(section, true),
        Part::Cards => {
            // Their names come with their switches.
            form::listing(false, || cards = super::plugin_switches(cx));
            (Vec::new(), Vec::new())
        }
    };
    Brought {
        part,
        names,
        switches,
        cards,
        unfolded,
    }
}

/// The names the page `section` has now, its advanced settings' too, for the
/// tests.
#[cfg(test)]
pub fn laid_out(section: Section, platform: Platform, cx: Ctx<'_>) -> Vec<String> {
    lay_out(Part::Advanced(section), platform, cx)
        .names
        .into_iter()
        .map(|name| name.words)
        .collect()
}

/// All of what the search looks among, at once, for the tests.
#[cfg(test)]
pub fn index(platform: Platform, cx: Ctx<'_>) -> Index {
    let mut index = Index::new(listed_pages(cx.state));
    while let Some(&part) = index.left.last() {
        index.take(lay_out(part, platform, cx));
    }
    index
}

/// Settings' search for the command palette, with Settings closed: what it
/// finds, made a page at a time once something is typed there, and the
/// switches it flips itself.
#[derive(Default)]
pub struct Finder {
    index: Option<Index>,
}

impl Finder {
    /// Whether it looks among all there is.
    pub fn is_whole(&self, state: &AppState) -> bool {
        self.index
            .as_ref()
            .is_some_and(|index| index.left.is_empty() && index.is_of(&listed_pages(state)))
    }

    /// Whether it looks among anything yet.
    pub fn begun(&self) -> bool {
        self.index.is_some()
    }

    /// The next page it needs, laid out; none when it has all, or begins.
    pub fn next_page(&self, cx: Ctx<'_>) -> Option<Brought> {
        let index = self.index.as_ref()?;
        let part = *index.left.last()?;
        index
            .is_of(&listed_pages(cx.state))
            .then(|| lay_out(part, Platform::default(), cx))
    }

    /// Takes in what [`Self::next_page`] brought, or begins: with the
    /// pages and [`ENTRIES`].
    pub fn take(&mut self, brought: Option<Brought>, state: &AppState) {
        let pages = listed_pages(state);
        match self.index.as_mut().filter(|index| index.is_of(&pages)) {
            Some(index) => {
                if let Some(brought) = brought {
                    index.take(brought);
                }
            }
            None => self.index = Some(Index::new(pages)),
        }
    }

    /// What `query` finds among what there is so far.
    pub fn find(&self, query: &str) -> Found {
        self.index
            .as_ref()
            .map(|index| index.find(query))
            .unwrap_or_default()
    }

    /// The switch of the setting `row`: whether it's on and what flips it;
    /// none for a setting that's no plain switch.
    pub fn switch(&self, row: &Row) -> Option<(bool, Pref)> {
        let switches = &self.index.as_ref()?.switches;
        switches
            .iter()
            .find(|one| one.section == row.section && one.label == row.label)
            .map(|one| (one.on, one.flip.clone()))
    }
}

impl Settings {
    /// Whether the search looks among all there is.
    fn is_whole(&self, state: &AppState) -> bool {
        self.index
            .as_ref()
            .is_some_and(|index| index.left.is_empty() && index.is_of(&listed_pages(state)))
    }

    /// What the search looks among so far; begun anew when the language or
    /// the pages listed changed since.
    pub(super) fn look_among(&mut self, state: &AppState) -> &mut Index {
        let pages = listed_pages(state);
        if self
            .index
            .as_ref()
            .is_some_and(|index| !index.is_of(&pages))
        {
            self.index = None;
        }
        self.index.get_or_insert_with(|| Index::new(pages))
    }

    /// Has the search lay out again, one at a time ([`Self::gathers`]), the
    /// pages whose settings there at times came or went with what changed.
    pub fn look_again(&mut self, state: &AppState, layout: &Layout, themes: &Themes) {
        if let Some(index) = &mut self.index {
            index.look_again(state, layout, themes);
        }
    }

    /// Finds what `query` asks for, among what there is so far.
    pub(super) fn search_for(&mut self, query: String, state: &AppState) {
        self.found = if query.trim().is_empty() {
            Found::default()
        } else {
            self.look_among(state).find(&query)
        };
        self.query = query;
        // The next page's message is lost while the window is locked: words
        // typed ask for it again.
        self.gathering = None;
    }

    /// The next page the search needs, laid out; none when it has all, or
    /// begins anew.
    pub fn next_gathered(&self, cx: Ctx<'_>) -> Option<Brought> {
        let index = self.index.as_ref()?;
        let part = *index.left.last()?;
        index
            .is_of(&listed_pages(cx.state))
            .then(|| lay_out(part, self.platform, cx))
    }

    /// Takes in what [`Self::next_gathered`] brought; [`Self::gathered`]
    /// once that's all for now.
    pub fn gather(&mut self, brought: Option<Brought>, state: &AppState) {
        let index = self.look_among(state);
        if let Some(brought) = brought {
            index.take(brought);
        }
    }

    /// After the pages of one message: words already typed find what's in
    /// them too.
    pub fn gathered(&mut self, state: &AppState) {
        self.gathering = None;
        if !self.query.trim().is_empty() {
            let query = std::mem::take(&mut self.query);
            self.search_for(query, state);
        }
        if self.help.asks() {
            let query = std::mem::take(&mut self.help.query);
            self.ask(query, state);
        }
    }

    /// Has the next pages laid out a moment later ([`super::Event::Gather`]),
    /// unless the search has them all or one is on its way. It stops as
    /// Settings go.
    pub fn gathers(&mut self, state: &AppState) -> Task<Message> {
        if self.gathering.is_some() || self.is_whole(state) {
            return Task::none();
        }
        let wait = if self.index.is_none() { OPENING } else { EVERY };
        let (task, handle) = Task::perform(
            // Inside the block, so it starts on the runtime.
            async move { tokio::time::sleep(wait).await },
            |()| Message::Settings(super::Event::Gather),
        )
        .abortable();
        self.gathering = Some(handle.abort_on_drop());
        task
    }

    /// The settings found for the words typed, by their names, for the tests.
    #[cfg(test)]
    pub fn found_rows(&self) -> Vec<String> {
        let rows = self.found.rows.iter();
        rows.map(|(_, row)| row.label.clone()).collect()
    }

    /// Every setting the search finds now, in its order, for the tests.
    #[cfg(test)]
    pub fn searched_rows(&self) -> Vec<Row> {
        self.index.as_ref().map(Index::rows).unwrap_or_default()
    }

    /// The part the search waits for, for the tests; none once it has all.
    #[cfg(test)]
    pub fn awaits(&self) -> Option<String> {
        let part = self.index.as_ref()?.left.last()?;
        Some(format!("{part:?}"))
    }
}

/// The page `page` scrolled so the words `label` are near its top, and told
/// where on it they are ([`super::Event::Landed`]): the first ones there,
/// or the `last`, as a plug-in's card is under the page's own settings.
pub fn reveal(page: &'static str, label: String, last: bool) -> Task<Message> {
    iced::advanced::widget::operate(Reveal {
        page: Id::new(page),
        label,
        last,
        view: None,
        at: None,
        whole: false,
        spot: Rectangle::default(),
    })
    .map(|spot| Message::Settings(super::Event::Landed(spot)))
}

/// Where on the page `page` of what `operate` goes through `label` is, and
/// whether it's there as it is rather than cut short, for the tests.
#[cfg(test)]
pub fn met(
    page: &'static str,
    label: &str,
    operate: impl FnOnce(&mut dyn Operation),
) -> Option<(bool, Rectangle)> {
    let mut reveal = Reveal {
        page: Id::new(page),
        label: label.to_owned(),
        last: false,
        view: None,
        at: None,
        whole: false,
        spot: Rectangle::default(),
    };
    operate(&mut operation::black_box(&mut reveal));
    reveal.at.map(|_| (reveal.whole, reveal.spot))
}

/// The words to go to for the setting `label` of the page `section`: its
/// own, or those beside it where it's a button with an icon alone.
pub fn lands_on(section: Section, label: String) -> String {
    if section == Section::Notifications && label == tr("Make a sound") {
        return tr(super::pages::notifications::SOUND_NAMES[0]).to_owned();
    }
    label
}

/// How far under the page's top what was found shows.
const ABOVE: f32 = 24.0;

/// Whether `shown` is `label` cut to its room, as `elide` says it: its start
/// and "…".
fn is_cut(shown: &str, label: &str) -> bool {
    shown.strip_suffix('…').is_some_and(|start| {
        let start = start.trim_end();
        !start.is_empty() && start.len() < label.len() && label.starts_with(start)
    })
}

/// Looks for the words on the page.
struct Reveal {
    page: Id,
    label: String,
    last: bool,
    /// The page's scrollable and all it holds, once met.
    view: Option<(Rectangle, Rectangle)>,
    at: Option<f32>,
    /// What was met is the label as it is, not cut short.
    whole: bool,
    /// Where the words are on the page, from the top of all it holds.
    spot: Rectangle,
}

impl Operation<Rectangle> for Reveal {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Rectangle>)) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        content: Rectangle,
        _: Vector,
        _: &mut dyn operation::Scrollable,
    ) {
        if id == Some(&self.page) {
            self.view = Some((bounds, content));
        }
    }

    fn text(&mut self, _: Option<&Id>, bounds: Rectangle, text: &str) {
        let whole = text == self.label;
        if !whole && !is_cut(text, &self.label) {
            return;
        }
        // The label as it is goes before one cut short, which may be
        // another's that starts the same.
        let better = self.at.is_none() || (whole && !self.whole);
        let later = self.last && whole == self.whole;
        if (better || later)
            && let Some((view, content)) = self.view
            && content.contains(bounds.center())
        {
            self.whole = whole;
            self.at = Some((bounds.y - view.y - ABOVE).max(0.0));
            self.spot = Rectangle {
                x: bounds.x - content.x,
                y: bounds.y - content.y,
                ..bounds
            };
        }
    }

    fn finish(&self) -> Outcome<Rectangle> {
        match self.at {
            Some(at) => Outcome::Chain(Box::new(Scroll {
                page: self.page.clone(),
                at,
                spot: self.spot,
            })),
            None => Outcome::None,
        }
    }
}

/// Scrolls the page there, and says where the words are.
struct Scroll {
    page: Id,
    at: f32,
    spot: Rectangle,
}

impl Operation<Rectangle> for Scroll {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Rectangle>)) {
        operate(self);
    }

    fn finish(&self) -> Outcome<Rectangle> {
        Outcome::Some(self.spot)
    }

    fn scrollable(
        &mut self,
        id: Option<&Id>,
        _: Rectangle,
        _: Rectangle,
        _: Vector,
        state: &mut dyn operation::Scrollable,
    ) {
        if id == Some(&self.page) {
            state.scroll_to(AbsoluteOffset {
                x: None,
                y: Some(self.at),
            });
        }
    }
}

const ENTRIES: &[Entry] = &[
    entry(
        Section::PasswordSecurity,
        "PASSWORD",
        "change login cambia accesso",
    ),
    entry(
        Section::PasswordSecurity,
        "AUTHENTICATOR APP",
        "2fa two factor mfa totp code verifica in due passaggi codice",
    ),
    entry(
        Section::PasswordSecurity,
        "SMS AUTHENTICATION",
        "2fa phone text message telefono messaggio",
    ),
    entry(
        Section::PasswordSecurity,
        "BACKUP CODES",
        "2fa recovery recupero",
    ),
    entry(
        Section::PasswordSecurity,
        "SECURITY KEYS",
        "passkey yubikey fido webauthn chiave accesso",
    ),
    entry(
        Section::FamilyCenter,
        "LINKED ACCOUNTS",
        "family center parent teen guardian child genitore figlio adolescente famiglia collegati",
    ),
    entry(
        Section::FamilyCenter,
        "LAST 7 DAYS",
        "family center activity week friends servers attività settimana genitore famiglia",
    ),
    entry(
        Section::Devices,
        "Approve a Login",
        "qr code another device logged in computers phones codice altro dispositivo collegati",
    ),
    entry(
        Section::Devices,
        "Log out all known devices",
        "sessions sign out everywhere sessioni esci ovunque disconnetti",
    ),
    entry(
        Section::Account,
        "Edit profile",
        "avatar banner bio pronouns name pronomi nome foto",
    ),
    sometimes(
        Section::Account,
        "Change custom status",
        "status text emoji stato",
    ),
    // Its button while none is set.
    sometimes(
        Section::Account,
        "Set a custom status",
        "status text emoji stato",
    ),
    entry(
        Section::Account,
        "AGE GROUP",
        "birthday adult teen compleanno nascita",
    ),
    entry(
        Section::Account,
        "ACCOUNT REMOVAL",
        "delete disable close elimina disattiva cancella",
    ),
    entry(
        Section::Account,
        "Sign out",
        "log out exit esci disconnetti",
    ),
    entry(
        Section::Voice,
        "MICROPHONE",
        "input device mic ingresso dispositivo",
    ),
    entry(
        Section::Voice,
        "Microphone volume",
        "input gain mic loudness guadagno ingresso",
    ),
    entry(
        Section::Voice,
        "SPEAKERS",
        "output device headphones headset uscita cuffie casse",
    ),
    entry(
        Section::Voice,
        "Speaker volume",
        "output loudness headphones uscita cuffie",
    ),
    entry(
        Section::Voice,
        "INPUT MODE",
        "push to talk ptt voice activity vad premi per parlare attività vocale",
    ),
    entry(
        Section::Voice,
        "MIC TEST",
        "microphone check hear myself prova microfono sentirmi",
    ),
    advanced(
        Section::Voice,
        "DEVICE ORDER",
        "rank priority plugged headset automatic switch audio ordine dispositivi priorità cuffie automatico",
    ),
    entry(
        Section::Voice,
        "SOUNDBOARD PLAYS ON",
        "speakers output device headphones uscita altoparlanti cuffie dispositivo",
    ),
    advanced(
        Section::Voice,
        "Each microphone keeps its own noise settings",
        "separate per device dispositivo",
    ),
    advanced(
        Section::Voice,
        "HEAR THE DIFFERENCE",
        "compare record noise suppression deepfilternet rnnoise confronta registra rumore",
    ),
    advanced(
        Section::Voice,
        "Tell me when my voice distorts",
        "clipping too loud microphone hint distorsione satura microfono troppo alto",
    ),
    entry(Section::Voice, "CAMERA", "webcam video videocamera"),
    entry(
        Section::Voice,
        "Always preview video",
        "webcam camera videocamera anteprima",
    ),
    entry(
        Section::Voice,
        "SCREEN SHARE",
        "stream go live cursor condivisione schermo diretta cursore",
    ),
    entry(
        Section::Voice,
        "Show Stream Previews",
        "thumbnail go live anteprime dirette",
    ),
    entry(
        Section::Voice,
        "Show what limits my stream",
        "quality cpu gpu upload network viewers bitrate qualità rete processore scheda video",
    ),
    entry(
        Section::Voice,
        "NOISE SUPPRESSION IN DISCORD CALLS",
        "krisp background noise rnnoise rumore di fondo",
    ),
    entry(
        Section::Voice,
        "ECHO REDUCTION",
        "cancellation aec eco cancellazione",
    ),
    advanced(
        Section::Voice,
        "Voice limiter",
        "loud volume cap volume massimo",
    ),
    advanced(
        Section::Voice,
        "Voice gate",
        "quiet noise threshold soglia rumore",
    ),
    advanced(Section::Voice, "VOICE COMPRESSOR", "level loudness livella"),
    entry(
        Section::Voice,
        "Quality of Service",
        "qos dscp packets router priority connection pacchetti priorità connessione",
    ),
    entry(
        Section::Voice,
        "Persistent verification codes",
        "dave encryption e2ee key verify privacy crittografia chiave verifica",
    ),
    entry(
        Section::Voice,
        "LEAVE WHEN ALONE",
        "afk disconnect call disconnetti chiamata",
    ),
    entry(
        Section::Voice,
        "ENTRANCE SOUNDS",
        "join sound soundboard suono entrata",
    ),
    entry(
        Section::Voice,
        "Soundboard volume",
        "sound effects effetti sonori",
    ),
    advanced(
        Section::Voice,
        "Studio mode",
        "quality bitrate stereo hifi qualità audio",
    ),
    entry(
        Section::Messages,
        "CHAT MESSAGE DISPLAY",
        "compact cozy density layout compatta densità",
    ),
    entry(
        Section::Messages,
        "TEXT SIZE",
        "font scale bigger letters carattere grandezza ingrandire",
    ),
    entry(
        Section::Messages,
        "CLOCK",
        "time format 12 hour 24 hour am pm formato ora orario",
    ),
    entry(Section::Messages, "Show seconds", "time clock orologio ora"),
    entry(
        Section::Messages,
        "DATE FORMAT",
        "day month year giorno mese anno",
    ),
    entry(
        Section::Messages,
        "PLAY GIFS, EMOJI AND STICKERS",
        "animation autoplay animated animazioni animate",
    ),
    entry(
        Section::Messages,
        "SHOW SPOILER CONTENT",
        "hidden reveal nascosti",
    ),
    entry(Section::Messages, "Show emoji reactions", "react reazioni"),
    entry(
        Section::Messages,
        "Show link previews",
        "embeds cards website anteprime siti",
    ),
    entry(
        Section::Messages,
        "Spellcheck",
        "spelling typos dictionary grammar ortografia errori dizionario correttore",
    ),
    entry(
        Section::Messages,
        "Collapse long messages",
        "fold show more comprimi",
    ),
    entry(
        Section::Messages,
        "Code block colours",
        "syntax highlight programming colors sintassi codice",
    ),
    entry(
        Section::Messages,
        "Mention people you reply to",
        "ping reply menziona rispondi",
    ),
    entry(
        Section::Messages,
        "Mark messages read on Discord",
        "sync unread receipts sincronizza letti",
    ),
    entry(
        Section::Messages,
        "Remove tracking from links you send",
        "utm privacy url tracciamento",
    ),
    entry(
        Section::Messages,
        "Search on This PC",
        "offline find kept cached messages cerca messaggi senza connessione",
    ),
    entry(
        Section::Messages,
        "Search Inside Files",
        "text txt attachments content offline cerca nel testo dei file allegati",
    ),
    entry(
        Section::Messages,
        "Pin for Me",
        "private pin message top fissa messaggio per me",
    ),
    entry(
        Section::Messages,
        "Bookmark Folders",
        "inbox saved messages organize cartelle segnalibri",
    ),
    entry(
        Section::Notifications,
        "Show desktop notifications",
        "toast popup alerts banner windows avvisi popup",
    ),
    entry(
        Section::Notifications,
        "Show in-app notifications",
        "toast popup alerts avvisi popup",
    ),
    entry(
        Section::Notifications,
        "Enable Unread Message Badge",
        "taskbar icon red dot count barra applicazioni pallino rosso numero",
    ),
    entry(
        Section::Notifications,
        "Enable Taskbar Flashing",
        "blink window attention lampeggia lampeggio barra",
    ),
    entry(
        Section::Notifications,
        "Focus Mode",
        "do not disturb dnd quiet silence non disturbare silenzio concentrazione",
    ),
    entry(
        Section::Notifications,
        "Send a test notification",
        "try check not working toast prova verifica non funziona avvisi",
    ),
    entry(
        Section::Notifications,
        "HOW LONG NOTIFICATIONS SHOW",
        "toast duration time seconds popup durata tempo secondi avvisi",
    ),
    #[cfg(windows)]
    entry(
        Section::Notifications,
        "Read notifications aloud",
        "speak voice narrator tts blind leggi voce sintesi parla",
    ),
    #[cfg(windows)]
    entry(
        Section::Notifications,
        "Recent conversations in the taskbar's menu",
        "jump list windows right click icon barra applicazioni tasto destro",
    ),
    entry(
        Section::Notifications,
        "Friend Gaming Activity",
        "friends playing game started amici giocano",
    ),
    entry(
        Section::Notifications,
        "Warn before a Boost ends",
        "server boost expires expiring nitro renew potenziamento scadenza scade avviso",
    ),
    entry(
        Section::Notifications,
        "Someone reacts to my messages",
        "reaction notifications reazioni notifiche",
    ),
    entry(
        Section::Notifications,
        "NEW SERVERS",
        "mute suppress everyone default silenzia predefinite",
    ),
    entry(
        Section::Notifications,
        "EMAIL NOTIFICATIONS",
        "mail newsletter unsubscribe posta",
    ),
    entry(
        Section::Notifications,
        "SOUNDS",
        "message ping ringtone audio volume suoneria audio",
    ),
    entry(
        Section::Notifications,
        "Disable All Notification Sounds",
        "mute silence quiet silenzia muto",
    ),
    entry(
        Section::Notifications,
        "Make a sound",
        "maker create compose notes melody record microphone custom own note melodia componi registra microfono personalizzato",
    ),
    entry(
        Section::Notifications,
        "Import Pack",
        "sound preset share file condividi preset suoni",
    ),
    entry(
        Section::Accessibility,
        "REDUCED MOTION",
        "animations accessibility motion sickness animazioni accessibilità movimento",
    ),
    entry(
        Section::Accessibility,
        "HIGH CONTRAST",
        "readable visibility colors dark leggibile visibilità",
    ),
    entry(
        Section::Accessibility,
        "Saturation",
        "colors grey colorblind daltonic colori grigio daltonici",
    ),
    entry(
        Section::Accessibility,
        "ROLE COLORS",
        "name colours next to names colorblind colori nomi ruoli daltonici",
    ),
    entry(
        Section::Accessibility,
        "Always underline links",
        "url sottolinea",
    ),
    entry(
        Section::Accessibility,
        "Show marks on switches",
        "toggle icons colorblind interruttori simboli daltonici",
    ),
    entry(
        Section::Accessibility,
        "Color-blind mode",
        "colour blindness daltonic deuteranopia protanopia tritanopia status shapes red green daltonismo rosso verde stato",
    ),
    entry(
        Section::Accessibility,
        "Easy-reading font",
        "dyslexia readable legible typeface open sans dislessia leggibile carattere",
    ),
    entry(
        Section::Accessibility,
        "Read new messages to a screen reader",
        "narrator nvda jaws braille blind speak aloud assistente vocale cieco leggi ad alta voce lettore schermo",
    ),
    entry(
        Section::Accessibility,
        "SPACE BETWEEN MESSAGE GROUPS",
        "density spacing gap compact densità spaziatura",
    ),
    entry(
        Section::Accessibility,
        "LIST DENSITY",
        "compact cozy rows channels members spacing densità compatto righe canali membri touch",
    ),
    entry(
        Section::Accessibility,
        "BIGGER CLICK AREAS",
        "touch screen finger hit target tablet tocco dito schermo pulsanti piccoli mira",
    ),
    entry(
        Section::Accessibility,
        "ZOOM LEVEL",
        "scale bigger larger interface size ingrandire scala interfaccia dimensione",
    ),
    entry(
        Section::Appearance,
        "Theme",
        "dark light mode colors skin amoled black scuro chiaro modalità colori nero",
    ),
    entry(
        Section::Appearance,
        "Default Discord themes",
        "phoenix light ash onyx chiaro scuro predefiniti",
    ),
    entry(
        Section::Appearance,
        "Color themes",
        "gradient blend customize your theme sfumature gradiente personalizza colori",
    ),
    entry(
        Section::Appearance,
        "Colours",
        "accent colors palette accento tavolozza",
    ),
    entry(
        Section::Appearance,
        "Shapes and rounding",
        "corners radius round square angoli rotondi",
    ),
    entry(
        Section::Appearance,
        "Transparency and blur",
        "glass opacity see-through vetro opacità sfocatura",
    ),
    entry(
        Section::Appearance,
        "Background",
        "wallpaper picture image immagine sfondo",
    ),
    entry(
        Section::Appearance,
        "Reduce motion",
        "animations animazioni",
    ),
    entry(
        Section::Appearance,
        "Window",
        "title bar dynamic island barra del titolo",
    ),
    entry(
        Section::Appearance,
        "Layout",
        "arrange move panels sidebar disponi sposta pannelli",
    ),
    entry(
        Section::Performance,
        "Use the system title bar",
        "window frame native finestra cornice",
    ),
    entry(
        Section::Performance,
        "Data Saver",
        "metered traffic bandwidth megabytes downloaded mobile hotspot dati traffico consumo rete scaricati risparmio",
    ),
    entry(
        Section::Performance,
        "Battery mode",
        "laptop power energy saver frames portatile batteria energia risparmio consumo",
    ),
    entry(
        Section::Performance,
        "Play profile effects",
        "cosmetics slow lag cosmetici lento",
    ),
    entry(
        Section::Performance,
        "Show avatar decorations",
        "cosmetics cosmetici",
    ),
    entry(
        Section::Performance,
        "Show nameplates",
        "cosmetics member list targhette cosmetici",
    ),
    entry(
        Section::Performance,
        "Show server tags",
        "guild clan etichette",
    ),
    entry(
        Section::Privacy,
        "Allow DMs from other server members",
        "direct messages strangers messaggi diretti sconosciuti privati",
    ),
    entry(
        Section::Privacy,
        "FRIEND REQUESTS",
        "who can add me chi può aggiungermi amicizia",
    ),
    entry(Section::Privacy, "SPAM FILTERS", "dm junk indesiderati"),
    entry(
        Section::Privacy,
        "SENSITIVE CONTENT FILTERS",
        "nsfw explicit media blur espliciti sfoca adulti",
    ),
    entry(
        Section::Privacy,
        "PROFILE PRIVACY",
        "who sees my profile chi vede il mio profilo",
    ),
    entry(
        Section::Privacy,
        "Age-restricted app commands in direct messages",
        "nsfw adult bot commands comandi adulti età",
    ),
    entry(
        Section::DataPrivacy,
        "HOW DISCORD USES MY DATA",
        "telemetry analytics gdpr telemetria dati",
    ),
    entry(
        Section::DataPrivacy,
        "Request all of my data",
        "gdpr download package export scarica pacchetto",
    ),
    entry(
        Section::Messages,
        "Automatically convert emoticons in your messages to emoji",
        "smiley :) faccine emoticon",
    ),
    // With Stream Proof turned off in Plugins, its switch alone; else all but it.
    sometimes(
        Section::StreamerMode,
        "Stream Proof",
        "obs streaming privacy streamer mode trasmissione diretta nascondi modalità streamer",
    ),
    sometimes(
        Section::StreamerMode,
        "Enable Streamer Mode",
        "obs streaming privacy trasmissione diretta nascondi",
    ),
    sometimes(
        Section::StreamerMode,
        "Hide Personal Information",
        "email phone invite links telefono inviti",
    ),
    sometimes(
        Section::StreamerMode,
        "Hold Back Notifications",
        "streaming popups quiet silenzia",
    ),
    entry(
        Section::Games,
        "Share the game you play",
        "playing activity rich presence gioco attività",
    ),
    entry(
        Section::Games,
        "Status while playing",
        "dnd do not disturb game non disturbare gioco",
    ),
    entry(
        Section::Games,
        "Per-game settings",
        "profile while playing notifications overlay volume push to talk stream preset profilo mentre gioco notifiche voci diretta",
    ),
    entry(
        Section::Games,
        "CUSTOM GAMES",
        "add detect program aggiungi rileva programma",
    ),
    entry(
        Section::ActivityPrivacy,
        "SHARE IN",
        "servers activity who sees server attività chi vede",
    ),
    entry(
        Section::ActivityPrivacy,
        "Allow friends to join my game",
        "party amici entrare gioco",
    ),
    entry(
        Section::Clips,
        "Clipping",
        "record save replay registra salva",
    ),
    entry(
        Section::Clips,
        "Clip Length",
        "seconds duration durata secondi",
    ),
    entry(
        Section::Clips,
        "Storage Location",
        "folder save path cartella salvataggio",
    ),
    entry(
        Section::Clips,
        "Clip Quality",
        "bitrate size sharp dimensione qualità nitidezza",
    ),
    entry(
        Section::Clips,
        "Screenshot Keybind",
        "capture picture shortcut hotkey cattura schermata scorciatoia",
    ),
    sometimes(
        Section::StreamerMode,
        "Auto Stream Proof",
        "automatic go live streaming automatico diretta",
    ),
    sometimes(
        Section::StreamerMode,
        "Turn On with OBS or XSplit",
        "automatic broadcast program automatico trasmissione programma",
    ),
    sometimes(
        Section::StreamerMode,
        "Local Blur",
        "hide messages my screen nascondi messaggi schermo",
    ),
    sometimes(
        Section::StreamerMode,
        "Blackout Stream",
        "hide window capture black screenshot nascondi finestra cattura nero",
    ),
    entry(
        Section::Connections,
        "ADD NEW CONNECTION",
        "link spotify steam twitch youtube github bluesky mastodon domain website account collega dominio sito",
    ),
    entry(
        Section::Connections,
        "CONNECTED ACCOUNTS",
        "unlink disconnect join server display on profile scollega entra mostra profilo",
    ),
    entry(
        Section::Connections,
        "AUTHORIZED APPS",
        "deauthorize revoke bots permissions third party revoca permessi terze parti",
    ),
    sometimes(
        Section::Messages,
        "SPELLCHECK LANGUAGES",
        "dictionary spelling dizionario ortografia lingue",
    ),
    entry(
        Section::Advanced,
        "PORTABLE MODE",
        "usb folder portable chiavetta portatile",
    ),
    entry(
        Section::Overlay,
        "Enable Overlay",
        "in game hud fullscreen voice widget who is speaking names text chat notifications in gioco widget vocale chi parla nomi notifiche chat testuale",
    ),
    // These two once it's on.
    sometimes(
        Section::Overlay,
        "Voice Widget",
        "who is speaking names chi parla nomi",
    ),
    sometimes(
        Section::Overlay,
        "Show text chat notifications",
        "in game messages messaggi in gioco",
    ),
    entry(
        Section::Keybinds,
        "KEYBOARD SHORTCUTS",
        "keyboard combos keys hotkeys list elenco tasti scorciatoie combinazioni",
    ),
    entry(
        Section::Keybinds,
        "Add a Keybind",
        "shortcut hotkey push to talk mute deafen global keys scorciatoia tasti rapidi muto cuffie",
    ),
    entry(
        Section::Language,
        "SELECT A LANGUAGE",
        "english italian locale inglese italiano",
    ),
    entry(
        Section::Language,
        "TRANSLATE MESSAGES",
        "translation deepl google libretranslate traduzione traduttore before sending prima di inviare",
    ),
    sometimes(
        Section::Language,
        "Translate before sending",
        "translation traduzione",
    ),
    sometimes(
        Section::Advanced,
        "Start when you sign in",
        "autostart startup boot launch open with windows avvio automatico accensione apri con",
    ),
    entry(
        Section::Advanced,
        "Close to tray",
        "minimize background quit system tray icon riduci chiudi sfondo area di notifica icona",
    ),
    entry(
        Section::Advanced,
        "Allow multiple windows",
        "second instance seconda finestra",
    ),
    entry(
        Section::Performance,
        "Enable Game Mode",
        "fps lag performance prestazioni gioco",
    ),
    entry(
        Section::Performance,
        "Render with the GPU",
        "hardware acceleration graphics card accelerazione scheda video",
    ),
    entry(
        Section::Performance,
        "Encode streams with the GPU",
        "hardware nvenc go live accelerazione diretta",
    ),
    #[cfg(windows)]
    entry(
        Section::Performance,
        "Decode streams with the GPU",
        "hardware video watch cpu accelerazione dirette guardare",
    ),
    entry(
        Section::Performance,
        "Trim memory when away",
        "ram usage memoria consumo",
    ),
    entry(
        Section::Performance,
        "THIS START",
        "startup slow launch time report boot avvio lento tempo apertura resoconto",
    ),
    entry(
        Section::Performance,
        "WHAT MOVES",
        "animations cost cpu processor frames animazioni costo processore fotogrammi",
    ),
    entry(
        Section::Performance,
        "MEMORY",
        "ram usage parts pictures memoria consumo uso parti immagini",
    ),
    entry(
        Section::Performance,
        "Note slow frames for a week",
        "late stutter jank fps lag cause gpu fotogrammi lenti scatti causa ritardo",
    ),
    entry(
        Section::Performance,
        "WHEN IT STOPPED ANSWERING",
        "hang freeze stuck frozen slow lag blocco bloccato blocchi lento",
    ),
    entry(
        Section::Advanced,
        "LOCAL ACCESS",
        "ports programs connected rpc disconnect security porte programmi collegati sicurezza",
    ),
    entry(
        Section::Advanced,
        "PICTURE CACHE",
        "clear storage disk space move another drive svuota spazio disco sposta altro disco",
    ),
    entry(
        Section::Advanced,
        "Smaller pictures on disk",
        "png lossless preview quality compress space cache anteprime qualità comprimi spazio disco",
    ),
    entry(
        Section::Advanced,
        "STORAGE",
        "disk space size clean delete cache clips logs crash spazio disco pulisci elimina occupa registri",
    ),
    sometimes(
        Section::Advanced,
        "CONNECTION",
        "ping gateway offline reconnect session connessione rete sessione",
    ),
    entry(Section::Advanced, "APP ICON", "logo taskbar logo"),
    entry(
        Section::Advanced,
        "FOLDERS",
        "logs data cache open registri dati",
    ),
    entry(
        Section::Advanced,
        "SETTINGS BACKUP",
        "export import restore undo copy copies check esporta importa ripristina annulla copia copie controlla",
    ),
    entry(
        Section::Advanced,
        "SETTINGS SYNC",
        "share other pc computer folder cloud syncthing sincronizza impostazioni condividi cartella altro computer",
    ),
    entry(
        Section::Advanced,
        "Share the settings with your other PCs",
        "sync folder cloud sincronizza impostazioni cartella",
    ),
    entry(
        Section::Advanced,
        "Copy the settings every day",
        "backup automatic daily restore undo reset copia automatica giornaliera ripristina annulla",
    ),
    entry(
        Section::Advanced,
        "Developer Mode",
        "copy id copia id sviluppatore",
    ),
    entry(
        Section::Advanced,
        "Detailed logs",
        "debug support registri assistenza",
    ),
    entry(
        Section::Security,
        "Use a proxy",
        "socks5 http vpn network rete",
    ),
    entry(
        Section::Security,
        "ENCRYPTED DNS",
        "doh cloudflare network rete",
    ),
    entry(
        Section::Security,
        "App Lock",
        "password pin lock screen blocco",
    ),
    entry(
        Section::Security,
        "Scam Links",
        "phishing malicious truffe pericolosi",
    ),
    entry(
        Section::Security,
        "Suspicious Files",
        "virus malware exe sospetti pericolosi",
    ),
    entry(
        Section::Security,
        "Encrypted Messages",
        "e2ee secret end to end segreti cifrati",
    ),
    entry(
        Section::Security,
        "Image Metadata",
        "exif gps location photo posizione foto",
    ),
    sometimes(
        Section::About,
        "Check for updates",
        "version upgrade new release versione aggiorna",
    ),
    entry(
        Section::About,
        "Check for updates automatically",
        "auto update aggiornamento automatico",
    ),
    entry(Section::About, "Update nightlies", "beta preview anteprima"),
    sometimes(
        Section::About,
        "Go back if a new version doesn't start",
        "rollback automatic crash precedente automatico",
    ),
    sometimes(
        Section::About,
        "Go back one version",
        "downgrade previous older rollback precedente vecchia",
    ),
    sometimes(
        Section::About,
        "Try another BACKCORD",
        "compare exe program build switch confronta programma versione prova torna",
    ),
    entry(Section::About, "Copy version", "build number numero"),
    entry(
        Section::Discord,
        "Hide messages from people you blocked",
        "ignore blocked bloccati nascondi",
    ),
    sometimes(
        Section::Discord,
        "Search blocked accounts",
        "unblock sblocca bloccati",
    ),
    entry(
        Section::Help,
        "COMING FROM DISCORD",
        "migrate official moving migrare ufficiale passaggio trasferimento",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// What [`ENTRIES`] alone finds.
    fn index() -> Index {
        let pages: Vec<Section> = super::super::pages().map(|(page, ..)| page).collect();
        Index::new(pages)
    }

    fn found(query: &str) -> Vec<(Section, String)> {
        index()
            .find(query)
            .rows
            .into_iter()
            .map(|(_, row)| (row.section, row.label))
            .collect()
    }

    fn has(query: &str, section: Section, label: &str) -> bool {
        found(query).contains(&(section, label.to_owned()))
    }

    #[test]
    fn a_setting_is_found_by_the_words_people_call_it() {
        assert!(has(
            "autostart",
            Section::Advanced,
            "Start when you sign in"
        ));
        assert!(has("hotkey", Section::Keybinds, "Add a Keybind"));
        assert!(has(
            "krisp",
            Section::Voice,
            "NOISE SUPPRESSION IN DISCORD CALLS"
        ));
        assert!(
            has("size text", Section::Messages, "TEXT SIZE"),
            "any order"
        );
        assert!(has("ATTIVITA", Section::Voice, "INPUT MODE"), "no accents");
        assert!(found("").is_empty() && found("zzqx").is_empty());
    }

    #[test]
    fn the_sound_maker_and_its_neighbours_are_found() {
        for words in ["make a sound", "crea un suono", "sound maker"] {
            assert!(
                has(words, Section::Notifications, "Make a sound"),
                "{words}"
            );
        }
        assert!(has("sound preset", Section::Notifications, "Import Pack"));
        assert!(has(
            "soundboard speakers",
            Section::Voice,
            "SOUNDBOARD PLAYS ON"
        ));
        assert!(has(
            "noise per device",
            Section::Voice,
            "Each microphone keeps its own noise settings"
        ));
        let voice = lands_on(Section::Voice, "Make a sound".to_owned());
        assert_eq!(voice, "Make a sound", "of that page alone");
    }

    #[test]
    fn a_heading_reads_as_a_sentence() {
        assert_eq!(quiet("ENCRYPTED DNS"), "Encrypted DNS");
        assert_eq!(quiet("TEXT SIZE"), "Text size");
        assert_eq!(quiet("Voice gate"), "Voice gate");
    }

    #[test]
    fn the_words_met_on_the_page_say_how_far_to_scroll() {
        let at = |y: f32| Rectangle {
            x: 0.0,
            y,
            width: 100.0,
            height: 20.0,
        };
        let mut reveal = Reveal {
            page: Id::new("page"),
            label: "CLOCK".to_owned(),
            last: false,
            view: Some((
                at(100.0),
                Rectangle {
                    height: 900.0,
                    ..at(100.0)
                },
            )),
            at: None,
            whole: false,
            spot: Rectangle::default(),
        };
        reveal.text(None, at(40.0), "CLOCK");
        assert_eq!(reveal.at, None, "the result's own row, outside the page");
        reveal.text(None, at(600.0), "CLOCK");
        assert_eq!(reveal.at, Some(476.0));
        assert_eq!(reveal.spot.y, 500.0);
        reveal.text(None, at(700.0), "CLOCK");
        assert_eq!(reveal.spot.y, 500.0, "the first");
        reveal.last = true;
        reveal.text(None, at(700.0), "CLOCK");
        assert_eq!(reveal.spot.y, 600.0, "the last");
        reveal.text(None, at(800.0), "CLO…");
        assert_eq!(reveal.spot.y, 600.0, "one cut short never over it");
    }

    #[test]
    fn a_label_cut_to_its_room_is_known_by_its_start() {
        let label = "Delete my messages in servers";
        assert!(is_cut("Delete my mess…", label));
        assert!(is_cut("Delete my …", label), "cut after a space");
        assert!(!is_cut("Delete your mess…", label));
        assert!(!is_cut("Delete my mess", label), "not cut");
        assert!(!is_cut("…", label) && !is_cut(" …", label), "no words");
        assert!(!is_cut("Delete my messages in servers…", label));
    }

    /// The pages come in one at a time, each once, Voice's advanced settings
    /// after it; one that isn't waited for is let go.
    #[test]
    fn it_is_made_part_by_part() {
        let named = |words: &str| Named {
            words: words.to_owned(),
            about: None,
            button: false,
        };
        let brought = |part: Part, names: &[&str]| Brought {
            part,
            names: names.iter().map(|words| named(words)).collect(),
            switches: Vec::new(),
            cards: Vec::new(),
            unfolded: 0,
        };
        let mut index = Index::new(vec![Section::Voice, Section::About]);
        assert_eq!(index.left.len(), 4);
        index.take(brought(Part::Page(Section::About), &["Too early"]));
        assert_eq!(index.left.len(), 4);
        assert!(index.find("too early").rows.is_empty());
        index.take(brought(Part::Page(Section::Voice), &["Quokka", "Quokka"]));
        assert_eq!(index.find("quokka").rows.len(), 1, "found at once");
        index.take(brought(
            Part::Advanced(Section::Voice),
            &["Quokka", "Wombat"],
        ));
        assert!(!index.is_advanced(Section::Voice, "Quokka"));
        assert!(index.is_advanced(Section::Voice, "Wombat"));
        index.take(brought(Part::Page(Section::About), &[]));
        index.take(brought(Part::Cards, &[]));
        assert!(index.left.is_empty() && index.others.is_none());
        assert!(index.is_of(&[Section::Voice, Section::About]));
        assert!(!index.is_of(&[Section::Voice]));
    }

    /// What a page has only at times is found while it's there: once the
    /// page came without it, no result leads to nothing.
    #[test]
    fn a_setting_its_page_hasnt_now_isnt_found() {
        let back = "Go back one version";
        let with = |names: &[&str]| {
            let mut index = Index::new(vec![Section::About]);
            assert!(index.rows().iter().any(|row| row.label == back));
            index.take(Brought {
                part: Part::Page(Section::About),
                names: names
                    .iter()
                    .map(|words| Named {
                        words: (*words).to_owned(),
                        about: None,
                        button: false,
                    })
                    .collect(),
                switches: Vec::new(),
                cards: Vec::new(),
                unfolded: 0,
            });
            index
        };
        let finds = |index: &Index| {
            index
                .find("rollback")
                .rows
                .iter()
                .any(|(_, row)| row.label == back)
        };
        let kept = with(&[back, "Copy version"]);
        assert!(finds(&kept));
        assert_eq!(
            kept.rows().iter().filter(|row| row.label == back).count(),
            1
        );
        let gone = with(&["Copy version"]);
        assert!(!finds(&gone));
        assert!(
            gone.rows().iter().any(|row| row.label == "Copy version"),
            "only what's there at times goes"
        );
    }

    #[test]
    fn a_setting_shown_only_in_advanced_mode_says_so() {
        let advanced = |label: &str| {
            index()
                .rows()
                .into_iter()
                .find(|row| row.section == Section::Voice && row.label == label)
                .map(|row| row.advanced)
        };
        assert_eq!(advanced("Voice gate"), Some(true));
        assert_eq!(advanced("Studio mode"), Some(true));
        assert_eq!(advanced("INPUT MODE"), Some(false));
    }

    #[test]
    fn slips_of_the_fingers_are_counted() {
        assert_eq!(apart("overlay", "overlay"), Some(0));
        assert_eq!(apart("ovelray", "overlay"), Some(1), "two swapped");
        assert_eq!(apart("overly", "overlay"), Some(1), "one missing");
        assert_eq!(apart("notifche", "notifiche"), Some(1));
        assert_eq!(apart("notifiv", "notifications"), Some(1), "its start");
        assert_eq!(apart("fnt", "font"), None, "too short to tell");
        assert_eq!(apart("zzqx", "zoom"), None);
        assert_eq!(apart("overlay", "over"), None);
    }

    #[test]
    fn small_words_and_slips_are_forgiven() {
        assert!(has("the size of the text", Section::Messages, "TEXT SIZE"));
        assert!(has("ttext siez", Section::Messages, "TEXT SIZE"));
        assert!(has(
            "rumore",
            Section::Voice,
            "NOISE SUPPRESSION IN DISCORD CALLS"
        ));
        assert!(has("scorciatoia", Section::Keybinds, "Add a Keybind"));
    }

    /// The name itself comes before those that only start with it, hold it,
    /// or go by it.
    #[test]
    fn the_best_match_comes_first() {
        let found = index().find("voice gate");
        assert_eq!(
            found.rows.first().map(|(_, row)| row.label.as_str()),
            Some("Voice gate")
        );
        assert!(
            found
                .rows
                .is_sorted_by_key(|(score, _)| std::cmp::Reverse(*score))
        );
        assert!(matches!(
            found.best(|_| true),
            Some(Thing::Row(row)) if row.label == "Voice gate"
        ));
        assert_eq!(
            index().find("keybinds").best(|_| true),
            Some(Thing::Page(Section::Keybinds))
        );
    }

    #[test]
    fn a_preferences_name_in_the_code_reads_as_words() {
        assert_eq!(coded("FakeNitro(true)"), "fake nitro fakenitro");
        assert_eq!(coded("Setting(MarkAll(false))"), "mark all markall");
    }
}
