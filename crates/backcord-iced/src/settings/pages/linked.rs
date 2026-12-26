//! Activities & Authorizations, BACKCORD's name for what Discord's client
//! keeps as Connections and Authorized Apps. Connections: the accounts on
//! other services linked to the Discord account, each with its service's
//! logo, its name and whether it's verified, its choices (displayed on the
//! profile, its details, its activity as the status, its friends synced)
//! and Disconnect, asked first; a revoked one offers Reconnect; and Add
//! Connection's services, each opening its page in the browser, after
//! which the list is read again as the window has the focus back, or with
//! Refresh. Authorized Apps: each application with its icon, what it says
//! of itself, when it was authorized and what it may do, deauthorized after
//! asking. The core reads both (`AppState::linked`) as their page shows.

use backcord_core::application::{LinkedInput, Unlink};
use backcord_core::backcord_discord::connections::{SERVICES, service_name};
use backcord_core::chat::{AuthorizedApp, ConnectionSetting, LinkedAccount};
use backcord_iced_kit::icons::Brand;
use iced::{
    Alignment, Element, Length,
    widget::{column, container, row, text},
};

use crate::settings::{Event, Page, Section};
use crate::{
    app::Message,
    controls::{Kind, action},
    fonts::BOLD,
    form,
    pictures::Icon,
};

fn linked(input: LinkedInput) -> Message {
    Message::Settings(Event::Linked(input))
}

/// The pictures of the authorized apps the page shows, while it's open.
pub fn app_pictures(app: &crate::app::App) -> Vec<String> {
    let open = app
        .win
        .settings
        .get()
        .is_some_and(|settings| settings.section() == Section::AuthorizedApps);
    if !open {
        return Vec::new();
    }
    app.client
        .state()
        .linked
        .apps
        .value
        .iter()
        .flatten()
        .filter_map(|app| app.icon.clone())
        .collect()
}

/// A service's logo in its own colour, or the text's.
fn logo(page: Page<'_>, kind: &str, size: u32) -> iced::advanced::image::Handle {
    let look = page.cx.look;
    let ink = backcord_iced_kit::theme::rgb(look.theme.text);
    match Brand::of(kind) {
        Some((icon, rgb)) => look.icon(icon, size, rgb.unwrap_or(ink)),
        None => look.icon(Icon::Chain, size, ink),
    }
}

