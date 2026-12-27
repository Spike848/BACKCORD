//! A theme as a short code to paste in a chat: its name, the colours that
//! differ from the built-in theme it began as, and the look's sliders. Never
//! a picture: Export's file has those. A code comes from anyone, so reading
//! one is bounded and refuses what isn't whole. See "Share a theme" in
//! docs/themes.md.

use std::{
    collections::BTreeMap,
    io::{Read as _, Write as _},
};

use super::{BUILT_IN, Custom, Stored, Theme, find, hex, token};

/// What every code starts with, before its version.
const MARK: &str = "BACKCORD-THEME:";
/// The version written here, the one read.
const VERSION: &str = "1";
/// The longest code read, in letters, and what it may unfold to, in bytes:
/// many times what a theme takes.
const MOST_LETTERS: usize = 16 * 1024;
const MOST_BYTES: u64 = 64 * 1024;
/// The longest name, as an imported theme's.
const MOST_NAME: usize = 64;

/// The parts of the look that go with a theme, by their names in Export's
/// `appearance`: its sliders and switches, not its pictures nor where a
/// background is cut, nor its color theme, which the editor wouldn't show
/// before Save set it.
const LOOK: [&str; 11] = [
    "neon_glow",
    "neon_icons",
    "neon_icons_glow",
    "corners",
    "round",
    "backdrop_blur",
    "backdrop_opacity",
    "panel_blur",
    "menu_opacity",
    "menu_blur",
    "profile_blur",
];

/// A theme read from a code: the theme, its id left empty, and its look as
/// Export's `appearance`.
#[derive(Clone, Debug, PartialEq)]
pub struct Shared {
    pub custom: Custom,
    pub look: serde_json::Value,
}

/// Why a text gave no theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unread {
    /// There's no code in it.
    Nothing,
    /// The code is of a version, or on a theme, this BACKCORD doesn't know.
    Newer,
    /// The code is cut short or was changed.
    Broken,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Payload {
    #[serde(flatten)]
    theme: Stored,
    #[serde(default)]
    appearance: serde_json::Value,
}

/// `look`'s parts that go with a theme and are set.
fn sliders(look: &serde_json::Value) -> serde_json::Value {
    LOOK.iter()
        .filter_map(|key| Some(((*key).to_owned(), look.get(key)?.clone())))
        .filter(|(_, value)| !value.is_null())
        .collect::<serde_json::Map<_, _>>()
        .into()
}

/// `custom` as it's kept, with only the colours reading it wouldn't give
/// back by itself.
fn short(custom: &Custom) -> Stored {
    let base = find(custom.base).unwrap_or(&BUILT_IN[0]);
    let mut colours = BTreeMap::new();
    let differing = |from: &Theme, colours: &mut BTreeMap<String, String>| {
        for (index, name) in Theme::NAMES.iter().enumerate() {
            if let Some(colour) = custom.theme.colour(index)
                && from.colour(index) != Some(colour)
            {
                colours.insert(token(name), hex(colour));
            }
        }
    };
    let stored = |colours: &BTreeMap<String, String>| Stored {
        id: String::new(),
        name: custom.name.clone(),
        base: base.id.to_owned(),
        dark: Some(custom.theme.dark),
        colours: colours.clone(),
    };
    differing(&base.theme, &mut colours);
    // A colour left out isn't always the base's when it's read back: some
    // follow others (`added`), so those that came out otherwise go in too.
    let read = Custom::from(stored(&colours)).theme;
    differing(&read, &mut colours);
    stored(&colours)
}

/// The code of `custom` with the sliders of `look`, Export's `appearance`.
pub fn code(custom: &Custom, look: &serde_json::Value) -> String {
    let payload = Payload {
        theme: short(custom),
        appearance: sliders(look),
    };
    let json = serde_json::to_vec(&payload).unwrap_or_default();
    let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    // Writing to memory doesn't fail.
    let packed = packed
        .write_all(&json)
        .and_then(|()| packed.finish())
        .unwrap_or_default();
    format!("{MARK}{VERSION}:{}", letters(&packed))
}

