//! The call's menus: the devices with their volumes and one gone away, noise
//! suppression, the camera, what to share, and someone's from their tile.

use backcord_core::{
    application::Action,
    noise::Suppressor,
    stream_worker::{Shareable, Source},
    voice,
};
use iced::{Point, Rectangle, Size};

use super::{calls::in_call, centred_in_button, change, interact, last, preview, shows};
use crate::{
    app::App,
    call::{Event, Popup},
};

#[test]
fn the_docks_noise_toggle_turns_back_on_the_kind_last_used() {
    let (mut app, folder) = preview();
    let stored = || {
        crate::layout::Layout::read(folder.path())
            .voice
            .noise_suppression
    };
    // DeepFilterNet, as it comes, goes off and comes back.
    let _ = crate::call::update(&mut app, Event::Noise);
    assert_eq!(app.layout.voice.noise_suppression, Suppressor::Off);
    assert_eq!(stored(), Suppressor::Off, "saved");
    let _ = crate::call::update(&mut app, Event::Noise);
    assert_eq!(
        app.layout.voice.noise_suppression,
        Suppressor::DeepFilterNet
    );
    // RNNoise, picked in the input menu, is the one it brings back.
    let _ = crate::call::update(&mut app, Event::Suppressor(Suppressor::RNNoise));
    let _ = crate::call::update(&mut app, Event::Noise);
    assert_eq!(app.layout.voice.noise_suppression, Suppressor::Off);
    let _ = crate::call::update(&mut app, Event::Noise);
    assert_eq!(app.layout.voice.noise_suppression, Suppressor::RNNoise);
    assert_eq!(stored(), Suppressor::RNNoise);
    // Off picked there after RNNoise brings RNNoise back too.
    let _ = crate::call::update(&mut app, Event::Suppressor(Suppressor::Off));
    let _ = crate::call::update(&mut app, Event::Noise);
    assert_eq!(app.layout.voice.noise_suppression, Suppressor::RNNoise);
    let _ = crate::call::update(&mut app, Event::Suppressor(Suppressor::DeepFilterNet));
}

#[test]
fn a_chosen_device_that_went_away_shows_as_not_connected() {
    use crate::call::device_rows;
    let device = |id: &str, name: &str| voice::Device {
        id: id.into(),
        name: name.into(),
    };
    let both = [
        device("{speakers}", "Speakers"),
        device("{headphones}", "Headphones"),
    ];
    let (rows, index) = device_rows(&both, Some("{headphones}"));
    assert_eq!(rows, ["Speakers", "Headphones"]);
    assert_eq!(index, Some(1));
    // A device known by its name, as on PulseAudio, has it in its id.
    let (rows, index) = device_rows(&both[..1], Some("name:USB headset"));
    assert_eq!(rows, ["Speakers", "USB headset (not connected)"]);
    assert_eq!(index, Some(1));
    // The default entry's id names the default it had; it stays the default.
    let pulse = [
        device("name:default: Headset", "default: Headset"),
        device("name:Headset", "Headset"),
    ];
    let (rows, index) = device_rows(&pulse, Some("name:default: Built-in"));
    assert_eq!(rows, ["Default (Headset)", "Headset"]);
    assert_eq!(index, Some(0));
    assert_eq!(device_rows(&[], None), (vec![], None), "nothing to choose");
    assert_eq!(device_rows(&both, None).1, Some(0), "the default, first");
}

#[test]
fn call_volumes_play_while_dragged_and_are_remembered() {
    let (mut app, folder) = preview();
    // Other tests' windows play their volumes as they open.
    let _volumes = crate::layout::tests::hold_volumes();
    let stored = || crate::layout::Layout::read(folder.path()).voice;
    let _ = crate::call::update(&mut app, Event::DeviceVolume(true, 200, false));
    assert_eq!(
        stored().microphone_volume,
        None,
        "a drag's steps aren't saved"
    );
    let _ = crate::call::update(&mut app, Event::DeviceVolume(false, 50, false));
    assert!((backcord_core::volume::microphone() - 1.995).abs() < 1e-3);
    assert!((backcord_core::volume::speakers() - 0.143).abs() < 1e-3);
    // The arrows never let go: the other's moving keeps the first.
    assert_eq!(stored().microphone_volume, Some(200));
    assert_eq!(stored().speaker_volume, None);
    let _ = crate::call::update(&mut app, Event::DeviceVolume(true, 200, true));
    let _ = crate::call::update(&mut app, Event::DeviceVolume(false, 50, true));
    assert_eq!(stored().microphone_volume, Some(200));
    assert_eq!(stored().speaker_volume, Some(50));
    // Both go past Discord's 200% to 400%, typed or dragged, and no
    // further.
    let _ = crate::call::update(&mut app, Event::DeviceVolume(true, 999, true));
    assert_eq!(stored().microphone_volume, Some(400));
    assert!((backcord_core::volume::microphone() - 3.991).abs() < 1e-3);
    let _ = crate::call::update(&mut app, Event::DeviceVolume(false, 300, true));
    assert_eq!(stored().speaker_volume, Some(300));
    let _ = crate::call::update(&mut app, Event::DeviceVolume(false, 999, true));
    assert_eq!(stored().speaker_volume, Some(400));
    assert!((backcord_core::volume::speakers() - 3.991).abs() < 1e-3);
    let _ = crate::call::update(&mut app, Event::DeviceVolume(true, 200, true));
    let _ = crate::call::update(&mut app, Event::DeviceVolume(false, 50, true));
    // A new window plays at the volumes kept, and the defaults at none.
    crate::layout::Voice::default().play_volumes();
    assert_eq!(backcord_core::volume::microphone(), 1.0);
    stored().play_volumes();
    assert!((backcord_core::volume::speakers() - 0.143).abs() < 1e-3);
    crate::layout::Voice::default().play_volumes();
}

/// The camera button opens its menu, as the share button does: the
/// quality chosen there is the call's, and turning the camera on closes it.
#[test]
fn the_camera_button_opens_its_quality_and_turns_it_on() {
    use backcord_core::voice::{CameraQuality, Resolution};
    let (mut app, _folder, _) = in_call();
    let _ = crate::call::update(&mut app, Event::Open(Popup::Camera));
    assert_eq!(app.call.popup, Some(Popup::Camera));
    let chosen = CameraQuality {
        resolution: Resolution::P1080,
        fps: 60,
    };
    let _ = crate::call::update(&mut app, Event::CameraQuality(chosen));
    let _ = app.sync();
    assert_eq!(app.client.state().voice.camera_quality, chosen);
    assert_eq!(
        app.call.popup,
        Some(Popup::Camera),
        "a choice keeps it open"
    );
    let _ = crate::call::update(&mut app, Event::Camera);
    assert_eq!(app.call.popup, None);
    // "Ready to video chat?" first.
    let _ = crate::call::update(
        &mut app,
        Event::CameraPreview(crate::call::camera_preview::Event::Confirm),
    );
    let _ = app.sync();
    assert_ne!(
        app.client.state().voice.camera_phase,
        voice::CameraPhase::Off
    );
    // Its menu goes with the call.
    let _ = crate::call::update(&mut app, Event::Open(Popup::Camera));
    super::change(&mut app, |state| {
        state.voice.phase = voice::Phase::Disconnected;
    });
    assert_eq!(app.call.popup, None);
}

