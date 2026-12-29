//! Keybinds: push to talk's key (Voice's) and the Keybinds page's, watched
//! by the root crate's watcher where the desktop lets it watch keys in
//! every app, else in this window only (`window_talk_keys`). They run with
//! Settings closed; Settings records them and shows where they work. What
//! a keybind is, and how it's kept, is the core's
//! (`backcord_core::keybinds`).

use std::time::{Duration, Instant};

use backcord_core::keybinds::{Action, Status, TALK_SHORTCUT, Watched};
use iced::{
    Task,
    keyboard::{self, key},
};

use crate::{
    app::{App, Message},
    ctx::{Pref, Request},
    layout::{InputMode, Layout},
};

/// The keybinds' watcher, what it watches and what it said of where they
/// work, and how many watches there have been, so a word from an old one
/// is let go.
#[derive(Default)]
pub struct Keybinds {
    pub watcher: Option<Box<dyn std::any::Any>>,
    pub watched: Vec<Watched>,
    pub status: Option<Status>,
    pub count: u64,
    /// They rest while one is recorded.
    pub paused: bool,
    /// The programs run as administrator already warned of.
    pub warned: Vec<String>,
    /// The command palette's last toggle, and whether a keybind did it.
    palette: Option<(bool, Instant)>,
}

/// A keybind on the same keys as Ctrl+Shift+K toggles the palette once.
const TWICE: Duration = Duration::from_millis(300);

impl Keybinds {
    /// Whether the command palette was just toggled by the other of the
    /// window's own keys and a `keybind`, with the same press.
    pub fn palette_twice(&mut self, keybind: bool) -> bool {
        let now = Instant::now();
        if self
            .palette
            .is_some_and(|(by_keybind, at)| by_keybind != keybind && now.duration_since(at) < TWICE)
        {
            return true;
        }
        self.palette = Some((keybind, now));
        false
    }

    /// What Voice says under push to talk's key, while it's watched.
    pub fn talk_note(&self) -> String {
        self.status
            .as_ref()
            .filter(|_| {
                self.watched
                    .iter()
                    .any(|watched| watched.id == TALK_SHORTCUT)
            })
            .map(Status::talk_note)
            .unwrap_or_default()
    }

    /// What the Keybinds page says above the keybinds.
    pub fn page_note(&self) -> Option<String> {
        self.status.as_ref().map(Status::page_note)
    }

    /// What the desktop did with keybind `id`, while it's watched and the
    /// desktop runs them.
    pub fn given_note(&self, id: &str) -> Option<String> {
        self.status
            .as_ref()
            .filter(|_| self.watched.iter().any(|watched| watched.id == id))
            .and_then(|status| status.given_note(id))
    }
}

/// The keybinds to watch: push to talk's key and push to talk keybinds
/// (either kind) only in push to talk, Voice Activity Priority only in voice
/// activity, and none unassigned, switched off or without keys.
pub fn watched(layout: &Layout) -> Vec<Watched> {
    // The running game's own setting comes first, then Input Mode per
    // Channel's rule for the call.
    let talking = crate::call_rules::push_to_talk(layout.voice.input_mode == InputMode::PushToTalk);
    let talk = layout
        .voice
        .push_to_talk_key
        .iter()
        .filter(|_| talking)
        .map(|keys| Watched {
            id: TALK_SHORTCUT.to_owned(),
            action: Action::PushToTalk,
            keys: keys.clone(),
        });
    let others = layout.keybinds.iter().filter_map(|binding| {
        if binding.disabled {
            return None;
        }
        let keys = binding.keys.clone()?;
        match binding.action {
            Action::Unassigned => None,
            action if action.talks() && !talking => None,
            Action::VoiceActivityPriority if talking => None,
            action => Some(Watched {
                id: binding.shortcut_id(),
                action,
                keys,
            }),
        }
    });
    talk.chain(others).collect()
}

/// What the watcher tells, from its own threads.
#[derive(Clone, Debug)]
pub enum Told {
    /// Where the keybinds work, and what the desktop gave each.
    Status(Status),
    /// A toggling keybind was pressed, or a holding one the window runs
    /// (the soundboard's).
    Toggled(Action),
    /// A holding keybind the window runs let go.
    Released(Action),
}

