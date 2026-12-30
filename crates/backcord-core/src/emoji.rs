//! Emoji as the window names and finds them: the `:name` word being typed
//! and what it suggests, a custom emoji's key and what it puts in a message,
//! a reaction's shortcode, and the names Discord's settings keep favourite
//! and used emoji by ([`discord_key`], [`discord_name`]), from Discord's own
//! table where it differs from GitHub's shortcodes ([`names`]).
//!
//! What draws an emoji is the client's: the functions that list emoji take
//! whether one can be drawn.

use std::collections::HashMap;

use crate::chat::CustomEmoji;

pub mod card;
pub mod names;
pub mod table;

use table as emojis;

/// Windows 11 and the Noto Color Emoji builds BACKCORD is tested with draw Unicode
/// 15.0; newer emoji would show as empty boxes.
pub const NEWEST: emojis::UnicodeVersion = emojis::UnicodeVersion::new(15, 0);

/// A custom emoji this account may use, as Discord's lists hold it, its name
/// without colons: what typing a `:name` looks through on each key, so
/// nothing of it is copied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Usable<'a> {
    pub name: &'a str,
    pub id: &'a str,
    pub animated: bool,
    /// The name of the server it's from.
    pub server: &'a str,
}

/// A custom emoji's reaction key, Discord's `name:id`.
pub fn custom_key(emoji: &CustomEmoji) -> String {
    format!("{}:{}", emoji.text.trim_matches(':'), emoji.id)
}

/// What an emoji puts in the composer: the emoji itself, or a custom emoji's
/// `:name:`, which goes out in Discord's form; see `crate::chat::wire_emoji`.
pub fn composer_text(key: &str) -> String {
    match key.split_once(':') {
        Some((name, _)) => format!(":{name}:"),
        None => key.to_owned(),
    }
}

/// A custom emoji in Discord's form, `<:name:id>` or `<a:name:id>`, which
/// names exactly it among those of one name; a field shows it as its
/// picture (`backcord_iced_kit::field_emoji`). The `~1` a message tells
/// another of one name by isn't its name.
pub fn tag(emoji: &CustomEmoji) -> String {
    tag_of(emoji.text.trim_matches(':'), &emoji.id, emoji.animated)
}

/// [`tag`], from an emoji's name without colons, its id and whether it moves.
fn tag_of(name: &str, id: &str, animated: bool) -> String {
    let animated = if animated { "a" } else { "" };
    let name = name.split_once('~').map_or(name, |(name, _)| name);
    format!("<{animated}:{name}:{id}>")
}

/// `text` with what `emoji` gives for each `:name:` in it, outside code,
/// web addresses, masked links and tags already in Discord's form.
pub fn replaced(text: &str, emoji: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(next) = text[at..].chars().next() {
        let kept = match next {
            '<' => tag_length(&text[at..]).map(|length| at + length),
            '[' => crate::links::masked_link(text, at)
                .filter(|link| link.links(text))
                .map(|link| link.end),
            _ => crate::links::as_written(text, at),
        };
        if let Some(end) = kept {
            out.push_str(&text[at..end]);
            at = end;
            continue;
        }
        if next == ':'
            && let Some(length) = text[at + 1..]
                .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-')))
            && text[at + 1 + length..].starts_with(':')
            && let Some(emoji) = emoji(&text[at + 1..at + 1 + length])
        {
            out.push_str(&emoji);
            at += length + 2;
            continue;
        }
        out.push(next);
        at += next.len_utf8();
    }
    out
}

/// How long the custom emoji's tag at the start of `text` is, `<:name:id>`
/// or `<a:name:id>`.
pub fn tag_length(text: &str) -> Option<usize> {
    let inner = &text[..text.find('>')?];
    let (name, id) = inner
        .strip_prefix("<a:")
        .or_else(|| inner.strip_prefix("<:"))?
        .split_once(':')?;
    (!name.is_empty()
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !id.is_empty()
        && id.bytes().all(|b| b.is_ascii_digit()))
    .then_some(inner.len() + 1)
}

