//! One role's editor: its tabs, Display (name, style, colours, icon, how
//! they look), Permissions and Links.

use crate::widgets::scroll_view;
use backcord_core::{
    application::{
        DEFAULT_ROLE_COLOR, HOLOGRAPHIC, PermissionLock, PictureEdit, ROLE_COLORS,
        ROLE_PERMISSIONS, RoleDraft, RoleInput, RoleRules, RoleStyle, RoleTab, RolesPage,
        ServerSettings, elevated_permissions,
    },
    chat::{RoleDetail, RoleManager, ServerPicture},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Color, Element, Length, Padding,
    widget::{Space, button, column, container, row, text, tooltip},
};

use super::{
    CUSTOM, DEFAULT_SWATCH, Event, HEX, ICON_BOX, ICON_SHOWN, NAME, PERMISSION_SEARCH, SMALL_FIELD,
    STYLE_SAMPLE, STYLE_TILE, SWATCH, SWATCH_GAP, Spot, TAB, UNDERLINE, banner, empty, input, link,
    local, lock_text, role_colour, search,
};
use crate::server_settings::View;
use crate::server_settings::{Event as SettingsEvent, Screen, message};
use crate::{
    app::Message,
    controls::{self, Kind, action, lights},
    elide::elide,
    fonts::{BOLD, MEDIUM, SEMIBOLD},
    form,
    pictures::Icon,
    popover::{Popover, Side, Width},
    style::{faded, hex, rounded},
    widgets::{ColourPad, Pic},
};

/// The pad's own hex field.
const PAD_HEX: &str = "role-pad-hex";
/// The grounds a role's look is previewed on, Discord's four themes', each
/// with the ink of a message's text there.
const GROUNDS: [(u32, u32); 4] = [
    (0x323339, 0xdfe0e2),
    (0x1a1a1e, 0xdfe0e2),
    (0x070709, 0xdfe0e2),
    (0xffffff, 0x2e2f34),
];
/// Discord's blurple, its own avatars' ground.
const BLURPLE: u32 = 0x5865f2;
/// How much of a tile's message shows while it can't be picked.
const LOCKED: f32 = 0.45;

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

/// A role's colours in order: one, or its gradient's.
fn stops(colour: u32, second: Option<u32>, third: Option<u32>) -> Vec<Color> {
    match second {
        Some(second) => [colour, second].into_iter().chain(third).map(hex).collect(),
        None => vec![role_colour(colour)],
    }
}

/// A name in a role's colours, letter by letter through a gradient.
fn styled_name<'a>(name: &'a str, size: f32, colours: Vec<Color>) -> Element<'a, Message> {
    let first = colours.first().copied().unwrap_or(Color::WHITE);
    let name = elide(name).size(size).font(MEDIUM).color(first).shrink();
    if colours.len() > 1 {
        name.gradient(colours).into()
    } else {
        name.into()
    }
}

/// A field's name with the red star of one that must be filled.
fn required<'a>(theme: &crate::theme::Theme, label: &'a str) -> Element<'a, Message> {
    row![
        form::label(theme, label),
        text("*").size(16).font(MEDIUM).color(theme.danger_text)
    ]
    .spacing(4)
    .into()
}

