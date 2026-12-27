//! Voice messages from the composer: its microphone button records one
//! (`backcord_core::recorder`) on the microphone chosen for calls, showing
//! in the field's place how long it has gone and how loud it is, with Stop
//! and Cancel. Stopped, the recording waits there to play once first, to
//! send, or to throw away. It's written to `voice-message.ogg` in a folder
//! of its own in the system's temporary folder, which sending uploads.
//! Alt+R, Discord's Record Voice Message keybind (`shortcuts.rs`), starts a
//! recording where the button would, and stops one going.
//! One belongs to the account it was recorded for ([`Left`]): another sees
//! and sends none of it.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering::Relaxed},
        mpsc,
    },
    time::Duration,
};

use backcord_core::{
    application::Action,
    chat::VoiceClip,
    recorder::{Keep, Recording},
};
use iced::{
    Alignment, Element, Length, Subscription, Task,
    widget::{Space, container, row, text},
};

use crate::{
    app::{App, Message},
    composer::{Event as ComposerEvent, composer_button},
    pictures::Icon,
    style::rounded,
};

/// A recording that's too short to send, as a click on the button and
/// another at once makes.
const SHORTEST_MS: u64 = 500;
/// The name Discord's apps give a voice message's recording, which it's
/// sent as.
const FILE: &str = "voice-message.ogg";
/// How long stopping a recording waits for its file before the bar says it's
/// being saved: a disk writes one at once, unless it's busy or asleep.
const SAVED_AT_ONCE: Duration = Duration::from_millis(50);
/// Numbers the recordings saved, each one's file for its own bar.
static SAVES: AtomicU64 = AtomicU64::new(0);
/// How often the recording's time and level move.
const TICK: Duration = Duration::from_millis(100);
/// Bars of the recording's level as it goes, newest last.
const LEVELS: usize = 40;

/// The composer's voice message.
pub enum VoiceNote {
    Recording {
        room: String,
        recording: Recording,
        /// The level of each tick lately, from 0 to 1.
        levels: Vec<f32>,
    },
    /// Stopped, its file still being written, by its number in [`SAVES`].
    Saving { room: String, save: u64 },
    Recorded {
        room: String,
        path: PathBuf,
        clip: VoiceClip,
    },
    /// The microphone wouldn't open, or the recording couldn't be kept; or,
    /// `from_file`, the sound file chosen couldn't be made one.
    Failed { room: String, from_file: bool },
}

impl VoiceNote {
    fn room(&self) -> &str {
        match self {
            Self::Recording { room, .. }
            | Self::Saving { room, .. }
            | Self::Recorded { room, .. }
            | Self::Failed { room, .. } => room,
        }
    }

    /// Whether it's recorded, though its file may still be being written:
    /// the microphone is closed.
    pub fn made(&self) -> bool {
        matches!(self, Self::Saving { .. } | Self::Recorded { .. })
    }
}

/// The voice messages of accounts left in this run, each back as its account
/// is.
#[derive(Default)]
pub struct Left {
    /// The Discord account the composer's own is of.
    of: Option<String>,
    /// The others', by their account.
    notes: HashMap<Option<String>, VoiceNote>,
    /// How many times each account was forgotten: a sound file it chose
    /// before isn't taken in after.
    forgotten: HashMap<String, u32>,
}

/// Who chose a sound file to make a voice message of.
#[derive(Clone, Debug)]
pub struct Chosen {
    by: Option<String>,
    /// [`Left::times_forgotten`] then.
    forgotten: u32,
}

impl Left {
    /// The account the composer's is of, choosing a file now.
    pub fn choosing(&self) -> Chosen {
        Chosen {
            by: self.of.clone(),
            forgotten: self.times_forgotten(self.of.as_deref()),
        }
    }

    fn times_forgotten(&self, account: Option<&str>) -> u32 {
        account
            .and_then(|id| self.forgotten.get(id))
            .copied()
            .unwrap_or_default()
    }
}