/// Whether a key, by where it is on the keyboard, ends a push to talk
/// keybind watched, so it doesn't also type.
pub fn is_talk_key(app: &App, physical: key::Physical) -> bool {
    let Some(code) = known_scancode(physical) else {
        return false;
    };
    app.keybinds.watched.iter().any(|watched| {
        watched.action.talks()
            && watched
                .keys
                .keys()
                .last()
                .is_some_and(|key| key.scancode == code)
    })
}

/// Watches the keybinds as they are now, if they changed: the old
/// watcher goes first, ending its portal session. What it tells comes
/// as a message (`Message::Keybinds`).
pub fn watch_keybinds(app: &mut App) -> Task<Message> {
    let wanted = watched(&app.layout);
    if wanted == app.keybinds.watched {
        return Task::none();
    }
    app.keybinds.watcher = None;
    app.keybinds.status = None;
    app.keybinds.count += 1;
    app.keybinds.watched.clone_from(&wanted);
    let (sender, told) = tokio::sync::mpsc::unbounded_channel();
    let toggles = sender.clone();
    let toggled: crate::Toggled = std::sync::Arc::new(move |action, down| {
        let told = if down {
            Told::Toggled(action)
        } else {
            Told::Released(action)
        };
        toggles.send(told).ok();
    });
    let tell = Box::new(move |status| {
        sender.send(Told::Status(status)).ok();
    });
    app.keybinds.watcher =
        crate::desktop::desktop().watch_keybinds(wanted, app.client.runtime(), toggled, tell);
    if app.keybinds.watcher.is_none() {
        return Task::none();
    }
    // Ends as the watcher, which holds the senders, goes.
    let count = app.keybinds.count;
    Task::run(
        iced::futures::stream::unfold(told, |mut receiver| async move {
            let told = receiver.recv().await?;
            Some((told, receiver))
        }),
        move |told| Message::Keybinds(count, told),
    )
}

/// The watcher told something, by the watch's count: an old watch's
/// word is let go.
pub fn keybinds_told(app: &mut App, count: u64, told: Told) -> Task<Message> {
    if count != app.keybinds.count {
        return Task::none();
    }
    match told {
        Told::Status(status) => {
            use backcord_core::keybinds::Reach;
            let before = app.keybinds.status.as_ref().map(|status| &status.reach);
            match (before, &status.reach) {
                // The program was in front before the hooks said they work.
                (Some(Reach::EverywhereBut(_)), Reach::Everywhere) => return Task::none(),
                // In a call it matters now; Settings' pages say it always.
                (_, Reach::EverywhereBut(program))
                    if in_call(app) && !app.keybinds.warned.contains(program) =>
                {
                    let note = backcord_core::keybinds::administrator_note(program);
                    app.keybinds.warned.push(program.clone());
                    app.client.app.state.notice = Some(backcord_iced_kit::i18n::t(note));
                }
                _ => {}
            }
            app.keybinds.status = Some(status);
            Task::none()
        }
        Told::Toggled(action) => toggled(app, action),
        Told::Released(Action::SoundboardHold) => {
            if app.call.popup == Some(crate::call::Popup::Soundboard) {
                crate::call::popups::close_popup(app);
            }
            Task::none()
        }
        Told::Released(_) => Task::none(),
    }
}

