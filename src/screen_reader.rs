//! What BACKCORD says to the screen reader running (Narrator, NVDA, JAWS),
//! through a UI Automation notification from its window: the reader speaks
//! it in its own voice, at its own speed, or shows it in braille. The
//! window's controls aren't known to it, as iced has no accessibility tree
//! (docs/client/window.md).

use std::sync::atomic::{AtomicIsize, Ordering};

use ::windows::{
    Win32::{
        Foundation::HWND,
        UI::Accessibility::{
            NotificationKind_Other, NotificationProcessing_All, NotificationProcessing_MostRecent,
            UiaClientsAreListening, UiaHostProviderFromHwnd, UiaRaiseNotificationEvent,
        },
    },
    core::BSTR,
};

/// The window that speaks; 0 for none.
static WINDOW: AtomicIsize = AtomicIsize::new(0);

pub fn attach(window: isize) {
    WINDOW.store(window, Ordering::Relaxed);
}

/// Whether a screen reader, or another program of UI Automation's, listens.
pub fn listens() -> bool {
    // SAFETY: a plain question, without a pointer.
    WINDOW.load(Ordering::Relaxed) != 0 && unsafe { UiaClientsAreListening() }.as_bool()
}

/// Hands `words` to it: after what it's saying, or with `latest` in place
/// of what it hasn't said yet of the same kind.
pub fn say(words: &str, latest: bool) {
    let window = WINDOW.load(Ordering::Relaxed);
    if window == 0 {
        return;
    }
    let (processing, kind) = if latest {
        (NotificationProcessing_MostRecent, "backcord.place")
    } else {
        (NotificationProcessing_All, "backcord.message")
    };
    // SAFETY: a window gone by now only makes the first call fail; the
    // strings live through the second.
    let said = unsafe {
        UiaHostProviderFromHwnd(HWND(window as *mut _)).and_then(|provider| {
            UiaRaiseNotificationEvent(
                &provider,
                NotificationKind_Other,
                processing,
                &BSTR::from(words),
                &BSTR::from(kind),
            )
        })
    };
    if let Err(error) = said {
        tracing::debug!(%error, "the screen reader was not told");
    }
}
