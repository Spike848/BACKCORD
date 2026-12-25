//! Command Permissions, on an app's page: its commands, each opening
//! Discord's "Modify Command Permissions" over the settings with its
//! Required Permissions, its Role & Member Overrides and Channel Overrides,
//! Add Roles or Members' and Add Channels' picker, and the warning of a save
//! that would lock this account out. See "Command Permissions" in
//! docs/discord/server-settings.md.

use std::collections::HashMap;

use backcord_core::{
    application::{
        COMMAND_OVERRIDE_LIMIT, CommandContext, CommandEdit, CommandInput, CommandLock,
        CommandPerms, DenyLock, OVERWRITE_CHANNEL, OVERWRITE_ROLE, OVERWRITE_USER,
        ROLE_PERMISSIONS, SelfDeny, WebhookInput, WebhooksPage,
    },
    chat::CommandOverwrite,
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Color, Element, Length, Padding,
    widget::{Space, button, column, container, row, text, tooltip},
};

use super::roles::{banner, empty, search_field};
use super::webhooks::channel_icons;
use super::{Event as Settings, View, message};
use crate::{
    app::Message,
    controls::{self, Kind, action},
    dialog,
    elide::elide,
    fonts::{BOLD, MEDIUM, SEMIBOLD},
    form,
    pictures::Icon,
    style::rounded,
    widgets::{Hover, scroll_view},
};

/// The editor's and the picker's width.
const EDITOR: f32 = 560.0;
/// The most height the editor and the picker take.
const EDITOR_HEIGHT: f32 = 640.0;
/// The room the window keeps around them.
const ROOM: f32 = 96.0;
/// One row of the picker, and one override's, with what marks who or where
/// it's for.
const PICK_ROW: f32 = 40.0;
const OVERRIDE: f32 = 48.0;
const MARK: f32 = 24.0;
const DOT: f32 = 12.0;
/// An entry's icon.
const ENTRY: f32 = 32.0;
/// The two halves of Allow and Deny.
const HALF: f32 = 32.0;
const HALVES: f32 = 24.0;
/// The room an override's Remove takes.
const REMOVE: f32 = 28.0;

pub(super) const COMMAND_SEARCH: &str = "app-command-search";
pub(super) const PICK_SEARCH: &str = "command-permissions-picker";

fn input(input: CommandInput) -> Message {
    message(Settings::Webhook(WebhookInput::Command(input)))
}

/// The avatars of the members the open entry and its picker name.
pub(super) fn pictures(page: &WebhooksPage) -> Vec<String> {
    let Some((commands, edit)) = page
        .commands
        .as_deref()
        .and_then(|commands| Some((commands, commands.edit.as_ref()?)))
    else {
        return vec![];
    };
    let mut urls: Vec<String> = edit
        .draft
        .iter()
        .filter(|overwrite| overwrite.kind == OVERWRITE_USER)
        .filter_map(|overwrite| commands.member(&overwrite.id))
        .chain(edit.picker.iter().flat_map(|picker| &picker.found))
        .map(|member| member.avatar.clone())
        .collect();
    urls.retain(|url| !url.is_empty());
    urls
}

/// A channel's name after its icon, without the core's "#".
fn channel_words(name: &str) -> String {
    match name.strip_prefix('#') {
        Some(name) => name.to_owned(),
        None => t(name),
    }
}

/// What marks the roles and the channels of a server: each role's colour
/// and each channel's icon, by Discord id.
struct Marks<'a> {
    roles: HashMap<String, Color>,
    channels: HashMap<&'a str, Icon>,
}

