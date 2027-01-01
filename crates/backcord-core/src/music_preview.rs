//! Music Previews: plays a music link's short preview (an MP3 or AAC file
//! the link's service offers) on the speakers, one at a time, until it
//! ends or is stopped. The window's `music_previews.rs` finds and downloads it.

use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use crate::audio_io::{Output, RATE};

/// The longest a preview plays, in seconds.
const LONGEST: usize = 40;
/// Each start and stop takes the next turn: a preview plays while the
/// turn is still its own.
static TURN: AtomicU64 = AtomicU64::new(0);
/// The turn of the preview playing, or 0 for none.
static PLAYING: AtomicU64 = AtomicU64::new(0);

/// The sound last chosen, which may still be on its way.
static CHOSEN: AtomicU64 = AtomicU64::new(0);

/// Chooses a sound before it's fetched, and gives the number to
/// [`play_chosen`] it with.
pub fn choose() -> u64 {
    CHOSEN.fetch_add(1, Ordering::AcqRel) + 1
}

/// [`play`], unless another was chosen after `choice`, or all was stopped.
pub fn play_chosen(choice: u64, data: Arc<[u8]>, volume: f32, speaker: Option<&str>) {
    if CHOSEN.load(Ordering::Acquire) == choice {
        play(data, volume, speaker);
    }
}

/// Plays the preview in `data` on `speaker`, a device id as in
/// [`crate::voice::State`], or the default output, `volume` times as loud,
/// on a thread of its own, in place of the one playing.
pub fn play(data: Arc<[u8]>, volume: f32, speaker: Option<&str>) {
    let turn = TURN.fetch_add(1, Ordering::AcqRel) + 1;
    PLAYING.store(turn, Ordering::Release);
    let speaker: Option<Arc<str>> = speaker.map(Into::into);
    let started = std::thread::Builder::new()
        .name("backcord-preview".into())
        .spawn(move || {
            let played = crate::soundboard::decode_up_to(&data, LONGEST)
                .and_then(|samples| run(&samples, volume, speaker.as_deref(), turn));
            if let Err(error) = played {
                tracing::warn!(error = format!("{error:#}"), "could not play a preview");
            }
            let _ = PLAYING.compare_exchange(turn, 0, Ordering::AcqRel, Ordering::Acquire);
        });
    if let Err(error) = started {
        tracing::warn!(%error, "could not start a preview");
        let _ = PLAYING.compare_exchange(turn, 0, Ordering::AcqRel, Ordering::Acquire);
    }
}

/// Stops the preview playing, if one is.
pub fn stop() {
    choose();
    TURN.fetch_add(1, Ordering::AcqRel);
    PLAYING.store(0, Ordering::Release);
}

/// Whether a preview is playing, or about to.
pub fn playing() -> bool {
    PLAYING.load(Ordering::Acquire) != 0
}

/// Plays interleaved stereo samples to the end, or until the turn passes.
fn run(samples: &[i16], volume: f32, speaker: Option<&str>, turn: u64) -> anyhow::Result<()> {
    use anyhow::Context;
    let mut output = Output::<i16>::open_or_default(speaker, "Music preview", RATE, 2, None)
        .context("could not open the speakers")?;
    let mut chunk = [0i16; RATE as usize / 50 * 2];
    for part in samples.chunks(chunk.len()) {
        if TURN.load(Ordering::Acquire) != turn {
            output.flush();
            return Ok(());
        }
        for (sample, value) in chunk.iter_mut().zip(part) {
            *sample =
                (f32::from(*value) * volume).clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16;
        }
        crate::music_level::hear_i16(&chunk[..part.len()]);
        output
            .write(&chunk[..part.len()])
            .context("could not play")?;
    }
    output.drain().context("could not finish playing")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preview_plays_to_its_end_and_what_is_no_sound_ends_at_once() {
        let wait = |until: bool| {
            for _ in 0..400 {
                if playing() == until {
                    return true;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            false
        };
        let tone = std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../testing/fixtures/soundboard-tone.mp3"),
        )
        .unwrap();
        play(tone.clone().into(), 0.0, None);
        assert!(playing());
        stop();
        assert!(!playing());
        play(tone.into(), 0.0, None);
        assert!(wait(false), "it ends by itself");
        play(b"not a sound".to_vec().into(), 1.0, None);
        assert!(wait(false));
    }
}
