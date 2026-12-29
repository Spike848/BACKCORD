//! Clips in the window, as Discord's: the settings `layout.json` keeps
//! under `clips`, saving a clip from the call's button or the Save Clip
//! keybind, and what became of it under the call's controls, with Share
//! Clip, which attaches it to a message in the open channel. Recording and
//! saving are the core's ([`backcord_core::clips`]); the Clips page of
//! Settings lists the clips saved (`settings/pages/clips.rs`).

use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use backcord_core::{
    application::Action,
    voice::{ClipNote, Command},
};
use iced::{
    Alignment, Element, Padding, Task,
    widget::{column, container, row, text},
};

use crate::{
    app::{App, Message},
    controls::{self, Kind},
    ctx::Ctx,
};

/// Clipping as Settings keep it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ClipsPrefs {
    /// Enable Clipping: off unless turned on, as keeping the stream's last
    /// seconds takes memory.
    pub enabled: bool,
    /// Auto & Manual: with clipping on, the call's lively moments are saved
    /// as well as what the keybind asks.
    pub auto: bool,
    /// Clip Length in seconds: one of [`backcord_core::clips::LENGTHS`].
    pub length: u32,
    /// Storage Location; none for [`backcord_core::clips::default_folder`].
    pub folder: Option<PathBuf>,
    /// Enable Reminders: what became of a clip shows under the call.
    pub reminders: bool,
    /// Screenshots of a stream watched go in the Pictures folder
    /// ([`backcord_core::clips::stills_folder`]) while clipping is on too, not
    /// among the clips. With clipping off they always do.
    pub pictures: bool,
    /// Clip Resolution, the most lines: one of
    /// [`backcord_core::clips::RESOLUTIONS`], 0 for the stream's own.
    pub resolution: u32,
    /// Clip Frame Rate, the most a second: one of
    /// [`backcord_core::clips::FRAME_RATES`], 0 for the stream's own.
    pub frame_rate: u32,
    /// Clip Quality, the share of the stream's bitrate in percent.
    pub quality: u32,
}

impl Default for ClipsPrefs {
    fn default() -> Self {
        Self {
            enabled: false,
            auto: false,
            length: backcord_core::clips::LENGTHS[0],
            folder: None,
            reminders: true,
            pictures: false,
            resolution: 0,
            frame_rate: 0,
            quality: 100,
        }
    }
}

impl ClipsPrefs {
    /// Streams started from now on keep a clip's length, or nothing, and
    /// clips are saved at the quality chosen.
    pub fn apply(&self) {
        backcord_core::clips::set_length(self.seconds());
        backcord_core::clips::set_quality(self.quality());
        backcord_core::clips::set_auto(if self.enabled && self.auto {
            self.folder()
        } else {
            None
        });
    }

    /// The quality clips are saved at, what isn't offered taken as the
    /// stream's own.
    pub fn quality(&self) -> backcord_core::clips::Quality {
        let offered = |value: u32, offers: &[u32]| {
            if offers.contains(&value) { value } else { 0 }
        };
        backcord_core::clips::Quality {
            height: offered(self.resolution, &backcord_core::clips::RESOLUTIONS),
            fps: offered(self.frame_rate, &backcord_core::clips::FRAME_RATES),
            percent: self.quality.clamp(QUALITY_LEAST, 100),
        }
    }

    /// The seconds kept, 0 with clipping off.
    pub fn seconds(&self) -> u32 {
        if self.enabled {
            if backcord_core::clips::LENGTHS.contains(&self.length) {
                self.length
            } else {
                backcord_core::clips::LENGTHS[0]
            }
        } else {
            0
        }
    }

    /// Where clips are saved.
    pub fn folder(&self) -> Option<PathBuf> {
        self.folder
            .clone()
            .or_else(backcord_core::clips::default_folder)
    }
}

/// The lowest Clip Quality offered, in percent.
pub const QUALITY_LEAST: u32 = 25;

#[derive(Clone, Debug)]
pub enum Event {
    /// Save Clip, from the call's button.
    Save,
    /// Save Screenshot, from the call's button.
    Screenshot,
    /// Share Clip: attaches the clip to a message in the open channel.
    Share(PathBuf),
    /// Shows the clip in its folder, selected.
    Reveal(PathBuf),
    /// The note about the clip with this number goes.
    Dismiss(u64),
}

/// The clip note dismissed last, by its number: one window shows it.
static DISMISSED: AtomicU64 = AtomicU64::new(0);

fn dismiss(number: u64) {
    DISMISSED.fetch_max(number, Ordering::Relaxed);
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Save => save(app),
        Event::Screenshot => screenshot(app),
        Event::Share(path) => {
            if let Some(note) = &app.client.state().voice.clip {
                dismiss(note.number());
            }
            app.client.dispatch(Action::Stage(vec![path]));
            Task::batch([app.sync(), crate::composer::refocus(app)])
        }
        Event::Reveal(path) => {
            crate::browser::show_file(&path);
            Task::none()
        }
        Event::Dismiss(number) => {
            dismiss(number);
            Task::none()
        }
    }
}

/// Save Clip: the last seconds of the stream watched last, or of this
/// account's own, into the clips' folder, named for now.
pub fn save(app: &mut App) -> Task<Message> {
    clip_as(app, backcord_core::clips::file_name)
}

/// Save Screenshot: the newest picture of the stream watched last, or of
/// this account's own, as a PNG in the clips' folder, named for now. With
/// clipping off, or as Settings choose, that of the stream watched goes in the
/// Pictures folder ([`still`]).
pub fn screenshot(app: &mut App) -> Task<Message> {
    let prefs = &app.layout.clips;
    if (!prefs.enabled || prefs.pictures)
        && let Some(user) = crate::call::stage::corner_watched(app).map(str::to_owned)
    {
        return still(app, user);
    }
    clip_as(app, backcord_core::clips::screenshot_name)
}

