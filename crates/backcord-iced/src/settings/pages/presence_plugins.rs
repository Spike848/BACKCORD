//! The status and rich presence plug-ins of the Testcord list (174, 394,
//! 397-411 that BACKCORD does): DeArrow, Wellbeing, Media Status (Jellyfin
//! and Plex), Navidrome Rich Presence, Rich Presence (Audiobookshelf,
//! stats.fm, osu!), SoundCloud Rich Presence, Better Activities, RPC Editor,
//! RPC Mirror, Spotify Activity Toggle and Steam Status Sync. Each is off
//! unless turned on. Kept in `layout.json` as `presence_on` and
//! `presence_text`, by key, and handed to
//! `backcord_discord::{media_presence, presence_editor}` and the core; what
//! runs while the window does is `crate::status_plugins`'s.

use backcord_core::backcord_discord::{
    media_presence::{self, Server, Source},
    presence_editor::{self, Editing},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::Element;

use super::extras::{Card, Extra, PluginGroup};
use super::{Pref, pref};
use crate::controls::{Kind, action};
use crate::ctx::{Pref as Shown, Request};
use crate::settings::Page;
use crate::{app::Message, ctx::Cx, form, layout::Prefs};

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plugin {
    DeArrow,
    Wellbeing,
    MediaStatus,
    Navidrome,
    RichPresence,
    SoundCloud,
    BetterActivities,
    RpcEditor,
    RpcMirror,
    SpotifyToggle,
    SteamSync,
}

/// A field of a plug-in's settings: its key in `presence_text`, its
/// example, its note, and whether it's a secret drawn as dots.
type Field = (&'static str, &'static str, &'static str, bool);

impl Plugin {
    pub const ALL: [Plugin; 11] = [
        Plugin::DeArrow,
        Plugin::Wellbeing,
        Plugin::MediaStatus,
        Plugin::Navidrome,
        Plugin::RichPresence,
        Plugin::SoundCloud,
        Plugin::BetterActivities,
        Plugin::RpcEditor,
        Plugin::RpcMirror,
        Plugin::SpotifyToggle,
        Plugin::SteamSync,
    ];

    /// Its key in `presence_on`.
    pub fn key(self) -> &'static str {
        match self {
            Plugin::DeArrow => "dearrow",
            Plugin::Wellbeing => "wellbeing",
            Plugin::MediaStatus => "media_status",
            Plugin::Navidrome => "navidrome_rpc",
            Plugin::RichPresence => "rich_presence",
            Plugin::SoundCloud => "soundcloud_rpc",
            Plugin::BetterActivities => "better_activities",
            Plugin::RpcEditor => "rpc_editor",
            Plugin::RpcMirror => "rpc_mirror",
            Plugin::SpotifyToggle => "spotify_activity_toggle",
            Plugin::SteamSync => "steam_status_sync",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Plugin::DeArrow => "DeArrow",
            Plugin::Wellbeing => "Wellbeing",
            Plugin::MediaStatus => "Media Status",
            Plugin::Navidrome => "Navidrome Rich Presence",
            Plugin::RichPresence => "Rich Presence",
            Plugin::SoundCloud => "SoundCloud Rich Presence",
            Plugin::BetterActivities => "Better Activities",
            Plugin::RpcEditor => "RPC Editor",
            Plugin::RpcMirror => "RPC Mirror",
            Plugin::SpotifyToggle => "Spotify Activity Toggle",
            Plugin::SteamSync => "Steam Status Sync",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Plugin::DeArrow => {
                "YouTube links' previews show the title the DeArrow community voted for, less clickbaity than the original. Each video is asked of DeArrow's public API, without a key."
            }
            Plugin::Wellbeing => {
                "A private panel in its settings: how long BACKCORD was open and in front today, the messages you sent and your breaks, with a reminder to take one. Kept only on this PC."
            }
            Plugin::MediaStatus => {
                "Shows what you watch or listen to on your Jellyfin or Plex server as your activity. The key stays on this PC and covers don't show, so your server's address never reaches Discord."
            }
            Plugin::Navidrome => {
                "Shows the song your Navidrome server plays for you as your activity (Listening). The password stays on this PC and only goes to your server."
            }
            Plugin::RichPresence => {
                "Shows as your activity what Audiobookshelf, stats.fm or osu! (through tosu or gosumemory on this PC) say you're playing: fill in those you use."
            }
            Plugin::SoundCloud => {
                "Shows the song the SoundCloud app plays on this PC as your activity (Listening), with a button that finds it on SoundCloud. Windows only."
            }
            Plugin::BetterActivities => {
                "The member list shows an icon beside someone's name for each of their activities (game, music, watching, streaming); its tooltip names it."
            }
            Plugin::RpcEditor => {
                "Changes the activity you show, by its name: its type (Playing, Listening, Watching, Competing), its name, details and state, as your rules say."
            }
            Plugin::RpcMirror => {
                "The game or Rich Presence one of your signed-in accounts shows (Account Windows) shows on the others too, while they show none of their own. Turn it on in each account's window."
            }
            Plugin::SpotifyToggle => {
                "A Spotify button on your account card hides your Spotify song from your activity, or shows it again; your game and custom status stay."
            }
            Plugin::SteamSync => {
                "When your Discord status changes, Steam's follows: Online, Idle as Away, Do Not Disturb and Invisible as Invisible. Steam must be running on this PC."
            }
        }
    }

    /// Its settings, as its dialog shows them.
    pub fn fields(self) -> &'static [Field] {
        match self {
            Plugin::Wellbeing => &[(
                "wellbeing_break_minutes",
                "60",
                "Minutes in front of BACKCORD before it reminds you to take a break; 0 for no reminder.",
                false,
            )],
            Plugin::MediaStatus => &[
                (
                    "jellyfin_url",
                    "http://192.168.1.10:8096",
                    "Jellyfin's address.",
                    false,
                ),
                (
                    "jellyfin_key",
                    "API key",
                    "An API key, from Jellyfin's Dashboard → API Keys.",
                    true,
                ),
                (
                    "jellyfin_user",
                    "Jellyfin username",
                    "Whose playing shows; empty for anyone's.",
                    false,
                ),
                (
                    "plex_url",
                    "http://192.168.1.10:32400",
                    "Plex's address.",
                    false,
                ),
                ("plex_token", "X-Plex-Token", "Your Plex token.", true),
                (
                    "plex_user",
                    "Plex username",
                    "Whose playing shows; empty for anyone's.",
                    false,
                ),
            ],
            Plugin::Navidrome => &[
                (
                    "navidrome_url",
                    "http://192.168.1.10:4533",
                    "Navidrome's address.",
                    false,
                ),
                (
                    "navidrome_user",
                    "Username",
                    "Your Navidrome username.",
                    false,
                ),
                (
                    "navidrome_password",
                    "Password",
                    "Your Navidrome password.",
                    true,
                ),
            ],
            Plugin::RichPresence => &[
                (
                    "abs_url",
                    "http://192.168.1.10:13378",
                    "Audiobookshelf's address.",
                    false,
                ),
                (
                    "abs_token",
                    "API token",
                    "Your API token, from Audiobookshelf's Settings → Users.",
                    true,
                ),
                (
                    "statsfm_user",
                    "stats.fm username",
                    "Your public stats.fm profile; no key needed.",
                    false,
                ),
                (
                    "osu_address",
                    media_presence::OSU_DEFAULT,
                    "tosu's or gosumemory's address on this PC, to show the osu! map you play; empty for none.",
                    false,
                ),
            ],
            Plugin::RpcEditor => &[(
                "rpc_editor_rules",
                "Minecraft | watching | | Building a house; osu! | listening",
                "Rules apart by ;: Name | type | new name | details | state. Type is playing, listening, watching or competing; an empty part stays as it is.",
                false,
            )],
            Plugin::DeArrow
            | Plugin::SoundCloud
            | Plugin::BetterActivities
            | Plugin::RpcMirror
            | Plugin::SpotifyToggle
            | Plugin::SteamSync => &[],
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            Plugin::DeArrow => PluginGroup::Reading,
            Plugin::Wellbeing => PluginGroup::Tools,
            Plugin::BetterActivities => PluginGroup::People,
            _ => PluginGroup::Activity,
        }
    }

    /// Whether it's on in `prefs`.
    pub fn on(self, prefs: &Prefs) -> bool {
        prefs.presence_on.get(self.key()).copied().unwrap_or(false)
    }
}

