//! Voice & video in Settings: devices, sounds, push to talk's key and the
//! other keybinds, the microphone's test and effects, and clips.

use backcord_core::voice;
use iced::keyboard::{Key, Location, key};

use super::{
    change, interact, present, preview,
    settings::{clips_listed, open, stored},
    shows, start,
};
use crate::{
    app::{App, Message},
    settings::{Event, Section, voice::Event as VoiceEvent},
};

/// Settings on Clips, its folder read.
fn open_clips(app: &mut App) {
    app.shell.frame.height = 2400.0;
    crate::window_bar::fit_window(app);
    let task = app.update(Message::Settings(Event::Open(Section::Clips)));
    super::bring(app, task, clips_listed);
}

/// Disable All Notification Sounds, in Notifications and in the tray's
/// menu, silences every sound and is kept; each sound's own volume stays.
#[test]
fn disable_all_notification_sounds_silences_every_sound() {
    use crate::desktop::{Heard, TrayChoice};
    use backcord_core::sounds::Sound;
    let (mut app, folder) = preview();
    app.layout.voice.each_sound.insert(Sound::Join, 40);
    open(&mut app, Section::Notifications);
    assert!(
        Sound::ALL
            .iter()
            .all(|&sound| crate::call::audible(&app, sound))
    );
    interact(&mut app, |ui| {
        ui.click("Disable All Notification Sounds")
            .expect("the switch");
    });
    assert!(app.layout.prefs.disable_all_sounds);
    assert_eq!(stored(&folder)["disable_all_sounds"], true);
    assert!(
        Sound::ALL
            .iter()
            .all(|&sound| !crate::call::audible(&app, sound)),
        "none plays"
    );
    assert_eq!(app.layout.voice.each_sound.get(&Sound::Join), Some(&40));
    // The tray's row turns them back on.
    let _ = app.update(Message::Shell(crate::shell::Event::Heard(Heard::Tray(
        TrayChoice::Sounds,
    ))));
    assert!(!app.layout.prefs.disable_all_sounds);
    assert_eq!(stored(&folder)["disable_all_sounds"], false);
    assert!(crate::call::audible(&app, Sound::Message));
}

/// A file chosen for a sound under Discord's makes a preset that plays it
/// for that sound alone, kept across a restart; deleting the preset plays
/// Discord's again and lets go of its copy.
#[test]
fn a_file_chosen_for_a_sound_makes_a_preset_that_deleting_lets_go() {
    use backcord_core::sounds::Sound;
    let (mut app, folder) = preview();
    open(&mut app, Section::Notifications);
    let root = folder.path();
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing/fixtures");
    assert!(crate::settings::copy_sound(root, &fixtures.join("../fake_discord.ts")).is_err());
    let chosen = crate::settings::copy_sound(root, &fixtures.join("soundboard-tone.mp3"))
        .expect("an MP3 BACKCORD plays");
    assert_eq!(chosen.name, "soundboard-tone.mp3");
    let copy = root.join("sounds").join(&chosen.file);
    assert!(copy.exists());
    let _ = app.update(Message::Settings(Event::SoundPicked(
        6,
        None,
        Some(Ok(chosen.clone())),
    )));
    let voice = &app.layout.voice;
    assert_eq!(voice.sound_preset, Some(0));
    assert_eq!(voice.sound_presets[0].name, "Preset 1");
    assert_eq!(voice.sound_presets[0].files[&Sound::Message], chosen);
    assert_eq!(voice.sound_file(root, Sound::Message), Some(copy.clone()));
    assert_eq!(voice.sound_file(root, Sound::Join), None);
    assert!(shows(&app, "soundboard-tone.mp3"));
    let again = start(&folder, true);
    assert_eq!(
        again.layout.voice.sound_presets,
        app.layout.voice.sound_presets
    );
    assert_eq!(again.layout.voice.sound_preset, Some(0));
    interact(&mut app, |ui| {
        ui.click("Delete preset").expect("the button");
    });
    assert!(app.layout.voice.sound_presets.is_empty());
    assert_eq!(app.layout.voice.sound_preset, None);
    assert!(!copy.exists(), "no preset chooses it");
}

#[test]
fn a_device_chosen_in_voice_settings_is_the_one_used() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        let device = |id: &str, name: &str| voice::Device {
            id: id.into(),
            name: name.into(),
        };
        state.voice.microphones = vec![device("mic-a", "Desk"), device("mic-b", "Headset")];
        state.voice.microphone = Some("mic-a".into());
    });
    open(&mut app, Section::Voice);
    assert!(shows(&app, "Desk"), "the one chosen");
    assert!(!shows(&app, "Headset"), "the rest only in the list");
    interact(&mut app, |ui| {
        ui.click("Desk").expect("the dropdown");
    });
    interact(&mut app, |ui| {
        ui.click("Headset").expect("its option");
    });
    assert_eq!(
        app.client.state().voice.microphone.as_deref(),
        Some("mic-b")
    );
    assert!(
        app.win.settings.get().is_some_and(|s| s.open.is_none()),
        "closed"
    );
}

#[test]
fn the_soundboard_volume_moves_with_its_drag() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| state.discord_linked = true);
    open(&mut app, Section::Voice);
    assert!(shows(&app, "Soundboard volume"));
    assert!(!shows(&app, "37%"));
    let voice = |event| Message::Settings(Event::Voice(event));
    let _ = app.update(voice(VoiceEvent::SoundboardVolume(37, false)));
    assert!(shows(&app, "37%"), "the slider follows the drag");
    // Let go, what the drag left is sent, not what the slider was built
    // with, and the slider shows the core's volume again.
    let _ = app.update(voice(VoiceEvent::SoundboardVolume(80, true)));
    assert!(
        app.win
            .settings
            .get()
            .is_some_and(|settings| settings.voice.soundboard.is_none())
    );
    assert!(!shows(&app, "37%"));
}

/// The soundboard plays where calls do until other speakers are chosen for
/// it; ones that aren't connected show so, and stay chosen.
#[test]
fn the_soundboard_has_its_own_speakers() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| state.discord_linked = true);
    open(&mut app, Section::Voice);
    change(&mut app, |state| {
        state.voice.speakers = [("headset", "Headset"), ("desk", "Desk Speakers")]
            .map(|(id, name)| voice::Device {
                id: id.into(),
                name: name.into(),
            })
            .into();
        state.voice.speaker = Some("headset".into());
    });
    assert!(shows(&app, "SOUNDBOARD PLAYS ON"));
    assert!(shows(&app, "Same as calls"));
    let choose = |row| Message::Settings(Event::Voice(VoiceEvent::SoundboardSpeaker(row)));
    let chosen = |app: &App| app.client.state().voice.soundboard_speaker.clone();
    let _ = app.update(choose(2));
    assert_eq!(chosen(&app).as_deref(), Some("desk"));
    assert!(shows(&app, "Desk Speakers"));
    assert_eq!(app.client.state().voice.speaker.as_deref(), Some("headset"));
    change(&mut app, |state| state.voice.speakers.truncate(1));
    assert!(shows(&app, "Chosen device (not connected)"));
    let _ = app.update(choose(2));
    assert_eq!(chosen(&app).as_deref(), Some("desk"), "its own row");
    let _ = app.update(choose(0));
    assert_eq!(chosen(&app), None);
}

