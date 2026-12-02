//! In-app notifications: while BACKCORD is in front on another
//! conversation, a message that notifies shows as a card in the window's
//! bottom-right corner, with who wrote and what, as Discord's in-app
//! notifications do; a desktop notification shows only while BACKCORD is
//! behind. A click on the card opens its conversation, as a click on a
//! desktop notification does; its × dismisses it; each goes on its own after
//! [`LASTS`]. Settings → Notifications turns them off, and Focus Mode and
//! Do Not Disturb hold them back as they do the desktop's.

use std::time::Duration;

use backcord_core::chat::Alert;
use iced::{
    Alignment, Element, Length, Padding, Task,
    widget::{Space, button, column, container, row, text},
};

use crate::{
    after,
    app::{App, Message},
    fonts::{BOLD, MEDIUM},
};

/// How long a card shows, the most that show at once, and their width.
pub const LASTS: Duration = Duration::from_secs(6);
const MOST: usize = 3;
const WIDTH: f32 = 320.0;

/// The cards showing, the newest last.
#[derive(Default)]
pub struct Notices {
    cards: Vec<Card>,
    count: u64,
}

struct Card {
    id: u64,
    room: String,
    title: String,
    body: String,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// A card was clicked: its conversation opens.
    Open(u64),
    Dismiss(u64),
    /// Its time is up.
    Gone(u64),
}

impl Notices {
    /// Shows `alert` as a card, the oldest going past [`MOST`]; the task
    /// takes it away after [`LASTS`].
    pub fn show(&mut self, alert: &Alert) -> Task<Message> {
        self.count += 1;
        let id = self.count;
        // A newer message from the same conversation takes its card's place.
        if !alert.room.is_empty() {
            self.cards.retain(|card| card.room != alert.room);
        }
        self.cards.push(Card {
            id,
            room: alert.room.clone(),
            title: alert.title.clone(),
            body: alert.body.clone(),
        });
        if self.cards.len() > MOST {
            self.cards.remove(0);
        }
        after(LASTS, message(Event::Gone(id)))
    }

    /// Shows a card of BACKCORD's own, which a click only dismisses.
    pub fn note(&mut self, title: &str, body: String) -> Task<Message> {
        self.show(&Alert {
            room: String::new(),
            title: title.to_owned(),
            body,
            picture: None,
            call: false,
            mention: false,
            relationship: false,
            friend: None,
            event: false,
            notice: None,
            english_body: false,
        })
    }

    fn take(&mut self, id: u64) -> Option<Card> {
        let at = self.cards.iter().position(|card| card.id == id)?;
        Some(self.cards.remove(at))
    }

    /// Their conversations, oldest first, as tests look for them.
    #[cfg(test)]
    pub fn rooms(&self) -> Vec<&str> {
        self.cards.iter().map(|card| card.room.as_str()).collect()
    }
}

fn message(event: Event) -> Message {
    Message::Shell(crate::shell::Event::Notice(event))
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Open(id) => match app.shell.notices.take(id) {
            Some(card) if card.room.is_empty() => Task::none(),
            Some(card) => app.update(Message::Shell(crate::shell::Event::Heard(
                crate::desktop::Heard::Opened(card.room),
            ))),
            None => Task::none(),
        },
        Event::Dismiss(id) | Event::Gone(id) => {
            app.shell.notices.take(id);
            Task::none()
        }
    }
}

/// The cards, in the window's bottom-right corner, while any show.
pub fn view(app: &App) -> Option<Element<'_, Message>> {
    let cards = &app.shell.notices.cards;
    if cards.is_empty() {
        return None;
    }
    let theme = &app.theme;
    let (ground, hover, ink, soft) = (theme.tooltip, theme.raised, theme.text, theme.secondary);
    let mut stack = column![].spacing(8).width(WIDTH);
    for card in cards {
        let words = column![
            text(card.title.as_str())
                .size(14)
                .font(BOLD)
                .color(ink)
                .wrapping(text::Wrapping::None),
            text(card.body.as_str()).size(13).font(MEDIUM).color(soft),
        ]
        .spacing(2)
        .width(Length::Fill);
        let close = button(text("×").size(16).color(soft))
            .padding([0, 6])
            .style(|_, _| button::Style::default())
            .on_press(message(Event::Dismiss(card.id)));
        let face = row![words, close].spacing(8).align_y(Alignment::Start);
        let card = button(face)
            .padding(12)
            .width(Length::Fill)
            .style(move |_, status| {
                let fill = if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    hover
                } else {
                    ground
                };
                button::Style {
                    background: Some(fill.into()),
                    text_color: ink,
                    border: iced::Border {
                        radius: 8.0.into(),
                        ..iced::Border::default()
                    },
                    shadow: crate::style::raised_shadow(),
                    ..button::Style::default()
                }
            })
            .on_press(message(Event::Open(card.id)));
        stack = stack.push(crate::web_video::cover(card));
    }
    Some(
        column![
            Space::new().height(Length::Fill),
            container(stack)
                .width(Length::Fill)
                .align_x(Alignment::End)
                .padding(Padding {
                    right: 16.0,
                    bottom: 16.0,
                    ..Padding::ZERO
                }),
        ]
        .into(),
    )
}