/// Where a screenshot of a stream watched goes: the Pictures folder, unless
/// clipping is on and Settings keep them among the clips.
fn stills_folder(prefs: &ClipsPrefs) -> Option<PathBuf> {
    if prefs.enabled && !prefs.pictures {
        prefs.folder()
    } else {
        backcord_core::clips::stills_folder()
    }
}

/// Saves the picture `user`'s stream shows, the frozen one while it's
/// frozen, whether or not clipping is on.
pub fn still(app: &mut App, user: String) -> Task<Message> {
    let Some(folder) = stills_folder(&app.layout.clips) else {
        return Task::none();
    };
    let name = backcord_core::clips::screenshot_name(chrono::Local::now());
    let path = backcord_core::clips::unused(folder.join(name));
    app.client
        .dispatch(Action::Voice(Command::Still(user, path)));
    app.sync()
}

/// Asks the call for a clip or a screenshot, into the clips' folder under
/// the name `name` gives now; the file's kind says which.
fn clip_as(app: &mut App, name: fn(chrono::DateTime<chrono::Local>) -> String) -> Task<Message> {
    let Some(folder) = app.layout.clips.folder() else {
        return Task::none();
    };
    let path = backcord_core::clips::unused(folder.join(name(chrono::Local::now())));
    app.client.dispatch(Action::Voice(Command::Clip(path)));
    app.sync()
}

/// The Save Clip keybind's keys, as Settings name them, if one is set.
pub fn keybind(ctx: Ctx<'_>) -> Option<String> {
    keys(ctx, backcord_core::keybinds::Action::SaveClip)
}

/// The Save Screenshot keybind's keys, if one is set.
pub fn screenshot_keybind(ctx: Ctx<'_>) -> Option<String> {
    keys(ctx, backcord_core::keybinds::Action::SaveScreenshot)
}

fn keys(ctx: Ctx<'_>, wanted: backcord_core::keybinds::Action) -> Option<String> {
    ctx.layout
        .keybinds
        .iter()
        .filter(|binding| binding.action == wanted)
        .filter(|binding| !binding.disabled)
        .find_map(|binding| binding.keys.as_ref())
        .map(|keys| keys.name())
}

/// A clip can be saved now: clipping is on, and a stream is shared or
/// watched.
pub fn can_clip(ctx: Ctx<'_>) -> bool {
    let voice = &ctx.state.voice;
    ctx.layout.clips.enabled && (voice.sharing.is_some() || !voice.watching.is_empty())
}

/// What became of the last clip, under the call's controls, until
/// dismissed: Saving clip, the clip saved with Share Clip, or why it
/// wasn't. Reminders off, a saved clip doesn't show.
pub fn note_view<'a>(ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let theme = ctx.look.theme;
    let note = ctx.state.voice.clip.as_ref()?;
    if note.number() <= DISMISSED.load(Ordering::Relaxed) {
        return None;
    }
    let tr = backcord_iced_kit::i18n::tr;
    let dismiss = controls::action(
        theme,
        tr("Dismiss"),
        Kind::Ghost,
        Some(Message::Clips(Event::Dismiss(note.number()))),
    )
    .small();
    let body: Element<'a, Message> = match note {
        ClipNote::Saving(..) => text(if note.is_screenshot() {
            tr("Saving screenshot")
        } else {
            tr("Saving clip")
        })
        .size(14)
        .color(theme.text)
        .into(),
        ClipNote::Saved(_, path) => {
            if !ctx.layout.clips.reminders {
                return None;
            }
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            column![
                text(if note.is_screenshot() {
                    tr("Screenshot saved")
                } else {
                    tr("Clip saved")
                })
                .size(14)
                .color(theme.text),
                text(name)
                    .size(12)
                    .color(theme.secondary)
                    .wrapping(text::Wrapping::WordOrGlyph),
                row![
                    controls::action(
                        theme,
                        if note.is_screenshot() {
                            tr("Share Screenshot")
                        } else {
                            tr("Share Clip")
                        },
                        Kind::Plain,
                        Some(Message::Clips(Event::Share(path.clone()))),
                    )
                    .small(),
                    controls::action(
                        theme,
                        tr("Show in folder"),
                        Kind::Ghost,
                        Some(Message::Clips(Event::Reveal(path.clone()))),
                    )
                    .small(),
                    dismiss,
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            ]
            .spacing(4)
            .into()
        }
        ClipNote::Failed(_, why, _) => column![
            text(if note.is_screenshot() {
                tr("Unable to save screenshot")
            } else {
                tr("Unable to save clip")
            })
            .size(14)
            .color(theme.danger_text),
            text(backcord_iced_kit::i18n::t(why))
                .size(12)
                .color(theme.secondary),
            dismiss,
        ]
        .spacing(4)
        .into(),
    };
    Some(
        container(body)
            .padding(Padding {
                left: crate::call::dock::LEAD,
                ..Padding::ZERO
            })
            .into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With clipping on, screenshots stay among the clips unless Settings say
    /// otherwise; with it off they go in the Pictures folder.
    #[test]
    fn a_screenshot_goes_among_the_clips_or_in_the_pictures() {
        let clips = PathBuf::from("clips");
        let mut prefs = ClipsPrefs {
            folder: Some(clips.clone()),
            ..ClipsPrefs::default()
        };
        let pictures = backcord_core::clips::stills_folder();
        assert_eq!(stills_folder(&prefs), pictures);
        prefs.enabled = true;
        assert_eq!(stills_folder(&prefs), Some(clips));
        prefs.pictures = true;
        assert_eq!(stills_folder(&prefs), pictures);
    }
}
