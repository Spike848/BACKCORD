//! Try another BACKCORD, on Settings' Updates page: the person picks a program,
//! a build made by hand or an older one, and once they say yes it takes this
//! one's place on the same data folder (`Exit::Other`); there the same part
//! goes back with one press. One at a time: two on a folder would sign in
//! twice and write the same settings. What looks at the program, and runs it
//! to see that it starts, is the desktop's (`src/other_program.rs`).
//!
//! `compared_programs` keeps them: first the one the person had, which starting
//! at sign-in and links go on naming meanwhile, then the last ones run. Keep
//! this one forgets them.
//!
//! The question comes before anything of the program runs, as who made it can't
//! be known. What was looked at is what starts: its SHA-256 is compared, and
//! its file held, until then.

use std::{
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};

use iced::{
    Element, Task,
    widget::{column, text},
};
use serde::{Deserialize, Serialize};

use crate::{
    app::{App, Message},
    controls::{Kind, action},
    desktop::{self, Program, Programs},
    fonts::BOLD,
    form,
    layout::Layout,
    settings::backup::copies,
    theme::Theme,
};

/// The key they're kept under in `layout.json`; the root crate reads it too.
const KEY: &str = "compared_programs";

/// A program tried, or left for one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Compared {
    pub path: String,
    /// Its version, as `--version` says it.
    pub said: String,
    /// Its file's SHA-256: another file under the same name is asked about
    /// again, and so is one with none.
    pub sum: String,
}

/// A try's number: what one of before, as Settings closed on it, comes to is
/// nothing to the one of now.
type Attempt = u64;

fn next_attempt() -> Attempt {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

/// Where trying another has got to, while Settings is open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Trying {
    #[default]
    Not,
    /// The file picked is being looked at.
    Looking(Attempt),
    /// The question, with what was picked: once before it's run, and again if
    /// its version, known then, doesn't read all that this one keeps.
    Asking(Program),
    /// It's being run once, and the settings copied.
    Starting(Attempt),
    /// Why nothing changed.
    Refused(String),
}

impl Trying {
    /// The try going on.
    fn attempt(&self) -> Option<Attempt> {
        match self {
            Self::Looking(attempt) | Self::Starting(attempt) => Some(*attempt),
            Self::Not | Self::Asking(_) | Self::Refused(_) => None,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Event {
    /// The file dialog, then what the file picked is (none: nothing picked).
    Choose,
    Looked {
        attempt: Attempt,
        looked: Option<Result<Program, String>>,
    },
    /// The question's yes and no.
    Try,
    Stay,
    /// The one before again, with no question if its file is as it was.
    Back,
    /// It can start, and the settings are copied. Whether a call was going on
    /// as it was asked: the button said so.
    Ready {
        attempt: Attempt,
        in_call: bool,
        done: Result<Program, String>,
        /// This program's own SHA-256, to come back to it by.
        own: String,
    },
    /// This one stays: the others are forgotten.
    Keep,
}

fn message(event: Event) -> Message {
    Message::Updates(super::Event::Other(event))
}

/// This program's path, as they're kept.
fn own_path() -> &'static str {
    static OWN: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    OWN.get_or_init(|| {
        let path = backcord_core::program_path().unwrap_or_default();
        path.to_string_lossy().into_owned()
    })
}

/// The one to go back to from the program at `own`: the last run of `kept`.
fn other<'a>(kept: &'a [Compared], own: &str) -> Option<&'a Compared> {
    kept.iter().rev().find(|one| one.path != own)
}

/// What's kept as `own` leaves for `next`: the one the person had first, the
/// two of now last.
fn leaving(kept: &[Compared], own: Compared, next: Compared) -> Vec<Compared> {
    let trial = kept.iter().any(|one| one.path == own.path);
    let home = kept.first().filter(|_| trial).unwrap_or(&own).clone();
    let mut all = vec![home];
    for one in [own, next] {
        if one.path == all[0].path {
            // As it is now: an update may have changed its file.
            all[0] = one;
        } else {
            all.push(one);
        }
    }
    all
}

