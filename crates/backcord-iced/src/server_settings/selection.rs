//! Members' order, filters and selection, as Discord's Server Members has
//! them: Sort's menu, the filters its columns' headings open (when members
//! joined the server and Discord, how, their roles and Discord's signals),
//! the bar acting on the members selected, and its dialogs: Edit Roles,
//! Timeout, Remove Timeout, Kick and Ban, Prune, and Select Members by
//! List.

use backcord_core::{
    application::{
        BAN_HISTORY, BAN_REASONS, BulkDialog, BulkKind, ListDialog, MEMBER_DATES,
        MEMBER_JOIN_METHODS, MEMBER_SIGNALS, MEMBER_SORTS, MemberInput, MembersPage, PRUNE_DAYS,
        PruneDialog, SELECT_LIMIT, ServerSettings, TIMEOUT_TIMES,
    },
    chat::{MemberSignal, Permission, ServerRole},
};
use iced::{
    Alignment, Element, Length,
    widget::{Space, button, column, container, row, text, tooltip},
};

use crate::widgets::scroll_view;

use super::{
    Drop, Event as Settings, View, message,
    people::{self, JOIN_COLUMN, role_dot},
};
use crate::{
    app::Message,
    controls::{self, Check, Item, Kind, action},
    dialog,
    elide::elide,
    fonts::{BOLD, MEDIUM, SEMIBOLD},
    form,
    look::Look,
    pictures::Icon,
    popover::{Popover, Side, Width},
    style::rounded,
    theme::Theme,
};

/// The selection's dialogs' width.
const DIALOG: f32 = 480.0;
/// The menus Sort and the headings open, and at their tallest.
const MENU: f32 = 250.0;
const MENU_HEIGHT: f32 = 320.0;
/// A menu's row, its radio button and the dot in it, and its role's.
const PICK: f32 = 32.0;
const RADIO: f32 = 18.0;
const RADIO_DOT: f32 = 8.0;
const ROLE_DOT: f32 = 12.0;
/// The Roles filter's search.
const ROLE_SEARCH: &str = "members-role";
/// Edit Roles' lists' height.
const ROLE_LIST: f32 = 220.0;

/// The search field of a filter's list, for Roles.
pub(super) fn filter_search(filter: Drop) -> Option<&'static str> {
    (filter == Drop::MembersRoles).then_some(ROLE_SEARCH)
}

fn member(input: MemberInput) -> Message {
    message(Settings::Member(input))
}

/// `count` members, Discord's plural.
fn members(count: usize) -> String {
    if count == 1 {
        format!("{count} member")
    } else {
        format!("{count} members")
    }
}

/// A ticked box that sends `press`, as a row's selection; `words` name
/// it to a screen reader.
pub fn tick<'a>(view: View<'a>, words: &str, ticked: bool, press: Message) -> Element<'a, Message> {
    crate::widgets::press::key_row(
        words,
        crate::widgets::press::Role::Switch(ticked),
        view.cx.look.theme.text,
        Some(press.clone()),
        button(view.cx.look.checkbox(ticked, false))
            .padding(3)
            .on_press(press)
            .style(|_, _| button::Style::default()),
    )
}

/// A button for what asks for a second thought: the neutral face, its
/// words in the danger's ink.
pub(super) fn critical<'a>(
    theme: &Theme,
    label: &'a str,
    small: bool,
    press: Option<Message>,
) -> Element<'a, Message> {
    let (height, side, size) = if small {
        (28.0, 10.0, 14.0)
    } else {
        (36.0, 16.0, 15.0)
    };
    crate::widgets::press::key_button(
        label,
        theme.text,
        6.0,
        press.clone(),
        button(
            container(
                text(label)
                    .size(size)
                    .font(BOLD)
                    .color(theme.danger_text)
                    .wrapping(text::Wrapping::None),
            )
            .center_y(Length::Fill),
        )
        .padding([0.0, side])
        .height(height)
        .on_press_maybe(press)
        .style(controls::lit_style(
            Some(theme.button_default),
            theme.button_default_hover,
            6.0,
        )),
    )
}

/// How a menu's row shows whether it's chosen: one of several, or the one.
#[derive(Clone, Copy)]
enum Pick {
    Box(bool),
    Radio(bool),
}