#[test]
fn a_recorded_push_to_talk_key_is_named_and_kept() {
    use crate::settings::keybinds::recorded;
    use iced::keyboard::key::{Code, Physical};
    let v = recorded(
        &Key::Character("v".into()),
        Physical::Code(Code::KeyV),
        Location::Standard,
    )
    .expect("a key");
    assert_eq!(v.name, "V");
    if cfg!(target_os = "linux") {
        assert_eq!(v.scancode, 47, "evdev's, as winit gives it");
        assert_eq!(v.trigger.as_deref(), Some("v"));
    }
    let ctrl = recorded(
        &Key::Named(key::Named::Control),
        Physical::Code(Code::ControlRight),
        Location::Right,
    )
    .expect("a key");
    assert_eq!(ctrl.name, "Right Ctrl");
    if cfg!(target_os = "linux") {
        assert_eq!(ctrl.trigger.as_deref(), Some("Control_R"));
    }

    let (mut app, folder) = preview();
    open(&mut app, Section::Voice);
    interact(&mut app, |ui| {
        ui.click("Push to talk").expect("the input mode");
    });
    interact(&mut app, |ui| {
        ui.click("Record keybind").expect("the button");
    });
    assert!(app.recording_keybind());
    assert!(shows(&app, "Press a key..."));
    // The keys pressed together are the keybind once they're all up, and
    // show as they're pressed.
    let heard = |key: &backcord_core::keybinds::Key, pressed| {
        Message::Settings(Event::Heard(crate::settings::keybinds::Heard::Key {
            key: key.clone(),
            pressed,
            escape: false,
        }))
    };
    let _ = app.update(heard(&ctrl, true));
    let _ = app.update(heard(&v, true));
    assert!(shows(&app, "Right Ctrl + V") || shows(&app, "Ctrl + V"));
    let _ = app.update(heard(&v, false));
    assert!(app.recording_keybind(), "a key is still down");
    let _ = app.update(heard(&ctrl, false));
    assert!(!app.recording_keybind());
    assert!(shows(&app, "Edit keybind"));
    let layout = stored(&folder);
    assert_eq!(layout["input_mode"], "push_to_talk");
    assert_eq!(layout["push_to_talk_key"]["name"], "V");
    assert_eq!(layout["push_to_talk_key"]["with"][0]["name"], "Right Ctrl");
    // Escape, pressed first, stops without changing it.
    interact(&mut app, |ui| {
        ui.click("Edit keybind").expect("the button");
    });
    let escape = backcord_core::keybinds::Key {
        scancode: 1,
        name: "Escape".into(),
        trigger: None,
    };
    let _ = app.update(Message::Settings(Event::Heard(
        crate::settings::keybinds::Heard::Key {
            key: escape,
            pressed: true,
            escape: true,
        },
    )));
    assert!(!app.recording_keybind());
    assert_eq!(stored(&folder)["push_to_talk_key"]["name"], "V");
    // Where the key works, as its watcher tells from its own thread,
    // shows without anything else happening; a word from a watcher gone
    // since doesn't.
    let told = app.keybinds.count;
    let status = |reach| {
        crate::keybinds::Told::Status(backcord_core::keybinds::Status {
            reach,
            given: Default::default(),
        })
    };
    let everywhere = "Hold the key in any app to talk.";
    let _ = app.update(Message::Keybinds(
        told,
        status(backcord_core::keybinds::Reach::Everywhere),
    ));
    assert!(shows(&app, everywhere));
    let focused = backcord_core::keybinds::Reach::Focused("Your desktop has no global keys");
    let _ = app.update(Message::Keybinds(told - 1, status(focused.clone())));
    assert!(shows(&app, everywhere));
    // Kept while Settings are closed, for when they open.
    let _ = app.close_settings();
    let _ = app.update(Message::Keybinds(told, status(focused)));
    open(&mut app, Section::Voice);
    assert!(shows(
        &app,
        "Your desktop has no global keys, so push to talk works only while BACKCORD's window is in front."
    ));
    let again = start(&folder, true);
    assert_eq!(
        again
            .layout
            .voice
            .push_to_talk_key
            .as_ref()
            .map(backcord_core::keybinds::Shortcut::name),
        Some("Ctrl + V".to_owned())
    );
}

/// Mouse 4 pressed, for the listener that goes back through the rooms, if
/// the window has it now; whether it does.
fn mouse_4_goes_back(app: &mut App) -> bool {
    use std::hash::Hasher as _;

    use iced::futures::{FutureExt as _, StreamExt as _, stream};
    use iced_runtime::futures::subscription::{Event as Said, Hasher, Recipe, into_recipes};

    fn id(recipe: &dyn Recipe<Output = Message>) -> u64 {
        let mut hasher = Hasher::default();
        recipe.hash(&mut hasher);
        hasher.finish()
    }
    let history = into_recipes(crate::window_bar::history_keys());
    let history = id(history[0].as_ref());
    let Some(listener) = into_recipes(app.subscription())
        .into_iter()
        .find(|recipe| id(recipe.as_ref()) == history)
    else {
        return false;
    };
    let press = Said::Interaction {
        window: iced::window::Id::unique(),
        event: iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Back)),
        status: iced::event::Status::Ignored,
    };
    let said = listener
        .stream(stream::iter([press]).boxed())
        .collect::<Vec<Message>>()
        .now_or_never()
        .expect("nothing to wait for");
    assert_eq!(said.len(), 1, "one press, one step back");
    for message in said {
        let _ = app.update(message);
    }
    true
}

/// Mouse 4 recorded as a keybind is the keybind's alone: the room stays,
/// and once it's recorded the button goes back again.
#[test]
fn mouse_4_goes_back_but_not_while_a_keybind_is_recorded() {
    use crate::settings::keybinds::{Heard, Target};
    let (mut app, _folder) = preview();
    let selected = |app: &App| app.client.state().selected.clone();
    let first = selected(&app);
    interact(&mut app, |ui| {
        ui.click("games").expect("the games channel");
    });
    let games = selected(&app);
    assert_ne!(games, first);

    open(&mut app, Section::Voice);
    let _ = app.update(Message::Settings(Event::Record(Target::Talk, true)));
    assert!(app.recording_keybind());
    assert!(!mouse_4_goes_back(&mut app), "it may be the keybind");
    assert_eq!(selected(&app), games);
    for pressed in [true, false] {
        let _ = app.update(Message::Settings(Event::Heard(Heard::Key {
            key: backcord_core::keybinds::Key {
                scancode: 0xFFFF_0004,
                name: "Mouse 4".into(),
                trigger: None,
            },
            pressed,
            escape: false,
        })));
    }
    assert!(!app.recording_keybind());
    let _ = app.close_settings();
    assert_eq!(selected(&app), games, "recording it moved nothing");

    assert!(mouse_4_goes_back(&mut app), "recorded: heard again");
    assert_eq!(selected(&app), first);
}

#[test]
fn keybinds_are_added_chosen_recorded_and_removed() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Keybinds);
    // The page's list of the window's own shortcuts names Toggle Deafen too:
    // searched for nothing it has, so what shows is the person's keybinds'.
    let _ = app.update(Message::Settings(Event::ShortcutSearch("zzqx".into())));
    assert!(!shows(&app, "Toggle Deafen"));
    assert!(shows(&app, "Add a Keybind"));
    interact(&mut app, |ui| {
        ui.click("Add a Keybind").expect("the button");
    });
    assert!(shows(
        &app,
        "This action doesn't do anything! Please choose one from the drop down."
    ));
    let keybind = |event| Message::Settings(Event::Keybind(event));
    use crate::settings::keybinds::{Event as KeybindEvent, Heard, Target};
    let deafen = backcord_core::keybinds::Action::OFFERED
        .iter()
        .position(|&action| action == backcord_core::keybinds::Action::ToggleDeafen)
        .unwrap();
    let _ = app.update(keybind(KeybindEvent::Action(0, deafen)));
    assert!(shows(&app, "Toggle Deafen"));
    assert!(app.hears_shortcuts());
    let _ = app.update(Message::Settings(Event::Record(Target::Row(0), true)));
    assert!(app.recording_keybind());
    assert!(!app.hears_shortcuts(), "Ctrl+R may be the keybind");
    let d = backcord_core::keybinds::Key {
        scancode: 32,
        name: "D".into(),
        trigger: Some("d".into()),
    };
    for pressed in [true, false] {
        let _ = app.update(Message::Settings(Event::Heard(Heard::Key {
            key: d.clone(),
            pressed,
            escape: false,
        })));
    }
    assert!(!app.recording_keybind());
    assert!(app.hears_shortcuts(), "recorded: Ctrl+R restarts again");
    let layout = stored(&folder);
    assert_eq!(layout["keybinds"][0]["action"], "toggle_deafen");
    assert_eq!(layout["keybinds"][0]["keys"]["name"], "D");
    assert_eq!(layout["keybinds"][0]["id"], 1);
    // The watcher watches it: a toggle from it deafens.
    assert!(
        app.keybinds
            .watched
            .iter()
            .any(|watched| watched.id == "keybind-1")
    );
    // As the account card's button: out of a call, the next one starts
    // deafened.
    let deafened =
        |app: &crate::app::App| (app.client.state().voice.deafened, app.layout.deafen_on_join);
    let before = deafened(&app);
    let _ = app.update(Message::Keybinds(
        app.keybinds.count,
        crate::keybinds::Told::Toggled(backcord_core::keybinds::Action::ToggleDeafen),
    ));
    assert_ne!(deafened(&app), before);
    // Its switch turns it off, keeping its action and keys, and on again.
    assert!(shows(
        &app,
        "Toggle your speaker's playback on and off. Also disables your microphone while deafened."
    ));
    let _ = app.update(keybind(KeybindEvent::Enable(0, false)));
    assert_eq!(stored(&folder)["keybinds"][0]["disabled"], true);
    assert_eq!(stored(&folder)["keybinds"][0]["keys"]["name"], "D");
    assert!(app.keybinds.watched.is_empty(), "not watched while off");
    let _ = app.update(keybind(KeybindEvent::Enable(0, true)));
    assert!(stored(&folder)["keybinds"][0].get("disabled").is_none());
    assert_eq!(app.keybinds.watched.len(), 1);
    let _ = app.update(keybind(KeybindEvent::Remove(0)));
    assert!(!shows(&app, "Toggle Deafen"));
    assert_eq!(stored(&folder)["keybinds"], serde_json::json!([]));
    assert!(app.keybinds.watched.is_empty());
}