#[derive(Clone, Debug)]
pub enum Event {
    /// The microphone button: start recording.
    Start,
    Stop,
    /// Throw the recording away, going or stopped.
    Cancel,
    /// Play the stopped recording, or pause it.
    Play,
    Send,
    Tick,
    /// Alt+R: start recording, or stop the recording going.
    Shortcut,
    /// The composer's + menu: a sound file chosen, made a voice message to
    /// play first and send as a recording is.
    FromFile,
    /// The file made one, for the account that chose it, in its room: nothing
    /// when none was chosen or it was too short, else the recording or why
    /// not.
    FromFileDone(Chosen, String, Option<Result<(PathBuf, VoiceClip), String>>),
    /// The recording of this number written to its file, or why not.
    Saved(u64, Kept),
}

/// A recording's file and what its message says of it: none when it was too
/// short to send, or why it couldn't be written.
type Kept = Result<Option<(PathBuf, VoiceClip)>, String>;

fn message(event: Event) -> Message {
    Message::Write(ComposerEvent::Voice(event))
}

/// The open room, when this account may send voice messages there.
fn voice_room(state: &backcord_core::application::AppState) -> Option<&str> {
    state
        .selected_room()
        .filter(|room| room.voice_messages && !room.read_only)
        .map(|room| room.id.as_str())
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Shortcut => {
            if !crate::signin::workspace(app) || app.win.settings.is_open() {
                return Task::none();
            }
            forget_lost(app);
            match &app.composer.voice {
                None => update(app, Event::Start),
                Some(VoiceNote::Recording { room, .. })
                    if app.client.state().selected.as_deref() == Some(room.as_str()) =>
                {
                    update(app, Event::Stop)
                }
                Some(_) => Task::none(),
            }
        }
        Event::FromFile => {
            let Some(room) = voice_room(app.client.state()).map(str::to_owned) else {
                return Task::none();
            };
            forget_lost(app);
            if app.composer.voice.is_some() {
                return Task::none();
            }
            let chosen = app.composer.voice_left.choosing();
            Task::perform(
                async move {
                    let file = crate::file_dialog::new()
                        .set_title(backcord_iced_kit::i18n::tr("Choose a sound"))
                        .add_filter(
                            backcord_iced_kit::i18n::tr("Sound"),
                            &[
                                "mp3", "ogg", "opus", "wav", "flac", "m4a", "aac", "wma", "webm",
                            ],
                        )
                        .pick_file()
                        .await?;
                    let path = file.path().to_owned();
                    let made = tokio::task::spawn_blocking(move || from_file(&path))
                        .await
                        .map_err(|error| error.to_string())
                        .and_then(|made| made);
                    made.transpose()
                },
                move |made| message(Event::FromFileDone(chosen, room, made)),
            )
        }
        Event::FromFileDone(chosen, room, made) => {
            let composer = &mut app.composer;
            let owner = chosen.by;
            // The account was forgotten meanwhile, with all it had.
            if composer.voice_left.times_forgotten(owner.as_deref()) != chosen.forgotten {
                if let Some(Ok((path, _))) = made {
                    throw_away(&path);
                }
                return Task::none();
            }
            // Another account's by now, it waits for the one that chose it.
            let here = owner == composer.voice_left.of;
            let free = if here {
                composer.voice.is_none()
            } else {
                !composer.voice_left.notes.contains_key(&owner)
            };
            let note = match made {
                Some(Ok((path, clip))) if free => VoiceNote::Recorded { room, path, clip },
                Some(Ok((path, _))) => {
                    throw_away(&path);
                    return Task::none();
                }
                Some(Err(error)) => {
                    tracing::warn!(error, "could not make a voice message of a file");
                    if !free {
                        return Task::none();
                    }
                    VoiceNote::Failed {
                        room,
                        from_file: true,
                    }
                }
                None => return Task::none(),
            };
            if here {
                composer.voice = Some(note);
            } else {
                composer.voice_left.notes.insert(owner, note);
            }
            Task::none()
        }
        Event::Start => {
            let Some(room) = voice_room(app.client.state()).map(str::to_owned) else {
                return Task::none();
            };
            if let Some(why) = crate::hardening::mic_refused(app) {
                app.client.app.state.notice = Some(why);
                return Task::none();
            }
            forget_lost(app);
            let microphone = app.client.state().voice.microphone.clone();
            app.composer.voice = Some(VoiceNote::Recording {
                room,
                recording: Recording::start(microphone.as_deref(), Keep::VoiceMessage),
                levels: Vec::new(),
            });
            Task::none()
        }
        Event::Tick => {
            let mut stop = false;
            if let Some(VoiceNote::Recording {
                room,
                recording,
                levels,
            }) = &mut app.composer.voice
            {
                if recording.failed() {
                    app.composer.voice = Some(VoiceNote::Failed {
                        room: room.clone(),
                        from_file: false,
                    });
                    return Task::none();
                }
                levels.push(recording.level());
                if levels.len() > LEVELS {
                    levels.remove(0);
                }
                stop = recording.full();
            }
            if stop {
                return update(app, Event::Stop);
            }
            Task::none()
        }
        Event::Stop => {
            let Some(VoiceNote::Recording {
                room, recording, ..
            }) = app.composer.voice.take()
            else {
                return Task::none();
            };
            let recorded = match recording.stop() {
                Ok(recorded) => recorded,
                Err(error) => {
                    app.composer.voice = kept(room, Err(format!("{error:#}")));
                    return Task::none();
                }
            };
            // Written on a thread: a busy or sleeping disk held up the
            // window.
            let (done, saved) = mpsc::sync_channel(1);
            let started = std::thread::Builder::new()
                .name("backcord-voice-message-file".into())
                .spawn(move || {
                    done.send(keep(recorded).map_err(|error| format!("{error:#}")))
                        .ok();
                });
            if let Err(error) = started {
                app.composer.voice = kept(room, Err(error.to_string()));
                return Task::none();
            }
            match saved.recv_timeout(SAVED_AT_ONCE) {
                Ok(made) => {
                    app.composer.voice = kept(room, made);
                    Task::none()
                }
                Err(_) => {
                    let save = SAVES.fetch_add(1, Relaxed);
                    app.composer.voice = Some(VoiceNote::Saving { room, save });
                    Task::perform(
                        async move {
                            tokio::task::spawn_blocking(move || saved.recv())
                                .await
                                .map_err(|error| error.to_string())
                                .and_then(|made| made.map_err(|error| error.to_string()))
                                .and_then(|made| made)
                        },
                        move |made| message(Event::Saved(save, made)),
                    )
                }
            }
        }
        Event::Saved(save, made) => {
            match app.composer.voice.take() {
                Some(VoiceNote::Saving {
                    room,
                    save: waiting,
                }) if waiting == save => {
                    app.composer.voice = kept(room, made);
                }
                other => {
                    app.composer.voice = other;
                    let notes = &mut app.composer.voice_left.notes;
                    let owner = notes
                        .iter()
                        .find(|(_, note)| {
                            matches!(note, VoiceNote::Saving { save: waiting, .. } if *waiting == save)
                        })
                        .map(|(owner, _)| owner.clone());
                    // Its account was left as it was written.
                    if let Some(owner) = owner {
                        if let Some(VoiceNote::Saving { room, .. }) = notes.remove(&owner)
                            && let Some(note) = kept(room, made)
                        {
                            notes.insert(owner, note);
                        }
                    } else if let Ok(Some((path, _))) = made {
                        // Cancelled as it was written.
                        throw_away(&path);
                    }
                }
            }
            Task::none()
        }
        Event::Cancel => {
            // A recording going stops with its drop, and keeps nothing; one
            // being saved is deleted once it is.
            // The composer's field, back in the bar's place, takes the keys.
            if let Some(VoiceNote::Recorded { path, .. }) = app.composer.voice.take() {
                app.client.dispatch(Action::StopRecording);
                throw_away(&path);
                return Task::batch([app.sync(), crate::composer::refocus(app)]);
            }
            crate::composer::refocus(app)
        }
        Event::Play => {
            if let Some(VoiceNote::Recorded { room, path, .. }) = &app.composer.voice {
                app.client.dispatch(Action::PlayRecording {
                    room: room.clone(),
                    path: path.clone(),
                });
                return app.sync();
            }
            Task::none()
        }
        Event::Send => {
            // Refused, the recording stays: the core would send nothing of
            // it, and it would be lost.
            if let Some(VoiceNote::Recorded { room, .. }) = &app.composer.voice
                && let Some(why) = app.client.state().voice_message_refusal(room)
            {
                app.client.app.state.notice = Some(why.to_owned());
                return Task::none();
            }
            if let Some(VoiceNote::Recorded { room, path, clip }) = app.composer.voice.take() {
                app.client
                    .dispatch(Action::SendVoiceMessage { room, path, clip });
                return Task::batch([app.sync(), crate::composer::refocus(app)]);
            }
            Task::none()
        }
    }
}

