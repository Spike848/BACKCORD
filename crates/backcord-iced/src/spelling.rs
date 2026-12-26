//! The composer's spellcheck (docs/client/writing.md#spellcheck): the
//! core's speller for the languages chosen, made as the window opens or the
//! choice changes and let go of when it's turned off, which the fields ask
//! what to mark (`field::Spelling`), and the menu's rows for a misspelled
//! word: its suggestions, Add to Dictionary, and Spellcheck and Languages,
//! as Discord's text menu has them.

use backcord_core::spelling::{Language, Speller};
use backcord_iced_kit::i18n::{self, tr};

use crate::{
    app::App,
    composer::Writing,
    layout::Prefs,
    menus::{MenuAct, MenuRow},
};

/// The speller while spellcheck is on, and the languages it was made for.
#[derive(Default)]
pub struct Spelling {
    speller: Option<Speller>,
    languages: Vec<Language>,
}

impl Spelling {
    /// Makes the speller for `prefs`, or lets go of it, as they say; one
    /// already made for the same languages stays.
    pub fn follow(&mut self, prefs: &Prefs, root: &std::path::Path) {
        if !on(prefs) {
            self.speller = None;
            self.languages.clear();
            return;
        }
        let languages = languages(prefs);
        if self.speller.is_some() && self.languages == languages {
            return;
        }
        let folders = [root.join("dictionaries")];
        self.speller = Some(Speller::new(
            &languages,
            &folders,
            prefs.learned_words.iter().cloned(),
        ));
        self.languages = languages;
    }

    pub fn speller(&self) -> Option<&Speller> {
        self.speller.as_ref()
    }

    /// A speller given whole, as tests give one.
    #[cfg(test)]
    pub fn set(&mut self, speller: Speller) {
        self.languages = Language::ALL
            .into_iter()
            .filter(|language| speller.has(*language))
            .collect();
        self.speller = Some(speller);
    }
}

impl backcord_iced_kit::field::Spelling for Spelling {
    fn misspelled(&self, text: &str) -> Vec<std::ops::Range<usize>> {
        self.speller
            .as_ref()
            .map_or_else(Vec::new, |speller| speller.misspelled(text))
    }

    fn generation(&self) -> u64 {
        self.speller.as_ref().map_or(0, Speller::generation)
    }
}

/// Whether spellcheck is on: unless turned off, as Discord's is.
pub fn on(prefs: &Prefs) -> bool {
    prefs.spellcheck.unwrap_or(true)
}

/// The languages chosen; unset, English, and Italian too where the window
/// speaks it.
pub fn languages(prefs: &Prefs) -> Vec<Language> {
    match &prefs.spellcheck_languages {
        Some(tags) => tags
            .iter()
            .filter_map(|tag| Language::from_tag(tag))
            .collect(),
        None if i18n::language() == i18n::Language::Italian => {
            vec![Language::English, Language::Italian]
        }
        None => vec![Language::English],
    }
}

/// A spelling row of the field's menu was chosen; the word or the
/// suggestion is the row's key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// The misspelled word, by its byte range in the field's text, takes
    /// the suggestion.
    Replace(Writing, usize, usize),
    /// The word joins this device's dictionary, or leaves it.
    Learn(bool),
    /// Spellcheck on or off.
    Toggle,
    /// A language checked, or no longer.
    Language(Language),
    /// A row that only shows: No suggestions, and Languages, which opens
    /// its submenu.
    Nothing,
}

