//! Decoding on the graphics card, on Windows: Media Foundation's H264 and
//! H265 decoders, and FFmpeg's for AV1 (`gpu_av1.rs`), given a Direct3D 11
//! device, which drive the card's own video decoder. A process's decoders
//! share one device, which goes with the last of them. Here are a watched stream's and a camera's, a picture
//! for each frame; `gpu_file.rs` has a video file's. Whole access units in; each picture
//! is copied back to memory as I420, as the processor's decoders give
//! theirs, a live one nobody sees only once it's asked for. Whatever it can't do is an error, on which the parent module's
//! decoder goes on with the processor's: no video decoder on the card, no
//! H265 extension in Windows, a card that went away, or one too busy to
//! keep up.
//!
//! Media Foundation is loaded when a decoder first opens: Windows N has
//! none, and BACKCORD must start there.

use std::{
    ffi::c_void,
    mem::ManuallyDrop,
    sync::{Arc, Mutex, OnceLock, PoisonError, Weak},
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result, anyhow, bail};
use backcord_discord::rtp::Codec;
use livekit::webrtc::native::yuv_helper;
use windows::{
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::{
                D3D11_CPU_ACCESS_READ,
                D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS,
                D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_MAP_FLAG_DO_NOT_WAIT, D3D11_MAP_READ,
                D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
                D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext,
                ID3D11Multithread, ID3D11Texture2D,
            },
            Dxgi::{
                Common::{DXGI_FORMAT, DXGI_FORMAT_NV12, DXGI_FORMAT_P010, DXGI_SAMPLE_DESC},
                DXGI_ERROR_WAS_STILL_DRAWING, IDXGIAdapter,
            },
        },
        Media::MediaFoundation::{
            CODECAPI_AVDecVideoAcceleration_H264, IMFActivate, IMFDXGIBuffer, IMFDXGIDeviceManager,
            IMFMediaBuffer, IMFMediaType, IMFSample, IMFTransform, MF_E_TRANSFORM_NEED_MORE_INPUT,
            MF_E_TRANSFORM_STREAM_CHANGE, MF_LOW_LATENCY, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE,
            MF_MT_MAJOR_TYPE, MF_MT_MINIMUM_DISPLAY_APERTURE, MF_MT_SUBTYPE,
            MF_MT_VIDEO_NOMINAL_RANGE, MF_MT_YUV_MATRIX, MF_SA_D3D11_AWARE, MF_VERSION,
            MFMediaType_Video, MFNominalRange_0_255, MFSTARTUP_LITE, MFT_CATEGORY_VIDEO_DECODER,
            MFT_ENUM_FLAG_SORTANDFILTER, MFT_ENUM_FLAG_SYNCMFT, MFT_MESSAGE_COMMAND_DRAIN,
            MFT_MESSAGE_COMMAND_FLUSH, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
            MFT_MESSAGE_NOTIFY_END_OF_STREAM, MFT_MESSAGE_NOTIFY_START_OF_STREAM,
            MFT_MESSAGE_SET_D3D_MANAGER, MFT_OUTPUT_DATA_BUFFER,
            MFT_OUTPUT_STREAM_PROVIDES_SAMPLES, MFT_REGISTER_TYPE_INFO, MFVideoFormat_H264,
            MFVideoFormat_HEVC, MFVideoFormat_NV12, MFVideoFormat_P010,
            MFVideoInterlace_MixedInterlaceOrProgressive, MFVideoTransferMatrix_BT601,
            MFVideoTransferMatrix_BT709, MFVideoTransferMatrix_BT2020_10,
            MFVideoTransferMatrix_BT2020_12,
        },
        System::{
            Com::{CoIncrementMTAUsage, CoTaskMemFree},
            LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
        },
    },
    core::{GUID, HRESULT, Interface, PCSTR, s, w},
};

#[cfg(hevcdec)]
use super::gpu_av1::{self, Av1};
use super::{Came, CardPlanes, Hardware, Picture, gpu_scale::Scaler};
use crate::picture::Colours;

/// The largest picture taken, as the processor's decoders have it.
pub(super) const MAX_SIDE: u32 = 8192;
/// A frame's time in Media Foundation's units of 100 ns. Only the order
/// matters: the player paces the pictures by their RTP time.
const FRAME: i64 = 166_667;
/// The most turns a decoder is asked for a picture after each frame.
pub(super) const MOST_TURNS: u32 = 16;
/// The most frames in a row taken without a picture back.
const MOST_HELD: u32 = 8;
/// A picture this many frames behind the one just given is late; more than
/// this many in a row late, or slower than its decoder's limit, and the
/// processor decodes instead.
const LATE: i64 = 3;
const MOST_BEHIND: u32 = 30;
/// While nobody wants the pictures, one is still read this often, which waits
/// for the card: it can't fall behind unnoticed.
const MOST_UNREAD: Duration = Duration::from_secs(2);
/// How long the thread sleeps between two looks at whether a picture is there.
const LOOK: Duration = Duration::from_micros(500);
/// After the card failed or fell behind while decoding, no decoder opens on
/// it for this long, so a camera doesn't go back and forth.
const REST: Duration = Duration::from_secs(60);

type StartFn = unsafe extern "system" fn(u32, u32) -> HRESULT;
type CreateFn = unsafe extern "system" fn(*mut *mut c_void) -> HRESULT;
type BufferFn = unsafe extern "system" fn(u32, *mut *mut c_void) -> HRESULT;
type ManagerFn = unsafe extern "system" fn(*mut u32, *mut *mut c_void) -> HRESULT;
type ListFn = unsafe extern "system" fn(
    GUID,
    u32,
    *const MFT_REGISTER_TYPE_INFO,
    *const MFT_REGISTER_TYPE_INFO,
    *mut *mut *mut c_void,
    *mut u32,
) -> HRESULT;
/// What GetProcAddress gives.
type Found = unsafe extern "system" fn() -> isize;