/// Two keybinds with the same keys say so, each naming the other, on the
/// Keybinds page and under push to talk's key; one switched off doesn't.
#[test]
fn keybinds_with_the_same_keys_say_so() {
    use backcord_core::keybinds::{Action, Binding, Key, Shortcut};
    let (mut app, _folder) = preview();
    let keys = |scancode, name: &str| {
        Shortcut::new(vec![Key {
            scancode,
            name: name.into(),
            trigger: None,
        }])
    };
    let row = |id, action, keys| Binding {
        id,
        action,
        keys,
        disabled: false,
    };
    app.layout.keybinds = vec![
        row(1, Action::ToggleMute, keys(32, "D")),
        row(2, Action::ToggleDeafen, keys(32, "D")),
        row(3, Action::ToggleCamera, keys(50, "M")),
    ];
    app.layout.voice.push_to_talk_key = keys(47, "V");
    open(&mut app, Section::Keybinds);
    let same =
        |name: &str| format!("These keys are also set for: {name}. Pressing them does both.");
    assert!(shows(&app, &same("Toggle Deafen")));
    assert!(shows(&app, &same("Toggle Mute")));
    assert!(!present(&app, &same("Toggle Camera")));
    app.layout.keybinds[1].disabled = true;
    assert!(!present(&app, &same("Toggle Deafen")));
    // Push to talk's own key counts only in push to talk.
    app.layout.keybinds[2].keys = keys(47, "V");
    let talk = |app: &crate::app::App| {
        crate::settings::keybinds::same_keys_note(
            &app.layout,
            crate::settings::keybinds::Target::Talk,
        )
    };
    app.layout.voice.input_mode = crate::layout::InputMode::VoiceActivity;
    assert_eq!(talk(&app), None);
    app.layout.voice.input_mode = crate::layout::InputMode::PushToTalk;
    assert_eq!(talk(&app), Some(same("Toggle Camera")));
}

/// A call going on in Lounge, joined as the preview joins, unmuted
/// unless `muted`: after the join, which turns the microphone on.
fn in_a_call(app: &mut App, muted: bool) {
    for command in [
        voice::Command::Join("lounge".into()),
        voice::Command::Mute(muted),
    ] {
        app.client
            .dispatch(backcord_core::application::Action::Voice(command));
        let _ = app.sync();
    }
    let voice = &app.client.state().voice;
    assert_eq!(
        (voice.active(), voice.muted, voice.deafened),
        (true, muted, false)
    );
}

fn testing(app: &App) -> bool {
    app.win
        .settings
        .get()
        .is_some_and(|settings| settings.voice.testing && settings.voice.gate.is_some())
}

/// The call's microphone giving nothing: the dock says why, with Windows'
/// settings where Windows mutes it, until dismissed; another trouble says
/// itself again, and RNNoise takes over from a DeepFilterNet too heavy.
#[test]
fn the_dock_says_what_is_wrong_with_the_calls_microphone() {
    use backcord_core::{noise::Suppressor, voice::Silence};
    let (mut app, _folder) = preview();
    in_a_call(&mut app, false);
    let muted =
        "Well, it looks like your input device is muted in Windows settings. Let's fix that!";
    assert!(!shows(&app, muted));
    change(&mut app, |state| {
        state.voice.silence = Some(Silence::SystemMuted);
    });
    assert!(shows(&app, muted));
    assert!(shows(&app, "Visit Windows settings"));
    let put_away = Message::Call(crate::call::Event::Microphone(
        crate::call::microphone_notice::Event::Dismiss,
    ));
    let _ = app.update(put_away);
    assert!(!shows(&app, muted));
    change(&mut app, |state| {
        state.voice.silence = Some(Silence::NoInput);
    });
    assert!(shows(
        &app,
        "BACKCORD isn't detecting any input from your mic."
    ));
    assert!(!shows(&app, "Visit Windows settings"));
    change(&mut app, |state| {
        state.voice.silence = None;
        state.voice.speakers_away = true;
    });
    assert!(shows(
        &app,
        "Your speakers went away: the default ones are used until they're back."
    ));
    change(&mut app, |state| {
        state.voice.speakers_away = false;
        state.voice.struggling = true;
    });
    interact(&mut app, |ui| {
        ui.click("Use RNNoise").expect("the lighter one");
    });
    assert_eq!(app.layout.voice.noise_suppression, Suppressor::RNNoise);
}

/// The voice sent distorting: the dock says so while unmuted, until
/// dismissed, and what looks for it is off until its switch is on.
#[test]
fn the_dock_says_when_the_voice_sent_distorts() {
    let (mut app, folder) = preview();
    let _volumes = crate::layout::tests::hold_volumes();
    assert!(!app.layout.voice.clip_hint, "off unless turned on");
    in_a_call(&mut app, false);
    let loud = "Your voice is too loud, and distorts.";
    change(&mut app, |state| state.voice.clipping = true);
    assert!(shows(&app, loud));
    change(&mut app, |state| state.voice.muted = true);
    assert!(!shows(&app, loud), "muted, nobody hears it");
    change(&mut app, |state| state.voice.muted = false);
    let _ = app.update(Message::Call(crate::call::Event::Microphone(
        crate::call::microphone_notice::Event::Dismiss,
    )));
    assert!(!shows(&app, loud));
    // Its switch is in Voice & video.
    open(&mut app, Section::Voice);
    let _ = app.update(Message::Settings(Event::Voice(VoiceEvent::ClipHint(true))));
    assert!(backcord_core::volume::clip_hint());
    assert_eq!(stored(&folder)["clip_hint"], true);
    let _ = app.update(Message::Settings(Event::Voice(VoiceEvent::ClipHint(false))));
    assert!(!backcord_core::volume::clip_hint());
}

/// The order of devices, in advanced mode: those listed are added, moved
/// and removed, the system's default can't be, and it's kept; one that
/// isn't connected stays, saying so.
#[test]
fn devices_are_ranked_in_voice_settings() {
    use crate::settings::{Drop, voice::comforts::Order};
    let (mut app, folder) = preview();
    open(&mut app, Section::Voice);
    assert!(!shows(&app, "DEVICE ORDER"), "simplified");
    let voice = |event| Message::Settings(Event::Voice(event));
    let _ = app.update(voice(VoiceEvent::Advanced(true)));
    let device = |id: &str, name: &str| voice::Device {
        id: id.into(),
        name: name.into(),
    };
    change(&mut app, |state| {
        state.voice.microphones = vec![
            device("name:default: Desk Mic", "default: Desk Mic"),
            device("desk", "Desk Mic"),
            device("headset", "Headset"),
        ];
    });
    assert!(shows(&app, "DEVICE ORDER"));
    let order = |change| voice(VoiceEvent::Order(Drop::Microphone, change));
    let _ = app.update(order(Order::Add(1)));
    let _ = app.update(order(Order::Add(2)));
    let _ = app.update(order(Order::Add(2)));
    let ids = |app: &App| -> Vec<String> {
        let order = &app.layout.voice.microphone_order;
        order.iter().map(|ranked| ranked.id.clone()).collect()
    };
    assert_eq!(ids(&app), ["desk", "headset"], "each once");
    assert!(shows(&app, "1. Desk Mic"));
    let _ = app.update(order(Order::Up(1)));
    assert_eq!(ids(&app), ["headset", "desk"]);
    let _ = app.update(order(Order::Up(0)));
    let _ = app.update(order(Order::Down(1)));
    assert_eq!(ids(&app), ["headset", "desk"], "the ends stay");
    assert_eq!(stored(&folder)["microphone_order"][0]["id"], "headset");
    change(&mut app, |state| {
        state
            .voice
            .microphones
            .retain(|device| device.id != "headset");
    });
    assert!(shows(&app, "1. Headset (not connected)"));
    let _ = app.update(order(Order::Remove(0)));
    assert_eq!(ids(&app), ["desk"]);
    assert!(app.layout.voice.speaker_order.is_empty());
}

