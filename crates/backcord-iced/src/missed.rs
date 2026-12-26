//! What did I miss, in Plugins: from the bar over a channel's unread
//! messages, a panel of those that mention this account, answer it, or have
//! the most reactions. It looks through the messages loaded from the first
//! unread on, and asks Discord for nothing but the next page of them, by its
//! button, as scrolling down does.

use std::sync::Arc;

use backcord_core::{application::Action, chat::ChatMessage};
use iced::{
    Alignment, Element, Length, Task,
    widget::{column, container, row, stack, text},
};

use crate::{
    app::{App, Message, Messages},
    controls::{self, Kind},
    ctx::Ctx,
    fonts::BOLD,
    found::{Found, found, found_view},
    pictures::Icon,
};
use backcord_iced_kit::i18n::{tf, tr};

/// How many unread messages loaded are many: with fewer, reading them is as
/// quick. A channel with more unread than were loaded always has many.
const MANY: usize = 20;
/// The most cards under a heading, and under the reactions'.
const MOST: usize = 12;
const MOST_REACTED: usize = 5;
/// The panel's width, its height at most, and its room from the edges.
const WIDTH: f32 = 420.0;
const HEIGHT: f32 = 560.0;
const MARGIN: f32 = 12.0;

#[derive(Clone, Debug)]
pub enum Event {
    /// The bar's button: opens it, or closes it.
    Toggle,
    Close,
    /// Loads the next page of messages, to look through them too.
    More,
    /// A card: its message, by its item.
    Jump(String),
}

fn event(event: Event) -> Message {
    Message::Missed(event)
}

/// The panel, while it's open.
pub struct Missed {
    room: String,
    /// The first message it looks at: the first unread as it opened, which
    /// reading on doesn't move.
    from: String,
    /// The messages it was made of.
    messages: Messages,
    looked: usize,
    mentions: Vec<Found>,
    replies: Vec<Found>,
    /// With how many reactions each has.
    reacted: Vec<(usize, Found)>,
}

/// What stands out among messages, by their place.
#[derive(Debug, Default, PartialEq)]
struct Picked {
    looked: usize,
    /// The newest first.
    mentions: Vec<usize>,
    replies: Vec<usize>,
    /// How many reactions, and whose: the most first.
    reacted: Vec<(usize, usize)>,
}

/// How many reactions a message has, super ones too.
fn reactions(message: &ChatMessage) -> usize {
    message
        .reactions
        .iter()
        .map(|reaction| reaction.count + reaction.burst)
        .sum()
}

/// Looks through `messages`, but this account's own, those deleted, those
/// from people blocked, and Discord's notices.
fn pick(messages: &[Arc<ChatMessage>]) -> Picked {
    let mut picked = Picked::default();
    for (at, message) in messages.iter().enumerate().rev() {
        if message.own || message.deleted || message.blocked || message.notice.is_some() {
            continue;
        }
        picked.looked += 1;
        // An answer that also mentions is under the answers alone.
        if message.replies_to_me {
            picked.replies.push(at);
        } else if message.mentions_me {
            picked.mentions.push(at);
        }
        let count = reactions(message);
        if count > 0 {
            picked.reacted.push((count, at));
        }
    }
    picked.mentions.truncate(MOST);
    picked.replies.truncate(MOST);
    // The newest first among as many.
    picked
        .reacted
        .sort_by_key(|(count, _)| std::cmp::Reverse(*count));
    picked.reacted.truncate(MOST_REACTED);
    picked
}

fn on(app: &App) -> bool {
    app.layout.prefs.missed_panel.unwrap_or(false)
}