/// Another room opened: a recording going in the one left stops, and waits
/// there to go. Its bar shows only there, so the microphone stayed open with
/// nothing on screen to say so.
pub fn moved_room(app: &mut App) -> Task<Message> {
    let left = matches!(&app.composer.voice, Some(VoiceNote::Recording { room, .. })
        if app.client.state().selected.as_deref() != Some(room.as_str()));
    if left {
        update(app, Event::Stop)
    } else {
        Task::none()
    }
}

/// Another account is in use, or none: the voice message of the one left
/// stops recording and waits aside for it, and the one this account left
/// comes back.
pub fn follow_account(app: &mut App) -> Task<Message> {
    if app.composer.voice_left.of == app.client.state().discord_user {
        return Task::none();
    }
    let stopped = out_of_sight(app);
    if app.composer.voice.is_some() {
        app.client.dispatch(Action::StopRecording);
    }
    let now = app.client.state().discord_user.clone();
    let composer = &mut app.composer;
    let back = composer.voice_left.notes.remove(&now);
    let left = std::mem::replace(&mut composer.voice_left.of, now);
    if let Some(note) = std::mem::replace(&mut composer.voice, back) {
        composer.voice_left.notes.insert(left, note);
    }
    stopped
}

/// What's kept of the account `id` on this computer goes, as it signs out or
/// is forgotten: so does its voice message. One still being written, or made
/// of a sound file, goes once it is.
pub fn forget_of(app: &mut App, id: &str) {
    let composer = &mut app.composer;
    let left = &mut composer.voice_left;
    *left.forgotten.entry(id.to_owned()).or_default() += 1;
    let note = if left.of.as_deref() == Some(id) {
        composer.voice.take()
    } else {
        left.notes.remove(&Some(id.to_owned()))
    };
    if let Some(VoiceNote::Recorded { path, .. }) = note {
        throw_away(&path);
    }
}