/// The program at `from` is at `to` now, as an update names it for its version:
/// those kept in `root` go on naming it. Written at once: BACKCORD is starting, or
/// ending.
pub fn program_moved(root: &Path, from: &Path, to: &Path) {
    let mut kept = Layout::read(root).prefs.compared_programs;
    if renamed(&mut kept, &from.to_string_lossy(), &to.to_string_lossy()) {
        crate::layout::store(root, KEY, &kept);
        crate::layout::flush_all();
    }
}

/// Whether any of `kept` was `from`, which is `to` now.
fn renamed(kept: &mut [Compared], from: &str, to: &str) -> bool {
    let mut any = false;
    for one in kept.iter_mut().filter(|one| one.path == from && from != to) {
        to.clone_into(&mut one.path);
        any = true;
    }
    any
}

fn as_kept(program: &Program) -> Compared {
    Compared {
        path: program.path.clone(),
        said: program.said.clone(),
        sum: program.sum.clone(),
    }
}

/// Runs `work` off the window's thread, then tells what it came to.
fn off_thread(
    work: impl FnOnce() -> Event + Send + 'static,
    failed: impl FnOnce(String) -> Event + Send + 'static,
) -> Task<Message> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(work)
                .await
                .unwrap_or_else(|error| failed(error.to_string()))
        },
        message,
    )
}

fn choose(programs: Programs, attempt: Attempt) -> Task<Message> {
    Task::perform(
        async move {
            let mut dialog = crate::file_dialog::new()
                .set_title(backcord_iced_kit::i18n::tr("Try another BACKCORD"));
            if cfg!(windows) {
                dialog = dialog.add_filter("BACKCORD", &["exe"]);
            }
            let path = dialog.pick_file().await?.path().to_owned();
            let looked = tokio::task::spawn_blocking(move || (programs.look)(&path)).await;
            Some(looked.unwrap_or_else(|error| Err(error.to_string())))
        },
        move |looked| message(Event::Looked { attempt, looked }),
    )
}

/// What a try is made with, off the window's thread.
struct Try {
    programs: Programs,
    root: std::path::PathBuf,
    attempt: Attempt,
    in_call: bool,
    /// It's from the BACKCORD the person has, not from one being tried: the
    /// copy of the settings made now is the one from before it all.
    first: bool,
}

impl Try {
    /// Runs `program`, which the person said yes to, then copies the settings;
    /// one whose version misses what the question didn't say is asked about
    /// once more.
    fn asked(self, program: &Program) -> Event {
        let tried = (self.programs.tries)(program);
        if tried
            .as_ref()
            .is_ok_and(|tried| tried.unread != program.unread)
        {
            return Event::Looked {
                attempt: self.attempt,
                looked: Some(tried),
            };
        }
        self.ready(tried)
    }

    /// The one `before`, with no question if it's as it was; else it's looked
    /// at as one just picked.
    fn back(self, before: &Compared) -> Event {
        match (self.programs.look)(Path::new(&before.path)) {
            Ok(program) if program.sum == before.sum => {
                let tried = (self.programs.tries)(&program);
                self.ready(tried)
            }
            looked => Event::Looked {
                attempt: self.attempt,
                looked: Some(looked),
            },
        }
    }

    fn ready(self, tried: Result<Program, String>) -> Event {
        let done = tried
            .and_then(|program| copies::before_trying(&self.root, self.first).map(|()| program));
        // A program of hundreds of megabytes: read only to come back to it.
        let own = match &done {
            Ok(_) => (self.programs.sum)(Path::new(own_path())),
            Err(_) => String::new(),
        };
        Event::Ready {
            attempt: self.attempt,
            in_call: self.in_call,
            done,
            own,
        }
    }
}