/// Media Foundation's functions, from mfplat.dll.
struct MediaFoundation {
    create_type: CreateFn,
    create_sample: CreateFn,
    create_buffer: BufferFn,
    create_manager: ManagerFn,
    list: ListFn,
}

/// Media Foundation, loaded and started once for the process.
fn media_foundation() -> Result<&'static MediaFoundation> {
    static LOADED: OnceLock<Result<MediaFoundation, String>> = OnceLock::new();
    LOADED
        .get_or_init(|| load().map_err(|error| format!("{error:#}")))
        .as_ref()
        .map_err(|error| anyhow!("{error}"))
}

fn load() -> Result<MediaFoundation> {
    // SAFETY: a system library, from the system's own folder, that stays
    // loaded for as long as the process runs.
    let library = unsafe { LoadLibraryExW(w!("mfplat.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
        .context("this Windows has no Media Foundation")?;
    let find = |name: PCSTR| -> Result<Found> {
        // SAFETY: the library is loaded, and the name ends in a NUL.
        unsafe { GetProcAddress(library, name) }.context("this Media Foundation is too old")
    };
    // SAFETY: each type is that function's in mfapi.h and mftransform.h.
    let (start, loaded) = unsafe {
        (
            std::mem::transmute::<Found, StartFn>(find(s!("MFStartup"))?),
            MediaFoundation {
                create_type: std::mem::transmute::<Found, CreateFn>(find(s!("MFCreateMediaType"))?),
                create_sample: std::mem::transmute::<Found, CreateFn>(find(s!("MFCreateSample"))?),
                create_buffer: std::mem::transmute::<Found, BufferFn>(find(s!(
                    "MFCreateMemoryBuffer"
                ))?),
                create_manager: std::mem::transmute::<Found, ManagerFn>(find(s!(
                    "MFCreateDXGIDeviceManager"
                ))?),
                list: std::mem::transmute::<Found, ListFn>(find(s!("MFTEnumEx"))?),
            },
        )
    };
    // Decoders are COM objects, used from whichever thread watches: with
    // the process's multithreaded apartment kept, no thread has to join it.
    // SAFETY: nothing to uphold; it's kept until the process ends.
    unsafe { CoIncrementMTAUsage() }.context("could not start COM")?;
    // SAFETY: the version this was built for; it's never shut down.
    unsafe { start(MF_VERSION, MFSTARTUP_LITE) }
        .ok()
        .context("could not start Media Foundation")?;
    Ok(loaded)
}

/// The COM object `make` writes where it's told.
///
/// # Safety
///
/// On success `make` must have written an owned pointer to a `T`.
unsafe fn created<T: Interface>(make: impl FnOnce(*mut *mut c_void) -> HRESULT) -> Result<T> {
    let mut raw = std::ptr::null_mut();
    make(&mut raw).ok()?;
    if raw.is_null() {
        bail!("Media Foundation gave nothing");
    }
    // SAFETY: the caller's promise.
    Ok(unsafe { T::from_raw(raw) })
}

/// The decoders Windows has for `subtype`, best first: its own and those
/// its extensions add, which use the card through Direct3D.
fn decoders(mf: &MediaFoundation, subtype: GUID) -> Result<Vec<IMFActivate>> {
    let wanted = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: subtype,
    };
    let mut list: *mut *mut c_void = std::ptr::null_mut();
    let mut count = 0;
    // SAFETY: the pointers are to locals that outlive the call.
    unsafe {
        (mf.list)(
            MFT_CATEGORY_VIDEO_DECODER,
            (MFT_ENUM_FLAG_SYNCMFT.0 | MFT_ENUM_FLAG_SORTANDFILTER.0) as u32,
            &wanted,
            std::ptr::null(),
            &mut list,
            &mut count,
        )
    }
    .ok()
    .context("could not list Windows' decoders")?;
    if list.is_null() {
        return Ok(Vec::new());
    }
    let mut found = Vec::with_capacity(count as usize);
    for index in 0..count as usize {
        // SAFETY: the list holds `count` pointers.
        let raw = unsafe { *list.add(index) };
        if !raw.is_null() {
            // SAFETY: each is an owned IMFActivate, taken once.
            found.push(unsafe { IMFActivate::from_raw(raw) });
        }
    }
    // SAFETY: the list is ours to free, its objects taken out.
    unsafe { CoTaskMemFree(Some(list.cast_const().cast())) };
    Ok(found)
}

/// When the card last failed.
static FAILED: Mutex<Option<Instant>> = Mutex::new(None);

/// A decoder on the graphics card for `codec`'s frames as they come live,
/// given up on when they keep taking longer than `slow`.
pub(super) fn open(codec: Codec, slow: Duration) -> Result<Box<dyn Hardware>> {
    let failed = *FAILED.lock().unwrap_or_else(PoisonError::into_inner);
    if failed.is_some_and(|at| at.elapsed() < REST) {
        bail!("the graphics card failed a moment ago");
    }
    Ok(Box::new(find(codec, Some(slow), false)?))
}

/// A decoder on the graphics card for a file's `codec`, whose pictures come
/// in the order they show, 10 bits deep when `deep`.
pub(super) fn open_file(codec: Codec, deep: bool) -> Result<GpuDecoder> {
    find(codec, None, deep)
}

fn find(codec: Codec, slow: Option<Duration>, deep: bool) -> Result<GpuDecoder> {
    let (subtype, engine) = match codec {
        Codec::H264 => (MFVideoFormat_H264, "Media Foundation H264"),
        Codec::H265 => (MFVideoFormat_HEVC, "Media Foundation HEVC"),
        #[cfg(hevcdec)]
        Codec::Av1 => {
            let card = Card::shared(media_foundation()?)?;
            let source = Source::Av1(Av1::open(&card.device)?);
            return Ok(GpuDecoder::new(source, card, slow));
        }
        #[cfg(not(hevcdec))]
        Codec::Av1 => bail!("this build of BACKCORD has no AV1 decoder for the graphics card"),
        // libvpx takes little of the processor.
        Codec::Vp8 => bail!("{codec:?} is decoded on the processor"),
    };
    let mf = media_foundation()?;
    let mut failure = anyhow!("Windows has no {codec:?} decoder");
    for activate in decoders(mf, subtype)? {
        let card = Card::shared(mf)?;
        match SystemDecoder::open(
            mf,
            &card,
            &activate,
            (subtype, engine),
            slow.is_some(),
            deep,
        ) {
            Ok(decoder) => return Ok(GpuDecoder::new(Source::System(decoder), card, slow)),
            Err(error) => failure = error,
        }
    }
    Err(failure)
}

/// What a decoder answers when asked for a picture.
pub(super) enum Output {
    /// With how it reads, as the next may come at another size.
    Picture(Taken, Shape),
    /// Nothing yet, but it may have one if asked again.
    Again,
    NeedsFrame,
}

/// A decoder's picture, still on the card.
pub(super) enum Taken {
    /// Media Foundation's, whose sample keeps its texture.
    Sample(IMFSample),
    /// FFmpeg's: a texture, which of its pictures, and the picture's time in
    /// units of 100 ns. The decoder keeps it as it is until its next one.
    #[cfg(hevcdec)]
    Texture(ID3D11Texture2D, u32, i64),
}

impl Taken {
    /// Its time, in units of 100 ns.
    pub(super) fn time(&self) -> Option<i64> {
        match self {
            // SAFETY: a live sample.
            Self::Sample(sample) => unsafe { sample.GetSampleTime() }.ok(),
            #[cfg(hevcdec)]
            Self::Texture(_, _, time) => Some(*time),
        }
    }

    /// The texture it's in, and which of the texture's pictures it is.
    fn texture(&self) -> Result<(ID3D11Texture2D, u32)> {
        let sample = match self {
            Self::Sample(sample) => sample,
            #[cfg(hevcdec)]
            Self::Texture(texture, index, _) => return Ok((texture.clone(), *index)),
        };
        // SAFETY: calls on live objects; GetResource gives an owned pointer
        // to the interface asked for.
        unsafe {
            let buffer: IMFDXGIBuffer = sample
                .GetBufferByIndex(0)?
                .cast()
                .context("Windows decodes this stream on the processor")?;
            let mut raw = std::ptr::null_mut();
            buffer.GetResource(&ID3D11Texture2D::IID, &mut raw)?;
            if raw.is_null() {
                bail!("the picture has no texture");
            }
            Ok((
                ID3D11Texture2D::from_raw(raw),
                buffer.GetSubresourceIndex()?,
            ))
        }
    }
}

/// How a decoder's pictures read.
#[derive(Clone, Copy, Default)]
pub(super) struct Shape {
    /// Their size, without the rows and columns that only fill the codec's
    /// blocks.
    pub(super) size: (u32, u32),
    /// The colours the stream says they have, as [`Picture`]'s.
    pub(super) said: Option<Colours>,
    /// The stream says BT.2020's, which [`Colours`] hasn't.
    pub(super) wide: bool,
    pub(super) full_range: bool,
    /// 10 bits a sample, in P010, rather than NV12's 8.
    pub(super) deep: bool,
}

/// What drives the card's video decoder.
enum Source {
    System(SystemDecoder),
    #[cfg(hevcdec)]
    Av1(Av1),
}

/// One of Windows' own decoders, for H264 or H265.
struct SystemDecoder {
    mf: &'static MediaFoundation,
    engine: &'static str,
    transform: IMFTransform,
    /// Whether the file's pictures are 10 bits deep.
    deep: bool,
    /// The pictures to come.
    shape: Shape,
}

/// A picture copied where the processor can read it, not read yet.
struct Copied {
    texture: ID3D11Texture2D,
    /// The texture's size, and the picture's in it.
    coded: (u32, u32),
    size: (u32, u32),
    shape: Shape,
}

pub(super) struct GpuDecoder {
    source: Source,
    card: Arc<Card>,
    /// The longest a live frame may take, time and again; none for a file.
    slow: Option<Duration>,
    /// The texture the processor reads pictures from, and its size and format.
    staging: Option<(ID3D11Texture2D, (u32, u32, DXGI_FORMAT))>,
    /// The last picture, while it's only there; and when one was last read.
    copied: Option<Copied>,
    read_at: Instant,
    /// What makes pictures smaller on the card, and whether it failed.
    scaler: Option<Scaler>,
    unscaled: bool,
    /// The last picture in 4:2:0, in `planes`, or `deep_planes` for a deep
    /// one; its size, and how it read.
    planes: Vec<u8>,
    deep_planes: Vec<u16>,
    made: (u32, u32),
    made_shape: Shape,
    /// Pictures let go of for the last.
    skipped: u32,
    /// The frames given so far, which number their times.
    given: i64,
    /// The frames in a row that gave no picture, and the pictures in a row
    /// that came late or slowly.
    held: u32,
    behind: u32,
}

impl SystemDecoder {
    /// `live` for a stream's or a camera's frames, not a file's.
    fn open(
        mf: &'static MediaFoundation,
        card: &Card,
        activate: &IMFActivate,
        (subtype, engine): (GUID, &'static str),
        live: bool,
        deep: bool,
    ) -> Result<Self> {
        // SAFETY: calls on live objects; the decoder holds the manager it's
        // lent.
        let transform = unsafe {
            let transform: IMFTransform = activate
                .ActivateObject()
                .context("Windows' decoder didn't open")?;
            let attributes = transform.GetAttributes()?;
            if attributes.GetUINT32(&MF_SA_D3D11_AWARE).unwrap_or(0) == 0 {
                bail!("Windows' decoder doesn't use the graphics card");
            }
            // Live, a picture out for each frame in. One that doesn't know
            // these does without.
            if live {
                attributes.SetUINT32(&MF_LOW_LATENCY, 1).ok();
            }
            attributes
                .SetUINT32(&CODECAPI_AVDecVideoAcceleration_H264, 1)
                .ok();
            transform
                .ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, card.manager.as_raw() as usize)
                .context("Windows' decoder didn't take the graphics card")?;
            let input: IMFMediaType = created(|out| (mf.create_type)(out))?;
            input.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            input.SetGUID(&MF_MT_SUBTYPE, &subtype)?;
            // A size to start from; the stream's own parameters replace it.
            input.SetUINT64(&MF_MT_FRAME_SIZE, (1920 << 32) | 1080)?;
            input.SetUINT32(
                &MF_MT_INTERLACE_MODE,
                MFVideoInterlace_MixedInterlaceOrProgressive.0 as u32,
            )?;
            transform
                .SetInputType(0, &input, 0)
                .context("Windows' decoder doesn't take the stream")?;
            transform
        };
        let mut decoder = Self {
            mf,
            engine,
            transform,
            deep,
            shape: Shape::default(),
        };
        decoder.choose_output()?;
        // SAFETY: a live decoder with both its types set.
        unsafe {
            decoder
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            decoder
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
        }
        Ok(decoder)
    }

    /// Asks for NV12 pictures, or for a deep file P010 ones where they're to be
    /// had, in textures of the card's: at first, and each time the stream's
    /// size changes.
    fn choose_output(&mut self) -> Result<()> {
        let formats = [(MFVideoFormat_P010, true), (MFVideoFormat_NV12, false)];
        let wanted = if self.deep {
            &formats[..]
        } else {
            &formats[1..]
        };
        let shape = wanted
            .iter()
            .find_map(|(format, deep)| self.output_in(*format, *deep).transpose())
            .context("Windows' decoder gives no NV12 pictures")??;
        self.shape = shape;
        // SAFETY: a call on a live decoder with both its types set.
        let info = unsafe { self.transform.GetOutputStreamInfo(0) }?;
        if info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32 == 0 {
            bail!("the graphics card doesn't decode this stream");
        }
        Ok(())
    }

    /// Asks for pictures in `format`, and gives how they'll read; none when
    /// the decoder doesn't offer it, or doesn't take it after all.
    fn output_in(&self, format: GUID, deep: bool) -> Result<Option<Shape>> {
        for index in 0.. {
            // SAFETY: calls on live objects.
            unsafe {
                let Ok(kind) = self.transform.GetOutputAvailableType(0, index) else {
                    return Ok(None);
                };
                if kind.GetGUID(&MF_MT_SUBTYPE).ok() != Some(format)
                    || self.transform.SetOutputType(0, &kind, 0).is_err()
                {
                    continue;
                }
                let mut area = [0u8; 16];
                let said = kind
                    .GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, &mut area, None)
                    .is_ok();
                let size = visible(kind.GetUINT64(&MF_MT_FRAME_SIZE)?, said.then_some(area))
                    .context("the stream's pictures have a size or crop BACKCORD doesn't show")?;
                let matrix = kind.GetUINT32(&MF_MT_YUV_MATRIX).ok();
                let is = |one: i32| matrix == Some(one as u32);
                return Ok(Some(Shape {
                    size,
                    said: if is(MFVideoTransferMatrix_BT709.0) {
                        Some(Colours::Bt709)
                    } else if is(MFVideoTransferMatrix_BT601.0) {
                        Some(Colours::Bt601)
                    } else {
                        None
                    },
                    wide: is(MFVideoTransferMatrix_BT2020_10.0)
                        || is(MFVideoTransferMatrix_BT2020_12.0),
                    full_range: kind.GetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE).ok()
                        == Some(MFNominalRange_0_255.0 as u32),
                    deep,
                }));
            }
        }
        Ok(None)
    }

    fn give(&mut self, frame: &[u8], time: i64) -> Result<()> {
        let sample = self.sample(frame, time)?;
        // SAFETY: a live decoder, and a sample made for it.
        unsafe { self.transform.ProcessInput(0, &sample, 0) }
            .context("the graphics card's decoder didn't take a frame")
    }

    fn end(&mut self) -> Result<()> {
        // SAFETY: a live decoder.
        unsafe {
            self.transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0)?;
            self.transform
                .ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0)?;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<()> {
        // SAFETY: a live decoder.
        unsafe {
            self.transform
                .ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0)?;
            self.transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
        }
        Ok(())
    }

    /// `frame` as Media Foundation takes it.
    fn sample(&self, frame: &[u8], time: i64) -> Result<IMFSample> {
        let size = u32::try_from(frame.len()).context("a frame too large")?;
        // SAFETY: the buffer holds `size` bytes, locked while they're
        // written, and the objects are live.
        unsafe {
            let buffer: IMFMediaBuffer = created(|out| (self.mf.create_buffer)(size, out))?;
            let mut into = std::ptr::null_mut();
            buffer.Lock(&mut into, None, None)?;
            std::ptr::copy_nonoverlapping(frame.as_ptr(), into, frame.len());
            buffer.Unlock()?;
            buffer.SetCurrentLength(size)?;
            let sample: IMFSample = created(|out| (self.mf.create_sample)(out))?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(time)?;
            sample.SetSampleDuration(FRAME)?;
            Ok(sample)
        }
    }

    fn output(&mut self) -> Result<Output> {
        let mut outputs = [MFT_OUTPUT_DATA_BUFFER::default()];
        let mut status = 0;
        // SAFETY: one output for the decoder's one stream, whose samples it
        // provides itself.
        let done = unsafe { self.transform.ProcessOutput(0, &mut outputs, &mut status) };
        let [output] = outputs;
        let sample = ManuallyDrop::into_inner(output.pSample);
        drop(ManuallyDrop::into_inner(output.pEvents));
        match done {
            Ok(()) => Ok(sample.map_or(Output::Again, |sample| {
                Output::Picture(Taken::Sample(sample), self.shape)
            })),
            Err(error) if error.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => Ok(Output::NeedsFrame),
            Err(error) if error.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                self.choose_output()?;
                Ok(Output::Again)
            }
            Err(error) => Err(error).context("the graphics card's decoder failed"),
        }
    }
}

