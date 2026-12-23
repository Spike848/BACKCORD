//! Account Info: this account's card with its profile and status,
//! reconnect and sign out, then for a Discord account its username, email,
//! phone, age group and removal (`account_security.rs`); and what the
//! account's buttons do, the blocked list's Show more among them.

use backcord_core::{application::Action, chat::RelationshipChange};
use iced::{
    Alignment, Element, Length,
    widget::{column, row},
};

use super::{AccountEvent, account_message};
use crate::settings::{Event, Page, Settings};
use crate::{
    app::Message,
    controls::{Kind, action},
    ctx::{Cx, Request, Screen},
    form::{self},
    people::StatusInk,
    pictures::Icon,
};

/// The Discord account's blocked list shows five more at a time.
pub(in crate::settings) const BLOCKED_STEP: usize = 5;

impl Settings {
    pub(in crate::settings) fn account_event(&mut self, event: AccountEvent, cx: &mut Cx<'_>) {
        let action = match event {
            AccountEvent::Reconnect => Action::RetrySync,
            AccountEvent::CustomStatus => {
                cx.request(Request::Close(Screen::Settings));
                Action::OpenStatusEditor
            }
            AccountEvent::AskSignOut(asking) => {
                self.signing_out = asking;
                return;
            }
            AccountEvent::SignOut(keep) => {
                self.signing_out = false;
                cx.request(Request::Close(Screen::Settings));
                if keep {
                    Action::LogoutKeeping
                } else {
                    Action::Logout
                }
            }
            AccountEvent::Unlink => Action::UnlinkDiscord,
            AccountEvent::Unblock(user) => Action::ChangeRelationship {
                user,
                change: RelationshipChange::Unblock,
                location: "ContextMenu",
            },
            AccountEvent::MoreBlocked => {
                self.blocked_shown += BLOCKED_STEP;
                return;
            }
            AccountEvent::BlockedSearch(typed) => {
                self.blocked_search = typed;
                return;
            }
            AccountEvent::Open(page) => {
                crate::browser::open(page);
                return;
            }
        };
        cx.dispatch(action);
    }
}

/// The Sign out dialog's width with its three buttons, on one row where the
/// window has the room.
const THREE_BUTTONS: f32 = 540.0;

impl<'a> Page<'a> {
    /// Asks, before signing out, whether what's kept of the account on this
    /// computer goes too, while it's asked.
    pub(in crate::settings) fn sign_out_dialog(self) -> Option<Element<'a, Message>> {
        if !self.s.signing_out {
            return None;
        }
        let state = self.cx.state;
        let look = self.cx.look;
        let theme = look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let cancel = account_message(AccountEvent::AskSignOut(false));
        let open = !state.busy && state.sending.is_none();
        let keeps = state.keepable_account().is_some();
        let mut parts = vec![look.dialog_head(tr("Sign out?"), cancel.clone())];
        if keeps {
            parts.push(form::note(
                theme,
                tr("Keep this computer's data, and its drafts, bookmarks and scheduled messages are back when you sign in to this account again. The sign-in screen goes on offering it."),
            ));
        }
        parts.push(form::note(
            theme,
            tr("Delete it, and they're gone from this computer for good. Your messages on Discord and your other accounts here aren't touched."),
        ));
        let mut buttons: Vec<Element<'a, Message>> = vec![
            action(theme, tr("Cancel"), Kind::Ghost, Some(cancel.clone())).into(),
            action(
                theme,
                tr("Sign out and delete"),
                Kind::Danger,
                open.then(|| account_message(AccountEvent::SignOut(false))),
            )
            .into(),
        ];
        if keeps {
            buttons.push(
                action(
                    theme,
                    tr("Sign out and keep"),
                    // Not the accent, which is red in some themes: the one
                    // red button is the one that deletes.
                    Kind::Plain,
                    open.then(|| account_message(AccountEvent::SignOut(true))),
                )
                .into(),
            );
        }
        parts.push(backcord_iced_kit::dialog::buttons(buttons));
        let width = (look.window.width - 48.0).min(if keeps {
            THREE_BUTTONS
        } else {
            backcord_iced_kit::dialog::CONFIRM_WIDTH
        });
        Some(look.framed(parts, width, cancel))
    }

    pub(in crate::settings) fn account_page(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let state = self.cx.state;
        let account = self.cx.account;
        let linked = self.linked();
        let card = form::card(
            theme,
            row![
                self.cx.face(
                    crate::pictures::Face::new(account.avatar.as_deref(), &account.name, 64.0)
                        .decoration(
                            state
                                .cosmetics
                                .decoration(state.account_decoration.as_deref()),
                            true,
                        )
                ),
                column![
                    // As wide as the card has beside the avatar at the least.
                    self.account_name(20.0, 240.0),
                    self.cx.status_line(
                        &account.status,
                        StatusInk::under_name(self.cx.look.theme, 1.0).playing(true)
                    )
                ]
                .spacing(2)
                .width(Length::Fill)
            ]
            .spacing(16)
            .align_y(Alignment::Center),
        );
        let mut parts = vec![
            form::title(theme, backcord_iced_kit::i18n::tr("Account Info")),
            card,
        ];
        if let Some(storage) = state.storage {
            parts.push(form::note(theme, backcord_iced_kit::i18n::tr(storage)));
        }
        let mut buttons = vec![];
        let ink = crate::theme::rgb(theme.text);
        if !state.preview && !state.online {
            buttons.push(
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Reconnect"),
                    Kind::Plain,
                    (!state.busy).then_some(account_message(AccountEvent::Reconnect)),
                )
                .icon(self.cx.look.icon(Icon::Refresh, 18, ink))
                .into(),
            );
        }
        if linked {
            buttons.push(
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Edit profile"),
                    Kind::Plain,
                    Some(Message::Settings(Event::EditProfile)),
                )
                .icon(self.cx.look.icon(Icon::UserPen, 18, ink))
                .into(),
            );
            buttons.push(
                action(
                    theme,
                    if state.custom_status.is_some() {
                        backcord_iced_kit::i18n::tr("Change custom status")
                    } else {
                        backcord_iced_kit::i18n::tr("Set a custom status")
                    },
                    Kind::Plain,
                    Some(account_message(AccountEvent::CustomStatus)),
                )
                .icon(self.cx.look.icon(Icon::SmilePlus, 18, ink))
                .into(),
            );
        }
        let sign_out = if state.preview {
            action(
                theme,
                backcord_iced_kit::i18n::tr("Back to sign in"),
                Kind::Plain,
                Some(account_message(AccountEvent::SignOut(false))),
            )
            .icon(self.cx.look.icon(Icon::LogOut, 18, ink))
        } else {
            action(
                theme,
                backcord_iced_kit::i18n::tr("Sign out"),
                Kind::Danger,
                (!state.busy && state.sending.is_none())
                    .then_some(account_message(AccountEvent::AskSignOut(true))),
            )
            .icon(self.cx.look.icon(
                Icon::LogOut,
                18,
                crate::theme::rgb(theme.on_danger),
            ))
        };
        buttons.push(sign_out.into());
        parts.push(form::buttons(buttons));
        if linked || state.preview {
            parts.extend(self.account_info());
        }
        form::page(parts)
    }
}