/// The rows a field's menu starts with for the word at the caret: its
/// suggestions and Add to Dictionary while it's misspelled, Remove from
/// Dictionary once it was added; and the rows it ends with, Spellcheck and
/// its Languages.
pub fn menu_rows(app: &App, which: Writing) -> (Vec<MenuRow>, Vec<MenuRow>) {
    let prefs = &app.layout.prefs;
    let mut first = Vec::new();
    if let Some(speller) = app.composer.spelling.speller() {
        let draft = crate::composer::writing(app.ctx(), which);
        let text = draft.text();
        if draft.selection().is_none()
            && let Some(range) = backcord_core::spelling::word_at(&text, draft.caret())
        {
            let word = &text[range.clone()];
            if speller.learned(word) {
                first.push(
                    MenuRow::plain(
                        MenuAct::Spelling(Act::Learn(false)),
                        tr("Remove from Dictionary"),
                    )
                    .key(word),
                );
            } else if !speller.is_correct(word) {
                let suggestions = speller.suggestions(word);
                if suggestions.is_empty() {
                    first.push(MenuRow {
                        disabled: true,
                        ..MenuRow::plain(MenuAct::Spelling(Act::Nothing), tr("No suggestions"))
                    });
                }
                for suggestion in suggestions {
                    first.push(
                        MenuRow::plain(
                            MenuAct::Spelling(Act::Replace(which, range.start, range.end)),
                            suggestion.clone(),
                        )
                        .key(suggestion),
                    );
                }
                first.push(
                    MenuRow::plain(MenuAct::Spelling(Act::Learn(true)), tr("Add to Dictionary"))
                        .key(word),
                );
            }
        }
    }
    let chosen = languages(prefs);
    let submenu = Language::ALL
        .into_iter()
        .map(|language| {
            let missing = app
                .composer
                .spelling
                .speller()
                .is_some_and(|speller| chosen.contains(&language) && !speller.has(language));
            MenuRow {
                check: crate::controls::Check::Box(chosen.contains(&language)),
                subtitle: missing.then(|| tr("No dictionary on this device").into()),
                ..MenuRow::plain(
                    MenuAct::Spelling(Act::Language(language)),
                    tr(language.name()),
                )
            }
        })
        .collect();
    let last = vec![
        MenuRow {
            separated: true,
            check: crate::controls::Check::Box(on(prefs)),
            ..MenuRow::plain(MenuAct::Spelling(Act::Toggle), tr("Spellcheck"))
        },
        MenuRow {
            submenu,
            check: crate::controls::Check::Submenu,
            ..MenuRow::plain(MenuAct::Spelling(Act::Nothing), tr("Languages"))
        },
    ];
    (first, last)
}

/// What a spelling row does, with its key: the suggestion, or the word.
pub fn act(app: &mut App, act: Act, key: &str) -> iced::Task<crate::app::Message> {
    let root = app.client.root().to_owned();
    match act {
        Act::Replace(which, start, end) => {
            let draft = crate::composer::writing(app.ctx(), which);
            let text = draft.text();
            if start <= end
                && end <= text.len()
                && text.is_char_boundary(start)
                && text.is_char_boundary(end)
            {
                let mut changed = text;
                changed.replace_range(start..end, key);
                crate::composer::replace_text(app, which, changed, start + key.len());
            }
            iced::widget::operation::focus(crate::thread::field_id(which))
        }
        Act::Learn(learned) => {
            let words = &mut app.layout.prefs.learned_words;
            let lower = key.to_lowercase();
            words.retain(|each| each.to_lowercase() != lower);
            if learned {
                words.push(key.to_owned());
            }
            crate::layout::store(&root, "learned_words", &*words);
            if let Some(speller) = &mut app.composer.spelling.speller {
                speller.learn(key, learned);
            }
            iced::Task::none()
        }
        Act::Toggle => {
            let on = !on(&app.layout.prefs);
            app.layout.prefs.spellcheck = Some(on);
            crate::layout::store(&root, "spellcheck", on);
            app.composer.spelling.follow(&app.layout.prefs, &root);
            iced::Task::none()
        }
        Act::Language(language) => {
            let mut chosen = languages(&app.layout.prefs);
            if let Some(at) = chosen.iter().position(|each| *each == language) {
                chosen.remove(at);
            } else {
                chosen.push(language);
            }
            choose_languages(app, &chosen);
            iced::Task::none()
        }
        Act::Nothing => iced::Task::none(),
    }
}

/// Keeps `chosen` as the languages checked, in the menu's order, and
/// makes the speller for them.
pub fn choose_languages(app: &mut App, chosen: &[Language]) {
    let tags = tags(chosen);
    crate::layout::store(app.client.root(), "spellcheck_languages", &tags);
    app.layout.prefs.spellcheck_languages = Some(tags);
    let root = app.client.root().to_owned();
    app.composer.spelling.follow(&app.layout.prefs, &root);
}

/// The tags `layout.json` keeps `chosen` by, in the menu's order.
pub fn tags(chosen: &[Language]) -> Vec<String> {
    Language::ALL
        .into_iter()
        .filter(|language| chosen.contains(language))
        .map(|language| language.tag().to_owned())
        .collect()
}
