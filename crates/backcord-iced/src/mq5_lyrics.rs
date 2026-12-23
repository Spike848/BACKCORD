//! Spotify Lyrics Status (settings/pages/mq5_plugins.rs): while the
//! Spotify linked to the Discord account plays a song, the custom status
//! is the line being sung. The song and where it's at come from the
//! account's own Spotify activity; its timed words from lrclib.net, asked
//! by title, artist and length with nothing of the account
//! (backcord_core::mq5_lyrics). When the song ends, a song has no timed
//! words, or the plug-in is turned off, the status goes back to what it
//! was. That one is kept on disk meanwhile, so it also comes back after
//! BACKCORD was closed during a song. A status set by hand during a song is
//! the one given back after it.

use std::{collections::BTreeSet, time::Duration};

use backcord_core::{
    application::Action,
    chat::{Activity, CustomStatus},
    mq5_lyrics::{self as core, Line},
};
use backcord_iced_kit::i18n::t;
use iced::{Subscription, Task};

use crate::app::{App, Message};
use crate::mq5::Event;
use crate::settings::mq5_plugins::{self as plugins, Mq5};

/// The mark before each line, as written; a note unless set.
pub const MARK: &str = "lyrics_mark";
const MARK_DEFAULT: &str = "♪";
/// What its dialog says of the song: for the moment only.
pub const SAID: &str = "~lyrics_said";
/// The status to give back, with its account, while a line shows.
const BEFORE: &str = "lyrics_before";
/// The most of lrclib's answer read.
const LIMIT: usize = 512 * 1024;

/// A song playing: its title and artists, and when it started and ends,
/// in Unix milliseconds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Song {
    pub title: String,
    pub artists: String,
    pub start: u64,
    pub end: u64,
}

impl Song {
    /// What tells it from another song.
    pub fn key(&self) -> String {
        format!("{}\n{}", self.title, self.artists)
    }
}

/// What's followed while BACKCORD runs.
#[derive(Debug, Default)]
pub struct Lyrics {
    /// The song followed, by its key, and its lines once they came (or why
    /// there are none).
    pub song: Option<String>,
    pub lines: Option<Result<Vec<Line>, String>>,
    /// The status last set.
    pub shown: Option<String>,
    /// The status there was before the first line was set.
    pub before: Option<Option<CustomStatus>>,
    /// Whose status `before` was.
    pub account: Option<String>,
    /// The lines set since then, which tell a status set by hand.
    pub sent: BTreeSet<String>,
}

/// Keeps the status to give back, for the next start, or lets it go.
fn keep_before(app: &mut App) {
    let lyrics = &app.mq5.lyrics;
    let text = lyrics.before.as_ref().map(|before| {
        serde_json::json!({
            "account": lyrics.account,
            "status": before.as_ref().map(|status| serde_json::json!({
                "text": status.text,
                "emoji": status.emoji,
                "emoji_id": status.emoji_id,
                "animated": status.emoji_animated,
                "until": status.expires_at_ms,
            })),
        })
        .to_string()
    });
    let texts = &mut app.layout.prefs.mq5_text;
    let changed = match text {
        Some(text) => texts.insert(BEFORE.to_owned(), text.clone()) != Some(text),
        None => texts.remove(BEFORE).is_some(),
    };
    if changed {
        plugins::keep_text(app.client.root(), &app.layout.prefs);
    }
}

/// The status kept to give back, if it's the linked account's.
fn kept_before(app: &App) -> Option<Option<CustomStatus>> {
    let text = app.layout.prefs.mq5_text.get(BEFORE)?;
    let kept: serde_json::Value = serde_json::from_str(text).ok()?;
    let state = app.client.state();
    if !state.discord_online || state.discord_user.as_deref() != Some(kept["account"].as_str()?) {
        return None;
    }
    let status = &kept["status"];
    let word = |key: &str| status[key].as_str().map(str::to_owned);
    Some(status.is_object().then(|| CustomStatus {
        text: word("text").unwrap_or_default(),
        emoji: word("emoji"),
        emoji_id: word("emoji_id"),
        emoji_animated: status["animated"] == true,
        expires_at_ms: status["until"].as_u64(),
    }))
}

/// After a start: BACKCORD was closed while a line showed, so the status
/// before it is still to give back, unless another was set since.
fn resume(app: &mut App) {
    if app.mq5.lyrics.before.is_some() {
        return;
    }
    let Some(before) = kept_before(app) else {
        return;
    };
    let state = app.client.state();
    let mark = mark_written(&app.layout.prefs).trim();
    let line = state
        .custom_status
        .as_ref()
        .filter(|status| status.emoji.is_none() && status.text.starts_with(mark))
        .map(|status| status.text.clone());
    if line.is_none() && state.custom_status.is_some() {
        keep_before(app);
        return;
    }
    app.mq5.lyrics.account = state.discord_user.clone();
    app.mq5.lyrics.before = Some(before);
    app.mq5.lyrics.sent.extend(line);
}

/// The Spotify song among the account's own activities.
pub fn song(activities: &[Activity]) -> Option<Song> {
    activities.iter().find_map(|activity| {
        if activity.name.as_ref() != "Spotify" {
            return None;
        }
        Some(Song {
            title: activity.details.as_deref()?.to_owned(),
            artists: activity.state.as_deref().unwrap_or_default().to_owned(),
            start: activity.start?,
            end: activity.end?,
        })
    })
}

