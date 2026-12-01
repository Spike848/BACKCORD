//! Integrations' Webhooks, with Discord's words: New Webhook, then each
//! webhook with who made it and when, the open one with its name, its
//! channel, Copy Webhook URL, Delete Webhook and Save Changes. A server's
//! settings list the server's ([`View::webhooks_page`]), and a channel's
//! Integrations the channel's (`channel_settings`), both through [`Hooks`].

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
    look::Look,
    style::rounded,
    widgets::scroll_view,
};

/// Delete Webhook's dialog.
const DIALOG: f32 = 440.0;

fn webhook(input: WebhookInput) -> Message {
    message(Settings::Webhook(input))
}

fn copy(url: String) -> Message {
    message(Settings::CopyWebhook(url))
}

fn channel_list() -> Message {
    message(Settings::Drop(Drop::WebhookChannel))
}

/// A list of webhooks as a page shows it, and what it sends: each input,
/// copying a webhook's address, and opening or closing the open one's
/// channel list, which is open with `open`.
pub(crate) struct Hooks<'a> {
    pub look: Look<'a>,
    pub page: &'a WebhooksPage,
    /// The text channels a webhook may post in, by Discord id, with their
    /// names.
    pub channels: Vec<(String, String)>,
    pub input: fn(WebhookInput) -> Message,
    pub copy: fn(String) -> Message,
    pub channel_list: fn() -> Message,
    pub open: bool,
}

impl<'a> Hooks<'a> {
    /// Discord's description, New Webhook, and the list.
    pub(crate) fn view(&self) -> Element<'a, Message> {
        let theme = self.look.theme;
        let page = self.page;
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
                (!page.busy && !self.channels.is_empty())
                    .then(|| (self.input)(WebhookInput::Create)),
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
            list = list.push(self.card(hook));
        }
        parts
            .push(scroll_view(list).height(Length::Fill))
            .height(Length::Fill)
            .into()
    }

    /// A webhook's card: its name and who made it when, opening on a press
    /// to its fields.
    fn card(&self, hook: &'a Webhook) -> Element<'a, Message> {
        let theme = self.look.theme;
        let page = self.page;
        let input = self.input;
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
        .on_press(input(WebhookInput::Open(hook.id.clone())));
        let mut card = column![head];
        if let Some(draft) = page.open.as_ref().filter(|open| open.id == hook.id) {
            let ready = !page.busy;
            let channels = &self.channels;
            let current = channels.iter().position(|(id, _)| *id == draft.channel);
            let ids: Vec<String> = channels.iter().map(|(id, _)| id.clone()).collect();
            let channel = form::dropdown(
                channels
                    .iter()
                    .map(|(_, name)| format!("#{name}"))
                    .collect(),
                current,
                self.open,
                (self.channel_list)(),
                move |index| input(WebhookInput::Channel(ids[index].clone())),
            )
            .enabled(ready)
            .view(self.look);
            let mut buttons = row![].spacing(form::TIGHT).align_y(Alignment::Center);
            if let Some(url) = &hook.url {
                buttons = buttons.push(action(
                    theme,
                    backcord_iced_kit::i18n::tr("Copy Webhook URL"),
                    Kind::Plain,
                    Some((self.copy)(url.clone())),
                ));
            }
            buttons = buttons
                .push(Space::new().width(Length::Fill))
                .push(action(
                    theme,
                    backcord_iced_kit::i18n::tr("Delete Webhook"),
                    Kind::Danger,
                    ready.then(|| input(WebhookInput::Delete)),
                ))
                .push(action(
                    theme,
                    backcord_iced_kit::i18n::tr("Save Changes"),
                    Kind::Primary,
                    (ready && page.change().is_some()).then(|| input(WebhookInput::Save)),
                ));
            card = card.push(
                column![
                    form::heading(theme, backcord_iced_kit::i18n::tr("NAME")),
                    form::entry(theme, "webhook-name", "", &draft.name).on_input_maybe(
                        ready.then_some(move |name: String| {
                            input(WebhookInput::Name(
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
    pub(crate) fn delete_dialog(&self) -> Option<Element<'a, Message>> {
        let page = self.page;
        let hook = page.opened().filter(|_| page.deleting)?;
        let theme = self.look.theme;
        let input = self.input;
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
                (!page.busy).then(|| input(WebhookInput::Cancel)),
            )
            .into(),
            action(
                theme,
                backcord_iced_kit::i18n::tr("Delete"),
                Kind::Danger,
                (!page.busy).then(|| input(WebhookInput::Confirm)),
            )
            .into(),
        ]));
        Some(dialog::panel(
            theme,
            body.into(),
            DIALOG,
            None,
            input(WebhookInput::Cancel),
        ))
    }
}

impl<'a> View<'a> {
    /// The server's webhooks, any of its text channels to post in.
    fn hooks(self, page: &'a WebhooksPage, channels: Vec<(String, String)>) -> Hooks<'a> {
        Hooks {
            look: self.cx.look,
            page,
            channels,
            input: webhook,
            copy,
            channel_list,
            open: self.s.open == Some(Drop::WebhookChannel),
        }
    }

    /// Webhooks: Discord's description, New Webhook, and the list.
    pub(super) fn webhooks_page(
        self,
        core: &'a ServerSettings,
        page: &'a WebhooksPage,
    ) -> Element<'a, Message> {
        self.hooks(page, self.cx.app.webhook_channels(&core.server))
            .view()
    }

    /// Delete Webhook's question.
    pub(super) fn webhook_dialog(self, page: &'a WebhooksPage) -> Option<Element<'a, Message>> {
        self.hooks(page, vec![]).delete_dialog()
    }
}
