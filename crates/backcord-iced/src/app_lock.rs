//! App Lock, in Settings › Security: with a password set, BACKCORD starts
//! locked, and locks again after the time without use chosen, or at once
//! from Lock Now. Locked, the window shows only the lock, its password
//! field and the title bar's own buttons, the other windows show nothing,
//! and notifications say only that a message came. The password is
//! kept salted and hashed (`layout.json`'s `app_lock_password_hash`), never itself.
//! The windows of other accounts go by it too (`account_lock.rs`).
//!
//! What reaches BACKCORD without its window (a shortcut, a notification, the
//! tray, a later start, a keybind) passes [`refuses`], [`heard`] and
//! [`keybind`] while it's locked. What goes on: the connection, calls, and
//! muting, deafening and leaving a call.

use std::time::Duration;

use backcord_core::app_lock_file;
use backcord_iced_kit::i18n::tr;
use iced::{
    Alignment, Element, Length, Subscription, Task,
    widget::{Space, column, container, operation, row, text},
};

use crate::{
    app::{App, Message},
    controls::{Kind, action},
    fonts::BOLD,
    form,
    pictures::Icon,
};

/// The conversation a notification names while locked: none of Discord's.
pub const ROOM: &str = "backcord:locked";
pub const FIELD: &str = "app-lock-password";
pub const NEW_FIELD: &str = "app-lock-new-password";
pub const CURRENT_FIELD: &str = "app-lock-current-password";
/// The shortest password App Lock takes.
pub const SHORTEST: usize = 8;
/// How long without use before it locks again, by `app_lock_after`'s
/// index: each label and seconds, none for never.
pub const AFTER: [(&str, u64); 5] = [
    ("Never", 0),
    ("1 minute", 60),
    ("5 minutes", 300),
    ("15 minutes", 900),
    ("1 hour", 3600),
];
/// Five minutes, unless chosen.
pub const AFTER_DEFAULT: usize = 2;
/// What the lock and Settings say while no password is taken.
pub const TOO_MANY: &str = "Too many wrong passwords. Wait a while before the next.";
/// How often the time without use is looked at.
const EVERY: Duration = Duration::from_secs(15);

/// The lock: whether it's shut, and what's typed to open it.
#[derive(Default)]
pub struct Lock {
    pub locked: bool,
    pub typed: String,
    pub wrong: bool,
    pub reveal: bool,
    /// Wrong passwords since the last right one, here and in Settings.
    pub failures: u32,
    /// None is taken until the wait after too many is over.
    pub waiting: bool,
}

/// Takes no password for `left`, by the task.
fn wait(app: &mut App, left: Duration) -> Task<Message> {
    app.lock.waiting = true;
    crate::after(left, message(Event::Waited))
}

/// Whether `typed` is App Lock's password; a wrong one counts, and after
/// too many the next waits, by the task. They're counted on disk, beside the
/// lock's settings: starting BACKCORD again takes none away, and the windows
/// under one lock count together.
fn right(app: &mut App, typed: &str) -> (bool, Task<Message>) {
    if app.lock.waiting {
        return (false, Task::none());
    }
    crate::account_lock::read_again(app);
    let folder = crate::account_lock::folder(app);
    // Another window's wrong passwords, or those before this start.
    if let Some(left) = app_lock_file::wait_left(&folder) {
        return (false, wait(app, left));
    }
    let failures = app_lock_file::count_try(&folder, app.lock.failures);
    let prefs = &app.layout.prefs;
    let kept = prefs.app_lock_password_hash.as_deref().unwrap_or_default();
    if backcord_core::security::lock_matches(typed, kept) {
        app.lock.failures = 0;
        app_lock_file::forget_tries(&folder);
        return (true, Task::none());
    }
    app.lock.failures = failures;
    let waits = match app_lock_file::wait_after(failures) {
        Some(left) => wait(app, left),
        None => Task::none(),
    };
    (false, waits)
}

#[derive(Clone, Debug)]
pub enum Event {
    Typed(String),
    Reveal,
    Unlock,
    /// The timer: has it been long enough without use?
    Check,
    LockNow,
    /// The wait after too many wrong passwords is over.
    Waited,
    /// Settings' new password, typed and set, with the current one, which
    /// changing it and turning App Lock off ask for.
    NewPassword(String),
    CurrentPassword(String),
    SetPassword,
    TurnOff,
    /// An account's window: what the main one tells of its App Lock.
    Told(crate::account_lock::Told),
}

