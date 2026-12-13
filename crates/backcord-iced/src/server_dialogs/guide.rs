//! A Discord server's Server Guide (`state.server_guide`): its welcome,
//! its New Member To Do's, ticked once done, and its Resource Pages, each
//! opening its channel.

use backcord_core::chat::ServerGuide;
use backcord_iced_kit::{i18n::tr, widgets::scroll_view};
use iced::{
    Element, Length,
    widget::{button, column, row, text},
};

use super::{Event, NARROW, View, message};
use crate::{app::Message, form};

/// How tall the guide gets before it scrolls.
const HEIGHT: f32 = 460.0;

impl<'a> View<'a> {
    pub(super) fn guide_view(self) -> Option<Element<'a, Message>> {
        let dialog = self.cx.state.server_guide.as_ref()?;
        let theme = self.cx.look.theme;
        let close = message(Event::CloseGuide);
        let mut body = vec![self.cx.look.dialog_head(tr("Server Guide"), close.clone())];
        if dialog.loading {
            body.push(form::note(theme, tr("Loading...")));
        } else if let Some(error) = &dialog.error {
            body.push(form::note_in(
                backcord_iced_kit::i18n::t(error),
                theme.danger,
            ));
        } else if let Some(guide) = &dialog.guide {
            body.push(
                iced::widget::container(scroll_view(self.guide_body(&dialog.name, guide)))
                    .max_height(HEIGHT)
                    .into(),
            );
        } else {
            body.push(form::note(theme, tr("This server has no Server Guide.")));
        }
        Some(self.cx.look.framed(body, NARROW + 40.0, close))
    }

    fn guide_body(self, name: &str, guide: &'a ServerGuide) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut parts = column![
            text(backcord_iced_kit::i18n::t(format!("Welcome to {name}!")))
                .size(20)
                .font(backcord_iced_kit::fonts::BOLD)
                .color(theme.text)
        ]
        .spacing(10)
        .padding(iced::Padding {
            right: 12.0,
            ..iced::Padding::ZERO
        });
        if !guide.welcome.is_empty() {
            // The account's name, as Discord greets with; its id only
            // when the name isn't known yet.
            let state = &self.cx.state;
            let you = state
                .account_name
                .clone()
                .or_else(|| state.discord_user.clone())
                .unwrap_or_default();
            parts = parts.push(form::note(
                theme,
                guide.welcome.replace("[@username]", &you),
            ));
        }
        let link = |emoji: Option<&str>,
                    title: &'a str,
                    description: &'a str,
                    done: bool,
                    channel: &str| {
            let mark = if done { "✓" } else { emoji.unwrap_or("•") };
            let mut words = column![
                text(title)
                    .size(15)
                    .font(backcord_iced_kit::fonts::BOLD)
                    .color(if done { theme.muted } else { theme.text })
            ]
            .spacing(2)
            .width(Length::Fill);
            if !description.is_empty() {
                words = words.push(text(description).size(13).color(theme.muted));
            }
            let sunken = theme.sunken;
            Element::from(
                button(row![text(mark.to_owned()).size(18).color(theme.text), words].spacing(12))
                    .padding([10.0, 12.0])
                    .width(Length::Fill)
                    .on_press(message(Event::GuideChannel(channel.to_owned())))
                    .style(move |_, status| button::Style {
                        background: Some(
                            match status {
                                button::Status::Hovered | button::Status::Pressed => {
                                    theme.selection
                                }
                                _ => sunken,
                            }
                            .into(),
                        ),
                        border: iced::Border {
                            radius: 8.0.into(),
                            ..iced::Border::default()
                        },
                        ..button::Style::default()
                    }),
            )
        };
        if !guide.actions.is_empty() {
            parts = parts.push(form::heading(theme, tr("NEW MEMBER TO DO'S")));
            for task in &guide.actions {
                parts = parts.push(link(
                    task.emoji.as_deref(),
                    &task.title,
                    &task.description,
                    task.done,
                    &task.channel,
                ));
            }
            if guide.actions.iter().all(|task| task.done) {
                parts = parts.push(form::note(theme, tr("You're all set!")));
            }
        }
        if !guide.resources.is_empty() {
            parts = parts.push(form::heading(theme, tr("RESOURCE PAGES")));
            for page in &guide.resources {
                parts = parts.push(link(
                    None,
                    &page.title,
                    &page.description,
                    false,
                    &page.channel,
                ));
            }
        }
        parts.into()
    }
}
