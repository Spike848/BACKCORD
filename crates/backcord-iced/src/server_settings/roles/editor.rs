//! One role's editor: its tabs, Display (name, style, colours, icon),
//! Permissions and Links.

use crate::widgets::scroll_view;
use backcord_core::{
    application::{
        DEFAULT_ROLE_COLOR, HOLOGRAPHIC, PermissionLock, PictureEdit, ROLE_COLORS,
        ROLE_PERMISSIONS, RoleDraft, RoleInput, RoleRules, RoleStyle, RoleTab, RolesPage,
        ServerSettings, elevated_permissions,
    },
    chat::{RoleDetail, RoleManager, ServerPicture},
};
use iced::{
    Alignment, Color, Element, Length, Padding,
    widget::{Space, button, column, container, row, text, tooltip},
};

use super::{
    CUSTOM, DEFAULT_SWATCH, EMOJI, Event, HEX, ICON_BOX, ICON_SHOWN, NAME, PERMISSION_SEARCH,
    SMALL_FIELD, STYLE_TILE, SWATCH, SWATCH_GAP, TAB, UNDERLINE, input, local, lock_text,
    role_colour, search,
};
use crate::server_settings::View;
use crate::server_settings::{Event as SettingsEvent, Screen, message};
use crate::{
    app::Message,
    controls::{self, Kind, action, lights},
    fonts::{BOLD, SEMIBOLD},
    form,
    pictures::Icon,
    style::{hex, rounded, scrollbar},
    widgets::Pic,
};

/// Discord's warning over a role's permissions when it holds elevated
/// ones: "This role has potentially dangerous permissions: …".
pub(crate) fn dangerous_warning(permissions: u64) -> Option<String> {
    let named = elevated_permissions(permissions);
    if named.is_empty() {
        return None;
    }
    let permissions = named
        .into_iter()
        .map(backcord_iced_kit::i18n::tr)
        .collect::<Vec<_>>()
        .join(", ");
    Some(backcord_iced_kit::i18n::t(format!(
        "This role has potentially dangerous permissions: {permissions}."
    )))
}

/// A colour written as hex, "#rrggbb" or without its "#".
pub(super) fn hex_colour(text: &str) -> Option<u32> {
    let hex = text.trim();
    let hex = hex.strip_prefix('#').unwrap_or(hex);
    if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(hex, 16).ok()
}

