//! Whether this computer's graphics card decodes video right, so that BACKCORD
//! can use it without being told to. A worker process encodes a moving
//! picture, decodes it on the card and on the processor, and compares the two;
//! what came of it is kept in the data folder for this card and driver, and
//! another driver is checked anew.

use std::{
    path::Path,
    sync::atomic::{AtomicU8, Ordering},
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result, ensure};
use backcord_discord::rtp::Codec;
use windows::{
    Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIDevice, IDXGIFactory1},
    core::Interface as _,
};

use super::{Decoder, Picture, gpu};
use crate::picture::Colours;

/// The file in the data folder: the card and driver, then how it went.
const KEPT: &str = "card-decoding.txt";
/// Bumped when the check changes, so that it's made again.
const VERSION: u32 = 1;
/// How long after a video first wanted the card it's checked: not while that
/// one starts.
const LATER: Duration = Duration::from_secs(20);
/// The frames compared, and those of them not timed, as the card wakes up.
const FRAMES: usize = 45;
const WARMING: usize = 10;
/// The most levels a sample may be off by, and the most time a 1080p frame
/// may take on average: half of one's time at 60 a second.
const MOST_APART: u8 = 3;
const MOST_TIME: Duration = Duration::from_millis(8);

/// How far BACKCORD is with it, in this run.
static KNOWN: AtomicU8 = AtomicU8::new(UNREAD);
const UNREAD: u8 = 0;
const BUSY: u8 = 1;
const UNCHECKED: u8 = 2;
const PROVED: u8 = 3;
const REFUSED: u8 = 4;

/// Whether the card passed.
pub(crate) fn proved() -> bool {
    KNOWN.load(Ordering::Relaxed) == PROVED
}

/// Moves from `from` to busy, and to what `work` finds on a thread of its own.
fn move_on(from: u8, work: impl FnOnce() -> u8 + Send + 'static) {
    if KNOWN
        .compare_exchange(from, BUSY, Ordering::Relaxed, Ordering::Relaxed)
        .is_err()
    {
        return;
    }
    let started = std::thread::Builder::new()
        .name("backcord-card-check".into())
        .spawn(move || KNOWN.store(work(), Ordering::Relaxed));
    if started.is_err() {
        KNOWN.store(from, Ordering::Relaxed);
    }
}

/// Reads what an earlier run found, once.
pub(crate) fn look() {
    let Some(root) = crate::data_root() else {
        return;
    };
    move_on(UNREAD, move || match kept(root) {
        Ok((_, Verdict::Proved)) => PROVED,
        Ok((_, Verdict::Refused)) => REFUSED,
        Ok((_, Verdict::Unchecked(_))) => UNCHECKED,
        Err(error) => {
            tracing::info!(error = format!("{error:#}"), "no graphics card to check");
            REFUSED
        }
    });
}

/// A video is about to play: a card not checked yet is, a little later.
pub(crate) fn ask() {
    look();
    let Some(root) = crate::data_root() else {
        return;
    };
    move_on(UNCHECKED, move || {
        std::thread::sleep(LATER);
        // Chosen by the person meanwhile.
        if !crate::stream_worker::decoding_unchosen() {
            return UNCHECKED;
        }
        match check(root) {
            Ok(true) => PROVED,
            Ok(false) => REFUSED,
            Err(error) => {
                tracing::warn!(
                    error = format!("{error:#}"),
                    "could not check the graphics card's decoding"
                );
                REFUSED
            }
        }
    });
}

/// Has a worker check the card, and keeps how it went. That it's trying is
/// kept first: a card that takes the computer down twice isn't tried again.
fn check(root: &Path) -> Result<bool> {
    let (card, verdict) = kept(root)?;
    let trying = match verdict {
        Verdict::Proved => return Ok(true),
        Verdict::Refused => return Ok(false),
        Verdict::Unchecked(trying) => trying,
    };
    let file = root.join(KEPT);
    std::fs::write(&file, format!("{card}\n{trying}\n"))?;
    let proved = crate::stream_worker::Worker::prove().inspect_err(|_| {
        // The worker never started, which says nothing of the card.
        let _ = std::fs::remove_file(&file);
    })?;
    let word = if proved { "yes" } else { "no" };
    std::fs::write(&file, format!("{card}\n{word}\n"))?;
    tracing::info!(card, proved, "checked the graphics card's decoding");
    Ok(proved)
}

/// What the file says of a card.
#[derive(Debug, PartialEq)]
enum Verdict {
    Proved,
    Refused,
    /// With what to keep while it's checked.
    Unchecked(&'static str),
}

/// This computer's card, and what's kept of it.
fn kept(root: &Path) -> Result<(String, Verdict)> {
    let card = card()?;
    let file = std::fs::read_to_string(root.join(KEPT)).unwrap_or_default();
    let verdict = verdict(&file, &card);
    Ok((card, verdict))
}

fn verdict(file: &str, card: &str) -> Verdict {
    let mut lines = file.lines();
    if lines.next() != Some(card) {
        return Verdict::Unchecked("trying");
    }
    match lines.next() {
        Some("yes") => Verdict::Proved,
        Some("trying") => Verdict::Unchecked("trying again"),
        _ => Verdict::Refused,
    }
}

/// The first graphics card, which decodes, and its driver.
fn card() -> Result<String> {
    // SAFETY: calls on live objects.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        let adapter = factory.EnumAdapters(0).context("no graphics card")?;
        let card = adapter.GetDesc()?;
        let driver = adapter.CheckInterfaceSupport(&IDXGIDevice::IID)?;
        Ok(format!(
            "{VERSION} {:04x}:{:04x}:{:08x}:{:02x} {driver:x}",
            card.VendorId, card.DeviceId, card.SubSysId, card.Revision
        ))
    }
}

