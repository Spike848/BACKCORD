//! The roles in their order: @everyone's card, each role's row with its
//! handle, mark and member count, and its More menu; and the roles beside
//! the editor.

use backcord_core::{
    application::{RoleInput, RoleLock, RoleRules, RolesPage, ServerSettings},
    chat::RoleDetail,
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Padding,
    widget::{Space, button, column, container, row, text, tooltip},
};

use super::{
    BUTTON, CARD, CARD_ICON, Event, GLYPH, HANDLE, HANDLE_DOT, MARK, MEMBERS, MORE, ROW, SEARCH,
    SIDE, SIDE_DOT, SIDE_ROW, SettingsEvent, Spot, empty, input, local, lock_text, role_colour,
    role_fill, search,
};
use crate::server_settings::{
    Screen, View,
    near_end::{self, NearEnd},
};
use crate::{
    app::{Message, key},
    controls::{self, Check, Item, Kind, action},
    elide::elide,
    fonts::{MEDIUM, SEMIBOLD},
    form,
    pictures::Icon,
    popover::{Popover, Side, Width},
    reorder::Reorder,
    style::rounded,
    sync::Scroll,
    widgets::{Hover, Pic, RightPress, Rows, Wrap, press::key_button, scroll_view},
};

impl<'a> View<'a> {
    /// The list: @everyone's card, the search and Create Role, and the
    /// roles in their order; or, without any, what roles are for.
    pub(super) fn roles_list(
        self,
        core: &'a ServerSettings,
        page: &'a RolesPage,
        rules: &RoleRules,
        screen: &'a Screen,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ready = !core.saving;
        let create = || {
            action(
                theme,
                tr("Create Role"),
                Kind::Primary,
                (ready && !page.awaits_list()).then(|| input(RoleInput::Create)),
            )
        };
        if page.order.is_empty() {
            return form::page([
                empty(
                    self.cx.look,
                    Icon::ShieldUser,
                    [Icon::Users, Icon::Crown],
                    tr("Organize your members"),
                    tr("Use roles to group your server members and assign permissions."),
                    Some(create().into()),
                ),
                self.everyone_card(page.everyone()),
            ]);
        }
        let listed = page.listed();
        let may_drag = page.search.is_empty() && ready;
        let first_movable = listed
            .iter()
            .take_while(|role| rules.lock(&role.id, role.position).is_some())
            .count();
        let name = |words: String| text(words).size(14).font(SEMIBOLD).color(theme.text);
        let header = row![
            container(name(t(format!("Roles – {}", listed.len())))).width(Length::Fill),
            container(name(tr("Members").to_owned())).width(MEMBERS + 2.0 * BUTTON + HANDLE),
        ]
        .spacing(10)
        .padding(Padding {
            left: 4.0 + HANDLE + 10.0,
            right: 8.0,
            bottom: 8.0,
            top: 0.0,
        });
        let mut list = column![header, form::rule(theme)];
        if listed.is_empty() {
            list = list.push(empty(
                self.cx.look,
                Icon::Search,
                [Icon::ShieldUser, Icon::Users],
                tr("No roles"),
                "",
                None,
            ));
        }
        let count = listed.len();
        let movable: Vec<bool> = listed
            .iter()
            .map(|role| may_drag && rules.lock(&role.id, role.position).is_none())
            .collect();
        // Only the rows in view and a little beyond are built, with the one
        // being dragged and the one whose menu is open, wherever they are.
        let part = screen
            .roles
            .list
            .get()
            .unwrap_or(Scroll::new(self.cx.look.window.height));
        let held = screen
            .roles
            .wanted(Spot::Row)
            .filter_map(|id| listed.iter().position(|role| role.id == id));
        let places = near_end::places(count, part.range(count, ROW, 0.0), held);
        let rows = places
            .iter()
            .map(|&index| {
                let role = listed[index];
                self.role_row(
                    role,
                    rules.lock(&role.id, role.position),
                    (index, count, first_movable),
                    movable[index],
                    screen.roles.more_at(&role.id, Spot::Row),
                )
            })
            .collect();
        let keys = listed.iter().map(|role| key(&role.id)).collect();
        // The role itself goes with its move: one made elsewhere meanwhile
        // may have taken its place in the list.
        let id = move |index: usize| listed.get(index).map(|role| role.id.clone());
        let lifted = id.clone();
        let rows = Reorder::new(rows, movable, HANDLE + 4.0, move |from, to| {
            local(Event::Moved(id(from).unwrap_or_default(), to))
        })
        .on_lift(move |index| local(Event::Lifted(index.and_then(&lifted))))
        .keys(keys)
        .part(places, ROW)
        .lifted(theme.raised, 6.0);
        list = list.push(Wrap::new(
            rows,
            NearEnd::new(part, |part| SettingsEvent::RoleLocal(Event::ListSeen(part))),
        ));
        let find = column![
            row![
                search(
                    self.cx.look,
                    SEARCH,
                    tr("Search Roles"),
                    &page.search,
                    RoleInput::Search
                ),
                create().height(40.0),
            ]
            .spacing(form::TIGHT)
            .align_y(Alignment::Center),
            form::note(
                theme,
                tr(
                    "Members use the color of the highest role they have on this list. Drag roles to reorder them.",
                ),
            ),
            self.role_reports(),
        ]
        .spacing(form::TIGHT);
        column![
            column![
                form::beside(
                    form::headline(theme, tr("Roles")),
                    action(
                        theme,
                        tr("Compare Roles"),
                        Kind::Plain,
                        super::compare::open(page),
                    )
                    .small(),
                ),
                form::note(
                    theme,
                    tr("Use roles to group your server members and assign permissions."),
                ),
            ]
            .spacing(form::TIGHT),
            self.everyone_card(page.everyone()),
            find,
            list,
        ]
        .spacing(24)
        .width(Length::Fill)
        .into()
    }

