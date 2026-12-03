//! The account's own voice in a clip, as a track of its own beside the
//! stream's sound: Discord's "Allow my voice to be recorded in Clips".
//!
//! The microphone thread hands in each 10 ms block it sends (so what the
//! gate or push to talk keeps out is left out); two blocks make a 20 ms
//! Opus frame, kept for the length of a clip. Nothing is encoded or kept
//! while clipping is off, no stream is up, or the setting doesn't allow
//! it. The other voices of a call are never kept: nothing says whether
//! each person allows it.

use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use backcord_discord::opus::{Application, Encoder};

/// The setting: this account's voice may be in clips.
static ALLOWED: AtomicBool = AtomicBool::new(false);

/// Allows the voice in clips, or not; not allowing drops what was kept.
pub fn set_allowed(allowed: bool) {
    if ALLOWED.swap(allowed, Ordering::Relaxed) && !allowed {
        lock().clear();
    }
}

pub fn allowed() -> bool {
    ALLOWED.load(Ordering::Relaxed)
}

/// What a frame of speech takes: Opus's voice bitrate.
const BITRATE: i32 = 48_000;
/// A frame's samples, two channels of 20 ms at 48 kHz.
const FRAME: usize = 1920;
/// How long past a clip's length frames are kept, for the stream's sound
/// that comes a little late.
const SLACK: Duration = Duration::from_secs(3);

#[derive(Default)]
struct Voice {
    encoder: Option<Encoder>,
    /// Interleaved stereo waiting to fill a frame.
    pcm: Vec<f32>,
    last: Option<Instant>,
    frames: VecDeque<(Instant, Arc<[u8]>)>,
}

impl Voice {
    fn clear(&mut self) {
        *self = Self::default();
    }
}

static VOICE: Mutex<Voice> = Mutex::new(Voice {
    encoder: None,
    pcm: Vec::new(),
    last: None,
    frames: VecDeque::new(),
});

fn lock() -> std::sync::MutexGuard<'static, Voice> {
    VOICE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The microphone sent a 10 ms mono block of 48 kHz sound.
pub fn push(block: &[f32]) {
    push_at(Instant::now(), block);
}

fn push_at(now: Instant, block: &[f32]) {
    let length = super::length();
    let mut voice = lock();
    if !allowed() || length == 0 || super::active() == 0 {
        if voice.encoder.is_some() || !voice.frames.is_empty() {
            voice.clear();
        }
        return;
    }
    // Half a frame from before a pause doesn't pair with this block.
    if voice
        .last
        .is_some_and(|last| now.saturating_duration_since(last) > Duration::from_millis(25))
    {
        voice.pcm.clear();
    }
    voice.last = Some(now);
    voice
        .pcm
        .extend(block.iter().flat_map(|&sample| [sample, sample]));
    if voice.pcm.len() < FRAME {
        return;
    }
    if voice.encoder.is_none() {
        match Encoder::new(2, Application::Voice, BITRATE) {
            Ok(encoder) => voice.encoder = Some(encoder),
            Err(error) => {
                tracing::warn!(%error, "could not start the Opus encoder for the voice in clips");
                voice.pcm.clear();
                return;
            }
        }
    }
    let voice = &mut *voice;
    let mut packet = [0u8; 400];
    let pcm: Vec<f32> = voice.pcm.drain(..FRAME).collect();
    if let Some(encoder) = voice.encoder.as_mut()
        && let Ok(size) = encoder.encode_float(&pcm, &mut packet)
    {
        voice.frames.push_back((now, packet[..size].into()));
    }
    let keep = Duration::from_secs(u64::from(length)) + SLACK;
    while voice
        .frames
        .front()
        .is_some_and(|(at, _)| now.saturating_duration_since(*at) > keep)
    {
        voice.frames.pop_front();
    }
}

/// The frames from `since` on.
pub(super) fn take(since: Instant) -> Vec<(Instant, Arc<[u8]>)> {
    lock()
        .frames
        .iter()
        .filter(|(at, _)| *at >= since)
        .cloned()
        .collect()
}

#[cfg(test)]
pub(super) fn feed_for_test(now: Instant, block: &[f32]) {
    push_at(now, block);
}
