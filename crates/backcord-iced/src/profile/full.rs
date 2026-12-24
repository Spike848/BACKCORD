//! The full profile: the card down its left, and on the right the tabs,
//! Board, Activity and what's shared, each with Discord's words
//! while it's empty and rows the shape of what's coming while Discord
//! hasn't said.

use crate::widgets::scroll_view;
use backcord_core::chat::{BOARD_TAGS, BoardList, Presence};
use iced::{
    Alignment, Color, Element, Length, Padding, Point, Size,
    widget::{Column, Space, button, column, container, mouse_area, row, stack, text},
};

use super::{
    Event, Mode, Shown,
    look::{Inks, Tab, time_ago},
};
use crate::{
    app::Message,
    controls::{Kind, action, lit_style},
    fonts::{BOLD, MEDIUM, SEMIBOLD},
    pictures::{Icon, initials},
    style::{faded, rounded},
    theme::rgb,
    widgets::{
        Pic,
        press::key_button,
        sorted::{Slots, Sorted},
    },
};

/// The full profile's card, as wide as Discord's.
const SIDE_WIDTH: f32 = 340.0;

/// The card's width in a full profile `width` wide: the same whatever the
/// window's, as wider its banner, frame and type would grow with it, but
/// half at most, so a tiny window still shows the tabs beside it.
pub(super) fn side_width(width: f32) -> f32 {
    SIDE_WIDTH.min((width / 2.0).floor()).max(0.0)
}

/// A line of the card's words, wrapped.
fn note<'a>(ink: Color, words: &'a str) -> Element<'a, Message> {
    text(words).size(14).color(ink).into()
}

/// A mutual server or friend; a click goes there.
fn list_row<'a>(
    face: Element<'a, Message>,
    name: &'a str,
    detail: Option<&'a str>,
    (inks, accent): (&Inks, Color),
    message: Message,
) -> Element<'a, Message> {
    let mut words = column![
        crate::elide::elide(name)
            .size(16)
            .font(MEDIUM)
            .color(inks.ink)
    ];
    if let Some(detail) = detail {
        words = words.push(text(detail).size(12).color(inks.ink3));
    }
    let hover = inks.hover;
    let height = if detail.is_some() { 46.0 } else { 40.0 };
    let row = mouse_area(
        button(
            row![face, words.width(Length::Fill)]
                .spacing(12)
                .align_y(Alignment::Center),
        )
        .padding([0, 8])
        .height(height)
        .width(Length::Fill)
        .on_press(message.clone())
        .style(crate::controls::lit_style(None, hover, 6.0)),
    )
    .interaction(iced::mouse::Interaction::Pointer);
    key_button(name, accent, 6.0, Some(message), row)
}