/// A setting as written.
pub fn text<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs.presence_text.get(key).map_or("", String::as_str)
}

/// Spotify Activity Toggle's choice, kept with the switches: Spotify's song
/// is hidden.
pub const SPOTIFY_HIDDEN: &str = "spotify_hidden";
/// SoundCloud Rich Presence counts browsers' players too.
const SOUNDCLOUD_BROWSERS: &str = "soundcloud_browsers";

/// Whether Spotify's song is hidden now: only while the plug-in is on.
pub fn spotify_hidden(prefs: &Prefs) -> bool {
    Plugin::SpotifyToggle.on(prefs)
        && prefs
            .presence_on
            .get(SPOTIFY_HIDDEN)
            .copied()
            .unwrap_or(false)
}

/// A change to one of them.
#[derive(Clone, Debug)]
pub enum Setting {
    On(Plugin, bool),
    Text(&'static str, String),
    /// A choice kept with the switches, by its key.
    Choice(&'static str, bool),
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    let mut roster = false;
    // A server's address or key goes out once its typing rests
    // (`Typing::Presence`).
    let typing = matches!(setting, Setting::Text(..));
    match setting {
        Setting::On(plugin, on) => {
            prefs.presence_on.insert(plugin.key().to_owned(), on);
            roster = plugin == Plugin::BetterActivities;
            if plugin == Plugin::DeArrow {
                cx.request(Request::Changed(Shown::Rows));
            }
            cx.keep("presence_on", &cx.layout.prefs.presence_on);
        }
        Setting::Choice(key, on) => {
            prefs.presence_on.insert(key.to_owned(), on);
            cx.keep("presence_on", &cx.layout.prefs.presence_on);
        }
        Setting::Text(key, text) => {
            prefs.presence_text.insert(key.to_owned(), text);
            cx.keep("presence_text", &cx.layout.prefs.presence_text);
        }
    }
    if roster {
        cx.request(Request::Changed(Shown::Roster));
    }
    if !typing {
        apply(&cx.layout.prefs);
    }
}

/// The sources Media Rich Presence asks, as `prefs` has them.
pub fn sources(prefs: &Prefs) -> Vec<Source> {
    let server = |url, key, user| Server {
        url: text(prefs, url).trim().to_owned(),
        key: text(prefs, key).to_owned(),
        user: text(prefs, user).trim().to_owned(),
    };
    let mut sources = Vec::new();
    if Plugin::MediaStatus.on(prefs) {
        sources.push(Source::Jellyfin(server(
            "jellyfin_url",
            "jellyfin_key",
            "jellyfin_user",
        )));
        sources.push(Source::Plex(server("plex_url", "plex_token", "plex_user")));
    }
    if Plugin::Navidrome.on(prefs) {
        sources.push(Source::Navidrome(server(
            "navidrome_url",
            "navidrome_password",
            "navidrome_user",
        )));
    }
    if Plugin::RichPresence.on(prefs) {
        sources.push(Source::Audiobookshelf(server(
            "abs_url",
            "abs_token",
            "abs_user",
        )));
        sources.push(Source::StatsFm(
            text(prefs, "statsfm_user").trim().to_owned(),
        ));
        let osu = text(prefs, "osu_address").trim();
        if !osu.is_empty() {
            sources.push(Source::Osu(osu.to_owned()));
        }
    }
    if Plugin::SoundCloud.on(prefs) {
        sources.push(Source::SoundCloud);
    }
    sources
}

/// Hands Discord's side and the core the plug-ins as `prefs` has them.
pub fn apply(prefs: &Prefs) {
    media_presence::set_sources(sources(prefs));
    media_presence::hide_spotify(spotify_hidden(prefs));
    presence_editor::set_editing(Editing {
        edits: if Plugin::RpcEditor.on(prefs) {
            presence_editor::parse_edits(text(prefs, "rpc_editor_rules"))
        } else {
            Vec::new()
        },
        mirror: Plugin::RpcMirror.on(prefs),
    });
    backcord_core::media_sessions::watch(
        Plugin::SoundCloud.on(prefs),
        prefs
            .presence_on
            .get(SOUNDCLOUD_BROWSERS)
            .copied()
            .unwrap_or(false),
    );
    backcord_core::dearrow::set_on(Plugin::DeArrow.on(prefs));
}

impl<'a> Page<'a> {
    /// Their cards.
    pub(super) fn presence_cards(self) -> Vec<Option<Card<'a>>> {
        let prefs = &self.cx.layout.prefs;
        Plugin::ALL
            .iter()
            .map(|plugin| {
                let on = plugin.on(prefs);
                let settings = (!plugin.fields().is_empty() || *plugin == Plugin::SoundCloud)
                    .then_some(Extra::Presence(*plugin));
                self.plugin(
                    tr(plugin.name()),
                    tr(plugin.about()),
                    on,
                    Pref::Presence(Setting::On(*plugin, !on)),
                    settings,
                )
            })
            .collect()
    }

    /// A plug-in's settings, as its dialog shows them.
    pub(super) fn presence_extra(
        self,
        plugin: Plugin,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let mut options = Vec::new();
        if plugin == Plugin::Wellbeing {
            options.push(form::heading(theme, tr("TODAY")));
            for line in crate::status_plugins::wellbeing_lines() {
                options.push(form::note(theme, t(line)));
            }
        }
        for &(key, example, note, secret) in plugin.fields() {
            options.push(
                form::field(theme, key, tr(example), text(prefs, key))
                    .secure(secret)
                    .on_input(move |typed| pref(Pref::Presence(Setting::Text(key, typed))))
                    .into(),
            );
            options.push(form::note(theme, tr(note)));
        }
        if plugin == Plugin::SoundCloud {
            let browsers = prefs
                .presence_on
                .get(SOUNDCLOUD_BROWSERS)
                .copied()
                .unwrap_or(false);
            options.push(
                action(
                    theme,
                    tr(if browsers {
                        "Browsers Count: On"
                    } else {
                        "Browsers Count: Off"
                    }),
                    Kind::Plain,
                    Some(pref(Pref::Presence(Setting::Choice(
                        SOUNDCLOUD_BROWSERS,
                        !browsers,
                    )))),
                )
                .into(),
            );
            options.push(form::note(
                theme,
                tr("On, music playing in a browser shows as SoundCloud too: Windows doesn't say which site plays, so any site's does."),
            ));
        }
        (tr(plugin.name()), tr(plugin.about()), options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_plugin_starts_off_with_a_key_of_its_own() {
        let prefs = Prefs::default();
        for plugin in Plugin::ALL {
            assert!(!plugin.on(&prefs), "{plugin:?}");
        }
        let mut keys: Vec<&str> = Plugin::ALL.iter().map(|plugin| plugin.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), Plugin::ALL.len());
        assert!(sources(&prefs).is_empty());
        assert!(!spotify_hidden(&prefs));
    }

    #[test]
    fn sources_follow_the_switches() {
        let mut prefs = Prefs::default();
        prefs.presence_on.insert("rich_presence".into(), true);
        prefs
            .presence_text
            .insert("statsfm_user".into(), " someone ".into());
        let sources = sources(&prefs);
        assert!(sources.contains(&Source::StatsFm("someone".into())));
        assert!(
            !sources
                .iter()
                .any(|source| matches!(source, Source::Osu(_)))
        );
        prefs.presence_on.insert(SPOTIFY_HIDDEN.into(), true);
        assert!(!spotify_hidden(&prefs), "only while the plug-in is on");
        prefs
            .presence_on
            .insert("spotify_activity_toggle".into(), true);
        assert!(spotify_hidden(&prefs));
    }
}