/// `text` with each Unicode emoji written by its name, such as `:sob:`, as
/// the emoji, as Discord's composer sends one.
pub fn unicode(text: &str) -> String {
    let none = HashMap::new();
    replaced(text, |name| {
        discord_key(name, &none).map(|(emoji, _)| emoji)
    })
}

/// `text` with the `:name:` that ends at `caret`, if it names one of
/// `custom`'s emoji, as that emoji's [`tag`], and the caret after it: what
/// typing the closing colon does, as in Discord's field; in code it stays as
/// typed. `custom` is looked through only once the text alone allows it: any
/// colon typed asks.
pub fn typed<'a>(
    text: &str,
    caret: usize,
    custom: impl IntoIterator<Item = Usable<'a>>,
) -> Option<(String, usize)> {
    let before = text.get(..caret)?.strip_suffix(':')?;
    let colon = before.rfind(':')?;
    let name = &before[colon + 1..];
    let starts_word = before[..colon]
        .chars()
        .next_back()
        .is_none_or(|previous| !(previous.is_ascii_alphanumeric() || "<:`_".contains(previous)));
    if !starts_word || name.len() < MIN_QUERY || in_code(text, colon) {
        return None;
    }
    let emoji = custom.into_iter().find(|emoji| emoji.name == name)?;
    let tag = tag_of(emoji.name, emoji.id, emoji.animated);
    let text = format!("{}{tag}{}", &text[..colon], &text[caret..]);
    Some((text, colon + tag.len()))
}

/// Whether the byte `at` of `text` is in code, that whose closing backtick
/// isn't written yet included: a fence, or a backtick on the same line that
/// starts a word, so the one of "it`s" opens none.
fn in_code(text: &str, at: usize) -> bool {
    let mut from = 0;
    for code in crate::blocks::code_ranges(text) {
        if code.contains(&at) {
            return true;
        }
        if code.end <= at {
            from = code.end;
        }
    }
    let bytes = text.as_bytes();
    while from < at {
        match bytes[from] {
            b'`' => {
                let run = bytes[from..]
                    .iter()
                    .take_while(|&&byte| byte == b'`')
                    .count();
                let opens = !text[..from]
                    .chars()
                    .next_back()
                    .is_some_and(char::is_alphanumeric);
                if run >= 3 || (opens && !text[from..at].contains('\n')) {
                    return true;
                }
                from += run;
            }
            b'\\' => from += 2,
            _ => from += 1,
        }
    }
    false
}

/// An emoji's name as a picker shows it: "Thumbs up", or a custom one's
/// `:name:`.
pub fn title(key: &str) -> String {
    if let Some((name, id)) = key.split_once(':')
        && !name.is_empty()
        && id.bytes().all(|byte| byte.is_ascii_digit())
    {
        return format!(":{name}:");
    }
    let name = emojis::get(key).map_or(key, emojis::Emoji::name);
    let mut chars = name.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// A reaction's emoji as Discord's client names it: `:name:` for a custom
/// one, whose key is already that, and the first shortcode of a Unicode one
/// that's a word, such as `:thumbsup:` rather than `:+1:`; the emoji itself
/// without one.
pub fn shortcode(key: &str) -> String {
    if key.starts_with(':') && key.ends_with(':') && key.len() > 2 {
        return key.to_owned();
    }
    let codes = || {
        emojis::get(key)
            .into_iter()
            .flat_map(emojis::Emoji::shortcodes)
    };
    codes()
        .find(|code| code.starts_with(|c: char| c.is_ascii_alphanumeric()))
        .or_else(|| codes().next())
        .map_or_else(|| key.to_owned(), |code| format!(":{code}:"))
}

/// Emoji names shorter than this aren't looked up while typing, as on Discord.
const MIN_QUERY: usize = 2;
const MAX_QUERY: usize = 32;

/// The `:name` word ending at `cursor`, a byte offset into `text`: where its
/// `:` is, and the name so far, of at least two letters.
pub fn query(text: &str, cursor: usize) -> Option<(usize, &str)> {
    let before = text.get(..cursor)?;
    let colon = before.rfind(':')?;
    let query = &before[colon + 1..];
    let starts_word = before[..colon]
        .chars()
        .next_back()
        .is_none_or(|previous| previous.is_whitespace() || "([{\"'".contains(previous));
    let name = |c: char| c.is_ascii_alphanumeric() || "_+-".contains(c);
    (starts_word && (MIN_QUERY..=MAX_QUERY).contains(&query.len()) && query.chars().all(name))
        .then_some((colon, query))
}

/// An emoji a list offers: its key (the emoji, or a custom one's `name:id`)
/// and the name it's offered by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub key: String,
    pub name: String,
}

