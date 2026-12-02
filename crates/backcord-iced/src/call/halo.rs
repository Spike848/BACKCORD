//! Themes' Glowing avatars: a soft neon halo, always lit, round each
//! avatar in a voice channel's list and on the call's tiles, in that
//! person's profile colours.

use backcord_iced_kit::style::{faded, glow_shadow, hex};
use iced::{
    Border, Color, Element, Vector,
    widget::{Space, container, stack},
};

use crate::{app::Message, ctx::Ctx};

/// Someone's halo, top and foot, while Glowing avatars is on: their profile
/// theme's two colours, else their tile's one ([`ground`]), each lit as
/// neon (`dominant_colour::neon`). Read from what is kept (the profiles
/// fetched, each avatar's colour worked out once), so drawing it works
/// nothing out again but the light.
pub fn colours(cx: Ctx<'_>, user: &str, avatar: Option<&str>) -> Option<(Color, Color)> {
    if cx.layout.prefs.avatar_glow != Some(true) {
        return None;
    }
    let lit = |colour| hex(backcord_core::dominant_colour::neon(colour));
    if let Some(&[top, foot]) = cx.state.profile_themes.get(user) {
        return Some((lit(top), lit(foot)));
    }
    let [r, g, b, _] = ground(cx, user, avatar).into_rgba8();
    let plain = lit(u32::from_be_bytes([0, r, g, b]));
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

/// The halo's layers under an avatar `side` px across, faded as the avatar
/// is by `opacity`: one glow of a plain colour, or a profile theme's two,
/// the top's lifted and the foot's lowered, so the halo runs from one to
/// the other. Plain boxes with shadows, as the GPU renderer draws no shadow
/// under a gradient; the avatar over them hides the boxes.
pub fn layers<'a>(
    side: f32,
    (top, foot): (Color, Color),
    opacity: f32,
) -> impl Iterator<Item = Element<'a, Message>> {
    let shift = side * 0.12;
    let glows = if top == foot {
        [Some((top, 0.0)), None]
    } else {
        [Some((top, -shift)), Some((foot, shift))]
    };
    glows.into_iter().flatten().map(move |(colour, lift)| {
        let shadow = iced::Shadow {
            offset: Vector::new(0.0, lift),
            ..glow_shadow(faded(colour, opacity), side)
        };
        container(Space::new())
            .width(side)
            .height(side)
            .style(move |_| container::Style {
                border: Border::default().rounded(side / 2.0),
                shadow,
                ..Default::default()
            })
            .into()
    })
}

/// `avatar`, `side` px across, over its halo when it has one.
pub fn around<'a>(
    avatar: Element<'a, Message>,
    side: f32,
    halo: Option<(Color, Color)>,
    opacity: f32,
) -> Element<'a, Message> {
    match halo {
        Some(colours) => stack(layers(side, colours, opacity).chain([avatar])).into(),
        None => avatar,
    }
}
