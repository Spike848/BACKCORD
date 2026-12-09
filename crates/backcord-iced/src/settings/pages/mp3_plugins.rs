//! The small plug-ins of the missing-features list, part 3: No Minimum Window Size, Date Viewer, Zoom per Account, Chat Bubbles, Server Labels, Confetti, Colour Labels, Muted Badges, GIF Roulette, Audio Scope.
//! Each is off unless turned on. Kept in `layout.json` as `mp3_on` and
//! `mp3_text`, by key; what they do is the window's (`crate::mp3` and the
//! other `mp3_*` modules).

use backcord_iced_kit::i18n::tr;
use iced::Element;

use super::extras::{Card, Extra, PluginGroup};
use super::{Pref, pref};
use crate::settings::Page;
use crate::{app::Message, ctx::Cx, form, layout::Prefs};

/// One of these plug-ins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mp3 {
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

impl Mp3 {
    pub const ALL: [Mp3; 10] = [
        Mp3::SmallWindow,
        Mp3::DateViewer,
        Mp3::AccountZoom,
        Mp3::ChatBubbles,
        Mp3::ServerLabels,
        Mp3::Confetti,
        Mp3::ColorLabels,
        Mp3::MutedBadges,
        Mp3::GifRoulette,
        Mp3::AudioScope,
    ];

    /// Its key in `mp3_on`.
    pub fn key(self) -> &'static str {
        match self {
            Mp3::SmallWindow => "small_window",
            Mp3::DateViewer => "date_viewer",
            Mp3::AccountZoom => "account_zoom",
            Mp3::ChatBubbles => "chat_bubbles",
            Mp3::ServerLabels => "server_labels",
            Mp3::Confetti => "confetti",
            Mp3::ColorLabels => "color_labels",
            Mp3::MutedBadges => "muted_badges",
            Mp3::GifRoulette => "gif_roulette",
            Mp3::AudioScope => "audio_scope",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Mp3::SmallWindow => "No Minimum Window Size",
            Mp3::DateViewer => "Date Viewer",
            Mp3::AccountZoom => "Zoom per Account",
            Mp3::ChatBubbles => "Chat Bubbles",
            Mp3::ServerLabels => "Server Labels",
            Mp3::Confetti => "Confetti",
            Mp3::ColorLabels => "Colour Labels",
            Mp3::MutedBadges => "Muted Badges",
            Mp3::GifRoulette => "GIF Roulette",
            Mp3::AudioScope => "Audio Scope",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Mp3::SmallWindow => {
                "The window shrinks below its usual least size of 1000 by 600, down to 320 by 240."
            }
            Mp3::DateViewer => {
                "Shows the time, the weekday and the date at the foot of the member list."
            }
            Mp3::AccountZoom => {
                "Each account keeps its own zoom: switching accounts brings back the level you last set with it."
            }
            Mp3::ChatBubbles => {
                "Draws a rounded bubble behind each message, yours in the accent's colour."
            }
            Mp3::ServerLabels => {
                "Shows each server's name beside its icon on the server list, which grows wider for them."
            }
            Mp3::Confetti => {
                "A burst of confetti falls over the window when a new message in the open chat says one of the words you choose."
            }
            Mp3::ColorLabels => {
                "Gives a server, a channel or a DM a colour of your own from its menu, Colour Label: a dot on a server's icon, the name's colour for a channel or DM. Only you see them."
            }
            Mp3::MutedBadges => {
                "Chooses what muted channels and servers still show: their mention badges, a muted server's unread dot and its voice speaker. Its settings say which."
            }
            Mp3::GifRoulette => {
                "Write /gifroulette (or /roulette) alone and press Enter: one of your favourite GIFs, picked at random, is sent in its place."
            }
            Mp3::AudioScope => {
                "While a voice message or a sound file plays, an oscilloscope of its sound moves over its bar."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            Mp3::SmallWindow | Mp3::AccountZoom => PluginGroup::Tools,
            Mp3::DateViewer => PluginGroup::People,
            Mp3::ChatBubbles | Mp3::Confetti => PluginGroup::Reading,
            Mp3::ServerLabels | Mp3::ColorLabels => PluginGroup::Servers,
            Mp3::MutedBadges => PluginGroup::Notifications,
            Mp3::GifRoulette => PluginGroup::Writing,
            Mp3::AudioScope => PluginGroup::Media,
        }
    }

    /// Whether its card has a gear.
    fn has_settings(self) -> bool {
        matches!(self, Mp3::DateViewer | Mp3::Confetti | Mp3::MutedBadges)
    }
}

/// Whether `plugin` is on.
pub fn is_on(prefs: &Prefs, plugin: Mp3) -> bool {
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
    if !is_on(prefs, Mp3::MutedBadges) {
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
    On(Mp3, bool),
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
    // The window follows on its next sync (`mp3::sync`).
    *cx.dirty = true;
}

impl<'a> Page<'a> {
    /// Their cards.
    pub(super) fn mp3_cards(self) -> Vec<Option<Card<'a>>> {
        let prefs = &self.cx.layout.prefs;
        Mp3::ALL
            .iter()
            .map(|plugin| {
                let on = is_on(prefs, *plugin);
                self.plugin(
                    tr(plugin.name()),
                    tr(plugin.about()),
                    on,
                    Pref::Mp3(Setting::On(*plugin, !on)),
                    plugin.has_settings().then_some(Extra::Mp3(*plugin)),
                )
            })
            .collect()
    }

    /// One's settings, as its dialog shows them.
    pub(super) fn mp3_extra(
        self,
        plugin: Mp3,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let set_text =
            |key: &str, text: String| pref(Pref::Mp3(Setting::Text(key.to_owned(), text)));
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
            Mp3::DateViewer => {
                options.push(switch_row(DATE_SECONDS, "Show seconds"));
                options.push(form::note(
                    theme,
                    tr("The clock follows 12-hour or 24-hour time as Settings → Messages has it."),
                ));
            }
            Mp3::Confetti => {
                options.push(form::heading(theme, tr("WORDS")));
                options.push(
                    form::field(
                        theme,
                        CONFETTI_WORDS,
                        crate::mp3_confetti::WORDS,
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
            Mp3::MutedBadges => {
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
            Mp3::SmallWindow
            | Mp3::AccountZoom
            | Mp3::ChatBubbles
            | Mp3::ServerLabels
            | Mp3::ColorLabels
            | Mp3::GifRoulette
            | Mp3::AudioScope => {}
        }
        (tr(plugin.name()), tr(plugin.about()), options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mp3_plugin_starts_off_with_its_own_key() {
        let prefs = Prefs::default();
        for plugin in Mp3::ALL {
            assert!(!is_on(&prefs, plugin), "{plugin:?}");
        }
        let mut keys: Vec<&str> = Mp3::ALL.iter().map(|plugin| plugin.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), Mp3::ALL.len());
    }

    #[test]
    fn muted_badges_choices_start_as_listed_and_only_while_on() {
        let mut prefs = Prefs::default();
        assert!(!muted_choice(&prefs, "muted_no_channel_mentions"));
        prefs.mp3_on.insert(Mp3::MutedBadges.key().into(), true);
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
