//! Encoding for Go Live and the camera, through native/vp8.c with the libvpx
//! inside libwebrtc, native/h264.c with x264 (vendor/x264-src), and
//! native/hwenc.c with FFmpeg's hardware encoders (vendor/ffmpeg-src) where
//! the GPU has one. Frames arrive as RGBA or I420 and leave as VP8 frames,
//! H264 or H265 access units in Annex B form, or AV1 temporal units of OBUs
//! that give their sizes.

use std::ffi::{c_int, c_long, c_longlong, c_uchar, c_uint, c_ulong};

use anyhow::{Result, bail};
use backcord_discord::rtp::Codec;
use livekit::webrtc::{
    native::yuv_helper,
    video_frame::{I420Buffer, VideoBuffer},
};
// FFmpeg's and x264's libraries, which native/hwenc.c and native/h264.c
// call: linked only while named.
#[cfg(hwenc)]
use ffmpeg_src as _;
use x264_src as _;

pub use crate::picture::Colours;

#[repr(C)]
struct Raw {
    _private: [u8; 0],
}

type Encode = unsafe extern "C" fn(
    *mut Raw,
    *const c_uchar,
    c_int,
    *const c_uchar,
    c_int,
    *const c_uchar,
    c_int,
    c_longlong,
    c_ulong,
    c_int,
    *mut c_uchar,
    usize,
    *mut c_int,
) -> c_long;
type SetBitrate = unsafe extern "C" fn(*mut Raw, c_uint) -> c_int;
type Free = unsafe extern "C" fn(*mut Raw);

unsafe extern "C" {
    fn backcord_vp8_new(
        width: c_uint,
        height: c_uint,
        fps: c_uint,
        kbps: c_uint,
        threads: c_uint,
    ) -> *mut Raw;
    #[allow(clippy::too_many_arguments, reason = "the C function's parameters")]
    fn backcord_vp8_encode(
        encoder: *mut Raw,
        y: *const c_uchar,
        y_stride: c_int,
        u: *const c_uchar,
        u_stride: c_int,
        v: *const c_uchar,
        v_stride: c_int,
        pts: c_longlong,
        duration: c_ulong,
        keyframe: c_int,
        out: *mut c_uchar,
        capacity: usize,
        is_key: *mut c_int,
    ) -> c_long;
    fn backcord_vp8_set_bitrate(encoder: *mut Raw, kbps: c_uint) -> c_int;
    fn backcord_vp8_free(encoder: *mut Raw);
    fn backcord_h264_new(
        width: c_uint,
        height: c_uint,
        fps: c_uint,
        kbps: c_uint,
        threads: c_uint,
        preset: *const std::ffi::c_char,
        aq: c_uint,
        keyint: c_uint,
        bt709: c_uint,
        ip_percent: c_uint,
    ) -> *mut Raw;
    #[allow(clippy::too_many_arguments, reason = "the C function's parameters")]
    fn backcord_h264_encode(
        encoder: *mut Raw,
        y: *const c_uchar,
        y_stride: c_int,
        u: *const c_uchar,
        u_stride: c_int,
        v: *const c_uchar,
        v_stride: c_int,
        pts: c_longlong,
        duration: c_ulong,
        keyframe: c_int,
        out: *mut c_uchar,
        capacity: usize,
        is_key: *mut c_int,
    ) -> c_long;
    fn backcord_h264_set_bitrate(encoder: *mut Raw, kbps: c_uint) -> c_int;
    fn backcord_h264_free(encoder: *mut Raw);
}

#[cfg(hwenc)]
unsafe extern "C" {
    fn backcord_hwenc_new(
        codec: c_uint,
        width: c_uint,
        height: c_uint,
        fps: c_uint,
        kbps: c_uint,
        bt709: c_uint,
        camera: c_uint,
        keyint: c_uint,
        report: *mut std::ffi::c_char,
        report_size: usize,
    ) -> *mut Raw;
    #[allow(clippy::too_many_arguments, reason = "the C function's parameters")]
    fn backcord_hwenc_encode(
        encoder: *mut Raw,
        y: *const c_uchar,
        y_stride: c_int,
        u: *const c_uchar,
        u_stride: c_int,
        v: *const c_uchar,
        v_stride: c_int,
        pts: c_longlong,
        duration: c_ulong,
        keyframe: c_int,
        out: *mut c_uchar,
        capacity: usize,
        is_key: *mut c_int,
    ) -> c_long;
    fn backcord_hwenc_why(encoder: *const Raw) -> *const std::ffi::c_char;
    fn backcord_hwenc_set_bitrate(encoder: *mut Raw, kbps: c_uint) -> c_int;
    fn backcord_hwenc_free(encoder: *mut Raw);
}

/// RTP's video clock.
pub const CLOCK: u64 = 90_000;

/// How much work the H264 encoder puts into each frame: x264's superfast
/// preset, or its faster one, for a sharper picture at about twice the CPU.
/// A camera's preset follows its size and the processor, with adaptive
/// quantization, which keeps a face and a plain wall from going blocky (see
/// [`X264::choose`]). VP8 takes no effort.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Effort {
    #[default]
    Light,
    High,
    Camera,
}

/// x264's settings for a stream or a camera, as [`X264::choose`] picks
/// them; the rest are fixed in native/h264.c: zero latency (no B-frames, no
/// lookahead, sliced threads), Main profile, ABR with the bitrate peaking at
/// the target over a second's buffer, and the colours announced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct X264 {
    pub preset: &'static str,
    /// Adaptive quantization: a camera's, never a screen's.
    pub aq: bool,
    /// The most frames between keyframes.
    pub keyint: u32,
    /// How much finer a keyframe is quantized than the frames between, in
    /// hundredths: x264's ipratio.
    pub ip_percent: u32,
}

/// The frames between keyframes when the voice server names no interval:
/// libwebrtc's default for H264 and VP8 (`keyFrameInterval`, 3000 frames),
/// which Discord's client keeps, so its camera and Go Live send a keyframe
/// when someone asks (a picture loss indication or a full intra request:
/// a new viewer, or one who lost a packet), and almost never otherwise.
pub const LONG_GOP: u32 = 3000;

/// x264's ipratio for a keyframe, in hundredths, measured on a camera at
/// 720p30 (docs/voice.md): x264's own 1.4 quantizes a keyframe asked for
/// mid-call about 3 QP finer than the frames around it, 136 kB at 2.5
/// Mbit/s, a burst of a hundred packets that the second's buffer pays for
/// with the frames after it; at 1.0 it's 58 kB, still sharper than the
/// frames around it, and those after it lose less.
pub const KEYFRAME_IP_PERCENT: u32 = 100;

