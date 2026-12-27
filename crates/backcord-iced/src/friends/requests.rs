//! The Requests screen: friend requests and message requests, a person's on
//! one row with their latest message, then those sent, and spam folded
//! away.

use crate::widgets::scroll_view;
use backcord_core::{
    chat::{ChatRoom, RequestPreview},
    discord,
    network::Network,
};
use iced::{
    Alignment, Color, Element, Length, Padding,
    widget::{Space, button, column, container, mouse_area, row, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::Message,
    controls,
    fonts::{BOLD, MEDIUM},
    pictures::Icon,
    style::rounded,
};

use super::Event;

/// How many wait for this account's answer, as the Requests row counts
/// them: a person's friend request and message request once.
pub fn waiting(state: &backcord_core::application::AppState) -> usize {
    request_rows(state, false).incoming.len()
}

/// Someone on the requests screen.
pub(super) struct Request<'a> {
    /// Their Discord user id, or a group's room id.
    pub(super) id: &'a str,
    pub(super) name: &'a str,
    pub(super) username: Option<&'a str>,
    pub(super) avatar: Option<&'a str>,
    /// A friend request: sent to this account (true) or by it.
    pub(super) friend: Option<bool>,
    /// When the friend request was sent, in Unix milliseconds.
    pub(super) since: Option<u64>,
    /// Their message request's room, its latest message and when it came.
    pub(super) room: Option<&'a str>,
    pub(super) message: Option<&'a RequestPreview>,
    pub(super) time: String,
    pub(super) unread: bool,
}

/// The requests screen's rows.
pub(super) struct RequestRows<'a> {
    pub(super) incoming: Vec<Request<'a>>,
    pub(super) sent: Vec<Request<'a>>,
    pub(super) spam: Vec<Request<'a>>,
}

/// Friend requests and message requests as the requests screen lists them,
/// someone's friend request and message request on one row, a message's
/// time today on the clock Settings choose.
pub(super) fn request_rows(
    state: &backcord_core::application::AppState,
    twelve_hour: bool,
) -> RequestRows<'_> {
    let waiting = |name: &str| {
        state
            .scoped_rooms()
            .filter(|room| room.category == name)
            .collect::<Vec<_>>()
    };
    let (message_requests, spam) = (waiting(discord::REQUESTS), waiting(discord::SPAM));
    let mut rows = RequestRows {
        incoming: Vec::new(),
        sent: Vec::new(),
        spam: Vec::new(),
    };
    let with_room = |row: &mut Request<'_>, room: &ChatRoom| {
        row.unread = room.unread > 0;
        // Matrix doesn't say when an invitation came.
        if let Some(preview) = room.preview.as_ref().filter(|preview| preview.at > 0) {
            let seconds = preview.at / 1000;
            let today = backcord_core::clock::date(backcord_core::clock::now_ms() / 1000);
            row.time = if backcord_core::clock::date(seconds) == today {
                backcord_core::clock::time_on(seconds, twelve_hour)
            } else {
                backcord_iced_kit::i18n::t(backcord_core::clock::day(seconds))
            };
        }
    };
    let rooms = || message_requests.iter().chain(&spam);
    for request in &state.friend_requests {
        let room = rooms().find(|room| room.person.as_deref() == Some(request.id.as_str()));
        let mut row = Request {
            id: &request.id,
            name: &request.name,
            username: request.username.as_deref(),
            avatar: request.avatar.as_deref(),
            friend: Some(request.incoming),
            since: request.since,
            room: room.map(|room| room.id.as_str()),
            message: room.and_then(|room| room.preview.as_deref()),
            time: String::new(),
            unread: false,
        };
        if let Some(room) = room {
            with_room(&mut row, room);
        }
        let spammed = request.spam || room.is_some_and(|room| room.category == discord::SPAM);
        if spammed {
            rows.spam.push(row);
        } else if request.incoming || room.is_some() {
            // A message waits for an answer, whoever asked to be friends.
            rows.incoming.push(row);
        } else {
            rows.sent.push(row);
        }
    }
    let befriending = |room: &&&ChatRoom| {
        !state
            .friend_requests
            .iter()
            .any(|request| room.person.as_deref() == Some(request.id.as_str()))
    };
    for (list, rooms) in [
        (&mut rows.incoming, &message_requests),
        (&mut rows.spam, &spam),
    ] {
        for room in rooms.iter().filter(befriending) {
            let mut row = Request {
                id: room.person.as_deref().unwrap_or(&room.id),
                name: &room.name,
                username: None,
                avatar: room.avatar.as_deref(),
                friend: None,
                since: None,
                room: Some(&room.id),
                message: room.preview.as_deref(),
                time: String::new(),
                unread: false,
            };
            with_room(&mut row, room);
            list.push(row);
        }
    }
    rows
}