/// Whether `text` holds a code, whole or not.
pub fn holds(text: &str) -> bool {
    text.contains(MARK)
}

/// The theme of the first code in `text`, whatever is written round it.
pub fn read(text: &str) -> Result<Shared, Unread> {
    let start = text.find(MARK).ok_or(Unread::Nothing)?;
    let (version, rest) = text[start + MARK.len()..]
        .split_once(':')
        .ok_or(Unread::Broken)?;
    if version != VERSION {
        let number = !version.is_empty()
            && version.len() <= 4
            && version.bytes().all(|byte| byte.is_ascii_digit());
        return Err(if number {
            Unread::Newer
        } else {
            Unread::Broken
        });
    }
    let end = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
        .unwrap_or(rest.len());
    if end > MOST_LETTERS {
        return Err(Unread::Broken);
    }
    let packed = bytes(&rest[..end]).ok_or(Unread::Broken)?;
    let mut json = Vec::new();
    flate2::read::ZlibDecoder::new(&packed[..])
        .take(MOST_BYTES + 1)
        .read_to_end(&mut json)
        .map_err(|_| Unread::Broken)?;
    if json.len() as u64 > MOST_BYTES {
        return Err(Unread::Broken);
    }
    let Payload { theme, appearance } =
        serde_json::from_slice(&json).map_err(|_| Unread::Broken)?;
    // On a base it doesn't know it would come out in other colours.
    if find(&theme.base).is_none() {
        return Err(Unread::Newer);
    }
    let mut custom = Custom::from(theme);
    custom.id = String::new();
    let name: String = custom
        .name
        .chars()
        .filter(|c| !c.is_control() && !crate::links::hidden(*c))
        .take(MOST_NAME)
        .collect();
    custom.name = name.trim().into();
    Ok(Shared {
        custom,
        look: sliders(&appearance),
    })
}

/// Base64's letters as addresses have them: none a chat reads as its own.
const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn letters(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    let (mut word, mut bits) = (0u32, 0u32);
    for byte in bytes {
        word = (word << 8) | u32::from(*byte);
        bits += 8;
        while bits >= 6 {
            bits -= 6;
            text.push(char::from(LETTERS[(word >> bits & 63) as usize]));
        }
        word &= (1 << bits) - 1;
    }
    if bits > 0 {
        text.push(char::from(LETTERS[(word << (6 - bits) & 63) as usize]));
    }
    text
}

