//! Integrations other clients have, in Plugins: Anime and Manga Search,
//! Aurora RGB Lighting and DM by User ID (`mq4.rs` does their work). Each
//! is off unless turned on. Their switches and settings are kept in
//! `layout.json` as `mq4_on` and `mq4_text`, by key; what's only for
//! the moment (a key starting with `~`) isn't kept.

use backcord_iced_kit::i18n::{t, tr};
use iced::{Element, widget::text};

use super::extras::{Card, Extra, PluginGroup};
use super::{Pref, pref};
use crate::controls::{Kind, action};
use crate::settings::Page;
use crate::{
    app::Message,
    ctx::Cx,
    form::{self, switch},
    layout::Prefs,
    mq4::{self, Event},
};

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mq4 {
    AnimeSearch,
    Aurora,
    DmById,
    Ocr,
    MusicPreview,
    StreamDeck,
    Mcp,
}

impl Mq4 {
    pub const ALL: [Mq4; 7] = [
        Mq4::AnimeSearch,
        Mq4::Aurora,
        Mq4::DmById,
        Mq4::Ocr,
        Mq4::MusicPreview,
        Mq4::StreamDeck,
        Mq4::Mcp,
    ];

    /// Its key in `mq4_on`.
    pub fn key(self) -> &'static str {
        match self {
            Mq4::AnimeSearch => "anime_search",
            Mq4::Aurora => "aurora",
            Mq4::DmById => "dm_by_id",
            Mq4::Ocr => "ocr",
            Mq4::MusicPreview => "music_preview",
            Mq4::StreamDeck => "stream_deck",
            Mq4::Mcp => "mcp",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Mq4::AnimeSearch => "Anime and Manga Search",
            Mq4::Aurora => "Aurora RGB Lighting",
            Mq4::DmById => "DM by User ID",
            Mq4::Ocr => "Image Text (OCR)",
            Mq4::MusicPreview => "Music Previews",
            Mq4::StreamDeck => "Stream Deck",
            Mq4::Mcp => "MCP Server",
        }
    }

    /// What it does.
    pub fn about(self) -> &'static str {
        match self {
            Mq4::AnimeSearch => {
                "Looks up an anime, a manga or a light novel on Kitsu or MyAnimeList from its settings and shows its card: only the words you search leave, with nothing of your account."
            }
            Mq4::Aurora => {
                "Tells Project Aurora on this PC your status, mute, deafen, mentions, unread messages, calls and where you are, for the keyboard's lights, as BetterDiscord's AuroraGSI does."
            }
            Mq4::Ocr => {
                "Copy Text in Image, in a picture's menu, reads the text in it and copies it: read on this PC, by Windows' own reader or by Tesseract elsewhere."
            }
            Mq4::Mcp => {
                "A local MCP server for an AI agent on this PC: with your secret token it lists servers, channels and DMs, reads and searches the conversation open, opens a channel and sends messages as you. 127.0.0.1 only."
            }
            Mq4::StreamDeck => {
                "Elgato's Discord plugin for Stream Deck already mutes and deafens through BACKCORD; this also answers its lists of servers and channels, opens a text channel, and lists and plays soundboard sounds."
            }
            Mq4::MusicPreview => {
                "Under a message with a Spotify, Apple Music, Deezer or Tidal link, Play Preview plays the song's 30-second preview here. Only the song's id goes to its service, with nothing of your account."
            }
            Mq4::DmById => {
                "Opens the DM with anyone from their user ID, in its settings. As a bot account, it also lists the DMs people write to the bot, to answer them by hand."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            Mq4::AnimeSearch | Mq4::Aurora | Mq4::Mcp => PluginGroup::Tools,
            Mq4::DmById => PluginGroup::People,
            Mq4::Ocr | Mq4::MusicPreview => PluginGroup::Media,
            Mq4::StreamDeck => PluginGroup::Voice,
        }
    }

    /// Whether its gear opens settings.
    fn has_settings(self) -> bool {
        !matches!(self, Mq4::MusicPreview)
    }
}

/// Whether `plugin` is on.
pub fn is_on(prefs: &Prefs, plugin: Mq4) -> bool {
    prefs.mq4_on.get(plugin.key()).copied().unwrap_or(false)
}

/// A setting as written.
pub fn text_of<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs.mq4_text.get(key).map_or("", String::as_str)
}

/// Anime and Manga Search's "mal" when MyAnimeList is asked, Aurora's
/// port, and what's typed for the moment: the words searched and DM by
/// User ID's id.
pub const ANIME_SOURCE: &str = "anime_source";
pub const AURORA_PORT: &str = "aurora_port";
/// The MCP server's port and secret token.
pub const MCP_PORT: &str = "mcp_port";
pub const MCP_TOKEN: &str = "mcp_token";
/// The language Image Text (OCR) reads in.
pub const OCR_LANGUAGE: &str = "ocr_language";
pub const ANIME_QUERY: &str = "~anime_query";
pub const DM_ID: &str = "~dm_id";