impl<'a> View<'a> {
    /// The editor: Back, its title, why it's locked or what manages it,
    /// the tabs and the open tab.
    pub(super) fn role_editor(
        self,
        core: &'a ServerSettings,
        page: &'a RolesPage,
        role: &'a RoleDetail,
        rules: &RoleRules,
        screen: &'a Screen,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let Some(draft) = &page.open else {
            return Space::new().into();
        };
        let lock = rules.lock(&role.id, role.position);
        let everyone = page.is_everyone(&role.id);
        let ready = !core.saving;
        let editable = ready && lock.is_none();
        let (secondary, ink) = (theme.secondary, theme.text);
        let back = button(
            container(
                row![
                    self.cx.look.glyph(Icon::ChevronLeft, 16, theme.secondary),
                    text(backcord_iced_kit::i18n::tr("Back"))
                        .size(14)
                        .font(SEMIBOLD)
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            )
            .height(Length::Fill)
            .align_y(Alignment::Center),
        )
        .padding(0)
        .height(28)
        .on_press(input(RoleInput::Open(None)))
        .style(controls::ink_style(secondary, ink));
        let title = if everyone {
            backcord_iced_kit::i18n::tr("Default Permissions").to_owned()
        } else {
            backcord_iced_kit::i18n::t(format!("Edit Role — {}", role.name))
        };
        let notice = match (lock, role.managed) {
            (Some(_), _) => lock_text(lock),
            (None, Some(RoleManager::Booster)) => backcord_iced_kit::i18n::tr(
                "This role is automatically managed by Discord for Server Boosting. It cannot be manually assigned to members or deleted.",
            ),
            (None, Some(_)) => {
                backcord_iced_kit::i18n::tr("This role is automatically managed by an integration.")
            }
            (None, None) => "",
        };
        let mut parts: Vec<Element<'a, Message>> = vec![back.into(), form::title(theme, title)];
        if !notice.is_empty() {
            let raised = theme.raised;
            parts.push(
                container(text(notice).size(14).color(theme.secondary))
                    .padding([10, 12])
                    .width(Length::Fill)
                    .style(move |_| rounded(raised, 6))
                    .into(),
            );
        }
        let tab = |label: String, which: RoleTab, enabled: bool| {
            self.role_tab(
                label,
                draft.tab == which,
                enabled.then(|| input(RoleInput::Tab(which))),
            )
        };
        parts.push(
            row![
                tab(
                    backcord_iced_kit::i18n::tr("Display").into(),
                    RoleTab::Display,
                    !everyone
                ),
                tab(
                    backcord_iced_kit::i18n::tr("Permissions").into(),
                    RoleTab::Permissions,
                    true
                ),
                tab(
                    backcord_iced_kit::i18n::tr("Links").into(),
                    RoleTab::Links,
                    !everyone && role.managed.is_none()
                ),
                tab(
                    backcord_iced_kit::i18n::t(format!("Manage Members ({})", role.members)),
                    RoleTab::Members,
                    !everyone
                ),
            ]
            .spacing(24)
            .into(),
        );
        parts.push(form::rule(theme));
        parts.push(match draft.tab {
            RoleTab::Display => self.role_display(core, page, role, rules, editable, screen),
            RoleTab::Permissions => {
                self.role_permissions(page, role, rules, editable, lock.is_some(), notice)
            }
            RoleTab::Links => self.role_links(draft, role, editable),
            RoleTab::Members => self.role_members(page, role, lock, everyone, ready),
        });
        column(parts)
            .spacing(form::GAP)
            .width(Length::Fill)
            .height(if draft.tab == RoleTab::Permissions {
                Length::Fill
            } else {
                Length::Shrink
            })
            .into()
    }

    /// A tab of the editor: its name, with the accent's line under it while
    /// it's open; greyed without a message.
    pub(super) fn role_tab(
        self,
        label: String,
        open: bool,
        press: Option<Message>,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let enabled = press.is_some();
        let (faint, ink, rest, accent) = (theme.faint, theme.text, theme.secondary, theme.accent);
        // The line takes the tab's width: a stack is as wide as its first
        // layer, its name.
        button(iced::widget::stack![
            container(text(label).size(16).font(SEMIBOLD))
                .padding(Padding {
                    top: 6.0,
                    left: 4.0,
                    right: 4.0,
                    ..Padding::ZERO
                })
                .height(TAB),
            container(controls::bar(
                if open { accent } else { Color::TRANSPARENT },
                Length::Fill,
                UNDERLINE
            ))
            .height(Length::Fill)
            .align_bottom(Length::Fill),
        ])
        .padding(0)
        .height(TAB)
        .on_press_maybe(press)
        .style(move |_, status| button::Style {
            text_color: if !enabled {
                faint
            } else if open || lights(status) {
                ink
            } else {
                rest
            },
            ..Default::default()
        })
        .into()
    }

