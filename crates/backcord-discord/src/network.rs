//! The way to the internet as the system knows it: when it changes (another
//! network, an address given or taken, the computer waking up) and whether
//! there's one at all. What waits on Discord listens to [`changes`], so it
//! tries again at once rather than at the end of its wait, and the gateway
//! checks its connection still answers. The system tells BACKCORD: nothing
//! is asked of any server, and nothing runs in between. See
//! docs/discord/README.md.

use tokio::sync::watch;

/// What the window says while there's no network at all, as in airplane mode.
pub const OFFLINE: &str =
    "You're offline. BACKCORD reconnects by itself as soon as the internet is back.";
/// What it says on a network that doesn't reach the internet.
pub const NO_INTERNET: &str = "This network has no internet right now. BACKCORD keeps trying.";
/// What it says on a network with a sign-in page of its own, as a hotel's.
pub const SIGN_IN: &str =
    "This network asks you to sign in first. BACKCORD connects once you have.";

/// How far the network goes, as the system says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// No network.
    None,
    /// A network without the internet.
    Local,
    /// A network whose own page asks to sign in first (a captive portal).
    SignIn,
    /// The internet, or the system can't tell.
    Unsure,
}

#[cfg(not(test))]
static CHANGES: std::sync::LazyLock<watch::Sender<u64>> =
    std::sync::LazyLock::new(|| watch::Sender::new(0));

// A test's own, so one's nudge doesn't reach the others'.
#[cfg(test)]
thread_local! {
    static CHANGES: watch::Sender<u64> = watch::Sender::new(0);
}

/// Has what waits on the network try now: it changed, or someone pressed
/// Reconnect.
pub fn nudge() {
    let more = |count: &mut u64| *count = count.wrapping_add(1);
    #[cfg(not(test))]
    CHANGES.send_modify(more);
    #[cfg(test)]
    CHANGES.with(|changes| changes.send_modify(more));
}

/// The network's changes from now on, for [`changed`].
#[cfg(not(test))]
pub fn changes() -> watch::Receiver<u64> {
    CHANGES.subscribe()
}

#[cfg(test)]
pub fn changes() -> watch::Receiver<u64> {
    CHANGES.with(watch::Sender::subscribe)
}

/// How many changes there have been, for what was made on the network of
/// before (`fresh_http.rs`).
#[cfg(not(test))]
pub(crate) fn count() -> u64 {
    *CHANGES.borrow()
}

#[cfg(test)]
pub(crate) fn count() -> u64 {
    CHANGES.with(|changes| *changes.borrow())
}

/// Waits for the next change. Cancel safe.
pub async fn changed(changes: &mut watch::Receiver<u64>) {
    if changes.changed().await.is_err() {
        // The sender lasts as long as BACKCORD.
        std::future::pending::<()>().await;
    }
}

/// How far the network goes now. Tests and the fake Discord, which need no
/// network, are never offline.
pub fn reach() -> Reach {
    if cfg!(test) || crate::client::test_server().is_some() {
        return Reach::Unsure;
    }
    system::reach()
}

/// What to say of a network known not to reach the internet.
pub fn words() -> Option<&'static str> {
    words_of(reach())
}

fn words_of(reach: Reach) -> Option<&'static str> {
    match reach {
        Reach::None => Some(OFFLINE),
        Reach::Local => Some(NO_INTERNET),
        Reach::SignIn => Some(SIGN_IN),
        Reach::Unsure => None,
    }
}

/// The address the tests have this computer reach the voice server from.
static PRETENDED: std::sync::Mutex<Option<std::net::IpAddr>> = std::sync::Mutex::new(None);

/// Has the way to the voice server leave from `address` now, as after a
/// switch of network, or from its own again with none. For the tests: with
/// the fake Discord only, elsewhere it does nothing. [`nudge`] then has the
/// call look.
pub fn pretend_address(address: Option<std::net::IpAddr>) {
    if cfg!(test) || crate::client::test_server().is_some() {
        *PRETENDED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = address;
    }
}

/// The address the tests set, if one is.
pub(crate) fn pretended_address() -> Option<std::net::IpAddr> {
    *PRETENDED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Has the system tell of the network's changes, once for the process.
pub(crate) fn watch() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    if !cfg!(test) && crate::client::test_server().is_none() {
        ONCE.call_once(system::watch);
    }
}

