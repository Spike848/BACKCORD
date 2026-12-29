//! Five more plug-ins other clients have, in Plugins: Stream Crop, Camera
//! Image, Place Sounds, Trophies and Taskbar Call Buttons (`sound_extras.rs` does
//! their work). Each is off unless turned on. Their switches and settings
//! are kept in `layout.json` as `mq7_on` and `mq7_text`, by key; what's
//! only for the moment (a key starting with `~`) isn't kept.

use std::collections::BTreeMap;

use backcord_core::{camera_image::Look, voice::Device};
use backcord_iced_kit::i18n::{t, tr};
use iced::{Element, widget::text};

use super::batches::{
    Backed, BatchPlugin,
    Rule::{Here, Safe},
};
use super::extras::PluginGroup;
use super::{Pref, pref};
use crate::controls::{Kind, action, slider};
use crate::settings::{Page, Section};
use crate::{
    app::Message,
    ctx::Cx,
    form::{self, switch},
    layout::Prefs,
    sound_extras::{self, Event},
};

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundExtras {
    StreamCrop,
    CameraImage,
    PlaceSounds,
    Trophies,
    Thumbar,
}

impl SoundExtras {
    pub const ALL: [SoundExtras; 5] = [
        SoundExtras::StreamCrop,
        SoundExtras::CameraImage,
        SoundExtras::PlaceSounds,
        SoundExtras::Trophies,
        SoundExtras::Thumbar,
    ];

    /// Its key in `mq7_on`.
    pub fn key(self) -> &'static str {
        match self {
            SoundExtras::StreamCrop => "stream_crop",
            SoundExtras::CameraImage => "camera_image",
            SoundExtras::PlaceSounds => "place_sounds",
            SoundExtras::Trophies => "trophies",
            SoundExtras::Thumbar => "thumbar",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            SoundExtras::StreamCrop => "Stream Crop",
            SoundExtras::CameraImage => "Camera Image",
            SoundExtras::PlaceSounds => "Place Sounds",
            SoundExtras::Trophies => "Trophies",
            SoundExtras::Thumbar => "Taskbar Call Buttons",
        }
    }

    /// What it does.
    pub fn about(self) -> &'static str {
        match self {
            SoundExtras::StreamCrop => {
                "Cuts a stream you watch to another shape, such as 4:3 or 21:9, or to fill its tile, in place of the bars beside it. The wheel still zooms it and a drag moves it."
            }
            SoundExtras::CameraImage => {
                "Sliders for your camera's exposure, saturation and crop, as you see it and as it's sent in calls. Each camera keeps its own."
            }
            SoundExtras::PlaceSounds => {
                "A notification sound of its own for a person, a server or a channel, and a join sound for a person, chosen in its menu, or for a word a message says; the files chosen in menus can be shared as a pack, in one file."
            }
            SoundExtras::Trophies => {
                "Trophies from Bronze to Platinum for what you do in BACKCORD: messages, time in calls, days in a row. Kept on this PC; a code compares yours with a friend's."
            }
            SoundExtras::Thumbar => {
                "On Windows, buttons for Mute, Deafen, Camera and Disconnect under the window's preview in the taskbar, while you're in a call."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            SoundExtras::StreamCrop => PluginGroup::Streams,
            SoundExtras::CameraImage | SoundExtras::Thumbar => PluginGroup::Voice,
            SoundExtras::PlaceSounds => PluginGroup::Notifications,
            SoundExtras::Trophies => PluginGroup::Tools,
        }
    }
}