/// What a `:name` suggests: the emoji, and for a custom one where it's from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggested<'a> {
    pub found: Found,
    pub custom: Option<Usable<'a>>,
}

/// How well an emoji's `name` matches `query`, which is in lower case: 0 for
/// the name itself, 1 for one that starts with it, 2 for one that holds it.
/// Plain ASCII, nearly every name, is compared where it is: a key typed asks
/// of every server's emoji.
fn rank(name: &str, query: &str) -> Option<u8> {
    if !name.is_ascii() {
        let lower = name.to_lowercase();
        return if lower == query {
            Some(0)
        } else if lower.starts_with(query) {
            Some(1)
        } else {
            lower.contains(query).then_some(2)
        };
    }
    let (name, query) = (name.as_bytes(), query.as_bytes());
    let holds = |from: usize| {
        name.get(from..from + query.len())
            .is_some_and(|part| part.eq_ignore_ascii_case(query))
    };
    if holds(0) {
        return Some(u8::from(name.len() != query.len()));
    }
    (1..name.len()).any(holds).then_some(2)
}

/// Suggestions for a `:name` being typed, at most `limit`: emoji whose name
/// starts with `query`, then those whose name contains it, a server's custom
/// emoji first, of the Unicode ones those `drawn` says the client draws. Each
/// is named by its `:name:`. Only those kept are copied.
pub fn suggestions<'a>(
    query: &str,
    custom: impl IntoIterator<Item = Usable<'a>>,
    drawn: impl Fn(&str) -> bool,
    limit: usize,
) -> Vec<Suggested<'a>> {
    enum Match<'a> {
        Custom(Usable<'a>),
        /// The emoji, and the name it matched by.
        Unicode(&'static str, &'static str),
    }
    let query = query.to_lowercase();
    let mut found: Vec<(u8, Match<'a>)> = custom
        .into_iter()
        .filter_map(|emoji| Some((rank(emoji.name, &query)?, Match::Custom(emoji))))
        .collect();
    for emoji in emojis::iter() {
        if let Some((rank, code)) = emoji
            .shortcodes()
            .filter_map(|code| Some((rank(code, &query)?, code)))
            .min_by_key(|(rank, _)| *rank)
            && offered(emoji, &drawn)
        {
            found.push((rank, Match::Unicode(emoji.as_str(), code)));
        }
    }
    // Stable, so each rank keeps custom emoji, then Unicode's own order.
    found.sort_by_key(|(rank, found)| (*rank, matches!(found, Match::Unicode(..))));
    found
        .into_iter()
        .take(limit)
        .map(|(_, found)| match found {
            Match::Custom(emoji) => Suggested {
                found: Found {
                    key: format!("{}:{}", emoji.name, emoji.id),
                    name: format!(":{}:", emoji.name),
                },
                custom: Some(emoji),
            },
            Match::Unicode(emoji, code) => Suggested {
                found: Found {
                    key: emoji.to_owned(),
                    name: format!(":{code}:"),
                },
                custom: None,
            },
        })
        .collect()
}

/// Whether a list offers this Unicode emoji: one of the versions Discord's
/// client offers that the client draws.
pub fn offered(emoji: &emojis::Emoji, drawn: impl Fn(&str) -> bool) -> bool {
    emoji.unicode_version() <= NEWEST && drawn(emoji.as_str())
}

