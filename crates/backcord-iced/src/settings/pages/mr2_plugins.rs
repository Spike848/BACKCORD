//! Four plugins other clients have, in Plugins: Hide My Eyes, Share to a
//! Browser, YouTube Ad Block and Page Preview (`mr2.rs` and the core's
//! `mr2_*` modules do their work). Each is off unless turned on. Their
//! switches and settings are kept in `layout.json` as `mr2_on` and
//! `mr2_text`, by key; what's only for the moment (a key starting with
//! `~`) isn't kept.

use backcord_core::{backcord_discord::kept_secrets, mr2_eyes, mr2_webshare, mr2_youtube};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Element,
    widget::{row, text},
};

use super::extras::{Card, Extra, PluginGroup};
use super::{Pref, pref};
use crate::controls::{Kind, action};
use crate::settings::Page;
use crate::{
    app::Message,
    ctx::Cx,
    form,
    layout::Prefs,
    mr2::{self, Event},
};

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mr2 {
    HideEyes,
    BrowserShare,
    YoutubeAdBlock,
    PagePreview,
}

impl Mr2 {
    pub const ALL: [Mr2; 4] = [
        Mr2::HideEyes,
        Mr2::BrowserShare,
        Mr2::YoutubeAdBlock,
        Mr2::PagePreview,
    ];

    /// Its key in `mr2_on`.
    pub fn key(self) -> &'static str {
        match self {
            Mr2::HideEyes => "hide_eyes",
            Mr2::BrowserShare => "browser_share",
            Mr2::YoutubeAdBlock => "youtube_ad_block",
            Mr2::PagePreview => "page_preview",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Mr2::HideEyes => "Hide My Eyes",
            Mr2::BrowserShare => "Share to a Browser",
            Mr2::YoutubeAdBlock => "YouTube Ad Block",
            Mr2::PagePreview => "Page Preview",
        }
    }

    /// What it does.
    pub fn about(self) -> &'static str {
        match self {
            Mr2::HideEyes => {
                "Finds your face in each picture of your camera, on this PC, and covers your eyes with noise before anyone sees it; with no face in view, a mark or a picture of your choice shows instead."
            }
            Mr2::BrowserShare => {
                "While you share your screen with Go Live, up to three people can also watch it in Chrome, Edge or Firefox from a link, with no account: on your network, or from outside with a port forwarded."
            }
            Mr2::YoutubeAdBlock => {
                "Takes the ads out of YouTube's player in messages and Watch Together, and plays a video YouTube keeps out of other sites' players on Invidious, or else in the browser."
            }
            Mr2::PagePreview => {
                "Adds Preview Page under a message's links and HTML files: the page's title, picture, description and first paragraphs as a card, read without cookies and never running its scripts."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            Mr2::HideEyes => PluginGroup::Voice,
            Mr2::BrowserShare => PluginGroup::Streams,
            Mr2::YoutubeAdBlock => PluginGroup::Media,
            Mr2::PagePreview => PluginGroup::Reading,
        }
    }
}

/// Whether `plugin` is on.
pub fn is_on(prefs: &Prefs, plugin: Mr2) -> bool {
    prefs.mr2_on.get(plugin.key()).copied().unwrap_or(false)
}

/// A setting as written.
pub fn text_of<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs.mr2_text.get(key).map_or("", String::as_str)
}

/// Hide My Eyes' picture with no face.
pub const EYES_PICTURE: &str = "eyes_picture";
/// Share to a Browser's port, the link's key, its password and its
/// pictures each second.
pub const SHARE_PORT: &str = "share_port";
pub const SHARE_KEY: &str = "share_key";
pub const SHARE_PASSWORD: &str = "share_password";
pub const SHARE_FPS: &str = "share_fps";

/// A setting changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(Mr2, bool),
    Text(&'static str, String),
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::On(plugin, on) => {
            prefs.mr2_on.insert(plugin.key().to_owned(), on);
            // A link of its own, made the first time it's turned on.
            if plugin == Mr2::BrowserShare && on && text_of(prefs, SHARE_KEY).is_empty() {
                prefs
                    .mr2_text
                    .insert(SHARE_KEY.to_owned(), mr2_webshare::new_key());
                keep_text(cx.client.root(), &cx.layout.prefs);
            }
            cx.keep("mr2_on", &cx.layout.prefs.mr2_on);
        }
        Setting::Text(key, written) => {
            prefs.mr2_text.insert(key.to_owned(), written);
            if !key.starts_with('~') {
                keep_text(cx.client.root(), &cx.layout.prefs);
            }
        }
    }
    apply(&mut cx.layout.prefs);
}

