//! Command Permissions, in Bots and Apps: an open app's commands, each
//! opening Discord's "Modify Command Permissions" over the settings with
//! its Required Permissions, its Role & Member Overrides and Channel
//! Overrides, Add Roles or Members' and Add Channels' picker, and the
//! warning of a save that would lock this account out. See "Command
//! Permissions" in docs/discord/server-settings.md.

use backcord_core::{
    application::{
        COMMAND_OVERRIDE_LIMIT, CommandContext, CommandEdit, CommandInput, CommandLock,
        CommandPerms, DenyLock, OVERWRITE_CHANNEL, OVERWRITE_ROLE, OVERWRITE_USER,
        ROLE_PERMISSIONS, SelfDeny, WebhookInput, WebhooksPage,
    },
    chat::CommandOverwrite,
};
use iced::{
    Alignment, Element, Length, Padding,
    widget::{button, column, container, row, text},
};

use super::{Event as Settings, View, message};
use crate::{
    app::Message,
    controls::{self, Kind, action},
    dialog,
    fonts::BOLD,
    form,
    style::rounded,
    widgets::scroll_view,
};

/// The editor's and the picker's width.
const EDITOR: f32 = 560.0;
/// The most height the editor and the picker take.
const EDITOR_HEIGHT: f32 = 640.0;
/// The room the window keeps around them.
const ROOM: f32 = 96.0;
/// One row of the picker.
const PICK_ROW: f32 = 36.0;

pub(super) const COMMAND_SEARCH: &str = "app-command-search";
pub(super) const PICK_SEARCH: &str = "command-permissions-picker";

fn input(input: CommandInput) -> Message {
    message(Settings::Webhook(WebhookInput::Command(input)))
}

