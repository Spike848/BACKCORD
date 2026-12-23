//! The small style helpers every view uses. The colours are the theme's
//! ([`crate::theme::Theme`]); the few drawn the same in every theme are
//! here.

use iced::{Background, Border, Color, border, widget::container};

use crate::theme::Theme;

/// What is drawn in the same colour whatever the theme:
/// Discord's grey for a member list's headings, its wash for a member row
/// under the pointer (`#97979f1f`) or whose card is open (`#97979f33`),
/// the chips of server tags, and the crown and the APP tag.
pub const HEADING: u32 = 0x81828a;

/// Backdoor's `live`, the fire of its speaking rings: that theme has it
/// where others are green too, so a call's rings and its connection match.
const FIRE: Color = hex(0xff3b00);

/// The colour of what's well: online, connected, allowed, joined, accepted,
/// verified. The theme's `live`, in Backdoor too, which has no green; or,
/// where `live` is another red or a pink (Inferno Red, Cyberpunk),
/// Discord's green, so it never reads as Do Not Disturb or an error. Rings
/// and lights round someone speaking stay `live`.
pub fn good(theme: &crate::theme::Theme) -> Color {
    let live = theme.live;
    if !burns(theme) && live.r > 0.6 && live.g < 0.35 {
        crate::access::soften(seen(theme, 0x23a55a))
    } else {
        live
    }
}

/// Whether `theme` is Backdoor or a copy that kept its rings, as it is or
/// less saturated by Accessibility: it has orange where others are green.
pub fn burns(theme: &crate::theme::Theme) -> bool {
    theme.live == FIRE || theme.live == crate::access::soften(FIRE)
}

/// `rgb`, a green that's the same in every theme, as [`seen`] draws it;
/// Backdoor's orange in its place there.
pub fn green(theme: &crate::theme::Theme, rgb: u32) -> Color {
    if burns(theme) {
        good(theme)
    } else {
        seen(theme, rgb)
    }
}

/// [`HEADING`] as it reads in `theme`, on the chat's ground as on the
/// panels': a light theme's darker, a mid grey one's lighter.
pub fn heading(theme: &crate::theme::Theme) -> Color {
    let on_panel = crate::theme::legible(hex(HEADING), theme.panel, theme.text);
    crate::theme::legible(on_panel, theme.chat, theme.text)
}

/// `rgb`, a colour that's the same in every theme (a gold star, a boost's
/// pink, a role's), as it reads on `theme`: itself on a dark one, deepened
/// as far as it needs on a light one's chat.
pub fn seen(theme: &crate::theme::Theme, rgb: u32) -> Color {
    let ink = hex(rgb);
    if theme.dark {
        ink
    } else {
        crate::theme::legible(ink, theme.chat, theme.text)
    }
}

/// The washes of a member row under the pointer or open, and of the chips.
pub const MEMBER_HOVER: Color = grey(0x1f);
pub const MEMBER_OPEN: Color = grey(0x33);
pub const CHIP: Color = grey(0x33);
pub const CROWN: u32 = 0xf0b232;
pub const BLURPLE: u32 = 0x5865f2;
/// Black at 70%: the ground of marks and notes over pictures.
pub const SMOKE: Color = Color {
    r: 0.0,
    g: 0.0,
    b: 0.0,
    a: 0xb3 as f32 / 255.0,
};

const fn grey(alpha: u8) -> Color {
    Color {
        r: 0x97 as f32 / 255.0,
        g: 0x97 as f32 / 255.0,
        b: 0x9f as f32 / 255.0,
        a: alpha as f32 / 255.0,
    }
}