/// A setting changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(Mq4, bool),
    Text(&'static str, String),
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::On(plugin, on) => {
            prefs.mq4_on.insert(plugin.key().to_owned(), on);
            cx.keep("mq4_on", &cx.layout.prefs.mq4_on);
            // The MCP server listens only with a token: its first is made here.
            if plugin == Mq4::Mcp && on && text_of(&cx.layout.prefs, MCP_TOKEN).trim().is_empty() {
                set(Setting::Text(MCP_TOKEN, crate::mq4_mcp::new_token()), cx);
            }
        }
        Setting::Text(key, written) => {
            prefs.mq4_text.insert(key.to_owned(), written);
            if !key.starts_with('~') {
                let kept: std::collections::BTreeMap<&String, &String> = cx
                    .layout
                    .prefs
                    .mq4_text
                    .iter()
                    .filter(|(key, _)| !key.starts_with('~'))
                    .collect();
                cx.keep("mq4_text", kept);
            }
        }
    }
}

/// A field of a dialog: its key in `mq4_text`, what it shows empty.
fn field<'a>(
    theme: &crate::theme::Theme,
    prefs: &'a Prefs,
    key: &'static str,
    example: &'a str,
) -> iced::widget::TextInput<'a, Message> {
    form::field(theme, key, example, text_of(prefs, key))
        .on_input(move |typed| pref(Pref::Mq4(Setting::Text(key, typed))))
}

