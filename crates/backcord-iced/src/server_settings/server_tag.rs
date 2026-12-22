//! Server Tag: Enable Server Tag, the tag as members will wear it, and
//! its name, badge and colours, as Discord's client shows them. Each edits
//! the core's draft, which the bar saves.

use backcord_core::application::{
    ServerSettings, SettingsChoice, SettingsText, SettingsToggle, TAG_PALETTES, TagPage,
};
use iced::{
    Color, Element,
    widget::{Space, button, container, row, tooltip},
};

use super::View;
use super::{Drop, Event, message};
use crate::{app::Message, fonts::SEMIBOLD, form, looks::Chip, pictures::Icon, style::hex};

/// A palette's swatch, square.
const SWATCH: f32 = 40.0;

impl<'a> View<'a> {
    /// Server Tag: what it is, its switch, then while it's on the tag as
    /// it shows, its name, its badge from those the server may use, and
    /// Discord's colour pairs.
    pub(super) fn server_tag_page(
        self,
        core: &'a ServerSettings,
        page: &'a TagPage,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let ready = !core.saving;
        let mut parts = vec![
            form::title(theme, backcord_iced_kit::i18n::tr("Server Tag")),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "Create a tag that your server members can display next to their name! Anyone outside your server can view your Server Profile through the Server Tag, and if applications are enabled, they can apply to join.",
                ),
            ),
            form::switch(
                backcord_iced_kit::i18n::tr("Enable Server Tag"),
                page.enabled,
                ready.then(|| message(Event::Toggle(SettingsToggle::ServerTag))),
            )
            .view(look),
        ];
        if !page.enabled {
            return form::page(parts);
        }
        // Discord draws the badge as it's saved: the one it has shows
        // until another badge or colours are chosen.
        let kept = page.badge == page.original.badge
            && page.original.primary.as_deref() == Some(page.primary.as_str())
            && page.original.secondary.as_deref() == Some(page.secondary.as_str());
        let badge = page.original.badge_url.as_deref().filter(|_| kept);
        let letters = page.tag.trim();
        if !letters.is_empty() {
            parts.push(self.cx.tag_chip(
                letters,
                badge,
                Chip {
                    size: 14.0,
                    font: SEMIBOLD,
                    height: 24.0,
                    pad: 8.0,
                    radius: 4.0,
                    fill: theme.raised,
                    ink: theme.text,
                },
                1.0,
            ));
        }
        let badges: Vec<(u8, &str)> = page.badges().collect();
        let chosen = badges.iter().position(|(badge, _)| *badge == page.badge);
        let names = badges
            .iter()
            .map(|(_, name)| backcord_iced_kit::i18n::tr(name).to_owned())
            .collect();
        let offered: Vec<u8> = badges.iter().map(|(badge, _)| *badge).collect();
        let badge_drop = form::dropdown(
            names,
            chosen,
            self.s.open == Some(Drop::TagBadge),
            message(Event::Drop(Drop::TagBadge)),
            move |index| message(Event::Choose(SettingsChoice::TagBadge(offered[index]))),
        )
        .enabled(ready)
        .view(look);
        let palette = page.palette();
        let swatches = row(TAG_PALETTES.iter().enumerate().map(
            |(index, (primary, secondary, first, second))| {
                self.tag_swatch(
                    colour(primary),
                    colour(secondary),
                    palette == Some(index),
                    backcord_iced_kit::i18n::t(format!(
                        "Primary color: {}, secondary color: {}",
                        backcord_iced_kit::i18n::tr(first),
                        backcord_iced_kit::i18n::tr(second)
                    )),
                    ready.then(|| message(Event::Choose(SettingsChoice::TagColors(index)))),
                )
            },
        ))
        .spacing(8)
        .wrap();
        parts.extend([
            form::group([
                form::heading(theme, backcord_iced_kit::i18n::tr("CHOOSE NAME")),
                form::note(
                    theme,
                    backcord_iced_kit::i18n::tr(
                        "You may use max 4 characters, alphabet and numbers.",
                    ),
                ),
                form::entry(theme, "server-tag-name", "", &page.tag)
                    .on_input_maybe(
                        ready.then_some(|text| message(Event::Write(SettingsText::Tag, text))),
                    )
                    .into(),
            ]),
            form::group([
                form::heading(theme, backcord_iced_kit::i18n::tr("CHOOSE BADGE")),
                badge_drop,
            ]),
            form::group([
                form::heading(theme, backcord_iced_kit::i18n::tr("CHOOSE COLOR")),
                swatches.into(),
            ]),
        ]);
        form::page(parts)
    }

    /// A palette: its two colours side by side, ticked while chosen, named
    /// in its tip.
    fn tag_swatch(
        self,
        primary: Color,
        secondary: Color,
        chosen: bool,
        name: String,
        press: Option<Message>,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let half = |ground: Color| {
            container(Space::new())
                .width(SWATCH / 2.0)
                .height(SWATCH)
                .style(move |_| container::Style::default().background(ground))
        };
        let tick: Element<'a, Message> = if chosen {
            look.glyph(Icon::Check, 16, Color::WHITE).into()
        } else {
            Space::new().into()
        };
        let face = iced::widget::stack![
            row![half(primary), half(secondary)],
            container(tick).center_x(SWATCH).center_y(SWATCH)
        ];
        let edge = if chosen {
            look.theme.text
        } else {
            look.theme.line
        };
        let swatch = button(face)
            .padding(0)
            .width(SWATCH)
            .height(SWATCH)
            .clip(true)
            .on_press_maybe(press)
            .style(move |_, _| button::Style {
                border: crate::style::edge(edge, 6.0),
                ..Default::default()
            });
        tooltip(
            swatch,
            crate::controls::tip(look.theme, name),
            tooltip::Position::Top,
        )
        .gap(6)
        .into()
    }
}

/// A palette's `#rrggbb` as a colour.
fn colour(code: &str) -> Color {
    hex(u32::from_str_radix(code.trim_start_matches('#'), 16).unwrap_or_default())
}
