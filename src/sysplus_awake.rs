//! Keep Awake in Calls, the desktop's part: while a call is on, the system
//! isn't put to sleep for being idle and, when asked, the display stays on.
//!
//! One thread of its own holds the request, made on the first call it's
//! wanted for. On Windows it's that thread's execution state
//! (`SetThreadExecutionState`), which lasts as long as the thread and is
//! cleared as the call ends. On Linux it's logind's inhibitor over D-Bus
//! (`sleep:idle`, held by its file descriptor) and, for the display, the
//! screen saver's (`org.freedesktop.ScreenSaver.Inhibit`, held by its
//! connection); where logind doesn't answer, `systemd-inhibit` runs until
//! the call ends.

use std::sync::{Mutex, PoisonError, mpsc};

/// What the thread is asked: nothing held, or the system kept awake, with
/// the display (`true`) or without.
type Wanted = Option<bool>;

static WORKER: Mutex<Option<mpsc::Sender<Wanted>>> = Mutex::new(None);

/// Holds the system awake as `wanted` says, or lets it go.
pub fn set(wanted: Wanted) {
    let mut worker = WORKER.lock().unwrap_or_else(PoisonError::into_inner);
    if worker.is_none() {
        if wanted.is_none() {
            return;
        }
        let (sender, asked) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("keep-awake".into())
            .spawn(move || run(&asked));
        if let Err(error) = spawned {
            tracing::warn!(%error, "could not start keeping the system awake");
            return;
        }
        *worker = Some(sender);
    }
    if let Some(sender) = worker.as_ref() {
        sender.send(wanted).ok();
    }
}

#[cfg(windows)]
fn run(asked: &mpsc::Receiver<Wanted>) {
    const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;
    const ES_DISPLAY_REQUIRED: u32 = 0x0000_0002;
    const ES_CONTINUOUS: u32 = 0x8000_0000;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetThreadExecutionState(flags: u32) -> u32;
    }
    while let Ok(wanted) = asked.recv() {
        let flags = match wanted {
            None => ES_CONTINUOUS,
            Some(false) => ES_CONTINUOUS | ES_SYSTEM_REQUIRED,
            Some(true) => ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED,
        };
        // SAFETY: the call takes only flags, and sets what this thread asks
        // of the system until it asks otherwise or ends.
        let before = unsafe { SetThreadExecutionState(flags) };
        if before == 0 {
            tracing::warn!(?wanted, "Windows refused the request to stay awake");
        } else {
            tracing::debug!(?wanted, "asked Windows to stay awake");
        }
    }
}

#[cfg(target_os = "linux")]
fn run(asked: &mpsc::Receiver<Wanted>) {
    let mut held: Option<linux::Held> = None;
    while let Ok(wanted) = asked.recv() {
        // The old request goes first: its display part may differ.
        drop(held.take());
        held = wanted.map(linux::Held::take);
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn run(asked: &mpsc::Receiver<Wanted>) {
    while asked.recv().is_ok() {}
}

#[cfg(target_os = "linux")]
mod linux {
    use std::{
        io::Write,
        process::{Child, Command, Stdio},
    };

    use zbus::{blocking::Connection, zvariant::OwnedFd};

    const WHO: &str = "BACKCORD";
    const WHY: &str = "In a call";
    const SCREEN_SAVER: &str = "org.freedesktop.ScreenSaver";
    const SCREEN_SAVER_PATH: &str = "/org/freedesktop/ScreenSaver";

    /// What keeps the system awake, until dropped.
    pub struct Held {
        /// logind's inhibitor, held while this is open.
        _sleep: Option<OwnedFd>,
        /// `systemd-inhibit`, where logind didn't answer: it runs `cat`,
        /// which ends as its input closes.
        fallback: Option<Child>,
        /// The screen saver's inhibitor: its connection, which it lasts as
        /// long as, and its cookie.
        screen: Option<(Connection, u32)>,
    }

    impl Held {
        pub fn take(display: bool) -> Self {
            let sleep = match inhibit_sleep() {
                Ok(held) => Some(held),
                Err(error) => {
                    tracing::debug!(%error, "logind took no inhibitor; trying systemd-inhibit");
                    None
                }
            };
            let fallback = if sleep.is_none() {
                Command::new("systemd-inhibit")
                    .args([
                        "--what=sleep:idle",
                        "--who=BACKCORD",
                        "--why=In a call",
                        "--mode=block",
                        "cat",
                    ])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .inspect_err(|error| {
                        tracing::warn!(%error, "nothing keeps the system awake in this call");
                    })
                    .ok()
            } else {
                None
            };
            let screen = display
                .then(|| {
                    inhibit_screen()
                        .inspect_err(|error| {
                            tracing::warn!(%error, "the screen saver took no inhibitor");
                        })
                        .ok()
                })
                .flatten();
            tracing::debug!(
                logind = sleep.is_some(),
                fallback = fallback.is_some(),
                screen = screen.is_some(),
                "keeping the system awake"
            );
            Self {
                _sleep: sleep,
                fallback,
                screen,
            }
        }
    }

    impl Drop for Held {
        fn drop(&mut self) {
            if let Some((connection, cookie)) = self.screen.take() {
                let _ = connection.call_method(
                    Some(SCREEN_SAVER),
                    SCREEN_SAVER_PATH,
                    Some(SCREEN_SAVER),
                    "UnInhibit",
                    &(cookie,),
                );
            }
            if let Some(mut child) = self.fallback.take() {
                // Its input closed, `cat` ends and the inhibitor with it.
                if let Some(mut input) = child.stdin.take() {
                    let _ = input.flush();
                }
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }

    fn inhibit_sleep() -> zbus::Result<OwnedFd> {
        Connection::system()?
            .call_method(
                Some("org.freedesktop.login1"),
                "/org/freedesktop/login1",
                Some("org.freedesktop.login1.Manager"),
                "Inhibit",
                &("sleep:idle", WHO, WHY, "block"),
            )
            .and_then(|reply| reply.body().deserialize::<OwnedFd>())
    }

    fn inhibit_screen() -> zbus::Result<(Connection, u32)> {
        let connection = Connection::session()?;
        let cookie = connection
            .call_method(
                Some(SCREEN_SAVER),
                SCREEN_SAVER_PATH,
                Some(SCREEN_SAVER),
                "Inhibit",
                &(WHO, WHY),
            )
            .and_then(|reply| reply.body().deserialize::<u32>())?;
        Ok((connection, cookie))
    }
}
