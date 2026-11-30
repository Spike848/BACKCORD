//! Discord Phoenix's type scale, as its client defines it: each text
//! style's size, line height and weight, and the face it's set in. Read
//! from the Phoenix client's own style table (its `heading-xs/medium` to
//! `display-marketing-header`), in the same order; only the numbers are
//! taken. Phoenix sets its display and Nitro styles in a display face
//! BACKCORD doesn't ship: those take the interface's face, bold.

use iced::{
    Font,
    font::Weight,
    widget::text::{LineHeight, Text},
};

/// Which face a style is set in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    /// The interface's face.
    Sans,
    /// Phoenix's display face: the interface's, here.
    Display,
    /// Monospace, for code.
    Mono,
}

/// One of Phoenix's text styles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Type {
    HeadingXsMedium,
    HeadingXsSemibold,
    HeadingSmMedium,
    HeadingSmSemibold,
    HeadingMdMedium,
    HeadingMdSemibold,
    HeadingLgMedium,
    HeadingLgSemibold,
    HeadingXlMedium,
    HeadingXlSemibold,
    HeadingXxlMedium,
    HeadingXxlSemibold,
    BodyXsNormal,
    BodyXsMedium,
    BodyXsSemibold,
    BodySmNormal,
    BodySmMedium,
    BodySmSemibold,
    BodyMdNormal,
    BodyMdMedium,
    BodyMdSemibold,
    BodyLgNormal,
    BodyLgMedium,
    BodyLgSemibold,
    FootnoteNormal,
    FootnoteMedium,
    FootnoteSemibold,
    DisplayXs,
    DisplaySm,
    DisplayMd,
    DisplayLg,
    NitroXs,
    NitroSm,
    NitroMd,
    NitroLg,
    MonoMdNormal,
    MonoMdBold,
    DisplayMarketingHeader,
}

/// A style's numbers: size and line height in pixels, weight (400 to 700),
/// letter spacing in pixels, and face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spec {
    pub size: f32,
    pub line_height: f32,
    pub weight: u16,
    pub spacing: f32,
    pub face: Face,
}

const fn spec(size: f32, line_height: f32, weight: u16, face: Face) -> Spec {
    Spec {
        size,
        line_height,
        weight,
        spacing: 0.0,
        face,
    }
}

impl Type {
    /// Every style, in Phoenix's order.
    pub const ALL: [Type; 38] = [
        Type::HeadingXsMedium,
        Type::HeadingXsSemibold,
        Type::HeadingSmMedium,
        Type::HeadingSmSemibold,
        Type::HeadingMdMedium,
        Type::HeadingMdSemibold,
        Type::HeadingLgMedium,
        Type::HeadingLgSemibold,
        Type::HeadingXlMedium,
        Type::HeadingXlSemibold,
        Type::HeadingXxlMedium,
        Type::HeadingXxlSemibold,
        Type::BodyXsNormal,
        Type::BodyXsMedium,
        Type::BodyXsSemibold,
        Type::BodySmNormal,
        Type::BodySmMedium,
        Type::BodySmSemibold,
        Type::BodyMdNormal,
        Type::BodyMdMedium,
        Type::BodyMdSemibold,
        Type::BodyLgNormal,
        Type::BodyLgMedium,
        Type::BodyLgSemibold,
        Type::FootnoteNormal,
        Type::FootnoteMedium,
        Type::FootnoteSemibold,
        Type::DisplayXs,
        Type::DisplaySm,
        Type::DisplayMd,
        Type::DisplayLg,
        Type::NitroXs,
        Type::NitroSm,
        Type::NitroMd,
        Type::NitroLg,
        Type::MonoMdNormal,
        Type::MonoMdBold,
        Type::DisplayMarketingHeader,
    ];

