//! BACKCORD's own sound on this machine, outside LiveKit's calls: Discord voice,
//! the input meter, ringing, BACKCORD's sounds, and a stream's or a video's sound.
//! A device is named by its id from [`crate::voice::State`], as LiveKit lists
//! it, and `None` is the system's default. Streams block on the caller's own
//! thread: [`Input::read`] waits for the microphone, and [`Output::write`] for
//! room in the speakers' queue. Samples go to the system as they are, with no
//! copy of their own.
//!
//! Linux goes through PulseAudio, or PipeWire's PulseAudio server, and
//! Windows through WASAPI. Other systems have no sound here yet. Tests use
//! no device at all; see [`silence_audio`].

use std::{
    marker::PhantomData,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
#[cfg(feature = "discord")]
use std::{sync::Arc, thread::JoinHandle};

use anyhow::Result;

#[cfg(target_os = "linux")]
mod pulse;
#[cfg(target_os = "linux")]
use pulse as platform;

#[cfg(target_os = "windows")]
mod wasapi;
#[cfg(target_os = "windows")]
use wasapi as platform;

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
mod unsupported;
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
use unsupported as platform;

mod silent;

/// Whether streams are kept off the system's devices; see
/// [`silence_audio`]. The core's own tests start so.
static SILENCED: AtomicBool = AtomicBool::new(cfg!(test));

/// The variable a test run sets to use the system's devices after all, as
/// the ignored device tests do, with `PULSE_SERVER` naming a private
/// PulseAudio of null sinks so nothing reaches real speakers.
const TEST_AUDIO: &str = "BACKCORD_TEST_AUDIO";

/// From now on, every stream this process opens is a silent stand-in that
/// takes and gives samples at a device's pace: nothing is heard, the
/// microphone isn't recorded, and other applications aren't listened to,
/// unless [`TEST_AUDIO`] is set. The window's tests call it as they make
/// its state, so no test reaches the speakers it runs beside.
pub fn silence_audio() {
    SILENCED.store(true, Ordering::Relaxed);
}

pub(crate) fn devices() -> bool {
    static ASKED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    !SILENCED.load(Ordering::Relaxed)
        || *ASKED.get_or_init(|| std::env::var_os(TEST_AUDIO).is_some())
}

/// The device's endpoint, as [`lasting`] follows it; none while silent.
#[cfg(feature = "discord")]
fn endpoint(device: Option<&str>, output: bool) -> String {
    if devices() {
        platform::endpoint(device, output)
    } else {
        String::new()
    }
}

#[cfg(feature = "discord")]
mod lasting;
#[cfg(feature = "discord")]
pub use lasting::{LastingInput, LastingOutput};

/// Raises the calling thread to the priority audio threads run at, so a
/// busy machine, such as one running a game, doesn't hold up what plays:
/// MMCSS's "Pro Audio" task on Windows, which Discord's and browsers' audio
/// threads take, and real-time scheduling on Linux where the user's limits
/// allow it. Otherwise the thread carries on as it was. It lasts until the
/// thread ends.
///
/// `thread` names it for the log, which says at info level whether it was
/// raised, and for [`NO_PRIORITY`], which leaves it at normal priority.
#[cfg_attr(
    not(feature = "discord"),
    allow(dead_code, reason = "only Discord uses it")
)]
pub fn raise_thread_priority(thread: &str) {
    raise(thread, Priority::Playback);
}

/// Raises the calling thread as [`raise_thread_priority`] does, a step below
/// the threads that play, for a microphone's thread and its processing:
/// MMCSS's "Audio" task on Windows. Above every ordinary thread, such as
/// a game's or a stream's encoder, it doesn't hold up what plays.
/// [`NO_PRIORITY`] knows it as `microphone`.
#[cfg(feature = "discord")]
pub fn raise_capture_priority() {
    raise("microphone", Priority::Capture);
}

#[cfg_attr(
    not(feature = "discord"),
    allow(dead_code, reason = "only Discord uses it")
)]
fn raise(thread: &str, priority: Priority) {
    if priority_off(std::env::var(NO_PRIORITY).ok().as_deref(), thread) {
        tracing::info!(
            thread,
            "an audio thread stays at normal priority, as {NO_PRIORITY} says"
        );
        return;
    }
    match platform::raise_priority(priority) {
        Ok(how) => tracing::info!(thread, how, "an audio thread raised its priority"),
        Err(error) => tracing::info!(thread, %error, "an audio thread stays at normal priority"),
    }
}