/// The full profile at its size.
pub(super) fn full_view<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    width: f32,
    height: f32,
) -> Element<'a, Message> {
    let look = &shown.look;
    let inks = crate::profile::inks(ctx, look, Mode::Side);
    let side_width = side_width(width);
    let side = container(
        scroll_view(
            container(crate::profile::body::profile_body(
                ctx,
                shown,
                Mode::Side,
                side_width,
            ))
            .id(iced::widget::Id::new(super::SIDE_BODY)),
        )
        .height(Length::Fill),
    )
    .id(iced::widget::Id::new(super::SIDE_CARD))
    .padding(Padding::ZERO.bottom(super::FOOT))
    .width(side_width)
    .height(Length::Fill)
    .clip(true)
    .style(super::frame_style(inks, ctx.look.theme.edge, 12.0, true));
    let side = crate::profile::cosmetic::dressed(ctx, shown, Mode::Side, side_width, side.into());
    let tab = crate::profile::profile_tab(ctx, look);
    let mut faces = Vec::new();
    for entry in &look.tabs {
        let label = match entry {
            Tab::Board => backcord_iced_kit::i18n::tr("Board"),
            Tab::Activity => backcord_iced_kit::i18n::tr("Activity"),
            Tab::Wishlist => backcord_iced_kit::i18n::tr("Wishlist"),
            Tab::Friends => look.friends_label.as_str(),
            Tab::Servers => look.servers_label.as_str(),
        };
        let face = crate::controls::tab(
            crate::controls::Tab {
                label,
                chosen: *entry == tab,
                ink: inks.ink,
                rest: inks.ink3,
                bar: inks.ink,
                height: 38.0,
                rest_font: MEDIUM,
            },
            Message::Profile(Event::Tab(*entry)),
        );
        faces.push(Element::from(face));
    }
    // The tabs wrap onto a second line in a narrow window, rather than run
    // past the profile.
    let tabs = container(row(faces).spacing(16).wrap()).width(Length::Fill);
    let close = button(ctx.look.glyph(Icon::X, 18, inks.ink2).boxed(32))
        .padding(0)
        .width(32)
        .height(32)
        .on_press(Message::Profile(Event::Close))
        .style(lit_style(None, inks.hover, 16.0));
    let close = iced::widget::tooltip(
        key_button(
            backcord_iced_kit::i18n::tr("Close"),
            ctx.look.theme.accent,
            16.0,
            Some(Message::Profile(Event::Close)),
            close,
        ),
        crate::controls::tip(ctx.look.theme, backcord_iced_kit::i18n::tr("Close")),
        iced::widget::tooltip::Position::Bottom,
    )
    .gap(6);
    let head = row![
        tabs,
        container(close).padding(Padding {
            top: 4.0,
            ..Padding::ZERO
        })
    ];
    let rule_ink = if inks.themed {
        faded(inks.ink, 0.12)
    } else {
        ctx.look.theme.line
    };
    let rule = container(Space::new())
        .width(Length::Fill)
        .height(1)
        .style(move |_| rounded(rule_ink, 0));
    let page = tab_page(ctx, shown, tab, &inks);
    let right = column![head, rule, page]
        .spacing(12)
        .padding(Padding {
            top: 4.0,
            left: 12.0,
            right: 12.0,
            bottom: 0.0,
        })
        .width(Length::Fill)
        .height(Length::Fill);
    let edge = ctx.look.theme.edge;
    container(row![side, right].spacing(8).padding(8))
        .width(width)
        .height(height)
        .style(super::frame_style(inks, edge, 8.0, true))
        .into()
}

/// A tab's page: rows the shape of what's coming while Discord hasn't
/// said, its words while there's nothing, else what it shows.
pub(super) fn tab_page<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    tab: Tab,
    inks: &Inks,
) -> Element<'a, Message> {
    let look = &shown.look;
    let profile = look.profile();
    let blank = match tab {
        Tab::Activity => look.activities.is_empty() && profile.recent.is_empty(),
        Tab::Friends => profile.friends.is_empty(),
        Tab::Servers => profile.servers.is_empty(),
        Tab::Board | Tab::Wishlist => false,
    };
    let loading = blank
        && if tab == Tab::Activity {
            !look.recent_known
        } else {
            !look.mutuals_known
        };
    if loading {
        return skeleton_rows(ctx, tab == Tab::Servers);
    }
    if blank {
        return empty_tab(ctx, shown, tab, inks);
    }
    let content: Element<'a, Message> = match tab {
        Tab::Activity => activity_tab(ctx, shown, inks),
        Tab::Board => board_tab(ctx, shown, inks),
        // It scrolls its own tiles.
        Tab::Wishlist => return super::wishlist::page(ctx, shown, inks),
        Tab::Friends => {
            let mut list = column![];
            for (index, friend) in profile.friends.iter().enumerate() {
                let presence = look.presences.get(index).copied();
                let face = list_face(
                    ctx,
                    friend.avatar.as_deref(),
                    &friend.name,
                    true,
                    presence,
                    inks,
                );
                list = list.push(list_row(
                    face,
                    &friend.name,
                    None,
                    (inks, ctx.look.theme.accent),
                    Message::Profile(Event::Friend(friend.id.clone())),
                ));
            }
            list.into()
        }
        Tab::Servers => {
            let mut list = column![];
            for server in &profile.servers {
                let face = list_face(ctx, server.icon.as_deref(), &server.name, false, None, inks);
                list = list.push(list_row(
                    face,
                    &server.name,
                    server.nick.as_deref(),
                    (inks, ctx.look.theme.accent),
                    Message::Profile(Event::Server(server.id.clone())),
                ));
            }
            list.into()
        }
    };
    scroll_view(content).height(Length::Fill).into()
}