    /// Its numbers, as Phoenix's table has them.
    pub const fn spec(self) -> Spec {
        use Face::{Display, Mono, Sans};
        match self {
            Type::HeadingXsMedium => spec(14.0, 18.0, 500, Sans),
            Type::HeadingXsSemibold => spec(14.0, 18.0, 600, Sans),
            Type::HeadingSmMedium => spec(16.0, 20.0, 500, Sans),
            Type::HeadingSmSemibold => spec(16.0, 20.0, 600, Sans),
            Type::HeadingMdMedium => spec(18.0, 22.0, 500, Sans),
            Type::HeadingMdSemibold => spec(18.0, 22.0, 600, Sans),
            Type::HeadingLgMedium => spec(20.0, 24.0, 500, Sans),
            Type::HeadingLgSemibold => spec(20.0, 24.0, 600, Sans),
            Type::HeadingXlMedium => spec(24.0, 32.0, 500, Sans),
            Type::HeadingXlSemibold => spec(24.0, 32.0, 600, Sans),
            Type::HeadingXxlMedium => spec(32.0, 40.0, 500, Sans),
            Type::HeadingXxlSemibold => spec(32.0, 40.0, 600, Sans),
            Type::BodyXsNormal => spec(12.0, 16.0, 400, Sans),
            Type::BodyXsMedium => spec(12.0, 16.0, 500, Sans),
            Type::BodyXsSemibold => spec(12.0, 16.0, 600, Sans),
            Type::BodySmNormal => spec(14.0, 18.0, 400, Sans),
            Type::BodySmMedium => spec(14.0, 18.0, 500, Sans),
            Type::BodySmSemibold => spec(14.0, 18.0, 600, Sans),
            Type::BodyMdNormal => spec(16.0, 20.0, 400, Sans),
            Type::BodyMdMedium => spec(16.0, 20.0, 500, Sans),
            Type::BodyMdSemibold => spec(16.0, 20.0, 600, Sans),
            Type::BodyLgNormal => spec(20.0, 24.0, 400, Sans),
            Type::BodyLgMedium => spec(20.0, 24.0, 500, Sans),
            Type::BodyLgSemibold => spec(20.0, 24.0, 600, Sans),
            Type::FootnoteNormal => spec(10.0, 12.0, 400, Sans),
            Type::FootnoteMedium => spec(10.0, 12.0, 500, Sans),
            Type::FootnoteSemibold => spec(10.0, 12.0, 600, Sans),
            Type::DisplayXs | Type::NitroXs => spec(16.0, 18.0, 700, Display),
            Type::DisplaySm | Type::NitroSm => spec(24.0, 26.0, 700, Display),
            Type::DisplayMd | Type::NitroMd => spec(32.0, 34.0, 700, Display),
            Type::DisplayLg | Type::NitroLg => spec(44.0, 44.0, 700, Display),
            Type::MonoMdNormal => spec(12.0, 16.0, 400, Mono),
            Type::MonoMdBold => spec(12.0, 16.0, 700, Mono),
            Type::DisplayMarketingHeader => Spec {
                spacing: -3.0,
                ..spec(42.0, 46.2, 700, Display)
            },
        }
    }

