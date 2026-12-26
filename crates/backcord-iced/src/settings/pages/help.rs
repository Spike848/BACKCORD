//! Help: what's asked in one's own words, answered with what does it, what
//! it is, how to reach it and a button that goes there; and, before a
//! question, what someone coming from Discord finds: what comes with the
//! account, what to set again here and where things are.
//!
//! Nothing here is a list of functions to keep. The answers are Settings'
//! search's (`settings/search.rs`: every page, setting and plug-in, laid out
//! by their own pages) and the keys' (`shortcuts.rs`). [`AGAIN`] and
//! [`WHERE`] only point at settings by their labels, which a test looks for
//! on their pages.

use std::cmp::Reverse;

use backcord_core::application::AppState;
use backcord_iced_kit::i18n::{tf, tr};
use iced::{
    Alignment, Element, Length,
    widget::{column, row, text},
};

use crate::{
    app::Message,
    controls::{Kind, action},
    fonts::BOLD,
    form,
    pictures::Icon,
    settings::{
        Event, Page, Section, Settings, listed,
        search::{self, Thing},
    },
    shortcuts::{self, Row as Keys},
};

/// Its field.
const FIELD: &str = "help-question";
/// The most answers shown, and the most shortcuts under them.
const ANSWERS: usize = 10;
const SHORTCUTS: usize = 4;

/// What BACKCORD keeps on this PC, which Discord's app doesn't bring: each
/// a setting's page and its label there, in English.
const AGAIN: [(Section, &str); 8] = [
    (Section::Appearance, "Theme"),
    (Section::Accessibility, "ZOOM LEVEL"),
    (Section::Voice, "MICROPHONE"),
    (Section::Voice, "INPUT MODE"),
    (Section::Keybinds, "Add a Keybind"),
    (Section::Notifications, "SOUNDS"),
    (Section::Overlay, "Enable Overlay"),
    (Section::Advanced, "Close to tray"),
];
/// Settings people look for first, as [`AGAIN`] has them.
const WHERE: [(Section, &str); 6] = [
    (Section::Privacy, "FRIEND REQUESTS"),
    (Section::Games, "Share the game you play"),
    (Section::Messages, "TEXT SIZE"),
    (Section::StreamerMode, "Enable Streamer Mode"),
    (Section::Clips, "Clipping"),
    (Section::Advanced, "Developer Mode"),
];
/// The shortcuts that find anything, by their names in Keyboard Combos.
const FINDERS: [&str; 3] = [
    "Toggle QuickSwitcher",
    "Toggle Command Palette",
    "Keyboard Combos",
];

