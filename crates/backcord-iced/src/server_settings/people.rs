//! Members and Invites, with Discord's words: Members is a table of the
//! server's members a page at a time, found by name or id once the typing
//! stops and narrowed from its columns' headings, each row opening its
//! member's profile and its More Options their menu;
//! Invites lists the server's invites counting down, each revoked from its
//! row, with Security Actions' pause.

use crate::widgets::scroll_view;
use std::{cell::RefCell, time::Duration};

use backcord_core::{
    application::{
        Action, InviteInput, InvitesPage, KeptRoles, MEMBER_PAGE_SIZES, MemberInput, MembersPage,
        PAUSE_HOURS, ServerSettings,
    },
    chat::{JoinMethod, ListedMember, Permission, ServerRole},
    clock,
};
use iced::{
    Alignment, Color, Element, Font, Length, Padding, Task,
    widget::{Space, button, column, container, row, stack, text, tooltip},
};

use super::View;
use super::{
    Drop, Event as Settings, Screen, message, moderation, near_end::NearEnd, roles::role_colour,
};
use crate::{
    app::Message,
    controls::{self, Kind, action},
    ctx::{Ctx, Cx, Request},
    dialog,
    elide::elide,
    fonts::{MEDIUM, SEMIBOLD},
    form,
    pictures::Icon,
    popover::{Popover, Side, Width},
    style::{edge, faded, rounded},
    sync::Scroll,
    theme::Theme,
    widgets::{Hover, RightPress, Rows, Wrap},
};

/// A member's and an invite's row, and the avatars in them.
const ROW: f32 = 56.0;
const INVITE_ROW: f32 = 62.0;
const MEMBER_AVATAR: f32 = 32.0;
const INVITE_AVATAR: f32 = 24.0;
/// Discord's client searches once the typing stops this long.
const SETTLE: Duration = Duration::from_millis(300);
/// Members' search field, and the footer's page size.
const SEARCH: f32 = 200.0;
const SEARCH_HEIGHT: f32 = 32.0;
const PAGE_SIZE: f32 = 80.0;
/// The round buttons at a row's end, and their glyphs.
pub(super) const BUTTON: f32 = 28.0;
pub(super) const BUTTON_GLYPH: u32 = 18;
/// What's between two of a row's buttons.
const BUTTON_GAP: f32 = 8.0;
/// A signal's icon.
const SIGNAL: u32 = 20;
/// A role chip's height and its dot, and the list of a member's roles.
const CHIP: f32 = 24.0;
const CHIP_DOT: f32 = 10.0;
const ROLE_LIST: f32 = 220.0;
/// How much an invite's row shows while invites are paused.
const PAUSED: f32 = 0.8;
/// The Security Actions dialog's width.
const SECURITY: f32 = 480.0;
/// The corners of the card a table is in.
const CARD: f32 = 12.0;
/// The most pages the footer names at once.
const PAGER: usize = 7;
/// A page at least this wide has room for every one of a table's parts;
/// one under it leaves a member's View Profile to the row's own click.
const ROOMY: f32 = 800.0;
/// Members' columns' shares: name, member since, joined Discord, join
/// method, roles, signals; and theirs on a page with less room, where the
/// headings take what they need first.
pub(super) const MEMBER_COLUMNS: [u16; 6] = [20, 17, 17, 14, 19, 11];
const MEMBER_COLUMNS_TIGHT: [u16; 6] = [18, 18, 20, 17, 17, 12];
/// On the smallest pages the names come before the headings: theirs was
/// an ellipsis alone.
const MEMBER_COLUMNS_SMALL: [u16; 6] = [32, 15, 15, 13, 15, 10];
const SMALL_PAGE: f32 = 600.0;
/// The room a countdown with its days takes, the least its column has.
const COUNTDOWN: f32 = 96.0;
pub(super) const JOIN_COLUMN: usize = 3;
/// Invites' columns' shares, near Discord's 4, 3, 1, 2 and 2, with
/// room for "Bypass Join Applications" and a countdown.
const INVITE_COLUMNS: [(&str, u16); 5] = [
    ("Inviter", 8),
    ("Invite Code", 8),
    ("Uses", 2),
    ("Expires", 5),
    ("Roles", 5),
];
/// The page sizes' and pauses' names.
const PAGE_SIZES: [&str; 4] = ["12", "25", "50", "100"];
const PAUSES: [&str; 6] = [
    "1 hour", "2 hours", "4 hours", "6 hours", "12 hours", "24 hours",
];
/// Discord's ids count milliseconds from 2015.
pub(crate) const DISCORD_EPOCH: u64 = 1_420_070_400_000;

/// Members' list, which goes back to its top with another page.
pub(super) const MEMBERS_LIST: &str = "members-list";

/// Members' own: what's typed in the search and what was sent of it, the
/// typing's count (only the last settling searches), and the part of the
/// list, Members' or Invites', its rows were last built for.
#[derive(Default)]
pub struct Local {
    typed: String,
    sent: String,
    typing: u64,
    scroll: Option<Scroll>,
    /// The server's roles, which every row reads.
    roles: RefCell<KeptRoles>,
}

#[derive(Clone, Debug)]
pub enum Event {
    Type(String),
    /// The typing numbered so stopped long enough ago.
    Settled(u64),
    Enter,
    /// The list was scrolled near the end of its rows built.
    Scrolled(Scroll),
    /// A member's menu, from More Options or a right click, where the
    /// pointer was pressed.
    Menu(String),
    Open(String),
}

impl Local {
    /// Members left for another section: its page comes back unsearched,
    /// so its field does too. The typing's count goes on, so a search
    /// that settles late finds nothing to send.
    pub(super) fn leave(&mut self) {
        self.typed.clear();
        self.sent.clear();
        self.scroll = None;
    }

    /// The list goes back to its top.
    pub(super) fn go_to_top(&mut self) {
        self.scroll = None;
    }
}

pub(super) fn local(event: Event) -> Message {
    message(Settings::MemberLocal(event))
}

fn member(input: MemberInput) -> Message {
    message(Settings::Member(input))
}

fn invite(input: InviteInput) -> Message {
    message(Settings::Invite(input))
}

/// The members' rows in view, of those on the page.
fn in_view(page: &MembersPage, local: &Local, height: f32) -> (usize, usize) {
    let count = page.on_page().len();
    let mut scroll = local.scroll.unwrap_or(Scroll::new(height));
    // A search or page with fewer rows than were scrolled past tells of no
    // scroll of its own: the last rows are in view, not none.
    scroll.offset = scroll
        .offset
        .min((count as f32 * ROW - scroll.height).max(0.0));
    scroll.range(count, ROW, 0.0)
}

/// The pictures of the members' rows in view.
pub fn member_pictures(page: &MembersPage, local: &Local, height: f32) -> Vec<String> {
    let (first, last) = in_view(page, local, height);
    page.on_page()[first..last]
        .iter()
        .map(|member| member.person.avatar.clone())
        .filter(|url| !url.is_empty())
        .collect()
}

