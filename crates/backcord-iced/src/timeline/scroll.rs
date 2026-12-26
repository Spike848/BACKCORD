//! Where the timeline is scrolled to, and keeping it there: rows measured
//! as they're built, the row someone reads kept in place, the end, a row
//! jumped to.

use std::sync::Arc;

use backcord_core::{
    application::Action,
    chat::{ChatMessage, Delivery},
};
use iced::{
    Task,
    widget::{operation, scrollable::AbsoluteOffset},
};

use crate::app::{App, Message, key};

use super::{DATE_PILL, Event, JUMP_LIT, TIMELINE, Timeline, top_space};

/// Heights the timeline's rows found at their last layout, which the
/// layout already made room for (`Rows::measured`): the rows keep them.
/// Taken in before each message, so the view built next places rows
/// where they were drawn.
pub fn take_found(app: &mut App) {
    let found = std::mem::take(&mut *app.timeline.found.borrow_mut());
    if found.is_empty() {
        return;
    }
    let (first, last) = app.timeline.in_view(crate::sync::MARGIN);
    let mut changed = false;
    for (row, height) in found {
        if let Some(index) =
            (first..last).find(|&index| key(&app.timeline.messages[index].item) == row)
            && (app.timeline.heights[index] - height).abs() > 0.5
        {
            app.timeline.heights[index] = height;
            changed = true;
        }
    }
    if changed {
        app.place_rows();
    }
}

/// A list whose rows fit, as its window grew, reports nothing: it kept the
/// height and the place it had, so rows past the old view stayed blank, and
/// new messages unread at an end no scrolling could reach. Its last layout
/// says it instead.
pub fn take_fit(app: &mut App) -> Task<Message> {
    let laid = app.timeline.floor.get();
    if laid <= 0.0 || app.timeline.messages.is_empty() || app.timeline.total_height() > laid {
        return Task::none();
    }
    app.timeline.height = laid;
    app.timeline.from_end = 0.0;
    if std::mem::replace(&mut app.timeline.at_end, true) {
        return Task::none();
    }
    app.report()
}

/// The rows built in and below the view of someone reading earlier
/// ones report the heights they took: the rows keep them, and the view
/// stays on what's read ([`timeline::scroll::keep_reading`]).
pub fn measured(app: &mut App, heights: Vec<(u64, f32)>) -> Task<Message> {
    let (first, last) = app.timeline.in_view(crate::sync::MARGIN);
    let reading = reading(app);
    let mut changed = false;
    for (row, height) in heights {
        let Some(index) =
            (first..last).find(|&index| key(&app.timeline.messages[index].item) == row)
        else {
            continue;
        };
        if (app.timeline.heights[index] - height).abs() <= 0.5 {
            continue;
        }
        app.timeline.heights[index] = height;
        changed = true;
    }
    if !changed {
        return Task::none();
    }
    app.place_rows();
    Task::batch([keep_reading(app, reading), app.report()])
}

/// While someone reads earlier messages, the row at the view's top (the
/// one just jumped to, while it's in view: [`Timeline::anchor_row`]) and
/// how far past its message's top the view starts (less than nothing in
/// the space over it); at the end, none (the scrollable, anchored to the
/// bottom, follows the end).
pub fn reading(app: &App) -> Option<(String, f32)> {
    if app.timeline.at_end {
        return None;
    }
    place_read(app)
}

/// As [`reading`], at the end too: a window of older messages ends where
/// its next page goes, and what's read at its foot stays as that comes.
pub fn place_read(app: &App) -> Option<(String, f32)> {
    if app.timeline.messages.is_empty() {
        return None;
    }
    let (index, top) = app.timeline.anchor_row();
    Some((
        app.timeline.messages[index].item.clone(),
        top - message_top(&app.timeline, index),
    ))
}

/// What [`reading`] found, by a message still there among `now`: once the one
/// read is deleted, the next one below it that stays, which is kept where it
/// is instead.
pub fn still_there(
    app: &App,
    reading: Option<(String, f32)>,
    now: &[Arc<ChatMessage>],
) -> Option<(String, f32)> {
    let timeline = &app.timeline;
    staying(&timeline.messages, reading, now, |index| {
        message_top(timeline, index)
    })
}

/// [`still_there`] in any list of `old` messages, each starting at `top`.
pub fn staying(
    old: &[Arc<ChatMessage>],
    reading: Option<(String, f32)>,
    now: &[Arc<ChatMessage>],
    top: impl Fn(usize) -> f32,
) -> Option<(String, f32)> {
    let (item, into) = reading?;
    let stays = |item: &str| now.iter().any(|message| message.item == item);
    if stays(&item) {
        return Some((item, into));
    }
    let index = old.iter().position(|message| message.item == item)?;
    let next = (index + 1..old.len()).find(|&next| stays(&old[next].item))?;
    Some((old[next].item.clone(), top(index) + into - top(next)))
}

