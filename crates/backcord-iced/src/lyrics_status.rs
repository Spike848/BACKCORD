//! Spotify Lyrics Status (settings/pages/inspect_tools_page.rs): while the
//! Spotify linked to the Discord account plays a song, the custom status
//! is the line being sung. The song and where it's at come from the
//! account's own Spotify activity; its timed words from lrclib.net, asked
//! by title, artist and length with nothing of the account
//! (backcord_core::lyrics_status). When the song ends, a song has no timed
//! words, or the plug-in is turned off, the status goes back to what it
//! was. That one is kept on disk meanwhile, so it also comes back after
//! BACKCORD was closed during a song. A status set by hand during a song is
//! the one given back after it.

use std::{collections::BTreeSet, time::Duration};

use backcord_core::{
    application::Action,
    chat::{Activity, CustomStatus},
    lyrics_status::{self as core, Line},
};
use backcord_iced_kit::i18n::t;
use iced::{Subscription, Task};

use crate::app::{App, Message};
use crate::inspect_tools::Event;
use crate::settings::inspect_tools_page::{self as plugins, InspectTools};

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

/// The statuses kept to give back, each with its account: an account
/// switched away from while a line showed gets its own once it's back.
fn kept_all(app: &App) -> Vec<serde_json::Value> {
    let text = app.layout.prefs.mq5_text.get(BEFORE);
    match text.and_then(|text| serde_json::from_str(text).ok()) {
        Some(serde_json::Value::Array(kept)) => kept,
        // One alone, as it was kept before.
        Some(kept @ serde_json::Value::Object(_)) => vec![kept],
        _ => Vec::new(),
    }
}

/// Keeps the status `account` is to be given back, for the next start or
/// the next time it's linked, or lets it go.
fn keep_before(app: &mut App, account: Option<&str>, before: Option<&Option<CustomStatus>>) {
    let mut kept = kept_all(app);
    kept.retain(|kept| kept["account"].as_str() != account);
    if let Some(before) = before {
        kept.push(serde_json::json!({
            "account": account,
            "status": before.as_ref().map(|status| serde_json::json!({
                "text": status.text,
                "emoji": status.emoji,
                "emoji_id": status.emoji_id,
                "animated": status.emoji_animated,
                "until": status.expires_at_ms,
            })),
        }));
    }
    let texts = &mut app.layout.prefs.mq5_text;
    let changed = if kept.is_empty() {
        texts.remove(BEFORE).is_some()
    } else {
        let text = serde_json::Value::Array(kept).to_string();
        texts.insert(BEFORE.to_owned(), text.clone()) != Some(text)
    };
    if changed {
        plugins::keep_text(app.client.root(), &app.layout.prefs);
    }
}

