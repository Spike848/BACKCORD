//! The small plug-ins of the missing-features list, part 3: No Minimum Window Size, Date Viewer, Zoom per Account, Chat Bubbles, Server Labels, Confetti, Colour Labels, Muted Badges, GIF Roulette, Audio Scope.
//! Each is off unless turned on. Kept in `layout.json` as `mp3_on` and
//! `mp3_text`, by key; what they do is the window's (`crate::view_extras` and the
//! other `view_extras_*` modules).

use backcord_iced_kit::i18n::tr;
use iced::Element;

use super::batches::{Backed, BatchPlugin, Rule::Safe};
use super::extras::PluginGroup;
use super::{Pref, pref};
use crate::settings::{Page, Section};
use crate::{app::Message, ctx::Cx, form, layout::Prefs};

/// One of these plug-ins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewExtras {
    SmallWindow,
    DateViewer,
    AccountZoom,
    ChatBubbles,
    ServerLabels,
    Confetti,
    ColorLabels,
    MutedBadges,
    GifRoulette,
    AudioScope,
}

/// Date Viewer's options, switches kept in `mp3_text`.
pub const DATE_SECONDS: &str = "date_seconds";
/// Confetti's words, apart by commas.
pub const CONFETTI_WORDS: &str = "confetti_words";
/// Muted Badges' choices, each a switch kept in `mp3_text` as "1" or "0",
/// with its label and whether it's on until chosen.
pub const MUTED_CHOICES: [(&str, &str, bool); 4] = [
    (
        "muted_no_channel_mentions",
        "Hide mention badges of muted channels",
        true,
    ),
    (
        "muted_no_server_mentions",
        "Hide mention badges of muted servers",
        false,
    ),
    (
        "muted_server_unread",
        "Show the unread dot on muted servers",
        false,
    ),
    (
        "muted_server_voice",
        "Show who is in voice on muted servers",
        false,
    ),
];

impl ViewExtras {
    pub const ALL: [ViewExtras; 10] = [
        ViewExtras::SmallWindow,
        ViewExtras::DateViewer,
        ViewExtras::AccountZoom,
        ViewExtras::ChatBubbles,
        ViewExtras::ServerLabels,
        ViewExtras::Confetti,
        ViewExtras::ColorLabels,
        ViewExtras::MutedBadges,
        ViewExtras::GifRoulette,
        ViewExtras::AudioScope,
    ];

    /// Its key in `mp3_on`.
    pub fn key(self) -> &'static str {
        match self {
            ViewExtras::SmallWindow => "small_window",
            ViewExtras::DateViewer => "date_viewer",
            ViewExtras::AccountZoom => "account_zoom",
            ViewExtras::ChatBubbles => "chat_bubbles",
            ViewExtras::ServerLabels => "server_labels",
            ViewExtras::Confetti => "confetti",
            ViewExtras::ColorLabels => "color_labels",
            ViewExtras::MutedBadges => "muted_badges",
            ViewExtras::GifRoulette => "gif_roulette",
            ViewExtras::AudioScope => "audio_scope",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ViewExtras::SmallWindow => "No Minimum Window Size",
            ViewExtras::DateViewer => "Date Viewer",
            ViewExtras::AccountZoom => "Zoom per Account",
            ViewExtras::ChatBubbles => "Chat Bubbles",
            ViewExtras::ServerLabels => "Server Labels",
            ViewExtras::Confetti => "Confetti",
            ViewExtras::ColorLabels => "Colour Labels",
            ViewExtras::MutedBadges => "Muted Badges",
            ViewExtras::GifRoulette => "GIF Roulette",
            ViewExtras::AudioScope => "Audio Scope",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            ViewExtras::SmallWindow => {
                "The window shrinks below its usual least size of 1000 by 600, down to 320 by 240."
            }
            ViewExtras::DateViewer => {
                "Shows the time, the weekday and the date at the foot of the member list."
            }
            ViewExtras::AccountZoom => {
                "Each account keeps its own zoom: switching accounts brings back the level you last set with it."
            }
            ViewExtras::ChatBubbles => {
                "Draws a rounded bubble behind each message, yours in the accent's colour."
            }
            ViewExtras::ServerLabels => {
                "Shows each server's name beside its icon on the server list, which grows wider for them."
            }
            ViewExtras::Confetti => {
                "A burst of confetti falls over the window when a new message in the open chat says one of the words you choose."
            }
            ViewExtras::ColorLabels => {
                "Gives a server, a channel or a DM a colour of your own from its menu, Colour Label: a dot on a server's icon, the name's colour for a channel or DM. Only you see them."
            }
            ViewExtras::MutedBadges => {
                "Chooses what muted channels and servers still show: their mention badges, a muted server's unread dot and its voice speaker. Its settings say which."
            }
            ViewExtras::GifRoulette => {
                "Write /gifroulette (or /roulette) alone and press Enter: one of your favourite GIFs, picked at random, is sent in its place."
            }
            ViewExtras::AudioScope => {
                "While a voice message or a sound file plays, an oscilloscope of its sound moves over its bar."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            ViewExtras::SmallWindow | ViewExtras::AccountZoom => PluginGroup::Tools,
            ViewExtras::DateViewer => PluginGroup::People,
            ViewExtras::ChatBubbles | ViewExtras::Confetti => PluginGroup::Reading,
            ViewExtras::ServerLabels | ViewExtras::ColorLabels => PluginGroup::Servers,
            ViewExtras::MutedBadges => PluginGroup::Notifications,
            ViewExtras::GifRoulette => PluginGroup::Writing,
            ViewExtras::AudioScope => PluginGroup::Media,
        }
    }
}

