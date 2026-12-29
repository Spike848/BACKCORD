//! Advanced's Picture cache: where it is, moving it to another disk and back
//! (`backcord_discord::cache::move_media`), away from the window's thread.

use std::path::{Path, PathBuf};

use backcord_core::media_cache::{self, NotMoved, Place};
use backcord_iced_kit::i18n::{tf, tr};
use iced::{Element, Task, widget::text};

use crate::{
    app::Message,
    controls::{Kind, action},
    form,
    settings::{Event as SettingsEvent, Page},
};

#[derive(Debug, Default)]
pub struct State {
    /// They're being copied.
    moving: bool,
    /// How the last move went.
    note: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// Which folder to move them to, then the one picked.
    Pick,
    Picked(Option<PathBuf>),
    /// Back to the data folder.
    Back,
    Moved(Result<(), NotMoved>),
}

fn message(event: Event) -> Message {
    Message::Settings(SettingsEvent::PicturePlace(event))
}

/// Where the pictures are, to open it: from the data folder `root`.
pub fn folder(root: &Path) -> PathBuf {
    match media_cache::place() {
        Place::Moved(folder) => folder,
        Place::Usual | Place::Gone(_) => root.join("discord-media"),
    }
}

fn why(error: &NotMoved) -> String {
    match error {
        NotMoved::Inside => {
            tr("That folder is BACKCORD's own. Choose another one, on the other disk.").to_owned()
        }
        NotMoved::Copy(error) => tf(
            "The pictures couldn't be moved, so they stay where they were: {}",
            std::slice::from_ref(error),
        ),
    }
}

impl State {
    pub fn update(&mut self, event: Event) -> Task<Message> {
        let to = match event {
            Event::Moved(done) => {
                self.moving = false;
                self.note = Some(match done {
                    Ok(()) => tr("Moved. The old copy is deleted at BACKCORD's next start.").into(),
                    Err(error) => why(&error),
                });
                return Task::none();
            }
            _ if self.moving => return Task::none(),
            Event::Picked(None) => return Task::none(),
            Event::Pick => {
                return Task::perform(
                    async {
                        crate::file_dialog::new()
                            .set_title(tr("Where to keep the picture cache"))
                            .pick_folder()
                            .await
                            .map(|folder| folder.path().to_owned())
                    },
                    |folder| message(Event::Picked(folder)),
                );
            }
            Event::Picked(Some(folder)) => Some(folder),
            Event::Back => None,
        };
        self.moving = true;
        self.note = None;
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || media_cache::move_to(to.as_deref()))
                    .await
                    .unwrap_or_else(|error| Err(NotMoved::Copy(error.to_string())))
            },
            |done| message(Event::Moved(done)),
        )
    }
}

impl<'a> Page<'a> {
    pub(super) fn picture_place(self) -> Vec<Element<'a, Message>> {
        self.picture_place_of(&media_cache::place())
    }

    fn picture_place_of(self, place: &Place) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let state = &self.s.picture_place;
        let words = |words: String| -> Element<'a, Message> {
            text(words)
                .size(14)
                .color(theme.text)
                .wrapping(text::Wrapping::WordOrGlyph)
                .into()
        };
        let button = |label, event| -> Element<'a, Message> {
            let does = (!state.moving).then(|| message(event));
            action(theme, label, Kind::Plain, does).small().into()
        };
        let mut parts = vec![match place {
            Place::Usual => form::note(
                theme,
                tr("Kept in BACKCORD's data folder. It can go on another disk with more room."),
            ),
            Place::Moved(folder) => words(tf("Kept in {}", &[folder.display().to_string()])),
            Place::Gone(folder) => words(tf(
                "{} isn't there now, so pictures are kept in BACKCORD's data folder until its disk is back.",
                &[folder.display().to_string()],
            )),
        }];
        let mut buttons = vec![button(tr("Move to another disk"), Event::Pick)];
        if *place != Place::Usual {
            buttons.push(button(tr("Back to the data folder"), Event::Back));
        }
        parts.push(form::buttons(buttons));
        if state.moving {
            parts.push(form::note(theme, tr("Moving the pictures…")));
        } else if let Some(note) = &state.note {
            parts.push(words(note.clone()));
        }
        parts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_move_says_why_and_can_be_tried_again() {
        let mut state = State::default();
        let _ = state.update(Event::Picked(None));
        assert!(!state.moving, "nothing was picked");
        state.moving = true;
        let _ = state.update(Event::Moved(Err(NotMoved::Copy("disk full".into()))));
        assert!(!state.moving);
        assert!(state.note.is_some_and(|note| note.ends_with("disk full")));
    }

    #[test]
    fn the_cache_opened_is_the_data_folders_unless_moved() {
        assert_eq!(
            folder(Path::new("data")),
            Path::new("data").join("discord-media")
        );
    }
}
