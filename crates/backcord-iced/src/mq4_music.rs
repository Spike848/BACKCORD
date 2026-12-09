//! Music Previews (`settings/pages/mq4_plugins.rs`): under a message with
//! a Spotify, Apple Music, Deezer or Tidal link, a button that plays the
//! song's 30-second preview. The preview's address is asked of the
//! link's own service (Tidal has none to give: its song is looked up on
//! Deezer by title), with nothing of the account; the core plays it
//! (`backcord_core::mq4_preview`).

use std::sync::Arc;

use backcord_core::backcord_discord::plugin_fetch;
use backcord_core::chat::ChatMessage;
use backcord_iced_kit::i18n::tr;
use iced::{
    Alignment, Element,
    widget::{button, row, text},
};

use crate::{app::Message, controls, mq4::Event, pictures::Icon};

/// Where a link's preview is found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// A Spotify track or album (`kind`), by id.
    Spotify { kind: &'static str, id: String },
    /// A Deezer track or album, by id.
    Deezer { kind: &'static str, id: String },
    /// An Apple Music song, or an album for its first, in a country's store.
    Apple {
        id: String,
        country: String,
        album: bool,
    },
    /// A Tidal track, by id.
    Tidal { id: String },
}

/// What follows `name` among a path's parts, when it's an id of `digits`
/// or of letters and digits.
fn after<'a>(parts: &[&'a str], name: &str, digits: bool) -> Option<&'a str> {
    let at = parts.iter().position(|part| *part == name)?;
    let id = *parts.get(at + 1)?;
    let fits = |c: char| {
        if digits {
            c.is_ascii_digit()
        } else {
            c.is_ascii_alphanumeric()
        }
    };
    (!id.is_empty() && id.len() <= 32 && id.chars().all(fits)).then_some(id)
}

/// The source of `link`'s preview; none for a link that has none here.
pub fn source(link: &str) -> Option<Source> {
    let rest = link
        .strip_prefix("https://")
        .or_else(|| link.strip_prefix("http://"))?;
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let path = path.split('#').next().unwrap_or(path);
    let mut parts: Vec<&str> = path.split('/').collect();
    let host = parts.remove(0).trim_start_matches("www.");
    let of = |name: &str, digits: bool| after(&parts, name, digits).map(str::to_owned);
    match host {
        "open.spotify.com" => ["track", "album"].into_iter().find_map(|kind| {
            Some(Source::Spotify {
                kind,
                id: of(kind, false)?,
            })
        }),
        "deezer.com" => ["track", "album"].into_iter().find_map(|kind| {
            Some(Source::Deezer {
                kind,
                id: of(kind, true)?,
            })
        }),
        "music.apple.com" => {
            let country = parts
                .first()
                .filter(|part| part.len() == 2 && part.chars().all(|c| c.is_ascii_alphabetic()))
                .map_or("us", |part| *part)
                .to_ascii_lowercase();
            let song = query
                .split('&')
                .find_map(|pair| pair.strip_prefix("i="))
                .filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()))
                .map(str::to_owned)
                .or_else(|| {
                    parts
                        .contains(&"song")
                        .then(|| parts.last().copied())
                        .flatten()
                        .filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()))
                        .map(str::to_owned)
                });
            if let Some(id) = song {
                return Some(Source::Apple {
                    id,
                    country,
                    album: false,
                });
            }
            let id = parts
                .contains(&"album")
                .then(|| parts.last().copied())
                .flatten()
                .filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()))?;
            Some(Source::Apple {
                id: id.to_owned(),
                country,
                album: true,
            })
        }
        "tidal.com" | "listen.tidal.com" => Some(Source::Tidal {
            id: of("track", true)?,
        }),
        _ => None,
    }
}

/// The links of `body` a preview can be asked for, each once.
pub fn links(body: &str) -> Vec<&str> {
    let mut found: Vec<&str> = Vec::new();
    for link in crate::message::tc::song_links(body) {
        if source(link).is_some() && !found.contains(&link) {
            found.push(link);
        }
    }
    found
}

/// A string of JSON at `key`, anywhere in `page`: the first one.
fn quoted_after<'a>(page: &'a str, key: &str) -> Option<&'a str> {
    let rest = &page[page.find(key)? + key.len()..];
    rest.split('"').next()
}

/// A preview's address, which must be a file over HTTPS.
fn preview_address(address: Option<&str>) -> Result<String, String> {
    address
        .map(|address| address.replace("\\/", "/"))
        .filter(|address| address.starts_with("https://"))
        .ok_or_else(|| "This song has no preview.".to_owned())
}

