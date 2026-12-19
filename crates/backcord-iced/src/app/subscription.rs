//! What the window listens to besides its widgets: keys nothing took,
//! fonts the shaper wants, the window's size, timers, the test display.

use std::time::Duration;

use iced::{
    Subscription,
    keyboard::{self, key},
};

use crate::{control_file, fonts};

use super::{App, Message};

impl App {
    /// Keys nothing in the window took, fonts the shaper wants, and the
    /// test display's commands.
    pub fn subscription(&self) -> Subscription<Message> {
        let keys = keyboard::listen().filter_map(|event| match event {
            keyboard::Event::KeyPressed {
                key,
                modifiers,
                physical_key,
                text,
                ..
            } => Some(Message::Pressed(
                key,
                modifiers,
                physical_key,
                text.map(|text| text.to_string()),
            )),
            keyboard::Event::ModifiersChanged(modifiers) => Some(Message::Modifiers(modifiers)),
            _ => None,
        });
        let fonts = Subscription::run(fonts::wakes).map(|()| Message::FontsLoaded);
        let drops = iced::event::listen_with(|event, _, _| match event {
            iced::Event::Window(event) => crate::uploads::drops(&event),
            _ => None,
        });
        // What the overlays are placed by: the window's size as it is,
        // not as it was asked for.
        let sizes = iced::event::listen_with(|event, _, id| match event {
            iced::Event::Window(
                iced::window::Event::Resized(size) | iced::window::Event::Opened { size, .. },
            ) => Some(Message::Shell(crate::shell::Event::ResizedIn(id, size))),
            _ => None,
        });
        // Ctrl with + or - zooms wherever the keys are.
        let zooms = iced::event::listen_with(|event, _, _| match event {
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                physical_key,
                modifiers,
                ..
            }) if modifiers.control() && !modifiers.alt() => {
                Some(Message::Shell(crate::shell::Event::Zoom(key, physical_key)))
            }
            _ => None,
        });
        let mut subscriptions = vec![
            keys,
            fonts,
            drops,
            sizes,
            zooms,
            crate::window_bar::history_keys(),
            Self::shell_subscription(),
            crate::devtools::subscription(self),
            crate::tts_panel::subscription(self),
            crate::call::new_device::subscription(),
        ];
        // The title bar pressed: the pointer anywhere may move the window.
        if self.bar_drag.armed.is_some() {
            subscriptions.push(crate::window_bar::drag_subscription());
        }
        // Message Logger's log, read again as it changes while it shows.
        subscriptions.extend(crate::message_log::subscription(self));
        // Backy Scanner's history, read again as it changes while it shows.
        subscriptions.extend(crate::backy::subscription(self));
        // Stalking's notices, told while someone is stalked.
        subscriptions.extend(crate::backy::stalking_subscription(self));
        // Hardening's log, its permissions' countdowns and refused links.
        subscriptions.extend(crate::hardening::subscription(self));
        // A server held on the rail follows the pointer anywhere.
        if self.rail.drag.is_some() {
            subscriptions.push(crate::rail::drag_subscription());
        }
        // Anything picked: a click elsewhere lets it go.
        if crate::rail::anything_picked(self) {
            subscriptions.push(crate::rail::elsewhere_subscription());
        }
        // A look at the releases every six hours while the check is on.
        if self.layout.prefs.checks_updates() {
            subscriptions.push(
                iced::time::every(crate::updates::EVERY)
                    .map(|_| Message::Updates(crate::updates::Event::Due)),
            );
        }
        // With the window closed to the tray, nothing shows.
        let shown = self.shell.window.is_some();
        // The Dynamic Island follows the Spotify on this PC while it's on
        // and the window shows; System Media Controls follows it too,
        // without the Island (`mq5.rs`).
        let island = self.layout.prefs.island == Some(true) && shown;
        let media = crate::mq5::media(&self.layout.prefs);
        backcord_core::mq5_mpris::set_on(media);
        backcord_core::local_media::watch(island || media);
        // The title bar's performance readout reads each second while the
        // window shows; it redraws itself (`window_bar.rs`).
        let perf =
            self.layout.prefs.perf_bar != Some(false) && shown && backcord_core::perf::SUPPORTED;
        backcord_core::perf::watch(perf);
        if each_second(island, perf, backcord_core::perf::now().is_some()) {
            subscriptions.push(
                iced::time::every(Duration::from_secs(1))
                    .map(|_| Message::Island(crate::island::Event::Tick)),
            );
        }
        // Fake Typing: "typing…" in the open channel, again and again.
        if self.layout.prefs.fake_typing.unwrap_or(false) {
            subscriptions.push(
                iced::time::every(Duration::from_secs(8))
                    .map(|_| Message::Settings(crate::settings::Event::FakeTypingTick)),
            );
        }
        // Auto Theme Switcher: the day's or the night's theme, as the clock
        // says.
        if crate::settings::Tweak::AutoTheme.on(&self.layout.prefs) {
            subscriptions
                .push(iced::time::every(Duration::from_secs(30)).map(|_| Message::AutoTheme));
        }
        // An era theme's wallpaper being made: the window again now and then
        // until it's there.
        if crate::theme_kits::waiting(self) {
            subscriptions
                .push(iced::time::every(Duration::from_millis(100)).map(|_| Message::Nothing));
        }
        // The status plug-ins' clock, while one needs it.
        if let Some(tick) = crate::status_plugins::subscription(self) {
            subscriptions.push(tick);
        }
        // The voice plug-ins' clock, while a call needs it.
        if let Some(tick) = crate::mp4_voice::subscription(self) {
            subscriptions.push(tick);
        }
        // Custom Icons' moving pictures play.
        if let Some(tick) = crate::icon_skins::subscription(self) {
            subscriptions.push(tick);
        }
        // Custom plug-ins' notifications, while one runs.
        if backcord_core::plugins::running() {
            subscriptions.push(iced::time::every(Duration::from_secs(1)).map(|_| Message::Plugins));
        }
        if crate::updates::updates_installing(self) {
            subscriptions.push(iced::time::every(Duration::from_millis(200)).map(|_| {
                Message::Shell(crate::shell::Event::Heard(crate::desktop::Heard::Updates))
            }));
        }
        // Ctrl+R starts BACKCORD again, as it reloads Discord's client,
        // while the window is in front, which is what hears the keys.
        subscriptions.push(iced::event::listen_with(|event, _, _| match event {
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                physical_key,
                modifiers,
                repeat: false,
                ..
            }) if modifiers.control()
                && !modifiers.alt()
                && !modifiers.shift()
                && is_letter(&key, physical_key, "r", key::Code::KeyR) =>
            {
                Some(Message::Shell(crate::shell::Event::Restart))
            }
            _ => None,
        }));
        // Ctrl+K opens the quick switcher wherever the keys are, Ctrl+F
        // or Ctrl+Shift+F goes to the conversation's search, as Discord's
        // binds are: Ctrl+F fills in a server channel's `in:` first, and
        // Ctrl+Shift+Alt+V shows the call this account is in. Ctrl+Shift+K
        // opens the command palette. Ctrl+T,
        // Ctrl+W, Ctrl+Shift+P and Ctrl+Tab are the channel tabs'.
        if crate::signin::workspace(self) {
            subscriptions.push(iced::event::listen_with(|event, _, _| match event {
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key,
                    physical_key,
                    modifiers,
                    repeat: false,
                    ..
                }) if modifiers.control()
                    && modifiers.alt()
                    && modifiers.shift()
                    && is_letter(&key, physical_key, "v", key::Code::KeyV) =>
                {
                    // Discord's Jump to Current Call.
                    Some(Message::Call(crate::call::Event::OpenCall))
                }
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key,
                    physical_key,
                    modifiers,
                    repeat: false,
                    ..
                }) if modifiers.control() && !modifiers.alt() => {
                    // Channel tabs' keys, as Discord binds them.
                    let tabs = |event| Some(Message::Bar(crate::window_bar::Event::Tabs(event)));
                    if is_letter(&key, physical_key, "k", key::Code::KeyK) {
                        Some(Message::Switcher(if modifiers.shift() {
                            // The command palette.
                            crate::switcher::Event::Commands
                        } else {
                            crate::switcher::Event::Toggle
                        }))
                    } else if is_letter(&key, physical_key, "t", key::Code::KeyT)
                        && !modifiers.shift()
                    {
                        tabs(crate::tabs::Event::NewFromCurrent)
                    } else if is_letter(&key, physical_key, "w", key::Code::KeyW)
                        && !modifiers.shift()
                    {
                        tabs(crate::tabs::Event::CloseActive)
                    } else if is_letter(&key, physical_key, "p", key::Code::KeyP)
                        && modifiers.shift()
                    {
                        tabs(crate::tabs::Event::TogglePinActive)
                    } else if key == keyboard::Key::Named(key::Named::Tab) {
                        tabs(crate::tabs::Event::Cycle(!modifiers.shift()))
                    } else if is_letter(&key, physical_key, "f", key::Code::KeyF) {
                        Some(Message::Search(crate::search::Event::Focus {
                            channel: !modifiers.shift(),
                        }))
                    } else {
                        None
                    }
                }
                _ => None,
            }));
        }
        // A dialog's field keeps Escape to itself, only letting go of the
        // keys: while a dialog with one is open, Escape closes the dialog.
        if self.field_keeps_escape() {
            subscriptions.push(iced::event::listen_with(|event, status, _| match event {
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key: key @ keyboard::Key::Named(key::Named::Escape),
                    modifiers,
                    ..
                }) if status == iced::event::Status::Captured => Some(Message::Key(key, modifiers)),
                _ => None,
            }));
        }
        // Themes: Tab and Shift+Tab go from field to field (each slider's
        // value, a colour's code), which iced's widgets don't do themselves;
        // the preview of what's changed goes a beat after it last changed.
        let themes = self
            .win
            .settings
            .get()
            .filter(|settings| settings.section() == crate::settings::Section::Appearance);
        if themes.is_some_and(|settings| settings.glimpse.is_some()) {
            subscriptions.push(
                iced::time::every(Duration::from_millis(250))
                    .map(|_| crate::settings::theme_linger()),
            );
        }
        // The mic test: why it hears nothing, for Visit Windows settings.
        if self
            .win
            .settings
            .get()
            .is_some_and(crate::settings::mic_testing)
        {
            subscriptions.push(
                iced::time::every(Duration::from_millis(500))
                    .map(|_| crate::settings::silence_beat()),
            );
        }
        if themes.is_some() {
            subscriptions.push(iced::event::listen_with(|event, _, _| match event {
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key: keyboard::Key::Named(key::Named::Tab),
                    modifiers,
                    ..
                }) if !modifiers.control() && !modifiers.alt() => {
                    Some(crate::settings::theme_focus(!modifiers.shift()))
                }
                _ => None,
            }));
        }
        // Settings: the push-to-talk key while it's recorded.
        if self.recording_keybind() {
            subscriptions.push(crate::settings::keybinds::record_keys());
        }
        // The connection's details, copied out each second while they or
        // the signal's tooltip show; the call's clock moves by itself.
        if shown && self.call.since.is_some() && crate::call::details::link_shown(self) {
            subscriptions.push(
                iced::time::every(Duration::from_secs(1))
                    .map(|_| Message::Call(crate::call::Event::Second)),
            );
        }
        // The call full screen's controls, while they show: they go once
        // the pointer has been still a while.
        if shown && crate::call::stage::controls_resting(self) {
            subscriptions.push(
                iced::time::every(crate::call::stage::REST_BEAT)
                    .map(|_| Message::Call(crate::call::Event::Rest)),
            );
        }
        subscriptions.extend(crate::arrange::arrange_subscription(self));
        subscriptions.extend(crate::uploads::follow_subscription(self));
        // A host's prompt for their event comes when its time is near.
        if shown
            && let Some(server) = &self.sidebar.header.server
            && crate::sidebar::awaits_prompt(&self.client.app, server)
        {
            subscriptions.push(
                iced::time::every(Duration::from_secs(30))
                    .map(|_| Message::Side(crate::sidebar::Event::PromptTick)),
            );
        }
        // A reminder notifies as it comes due: a look every few seconds
        // while one is still to come.
        if self.client.state().reminders_ahead() {
            subscriptions.push(
                iced::time::every(Duration::from_secs(10))
                    .map(|_| Message::Dialog(crate::dialogs::Event::RemindersDue)),
            );
        }
        // A slowmode's countdown, or Send Queue's, a second at a time while
        // one runs.
        if !self.composer.slow_until.is_empty()
            || crate::composer::queued_in(&self.client.state().messages).is_some()
        {
            subscriptions.push(
                iced::time::every(std::time::Duration::from_secs(1))
                    .map(|_| Message::Write(crate::composer::Event::SlowTick)),
            );
        }
        subscriptions.extend(crate::voice_note::subscription(self));
        subscriptions.extend(crate::sendguard::subscription(self));
        subscriptions.extend(crate::mp1::subscription(self));
        subscriptions.extend(crate::questify::subscription(self));
        subscriptions.push(crate::away::away_subscription(self));
        subscriptions.extend(crate::app_lock::subscription(self));
        subscriptions.extend(crate::status_cycler::subscription(self));
        subscriptions.extend(crate::risky_tick::subscription(self));
        subscriptions.extend(crate::auto_purge::subscription(self));
        subscriptions.extend(crate::composing::subscriptions(self));
        subscriptions.push(crate::keybinds::window_talk_keys());
        if self.call.grab.is_some() {
            subscriptions.push(iced::event::listen_with(|event, _, _| match event {
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                    Some(Message::Call(crate::call::Event::DragTo(position)))
                }
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )) => Some(Message::Call(crate::call::Event::Drop)),
                _ => None,
            }));
        }
        // Calendar's clock and Socket's listener, while they're on.
        subscriptions.extend(crate::settings::tool_plugins::subscriptions(
            &self.layout.prefs,
        ));
        subscriptions.extend(crate::mp6::subscriptions(self));
        subscriptions.extend(crate::mq2::subscriptions(self));
        subscriptions.extend(crate::mq4::subscriptions(self));
        subscriptions.extend(crate::mq5::subscriptions(self));
        subscriptions.extend(crate::mq9::subscriptions(self));
        subscriptions.extend(crate::mq10::subscriptions(self));
        subscriptions.extend(crate::mq11::subscriptions(self));
        subscriptions.extend(crate::mr1::subscriptions(self));
        subscriptions.extend(crate::mr3::subscriptions(self));
        subscriptions.extend(crate::mr5::subscriptions(self));
        subscriptions.extend(crate::mr4::subscriptions(self));
        if let Some(path) = control_file::path() {
            subscriptions.push(
                Subscription::run_with(path, |path| control_file::commands(path.clone()))
                    .map(Message::Control),
            );
        }
        Subscription::batch(subscriptions)
    }
}

