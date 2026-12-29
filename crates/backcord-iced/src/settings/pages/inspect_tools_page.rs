//! Tools other clients have, in Plugins (inspect_tools.rs and the inspect_tools_*.rs files
//! do their work). Each is off unless turned on. Their switches and
//! settings are kept in layout.json as mq5_on and mq5_text, by key; what's
//! only for the moment (a key starting with ~) isn't kept.

use backcord_iced_kit::i18n::tr;
use iced::{Element, widget::text};

use super::batches::{
    Backed, BatchPlugin,
    Rule::{Ask, Here, Safe},
};
use super::extras::PluginGroup;
use super::{Pref, pref};
use crate::controls::{Kind, action};
use crate::settings::{Page, Section};
use crate::{
    app::Message,
    bot_tools::{self as bot},
    ctx::Cx,
    form,
    inspect_tools::Event,
    layout::Prefs,
};

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InspectTools {
    RegexTester,
    ApiExplorer,
    BotStats,
    ImageCompare,
    MessageCompare,
    ChangedWords,
    LyricStatus,
    MediaControls,
    Archive,
    VimKeys,
    ReplyChain,
}

impl InspectTools {
    pub const ALL: [InspectTools; 11] = [
        InspectTools::RegexTester,
        InspectTools::ApiExplorer,
        InspectTools::BotStats,
        InspectTools::ImageCompare,
        InspectTools::MessageCompare,
        InspectTools::ChangedWords,
        InspectTools::LyricStatus,
        InspectTools::MediaControls,
        InspectTools::Archive,
        InspectTools::VimKeys,
        InspectTools::ReplyChain,
    ];

    /// Its key in mq5_on.
    pub fn key(self) -> &'static str {
        match self {
            InspectTools::RegexTester => "regex_tester",
            InspectTools::ApiExplorer => "api_explorer",
            InspectTools::BotStats => "bot_stats",
            InspectTools::ImageCompare => "image_compare",
            InspectTools::MessageCompare => "message_compare",
            InspectTools::ChangedWords => "changed_words",
            InspectTools::LyricStatus => "lyric_status",
            InspectTools::MediaControls => "media_controls",
            InspectTools::Archive => "archive",
            InspectTools::VimKeys => "vim_keys",
            InspectTools::ReplyChain => "reply_chain",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            InspectTools::RegexTester => "Regex Tester",
            InspectTools::ApiExplorer => "Bot API Explorer",
            InspectTools::BotStats => "Bot Stats",
            InspectTools::ImageCompare => "Image Compare",
            InspectTools::MessageCompare => "Message Compare",
            InspectTools::ChangedWords => "Changed Words",
            InspectTools::LyricStatus => "Spotify Lyrics Status",
            InspectTools::MediaControls => "System Media Controls",
            InspectTools::Archive => "Server Archive",
            InspectTools::VimKeys => "Vim Keys",
            InspectTools::ReplyChain => "Reply Chain",
        }
    }

    /// What it does.
    pub fn about(self) -> &'static str {
        match self {
            InspectTools::RegexTester => {
                "Under a code block marked regex, a field to try its pattern on a text of yours: the matches, their places and their groups show as you type. The pattern runs apart, so a heavy one can't freeze BACKCORD."
            }
            InspectTools::ApiExplorer => {
                "In this card's gear: call Discord's API with a bot's token and read the answer. Choose the method, write the path and, where one is needed, a JSON body. The token goes to discord.com only and is forgotten when BACKCORD closes."
            }
            InspectTools::BotStats => {
                "In this card's gear, a panel for the account BACKCORD runs as, made for bots: how long the gateway has been connected, its ping, the memory in use, the number of servers, and the gateway's messages as they come."
            }
            InspectTools::ImageCompare => {
                "Compares two pictures of the chat, one over the other with a slider between them: Pick to Compare in the first one's menu, then Compare with Picked Picture in the second's."
            }
            InspectTools::MessageCompare => {
                "Compares two messages word by word, from any two conversations: Pick to Compare in the first one's menu, then Compare with Picked Message in the second's. Two messages picked with Ctrl and a click have Compare in their menu even with this off."
            }
            InspectTools::ChangedWords => {
                "With Message Logger, marks the words an edit changed, in the chat and in the Message Log: those taken out struck through, those put in underlined. Show Changes, in an edited message's menu, shows them even with this off."
            }
            InspectTools::LyricStatus => {
                "While the Spotify linked to your Discord account plays a song, your custom status is the line being sung, changing with the song. The lyrics come from lrclib.net, asked by title and artist only; when the music stops your status goes back to what it was."
            }
            InspectTools::MediaControls => {
                "Reads what the media player of this PC plays and controls it: on Linux any player that speaks MPRIS (Spotify, VLC, mpv, a browser), on Windows the Spotify app. The song with Previous, Play or Pause and Next is in this card's gear, and in the Dynamic Island's player when that's on."
            }
            InspectTools::Archive => {
                "Keeps a channel of a server of yours as a personal archive: choose it in this card's gear, then Save to Archive in a message's menu forwards the message there, files and all, in one click, and leaves you where you were."
            }
            InspectTools::VimKeys => {
                "Moves in the chat with letters, once it has the keys (a click on it, F6, or Shift+Tab from the message box): J and K to the next and previous message, G and Shift+G to the oldest loaded and the newest, N and Shift+N to the next and previous search result or unread conversation, R replies, E edits, I goes back to writing. Never while you type."
            }
            InspectTools::ReplyChain => {
                "Show Reply Chain, in a message's menu, puts the whole chain of replies it's part of in order beside the chat. Those not loaded are asked of Discord one at a time, 50 at most, then only as you ask for more."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            InspectTools::RegexTester
            | InspectTools::ApiExplorer
            | InspectTools::BotStats
            | InspectTools::MessageCompare
            | InspectTools::ChangedWords
            | InspectTools::Archive
            | InspectTools::VimKeys
            | InspectTools::ReplyChain => PluginGroup::Tools,
            InspectTools::ImageCompare => PluginGroup::Media,
            InspectTools::LyricStatus | InspectTools::MediaControls => PluginGroup::Activity,
        }
    }
}

