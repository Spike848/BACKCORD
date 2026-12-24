//! Soundboard, as Discord's server settings have it: the server's sounds
//! with their emoji and who added each, Upload Sound, and a sound's Edit
//! and Delete for those who may change it. Upload and Edit open Discord's
//! form: the file (for a new one), Sound Name, Related Emoji and Sound
//! Volume. See "Soundboard" in docs/discord/server-settings.md.

use crate::chat::{ServerSound, SoundsAction};
use crate::discord::emoji_picture;

/// Discord's limits on a sound's name, in characters.
pub const SOUND_NAME_MIN: usize = 2;
pub const SOUND_NAME_LIMIT: usize = 32;

/// Something done on Soundboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SoundInput {
    /// Upload Sound opens the form for a new one.
    Upload,
    /// The file chosen for a new one, by its path.
    File(String),
    /// Edit, by id.
    Edit(String),
    Name(String),
    /// The related emoji: a Unicode one, a custom one's `name:id`, as the
    /// emoji picker gives it, or empty for none.
    Emoji(String),
    /// From 0 to 100.
    Volume(u8),
    /// Upload or Save.
    Save,
    /// Never mind.
    Close,
    /// Delete asks first, by id; Confirm deletes, Cancel doesn't.
    Delete(String),
    Confirm,
    Cancel,
}

/// Upload a Sound's or Edit Sound's form.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SoundForm {
    /// The sound changed, none for a new one, which takes a file.
    pub id: Option<String>,
    pub file: Option<String>,
    pub name: String,
    /// The Unicode emoji chosen.
    pub emoji: String,
    /// The custom emoji chosen, or the one a sound already has, by id.
    pub emoji_id: Option<String>,
    pub volume: u8,
}

/// Soundboard, as fetched.
#[derive(Clone, Debug, Default)]
pub struct SoundsPage {
    pub sounds: Vec<ServerSound>,
    pub form: Option<SoundForm>,
    /// The sound Delete asks about.
    pub deleting: Option<String>,
    /// Discord is taking a change.
    pub busy: bool,
    pub error: Option<String>,
}

impl SoundForm {
    /// A new sound's form.
    fn new() -> Self {
        Self {
            volume: 100,
            ..Self::default()
        }
    }

    /// A sound's form, as the sound stands.
    fn edit(sound: ServerSound) -> Self {
        Self {
            id: Some(sound.id),
            file: None,
            name: sound.name,
            // A custom one's name isn't an emoji to send.
            emoji: sound
                .emoji
                .filter(|_| sound.emoji_id.is_none())
                .unwrap_or_default(),
            emoji_id: sound.emoji_id,
            volume: sound.volume,
        }
    }

    /// What the form sends, once it has what Discord needs.
    pub fn action(&self) -> Option<SoundsAction> {
        let name = self.name.trim();
        let length = name.chars().count();
        let named = (SOUND_NAME_MIN..=SOUND_NAME_LIMIT).contains(&length);
        (named && (self.id.is_some() || self.file.is_some())).then(|| SoundsAction::Save {
            id: self.id.clone(),
            name: name.to_owned(),
            volume: self.volume.min(100),
            emoji: Some(self.emoji.trim())
                .filter(|emoji| !emoji.is_empty())
                .map(str::to_owned),
            emoji_id: self.emoji_id.clone(),
            file: self.file.clone().filter(|_| self.id.is_none()),
        })
    }
}

impl SoundsPage {
    pub fn new(sounds: Vec<ServerSound>) -> Self {
        Self {
            sounds,
            ..Self::default()
        }
    }

    /// The pictures it shows: the sounds' custom emoji and the form's, and
    /// who added each.
    pub fn pictures(&self) -> Vec<String> {
        self.sounds
            .iter()
            .flat_map(|sound| {
                [
                    sound.emoji_id.as_deref().and_then(emoji_picture),
                    sound.user.as_ref().map(|user| user.avatar.clone()),
                ]
            })
            .flatten()
            .chain(
                self.form
                    .as_ref()
                    .and_then(|form| form.emoji_id.as_deref())
                    .and_then(emoji_picture),
            )
            .filter(|url| !url.is_empty())
            .collect()
    }