/// Hands the core what they decide, as prefs keeps them: at the start and
/// after each change. What it says of the picture chosen goes in
/// [`mr2::EYES_SAID`].
pub fn apply(prefs: &mut Prefs) {
    let eyes = is_on(prefs, Mr2::HideEyes);
    mr2_eyes::set(eyes);
    let picture = text_of(prefs, EYES_PICTURE)
        .trim()
        .trim_matches('"')
        .to_owned();
    let chosen = (eyes && !picture.is_empty()).then(|| std::path::Path::new(&picture));
    let said = match mr2_eyes::set_picture(chosen) {
        Ok(()) => String::new(),
        Err(error) => t(error),
    };
    prefs.mr2_text.insert(mr2::EYES_SAID.to_owned(), said);
    mr2_youtube::set(is_on(prefs, Mr2::YoutubeAdBlock));
    // The server goes with the main window's shares alone.
    let share = is_on(prefs, Mr2::BrowserShare) && !crate::chatwin::is_child();
    mr2_webshare::set(share.then(|| share_config(prefs)).flatten());
}

/// Share to a Browser's configuration as written; none without a key, with
/// a key or password that didn't open, or with a port that isn't one.
pub fn share_config(prefs: &Prefs) -> Option<mr2_webshare::Config> {
    let key = text_of(prefs, SHARE_KEY).trim();
    let password = text_of(prefs, SHARE_PASSWORD);
    // One that didn't open is what a copy of the settings' file says.
    if key.is_empty() || [key, password].into_iter().any(kept_secrets::is_sealed) {
        return None;
    }
    let port = match text_of(prefs, SHARE_PORT).trim() {
        "" => mr2_webshare::DEFAULT_PORT,
        port => port.parse::<u16>().ok().filter(|port| *port > 0)?,
    };
    let fps = text_of(prefs, SHARE_FPS)
        .trim()
        .parse::<u32>()
        .map_or(10, |fps| fps.clamp(1, 30));
    Some(mr2_webshare::Config {
        port,
        key: key.to_owned(),
        password: password.to_owned(),
        fps,
    })
}

/// The link to give, on this PC's network address.
pub fn share_link(prefs: &Prefs) -> Option<String> {
    let config = share_config(prefs)?;
    let host =
        mr2_webshare::lan_address().map_or_else(|| "localhost".to_owned(), |ip| ip.to_string());
    Some(config.link(&host))
}

/// Keeps `mr2_text` but what's only for the moment.
pub fn keep_text(root: &std::path::Path, prefs: &Prefs) {
    let kept: std::collections::BTreeMap<&String, &String> = prefs
        .mr2_text
        .iter()
        .filter(|(key, _)| !key.starts_with('~'))
        .collect();
    crate::layout::store(root, "mr2_text", kept);
}

/// A field of a dialog: its key in `mr2_text`, what it shows empty.
fn field<'a>(
    theme: &crate::theme::Theme,
    prefs: &'a Prefs,
    key: &'static str,
    example: &'a str,
) -> iced::widget::TextInput<'a, Message> {
    form::field(theme, key, example, text_of(prefs, key))
        .on_input(move |typed| pref(Pref::Mr2(Setting::Text(key, typed))))
}