/// Decodes a moving 1080p picture on the card and on the processor, in the
/// worker: an error says what the card got wrong.
pub(crate) fn prove() -> Result<()> {
    let (_, frames) =
        moving(Codec::H264, (1920, 1080), FRAMES).context("no video to check the card with")?;
    let mut card = gpu::open(Codec::H264, Duration::from_secs(1))?;
    let mut processor = Decoder::with_threads(Codec::H264, 2)?;
    let mut took = Duration::ZERO;
    for (at, frame) in frames.iter().enumerate() {
        let began = Instant::now();
        ensure!(
            card.decode(frame, true)?,
            "the card gave no picture for frame {at}"
        );
        if at >= WARMING {
            took += began.elapsed();
        }
        let ours = processor
            .decode(frame)?
            .with_context(|| format!("the processor gave no picture for frame {at}"))?;
        let apart = difference(&ours, &card.picture());
        ensure!(
            apart <= MOST_APART,
            "the card's frame {at} is {apart} levels off"
        );
    }
    let timed = frames.len().saturating_sub(WARMING);
    ensure!(timed > 0, "too few frames to time the card with");
    let each = took / timed as u32;
    ensure!(each <= MOST_TIME, "the card takes {each:?} a frame");
    tracing::info!(?each, "the graphics card decodes as the processor does");
    Ok(())
}

/// A moving picture of `size` encoded at 60 frames a second, and what
/// encoded it: H264 with x264, H265 and AV1 on the graphics card, where it
/// can.
pub(super) fn moving(
    codec: Codec,
    size: (u32, u32),
    frames: usize,
) -> Option<(String, Vec<Vec<u8>>)> {
    const STEP: usize = 6;
    let mut encoder = crate::encode::Encoder::new(
        codec,
        size.0,
        size.1,
        60,
        12_000,
        crate::encode::Effort::Light,
        matches!(codec, Codec::H265 | Codec::Av1),
        Colours::Bt709,
    )
    .ok()?;
    let (width, height) = (size.0 as usize, size.1 as usize);
    // One wide picture, which each frame shows further along.
    let wide = width + frames * STEP;
    let texture: Vec<u8> = (0..wide * height)
        .map(|at| {
            let (x, y) = (at % wide, at / wide);
            (40 + ((x / 8) ^ (y / 8)) % 128 + (x * 7 + y * 13) % 11) as u8
        })
        .collect();
    let (mut y, mut u) = (vec![0; width * height], vec![0; width * height / 4]);
    let v = vec![110; width * height / 4];
    let mut encoded = Vec::new();
    for frame in 0..frames {
        for (row, line) in y.chunks_exact_mut(width).enumerate() {
            let from = row * wide + frame * STEP;
            line.copy_from_slice(&texture[from..from + width]);
        }
        for (row, line) in u.chunks_exact_mut(width / 2).enumerate() {
            line.fill((90 + (row / 16 + frame) % 64) as u8);
        }
        let picture = crate::picture::I420 {
            width: size.0,
            height: size.1,
            y: &y,
            u: &u,
            v: &v,
            strides: [size.0, size.0 / 2, size.0 / 2],
        };
        let made = encoder
            .encode_picture(&picture, frame as u64 * 1500, frame == 0)
            .ok()?;
        encoded.extend(made.map(|made| made.data.to_vec()));
    }
    Some((encoder.engine().to_owned(), encoded))
}

/// The largest difference between two pictures' planes, in levels;
/// the most there is when they're of two sizes.
pub(super) fn difference(ours: &Picture<'_>, theirs: &Picture<'_>) -> u8 {
    if (ours.width, ours.height) != (theirs.width, theirs.height) {
        return u8::MAX;
    }
    let chroma = (ours.width.div_ceil(2), ours.height.div_ceil(2));
    let planes = [
        (ours.y, theirs.y, 0, (ours.width, ours.height)),
        (ours.u, theirs.u, 1, chroma),
        (ours.v, theirs.v, 2, chroma),
    ];
    let mut largest = 0;
    for (ours_plane, theirs_plane, plane, (width, height)) in planes {
        for row in 0..height as usize {
            let line = |data: &'_ [u8], stride: u32| -> Vec<u8> {
                let from = row * stride as usize;
                data[from..from + width as usize].to_vec()
            };
            let mine = line(ours_plane, ours.strides[plane]);
            let other = line(theirs_plane, theirs.strides[plane]);
            let most = mine.iter().zip(&other).map(|(a, b)| a.abs_diff(*b)).max();
            largest = largest.max(most.unwrap_or(0));
        }
    }
    largest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_is_checked_once_a_driver() {
        assert_eq!(verdict("", "a 1"), Verdict::Unchecked("trying"));
        assert_eq!(verdict("a 1\nyes\n", "a 1"), Verdict::Proved);
        assert_eq!(verdict("a 1\nno\n", "a 1"), Verdict::Refused);
        assert_eq!(verdict("a 1\nno\n", "a 2"), Verdict::Unchecked("trying"));
        // BACKCORD or the computer ended while it was checked: once may be
        // chance.
        assert_eq!(
            verdict("a 1\ntrying\n", "a 1"),
            Verdict::Unchecked("trying again")
        );
        assert_eq!(verdict("a 1\ntrying again\n", "a 1"), Verdict::Refused);
    }

    /// The check itself, as the worker makes it.
    #[test]
    #[ignore = "needs a graphics card that decodes video"]
    fn the_card_passes_its_check() {
        eprintln!("{}", card().unwrap());
        prove().unwrap();
    }
}
