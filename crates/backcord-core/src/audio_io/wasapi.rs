//! Sound through WASAPI in shared mode. The audio engine converts between a
//! stream's format and the device's, and signals an event as it plays or
//! records; reading and writing wait for it on the caller's thread, and copy
//! straight between the caller's samples and the engine's buffer.
//!
//! Microphones open in raw mode unless [`super::set_windows_effects`] says
//! otherwise: Windows then skips the effects it, or a driver, would run on
//! them ("device default effects", "audio enhancements"), whose noise
//! suppression muffles a voice that BACKCORD's own suppressor works on again.
//! A device without raw mode opens with its effects.
//!
//! WebRTC's Windows device module names each device by its endpoint id, as
//! `IMMDevice::GetId` gives it, so a device id opens the endpoint directly.

use std::{
    cell::RefCell,
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result, anyhow, ensure};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, PROPERTYKEY, WAIT_OBJECT_0},
        Media::{
            Audio::{
                AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY, AUDCLNT_BUFFERFLAGS_SILENT,
                AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
                AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                AUDCLNT_STREAMOPTIONS_RAW, AudioCategory_Other, AudioClientProperties,
                DEVICE_STATE, DEVICE_STATE_ACTIVE, EDataFlow, ERole,
                Endpoints::IAudioEndpointVolume, IAudioCaptureClient, IAudioClient, IAudioClient2,
                IAudioRenderClient, IMMDevice, IMMDeviceEnumerator, IMMNotificationClient,
                IMMNotificationClient_Impl, MMDeviceEnumerator, WAVEFORMATEX, WAVEFORMATEXTENSIBLE,
                WAVEFORMATEXTENSIBLE_0, eCapture, eConsole, eRender,
            },
            KernelStreaming::{
                KSDATAFORMAT_SUBTYPE_PCM, SPEAKER_FRONT_CENTER, SPEAKER_FRONT_LEFT,
                SPEAKER_FRONT_RIGHT, WAVE_FORMAT_EXTENSIBLE,
            },
            Multimedia::KSDATAFORMAT_SUBTYPE_IEEE_FLOAT,
        },
        System::{
            Com::{
                CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
                STGM_READ,
                StructuredStorage::{PropVariantClear, PropVariantToBSTR},
            },
            Threading::{
                AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW, CreateEventW,
                WaitForSingleObject,
            },
        },
    },
    core::{HSTRING, PCWSTR, implement, w},
};

use super::Format;
use crate::voice::NAMED;

/// A thread's place in an MMCSS task, given back as it ends.
struct Mmcss(HANDLE);

impl Drop for Mmcss {
    fn drop(&mut self) {
        // SAFETY: the handle AvSetMmThreadCharacteristicsW gave this thread.
        let _ = unsafe { AvRevertMmThreadCharacteristics(self.0) };
    }
}

thread_local! {
    static MMCSS: RefCell<Option<Mmcss>> = const { RefCell::new(None) };
}

/// Threads that play join "Pro Audio", MMCSS's highest category, as
/// Discord's and browsers' do; a microphone's joins "Audio", the category
/// below, which is still above every ordinary thread. Says how it raised
/// the calling thread, or why it couldn't.
#[cfg_attr(not(feature = "discord"), allow(dead_code))]
pub fn raise_priority(priority: super::Priority) -> Result<&'static str, String> {
    let (name, how) = match priority {
        super::Priority::Playback => (w!("Pro Audio"), "MMCSS Pro Audio"),
        super::Priority::Capture => (w!("Audio"), "MMCSS Audio"),
    };
    MMCSS.with_borrow_mut(|held| {
        if held.is_none() {
            let mut task = 0;
            // SAFETY: registers the calling thread; the name is a constant.
            let handle = unsafe { AvSetMmThreadCharacteristicsW(name, &mut task) }
                .map_err(|error| error.to_string())?;
            *held = Some(Mmcss(handle));
        }
        Ok(how)
    })
}

/// Opts this process out of power throttling, or gives that back to the
/// system. Windows 11 may run a process that isn't in front, minimized or
/// hidden above all, at EcoQoS, on efficient cores at a low clock, and
/// ignores its timer resolution, unless it opts out
/// (`PROCESS_POWER_THROTTLING_EXECUTION_SPEED` and
/// `PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION`, both cleared).
/// Windows before 10's 1709 update doesn't know the setting.
#[cfg(feature = "discord")]
pub fn full_speed(on: bool) {
    use windows::Win32::System::Threading::{
        GetCurrentProcess, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
        PROCESS_POWER_THROTTLING_STATE, ProcessPowerThrottling, SetProcessInformation,
    };
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        // Off, the masks name what the process controls with every state
        // bit clear, which runs it at full speed; nothing named hands both
        // back to the system.
        ControlMask: if on {
            PROCESS_POWER_THROTTLING_EXECUTION_SPEED
                | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION
        } else {
            0
        },
        StateMask: 0,
    };
    // SAFETY: the current process's pseudo handle, and a state of the size
    // given, which outlives the call.
    let set = unsafe {
        SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            std::ptr::from_ref(&state).cast(),
            size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        )
    };
    if let Err(error) = set {
        tracing::debug!(%error, "Windows keeps its power throttling for BACKCORD");
    }
}

/// Asks for a 1 ms timer, with which a call's 20 ms ticks come on time
/// rather than on the default 15.6 ms clock, or gives it back.
#[cfg(feature = "discord")]
pub fn fine_timer(on: bool) {
    use windows::Win32::Media::{timeBeginPeriod, timeEndPeriod};
    // SAFETY: plain calls, each timeBeginPeriod balanced by a timeEndPeriod.
    unsafe {
        if on {
            timeBeginPeriod(1);
        } else {
            timeEndPeriod(1);
        }
    }
}

/// What a stream without a queue of its own keeps queued.
const DEFAULT_QUEUE: Duration = Duration::from_millis(200);
/// The least a microphone's buffer holds, so a reader that's a little late
/// loses nothing.
const RECORDING: Duration = Duration::from_millis(200);
/// The engine signals every few milliseconds while a stream runs; this long
/// without a signal means the device went away.
const SILENCE_MS: u32 = 2000;

/// Each thread that opens or uses a stream joins COM's multithreaded
/// apartment, in which the engine's objects work from any of its threads.
struct Apartment(bool);

impl Apartment {
    fn join() -> Self {
        // SAFETY: balanced by CoUninitialize when the thread ends; a thread
        // already in a single-threaded apartment stays there.
        Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: this thread's CoInitializeEx succeeded.
            unsafe { CoUninitialize() };
        }
    }
}

thread_local! {
    static APARTMENT: Apartment = Apartment::join();
}

fn com() {
    APARTMENT.with(|_| {});
}

/// The endpoint behind a device id, or the default one for `None`.
fn device(id: Option<&str>, flow: EDataFlow) -> Result<IMMDevice> {
    com();
    // SAFETY: plain COM calls on this thread's apartment.
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .context("no audio device service")?;
        // Ids made from a name come from PulseAudio, not from here.
        match id.filter(|id| !id.starts_with(NAMED)) {
            None => enumerator
                .GetDefaultAudioEndpoint(flow, eConsole)
                .context("no default device"),
            Some(id) => {
                let device = enumerator
                    .GetDevice(&HSTRING::from(id))
                    .context("device not found")?;
                ensure!(
                    device.GetState()? == DEVICE_STATE_ACTIVE,
                    "device not connected"
                );
                Ok(device)
            }
        }
    }
}

/// The endpoint a stream for `id` would open now, by its id: the device's
/// own while it's connected, and otherwise the default's, which Windows
/// changes as devices come and go while streams stay where they opened.
/// Empty if there's none.
#[cfg(feature = "discord")]
pub fn endpoint(id: Option<&str>, output: bool) -> String {
    let flow = if output { eRender } else { eCapture };
    let Ok(device) = device(id, flow).or_else(|_| device(None, flow)) else {
        return String::new();
    };
    endpoint_id(&device).unwrap_or_default()
}

