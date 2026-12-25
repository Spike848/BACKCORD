//! Official Messages: the colour a verified server's official messages show
//! in, picked as a role's is, over a message in it on each of Discord's
//! four themes. The bar saves it.

use backcord_core::application::{
    OFFICIAL_DEFAULT_COLOR, OfficialPage, ROLE_COLORS, ServerSettings, SettingsChoice, SettingsText,
};
use backcord_iced_kit::i18n::tr;
use iced::{
    Alignment, Color, Element, Length,
    widget::{Space, button, column, container, row, text, tooltip},
};

use super::View;
use super::{Event, message};
use crate::{
    app::Message,
    controls,
    fonts::MEDIUM,
    form,
    pictures::Icon,
    style::{corners, edge, hex, rounded},
};

/// The colour's field, which takes the keys on a click on the colour shown.
pub(super) const COLOUR_FIELD: &str = "official-color";
/// The swatches, as Roles' are: Discord's default, its colours in two rows,
/// and the server's own.
const DEFAULT_SWATCH: (f32, f32) = (66.0, 50.0);
const SWATCH: f32 = 20.0;
const CUSTOM: f32 = 50.0;
const SWATCH_GAP: f32 = 10.0;
const ROW: usize = 10;
const FIELD_WIDTH: f32 = 140.0;
/// The sample's avatar.
const AVATAR: f32 = 40.0;
/// How strongly the colour tints an official message's ground, and how far
/// its words must stand out from it.
const TINT: f32 = 0.16;
const CONTRAST: f32 = 4.5;
/// A chat's ground and its names' ink on Discord's own Ash, Dark, Onyx and
/// Light, which the preview shows whatever BACKCORD's theme.
const THEMES: [(u32, u32); 4] = [
    (0x33_33_38, 0xff_ff_ff),
    (0x1a_1a_1f, 0xff_ff_ff),
    (0x00_00_00, 0xff_ff_ff),
    (0xfa_fa_fa, 0x2e_2e_33),
];

/// `share` of `over` laid on `under`.
fn blend(over: Color, under: Color, share: f32) -> Color {
    let mix = |over: f32, under: f32| over * share + under * (1.0 - share);
    Color::from_rgb(
        mix(over.r, under.r),
        mix(over.g, under.g),
        mix(over.b, under.b),
    )
}

