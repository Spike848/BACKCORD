//! Integrations' Webhooks, with Discord's words: New Webhook, then each
//! webhook with who made it and when, the open one with its name, its
//! channel, Copy Webhook URL, Delete Webhook and Save Changes. A server's
//! settings list the server's ([`View::webhooks_page`]), and a channel's
//! Integrations the channel's (`channel_settings`), both through [`Hooks`].
//! A server's also has Channels Followed, each with Unfollow, and Bots and
//! Apps, each app opening to its permissions and Remove App.

use backcord_core::{
    application::{
        IntegrationsTab, ROLE_PERMISSIONS, ServerSettings, WEBHOOK_NAME_LIMIT, WebhookInput,
        WebhooksPage,
    },
    chat::{ServerApp, Webhook},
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

/// An app's icon on Bots and Apps.
const APP_ICON: f32 = 32.0;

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
    /// A server's, whose followed channels Channels Followed lists apart.
    pub server: bool,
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
        let server = self.server;
        let hooks = page
            .webhooks
            .iter()
            .filter(|hook| !server || hook.kind != 2);
        if hooks.clone().next().is_none() {
            return parts
                .push(form::note(
                    theme,
                    backcord_iced_kit::i18n::tr("You have no webhooks!"),
                ))
                .into();
        }
        let mut list = column![].spacing(8);
        for hook in hooks {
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
        // A followed channel's is Unfollow's, in Discord's words.
        let followed = hook.kind == 2;
        let (title, question, yes) = if followed {
            (
                backcord_iced_kit::i18n::t(format!("Unfollow {}", hook.name)),
                backcord_iced_kit::i18n::tr(
                    "Are you sure you want to unfollow this channel? You can refollow it in the future by visiting the server it's from.",
                )
                .to_owned(),
                backcord_iced_kit::i18n::tr("Unfollow"),
            )
        } else {
            (
                backcord_iced_kit::i18n::t(format!("Delete {}", hook.name)),
                backcord_iced_kit::i18n::t(format!(
                    "Are you sure you want to delete the {} webhook? This action cannot be undone.",
                    hook.name
                )),
                backcord_iced_kit::i18n::tr("Delete"),
            )
        };
        let mut body = column![
            text(title).size(20).font(BOLD).color(theme.text),
            text(question).size(14).color(theme.secondary),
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
                yes,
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
            server: true,
        }
    }

    /// Integrations: its parts as tabs, Bots and Apps once Discord has
    /// listed apps, over the open one's.
    pub(super) fn webhooks_page(
        self,
        core: &'a ServerSettings,
        page: &'a WebhooksPage,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let channels = self.cx.app.webhook_channels(&core.server);
        let apps = page.apps.as_ref().is_some_and(|apps| !apps.is_empty());
        let mut tabs = row![].spacing(form::TIGHT);
        for (tab, label) in [
            (IntegrationsTab::Webhooks, "Webhooks"),
            (IntegrationsTab::Followed, "Channels Followed"),
            (IntegrationsTab::Apps, "Bots and Apps"),
        ] {
            if tab == IntegrationsTab::Apps && !apps && page.tab != tab {
                continue;
            }
            let kind = if tab == page.tab {
                Kind::Primary
            } else {
                Kind::Plain
            };
            tabs = tabs.push(action(
                theme,
                backcord_iced_kit::i18n::tr(label),
                kind,
                (!page.busy).then(|| webhook(WebhookInput::Tab(tab))),
            ));
        }
        let shown = match page.tab {
            IntegrationsTab::Webhooks => self.hooks(page, channels).view(),
            IntegrationsTab::Followed => self.followed(page, &channels),
            IntegrationsTab::Apps => self.apps(&core.server, page),
        };
        column![tabs, shown]
            .spacing(form::GAP)
            .height(Length::Fill)
            .into()
    }

    /// Channels Followed: each announcement channel the server follows,
    /// where it posts, and Unfollow.
    fn followed(
        self,
        page: &'a WebhooksPage,
        channels: &[(String, String)],
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut parts = column![
            form::title(theme, backcord_iced_kit::i18n::tr("Channels Followed")),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "Updates from these announcement channels will get sent directly into your server."
                ),
            ),
        ]
        .spacing(form::GAP);
        if let Some(error) = &page.error {
            parts = parts.push(form::error(theme, backcord_iced_kit::i18n::t(error)));
        }
        let mut list = column![].spacing(8);
        let sunken = theme.sunken;
        for hook in page.webhooks.iter().filter(|hook| hook.kind == 2) {
            let source = match (&hook.source_guild, &hook.source_channel) {
                (Some(guild), Some(channel)) => format!("{guild} #{channel}"),
                _ => hook.name.clone(),
            };
            let target = channels
                .iter()
                .find(|(id, _)| *id == hook.channel)
                .map_or_else(
                    || backcord_iced_kit::i18n::tr("Unknown channel").to_owned(),
                    |(_, name)| format!("#{name}"),
                );
            let card = row![
                column![
                    text(source).size(16).font(BOLD).color(theme.text),
                    text(backcord_iced_kit::i18n::t(format!("Posting to {target}")))
                        .size(12)
                        .color(theme.secondary),
                ]
                .spacing(2)
                .width(Length::Fill),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Unfollow"),
                    Kind::Danger,
                    (!page.busy).then(|| webhook(WebhookInput::Unfollow(hook.id.clone()))),
                ),
            ]
            .spacing(form::TIGHT)
            .align_y(Alignment::Center)
            .padding(12);
            list = list.push(
                container(card)
                    .width(Length::Fill)
                    .style(move |_| rounded(sunken, 8)),
            );
        }
        if !page.webhooks.iter().any(|hook| hook.kind == 2) {
            return parts
                .push(form::note(
                    theme,
                    backcord_iced_kit::i18n::tr("You're not following any channels"),
                ))
                .into();
        }
        parts
            .push(scroll_view(list).height(Length::Fill))
            .height(Length::Fill)
            .into()
    }

    /// Bots and Apps: each app added, with who added it and when, opening
    /// to its bot's permissions, its scopes and Remove App.
    fn apps(self, server: &str, page: &'a WebhooksPage) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut parts = column![form::title(
            theme,
            backcord_iced_kit::i18n::tr("Bots and Apps")
        )]
        .spacing(form::GAP);
        if let Some(error) = &page.error {
            parts = parts.push(form::error(theme, backcord_iced_kit::i18n::t(error)));
        }
        let Some(apps) = &page.apps else {
            return parts
                .push(form::note(theme, backcord_iced_kit::i18n::tr("Loading...")))
                .into();
        };
        let mut list = column![].spacing(8);
        for app in apps {
            list = list.push(self.app_card(server, page, app));
        }
        parts
            .push(scroll_view(list).height(Length::Fill))
            .height(Length::Fill)
            .into()
    }

    /// An app's card: its icon, name, and who added it when, opening on a
    /// press.
    fn app_card(
        self,
        server: &str,
        page: &'a WebhooksPage,
        app: &'a ServerApp,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let added = clock::date(app.added_ms / 1000)
            .map(|day| day.format("%b %-d, %Y").to_string())
            .unwrap_or_default();
        let when = match &app.added_by {
            Some(user) => backcord_iced_kit::i18n::t(format!("Added on {added} by {user}")),
            None => backcord_iced_kit::i18n::t(format!("Added on {added}")),
        };
        let head = button(
            row![
                self.cx.avatar(
                    app.icon.as_deref(),
                    &app.name,
                    APP_ICON,
                    APP_ICON / 2.0,
                    1.0
                ),
                column![
                    text(app.name.clone()).size(16).font(BOLD).color(theme.text),
                    text(when).size(12).color(theme.secondary),
                ]
                .spacing(2)
                .width(Length::Fill),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .padding(12)
        .style(|_, _| button::Style::default())
        .on_press(webhook(WebhookInput::OpenApp(app.id.clone())));
        let mut card = column![head];
        if page.open_app.as_ref() == Some(&app.id) {
            let mut body = column![].spacing(8);
            body = match app.permissions {
                None => body.push(form::note(
                    theme,
                    backcord_iced_kit::i18n::tr(
                        "This application does not have a bot in this server.",
                    ),
                )),
                Some(bits) => {
                    let granted: Vec<&str> = ROLE_PERMISSIONS
                        .iter()
                        .flat_map(|group| group.permissions)
                        .filter(|permission| bits & (1_u64 << permission.bit) != 0)
                        .map(|permission| backcord_iced_kit::i18n::tr(permission.title))
                        .collect();
                    body.push(form::heading(
                        theme,
                        backcord_iced_kit::i18n::tr("Granted permissions"),
                    ))
                    .push(form::note(
                        theme,
                        if granted.is_empty() {
                            backcord_iced_kit::i18n::tr("None").to_owned()
                        } else {
                            granted.join(", ")
                        },
                    ))
                }
            };
            if !app.scopes.is_empty() {
                body = body
                    .push(form::heading(theme, backcord_iced_kit::i18n::tr("Scopes")))
                    .push(form::note(theme, app.scopes.join(", ")));
            }
            if let Some(commands) = page
                .commands
                .as_deref()
                .filter(|commands| commands.app == app.application)
            {
                body = body.push(self.command_section(server, commands));
            }
            body = body.push(row![
                Space::new().width(Length::Fill),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Remove App"),
                    Kind::Danger,
                    (!page.busy).then(|| webhook(WebhookInput::RemoveApp)),
                ),
            ]);
            card = card.push(body.padding(iced::Padding {
                bottom: 12.0,
                left: 12.0,
                right: 12.0,
                top: 0.0,
            }));
        }
        let sunken = theme.sunken;
        container(card)
            .width(Length::Fill)
            .style(move |_| rounded(sunken, 8))
            .into()
    }

    /// Delete Webhook's, Unfollow's or Remove App's question, or Command
    /// Permissions' dialogs.
    pub(super) fn webhook_dialogs(
        self,
        core: &'a ServerSettings,
        page: &'a WebhooksPage,
    ) -> Vec<Element<'a, Message>> {
        if page.removing {
            return self.remove_app_dialog(page).into_iter().collect();
        }
        let mut dialogs = self.command_dialogs(&core.server, page);
        dialogs.extend(self.hooks(page, vec![]).delete_dialog());
        dialogs
    }

    /// Remove App's question, in Discord's words.
    fn remove_app_dialog(self, page: &'a WebhooksPage) -> Option<Element<'a, Message>> {
        let app = page.opened_app()?;
        let theme = self.cx.look.theme;
        let mut body = column![
            text(backcord_iced_kit::i18n::t(format!("Remove {}", app.name)))
                .size(20)
                .font(BOLD)
                .color(theme.text),
            text(backcord_iced_kit::i18n::t(format!(
                "Are you sure you want to remove {}?",
                app.name
            )))
            .size(14)
            .color(theme.secondary),
            text(backcord_iced_kit::i18n::tr(
                "Removing this integration will remove any apps (including bots and webhooks) on this page from your server. This action cannot be undone."
            ))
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
                backcord_iced_kit::i18n::tr("Remove"),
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
