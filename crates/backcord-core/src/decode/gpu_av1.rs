//! AV1 on the graphics card: vendor/ffmpeg-src's FFmpeg reads the stream and
//! has the card decode it through Direct3D 11, in native/av1_card.c. Windows'
//! own decoder would need an extension few have. `gpu.rs` lends it the device
//! its decoders share, reads its pictures back, and gives up on one that's
//! slow, as it does with Windows' own.

use std::ffi::{c_int, c_uchar, c_uint, c_void};

use anyhow::{Context as _, Result, bail};
use windows::{
    Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11Texture2D},
    core::Interface as _,
};

use super::{
    av1,
    gpu::{MAX_SIDE, Output, Shape, Taken},
};
use crate::picture::Colours;

/// What the call's details call it.
pub(super) const ENGINE: &str = "Direct3D 11 AV1";

#[repr(C)]
struct Raw {
    _private: [u8; 0],
}

/// native/av1_card.c's picture.
#[repr(C)]
struct RawPicture {
    /// An ID3D11Texture2D, the decoder's own.
    texture: *mut c_void,
    index: c_uint,
    width: c_int,
    height: c_int,
    /// As `CardPlanes`'s.
    matrix: c_int,
    full_range: c_int,
    time: i64,
}

unsafe extern "C" {
    fn backcord_av1_card_new(device: *mut c_void) -> *mut Raw;
    fn backcord_av1_card_send(
        decoder: *mut Raw,
        data: *const c_uchar,
        size: usize,
        time: i64,
    ) -> c_int;
    fn backcord_av1_card_receive(decoder: *mut Raw, picture: *mut RawPicture) -> c_int;
    fn backcord_av1_card_flush(decoder: *mut Raw);
    fn backcord_av1_card_free(decoder: *mut Raw);
}

/// FFmpeg's decoder, freed with it.
struct Decoder(*mut Raw);

impl Decoder {
    fn open(device: &ID3D11Device) -> Result<Self> {
        // SAFETY: a live device, which the decoder takes a reference to.
        let raw = unsafe { backcord_av1_card_new(device.as_raw()) };
        if raw.is_null() {
            bail!("could not start the graphics card's AV1 decoder");
        }
        Ok(Self(raw))
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: made by `open`, and freed once.
        unsafe { backcord_av1_card_free(self.0) };
    }
}

pub(super) struct Av1 {
    device: ID3D11Device,
    /// None only while another takes its place.
    decoder: Option<Decoder>,
    /// The sequence the decoder's pictures are made for.
    sequence: Option<av1::Sequence>,
}

impl Av1 {
    pub(super) fn open(device: &ID3D11Device) -> Result<Self> {
        Ok(Self {
            device: device.clone(),
            decoder: Some(Decoder::open(device)?),
            sequence: None,
        })
    }

    fn raw(&self) -> Result<*mut Raw> {
        let decoder = self.decoder.as_ref();
        Ok(decoder
            .context("the graphics card's AV1 decoder is gone")?
            .0)
    }

    /// Gives it a temporal unit, showing at `time`.
    pub(super) fn give(&mut self, unit: &[u8], time: i64) -> Result<()> {
        if let Some(sequence) = av1::fresh(unit) {
            if !sequence.fits_card() {
                bail!("a kind of AV1 the graphics card isn't given");
            }
            // FFmpeg keeps the textures it made for the first size: a
            // keyframe of another starts a decoder of its own, the old one's
            // memory let go of first.
            if self.sequence.is_some_and(|made_for| made_for != sequence) {
                self.decoder = None;
                self.decoder = Some(Decoder::open(&self.device)?);
            }
            self.sequence = Some(sequence);
        }
        let decoder = self.raw()?;
        // SAFETY: a live decoder, which copies the unit's bytes.
        if unsafe { backcord_av1_card_send(decoder, unit.as_ptr(), unit.len(), time) } < 0 {
            bail!("the graphics card's AV1 decoder didn't take a frame");
        }
        Ok(())
    }

    /// No more units come.
    pub(super) fn end(&mut self) -> Result<()> {
        let decoder = self.raw()?;
        // SAFETY: a live decoder; no data says the end.
        if unsafe { backcord_av1_card_send(decoder, std::ptr::null(), 0, 0) } < 0 {
            bail!("the graphics card's AV1 decoder didn't end");
        }
        Ok(())
    }

    pub(super) fn flush(&mut self) {
        if let Some(decoder) = &self.decoder {
            // SAFETY: a live decoder.
            unsafe { backcord_av1_card_flush(decoder.0) };
        }
    }

    pub(super) fn output(&mut self) -> Result<Output> {
        let mut picture = RawPicture {
            texture: std::ptr::null_mut(),
            index: 0,
            width: 0,
            height: 0,
            matrix: -1,
            full_range: 0,
            time: 0,
        };
        // SAFETY: a live decoder, and a place that outlives the call.
        match unsafe { backcord_av1_card_receive(self.raw()?, &mut picture) } {
            0 => return Ok(Output::NeedsFrame),
            1.. => {}
            _ => bail!("the graphics card's AV1 decoder failed"),
        }
        // SAFETY: the decoder holds the texture until its next picture, and
        // the clone has a reference of its own.
        let texture = unsafe { ID3D11Texture2D::from_raw_borrowed(&picture.texture) }
            .context("the picture has no texture")?
            .clone();
        let side = |side: c_int| {
            u32::try_from(side)
                .ok()
                .filter(|side| (1..=MAX_SIDE).contains(side))
        };
        let size = side(picture.width)
            .zip(side(picture.height))
            .context("the stream's pictures have a size BACKCORD doesn't show")?;
        let shape = Shape {
            size,
            said: match picture.matrix {
                1 => Some(Colours::Bt709),
                0 => Some(Colours::Bt601),
                _ => None,
            },
            wide: picture.matrix == 2,
            full_range: picture.full_range != 0,
            deep: false,
        };
        let taken = Taken::Texture(texture, picture.index, picture.time);
        Ok(Output::Picture(taken, shape))
    }
}
