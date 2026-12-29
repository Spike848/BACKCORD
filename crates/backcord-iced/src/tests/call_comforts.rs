//! The dock's word on a Bluetooth headset, Call Summary's card and list, and
//! Pause Camera, Mic and Stream.

use backcord_core::{
    Endpoint, Endpoints,
    application::Action,
    chat::Command as Sent,
    sounds::Sound,
    voice::{self, CameraPhase, Phase},
};

use super::{
    calls::{in_call, in_real_call},
    change, interact, preview, shows,
};
use crate::{
    app::{App, Message},
    call::{Event, new_device},
    call_summary,
    settings::{Extra, call_rules_page::CallRules},
};

fn headset_says(app: &App) -> bool {
    shows(
        app,
        "While its microphone is in use, a Bluetooth headset plays everything in call quality.",
    )
}

/// The system lists a desk microphone and a Bluetooth headset's, the default.
fn list_headset(app: &mut App) {
    let device = |id: &str, hands_free| Endpoint {
        id: id.into(),
        name: id.into(),
        card: None,
        hardware: None,
        hands_free,
    };
    let _ = app.update(Message::Call(Event::NewDevice(new_device::Event::Listed(
        Endpoints {
            microphones: vec![device("desk", false), device("buds", true)],
            speakers: vec![],
            default_microphone: Some("buds".into()),
        },
    ))));
}

fn call(app: &mut App, command: voice::Command) {
    app.client.dispatch(Action::Voice(command));
    let _ = app.sync();
}

#[test]
fn a_bluetooth_headset_is_told_of_once() {
    let (mut app, folder) = preview();
    list_headset(&mut app);
    assert!(app.call.headset.is_none(), "nothing out of a call");
    call(&mut app, voice::Command::Join("lounge".into()));
    assert!(headset_says(&app));
    assert!(shows(&app, "Another Microphone"));
    interact(&mut app, |ui| {
        ui.click("Keep It").expect("the button");
    });
    assert!(!headset_says(&app));
    // Neither in the next call nor after a restart.
    call(&mut app, voice::Command::Leave);
    call(&mut app, voice::Command::Join("lounge".into()));
    assert!(!headset_says(&app));
    crate::layout::flush(folder.path());
    let kept = crate::layout::Layout::read(folder.path());
    assert!(kept.headsets_told.contains("buds"));
}

#[test]
fn choosing_another_microphone_answers_the_headsets_word() {
    let (mut app, _folder) = preview();
    list_headset(&mut app);
    call(&mut app, voice::Command::Join("lounge".into()));
    assert!(headset_says(&app));
    call(&mut app, voice::Command::Microphone("desk".into()));
    assert!(!headset_says(&app));
    // With the desk's chosen from the start there's nothing to say.
    let (mut app, _folder) = preview();
    list_headset(&mut app);
    call(&mut app, voice::Command::Microphone("desk".into()));
    call(&mut app, voice::Command::Join("lounge".into()));
    assert!(!headset_says(&app));
    assert!(app.layout.headsets_told.is_empty());
}

fn summary(app: &mut App, event: call_summary::Event) {
    let _ = app.update(Message::CallRules(crate::call_rules::Event::Summary(event)));
}

#[test]
fn a_call_that_ends_is_summed_up_only_with_its_plug_in_on() {
    let (mut app, _folder, _) = in_call();
    call(&mut app, voice::Command::Leave);
    assert!(app.layout.call_summaries.is_empty(), "off unless turned on");
    assert!(!shows(&app, "never dropped"));

    let (mut app, folder, room) = in_call();
    app.layout
        .prefs
        .mp4_on
        .insert(CallRules::CallSummary.key().to_owned(), true);
    let _ = app.sync();
    // Lost and back, then dropped and joined again by Anti-Disconnect.
    change(&mut app, |state| state.voice.phase = Phase::Reconnecting);
    change(&mut app, |state| state.voice.phase = Phase::Connected);
    change(&mut app, |state| {
        state.voice.phase = Phase::Disconnected;
        state.voice.room = None;
        state.rejoining = Some(room.clone());
    });
    assert!(app.layout.call_summaries.is_empty(), "it's the same call");
    change(&mut app, |state| {
        state.voice.phase = Phase::Connected;
        state.voice.room = Some(room.clone());
        state.rejoining = None;
    });
    let said = "2 drops · 2 reconnections";
    assert!(!shows(&app, said));
    call(&mut app, voice::Command::Leave);
    assert!(shows(&app, said));
    assert!(
        call_summary::subscription(&app).is_some(),
        "it goes by itself"
    );
    summary(&mut app, call_summary::Event::Over(0));
    assert!(shows(&app, said), "another card's time");
    summary(&mut app, call_summary::Event::Over(1));
    assert!(!shows(&app, said));
    assert!(
        call_summary::subscription(&app).is_none(),
        "no clock at rest"
    );

    crate::layout::flush(folder.path());
    let kept = crate::layout::Layout::read(folder.path()).call_summaries;
    assert_eq!(kept.len(), 1);
    assert_eq!((kept[0].drops, kept[0].reconnects), (2, 2));
    // Its settings list it, and empty the list.
    app.shell.frame.height = 2400.0;
    crate::window_bar::fit_window(&mut app);
    for event in [
        crate::settings::Event::Open(crate::settings::Section::Extras),
        crate::settings::Event::Extra(Some(Extra::CallRules(CallRules::CallSummary))),
    ] {
        let _ = app.update(Message::Settings(event));
    }
    assert!(shows(&app, "LATEST CALLS"));
    interact(&mut app, |ui| {
        ui.click("Clear the List").expect("the button");
    });
    assert!(app.layout.call_summaries.is_empty());
}

