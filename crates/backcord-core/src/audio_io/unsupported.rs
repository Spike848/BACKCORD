//! Systems BACKCORD has no sound backend for yet.

use std::time::Duration;

use anyhow::{Result, bail};

use super::Format;

const UNSUPPORTED: &str = "BACKCORD has no sound on this system yet.";

#[cfg_attr(not(feature = "discord"), allow(dead_code))]
pub fn raise_priority(_: super::Priority) -> Result<&'static str, String> {
    Err(UNSUPPORTED.to_owned())
}

#[cfg(feature = "discord")]
pub fn full_speed(_: bool) {}

#[cfg(feature = "discord")]
pub fn fine_timer(_: bool) {}

pub struct Output;

impl Output {
    pub fn open(_: Option<&str>, _: &'static str, _: Format, _: Option<Duration>) -> Result<Self> {
        bail!(UNSUPPORTED)
    }

    pub fn write(&mut self, _: &[u8]) -> Result<()> {
        bail!(UNSUPPORTED)
    }

    pub fn drain(&mut self) -> Result<()> {
        bail!(UNSUPPORTED)
    }

    pub fn flush(&mut self) {}

    pub fn latency(&self) -> Duration {
        Duration::ZERO
    }
}

pub struct Input;

impl Input {
    pub fn open(_: Option<&str>, _: &'static str, _: Format, _: Duration) -> Result<Self> {
        bail!(UNSUPPORTED)
    }

    pub fn read(&mut self, _: &mut [u8]) -> Result<()> {
        bail!(UNSUPPORTED)
    }
}

pub fn list_endpoints() -> Result<super::Endpoints> {
    bail!(UNSUPPORTED)
}

pub fn watch_devices(_: std::sync::mpsc::Sender<()>) -> Result<()> {
    bail!(UNSUPPORTED)
}

pub fn system_mute(_: Option<&str>) -> Option<super::SystemMute> {
    None
}

#[cfg(feature = "discord")]
pub fn endpoint(_: Option<&str>, _: bool) -> String {
    String::new()
}

#[cfg(feature = "discord")]
pub fn others(
    _: fn(&str) -> bool,
    _: Option<u64>,
    _: super::Hear,
    _: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> Result<std::thread::JoinHandle<()>> {
    bail!("BACKCORD shares sound on Linux only for now")
}
