//! Sounds made in BACKCORD, for its sound presets: a few notes on a small
//! grid, or a few seconds of the microphone cut to size. Either is mono at
//! 48 kHz until it's kept as an Ogg Opus file, as a file chosen is.

use std::{
    f32::consts::TAU,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::{audio_io::Input, fun_sounds::RATE};

/// The grid's steps, from the first heard to the last.
pub const STEPS: usize = 8;
/// The grid's notes, from the lowest.
pub const PITCHES: [&str; 8] = ["C5", "D5", "E5", "F5", "G5", "A5", "B5", "C6"];
/// Their frequencies, in Hz.
const HERTZ: [f32; 8] = [
    523.25, 587.33, 659.26, 698.46, 783.99, 880.0, 987.77, 1046.5,
];
/// How long a step may last, in ms.
pub const SHORTEST_STEP: u16 = 60;
pub const LONGEST_STEP: u16 = 400;
/// How long the last note rings after the grid's end, in seconds.
const RING: f32 = 0.4;
/// How long a note takes to start and to end, in seconds, so neither clicks.
const EDGE: f32 = 0.004;

/// The longest recording, in ms.
pub const LONGEST_MS: usize = 5_000;
/// The shortest piece of one that can be kept, in ms.
pub const SHORTEST_MS: usize = 100;
/// How long a recording's fades last at each end, in ms.
const FADE_MS: usize = 60;
/// A recording whose loudest sample is under this is silence.
const SILENCE: f32 = 0.004;
/// Samples to a millisecond.
const MS: usize = RATE as usize / 1000;
/// Samples read from the microphone at once: 20 ms.
const FRAME: usize = MS * 20;

/// How the grid's notes sound.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Timbre {
    #[default]
    Soft,
    Bell,
    Pluck,
    Game,
}

impl Timbre {
    pub const ALL: [Self; 4] = [Self::Soft, Self::Bell, Self::Pluck, Self::Game];

    /// Its partials: each one's frequency as a multiple of the note's, how
    /// loud it is, and how fast it dies away.
    fn partials(self) -> &'static [(f32, f32, f32)] {
        match self {
            Self::Soft => &[(1.0, 0.45, 5.0), (2.0, 0.08, 7.0)],
            Self::Bell => &[(1.0, 0.3, 4.0), (2.76, 0.16, 7.0), (5.4, 0.07, 12.0)],
            Self::Pluck => &[
                (1.0, 0.3, 9.0),
                (2.0, 0.15, 12.0),
                (3.0, 0.1, 16.0),
                (4.0, 0.07, 20.0),
            ],
            // A square wave's first partials.
            Self::Game => &[(1.0, 0.3, 3.0), (3.0, 0.1, 3.0), (5.0, 0.06, 3.0)],
        }
    }
}

/// A grid of notes: at each step one of [`PITCHES`], or none, and then the
/// note before rings on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notes {
    pub steps: [Option<u8>; STEPS],
    /// How long a step lasts, in ms.
    pub step_ms: u16,
    pub timbre: Timbre,
}

impl Default for Notes {
    fn default() -> Self {
        Self {
            steps: [None; STEPS],
            step_ms: 140,
            timbre: Timbre::default(),
        }
    }
}

impl Notes {
    /// The grid without what no grid made here has, as one read from a file
    /// may: a pitch that isn't there, or a step too long.
    pub fn tidied(mut self) -> Self {
        for step in &mut self.steps {
            *step = step.filter(|pitch| usize::from(*pitch) < PITCHES.len());
        }
        self.step_ms = self.step_ms.clamp(SHORTEST_STEP, LONGEST_STEP);
        self
    }

    pub fn is_empty(&self) -> bool {
        self.steps.iter().all(Option::is_none)
    }