/// A row of a menu to choose from: its mark, its name, and its box or
/// radio button at the end.
fn pick_row<'a>(
    look: Look<'a>,
    mark: Option<Element<'a, Message>>,
    label: impl Into<std::borrow::Cow<'a, str>>,
    pick: Pick,
    press: Option<Message>,
) -> Element<'a, Message> {
    let theme = look.theme;
    let label = label.into();
    let role = match pick {
        Pick::Box(ticked) => crate::widgets::press::Role::Switch(ticked),
        Pick::Radio(chosen) => crate::widgets::press::Role::Option { chosen },
    };
    let end: Element<'a, Message> = match pick {
        Pick::Box(ticked) => look.checkbox(ticked, false),
        Pick::Radio(on) => {
            let (accent, ring) = (theme.accent, if on { theme.accent } else { theme.muted });
            let dot = container(Space::new().width(RADIO_DOT).height(RADIO_DOT)).style(move |_| {
                rounded(
                    if on { accent } else { iced::Color::TRANSPARENT },
                    RADIO_DOT / 2.0,
                )
            });
            container(dot)
                .center(RADIO)
                .style(move |_| container::Style {
                    border: iced::Border {
                        color: ring,
                        width: 1.5,
                        radius: (RADIO / 2.0).into(),
                    },
                    ..Default::default()
                })
                .into()
        }
    };
    let ink = if press.is_some() {
        theme.text
    } else {
        theme.faint
    };
    let mut face = row![].spacing(8).align_y(Alignment::Center);
    if let Some(mark) = mark {
        face = face.push(mark);
    }
    crate::widgets::press::press(label.as_ref(), role, theme.text, press.clone())
        .round(4.0, -1.0)
        .wrap(
            button(
                container(
                    face.push(
                        container(elide(label).size(14).font(MEDIUM).color(ink))
                            .width(Length::Fill),
                    )
                    .push(end),
                )
                .center_y(Length::Fill),
            )
            .padding([0, 8])
            .width(Length::Fill)
            .height(PICK)
            .on_press_maybe(press)
            .style(controls::lit_style(None, theme.wash(0.08), 4.0)),
        )
}

/// A menu's panel round its rows, scrolled past [`MENU_HEIGHT`].
fn menu<'a>(theme: &Theme, rows: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    container(scroll_view(column(rows)))
        .padding(8)
        .max_height(MENU_HEIGHT)
        .style(controls::menu_panel(theme))
        .into()
}

/// A signal's icon, as Members' rows show it.
fn signal_icon(signal: MemberSignal) -> Icon {
    match signal {
        MemberSignal::UnusualDms => Icon::MessageCircleWarning,
        MemberSignal::TimedOut => Icon::ClockWarning,
        MemberSignal::Spammer => Icon::UserWarning,
        MemberSignal::Quarantined => Icon::MessageCircleX,
    }
}

/// A timeout's length in words: "60 seconds", "1 hour", "1 week".
fn span(seconds: u32) -> String {
    let (count, unit) = match seconds {
        seconds if seconds % (7 * 86400) == 0 => (seconds / (7 * 86400), "week"),
        seconds if seconds % 86400 == 0 => (seconds / 86400, "day"),
        seconds if seconds % 3600 == 0 => (seconds / 3600, "hour"),
        seconds if seconds % 60 == 0 && seconds > 60 => (seconds / 60, "minute"),
        seconds => (seconds, "second"),
    };
    let plural = if count == 1 { "" } else { "s" };
    backcord_iced_kit::i18n::t(format!("{count} {unit}{plural}"))
}

/// How far back a ban deletes messages, as the member's ban dialog words it.
fn history(seconds: u32) -> String {
    match seconds / 3600 {
        0 => backcord_iced_kit::i18n::tr("Don't delete any").to_owned(),
        1 => backcord_iced_kit::i18n::tr("The last hour").to_owned(),
        hours if hours <= 24 => backcord_iced_kit::i18n::t(format!("The last {hours} hours")),
        hours => backcord_iced_kit::i18n::t(format!("The last {} days", hours / 24)),
    }
}

/// A column's heading that filters: its name, how much of the row it has,
/// its size, and whether its filter narrows the list or the list is in its
/// order.
struct Heading {
    label: &'static str,
    share: u16,
    size: f32,
    filtered: bool,
    sorted: bool,
}