/// The picker's key for an emoji as Discord's settings name it, and whether it
/// may be used here: a custom emoji's id, found in `custom`, or a Unicode
/// emoji's Discord name, such as `slight_smile`, `thumbsup_tone2`,
/// `person_tone1_bald` or `flag_fr`, from Discord's own names where they differ
/// from GitHub's shortcodes. `None` for a custom emoji not there, or a name
/// BACKCORD doesn't know. A number can be a Unicode emoji's name too: `100`.
pub fn discord_key(name: &str, custom: &HashMap<&str, &CustomEmoji>) -> Option<(String, bool)> {
    if let Some(emoji) = custom.get(name) {
        return Some((custom_key(emoji), emoji.usable));
    }
    // A skin tone comes last in most names, but in some within them.
    let (base, tone) = match name.split_once("_tone") {
        Some((start, rest)) if !rest.contains("_tone") => {
            let (tone, end) = rest.split_at_checked(1)?;
            (format!("{start}{end}"), tone)
        }
        _ => (name.to_owned(), ""),
    };
    let names = names::NAMES;
    let emoji = names
        .binary_search_by_key(&base.as_str(), |(name, _)| name)
        .ok()
        .and_then(|at| emojis::get(names[at].1))
        .or_else(|| country_flag(&base))
        .or_else(|| emojis::get_by_shortcode(&base))?;
    let emoji = match tone {
        "" => emoji,
        "1" => emojis::with_skin_tone(emoji, emojis::SkinTone::Light)?,
        "2" => emojis::with_skin_tone(emoji, emojis::SkinTone::MediumLight)?,
        "3" => emojis::with_skin_tone(emoji, emojis::SkinTone::Medium)?,
        "4" => emojis::with_skin_tone(emoji, emojis::SkinTone::MediumDark)?,
        "5" => emojis::with_skin_tone(emoji, emojis::SkinTone::Dark)?,
        _ => return None,
    };
    (emoji.unicode_version() <= NEWEST).then(|| (emoji.as_str().to_owned(), true))
}

/// Unicode emoji `key` in skin tone `tone`, 1 light to 5 dark as Discord's
/// picker orders them, when it has tones; `None` for 0, or one without.
pub fn toned(key: &str, tone: u8) -> Option<&'static str> {
    let tone = match tone {
        1 => emojis::SkinTone::Light,
        2 => emojis::SkinTone::MediumLight,
        3 => emojis::SkinTone::Medium,
        4 => emojis::SkinTone::MediumDark,
        5 => emojis::SkinTone::Dark,
        _ => return None,
    };
    let toned = emojis::with_skin_tone(emojis::get(key)?, tone)?;
    (toned.unicode_version() <= NEWEST).then(|| toned.as_str())
}

/// The name Discord's settings keep the emoji of picker key `key` by, as
/// [`discord_key`] reads it back: a custom emoji's id, or a Unicode emoji's
/// Discord name without its skin tone, as Discord's client stars the emoji
/// itself.
pub fn discord_name(key: &str) -> Option<String> {
    if let Some((_, id)) = key.rsplit_once(':') {
        return Some(id.to_owned());
    }
    let emoji = emojis::get(key)?;
    let base = emojis::with_skin_tone(emoji, emojis::SkinTone::Default).unwrap_or(emoji);
    let flag = || {
        let letters: Option<String> = base
            .as_str()
            .chars()
            .map(|point| {
                let letter = u32::from(point).checked_sub(0x1F1E6)?;
                (letter < 26).then(|| char::from(b'a' + letter as u8))
            })
            .collect();
        letters
            .filter(|letters| letters.len() == 2)
            .map(|letters| format!("flag_{letters}"))
    };
    // The emoji's first name, which Discord's client takes a favourite out
    // by, then any other it reads back as this emoji: some of GitHub's name
    // another one on Discord.
    let none = HashMap::new();
    let plain = |text: &str| text.replace('\u{FE0F}', "");
    let first = names::FIRST
        .iter()
        .find(|(glyph, _)| plain(glyph) == plain(base.as_str()))
        .map(|(_, name)| (*name).to_owned());
    first
        .into_iter()
        .chain(
            base.shortcodes()
                .filter(|code| code.starts_with(|c: char| c.is_ascii_alphanumeric()))
                .map(str::to_owned),
        )
        .chain(
            names::NAMES
                .iter()
                .filter(|(_, glyph)| {
                    emojis::get(glyph).map(emojis::Emoji::as_str) == Some(base.as_str())
                })
                .map(|(name, _)| (*name).to_owned()),
        )
        .chain(flag())
        .chain(base.shortcodes().map(str::to_owned))
        .find(|name| discord_key(name, &none).is_some_and(|(found, _)| found == base.as_str()))
}

