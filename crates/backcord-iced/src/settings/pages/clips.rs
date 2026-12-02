//! Clips, as Discord's Clips settings: Enable Clipping, Clip Length, the
//! quality note, where clips are saved, the Clipping Keybind, Enable
//! Reminders, and the Clips Gallery, each clip with Share Clip (attached to
//! a message in the open channel), Show in folder and Delete.

use std::path::PathBuf;

use backcord_core::{
    application::Action,
    keybinds::{self, Binding},
    voice::Command,
};
use iced::{
    Alignment, Element, Length, Task,
    widget::{column, row, text},
};

use crate::settings::{Event, Page, Section, Settings};
use crate::{
    app::Message,
    controls::{Kind, action, choices},
    ctx::{Cx, Request, Screen},
    form::{self, switch},
};

#[derive(Clone, Debug)]
pub enum ClipsEvent {
    Enabled(bool),
    /// Clip Length, by its place in [`backcord_core::clips::LENGTHS`].
    Length(usize),
    Reminders(bool),
    /// Edit Location: a folder dialog, and the folder chosen.
    EditLocation,
    Located(Option<PathBuf>),
    /// Back to the clips' own folder.
    ResetLocation,
    OpenFolder,
    /// Set up the clipping keybind on the Keybinds page.
    EditKeybind,
    Share(PathBuf),
    Delete(PathBuf),
    Refresh,
}

fn clips_message(event: ClipsEvent) -> Message {
    Message::Settings(Event::Clips(event))
}

/// The Save Clip keybind, adding Discord's Alt + C as clipping turns on
/// with none set.
fn ensure_keybind(cx: &mut Cx<'_>) {
    let bindings = &mut cx.layout.keybinds;
    if bindings
        .iter()
        .any(|binding| binding.action == keybinds::Action::SaveClip)
    {
        return;
    }
    let id = bindings.iter().map(|binding| binding.id).max().unwrap_or(0) + 1;
    bindings.push(Binding {
        id,
        action: keybinds::Action::SaveClip,
        keys: keybinds::clip_default(),
        disabled: false,
    });
    cx.keep("keybinds", &cx.layout.keybinds);
    cx.request(Request::Changed(crate::ctx::Pref::Keybinds));
}

impl Settings {
    pub(in crate::settings) fn clips_event(
        &mut self,
        event: ClipsEvent,
        cx: &mut Cx<'_>,
    ) -> Task<Message> {
        let prefs = &mut cx.layout.clips;
        match event {
            ClipsEvent::Enabled(on) => {
                prefs.enabled = on;
                if on {
                    ensure_keybind(cx);
                }
            }
            ClipsEvent::Length(index) => {
                if let Some(&length) = backcord_core::clips::LENGTHS.get(index) {
                    prefs.length = length;
                }
            }
            ClipsEvent::Reminders(on) => prefs.reminders = on,
            ClipsEvent::EditLocation => {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .set_title(backcord_iced_kit::i18n::tr("Storage Location"))
                            .pick_folder()
                            .await
                            .map(|folder| folder.path().to_owned())
                    },
                    |folder| clips_message(ClipsEvent::Located(folder)),
                );
            }
            ClipsEvent::Located(None) => return Task::none(),
            ClipsEvent::Located(Some(folder)) => {
                prefs.folder = Some(folder);
                self.clip_list = list(cx);
            }
            ClipsEvent::ResetLocation => {
                prefs.folder = None;
                self.clip_list = list(cx);
            }
            ClipsEvent::OpenFolder => {
                if let Some(folder) = prefs.folder() {
                    std::fs::create_dir_all(&folder).ok();
                    crate::browser::open_folder(&folder);
                }
                return Task::none();
            }
            ClipsEvent::EditKeybind => {
                ensure_keybind(cx);
                return self.show(Section::Keybinds, cx);
            }
            ClipsEvent::Share(path) => {
                cx.dispatch(Action::Stage(vec![path]));
                cx.request(Request::Close(Screen::Settings));
                return Task::none();
            }
            ClipsEvent::Delete(path) => {
                // Only a clip the gallery lists, in the clips' folder.
                if self.clip_list.iter().any(|clip| clip.path == path)
                    && let Err(error) = std::fs::remove_file(&path)
                {
                    tracing::warn!(%error, "couldn't delete a clip");
                }
                self.clip_list = list(cx);
                return Task::none();
            }
            ClipsEvent::Refresh => {
                self.clip_list = list(cx);
                return Task::none();
            }
        }
        let prefs = &cx.layout.clips;
        prefs.apply();
        cx.dispatch(Action::Voice(Command::ClipLength(prefs.seconds())));
        cx.keep("clips", &cx.layout.clips);
        Task::none()
    }
}

/// The clips saved, newest first.
pub(in crate::settings) fn list(cx: &Cx<'_>) -> Vec<backcord_core::clips::Saved> {
    cx.layout
        .clips
        .folder()
        .map(|folder| backcord_core::clips::list(&folder))
        .unwrap_or_default()
}