/// The most frames between keyframes at `fps`: as often as the voice
/// server says (`keyframe_interval` in its session description or session
/// update, in milliseconds), and otherwise [`LONG_GOP`]. A keyframe asked
/// for comes at once either way.
pub fn keyframe_interval(fps: u32, server_ms: Option<u64>) -> u32 {
    match server_ms.filter(|&ms| ms > 0) {
        Some(ms) => {
            let frames = (ms * u64::from(fps.max(1))).div_ceil(1000);
            frames.clamp(1, u64::from(LONG_GOP)) as u32
        }
        None => LONG_GOP,
    }
}

/// Whether a camera of `width` by `height` at `fps` goes to the GPU's
/// encoder: above 720p30's pixels a second, where x264 would have to drop to
/// veryfast and take cores from the call, and at 720p30 itself once x264
/// has been seen to keep the processor `busy` ([`EncodeLoad`]). Below,
/// x264's medium beats the GPU at the same bitrate for almost nothing.
pub fn camera_on_gpu(width: u32, height: u32, fps: u32, busy: bool) -> bool {
    let rate = u64::from(width) * u64::from(height) * u64::from(fps.max(1));
    rate > HD30 || (busy && rate >= HD30)
}

/// How long a camera's frames take to encode, against the time between
/// them: busy once x264 has taken more than [`Self::BUSY`] of it over
/// [`Self::SPAN`] (a processor shared with a game or a build, or one too
/// slow for medium at 720p30).
#[derive(Default)]
pub struct EncodeLoad {
    spent: std::time::Duration,
    frames: u32,
    since: Option<std::time::Instant>,
}

impl EncodeLoad {
    /// The share of the time between frames that makes x264 busy.
    pub const BUSY: f64 = 0.5;
    /// How long the share is measured over before it counts.
    pub const SPAN: std::time::Duration = std::time::Duration::from_secs(3);

    /// Counts a frame that took `spent` to encode at `now`, from a camera
    /// at `fps`: true once a span shows the encoder busy.
    pub fn busy(&mut self, now: std::time::Instant, spent: std::time::Duration, fps: u32) -> bool {
        let since = *self.since.get_or_insert(now);
        self.spent += spent;
        self.frames += 1;
        if now.duration_since(since) < Self::SPAN {
            return false;
        }
        let share =
            self.spent.as_secs_f64() * f64::from(fps.max(1)) / f64::from(self.frames.max(1));
        (self.spent, self.frames, self.since) = (std::time::Duration::ZERO, 0, Some(now));
        share > Self::BUSY
    }
}

/// Pixels a second at 1280×720 and 30 frames, and at 1920×1080 and 30.
const HD30: u64 = 1280 * 720 * 30;
const FULL_HD30: u64 = 1920 * 1080 * 30;

impl X264 {
    /// The settings for `effort` at `width` by `height` and `fps`, on a
    /// processor of `cores`. A screen goes at the effort chosen: superfast,
    /// or faster with "Higher quality". A camera gets more where it costs
    /// little: medium up to 720p30 on 8 cores or more (Discord's client
    /// films 720p30 with a hardware or OpenH264 encoder, which medium x264
    /// beats at the same bitrate), faster up to 1080p30 on 6 cores or more
    /// and for 720p30 on fewer, and veryfast beyond, so 1080p60 or the
    /// camera's 4K never takes the processor from the call. Keyframes come
    /// as [`keyframe_interval`] says (`server_ms` is the voice server's),
    /// and whenever someone asks, at [`KEYFRAME_IP_PERCENT`].
    pub fn choose(
        effort: Effort,
        width: u32,
        height: u32,
        fps: u32,
        cores: usize,
        server_ms: Option<u64>,
    ) -> Self {
        let rate = u64::from(width) * u64::from(height) * u64::from(fps.max(1));
        let preset = match effort {
            Effort::Light => "superfast",
            Effort::High => "faster",
            Effort::Camera if rate <= HD30 && cores >= 8 => "medium",
            Effort::Camera if rate <= HD30 || (rate <= FULL_HD30 && cores >= 6) => "faster",
            Effort::Camera => "veryfast",
        };
        Self {
            preset,
            aq: effort == Effort::Camera,
            keyint: keyframe_interval(fps, server_ms),
            ip_percent: KEYFRAME_IP_PERCENT,
        }
    }
}

pub struct Encoder {
    raw: *mut Raw,
    codec: Codec,
    effort: Effort,
    /// The colours its pictures come in, as the stream says.
    colours: Colours,
    /// Which encoder runs: "libvpx", "x264", or FFmpeg's name for a
    /// hardware one, such as "h264_nvenc".
    engine: String,
    encode: Encode,
    set_bitrate: SetBitrate,
    free: Free,
    /// The bitrate aimed for, in kbit/s.
    kbps: u32,
    width: u32,
    height: u32,
    fps: u32,
    /// The frame as I420, for [`Self::encode`]: a full-size luma plane, then
    /// two quarter-size chroma planes. Empty until it's first needed: the
    /// screen and the camera arrive as I420.
    planes: Vec<u8>,
    /// The frame as B, G, R, A, for [`Self::encode`] in BT.709's colours.
    bgra: Vec<u8>,
    out: Vec<u8>,
}

// SAFETY: no library keeps thread-local state past a call; one thread uses
// the encoder at a time.
unsafe impl Send for Encoder {}

/// One encoded frame.
pub struct Frame<'a> {
    pub data: &'a [u8],
    pub keyframe: bool,
}

/// An opened encoder's handle and functions, and its name.
type Opened = (*mut Raw, Encode, SetBitrate, Free, String);