/// Where row `index`'s message starts among the rows, under what's over it
/// in its row: the history's edge, a date, the space above a group. Those
/// come and go as earlier history comes above, and the message itself is
/// what stays put.
fn message_top(timeline: &Timeline, index: usize) -> f32 {
    timeline.tops[index] + over_message(timeline, index)
}

/// The height over row `index`'s message in its row.
pub(super) fn over_message(timeline: &Timeline, index: usize) -> f32 {
    let edge = if index == 0 { timeline.edge_laid } else { 0.0 };
    edge + timeline.looks.get(index).map_or(0.0, top_space)
}

/// Puts the row [`timeline::scroll::reading`] found back where it was in the view,
/// whatever came, went or changed height above or below it, as Discord
/// keeps what's read in place. The scrollable is moved by the difference
/// rather than to a place, so moves asked for before it reported where
/// it is add up.
pub fn keep_reading(app: &mut App, reading: Option<(String, f32)>) -> Task<Message> {
    // The rows' heights were just worked out with the edge as it is now.
    app.timeline.edge_laid = app.timeline.edge.height();
    let Some((item, into)) = reading else {
        return Task::none();
    };
    let Some(index) = app
        .timeline
        .messages
        .iter()
        .position(|message| message.item == item)
    else {
        return Task::none();
    };
    let top = (message_top(&app.timeline, index) + into).max(0.0);
    let from_end = (app.timeline.total_height() - app.timeline.height - top).max(0.0);
    let by = from_end - app.timeline.from_end;
    if by.abs() <= 0.5 {
        return Task::none();
    }
    app.timeline.from_end = from_end;
    operation::scroll_by(TIMELINE, AbsoluteOffset { x: 0.0, y: by })
}

/// How many conversations' places are kept, and for how long: someone back
/// much later starts at the newest message.
const PLACES: usize = 50;
const PLACE_KEPT: std::time::Duration = std::time::Duration::from_secs(30 * 60);

/// Where the conversations left were read, while BACKCORD runs.
#[derive(Default)]
pub struct Places {
    /// By conversation, the oldest left first: the row read and how far
    /// into it ([`reading`]), and when it was left.
    left: Vec<(String, (String, f32), std::time::Instant)>,
    /// The place in the conversation just opened, until its messages come.
    back: Option<(String, f32)>,
}

impl Places {
    /// `from` is left at `place` (none at its end), and `to` opens.
    fn moved(&mut self, from: Option<String>, place: Option<(String, f32)>, to: Option<&str>) {
        if let Some(from) = from {
            // One left before its place was gone back to keeps it.
            let place = self.back.take().or(place);
            self.left.retain(|(room, ..)| *room != from);
            if let Some(place) = place {
                if self.left.len() >= PLACES {
                    self.left.remove(0);
                }
                self.left.push((from, place, std::time::Instant::now()));
            }
        }
        self.back = to.and_then(|to| {
            self.left
                .iter()
                .find(|(room, _, at)| room == to && at.elapsed() < PLACE_KEPT)
                .map(|(_, place, _)| place.clone())
        });
    }
}

/// Another conversation opens: where the one left was read is kept, before
/// its rows go.
pub fn moved_room(app: &mut App) {
    let place = reading(app);
    let from = app.selected.clone();
    let to = app.client.state().selected.clone();
    app.timeline.places.moved(from, place, to.as_deref());
}

/// Goes back to where the conversation just opened was read, once its
/// messages are there: unless it has new ones, whose divider shows, or it
/// opened on a message. One whose message isn't loaded stays at the end.
pub fn return_to_place(app: &mut App) -> Task<Message> {
    let state = app.client.state();
    if app.timeline.places.back.is_none() || !state.room_ready || app.timeline.messages.is_empty() {
        return Task::none();
    }
    let place = app.timeline.places.back.take();
    if state.first_unread.is_some() || state.jump.is_some() || state.detached {
        return Task::none();
    }
    let back = keep_reading(app, place);
    app.timeline.at_end = app.timeline.from_end <= 2.0;
    back
}

