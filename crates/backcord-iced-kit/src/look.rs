//! What the kit's pieces draw with: the theme, the icons and the window's
//! room. Views hand it to the kit instead of the whole window's state.

use iced::{Color, Element, Size, advanced::image::Handle};

use crate::{
    icons::{Icon, Icons},
    theme::Theme,
    widgets::Pic,
};

/// The theme and the icons, borrowed, and the window's room; copied
/// freely.
#[derive(Clone, Copy)]
pub struct Look<'a> {
    pub theme: &'a Theme,
    pub icons: &'a Icons,
    /// The room under the window's own title bar (`App::window`).
    pub window: Size,
    /// How strong the neon halo round its icons is, 0 for none to 100
    /// (Themes' "Neon icons and text"); views that glow set it
    /// ([`neon`](Self::neon)).
    pub neon: u8,
    /// The one colour (0xRRGGBB) that halo glows in, chosen in Themes;
    /// none for each icon's own ([`neon_tint`](Self::neon_tint)).
    pub neon_tint: Option<u32>,
}

impl<'a> Look<'a> {
    /// One of the kit's icons at `size` in `color`, drawn once.
    pub fn icon(self, icon: Icon, size: u32, color: u32) -> Handle {
        self.icons.coloured(icon, size, color)
    }

    /// This look with its icons in a neon halo of `percent` (0 for none).
    pub fn neon(self, percent: u8) -> Self {
        Self {
            neon: percent.min(100),
            ..self
        }
    }

    /// This look with its icons' neon halo in `tint` (0xRRGGBB), or in
    /// each icon's own colour with none.
    pub fn neon_tint(self, tint: Option<u32>) -> Self {
        Self {
            neon_tint: tint,
            ..self
        }
    }

    /// The colour a neon glow round `ink` takes: the chosen one, or its
    /// own.
    pub fn neon_ink(self, ink: Color) -> Color {
        match self.neon_tint {
            Some(rgb) => Color {
                a: ink.a,
                ..crate::style::hex(rgb)
            },
            None => ink,
        }
    }

    /// How strong a halo is, from 1 to 10, while its icons glow.
    pub fn neon_level(self) -> Option<u8> {
        (self.neon > 0).then(|| (self.neon.div_ceil(10)).clamp(1, 10))
    }

    /// One of the kit's icons as a picture, `size` square, in `color`;
    /// in its neon halo while the look has one. A trash can, or an X in the
    /// danger colour, makes the control it's on an exact one ([`Pic::exact`]).
    pub fn glyph(self, icon: Icon, size: u32, color: Color) -> Pic {
        let rgb = crate::theme::rgb(color);
        let mut glyph = Pic::square(self.icon(icon, size, rgb), size as f32);
        if let Some(level) = self.neon_level() {
            let (halo, pad) = self
                .icons
                .halo(icon, size, self.neon_tint.unwrap_or(rgb), level);
            glyph = glyph.halo(halo, pad);
        }
        let red = color == self.theme.danger || color == self.theme.danger_text;
        if icon == Icon::Trash || (icon == Icon::X && red) {
            glyph = glyph.exact();
        }
        // Drawn once in the colour's own; its alpha fades the picture.
        if color.a < 1.0 {
            glyph.opacity(color.a)
        } else {
            glyph
        }
    }

    /// One of the kit's icons as [`glyph`](Self::glyph) draws it, which
    /// plays its move ([`Icon::play`]) as the pointer comes onto it while
    /// Phoenix animations are on.
    pub fn lively<M: 'a>(self, icon: Icon, size: u32, color: Color) -> Element<'a, M> {
        let glyph = self.glyph(icon, size, color);
        // A picture of one's own in its place has no move but its own.
        let own = crate::icons::custom(icon).is_some();
        if !crate::widgets::motion::phoenix() || color.a < 1.0 || own {
            return glyph.into();
        }
        match self.icons.frames(icon, size, crate::theme::rgb(color)) {
            Some((frames, length)) => {
                crate::widgets::motion::play(glyph, frames, length, size as f32)
            }
            None => glyph.into(),
        }
    }

    /// One of the kit's icons in its own colours, `size` square, drawn once.
    pub fn drawn(self, icon: Icon, size: u32) -> Pic {
        Pic::square(self.icons.own(icon, size), size as f32)
    }
}
