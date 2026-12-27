//! Sounds made in Settings › Notifications, on the grid or from the
//! microphone, and a sound preset as one file. No device is opened.

use backcord_core::{
    sound_maker::{Notes, STEPS},
    sounds::Sound,
};

use super::{preview, settings::open, shows};
use crate::{
    app::{App, Message},
    layout::{ChosenSound, SoundPreset},
    settings::{
        Event, Pref, Section,
        sound_maker::{Event as Make, Maker, keep_made},
        sound_pack::{Event as Pack, read, written},
        sound_recording,
    },
};

/// The place of the sound of a message in `Sound::ALL`.
const MESSAGE: usize = 6;

fn make(app: &mut App, event: Make) {
    let _ = app.update(Message::Settings(Event::SoundMaker(event)));
}

fn maker(app: &App) -> Option<&Maker> {
    app.win.settings.get()?.sound_maker.as_ref()
}

fn recording(app: &App) -> bool {
    app.win.settings.get().is_some_and(sound_recording)
}

fn grid() -> Notes {
    let mut notes = Notes::default();
    notes.steps[0] = Some(2);
    notes.steps[3] = Some(7);
    notes
}

/// What Save writes, handed back as it is once written, for the preset
/// `into` that played at the click.
fn saved(app: &mut App, into: Option<(usize, &str)>, made: &ChosenSound) {
    let _ = app.update(Message::Settings(Event::SoundMade(
        MESSAGE,
        into.map(|(at, name)| (at, name.to_owned())),
        Ok(made.clone()),
    )));
}

#[test]
fn notes_made_for_a_sound_play_for_it_and_open_again_as_they_were() {
    let (mut app, folder) = preview();
    crate::tests::install_fonts();
    open(&mut app, Section::Notifications);
    assert!(!shows(&app, "Length of a step"), "closed at first");
    make(&mut app, Make::Open(MESSAGE));
    assert!(shows(&app, "Length of a step"));
    make(&mut app, Make::Save);
    assert!(maker(&app).is_some(), "nothing to save yet");
    make(&mut app, Make::Note(0, Some(2)));
    make(&mut app, Make::Note(3, Some(7)));
    make(&mut app, Make::Note(STEPS, Some(1)));
    make(&mut app, Make::Save);
    let made = keep_made(folder.path(), &grid().sound(), Some(grid())).expect("written");
    assert!(made.file.ends_with(".ogg"));
    saved(&mut app, None, &made);
    assert!(maker(&app).is_none(), "it closes once saved");
    let voice = &app.layout.voice;
    assert_eq!(voice.sound_presets[0].files[&Sound::Message], made);
    assert!(voice.sound_file(folder.path(), Sound::Message).is_some());
    assert!(shows(&app, "My notes"));
    // Its grid is kept with it, and shows again.
    let kept = super::settings::stored(&folder);
    let kept = &kept["sound_presets"][0]["files"]["message"]["made"];
    assert_eq!(kept["steps"][3], 7);
    make(&mut app, Make::Open(MESSAGE));
    assert_eq!(maker(&app).map(|maker| &maker.notes), Some(&grid()));
    make(&mut app, Make::Open(MESSAGE));
    assert!(maker(&app).is_none(), "the same button closes it");
}

#[test]
fn a_recording_goes_on_only_from_record_to_stop() {
    let (mut app, _folder) = preview();
    crate::tests::install_fonts();
    open(&mut app, Section::Notifications);
    make(&mut app, Make::Open(MESSAGE));
    make(&mut app, Make::Records(true));
    assert!(!recording(&app), "not by itself");
    make(&mut app, Make::Record);
    assert!(recording(&app));
    assert!(shows(&app, "Stop"));
    assert!(!shows(&app, "Begins at"), "nothing to cut yet");
    make(&mut app, Make::Beat);
    assert!(recording(&app), "a beat ends nothing");
    make(&mut app, Make::Stop);
    assert!(!recording(&app));
    assert!(shows(&app, "Record again"));
    assert!(shows(&app, "Begins at"));
    // The grid shown instead stops it.
    make(&mut app, Make::Record);
    make(&mut app, Make::Records(false));
    assert!(!recording(&app));
    // So does leaving the page, and closing Settings.
    make(&mut app, Make::Records(true));
    make(&mut app, Make::Record);
    let _ = app.update(Message::Settings(Event::Open(Section::Messages)));
    assert!(maker(&app).is_none());
    make(&mut app, Make::Record);
    assert!(maker(&app).is_none(), "no maker, no microphone");
}

