//! Studio mode: the Discord microphone goes out at Opus's best: 320 kbit/s
//! unless another bit rate is chosen (1 to 510), complexity 10, fullband, in its music mode. Noise suppression and echo
//! reduction stay as chosen, so a noisy or echoey room can have studio mode
//! too; both off, the microphone goes out as it came, at its volume.

/// Turns studio mode on or off for every call; a call going on takes it at
/// its next block.
pub fn set(on: bool) {
    #[cfg(feature = "discord")]
    backcord_discord::opus::set_studio(on);
    ON.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn on() -> bool {
    ON.load(std::sync::atomic::Ordering::Relaxed)
}

static ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Studio mode's bit rate when none is chosen, in kbit/s.
pub const DEFAULT_KBPS: u16 = 320;
/// The most studio mode's bit rate goes to, in kbit/s: Discord's most.
pub const MOST_KBPS: u16 = 510;

/// Sets studio mode's bit rate, in kbit/s, held from 1 to [`MOST_KBPS`];
/// a call going on takes it at its next block.
pub fn set_bitrate(kbps: u16) {
    let kbps = kbps.clamp(1, MOST_KBPS);
    #[cfg(feature = "discord")]
    backcord_discord::opus::set_studio_bitrate(i32::from(kbps));
    KBPS.store(kbps, std::sync::atomic::Ordering::Relaxed);
}

/// Studio mode's bit rate, in kbit/s.
pub fn bitrate() -> u16 {
    KBPS.load(std::sync::atomic::Ordering::Relaxed)
}

static KBPS: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(DEFAULT_KBPS);