impl<'a> View<'a> {
    /// An open app's Command Permissions: the app's own entry, which holds
    /// the overrides of all its commands, then its commands to search.
    pub(super) fn command_section(
        self,
        server: &str,
        commands: &'a CommandPerms,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let context = self.cx.app.command_context(server);
        let mut body = column![
            form::heading(
                theme,
                backcord_iced_kit::i18n::tr("Command Permissions").to_uppercase()
            ),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "Restrict usage of this application's commands to roles, users, and channels."
                ),
            ),
        ]
        .spacing(8);
        if let Some(error) = &commands.error {
            body = body.push(form::error(theme, backcord_iced_kit::i18n::t(error)));
        }
        let Some(data) = &commands.data else {
            if commands.error.is_none() {
                body = body.push(form::note(theme, backcord_iced_kit::i18n::tr("Loading...")));
            }
            return body.into();
        };
        body = body.push(self.command_row(
            commands,
            &context,
            &commands.app,
            backcord_iced_kit::i18n::tr("Command Permissions").to_owned(),
        ));
        body = body
            .push(form::heading(
                theme,
                backcord_iced_kit::i18n::tr("Commands").to_uppercase(),
            ))
            .push(
                form::entry(
                    theme,
                    COMMAND_SEARCH,
                    backcord_iced_kit::i18n::tr("Search"),
                    &commands.search,
                )
                .on_input(|text| input(CommandInput::Search(text))),
            );
        if data.commands.is_empty() {
            return body
                .push(form::note(
                    theme,
                    backcord_iced_kit::i18n::tr("This application has no commands."),
                ))
                .into();
        }
        for command in commands.listed() {
            let name = if command.name.is_empty() {
                command.id.clone()
            } else {
                command.name.clone()
            };
            body = body.push(self.command_row(commands, &context, &command.id, name));
        }
        body.into()
    }

    /// An entry's row: its name, "Has Overrides" when it has any, and why
    /// it's locked when this account may not change it.
    fn command_row(
        self,
        commands: &'a CommandPerms,
        context: &CommandContext,
        entry: &str,
        title: String,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let lock = commands.lock(context, entry);
        let ink = if lock.is_some() {
            theme.muted
        } else {
            theme.text
        };
        let mut names = column![text(title).size(14).font(BOLD).color(ink)].spacing(2);
        if let Some(lock) = lock {
            names = names.push(
                text(backcord_iced_kit::i18n::tr(match lock {
                    CommandLock::Application => {
                        "Cannot modify configurations due to not having access to this application"
                    }
                    CommandLock::Command => {
                        "Cannot modify configurations due to not having access to this command"
                    }
                }))
                .size(12)
                .color(theme.muted),
            );
        }
        let mut face = row![names.width(Length::Fill)]
            .spacing(8)
            .align_y(Alignment::Center);
        if commands.has_overrides(entry) {
            face = face.push(
                text(backcord_iced_kit::i18n::tr("Has Overrides"))
                    .size(12)
                    .color(theme.secondary),
            );
        }
        button(face)
            .padding([8, 12])
            .width(Length::Fill)
            .on_press_maybe(
                (lock.is_none() && !commands.busy)
                    .then(|| input(CommandInput::Open(entry.to_owned()))),
            )
            .style(controls::lit_style(None, theme.hover, 4.0))
            .into()
    }

    /// What Command Permissions opens over the settings: the editor, and
    /// over it the picker and the warning.
    pub(super) fn command_dialogs(
        self,
        server: &str,
        page: &'a WebhooksPage,
    ) -> Vec<Element<'a, Message>> {
        let Some((commands, edit)) = page
            .commands
            .as_deref()
            .and_then(|commands| Some((commands, commands.edit.as_ref()?)))
        else {
            return vec![];
        };
        let context = self.cx.app.command_context(server);
        let mut dialogs = vec![self.command_editor(commands, edit, &context)];
        if let Some(picker) = &edit.picker {
            dialogs.push(self.command_picker(commands, picker, &context));
        }
        if let Some(refusal) = &edit.refusal {
            dialogs.push(self.command_warning(commands, refusal));
        }
        dialogs
    }

    fn height(self) -> f32 {
        EDITOR_HEIGHT.min(self.cx.look.window.height - ROOM)
    }

    /// Modify Command Permissions.
    fn command_editor(
        self,
        commands: &'a CommandPerms,
        edit: &'a CommandEdit,
        context: &CommandContext,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let app = edit.command == commands.app;
        let mut body = column![
            text(backcord_iced_kit::i18n::tr("Modify Command Permissions"))
                .size(20)
                .font(BOLD)
                .color(theme.text),
            text(if app {
                backcord_iced_kit::i18n::tr("Command Permissions").to_owned()
            } else {
                format!("/{}", edit.title)
            })
            .size(14)
            .color(theme.secondary),
        ]
        .spacing(4);
        let mut sections = column![].spacing(form::GAP);
        if let Some(bits) = edit.required.filter(|bits| *bits != 0) {
            let names: Vec<&str> = ROLE_PERMISSIONS
                .iter()
                .flat_map(|group| group.permissions)
                .filter(|permission| bits & (1_u64 << permission.bit) != 0)
                .map(|permission| backcord_iced_kit::i18n::tr(permission.title))
                .collect();
            sections = sections.push(
                column![
                    form::heading(
                        theme,
                        backcord_iced_kit::i18n::tr("Required Permissions").to_uppercase()
                    ),
                    form::note(
                        theme,
                        backcord_iced_kit::i18n::tr(
                            "Members need server permissions to use this command. To override this, add members or roles below."
                        ),
                    ),
                    form::note(theme, names.join(", ")),
                ]
                .spacing(4),
            );
        }
        let full = edit.draft.len() >= COMMAND_OVERRIDE_LIMIT;
        let rows = |kinds: &[u8]| {
            edit.draft
                .iter()
                .filter(|overwrite| kinds.contains(&overwrite.kind))
                .map(|overwrite| self.override_row(commands, context, overwrite))
                .collect::<Vec<_>>()
        };
        for (heading, empty, add, channels, kinds) in [
            (
                "Role & Member Overrides",
                "This command has no role or member overrides",
                "Add Roles or Members",
                false,
                &[OVERWRITE_ROLE, OVERWRITE_USER][..],
            ),
            (
                "Channel Overrides",
                "This command has no channel overrides",
                "Add Channels",
                true,
                &[OVERWRITE_CHANNEL][..],
            ),
        ] {
            let rows = rows(kinds);
            let mut section = column![
                row![
                    container(form::heading(
                        theme,
                        backcord_iced_kit::i18n::tr(heading).to_uppercase()
                    ))
                    .width(Length::Fill),
                    action(
                        theme,
                        backcord_iced_kit::i18n::tr(add),
                        Kind::Plain,
                        (!full && !commands.busy).then(|| input(CommandInput::Add(channels))),
                    ),
                ]
                .align_y(Alignment::Center),
            ]
            .spacing(4);
            if rows.is_empty() {
                section = section.push(form::note(theme, backcord_iced_kit::i18n::tr(empty)));
            }
            for line in rows {
                section = section.push(line);
            }
            sections = sections.push(section);
        }
        if full {
            sections = sections.push(form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "You have reached the maximum number of permission overrides.",
                ),
            ));
        }
        body = body.push(scroll_view(sections).height(Length::Fill));
        if let Some(error) = &commands.error {
            body = body.push(form::error(theme, backcord_iced_kit::i18n::t(error)));
        }
        let changed = commands.saved(&edit.command) != edit.draft.as_slice();
        body = body.push(dialog::buttons([
            action(
                theme,
                backcord_iced_kit::i18n::tr("Cancel"),
                Kind::Ghost,
                (!commands.busy).then(|| input(CommandInput::Close)),
            )
            .into(),
            action(
                theme,
                backcord_iced_kit::i18n::tr("Save"),
                Kind::Primary,
                (changed && !commands.busy).then(|| input(CommandInput::Save)),
            )
            .into(),
        ]));
        dialog::panel(
            theme,
            body.spacing(12).padding(16).height(Length::Fill).into(),
            EDITOR,
            Some(self.height()),
            input(CommandInput::Close),
        )
    }

    /// One override of the open entry: who or what, Allow and Deny, and
    /// Remove, with why a deny is locked.
    fn override_row(
        self,
        commands: &'a CommandPerms,
        context: &CommandContext,
        overwrite: &'a CommandOverwrite,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let name = match overwrite.kind {
            OVERWRITE_ROLE => commands.role_name(context, &overwrite.id),
            OVERWRITE_USER => commands
                .member(&overwrite.id)
                .map_or_else(|| overwrite.id.clone(), |member| member.name.clone()),
            _ => commands.channel_name(context, &overwrite.id).map_or_else(
                || backcord_iced_kit::i18n::tr("Unknown channel").to_owned(),
                backcord_iced_kit::i18n::t,
            ),
        };
        let lock = commands.deny_lock(context, overwrite);
        let mut names = column![text(name).size(14).font(BOLD).color(theme.text)].spacing(2);
        if let Some(lock) = lock {
            names = names.push(
                text(backcord_iced_kit::i18n::tr(match lock {
                    DenyLock::Role => {
                        "Cannot modify permission to explicitly deny a role higher or equal to your highest role!"
                    }
                    DenyLock::Yourself => "Cannot modify permission to deny yourself access!",
                }))
                .size(12)
                .color(theme.muted),
            );
        }
        let id = overwrite.id.clone();
        let sunken = theme.sunken;
        container(
            row![
                names.width(Length::Fill),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Allow"),
                    if overwrite.allowed {
                        Kind::Primary
                    } else {
                        Kind::Plain
                    },
                    Some(input(CommandInput::Allow(id.clone(), true))),
                ),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Deny"),
                    if overwrite.allowed {
                        Kind::Plain
                    } else {
                        Kind::Danger
                    },
                    lock.is_none()
                        .then(|| input(CommandInput::Allow(id.clone(), false))),
                ),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Remove"),
                    Kind::Ghost,
                    Some(input(CommandInput::Remove(id))),
                ),
            ]
            .spacing(form::TIGHT)
            .align_y(Alignment::Center),
        )
        .padding([6, 12])
        .width(Length::Fill)
        .style(move |_| rounded(sunken, 8))
        .into()
    }

    /// Add Roles or Members' and Add Channels' picker: what's typed, the
    /// rows without an override, each ticked on a press, and Add.
    fn command_picker(
        self,
        commands: &'a CommandPerms,
        picker: &'a backcord_core::application::Picker,
        context: &CommandContext,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut list = column![];
        for candidate in commands.candidates(context) {
            let ticked = picker.chosen.iter().any(|known| known.id == candidate.id);
            let mark = if ticked { "[x] " } else { "[ ] " };
            list = list.push(
                button(
                    container(
                        text(format!(
                            "{mark}{}",
                            backcord_iced_kit::i18n::t(candidate.name.clone())
                        ))
                        .size(16)
                        .color(theme.text)
                        .wrapping(text::Wrapping::None),
                    )
                    .height(Length::Fill)
                    .align_y(Alignment::Center),
                )
                .padding(Padding {
                    left: 8.0,
                    ..Padding::ZERO
                })
                .width(Length::Fill)
                .height(PICK_ROW)
                .on_press(input(CommandInput::Pick(candidate.id)))
                .style(controls::lit_style(None, theme.hover, 4.0)),
            );
        }
        let placeholder = if picker.channels {
            "e.g. #general"
        } else {
            "e.g. Moderators, @wumpus"
        };
        let title = if picker.channels {
            "Add Channels"
        } else {
            "Add Roles or Members"
        };
        let body = column![
            text(backcord_iced_kit::i18n::tr(title))
                .size(20)
                .font(BOLD)
                .color(theme.text),
            form::entry(
                theme,
                PICK_SEARCH,
                backcord_iced_kit::i18n::tr(placeholder),
                &picker.query,
            )
            .on_input(|text| input(CommandInput::AddQuery(text))),
            scroll_view(list).height(Length::Fill),
            dialog::buttons([
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Cancel"),
                    Kind::Ghost,
                    Some(input(CommandInput::AddCancel)),
                )
                .into(),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Add"),
                    Kind::Primary,
                    (!picker.chosen.is_empty()).then(|| input(CommandInput::AddDone)),
                )
                .into(),
            ]),
        ]
        .spacing(12)
        .padding(16)
        .height(Length::Fill);
        dialog::panel(
            theme,
            body.into(),
            EDITOR - 80.0,
            Some(self.height() - 80.0),
            input(CommandInput::AddCancel),
        )
    }

    /// Discord's refusal of a save that would take this account's own
    /// access away.
    fn command_warning(self, _: &'a CommandPerms, refusal: &'a SelfDeny) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let words = match refusal {
            SelfDeny::RemoveSelf => backcord_iced_kit::i18n::tr(
                "You cannot remove the permission for yourself because it will remove your access. Grant access to a role you have or allow @everyone before trying again.",
            )
            .to_owned(),
            SelfDeny::RemoveRole(name) => backcord_iced_kit::i18n::t(format!(
                "You cannot remove the permission for {name} because it will remove your access as well. Grant access to another role or yourself before trying again."
            )),
            SelfDeny::Deny(name) => backcord_iced_kit::i18n::t(format!(
                "You cannot deny access for {name} because it will remove your access as well. Grant access to another role or yourself before trying again."
            )),
        };
        let body = column![
            text(words).size(14).color(theme.secondary),
            dialog::buttons([action(
                theme,
                backcord_iced_kit::i18n::tr("Done"),
                Kind::Primary,
                Some(input(CommandInput::Dismiss)),
            )
            .into()]),
        ]
        .spacing(12)
        .padding(16);
        dialog::panel(
            theme,
            body.into(),
            440.0,
            None,
            input(CommandInput::Dismiss),
        )
    }
}
