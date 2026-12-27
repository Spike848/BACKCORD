//! The Terminal theme's layout, after endcord's: a terminal client's look
//! drawn in the window. Messages read `[12:34] <name> text`, those after
//! from the same author ` ├  text`, a reply's quote ` ╭──→ <name>: text`
//! and reactions ` ╰── ` (endcord's 🡲 and ⤙ as arrows the window's faces
//! have), with no avatars; the channel list is a tree
//! drawn in box lines (`├`, `╰`, `│`); the channel's title sits in a light
//! bar over the chat and the account's status in another under it, and
//! the composer leads with `[channel] > `. Every other theme keeps
//! BACKCORD's own layout.

use std::{cell::Cell, collections::HashMap};

use backcord_core::application::{AppState, Navigation};
use iced::{
    Color, Element, Length, Padding,
    widget::{container, row, stack, text},
};

use crate::{app::Message, sidebar::SideRow, theme::Theme, widgets::press::key_button};

/// The built-in theme that brings this layout, by id.
pub const ID: &str = "terminal";

/// endcord's colours this layout draws in beyond the theme's: a name's
/// brackets (xterm 25), the time and the tree's lines (242 and 245).
pub const BRACKET: Color = rgb(0x00, 0x5f, 0xaf);
pub const STAMP: Color = rgb(0x6c, 0x6c, 0x6c);
pub const LINES: Color = rgb(0x8a, 0x8a, 0x8a);

const fn rgb(red: u8, green: u8, blue: u8) -> Color {
    Color::from_rgb8(red, green, blue)
}

/// Whether `theme`, the window's, draws this layout: under a server's own
/// theme the chosen one says ([`keep`]).
pub fn on(theme: &Theme) -> bool {
    KEPT.with(Cell::get).unwrap_or(theme.id == ID)
}

// Whether the theme shown draws this layout, for what's measured without
// the theme at hand (the rail's width, the list's rows). The window's own
// thread's: each window (and test) keeps its own.
thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static KEPT: Cell<Option<bool>> = const { Cell::new(None) };
}

/// Holds the layout as the theme chosen has it while a server's own theme
/// shows (`App::take_look`); none lets the theme shown say.
pub fn keep(layout: Option<bool>) {
    KEPT.with(|kept| kept.set(layout));
}

pub fn active() -> bool {
    ACTIVE.with(Cell::get)
}

/// Says whether the theme shown draws this layout (`App::take_look`).
pub fn set_active(on: bool) {
    ACTIVE.with(|active| active.set(on));
}

/// The boxes' lines, light as endcord's.
pub const EDGE: Color = rgb(0xbc, 0xbc, 0xbc);

/// A box in endcord's way: a thin line round `body` with rounded corners,
/// `title` set into its top line at the left on `ground`. `fill`: as
/// tall as it's given, else as its body.
/// How much wider the box round the panel beside the chat is than the
/// panel: its edges and padding either side.
pub const SIDE_FRAME: f32 = 14.0;

/// How far a box's body starts below the box's top: its own padding, the
/// room for the title over the edge, and the body's padding under it.
pub const FRAME_TOP: f32 = 2.0 + 8.0 + 10.0;

pub fn frame<'a>(
    title: Element<'a, Message>,
    body: Element<'a, Message>,
    ground: Color,
    fill: bool,
) -> Element<'a, Message> {
    let height = if fill { Length::Fill } else { Length::Shrink };
    let lined = container(body)
        .width(Length::Fill)
        .height(height)
        .padding(Padding {
            top: 10.0,
            right: 4.0,
            bottom: 4.0,
            left: 4.0,
        })
        .style(|_| container::Style {
            border: iced::Border {
                color: EDGE,
                width: 1.0,
                radius: 6.0.into(),
            },
            ..container::Style::default()
        });
    let title = container(
        container(title)
            .padding([0, 2])
            .style(move |_| container::Style {
                background: Some(ground.into()),
                ..container::Style::default()
            }),
    )
    .padding(Padding::ZERO.left(10.0));
    container(stack![
        container(lined)
            .padding(Padding::ZERO.top(8.0))
            .width(Length::Fill)
            .height(height),
        title
    ])
    .padding(Padding::from([2, 3]))
    .width(Length::Fill)
    .height(height)
    .into()
}