/// How light a colour looks, 0 to 1, as WCAG counts it.
fn luminance(colour: Color) -> f32 {
    let linear = |channel: f32| {
        if channel <= 0.040_45 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(colour.r) + 0.7152 * linear(colour.g) + 0.0722 * linear(colour.b)
}

/// `colour` as words on `ground`: taken towards white on a dark ground, or
/// black on a light one, until it reads.
fn legible(colour: Color, ground: Color) -> Color {
    let under = luminance(ground);
    let towards = if under < 0.18 {
        Color::WHITE
    } else {
        Color::BLACK
    };
    (0..=20)
        .map(|step| blend(towards, colour, step as f32 / 20.0))
        .find(|ink| {
            let over = luminance(*ink);
            (over.max(under) + 0.05) / (over.min(under) + 0.05) >= CONTRAST
        })
        .unwrap_or(towards)
}

impl<'a> View<'a> {
    /// Official Messages: what they are, their colour, from Discord's
    /// default, swatches or six hex digits, and how one looks in it.
    pub(super) fn official_page(
        self,
        core: &'a ServerSettings,
        page: &'a OfficialPage,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        column![
            column![
                form::headline(theme, tr("Official Messages")),
                text(tr(
                    "Set the highlight and text color used for official messages made by user roles that have the qualifying permission.",
                ))
                .size(14)
                .font(MEDIUM)
                .color(theme.secondary),
            ]
            .spacing(form::GAP),
            form::group([
                form::label(theme, tr("Highlight color")),
                self.official_colours(page, !core.saving),
            ]),
            form::group([
                form::label(theme, tr("Preview")),
                self.official_preview(hex(page.shown())),
            ]),
        ]
        .spacing(40)
        .width(Length::Fill)
        .into()
    }

    /// The colours: Discord's default, its colours in a bright row and a
    /// dark one, and the server's own, written as six hex digits.
    fn official_colours(self, page: &'a OfficialPage, ready: bool) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let swatch = |words: String,
                      chosen: bool,
                      colour: u32,
                      (width, height): (f32, f32),
                      face: Option<(Icon, u32)>,
                      press: Message|
         -> Element<'a, Message> {
            let ground = hex(colour);
            // Dark on a colour white wouldn't show on.
            let ink = if luminance(ground) > 0.6 {
                Color::BLACK
            } else {
                Color::WHITE
            };
            let face: Element<'a, Message> = match face {
                Some((icon, size)) => look.glyph(icon, size, ink).into(),
                None => Space::new().into(),
            };
            crate::widgets::press::press(
                words,
                crate::widgets::press::Role::Option { chosen },
                theme.accent,
                ready.then(|| press.clone()),
            )
            .round(4.0, -1.0)
            .wrap(
                button(container(face).center_x(width).center_y(height))
                    .padding(0)
                    .width(width)
                    .height(height)
                    .on_press_maybe(ready.then_some(press))
                    .style(move |_, _| button::Style {
                        background: Some(ground.into()),
                        border: crate::style::round(4),
                        ..Default::default()
                    }),
            )
        };
        let choose =
            |colour: Option<u32>| message(Event::Choose(SettingsChoice::OfficialColor(colour)));
        let swatches = |colours: &[u32]| {
            row(colours.iter().map(|colour| {
                let chosen = page.color == Some(*colour);
                swatch(
                    format!("#{colour:06x}"),
                    chosen,
                    *colour,
                    (SWATCH, SWATCH),
                    chosen.then_some((Icon::Check, 14)),
                    choose(Some(*colour)),
                )
            }))
            .spacing(SWATCH_GAP)
        };
        let named = |swatch: Element<'a, Message>, words: &'static str| {
            tooltip(
                swatch,
                controls::tip(theme, tr(words)),
                tooltip::Position::Bottom,
            )
            .gap(6)
        };
        let own = page.color.filter(|colour| !ROLE_COLORS.contains(colour));
        let picks = row![
            named(
                swatch(
                    tr("Default").to_owned(),
                    page.color.is_none(),
                    OFFICIAL_DEFAULT_COLOR,
                    DEFAULT_SWATCH,
                    page.color.is_none().then_some((Icon::Check, 20)),
                    choose(None),
                ),
                "Default",
            ),
            column![swatches(&ROLE_COLORS[..ROW]), swatches(&ROLE_COLORS[ROW..])]
                .spacing(SWATCH_GAP),
            named(
                swatch(
                    tr("Custom Color").to_owned(),
                    own.is_some(),
                    own.unwrap_or_else(|| page.shown()),
                    (CUSTOM, CUSTOM),
                    Some((
                        if own.is_some() {
                            Icon::Check
                        } else {
                            Icon::Eyedropper
                        },
                        20,
                    )),
                    message(Event::OwnColour),
                ),
                "Custom Color",
            ),
        ]
        .spacing(SWATCH_GAP)
        .align_y(Alignment::Center);
        column![
            picks,
            form::entry(theme, COLOUR_FIELD, "3498db", &page.hex)
                .width(FIELD_WIDTH)
                .on_input_maybe(
                    ready
                        .then_some(|text| message(Event::Write(SettingsText::OfficialColor, text))),
                ),
        ]
        .spacing(SWATCH_GAP)
        .into()
    }

    /// One official message on each of Discord's themes, in one frame.
    fn official_preview(self, colour: Color) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let last = THEMES.len() - 1;
        let samples = THEMES.iter().enumerate().map(|(index, (ground, names))| {
            let (ground, names) = (hex(*ground), hex(*names));
            let tinted = blend(colour, ground, TINT);
            let sample = row![
                self.cx.avatar(None, "Wumpus", AVATAR, AVATAR / 2.0, 1.0),
                column![
                    row![
                        text("Wumpus").size(16).font(MEDIUM).color(names),
                        text("12:00").size(12).color(blend(names, ground, 0.6)),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    text(tr("rocks are really old"))
                        .size(16)
                        .color(legible(colour, tinted)),
                ]
                .spacing(2),
            ]
            .spacing(form::GAP)
            .align_y(Alignment::Center);
            let top = if index == 0 { 8.0 } else { 0.0 };
            let foot = if index == last { 8.0 } else { 0.0 };
            // The tint runs across the chat, whose own ground shows over
            // and under it.
            container(
                container(sample)
                    .padding([8, 16])
                    .width(Length::Fill)
                    .style(move |_| rounded(tinted, 0)),
            )
            .padding([16, 0])
            .width(Length::Fill)
            .style(move |_| rounded(ground, corners([top, top, foot, foot])))
            .into()
        });
        let line = theme.line;
        container(column(samples))
            .padding(1)
            .width(Length::Fill)
            .style(move |_| container::Style {
                border: edge(line, 8.0),
                ..Default::default()
            })
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_official_messages_words_read_on_every_theme() {
        for colour in ROLE_COLORS.into_iter().chain([0x00_00_00, 0xff_ff_ff]) {
            for (ground, _) in THEMES {
                let tinted = blend(hex(colour), hex(ground), TINT);
                let (ink, under) = (luminance(legible(hex(colour), tinted)), luminance(tinted));
                let contrast = (ink.max(under) + 0.05) / (ink.min(under) + 0.05);
                assert!(
                    contrast >= CONTRAST,
                    "{colour:06x} on {ground:06x}: {contrast}"
                );
            }
        }
    }
}