/// The invites' rows in view.
fn invites_in_view(page: &InvitesPage, local: &Local, height: f32) -> (usize, usize) {
    local
        .scroll
        .unwrap_or(Scroll::new(height))
        .range(page.invites.len(), INVITE_ROW, 0.0)
}

/// The inviters' pictures, of the invites' rows in view.
pub fn invite_pictures(page: &InvitesPage, local: &Local, height: f32) -> Vec<String> {
    let (first, last) = invites_in_view(page, local, height);
    page.invites[first..last]
        .iter()
        .filter_map(|invite| invite.inviter.as_ref())
        .map(|inviter| inviter.avatar.clone())
        .filter(|url| !url.is_empty())
        .collect()
}

/// A column's heading, its share of the row, cut where it doesn't fit.
pub(super) fn heading<'a>(
    words: &'a str,
    size: f32,
    ink: Color,
    share: u16,
) -> Element<'a, Message> {
    container(elide(words).size(size).font(MEDIUM).color(ink))
        .width(Length::FillPortion(share))
        .into()
}

/// A cell of a row: one line, its share of the row.
fn cell<'a>(
    words: impl Into<std::borrow::Cow<'a, str>>,
    font: Font,
    ink: Color,
    share: u16,
) -> Element<'a, Message> {
    container(elide(words).size(14).font(font).color(ink))
        .width(Length::FillPortion(share))
        .into()
}

/// A row's cells laid out as its headings': 8 px in each side and `gap`
/// apart, with the buttons at the end.
fn columns<'a>(
    cells: Vec<Element<'a, Message>>,
    gap: f32,
    end: Element<'a, Message>,
) -> Element<'a, Message> {
    row(cells)
        .push(end)
        .spacing(gap)
        .padding([0, 8])
        .align_y(Alignment::Center)
        .into()
}

/// The card a table is in: its ground, its edge and round corners.
pub(super) fn card<'a>(
    theme: &Theme,
    table: impl Into<Element<'a, Message>>,
) -> iced::widget::Container<'a, Message> {
    let (ground, line) = (theme.sunken, theme.line);
    container(table)
        .width(Length::Fill)
        .style(move |_| container::Style {
            border: edge(line, CARD),
            ..rounded(ground, CARD)
        })
}

/// A list's empty state: its mark over what it says.
pub(super) fn empty<'a>(
    mark: impl Into<Element<'a, Message>>,
    words: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    container(
        column([mark.into(), words.into()])
            .spacing(16)
            .align_x(Alignment::Center),
    )
    .padding(40)
    .center_x(Length::Fill)
    .into()
}

/// Rows still to come: a round and two bars for each, faint.
pub(super) fn placeholders<'a>(theme: &Theme) -> Element<'a, Message> {
    let wash = theme.wash(0.08);
    let bar = move |width: f32, height: f32| -> Element<'a, Message> {
        container(Space::new().width(width).height(height))
            .style(move |_| rounded(wash, height / 2.0))
            .into()
    };
    column((0..5).map(|index| {
        container(
            row![
                bar(MEMBER_AVATAR, MEMBER_AVATAR),
                column![bar(150.0 - 14.0 * index as f32, 12.0), bar(90.0, 10.0)].spacing(6),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .padding([0, 16])
        .center_y(ROW)
        .into()
    }))
    .into()
}

/// A role as a chip: its dot and name, `alpha` of it showing. It keeps
/// `room` of its row for what follows it.
fn role_chip<'a>(theme: &Theme, role: &ServerRole, alpha: f32, room: f32) -> Element<'a, Message> {
    let wash = faded(theme.wash(0.08), alpha);
    container(
        row![
            role_dot(role, CHIP_DOT, alpha),
            elide(role.name.clone())
                .size(12)
                .font(MEDIUM)
                .color(faded(theme.text, alpha))
                .reserve(room),
        ]
        .spacing(4)
        .width(Length::Shrink)
        .align_y(Alignment::Center),
    )
    .padding(Padding {
        left: 6.0,
        right: 8.0,
        ..Padding::ZERO
    })
    .width(Length::Shrink)
    .center_y(CHIP)
    .style(move |_| rounded(wash, 4))
    .into()
}

/// A role's dot, in its colour or colours.
pub(super) fn role_dot<'a>(role: &ServerRole, side: f32, alpha: f32) -> Element<'a, Message> {
    let ink = role_colour(role.color.unwrap_or_default());
    let paint = crate::access::role_paint(ink, role.gradient, alpha);
    container(Space::new().width(side).height(side))
        .style(move |_| container::Style {
            background: Some(paint),
            ..rounded(ink, side / 2.0)
        })
        .into()
}

/// The square chip saying how many more roles there are.
fn more_chip<'a>(theme: &Theme, more: usize, alpha: f32) -> Element<'a, Message> {
    let wash = faded(theme.wash(0.08), alpha);
    container(
        text(format!("+{more}"))
            .size(12)
            .font(MEDIUM)
            .color(faded(theme.text, alpha)),
    )
    .center(CHIP)
    .style(move |_| rounded(wash, 4))
    .into()
}

/// `held`, a role to a line: what "+2" opens, or says under the pointer.
fn role_list<'a>(theme: &Theme, held: &[&ServerRole]) -> Element<'a, Message> {
    let list = column(held.iter().map(|role| {
        row![
            role_dot(role, 12.0, 1.0),
            text(role.name.clone())
                .size(14)
                .font(MEDIUM)
                .color(theme.text),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    }))
    .spacing(8)
    .padding(4);
    container(scroll_view(list))
        .padding(8)
        .max_height(320.0)
        .style(controls::menu_panel(theme))
        .into()
}

/// Those of the server's roles in `held`, highest first.
fn held_roles<'r>(held: &[String], roles: &'r [ServerRole]) -> Vec<&'r ServerRole> {
    roles
        .iter()
        .filter(|role| held.contains(&role.id))
        .collect()
}

/// The footer's page numbers around `page` of `pages`, from 0, none where
/// some are left out: the first, the last, and those by the one shown.
fn page_numbers(page: usize, pages: usize) -> Vec<Option<usize>> {
    if pages <= PAGER {
        return (0..pages).map(Some).collect();
    }
    let last = pages - 1;
    // Five in a row where the page shown is by an end, else it and the two
    // beside it.
    if page < PAGER / 2 + 1 {
        (0..5).map(Some).chain([None, Some(last)]).collect()
    } else if page + PAGER / 2 + 1 > last {
        [Some(0), None]
            .into_iter()
            .chain((last - 4..pages).map(Some))
            .collect()
    } else {
        vec![
            Some(0),
            None,
            Some(page - 1),
            Some(page),
            Some(page + 1),
            None,
            Some(last),
        ]
    }
}