/// A box's title in the light text.
pub fn title<'a>(words_: impl text::IntoFragment<'a>, ink: Color) -> Element<'a, Message> {
    words(words_, 14.0, ink).into()
}

/// One top row of the tree: the DMs (no id), or a server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Top {
    /// The server's id; empty for Direct Messages.
    pub id: String,
    pub name: String,
    pub mentions: u64,
    pub unread: bool,
    pub muted: bool,
    /// What the list shows now, its rows under it.
    pub open: bool,
}

impl Top {
    /// What a click or a key on it says: its server, or Direct Messages.
    pub fn opens(&self) -> Message {
        Message::Rail(if self.id.is_empty() {
            crate::rail::Event::Home
        } else {
            crate::rail::Event::Server(self.id.clone())
        })
    }
}

/// The list as endcord's tree: the place open (Direct Messages or a
/// server) as its top row, with its own rows under it, and each of those
/// rows' lead (`├──`, `│  ╰──`, …) by its key.
pub fn tree(state: &AppState, rows: Vec<SideRow>) -> (Vec<SideRow>, HashMap<String, String>) {
    let open_server = match &state.navigation {
        Navigation::Server(id) => Some(id.as_str()),
        Navigation::DirectMessages | Navigation::Favorites => None,
    };
    // Only the place open is a top row (the rail lists the servers), so
    // only its counts are made.
    let top = match open_server {
        None => {
            let dm_unread = state
                .rooms
                .iter()
                .filter(|room| room.direct && room.unread > 0)
                .count() as u64;
            Some(Top {
                id: String::new(),
                name: backcord_iced_kit::i18n::tr("Direct Messages").to_owned(),
                mentions: dm_unread,
                unread: dm_unread > 0,
                muted: false,
                open: true,
            })
        }
        Some(open) => state
            .servers
            .iter()
            .find(|server| server.id == open)
            .map(|server| {
                let channels: std::collections::HashSet<&str> =
                    server.channels.iter().map(String::as_str).collect();
                let (mut mentions, mut unread) = (0, false);
                for room in state
                    .rooms
                    .iter()
                    .filter(|room| channels.contains(room.id.as_str()))
                {
                    mentions += room.mentions;
                    unread |= room.unread > 0;
                }
                Top {
                    id: server.id.clone(),
                    name: server.name.clone(),
                    mentions,
                    unread: unread && !server.muted,
                    muted: server.muted,
                    open: true,
                }
            }),
    };
    // What's under the open one: its channels and categories, without
    // the rows a tree has no place for.
    let under: Vec<SideRow> = rows
        .into_iter()
        .filter(|row| {
            !matches!(
                row,
                SideRow::Banner
                    | SideRow::Goal(_)
                    | SideRow::LeadLine
                    | SideRow::LeadSpace
                    | SideRow::LeadEnd
                    | SideRow::Members { .. }
                    | SideRow::DmHeading
                    | SideRow::Pinned
                    | SideRow::PinnedEnd
                    | SideRow::Suggested
                    | SideRow::SuggestedEnd
            )
        })
        .collect();
    let leads = leads(&under);
    let mut tree = Vec::with_capacity(under.len() + 1);
    // The tree starts at the place open; a server not in the list yet (still
    // loading, or just left) still shows its rows.
    tree.extend(top.map(|top| SideRow::Top(Box::new(top))));
    tree.extend(under);
    (tree, leads)
}