/// Sort Friends by Date: the rows by when their friend request was sent,
/// the newest first or the oldest, those without a date after them.
pub(super) fn by_date(rows: &mut RequestRows<'_>, newest: bool) {
    for list in [&mut rows.incoming, &mut rows.sent, &mut rows.spam] {
        list.sort_by_key(|row| match row.since {
            Some(since) if newest => (0, u64::MAX - since),
            Some(since) => (0, since),
            None => (1, 0),
        });
    }
}

/// Friend requests and message requests, a person's together, then
/// those this account sent, and spam folded away.
pub fn requests_screen<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let state = ctx.state;
    let mut rows = request_rows(state, ctx.layout.prefs.twelve_hour_clock);
    if let Some(newest) = crate::settings::call_rules_page::friends_by_date(&ctx.layout.prefs) {
        by_date(&mut rows, newest);
    }
    if rows.incoming.is_empty() && rows.sent.is_empty() && rows.spam.is_empty() {
        return ctx.look.empty_screen(
            Icon::Inbox,
            backcord_iced_kit::i18n::tr("No requests"),
            backcord_iced_kit::i18n::tr(
                "Friend requests and messages from people you don't know show up here.",
            ),
            None,
        );
    }
    let mut list = column![].spacing(2).padding(Padding {
        top: 8.0,
        left: 16.0,
        right: 16.0,
        bottom: 16.0,
    });
    if !rows.incoming.is_empty() {
        list = list.push(ctx.list_heading(backcord_iced_kit::i18n::t(format!(
            "Received: {}",
            rows.incoming.len()
        ))));
    }
    for request in rows.incoming {
        list = list.push(request_item(ctx, request, false));
    }
    if !rows.sent.is_empty() {
        list = list.push(ctx.list_heading(backcord_iced_kit::i18n::t(format!(
            "Sent: {}",
            rows.sent.len()
        ))));
    }
    for request in rows.sent {
        list = list.push(request_item(ctx, request, false));
    }
    if !rows.spam.is_empty() {
        let theme = ctx.look.theme;
        let open = ctx.friends.spam_open;
        let (muted, secondary) = (theme.muted, theme.secondary);
        let chevron = if open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        list = list.push(
            button(
                row![
                    text(backcord_iced_kit::i18n::t(format!(
                        "Spam: {}",
                        rows.spam.len()
                    )))
                    .size(12)
                    .font(BOLD),
                    ctx.look.glyph(chevron, 14, muted),
                ]
                .spacing(4)
                .align_y(Alignment::Center)
                .height(Length::Fill),
            )
            .padding([0, 8])
            .height(36)
            .on_press(Message::Friends(Event::Spam))
            .style(move |_, status| button::Style {
                text_color: if controls::lights(status) {
                    secondary
                } else {
                    muted
                },
                ..Default::default()
            })
            .by_keys(
                backcord_iced_kit::i18n::t(format!("Spam: {}", rows.spam.len())),
                theme.text,
            ),
        );
        if open {
            for request in rows.spam {
                list = list.push(request_item(ctx, request, true));
            }
        }
    }
    scroll_view(list).height(Length::Fill).into()
}

