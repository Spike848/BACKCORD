//! The moments of this account's stream marked while it's live, by the
//! call's button or the Mark a Moment keybind: when each was, how far into
//! the stream, and the clip saved of it where clipping is on. Kept in
//! `layout.json` on this computer alone, and listed on the Clips page
//! (`settings/pages/clips.rs`).

use std::{
    path::PathBuf,
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

use backcord_core::{
    application::Action,
    clock,
    frames::Frames,
    voice::{Command, SharePhase, Sharing},
};
use backcord_iced_kit::i18n::{t, tf};
use iced::Task;

use crate::app::{App, Message};

/// The most kept; the first go as more are marked.
const MOST: usize = 100;

/// One marked.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Moment {
    /// When it was, in Unix milliseconds, and how many seconds into the
    /// stream.
    pub at: u64,
    pub into: u64,
    /// Where its clip was to be saved, with clipping on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip: Option<PathBuf>,
}

impl Moment {
    /// When it was, from `now`, in Unix milliseconds.
    pub fn when(&self, now: u64, twelve_hour: bool) -> String {
        t(clock::calendar(self.at / 1000, now / 1000, twelve_hour))
    }

    pub fn since_live(&self) -> String {
        let into = super::dock::elapsed(Duration::from_secs(self.into));
        tf("{} into the stream", &[into])
    }
}

/// The stream live now: since when, and how many of its moments were marked.
#[derive(Default)]
pub struct Live {
    of: Weak<Frames>,
    since: Option<Instant>,
    pub marked: usize,
}

fn live(app: &App) -> Option<&Sharing> {
    let sharing = app.client.state().voice.sharing.as_ref();
    sharing.filter(|sharing| sharing.phase == SharePhase::Live)
}

/// After the call changed: a stream that went live is counted from now.
pub fn follow(app: &mut App) {
    let Some(of) = live(app).map(|sharing| Arc::downgrade(&sharing.frames)) else {
        return;
    };
    let live = &mut app.call.live;
    if live.since.is_none() || !Weak::ptr_eq(&of, &live.of) {
        *live = Live {
            of,
            since: Some(Instant::now()),
            marked: 0,
        };
    }
}

/// Marks this moment of the stream; nothing without one.
pub fn mark(app: &mut App) -> Task<Message> {
    if live(app).is_none() {
        return Task::none();
    }
    follow(app);
    let into = app.call.live.since.map_or(0, |at| at.elapsed().as_secs());
    let clips = &app.layout.clips;
    let folder = clips.enabled.then(|| clips.folder()).flatten();
    let clip = folder.map(|folder| {
        let name = backcord_core::clips::file_name(chrono::Local::now());
        backcord_core::clips::unused(folder.join(name))
    });
    let moments = &mut app.layout.stream_moments;
    moments.push(Moment {
        at: clock::now_ms(),
        into,
        clip: clip.clone(),
    });
    let spare = moments.len().saturating_sub(MOST);
    moments.drain(..spare);
    crate::layout::store(app.client.root(), "stream_moments", &*moments);
    app.call.live.marked += 1;
    if let Some(path) = clip {
        app.client.dispatch(Action::Voice(Command::ClipOwn(path)));
    }
    app.sync()
}
