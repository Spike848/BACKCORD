//! Profile Music: a song that plays while the account's own profile is
//! open, from a start, at a volume, looping or once, fading in and out.
//! It's decoded once (`decode`) and played on a thread of its own, which
//! fades out and ends when its [`Player`] is dropped.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// The longest a song plays, in seconds: what's after isn't decoded.
pub const LONGEST: usize = 600;

/// How a song plays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// A gain, 1.0 as the file has it.
    pub volume: f32,
    /// Where it starts, and where a loop starts again, in seconds.
    pub start: f32,
    /// How long it fades in, and out as it stops, in seconds.
    pub fade: f32,
    pub looping: bool,
}

/// A song's file, MP3 or Ogg, as 48 kHz interleaved stereo, up to
/// [`LONGEST`].
#[cfg(feature = "discord")]
pub fn decode(data: &[u8]) -> Result<Vec<i16>, String> {
    crate::soundboard::decode_up_to(data, LONGEST).map_err(|error| format!("{error:#}"))
}

/// A song playing; dropping it fades it out and stops it.
pub struct Player {
    stop: Arc<AtomicBool>,
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

impl Player {
    /// Plays `samples` on `speaker` or the default output; `None` while
    /// every sound is off or at no volume.
    pub fn start(samples: Arc<[i16]>, settings: Settings, speaker: Option<&str>) -> Option<Self> {
        if settings.volume <= 0.0 || samples.len() < 2 || crate::sounds::silenced() {
            return None;
        }
        let stop = Arc::new(AtomicBool::new(false));
        #[cfg(feature = "discord")]
        {
            let stopping = stop.clone();
            let speaker: Option<Arc<str>> = speaker.map(Into::into);
            let started = std::thread::Builder::new()
                .name("backcord-profile-music".into())
                .spawn(move || {
                    if let Err(error) = play(&samples, settings, &stopping, speaker.as_deref()) {
                        tracing::warn!(error = format!("{error:#}"), "Profile Music couldn't play");
                    }
                });
            if started.is_err() {
                return None;
            }
        }
        #[cfg(not(feature = "discord"))]
        let _ = speaker;
        Some(Self { stop })
    }
}

/// The gain of stereo frame `at` of a play: up from nothing over `fade`
/// frames from its start, and down to nothing over `fade` frames from
/// `stopped_at`.
pub fn envelope(at: usize, fade: usize, stopped_at: Option<usize>) -> f32 {
    if fade == 0 {
        return if stopped_at.is_some_and(|stopped| at >= stopped) {
            0.0
        } else {
            1.0
        };
    }
    let rising = (at as f32 / fade as f32).min(1.0);
    let falling = stopped_at.map_or(1.0, |stopped| {
        1.0 - (at.saturating_sub(stopped) as f32 / fade as f32).min(1.0)
    });
    rising.min(falling)
}

/// The frame a song of `frames` starts at, `start` seconds in: the
/// beginning when that's at or past its end.
#[cfg(any(feature = "discord", test))]
fn start_frame(start: f32, frames: usize) -> usize {
    let first = (start.max(0.0) * crate::audio_io::RATE as f32) as usize;
    if first >= frames { 0 } else { first }
}

#[cfg(feature = "discord")]
fn play(
    samples: &[i16],
    settings: Settings,
    stop: &AtomicBool,
    speaker: Option<&str>,
) -> anyhow::Result<()> {
    use crate::audio_io::{Output, RATE};
    use anyhow::Context;
    let mut output = Output::<i16>::open_or_default(speaker, "Profile Music", RATE, 2, None)
        .context("could not open the speakers")?;
    let frames = samples.len() / 2;
    // A start at or past the song's end plays it from the beginning, rather
    // than its last frame over and over.
    let first = start_frame(settings.start, frames);
    let fade = (settings.fade.clamp(0.0, 30.0) * RATE as f32) as usize;
    let mut chunk = vec![0i16; RATE as usize / 50 * 2];
    // Frames played since it began, and where it began stopping.
    let (mut played, mut stopped_at) = (0usize, None);
    let mut at = first;
    loop {
        if stopped_at.is_none() && (stop.load(Ordering::Acquire) || crate::sounds::silenced()) {
            stopped_at = Some(played);
        }
        if stopped_at.is_some_and(|stopped| played >= stopped + fade) {
            break;
        }
        let mut filled = 0;
        while filled < chunk.len() / 2 {
            if at >= frames {
                if !settings.looping {
                    break;
                }
                at = first;
            }
            let gain = settings.volume * envelope(played, fade, stopped_at);
            for channel in 0..2 {
                chunk[filled * 2 + channel] = (f32::from(samples[at * 2 + channel]) * gain)
                    .clamp(f32::from(i16::MIN), f32::from(i16::MAX))
                    as i16;
            }
            filled += 1;
            at += 1;
            played += 1;
        }
        if filled == 0 {
            break;
        }
        crate::music_level::hear_i16(&chunk[..filled * 2]);
        output
            .write(&chunk[..filled * 2])
            .context("could not play")?;
    }
    output.drain().context("could not finish playing")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_past_the_end_plays_from_the_beginning() {
        let frames = 48_000 * 3;
        assert_eq!(start_frame(1.0, frames), 48_000);
        assert_eq!(start_frame(-2.0, frames), 0);
        assert_eq!(start_frame(3.0, frames), 0, "at its end");
        assert_eq!(start_frame(99.0, frames), 0, "past its end");
    }

    #[test]
    fn it_fades_in_and_out() {
        assert_eq!(envelope(0, 100, None), 0.0);
        assert!((envelope(50, 100, None) - 0.5).abs() < 1e-6);
        assert_eq!(envelope(500, 100, None), 1.0);
        assert!((envelope(550, 100, Some(500)) - 0.5).abs() < 1e-6);
        assert_eq!(envelope(600, 100, Some(500)), 0.0);
        assert_eq!(envelope(10, 0, None), 1.0);
        assert_eq!(envelope(10, 0, Some(5)), 0.0);
    }

    #[test]
    fn nothing_plays_at_no_volume() {
        let settings = Settings {
            volume: 0.0,
            start: 0.0,
            fade: 0.0,
            looping: false,
        };
        assert!(Player::start(Arc::from(vec![0i16; 8]), settings, None).is_none());
    }
}
