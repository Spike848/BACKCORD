//! Five more plug-ins other clients have, in Plugins: Stream Crop, Camera
//! Image, Place Sounds, Trophies and Taskbar Call Buttons (`mq7.rs` does
//! their work). Each is off unless turned on. Their switches and settings
//! are kept in `layout.json` as `mq7_on` and `mq7_text`, by key; what's
//! only for the moment (a key starting with `~`) isn't kept.

use backcord_iced_kit::i18n::{t, tr};
use iced::{Element, widget::text};

use super::extras::{Card, Extra, PluginGroup};
use super::{Pref, pref};
use crate::controls::{Kind, action, slider};
use crate::settings::Page;
use crate::{
    app::Message,
    ctx::Cx,
    form::{self, switch},
    layout::Prefs,
    mq7::{self, Event},
};

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mq7 {
    StreamCrop,
    CameraImage,
    PlaceSounds,
    Trophies,
    Thumbar,
}

impl Mq7 {
    pub const ALL: [Mq7; 5] = [
        Mq7::StreamCrop,
        Mq7::CameraImage,
        Mq7::PlaceSounds,
        Mq7::Trophies,
        Mq7::Thumbar,
    ];

    /// Its key in `mq7_on`.
    pub fn key(self) -> &'static str {
        match self {
            Mq7::StreamCrop => "stream_crop",
            Mq7::CameraImage => "camera_image",
            Mq7::PlaceSounds => "place_sounds",
            Mq7::Trophies => "trophies",
            Mq7::Thumbar => "thumbar",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Mq7::StreamCrop => "Stream Crop",
            Mq7::CameraImage => "Camera Image",
            Mq7::PlaceSounds => "Place Sounds",
            Mq7::Trophies => "Trophies",
            Mq7::Thumbar => "Taskbar Call Buttons",
        }
    }

    /// What it does.
    pub fn about(self) -> &'static str {
        match self {
            Mq7::StreamCrop => {
                "Cuts a stream you watch to another shape, such as 4:3 or 21:9, or to fill its tile, in place of the bars beside it. The wheel still zooms it and a drag moves it."
            }
            Mq7::CameraImage => {
                "Sliders for your camera's exposure and saturation, as you see it and as it's sent in calls."
            }
            Mq7::PlaceSounds => {
                "A notification sound of its own for a person, a server or a channel, chosen in its menu; all of them can be shared as a pack, in one file."
            }
            Mq7::Trophies => {
                "Trophies from Bronze to Platinum for what you do in BACKCORD: messages, time in calls, days in a row. Kept on this PC; a code compares yours with a friend's."
            }
            Mq7::Thumbar => {
                "On Windows, buttons for Mute, Deafen, Camera and Disconnect under the window's preview in the taskbar, while you're in a call."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            Mq7::StreamCrop => PluginGroup::Streams,
            Mq7::CameraImage | Mq7::Thumbar => PluginGroup::Voice,
            Mq7::PlaceSounds => PluginGroup::Notifications,
            Mq7::Trophies => PluginGroup::Tools,
        }
    }

    /// Whether its gear opens settings.
    fn has_settings(self) -> bool {
        self != Mq7::Thumbar
    }
}

/// Whether `plugin` is on.
pub fn is_on(prefs: &Prefs, plugin: Mq7) -> bool {
    prefs.mq7_on.get(plugin.key()).copied().unwrap_or(false)
}

/// A setting as written.
pub fn text_of<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs.mq7_text.get(key).map_or("", String::as_str)
}

/// Stream Crop's shape (empty for the tile's own) and "on" while cameras
/// are cut too; Camera Image's sliders, each from 0 to 200 with 100 as the
/// camera films; and the friend's code Trophies compares with.
pub const CROP_SHAPE: &str = "crop_shape";
pub const CROP_CAMERAS: &str = "crop_cameras";
pub const EXPOSURE: &str = "exposure";
pub const SATURATION: &str = "saturation";
pub const FRIEND_CODE: &str = "trophy_friend";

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
    On(Mq7, bool),
    Text(String, String),
}

/// Hands the core what it decides, as prefs keeps them.
pub fn apply(prefs: &Prefs) {
    let (exposure, saturation) = if is_on(prefs, Mq7::CameraImage) {
        (
            slider_of(prefs, EXPOSURE) as i32 - 100,
            slider_of(prefs, SATURATION) as i32,
        )
    } else {
        (0, 100)
    };
    backcord_core::mq7_camera::set(exposure, saturation);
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
    pref(Pref::Mq7(Setting::Text(key.to_owned(), written.into())))
}