/// The preview's address in Deezer's answer for a track, an album or a
/// search.
pub fn deezer_preview(body: &[u8]) -> Result<String, String> {
    let answer: serde_json::Value =
        serde_json::from_slice(body).map_err(|_| "Deezer's answer couldn't be read.".to_owned())?;
    let found = [
        &answer["preview"],
        &answer["tracks"]["data"][0]["preview"],
        &answer["data"][0]["preview"],
    ]
    .into_iter()
    .find_map(|preview| preview.as_str().filter(|address| !address.is_empty()));
    preview_address(found)
}

/// The preview's address in the iTunes lookup's answer.
pub fn apple_preview(body: &[u8]) -> Result<String, String> {
    let answer: serde_json::Value =
        serde_json::from_slice(body).map_err(|_| "Apple's answer couldn't be read.".to_owned())?;
    let found = answer["results"]
        .as_array()
        .into_iter()
        .flatten()
        .find_map(|result| result["previewUrl"].as_str());
    preview_address(found)
}

/// The preview's address in Spotify's embed page.
pub fn spotify_preview(page: &[u8]) -> Result<String, String> {
    let page = String::from_utf8_lossy(page);
    preview_address(quoted_after(&page, "\"audioPreview\":{\"url\":\""))
}

/// A Tidal page's song and artist, from its title, as words to search.
pub fn tidal_words(page: &[u8]) -> Option<String> {
    let page = String::from_utf8_lossy(page);
    let title = page.split("<title>").nth(1)?.split("</title>").next()?;
    let title = title.strip_suffix(" on TIDAL").unwrap_or(title);
    let words = title
        .replace(" by ", " ")
        .replace("&amp;", "&")
        .replace("&#x27;", "'")
        .replace("&#39;", "'")
        .replace("&quot;", "\"");
    let words = words.trim();
    (!words.is_empty()).then(|| words.to_owned())
}

/// `words` as a query's value in an address.
fn encoded(words: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(words.len());
    for byte in words.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._".contains(&byte) {
            out.push(char::from(byte));
        } else {
            write!(out, "%{byte:02X}").ok();
        }
    }
    out
}

/// Where `source`'s preview is asked first.
pub fn ask_address(source: &Source) -> String {
    match source {
        Source::Spotify { kind, id } => format!("https://open.spotify.com/embed/{kind}/{id}"),
        Source::Deezer { kind, id } => format!("https://api.deezer.com/{kind}/{id}"),
        Source::Apple { id, country, album } => {
            let songs = if *album { "&entity=song&limit=2" } else { "" };
            format!("https://itunes.apple.com/lookup?id={id}&country={country}{songs}")
        }
        Source::Tidal { id } => format!("https://tidal.com/browse/track/{id}"),
    }
}

/// The preview of `link`: found, then downloaded.
pub async fn fetch(link: String) -> Result<Arc<[u8]>, String> {
    let source = source(&link).ok_or("This link has no preview.")?;
    let answer = plugin_fetch::get(ask_address(&source)).await?;
    let address = match source {
        Source::Spotify { .. } => spotify_preview(&answer)?,
        Source::Deezer { .. } => deezer_preview(&answer)?,
        Source::Apple { .. } => apple_preview(&answer)?,
        Source::Tidal { .. } => {
            let words = tidal_words(&answer).ok_or("This song has no preview.")?;
            let found = plugin_fetch::get(format!(
                "https://api.deezer.com/search?q={}&limit=1",
                encoded(&words)
            ))
            .await?;
            deezer_preview(&found)?
        }
    };
    Ok(plugin_fetch::get(address).await?.into())
}

