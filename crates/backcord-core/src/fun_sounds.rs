//! Short sounds BACKCORD makes itself, for the fun plug-ins: Keyboard
//! Sounds' key clicks, Moyai's boom, Sound Triggers' chime and Animalese's
//! babble, and for the call sounds Discord's client has no file named for. Each is 48 kHz interleaved stereo, as [`crate::sounds`] plays.

use std::f32::consts::TAU;

/// The rate the samples are made at.
pub const RATE: u32 = 48_000;

/// Interleaved stereo from mono samples, -1 to 1.
pub(crate) fn stereo(mono: &[f32]) -> Vec<i16> {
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

/// A few soft notes one after another, each a frequency in Hz and the
/// seconds until the next: the call sounds BACKCORD makes itself
/// ([`crate::sounds::Sound`]).
pub fn notes(notes: &[(f32, f32)]) -> Vec<i16> {
    /// How long a note takes to start and to end, so neither clicks.
    const EDGE: f32 = 0.004;
    let mut mono = Vec::new();
    for &(frequency, seconds) in notes {
        let total = length(seconds);
        mono.extend((0..total).map(|at| {
            let t = at as f32 / RATE as f32;
            let edge = (at.min(total - 1 - at) as f32 / (RATE as f32 * EDGE)).min(1.0);
            let wave = (TAU * frequency * t).sin() + 0.2 * (TAU * frequency * 2.0 * t).sin();
            wave * edge * (-t * 9.0).exp() * 0.28
        }));
    }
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
/// The most Animalese one message makes, in seconds, its pauses included.
const MOST_SECONDS: f32 = 8.0;

/// Animalese: a short pitched blip for each letter of `text`, a pause for
/// each space, as Animal Crossing's villagers speak; `pitch` from 0.5 (low)
/// to 2 (high). Nothing for text without letters.
pub fn animalese(text: &str, pitch: f32) -> Vec<i16> {
    let pitch = pitch.clamp(0.5, 2.0);
    let mut mono = Vec::new();
    let mut letters = 0;
    for c in text.chars() {
        if letters >= MOST_LETTERS || mono.len() >= length(MOST_SECONDS) {
            break;
        }
        let lower = c.to_ascii_lowercase();
        if c.is_alphabetic() {
            letters += 1;
            let index = if lower.is_ascii_alphabetic() {
                (lower as u8 - b'a') as f32
            } else {
                (c as u32 % 26) as f32
            };
            // Vowels a little longer and lower, as speech.
            let vowel = matches!(lower, 'a' | 'e' | 'i' | 'o' | 'u');
            let frequency =
                300.0 * pitch * 2f32.powf((index % 12.0) / 24.0) * if vowel { 0.85 } else { 1.0 };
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
            if wanted
                .chars()
                .all(|c| c.is_alphanumeric() || c == ' ' || c == '\'')
            {
                lower.match_indices(&wanted).any(|(at, found)| {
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

// ---------------------------------------------------------------------------
// Keyboard Sounds' switches

/// Keyboard Sounds' switches: Classic is BACKCORD's own click; the rest are
/// real keyboards' recordings from Mechvibes (by Hai Nguyen, CC BY 4.0; see
/// `assets/keyboard-switches/CREDITS.md`), each key's press and release.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Switch {
    #[default]
    Classic,
    Blue,
    Brown,
    Red,
    Black,
    Topre,
    CrystalPurple,
    Oreo,
}

/// Which key a sound is for: the stabilised ones sound their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Letter,
    Space,
    Enter,
    Backspace,
}

/// The recordings' slots: five letters, then Space, Enter and Backspace,
/// each a press and a release, a quarter second apart.
const SLOT_SECONDS: f32 = 0.25;
const LETTERS: usize = 5;
const SLOTS: usize = (LETTERS + 3) * 2;

impl Switch {
    pub const ALL: [Self; 8] = [
        Self::Classic,
        Self::Blue,
        Self::Brown,
        Self::Red,
        Self::Black,
        Self::Topre,
        Self::CrystalPurple,
        Self::Oreo,
    ];

    /// By its place in [`Self::ALL`], as the preferences keep it.
    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or_default()
    }

    pub fn index(self) -> usize {
        self as usize
    }

    /// Its name, as the Switch menu lists it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Classic => "Classic",
            Self::Blue => "Cherry MX Blue (clicky)",
            Self::Brown => "Cherry MX Brown (tactile)",
            Self::Red => "Cherry MX Red (linear)",
            Self::Black => "Cherry MX Black (heavy linear)",
            Self::Topre => "Topre Purple Hybrid (rubber dome)",
            Self::CrystalPurple => "Everglide Crystal Purple (tactile)",
            Self::Oreo => "Everglide Oreo (linear)",
        }
    }

    /// Its recording, Ogg Opus, mono, 48 kHz, in [`SLOTS`] slots; none for
    /// Classic.
    fn recording(self) -> Option<&'static [u8]> {
        macro_rules! asset {
            ($name:literal) => {
                include_bytes!(concat!("../assets/keyboard-switches/", $name, ".opus"))
            };
        }
        Some(match self {
            Self::Classic => return None,
            Self::Blue => asset!("blue"),
            Self::Brown => asset!("brown"),
            Self::Red => asset!("red"),
            Self::Black => asset!("black"),
            Self::Topre => asset!("topre"),
            Self::CrystalPurple => asset!("crystal-purple"),
            Self::Oreo => asset!("oreo"),
        })
    }
}

/// A switch's press and release clips, mono, -1 to 1, in [`SLOTS`]' order.
type Clips = std::sync::Arc<Vec<Vec<f32>>>;

/// The clips of the switch that sounded last, decoded as it first does:
/// one takes up to 768 KB, and only the one chosen is heard.
struct Held(Option<(Switch, Option<Clips>)>);

impl Held {
    fn clips(&mut self, switch: Switch) -> Option<Clips> {
        if let Some((held, clips)) = &self.0
            && *held == switch
        {
            return clips.clone();
        }
        let clips = switch.recording().and_then(decode_clips);
        self.0 = Some((switch, clips.clone()));
        clips
    }
}

/// `switch`'s clips; none for Classic or one that won't decode.
fn clips(switch: Switch) -> Option<Clips> {
    static HELD: std::sync::Mutex<Held> = std::sync::Mutex::new(Held(None));
    HELD.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clips(switch)
}

#[cfg(feature = "discord")]
fn decode_clips(recording: &[u8]) -> Option<Clips> {
    let stereo = crate::soundboard::decode(recording).ok()?;
    let mono: Vec<f32> = stereo
        .chunks_exact(2)
        .map(|pair| f32::from(pair[0]) / f32::from(i16::MAX))
        .collect();
    let slot = length(SLOT_SECONDS);
    let clips: Vec<Vec<f32>> = (0..SLOTS)
        .map(|at| {
            let start = (at * slot).min(mono.len());
            let end = ((at + 1) * slot).min(mono.len());
            trimmed(&mono[start..end])
        })
        .collect();
    clips
        .iter()
        .all(|clip| !clip.is_empty())
        .then(|| std::sync::Arc::new(clips))
}

#[cfg(not(feature = "discord"))]
fn decode_clips(_: &[u8]) -> Option<Clips> {
    None
}

/// A slot's sound without the quiet around it: from a millisecond before
/// it's heard to its last audible sample.
fn trimmed(slot: &[f32]) -> Vec<f32> {
    let peak = slot
        .iter()
        .fold(0.0f32, |most, sample| most.max(sample.abs()));
    if peak <= 0.0 {
        return Vec::new();
    }
    let heard = |sample: &f32| sample.abs() > peak * 0.02;
    let first = slot.iter().position(heard).unwrap_or(0);
    let last = slot.iter().rposition(heard).unwrap_or(slot.len() - 1);
    slot[first.saturating_sub(length(0.001))..=last].to_vec()
}

/// `clip` played `rate` times as fast, added into `out` from `at`, at `gain`.
fn mix(out: &mut Vec<f32>, clip: &[f32], at: usize, rate: f32, gain: f32) {
    let count = (clip.len() as f32 / rate) as usize;
    if out.len() < at + count {
        out.resize(at + count, 0.0);
    }
    for index in 0..count {
        let place = index as f32 * rate;
        let low = place as usize;
        let high = (low + 1).min(clip.len() - 1);
        let part = place - low as f32;
        out[at + index] += (clip[low] * (1.0 - part) + clip[high] * part) * gain;
    }
}

/// Keyboard Sounds: `key`'s sound on `switch`, as 48 kHz interleaved
/// stereo: its press, then its release as a finger lifts, a little
/// different for each `seed` (which letter's recording, how fast and hard
/// it's struck, how long it's held). Classic, or a recording that won't
/// decode, clicks as BACKCORD always has.
pub fn key_sound(switch: Switch, key: Key, seed: u32) -> Vec<i16> {
    let Some(clips) = clips(switch) else {
        return key_click(seed);
    };
    let mut noise = Noise(seed.wrapping_mul(2_654_435_761).wrapping_add(0x9E37));
    let mut unit = || (noise.next() + 1.0) / 2.0;
    let pair = match key {
        Key::Letter => (unit() * LETTERS as f32) as usize % LETTERS,
        Key::Space => LETTERS,
        Key::Enter => LETTERS + 1,
        Key::Backspace => LETTERS + 2,
    };
    let rate = 0.97 + unit() * 0.06;
    let gain = 0.8 + unit() * 0.2;
    let held = length(0.065 + unit() * 0.05);
    let mut mono = Vec::new();
    mix(&mut mono, &clips[pair * 2], 0, rate, gain);
    mix(&mut mono, &clips[pair * 2 + 1], held, rate, gain * 0.85);
    stereo(&mono)
}

/// Decodes `switch`'s recording ahead of its first key, as it's chosen.
pub fn warm(switch: Switch) {
    let _ = clips(switch);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Loudness, brightness (zero crossings a second) and length of a
    /// stereo sound's left channel.
    fn traits(samples: &[i16]) -> (f32, f32, f32) {
        let left: Vec<f32> = samples
            .iter()
            .step_by(2)
            .map(|s| f32::from(*s) / 32768.0)
            .collect();
        let energy = (left.iter().map(|s| s * s).sum::<f32>() / left.len() as f32).sqrt();
        let crossings = left
            .windows(2)
            .filter(|pair| (pair[0] < 0.0) != (pair[1] < 0.0))
            .count();
        let seconds = left.len() as f32 / RATE as f32;
        (energy, crossings as f32 / seconds, seconds)
    }

    #[test]
    fn each_switch_sounds_its_own() {
        let mut heard = Vec::new();
        for switch in Switch::ALL {
            assert_eq!(Switch::from_index(switch.index()), switch);
            let letter = key_sound(switch, Key::Letter, 7);
            assert!(
                !letter.is_empty() && letter.len().is_multiple_of(2),
                "{switch:?}"
            );
            assert!(
                letter.len() < RATE as usize * 2,
                "{switch:?}: under a second"
            );
            if switch != Switch::Classic {
                assert!(clips(switch).is_some(), "{switch:?}'s recording decodes");
                // Space and Enter have their own recordings.
                assert_ne!(key_sound(switch, Key::Space, 7), letter, "{switch:?}");
                assert_ne!(key_sound(switch, Key::Enter, 7), letter, "{switch:?}");
                assert_ne!(key_sound(switch, Key::Backspace, 7), letter, "{switch:?}");
            }
            // Several letters together, as typing sounds.
            let typed: Vec<i16> = (0..12)
                .flat_map(|seed| key_sound(switch, Key::Letter, seed))
                .collect();
            heard.push((switch, traits(&typed)));
        }
        for (at, (a, (ea, za, la))) in heard.iter().enumerate() {
            for (b, (eb, zb, lb)) in &heard[at + 1..] {
                let apart = ((ea - eb) / ea.max(*eb)).abs()
                    + ((za - zb) / za.max(*zb)).abs()
                    + ((la - lb) / la.max(*lb)).abs();
                assert!(apart > 0.05, "{a:?} and {b:?} sound alike: {apart}");
            }
        }
        // Each press differs a little.
        assert_ne!(
            key_sound(Switch::Blue, Key::Letter, 1),
            key_sound(Switch::Blue, Key::Letter, 2)
        );
        // Classic is the click it always was.
        assert_eq!(key_sound(Switch::Classic, Key::Space, 3), key_click(3));
    }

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
        let pauses = animalese(&format!("a{}", ".".repeat(1_999)), 1.0);
        assert!(pauses.len() <= length(MOST_SECONDS + 0.2) * 2);
    }

    /// Another switch chosen, the one before's clips go; the same one's
    /// aren't decoded again.
    #[test]
    #[cfg(feature = "discord")]
    fn only_the_switch_heard_last_keeps_its_clips() {
        let mut held = Held(None);
        let blue = held.clips(Switch::Blue).expect("it decodes");
        let again = held.clips(Switch::Blue).expect("it decodes");
        assert!(std::sync::Arc::ptr_eq(&blue, &again), "decoded once");
        let kept = std::sync::Arc::downgrade(&blue);
        drop((blue, again));
        assert!(kept.upgrade().is_some(), "kept while it's the one heard");
        assert!(held.clips(Switch::Red).is_some());
        assert!(kept.upgrade().is_none(), "let go of for the next");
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
