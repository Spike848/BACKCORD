//! In-app notifications: while BACKCORD is in front on another
//! conversation, a message that notifies shows as a card in the window's
//! bottom-right corner, with who wrote and what, as Discord's in-app
//! notifications do; a desktop notification shows only while BACKCORD is
//! behind. A click on the card opens its conversation, as a click on a
//! desktop notification does; its × dismisses it; each goes on its own after
//! six seconds, or as long as chosen, which a thin line at its foot counts
//! down; under the pointer none goes, and their time stands still. One goes
//! too once its conversation is in front, however it was opened. A new one slides in from the window's edge, and one let go of
//! slides back out (`widgets::motion::arrive`), those over it sliding to
//! their new places (`motion::follow`). Settings → Notifications
//! turns them off, and Focus Mode and Do Not Disturb hold them back as they
//! do the desktop's.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use backcord_core::chat::{Alert, Picture};
use iced::{
    Alignment, Element, Length, Padding, Task,
    widget::{Space, button, column, container, mouse_area, row, text},
};

use crate::{
    after,
    app::{App, Message},
    fonts::{BOLD, MEDIUM},
    settings::inbox_to_do_page::InboxToDo,
    widgets::press::ByKeys as _,
};

/// A card's picture's width, and the tallest its words are: three lines, a
/// message's start.
const FACE: f32 = 36.0;
const WORDS: f32 = 51.0;

/// How long a card shows unless chosen otherwise (`access::notice_time`),
/// the most that show at once, and their width.
#[cfg(test)]
pub const LASTS: Duration = Duration::from_secs(6);
const MOST: usize = 3;
const WIDTH: f32 = 320.0;

/// The cards showing, the newest last.
#[derive(Default)]
pub struct Notices {
    cards: Vec<Card>,
    count: u64,
    /// Since when the pointer is over them, their time standing still.
    held: Option<Instant>,
}

struct Card {
    id: u64,
    room: String,
    title: String,
    body: String,
    /// Its author's picture, where BACKCORD had it.
    picture: Option<Arc<Picture>>,
    /// It tells of something other than a message, which its conversation
    /// in front doesn't show.
    other: bool,
    /// The list of the inbox's To do it tells of, which it opens.
    to_do: Option<InboxToDo>,
    /// When it came: it slides in from then.
    since: std::time::Instant,
    /// When it was let go of, while it slides out.
    left: Option<std::time::Instant>,
    /// When its time is up, and how long it had; none until it's closed.
    ends: Option<(Instant, Duration)>,
    /// Where it's drawn, to slide from as those under it come and go.
    placed: std::cell::Cell<backcord_iced_kit::widgets::motion::Placed>,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// A card was clicked: its conversation opens.
    Open(u64),
    Dismiss(u64),
    /// Its time is up.
    Gone(u64),
    /// The pointer came over the cards, or left them.
    Hold(bool),
    /// It has slid out.
    Out(u64),
}

impl Notices {
    /// Shows `alert` as a card, the oldest going past [`MOST`]; the task
    /// takes it away when its time is up.
    pub fn show(&mut self, alert: &Alert) -> Task<Message> {
        self.count += 1;
        let id = self.count;
        // A newer message from the same conversation takes its card's place.
        if !alert.room.is_empty() {
            self.cards.retain(|card| card.room != alert.room);
        }
        // Gone from under the pointer, they never said it left.
        if self.cards.iter().all(|card| card.left.is_some()) {
            self.held = None;
        }
        let lasts = crate::access::notice_time();
        let now = Instant::now();
        self.cards.push(Card {
            id,
            room: alert.room.clone(),
            title: alert.title.clone(),
            body: alert.body.clone(),
            picture: alert.picture.clone(),
            other: alert.notice.is_some() || alert.event,
            to_do: None,
            since: backcord_iced_kit::widgets::motion::moment(),
            left: None,
            // Come while the rest are held, it has all its time once let go.
            ends: lasts.map(|lasts| (self.held.unwrap_or(now) + lasts, lasts)),
            placed: std::cell::Cell::default(),
        });
        if self.cards.len() > MOST {
            // One on its way out first, else the oldest.
            let leaving = self.cards.iter().position(|card| card.left.is_some());
            self.cards.remove(leaving.unwrap_or(0));
        }
        lasts.map_or_else(Task::none, |lasts| after(lasts, message(Event::Gone(id))))
    }

