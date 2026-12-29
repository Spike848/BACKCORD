//! What this account does with its stream from the call: the parts it hides,
//! its camera over it, the moments it marks, and the pause while the PC is
//! locked.

use std::sync::Arc;

use backcord_core::{
    chat::Command as Sent,
    keybinds::Action,
    on_air::{Area, Corner, Inset},
    voice::{self, Command},
};

use super::{calls::in_real_call, change, shows};
use crate::{
    app::{App, Message},
    call::{Event, Focus, Popup, on_air, stage::areas, stage::draw},
};

const BOX: Area = Area {
    left: 0.25,
    top: 0.25,
    right: 0.5,
    bottom: 0.5,
};

/// In a call, live.
fn live() -> (App, tempfile::TempDir) {
    let (mut app, folder) = in_real_call();
    share(&mut app);
    (app, folder)
}

fn share(app: &mut App) {
    change(app, |state| {
        state.voice.sharing = Some(voice::Sharing {
            phase: voice::SharePhase::Live,
            frames: Arc::new(backcord_core::frames::Frames::create(16, 16).unwrap()),
            viewers: vec![],
            blurred: false,
            showing: Default::default(),
        });
    });
    app.client.sent.clear();
}

fn call(app: &mut App, event: Event) {
    let _ = app.update(Message::Call(event));
}

/// What the call was told since last asked.
fn told(app: &mut App) -> Vec<Command> {
    std::mem::take(&mut app.client.sent)
        .into_iter()
        .filter_map(|sent| match sent {
            Sent::Voice(command) => Some(command),
            _ => None,
        })
        .collect()
}

/// The areas the stream was told to hide since last asked.
fn hides(app: &mut App) -> Vec<Vec<Area>> {
    told(app)
        .into_iter()
        .filter_map(|command| match command {
            Command::StreamAreas(areas) => Some(areas),
            _ => None,
        })
        .collect()
}

/// Whether the stream was paused, or let go on, since last asked.
fn pauses(app: &mut App) -> Vec<bool> {
    told(app)
        .into_iter()
        .filter_map(|command| match command {
            Command::PauseStream(still) => Some(still.is_some()),
            _ => None,
        })
        .collect()
}

#[test]
fn parts_of_the_stream_hide_until_taken_off_or_it_ends() {
    let (mut app, _folder) = live();
    call(&mut app, Event::Open(Popup::Live));
    assert!(shows(&app, "Hide parts of the stream"));
    call(&mut app, Event::Areas(areas::Event::Open(true)));
    assert!(areas::shown(&app));
    assert!(app.call.focus == Some(Focus::OwnScreen));
    assert!(app.call.popup.is_none());
    call(&mut app, Event::Areas(areas::Event::Hide(vec![BOX])));
    assert_eq!(hides(&mut app), [vec![BOX]]);
    // Done drawing them, and another tile large, they still hide.
    call(&mut app, Event::Areas(areas::Event::Open(false)));
    call(&mut app, Event::Focus(None));
    assert!(!areas::shown(&app));
    assert_eq!(app.call.areas.count(), 1);
    assert!(hides(&mut app).is_empty());
    call(&mut app, Event::Open(Popup::Live));
    assert!(shows(&app, "Hidden parts: 1"));
    // Another stream has none.
    share(&mut app);
    assert_eq!(app.call.areas.count(), 0);
}

#[test]
fn the_boxes_and_the_pen_are_never_out_together() {
    let (mut app, _folder) = live();
    call(&mut app, Event::Draw(draw::Event::Open(true)));
    call(&mut app, Event::Areas(areas::Event::Open(true)));
    assert!(areas::shown(&app) && !draw::shown(&app));
    call(&mut app, Event::Draw(draw::Event::Open(true)));
    assert!(draw::shown(&app) && !areas::shown(&app));
    // Nor over a stream that shows nothing of the screen.
    call(&mut app, Event::Draw(draw::Event::Open(false)));
    change(&mut app, |state| {
        state.voice.sharing.as_mut().unwrap().showing.paused = true;
    });
    call(&mut app, Event::Areas(areas::Event::Open(true)));
    assert!(!areas::shown(&app));
}