impl BatchPlugin for ViewExtras {
    const BACKUP: &'static [Backed] = &[
        ("small_window", Safe, &[]),
        ("date_viewer", Safe, &[("date_seconds", Safe)]),
        ("account_zoom", Safe, &[("zoom:*", Safe)]),
        ("chat_bubbles", Safe, &[]),
        ("server_labels", Safe, &[]),
        ("confetti", Safe, &[("confetti_words", Safe)]),
        ("color_labels", Safe, &[("label:*", Safe)]),
        (
            "muted_badges",
            Safe,
            &[
                ("muted_no_channel_mentions", Safe),
                ("muted_no_server_mentions", Safe),
                ("muted_server_unread", Safe),
                ("muted_server_voice", Safe),
            ],
        ),
        ("gif_roulette", Safe, &[]),
        ("audio_scope", Safe, &[]),
    ];

    fn has_settings(self) -> bool {
        matches!(
            self,
            ViewExtras::DateViewer | ViewExtras::Confetti | ViewExtras::MutedBadges
        )
    }

    fn home(self) -> Option<Section> {
        match self {
            ViewExtras::SmallWindow
            | ViewExtras::AccountZoom
            | ViewExtras::ChatBubbles
            | ViewExtras::ServerLabels => Some(Section::Appearance),
            ViewExtras::MutedBadges => Some(Section::Notifications),
            ViewExtras::DateViewer
            | ViewExtras::Confetti
            | ViewExtras::ColorLabels
            | ViewExtras::GifRoulette
            | ViewExtras::AudioScope => None,
        }
    }
}

/// Whether `plugin` is on.
pub fn is_on(prefs: &Prefs, plugin: ViewExtras) -> bool {
    prefs.mp3_on.get(plugin.key()).copied().unwrap_or(false)
}

/// A setting as written.
pub fn text<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs.mp3_text.get(key).map_or("", String::as_str)
}

/// Whether `key`, one of a plug-in's switches kept in `mp3_text`, is on.
pub fn flag(prefs: &Prefs, key: &str) -> bool {
    !text(prefs, key).is_empty()
}

/// Whether Muted Badges' choice `key` is on: as chosen, else as it starts.
/// Off while the plug-in is.
pub fn muted_choice(prefs: &Prefs, key: &str) -> bool {
    if !is_on(prefs, ViewExtras::MutedBadges) {
        return false;
    }
    match text(prefs, key) {
        "1" => true,
        "0" => false,
        _ => MUTED_CHOICES
            .iter()
            .any(|(choice, _, starts)| *choice == key && *starts),
    }
}