/// A colour from 0xRRGGBB.
pub const fn hex(rgb: u32) -> Color {
    Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// `color` with its alpha scaled by `alpha`.
pub fn faded(color: Color, alpha: f32) -> Color {
    Color {
        a: color.a * alpha,
        ..color
    }
}

/// `over` laid on the opaque colour `under`.
pub fn blend(under: Color, over: Color) -> Color {
    let mix = |a: f32, b: f32| a * (1.0 - over.a) + b * over.a;
    Color::from_rgb(
        mix(under.r, over.r),
        mix(under.g, over.g),
        mix(under.b, over.b),
    )
}

/// A container filled with one colour.
pub fn fill(color: Color) -> container::Style {
    container::Style {
        background: Some(Background::Color(color)),
        ..Default::default()
    }
}

/// A container filled with `color`, its corners rounded by `radius`.
pub fn rounded(color: Color, radius: impl Into<border::Radius>) -> container::Style {
    container::Style {
        background: Some(color.into()),
        border: Border::default().rounded(radius),
        ..Default::default()
    }
}

/// A 1 px outline in `color`, its corners rounded by `radius`.
pub fn edge(color: Color, radius: impl Into<border::Radius>) -> Border {
    Border {
        color,
        width: 1.0,
        radius: radius.into(),
    }
}

/// No outline, its corners rounded by `radius`: the border of a button's,
/// a field's or a quad's style.
pub fn round(radius: impl Into<border::Radius>) -> Border {
    Border::default().rounded(radius)
}

/// A container filled with `ground` in a 1 px `outline`, its corners
/// rounded by `radius`: a card, a bar, a field.
pub fn outlined(
    ground: Color,
    outline: Color,
    radius: impl Into<border::Radius>,
) -> container::Style {
    let radius = radius.into();
    rounded(ground, radius).border(edge(outline, radius))
}

/// Each corner its own radius: top left, top right, bottom right, bottom left.
pub fn corners([top_left, top_right, bottom_right, bottom_left]: [f32; 4]) -> border::Radius {
    border::Radius {
        top_left,
        top_right,
        bottom_right,
        bottom_left,
    }
}

/// How strong the soft neon glow around speaking rings and tiles is, 0
/// for none to 100, as Appearance's "Neon ring intensity" sets it.
static GLOW: crate::shared::Shared<u8> = crate::shared::Shared::<u8>::new(DEFAULT_GLOW);
/// The glow until Appearance changes it.
pub const DEFAULT_GLOW: u8 = 50;

pub fn set_glow(percent: u8) {
    GLOW.store(percent.min(100));
}

pub fn glow() -> u8 {
    GLOW.load()
}

/// The theme's shade over the window under what opens over it (its `dim`,
/// `#rrggbbaa`), set as a theme shows, for the layers that dim it without
/// the theme at hand.
static SHADE: crate::shared::Shared<u32> = crate::shared::Shared::<u32>::new(0x0000_00b3);
/// The alpha a dim is measured against: a card's, the theme's `dim` as
/// BACKCORD's themes have it.
const SHADE_ALPHA: f32 = 0xb3 as f32 / 255.0;

pub fn set_shade(color: Color) {
    let [r, g, b, a] = color.into_rgba8();
    SHADE.store(u32::from_be_bytes([r, g, b, a]));
}

/// The shade a layer dims the window with, for a dim measured as `dim`'s
/// alpha (a card's 0.7, a dialog's 0.6): the theme's colour, as much
/// lighter or darker than its own as `dim` is than a card's.
pub fn shade(dim: f32) -> Color {
    let [r, g, b, a] = SHADE.load().to_be_bytes();
    shade_of(Color::from_rgba8(r, g, b, f32::from(a) / 255.0), dim)
}

/// [`shade`] in a theme's `dim` of `shade`, not the one shown.
pub fn shade_of(shade: Color, dim: f32) -> Color {
    Color {
        a: (shade.a * dim / SHADE_ALPHA).min(1.0),
        ..shade
    }
}

/// The farthest a glow reaches out from what glows, at any intensity: it
/// has faded to nothing there. The call's stage keeps this much room round
/// its tiles, so a glow is never cut by its edge.
pub const GLOW_REACH: f32 = 24.0;

/// How far the glow of a two-coloured ring lifts its top colour and lowers
/// its foot one, for each px it's blurred.
const GLOW_LIFT: f32 = 0.35;

/// A soft neon glow of `color` around a speaking ring or tile `size` px
/// across: a shadow with no offset, wider and brighter as the intensity
/// goes up, none at 0, fading to nothing within [`GLOW_REACH`]. It shows
/// outside its shape; what's drawn over the shape hides the rest.
pub fn glow_shadow(color: Color, size: f32) -> iced::Shadow {
    let intensity = f32::from(glow()) / 100.0;
    if intensity <= 0.0 {
        return iced::Shadow::default();
    }
    iced::Shadow {
        color: Color {
            a: color.a * (0.25 + 0.65 * intensity),
            ..color
        },
        offset: iced::Vector::ZERO,
        blur_radius: ((size * 0.3).clamp(5.0, 18.0) * (0.4 + 1.1 * intensity)).min(GLOW_REACH),
    }
}

/// How far out from its shape a glow of `shadows` ([`glows`]) shows.
pub fn glow_reach(shadows: &[iced::Shadow]) -> f32 {
    shadows
        .iter()
        .filter(|shadow| shadow.color.a > 0.0)
        .map(|shadow| shadow.blur_radius + shadow.offset.x.abs().max(shadow.offset.y.abs()))
        .fold(0.0, f32::max)
}

/// The glow of a speaking ring running from `top` down to `bottom`
/// round something `size` px across ([`glow_shadow`]): one glow when
/// they're one colour, else the top's lifted a little and the foot's
/// lowered, so it runs from one to the other, the two within
/// [`GLOW_REACH`] too. Each goes on a plain box of its own, as one box
/// has one shadow.
pub fn glows(top: Color, bottom: Color, size: f32) -> [iced::Shadow; 2] {
    let upper = glow_shadow(top, size);
    if top == bottom {
        return [upper, iced::Shadow::default()];
    }
    let blur_radius = upper.blur_radius.min(GLOW_REACH / (1.0 + GLOW_LIFT));
    let lift = blur_radius * GLOW_LIFT;
    [
        iced::Shadow {
            offset: iced::Vector::new(0.0, -lift),
            blur_radius,
            ..upper
        },
        iced::Shadow {
            offset: iced::Vector::new(0.0, lift),
            blur_radius,
            ..glow_shadow(bottom, size)
        },
    ]
}

/// A card's shadow, over the window or a dimmed one: the sign-in card, a
/// dialog.
pub fn card_shadow() -> iced::Shadow {
    iced::Shadow {
        color: Color {
            a: 0.4,
            ..Color::BLACK
        },
        offset: iced::Vector::new(0.0, 12.0),
        blur_radius: 32.0,
    }
}

/// The shadow of a window over a card: the Display Name Style's, over the
/// profile editor.
pub fn window_shadow() -> iced::Shadow {
    iced::Shadow {
        color: Color {
            a: 0.7,
            ..Color::BLACK
        },
        offset: iced::Vector::new(0.0, 16.0),
        blur_radius: 48.0,
    }
}

/// The raised panels' shadow: menus, the picker, suggestions; and the
/// settings' cards.
pub fn raised_shadow() -> iced::Shadow {
    iced::Shadow {
        color: Color {
            a: 0.5,
            ..Color::BLACK
        },
        offset: iced::Vector::new(0.0, 8.0),
        blur_radius: 24.0,
    }
}

/// A raised panel: `ground` in a 1 px `edge` with `radius` corners, over
/// the raised shadow, as menus, suggestions, the picker and cards are.
pub fn panel(ground: Color, edge: Color, radius: f32) -> container::Style {
    container::Style {
        background: Some(ground.into()),
        border: self::edge(edge, radius),
        shadow: raised_shadow(),
        ..Default::default()
    }
}

/// The shadow of the pill floating over the timeline's end: Jump to present.
pub fn pill_shadow() -> iced::Shadow {
    iced::Shadow {
        color: Color::from_rgba8(0, 0, 0, 0x40 as f32 / 255.0),
        offset: iced::Vector::new(0.0, 2.0),
        blur_radius: 8.0,
    }
}

/// The shadow of a message's hover bar, over its row's top edge.
pub fn hover_bar_shadow() -> iced::Shadow {
    iced::Shadow {
        color: Color::from_rgba8(0, 0, 0, 0x59 as f32 / 255.0),
        offset: iced::Vector::new(0.0, 2.0),
        blur_radius: 10.0,
    }
}

/// A list's scroll bar's inks, the theme's: at rest and under the pointer.
pub fn scrollbar(theme: &Theme) -> crate::widgets::Scroller {
    crate::widgets::Scroller {
        rest: theme.scrollbar,
        pointed: theme.scrollbar_hover,
    }
}