impl GpuDecoder {
    fn new(source: Source, card: Arc<Card>, slow: Option<Duration>) -> Self {
        Self {
            source,
            card,
            slow,
            staging: None,
            copied: None,
            read_at: Instant::now(),
            scaler: None,
            unscaled: false,
            planes: Vec::new(),
            deep_planes: Vec::new(),
            made: (0, 0),
            made_shape: Shape::default(),
            skipped: 0,
            given: 0,
            held: 0,
            behind: 0,
        }
    }

    /// Gives the decoder `frame`, in Annex B or as AV1's OBUs, showing at
    /// `time`, in units of 100 ns.
    pub(super) fn give(&mut self, frame: &[u8], time: i64) -> Result<()> {
        match &mut self.source {
            Source::System(decoder) => decoder.give(frame, time),
            #[cfg(hevcdec)]
            Source::Av1(decoder) => decoder.give(frame, time),
        }
    }

    pub(super) fn output(&mut self) -> Result<Output> {
        match &mut self.source {
            Source::System(decoder) => decoder.output(),
            #[cfg(hevcdec)]
            Source::Av1(decoder) => decoder.output(),
        }
    }

    /// No more frames come: the decoder gives the pictures it held back.
    pub(super) fn end(&mut self) -> Result<()> {
        match &mut self.source {
            Source::System(decoder) => decoder.end(),
            #[cfg(hevcdec)]
            Source::Av1(decoder) => decoder.end(),
        }
    }