/// What the call was told of the microphone, the camera and the stream since
/// last asked: each by name, and whether it goes on.
fn told(app: &mut App) -> Vec<(&'static str, bool)> {
    std::mem::take(&mut app.client.sent)
        .into_iter()
        .filter_map(|sent| match sent {
            Sent::Voice(voice::Command::Mute(muted)) => Some(("microphone", !muted)),
            Sent::Voice(voice::Command::Video(on)) => Some(("camera", on)),
            Sent::Voice(voice::Command::PauseStream(still)) => Some(("stream", still.is_none())),
            _ => None,
        })
        .collect()
}

/// The call says which of the three are on.
fn on(app: &mut App, microphone: bool, camera: bool, stream: bool) {
    change(app, |state| {
        let voice = &mut state.voice;
        voice.muted = !microphone;
        voice.camera_phase = if camera {
            CameraPhase::On
        } else {
            CameraPhase::Off
        };
        if let Some(sharing) = &mut voice.sharing {
            sharing.showing.paused = !stream;
        }
    });
    app.client.sent.clear();
}

fn press(app: &mut App) {
    let count = app.keybinds.count;
    let _ = app.update(Message::Keybinds(
        count,
        crate::keybinds::Told::Toggled(backcord_core::keybinds::Action::PauseAll),
    ));
}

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
    (app, folder)
}

#[test]
fn everything_sent_goes_off_at_once_and_back() {
    let (mut app, _folder) = live();
    on(&mut app, true, true, true);
    press(&mut app);
    assert_eq!(
        told(&mut app),
        [("microphone", false), ("camera", false), ("stream", false)]
    );
    on(&mut app, false, false, false);
    press(&mut app);
    assert_eq!(
        told(&mut app),
        [("microphone", true), ("camera", true), ("stream", true)]
    );
    assert!(app.call.paused_all.is_none());
}

/// The sounds of muting and unmuting asked for since last asked.
fn mute_sounds() -> Vec<Sound> {
    let mut asked = crate::call::ASKED.take();
    asked.retain(|sound| matches!(sound, Sound::Mute | Sound::Unmute | Sound::Undeafen));
    asked
}

#[test]
fn pausing_everything_makes_no_sound_of_muting() {
    let (mut app, _folder) = live();
    on(&mut app, true, true, true);
    mute_sounds();
    press(&mut app);
    on(&mut app, false, false, false);
    press(&mut app);
    assert_eq!(mute_sounds(), []);
    // The Mute button keeps its own.
    on(&mut app, true, false, false);
    let _ = crate::call::update(&mut app, Event::Mute);
    assert_eq!(mute_sounds(), [Sound::Mute]);
    // Nor while the call connects, when it's how the call starts.
    change(&mut app, |state| state.voice.phase = Phase::Joining);
    app.layout.unmute_on_join = Some(true);
    app.layout.deafen_on_join = false;
    app.layout.hushed.clear();
    mute_sounds();
    press(&mut app);
    assert!(!crate::account::joins(&app).0, "it starts muted");
    press(&mut app);
    assert!(crate::account::joins(&app).0, "and unmuted again");
    assert_eq!(mute_sounds(), []);
}

#[test]
fn what_was_off_before_or_changed_by_hand_is_left_alone() {
    let (mut app, _folder) = live();
    // Muted before, it stays so.
    on(&mut app, false, true, true);
    press(&mut app);
    assert_eq!(told(&mut app), [("camera", false), ("stream", false)]);
    on(&mut app, false, false, false);
    press(&mut app);
    assert_eq!(told(&mut app), [("camera", true), ("stream", true)]);
    // Unmuted by hand and muted again meanwhile: theirs, not undone.
    on(&mut app, true, true, true);
    press(&mut app);
    on(&mut app, false, false, false);
    on(&mut app, true, false, false);
    on(&mut app, false, false, false);
    press(&mut app);
    assert_eq!(told(&mut app), [("camera", true), ("stream", true)]);
    // With nothing on there's nothing to turn off, nor to undo.
    on(&mut app, false, false, false);
    press(&mut app);
    press(&mut app);
    assert!(told(&mut app).is_empty());
}

#[test]
fn nothing_comes_back_on_in_the_next_call() {
    let (mut app, _folder) = live();
    on(&mut app, true, true, true);
    press(&mut app);
    on(&mut app, false, false, false);
    assert!(app.call.paused_all.is_some());
    change(&mut app, |state| {
        state.voice.phase = Phase::Disconnected;
        state.voice.room = None;
        state.voice.sharing = None;
    });
    assert!(app.call.paused_all.is_none());
    app.client.sent.clear();
    press(&mut app);
    assert!(told(&mut app).is_empty(), "out of a call it does nothing");
}