impl<'a> Page<'a> {
    /// Their cards.
    pub(super) fn mq4_cards(self) -> Vec<Option<Card<'a>>> {
        let prefs = &self.cx.layout.prefs;
        Mq4::ALL
            .iter()
            .map(|plugin| {
                let on = is_on(prefs, *plugin);
                self.plugin(
                    tr(plugin.name()),
                    tr(plugin.about()),
                    on,
                    Pref::Mq4(Setting::On(*plugin, !on)),
                    plugin.has_settings().then_some(Extra::Mq4(*plugin)),
                )
            })
            .collect()
    }

    /// One's settings, as its dialog shows them.
    pub(super) fn mq4_extra(
        self,
        plugin: Mq4,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let on = is_on(prefs, plugin);
        let small = |words: String| -> Element<'a, Message> {
            text(words).size(13).color(theme.secondary).into()
        };
        let mut options: Vec<Element<'a, Message>> = Vec::new();
        if !on {
            options.push(form::note(theme, tr("Turn it on to use this.")));
        }
        match plugin {
            Mq4::AnimeSearch => {
                options.push(form::heading(theme, tr("SEARCH")));
                options.push(
                    field(theme, prefs, ANIME_QUERY, tr("A title, such as Frieren"))
                        .on_submit(Message::Mq4(Event::AnimeSearch(mq4::Kind::Anime)))
                        .into(),
                );
                let ask = |label, kind| {
                    action(
                        theme,
                        label,
                        Kind::Primary,
                        on.then_some(Message::Mq4(Event::AnimeSearch(kind))),
                    )
                    .into()
                };
                options.push(form::buttons([
                    ask(tr("Search Anime"), mq4::Kind::Anime),
                    ask(tr("Search Manga and Novels"), mq4::Kind::Manga),
                ]));
                let mal = text_of(prefs, ANIME_SOURCE) == "mal";
                options.push(
                    switch(
                        tr("Search MyAnimeList instead of Kitsu"),
                        mal,
                        Some(pref(Pref::Mq4(Setting::Text(
                            ANIME_SOURCE,
                            if mal { String::new() } else { "mal".into() },
                        )))),
                    )
                    .view(self.cx.look),
                );
                let said = text_of(prefs, mq4::ANIME_SAID);
                if !said.is_empty() {
                    options.push(small(said.to_owned()));
                }
                for found in mq4::anime_found(prefs) {
                    options.push(form::heading(theme, found.title.clone()));
                    if !found.facts.is_empty() {
                        options.push(small(found.facts.clone()));
                    }
                    if !found.synopsis.is_empty() {
                        options.push(text(found.synopsis.clone()).size(13).into());
                    }
                    options.push(form::buttons([
                        action(
                            theme,
                            tr("Copy Link"),
                            Kind::Plain,
                            Some(Message::Mq4(Event::Copy(found.link.clone()))),
                        )
                        .into(),
                        action(
                            theme,
                            tr("Open Its Page"),
                            Kind::Plain,
                            Some(Message::Link(found.link, iced::Point::ORIGIN)),
                        )
                        .into(),
                    ]));
                }
            }
            Mq4::Aurora => {
                options.push(form::heading(theme, tr("AURORA")));
                options.push(field(theme, prefs, AURORA_PORT, tr("Port (9088)")).into());
                let said = text_of(prefs, mq4::AURORA_SAID);
                if !said.is_empty() {
                    options.push(small(t(said)));
                }
                options.push(form::note(
                    theme,
                    tr("Sent to Aurora on 127.0.0.1 only, each time one of these changes: your id and status, mute and deafen, whether you have mentions or unread messages, whether someone is calling, and the server, channel and call you're in."),
                ));
            }
            Mq4::Ocr => {
                options.push(form::heading(theme, tr("LANGUAGE")));
                let example = if cfg!(windows) {
                    tr("Such as en-US or it-IT (empty: yours)")
                } else {
                    tr("Such as eng or ita+eng (empty: Tesseract's)")
                };
                options.push(field(theme, prefs, OCR_LANGUAGE, example).into());
                options.push(form::note(
                    theme,
                    tr("On Windows, a language reads only if its pack is installed in Windows' settings. Elsewhere the tesseract program must be installed, with the languages' data."),
                ));
                let read = text_of(prefs, mq4::OCR_TEXT);
                if !read.is_empty() {
                    options.push(form::heading(theme, tr("LAST TEXT READ")));
                    options.push(text(read.to_owned()).size(13).into());
                    options.push(
                        action(
                            theme,
                            tr("Copy"),
                            Kind::Plain,
                            Some(Message::Mq4(Event::Copy(read.to_owned()))),
                        )
                        .into(),
                    );
                }
            }
            Mq4::MusicPreview => {}
            Mq4::Mcp => {
                options.push(form::heading(theme, tr("MCP SERVER")));
                options.push(field(theme, prefs, MCP_PORT, tr("Port (7272)")).into());
                options.push(
                    field(
                        theme,
                        prefs,
                        MCP_TOKEN,
                        tr("Secret token, 16 characters at least"),
                    )
                    .secure(true)
                    .into(),
                );
                let token = text_of(prefs, MCP_TOKEN).trim();
                let address = format!("http://127.0.0.1:{}/mcp", mq4::mcp_port(prefs));
                options.push(form::buttons([
                    action(
                        theme,
                        tr("New Token"),
                        Kind::Plain,
                        Some(pref(Pref::Mq4(Setting::Text(
                            MCP_TOKEN,
                            crate::mq4_mcp::new_token(),
                        )))),
                    )
                    .into(),
                    action(
                        theme,
                        tr("Copy Token"),
                        Kind::Plain,
                        (!token.is_empty())
                            .then(|| Message::Mq4(Event::CopySecret(token.to_owned()))),
                    )
                    .into(),
                    action(
                        theme,
                        tr("Copy Address"),
                        Kind::Plain,
                        Some(Message::Mq4(Event::Copy(address.clone()))),
                    )
                    .into(),
                ]));
                if !super::tool_plugins::listens_with(token) {
                    options.push(form::note(
                        theme,
                        tr("It listens only once it has a token."),
                    ));
                }
                options.push(small(t(format!(
                    "Give your agent the address {address} (MCP over HTTP) and the header Authorization: Bearer with the token. Whoever has the token reads and writes as you: keep it secret."
                ))));
                options.push(form::note(
                    theme,
                    tr("Tools: list_servers, list_channels, list_dms, current_channel, open_channel, read_messages, search_messages, send_message. Messages are read from the conversation open in the window."),
                ));
            }
            Mq4::StreamDeck => {
                options.push(form::note(
                    theme,
                    tr("Stream Deck talks to BACKCORD as it does to Discord, through the local RPC server, which Activity settings can turn off, and asks you to authorize it the first time. Its push to talk, devices and volumes aren't BACKCORD's to change from it: they show as voice activity on the default devices."),
                ));
            }
            Mq4::DmById => {
                options.push(form::heading(theme, tr("USER ID")));
                options.push(
                    field(theme, prefs, DM_ID, tr("Such as 80351110224678912"))
                        .on_submit(Message::Mq4(Event::OpenDm))
                        .into(),
                );
                options.push(
                    action(
                        theme,
                        tr("Open DM"),
                        Kind::Primary,
                        on.then_some(Message::Mq4(Event::OpenDm)),
                    )
                    .into(),
                );
                options.push(form::note(
                    theme,
                    tr("Copy User ID is in a person's menu. A bot may write only to people who share a server with it or wrote to it first."),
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
        let mut keys: Vec<&str> = Mq4::ALL.iter().map(|plugin| plugin.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), Mq4::ALL.len());
        for plugin in Mq4::ALL {
            assert!(!is_on(&prefs, plugin), "{plugin:?} starts off");
            prefs.mq4_on.insert(plugin.key().to_owned(), true);
            assert!(is_on(&prefs, plugin));
        }
    }
}