    /// The pointer came over the cards (`on`), or left them: each then has
    /// the time it had left as it came.
    fn hold(&mut self, on: bool) -> Task<Message> {
        let now = Instant::now();
        if on {
            self.held.get_or_insert(now);
            return Task::none();
        }
        let Some(since) = self.held.take() else {
            return Task::none();
        };
        let held = now.saturating_duration_since(since);
        Task::batch(self.cards.iter_mut().filter_map(|card| {
            let (ends, _) = card.ends.as_mut().filter(|_| card.left.is_none())?;
            *ends += held;
            let left = ends.saturating_duration_since(now);
            Some(after(left, message(Event::Gone(card.id))))
        }))
    }

    /// Whether a card's time is up: not while they're held, nor before a
    /// time put off by it.
    fn over(&self, id: u64) -> bool {
        let now = Instant::now();
        self.held.is_none()
            && self
                .cards
                .iter()
                .any(|card| card.id == id && card.ends.is_none_or(|(ends, _)| ends <= now))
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

    /// Tells that something went to `list` of the inbox's To do, in place of
    /// what was told of it before: a card that opens the list.
    pub fn added(&mut self, list: InboxToDo, name: String) -> Task<Message> {
        self.cards.retain(|card| card.to_do.is_none());
        let shown = self.note(backcord_iced_kit::i18n::tr("Added to To do"), name);
        if let Some(card) = self.cards.last_mut() {
            card.to_do = Some(list);
        }
        shown
    }

    /// The list of To do that the card `id` opens.
    fn to_do(&self, id: u64) -> Option<InboxToDo> {
        self.cards
            .iter()
            .find(|card| card.id == id && card.left.is_none())
            .and_then(|card| card.to_do)
    }

    /// The inbox's To do shows: the card that tells of it slides out.
    pub fn hide_to_do_card(&mut self) -> Task<Message> {
        let card = self
            .cards
            .iter()
            .find(|card| card.left.is_none() && card.to_do.is_some())
            .map(|card| card.id);
        card.and_then(|id| self.take(id))
            .map_or_else(Task::none, |(_, out)| out)
    }

    /// Whether one tells of To do, for tests.
    #[cfg(test)]
    pub fn tells_to_do(&self) -> bool {
        self.cards
            .iter()
            .any(|card| card.left.is_none() && card.to_do.is_some())
    }

    /// Lets go of a card: its conversation, unless it was already let go
    /// of. It slides out first, [`Event::Out`] taking it away after.
    fn take(&mut self, id: u64) -> Option<(String, Task<Message>)> {
        let at = self
            .cards
            .iter()
            .position(|card| card.id == id && card.left.is_none())?;
        let out = backcord_iced_kit::widgets::motion::Kind::Popup
            .timing()
            .close;
        if out.is_zero() {
            return Some((self.cards.remove(at).room, Task::none()));
        }
        let card = &mut self.cards[at];
        card.left = Some(backcord_iced_kit::widgets::motion::moment());
        Some((
            card.room.clone(),
            after(out + Duration::from_millis(100), message(Event::Out(id))),
        ))
    }

    /// The conversation `room` is in front: its card, of a message read there
    /// now, slides out.
    pub fn seen(&mut self, room: &str) -> Task<Message> {
        let Some(id) = self
            .cards
            .iter()
            .find(|card| card.left.is_none() && !card.other && card.room == room)
            .map(|card| card.id)
        else {
            return Task::none();
        };
        self.take(id).map_or_else(Task::none, |(_, out)| out)
    }

    /// What `room`'s card tells of is over: it slides out, whatever it is.
    pub fn gone(&mut self, room: &str) -> Task<Message> {
        let card = self
            .cards
            .iter()
            .find(|card| card.left.is_none() && card.room == room)
            .map(|card| card.id);
        card.and_then(|id| self.take(id))
            .map_or_else(Task::none, |(_, out)| out)
    }

    /// All of them go at once, as App Lock shuts.
    pub fn clear(&mut self) {
        self.cards.clear();
        self.held = None;
    }

    /// Their conversations, oldest first, as tests look for them.
    #[cfg(test)]
    pub fn rooms(&self) -> Vec<&str> {
        self.cards
            .iter()
            .filter(|card| card.left.is_none())
            .map(|card| card.room.as_str())
            .collect()
    }
}

/// The most words of a notification read aloud, and how soon after one the
/// next is: those between are only shown, so a busy conversation doesn't
/// talk on for minutes.
const SPOKEN: usize = 40;
pub const SPEAKS_AGAIN: Duration = Duration::from_secs(5);

/// What's read aloud of `alert`: who and what, without links.
pub fn spoken(alert: &Alert) -> String {
    let words: Vec<String> = [alert.title.as_str(), ".", alert.body.as_str()]
        .into_iter()
        .flat_map(str::split_whitespace)
        .filter(|word| !word.contains("://"))
        .take(SPOKEN)
        .map(|word| word.chars().filter(|letter| !letter.is_control()).collect())
        .collect();
    words.join(" ")
}

fn message(event: Event) -> Message {
    Message::Shell(crate::shell::Event::Notice(event))
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    // Its list opens, and it goes as that shows.
    if let Event::Open(id) = event
        && let Some(list) = app.shell.notices.to_do(id)
    {
        return crate::inbox_to_do::open(app, list);
    }
    match event {
        Event::Open(id) => match app.shell.notices.take(id) {
            Some((room, out)) if room.is_empty() => out,
            Some((room, out)) => Task::batch([
                out,
                app.update(Message::Shell(crate::shell::Event::Heard(
                    crate::desktop::Heard::Opened(room),
                ))),
            ]),
            None => Task::none(),
        },
        Event::Hold(on) => app.shell.notices.hold(on),
        Event::Gone(id) if !app.shell.notices.over(id) => Task::none(),
        Event::Dismiss(id) | Event::Gone(id) => app
            .shell
            .notices
            .take(id)
            .map_or_else(Task::none, |(_, out)| out),
        Event::Out(id) => {
            app.shell.notices.cards.retain(|card| card.id != id);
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
    let ctx = app.ctx();
    let pixels = (FACE * ctx.scale).round() as u32;
    let (ground, hover, ink, soft) = (theme.tooltip, theme.hover, theme.text, theme.secondary);
    let mut stack = column![].spacing(8).width(WIDTH);
    for card in cards {
        let (since, left, placed) = (card.since, card.left, &card.placed);
        let words = column![
            crate::elide::elide(card.title.as_str())
                .size(14)
                .font(BOLD)
                .color(ink),
            container(
                text(card.body.as_str())
                    .size(13)
                    .font(MEDIUM)
                    .color(soft)
                    .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
            )
            .max_height(WORDS)
            .clip(true),
        ]
        .spacing(2)
        .width(Length::Fill);
        let close = button(text("×").size(16))
            .padding([0, 6])
            .style(move |_, status| button::Style {
                text_color: if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    ink
                } else {
                    soft
                },
                ..button::Style::default()
            })
            .on_press(message(Event::Dismiss(card.id)))
            .by_keys(backcord_iced_kit::i18n::tr("Dismiss"), ink);
        let mut face = row![].spacing(8).align_y(Alignment::Start);
        if let Some(picture) = card
            .picture
            .as_ref()
            .and_then(|picture| ctx.fit(picture, pixels, pixels, true))
        {
            face = face.push(
                container(crate::widgets::Pic::square(picture, FACE).radius(FACE / 2.0))
                    .padding(Padding::ZERO.right(4)),
            );
        }
        let open = card.to_do.map(|_| -> Element<'_, Message> {
            crate::controls::action(
                theme,
                backcord_iced_kit::i18n::tr("Open"),
                crate::controls::Kind::Ghost,
                Some(message(Event::Open(card.id))),
            )
            .into()
        });
        if open.is_some() {
            face = face.align_y(Alignment::Center);
        }
        let face = face.push(words).push(open).push(close);
        let face = column![face]
            .push(time_left(card, app.shell.notices.held, theme.accent))
            .spacing(8);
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
            .on_press(message(Event::Open(card.id)))
            .by_keys(card.title.as_str(), ink);
        let card = backcord_iced_kit::widgets::motion::arrive(
            crate::web_video::cover(card),
            since,
            left,
            WIDTH + 16.0,
        );
        stack = stack.push(backcord_iced_kit::widgets::motion::follow(card, placed));
    }
    Some(
        column![
            Space::new().height(Length::Fill),
            container(
                mouse_area(stack)
                    .on_enter(message(Event::Hold(true)))
                    .on_exit(message(Event::Hold(false)))
            )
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

/// How often the line that counts a card's time down is drawn.
const COUNTED: Duration = Duration::from_millis(50);

/// The line at `card`'s foot, as much of it as the card has time left, still
/// while the cards are `held`. None for one that stays, nor with Reduce
/// motion.
fn time_left<'a>(
    card: &Card,
    held: Option<Instant>,
    ink: iced::Color,
) -> Option<Element<'a, Message>> {
    use crate::widgets::parts;
    use iced::advanced::renderer::Quad;
    use iced_wgpu::swap::Shape;
    use std::rc::Rc;
    let (ends, lasts) = card.ends?;
    if backcord_iced_kit::widgets::motion::reduce_motion() {
        return None;
    }
    let every = if held.is_some() || card.left.is_some() {
        Duration::from_secs(1)
    } else {
        COUNTED
    };
    let at = card.left.or(held);
    Some(
        crate::widgets::part_gauge(every, move |bounds| -> parts::Paint {
            Rc::new(move |now| {
                let line = Quad {
                    bounds: iced::Rectangle {
                        width: bounds.width * share_left(ends, lasts, at.unwrap_or(now)),
                        ..bounds
                    },
                    border: iced::Border::default().rounded(1),
                    ..Quad::default()
                };
                parts::Painted {
                    shapes: vec![Shape::Quad(line, ink.into())],
                    due: Some(crate::widgets::gauge_due(now, every)),
                }
            })
        })
        .height(2)
        .into(),
    )
}

/// How much of the time a card `lasts` is left at `now`, from 1 to 0.
fn share_left(ends: Instant, lasts: Duration, now: Instant) -> f32 {
    let left = ends.saturating_duration_since(now).as_secs_f32();
    (left / lasts.as_secs_f32().max(f32::EPSILON)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_under_the_pointer_stays_and_then_has_the_time_it_had() {
        let mut notices = Notices::default();
        let _ = notices.note("Title", "Words".to_owned());
        let id = notices.cards[0].id;
        let (ends, lasts) = notices.cards[0].ends.expect("a time");
        assert!(!notices.over(id), "not yet");
        let _ = notices.hold(true);
        // Held for its whole time and more.
        let long = lasts + Duration::from_secs(1);
        let earlier = |at: Instant| at.checked_sub(long).expect("a time since the start");
        notices.held = notices.held.map(earlier);
        notices.cards[0].ends = Some((earlier(ends), lasts));
        assert!(!notices.over(id), "its time is past, but it's held");
        let _ = notices.hold(false);
        let (after, _) = notices.cards[0].ends.expect("a time");
        assert!(after >= ends, "it has the time it had");
        assert!(!notices.over(id));
        assert!(notices.held.is_none());
    }

    /// The line shortens at every frame with nothing else drawn, and stays as
    /// it is while the pointer holds the cards.
    #[test]
    fn a_cards_time_runs_out_with_no_whole_frame() {
        use crate::widgets::parts::rehearsal::Rehearsal;
        use iced::{Size, window::RedrawRequest};
        let mut notices = Notices::default();
        let _ = notices.note("Title", "Words".to_owned());
        let card = &notices.cards[0];
        let size = Size::new(300.0, 2.0);
        let mut window = Rehearsal::default();
        let line = time_left(card, None, iced::Color::WHITE).expect("a line");
        let drawn = window.draws(line, size, None);
        assert_eq!(drawn.whole, RedrawRequest::Wait);
        for frame in 1..=3 {
            let now = drawn.now + Duration::from_millis(100) * frame;
            let (new, next) = window.frame(now).expect("no whole frame");
            assert_eq!(new.len(), 1, "shorter");
            assert_eq!(next, Some(now), "again at the next frame");
        }
        let held = time_left(card, Some(drawn.now), iced::Color::WHITE).expect("a line");
        let drawn = window.draws(held, size, None);
        assert_eq!(drawn.whole, RedrawRequest::Wait);
        let due = drawn.parts.expect("a look each second");
        assert!(due >= drawn.now + Duration::from_secs(1));
        assert!(window.frame(due).expect("no whole frame").0.is_empty());
    }

    #[test]
    fn a_card_goes_once_its_conversation_is_in_front() {
        let mut notices = Notices::default();
        let alert = |room: &str, notice| Alert {
            room: room.to_owned(),
            title: "Riley".to_owned(),
            body: "Coming?".to_owned(),
            picture: None,
            call: false,
            mention: false,
            relationship: false,
            friend: None,
            event: false,
            notice,
            english_body: false,
        };
        let _ = notices.show(&alert("riley", None));
        let _ = notices.show(&alert(
            "games",
            Some(backcord_core::chat::OwnNotice::Status),
        ));
        let _ = notices.seen("elsewhere");
        assert_eq!(notices.rooms(), ["riley", "games"]);
        let _ = notices.seen("riley");
        assert_eq!(notices.rooms(), ["games"]);
        let _ = notices.seen("games");
        assert_eq!(
            notices.rooms(),
            ["games"],
            "the conversation doesn't show it"
        );
        notices.clear();
        assert!(notices.rooms().is_empty());
    }

    #[test]
    fn the_line_shortens_to_nothing() {
        let now = Instant::now();
        let lasts = Duration::from_secs(4);
        assert_eq!(share_left(now + lasts, lasts, now), 1.0);
        let half = share_left(now + lasts, lasts, now + lasts / 2);
        assert!((half - 0.5).abs() < 1e-3);
        assert_eq!(share_left(now, lasts, now + lasts), 0.0);
    }
}