/// A toggling keybind went down.
fn toggled(app: &mut App, action: Action) -> Task<Message> {
    tracing::debug!(?action, "keybind toggled");
    if app.lock.locked
        && !crate::app_lock::keybind(action, app.client.state().voice.sharing.is_some())
        // Turning everything off, but not on again.
        && (action != Action::PauseAll || app.call.paused_all.is_some())
    {
        return Task::none();
    }
    match action {
        // As the account card's buttons: in a call they toggle; out of
        // one they say how the next starts.
        Action::ToggleMute => crate::account::update(app, crate::account::Event::Mute),
        Action::ToggleDeafen => crate::account::update(app, crate::account::Event::Deafen),
        Action::ToggleVoiceMode => {
            // A game's or the channel's own mode gives way until it's over;
            // only with neither does the person's own setting change.
            let kept = !crate::call_rules::toggle(app);
            let voice = &mut app.layout.voice;
            if kept {
                voice.input_mode = match voice.input_mode {
                    InputMode::PushToTalk => InputMode::VoiceActivity,
                    InputMode::VoiceActivity => InputMode::PushToTalk,
                };
                crate::layout::store(app.client.root(), "input_mode", voice.input_mode);
            }
            backcord_core::push_to_talk::set_on(crate::call_rules::push_to_talk(
                voice.input_mode == InputMode::PushToTalk,
            ));
            app.requests.push(Request::Changed(Pref::Keybinds));
            Task::none()
        }
        // Anywhere, in a call or not, as Discord's Toggle Streamer Mode.
        Action::ToggleStreamProof => app.stream_proof_event(crate::stream_proof::Event::Toggle),
        // The call's own: out of one, they do nothing, as Discord's.
        Action::ToggleCamera if in_call(app) => {
            let toggled = crate::call::update(app, crate::call::Event::Camera);
            // Asked with its preview first, which needs a window to show.
            if app.call.camera_preview.is_some() {
                Task::batch([to_front(app), toggled])
            } else {
                toggled
            }
        }
        // Also while Anti-Disconnect is about to join the call again.
        Action::DisconnectVoice if in_call(app) || app.client.state().rejoining.is_some() => {
            crate::call::update(app, crate::call::Event::Leave)
        }
        Action::ToggleGoLive if in_call(app) => toggle_go_live(app),
        // With no stream of this account's, nothing.
        Action::ToggleStreamPause => {
            let sharing = app.client.state().voice.sharing.as_ref();
            let paused = sharing.is_some_and(|sharing| sharing.showing.paused);
            let event = crate::call::on_air::Event::Pause(!paused);
            crate::call::on_air::update(app, event)
        }
        Action::PauseAll if in_call(app) => crate::call::update(app, crate::call::Event::PauseAll),
        // Nor with one that can't be drawn on now.
        Action::ToggleStreamDraw => {
            use crate::call::stage::draw;
            let event = draw::Event::Open(!draw::at_hand(app));
            draw::update(app, event)
        }
        Action::ToggleVoiceChannelChat if in_call(app) => toggle_voice_chat(app),
        Action::NavigateToCall if in_call(app) => {
            let front = to_front(app);
            let shown = crate::call::update(app, crate::call::Event::OpenCall);
            Task::batch([front, shown])
        }
        Action::Soundboard if in_call(app) => {
            if app.call.popup == Some(crate::call::Popup::Soundboard) {
                crate::call::popups::close_popup(app);
                return Task::none();
            }
            open_soundboard(app)
        }
        Action::SoundboardHold if in_call(app) => {
            if app.call.popup == Some(crate::call::Popup::Soundboard) {
                return Task::none();
            }
            open_soundboard(app)
        }
        Action::SaveClip if in_call(app) => crate::clips::save(app),
        // With no stream of this account's, nothing.
        Action::MarkMoment => crate::call::update(app, crate::call::Event::Mark),
        Action::SaveScreenshot if in_call(app) => crate::clips::screenshot(app),
        Action::ToggleOverlay => crate::overlay::update(app, crate::overlay::Event::Toggle),
        Action::ToggleOverlayLock => crate::overlay::update(app, crate::overlay::Event::ToggleLock),
        // In a call or not: out of one it speaks here only.
        Action::ToggleTtsPanel => crate::tts_panel::update(app, crate::tts_panel::Event::Keybind),
        Action::ShowWindow => to_front(app),
        Action::ToggleCommandPalette => command_palette(app),
        Action::NextAccount => crate::account_keys::switch_account(app, true),
        Action::PreviousAccount => crate::account_keys::switch_account(app, false),
        Action::ToggleCamera
        | Action::PauseAll
        | Action::SaveClip
        | Action::SaveScreenshot
        | Action::DisconnectVoice
        | Action::ToggleGoLive
        | Action::ToggleVoiceChannelChat
        | Action::NavigateToCall
        | Action::Soundboard
        | Action::SoundboardHold
        | Action::Unassigned
        | Action::PushToTalk
        | Action::PushToMute
        | Action::PushToTalkPriority
        | Action::VoiceActivityPriority => Task::none(),
    }
}

