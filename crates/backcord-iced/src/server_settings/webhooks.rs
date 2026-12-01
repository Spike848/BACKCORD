//! Integrations' Webhooks, with Discord's words: New Webhook, then each
//! webhook with who made it and when, the open one with its name, its
//! channel, Copy Webhook URL, Delete Webhook and Save Changes.

use backcord_core::{
    application::{ServerSettings, WEBHOOK_NAME_LIMIT, WebhookInput, WebhooksPage},
    chat::Webhook,
    clock,
};
use iced::{
    Alignment, Element, Length,
    widget::{Space, button, column, container, row, text},
};

use super::View;
use super::{Drop, Event as Settings, message};
use crate::{
    app::Message,
    controls::{Kind, action},
    dialog,
    fonts::BOLD,
    form,
    style::rounded,
    widgets::scroll_view,
};

/// Delete Webhook's dialog.
const DIALOG: f32 = 440.0;

fn webhook(input: WebhookInput) -> Message {
    message(Settings::Webhook(input))
}

impl<'a> View<'a> {
    /// Webhooks: Discord's description, New Webhook, and the list.
    pub(super) fn webhooks_page(
        self,
        core: &'a ServerSettings,
        page: &'a WebhooksPage,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let channels = self.cx.app.webhook_channels(&core.server);
        let mut parts = column![
            form::title(theme, backcord_iced_kit::i18n::tr("Webhooks")),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "Webhooks are a simple way to post messages from other apps and websites into Discord using internet magic."
                ),
            ),
            row![action(
                theme,
                backcord_iced_kit::i18n::tr("New Webhook"),
                Kind::Primary,
                (!page.busy && !channels.is_empty()).then(|| webhook(WebhookInput::Create)),
            )],
        ]
        .spacing(form::GAP);
        if let Some(error) = &page.error {
            parts = parts.push(form::error(theme, backcord_iced_kit::i18n::t(error)));
        }
        if page.webhooks.is_empty() {
            return parts
                .push(form::note(
                    theme,
                    backcord_iced_kit::i18n::tr("You have no webhooks!"),
                ))
                .into();
        }
        let mut list = column![].spacing(8);
        for hook in &page.webhooks {
            list = list.push(self.webhook_card(page, hook, &channels));
        }
        parts
            .push(scroll_view(list).height(Length::Fill))
            .height(Length::Fill)
            .into()
    }

    /// A webhook's card: its name and who made it when, opening on a press
    /// to its fields.
    fn webhook_card(
        self,
        page: &'a WebhooksPage,
        hook: &'a Webhook,
        channels: &[(String, String)],
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let created = clock::date(hook.created_ms / 1000)
            .map(|day| day.format("%b %-d, %Y").to_string())
            .unwrap_or_default();
        let made = match &hook.creator {
            Some(user) => backcord_iced_kit::i18n::t(format!("Created on {created} by {user}")),
            None => backcord_iced_kit::i18n::t(format!("Created on {created}")),
        };
        let head = button(
            column![
                text(hook.name.clone())
                    .size(16)
                    .font(BOLD)
                    .color(theme.text),
                text(made).size(12).color(theme.secondary),
            ]
            .spacing(2)
            .width(Length::Fill),
        )
        .padding(12)
        .style(|_, _| button::Style::default())
        .on_press(webhook(WebhookInput::Open(hook.id.clone())));
        let mut card = column![head];
        if let Some(draft) = page.open.as_ref().filter(|open| open.id == hook.id) {
            let ready = !page.busy;
            let current = channels.iter().position(|(id, _)| *id == draft.channel);
            let ids: Vec<String> = channels.iter().map(|(id, _)| id.clone()).collect();
            let channel = form::dropdown(
                channels
                    .iter()
                    .map(|(_, name)| format!("#{name}"))
                    .collect(),
                current,
                self.s.open == Some(Drop::WebhookChannel),
                message(Settings::Drop(Drop::WebhookChannel)),
                move |index| webhook(WebhookInput::Channel(ids[index].clone())),
            )
            .enabled(ready)
            .view(self.cx.look);
            let mut buttons = row![].spacing(form::TIGHT).align_y(Alignment::Center);
            if let Some(url) = &hook.url {
                buttons = buttons.push(action(
                    theme,
                    backcord_iced_kit::i18n::tr("Copy Webhook URL"),
                    Kind::Plain,
                    Some(message(Settings::CopyWebhook(url.clone()))),
                ));
            }
            buttons = buttons
                .push(Space::new().width(Length::Fill))
                .push(action(
                    theme,
                    backcord_iced_kit::i18n::tr("Delete Webhook"),
                    Kind::Danger,
                    ready.then(|| webhook(WebhookInput::Delete)),
                ))
                .push(action(
                    theme,
                    backcord_iced_kit::i18n::tr("Save Changes"),
                    Kind::Primary,
                    (ready && page.change().is_some()).then(|| webhook(WebhookInput::Save)),
                ));
            card = card.push(
                column![
                    form::heading(theme, backcord_iced_kit::i18n::tr("NAME")),
                    form::entry(theme, "webhook-name", "", &draft.name).on_input_maybe(
                        ready.then_some(|name: String| {
                            webhook(WebhookInput::Name(
                                name.chars().take(WEBHOOK_NAME_LIMIT).collect(),
                            ))
                        })
                    ),
                    form::heading(theme, backcord_iced_kit::i18n::tr("CHANNEL")),
                    channel,
                    buttons,
                ]
                .spacing(8)
                .padding(iced::Padding {
                    bottom: 12.0,
                    left: 12.0,
                    right: 12.0,
                    top: 0.0,
                }),
            );
        }
        let sunken = theme.sunken;
        container(card)
            .width(Length::Fill)
            .style(move |_| rounded(sunken, 8))
            .into()
    }

    /// Delete Webhook's question.
    pub(super) fn webhook_dialog(self, page: &'a WebhooksPage) -> Option<Element<'a, Message>> {
        let hook = page.opened().filter(|_| page.deleting)?;
        let theme = self.cx.look.theme;
        let mut body = column![
            text(backcord_iced_kit::i18n::t(format!("Delete {}", hook.name)))
                .size(20)
                .font(BOLD)
                .color(theme.text),
            text(backcord_iced_kit::i18n::t(format!(
                "Are you sure you want to delete the {} webhook? This action cannot be undone.",
                hook.name
            )))
            .size(14)
            .color(theme.secondary),
        ]
        .spacing(12)
        .padding(16);
        if let Some(error) = &page.error {
            body = body.push(form::error(theme, backcord_iced_kit::i18n::t(error)));
        }
        body = body.push(dialog::buttons([
            action(
                theme,
                backcord_iced_kit::i18n::tr("Cancel"),
                Kind::Ghost,
                (!page.busy).then(|| webhook(WebhookInput::Cancel)),
            )
            .into(),
            action(
                theme,
                backcord_iced_kit::i18n::tr("Delete"),
                Kind::Danger,
                (!page.busy).then(|| webhook(WebhookInput::Confirm)),
            )
            .into(),
        ]));
        Some(dialog::panel(
            theme,
            body.into(),
            DIALOG,
            None,
            webhook(WebhookInput::Cancel),
        ))
    }
}
