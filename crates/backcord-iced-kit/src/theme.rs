//! The window's colours, as every widget reads them, in iced's colour type,
//! with the colours worked out from them. The app fills one from a theme of
//! its own ([`Theme::new`], then [`Theme::worked_out`]). See docs/themes.md.

use iced::Color;

/// Calls `$then!` with the names of [`Theme`]'s own colours, so the app
/// that fills them names each once too.
#[macro_export]
macro_rules! for_theme_colours {
    ($then:ident) => {
        $then! {
        rail,
        sidebar,
        panel,
        chat,
        stage,
        raised,
        field,
        sunken,
        hover,
        active,
        row_hover,
        line,
        edge,
        outline,
        outline_chat,
        outline_field,
        text,
        secondary,
        muted,
        faint,
        accent,
        accent_hover,
        on_accent,
        accent_soft,
        danger,
        danger_hover,
        on_danger,
        live,
        loud,
        link,
        button_default,
        button_default_hover,
        overlay,
        shimmer,
        reply_spine,
        tooltip,
        avatar,
        mention,
        danger_text,
        mention_highlight,
        reply_highlight,
        search_highlight,
        dim,
        scrollbar,
        scrollbar_hover,
        idle,
        dnd,
        code_keyword,
        code_string,
        code_comment,
        code_literal,
        code_meta,
        code_added,
        code_removed,
        }
    };
}

/// Declares [`Theme`] with its colours.
macro_rules! declare_theme {
    ($($name:ident,)*) => {
        /// A theme's colours, as the widgets paint with them.
        #[derive(Clone, Debug, PartialEq)]
        pub struct Theme {
            /// The theme's id, as `layout.json` names it.
            pub id: String,
            pub dark: bool,
            $(pub $name: Color,)*
            /// What's worked out from those: a context menu's ground and
            /// outline, the composer's ground and placeholder.
            pub menu: Color,
            pub menu_line: Color,
            pub composer: Color,
            pub placeholder: Color,
            /// The channel list's inks: a read channel's name, glyph and a
            /// category's name, and the open or unread channel's name: the
            /// muted and text colours.
            pub channel_read: Color,
            pub channel_white: Color,
            /// The Friends and Requests rows above the DM list: inactive,
            /// and open (the muted and text colours).
            pub nav_read: Color,
            pub nav_open: Color,
            /// Text selected in the timeline and fields: the accent at 35%.
            pub selection: Color,
            /// What iced's own styles read: the theme's ground, text and
            /// accent.
            iced: iced::Theme,
        }

        impl Theme {
            /// A theme named `id`, every colour clear, for the app to fill
            /// and then [`work out`](Theme::worked_out).
            pub fn new(id: &str, dark: bool) -> Self {
                Self {
                    id: id.to_owned(),
                    dark,
                    $($name: Color::TRANSPARENT,)*
                    menu: Color::TRANSPARENT,
                    menu_line: Color::TRANSPARENT,
                    composer: Color::TRANSPARENT,
                    placeholder: Color::TRANSPARENT,
                    channel_read: Color::TRANSPARENT,
                    channel_white: Color::TRANSPARENT,
                    nav_read: Color::TRANSPARENT,
                    nav_open: Color::TRANSPARENT,
                    selection: Color::TRANSPARENT,
                    iced: iced::Theme::Dark,
                }
            }
        }
    };
}

for_theme_colours!(declare_theme);

impl Theme {
    /// The colours worked out from the others, once those are set.
    pub fn worked_out(self) -> Self {
        let dark = self.dark;
        let iced = iced::Theme::custom(
            format!("BACKCORD {}", self.id),
            iced::theme::Palette {
                background: self.chat,
                text: self.text,
                primary: self.accent,
                success: self.live,
                warning: self.loud,
                danger: self.danger,
            },
        );
        Self {
            menu: if dark {
                mix(self.raised, Color::WHITE, 0.98)
            } else {
                self.raised
            },
            menu_line: if dark {
                mix(self.line, Color::BLACK, 0.95)
            } else {
                self.line
            },
            composer: if dark {
                mix(self.field, Color::WHITE, 0.99)
            } else {
                self.field
            },
            // Against a see-through field (glass) there's no saying.
            placeholder: if dark && self.field.a >= 1.0 {
                legible(mix(self.muted, self.field, 0.66), self.field, self.text)
            } else if dark {
                mix(self.muted, self.field, 0.66)
            } else {
                self.muted
            },
            channel_read: self.muted,
            channel_white: self.text,
            nav_read: self.muted,
            nav_open: self.text,
            selection: Color {
                a: 0.35,
                ..self.accent
            },
            iced,
            ..self
        }
    }