/// Someone waiting for an answer: their friend request, answered here, and
/// their message request's latest message under it, which opens the
/// conversation.
pub(super) fn request_item<'a>(
    ctx: crate::ctx::Ctx<'a>,
    request: Request<'a>,
    spam: bool,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let messaged = request.room.is_some();
    let invited = request
        .room
        .is_some_and(|room| Network::of(room) == Network::Matrix);
    let about = match (spam, request.friend, messaged) {
        _ if invited => backcord_iced_kit::i18n::tr("Invited you to join"),
        (true, _, _) => backcord_iced_kit::i18n::tr("Maybe spam"),
        (_, Some(true), true) => {
            backcord_iced_kit::i18n::tr("Sent you a friend request and a message")
        }
        (_, Some(true), false) => backcord_iced_kit::i18n::tr("Sent you a friend request"),
        (_, Some(false), _) => backcord_iced_kit::i18n::tr("You sent a friend request"),
        (_, None, _) => backcord_iced_kit::i18n::tr("Wants to message you"),
    };
    let bold = request.unread || request.friend == Some(true);
    // A friend request shows their username under their name, as
    // Discord's list does; a message request what it is.
    let under = match (spam, request.friend, request.username) {
        (false, Some(_), Some(username)) if !messaged => username,
        _ => about,
    };
    // Sort Friends by Date: when the request was sent, after it.
    let sent = crate::settings::call_rules_page::friend_date(&ctx.layout.prefs, request.since);
    let under: std::borrow::Cow<'a, str> = if sent.is_empty() {
        under.into()
    } else {
        format!("{under} · {sent}").into()
    };
    let mut words = column![
        crate::elide::elide(request.name)
            .size(16)
            .font(if bold { BOLD } else { MEDIUM })
            .color(theme.text),
        crate::elide::elide(under)
            .size(14)
            .color(if spam { theme.loud } else { theme.muted }),
    ]
    .spacing(1)
    .width(Length::Fill);
    words = words.padding([2, 0]);
    let mut top = row![words].spacing(10).align_y(Alignment::Center);
    let id = request.id.to_owned();
    // Discord's round buttons: accept and ignore a request sent to this
    // account, cancel one it sent.
    let round = |icon, ink, label: &'static str, message: Message| {
        let glyph = ctx.look.glyph(icon, 20, ink);
        // The request goes with its X.
        let glyph = if icon == Icon::X {
            glyph.exact()
        } else {
            glyph
        };
        let face = button(glyph.boxed(36))
            .padding(0)
            .width(36)
            .height(36)
            .on_press(message.clone())
            .style(crate::controls::lit_style(
                Some(theme.raised),
                theme.active,
                18.0,
            ));
        let face = crate::widgets::press::key_button(
            format!("{label}, {}", request.name),
            theme.text,
            18.0,
            Some(message),
            face,
        );
        iced::widget::tooltip(
            face,
            controls::tip(theme, label),
            iced::widget::tooltip::Position::Top,
        )
        .gap(6)
    };
    if request.friend == Some(true) {
        top = top.push(round(
            Icon::Check,
            theme.secondary,
            backcord_iced_kit::i18n::tr("Accept"),
            Message::Friends(Event::Accept(id.clone())),
        ));
    }
    if let Some(incoming) = request.friend {
        top = top.push(round(
            Icon::X,
            theme.secondary,
            if incoming {
                backcord_iced_kit::i18n::tr("Ignore")
            } else {
                backcord_iced_kit::i18n::tr("Cancel")
            },
            Message::Friends(Event::Remove(id)),
        ));
    }
    let mut body = column![top].spacing(8).width(Length::Fill);
    if let Some(room) = request.room {
        body = body.push(request_message(ctx, &request, room));
    }
    // No Discord badge on the avatar: it would show only with a setting,
    // which this client doesn't have yet.
    let avatar = ctx.avatar(request.avatar, request.name, 40.0, 20.0, 1.0);
    let pointed = ctx.pointed.member.as_deref() == Some(request.id);
    let ground = if pointed {
        theme.row_hover
    } else {
        Color::TRANSPARENT
    };
    let item = container(
        row![avatar, body]
            .spacing(12)
            .padding(10)
            .align_y(Alignment::Start),
    )
    .style(move |_| rounded(ground, 10))
    .width(Length::Fill);
    let area = mouse_area(item)
        .on_enter(Message::Members(crate::members::Event::Point(
            request.id.to_owned(),
            true,
        )))
        .on_exit(Message::Members(crate::members::Event::Point(
            request.id.to_owned(),
            false,
        )));
    // A right click opens their menu, as on Discord's Requests list; a
    // group's message request has none.
    if request.friend.is_some() {
        let id = request.id.to_owned();
        return crate::widgets::RightPress::new(area, move |_| {
            Message::Friends(Event::Menu(id.clone()))
        })
        .into();
    }
    area.into()
}

