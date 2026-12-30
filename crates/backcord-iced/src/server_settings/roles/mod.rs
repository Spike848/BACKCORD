//! Roles: the roles in their order, which dragging a row by its handle (or
//! its More menu's Move Up and Move Down) changes, and the editor of one,
//! with its Display, Permissions, Links and Manage Members tabs; Delete Role's and
//! Remove member's question, and Add members, over the settings. What may
//! change is the core's (`RoleRules`): a role at or above this account's
//! highest is locked, with Discord's words why, as is a permission it
//! doesn't hold or would lose.

use std::cell::{Cell, RefCell};

use iced::{
    Alignment, Color, Element, Length, Padding, Task,
    widget::{Space, button, column, container, row, text},
};

use backcord_core::application::{
    Action, DEFAULT_ROLE_COLOR, KeptReport, RoleConfirm, RoleInput, RoleLock, RoleTab, RolesPage,
    ServerSettings, SettingsPage,
};
use backcord_core::chat::RoleCheckAsk;
use backcord_iced_kit::i18n::tr;

use super::{Event as SettingsEvent, Screen, message};
use crate::server_settings::View;
use crate::{
    app::Message,
    controls::{self, Kind, action},
    ctx::{Cx, Request},
    fonts::BOLD,
    form,
    look::Look,
    pictures::Icon,
    style::{hex, rounded},
    sync::Scroll,
    widgets::{Hsv, hsv_rgb},
};

pub(super) mod check;
mod compare;
mod editor;
mod list;
mod many;
mod members;
mod report;
use editor::hex_colour;
pub use members::focus_candidates;

/// The fields' ids.
const SEARCH: &str = "roles-search";
const NAME: &str = "role-name";
const HEX: &str = "role-hex";
const PERMISSION_SEARCH: &str = "role-permission-search";
const MEMBER_SEARCH: &str = "role-member-search";
const CANDIDATES: &str = "role-candidates";
/// A row of the list, its handle's strip and mark, and the members' column
/// with the two buttons after it.
const ROW: f32 = 61.0;
const HANDLE: f32 = 20.0;
const MARK: f32 = 24.0;
const HANDLE_DOT: f32 = 3.0;
const MEMBERS: f32 = 80.0;
const BUTTON: f32 = 32.0;
const GLYPH: u32 = 20;
/// The More menu's width.
const MORE: f32 = 220.0;
/// @everyone's card.
const CARD: f32 = 68.0;
const CARD_ICON: f32 = 32.0;
/// A search field's height, and the room its magnifier and its clear
/// button take in it.
const SEARCH_FIELD: f32 = 40.0;
const SEARCH_ICON: f32 = 40.0;
/// The roles beside the editor: their column, a row of it with its dot, and
/// what's between it and the editor.
const SIDE: f32 = 192.0;
/// The page's least width with them there: less leaves the open role too
/// little to read. A window 1000 wide still has both.
const EDITOR_ROOM: f32 = 560.0;
const SIDE_ROW: f32 = 34.0;
const SIDE_DOT: f32 = 12.0;
const SIDE_GAP: f32 = 16.0;
/// The editor's tabs and their underline.
const TAB: f32 = 36.0;
const UNDERLINE: f32 = 2.0;
/// The colours: Discord's default, the swatches, the custom one, its field.
const DEFAULT_SWATCH: (f32, f32) = (66.0, 50.0);
const SWATCH: f32 = 20.0;
const CUSTOM: f32 = 50.0;
const SWATCH_GAP: f32 = 10.0;
const SMALL_FIELD: f32 = 110.0;
/// A Role Style tile, its message and its name's strip.
const STYLE_TILE: f32 = 142.0;
const STYLE_SAMPLE: f32 = 56.0;
/// The role icon's box and what's in it.
const ICON_BOX: f32 = 80.0;
const ICON_SHOWN: f32 = 64.0;
/// A member on Manage Members and in Add members.
const MEMBER: f32 = 40.0;
const AVATAR: f32 = 24.0;
/// The dialogs, and the room Add members leaves above and below it.
const DIALOG: f32 = 440.0;
const ADD_HEIGHT: f32 = 520.0;
const ADD_ROOM: f32 = 80.0;