/// Rows the shape of what's coming, as Discord's client shows while it
/// waits: round faces for people, rounded squares for servers.
fn skeleton_rows<'a>(ctx: crate::ctx::Ctx<'a>, servers: bool) -> Element<'a, Message> {
    let mut rows = column![].spacing(12).padding(Padding {
        top: 12.0,
        ..Padding::ZERO
    });
    let radius = if servers { 12.0 } else { 20.0 };
    for line in [180.0, 140.0, 210.0, 120.0, 170.0, 150.0] {
        rows = rows.push(
            crate::widgets::skeleton::face_row(
                ctx.look.theme,
                40.0,
                radius,
                &[(line, 12.0), (line * 0.6, 10.0)],
            )
            .spacing(12)
            .align_y(Alignment::Center),
        );
    }
    rows.into()
}

/// Discord's words for an empty tab; a bot's profile words its servers
/// as the client's does.
fn empty_tab<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    tab: Tab,
    inks: &Inks,
) -> Element<'a, Message> {
    let look = &shown.look;
    let profile = look.profile();
    let (heading, body) = match tab {
        Tab::Activity if look.own => (
            backcord_iced_kit::i18n::tr("You don't have any activity here").to_owned(),
            backcord_iced_kit::i18n::tr(
                "Connect your accounts to share your in-game status and activity. You're in control of what you share.",
            ),
        ),
        Tab::Activity => (
            backcord_iced_kit::i18n::t(format!(
                "{} doesn't have any activity to share here",
                profile.name
            )),
            backcord_iced_kit::i18n::tr(
                "Looks like this profile is still a work in progress - send them a message to say hi!",
            ),
        ),
        Tab::Friends => (
            backcord_iced_kit::i18n::tr("You don't have any friends in common").to_owned(),
            backcord_iced_kit::i18n::tr(
                "No mutual friends yet - perfect time to make a new connection",
            ),
        ),
        _ if look.bot => (
            String::new(),
            backcord_iced_kit::i18n::tr("No servers in common"),
        ),
        _ => (
            backcord_iced_kit::i18n::tr("You don't have any servers in common").to_owned(),
            backcord_iced_kit::i18n::tr(
                "Time to impress them with your taste...drop an invite link to your favorite server",
            ),
        ),
    };
    let mut words = column![].spacing(8).align_x(Alignment::Center);
    if !heading.is_empty() {
        words = words.push(
            text(heading)
                .size(16)
                .font(BOLD)
                .color(inks.ink)
                .align_x(Alignment::Center),
        );
    }
    words = words.push(
        text(body)
            .size(14)
            .color(inks.ink2)
            .align_x(Alignment::Center),
    );
    if tab == Tab::Activity && !look.own && look.can_message {
        let icon = ctx
            .look
            .icon(Icon::MessageCircle, 16, rgb(ctx.look.theme.text));
        words = words.push(
            container(
                action(
                    ctx.look.theme,
                    backcord_iced_kit::i18n::tr("Message"),
                    Kind::Plain,
                    Some(Message::Profile(Event::Message(profile.id.clone()))),
                )
                .icon(icon),
            )
            .padding(Padding {
                top: 12.0,
                ..Padding::ZERO
            }),
        );
    }
    container(words)
        .padding([0, 32])
        .width(Length::Fill)
        .height(Length::Fill)
        .align_y(Alignment::Center)
        .align_x(Alignment::Center)
        .into()
}