/// Whether two of the names Discord's settings keep favourites by are one
/// emoji's: the same name, or Unicode names that differ by the skin tone or
/// the alias (`thumbsup_tone2`, `thumbsup`, `thumbs_up`).
pub fn same_favorite(a: &str, b: &str) -> bool {
    let none = HashMap::new();
    let base = |name: &str| {
        let emoji = emojis::get(&discord_key(name, &none)?.0)?;
        let base = emojis::with_skin_tone(emoji, emojis::SkinTone::Default).unwrap_or(emoji);
        Some(base.as_str())
    };
    a == b || base(a).is_some_and(|emoji| base(b) == Some(emoji))
}

/// The flag `flag_xx` names, from its country's two letters: GitHub's shortcode
/// `cl` is the CL button, not Chile's flag.
fn country_flag(name: &str) -> Option<&'static emojis::Emoji> {
    let code = name.strip_prefix("flag_").filter(|code| code.len() == 2)?;
    let flag: String = code
        .bytes()
        .map(|letter| char::from_u32(0x1F1E6 + u32::from(letter.checked_sub(b'a')?)))
        .collect::<Option<_>>()?;
    emojis::get(&flag)
}

/// The picker's keys of the emoji `names`, those Discord's settings name, and
/// whether each may be used here, leaving out those there's no showing.
pub fn discord_keys<'a>(
    names: impl IntoIterator<Item = &'a String>,
    custom: &HashMap<&str, &CustomEmoji>,
) -> Vec<(String, bool)> {
    names
        .into_iter()
        .filter_map(|name| discord_key(name, custom))
        .collect()
}

/// Unicode's categories as the pickers head them, with the emoji each is
/// shown by on the picker's rail.
pub fn category(group: emojis::Group) -> (&'static str, &'static str) {
    match group {
        emojis::Group::SmileysAndEmotion => ("😀", "Smileys & emotion"),
        emojis::Group::PeopleAndBody => ("👋", "People & body"),
        emojis::Group::AnimalsAndNature => ("🐻", "Animals & nature"),
        emojis::Group::FoodAndDrink => ("🍔", "Food & drink"),
        emojis::Group::TravelAndPlaces => ("✈️", "Travel & places"),
        emojis::Group::Activities => ("⚽", "Activities"),
        emojis::Group::Objects => ("💡", "Objects"),
        emojis::Group::Symbols => ("🔣", "Symbols"),
        emojis::Group::Flags => ("🏁", "Flags"),
    }
}