/// Which audio threads a thread joins in priority.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(
    not(feature = "discord"),
    allow(dead_code, reason = "only Discord uses it")
)]
enum Priority {
    /// Threads that play: a call's and the speakers'.
    Playback,
    /// A microphone's.
    Capture,
}

/// Leaves audio threads at normal priority, to tell whether raising them is
/// what goes wrong on a machine: `1` or `all` for every one, or a list of
/// them, such as `call,speakers,microphone`.
#[cfg_attr(
    not(feature = "discord"),
    allow(dead_code, reason = "only Discord uses it")
)]
pub const NO_PRIORITY: &str = "BACKCORD_VOICE_NO_PRIORITY";

/// Whether [`NO_PRIORITY`]'s value leaves `thread` at normal priority.
#[cfg_attr(
    not(feature = "discord"),
    allow(dead_code, reason = "only Discord uses it")
)]
fn priority_off(value: Option<&str>, thread: &str) -> bool {
    match value.map(str::trim) {
        None | Some("" | "0") => false,
        Some("1" | "all") => true,
        Some(list) => list.split(',').any(|name| name.trim() == thread),
    }
}

/// Keeps the whole process running at full speed while held, as a call
/// needs with its window in the background: on Windows the process opts
/// out of power throttling (EcoQoS), which Windows 11 may otherwise give a
/// process that isn't in front, putting its threads on efficient
/// cores at a low clock, and Windows' timer wakes it every millisecond
/// rather than every 15.6, minimized or not. Elsewhere it changes nothing.
/// Holds nest; the last one dropped gives the system its default back,
/// unless the window shows ([`window_shown`]).
#[cfg(feature = "discord")]
pub struct FullSpeed(());

#[cfg(feature = "discord")]
static FULL_SPEED: std::sync::Mutex<Speed> = std::sync::Mutex::new(Speed {
    holds: 0,
    shown: false,
});

/// Who needs the full speed.
#[cfg(feature = "discord")]
struct Speed {
    holds: usize,
    shown: bool,
}

#[cfg(feature = "discord")]
impl Speed {
    /// Makes a change, telling the system what it changes.
    fn change(change: impl FnOnce(&mut Self)) {
        let mut speed = FULL_SPEED
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let state = |speed: &Self| (speed.holds > 0 || speed.shown, speed.holds > 0);
        let (full, fine) = state(&speed);
        change(&mut speed);
        let now = state(&speed);
        if now.0 != full {
            platform::full_speed(now.0);
        }
        if now.1 != fine {
            platform::fine_timer(now.1);
        }
    }
}

/// Whether the window shows, in front or not: Windows then doesn't
/// throttle the process, so a list scrolled beside the program in use
/// moves as smoothly as in front. The finer timer stays a call's.
#[cfg(feature = "discord")]
pub fn window_shown(shown: bool) {
    Speed::change(|speed| speed.shown = shown);
}

#[cfg(feature = "discord")]
impl FullSpeed {
    pub fn hold() -> Self {
        Speed::change(|speed| speed.holds += 1);
        Self(())
    }
}

#[cfg(feature = "discord")]
impl Drop for FullSpeed {
    fn drop(&mut self) {
        Speed::change(|speed| speed.holds -= 1);
    }
}

static WINDOWS_EFFECTS: AtomicBool = AtomicBool::new(false);

/// Lets Windows run its microphone effects, a driver's noise suppression or
/// beamforming, on microphones that open from now on, and on a call's within
/// a couple of seconds. Off, microphones open in raw mode, which skips them,
/// where the device offers it. Elsewhere it changes nothing.
pub fn set_windows_effects(on: bool) {
    WINDOWS_EFFECTS.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The times the speakers' queue ran dry while playing, and the microphone
/// lost audio before it was read, since BACKCORD started; only where the
/// sound system says (Windows' WASAPI).
pub fn glitches() -> Option<(u64, u64)> {
    cfg!(windows).then(|| {
        (
            UNDERRUNS.load(std::sync::atomic::Ordering::Relaxed),
            OVERRUNS.load(std::sync::atomic::Ordering::Relaxed),
        )
    })
}

/// How one of BACKCORD's sound streams finds its device, where the sound
/// system says (Windows' WASAPI): whether it plays, how often it opened
/// (more than once when it opened again, as on another device or after the
/// device went away), the rate the device's session runs at, the engine's
/// buffer and its own latency, and how long after the last opening the
/// device first asked for sound or gave some.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Health {
    pub output: bool,
    pub opens: u64,
    pub rate: u32,
    pub buffer_ms: u32,
    pub latency_ms: u32,
    pub first_ms: Option<u32>,
}

