//! Room mode: each voice in a Discord call heard from where it was put on
//! a square around this account, which sits at its middle. Left and right
//! pan it, with the far ear hearing it a little later as a head does; the
//! back muffles it and takes it down a little, as does distance. Stereo,
//! as a music bot's, keeps its left and right around its place. A room's
//! reverb, as loud as chosen, goes over the whole call. Off unless turned
//! on; nobody placed is heard as they come.

use std::{
    collections::{HashMap, HashSet},
    sync::{LazyLock, RwLock},
};

use crate::voice_compressor::{rung_out, sample};

static ON: crate::shared::Shared<bool> = crate::shared::Shared::<bool>::new(false);
/// Where each person is, by Discord user id: left -1 to right 1, front -1
/// to back 1.
static PLACES: LazyLock<RwLock<HashMap<String, (f32, f32)>>> = LazyLock::new(RwLock::default);
/// The reverb's share, 0 to 1, as f32 bits.
static REVERB: crate::shared::Shared<u32> = crate::shared::Shared::<u32>::new(0);

/// Turns room mode on or off.
pub fn set_on(on: bool) {
    ON.store(on);
}

/// Whether room mode is on.
pub fn on() -> bool {
    ON.load()
}

/// Puts `person` at `x` (left -1 to right 1) and `y` (front -1 to back
/// 1); the middle is as they come.
pub fn set_place(person: &str, x: f32, y: f32) {
    let (x, y) = (x.clamp(-1.0, 1.0), y.clamp(-1.0, 1.0));
    let mut places = PLACES.write().unwrap();
    if x.abs() < 0.01 && y.abs() < 0.01 {
        places.remove(person);
    } else {
        places.insert(person.to_owned(), (x, y));
    }
}

/// Where `person` is; the middle unless placed.
pub fn place(person: &str) -> (f32, f32) {
    PLACES
        .read()
        .unwrap()
        .get(person)
        .copied()
        .unwrap_or_default()
}

/// Sets the reverb's share, 0 to 1.
pub fn set_reverb(amount: f32) {
    REVERB.store(amount.clamp(0.0, 1.0).to_bits());
}

/// The reverb's share, 0 to 1.
pub fn reverb() -> f32 {
    f32::from_bits(REVERB.load())
}

/// The most the far ear hears later, in samples at 48 kHz: 0.65 ms, a
/// head's width.
const MOST_DELAY: usize = 31;
/// A voice not heard for this many 20 ms frames is forgotten.
const FORGET_AFTER: u32 = 50;
/// A voice whose sides carry more than this of its middle is stereo, such
/// as a music bot's: a Discord microphone's are the same.
const STEREO: f32 = 0.001;
/// It's taken for stereo once this many more of its frames were than
/// weren't: 100 ms, as one frame can differ after a lost packet.
const STEREO_FRAMES: u8 = 5;
/// How much nearer the middle stereo goes than a voice put at a side, so
/// its two channels still have room beside each other there.
const NARROW: f32 = 0.4;

/// The room's state across frames: each voice's last samples, for the far
/// ear's delay, and its muffling; the reverb's.
#[derive(Default)]
pub struct Room {
    voices: HashMap<u64, Voice>,
    /// Who was found to send stereo, for as long as the call lasts: each
    /// time they speak again they're as wide from the first sample.
    stereo: HashSet<u64>,
    /// Made as the reverb turns up, dropped as it goes to nothing.
    reverb: Option<Box<Reverb>>,
}

#[derive(Default)]
struct Voice {
    /// The last samples, left and right, for the far ear.
    history: Vec<(f32, f32)>,
    /// How many more frames had channels that differ than not: at
    /// [`STEREO_FRAMES`] it's stereo from then on.
    stereo: u8,
    /// How far apart its channels are placed, 0 for mono to 1.
    width: f32,
    /// Where the last frame was put, none before the first.
    at: Option<(f32, f32)>,
    /// The back's low-pass, per ear.
    muffled: (f32, f32),
    idle: u32,
}

/// Constant-power gains for `x`, the middle at full in both ears.
fn pan(x: f32) -> (f32, f32) {
    let angle = (x + 1.0) * std::f32::consts::FRAC_PI_4;
    let root2 = std::f32::consts::SQRT_2;
    (
        (angle.cos() * root2).min(1.0),
        (angle.sin() * root2).min(1.0),
    )
}

/// Where a voice put at `x` is heard from, its channels `width` apart.
fn middle(x: f32, width: f32) -> f32 {
    x * (1.0 - NARROW * width)
}