/// Hear the difference records on a click alone, plays through one
/// suppressor at a time, and lets go of the recording as a call begins or
/// the page is left.
#[test]
fn a_recording_is_heard_through_each_suppressor() {
    use backcord_core::{noise::Suppressor, noise_trial::State};
    let (mut app, _folder) = preview();
    open(&mut app, Section::Voice);
    let voice = |event| Message::Settings(Event::Voice(event));
    let _ = app.update(voice(VoiceEvent::Advanced(true)));
    let state = |app: &App| {
        let settings = app.win.settings.get()?;
        Some(settings.voice.trial.as_ref()?.state())
    };
    assert!(shows(&app, "HEAR THE DIFFERENCE"));
    assert_eq!(state(&app), None, "nothing records by itself");
    assert!(shows(&app, "Record 5 seconds"));
    let _ = app.update(voice(VoiceEvent::RecordTrial));
    assert_eq!(state(&app), Some(State::Ready), "no device in the tests");
    assert!(shows(&app, "Record again"));
    let _ = app.update(voice(VoiceEvent::PlayTrial(0)));
    assert_eq!(state(&app), Some(State::Playing(Suppressor::DeepFilterNet)));
    assert!(crate::settings::mic_testing(
        app.win.settings.get().expect("open")
    ));
    let _ = app.update(voice(VoiceEvent::PlayTrial(2)));
    assert_eq!(state(&app), Some(State::Playing(Suppressor::Off)));
    let _ = app.update(voice(VoiceEvent::PlayTrial(2)));
    assert_eq!(state(&app), Some(State::Ready), "again, it stops");
    in_a_call(&mut app, true);
    assert_eq!(state(&app), None, "a call begins");
    let _ = app.update(voice(VoiceEvent::RecordTrial));
    assert_eq!(state(&app), None, "not in one");
    app.client
        .dispatch(backcord_core::application::Action::Voice(
            voice::Command::Leave,
        ));
    let _ = app.sync();
    let _ = app.update(voice(VoiceEvent::RecordTrial));
    assert_eq!(state(&app), Some(State::Ready));
    let _ = app.update(Message::Settings(Event::Open(Section::Messages)));
    assert_eq!(state(&app), None, "the page is left");
}

/// The automatic sensitivity is on until one is chosen, the input profiles
/// set the processing and Custom comes back as it was, attenuation is kept,
/// and Reset Voice Settings asks, then puts it all back.
#[test]
fn voice_settings_have_discords_profiles_attenuation_and_reset() {
    use crate::layout::InputProfile;
    use backcord_core::noise::Suppressor;
    let (mut app, folder) = preview();
    let _volumes = crate::layout::tests::hold_volumes();
    change(&mut app, |state| state.discord_linked = true);
    open(&mut app, Section::Voice);
    let voice = |event| Message::Settings(Event::Voice(event));
    assert!(app.layout.voice.finds_sensitivity());
    let _ = app.update(voice(VoiceEvent::FindSensitivity(false)));
    assert!(!app.layout.voice.finds_sensitivity());
    assert_eq!(stored(&folder)["automatic_sensitivity"], false);

    let isolation = app.layout.voice.input_profile();
    assert_eq!(isolation, InputProfile::VoiceIsolation);
    app.layout.voice.noise_suppression = Suppressor::RNNoise;
    assert_eq!(app.layout.voice.input_profile(), InputProfile::Custom);
    let _ = app.update(voice(VoiceEvent::Profile(1)));
    let now = &app.layout.voice;
    assert_eq!(now.input_profile(), InputProfile::Studio);
    assert!(now.studio_voice && now.noise_suppression == Suppressor::Off);
    assert!(!now.microphone_wide(), "the microphone as it is");
    let _ = app.update(voice(VoiceEvent::Profile(2)));
    let now = &app.layout.voice;
    assert_eq!(now.input_profile(), InputProfile::Custom);
    assert!(!now.studio_voice && now.noise_suppression == Suppressor::RNNoise);
    assert!(now.microphone_wide(), "widened again");
    let _ = app.update(voice(VoiceEvent::Profile(1)));
    let _ = app.update(voice(VoiceEvent::MicWide(true)));
    let now = &app.layout.voice;
    assert_eq!(now.input_profile(), InputProfile::Custom);
    assert!(now.microphone_wide() && now.studio_voice, "asked for");
    app.layout.voice.studio_voice = false;
    app.layout.voice.echo_reduction = None;

    assert!(shows(&app, "Streams you watch"));
    assert_eq!(
        shows(&app, "Other applications"),
        backcord_core::attenuation::APPS
    );
    assert!(!shows(&app, "When others speak"), "nothing goes down");
    let _ = app.update(voice(VoiceEvent::StreamAttenuation(60, true)));
    assert!(shows(&app, "When others speak"));
    assert_eq!(stored(&folder)["stream_attenuation"], 60);

    app.layout.voice.stream_app = Some("game".into());
    let _ = app.update(voice(VoiceEvent::AskReset(true)));
    assert!(present(&app, "Cancel"));
    assert_eq!(app.layout.voice.stream_attenuation, Some(60), "it asks");
    let _ = app.update(voice(VoiceEvent::Reset));
    let now = &app.layout.voice;
    assert!(now.finds_sensitivity() && now.stream_attenuation.is_none());
    assert_eq!(now.input_profile(), InputProfile::VoiceIsolation);
    assert_eq!(now.stream_app.as_deref(), Some("game"), "not this page's");
    assert!(stored(&folder)["stream_attenuation"].is_null());
    assert!(!shows(&app, "Cancel"));
}

/// Quality of Service and the persistent verification codes are off until
/// switched on, and kept; Reset Voice Settings turns them off again.
#[test]
fn how_calls_connect_is_chosen_and_kept() {
    let voice = |event| Message::Settings(Event::Voice(event));
    let (mut app, folder) = preview();
    let _volumes = crate::layout::tests::hold_volumes();
    open(&mut app, Section::Voice);
    assert!(shows(&app, "Quality of Service"));
    assert!(shows(&app, "Persistent verification codes"));
    assert!(!app.layout.voice.quality_of_service && !app.layout.voice.persistent_codes);
    let _ = app.update(voice(VoiceEvent::QualityOfService(true)));
    let _ = app.update(voice(VoiceEvent::PersistentCodes(true)));
    assert_eq!(stored(&folder)["quality_of_service"], true);
    assert_eq!(stored(&folder)["persistent_codes"], true);
    let _ = app.update(voice(VoiceEvent::Reset));
    assert!(!app.layout.voice.quality_of_service && !app.layout.voice.persistent_codes);
}

/// Push to talk's sounds are off until turned on; the others play.
#[test]
fn push_to_talks_sounds_start_off() {
    use crate::settings::Pref;
    use backcord_core::sounds::Sound;
    let (mut app, _folder) = preview();
    let press = Sound::ALL
        .iter()
        .position(|&sound| sound == Sound::TalkStart)
        .unwrap();
    assert_eq!(app.layout.voice.sound_gain(Sound::TalkStart), 0.0);
    assert_eq!(app.layout.voice.sound_gain(Sound::Moved), 1.0);
    open(&mut app, Section::Notifications);
    for (percent, kept) in [(100, Some(&100)), (0, None)] {
        let _ = app.update(Message::Settings(Event::Pref(Pref::EachSound(
            press, percent, true,
        ))));
        assert_eq!(app.layout.voice.each_sound.get(&Sound::TalkStart), kept);
    }
}