/// Whether an update has the program's file, or is about to.
fn updating() -> bool {
    desktop::desktop()
        .updates()
        .is_some_and(|updates| updates.installing() || updates.ready())
}

pub(super) fn update(app: &mut App, event: Event) -> Task<Message> {
    let Some(programs) = desktop::desktop().programs() else {
        return Task::none();
    };
    update_with(app, event, programs)
}

fn update_with(app: &mut App, event: Event, programs: Programs) -> Task<Message> {
    let in_call = super::in_call(app.client.state());
    let root = app.client.root().to_owned();
    // Closed, Settings asks nothing any more, and nothing starts.
    let Some(settings) = app.win.settings.get_mut() else {
        return Task::none();
    };
    let state = &mut settings.trying;
    let busy = state.attempt().is_some() || updating();
    let kept = &app.layout.prefs.compared_programs;
    let start = |attempt| Try {
        programs,
        root: root.clone(),
        attempt,
        in_call,
        first: !kept.iter().any(|one| one.path == own_path()),
    };
    match event {
        Event::Choose if !busy => {
            let attempt = next_attempt();
            *state = Trying::Looking(attempt);
            return choose(programs, attempt);
        }
        Event::Looked { attempt, looked } if state.attempt() == Some(attempt) => {
            *state = match looked {
                None => Trying::Not,
                Some(Ok(program)) => Trying::Asking(program),
                Some(Err(why)) => Trying::Refused(why),
            };
        }
        Event::Try if !busy => {
            if let Trying::Asking(program) = std::mem::take(state) {
                let attempt = next_attempt();
                *state = Trying::Starting(attempt);
                let trying = start(attempt);
                return off_thread(move || trying.asked(&program), failed(attempt));
            }
        }
        Event::Stay if !busy => *state = Trying::Not,
        Event::Back if !busy => {
            if let Some(before) = other(kept, own_path()).cloned() {
                let attempt = next_attempt();
                *state = Trying::Starting(attempt);
                let trying = start(attempt);
                return off_thread(move || trying.back(&before), failed(attempt));
            }
        }
        Event::Ready {
            attempt,
            in_call: said,
            done,
            own,
        } if state.attempt() == Some(attempt) => match done {
            Err(why) => *state = Trying::Refused(why),
            // A call began meanwhile: the question says that it ends.
            Ok(program) if in_call && !said => *state = Trying::Asking(program),
            Ok(program) => {
                *state = Trying::Not;
                return go(app, program, own);
            }
        },
        Event::Keep if !busy => {
            *state = Trying::Not;
            app.layout.prefs.compared_programs.clear();
            crate::layout::forget(&root, KEY);
            // At once: the next sign-in, or link, would open the other one.
            return Task::future(async move {
                let named = tokio::task::spawn_blocking(move || (programs.stays)(&root)).await;
                if let Err(error) = named {
                    tracing::warn!(%error, "starting at sign-in may name the other BACKCORD");
                }
            })
            .discard();
        }
        _ => {}
    }
    Task::none()
}

/// What the try `attempt` comes to if its thread doesn't end.
fn failed(attempt: Attempt) -> impl FnOnce(String) -> Event + Send + 'static {
    move |why| Event::Looked {
        attempt,
        looked: Some(Err(why)),
    }
}

/// Ends this BACKCORD, whose SHA-256 is `own`, for `program`, which `main` starts
/// in its place.
fn go(app: &mut App, program: Program, own: String) -> Task<Message> {
    let own = Compared {
        path: own_path().to_owned(),
        said: crate::build().summary,
        sum: own,
    };
    let kept = &mut app.layout.prefs.compared_programs;
    *kept = leaving(kept, own, as_kept(&program));
    crate::layout::store(app.client.root(), KEY, &*kept);
    tracing::info!(program = %program.said, "ending for another BACKCORD to take this one's place");
    crate::exit_for(crate::Exit::Other(program));
    app.quit()
}