/// How much each ear, the left first, hears of the left and the right
/// channel of a voice at `x`. Its channels are two points beside each
/// other: at the ears in the middle, nearer together at a side. With both
/// channels the same it's as loud in each ear as one point there.
fn ears(x: f32, width: f32) -> [[f32; 2]; 2] {
    let middle = middle(x, width);
    let half = width * (1.0 - x.abs() * (1.0 - NARROW));
    let (left_near, left_far) = pan(middle - half);
    let (right_far, right_near) = pan(middle + half);
    let (left, right) = pan(middle);
    let shares = |of_left: f32, of_right: f32, level: f32| {
        let (of_left, of_right) = (of_left.max(0.0), of_right.max(0.0));
        let both = of_left + of_right;
        if both < 1e-6 {
            [level / 2.0; 2]
        } else {
            [of_left / both * level, of_right / both * level]
        }
    };
    [
        shares(left_near, right_far, left),
        shares(left_far, right_near, right),
    ]
}

/// How a voice sounds from where it is.
#[derive(PartialEq)]
struct Heard {
    /// Each ear's share of each channel, as [`ears`] has them, at the
    /// distance's gain.
    shares: [[f32; 2]; 2],
    /// The far ear's delay, in samples, and whether that's the right one.
    delay: usize,
    right_far: bool,
    /// The back's low-pass: 0 lets all through, near 1 muffles.
    muffle: f32,
}

impl Heard {
    fn from(x: f32, y: f32, width: f32) -> Self {
        // Distance takes up to a third off; the back a quarter more.
        let distance = (x * x + y * y).sqrt() / std::f32::consts::SQRT_2;
        let behind = y.max(0.0);
        let gain = (1.0 - distance / 3.0) * (1.0 - behind / 4.0);
        Self {
            shares: ears(x, width).map(|ear| ear.map(|share| share * gain)),
            delay: (middle(x, width).abs() * MOST_DELAY as f32).round() as usize,
            right_far: x < 0.0,
            muffle: behind * 0.7,
        }
    }

    /// What the left and the right ear hear at `index` of `pairs`, which
    /// follow `history`.
    fn at(&self, index: usize, pairs: &[(f32, f32)], history: &[(f32, f32)]) -> (f32, f32) {
        let now = pairs[index];
        // What the far ear hears now: `delay` samples ago.
        let late = if index >= self.delay {
            pairs[index - self.delay]
        } else {
            let back = self.delay - index;
            if back <= history.len() {
                history[history.len() - back]
            } else {
                (0.0, 0.0)
            }
        };
        let (at_left, at_right) = if self.right_far {
            (now, late)
        } else {
            (late, now)
        };
        let hears = |[of_left, of_right]: [f32; 2], (left, right): (f32, f32)| {
            left * of_left + right * of_right
        };
        (
            hears(self.shares[0], at_left),
            hears(self.shares[1], at_right),
        )
    }
}

impl Room {
    /// `user`'s 20 ms of interleaved stereo, from where they were put; none
    /// when they're in the middle, as they come. Stereo keeps its left and
    /// right around that place.
    pub fn place(&mut self, user: u64, samples: &[i16]) -> Option<Vec<i16>> {
        let (x, y) = place(&crate::volume::IdText::new(user));
        if x == 0.0 && y == 0.0 {
            self.voices.remove(&user);
            return None;
        }
        let known = self.stereo.contains(&user);
        let voice = self.voices.entry(user).or_insert_with(|| Voice {
            stereo: if known { STEREO_FRAMES } else { 0 },
            width: if known { 1.0 } else { 0.0 },
            ..Voice::default()
        });
        voice.idle = 0;
        if voice.stereo < STEREO_FRAMES {
            voice.stereo = if crate::volume::stereo_spread(samples) > STEREO {
                voice.stereo + 1
            } else {
                voice.stereo.saturating_sub(1)
            };
            if voice.stereo == STEREO_FRAMES {
                self.stereo.insert(user);
            }
        }
        let width = if voice.stereo == STEREO_FRAMES {
            1.0
        } else {
            0.0
        };
        // Found to be stereo, or put elsewhere, it goes from how it sounded
        // to how it does now over this frame, its delay too, so nothing
        // clicks.
        let (was_x, was_y) = voice.at.replace((x, y)).unwrap_or((x, y));
        let before = Heard::from(was_x, was_y, voice.width);
        let after = Heard::from(x, y, width);
        let moves = before != after;
        voice.width = width;
        let pairs: Vec<(f32, f32)> = samples
            .chunks_exact(2)
            .map(|pair| (f32::from(pair[0]), f32::from(pair[1])))
            .collect();
        let frames = pairs.len().max(1) as f32;
        let mut out = Vec::with_capacity(samples.len());
        for index in 0..pairs.len() {
            let (mut heard_left, mut heard_right) = after.at(index, &pairs, &voice.history);
            let mut muffle = after.muffle;
            if moves {
                let along = (index + 1) as f32 / frames;
                let (left, right) = before.at(index, &pairs, &voice.history);
                heard_left = left + (heard_left - left) * along;
                heard_right = right + (heard_right - right) * along;
                muffle = before.muffle + (muffle - before.muffle) * along;
            }
            let (low_left, low_right) = &mut voice.muffled;
            *low_left += (heard_left - *low_left) * (1.0 - muffle);
            *low_right += (heard_right - *low_right) * (1.0 - muffle);
            out.push(sample(*low_left));
            out.push(sample(*low_right));
        }
        let keep = pairs.len().min(MOST_DELAY);
        voice.history.clear();
        voice
            .history
            .extend_from_slice(&pairs[pairs.len() - keep..]);
        Some(out)
    }

