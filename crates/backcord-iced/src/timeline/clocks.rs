//! The times the timeline shows, moved on as they turn: each minute while
//! something shows one, each midnight for the messages' days.

use std::time::Duration;

use backcord_core::chat::ChatMessage;
use iced::Task;

use crate::app::{App, Message};

/// The timers of the clocks on screen: one to the next minute while
/// something shows minutes (an open poll,
/// the Activity panel's cards, Active Now, the account's game), one to the
/// next midnight while a timeline shows; and what of the first the lists
/// worked out as they were made.
#[derive(Default)]
pub struct Clocks {
    pub minute_armed: bool,
    pub day_armed: bool,
    /// A loaded poll counts down.
    pub polls: bool,
    /// A loaded message says how long from now a time is (`<t:…:R>`).
    pub relative: bool,
}

/// Whether a message's text, or its embeds', says how long from now a
/// time is, which reads again each minute.
pub fn relative_time(message: &ChatMessage) -> bool {
    let relative = |mentions: &[backcord_core::mention::Mentioned]| {
        mentions.iter().any(|mention| {
            matches!(
                mention.target,
                backcord_core::mention::Target::Time { style: 'R', .. }
            )
        })
    };
    relative(&message.mentions)
        || message.embeds.iter().any(|embed| {
            relative(&embed.title_mentions)
                || relative(&embed.description_mentions)
                || embed.fields.iter().any(|field| {
                    relative(&field.name_mentions) || relative(&field.value_mentions)
                })
        })
        || message.cards.iter().flat_map(|card| &card.rows).any(|row| {
            matches!(row, backcord_core::chat::CardRow::Text { mentions, .. } if relative(mentions))
        })
}

/// How long until the next whole minute, a little past it.
pub(super) fn to_next_minute() -> Duration {
    let ms = backcord_core::clock::now_ms();
    Duration::from_millis(60_000 - ms % 60_000 + 50)
}

/// How long until the next local midnight, a little past it.
pub(super) fn to_next_midnight() -> Duration {
    let now = chrono::Local::now();
    let tomorrow = now
        .date_naive()
        .succ_opt()
        .and_then(|day| day.and_hms_opt(0, 0, 1));
    tomorrow
        .and_then(|midnight| midnight.and_local_timezone(chrono::Local).earliest())
        .and_then(|midnight| (midnight - now).to_std().ok())
        .unwrap_or(Duration::from_secs(3600))
}

/// The clock message times are shown on: 12-hour, and with seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clock {
    pub twelve_hour: bool,
    pub seconds: bool,
}

impl Clock {
    /// When a message was sent, as its author line says it: the core's own
    /// words for one without a time.
    pub fn sent(self, message: &ChatMessage, now: u64) -> String {
        if message.timestamp == 0 {
            return message.time.clone();
        }
        backcord_iced_kit::i18n::t(backcord_core::clock::sent(
            message.timestamp,
            now,
            self.twelve_hour,
            self.seconds,
        ))
    }
}

/// Whether something on screen shows minutes.
pub(super) fn minutes_shown(app: &App) -> bool {
    app.timeline.clocks.polls
        || app
            .aside
            .as_ref()
            .is_some_and(|aside| crate::polls::open_poll(&aside.messages, app.minute))
        || app.timeline.clocks.relative
        || (crate::panel_windows::members_listed(app) && !app.roster.activity_cards.is_empty())
        || crate::active_now::active_now_minutes(app)
        || crate::status::popover_playing(app)
}

/// Arms the timer to the next minute while something shows minutes,
/// and to the next midnight while a timeline shows: one wake each,
/// no interval running for nothing.
pub fn arm_clocks(app: &mut App) -> Task<Message> {
    let mut tasks = Vec::new();
    if !app.timeline.clocks.minute_armed && minutes_shown(app) {
        app.timeline.clocks.minute_armed = true;
        app.minute = backcord_core::clock::now_ms() / 1000 / 60 * 60;
        tasks.push(crate::after(to_next_minute(), Message::Minute));
    }
    if !app.timeline.clocks.day_armed && !app.timeline.messages.is_empty() {
        app.timeline.clocks.day_armed = true;
        tasks.push(crate::after(to_next_midnight(), Message::Day));
    }
    Task::batch(tasks)
}

/// The minute turned: the clocks that show it move on.
pub fn minute_turned(app: &mut App) -> Task<Message> {
    app.timeline.clocks.minute_armed = false;
    app.minute = backcord_core::clock::now_ms() / 1000 / 60 * 60;
    app.timeline.clocks.polls = crate::polls::open_poll(&app.timeline.messages, app.minute);
    if app.timeline.clocks.relative {
        relay_relative(app);
    }
    crate::members::make_activity_cards(app);
    arm_clocks(app)
}

/// Lays out again the text of the messages that say how long from now a
/// time is, in the timeline and the thread beside, so it reads as it does
/// now. The rows keep their heights.
fn relay_relative(app: &mut App) {
    let rows: Vec<usize> = app
        .timeline
        .messages
        .iter()
        .enumerate()
        .filter(|(_, message)| relative_time(message))
        .map(|(row, _)| row)
        .chain(app.aside.iter().flat_map(|aside| {
            aside
                .messages
                .iter()
                .enumerate()
                .filter(|(_, message)| relative_time(message))
                .map(|(index, _)| super::ASIDE + index)
        }))
        .collect();
    for row in rows {
        let Some(body) = super::body_for(app, row) else {
            continue;
        };
        let look = match row.checked_sub(super::ASIDE) {
            Some(index) => app
                .aside
                .as_mut()
                .and_then(|aside| aside.looks.get_mut(index)),
            None => app.timeline.looks.get_mut(row),
        };
        if let Some(look) = look {
            look.body = std::sync::Arc::new(body);
        }
    }
}

/// The day turned: each message's time is worked out again, so
/// today's read as yesterday's. The rows keep their text and heights.
pub fn day_turned(app: &mut App) -> Task<Message> {
    app.timeline.clocks.day_armed = false;
    let prefs = &app.layout.prefs;
    let clock = Clock {
        twelve_hour: prefs.twelve_hour_clock,
        seconds: prefs.clock_seconds,
    };
    let now = backcord_core::clock::now_ms() / 1000;
    for (look, message) in app
        .timeline
        .looks
        .iter_mut()
        .zip(app.timeline.messages.iter())
    {
        look.time = clock.sent(message, now).into();
    }
    if let Some(aside) = &mut app.aside {
        for (look, message) in aside.looks.iter_mut().zip(aside.messages.iter()) {
            look.time = clock.sent(message, now).into();
        }
    }
    arm_clocks(app)
}