/// What a listing of the screens and windows says, as it comes.
fn listed(count: u64) -> Event {
    use crate::call::{Listing, ShareEvent};
    let listed = vec![Shareable {
        source: Source::Display(1),
        title: "Entire screen".into(),
    }];
    Event::Share(ShareEvent::Listed(
        count,
        std::sync::Arc::new(Listing(listed)),
    ))
}

#[test]
fn the_share_menu_waits_for_its_own_listing_and_a_cancel_drops_it() {
    use iced::keyboard::{Key, key};
    let (mut app, _folder, _) = in_call();
    // Escape while it's listed cancels it: what's listed after opens nothing.
    let _ = crate::call::update(&mut app, Event::Open(Popup::Share));
    let first = app.call.share_listing.expect("listing");
    let _ = app.update(crate::app::Message::Key(
        Key::Named(key::Named::Escape),
        Default::default(),
    ));
    assert_eq!(app.call.share_listing, None, "Escape cancels it");
    let _ = crate::call::update(&mut app, listed(first));
    assert_eq!(app.call.popup, None, "nothing opens after the cancel");
    // A second click on Go Live cancels it too, and a third lists anew,
    // which the first listing's late answer doesn't open.
    let _ = crate::call::update(&mut app, Event::Open(Popup::Share));
    let _ = crate::call::update(&mut app, Event::Open(Popup::Share));
    assert_eq!(app.call.share_listing, None);
    let _ = crate::call::update(&mut app, Event::Open(Popup::Share));
    let third = app.call.share_listing.expect("listing again");
    let _ = crate::call::update(&mut app, listed(first));
    assert_eq!(app.call.popup, None, "an older listing's answer");
    // The input menu opened meanwhile stays.
    let _ = crate::call::update(&mut app, Event::Open(Popup::Input));
    let _ = crate::call::update(&mut app, listed(third));
    assert_eq!(app.call.popup, Some(Popup::Input));
    // Out of the call, its listing opens nothing.
    let _ = crate::call::update(&mut app, Event::Open(Popup::Share));
    let fourth = app.call.share_listing.expect("listing");
    app.client
        .dispatch(Action::Voice(backcord_core::voice::Command::Leave));
    let _ = app.sync();
    let _ = crate::call::update(&mut app, listed(fourth));
    assert_eq!(app.call.popup, None, "left the call meanwhile");
    // Its own answer, in the call, opens it.
    let (mut app, _folder, _) = in_call();
    let _ = crate::call::update(&mut app, Event::Open(Popup::Share));
    let count = app.call.share_listing.expect("listing");
    let _ = crate::call::update(&mut app, listed(count));
    assert_eq!(app.call.popup, Some(Popup::Share));
}

#[test]
fn the_share_menu_fits_a_short_window_and_keeps_its_button() {
    use crate::call::{Listing, ShareEvent};
    let (mut app, _folder, _) = in_call();
    app.shell.frame = Size::new(800.0, 560.0);
    crate::window_bar::fit_window(&mut app);
    // More than the window is tall: a screen, twelve windows, four cameras.
    let mut listed = vec![Shareable {
        source: Source::Display(1),
        title: "Entire screen".into(),
    }];
    listed.extend((0..12).map(|index| Shareable {
        source: Source::Window(index),
        title: format!("Window {index}"),
    }));
    listed.extend((0..4).map(|index| Shareable {
        source: Source::Camera(format!("camera{index}")),
        title: format!("Camera {index}"),
    }));
    // Opened from the share button near the window's foot.
    app.call.spot.set(Rectangle::new(
        Point::new(500.0, 500.0),
        Size::new(52.0, 52.0),
    ));
    let _ = crate::call::update(&mut app, Event::Open(Popup::Share));
    let count = app.call.share_listing.expect("listing");
    let _ = crate::call::update(
        &mut app,
        Event::Share(ShareEvent::Listed(
            count,
            std::sync::Arc::new(Listing(listed)),
        )),
    );
    assert_eq!(app.call.popup, Some(Popup::Share));
    let mut go = None;
    interact(&mut app, |ui| {
        let at = last(ui, "Go Live");
        go = Some(at);
        assert!(at.y < 560.0 - 8.0, "Go Live is in view, at {at:?}");
        assert!(ui.find("Entire Screen").is_ok(), "the screens' tab");
        ui.click("Window 1").expect("a window to pick");
    });
    assert_eq!(app.call.share.as_ref().map(|share| share.pick), Some(2));
    // The foot's buttons hold their faces in their middles.
    centred_in_button(&app, "Sound on", false);
    centred_in_button(&app, "Go Live", false);
}

#[test]
fn the_input_menu_measures_the_microphone_only_while_it_shows() {
    let (mut app, _folder) = preview();
    assert!(!crate::call::metering(&app));
    let _ = crate::call::update(&mut app, Event::Open(Popup::Input));
    assert!(crate::call::metering(&app), "the level shows");
    assert!(shows(&app, "INPUT LEVEL"));
    assert!(shows(&app, "Input Device"));
    let _ = crate::call::update(&mut app, Event::Close);
    assert!(!crate::call::metering(&app));
    let _ = crate::call::update(&mut app, Event::Open(Popup::Output));
    assert!(
        !crate::call::metering(&app),
        "the speakers' menu has no level"
    );
    assert!(shows(&app, "Output Volume"));
}

/// With several streams watched, the bar's "..." opens the menu of the one
/// shown large, not the first watched.
#[test]
fn the_bars_stream_menu_is_of_the_stream_shown_large() {
    use crate::app::Message;
    use crate::call::stage::{Slot, on_stage, stage};
    let (mut app, _folder, _) = in_call();
    change(&mut app, |state| {
        for id in ["bob", "carl"] {
            let mut other = state.voice.participants[0].clone();
            other.id = id.into();
            other.person = id.into();
            other.user = id.into();
            other.local = false;
            other.streaming = true;
            state.voice.participants.push(other);
            state.voice.watching.push(voice::Watching {
                user: id.into(),
                name: id.into(),
                opening: false,
                frames: None,
                viewers: Vec::new(),
                quality: None,
                paused: false,
                frozen: false,
            });
        }
    });
    let place = stage(&app).0.iter().position(|slot| match slot {
        Slot::Stream(index) => on_stage(&app.client.state().voice)[*index].id == "carl",
        _ => false,
    });
    let _ = app.update(Message::Call(Event::Focus(place)));
    let _ = app.update(Message::Call(Event::Theatre(true)));
    let frame = app.shell.frame;
    let mut ui = iced_test::Simulator::with_size(Default::default(), frame, app.view());
    let mut x = 4.0;
    while x < frame.width {
        ui.point_at(Point::new(x, frame.height - 16.0 - 26.0));
        let _ = ui.simulate(iced_test::simulator::click());
        x += 12.0;
    }
    let menus: Vec<String> = ui
        .into_messages()
        .filter_map(|message| match message {
            Message::Call(Event::StreamMenu(user)) => Some(user),
            _ => None,
        })
        .collect();
    assert!(!menus.is_empty(), "the bar has the stream's menu");
    assert!(menus.iter().all(|user| user == "carl"), "{menus:?}");
}