impl BatchPlugin for InspectTools {
    const BACKUP: &'static [Backed] = &[
        ("regex_tester", Safe, &[]),
        (
            "api_explorer",
            Safe,
            &[("api_method", Ask), ("api_path", Ask), ("api_body", Ask)],
        ),
        ("bot_stats", Safe, &[]),
        ("image_compare", Safe, &[]),
        ("message_compare", Safe, &[]),
        ("changed_words", Safe, &[]),
        (
            "lyric_status",
            Ask,
            &[("lyrics_mark", Ask), ("lyrics_before", Here)],
        ),
        ("media_controls", Safe, &[]),
        ("archive", Ask, &[("archive_room", Ask)]),
        ("vim_keys", Safe, &[]),
        ("reply_chain", Safe, &[]),
    ];

    fn has_settings(self) -> bool {
        !matches!(
            self,
            InspectTools::RegexTester
                | InspectTools::ImageCompare
                | InspectTools::MessageCompare
                | InspectTools::ChangedWords
                | InspectTools::VimKeys
                | InspectTools::ReplyChain
        )
    }

    fn home(self) -> Option<Section> {
        match self {
            InspectTools::RegexTester
            | InspectTools::ApiExplorer
            | InspectTools::BotStats
            | InspectTools::MessageCompare
            | InspectTools::ChangedWords
            | InspectTools::Archive
            | InspectTools::VimKeys
            | InspectTools::ReplyChain => Some(Section::Tools),
            InspectTools::ImageCompare
            | InspectTools::LyricStatus
            | InspectTools::MediaControls => None,
        }
    }

    /// The lyrics in the status and the media keys answer to one window.
    fn main_window_only(self) -> bool {
        matches!(
            self,
            InspectTools::LyricStatus | InspectTools::MediaControls
        )
    }
}

/// Whether the plug-in is on.
pub fn is_on(prefs: &Prefs, plugin: InspectTools) -> bool {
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
    On(InspectTools, bool),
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
        .on_input(move |typed| pref(Pref::InspectTools(Setting::Text(key, typed))))
}

impl<'a> Page<'a> {
    /// One's settings, as its dialog shows them.
    pub(super) fn inspect_tools_extra(
        self,
        plugin: InspectTools,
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
            InspectTools::RegexTester
            | InspectTools::ImageCompare
            | InspectTools::MessageCompare
            | InspectTools::ChangedWords
            | InspectTools::VimKeys
            | InspectTools::ReplyChain => {}
            InspectTools::ApiExplorer => {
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
                    backcord_core::backcord_discord::bot_api::METHODS.map(|method| {
                        action(
                            theme,
                            method,
                            if method == chosen {
                                Kind::Primary
                            } else {
                                Kind::Plain
                            },
                            Some(pref(Pref::InspectTools(Setting::Text(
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
                        Some(pref(Pref::InspectTools(Setting::ApiPreset(method, path)))),
                    )
                    .into()
                })));
                let answer = text_of(prefs, bot::API_ANSWER);
                options.push(form::buttons([
                    action(
                        theme,
                        tr("Send"),
                        Kind::Primary,
                        on.then_some(Message::InspectTools(Event::ApiSend)),
                    )
                    .into(),
                    action(
                        theme,
                        tr("Copy Answer"),
                        Kind::Plain,
                        (!answer.is_empty()).then_some(Message::InspectTools(Event::ApiCopy)),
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
            InspectTools::Archive => {
                let state = self.cx.state;
                let kept = text_of(prefs, crate::server_archive::ARCHIVE);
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
                            pref(Pref::InspectTools(Setting::Text(
                                crate::server_archive::ARCHIVE,
                                open,
                            )))
                        }),
                    )
                    .into(),
                    action(
                        theme,
                        tr("Forget It"),
                        Kind::Plain,
                        (!kept.is_empty()).then(|| {
                            pref(Pref::InspectTools(Setting::Text(
                                crate::server_archive::ARCHIVE,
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
            InspectTools::MediaControls => {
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
                            .then_some(Message::InspectTools(Event::Media(control))),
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
            InspectTools::LyricStatus => {
                options.push(form::heading(theme, tr("MARK BEFORE EACH LINE")));
                options.push(
                    form::field(
                        theme,
                        crate::lyrics_status::MARK,
                        "♪",
                        crate::lyrics_status::mark_written(prefs),
                    )
                    .on_input(|typed| {
                        pref(Pref::InspectTools(Setting::Text(
                            crate::lyrics_status::MARK,
                            typed,
                        )))
                    })
                    .into(),
                );
                options.push(form::heading(theme, tr("NOW")));
                let said = text_of(prefs, crate::lyrics_status::SAID);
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
            InspectTools::BotStats => {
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
                        on.then_some(Message::InspectTools(Event::BotTick)),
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
        let mut keys: Vec<&str> = InspectTools::ALL
            .iter()
            .map(|plugin| plugin.key())
            .collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), InspectTools::ALL.len());
        for plugin in InspectTools::ALL {
            assert!(!is_on(&prefs, plugin), "{plugin:?} starts off");
            prefs.mq5_on.insert(plugin.key().to_owned(), true);
            assert!(is_on(&prefs, plugin));
        }
    }
}