fn wave_format(format: Format) -> WAVEFORMATEXTENSIBLE {
    let bits = if format.float { 32 } else { 16 };
    let block = format.frame_bytes() as u16;
    WAVEFORMATEXTENSIBLE {
        Format: WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_EXTENSIBLE as u16,
            nChannels: format.channels,
            nSamplesPerSec: format.rate,
            nAvgBytesPerSec: format.rate * u32::from(block),
            nBlockAlign: block,
            wBitsPerSample: bits,
            cbSize: (size_of::<WAVEFORMATEXTENSIBLE>() - size_of::<WAVEFORMATEX>()) as u16,
        },
        Samples: WAVEFORMATEXTENSIBLE_0 {
            wValidBitsPerSample: bits,
        },
        dwChannelMask: if format.channels == 1 {
            SPEAKER_FRONT_CENTER
        } else {
            SPEAKER_FRONT_LEFT | SPEAKER_FRONT_RIGHT
        },
        SubFormat: if format.float {
            KSDATAFORMAT_SUBTYPE_IEEE_FLOAT
        } else {
            KSDATAFORMAT_SUBTYPE_PCM
        },
    }
}

/// In WASAPI's 100 ns units.
fn hundred_nanoseconds(duration: Duration) -> i64 {
    (duration.as_nanos() / 100) as i64
}

/// An initialized shared-mode stream and the event its engine signals.
struct Stream {
    client: IAudioClient,
    event: HANDLE,
    format: Format,
    /// The engine's buffer, in frames.
    buffer: u32,
    running: bool,
}

// SAFETY: the engine's objects live in the multithreaded apartment, which
// every thread using them joins first (`com`).
unsafe impl Send for Stream {}

impl Stream {
    fn open(device: &IMMDevice, format: Format, buffer: Duration) -> Result<Self> {
        // SAFETY: a plain COM call.
        let client =
            unsafe { device.Activate(CLSCTX_ALL, None) }.context("the device refused a stream")?;
        Self::initialize(client, format, buffer, 0)
    }

    /// As [`Self::open`], skipping the device's effects where it can, or
    /// with them where it can't.
    fn open_raw(device: &IMMDevice, format: Format, buffer: Duration) -> Result<Self> {
        let raw = AudioClientProperties {
            cbSize: size_of::<AudioClientProperties>() as u32,
            bIsOffload: false.into(),
            eCategory: AudioCategory_Other,
            Options: AUDCLNT_STREAMOPTIONS_RAW,
        };
        // SAFETY: plain COM calls; the properties outlive the call.
        let client = unsafe { device.Activate::<IAudioClient2>(CLSCTX_ALL, None) }
            .and_then(|client| unsafe { client.SetClientProperties(&raw) }.map(|()| client))
            .context("no raw mode")
            .and_then(|client| Self::initialize(client.into(), format, buffer, 0));
        client.or_else(|error| {
            tracing::debug!(
                error = format!("{error:#}"),
                "opening with the device's effects"
            );
            Self::open(device, format, buffer)
        })
    }

    /// Starts `client` as a stream, with `flags` besides the usual ones.
    fn initialize(
        client: IAudioClient,
        format: Format,
        buffer: Duration,
        flags: u32,
    ) -> Result<Self> {
        // SAFETY: plain COM calls; the format outlives Initialize.
        unsafe {
            let wave = wave_format(format);
            client
                .Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    flags
                        | AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                        | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                        | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                    hundred_nanoseconds(buffer),
                    0,
                    (&raw const wave).cast::<WAVEFORMATEX>(),
                    None,
                )
                .context("the device refused the stream's format")?;
            let event = CreateEventW(None, false, false, None)?;
            // Built first, so dropping it closes the event on an error.
            let mut stream = Self {
                buffer: 0,
                client,
                event,
                format,
                running: false,
            };
            stream.client.SetEventHandle(stream.event)?;
            stream.buffer = stream.client.GetBufferSize()?;
            Ok(stream)
        }
    }

    fn start(&mut self) -> Result<()> {
        if !self.running {
            // SAFETY: an initialized client.
            unsafe { self.client.Start() }.context("the device wouldn't start")?;
            self.running = true;
        }
        Ok(())
    }

    fn stop(&mut self) {
        if self.running {
            // SAFETY: as above.
            let _ = unsafe { self.client.Stop() };
            self.running = false;
        }
    }

    /// Tells the stream's device health it opened, as `name`.
    fn opened(&self, name: &'static str, output: bool) {
        let rate = self.format.rate.max(1);
        // SAFETY: an initialized client.
        let latency = unsafe { self.client.GetStreamLatency() }.unwrap_or(0);
        // The rate the device's shared session mixes at, which the engine
        // converts the stream's to.
        // SAFETY: the engine allocates the format, which is freed once read.
        let mixed = unsafe { self.client.GetMixFormat() }
            .ok()
            .filter(|format| !format.is_null())
            .map(|format| unsafe {
                let rate = (*format).nSamplesPerSec;
                windows::Win32::System::Com::CoTaskMemFree(Some(format.cast_const().cast()));
                rate
            });
        super::opened(
            name,
            output,
            mixed.unwrap_or(self.format.rate),
            (u64::from(self.buffer) * 1000 / u64::from(rate)) as u32,
            (latency.max(0) / 10_000) as u32,
        );
    }

    /// Frames waiting in the engine's buffer.
    fn padding(&self) -> Result<u32> {
        // SAFETY: as above.
        unsafe { self.client.GetCurrentPadding() }.context("the device went away")
    }

    /// Waits for the engine to play or record more.
    fn wait(&self) -> Result<()> {
        // SAFETY: the event lives as long as the stream.
        let waited = unsafe { WaitForSingleObject(self.event, SILENCE_MS) };
        ensure!(waited == WAIT_OBJECT_0, "the device stopped");
        Ok(())
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        com();
        self.stop();
        // SAFETY: the stream owns its event, and the engine stopped using it.
        let _ = unsafe { CloseHandle(self.event) };
    }
}

pub struct Output {
    stream: Stream,
    render: IAudioRenderClient,
    /// Its name, and when it opened until the device first asks for sound.
    name: &'static str,
    opened: Option<Instant>,
    /// The most kept queued, in frames: what was asked, though the engine's
    /// buffer may be larger.
    queue: u32,
}

impl Output {
    pub fn open(
        speaker: Option<&str>,
        name: &'static str,
        format: Format,
        queue: Option<Duration>,
    ) -> Result<Self> {
        let device = device(speaker, eRender).context("these speakers are no longer connected")?;
        let queue = queue.unwrap_or(DEFAULT_QUEUE);
        let opened = Instant::now();
        let stream = Stream::open(&device, format, queue)?;
        stream.opened(name, true);
        // SAFETY: an initialized client.
        let render = unsafe { stream.client.GetService::<IAudioRenderClient>() }?;
        let queue = ((format.bytes(queue) / format.frame_bytes()) as u32).clamp(1, stream.buffer);
        Ok(Self {
            stream,
            render,
            name,
            opened: Some(opened),
            queue,
        })
    }

    pub fn write(&mut self, bytes: &[u8]) -> Result<()> {
        com();
        let frame_bytes = self.stream.format.frame_bytes();
        let mut rest = bytes;
        let mut first = true;
        while rest.len() >= frame_bytes {
            let mut padding = self.stream.padding()?;
            // Playing, and nothing left queued: the speakers played silence.
            if first && padding == 0 && self.stream.running {
                super::UNDERRUNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let coming = (rest.len() / frame_bytes) as u32;
                let quiet = super::cushion(self.queue, coming);
                if quiet > 0 {
                    // SAFETY: the engine lends `quiet` frames of room, and
                    // told they're silent, reads none of them.
                    unsafe {
                        self.render.GetBuffer(quiet)?;
                        self.render
                            .ReleaseBuffer(quiet, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)?;
                    }
                    padding = quiet;
                }
            }
            first = false;
            let room = self.queue.saturating_sub(padding);
            if room == 0 {
                // Full: it plays once it has all it may queue.
                self.stream.start()?;
                self.stream.wait()?;
                if let Some(opened) = self.opened.take() {
                    super::first(self.name, opened.elapsed());
                }
                continue;
            }
            let count = room.min((rest.len() / frame_bytes) as u32);
            let length = count as usize * frame_bytes;
            // SAFETY: the engine lends `count` frames of room, which we fill
            // from the caller's samples before giving them back.
            unsafe {
                let buffer = self.render.GetBuffer(count)?;
                std::ptr::copy_nonoverlapping(rest.as_ptr(), buffer, length);
                self.render.ReleaseBuffer(count, 0)?;
            }
            rest = &rest[length..];
        }
        Ok(())
    }

