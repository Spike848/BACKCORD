//! Language: the language the interface shows, as Discord's Language
//! page chooses it. Until one is chosen it's the system's.

use backcord_iced_kit::i18n::{self, Language, tr};
use iced::Element;

use super::{Pref, pref};
use crate::settings::Page;
use crate::{
    app::Message,
    controls::choices,
    ctx::{Cx, Pref as Shown, Request},
    form,
    layout::Prefs,
};

/// The language Language chose, or the system's.
pub fn language(prefs: &Prefs) -> Language {
    prefs
        .language
        .as_deref()
        .map_or_else(Language::of_system, Language::of_code)
}

/// Shows the interface in the language at `index` of `Language::ALL`, at
/// once: the lists, the rows and the times are made again in it.
pub(super) fn choose(index: usize, cx: &mut Cx<'_>) {
    let Some(&chosen) = Language::ALL.get(index) else {
        return;
    };
    cx.layout.prefs.language = Some(chosen.code().to_owned());
    cx.keep("language", chosen.code());
    i18n::set_language(chosen);
    for shown in [Shown::Clock, Shown::Rows, Shown::Roster] {
        cx.request(Request::Changed(shown));
    }
    cx.touch();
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
        form::page([
            form::title(theme, tr("Language")),
            form::group([
                form::heading(theme, tr("SELECT A LANGUAGE")),
                form::note(
                    theme,
                    tr("Choose the language you want BACKCORD to display."),
                ),
                choices(theme, &names, at, |index| pref(Pref::Language(index))),
            ]),
        ])
    }
}
