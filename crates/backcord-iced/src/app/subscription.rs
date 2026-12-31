//! What the window listens to besides its widgets: keys nothing took,
//! fonts the shaper wants, the window's size, timers, the test display.

use std::time::Duration;

use backcord_core::{local_media, plugins};
use iced::{
    Subscription,
    futures::{Stream, stream},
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
                repeat,
                ..
            } if !(repeat && (modifies(&key) || crate::shortcuts::once(&key))) => {
                Some(Message::Pressed(
                    key,
                    modifiers,
                    physical_key,
                    text.map(|text| text.to_string()),
                ))
            }
            keyboard::Event::ModifiersChanged(modifiers) => Some(Message::Modifiers(modifiers)),
            _ => None,
        });
        let fonts = Subscription::batch([
            Subscription::run(fonts::wakes),
            Subscription::run(fonts::unfinished),
            Subscription::run(fonts::settled),
        ])
        .map(|()| Message::FontsLoaded);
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
            sizes,
            Self::shell_subscription(),
            crate::call::new_device::subscription(),
        ];
        // While a keybind is recorded, its keys do nothing else.
        let shortcuts = self.hears_shortcuts();
        if shortcuts {
            subscriptions.push(zooms);
        }
        // The first frame, for the log's `startup:` line: listened for only
        // until it's drawn, and it sends no message.
        if self.shell.window.is_some() && !backcord_core::backcord_discord::startup::drew() {
            subscriptions.push(iced::window::frames().filter_map(|_| {
                backcord_core::backcord_discord::startup::first_frame();
                None
            }));
        }
        // App Lock: no shortcut, and no file dropped, reaches what it hides.
        let locked = self.lock.locked;
        if !locked {
            subscriptions.push(drops);
            if shortcuts {
                subscriptions.extend([
                    crate::window_bar::history_keys(),
                    crate::devtools::subscription(self),
                    crate::tts_panel::subscription(self),
                ]);
            }
        }
        // The title bar pressed: the pointer anywhere may move the window.
        if self.bar_drag.armed.is_some() {
            subscriptions.push(crate::window_bar::drag_subscription());
        }
        // Where the memory is, for the log while its debug lines are on.
        subscriptions.extend(crate::memory_table::subscription());
        // And for Settings' Performance while it shows.
        subscriptions.extend(crate::memory_table::page_subscription(self));
        // How the account was left muted and deafened in a chat window.
        subscriptions.extend(crate::chatwin::subscription());
        // App Lock in the main window, for an account's window.
        subscriptions.extend(crate::account_lock::subscription(self));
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
        // An update waiting for a chat window's call: nothing else tells this
        // window that it ended (`App::settle` looks).
        if self.update_waits && !self.client.state().voice.active() {
            subscriptions.push(iced::time::every(Duration::from_secs(2)).map(|_| Message::Nothing));
        }
        // With the window closed to the tray, nothing shows.
        let shown = self.window_shows();
        // The Dynamic Island follows the Spotify on this PC while it's on
        // and the window shows; System Media Controls follows it too,
        // without the Island (`inspect_tools.rs`).
        let island = self.layout.prefs.island == Some(true) && shown;
        let media = crate::inspect_tools::media(&self.layout.prefs);
        backcord_core::mpris::set_on(media);
        local_media::watch(island || media);
        // The title bar's performance readout reads each second while the
        // window is in front, and seldom while it only shows; what it reads
        // has it drawn again (`window_bar::follow_readings`).
        let perf = shown && backcord_core::perf::SUPPORTED && crate::window_bar::has_readout(self);
        backcord_core::perf::set_slow(!self.shell.focused);
        backcord_core::perf::watch(perf);
        // The window is built again as another song plays, or it stops.
        if island {
            subscriptions.push(
                Subscription::run(played).map(|()| Message::Island(crate::island::Event::Tick)),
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
        // says. It wakes the window only once the other is due.
        if let Some(due) =
            crate::settings::auto_theme_due(&self.layout.prefs, self.themes.chosen_id())
        {
            subscriptions.push(
                iced::time::every(Duration::from_secs(30))
                    .with(due)
                    .filter_map(|((from, to), _)| {
                        let now = backcord_core::clock::local_minute();
                        crate::settings::within_minutes(from, to, now).then_some(Message::AutoTheme)
                    }),
            );
        }
        // Its seasonal looks: only with one on, and the window is woken only
        // once another day has begun.
        if let Some(seen) = crate::seasons::waits(&self.layout.prefs) {
            subscriptions.push(
                iced::time::every(Duration::from_secs(600))
                    .with(seen)
                    .filter_map(|(seen, _)| {
                        crate::seasons::turned(seen).then_some(Message::AutoTheme)
                    }),
            );
        }
        // An era theme's wallpaper being made: the window again once it's
        // there.
        if crate::theme_kits::waiting(self) {
            subscriptions
                .push(Subscription::run(crate::theme_kits::made).map(|()| Message::Nothing));
        }
        // Animated Background's Follow the music: drawn again as music begins.
        let music = crate::shader_background::listens(self);
        backcord_core::music_level::set_on(music);
        if music {
            subscriptions.push(
                Subscription::run(crate::shader_background::began).map(|()| Message::Nothing),
            );
        }
        // A camera opening for its preview: the window again once it films
        // or says why it can't.
        let previewing = self
            .call
            .camera_preview
            .as_ref()
            .is_some_and(crate::call::camera_preview::CameraPreview::opening);
        let trying = self
            .win
            .settings
            .get()
            .is_some_and(crate::settings::camera_opening);
        if previewing || trying {
            subscriptions.push(Subscription::run(cameras_settled).map(|()| Message::Nothing));
        }
        // The status plug-ins' clock, while one needs it.
        if let Some(tick) = crate::status_plugins::subscription(self) {
            subscriptions.push(tick);
        }
        // Streamer Mode's look for OBS and XSplit, where asked for.
        if let Some(looks) = crate::stream_proof::subscription(self) {
            subscriptions.push(looks);
        }
        // The games running, while one may have settings of its own.
        if let Some(games) = crate::game_rules::subscription(self) {
            subscriptions.push(games);
        }
        // The voice plug-ins' clock, while a call needs it.
        if let Some(tick) = crate::call_rules::subscription(self) {
            subscriptions.push(tick);
        }
        // Call Summary's card, while it shows.
        if let Some(over) = crate::call_summary::subscription(self) {
            subscriptions.push(over);
        }
        // Custom plug-ins' notifications, while one runs: the window is woken
        // as one comes, and each second while Settings, which lists the
        // plug-ins and their console, shows.
        if plugins::running() {
            subscriptions.push(if shown && self.win.settings.is_open() {
                iced::time::every(Duration::from_secs(1)).map(|_| Message::Plugins)
            } else {
                Subscription::run(alerts).map(|()| Message::Plugins)
            });
        }
        // How far a download got changes all the while, and nothing tells of
        // it: read a few times a second, while Settings, which show it, are
        // open and the window shows. That it's ready is told by itself.
        if shown && crate::updates::updates_installing(self) {
            subscriptions.push(iced::time::every(Duration::from_millis(200)).map(|_| {
                Message::Shell(crate::shell::Event::Heard(crate::desktop::Heard::Updates))
            }));
        }
        // Ctrl+R starts BACKCORD again, as it reloads Discord's client,
        // while the window is in front, which is what hears the keys; not while a
        // keybind is recorded, which may be Ctrl+R itself.
        if shortcuts {
            subscriptions.push(iced::event::listen_with(|event, _, _| match event {
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key,
                    physical_key,
                    modifiers,
                    repeat: false,
                    ..
                }) if is_restart(&key, physical_key, modifiers) => {
                    Some(Message::Shell(crate::shell::Event::Restart))
                }
                _ => None,
            }));
        }
        // Ctrl+K opens the quick switcher wherever the keys are, Ctrl+F
        // or Ctrl+Shift+F goes to the conversation's search, as Discord's
        // binds are: Ctrl+F fills in a server channel's `in:` first, and
        // Ctrl+Shift+Alt+V shows the call this account is in. Ctrl+Shift+K
        // opens the command palette. Ctrl+T,
        // Ctrl+W, Ctrl+Shift+P and Ctrl+Tab are the channel tabs'.
        if !locked && shortcuts && crate::signin::workspace(self) {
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
                        // The microphone, the sound and the soundboard, a
                        // call, Help and Settings.
                        [
                            ("m", key::Code::KeyM),
                            ("d", key::Code::KeyD),
                            ("b", key::Code::KeyB),
                            ("h", key::Code::KeyH),
                        ]
                        .into_iter()
                        .find(|(letter, code)| is_letter(&key, physical_key, letter, *code))
                        .map(|(letter, _)| letter)
                        .or_else(|| match &key {
                            keyboard::Key::Character(typed) if typed == "'" => Some("'"),
                            keyboard::Key::Character(typed) if typed == "," => Some(","),
                            _ => None,
                        })
                        .and_then(|typed| typed.chars().next())
                        .and_then(|letter| crate::shortcuts::anywhere(letter, modifiers.shift()))
                        .map(Message::Shortcut)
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
        // The field a DM folder or a category is named in keeps Escape too.
        if self.sidebar.renaming.is_some() && !self.keys_held() {
            subscriptions.push(iced::event::listen_with(|event, status, _| match event {
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key: keyboard::Key::Named(key::Named::Escape),
                    ..
                }) if status == iced::event::Status::Captured => {
                    Some(Message::Side(crate::sidebar::Event::FolderNameLeft))
                }
                _ => None,
            }));
        }
        // Themes: the preview of what's changed goes a beat after it last
        // changed.
        let glimpsed = self.win.settings.get().is_some_and(|settings| {
            settings.section() == crate::settings::Section::Appearance && settings.glimpse.is_some()
        });
        if glimpsed {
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
        // Settings: a sound recorded for a preset, as its shape grows.
        if self
            .win
            .settings
            .get()
            .is_some_and(crate::settings::sound_recording)
        {
            subscriptions.push(
                iced::time::every(Duration::from_millis(100))
                    .map(|_| crate::settings::sound_beat()),
            );
        }
        // Settings: the push-to-talk key while it's recorded.
        if !locked && self.recording_keybind() {
            subscriptions.push(crate::settings::keybinds::record_keys());
        }
        // The connection's details, copied out each second while they or
        // the signal's tooltip show; the call's clock moves by itself.
        if shown && self.call.since.is_some() && crate::call::details::link_shown(self) {
            subscriptions.push(crate::call::details::seconds(self));
        }
        // The call full screen's controls, while they show: they go once
        // the pointer has been still a while.
        if shown && let Some(stirred) = crate::call::stage::controls_resting(self) {
            subscriptions.push(
                iced::time::every(crate::call::stage::REST_BEAT)
                    .with((stirred, self.call.moves.clone()))
                    .filter_map(|((stirred, moves), _)| {
                        crate::call::stage::rested(moves.since(stirred))
                            .then_some(Message::Call(crate::call::Event::Rest))
                    }),
            );
        }
        subscriptions.extend(crate::arrange::arrange_subscription(self));
        subscriptions.extend(crate::own_order::subscription(self));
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
        // once the next one is near.
        let now = backcord_core::clock::now_ms();
        if let Some(next) = self.client.state().next_reminder_at(now) {
            subscriptions.push(
                iced::time::every(Duration::from_secs(10))
                    .with(next)
                    .filter_map(|(next, _)| {
                        let now = backcord_core::clock::now_ms();
                        backcord_core::application::reminder_near(next, now)
                            .then_some(Message::Dialog(crate::dialogs::Event::RemindersDue))
                    }),
            );
        }
        // A slowmode's countdown and Send Queue's count by themselves. Once a
        // slowmode's is over, it's told; a message that waited says it goes.
        if let Some(until) = crate::composer::slowed_until(&self.composer) {
            subscriptions.push(slowmode_over(until));
        }
        subscriptions.extend(crate::voice_note::subscription(self));
        subscriptions.extend(crate::sendguard::subscription(self));
        subscriptions.extend(crate::crowd::subscription(self));
        subscriptions.extend(crate::chat_extras::subscription(self));
        subscriptions.extend(crate::questify::subscription(self));
        subscriptions.push(crate::away::away_subscription(self));
        subscriptions.extend(crate::app_lock::subscription(self));
        subscriptions.extend(crate::status_cycler::subscription(self));
        subscriptions.extend(crate::risky_tick::subscription(self));
        subscriptions.extend(crate::birthdays::subscription(self));
        subscriptions.extend(crate::boost_ends::subscription(self));
        subscriptions.extend(crate::bookmark_shelf::subscription(self));
        subscriptions.extend(crate::inbox_to_do::subscription(self));
        subscriptions.extend(crate::place_tools::subscription(self));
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
        subscriptions.extend(crate::small_tools::subscriptions(self));
        subscriptions.extend(crate::compose_extras::subscriptions(self));
        subscriptions.extend(crate::outside_services::subscriptions(self));
        subscriptions.extend(crate::inspect_tools::subscriptions(self));
        subscriptions.extend(crate::automation_extras::subscriptions(self));
        subscriptions.extend(crate::look_extras::subscriptions(self));
        subscriptions.extend(crate::system_tools::subscriptions(self));
        subscriptions.extend(crate::call_tools::subscriptions(self));
        subscriptions.extend(crate::fun_extras::subscriptions(self));
        subscriptions.extend(crate::developer_tools::subscriptions(self));
        subscriptions.extend(crate::outside_window::subscriptions(self));
        if let Some(path) = control_file::path() {
            subscriptions.push(
                Subscription::run_with(path, |path| control_file::commands(path.clone()))
                    .map(Message::Control),
            );
        }
        Subscription::batch(subscriptions)
    }
}