/// The view moved from `top`: away from the end, the date of the message
/// at its top shows over it until it's been still a moment
/// (`timeline::view::date_pill`). One timer at a time takes it away.
pub fn date_pill(app: &mut App, top: f32) -> Task<Message> {
    let timeline = &mut app.timeline;
    if timeline.at_end {
        timeline.scrolled_at = None;
        return Task::none();
    }
    if (timeline.view_top() - top).abs() <= 1.0 {
        return Task::none();
    }
    timeline.scrolled_at = Some(std::time::Instant::now());
    if timeline.pill_due {
        return Task::none();
    }
    timeline.pill_due = true;
    crate::after(DATE_PILL, Message::Timeline(Event::PillFaded))
}

/// The date pill's timer came: it goes once the view's been still for
/// [`DATE_PILL`], else it waits out the rest.
pub fn pill_faded(app: &mut App) -> Task<Message> {
    let timeline = &mut app.timeline;
    timeline.pill_due = false;
    let Some(at) = timeline.scrolled_at else {
        return Task::none();
    };
    let left = DATE_PILL.saturating_sub(at.elapsed());
    if left.is_zero() {
        timeline.scrolled_at = None;
        return Task::none();
    }
    timeline.pill_due = true;
    crate::after(left, Message::Timeline(Event::PillFaded))
}

/// Goes to the newest message.
pub fn go_to_end(app: &mut App) -> Task<Message> {
    app.timeline.from_end = 0.0;
    app.timeline.at_end = true;
    operation::scroll_to(
        TIMELINE,
        AbsoluteOffset {
            x: None,
            y: Some(0.0),
        },
    )
}

/// Back to the newest message, as Jump to present and Escape do: from a
/// window of older messages once they've replaced it, else at once. Nothing
/// moves when they're in view.
pub fn to_present(app: &mut App) -> Task<Message> {
    app.timeline.forget_origins();
    if app.client.state().detached {
        app.timeline.latest_due = true;
        app.client.dispatch(Action::JumpToPresent);
        return app.sync();
    }
    if app.timeline.at_end {
        return Task::none();
    }
    let end = go_to_end(app);
    Task::batch([end, app.report()])
}

/// Whether the newest of `new` was just sent from here, in place of `old`:
/// a GIF, a sticker, a voice message or a poll too, which don't go through
/// the composer's Enter. One sent from another device is there already as
/// it comes.
pub fn sent_here(old: &[Arc<ChatMessage>], new: &[Arc<ChatMessage>]) -> bool {
    new.last().is_some_and(|last| {
        last.own
            && !matches!(last.delivery, Delivery::Sent | Delivery::Failed)
            && !old.iter().rev().any(|before| before.id == last.id)
    })
}

/// Brings row `index` into view: its top at the view's top, or a third
/// of the way down.
pub fn scroll_to_row(app: &mut App, index: usize, third: bool) -> Task<Message> {
    let lead = if third {
        app.timeline.height / 3.0
    } else {
        0.0
    };
    let top = app.timeline.tops[index] - lead;
    app.timeline.from_end = (app.timeline.total_height() - app.timeline.height - top).max(0.0);
    app.timeline.at_end = app.timeline.from_end <= 2.0;
    operation::scroll_to(
        TIMELINE,
        AbsoluteOffset {
            x: None,
            y: Some(app.timeline.from_end),
        },
    )
}