    /// Forgets the frames given, before others from elsewhere in the file.
    pub(super) fn flush(&mut self) -> Result<()> {
        match &mut self.source {
            Source::System(decoder) => decoder.flush(),
            #[cfg(hevcdec)]
            Source::Av1(decoder) => {
                decoder.flush();
                Ok(())
            }
        }
    }

    /// The texture the processor reads pictures as large as `from` through,
    /// made once a size.
    fn staging(&mut self, from: &D3D11_TEXTURE2D_DESC) -> Result<ID3D11Texture2D> {
        let kind = (from.Width, from.Height, from.Format);
        if let Some((texture, made)) = &self.staging
            && *made == kind
        {
            return Ok(texture.clone());
        }
        let wanted = D3D11_TEXTURE2D_DESC {
            Width: from.Width,
            Height: from.Height,
            MipLevels: 1,
            ArraySize: 1,
            Format: from.Format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut texture: Option<ID3D11Texture2D> = None;
        // SAFETY: the description and the place for the texture are locals.
        unsafe {
            self.card
                .device
                .CreateTexture2D(&wanted, None, Some(&mut texture))
        }
        .context("no memory for the stream's pictures")?;
        let texture = texture.context("no texture for the stream's pictures")?;
        self.staging = Some((texture.clone(), kind));
        Ok(texture)
    }

    /// The picture at `index` of `texture` made `to` large on the card. None
    /// when the card can't: then, and from there on, pictures come whole.
    fn smaller(
        &mut self,
        texture: &ID3D11Texture2D,
        index: u32,
        shape: &Shape,
        to: (u32, u32),
    ) -> Option<ID3D11Texture2D> {
        if self.unscaled {
            return None;
        }
        let wanted = (shape.size, to, shape.deep, shape.full_range);
        if self
            .scaler
            .as_ref()
            .is_none_or(|scaler| scaler.made_for != wanted)
        {
            self.scaler = None;
            self.scaler = Scaler::new(&self.card.device, &self.card.context, wanted)
                .inspect_err(whole)
                .ok();
        }
        let made = self
            .scaler
            .as_ref()
            .and_then(|scaler| scaler.scale(texture, index).inspect_err(whole).ok());
        self.unscaled = made.is_none();
        made
    }

    /// Copies the picture `taken` from the card into the decoder's planes;
    /// smaller when it's much larger than `shown`, the size it's drawn at.
    pub(super) fn read_back(
        &mut self,
        taken: &Taken,
        shape: Shape,
        shown: Option<(u32, u32)>,
    ) -> Result<()> {
        self.copy(taken, shape, shown)?;
        self.read_copied()
    }

    /// Has the card copy the picture `taken` where [`Self::read_copied`] finds
    /// it, without waiting for it: the decoder may reuse its own at once.
    fn copy(&mut self, taken: &Taken, shape: Shape, shown: Option<(u32, u32)>) -> Result<()> {
        self.copied = None;
        let (texture, index) = taken.texture()?;
        let reduced = shown
            .and_then(|shown| reduced(shape.size, shown))
            .and_then(|to| Some((self.smaller(&texture, index, &shape, to)?, 0, to)));
        let (texture, index, (width, height)) = reduced.unwrap_or((texture, index, shape.size));
        let mut layout = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: a call on a live texture.
        unsafe { texture.GetDesc(&mut layout) };
        let format = if shape.deep {
            DXGI_FORMAT_P010
        } else {
            DXGI_FORMAT_NV12
        };
        if layout.Format != format
            || !layout.Height.is_multiple_of(2)
            || width > layout.Width
            || height > layout.Height
        {
            bail!("the graphics card gave a picture of another kind");
        }
        let staging = self.staging(&layout)?;
        // SAFETY: both textures are the device's, of one format and size.
        unsafe {
            self.card
                .context
                .CopySubresourceRegion(&staging, 0, 0, 0, 0, &texture, index, None);
        }
        self.copied = Some(Copied {
            texture: staging,
            coded: (layout.Width, layout.Height),
            size: (width, height),
            shape,
        });
        Ok(())
    }

    /// Reads the picture copied last into the decoder's planes, unless it was
    /// already, waiting until it's decoded and copied.
    fn read_copied(&mut self) -> Result<()> {
        let Some(copied) = self.copied.take() else {
            return Ok(());
        };
        let (staging, shape) = (copied.texture, copied.shape);
        let (width, height) = copied.size;
        let bytes = if shape.deep { 2 } else { 1 };
        self.read_at = Instant::now();
        let mapped = self
            .card
            .map(&staging)
            .context("could not read a picture from the graphics card")?;
        let whole = !mapped.pData.is_null() && mapped.RowPitch >= copied.coded.0 * bytes;
        if whole {
            let luma = mapped.RowPitch as usize * copied.coded.1 as usize;
            // SAFETY: a mapped NV12 or P010 texture holds its rows of luma,
            // then half as many of U and V side by side, all a pitch apart.
            let data = unsafe {
                std::slice::from_raw_parts(mapped.pData.cast_const().cast::<u8>(), luma / 2 * 3)
            };
            if shape.deep {
                read_deep(
                    data,
                    mapped.RowPitch as usize,
                    luma,
                    (width, height),
                    &mut self.deep_planes,
                );
            } else {
                let chroma_width = width.div_ceil(2);
                let y_size = (width * height) as usize;
                let chroma_size = (chroma_width * height.div_ceil(2)) as usize;
                self.planes.resize(y_size + 2 * chroma_size, 0);
                let (y, chroma) = self.planes.split_at_mut(y_size);
                let (u, v) = chroma.split_at_mut(chroma_size);
                yuv_helper::nv12_to_i420(
                    &data[..luma],
                    mapped.RowPitch,
                    &data[luma..],
                    mapped.RowPitch,
                    y,
                    width,
                    u,
                    chroma_width,
                    v,
                    chroma_width,
                    width as i32,
                    height as i32,
                );
            }
            self.made = (width, height);
            self.made_shape = shape;
        }
        // SAFETY: mapped above, and its bytes are no longer read.
        unsafe { self.card.context.Unmap(&staging, 0) };
        if !whole {
            bail!("the graphics card gave an empty picture");
        }
        Ok(())
    }

    /// Swaps the planes of the picture read back last for `bytes`; whether it
    /// did, as it doesn't for a deep one's.
    pub(super) fn swap_planes(&mut self, bytes: &mut Vec<u8>) -> bool {
        let swaps = !self.made_shape.deep;
        if swaps {
            std::mem::swap(&mut self.planes, bytes);
        }
        swaps
    }

    /// The picture read back last, for native/video.c; `pts` is its time.
    pub(super) fn card_planes(&self, pts: i64) -> CardPlanes {
        let (width, height) = self.made;
        let shape = &self.made_shape;
        let chroma_width = width.div_ceil(2);
        let y_size = (width * height) as usize;
        let chroma_size = (chroma_width * height.div_ceil(2)) as usize;
        let starts = [0, y_size, y_size + chroma_size];
        let (data, bytes) = if shape.deep {
            let from = |at: usize| self.deep_planes[at..].as_ptr().cast::<u8>();
            (starts.map(from), 2)
        } else {
            (starts.map(|at| self.planes[at..].as_ptr()), 1)
        };
        CardPlanes {
            width: width as i32,
            height: height as i32,
            whole_height: shape.size.1 as i32,
            depth: if shape.deep { 10 } else { 8 },
            data,
            stride: [width, chroma_width, chroma_width].map(|side| (side * bytes) as i32),
            matrix: match shape.said {
                _ if shape.wide => 2,
                Some(Colours::Bt709) => 1,
                Some(Colours::Bt601) => 0,
                None => -1,
            },
            full_range: i32::from(shape.full_range),
            pts,
        }
    }
}

// SAFETY: Windows' decoders, FFmpeg's and the device take calls from any
// thread, and one thread uses a decoder at a time.
unsafe impl Send for GpuDecoder {}

/// Says that pictures come from the card at their own size.
fn whole(error: &anyhow::Error) {
    tracing::info!(
        error = format!("{error:#}"),
        "the graphics card doesn't make videos' pictures smaller"
    );
}

/// The size a picture of `size` leaves the card at when it's drawn at `shown`:
/// a half or a quarter, the smallest that isn't under it. None to leave whole.
fn reduced(size: (u32, u32), shown: (u32, u32)) -> Option<(u32, u32)> {
    if shown.0 == 0 || shown.1 == 0 {
        return None;
    }
    [4, 2]
        .into_iter()
        // NV12's sides are even.
        .map(|by| ((size.0 / by) & !1, (size.1 / by) & !1))
        .find(|&(width, height)| width >= shown.0 && height >= shown.1)
}

/// Reads P010, `luma` bytes of brightness then U and V side by side, rows
/// `pitch` apart, each sample in the high 10 bits of two bytes, as three planes
/// of 10-bit numbers in `planes`.
fn read_deep(
    data: &[u8],
    pitch: usize,
    luma: usize,
    (width, height): (u32, u32),
    planes: &mut Vec<u16>,
) {
    let (width, height) = (width as usize, height as usize);
    let (chroma_width, chroma_height) = (width.div_ceil(2), height.div_ceil(2));
    let sample = |bytes: &[u8]| u16::from_le_bytes([bytes[0], bytes[1]]) >> 6;
    planes.resize(width * height + 2 * chroma_width * chroma_height, 0);
    let (y, chroma) = planes.split_at_mut(width * height);
    let (u, v) = chroma.split_at_mut(chroma_width * chroma_height);
    for (row, from) in y.chunks_exact_mut(width).zip(data.chunks_exact(pitch)) {
        for (to, bytes) in row.iter_mut().zip(from.chunks_exact(2)) {
            *to = sample(bytes);
        }
    }
    let rows = u
        .chunks_exact_mut(chroma_width)
        .zip(v.chunks_exact_mut(chroma_width))
        .zip(data[luma..].chunks_exact(pitch));
    for ((u, v), from) in rows {
        for ((u, v), pair) in u.iter_mut().zip(v).zip(from.chunks_exact(4)) {
            (*u, *v) = (sample(pair), sample(&pair[2..]));
        }
    }
}

/// The graphics card, as every decoder in this process uses it: a Direct3D
/// device that decodes video, what copies its pictures, and the manager
/// that lends it to Media Foundation. Each holds memory of its own in the
/// driver, so there's one, for as long as something decodes.
struct Card {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    manager: IMFDXGIDeviceManager,
}

// SAFETY: the device's multithread protection is on, under which any thread
// may call it and its context, and the manager takes calls from any thread.
unsafe impl Send for Card {}
// SAFETY: as above.
unsafe impl Sync for Card {}

static CARD: Mutex<Weak<Card>> = Mutex::new(Weak::new());

impl Card {
    /// The one in use, or a new one when nothing decodes or it went away.
    fn shared(mf: &MediaFoundation) -> Result<Arc<Self>> {
        let mut shared = CARD.lock().unwrap_or_else(PoisonError::into_inner);
        // SAFETY: a call on a live device.
        let works = |card: &Arc<Self>| unsafe { card.device.GetDeviceRemovedReason() }.is_ok();
        if let Some(card) = shared.upgrade().filter(works) {
            return Ok(card);
        }
        let card = Arc::new(open_card(mf)?);
        *shared = Arc::downgrade(&card);
        Ok(card)
    }

