//! Clips, as Discord's Clips settings: the capture mode (Clips Off, Manual,
//! Auto & Manual), Clip Length, Clip Resolution, Clip Frame Rate, Clip
//! Quality and its note, Allow my voice to be recorded in Clips, where clips
//! are saved, the Clipping and Screenshot Keybinds, Enable Reminders, and
//! the Clips Gallery, each clip with Share Clip (attached to a message in
//! the open channel), Edit Clip (`clip_editor.rs`), Show in folder and
//! Delete.

use std::{path::PathBuf, sync::Arc};

use backcord_core::{
    application::Action,
    keybinds::{self, Binding},
    voice::Command,
};
use iced::{
    Element, Length, Task,
    widget::{Space, column, row, text},
};

use crate::settings::{Event, Page, Section, Settings};
use crate::{
    app::Message,
    controls::{Kind, action, choices, slider},
    ctx::{Cx, Request, Screen},
    form::{self, switch},
};

#[derive(Clone, Debug)]
pub enum ClipsEvent {
    /// The capture mode, by its place: Clips Off, Manual, Auto & Manual.
    Mode(usize),
    /// Allow my voice to be recorded in Clips.
    Voice(bool),
    /// Set up the screenshot keybind on the Keybinds page.
    EditScreenshotKeybind,
    /// Edit Clip: opens the clip in the editor.
    Edit(PathBuf),
    /// The clip to edit was read, or couldn't be.
    Opened(
        PathBuf,
        Result<Arc<backcord_core::clips::edit::Clip>, String>,
    ),
    /// Back from the editor to the list.
    CloseEditor,
    Editor(super::EditorEvent),
    /// Clip Length, by its place in [`backcord_core::clips::LENGTHS`].
    Length(usize),
    /// Clip Resolution, by its place in [`backcord_core::clips::RESOLUTIONS`].
    Resolution(usize),
    /// Clip Frame Rate, by its place in [`backcord_core::clips::FRAME_RATES`].
    FrameRate(usize),
    /// Clip Quality in percent, and whether the slider let go, to keep it.
    Quality(u32, bool),
    Reminders(bool),
    /// Screenshots of a stream watched go in the Pictures folder.
    Pictures(bool),
    /// Edit Location: a folder dialog, and the folder chosen.
    EditLocation,
    Located(Option<PathBuf>),
    /// Back to the clips' own folder.
    ResetLocation,
    OpenFolder,
    /// Shows this clip in its folder, selected.
    Show(PathBuf),
    /// Set up the clipping keybind on the Keybinds page.
    EditKeybind,
    Share(PathBuf),
    /// Asks before this clip is deleted; none stops asking.
    AskDelete(Option<PathBuf>),
    Delete(PathBuf),
    /// Set up the Mark a Moment keybind on the Keybinds page.
    EditMarkKeybind,
    /// The moment marked then, in Unix milliseconds, goes from the list; its
    /// clip stays.
    ForgetMoment(u64),
    Refresh,
    /// The clips in their folder, for the asking with this number, and why
    /// the clip it was to delete first couldn't be.
    Listed(u64, Vec<backcord_core::clips::Saved>, Option<String>),
}

fn clips_message(event: ClipsEvent) -> Message {
    Message::Settings(Event::Clips(event))
}