    /// Display: the name, the colour, the icon and the two switches.
    pub(super) fn role_display(
        self,
        core: &'a ServerSettings,
        page: &'a RolesPage,
        role: &'a RoleDetail,
        rules: &RoleRules,
        editable: bool,
        screen: &'a Screen,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let Some(draft) = &page.open else {
            return Space::new().into();
        };
        let name = form::entry(theme, NAME, "", &draft.name)
            .on_input_maybe(editable.then_some(|text| input(RoleInput::Name(text))));
        column![
            form::group([form::heading(theme, backcord_iced_kit::i18n::tr("ROLE NAME")), name.into()]),
            form::group([
                form::heading(theme, backcord_iced_kit::i18n::tr("ROLE COLOR")),
                form::note(
                    theme,
                    backcord_iced_kit::i18n::tr("Members use the color of the highest role they have on the roles list.")
                ),
                self.role_style(page, draft, editable, screen),
                self.role_sample(draft),
            ]),
            self.role_icon(core, page, role, rules, editable, screen),
            form::switch(
                backcord_iced_kit::i18n::tr("Display role members separately from online members"),
                draft.hoist,
                editable.then(|| input(RoleInput::Hoist)),
            )
            .view(self.cx.look),
            form::switch(
                backcord_iced_kit::i18n::tr("Allow anyone to @mention this role"),
                draft.mentionable,
                editable.then(|| input(RoleInput::Mentionable)),
            )
            .description(
                backcord_iced_kit::i18n::tr("Note: Members with the \"Mention @everyone, @here, and All Roles\" permission will always be able to ping this role."),
            )
            .view(self.cx.look),
        ]
        .spacing(20)
        .into()
    }

    /// Role Style, as Discord's: Solid, Gradient and Holographic tiles
    /// (the last two where the server's boosts allow them, else Discord's
    /// "Unlock new role styles with Boosting."), then the colours: a
    /// gradient's Primary Color or Secondary Color, picked between, and
    /// none for Holographic, which says it needs none.
    fn role_style(
        self,
        page: &'a RolesPage,
        draft: &'a RoleDraft,
        editable: bool,
        screen: &'a Screen,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let style = draft.style();
        let allowed = page.original.role_styles;
        let (first, second, third) = HOLOGRAPHIC;
        let tile = |label: &'static str,
                    which: RoleStyle,
                    fill: iced::Background,
                    open: bool|
         -> Element<'a, Message> {
            let chosen = style == which;
            let (accent, line) = (theme.accent, theme.line);
            let face = column![
                container(Space::new())
                    .width(Length::Fill)
                    .height(28)
                    .style(move |_| container::Style {
                        background: Some(fill),
                        border: crate::style::round(4),
                        ..Default::default()
                    }),
                text(backcord_iced_kit::i18n::tr(label))
                    .size(14)
                    .font(SEMIBOLD)
                    .color(if open { theme.text } else { theme.muted }),
            ]
            .spacing(6)
            .align_x(Alignment::Center);
            button(face)
                .padding(8)
                .width(STYLE_TILE)
                .on_press_maybe(
                    (editable && open && !chosen).then(|| input(RoleInput::Style(which))),
                )
                .style(move |_, _| button::Style {
                    background: None,
                    border: iced::Border {
                        color: if chosen { accent } else { line },
                        width: if chosen { 2.0 } else { 1.0 },
                        radius: 8.0.into(),
                    },
                    ..Default::default()
                })
                .into()
        };
        let mut parts = column![
            form::heading(theme, backcord_iced_kit::i18n::tr("ROLE STYLE")),
            row![
                tile(
                    "Solid",
                    RoleStyle::Solid,
                    role_colour(draft.color).into(),
                    true
                ),
                tile(
                    "Gradient",
                    RoleStyle::Gradient,
                    super::role_fill(
                        if style == RoleStyle::Gradient {
                            draft.color
                        } else {
                            0x5865f2
                        },
                        Some(
                            draft
                                .secondary_color
                                .filter(|_| style == RoleStyle::Gradient)
                                .unwrap_or(0xeb459e)
                        ),
                        None,
                    ),
                    allowed
                ),
                tile(
                    "Holographic",
                    RoleStyle::Holographic,
                    super::role_fill(first, Some(second), Some(third)),
                    allowed
                ),
            ]
            .spacing(SWATCH_GAP),
        ]
        .spacing(8);
        if !allowed {
            parts = parts.push(form::note(
                theme,
                backcord_iced_kit::i18n::tr("Unlock new role styles with Boosting."),
            ));
        }
        match style {
            RoleStyle::Holographic => {
                parts = parts.push(form::note(
                    theme,
                    backcord_iced_kit::i18n::tr(
                        "The \"Holographic\" role style doesn't require you to select any colors.",
                    ),
                ));
            }
            RoleStyle::Gradient => {
                let secondary = screen.roles.secondary;
                let which = |label: &'static str, colour: u32, on: bool| -> Element<'a, Message> {
                    let fill = role_colour(colour);
                    let (accent, line) = (theme.accent, theme.line);
                    button(
                        row![
                            container(Space::new())
                                .width(16)
                                .height(16)
                                .style(move |_| crate::style::rounded(fill, 8.0)),
                            text(backcord_iced_kit::i18n::tr(label)).size(14),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                    )
                    .padding([6, 10])
                    .on_press(local(Event::EditSecondary(label == "Secondary Color")))
                    .style(move |_, _| button::Style {
                        background: None,
                        text_color: theme.text,
                        border: iced::Border {
                            color: if on { accent } else { line },
                            width: 1.0,
                            radius: 6.0.into(),
                        },
                        ..Default::default()
                    })
                    .into()
                };
                let second = draft.secondary_color.unwrap_or(DEFAULT_ROLE_COLOR);
                parts = parts.push(
                    row![
                        which("Primary Color", draft.color, !secondary),
                        which("Secondary Color", second, secondary),
                    ]
                    .spacing(8),
                );
                parts = parts.push(if secondary {
                    self.role_colours(second, &draft.id, editable, screen, true)
                } else {
                    self.role_colours(draft.color, &draft.id, editable, screen, false)
                });
            }
            RoleStyle::Solid => {
                parts =
                    parts.push(self.role_colours(draft.color, &draft.id, editable, screen, false));
            }
        }
        parts.into()
    }

    /// How a member's name looks in the role, as Discord's editor shows
    /// it: Wumpus saying "rocks are really old".
    fn role_sample(self, draft: &RoleDraft) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let name = "Wumpus";
        let letters: Vec<(String, u32)> = match draft.secondary_color {
            Some(second) => {
                crate::message::gradient_letters(name, draft.color, (second, draft.tertiary_color))
            }
            None => name
                .chars()
                .map(|letter| {
                    (
                        letter.to_string(),
                        if draft.color == 0 {
                            DEFAULT_ROLE_COLOR
                        } else {
                            draft.color
                        },
                    )
                })
                .collect(),
        };
        let shown = row(letters
            .into_iter()
            .map(|(letter, rgb)| text(letter).size(16).font(SEMIBOLD).color(hex(rgb)).into()));
        let sunken = theme.sunken;
        container(
            column![
                shown,
                text(backcord_iced_kit::i18n::tr("rocks are really old"))
                    .size(14)
                    .color(theme.text),
            ]
            .spacing(2),
        )
        .padding([10, 12])
        .width(Length::Fill)
        .style(move |_| crate::style::rounded(sunken, 8.0))
        .into()
    }

    /// Links, as Discord's: what linking asks of members, the role's
    /// requirements in their groups ("Must connect all" in one, "Must
    /// connect at least one" across them) and Clear all; and, while the
    /// role has members, Discord's word that requirements can't be added.
    fn role_links(
        self,
        draft: &'a RoleDraft,
        role: &'a RoleDetail,
        editable: bool,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut parts = column![
            form::heading(theme, backcord_iced_kit::i18n::tr("Create Linked Role")),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "Linking a connection or app requires members to connect their accounts before being added to the role."
                ),
            ),
        ]
        .spacing(8);
        if role.members > 0 {
            parts = parts.push(form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "Adding connection or app requirements to an existing role is only possible if the role has no members. Consider creating a new role instead.",
                ),
            ));
        }
        let groups = match &draft.links {
            None => return parts.push(form::note(theme, "…")).into(),
            Some(Err(why)) => {
                return parts
                    .push(form::error(theme, backcord_iced_kit::i18n::t(why)))
                    .into();
            }
            Some(Ok(groups)) => groups,
        };
        if groups.is_empty() {
            return parts.into();
        }
        let line = |link: &'a backcord_core::chat::RoleLink| -> Element<'a, Message> {
            let mut entry = column![
                text(link.connection.as_str())
                    .size(16)
                    .font(SEMIBOLD)
                    .color(theme.text)
            ];
            if let Some(test) = &link.test {
                entry = entry.push(text(test.as_str()).size(14).color(theme.secondary));
            }
            let raised = theme.raised;
            container(entry.spacing(2))
                .padding([10, 12])
                .width(Length::Fill)
                .style(move |_| rounded(raised, 6))
                .into()
        };
        parts = parts.push(
            row![
                form::heading(theme, backcord_iced_kit::i18n::tr("Requirements")),
                Space::new().width(Length::Fill),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Clear all"),
                    Kind::Ghost,
                    (editable && !draft.clearing_links).then(|| input(RoleInput::ClearLinks)),
                ),
            ]
            .align_y(Alignment::Center),
        );
        if groups.len() > 1 {
            parts = parts.push(form::note(
                theme,
                backcord_iced_kit::i18n::tr("Must connect at least one"),
            ));
        }
        for group in groups {
            if group.len() > 1 {
                parts = parts.push(form::note(
                    theme,
                    backcord_iced_kit::i18n::tr("Must connect all"),
                ));
            }
            parts = parts.push(column(group.iter().map(line)).spacing(6));
        }
        parts.into()
    }

    /// The colours: Discord's default, its colours in a bright row and a
    /// dark one, and any other as hex, applied on Enter; a gradient's
    /// second colour when `secondary`.
    pub(super) fn role_colours(
        self,
        colour: u32,
        role: &str,
        editable: bool,
        screen: &'a Screen,
        secondary: bool,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let is_default = colour == 0 || colour == DEFAULT_ROLE_COLOR;
        let swatch = |ground: Color,
                      (width, height): (f32, f32),
                      chosen: bool,
                      tick: u32,
                      press: Option<Message>|
         -> Element<'a, Message> {
            let face: Element<'a, Message> = if chosen {
                self.cx.look.glyph(Icon::Check, tick, Color::WHITE).into()
            } else {
                Space::new().into()
            };
            button(container(face).center_x(width).center_y(height))
                .padding(0)
                .width(width)
                .height(height)
                .on_press_maybe(press)
                .style(move |_, _| button::Style {
                    background: Some(ground.into()),
                    border: crate::style::round(4),
                    ..Default::default()
                })
                .into()
        };
        let pick = |picked: u32| {
            editable.then(|| {
                input(if secondary {
                    RoleInput::SecondaryColor(picked)
                } else {
                    RoleInput::Color(picked)
                })
            })
        };
        let swatches = |colours: &[u32]| {
            row(colours.iter().map(|picked| {
                swatch(
                    hex(*picked),
                    (SWATCH, SWATCH),
                    colour == *picked,
                    14,
                    pick(*picked),
                )
            }))
            .spacing(SWATCH_GAP)
        };
        let custom = !is_default && !ROLE_COLORS.contains(&colour);
        let typed = screen
            .roles
            .hex
            .as_ref()
            .filter(|(id, _)| id == role)
            .map(|(_, text)| text.clone());
        let shown = typed.unwrap_or_else(|| {
            format!(
                "#{:06x}",
                if colour == 0 {
                    DEFAULT_ROLE_COLOR
                } else {
                    colour
                }
            )
        });
        let field = controls::field(theme, HEX, "#99aab5", &shown, false, editable)
            .size(14)
            .padding([9.0, 10.0])
            .width(SMALL_FIELD);
        let hex_field: Element<'a, Message> = if editable {
            field
                .on_input(|text| local(Event::Hex(text)))
                .on_submit(local(Event::ApplyHex))
                .into()
        } else {
            field.into()
        };
        row![
            swatch(
                hex(DEFAULT_ROLE_COLOR),
                DEFAULT_SWATCH,
                is_default,
                20,
                pick(DEFAULT_ROLE_COLOR)
            ),
            column![swatches(&ROLE_COLORS[..10]), swatches(&ROLE_COLORS[10..])].spacing(SWATCH_GAP),
            swatch(role_colour(colour), (CUSTOM, CUSTOM), custom, 20, None),
            hex_field,
        ]
        .spacing(SWATCH_GAP)
        .align_y(Alignment::Center)
        .into()
    }

    /// The icon: the picture, the emoji or a placeholder in its box, what
    /// unlocks it, Choose Image and Remove Icon, and an emoji typed in.
    pub(super) fn role_icon(
        self,
        core: &'a ServerSettings,
        page: &'a RolesPage,
        role: &'a RoleDetail,
        rules: &RoleRules,
        editable: bool,
        screen: &'a Screen,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let Some(draft) = &page.open else {
            return Space::new().into();
        };
        let reading = core.reading.is_some();
        let unlocked = page.original.role_icons;
        let usable = editable && page.icon_editable(rules);
        let side_px = ICON_SHOWN as u32;
        let handle = match &draft.icon {
            PictureEdit::Keep => role
                .icon
                .as_deref()
                .and_then(|url| self.cx.picture(url, side_px, side_px, true)),
            PictureEdit::Reset => None,
            PictureEdit::New(picked) => self.cx.fit(&picked.preview, side_px, side_px, true),
        };
        let emoji = draft.emoji.as_deref().or(match draft.icon {
            PictureEdit::Keep => role.unicode_emoji.as_deref(),
            _ => None,
        });
        let has_icon = handle.is_some() || emoji.is_some();
        let shown: Element<'a, Message> = match (handle, emoji) {
            (Some(handle), _) => Pic::square(handle, ICON_SHOWN).into(),
            (None, Some(emoji)) => text(emoji.to_owned()).size(36).into(),
            (None, None) => self.cx.look.glyph(Icon::Image, 24, theme.muted).into(),
        };
        let sunken = theme.sunken;
        let mut side = column![].spacing(form::TIGHT);
        if !unlocked {
            side = side.push(form::note(
                theme,
                backcord_iced_kit::i18n::tr("Unlocks at Level 2"),
            ));
        }
        if reading {
            side = side.push(form::note(
                theme,
                backcord_iced_kit::i18n::tr("Reading the picture..."),
            ));
        }
        let mut buttons = vec![
            action(
                theme,
                backcord_iced_kit::i18n::tr("Choose Image"),
                Kind::Plain,
                (usable && !reading).then(|| message(SettingsEvent::Pick(ServerPicture::RoleIcon))),
            )
            .into(),
        ];
        if has_icon {
            buttons.push(
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Remove Icon"),
                    Kind::Ghost,
                    usable.then(|| message(SettingsEvent::Remove(ServerPicture::RoleIcon))),
                )
                .into(),
            );
        }
        side = side.push(form::buttons(buttons));
        let typed = screen
            .roles
            .emoji
            .as_ref()
            .filter(|(id, _)| *id == draft.id)
            .map_or("", |(_, text)| text.as_str());
        let field = controls::field(
            theme,
            EMOJI,
            backcord_iced_kit::i18n::tr("Emoji"),
            typed,
            false,
            usable,
        )
        .size(14)
        .padding([9.0, 10.0])
        .width(SMALL_FIELD);
        let field: Element<'a, Message> = if usable {
            field
                .on_input(|text| local(Event::Emoji(text)))
                .on_submit(local(Event::UseEmoji))
                .into()
        } else {
            field.into()
        };
        side = side.push(form::buttons([
            field,
            action(
                theme,
                backcord_iced_kit::i18n::tr("Use Emoji"),
                Kind::Ghost,
                (usable && !typed.is_empty()).then(|| local(Event::UseEmoji)),
            )
            .into(),
        ]));
        form::group([
            form::heading(theme, backcord_iced_kit::i18n::tr("ROLE ICON")),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "Upload an image under 256 KB or use an emoji. We recommend at least 64x64 pixels. Members will see the icon for their highest role if they have multiple roles.",
                ),
            ),
            row![
                container(shown)
                    .center(ICON_BOX)
                    .style(move |_| rounded(sunken, 8)),
                side
            ]
            .spacing(form::GAP)
            .align_y(Alignment::Center)
            .into(),
        ])
    }

    /// Permissions: the search, Clear permissions, and each group's
    /// switches the search finds, in a list of their own.
    pub(super) fn role_permissions(
        self,
        page: &'a RolesPage,
        role: &'a RoleDetail,
        rules: &RoleRules,
        editable: bool,
        locked: bool,
        notice: &'static str,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let Some(draft) = &page.open else {
            return Space::new().into();
        };
        let clearable = (0..64)
            .map(|bit| 1u64 << bit)
            .filter(|bit| draft.permissions & bit != 0)
            .all(|bit| rules.permission_lock(&role.id, bit, true).is_none());
        let may_clear = draft.permissions != 0 && clearable;
        let clear: Element<'a, Message> = action(
            theme,
            backcord_iced_kit::i18n::tr("Clear permissions"),
            Kind::Ghost,
            (editable && may_clear).then(|| input(RoleInput::ClearPermissions)),
        )
        .into();
        let clear = if clearable {
            clear
        } else {
            tooltip(
                clear,
                controls::tip(
                    theme,
                    backcord_iced_kit::i18n::tr("You cannot clear permissions because it would remove one or more permissions from you."),
                ),
                tooltip::Position::Top,
            )
            .into()
        };
        let query = page.permission_search.to_lowercase();
        let mut rows = column![].padding(Padding {
            right: 12.0,
            ..Padding::ZERO
        });
        let mut any = false;
        for group in &ROLE_PERMISSIONS {
            let shown: Vec<_> = group
                .permissions
                .iter()
                .filter(|info| page.original.community || !info.community)
                .filter(|info| {
                    query.is_empty()
                        || [info.title, info.description].into_iter().any(|words| {
                            words.to_lowercase().contains(&query)
                                || backcord_iced_kit::i18n::tr(words)
                                    .to_lowercase()
                                    .contains(&query)
                        })
                })
                .collect();
            if shown.is_empty() {
                continue;
            }
            any = true;
            rows = rows.push(
                container(form::heading(
                    theme,
                    backcord_iced_kit::i18n::tr(group.heading).to_uppercase(),
                ))
                .padding(Padding {
                    top: 16.0,
                    bottom: 8.0,
                    ..Padding::ZERO
                }),
            );
            for info in shown {
                let bit = 1u64 << info.bit;
                let on = draft.permissions & bit != 0;
                let why = match rules.permission_lock(&role.id, bit, on) {
                    Some(PermissionLock::NotHeld) => backcord_iced_kit::i18n::tr(
                        "You cannot modify this permission because none of your roles have it.",
                    ),
                    Some(PermissionLock::WouldLose) => backcord_iced_kit::i18n::tr(
                        "You cannot modify this permission because removing it would remove it from you.",
                    ),
                    None => "",
                };
                let switch = form::switch(
                    backcord_iced_kit::i18n::tr(info.title),
                    on,
                    (editable && why.is_empty()).then(|| input(RoleInput::Permission(bit))),
                )
                .description(backcord_iced_kit::i18n::tr(info.description))
                .locked(if locked { notice } else { why });
                let mut entry = column![switch.view(self.cx.look)].spacing(4);
                if let Some(warning) = info.warning {
                    entry = entry.push(
                        text(backcord_iced_kit::i18n::t(warning))
                            .size(14)
                            .font(BOLD)
                            .color(theme.text),
                    );
                }
                entry = entry.push(form::rule(theme));
                rows = rows.push(container(entry).padding(Padding {
                    top: 4.0,
                    bottom: 12.0,
                    ..Padding::ZERO
                }));
            }
        }
        let list: Element<'a, Message> = if any {
            scroll_view(rows)
                .style(scrollbar(theme))
                .height(Length::Fill)
                .into()
        } else {
            form::note(theme, backcord_iced_kit::i18n::tr("No permissions found"))
        };
        let mut parts = column![
            row![
                search(
                    theme,
                    PERMISSION_SEARCH,
                    backcord_iced_kit::i18n::tr("Search permissions"),
                    &page.permission_search,
                    RoleInput::PermissionSearch
                ),
                clear
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        ]
        .spacing(form::GAP)
        .height(Length::Fill);
        if let Some(warning) = dangerous_warning(draft.permissions) {
            let (loud, ink) = (theme.loud, theme.text);
            parts = parts.push(
                container(
                    column![
                        text(warning).size(14).font(SEMIBOLD).color(ink),
                        text(backcord_iced_kit::i18n::tr(
                            "Elevated permissions grant higher levels of access to server settings, and should only be granted to highly trusted mods."
                        ))
                        .size(14)
                        .color(ink),
                    ]
                    .spacing(4),
                )
                .padding([10, 12])
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(Color { a: 0.1, ..loud }.into()),
                    border: iced::Border {
                        color: loud,
                        width: 1.0,
                        radius: 8.0.into(),
                    },
                    ..Default::default()
                }),
            );
        }
        parts.push(list).into()
    }
}
