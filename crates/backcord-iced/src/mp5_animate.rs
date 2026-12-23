//! When moving pictures play, in one place: avatars, decorations,
//! nameplates, effects, banners, emoji, stickers and GIFs, wherever they
//! show ([`everywhere`], which `pictures::plays` asks). Messages' Animate
//! choice "Only the message under the pointer" holds them all still but
//! those of the message the pointer is on, whose row is drawn as if they
//! played. A server's icon in the rail also waits for the pointer
//! (`rail.rs`). What is out of view, or under a screen over the whole
//! window, asks for no frame (`animated::Animated`).

use crate::{ctx::Ctx, layout::Animate};

/// Whether moving pictures play everywhere they show: always, unless the
/// person chose otherwise (`animate`), asked for less motion
/// (`reduced`), or the window is `minimized`, when nothing of it shows.
/// The window's focus counts for the choice that names it alone.
pub fn everywhere(animate: Animate, reduced: bool, minimized: bool, focused: bool) -> bool {
    !reduced
        && !minimized
        && match animate {
            Animate::Always => true,
            Animate::Focused => focused,
            Animate::Never | Animate::Pointed => false,
        }
}

/// Whether a message's moving pictures play: as everywhere, or, with the
/// choice above, while it's `pointed` at.
pub fn plays(animate: Animate, everywhere: bool, pointed: bool) -> bool {
    everywhere || (animate == Animate::Pointed && pointed)
}

/// `ctx` as a message's row draws with it; Reduce motion holds the pointed
/// one still too.
pub fn for_message(ctx: Ctx<'_>, pointed: bool) -> Ctx<'_> {
    let pointed = pointed && ctx.layout.prefs.reduce_motion != Some(true);
    Ctx {
        plays: plays(ctx.layout.prefs.animate, ctx.plays, pointed),
        ..ctx
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_plays_unless_out_of_sight_or_chosen_otherwise() {
        // The choice, then: in front, behind another window.
        for (animate, front, behind) in [
            (Animate::default(), true, true),
            (Animate::Always, true, true),
            (Animate::Focused, true, false),
            (Animate::Never, false, false),
            (Animate::Pointed, false, false),
        ] {
            assert_eq!(
                everywhere(animate, false, false, true),
                front,
                "{animate:?}"
            );
            assert_eq!(
                everywhere(animate, false, false, false),
                behind,
                "{animate:?} behind"
            );
            assert!(!everywhere(animate, true, false, true), "Reduce motion");
            assert!(!everywhere(animate, false, true, true), "minimized");
        }
    }

    /// The choice is kept only once made: a file without one plays always,
    /// and "While focused" picked before stays.
    #[test]
    fn a_choice_never_made_is_always_and_one_made_stays() {
        let read = |json: &str| {
            serde_json::from_str::<crate::layout::Prefs>(json)
                .expect("preferences")
                .animate
        };
        assert_eq!(read("{}"), Animate::Always);
        assert_eq!(read(r#"{"animate":"focused"}"#), Animate::Focused);
    }

    #[test]
    fn only_the_pointed_message_plays_with_that_choice() {
        assert!(plays(Animate::Pointed, false, true));
        assert!(!plays(Animate::Pointed, false, false));
        assert!(!plays(Animate::Never, false, true), "never is never");
        assert!(!plays(Animate::Focused, false, true), "out of focus");
        assert!(plays(Animate::Always, true, false));
        let kept = serde_json::to_value(Animate::Pointed).unwrap();
        assert_eq!(kept, "pointed");
    }
}