/// Roles' own state on the screen.
#[derive(Default)]
pub struct Local {
    /// The role whose More menu is open, and where.
    more: Option<(String, Spot)>,
    /// The custom colour being typed, for the role it's typed for; it
    /// goes once applied.
    hex: Option<(String, String)>,
    /// A gradient's colours edit its second colour, not its first.
    secondary: bool,
    /// The custom colour's pad, while it's open: its point and the role
    /// it's for.
    pad: Option<(String, Hsv)>,
    /// The part of the list, and of the roles beside the editor, their rows
    /// were last built for. One that isn't shown starts at its top again.
    list: Cell<Option<Scroll>>,
    side: Cell<Option<Scroll>>,
    /// The role being dragged in the list, by its id.
    lifted: Option<String>,
    /// What the open list of powerful or unused roles came to.
    report: RefCell<KeptReport>,
}

/// Where a role's More menu opens: under its row's button, under its row
/// beside the editor, or under the editor's own button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Row,
    Side,
    Editor,
}

impl Local {
    /// Roles left for another page: its lists start at their top again.
    pub fn leave(&mut self) {
        self.list.set(None);
        self.side.set(None);
        self.lifted = None;
    }

    /// Closes the More menu of the role whose id was copied, once it has
    /// said so.
    pub fn copied(&mut self, id: &str) {
        self.more.take_if(|(role, _)| role.as_str() == id);
    }

    /// Closes the More menu or the colour's pad, if either was open.
    pub fn close_menu(&mut self) -> bool {
        let pad = self.pad.take().is_some();
        self.more.take().is_some() || pad
    }

    /// Whether the role's More menu is open at `spot`.
    fn more_at(&self, role: &str, spot: Spot) -> bool {
        self.more
            .as_ref()
            .is_some_and(|(open, at)| open == role && *at == spot)
    }

    /// The roles whose rows at `spot` are built wherever they are: the one
    /// whose More menu is open there, and in the list the one dragged.
    fn wanted(&self, spot: Spot) -> impl Iterator<Item = &str> {
        let more = self.more.as_ref().filter(|(_, at)| *at == spot);
        let lifted = self.lifted.as_ref().filter(|_| spot == Spot::Row);
        more.map(|(role, _)| role.as_str())
            .into_iter()
            .chain(lifted.map(String::as_str))
    }

    /// The custom colour typed goes, once the colour changed otherwise
    /// (a swatch, a style, another role, Undo), so the field shows it.
    pub fn forget_hex(&mut self) {
        self.hex = None;
    }
}

/// What's done on Roles that's the screen's own.
#[derive(Clone, Debug)]
pub enum Event {
    More(Option<(String, Spot)>),
    Hex(String),
    ApplyHex,
    /// A gradient's Primary Color (false) or Secondary Color (true) is the
    /// one the colours pick.
    EditSecondary(bool),
    /// Opens the custom colour's pad on a colour, or closes it.
    Pad(Option<u32>),
    /// The pad's point was dragged.
    Hsv(Hsv),
    /// Choose Emoji: the root opens the picker.
    PickEmoji,
    /// Channel Health of the server, by its server id: the root opens it.
    Health(String),
    /// A role's members, from its count in the list.
    Members(String),
    /// Copy Role ID.
    CopyId(String),
    /// A member's profile, and their menu.
    Profile(String),
    Person(String),
    /// Takes the open role from a member, asking first unless Shift is
    /// held.
    RemoveMember(String),
    /// A role dragged, or moved from its menu, to another place.
    Moved(String, usize),
    /// A role is being dragged, or was let go.
    Lifted(Option<String>),
    /// The list, or the roles beside the editor, were scrolled near the end
    /// of their rows built.
    ListSeen(Scroll),
    SideSeen(Scroll),
}

/// The emoji picked for the open role's icon, by the picker's key.
pub fn icon_emoji(key: String) -> Message {
    input(RoleInput::Emoji(key))
}