#[test]
fn a_call_ends_a_recording_and_starts_none() {
    use backcord_core::{application::Action, voice::Command};
    let (mut app, _folder) = preview();
    crate::tests::install_fonts();
    open(&mut app, Section::Notifications);
    make(&mut app, Make::Open(MESSAGE));
    make(&mut app, Make::Records(true));
    make(&mut app, Make::Record);
    app.client
        .dispatch(Action::Voice(Command::Join("lounge".into())));
    let _ = app.sync();
    assert!(app.client.state().voice.active());
    assert!(!recording(&app));
    make(&mut app, Make::Record);
    assert!(!recording(&app));
    assert!(shows(&app, "You're in a call: this works outside one."));
}

#[test]
fn a_preset_goes_through_a_file_with_its_sounds_and_grids() {
    let from = tempfile::tempdir().expect("a folder");
    let mut preset = SoundPreset {
        name: "Marimba".into(),
        ..SoundPreset::default()
    };
    for (sound, made) in [(Sound::Message, Some(grid())), (Sound::Join, None)] {
        let kept = keep_made(from.path(), &grid().sound(), made).expect("written");
        preset.files.insert(sound, kept);
    }
    let (count, text) = written(from.path(), &preset).expect("a pack");
    assert_eq!(count, 2);

    let (mut app, to) = preview();
    let got = read(to.path(), text.as_bytes()).expect("read");
    assert_eq!(got.name, "Marimba");
    assert_eq!(got.files.len(), 2);
    assert_eq!(got.files[&Sound::Message].made, Some(grid()));
    assert_eq!(got.files[&Sound::Join].made, None);
    let sounds = to.path().join(backcord_core::sounds::FOLDER);
    assert!(
        got.files
            .values()
            .all(|kept| sounds.join(&kept.file).exists())
    );
    // It's a preset of its own, and plays.
    open(&mut app, Section::Notifications);
    let _ = app.update(Message::Settings(Event::SoundPack(Pack::Imported(Some(
        Ok(got),
    )))));
    assert_eq!(app.layout.voice.sound_preset, Some(0));
    assert_eq!(app.layout.voice.sound_presets[0].name, "Marimba");
    assert!(
        app.layout
            .voice
            .sound_file(to.path(), Sound::Join)
            .is_some()
    );
}

#[test]
fn a_bad_pack_of_a_preset_is_refused_or_taken_in_part() {
    let folder = tempfile::tempdir().expect("a folder");
    let read = |pack: serde_json::Value| read(folder.path(), pack.to_string().as_bytes());
    assert!(read(serde_json::json!({})).is_err());
    let places = serde_json::json!({ "backcord_sound_pack": 1, "sounds": [] });
    assert!(read(places).unwrap_err().contains("Place Sounds"));
    let good = keep_made(folder.path(), &grid().sound(), None).expect("written");
    let path = folder
        .path()
        .join(backcord_core::sounds::FOLDER)
        .join(&good.file);
    let good = crate::backdrop::base64(&std::fs::read(path).expect("the sound"));
    let large = vec![0u8; backcord_core::sounds::LARGEST_FILE + 1];
    let sound =
        |id: &str, data: &str| serde_json::json!({ "id": id, "name": "a.ogg", "data": data });
    let pack = |sounds: Vec<serde_json::Value>| serde_json::json!({ "backcord_sound_pack": 2, "name": " ", "sounds": sounds });
    let bad = [
        sound("message", "bm90IGEgc291bmQ="),
        sound("join", &crate::backdrop::base64(&large)),
        sound("no such sound", &good),
    ];
    assert!(read(pack(bad.to_vec())).is_err(), "none can be played");
    let mut many = bad.to_vec();
    many.resize(Sound::ALL.len(), sound("mention", &good));
    let got = read(pack(many.clone())).expect("the one that can");
    assert_eq!(got.name, "Preset");
    assert_eq!(got.files.keys().collect::<Vec<_>>(), [&Sound::Mention]);
    many.push(sound("mention", &good));
    let refused = read(pack(many)).unwrap_err();
    assert_eq!(refused, "That pack has too many sounds.");
}