pub fn message(event: Event) -> Message {
    Message::AppLock(event)
}

/// Whether App Lock is on with a password, so it locks.
pub fn armed(prefs: &crate::layout::Prefs) -> bool {
    prefs.app_lock.unwrap_or(false) && prefs.app_lock_password_hash.is_some()
}

/// The time without use after which it locks, if any.
pub fn after(prefs: &crate::layout::Prefs) -> Option<Duration> {
    let index = prefs.app_lock_after.unwrap_or(AFTER_DEFAULT);
    AFTER
        .get(index)
        .map(|(_, seconds)| *seconds)
        .filter(|seconds| *seconds > 0)
        .map(Duration::from_secs)
}

/// Shuts the lock, focusing its field.
pub fn shut(app: &mut App) -> Task<Message> {
    if !armed(&app.layout.prefs) {
        return Task::none();
    }
    app.lock.locked = true;
    // Before the panels' windows close, which would leave a picture of them.
    crate::desktop::desktop().shut_curtain(true);
    app.lock.typed.clear();
    app.lock.wrong = false;
    app.lock.reveal = false;
    let voice = crate::voice_note::out_of_sight(app);
    // What only the window under it uses, or plays, isn't seen or heard
    // there: a camera being tried filmed on, and a mic test went on playing.
    crate::call::popups::close_popup(app);
    crate::call::camera_preview::close(app);
    {
        let mut cx = crate::ctx::cx!(app);
        if let Some(settings) = app.win.settings.get_mut() {
            settings.rest_devices(&mut cx);
        }
    }
    crate::call::stage::place_videos(app);
    crate::playback::rest(app);
    // The panels in windows of their own go, and come back with the rest.
    let panels = crate::panel_windows::lock(app);
    // Nor is what was open drawn going once it's unlocked, or kept till then.
    crate::widgets::ghost::forget();
    // Nor do the files of the GIFs searched for stay in memory under it.
    backcord_core::gif_files::forget();
    // Nor the translations reverted, which show nowhere.
    app.timeline.translations.forget_reverted();
    // Nor what's kept of the inbox, pins, searches and forums to show at once.
    app.client.app.forget_put_aside();
    // An Activity's question can't be read under the lock: it's refused.
    app.client
        .dispatch(backcord_core::application::Action::WithdrawActivity(None));
    // What told of messages, calls and friend requests before goes: it says
    // whose they are, and its buttons answer them. So do the cards in the
    // window.
    app.shell.notified.clear();
    app.shell.rung.clear();
    app.shell.invited = None;
    app.shell.notices.clear();
    if let Some(notifier) = &app.shell.notifier {
        notifier.clear();
    }
    // Nobody reads the open conversation under the lock: a chat window's
    // main one tells of its messages again.
    crate::chatwin::tell_main(app);
    let reads = app.reads();
    app.client
        .dispatch(backcord_core::application::Action::Reading(reads));
    // The taskbar's number goes with the lock, not at the next change.
    app.show_badge();
    // The wait after too many wrong passwords goes on through a new start.
    let left = app_lock_file::wait_left(&crate::account_lock::folder(app));
    let waits = match left {
        Some(left) if !app.lock.waiting => wait(app, left),
        _ => Task::none(),
    };
    Task::batch([voice, panels, waits, operation::focus(FIELD)])
}

/// Windows was locked, or the computer goes to sleep: it locks with them,
/// unless it was chosen to never lock by itself.
pub fn left(app: &mut App) -> Task<Message> {
    if app.lock.locked || after(&app.layout.prefs).is_none() {
        return Task::none();
    }
    update(app, Event::LockNow)
}