fn local(event: Event) -> Message {
    message(SettingsEvent::RoleLocal(event))
}

fn input(input: RoleInput) -> Message {
    message(SettingsEvent::Role(input))
}

/// The pictures Roles shows: role icons, the members' avatars.
pub fn pictures(page: &RolesPage) -> Vec<String> {
    let mut urls: Vec<String> = page
        .listed()
        .iter()
        .filter_map(|role| role.icon.clone())
        .collect();
    urls.extend(page.open_role().and_then(|role| role.icon.clone()));
    urls.extend(
        page.shown_members()
            .iter()
            .map(|member| member.avatar.clone()),
    );
    if let Some(adding) = &page.adding {
        urls.extend(adding.found.iter().map(|member| member.avatar.clone()));
        urls.extend(adding.chosen.iter().map(|member| member.avatar.clone()));
    }
    urls.retain(|url| !url.is_empty());
    urls
}

/// A role's colours as a fill, left to right: one colour, or its gradient
/// through its second and a holographic one's third.
pub(crate) fn role_fill(colour: u32, second: Option<u32>, third: Option<u32>) -> iced::Background {
    let Some(second) = second else {
        return role_colour(colour).into();
    };
    let stops: Vec<u32> = [colour, second].into_iter().chain(third).collect();
    let last = (stops.len() - 1) as f32;
    let fill = stops.iter().enumerate().fold(
        iced::gradient::Linear::new(iced::Degrees(90.0)),
        |fill, (at, stop)| fill.add_stop(at as f32 / last, hex(*stop)),
    );
    iced::Background::Gradient(fill.into())
}

/// A role's colour as Roles shows it: Discord's grey for none.
pub(crate) fn role_colour(colour: u32) -> Color {
    hex(shown_colour(colour))
}

fn shown_colour(colour: u32) -> u32 {
    if colour == 0 {
        DEFAULT_ROLE_COLOR
    } else {
        colour
    }
}

/// A role's lock in Discord's words.
pub(crate) fn lock_text(lock: Option<RoleLock>) -> &'static str {
    match lock {
        Some(RoleLock::Highest) => backcord_iced_kit::i18n::tr(
            "Role is locked because it is your highest ranked role. Please ask a higher rank or Server Owner for help.",
        ),
        Some(RoleLock::Higher) => backcord_iced_kit::i18n::tr(
            "Role is locked because it is a higher rank than your highest role.",
        ),
        None => "",
    }
}

/// A search field of Roles': see [`search_field`].
fn search<'a>(
    look: Look<'a>,
    id: &'static str,
    placeholder: &'a str,
    value: &'a str,
    on: fn(String) -> RoleInput,
) -> Element<'a, Message> {
    search_field(look, id, placeholder, value, move |text| input(on(text)))
}

/// A search field, 14 px text and 40 px tall, with a magnifier at its start
/// and, once something's typed, a button at its end that clears it.
pub(super) fn search_field<'a>(
    look: Look<'a>,
    id: &'static str,
    placeholder: &'a str,
    value: &'a str,
    on: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
    let theme = look.theme;
    let clear: Option<Element<'a, Message>> = (!value.is_empty()).then(|| {
        look.icon_button(Icon::X, tr("Clear"), Some(on(String::new())))
            .size(24.0, 16)
            .into()
    });
    let field = controls::field(theme, id, placeholder, value, false, true)
        .size(14)
        .padding(Padding {
            top: 10.9,
            bottom: 10.9,
            left: SEARCH_ICON,
            right: SEARCH_ICON,
        })
        .on_input(on);
    let marks = row![look.glyph(Icon::Search, 16, theme.muted)]
        .push(Space::new().width(Length::Fill))
        .push(clear)
        .height(SEARCH_FIELD)
        .padding(Padding {
            left: 12.0,
            right: 8.0,
            ..Padding::ZERO
        })
        .align_y(Alignment::Center);
    iced::widget::stack![field, marks].into()
}