impl<'a> View<'a> {
    fn command_marks(self, server: &str) -> Marks<'a> {
        Marks {
            roles: self
                .cx
                .app
                .server_roles(server)
                .into_iter()
                .map(|role| {
                    let colour = super::roles::role_colour(role.color.unwrap_or(0));
                    (role.id, colour)
                })
                .collect(),
            channels: channel_icons(self.cx, server),
        }
    }

    /// What marks who or where an override is for: a role's colour, a
    /// person's avatar, a channel's icon.
    fn command_mark(
        self,
        commands: &CommandPerms,
        marks: &Marks<'a>,
        kind: u8,
        id: &str,
        name: &str,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let ink = look.theme.secondary;
        match kind {
            OVERWRITE_USER => {
                let url = commands
                    .member(id)
                    .map(|member| member.avatar.as_str())
                    .filter(|url| !url.is_empty());
                self.cx.avatar(url, name, MARK, MARK / 2.0, 1.0)
            }
            OVERWRITE_ROLE => match marks.roles.get(id).copied() {
                Some(colour) => container(
                    container(Space::new().width(DOT).height(DOT))
                        .style(move |_| rounded(colour, DOT / 2.0)),
                )
                .center(MARK)
                .into(),
                // @everyone, or a role this account doesn't know.
                None => look.glyph(Icon::Users, 20, ink).boxed(MARK).into(),
            },
            _ => {
                let icon = marks.channels.get(id).copied().unwrap_or(Icon::Hash);
                look.glyph(icon, 20, ink).boxed(MARK).into()
            }
        }
    }

    /// An open app's Command Permissions: the app's own entry, which holds
    /// the overrides of all its commands, then its commands to search.
    pub(super) fn command_section(
        self,
        server: &str,
        commands: &'a CommandPerms,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let context = self.cx.app.command_context(server);
        let mut body = column![
            column![
                form::label(theme, tr("Command Permissions")),
                form::note(
                    theme,
                    tr("Restrict usage of this application's commands to roles, users, and channels."),
                ),
            ]
            .spacing(4),
        ]
        .spacing(form::TIGHT);
        if let Some(error) = &commands.error {
            body = body.push(if commands.data.is_none() {
                self.unsent(error, input(CommandInput::Reload))
            } else {
                form::error(theme, t(error)).into()
            });
        }
        let Some(data) = &commands.data else {
            if commands.error.is_none() {
                body = body.push(form::coming(theme, tr("Loading commands…")));
            }
            return body.into();
        };
        body = body
            .push(self.command_row(
                commands,
                &context,
                &commands.app,
                Icon::Users,
                tr("All Commands").to_owned(),
                "",
            ))
            .push(
                container(form::label(theme, tr("Commands"))).padding(Padding {
                    top: form::GAP,
                    ..Padding::ZERO
                }),
            );
        if data.commands.is_empty() {
            return body
                .push(empty(
                    look,
                    Icon::Slash,
                    [Icon::Robot, Icon::Puzzle],
                    tr("This application has no commands."),
                    "",
                    None,
                ))
                .into();
        }
        body = body.push(search_field(
            look,
            COMMAND_SEARCH,
            tr("Search commands"),
            &commands.search,
            |text| input(CommandInput::Search(text)),
        ));
        let mut any = false;
        for command in commands.listed() {
            any = true;
            let name = if command.name.is_empty() {
                command.id.clone()
            } else {
                command.name.clone()
            };
            body = body.push(self.command_row(
                commands,
                &context,
                &command.id,
                Icon::Slash,
                name,
                &command.description,
            ));
        }
        if !any {
            body = body.push(empty(
                look,
                Icon::Search,
                [Icon::Slash, Icon::Robot],
                tr("No commands found"),
                "",
                None,
            ));
        }
        body.into()
    }

    /// An entry's icon in its box.
    fn entry_icon(self, icon: Icon) -> Element<'a, Message> {
        let look = self.cx.look;
        let ground = look.theme.raised;
        container(look.glyph(icon, 18, look.theme.secondary))
            .center(ENTRY)
            .style(move |_| rounded(ground, 8))
            .into()
    }

    /// An entry's row: its icon, its name and what it does, "Has Overrides"
    /// when it has any, and why it's locked when this account may not
    /// change it.
    fn command_row(
        self,
        commands: &'a CommandPerms,
        context: &CommandContext,
        entry: &str,
        icon: Icon,
        title: String,
        about: &'a str,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let lock = commands.lock(context, entry);
        let ink = if lock.is_some() {
            theme.muted
        } else {
            theme.text
        };
        let said = title.clone();
        let mut names = column![text(title).size(14).font(SEMIBOLD).color(ink)].spacing(2);
        let under = match lock {
            Some(CommandLock::Application) => {
                tr("Cannot modify configurations due to not having access to this application")
            }
            Some(CommandLock::Command) => {
                tr("Cannot modify configurations due to not having access to this command")
            }
            None => about,
        };
        if !under.is_empty() {
            names = names.push(text(under).size(12).color(theme.muted));
        }
        let mut face = row![self.entry_icon(icon), names.width(Length::Fill)]
            .spacing(12)
            .align_y(Alignment::Center);
        if commands.has_overrides(entry) {
            face = face.push(
                row![
                    look.glyph(Icon::CircleInfoFilled, 14, theme.secondary),
                    text(tr("Has Overrides")).size(12).color(theme.secondary),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            );
        }
        face = face.push(look.glyph(
            if lock.is_some() {
                Icon::Lock
            } else {
                Icon::ChevronRight
            },
            16,
            theme.muted,
        ));
        crate::widgets::press::key_button(
            said,
            theme.accent,
            8.0,
            (lock.is_none() && !commands.busy).then(|| input(CommandInput::Open(entry.to_owned()))),
            button(face)
                .padding([8, 12])
                .width(Length::Fill)
                .on_press_maybe(
                    (lock.is_none() && !commands.busy)
                        .then(|| input(CommandInput::Open(entry.to_owned()))),
                )
                .style(controls::outlined_lit_style(
                    theme.sunken,
                    if lock.is_none() {
                        theme.hover
                    } else {
                        theme.sunken
                    },
                    theme.line,
                    theme.line,
                    8.0,
                )),
        )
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
        let marks = self.command_marks(server);
        let mut dialogs = vec![self.command_editor(commands, edit, &context, &marks)];
        if let Some(picker) = &edit.picker {
            dialogs.push(self.command_picker(commands, picker, &context, &marks));
        }
        if let Some(refusal) = &edit.refusal {
            dialogs.push(self.command_warning(refusal));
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
        marks: &Marks<'a>,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let app = edit.command == commands.app;
        let mut body = column![
            text(tr("Modify Command Permissions"))
                .size(20)
                .font(BOLD)
                .color(theme.text),
            row![
                self.entry_icon(if app { Icon::Users } else { Icon::Slash }),
                text(if app {
                    tr("All Commands").to_owned()
                } else {
                    format!("/{}", edit.title)
                })
                .size(16)
                .font(MEDIUM)
                .color(theme.text),
            ]
            .spacing(form::TIGHT)
            .align_y(Alignment::Center),
        ];
        let mut sections = column![].spacing(24).padding(Padding {
            right: 12.0,
            ..Padding::ZERO
        });
        if let Some(bits) = edit.required.filter(|bits| *bits != 0) {
            let names: Vec<&str> = ROLE_PERMISSIONS
                .iter()
                .flat_map(|group| group.permissions)
                .filter(|permission| bits & (1_u64 << permission.bit) != 0)
                .map(|permission| tr(permission.title))
                .collect();
            sections = sections.push(banner(
                look,
                Icon::CircleInfoFilled,
                theme.accent,
                column![
                    text(tr("Required Permissions"))
                        .size(14)
                        .font(SEMIBOLD)
                        .color(theme.text),
                    text(tr(
                        "Members need server permissions to use this command. To override this, add members or roles below.",
                    ))
                    .size(14)
                    .color(theme.text),
                    text(names.join(", ")).size(14).color(theme.secondary),
                ]
                .spacing(4)
                .width(Length::Fill),
            ));
        }
        let full = edit.draft.len() >= COMMAND_OVERRIDE_LIMIT;
        for (heading, none, add, channels, kinds) in [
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
            let mut section = column![
                row![
                    container(form::label(theme, tr(heading))).width(Length::Fill),
                    action(
                        theme,
                        tr(add),
                        Kind::Plain,
                        (!full && !commands.busy).then(|| input(CommandInput::Add(channels))),
                    )
                    .small(),
                ]
                .align_y(Alignment::Center),
            ]
            .spacing(form::TIGHT);
            let mut any = false;
            for overwrite in edit
                .draft
                .iter()
                .filter(|overwrite| kinds.contains(&overwrite.kind))
            {
                any = true;
                section = section.push(self.override_row(commands, context, marks, overwrite));
            }
            if !any {
                let (ground, edge) = (theme.sunken, theme.line);
                let icon = if channels { Icon::Hash } else { Icon::Users };
                section = section.push(
                    container(
                        row![
                            look.glyph(icon, 20, theme.muted),
                            text(tr(none)).size(14).color(theme.muted),
                        ]
                        .spacing(form::TIGHT)
                        .align_y(Alignment::Center),
                    )
                    .padding(12)
                    .center_x(Length::Fill)
                    .style(move |_| container::Style {
                        border: crate::style::edge(edge, 8.0),
                        ..rounded(ground, 8)
                    }),
                );
            }
            sections = sections.push(section);
        }
        if full {
            sections = sections.push(banner(
                look,
                Icon::TriangleAlert,
                theme.idle,
                text(tr(
                    "You have reached the maximum number of permission overrides.",
                ))
                .size(14)
                .color(theme.text)
                .width(Length::Fill),
            ));
        }
        body = body.push(scroll_view(sections).height(Length::Fill));
        if let Some(error) = &commands.error {
            body = body.push(form::error(theme, t(error)));
        }
        let changed = commands.changed(edit);
        body = body.push(dialog::buttons([
            action(
                theme,
                tr("Cancel"),
                Kind::Ghost,
                (!commands.busy).then(|| input(CommandInput::Close)),
            )
            .into(),
            action(
                theme,
                tr("Save"),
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
            // A click beside it doesn't lose what's changed; Cancel does.
            if changed {
                Message::Nothing
            } else {
                input(CommandInput::Close)
            },
        )
    }

    /// One override of the open entry: who or where it's for, with a lock
    /// saying why where a deny is locked, Deny and Allow in one switch, and
    /// Remove under the pointer.
    fn override_row(
        self,
        commands: &'a CommandPerms,
        context: &CommandContext,
        marks: &Marks<'a>,
        overwrite: &'a CommandOverwrite,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let id = &overwrite.id;
        let name = match overwrite.kind {
            OVERWRITE_ROLE => commands.role_name(context, id),
            OVERWRITE_USER => commands
                .member(id)
                .map_or_else(|| id.clone(), |member| member.name.clone()),
            _ => commands.channel_name(context, id).map_or_else(
                || tr("Unknown channel").to_owned(),
                |name| channel_words(&name),
            ),
        };
        let lock = commands.deny_lock(context, overwrite);
        let mut who = row![
            self.command_mark(commands, marks, overwrite.kind, id, &name),
            elide(name).size(14).font(MEDIUM).color(theme.text).shrink(),
        ]
        .spacing(form::TIGHT)
        .align_y(Alignment::Center);
        if let Some(lock) = lock {
            who = who.push(tooltip(
                look.glyph(Icon::Lock, 14, theme.muted),
                controls::tip(
                    theme,
                    tr(match lock {
                        DenyLock::Role => {
                            "Cannot modify permission to explicitly deny a role higher or equal to your highest role!"
                        }
                        DenyLock::Yourself => "Cannot modify permission to deny yourself access!",
                    }),
                ),
                tooltip::Position::Top,
            ));
        }
        let half = |allow: bool, press: Option<Message>| {
            let on = overwrite.allowed == allow;
            let (icon, label, fill) = if allow {
                (Icon::Check, tr("Allow"), crate::style::good(theme))
            } else {
                (Icon::X, tr("Deny"), theme.danger)
            };
            let ink = if on {
                Color::WHITE
            } else if press.is_some() {
                theme.secondary
            } else {
                theme.faint
            };
            let round = if allow {
                [0.0, 4.0, 4.0, 0.0]
            } else {
                [4.0, 0.0, 0.0, 4.0]
            };
            let (rest, lit) = (on.then_some(fill), theme.hover);
            let enabled = press.is_some();
            tooltip(
                crate::widgets::press::press(
                    label,
                    crate::widgets::press::Role::Option { chosen: on },
                    theme.accent,
                    press.clone(),
                )
                .round(4.0, -1.0)
                .wrap(
                    button(look.glyph(icon, 16, ink).boxed(Length::Fill))
                        .padding(0)
                        .width(HALF)
                        .height(HALVES)
                        .on_press_maybe(press)
                        .style(move |_, status| button::Style {
                            background: rest
                                .or((enabled && controls::lights(status)).then_some(lit))
                                .map(Into::into),
                            border: iced::Border {
                                radius: crate::style::corners(round),
                                ..Default::default()
                            },
                            ..Default::default()
                        }),
                ),
                controls::tip(theme, label),
                tooltip::Position::Top,
            )
        };
        let edge = theme.line;
        let switch = container(row![
            half(
                false,
                lock.is_none()
                    .then(|| input(CommandInput::Allow(id.clone(), false))),
            ),
            half(true, Some(input(CommandInput::Allow(id.clone(), true)))),
        ])
        .padding(1)
        .style(move |_| container::Style {
            border: crate::style::edge(edge, 5.0),
            ..Default::default()
        });
        let ground = theme.sunken;
        let face = container(
            row![
                container(who).width(Length::Fill),
                switch,
                Space::new().width(REMOVE),
            ]
            .spacing(form::TIGHT)
            .align_y(Alignment::Center),
        )
        .padding([0, 12])
        .width(Length::Fill)
        .height(OVERRIDE)
        .align_y(Alignment::Center)
        .style(move |_| container::Style {
            border: crate::style::edge(edge, 8.0),
            ..rounded(ground, 8)
        });
        let remove = container(
            look.icon_button(
                Icon::Trash,
                tr("Remove"),
                Some(input(CommandInput::Remove(id.clone()))),
            )
            .size(REMOVE, 18)
            .danger(None),
        )
        .padding([0, 12])
        .height(OVERRIDE)
        .align_right(Length::Fill)
        .align_y(Alignment::Center);
        Hover::new(face, remove).into()
    }

    /// Add Roles or Members' and Add Channels' picker: what's typed, the
    /// rows without an override, each ticked on a press, and Add.
    fn command_picker(
        self,
        commands: &'a CommandPerms,
        picker: &'a backcord_core::application::Picker,
        context: &CommandContext,
        marks: &Marks<'a>,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let mut list = column![];
        let candidates = commands.candidates(context);
        let none = candidates.is_empty();
        for candidate in candidates {
            let ticked = picker.chosen.iter().any(|known| known.id == candidate.id);
            let name = if candidate.kind == OVERWRITE_CHANNEL {
                channel_words(&candidate.name)
            } else {
                candidate.name
            };
            let mark = self.command_mark(commands, marks, candidate.kind, &candidate.id, &name);
            list = list.push(
                crate::widgets::press::press(
                    name.as_str(),
                    crate::widgets::press::Role::Switch(ticked),
                    theme.accent,
                    Some(input(CommandInput::Pick(candidate.id.clone()))),
                )
                .round(4.0, -1.0)
                .wrap(
                    button(
                        container(
                            row![
                                look.checkbox(ticked, false),
                                mark,
                                elide(name).size(16).color(theme.text)
                            ]
                            .spacing(form::TIGHT)
                            .align_y(Alignment::Center),
                        )
                        .height(Length::Fill)
                        .align_y(Alignment::Center),
                    )
                    .padding([0, 8])
                    .width(Length::Fill)
                    .height(PICK_ROW)
                    .on_press(input(CommandInput::Pick(candidate.id)))
                    .style(controls::lit_style(None, theme.hover, 4.0)),
                ),
            );
        }
        if none {
            list = list.push(empty(
                look,
                Icon::Search,
                if picker.channels {
                    [Icon::Hash, Icon::Voice]
                } else {
                    [Icon::ShieldUser, Icon::User]
                },
                tr("No results"),
                "",
                None,
            ));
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
            text(tr(title)).size(20).font(BOLD).color(theme.text),
            search_field(look, PICK_SEARCH, tr(placeholder), &picker.query, |text| {
                input(CommandInput::AddQuery(text))
            }),
            scroll_view(list).height(Length::Fill),
            dialog::buttons([
                action(
                    theme,
                    tr("Cancel"),
                    Kind::Ghost,
                    Some(input(CommandInput::AddCancel)),
                )
                .into(),
                action(
                    theme,
                    tr("Add"),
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
    fn command_warning(self, refusal: &'a SelfDeny) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let words = match refusal {
            SelfDeny::RemoveSelf => tr(
                "You cannot remove the permission for yourself because it will remove your access. Grant access to a role you have or allow @everyone before trying again.",
            )
            .to_owned(),
            SelfDeny::RemoveRole(name) => t(format!(
                "You cannot remove the permission for {name} because it will remove your access as well. Grant access to another role or yourself before trying again."
            )),
            SelfDeny::Deny(name) => t(format!(
                "You cannot deny access for {name} because it will remove your access as well. Grant access to another role or yourself before trying again."
            )),
        };
        let body = column![
            text(tr("Pretty sure you don't want to do this"))
                .size(20)
                .font(BOLD)
                .color(theme.text),
            text(words).size(14).color(theme.secondary),
            dialog::buttons([action(
                theme,
                tr("Done"),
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