/// The window closed to the tray, or the lock covers it: a recording going
/// stops, and waits to go, as nothing says the microphone is open.
pub fn out_of_sight(app: &mut App) -> Task<Message> {
    // Stop would take away one made already.
    if matches!(app.composer.voice, Some(VoiceNote::Recording { .. })) {
        update(app, Event::Stop)
    } else {
        Task::none()
    }
}

/// Whether a voice message is being recorded or waits in a room still
/// listed. One whose room is gone, as a direct message closed, can't be
/// reached: it used to keep every other room from recording one. What only
/// says one failed holds up its own room alone, where it's dismissed.
fn taken(voice: Option<&VoiceNote>, state: &backcord_core::application::AppState) -> bool {
    voice.is_some_and(|note| match note {
        VoiceNote::Failed { room, .. } => state.selected.as_ref() == Some(room),
        _ => state.rooms.iter().any(|room| room.id == note.room()),
    })
}

/// Throws away a voice message whose room is gone, as another is made.
fn forget_lost(app: &mut App) {
    if taken(app.composer.voice.as_ref(), app.client.state()) {
        return;
    }
    if let Some(VoiceNote::Recorded { path, .. }) = app.composer.voice.take() {
        throw_away(&path);
    }
}

/// What the composer shows of a recording stopped in `room`, once its file
/// is written.
fn kept(room: String, made: Kept) -> Option<VoiceNote> {
    match made {
        Ok(made) => made.map(|(path, clip)| VoiceNote::Recorded { room, path, clip }),
        Err(error) => {
            tracing::warn!(error, "could not keep a voice message");
            Some(VoiceNote::Failed {
                room,
                from_file: false,
            })
        }
    }
}