/// A keybind's action run from elsewhere, as its key going down runs it
/// (Command-Line Actions, `system_tools.rs`).
pub(crate) fn run_action(app: &mut App, action: Action) -> Task<Message> {
    toggled(app, action)
}

/// This account is in a call, connected or connecting.
fn in_call(app: &App) -> bool {
    app.client.state().voice.active()
}

/// Toggle Screen Share: while live the stream stops; otherwise what was
/// shared last in this run goes live again at the stream's quality, or,
/// with nothing shared yet, the share window opens over the window, which
/// comes to the front.
fn toggle_go_live(app: &mut App) -> Task<Message> {
    let voice = &app.client.state().voice;
    if voice.sharing.is_some() {
        return crate::call::update(app, crate::call::Event::StopSharing);
    }
    // Pressed again while it waits for the chats to hide, nothing goes live.
    if let Some(off) = app.call_off_share() {
        return Task::batch([off, app.sync()]);
    }
    if app.call.shared_before {
        let quality = crate::game_rules::offered(app);
        let live = backcord_core::voice::Command::GoLive(quality, app.call.notify_friends);
        let shares = app.share_hidden(live, None);
        return Task::batch([shares, app.sync()]);
    }
    let front = to_front(app);
    let open =
        if app.call.share_listing.is_some() || app.call.popup == Some(crate::call::Popup::Share) {
            Task::none()
        } else {
            crate::call::update(app, crate::call::Event::Open(crate::call::Popup::Share))
        };
    Task::batch([front, open])
}

/// Toggle Voice Channel Chat: the chat beside the voice channel's call
/// this account is in, which shows; a DM's call has none.
fn toggle_voice_chat(app: &mut App) -> Task<Message> {
    let state = app.client.state();
    let Some(room) = state.voice.room.as_ref() else {
        return Task::none();
    };
    let Some(found) = state.rooms.iter().find(|found| &found.id == room) else {
        return Task::none();
    };
    if found.direct || !found.voice_chat() {
        return Task::none();
    }
    let showing = state.selected.as_ref() == Some(room);
    let chat = !(showing && state.voice_chat);
    app.client
        .dispatch(backcord_core::application::Action::GoToCall);
    app.client
        .dispatch(backcord_core::application::Action::ShowVoiceChat(chat));
    // The stage is narrower or wider by the chat beside it.
    let synced = app.sync();
    crate::call::stage::place_videos(app);
    synced
}

/// The soundboard opens over the window, which comes to the front: at the
/// window's foot in the middle, as no control was pressed.
fn open_soundboard(app: &mut App) -> Task<Message> {
    let front = to_front(app);
    let window = app.window;
    app.call.spot.set(iced::Rectangle::new(
        iced::Point::new(
            ((window.width - crate::call::popups::SOUNDBOARD_SPAN) / 2.0).max(8.0),
            window.height - 72.0,
        ),
        iced::Size::new(1.0, 1.0),
    ));
    let open = crate::call::update(
        app,
        crate::call::Event::Open(crate::call::Popup::Soundboard),
    );
    Task::batch([front, open])
}

/// The command palette over the window, which comes to the front with it;
/// pressed again in front, it closes, as with Ctrl+Shift+K.
fn command_palette(app: &mut App) -> Task<Message> {
    if !crate::signin::workspace(app) || app.keybinds.palette_twice(true) {
        return Task::none();
    }
    let showing = app
        .client
        .state()
        .switcher
        .as_deref()
        .is_some_and(|search| crate::palette::query(search).is_some());
    let in_front = app.shell.window.is_some() && app.shell.focused;
    let front = to_front(app);
    if showing && !in_front {
        return front;
    }
    // As the window's own keys, which this press isn't.
    app.keybinds.palette = None;
    let toggled = app.update(Message::Switcher(crate::switcher::Event::Commands));
    app.keybinds.palette = Some((true, Instant::now()));
    Task::batch([front, toggled])
}