/// A keybind for `wanted`, with `keys` where there is none yet: Discord's
/// Alt + C for the Save Clip keybind as clipping turns on, and no keys for
/// Save Screenshot's, which the Keybinds page then shows to set.
fn ensure_keybind(cx: &mut Cx<'_>, wanted: keybinds::Action, keys: Option<keybinds::Shortcut>) {
    let bindings = &mut cx.layout.keybinds;
    if bindings.iter().any(|binding| binding.action == wanted) {
        return;
    }
    let id = bindings.iter().map(|binding| binding.id).max().unwrap_or(0) + 1;
    bindings.push(Binding {
        id,
        action: wanted,
        keys,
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
        // The gallery read again, where the change needs it.
        let mut listed = Task::none();
        match event {
            ClipsEvent::Mode(mode) => {
                prefs.enabled = mode > 0;
                prefs.auto = mode > 1;
                if prefs.enabled {
                    ensure_keybind(cx, keybinds::Action::SaveClip, keybinds::clip_default());
                }
            }
            ClipsEvent::Voice(allowed) => {
                cx.dispatch(Action::ClipsVoice(allowed));
                return Task::none();
            }
            ClipsEvent::EditScreenshotKeybind => {
                ensure_keybind(cx, keybinds::Action::SaveScreenshot, None);
                return self.show(Section::Keybinds, cx);
            }
            ClipsEvent::Edit(path) => {
                // Only a clip the gallery lists.
                self.clip_note = None;
                if self.clip_list.iter().any(|clip| clip.path == path) {
                    self.clip_asked = Some(path.clone());
                    return Self::edit_clip(path);
                }
                return Task::none();
            }
            ClipsEvent::Opened(path, result) => {
                // Another was asked for since, or none any more.
                if self.clip_asked.take_if(|asked| *asked == path).is_none() {
                    return Task::none();
                }
                match result {
                    Ok(clip) => self.clip_editor = Some(super::ClipEditor::open(path, clip)),
                    Err(why) => {
                        self.clip_note = Some(backcord_iced_kit::i18n::t(why));
                        return Task::none();
                    }
                }
                return match self.clip_editor.as_mut() {
                    Some(editor) => editor.refresh(),
                    None => Task::none(),
                };
            }
            ClipsEvent::CloseEditor => {
                self.clip_editor = None;
                self.clip_asked = None;
                return self.list_clips(cx, None);
            }
            ClipsEvent::Editor(event) => return self.editor_event(event),
            ClipsEvent::Length(index) => {
                if let Some(&length) = backcord_core::clips::LENGTHS.get(index) {
                    prefs.length = length;
                }
            }
            ClipsEvent::Resolution(index) => {
                if let Some(&lines) = backcord_core::clips::RESOLUTIONS.get(index) {
                    prefs.resolution = lines;
                }
            }
            ClipsEvent::FrameRate(index) => {
                if let Some(&fps) = backcord_core::clips::FRAME_RATES.get(index) {
                    prefs.frame_rate = fps;
                }
            }
            ClipsEvent::Quality(percent, keep) => {
                prefs.quality = percent.clamp(crate::clips::QUALITY_LEAST, 100);
                if !keep {
                    return Task::none();
                }
            }
            ClipsEvent::Reminders(on) => prefs.reminders = on,
            ClipsEvent::Pictures(on) => prefs.pictures = on,
            ClipsEvent::EditLocation => {
                return Task::perform(
                    async {
                        crate::file_dialog::new()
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
                self.clip_list.clear();
                listed = self.list_clips(cx, None);
            }
            ClipsEvent::ResetLocation => {
                crate::settings::backup::copies::before_reset(cx.client.root());
                prefs.folder = None;
                self.clip_list.clear();
                listed = self.list_clips(cx, None);
            }
            ClipsEvent::OpenFolder => {
                if let Some(folder) = prefs.folder() {
                    crate::browser::open_folder(&folder);
                }
                return Task::none();
            }
            ClipsEvent::Show(path) => {
                crate::browser::show_file(&path);
                return Task::none();
            }
            ClipsEvent::EditKeybind => {
                ensure_keybind(cx, keybinds::Action::SaveClip, keybinds::clip_default());
                return self.show(Section::Keybinds, cx);
            }
            ClipsEvent::Share(path) => {
                cx.dispatch(Action::Stage(vec![path]));
                cx.request(Request::Close(Screen::Settings));
                return Task::none();
            }
            ClipsEvent::AskDelete(path) => {
                self.clip_asking = path;
                return Task::none();
            }
            ClipsEvent::Delete(path) => {
                self.clip_asking = None;
                self.clip_note = None;
                // Only a clip the gallery lists, in the clips' folder.
                let gone = self.clip_list.iter().any(|clip| clip.path == path);
                return self.list_clips(cx, gone.then_some(path));
            }
            ClipsEvent::EditMarkKeybind => {
                ensure_keybind(cx, keybinds::Action::MarkMoment, None);
                return self.show(Section::Keybinds, cx);
            }
            ClipsEvent::ForgetMoment(at) => {
                cx.layout.stream_moments.retain(|moment| moment.at != at);
                cx.keep("stream_moments", &cx.layout.stream_moments);
                return Task::none();
            }
            ClipsEvent::Refresh => return self.list_clips(cx, None),
            ClipsEvent::Listed(asked, clips, undeleted) => {
                if undeleted.is_some() {
                    self.clip_note = undeleted;
                }
                // The last asked for alone: another folder's may come late.
                if asked == self.clips_asked {
                    self.clip_list = clips;
                    self.clips_listing = false;
                }
                return Task::none();
            }
        }
        let prefs = &cx.layout.clips;
        prefs.apply();
        cx.dispatch(Action::Voice(Command::ClipLength(prefs.seconds())));
        cx.keep("clips", &cx.layout.clips);
        listed
    }

    /// Reads the clips saved, newest first, once `gone`, if any, is deleted.
    /// Off the window's thread: their folder can be a slow disk's or one on
    /// the network.
    pub(in crate::settings) fn list_clips(
        &mut self,
        cx: &Cx<'_>,
        gone: Option<PathBuf>,
    ) -> Task<Message> {
        self.clips_asked += 1;
        let asked = self.clips_asked;
        let Some(folder) = cx.layout.clips.folder() else {
            self.clip_list.clear();
            self.clips_listing = false;
            return Task::none();
        };
        self.clips_listing = true;
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let undeleted =
                        gone.and_then(|path| std::fs::remove_file(path).err())
                            .map(|error| {
                                tracing::warn!(%error, "couldn't delete a clip");
                                backcord_iced_kit::i18n::t(format!(
                                    "Couldn't delete the clip: {error}"
                                ))
                            });
                    (backcord_core::clips::list(&folder), undeleted)
                })
                .await
                .unwrap_or_default()
            },
            move |(clips, undeleted)| clips_message(ClipsEvent::Listed(asked, clips, undeleted)),
        )
    }
}