/// A program run as administrator in front is told of once in a call, and
/// Settings go on saying it.
#[test]
fn a_program_run_as_administrator_is_told_of_in_a_call() {
    use backcord_core::keybinds::{Reach, Status, administrator_note};
    let (mut app, _folder) = preview();
    let told = |reach| {
        crate::keybinds::Told::Status(Status {
            reach,
            given: Default::default(),
        })
    };
    let count = app.keybinds.count;
    let over = || told(Reach::EverywhereBut("game.exe".into()));
    app.client.app.state.notice = None;
    let _ = app.update(Message::Keybinds(count, over()));
    assert_eq!(app.client.app.state.notice, None, "no call, no notice");
    in_a_call(&mut app, false);
    app.client.app.state.notice = None;
    let _ = app.update(Message::Keybinds(count, over()));
    assert_eq!(
        app.client.app.state.notice,
        Some(administrator_note("game.exe"))
    );
    app.client.app.state.notice = None;
    let _ = app.update(Message::Keybinds(count, over()));
    assert_eq!(app.client.app.state.notice, None, "once");
    let _ = app.update(Message::Keybinds(count, told(Reach::Everywhere)));
    assert_eq!(
        app.keybinds.page_note(),
        Some(administrator_note("game.exe"))
    );
}

#[test]
fn the_mic_test_deafens_a_call_while_it_plays_back_as_discords_does() {
    let (mut app, _folder) = preview();
    in_a_call(&mut app, false);
    open(&mut app, Section::Voice);
    assert!(shows(
        &app,
        "You'll be muted and deafened in your call while you test."
    ));
    interact(&mut app, |ui| {
        ui.click("Let's check").expect("the mic test's button");
    });
    assert!(testing(&app), "the meter plays the microphone back");
    let call = |app: &App| {
        let voice = &app.client.state().voice;
        (voice.muted, voice.deafened)
    };
    assert_eq!(call(&app), (true, true), "deafened, and so muted");
    assert!(shows(&app, "Stop testing"));
    interact(&mut app, |ui| {
        ui.click("Stop testing").expect("the button");
    });
    assert!(!testing(&app));
    assert_eq!(call(&app), (false, false), "as it was");
    // Undeafened while it plays, the test ends, as Discord's does.
    let _ = app.update(Message::Settings(Event::Voice(VoiceEvent::MicTest)));
    assert!(testing(&app));
    app.client
        .dispatch(backcord_core::application::Action::Voice(
            voice::Command::Deafen(false),
        ));
    let _ = app.sync();
    assert!(!testing(&app));
    assert!(!app.client.state().voice.deafened);
}

#[test]
fn leaving_voice_or_settings_ends_the_mic_test_and_the_call_hears_again() {
    let (mut app, _folder) = preview();
    in_a_call(&mut app, true);
    open(&mut app, Section::Voice);
    let mic_test = Message::Settings(Event::Voice(VoiceEvent::MicTest));
    let _ = app.update(mic_test.clone());
    assert!(app.client.state().voice.deafened);
    let _ = app.update(Message::Settings(Event::Open(Section::Advanced)));
    let voice = &app.client.state().voice;
    assert_eq!(
        (voice.muted, voice.deafened),
        (true, false),
        "muted as before"
    );
    open(&mut app, Section::Voice);
    assert!(!testing(&app), "it doesn't start again");
    let _ = app.update(mic_test);
    assert!(app.client.state().voice.deafened);
    let _ = app.update(Message::Settings(Event::Close));
    assert!(!app.client.state().voice.deafened, "closing ends it too");
}

#[test]
fn the_mic_test_without_a_call_deafens_nothing() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Voice);
    assert!(!shows(
        &app,
        "You'll be muted and deafened in your call while you test."
    ));
    let call = |app: &App| {
        let voice = &app.client.state().voice;
        (voice.muted, voice.deafened)
    };
    let before = call(&app);
    let _ = app.update(Message::Settings(Event::Voice(VoiceEvent::MicTest)));
    assert!(testing(&app));
    assert_eq!(call(&app), before);
}

/// The voice limiter under the speakers' volume: off as it starts, in dB as
/// it's dragged, and kept once let go.
#[test]
fn the_voice_limiter_starts_off_and_keeps_its_level() {
    let (mut app, folder) = preview();
    // Other tests' windows play their volumes as they open.
    let _volumes = crate::layout::tests::hold_volumes();
    // BACKCORD's own, shown in advanced mode.
    app.layout.prefs.voice_advanced = Some(true);
    open(&mut app, Section::Voice);
    assert!(shows(&app, "Voice limiter"));
    assert_eq!(app.layout.voice.voice_limit, None, "off unless set");
    let voice = |event| Message::Settings(Event::Voice(event));
    let _ = app.update(voice(VoiceEvent::VoiceLimit(28, false)));
    assert!(shows(&app, "-12 dB"), "the slider follows the drag");
    let ceiling = backcord_core::volume::voice_limit().expect("on");
    assert!((ceiling - 10f32.powf(-12.0 / 20.0)).abs() < 1e-4);
    let _ = app.update(voice(VoiceEvent::VoiceLimit(28, true)));
    let stored = || crate::layout::Layout::read(folder.path()).voice.voice_limit;
    assert_eq!(stored(), Some(-12));
    let _ = app.update(voice(VoiceEvent::VoiceLimit(40, true)));
    assert_eq!(stored(), None, "all the way up is off");
    assert_eq!(backcord_core::volume::voice_limit(), None);
}

/// The voice compressor under the limiter: off as it starts, kept once
/// set.
#[test]
fn the_voice_compressor_starts_off_and_is_kept() {
    let (mut app, folder) = preview();
    let _volumes = crate::layout::tests::hold_volumes();
    // BACKCORD's own, shown in advanced mode.
    app.layout.prefs.voice_advanced = Some(true);
    open(&mut app, Section::Voice);
    assert!(shows(&app, "VOICE COMPRESSOR"));
    assert!(shows(&app, "Strong"));
    assert!(!app.layout.voice.voice_compressor, "off unless set");
    let voice = |event| Message::Settings(Event::Voice(event));
    let _ = app.update(voice(VoiceEvent::VoiceCompressor(true)));
    assert!(backcord_core::volume::voice_compressor());
    assert!(
        crate::layout::Layout::read(folder.path())
            .voice
            .voice_compressor
    );
    let _ = app.update(voice(VoiceEvent::VoiceCompressor(false)));
    assert!(!backcord_core::volume::voice_compressor());
    assert!(
        !crate::layout::Layout::read(folder.path())
            .voice
            .voice_compressor
    );
    // The presets: Strong, kept; Medium unless set; off again.
    let _ = app.update(voice(VoiceEvent::VoiceCompressorPreset(3)));
    assert!(backcord_core::volume::voice_compressor());
    assert_eq!(
        backcord_core::volume::voice_compressor_preset(),
        backcord_core::voice_compressor::Preset::Strong
    );
    let stored = crate::layout::Layout::read(folder.path()).voice;
    assert!(stored.voice_compressor);
    assert_eq!(stored.voice_compressor_preset, Some(2));
    let _ = app.update(voice(VoiceEvent::VoiceCompressorPreset(2)));
    assert_eq!(
        backcord_core::volume::voice_compressor_preset(),
        backcord_core::voice_compressor::Preset::Medium
    );
    let _ = app.update(voice(VoiceEvent::VoiceCompressorPreset(0)));
    assert!(!backcord_core::volume::voice_compressor());
}

/// The de-esser, under the compressor: off unless set, kept once set.
#[test]
fn the_voice_deesser_starts_off_and_is_kept() {
    let (mut app, folder) = preview();
    let _volumes = crate::layout::tests::hold_volumes();
    app.layout.prefs.voice_advanced = Some(true);
    open(&mut app, Section::Voice);
    assert!(shows(&app, "De-esser"));
    assert!(!app.layout.voice.voice_deesser, "off unless set");
    let voice = |event| Message::Settings(Event::Voice(event));
    let _ = app.update(voice(VoiceEvent::VoiceDeEsser(true)));
    assert!(backcord_core::volume::voice_deesser());
    assert!(
        crate::layout::Layout::read(folder.path())
            .voice
            .voice_deesser
    );
    let _ = app.update(voice(VoiceEvent::VoiceDeEsser(false)));
    assert!(!backcord_core::volume::voice_deesser());
    assert!(
        !crate::layout::Layout::read(folder.path())
            .voice
            .voice_deesser
    );
    // Noise reduction for others, beside it: off unless set, kept.
    assert!(shows(&app, "NOISE REDUCTION FOR OTHERS"));
    assert!(!app.layout.voice.voice_denoise, "off unless set");
    let _ = app.update(voice(VoiceEvent::VoiceDenoise(1)));
    assert!(backcord_core::volume::voice_denoise());
    assert!(backcord_core::volume::voice_denoise_low_latency());
    let stored = crate::layout::Layout::read(folder.path()).voice;
    assert!(stored.voice_denoise && stored.voice_denoise_low_latency);
    let _ = app.update(voice(VoiceEvent::VoiceDenoise(2)));
    assert!(!backcord_core::volume::voice_denoise_low_latency());
    let _ = app.update(voice(VoiceEvent::VoiceDenoise(0)));
    assert!(!backcord_core::volume::voice_denoise());
}

