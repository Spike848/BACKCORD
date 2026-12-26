//! The messages that didn't go, or wait to, in conversations not on screen:
//! a bar over the composer names each with Go to, Send again and Delete, or
//! Cancel while it still waits, so none is forgotten in a channel left behind. Those of the conversation on
//! screen say it on their own rows.

use backcord_core::{application::Action, chat::Delivery, discord};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Padding, Task,
    widget::{button, column, container, row, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    controls,
    ctx::Ctx,
    pictures::Icon,
    style::{corners, rounded},
};

/// How many the bar lists; the rest are counted.
const LISTED: usize = 3;

#[derive(Clone, Debug)]
pub enum Event {
    GoTo(String),
    Retry { room: String, item: String },
    Cancel { room: String, item: String },
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    app.client.dispatch(match event {
        Event::GoTo(room) => Action::SwitchTo(room),
        Event::Retry { room, item } => Action::Unsent {
            room,
            item,
            retry: true,
        },
        Event::Cancel { room, item } => Action::Unsent {
            room,
            item,
            retry: false,
        },
    });
    app.sync()
}

/// The bar, while there are any.
pub fn bar<'a>(ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let theme = ctx.look.theme;
    let elsewhere: Vec<_> = ctx
        .state
        .unsent
        .iter()
        .filter(|unsent| {
            // One on its way is gone in a moment.
            !matches!(unsent.delivery, Delivery::Sending | Delivery::Behind)
                && !ctx.state.shows_room(&unsent.room)
        })
        .collect();
    if elsewhere.is_empty() {
        return None;
    }
    let word = |label: &'a str, event: Event| -> Element<'a, Message> {
        button(text(label).size(14))
            .padding(0)
            .on_press(Message::Write(crate::composer::Event::Unsent(event)))
            .style(controls::ink_style(theme.link, theme.text))
            .by_keys(label, theme.text)
    };
    let more = elsewhere.len().saturating_sub(LISTED);
    let mut lines = column![].spacing(4);
    for unsent in elsewhere.into_iter().take(LISTED) {
        let failed = unsent.delivery == Delivery::Failed;
        let (words, ink) = if failed {
            (tr("Not sent."), theme.danger_text)
        } else {
            (tr("Waiting to be sent."), theme.text)
        };
        let (room, item) = (unsent.room.clone(), unsent.item.clone());
        let listed = ctx.state.rooms.iter().find(|listed| listed.id == room);
        let mut line = row![
            ctx.look.glyph(Icon::Clock, 16, theme.muted),
            text(words).size(14).color(ink),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        if let Some(listed) = listed {
            line = line.push(
                // No longer than leaves the message and its buttons room.
                container(
                    crate::elide::elide(ctx.state.destination(listed))
                        .size(14)
                        .color(theme.text),
                )
                .width(Length::Shrink)
                .max_width(180),
            );
        }
        line = line.push(
            container(
                crate::elide::elide(backcord_core::chat::plain_snippet(&unsent.body))
                    .size(14)
                    .color(theme.muted),
            )
            .width(Length::Fill)
            .clip(true),
        );
        if listed.is_some() {
            line = line.push(word(tr("Go to"), Event::GoTo(room.clone())));
        }
        // In a server left there's nowhere left to send it; a thread may be
        // unlisted and still take it.
        let left = listed.is_none()
            && discord::parse_room(&room).is_some_and(|(guild, _)| {
                let server = discord::server_id(guild);
                guild != discord::DM_GUILD
                    && !ctx.state.servers.iter().any(|known| known.id == server)
            });
        if failed && !left {
            line = line.push(word(
                tr("Send again"),
                Event::Retry {
                    room: room.clone(),
                    item: item.clone(),
                },
            ));
        }
        let drop = if failed { tr("Delete") } else { tr("Cancel") };
        lines = lines.push(line.push(word(drop, Event::Cancel { room, item })));
    }
    if more > 0 {
        lines = lines.push(
            text(t(format!("and {more} more")))
                .size(14)
                .color(theme.muted),
        );
    }
    let ground = theme.sidebar;
    Some(
        container(lines)
            .padding(Padding::ZERO.left(14).right(14).top(6).bottom(6))
            .width(Length::Fill)
            .style(move |_| rounded(ground, corners([10.0, 10.0, 0.0, 0.0])))
            .into(),
    )
}