    /// Ends a 20 ms frame: voices not heard for a second are forgotten.
    pub fn end_frame(&mut self) {
        self.voices.retain(|_, voice| {
            voice.idle += 1;
            voice.idle <= FORGET_AFTER
        });
    }

    /// Adds the room's reverb, at `amount` (0 to 1), to 20 ms of
    /// interleaved stereo.
    pub fn reverberate(&mut self, frame: &mut [i16], amount: f32) {
        if amount <= 0.0 {
            self.reverb = None;
            return;
        }
        self.reverb
            .get_or_insert_with(Box::default)
            .process(frame, amount);
    }

    /// Forgets all that sounds, as room mode turns off; who sends stereo
    /// stays known.
    pub fn clear(&mut self) {
        self.voices.clear();
        self.reverb = None;
    }
}

/// A comb filter with damping, as Freeverb's.
struct Comb {
    buffer: Vec<f32>,
    at: usize,
    store: f32,
}

impl Comb {
    fn new(length: usize) -> Self {
        Self {
            buffer: vec![0.0; length],
            at: 0,
            store: 0.0,
        }
    }

    fn process(&mut self, input: f32, feedback: f32, damp: f32) -> f32 {
        let output = self.buffer[self.at];
        self.store = rung_out(output * (1.0 - damp) + self.store * damp);
        self.buffer[self.at] = input + self.store * feedback;
        self.at = (self.at + 1) % self.buffer.len();
        output
    }
}

/// An all-pass, as Freeverb's.
struct AllPass {
    buffer: Vec<f32>,
    at: usize,
}

impl AllPass {
    fn new(length: usize) -> Self {
        Self {
            buffer: vec![0.0; length],
            at: 0,
        }
    }

    fn process(&mut self, input: f32) -> f32 {
        let buffered = self.buffer[self.at];
        let output = buffered - input;
        self.buffer[self.at] = rung_out(input + buffered * 0.5);
        self.at = (self.at + 1) % self.buffer.len();
        output
    }
}

/// Freeverb's combs and all-passes for each ear, the right's a little
/// longer so the room sounds wide.
struct Reverb {
    combs: [Vec<Comb>; 2],
    passes: [Vec<AllPass>; 2],
}

const COMBS: [usize; 6] = [1557, 1617, 1491, 1422, 1277, 1356];
const PASSES: [usize; 3] = [556, 441, 341];
const SPREAD: usize = 23;

impl Default for Reverb {
    fn default() -> Self {
        let ear = |spread: usize| {
            (
                COMBS
                    .iter()
                    .map(|length| Comb::new(length + spread))
                    .collect(),
                PASSES
                    .iter()
                    .map(|length| AllPass::new(length + spread))
                    .collect(),
            )
        };
        let (left_combs, left_passes) = ear(0);
        let (right_combs, right_passes) = ear(SPREAD);
        Self {
            combs: [left_combs, right_combs],
            passes: [left_passes, right_passes],
        }
    }
}