/// Another preset chosen, or the one there deleted, while a sound is
/// written: it goes where it was made for, or in a preset of its own.
#[test]
fn a_sound_saved_goes_in_the_preset_it_was_made_for() {
    let (mut app, folder) = preview();
    crate::tests::install_fonts();
    open(&mut app, Section::Notifications);
    let new = |app: &mut App| {
        let _ = app.update(Message::Settings(Event::Pref(Pref::NewPreset)));
    };
    new(&mut app);
    new(&mut app);
    let made = || keep_made(folder.path(), &grid().sound(), None).expect("written");
    let first = made();
    saved(&mut app, Some((0, "Preset 1")), &first);
    let voice = &app.layout.voice;
    assert_eq!(voice.sound_preset, Some(1), "the one playing stays");
    assert_eq!(voice.sound_presets[0].files[&Sound::Message], first);
    assert!(voice.sound_presets[1].files.is_empty());

    // The first deleted: the second is in its place, and isn't it.
    let _ = app.update(Message::Settings(Event::Pref(Pref::SoundPreset(1))));
    let _ = app.update(Message::Settings(Event::Pref(Pref::DeletePreset)));
    let second = made();
    saved(&mut app, Some((0, "Preset 1")), &second);
    let voice = &app.layout.voice;
    assert_eq!(voice.sound_presets.len(), 2);
    assert!(voice.sound_presets[0].files.is_empty());
    assert_eq!(voice.sound_presets[1].files[&Sound::Message], second);
    assert_eq!(voice.sound_preset, Some(1));
}

/// A preset made while a pack is still read leaves the pack's files, just
/// written, and deletes an old one that nothing chooses.
#[test]
fn a_sound_just_written_is_kept_and_an_old_one_let_go() {
    let from = tempfile::tempdir().expect("a folder");
    let mut preset = SoundPreset::default();
    let kept = keep_made(from.path(), &grid().sound(), None).expect("written");
    preset.files.insert(Sound::Join, kept);
    let (_, text) = written(from.path(), &preset).expect("a pack");

    let (mut app, folder) = preview();
    open(&mut app, Section::Notifications);
    let sounds = folder.path().join(backcord_core::sounds::FOLDER);
    let got = read(folder.path(), text.as_bytes()).expect("read");
    let fresh = sounds.join(&got.files[&Sound::Join].file);
    let minutes = |ago: u64| {
        let then = std::time::SystemTime::now() - std::time::Duration::from_secs(ago * 60);
        let stamp = then
            .duration_since(std::time::UNIX_EPOCH)
            .expect("after 1970")
            .as_nanos();
        let file = sounds.join(format!("chosen-{stamp}-0.ogg"));
        std::fs::write(&file, b"x").expect("written");
        file
    };
    let (nine, eleven) = (minutes(9), minutes(11));
    let _ = app.update(Message::Settings(Event::Pref(Pref::NewPreset)));
    let _ = app.update(Message::Settings(Event::Pref(Pref::DeletePreset)));
    assert!(fresh.exists(), "the pack's");
    assert!(nine.exists(), "still new");
    assert!(!eleven.exists(), "old, and nothing chooses it");
    let _ = app.update(Message::Settings(Event::SoundPack(Pack::Imported(Some(
        Ok(got),
    )))));
    assert!(fresh.exists());
    // Let go by the change itself, it goes at once.
    let _ = app.update(Message::Settings(Event::Pref(Pref::DeletePreset)));
    assert!(!fresh.exists());
}