impl BatchPlugin for SoundExtras {
    const BACKUP: &'static [Backed] = &[
        (
            "stream_crop",
            Safe,
            &[("crop_shape", Safe), ("crop_cameras", Safe)],
        ),
        (
            "camera_image",
            Safe,
            // A camera's id is of this PC alone.
            &[("exposure", Safe), ("saturation", Safe), ("camera:*", Here)],
        ),
        (
            "place_sounds",
            Safe,
            &[("sound:*", Safe), ("word_sounds_secret", Here)],
        ),
        (
            "trophies",
            Safe,
            &[("trophy:*", Here), ("trophy_friend", Safe)],
        ),
        ("thumbar", Safe, &[]),
    ];

    fn has_settings(self) -> bool {
        self != SoundExtras::Thumbar
    }

    fn home(self) -> Option<Section> {
        match self {
            SoundExtras::StreamCrop | SoundExtras::CameraImage | SoundExtras::Thumbar => {
                Some(Section::Voice)
            }
            SoundExtras::PlaceSounds => Some(Section::Notifications),
            SoundExtras::Trophies => None,
        }
    }
}

/// Whether `plugin` is on.
pub fn is_on(prefs: &Prefs, plugin: SoundExtras) -> bool {
    prefs.mq7_on.get(plugin.key()).copied().unwrap_or(false)
}

/// A setting as written.
pub fn text_of<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs.mq7_text.get(key).map_or("", String::as_str)
}

/// Stream Crop's shape (empty for the tile's own) and "on" while cameras
/// are cut too; Camera Image's sliders for the cameras with none of their own,
/// each from 0 to 200 with 100 as the camera films; and the friend's code
/// Trophies compares with.
pub const CROP_SHAPE: &str = "crop_shape";
pub const CROP_CAMERAS: &str = "crop_cameras";
pub const EXPOSURE: &str = "exposure";
pub const SATURATION: &str = "saturation";
pub const FRIEND_CODE: &str = "trophy_friend";
/// What a camera's own look ([`Look`]) is kept under, before the camera's id.
pub const CAMERA: &str = "camera:";

/// The shapes Stream Crop offers: what's kept, and its name.
pub const SHAPES: [(&str, &str); 6] = [
    ("", "Fill the tile"),
    ("4:3", "4:3"),
    ("16:10", "16:10"),
    ("16:9", "16:9"),
    ("21:9", "21:9"),
    ("1:1", "1:1"),
];

/// A slider of Camera Image as kept: 100 unless written.
pub fn slider_of(prefs: &Prefs, key: &str) -> u32 {
    text_of(prefs, key)
        .parse()
        .map_or(100, |value: u32| value.min(200))
}

/// A setting changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(SoundExtras, bool),
    Text(String, String),
}

/// The camera Camera Image's sliders are for: the one that films.
pub fn camera(state: &backcord_core::application::AppState) -> Option<&Device> {
    let voice = &state.voice;
    backcord_core::camera::filming(voice.camera.as_deref(), &voice.cameras)
}

/// The look of the camera `id` as kept: its own, or, with none (or no camera
/// known), what the sliders said before each camera had its own.
pub fn look_of(prefs: &Prefs, id: Option<&str>) -> Look {
    id.and_then(|id| Look::read(text_of(prefs, &format!("{CAMERA}{id}"))))
        .unwrap_or_else(|| Look {
            exposure: slider_of(prefs, EXPOSURE) as i32 - 100,
            saturation: slider_of(prefs, SATURATION) as i32,
            ..Look::default()
        })
}

/// The cameras' own looks, by their ids; none while Camera Image is off.
pub fn own_looks(prefs: &Prefs) -> BTreeMap<String, Look> {
    if !is_on(prefs, SoundExtras::CameraImage) {
        return BTreeMap::new();
    }
    prefs
        .mq7_text
        .iter()
        .filter_map(|(key, kept)| Some((key.strip_prefix(CAMERA)?.to_owned(), Look::read(kept)?)))
        .collect()
}

/// Hands the core what it decides, as prefs keeps them.
pub fn apply(prefs: &Prefs) {
    let (exposure, saturation) = if is_on(prefs, SoundExtras::CameraImage) {
        (
            slider_of(prefs, EXPOSURE) as i32 - 100,
            slider_of(prefs, SATURATION) as i32,
        )
    } else {
        (0, 100)
    };
    backcord_core::camera_image::set(exposure, saturation);
    backcord_core::camera_image::set_own(own_looks(prefs));
}

