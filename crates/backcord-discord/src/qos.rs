//! Quality of Service: marks a call's packets as voice, so routers and
//! wireless networks that heed the mark send them ahead of downloads. Off
//! unless chosen, as some routers handle marked packets badly. A call
//! marks its packets, or not, as it connects.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use tokio::net::UdpSocket;

static ON: AtomicBool = AtomicBool::new(false);

/// Marks the packets of the calls that connect from now on, or doesn't.
pub fn set(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

/// The mark on a call's packets, which goes as this drops.
pub(crate) struct Marked {
    #[cfg(windows)]
    _until: std::sync::mpsc::Sender<()>,
}

/// Marks what `udp`, connected to the voice server, sends, while Quality of
/// Service is on. The call goes on unmarked where the system won't.
pub(crate) fn mark(udp: &Arc<UdpSocket>) -> Option<Marked> {
    if !ON.load(Ordering::Relaxed) {
        return None;
    }
    #[cfg(windows)]
    {
        windows::mark(udp.clone())
    }
    #[cfg(target_os = "linux")]
    {
        /// Expedited Forwarding, the class for voice, as the IP header's
        /// byte has it.
        const EXPEDITED: u32 = 0xb8;
        match socket2::SockRef::from(&**udp).set_tos_v4(EXPEDITED) {
            Ok(()) => tracing::info!("the call's packets are marked as voice"),
            Err(error) => tracing::warn!(%error, "couldn't mark the call's packets"),
        }
        Some(Marked {})
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = udp;
        None
    }
}

/// Windows ignores the mark set on a socket: its qWAVE service sets it, for
/// as long as a handle to it stays open. Looked up as BACKCORD runs:
/// Windows Server may lack it.
#[cfg(windows)]
mod windows {
    use std::{
        ffi::{CStr, c_void},
        os::windows::io::AsRawSocket,
        ptr,
        sync::{Arc, mpsc},
    };

    use tokio::net::UdpSocket;
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    };

    use super::Marked;

    /// QOS_VERSION.
    #[allow(dead_code, reason = "Windows reads them")]
    #[repr(C)]
    struct Version {
        major: u16,
        minor: u16,
    }

    type Function = unsafe extern "system" fn() -> isize;
    type Create = unsafe extern "system" fn(*const Version, *mut *mut c_void) -> i32;
    type Add =
        unsafe extern "system" fn(*mut c_void, usize, *const c_void, i32, u32, *mut u32) -> i32;
    type Close = unsafe extern "system" fn(*mut c_void) -> i32;

    /// QOSTrafficTypeVoice.
    const VOICE: i32 = 4;
    /// QOS_NON_ADAPTIVE_FLOW: no probing of the network for its speed.
    const NON_ADAPTIVE: u32 = 2;

    /// On a thread of its own, as the service may have to start, which the
    /// call needn't wait for; then it sleeps until the call is over.
    pub(super) fn mark(udp: Arc<UdpSocket>) -> Option<Marked> {
        let (until, over) = mpsc::channel::<()>();
        std::thread::Builder::new()
            .name("backcord-qos".into())
            .stack_size(128 * 1024)
            .spawn(move || {
                let flow = Flow::open(&udp);
                // The socket closes with the call, not with this thread.
                drop(udp);
                match flow {
                    Ok(_flow) => {
                        tracing::info!("the call's packets are marked as voice");
                        // Nothing is ever sent: it ends as the call does.
                        let _ = over.recv();
                    }
                    Err(why) => tracing::warn!(why, "couldn't mark the call's packets"),
                }
            })
            .map_err(|error| tracing::warn!(%error, "couldn't mark the call's packets"))
            .ok()?;
        Some(Marked { _until: until })
    }

    /// An open handle to the service, whose sockets it marks.
    struct Flow {
        handle: *mut c_void,
        close: Close,
    }

    impl Flow {
        fn open(udp: &UdpSocket) -> Result<Self, &'static str> {
            let missing = "this Windows has no qWAVE";
            let create = function(c"QOSCreateHandle").ok_or(missing)?;
            let add = function(c"QOSAddSocketToFlow").ok_or(missing)?;
            let close = function(c"QOSCloseHandle").ok_or(missing)?;
            // SAFETY: those functions' signatures, as qos2.h has them.
            let (create, add, close) = unsafe {
                (
                    std::mem::transmute::<Function, Create>(create),
                    std::mem::transmute::<Function, Add>(add),
                    std::mem::transmute::<Function, Close>(close),
                )
            };
            let version = Version { major: 1, minor: 0 };
            let mut handle = ptr::null_mut();
            // SAFETY: it reads the version and fills the handle it's given.
            if unsafe { create(&version, &mut handle) } == 0 {
                return Err("qWAVE didn't start");
            }
            let flow = Self { handle, close };
            let mut id = 0;
            // SAFETY: the handle was just opened, and the socket is open
            // while `udp` is borrowed. Connected, it needs no address.
            let added = unsafe {
                add(
                    flow.handle,
                    udp.as_raw_socket() as usize,
                    ptr::null(),
                    VOICE,
                    NON_ADAPTIVE,
                    &mut id,
                )
            };
            if added == 0 {
                return Err("qWAVE refused the call's socket");
            }
            Ok(flow)
        }
    }

    impl Drop for Flow {
        fn drop(&mut self) {
            // SAFETY: opened by `open`, and closed once.
            unsafe { (self.close)(self.handle) };
        }
    }

    /// One of qWAVE's functions; the library stays loaded.
    fn function(name: &CStr) -> Option<Function> {
        let library: Vec<u16> = "qwave.dll".encode_utf16().chain([0]).collect();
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
}