/// The stream ending while its Switch window is open: what's picked then
/// goes live anew, rather than switch a stream that isn't there.
#[test]
fn a_stream_ended_while_switching_goes_live_anew() {
    use crate::call::ShareEvent;
    let (mut app, _folder, _) = in_call();
    let _ = crate::call::update(&mut app, Event::Open(Popup::Share));
    let count = app.call.share_listing.expect("listing");
    let _ = crate::call::update(&mut app, listed(count));
    app.call.share.as_mut().expect("the window").switching = true;
    let _ = crate::call::update(&mut app, Event::Share(ShareEvent::Go));
    let goes = app.share_waits();
    let live = matches!(goes, Some(backcord_core::voice::Command::GoLive(..)));
    assert!(live, "it goes live once the chats are hidden");
    assert!(app.call.share.is_none());
}

#[test]
fn someones_tile_right_clicked_sets_their_volume_and_keeps_it() {
    let (mut app, folder, room) = in_call();
    super::change(&mut app, |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.user = "Bob".into();
        bob.local = false;
        state.voice.participants.push(bob);
    });
    // One's own tile has only the call grid's choices in the preview.
    let you = app.client.state().voice.participants[0].person.clone();
    let _ = crate::call::update(
        &mut app,
        Event::Person(room.clone(), you, Point::new(400.0, 300.0)),
    );
    let own = app.win.menu.as_ref().expect("one's own menu");
    assert!(own.volumes.is_none());
    assert!(
        own.rows
            .iter()
            .all(|row| row.act == crate::menus::MenuAct::Grid)
    );
    app.win.menu = None;
    let _ = crate::call::update(
        &mut app,
        Event::Person(room, "bob".into(), Point::new(400.0, 300.0)),
    );
    let volumes = app.win.menu.as_ref().and_then(|menu| menu.volumes.as_ref());
    assert_eq!(volumes.map(|volumes| volumes.name.as_str()), Some("Bob"));
    assert!(shows(&app, "User volume"));
    assert!(!shows(&app, "Stream volume"), "Bob isn't streaming");
    let gain = || backcord_core::volume::get(backcord_core::volume::Kind::Voice, "bob");
    let _ = crate::call::update(&mut app, Event::Volume(false, 50, false));
    let halved = gain();
    assert!(halved < 1.0, "plays quieter while dragged: {halved}");
    let stored = || crate::layout::Layout::read(folder.path()).voice.volumes;
    assert!(stored().is_empty(), "a drag's steps aren't saved");
    let _ = crate::call::update(&mut app, Event::Volume(false, 50, true));
    assert_eq!(stored().get("bob"), Some(&halved));
    // Back at its default it's forgotten.
    let default =
        backcord_core::volume::to_slider(backcord_core::volume::Kind::Voice.default_gain());
    let _ = crate::call::update(&mut app, Event::Volume(false, default.round() as u32, true));
    assert!(stored().is_empty());
}

/// Someone else in the preview's call, by a name of the test's own: the
/// volumes are one table for every window.
fn with_person(person: &str) -> (App, tempfile::TempDir) {
    let (mut app, folder, room) = in_call();
    super::change(&mut app, |state| {
        let mut other = state.voice.participants[0].clone();
        other.id = format!("preview-{person}");
        other.person = person.into();
        other.user = "Carla".into();
        other.local = false;
        state.voice.participants.push(other);
    });
    let at = Point::new(400.0, 300.0);
    let _ = crate::call::update(&mut app, Event::Person(room, person.into(), at));
    assert!(app.win.menu.is_some());
    (app, folder)
}

#[test]
fn someones_volume_at_0_100_and_the_top_holds_after_a_restart() {
    use backcord_core::volume::{Kind, MAX, get, set};
    let person = "volume-ends";
    let (mut app, folder) = with_person(person);
    let stored = || crate::layout::Layout::read(folder.path()).voice.volumes;
    let _ = crate::call::update(&mut app, Event::Volume(false, 100, true));
    assert_eq!(get(Kind::Voice, person), 1.0, "as they come");
    assert!(stored().is_empty());
    // Over the top is the top.
    let _ = crate::call::update(&mut app, Event::Volume(false, 9999, true));
    assert!((get(Kind::Voice, person) - 3.991).abs() < 1e-3);
    assert!(get(Kind::Voice, person) <= MAX);
    let shown = app.win.menu.as_ref().and_then(|menu| menu.volumes.as_ref());
    assert_eq!(shown.map(|volumes| volumes.voice), Some(400));
    let _ = crate::call::update(&mut app, Event::Volume(false, 0, true));
    assert_eq!(get(Kind::Voice, person), 0.0, "silent");
    assert_eq!(stored().get(person), Some(&0.0));
    // The stream's is its own.
    assert_eq!(get(Kind::Stream, person), Kind::Stream.default_gain());
    // Started again, before they join.
    drop(app);
    set(Kind::Voice, person, 1.0);
    let _app = super::start(&folder, true);
    assert_eq!(get(Kind::Voice, person), 0.0, "still silent");
}

#[test]
fn a_volume_still_moving_as_its_menu_goes_is_kept() {
    let person = "volume-left";
    let (mut app, folder) = with_person(person);
    let stored = || crate::layout::Layout::read(folder.path()).voice.volumes;
    let _ = crate::call::update(&mut app, Event::Volume(false, 0, false));
    let _ = app.settle();
    assert!(stored().is_empty(), "its menu shows: the drag goes on");
    // Escape, or the call going, with the handle held.
    app.win.menu = None;
    let _ = app.settle();
    assert_eq!(stored().get(person), Some(&0.0), "as it's heard");
    // The button lifts after: nothing more to say.
    let _ = crate::call::update(&mut app, Event::Volume(false, 80, true));
    assert_eq!(stored().get(person), Some(&0.0));
}

#[test]
fn both_of_someones_volumes_moved_at_once_are_kept_also_as_it_quits() {
    use backcord_core::volume::{Kind, get};
    let person = "volume-both";
    let (mut app, folder) = with_person(person);
    let stored = || {
        let voice = crate::layout::Layout::read(folder.path()).voice;
        let of = |kept: &std::collections::BTreeMap<String, f32>| kept.get(person).copied();
        (of(&voice.volumes), of(&voice.stream_volumes))
    };
    // The wheel over one, then the other before the first was still.
    let _ = crate::call::update(&mut app, Event::Volume(false, 0, false));
    let _ = crate::call::update(&mut app, Event::Volume(true, 200, false));
    assert_eq!(stored(), (Some(0.0), None));
    // Quit with the second still held, its menu open.
    let _ = app.quit();
    assert_eq!(stored(), (Some(0.0), Some(get(Kind::Stream, person))));
}