/// Windows' network and power notifications, which call back on a thread of
/// the system's. Looked up as BACKCORD runs: an older Windows 10 lacks the
/// connectivity hint, and goes without.
#[cfg(windows)]
mod system {
    use std::{
        ffi::{CStr, c_void},
        ptr,
        sync::OnceLock,
    };

    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    };

    use super::Reach;

    /// NL_NETWORK_CONNECTIVITY_HINT.
    #[allow(dead_code, reason = "laid out as Windows fills it")]
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Hint {
        level: i32,
        cost: i32,
        near_limit: u8,
        over_limit: u8,
        roaming: u8,
    }

    /// DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS.
    #[allow(dead_code, reason = "Windows reads them")]
    #[repr(C)]
    struct Subscription {
        callback: OnPower,
        context: *mut c_void,
    }

    type Function = unsafe extern "system" fn() -> isize;
    type GetHint = unsafe extern "system" fn(*mut Hint) -> i32;
    type OnHint = unsafe extern "system" fn(*const c_void, Hint);
    type NotifyHint = unsafe extern "system" fn(OnHint, *const c_void, u8, *mut *mut c_void) -> i32;
    type OnAddress = unsafe extern "system" fn(*const c_void, *const c_void, i32);
    type NotifyAddress =
        unsafe extern "system" fn(u16, OnAddress, *const c_void, u8, *mut *mut c_void) -> u32;
    type OnPower = unsafe extern "system" fn(*const c_void, u32, *const c_void) -> u32;
    type NotifyPower = unsafe extern "system" fn(u32, *const Subscription, *mut *mut c_void) -> u32;

    /// Both kinds of address (AF_UNSPEC).
    const ANY_FAMILY: u16 = 0;
    /// DEVICE_NOTIFY_CALLBACK.
    const CALLBACK: u32 = 2;
    /// PBT_APMRESUMEAUTOMATIC: sent each time the computer wakes.
    const WOKE: u32 = 0x12;

    unsafe extern "system" fn on_hint(_context: *const c_void, _hint: Hint) {
        super::nudge();
    }

    unsafe extern "system" fn on_address(_context: *const c_void, _row: *const c_void, _kind: i32) {
        super::nudge();
    }

    unsafe extern "system" fn on_power(
        _context: *const c_void,
        kind: u32,
        _setting: *const c_void,
    ) -> u32 {
        if kind == WOKE {
            super::nudge();
        }
        0
    }

    /// A function of one of Windows' own libraries, which stays loaded.
    fn function(library: &str, name: &CStr) -> Option<Function> {
        let library: Vec<u16> = library.encode_utf16().chain([0]).collect();
        // SAFETY: both names end in a zero and outlive the calls; the
        // library is looked for in Windows' own folder alone.
        unsafe {
            let module = LoadLibraryExW(
                library.as_ptr(),
                ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            );
            if module.is_null() {
                return None;
            }
            GetProcAddress(module, name.as_ptr().cast())
        }
    }

    pub(super) fn reach() -> Reach {
        static GET: OnceLock<Option<GetHint>> = OnceLock::new();
        let get = GET.get_or_init(|| {
            let found = function("iphlpapi.dll", c"GetNetworkConnectivityHint")?;
            // SAFETY: that function's signature, as netioapi.h has it.
            Some(unsafe { std::mem::transmute::<Function, GetHint>(found) })
        });
        let Some(get) = get else {
            return Reach::Unsure;
        };
        let mut hint = Hint::default();
        // SAFETY: it fills the hint it's given.
        if unsafe { get(&mut hint) } != 0 {
            return Reach::Unsure;
        }
        // NL_NETWORK_CONNECTIVITY_LEVEL_HINT.
        match hint.level {
            1 => Reach::None,
            2 => Reach::Local,
            4 => Reach::SignIn,
            _ => Reach::Unsure,
        }
    }

    /// Asks for the notifications, never given back: they last as long as
    /// BACKCORD.
    pub(super) fn watch() {
        let mut handle = ptr::null_mut();
        if let Some(found) = function("iphlpapi.dll", c"NotifyUnicastIpAddressChange") {
            // SAFETY: that function's signature, as netioapi.h has it; the
            // callback reads none of what it's given.
            let failed = unsafe {
                let notify = std::mem::transmute::<Function, NotifyAddress>(found);
                notify(ANY_FAMILY, on_address, ptr::null(), 0, &mut handle)
            };
            if failed != 0 {
                tracing::warn!(failed, "Windows won't tell of address changes");
            }
        }
        if let Some(found) = function("iphlpapi.dll", c"NotifyNetworkConnectivityHintChange") {
            // SAFETY: as above.
            let failed = unsafe {
                let notify = std::mem::transmute::<Function, NotifyHint>(found);
                notify(on_hint, ptr::null(), 0, &mut handle)
            };
            if failed != 0 {
                tracing::warn!(failed, "Windows won't tell of connectivity changes");
            }
        }
        if let Some(found) = function("powrprof.dll", c"PowerRegisterSuspendResumeNotification") {
            let subscription: &'static Subscription = Box::leak(Box::new(Subscription {
                callback: on_power,
                context: ptr::null_mut(),
            }));
            // SAFETY: that function's signature, as powerbase.h has it; the
            // subscription is never freed.
            let failed = unsafe {
                let notify = std::mem::transmute::<Function, NotifyPower>(found);
                notify(CALLBACK, subscription, &mut handle)
            };
            if failed != 0 {
                tracing::warn!(failed, "Windows won't tell as the computer wakes");
            }
        }
    }
}

