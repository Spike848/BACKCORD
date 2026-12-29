//! Channel Health, a plug-in (`settings/pages/channel_extras_page.rs`), in a
//! server's menu: which of its text channels nobody writes in any more, and
//! which voice channels were seen in use and when. It asks Discord nothing:
//! the newest messages are those READY and the gateway told of, and voice is
//! what BACKCORD saw while it was open, so it says what can't be known. Worked
//! out as it opens; nothing is noted for it.

use std::collections::BTreeMap;

use backcord_core::{
    application::Action,
    backcord_discord::message::snowflake_ms,
    chat::ChatRoom,
    clock,
    discord::{self, NEWEST_MESSAGES},
};
use backcord_iced_kit::i18n::{t, tf, tr};

use crate::{
    app::App,
    channel_extras::{Line, Panel},
};

/// The days without a message after which a text channel is quiet, and dead.
const QUIET: u64 = 30;
const DEAD: u64 = 90;

/// What a read of the newest messages came to; none while it's asked for.
type Came = Option<Result<serde_json::Value, String>>;

/// Opens it for the server whose id is `guild`, named `title`.
pub fn open(app: &mut App, guild: &str, title: String) {
    app.client.dispatch(Action::ChannelExtrasRead {
        key: format!("{NEWEST_MESSAGES}{guild}"),
        path: String::new(),
    });
    let mut seen = backcord_core::voice_stats::last_days();
    for entry in &app.client.state().voice_log {
        let last = seen.entry(entry.room.clone()).or_default();
        *last = entry.at.max(*last);
    }
    seen.retain(|room, _| is_of(room, guild));
    app.channel_extras.panel = Some(Panel::Health {
        guild: guild.to_owned(),
        title,
        seen,
    });
}

/// Whether the room is a channel of the server whose id is `guild`.
fn is_of(room: &str, guild: &str) -> bool {
    discord::parse_room(room).is_some_and(|(server, _)| server == guild)
}

/// The channels of `guild` it tells of: those this account can open, without
/// their threads.
pub fn channels<'a>(
    rooms: impl Iterator<Item = &'a ChatRoom>,
    guild: &str,
) -> impl Iterator<Item = &'a ChatRoom> {
    rooms.filter(move |room| is_of(&room.id, guild) && room.parent.is_none() && !room.locked)
}

/// How many days before `now` it was, by the calendar here; both in Unix
/// milliseconds.
fn days(then: u64, now: u64) -> u64 {
    let date = |ms: u64| clock::date(ms / 1000);
    match (date(then), date(now)) {
        (Some(then), Some(now)) => u64::try_from((now - then).num_days()).unwrap_or(0),
        _ => 0,
    }
}

/// "3 October 2026 · 12 days ago".
fn when(then: u64, now: u64) -> String {
    let ago = match days(then, now) {
        0 => tr("Today").to_owned(),
        1 => tr("Yesterday").to_owned(),
        days => tf("{} days ago", &[days.to_string()]),
    };
    format!("{} · {ago}", t(clock::day(then / 1000)))
}