impl Encoder {
    /// An encoder for `width` by `height` frames, which must be even. With
    /// `hardware`, H264 goes to the GPU's encoder where there is one, and to
    /// x264 otherwise. H265 and AV1 have only the GPU's.
    #[allow(clippy::too_many_arguments, reason = "an encoder's every setting")]
    pub fn new(
        codec: Codec,
        width: u32,
        height: u32,
        fps: u32,
        kbps: u32,
        effort: Effort,
        hardware: bool,
        colours: Colours,
    ) -> Result<Self> {
        if width == 0 || height == 0 || !width.is_multiple_of(2) || !height.is_multiple_of(2) {
            bail!("{codec:?} frames need an even size, not {width}x{height}");
        }
        let bt709 = c_uint::from(colours == Colours::Bt709);
        let camera = effort == Effort::Camera;
        let opened = match hardware
            .then(|| open_hardware(codec, (width, height, fps), kbps, bt709, camera))
        {
            Some(Ok(opened)) => opened,
            _ => open_software(codec, width, height, fps, kbps, effort, bt709)?,
        };
        let (raw, encode, set_bitrate, free, engine) = opened;
        let pixels = (width * height) as usize;
        Ok(Self {
            raw,
            codec,
            effort,
            colours,
            engine,
            encode,
            set_bitrate,
            free,
            kbps,
            width,
            height,
            fps,
            planes: Vec::new(),
            bgra: Vec::new(),
            // Even a keyframe of noise fits.
            out: vec![0; pixels * 2 + 4096],
        })
    }

    /// Which encoder runs: "libvpx", "x264", or FFmpeg's name for a
    /// hardware one, such as "h264_nvenc".
    pub fn engine(&self) -> &str {
        &self.engine
    }

    fn hardware(&self) -> bool {
        !matches!(self.engine.as_str(), "libvpx" | "x264")
    }

    /// After a frame failed on the GPU's encoder, which of FFmpeg's calls
    /// failed and its error; before, why the encoders tried before this one
    /// didn't open. Empty for the others, and with nothing to say.
    fn why(&self) -> String {
        #[cfg(hwenc)]
        if self.hardware() {
            // SAFETY: a hardware engine's raw came from backcord_hwenc_new and
            // is still live; its text ends with a zero and is copied here.
            let why = unsafe { std::ffi::CStr::from_ptr(backcord_hwenc_why(self.raw)) };
            return why.to_string_lossy().into_owned();
        }
        String::new()
    }

    /// Puts `opened` in place of the encoder running now.
    fn replace(&mut self, opened: Opened) {
        // SAFETY: raw came from its codec's constructor and is freed once.
        unsafe { (self.free)(self.raw) };
        (
            self.raw,
            self.encode,
            self.set_bitrate,
            self.free,
            self.engine,
        ) = opened;
    }

    pub fn codec(&self) -> Codec {
        self.codec
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// The bitrate aimed for, in kbit/s.
    pub fn bitrate(&self) -> u32 {
        self.kbps
    }

    /// Aims for `kbps` from the next frame on, without a keyframe.
    pub fn set_bitrate(&mut self, kbps: u32) -> Result<()> {
        // SAFETY: raw came from this codec's constructor and is still live.
        if unsafe { (self.set_bitrate)(self.raw, kbps) } != 0 {
            bail!("the {:?} encoder refused {kbps} kbit/s", self.codec);
        }
        self.kbps = kbps;
        Ok(())
    }

    /// Encodes RGBA pixels of the encoder's size, shown at `pts` in
    /// [`CLOCK`] units, in its colours. None when the encoder skipped the
    /// frame.
    pub fn encode(&mut self, rgba: &[u8], pts: u64, keyframe: bool) -> Result<Option<Frame<'_>>> {
        let (width, height) = (self.width, self.height);
        let pixels = (width * height) as usize;
        if rgba.len() < pixels * 4 {
            bail!("a frame smaller than the encoder's");
        }
        let mut planes = std::mem::take(&mut self.planes);
        planes.resize(pixels + pixels / 2, 0);
        let (y, chroma) = planes.split_at_mut(pixels);
        let (u, v) = chroma.split_at_mut(pixels / 4);
        if self.colours == Colours::Bt709 {
            // In the colours the stream says it has; that converter takes
            // B, G, R, A.
            let mut bgra = std::mem::take(&mut self.bgra);
            bgra.clear();
            bgra.extend(
                rgba[..pixels * 4]
                    .chunks_exact(4)
                    .flat_map(|pixel| [pixel[2], pixel[1], pixel[0], pixel[3]]),
            );
            crate::picture::argb_to_h420(
                &bgra,
                width * 4,
                (width, height),
                &mut Vec::new(),
                (y, u, v),
                (width, width / 2, width / 2),
                width,
                height,
            );
            self.bgra = bgra;
        } else {
            // libyuv names formats by their order in a little-endian word:
            // its ABGR is R, G, B, A in memory, and it gives BT.601's colours.
            yuv_helper::abgr_to_i420(
                rgba,
                width * 4,
                y,
                width,
                u,
                width / 2,
                v,
                width / 2,
                width as i32,
                height as i32,
            );
        }
        let encoded =
            self.encode_planes([(y, width), (u, width / 2), (v, width / 2)], pts, keyframe);
        self.planes = planes;
        self.frame(encoded?)
    }