type Healths = std::collections::BTreeMap<&'static str, Health>;
static HEALTH: std::sync::LazyLock<std::sync::Mutex<Healths>> =
    std::sync::LazyLock::new(Default::default);

fn healths() -> std::sync::MutexGuard<'static, Healths> {
    HEALTH
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Stream `name` opened on a device running at `rate`, with the engine's
/// buffer and latency.
#[cfg_attr(
    not(any(windows, test)),
    expect(dead_code, reason = "only WASAPI says these")
)]
pub(crate) fn opened(name: &'static str, output: bool, rate: u32, buffer_ms: u32, latency_ms: u32) {
    backcord_discord::devtools::event(
        backcord_discord::devtools::Kind::Event,
        "audio_device_opened",
        "Audio",
        &[
            ("stream", name.to_owned()),
            (
                "direction",
                if output { "output" } else { "input" }.to_owned(),
            ),
            ("rate", rate.to_string()),
            ("buffer_ms", buffer_ms.to_string()),
            ("latency_ms", latency_ms.to_string()),
        ],
    );
    let mut healths = healths();
    let health = healths.entry(name).or_default();
    *health = Health {
        output,
        opens: health.opens + 1,
        rate,
        buffer_ms,
        latency_ms,
        first_ms: None,
    };
}

/// Stream `name`'s device first asked for sound, or gave some, `after`
/// it opened.
#[cfg_attr(
    not(any(windows, test)),
    expect(dead_code, reason = "only WASAPI says these")
)]
pub(crate) fn first(name: &'static str, after: std::time::Duration) {
    if let Some(health) = healths().get_mut(name) {
        health.first_ms.get_or_insert(after.as_millis() as u32);
    }
}

/// Each sound stream's device health, by the stream's name.
pub fn health() -> Vec<(&'static str, Health)> {
    healths()
        .iter()
        .map(|(name, health)| (*name, health.clone()))
        .collect()
}

static UNDERRUNS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static OVERRUNS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Whether Windows' microphone effects are let run ([`set_windows_effects`]).
pub fn windows_effects() -> bool {
    WINDOWS_EFFECTS.load(std::sync::atomic::Ordering::Relaxed)
}

/// A sound device as the system lists it, for noticing one plugged in
/// ([`watch_devices`]): its id as [`crate::voice::Device`]'s, its name,
/// and the hardware it belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub id: String,
    pub name: String,
    /// What a headset's microphone and its speakers share: on Windows
    /// their sound card's name, on Linux PulseAudio's card, by its index.
    pub card: Option<String>,
    /// The hardware's own name, where the system says it (Windows' sound
    /// card's, "Arctis 7"), which its microphone and speakers share.
    pub hardware: Option<String>,
    /// A Bluetooth headset's microphone: while it records, the system puts
    /// the whole headset in its hands-free mode, and what it plays drops to
    /// call quality. Said of microphones only.
    pub hands_free: bool,
}

/// The system's connected microphones and speakers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Endpoints {
    pub microphones: Vec<Endpoint>,
    pub speakers: Vec<Endpoint>,
    /// The id of the microphone a call with none chosen opens, where the
    /// system says it (Windows).
    pub default_microphone: Option<String>,
}

/// Whether `bus`, what the system says a sound device hangs from, is
/// Bluetooth's hands-free profile: on Windows its device enumerator's name,
/// where Bluetooth's music profile has another, on Linux PulseAudio's
/// `device.bus`, whose Bluetooth microphones are all hands-free ones.
#[cfg_attr(
    not(any(windows, target_os = "linux", test)),
    allow(dead_code, reason = "no sound devices are listed elsewhere")
)]
fn is_hands_free(bus: &str) -> bool {
    bus.eq_ignore_ascii_case(if cfg!(windows) {
        "BTHHFENUM"
    } else {
        "bluetooth"
    })
}

