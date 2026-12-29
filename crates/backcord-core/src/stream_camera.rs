//! This account's camera on its way to a corner of its own stream. The call
//! films in BACKCORD's own process and the stream is made in its worker, so
//! each picture is written, small, into frames the worker reads
//! (`stream_worker/inset.rs`). Only what the call films already: the camera
//! is never opened for this, and nothing is written with it off, the choice
//! off or no stream.

use std::{
    path::PathBuf,
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
};

use anyhow::{Context, Result};

use crate::{
    frames::{Frames, Writer},
    on_air::{Corner, Inset},
    picture::I420,
    shared::Shared,
};

/// The largest picture handed over: half a 1080p stream's height and more.
const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;

/// Where it shows, as [`packed`]; 0 while it doesn't.
static CHOSEN: Shared<u16> = Shared::<u16>::new(0);

/// Where the pictures go while a stream shows them.
static WRITER: Mutex<Option<Writer>> = Mutex::new(None);
/// There is one.
static OPEN: AtomicBool = AtomicBool::new(false);

fn writer() -> MutexGuard<'static, Option<Writer>> {
    WRITER
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn packed(inset: Inset) -> u16 {
    let corner = Corner::ALL
        .iter()
        .position(|corner| *corner == inset.corner);
    ((corner.unwrap_or(0) as u16) << 8) | u16::from(inset.percent.max(1))
}

/// The camera shows there over this account's streams while it's on, or
/// never.
pub fn choose(inset: Option<Inset>) {
    CHOSEN.store(inset.map_or(0, packed));
}

/// Where it's to show.
pub fn chosen() -> Option<Inset> {
    let kept = CHOSEN.load();
    let corner = *Corner::ALL.get(usize::from(kept >> 8))?;
    let percent = (kept & 0xff) as u8;
    (percent > 0).then_some(Inset { corner, percent })
}

/// The size a picture of `size` is handed over at, even both ways.
fn small((width, height): (u32, u32)) -> (u32, u32) {
    let scale = f64::min(
        f64::from(WIDTH) / f64::from(width.max(1)),
        f64::from(HEIGHT) / f64::from(height.max(1)),
    )
    .min(1.0);
    let side = |length: u32| ((f64::from(length) * scale) as u32 & !1).max(2);
    (side(width), side(height))
}

/// The camera filmed `picture`, as others see it.
pub(crate) fn film(picture: &I420<'_>) {
    if !OPEN.load(Ordering::Relaxed) {
        return;
    }
    let mut writer = writer();
    let Some(writer) = writer.as_mut().filter(|writer| !writer.unseen()) else {
        return;
    };
    let (width, height) = small((picture.width, picture.height));
    writer.write(width, height, |pixels| {
        picture.to_rgba(pixels, width, height);
    });
}

/// The camera's pictures go to a stream's worker until this is dropped.
pub(crate) struct Tap {
    frames: Frames,
}

impl Tap {
    pub fn open() -> Result<Self> {
        let frames = Frames::create(WIDTH, HEIGHT)?;
        let path = frames.path().context("the camera's frames have no file")?;
        *writer() = Some(Writer::open(&path)?);
        OPEN.store(true, Ordering::Relaxed);
        Ok(Self { frames })
    }

    /// Where the worker reads them.
    pub fn path(&self) -> Option<PathBuf> {
        self.frames.path()
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        OPEN.store(false, Ordering::Relaxed);
        *writer() = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_place_chosen_reads_back() {
        for corner in Corner::ALL {
            for percent in [1, 15, 25, 50] {
                let inset = Inset { corner, percent };
                choose(Some(inset));
                assert_eq!(chosen(), Some(inset));
            }
        }
        choose(None);
        assert_eq!(chosen(), None);
    }

    #[test]
    fn what_the_camera_films_is_handed_over_only_while_a_stream_takes_it() {
        assert_eq!(small((1920, 1080)), (1280, 720));
        assert_eq!(small((640, 480)), (640, 480));
        assert_eq!(small((1080, 1920)), (404, 720));
        let (y, chroma) = (vec![235; 64 * 36], vec![128; 32 * 18]);
        let picture = I420 {
            width: 64,
            height: 36,
            y: &y,
            u: &chroma,
            v: &chroma,
            strides: [64, 32, 32],
        };
        // Nowhere to go.
        film(&picture);
        let tap = Tap::open().unwrap();
        let seen = Frames::join(&tap.path().unwrap()).unwrap();
        let taken = || seen.take(|width, height, pixels| (width, height, pixels[0]));
        assert_eq!(taken(), None);
        film(&picture);
        assert_eq!(taken(), Some((64, 36, 255)));
        drop(tap);
        film(&picture);
        assert_eq!(taken(), None);
    }
}