/// Makes the panel's cards again, keeping those of messages that are the
/// same.
fn make(app: &App, room: String, from: String, before: Option<Missed>) -> Missed {
    let messages = app.timeline.messages.clone();
    // Its first message gone, as a long window lets go of its start: what's
    // left of it.
    let start = messages
        .iter()
        .position(|message| message.item == from)
        .unwrap_or(0);
    let picked = pick(&messages[start..]);
    let mut kept: Vec<Found> = before
        .map(|before| {
            before
                .mentions
                .into_iter()
                .chain(before.replies)
                .chain(before.reacted.into_iter().map(|(_, found)| found))
                .collect()
        })
        .unwrap_or_default();
    let mut card = |at: usize| -> Found {
        let message = &messages[start + at];
        if let Some(same) = kept
            .iter()
            .find(|known| Arc::ptr_eq(&known.message, message))
        {
            return same.clone();
        }
        let made = found(app, message.clone());
        kept.push(made.clone());
        made
    };
    let mentions = picked.mentions.iter().map(|at| card(*at)).collect();
    let replies = picked.replies.iter().map(|at| card(*at)).collect();
    let reacted = picked
        .reacted
        .iter()
        .map(|(count, at)| (*count, card(*at)))
        .collect();
    Missed {
        room,
        from,
        looked: picked.looked,
        mentions,
        replies,
        reacted,
        messages,
    }
}

/// Follows the messages while it's open; it closes with its channel.
pub fn missed_sync(app: &mut App) {
    let Some(missed) = &app.missed else {
        return;
    };
    if !on(app) || app.client.state().selected.as_ref() != Some(&missed.room) {
        app.missed = None;
        return;
    }
    if Arc::ptr_eq(&missed.messages, &app.timeline.messages) {
        return;
    }
    if let Some(before) = app.missed.take() {
        let (room, from) = (before.room.clone(), before.from.clone());
        app.missed = Some(make(app, room, from, Some(before)));
    }
}

/// Lays its cards out again, in a new theme's inks.
pub fn forget_found(app: &mut App) {
    if let Some(before) = app.missed.take() {
        app.missed = Some(make(app, before.room, before.from, None));
    }
}

/// The pictures its cards show: their authors' avatars and custom emoji.
pub fn pictures(app: &App) -> Vec<String> {
    let Some(missed) = &app.missed else {
        return Vec::new();
    };
    missed
        .mentions
        .iter()
        .chain(&missed.replies)
        .chain(missed.reacted.iter().map(|(_, found)| found))
        .flat_map(|found| {
            let emoji = found.message.emoji.iter().map(|emoji| &emoji.picture);
            found.message.avatar.iter().chain(emoji).cloned()
        })
        .collect()
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Toggle => {
            if app.missed.take().is_some() || !on(app) || app.stream_hidden() {
                return Task::none();
            }
            let state = app.client.state();
            let first = app
                .timeline
                .unread_index(state)
                .map(|index| app.timeline.messages[index].item.clone());
            if let Some((room, from)) = state.selected.clone().zip(first) {
                app.missed = Some(make(app, room, from, None));
            }
            app.sync()
        }
        Event::Close => {
            app.missed = None;
            Task::none()
        }
        Event::More => {
            app.client.dispatch(Action::Later);
            app.sync()
        }
        Event::Jump(item) => {
            app.missed = None;
            app.client.dispatch(Action::Jump(item));
            app.sync()
        }
    }
}

/// The bar's button, where many messages are unread; none while the plug-in
/// is off.
pub fn bar_button(ctx: Ctx<'_>, unread: usize) -> Option<Message> {
    (ctx.layout.prefs.missed_panel.unwrap_or(false) && (ctx.state.detached || unread >= MANY))
        .then(|| event(Event::Toggle))
}