    /// @everyone's card, which opens its permissions.
    pub(super) fn everyone_card(self, everyone: Option<&'a RoleDetail>) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let name = everyone.map_or("@everyone", |role| role.name.as_str());
        let ground = theme.raised;
        let face = row![
            container(self.cx.look.glyph(Icon::Users, 20, theme.secondary))
                .center(CARD_ICON)
                .style(move |_| rounded(ground, CARD_ICON / 2.0)),
            column![
                text(tr("Default Permissions"))
                    .size(16)
                    .font(MEDIUM)
                    .color(theme.text),
                text(t(format!("{name} • applies to all server members")))
                    .size(12)
                    .color(theme.secondary)
            ]
            .spacing(2)
            .width(Length::Fill),
            self.cx.look.glyph(Icon::ChevronRight, 20, theme.secondary),
        ]
        .spacing(form::GAP)
        .align_y(Alignment::Center);
        let open = everyone.map(|role| input(RoleInput::Open(Some(role.id.clone()))));
        let face = button(
            container(face)
                .height(Length::Fill)
                .align_y(Alignment::Center),
        )
        .padding([0, 16])
        .width(Length::Fill)
        .height(CARD)
        .on_press_maybe(open.clone())
        .style(controls::outlined_lit_style(
            theme.sunken,
            theme.hover,
            theme.line,
            theme.line,
            8.0,
        ));
        key_button("@everyone", theme.text, 8.0, open, face)
    }