    /// Encodes an I420 picture of the encoder's size, like [`Self::encode`].
    pub fn encode_i420(
        &mut self,
        picture: &I420Buffer,
        pts: u64,
        keyframe: bool,
    ) -> Result<Option<Frame<'_>>> {
        if (picture.width(), picture.height()) != (self.width, self.height) {
            bail!("a picture of another size than the encoder's");
        }
        let (y, u, v) = picture.data();
        let (y_stride, u_stride, v_stride) = picture.strides();
        let encoded =
            self.encode_planes([(y, y_stride), (u, u_stride), (v, v_stride)], pts, keyframe);
        self.frame(encoded?)
    }

    /// Encodes a camera's picture, at least the encoder's size: its top left
    /// corner, when it's larger, as a picture an odd size loses a row or a
    /// column.
    pub fn encode_picture(
        &mut self,
        picture: &crate::picture::I420<'_>,
        pts: u64,
        keyframe: bool,
    ) -> Result<Option<Frame<'_>>> {
        if picture.width < self.width || picture.height < self.height {
            bail!("a picture smaller than the encoder's");
        }
        let [y_stride, u_stride, v_stride] = picture.strides;
        let encoded = self.encode_planes(
            [
                (picture.y, y_stride),
                (picture.u, u_stride),
                (picture.v, v_stride),
            ],
            pts,
            keyframe,
        );
        self.frame(encoded?)
    }

    /// Encodes three planes, each with its stride, into `out`: the encoded
    /// size and whether it's a keyframe, or None when the frame was skipped.
    /// When a hardware H264 encoder fails, x264 takes over from this frame,
    /// with a keyframe; H265 and AV1 have nothing to take over.
    fn encode_planes(
        &mut self,
        planes: [(&[u8], u32); 3],
        pts: u64,
        keyframe: bool,
    ) -> Result<Option<(usize, bool)>> {
        match self.encode_once(planes, pts, keyframe) {
            Err(error) if self.hardware() && self.codec == Codec::H264 => {
                tracing::warn!(engine = self.engine, %error, "the GPU's encoder failed; encoding with x264");
                let (codec, width, height, fps) = (self.codec, self.width, self.height, self.fps);
                let bt709 = c_uint::from(self.colours == Colours::Bt709);
                let opened =
                    open_software(codec, width, height, fps, self.kbps, self.effort, bt709)?;
                self.replace(opened);
                self.encode_once(planes, pts, true)
            }
            encoded => encoded,
        }
    }

    fn encode_once(
        &mut self,
        [(y, y_stride), (u, u_stride), (v, v_stride)]: [(&[u8], u32); 3],
        pts: u64,
        keyframe: bool,
    ) -> Result<Option<(usize, bool)>> {
        let mut is_key: c_int = 0;
        // SAFETY: the planes hold a picture of this encoder's size at these
        // strides, and the output buffer is sized for its frames; all stay
        // put during the call.
        let written = unsafe {
            (self.encode)(
                self.raw,
                y.as_ptr(),
                y_stride as c_int,
                u.as_ptr(),
                u_stride as c_int,
                v.as_ptr(),
                v_stride as c_int,
                pts as c_longlong,
                (CLOCK / u64::from(self.fps)) as c_ulong,
                c_int::from(keyframe),
                self.out.as_mut_ptr(),
                self.out.len(),
                &mut is_key,
            )
        };
        match written {
            ..0 => bail!(
                "{:?} encoding failed ({written}) {}",
                self.codec,
                self.why()
            ),
            0 => Ok(None),
            _ => Ok(Some((written as usize, is_key != 0))),
        }
    }

    fn frame(&self, encoded: Option<(usize, bool)>) -> Result<Option<Frame<'_>>> {
        Ok(encoded.map(|(size, keyframe)| Frame {
            data: &self.out[..size],
            keyframe,
        }))
    }
}

/// libvpx for VP8, x264 for H264.
fn open_software(
    codec: Codec,
    width: u32,
    height: u32,
    fps: u32,
    kbps: u32,
    effort: Effort,
    bt709: c_uint,
) -> Result<Opened> {
    let threads = std::thread::available_parallelism().map_or(1, |cores| cores.get().min(4)) as u32;
    // Null means the library refused the configuration.
    let opened: Opened = match codec {
        Codec::Vp8 => (
            // SAFETY: plain values.
            unsafe { backcord_vp8_new(width, height, fps, kbps, threads) },
            backcord_vp8_encode,
            backcord_vp8_set_bitrate,
            backcord_vp8_free,
            "libvpx".into(),
        ),
        Codec::H264 => {
            let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
            let settings = X264::choose(
                effort,
                width,
                height,
                fps,
                cores,
                backcord_discord::call_video::server_keyframe_ms(),
            );
            let preset = std::ffi::CString::new(settings.preset).unwrap_or_default();
            tracing::info!(
                width,
                height,
                fps,
                kbps,
                ?effort,
                preset = settings.preset,
                aq = settings.aq,
                keyint = settings.keyint,
                ip_percent = settings.ip_percent,
                threads,
                cores,
                bt709 = bt709 != 0,
                "x264 settings: zero latency, Main profile, ABR with a second's VBV, limited range"
            );
            (
                // SAFETY: plain values, and a terminated string that
                // outlives the call, which x264 copies.
                unsafe {
                    backcord_h264_new(
                        width,
                        height,
                        fps,
                        kbps,
                        threads,
                        preset.as_ptr(),
                        c_uint::from(settings.aq),
                        settings.keyint,
                        bt709,
                        settings.ip_percent,
                    )
                },
                backcord_h264_encode,
                backcord_h264_set_bitrate,
                backcord_h264_free,
                "x264".into(),
            )
        }
        Codec::H265 | Codec::Av1 => bail!(
            "{} encodes only on a GPU, and this one has no encoder for it",
            codec.name()
        ),
    };
    if opened.0.is_null() {
        bail!("could not start the {codec:?} encoder");
    }
    Ok(opened)
}

/// The GPU's encoder for `codec`, or why each one tried didn't open.
/// A `camera`'s gets camera settings (see native/hwenc.c).
#[cfg(hwenc)]
fn open_hardware(
    codec: Codec,
    (width, height, fps): (u32, u32, u32),
    kbps: u32,
    bt709: c_uint,
    camera: bool,
) -> Result<Opened, String> {
    let keyint = keyframe_interval(fps, backcord_discord::call_video::server_keyframe_ms());
    let number = match codec {
        Codec::H264 => 0,
        Codec::H265 => 1,
        Codec::Av1 => 2,
        Codec::Vp8 => return Err("no GPU encoder for VP8 is built in".into()),
    };
    let mut report = [0u8; 512];
    // SAFETY: plain values and a buffer of the size given, which the shim
    // ends with a zero.
    let raw = unsafe {
        backcord_hwenc_new(
            number,
            width,
            height,
            fps,
            kbps,
            bt709,
            c_uint::from(camera),
            keyint,
            report.as_mut_ptr().cast(),
            report.len(),
        )
    };
    let report = std::ffi::CStr::from_bytes_until_nul(&report).map_or_else(
        |_| String::new(),
        |text| text.to_string_lossy().into_owned(),
    );
    if raw.is_null() {
        tracing::info!(?codec, tried = report, "no GPU encoder opened");
        return Err(report);
    }
    tracing::info!(
        engine = report,
        ?codec,
        width,
        height,
        fps,
        kbps,
        keyint,
        camera,
        bt709 = bt709 != 0,
        "encoding on the GPU: low-latency preset (a camera's slower, with spatial AQ), no B-frames, VBR capped at the target, Main profile for H264, limited range"
    );
    Ok((
        raw,
        backcord_hwenc_encode,
        backcord_hwenc_set_bitrate,
        backcord_hwenc_free,
        report,
    ))
}