/// The panel, under the bar at the messages' right edge.
pub fn view(app: &App) -> Option<Element<'_, Message>> {
    let missed = app.missed.as_ref()?;
    let ctx = app.ctx();
    let theme = ctx.look.theme;
    let mut cards = column![].spacing(8).width(Length::Fill);
    let heading = |words: &'static str| text(tr(words)).size(12).font(BOLD).color(theme.muted);
    for (name, founds) in [
        ("Mentions of you", &missed.mentions),
        ("Replies to you", &missed.replies),
    ] {
        if founds.is_empty() {
            continue;
        }
        cards = cards.push(heading(name));
        for found in founds {
            cards = cards.push(card(ctx, found));
        }
    }
    if !missed.reacted.is_empty() {
        cards = cards.push(heading("Most reactions"));
        for (count, found) in &missed.reacted {
            cards = cards.push(
                row![
                    ctx.look.glyph(Icon::Smile, 14, theme.muted),
                    text(if *count == 1 {
                        tr("1 reaction").to_owned()
                    } else {
                        tf("{} reactions", &[count.to_string()])
                    })
                    .size(12)
                    .color(theme.secondary),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
            cards = cards.push(card(ctx, found));
        }
    }
    if missed.mentions.is_empty() && missed.replies.is_empty() && missed.reacted.is_empty() {
        cards = cards.push(
            text(tr(
                "No mentions, replies or reactions among these messages.",
            ))
            .size(14)
            .color(theme.secondary),
        );
    }
    let mut foot = row![
        text(tf(
            "{} messages looked through",
            &[missed.looked.to_string()]
        ))
        .size(12)
        .color(theme.muted)
        .width(Length::Fill)
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    // More are unread than were loaded: the next page comes as it would by
    // scrolling down, one a press.
    if ctx.state.detached {
        let loading = ctx.state.loading_later;
        let words = if loading {
            tr("Loading…")
        } else {
            tr("Look through more")
        };
        foot = foot.push(
            controls::action(
                theme,
                words,
                Kind::Plain,
                (!loading).then(|| event(Event::More)),
            )
            .small(),
        );
    }
    let place = app.timeline.place.get();
    let (right, top) = if place.width > 0.0 {
        (place.x + place.width, place.y + crate::timeline::UNREAD_BAR)
    } else {
        // The list hasn't said where it is: under the press that opened it.
        let pressed = app.pressed.get();
        (app.window.width, pressed.y + 20.0)
    };
    let top = top + 6.0;
    let width = WIDTH.min(app.window.width - 2.0 * MARGIN);
    let x = (right - width - MARGIN)
        .min(app.window.width - width - MARGIN)
        .max(MARGIN);
    let most = (app.window.height - top - MARGIN).clamp(120.0, HEIGHT);
    let body = column![
        ctx.look
            .dialog_head(tr("What did I miss"), event(Event::Close)),
        // Under the heading and over the foot, whatever the window's height.
        container(crate::widgets::scroll_view(cards)).max_height((most - 110.0).max(40.0)),
        foot,
    ]
    .spacing(10)
    .padding(14);
    let (raised, line) = (theme.raised, theme.line);
    let panel = container(body)
        .width(width)
        .max_height(most)
        .clip(true)
        .style(move |_| crate::style::panel(raised, line, 8.0));
    // Out of the button, near its right end.
    let panel = crate::widgets::motion::grow_from(panel, 0.7, 0.0);
    Some(
        stack![
            controls::outside(event(Event::Close), false),
            controls::placed(
                iced::widget::mouse_area(panel).on_press(Message::Nothing),
                x,
                top
            ),
        ]
        .into(),
    )
}

fn card<'a>(ctx: Ctx<'a>, found: &'a Found) -> Element<'a, Message> {
    found_view(ctx, found, event(Event::Jump(found.message.item.clone())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use backcord_core::chat::Reaction;

    #[test]
    fn mentions_replies_and_the_most_reacted_stand_out() {
        let message = |edit: fn(&mut ChatMessage)| {
            let mut message = ChatMessage::default();
            edit(&mut message);
            Arc::new(message)
        };
        let reacted = |count: usize, burst: usize| {
            Arc::new(ChatMessage {
                reactions: vec![Reaction {
                    count,
                    burst,
                    ..Default::default()
                }],
                ..Default::default()
            })
        };
        let messages = [
            message(|it| it.mentions_me = true),
            message(|it| {
                it.mentions_me = true;
                it.replies_to_me = true;
            }),
            reacted(2, 0),
            reacted(1, 4),
            // None of these counts.
            message(|it| {
                it.mentions_me = true;
                it.own = true;
            }),
            message(|it| {
                it.mentions_me = true;
                it.deleted = true;
            }),
            message(|it| {
                it.replies_to_me = true;
                it.blocked = true;
            }),
            reacted(2, 0),
            message(|it| it.mentions_me = true),
        ];
        assert_eq!(
            pick(&messages),
            Picked {
                looked: 6,
                mentions: vec![8, 0],
                replies: vec![1],
                reacted: vec![(5, 3), (2, 7), (2, 2)],
            },
            "the newest first, and the most reactions first"
        );
        let many = vec![messages[0].clone(); 50];
        assert_eq!(pick(&many).mentions.len(), MOST);
    }
}
