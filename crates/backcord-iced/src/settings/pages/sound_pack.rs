//! A sound preset as one file, to share: its name and each sound it chose,
//! with the grid of those made here. The file is Place Sounds' own kind
//! (`sound_extras.rs`), marked as a preset's; what's read from one is a new
//! preset, which then plays.

use backcord_core::sound_maker::Notes;
use backcord_core::sounds::Sound;
use backcord_iced_kit::i18n::{t, tr};
use iced::Task;

use crate::{
    app::Message,
    ctx::Cx,
    layout::{ChosenSound, SoundPreset},
    settings::{Event as SettingsEvent, Settings},
    sound_extras::{
        PACK_LARGEST, PACK_MARK, PRESET_MOST, PRESET_PACK, pack_json, packed, unpacked,
    },
};

#[derive(Clone, Debug)]
pub enum Event {
    /// The preset playing, written where the person chooses; then how many
    /// sounds, or why it couldn't be. None when they chose nowhere.
    Export,
    Exported(Option<Result<usize, String>>),
    /// A file chosen and read.
    Import,
    Imported(Option<Result<SoundPreset, String>>),
}

fn message(event: Event) -> Message {
    Message::Settings(SettingsEvent::SoundPack(event))
}

/// `preset` as its file's text, with its sounds from the data folder
/// `root`, and how many those are.
pub fn written(root: &std::path::Path, preset: &SoundPreset) -> Result<(usize, String), String> {
    let folder = root.join(backcord_core::sounds::FOLDER);
    let mut sounds = Vec::new();
    for (sound, chosen) in &preset.files {
        let id = serde_json::to_value(sound).map_err(|error| error.to_string())?;
        let id = id.as_str().unwrap_or_default();
        let mut sound = packed(id, &folder.join(&chosen.file), &chosen.name)?;
        if let Some(made) = &chosen.made {
            sound["made"] = serde_json::to_value(made).map_err(|error| error.to_string())?;
        }
        sounds.push(sound);
    }
    let text = serde_json::json!({
        PACK_MARK: PRESET_PACK,
        "name": preset.name,
        "sounds": sounds,
    })
    .to_string();
    if text.len() as u64 > PACK_LARGEST {
        return Err(
            tr("These sounds are too large for one pack: take some away first.").to_owned(),
        );
    }
    Ok((preset.files.len(), text))
}

/// The preset a file's `text` holds, its sounds copied into the data folder
/// `root`: one for each of BACKCORD's sounds at most, without those that
/// can't be played or are too large.
pub fn read(root: &std::path::Path, text: &[u8]) -> Result<SoundPreset, String> {
    let (name, sounds) = pack_json::<PRESET_MOST>(text, PRESET_PACK)?;
    let folder = root.join(backcord_core::sounds::FOLDER);
    std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    let stamp = super::stamp();
    let mut preset = SoundPreset {
        name: name
            .chars()
            .filter(|c| !c.is_control())
            .take(super::PRESET_NAME)
            .collect(),
        ..SoundPreset::default()
    };
    if preset.name.trim().is_empty() {
        "Preset".clone_into(&mut preset.name);
    }
    for sound in sounds {
        let Ok(id) = serde_json::from_value::<Sound>(sound.id.as_str().into()) else {
            continue;
        };
        if preset.files.contains_key(&id) {
            continue;
        }
        let stem = format!("{}{stamp}-{}", super::CHOSEN, preset.files.len());
        let Some((file, name)) = unpacked(&folder, &sound, &stem)? else {
            continue;
        };
        let made = sound.made.map(Notes::tidied);
        preset.files.insert(id, ChosenSound { file, name, made });
    }
    if preset.files.is_empty() {
        return Err(tr("That pack has no sound BACKCORD can play.").to_owned());
    }
    Ok(preset)
}

impl Settings {
    pub(in crate::settings) fn sound_pack_event(
        &mut self,
        event: Event,
        cx: &mut Cx<'_>,
    ) -> Task<Message> {
        match event {
            Event::Export => {
                self.sound_note = None;
                cx.touch();
                let Some(preset) = cx.layout.voice.preset().cloned() else {
                    return Task::none();
                };
                if preset.files.is_empty() {
                    self.sound_note = Some(tr("There's no sound to export yet.").to_owned());
                    return Task::none();
                }
                return Task::perform(export(cx.client.root().to_owned(), preset), |done| {
                    message(Event::Exported(done))
                });
            }
            Event::Import => {
                self.sound_note = None;
                cx.touch();
                return Task::perform(import(cx.client.root().to_owned()), |read| {
                    message(Event::Imported(read))
                });
            }
            Event::Exported(None) | Event::Imported(None) => {}
            Event::Exported(Some(Ok(count))) => {
                cx.client.app.state.notice = Some(t(format!("{count} sounds exported.")));
                cx.touch();
            }
            Event::Exported(Some(Err(why))) | Event::Imported(Some(Err(why))) => {
                self.sound_note = Some(why);
                cx.touch();
            }
            Event::Imported(Some(Ok(preset))) => {
                self.sound_note = None;
                let count = preset.files.len();
                let voice = &mut cx.layout.voice;
                voice.sound_presets.push(preset);
                voice.sound_preset = Some(voice.sound_presets.len() - 1);
                super::keep_presets(cx, &[]);
                cx.client.app.state.notice = Some(t(format!("{count} sounds imported.")));
                cx.touch();
            }
        }
        Task::none()
    }
}

async fn export(root: std::path::PathBuf, preset: SoundPreset) -> Option<Result<usize, String>> {
    let file = crate::file_dialog::new()
        .set_title(tr("Export Pack"))
        .set_file_name("backcord-sound-preset.json")
        .save_file()
        .await?;
    let path = file.path().to_owned();
    let written = tokio::task::spawn_blocking(move || {
        let (count, text) = written(&root, &preset)?;
        crate::small_tools::write_whole(&path, text).map_err(|error| error.to_string())?;
        Ok(count)
    });
    Some(written.await.unwrap_or_else(|error| Err(error.to_string())))
}

async fn import(root: std::path::PathBuf) -> Option<Result<SoundPreset, String>> {
    let file = crate::file_dialog::new()
        .set_title(tr("Import Pack"))
        .add_filter("JSON", &["json"])
        .pick_file()
        .await?;
    let path = file.path().to_owned();
    let read = tokio::task::spawn_blocking(move || {
        let large = std::fs::metadata(&path)
            .map_err(|error| error.to_string())?
            .len();
        if large > PACK_LARGEST {
            return Err(tr("That file isn't a sound pack.").to_owned());
        }
        read(
            &root,
            &std::fs::read(&path).map_err(|error| error.to_string())?,
        )
    });
    Some(read.await.unwrap_or_else(|error| Err(error.to_string())))
}