/// The Unicode emoji whose name or a shortcode holds `query`, lowercase.
pub fn matches(emoji: &emojis::Emoji, query: &str) -> bool {
    emoji.name().contains(query) || emoji.shortcodes().any(|code| code.contains(query))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn custom(text: &str, id: &str, usable: bool) -> CustomEmoji {
        CustomEmoji {
            text: text.into(),
            id: id.into(),
            animated: false,
            usable,
            picture: String::new(),
        }
    }

    fn usable(name: &'static str, id: &'static str) -> Usable<'static> {
        Usable {
            name,
            id,
            animated: false,
            server: "Games",
        }
    }

    /// The names are compared where they are: the same rank as once put in
    /// lower case, ASCII or not.
    #[test]
    fn a_name_ranks_as_it_does_in_lower_case() {
        let names = [
            "Pog", "pog", "POGgers", "aPog", "po", "", "é_POG", "Épog", "a",
        ];
        for query in ["pog", "p", "é", "épog", "ers", "", "pogg", "zz"] {
            for name in names {
                let lower = name.to_lowercase();
                let was = if lower == query {
                    Some(0)
                } else if lower.starts_with(query) {
                    Some(1)
                } else if lower.contains(query) {
                    Some(2)
                } else {
                    None
                };
                assert_eq!(rank(name, query), was, "{name:?} for {query:?}");
            }
        }
    }

    /// A colon typed that can close no name looks through no emoji.
    #[test]
    fn a_colon_that_closes_no_name_asks_for_no_emoji() {
        let asked = std::cell::Cell::new(false);
        let custom = || {
            std::iter::once_with(|| {
                asked.set(true);
                usable("pog", "5")
            })
        };
        for text in ["note:", "at 10:30:", ":p:", "`:pog:", "x:pog:"] {
            assert_eq!(typed(text, text.len(), custom()), None, "{text}");
            assert!(!asked.get(), "{text}");
        }
        assert!(typed(":pog:", 5, custom()).is_some() && asked.get());
    }

    #[test]
    fn names_go_out_as_their_emoji() {
        assert_eq!(unicode("so :sob::sob: \\:sob:"), "so 😭😭 \\😭");
        for kept in [
            "`:sob:` 10:30:45 :nope: ::",
            "https://a.com/:sob: <:sob:5> <a:sob:5>",
            "[:sob:](https://a.com)",
            "```\n:sob:\n```",
        ] {
            assert_eq!(unicode(kept), kept);
        }
        assert_eq!(unicode("it`s :sob:"), "it`s 😭");
    }

    #[test]
    fn finds_emoji_by_discord_names() {
        assert!(
            names::NAMES.windows(2).all(|pair| pair[0].0 < pair[1].0),
            "sorted"
        );
        let talk = custom(":talk:", "5", false);
        let custom = HashMap::from([("5", &talk)]);
        let key = |name| discord_key(name, &custom).map(|(key, _)| key);
        // Discord's own names, then GitHub's that it shares.
        assert_eq!(key("skull_crossbones").as_deref(), Some("☠️"));
        assert_eq!(key("slight_smile").as_deref(), Some("🙂"));
        assert_eq!(key("joy").as_deref(), Some("😂"));
        assert_eq!(key("thumbsup_tone4").as_deref(), Some("👍🏾"));
        assert_eq!(key("person_tone1_bald").as_deref(), Some("🧑🏻‍🦲"));
        assert_eq!(key("6"), None, "a custom emoji not usable here");
        assert_eq!(key("no_such_emoji"), None);
        // Whether it may be used comes with a custom emoji.
        assert_eq!(discord_key("5", &custom), Some(("talk:5".into(), false)));
        // A number that's no custom emoji can be a Unicode emoji's name.
        assert_eq!(key("100").as_deref(), Some("💯"));
        assert_eq!(key("1234").as_deref(), Some("🔢"));
        // Flags are their country's, though GitHub's shortcode is something else.
        assert_eq!(key("flag_fr").as_deref(), Some("🇫🇷"));
        assert_eq!(key("flag_cl").as_deref(), Some("🇨🇱"));
        assert_eq!(key("flag_tv").as_deref(), Some("🇹🇻"));
        // Where JoyPixels and Discord mean different emoji by a name.
        assert_eq!(key("beach_umbrella").as_deref(), Some("⛱️"));
        assert_eq!(key("city_sunset").as_deref(), Some("🌇"));
    }

    #[test]
    fn names_an_emoji_as_discord_keeps_its_favourites() {
        // As Discord's settings name them, read back to the same emoji.
        for (key, name) in [
            ("☠️", "skull_crossbones"),
            ("🙂", "slight_smile"),
            ("😂", "joy"),
            ("🇫🇷", "flag_fr"),
            ("🇨🇱", "flag_cl"),
            ("💯", "100"),
            ("⛱️", "beach_umbrella"),
            ("talk:5", "5"),
        ] {
            assert_eq!(discord_name(key).as_deref(), Some(name), "{key}");
        }
        // Discord's first name, not GitHub's `+1` or the `thumbs_up` it reads
        // too, and a hyphen as Discord writes it.
        assert_eq!(discord_name("👍").as_deref(), Some("thumbsup"));
        assert_eq!(discord_name("📧").as_deref(), Some("e_mail"));
        // A skin tone is the emoji itself, which Discord's client stars.
        assert_eq!(discord_name("👍🏾").as_deref(), Some("thumbsup"));
        assert_eq!(discord_name("not an emoji"), None);
    }

    #[test]
    fn a_favourite_is_the_same_by_any_of_its_names_and_tones() {
        for (a, b) in [
            ("thumbsup", "thumbsup"),
            ("thumbsup_tone2", "thumbsup"),
            ("thumbs_up", "thumbsup"),
            ("1400000000000000300", "1400000000000000300"),
        ] {
            assert!(same_favorite(a, b) && same_favorite(b, a), "{a} {b}");
        }
        for (a, b) in [
            ("thumbsup", "thumbsdown"),
            ("1400000000000000300", "1400000000000000301"),
            ("no_such_emoji", "nor_this_one"),
        ] {
            assert!(!same_favorite(a, b), "{a} {b}");
        }
    }

    #[test]
    fn suggests_emoji_for_the_name_being_typed() {
        assert_eq!(query("look :thu", 9), Some((5, "thu")));
        assert_eq!(query(":+1", 3), Some((0, "+1")));
        assert_eq!(query("(:pizza", 7), Some((1, "pizza")));
        assert_eq!(query("look :t", 7), None, "two letters at least");
        assert_eq!(query("at 10:30", 8), None, "not after a letter or digit");
        assert_eq!(query(":thumbs up", 10), None, "a space ends it");
        assert_eq!(query(":pog:", 5), None, "a closed name");

        let custom = [usable("thunk", "5")];
        let all = |_: &str| true;
        let found = suggestions("thu", custom, all, 10);
        assert_eq!(found[0].found.key, "thunk:5", "a server's emoji first");
        assert_eq!(found[0].found.name, ":thunk:");
        assert_eq!(found[0].custom, Some(custom[0]));
        assert!(found[1..].iter().any(|one| one.found.key == "👍"
            && one.found.name == ":thumbsup:"
            && one.custom.is_none()));
        assert!(found.len() <= 10);
        let exact = suggestions("pizza", [], all, 10);
        assert_eq!(
            (exact[0].found.key.as_str(), exact[0].found.name.as_str()),
            ("🍕", ":pizza:")
        );
        assert!(suggestions("zzzzzz", [], all, 10).is_empty());
        assert!(
            suggestions("pizza", [], |_| false, 10).is_empty(),
            "only what the client draws"
        );
    }

    /// A custom emoji typed in code took its tag's form there, unless the
    /// backtick stood right before it.
    #[test]
    fn an_emoji_typed_in_code_stays_as_typed() {
        let sets = [usable("pog", "5")];
        for kept in ["`say :pog:", "```\nsay :pog:", "`a` `b :pog:"] {
            assert_eq!(typed(kept, kept.len(), sets), None, "{kept}");
        }
        assert_eq!(typed("`say :pog: now`", 10, sets), None, "closed after it");
        for (written, tagged) in [
            ("say :pog:", "say <:pog:5>"),
            ("`a` :pog:", "`a` <:pog:5>"),
            ("it`s :pog:", "it`s <:pog:5>"),
            ("a `\nb :pog:", "a `\nb <:pog:5>"),
            ("\\` :pog:", "\\` <:pog:5>"),
        ] {
            let after = typed(written, written.len(), sets);
            assert_eq!(after, Some((tagged.to_owned(), tagged.len())));
        }
    }

    #[test]
    fn names_emoji_as_the_pickers_show_them() {
        assert_eq!(title("👍"), "Thumbs up");
        assert_eq!(title("talk:5"), ":talk:");
        assert_eq!(composer_text("talk:5"), ":talk:");
        assert_eq!(shortcode("👍"), ":thumbsup:");
    }
}
