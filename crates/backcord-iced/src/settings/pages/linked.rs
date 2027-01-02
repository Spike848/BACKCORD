//! Connections, with Authorized Apps under it on one page, as Discord's
//! desktop app has them. Connections: a row of the services most add, each
//! a logo, and View more's dialog of them all; a service opens its page in
//! the browser, after which the list is read again as the window has the
//! focus back, as Discord tells of it, or with Refresh. Bluesky and
//! Mastodon ask for a handle first, and a domain shows the proof to put on
//! it. Then how many accounts are linked, and each with its service's logo,
//! its name and whether it's verified, its choices (displayed on the
//! profile, its details, its activity as the status, its friends synced),
//! the servers it lets the account join, and Disconnect, asked first; a
//! revoked one offers Reconnect. Authorized Apps: each application with its icon, what it says
//! of itself, when it was authorized and what it may do, deauthorized after
//! asking. The core reads both (`AppState::linked`) as their page shows.

use backcord_core::application::{Adding, LinkedInput, Unlink};
use backcord_core::backcord_discord::connections::{FIRST, SERVICES, handle_example, service_name};
use backcord_core::chat::{AuthorizedApp, ConnectionSetting, LinkedAccount, LinkedServer};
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

/// The field of a dialog that adds a connection.
pub const ADDING_FIELD: &str = "connection-adding";
/// How wide the dialog of every service is.
const SERVICES_WIDTH: f32 = 560.0;

fn linked(input: LinkedInput) -> Message {
    Message::Settings(Event::Linked(input))
}