/// Opens the lock, once its password was written here, or in the window
/// this one goes by.
pub fn open(app: &mut App) -> Task<Message> {
    if !app.lock.locked {
        return Task::none();
    }
    app.lock = Lock::default();
    crate::desktop::desktop().shut_curtain(false);
    app.shell.notified.retain(|(room, _)| room != ROOM);
    if let Some(notifier) = &app.shell.notifier {
        notifier.read(ROOM);
    }
    // An invitation to speak that still stands was taken away as it shut.
    if let Some(invitation) = app.client.app.standing_invitation() {
        app.client.notify(invitation);
    }
    crate::away::LAST_USE.store(
        backcord_core::clock::now_ms(),
        std::sync::atomic::Ordering::Relaxed,
    );
    let reads = app.reads();
    app.client
        .dispatch(backcord_core::application::Action::Reading(reads));
    let panels = crate::panel_windows::unlock(app);
    Task::batch([app.sync(), panels, crate::composer::refocus(app)])
}

/// Whether `message` is let go while locked: what a person asks for that
/// isn't one of the lock's own controls. What the backend, the timers and
/// the windows tell passes.
pub fn refuses(message: &Message) -> bool {
    match message {
        Message::Bar(event) => !crate::window_bar::frames(event),
        Message::AppLock(event) => {
            matches!(
                event,
                Event::NewPassword(_)
                    | Event::CurrentPassword(_)
                    | Event::SetPassword
                    | Event::TurnOff
            )
        }
        Message::AlertExtras(event) => crate::alert_extras::asked(event),
        Message::Search(crate::search::Event::Focus { .. })
        | Message::Settings(
            crate::settings::Event::Reopen
            | crate::settings::Event::Billing(_)
            | crate::settings::Event::Backup(
                crate::settings::backup::Event::Apply
                | crate::settings::backup::Event::Ask(_)
                | crate::settings::backup::Event::PutBack,
            ),
        )
        | Message::Call(crate::call::Event::OpenCall)
        | Message::ChatWin(crate::chatwin::Event::Open(_))
        | Message::SystemTools(crate::system_tools::Event::Run(_))
        | Message::Shortcut(_)
        | Message::Switcher(_)
        | Message::OpenPicker(..)
        | Message::Menu(_)
        | Message::PersonMenu(..)
        | Message::PanelWindow(_)
        | Message::InPanel(..)
        | Message::Combos(_)
        | Message::FirstSteps(_)
        | Message::Link(..)
        | Message::Bell => true,
        _ => false,
    }
}

/// What the desktop heard, as it goes on while locked: a click on a
/// notification, the tray's Settings or a command only shows the window,
/// and nothing is answered, read, muted or joined.
pub fn heard(heard: crate::desktop::Heard) -> Option<crate::desktop::Heard> {
    use crate::desktop::{Heard, JUMP_LINK, ThumbarButton, TrayChoice, jump_choice};
    Some(match heard {
        Heard::Tray(TrayChoice::Settings | TrayChoice::Updates | TrayChoice::Status(_)) => {
            Heard::Tray(TrayChoice::Open)
        }
        Heard::Opened(_)
        | Heard::Replied { .. }
        | Heard::MarkRead(_)
        | Heard::MuteHour(_)
        | Heard::Call { .. }
        | Heard::FriendRequest { .. } => Heard::Opened(String::new()),
        Heard::Launched {
            link: Some(link),
            token,
        } => {
            // The taskbar's menu passes here again, by its choice.
            let jump = link
                .strip_prefix(JUMP_LINK)
                .is_some_and(|choice| jump_choice(choice).is_some());
            let command = !jump && crate::system_tools::is_action(&link);
            Heard::Launched {
                token,
                link: (!command).then_some(link),
            }
        }
        Heard::Drag(_) | Heard::Thumbar(ThumbarButton::Camera) => return None,
        other => other,
    })
}

