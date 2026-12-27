//! Where the windows a video goes in alone were left (a stream or a camera
//! popped out, Picture in Picture), and those of the panels
//! (`panel_windows`): the next of its kind opens there, at that size, on that
//! monitor. Kept on Windows, which says where a window
//! is, one place for each kind, with nothing of whose video it was.

use iced::{Size, Task, window};

use crate::{
    app::{App, Message},
    desktop,
    panel_windows::Panel,
};

/// The key of [`Places`] in `layout.json`.
const KEY: &str = "video_windows";

/// The largest side a window opens with, whatever the file says.
const MOST: u32 = 16_384;

/// Where each kind's window was, as `layout.json` has it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub struct Places {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub popout: Option<Place>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pip: Option<Place>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub members: Option<Place>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search: Option<Place>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<Place>,
}

impl Places {
    /// Where the window of `panel` was.
    pub fn of(self, panel: Panel) -> Option<Place> {
        match panel {
            Panel::Members => self.members,
            Panel::Search => self.search,
            Panel::Profile => self.profile,
        }
    }
}

/// A window's size in the desktop's own units, and its frame's top left
/// corner in the desktop's pixels, as `layout::Placement` has them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Place {
    pub width: u32,
    pub height: u32,
    pub position: [i32; 2],
}

/// `kept` as a window opens: its size in the app's units, at least `least`,
/// and where it goes.
pub fn opens(app: &App, kept: Option<Place>, least: Size) -> Option<(Size, [i32; 2])> {
    let place = kept?;
    let side = |side: u32, least: f32| (side.min(MOST) as f32 / app.window_factor()).max(least);
    let size = Size::new(
        side(place.width, least.width),
        side(place.height, least.height),
    );
    Some((size, place.position))
}

/// Puts the window `id`, made hidden, at its place, and shows it.
pub fn put(id: window::Id, at: [i32; 2]) -> Task<Message> {
    window::run(id, move |window| {
        desktop::desktop().put_window(window, at);
    })
    .discard()
    .chain(window::set_mode(id, window::Mode::Windowed))
}

/// The desktop says the window `id` is at `position`, which it doesn't while
/// it's maximized, minimized or over its whole screen.
pub fn placed(app: &mut App, id: window::Id, position: [i32; 2]) {
    let factor = app.window_factor();
    let place = |size: Size| Place {
        width: (size.width * factor).round() as u32,
        height: (size.height * factor).round() as u32,
        position,
    };
    let mut places = app.layout.video_windows.unwrap_or_default();
    if let Some(pip) = app.playback.pip.as_ref().filter(|pip| pip.id == id) {
        places.pip = Some(place(pip.size));
    } else if let Some(popout) = app.call.popouts.iter_mut().find(|popout| popout.id == id) {
        // Its screen's, or on the way there or back.
        if popout.full || popout.over || popout.taken || popout.flight.is_some() {
            return;
        }
        popout.at = Some(position);
        places.popout = Some(place(popout.size));
    } else if let Some((panel, size)) = app.panels.sized(id) {
        let kept = match panel {
            Panel::Members => &mut places.members,
            Panel::Search => &mut places.search,
            Panel::Profile => &mut places.profile,
        };
        *kept = Some(place(size));
    } else {
        return;
    }
    if app.layout.video_windows != Some(places) {
        app.layout.video_windows = Some(places);
        crate::layout::store(app.client.root(), KEY, places);
    }
}

/// What the button that takes the window `id` to the other monitor says, on
/// a desktop with more than one: asked as the window is drawn.
pub fn to_other(id: window::Id) -> Option<Message> {
    (desktop::desktop().monitors() > 1)
        .then_some(Message::Shell(crate::shell::Event::OtherMonitor(id)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_opens_where_it_was_left() {
        let (mut app, _folder) = crate::tests::preview();
        let least = Size::new(192.0, 108.0);
        assert_eq!(opens(&app, None, least), None, "as ever, until it's moved");
        let id = window::Id::unique();
        app.playback.pip = Some(crate::pip::Pip {
            id,
            size: Size::new(500.0, 300.0),
            scale: None,
        });
        let _ = app.update(Message::Shell(crate::shell::Event::At(
            id,
            Some([-900, 40]),
        )));
        let kept = app.layout.video_windows.expect("kept");
        assert_eq!(kept.popout, None, "the other kind has its own");
        assert_eq!(kept.pip.map(|place| place.position), Some([-900, 40]));
        let (size, at) = opens(&app, kept.pip, least).expect("a place");
        assert_eq!(at, [-900, 40]);
        assert!((size.width - 500.0).abs() < 1.0 && (size.height - 300.0).abs() < 1.0);
        // Minimized or maximized, the place it goes back to stands.
        let _ = app.update(Message::Shell(crate::shell::Event::At(id, None)));
        assert_eq!(app.layout.video_windows, Some(kept));
        // A window that's neither keeps nothing.
        let other = window::Id::unique();
        let _ = app.update(Message::Shell(crate::shell::Event::At(other, Some([1, 2]))));
        assert_eq!(app.layout.video_windows, Some(kept));
        assert_ne!(
            app.shell.position,
            Some([-900, 40]),
            "nor the main window's"
        );
    }

    #[test]
    fn a_window_kept_too_small_opens_at_its_least() {
        let (app, _folder) = crate::tests::preview();
        let kept = Place {
            width: 0,
            height: 1,
            position: [0, 0],
        };
        let least = Size::new(192.0, 108.0);
        assert_eq!(opens(&app, Some(kept), least), Some((least, [0, 0])));
    }

    #[test]
    fn after_a_lost_gpu_each_video_goes_back_to_its_own_place() {
        let (mut app, _folder) = crate::tests::preview();
        let size = Size::new(640.0, 360.0);
        let places = [Some([10, 20]), Some([700, 20]), None];
        for (key, at) in ["one", "two", "three"].into_iter().zip(places) {
            let _ = crate::call::popout::pop_out_at(&mut app, key.to_owned(), size, None);
            let id = app.call.popouts.last().expect("out").id;
            if let Some(at) = at {
                placed(&mut app, id, at);
            }
        }
        let _ = app.update(Message::Shell(crate::shell::Event::CloseLost));
        let lost = app.shell.lost.as_ref().expect("lost");
        let kept: Vec<_> = lost.popouts.iter().map(|popout| popout.at).collect();
        assert_eq!(kept, places);
    }

    #[test]
    fn with_one_monitor_there_is_no_other() {
        assert!(to_other(window::Id::unique()).is_none());
    }
}
