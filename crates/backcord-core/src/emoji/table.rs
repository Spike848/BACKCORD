//! Unicode's emoji, as the `emojis` crate lists them, read here alone.
//!
//! The crate's list is a constant of 250 KB, and its functions are inlined
//! where they're called: each part of the program that called them kept a
//! list of its own, 13 in all. The functions here do the same and aren't
//! inlined, so the program holds one. The rest of BACKCORD imports this module
//! as `emojis`; the window's crate doesn't depend on the crate itself.

pub use ::emojis::{Emoji, Group, SkinTone, UnicodeVersion};

/// The emoji `text` is, in any of its forms.
#[inline(never)]
pub fn get(text: &str) -> Option<&'static Emoji> {
    ::emojis::get(text)
}

/// The emoji GitHub's shortcode `name` gives.
#[inline(never)]
pub fn get_by_shortcode(name: &str) -> Option<&'static Emoji> {
    ::emojis::get_by_shortcode(name)
}

/// Every emoji in Unicode's order, each in its default skin tone alone.
#[inline(never)]
pub fn iter() -> impl Iterator<Item = &'static Emoji> + Clone {
    ::emojis::iter()
}

/// The emoji of one group, as [`iter`] gives them: `Group::emojis`.
pub fn of_group(group: Group) -> impl Iterator<Item = &'static Emoji> {
    iter()
        .skip_while(move |emoji| emoji.group() != group)
        .take_while(move |emoji| emoji.group() == group)
}

/// `emoji` in each of its skin tones, the default first; none without
/// tones: `Emoji::skin_tones`.
#[inline(never)]
pub fn skin_tones(emoji: &'static Emoji) -> Option<impl Iterator<Item = &'static Emoji> + Clone> {
    emoji.skin_tones()
}

/// `emoji` in the skin tone `tone`, if it has it: `Emoji::with_skin_tone`.
#[inline(never)]
pub fn with_skin_tone(emoji: &'static Emoji, tone: SkinTone) -> Option<&'static Emoji> {
    emoji.with_skin_tone(tone)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(emoji: impl Iterator<Item = &'static Emoji>) -> Vec<&'static str> {
        emoji.map(Emoji::as_str).collect()
    }

    /// What the crate's own functions give, for every emoji it has.
    #[test]
    fn it_answers_as_the_crate_does() {
        assert_eq!(texts(iter()), texts(::emojis::iter()));
        for group in Group::iter() {
            assert_eq!(texts(of_group(group)), texts(group.emojis()));
        }
        for emoji in ::emojis::iter() {
            assert_eq!(get(emoji.as_str()), Some(emoji));
            for code in emoji.shortcodes() {
                assert_eq!(get_by_shortcode(code), ::emojis::get_by_shortcode(code));
            }
            assert_eq!(skin_tones(emoji).map(texts), emoji.skin_tones().map(texts));
            for tone in [SkinTone::Default, SkinTone::Light, SkinTone::Dark] {
                assert_eq!(with_skin_tone(emoji, tone), emoji.with_skin_tone(tone));
            }
        }
        assert_eq!(get("not an emoji"), None);
        assert_eq!(get_by_shortcode("no_such_emoji"), None);
    }
}