impl<'a> View<'a> {
    /// Sort: Discord's orders, one chosen.
    pub(super) fn member_sort(self, page: &'a MembersPage) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let toggle = message(Settings::Drop(Drop::MembersSort));
        let list = (self.s.open == Some(Drop::MembersSort)).then(|| {
            let chosen = usize::from(page.sort.max(1) - 1);
            menu(
                theme,
                MEMBER_SORTS
                    .iter()
                    .enumerate()
                    .map(|(index, name)| {
                        pick_row(
                            look,
                            None,
                            backcord_iced_kit::i18n::tr(name),
                            Pick::Radio(index == chosen),
                            Some(member(MemberInput::Sort(index as u8 + 1))),
                        )
                    })
                    .collect(),
            )
        });
        let face = action(
            theme,
            backcord_iced_kit::i18n::tr("Sort"),
            Kind::Plain,
            Some(toggle.clone()),
        )
        .icon(look.icon(Icon::ArrowsUpDown, 16, crate::theme::rgb(theme.text)))
        .small();
        Popover::new(face, list, Side::Below)
            .width(Width::Own(MENU + 30.0))
            .gap(4.0)
            .right()
            .outside(toggle)
            .into()
    }

    /// Members' columns' headings: Member Since, Joined Discord and Join
    /// Method, with Manage Server, and Roles and Signals each open their
    /// filter, their glass lit while it's narrowed; the one the list is in
    /// the order of is in the accent.
    pub(super) fn member_headings(
        self,
        core: &'a ServerSettings,
        page: &'a MembersPage,
        shares: [u16; 6],
        roomy: bool,
    ) -> Vec<Element<'a, Message>> {
        let look = self.cx.look;
        let theme = look.theme;
        let filters = &page.filters;
        let size = if roomy { 13.0 } else { 12.0 };
        let manages = self.cx.app.may(&core.server, Permission::ManageServer);
        let dates = |chosen: usize, pick: fn(usize) -> MemberInput| {
            MEMBER_DATES
                .iter()
                .enumerate()
                .map(|(index, (name, _))| {
                    pick_row(
                        look,
                        None,
                        backcord_iced_kit::i18n::tr(name),
                        Pick::Radio(index == chosen),
                        Some(member(pick(index))),
                    )
                })
                .collect::<Vec<_>>()
        };
        let head = |label: &'static str, share: u16| Heading {
            label,
            share,
            size,
            filtered: false,
            sorted: false,
        };
        let since = Heading {
            filtered: filters.joined != 0,
            sorted: matches!(page.sort, 1 | 2),
            ..head("Member Since", shares[1])
        };
        let created = Heading {
            filtered: filters.account_age != 0,
            sorted: matches!(page.sort, 3 | 4),
            ..head("Joined Discord", shares[2])
        };
        let mut cells = vec![people::heading(
            backcord_iced_kit::i18n::tr("Name"),
            size,
            theme.secondary,
            shares[0],
        )];
        if manages {
            cells.push(self.filter_heading(since, Drop::MembersJoined, None, || {
                dates(filters.joined, MemberInput::Joined)
            }));
            cells.push(self.filter_heading(created, Drop::MembersAge, None, || {
                dates(filters.account_age, MemberInput::AccountAge)
            }));
            let joins = Heading {
                filtered: !filters.join_methods.is_empty(),
                ..head("Join Method", shares[JOIN_COLUMN])
            };
            cells.push(self.filter_heading(joins, Drop::MembersJoin, None, || {
                MEMBER_JOIN_METHODS
                    .iter()
                    .map(|(kind, name)| {
                        pick_row(
                            look,
                            None,
                            backcord_iced_kit::i18n::tr(name),
                            Pick::Box(filters.join_methods.contains(kind)),
                            Some(member(MemberInput::FilterJoin(*kind))),
                        )
                    })
                    .collect()
            }));
        } else {
            for plain in [since, created] {
                let ink = if plain.sorted {
                    theme.accent
                } else {
                    theme.secondary
                };
                cells.push(people::heading(
                    backcord_iced_kit::i18n::tr(plain.label),
                    size,
                    ink,
                    plain.share,
                ));
            }
        }
        let roles = Heading {
            filtered: !filters.roles.is_empty(),
            ..head("Roles", shares[4])
        };
        cells.push(self.filter_heading(roles, Drop::MembersRoles, None, || {
            self.role_filter(core, page)
        }));
        let signals = Heading {
            filtered: !filters.signals.is_empty(),
            ..head("Signals", shares[5])
        };
        cells.push(self.filter_heading(
            signals,
            Drop::MembersSignals,
            Some("Filter based on safety info, such as timed out or engaging in unusual DM activity."),
            || {
                MEMBER_SIGNALS
                    .iter()
                    .map(|(signal, name)| {
                        pick_row(
                            look,
                            Some(look.glyph(signal_icon(*signal), 18, theme.secondary).into()),
                            backcord_iced_kit::i18n::tr(name),
                            Pick::Box(filters.signals.contains(signal)),
                            Some(member(MemberInput::FilterSignal(*signal))),
                        )
                    })
                    .collect()
            },
        ));
        cells
    }

    /// The Roles filter: a search over the server's roles, each with its
    /// dot.
    fn role_filter(self, core: &ServerSettings, page: &MembersPage) -> Vec<Element<'a, Message>> {
        let look = self.cx.look;
        let theme = look.theme;
        let typed: &'a str = &self.s.filter;
        let wanted = typed.trim().to_lowercase();
        let field = controls::field(
            theme,
            ROLE_SEARCH,
            backcord_iced_kit::i18n::tr("Select a role"),
            typed,
            false,
            true,
        )
        .size(14)
        .padding([6, 10])
        .on_input(|typed| message(Settings::Filter(typed)));
        let mut rows: Vec<Element<'a, Message>> = vec![
            container(field)
                .padding(iced::Padding::ZERO.bottom(8))
                .into(),
        ];
        rows.extend(
            self.cx
                .app
                .server_roles(&core.server)
                .into_iter()
                .filter(|role| role.id != core.server && role.name.to_lowercase().contains(&wanted))
                .map(|role| {
                    pick_row(
                        look,
                        Some(role_dot(&role, ROLE_DOT, 1.0)),
                        role.name,
                        Pick::Box(page.filters.roles.contains(&role.id)),
                        Some(member(MemberInput::FilterRole(role.id))),
                    )
                }),
        );
        rows
    }

    /// A heading that opens its column's filter, `rows`.
    fn filter_heading(
        self,
        heading: Heading,
        drop: Drop,
        tip: Option<&'static str>,
        rows: impl FnOnce() -> Vec<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let open = self.s.open == Some(drop);
        let toggle = message(Settings::Drop(drop));
        let ink = if heading.sorted {
            theme.accent
        } else if heading.filtered || open {
            theme.text
        } else {
            theme.secondary
        };
        let mark = if heading.filtered {
            theme.accent
        } else {
            theme.muted
        };
        let mut face: Element<'a, Message> = crate::widgets::press::press(
            backcord_iced_kit::i18n::tr(heading.label),
            crate::widgets::press::Role::List { open },
            theme.text,
            Some(toggle.clone()),
        )
        .round(4.0, -1.0)
        .closes(open.then(|| toggle.clone()))
        .wrap(
            button(
                row![
                    elide(backcord_iced_kit::i18n::tr(heading.label))
                        .size(heading.size)
                        .font(MEDIUM)
                        .color(ink),
                    look.glyph(Icon::Filter, 14, mark),
                ]
                .spacing(3)
                .align_y(Alignment::Center),
            )
            .padding([6, 0])
            .on_press(toggle.clone())
            .style(|_, _| button::Style::default()),
        );
        // The tip would lie over the open menu's own.
        if let Some(tip) = tip.filter(|_| !open) {
            face = tooltip(
                face,
                controls::tip(theme, backcord_iced_kit::i18n::tr(tip)),
                tooltip::Position::Top,
            )
            .gap(2)
            .into();
        }
        container(
            Popover::new(face, open.then(|| menu(theme, rows())), Side::Below)
                .width(Width::Own(MENU))
                .gap(2.0)
                .outside(toggle),
        )
        .width(Length::FillPortion(heading.share))
        .into()
    }

    /// The bar under the list while members are selected: how many and
    /// letting them all go, then what this account may do to them, the
    /// less usual behind More Options.
    pub(super) fn selection_bar(
        self,
        core: &'a ServerSettings,
        page: &'a MembersPage,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let app = &self.cx.app;
        let may = |permission| app.may(&core.server, permission);
        let bulk = |kind: BulkKind| Some(member(MemberInput::Bulk(kind)));
        let (muted, text_ink) = (theme.secondary, theme.text);
        let clear = crate::widgets::press::key_button(
            backcord_iced_kit::i18n::tr("Clear selection"),
            theme.text,
            4.0,
            Some(member(MemberInput::ClearSelection)),
            button(
                text(backcord_iced_kit::i18n::tr("Clear selection"))
                    .size(14)
                    .font(MEDIUM),
            )
            .padding(0)
            .on_press(member(MemberInput::ClearSelection))
            .style(move |_, status| button::Style {
                text_color: if controls::lights(status) {
                    text_ink
                } else {
                    muted
                },
                ..Default::default()
            }),
        );
        let mut bar = row![
            look.glyph(Icon::User, 24, theme.secondary),
            text(backcord_iced_kit::i18n::t(format!(
                "{} selected",
                members(page.selected.len())
            )))
            .size(14)
            .font(SEMIBOLD)
            .color(theme.text),
            clear,
            Space::new().width(Length::Fill),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        if may(Permission::ManageRoles) {
            bar = bar.push(
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Edit Roles"),
                    Kind::Plain,
                    bulk(BulkKind::Roles),
                )
                .small(),
            );
        }
        if may(Permission::Ban) {
            bar = bar.push(
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Ban Members"),
                    Kind::Danger,
                    bulk(BulkKind::Ban),
                )
                .icon(look.icon(Icon::Gavel, 16, crate::theme::rgb(theme.on_danger)))
                .small(),
            );
        }
        let (times_out, kicks) = (may(Permission::Moderate), may(Permission::Kick));
        if times_out || kicks {
            let toggle = message(Settings::Drop(Drop::BulkMore));
            let list = (self.s.open == Some(Drop::BulkMore)).then(|| {
                let choice = |label: &'static str, danger: bool, kind: BulkKind| {
                    look.choice_item(
                        Item {
                            picture: None,
                            label: backcord_iced_kit::i18n::tr(label).into(),
                            icon: None,
                            danger,
                            slot: false,
                            disabled: false,
                            subtitle: None,
                            check: Check::None,
                        },
                        crate::widgets::press::Role::Option { chosen: false },
                        member(MemberInput::Bulk(kind)),
                    )
                };
                let now = backcord_core::clock::now_ms();
                let mut rows = Vec::new();
                if times_out {
                    rows.push(choice("Timeout", false, BulkKind::Timeout));
                    if page
                        .selected
                        .iter()
                        .any(|member| member.timed_out_until > now)
                    {
                        rows.push(choice("Remove Timeout", false, BulkKind::RemoveTimeout));
                    }
                }
                if kicks {
                    rows.push(choice("Kick", true, BulkKind::Kick));
                }
                menu(theme, rows)
            });
            let more: Element<'a, Message> = look
                .icon_button(
                    Icon::Ellipsis,
                    backcord_iced_kit::i18n::tr("More Options"),
                    toggle.clone(),
                )
                .size(28.0, 18)
                .fill(theme.button_default)
                .ink(theme.text)
                .into();
            bar = bar.push(
                Popover::new(more, list, Side::Above)
                    .width(Width::Own(MENU))
                    .gap(4.0)
                    .right()
                    .outside(toggle),
            );
        }
        let (ground, line) = (theme.menu, theme.menu_line);
        container(bar)
            .padding([10, 12])
            .width(Length::Fill)
            .style(move |_| crate::style::panel(ground, line, 8.0))
            .into()
    }

    /// The selection's dialog, or Select by List's, over the settings.
    pub(super) fn members_dialogs(
        self,
        core: &'a ServerSettings,
        page: &'a MembersPage,
    ) -> Vec<Element<'a, Message>> {
        let mut dialogs = Vec::new();
        if let Some(bulk) = &page.bulk {
            dialogs.push(self.bulk_dialog(core, page, bulk));
        }
        if let Some(list) = &page.list {
            dialogs.push(self.list_dialog(list));
        }
        if let Some(prune) = &page.prune {
            dialogs.push(self.prune_dialog(core, prune));
        }
        dialogs
    }

    fn bulk_dialog(
        self,
        core: &'a ServerSettings,
        page: &'a MembersPage,
        bulk: &'a BulkDialog,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let count = page.selected.len();
        let ready = !bulk.sending;
        let title = match bulk.kind {
            BulkKind::Ban => format!("Ban {}?", members(count)),
            BulkKind::Kick => format!("Kick {}?", members(count)),
            BulkKind::Timeout => format!("Timeout {}", members(count)),
            BulkKind::RemoveTimeout => format!("Remove timeout from {}?", members(count)),
            BulkKind::Roles => format!("Edit roles for {}", members(count)),
        };
        let mut body = column![
            text(backcord_iced_kit::i18n::t(title))
                .size(20)
                .font(SEMIBOLD)
                .color(theme.text)
        ]
        .spacing(14)
        .padding(16);
        let reason_field =
            |label: &'static str, placeholder: &'static str| -> Element<'a, Message> {
                column![
                    form::label(theme, backcord_iced_kit::i18n::tr(label)),
                    controls::field(
                        theme,
                        "bulk-reason",
                        backcord_iced_kit::i18n::tr(placeholder),
                        &bulk.reason,
                        false,
                        ready,
                    )
                    .size(14)
                    .on_input(|typed| member(MemberInput::BulkReason(typed))),
                ]
                .spacing(8)
                .into()
            };
        let audit = "Enter a reason. This will only be visible in the Audit Log and will not be shown to the member.";
        let confirm;
        let mut kind = Kind::Danger;
        match bulk.kind {
            BulkKind::Kick => {
                confirm = "Kick";
                body = body
                    .push(form::note(
                        theme,
                        backcord_iced_kit::i18n::tr("They can rejoin with a new invite. Each kick is recorded in the audit log, and members you can't kick are skipped."),
                    ))
                    .push(reason_field("Reason for kick", audit));
            }
            BulkKind::Timeout => {
                confirm = "Timeout";
                let times = form::dropdown(
                    TIMEOUT_TIMES.map(span).to_vec(),
                    Some(bulk.choice.min(TIMEOUT_TIMES.len() - 1)),
                    self.s.open == Some(Drop::BulkTime),
                    message(Settings::Drop(Drop::BulkTime)),
                    |index| member(MemberInput::BulkChoice(index)),
                )
                .enabled(ready)
                .view(look);
                body = body
                    .push(form::label(theme, backcord_iced_kit::i18n::tr("Duration")))
                    .push(times)
                    .push(reason_field("Reason", audit));
            }
            BulkKind::RemoveTimeout => {
                confirm = "Remove Timeout";
                body = body.push(form::note(
                    theme,
                    backcord_iced_kit::i18n::tr("Remove it now to let them post and react to messages, and join voice and stage channels."),
                ));
            }
            BulkKind::Ban => {
                confirm = "Ban";
                let mut reasons = column![form::label(
                    theme,
                    backcord_iced_kit::i18n::tr("Reason for ban")
                )]
                .spacing(2);
                for (index, reason) in BAN_REASONS.iter().enumerate() {
                    reasons = reasons.push(look.choice_item(
                        Item {
                            picture: None,
                            label: backcord_iced_kit::i18n::tr(reason).into(),
                            icon: None,
                            danger: false,
                            slot: false,
                            disabled: !ready,
                            subtitle: None,
                            check: Check::Box(bulk.preset == Some(index)),
                        },
                        crate::widgets::press::Role::Option {
                            chosen: bulk.preset == Some(index),
                        },
                        member(MemberInput::BulkPreset(index)),
                    ));
                }
                body = body.push(reasons);
                if bulk.preset == Some(BAN_REASONS.len() - 1) {
                    body = body.push(
                        controls::field(
                            theme,
                            "bulk-reason",
                            backcord_iced_kit::i18n::tr(audit),
                            &bulk.reason,
                            false,
                            ready,
                        )
                        .size(14)
                        .on_input(|typed| member(MemberInput::BulkReason(typed))),
                    );
                }
                let deleted = form::dropdown(
                    BAN_HISTORY.map(history).to_vec(),
                    Some(bulk.choice.min(BAN_HISTORY.len() - 1)),
                    self.s.open == Some(Drop::BulkHistory),
                    message(Settings::Drop(Drop::BulkHistory)),
                    |index| member(MemberInput::BulkChoice(index)),
                )
                .enabled(ready)
                .view(look);
                body = body
                    .push(form::label(
                        theme,
                        backcord_iced_kit::i18n::tr("Delete message history"),
                    ))
                    .push(deleted);
            }
            BulkKind::Roles => {
                kind = Kind::Primary;
                body = body.push(self.bulk_roles(core, page, bulk));
                confirm = "Save";
            }
        }
        // Roles with none to add or remove has nothing to save.
        let nothing =
            matches!(bulk.kind, BulkKind::Roles) && bulk.add.is_empty() && bulk.remove.is_empty();
        let confirm_label = match (bulk.kind, bulk.add.len(), bulk.remove.len()) {
            (BulkKind::Roles, 0, 0) => backcord_iced_kit::i18n::tr(confirm).to_owned(),
            (BulkKind::Roles, added, 0) => backcord_iced_kit::i18n::t(match added {
                1 => "Add 1 Role".to_owned(),
                _ => format!("Add {added} Roles"),
            }),
            (BulkKind::Roles, 0, removed) => backcord_iced_kit::i18n::t(match removed {
                1 => "Remove 1 Role".to_owned(),
                _ => format!("Remove {removed} Roles"),
            }),
            _ => backcord_iced_kit::i18n::tr(confirm).to_owned(),
        };
        if let Some(error) = &bulk.error {
            body = body.push(form::error(theme, backcord_iced_kit::i18n::t(error)));
        }
        // What taking and giving these roles does to those selected.
        if matches!(bulk.kind, BulkKind::Roles) && !nothing {
            let ask = backcord_core::chat::RoleCheckAsk::Members {
                members: page
                    .selected
                    .iter()
                    .map(|member| member.person.id.clone())
                    .collect(),
                add: bulk.add.clone(),
                remove: bulk.remove.clone(),
            };
            body = body.push(
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Who loses what"),
                    Kind::Plain,
                    ready.then(|| super::roles::check::open(ask)),
                )
                .small(),
            );
        }
        body = body.push(dialog::buttons([
            action(
                theme,
                backcord_iced_kit::i18n::tr("Cancel"),
                Kind::Ghost,
                ready.then(|| member(MemberInput::BulkCancel)),
            )
            .into(),
            action(
                theme,
                if bulk.sending {
                    backcord_iced_kit::i18n::tr("Saving...").to_owned()
                } else {
                    confirm_label
                },
                kind,
                (ready && !nothing).then(|| member(MemberInput::BulkConfirm)),
            )
            .into(),
        ]));
        dialog::panel(
            theme,
            scroll_view(body).into(),
            DIALOG,
            None,
            member(MemberInput::BulkCancel),
        )
    }

    /// Edit Roles' two lists: the roles this account may give, and those
    /// the members selected hold that it may take, with how many hold each.
    fn bulk_roles(
        self,
        core: &'a ServerSettings,
        page: &'a MembersPage,
        bulk: &'a BulkDialog,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let app = &self.cx.app;
        let roles: Vec<ServerRole> = app
            .server_roles(&core.server)
            .into_iter()
            .filter(|role| role.id != core.server && app.may_grant(&core.server, &role.id))
            .collect();
        let total = page.selected.len();
        let item = |role: &ServerRole, label: String, ticked: bool, press: Message| {
            pick_row(
                look,
                Some(role_dot(role, ROLE_DOT, 1.0)),
                label,
                Pick::Box(ticked),
                (!bulk.sending).then_some(press),
            )
        };
        let mut add = column![].spacing(2);
        let mut remove = column![].spacing(2);
        let mut removes = 0;
        for role in &roles {
            add = add.push(item(
                role,
                role.name.clone(),
                bulk.add.contains(&role.id),
                member(MemberInput::BulkRole {
                    role: role.id.clone(),
                    add: true,
                }),
            ));
            let held = page
                .selected
                .iter()
                .filter(|member| member.roles.contains(&role.id))
                .count();
            if held > 0 {
                removes += 1;
                remove = remove.push(item(
                    role,
                    format!("{} ({held}/{total})", role.name),
                    bulk.remove.contains(&role.id),
                    member(MemberInput::BulkRole {
                        role: role.id.clone(),
                        add: false,
                    }),
                ));
            }
        }
        let list = |heading: &'static str,
                    rows: iced::widget::Column<'a, Message>,
                    empty: &'static str,
                    count: usize|
         -> Element<'a, Message> {
            let shown: Element<'a, Message> = if count == 0 {
                form::note(theme, backcord_iced_kit::i18n::tr(empty))
            } else {
                scroll_view(rows).height(Length::Fixed(ROLE_LIST)).into()
            };
            column![
                form::label(theme, backcord_iced_kit::i18n::tr(heading)),
                shown
            ]
            .spacing(8)
            .width(Length::Fill)
            .into()
        };
        row![
            list(
                "Roles to add",
                add,
                "There are no roles you can add.",
                roles.len()
            ),
            list(
                "Roles to remove",
                remove,
                "None of the selected members have a role you can remove.",
                removes
            ),
        ]
        .spacing(16)
        .into()
    }

    /// Prune Members: Last Seen, the roles whose holders count too, how
    /// many Discord would kick, and Prune.
    fn prune_dialog(
        self,
        core: &'a ServerSettings,
        prune: &'a PruneDialog,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let app = &self.cx.app;
        let ready = !prune.pruning;
        // One of Discord's lengths unseen, as radio buttons.
        let days = column(PRUNE_DAYS.iter().map(|days| {
            pick_row(
                look,
                None,
                backcord_iced_kit::i18n::t(if *days == 1 {
                    "more than 1 day ago".to_owned()
                } else {
                    format!("more than {days} days ago")
                }),
                Pick::Radio(*days == prune.days),
                ready.then(|| member(MemberInput::PruneDays(*days))),
            )
        }));
        let mut roles = column![].spacing(2);
        for role in app
            .server_roles(&core.server)
            .into_iter()
            .filter(|role| role.id != core.server && app.may_grant(&core.server, &role.id))
        {
            let ticked = prune.roles.contains(&role.id);
            roles = roles.push(pick_row(
                look,
                Some(role_dot(&role, ROLE_DOT, 1.0)),
                role.name,
                Pick::Box(ticked),
                ready.then(|| member(MemberInput::PruneRole(role.id))),
            ));
        }
        let count = match prune.count {
            Some(count) => Some(backcord_iced_kit::i18n::t(if count == 1 {
                "1 member will be kicked.".to_owned()
            } else {
                format!("{count} members will be kicked.")
            })),
            // The error under it says why there's no count.
            None if prune.error.is_some() => None,
            None => Some(backcord_iced_kit::i18n::tr("Loading...").to_owned()),
        };
        let mut body = column![
            text(backcord_iced_kit::i18n::tr("Prune Members"))
                .size(20)
                .font(SEMIBOLD)
                .color(theme.text),
            form::label(theme, backcord_iced_kit::i18n::tr("Last Seen")),
            days,
            form::label(
                theme,
                backcord_iced_kit::i18n::tr("Also include members with these roles")
            ),
            container(scroll_view(roles)).max_height(ROLE_LIST),
        ]
        .push(count.map(|count| text(count).size(14).color(theme.secondary)))
        .spacing(12)
        .padding(16);
        if let Some(error) = &prune.error {
            body = body.push(form::error(theme, backcord_iced_kit::i18n::t(error)));
        }
        body = body.push(dialog::buttons([
            action(
                theme,
                backcord_iced_kit::i18n::tr("Cancel"),
                Kind::Ghost,
                ready.then(|| member(MemberInput::PruneCancel)),
            )
            .into(),
            action(
                theme,
                backcord_iced_kit::i18n::tr("Prune"),
                Kind::Danger,
                (ready && prune.count.is_some_and(|count| count > 0))
                    .then(|| member(MemberInput::PruneConfirm)),
            )
            .into(),
        ]));
        dialog::panel(
            theme,
            scroll_view(body).into(),
            DIALOG,
            None,
            member(MemberInput::PruneCancel),
        )
    }

    /// Select Members by List: the ids or usernames pasted, Find Members,
    /// then what was found and Select.
    fn list_dialog(self, list: &'a ListDialog) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ready = !list.finding;
        let mut body = column![
            text(backcord_iced_kit::i18n::tr("Select Members by List"))
                .size(20)
                .font(SEMIBOLD)
                .color(theme.text),
            form::note(
                theme,
                backcord_iced_kit::i18n::t(format!("Paste up to {SELECT_LIMIT} user IDs or usernames, separated by commas or spaces.")),
            ),
            form::label(theme, backcord_iced_kit::i18n::tr("User IDs or usernames")),
            controls::field(theme, "select-by-list", "", &list.text, false, ready)
                .size(14)
                .on_input(|typed| member(MemberInput::ListText(typed)))
                .on_submit(member(MemberInput::ListFind)),
        ]
        .spacing(12)
        .padding(16);
        let mut found_count = 0;
        if let Some(found) = &list.found {
            found_count = found.found.len();
            let words = if found.unmatched.is_empty() {
                format!("Found {}", members(found_count))
            } else {
                format!(
                    "Found {}. Not matched: {}",
                    members(found_count),
                    found.unmatched.join(", ")
                )
            };
            body = body.push(
                text(backcord_iced_kit::i18n::t(words))
                    .size(14)
                    .color(theme.secondary)
                    .wrapping(text::Wrapping::WordOrGlyph),
            );
        }
        if let Some(error) = &list.error {
            body = body.push(form::error(theme, backcord_iced_kit::i18n::t(error)));
        }
        let main = if list.found.is_some() && found_count > 0 {
            action(
                theme,
                backcord_iced_kit::i18n::t(if found_count == 1 {
                    "Select 1 Member".to_owned()
                } else {
                    format!("Select {found_count} Members")
                }),
                Kind::Primary,
                Some(member(MemberInput::ListSelect)),
            )
        } else {
            action(
                theme,
                backcord_iced_kit::i18n::tr("Find Members"),
                Kind::Primary,
                ready.then(|| member(MemberInput::ListFind)),
            )
        };
        body = body.push(dialog::buttons([
            action(
                theme,
                backcord_iced_kit::i18n::tr("Cancel"),
                Kind::Ghost,
                Some(member(MemberInput::ListCancel)),
            )
            .into(),
            main.into(),
        ]));
        dialog::panel(
            theme,
            // Those not matched can be many: the buttons stay in reach.
            scroll_view(body).into(),
            DIALOG,
            None,
            member(MemberInput::ListCancel),
        )
    }
}

/// Members' notice of what the selection's last action came to.
pub fn notice<'a>(view: View<'a>, words: &'a str) -> Element<'a, Message> {
    let theme = view.cx.look.theme;
    text(backcord_iced_kit::i18n::t(words))
        .size(14)
        .color(theme.secondary)
        .into()
}