    /// iced's own theme in these colours, for the styles iced draws itself.
    pub fn iced(&self) -> iced::Theme {
        self.iced.clone()
    }

    /// The ink of words on the accent: the theme's own, or black or white
    /// where that wouldn't read ([`ink_on`]).
    pub fn accent_ink(&self) -> Color {
        ink_on(self.accent, self.on_accent)
    }

    /// The ink of words on the danger colour, as [`Self::accent_ink`].
    pub fn danger_ink(&self) -> Color {
        ink_on(self.danger, self.on_danger)
    }

    /// An accent button's ground, its ground under the pointer and its
    /// words' ink: the theme's accent as it is, the ink as
    /// [`Self::accent_ink`] and the theme's lit ground, or one that ink
    /// reads on where it wouldn't.
    pub fn accent_face(&self) -> (Color, Color, Color) {
        let ink = self.accent_ink();
        let lit = if contrast(self.accent_hover, ink) >= READS_BOLD {
            self.accent_hover
        } else {
            faces(self.accent, self.accent_hover, ink)[1]
        };
        (self.accent, lit, ink)
    }

    /// The overlay colour at `alpha`: what lifts a surface under the
    /// pointer, white on a dark theme, dark on a light one.
    pub fn wash(&self, alpha: f32) -> Color {
        Color {
            a: alpha,
            ..self.overlay
        }
    }
}

/// The contrast small text needs with its ground: WCAG's AA.
pub const READS: f32 = 4.5;