/// A stream's default isn't a whole number: the slider's nearest is it, and
/// the numbers beside that are themselves.
#[test]
fn a_streams_volume_beside_its_default_is_its_own() {
    use backcord_core::volume::{Kind, get, to_slider};
    let person = "volume-beside";
    let (mut app, _folder) = with_person(person);
    let default = Kind::Stream.default_gain();
    let shown = to_slider(default).round() as u32;
    for (value, own) in [(shown, false), (shown + 1, true), (shown - 1, true)] {
        let _ = crate::call::update(&mut app, Event::Volume(true, value, true));
        assert_eq!(get(Kind::Stream, person) != default, own, "{value}");
        assert_eq!(to_slider(get(Kind::Stream, person)).round() as u32, value);
    }
}

#[test]
fn a_devices_volume_still_moving_as_its_menu_goes_is_kept() {
    let (mut app, folder) = preview();
    let _volumes = crate::layout::tests::hold_volumes();
    let stored = || crate::layout::Layout::read(folder.path()).voice;
    let _ = crate::call::update(&mut app, Event::DeviceVolume(false, 0, false));
    assert_eq!(backcord_core::volume::speakers(), 0.0);
    assert_eq!(stored().speaker_volume, None);
    crate::call::popups::close_popup(&mut app);
    assert_eq!(stored().speaker_volume, Some(0));
    crate::layout::Voice::default().play_volumes();
}

/// The other sliders of someone's menu, the input menu's and Room mode's
/// reverb, as the volumes: Escape in a drag keeps what's heard or seen.
#[test]
fn a_slider_still_moving_as_its_menu_goes_is_kept() {
    let person = "slider-left";
    let (mut app, folder) = with_person(person);
    let _volumes = crate::layout::tests::hold_volumes();
    let stored = || crate::layout::Layout::read(folder.path()).voice;
    let _ = crate::call::update(&mut app, Event::Pitch(15, false));
    let _ = crate::call::update(&mut app, Event::Sharpness(30, false));
    let _ = app.settle();
    assert!(stored().pitches.is_empty(), "its menu shows");
    assert_eq!(stored().upscale_sharpness, None);
    app.win.menu = None;
    let _ = app.settle();
    assert_eq!(stored().pitches.get(person), Some(&3.0));
    assert_eq!(stored().upscale_sharpness, Some(30));
    // The input menu's, and Room mode's.
    app.call.popup = Some(Popup::Input);
    let _ = crate::call::update(&mut app, Event::MicWidth(10, false));
    let _ = app.settle();
    assert_eq!(stored().microphone_width, None, "the menu shows");
    crate::call::popups::close_popup(&mut app);
    assert_eq!(stored().microphone_width, Some(50));
    app.call.popup = Some(Popup::Room);
    let reverb = crate::call::popups::room::RoomEvent::Reverb(40, false);
    let _ = crate::call::update(&mut app, Event::Room(reverb));
    assert_eq!(stored().room_reverb, None);
    crate::call::popups::close_popup(&mut app);
    assert_eq!(stored().room_reverb, Some(40));
    // As the other tests have them.
    backcord_core::room::set_reverb(0.0);
    backcord_core::volume::set_pitch(person, 0.0);
    crate::layout::Voice::default().play_volumes();
}

/// The arrows move a slider and never let go of it: Tab to the next one,
/// moved or let go of too, loses neither.
#[test]
fn two_sliders_moved_one_after_the_other_are_both_kept() {
    let (mut app, folder) = with_person("slider-both");
    let _volumes = crate::layout::tests::hold_volumes();
    let stored = || {
        let voice = crate::layout::Layout::read(folder.path()).voice;
        (voice.upscale_sharpness, voice.ai_upscale_strength)
    };
    let _ = crate::call::update(&mut app, Event::Sharpness(29, false));
    let _ = crate::call::update(&mut app, Event::Sharpness(30, false));
    assert_eq!(stored(), (None, None), "the same one's steps aren't saved");
    let _ = crate::call::update(&mut app, Event::AiStrength(40, false));
    assert_eq!(stored(), (Some(30), None));
    // Escape.
    app.win.menu = None;
    let _ = app.settle();
    assert_eq!(stored(), (Some(30), Some(40)));
    // The second let go of keeps the first too, and nothing waits.
    let _ = crate::call::update(&mut app, Event::Sharpness(20, false));
    let _ = crate::call::update(&mut app, Event::AiStrength(50, true));
    assert_eq!(stored(), (Some(20), Some(50)));
    assert!(app.call.unkept_slider.is_none());
    // Let go of itself, it's kept where it was let go.
    let _ = crate::call::update(&mut app, Event::Sharpness(60, false));
    let _ = crate::call::update(&mut app, Event::Sharpness(70, true));
    assert_eq!(stored(), (Some(70), Some(50)));
    assert!(app.call.unkept_slider.is_none());
    // As the other tests have them.
    crate::layout::Voice::default().play_volumes();
}

#[test]
fn switching_with_only_the_systems_dialog_opens_it_with_no_menu() {
    use crate::call::popups::Share;
    let share = |switching, dialog, cameras: &[&str]| Share {
        screens: vec![],
        windows: vec![],
        cameras: cameras.iter().map(|&camera| camera.into()).collect(),
        sources: vec![],
        dialog,
        pick: 0,
        quality: Default::default(),
        switching,
        tab: crate::call::popups::share::ShareTab::Screens,
        gear: false,
        notify: false,
        in_server: true,
        glancing: None,
        trial: Default::default(),
    };
    assert!(share(true, true, &[]).dialog_alone());
    assert!(
        !share(false, true, &[]).dialog_alone(),
        "Go Live's menu has the quality"
    );
    assert!(
        !share(true, true, &["Webcam"]).dialog_alone(),
        "a camera to pick"
    );
    assert!(!share(true, false, &[]).dialog_alone());
    // Listed so while sharing, nothing opens and nothing waits.
    let (mut app, _folder, _) = in_call();
    super::change(&mut app, |state| {
        state.voice.sharing = Some(voice::Sharing {
            phase: voice::SharePhase::Live,
            frames: std::sync::Arc::new(backcord_core::frames::Frames::create(16, 16).unwrap()),
            viewers: vec![],
            blurred: false,
            showing: Default::default(),
        });
    });
    let _ = crate::call::update(&mut app, Event::Open(Popup::Share));
    let count = app.call.share_listing.expect("listing");
    let _ = crate::call::update(
        &mut app,
        Event::Share(crate::call::ShareEvent::Listed(
            count,
            std::sync::Arc::new(crate::call::Listing(vec![])),
        )),
    );
    if backcord_core::stream_worker::portal_picks() {
        assert_eq!(app.call.popup, None, "the dialog, no menu");
        assert!(app.call.share.is_none());
    } else {
        assert_eq!(app.call.popup, Some(Popup::Share));
    }
}