/// Each row's lead in the tree, by its key: a category `├──→` (`╰──→` the
/// last), a channel under it `│  ├──` (`╰──` the last, no `│` under the
/// last category), one outside any `├──`, a thread `╰─<` under its channel.
fn leads(rows: &[SideRow]) -> HashMap<String, String> {
    let mut leads = HashMap::new();
    let heading_at: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| matches!(row, SideRow::Heading { .. }))
        .map(|(at, _)| at)
        .collect();
    let last_heading = heading_at.last().copied();
    // Whether a row at `at` has another of its level before the next
    // heading (or, outside one, before the end).
    let more_rooms = |at: usize| {
        rows[at + 1..]
            .iter()
            .take_while(|row| !matches!(row, SideRow::Heading { .. }))
            .any(|row| matches!(row, SideRow::Room(room) if !room.thread))
    };
    let mut under: Option<bool> = None;
    for (at, row) in rows.iter().enumerate() {
        match row {
            SideRow::Heading { fold, .. } => {
                let last = Some(at) == last_heading;
                under = Some(last);
                leads.insert(
                    format!("heading:{fold}"),
                    if last {
                        "╰──→ "
                    } else {
                        "├──→ "
                    }
                    .to_owned(),
                );
            }
            SideRow::Room(room) => {
                let stem = match under {
                    Some(true) => "   ",
                    Some(false) => "│  ",
                    None => "",
                };
                let lead = if room.thread {
                    format!("{stem}│  ╰─< ")
                } else if more_rooms(at) || (under.is_none() && last_heading.is_some()) {
                    format!("{stem}├── ")
                } else {
                    format!("{stem}╰── ")
                };
                leads.insert(room.id.clone(), lead);
            }
            _ => {}
        }
    }
    leads
}

/// The leads of a message's lines.
/// The text under a message's first line, set in as endcord's.
pub const INDENT: &str = "    ";
pub const GROUPED: &str = " │  ";
pub const REPLY: &str = " ╭──→ ";
pub const REACTIONS: &str = "╰─< ";

/// A tree's leads: a row with more under its category, the last, and the
/// line beside what's under a row.
pub const BRANCH: &str = "├ ";
pub const LAST: &str = "╰ ";
pub const CATEGORY: &str = "→ ";
pub const VOICE: &str = "○ ";

/// `words` in the window's face at `size`, in `ink`, on one line.
pub fn words<'a>(words: impl text::IntoFragment<'a>, size: f32, ink: Color) -> text::Text<'a> {
    text(words)
        .size(size)
        .color(ink)
        .wrapping(text::Wrapping::None)
}

/// The title over the chat, as endcord's ` %server: %channel`: the open
/// room's server and name, a DM's name alone.
pub fn title_of(state: &backcord_core::application::AppState) -> String {
    let Some(room) = state.selected_room() else {
        return String::new();
    };
    let server = state
        .servers
        .iter()
        .find(|server| server.channels.contains(&room.id))
        .map(|server| server.name.as_str());
    match server {
        Some(server) if !room.direct => format!(" {server}: {}", room.name),
        _ => format!(" {}", room.name),
    }
}

/// The conversation as endcord's: the chat in a box named for its server
/// and channel (the header's buttons at its top right), the panel beside
/// it in one of its own (`Members: N`), and under both the composer in a
/// box whose top line is the status line.
pub fn conversation<'a>(
    ctx: crate::ctx::Ctx<'a>,
    chat: Element<'a, Message>,
    side: Option<(Element<'a, Message>, &'static str, f32)>,
    composer: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let ground = theme.chat;
    let buttons = row![iced::widget::Space::new().width(Length::Fill)]
        .spacing(4)
        .align_y(iced::Alignment::Center)
        .extend(crate::header::buttons(ctx));
    let chat = iced::widget::column![container(buttons).height(28), chat]
        .width(Length::Fill)
        .height(Length::Fill);
    let chat = frame(
        title(title_line(ctx.state), theme.link),
        chat.into(),
        ground,
        true,
    );
    let mut top = row![chat].height(Length::Fill);
    if let Some((side, named, width)) = side {
        let named = match (named, ctx.header.member_count) {
            ("Members", Some(count)) => backcord_iced_kit::i18n::t(format!("Members: {count}")),
            (named, _) => backcord_iced_kit::i18n::tr(named).to_owned(),
        };
        top = top.push(
            // As wide as the panel is anywhere else, the frame's edges more.
            container(frame(title(named, theme.link), side, ground, true))
                .width(width + SIDE_FRAME)
                .height(Length::Fill),
        );
    }
    let mut whole = iced::widget::column![top]
        .width(Length::Fill)
        .height(Length::Fill);
    if let Some(composer) = composer {
        whole = whole.push(frame(status_title(ctx), composer, ground, false));
    }
    container(whole)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| crate::style::fill(ground))
        .into()
}

/// The chat box's title, as endcord's `%server: %channel`.
fn title_line(state: &AppState) -> String {
    title_of(state).trim().to_owned()
}

