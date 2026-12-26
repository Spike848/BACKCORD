//! Hear the difference: five seconds of the microphone, recorded on the
//! person's click, played back through each noise suppressor. The recording
//! is the microphone as it came, kept in memory alone and gone with the
//! [`Trial`]; each playing cleans it anew, with the strength chosen now, so
//! what's heard is what a call would send but for the echo reduction, the
//! gate and the effects.

use std::{
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::Duration,
};

use backcord_discord::voice::SAMPLE_RATE;

use crate::{
    audio_io::LastingOutput,
    discord_audio::open_microphone,
    noise::{BLOCK, Denoiser, PAIR, Sent, Suppressor},
};

/// How long it records.
pub const SECONDS: usize = 5;

/// What a trial does now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Recording,
    /// Recorded, and silent.
    Ready,
    Playing(Suppressor),
    /// The microphone didn't open.
    Failed,
    /// Recorded, but the speakers didn't open.
    Unplayable,
}

/// A recording to compare the suppressors on. Dropped, it stops, and the
/// sound goes.
pub struct Trial {
    shared: Arc<Shared>,
}

struct Shared {
    stop: AtomicBool,
    /// Which playing goes on: another one, or a stop, ends those before.
    turn: AtomicU32,
    kept: Mutex<Kept>,
}

struct Kept {
    state: State,
    /// Mono at [`SAMPLE_RATE`].
    sound: Arc<Vec<i16>>,
}

impl Shared {
    fn new() -> Self {
        Self {
            stop: AtomicBool::new(false),
            turn: AtomicU32::new(0),
            kept: Mutex::new(Kept {
                state: State::Recording,
                sound: Arc::default(),
            }),
        }
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The recording is done.
    fn recorded(&self, sound: Vec<i16>) {
        *self.kept() = Kept {
            state: State::Ready,
            sound: Arc::new(sound),
        };
    }

    fn failed(&self) {
        self.kept().state = State::Failed;
    }

    /// Starts a playing: its turn and the sound, once there's one.
    fn begin(&self, suppressor: Suppressor) -> Option<(u32, Arc<Vec<i16>>)> {
        let mut kept = self.kept();
        if matches!(kept.state, State::Recording | State::Failed) {
            return None;
        }
        kept.state = State::Playing(suppressor);
        let turn = self.turn.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        Some((turn, kept.sound.clone()))
    }

    fn goes_on(&self, turn: u32) -> bool {
        !self.stop.load(Ordering::Relaxed) && self.turn.load(Ordering::Relaxed) == turn
    }

    /// A playing ended by itself; one after it says its own state.
    fn ended(&self, turn: u32, state: State) {
        let mut kept = self.kept();
        if self.goes_on(turn) {
            kept.state = state;
        }
    }

    fn play(
        &self,
        turn: u32,
        sound: &[i16],
        suppressor: Suppressor,
        speaker: Option<&str>,
    ) -> anyhow::Result<()> {
        let mut output = LastingOutput::<i16>::open(
            speaker,
            "BACKCORD noise comparison",
            SAMPLE_RATE,
            2,
            Some(Duration::from_millis(100)),
        )?;
        let mut out = [0i16; PAIR * BLOCK * 2];
        clean(
            sound,
            suppressor,
            crate::noise::limit(),
            crate::noise::maximum(),
            |heard| {
                if !self.goes_on(turn) {
                    return false;
                }
                let volume = crate::volume::speakers();
                for (both, sample) in out.chunks_exact_mut(2).zip(heard) {
                    let value = (f32::from(*sample) * volume).clamp(-32768.0, 32767.0);
                    both.fill(value as i16);
                }
                output.write(&out);
                true
            },
        );
        if self.goes_on(turn) {
            output.drain();
        } else {
            output.flush();
        }
        Ok(())
    }
}

impl Trial {
    /// Records `microphone`, a device id from [`crate::voice::State`], or
    /// the system default for none, for [`SECONDS`]. Tests
    /// (`test-fixtures`) open no device: it has recorded silence at once.
    pub fn record(microphone: Option<String>) -> Self {
        let shared = Arc::new(Shared::new());
        let trial = Self {
            shared: shared.clone(),
        };
        if cfg!(feature = "test-fixtures") {
            shared.recorded(vec![0; PAIR * BLOCK]);
            return trial;
        }
        if crate::hardening::refusal(crate::hardening::Device::Microphone).is_some() {
            shared.failed();
            return trial;
        }
        let worker = shared.clone();
        let spawned = std::thread::Builder::new()
            .name("backcord-noise-trial".into())
            .spawn(move || {
                let mut stream = match open_microphone(microphone.as_deref()) {
                    Ok(stream) => stream,
                    Err(error) => {
                        tracing::warn!(%error, "could not record the microphone to compare");
                        worker.failed();
                        return;
                    }
                };
                let length = SECONDS * SAMPLE_RATE as usize;
                let mut sound = Vec::with_capacity(length);
                let mut block = [0i16; BLOCK];
                while sound.len() < length {
                    if worker.stop.load(Ordering::Relaxed) {
                        return;
                    }
                    stream.read(&mut block);
                    sound.extend_from_slice(&block);
                }
                drop(stream);
                worker.recorded(sound);
            });
        if spawned.is_err() {
            shared.failed();
        }
        trial
    }