/// Go Live's gear has Discord's stream options: "Hide stream preview", the
/// account's own setting, and in a server's call "Notify my friends in the
/// server", which a DM's call leaves out.
#[test]
fn go_lives_gear_offers_hiding_the_preview_and_telling_friends() {
    use crate::call::ShareEvent;
    use crate::call::popups::Share;
    let (mut app, _folder, _) = in_call();
    let open = |app: &mut App, in_server| {
        app.call.share = Some(Share {
            screens: vec![],
            windows: vec![],
            cameras: vec![],
            sources: vec![],
            dialog: false,
            pick: 0,
            quality: Default::default(),
            switching: false,
            tab: crate::call::popups::share::ShareTab::Screens,
            gear: true,
            notify: false,
            in_server,
            glancing: None,
            trial: Default::default(),
        });
        app.call.popup = Some(Popup::Share);
    };
    open(&mut app, true);
    assert!(shows(&app, "Hide stream preview"));
    assert!(shows(&app, "Notify my friends in the server"));
    let _ = crate::call::update(&mut app, Event::Share(ShareEvent::Notify));
    assert!(app.call.share.as_ref().is_some_and(|share| share.notify));
    open(&mut app, false);
    assert!(shows(&app, "Hide stream preview"));
    assert!(
        !shows(&app, "Notify my friends in the server"),
        "a DM's stream tells nobody"
    );
}

/// Go Live's window as it opens in a call, with a screen to share.
pub(super) fn going_live(app: &mut App) {
    use crate::call::popups::Share;
    app.call.share = Some(Share {
        screens: vec![("Entire screen".into(), None)],
        windows: vec![],
        cameras: vec![],
        sources: vec![backcord_core::stream_worker::Source::Display(1)],
        dialog: false,
        pick: 0,
        quality: Default::default(),
        switching: false,
        tab: crate::call::popups::share::ShareTab::Screens,
        gear: false,
        notify: false,
        in_server: false,
        glancing: None,
        trial: Default::default(),
    });
    app.call.popup = Some(Popup::Share);
}

/// Game, Film and Text choose the whole quality with a click, and nothing
/// until then; the pointer's choice stays.
#[test]
fn go_lives_presets_choose_the_whole_quality() {
    use backcord_core::voice::{Resolution, StreamQuality};
    let (mut app, _folder, _) = in_call();
    going_live(&mut app);
    let quality = |app: &App| app.call.share.as_ref().expect("the window").quality;
    assert_eq!(quality(&app), StreamQuality::default());
    app.call.share.as_mut().unwrap().quality.cursor = false;
    for (name, resolution, fps, high_quality, shown) in [
        ("Game", Resolution::P1080, 60, false, "Game"),
        ("Film", Resolution::P1080, 30, true, "1080p · 30 fps"),
        ("Text", Resolution::Source, 15, true, "Screenshare"),
    ] {
        interact(&mut app, |ui| {
            ui.click(name).expect("the preset");
        });
        assert_eq!(
            quality(&app),
            StreamQuality {
                resolution,
                fps,
                high_quality,
                cursor: false,
            }
        );
        assert!(shows(&app, shown), "{name}");
    }
    app.call.share.as_mut().unwrap().switching = true;
    assert!(!shows(&app, "Game"), "a switch keeps the stream's quality");
}

/// "Try the encoder" says how fast it went, for the quality it was tried
/// at alone: an answer of another is let go, and so is one shown once the
/// quality changes.
#[test]
fn trying_the_encoder_says_what_it_can_do() {
    use crate::call::{ShareEvent, popups::share::Trial};
    use backcord_core::stream_worker::Rehearsal;
    let (mut app, _folder, _) = in_call();
    going_live(&mut app);
    assert!(shows(&app, "Try the encoder"));
    let send = |app: &mut App, event| {
        let _ = crate::call::update(app, Event::Share(event));
    };
    let made = |fps| {
        Ok(Rehearsal {
            engine: "x264".into(),
            codec: "H264".into(),
            width: 1920,
            height: 1080,
            fps,
        })
    };
    let of = (app.call.listings, 0, voice::StreamQuality::default());
    send(&mut app, ShareEvent::Rehearsed(of, made(90)));
    let trial = &app.call.share.as_ref().unwrap().trial;
    assert!(matches!(trial, Trial::Untried), "nobody asked");
    for (fps, words) in [
        (
            90,
            "With a test picture, x264 on the CPU made 90 fps at 1920×1080: enough for 30 fps.",
        ),
        (
            31,
            "With a test picture, x264 on the CPU made 31 fps at 1920×1080: little room over 30 fps while the computer is busy.",
        ),
        (
            20,
            "With a test picture, x264 on the CPU made 20 fps at 1920×1080: too few for 30 fps. Choose a lower quality.",
        ),
    ] {
        send(&mut app, ShareEvent::Rehearse);
        assert!(shows(&app, "Trying the encoder…"));
        let other = voice::StreamQuality { fps: 60, ..of.2 };
        send(&mut app, ShareEvent::Rehearsed((of.0, 0, other), made(1)));
        assert!(shows(&app, "Trying the encoder…"), "another quality's");
        send(&mut app, ShareEvent::Rehearsed(of, made(fps)));
        assert!(shows(&app, words), "{words}");
    }
    send(&mut app, ShareEvent::Fps(60));
    assert!(matches!(
        app.call.share.as_ref().unwrap().trial,
        Trial::Untried
    ));
    send(&mut app, ShareEvent::Rehearse);
    let of = (of.0, 0, app.call.share.as_ref().unwrap().quality);
    send(&mut app, ShareEvent::Rehearsed(of, Err("no memory".into())));
    assert!(shows(&app, "The encoder couldn't be tried: no memory"));
}

#[test]
fn someones_voice_menu_offers_the_cores_rows_with_an_icon_on_each() {
    use backcord_core::application::{MenuChoice, member_server};
    let (mut app, _folder) = preview();
    app.client.app = member_server(&["30"]);
    app.layout.developer_mode = true;
    let _ = app.sync();
    let lounge = "discord:10:12";
    let choices = app.client.app.voice_person_choices(lounge, "4");
    assert!(choices.contains(&MenuChoice::Profile) && choices.contains(&MenuChoice::CopyId));
    let _ = crate::call::update(
        &mut app,
        Event::Person(lounge.into(), "4".into(), Point::new(400.0, 300.0)),
    );
    crate::menu_folds::unfold_all(&mut app);
    let menu = app.win.menu.as_ref().expect("Dave's voice menu");
    let mut shown: Vec<_> = menu
        .rows
        .iter()
        .filter(|row| row.act != crate::menus::MenuAct::Fold)
        .map(|row| row.label.as_ref())
        .filter(|label| *label != "Follow")
        .collect();
    let mut listed: Vec<_> = choices
        .iter()
        .map(|&choice| crate::place_menus::label(choice))
        .collect();
    // Its voice rows on top, the rest in their sections: every row the
    // core offers, nothing dropped.
    assert_eq!(
        shown.first().copied(),
        listed.first().copied(),
        "Profile first"
    );
    shown.sort_unstable();
    listed.sort_unstable();
    assert_eq!(shown, listed, "the core's rows");
    for row in &menu.rows {
        assert!(row.icon.is_some(), "{} has its icon", row.label);
    }
}

