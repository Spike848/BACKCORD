//! Messages' Animate choice "Only the message under the pointer": GIFs,
//! animated emoji and stickers hold still (`pictures::plays` says no)
//! but those of the message the pointer is on, whose row is drawn as if
//! they played.

use crate::{ctx::Ctx, layout::Animate};

/// Whether a message's moving pictures play: as everywhere, or, with the
/// choice above, while it's `pointed` at.
pub fn plays(animate: Animate, everywhere: bool, pointed: bool) -> bool {
    everywhere || (animate == Animate::Pointed && pointed)
}

/// `ctx` as a message's row draws with it.
pub fn for_message(ctx: Ctx<'_>, pointed: bool) -> Ctx<'_> {
    Ctx {
        plays: plays(ctx.layout.prefs.animate, ctx.plays, pointed),
        ..ctx
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