/// Its rows for `rooms`: the text channels by their newest message as it
/// `came`, the longest quiet first, then the voice channels by when they were
/// last `seen` in use, by room; `noted` says whether a plug-in notes voice.
pub fn lines<'a>(
    rooms: impl Iterator<Item = &'a ChatRoom>,
    came: Option<&Came>,
    seen: &BTreeMap<String, u64>,
    noted: bool,
    now: u64,
) -> Vec<Line> {
    let newest = match came {
        None | Some(None) => return vec![Line::plain(tr("Loading…"), None)],
        Some(Some(came)) => came.as_ref().ok(),
    };
    // A channel's newest message, and when the channel was made.
    let written = |room: &ChatRoom| {
        let (_, channel) = discord::parse_room(&room.id)?;
        newest?[channel].as_str().map(snowflake_ms)
    };
    let made = |room: &ChatRoom| {
        discord::parse_room(&room.id).map_or(0, |(_, channel)| snowflake_ms(channel))
    };
    let (voice, text): (Vec<&ChatRoom>, Vec<&ChatRoom>) = rooms.partition(|room| room.voice);
    let mut lines = Vec::new();

    // One nobody wrote in counts from when it was made.
    let mut text: Vec<(u64, &ChatRoom, bool)> = text
        .into_iter()
        .map(|room| match written(room) {
            Some(at) => (at, room, true),
            None => (made(room), room, false),
        })
        .collect();
    text.sort_by_key(|(at, ..)| *at);
    if newest.is_none() {
        lines.push(Line::plain(
            tr("When the last messages came isn't known now. Try again in a moment."),
            None,
        ));
    } else if !text.is_empty() {
        let dead = text.iter().filter(|(at, ..)| days(*at, now) >= DEAD);
        lines.push(Line::plain(
            tf(
                "Text channels without a message for {} days or more: {} of {}",
                &[
                    DEAD.to_string(),
                    dead.count().to_string(),
                    text.len().to_string(),
                ],
            ),
            None,
        ));
    }
    lines.extend(unknown(noted));

    if newest.is_some() {
        let mut part = None;
        for (at, room, wrote) in text {
            let age = days(at, now);
            let starts = match age {
                DEAD.. => "NO MESSAGES FOR 90 DAYS OR MORE",
                QUIET.. => "NO MESSAGES FOR 30 DAYS OR MORE",
                _ => "THE LAST 30 DAYS",
            };
            if part.replace(starts) != Some(starts) {
                lines.push(Line::heading(tr(starts)));
            }
            let words = match (wrote, room.forum) {
                (true, true) => "Last post: {}",
                (true, false) => "Last message: {}",
                (false, _) => "No message known. Channel made: {}",
            };
            lines.push(Line::plain(
                format!("#{}", room.name),
                Some(tf(words, &[when(at, now)])),
            ));
        }
    }

    let mut voice: Vec<(bool, Option<u64>, u64, &ChatRoom)> = voice
        .into_iter()
        .map(|room| {
            let seen = seen.get(&room.id).copied();
            (!room.people.is_empty(), seen, made(room), room)
        })
        .collect();
    // Never seen in use, then the longest ago, then those with people now.
    voice.sort_by_key(|(used, seen, made, _)| (*used, *seen, *made));
    if !voice.is_empty() {
        lines.push(Line::heading(tr("VOICE CHANNELS")));
    }
    for (_, seen, _, room) in voice {
        let mut under = match (room.people.len(), seen) {
            (0, None) => tr("Never seen in use").to_owned(),
            (0, Some(at)) => tf("Last seen in use: {}", &[when(at, now)]),
            (people, _) => tf("In it now: {}", &[people.to_string()]),
        };
        if let Some(at) = written(room) {
            under.push('\n');
            under.push_str(&tf("Last message in its chat: {}", &[when(at, now)]));
        }
        lines.push(Line::plain(room.name.as_str(), Some(under)));
    }
    lines
}

/// What nobody can tell from here, said before the rest.
fn unknown(noted: bool) -> Vec<Line> {
    let mut voice = tr(
        "Discord keeps no record of who was in voice. This is only what BACKCORD saw while it was open, with Voice Watch since it started and with Voice Stats on the days you were in the channel yourself: one never seen in use may be busy at other times.",
    )
    .to_owned();
    if !noted {
        voice.push(' ');
        voice.push_str(tr(
            "Both are off in Plugins now, so voice channels aren't noted.",
        ));
    }
    vec![
        Line::heading(tr("WHAT CAN'T BE KNOWN")),
        Line::plain(
            tr("Messages"),
            Some(
                tr(
                    "Discord says when a channel's last message was sent, not how many there are, who reads it, or whether that message is still there. Messages in a channel's threads don't count, and channels you can't open aren't listed.",
                )
                .to_owned(),
            ),
        ),
        Line::plain(tr("Voice"), Some(voice)),
    ]
}
