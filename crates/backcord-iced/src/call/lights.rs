//! Themes' speaking lights in profile colours: the ring and glow of those
//! speaking, in a voice channel's list and on the call's tiles, in each
//! one's profile colours rather than green; and the plain colour of a
//! tile, which they fall back on.

use backcord_iced_kit::style::hex;
use iced::Color;

use crate::ctx::Ctx;

/// The colours of someone's speaking ring, top and foot, while Speaking
/// lights in profile colours is on: their profile theme's two, else their
/// profile's own colour, else their avatar's (as their tile's plain
/// ground), each lit as neon (`dominant_colour::neon`); none (the usual
/// green) while it's off or nothing of theirs has a colour yet. Read from
/// what is kept (the profiles fetched, each avatar's colour worked out
/// once), so a ring works nothing out again.
pub fn colours(cx: Ctx<'_>, user: &str, avatar: Option<&str>) -> Option<(Color, Color)> {
    if cx.layout.prefs.avatar_glow != Some(true) {
        return None;
    }
    let lit = |colour| hex(backcord_core::dominant_colour::neon(colour));
    if let Some(&[top, foot]) = cx.state.profile_themes.get(user) {
        return Some((lit(top), lit(foot)));
    }
    let plain = match cx.state.profile_accents.get(user) {
        Some(&accent) => accent,
        None => {
            let [r, g, b, _] = cx.avatar_ground(avatar?)?.into_rgba8();
            u32::from_be_bytes([0, r, g, b])
        }
    };
    let plain = lit(plain);
    Some((plain, plain))
}

/// The plain colour of someone's tile, as Phoenix's: their profile's own
/// colour when it has one, else their avatar's ([`avatar_ground`]).
pub fn ground(cx: Ctx<'_>, user: &str, avatar: Option<&str>) -> Color {
    cx.state
        .profile_accents
        .get(user)
        .copied()
        .map(hex)
        .unwrap_or_else(|| avatar_ground(cx, avatar))
}

/// The ground of someone's tile showing their avatar, as Discord's Phoenix
/// client draws it: the colour most of their avatar is, worked out once
/// per avatar, in the tile's own shape; the theme's raised ground until
/// the avatar has come, and for someone without one.
pub fn avatar_ground(cx: Ctx<'_>, avatar: Option<&str>) -> Color {
    avatar
        .and_then(|url| cx.avatar_ground(url))
        .unwrap_or(cx.look.theme.raised)
}