/// The page's part, where the desktop can start another.
pub fn shown<'a>(
    theme: &Theme,
    layout: &Layout,
    state: &Trying,
    app: &backcord_core::application::AppState,
) -> Option<Element<'a, Message>> {
    desktop::desktop().programs()?;
    let before = other(&layout.prefs.compared_programs, own_path());
    let restart =
        |label: &'static str| super::restart_label(app, label, "Leave the call and restart");
    Some(part(theme, state, before, &restart, updating()))
}

/// The file's own name.
fn name_of(path: &str) -> String {
    match Path::new(path).file_name() {
        Some(name) => name.to_string_lossy().into_owned(),
        None => path.to_owned(),
    }
}

/// The part: the one before with its button, and Choose, or the question
/// about one picked. `restart` words a button that restarts BACKCORD.
fn part<'a>(
    theme: &Theme,
    state: &Trying,
    before: Option<&Compared>,
    restart: &dyn Fn(&'static str) -> &'static str,
    updating: bool,
) -> Element<'a, Message> {
    let tr = backcord_iced_kit::i18n::tr;
    let title = |words: String| text(words).size(16).font(BOLD).color(theme.text);
    if let Trying::Asking(program) = state {
        return question(theme, program, restart, updating);
    }
    form::note_name(tr("Try another BACKCORD"));
    let busy = updating || state.attempt().is_some();
    let press = |event| (!busy).then(|| message(event));
    let mut parts = column![
        title(tr("Try another BACKCORD").to_owned()),
        form::note(
            theme,
            tr(
                "Starts another BACKCORD program you have in place of this one, with your account and your settings, to compare the two. From there you come back with one click."
            )
        ),
    ]
    .spacing(8);
    match state {
        Trying::Looking(_) => parts = parts.push(form::note(theme, tr("Looking at it…"))),
        Trying::Starting(_) => {
            parts = parts.push(form::note(theme, tr("Checking that it starts…")));
        }
        Trying::Refused(why) => {
            let why = backcord_iced_kit::i18n::t(why.clone());
            parts = parts.push(text(why).size(14).color(theme.text));
        }
        Trying::Not | Trying::Asking(_) => {}
    }
    if let Some(before) = before {
        parts = parts.push(form::beside(
            column![
                crate::elide::elide(name_of(&before.path))
                    .size(14)
                    .color(theme.text),
                form::note(theme, before.said.clone()),
            ]
            .spacing(2),
            action(
                theme,
                tr(restart("Switch to it")),
                Kind::Primary,
                press(Event::Back),
            ),
        ));
    }
    let mut buttons = vec![
        action(
            theme,
            tr("Choose a program…"),
            Kind::Plain,
            press(Event::Choose),
        )
        .into(),
    ];
    if before.is_some() {
        buttons.push(
            action(
                theme,
                tr("Keep the one open now"),
                Kind::Plain,
                press(Event::Keep),
            )
            .into(),
        );
    }
    parts.push(form::buttons(buttons)).into()
}