fn bytes(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3 + 2);
    let (mut word, mut bits) = (0u32, 0u32);
    for letter in text.bytes() {
        let value = LETTERS.iter().position(|known| *known == letter)?;
        word = (word << 6) | value as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((word >> bits) as u8);
            word &= (1 << bits) - 1;
        }
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::{super::Colour, *};

    fn look() -> serde_json::Value {
        serde_json::json!({
            "neon_glow": 60,
            "neon_icons": true,
            "corners": null,
            "round": 40,
            "menu_opacity": 80,
            "backdrop": { "type": "png", "data": "AAAA" },
            "home_icon": null,
            "colour_theme": { "colours": ["#000000"] },
        })
    }

    fn of(base: &'static str, theme: Theme) -> Custom {
        Custom {
            id: "custom:7".into(),
            name: "Mio tema è bello".into(),
            base,
            theme,
        }
    }

    #[test]
    fn every_built_in_theme_and_ones_own_come_back_as_they_were() {
        let mut themes: Vec<_> = BUILT_IN.iter().map(|it| of(it.id, it.theme)).collect();
        // One's own, every colour changed, on a base it's nothing like.
        let mut own = BUILT_IN[0].theme;
        own.dark = false;
        for index in 0..Theme::NAMES.len() {
            let colour = Colour::rgba((index as u32).wrapping_mul(0x9e37_79b9) | 1);
            *own.colour_mut(index).expect("a colour") = colour;
        }
        themes.push(of("discord", own));
        // And one that differs in what others follow.
        let mut linked = BUILT_IN[0].theme;
        linked.link = Colour::rgb(0x12_34_56);
        linked.danger = Colour::rgb(0x65_43_21);
        themes.push(of(BUILT_IN[0].id, linked));
        for custom in themes {
            let text = code(&custom, &look());
            assert!(text.len() < 2_000, "one Discord message: {}", text.len());
            let read = read(&format!("ecco: `{text}` provalo")).expect("its own code");
            assert_eq!(read.custom.theme, custom.theme, "{}", custom.base);
            assert_eq!(read.custom.name, custom.name);
            assert_eq!(read.custom.base, custom.base);
            assert_eq!(read.look["neon_glow"], 60);
            assert_eq!(read.look["round"], 40);
            assert!(read.look.get("backdrop").is_none(), "never a picture");
            assert!(read.look.get("corners").is_none(), "never set");
            assert!(read.look.get("colour_theme").is_none(), "never unseen");
        }
    }

    #[test]
    fn a_code_cut_or_changed_never_gives_another_theme() {
        let custom = of("discord", BUILT_IN[0].theme);
        let text = code(&custom, &look());
        let whole = read(&text).expect("whole");
        for end in 0..text.len() {
            if let Ok(cut) = read(&text[..end]) {
                assert_eq!(cut, whole, "cut at {end}");
            }
        }
        let first = MARK.len() + VERSION.len() + 1;
        for at in first..text.len() {
            let other = if text.as_bytes()[at] == b'A' {
                "B"
            } else {
                "A"
            };
            let changed = format!("{}{other}{}", &text[..at], &text[at + 1..]);
            if let Ok(changed) = read(&changed) {
                assert_eq!(changed, whole, "changed at {at}");
            }
        }
    }

    #[test]
    fn what_is_no_code_or_a_newer_one_is_told_apart() {
        assert_eq!(read("ciao"), Err(Unread::Nothing));
        assert!(!holds("ciao") && holds("BACKCORD-THEME:1:x"));
        assert_eq!(read("BACKCORD-THEME:2:abc"), Err(Unread::Newer));
        assert_eq!(read("BACKCORD-THEME:x:abc"), Err(Unread::Broken));
        assert_eq!(read("BACKCORD-THEME:1:"), Err(Unread::Broken));
        assert_eq!(read("BACKCORD-THEME:1"), Err(Unread::Broken));
        let long = "A".repeat(MOST_LETTERS + 1);
        assert_eq!(
            read(&format!("BACKCORD-THEME:1:{long}")),
            Err(Unread::Broken)
        );
    }

    /// Packs `json` as a code of this version.
    fn packed(json: &[u8]) -> String {
        let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        packed.write_all(json).expect("memory");
        let packed = packed.finish().expect("memory");
        format!("{MARK}{VERSION}:{}", letters(&packed))
    }

    #[test]
    fn a_small_code_that_unfolds_to_much_is_refused_and_names_are_cleaned() {
        let bomb = packed(&vec![b' '; 4 * 1024 * 1024]);
        assert!(bomb.len() < MOST_LETTERS, "{}", bomb.len());
        assert_eq!(read(&bomb), Err(Unread::Broken));
        let named = |name: &str, base: &str| {
            let json = serde_json::json!({ "name": name, "base": base, "colours": {} });
            read(&packed(json.to_string().as_bytes()))
        };
        assert_eq!(named("x", "a-theme-of-tomorrow"), Err(Unread::Newer));
        // One written by hand is let go of as it's read, too.
        let json = serde_json::json!({
            "name": "x", "base": "discord", "colours": {},
            "appearance": { "colour_theme": {}, "round": 40 },
        });
        let look = read(&packed(json.to_string().as_bytes()))
            .expect("a theme")
            .look;
        assert_eq!(look, serde_json::json!({ "round": 40 }));
        let cleaned = named(&format!("a\n\u{202e}b{}", "c".repeat(200)), "discord")
            .expect("a theme")
            .custom
            .name;
        assert!(cleaned.starts_with("abc"), "{cleaned}");
        assert_eq!(cleaned.chars().count(), MOST_NAME);
    }
}
