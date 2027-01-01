//! What wasn't used for ten minutes ([`UNUSED`]) goes, where it comes back by
//! itself, from the disk or drawn again: the emoji picker's pictures, styled
//! names nobody saw, the previews of messages of closed chats, and, once
//! nobody used BACKCORD at all for that long, the avatars and icons off
//! screen. The files of GIFs searched for, which may come from the network
//! again, go after an hour ([`SEARCHED`]). Drafts, scroll places, calls and what's on screen aren't touched.
//! What would come from Discord again (the Shop, quests, the GIFs found)
//! stays, as does a closed chat's messages, which open where they were left.
//!
//! One timer looks, every [`LOOK`] while someone uses BACKCORD. Once nobody
//! has for ten minutes it looks, and an hour after the last use a last time:
//! none runs then until the next use.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use iced::Task;

use crate::{
    app::{App, Message},
    away,
};

/// How long a part goes unused before it's let go.
const UNUSED: Duration = Duration::from_secs(10 * 60);
/// How long the files of GIFs searched for do.
const SEARCHED: Duration = Duration::from_secs(60 * 60);
/// How often a look is taken while someone uses BACKCORD.
const LOOK: Duration = Duration::from_secs(5 * 60);
/// How long after a look what it freed goes back to the system.
const SETTLES: Duration = Duration::from_secs(5);

/// Someone uses BACKCORD, or did until just now: has a look taken later,
/// unless one is due.
pub fn watch(app: &mut App) -> Task<Message> {
    if std::mem::replace(&mut app.away.look_due, true) {
        return Task::none();
    }
    crate::after(LOOK, Message::Away(away::Event::Rest))
}

/// What a look does when nobody used BACKCORD for `quiet`: whether what's off
/// screen goes, and when the next is, unless it's the last or using BACKCORD
/// sets one.
fn after_look(inactive: bool, quiet: Duration) -> (bool, Option<Duration>) {
    if !inactive {
        return (false, None);
    }
    let left = |until: Duration| until.checked_sub(quiet).filter(|left| !left.is_zero());
    left(UNUSED).map_or_else(|| (true, left(SEARCHED)), |left| (false, Some(left)))
}

/// The look: lets go of what wasn't used.
pub fn rest(app: &mut App) -> Task<Message> {
    let (away, next) = after_look(app.away.inactive, away::quiet());
    crate::picker::rest_made(UNUSED);
    crate::people::rest_styled(UNUSED);
    app.client.rest_previews(UNUSED);
    backcord_core::gif_files::rest(SEARCHED);
    // In the tray or minimized, they went already.
    if away && app.window_shows() {
        let shown = app.pictures_shown(false);
        app.client.app.window_went(shown);
        crate::picker::keep_emoji(app, Vec::new(), Vec::new());
    }
    backcord_core::memory::free_unused(SETTLES);
    tracing::debug!(away, "what wasn't used went");
    app.away.look_due = next.is_some();
    next.map_or_else(Task::none, |left| {
        crate::after(left, Message::Away(away::Event::Rest))
    })
}

/// Lets go of what's `kept` that wasn't used for `unused` before the last
/// use of any: what's on screen was used as the window was last made, however
/// long ago that is. `gone` hears of each.
pub fn unused_go<K, T>(
    kept: &mut HashMap<K, (T, Instant)>,
    unused: Duration,
    mut gone: impl FnMut(&T),
) {
    let Some(last) = kept.values().map(|(_, used)| *used).max() else {
        return;
    };
    kept.retain(|_, (part, used)| {
        let stays = last.saturating_duration_since(*used) < unused;
        if !stays {
            gone(part);
        }
        stays
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_screen_goes_in_ten_minutes_and_the_timer_ends_in_an_hour() {
        let minutes = |minutes: u64| Duration::from_secs(minutes * 60);
        // In use, the next check of whether anyone is there sets it.
        assert_eq!(after_look(false, minutes(0)), (false, None));
        assert_eq!(after_look(false, minutes(90)), (false, None));
        assert_eq!(after_look(true, minutes(6)), (false, Some(minutes(4))));
        assert_eq!(after_look(true, minutes(10)), (true, Some(minutes(50))));
        assert_eq!(after_look(true, minutes(60)), (true, None));
        assert_eq!(after_look(true, minutes(300)), (true, None));
    }

    #[test]
    fn one_timer_is_set_at_most() {
        let (mut app, _folder) = crate::tests::preview();
        assert_eq!(watch(&mut app).units(), 1);
        assert_eq!(watch(&mut app).units(), 0, "one is due");
        app.away.inactive = false;
        assert_eq!(rest(&mut app).units(), 0);
        assert_eq!(watch(&mut app).units(), 1, "in use again");
    }

    #[test]
    fn what_the_window_last_showed_stays_however_long_ago() {
        let start = Instant::now();
        let at = |minutes: u64| start + Duration::from_secs(minutes * 60);
        let mut kept = HashMap::from([
            ("left", (10_usize, at(0))),
            ("lately", (20, at(55))),
            ("shown", (30, at(60))),
        ]);
        let mut bytes = 60;
        unused_go(&mut kept, UNUSED, |size| bytes -= size);
        assert_eq!(bytes, 50);
        assert!(!kept.contains_key("left") && kept.len() == 2);
        unused_go(&mut kept, UNUSED, |size| bytes -= size);
        assert_eq!(bytes, 50, "nothing was used since");
    }
}