    pub fn drain(&mut self) -> Result<()> {
        com();
        if self.stream.padding()? == 0 {
            // Started, it would go on playing silence.
            self.stream.stop();
            return Ok(());
        }
        self.stream.start()?;
        let deadline =
            Instant::now() + seconds(self.queue, self.stream.format.rate) + Duration::from_secs(1);
        while self.stream.padding()? > 0 {
            ensure!(Instant::now() < deadline, "the speakers stopped playing");
            self.stream.wait()?;
        }
        self.stream.stop();
        Ok(())
    }

    /// Stops until the next writes fill its queue, which keeps what it has.
    pub fn rest(&mut self) {
        com();
        self.stream.stop();
    }

    pub fn flush(&mut self) {
        com();
        self.stream.stop();
        // SAFETY: a stopped client.
        let _ = unsafe { self.stream.client.Reset() };
    }

    pub fn latency(&self) -> Duration {
        com();
        let queued = self.stream.padding().unwrap_or(0);
        // SAFETY: an initialized client.
        let engine = unsafe { self.stream.client.GetStreamLatency() }.unwrap_or(0);
        seconds(queued, self.stream.format.rate) + Duration::from_nanos(engine.max(0) as u64 * 100)
    }
}

// SAFETY: as for `Stream`.
unsafe impl Send for Output {}

pub struct Input {
    stream: Stream,
    capture: IAudioCaptureClient,
    /// The end of the last packet, which the last read had no room for.
    left: Vec<u8>,
    taken: usize,
    /// How often the engine said audio was lost, as when the reader fell
    /// so far behind that the buffer overflowed.
    gaps: u32,
    /// Its name, and when it opened until the device first gives sound.
    name: &'static str,
    opened: Option<Instant>,
}

// SAFETY: as for `Stream`.
unsafe impl Send for Input {}

impl Input {
    pub fn open(
        microphone: Option<&str>,
        name: &'static str,
        format: Format,
        fragment: Duration,
    ) -> Result<Self> {
        let device =
            device(microphone, eCapture).context("this microphone is no longer connected")?;
        let opened = Instant::now();
        let buffer = (fragment * 4).max(RECORDING);
        let mut stream = if super::windows_effects() {
            Stream::open(&device, format, buffer)?
        } else {
            Stream::open_raw(&device, format, buffer)?
        };
        // SAFETY: an initialized client.
        let capture = unsafe { stream.client.GetService::<IAudioCaptureClient>() }?;
        let left = Vec::with_capacity(stream.buffer as usize * format.frame_bytes());
        stream.start()?;
        stream.opened(name, false);
        Ok(Self {
            stream,
            capture,
            left,
            taken: 0,
            gaps: 0,
            name,
            opened: Some(opened),
        })
    }

    pub fn read(&mut self, bytes: &mut [u8]) -> Result<()> {
        com();
        let left = &self.left[self.taken..];
        let mut filled = left.len().min(bytes.len());
        bytes[..filled].copy_from_slice(&left[..filled]);
        self.taken += filled;
        while filled < bytes.len() {
            // SAFETY: an initialized, running client.
            let packet =
                unsafe { self.capture.GetNextPacketSize() }.context("the microphone went away")?;
            if packet == 0 {
                self.stream.wait()?;
                continue;
            }
            if let Some(opened) = self.opened.take() {
                super::first(self.name, opened.elapsed());
            }
            let (mut data, mut count, mut flags) = (std::ptr::null_mut(), 0, 0);
            // SAFETY: the engine lends `count` frames at `data` until
            // ReleaseBuffer; they're copied out before that.
            unsafe {
                self.capture
                    .GetBuffer(&mut data, &mut count, &mut flags, None, None)
                    .context("the microphone went away")?;
                let length = count as usize * self.stream.format.frame_bytes();
                let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null();
                if flags & AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY.0 as u32 != 0 {
                    self.gaps += 1;
                    super::OVERRUNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    tracing::debug!(
                        gaps = self.gaps,
                        "the microphone lost audio before it was read"
                    );
                }
                let packet: &[u8] = if silent {
                    &[]
                } else {
                    std::slice::from_raw_parts(data, length)
                };
                let wanted = (bytes.len() - filled).min(length);
                let into = &mut bytes[filled..filled + wanted];
                match packet.get(..wanted) {
                    Some(samples) => into.copy_from_slice(samples),
                    None => into.fill(0),
                }
                filled += wanted;
                self.left.clear();
                self.taken = 0;
                if wanted < length {
                    match packet.get(wanted..) {
                        Some(rest) => self.left.extend_from_slice(rest),
                        None => self.left.resize(length - wanted, 0),
                    }
                }
                self.capture
                    .ReleaseBuffer(count)
                    .map_err(|error| anyhow!("{error}"))?;
            }
        }
        Ok(())
    }
}

/// The connected endpoints that play, or record.
fn endpoints(enumerator: &IMMDeviceEnumerator, flow: EDataFlow) -> Result<Vec<IMMDevice>> {
    // SAFETY: plain COM calls.
    unsafe {
        let collection = enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
        Ok((0..collection.GetCount()?)
            .filter_map(|index| collection.Item(index).ok())
            .collect())
    }
}

fn endpoint_id(device: &IMMDevice) -> Option<String> {
    // SAFETY: GetId lends a string the caller frees.
    unsafe {
        let name = device.GetId().ok()?;
        let id = name.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(name.0 as *const _));
        id
    }
}

/// One of an endpoint's text properties.
fn property(device: &IMMDevice, key: &PROPERTYKEY) -> Option<String> {
    // SAFETY: plain COM calls; the value is cleared once read.
    unsafe {
        let store = device.OpenPropertyStore(STGM_READ).ok()?;
        let mut value = store.GetValue(key).ok()?;
        let name = PropVariantToBSTR(&value).ok().map(|name| name.to_string());
        let _ = PropVariantClear(&mut value);
        name.filter(|name| !name.is_empty())
    }
}

/// The name of the sound card an endpoint belongs to, which its playing
/// and recording endpoints share.
fn adapter(device: &IMMDevice) -> Option<String> {
    // PKEY_DeviceInterface_FriendlyName.
    const ADAPTER: PROPERTYKEY = PROPERTYKEY {
        fmtid: windows::core::GUID::from_u128(0x026e516e_b814_414b_83cd_856d6fef4822),
        pid: 2,
    };
    property(device, &ADAPTER)
}

/// An endpoint's name as Windows' sound settings show it, as
/// "Headphones (Arctis 7)", which WebRTC lists it by too.
fn friendly_name(device: &IMMDevice) -> Option<String> {
    // PKEY_Device_FriendlyName.
    const NAME: PROPERTYKEY = PROPERTYKEY {
        fmtid: windows::core::GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
        pid: 14,
    };
    property(device, &NAME)
}

/// Whether `device` is a Bluetooth headset's hands-free side.
fn hands_free(device: &IMMDevice) -> bool {
    // PKEY_Device_EnumeratorName: "USB", "HDAUDIO", "BTHENUM", "BTHHFENUM".
    const ENUMERATOR: PROPERTYKEY = PROPERTYKEY {
        fmtid: windows::core::GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
        pid: 24,
    };
    property(device, &ENUMERATOR).is_some_and(|name| super::is_hands_free(&name))
}

fn enumerator() -> Result<IMMDeviceEnumerator> {
    com();
    // SAFETY: a plain COM call on this thread's apartment.
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
        .context("no audio device service")
}

/// The names of the default microphone and speakers. A thread of its own
/// asks: the caller's may be a window's, whose COM apartment is another kind.
pub fn default_names() -> (Option<String>, Option<String>) {
    let name = |flow| {
        device(None, flow)
            .ok()
            .and_then(|device| friendly_name(&device))
    };
    std::thread::Builder::new()
        .name("backcord-default-devices".into())
        .spawn(move || (name(eCapture), name(eRender)))
        .ok()
        .and_then(|asked| asked.join().ok())
        .unwrap_or_default()
}

