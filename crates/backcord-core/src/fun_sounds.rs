//! Short sounds BACKCORD makes itself, for the fun plug-ins: Keyboard
//! Sounds' key clicks, Moyai's boom, Sound Triggers' chime and Animalese's
//! babble. Each is 48 kHz interleaved stereo, as [`crate::sounds`] plays.

use std::f32::consts::TAU;

/// The rate the samples are made at.
pub const RATE: u32 = 48_000;

/// Interleaved stereo from mono samples, -1 to 1.
fn stereo(mono: &[f32]) -> Vec<i16> {
    mono.iter()
        .flat_map(|sample| {
            let value = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
            [value, value]
        })
        .collect()
}

/// A small, steady noise source, the same for the same seed.
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        // xorshift32
        let mut x = self.0.max(1);
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

fn length(seconds: f32) -> usize {
    (RATE as f32 * seconds) as usize
}

/// A key's click: a short tick of noise and a high tone, a little
/// different for each `seed`.
pub fn key_click(seed: u32) -> Vec<i16> {
    let mut noise = Noise(seed.wrapping_mul(2_654_435_761).wrapping_add(1));
    let tone = 1_800.0 + (seed % 7) as f32 * 120.0;
    let total = length(0.035);
    let mono: Vec<f32> = (0..total)
        .map(|at| {
            let t = at as f32 / RATE as f32;
            let decay = (-t * 180.0).exp();
            (noise.next() * 0.6 + (TAU * tone * t).sin() * 0.4) * decay * 0.5
        })
        .collect();
    stereo(&mono)
}

/// Moyai's boom: a deep falling thud.
pub fn boom() -> Vec<i16> {
    let mut noise = Noise(0x9e37_79b9);
    let total = length(0.9);
    let mut phase = 0.0_f32;
    let mono: Vec<f32> = (0..total)
        .map(|at| {
            let t = at as f32 / RATE as f32;
            let frequency = 45.0 + 110.0 * (-t * 6.0).exp();
            phase += TAU * frequency / RATE as f32;
            let body = phase.sin() * (-t * 3.5).exp();
            let hit = noise.next() * (-t * 60.0).exp() * 0.5;
            (body + hit) * 0.9
        })
        .collect();
    stereo(&mono)
}

/// Sound Triggers' chime: two bright notes.
pub fn chime() -> Vec<i16> {
    let note = |frequency: f32, seconds: f32| -> Vec<f32> {
        (0..length(seconds))
            .map(|at| {
                let t = at as f32 / RATE as f32;
                ((TAU * frequency * t).sin() + 0.3 * (TAU * frequency * 2.0 * t).sin())
                    * (-t * 7.0).exp()
                    * 0.4
            })
            .collect()
    };
    let mut mono = note(880.0, 0.12);
    mono.extend(note(1_318.5, 0.35));
    stereo(&mono)
}

/// The most letters Animalese says of one message.
pub const MOST_LETTERS: usize = 80;

/// Animalese: a short pitched blip for each letter of `text`, a pause for
/// each space, as Animal Crossing's villagers speak; `pitch` from 0.5 (low)
/// to 2 (high). Nothing for text without letters.
pub fn animalese(text: &str, pitch: f32) -> Vec<i16> {
    let pitch = pitch.clamp(0.5, 2.0);
    let mut mono = Vec::new();
    let mut letters = 0;
    for c in text.chars() {
        if letters >= MOST_LETTERS {
            break;
        }
        let lower = c.to_ascii_lowercase();
        if lower.is_ascii_alphabetic() || c.is_alphabetic() {
            letters += 1;
            let index = if lower.is_ascii_alphabetic() {
                (lower as u8 - b'a') as f32
            } else {
                (c as u32 % 26) as f32
            };
            // Vowels a little longer and lower, as speech.
            let vowel = matches!(lower, 'a' | 'e' | 'i' | 'o' | 'u');
            let frequency = 300.0 * pitch * 2f32.powf((index % 12.0) / 24.0) * if vowel { 0.85 } else { 1.0 };
            let total = length(if vowel { 0.07 } else { 0.05 });
            for at in 0..total {
                let t = at as f32 / RATE as f32;
                let edge = (at.min(total - at) as f32 / (RATE as f32 * 0.005)).min(1.0);
                // A soft square: the sine and its odd harmonics.
                let wave = (TAU * frequency * t).sin()
                    + (TAU * frequency * 3.0 * t).sin() / 3.0
                    + (TAU * frequency * 5.0 * t).sin() / 5.0;
                mono.push(wave * edge * 0.25);
            }
        } else if c.is_whitespace() {
            mono.extend(std::iter::repeat_n(0.0, length(0.04)));
        } else if matches!(c, '.' | ',' | '!' | '?') {
            mono.extend(std::iter::repeat_n(0.0, length(0.12)));
        }
    }
    if letters == 0 {
        return Vec::new();
    }
    stereo(&mono)
}

/// Whether a message says the moai: the emoji or its `:moyai:` name.
pub fn says_moyai(body: &str) -> bool {
    body.contains('\u{1F5FF}') || body.to_lowercase().contains(":moyai:")
}

/// The first of `triggers` (words or emoji, separated by commas) that
/// `body` says, as a whole word for words, anywhere for anything else.
pub fn trigger<'a>(body: &str, triggers: &'a str) -> Option<&'a str> {
    let lower = body.to_lowercase();
    triggers
        .split(',')
        .map(str::trim)
        .filter(|trigger| !trigger.is_empty())
        .find(|trigger| {
            let wanted = trigger.to_lowercase();
            if wanted.chars().all(|c| c.is_alphanumeric() || c == ' ' || c == '\'') {
                lower
                    .match_indices(&wanted)
                    .any(|(at, found)| {
                        let before = lower[..at].chars().next_back();
                        let after = lower[at + found.len()..].chars().next();
                        !before.is_some_and(char::is_alphanumeric)
                            && !after.is_some_and(char::is_alphanumeric)
                    })
            } else {
                lower.contains(&wanted)
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_are_short_stereo() {
        for samples in [key_click(3), boom(), chime(), animalese("hi there", 1.0)] {
            assert!(!samples.is_empty());
            assert_eq!(samples.len() % 2, 0);
            assert!(samples.len() < RATE as usize * 2 * 2, "under two seconds");
        }
        assert!(animalese("...", 1.0).is_empty());
        let long = animalese(&"a".repeat(500), 1.0);
        assert!(long.len() <= MOST_LETTERS * length(0.07) * 2);
    }

    #[test]
    fn moyai_and_triggers() {
        assert!(says_moyai("lol 🗿"));
        assert!(says_moyai("ok :Moyai:"));
        assert!(!says_moyai("moai"));
        assert_eq!(trigger("Hello there", "bye, hello"), Some("hello"));
        assert_eq!(trigger("othello", "hello"), None);
        assert_eq!(trigger("so 💀 funny", "💀"), Some("💀"));
        assert_eq!(trigger("nothing", " , "), None);
    }
}