/// The mark as its field shows it.
pub fn mark_written(prefs: &crate::layout::Prefs) -> &str {
    if prefs.mq5_text.contains_key(MARK) {
        plugins::text_of(prefs, MARK)
    } else {
        MARK_DEFAULT
    }
}

/// Its clock: each second while a song plays or a status is to give back,
/// in the main window.
pub fn subscription(app: &App) -> Option<Subscription<Message>> {
    if !crate::mq5::on(&app.layout.prefs, Mq5::LyricStatus) || crate::chatwin::is_child() {
        return None;
    }
    let playing = song(&app.client.state().discord_activities).is_some();
    (playing
        || app.mq5.lyrics.before.is_some()
        || app.mq5.lyrics.song.is_some()
        || kept_before(app).is_some())
    .then(|| iced::time::every(Duration::from_secs(1)).map(|_| Message::Mq5(Event::LyricsTick)))
}

fn say(app: &mut App, said: String) {
    let text = &mut app.layout.prefs.mq5_text;
    if text.get(SAID) != Some(&said) {
        text.insert(SAID.to_owned(), said);
    }
}

/// Nothing to follow any more: the status goes back to what it was.
pub fn stop(app: &mut App) {
    let lyrics = std::mem::take(&mut app.mq5.lyrics);
    if lyrics.song.is_some() {
        say(app, String::new());
    }
    if lyrics.before.is_some() {
        keep_before(app);
    }
    // Another account since: its status isn't the one to give back.
    let Some(before) = lyrics
        .before
        .filter(|_| lyrics.account == app.client.state().discord_user)
    else {
        return;
    };
    app.client.dispatch(Action::RestoreStatus(before));
}

/// After each change: turned off while following, it stops.
pub fn sync(app: &mut App) {
    let following = app.mq5.lyrics.song.is_some() || app.mq5.lyrics.before.is_some();
    if following && !crate::mq5::on(&app.layout.prefs, Mq5::LyricStatus) {
        stop(app);
    }
}

/// The clock, at this Unix time in milliseconds: a new song's words are
/// asked for, and the line sung now becomes the status when it changes.
pub fn tick(app: &mut App, now_ms: u64) -> Task<Message> {
    if !crate::mq5::on(&app.layout.prefs, Mq5::LyricStatus) {
        stop(app);
        return Task::none();
    }
    resume(app);
    let Some(song) = song(&app.client.state().discord_activities).filter(|song| now_ms < song.end)
    else {
        stop(app);
        return Task::none();
    };
    let key = song.key();
    if app.mq5.lyrics.song.as_deref() != Some(key.as_str()) {
        // Another song: its words are asked for; the status waits for them.
        app.mq5.lyrics.song = Some(key.clone());
        app.mq5.lyrics.lines = None;
        say(
            app,
            t(format!("{} — looking for its lyrics...", song.title)),
        );
        let address = core::address(
            &song.title,
            &song.artists,
            song.end.saturating_sub(song.start).div_ceil(1000),
        );
        return Task::perform(
            async move {
                let body = backcord_core::backcord_discord::mq5_fetch::get(address, LIMIT)
                    .await
                    .map_err(|error| {
                        if error == backcord_core::backcord_discord::mq5_fetch::NOT_FOUND {
                            "This song has no timed lyrics on lrclib.net.".to_owned()
                        } else {
                            error
                        }
                    })?;
                core::synced(&body)
            },
            move |came| Message::Mq5(Event::LyricsCame(key, came)),
        );
    }
    let status = match &app.mq5.lyrics.lines {
        Some(Ok(lines)) => core::status(
            mark_written(&app.layout.prefs),
            core::line_at(lines, now_ms.saturating_sub(song.start)).unwrap_or_default(),
        ),
        _ => return Task::none(),
    };
    if status.is_empty() || app.mq5.lyrics.shown.as_deref() == Some(status.as_str()) {
        return Task::none();
    }
    let state = app.client.state();
    let lyrics = &mut app.mq5.lyrics;
    // Set by hand since the last line: that's the one to give back now.
    let by_hand = state.custom_status.as_ref().is_some_and(|now| {
        (now.emoji.is_some() || !lyrics.sent.contains(&now.text))
            && lyrics
                .before
                .as_ref()
                .is_some_and(|before| before.as_ref() != Some(now))
    });
    if lyrics.before.is_none() || lyrics.account != state.discord_user || by_hand {
        lyrics.account = state.discord_user.clone();
        lyrics.before = Some(state.custom_status.clone());
        lyrics.sent.clear();
    }
    lyrics.sent.insert(status.clone());
    lyrics.shown = Some(status.clone());
    keep_before(app);
    app.client.dispatch(Action::CycleStatus(status));
    Task::none()
}

/// A song's words came, or didn't: kept if it's still the song followed.
/// Without words, the status goes back to what it was.
pub fn came(app: &mut App, key: &str, came: Result<Vec<Line>, String>) {
    if app.mq5.lyrics.song.as_deref() != Some(key) {
        return;
    }
    let title = key.lines().next().unwrap_or_default();
    let said = match &came {
        Ok(lines) => t(format!("{title} — {} lines", lines.len())),
        Err(error) => format!("{title} — {}", t(error)),
    };
    say(app, said);
    let failed = came.is_err();
    app.mq5.lyrics.lines = Some(came);
    if failed {
        // The song stays followed, so its words aren't asked for again.
        let kept = (app.mq5.lyrics.song.take(), app.mq5.lyrics.lines.take());
        stop(app);
        (app.mq5.lyrics.song, app.mq5.lyrics.lines) = kept;
    }
}