    /// The notes as sound; nothing for an empty grid. The steps before the
    /// first note aren't waited for.
    pub fn sound(&self) -> Vec<f32> {
        let Some(first) = self.steps.iter().position(Option::is_some) else {
            return Vec::new();
        };
        let step = usize::from(self.step_ms.clamp(SHORTEST_STEP, LONGEST_STEP)) * MS;
        let ring = (RATE as f32 * RING) as usize;
        let mut sound = Vec::with_capacity((STEPS - first) * step + ring);
        let mut at = first;
        while at < STEPS {
            let next = (at + 1..STEPS)
                .find(|step| self.steps[*step].is_some())
                .unwrap_or(STEPS);
            let last = next == STEPS;
            let length = if last {
                step + ring
            } else {
                (next - at) * step
            };
            let hertz = self.steps[at]
                .and_then(|pitch| HERTZ.get(usize::from(pitch)))
                .copied()
                .unwrap_or(HERTZ[0]);
            note(self.timbre, hertz, length, &mut sound);
            at = next;
        }
        sound
    }
}

/// Adds a note of `length` samples to `sound`.
fn note(timbre: Timbre, hertz: f32, length: usize, sound: &mut Vec<f32>) {
    let edge = RATE as f32 * EDGE;
    sound.extend((0..length).map(|at| {
        let t = at as f32 / RATE as f32;
        let wave: f32 = timbre
            .partials()
            .iter()
            .map(|(times, loud, dies)| (TAU * hertz * times * t).sin() * loud * (-t * dies).exp())
            .sum();
        wave * (at.min(length - 1 - at) as f32 / edge).min(1.0)
    }));
}

/// The piece of `sound` from `from` to `to`, in ms, at least
/// [`SHORTEST_MS`] of it while there's that much, fading in and out if
/// `fade`.
pub fn cut(sound: &[f32], from: usize, to: usize, fade: bool) -> Vec<f32> {
    let shortest = SHORTEST_MS * MS;
    let end = (to * MS).max(shortest).min(sound.len());
    let start = (from * MS).min(end.saturating_sub(shortest));
    let mut piece = sound[start..end].to_vec();
    if fade {
        let length = piece.len();
        let edge = (FADE_MS * MS).min(length / 2).max(1);
        for (at, sample) in piece.iter_mut().enumerate() {
            *sample *= (at.min(length - 1 - at) as f32 / edge as f32).min(1.0);
        }
    }
    piece
}

/// How long `sound` lasts, in ms.
pub fn length_ms(sound: &[f32]) -> usize {
    sound.len() / MS
}

/// Whether there's nothing to hear in `sound`.
pub fn silent(sound: &[f32]) -> bool {
    sound.iter().all(|sample| sample.abs() < SILENCE)
}

/// How loud `sound` is along its length, in `bars` pieces from 0 to 1, the
/// loudest at 1; all 0 for silence.
pub fn shape(sound: &[f32], bars: usize) -> Vec<f32> {
    let piece = sound.len().div_ceil(bars.max(1)).max(1);
    let mut peaks: Vec<f32> = sound
        .chunks(piece)
        .map(|part| part.iter().fold(0f32, |most, one| most.max(one.abs())))
        .collect();
    peaks.resize(bars, 0.0);
    let loudest = peaks.iter().fold(0f32, |most, peak| most.max(*peak));
    let scale = if loudest < SILENCE {
        0.0
    } else {
        1.0 / loudest
    };
    for peak in &mut peaks {
        *peak *= scale;
    }
    peaks
}

/// Plays `sound` once on `speaker`, as every sound made here
/// ([`crate::sounds::play_made`]): not while every sound is off.
pub fn play(sound: &[f32], volume: f32, speaker: Option<&str>) -> bool {
    crate::sounds::play_made(crate::fun_sounds::stereo(sound), volume, speaker)
}

/// `sound` as an Ogg Opus file; silence is refused.
pub fn encode(sound: &[f32]) -> Result<Vec<u8>> {
    anyhow::ensure!(!silent(sound), "there's nothing to hear");
    Ok(crate::recorder::from_samples(sound)?.ogg)
}

/// What a recording does now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Recording,
    /// Stopped, with the sound there.
    Ready,
    /// The microphone didn't open.
    Failed,
}