/// Where the core asked the timeline to go, once it has the message:
/// a jump (tinted a moment) or the first unread message.
pub fn follow_jumps(app: &mut App) -> Task<Message> {
    let state = app.client.state();
    let jump = state.jump.clone();
    let unread_jump = state.unread_jump;
    let mut tasks = Vec::new();
    // A room opening counts its jumps anew: the same message again is a new
    // jump.
    if jump.is_none() {
        app.timeline.jumped = None;
    }
    if jump != app.timeline.jumped
        && let Some((item, _)) = &jump
        && let Some(index) = app
            .timeline
            .messages
            .iter()
            .position(|message| &message.item == item)
    {
        app.timeline.jumped.clone_from(&jump);
        app.timeline.jump_lit = Some(item.clone());
        let count = jump.as_ref().map_or(0, |(_, count)| *count);
        // A jump of another kind (a pin, a search result) lets the way back
        // to a reply go.
        if app
            .timeline
            .came_from
            .last()
            .is_some_and(|(_, to)| to != item)
        {
            app.timeline.forget_origins();
        }
        tasks.push(scroll_to_row(app, index, true));
        tasks.push(crate::after(
            JUMP_LIT,
            Message::Timeline(Event::JumpFaded(item.clone(), count)),
        ));
    }
    if unread_jump != app.timeline.unread_jumped
        && let Some(index) = app.timeline.unread_index(app.client.state())
    {
        app.timeline.unread_jumped = unread_jump;
        tasks.push(scroll_to_row(app, index, false));
    }
    Task::batch(tasks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::{Clock, EDGE, Marks, body_of, row_height, row_looks};

    /// A timeline of `messages` under the Earlier messages line.
    fn laid(messages: Vec<Arc<ChatMessage>>) -> Timeline {
        let mut timeline = Timeline::new(400.0, 800.0);
        timeline.looks = row_looks(
            &messages,
            Marks::default(),
            Clock::default(),
            |_| None,
            |index| Arc::new(body_of(&messages[index], 0, 0, 0, |_| false)),
            |_| None,
        );
        timeline.heights = messages
            .iter()
            .zip(&timeline.looks)
            .enumerate()
            .map(|(index, (message, look))| {
                row_height(
                    message,
                    look,
                    800.0,
                    if index == 0 { EDGE } else { 0.0 },
                    false,
                )
            })
            .collect();
        for height in &timeline.heights {
            let top = timeline.tops.last().copied().unwrap_or_default();
            timeline.tops.push(top + height);
        }
        timeline.messages = Arc::new(messages);
        timeline.edge_laid = EDGE;
        timeline
    }

    #[test]
    fn a_conversation_left_scrolled_up_is_gone_back_to() {
        let mut places = Places::default();
        let read = Some(("m".to_owned(), 12.0));
        places.moved(Some("a".into()), read.clone(), Some("b"));
        assert_eq!(places.back, None, "b was never left");
        places.moved(Some("b".into()), None, Some("a"));
        assert_eq!(places.back, read);
        // Left again before its messages came, it's kept.
        places.moved(Some("a".into()), None, Some("b"));
        places.moved(Some("b".into()), None, Some("a"));
        assert_eq!(places.back.take(), read);
        // Left at its end, it opens there.
        places.moved(Some("a".into()), None, Some("b"));
        places.moved(Some("b".into()), None, Some("a"));
        assert_eq!(places.back, None);
    }

    #[test]
    fn only_a_message_just_sent_from_here_brings_the_view_to_the_end() {
        let message = |id: &str, own, delivery| {
            Arc::new(ChatMessage {
                id: id.into(),
                own,
                delivery,
                ..Default::default()
            })
        };
        let old = [message("a", false, Delivery::Sent)];
        let with = |last: Arc<ChatMessage>| [old[0].clone(), last];
        let sending = with(message("b", true, Delivery::Sending));
        assert!(sent_here(&old, &sending));
        assert!(!sent_here(&sending, &sending), "there already");
        // Someone else's, and one from another device.
        assert!(!sent_here(&old, &with(message("b", false, Delivery::Sent))));
        assert!(!sent_here(&old, &with(message("b", true, Delivery::Sent))));
        assert!(!sent_here(&old, &old));
        assert!(!sent_here(&old, &[]));
    }

    #[test]
    fn the_message_jumped_to_stays_put_while_in_view() {
        let message = |at: u64| {
            Arc::new(ChatMessage {
                item: at.to_string(),
                sender: "ann".into(),
                body: "hello".into(),
                timestamp: 1_700_000_000 + at,
                ..Default::default()
            })
        };
        let mut timeline = laid((0..100).map(message).collect());
        timeline.at_end = false;
        timeline.from_end = 1000.0;
        let (top, _) = timeline.top_row();
        assert_eq!(timeline.anchor_row().0, top);
        timeline.jump_lit = Some((top + 3).to_string());
        assert_eq!(timeline.anchor_row().0, top + 3);
        timeline.jump_lit = Some("0".into());
        assert_eq!(timeline.anchor_row().0, top, "out of view");
    }

    #[test]
    fn a_message_is_found_under_the_edge_and_date_it_loses_to_earlier_ones() {
        let message = |item: &str, timestamp| {
            Arc::new(ChatMessage {
                item: item.into(),
                sender: "ann".into(),
                body: "hello".into(),
                timestamp,
                ..Default::default()
            })
        };
        let (older, first) = (message("a", 1_700_000_000), message("b", 1_700_000_060));
        let before = laid(vec![first.clone()]);
        let after = laid(vec![older, first]);
        // First, it has the edge, its day and its group's space over it;
        // then it goes on the group of the one before.
        assert!(before.looks[0].day.is_some() && after.looks[1].day.is_none());
        assert_eq!(message_top(&before, 0), EDGE + top_space(&before.looks[0]));
        assert_eq!(
            message_top(&after, 1),
            after.tops[1] + top_space(&after.looks[1])
        );
    }
}
