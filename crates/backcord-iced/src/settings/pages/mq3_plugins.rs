//! Six plug-ins other clients have, in Plugins: Reply with Quote, Text to
//! Speech File, GIF Frame Viewer, Mermaid Diagrams, Game Mentions and
//! Saved Groups (`mq3.rs` and the `mq3_*.rs` beside it do their work). Each
//! is off unless turned on. Their switches and settings are kept in
//! `layout.json` as `mq3_on` and `mq3_text`, by key.

use backcord_iced_kit::i18n::tr;
use iced::Element;

use super::extras::{Card, Extra, PluginGroup};
use super::{Pref, pref};
use crate::settings::Page;
use crate::{
    app::Message,
    ctx::Cx,
    form::{self, switch},
    layout::Prefs,
};

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mq3 {
    ReplyQuote,
    SpeechFile,
    GifFrames,
    Mermaid,
    GameMentions,
    SavedGroups,
}

impl Mq3 {
    pub const ALL: [Mq3; 6] = [
        Mq3::ReplyQuote,
        Mq3::SpeechFile,
        Mq3::GifFrames,
        Mq3::Mermaid,
        Mq3::GameMentions,
        Mq3::SavedGroups,
    ];

    /// Its key in `mq3_on`.
    pub fn key(self) -> &'static str {
        match self {
            Mq3::ReplyQuote => "reply_quote",
            Mq3::SpeechFile => "speech_file",
            Mq3::GifFrames => "gif_frames",
            Mq3::Mermaid => "mermaid",
            Mq3::GameMentions => "game_mentions",
            Mq3::SavedGroups => "saved_groups",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Mq3::ReplyQuote => "Reply with Quote",
            Mq3::SpeechFile => "Text to Speech File",
            Mq3::GifFrames => "GIF Frame Viewer",
            Mq3::Mermaid => "Mermaid Diagrams",
            Mq3::GameMentions => "Game Mentions",
            Mq3::SavedGroups => "Saved Groups",
        }
    }

    /// What it does.
    pub fn about(self) -> &'static str {
        match self {
            Mq3::ReplyQuote => {
                "Select part of a message, then Reply with Quote in its menu: your reply starts with just that piece, quoted."
            }
            Mq3::SpeechFile => {
                "Write /wav and some text and press Enter: a voice of this PC says it into a .wav file, which waits in the composer to be sent."
            }
            Mq3::GifFrames => {
                "View Frame by Frame in a GIF's menu: step through it one frame at a time and save any frame as a picture."
            }
            Mq3::Mermaid => {
                "Draws mermaid code blocks (flowcharts, sequences, charts) as diagrams under the message. The code goes to mermaid.ink, or the server you set, to be drawn, with nothing of your account."
            }
            Mq3::GameMentions => {
                "A game's mention shows as a chip with the game's name, and a click opens the game's profile: what it is, who made it, its pages. Mention a Game, in the composer's + menu, searches Discord's games and writes one."
            }
            Mq3::SavedGroups => {
                "Keeps a read-only copy of a group DM you're removed from, or leave: its name and the messages BACKCORD had loaded of it, to read from this card's settings."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            Mq3::ReplyQuote | Mq3::SpeechFile => PluginGroup::Writing,
            Mq3::GifFrames => PluginGroup::Media,
            Mq3::SavedGroups => PluginGroup::People,
            Mq3::Mermaid | Mq3::GameMentions => PluginGroup::Reading,
        }
    }

    /// Whether its gear opens settings.
    fn has_settings(self) -> bool {
        matches!(self, Mq3::SpeechFile | Mq3::Mermaid | Mq3::SavedGroups)
    }
}

/// Whether `plugin` is on.
pub fn is_on(prefs: &Prefs, plugin: Mq3) -> bool {
    prefs.mq3_on.get(plugin.key()).copied().unwrap_or(false)
}

/// A setting as written.
pub fn text_of<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs.mq3_text.get(key).map_or("", String::as_str)
}