impl<'a> Page<'a> {
    /// Their cards.
    pub(super) fn mr2_cards(self) -> Vec<Option<Card<'a>>> {
        let prefs = &self.cx.layout.prefs;
        Mr2::ALL
            .iter()
            .map(|plugin| {
                let on = is_on(prefs, *plugin);
                self.plugin(
                    tr(plugin.name()),
                    tr(plugin.about()),
                    on,
                    Pref::Mr2(Setting::On(*plugin, !on)),
                    Some(Extra::Mr2(*plugin)),
                )
            })
            .collect()
    }

    /// One's settings, as its dialog shows them.
    pub(super) fn mr2_extra(
        self,
        plugin: Mr2,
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
            Mr2::HideEyes => {
                options.push(form::heading(theme, tr("WITH NO FACE IN VIEW")));
                options.push(
                    field(
                        theme,
                        prefs,
                        EYES_PICTURE,
                        tr("Path to a picture (empty: BACKCORD's mark)"),
                    )
                    .into(),
                );
                let said = text_of(prefs, mr2::EYES_SAID);
                if !said.is_empty() {
                    options.push(small(said.to_owned()));
                }
                options.push(form::note(
                    theme,
                    tr("Faces are found on this PC, on a smaller grey copy of each picture, with pico's face finder; nothing leaves it. It covers the camera in calls and a camera shared with Go Live, and your own preview shows it too. A face turned well away, in the dark or very far off may not be found: then the mark shows, so your room doesn't either."),
                ));
            }
            Mr2::BrowserShare => {
                options.push(form::heading(theme, tr("LINK")));
                match share_link(prefs) {
                    Some(link) => {
                        options.push(text(link.clone()).size(14).color(theme.text).into());
                        options.push(
                            row![
                                action(
                                    theme,
                                    tr("Copy Link"),
                                    Kind::Primary,
                                    on.then(|| Message::Mr2(Event::Copy(link))),
                                ),
                                action(
                                    theme,
                                    tr("New Link"),
                                    Kind::Plain,
                                    on.then_some(Message::Mr2(Event::NewKey)),
                                ),
                            ]
                            .spacing(10)
                            .into(),
                        );
                    }
                    None if on => {
                        options.push(small(
                            tr("The port isn't a number from 1 to 65535.").to_owned(),
                        ));
                    }
                    None => {}
                }
                options.push(form::heading(theme, tr("PASSWORD")));
                options.push(
                    field(
                        theme,
                        prefs,
                        SHARE_PASSWORD,
                        tr("Asked by the browser (empty: the link is enough)"),
                    )
                    .secure(true)
                    .into(),
                );
                options.push(form::heading(theme, tr("SERVER")));
                options.push(field(theme, prefs, SHARE_PORT, tr("Port (empty: 8787)")).into());
                options.push(
                    field(
                        theme,
                        prefs,
                        SHARE_FPS,
                        tr("Pictures each second (empty: 10)"),
                    )
                    .into(),
                );
                options.push(form::note(
                    theme,
                    tr("The link works while you share with Go Live, for up to three people at once, at up to 1280×720 as a picture that keeps changing (Motion JPEG), without sound. It's plain HTTP: on the same network, or from the internet with the port forwarded on your router to this PC. Windows may ask to let BACKCORD through its firewall the first time. Anyone with the link (and the password) can watch: New Link stops the old one working. Changes take effect at the next share."),
                ));
                options.push(form::note(
                    theme,
                    tr("Nothing is encrypted on the way: someone on the same Wi-Fi, or between the two of you, could see the picture, the link and the password. Don't use a password you have elsewhere."),
                ));
            }
            Mr2::YoutubeAdBlock => {
                options.push(form::note(
                    theme,
                    tr("Works on YouTube's embedded player as BACKCORD plays it in a message's card and as Watch Together shows it, on Windows' web view: the ads are taken out of the player's answers, their requests answered with nothing, and an ad that still plays is muted and skipped. When YouTube says a video can't play outside its site, it plays on an Invidious instance, or else opens in the browser. YouTube changes its player often, so an ad may slip through now and then. Takes effect from the next video."),
                ));
            }
            Mr2::PagePreview => {
                options.push(form::note(
                    theme,
                    tr("BACKCORD can't show a live web page, so it reads one: Preview Page under a link fetches the page once, over HTTPS, with no cookies or account, and shows its title, site, picture, description and first paragraphs. Its scripts, styles and frames are never run. The site sees your IP address, as it would if you opened the link."),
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
        let mut keys: Vec<&str> = Mr2::ALL.iter().map(|plugin| plugin.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), Mr2::ALL.len());
        for plugin in Mr2::ALL {
            assert!(!is_on(&prefs, plugin), "{plugin:?} starts off");
            prefs.mr2_on.insert(plugin.key().to_owned(), true);
            assert!(is_on(&prefs, plugin));
        }
    }

    #[test]
    fn the_share_needs_a_key_and_a_port() {
        let mut prefs = Prefs::default();
        assert_eq!(share_config(&prefs), None);
        prefs.mr2_text.insert(SHARE_KEY.into(), "k".into());
        let config = share_config(&prefs).unwrap();
        assert_eq!((config.port, config.fps), (mr2_webshare::DEFAULT_PORT, 10));
        // A password from another computer, which didn't open.
        prefs
            .mr2_text
            .insert(SHARE_PASSWORD.into(), "bck-sealed-1:AAAA".into());
        assert_eq!(share_config(&prefs), None);
        prefs.mr2_text.remove(SHARE_PASSWORD);
        prefs.mr2_text.insert(SHARE_PORT.into(), "9000".into());
        prefs.mr2_text.insert(SHARE_FPS.into(), "99".into());
        let config = share_config(&prefs).unwrap();
        assert_eq!((config.port, config.fps), (9000, 30));
        prefs.mr2_text.insert(SHARE_PORT.into(), "0".into());
        assert_eq!(share_config(&prefs), None);
        prefs.mr2_text.insert(SHARE_PORT.into(), "x".into());
        assert_eq!(share_config(&prefs), None);
    }
}