    /// Its name, as Phoenix's playground lists it.
    pub const fn name(self) -> &'static str {
        match self {
            Type::HeadingXsMedium => "heading-xs/medium",
            Type::HeadingXsSemibold => "heading-xs/semibold",
            Type::HeadingSmMedium => "heading-sm/medium",
            Type::HeadingSmSemibold => "heading-sm/semibold",
            Type::HeadingMdMedium => "heading-md/medium",
            Type::HeadingMdSemibold => "heading-md/semibold",
            Type::HeadingLgMedium => "heading-lg/medium",
            Type::HeadingLgSemibold => "heading-lg/semibold",
            Type::HeadingXlMedium => "heading-xl/medium",
            Type::HeadingXlSemibold => "heading-xl/semibold",
            Type::HeadingXxlMedium => "heading-xxl/medium",
            Type::HeadingXxlSemibold => "heading-xxl/semibold",
            Type::BodyXsNormal => "body-xs/normal",
            Type::BodyXsMedium => "body-xs/medium",
            Type::BodyXsSemibold => "body-xs/semibold",
            Type::BodySmNormal => "body-sm/normal",
            Type::BodySmMedium => "body-sm/medium",
            Type::BodySmSemibold => "body-sm/semibold",
            Type::BodyMdNormal => "body-md/normal",
            Type::BodyMdMedium => "body-md/medium",
            Type::BodyMdSemibold => "body-md/semibold",
            Type::BodyLgNormal => "body-lg/normal",
            Type::BodyLgMedium => "body-lg/medium",
            Type::BodyLgSemibold => "body-lg/semibold",
            Type::FootnoteNormal => "footnote/normal",
            Type::FootnoteMedium => "footnote/medium",
            Type::FootnoteSemibold => "footnote/semibold",
            Type::DisplayXs => "display-xs",
            Type::DisplaySm => "display-sm",
            Type::DisplayMd => "display-md",
            Type::DisplayLg => "display-lg",
            Type::NitroXs => "nitro-xs",
            Type::NitroSm => "nitro-sm",
            Type::NitroMd => "nitro-md",
            Type::NitroLg => "nitro-lg",
            Type::MonoMdNormal => "mono-md/normal",
            Type::MonoMdBold => "mono-md/bold",
            Type::DisplayMarketingHeader => "display-marketing-header",
        }
    }

    /// The font it's drawn in.
    pub fn font(self) -> Font {
        let spec = self.spec();
        let weight = crate::fonts::font_weight(spec.weight);
        match spec.face {
            Face::Mono => Font {
                weight,
                ..Font::MONOSPACE
            },
            Face::Sans | Face::Display => Font {
                weight,
                ..crate::fonts::REGULAR
            },
        }
    }

    /// `text` set in it: its font, size and line height.
    pub fn text<'a, Theme, Renderer>(
        self,
        text: Text<'a, Theme, Renderer>,
    ) -> Text<'a, Theme, Renderer>
    where
        Theme: iced::widget::text::Catalog + 'a,
        Renderer: iced::advanced::text::Renderer<Font = Font>,
    {
        let spec = self.spec();
        text.font(self.font())
            .size(spec.size)
            .line_height(LineHeight::Absolute(spec.line_height.into()))
    }
}

/// A weight's name, for a font's weight.
pub fn weight_name(weight: Weight) -> &'static str {
    match weight {
        Weight::Normal => "normal",
        Weight::Medium => "medium",
        Weight::Semibold => "semibold",
        Weight::Bold => "bold",
        _ => "other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scale_is_phoenixs() {
        assert_eq!(Type::ALL.len(), 38);
        let mut names = std::collections::HashSet::new();
        for style in Type::ALL {
            let spec = style.spec();
            assert!(names.insert(style.name()), "{} twice", style.name());
            assert!(spec.line_height >= spec.size, "{}", style.name());
            assert!((400..=700).contains(&spec.weight));
            // Each name says its weight, where it has one.
            if let Some((_, weight)) = style.name().split_once('/') {
                assert_eq!(
                    weight,
                    weight_name(crate::fonts::font_weight(spec.weight)),
                    "{}",
                    style.name()
                );
            }
        }
        assert_eq!(Type::BodyMdNormal.spec(), spec(16.0, 20.0, 400, Face::Sans));
        assert_eq!(
            Type::HeadingXlSemibold.spec(),
            spec(24.0, 32.0, 600, Face::Sans)
        );
        assert_eq!(Type::FootnoteNormal.spec().size, 10.0);
        assert_eq!(Type::MonoMdBold.font().family, Font::MONOSPACE.family);
        assert_eq!(Type::DisplayMarketingHeader.spec().spacing, -3.0);
    }
}