/// The settings the page points at and the shortcuts it names, for the
/// tests.
#[cfg(test)]
pub fn places() -> (Vec<(Section, &'static str)>, &'static [&'static str]) {
    (AGAIN.into_iter().chain(WHERE).collect(), &FINDERS)
}

/// Something that answers, and what it is, where its page says it.
struct Answer {
    thing: Thing,
    about: Option<String>,
}

/// The question, and what was found for it.
#[derive(Default)]
pub struct Help {
    pub query: String,
    answers: Vec<Answer>,
    keys: Vec<Keys>,
}

impl Help {
    /// Whether something is asked.
    pub fn asks(&self) -> bool {
        !self.query.trim().is_empty()
    }

    /// Where Enter goes: the first answer.
    pub fn first(&self) -> Option<Thing> {
        self.answers.first().map(|answer| answer.thing.clone())
    }
}

impl Settings {
    /// Answers `query` with what the search has so far; the pages it has
    /// yet to lay out answer as they come ([`Settings::gather`]).
    pub(in crate::settings) fn ask(&mut self, query: String, state: &AppState) {
        let mut help = Help::default();
        if !query.trim().is_empty() {
            let index = self.look_among(state);
            let found = index.find(&query);
            let rows = found
                .rows
                .into_iter()
                .map(|(score, row)| (score, Thing::Row(row)));
            let cards = found
                .cards
                .into_iter()
                .map(|(score, card)| (score, Thing::Card(card)));
            let pages = found
                .pages
                .into_iter()
                .map(|(score, page)| (score, Thing::Page(page)));
            // Not itself.
            let mut things: Vec<(u32, Thing)> = rows
                .chain(cards)
                .chain(pages)
                .filter(|(_, thing)| match thing {
                    Thing::Page(page) => *page != Section::Help,
                    Thing::Row(row) => row.section != Section::Help,
                    Thing::Card(_) => true,
                })
                .collect();
            things.sort_by_key(|(score, _)| Reverse(*score));
            things.truncate(ANSWERS);
            help.answers = things
                .into_iter()
                .map(|(_, thing)| Answer {
                    about: index.says(&thing).map(str::to_owned),
                    thing,
                })
                .collect();
            help.keys = shortcuts::matching(&search::plain(&query))
                .into_iter()
                .flat_map(|(_, rows)| rows)
                .take(SHORTCUTS)
                .collect();
        }
        help.query = query;
        self.help = help;
        // As the search's own words do: the next page is asked for again.
        self.gathering = None;
    }
}

/// A button that goes somewhere.
fn open<'a>(theme: &crate::theme::Theme, message: Message) -> Element<'a, Message> {
    action(theme, tr("Open"), Kind::Plain, Some(message)).into()
}

impl<'a> Page<'a> {
    pub(in crate::settings) fn help_page(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let help = &self.s.help;
        let question = form::field(theme, FIELD, tr("What do you want to do?"), &help.query)
            .on_input(|query| Message::Settings(Event::Ask(query)))
            .on_submit(Message::Settings(Event::AskFirst));
        let mut parts = vec![
            form::title(theme, tr("Help")),
            form::note(
                theme,
                tr(
                    "Write what you want to do, in your own words. Help says what does it and where it is, and takes you there. It knows every setting, plugin and shortcut.",
                ),
            ),
            question.into(),
        ];
        if help.asks() {
            parts.extend(self.answers());
        } else {
            parts.extend([
                self.comes_along(),
                self.set_again(),
                self.where_things_are(),
            ]);
        }
        form::page(parts)
    }

    /// What answers the question, a card each, then the keys that do.
    fn answers(self) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let help = &self.s.help;
        let mut parts: Vec<Element<'a, Message>> = help
            .answers
            .iter()
            .map(|answer| self.answer(answer))
            .collect();
        if !help.keys.is_empty() {
            let mut keys = column![].spacing(form::TIGHT);
            for &(what, ref caps) in &help.keys {
                keys = keys.push(self.keys(what, caps));
            }
            keys = keys.push(self.place(Section::Keybinds, "KEYBOARD SHORTCUTS"));
            parts.push(form::card(theme, keys));
        }
        if parts.is_empty() {
            let words = if self.s.gathering.is_some() {
                tr("Searching…")
            } else {
                tr("Nothing found. Try a single word, such as noise, theme or overlay.")
            };
            parts.push(form::note(theme, words));
        }
        parts
    }

    /// One answer: its name, what it is, how to reach it, and Open.
    fn answer(self, answer: &'a Answer) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let (name, how, message) = match &answer.thing {
            Thing::Page(page) => (
                page.title().to_owned(),
                tr("A page of Settings.").to_owned(),
                Event::Open(*page),
            ),
            Thing::Row(row) => {
                let page = [row.section.title().to_owned()];
                let how = if row.advanced {
                    tf(
                        "In Settings, {}, among its advanced settings: Open shows them.",
                        &page,
                    )
                } else {
                    tf("In Settings, {}, under this name.", &page)
                };
                (
                    search::quiet(&row.label),
                    how,
                    Event::Find(row.section, row.label.clone()),
                )
            }
            Thing::Card(card) => {
                let home = card.home.filter(|home| listed(*home, self.cx.state));
                let page = home.unwrap_or(Section::Extras).title().to_owned();
                (
                    card.name.clone(),
                    tf(
                        "A plugin: in Settings, {}, turn on the switch on its card.",
                        &[page],
                    ),
                    Event::FindCard(card.clone()),
                )
            }
        };
        let mut words = column![text(name).size(16).font(BOLD).color(theme.text)].spacing(4);
        if let Some(about) = &answer.about {
            words = words.push(form::note_in(about.as_str(), theme.secondary));
        }
        words = words.push(form::note(theme, how));
        form::card(
            theme,
            form::beside(words, open(theme, Message::Settings(message))),
        )
    }

    /// A shortcut: what it does and its keys.
    fn keys(self, what: &'static str, caps: &[&'static str]) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut keys = row![].spacing(4).align_y(Alignment::Center);
        for key in caps {
            keys = keys.push(shortcuts::key_cap(self.cx, key));
        }
        row![
            text(tr(what))
                .size(14)
                .color(theme.secondary)
                .width(Length::Fill),
            keys
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    }

    /// The setting `label` of the page `section`: its name, its page, Open.
    fn place(self, section: Section, label: &'static str) -> Element<'a, Message> {
        let label = tr(label);
        self.line(
            search::quiet(label),
            section.title(),
            Message::Settings(Event::Find(section, label.to_owned())),
        )
    }

    /// Something to open: its name, a line about it, Open.
    fn line(self, name: String, about: &'static str, message: Message) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        form::beside(
            column![
                text(name).size(16).color(theme.text),
                form::note(theme, about)
            ]
            .spacing(2),
            open(theme, message),
        )
    }

    /// The settings of `places` whose pages show here.
    fn places(
        self,
        places: &'static [(Section, &'static str)],
    ) -> impl Iterator<Item = Element<'a, Message>> {
        places
            .iter()
            .filter(move |(section, _)| listed(*section, self.cx.state))
            .map(move |&(section, label)| self.place(section, label))
    }

    /// Coming from Discord: what's here with the account.
    fn comes_along(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut parts = vec![
            form::heading(theme, tr("COMING FROM DISCORD")),
            form::note(
                theme,
                tr(
                    "BACKCORD uses the same Discord account. These stay with it, so they're here as soon as you sign in:",
                ),
            ),
        ];
        for words in [
            tr("Your servers in their order and folders, your friends, chats and blocked people"),
            tr("What you muted, and each server's and channel's notifications"),
            tr("Your profile, status and privacy choices, favourite GIFs and sounds"),
        ] {
            parts.push(
                row![
                    self.cx.look.glyph(Icon::Check, 14, theme.muted),
                    text(words)
                        .size(14)
                        .color(theme.secondary)
                        .width(Length::Fill),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .into(),
            );
        }
        form::group(parts)
    }

    /// Coming from Discord: what this PC keeps, to choose again.
    fn set_again(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut parts = vec![
            form::heading(theme, tr("WHAT TO SET AGAIN HERE")),
            form::note(
                theme,
                tr(
                    "BACKCORD keeps these on this PC and doesn't take them from Discord's app. The volume you gave each person is one too: right-click them in a call.",
                ),
            ),
        ];
        parts.extend(self.places(&AGAIN));
        parts.push(self.line(
            tr("Import from Other Mods").to_owned(),
            tr("If you had a mod for Discord on this PC: its plugins and its themes' colours."),
            Message::Settings(Event::ToPlugin("Import from Other Mods")),
        ));
        form::group(parts)
    }

    /// Where the usual things are, and what finds the rest.
    fn where_things_are(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut parts = vec![
            form::heading(theme, tr("WHERE THINGS ARE")),
            form::note(
                theme,
                tr(
                    "The gear by your name opens Settings, in Discord's order. Right-click a server, a channel, a person or a message for its menu.",
                ),
            ),
        ];
        for (what, caps) in shortcuts::combos_named(&FINDERS) {
            parts.push(self.keys(what, &caps));
        }
        parts.extend(self.places(&WHERE));
        parts.push(self.line(
            tr("Discord's own help").to_owned(),
            tr("About the account and its servers. It opens in your browser."),
            Message::Bar(crate::window_bar::Event::Help),
        ));
        form::group(parts)
    }
}