    /// Maps `staging` to be read, once the card is done with it. Asked to wait,
    /// the driver spins on a core until then, about 2 ms a picture, and holds
    /// the device from the other decoders: here the thread sleeps between looks.
    fn map(&self, staging: &ID3D11Texture2D) -> windows::core::Result<D3D11_MAPPED_SUBRESOURCE> {
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // A look doesn't send the card what waits to be sent, as waiting does.
        // SAFETY: a call on a live context.
        unsafe { self.context.Flush() };
        loop {
            // SAFETY: a live texture the processor may read, mapped once: a
            // look that fails maps nothing.
            let looked = unsafe {
                self.context.Map(
                    staging,
                    0,
                    D3D11_MAP_READ,
                    D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32,
                    Some(&mut mapped),
                )
            };
            match looked {
                // A card that hangs is taken away by Windows, another error.
                Err(error) if error.code() == DXGI_ERROR_WAS_STILL_DRAWING => {
                    std::thread::sleep(LOOK);
                }
                looked => return looked.map(|()| mapped),
            }
        }
    }
}

/// Whether anything holds the card.
#[cfg(test)]
pub(super) fn in_use() -> bool {
    let shared = CARD.lock().unwrap_or_else(PoisonError::into_inner);
    shared.strong_count() > 0
}

fn open_card(mf: &MediaFoundation) -> Result<Card> {
    let mut device: Option<ID3D11Device> = None;
    let mut context: Option<ID3D11DeviceContext> = None;
    // SAFETY: the places for the device and its context are locals.
    unsafe {
        D3D11CreateDevice(
            None::<&IDXGIAdapter>,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            // The driver's own thread would spin for as long as the decoders
            // draw, and what they ask of it is little.
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT
                | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )
    }
    .context("the graphics card has no video decoder")?;
    let (Some(device), Some(context)) = (device, context) else {
        bail!("Direct3D gave no device");
    };
    // The decoder uses the device from threads of its own.
    let threads: ID3D11Multithread = device
        .cast()
        .or_else(|_| context.cast())
        .context("Direct3D can't be shared among threads")?;
    let mut token = 0;
    // SAFETY: calls on live objects; the token is the manager's own.
    let manager = unsafe {
        let _ = threads.SetMultithreadProtected(true);
        let manager: IMFDXGIDeviceManager = created(|out| (mf.create_manager)(&mut token, out))?;
        manager.ResetDevice(&device, token)?;
        manager
    };
    Ok(Card {
        device,
        context,
        manager,
    })
}

/// The size a stream's pictures show at: `coded`, Media Foundation's width
/// and height in one number, or the part of it `area`, an MFVideoArea, says
/// is meant to show. None for a size BACKCORD doesn't take, and for a part
/// that doesn't start at the top left, which no streamer sends.
fn visible(coded: u64, area: Option<[u8; 16]>) -> Option<(u32, u32)> {
    let (coded_width, coded_height) = ((coded >> 32) as u32, coded as u32);
    let (width, height) = match area {
        Some(area) => {
            // Each offset is a fraction, then a whole number of pixels.
            if area[..8].iter().any(|byte| *byte != 0) {
                return None;
            }
            let side = |at: usize| {
                u32::from_le_bytes([area[at], area[at + 1], area[at + 2], area[at + 3]])
            };
            (side(8), side(12))
        }
        None => (coded_width, coded_height),
    };
    let fits = |side: u32, coded: u32| (1..=coded.min(MAX_SIDE)).contains(&side);
    (fits(width, coded_width) && fits(height, coded_height)).then_some((width, height))
}

impl GpuDecoder {
    /// Decodes a live frame: whether there's a picture for it. One not
    /// `wanted` stays on the card's side until it's read.
    fn decode_live(&mut self, frame: &[u8], wanted: bool) -> Result<bool> {
        let started = Instant::now();
        let given = self.given;
        self.give(frame, given * FRAME)?;
        self.given += 1;
        // Usually one picture; of more, only the newest is worth copying.
        let mut newest = None;
        self.skipped = 0;
        for _ in 0..MOST_TURNS {
            match self.output()? {
                Output::Picture(picture, shape) => {
                    self.skipped += u32::from(newest.is_some());
                    newest = Some((picture, shape));
                }
                Output::Again => {}
                Output::NeedsFrame => break,
            }
        }
        let Some((picture, shape)) = newest else {
            self.held += 1;
            if self.held > MOST_HELD {
                bail!("the graphics card's decoder gives no pictures");
            }
            return Ok(false);
        };
        self.held = 0;
        // Whole: what a stream is shown and clipped at follows its size.
        self.copy(&picture, shape, None)?;
        let read = wanted || self.read_at.elapsed() >= MOST_UNREAD;
        if read {
            self.read_copied()?;
        } else {
            // Nothing waits for the card, so nothing else would send it this
            // before the next frame, or ever, if the stream stands still.
            // SAFETY: a call on a live context.
            unsafe { self.card.context.Flush() };
        }
        let shown = picture.time().map_or(given, |time| time / FRAME);
        // One not read says nothing of how fast the card is.
        let slow = read && self.slow.is_some_and(|slow| started.elapsed() >= slow);
        if given - shown >= LATE || slow {
            self.behind += 1;
            if self.behind > MOST_BEHIND {
                bail!("the graphics card is too busy to decode in time");
            }
        } else if read {
            self.behind = 0;
        }
        Ok(true)
    }
}

/// The card failed: no decoder opens on it for a while.
fn rest() {
    *FAILED.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
}

impl Hardware for GpuDecoder {
    fn engine(&self) -> &'static str {
        match &self.source {
            Source::System(decoder) => decoder.engine,
            #[cfg(hevcdec)]
            Source::Av1(_) => gpu_av1::ENGINE,
        }
    }