/// A presence's mark and the space after it.
pub(crate) fn status_mark(presence: Option<backcord_core::chat::Presence>) -> String {
    format!("{} ", crate::access::presence_mark(presence))
}

/// The composer box's top line, endcord's status line: the account's dot
/// and name, then who's typing.
fn status_title<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    use backcord_core::chat::Presence;
    let theme = ctx.look.theme;
    let account = ctx.account;
    let dot = match account.presence {
        Some(Presence::Online | Presence::Mobile) => crate::style::good(theme),
        Some(Presence::Idle) => theme.idle,
        Some(Presence::DoNotDisturb) => theme.dnd,
        _ => STAMP,
    };
    let mut line = row![
        words(status_mark(account.presence), 14.0, dot),
        words(account.name.clone(), 14.0, rgb(0xaf, 0x87, 0xff)),
    ]
    .align_y(iced::Alignment::Center);
    let typing = ctx.state.typing_line();
    if !typing.is_empty() {
        line = line.push(words(format!(" ─ ({typing})"), 14.0, theme.link));
    }
    line.into()
}

/// The composer's lead, as endcord's prompt: `[channel] > `.
pub fn prompt(name: &str) -> String {
    format!("[{name}] > ")
}

/// A profile as a terminal would show it: the picture plain (no
/// decoration, frame or effect), the name in the person's own colour, then
/// the facts under dim labels. Its bio's emoji still play, and its
/// connections keep their logos. `boxed`: in a border of its own colour,
/// as the card over the window; the panel has its frame's.
pub fn profile<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a crate::profile::Shown,
    boxed: bool,
) -> Element<'a, Message> {
    use backcord_core::chat::Presence;
    use backcord_iced_kit::i18n::tr;
    use iced::widget::{Space, column, mouse_area};

    let theme = ctx.look.theme;
    let look = &shown.look;
    let person = look.profile();
    // Their colours, the ones they chose: the profile theme's first, else
    // their accent; made light enough to read on black.
    let own = person
        .theme
        .map(|[first, _]| first)
        .or(person.accent)
        .map(|colour| {
            let ink = crate::questify::hex(colour);
            let light = 0.299 * ink.r + 0.587 * ink.g + 0.114 * ink.b;
            if light < 0.45 {
                let lift = 0.45 - light;
                Color::from_rgb(
                    (ink.r + lift).min(1.0),
                    (ink.g + lift).min(1.0),
                    (ink.b + lift).min(1.0),
                )
            } else {
                ink
            }
        });
    let ink = own.unwrap_or(theme.text);
    let label = |said: &'static str| words(tr(said).to_owned(), 12.0, STAMP);
    let section = |said: &'static str, body: Element<'a, Message>| -> Element<'a, Message> {
        column![label(said), body].spacing(3).into()
    };
    // The head: picture, then name, handle and pronouns a line each, so
    // none is cut.
    let face = ctx.face(crate::pictures::Face::new(
        person.avatar.as_deref(),
        &person.name,
        44.0,
    ));
    let mut names = column![
        text(person.name.clone())
            .size(16)
            .font(crate::fonts::BOLD)
            .color(ink),
        words(person.handle.clone(), 13.0, theme.secondary),
    ]
    .spacing(1);
    if !person.pronouns.is_empty() {
        names = names.push(words(person.pronouns.clone(), 12.0, theme.muted));
    }
    let head = row![face, names.width(Length::Fill)]
        .spacing(10)
        .align_y(iced::Alignment::Center);
    let (dot, presence) = match look.presence.unwrap_or(Presence::Offline) {
        Presence::Online | Presence::Mobile => (crate::style::good(theme), "Online"),
        Presence::Idle => (theme.idle, "Idle"),
        Presence::DoNotDisturb => (theme.dnd, "Do Not Disturb"),
        Presence::Offline => (STAMP, "Offline"),
    };
    let mut state = column![
        row![
            words(status_mark(look.presence), 13.0, dot),
            words(tr(presence).to_owned(), 13.0, theme.secondary)
        ]
        .align_y(iced::Alignment::Center)
    ]
    .spacing(3);
    let thought = &look.thought;
    if !thought.words.is_empty() || thought.emoji.is_some() {
        let mut said = row![words("╰ ", 13.0, LINES)]
            .spacing(4)
            .align_y(iced::Alignment::Center);
        if let Some(emoji) = thought
            .emoji
            .as_deref()
            .and_then(|emoji| crate::profile::body::status_emoji(ctx, emoji, 16.0))
        {
            said = said.push(emoji);
        }
        said = said.push(
            text(thought.words.clone())
                .size(13)
                .color(theme.text)
                .width(Length::Fill),
        );
        state = state.push(said);
    }
    let rule = || {
        container(Space::new().height(1))
            .width(Length::Fill)
            .style(|_| crate::style::fill(LINES))
    };
    let mut lines = column![head, state, rule()].spacing(10);
    // Whether anything comes between the rules.
    let mut more = false;
    if let Some(bio) = crate::profile::body::terminal_bio(ctx, shown) {
        more = true;
        lines = lines.push(section("About me", bio));
    }
    for (said, value) in [
        ("Member Since", person.created.as_deref()),
        ("Joined", person.joined.as_deref()),
    ] {
        if let Some(value) = value.filter(|value| !value.is_empty()) {
            more = true;
            lines = lines.push(section(
                said,
                words(value.to_owned(), 13.0, theme.text).into(),
            ));
        }
    }
    if !person.roles.is_empty() {
        let mut roles = row![].spacing(8);
        for role in &person.roles {
            let tint = role.color.map_or(theme.secondary, crate::questify::hex);
            roles = roles.push(
                row![
                    words("● ", 11.0, tint),
                    words(role.name.clone(), 13.0, theme.text)
                ]
                .align_y(iced::Alignment::Center),
            );
        }
        more = true;
        lines = lines.push(section("Roles", roles.wrap().vertical_spacing(4).into()));
    }
    if !person.connections.is_empty() {
        let mut links = column![].spacing(6);
        for link in &person.connections {
            // The service's logo, in its own colour, as the card shows it.
            let logo = match backcord_iced_kit::icons::Brand::of(&link.kind) {
                Some((icon, Some(colour))) => {
                    ctx.look.glyph(icon, 18, crate::questify::hex(colour))
                }
                Some((icon, None)) => ctx.look.glyph(icon, 18, theme.text),
                None => ctx
                    .look
                    .glyph(crate::pictures::Icon::Chain, 18, theme.secondary),
            };
            let mut entry = row![logo, words(link.name.clone(), 13.0, theme.text)]
                .spacing(8)
                .align_y(iced::Alignment::Center);
            if link.verified {
                entry = entry.push(words("✓", 13.0, crate::style::good(theme)));
            }
            links = links.push(match &link.url {
                Some(url) => key_button(
                    link.name.clone(),
                    theme.text,
                    2.0,
                    Some(Message::Link(url.clone(), iced::Point::ORIGIN)),
                    mouse_area(entry)
                        .interaction(iced::mouse::Interaction::Pointer)
                        .on_press(Message::Link(url.clone(), iced::Point::ORIGIN)),
                ),
                None => entry.into(),
            });
        }
        more = true;
        lines = lines.push(section("Connections", links.into()));
    }
    if more {
        lines = lines.push(rule());
    }
    {
        let opens = Message::Profile(crate::profile::Event::Enlarge(None, true));
        lines = lines.push(key_button(
            tr("View Full Profile"),
            theme.text,
            2.0,
            Some(opens.clone()),
            mouse_area(words(
                format!("[ {} ]", tr("View Full Profile")),
                14.0,
                theme.link,
            ))
            .interaction(iced::mouse::Interaction::Pointer)
            .on_press(opens),
        ));
    }
    container(lines)
        .padding(12)
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(theme.panel.into()),
            border: iced::Border {
                color: own.unwrap_or(EDGE),
                width: if boxed { 1.0 } else { 0.0 },
                radius: 4.0.into(),
            },
            ..container::Style::default()
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_terminal_theme_draws_it() {
        let terminal = Theme::new(ID, true);
        let other = Theme::new("backdoor", true);
        assert!(on(&terminal) && !on(&other));
        assert_eq!(prompt("general"), "[general] > ");
    }
}