/// How long ago, as Discord's Members words it: `account` for Joined
/// Discord, which counts in days at least.
pub(crate) fn ago(seconds: u64, account: bool) -> String {
    let plural = |count: u64, one: &str, other: &str| {
        backcord_iced_kit::i18n::t(format!(
            "{count} {} ago",
            if count == 1 { one } else { other }
        ))
    };
    const DAY: u64 = 86_400;
    match seconds {
        0..DAY if account => backcord_iced_kit::i18n::tr("<1 day ago").to_owned(),
        0..60 => backcord_iced_kit::i18n::tr("just now").to_owned(),
        60..3_600 => plural(seconds / 60, "min", "mins"),
        3_600..DAY => plural(seconds / 3_600, "hr", "hrs"),
        // Discord's months are 30 days, and its years 360.
        DAY..2_592_000 => plural(seconds / DAY, "day", "days"),
        2_592_000..31_104_000 => plural(seconds / 2_592_000, "month", "months"),
        _ => plural(seconds / 31_104_000, "year", "years"),
    }
}

/// The time left, as Discord's timeout tooltip counts it: "2h 3m 10s".
pub(crate) fn time_left(seconds: u64) -> String {
    let parts = [
        (seconds / 86_400, "d"),
        (seconds / 3_600 % 24, "h"),
        (seconds / 60 % 60, "m"),
        (seconds % 60, "s"),
    ];
    let first = parts.iter().position(|(count, _)| *count > 0).unwrap_or(3);
    parts[first..]
        .iter()
        .map(|(count, unit)| format!("{count}{unit}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// An invite's time left as its countdown shows it: "01:02:03:04", the
/// days only when there are some; "∞" for never.
fn countdown(expires: Option<u64>, now: u64) -> String {
    let Some(expires) = expires else {
        return "∞".to_owned();
    };
    let left = expires.saturating_sub(now);
    let (days, hours, minutes, seconds) =
        (left / 86_400, left / 3_600 % 24, left / 60 % 60, left % 60);
    if days > 0 {
        format!("{days:02}:{hours:02}:{minutes:02}:{seconds:02}")
    } else {
        format!("{hours:02}:{minutes:02}:{seconds:02}")
    }
}

/// How a member joined, as Members' Join Method names it, and whether
/// Discord doesn't say.
pub(crate) fn join_method(joined: &JoinMethod) -> (String, bool) {
    let label = match joined {
        JoinMethod::Unknown => return (backcord_iced_kit::i18n::tr("Unknown").to_owned(), true),
        JoinMethod::Bot => backcord_iced_kit::i18n::tr("Bot Invite").to_owned(),
        JoinMethod::Integration(kind) => match kind.as_deref() {
            Some("twitch") => backcord_iced_kit::i18n::tr("Twitch (Integration)").to_owned(),
            Some("youtube") => backcord_iced_kit::i18n::tr("YouTube (Integration)").to_owned(),
            _ => backcord_iced_kit::i18n::tr("Integration").to_owned(),
        },
        JoinMethod::Discovery => backcord_iced_kit::i18n::tr("Server Discovery").to_owned(),
        JoinMethod::Hub => backcord_iced_kit::i18n::tr("Student Hub").to_owned(),
        JoinMethod::Invite(code) | JoinMethod::Vanity(code) => code.clone(),
        JoinMethod::Manual(Some(code)) => {
            backcord_iced_kit::i18n::t(format!("Manual Verification ({code})"))
        }
        JoinMethod::Manual(None) => backcord_iced_kit::i18n::tr("Manual Verification").to_owned(),
        JoinMethod::LinkedChannel => backcord_iced_kit::i18n::tr("Linked Channel").to_owned(),
    };
    (label, false)
}

impl super::Screen {
    pub(super) fn members_local(&mut self, event: Event, cx: &mut Cx<'_>) -> Task<Message> {
        let local = &mut self.people;
        let search = match event {
            Event::Type(typed) => {
                local.typed = typed;
                local.typing += 1;
                return crate::after(SETTLE, self::local(Event::Settled(local.typing)));
            }
            Event::Settled(typing) if typing != local.typing || local.typed == local.sent => {
                return Task::none();
            }
            Event::Settled(_) | Event::Enter => {
                local.sent.clone_from(&local.typed);
                local.sent.clone()
            }
            Event::Scrolled(scroll) => {
                local.scroll = Some(scroll);
                cx.request(Request::Ask);
                return Task::none();
            }
            Event::Menu(user) => {
                cx.request(Request::PersonMenu {
                    user,
                    location: crate::person_menu::CONTEXT_MENU,
                });
                return Task::none();
            }
            Event::Open(user) => {
                cx.dispatch(Action::ShowProfile { user, large: true });
                return Task::none();
            }
        };
        self.update(Settings::Member(MemberInput::Search(search)), cx)
    }
}

/// Where a member's row is and how it's laid out.
struct Row {
    /// Its place on the page.
    index: usize,
    now: u64,
    /// The order chosen.
    sort: u8,
    selected: bool,
    join_method: bool,
    gives_roles: bool,
    roomy: bool,
    shares: [u16; 6],
    gap: f32,
}

/// The room of a member's buttons.
fn actions_width(roomy: bool) -> f32 {
    if roomy {
        2.0 * BUTTON + BUTTON_GAP
    } else {
        BUTTON
    }
}

impl<'a> View<'a> {
    /// Members: the search, the order and the ways to choose or prune over
    /// the table, whose headings filter it; the members on the page (only
    /// those in view built), and the footer's page size, count and pager.
    /// The bar acting on those selected is at the foot.
    pub(super) fn members_page(
        self,
        core: &'a ServerSettings,
        page: &'a MembersPage,
        screen: &'a Screen,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let app = &self.cx.app;
        let join_method = app.may(&core.server, Permission::ManageServer);
        let roomy = self.roomy();
        let shares = if roomy {
            MEMBER_COLUMNS
        } else if self.page_width() < SMALL_PAGE {
            MEMBER_COLUMNS_SMALL
        } else {
            MEMBER_COLUMNS_TIGHT
        };
        let gap = if roomy { 8.0 } else { 4.0 };
        // Discord's prune takes Kick Members and Manage Server.
        let prunes = app.may(&core.server, Permission::Kick) && join_method;
        let caption = elide(if page.searched() {
            backcord_iced_kit::i18n::tr("Search Results")
        } else {
            backcord_iced_kit::i18n::tr("Recent Members")
        })
        .size(14)
        .font(MEDIUM)
        .color(theme.text);
        // With less room, the caption has a line of its own, and what's
        // after it goes on as many as its words need.
        let mut head = row![].spacing(8).align_y(Alignment::Center);
        let caption = container(caption).width(Length::Fill);
        let over = if roomy {
            head = head.push(caption);
            None
        } else {
            Some(caption)
        };
        if page.filters.any() {
            head = head.push(
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Clear"),
                    Kind::Ghost,
                    Some(member(MemberInput::ClearFilters)),
                )
                .small(),
            );
        }
        head = head
            .push(self.member_search(screen))
            .push(self.member_sort(page))
            .push(
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Select by List"),
                    Kind::Plain,
                    Some(member(MemberInput::ListOpen)),
                )
                .small(),
            );
        if prunes {
            head = head.push(super::selection::critical(
                theme,
                backcord_iced_kit::i18n::tr("Prune"),
                true,
                Some(member(MemberInput::PruneOpen)),
            ));
        }
        let head: Element<'a, Message> = match over {
            None => head.padding([8, 12]).into(),
            Some(caption) => column![caption, head.wrap().vertical_spacing(8)]
                .spacing(8)
                .padding([8, 12])
                .into(),
        };
        let mut cells = vec![super::selection::tick(
            self,
            backcord_iced_kit::i18n::tr("Select all in view"),
            page.page_selected(),
            member(MemberInput::SelectPage),
        )];
        cells.extend(self.member_headings(core, page, shares, roomy));
        let end = heading(
            if roomy {
                backcord_iced_kit::i18n::tr("Actions")
            } else {
                ""
            },
            13.0,
            theme.secondary,
            1,
        );
        let headings = container(columns(
            cells,
            gap,
            container(end).width(actions_width(roomy)).into(),
        ))
        .padding([4, 0]);
        let mut table =
            column![head, form::rule(theme), headings, form::rule(theme),].height(Length::Fill);
        let shown = page.on_page();
        if shown.is_empty() {
            let body = if page.indexing {
                empty(
                    self.members_mark(),
                    text(backcord_iced_kit::i18n::tr(
                        "Before searching, we need to index this server. Give us a bit.",
                    ))
                    .size(16)
                    .align_x(Alignment::Center)
                    .color(theme.muted),
                )
            } else if page.fetching() {
                placeholders(theme)
            } else if let Some(why) = page.failed() {
                self.unsent(why, member(MemberInput::Retry))
            } else {
                empty(
                    self.members_mark(),
                    text(backcord_iced_kit::i18n::tr(
                        "No members match these search results.",
                    ))
                    .size(16)
                    .align_x(Alignment::Center)
                    .color(theme.muted),
                )
            };
            table = table.push(container(body).height(Length::Fill).clip(true));
        } else {
            let roles = app.server_roles_kept(&core.server, &mut screen.people.roles.borrow_mut());
            let now = clock::now_ms();
            let gives_roles = app.may(&core.server, Permission::ManageRoles);
            let (first, last) = in_view(page, &screen.people, self.cx.look.window.height);
            let mut rows = Rows::new(shown.len() as f32 * ROW);
            for (index, listed) in shown.iter().enumerate().take(last).skip(first) {
                rows.push(
                    crate::app::key(&listed.person.id),
                    index as f32 * ROW,
                    ROW,
                    self.listed_member_row(
                        listed,
                        &roles,
                        Row {
                            index,
                            now,
                            sort: page.sort,
                            selected: page.is_selected(&listed.person.id),
                            join_method,
                            gives_roles,
                            roomy,
                            shares,
                            gap,
                        },
                    ),
                );
            }
            table = table.push(
                scroll_view(Wrap::new(rows, self.near_end(&screen.people)))
                    .id(iced::widget::Id::new(MEMBERS_LIST))
                    .height(Length::Fill),
            );
        }
        let mut parts = column![form::headline(
            theme,
            backcord_iced_kit::i18n::tr("Server Members")
        )]
        .spacing(16)
        .height(Length::Fill);
        if let Some(notice) = &page.notice {
            parts = parts.push(super::selection::notice(self, notice));
            if let Some(why) = &page.notice_why {
                parts = parts.push(form::error(theme, backcord_iced_kit::i18n::t(why)));
            }
        }
        // What's listed stays while Discord didn't send it again.
        if let Some(why) = page.failed().filter(|_| !page.on_page().is_empty()) {
            parts = parts.push(self.unsent_line(why, member(MemberInput::Retry)));
        }
        parts = parts
            .push(card(theme, table).height(Length::Fill))
            .push(self.members_footer(page, screen));
        if !page.selected.is_empty() {
            parts = parts.push(self.selection_bar(core, page));
        }
        parts.into()
    }

    /// Round the list's rows, which says once they're scrolled past.
    fn near_end(self, local: &Local) -> NearEnd {
        let top = Scroll::new(self.cx.look.window.height);
        NearEnd::new(local.scroll.unwrap_or(top), |part| {
            Settings::MemberLocal(Event::Scrolled(part))
        })
    }

    /// Whether the page has room for every part of a table.
    pub(super) fn roomy(self) -> bool {
        self.page_width() >= ROOMY
    }

    fn page_width(self) -> f32 {
        crate::sheet::page_width(self.cx.look.window.width, true)
    }

    /// A date and time in full, of Unix milliseconds: "Nov 30, 2026 15:04".
    pub(super) fn date_time(self, ms: u64) -> String {
        let seconds = ms / 1000;
        format!(
            "{} {}",
            backcord_iced_kit::i18n::t(clock::profile_day(seconds)),
            clock::time_on(seconds, self.cx.layout.prefs.twelve_hour_clock)
        )
    }

    /// Members' search: its glass before what's typed, and an X emptying it.
    fn member_search(self, screen: &'a Screen) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let typed = &screen.people.typed;
        let field = controls::field(
            theme,
            "members-search",
            backcord_iced_kit::i18n::tr("Search by username or id"),
            typed,
            false,
            true,
        )
        .size(14)
        .padding(Padding {
            top: 6.0,
            right: 30.0,
            bottom: 6.0,
            left: 32.0,
        })
        .on_input(|typed| local(Event::Type(typed)))
        .on_submit(local(Event::Enter))
        .width(SEARCH);
        let glass = container(look.glyph(Icon::Search, 16, theme.muted))
            .padding([0, 10])
            .center_y(Length::Fill);
        let clear = (!typed.is_empty()).then(|| -> Element<'a, Message> {
            let clear: Element<'a, Message> = look
                .icon_button(
                    Icon::X,
                    backcord_iced_kit::i18n::tr("Clear"),
                    local(Event::Type(String::new())),
                )
                .size(22.0, 14)
                .into();
            container(clear)
                .padding([0, 5])
                .align_right(Length::Fill)
                .center_y(Length::Fill)
                .into()
        });
        container(stack![field, glass].push(clear))
            .center_y(SEARCH_HEIGHT)
            .into()
    }

    /// The drawing of Members' empty states: people, and a glass over them.
    fn members_mark(self) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let (ground, accent, line) = (theme.raised, theme.accent, theme.sunken);
        let lens = look
            .glyph(Icon::Search, 18, theme.on_accent)
            .boxed(38)
            .style(move |_| container::Style {
                border: iced::Border {
                    color: line,
                    width: 4.0,
                    radius: 19.0.into(),
                },
                ..rounded(accent, 19)
            });
        stack![
            look.glyph(Icon::Users, 48, theme.secondary)
                .boxed(96)
                .style(move |_| rounded(ground, 48)),
            container(lens)
                .align_right(Length::Fill)
                .align_bottom(Length::Fill),
        ]
        .into()
    }

    /// A member: their avatar, name in their highest coloured role's
    /// colour and username, when they joined here and Discord, how, their
    /// roles, Discord's safety signals, and View Profile and More Options.
    fn listed_member_row(
        self,
        listed: &'a ListedMember,
        roles: &[ServerRole],
        place: Row,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let person = &listed.person;
        let shares = place.shares;
        // Discord colours a name by its highest coloured role.
        let name_ink = roles
            .iter()
            .filter(|role| listed.roles.contains(&role.id))
            .find_map(|role| role.color.filter(|colour| *colour != 0))
            .map_or(theme.text, crate::style::hex);
        let mut names = column![
            elide(person.name.as_str())
                .size(14)
                .font(MEDIUM)
                .color(name_ink)
        ]
        .spacing(1);
        if let Some(username) = &person.username {
            names = names.push(elide(username.as_str()).size(12).color(theme.secondary));
        }
        let created = person
            .id
            .parse::<u64>()
            .map_or(place.now, |id| (id >> 22) + DISCORD_EPOCH);
        // When, as how long ago, with the date under the pointer; in the
        // accent while the list is in its order.
        let time = |at: u64, account: bool, sorted: bool, share: u16| -> Element<'a, Message> {
            tooltip(
                cell(
                    ago(place.now.saturating_sub(at) / 1000, account),
                    MEDIUM,
                    if sorted {
                        theme.accent
                    } else {
                        theme.secondary
                    },
                    share,
                ),
                controls::tip(theme, self.date_time(at)),
                tooltip::Position::Top,
            )
            .gap(6)
            .into()
        };
        let mut cells = vec![
            super::selection::tick(
                self,
                &person.name,
                place.selected,
                member(MemberInput::Select(person.id.clone())),
            ),
            container(
                row![
                    moderation::face(self.cx, &person.avatar, &person.name, MEMBER_AVATAR),
                    container(names).width(Length::Fill).clip(true)
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .width(Length::FillPortion(shares[0]))
            .into(),
            time(listed.joined, false, matches!(place.sort, 1 | 2), shares[1]),
            time(created, true, matches!(place.sort, 3 | 4), shares[2]),
        ];
        if place.join_method {
            let (join, unknown) = self::join_method(&listed.joined_by);
            cells.push(cell(
                join,
                MEDIUM,
                if unknown {
                    theme.muted
                } else {
                    theme.secondary
                },
                shares[JOIN_COLUMN],
            ));
        }
        cells.push(
            container(self.member_roles_cell(listed, roles, &place))
                .width(Length::FillPortion(shares[4]))
                .into(),
        );
        let signal = |icon: Icon, ink: Color, tip: String| -> Element<'a, Message> {
            tooltip(
                look.glyph(icon, SIGNAL, ink),
                controls::tip(theme, tip),
                tooltip::Position::Top,
            )
            .gap(6)
            .into()
        };
        let mut signals = row![]
            .spacing(if place.roomy { 8 } else { 2 })
            .align_y(Alignment::Center);
        if listed.unusual_dms {
            signals = signals.push(signal(
                Icon::MessageCircleWarning,
                theme.muted,
                backcord_iced_kit::i18n::tr(
                    "Sent excessive DMs to non-friend server members in last 24 hrs",
                )
                .to_owned(),
            ));
        }
        if listed.timed_out_until > place.now {
            let left = (listed.timed_out_until - place.now).div_ceil(1000);
            signals = signals.push(signal(
                Icon::ClockWarning,
                theme.danger,
                backcord_iced_kit::i18n::t(format!("Timed out for {}", time_left(left))),
            ));
        }
        if listed.spammer {
            signals = signals.push(signal(
                Icon::UserWarning,
                theme.danger,
                backcord_iced_kit::i18n::tr("Engaged in suspected spam activity").to_owned(),
            ));
        }
        if listed.quarantined {
            signals = signals.push(signal(
                Icon::MessageCircleX,
                theme.muted,
                backcord_iced_kit::i18n::tr(
                    "User can't talk in server until they change their member name",
                )
                .to_owned(),
            ));
        }
        cells.push(
            container(signals)
                .width(Length::FillPortion(shares[5]))
                .clip(true)
                .into(),
        );
        let round = |icon: Icon, label: &'static str, press: Event| -> Element<'a, Message> {
            look.icon_button(icon, backcord_iced_kit::i18n::tr(label), local(press))
                .size(BUTTON, BUTTON_GLYPH)
                .fill(theme.raised)
                .radius(BUTTON / 2.0)
                .into()
        };
        let mut actions = row![].spacing(BUTTON_GAP).align_y(Alignment::Center);
        if place.roomy {
            actions = actions.push(round(
                Icon::User,
                "View Profile",
                Event::Open(person.id.clone()),
            ));
        }
        actions = actions.push(round(
            Icon::EllipsisVertical,
            "More Options",
            Event::Menu(person.id.clone()),
        ));
        let id = person.id.as_str();
        let face = crate::widgets::press::key_button(
            person.name.as_str(),
            look.theme.text,
            8.0,
            Some(local(Event::Open(person.id.clone()))),
            button(
                container(columns(
                    cells,
                    place.gap,
                    container(actions).width(actions_width(place.roomy)).into(),
                ))
                .center_y(Length::Fill),
            )
            .padding(0)
            .width(Length::Fill)
            .height(ROW)
            .on_press(local(Event::Open(person.id.clone())))
            .style(controls::lit_style(
                place.selected.then(|| theme.wash(0.1)),
                theme.wash(0.06),
                8.0,
            )),
        );
        RightPress::new(face, move |_| local(Event::Menu(id.to_owned()))).into()
    }

    /// A member's highest role, "+2" opening the list of them all, and
    /// under the pointer the + that gives them another.
    fn member_roles_cell(
        self,
        listed: &'a ListedMember,
        roles: &[ServerRole],
        place: &Row,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let held = held_roles(&listed.roles, roles);
        let more = held.len().saturating_sub(1);
        let mut chips = row![]
            .spacing(4)
            .width(Length::Shrink)
            .align_y(Alignment::Center);
        if let Some(first) = held.first() {
            let room = if more > 0 { CHIP + 4.0 } else { 0.0 };
            chips = chips.push(role_chip(theme, first, 1.0, room));
        }
        if more > 0 {
            let drop = Drop::MemberRoles(place.index);
            let toggle = message(Settings::Drop(drop));
            let list = (self.s.open == Some(drop)).then(|| role_list(theme, &held));
            let face = tooltip(
                crate::widgets::press::press(
                    backcord_iced_kit::i18n::tr("View All Roles"),
                    crate::widgets::press::Role::List {
                        open: self.s.open == Some(drop),
                    },
                    theme.text,
                    Some(toggle.clone()),
                )
                .round(4.0, -1.0)
                .closes((self.s.open == Some(drop)).then(|| toggle.clone()))
                .wrap(
                    button(more_chip(theme, more, 1.0))
                        .padding(0)
                        .on_press(toggle.clone())
                        .style(|_, _| button::Style::default()),
                ),
                controls::tip(theme, backcord_iced_kit::i18n::tr("View All Roles")),
                tooltip::Position::Top,
            )
            .gap(6);
            chips = chips.push(
                Popover::new(face, list, Side::Below)
                    .width(Width::Own(ROLE_LIST))
                    .gap(4.0)
                    .outside(toggle),
            );
        }
        let base = container(chips).width(Length::Fill).center_y(CHIP);
        if !place.gives_roles {
            return base.into();
        }
        let add: Element<'a, Message> = self
            .cx
            .look
            .icon_button(
                Icon::Add,
                backcord_iced_kit::i18n::tr("Add Roles"),
                Message::Profile(crate::profile::Event::AddRole(listed.person.id.clone())),
            )
            .size(CHIP, 14)
            .fill(theme.raised)
            .radius(4.0)
            .into();
        let over = container(add).align_right(Length::Fill).center_y(CHIP);
        Hover::new(base, over).into()
    }

    /// Members' footer: the page size while there are more than the
    /// smallest page holds, how many in all, and the pager while there's
    /// more than a page.
    fn members_footer(self, page: &'a MembersPage, screen: &'a Screen) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let total = page.count();
        let count = if page.members.is_empty() && page.fetching() {
            "...".to_owned()
        } else {
            total.to_string()
        };
        let mut footer = row![].spacing(8).align_y(Alignment::Center);
        let words = if total > MEMBER_PAGE_SIZES[0] as u64 {
            let size = form::dropdown(
                PAGE_SIZES.iter().map(|size| (*size).to_owned()).collect(),
                MEMBER_PAGE_SIZES
                    .iter()
                    .position(|size| *size == page.page_size),
                screen.open == Some(Drop::MembersPage),
                message(Settings::Drop(Drop::MembersPage)),
                |index| member(MemberInput::PageSize(MEMBER_PAGE_SIZES[index])),
            )
            .width(PAGE_SIZE)
            .view(self.cx.look);
            footer = footer
                .push(
                    text(backcord_iced_kit::i18n::tr("Showing"))
                        .size(14)
                        .color(theme.secondary),
                )
                .push(size);
            backcord_iced_kit::i18n::t(format!("members of {count}"))
        } else {
            backcord_iced_kit::i18n::t(format!(
                "Showing {count} {}",
                if total == 1 { "member" } else { "members" }
            ))
        };
        footer =
            footer.push(container(text(words).size(14).color(theme.secondary)).width(Length::Fill));
        if total > page.page_size as u64 || page.fetching() {
            let pages = self.member_pages(page);
            if !self.roomy() {
                // Seven pages' numbers and the words don't share a line.
                return column![footer, pages].spacing(8).into();
            }
            footer = footer.push(pages);
        }
        footer.into()
    }

    /// The footer's pages: Back, their numbers with the one shown lit, and
    /// Next. Discord hands the members out in order, so a page starting
    /// past those it sent waits its turn.
    fn member_pages(self, page: &MembersPage) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let pages = page.pages();
        let turn = |to: usize| {
            (!page.fetching() && to * page.page_size <= page.members.len())
                .then(|| member(MemberInput::Page(to)))
        };
        let arrow = |icon: Icon, label: &'static str, press: Option<Message>| {
            Element::<'a, Message>::from(
                look.icon_button(icon, backcord_iced_kit::i18n::tr(label), press.clone())
                    .size(BUTTON, 16)
                    .ink(if press.is_some() {
                        theme.text
                    } else {
                        theme.faint
                    }),
            )
        };
        let mut line = row![arrow(
            Icon::ChevronLeft,
            "Back",
            page.page.checked_sub(1).and_then(turn),
        )]
        .spacing(4)
        .align_y(Alignment::Center);
        for number in page_numbers(page.page, pages) {
            let Some(number) = number else {
                line = line.push(text("…").size(14).color(theme.muted));
                continue;
            };
            let shown = number == page.page;
            let press = (!shown).then(|| turn(number)).flatten();
            let ink = if shown {
                theme.accent_ink()
            } else if press.is_some() {
                theme.text
            } else {
                theme.faint
            };
            line = line.push(
                crate::widgets::press::press(
                    (number + 1).to_string(),
                    crate::widgets::press::Role::Option { chosen: shown },
                    theme.text,
                    press.clone(),
                )
                .round(BUTTON / 2.0, -1.0)
                .wrap(
                    button(
                        container(
                            text((number + 1).to_string())
                                .size(14)
                                .font(MEDIUM)
                                .color(ink),
                        )
                        .center_y(Length::Fill),
                    )
                    .padding([0, 9])
                    .height(BUTTON)
                    .on_press_maybe(press)
                    .style(controls::lit_style(
                        shown.then_some(theme.accent),
                        theme.wash(0.08),
                        BUTTON / 2.0,
                    )),
                ),
            );
        }
        let next = page.page + 1;
        line.push(arrow(
            Icon::ChevronRight,
            "Next",
            (next < pages).then(|| turn(next)).flatten(),
        ))
        .into()
    }

    /// Invites: Pause or Enable Invites and Create Invite Link, then the
    /// invites, each counting down to when it expires and revoked by the
    /// X its row shows under the pointer; dimmed while invites are paused.
    /// Only the rows in view and a little beyond are built.
    pub(super) fn invites_page(
        self,
        core: &'a ServerSettings,
        page: &'a InvitesPage,
        screen: &'a Screen,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let app = &self.cx.app;
        let now = clock::now_ms() / 1000;
        let paused = page.paused(now);
        let pause: Element<'a, Message> = if paused {
            action(
                theme,
                backcord_iced_kit::i18n::tr("Enable Invites"),
                Kind::Primary,
                Some(invite(InviteInput::Security)),
            )
            .into()
        } else {
            super::selection::critical(
                theme,
                backcord_iced_kit::i18n::tr("Pause Invites"),
                false,
                Some(invite(InviteInput::Security)),
            )
        };
        let mut buttons = row![
            container(
                elide(if page.invites.is_empty() {
                    backcord_iced_kit::i18n::tr("No active invite links")
                } else {
                    backcord_iced_kit::i18n::tr("Active invite links")
                })
                .size(14)
                .font(MEDIUM)
                .color(theme.muted)
            )
            .width(Length::Fill),
            pause,
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        if app.may(&core.server, Permission::CreateInvite) {
            buttons = buttons.push(action(
                theme,
                backcord_iced_kit::i18n::tr("Create Invite Link"),
                Kind::Primary,
                Some(invite(InviteInput::Create)),
            ));
        }
        // What's paused, counting down to when it ends.
        let settings = &page.settings;
        let pauses: Vec<Element<'a, Message>> = [
            (
                paused,
                backcord_iced_kit::i18n::tr("Invites paused"),
                settings
                    .invites_paused_until
                    .filter(|_| !settings.has("INVITES_DISABLED")),
            ),
            (
                page.dms_paused(now),
                backcord_iced_kit::i18n::tr("DMs paused"),
                settings.dms_paused_until,
            ),
        ]
        .into_iter()
        .filter(|(on, ..)| *on)
        .map(|(_, label, until)| pause_chip(theme, label, until))
        .collect();
        let mut parts = column![
            column![
                form::headline(theme, backcord_iced_kit::i18n::tr("Invites")),
                text(backcord_iced_kit::i18n::tr(
                    "Create an invite link anyone can use to join, or invite friends directly."
                ))
                .size(16)
                .font(MEDIUM)
                .color(theme.secondary),
            ]
            .spacing(8),
        ]
        .spacing(24)
        .height(Length::Fill);
        if !pauses.is_empty() {
            parts = parts.push(row(pauses).spacing(8).wrap());
        }
        // Discord leaves 40 px over the buttons, and 24 under them.
        parts = parts.push(container(buttons).padding(Padding::ZERO.top(16)));
        if page.invites.is_empty() {
            return parts.into();
        }
        let headings = invite_headings(self.cx.look);
        let roles = app.server_roles_kept(&core.server, &mut screen.people.roles.borrow_mut());
        let alpha = if paused { PAUSED } else { 1.0 };
        let (first, last) = invites_in_view(page, &screen.people, self.cx.look.window.height);
        let mut list = Rows::new(page.invites.len() as f32 * INVITE_ROW);
        for (index, listed) in page.invites.iter().enumerate().take(last).skip(first) {
            list.push(
                crate::app::key(&listed.code),
                index as f32 * INVITE_ROW,
                INVITE_ROW,
                self.invite_row(listed, &roles, alpha),
            );
        }
        let list = Wrap::new(list, self.near_end(&screen.people));
        parts
            .push(headings)
            .push(scroll_view(list).height(Length::Fill))
            .into()
    }

    fn invite_row(
        self,
        listed: &'a backcord_core::chat::ServerInvite,
        roles: &[ServerRole],
        alpha: f32,
    ) -> Element<'a, Message> {
        invite_row(
            self.cx,
            listed,
            roles,
            alpha,
            invite(InviteInput::Revoke(listed.code.clone())),
        )
    }
}