/// The pictures of the authorized apps and of the servers to join the page
/// shows, while it's open.
pub fn app_pictures(app: &crate::app::App) -> Vec<String> {
    let open = app
        .win
        .settings
        .get()
        .is_some_and(|settings| settings.section() == Section::Connections);
    if !open {
        return Vec::new();
    }
    let linked = &app.client.state().linked;
    let apps = linked.apps.value.iter().flatten().map(|app| &app.icon);
    let accounts = linked.connections.value.iter().flatten();
    let servers = accounts
        .flat_map(|account| &account.servers)
        .map(|server| &server.icon);
    apps.chain(servers).flatten().cloned().collect()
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

/// A service's name as shown: its own, but for a domain, which is a word.
fn name_of(kind: &str) -> &str {
    match kind {
        "domain" => backcord_iced_kit::i18n::tr("Domain"),
        _ => service_name(kind),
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
        let mut services: Vec<Element<'a, Message>> = FIRST
            .iter()
            .map(|kind| {
                let (icon, rgb) = Brand::of(kind).unwrap_or((Icon::Chain, None));
                let ink = rgb.map_or(theme.text, |rgb| {
                    let [_, red, green, blue] = rgb.to_be_bytes();
                    iced::Color::from_rgb8(red, green, blue)
                });
                self.cx
                    .look
                    .icon_button(
                        icon,
                        name_of(kind),
                        linked(LinkedInput::Connect((*kind).to_owned())),
                    )
                    .size(44.0, 24)
                    .radius(8.0)
                    .ink(ink)
                    .fill(theme.sunken)
                    .into()
            })
            .collect();
        services.push(
            action(
                theme,
                tr("View more"),
                Kind::Plain,
                Some(linked(LinkedInput::Add(Some(Adding::Services)))),
            )
            .height(44.0)
            .into(),
        );
        parts.push(form::group([
            form::heading(theme, tr("ADD NEW CONNECTION")),
            iced::widget::Row::from_vec(services)
                .spacing(8)
                .wrap()
                .vertical_spacing(8)
                .into(),
        ]));
        let connections = &shown.connections;
        let count = connections.value.as_ref().map_or(0, Vec::len);
        let refresh = action(
            theme,
            tr("Refresh"),
            Kind::Ghost,
            (!connections.loading).then(|| linked(LinkedInput::LoadConnections)),
        )
        .small();
        parts.push(form::group([
            form::heading(theme, tr("CONNECTED ACCOUNTS")),
            form::beside(
                form::note(
                    theme,
                    match count {
                        0 => String::new(),
                        1 => tr("1 connection").to_owned(),
                        _ => backcord_iced_kit::i18n::t(format!("{} connections", count)),
                    },
                ),
                refresh,
            ),
        ]));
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
        parts.extend(self.authorized_apps());
        form::page(parts)
    }

    /// A connection's card: the logo, the name, the service, Disconnect,
    /// then its choices or, revoked, Reconnect.
    fn connection(self, found: &'a LinkedAccount) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let t = backcord_iced_kit::i18n::t;
        let service = name_of(&found.kind);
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
            name = name.push(look.glyph(Icon::CircleCheckFilled, 14, theme.muted));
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
        for server in &found.servers {
            card = card.push(self.opened_server(server));
        }
        form::card(theme, card.width(Length::Fill))
    }

    /// A server a connection lets the account join, and Join while it isn't
    /// in it.
    fn opened_server(self, server: &'a LinkedServer) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let words = column![
            crate::elide::elide(server.name.as_str())
                .size(16)
                .font(BOLD)
                .color(theme.text),
            crate::elide::elide(server.account.as_str())
                .size(14)
                .color(theme.muted),
        ]
        .spacing(2);
        let mut line = row![
            self.cx
                .avatar(server.icon.as_deref(), &server.name, 32.0, 8.0, 1.0),
            container(words).width(Length::Fill).clip(true),
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        let state = self.cx.state;
        if !state.servers.iter().any(|known| known.id == server.server) {
            let free = state.linked.joining.is_none();
            line = line.push(
                action(
                    theme,
                    tr("Join"),
                    Kind::Primary,
                    free.then(|| linked(LinkedInput::Join(server.id.clone()))),
                )
                .small(),
            );
        }
        line.into()
    }

    /// The applications authorized, under the connections.
    fn authorized_apps(self) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let apps = &self.cx.state.linked.apps;
        let mut parts = vec![form::heading(theme, tr("AUTHORIZED APPS"))];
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
        parts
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

    /// The dialog a connection is added in, while there is one: every
    /// service, a handle, or a domain and its proof.
    pub(in crate::settings) fn adding_dialog(self) -> Option<Element<'a, Message>> {
        let shown = &self.cx.state.linked;
        let look = self.cx.look;
        let theme = look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let t = backcord_iced_kit::i18n::t;
        let open = !shown.busy;
        let close = linked(LinkedInput::Add(None));
        let press = |input: LinkedInput| open.then(|| linked(input));
        let field = |hint: &'a str, typed: &'a str| -> Element<'a, Message> {
            form::field(theme, ADDING_FIELD, hint, typed)
                .on_input(|typed| linked(LinkedInput::Type(typed)))
                .on_submit(linked(LinkedInput::Next))
                .into()
        };
        let mut width = backcord_iced_kit::dialog::CONFIRM_WIDTH;
        let (mut parts, buttons) = match shown.adding.as_ref()? {
            Adding::Services => {
                width = SERVICES_WIDTH;
                let services = SERVICES.iter().map(|kind| {
                    action(
                        theme,
                        name_of(kind),
                        Kind::Plain,
                        press(LinkedInput::Connect((*kind).to_owned())),
                    )
                    .icon(logo(self, kind, 20))
                    .into()
                });
                let parts = vec![
                    look.dialog_head(tr("Add New Connection"), close.clone()),
                    iced::widget::Row::with_children(services)
                        .spacing(8)
                        .wrap()
                        .vertical_spacing(8)
                        .into(),
                ];
                (parts, vec![])
            }
            Adding::Handle { kind, typed } => {
                let service = name_of(kind);
                let parts = vec![
                    look.dialog_head(
                        t(format!("Connect your {} Account", service)),
                        close.clone(),
                    ),
                    form::note(
                        theme,
                        t(format!(
                            "Verify your {} account and show it off on your profile!",
                            service
                        )),
                    ),
                    form::label(theme, tr("Handle")),
                    field(handle_example(kind).unwrap_or_default(), typed),
                ];
                let buttons = vec![
                    action(
                        theme,
                        tr("Cancel"),
                        Kind::Ghost,
                        press(LinkedInput::Add(None)),
                    )
                    .into(),
                    action(
                        theme,
                        tr("Next"),
                        Kind::Primary,
                        press(LinkedInput::Next).filter(|_| !typed.trim().is_empty()),
                    )
                    .into(),
                ];
                (parts, buttons)
            }
            Adding::Domain {
                typed, proof: None, ..
            } => {
                let parts = vec![
                    look.dialog_head(tr("Connect your Domain"), close.clone()),
                    form::note(
                        theme,
                        tr("Verify ownership of your domain and show it off on your profile!"),
                    ),
                    form::label(theme, tr("Domain")),
                    field("example.org", typed),
                ];
                let buttons = vec![
                    action(
                        theme,
                        tr("Cancel"),
                        Kind::Ghost,
                        press(LinkedInput::Add(None)),
                    )
                    .into(),
                    action(
                        theme,
                        tr("Next"),
                        Kind::Primary,
                        press(LinkedInput::Next).filter(|_| !typed.trim().is_empty()),
                    )
                    .into(),
                ];
                (parts, buttons)
            }
            Adding::Domain {
                typed,
                proof: Some(proof),
                by_file,
            } => {
                let mut parts = vec![look.dialog_head(tr("Connect your Domain"), close.clone())];
                if *by_file {
                    parts.extend([
                        form::note(theme, tr("Create a new file on your website:")),
                        self.to_copy(tr("Name"), format!("https://{typed}/.well-known/discord")),
                        self.to_copy(tr("Content"), proof.clone()),
                    ]);
                } else {
                    parts.extend([
                        form::note(
                            theme,
                            format!("1. {}", tr("Sign in to your domain name provider")),
                        ),
                        form::note(theme, format!("2. {}", tr("Create a new DNS record:"))),
                        self.to_copy(tr("Name"), format!("_discord.{typed}")),
                        self.to_copy(tr("Type"), "TXT".to_owned()),
                        self.to_copy(tr("Content"), proof.clone()),
                        form::note(
                            theme,
                            tr("It may take a few minutes for the DNS record to propagate."),
                        ),
                    ]);
                }
                let other = if *by_file {
                    tr("Verify using DNS")
                } else {
                    tr("Verify using HTTPS")
                };
                let buttons = vec![
                    action(theme, tr("Back"), Kind::Ghost, press(LinkedInput::Back)).into(),
                    action(theme, other, Kind::Plain, press(LinkedInput::OtherWay)).into(),
                    action(theme, tr("Verify"), Kind::Primary, press(LinkedInput::Next)).into(),
                ];
                (parts, buttons)
            }
        };
        if let Some(error) = &shown.error {
            parts.push(
                form::error(theme, t(error.clone()))
                    .width(Length::Fill)
                    .into(),
            );
        }
        if !buttons.is_empty() {
            parts.push(backcord_iced_kit::dialog::buttons(buttons));
        }
        let width = (look.window.width - 48.0).min(width);
        Some(look.framed(parts, width, if open { close } else { Message::Nothing }))
    }

    /// A value of a domain's proof under its name, with Copy.
    fn to_copy(self, label: &'a str, value: String) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        form::beside(
            column![
                text(label).size(12).font(BOLD).color(theme.muted),
                text(value.clone())
                    .size(14)
                    .color(theme.text)
                    .wrapping(text::Wrapping::WordOrGlyph),
            ]
            .spacing(2),
            action(
                theme,
                backcord_iced_kit::i18n::tr("Copy"),
                Kind::Plain,
                Some(Message::Settings(Event::CopyText(value, "Copied"))),
            )
            .small(),
        )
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
                    name_of(kind)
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
