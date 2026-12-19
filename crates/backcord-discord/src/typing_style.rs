//! Custom Typing Indicator, Discord's Nitro perk (in beta since October
//! 2026): in place of "is typing...", three emojis that move in one of three
//! ways and a word from Discord's list ("is yapping..."), which everyone in
//! the chat sees while its owner is the only one typing.
//!
//! The style is the user's `typing_indicator_style`, as Discord's protobuf
//! `UserData.UserTypingIndicatorStyle` has it: `emojis` (each
//! `{custom_emoji_id, animated}` or `{unicode_emoji}`), `animation` and
//! `typing_suggestion`. It comes with the user object and with each
//! `TYPING_START`, and `PATCH /users/@me` sets it, `null` to go back to
//! Discord's own line, as Discord's mobile client does.

use serde_json::{Value, json};

/// How many emojis a style shows; one with fewer shows none, as Discord's
/// client does (`getEffectiveCustomTypingIndicatorAnimation`).
pub const EMOJIS: usize = 3;

/// One of a style's emojis: a custom one by id, or a Unicode one.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum TypingEmoji {
    Custom { id: String, animated: bool },
    Unicode(String),
}

/// How the emojis move, as Discord's `TypingIndicatorAnimation` numbers it.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum TypingAnimation {
    #[default]
    None,
    Pulse,
    Ring,
    Wave,
}

impl TypingAnimation {
    pub const ALL: [TypingAnimation; 4] = [Self::None, Self::Pulse, Self::Ring, Self::Wave];

    pub fn from_number(number: u64) -> Self {
        match number {
            1 => Self::Pulse,
            2 => Self::Ring,
            3 => Self::Wave,
            _ => Self::None,
        }
    }

    pub fn number(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Pulse => 1,
            Self::Ring => 2,
            Self::Wave => 3,
        }
    }

    /// Its name in Discord's editor.
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Pulse => "Pulse",
            Self::Ring => "Ring",
            Self::Wave => "Wave",
        }
    }
}

/// The words Discord's `TypingSuggestion` numbers, in its order: 0 is its
/// plain "typing". Unknown numbers, from a newer Discord, read as "typing".
pub const SUGGESTIONS: [&str; 13] = [
    "typing",
    "yapping",
    "venting",
    "oversharing",
    "barking",
    "babbling",
    "daydreaming",
    "meowing",
    "purring",
    "chirping",
    "keysmashing",
    "thinking",
    "squeaking",
];

/// A user's custom typing indicator.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct TypingStyle {
    pub emojis: Vec<TypingEmoji>,
    pub animation: TypingAnimation,
    /// An index into [`SUGGESTIONS`].
    pub suggestion: u16,
}

impl TypingStyle {
    /// Reads `typing_indicator_style`: none when it's null, missing or says
    /// nothing (no emojis, no word), as Discord's client takes an empty one.
    pub fn parse(value: &Value) -> Option<Self> {
        if !value.is_object() {
            return None;
        }
        let emojis: Vec<TypingEmoji> = value["emojis"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|emoji| {
                let custom = match &emoji["custom_emoji_id"] {
                    Value::String(id) => Some(id.clone()),
                    Value::Number(id) => Some(id.to_string()),
                    _ => None,
                };
                match custom {
                    Some(id) if !id.is_empty() => Some(TypingEmoji::Custom {
                        id,
                        animated: emoji["animated"].as_bool().unwrap_or(false),
                    }),
                    _ => emoji["unicode_emoji"]
                        .as_str()
                        .filter(|text| !text.is_empty())
                        .map(|text| TypingEmoji::Unicode(text.to_owned())),
                }
            })
            .take(EMOJIS)
            .collect();
        let style = Self {
            emojis,
            animation: TypingAnimation::from_number(value["animation"].as_u64().unwrap_or(0)),
            suggestion: value["typing_suggestion"]
                .as_u64()
                .and_then(|number| u16::try_from(number).ok())
                .unwrap_or(0),
        };
        (!style.is_empty()).then_some(style)
    }

    /// Nothing to show: Discord's own line.
    pub fn is_empty(&self) -> bool {
        self.emojis.is_empty() && self.suggestion == 0
    }

    /// The emojis to show: all three, or none.
    pub fn shown_emojis(&self) -> &[TypingEmoji] {
        if self.emojis.len() == EMOJIS {
            &self.emojis
        } else {
            &[]
        }
    }

    /// How the emojis move: not at all without the three.
    pub fn shown_animation(&self) -> TypingAnimation {
        if self.emojis.len() == EMOJIS {
            self.animation
        } else {
            TypingAnimation::None
        }
    }

    /// The word, "yapping"; "typing" for one Discord added since.
    pub fn word(&self) -> &'static str {
        SUGGESTIONS
            .get(usize::from(self.suggestion))
            .copied()
            .unwrap_or(SUGGESTIONS[0])
    }

    /// As `PATCH /users/@me` takes it.
    pub fn to_json(&self) -> Value {
        let emojis: Vec<Value> = self
            .emojis
            .iter()
            .map(|emoji| match emoji {
                TypingEmoji::Custom { id, .. } => json!({"custom_emoji_id": id}),
                TypingEmoji::Unicode(text) => json!({"unicode_emoji": text}),
            })
            .collect();
        json!({
            "emojis": emojis,
            "animation": self.animation.number(),
            "typing_suggestion": self.suggestion,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes_discords_typing_indicator_style() {
        let sent = json!({
            "emojis": [
                {"custom_emoji_id": "1400000000000000001", "animated": true},
                {"unicode_emoji": "🔥"},
                {"custom_emoji_id": 1400000000000000002u64},
            ],
            "animation": 3,
            "typing_suggestion": 1,
        });
        let style = TypingStyle::parse(&sent).expect("a style");
        assert_eq!(
            style.emojis,
            vec![
                TypingEmoji::Custom {
                    id: "1400000000000000001".into(),
                    animated: true
                },
                TypingEmoji::Unicode("🔥".into()),
                TypingEmoji::Custom {
                    id: "1400000000000000002".into(),
                    animated: false
                },
            ]
        );
        assert_eq!(style.animation, TypingAnimation::Wave);
        assert_eq!(style.word(), "yapping");
        assert_eq!(style.shown_emojis().len(), 3);
        assert_eq!(
            style.to_json(),
            json!({
                "emojis": [
                    {"custom_emoji_id": "1400000000000000001"},
                    {"unicode_emoji": "🔥"},
                    {"custom_emoji_id": "1400000000000000002"},
                ],
                "animation": 3,
                "typing_suggestion": 1,
            })
        );
    }

    #[test]
    fn an_empty_or_partial_style_falls_back_as_discords_client_does() {
        assert_eq!(TypingStyle::parse(&Value::Null), None);
        assert_eq!(
            TypingStyle::parse(&json!({"emojis": [], "animation": 0, "typing_suggestion": 0})),
            None
        );
        // Two emojis: the word shows, the emojis and their motion don't.
        let style = TypingStyle::parse(&json!({
            "emojis": [{"unicode_emoji": "a"}, {"unicode_emoji": "b"}],
            "animation": 1,
            "typing_suggestion": 99,
        }))
        .expect("a style");
        assert!(style.shown_emojis().is_empty());
        assert_eq!(style.shown_animation(), TypingAnimation::None);
        assert_eq!(style.word(), "typing", "a word from a newer Discord");
    }
}