/// A pause that's on, with the time left until `until`, in Unix seconds;
/// one without an end says only that it's on.
fn pause_chip<'a>(theme: &Theme, label: &'static str, until: Option<u64>) -> Element<'a, Message> {
    let mut words = row![text(label).size(14).font(MEDIUM).color(theme.text)].spacing(6);
    if let Some(until) = until.filter(|until| *until != u64::MAX) {
        words = words.push(
            crate::widgets::part_text(Duration::from_secs(1), move || {
                time_left(until.saturating_sub(clock::now_ms() / 1000))
            })
            .size(14)
            .color(theme.muted),
        );
    }
    let wash = theme.wash(0.08);
    container(words)
        .padding([4, 10])
        .style(move |_| rounded(wash, 8))
        .into()
}

/// How wide Invites' countdowns' column is: its share, or on a page too
/// narrow for that what they take.
fn countdown_width(look: crate::look::Look<'_>) -> Length {
    if crate::sheet::page_width(look.window.width, false) < SMALL_PAGE {
        Length::Fixed(COUNTDOWN)
    } else {
        Length::FillPortion(INVITE_COLUMNS[3].1)
    }
}

/// Invites' column headings.
pub(crate) fn invite_headings<'a>(look: crate::look::Look<'_>) -> Element<'a, Message> {
    columns(
        INVITE_COLUMNS
            .iter()
            .enumerate()
            .map(|(place, (words, share))| {
                let words = backcord_iced_kit::i18n::tr(words);
                let width = if place == 3 {
                    countdown_width(look)
                } else {
                    Length::FillPortion(*share)
                };
                container(elide(words).size(16).font(MEDIUM).color(look.theme.text))
                    .width(width)
                    .into()
            })
            .collect(),
        8.0,
        Space::new().width(BUTTON).into(),
    )
}

