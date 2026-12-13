//! App Lock, in Settings › Security: with a password set, BACKCORD starts
//! locked, and locks again after the time without use chosen, or at once
//! from Lock Now. Locked, the window shows only the lock and its password
//! field, and notifications say only that a message came. The password is
//! kept salted and hashed (`layout.json`'s `app_lock_password_hash`), never itself.

use std::time::Duration;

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

pub const FIELD: &str = "app-lock-password";
pub const NEW_FIELD: &str = "app-lock-new-password";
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
/// How often the time without use is looked at.
const EVERY: Duration = Duration::from_secs(15);

/// The lock: whether it's shut, and what's typed to open it.
#[derive(Default)]
pub struct Lock {
    pub locked: bool,
    pub typed: String,
    pub wrong: bool,
    pub reveal: bool,
}

#[derive(Clone, Debug)]
pub enum Event {
    Typed(String),
    Reveal,
    Unlock,
    /// The timer: has it been long enough without use?
    Check,
    LockNow,
    /// Settings' new password, typed and set.
    NewPassword(String),
    SetPassword,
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
    app.lock.typed.clear();
    app.lock.wrong = false;
    app.lock.reveal = false;
    operation::focus(FIELD)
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
            let kept = app
                .layout
                .prefs
                .app_lock_password_hash
                .clone()
                .unwrap_or_default();
            if backcord_core::security::lock_matches(&app.lock.typed, &kept) {
                app.lock.locked = false;
                app.lock.typed.clear();
                crate::away::LAST_USE.store(
                    backcord_core::clock::now_ms(),
                    std::sync::atomic::Ordering::Relaxed,
                );
                return Task::batch([app.sync(), crate::composer::refocus(app)]);
            }
            app.lock.wrong = true;
            app.lock.typed.clear();
            operation::focus(FIELD)
        }
        Event::Check => {
            let Some(after) = after(&app.layout.prefs) else {
                return Task::none();
            };
            let quiet =
                Duration::from_millis(backcord_core::clock::now_ms().saturating_sub(
                    crate::away::LAST_USE.load(std::sync::atomic::Ordering::Relaxed),
                ));
            if app.lock.locked || quiet < after {
                return Task::none();
            }
            shut(app)
        }
        Event::LockNow => shut(app),
        Event::NewPassword(typed) => {
            if let Some(settings) = app.win.settings.get_mut() {
                settings.lock_password = typed;
            }
            Task::none()
        }
        Event::SetPassword => {
            let Some(settings) = app.win.settings.get_mut() else {
                return Task::none();
            };
            if settings.lock_password.chars().count() < SHORTEST {
                return Task::none();
            }
            let Some(hash) = backcord_core::security::lock_hash(&settings.lock_password) else {
                return Task::none();
            };
            settings.lock_password.clear();
            crate::layout::store(app.client.root(), "app_lock_password_hash", &hash);
            app.layout.prefs.app_lock_password_hash = Some(hash);
            Task::none()
        }
    }
}

/// The timer that locks after the time without use, while it may.
pub fn subscription(app: &App) -> Option<Subscription<Message>> {
    (armed(&app.layout.prefs) && !app.lock.locked && after(&app.layout.prefs).is_some())
        .then(|| iced::time::every(EVERY).map(|_| message(Event::Check)))
}

/// A notification while locked: that a message came, and nothing of it.
pub fn hidden(alert: backcord_core::chat::Alert) -> backcord_core::chat::Alert {
    backcord_core::chat::Alert {
        title: "BACKCORD".into(),
        body: tr("New message").to_owned(),
        picture: None,
        ..alert
    }
}

/// The lock over the whole window: the padlock, its words, the password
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
        text(tr("Write your App Lock password to open it."))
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
    if app.lock.wrong {
        card = card.push(form::error(theme, tr("Wrong password.")));
    }
    card = card.push(action(
        theme,
        tr("Unlock"),
        Kind::Primary,
        (!app.lock.typed.is_empty()).then(|| message(Event::Unlock)),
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