/// The kernel's word of addresses given and taken (rtnetlink), which a
/// network joined, left or found again after sleep always brings.
#[cfg(target_os = "linux")]
mod system {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

    use super::Reach;

    /// RTMGRP_IPV4_IFADDR and RTMGRP_IPV6_IFADDR.
    const ADDRESSES: u32 = 0x10 | 0x100;

    /// None once every interface but the loopback is down.
    pub(super) fn reach() -> Reach {
        let Ok(interfaces) = std::fs::read_dir("/sys/class/net") else {
            return Reach::Unsure;
        };
        let down = interfaces
            .flatten()
            .filter(|interface| interface.file_name() != "lo")
            .all(|interface| {
                std::fs::read_to_string(interface.path().join("operstate"))
                    .is_ok_and(|state| matches!(state.trim(), "down" | "lowerlayerdown"))
            });
        if down { Reach::None } else { Reach::Unsure }
    }

    pub(super) fn watch() {
        let Some(socket) = listen() else {
            tracing::warn!("Linux won't tell of address changes");
            return;
        };
        // It sleeps in the kernel until an address changes.
        let started = std::thread::Builder::new()
            .name("backcord-network".into())
            .stack_size(128 * 1024)
            .spawn(move || follow(&socket));
        if let Err(error) = started {
            tracing::warn!(%error, "could not follow address changes");
        }
    }

    fn listen() -> Option<OwnedFd> {
        // SAFETY: a new socket, owned from here on.
        let socket = unsafe {
            let socket = libc::socket(
                libc::AF_NETLINK,
                libc::SOCK_RAW | libc::SOCK_CLOEXEC,
                libc::NETLINK_ROUTE,
            );
            if socket < 0 {
                return None;
            }
            OwnedFd::from_raw_fd(socket)
        };
        // SAFETY: zeroes are a valid sockaddr_nl.
        let mut address: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
        address.nl_family = libc::AF_NETLINK as libc::sa_family_t;
        address.nl_groups = ADDRESSES;
        // SAFETY: the address is a sockaddr_nl of the length given.
        let bound = unsafe {
            libc::bind(
                socket.as_raw_fd(),
                std::ptr::from_ref(&address).cast(),
                size_of::<libc::sockaddr_nl>() as libc::socklen_t,
            )
        };
        (bound == 0).then_some(socket)
    }

    fn follow(socket: &OwnedFd) {
        let mut message = [0u8; 4096];
        loop {
            // SAFETY: it writes at most the buffer's length into it.
            let read = unsafe {
                libc::recv(
                    socket.as_raw_fd(),
                    message.as_mut_ptr().cast(),
                    message.len(),
                    0,
                )
            };
            if read > 0 {
                super::nudge();
                continue;
            }
            let error = std::io::Error::last_os_error();
            // Interrupted, or more came at once than the socket holds.
            if read < 0 && matches!(error.raw_os_error(), Some(libc::EINTR | libc::ENOBUFS)) {
                continue;
            }
            tracing::warn!(%error, "stopped following address changes");
            return;
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod system {
    pub(super) fn reach() -> super::Reach {
        super::Reach::Unsure
    }

    pub(super) fn watch() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_network_known_to_fall_short_is_told_of() {
        assert_eq!(words_of(Reach::None), Some(OFFLINE));
        assert_eq!(words_of(Reach::Local), Some(NO_INTERNET));
        assert_eq!(words_of(Reach::SignIn), Some(SIGN_IN));
        assert_eq!(words_of(Reach::Unsure), None);
        assert_eq!(words(), None, "tests are never offline");
    }

    #[tokio::test]
    async fn a_nudge_wakes_who_listens_once() {
        let soon = std::time::Duration::from_millis(50);
        let mut listening = changes();
        nudge();
        nudge();
        assert!(
            tokio::time::timeout(soon, changed(&mut listening))
                .await
                .is_ok()
        );
        assert!(
            tokio::time::timeout(soon, changed(&mut listening))
                .await
                .is_err()
        );
    }
}
