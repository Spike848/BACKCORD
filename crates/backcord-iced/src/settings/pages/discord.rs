//! Blocked accounts: those the linked Discord account blocked, with their
//! pictures, and whether their messages show at all.

use iced::{
    Alignment, Element, Length,
    widget::{column, container, row, text},
};

use super::{AccountEvent, Pref, account_message};
use crate::settings::Page;
use crate::{
    app::Message,
    controls::{Kind, action},
    form::{self},
    pictures::Icon,
};

/// The pictures of the blocked accounts the page shows, while it's open.
pub fn blocked_pictures(app: &crate::app::App) -> Vec<String> {
    let Some(settings) = app
        .win
        .settings
        .get()
        .filter(|settings| settings.section() == crate::settings::Section::Discord)
    else {
        return Vec::new();
    };
    blocked_matching(
        &app.client.state().discord_blocked,
        &settings.blocked_search,
    )
    .into_iter()
    .take(settings.blocked_shown)
    .filter_map(|person| person.avatar.clone())
    .filter(|avatar| !avatar.is_empty())
    .collect()
}

/// The blocked accounts' search field's id.
pub const BLOCKED_SEARCH: &str = "blocked-search";

/// The blocked accounts whose name or username holds `query`, any case;
/// all of them for an empty one.
pub fn blocked_matching<'a>(
    blocked: &'a [backcord_core::chat::Blocked],
    query: &str,
) -> Vec<&'a backcord_core::chat::Blocked> {
    let query = query.trim().to_lowercase();
    blocked
        .iter()
        .filter(|person| {
            query.is_empty()
                || person.name.to_lowercase().contains(&query)
                || person
                    .username
                    .as_deref()
                    .is_some_and(|username| username.to_lowercase().contains(&query))
                || person.id == query
        })
        .collect()
}

impl<'a> Page<'a> {
    pub(in crate::settings) fn discord_page(self) -> Element<'a, Message> {
        let settings = self.s;
        let theme = self.cx.look.theme;
        if !self.linked() {
            return form::page([
                form::title(theme, backcord_iced_kit::i18n::tr("Blocked accounts")),
                form::note(
                    theme,
                    backcord_iced_kit::i18n::tr(
                        "Link your Discord account to see its servers and DMs in BACKCORD, and join its calls. The login stays on this computer, in the system's credential store.",
                    ),
                ),
                crate::signin::link_panel(self.cx),
            ]);
        }
        let state = self.cx.state;
        let mut parts = vec![form::title(
            theme,
            backcord_iced_kit::i18n::tr("Blocked accounts"),
        )];
        if cfg!(feature = "matrix") {
            parts.push(form::beside(
                form::note(
                    theme,
                    backcord_iced_kit::i18n::tr(
                        "Unlinking signs BACKCORD out of Discord on this computer.",
                    ),
                ),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Unlink Discord"),
                    Kind::Danger,
                    Some(account_message(AccountEvent::Unlink)),
                )
                .icon(self.cx.look.icon(
                    Icon::LogOut,
                    18,
                    crate::theme::rgb(theme.on_danger),
                )),
            ));
        }
        parts.push(self.flip(
            backcord_iced_kit::i18n::tr("Hide messages from people you blocked"),
            backcord_iced_kit::i18n::tr(
                "Leaves them out entirely, rather than showing a line you can open.",
            ),
            self.cx.layout.hide_blocked,
            Pref::HideBlocked,
        ));
        let blocked = &state.discord_blocked;
        if blocked.is_empty() {
            parts.push(form::note(
                theme,
                backcord_iced_kit::i18n::tr("You haven't blocked anyone."),
            ));
        } else {
            let raised = theme.raised;
            let count = blocked.len();
            let mut list = column![
                row![
                    self.cx
                        .look
                        .glyph(Icon::Ban, 20, theme.secondary)
                        .boxed(40)
                        .style(move |_| crate::style::rounded(raised, 20)),
                    column![
                        text(backcord_iced_kit::i18n::t(format!(
                            "{count} {}",
                            if count == 1 { "account" } else { "accounts" }
                        )))
                        .size(16)
                        .font(crate::fonts::SEMIBOLD)
                        .color(theme.text)
                    ]
                    .spacing(2)
                ]
                .spacing(12)
                .padding(iced::Padding {
                    top: 8.0,
                    ..iced::Padding::ZERO
                })
                .align_y(Alignment::Center)
            ]
            .spacing(8);
            // Better Blocked Users: a search over them by name or username.
            list = list.push(
                form::field(
                    theme,
                    BLOCKED_SEARCH,
                    backcord_iced_kit::i18n::tr("Search blocked accounts"),
                    &settings.blocked_search,
                )
                .on_input(|typed| account_message(AccountEvent::BlockedSearch(typed))),
            );
            let found = blocked_matching(blocked, &settings.blocked_search);
            let count = found.len();
            if count == 0 {
                list = list.push(form::note(
                    theme,
                    backcord_iced_kit::i18n::tr("No blocked account goes by that name."),
                ));
            }
            let mut people = column![];
            for person in found.into_iter().take(settings.blocked_shown) {
                let mut names = column![
                    text(person.name.as_str())
                        .size(16)
                        .font(crate::fonts::SEMIBOLD)
                        .color(theme.text)
                        .wrapping(text::Wrapping::None)
                ]
                .spacing(2);
                if let Some(username) = person.username.as_deref() {
                    names = names.push(
                        text(username)
                            .size(14)
                            .color(theme.secondary)
                            .wrapping(text::Wrapping::None),
                    );
                }
                people = people.push(
                    row![
                        self.cx
                            .avatar(person.avatar.as_deref(), &person.name, 40.0, 20.0, 1.0),
                        container(names).width(Length::Fill).clip(true),
                        action(
                            theme,
                            backcord_iced_kit::i18n::tr("Unblock"),
                            Kind::Plain,
                            Some(account_message(AccountEvent::Unblock(person.id.clone()))),
                        )
                        .small()
                    ]
                    .spacing(12)
                    .padding([6, 0])
                    .align_y(Alignment::Center),
                );
            }
            list = list.push(people);
            if count > settings.blocked_shown {
                let more = backcord_iced_kit::i18n::t(format!(
                    "See {} more",
                    count - settings.blocked_shown
                ));
                list = list.push(Element::from(
                    action(
                        theme,
                        more,
                        Kind::Ghost,
                        Some(account_message(AccountEvent::MoreBlocked)),
                    )
                    .small(),
                ));
            }
            parts.push(list.into());
        }
        form::page(parts)
    }
}
