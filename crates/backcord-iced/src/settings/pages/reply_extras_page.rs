//! Six plug-ins other clients have, in Plugins: Reply with Quote, Text to
//! Speech File, GIF Frame Viewer, Mermaid Diagrams, Game Mentions and
//! Saved Groups (`reply_extras.rs` and the `reply_extras_*.rs` beside it do their work). Each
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
pub enum ReplyExtras {
    ReplyQuote,
    SpeechFile,
    GifFrames,
    Mermaid,
    GameMentions,
    SavedGroups,
}

impl ReplyExtras {
    pub const ALL: [ReplyExtras; 6] = [
        ReplyExtras::ReplyQuote,
        ReplyExtras::SpeechFile,
        ReplyExtras::GifFrames,
        ReplyExtras::Mermaid,
        ReplyExtras::GameMentions,
        ReplyExtras::SavedGroups,
    ];

    /// Its key in `mq3_on`.
    pub fn key(self) -> &'static str {
        match self {
            ReplyExtras::ReplyQuote => "reply_quote",
            ReplyExtras::SpeechFile => "speech_file",
            ReplyExtras::GifFrames => "gif_frames",
            ReplyExtras::Mermaid => "mermaid",
            ReplyExtras::GameMentions => "game_mentions",
            ReplyExtras::SavedGroups => "saved_groups",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ReplyExtras::ReplyQuote => "Reply with Quote",
            ReplyExtras::SpeechFile => "Text to Speech File",
            ReplyExtras::GifFrames => "GIF Frame Viewer",
            ReplyExtras::Mermaid => "Mermaid Diagrams",
            ReplyExtras::GameMentions => "Game Mentions",
            ReplyExtras::SavedGroups => "Saved Groups",
        }
    }

    /// What it does.
    pub fn about(self) -> &'static str {
        match self {
            ReplyExtras::ReplyQuote => {
                "Select part of a message, then Reply with Quote in its menu: your reply starts with just that piece, quoted."
            }
            ReplyExtras::SpeechFile => {
                "Write /wav and some text and press Enter: a voice of this PC says it into a .wav file, which waits in the composer to be sent."
            }
            ReplyExtras::GifFrames => {
                "View Frame by Frame in a GIF's menu: step through it one frame at a time and save any frame as a picture."
            }
            ReplyExtras::Mermaid => {
                "Draws mermaid code blocks (flowcharts, sequences, charts) as diagrams under the message. The code goes to mermaid.ink, or the server you set, to be drawn, with nothing of your account."
            }
            ReplyExtras::GameMentions => {
                "A game's mention shows as a chip with the game's name, and a click opens the game's profile: what it is, who made it, its pages. Mention a Game, in the composer's + menu, searches Discord's games and writes one."
            }
            ReplyExtras::SavedGroups => {
                "Keeps a read-only copy of a group DM you're removed from, or leave: its name and the messages BACKCORD had loaded of it, to read from this card's settings."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            ReplyExtras::ReplyQuote | ReplyExtras::SpeechFile => PluginGroup::Writing,
            ReplyExtras::GifFrames => PluginGroup::Media,
            ReplyExtras::SavedGroups => PluginGroup::People,
            ReplyExtras::Mermaid | ReplyExtras::GameMentions => PluginGroup::Reading,
        }
    }

    /// Whether its gear opens settings.
    fn has_settings(self) -> bool {
        matches!(
            self,
            ReplyExtras::SpeechFile | ReplyExtras::Mermaid | ReplyExtras::SavedGroups
        )
    }
}

/// Whether `plugin` is on.
pub fn is_on(prefs: &Prefs, plugin: ReplyExtras) -> bool {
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
    On(ReplyExtras, bool),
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
        .on_input(move |typed| pref(Pref::ReplyExtras(Setting::Text(key, typed))))
}

impl<'a> Page<'a> {
    /// Their cards.
    pub(super) fn reply_extras_cards(self) -> Vec<Option<Card<'a>>> {
        let prefs = &self.cx.layout.prefs;
        ReplyExtras::ALL
            .iter()
            .map(|plugin| {
                let on = is_on(prefs, *plugin);
                self.plugin(
                    tr(plugin.name()),
                    tr(plugin.about()),
                    on,
                    Pref::ReplyExtras(Setting::On(*plugin, !on)),
                    plugin.has_settings().then_some(Extra::ReplyExtras(*plugin)),
                )
            })
            .collect()
    }

    /// One's settings, as its dialog shows them.
    pub(super) fn reply_extras_extra(
        self,
        plugin: ReplyExtras,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let mut options: Vec<Element<'a, Message>> = Vec::new();
        if !is_on(prefs, plugin) {
            options.push(form::note(theme, tr("Turn it on to use this.")));
        }
        match plugin {
            ReplyExtras::SpeechFile => {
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
            ReplyExtras::Mermaid => {
                options.push(form::heading(theme, tr("SERVER")));
                options
                    .push(field(theme, prefs, MERMAID_SERVER, crate::mermaid::MERMAID_INK).into());
                options.push(form::note(
                    theme,
                    tr("Any https server that draws as mermaid.ink does, such as one of your own. Each diagram's code is part of the address asked for."),
                ));
                let light = text_of(prefs, MERMAID_LOOK) == "light";
                options.push(
                    switch(
                        tr("Light diagrams"),
                        light,
                        Some(pref(Pref::ReplyExtras(Setting::Text(
                            MERMAID_LOOK,
                            if light { String::new() } else { "light".into() },
                        )))),
                    )
                    .view(self.cx.look),
                );
            }
            ReplyExtras::SavedGroups => options.extend(crate::saved_groups::settings(self.cx)),
            ReplyExtras::ReplyQuote | ReplyExtras::GifFrames | ReplyExtras::GameMentions => {}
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
        let mut keys: Vec<&str> = ReplyExtras::ALL.iter().map(|plugin| plugin.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), ReplyExtras::ALL.len());
        for plugin in ReplyExtras::ALL {
            assert!(!is_on(&prefs, plugin), "{plugin:?} starts off");
            prefs.mq3_on.insert(plugin.key().to_owned(), true);
            assert!(is_on(&prefs, plugin));
        }
    }
}