/// What they're doing, and what they did lately from Discord's outbox.
fn activity_tab<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    inks: &Inks,
) -> Element<'a, Message> {
    let look = &shown.look;
    let profile = look.profile();
    let mut list = column![].spacing(8);
    for activity in &look.activities {
        list = list.push(crate::profile::activity::activity_card_view(
            ctx, activity, inks, None,
        ));
    }
    if !profile.recent.is_empty() {
        list = list.push(
            text(backcord_iced_kit::i18n::tr("Recent activity"))
                .size(12)
                .font(MEDIUM)
                .color(inks.ink2),
        );
    }
    let tile = inks.tile;
    for entry in &profile.recent {
        let mut lines = column![
            crate::elide::elide(entry.title.as_str())
                .size(14)
                .font(SEMIBOLD)
                .color(inks.ink)
        ]
        .spacing(2)
        .width(Length::Fill);
        if !entry.subtitle.is_empty() {
            lines = lines.push(
                crate::elide::elide(entry.subtitle.as_str())
                    .size(14)
                    .color(inks.ink2),
            );
        }
        if let Some(at) = entry.at {
            let music = if entry.music { "\u{266b} " } else { "" };
            lines = lines.push(
                text(format!("{music}{}", time_ago(at)))
                    .size(12)
                    .color(inks.ink3),
            );
        }
        let picture = showcase(
            ctx,
            shown,
            entry.picture.as_deref(),
            &entry.title,
            40.0,
            16.0,
            inks,
        );
        list = list.push(
            container(row![picture, lines].spacing(12).align_y(Alignment::Center))
                .padding(12)
                .height(64)
                .width(Length::Fill)
                .clip(true)
                .style(move |_| rounded(tile, 10)),
        );
    }
    list.into()
}

/// Their board's widgets, each with its games.
fn board_tab<'a>(ctx: crate::ctx::Ctx<'a>, shown: &'a Shown, inks: &Inks) -> Element<'a, Message> {
    let profile = shown.look.profile();
    if profile.board_asked && !profile.board_named {
        return note(
            inks.ink2,
            backcord_iced_kit::i18n::tr("Loading the board..."),
        );
    }
    // What they're doing now heads the board, its buttons with it.
    let mut list = column![].spacing(12);
    for activity in &shown.look.activities {
        list = list.push(crate::profile::activity::activity_card_view(
            ctx, activity, inks, None,
        ));
    }
    if profile.widgets.is_empty() && shown.look.activities.is_empty() {
        return note(
            inks.ink3,
            backcord_iced_kit::i18n::tr("Nothing on the board yet."),
        );
    }
    board_cards(ctx, shown, inks, list).into()
}

/// The board's widgets, each with its games, after what `list` holds:
/// as Discord's board, a favourite game with its cover large beside what
/// they said of it, the other lists their covers in rows.
fn board_cards<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    inks: &Inks,
    mut list: Column<'a, Message>,
) -> Column<'a, Message> {
    // On one's own, the games drag into another order.
    let sorts = shown.look.own && ctx.state.sorts_board();
    for widget in &shown.look.profile().widgets {
        list = list.push(widget_card(ctx, shown, inks, widget, sorts));
    }
    list
}

/// A game's name as Discord has it: `t` would read "Call of Duty" as words
/// to translate. Only the word for one Discord doesn't name is translated.
pub(super) fn game_name(name: &str) -> String {
    use backcord_core::backcord_discord::widgets::UNKNOWN_GAME;
    if name == UNKNOWN_GAME {
        backcord_iced_kit::i18n::tr(UNKNOWN_GAME).to_owned()
    } else {
        name.to_owned()
    }
}

/// A widget's title: BACKCORD's words for Discord's lists, but a named
/// application's own name as it is.
fn widget_title(widget: &backcord_core::chat::ProfileWidget) -> String {
    if widget.application.is_some() && widget.title != "Application" {
        widget.title.clone()
    } else {
        backcord_iced_kit::i18n::t(&widget.title)
    }
}