/// Text to Speech File's voice, by its name; Mermaid Diagrams' server and
/// "light" for diagrams on white.
pub const SPEECH_VOICE: &str = "speech_voice";
pub const MERMAID_SERVER: &str = "mermaid_server";
pub const MERMAID_LOOK: &str = "mermaid_look";

/// A setting changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(Mq3, bool),
    Text(&'static str, String),
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::On(plugin, on) => {
            prefs.mq3_on.insert(plugin.key().to_owned(), on);
            cx.keep("mq3_on", &cx.layout.prefs.mq3_on);
        }
        Setting::Text(key, written) => {
            prefs.mq3_text.insert(key.to_owned(), written);
            cx.keep("mq3_text", &cx.layout.prefs.mq3_text);
        }
    }
}

/// A field of a dialog: its key in `mq3_text`, what it shows empty.
fn field<'a>(
    theme: &crate::theme::Theme,
    prefs: &'a Prefs,
    key: &'static str,
    example: &'a str,
) -> iced::widget::TextInput<'a, Message> {
    form::field(theme, key, example, text_of(prefs, key))
        .on_input(move |typed| pref(Pref::Mq3(Setting::Text(key, typed))))
}

impl<'a> Page<'a> {
    /// Their cards.
    pub(super) fn mq3_cards(self) -> Vec<Option<Card<'a>>> {
        let prefs = &self.cx.layout.prefs;
        Mq3::ALL
            .iter()
            .map(|plugin| {
                let on = is_on(prefs, *plugin);
                self.plugin(
                    tr(plugin.name()),
                    tr(plugin.about()),
                    on,
                    Pref::Mq3(Setting::On(*plugin, !on)),
                    plugin.has_settings().then_some(Extra::Mq3(*plugin)),
                )
            })
            .collect()
    }

    /// One's settings, as its dialog shows them.
    pub(super) fn mq3_extra(
        self,
        plugin: Mq3,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let mut options: Vec<Element<'a, Message>> = Vec::new();
        if !is_on(prefs, plugin) {
            options.push(form::note(theme, tr("Turn it on to use this.")));
        }
        match plugin {
            Mq3::SpeechFile => {
                options.push(form::heading(theme, tr("VOICE")));
                options.push(
                    field(
                        theme,
                        prefs,
                        SPEECH_VOICE,
                        tr("The voice's name (empty: this PC's usual one)"),
                    )
                    .into(),
                );
                options.push(form::note(
                    theme,
                    tr("On Windows, one of the voices Windows has installed, such as Microsoft Elsa Desktop or Roberto. Elsewhere, one of espeak-ng's, such as it or en-us; espeak-ng must be installed."),
                ));
            }
            Mq3::Mermaid => {
                options.push(form::heading(theme, tr("SERVER")));
                options.push(
                    field(
                        theme,
                        prefs,
                        MERMAID_SERVER,
                        crate::mq3_mermaid::MERMAID_INK,
                    )
                    .into(),
                );
                options.push(form::note(
                    theme,
                    tr("Any https server that draws as mermaid.ink does, such as one of your own. Each diagram's code is part of the address asked for."),
                ));
                let light = text_of(prefs, MERMAID_LOOK) == "light";
                options.push(
                    switch(
                        tr("Light diagrams"),
                        light,
                        Some(pref(Pref::Mq3(Setting::Text(
                            MERMAID_LOOK,
                            if light { String::new() } else { "light".into() },
                        )))),
                    )
                    .view(self.cx.look),
                );
            }
            Mq3::SavedGroups => options.extend(crate::mq3_groups::settings(self.cx)),
            Mq3::ReplyQuote | Mq3::GifFrames | Mq3::GameMentions => {}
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
        let mut keys: Vec<&str> = Mq3::ALL.iter().map(|plugin| plugin.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), Mq3::ALL.len());
        for plugin in Mq3::ALL {
            assert!(!is_on(&prefs, plugin), "{plugin:?} starts off");
            prefs.mq3_on.insert(plugin.key().to_owned(), true);
            assert!(is_on(&prefs, plugin));
        }
    }
}