/// A clip's size, as the gallery shows it.
fn size(bytes: u64) -> String {
    let megabytes = bytes as f64 / (1024.0 * 1024.0);
    format!("{megabytes:.1} MB")
}

impl<'a> Page<'a> {
    /// The moments of this account's streams marked, the last first, each
    /// with its clip where there's one.
    fn moments(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let layout = self.cx.layout;
        let mut list = column![
            form::beside(
                form::heading(theme, tr("Marked Moments")),
                action(
                    theme,
                    tr("Edit Keybind"),
                    Kind::Ghost,
                    Some(clips_message(ClipsEvent::EditMarkKeybind)),
                )
                .small(),
            ),
            form::note(
                theme,
                tr("While you're live, the flag in the call or the Mark a Moment keybind keeps the moment here. With clipping on, it saves a clip of your stream too."),
            ),
        ]
        .spacing(8)
        .width(Length::Fill);
        let now = backcord_core::clock::now_ms();
        for moment in layout.stream_moments.iter().rev() {
            let saved = moment
                .clip
                .as_ref()
                .filter(|path| self.s.clip_list.iter().any(|clip| clip.path == **path));
            let mut buttons = row![].spacing(8);
            if let Some(path) = saved {
                buttons = buttons.push(
                    action(
                        theme,
                        tr("Show clip in folder"),
                        Kind::Plain,
                        Some(clips_message(ClipsEvent::Show(path.clone()))),
                    )
                    .small(),
                );
            }
            buttons = buttons.push(
                action(
                    theme,
                    tr("Remove"),
                    Kind::Plain,
                    Some(clips_message(ClipsEvent::ForgetMoment(moment.at))),
                )
                .small(),
            );
            list = list.push(column![
                text(moment.when(now, layout.prefs.twelve_hour_clock))
                    .size(14)
                    .color(theme.text),
                text(moment.since_live()).size(12).color(theme.muted),
                Space::new().height(6),
                buttons.wrap().vertical_spacing(8),
            ]);
        }
        list.into()
    }

