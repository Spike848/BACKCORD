//! Official Messages: the colour a verified server's official messages show
//! in, with a preview, as Discord's client sets it. The bar saves it.

use backcord_core::application::{
    OFFICIAL_DEFAULT_COLOR, OfficialPage, ROLE_COLORS, ServerSettings, SettingsChoice, SettingsText,
};
use iced::{
    Color, Element, Length,
    widget::{Space, button, container, row, text},
};

use super::View;
use super::{Event, message};
use crate::{app::Message, form, pictures::Icon, style::hex};

/// A swatch, square.
const SWATCH: f32 = 32.0;

impl<'a> View<'a> {
    /// Official Messages: what they are, how one looks in the chosen colour,
    /// and the colour, from Discord's default, swatches or six hex digits.
    pub(super) fn official_page(
        self,
        core: &'a ServerSettings,
        page: &'a OfficialPage,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let ready = !core.saving;
        let shown = page.shown();
        let tint = move |alpha: f32| Color {
            a: alpha,
            ..hex(shown)
        };
        let preview = container(
            row![
                container(Space::new().width(4).height(Length::Fill))
                    .style(move |_| container::Style::default().background(hex(shown))),
                text(backcord_iced_kit::i18n::tr(
                    "This is how an official message of your server looks."
                ))
                .size(14)
                .color(hex(shown)),
            ]
            .spacing(10),
        )
        .padding(10)
        .style(move |_| container::Style::default().background(tint(0.1)));
        let swatch = |color: u32| {
            let chosen = page.color == Some(color);
            let tick: Element<'a, Message> = if chosen {
                look.glyph(Icon::Check, 14, Color::WHITE).into()
            } else {
                Space::new().into()
            };
            button(container(tick).center_x(SWATCH).center_y(SWATCH))
                .padding(0)
                .width(SWATCH)
                .height(SWATCH)
                .on_press_maybe(
                    ready.then(|| {
                        message(Event::Choose(SettingsChoice::OfficialColor(Some(color))))
                    }),
                )
                .style(move |_, _| button::Style {
                    background: Some(hex(color).into()),
                    border: crate::style::edge(if chosen { Color::WHITE } else { theme.line }, 6.0),
                    ..Default::default()
                })
        };
        // The default's own swatch sits by Default: not again among these.
        let swatches = row(ROLE_COLORS
            .iter()
            .filter(|color| **color != OFFICIAL_DEFAULT_COLOR)
            .map(|color| swatch(*color).into()))
        .spacing(8)
        .wrap();
        let default = button(text(backcord_iced_kit::i18n::tr("Default")).size(14))
            .padding([6.0, 12.0])
            .on_press_maybe(
                ready.then(|| message(Event::Choose(SettingsChoice::OfficialColor(None)))),
            );
        form::page(vec![
            form::title(theme, backcord_iced_kit::i18n::tr("Official Messages")),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "Official messages are announcements from your server's team, shown to members in a colour of your choice. People who can manage official messages mark a message from its menu.",
                ),
            ),
            preview.into(),
            form::group([
                form::heading(theme, backcord_iced_kit::i18n::tr("COLOR")),
                row![default, swatch(OFFICIAL_DEFAULT_COLOR)]
                    .spacing(8)
                    .into(),
                swatches.into(),
                form::entry(theme, "official-color", "3498db", &page.hex)
                    .on_input_maybe(
                        ready.then_some(|text| {
                            message(Event::Write(SettingsText::OfficialColor, text))
                        }),
                    )
                    .into(),
            ]),
        ])
    }
}