/// Evening voices out is off unless turned on; attenuation's list leaves
/// an application alone; and the mic test's advice does what it says.
#[test]
fn voices_even_out_apps_are_left_alone_and_the_mic_test_advises() {
    use backcord_core::discord_audio::Check;
    let (mut app, folder) = preview();
    let _volumes = crate::layout::tests::hold_volumes();
    change(&mut app, |state| state.discord_linked = true);
    open(&mut app, Section::Voice);
    let voice = |event| Message::Settings(Event::Voice(event));
    assert!(!app.layout.voice.voice_level && !backcord_core::volume::voice_level());
    let _ = app.update(voice(VoiceEvent::VoiceLevel(true)));
    assert!(backcord_core::volume::voice_level());
    assert_eq!(stored(&folder)["voice_level"], true);
    let _ = app.update(voice(VoiceEvent::VoiceLevel(false)));

    let _ = app.update(voice(VoiceEvent::AttenuationApps));
    let _ = app.update(voice(VoiceEvent::AttenuationAppsFound(vec![
        "Spotify".into(),
    ])));
    let _ = app.update(voice(VoiceEvent::AttenuateApp("Spotify".into(), false)));
    assert_eq!(stored(&folder)["attenuation_spares"][0], "Spotify");
    let _ = app.update(voice(VoiceEvent::Attenuation(50, true)));
    assert_eq!(
        shows(&app, "Spotify"),
        backcord_core::attenuation::APPS,
        "only where applications go down"
    );
    let _ = app.update(voice(VoiceEvent::AttenuateApp("Spotify".into(), true)));
    assert!(app.layout.voice.attenuation_spares.is_empty());

    app.win.settings.get_mut().expect("open").voice.checked = Some(Check::Quiet { slider: 180 });
    assert!(shows(
        &app,
        "Your voice is quiet: others may struggle to hear you."
    ));
    interact(&mut app, |ui| {
        ui.click("Set the microphone's volume to 180%")
            .expect("the fix");
    });
    assert_eq!(app.layout.voice.microphone_volume, Some(180));
    assert!(!shows(
        &app,
        "Your voice is quiet: others may struggle to hear you."
    ));
}

/// The stereo widener and the panning under echo reduction: on at 20% and
/// in the middle as they start, kept once set.
#[test]
fn the_stereo_widener_starts_on_and_panning_centred_and_are_kept() {
    let (mut app, folder) = preview();
    let _volumes = crate::layout::tests::hold_volumes();
    open(&mut app, Section::Voice);
    assert!(app.layout.voice.microphone_wide(), "on unless turned off");
    assert_eq!(app.layout.voice.microphone_pan, None, "in the middle");
    let voice = |event| Message::Settings(Event::Voice(event));
    let _ = app.update(voice(VoiceEvent::MicWide(false)));
    assert!(
        !crate::layout::Layout::read(folder.path())
            .voice
            .microphone_wide(),
        "kept off once turned off"
    );
    let _ = app.update(voice(VoiceEvent::MicWide(true)));
    assert!(
        crate::layout::Layout::read(folder.path())
            .voice
            .microphone_wide()
    );
    // Dragged three steps left, then let go.
    let _ = app.update(voice(VoiceEvent::MicPan(7, false)));
    assert_eq!(app.layout.voice.microphone_pan, Some(-30));
    let _ = app.update(voice(VoiceEvent::MicPan(7, true)));
    assert_eq!(
        crate::layout::Layout::read(folder.path())
            .voice
            .microphone_pan,
        Some(-30)
    );
    let _ = app.update(voice(VoiceEvent::MicPan(10, true)));
    assert_eq!(
        crate::layout::Layout::read(folder.path())
            .voice
            .microphone_pan,
        None
    );
    // The intensity: 20% unless set, in 5% steps, kept.
    assert_eq!(app.layout.voice.microphone_width, None);
    assert_eq!(
        crate::settings::voice::width_value(&app.layout.voice),
        (20, 4)
    );
    let _ = app.update(voice(VoiceEvent::MicWidth(18, true)));
    assert_eq!(
        crate::layout::Layout::read(folder.path())
            .voice
            .microphone_width,
        Some(90)
    );
    // The bit depth: 32 bit float unless set; the slider's 0 is 1 bit.
    assert_eq!(app.layout.voice.microphone_bits, None);
    let _ = app.update(voice(VoiceEvent::MicBits(7, true)));
    assert_eq!(
        crate::layout::Layout::read(folder.path())
            .voice
            .microphone_bits,
        Some(8)
    );
    let _ = app.update(voice(VoiceEvent::MicBits(31, true)));
    assert_eq!(app.layout.voice.microphone_bits, None, "32 bit float");
    // The sample rate: 48 kHz unless set; 8 kHz kept.
    assert_eq!(app.layout.voice.microphone_rate, None);
    let _ = app.update(voice(VoiceEvent::MicRate(3, true)));
    assert_eq!(
        crate::layout::Layout::read(folder.path())
            .voice
            .microphone_rate,
        Some(8_000)
    );
}

/// The high-pass and the gate on others' voices: off as they start, the
/// gate in dB as it's dragged, both kept.
#[test]
fn the_high_pass_and_the_voice_gate_start_off_and_are_kept() {
    let (mut app, folder) = preview();
    let _volumes = crate::layout::tests::hold_volumes();
    // BACKCORD's own, shown in advanced mode.
    app.layout.prefs.voice_advanced = Some(true);
    open(&mut app, Section::Voice);
    assert!(shows(&app, "HIGH-PASS FILTER"));
    assert!(shows(&app, "150 Hz"));
    assert!(shows(&app, "Voice gate"));
    assert!(!app.layout.voice.voice_high_pass, "off unless set");
    assert_eq!(app.layout.voice.voice_gate, None, "off unless set");
    let voice = |event| Message::Settings(Event::Voice(event));
    let _ = app.update(voice(VoiceEvent::VoiceHighPass(true)));
    assert!(backcord_core::volume::voice_high_pass());
    let _ = app.update(voice(VoiceEvent::VoiceGate(21, false)));
    assert!(shows(&app, "-50 dB"), "the slider follows the drag");
    assert_eq!(backcord_core::volume::voice_gate(), Some(-50.0));
    let _ = app.update(voice(VoiceEvent::VoiceGate(21, true)));
    let stored = crate::layout::Layout::read(folder.path()).voice;
    assert!(stored.voice_high_pass);
    assert_eq!(stored.voice_gate, Some(-50));
    let _ = app.update(voice(VoiceEvent::VoiceGate(0, true)));
    let _ = app.update(voice(VoiceEvent::VoiceHighPass(false)));
    assert_eq!(backcord_core::volume::voice_gate(), None);
    assert!(!backcord_core::volume::voice_high_pass());
    let stored = crate::layout::Layout::read(folder.path()).voice;
    assert!(!stored.voice_high_pass);
    assert_eq!(stored.voice_gate, None);
    // Its three cutoffs: 200 Hz, kept, then off again.
    let _ = app.update(voice(VoiceEvent::VoiceHighPassCut(3)));
    assert!(backcord_core::volume::voice_high_pass());
    assert_eq!(backcord_core::volume::voice_high_pass_cutoff(), 200.0);
    let stored = crate::layout::Layout::read(folder.path()).voice;
    assert!(stored.voice_high_pass);
    assert_eq!(stored.voice_high_pass_cutoff, Some(200));
    let _ = app.update(voice(VoiceEvent::VoiceHighPassCut(1)));
    assert_eq!(backcord_core::volume::voice_high_pass_cutoff(), 100.0);
    let _ = app.update(voice(VoiceEvent::VoiceHighPassCut(0)));
    assert!(!backcord_core::volume::voice_high_pass());
}

/// Voice & video's Show cursor is Go Live's own choice: on until turned
/// off, and it changes the quality the next stream, or the one live, uses.
#[test]
fn show_cursor_hides_the_pointer_from_the_stream_and_shows_it_again() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Voice);
    assert!(shows(&app, "SCREEN SHARE"));
    assert!(
        app.client.state().voice.quality.cursor,
        "on unless turned off"
    );
    interact(&mut app, |ui| {
        ui.click("Show cursor").expect("the switch");
    });
    assert!(!app.client.state().voice.quality.cursor);
    interact(&mut app, |ui| {
        ui.click("Show cursor").expect("the switch");
    });
    assert!(app.client.state().voice.quality.cursor);
}

