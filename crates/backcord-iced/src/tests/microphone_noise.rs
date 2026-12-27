//! Each microphone's own noise settings: off by default, taken as the
//! microphone in use changes, kept in `layout.json` and put back by Reset.

use backcord_core::{application::Action, noise::Suppressor, voice};

use super::{
    change, preview,
    settings::{open, stored},
    shows, start,
};
use crate::{
    app::Message,
    settings::{Drop, Event, Section, voice::Event as VoiceEvent},
};

const SWITCH: &str = "Each microphone keeps its own noise settings";

#[test]
fn each_microphone_keeps_its_own_noise_settings() {
    let (mut app, folder) = preview();
    let _volumes = crate::layout::tests::hold_volumes();
    let voice = |event| Message::Settings(Event::Voice(event));
    let device = |id: &str, name: &str| voice::Device {
        id: id.into(),
        name: name.into(),
    };
    change(&mut app, |state| state.discord_linked = true);
    open(&mut app, Section::Voice);
    // Once the page has asked for the system's own.
    change(&mut app, |state| {
        state.voice.microphones = vec![device("1", "Yeti"), device("2", "Headset")];
        state.voice.microphone = Some("1".into());
    });
    assert!(!shows(&app, SWITCH), "simplified");
    let _ = app.update(voice(VoiceEvent::Advanced(true)));
    assert!(shows(&app, SWITCH));
    // Off, a microphone changes nothing.
    let _ = app.update(voice(VoiceEvent::Noise(1)));
    let _ = app.update(voice(VoiceEvent::Device(Drop::Microphone, 1)));
    assert_eq!(
        app.layout.voice.noise_suppression,
        Suppressor::RNNoise,
        "the same for all"
    );
    assert!(app.layout.voice.microphone_noise.is_empty());

    let _ = app.update(voice(VoiceEvent::NoisePerMicrophone(true)));
    assert!(shows(&app, "The noise settings here are those of Headset."));
    // Chosen in Settings, the Yeti starts with the Headset's.
    let _ = app.update(voice(VoiceEvent::Device(Drop::Microphone, 0)));
    assert!(shows(&app, "The noise settings here are those of Yeti."));
    assert_eq!(app.layout.voice.noise_suppression, Suppressor::RNNoise);
    let _ = app.update(voice(VoiceEvent::Noise(2)));
    assert_eq!(backcord_core::noise::chosen(), Suppressor::Off);
    // Taken otherwise, as the call's own menu and new devices do.
    app.client
        .dispatch(Action::Voice(voice::Command::Microphone("2".into())));
    let _ = app.sync();
    assert_eq!(app.layout.voice.noise_suppression, Suppressor::RNNoise);
    assert_eq!(backcord_core::noise::chosen(), Suppressor::RNNoise);
    let kept = stored(&folder);
    assert_eq!(kept["noise_suppression"], "rnnoise");
    assert_eq!(kept["microphone_noise"][0]["name"], "Headset");
    assert_eq!(
        kept["microphone_noise"][1]["settings"]["noise_suppression"],
        "off"
    );
    let again = start(&folder, true);
    assert!(again.layout.voice.noise_per_microphone);
    assert_eq!(
        again.layout.voice.microphone_noise,
        app.layout.voice.microphone_noise
    );
    drop(again);

    // In a chat window the call's microphone brings its settings, and
    // nothing is written there.
    app.client.app.state.voice.microphones = vec![device("1", "Yeti"), device("2", "Headset")];
    app.client.app.state.voice.microphone = Some("1".into());
    crate::layout::follow_microphone_noise(&mut app, false);
    assert_eq!(app.layout.voice.noise_suppression, Suppressor::Off);
    assert_eq!(backcord_core::noise::chosen(), Suppressor::Off);
    assert_eq!(stored(&folder)["noise_suppression"], "rnnoise");
    app.client.app.state.voice.microphone = Some("2".into());
    crate::layout::follow_microphone_noise(&mut app, false);
    assert_eq!(app.layout.voice.noise_suppression, Suppressor::RNNoise);

    // Off again, the settings in force stay, and the others wait.
    let _ = app.update(voice(VoiceEvent::NoisePerMicrophone(false)));
    let _ = app.update(voice(VoiceEvent::Device(Drop::Microphone, 0)));
    assert_eq!(app.layout.voice.noise_suppression, Suppressor::RNNoise);
    assert_eq!(app.layout.voice.microphone_noise.len(), 2);
    let _ = app.update(voice(VoiceEvent::Reset));
    assert!(app.layout.voice.microphone_noise.is_empty());
    assert!(stored(&folder)["microphone_noise"].is_null());
}