/// The connected microphones and speakers, by their endpoint ids.
pub fn list_endpoints() -> Result<super::Endpoints> {
    let enumerator = enumerator()?;
    let listed = |flow| -> Result<Vec<super::Endpoint>> {
        Ok(endpoints(&enumerator, flow)?
            .iter()
            .filter_map(|device| {
                let id = endpoint_id(device)?;
                let hardware = adapter(device);
                Some(super::Endpoint {
                    name: friendly_name(device).unwrap_or_else(|| id.clone()),
                    card: hardware.clone(),
                    hardware,
                    hands_free: flow == eCapture && hands_free(device),
                    id,
                })
            })
            .collect())
    };
    Ok(super::Endpoints {
        microphones: listed(eCapture)?,
        speakers: listed(eRender)?,
        // SAFETY: a plain COM call. With no microphone there's no default.
        default_microphone: unsafe { enumerator.GetDefaultAudioEndpoint(eCapture, eConsole) }
            .ok()
            .and_then(|device| endpoint_id(&device)),
    })
}

/// Windows telling `changed` of endpoints added, removed, enabled or
/// disabled, and of another default microphone, until dropped.
pub struct Watch {
    enumerator: IMMDeviceEnumerator,
    client: IMMNotificationClient,
}

pub fn watch_devices(changed: std::sync::mpsc::Sender<()>) -> Result<Watch> {
    let enumerator = enumerator()?;
    let client: IMMNotificationClient = Notified(changed).into();
    // SAFETY: the client stays registered while `Watch` holds it.
    unsafe { enumerator.RegisterEndpointNotificationCallback(&client) }
        .context("Windows won't say when sound devices change")?;
    Ok(Watch { enumerator, client })
}

impl Drop for Watch {
    fn drop(&mut self) {
        // SAFETY: registered in `watch_devices`.
        let _ = unsafe {
            self.enumerator
                .UnregisterEndpointNotificationCallback(&self.client)
        };
    }
}

/// Passes on each endpoint coming, going or changing state, and another
/// microphone made the default; Windows calls it on threads of its own.
#[implement(IMMNotificationClient)]
struct Notified(std::sync::mpsc::Sender<()>);

impl IMMNotificationClient_Impl for Notified_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> windows::core::Result<()> {
        let _ = self.0.send(());
        Ok(())
    }

    fn OnDeviceAdded(&self, _: &PCWSTR) -> windows::core::Result<()> {
        let _ = self.0.send(());
        Ok(())
    }

    fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows::core::Result<()> {
        let _ = self.0.send(());
        Ok(())
    }

    fn OnDefaultDeviceChanged(
        &self,
        flow: EDataFlow,
        role: ERole,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        if (flow, role) == (eCapture, eConsole) {
            let _ = self.0.send(());
        }
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> windows::core::Result<()> {
        Ok(())
    }
}

/// Whether Windows mutes the microphone `id` (or the default one), or has
/// its volume at zero, in its sound settings.
pub fn system_mute(id: Option<&str>) -> Option<super::SystemMute> {
    let device = device(id, eCapture).ok()?;
    // SAFETY: plain COM calls on this thread's apartment.
    unsafe {
        let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).ok()?;
        if volume.GetMute().ok()?.as_bool() {
            return Some(super::SystemMute::Muted);
        }
        (volume.GetMasterVolumeLevelScalar().ok()? <= 0.0).then_some(super::SystemMute::ZeroVolume)
    }
}

#[cfg(feature = "discord")]
pub use others::{AppVolumes, others, own_window, playing_apps};

/// Other applications' sound, through process loopback, from Windows 10's
/// 2004 update on: one stream of everything the system plays but BACKCORD's own
/// processes, or, sharing a window, of its application's processes alone.
/// While an application plays into a microphone, as one running effects on
/// the user's voice plays it into the virtual cable BACKCORD records, a stream
/// of everything would carry that voice too: each other application is then
/// heard on its own, those `skip` picks left out.
#[cfg(feature = "discord")]
mod others {
    use std::{
        collections::{HashMap, HashSet},
        sync::{
            Arc, Mutex,
            atomic::{AtomicBool, Ordering},
            mpsc,
        },
        thread::JoinHandle,
    };

    use windows::{
        Win32::{
            Foundation::{S_OK, WAIT_TIMEOUT},
            Media::Audio::{
                AUDCLNT_STREAMFLAGS_LOOPBACK, AUDIOCLIENT_ACTIVATION_PARAMS,
                AUDIOCLIENT_ACTIVATION_PARAMS_0, AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
                AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS, ActivateAudioInterfaceAsync,
                AudioSessionStateExpired, IActivateAudioInterfaceAsyncOperation,
                IActivateAudioInterfaceCompletionHandler,
                IActivateAudioInterfaceCompletionHandler_Impl, IAudioSessionControl2,
                IAudioSessionManager2, ISimpleAudioVolume,
                PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
                PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
                VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, eCommunications,
            },
            System::{
                Com::{
                    BLOB,
                    StructuredStorage::{
                        PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
                    },
                },
                Diagnostics::ToolHelp::{
                    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                    TH32CS_SNAPPROCESS,
                },
                Variant::VT_BLOB,
            },
        },
        core::{HRESULT, Interface, Ref},
    };

    use super::*;
    use crate::audio_io::{Hear, Heard, RATE};

    /// The programs playing sound now, by name, BACKCORD's own left out,
    /// each once, in order.
    pub fn playing_apps() -> Vec<String> {
        com();
        let processes = processes();
        let own = backcord_process();
        let mut apps: Vec<String> = playing()
            .unwrap_or_default()
            .into_iter()
            .filter(|&(process, _)| !ancestry(&processes, process).any(|up| up == own))
            .filter_map(|(process, _)| processes.get(&process).map(|(_, name)| name.clone()))
            .collect();
        apps.sort_by_key(|name| name.to_lowercase());
        apps.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        apps
    }

    /// What a packet of other applications' sound holds at most.
    const LISTENING: Duration = Duration::from_millis(100);
    /// How often the capture thread looks for `stop` while nothing plays.
    const STOP_CHECK_MS: u32 = 100;

    /// How often the streams follow the applications that start and stop
    /// playing.
    const FOLLOW: Duration = Duration::from_secs(1);

    /// Where the streams hand what they hear, one at a time.
    type Shared = Arc<Mutex<Hear>>;

