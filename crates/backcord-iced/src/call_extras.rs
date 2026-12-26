//! What the plugins of `settings/pages/call_extras_page.rs` do: Soundboard Log
//! keeps the sounds others played in the call, to hear again, save or
//! copy; Voice Priority Ducking tells the call's mixer each person's
//! priority (`backcord_core::priority_ducking`); Network Diagnostic runs the check
//! of `backcord_core::nat_check` and keeps its report for the dialog.

use std::{
    collections::VecDeque,
    sync::{Mutex, PoisonError},
    time::Instant,
};

use backcord_core::{application::Action, priority_ducking, voice};
use backcord_iced_kit::i18n::{t, tr};
use iced::Task;

use crate::app::{App, Message};
use crate::layout::Prefs;
use crate::settings::call_extras_page::{self as plugins, CallExtras};

/// Network Diagnostic's last report, with the addresses whole and in
/// part, its kind of NAT and what that means, and whether it runs now: for
/// the moment only.
pub const NAT_REPORT: &str = "~nat_report";
pub const NAT_HIDDEN: &str = "~nat_hidden";
pub const NAT_KIND: &str = "~nat_kind";
pub const NAT_MEANING: &str = "~nat_meaning";
pub const NAT_RUNNING: &str = "~nat_running";
/// The most sounds Soundboard Log keeps, the oldest going first.
pub const LOG_MOST: usize = 200;

/// A sound someone played in a call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Played {
    /// When, in Unix milliseconds.
    pub at_ms: u64,
    /// Who: their Discord id and their name in the call.
    pub user: String,
    pub name: String,
    /// The sound's id, its name (empty for another server's Discord
    /// doesn't describe) and its emoji.
    pub sound: String,
    pub title: String,
    pub emoji: String,
}

impl Played {
    /// The sound's name as the log shows it.
    pub fn shown(&self) -> String {
        let title = if self.title.is_empty() {
            t(format!("Sound {}", self.sound))
        } else {
            self.title.clone()
        };
        if self.emoji.is_empty() {
            title
        } else {
            format!("{} {title}", self.emoji)
        }
    }

    /// Where its file is: Discord's CDN, which asks for no account.
    pub fn link(&self) -> String {
        backcord_core::backcord_discord::soundboard::file(&self.sound)
    }
}

/// Soundboard Log's sounds, the latest last, while BACKCORD runs.
static LOG: Mutex<VecDeque<Played>> = Mutex::new(VecDeque::new());

fn log() -> std::sync::MutexGuard<'static, VecDeque<Played>> {
    LOG.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The log's sounds, the latest first.
pub fn logged() -> Vec<Played> {
    log().iter().rev().cloned().collect()
}

#[derive(Clone, Debug)]
pub enum Event {
    /// Words to the clipboard.
    Copy(String),
    /// Soundboard Log: hear a sound here only; save its file, by its
    /// address and a name for it, and how that went (none when the dialog
    /// was closed); empty the log.
    Hear(String),
    Save(String, String),
    Saved(Result<Option<String>, String>),
    Clear,
    /// Network Diagnostic: run the check, and what it found.
    NatRun,
    NatCame(Result<backcord_core::nat_check::Report, String>),
}

/// What they keep while BACKCORD runs.
#[derive(Default)]
pub struct State {
    /// Soundboard Log: the echoes already logged, by sound and when it
    /// last played.
    heard: Vec<(String, Instant)>,
    /// Voice Priority Ducking, as the mixer was last told: on, each
    /// level's cut and the priorities, as written.
    duck: Option<(bool, String, String)>,
}

fn on(prefs: &Prefs, plugin: CallExtras) -> bool {
    plugins::is_on(prefs, plugin)
}

// Voice Priority Ducking.

/// The priorities as written, a person a line: their Discord id, their
/// priority and their name, apart by colons.
pub fn levels(written: &str) -> Vec<(&str, u8, &str)> {
    written
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, ':');
            let id = parts.next().filter(|id| !id.is_empty())?;
            let level = parts.next()?.parse::<u8>().ok()?;
            Some((
                id,
                level.min(priority_ducking::HIGHEST),
                parts.next().unwrap_or_default(),
            ))
        })
        .collect()
}