fn question<'a>(
    theme: &Theme,
    program: &Program,
    restart: &dyn Fn(&'static str) -> &'static str,
    updating: bool,
) -> Element<'a, Message> {
    let tr = backcord_iced_kit::i18n::tr;
    let mut question = column![
        text(backcord_iced_kit::i18n::tf(
            "Try {}?",
            &[name_of(&program.path)]
        ))
        .size(16)
        .font(BOLD)
        .color(theme.text),
        form::note(theme, program.path.clone()),
    ]
    .spacing(8);
    if program.said.is_empty() {
        question = question.push(
            text(tr(
                "BACKCORD can't tell who made this file. Go on only if you trust where it comes from: it runs with your account and your settings.",
            ))
            .size(14)
            .color(theme.text),
        );
        if program.downloaded {
            question = question.push(
                text(tr("Windows says it was downloaded from the internet."))
                    .size(14)
                    .color(theme.text),
            );
        }
    } else {
        question = question.push(form::note(theme, program.said.clone()));
    }
    question = question.push(form::note(
        theme,
        tr(
            "Your settings are copied first, among the copies in Settings Backup. Everything else BACKCORD keeps is shared as it is: another build may write it in its own way."
        ),
    ));
    if !program.comes_back {
        question = question.push(
            text(backcord_iced_kit::i18n::tf(
                "That one has no button to come back: to return, quit it and open {}.",
                &[own_path().to_owned()],
            ))
            .size(14)
            .color(theme.text),
        );
    }
    for &words in &program.unread {
        question = question.push(form::note(theme, format!("\u{2022} {}", tr(words))));
    }
    question
        .push(form::buttons([
            action(
                theme,
                tr(restart("Try it and restart")),
                Kind::Primary,
                (!updating).then(|| message(Event::Try)),
            )
            .into(),
            action(theme, tr("Cancel"), Kind::Plain, Some(message(Event::Stay))).into(),
        ]))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(path: &str) -> Compared {
        Compared {
            path: path.into(),
            ..Compared::default()
        }
    }

    fn picked(path: &str) -> Program {
        Program {
            path: path.into(),
            sum: "5e".into(),
            ..Program::default()
        }
    }

    /// The same once it was run.
    fn ran(program: &Program) -> Program {
        Program {
            said: "BACKCORD v1.9.8 · Development build".into(),
            unread: vec!["Stalking's logs are sealed."],
            ..program.clone()
        }
    }

    const PROGRAMS: Programs = Programs {
        look: |path| match path.to_str() {
            Some("gone.exe") => Err("That file isn't there any more.".into()),
            path => Ok(picked(path.unwrap_or_default())),
        },
        tries: |program| {
            if program.path == "broken.exe" {
                return Err("broken".into());
            }
            Ok(ran(program))
        },
        sum: |_| "0f".into(),
        stays: |_| {},
    };

    fn a_try(root: &Path, attempt: Attempt) -> Try {
        Try {
            programs: PROGRAMS,
            root: root.to_owned(),
            attempt,
            in_call: true,
            first: true,
        }
    }

    fn paths(kept: &[Compared]) -> Vec<&str> {
        kept.iter().map(|one| one.path.as_str()).collect()
    }

    /// The one the person had stays first, and each goes back to the one that
    /// started it.
    #[test]
    fn each_goes_back_to_the_one_before() {
        let kept = leaving(&[], one("a"), one("b"));
        assert_eq!(paths(&kept), ["a", "b"]);
        assert_eq!(other(&kept, "b").map(|one| one.path.as_str()), Some("a"));
        let back = leaving(&kept, one("b"), one("a"));
        assert_eq!(paths(&back), ["a", "b"]);
        assert_eq!(other(&back, "a").map(|one| one.path.as_str()), Some("b"));
        // A third, from the second.
        let kept = leaving(&kept, one("b"), one("c"));
        assert_eq!(paths(&kept), ["a", "b", "c"]);
        assert_eq!(other(&kept, "c").map(|one| one.path.as_str()), Some("b"));
        let kept = leaving(&kept, one("c"), one("b"));
        assert_eq!(paths(&kept), ["a", "c", "b"]);
        assert_eq!(other(&kept, "b").map(|one| one.path.as_str()), Some("c"));
        // One opened by hand since is the one the person has now.
        assert_eq!(paths(&leaving(&kept, one("d"), one("a"))), ["d", "a"]);
        assert_eq!(other(&[one("a")], "a"), None);
        assert_eq!(other(&[], "a"), None);
    }

    #[test]
    fn a_program_an_update_named_anew_goes_on_being_the_one_tried() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        crate::layout::store(root, KEY, [one("a"), one("b")]);
        program_moved(root, Path::new("c"), Path::new("d"));
        program_moved(root, Path::new("b"), Path::new("b 2"));
        let kept = Layout::read(root).prefs.compared_programs;
        assert_eq!(paths(&kept), ["a", "b 2"]);
        let mut same = [one("a")];
        assert!(!renamed(&mut same, "a", "a"), "nothing to write");
    }

    /// The part, to press and read.
    fn part_of<'a>(state: &Trying, before: Option<&Compared>) -> iced_test::Simulator<'a, Message> {
        let theme = crate::themes::theme("backdoor", &backcord_core::theme::BACKDOOR);
        iced_test::Simulator::with_size(
            iced::Settings::default(),
            iced::Size::new(640.0, 700.0),
            part(&theme, state, before, &|label| label, false),
        )
    }

    /// Before it's run, the question says what isn't known, and what is.
    #[test]
    fn the_question_says_that_nobody_knows_who_made_the_file() {
        const UNKNOWN: &str = "BACKCORD can't tell who made this file. Go on only if you trust where it comes from: it runs with your account and your settings.";
        const DOWNLOADED: &str = "Windows says it was downloaded from the internet.";
        let mut program = picked("C:/x/b.exe");
        let mut ui = part_of(&Trying::Asking(program.clone()), None);
        assert!(ui.find(UNKNOWN).is_ok() && ui.find("C:/x/b.exe").is_ok());
        assert!(ui.find(DOWNLOADED).is_err());
        program.downloaded = true;
        let mut ui = part_of(&Trying::Asking(program.clone()), None);
        assert!(ui.find(DOWNLOADED).is_ok());
        let mut ui = part_of(&Trying::Asking(ran(&program)), None);
        assert!(ui.find(UNKNOWN).is_err());
        assert!(ui.find("BACKCORD v1.9.8 · Development build").is_ok());
    }

    /// The messages a press on `label` sends.
    fn clicked(state: &Trying, before: Option<&Compared>, label: &str) -> Vec<Message> {
        let mut ui = part_of(state, before);
        ui.click(label).expect("its button");
        ui.into_messages().collect()
    }

    #[test]
    fn a_picked_program_waits_for_a_yes() {
        let asking = Trying::Asking(picked("b.exe"));
        assert!(matches!(
            clicked(&asking, None, "Try it and restart").as_slice(),
            [Message::Updates(super::super::Event::Other(Event::Try))]
        ));
        assert!(matches!(
            clicked(&asking, None, "Cancel").as_slice(),
            [Message::Updates(super::super::Event::Other(Event::Stay))]
        ));
        assert!(clicked(&Trying::Starting(1), None, "Choose a program…").is_empty());
        assert!(matches!(
            clicked(&Trying::Not, Some(&one("a.exe")), "Switch to it").as_slice(),
            [Message::Updates(super::super::Event::Other(Event::Back))]
        ));
    }

    fn trying(app: &App) -> Trying {
        app.win.settings.get().expect("Settings").trying.clone()
    }

    #[test]
    fn nothing_starts_when_it_cant_or_settings_closed() {
        let (mut app, _folder) = crate::tests::preview();
        let looked = |attempt, path: &str| Event::Looked {
            attempt,
            looked: Some((PROGRAMS.look)(Path::new(path))),
        };
        let now = |app: &App| trying(app).attempt().expect("one goes on");
        let _ = update_with(&mut app, looked(1, "b.exe"), PROGRAMS);
        assert!(!app.win.settings.is_open(), "nor does it open them");

        let _ = super::super::open_about(&mut app);
        let _ = update_with(&mut app, looked(1, "b.exe"), PROGRAMS);
        assert_eq!(trying(&app), Trying::Not, "not asked for");
        let _ = update_with(&mut app, Event::Choose, PROGRAMS);
        let first = now(&app);
        let _ = update_with(&mut app, looked(first, "gone.exe"), PROGRAMS);
        assert!(matches!(trying(&app), Trying::Refused(_)));
        let _ = update_with(&mut app, Event::Choose, PROGRAMS);
        let second = now(&app);
        let _ = update_with(&mut app, looked(first, "b.exe"), PROGRAMS);
        assert_eq!(trying(&app), Trying::Looking(second), "one of before");
        let _ = update_with(&mut app, looked(second, "broken.exe"), PROGRAMS);
        assert_eq!(trying(&app), Trying::Asking(picked("broken.exe")));
        let _ = update_with(&mut app, Event::Try, PROGRAMS);
        let third = now(&app);
        assert_eq!(trying(&app), Trying::Starting(third));
        // Settings were closed on one that then got ready.
        let late = Event::Ready {
            attempt: second,
            in_call: false,
            done: Ok(picked("b.exe")),
            own: String::new(),
        };
        let _ = update_with(&mut app, late, PROGRAMS);
        assert_eq!(trying(&app), Trying::Starting(third), "nor does it start");
        let ready = Event::Ready {
            attempt: third,
            in_call: false,
            done: (PROGRAMS.tries)(&picked("broken.exe")),
            own: String::new(),
        };
        let _ = update_with(&mut app, ready, PROGRAMS);
        assert_eq!(trying(&app), Trying::Refused("broken".into()));
        assert!(app.layout.prefs.compared_programs.is_empty());
    }

    /// Its version is known only once it ran: what that one doesn't read is
    /// asked about before the settings are copied and it starts.
    #[test]
    fn what_a_version_doesnt_read_is_asked_about_once_its_known() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        std::fs::write(root.join("layout.json"), r#"{"zoom": 1.25}"#).expect("the layout");
        let picked = picked("b.exe");
        let again = a_try(root, 4).asked(&picked);
        let Event::Looked {
            attempt: 4,
            looked: Some(Ok(known)),
        } = again
        else {
            panic!("{again:?}");
        };
        assert_eq!(known, ran(&picked));
        assert!(copies::list(root).is_empty());
        let ready = a_try(root, 5).asked(&known);
        assert!(matches!(
            ready,
            Event::Ready { attempt: 5, done: Ok(_), own, .. } if own == "0f"
        ));
        assert_eq!(copies::list(root)[0].why, copies::Why::Trying);
    }

    /// The one before is started with no question only while its file is as
    /// it was, and with the settings copied.
    #[test]
    fn a_program_that_changed_is_asked_about_again() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        std::fs::write(root.join("layout.json"), r#"{"zoom": 1.25}"#).expect("the layout");
        let before = as_kept(&picked("b.exe"));
        let same = a_try(root, 1).back(&before);
        assert!(matches!(
            same,
            Event::Ready { in_call: true, done: Ok(program), .. } if program.path == before.path
        ));
        let copies = copies::list(root);
        assert_eq!(copies.len(), 1);
        assert_eq!(copies[0].why, copies::Why::Trying);

        // Another file, and one kept before they had a sum.
        for sum in ["5f", ""] {
            let other = Compared {
                sum: sum.into(),
                ..before.clone()
            };
            assert!(matches!(
                a_try(root, 1).back(&other),
                Event::Looked {
                    looked: Some(Ok(_)),
                    ..
                }
            ));
        }
        // It's run before it takes this one's place.
        let broken = a_try(root, 1).back(&as_kept(&picked("broken.exe")));
        assert!(matches!(broken, Event::Ready { done: Err(_), .. }));
    }

    #[test]
    fn keeping_this_one_forgets_the_others() {
        let (mut app, folder) = crate::tests::preview();
        let _ = super::super::open_about(&mut app);
        app.layout.prefs.compared_programs = vec![one("a.exe"), one("b.exe")];
        crate::layout::store(folder.path(), KEY, &app.layout.prefs.compared_programs);
        let _ = update_with(&mut app, Event::Keep, PROGRAMS);
        let kept = Layout::read(folder.path()).prefs.compared_programs;
        assert!(kept.is_empty() && app.layout.prefs.compared_programs.is_empty());
    }
}