/// How often the devices are listed where the system doesn't say they
/// changed (Linux).
const LOOK_EVERY: Duration = Duration::from_secs(3);
/// How long after Windows says a device changed it's listed: a device
/// plugged in comes with several notices, its endpoints a moment apart.
const SETTLE: Duration = Duration::from_secs(1);

/// Lists the system's microphones and speakers on a thread of its own,
/// handing `found` the list at once and again each time it changes, until
/// `found` says to stop. Windows says when a device comes or goes
/// (`IMMNotificationClient`); PulseAudio's devices are listed every few
/// seconds. Tests list nothing.
pub fn watch_devices(mut found: impl FnMut(Endpoints) -> bool + Send + 'static) {
    if !AVAILABLE || !devices() {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("backcord-devices".into())
        .spawn(move || {
            let (changed, changes) = std::sync::mpsc::channel();
            let watch = platform::watch_devices(changed);
            if let Err(error) = &watch {
                tracing::debug!(%error, "sound devices are listed every few seconds");
            }
            let mut last: Option<Endpoints> = None;
            loop {
                match platform::list_endpoints() {
                    Ok(listed) if last.as_ref() != Some(&listed) => {
                        last = Some(listed.clone());
                        if !found(listed) {
                            return;
                        }
                    }
                    Ok(_) => {}
                    Err(error) => tracing::debug!(%error, "could not list the sound devices"),
                }
                if watch.is_ok() {
                    if changes.recv().is_err() {
                        return;
                    }
                    std::thread::sleep(SETTLE);
                    while changes.try_recv().is_ok() {}
                } else {
                    std::thread::sleep(LOOK_EVERY);
                }
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "could not watch the sound devices");
    }
}

/// Why the system gives nothing from a microphone, where it says
/// (Windows): muted, or its volume at zero, in its sound settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemMute {
    Muted,
    ZeroVolume,
}

/// Whether the system mutes `microphone` (a device id, or the default for
/// `None`), or has its volume at zero; none where it doesn't say, and in
/// tests.
#[cfg_attr(
    not(feature = "discord"),
    allow(dead_code, reason = "only Discord's mic test asks")
)]
pub fn system_mute(microphone: Option<&str>) -> Option<SystemMute> {
    if devices() {
        platform::system_mute(microphone)
    } else {
        None
    }
}

/// The names of the default microphone and speakers now, on Windows, whose
/// device lists don't say which they are; none elsewhere, and in tests.
pub(crate) fn default_names() -> (Option<String>, Option<String>) {
    #[cfg(target_os = "windows")]
    if devices() {
        return platform::default_names();
    }
    (None, None)
}

/// Whether this system has sound here.
pub const AVAILABLE: bool = cfg!(any(target_os = "linux", target_os = "windows"));

/// The rate every stream runs at, unless it asks for another.
pub const RATE: u32 = 48_000;

/// A sample a stream carries: 16-bit integers or 32-bit floats, in the
/// machine's own byte order.
pub trait Sample: Copy + Default + Send + 'static {
    #[doc(hidden)]
    const FLOAT: bool;
}

impl Sample for i16 {
    const FLOAT: bool = false;
}

impl Sample for f32 {
    const FLOAT: bool = true;
}

/// What a stream carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Format {
    pub rate: u32,
    pub channels: u16,
    pub float: bool,
}

impl Format {
    fn of<S: Sample>(rate: u32, channels: u16) -> Self {
        Self {
            rate,
            channels,
            float: S::FLOAT,
        }
    }

    pub fn frame_bytes(self) -> usize {
        usize::from(self.channels) * if self.float { 4 } else { 2 }
    }

    /// The bytes `duration` of this takes.
    pub fn bytes(self, duration: Duration) -> usize {
        (u128::from(self.rate) * duration.as_micros() / 1_000_000) as usize * self.frame_bytes()
    }
}

/// Samples as the bytes they're made of.
fn bytes<S: Sample>(samples: &[S]) -> &[u8] {
    // SAFETY: i16 and f32 have no padding and any alignment suits u8.
    unsafe { std::slice::from_raw_parts(samples.as_ptr().cast(), size_of_val(samples)) }
}