/// Someone's priority in `written`: the default for someone not there.
pub fn level_of(written: &str, id: &str) -> u8 {
    levels(written)
        .into_iter()
        .find(|(person, ..)| *person == id)
        .map_or(priority_ducking::DEFAULT, |(_, level, _)| level)
}

/// `written` with `id`'s priority as `level`; the default takes them out.
pub fn with_level(written: &str, id: &str, name: &str, level: u8) -> String {
    let mut lines: Vec<String> = levels(written)
        .into_iter()
        .filter(|(person, ..)| *person != id)
        .map(|(person, level, name)| format!("{person}:{level}:{name}"))
        .collect();
    if level != priority_ducking::DEFAULT && !id.is_empty() && !id.contains([':', '\n']) {
        let name = name.replace('\n', " ");
        lines.push(format!(
            "{id}:{}:{name}",
            level.min(priority_ducking::HIGHEST)
        ));
    }
    lines.join("\n")
}

/// Each level's cut in percent, as chosen.
pub fn step(prefs: &Prefs) -> u8 {
    plugins::text_of(prefs, plugins::DUCK_STEP)
        .parse::<u8>()
        .map_or(priority_ducking::STEP, |step| {
            step.clamp(
                priority_ducking::STEP_RANGE.0,
                priority_ducking::STEP_RANGE.1,
            )
        })
}

/// After each change, in the main window: the mixer is told Voice Priority
/// Ducking's priorities when they changed, and Soundboard Log notes the
/// sounds played since.
pub fn sync(app: &mut App) {
    if crate::chatwin::is_child() {
        return;
    }
    let prefs = &app.layout.prefs;
    let ducking = on(prefs, CallExtras::PriorityDucking);
    let cut = plugins::text_of(prefs, plugins::DUCK_STEP);
    let written = plugins::text_of(prefs, plugins::DUCK_LEVELS);
    let told = app
        .call_extras
        .duck
        .as_ref()
        .is_some_and(|(on, step, levels)| *on == ducking && step == cut && levels == written);
    // Never on and never told: the mixer starts with it off.
    if !told && (ducking || app.call_extras.duck.is_some()) {
        priority_ducking::set(
            ducking,
            step(prefs),
            levels(written)
                .into_iter()
                .filter_map(|(id, level, _)| Some((id.parse().ok()?, level))),
        );
        app.call_extras.duck = Some((ducking, cut.to_owned(), written.to_owned()));
    }
    let voice = &app.client.state().voice;
    if voice.echoes.is_empty() && app.call_extras.heard.is_empty() {
        return;
    }
    let same = voice.echoes.len() == app.call_extras.heard.len()
        && voice
            .echoes
            .iter()
            .zip(&app.call_extras.heard)
            .all(|(echo, (sound, at))| echo.sound.id == *sound && echo.at == *at);
    if same {
        return;
    }
    if on(prefs, CallExtras::SoundboardLog) {
        let new: Vec<Played> = voice
            .echoes
            .iter()
            .filter(|echo| {
                !app.call_extras
                    .heard
                    .iter()
                    .any(|(sound, at)| echo.sound.id == *sound && echo.at == *at)
            })
            .map(|echo| played(voice, echo))
            .collect();
        let mut log = log();
        log.extend(new);
        while log.len() > LOG_MOST {
            log.pop_front();
        }
    }
    app.call_extras.heard = voice
        .echoes
        .iter()
        .map(|echo| (echo.sound.id.clone(), echo.at))
        .collect();
}

/// An echo's last play, for the log.
fn played(voice: &voice::State, echo: &voice::Echo) -> Played {
    let user = echo.players.last().cloned().unwrap_or_default();
    let name = voice
        .participants
        .iter()
        .find(|participant| participant.person == user)
        .map_or_else(|| user.clone(), |participant| participant.user.clone());
    Played {
        at_ms: backcord_core::clock::now_ms(),
        user,
        name,
        sound: echo.sound.id.clone(),
        title: echo.sound.name.clone(),
        emoji: echo.sound.emoji.clone(),
    }
}

