//! Quiet Chats Folder (`settings/pages/place_tools_page.rs`, off unless
//! turned on): at the end of the direct messages, a folder of those that are
//! muted or had no message for a while. It's worked out as the list is made
//! and never kept: nothing is closed, left or told to Discord, and a new
//! message brings a quiet one back by itself. Pinned DMs, those in a folder
//! of the person's own and those with a call going on stay where they are.

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};

use backcord_core::{
    application::{AppState, Application},
    chat::ChatRoom,
};
use iced::Task;

use crate::{
    app::{App, Message},
    layout::Prefs,
    settings::place_tools_page::{PlaceTools, QUIET_DAYS, QUIET_OPEN, is_on, text},
};

/// Its id among the DM folders', which no folder of the core's has.
pub const FOLDER: &str = "quiet-chats";
/// The days without a message to choose from, and those it starts with.
pub const DAYS: [u64; 3] = [30, 90, 180];
const FIRST_DAYS: u64 = 90;
const DAY: u64 = 24 * 60 * 60 * 1000;

/// The folder as the list is made with it.
pub struct Quiet {
    /// The DMs with no message for as long as chosen.
    silent: HashSet<String>,
    pub open: bool,
}

/// How many days without a message make a DM quiet.
pub fn days(prefs: &Prefs) -> u64 {
    text(prefs, QUIET_DAYS)
        .parse()
        .ok()
        .filter(|days| DAYS.contains(days))
        .unwrap_or(FIRST_DAYS)
}

impl Quiet {
    /// None while it's off.
    pub fn of(prefs: &Prefs, core: &Application, now: u64) -> Option<Self> {
        is_on(prefs, PlaceTools::QuietChats).then(|| Self {
            silent: core.dms_quiet_since(now.saturating_sub(days(prefs) * DAY)),
            open: !text(prefs, QUIET_OPEN).is_empty(),
        })
    }

    /// Whether the DM `room` goes in it.
    pub fn holds(&self, state: &AppState, room: &ChatRoom) -> bool {
        (room.muted || self.silent.contains(&room.id))
            && room.people.is_empty()
            && !state.pinned.contains(&room.id)
            && state.dm_folder_of(&room.id).is_none()
    }
}

/// What it changes in the list besides the rooms, for the lists' key: its
/// settings, and the day, as one more may make a DM quiet. Zero while off.
pub fn list_key(prefs: &Prefs) -> u64 {
    if !is_on(prefs, PlaceTools::QuietChats) {
        return 0;
    }
    let mut hasher = DefaultHasher::new();
    (
        days(prefs),
        text(prefs, QUIET_OPEN),
        backcord_core::clock::now_ms() / DAY,
    )
        .hash(&mut hasher);
    hasher.finish()
}

/// Its heading was clicked: it opens, or folds.
pub fn toggle(app: &mut App) -> Task<Message> {
    let open = !text(&app.layout.prefs, QUIET_OPEN).is_empty();
    let kept = if open { "" } else { "1" };
    crate::place_tools::keep(app, QUIET_OPEN.to_owned(), kept.to_owned());
    app.sync()
}