    fn decode(&mut self, frame: &[u8], wanted: bool) -> Result<bool> {
        self.decode_live(frame, wanted).inspect_err(|_| rest())
    }

    fn came(&self) -> Came {
        let (size, shape) = match &self.copied {
            Some(copied) => (copied.size, &copied.shape),
            None => (self.made, &self.made_shape),
        };
        Came {
            width: size.0,
            height: size.1,
            said: shape.said,
            full_range: shape.full_range,
            skipped: self.skipped,
        }
    }

    fn read(&mut self) -> Result<()> {
        self.read_copied().inspect_err(|_| rest())
    }

    fn picture(&self) -> Picture<'_> {
        let (width, height) = self.made;
        let chroma_width = width.div_ceil(2);
        let (y, chroma) = self.planes.split_at((width * height) as usize);
        let (u, v) = chroma.split_at((chroma_width * height.div_ceil(2)) as usize);
        Picture {
            width,
            height,
            y,
            u,
            v,
            strides: [width, chroma_width, chroma_width],
            said: self.made_shape.said,
            full_range: self.made_shape.full_range,
            skipped: self.skipped,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_leaves_the_card_no_smaller_than_its_drawn() {
        let film = (3840, 2160);
        assert_eq!(reduced(film, (640, 360)), Some((960, 540)));
        assert_eq!(reduced(film, (960, 540)), Some((960, 540)));
        assert_eq!(reduced(film, (1280, 720)), Some((1920, 1080)));
        assert_eq!(reduced(film, (2560, 1440)), None);
        assert_eq!(reduced(film, (3840, 2160)), None);
        assert_eq!(reduced(film, (0, 0)), None, "not said yet");
        assert_eq!(reduced((1080, 1920), (202, 360)), Some((270, 480)));
    }

    #[test]
    fn deep_pictures_come_apart() {
        // Two rows of two, then a U and a V, each in a row of 6 bytes.
        let row = |samples: [u16; 2]| {
            let mut row = vec![0u8; 6];
            for (to, sample) in row.chunks_exact_mut(2).zip(samples) {
                to.copy_from_slice(&(sample << 6).to_le_bytes());
            }
            row
        };
        let data = [row([1, 1023]), row([64, 940]), row([512, 300])].concat();
        let mut planes = Vec::new();
        read_deep(&data, 6, 12, (2, 2), &mut planes);
        assert_eq!(planes, [1, 1023, 64, 940, 512, 300]);
    }

    #[test]
    fn a_picture_shows_without_its_padding() {
        let coded = (1920 << 32) | 1088;
        let mut area = [0u8; 16];
        area[8..12].copy_from_slice(&1920u32.to_le_bytes());
        area[12..].copy_from_slice(&1080u32.to_le_bytes());
        assert_eq!(visible(coded, Some(area)), Some((1920, 1080)));
        assert_eq!(visible(coded, None), Some((1920, 1088)));
        // A crop from the left, one larger than the picture, and no picture.
        let mut left = area;
        left[2] = 8;
        assert_eq!(visible(coded, Some(left)), None);
        area[8..12].copy_from_slice(&4000u32.to_le_bytes());
        assert_eq!(visible(coded, Some(area)), None);
        assert_eq!(visible(0, None), None);
        assert_eq!(visible((9000 << 32) | 1080, None), None);
    }
}