/// Voice & video's advanced mode: off unless turned on, the page keeps to
/// Discord's own settings (noise suppression and echo reduction standing
/// in for Krisp and echo cancellation), BACKCORD's audio extras hidden but
/// still working as set; on, they show, and it's kept.
#[test]
fn voice_advanced_mode_shows_backcords_audio_extras_and_hiding_keeps_them() {
    let (mut app, folder) = preview();
    let _volumes = crate::layout::tests::hold_volumes();
    change(&mut app, |state| state.discord_linked = true);
    open(&mut app, Section::Voice);
    let extras = [
        "Studio mode",
        "NOISE SUPPRESSION STRENGTH",
        "Stereo widener",
        "Panning",
        "Bit depth",
        "Sample rate",
        "Voice pitch (semitones)",
        "Voice limiter",
        "HIGH-PASS FILTER",
        "Voice gate",
        "VOICE COMPRESSOR",
    ];
    let discords = [
        "Advanced mode",
        "MICROPHONE",
        "SPEAKERS",
        "Microphone volume",
        "Speaker volume",
        "INPUT MODE",
        "NOISE SUPPRESSION IN DISCORD CALLS",
        "ECHO REDUCTION",
        "Soundboard volume",
        "CAMERA",
    ];
    assert!(!app.layout.prefs.voice_advanced(), "off unless turned on");
    for words in extras {
        assert!(!shows(&app, words), "hidden: {words}");
    }
    for words in discords {
        assert!(shows(&app, words), "Discord's: {words}");
    }
    let voice = |event| Message::Settings(Event::Voice(event));
    // Set while shown, then hidden: they keep working.
    let _ = app.update(voice(VoiceEvent::Advanced(true)));
    assert!(app.layout.prefs.voice_advanced());
    for words in extras {
        assert!(shows(&app, words), "shown: {words}");
    }
    let _ = app.update(voice(VoiceEvent::VoiceCompressor(true)));
    let _ = app.update(voice(VoiceEvent::Studio(true)));
    let _ = app.update(voice(VoiceEvent::MicWide(true)));
    let _ = app.update(voice(VoiceEvent::VoiceLimit(28, true)));
    assert_eq!(stored(&folder)["voice_advanced"], true);
    interact(&mut app, |ui| {
        ui.click("Advanced mode").expect("the switch");
    });
    assert!(!app.layout.prefs.voice_advanced());
    assert_eq!(stored(&folder)["voice_advanced"], false);
    assert!(!shows(&app, "VOICE COMPRESSOR"));
    assert!(backcord_core::volume::voice_compressor(), "still on");
    assert!(backcord_core::volume::voice_limit().is_some(), "still on");
    let kept = crate::layout::Layout::read(folder.path());
    assert!(kept.voice.voice_compressor && kept.voice.studio_voice && kept.voice.microphone_wide());
    assert_eq!(kept.voice.voice_limit, Some(-12));
    assert!(!kept.prefs.voice_advanced());
    // Kept across a restart.
    let _ = app.update(voice(VoiceEvent::Advanced(true)));
    assert!(start(&folder, true).layout.prefs.voice_advanced());
}

/// Studio mode's bit rate: under its switch while it's on, 320 kbit/s
/// unless chosen, from 1 to 510, taken at once and kept.
#[test]
fn studio_modes_bit_rate_is_320_unless_chosen_from_1_to_510() {
    let (mut app, folder) = preview();
    let _volumes = crate::layout::tests::hold_volumes();
    change(&mut app, |state| state.discord_linked = true);
    open(&mut app, Section::Voice);
    let voice = |event| Message::Settings(Event::Voice(event));
    let _ = app.update(voice(VoiceEvent::Advanced(true)));
    assert!(
        !shows(&app, "Studio mode bit rate"),
        "only with studio mode on"
    );
    let _ = app.update(voice(VoiceEvent::Studio(true)));
    assert!(shows(&app, "Studio mode bit rate"));
    assert_eq!(backcord_core::studio::bitrate(), 320, "320 unless chosen");
    let _ = app.update(voice(VoiceEvent::StudioBitrate(64, true)));
    assert_eq!(backcord_core::studio::bitrate(), 64);
    assert_eq!(stored(&folder)["studio_bitrate"], 64);
    let _ = app.update(voice(VoiceEvent::StudioBitrate(0, true)));
    assert_eq!(backcord_core::studio::bitrate(), 1, "1 kbit/s at the least");
    assert_eq!(stored(&folder)["studio_bitrate"], 1);
    let _ = app.update(voice(VoiceEvent::StudioBitrate(900, true)));
    assert_eq!(backcord_core::studio::bitrate(), 510, "510 at the most");
    assert_eq!(stored(&folder)["studio_bitrate"], 510);
    let _ = app.update(voice(VoiceEvent::StudioBitrate(96, true)));
    let kept = crate::layout::Layout::read(folder.path());
    assert_eq!(kept.voice.studio_bitrate, Some(96));
    kept.voice.apply();
    assert_eq!(backcord_core::studio::bitrate(), 96);
    crate::layout::Voice::default().apply();
    assert_eq!(
        backcord_core::studio::bitrate(),
        320,
        "back to 320 unless chosen"
    );
    let _ = app.update(voice(VoiceEvent::Studio(false)));
    assert!(!shows(&app, "Studio mode bit rate"));
}

/// Clips: clipping is off (Clips Off) until Manual or Auto & Manual is
/// chosen, which sets Discord's Alt + C as the clipping keybind where none
/// is; Auto & Manual is kept; the length is kept, and
/// the gallery lists the clips in their folder, newest first, and deletes
/// one.
#[test]
fn clips_turn_on_with_a_keybind_and_the_gallery_lists_and_deletes() {
    let (mut app, folder) = preview();
    let clips = folder.path().join("clips");
    std::fs::create_dir_all(&clips).unwrap();
    std::fs::write(clips.join("Clip 2026-01-01 10-00-00.mp4"), b"mp4").unwrap();
    app.layout.clips.folder = Some(clips.clone());
    open(&mut app, Section::Clips);
    assert!(
        shows(&app, "Loading…"),
        "a slow folder doesn't hold the window"
    );
    open_clips(&mut app);
    assert!(!app.layout.clips.enabled);
    assert!(shows(&app, "Clip 2026-01-01 10-00-00"));
    assert!(shows(&app, "Allow my voice to be recorded in Clips"));
    assert!(shows(&app, "Capture Settings"));
    interact(&mut app, |ui| {
        ui.click("Manual").expect("the mode");
    });
    assert!(app.layout.clips.enabled && !app.layout.clips.auto);
    let bound = app
        .layout
        .keybinds
        .iter()
        .find(|binding| binding.action == backcord_core::keybinds::Action::SaveClip)
        .expect("a clipping keybind");
    if cfg!(any(windows, target_os = "linux")) {
        assert_eq!(
            bound.keys.as_ref().map(|keys| keys.name()).as_deref(),
            Some("Alt + C")
        );
    }
    interact(&mut app, |ui| {
        ui.click("2 Minutes").expect("the length");
    });
    assert_eq!(app.layout.clips.length, 120);
    interact(&mut app, |ui| {
        ui.click("Auto & Manual").expect("the mode");
    });
    assert!(app.layout.clips.auto);
    interact(&mut app, |ui| {
        ui.click("Clips Off").expect("the mode");
    });
    assert!(!app.layout.clips.enabled);
    interact(&mut app, |ui| {
        ui.click("Auto & Manual").expect("the mode");
    });
    let layout = stored(&folder);
    assert_eq!(layout["clips"]["enabled"], true);
    assert_eq!(layout["clips"]["auto"], true);
    assert_eq!(layout["clips"]["length"], 120);
    // Delete asks first, on the clip's own row.
    interact(&mut app, |ui| {
        ui.click("Delete").expect("the clip's Delete");
    });
    assert!(clips.join("Clip 2026-01-01 10-00-00.mp4").exists());
    interact(&mut app, |ui| {
        ui.click("Cancel").expect("its way back");
    });
    assert!(!present(&app, "Delete it for good"));
    interact(&mut app, |ui| {
        ui.click("Delete").expect("the clip's Delete");
    });
    assert!(shows(&app, "Delete it for good"));
    let clip = clips.join("Clip 2026-01-01 10-00-00.mp4");
    let task = app.update(Message::Settings(Event::Clips(
        crate::settings::ClipsEvent::Delete(clip.clone()),
    )));
    super::bring(&mut app, task, clips_listed);
    assert!(!clip.exists());
    assert!(shows(&app, "No clips yet."));
}

