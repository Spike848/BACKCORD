//! Themes' "SPACING AND CORNERS": the corners' roundness and the two spacings
//! of Accessibility (between groups of messages, and in the lists) set
//! together in one click. Each stays a setting of its own: what matches no
//! preset is Custom, and a mix made by hand is kept to come back to.

use backcord_iced_kit::i18n::tr;
use iced::Element;

use crate::{
    access,
    app::Message,
    controls::choices,
    ctx::{Cx, Pref as Shown, Request},
    form,
    layout::{CORNERS, Prefs},
};

/// The corners' percent, the place of the space between groups and that of
/// the lists' density, as `layout.json` keeps Custom's.
pub type Shape = [u8; 3];

/// Compact, Normal and Airy, by the choices' order.
const PRESETS: [Shape; 3] = [[60, 0, 0], [CORNERS, 1, 1], [150, 2, 2]];
/// Custom's place, after them.
pub(crate) const OWN: usize = PRESETS.len();

/// What `prefs` have now.
fn now(prefs: &Prefs) -> Shape {
    [
        prefs.corners.unwrap_or(CORNERS),
        access::group_choice(prefs) as u8,
        access::list_choice(prefs) as u8,
    ]
}

/// The place of what `prefs` have now, [`OWN`] when it's no preset.
pub(crate) fn place(prefs: &Prefs) -> usize {
    let now = now(prefs);
    PRESETS
        .iter()
        .position(|preset| *preset == now)
        .unwrap_or(OWN)
}

/// Sets the preset at `chosen`, or for Custom the mix last made by hand;
/// with none made, nothing changes.
pub(super) fn choose(chosen: usize, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    let had = place(prefs);
    if chosen == had {
        return;
    }
    let Some(shape) = PRESETS.get(chosen).copied().or(prefs.shape_own) else {
        return;
    };
    if had == OWN {
        prefs.shape_own = Some(now(prefs));
    }
    let [corners, groups, lists] = shape;
    let corners = corners.min(200);
    // As they first were, unset: Shapes' Reset has nothing to put back.
    prefs.corners = (corners != CORNERS).then_some(corners);
    prefs.group_space = Some(groups);
    prefs.list_space = Some(lists);
    crate::set_corners(u32::from(corners));
    access::apply(prefs);
    let (kept, own) = (prefs.corners, prefs.shape_own);
    cx.keep("corners", kept);
    cx.keep("group_space", groups);
    cx.keep("list_space", lists);
    cx.keep("shape_own", own);
    for shown in [Shown::Rows, Shown::Roster, Shown::Lists] {
        cx.request(Request::Changed(shown));
    }
}

/// The row of presets, the one in use lit.
pub(super) fn row<'a>(
    theme: &crate::theme::Theme,
    prefs: &Prefs,
    on_choose: impl Fn(usize) -> Message,
) -> Element<'a, Message> {
    form::group([
        form::heading(theme, tr("SPACING AND CORNERS")),
        choices(
            theme,
            &[tr("Compact"), tr("Normal"), tr("Airy"), tr("Custom")],
            place(prefs),
            on_choose,
        ),
        form::note(
            theme,
            tr(
                "One click for the corners here and the two spacings in Accessibility. Custom brings back the mix you last made by hand.",
            ),
        ),
    ])
}
