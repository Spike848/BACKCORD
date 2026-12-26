//! What Settings makes of the list of plug-in batches (`plugin_batches.rs`):
//! their cards, dialogs and sections, what their switches do, and what a
//! chat window leaves off.

use std::ops::RangeBounds;

use backcord_iced_kit::i18n::tr;
use iced::Element;

use super::Pref;
use super::extras::{Card, Extra, PluginGroup};
pub use crate::settings::backup::rules::{Plugin as Backed, Rule};
use crate::settings::{Page, Section};
use crate::{app::Message, ctx::Cx, layout::Prefs};

/// What a batch's page says of each of its plug-ins, beside its name, what
/// it does and its section of Plugins.
pub trait BatchPlugin: Copy {
    /// What Settings Backup may take from a file: each plug-in's switch and
    /// settings by key. One left out is never taken, and a test fails.
    const BACKUP: &'static [Backed];

    /// Whether its card has a gear, which opens its dialog.
    fn has_settings(self) -> bool {
        true
    }

    /// The page its card shows on instead of Plugins, whose search still
    /// finds it (one of `plugin_homes::PAGES`); none stays in Plugins.
    fn home(self) -> Option<Section> {
        None
    }

    /// Whether it's the main window's alone: off in a chat window.
    fn main_window_only(self) -> bool {
        false
    }
}

/// A batch as the tests walk it.
#[cfg(test)]
pub struct Listed {
    pub page: &'static str,
    /// Its page's source.
    pub source: &'static str,
    pub on: &'static str,
    pub text: &'static str,
    pub plugins: Vec<ListedPlugin>,
}

#[cfg(test)]
pub struct ListedPlugin {
    pub key: &'static str,
    pub name: &'static str,
    /// Its page reads its switch from the map the list says.
    pub kept: bool,
    pub flip: Pref,
}

macro_rules! batches {
    ([$($batch:ident $page:ident [$($work:ident)?] $dialog:ident $on:ident $text:ident,)*]) => {
        /// The batches, in the order their cards show.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
        pub enum Batch {
            $($batch,)*
        }

        /// Does what a batch's switch or setting changed asks.
        pub(super) fn set(pref: Pref, cx: &mut Cx<'_>) {
            match pref {
                $(Pref::$batch(setting) => super::$page::set(setting, cx),)*
                _ => unreachable!("only a batch's preferences come here"),
            }
        }

        /// The section of the batches' card whose switch is `flip`.
        pub(super) fn group(flip: &Pref) -> Option<PluginGroup> {
            match flip {
                $(Pref::$batch(super::$page::Setting::On(plugin, _)) => Some(plugin.group()),)*
                _ => None,
            }
        }

        /// The page of the batches' card whose switch is `flip`, if not Plugins.
        pub(super) fn home(flip: &Pref) -> Option<Section> {
            match flip {
                $(Pref::$batch(super::$page::Setting::On(plugin, _)) => plugin.home(),)*
                _ => None,
            }
        }

        /// The name, in English for `i18n::tr`, of the plug-in whose key is
        /// `key` in the batch that keeps its switches or settings in `map`.
        pub fn name(map: &str, key: &str) -> Option<&'static str> {
            $(if map == stringify!($on) || map == stringify!($text) {
                return super::$page::$batch::ALL
                    .into_iter()
                    .find(|plugin| plugin.key() == key)
                    .map(|plugin| plugin.name());
            })*
            None
        }

        /// Takes the plug-ins that are the main window's alone out of a chat
        /// window's preferences.
        pub fn leave_to_main_window(prefs: &mut Prefs) {
            $(for plugin in super::$page::$batch::ALL {
                if plugin.main_window_only() {
                    prefs.$on.remove(plugin.key());
                }
            })*
        }

        impl<'a> Page<'a> {
            /// The cards of the batches in `batches`.
            pub(super) fn batch_cards(
                self,
                batches: impl RangeBounds<Batch>,
            ) -> Vec<Option<Card<'a>>> {
                let prefs = &self.cx.layout.prefs;
                let mut cards = Vec::new();
                $(if batches.contains(&Batch::$batch) {
                    for plugin in super::$page::$batch::ALL {
                        let on = super::$page::is_on(prefs, plugin);
                        cards.push(self.plugin(
                            tr(plugin.name()),
                            tr(plugin.about()),
                            on,
                            Pref::$batch(super::$page::Setting::On(plugin, !on)),
                            plugin.has_settings().then_some(Extra::$batch(plugin)),
                        ));
                    }
                })*
                cards
            }

            /// A batch's plug-in's settings, as its dialog shows them.
            pub(super) fn batch_extra(
                self,
                extra: Extra,
            ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
                match extra {
                    $(Extra::$batch(plugin) => self.$dialog(plugin),)*
                    _ => unreachable!("only a batch's dialogs come here"),
                }
            }
        }

        /// The batches, for the tests.
        #[cfg(test)]
        pub fn listed() -> Vec<Listed> {
            vec![$(Listed {
                page: stringify!($page),
                source: include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/src/settings/pages/",
                    stringify!($page),
                    ".rs"
                )),
                on: stringify!($on),
                text: stringify!($text),
                plugins: super::$page::$batch::ALL
                    .into_iter()
                    .map(|plugin| {
                        let reads = |on: bool| {
                            let mut prefs = Prefs::default();
                            prefs.$on.insert(plugin.key().to_owned(), on);
                            super::$page::is_on(&prefs, plugin) == on
                        };
                        ListedPlugin {
                            key: plugin.key(),
                            name: plugin.name(),
                            kept: reads(true) && reads(false),
                            flip: Pref::$batch(super::$page::Setting::On(plugin, true)),
                        }
                    })
                    .collect(),
            },)*]
        }
    };
}
plugin_batches!(batches);