    pub fn state(&self) -> State {
        self.shared.kept().state
    }

    /// Whether its state changes by itself soon.
    pub fn busy(&self) -> bool {
        matches!(self.state(), State::Recording | State::Playing(_))
    }

    /// Plays the recording through `suppressor` on `speaker`, in place of
    /// what plays already; nothing before it's recorded.
    pub fn play(&self, suppressor: Suppressor, speaker: Option<String>) {
        let Some((turn, sound)) = self.shared.begin(suppressor) else {
            return;
        };
        if cfg!(feature = "test-fixtures") {
            return;
        }
        let worker = self.shared.clone();
        let spawned = std::thread::Builder::new()
            .name("backcord-noise-trial-play".into())
            .spawn(move || {
                let state = match worker.play(turn, &sound, suppressor, speaker.as_deref()) {
                    Ok(()) => State::Ready,
                    Err(error) => {
                        tracing::warn!(%error, "could not play the recording to compare");
                        State::Unplayable
                    }
                };
                worker.ended(turn, state);
            });
        if spawned.is_err() {
            self.shared.ended(turn, State::Unplayable);
        }
    }

    /// Stops what plays; the recording stays.
    pub fn stop(&self) {
        let mut kept = self.shared.kept();
        if matches!(kept.state, State::Playing(_)) {
            self.shared.turn.fetch_add(1, Ordering::Relaxed);
            kept.state = State::Ready;
        }
    }
}

impl Drop for Trial {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

/// Gives `hear` the `sound` as `suppressor` leaves it, 20 ms at a time,
/// until it returns false: with a little more than the sound's length, as
/// the network's output is up to 31 ms behind.
fn clean(
    sound: &[i16],
    suppressor: Suppressor,
    limit: f32,
    maximum: bool,
    mut hear: impl FnMut(&[i16]) -> bool,
) {
    let mut denoiser = Denoiser::new(suppressor, limit);
    denoiser.maximum = maximum;
    let mut pair = [[0f32; BLOCK]; PAIR];
    let mut out = [0i16; PAIR * BLOCK];
    let nothing: &[i16] = &[];
    for samples in sound.chunks(PAIR * BLOCK).chain([nothing; 2]) {
        let values = pair.as_flattened_mut();
        values.fill(0.0);
        for (value, sample) in values.iter_mut().zip(samples) {
            *value = f32::from(*sample);
        }
        denoiser.pair(&mut pair, Sent::Always, false);
        for (sample, value) in out.iter_mut().zip(pair.as_flattened()) {
            *sample = value.clamp(-32768.0, 32767.0) as i16;
        }
        if !hear(&out) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cleaned(sound: &[i16], suppressor: Suppressor) -> Vec<i16> {
        let mut heard = Vec::new();
        clean(sound, suppressor, 100.0, false, |block| {
            heard.extend_from_slice(block);
            true
        });
        heard
    }

    fn energy(sound: &[i16]) -> f64 {
        sound.iter().map(|sample| f64::from(*sample).powi(2)).sum()
    }

    /// Two seconds of steady noise: Off plays it as loud as it came, the
    /// suppressors far quieter, none losing the end.
    #[test]
    fn each_suppressor_cleans_the_same_recording() {
        let mut seed = 7u32;
        let sound: Vec<i16> = (0..2 * SAMPLE_RATE)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                ((seed >> 16) as i32 - 32_768) as i16 / 16
            })
            .collect();
        // Once the networks know it for noise.
        let settled = SAMPLE_RATE as usize;
        let came = energy(&sound[settled..]);
        let off = cleaned(&sound, Suppressor::Off);
        assert!(off.len() > sound.len());
        let left = energy(&off[settled..]);
        assert!(left > came * 0.8 && left < came * 1.2, "{left} {came}");
        for suppressor in [Suppressor::DeepFilterNet, Suppressor::RNNoise] {
            let left = energy(&cleaned(&sound, suppressor)[settled..]);
            assert!(left < came * 0.5, "{suppressor:?}: {left} {came}");
        }
    }

    #[test]
    fn it_stops_where_it_is_told() {
        let mut heard = 0;
        clean(&[0; 48_000], Suppressor::Off, 100.0, false, |_| {
            heard += 1;
            heard < 3
        });
        assert_eq!(heard, 3);
    }

    /// One playing at a time: the one before says nothing once another has
    /// begun, and none begins before there's a recording.
    #[test]
    fn a_playing_ends_the_one_before() {
        let shared = Shared::new();
        assert!(shared.begin(Suppressor::Off).is_none(), "recording");
        shared.recorded(vec![1, 2, 3]);
        let (first, sound) = shared.begin(Suppressor::Off).expect("recorded");
        assert_eq!(*sound, [1, 2, 3]);
        let (second, _) = shared.begin(Suppressor::RNNoise).expect("recorded");
        assert!(!shared.goes_on(first) && shared.goes_on(second));
        shared.ended(first, State::Ready);
        assert_eq!(shared.kept().state, State::Playing(Suppressor::RNNoise));
        shared.ended(second, State::Ready);
        assert_eq!(shared.kept().state, State::Ready);
        shared.failed();
        assert!(shared.begin(Suppressor::Off).is_none());
    }
}