/// A page's or a list's empty state: `main` large on a disc between two
/// small ones, a title, a line, and what it offers.
pub(super) fn empty<'a>(
    look: Look<'a>,
    main: Icon,
    [left, right]: [Icon; 2],
    title: &'a str,
    words: &'a str,
    offer: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let theme = look.theme;
    let disc = |icon: Icon, side: f32, glyph: u32, ink: Color, ground: Color| {
        container(look.glyph(icon, glyph, ink))
            .center(side)
            .style(move |_| rounded(ground, side / 2.0))
    };
    let small = |icon| disc(icon, 36.0, 18, theme.secondary, theme.raised);
    let drawing = row![
        container(small(left)).align_bottom(96),
        disc(main, 96.0, 48, theme.accent, theme.accent_soft),
        container(small(right)).align_top(96),
    ]
    .spacing(form::TIGHT);
    let mut parts = column![drawing].spacing(form::TIGHT);
    if !title.is_empty() {
        parts = parts.push(
            text(title)
                .size(16)
                .font(crate::fonts::SEMIBOLD)
                .color(theme.text)
                .align_x(Alignment::Center),
        );
    }
    if !words.is_empty() {
        parts = parts.push(
            text(words)
                .size(14)
                .color(theme.secondary)
                .align_x(Alignment::Center),
        );
    }
    container(
        parts
            .push(offer)
            .align_x(Alignment::Center)
            .max_width(440.0),
    )
    .padding([24, 0])
    .center_x(Length::Fill)
    .into()
}

/// A button that's only its words, in `ink` until the pointer's on it;
/// greyed without a message.
pub(super) fn link<'a>(
    theme: &crate::theme::Theme,
    label: &'a str,
    ink: Color,
    press: Option<Message>,
) -> Element<'a, Message> {
    let (rest, lit) = if press.is_some() {
        (ink, theme.text)
    } else {
        (theme.faint, theme.faint)
    };
    crate::widgets::press::key_button(
        label,
        theme.text,
        4.0,
        press.clone(),
        button(text(label).size(14).font(crate::fonts::MEDIUM))
            .padding(0)
            .on_press_maybe(press)
            .style(controls::ink_style(rest, lit)),
    )
}

/// A box that says something about the page: an icon and its words, in the
/// ink and with the edge of what it warns of.
pub(super) fn banner<'a>(
    look: Look<'a>,
    icon: Icon,
    ink: Color,
    words: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    container(
        row![look.glyph(icon, 20, ink), words.into()]
            .spacing(form::TIGHT)
            .align_y(Alignment::Center),
    )
    .padding([10, 12])
    .width(Length::Fill)
    .style(move |_| container::Style {
        background: Some(Color { a: 0.1, ..ink }.into()),
        border: crate::style::edge(Color { a: 0.4, ..ink }, 8.0),
        ..Default::default()
    })
    .into()
}

/// The open Roles, if it's showing.
fn roles(state: &backcord_core::application::AppState) -> Option<&RolesPage> {
    match state.server_settings.as_ref()?.page.as_ref()? {
        SettingsPage::Roles(page) => Some(&**page),
        _ => None,
    }
}

