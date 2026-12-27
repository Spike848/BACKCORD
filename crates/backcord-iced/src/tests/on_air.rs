//! This account's stream paused on a still picture, and Zoom for viewers:
//! the call's button, the stream's menu, the keybind and the tile's words.

use backcord_core::{
    chat::Command as Sent,
    stream_worker::{Still, View},
    voice,
};

use super::{calls::in_real_call, change, shows};
use crate::{
    app::{App, Message},
    call::{Event, Popup, on_air},
};

/// In a call, live.
fn live() -> (App, tempfile::TempDir) {
    let (mut app, folder) = in_real_call();
    change(&mut app, |state| {
        state.voice.sharing = Some(voice::Sharing {
            phase: voice::SharePhase::Live,
            frames: std::sync::Arc::new(backcord_core::frames::Frames::create(16, 16).unwrap()),
            viewers: vec![],
            blurred: false,
            showing: Default::default(),
        });
    });
    app.client.sent.clear();
    (app, folder)
}

fn press(app: &mut App, event: on_air::Event) {
    let _ = app.update(Message::Call(Event::OnAir(event)));
}

/// The pauses the call was told since last asked.
fn pauses(app: &mut App) -> Vec<Option<Still>> {
    std::mem::take(&mut app.client.sent)
        .into_iter()
        .filter_map(|sent| match sent {
            Sent::Voice(voice::Command::PauseStream(still)) => Some(still),
            _ => None,
        })
        .collect()
}

fn showing(app: &mut App, showing: voice::StreamShowing) {
    change(app, |state| {
        if let Some(sharing) = &mut state.voice.sharing {
            sharing.showing = showing;
        }
    });
}

#[test]
fn a_stream_pauses_as_chosen_and_says_so() {
    let (mut app, folder) = live();
    assert!(!shows(&app, "Stream paused"));
    press(&mut app, on_air::Event::Pause(true));
    // Its sound too, on the plain card, unless chosen otherwise.
    assert_eq!(pauses(&mut app), [Some(Still::default())]);
    showing(
        &mut app,
        voice::StreamShowing {
            paused: true,
            ..Default::default()
        },
    );
    assert!(shows(&app, "Stream paused"));
    // What's chosen while it's paused shows at once, and is kept.
    app.client.sent.clear();
    press(&mut app, on_air::Event::Heard(true));
    press(&mut app, on_air::Event::Picked(Some("still.png".into())));
    press(&mut app, on_air::Event::Picked(None));
    let chosen = Still {
        picture: Some("still.png".into()),
        heard: true,
    };
    let heard = Still {
        picture: None,
        heard: true,
    };
    assert_eq!(pauses(&mut app), [Some(heard), Some(chosen)]);
    crate::layout::flush(folder.path());
    let kept = crate::layout::Layout::read(folder.path()).voice;
    assert!(kept.stream_pause_heard);
    assert_eq!(kept.stream_pause_picture.as_deref(), Some("still.png"));
    // The keybind goes on with it.
    let count = app.keybinds.count;
    let _ = app.update(Message::Keybinds(
        count,
        crate::keybinds::Told::Toggled(backcord_core::keybinds::Action::ToggleStreamPause),
    ));
    assert_eq!(pauses(&mut app), [None]);
    // With no stream there's nothing to pause; the choice is still kept.
    change(&mut app, |state| state.voice.sharing = None);
    app.client.sent.clear();
    press(&mut app, on_air::Event::Pause(true));
    press(&mut app, on_air::Event::Plain);
    assert!(pauses(&mut app).is_empty());
    assert_eq!(app.layout.voice.stream_pause_picture, None);
}

#[test]
fn the_streams_menu_offers_the_pause_and_the_zoom() {
    let (mut app, _folder) = live();
    let _ = crate::call::update(&mut app, Event::Open(Popup::Live));
    for line in [
        "Pause its sound too",
        "Picture while paused",
        "A plain card with a pause sign",
        "Zoom for viewers",
    ] {
        assert!(shows(&app, line), "{line}");
    }
    assert!(!shows(&app, "Use the plain card"), "it's in use");
    press(&mut app, on_air::Event::View(Some(View::WHOLE)));
    let told = std::mem::take(&mut app.client.sent);
    assert!(told.iter().any(|sent| matches!(
        sent,
        Sent::Voice(voice::Command::StreamView(Some(view))) if *view == View::WHOLE
    )));
}

#[test]
fn the_tile_says_how_near_viewers_are() {
    let said = |paused, view| {
        on_air::said(voice::StreamShowing {
            paused,
            view,
            ..Default::default()
        })
    };
    let near = View {
        x: 0.5,
        y: 0.5,
        zoom: 2.0,
    };
    assert_eq!(said(false, None), None);
    assert_eq!(
        said(false, Some(near)).as_deref(),
        Some("Viewers see it 2.0× larger")
    );
    assert_eq!(
        said(false, Some(View::WHOLE)).as_deref(),
        Some("Viewers see all of it")
    );
    assert_eq!(said(true, Some(near)).as_deref(), Some("Stream paused"));
}
