//! Upscale's Sharpness slider: followed as it's dragged, kept once let go,
//! and played again by a new window.

use super::preview;
use crate::call::Event;

#[test]
fn upscale_sharpness_is_followed_and_remembered() {
    let (mut app, folder) = preview();
    // Other tests' windows play their settings as they open.
    let _volumes = crate::layout::tests::hold_volumes();
    let stored = || crate::layout::Layout::read(folder.path()).voice;
    let _ = crate::call::update(&mut app, Event::Sharpness(30, false));
    assert_eq!(crate::upscale::sharpness(), 30, "followed as it's dragged");
    assert_eq!(
        stored().upscale_sharpness,
        None,
        "a drag's steps aren't saved"
    );
    let _ = crate::call::update(&mut app, Event::Sharpness(140, true));
    assert_eq!(
        stored().upscale_sharpness,
        Some(100),
        "no further than 100%"
    );
    let _ = crate::call::update(&mut app, Event::Sharpness(40, true));
    assert_eq!(stored().upscale_sharpness, Some(40));
    // A new window sharpens as kept, and at the default with none.
    crate::layout::Voice::default().play_volumes();
    assert_eq!(
        crate::upscale::sharpness(),
        crate::upscale::DEFAULT_SHARPNESS
    );
    stored().play_volumes();
    assert_eq!(crate::upscale::sharpness(), 40);
    crate::layout::Voice::default().play_volumes();
}
