//! Updates: the desktop's `Updates` looks at the releases and installs one
//! (`desktop.rs`); this asks for a look when the check is turned on, on
//! Check now, once at start with the check on and every six hours after,
//! shows what it found, and tells of a newer release once in a
//! notification that opens About. Nothing installs unless Update and
//! restart is pressed, or an earlier release is gone back to
//! (`updates/go_back.rs`; by itself too, before any window, where that's
//! turned on: `src/update/trial.rs`), or another program is tried in this one's place
//! (`updates/other.rs`); once the update is ready, the window ends so `main`
//! can finish it, after the call if there's one. It runs with Settings closed; About only shows it
//! (`settings/updates.rs`).

use std::time::Duration;

use iced::Task;

use crate::{
    app::{App, Message},
    desktop::{self, ABOUT, UpdateChoices, UpdateStatus, UpdatesShown},
    layout::Layout,
    settings::Section,
};

mod go_back;
mod other;
pub use go_back::{GoingBack, left_behind, part as go_back_part, ran_before};
pub use other::{Compared, Trying, program_moved, shown as other_part};

/// How long between looks while BACKCORD runs. GitHub allows an address 60
/// requests an hour without an account.
pub const EVERY: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Clone, Debug)]
pub enum Event {
    /// Six hours went by.
    Due,
    CheckNow,
    Install,
    Cancel,
    /// Finishes an update that waits for the call's end now, leaving it.
    RestartNow,
    Skip,
    /// The offered release's page, in the browser.
    View,
    /// The banner over the conversation goes, until a newer release.
    Dismiss,
    /// Go back one version: which one, then the question's yes and no.
    AskGoBack,
    GoBack,
    Stay,
    /// Try another BACKCORD, a program the person picks.
    Other(other::Event),
}

/// What the person chose of updates: nightlies or not, and the release
/// skipped.
pub fn choices(layout: &Layout) -> UpdateChoices {
    let prefs = &layout.prefs;
    UpdateChoices {
        nightlies: prefs.update_nightlies,
        skipped: prefs.skipped_update.clone(),
        ran_before: prefs.ran_before.clone(),
        goes_back: prefs.update_goes_back,
    }
}

/// What About shows of the updates, where the desktop offers them.
pub fn shown(layout: &Layout) -> Option<UpdatesShown> {
    Some(desktop::desktop().updates()?.shown(&choices(layout)))
}

/// Looks at the releases; `announce` tells of a newer one in a
/// notification, as a look nobody asked for does.
pub fn look_for_updates(app: &mut App, announce: bool) {
    let Some(updates) = desktop::desktop().updates() else {
        return;
    };
    app.announce_updates |= announce;
    updates.look();
}

/// The look or the update went further: a release to tell of, or an
/// update ready to finish.
pub fn updates_heard(app: &mut App) -> Task<Message> {
    let Some(updates) = desktop::desktop().updates() else {
        return Task::none();
    };
    go_back::looked(app);
    if updates.ready() {
        if let Some(leaving) = updates.leaving() {
            let newer = updates.offered(&choices(&app.layout)).is_some();
            go_back::note_leaving(app, leaving, newer);
        }
        if waits_for_call(app) {
            return app.sync();
        }
        tracing::info!("the update is ready; ending to finish it");
        crate::exit_for(crate::Exit::Update);
        return app.quit();
    }
    let choices = choices(&app.layout);
    if app.announce_updates && updates.shown(&choices).status != UpdateStatus::Checking {
        app.announce_updates = false;
        announce_update(app, updates.offered(&choices));
    }
    Task::none()
}

/// What's said as an update is ready during a call.
pub const AFTER_CALL: &str =
    "The update is ready. BACKCORD restarts to finish it when you leave the call.";

/// Whether this account is in a call here or in a chat window, which ends
/// with this BACKCORD.
pub fn in_call(state: &backcord_core::application::AppState) -> bool {
    state.voice.active() || crate::chatwin::calling()
}

/// What a button that restarts BACKCORD says, in English: `label`, or
/// `in_a_call` during one, which restarting ends.
pub fn restart_label(
    state: &backcord_core::application::AppState,
    label: &'static str,
    in_a_call: &'static str,
) -> &'static str {
    if in_call(state) { in_a_call } else { label }
}