    pub fn others(
        skip: fn(&str) -> bool,
        window: Option<u64>,
        heard: Hear,
        stop: Arc<AtomicBool>,
    ) -> Result<JoinHandle<()>> {
        let heard: Shared = Arc::new(Mutex::new(heard));
        // A window's application alone.
        if let Some(window) = window {
            tracing::debug!(window, "hearing the shared window's application");
            let find = move || window_process(window).into_iter().collect();
            return follow_app(find, heard, stop);
        }
        // The one application chosen, with the processes it started.
        if let Some(app) = crate::volume::stream_app() {
            return follow_app(move || app_processes(&app), heard, stop);
        }
        let own = backcord_process();
        let (opened, opening) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("backcord-stream-follow".into())
            .spawn(move || {
                com();
                let mut streams = Streams {
                    heard,
                    running: HashMap::new(),
                    refused: HashSet::new(),
                    again: None,
                };
                let mut last = plan(own, skip);
                tracing::debug!(plan = ?last, "hearing the stream's sound");
                match (streams.follow(&last), &last) {
                    (Err(error), Plan::AllBut(_)) => {
                        let _ = opened.send(Err(error));
                        return;
                    }
                    _ => {
                        let _ = opened.send(Ok(()));
                    }
                }
                let mut waited = Duration::ZERO;
                while !stop.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(STOP_CHECK_MS as u64));
                    waited += Duration::from_millis(STOP_CHECK_MS as u64);
                    if waited < FOLLOW {
                        continue;
                    }
                    waited = Duration::ZERO;
                    let next = plan(own, skip);
                    if next != last {
                        tracing::debug!(plan = ?next, "the stream's sound changes applications");
                        last = next;
                    }
                    let _ = streams.follow(&last);
                }
                streams.stop();
            })
            .context("could not start hearing other applications")?;
        match opening.recv() {
            Ok(Ok(())) => Ok(thread),
            Ok(Err(error)) => {
                let _ = thread.join();
                Err(error.context("Windows won't share other applications' sound"))
            }
            Err(_) => {
                let _ = thread.join();
                Err(anyhow!("could not hear other applications"))
            }
        }
    }

    /// How long a process that couldn't be heard waits to be tried again.
    const REFUSED_FOR: Duration = Duration::from_secs(10);

    /// Hears the first process `find` gives alone, with those it started,
    /// until `stop`: from when it runs, again when it's started again, and
    /// again when its sound ended by itself, as when the speakers change,
    /// which used to leave a shared window silent for good.
    fn follow_app(
        find: impl Fn() -> Vec<u32> + Send + 'static,
        heard: Shared,
        stop: Arc<AtomicBool>,
    ) -> Result<JoinHandle<()>> {
        std::thread::Builder::new()
            .name("backcord-stream-app".into())
            .spawn(move || {
                com();
                let mut hearing: Option<(u32, Arc<AtomicBool>, JoinHandle<()>)> = None;
                // A process that couldn't be heard isn't tried every second.
                let mut refused: Option<(u32, std::time::Instant)> = None;
                while !stop.load(Ordering::Relaxed) {
                    let running = find();
                    let gone = hearing.as_ref().is_some_and(|(process, _, thread)| {
                        !running.contains(process) || thread.is_finished()
                    });
                    if gone && let Some((_, stopping, thread)) = hearing.take() {
                        stopping.store(true, Ordering::Relaxed);
                        let _ = thread.join();
                    }
                    if hearing.is_none()
                        && let Some(&process) = running.first()
                        && refused
                            .is_none_or(|(of, at)| of != process || at.elapsed() >= REFUSED_FOR)
                    {
                        tracing::debug!(process, "hearing the chosen application");
                        let stopping = Arc::new(AtomicBool::new(false));
                        match capture(0, process, true, heard.clone(), stopping.clone()) {
                            Ok(thread) => hearing = Some((process, stopping, thread)),
                            Err(error) => {
                                refused = Some((process, std::time::Instant::now()));
                                tracing::warn!(
                                    error = format!("{error:#}"),
                                    "Windows won't share the application's sound"
                                );
                            }
                        }
                    }
                    let mut waited = Duration::ZERO;
                    while waited < FOLLOW && !stop.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(STOP_CHECK_MS as u64));
                        waited += Duration::from_millis(STOP_CHECK_MS as u64);
                    }
                }
                if let Some((_, stopping, thread)) = hearing {
                    stopping.store(true, Ordering::Relaxed);
                    let _ = thread.join();
                }
            })
            .context("could not start hearing other applications")
    }

    /// The running processes named `app` that none of the same name
    /// started, the lowest first.
    fn app_processes(app: &str) -> Vec<u32> {
        let processes = processes();
        let named = |process: &u32| {
            processes
                .get(process)
                .is_some_and(|(_, name)| name.eq_ignore_ascii_case(app))
        };
        let mut found: Vec<u32> = processes
            .iter()
            .filter(|(process, (parent, _))| named(process) && !named(parent))
            .map(|(&process, _)| process)
            .collect();
        found.sort_unstable();
        found
    }

    /// Which processes the stream hears.
    #[derive(Debug, PartialEq, Eq)]
    enum Plan {
        /// Everything but this process's tree, BACKCORD's, in one stream.
        AllBut(u32),
        /// These processes' trees, each in a stream of its own: what's left
        /// once those playing into a microphone are left out.
        Only(Vec<u32>),
    }

    /// What to hear now. Everything but BACKCORD, unless an application plays
    /// into a microphone, as one that runs effects on a voice plays it into a
    /// virtual cable that BACKCORD records, or a mixer such as Voicemeeter
    /// plays: the stream would carry that voice a second time, so then it
    /// hears every other application on its own.
    fn plan(own: u32, skip: fn(&str) -> bool) -> Plan {
        let playing = match playing() {
            Ok(playing) => playing,
            Err(error) => {
                tracing::debug!(error = format!("{error:#}"), "could not list what plays");
                return Plan::AllBut(own);
            }
        };
        choose(own, &playing, &processes(), skip)
    }

    /// [`plan`]'s choice, from each process playing with whether it plays
    /// into a microphone, and each running process's parent and name.
    fn choose(
        own: u32,
        playing: &[(u32, bool)],
        processes: &HashMap<u32, (u32, String)>,
        skip: fn(&str) -> bool,
    ) -> Plan {
        let alive = |process: u32| process != 0 && processes.contains_key(&process);
        let ours = |process: u32| ancestry(processes, process).any(|up| up == own);
        let mixer = |process: u32| {
            processes
                .get(&process)
                .is_some_and(|(_, name)| is_mixer(name))
        };
        let feeding: HashSet<u32> = playing
            .iter()
            .filter(|&&(process, feeds)| {
                (feeds || mixer(process)) && alive(process) && !ours(process)
            })
            .map(|&(process, _)| process)
            .collect();
        if feeding.is_empty() {
            return Plan::AllBut(own);
        }
        // A tree holding BACKCORD or one playing into a microphone would
        // bring its sound along.
        let blocked: HashSet<u32> = feeding
            .iter()
            .chain([&own])
            .flat_map(|&process| ancestry(processes, process))
            .collect();
        let mut wanted: Vec<u32> = playing
            .iter()
            .map(|&(process, _)| process)
            .filter(|&process| alive(process) && !blocked.contains(&process) && !ours(process))
            .filter(|process| !processes.get(process).is_some_and(|(_, name)| skip(name)))
            .collect();
        wanted.sort_unstable();
        wanted.dedup();
        let heard: HashSet<u32> = wanted.iter().copied().collect();
        // One whose ancestor is heard already plays in that tree.
        wanted.retain(|&process| {
            !ancestry(processes, process)
                .skip(1)
                .any(|up| heard.contains(&up))
        });
        Plan::Only(wanted)
    }

    /// Whether a program, by its name, mixes sound for other applications: as
    /// Voicemeeter plays the microphone and the call it receives from BACKCORD on
    /// to the speakers. The stream hears each application on its own, so
    /// hearing the mix too would carry the voice, the call and the rest twice.
    fn is_mixer(name: &str) -> bool {
        let name = name.to_lowercase();
        name.contains("voicemeeter")
            || name.contains("wavelink")
            || (name.contains("steelseries") && name.contains("sonar"))
    }

    /// A process, then its parent, its parent's parent and so on.
    fn ancestry(
        processes: &HashMap<u32, (u32, String)>,
        process: u32,
    ) -> impl Iterator<Item = u32> + '_ {
        let mut next = Some(process);
        let mut steps = 0;
        std::iter::from_fn(move || {
            let current = next.take()?;
            steps += 1;
            if steps < 64 {
                next = processes
                    .get(&current)
                    .map(|&(parent, _)| parent)
                    .filter(|&parent| parent != 0 && parent != current);
            }
            Some(current)
        })
    }

    /// The streams hearing, by source: 0 for everything but BACKCORD, else
    /// the process heard.
    struct Streams {
        heard: Shared,
        running: HashMap<u32, (Arc<AtomicBool>, JoinHandle<()>)>,
        /// Sources Windows wouldn't share, not asked again while the plan
        /// keeps them. An application's that ended is opened again.
        refused: HashSet<u32>,
        /// Everything but BACKCORD (source 0), when it ended or wouldn't
        /// open: when to try it again, and the wait that was. It used to be
        /// refused like an application's, and the stream went silent for
        /// the rest of Go Live once its thread ended, as when the speakers
        /// changed.
        again: Option<(std::time::Instant, std::time::Duration)>,
    }

    /// How soon everything but BACKCORD is heard again after it ended;
    /// each failure after doubles it, up to [`AGAIN_MOST`].
    const AGAIN_FIRST: std::time::Duration = std::time::Duration::from_secs(2);
    const AGAIN_MOST: std::time::Duration = std::time::Duration::from_secs(60);

    /// How long everything but BACKCORD waits to be heard again, after it was
    /// last tried `before`, by [`Streams::again`]. One heard for a while since
    /// starts over: each change of speakers in a long Go Live doubled the
    /// silence of the next, up to a minute.
    fn again_after(
        before: Option<(std::time::Instant, std::time::Duration)>,
        now: std::time::Instant,
    ) -> std::time::Duration {
        before
            .filter(|(at, _)| now.saturating_duration_since(*at) < AGAIN_MOST)
            .map_or(AGAIN_FIRST, |(_, wait)| (wait * 2).min(AGAIN_MOST))
    }

    impl Streams {
        /// Hears what `plan` says, ending the streams it no longer wants.
        /// The last error from a stream that wouldn't open.
        fn follow(&mut self, plan: &Plan) -> Result<()> {
            let wanted: Vec<(u32, u32, bool)> = match plan {
                Plan::AllBut(own) => vec![(0, *own, false)],
                Plan::Only(processes) => processes
                    .iter()
                    .map(|&process| (process, process, true))
                    .collect(),
            };
            let sources: HashSet<u32> = wanted.iter().map(|&(source, ..)| source).collect();
            self.refused.retain(|source| sources.contains(source));
            if !sources.contains(&0) {
                self.again = None;
            }
            let ended: Vec<u32> = self
                .running
                .iter()
                .filter(|(source, (_, thread))| !sources.contains(source) || thread.is_finished())
                .map(|(&source, _)| source)
                .collect();
            for source in ended {
                if let Some((stop, thread)) = self.running.remove(&source) {
                    if source == 0 && sources.contains(&source) {
                        self.refuse(source);
                    }
                    stop.store(true, Ordering::Relaxed);
                    let _ = thread.join();
                }
            }
            let mut failed = Ok(());
            for (source, process, include) in wanted {
                if self.running.contains_key(&source) || self.refused.contains(&source) {
                    continue;
                }
                if source == 0
                    && self
                        .again
                        .is_some_and(|(at, _)| std::time::Instant::now() < at)
                {
                    continue;
                }
                let stop = Arc::new(AtomicBool::new(false));
                match capture(source, process, include, self.heard.clone(), stop.clone()) {
                    Ok(thread) => {
                        self.running.insert(source, (stop, thread));
                    }
                    Err(error) => {
                        tracing::debug!(
                            error = format!("{error:#}"),
                            process,
                            "could not hear an application"
                        );
                        self.refuse(source);
                        failed = Err(error);
                    }
                }
            }
            failed
        }

        /// Doesn't ask `source` again while the plan keeps it; everything
        /// but BACKCORD is asked again after a wait, longer each time.
        fn refuse(&mut self, source: u32) {
            if source != 0 {
                self.refused.insert(source);
                return;
            }
            let now = std::time::Instant::now();
            let wait = again_after(self.again, now);
            self.again = Some((now + wait, wait));
        }

        fn stop(&mut self) {
            for (stop, _) in self.running.values() {
                stop.store(true, Ordering::Relaxed);
            }
            for (_, (_, thread)) in self.running.drain() {
                let _ = thread.join();
            }
        }
    }

    /// Hears `process`'s tree when `include`, else everything but it, as
    /// `source`, on a thread of its own until `stop`. Returns once it hears.
    fn capture(
        source: u32,
        process: u32,
        include: bool,
        heard: Shared,
        stop: Arc<AtomicBool>,
    ) -> Result<JoinHandle<()>> {
        let (opened, opening) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("backcord-stream-hear".into())
            .spawn(move || {
                com();
                let format = Format {
                    rate: RATE,
                    channels: 2,
                    float: true,
                };
                let stream = activate(process, include)
                    .and_then(|client| {
                        Stream::initialize(client, format, LISTENING, AUDCLNT_STREAMFLAGS_LOOPBACK)
                    })
                    .and_then(|mut stream| {
                        // SAFETY: an initialized client.
                        let capture = unsafe { stream.client.GetService::<IAudioCaptureClient>() }?;
                        stream.start()?;
                        Ok((stream, capture))
                    });
                let (stream, capture) = match stream {
                    Ok(stream) => {
                        let _ = opened.send(Ok(()));
                        stream
                    }
                    Err(error) => {
                        let _ = opened.send(Err(error));
                        return;
                    }
                };
                let mut tell = |event: Heard<'_>| {
                    let mut heard = heard
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    (*heard)(event);
                };
                tell(Heard::Started {
                    source,
                    process: include.then_some(process),
                });
                if let Err(error) = hear(source, &stream, &capture, &mut tell, &stop) {
                    tracing::warn!(
                        error = format!("{error:#}"),
                        process,
                        "stopped hearing other applications"
                    );
                }
                tell(Heard::Stopped { source });
            })
            .context("could not start hearing other applications")?;
        match opening.recv() {
            Ok(Ok(())) => Ok(thread),
            Ok(Err(error)) => {
                let _ = thread.join();
                Err(error)
            }
            Err(_) => {
                let _ = thread.join();
                Err(anyhow!("could not hear other applications"))
            }
        }
    }

    /// Each process with sound on an output, and whether that output plays
    /// into a microphone: one on a device that records too, as a virtual
    /// cable's input does into its output, and not the default output, as a
    /// headset's speakers are.
    fn playing() -> Result<Vec<(u32, bool)>> {
        // SAFETY: plain COM calls on this thread's apartment.
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                    .context("no audio device service")?;
            let defaults: HashSet<String> = [eConsole, eCommunications]
                .into_iter()
                .filter_map(|role| enumerator.GetDefaultAudioEndpoint(eRender, role).ok())
                .filter_map(|device| endpoint_id(&device))
                .collect();
            let recording: HashSet<String> = endpoints(&enumerator, eCapture)?
                .iter()
                .filter_map(adapter)
                .collect();
            let mut playing = Vec::new();
            for device in endpoints(&enumerator, eRender)? {
                let feeds = !endpoint_id(&device).is_some_and(|id| defaults.contains(&id))
                    && adapter(&device).is_some_and(|adapter| recording.contains(&adapter));
                playing.extend(
                    sessions(&device)
                        .into_iter()
                        .map(|(process, _)| (process, feeds)),
                );
            }
            Ok(playing)
        }
    }

    /// The sessions applications play in on `device`, BACKCORD's own among
    /// them, each with its process; Windows' own sounds are left out.
    fn sessions(device: &IMMDevice) -> Vec<(u32, IAudioSessionControl2)> {
        let mut found = Vec::new();
        // SAFETY: plain COM calls on this thread's apartment.
        unsafe {
            let Ok(manager) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                return found;
            };
            let Ok(sessions) = manager.GetSessionEnumerator() else {
                return found;
            };
            for index in 0..sessions.GetCount().unwrap_or(0) {
                let Ok(session) = sessions.GetSession(index) else {
                    continue;
                };
                if session
                    .GetState()
                    .is_ok_and(|state| state == AudioSessionStateExpired)
                {
                    continue;
                }
                let Ok(session) = session.cast::<IAudioSessionControl2>() else {
                    continue;
                };
                if session.IsSystemSoundsSession() == S_OK {
                    continue;
                }
                if let Ok(process) = session.GetProcessId()
                    && process != 0
                {
                    found.push((process, session));
                }
            }
        }
        found
    }

    /// A session's names: its own, and its application's on the device,
    /// under which Windows keeps the volume.
    fn session_names(session: &IAudioSessionControl2) -> Option<(String, String)> {
        // SAFETY: both lend strings the caller frees.
        unsafe {
            let taken = |name: windows::core::PWSTR| {
                let text = name.to_string().ok();
                windows::Win32::System::Com::CoTaskMemFree(Some(name.0 as *const _));
                text
            };
            Some((
                taken(session.GetSessionInstanceIdentifier().ok()?)?,
                taken(session.GetSessionIdentifier().ok()?)?,
            ))
        }
    }

    /// Other applications' volumes in Windows' mixer, turned down together
    /// ([`crate::attenuation`]) and put back when dropped.
    pub struct AppVolumes {
        own: u32,
        speaker: Option<String>,
        /// The gain they're at.
        gain: f32,
        apps: Vec<AppVolume>,
        /// Those that ended while they were low, for when they play again.
        left: Vec<crate::attenuation::Lowered>,
    }

    struct AppVolume {
        instance: String,
        name: String,
        /// Its program, as Settings lists it.
        program: String,
        session: IAudioSessionControl2,
        volume: ISimpleAudioVolume,
        /// Its volume as it was, as last set here, and the lowest it was set.
        original: f32,
        set: f32,
        low: f32,
        /// Someone put it where it is while it was down: it stays there.
        by_hand: bool,
    }

    impl AppVolume {
        /// It ended. Windows keeps its volume as it was left for its next
        /// start.
        fn ended(&self) -> bool {
            // SAFETY: a plain COM call.
            unsafe { self.session.GetState() }
                .map_or(true, |state| state == AudioSessionStateExpired)
        }

        fn lowered(&self) -> crate::attenuation::Lowered {
            crate::attenuation::Lowered {
                session: self.name.clone(),
                original: self.original,
                lowest: self.low,
            }
        }
    }

    impl AppVolumes {
        /// Those playing on the default device, and on `speaker`, a device
        /// id, once [`Self::look`] finds them; `left` ended low before.
        pub fn new(speaker: Option<String>, left: Vec<crate::attenuation::Lowered>) -> Self {
            com();
            Self {
                own: backcord_process(),
                speaker,
                gain: 1.0,
                apps: Vec::new(),
                left,
            }
        }

        /// The gain they were last set to.
        pub fn gain(&self) -> f32 {
            self.gain
        }

        /// Lets go of those that ended, noting the ones still low.
        fn forget_ended(&mut self) {
            let left = &mut self.left;
            self.apps.retain(|app| {
                let ended = app.ended();
                if ended && !app.by_hand && app.low < app.original - 0.01 {
                    crate::attenuation::note_left(left, app.lowered());
                }
                !ended
            });
        }

        /// Finds the applications that started playing since. Mixers are
        /// left alone, as BACKCORD's own sound plays through them.
        pub fn look(&mut self) {
            self.forget_ended();
            // One Settings leaves alone from now on plays as it did.
            self.apps.retain(|app| {
                let spared = crate::attenuation::spares(&app.program);
                if spared && !app.by_hand {
                    // SAFETY: a plain COM call.
                    let _ = unsafe { app.volume.SetMasterVolume(app.original, std::ptr::null()) };
                }
                !spared
            });
            let processes = processes();
            let mut seen = HashSet::new();
            for id in [None, self.speaker.as_deref()] {
                let Ok(found) = device(id, eRender) else {
                    continue;
                };
                if !seen.insert(endpoint_id(&found)) {
                    continue;
                }
                for (process, session) in sessions(&found) {
                    if ancestry(&processes, process).any(|up| up == self.own)
                        || processes
                            .get(&process)
                            .is_some_and(|(_, name)| is_mixer(name))
                    {
                        continue;
                    }
                    let program = processes
                        .get(&process)
                        .map(|(_, name)| name.clone())
                        .unwrap_or_default();
                    if crate::attenuation::spares(&program) {
                        continue;
                    }
                    let Some((instance, name)) = session_names(&session) else {
                        continue;
                    };
                    if self.apps.iter().any(|app| app.instance == instance) {
                        continue;
                    }
                    let Ok(volume) = session.cast::<ISimpleAudioVolume>() else {
                        continue;
                    };
                    // SAFETY: a plain COM call.
                    let Ok(now) = (unsafe { volume.GetMasterVolume() }) else {
                        continue;
                    };
                    // Windows starts a session at its application's volume,
                    // which is low when another of its sessions is down, or
                    // was as it ended: that isn't its own.
                    let low = self
                        .apps
                        .iter()
                        .filter(|app| app.name == name)
                        .map(AppVolume::lowered)
                        .find(|lowered| lowered.left_at(now).is_some())
                        .or_else(|| crate::attenuation::found(&mut self.left, &name, now));
                    let (original, low) =
                        low.map_or((now, now), |lowered| (lowered.original, lowered.lowest));
                    self.apps.push(AppVolume {
                        instance,
                        name,
                        program,
                        session,
                        volume,
                        original,
                        set: now,
                        low,
                        by_hand: false,
                    });
                }
            }
        }

        /// Plays them at `gain` of their own volumes. One moved by hand
        /// meanwhile keeps where it was put.
        pub fn set(&mut self, gain: f32) {
            for app in &mut self.apps {
                // SAFETY: plain COM calls; an application that ended may fail
                // them, and is put back once it plays again.
                unsafe {
                    let Ok(now) = app.volume.GetMasterVolume() else {
                        continue;
                    };
                    if (now - app.set).abs() > 0.02 {
                        let (original, by_hand) = crate::attenuation::moved(now, self.gain);
                        app.original = original;
                        app.by_hand |= by_hand;
                        app.set = now;
                    }
                    if app.by_hand {
                        app.original = now;
                        app.low = now;
                        continue;
                    }
                    let next = (app.original * gain).clamp(0.0, 1.0);
                    if app.volume.SetMasterVolume(next, std::ptr::null()).is_ok() {
                        app.set = next;
                        app.low = app.low.min(next);
                    }
                }
            }
            self.gain = gain;
        }

        /// Puts them back, and gives those that ended before they could be.
        pub fn finish(mut self) -> Vec<crate::attenuation::Lowered> {
            self.set(1.0);
            self.forget_ended();
            std::mem::take(&mut self.left)
        }

        /// What's to be put back if this run is killed, the applications
        /// going down to `lowest` of their volumes.
        pub fn lowered(&self, lowest: f32) -> Vec<crate::attenuation::Lowered> {
            self.apps
                .iter()
                .map(|app| crate::attenuation::Lowered {
                    lowest: if app.by_hand {
                        app.low
                    } else {
                        app.low.min(app.original * lowest)
                    },
                    ..app.lowered()
                })
                .chain(self.left.iter().cloned())
                .collect()
        }

        /// The processes of the BACKCORDs running now.
        pub fn backcords() -> HashSet<u32> {
            processes()
                .into_iter()
                .filter(|(_, (_, name))| name.to_lowercase().starts_with("backcord"))
                .map(|(process, _)| process)
                .collect()
        }

        /// Puts back what a run before this one left turned down, where
        /// it's still as low as it was left: how many it put back, and those
        /// whose applications don't play now.
        pub fn put_back(
            left: &[crate::attenuation::Lowered],
        ) -> (usize, Vec<crate::attenuation::Lowered>) {
            com();
            let mut back = 0;
            let mut played = HashSet::new();
            // SAFETY: plain COM calls on this thread's apartment.
            let devices = unsafe {
                CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
            }
            .map_err(anyhow::Error::from)
            .and_then(|enumerator| endpoints(&enumerator, eRender))
            .unwrap_or_default();
            for (_, session) in devices.iter().flat_map(sessions) {
                let Some((_, name)) = session_names(&session) else {
                    continue;
                };
                let Ok(volume) = session.cast::<ISimpleAudioVolume>() else {
                    continue;
                };
                // SAFETY: plain COM calls.
                unsafe {
                    let Ok(now) = volume.GetMasterVolume() else {
                        continue;
                    };
                    let original = left
                        .iter()
                        .filter(|lowered| lowered.session == name)
                        .find_map(|lowered| lowered.left_at(now));
                    match original {
                        Some(original) => {
                            if volume.SetMasterVolume(original, std::ptr::null()).is_ok() {
                                back += 1;
                                played.insert(name);
                            }
                        }
                        // As it was, or moved by hand since.
                        None => {
                            played.insert(name);
                        }
                    }
                }
            }
            let waiting = left
                .iter()
                .filter(|lowered| !played.contains(&lowered.session))
                .cloned()
                .collect();
            (back, waiting)
        }
    }

    impl Drop for AppVolumes {
        fn drop(&mut self) {
            self.set(1.0);
        }
    }

    /// Every running process's parent and program name, without ".exe".
    fn processes() -> HashMap<u32, (u32, String)> {
        let mut processes = HashMap::new();
        // SAFETY: a snapshot this function owns, and entries sized as asked.
        unsafe {
            let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
                return processes;
            };
            let mut entry = PROCESSENTRY32W {
                dwSize: size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            let mut found = Process32FirstW(snapshot, &mut entry).is_ok();
            while found {
                let length = entry.szExeFile.iter().position(|&unit| unit == 0);
                let name = String::from_utf16_lossy(&entry.szExeFile[..length.unwrap_or(260)]);
                let name = match name.len().checked_sub(4) {
                    // By byte, so a name ending in a wider character is
                    // left as it is rather than cut inside it.
                    Some(stem)
                        if name
                            .get(stem..)
                            .is_some_and(|end| end.eq_ignore_ascii_case(".exe")) =>
                    {
                        name[..stem].to_string()
                    }
                    _ => name,
                };
                processes.insert(entry.th32ProcessID, (entry.th32ParentProcessID, name));
                found = Process32NextW(snapshot, &mut entry).is_ok();
            }
            let _ = CloseHandle(snapshot);
        }
        processes
    }

    /// Passes on what the stream hears until `stop`.
    fn hear(
        source: u32,
        stream: &Stream,
        capture: &IAudioCaptureClient,
        heard: &mut dyn FnMut(Heard<'_>),
        stop: &AtomicBool,
    ) -> Result<()> {
        // For packets the engine hands over at an odd address, which it
        // shouldn't: a copy, grown to the packets it takes. Not the size of
        // the engine's buffer: a process loopback stream may say billions
        // of frames, which once asked for 33 GB and ended the worker.
        let mut unaligned: Vec<f32> = Vec::new();
        while !stop.load(Ordering::Relaxed) {
            // SAFETY: the event lives as long as the stream.
            let waited = unsafe { WaitForSingleObject(stream.event, STOP_CHECK_MS) };
            ensure!(
                waited == WAIT_OBJECT_0 || waited == WAIT_TIMEOUT,
                "the sound stopped"
            );
            loop {
                // SAFETY: an initialized, running client.
                if unsafe { capture.GetNextPacketSize() }? == 0 {
                    break;
                }
                let (mut data, mut count, mut flags) = (std::ptr::null_mut(), 0, 0);
                // SAFETY: the engine lends `count` frames of stereo floats
                // at `data` until ReleaseBuffer.
                unsafe {
                    capture.GetBuffer(&mut data, &mut count, &mut flags, None, None)?;
                    let length = count as usize * 2;
                    // Nothing playing: the mixer hears nothing rather than silence.
                    let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null();
                    // A packet holds a fraction of a second; one that says
                    // more is the engine's mistake, and passed over.
                    let believable = count <= RATE;
                    if !silent && length > 0 && believable {
                        let samples = data.cast::<f32>();
                        let samples: &[f32] = if samples.is_aligned() {
                            std::slice::from_raw_parts(samples, length)
                        } else {
                            if unaligned.len() < length {
                                unaligned.resize(length, 0.0);
                            }
                            let into = &mut unaligned[..length];
                            std::ptr::copy_nonoverlapping(
                                data,
                                into.as_mut_ptr().cast(),
                                size_of_val(into),
                            );
                            into
                        };
                        heard(Heard::Samples { source, samples });
                    }
                    capture.ReleaseBuffer(count)?;
                }
            }
        }
        Ok(())
    }

    /// Signals once Windows has made the loopback stream.
    #[implement(IActivateAudioInterfaceCompletionHandler)]
    struct Activated(mpsc::Sender<()>);

    impl IActivateAudioInterfaceCompletionHandler_Impl for Activated_Impl {
        fn ActivateCompleted(
            &self,
            _: Ref<'_, IActivateAudioInterfaceAsyncOperation>,
        ) -> windows::core::Result<()> {
            let _ = self.0.send(());
            Ok(())
        }
    }

    /// The process a window belongs to, by its handle.
    fn window_process(window: u64) -> Option<u32> {
        use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::GetWindowThreadProcessId};
        let mut process = 0u32;
        // SAFETY: a window handle libwebrtc listed; a closed one gives 0.
        unsafe { GetWindowThreadProcessId(HWND(window as usize as *mut _), Some(&mut process)) };
        (process != 0).then_some(process)
    }

    /// Whether `window` is of the BACKCORD this is, or that started this
    /// stream worker.
    pub fn own_window(window: u64) -> bool {
        window_process(window) == Some(backcord_process())
    }

    /// A loopback stream of `process` and the processes it started, when
    /// `include`; else of everything but them.
    fn activate(process: u32, include: bool) -> Result<IAudioClient> {
        let mut parameters = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                    TargetProcessId: process,
                    ProcessLoopbackMode: if include {
                        PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE
                    } else {
                        PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE
                    },
                },
            },
        };
        // Never cleared, which would free the parameters it points to.
        let variant = std::mem::ManuallyDrop::new(PROPVARIANT {
            Anonymous: PROPVARIANT_0 {
                Anonymous: std::mem::ManuallyDrop::new(PROPVARIANT_0_0 {
                    vt: VT_BLOB,
                    Anonymous: PROPVARIANT_0_0_0 {
                        blob: BLOB {
                            cbSize: size_of_val(&parameters) as u32,
                            pBlobData: (&raw mut parameters).cast(),
                        },
                    },
                    ..Default::default()
                }),
            },
        });
        let (done, activated) = mpsc::channel();
        let handler: IActivateAudioInterfaceCompletionHandler = Activated(done).into();
        // SAFETY: the parameters outlive the call, which copies them, and
        // the operation's result is read only once it completes.
        unsafe {
            let operation = ActivateAudioInterfaceAsync(
                VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
                &IAudioClient::IID,
                Some(&raw const *variant),
                &handler,
            )?;
            activated
                .recv_timeout(Duration::from_secs(5))
                .context("Windows didn't answer")?;
            let (mut result, mut client) = (HRESULT(0), None);
            operation.GetActivateResult(&mut result, &mut client)?;
            result.ok()?;
            Ok(client.context("no stream")?.cast()?)
        }
    }

    /// The process whose tree is BACKCORD's own: the BACKCORD that started this
    /// stream worker, or this process when it's BACKCORD itself.
    fn backcord_process() -> u32 {
        let own = std::process::id();
        // SAFETY: a snapshot this function owns, and entries sized as asked.
        let parent = unsafe {
            let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
                return own;
            };
            let find = |process: u32| {
                let mut entry = PROCESSENTRY32W {
                    dwSize: size_of::<PROCESSENTRY32W>() as u32,
                    ..Default::default()
                };
                let mut found = Process32FirstW(snapshot, &mut entry).is_ok();
                while found && entry.th32ProcessID != process {
                    found = Process32NextW(snapshot, &mut entry).is_ok();
                }
                found.then_some(entry)
            };
            let parent = find(own).and_then(|this| {
                let parent = find(this.th32ParentProcessID)?;
                let name = |entry: &PROCESSENTRY32W| {
                    let length = entry.szExeFile.iter().position(|&unit| unit == 0);
                    String::from_utf16_lossy(&entry.szExeFile[..length.unwrap_or(260)])
                        .to_lowercase()
                };
                (name(&parent) == name(&this)).then_some(parent.th32ProcessID)
            });
            let _ = CloseHandle(snapshot);
            parent
        };
        parent.unwrap_or(own)
    }

    #[cfg(test)]
    mod again_tests {
        use super::*;

        #[test]
        fn a_sound_heard_for_a_while_comes_back_as_soon_as_the_first_time() {
            let now = std::time::Instant::now();
            assert_eq!(again_after(None, now), AGAIN_FIRST);
            // It fails as it's tried.
            assert_eq!(again_after(Some((now, AGAIN_FIRST)), now), AGAIN_FIRST * 2);
            assert_eq!(again_after(Some((now, AGAIN_MOST)), now), AGAIN_MOST);
            // Heard for a few minutes, then the speakers change.
            let later = now + AGAIN_MOST * 3;
            assert_eq!(again_after(Some((now, AGAIN_MOST)), later), AGAIN_FIRST);
        }
    }
}

/// How long `frames` at `rate` play; none at a rate of none, which a
/// device that reports no format would give (and `Duration::from_secs_f64`
/// panics on what dividing by it makes).
fn seconds(frames: u32, rate: u32) -> Duration {
    Duration::from_secs_f64(f64::from(frames) / f64::from(rate.max(1)))
}