/// Whether a keybind runs while locked: muting, deafening, leaving the
/// call, the window to the front, and with `live`, ending the stream.
pub fn keybind(action: backcord_core::keybinds::Action, live: bool) -> bool {
    use backcord_core::keybinds::Action;
    match action {
        Action::ToggleMute
        | Action::ToggleDeafen
        | Action::DisconnectVoice
        | Action::ShowWindow => true,
        Action::ToggleGoLive => live,
        _ => false,
    }
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Typed(typed) => {
            app.lock.typed = typed;
            app.lock.wrong = false;
            Task::none()
        }
        Event::Reveal => {
            app.lock.reveal = !app.lock.reveal;
            Task::none()
        }
        Event::Unlock => {
            if app.lock.waiting || app.lock.typed.is_empty() {
                return Task::none();
            }
            let typed = std::mem::take(&mut app.lock.typed);
            let (right, wait) = right(app, &typed);
            if right {
                // The chat windows and the other accounts' open with it.
                crate::chatwin::tell_unlocked();
                crate::account_lock::tell(app, crate::account_lock::Told::Unlock);
                return open(app);
            }
            app.lock.wrong = true;
            Task::batch([wait, operation::focus(FIELD)])
        }
        Event::Waited => {
            app.lock.waiting = false;
            app.lock.wrong = false;
            Task::none()
        }
        Event::Check => {
            let Some(after) = after(&app.layout.prefs) else {
                return Task::none();
            };
            if app.lock.locked || quiet() < after {
                return Task::none();
            }
            // A window in use locks once it's been quiet itself.
            crate::chatwin::tell_locked(&app.layout.prefs, true);
            crate::account_lock::tell(app, crate::account_lock::Told::Idle);
            shut(app)
        }
        Event::LockNow => {
            if armed(&app.layout.prefs) {
                crate::chatwin::tell_locked(&app.layout.prefs, false);
                crate::account_lock::tell(app, crate::account_lock::Told::Lock);
            }
            shut(app)
        }
        Event::NewPassword(typed) => {
            if let Some(settings) = app.win.settings.get_mut() {
                settings.lock_password = typed;
            }
            Task::none()
        }
        Event::CurrentPassword(typed) => {
            if let Some(settings) = app.win.settings.get_mut() {
                settings.lock_current = typed;
                settings.lock_refused = false;
            }
            Task::none()
        }
        Event::SetPassword => {
            let long = app
                .win
                .settings
                .get()
                .is_some_and(|settings| settings.lock_password.chars().count() >= SHORTEST);
            if !long {
                return Task::none();
            }
            let (known, wait) = current(app);
            if !known {
                return wait;
            }
            let Some(settings) = app.win.settings.get_mut() else {
                return Task::none();
            };
            let Some(hash) = backcord_core::security::lock_hash(&settings.lock_password) else {
                return Task::none();
            };
            settings.lock_password.clear();
            // At once: another account's window may read it as it starts.
            crate::layout::store_now(app.client.root(), "app_lock_password_hash", &hash);
            app.layout.prefs.app_lock_password_hash = Some(hash);
            if crate::account_lock::make_own() {
                crate::layout::store_now(app.client.root(), "app_lock", true);
                if let Some(after) = app.layout.prefs.app_lock_after {
                    crate::layout::store(app.client.root(), "app_lock_after", after);
                }
            }
            crate::layout::keep_lock(app.client.root());
            Task::none()
        }
        // The main window's is turned off there.
        Event::TurnOff if crate::account_lock::borrows() => Task::none(),
        Event::TurnOff => {
            let (known, wait) = current(app);
            if known {
                app.layout.prefs.app_lock = Some(false);
                crate::layout::store(app.client.root(), "app_lock", false);
                crate::layout::keep_lock(app.client.root());
            }
            wait
        }
        Event::Told(told) => crate::account_lock::hear(app, told),
    }
}

/// Whether Settings' field has the current password, or there's none yet;
/// else it says so there. The field is emptied once it was right.
fn current(app: &mut App) -> (bool, Task<Message>) {
    if app.layout.prefs.app_lock_password_hash.is_none() {
        return (true, Task::none());
    }
    let Some(settings) = app.win.settings.get_mut() else {
        return (false, Task::none());
    };
    let typed = std::mem::take(&mut settings.lock_current);
    // Not written yet: asked for, and no wrong try.
    let (known, wait) = if typed.is_empty() {
        (false, operation::focus(CURRENT_FIELD))
    } else {
        right(app, &typed)
    };
    if let Some(settings) = app.win.settings.get_mut() {
        settings.lock_refused = !known;
    }
    (known, wait)
}

/// How long nobody has used the window.
fn quiet() -> Duration {
    Duration::from_millis(
        backcord_core::clock::now_ms()
            .saturating_sub(crate::away::LAST_USE.load(std::sync::atomic::Ordering::Relaxed)),
    )
}