impl<'a> View<'a> {
    /// The editor: its title and More, why it's locked or what manages it,
    /// the tabs and the open tab, scrolled but for Permissions, whose list
    /// is.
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
        let title = if everyone {
            tr("Default Permissions").to_owned()
        } else {
            t(format!("Edit Role — {}", role.name))
        };
        let notice = match (lock, role.managed) {
            (Some(_), _) => lock_text(lock),
            (None, Some(RoleManager::Booster)) => tr(
                "This role is automatically managed by Discord for Server Boosting. It cannot be manually assigned to members or deleted.",
            ),
            (None, Some(_)) => tr(
                "This role is automatically managed by an integration. It cannot be manually assigned to members or deleted.",
            ),
            (None, None) => "",
        };
        let mut head = row![
            container(
                text(title)
                    .size(20)
                    .font(SEMIBOLD)
                    .color(theme.text)
                    .wrapping(text::Wrapping::WordOrGlyph)
            )
            .width(Length::Fill)
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        if !everyone {
            head = head.push(self.more_button(
                role,
                lock,
                None,
                screen.roles.more_at(&role.id, Spot::Editor),
                Spot::Editor,
                Color::TRANSPARENT,
            ));
        }
        let mut parts: Vec<Element<'a, Message>> = vec![head.into()];
        if !notice.is_empty() {
            let icon = if lock.is_some() {
                Icon::Lock
            } else {
                Icon::CircleInfoFilled
            };
            parts.push(banner(
                self.cx.look,
                icon,
                theme.accent,
                text(notice).size(14).color(theme.text).width(Length::Fill),
            ));
        }
        let tab = |label: String, which: RoleTab, enabled: bool| {
            self.role_tab(
                label,
                draft.tab == which,
                enabled.then(|| input(RoleInput::Tab(which))),
            )
        };
        parts.push(
            column![
                row![
                    tab(tr("Display").into(), RoleTab::Display, !everyone),
                    tab(tr("Permissions").into(), RoleTab::Permissions, true),
                    tab(
                        tr("Links").into(),
                        RoleTab::Links,
                        !everyone && role.managed.is_none()
                    ),
                    tab(
                        t(format!("Manage Members ({})", role.members)),
                        RoleTab::Members,
                        !everyone
                    ),
                ]
                .spacing(24)
                .wrap(),
                form::rule(theme),
            ]
            .into(),
        );
        parts.push(match draft.tab {
            RoleTab::Display => self.role_display(core, page, role, rules, editable, screen),
            RoleTab::Permissions => {
                self.role_permissions(page, role, rules, editable, lock.is_some(), notice)
            }
            RoleTab::Links => self.role_links(draft, role, editable),
            RoleTab::Members => self.role_members(page, role, lock, everyone, ready),
        });
        let parts = column(parts).spacing(form::GAP).width(Length::Fill);
        if draft.tab == RoleTab::Permissions {
            return parts.height(Length::Fill).into();
        }
        scroll_view(parts.padding(Padding {
            right: 12.0,
            ..Padding::ZERO
        }))
        .width(Length::Fill)
        .height(Length::Fill)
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
        crate::widgets::press::key_button(
            label.clone(),
            theme.text,
            4.0,
            press.clone(),
            button(iced::widget::stack![
                container(text(label).size(16).font(SEMIBOLD))
                    .padding(Padding {
                        top: 6.0,
                        left: 4.0,
                        right: 4.0,
                        ..Padding::ZERO
                    })
                    .height(TAB),
                container(crate::widgets::motion::underline::<Message>(
                    Space::new().width(Length::Fill).height(UNDERLINE),
                    open,
                    accent,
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
            }),
        )
    }

    /// Display, in Discord's order: the name, the style and its colours, the
    /// icon, how they look, the two switches and View Server As Role.
    pub(super) fn role_display(
        self,
        core: &'a ServerSettings,
        page: &'a RolesPage,
        role: &'a RoleDetail,
        rules: &RoleRules,
        editable: bool,
        screen: &'a Screen,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let Some(draft) = &page.open else {
            return Space::new().into();
        };
        let name = form::entry(theme, NAME, "", &draft.name)
            .on_input_maybe(editable.then_some(|text| input(RoleInput::Name(text))));
        let view_as = form::beside(
            column![
                form::label(theme, tr("View Server As Role")),
                form::note(
                    theme,
                    tr(
                        "This will let you test what actions this role can take and what channels it can see. Only available to Server Owners and Admins.",
                    ),
                ),
            ]
            .spacing(4),
            action(
                theme,
                tr("View Server As Role"),
                Kind::Plain,
                Some(input(RoleInput::ViewAs(role.id.clone()))),
            )
            .icon(look.icon(Icon::Eye, 18, crate::theme::rgb(theme.text))),
        );
        form::divided(
            theme,
            24.0,
            [
                form::group([required(theme, tr("Role name")), name.into()]),
                self.role_style(page, draft, editable, screen),
                self.role_icon(core, page, role, rules, editable),
                self.role_sample(role, draft),
                form::switch(
                    tr("Display role members separately from online members"),
                    draft.hoist,
                    editable.then(|| input(RoleInput::Hoist)),
                )
                .view(look),
                form::switch(
                    tr("Allow anyone to @mention this role"),
                    draft.mentionable,
                    editable.then(|| input(RoleInput::Mentionable)),
                )
                .description(tr(
                    "Note: Members with the \"Mention @everyone, @here, and All Roles\" permission will always be able to ping this role.",
                ))
                .view(look),
                view_as,
            ],
        )
    }

    /// Discord's own avatar, its logo on blurple, `side` across.
    fn sample_avatar(self, side: f32, fade: f32) -> Element<'a, Message> {
        let ground = faded(hex(BLURPLE), fade);
        container(self.cx.look.glyph(
            Icon::Discord,
            (side * 0.6) as u32,
            faded(Color::WHITE, fade),
        ))
        .center(side)
        .style(move |_| rounded(ground, side / 2.0))
        .into()
    }