/// One of a board's widgets, with its games.
pub(super) fn widget_card<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    inks: &Inks,
    widget: &'a backcord_core::chat::ProfileWidget,
    sorts: bool,
) -> Element<'a, Message> {
    let tile = inks.tile;
    let mut card = column![
        crate::elide::elide(widget_title(widget))
            .size(14)
            .font(SEMIBOLD)
            .color(inks.ink)
    ]
    .spacing(10);
    // Discord's detailed lists show what's said of each game: the favourite
    // always, the games in rotation once something is.
    let list = BoardList::of(widget);
    let favourite = list == Some(BoardList::Favorite);
    let said = list.is_some_and(BoardList::detailed)
        && widget
            .games
            .iter()
            .any(|game| game.comment.is_some() || !game.tags.is_empty());
    if favourite || said {
        let size = if favourite {
            Size::new(96.0, 128.0)
        } else {
            COVER
        };
        for game in &widget.games {
            let mut words = column![
                text(game_name(&game.name))
                    .size(14)
                    .font(SEMIBOLD)
                    .color(inks.ink)
            ]
            .spacing(4);
            if let Some(comment) = &game.comment {
                words = words.push(text(comment.as_str()).size(12).color(inks.ink2));
            }
            if let Some(tags) = tags(&game.tags, inks) {
                words = words.push(tags);
            }
            card = card.push(row![cover(ctx, shown, game, size, inks), words].spacing(12));
        }
    } else if widget.lists_games && !widget.games.is_empty() {
        let mut covers = Sorted::new(COVERS, widget.games.len());
        if let Some(list) = list.filter(|_| sorts) {
            covers = covers.on_move(widget.games.len(), move |from, to| {
                widget.games.get(from).map_or(Message::Nothing, |game| {
                    Message::Profile(Event::MoveGame(list, game.id.clone(), to))
                })
            });
        }
        for (index, game) in widget.games.iter().enumerate() {
            covers.push(
                crate::app::key(&game.id),
                index,
                iced::widget::tooltip(
                    cover(ctx, shown, game, COVER, inks),
                    crate::controls::tip(ctx.look.theme, game_name(&game.name)),
                    iced::widget::tooltip::Position::Top,
                ),
            );
        }
        card = card.push(covers);
    }
    if !widget.lists_games {
        card = card.push(
            text(backcord_iced_kit::i18n::tr(
                "This one only shows in Discord for now.",
            ))
            .size(12)
            .color(inks.ink3),
        );
    }
    container(card)
        .padding(14)
        .width(Length::Fill)
        .style(move |_| rounded(tile, 12))
        .into()
}

/// A game's tags, in Discord's order; none without one BACKCORD knows.
pub(super) fn tags<'a>(tags: &[String], inks: &Inks) -> Option<Element<'a, Message>> {
    let mut chips = row![].spacing(4);
    let mut any = false;
    for (key, name) in BOARD_TAGS {
        if tags.iter().any(|tag| tag == key) {
            any = true;
            chips = chips.push(tag_chip(name, inks));
        }
    }
    any.then(|| chips.wrap().vertical_spacing(4).into())
}

/// A tag's words on a rounded ground.
pub(super) fn tag_chip<'a>(name: &'static str, inks: &Inks) -> Element<'a, Message> {
    let ground = crate::style::faded(inks.ink, 0.1);
    container(
        text(backcord_iced_kit::i18n::tr(name))
            .size(12)
            .color(inks.ink),
    )
    .padding([2, 8])
    .style(move |_| rounded(ground, 8))
    .into()
}

/// How many covers a board's row holds, and each one's size.
const COVER: Size = Size::new(72.0, 96.0);
pub(super) const COVERS: Slots = Slots {
    columns: 4,
    step: Size::new(COVER.width + 8.0, COVER.height + 8.0),
    tile: COVER,
    top: 0.0,
};

/// A game's cover art `size`, as Discord's board shows it; its icon in its
/// place while it has none, else its initial.
pub(super) fn cover<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    game: &'a backcord_core::chat::ProfileGame,
    size: Size,
    inks: &Inks,
) -> Element<'a, Message> {
    let picture = game.cover.as_deref().and_then(|url| {
        crate::profile::profile_picture(
            ctx,
            shown,
            url,
            size.width as u32,
            size.height as u32,
            true,
        )
    });
    match picture {
        Some(picture) => Pic::new(picture, size).radius(8.0).into(),
        // The icon is a PNG with its own shape: it shows on the card
        // itself, with no tile behind it.
        None => container(showcase(
            ctx,
            shown,
            game.icon.as_deref(),
            &game.name,
            size.width.min(size.height),
            16.0,
            inks,
        ))
        .center(Length::Fixed(size.width))
        .height(size.height)
        .into(),
    }
}