/// Disable Video in someone's voice menu stops showing their camera and
/// asking the call for it, says Enable Video until it's chosen again, and
/// is kept for when the window opens again.
#[test]
fn someones_video_turns_off_from_their_menu_and_stays_off() {
    use crate::app::Message;
    let (mut app, folder, room) = in_call();
    let feed = backcord_core::picture::Feed::new();
    let camera = feed.clone();
    super::change(&mut app, move |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.user = "Bob".into();
        bob.local = false;
        bob.video = Some(camera);
        state.voice.participants.push(bob);
    });
    assert!(feed.shown_at().is_some(), "his camera is asked for");
    let choose = |app: &mut App, label: &str| {
        let _ = crate::call::update(
            app,
            Event::Person(room.clone(), "bob".into(), Point::new(400.0, 300.0)),
        );
        crate::menu_folds::unfold_all(app);
        let menu = app.win.menu.as_ref().expect("Bob's voice menu");
        let at = menu
            .rows
            .iter()
            .position(|row| row.label == label)
            .unwrap_or_else(|| panic!("{label} offered"));
        let _ = app.update(Message::Menu(crate::menus::Event::Choose(at)));
    };
    choose(&mut app, "Disable Video");
    assert!(app.layout.voice.video_off_people.contains("bob"));
    assert_eq!(feed.shown_at(), None, "no longer asked for");
    assert!(!app.video.has("preview-bob"), "nor drawn");
    assert!(shows(&app, "Bob"), "his tile stays, with his picture");
    // Kept: a window opened again has it off.
    let again = super::start(&folder, true);
    assert!(again.layout.voice.video_off_people.contains("bob"));
    choose(&mut app, "Enable Video");
    assert!(!app.layout.voice.video_off_people.contains("bob"));
    assert!(feed.shown_at().is_some(), "asked for again");
}

/// Follow is in someone's voice menu too, ticked while following them.
#[test]
fn someones_voice_menu_offers_follow() {
    use crate::app::Message;
    use backcord_core::application::member_server;
    let (mut app, _folder) = preview();
    app.client.app = member_server(&["30"]);
    app.client.app.state.discord_user = Some("30".into());
    let _ = app.sync();
    let lounge = "discord:10:12";
    let open = |app: &mut App| {
        let _ = crate::call::update(
            app,
            Event::Person(lounge.into(), "4".into(), Point::new(400.0, 300.0)),
        );
        let menu = app.win.menu.as_ref().expect("Dave's voice menu");
        menu.rows
            .iter()
            .position(|row| row.label == "Follow")
            .map(|at| (at, menu.rows[at].check))
    };
    let (at, check) = open(&mut app).expect("Follow offered");
    assert_eq!(check, crate::controls::Check::Box(false));
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(at)));
    assert_eq!(app.client.state().following.as_deref(), Some("4"));
    let (at, check) = open(&mut app).expect("Follow offered");
    assert_eq!(check, crate::controls::Check::Box(true));
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(at)));
    assert_eq!(app.client.state().following, None);
}

/// The microphone's menu has Fake Mute and the speaker's Fake Deafen, for
/// a Discord account: each ticked while on, and the call says it again.
#[test]
fn the_device_menus_fake_mute_and_deafen() {
    let (mut app, _folder) = preview();
    app.client.app.state.discord_user = Some("30".into());
    let _ = app.sync();
    let _ = crate::call::update(&mut app, Event::Open(Popup::Input));
    assert!(shows(&app, "Fake Mute"));
    assert!(!shows(&app, "Fake Deafen"));
    let _ = crate::call::update(&mut app, Event::Fake(true, true));
    assert_eq!(backcord_core::discord::fake_voice(), (true, false));
    let _ = crate::call::update(&mut app, Event::Open(Popup::Output));
    assert!(shows(&app, "Fake Deafen"));
    let _ = crate::call::update(&mut app, Event::Fake(false, true));
    assert_eq!(backcord_core::discord::fake_voice(), (true, true));
    let _ = crate::call::update(&mut app, Event::Fake(true, false));
    let _ = crate::call::update(&mut app, Event::Fake(false, false));
    assert_eq!(backcord_core::discord::fake_voice(), (false, false));
}

/// Room mode: its button shows once it's on; its square puts those not
/// placed in a row ahead, a face dragged is heard from where it's let go,
/// and both are kept.
#[test]
fn room_mode_places_people_where_they_are_dragged() {
    use crate::call::popups::room::RoomEvent;
    let (mut app, _folder, _room) = in_call();
    super::change(&mut app, |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-room-bob".into();
        bob.person = "room-bob".into();
        bob.user = "Bob".into();
        bob.local = false;
        state.voice.participants.push(bob);
    });
    app.layout.prefs.room_mode = Some(true);
    let _ = crate::call::update(&mut app, Event::Open(Popup::Room));
    assert_eq!(app.call.popup, Some(Popup::Room));
    let (x, y) = app.layout.voice.room_places["room-bob"];
    assert!(x.abs() < 0.01 && y < 0.0, "alone, ahead in the middle");
    // Those who join while it's open get places of their own.
    for name in ["cy", "di"] {
        super::change(&mut app, |state| {
            let mut new = state.voice.participants[0].clone();
            new.id = format!("preview-room-{name}");
            new.person = format!("room-{name}");
            new.local = false;
            state.voice.participants.push(new);
        });
    }
    let places = &app.layout.voice.room_places;
    let (cy, di) = (places["room-cy"], places["room-di"]);
    assert!(cy.1 < 0.0 && di.1 < 0.0, "ahead");
    assert!(cy.0 != x && di.0 != x && cy.0 != di.0, "{cy:?} {di:?}");
    // Dragged to the square's left edge, halfway down.
    let _ = crate::call::update(&mut app, Event::Room(RoomEvent::Take("room-bob".into())));
    let _ = crate::call::update(
        &mut app,
        Event::Room(RoomEvent::Move(Point::new(0.0, 124.0))),
    );
    let _ = crate::call::update(&mut app, Event::Room(RoomEvent::Drop));
    let (x, y) = backcord_core::room::place("room-bob");
    assert!((x + 1.0).abs() < 0.01 && y.abs() < 0.01, "{x}, {y}");
    let (kept, _) = app.layout.voice.room_places["room-bob"];
    assert!((kept + 1.0).abs() < 0.01, "kept where it was let go");
    let _ = crate::call::update(&mut app, Event::Room(RoomEvent::Reverb(40, true)));
    assert!((backcord_core::room::reverb() - 0.4).abs() < 0.01);
}