#[test]
fn the_camera_shows_over_the_stream_only_as_chosen() {
    let (mut app, folder) = live();
    let chosen = backcord_core::stream_camera::chosen;
    app.layout.voice.play_volumes();
    assert_eq!(chosen(), None, "off by default");
    call(&mut app, Event::Open(Popup::Camera));
    assert!(shows(&app, "Show over my stream") && !shows(&app, "Corner"));
    call(&mut app, Event::OnAir(on_air::Event::Camera(true)));
    let mut inset = Inset {
        corner: Corner::BottomRight,
        percent: crate::layout::CAMERA_SIZE,
    };
    assert_eq!(chosen(), Some(inset));
    assert!(shows(&app, "Bottom right") && shows(&app, "Medium"));
    let corner = on_air::Event::CameraCorner(Corner::TopLeft);
    call(&mut app, Event::OnAir(corner));
    call(&mut app, Event::OnAir(on_air::Event::CameraSize(35)));
    inset = Inset {
        corner: Corner::TopLeft,
        percent: 35,
    };
    assert_eq!(chosen(), Some(inset));
    // It never turns the camera on by itself.
    let films = |command: &Command| matches!(command, Command::Video(_));
    assert!(!told(&mut app).iter().any(films));
    crate::layout::flush(folder.path());
    let kept = crate::layout::Layout::read(folder.path()).voice;
    assert_eq!(kept.stream_inset(), Some(inset));
    call(&mut app, Event::OnAir(on_air::Event::Camera(false)));
    assert_eq!(chosen(), None);
}

#[test]
fn a_moment_is_kept_with_a_clip_where_clipping_is_on() {
    let (mut app, folder) = live();
    app.layout.clips.enabled = false;
    app.layout.clips.folder = Some(folder.path().to_owned());
    let count = app.keybinds.count;
    let _ = app.update(Message::Keybinds(
        count,
        crate::keybinds::Told::Toggled(Action::MarkMoment),
    ));
    assert_eq!(app.layout.stream_moments.len(), 1);
    assert_eq!(app.layout.stream_moments[0].clip, None);
    let clips = |app: &mut App| {
        let own = |command| match command {
            Command::ClipOwn(path) => Some(path),
            _ => None,
        };
        told(app).into_iter().filter_map(own).collect::<Vec<_>>()
    };
    assert!(clips(&mut app).is_empty());
    app.layout.clips.enabled = true;
    call(&mut app, Event::Mark);
    let asked = clips(&mut app);
    assert_eq!(asked.len(), 1);
    assert_eq!(app.layout.stream_moments[1].clip.as_ref(), asked.first());
    assert_eq!(app.call.live.marked, 2);
    crate::layout::flush(folder.path());
    let kept = crate::layout::Layout::read(folder.path());
    assert_eq!(kept.stream_moments, app.layout.stream_moments);
    // Another stream counts from none; with no stream there's nothing to mark.
    share(&mut app);
    assert_eq!(app.call.live.marked, 0);
    change(&mut app, |state| state.voice.sharing = None);
    call(&mut app, Event::Mark);
    assert_eq!(app.layout.stream_moments.len(), 2);
}

/// Has the worker say the stream is `paused`.
fn shown_paused(app: &mut App, paused: bool) {
    change(app, |state| {
        state.voice.sharing.as_mut().unwrap().showing.paused = paused;
    });
}

#[test]
fn a_locked_pc_pauses_the_stream_where_chosen_and_it_goes_on_after() {
    let (mut app, _folder) = live();
    let _ = on_air::locked(&mut app, true);
    assert!(pauses(&mut app).is_empty(), "off by default");
    let _ = on_air::locked(&mut app, false);
    call(&mut app, Event::OnAir(on_air::Event::Locks(true)));
    let _ = on_air::locked(&mut app, true);
    assert_eq!(pauses(&mut app), [true]);
    shown_paused(&mut app, true);
    let _ = on_air::locked(&mut app, false);
    assert_eq!(pauses(&mut app), [false]);
    // One paused by hand stays paused.
    let _ = on_air::locked(&mut app, true);
    let _ = on_air::locked(&mut app, false);
    assert!(pauses(&mut app).is_empty());
    // So does one paused again by hand while the PC was locked.
    shown_paused(&mut app, false);
    let _ = on_air::locked(&mut app, true);
    call(&mut app, Event::OnAir(on_air::Event::Pause(true)));
    let _ = on_air::locked(&mut app, false);
    assert_eq!(pauses(&mut app), [true, true]);
}
