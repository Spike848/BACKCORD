//! Upscale, AI Upscale and AI Smoothness are chosen for one viewing of
//! one video: a person's camera while it stays on, or a Go Live stream
//! while it's watched. That camera turning off, the stream ending or no
//! longer watched, or the call left, and the choice is forgotten, so the
//! next camera or stream always starts with all three off. The same
//! viewing shown in several places (the stage, the corner, a pop-out, the
//! whole window) keeps its choice, which is by the video's key. Nothing of
//! it is saved.

use backcord_core::{picture::Feed, voice};

use crate::{app::App, controls::Check, menus::MenuAct};

/// What an option was chosen for: the camera's feed, which another turn
/// of the camera replaces, or the watched stream, opened or still
/// opening.
#[derive(Clone)]
pub enum Viewing {
    Camera(Feed),
    Stream { opened: bool },
}

impl std::fmt::Debug for Viewing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Camera(_) => f.write_str("Camera"),
            Self::Stream { opened } => f.debug_struct("Stream").field("opened", opened).finish(),
        }
    }
}

/// What the video `key` (a participant's id, or `stream:` and the
/// streamer's) is in the call now: none while it isn't there to show.
pub fn now(voice: &voice::State, key: &str) -> Option<Viewing> {
    if !voice.active() {
        return None;
    }
    match key.strip_prefix("stream:") {
        Some(user) => voice
            .watching
            .iter()
            .find(|watching| watching.user == user)
            .map(|watching| Viewing::Stream {
                opened: !watching.opening,
            }),
        None => voice
            .participants
            .iter()
            .find(|person| person.id == key)
            .and_then(|person| person.video.clone())
            .map(Viewing::Camera),
    }
}

impl Viewing {
    /// Whether `now` is still this viewing, taking in what changed: the
    /// same camera's feed, or the stream watched since, whose opening
    /// may end but not come again.
    fn goes_on(&mut self, now: Self) -> bool {
        match (self, now) {
            (Self::Camera(was), Self::Camera(now)) => *was == now,
            (Self::Stream { opened }, Self::Stream { opened: now }) => {
                if *opened && !now {
                    return false;
                }
                *opened = now;
                true
            }
            _ => false,
        }
    }
}

/// The video `key`'s options were chosen: the viewing they're for is
/// the one showing now. One that isn't there is forgotten at the next sync.
pub(crate) fn chosen(app: &mut App, key: &str) {
    let on = app.call.upscaled.contains_key(key) || app.call.smoothed.contains(key);
    if !on {
        app.call.viewings.remove(key);
        return;
    }
    if !app.call.viewings.contains_key(key)
        && let Some(viewing) = now(&app.client.state().voice, key)
    {
        app.call.viewings.insert(key.to_owned(), viewing);
    }
}

/// After the call's state changed: the options of each video whose
/// viewing ended are forgotten, its row in an open menu unticked, and
/// what the GPU kept for it let go.
pub fn follow(app: &mut App) {
    let mut keys: Vec<String> = app
        .call
        .upscaled
        .keys()
        .chain(app.call.smoothed.iter())
        .cloned()
        .collect();
    keys.sort_unstable();
    keys.dedup();
    let mut ended = Vec::new();
    for key in keys {
        let now = now(&app.client.state().voice, &key);
        let goes_on = match (app.call.viewings.get_mut(&key), now) {
            (Some(viewing), Some(now)) => viewing.goes_on(now),
            _ => false,
        };
        if !goes_on {
            ended.push(key);
        }
    }
    app.call
        .viewings
        .retain(|key, _| app.call.upscaled.contains_key(key) || app.call.smoothed.contains(key));
    if ended.is_empty() {
        return;
    }
    for key in &ended {
        app.call.upscaled.remove(key);
        app.call.smoothed.remove(key);
        app.call.viewings.remove(key);
        crate::upscale::gpu::let_go(key, true, true);
        if let Some(menu) = &mut app.win.menu {
            for row in menu.rows.iter_mut().filter(|row| row.key == *key) {
                if matches!(
                    row.act,
                    MenuAct::Upscale | MenuAct::AiUpscale | MenuAct::Smooth
                ) {
                    row.check = Check::Box(false);
                }
            }
        }
    }
    crate::upscale::keep_upscaled(&app.call.upscaled);
    crate::smooth::keep_smoothed(&app.call.smoothed);
    app.dirty = true;
}