/// The status kept to give back, if it's the linked account's.
fn kept_before(app: &App) -> Option<Option<CustomStatus>> {
    let state = app.client.state();
    if !state.discord_online || !app.layout.prefs.mq5_text.contains_key(BEFORE) {
        return None;
    }
    let account = state.discord_user.as_deref()?;
    let kept = kept_all(app)
        .into_iter()
        .find(|kept| kept["account"].as_str() == Some(account))?;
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
    if app.inspect_tools.lyrics.before.is_some() {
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
    let account = state.discord_user.clone();
    if line.is_none() && state.custom_status.is_some() {
        keep_before(app, account.as_deref(), None);
        return;
    }
    app.inspect_tools.lyrics.account = account;
    app.inspect_tools.lyrics.before = Some(before);
    app.inspect_tools.lyrics.sent.extend(line);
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

/// Until when, in Unix milliseconds, [`tick`] has nothing to do as things
/// are at `now_ms`: what else changes comes as a message, after which the
/// clock is asked for again.
pub fn rests_until(app: &App, now_ms: u64) -> u64 {
    let state = app.client.state();
    let lyrics = &app.inspect_tools.lyrics;
    if !state.discord_online {
        return u64::MAX;
    }
    if lyrics.before.is_some() {
        if lyrics.account != state.discord_user {
            return 0;
        }
    } else if kept_before(app).is_some() {
        return 0;
    }
    let Some(song) = song(&state.discord_activities).filter(|song| now_ms < song.end) else {
        return 0;
    };
    if lyrics.song.as_deref() != Some(song.key().as_str()) {
        return 0;
    }
    let Some(Ok(lines)) = &lyrics.lines else {
        return song.end;
    };
    let at = now_ms.saturating_sub(song.start);
    let status = core::status(
        mark_written(&app.layout.prefs),
        core::line_at(lines, at).unwrap_or_default(),
    );
    if !status.is_empty() && lyrics.shown.as_deref() != Some(status.as_str()) {
        return 0;
    }
    core::next_begins(lines, at).map_or(song.end, |begins| {
        song.end.min(song.start.saturating_add(begins))
    })
}

/// Its clock, in the main window, while a song plays or a status is to give
/// back: slept to the next line or the end, and a second at least from what
/// was last done, so Discord hears of no more lines than one a second.
pub fn subscription(app: &App) -> Option<Subscription<Message>> {
    if !crate::inspect_tools::on(&app.layout.prefs, InspectTools::LyricStatus)
        || crate::chatwin::is_child()
    {
        return None;
    }
    let playing = song(&app.client.state().discord_activities).is_some();
    (playing
        || app.inspect_tools.lyrics.before.is_some()
        || app.inspect_tools.lyrics.song.is_some()
        || kept_before(app).is_some())
    .then(|| {
        let until = rests_until(app, backcord_core::clock::now_ms());
        crate::moments::from_then_on(crate::moments::Moment::Clock(until), Duration::from_secs(1))
            .map(|()| Message::InspectTools(Event::LyricsTick))
    })
}

fn say(app: &mut App, said: String) {
    let text = &mut app.layout.prefs.mq5_text;
    if text.get(SAID) != Some(&said) {
        text.insert(SAID.to_owned(), said);
    }
}

/// Whether `now` was set by hand since the last line, so it's the status to
/// keep.
fn set_by_hand(lyrics: &Lyrics, now: Option<&CustomStatus>) -> bool {
    now.is_some_and(|now| {
        (now.emoji.is_some() || !lyrics.sent.contains(&now.text))
            && lyrics
                .before
                .as_ref()
                .is_some_and(|before| before.as_ref() != Some(now))
    })
}

/// Nothing to follow any more: the status goes back to what it was, unless
/// another was set by hand meanwhile.
pub fn stop(app: &mut App) {
    let lyrics = std::mem::take(&mut app.inspect_tools.lyrics);
    if lyrics.song.is_some() {
        say(app, String::new());
    }
    // Another account since: its status isn't the one to give back, and the
    // first one's stays kept until it's linked again; so it does offline,
    // where giving it back would be lost.
    let state = app.client.state();
    if lyrics.before.is_none() || lyrics.account != state.discord_user || !state.discord_online {
        return;
    }
    keep_before(app, lyrics.account.as_deref(), None);
    if set_by_hand(&lyrics, app.client.state().custom_status.as_ref()) {
        return;
    }
    if let Some(before) = lyrics.before {
        app.client.dispatch(Action::RestoreStatus(before));
    }
}

/// After each change: turned off while following, it stops. Turned off
/// offline, it gives the status back once online again.
pub fn sync(app: &mut App) {
    let following =
        app.inspect_tools.lyrics.song.is_some() || app.inspect_tools.lyrics.before.is_some();
    if crate::inspect_tools::on(&app.layout.prefs, InspectTools::LyricStatus) {
        return;
    }
    if following {
        stop(app);
    } else if !crate::chatwin::is_child() && kept_before(app).is_some() {
        resume(app);
        stop(app);
    }
}

/// The clock, at this Unix time in milliseconds: a new song's words are
/// asked for, and the line sung now becomes the status when it changes.
pub fn tick(app: &mut App, now_ms: u64) -> Task<Message> {
    if !crate::inspect_tools::on(&app.layout.prefs, InspectTools::LyricStatus) {
        stop(app);
        return Task::none();
    }
    // Nothing reaches Discord now: a status given back would be lost, and the
    // line would stay.
    if !app.client.state().discord_online {
        return Task::none();
    }
    // Switched to another account: what it's to be given back is its own, and
    // the first one's stays kept.
    let other = app.inspect_tools.lyrics.account != app.client.state().discord_user;
    if other && app.inspect_tools.lyrics.before.is_some() {
        let lyrics = &mut app.inspect_tools.lyrics;
        (lyrics.before, lyrics.account, lyrics.shown) = (None, None, None);
        lyrics.sent.clear();
    }
    resume(app);
    let Some(song) = song(&app.client.state().discord_activities).filter(|song| now_ms < song.end)
    else {
        stop(app);
        return Task::none();
    };
    let key = song.key();
    if app.inspect_tools.lyrics.song.as_deref() != Some(key.as_str()) {
        // Another song: its words are asked for; the status waits for them.
        app.inspect_tools.lyrics.song = Some(key.clone());
        app.inspect_tools.lyrics.lines = None;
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
                let body = backcord_core::backcord_discord::file_fetch::get(address, LIMIT)
                    .await
                    .map_err(|error| {
                        if error == backcord_core::backcord_discord::file_fetch::NOT_FOUND {
                            "This song has no timed lyrics on lrclib.net.".to_owned()
                        } else {
                            error
                        }
                    })?;
                core::synced(&body)
            },
            move |came| Message::InspectTools(Event::LyricsCame(key, came)),
        );
    }
    let status = match &app.inspect_tools.lyrics.lines {
        Some(Ok(lines)) => core::status(
            mark_written(&app.layout.prefs),
            core::line_at(lines, now_ms.saturating_sub(song.start)).unwrap_or_default(),
        ),
        _ => return Task::none(),
    };
    if status.is_empty() || app.inspect_tools.lyrics.shown.as_deref() == Some(status.as_str()) {
        return Task::none();
    }
    let state = app.client.state();
    let lyrics = &mut app.inspect_tools.lyrics;
    // Set by hand since the last line: that's the one to give back now.
    let by_hand = set_by_hand(lyrics, state.custom_status.as_ref());
    if lyrics.before.is_none() || by_hand {
        lyrics.account = state.discord_user.clone();
        lyrics.before = Some(state.custom_status.clone());
        lyrics.sent.clear();
    }
    lyrics.sent.insert(status.clone());
    lyrics.shown = Some(status.clone());
    let (account, before) = (lyrics.account.clone(), lyrics.before.clone());
    keep_before(app, account.as_deref(), before.as_ref());
    app.client.dispatch(Action::CycleStatus(status));
    Task::none()
}

