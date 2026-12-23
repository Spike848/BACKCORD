//! Tools other clients have, in Plugins (mq5.rs and the mq5_*.rs files
//! do their work). Each is off unless turned on. Their switches and
//! settings are kept in layout.json as mq5_on and mq5_text, by key; what's
//! only for the moment (a key starting with ~) isn't kept.

use backcord_iced_kit::i18n::tr;
use iced::{Element, widget::text};

use super::extras::{Card, Extra, PluginGroup};
use super::{Pref, pref};
use crate::controls::{Kind, action};
use crate::settings::Page;
use crate::{
    app::Message,
    ctx::Cx,
    form,
    layout::Prefs,
    mq5::Event,
    mq5_bot::{self as bot},
};

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mq5 {
    RegexTester,
    ApiExplorer,
    BotStats,
    ImageCompare,
    LyricStatus,
    MediaControls,
    Archive,
}

impl Mq5 {
    pub const ALL: [Mq5; 7] = [
        Mq5::RegexTester,
        Mq5::ApiExplorer,
        Mq5::BotStats,
        Mq5::ImageCompare,
        Mq5::LyricStatus,
        Mq5::MediaControls,
        Mq5::Archive,
    ];

    /// Its key in mq5_on.
    pub fn key(self) -> &'static str {
        match self {
            Mq5::RegexTester => "regex_tester",
            Mq5::ApiExplorer => "api_explorer",
            Mq5::BotStats => "bot_stats",
            Mq5::ImageCompare => "image_compare",
            Mq5::LyricStatus => "lyric_status",
            Mq5::MediaControls => "media_controls",
            Mq5::Archive => "archive",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Mq5::RegexTester => "Regex Tester",
            Mq5::ApiExplorer => "Bot API Explorer",
            Mq5::BotStats => "Bot Stats",
            Mq5::ImageCompare => "Image Compare",
            Mq5::LyricStatus => "Spotify Lyrics Status",
            Mq5::MediaControls => "System Media Controls",
            Mq5::Archive => "Server Archive",
        }
    }

    /// What it does.
    pub fn about(self) -> &'static str {
        match self {
            Mq5::RegexTester => {
                "Under a code block marked regex, a field to try its pattern on a text of yours: the matches, their places and their groups show as you type. The pattern runs apart, so a heavy one can't freeze BACKCORD."
            }
            Mq5::ApiExplorer => {
                "In this card's gear: call Discord's API with a bot's token and read the answer. Choose the method, write the path and, where one is needed, a JSON body. The token goes to discord.com only and is forgotten when BACKCORD closes."
            }
            Mq5::BotStats => {
                "In this card's gear, a panel for the account BACKCORD runs as, made for bots: how long the gateway has been connected, its ping, the memory in use, the number of servers, and the gateway's messages as they come."
            }
            Mq5::ImageCompare => {
                "Compares two pictures of the chat, one over the other with a slider between them: Pick to Compare in the first one's menu, then Compare with Picked Picture in the second's."
            }
            Mq5::LyricStatus => {
                "While the Spotify linked to your Discord account plays a song, your custom status is the line being sung, changing with the song. The lyrics come from lrclib.net, asked by title and artist only; when the music stops your status goes back to what it was."
            }
            Mq5::MediaControls => {
                "Reads what the media player of this PC plays and controls it: on Linux any player that speaks MPRIS (Spotify, VLC, mpv, a browser), on Windows the Spotify app. The song with Previous, Play or Pause and Next is in this card's gear, and in the Dynamic Island's player when that's on."
            }
            Mq5::Archive => {
                "Keeps a channel of a server of yours as a personal archive: choose it in this card's gear, then Save to Archive in a message's menu forwards the message there, files and all, in one click, and leaves you where you were."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            Mq5::RegexTester | Mq5::ApiExplorer | Mq5::BotStats | Mq5::Archive => {
                PluginGroup::Tools
            }
            Mq5::ImageCompare => PluginGroup::Media,
            Mq5::LyricStatus | Mq5::MediaControls => PluginGroup::Activity,
        }
    }

    /// Whether its gear opens settings.
    fn has_settings(self) -> bool {
        !matches!(self, Mq5::RegexTester | Mq5::ImageCompare)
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

/// Keeps the plug-ins' texts, but for those of the moment only.
pub fn keep_text(root: &std::path::Path, prefs: &Prefs) {
    let kept: std::collections::BTreeMap<&String, &String> = prefs
        .mq5_text
        .iter()
        .filter(|(key, _)| !key.starts_with('~'))
        .collect();
    crate::layout::store(root, "mq5_text", kept);
}

/// A setting changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(Mq5, bool),
    Text(&'static str, String),
    /// Bot API Explorer: a method and a path ready to send.
    ApiPreset(&'static str, &'static str),
}

/// Bot API Explorer's ready calls: what each is for, its method and path.
pub const API_PRESETS: [(&str, &str, &str); 5] = [
    ("The bot", "GET", "/users/@me"),
    ("Its servers", "GET", "/users/@me/guilds"),
    ("Its application", "GET", "/applications/@me"),
    ("Its commands", "GET", "/applications/@me/commands"),
    ("Its gateway", "GET", "/gateway/bot"),
];

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    if let Setting::ApiPreset(method, path) = setting {
        set(Setting::Text(bot::API_METHOD, method.to_owned()), cx);
        set(Setting::Text(bot::API_PATH, path.to_owned()), cx);
        return;
    }
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::ApiPreset(..) => {}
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
        let small = |words: String| -> Element<'a, Message> {
            text(words).size(13).color(theme.secondary).into()
        };
        let mono = |words: String| -> Element<'a, Message> {
            text(words)
                .size(13)
                .font(iced::Font::MONOSPACE)
                .color(theme.text)
                .into()
        };
        match plugin {
            Mq5::RegexTester | Mq5::ImageCompare => {}
            Mq5::ApiExplorer => {
                options.push(form::heading(theme, tr("BOT TOKEN")));
                options.push(
                    field(theme, prefs, bot::API_TOKEN, tr("The bot's token"))
                        .secure(true)
                        .into(),
                );
                options.push(form::heading(theme, tr("REQUEST")));
                let chosen = match text_of(prefs, bot::API_METHOD) {
                    "" => "GET",
                    method => method,
                };
                options.push(form::buttons(
                    backcord_core::backcord_discord::mq5_bot_api::METHODS.map(|method| {
                        action(
                            theme,
                            method,
                            if method == chosen {
                                Kind::Primary
                            } else {
                                Kind::Plain
                            },
                            Some(pref(Pref::Mq5(Setting::Text(
                                bot::API_METHOD,
                                method.to_owned(),
                            )))),
                        )
                        .into()
                    }),
                ));
                options.push(field(theme, prefs, bot::API_PATH, "/users/@me").into());
                options.push(
                    field(
                        theme,
                        prefs,
                        bot::API_BODY,
                        tr("JSON body, for POST, PATCH and PUT"),
                    )
                    .into(),
                );
                options.push(form::buttons(API_PRESETS.map(|(label, method, path)| {
                    action(
                        theme,
                        tr(label),
                        Kind::Plain,
                        Some(pref(Pref::Mq5(Setting::ApiPreset(method, path)))),
                    )
                    .into()
                })));
                let answer = text_of(prefs, bot::API_ANSWER);
                options.push(form::buttons([
                    action(
                        theme,
                        tr("Send"),
                        Kind::Primary,
                        on.then_some(Message::Mq5(Event::ApiSend)),
                    )
                    .into(),
                    action(
                        theme,
                        tr("Copy Answer"),
                        Kind::Plain,
                        (!answer.is_empty()).then_some(Message::Mq5(Event::ApiCopy)),
                    )
                    .into(),
                ]));
                let said = text_of(prefs, bot::API_SAID);
                if !said.is_empty() {
                    options.push(form::heading(theme, tr("ANSWER")));
                    options.push(small(said.to_owned()));
                }
                if !answer.is_empty() {
                    let shown = bot::shown(answer);
                    options.push(mono(shown.to_owned()));
                    if shown.len() < answer.len() {
                        options.push(form::note(
                            theme,
                            tr("The answer goes on: Copy Answer takes it whole."),
                        ));
                    }
                }
                options.push(form::note(
                    theme,
                    tr("Paths are under https://discord.com/api/v10. The token is sent to discord.com only, as Discord asks of bots, and is never written to disk."),
                ));
            }
            Mq5::Archive => {
                let state = self.cx.state;
                let kept = text_of(prefs, crate::mq5_archive::ARCHIVE);
                options.push(form::heading(theme, tr("ARCHIVE CHANNEL")));
                let name = state
                    .rooms
                    .iter()
                    .find(|room| room.id == kept)
                    .map(|room| room.name.clone());
                options.push(small(match name {
                    Some(name) => name,
                    None if kept.is_empty() => tr("None chosen yet.").to_owned(),
                    None => tr("A channel this account can't see now.").to_owned(),
                }));
                let open = state.selected_room().map(|room| room.id.clone());
                options.push(form::buttons([
                    action(
                        theme,
                        tr("Use the Open Channel"),
                        Kind::Primary,
                        open.filter(|open| open != kept).map(|open| {
                            pref(Pref::Mq5(Setting::Text(crate::mq5_archive::ARCHIVE, open)))
                        }),
                    )
                    .into(),
                    action(
                        theme,
                        tr("Forget It"),
                        Kind::Plain,
                        (!kept.is_empty()).then(|| {
                            pref(Pref::Mq5(Setting::Text(
                                crate::mq5_archive::ARCHIVE,
                                String::new(),
                            )))
                        }),
                    )
                    .into(),
                ]));
                options.push(form::note(
                    theme,
                    tr("Make a server only you are in, open a channel of it and press Use the Open Channel. Save to Archive then shows in the menu of every message that can be forwarded. To archive files of your own, upload them in that channel as in any other: Discord keeps them as long as the server is there."),
                ));
            }
            Mq5::MediaControls => {
                use backcord_core::local_media::Control;
                options.push(form::heading(theme, tr("NOW PLAYING")));
                let playing = on.then(backcord_core::local_media::now).flatten();
                options.push(small(match &playing {
                    Some(song) if song.artists.is_empty() => song.title.clone(),
                    Some(song) => format!("{} — {}", song.artists, song.title),
                    None => tr("No player is playing anything.").to_owned(),
                }));
                let button = |label: &'static str, control: Control| -> Element<'a, Message> {
                    action(
                        theme,
                        tr(label),
                        Kind::Plain,
                        playing
                            .is_some()
                            .then_some(Message::Mq5(Event::Media(control))),
                    )
                    .into()
                };
                let paused = playing.as_ref().is_some_and(|song| !song.playing);
                options.push(form::buttons([
                    button("Previous", Control::Previous),
                    if paused {
                        button("Play", Control::Play)
                    } else {
                        button("Pause", Control::Pause)
                    },
                    button("Next", Control::Next),
                ]));
                options.push(form::note(
                    theme,
                    tr("On Linux the player followed is the first one playing, else the first paused with a song, among those on the session bus (MPRIS); nothing is sent anywhere. On Windows it's the Spotify app, through Windows' media controls."),
                ));
            }
            Mq5::LyricStatus => {
                options.push(form::heading(theme, tr("MARK BEFORE EACH LINE")));
                options.push(
                    form::field(
                        theme,
                        crate::mq5_lyrics::MARK,
                        "♪",
                        crate::mq5_lyrics::mark_written(prefs),
                    )
                    .on_input(|typed| {
                        pref(Pref::Mq5(Setting::Text(crate::mq5_lyrics::MARK, typed)))
                    })
                    .into(),
                );
                options.push(form::heading(theme, tr("NOW")));
                let said = text_of(prefs, crate::mq5_lyrics::SAID);
                options.push(small(if said.is_empty() {
                    tr("No Spotify song is playing.").to_owned()
                } else {
                    said.to_owned()
                }));
                options.push(form::note(
                    theme,
                    tr("It follows the Spotify linked in Connections while it shares what it plays, and needs a song with timed lyrics on lrclib.net. Each line sets your custom status, as often as the song sings one; the mark alone shows in a break."),
                ));
            }
            Mq5::BotStats => {
                options.push(form::heading(theme, tr("NOW")));
                let stats = text_of(prefs, bot::STATS);
                options.push(small(if stats.is_empty() {
                    tr("Not read yet.").to_owned()
                } else {
                    stats.to_owned()
                }));
                options.push(
                    action(
                        theme,
                        tr("Refresh"),
                        Kind::Plain,
                        on.then_some(Message::Mq5(Event::BotTick)),
                    )
                    .into(),
                );
                options.push(form::heading(theme, tr("GATEWAY LOG")));
                let log = text_of(prefs, bot::LOG);
                options.push(if log.is_empty() {
                    small(tr("Nothing yet.").to_owned())
                } else {
                    mono(log.to_owned())
                });
                options.push(form::note(
                    theme,
                    tr("Read again every two seconds while this is open. The log is the newest 30 messages between BACKCORD and Discord's gateway, newest first; DevTools (F12) shows what they carried."),
                ));
            }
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