/// The buttons under `message`, one a link with a preview: Play Preview,
/// or Stop Preview for the one playing.
pub fn lines<'a>(ctx: crate::ctx::Ctx<'a>, message: &'a ChatMessage) -> Vec<Element<'a, Message>> {
    let prefs = &ctx.layout.prefs;
    if !crate::settings::mq4_plugins::is_on(prefs, crate::settings::mq4_plugins::Mq4::MusicPreview)
    {
        return Vec::new();
    }
    let theme = ctx.look.theme;
    let said = |key| crate::settings::mq4_plugins::text_of(prefs, key);
    let (playing, loading) = (
        said(crate::mq4::PREVIEW_PLAYING),
        said(crate::mq4::PREVIEW_LOADING),
    );
    links(&message.body)
        .into_iter()
        .map(|link| {
            let (icon, label) = if playing == link {
                (Icon::CircleStop, tr("Stop Preview"))
            } else if loading == link {
                (Icon::Music, tr("Loading preview…"))
            } else {
                (Icon::Play, tr("Play Preview"))
            };
            button(
                row![ctx.look.glyph(icon, 14, theme.link), text(label).size(13)]
                    .spacing(4)
                    .align_y(Alignment::Center),
            )
            .padding(0)
            .on_press(Message::Mq4(Event::PreviewToggle(link.to_owned())))
            .style(controls::ink_style(theme.link, theme.text))
            .into()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_name_where_their_preview_is() {
        let spotify = |kind, id: &str| {
            Some(Source::Spotify {
                kind,
                id: id.into(),
            })
        };
        assert_eq!(
            source("https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT?si=abc"),
            spotify("track", "4cOdK2wGLETKBW3PvgPWqT")
        );
        assert_eq!(
            source("https://open.spotify.com/intl-it/album/2noRn2Aes5aoNVsU6iWThc"),
            spotify("album", "2noRn2Aes5aoNVsU6iWThc")
        );
        assert_eq!(source("https://open.spotify.com/playlist/37i9dQ"), None);
        assert_eq!(
            source("https://www.deezer.com/it/track/3135556"),
            Some(Source::Deezer {
                kind: "track",
                id: "3135556".into()
            })
        );
        assert_eq!(source("https://deezer.com/track/abc"), None);
        let apple = |id: &str, country: &str, album| {
            Some(Source::Apple {
                id: id.into(),
                country: country.into(),
                album,
            })
        };
        assert_eq!(
            source("https://music.apple.com/it/album/discovery/697194953?i=697195462"),
            apple("697195462", "it", false)
        );
        assert_eq!(
            source("https://music.apple.com/us/song/one-more-time/697195462"),
            apple("697195462", "us", false)
        );
        assert_eq!(
            source("https://music.apple.com/album/discovery/697194953"),
            apple("697194953", "us", true)
        );
        assert_eq!(
            source("https://tidal.com/browse/track/1566"),
            Some(Source::Tidal { id: "1566".into() })
        );
        assert_eq!(source("https://tidal.com/browse/album/1565"), None);
        assert_eq!(source("https://example.com/track/1"), None);
        assert_eq!(
            links(
                "a https://open.spotify.com/track/abc b https://soundcloud.com/x/y https://open.spotify.com/track/abc"
            ),
            ["https://open.spotify.com/track/abc"]
        );
        assert_eq!(
            ask_address(&apple("1", "it", true).unwrap()),
            "https://itunes.apple.com/lookup?id=1&country=it&entity=song&limit=2"
        );
    }

    #[test]
    fn the_services_answers_give_the_previews_address() {
        assert_eq!(
            deezer_preview(br#"{"id":1,"preview":"https:\/\/cdnt-preview.dzcdn.net\/a.mp3?x=1"}"#)
                .as_deref(),
            Ok("https://cdnt-preview.dzcdn.net/a.mp3?x=1")
        );
        assert_eq!(
            deezer_preview(br#"{"tracks":{"data":[{"preview":"https://d/a.mp3"}]}}"#).as_deref(),
            Ok("https://d/a.mp3")
        );
        assert_eq!(
            deezer_preview(br#"{"data":[{"preview":"https://d/s.mp3"}]}"#).as_deref(),
            Ok("https://d/s.mp3")
        );
        assert!(deezer_preview(br#"{"id":1,"preview":""}"#).is_err());
        assert!(deezer_preview(b"<html>").is_err());
        assert_eq!(
            apple_preview(
                br#"{"resultCount":2,"results":[{"wrapperType":"collection"},
                {"wrapperType":"track","previewUrl":"https://audio-ssl.itunes.apple.com/a.m4a"}]}"#
            )
            .as_deref(),
            Ok("https://audio-ssl.itunes.apple.com/a.m4a")
        );
        assert!(apple_preview(br#"{"resultCount":0,"results":[]}"#).is_err());
        assert_eq!(
            spotify_preview(br#"<script>{"audioPreview":{"url":"https://p.scdn.co/mp3-preview/40a7"},"x":1}</script>"#)
                .as_deref(),
            Ok("https://p.scdn.co/mp3-preview/40a7")
        );
        assert!(spotify_preview(b"<html></html>").is_err());
        assert!(spotify_preview(br#"{"audioPreview":{"url":"http://plain/x"}}"#).is_err());
        assert_eq!(
            tidal_words(b"<head><title>Crystal (Album Version) by Weather Report on TIDAL</title>")
                .as_deref(),
            Some("Crystal (Album Version) Weather Report")
        );
        assert_eq!(tidal_words(b"<html>"), None);
        assert_eq!(encoded("a b&c"), "a%20b%26c");
    }
}