/// The window, if it isn't in front, comes to the front, opened from the
/// tray if it was closed there.
fn to_front(app: &mut App) -> Task<Message> {
    if app.shell.window.is_some() && app.shell.focused {
        return Task::none();
    }
    app.open_window()
}

/// The scan code winit gives the key: iced's codes are winit's by name.
pub(crate) fn scancode(physical: key::Physical) -> Option<u32> {
    use winit::platform::scancode::PhysicalKeyExtScancode;
    let key::Physical::Code(code) = physical else {
        return None;
    };
    let wanted = format!("{code:?}");
    let codes = if cfg!(windows) {
        (0..0x100).chain(0xE000..0xE100).collect::<Vec<u32>>()
    } else {
        (0..0x300).collect()
    };
    codes.into_iter().find(|&scancode| {
        matches!(
            winit::keyboard::PhysicalKey::from_scancode(scancode),
            winit::keyboard::PhysicalKey::Code(found) if format!("{found:?}") == wanted
        )
    })
}

/// The window's own keys for keybinds: each key's scan code and each side
/// button going down or up, and the focus going, to the root crate, which
/// runs keybinds by them only while nothing else hears the key. No message:
/// the filter calls the root crate and returns nothing.
pub fn window_talk_keys() -> iced::Subscription<Message> {
    iced::event::listen_with(|event, _, _| {
        let desktop = crate::desktop::desktop();
        let talk = |scancode, pressed| desktop.window_key(scancode, pressed);
        match event {
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                physical_key,
                repeat: false,
                ..
            }) => {
                if let Some(code) = known_scancode(physical_key) {
                    talk(Some(code), true);
                }
            }
            iced::Event::Keyboard(keyboard::Event::KeyReleased { physical_key, .. }) => {
                if let Some(code) = known_scancode(physical_key) {
                    talk(Some(code), false);
                }
            }
            // Mouse 4 and 5, which keybinds hold on Windows.
            #[cfg(windows)]
            iced::Event::Mouse(
                event @ (iced::mouse::Event::ButtonPressed(button)
                | iced::mouse::Event::ButtonReleased(button)),
            ) => {
                let code = match button {
                    iced::mouse::Button::Back => backcord_core::keybinds::MOUSE_4,
                    iced::mouse::Button::Forward => backcord_core::keybinds::MOUSE_5,
                    _ => return None,
                };
                let pressed = matches!(event, iced::mouse::Event::ButtonPressed(_));
                talk(Some(code), pressed);
            }
            iced::Event::Window(iced::window::Event::Unfocused) => talk(None, false),
            _ => {}
        }
        None
    })
}

/// [`scancode`] by a table of winit's, made once: each key, typing in the
/// composer too, is a lookup rather than a search of hundreds of codes.
fn known_scancode(physical: key::Physical) -> Option<u32> {
    use winit::platform::scancode::PhysicalKeyExtScancode;
    static CODES: std::sync::OnceLock<std::collections::HashMap<String, u32>> =
        std::sync::OnceLock::new();
    let key::Physical::Code(code) = physical else {
        return None;
    };
    let codes = CODES.get_or_init(|| {
        let scancodes: Vec<u32> = if cfg!(windows) {
            (0..0x100).chain(0xE000..0xE100).collect()
        } else {
            (0..0x300).collect()
        };
        let mut codes = std::collections::HashMap::new();
        for scancode in scancodes {
            if let winit::keyboard::PhysicalKey::Code(found) =
                winit::keyboard::PhysicalKey::from_scancode(scancode)
            {
                // The first, as `scancode`'s search finds it.
                codes.entry(format!("{found:?}")).or_insert(scancode);
            }
        }
        codes
    });
    // Named as winit's are: iced's codes are winit's by name.
    thread_local!(static NAME: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) });
    NAME.with_borrow_mut(|name| {
        use std::fmt::Write as _;
        name.clear();
        write!(name, "{code:?}").ok();
        codes.get(name.as_str()).copied()
    })
}