/// A clip's size, as the gallery shows it.
fn size(bytes: u64) -> String {
    let megabytes = bytes as f64 / (1024.0 * 1024.0);
    format!("{megabytes:.1} MB")
}

impl<'a> Page<'a> {
    pub(in crate::settings) fn clips_page(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let prefs = &self.cx.layout.clips;
        let lengths: Vec<&str> = backcord_core::clips::LENGTHS
            .iter()
            .map(|&seconds| match seconds {
                30 => tr("30 Seconds"),
                60 => tr("1 Minute"),
                _ => tr("2 Minutes"),
            })
            .collect();
        let length = backcord_core::clips::LENGTHS
            .iter()
            .position(|&seconds| seconds == prefs.length)
            .unwrap_or(0);
        let folder = prefs
            .folder()
            .map(|folder| folder.display().to_string())
            .unwrap_or_default();
        let keys = self
            .cx
            .layout
            .keybinds
            .iter()
            .find(|binding| binding.action == keybinds::Action::SaveClip)
            .and_then(|binding| binding.keys.as_ref())
            .map(|keys| keys.name());
        let mut parts = vec![
            form::title(theme, tr("Clips")),
            switch(
                tr("Enable Clipping"),
                prefs.enabled,
                Some(clips_message(ClipsEvent::Enabled(!prefs.enabled))),
            )
            .description(tr("Enables you to capture clips while you're streaming or watching a stream by using the clipping keybind. BACKCORD keeps the stream's last seconds in memory while it's on."))
            .view(self.cx.look),
            form::group([
                form::heading(theme, tr("Clip Length")),
                choices(theme, &lengths, length, |index| {
                    clips_message(ClipsEvent::Length(index))
                }),
                form::note(theme, tr("By default, clips are 30 seconds long.")),
            ]),
            form::note_in(
                tr("Please note that clips are currently captured at the same quality as your stream when streaming."),
                theme.accent,
            ),
            form::note(
                theme,
                tr("Clips hold the stream's picture and its sound only, never the voices in the call."),
            ),
            form::group([
                form::heading(theme, tr("Storage Location")),
                form::note(theme, folder),
                form::buttons([
                    action(
                        theme,
                        tr("Edit Location"),
                        Kind::Plain,
                        Some(clips_message(ClipsEvent::EditLocation)),
                    )
                    .into(),
                    action(
                        theme,
                        tr("Open folder"),
                        Kind::Plain,
                        Some(clips_message(ClipsEvent::OpenFolder)),
                    )
                    .into(),
                    action(
                        theme,
                        tr("Reset to default"),
                        Kind::Ghost,
                        prefs
                            .folder
                            .is_some()
                            .then(|| clips_message(ClipsEvent::ResetLocation)),
                    )
                    .into(),
                ]),
            ]),
            form::group([
                form::heading(theme, tr("Clipping Keybind")),
                form::note(theme, tr("Press this keybind anytime to capture a Clip.")),
                form::beside(
                    text(keys.unwrap_or_else(|| tr("No keybind set").to_owned()))
                        .size(14)
                        .color(theme.text),
                    action(
                        theme,
                        tr("Edit keybind"),
                        Kind::Plain,
                        Some(clips_message(ClipsEvent::EditKeybind)),
                    ),
                ),
            ]),
            switch(
                tr("Enable Reminders"),
                prefs.reminders,
                Some(clips_message(ClipsEvent::Reminders(!prefs.reminders))),
            )
            .description(tr("After a clip is captured, show a reminder for new clips"))
            .view(self.cx.look),
        ];
        let mut gallery = column![form::beside(
            form::heading(theme, tr("Clips Gallery")),
            action(
                theme,
                tr("Refresh"),
                Kind::Ghost,
                Some(clips_message(ClipsEvent::Refresh)),
            )
            .small(),
        )]
        .spacing(8)
        .width(Length::Fill);
        if self.s.clip_list.is_empty() {
            gallery = gallery.push(form::note(theme, tr("No clips yet.")));
        }
        for clip in &self.s.clip_list {
            let name = clip
                .path
                .file_stem()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            gallery = gallery.push(
                row![
                    column![
                        text(name).size(14).color(theme.text),
                        text(size(clip.bytes)).size(12).color(theme.muted),
                    ]
                    .width(Length::Fill),
                    action(
                        theme,
                        tr("Share Clip"),
                        Kind::Plain,
                        Some(clips_message(ClipsEvent::Share(clip.path.clone()))),
                    )
                    .small(),
                    action(
                        theme,
                        tr("Show in folder"),
                        Kind::Plain,
                        Some(clips_message(ClipsEvent::OpenFolder)),
                    )
                    .small(),
                    action(
                        theme,
                        tr("Delete"),
                        Kind::Danger,
                        Some(clips_message(ClipsEvent::Delete(clip.path.clone()))),
                    )
                    .small(),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }
        parts.push(gallery.into());
        form::page(parts)
    }
}