    /// A role in the list: its handle under the pointer, mark, name and
    /// lock, how many hold it, which opens them, and Edit (or View) and
    /// More; a right click opens More's menu too. `place` is its place, how
    /// many there are, and the first that may move.
    pub(super) fn role_row(
        self,
        role: &'a RoleDetail,
        lock: Option<RoleLock>,
        place: (usize, usize, usize),
        movable: bool,
        more_open: bool,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let open = input(RoleInput::Open(Some(role.id.clone())));
        let mut name = row![
            elide(role.name.as_str())
                .size(16)
                .font(MEDIUM)
                .color(theme.text)
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        if lock.is_some() {
            name = name.push(self.role_lock(lock));
        }
        let holders = tooltip(
            crate::widgets::press::key_button(
                format!("{}: {}", tr("View members"), role.members),
                theme.text,
                4.0,
                Some(local(Event::Members(role.id.clone()))),
                button(
                    row![
                        text(role.members.to_string()).size(16),
                        self.cx.look.glyph(Icon::User, 20, theme.secondary)
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                )
                .padding(0)
                .on_press(local(Event::Members(role.id.clone())))
                .style(controls::ink_style(theme.secondary, theme.text)),
            ),
            controls::tip(theme, tr("View members")),
            tooltip::Position::Top,
        );
        let (icon, does) = if lock.is_some() {
            (Icon::Eye, tr("View"))
        } else {
            (Icon::Pencil, tr("Edit"))
        };
        let edit = self
            .cx
            .look
            .icon_button(icon, does, Some(open.clone()))
            .size(BUTTON, GLYPH)
            .fill(theme.raised)
            .radius(BUTTON / 2.0);
        let line = row![
            Space::new().width(HANDLE),
            self.role_mark(role),
            container(name).width(Length::Fill).clip(true),
            container(holders).width(MEMBERS),
            edit,
            self.more_button(
                role,
                lock,
                Some((place, movable)),
                more_open,
                Spot::Row,
                theme.raised
            ),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        let face = button(
            container(line)
                .height(Length::Fill)
                .align_y(Alignment::Center),
        )
        .padding(Padding {
            left: 4.0,
            right: 8.0,
            ..Padding::ZERO
        })
        .width(Length::Fill)
        .height(ROW - 1.0)
        .on_press(open.clone())
        .style(controls::lit_style(None, theme.wash(0.05), 4.0));
        let face = key_button(role.name.as_str(), theme.text, 4.0, Some(open), face);
        let face: Element<'a, Message> = if movable {
            Hover::new(face, self.handle()).into()
        } else {
            face
        };
        let menu = local(Event::More(Some((role.id.clone(), Spot::Row))));
        column![
            RightPress::new(face, move |_| menu.clone()),
            form::rule(theme)
        ]
        .into()
    }

    /// A role's lock, with why in its tooltip.
    fn role_lock(self, lock: Option<RoleLock>) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        tooltip(
            self.cx.look.glyph(Icon::Lock, 16, theme.muted),
            controls::tip(theme, lock_text(lock)),
            tooltip::Position::Top,
        )
        .into()
    }

    /// A role's More button on `ground`, with its menu under it while it's
    /// open; `moves` as [`View::role_menu`] has it.
    pub(super) fn more_button(
        self,
        role: &'a RoleDetail,
        lock: Option<RoleLock>,
        moves: Option<((usize, usize, usize), bool)>,
        open: bool,
        spot: Spot,
        ground: iced::Color,
    ) -> Element<'a, Message> {
        let button = self
            .cx
            .look
            .icon_button(
                Icon::Ellipsis,
                tr("More"),
                Some(local(Event::More(Some((role.id.clone(), spot))))),
            )
            // Its tip would cover the menu it opens.
            .tipped(!open)
            .size(BUTTON, GLYPH)
            .fill(ground)
            .radius(BUTTON / 2.0);
        let menu = open.then(|| self.role_menu(role, lock, moves));
        Popover::new(button, menu, Side::Below)
            .width(Width::Own(MORE))
            .right()
            .gap(4.0)
            .outside(local(Event::More(None)))
            .into()
    }