    /// Role Style, as Discord's: Solid, Gradient and Holographic tiles, each
    /// a message from someone in that style (the last two where the server's
    /// boosts allow them, else what unlocks them), then the colours: a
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
                    colours: Vec<Color>,
                    open: bool|
         -> Element<'a, Message> {
            let chosen = style == which;
            let fade = if open { 1.0 } else { LOCKED };
            let (accent, line, strip) = (theme.accent, theme.line, theme.raised);
            let colours = colours
                .into_iter()
                .map(|colour| faded(colour, fade))
                .collect();
            let sample = row![
                self.sample_avatar(20.0, fade),
                column![
                    styled_name("Wumpus", 12.0, colours),
                    elide(tr("rocks are really old"))
                        .size(10)
                        .color(faded(theme.text, fade)),
                ]
                .spacing(1),
            ]
            .spacing(6)
            .align_y(Alignment::Center);
            let mut name = row![text(tr(label)).size(14).font(MEDIUM).color(if open {
                theme.text
            } else {
                theme.muted
            })]
            .spacing(4)
            .align_y(Alignment::Center);
            if !open {
                name = name.push(self.cx.look.glyph(Icon::Lock, 12, theme.muted));
            }
            let face = column![
                container(sample)
                    .padding([0, 10])
                    .width(Length::Fill)
                    .height(STYLE_SAMPLE)
                    .align_y(Alignment::Center)
                    .clip(true),
                container(name)
                    .center_x(Length::Fill)
                    .padding([6, 4])
                    .style(move |_| rounded(strip, crate::style::corners([0.0, 0.0, 6.0, 6.0]))),
            ];
            let sunken = theme.sunken;
            crate::widgets::press::press(
                tr(label),
                crate::widgets::press::Role::Option { chosen },
                theme.text,
                (editable && open && !chosen).then(|| input(RoleInput::Style(which))),
            )
            .round(8.0, -1.0)
            .wrap(
                button(face)
                    .padding(2)
                    .width(STYLE_TILE)
                    .on_press_maybe(
                        (editable && open && !chosen).then(|| input(RoleInput::Style(which))),
                    )
                    .style(move |_, status| button::Style {
                        background: Some(sunken.into()),
                        border: iced::Border {
                            color: if chosen || (open && editable && lights(status)) {
                                accent
                            } else {
                                line
                            },
                            width: if chosen { 2.0 } else { 1.0 },
                            radius: 8.0.into(),
                        },
                        ..Default::default()
                    }),
            )
        };
        let gradient = style == RoleStyle::Gradient;
        let tiles = row![
            tile(
                "Solid",
                RoleStyle::Solid,
                vec![role_colour(draft.color)],
                true
            ),
            tile(
                "Gradient",
                RoleStyle::Gradient,
                stops(
                    if gradient { draft.color } else { BLURPLE },
                    Some(
                        draft
                            .secondary_color
                            .filter(|_| gradient)
                            .unwrap_or(0xeb459e)
                    ),
                    None,
                ),
                allowed
            ),
            tile(
                "Holographic",
                RoleStyle::Holographic,
                stops(first, Some(second), Some(third)),
                allowed
            ),
        ]
        .spacing(12)
        .wrap();
        let mut parts = column![form::label(theme, tr("Role Style")), tiles].spacing(form::TIGHT);
        if !allowed {
            parts = parts.push(self.styles_locked());
        }
        parts = parts.push(
            container(required(theme, tr("Role color"))).padding(Padding {
                top: form::TIGHT,
                ..Padding::ZERO
            }),
        );
        parts = parts.push(form::note(
            theme,
            tr("Members use the color of the highest role they have on the roles list."),
        ));
        match style {
            RoleStyle::Holographic => {
                parts = parts.push(form::note(
                    theme,
                    tr("The \"Holographic\" role style doesn't require you to select any colors."),
                ));
            }
            RoleStyle::Gradient => {
                let secondary = screen.roles.secondary;
                let which = |label: &'static str, colour: u32, on: bool| -> Element<'a, Message> {
                    let fill = role_colour(colour);
                    let (ink, accent, line) = (theme.text, theme.accent, theme.line);
                    crate::widgets::press::key_row(
                        tr(label),
                        crate::widgets::press::Role::Option { chosen: on },
                        theme.text,
                        Some(local(Event::EditSecondary(label == "Secondary Color"))),
                        button(
                            row![
                                container(Space::new())
                                    .width(16)
                                    .height(16)
                                    .style(move |_| rounded(fill, 8.0)),
                                text(tr(label)).size(14),
                            ]
                            .spacing(8)
                            .align_y(Alignment::Center),
                        )
                        .padding([6, 10])
                        .on_press(local(Event::EditSecondary(label == "Secondary Color")))
                        .style(move |_, _| button::Style {
                            background: None,
                            text_color: ink,
                            border: iced::Border {
                                color: if on { accent } else { line },
                                width: 1.0,
                                radius: 6.0.into(),
                            },
                            ..Default::default()
                        }),
                    )
                };
                let second = draft.secondary_color.unwrap_or(DEFAULT_ROLE_COLOR);
                parts = parts.push(
                    row![
                        which("Primary Color", draft.color, !secondary),
                        which("Secondary Color", second, secondary),
                    ]
                    .spacing(8)
                    .wrap()
                    .vertical_spacing(8),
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

    /// What unlocks Gradient and Holographic: Discord's words, and its
    /// button to Server Boost.
    fn styles_locked(self) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let (first, second, third) = HOLOGRAPHIC;
        let (ground, edge) = (theme.sunken, theme.line);
        container(form::beside(
            column![
                row![
                    text(tr("Make certain roles"))
                        .size(16)
                        .font(SEMIBOLD)
                        .color(theme.text),
                    styled_name(tr("magical"), 16.0, stops(first, Some(second), Some(third))),
                ]
                .spacing(5),
                form::note(theme, tr("Unlock new role styles with Boosting.")),
            ]
            .spacing(2),
            action(
                theme,
                tr("Unlock with Boosting"),
                Kind::Primary,
                Some(message(SettingsEvent::BoostServer)),
            )
            .icon(look.icon(Icon::Gem, 18, crate::theme::rgb(theme.on_accent))),
        ))
        .padding([12, 16])
        .width(Length::Fill)
        .style(move |_| container::Style {
            border: crate::style::edge(edge, 8.0),
            ..rounded(ground, 8)
        })
        .into()
    }

    /// The icon the draft gives the role, `side` across: its picture or its
    /// emoji.
    fn draft_icon(
        self,
        role: &RoleDetail,
        draft: &RoleDraft,
        side: f32,
    ) -> Option<Element<'a, Message>> {
        let px = side as u32;
        let handle = match &draft.icon {
            PictureEdit::Keep => role
                .icon
                .as_deref()
                .filter(|_| draft.emoji.is_none())
                .and_then(|url| self.cx.picture(url, px, px, true)),
            PictureEdit::Reset => None,
            PictureEdit::New(picked) => self.cx.fit(&picked.preview, px, px, true),
        };
        if let Some(handle) = handle {
            return Some(Pic::square(handle, side).into());
        }
        let emoji = draft.emoji.as_deref().or(match draft.icon {
            PictureEdit::Keep => role.unicode_emoji.as_deref(),
            _ => None,
        })?;
        Some(
            container(text(emoji.to_owned()).size(side * 0.8))
                .center(side)
                .into(),
        )
    }

    /// How a member's name looks in the role on Discord's four grounds, as
    /// its editor shows it: Wumpus saying "rocks are really old".
    fn role_sample(self, role: &RoleDetail, draft: &RoleDraft) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let last = GROUNDS.len() - 1;
        let lines =
            GROUNDS
                .iter()
                .enumerate()
                .map(|(at, &(ground, ink))| -> Element<'a, Message> {
                    let mut name = row![styled_name(
                        "Wumpus",
                        16.0,
                        stops(draft.color, draft.secondary_color, draft.tertiary_color),
                    )]
                    .spacing(4)
                    .align_y(Alignment::Center);
                    if let Some(icon) = self.draft_icon(role, draft, 20.0) {
                        name = name.push(icon);
                    }
                    let round = |on: bool| if on { 8.0 } else { 0.0 };
                    let (top, foot) = (round(at == 0), round(at == last));
                    container(
                        row![
                            self.sample_avatar(40.0, 1.0),
                            column![
                                name,
                                text(tr("rocks are really old")).size(16).color(hex(ink)),
                            ]
                            .spacing(2),
                        ]
                        .spacing(form::GAP)
                        .align_y(Alignment::Center),
                    )
                    .padding([10, 16])
                    .width(Length::Fill)
                    .style(move |_| {
                        rounded(hex(ground), crate::style::corners([top, top, foot, foot]))
                    })
                    .into()
                });
        let edge = theme.line;
        container(column(lines))
            .padding(1)
            .width(Length::Fill)
            .style(move |_| container::Style {
                border: crate::style::edge(edge, 9.0),
                ..Default::default()
            })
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
        let look = self.cx.look;
        let theme = look.theme;
        let mut parts = column![
            form::label(theme, tr("Create Linked Role")),
            form::note(
                theme,
                tr(
                    "Linking a connection or app requires members to connect their accounts before being added to the role."
                ),
            ),
        ]
        .spacing(form::TIGHT);
        if role.members > 0 {
            parts = parts.push(banner(
                look,
                Icon::TriangleAlert,
                theme.idle,
                text(tr(
                    "Adding connection or app requirements to an existing role is only possible if the role has no members. Consider creating a new role instead.",
                ))
                .size(14)
                .color(theme.text)
                .width(Length::Fill),
            ));
        }
        let groups = match &draft.links {
            None => return parts.push(form::coming(theme, tr("Loading..."))).into(),
            Some(Err(why)) => {
                let again = input(RoleInput::Tab(RoleTab::Links));
                return parts.push(self.unsent(why, again)).into();
            }
            Some(Ok(groups)) => groups,
        };
        if groups.is_empty() {
            return parts
                .push(empty(
                    look,
                    Icon::Link,
                    [Icon::ShieldUser, Icon::Puzzle],
                    tr("This role has no requirements"),
                    "",
                    None,
                ))
                .into();
        }
        let line = |link: &'a backcord_core::chat::RoleLink| -> Element<'a, Message> {
            let mut entry = column![
                text(link.connection.as_str())
                    .size(16)
                    .font(MEDIUM)
                    .color(theme.text)
            ];
            if let Some(test) = &link.test {
                entry = entry.push(text(test.as_str()).size(14).color(theme.secondary));
            }
            let (ground, disc, edge) = (theme.sunken, theme.raised, theme.line);
            container(
                row![
                    container(look.glyph(Icon::Link, 18, theme.secondary))
                        .center(32)
                        .style(move |_| rounded(disc, 16)),
                    entry.spacing(2),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
            .padding([10, 12])
            .width(Length::Fill)
            .style(move |_| container::Style {
                border: crate::style::edge(edge, 8.0),
                ..rounded(ground, 8)
            })
            .into()
        };
        parts = parts.push(
            row![
                form::label(theme, tr("Requirements")),
                Space::new().width(Length::Fill),
                link(
                    theme,
                    tr("Clear all"),
                    theme.danger_text,
                    (editable && !draft.clearing_links).then(|| input(RoleInput::ClearLinks)),
                ),
            ]
            .padding(Padding {
                top: form::TIGHT,
                ..Padding::ZERO
            })
            .align_y(Alignment::Center),
        );
        if groups.len() > 1 {
            parts = parts.push(form::note(theme, tr("Must connect at least one")));
        }
        for group in groups {
            if group.len() > 1 {
                parts = parts.push(form::note(theme, tr("Must connect all")));
            }
            parts = parts.push(column(group.iter().map(line)).spacing(6));
        }
        parts.into()
    }

    /// The colours: Discord's default, its colours in a bright row and a
    /// dark one, and any other from a pad, which the last swatch opens, or
    /// as hex, applied once whole; a gradient's second colour when
    /// `secondary`.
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
        let swatch = |words: String,
                      ground: Color,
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
            crate::widgets::press::press(
                words,
                crate::widgets::press::Role::Option { chosen },
                theme.text,
                press.clone(),
            )
            .round(4.0, -1.0)
            .wrap(
                button(container(face).center_x(width).center_y(height))
                    .padding(0)
                    .width(width)
                    .height(height)
                    .on_press_maybe(press)
                    .style(move |_, _| button::Style {
                        background: Some(ground.into()),
                        border: crate::style::round(4),
                        ..Default::default()
                    }),
            )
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
                    format!("#{picked:06x}"),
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
        let code = |id: &'static str| {
            controls::field(theme, id, "#99aab5", &shown, false, editable)
                .size(14)
                .padding([9.0, 10.0])
                .on_input_maybe(editable.then_some(|text| local(Event::Hex(text))))
                .on_submit_maybe(editable.then(|| local(Event::ApplyHex)))
        };
        let hex_field = code(HEX).width(SMALL_FIELD);
        // The custom colour's swatch, with an eyedropper in its corner, and
        // the pad it opens.
        let ground = role_colour(colour);
        let own: Element<'a, Message> = if custom {
            self.cx.look.glyph(Icon::Check, 20, Color::WHITE).into()
        } else {
            Space::new().into()
        };
        let edge = theme.line;
        let own = crate::widgets::press::press(
            tr("Custom Color"),
            crate::widgets::press::Role::List {
                open: screen.roles.pad.as_ref().is_some_and(|(id, _)| id == role),
            },
            theme.text,
            editable.then(|| local(Event::Pad(Some(colour)))),
        )
        .round(4.0, -1.0)
        .closes(
            screen
                .roles
                .pad
                .as_ref()
                .is_some_and(|(id, _)| id == role)
                .then(|| local(Event::Pad(None))),
        )
        .wrap(
            button(iced::widget::stack![
                container(own).center_x(CUSTOM).center_y(CUSTOM),
                container(self.cx.look.glyph(Icon::Eyedropper, 12, Color::WHITE))
                    .padding(4)
                    .align_right(CUSTOM),
            ])
            .padding(0)
            .width(CUSTOM)
            .height(CUSTOM)
            .on_press_maybe(editable.then(|| local(Event::Pad(Some(colour)))))
            .style(move |_, _| button::Style {
                background: Some(ground.into()),
                border: crate::style::edge(edge, 4.0),
                ..Default::default()
            }),
        );
        let pad = screen
            .roles
            .pad
            .as_ref()
            .filter(|(id, _)| editable && id == role)
            .map(|(_, point)| {
                form::colour_card(
                    theme,
                    ColourPad::new(*point, |point| local(Event::Hsv(point))),
                    code(PAD_HEX),
                )
            });
        let own = Popover::new(own, pad, Side::Below)
            .width(Width::Own(form::COLOUR_CARD))
            .gap(6.0)
            .outside(local(Event::Pad(None)));
        let picks = row![
            swatch(
                tr("Default").to_owned(),
                hex(DEFAULT_ROLE_COLOR),
                DEFAULT_SWATCH,
                is_default,
                20,
                pick(DEFAULT_ROLE_COLOR)
            ),
            column![swatches(&ROLE_COLORS[..10]), swatches(&ROLE_COLORS[10..])].spacing(SWATCH_GAP),
            own,
        ]
        .spacing(SWATCH_GAP)
        .align_y(Alignment::Center)
        // The color of one's own under the rest in a small window.
        .wrap()
        .vertical_spacing(SWATCH_GAP);
        column![picks, hex_field].spacing(SWATCH_GAP).into()
    }

    /// The icon: the picture, the emoji or a placeholder in its box, what
    /// unlocks it, Choose Image, Choose Emoji and Remove Icon.
    pub(super) fn role_icon(
        self,
        core: &'a ServerSettings,
        page: &'a RolesPage,
        role: &'a RoleDetail,
        rules: &RoleRules,
        editable: bool,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let Some(draft) = &page.open else {
            return Space::new().into();
        };
        let reading = core.reading.is_some();
        let usable = editable && page.icon_editable(rules);
        let icon = self.draft_icon(role, draft, ICON_SHOWN);
        let has_icon = icon.is_some();
        let shown = icon.unwrap_or_else(|| look.glyph(Icon::ImagePlus, 32, theme.muted).into());
        let pick =
            (usable && !reading).then(|| message(SettingsEvent::Pick(ServerPicture::RoleIcon)));
        let mut name = row![form::label(theme, tr("Role icon"))]
            .spacing(form::TIGHT)
            .align_y(Alignment::Center);
        if !page.original.role_icons {
            let ground = theme.raised;
            name = name.push(
                container(
                    row![
                        look.glyph(
                            Icon::Gem,
                            14,
                            crate::style::seen(theme, crate::members::BOOST),
                        ),
                        text(tr("Unlocks at Level 2"))
                            .size(12)
                            .font(SEMIBOLD)
                            .color(theme.text),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                )
                .padding([3, 8])
                .style(move |_| rounded(ground, 11)),
            );
        }
        let mut buttons = vec![
            action(theme, tr("Choose Image"), Kind::Primary, pick.clone()).into(),
            action(
                theme,
                tr("Choose Emoji"),
                Kind::Plain,
                usable.then(|| local(Event::PickEmoji)),
            )
            .into(),
        ];
        if has_icon {
            buttons.push(
                action(
                    theme,
                    tr("Remove Icon"),
                    Kind::Ghost,
                    usable.then(|| message(SettingsEvent::Remove(ServerPicture::RoleIcon))),
                )
                .into(),
            );
        }
        let reading = reading.then(|| form::note(theme, tr("Reading the picture...")));
        form::group([
            name.into(),
            form::note(
                theme,
                tr(
                    "Upload an image under 256 KB or use an emoji. We recommend at least 64x64 pixels. Members will see the icon for their highest role if they have multiple roles.",
                ),
            ),
            row![
                crate::widgets::press::key_button(
                    tr("Role icon"),
                    theme.text,
                    8.0,
                    pick.clone(),
                    button(container(shown).center(ICON_BOX))
                        .padding(0)
                        .on_press_maybe(pick)
                        .style(controls::outlined_lit_style(
                            theme.sunken,
                            theme.hover,
                            theme.line,
                            theme.line,
                            8.0,
                        )),
                ),
                column![form::buttons(buttons)]
                    .push(reading)
                    .spacing(form::TIGHT)
                    .width(Length::Fill)
            ]
            .spacing(form::GAP)
            .align_y(Alignment::Center)
            .into(),
        ])
    }

    /// Permissions: the search, and each group's switches the search finds,
    /// in a list of their own, with Clear permissions beside the first
    /// group's name.
    pub(super) fn role_permissions(
        self,
        page: &'a RolesPage,
        role: &'a RoleDetail,
        rules: &RoleRules,
        editable: bool,
        locked: bool,
        notice: &'static str,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let Some(draft) = &page.open else {
            return Space::new().into();
        };
        let clearable = (0..64)
            .map(|bit| 1u64 << bit)
            .filter(|bit| draft.permissions & bit != 0)
            .all(|bit| rules.permission_lock(&role.id, bit, true).is_none());
        let may_clear = draft.permissions != 0 && clearable;
        let clear = link(
            theme,
            tr("Clear permissions"),
            theme.link,
            (editable && may_clear).then(|| input(RoleInput::ClearPermissions)),
        );
        let clear = if clearable {
            clear
        } else {
            tooltip(
                clear,
                controls::tip(
                    theme,
                    tr("You cannot clear permissions because it would remove one or more permissions from you."),
                ),
                tooltip::Position::Top,
            )
            .into()
        };
        let mut clear = Some(clear);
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
                                || tr(words).to_lowercase().contains(&query)
                        })
                })
                .collect();
            if shown.is_empty() {
                continue;
            }
            rows = rows.push(
                row![
                    container(form::label(theme, tr(group.heading))).width(Length::Fill),
                    clear.take(),
                ]
                .align_y(Alignment::Center)
                .padding(Padding {
                    top: if any { 24.0 } else { 0.0 },
                    bottom: 12.0,
                    ..Padding::ZERO
                }),
            );
            any = true;
            for info in shown {
                let bit = 1u64 << info.bit;
                let on = draft.permissions & bit != 0;
                let why = match rules.permission_lock(&role.id, bit, on) {
                    Some(PermissionLock::NotHeld) => {
                        tr("You cannot modify this permission because none of your roles have it.")
                    }
                    Some(PermissionLock::WouldLose) => tr(
                        "You cannot modify this permission because removing it would remove it from you.",
                    ),
                    None => "",
                };
                let switch = form::switch(
                    tr(info.title),
                    on,
                    (editable && why.is_empty()).then(|| input(RoleInput::Permission(bit))),
                )
                .description(tr(info.description))
                .locked(if locked { notice } else { why });
                let mut entry = column![switch.view(look)].spacing(4);
                if let Some(warning) = info.warning {
                    entry = entry.push(text(t(warning)).size(14).font(BOLD).color(theme.text));
                }
                // The whole role's lock is over the tabs.
                if !locked && !why.is_empty() {
                    entry = entry.push(text(why).size(12).color(theme.danger_text));
                }
                rows = rows.push(container(entry).padding([12, 0]));
                rows = rows.push(form::rule(theme));
            }
        }
        let list: Element<'a, Message> = if any {
            scroll_view(rows).height(Length::Fill).into()
        } else {
            empty(
                look,
                Icon::Search,
                [Icon::Lock, Icon::ShieldUser],
                tr("No permissions found"),
                "",
                None,
            )
        };
        let mut parts = column![search(
            look,
            PERMISSION_SEARCH,
            tr("Search permissions"),
            &page.permission_search,
            RoleInput::PermissionSearch
        )]
        .spacing(form::GAP)
        .height(Length::Fill);
        if let Some(ask) = page.permissions_ask() {
            parts = parts.push(
                row![
                    text(tr(
                        "Before you save, see who loses or gains these permissions."
                    ))
                    .size(14)
                    .color(theme.secondary)
                    .width(Length::Fill),
                    controls::action(
                        theme,
                        tr("Who loses what"),
                        controls::Kind::Plain,
                        Some(super::check::open(ask))
                    )
                    .small(),
                ]
                .spacing(form::TIGHT)
                .align_y(Alignment::Center),
            );
        }
        if let Some(warning) = dangerous_warning(draft.permissions) {
            parts = parts.push(banner(
                look,
                Icon::TriangleAlert,
                theme.loud,
                column![
                    text(warning).size(14).font(SEMIBOLD).color(theme.text),
                    text(tr(
                        "Elevated permissions grant higher levels of access to server settings, and should only be granted to highly trusted mods."
                    ))
                    .size(14)
                    .color(theme.text),
                ]
                .spacing(4)
                .width(Length::Fill),
            ));
        }
        parts.push(list).into()
    }
}