/// A colour's relative luminance, as WCAG works it out, its alpha aside.
fn luminance(color: Color) -> f32 {
    let part = |value: f32| {
        if value <= 0.040_45 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * part(color.r) + 0.7152 * part(color.g) + 0.0722 * part(color.b)
}

/// The contrast between two opaque colours, from 1 to 21, as WCAG has it.
pub fn contrast(one: Color, other: Color) -> f32 {
    let (one, other) = (luminance(one), luminance(other));
    (one.max(other) + 0.05) / (one.min(other) + 0.05)
}

/// `color` a step at a time towards `to`, till it's as far from `from` as
/// text needs ([`READS`]); its alpha kept. As it was when it already is.
fn moved(color: Color, to: Color, from: Color) -> Color {
    const STEPS: u8 = 20;
    let at = |step: u8| {
        let t = f32::from(step) / f32::from(STEPS);
        Color {
            r: color.r + (to.r - color.r) * t,
            g: color.g + (to.g - color.g) * t,
            b: color.b + (to.b - color.b) * t,
            a: color.a,
        }
    };
    (0..=STEPS)
        .map(at)
        .find(|color| contrast(*color, from) >= READS)
        .unwrap_or(to)
}

/// `ink` as it reads on `ground`: itself, or that much nearer `text`, the
/// theme's own.
pub fn legible(ink: Color, ground: Color, text: Color) -> Color {
    moved(ink, text, ground)
}

/// The contrast bold or large words need, WCAG's AA for them: what
/// Discord's white on its bright red has.
pub const READS_BOLD: f32 = 3.0;

/// `ink` for words on the strong colour `ground`, which stays as it is: the
/// ink itself where it reads as bold words do ([`READS_BOLD`]), so white on
/// red stays white, else black or white, whichever reads better. One of the
/// two always reads at [`READS`].
pub fn ink_on(ground: Color, ink: Color) -> Color {
    if contrast(ground, ink) >= READS_BOLD {
        return ink;
    }
    let other = if contrast(ground, Color::BLACK) >= contrast(ground, Color::WHITE) {
        Color::BLACK
    } else {
        Color::WHITE
    };
    Color { a: ink.a, ..other }
}

/// A button's faces in a strong colour its words in `ink` read on: at
/// `rest`, `lit` under the pointer and pressed. A colour too near the ink
/// is moved away from it (white words on a bright red deepen it), so each
/// theme, the person's own too, has buttons that read; a lit face that
/// would come out as the one at rest goes a step further.
pub fn faces(rest: Color, lit: Color, ink: Color) -> [Color; 3] {
    let away = if luminance(ink) > luminance(rest) {
        Color::BLACK
    } else {
        Color::WHITE
    };
    let further = |color: Color, by: f32| Color {
        a: color.a,
        ..mix(Color { a: 1.0, ..away }, Color { a: 1.0, ..color }, by)
    };
    let rest = moved(rest, away, ink);
    let lit = if contrast(lit, ink) >= READS {
        lit
    } else {
        further(rest, 0.14)
    };
    [rest, lit, further(lit, 0.14)]
}

/// An opaque colour as `0xrrggbb`, for the client's own pictures (icons,
/// dots), which are drawn once per colour.
pub fn rgb(color: Color) -> u32 {
    let [r, g, b, _] = color.into_rgba8();
    (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)
}

/// Slint's `mix`: `factor` of `color` and the rest of `other`, weighted by
/// their alpha as Sass mixes them.
pub fn mix(color: Color, other: Color, factor: f32) -> Color {
    let factor = factor.clamp(0.0, 1.0);
    let normal = 2.0 * factor - 1.0;
    let distance = color.a - other.a;
    let weighted = normal * distance;
    let combined = if weighted == -1.0 {
        normal
    } else {
        (normal + distance) / (1.0 + weighted)
    };
    let channels = (combined + 1.0) / 2.0;
    let lerp = |a: f32, b: f32, f: f32| (a * f + b * (1.0 - f)).clamp(0.0, 1.0);
    Color {
        r: lerp(color.r, other.r, channels),
        g: lerp(color.g, other.g, channels),
        b: lerp(color.b, other.b, channels),
        a: lerp(color.a, other.a, factor),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::hex;

    #[test]
    fn a_strong_buttons_words_read_at_rest_lit_and_pressed() {
        for (rest, lit, ink) in [
            // White on Discord's bright red, on green, on ice blue.
            (0xf23f43, 0xff5c5f, 0xffffff),
            (0x45a366, 0x57b376, 0xffffff),
            (0x25ace8, 0x1d6586, 0xffffff),
            // Dark words on gold.
            (0xc99a32, 0xe8bc59, 0x171108),
            // One that reads as it is.
            (0x5865f2, 0x4752c4, 0xffffff),
        ] {
            let made = faces(hex(rest), hex(lit), hex(ink));
            for face in made {
                assert!(contrast(face, hex(ink)) >= READS, "{rest:06x}");
            }
            assert_ne!(made[0], made[1], "lit shows: {rest:06x}");
            assert_ne!(made[1], made[2], "pressed shows: {rest:06x}");
        }
        assert_eq!(
            faces(hex(0x5865f2), hex(0x4752c4), Color::WHITE)[..2],
            [hex(0x5865f2), hex(0x4752c4)],
            "as the theme has them"
        );
    }

    #[test]
    fn an_ink_that_doesnt_read_on_a_colour_is_black_or_white() {
        // White on Discord's blurple reads: it stays, and so does a gold's.
        assert_eq!(ink_on(hex(0x5865f2), Color::WHITE), Color::WHITE);
        assert_eq!(ink_on(hex(0xc99a32), hex(0x171108)), hex(0x171108));
        // So does white on Discord's bright red, at 3.8:1.
        assert_eq!(ink_on(hex(0xf23f43), Color::WHITE), Color::WHITE);
        // White on a light blue and grey on near black don't.
        assert_eq!(ink_on(hex(0x25ace8), Color::WHITE), Color::BLACK);
        assert_eq!(ink_on(hex(0x111111), hex(0x555555)), Color::WHITE);
        for grey in 0..=255_u8 {
            let ground = Color::from_rgb8(grey, grey, grey);
            assert!(contrast(ink_on(ground, ground), ground) >= READS, "{grey}");
        }
    }

    #[test]
    fn a_faint_ink_is_lifted_only_as_far_as_it_reads() {
        let (ground, text) = (hex(0x050505), Color::WHITE);
        let lifted = legible(hex(0x46474c), ground, text);
        assert!(contrast(lifted, ground) >= READS);
        assert!(contrast(lifted, ground) < 6.0, "no further");
        assert_eq!(legible(text, ground, text), text);
    }
}
