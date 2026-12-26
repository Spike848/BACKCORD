//! Language: the language the interface shows, as Discord's Language
//! page chooses it. Until one is chosen it's the system's. Under it,
//! Translate Messages: the service messages are translated with
//! (`crate::translate`), the language they're translated into, and
//! translating what's written before it's sent.

use backcord_core::backcord_discord::{
    message::LanguageWords,
    translate::{LANGUAGES, Service},
};
use backcord_iced_kit::i18n::{self, Language, tr};
use iced::Element;

use super::{Pref, pref};
use crate::settings::{Drop, Event, Page};
use crate::{
    app::Message,
    controls::choices,
    ctx::{Cx, Pref as Shown, Request},
    form::{self, switch},
    layout::Prefs,
    translate::SERVICES,
};

/// The fields of the translation service's address and key.
pub const TRANSLATE_URL_FIELD: &str = "translate-url";
pub const TRANSLATE_KEY_FIELD: &str = "translate-key";

/// A change to Translate Messages.
#[derive(Clone, Debug)]
pub enum Translation {
    /// The service, one past its place in `SERVICES`; 0 none.
    Service(usize),
    /// LibreTranslate's address, and the chosen service's key, written.
    Url(String),
    Key(String),
    /// The language messages are translated into: 0 the interface's, else
    /// one past its place in `LANGUAGES`.
    To(usize),
    /// Translate before sending, and the language it translates into, by
    /// its place in `LANGUAGES`.
    Sent(bool),
    SentTo(usize),
}

/// The language Language chose, or the system's.
pub fn language(prefs: &Prefs) -> Language {
    prefs
        .language
        .as_deref()
        .map_or_else(Language::of_system, Language::of_code)
}

/// Shows the interface in `language` from the next view on, and the dates
/// and names the core writes in messages with it.
pub fn show_language(language: Language) {
    i18n::set_language(language);
    let shown = i18n::language();
    backcord_core::clock::set_italian_dates(shown == Language::Italian);
    let words = |after_weekday| LanguageWords {
        fixed: tr,
        made: |text| i18n::t(text),
        after_weekday,
    };
    backcord_core::clock::set_language_words(match shown {
        // The core has these two of its own.
        Language::English | Language::Italian => None,
        Language::Spanish => Some(words(", ")),
        Language::French => Some(words(" ")),
    });
}

/// Shows the interface in the language at `index` of `Language::ALL`, at
/// once: the lists, the rows and the times are made again in it.
pub(super) fn choose(index: usize, cx: &mut Cx<'_>) {
    let Some(&chosen) = Language::ALL.get(index) else {
        return;
    };
    cx.layout.prefs.language = Some(chosen.code().to_owned());
    cx.keep("language", chosen.code());
    show_language(chosen);
    for shown in [Shown::Clock, Shown::Rows, Shown::Roster] {
        cx.request(Request::Changed(shown));
    }
    cx.touch();
}

/// Translate Messages changed, and kept.
pub(super) fn translation(change: Translation, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match change {
        Translation::Service(index) => {
            let chosen = (index > 0 && index <= SERVICES.len()).then_some(index);
            prefs.translator = chosen;
            cx.keep("translator", chosen);
        }
        Translation::Url(url) => {
            prefs.libretranslate_url = Some(url.clone());
            cx.keep("libretranslate_url", url);
        }
        Translation::Key(key) => {
            let (field, name) = match prefs.translator {
                Some(1) => (&mut prefs.libretranslate_key, "libretranslate_key"),
                Some(2) => (&mut prefs.deepl_key, "deepl_key"),
                Some(3) => (&mut prefs.google_translate_key, "google_translate_key"),
                _ => return,
            };
            *field = Some(key.clone());
            cx.keep(name, key);
        }
        Translation::To(index) => {
            let code = index
                .checked_sub(1)
                .and_then(|index| LANGUAGES.get(index))
                .map(|(code, _)| (*code).to_owned());
            prefs.translate_to.clone_from(&code);
            cx.keep("translate_to", code);
        }
        Translation::Sent(on) => {
            prefs.translate_sent = on;
            cx.keep("translate_sent", on);
        }
        Translation::SentTo(index) => {
            let Some((code, _)) = LANGUAGES.get(index) else {
                return;
            };
            prefs.translate_sent_to = Some((*code).to_owned());
            cx.keep("translate_sent_to", code);
        }
    }
}

fn translation_pref(change: Translation) -> Message {
    pref(Pref::Translation(change))
}

impl<'a> Page<'a> {
    pub(in crate::settings) fn language_page(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let chosen = language(&self.cx.layout.prefs);
        let names = Language::ALL.map(Language::native);
        let at = Language::ALL
            .iter()
            .position(|language| *language == chosen)
            .unwrap_or(0);
        let mut parts = vec![
            form::title(theme, tr("Language")),
            form::group([
                form::heading(theme, tr("SELECT A LANGUAGE")),
                form::note(
                    theme,
                    tr("Choose the language you want BACKCORD to display."),
                ),
                choices(theme, &names, at, |index| pref(Pref::Language(index))),
            ]),
        ];
        parts.extend(self.translation_groups());
        form::page(parts)
    }