    pub(in crate::settings) fn clips_page(self) -> Element<'a, Message> {
        let settings = self.s;
        if let Some(editor) = &settings.clip_editor {
            return self.clip_editor_page(editor);
        }
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let prefs = &self.cx.layout.clips;
        let lengths: Vec<&str> = backcord_core::clips::LENGTHS
            .iter()
            .map(|&seconds| match seconds {
                30 => tr("30 Seconds"),
                60 => tr("1 Minute"),
                120 => tr("2 Minutes"),
                180 => tr("3 Minutes"),
                _ => tr("5 Minutes"),
            })
            .collect();
        let length = backcord_core::clips::LENGTHS
            .iter()
            .position(|&seconds| seconds == prefs.length)
            .unwrap_or(0);
        let resolutions: Vec<&str> = backcord_core::clips::RESOLUTIONS
            .iter()
            .map(|&lines| match lines {
                480 => "480p",
                720 => "720p",
                1080 => "1080p",
                1440 => "1440p",
                _ => tr("Source"),
            })
            .collect();
        let resolution = backcord_core::clips::RESOLUTIONS
            .iter()
            .position(|&lines| lines == prefs.resolution)
            .unwrap_or(0);
        let frame_rates: Vec<&str> = backcord_core::clips::FRAME_RATES
            .iter()
            .map(|&fps| match fps {
                15 => "15 FPS",
                30 => "30 FPS",
                60 => "60 FPS",
                _ => tr("Source"),
            })
            .collect();
        let frame_rate = backcord_core::clips::FRAME_RATES
            .iter()
            .position(|&fps| fps == prefs.frame_rate)
            .unwrap_or(0);
        let quality = prefs.quality.clamp(crate::clips::QUALITY_LEAST, 100);
        let folder = prefs
            .folder()
            .map(|folder| folder.display().to_string())
            .unwrap_or_default();
        // The keybinds that work: a disabled one's keys do nothing.
        let keys =
            crate::clips::keybind(self.cx).map(|keys| crate::settings::keybinds::shown_keys(&keys));
        let shot_keys = crate::clips::screenshot_keybind(self.cx)
            .map(|keys| crate::settings::keybinds::shown_keys(&keys));
        let mode = usize::from(prefs.enabled) + usize::from(prefs.enabled && prefs.auto);
        let modes = [tr("Clips Off"), tr("Manual"), tr("Auto & Manual")];
        let mode_help = match (mode, &keys) {
            (0, _) => tr("Enables you to capture clips while you're streaming or watching a stream by using the clipping keybind. BACKCORD keeps the stream's last seconds in memory while it's on.").to_owned(),
            (1, Some(keys)) => tr("Press {keybind} to save a Clip. Keybind can be customized anytime.")
                .replace("{keybind}", keys),
            (1, None) => tr("Set a keybind to save a Clip. Keybind can be customized anytime.").to_owned(),
            _ => tr("Saves your best moments using voice activity: when several people in the call speak at once. You can also use your keybind. Unlike Discord's, BACKCORD doesn't watch the game for events.").to_owned(),
        };
        let mut parts = vec![
            form::title(theme, tr("Clips")),
            form::group([
                form::heading(theme, tr("Clipping")),
                choices(theme, &modes, mode, |index| {
                    clips_message(ClipsEvent::Mode(index))
                }),
                form::note(theme, mode_help),
            ]),
            form::heading(theme, tr("Capture Settings")),
            form::group([
                form::heading(theme, tr("Clip Length")),
                choices(theme, &lengths, length, |index| {
                    clips_message(ClipsEvent::Length(index))
                }),
                form::note(theme, tr("By default, clips are 30 seconds long. Longer clips keep more of the stream in memory while clipping is on.")),
            ]),
            form::group([
                form::heading(theme, tr("Clip Resolution")),
                choices(theme, &resolutions, resolution, |index| {
                    clips_message(ClipsEvent::Resolution(index))
                }),
                form::note(
                    theme,
                    tr("This is the maximum resolution your Clips will be captured at."),
                ),
            ]),
            form::group([
                form::heading(theme, tr("Clip Frame Rate")),
                choices(theme, &frame_rates, frame_rate, |index| {
                    clips_message(ClipsEvent::FrameRate(index))
                }),
                form::note(
                    theme,
                    tr("This is the maximum FPS your Clips will be captured at."),
                ),
            ]),
            form::group([
                slider(tr("Clip Quality"), quality, 100, |value| {
                    clips_message(ClipsEvent::Quality(value, false))
                })
                .mark(false)
                .on_release(clips_message(ClipsEvent::Quality(quality, true)))
                .view(theme),
                form::note(
                    theme,
                    tr("Higher quality results in larger file sizes. 75% is recommended."),
                ),
            ]),
            form::note_in(
                tr("Higher Clip quality may result in larger Clip files. A Clip is never sharper or smoother than the stream it's taken from: at Source and 100%, it keeps the stream's own frames."),
                theme.accent,
            ),
            switch(
                tr("Allow my voice to be recorded in Clips"),
                self.cx.state.clips_voice_allowed,
                Some(clips_message(ClipsEvent::Voice(!self.cx.state.clips_voice_allowed))),
            )
            .description(tr("Allows your voice to be included when someone in the same voice channel uses Clips. BACKCORD adds yours, from your microphone, to the clips you save as a Speaker track, and never records anyone else's voice."))
            .view(self.cx.look),
            form::note(
                theme,
                tr("Clips hold the stream's picture and sound, and your own voice if allowed: never the other voices in the call."),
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
            form::group([
                form::heading(theme, tr("Screenshot Keybind")),
                form::note(theme, tr("Captures a screenshot of the current stream.")),
                form::beside(
                    text(shot_keys.unwrap_or_else(|| tr("No keybind set").to_owned()))
                        .size(14)
                        .color(theme.text),
                    action(
                        theme,
                        tr("Edit keybind"),
                        Kind::Plain,
                        Some(clips_message(ClipsEvent::EditScreenshotKeybind)),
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
            switch(
                tr("Screenshots in the Pictures Folder"),
                prefs.pictures,
                Some(clips_message(ClipsEvent::Pictures(!prefs.pictures))),
            )
            .description(tr(
                "Screenshots of a stream you watch go in BACKCORD Screenshots, in your Pictures folder, rather than among your clips. With clips off, they always do.",
            ))
            .view(self.cx.look),
        ];
        parts.push(self.moments());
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
        if let Some(why) = &self.s.clip_note {
            gallery = gallery.push(form::error(theme, why.clone()));
        }
        if self.s.clip_list.is_empty() {
            gallery = gallery.push(form::note(
                theme,
                if self.s.clips_listing {
                    tr("Loading…")
                } else {
                    tr("No clips yet.")
                },
            ));
        }
        for clip in &self.s.clip_list {
            let name = clip
                .path
                .file_stem()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let still = clip
                .path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("png"));
            // The buttons under the name: beside it, they left it no room in
            // Italian.
            // Cancel comes where Delete was, so a double click deletes nothing.
            let asking = self.s.clip_asking.as_ref() == Some(&clip.path);
            let mut buttons = row![].spacing(8);
            if asking {
                buttons = buttons
                    .push(
                        action(
                            theme,
                            tr("Cancel"),
                            Kind::Plain,
                            Some(clips_message(ClipsEvent::AskDelete(None))),
                        )
                        .small(),
                    )
                    .push(
                        action(
                            theme,
                            tr("Delete it for good"),
                            Kind::Danger,
                            Some(clips_message(ClipsEvent::Delete(clip.path.clone()))),
                        )
                        .small(),
                    );
            } else {
                buttons = buttons.push(
                    action(
                        theme,
                        tr("Delete"),
                        Kind::Danger,
                        Some(clips_message(ClipsEvent::AskDelete(Some(
                            clip.path.clone(),
                        )))),
                    )
                    .small(),
                );
            }
            gallery = gallery.push(column![
                text(name)
                    .size(14)
                    .color(theme.text)
                    .wrapping(text::Wrapping::WordOrGlyph),
                text(size(clip.bytes)).size(12).color(theme.muted),
                Space::new().height(6),
                row![
                    action(
                        theme,
                        if still {
                            tr("Share Screenshot")
                        } else {
                            tr("Share Clip")
                        },
                        Kind::Plain,
                        Some(clips_message(ClipsEvent::Share(clip.path.clone()))),
                    )
                    .small(),
                    action(
                        theme,
                        tr("Edit Clip"),
                        Kind::Plain,
                        (!still).then(|| clips_message(ClipsEvent::Edit(clip.path.clone()))),
                    )
                    .small(),
                    action(
                        theme,
                        tr("Show in folder"),
                        Kind::Plain,
                        Some(clips_message(ClipsEvent::Show(clip.path.clone()))),
                    )
                    .small(),
                    buttons,
                ]
                .spacing(8)
                .wrap()
                .vertical_spacing(8),
            ]);
        }
        parts.push(gallery.into());
        form::page(parts)
    }
}