impl<'a> Page<'a> {
    /// Their cards.
    pub(super) fn mq7_cards(self) -> Vec<Option<Card<'a>>> {
        let prefs = &self.cx.layout.prefs;
        Mq7::ALL
            .iter()
            .map(|plugin| {
                let on = is_on(prefs, *plugin);
                self.plugin(
                    tr(plugin.name()),
                    tr(plugin.about()),
                    on,
                    Pref::Mq7(Setting::On(*plugin, !on)),
                    plugin.has_settings().then_some(Extra::Mq7(*plugin)),
                )
            })
            .collect()
    }

    /// One's settings, as its dialog shows them.
    pub(super) fn mq7_extra(
        self,
        plugin: Mq7,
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
            Mq7::StreamCrop => {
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
            Mq7::CameraImage => {
                let exposure = slider_of(prefs, EXPOSURE);
                let saturation = slider_of(prefs, SATURATION);
                options.push(
                    slider(tr("Exposure"), exposure, 200, |value| {
                        write(EXPOSURE, value.to_string())
                    })
                    .shown(format!("{:+}", exposure as i32 - 100))
                    .view(theme),
                );
                options.push(
                    slider(tr("Saturation"), saturation, 200, |value| {
                        write(SATURATION, value.to_string())
                    })
                    .view(theme),
                );
                options.push(
                    action(
                        theme,
                        tr("Reset"),
                        Kind::Plain,
                        (exposure != 100 || saturation != 100)
                            .then_some(Message::Mq7(Event::CameraReset)),
                    )
                    .into(),
                );
                options.push(form::note(
                    theme,
                    tr("They change the picture BACKCORD sends, not the camera's own settings: see it in the camera's preview or in a call. At 0 the saturation films in grey."),
                ));
            }
            Mq7::PlaceSounds => {
                options.push(form::note(
                    theme,
                    tr("Right-click a person, a server, a channel or a DM and choose Notification Sound. A person's sound comes first, then the channel's, then the server's; anywhere else the usual sound plays."),
                ));
                options.push(form::heading(theme, tr("SOUNDS")));
                let sounds = mq7::place_sounds(prefs);
                if sounds.is_empty() {
                    options.push(small(tr("None chosen yet.").to_owned()));
                }
                for (id, _, name) in sounds {
                    let place = mq7::place_name(self.cx.state, id);
                    options.push(form::beside(
                        small(format!("{place} · {name}")),
                        form::buttons([
                            action(
                                theme,
                                tr("Play"),
                                Kind::Plain,
                                Some(Message::Mq7(Event::SoundPlay(id.to_owned()))),
                            )
                            .into(),
                            action(
                                theme,
                                tr("Remove"),
                                Kind::Plain,
                                Some(Message::Mq7(Event::SoundClear(id.to_owned()))),
                            )
                            .into(),
                        ]),
                    ));
                }
                options.push(form::heading(theme, tr("PACK")));
                options.push(form::buttons([
                    action(
                        theme,
                        tr("Export Pack"),
                        Kind::Plain,
                        Some(Message::Mq7(Event::PackExport)),
                    )
                    .into(),
                    action(
                        theme,
                        tr("Import Pack"),
                        Kind::Plain,
                        Some(Message::Mq7(Event::PackImport)),
                    )
                    .into(),
                ]));
                let said = text_of(prefs, mq7::PACK_SAID);
                if !said.is_empty() {
                    options.push(small(said.to_owned()));
                }
                options.push(form::note(
                    theme,
                    tr("A pack is one file with every sound above and whose it is: whoever imports it gets them for the same people, servers and channels."),
                ));
            }
            Mq7::Trophies => {
                options.push(form::heading(theme, tr("YOUR TROPHIES")));
                let mine = mq7::counts(prefs);
                let friend = mq7::read_code(text_of(prefs, FRIEND_CODE));
                for (index, trophy) in mq7::TROPHIES.iter().enumerate() {
                    let mut line = t(format!(
                        "{}: {}",
                        tr(trophy.name),
                        mq7::progress(trophy, mine[index])
                    ));
                    if let Some(friend) = &friend {
                        line.push_str(&t(format!(
                            "  ·  friend: {}",
                            mq7::progress(trophy, friend[index])
                        )));
                    }
                    options.push(
                        text(line)
                            .size(14)
                            .color(if mq7::tier(trophy, mine[index]) > 0 {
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
                    mq7::count(prefs, mq7::STREAK)
                ))));
                options.push(form::heading(theme, tr("COMPARE WITH A FRIEND")));
                options.push(
                    action(
                        theme,
                        tr("Copy My Code"),
                        Kind::Primary,
                        Some(Message::Mq7(Event::Copy(mq7::code(&mine)))),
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
            Mq7::Thumbar => {}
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
        let mut keys: Vec<&str> = Mq7::ALL.iter().map(|plugin| plugin.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), Mq7::ALL.len());
        for plugin in Mq7::ALL {
            assert!(!is_on(&prefs, plugin), "{plugin:?} starts off");
            prefs.mq7_on.insert(plugin.key().to_owned(), true);
            assert!(is_on(&prefs, plugin));
        }
    }
}
