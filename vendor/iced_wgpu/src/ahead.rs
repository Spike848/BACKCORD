//! BACKCORD port: Direct3D 12's part of the start, which needs no window:
//! the instance and its adapters. Finding them starts the driver, for a
//! tenth of a second or more; asked with [`start_ahead`], a thread does it
//! while the app reads its files and makes its window.

use std::sync::{Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// An instance of Direct3D 12 alone and every adapter it found.
pub(crate) struct Ready {
    pub(crate) instance: wgpu::Instance,
    pub(crate) adapters: Vec<wgpu::Adapter>,
    /// The device and pipelines of the adapter the window most likely draws
    /// with, when [`start_ahead`] made them.
    pub(crate) made: Option<crate::window::compositor::Made>,
}

/// What a window about to open takes.
enum Ahead {
    Looking(JoinHandle<Ready>),
    Found(Ready),
}

/// How far [`start_ahead`] has got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The adapters are found: the driver started.
    Found,
    /// The device is made.
    Device,
    /// All is done, the pipelines too.
    Ready,
}

static AHEAD: Mutex<Option<Ahead>> = Mutex::new(None);

/// How long [`wait_for_card`] waits between two looks: the first, then
/// twice as long each time, up to the last.
const FIRST_WAIT: Duration = Duration::from_millis(250);
const LAST_WAIT: Duration = Duration::from_secs(4);

/// Whether a window draws with Direct3D 12 alone when it's there: on
/// Windows, unless `WGPU_BACKEND` chose.
fn wanted() -> bool {
    cfg!(windows) && wgpu::Backends::from_env().is_none()
}

/// Looks for the adapters on a thread, for the window about to open, then
/// makes the device and compiles the pipelines there too: together most of
/// what the window waited for once it was made. Only for a start that opens
/// one: what's found is held until it does. `tell` is called on that thread
/// after each step. What an earlier call found, or still looks for, stays:
/// asked again, it starts nothing.
pub fn start_ahead(tell: fn(Step)) {
    if !wanted() || !crate::enabled::enabled() {
        return;
    }
    let mut ahead = AHEAD.lock().unwrap_or_else(PoisonError::into_inner);
    if ahead.is_some() {
        return;
    }
    let looking = std::thread::Builder::new()
        .name("backcord-gpu-start".to_owned())
        .spawn(move || {
            let mut ready = look();
            tell(Step::Found);
            ready.made = crate::window::compositor::make(&ready.adapters, tell);
            tell(Step::Ready);
            ready
        });
    *ahead = looking.ok().map(Ahead::Looking);
}

/// Lets go of what [`start_ahead`] found, or still looks for, when no window
/// opened after all: the device holds memory, and the driver. On a thread, as
/// it may have to wait for the look to end. Whether there was anything.
pub fn let_go_ahead() -> bool {
    let ahead = AHEAD.lock().unwrap_or_else(PoisonError::into_inner).take();
    let Some(ahead) = ahead else {
        return false;
    };
    // Should no thread start, what it was to drop goes here, or with the
    // thread that looks.
    let dropping = std::thread::Builder::new()
        .name("backcord-gpu-drop".to_owned())
        .spawn(move || match ahead {
            Ahead::Looking(looking) => drop(looking.join()),
            Ahead::Found(ready) => drop(ready),
        });
    if let Err(error) = dropping {
        log::debug!("the graphics made ahead go at once: {error}");
    }
    true
}

/// After the device was lost and every window closed: waits, for `within`
/// at most, until a graphics card is there again, and keeps it for the
/// window about to open. A driver being updated leaves only WARP for some
/// seconds, and while anything still holds the lost device, Direct3D 12
/// makes no other on that card. Whether one is there; true at once where a
/// window looks for more than Direct3D 12. Blocks its thread.
pub fn wait_for_card(within: Duration) -> bool {
    if !wanted() || !crate::enabled::enabled() {
        return true;
    }
    let start = Instant::now();
    let mut wait = FIRST_WAIT;
    loop {
        let ready = look();
        if has_card(&ready) {
            *AHEAD.lock().unwrap_or_else(PoisonError::into_inner) =
                Some(Ahead::Found(ready));
            return true;
        }
        // Let go before the next look, which finds nothing new otherwise.
        drop(ready);
        if start.elapsed() + wait > within {
            return false;
        }
        std::thread::sleep(wait);
        wait = next_wait(wait);
    }
}

fn next_wait(wait: Duration) -> Duration {
    (wait * 2).min(LAST_WAIT)
}

/// Whether a graphics card was found, not only WARP.
fn has_card(ready: &Ready) -> bool {
    ready
        .adapters
        .iter()
        .any(|adapter| adapter.get_info().device_type != wgpu::DeviceType::Cpu)
}

fn look() -> Ready {
    let instance =
        wgpu::Instance::new(&crate::window::compositor::instance(
            wgpu::Backends::DX12,
        ));
    let adapters = instance.enumerate_adapters(wgpu::Backends::DX12);
    Ready {
        instance,
        adapters,
        made: None,
    }
}

/// What [`start_ahead`] or [`wait_for_card`] found, waiting for it if it
/// still looks, or else looked for now; none without a graphics card's
/// Direct3D 12 adapter (Windows' own, WARP, draws on the processor), or when
/// the window draws with something else.
pub(crate) fn take() -> Option<Ready> {
    if !wanted() {
        return None;
    }
    let ahead = AHEAD.lock().unwrap_or_else(PoisonError::into_inner).take();
    let ready = match ahead {
        Some(Ahead::Looking(looking)) => looking.join().ok(),
        Some(Ahead::Found(ready)) => Some(ready),
        None => None,
    };
    // Lost before a window drew with it: let go first, as Direct3D 12 makes
    // no other device on that card while it's held.
    let lost = ready.as_ref().is_some_and(|ready| ready.made.is_some())
        && crate::errors::device_lost();
    let ready = if lost {
        drop(ready);
        look()
    } else {
        ready.unwrap_or_else(look)
    };
    has_card(&ready).then_some(ready)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_card_is_looked_for_less_and_less_often() {
        let mut wait = FIRST_WAIT;
        let mut looks = vec![wait];
        for _ in 0..6 {
            wait = next_wait(wait);
            looks.push(wait);
        }
        let millis: Vec<u128> = looks.iter().map(Duration::as_millis).collect();
        assert_eq!(millis, [250, 500, 1000, 2000, 4000, 4000, 4000]);
    }
}