/// Up to [`LONGEST_MS`] of the microphone, recorded on the person's click.
/// Dropped, it stops, and the sound goes.
pub struct Take {
    shared: Arc<Mutex<Taken>>,
}

struct Taken {
    state: State,
    sound: Vec<f32>,
}

fn locked(shared: &Mutex<Taken>) -> MutexGuard<'_, Taken> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Take {
    /// Records `microphone`, a device id from [`crate::voice::State`], or
    /// the system default for none. Tests (`test-fixtures`) open no device:
    /// a second of a tone is there at once, and it records until stopped.
    pub fn record(microphone: Option<String>) -> Self {
        let take = Self::with(State::Recording, Vec::new());
        if cfg!(feature = "test-fixtures") {
            note(
                Timbre::Soft,
                HERTZ[0],
                1000 * MS,
                &mut locked(&take.shared).sound,
            );
            return take;
        }
        if crate::hardening::refusal(crate::hardening::Device::Microphone).is_some() {
            locked(&take.shared).state = State::Failed;
            return take;
        }
        let shared = take.shared.clone();
        let spawned = std::thread::Builder::new()
            .name("backcord-sound-maker".into())
            .spawn(move || {
                if let Err(error) = listen(microphone.as_deref(), &shared) {
                    tracing::warn!(error = format!("{error:#}"), "could not record a sound");
                    let mut taken = locked(&shared);
                    if taken.state == State::Recording {
                        taken.state = State::Failed;
                    }
                }
            });
        if spawned.is_err() {
            locked(&take.shared).state = State::Failed;
        }
        take
    }

    fn with(state: State, sound: Vec<f32>) -> Self {
        Self {
            shared: Arc::new(Mutex::new(Taken { state, sound })),
        }
    }

    pub fn state(&self) -> State {
        locked(&self.shared).state
    }

    /// Stops recording, at once: its thread lets go of the microphone after
    /// its last read.
    pub fn stop(&self) {
        let mut taken = locked(&self.shared);
        if taken.state == State::Recording {
            taken.state = State::Ready;
        }
    }

    /// What it recorded so far.
    pub fn sound(&self) -> Vec<f32> {
        locked(&self.shared).sound.clone()
    }

    /// How long that lasts, in ms.
    pub fn length_ms(&self) -> usize {
        length_ms(&locked(&self.shared).sound)
    }

    /// How loud it is along its length, as [`shape`].
    pub fn shape(&self, bars: usize) -> Vec<f32> {
        shape(&locked(&self.shared).sound, bars)
    }
}