/// Writes a recording long enough to send to its file, with what its
/// message says of it.
fn keep(
    recorded: backcord_core::recorder::Recorded,
) -> anyhow::Result<Option<(PathBuf, VoiceClip)>> {
    if recorded.duration_ms < SHORTEST_MS {
        return Ok(None);
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let folder = std::env::temp_dir()
        .join("backcord-voice-messages")
        .join(stamp.to_string());
    std::fs::create_dir_all(&folder)?;
    let path = folder.join(FILE);
    std::fs::write(&path, &recorded.ogg)?;
    Ok(Some((
        path,
        VoiceClip {
            duration_ms: recorded.duration_ms,
            waveform: recorded.waveform,
        },
    )))
}

/// A sound file made a voice message and written as a recording is; none
/// when it's too short to send.
fn from_file(path: &std::path::Path) -> Result<Option<(PathBuf, VoiceClip)>, String> {
    // Read as it's decoded: one of hours is refused past the longest a voice
    // message may be, with none of it held.
    std::fs::File::open(path)
        .map_err(anyhow::Error::from)
        .and_then(|file| backcord_core::recorder::from_file(std::io::BufReader::new(file)))
        .and_then(keep)
        .map_err(|error| format!("{error:#}"))
}

/// Whether the composer's + menu offers a voice message from a file: where
/// this account may send one and none is waiting.
pub fn offers_file(app: &App) -> bool {
    !taken(app.composer.voice.as_ref(), app.client.state())
        && voice_room(app.client.state()).is_some()
}

/// Deletes a recording thrown away, and its folder.
fn throw_away(path: &std::path::Path) {
    let removed = std::fs::remove_file(path).and_then(|()| match path.parent() {
        Some(folder) => std::fs::remove_dir(folder),
        None => Ok(()),
    });
    if let Err(error) = removed {
        tracing::warn!(%error, "could not delete a voice message thrown away");
    }
}

/// The ticks while recording.
pub fn subscription(app: &App) -> Option<Subscription<Message>> {
    matches!(app.composer.voice, Some(VoiceNote::Recording { .. }))
        .then(|| iced::time::every(TICK).map(|_| message(Event::Tick)))
}

/// The microphone button, where this account may send voice messages and
/// nothing is recorded yet; greyed, saying so in Discord's words, in a
/// channel it may write in that turns them off.
pub fn button<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    if taken(ctx.composer.voice.as_ref(), ctx.state) {
        return None;
    }
    if voice_room(ctx.state).is_none() {
        let room = ctx
            .state
            .selected_room()
            .filter(|room| !room.read_only && ctx.state.writable(room))?;
        if !ctx.app.disabled_in(&room.id).voice_messages {
            return None;
        }
        return Some(composer_button(
            ctx,
            Icon::Mic,
            backcord_iced_kit::i18n::tr(backcord_core::application::Disabled::VOICE_MESSAGES),
            22,
            ctx.look.theme.secondary,
            None,
        ));
    }
    Some(composer_button(
        ctx,
        Icon::Mic,
        backcord_iced_kit::i18n::tr("Record a voice message"),
        22,
        ctx.look.theme.secondary,
        Some(message(Event::Start)),
    ))
}