/// One of these plug-ins' settings changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(ViewExtras, bool),
    Text(String, String),
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::On(plugin, on) => {
            prefs.mp3_on.insert(plugin.key().to_owned(), on);
            cx.keep("mp3_on", &cx.layout.prefs.mp3_on);
        }
        Setting::Text(key, text) => {
            if text.is_empty() {
                prefs.mp3_text.remove(&key);
            } else {
                prefs.mp3_text.insert(key, text);
            }
            cx.keep("mp3_text", &cx.layout.prefs.mp3_text);
        }
    }
    // The window follows on its next sync (`view_extras::sync`).
    *cx.dirty = true;
}

impl<'a> Page<'a> {
    /// One's settings, as its dialog shows them.
    pub(super) fn view_extras_extra(
        self,
        plugin: ViewExtras,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let set_text =
            |key: &str, text: String| pref(Pref::ViewExtras(Setting::Text(key.to_owned(), text)));
        let switch_row = |key: &'static str, label: &'static str| -> Element<'a, Message> {
            let chosen = flag(prefs, key);
            let next = if chosen {
                String::new()
            } else {
                "1".to_owned()
            };
            crate::form::switch(tr(label), chosen, Some(set_text(key, next))).view(self.cx.look)
        };
        let mut options = Vec::new();
        match plugin {
            ViewExtras::DateViewer => {
                options.push(switch_row(DATE_SECONDS, "Show seconds"));
                options.push(form::note(
                    theme,
                    tr("The clock follows 12-hour or 24-hour time as Settings → Messages has it."),
                ));
            }
            ViewExtras::Confetti => {
                options.push(form::heading(theme, tr("WORDS")));
                options.push(
                    form::field(
                        theme,
                        CONFETTI_WORDS,
                        crate::confetti::WORDS,
                        text(prefs, CONFETTI_WORDS),
                    )
                    .on_input(move |typed| set_text(CONFETTI_WORDS, typed))
                    .into(),
                );
                options.push(form::note(
                    theme,
                    tr("Words or emoji apart by commas; a word counts as a whole word, in capitals or not. Empty, the ones shown. Your own messages count too."),
                ));
            }
            ViewExtras::MutedBadges => {
                options.push(form::heading(theme, tr("MUTED CHANNELS AND SERVERS")));
                for (key, label, _) in MUTED_CHOICES {
                    let chosen = muted_choice(prefs, key);
                    let next = if chosen { "0" } else { "1" };
                    options.push(
                        crate::form::switch(
                            tr(label),
                            chosen,
                            Some(set_text(key, next.to_owned())),
                        )
                        .view(self.cx.look),
                    );
                }
                options.push(form::note(
                    theme,
                    tr("They change the server list and the channel list. To count unread messages on muted servers, see Unread Count Badge."),
                ));
            }
            ViewExtras::SmallWindow
            | ViewExtras::AccountZoom
            | ViewExtras::ChatBubbles
            | ViewExtras::ServerLabels
            | ViewExtras::ColorLabels
            | ViewExtras::GifRoulette
            | ViewExtras::AudioScope => {}
        }
        (tr(plugin.name()), tr(plugin.about()), options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_view_extras_plugin_starts_off_with_its_own_key() {
        let prefs = Prefs::default();
        for plugin in ViewExtras::ALL {
            assert!(!is_on(&prefs, plugin), "{plugin:?}");
        }
        let mut keys: Vec<&str> = ViewExtras::ALL.iter().map(|plugin| plugin.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), ViewExtras::ALL.len());
    }

    #[test]
    fn muted_badges_choices_start_as_listed_and_only_while_on() {
        let mut prefs = Prefs::default();
        assert!(!muted_choice(&prefs, "muted_no_channel_mentions"));
        prefs
            .mp3_on
            .insert(ViewExtras::MutedBadges.key().into(), true);
        assert!(muted_choice(&prefs, "muted_no_channel_mentions"));
        assert!(!muted_choice(&prefs, "muted_server_unread"));
        prefs
            .mp3_text
            .insert("muted_no_channel_mentions".into(), "0".into());
        prefs
            .mp3_text
            .insert("muted_server_unread".into(), "1".into());
        assert!(!muted_choice(&prefs, "muted_no_channel_mentions"));
        assert!(muted_choice(&prefs, "muted_server_unread"));
    }
}