/// What the profile editor's tabs show of the profile as it will be: the
/// widgets, with what changes their games, and what's going on now.
/// `board` is the board's note while the profile loads or after it failed
/// to.
pub(super) fn editor_tab_page<'a>(
    ctx: crate::ctx::Ctx<'a>,
    editor: &'a super::editor::Editor,
    tab: Tab,
    inks: &Inks,
    board: Option<&'static str>,
) -> Element<'a, Message> {
    let shown = &editor.shown;
    let look = &shown.look;
    let profile = look.profile();
    let heading = |words: String| text(words).size(14).font(SEMIBOLD).color(inks.ink2);
    let page = match tab {
        Tab::Activity => {
            let mut list = column![heading(
                backcord_iced_kit::i18n::tr("Current activity").to_owned()
            )]
            .spacing(10);
            if look.activities.is_empty() {
                list = list.push(note(
                    inks.ink3,
                    backcord_iced_kit::i18n::tr("Nothing going on right now."),
                ));
            }
            for activity in &look.activities {
                list = list.push(crate::profile::activity::activity_card_view(
                    ctx, activity, inks, None,
                ));
            }
            list
        }
        Tab::Board => {
            let mut list = column![].spacing(12);
            for activity in &look.activities {
                list = list.push(crate::profile::activity::activity_card_view(
                    ctx, activity, inks, None,
                ));
            }
            match (board, ctx.state.profile_editor.as_ref()) {
                (Some(words), _) => list.push(note(inks.ink2, words)),
                (None, None) => list,
                (None, Some(core)) => {
                    if profile.widgets.is_empty() {
                        list = list.push(note(
                            inks.ink2,
                            backcord_iced_kit::i18n::tr("Nothing on your board yet."),
                        ));
                    } else {
                        list = list.push(heading(
                            backcord_iced_kit::i18n::tr("Your Widgets").to_owned(),
                        ));
                    }
                    super::editor::board::cards(ctx, editor, core, inks, list)
                }
            }
        }
        Tab::Wishlist | Tab::Friends | Tab::Servers => return tab_page(ctx, shown, tab, inks),
    };
    scroll_view(page).height(Length::Fill).into()
}

/// A picture on the Board or Activity tab; what has none
/// shows its name's first letter.
fn showcase<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    url: Option<&str>,
    name: &str,
    side: f32,
    initial: f32,
    inks: &Inks,
) -> Element<'a, Message> {
    let well = inks.tile;
    let picture = url.and_then(|url| {
        crate::profile::profile_picture(ctx, shown, url, side as u32, side as u32, false)
    });
    match picture {
        Some(picture) => Pic::square(picture, side).radius(8.0).into(),
        None => container(
            text(initials(name).chars().take(1).collect::<String>())
                .size(initial)
                .font(BOLD)
                .color(inks.ink3),
        )
        .center(side)
        .style(move |_| rounded(well, 8))
        .into(),
    }
}

/// A mutual friend's round face with their presence, or a server's
/// rounded square.
fn list_face<'a>(
    ctx: crate::ctx::Ctx<'a>,
    url: Option<&str>,
    name: &str,
    person: bool,
    presence: Option<Presence>,
    inks: &Inks,
) -> Element<'a, Message> {
    let face = ctx.avatar(url, name, 32.0, if person { 16.0 } else { 10.0 }, 1.0);
    let Some(presence) = presence.filter(|presence| *presence != Presence::Offline) else {
        return face;
    };
    let dot = (presence, rgb(inks.ground), Point::new(20.0, 20.0));
    let who = crate::widgets::motion::key(&(url, name));
    stack![
        face,
        ctx.presence_dot(who, Some(dot), Size::new(36.0, 36.0))
    ]
    .width(36)
    .height(36)
    .into()
}