fn bytes_mut<S: Sample>(samples: &mut [S]) -> &mut [u8] {
    // SAFETY: as above, and every bit pattern is a valid i16 or f32.
    unsafe { std::slice::from_raw_parts_mut(samples.as_mut_ptr().cast(), size_of_val(samples)) }
}

/// Speakers BACKCORD plays to, until dropped.
pub struct Output<S: Sample> {
    stream: OutputStream,
    _samples: PhantomData<S>,
}

enum OutputStream {
    Device(platform::Output),
    Silent(silent::Output),
}

impl<S: Sample> Output<S> {
    /// Opens `speaker` for `channels` at `rate`. The system lists the stream
    /// as `name`. Writing waits once about `queue` is waiting to play, or
    /// what the system chooses for none.
    pub fn open(
        speaker: Option<&str>,
        name: &'static str,
        rate: u32,
        channels: u16,
        queue: Option<Duration>,
    ) -> Result<Self> {
        let format = Format::of::<S>(rate, channels);
        let stream = if devices() {
            OutputStream::Device(platform::Output::open(speaker, name, format, queue)?)
        } else {
            OutputStream::Silent(silent::Output::open(format, queue))
        };
        Ok(Self {
            stream,
            _samples: PhantomData,
        })
    }

    /// As [`Output::open`], but speakers that are gone or won't open give way
    /// to the default ones.
    pub fn open_or_default(
        speaker: Option<&str>,
        name: &'static str,
        rate: u32,
        channels: u16,
        queue: Option<Duration>,
    ) -> Result<Self> {
        match Self::open(speaker, name, rate, channels, queue) {
            Err(error) if speaker.is_some() => {
                tracing::warn!(
                    error = format!("{error:#}"),
                    stream = name,
                    "playing on the default speakers"
                );
                Self::open(None, name, rate, channels, queue)
            }
            opened => opened,
        }
    }

    /// Queues interleaved samples to play, waiting while the queue is full.
    pub fn write(&mut self, samples: &[S]) -> Result<()> {
        match &mut self.stream {
            OutputStream::Device(stream) => stream.write(bytes(samples)),
            OutputStream::Silent(stream) => {
                stream.write(bytes(samples));
                Ok(())
            }
        }
    }

    /// Waits until everything queued has played.
    pub fn drain(&mut self) -> Result<()> {
        match &mut self.stream {
            OutputStream::Device(stream) => stream.drain(),
            OutputStream::Silent(stream) => {
                stream.drain();
                Ok(())
            }
        }
    }

    /// Drops everything queued and not yet played.
    #[cfg_attr(
        not(feature = "discord"),
        allow(dead_code, reason = "only Discord uses it")
    )]
    pub fn flush(&mut self) {
        match &mut self.stream {
            OutputStream::Device(stream) => stream.flush(),
            OutputStream::Silent(stream) => stream.flush(),
        }
    }

    /// Stops playing silence while nothing is written, what's queued kept.
    #[cfg(windows)]
    #[cfg_attr(
        not(feature = "discord"),
        allow(dead_code, reason = "only Discord uses it")
    )]
    pub fn rest(&mut self) {
        match &mut self.stream {
            OutputStream::Device(stream) => stream.rest(),
            OutputStream::Silent(_) => {}
        }
    }

    /// How long until what's written now is heard.
    #[cfg_attr(
        not(feature = "discord"),
        allow(dead_code, reason = "only Discord uses it")
    )]
    pub fn latency(&self) -> Duration {
        match &self.stream {
            OutputStream::Device(stream) => stream.latency(),
            OutputStream::Silent(stream) => stream.latency(),
        }
    }
}

/// A microphone BACKCORD records, until dropped.
pub struct Input<S: Sample> {
    stream: InputStream,
    _samples: PhantomData<S>,
}

enum InputStream {
    Device(platform::Input),
    Silent(silent::Input),
}