/// A message request's latest message, under who sent it; a click
/// opens the conversation.
pub(super) fn request_message<'a>(
    ctx: crate::ctx::Ctx<'a>,
    request: &Request<'a>,
    room: &'a str,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let unread = request.unread;
    let said = request
        .message
        .map(crate::sidebar::said)
        .filter(|said| !said.is_empty());
    let ink = match said {
        Some(_) if unread => theme.text,
        Some(_) => theme.secondary,
        None => theme.muted,
    };
    let words: Element<'a, Message> =
        match request.message {
            // With custom emoji, one line with their pictures.
            Some(message) if !message.emoji.is_empty() && !message.text.is_empty() => ctx
                .inline_emoji_line(
                    &[],
                    &message.text,
                    &message.emoji,
                    crate::markdown::Look {
                        size: 14.0,
                        line_height: 18.0,
                        ink,
                    },
                    18,
                    true,
                ),
            _ => text(said.unwrap_or_else(|| {
                backcord_iced_kit::i18n::tr("Open to read their message").into()
            }))
            .size(14)
            .color(ink)
            .into(),
        };
    let mut end = row![].spacing(6).align_y(Alignment::Center);
    if unread {
        let (accent, on_accent) = (theme.accent, theme.accent_ink());
        end = end.push(
            container(
                text(backcord_iced_kit::i18n::tr("New"))
                    .size(12)
                    .font(BOLD)
                    .color(on_accent),
            )
            .padding([0, 5])
            .height(16)
            .align_y(Alignment::Center)
            .style(move |_| rounded(accent, 4)),
        );
    }
    if !request.time.is_empty() {
        end = end.push(text(request.time.clone()).size(12).color(theme.muted));
    }
    end = end.push(ctx.look.glyph(Icon::ChevronRight, 16, theme.muted));
    let accent = theme.accent;
    let mark: Element<'a, Message> = if unread {
        container(Space::new())
            .width(3)
            .height(Length::Fill)
            .style(move |_| rounded(accent, crate::style::corners([8.0, 0.0, 0.0, 8.0])))
            .into()
    } else {
        Space::new().width(0).into()
    };
    let content = row![
        container(ctx.look.glyph(
            Icon::MessageCircle,
            16,
            if unread { theme.accent } else { theme.muted }
        ))
        .padding(Padding {
            top: 2.0,
            ..Padding::ZERO
        }),
        container(words)
            .max_height(40)
            .clip(true)
            .width(Length::Fill),
        end,
    ]
    .spacing(10)
    .padding(Padding {
        top: 10.0,
        bottom: 10.0,
        left: 12.0,
        right: 10.0,
    });
    let (raised, active) = (theme.raised, theme.active);
    button(row![mark, content].height(Length::Shrink))
        .padding(0)
        .width(Length::Fill)
        .on_press(Message::Friends(Event::Open(room.to_owned())))
        .style(move |_, status| button::Style {
            background: Some(
                if controls::lights(status) {
                    active
                } else {
                    raised
                }
                .into(),
            ),
            border: crate::style::round(8),
            ..Default::default()
        })
        .by_keys(request.name, theme.text)
}