/// Whether the window looks again each second for the Dynamic Island,
/// shown, or for the performance readout, `perf`, until its first reading
/// is there: after that the readout redraws itself with no message, so
/// the window isn't built again each second for it.
fn each_second(island: bool, perf: bool, read: bool) -> bool {
    island || (perf && !read)
}

/// The key of a shortcut's letter, `letter` in lower case: that letter in
/// the keyboard's layout, or in a layout without Latin letters (Cyrillic,
/// Greek, Thai), the key in its place, `code`.
fn is_letter(key: &keyboard::Key, physical: key::Physical, letter: &str, code: key::Code) -> bool {
    match key {
        keyboard::Key::Character(text)
            if text.chars().all(|letter| letter.is_ascii_alphabetic()) =>
        {
            text.eq_ignore_ascii_case(letter)
        }
        _ => physical == key::Physical::Code(code),
    }
}

#[cfg(test)]
mod tests {
    use iced::keyboard::{Key, key};

    use super::{each_second, is_letter};

    #[test]
    fn the_second_tick_runs_for_the_island_and_until_the_readouts_first_reading() {
        assert!(!each_second(false, false, false), "nothing on: no tick");
        assert!(each_second(true, false, false), "the island");
        assert!(
            each_second(true, true, true),
            "the island, with the readout"
        );
        assert!(
            each_second(false, true, false),
            "the readout's first reading"
        );
        assert!(
            !each_second(false, true, true),
            "the readout reading: it redraws itself"
        );
    }

    #[test]
    fn a_shortcuts_letter_is_the_key_in_its_place_where_the_layout_has_no_latin_letters() {
        let is_k = |key: &Key, physical| is_letter(key, physical, "k", key::Code::KeyK);
        let k = key::Physical::Code(key::Code::KeyK);
        let r = key::Physical::Code(key::Code::KeyR);
        assert!(is_k(&Key::Character("k".into()), k));
        assert!(is_k(&Key::Character("K".into()), k), "with Shift");
        // Dvorak's K is where QWERTY's V is.
        assert!(is_k(
            &Key::Character("k".into()),
            key::Physical::Code(key::Code::KeyV)
        ));
        assert!(!is_k(&Key::Character("t".into()), k), "Dvorak's T, on K");
        assert!(is_k(&Key::Character("л".into()), k), "a Russian layout");
        assert!(
            !is_k(&Key::Character("к".into()), r),
            "its own K isn't K's key"
        );
        let f = key::Physical::Code(key::Code::KeyF);
        assert!(is_letter(
            &Key::Character("а".into()),
            f,
            "f",
            key::Code::KeyF
        ));
        assert!(!is_letter(
            &Key::Character("k".into()),
            k,
            "f",
            key::Code::KeyF
        ));
    }
}