/// Keeps `mq7_text`, less what's for the moment.
pub fn keep_text(root: &std::path::Path, prefs: &Prefs) {
    let kept: std::collections::BTreeMap<&String, &String> = prefs
        .mq7_text
        .iter()
        .filter(|(key, _)| !key.starts_with('~'))
        .collect();
    crate::layout::store(root, "mq7_text", kept);
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::On(plugin, on) => {
            prefs.mq7_on.insert(plugin.key().to_owned(), on);
            cx.keep("mq7_on", &cx.layout.prefs.mq7_on);
        }
        Setting::Text(key, written) => {
            let kept = !key.starts_with('~');
            if written.is_empty() {
                prefs.mq7_text.remove(&key);
            } else {
                prefs.mq7_text.insert(key, written);
            }
            if kept {
                keep_text(cx.client.root(), &cx.layout.prefs);
            }
        }
    }
    apply(&cx.layout.prefs);
}

fn write(key: &str, written: impl Into<String>) -> Message {
    pref(Pref::SoundExtras(Setting::Text(
        key.to_owned(),
        written.into(),
    )))
}

impl<'a> Page<'a> {
    /// One's settings, as its dialog shows them.
    pub(super) fn sound_extras_extra(
        self,
        plugin: SoundExtras,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let on = is_on(prefs, plugin);
        let small = |words: String| -> Element<'a, Message> {
            text(words).size(13).color(theme.secondary).into()
        };
        let mut options: Vec<Element<'a, Message>> = Vec::new();
        if !on {
            options.push(form::note(theme, tr("Turn it on to use this.")));
        }
        match plugin {
            SoundExtras::StreamCrop => {
                options.push(form::heading(theme, tr("SHAPE")));
                let chosen = text_of(prefs, CROP_SHAPE);
                options.push(form::buttons(SHAPES.map(|(kept, name)| {
                    action(
                        theme,
                        tr(name),
                        if kept == chosen {
                            Kind::Primary
                        } else {
                            Kind::Plain
                        },
                        Some(write(CROP_SHAPE, kept)),
                    )
                    .into()
                })));
                let cameras = text_of(prefs, CROP_CAMERAS) == "on";
                options.push(
                    switch(
                        tr("Cut cameras too"),
                        cameras,
                        Some(write(CROP_CAMERAS, if cameras { "" } else { "on" })),
                    )
                    .view(self.cx.look),
                );
                options.push(form::note(
                    theme,
                    tr("The picture's middle is kept and its edges cut. It's only how you see it: nothing changes for the others."),
                ));
            }
            SoundExtras::CameraImage => {
                let camera = camera(self.cx.state);
                let look = look_of(prefs, camera.map(|camera| camera.id.as_str()));
                if let Some(camera) = camera {
                    options.push(form::heading(theme, tr("CAMERA")));
                    options.push(small(camera.name.clone()));
                }
                // A camera's five numbers are kept together, under its id.
                let own = move |look: Look| {
                    camera.map(|camera| write(&format!("{CAMERA}{}", camera.id), look.written()))
                };
                options.push(
                    slider(
                        tr("Exposure"),
                        (look.exposure + 100) as u32,
                        200,
                        move |value| {
                            own(Look {
                                exposure: value as i32 - 100,
                                ..look
                            })
                            .unwrap_or_else(|| write(EXPOSURE, value.to_string()))
                        },
                    )
                    .shown(format!("{:+}", look.exposure))
                    .view(theme),
                );
                options.push(
                    slider(
                        tr("Saturation"),
                        look.saturation as u32,
                        200,
                        move |value| {
                            own(Look {
                                saturation: value as i32,
                                ..look
                            })
                            .unwrap_or_else(|| write(SATURATION, value.to_string()))
                        },
                    )
                    .view(theme),
                );
                // Only a camera has a crop: none is known, none is offered.
                if camera.is_some() {
                    let crop = move |look: Look| own(look).unwrap_or(Message::Nothing);
                    options.push(
                        slider(
                            tr("Crop"),
                            look.zoom - 100,
                            Look::NEAREST - 100,
                            move |value| {
                                crop(Look {
                                    zoom: value + 100,
                                    ..look
                                })
                            },
                        )
                        .mark(false)
                        .shown(format!("{}%", look.zoom))
                        .view(theme),
                    );
                    if look.zoom > 100 {
                        options.push(
                            slider(tr("Left to right"), look.across, 100, move |across| {
                                crop(Look { across, ..look })
                            })
                            .view(theme),
                        );
                        options.push(
                            slider(tr("Top to bottom"), look.down, 100, move |down| {
                                crop(Look { down, ..look })
                            })
                            .view(theme),
                        );
                    }
                }
                options.push(
                    action(
                        theme,
                        tr("Reset"),
                        Kind::Plain,
                        (!look.at_rest()).then_some(Message::SoundExtras(Event::CameraReset)),
                    )
                    .into(),
                );
                options.push(form::note(
                    theme,
                    tr("Each camera keeps its own, back whenever you choose it in Voice & Video."),
                ));
                options.push(form::note(
                    theme,
                    tr("They change the picture BACKCORD sends, not the camera's own settings: see it in the camera's preview or in a call. At 0 the saturation films in grey."),
                ));
            }
            SoundExtras::PlaceSounds => {
                options.push(form::note(
                    theme,
                    tr("Right-click a person, a server, a channel or a DM and choose Notification Sound. A person's sound comes first, then the channel's, then the server's; anywhere else the usual sound plays."),
                ));
                options.push(form::note(
                    theme,
                    tr("A person's menu also has Join Sound: what you hear as they come into your call, a file or one of BACKCORD's sounds, as loud as the usual one."),
                ));
                options.push(form::heading(theme, tr("SOUNDS")));
                let sounds = sound_extras::place_sounds(prefs);
                if sounds.is_empty() {
                    options.push(small(tr("None chosen yet.").to_owned()));
                }
                for (id, _, name) in sounds {
                    let place = sound_extras::place_name(self.cx.state, id);
                    options.push(form::beside(
                        small(format!("{place} · {name}")),
                        form::buttons([
                            action(
                                theme,
                                tr("Play"),
                                Kind::Plain,
                                Some(Message::SoundExtras(Event::SoundPlay(id.to_owned()))),
                            )
                            .into(),
                            action(
                                theme,
                                tr("Remove"),
                                Kind::Plain,
                                Some(Message::SoundExtras(Event::SoundClear(id.to_owned()))),
                            )
                            .into(),
                        ]),
                    ));
                }
                options.push(form::heading(theme, tr("SOUNDS BY WORD")));
                let typed = text_of(prefs, sound_extras::WORD);
                let locked = sound_extras::words_locked(prefs);
                options.push(form::beside(
                    form::field(
                        theme,
                        sound_extras::WORD,
                        tr("A word, such as dinner"),
                        typed,
                    )
                    .on_input(|typed| write(sound_extras::WORD, typed)),
                    action(
                        theme,
                        tr("Choose a File…"),
                        Kind::Plain,
                        (!typed.trim().is_empty() && !locked)
                            .then_some(Message::SoundExtras(Event::WordPick)),
                    ),
                ));
                for (word, _, name) in sound_extras::word_sounds(prefs) {
                    options.push(form::beside(
                        small(format!("{word} · {name}")),
                        form::buttons([
                            action(
                                theme,
                                tr("Play"),
                                Kind::Plain,
                                Some(Message::SoundExtras(Event::WordPlay(word.to_owned()))),
                            )
                            .into(),
                            action(
                                theme,
                                tr("Remove"),
                                Kind::Plain,
                                Some(Message::SoundExtras(Event::WordClear(word.to_owned()))),
                            )
                            .into(),
                        ]),
                    ));
                }
                options.push(form::note(
                    theme,
                    if locked {
                        tr("The words kept can't be opened on this PC now, so they can't change either.")
                    } else {
                        tr("It plays when a message that notifies you says the word, whole and in any case, before the sounds of people and places. The words are kept encrypted on this PC and never go in a pack.")
                    },
                ));
                options.push(form::heading(theme, tr("PACK")));
                options.push(form::buttons([
                    action(
                        theme,
                        tr("Export Pack"),
                        Kind::Plain,
                        Some(Message::SoundExtras(Event::PackExport)),
                    )
                    .into(),
                    action(
                        theme,
                        tr("Import Pack"),
                        Kind::Plain,
                        Some(Message::SoundExtras(Event::PackImport)),
                    )
                    .into(),
                ]));
                let said = text_of(prefs, sound_extras::PACK_SAID);
                if !said.is_empty() {
                    options.push(small(said.to_owned()));
                }
                options.push(form::note(
                    theme,
                    tr("A pack is one file with every file above and whose it is: whoever imports it gets them for the same people, servers and channels."),
                ));
            }
            SoundExtras::Trophies => {
                options.push(form::heading(theme, tr("YOUR TROPHIES")));
                let mine = sound_extras::counts(prefs);
                let friend = sound_extras::read_code(text_of(prefs, FRIEND_CODE));
                for (index, trophy) in sound_extras::TROPHIES.iter().enumerate() {
                    let mut line = t(format!(
                        "{}: {}",
                        tr(trophy.name),
                        sound_extras::progress(trophy, mine[index])
                    ));
                    if let Some(friend) = &friend {
                        line.push_str(&t(format!(
                            "  ·  friend: {}",
                            sound_extras::progress(trophy, friend[index])
                        )));
                    }
                    options.push(
                        text(line)
                            .size(14)
                            .color(if sound_extras::tier(trophy, mine[index]) > 0 {
                                theme.text
                            } else {
                                theme.secondary
                            })
                            .into(),
                    );
                    options.push(small(tr(trophy.about).to_owned()));
                }
                options.push(small(t(format!(
                    "Days in a row now: {}",
                    sound_extras::count(prefs, sound_extras::STREAK)
                ))));
                options.push(form::heading(theme, tr("COMPARE WITH A FRIEND")));
                options.push(
                    action(
                        theme,
                        tr("Copy My Code"),
                        Kind::Primary,
                        Some(Message::SoundExtras(Event::Copy(sound_extras::code(&mine)))),
                    )
                    .into(),
                );
                options.push(
                    form::field(
                        theme,
                        FRIEND_CODE,
                        tr("Paste a friend's code here"),
                        text_of(prefs, FRIEND_CODE),
                    )
                    .on_input(|typed| write(FRIEND_CODE, typed))
                    .into(),
                );
                options.push(form::note(
                    theme,
                    tr("Nothing is sent anywhere: send your code to a friend yourself, and paste theirs to see their trophies beside yours. Counting starts when this is turned on."),
                ));
            }
            SoundExtras::Thumbar => {}
        }
        (tr(plugin.name()), tr(plugin.about()), options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_one_starts_off_with_a_key_of_its_own() {
        let mut prefs = Prefs::default();
        let mut keys: Vec<&str> = SoundExtras::ALL.iter().map(|plugin| plugin.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), SoundExtras::ALL.len());
        for plugin in SoundExtras::ALL {
            assert!(!is_on(&prefs, plugin), "{plugin:?} starts off");
            prefs.mq7_on.insert(plugin.key().to_owned(), true);
            assert!(is_on(&prefs, plugin));
        }
    }
}