    /// Translate Messages: the service and what it needs, the languages,
    /// and translating before sending.
    fn translation_groups(self) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let open = self.s.open;
        let service = prefs
            .translator
            .filter(|at| *at <= SERVICES.len())
            .unwrap_or(0);
        let mut names = vec![tr("None")];
        names.extend(SERVICES);
        let mut group = vec![
            form::heading(theme, tr("TRANSLATE MESSAGES")),
            form::note(
                theme,
                tr(
                    "Translate, in a message's menu, sends the message's text to the service you choose here, and Translate before sending sends what you write. Nothing is sent anywhere until you choose a service; its own terms and privacy policy apply.",
                ),
            ),
            choices(theme, &names, service, |index| {
                translation_pref(Translation::Service(index))
            }),
        ];
        let written = |field: &'a Option<String>| field.as_deref().unwrap_or_default();
        let key = match service {
            1 => written(&prefs.libretranslate_key),
            2 => written(&prefs.deepl_key),
            3 => written(&prefs.google_translate_key),
            _ => "",
        };
        if service == 1 {
            let url = written(&prefs.libretranslate_url);
            group.push(form::heading(theme, tr("SERVER ADDRESS")));
            group.push(
                form::field(
                    theme,
                    TRANSLATE_URL_FIELD,
                    "https://libretranslate.com",
                    url,
                )
                .on_input(|url| translation_pref(Translation::Url(url)))
                .into(),
            );
            let address_ok = Service::LibreTranslate {
                url: url.to_owned(),
                key: String::new(),
            }
            .request("", "en")
            .is_ok();
            if url.trim().is_empty() {
                group.push(form::note(
                    theme,
                    tr("Your own LibreTranslate server, or a public one."),
                ));
            } else if !address_ok {
                group.push(
                    form::error(
                        theme,
                        tr("LibreTranslate's address must start with http:// or https://."),
                    )
                    .into(),
                );
            }
        }
        if service > 0 {
            group.push(form::heading(theme, tr("API KEY")));
            group.push(
                form::field(
                    theme,
                    TRANSLATE_KEY_FIELD,
                    if service == 1 {
                        tr("Only if the server asks for one")
                    } else {
                        ""
                    },
                    key,
                )
                .secure(true)
                .on_input(|key| translation_pref(Translation::Key(key)))
                .into(),
            );
            group.push(form::note(
                theme,
                match service {
                    1 => tr("The key goes only to this server."),
                    2 => tr("Your DeepL API key, from your DeepL account. A DeepL API Free key ends in :fx."),
                    _ => tr("A Google Cloud API key with the Cloud Translation API turned on."),
                },
            ));
            if service > 1 && key.trim().is_empty() {
                group.push(form::error(theme, tr("Write your API key to translate.")).into());
            }
        }
        let mut parts = vec![form::group(group)];
        if crate::translate::service(prefs).is_none() {
            return parts;
        }
        let mut languages = vec![tr("Same as BACKCORD").to_owned()];
        languages.extend(LANGUAGES.iter().map(|(_, name)| (*name).to_owned()));
        let to = prefs
            .translate_to
            .as_deref()
            .and_then(|code| LANGUAGES.iter().position(|(known, _)| *known == code))
            .map_or(0, |at| at + 1);
        parts.push(form::group([
            form::heading(theme, tr("TRANSLATE INTO")),
            form::dropdown(
                languages,
                Some(to),
                open == Some(Drop::TranslateTo),
                Message::Settings(Event::Drop(Drop::TranslateTo)),
                |index| translation_pref(Translation::To(index)),
            )
            .view(self.cx.look),
        ]));
        let sent = prefs.translate_sent;
        parts.push(
            switch(
                tr("Translate before sending"),
                sent,
                Some(translation_pref(Translation::Sent(!sent))),
            )
            .description(tr("Enter shows what you wrote translated over the composer, to check; Enter again sends the translation."))
            .view(self.cx.look),
        );
        if sent {
            let sent_to = crate::translate::sent_target(prefs);
            let at = LANGUAGES
                .iter()
                .position(|(code, _)| *code == sent_to)
                .unwrap_or(0);
            parts.push(form::group([
                form::heading(theme, tr("TRANSLATE WHAT I WRITE INTO")),
                form::dropdown(
                    LANGUAGES
                        .iter()
                        .map(|(_, name)| (*name).to_owned())
                        .collect(),
                    Some(at),
                    open == Some(Drop::TranslateSentTo),
                    Message::Settings(Event::Drop(Drop::TranslateSentTo)),
                    |index| translation_pref(Translation::SentTo(index)),
                )
                .view(self.cx.look),
            ]));
        }
        parts
    }
}