    /// Whether the open form holds something not saved.
    pub(super) fn edited(&self) -> bool {
        let Some(form) = &self.form else {
            return false;
        };
        let was = match &form.id {
            Some(id) => self
                .sounds
                .iter()
                .find(|sound| sound.id == *id)
                .cloned()
                .map(SoundForm::edit),
            None => Some(SoundForm::new()),
        };
        was.as_ref() != Some(form)
    }

    /// Takes in the list after a change: the form closes once it's taken.
    pub(super) fn loaded(&mut self, result: Result<Vec<ServerSound>, String>) {
        self.busy = false;
        match result {
            Ok(sounds) => {
                self.sounds = sounds;
                self.form = None;
                self.deleting = None;
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
    }

    /// Takes in a sound just made, without the list Discord didn't send.
    pub(in crate::application) fn made(&mut self, sound: ServerSound) {
        let mut sounds = std::mem::take(&mut self.sounds);
        sounds.retain(|known| known.id != sound.id);
        sounds.push(sound);
        self.loaded(Ok(sounds));
    }

    /// What an input asks of Discord; `may_change` says whether this
    /// account may change a sound, by who added it, and `may_upload`
    /// whether it may add one.
    pub(in crate::application) fn input(
        &mut self,
        input: SoundInput,
        may_upload: bool,
        may_change: impl Fn(Option<&str>) -> bool,
    ) -> Option<SoundsAction> {
        if self.busy {
            return None;
        }
        let allowed = |id: &str| {
            self.sounds
                .iter()
                .find(|sound| sound.id == id)
                .filter(|sound| may_change(sound.user_id.as_deref()))
                .cloned()
        };
        match input {
            SoundInput::Upload if may_upload => {
                self.form = Some(SoundForm::new());
                self.error = None;
            }
            SoundInput::Upload => {}
            SoundInput::File(path) => {
                if let Some(form) = self.form.as_mut().filter(|form| form.id.is_none()) {
                    // A new sound is named after its file, as Discord's is.
                    if form.name.trim().is_empty() {
                        form.name = std::path::Path::new(&path)
                            .file_stem()
                            .map(|stem| {
                                stem.to_string_lossy()
                                    .chars()
                                    .take(SOUND_NAME_LIMIT)
                                    .collect()
                            })
                            .unwrap_or_default();
                    }
                    form.file = Some(path);
                }
            }
            SoundInput::Edit(id) => {
                if let Some(sound) = allowed(&id) {
                    self.form = Some(SoundForm::edit(sound));
                    self.error = None;
                }
            }
            SoundInput::Name(name) => {
                if let Some(form) = &mut self.form {
                    form.name = name.chars().take(SOUND_NAME_LIMIT).collect();
                }
            }
            SoundInput::Emoji(emoji) => {
                if let Some(form) = &mut self.form {
                    let custom = emoji
                        .rsplit_once(':')
                        .map(|(_, id)| id.to_owned())
                        .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()));
                    form.emoji = if custom.is_some() {
                        String::new()
                    } else {
                        emoji
                    };
                    form.emoji_id = custom;
                }
            }
            SoundInput::Volume(volume) => {
                if let Some(form) = &mut self.form {
                    form.volume = volume.min(100);
                }
            }
            SoundInput::Save => {
                let action = self.form.as_ref()?.action()?;
                self.busy = true;
                self.error = None;
                return Some(action);
            }
            SoundInput::Close => {
                self.form = None;
                self.error = None;
            }
            SoundInput::Delete(id) => {
                if allowed(&id).is_some() {
                    self.deleting = Some(id);
                    self.error = None;
                }
            }
            SoundInput::Confirm => {
                let id = self.deleting.clone()?;
                self.busy = true;
                return Some(SoundsAction::Delete(id));
            }
            SoundInput::Cancel => self.deleting = None,
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sound(id: &str, user: &str) -> ServerSound {
        ServerSound {
            id: id.into(),
            name: format!("Sound {id}"),
            volume: 80,
            emoji: Some("🔔".into()),
            emoji_id: None,
            user_id: Some(user.into()),
            user: None,
        }
    }

    #[test]
    fn a_sound_is_uploaded_edited_and_deleted_by_who_may() {
        let mine = |user: Option<&str>| user == Some("me");
        let mut page = SoundsPage::new(vec![sound("1", "me"), sound("2", "bob")]);
        assert_eq!(page.input(SoundInput::Upload, false, mine), None);
        assert!(page.form.is_none(), "uploading takes the permission");
        page.input(SoundInput::Upload, true, mine);
        assert_eq!(
            page.input(SoundInput::Save, true, mine),
            None,
            "a file first"
        );
        page.input(SoundInput::File("/tmp/Air horn.ogg".into()), true, mine);
        assert_eq!(page.form.as_ref().unwrap().name, "Air horn");
        page.input(SoundInput::Volume(150), true, mine);
        assert_eq!(
            page.input(SoundInput::Save, true, mine),
            Some(SoundsAction::Save {
                id: None,
                name: "Air horn".into(),
                volume: 100,
                emoji: None,
                emoji_id: None,
                file: Some("/tmp/Air horn.ogg".into())
            })
        );
        page.loaded(Ok(vec![
            sound("1", "me"),
            sound("2", "bob"),
            sound("3", "me"),
        ]));
        assert!(page.form.is_none() && !page.busy);
        page.input(SoundInput::Edit("2".into()), true, mine);
        assert!(page.form.is_none(), "Bob's isn't hers to change");
        page.input(SoundInput::Edit("1".into()), true, mine);
        page.input(SoundInput::Name("x".into()), true, mine);
        assert_eq!(page.input(SoundInput::Save, true, mine), None, "too short");
        page.input(SoundInput::Name("Bell".into()), true, mine);
        assert!(matches!(
            page.input(SoundInput::Save, true, mine),
            Some(SoundsAction::Save { id: Some(id), file: None, .. }) if id == "1"
        ));
        page.loaded(Err("no".into()));
        assert_eq!(page.error.as_deref(), Some("no"));
        assert!(page.form.is_some(), "the form stays for another try");
        page.input(SoundInput::Close, true, mine);
        page.input(SoundInput::Delete("1".into()), true, mine);
        assert_eq!(
            page.input(SoundInput::Confirm, true, mine),
            Some(SoundsAction::Delete("1".into()))
        );
    }

    /// A sound Discord made closes its form though the list never came: the
    /// form left open would make it twice.
    #[test]
    fn a_sound_made_without_a_list_joins_those_known() {
        let mut page = SoundsPage::new(vec![sound("1", "me")]);
        page.input(SoundInput::Upload, true, |_| true);
        page.input(SoundInput::File("/tmp/Bell.ogg".into()), true, |_| true);
        assert!(page.input(SoundInput::Save, true, |_| true).is_some());
        page.made(sound("2", "me"));
        assert!(page.form.is_none() && !page.busy && page.error.is_none());
        let ids: Vec<&str> = page.sounds.iter().map(|sound| sound.id.as_str()).collect();
        assert_eq!(ids, ["1", "2"]);
    }

    /// A sound keeps its custom emoji as it's renamed or made quieter, and
    /// loses it to one written.
    #[test]
    fn a_custom_emoji_is_kept_until_another_is_written() {
        let mut page = SoundsPage::new(vec![ServerSound {
            emoji: Some("talk".into()),
            emoji_id: Some("77".into()),
            ..sound("1", "me")
        }]);
        let saved = |page: &SoundsPage| match page.form.as_ref().unwrap().action() {
            Some(SoundsAction::Save {
                emoji, emoji_id, ..
            }) => (emoji, emoji_id),
            other => panic!("{other:?}"),
        };
        page.input(SoundInput::Edit("1".into()), true, |_| true);
        assert!(!page.edited(), "as it opened");
        page.input(SoundInput::Volume(40), true, |_| true);
        assert!(page.edited());
        assert_eq!(saved(&page), (None, Some("77".into())));
        page.input(SoundInput::Emoji("🔔".into()), true, |_| true);
        assert_eq!(saved(&page), (Some("🔔".into()), None));
        // Another custom one, as the emoji picker gives it.
        page.input(SoundInput::Emoji("party:78".into()), true, |_| true);
        assert_eq!(saved(&page), (None, Some("78".into())));
        page.input(SoundInput::Emoji(String::new()), true, |_| true);
        assert_eq!(saved(&page), (None, None));
    }
}