impl super::Screen {
    /// What's done on Roles that's the screen's own.
    pub(super) fn roles_local(&mut self, event: Event, cx: &mut Cx<'_>) -> Task<Message> {
        let state = cx.state();
        let open = roles(state).and_then(|page| page.open.as_ref().map(|draft| draft.id.clone()));
        let gradient = roles(state)
            .and_then(|page| page.open.as_ref())
            .is_some_and(|draft| draft.style() == backcord_core::application::RoleStyle::Gradient);
        let local = &mut self.roles;
        let action = match event {
            Event::More(role) => {
                local.more = if local.more == role { None } else { role };
                return Task::none();
            }
            Event::Hex(text) => {
                // A whole code shows at once, as it's typed: left for Enter,
                // Save Changes would leave it out.
                let colour = hex_colour(&text);
                if let (Some(role), Some(colour)) = (&open, colour) {
                    // The pad follows it while it's open.
                    if local.pad.is_some() {
                        local.pad =
                            Some((role.clone(), crate::widgets::rgb_hsv(shown_colour(colour))));
                    }
                    cx.dispatch(Action::Roles(if local.secondary && gradient {
                        RoleInput::SecondaryColor(colour)
                    } else {
                        RoleInput::Color(colour)
                    }));
                }
                local.hex = open.map(|role| (role, text));
                return Task::none();
            }
            Event::ApplyHex => {
                // Typed for the role still open: one typed for another
                // isn't this one's colour.
                let Some(colour) = local
                    .hex
                    .take()
                    .filter(|(role, _)| open.as_ref() == Some(role))
                    .and_then(|(_, text)| hex_colour(&text))
                else {
                    return Task::none();
                };
                if local.secondary && gradient {
                    RoleInput::SecondaryColor(colour)
                } else {
                    RoleInput::Color(colour)
                }
            }
            Event::EditSecondary(secondary) => {
                local.secondary = secondary;
                local.hex = None;
                return Task::none();
            }
            Event::Pad(colour) => {
                local.pad =
                    open.zip(colour.map(|colour| crate::widgets::rgb_hsv(shown_colour(colour))));
                return Task::none();
            }
            Event::Hsv(point) => {
                let Some(role) = open else {
                    return Task::none();
                };
                // 0 is no colour at all to Discord.
                let colour = hsv_rgb(point).max(1);
                let action = if local.secondary && gradient {
                    RoleInput::SecondaryColor(colour)
                } else {
                    RoleInput::Color(colour)
                };
                local.hex = None;
                // The pad stays open while it's dragged.
                local.pad = Some((role, point));
                cx.dispatch(Action::Roles(action));
                return Task::none();
            }
            // The root's (`App::server_settings_event`).
            Event::PickEmoji | Event::Health(_) => return Task::none(),
            Event::Members(role) => {
                let task = self.update(SettingsEvent::Role(RoleInput::Open(Some(role))), cx);
                return Task::batch([
                    task,
                    self.update(SettingsEvent::Role(RoleInput::Tab(RoleTab::Members)), cx),
                ]);
            }
            // The menu says so for a moment, then closes (`Local::copied`).
            Event::CopyId(role) => return self.update(SettingsEvent::CopyEmbed(role), cx),
            Event::Profile(user) => {
                cx.dispatch(Action::ShowProfile { user, large: true });
                return Task::none();
            }
            Event::Person(user) => {
                cx.request(Request::PersonMenu {
                    user,
                    location: crate::person_menu::CONTEXT_MENU,
                });
                return Task::none();
            }
            Event::RemoveMember(member) => {
                let at_once = cx.modifiers.shift();
                let task = self.update(SettingsEvent::Role(RoleInput::RemoveMember(member)), cx);
                if !at_once {
                    return task;
                }
                RoleInput::Confirm
            }
            Event::Lifted(role) => {
                local.lifted = role;
                return Task::none();
            }
            Event::ListSeen(part) => {
                local.list.set(Some(part));
                return Task::none();
            }
            Event::SideSeen(part) => {
                local.side.set(Some(part));
                return Task::none();
            }
            Event::Moved(role, to) => {
                local.more = None;
                RoleInput::Move { role, to }
            }
        };
        self.update(SettingsEvent::Role(action), cx)
    }
}

