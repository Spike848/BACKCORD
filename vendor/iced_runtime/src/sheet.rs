//! BACKCORD: whether Windows keeps a sheet of its own behind a see-through
//! window.
//!
//! Windows gives every window a picture that GDI draws on, behind what the
//! window presents through DirectComposition. Winit hides it from under a
//! see-through window by a setting of the desktop's (an empty blur region),
//! and what loses that setting leaves the sheet there, black, behind the
//! window. A window the graphics card draws has no use for it, and is made
//! without; one the processor draws is drawn on it.

use std::sync::atomic::{AtomicBool, Ordering};

static COMPOSED: AtomicBool = AtomicBool::new(false);

/// Says whether windows are presented through DirectComposition, as the GPU
/// presents them, before any is made.
pub fn set_composed(composed: bool) {
    COMPOSED.store(composed, Ordering::Relaxed);
}

/// Whether a window, see-through or not, is made without the sheet.
pub fn without(transparent: bool) -> bool {
    left_out(transparent, COMPOSED.load(Ordering::Relaxed))
}

fn left_out(transparent: bool, composed: bool) -> bool {
    transparent && composed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_see_through_window_the_gpu_draws_goes_without_the_sheet() {
        assert!(left_out(true, true));
        assert!(!left_out(true, false), "the processor draws on it");
        assert!(!left_out(false, true), "nothing shows behind it");
    }
}