impl Reverb {
    fn process(&mut self, frame: &mut [i16], amount: f32) {
        // A larger room as it goes up: longer tails, less damping.
        let feedback = 0.7 + amount * 0.18;
        let damp = 0.4 - amount * 0.2;
        let wet = amount * 0.9;
        let dry = 1.0 - amount * 0.35;
        for pair in frame.chunks_exact_mut(2) {
            let input = (f32::from(pair[0]) + f32::from(pair[1])) * 0.015;
            for (ear, value) in pair.iter_mut().enumerate() {
                let mut out: f32 = self.combs[ear]
                    .iter_mut()
                    .map(|comb| comb.process(input, feedback, damp))
                    .sum();
                for pass in &mut self.passes[ear] {
                    out = pass.process(out);
                }
                *value = sample(f32::from(*value) * dry + out * wet);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(samples: impl Iterator<Item = i16>) -> f32 {
        samples.map(|sample| f32::from(sample).abs()).sum()
    }

    #[test]
    fn a_voice_on_the_left_is_heard_in_the_left_ear() {
        let tone: Vec<i16> = (0..960)
            .flat_map(|at| {
                let sample = ((at as f32 * 0.05).sin() * 8000.0) as i16;
                [sample, sample]
            })
            .collect();
        set_place("41", -1.0, 0.0);
        let mut room = Room::default();
        let placed = room.place(41, &tone).expect("placed");
        let left = level(placed.iter().step_by(2).copied());
        let right = level(placed.iter().skip(1).step_by(2).copied());
        assert!(left > right * 10.0, "left {left}, right {right}");
        // In the middle, as it comes.
        set_place("41", 0.0, 0.0);
        assert!(room.place(41, &tone).is_none());
    }

    /// A music bot's left and right stay apart wherever it's put: both were
    /// made one.
    #[test]
    fn stereo_keeps_its_left_and_right_where_its_put() {
        let only = |channel: usize| -> Vec<i16> {
            (0..1920)
                .map(|at| {
                    let sample = ((at / 2) as f32 * 0.05).sin() * 8000.0;
                    if at % 2 == channel { sample as i16 } else { 0 }
                })
                .collect()
        };
        // Each ear's level once it's known to be stereo.
        let heard = |x: f32, y: f32, channel: usize| {
            set_place("44", x, y);
            let mut room = Room::default();
            for _ in 0..STEREO_FRAMES {
                room.place(44, &only(channel)).expect("placed");
            }
            let placed = room.place(44, &only(channel)).expect("placed");
            [0, 1].map(|ear| level(placed.iter().skip(ear).step_by(2).copied()))
        };
        // In front, each channel in its own ear.
        let ([left, crossed], [other, right]) = (heard(0.0, -1.0, 0), heard(0.0, -1.0, 1));
        assert!(left > crossed * 100.0 && right > other * 100.0);
        // At either side, the far ear still has its own channel alone.
        let (near, far) = (heard(1.0, 0.0, 1), heard(1.0, 0.0, 0));
        assert!(
            far[0] > near[0] * 10.0 && far[0] > far[1] / 4.0,
            "{near:?} {far:?}"
        );
        let (near, far) = (heard(-1.0, 0.0, 0), heard(-1.0, 0.0, 1));
        assert!(
            far[1] > near[1] * 10.0 && far[1] > far[0] / 4.0,
            "{near:?} {far:?}"
        );
        set_place("44", 0.0, 0.0);
    }

    /// One frame whose channels differ, as after a lost packet, doesn't make
    /// a microphone stereo for the rest of the call.
    #[test]
    fn one_odd_frame_doesnt_make_a_voice_stereo() {
        let mono = [4000i16; 1920];
        let odd: Vec<i16> = [4000i16, 0].repeat(960);
        set_place("45", 0.5, 0.0);
        let mut room = Room::default();
        for _ in 0..20 {
            for frame in [&odd[..], &mono, &mono] {
                room.place(45, frame).expect("placed");
                assert_eq!(room.voices[&45].width, 0.0);
            }
        }
        set_place("45", 0.0, 0.0);
    }

    /// A voice found to be stereo, or dragged elsewhere, goes there without
    /// a step: the far ear's delay jumped by up to 12 samples.
    #[test]
    fn a_voice_moves_without_a_step() {
        // The tone's own step from one sample to the next, at the most.
        const STEP: i32 = 400;
        for start in 0..8u8 {
            let mut room = Room::default();
            let mut time = f32::from(start) * 0.8;
            let mut before: Option<[i16; 2]> = None;
            for frame in 0..STEREO_FRAMES + 8 {
                let (x, y) = match frame.saturating_sub(STEREO_FRAMES) {
                    0..=2 => (0.5, 0.0),
                    3..=4 => (-0.5, 0.0),
                    _ => (0.9, 0.4),
                };
                set_place("47", x, y);
                let tone: Vec<i16> = (0..960)
                    .flat_map(|_| {
                        time += 0.05;
                        [time, time + 0.4].map(|turn| (turn.sin() * 8000.0) as i16)
                    })
                    .collect();
                let placed = room.place(47, &tone).expect("placed");
                for (index, both) in placed.chunks_exact(2).enumerate() {
                    let both = [both[0], both[1]];
                    // The far ear's first samples start from nothing.
                    let started = frame > 0 || index > MOST_DELAY;
                    if let Some(before) = before.replace(both).filter(|_| started) {
                        for (ear, (now, before)) in both.into_iter().zip(before).enumerate() {
                            let step = i32::from(now) - i32::from(before);
                            assert!(
                                step.abs() <= STEP * 3 / 2,
                                "{start}, frame {frame}, sample {index}, ear {ear}: {step}"
                            );
                        }
                    }
                }
            }
            assert_eq!(room.voices[&47].width, 1.0, "found to be stereo");
        }
        set_place("47", 0.0, 0.0);
    }

    /// Someone in stereo who speaks again after a silence, or once they were
    /// in the middle or room mode was off, is as wide at once: they started
    /// in one point each time, and opened up 100 ms later.
    #[test]
    fn stereo_stays_as_wide_after_a_silence() {
        let left: Vec<i16> = [4000i16, 0].repeat(960);
        set_place("46", 0.0, -1.0);
        let mut room = Room::default();
        for _ in 0..=STEREO_FRAMES {
            room.place(46, &left).expect("placed");
        }
        let silence = |room: &mut Room| {
            for _ in 0..=FORGET_AFTER {
                room.end_frame();
            }
        };
        let middle = |room: &mut Room| {
            set_place("46", 0.0, 0.0);
            assert!(room.place(46, &left).is_none());
            set_place("46", 0.0, -1.0);
        };
        let away: [&dyn Fn(&mut Room); 3] = [&silence, &middle, &Room::clear];
        for go in away {
            go(&mut room);
            assert!(!room.voices.contains_key(&46), "its sound is let go of");
            let placed = room.place(46, &left).expect("placed");
            let ear = |ear: usize| level(placed.iter().skip(ear).step_by(2).copied());
            assert!(ear(0) > ear(1) * 100.0, "left {}, right {}", ear(0), ear(1));
        }
        set_place("46", 0.0, 0.0);
    }

    /// Once nobody speaks the reverb rings out to nothing, rather than go
    /// round for ever as numbers slow to reckon with.
    #[test]
    fn the_reverb_rings_out() {
        let mut room = Room::default();
        let mut frame = vec![8_000i16; 1920];
        room.reverberate(&mut frame, 1.0);
        for _ in 0..50 * 40 {
            room.reverberate(&mut [0; 1920], 1.0);
        }
        let reverb = room.reverb.as_ref().expect("still on");
        let combs = reverb.combs.iter().flatten().flat_map(|comb| &comb.buffer);
        let passes = reverb.passes.iter().flatten().flat_map(|pass| &pass.buffer);
        assert!(combs.chain(passes).all(|&sample| sample == 0.0));
    }

    #[test]
    fn the_back_is_quieter_than_the_front() {
        let tone: Vec<i16> = (0..960)
            .flat_map(|at| {
                let sample = ((at as f32 * 0.9).sin() * 8000.0) as i16;
                [sample, sample]
            })
            .collect();
        set_place("42", 0.0, -1.0);
        set_place("43", 0.0, 1.0);
        let mut room = Room::default();
        let front = level(room.place(42, &tone).unwrap().into_iter());
        let back = level(room.place(43, &tone).unwrap().into_iter());
        assert!(back < front * 0.7, "front {front}, back {back}");
    }

    #[test]
    fn reverb_rings_on_after_the_voice_stops() {
        let mut room = Room::default();
        let mut loud: Vec<i16> = (0..1920)
            .map(|at| ((at as f32 * 0.3).sin() * 12000.0) as i16)
            .collect();
        room.reverberate(&mut loud, 0.8);
        let mut silence = vec![0i16; 1920];
        room.reverberate(&mut silence, 0.8);
        assert!(level(silence.iter().copied()) > 0.0, "a tail");
        // Off: nothing added, and the tail forgotten.
        let mut quiet = vec![0i16; 1920];
        room.reverberate(&mut quiet, 0.0);
        assert!(quiet.iter().all(|sample| *sample == 0));
    }
}