impl<'a> View<'a> {
    /// Roles: the list, or the roles beside the editor of the open one,
    /// which fill the frame's height, each scrolling its own.
    pub(super) fn roles_page(
        self,
        core: &'a ServerSettings,
        page: &'a RolesPage,
        screen: &'a Screen,
    ) -> (Element<'a, Message>, bool) {
        let rules = self.cx.app.role_rules(&core.server);
        // Whichever isn't built now is built anew, from its top.
        if page.open.is_some() {
            screen.roles.list.set(None);
        } else {
            screen.roles.side.set(None);
        }
        match (&page.open, page.open_role()) {
            // No room for the roles beside the open one: it alone, under
            // the way back to them.
            (Some(_), Some(role))
                if crate::sheet::page_width(self.cx.look.window.width, false) < EDITOR_ROOM =>
            {
                (
                    column![
                        self.role_back(),
                        self.role_editor(core, page, role, &rules, screen)
                    ]
                    .spacing(form::GAP)
                    .height(Length::Fill)
                    .into(),
                    true,
                )
            }
            (Some(_), Some(role)) => (
                row![
                    self.role_side(page, role, &rules, !core.saving, screen),
                    controls::bar(self.cx.look.theme.line, 1, Length::Fill),
                    self.role_editor(core, page, role, &rules, screen),
                ]
                .spacing(SIDE_GAP)
                .height(Length::Fill)
                .into(),
                true,
            ),
            _ => (self.roles_list(core, page, &rules, screen), false),
        }
    }
}

impl<'a> View<'a> {
    /// Delete Role's or Remove member's question, and Add members, over
    /// the settings.
    pub(super) fn roles_dialogs(
        self,
        core: &'a ServerSettings,
        page: &'a RolesPage,
        screen: &'a Screen,
    ) -> Vec<Element<'a, Message>> {
        let mut dialogs = Vec::new();
        if let Some(report) = page.report {
            let found = self
                .cx
                .app
                .role_report_kept(report, &mut screen.roles.report.borrow_mut());
            dialogs.push(self.role_report(core, report, &found));
        }
        if let Some(many) = page.many.as_ref().filter(|many| !many.hidden) {
            dialogs.push(self.many_members(page, many));
        }
        if let Some(confirm) = &page.confirm {
            dialogs.push(self.role_confirm(page, confirm));
        }
        if page.adding.is_some() {
            dialogs.push(self.add_members(page));
        }
        dialogs
    }

    /// What Roles asks before deleting a role or taking it from someone.
    fn role_confirm(self, page: &'a RolesPage, confirm: &'a RoleConfirm) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let (title, question, answer) = match confirm {
            RoleConfirm::Delete(id) => {
                let name = page.role(id).map_or("", |role| role.name.as_str());
                (
                    backcord_iced_kit::i18n::tr("Delete Role"),
                    backcord_iced_kit::i18n::t(format!(
                        "Are you sure you want to delete the {name} role? This action cannot be undone."
                    )),
                    backcord_iced_kit::i18n::tr("Delete"),
                )
            }
            RoleConfirm::RemoveMember(member) => {
                let role = page.open_role().map_or("", |role| role.name.as_str());
                (
                    backcord_iced_kit::i18n::tr("Remove member"),
                    backcord_iced_kit::i18n::t(format!("Remove {} from role {role}?", member.name)),
                    backcord_iced_kit::i18n::tr("Remove"),
                )
            }
        };
        let ask = match confirm {
            RoleConfirm::Delete(id) => RoleCheckAsk::Delete(id.clone()),
            RoleConfirm::RemoveMember(member) => RoleCheckAsk::Members {
                members: vec![member.id.clone()],
                add: vec![],
                remove: page.open.iter().map(|draft| draft.id.clone()).collect(),
            },
        };
        let hint = matches!(confirm, RoleConfirm::RemoveMember(_)).then(|| {
            form::note(
                theme,
                tr("Hold shift when removing members to skip this modal."),
            )
        });
        let body = column![
            text(title).size(20).font(BOLD).color(theme.text),
            text(question)
                .size(16)
                .color(theme.secondary)
                .wrapping(text::Wrapping::WordOrGlyph),
        ]
        .push(hint)
        .push(
            row![
                action(
                    theme,
                    tr("Who loses what"),
                    Kind::Plain,
                    Some(check::open(ask))
                ),
                Space::new().width(Length::Fill),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Cancel"),
                    Kind::Ghost,
                    Some(input(RoleInput::Cancel))
                ),
                action(theme, answer, Kind::Danger, Some(input(RoleInput::Confirm))),
            ]
            .spacing(8),
        )
        .spacing(12)
        .padding(16);
        crate::dialog::panel(theme, body.into(), DIALOG, None, input(RoleInput::Cancel))
    }
}