/// The timer that locks after the time without use, while it may. It tells
/// the window only once that has passed.
pub fn subscription(app: &App) -> Option<Subscription<Message>> {
    let after =
        after(&app.layout.prefs).filter(|_| armed(&app.layout.prefs) && !app.lock.locked)?;
    Some(
        iced::time::every(EVERY)
            .with(after)
            .filter_map(|(after, _)| (quiet() >= after).then_some(message(Event::Check))),
    )
}

/// A notification while locked: that a message or a call came, and nothing
/// of it, whose it is included.
pub fn hidden(alert: backcord_core::chat::Alert) -> backcord_core::chat::Alert {
    backcord_core::chat::Alert {
        room: ROOM.to_owned(),
        title: "BACKCORD".into(),
        body: if alert.call {
            tr("Incoming call")
        } else {
            tr("New message")
        }
        .to_owned(),
        picture: None,
        friend: None,
        ..alert
    }
}

/// The lock over the whole window: the padlock, what opens it, the password
/// field with Show, what went wrong, and Unlock.
pub fn view(app: &App) -> Element<'_, Message> {
    let theme = &app.theme;
    let look = app.ctx().look;
    let (eye, eye_label) = if app.lock.reveal {
        (Icon::EyeOff, tr("Hide"))
    } else {
        (Icon::Eye, tr("Show"))
    };
    let mut card = column![
        look.glyph(Icon::Lock, 48, theme.text),
        text(tr("BACKCORD is locked"))
            .size(24)
            .font(BOLD)
            .color(theme.text),
        text(tr(crate::account_lock::whose(app).words()))
            .size(14)
            .color(theme.secondary)
            .width(Length::Fill)
            .align_x(Alignment::Center),
        row![
            form::field(theme, FIELD, tr("Password"), &app.lock.typed)
                .secure(!app.lock.reveal)
                .padding([10.0, 12.0])
                .on_input(|typed| message(Event::Typed(typed)))
                .on_submit(message(Event::Unlock)),
            look.icon_button(eye, eye_label, message(Event::Reveal))
                .size(40.0, 20),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ]
    .spacing(16)
    .align_x(Alignment::Center)
    .width(Length::Fixed(360.0));
    if app.lock.waiting {
        card = card.push(form::error(theme, tr(TOO_MANY)));
    } else if app.lock.wrong {
        card = card.push(form::error(theme, tr("Wrong password.")));
    }
    card = card.push(action(
        theme,
        tr("Unlock"),
        Kind::Primary,
        (!app.lock.typed.is_empty() && !app.lock.waiting).then(|| message(Event::Unlock)),
    ));
    container(
        column![
            Space::new().height(Length::Fill),
            card,
            Space::new().height(Length::Fill)
        ]
        .align_x(Alignment::Center),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .center_x(Length::Fill)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::{Heard, ThumbarButton, TrayChoice};

    /// Locked, a notification's buttons, the tray's Settings and a command
    /// only show the window; the call's own go on.
    #[test]
    fn what_comes_from_outside_the_window_only_shows_it() {
        let shows =
            |asked: Heard| matches!(heard(asked), Some(Heard::Opened(room)) if room.is_empty());
        assert!(shows(Heard::Opened("riley".into())));
        assert!(shows(Heard::MarkRead("riley".into())));
        assert!(shows(Heard::MuteHour("riley".into())));
        assert!(shows(Heard::Replied {
            room: "riley".into(),
            text: "Yes".into(),
        }));
        assert!(shows(Heard::Call {
            room: "riley".into(),
            answer: true,
        }));
        assert!(shows(Heard::FriendRequest {
            user: "7".into(),
            accept: true,
        }));
        assert!(matches!(
            heard(Heard::Tray(TrayChoice::Settings)),
            Some(Heard::Tray(TrayChoice::Open))
        ));
        assert!(heard(Heard::Thumbar(ThumbarButton::Camera)).is_none());
        for kept in [TrayChoice::Mute, TrayChoice::Deafen, TrayChoice::Disconnect] {
            assert!(matches!(heard(Heard::Tray(kept)), Some(Heard::Tray(same)) if same == kept));
        }
    }
}