/// A name for a sound's file from its `title`, without what a file's name
/// can't hold, and with the ending its `bytes` are: Ogg or MP3.
pub fn file_name(title: &str, bytes: &[u8]) -> String {
    let title: String = title.chars().take(80).collect();
    let name = backcord_core::saved_files::safe_name(&title, "sound");
    let ending = if bytes.starts_with(b"OggS") {
        "ogg"
    } else {
        "mp3"
    };
    format!("{name}.{ending}")
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Copy(words) => iced::clipboard::write(words),
        Event::Hear(sound) => {
            app.client
                .dispatch(Action::Voice(voice::Command::PreviewSound(sound)));
            app.sync()
        }
        Event::Save(link, title) => Task::perform(
            async move {
                let bytes = backcord_core::backcord_discord::plugin_fetch::get(link).await?;
                let Some(file) = crate::file_dialog::new()
                    .set_title(tr("Save sound"))
                    .set_file_name(file_name(&title, &bytes))
                    .save_file()
                    .await
                else {
                    return Ok(None);
                };
                let path = file.path().to_owned();
                backcord_core::saved_files::write(&path, bytes)
                    .map(|()| Some(path.display().to_string()))
                    .map_err(|_| "Could not write the file. Choose another folder.".to_owned())
            },
            |saved| Message::CallExtras(Event::Saved(saved)),
        ),
        Event::Saved(saved) => {
            let notice = match saved {
                Ok(None) => return Task::none(),
                Ok(Some(path)) => t(format!("Sound saved to {path}")),
                Err(error) => t(error),
            };
            app.client.dispatch(Action::Notice(notice));
            app.sync()
        }
        Event::Clear => {
            log().clear();
            app.sync()
        }
        Event::NatRun => {
            let texts = &mut app.layout.prefs.mq6_text;
            if texts.contains_key(NAT_RUNNING) {
                return Task::none();
            }
            texts.insert(NAT_RUNNING.to_owned(), "1".to_owned());
            Task::batch([
                app.sync(),
                Task::perform(backcord_core::nat_check::run(), |came| {
                    Message::CallExtras(Event::NatCame(came))
                }),
            ])
        }
        Event::NatCame(came) => {
            let texts = &mut app.layout.prefs.mq6_text;
            texts.remove(NAT_RUNNING);
            let (kind, meaning, report, hidden) = match came {
                Ok(report) => {
                    let (kind, meaning) = report.verdict.words();
                    (
                        kind.to_owned(),
                        meaning.to_owned(),
                        report.text(false),
                        report.text(true),
                    )
                }
                Err(error) => (error, String::new(), String::new(), String::new()),
            };
            for (key, text) in [
                (NAT_KIND, kind),
                (NAT_MEANING, meaning),
                (NAT_REPORT, report),
                (NAT_HIDDEN, hidden),
            ] {
                texts.insert(key.to_owned(), text);
            }
            app.sync()
        }
    }
}

#[cfg(test)]
pub fn clear_log() {
    log().clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn priorities_are_written_a_person_a_line() {
        let written = with_level("", "11", "Ann: the first", 8);
        assert_eq!(written, "11:8:Ann: the first");
        let written = with_level(&written, "22", "Bob", 2);
        assert_eq!(
            levels(&written),
            [("11", 8, "Ann: the first"), ("22", 2, "Bob")]
        );
        assert_eq!(level_of(&written, "22"), 2);
        assert_eq!(level_of(&written, "33"), priority_ducking::DEFAULT);
        // Changed, and back to the default: gone.
        let written = with_level(&written, "11", "Ann", 99);
        assert_eq!(level_of(&written, "11"), priority_ducking::HIGHEST);
        let written = with_level(&written, "11", "Ann", priority_ducking::DEFAULT);
        assert_eq!(written, "22:2:Bob");
        assert!(levels("nonsense\n:3:x\n44:high:y").is_empty());
    }

    #[test]
    fn a_sounds_file_is_named_by_what_it_is() {
        assert_eq!(file_name("Quack?", b"OggS\0\0"), "Quack_.ogg");
        assert_eq!(file_name("air/horn", b"ID3\x04"), "air_horn.mp3");
        assert_eq!(file_name("", b""), "sound.mp3");
    }
}