#[cfg(not(hwenc))]
fn open_hardware(
    _: Codec,
    _: (u32, u32, u32),
    _: u32,
    _: c_uint,
    _: bool,
) -> Result<Opened, String> {
    Err("no GPU encoder is built in".into())
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: raw came from this codec's constructor and is freed once.
        unsafe { (self.free)(self.raw) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::Decoder;

    /// Four frames of moving colour, the third a forced keyframe, and the
    /// engine that encoded them.
    fn encode_four(
        codec: Codec,
        effort: Effort,
        (width, height): (u32, u32),
        hardware: bool,
    ) -> (Vec<(bool, Vec<u8>)>, String) {
        let mut encoder = Encoder::new(
            codec,
            width,
            height,
            30,
            500,
            effort,
            hardware,
            Colours::Bt601,
        )
        .unwrap();
        let mut rgba = vec![0u8; (width * height * 4) as usize];
        let mut frames = vec![];
        for frame in 0..4u64 {
            for (index, pixel) in rgba.chunks_exact_mut(4).enumerate() {
                pixel.copy_from_slice(&[(index as u64 + frame * 8) as u8, 90, 200, 255]);
            }
            if frame == 1 {
                encoder.set_bitrate(250).unwrap();
                assert_eq!(encoder.bitrate(), 250);
            }
            let encoded = encoder
                .encode(&rgba, frame * 3000, frame == 2)
                .unwrap()
                .unwrap();
            frames.push((encoded.keyframe, encoded.data.to_vec()));
        }
        assert!(Encoder::new(codec, 63, 36, 30, 500, effort, hardware, Colours::Bt601).is_err());
        (frames, encoder.engine().to_owned())
    }

    #[test]
    fn encodes_vp8_keyframes_and_deltas() {
        let (frames, _) = encode_four(Codec::Vp8, Effort::Light, (64, 36), false);
        for (keyframe, data) in &frames {
            // A keyframe's tag has bit 0 clear, and its size follows the start code.
            assert_eq!(*keyframe, data[0] & 1 == 0);
            if *keyframe {
                assert_eq!(&data[3..6], &[0x9d, 0x01, 0x2a]);
                let size = |at: usize| u16::from_le_bytes([data[at], data[at + 1]]) & 0x3fff;
                assert_eq!((size(6), size(8)), (64, 36));
            }
        }
        let keys: Vec<bool> = frames.iter().map(|(key, _)| *key).collect();
        assert_eq!(keys[..3], [true, false, true]);
    }

    /// BadgeFarmer's blank stream: the smallest picture H264 takes, 2 by 2.
    #[test]
    fn encodes_h264_at_two_pixels() {
        check_h264(Effort::Light, (2, 2), false);
    }

    /// Main profile H264 at `size` that decodes: parameter sets and an IDR
    /// first, a forced IDR third. Returns the engine.
    fn check_h264(effort: Effort, size: (u32, u32), hardware: bool) -> String {
        let (frames, engine) = encode_four(Codec::H264, effort, size, hardware);
        {
            let keys: Vec<bool> = frames.iter().map(|(key, _)| *key).collect();
            assert_eq!(keys[..3], [true, false, true]);
            let units = |data| backcord_discord::rtp::nal_units(data);
            let types =
                |data| -> Vec<u8> { units(data).iter().map(|unit| unit[0] & 0x1f).collect() };
            let first = types(&frames[0].1);
            assert!(
                first.starts_with(&[7, 8]) && first.contains(&5),
                "parameter sets, then an IDR slice: {first:?}"
            );
            // The sequence parameter set's profile_idc: Main, as Discord's
            // client sends.
            assert_eq!(units(&frames[0].1)[0][1], 77);
            assert!(!types(&frames[1].1).contains(&5), "a delta frame");
            let mut decoder = Decoder::new(Codec::H264).unwrap();
            let mut shown = 0;
            for (_, data) in &frames {
                if let Some(picture) = decoder.decode(data).unwrap() {
                    assert_eq!((picture.width, picture.height), size);
                    shown += 1;
                }
            }
            assert!(
                shown >= 3,
                "{shown} pictures from {engine} at {effort:?} effort"
            );
        }
        engine
    }

    #[test]
    fn x264_works_harder_on_a_camera_where_the_processor_has_room() {
        let camera = |width, height, fps, cores| {
            X264::choose(Effort::Camera, width, height, fps, cores, None)
        };
        assert_eq!(camera(1280, 720, 30, 8).preset, "medium");
        assert_eq!(camera(1280, 720, 30, 4).preset, "faster", "few cores");
        assert_eq!(camera(640, 360, 30, 2).preset, "faster");
        assert_eq!(camera(1920, 1080, 30, 8).preset, "faster");
        assert_eq!(camera(1920, 1080, 30, 4).preset, "veryfast");
        assert_eq!(
            camera(1280, 720, 60, 16).preset,
            "faster",
            "720p60 is 1080p30's pixels"
        );
        assert_eq!(camera(1920, 1080, 60, 16).preset, "veryfast");
        assert_eq!(camera(3840, 2160, 30, 32).preset, "veryfast");
        assert!(
            camera(1280, 720, 30, 8).aq,
            "faces and walls keep their detail"
        );
        assert_eq!(camera(1280, 720, 30, 8).keyint, LONG_GOP);
        assert_eq!(camera(1280, 720, 30, 8).ip_percent, KEYFRAME_IP_PERCENT);
        assert_eq!(
            X264::choose(Effort::Camera, 1280, 720, 30, 8, Some(2000)).keyint,
            60,
            "the voice server's interval"
        );
        // A screen at the effort chosen, without adaptive quantization,
        // which blurs text.
        for (effort, preset) in [(Effort::Light, "superfast"), (Effort::High, "faster")] {
            for (width, height, fps) in [(1280, 720, 30), (1920, 1080, 60), (3840, 2160, 60)] {
                let settings = X264::choose(effort, width, height, fps, 16, None);
                assert_eq!(settings.preset, preset);
                assert!(!settings.aq);
                assert_eq!(settings.keyint, LONG_GOP);
            }
        }
    }

    #[test]
    fn keyframes_come_as_the_voice_server_says_or_when_asked() {
        // Discord's client keeps libwebrtc's 3000 frames.
        assert_eq!(keyframe_interval(30, None), 3000);
        assert_eq!(keyframe_interval(60, None), 3000);
        assert_eq!(keyframe_interval(30, Some(0)), 3000, "no interval");
        assert_eq!(keyframe_interval(30, Some(5000)), 150);
        assert_eq!(keyframe_interval(60, Some(1000)), 60);
        assert_eq!(keyframe_interval(30, Some(1010)), 31, "rounded up");
        assert_eq!(keyframe_interval(30, Some(10)), 1, "every frame at most");
        assert_eq!(keyframe_interval(0, Some(2000)), 2);
        assert_eq!(
            keyframe_interval(30, Some(3_600_000)),
            LONG_GOP,
            "never longer than Discord's own"
        );
    }

    #[test]
    fn a_camera_above_720p_goes_to_the_gpu() {
        assert!(!camera_on_gpu(1280, 720, 30, false), "x264's medium");
        assert!(!camera_on_gpu(640, 360, 30, true), "small, even when busy");
        assert!(!camera_on_gpu(1280, 720, 15, true), "below 720p30");
        assert!(
            camera_on_gpu(1280, 720, 30, true),
            "720p30 on a busy processor"
        );
        assert!(camera_on_gpu(1280, 720, 60, false), "720p60");
        assert!(camera_on_gpu(1920, 1080, 30, false));
        assert!(
            camera_on_gpu(1920, 1080, 15, false),
            "more pixels than 720p30"
        );
        assert!(camera_on_gpu(3840, 2160, 30, false));
    }

    #[test]
    fn x264_is_busy_past_half_the_time_between_frames() {
        let start = std::time::Instant::now();
        let frame = std::time::Duration::from_millis(33);
        let run = |took: u64| {
            let mut load = EncodeLoad::default();
            let mut verdicts = vec![];
            for n in 0..=200u32 {
                let now = start + frame * n;
                verdicts.push(load.busy(now, std::time::Duration::from_millis(took), 30));
            }
            verdicts
        };
        let calm = run(10);
        assert!(calm.iter().all(|busy| !busy), "10 ms of 33");
        let busy = run(20);
        let first = busy.iter().position(|&busy| busy).expect("20 ms of 33");
        assert_eq!(first, 91, "once three seconds have passed");
        assert!(!busy[..first].iter().any(|&busy| busy));
    }

    /// x264 announces the matrix the picture was converted with, and the
    /// limited range, which the decoder reads back.
    #[test]
    fn h264_says_its_colours() {
        for colours in [Colours::Bt601, Colours::Bt709] {
            let mut encoder =
                Encoder::new(Codec::H264, 64, 36, 30, 500, Effort::Camera, false, colours).unwrap();
            let rgba = vec![128u8; 64 * 36 * 4];
            let frame = encoder
                .encode(&rgba, 0, true)
                .unwrap()
                .unwrap()
                .data
                .to_vec();
            let mut decoder = Decoder::new(Codec::H264).unwrap();
            let picture = decoder.decode(&frame).unwrap().unwrap();
            assert_eq!(picture.said, Some(colours));
            assert!(!picture.full_range);
        }
    }

    #[test]
    fn encodes_main_profile_h264_that_decodes() {
        for effort in [Effort::Light, Effort::High, Effort::Camera] {
            assert_eq!(check_h264(effort, (64, 36), false), "x264");
        }
    }

    /// H265 on the GPU, where it has an encoder for it: parameter sets and
    /// an IDR first, a delta, then a forced IDR. BACKCORD can't decode H265,
    /// so this reads the units' types.
    #[test]
    fn encodes_h265_on_the_gpu() {
        if Encoder::new(
            Codec::H265,
            320,
            180,
            30,
            500,
            Effort::Light,
            true,
            Colours::Bt601,
        )
        .is_err()
        {
            eprintln!("no GPU encoder for H265 here");
            return;
        }
        assert!(
            Encoder::new(
                Codec::H265,
                320,
                180,
                30,
                500,
                Effort::Light,
                false,
                Colours::Bt601
            )
            .is_err()
        );
        let (frames, engine) = encode_four(Codec::H265, Effort::Light, (320, 180), true);
        eprintln!("encoded with {engine}");
        let types = |data| -> Vec<u8> {
            backcord_discord::rtp::nal_units(data)
                .iter()
                .map(|unit| (unit[0] >> 1) & 0x3f)
                .collect()
        };
        let idr = |types: &[u8]| types.iter().any(|kind| matches!(kind, 19 | 20));
        let first = types(&frames[0].1);
        assert!(
            first.starts_with(&[32, 33, 34]) && idr(&first),
            "VPS, SPS, PPS, IDR: {first:?}"
        );
        assert!(!idr(&types(&frames[1].1)), "a delta frame");
        assert!(idr(&types(&frames[2].1)), "the forced keyframe");
        let keys: Vec<bool> = frames.iter().map(|(key, _)| *key).collect();
        assert_eq!(keys[..3], [true, false, true]);
    }

    /// AV1 on the GPU, where it has an encoder for it: a sequence header
    /// before the first frame and the forced keyframe, not the delta, and
    /// OBUs that packetize whole.
    #[test]
    fn encodes_av1_on_the_gpu() {
        if Encoder::new(
            Codec::Av1,
            320,
            180,
            30,
            500,
            Effort::Light,
            true,
            Colours::Bt601,
        )
        .is_err()
        {
            eprintln!("no GPU encoder for AV1 here");
            return;
        }
        assert!(
            Encoder::new(
                Codec::Av1,
                320,
                180,
                30,
                500,
                Effort::Light,
                false,
                Colours::Bt601
            )
            .is_err()
        );
        let (frames, engine) = encode_four(Codec::Av1, Effort::Light, (320, 180), true);
        eprintln!("encoded with {engine}");
        let sequence = |data| {
            backcord_discord::rtp::obu_elements(data)
                .expect("OBUs within the frame")
                .first()
                .is_some_and(|element| (element[0] >> 3) & 0x0f == 1)
        };
        let keys: Vec<bool> = frames.iter().map(|(key, _)| *key).collect();
        assert_eq!(keys[..3], [true, false, true]);
        assert!(sequence(&frames[0].1) && sequence(&frames[2].1));
        assert!(!sequence(&frames[1].1), "a delta frame");
    }

    /// The GPU's encoder where this machine has one, x264 where it hasn't:
    /// the same stream either way.
    #[test]
    fn encodes_h264_on_the_gpu_or_falls_back() {
        let engine = check_h264(Effort::Light, (320, 180), true);
        eprintln!("encoded with {engine}");
    }

    /// NVIDIA's encoder takes a second of frames in each codec, as a stream's
    /// and as a camera's, with a new bitrate and a keyframe asked for on the
    /// way. In a call a card that fails goes over to x264 with a line in the
    /// log; here it fails, with the call that failed and FFmpeg's error:
    /// `backcord_core-<hash>.exe nvenc_encodes --ignored --nocapture`
    #[cfg(windows)]
    #[test]
    #[ignore = "needs a graphics card of NVIDIA's"]
    fn nvenc_encodes_every_codec_without_falling_back() {
        const SIZE: (u32, u32) = (1920, 1080);
        const FRAMES: u32 = 60;
        const NEW_BITRATE: u32 = 20;
        const ASKED: u32 = 40;
        let pictures: Vec<_> = (0..4).map(|n| camera_scene(n, SIZE)).collect();
        let run = |codec: Codec, effort: Effort| -> Result<String, String> {
            let camera = effort == Effort::Camera;
            // Encoder::new would drop the reason with H264, and open x264.
            let (raw, _, _, free, _) = open_hardware(codec, (SIZE.0, SIZE.1, 60), 6000, 0, camera)
                .map_err(|tried| format!("no encoder opened: {tried}"))?;
            // SAFETY: raw came from its constructor and is freed once.
            unsafe { free(raw) };
            let mut encoder = Encoder::new(
                codec,
                SIZE.0,
                SIZE.1,
                60,
                6000,
                effort,
                true,
                Colours::Bt601,
            )
            .map_err(|error| format!("opened once, not twice: {error}"))?;
            if !encoder.engine().ends_with("_nvenc") {
                return Err(format!("{} opened: {}", encoder.engine(), encoder.why()));
            }
            let mut keyframes = vec![];
            for frame in 0..FRAMES {
                if frame == NEW_BITRATE {
                    encoder
                        .set_bitrate(3000)
                        .map_err(|error| error.to_string())?;
                }
                let picture = &pictures[frame as usize % pictures.len()];
                let (y, chroma) = picture.split_at((SIZE.0 * SIZE.1) as usize);
                let (u, v) = chroma.split_at(chroma.len() / 2);
                let planes = [(y, SIZE.0), (u, SIZE.0 / 2), (v, SIZE.0 / 2)];
                // Not encode_planes, which has x264 take over.
                let (_, keyframe) = encoder
                    .encode_once(
                        planes,
                        u64::from(frame) * 1500,
                        frame == 0 || frame == ASKED,
                    )
                    .map_err(|error| format!("frame {frame}: {error}"))?
                    .ok_or_else(|| format!("frame {frame}: nothing came out"))?;
                if keyframe {
                    keyframes.push(frame);
                }
            }
            if keyframes != [0, ASKED] {
                return Err(format!("keyframes at {keyframes:?}, not at 0 and {ASKED}"));
            }
            Ok(encoder.engine().to_owned())
        };
        // Every one's outcome: which of them fail says where to look.
        let mut failures = vec![];
        for codec in [Codec::H264, Codec::H265, Codec::Av1] {
            for (kind, effort) in [("stream", Effort::Light), ("camera", Effort::Camera)] {
                match run(codec, effort) {
                    Ok(engine) => eprintln!("{codec:?}, {kind}: {engine}"),
                    Err(why) => failures.push(format!("{codec:?}, {kind}: {why}")),
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    /// A camera-like 720p picture: a textured wall panning a pixel a frame,
    /// a face-sized ellipse crossing it, and a little sensor noise.
    fn camera_scene(frame: u32, (width, height): (u32, u32)) -> Vec<u8> {
        let (w, h) = (width as usize, height as usize);
        let mut planes = vec![128u8; w * h * 3 / 2];
        let mut seed = 0x9e37_79b9u32 ^ frame.wrapping_mul(2_654_435_761);
        let (cx, cy) = (200.0 + 6.0 * f64::from(frame), f64::from(height) / 2.0);
        for y in 0..h {
            for x in 0..w {
                let (fx, fy) = ((x as f64) + f64::from(frame), y as f64);
                let wall = 70.0 + 0.05 * fx + 14.0 * (fx * 0.21).sin() * (fy * 0.17).cos();
                let (dx, dy) = ((x as f64 - cx) / 140.0, (fy - cy) / 190.0);
                let face = dx * dx + dy * dy < 1.0;
                let value = if face {
                    170.0 + 10.0 * ((x as f64) * 0.5).sin() + 8.0 * (fy * 0.4).cos()
                } else {
                    wall
                };
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let noise = f64::from((seed >> 24) % 7) - 3.0;
                planes[y * w + x] = (value + noise).clamp(16.0, 235.0) as u8;
            }
        }
        for (index, value) in planes[w * h..].iter_mut().enumerate() {
            *value = 120 + ((index % (w / 2)) / 40) as u8;
        }
        planes
    }

    /// x264 for `settings` at `kbps`, as a camera at 720p30.
    fn camera_x264(size: (u32, u32), settings: X264, kbps: u32) -> Encoder {
        let preset = std::ffi::CString::new(settings.preset).unwrap();
        // SAFETY: plain values and a terminated string x264 copies.
        let raw = unsafe {
            backcord_h264_new(
                size.0,
                size.1,
                30,
                kbps,
                4,
                preset.as_ptr(),
                c_uint::from(settings.aq),
                settings.keyint,
                0,
                settings.ip_percent,
            )
        };
        assert!(!raw.is_null());
        Encoder {
            raw,
            codec: Codec::H264,
            effort: Effort::Camera,
            colours: Colours::Bt601,
            engine: "x264".into(),
            encode: backcord_h264_encode,
            set_bitrate: backcord_h264_set_bitrate,
            free: backcord_h264_free,
            kbps,
            width: size.0,
            height: size.1,
            fps: 30,
            planes: Vec::new(),
            bgra: Vec::new(),
            out: vec![0; (size.0 * size.1 * 2 + 4096) as usize],
        }
    }

    /// Each frame's size and luma PSNR, for `frames` frames at `kbps` with
    /// keyframes asked for at `asked`.
    fn camera_run(
        settings: X264,
        kbps: u32,
        frames: u32,
        asked: &[u32],
    ) -> Vec<(usize, bool, f64)> {
        let size = (1280, 720);
        let (w, h) = (size.0 as usize, size.1 as usize);
        let mut encoder = camera_x264(size, settings, kbps);
        let mut decoder = Decoder::new(Codec::H264).unwrap();
        let mut out = vec![];
        for frame in 0..frames {
            let source = camera_scene(frame, size);
            let (y, chroma) = source.split_at(w * h);
            let (u, v) = chroma.split_at(w * h / 4);
            let planes = [(y, size.0), (u, size.0 / 2), (v, size.0 / 2)];
            let (bytes, keyframe) = encoder
                .encode_planes(planes, u64::from(frame) * 3000, asked.contains(&frame))
                .unwrap()
                .unwrap();
            let picture = decoder.decode(&encoder.out[..bytes]).unwrap().unwrap();
            let shown = picture.i420();
            let stride = shown.strides[0] as usize;
            let mut error = 0.0;
            for row in 0..h {
                for x in 0..w {
                    let diff = f64::from(shown.y[row * stride + x]) - f64::from(y[row * w + x]);
                    error += diff * diff;
                }
            }
            let mse = (error / (w * h) as f64).max(1e-9);
            out.push((bytes, keyframe, 10.0 * (255.0 * 255.0 / mse).log10()));
        }
        out
    }

    /// The numbers in docs/voice.md: what a keyframe asked for mid-call
    /// costs at each ipratio, and what periodic keyframes every 6 s cost
    /// against libwebrtc's long interval. `cargo test --profile fast -p
    /// backcord-core --lib measure_camera_keyframes -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement, which takes a minute"]
    fn measure_camera_keyframes() {
        let base = X264::choose(Effort::Camera, 1280, 720, 30, 8, None);
        let mean = |values: &[f64]| values.iter().sum::<f64>() / values.len() as f64;
        for (kbps, ip_percent) in [140, 120, 110, 100, 90]
            .into_iter()
            .flat_map(|ip| [(2500, ip), (800, ip)])
        {
            let run = camera_run(X264 { ip_percent, ..base }, kbps, 150, &[0, 90]);
            let after: Vec<f64> = run[91..106].iter().map(|f| f.2).collect();
            let before: Vec<f64> = run[75..90].iter().map(|f| f.2).collect();
            let deltas: Vec<f64> = run[60..90].iter().map(|f| f.0 as f64).collect();
            eprintln!(
                "{kbps} kbit/s, ipratio {:.2}: keyframe {} kB (deltas {:.1} kB), PSNR at the keyframe {:.2} dB, 15 frames before {:.2}, 15 after {:.2} (lowest {:.2}), overall {:.2}",
                f64::from(ip_percent) / 100.0,
                run[90].0 / 1000,
                mean(&deltas) / 1000.0,
                run[90].2,
                mean(&before),
                mean(&after),
                after.iter().copied().fold(f64::MAX, f64::min),
                mean(&run.iter().map(|f| f.2).collect::<Vec<_>>()),
            );
        }
        for (kbps, keyint) in [(2500, 180), (2500, LONG_GOP), (800, 180), (800, LONG_GOP)] {
            let run = camera_run(X264 { keyint, ..base }, kbps, 390, &[0]);
            let keys = run.iter().filter(|f| f.1).count();
            let around: Vec<f64> = run[180..195]
                .iter()
                .chain(&run[360..375])
                .map(|f| f.2)
                .collect();
            let bytes: usize = run.iter().map(|f| f.0).sum();
            eprintln!(
                "{kbps} kbit/s, keyint {keyint}: {keys} keyframes in 13 s, {:.0} kbit/s, PSNR {:.2} dB overall, {:.2} in the half second after 6 s and 12 s",
                bytes as f64 * 8.0 / 13.0 / 1000.0,
                mean(&run.iter().map(|f| f.2).collect::<Vec<_>>()),
                mean(&around),
            );
        }
    }

    /// What a camera costs each engine at `size` and 30 frames a second:
    /// milliseconds a frame, luma PSNR and kbit/s over five seconds.
    fn camera_engine(size: (u32, u32), hardware: bool) -> (String, f64, f64, f64) {
        let (w, h) = (size.0 as usize, size.1 as usize);
        let kbps = crate::voice::CameraQuality::bitrate(size.0, size.1, 30);
        let mut encoder = Encoder::new(
            Codec::H264,
            size.0,
            size.1,
            30,
            kbps,
            Effort::Camera,
            hardware,
            Colours::Bt601,
        )
        .unwrap();
        let mut decoder = Decoder::new(Codec::H264).unwrap();
        let (mut spent, mut bytes, mut psnr, mut shown) = (0.0, 0, 0.0, 0);
        let frames = 150;
        let sources: Vec<Vec<u8>> = (0..frames).map(|frame| camera_scene(frame, size)).collect();
        for (frame, source) in sources.iter().enumerate() {
            let (y, chroma) = source.split_at(w * h);
            let (u, v) = chroma.split_at(w * h / 4);
            let planes = [(y, size.0), (u, size.0 / 2), (v, size.0 / 2)];
            let started = std::time::Instant::now();
            let encoded = encoder
                .encode_planes(planes, frame as u64 * 3000, frame == 0)
                .unwrap();
            spent += started.elapsed().as_secs_f64();
            let Some((size_out, _)) = encoded else {
                continue;
            };
            bytes += size_out;
            let Some(picture) = decoder.decode(&encoder.out[..size_out]).unwrap() else {
                continue;
            };
            let shown_picture = picture.i420();
            let stride = shown_picture.strides[0] as usize;
            let mut error = 0.0;
            for row in 0..h {
                for x in 0..w {
                    let diff =
                        f64::from(shown_picture.y[row * stride + x]) - f64::from(y[row * w + x]);
                    error += diff * diff;
                }
            }
            psnr += 10.0 * (255.0 * 255.0 / (error / (w * h) as f64).max(1e-9)).log10();
            shown += 1;
        }
        (
            encoder.engine().to_owned(),
            spent * 1000.0 / f64::from(frames),
            psnr / f64::from(shown.max(1)),
            bytes as f64 * 8.0 / 5.0 / 1000.0,
        )
    }

    /// The numbers in docs/voice.md for the camera's engines: x264 as
    /// [`X264::choose`] picks it on this processor, and the GPU's encoder
    /// with the camera's settings, at 720p30 and 1080p30.
    #[test]
    #[ignore = "a measurement, on the GPU where there is one"]
    fn measure_camera_engines() {
        for size in [(1280, 720), (1920, 1080)] {
            for hardware in [false, true] {
                let (engine, ms, psnr, kbps) = camera_engine(size, hardware);
                eprintln!(
                    "{}x{} at 30: {engine}, {ms:.2} ms a frame ({:.0}% of the time between frames), PSNR {psnr:.2} dB, {kbps:.0} kbit/s",
                    size.0,
                    size.1,
                    ms * 30.0 / 10.0,
                );
            }
        }
    }
}