/// Edit Clip: a clip of the gallery opens in the editor in place of the
/// list, with its Crop Start and End, its crop and Customize, Add text and
/// Add image; Back returns to the list.
#[test]
fn a_clip_opens_in_the_editor_and_back_returns_to_the_list() {
    use backcord_core::{
        clips::{Recorder, edit::Clip},
        encode::{Colours, Effort, Encoder},
    };
    let (mut app, folder) = preview();
    let clips = folder.path().join("clips");
    std::fs::create_dir_all(&clips).unwrap();
    // A second of H264, a keyframe every half second.
    let recorder = Recorder::new(30);
    let mut encoder = Encoder::new(
        backcord_core::backcord_discord::rtp::Codec::H264,
        64,
        36,
        30,
        400,
        Effort::Light,
        false,
        Colours::Bt601,
    )
    .unwrap();
    let start = std::time::Instant::now();
    let rgba = vec![90u8; 64 * 36 * 4];
    for frame in 0..30u64 {
        let encoded = encoder
            .encode(&rgba, frame * 3000, frame % 15 == 0)
            .unwrap()
            .unwrap();
        recorder.frame(
            backcord_core::backcord_discord::rtp::Codec::H264,
            (64, 36),
            ((frame * 3000) as u32, encoded.keyframe),
            start + std::time::Duration::from_millis(frame * 1000 / 30),
            encoded.data,
        );
    }
    let path = clips.join("Clip 2026-01-01 10-00-00.mp4");
    recorder.save(path.clone());
    for _ in 0..500 {
        if !recorder.results().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    app.layout.clips.folder = Some(clips);
    open_clips(&mut app);
    assert!(shows(&app, "Edit Clip"), "the gallery's button");
    let clip = std::sync::Arc::new(Clip::open(&path).unwrap());
    let late = clip.clone();
    for event in [
        crate::settings::ClipsEvent::Edit(path.clone()),
        crate::settings::ClipsEvent::Opened(path, Ok(clip)),
    ] {
        let _ = app.update(crate::app::Message::Settings(
            crate::settings::Event::Clips(event),
        ));
    }
    for words in [
        "Crop Start",
        "Crop End",
        "Customize",
        "Add text",
        "Add image",
        "Export",
        "Without a crop, text or image, the clip is cut without being encoded again, so it starts at the keyframe at or before Crop Start.",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    interact(&mut app, |ui| {
        ui.click("9:16").expect("the crop");
    });
    assert!(shows(
        &app,
        "With a crop, text or image, every picture is encoded again as H264 at the clip's bitrate, which takes a moment."
    ));
    interact(&mut app, |ui| {
        ui.click("Add text").expect("the button");
    });
    assert!(shows(&app, "Text settings"));
    // Another clip, asked for before this one, opens only now.
    let _ = app.update(crate::app::Message::Settings(
        crate::settings::Event::Clips(crate::settings::ClipsEvent::Opened(
            folder.path().join("another.mp4"),
            Ok(late),
        )),
    ));
    assert!(shows(&app, "Text settings"), "its edit stays");
    interact(&mut app, |ui| {
        ui.click("Back").expect("the button");
    });
    assert!(shows(&app, "Clips Gallery"));
    assert!(!shows(&app, "Crop Start"));
}

/// Clips' quality: the stream's own unless chosen, as a layout from
/// before it reads; Clip Resolution and Clip Frame Rate are kept and taken
/// by the clips saved.
#[test]
fn clip_quality_is_the_streams_own_until_chosen_and_kept() {
    let old: crate::clips::ClipsPrefs =
        serde_json::from_value(serde_json::json!({"enabled": true, "length": 60})).unwrap();
    assert_eq!(old.quality(), backcord_core::clips::Quality::SOURCE);
    let (mut app, folder) = preview();
    open(&mut app, Section::Clips);
    assert_eq!(
        app.layout.clips.quality(),
        backcord_core::clips::Quality::SOURCE
    );
    assert!(shows(&app, "Clip Resolution"));
    assert!(shows(&app, "Clip Quality"));
    interact(&mut app, |ui| {
        ui.click("720p").expect("the resolution");
    });
    interact(&mut app, |ui| {
        ui.click("30 FPS").expect("the frame rate");
    });
    assert_eq!(
        app.layout.clips.quality(),
        backcord_core::clips::Quality {
            height: 720,
            fps: 30,
            percent: 100,
        }
    );
    let layout = stored(&folder);
    assert_eq!(layout["clips"]["resolution"], 720);
    assert_eq!(layout["clips"]["frame_rate"], 30);
    assert_eq!(layout["clips"]["quality"], 100);
}

/// Game Overlay: off by default, its options only once it's on, and kept.
#[test]
fn the_game_overlay_is_off_by_default_and_its_options_are_kept() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Overlay);
    assert!(!app.layout.overlay.enabled);
    assert!(!shows(&app, "Avatar Size"));
    interact(&mut app, |ui| {
        ui.click("Enable Overlay").expect("the switch");
    });
    assert!(app.layout.overlay.enabled);
    assert!(shows(&app, "Avatar Size"));
    interact(&mut app, |ui| {
        ui.click("Only While Speaking").expect("Display Names");
    });
    assert_eq!(
        app.layout.overlay.names,
        crate::overlay::Display::OnlyWhileSpeaking
    );
    let layout = stored(&folder);
    assert_eq!(layout["overlay"]["enabled"], true);
    assert_eq!(layout["overlay"]["names"], "only_while_speaking");
}

/// The audio and video extras start off.
#[test]
fn audio_and_video_extras_start_off() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Extras);
    let prefs = &app.layout.prefs;
    assert_eq!(
        (
            prefs.screen_share_alert,
            prefs.silent_calls,
            prefs.stream_bitrate_on,
            prefs.custom_stream_preview_on,
            prefs.soundpad
        ),
        (None, None, None, None, None),
        "off unless turned on"
    );
}

/// A sound's file went in the preset chosen while its dialog was open.
#[test]
fn a_sound_goes_in_the_preset_it_was_picked_for() {
    use backcord_core::sounds::Sound;
    let (mut app, folder) = preview();
    open(&mut app, Section::Notifications);
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing/fixtures");
    let chosen = crate::settings::copy_sound(folder.path(), &fixtures.join("soundboard-tone.mp3"))
        .expect("an MP3 BACKCORD plays");
    let pick = |app: &mut crate::app::App, index, into| {
        let _ = app.update(Message::Settings(Event::SoundPicked(
            index,
            into,
            Some(Ok(chosen.clone())),
        )));
    };
    pick(&mut app, 6, None);
    pick(&mut app, 6, None);
    let first = app.layout.voice.sound_presets[0].name.clone();
    app.layout.voice.sound_preset = Some(1);
    pick(&mut app, 7, Some((0, first)));
    let presets = &app.layout.voice.sound_presets;
    assert!(presets[0].files.contains_key(&Sound::ALL[7]));
    assert!(!presets[1].files.contains_key(&Sound::ALL[7]));
}

/// Auto Voice Status went to the voice channel letter by letter.
#[test]
fn auto_voice_status_waits_for_the_typing_to_rest() {
    use crate::settings::Typing;
    let (mut app, _folder) = preview();
    app.layout.prefs.auto_voice_status = Some(true);
    open(&mut app, Section::Notifications);
    let status = |app: &crate::app::App| {
        let chosen = app.client.state().auto_voice_status.as_ref();
        chosen.map(|chosen| chosen.status.clone())
    };
    let before = status(&app);
    for (length, text) in ["H", "He", "Hey"].into_iter().enumerate() {
        let _ = app.update(Message::Settings(Event::AutoStatus(
            crate::field::Event::Edited(text.into(), length + 1),
        )));
    }
    assert_eq!(status(&app), before);
    let _ = app.update(Message::Settings(Event::Typed(Typing::VoiceStatus, 1)));
    assert_eq!(status(&app), before, "typed on since");
    let _ = app.update(Message::Settings(Event::Typed(Typing::VoiceStatus, 3)));
    assert_eq!(status(&app).as_deref(), Some("Hey"));
}