/// Once as the Dynamic Island begins to show, then each time something else
/// plays on this PC.
fn played() -> impl Stream<Item = ()> {
    stream::unfold(None, |shown| async move {
        let version = match shown {
            Some(shown) => local_media::changed_from(shown).await,
            None => local_media::version(),
        };
        Some(((), Some(version)))
    })
}

/// As custom plug-ins have notifications for the window.
fn alerts() -> impl Stream<Item = ()> {
    crate::moments::news(plugins::alerts_waiting, plugins::alerts_come)
}

/// A slowmode's end, at `until`.
pub(crate) fn slowmode_over(until: std::time::Instant) -> Subscription<Message> {
    let until = crate::moments::Moment::Counted(until);
    crate::moments::from_then_on(until, Duration::ZERO)
        .map(|()| Message::Write(crate::composer::Event::SlowTick))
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

/// Whether a key pressed is Ctrl+R alone, which starts BACKCORD again.
fn is_restart(
    key: &keyboard::Key,
    physical: key::Physical,
    modifiers: keyboard::Modifiers,
) -> bool {
    modifiers.control()
        && !modifiers.alt()
        && !modifiers.shift()
        && is_letter(key, physical, "r", key::Code::KeyR)
}

impl App {
    /// Whether the window's shortcuts heard wherever the keys are (Ctrl+R,
    /// Ctrl+K, Ctrl+Shift+M, F12, the zoom, Alt+Left, Mouse 4) are: not
    /// while a keybind is recorded, which may be one of them.
    pub(crate) fn hears_shortcuts(&self) -> bool {
        !self.recording_keybind()
    }
}

/// Whether a key does nothing but change what others do. Held, as push to
/// talk on Ctrl is all the while someone speaks, the system repeats it dozens
/// of times a second, and each would build the window again for nothing.
fn modifies(key: &keyboard::Key) -> bool {
    use key::Named;
    matches!(
        key,
        keyboard::Key::Named(
            Named::Shift | Named::Control | Named::Alt | Named::AltGraph | Named::Super
        )
    )
}

/// Each time a preview's camera opened, or couldn't.
fn cameras_settled() -> impl iced::futures::Stream<Item = ()> {
    iced::futures::stream::unfold((), |()| async {
        backcord_core::camera::preview_settled().await;
        Some(((), ()))
    })
}

#[cfg(test)]
mod tests {
    use iced::keyboard::{Key, Modifiers, key};

    use super::{is_letter, is_restart, modifies, played};

    #[test]
    fn a_held_key_is_heard_once_only_where_it_does_nothing_by_itself() {
        use key::Named;
        for held in [Named::Shift, Named::Control, Named::Alt, Named::Super] {
            assert!(modifies(&Key::Named(held)), "{held:?}");
        }
        for repeats in [Named::ArrowDown, Named::Backspace, Named::PageUp] {
            assert!(!modifies(&Key::Named(repeats)), "{repeats:?}");
        }
        assert!(!modifies(&Key::Character("v".into())));
    }

    #[test]
    fn ctrl_r_alone_starts_backcord_again() {
        let r = key::Physical::Code(key::Code::KeyR);
        let pressed = |modifiers| is_restart(&Key::Character("r".into()), r, modifiers);
        assert!(pressed(Modifiers::CTRL));
        assert!(!pressed(Modifiers::empty()));
        assert!(!pressed(Modifiers::CTRL | Modifiers::SHIFT));
        assert!(!pressed(Modifiers::CTRL | Modifiers::ALT));
    }

    #[test]
    fn the_island_is_built_again_only_as_what_plays_changes() {
        use iced::futures::StreamExt;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("a runtime");
        runtime.block_on(async {
            let mut played = std::pin::pin!(played());
            let soon = std::time::Duration::from_millis(300);
            let first = tokio::time::timeout(soon, played.next()).await;
            assert_eq!(first, Ok(Some(())), "its first look");
            // Another song: `local_media`'s own test.
            let version = super::local_media::version();
            let next = tokio::time::timeout(soon, played.next()).await;
            // The other tests in this process may have something play.
            let changed = super::local_media::version() != version;
            assert!(next.is_err() || changed, "nothing changed");
        });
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