/// While this account streams, the dock's share button stops the stream
/// at a press, as Discord's does, opening neither the call nor a menu.
#[test]
fn the_docks_share_button_stops_a_stream_at_a_press() {
    let (mut app, _folder, _) = in_call();
    super::change(&mut app, |state| {
        state.voice.sharing = Some(voice::Sharing {
            phase: voice::SharePhase::Live,
            frames: std::sync::Arc::new(backcord_core::frames::Frames::create(16, 16).unwrap()),
            viewers: vec![],
            blurred: false,
            showing: Default::default(),
        });
    });
    let frame = app.shell.frame;
    let mut ui = iced_test::Simulator::with_size(Default::default(), frame, app.view());
    // The dock's line for the stream, in the sidebar; its row of buttons
    // is 12 px under it, 32 px tall.
    let mut line = None;
    let _ = ui.find(|candidate: iced_test::selector::Candidate<'_>| {
        if let iced_test::selector::Candidate::Text {
            content,
            visible_bounds: Some(bounds),
            ..
        } = candidate
            && content == "Your screen"
            && bounds.x < 400.0
        {
            line = Some(bounds);
        }
        None::<()>
    });
    let line = line.expect("the stream's line in the dock");
    let row = line.y + line.height + 12.0 + 16.0;
    let mut x = 4.0;
    while x < 400.0 {
        ui.point_at(Point::new(x, row));
        let _ = ui.simulate(iced_test::simulator::click());
        x += 6.0;
    }
    let pressed: Vec<crate::app::Message> = ui.into_messages().collect();
    assert!(
        pressed
            .iter()
            .any(|message| matches!(message, crate::app::Message::Call(Event::StopSharing))),
        "a button stops the stream"
    );
    assert!(
        !pressed.iter().any(|message| matches!(
            message,
            crate::app::Message::Call(Event::Open(Popup::Share) | Event::OpenCall)
        )),
        "and none opens the share menu or the call"
    );
}

/// A headset plugged in after the start is offered on the account's card,
/// as Phoenix's: Switch Input + Output chooses its microphone and
/// speakers; Don't suggest again keeps it from being offered again.
#[test]
fn a_headset_plugged_in_is_offered_and_switched_to() {
    use crate::call::new_device::Event as Suggestion;
    use backcord_core::{Endpoint, Endpoints};
    let (mut app, _folder) = preview();
    let device = |id: &str, name: &str| Endpoint {
        id: id.into(),
        name: name.into(),
        card: Some(if id.starts_with("arctis") { "5" } else { "1" }.into()),
        hardware: None,
        hands_free: false,
    };
    let listed = |app: &mut App, microphones: Vec<Endpoint>, speakers: Vec<Endpoint>| {
        let _ = app.update(crate::app::Message::Call(Event::NewDevice(
            Suggestion::Listed(Endpoints {
                microphones,
                speakers,
                default_microphone: None,
            }),
        )));
    };
    let start = (
        vec![device("desk", "Desk Mic")],
        vec![device("speakers", "Speakers")],
    );
    listed(&mut app, start.0.clone(), start.1.clone());
    assert!(
        !shows(&app, "Switch Input + Output"),
        "nothing new at the start"
    );
    let plugged = (
        vec![
            device("desk", "Desk Mic"),
            device("arctis-mic", "Arctis 7 Mono"),
        ],
        vec![
            device("speakers", "Speakers"),
            device("arctis-out", "Arctis 7 Analog Stereo"),
        ],
    );
    listed(&mut app, plugged.0.clone(), plugged.1.clone());
    assert!(shows(&app, "Switch Input"));
    assert!(shows(&app, "Switch Output"));
    assert!(shows(&app, "Don't suggest Arctis 7 again"));
    interact(&mut app, |ui| {
        ui.click("Switch Input + Output").expect("the switch");
    });
    let voice = &app.client.state().voice;
    assert_eq!(voice.microphone.as_deref(), Some("arctis-mic"));
    assert_eq!(voice.speaker.as_deref(), Some("arctis-out"));
    assert!(!shows(&app, "Switch Input + Output"), "answered, it goes");
    // Unplugged and plugged again, while another is chosen, it's offered
    // again, until it's not to be suggested.
    app.client
        .dispatch(Action::Voice(voice::Command::Microphone("desk".into())));
    app.client
        .dispatch(Action::Voice(voice::Command::Speaker("speakers".into())));
    listed(&mut app, start.0.clone(), start.1.clone());
    listed(&mut app, plugged.0.clone(), plugged.1.clone());
    assert!(shows(&app, "Switch Input + Output"));
    interact(&mut app, |ui| {
        ui.click("Don't suggest Arctis 7 again").expect("the link");
    });
    assert!(app.layout.ignored_devices.contains("arctis-mic"));
    listed(&mut app, start.0, start.1);
    listed(&mut app, plugged.0, plugged.1);
    assert!(!shows(&app, "Switch Input + Output"), "not suggested again");
}

/// With the microphones ranked, the best one present is taken as devices
/// come and go, with no question for them; the speakers, not ranked, are
/// still asked about.
#[test]
fn ranked_devices_are_taken_without_a_question() {
    use crate::{call::new_device::Event as Suggestion, layout::RankedDevice};
    use backcord_core::{Endpoint, Endpoints};
    let (mut app, _folder) = preview();
    let device = |id: &str, name: &str| Endpoint {
        id: id.into(),
        name: name.into(),
        card: Some(if id.starts_with("arctis") { "5" } else { "1" }.into()),
        hardware: None,
        hands_free: false,
    };
    let ranked = |id: &str, name: &str| RankedDevice {
        id: id.into(),
        name: name.into(),
    };
    app.layout.voice.microphone_order = vec![
        ranked("arctis-mic", "Arctis 7 Mono"),
        ranked("desk", "Desk Mic"),
    ];
    let listed = |app: &mut App, microphones: &[Endpoint], speakers: &[Endpoint]| {
        let _ = app.update(crate::app::Message::Call(Event::NewDevice(
            Suggestion::Listed(Endpoints {
                microphones: microphones.to_vec(),
                speakers: speakers.to_vec(),
                default_microphone: None,
            }),
        )));
        app.client.state().voice.microphone.clone()
    };
    let microphones = [
        device("desk", "Desk Mic"),
        device("arctis-mic", "Arctis 7 Mono"),
    ];
    let speakers = [
        device("speakers", "Speakers"),
        device("arctis-out", "Arctis 7 Analog Stereo"),
    ];
    let desk = listed(&mut app, &microphones[..1], &speakers[..1]);
    assert_eq!(desk.as_deref(), Some("desk"));
    let headset = listed(&mut app, &microphones, &speakers);
    assert_eq!(headset.as_deref(), Some("arctis-mic"));
    assert!(shows(&app, "Switch Output"), "the speakers have no order");
    assert!(!shows(&app, "Switch Input"), "the microphones have one");
    let _ = crate::call::update(&mut app, Event::NewDevice(Suggestion::Dismiss));
    // One chosen by hand stays while nothing comes or goes.
    app.client
        .dispatch(Action::Voice(voice::Command::Microphone("desk".into())));
    let kept = listed(&mut app, &microphones, &speakers);
    assert_eq!(kept.as_deref(), Some("desk"));
    // Unplugged, the next of the order; plugged again, the first.
    let _ = listed(&mut app, &microphones[..1], &speakers[..1]);
    let back = listed(&mut app, &microphones, &speakers[..1]);
    assert_eq!(back.as_deref(), Some("arctis-mic"));
    assert!(!shows(&app, "Switch Input"));
}