impl<'a> Page<'a> {
    /// The note that stands for a page without a Discord account, if this
    /// one has none.
    pub(super) fn needs_discord(self) -> Option<Element<'a, Message>> {
        (!self.linked() && !self.cx.state.preview).then(|| {
            form::note(
                self.cx.look.theme,
                backcord_iced_kit::i18n::tr("Link a Discord account to see this page."),
            )
        })
    }

    /// A list's error with Retry, or Loading..., before it's read.
    fn loading(
        self,
        error: bool,
        loading: bool,
        retry: LinkedInput,
    ) -> Option<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        if error {
            return Some(form::beside(
                form::error(theme, tr("Something went wrong...")),
                action(theme, tr("Retry"), Kind::Plain, Some(linked(retry))),
            ));
        }
        loading.then(|| form::coming(theme, tr("Loading...")))
    }

    pub(in crate::settings) fn connections_page(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let shown = &self.cx.state.linked;
        let mut parts = vec![form::title(theme, tr("Connections"))];
        if let Some(note) = self.needs_discord() {
            parts.push(note);
            return form::page(parts);
        }
        parts.push(form::note(
            theme,
            tr(
                "These are accounts from other platforms. Connecting them here can unlock new features on Discord, like the ability to share what you're currently listening to, get paid safely and securely, and more.",
            ),
        ));
        if let Some(notice) = &shown.notice {
            parts.push(
                form::error(theme, backcord_iced_kit::i18n::t(notice.clone()))
                    .width(Length::Fill)
                    .into(),
            );
        }
        let services: Vec<Element<'a, Message>> = SERVICES
            .iter()
            .map(|kind| {
                action(
                    theme,
                    service_name(kind),
                    Kind::Plain,
                    Some(linked(LinkedInput::Connect((*kind).to_owned()))),
                )
                .icon(logo(self, kind, 16))
                .small()
                .into()
            })
            .collect();
        parts.push(form::group([
            form::beside(
                form::heading(theme, tr("ADD CONNECTION")),
                action(
                    theme,
                    tr("Refresh"),
                    Kind::Ghost,
                    Some(linked(LinkedInput::LoadConnections)),
                )
                .small(),
            ),
            iced::widget::Row::from_vec(services)
                .spacing(8)
                .wrap()
                .vertical_spacing(8)
                .into(),
        ]));
        let connections = &shown.connections;
        if let Some(waiting) = self.loading(
            connections.error.is_some(),
            connections.value.is_none(),
            LinkedInput::LoadConnections,
        ) {
            parts.push(waiting);
        }
        if let Some(list) = connections.value.as_deref() {
            if list.is_empty() {
                parts.push(form::group([
                    form::heading(theme, tr("No Connections")),
                    form::note(
                        theme,
                        tr("Connect your accounts to unlock special Discord integrations"),
                    ),
                ]));
            }
            parts.extend(list.iter().map(|found| self.connection(found)));
        }
        form::page(parts)
    }

    /// A connection's card: the logo, the name, the service, Disconnect,
    /// then its choices or, revoked, Reconnect.
    fn connection(self, found: &'a LinkedAccount) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let t = backcord_iced_kit::i18n::t;
        let service = service_name(&found.kind);
        let shown: Element<'a, Message> = if crate::hide_personal::covered(self.cx) {
            crate::hide_personal::veil(
                theme,
                true,
                &found.name,
                text(found.name.as_str())
                    .size(16)
                    .font(BOLD)
                    .color(theme.text),
                16.0,
                theme.text,
            )
        } else {
            // The tick after it keeps its room.
            container(
                crate::elide::elide(found.name.as_str())
                    .size(16)
                    .font(BOLD)
                    .color(theme.text)
                    .reserve(if found.verified { 18.0 } else { 0.0 }),
            )
            .width(Length::Shrink)
            .into()
        };
        let mut name = row![shown].spacing(4).align_y(Alignment::Center);
        if found.verified {
            name = name.push(look.glyph(Icon::Verified, 14, theme.muted));
        }
        let head = row![
            iced::widget::image(logo(self, &found.kind, 32))
                .width(32)
                .height(32),
            container(column![name, text(service).size(14).color(theme.muted)].spacing(2))
                .width(Length::Fill)
                .clip(true),
            action(
                theme,
                tr("Disconnect"),
                Kind::Plain,
                Some(linked(LinkedInput::Ask(Some(Unlink::Connection {
                    kind: found.kind.clone(),
                    id: found.id.clone(),
                    name: found.name.clone(),
                })))),
            )
            .small()
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        let mut card = column![head].spacing(12);
        if found.revoked {
            card = card.push(form::beside(
                form::error(theme, tr("This account has been revoked.")),
                action(
                    theme,
                    tr("Reconnect"),
                    Kind::Primary,
                    Some(linked(LinkedInput::Connect(found.kind.clone()))),
                )
                .small(),
            ));
            return form::card(theme, card.width(Length::Fill));
        }
        let choice = |label: String, setting: ConnectionSetting| -> Element<'a, Message> {
            let on = found.on(setting);
            form::switch(
                label,
                on,
                Some(linked(LinkedInput::Set {
                    kind: found.kind.clone(),
                    id: found.id.clone(),
                    setting,
                    on: !on,
                })),
            )
            .view(look)
        };
        card = card.push(form::rule(theme));
        card = card.push(choice(
            tr("Display on profile").to_owned(),
            ConnectionSetting::Visible,
        ));
        if found.metadata_visible.is_some() {
            card = card.push(choice(
                tr("Display details on profile").to_owned(),
                ConnectionSetting::MetadataVisible,
            ));
        }
        if found.show_activity.is_some() {
            card = card.push(choice(
                t(format!("Display {} as your status", service)),
                ConnectionSetting::ShowActivity,
            ));
        }
        if found.friend_sync.is_some() {
            card = card.push(choice(
                tr("Sync friends to Discord").to_owned(),
                ConnectionSetting::FriendSync,
            ));
        }
        form::card(theme, card.width(Length::Fill))
    }

    pub(in crate::settings) fn authorized_apps_page(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let apps = &self.cx.state.linked.apps;
        let mut parts = vec![form::title(theme, tr("Authorized Apps"))];
        if let Some(note) = self.needs_discord() {
            parts.push(note);
            return form::page(parts);
        }
        parts.push(form::note(
            theme,
            tr(
                "These include third-party services you've given permission to access your Discord account. You can review what each app can do and revoke access anytime.",
            ),
        ));
        if let Some(waiting) = self.loading(
            apps.error.is_some(),
            apps.value.is_none(),
            LinkedInput::LoadApps,
        ) {
            parts.push(waiting);
        }
        if let Some(list) = apps.value.as_deref() {
            if list.is_empty() {
                parts.push(form::group([
                    form::heading(theme, tr("No Authorized Apps")),
                    form::note(
                        theme,
                        tr(
                            "Enhance your Discord experience by authorizing and integrating third-party services",
                        ),
                    ),
                ]));
            }
            parts.extend(list.iter().map(|app| self.authorized_app(app)));
        }
        form::page(parts)
    }

    /// An application's card: its icon, name and description, when it was
    /// authorized, Deauthorize, and what it may do.
    fn authorized_app(self, app: &'a AuthorizedApp) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let t = backcord_iced_kit::i18n::t;
        let mut words = column![
            crate::elide::elide(app.name.as_str())
                .size(16)
                .font(BOLD)
                .color(theme.text)
        ]
        .spacing(2);
        if let Some(at) = app.authorized {
            words = words.push(
                text(t(format!(
                    "Authorized on {}",
                    backcord_core::clock::profile_day(at / 1000)
                )))
                .size(14)
                .color(theme.muted),
            );
        }
        let head = row![
            self.cx
                .avatar(app.icon.as_deref(), &app.name, 40.0, 10.0, 1.0),
            container(words).width(Length::Fill).clip(true),
            action(
                theme,
                tr("Deauthorize"),
                Kind::Danger,
                Some(linked(LinkedInput::Ask(Some(Unlink::App {
                    id: app.id.clone(),
                    name: app.name.clone(),
                })))),
            )
            .small()
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        let mut card = column![head].spacing(10);
        if let Some(about) = &app.description {
            card = card.push(text(about.as_str()).size(14).color(theme.text));
        }
        if !app.scopes.is_empty() {
            card = card.push(
                text(tr("PERMISSIONS"))
                    .size(12)
                    .font(BOLD)
                    .color(theme.muted),
            );
            for scope in &app.scopes {
                let words: &'a str =
                    match backcord_core::backcord_discord::oauth::scope_wants(scope) {
                        Some(wants) => tr(wants),
                        None => scope.as_str(),
                    };
                card = card.push(
                    row![
                        self.cx
                            .look
                            .glyph(Icon::Check, 14, crate::style::good(theme)),
                        text(words).size(14).color(theme.text)
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                );
            }
        }
        form::card(theme, card.width(Length::Fill))
    }

    /// Asks before disconnecting or deauthorizing, while it's asked.
    pub(in crate::settings) fn unlink_dialog(self) -> Option<Element<'a, Message>> {
        let shown = &self.cx.state.linked;
        let asking = shown.asking.as_ref()?;
        let look = self.cx.look;
        let theme = look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let t = backcord_iced_kit::i18n::t;
        let (title, words, confirm) = match asking {
            Unlink::Connection { kind, name, .. } => (
                t(format!("Unlink {}", name)),
                t(format!(
                    "You will no longer be able to access features of the \"{}\" connection on your Discord account. You will also be removed from servers that require it.",
                    service_name(kind)
                )),
                tr("Unlink"),
            ),
            Unlink::App { name, .. } => (
                tr("Deauthorize Application").to_owned(),
                t(format!(
                    "This action will remove the link between your Discord account and {}",
                    name
                )),
                tr("Deauthorize"),
            ),
        };
        let cancel = linked(LinkedInput::Ask(None));
        let open = !shown.busy;
        let mut parts = vec![
            look.dialog_head(title, cancel.clone()),
            form::note(theme, words),
        ];
        if let Some(error) = &shown.error {
            parts.push(
                form::error(theme, t(error.clone()))
                    .width(Length::Fill)
                    .into(),
            );
        }
        parts.push(backcord_iced_kit::dialog::buttons(vec![
            action(
                theme,
                tr("Cancel"),
                Kind::Ghost,
                open.then(|| cancel.clone()),
            )
            .into(),
            action(
                theme,
                confirm,
                Kind::Danger,
                open.then(|| linked(LinkedInput::Confirm)),
            )
            .into(),
        ]));
        let width = (look.window.width - 48.0).min(backcord_iced_kit::dialog::CONFIRM_WIDTH);
        Some(look.framed(parts, width, if open { cancel } else { Message::Nothing }))
    }
}