impl<S: Sample> Input<S> {
    /// Opens `microphone` for `channels` at `rate`, delivering about
    /// `fragment` at a time. The system lists the stream as `name`.
    pub fn open(
        microphone: Option<&str>,
        name: &'static str,
        rate: u32,
        channels: u16,
        fragment: Duration,
    ) -> Result<Self> {
        let format = Format::of::<S>(rate, channels);
        let stream = if devices() {
            InputStream::Device(platform::Input::open(microphone, name, format, fragment)?)
        } else {
            InputStream::Silent(silent::Input::open(format))
        };
        Ok(Self {
            stream,
            _samples: PhantomData,
        })
    }

    /// Fills `samples` with what the microphone hears next, interleaved,
    /// waiting for it.
    pub fn read(&mut self, samples: &mut [S]) -> Result<()> {
        match &mut self.stream {
            InputStream::Device(stream) => stream.read(bytes_mut(samples)),
            InputStream::Silent(stream) => {
                stream.read(bytes_mut(samples));
                Ok(())
            }
        }
    }
}

/// What [`others`] hears from the other applications playing.
#[cfg(feature = "discord")]
pub enum Heard<'a> {
    /// An application started playing, from this process when the system says.
    Started {
        source: u32,
        process: Option<u32>,
    },
    /// Interleaved stereo at [`RATE`] from one.
    Samples {
        source: u32,
        samples: &'a [f32],
    },
    Stopped {
        source: u32,
    },
}