/// Turning the camera on asks "Ready to video chat?" first, its preview
/// over the window: Cancel leaves it off, Turn On Camera turns it on, and
/// with Always preview video off (kept in `layout.json`) it goes on at
/// once.
#[test]
fn the_camera_asks_with_its_preview_before_going_on() {
    use crate::call::camera_preview::Event as Preview;
    let (mut app, folder, _room) = in_call();
    let off = backcord_core::voice::CameraPhase::Off;
    let _ = crate::call::update(&mut app, Event::Camera);
    assert!(app.call.camera_preview.is_some());
    assert!(shows(&app, "Ready to video chat?"));
    assert!(shows(&app, "Turn On Camera"));
    assert!(shows(&app, "Always preview video"));
    assert_eq!(app.client.state().voice.camera_phase, off);
    let _ = crate::call::update(&mut app, Event::CameraPreview(Preview::Cancel));
    assert!(app.call.camera_preview.is_none());
    assert!(!shows(&app, "Ready to video chat?"));
    assert_eq!(
        app.client.state().voice.camera_phase,
        off,
        "Cancel leaves it off"
    );
    let _ = crate::call::update(&mut app, Event::Camera);
    let _ = crate::call::update(&mut app, Event::CameraPreview(Preview::Confirm));
    assert!(app.call.camera_preview.is_none());
    assert_ne!(app.client.state().voice.camera_phase, off);
    let _ = crate::call::update(&mut app, Event::Camera);
    assert_eq!(app.client.state().voice.camera_phase, off);
    // Always preview video off: on at once, and so after a restart.
    let _ = crate::call::update(&mut app, Event::Camera);
    let _ = crate::call::update(&mut app, Event::CameraPreview(Preview::Always(false)));
    let _ = crate::call::update(&mut app, Event::CameraPreview(Preview::Cancel));
    let _ = crate::call::update(&mut app, Event::Camera);
    assert!(app.call.camera_preview.is_none());
    assert_ne!(app.client.state().voice.camera_phase, off);
    let again = super::start(&folder, true);
    assert_eq!(again.layout.voice.camera_preview, Some(false));
}

/// VC Panel Settings, off unless turned on: the dock shows the input and
/// output volumes, which set them as the device menus do, and the devices
/// in use, which open their menus.
#[test]
fn vc_panel_settings_puts_the_volumes_and_devices_in_the_dock() {
    let (mut app, _folder, _room) = in_call();
    assert!(!shows(&app, "Input Volume"), "off unless turned on");
    app.layout.prefs.vc_panel_settings = Some(true);
    assert!(shows(&app, "Input Volume"));
    assert!(shows(&app, "Output Volume"));
    let _ = crate::call::update(&mut app, Event::DeviceVolume(false, 150, true));
    assert_eq!(app.layout.voice.speaker_volume, Some(150));
    let voice = &app.client.state().voice;
    let (rows, current) =
        crate::call::popups::device_rows(&voice.microphones, voice.microphone.as_deref());
    let name = current
        .and_then(|current| rows.into_iter().nth(current))
        .unwrap_or_else(|| "System default".to_owned());
    interact(&mut app, |ui| {
        ui.click(name.as_str()).expect("the microphone in use");
    });
    assert_eq!(app.call.popup, Some(Popup::Input), "the microphone's menu");
}

#[test]
fn a_shared_screens_sound_can_come_from_one_app_alone_and_is_kept() {
    use crate::app::Message;
    let (mut app, folder) = preview();
    // The list opens, with the chosen app even while it plays nothing.
    let _ = app.update(Message::Call(Event::StreamApp(Some("Spotify".into()))));
    assert_eq!(app.layout.voice.stream_app.as_deref(), Some("Spotify"));
    assert_eq!(
        backcord_core::volume::stream_app().as_deref(),
        Some("Spotify")
    );
    let _ = app.update(Message::Call(Event::StreamApps));
    assert_eq!(
        app.call.stream_apps.as_deref(),
        Some(&["Spotify".to_owned()][..])
    );
    let _ = app.update(Message::Call(Event::StreamApps));
    assert!(app.call.stream_apps.is_none());
    // Its menu closed, the list goes too: opened again, it would name who
    // played sound then.
    let _ = app.update(Message::Call(Event::StreamApps));
    crate::call::popups::close_popup(&mut app);
    assert!(app.call.stream_apps.is_none());
    let _ = app.update(Message::Call(Event::StreamAppsFound(vec!["Game".into()])));
    assert!(app.call.stream_apps.is_none(), "it came too late");
    crate::layout::flush(folder.path());
    let saved = crate::layout::Layout::read(folder.path());
    assert_eq!(saved.voice.stream_app.as_deref(), Some("Spotify"));
    // Every app again.
    let _ = app.update(Message::Call(Event::StreamApp(None)));
    assert_eq!(backcord_core::volume::stream_app(), None);
}

/// Devices' "A video file…": the file chosen is listed with the devices,
/// picked, and is what Go Live shares.
#[test]
fn a_video_file_chosen_is_listed_and_picked_to_share() {
    use crate::call::ShareEvent;
    let (mut app, _folder, _) = in_call();
    let _ = crate::call::update(&mut app, Event::Open(Popup::Share));
    let count = app.call.share_listing.expect("listing");
    let _ = crate::call::update(&mut app, listed(count));
    let _ = crate::call::update(
        &mut app,
        Event::Share(ShareEvent::Tab(
            crate::call::popups::share::ShareTab::Devices,
        )),
    );
    assert!(shows(&app, "A video file…"));
    let path = std::path::PathBuf::from("/videos/trailer.mp4");
    let _ = crate::call::update(
        &mut app,
        Event::Share(ShareEvent::FileChosen(count - 1, Some(path.clone()))),
    );
    let share = app.call.share.as_ref().expect("the menu");
    assert!(
        !share.sources.contains(&Source::File(path.clone())),
        "chosen in a menu closed since"
    );
    let _ = crate::call::update(
        &mut app,
        Event::Share(ShareEvent::FileChosen(count, Some(path.clone()))),
    );
    let share = app.call.share.as_ref().expect("the menu");
    assert_eq!(share.sources[share.pick], Source::File(path));
    assert!(shows(&app, "trailer.mp4"));
}