/// The voice message's bar, in the field's place, in its own room.
pub fn bar<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let note = ctx.composer.voice.as_ref()?;
    if ctx.state.selected.as_deref() != Some(note.room()) {
        return None;
    }
    let theme = ctx.look.theme;
    let tr = backcord_iced_kit::i18n::tr;
    let small =
        |icon, label, ink, event| composer_button(ctx, icon, label, 20, ink, Some(message(event)));
    let line: Element<'a, Message> = match note {
        VoiceNote::Recording {
            recording, levels, ..
        } => {
            let dot = container(Space::new())
                .width(10)
                .height(10)
                .style(move |_| rounded(theme.danger, 5.0));
            let mut bars = row![].spacing(2).align_y(Alignment::Center);
            for level in levels {
                let tall = (level.sqrt() * 24.0).max(2.0);
                bars = bars.push(
                    container(Space::new())
                        .width(3)
                        .height(tall)
                        .style(move |_| rounded(theme.text, 1.5)),
                );
            }
            row![
                crate::widgets::near::exact(small(
                    Icon::X,
                    tr("Cancel"),
                    theme.secondary,
                    Event::Cancel
                )),
                dot,
                text(crate::playback::voice_time(recording.elapsed_ms()))
                    .size(14)
                    .color(theme.text),
                container(bars)
                    .width(Length::Fill)
                    .height(32)
                    .align_y(Alignment::Center),
                small(
                    Icon::CircleStop,
                    tr("Stop recording"),
                    theme.danger,
                    Event::Stop
                ),
            ]
            .spacing(10)
            .align_y(Alignment::Center)
            .into()
        }
        VoiceNote::Saving { .. } => row![
            crate::widgets::near::exact(small(
                Icon::X,
                tr("Cancel"),
                theme.secondary,
                Event::Cancel
            )),
            text(tr("Saving…"))
                .size(14)
                .color(theme.muted)
                .width(Length::Fill),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into(),
        VoiceNote::Recorded { path, clip, .. } => {
            let item = backcord_core::chat::recorded_item(path);
            let playback = ctx
                .state
                .voice_message
                .as_ref()
                .filter(|playback| playback.item == item);
            let playing = playback.is_some_and(|playback| playback.playing);
            let played = playback.map_or(0.0, |playback| {
                (playback.position_ms as f32 / clip.duration_ms.max(1) as f32).min(1.0)
            });
            let mut wave = row![].spacing(2).align_y(Alignment::Center);
            let bars: Vec<f32> = crate::playback::bars(&clip.waveform).collect();
            let count = bars.len().max(1);
            for (index, level) in bars.into_iter().enumerate() {
                let ink = if (index as f32 + 0.5) / count as f32 <= played {
                    theme.text
                } else {
                    theme.muted
                };
                wave = wave.push(
                    container(Space::new())
                        .width(3)
                        .height((level * 24.0).max(3.0))
                        .style(move |_| rounded(ink, 1.5)),
                );
            }
            let time = match playback {
                Some(playback) if playback.playing || playback.position_ms > 0 => {
                    clip.duration_ms.saturating_sub(playback.position_ms)
                }
                _ => clip.duration_ms,
            };
            row![
                small(Icon::Trash, tr("Delete"), theme.danger, Event::Cancel),
                small(
                    if playing { Icon::Pause } else { Icon::Play },
                    if playing { tr("Pause") } else { tr("Play") },
                    theme.text,
                    Event::Play
                ),
                container(wave)
                    .width(Length::Fill)
                    .height(32)
                    .align_y(Alignment::Center),
                text(crate::playback::voice_time(time))
                    .size(14)
                    .color(theme.muted),
                small(
                    Icon::Send,
                    tr("Send voice message"),
                    theme.accent,
                    Event::Send
                ),
            ]
            .spacing(10)
            .align_y(Alignment::Center)
            .into()
        }
        VoiceNote::Failed { from_file, .. } => row![
            text(if *from_file {
                tr("BACKCORD couldn't make a voice message of that file.")
            } else {
                tr("BACKCORD couldn't record from the microphone.")
            })
            .size(14)
            .color(theme.danger_text)
            .width(Length::Fill),
            small(Icon::X, tr("Dismiss"), theme.secondary, Event::Cancel),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into(),
    };
    Some(
        container(line)
            .width(Length::Fill)
            .height(crate::composer::HEIGHT)
            .padding(iced::Padding::ZERO.left(10).right(8))
            .align_y(Alignment::Center)
            .into(),
    )
}
