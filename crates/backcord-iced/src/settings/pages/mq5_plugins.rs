//! Tools other clients have, in Plugins (mq5.rs and the mq5_*.rs files
//! do their work). Each is off unless turned on. Their switches and
//! settings are kept in layout.json as mq5_on and mq5_text, by key; what's
//! only for the moment (a key starting with ~) isn't kept.

use backcord_iced_kit::i18n::tr;
use iced::Element;

use super::extras::{Card, Extra, PluginGroup};
use super::{Pref, pref};
use crate::settings::Page;
use crate::{app::Message, ctx::Cx, form, layout::Prefs};

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mq5 {
    RegexTester,
}

impl Mq5 {
    pub const ALL: [Mq5; 1] = [Mq5::RegexTester];

    /// Its key in mq5_on.
    pub fn key(self) -> &'static str {
        match self {
            Mq5::RegexTester => "regex_tester",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Mq5::RegexTester => "Regex Tester",
        }
    }

    /// What it does.
    pub fn about(self) -> &'static str {
        match self {
            Mq5::RegexTester => {
                "Under a code block marked regex, a field to try its pattern on a text of yours: the matches, their places and their groups show as you type. The pattern runs apart, so a heavy one can't freeze BACKCORD."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            Mq5::RegexTester => PluginGroup::Tools,
        }
    }

    /// Whether its gear opens settings.
    fn has_settings(self) -> bool {
        !matches!(self, Mq5::RegexTester)
    }
}

/// Whether the plug-in is on.
pub fn is_on(prefs: &Prefs, plugin: Mq5) -> bool {
    prefs.mq5_on.get(plugin.key()).copied().unwrap_or(false)
}

/// A setting as written.
pub fn text_of<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs.mq5_text.get(key).map_or("", String::as_str)
}

/// A setting changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(Mq5, bool),
    Text(&'static str, String),
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::On(plugin, on) => {
            prefs.mq5_on.insert(plugin.key().to_owned(), on);
            cx.keep("mq5_on", &cx.layout.prefs.mq5_on);
        }
        Setting::Text(key, written) => {
            prefs.mq5_text.insert(key.to_owned(), written);
            if !key.starts_with('~') {
                let kept: std::collections::BTreeMap<&String, &String> = cx
                    .layout
                    .prefs
                    .mq5_text
                    .iter()
                    .filter(|(key, _)| !key.starts_with('~'))
                    .collect();
                cx.keep("mq5_text", kept);
            }
        }
    }
}

/// A field of a dialog: its key in mq5_text, what it shows empty.
#[allow(dead_code)]
pub(crate) fn field<'a>(
    theme: &crate::theme::Theme,
    prefs: &'a Prefs,
    key: &'static str,
    example: &'a str,
) -> iced::widget::TextInput<'a, Message> {
    form::field(theme, key, example, text_of(prefs, key))
        .on_input(move |typed| pref(Pref::Mq5(Setting::Text(key, typed))))
}

impl<'a> Page<'a> {
    /// Their cards.
    pub(super) fn mq5_cards(self) -> Vec<Option<Card<'a>>> {
        let prefs = &self.cx.layout.prefs;
        Mq5::ALL
            .iter()
            .map(|plugin| {
                let on = is_on(prefs, *plugin);
                self.plugin(
                    tr(plugin.name()),
                    tr(plugin.about()),
                    on,
                    Pref::Mq5(Setting::On(*plugin, !on)),
                    plugin.has_settings().then_some(Extra::Mq5(*plugin)),
                )
            })
            .collect()
    }

    /// One's settings, as its dialog shows them.
    pub(super) fn mq5_extra(
        self,
        plugin: Mq5,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let on = is_on(prefs, plugin);
        let mut options: Vec<Element<'a, Message>> = Vec::new();
        if !on {
            options.push(form::note(theme, tr("Turn it on to use this.")));
        }
        match plugin {
            Mq5::RegexTester => {}
        }
        (tr(plugin.name()), tr(plugin.about()), options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_one_starts_off_with_a_key_of_its_own() {
        let mut prefs = Prefs::default();
        let mut keys: Vec<&str> = Mq5::ALL.iter().map(|plugin| plugin.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), Mq5::ALL.len());
        for plugin in Mq5::ALL {
            assert!(!is_on(&prefs, plugin), "{plugin:?} starts off");
            prefs.mq5_on.insert(plugin.key().to_owned(), true);
            assert!(is_on(&prefs, plugin));
        }
    }
}