/// Hears what every other application plays, at [`RATE`] in stereo, on a
/// thread of its own until `stop`. BACKCORD's own processes are left out. On
/// Linux each application comes on its own, and those whose name or program
/// `skip` picks are left out too; Windows mixes them all into one. With a
/// `window` shared (its handle, on Windows), only the application it
/// belongs to is heard, with the processes it started, as a browser plays
/// from one of its own.
/// Returns once it hears, or with why it can't.
#[cfg(feature = "discord")]
pub fn others(
    skip: fn(&str) -> bool,
    window: Option<u64>,
    heard: impl FnMut(Heard<'_>) + Send + 'static,
    stop: Arc<AtomicBool>,
) -> Result<JoinHandle<()>> {
    if !devices() {
        anyhow::bail!("BACKCORD hears no other applications in tests");
    }
    platform::others(skip, window, Box::new(heard), stop)
}

#[cfg(feature = "discord")]
type Hear = Box<dyn FnMut(Heard<'_>) + Send>;

/// The frames of silence that go before the `coming` ones once speakers that
/// keep `queue` queued ran dry, so as much waits again as when they started.
/// Playing on with what comes alone, each frame a moment late would be
/// heard as a crackle from then on.
#[cfg(any(windows, test))]
fn cushion(queue: u32, coming: u32) -> u32 {
    queue.saturating_sub(coming)
}

#[cfg(all(feature = "discord", windows))]
pub(crate) use platform::{AppVolumes, own_window};

/// Whether BACKCORD itself has this window; known on Windows alone, where a
/// shared window's sound is its application's.
#[cfg(all(feature = "discord", not(windows)))]
pub(crate) fn own_window(_: u64) -> bool {
    false
}

/// The programs playing sound now, by name, BACKCORD's own left out; none
/// where the system doesn't say (Linux lists them as a stream starts).
#[cfg(feature = "discord")]
pub fn playing_apps() -> Vec<String> {
    if !devices() {
        return Vec::new();
    }
    #[cfg(target_os = "windows")]
    return platform::playing_apps();
    #[cfg(not(target_os = "windows"))]
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_headsets_hands_free_side_is_hands_free() {
        let (headset, others) = if cfg!(windows) {
            ("BTHHFENUM", ["BTHENUM", "USB", "HDAUDIO"])
        } else {
            ("bluetooth", ["usb", "pci", ""])
        };
        assert!(is_hands_free(headset));
        assert!(!others.into_iter().any(is_hands_free));
    }

    #[test]
    fn a_streams_health_counts_its_openings_and_first_sound() {
        opened("health-test", false, 44_100, 30, 10);
        first("health-test", std::time::Duration::from_millis(15));
        first("health-test", std::time::Duration::from_millis(99));
        opened("health-test", false, 48_000, 30, 10);
        let health = health()
            .into_iter()
            .find(|(name, _)| *name == "health-test")
            .map(|(_, health)| health)
            .expect("kept");
        assert_eq!(
            (health.opens, health.rate, health.first_ms),
            (2, 48_000, None)
        );
        first("health-test", std::time::Duration::from_millis(7));
        let first_ms = health_of("health-test").and_then(|health| health.first_ms);
        assert_eq!(first_ms, Some(7), "the first after the last opening");
    }

    fn health_of(name: &str) -> Option<Health> {
        health()
            .into_iter()
            .find(|(named, _)| *named == name)
            .map(|(_, health)| health)
    }

    /// A call's speakers keep 60 ms, and its frames are 20 ms: undeafened,
    /// the first of them alone would leave nothing for a late second.
    #[test]
    fn speakers_that_ran_dry_get_their_cushion_back() {
        assert_eq!(cushion(2880, 960) + 960, 2880);
        // As much sound as they keep, or more, needs none.
        assert_eq!(cushion(2880, 2880), 0);
        assert_eq!(cushion(2880, 48_000), 0);
    }

    #[test]
    fn the_priority_switch_names_threads() {
        for unset in [None, Some(""), Some("0")] {
            assert!(!priority_off(unset, "call"));
        }
        assert!(priority_off(Some("1"), "speakers"));
        assert!(priority_off(Some("all"), "call"));
        assert!(priority_off(Some("call"), "call"));
        assert!(!priority_off(Some("call"), "speakers"));
        assert!(priority_off(Some("call, speakers"), "speakers"));
    }

    #[test]
    fn formats_count_their_bytes() {
        let stereo = Format::of::<i16>(RATE, 2);
        assert_eq!(stereo.frame_bytes(), 4);
        assert_eq!(stereo.bytes(Duration::from_millis(60)), 11_520);
        let video = Format::of::<f32>(RATE, 2);
        assert_eq!(video.bytes(Duration::from_millis(100)), 38_400);
        let meter = Format::of::<i16>(16_000, 1);
        assert_eq!(meter.bytes(Duration::from_millis(20)), 640);
    }

    /// Plays a tone on the default speakers and hears it on the default
    /// microphone, which must be what the speakers play, as on a private
    /// PulseAudio whose only devices are null sinks.
    #[test]
    #[ignore = "needs BACKCORD_TEST_AUDIO and a sound server whose default input hears its default output"]
    fn hears_what_it_plays() {
        let block = RATE as usize / 100;
        let mut input =
            Input::<i16>::open(None, "Test input", RATE, 1, Duration::from_millis(10)).unwrap();
        // Hearing first, so the tone's start isn't lost to the input starting.
        let mut heard = vec![0i16; RATE as usize * 2];
        for chunk in heard[..RATE as usize * 3 / 10].chunks_mut(block) {
            input.read(chunk).unwrap();
        }
        let playing = std::thread::spawn(play_tone);
        for chunk in heard.chunks_mut(block) {
            input.read(chunk).unwrap();
        }
        playing.join().unwrap();
        let peak = heard
            .iter()
            .map(|sample| sample.unsigned_abs())
            .max()
            .unwrap();
        // A second of a 440 Hz tone crosses zero 880 times; silence doesn't.
        let crossings = heard
            .windows(2)
            .filter(|pair| (pair[0] < 0) != (pair[1] < 0))
            .count();
        let loud = |sample: &i16| sample.unsigned_abs() > 1000;
        let at = |index: Option<usize>| index.map(|index| index as f32 / RATE as f32);
        let (first, last) = (heard.iter().position(loud), heard.iter().rposition(loud));
        eprintln!(
            "peak {peak}, {crossings} zero crossings, heard from {:?} s to {:?} s",
            at(first),
            at(last)
        );
        assert!(peak > 6000, "heard too little: peak {peak}");
        assert!(
            (800..960).contains(&crossings),
            "not all of the tone: {crossings} crossings"
        );
    }

    /// Opens every microphone and speaker LiveKit lists by its id, and
    /// reads and writes a little on each.
    #[test]
    #[ignore = "needs BACKCORD_TEST_AUDIO and sound devices"]
    fn opens_every_listed_device() {
        let crate::voice::Devices {
            microphones,
            speakers,
            ..
        } = crate::voice::list_devices().unwrap();
        assert!(
            !microphones.is_empty() && !speakers.is_empty(),
            "no devices"
        );
        for microphone in &microphones {
            eprintln!("microphone {:?}: {}", microphone.name, microphone.id);
            let mut input = Input::<i16>::open(
                Some(&microphone.id),
                "Test input",
                RATE,
                1,
                Duration::from_millis(10),
            )
            .unwrap();
            input.read(&mut [0; RATE as usize / 100]).unwrap();
        }
        for speaker in &speakers {
            eprintln!("speakers {:?}: {}", speaker.name, speaker.id);
            let mut output = Output::<i16>::open(
                Some(&speaker.id),
                "Test silence",
                RATE,
                2,
                Some(Duration::from_millis(60)),
            )
            .unwrap();
            output.write(&[0; RATE as usize / 10 * 2]).unwrap();
            output.drain().unwrap();
        }
        let gone = if cfg!(windows) {
            "{0.0.0.00000000}.{00000000-0000-0000-0000-000000000000}"
        } else {
            "name:Unplugged speakers"
        };
        assert!(Output::<i16>::open(Some(gone), "Test", RATE, 2, None).is_err());
    }

    fn tone(at: usize) -> f32 {
        0.25 * (at as f32 * 440.0 * std::f32::consts::TAU / RATE as f32).sin()
    }

    /// Plays a second of a 440 Hz tone on the default speakers.
    fn play_tone() {
        let mut output =
            Output::<f32>::open(None, "Test tone", RATE, 2, Some(Duration::from_millis(60)))
                .unwrap();
        let mut frame = [0f32; RATE as usize / 50 * 2];
        for start in (0..RATE as usize).step_by(frame.len() / 2) {
            for (at, pair) in frame.chunks_exact_mut(2).enumerate() {
                pair.fill(tone(start + at));
            }
            output.write(&frame).unwrap();
        }
        output.drain().unwrap();
    }

    /// For [`hears_other_applications`], from another process.
    #[test]
    #[ignore = "plays a tone"]
    fn plays_a_tone() {
        play_tone();
    }

    /// Hears a tone another process plays, and not one this process plays.
    #[cfg(feature = "discord")]
    #[test]
    #[ignore = "needs BACKCORD_TEST_AUDIO and a sound server that hears other applications"]
    fn hears_other_applications() {
        use std::sync::{Mutex, atomic::Ordering};

        let heard = Arc::new(Mutex::new(Vec::<f32>::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let into = heard.clone();
        let hearing = others(
            |_| false,
            None,
            move |heard| {
                if let Heard::Samples { samples, .. } = heard {
                    into.lock().unwrap().extend_from_slice(samples);
                }
            },
            stop.clone(),
        )
        .unwrap();
        let loudest = |heard: &[f32]| {
            heard
                .iter()
                .fold(0f32, |peak, sample| peak.max(sample.abs()))
        };
        play_tone();
        std::thread::sleep(Duration::from_millis(300));
        let own = loudest(&std::mem::take(&mut *heard.lock().unwrap()));
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "audio_io::tests::plays_a_tone",
                "--exact",
                "--ignored",
                "--quiet",
            ])
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(child.success());
        std::thread::sleep(Duration::from_millis(300));
        stop.store(true, Ordering::Relaxed);
        hearing.join().unwrap();
        let other = heard.lock().unwrap().clone();
        let crossings = other
            .chunks_exact(2)
            .map(|pair| pair[0])
            .collect::<Vec<_>>()
            .windows(2)
            .filter(|pair| (pair[0] < 0.0) != (pair[1] < 0.0))
            .count();
        eprintln!(
            "own tone peak {own}, other's peak {}, {crossings} crossings in {} frames",
            loudest(&other),
            other.len() / 2
        );
        assert!(own < 0.01, "heard its own tone");
        assert!(loudest(&other) > 0.2, "didn't hear the other's tone");
        assert!((800..960).contains(&crossings), "not all of the tone");
    }

    #[test]
    fn samples_are_their_bytes() {
        let samples = [1i16, -2];
        assert_eq!(
            bytes(&samples),
            [1i16.to_ne_bytes(), (-2i16).to_ne_bytes()].concat()
        );
        let mut floats = [0f32; 2];
        bytes_mut(&mut floats)[..4].copy_from_slice(&0.5f32.to_ne_bytes());
        assert_eq!(floats, [0.5, 0.0]);
    }
}