    /// Back to the roles, over them or, with no room for them, over the
    /// open one's editor.
    pub(super) fn role_back(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let (rest, ink) = (theme.secondary, theme.text);
        let back = button(
            row![
                self.cx.look.glyph(Icon::ArrowLeft, 20, rest),
                text(tr("Back")).size(16).font(SEMIBOLD)
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding(0)
        .on_press(input(RoleInput::Open(None)))
        .style(controls::ink_style(rest, ink));
        key_button(
            tr("Back"),
            theme.text,
            4.0,
            Some(input(RoleInput::Open(None))),
            back,
        )
    }

    /// The roles beside the editor, @everyone last, the open one lit: Back
    /// and Create Role over them, each with its colour's dot and its lock,
    /// and More's menu on a right click.
    pub(super) fn role_side(
        self,
        page: &'a RolesPage,
        open: &RoleDetail,
        rules: &RoleRules,
        ready: bool,
        screen: &'a Screen,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ink = theme.text;
        let back = self.role_back();
        let create = self
            .cx
            .look
            .icon_button(
                Icon::Plus,
                tr("Create Role"),
                (ready && !page.awaits_list()).then(|| input(RoleInput::Create)),
            )
            .size(28.0, 20)
            .ink(ink);
        let mut roles = page.ordered();
        roles.extend(page.everyone());
        let count = roles.len();
        // Built as the list's rows are.
        let part = screen
            .roles
            .side
            .get()
            .unwrap_or(Scroll::new(self.cx.look.window.height));
        let held = screen
            .roles
            .wanted(Spot::Side)
            .filter_map(|id| roles.iter().position(|role| role.id == id));
        let places = near_end::places(count, part.range(count, SIDE_ROW, 0.0), held);
        let mut list = Rows::new(count as f32 * SIDE_ROW);
        for index in places {
            let role = roles[index];
            list.push(
                key(&role.id),
                index as f32 * SIDE_ROW,
                SIDE_ROW,
                self.side_row(page, role, role.id == open.id, rules, screen),
            );
        }
        let list = Wrap::new(
            list,
            NearEnd::new(part, |part| SettingsEvent::RoleLocal(Event::SideSeen(part))),
        );
        column![
            row![back, Space::new().width(Length::Fill), create].align_y(Alignment::Center),
            scroll_view(list).height(Length::Fill),
        ]
        .spacing(12)
        .width(SIDE)
        .height(Length::Fill)
        .into()
    }

    /// A role beside the editor, `lit` while it's the open one.
    fn side_row(
        self,
        page: &'a RolesPage,
        role: &'a RoleDetail,
        lit: bool,
        rules: &RoleRules,
        screen: &'a Screen,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let fill = role_fill(role.color, role.secondary_color, role.tertiary_color);
        let mut line = row![
            container(Space::new())
                .width(SIDE_DOT)
                .height(SIDE_DOT)
                .style(move |_| container::Style {
                    background: Some(fill),
                    border: crate::style::round(SIDE_DOT / 2.0),
                    ..Default::default()
                })
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        let lock = rules.lock(&role.id, role.position);
        if lock.is_some() {
            line = line.push(self.role_lock(lock));
        }
        line = line.push(
            elide(role.name.as_str())
                .size(14)
                .font(MEDIUM)
                .color(theme.text),
        );
        let pick = (!lit).then(|| input(RoleInput::Open(Some(role.id.clone()))));
        let face = button(line.height(Length::Fill))
            .padding([0, 8])
            .width(Length::Fill)
            .height(SIDE_ROW)
            .on_press_maybe(pick.clone())
            .style(controls::lit_style(
                lit.then_some(theme.active),
                if lit { theme.active } else { theme.hover },
                6.0,
            ));
        let face = key_button(role.name.as_str(), theme.text, 6.0, pick, face);
        if page.is_everyone(&role.id) {
            return face;
        }
        let menu = screen
            .roles
            .more_at(&role.id, Spot::Side)
            .then(|| self.role_menu(role, lock, None));
        let press = local(Event::More(Some((role.id.clone(), Spot::Side))));
        Popover::new(
            RightPress::new(face, move |_| press.clone()),
            menu,
            Side::Below,
        )
        .width(Width::Own(MORE))
        .gap(4.0)
        .outside(local(Event::More(None)))
        .into()
    }

    /// A row's handle to drag it by, at its start: two columns of three
    /// dots.
    fn handle(self) -> Element<'a, Message> {
        let ink = self.cx.look.theme.muted;
        let dot = move || {
            container(Space::new())
                .width(HANDLE_DOT)
                .height(HANDLE_DOT)
                .style(move |_| rounded(ink, HANDLE_DOT / 2.0))
        };
        let three = || column![dot(), dot(), dot()].spacing(HANDLE_DOT);
        container(row![three(), three()].spacing(HANDLE_DOT))
            .padding(Padding {
                left: 4.0 + 2.0 * HANDLE_DOT,
                ..Padding::ZERO
            })
            .width(HANDLE + 4.0)
            .height(ROW - 1.0)
            .align_y(Alignment::Center)
            .into()
    }

    /// A role's mark: its icon, its emoji, or Discord's shield in its colour.
    pub(super) fn role_mark(self, role: &RoleDetail) -> Element<'a, Message> {
        if let Some(handle) = role
            .icon
            .as_deref()
            .and_then(|url| self.cx.picture(url, MARK as u32, MARK as u32, true))
        {
            return Pic::square(handle, MARK).into();
        }
        if let Some(emoji) = &role.unicode_emoji {
            return container(text(emoji.clone()).size(20)).center(MARK).into();
        }
        self.cx
            .look
            .glyph(Icon::ShieldUser, MARK as u32, role_colour(role.color))
            .into()
    }

    /// A role's More menu: Duplicate Role, View Server As Role, Copy Role
    /// ID, Move Up and Move Down where `moves` has its place in the list and
    /// whether it may move, and Delete. What a locked or a managed role
    /// can't do isn't offered.
    pub(super) fn role_menu(
        self,
        role: &'a RoleDetail,
        lock: Option<RoleLock>,
        moves: Option<((usize, usize, usize), bool)>,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let item =
            |label: &'static str, icon: Icon, danger: bool, enabled: bool, press: Message| {
                look.choice_item(
                    Item {
                        picture: None,
                        label: label.into(),
                        icon: Some(icon),
                        danger,
                        slot: true,
                        disabled: !enabled,
                        subtitle: None,
                        check: Check::None,
                    },
                    crate::widgets::press::Role::Option { chosen: false },
                    press,
                )
            };
        let id = || role.id.clone();
        let own = lock.is_none() && role.managed.is_none();
        let mut rows = column![].spacing(2);
        if own {
            rows = rows.push(item(
                tr("Duplicate Role"),
                Icon::Copy,
                false,
                true,
                input(RoleInput::Duplicate(id())),
            ));
        }
        rows = rows
            .push(item(
                tr("View Server As Role"),
                Icon::Eye,
                false,
                true,
                input(RoleInput::ViewAs(id())),
            ))
            .push(item(
                if self.s.copied.as_deref() == Some(role.id.as_str()) {
                    tr("Copied!")
                } else {
                    tr("Copy Role ID")
                },
                Icon::Id,
                false,
                true,
                local(Event::CopyId(id())),
            ));
        if let Some(((index, count, first_movable), true)) = moves {
            rows = rows
                .push(controls::menu_separator(theme))
                .push(item(
                    tr("Move Up"),
                    Icon::ChevronUp,
                    false,
                    index > first_movable,
                    local(Event::Moved(id(), index.saturating_sub(1))),
                ))
                .push(item(
                    tr("Move Down"),
                    Icon::ChevronDown,
                    false,
                    index + 1 < count,
                    local(Event::Moved(id(), index + 1)),
                ));
        }
        if own {
            rows = rows.push(controls::menu_separator(theme)).push(item(
                tr("Delete"),
                Icon::Trash,
                true,
                true,
                input(RoleInput::Delete(id())),
            ));
        }
        iced::widget::opaque(
            container(rows)
                .padding(6)
                .width(MORE)
                .style(controls::menu_panel(theme)),
        )
    }
}