impl Drop for Take {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Records into `shared` until it's stopped or full.
fn listen(microphone: Option<&str>, shared: &Mutex<Taken>) -> Result<()> {
    let recording = || locked(shared).state == State::Recording;
    // Stopped already, it opens no microphone.
    if !recording() {
        return Ok(());
    }
    let open =
        |device| Input::<f32>::open(device, "Sound maker", RATE, 1, Duration::from_millis(20));
    let mut input = open(microphone)
        .or_else(|_| open(None))
        .context("could not open the microphone")?;
    let mut frame = [0f32; FRAME];
    loop {
        // Stopped while the microphone was opening, it reads nothing.
        if !recording() {
            return Ok(());
        }
        let read = input.read(&mut frame);
        let mut taken = locked(shared);
        if taken.state != State::Recording {
            return Ok(());
        }
        if let Err(error) = read {
            if taken.sound.is_empty() {
                return Err(error);
            }
            // What came before the microphone went is kept.
            taken.state = State::Ready;
            return Ok(());
        }
        taken.sound.extend_from_slice(&frame);
        if length_ms(&taken.sound) >= LONGEST_MS {
            taken.state = State::Ready;
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(ms: usize) -> Vec<f32> {
        (0..ms * MS)
            .map(|at| (TAU * 440.0 * at as f32 / RATE as f32).sin() * 0.5)
            .collect()
    }

    fn grid(steps: &[(usize, u8)]) -> Notes {
        let mut notes = Notes::default();
        for (at, pitch) in steps {
            notes.steps[*at] = Some(*pitch);
        }
        notes
    }

    #[test]
    fn each_timbre_makes_a_file_backcord_plays() {
        assert!(Notes::default().sound().is_empty());
        for timbre in Timbre::ALL {
            let notes = Notes {
                timbre,
                ..grid(&[(0, 0), (2, 4), (3, 7)])
            };
            let sound = notes.sound();
            assert!(sound.iter().all(|sample| sample.abs() <= 1.0), "{timbre:?}");
            let file = encode(&sound).expect("a file");
            let seconds = crate::sounds::check(&file).expect("one BACKCORD plays");
            let whole = sound.len() as f32 / RATE as f32;
            assert!((seconds - whole).abs() < 0.1, "{seconds} of {whole}");
        }
    }

    /// The longest grid is one the presets play whole.
    #[test]
    fn a_blank_step_lets_the_note_before_ring() {
        let step = |notes: &Notes| usize::from(notes.step_ms) * MS;
        let ring = (RATE as f32 * RING) as usize;
        let two = grid(&[(0, 0), (4, 2)]);
        assert_eq!(two.sound().len(), 5 * step(&two) + ring);
        let late = grid(&[(6, 3)]);
        assert_eq!(late.sound().len(), step(&late) + ring, "not waited for");
        let longest = Notes {
            step_ms: LONGEST_STEP,
            ..grid(&[(0, 0), (7, 1)])
        };
        assert!(length_ms(&longest.sound()) < LONGEST_MS);
    }

    #[test]
    fn a_grid_from_a_file_is_put_right() {
        let read: Notes = serde_json::from_str(
            r#"{"steps": [9, 1, null, null, null, null, null, 200], "step_ms": 60000}"#,
        )
        .expect("read");
        let tidied = read.clone().tidied();
        assert_eq!(tidied.steps[..2], [None, Some(1)]);
        assert_eq!(tidied.steps[7], None);
        assert_eq!(tidied.step_ms, LONGEST_STEP);
        assert!(length_ms(&read.sound()) < LONGEST_MS, "even untidied");
    }

    #[test]
    fn a_cut_keeps_what_is_between_its_ends() {
        let sound = tone(1000);
        assert_eq!(length_ms(&cut(&sound, 200, 700, false)), 500);
        assert_eq!(
            cut(&sound, 0, 5000, false),
            sound,
            "no further than it goes"
        );
        assert_eq!(length_ms(&cut(&sound, 900, 100, false)), SHORTEST_MS);
        assert_eq!(length_ms(&cut(&sound, 990, 1000, false)), SHORTEST_MS);
        assert!(cut(&[], 0, 100, true).is_empty());
        let faded = cut(&sound, 0, 1000, true);
        assert_eq!((faded[0], faded[faded.len() - 1]), (0.0, 0.0));
        assert_eq!(faded[sound.len() / 2], sound[sound.len() / 2]);
    }

    #[test]
    fn silence_is_refused_and_has_no_shape() {
        let nothing = vec![0.001; RATE as usize];
        assert!(encode(&nothing).is_err());
        assert!(encode(&[]).is_err());
        assert_eq!(shape(&nothing, 4), [0.0; 4]);
        let bars = shape(&tone(400), 4);
        assert_eq!(bars.len(), 4);
        assert!(bars.iter().all(|bar| (0.9..=1.0).contains(bar)), "{bars:?}");
    }

    #[test]
    fn a_stopped_take_keeps_its_sound_and_records_no_more() {
        let take = Take::with(State::Recording, tone(300));
        take.stop();
        assert_eq!((take.state(), take.length_ms()), (State::Ready, 300));
        // Its thread, should it start only now, opens no microphone.
        listen(None, &take.shared).expect("nothing to do");
        assert_eq!(take.length_ms(), 300);
        let failed = Take::with(State::Failed, Vec::new());
        failed.stop();
        assert_eq!(failed.state(), State::Failed);
    }
}