/// A song's words came, or didn't: kept if it's still the song followed.
/// Without words, the status goes back to what it was.
pub fn came(app: &mut App, key: &str, came: Result<Vec<Line>, String>) {
    if app.inspect_tools.lyrics.song.as_deref() != Some(key) {
        return;
    }
    let title = key.lines().next().unwrap_or_default();
    let said = match &came {
        Ok(lines) => t(format!("{title} — {} lines", lines.len())),
        Err(error) => format!("{title} — {}", t(error)),
    };
    say(app, said);
    let failed = came.is_err();
    app.inspect_tools.lyrics.lines = Some(came);
    if failed {
        // The song stays followed, so its words aren't asked for again.
        let kept = (
            app.inspect_tools.lyrics.song.take(),
            app.inspect_tools.lyrics.lines.take(),
        );
        stop(app);
        (
            app.inspect_tools.lyrics.song,
            app.inspect_tools.lyrics.lines,
        ) = kept;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A status set by hand after the song's last line isn't written over as
    /// the song ends.
    #[test]
    fn a_status_set_by_hand_is_told_from_a_line() {
        let status = |text: &str| CustomStatus {
            text: text.into(),
            ..CustomStatus::default()
        };
        let lyrics = Lyrics {
            before: Some(Some(status("mine"))),
            sent: BTreeSet::from(["♪ la".to_owned()]),
            ..Lyrics::default()
        };
        assert!(!set_by_hand(&lyrics, Some(&status("♪ la"))), "a line");
        assert!(
            !set_by_hand(&lyrics, Some(&status("mine"))),
            "not yet a line"
        );
        assert!(!set_by_hand(&lyrics, None));
        assert!(set_by_hand(&lyrics, Some(&status("busy"))));
        assert!(!set_by_hand(&Lyrics::default(), Some(&status("busy"))));
    }
}