/// An invite: who made it and to where, its code, uses and countdown in
/// the code's font, whether it lets people past applications, and its
/// roles, `alpha` of it showing, over a line; the pointer on it shows its
/// card and its X, which sends `revoke`. A server's Invites and a
/// channel's list them so.
pub(crate) fn invite_row<'a>(
    cx: Ctx<'a>,
    listed: &'a backcord_core::chat::ServerInvite,
    roles: &[ServerRole],
    alpha: f32,
    revoke: Message,
) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let ink = |colour: Color| faded(colour, alpha);
    // Discord's list names the inviter by their username.
    let (inviter, avatar) = listed.inviter.as_ref().map_or(("", ""), |inviter| {
        (
            inviter.username.as_deref().unwrap_or(&inviter.name),
            inviter.avatar.as_str(),
        )
    });
    let expires = listed.expires;
    let uses = if listed.max_uses > 0 {
        format!("{}/{}", listed.uses, listed.max_uses)
    } else {
        listed.uses.to_string()
    };
    let who = row![
        cx.avatar(
            Some(avatar).filter(|url| !url.is_empty()),
            inviter,
            INVITE_AVATAR,
            INVITE_AVATAR / 2.0,
            alpha,
        ),
        container(
            column![
                elide(inviter).size(16).font(MEDIUM).color(ink(theme.text)),
                elide(listed.channel.as_str())
                    .size(12)
                    .color(ink(theme.secondary)),
            ]
            .spacing(1)
        )
        .width(Length::Fill)
        .clip(true),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    let mut code = column![
        elide(listed.code.as_str())
            .size(14)
            .font(Font::MONOSPACE)
            .color(ink(theme.text))
    ]
    .spacing(2);
    if listed.bypass {
        code = code.push(
            tooltip(
                row![
                    elide(backcord_iced_kit::i18n::tr("Bypass Join Applications"))
                        .size(12)
                        .color(ink(theme.muted)),
                    cx.look
                        .glyph(Icon::CircleInfoFilled, 12, ink(theme.muted)),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
                controls::tip(
                    theme,
                    backcord_iced_kit::i18n::tr(
                        "New members joining through this link will join immediately without going through join applications.",
                    ),
                ),
                tooltip::Position::Top,
            )
            .gap(6),
        );
    }
    let cells = vec![
        container(who)
            .width(Length::FillPortion(INVITE_COLUMNS[0].1))
            .into(),
        container(code)
            .width(Length::FillPortion(INVITE_COLUMNS[1].1))
            .into(),
        cell(uses, Font::MONOSPACE, ink(theme.text), INVITE_COLUMNS[2].1),
        // It counts down by itself, each second: no message, no view.
        container(
            crate::widgets::part_text(std::time::Duration::from_secs(1), move || {
                countdown(expires, clock::now_ms() / 1000)
            })
            .filling(0.0)
            .size(14)
            .font(Font::MONOSPACE)
            .color(ink(theme.text)),
        )
        .width(countdown_width(cx.look))
        .clip(true)
        .into(),
        container(invite_roles(
            theme,
            &held_roles(&listed.roles, roles),
            alpha,
        ))
        .width(Length::FillPortion(INVITE_COLUMNS[4].1))
        .into(),
    ];
    let base = column![
        container(columns(cells, 8.0, Space::new().width(BUTTON).into()))
            .center_y(INVITE_ROW - 1.0)
            .width(Length::Fill),
        form::rule(theme),
    ];
    let remove: Element<'a, Message> = cx
        .look
        .face_button(
            cx.look.glyph(Icon::X, 16, theme.danger_text),
            BUTTON,
            backcord_iced_kit::i18n::tr("Remove"),
            revoke,
        )
        .fill(theme.raised)
        .radius(BUTTON / 2.0)
        .into();
    let (wash, line) = (theme.wash(0.04), theme.line);
    let over = container(remove)
        .padding([0, 8])
        .align_right(Length::Fill)
        .center_y(INVITE_ROW)
        .style(move |_| container::Style {
            border: edge(line, 5.0),
            ..rounded(wash, 5)
        });
    Hover::new(base, over).into()
}

/// The roles an invite gives: the highest, and "+2" for the rest, which
/// its tooltip lists.
fn invite_roles<'a>(theme: &Theme, held: &[&ServerRole], alpha: f32) -> Element<'a, Message> {
    let Some(first) = held.first() else {
        return Space::new().into();
    };
    let more = held.len() - 1;
    if more == 0 {
        return role_chip(theme, first, alpha, 0.0);
    }
    tooltip(
        row![
            role_chip(theme, first, alpha, CHIP + 4.0),
            more_chip(theme, more, alpha),
        ]
        .spacing(4)
        .width(Length::Shrink)
        .align_y(Alignment::Center),
        role_list(theme, held),
        tooltip::Position::Top,
    )
    .gap(6)
    .into()
}

impl<'a> View<'a> {
    /// Security Actions: how long to pause for, whether invites, DMs or
    /// both, and Save once something changed.
    pub(super) fn security_dialog(
        self,
        page: &'a InvitesPage,
        screen: &'a Screen,
    ) -> Option<Element<'a, Message>> {
        let draft = page.security.as_ref()?;
        let theme = self.cx.look.theme;
        let ready = !draft.saving;
        // Pause Invites Forever adds a pause with no end (hours 0).
        let mut lengths: Vec<u8> = PAUSE_HOURS.to_vec();
        let mut names: Vec<String> = PAUSES
            .iter()
            .map(|name| backcord_iced_kit::i18n::tr(name).to_owned())
            .collect();
        if backcord_core::extras::pause_forever() {
            lengths.push(0);
            names.push(backcord_iced_kit::i18n::tr("Forever").to_owned());
        }
        let chosen = lengths
            .iter()
            .position(|hours| *hours == draft.hours)
            .unwrap_or(1);
        let hours = form::dropdown(
            names,
            Some(chosen),
            screen.open == Some(Drop::PauseHours),
            message(Settings::Drop(Drop::PauseHours)),
            move |index| invite(InviteInput::Hours(lengths.get(index).copied().unwrap_or(1))),
        )
        .enabled(ready)
        .view(self.cx.look);
        let mut body = column![
            text(backcord_iced_kit::i18n::tr("Security Actions"))
                .size(20)
                .font(SEMIBOLD)
                .color(theme.text),
            hours,
            form::switch(
                backcord_iced_kit::i18n::tr("Pause Invites"),
                draft.invites,
                ready.then(|| invite(InviteInput::PauseInvites)),
            )
            .description(
                backcord_iced_kit::i18n::tr("Temporarily stop new members from joining this server via invite or vanity links.")
            )
            .view(self.cx.look),
            form::switch(
                backcord_iced_kit::i18n::tr("Pause DMs"),
                draft.dms,
                ready.then(|| invite(InviteInput::PauseDms)),
            )
            .description(
                backcord_iced_kit::i18n::tr("Temporarily stop new direct messages from being sent between members in your server. Friends can still DM each other, moderators can still DM members, and your Apps can still DM members.")
            )
            .view(self.cx.look),
        ]
        .spacing(14)
        .padding(16);
        if draft.kept() != (None, None) {
            body = body.push(form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "What's paused now keeps its end. Choose a time to start it again.",
                ),
            ));
        }
        if let Some(error) = &draft.error {
            body = body.push(form::error(theme, backcord_iced_kit::i18n::t(error)));
        }
        body = body.push(
            row![
                Space::new().width(Length::Fill),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Cancel"),
                    Kind::Ghost,
                    ready.then(|| invite(InviteInput::CloseSecurity)),
                ),
                action(
                    theme,
                    if draft.saving {
                        backcord_iced_kit::i18n::tr("Saving...")
                    } else {
                        backcord_iced_kit::i18n::tr("Save")
                    },
                    Kind::Primary,
                    (ready && draft.changed()).then(|| invite(InviteInput::SaveSecurity)),
                ),
            ]
            .spacing(form::TIGHT),
        );
        Some(dialog::panel(
            theme,
            body.into(),
            SECURITY,
            None,
            invite(InviteInput::CloseSecurity),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::page_numbers;

    #[test]
    fn the_footer_names_seven_pages_at_most() {
        let names = |page, pages| -> String {
            page_numbers(page, pages)
                .into_iter()
                .map(|number| number.map_or("…".to_owned(), |number| (number + 1).to_string()))
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(names(0, 1), "1");
        assert_eq!(names(6, 7), "1 2 3 4 5 6 7");
        assert_eq!(names(0, 20), "1 2 3 4 5 … 20");
        assert_eq!(names(3, 20), "1 2 3 4 5 … 20");
        assert_eq!(names(4, 20), "1 … 4 5 6 … 20");
        assert_eq!(names(15, 20), "1 … 15 16 17 … 20");
        assert_eq!(names(16, 20), "1 … 16 17 18 19 20");
        assert_eq!(names(19, 20), "1 … 16 17 18 19 20");
    }
}
