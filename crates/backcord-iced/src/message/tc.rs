//! Testcord's plugins for messages in chat that add a line under one:
//! Tone Indicators' meanings, Rich Magnet Links' cards, Song Link's
//! button, Pin Icon and Word Count, and Reply Timestamp's time.

use backcord_core::chat::ChatMessage;
use iced::{
    Alignment, Element, Length, Point,
    widget::{button, column, container, row, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{app::Message, controls, fonts::SEMIBOLD, pictures::Icon};

/// The tone indicators Tone Indicators explains, and what each means.
const TONES: &[(&str, &str)] = &[
    ("j", "joking"),
    ("hj", "half joking"),
    ("s", "sarcastic"),
    ("sarc", "sarcastic"),
    ("srs", "serious"),
    ("nsrs", "not serious"),
    ("gen", "genuine"),
    ("g", "genuine"),
    ("genq", "genuine question"),
    ("pos", "positive"),
    ("neg", "negative"),
    ("p", "platonic"),
    ("r", "romantic"),
    ("lh", "lighthearted"),
    ("nm", "not mad"),
    ("lu", "a little upset"),
    ("nbh", "nobody here"),
    ("nsb", "not subtweeting"),
    ("nay", "not at you"),
    ("ay", "at you"),
    ("nbr", "not being rude"),
    ("ot", "off topic"),
    ("th", "threat"),
    ("cb", "clickbait"),
    ("f", "fake"),
    ("q", "quote"),
    ("l", "lyrics"),
    ("c", "copypasta"),
    ("m", "metaphorically"),
    ("li", "literally"),
    ("rt", "rhetorical"),
    ("rh", "rhetorical"),
    ("t", "teasing"),
    ("ij", "inside joke"),
    ("hyp", "hyperbole"),
    ("e", "excited"),
    ("ref", "reference"),
    ("ex", "exaggeration"),
    ("pc", "playful/platonic crush"),
    ("info", "information"),
    ("npa", "not passive aggressive"),
    ("pa", "passive aggressive"),
    ("unin", "unintentional"),
    ("unre", "unrelated"),
];

/// The tone indicators written in `body`, each once, in order, with what
/// they mean: a `/` and its letters as a word of their own.
pub fn tones(body: &str) -> Vec<(&'static str, &'static str)> {
    let mut found: Vec<(&'static str, &'static str)> = Vec::new();
    for word in body.split_whitespace() {
        let word = word.trim_end_matches(['.', ',', '!', '?', ')', ']']);
        let Some(tag) = word.strip_prefix('/') else {
            continue;
        };
        let tag = tag.to_lowercase();
        if let Some(&(known, meaning)) = TONES.iter().find(|(known, _)| *known == tag)
            && !found.iter().any(|(seen, _)| *seen == known)
        {
            found.push((known, meaning));
        }
    }
    found
}

/// The web or magnet addresses written in `body`, as words.
fn addresses(body: &str) -> impl Iterator<Item = &str> {
    body.split_whitespace()
        .map(|word| word.trim_matches(['<', '>', '(', ')', '[', ']', '"', '\'', ',']))
}

/// A magnet link Rich Magnet Links shows as a card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Magnet {
    pub link: String,
    pub name: String,
    /// Its size in bytes, when it says.
    pub size: Option<u64>,
    pub hash: String,
}

/// The most cards or buttons one message's links make here: a message of
/// bare "magnet:?x" would be hundreds of cards tall.
const MOST: usize = 10;

/// The first [`MOST`] magnet links in `body`.
pub fn magnets(body: &str) -> Vec<Magnet> {
    addresses(body)
        .filter(|word| {
            word.len() > 8
                && word
                    .get(..8)
                    .is_some_and(|scheme| scheme.eq_ignore_ascii_case("magnet:?"))
        })
        .take(MOST)
        .map(|link| {
            let mut name = String::new();
            let mut size = None;
            let mut hash = String::new();
            for pair in link[8..].split('&') {
                let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
                match key {
                    "dn" => name = decoded(value),
                    "xl" => size = value.parse().ok(),
                    "xt" => {
                        hash = value.rsplit(':').next().unwrap_or_default().to_lowercase();
                    }
                    _ => {}
                }
            }
            Magnet {
                link: link.to_owned(),
                name,
                size,
                hash,
            }
        })
        .collect()
}

/// `value` with its `+` as spaces and its `%xx` decoded.
fn decoded(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'+' => out.push(b' '),
            // The two digits are read as bytes: a slice of `value` could
            // cut through a character written after the `%`.
            b'%' if at + 2 < bytes.len()
                && bytes[at + 1].is_ascii_hexdigit()
                && bytes[at + 2].is_ascii_hexdigit() =>
            {
                out.push(hex_digit(bytes[at + 1]) * 16 + hex_digit(bytes[at + 2]));
                at += 2;
            }
            byte => out.push(byte),
        }
        at += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The value of the hex digit `digit`, which is one.
fn hex_digit(digit: u8) -> u8 {
    match digit {
        b'0'..=b'9' => digit - b'0',
        _ => (digit | 0x20) - b'a' + 10,
    }
}

/// `bytes` as a person reads it: `1.4 GB`.
pub fn size_words(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit + 1 < UNITS.len() {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}

/// The music links in `body` Song Link offers other services for.
pub fn song_links(body: &str) -> Vec<&str> {
    const SITES: [&str; 7] = [
        "open.spotify.com/track/",
        "open.spotify.com/album/",
        "music.apple.com/",
        "music.youtube.com/watch",
        "deezer.com/",
        "tidal.com/",
        "soundcloud.com/",
    ];
    let mut found: Vec<&str> = addresses(body)
        .filter(|word| word.starts_with("https://") || word.starts_with("http://"))
        .filter(|word| {
            let plain = unlocalized(word);
            SITES.iter().any(|site| plain.contains(site)) && !word.contains("song.link/")
        })
        .collect();
    found.dedup();
    found.truncate(MOST);
    found
}

/// A Spotify link without the language its web player writes in it
/// (`open.spotify.com/intl-it/track/…`); any other as it is.
fn unlocalized(link: &str) -> String {
    match link.split_once("open.spotify.com/intl-") {
        Some((head, rest)) => match rest.split_once('/') {
            Some((_, path)) => format!("{head}open.spotify.com/{path}"),
            None => link.to_owned(),
        },
        None => link.to_owned(),
    }
}

/// How many words `body` has.
pub fn word_count(body: &str) -> usize {
    body.split_whitespace()
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .count()
}

/// When the Discord message `item` was sent, in Unix seconds, from its id.
pub fn sent_of(item: &str) -> Option<u64> {
    let id = backcord_core::discord::item_order(item)?;
    Some(((id >> 22) + 1_420_070_400_000) / 1000)
}

/// The lines these plugins add under a message, as Settings has them on.
pub fn under<'a>(ctx: crate::ctx::Ctx<'a>, message: &'a ChatMessage) -> Vec<Element<'a, Message>> {
    let prefs = &ctx.layout.prefs;
    let theme = ctx.look.theme;
    let mut lines: Vec<Element<'a, Message>> = Vec::new();
    if message.notice.is_some() || message.deleted {
        return lines;
    }
    if prefs.tone_indicators.unwrap_or(false) {
        let found = tones(&message.body);
        if !found.is_empty() {
            let words = found
                .iter()
                .map(|(tag, meaning)| format!("/{tag}: {}", backcord_iced_kit::i18n::tr(meaning)))
                .collect::<Vec<_>>()
                .join(" · ");
            lines.push(text(words).size(12).color(theme.muted).into());
        }
    }
    // Invisible Chat: a message hiding one shows Decrypt.
    if let Some(line) = crate::look_more::invisible_line(ctx, &message.item, &message.body) {
        lines.push(line);
    }
    if prefs.magnet_cards.unwrap_or(false) {
        for magnet in magnets(&message.body) {
            lines.push(magnet_card(ctx, magnet));
        }
    }
    if prefs.song_link.unwrap_or(false) {
        for link in song_links(&message.body) {
            lines.push(
                button(
                    row![
                        ctx.look.glyph(Icon::Link, 14, theme.link),
                        text(backcord_iced_kit::i18n::tr("Open on song.link")).size(13)
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                )
                .padding(0)
                .on_press(Message::Link(
                    format!("https://song.link/{}", unlocalized(link)),
                    Point::ORIGIN,
                ))
                .style(controls::ink_style(theme.link, theme.text))
                .by_keys(backcord_iced_kit::i18n::tr("Open on song.link"), theme.text),
            );
        }
    }
    // Music Previews: a button a link with a preview.
    lines.extend(crate::music_previews::lines(ctx, message));
    let mut meta = row![].spacing(8).align_y(Alignment::Center);
    let mut any = false;
    if prefs.pin_icon.unwrap_or(false) && message.pinned {
        meta = meta.push(
            row![
                ctx.look.glyph(Icon::Pin, 12, theme.muted),
                text(backcord_iced_kit::i18n::tr("Pinned"))
                    .size(10)
                    .color(theme.muted)
            ]
            .spacing(2)
            .align_y(Alignment::Center),
        );
        any = true;
    }
    if prefs.word_count.unwrap_or(false) {
        let count = word_count(&message.body);
        if count > 0 {
            let words = if count == 1 {
                backcord_iced_kit::i18n::tr("1 word").to_owned()
            } else {
                backcord_iced_kit::i18n::tr("{n} words").replace("{n}", &count.to_string())
            };
            meta = meta.push(text(words).size(10).color(theme.muted));
            any = true;
        }
    }
    if any {
        lines.push(meta.into());
    }
    lines
}

/// Rich Magnet Links' card: the torrent's name, its size and hash, Copy
/// and Open.
fn magnet_card<'a>(ctx: crate::ctx::Ctx<'a>, magnet: Magnet) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let name = if magnet.name.is_empty() {
        backcord_iced_kit::i18n::tr("Magnet link").to_owned()
    } else {
        magnet.name.clone()
    };
    let mut about = Vec::new();
    if let Some(size) = magnet.size {
        about.push(size_words(size));
    }
    if !magnet.hash.is_empty() {
        about.push(magnet.hash.clone());
    }
    let link_button = |label: &'static str, link: String| {
        button(text(backcord_iced_kit::i18n::tr(label)).size(13))
            .padding(0)
            .on_press(Message::Link(link, Point::ORIGIN))
            .style(controls::ink_style(theme.link, theme.text))
            .by_keys(backcord_iced_kit::i18n::tr(label), theme.text)
    };
    let (ground, edge) = (theme.raised, theme.edge);
    container(
        row![
            ctx.look.glyph(Icon::Download, 24, theme.muted),
            column![
                text(name)
                    .size(14)
                    .font(SEMIBOLD)
                    .color(theme.text)
                    .wrapping(text::Wrapping::WordOrGlyph),
                text(about.join(" · "))
                    .size(11)
                    .color(theme.muted)
                    .wrapping(text::Wrapping::WordOrGlyph),
                row![
                    link_button(
                        "Copy",
                        format!("{}{}", crate::links::COPY_LINK, magnet.link)
                    ),
                    link_button("Open", magnet.link),
                ]
                .spacing(12),
            ]
            .spacing(2)
            .width(Length::Fill),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding(10)
    .max_width(432)
    .style(move |_| crate::style::outlined(ground, edge, 8.0))
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tone_indicators_are_found_once_each() {
        assert_eq!(
            tones("ok /srs and /J. again /srs, http://a/b"),
            vec![("srs", "serious"), ("j", "joking")]
        );
        assert!(tones("a/b /notatag").is_empty());
    }

    #[test]
    fn magnet_links_give_their_name_size_and_hash() {
        let found = magnets("get <magnet:?xt=urn:btih:ABC123&dn=My+File%20v2&xl=1536> now");
        assert_eq!(
            found,
            vec![Magnet {
                link: "magnet:?xt=urn:btih:ABC123&dn=My+File%20v2&xl=1536".into(),
                name: "My File v2".into(),
                size: Some(1536),
                hash: "abc123".into(),
            }]
        );
        assert_eq!(size_words(1536), "1.5 KB");
        assert_eq!(size_words(12), "12 B");
    }

    #[test]
    fn magnet_parsing_survives_characters_past_ascii() {
        // A word whose 8th byte is inside an emoji, and a `%` before
        // an accented letter, used to panic the view.
        assert!(magnets("hahahah😂 magnet:é").is_empty());
        assert_eq!(magnets(&"magnet:?x ".repeat(400)).len(), MOST);
        let found = magnets("magnet:?dn=50%sé%4a&xt=urn:btih:X");
        assert_eq!(found[0].name, "50%séJ");
        assert_eq!(decoded("%zz%4"), "%zz%4");
    }

    #[test]
    fn music_links_are_offered_but_not_song_links_own() {
        assert_eq!(
            song_links("https://open.spotify.com/track/x https://song.link/y https://example.com"),
            vec!["https://open.spotify.com/track/x"]
        );
        // The web player's, with its language.
        let italian = "https://open.spotify.com/intl-it/track/x";
        assert_eq!(song_links(italian), vec![italian]);
        assert_eq!(unlocalized(italian), "https://open.spotify.com/track/x");
    }

    #[test]
    fn words_are_counted_without_lone_marks() {
        assert_eq!(word_count("Hello there - friend!"), 3);
        assert_eq!(word_count(""), 0);
    }

    #[test]
    fn colour_codes_get_a_swatch_and_links_a_highlight() {
        let mut body = crate::markdown::parse("red #ff0000 here", &[], 0, "x", |_| false);
        crate::markdown::swatch_colors(&mut body);
        assert!(
            body.plain().contains("#ff0000\u{2009}\u{25a0} here"),
            "{}",
            body.plain()
        );
    }

    #[test]
    fn a_reply_time_comes_from_its_id() {
        // Discord's epoch, 2015-01-01, is id 0.
        assert_eq!(sent_of("d:0"), Some(1_420_070_400));
        assert_eq!(sent_of("m:x"), None);
    }
}