/// Restart BACKCORD, or that it leaves the call, as the updater's says.
pub fn restart_backcord(state: &backcord_core::application::AppState) -> &'static str {
    restart_label(state, "Restart BACKCORD", "Leave the call and restart")
}

/// Whether an update is ready and only the call going on holds it.
pub fn held_by_call(state: &backcord_core::application::AppState) -> bool {
    in_call(state)
        && desktop::desktop()
            .updates()
            .is_some_and(|updates| updates.ready())
}

/// Whether an update that's ready waits, as this account is in a call,
/// which restarting would drop: said once, and finished as the call ends
/// (`App::settle`).
pub fn waits_for_call(app: &mut App) -> bool {
    if !in_call(app.client.state()) {
        return false;
    }
    if !std::mem::replace(&mut app.update_waits, true) {
        app.client
            .dispatch(backcord_core::application::Action::Notice(
                AFTER_CALL.to_owned(),
            ));
    }
    true
}

/// Tells of the newest release in a notification, once for each release,
/// unless notifications are off or the person skipped it.
fn announce_update(app: &mut App, offered: Option<desktop::Offered>) {
    let Some(offered) = offered.filter(|offered| !offered.skipped) else {
        return;
    };
    let prefs = &mut app.layout.prefs;
    if prefs.announced_update.as_deref() == Some(offered.tag.as_str()) {
        return;
    }
    prefs.announced_update = Some(offered.tag.clone());
    crate::layout::store(app.client.root(), "announced_update", &offered.tag);
    if !app.layout.prefs.notifications.unwrap_or(true) {
        return;
    }
    if let Some(notifier) = &app.shell.notifier {
        notifier.show(
            backcord_core::chat::Alert {
                room: ABOUT.into(),
                title: backcord_iced_kit::i18n::t(format!("BACKCORD {} is available", offered.tag)),
                body: backcord_iced_kit::i18n::tr("Click to update BACKCORD.").into(),
                picture: None,
                call: false,
                mention: false,
                relationship: false,
                friend: None,
                event: false,
                notice: None,
                english_body: false,
            },
            true,
            false,
        );
    }
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    if let Event::Other(event) = event {
        return other::update(app, event);
    }
    let Some(updates) = desktop::desktop().updates() else {
        return Task::none();
    };
    let choices = choices(&app.layout);
    match event {
        Event::Due => {
            if app.layout.prefs.checks_updates() {
                look_for_updates(app, true);
            }
        }
        Event::CheckNow => look_for_updates(app, false),
        Event::Install => updates.install(&choices),
        Event::Cancel => updates.cancel(),
        Event::RestartNow => {
            if updates.ready() {
                tracing::info!("the update is ready; ending the call to finish it");
                app.update_waits = false;
                crate::exit_for(crate::Exit::Update);
                return app.quit();
            }
        }
        Event::Skip => {
            if let Some(offered) = updates.offered(&choices).filter(|offered| !offered.skipped) {
                crate::layout::store(app.client.root(), "skipped_update", &offered.tag);
                app.layout.prefs.skipped_update = Some(offered.tag);
            }
        }
        Event::Dismiss => {
            if let Some(offered) = updates.offered(&choices) {
                crate::layout::store(app.client.root(), "dismissed_update", &offered.tag);
                app.layout.prefs.dismissed_update = Some(offered.tag);
            }
        }
        Event::AskGoBack => go_back::ask(app),
        Event::GoBack => go_back::go(app),
        Event::Stay => go_back::stay(app),
        // Taken above.
        Event::Other(_) => {}
        Event::View => {
            if let Some(offered) = updates.offered(&choices) {
                crate::browser::open(&offered.page);
            }
        }
    }
    Task::none()
}

/// An update downloads: About shows how far, a few times a second.
pub fn updates_installing(app: &App) -> bool {
    app.win.settings.is_open()
        && desktop::desktop()
            .updates()
            .is_some_and(|updates| updates.installing())
}

/// Settings on About, as the release's notification opens it.
pub fn open_about(app: &mut App) -> Task<Message> {
    app.open_settings(Section::About)
}
