//! Discord's keyboard shortcuts in the window (docs/client/navigation.md#keyboard-shortcuts),
//! with Discord's default keys: moving through channels, unread channels,
//! channels with mentions and servers, marking read, the inbox, pins, the
//! member list, the pickers, uploading, a voice message, a thread, and
//! Keyboard Combos, the list of them all (Ctrl+/).
//!
//! The window hears a shortcut among the keys no field took ([`App::key`]);
//! the composer's fields leave them untaken ([`passes`]), but Ctrl+E and
//! Ctrl+G, which they open the pickers with themselves, and Ctrl+I and
//! Ctrl+U while text is selected in them, which make it italic or
//! underlined.

use backcord_core::application::{Action, Navigation};
use backcord_iced_kit::i18n::tr;
use iced::{
    Alignment, Element, Length, Task,
    keyboard::{Key, Modifiers, key::Named},
    widget::{Space, column, container, row, text},
};

use crate::{
    app::{App, Message},
    ctx::Ctx,
    fonts::{BOLD, SEMIBOLD},
};

/// What a shortcut does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shortcut {
    /// The channel below (`true`) or above in the list: Alt+Down, Alt+Up.
    Channel(bool),
    /// The next or last unread channel: Alt+Shift+Down, Alt+Shift+Up.
    Unread(bool),
    /// The next or last unread channel that mentions this account:
    /// Ctrl+Shift+Alt+Down, Ctrl+Shift+Alt+Up.
    Mention(bool),
    /// The server below or above on the rail, the DMs first:
    /// Ctrl+Alt+Down, Ctrl+Alt+Up.
    Server(bool),
    /// Between the last server and the DMs: Ctrl+Alt+Right.
    PreviousServer,
    /// Shift+Page Down (Escape too, with nothing to close).
    MarkChannelRead,
    /// Shift+Page Up: the oldest unread message.
    JumpToFirstUnread,
    /// Ctrl+I.
    Inbox,
    /// Quick Theme Switcher: Ctrl+Alt+T to the next theme, with Shift to
    /// the one before.
    NextTheme(bool),
    /// Ctrl+Shift+E, with the inbox open.
    MarkTopInboxRead,
    /// Ctrl+P.
    Pins,
    /// Ctrl+U.
    Members,
    /// Ctrl+E, Ctrl+S.
    Emoji,
    Stickers,
    /// Ctrl+Shift+U.
    UploadFile,
    /// Alt+R.
    RecordVoiceMessage,
    /// Ctrl+Shift+Alt+N.
    CreateThread,
    /// Ctrl+Shift+T: a new group DM.
    CreateGroup,
    /// Ctrl+Shift+N.
    CreateServer,
    /// Ctrl+/ (or Ctrl+Shift+/): Keyboard Combos.
    Combos,
    /// Heard wherever the keys are, as while writing (`anywhere`): this
    /// account's microphone, Ctrl+Shift+M, and its sound, Ctrl+Shift+D.
    ToggleMute,
    ToggleDeafen,
    /// Ctrl+Shift+B, in a call.
    Soundboard,
    /// Ctrl+': a call in the open DM.
    StartCall,
    /// Ctrl+Shift+H.
    Help,
    /// Ctrl+Enter, while a call rings.
    AnswerCall,
    /// Quick Reply, while it's on: the message below (`down`) or above to
    /// reply to, Ctrl+Down and Ctrl+Up, or with Shift one's own to edit
    /// (`composing::quick_step`).
    QuickReply {
        down: bool,
        edit: bool,
    },
    /// Quick Delete, while it's on: Ctrl+Shift+Delete deletes this
    /// account's newest message here (`quick_tools::quick_delete`).
    QuickDelete,
    /// Send Timestamps' key, while it's on: Alt+T turns the times written
    /// in the draft into timestamps (`quick_tools::convert_times`).
    ConvertTimes,
    /// Recent Ban's keys, while it's on: Alt+Z voice-bans whoever joined
    /// last, Alt+S (`true`) kicks them (`vc_tools::punish_recent`).
    RecentBan(bool),
}

/// The shortcut `key` with `modifiers` is, as Discord binds them.
pub fn of(key: &Key, modifiers: Modifiers) -> Option<Shortcut> {
    let (ctrl, alt, shift) = (modifiers.command(), modifiers.alt(), modifiers.shift());
    if modifiers.logo() {
        return None;
    }
    match key {
        Key::Named(named @ (Named::ArrowUp | Named::ArrowDown)) => {
            let down = *named == Named::ArrowDown;
            match (ctrl, alt, shift) {
                (false, true, false) => Some(Shortcut::Channel(down)),
                (false, true, true) => Some(Shortcut::Unread(down)),
                (true, true, true) => Some(Shortcut::Mention(down)),
                (true, true, false) => Some(Shortcut::Server(down)),
                (true, false, edit) if backcord_core::extras::quick_reply() => {
                    Some(Shortcut::QuickReply { down, edit })
                }
                _ => None,
            }
        }
        Key::Named(Named::ArrowRight) if ctrl && alt && !shift => Some(Shortcut::PreviousServer),
        Key::Named(Named::Delete)
            if ctrl && shift && !alt && backcord_core::quick_tools::quick_delete() =>
        {
            Some(Shortcut::QuickDelete)
        }
        Key::Named(Named::Enter) if ctrl && !alt && !shift => Some(Shortcut::AnswerCall),
        Key::Named(Named::PageDown) if shift && !ctrl && !alt => Some(Shortcut::MarkChannelRead),
        Key::Named(Named::PageUp) if shift && !ctrl && !alt => Some(Shortcut::JumpToFirstUnread),
        Key::Character(typed) => {
            let typed = typed.to_lowercase();
            match (typed.as_str(), ctrl, alt, shift) {
                ("/", true, false, _) => Some(Shortcut::Combos),
                // Shift+7 is `/` on Italian, German and Spanish keyboards.
                ("7", true, false, true) => Some(Shortcut::Combos),
                ("i", true, false, false) => Some(Shortcut::Inbox),
                ("e", true, false, true) => Some(Shortcut::MarkTopInboxRead),
                ("e", true, false, false) => Some(Shortcut::Emoji),
                ("p", true, false, false) => Some(Shortcut::Pins),
                ("u", true, false, false) => Some(Shortcut::Members),
                ("s", true, false, false) => Some(Shortcut::Stickers),
                ("u", true, false, true) => Some(Shortcut::UploadFile),
                ("r", false, true, false) => Some(Shortcut::RecordVoiceMessage),
                ("n", true, true, true) => Some(Shortcut::CreateThread),
                ("t", true, false, true) => Some(Shortcut::CreateGroup),
                ("n", true, false, true) => Some(Shortcut::CreateServer),
                ("t", true, true, back) if backcord_core::tweaks::Tweak::ThemeSwitcher.on() => {
                    Some(Shortcut::NextTheme(back))
                }
                ("t", false, true, false) if backcord_core::quick_tools::convert_times() => {
                    Some(Shortcut::ConvertTimes)
                }
                (letter @ ("z" | "s"), false, true, false)
                    if backcord_core::backcord_discord::service::automate::recent_ban_on() =>
                {
                    Some(Shortcut::RecentBan(letter == "s"))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// The shortcut Ctrl and `letter` are, with `shift` or without, of those
/// heard wherever the keys are and once however long they're held.
pub fn anywhere(letter: char, shift: bool) -> Option<Shortcut> {
    match (letter, shift) {
        ('m', true) => Some(Shortcut::ToggleMute),
        ('d', true) => Some(Shortcut::ToggleDeafen),
        ('b', true) => Some(Shortcut::Soundboard),
        ('h', true) => Some(Shortcut::Help),
        ('\'', false) => Some(Shortcut::StartCall),
        _ => None,
    }
}

/// Whether a keybind of Settings does `action` on the same keys already, as
/// Discord's own Ctrl+Shift+M set there, or on fewer of them: both would
/// turn it on and off. One that needs another key held isn't pressed.
fn bound(app: &App, action: backcord_core::keybinds::Action, letter: &str) -> bool {
    app.layout.keybinds.iter().any(|binding| {
        binding.action == action
            && !binding.disabled
            && binding
                .keys
                .as_ref()
                .map(|keys| keys.keys())
                .is_some_and(|keys| {
                    keys.last()
                        .is_some_and(|key| key.name.eq_ignore_ascii_case(letter))
                        && keys[..keys.len() - 1].iter().all(|key| {
                            let name = key.name.as_str();
                            let side = name
                                .strip_prefix("Left ")
                                .or_else(|| name.strip_prefix("Right "));
                            matches!(side.unwrap_or(name), "Ctrl" | "Shift")
                        })
                })
    })
}

/// Whether a composer's field leaves `key` to the window, given whether
/// text is selected in it ([`backcord_iced_kit::field::Passes`]).
pub fn passes(key: &Key, modifiers: Modifiers, selected: bool) -> bool {
    match of(key, modifiers) {
        // The field opens the emoji picker itself, and Ctrl+Enter is its
        // own while no call rings ([`passes_ringing`]).
        None | Some(Shortcut::Emoji | Shortcut::AnswerCall) => false,
        // Ctrl+I and Ctrl+U make the selection italic or underlined.
        Some(Shortcut::Inbox | Shortcut::Members) => !selected,
        Some(_) => true,
    }
}

/// [`passes`] while a call rings: Ctrl+Enter answers it.
pub fn passes_ringing(key: &Key, modifiers: Modifiers, selected: bool) -> bool {
    of(key, modifiers) == Some(Shortcut::AnswerCall) || passes(key, modifiers, selected)
}

/// The keys a message's field leaves to the window now: with `sends`,
/// Ctrl+Enter sends what's written in it, whoever rings.
pub fn field_passes(
    state: &backcord_core::application::AppState,
    sends: bool,
) -> backcord_iced_kit::field::Passes {
    if !sends && crate::call::ringing(state).next().is_some() {
        passes_ringing
    } else {
        passes
    }
}

impl App {
    /// Does `shortcut`.
    pub fn shortcut(&mut self, shortcut: Shortcut) -> Task<Message> {
        if !crate::signin::workspace(self) {
            return Task::none();
        }
        match shortcut {
            Shortcut::Channel(down) => self.step_channel(down),
            Shortcut::QuickReply { down, edit } => crate::composing::quick_step(self, down, edit),
            Shortcut::QuickDelete => crate::quick_tools::quick_delete(self),
            Shortcut::ConvertTimes => crate::quick_tools::convert_times(self),
            Shortcut::RecentBan(kick) => crate::vc_tools::punish_recent(kick),
            Shortcut::Unread(down) => self.step_marked(down, false),
            Shortcut::Mention(down) => self.step_marked(down, true),
            Shortcut::Server(down) => self.step_server(down),
            Shortcut::PreviousServer => self.previous_server(),
            Shortcut::MarkChannelRead => self.mark_channel_read(),
            Shortcut::JumpToFirstUnread => {
                self.client.dispatch(Action::JumpToUnread);
                self.sync()
            }
            Shortcut::Inbox => self.update(Message::Bar(crate::window_bar::Event::Inbox)),
            Shortcut::NextTheme(back) => {
                let custom: Vec<String> = self.themes.custom.iter().map(|c| c.id.clone()).collect();
                let ids: Vec<&str> = backcord_core::theme::BUILT_IN
                    .iter()
                    .map(|built_in| built_in.id)
                    .chain(custom.iter().map(String::as_str))
                    .collect();
                let current = self.themes.chosen_id().to_owned();
                if let Some(next) = backcord_core::tweaks::next_in(&ids, &current, back) {
                    let next = next.to_owned();
                    self.choose_theme(&next);
                }
                Task::none()
            }
            Shortcut::MarkTopInboxRead => {
                self.update(Message::Bar(crate::window_bar::Event::InboxMarkTopRead))
            }
            Shortcut::Pins => {
                crate::header_popovers::popover_event(self, crate::header_popovers::Event::Pins)
            }
            Shortcut::Members => self.update(Message::Members(crate::members::Event::Toggle)),
            Shortcut::Emoji | Shortcut::Stickers => {
                use crate::picker::{Tab, Target};
                let tab = if shortcut == Shortcut::Emoji {
                    Tab::Emoji
                } else {
                    Tab::Stickers
                };
                let shown =
                    self.win.picker.get().is_some_and(|picker| {
                        picker.target == Target::Composer && picker.tab == tab
                    });
                if shown {
                    return crate::picker::close_picker(self);
                }
                if self.client.state().selected.is_none()
                    || (tab == Tab::Stickers && !self.client.state().can_pick_gifs())
                {
                    return Task::none();
                }
                crate::picker::open_picker(self, Target::Composer, tab)
            }
            Shortcut::UploadFile => crate::uploads::attach(self),
            Shortcut::RecordVoiceMessage => self.update(Message::Write(
                crate::composer::Event::Voice(crate::voice_note::Event::Shortcut),
            )),
            Shortcut::CreateThread => {
                if !self.client.app.can_start_threads() {
                    return Task::none();
                }
                self.client.dispatch(crate::thread::start_from(
                    backcord_core::application::ThreadFrom::PlusButton,
                ));
                Task::batch([
                    self.sync(),
                    iced::widget::operation::focus(crate::thread::FIRST),
                ])
            }
            Shortcut::CreateGroup => {
                self.update(Message::Switcher(crate::switcher::Event::OpenNewDm))
            }
            Shortcut::CreateServer => self.update(Message::Rail(crate::rail::Event::Join)),
            Shortcut::Combos => {
                self.combos = !self.combos;
                Task::none()
            }
            // Settings is recording these keys as a keybind.
            Shortcut::ToggleMute
            | Shortcut::ToggleDeafen
            | Shortcut::Soundboard
            | Shortcut::StartCall
            | Shortcut::Help
                if self.recording_keybind() =>
            {
                Task::none()
            }
            Shortcut::AnswerCall => {
                let ringing = crate::call::ringing(self.client.state())
                    .next()
                    .map(|room| room.id.clone());
                match ringing {
                    Some(room) => {
                        self.update(Message::Call(crate::call::Event::Answer(room, true)))
                    }
                    None => Task::none(),
                }
            }
            Shortcut::ToggleMute => {
                if bound(self, backcord_core::keybinds::Action::ToggleMute, "M") {
                    return Task::none();
                }
                self.update(Message::Account(crate::account::Event::Mute))
            }
            Shortcut::ToggleDeafen => {
                if bound(self, backcord_core::keybinds::Action::ToggleDeafen, "D") {
                    return Task::none();
                }
                self.update(Message::Account(crate::account::Event::Deafen))
            }
            Shortcut::Soundboard => {
                if !self.account.in_call
                    || self.win.settings.is_open()
                    || bound(self, backcord_core::keybinds::Action::Soundboard, "B")
                {
                    return Task::none();
                }
                crate::keybinds::run_action(self, backcord_core::keybinds::Action::Soundboard)
            }
            Shortcut::StartCall => {
                if self.win.settings.is_open() || !self.header.can_call || !self.header.can_join {
                    return Task::none();
                }
                self.update(Message::Call(crate::call::Event::Start(false)))
            }
            Shortcut::Help => self.update(Message::Bar(crate::window_bar::Event::Help)),
        }
    }

    /// The conversations the list shows, in its order, that a channel's
    /// keys step through: not voice channels or locked ones.
    fn listed(&self) -> Vec<&crate::sidebar::Room> {
        self.sidebar
            .rows
            .iter()
            .filter_map(|row| match row {
                crate::sidebar::SideRow::Room(room) if !room.voice && !room.locked => Some(&**room),
                _ => None,
            })
            .collect()
    }

    fn step_channel(&mut self, down: bool) -> Task<Message> {
        let listed = self.listed();
        let selected = self.client.state().selected.as_deref();
        let at = listed
            .iter()
            .position(|room| Some(room.id.as_str()) == selected);
        let next = match (at, down) {
            (None, _) if listed.is_empty() => return Task::none(),
            (None, true) => 0,
            (None, false) => listed.len() - 1,
            (Some(at), true) => (at + 1) % listed.len(),
            (Some(at), false) => (at + listed.len() - 1) % listed.len(),
        };
        let room = listed[next].id.clone();
        if Some(room.as_str()) == selected {
            return Task::none();
        }
        self.client.dispatch(Action::SelectRoom(room));
        self.sync()
    }

    /// The next or last unread conversation, or with `mentions` one that
    /// mentions this account: through the list on screen from the open
    /// one, then each place after it, the DMs then the servers in the
    /// rail's order, round to where it started.
    fn step_marked(&mut self, down: bool, mentions: bool) -> Task<Message> {
        let state = self.client.state();
        let wanted = |unread: bool, count: u64, muted: bool| {
            if mentions {
                count > 0
            } else {
                unread && !muted
            }
        };
        // Every place's conversations, in order, the one on screen as the
        // list shows it.
        let here = match &state.navigation {
            Navigation::DirectMessages | Navigation::Favorites => None,
            Navigation::Server(id) => Some(id.as_str()),
        };
        let rooms: std::collections::HashMap<&str, &backcord_core::chat::ChatRoom> = state
            .rooms
            .iter()
            .map(|room| (room.id.as_str(), &**room))
            .collect();
        let mut places: Vec<Option<&str>> = vec![None];
        places.extend(state.servers.iter().map(|server| Some(server.id.as_str())));
        let start = places.iter().position(|place| *place == here).unwrap_or(0);
        // Muted Badges can have the rail show a muted server's dot.
        let dots = crate::view_extras::MutedBadges::of(&self.layout.prefs).server_unread;
        let mut order: Vec<(String, bool)> = Vec::new();
        for step in 0..places.len() {
            let place = places[(start + step) % places.len()];
            if place == here {
                for room in self.listed() {
                    let count = rooms.get(room.id.as_str()).map_or(0, |room| room.mentions);
                    order.push((room.id.clone(), wanted(room.unread, count, room.muted)));
                }
                continue;
            }
            let ids: Vec<&str> = match place {
                None => state
                    .rooms
                    .iter()
                    .filter(|room| room.direct && !room.request)
                    .map(|room| room.id.as_str())
                    .collect(),
                Some(id) => state
                    .servers
                    .iter()
                    .find(|server| server.id == id)
                    .map(|server| server.channels.iter().map(String::as_str).collect())
                    .unwrap_or_default(),
            };
            // As on the rail, a muted server's channels and those the list
            // leaves out count only once they mention this account.
            let quiet = !dots
                && state
                    .servers
                    .iter()
                    .any(|server| server.muted && place == Some(server.id.as_str()));
            for id in ids {
                if let Some(room) = rooms.get(id)
                    && !room.voice
                    && !room.locked
                {
                    let unread =
                        room.unread > 0 && (room.mentions > 0 || !(quiet || room.unlisted));
                    order.push((room.id.clone(), wanted(unread, room.mentions, room.muted)));
                }
            }
        }
        let selected = state.selected.clone();
        let at = order
            .iter()
            .position(|(id, _)| Some(id) == selected.as_ref());
        let count = order.len();
        // With none of them open, the first comes first going down, and the
        // last going up.
        let at = at.unwrap_or(if down { count.saturating_sub(1) } else { 0 });
        let found = (1..=count)
            .map(|step| {
                if down {
                    (at + step) % count
                } else {
                    (at + count * 2 - step) % count
                }
            })
            .find(|&index| order[index].1)
            .map(|index| order[index].0.clone());
        let Some(room) = found.filter(|room| Some(room) != selected.as_ref()) else {
            return Task::none();
        };
        self.client.dispatch(Action::Open(room));
        self.sync()
    }

    /// The next or last server as the rail has them: those Server Pinner
    /// pins first, and none that Hide Servers hides.
    fn step_server(&mut self, down: bool) -> Task<Message> {
        let state = self.client.state();
        let hidden = crate::rail::hidden_servers(&self.layout.prefs);
        let pinned = crate::rail::pinned_servers(&self.layout.prefs);
        let mut places: Vec<Option<String>> = vec![None];
        let on_top = pinned
            .iter()
            .filter(|id| state.servers.iter().any(|server| server.id == **id));
        let others = state
            .servers
            .iter()
            .map(|server| &server.id)
            .filter(|id| !pinned.contains(id));
        places.extend(
            on_top
                .chain(others)
                .filter(|id| !hidden.contains(id))
                .map(|id| Some(id.clone())),
        );
        let here = match &state.navigation {
            Navigation::DirectMessages | Navigation::Favorites => None,
            Navigation::Server(id) => Some(id.clone()),
        };
        let at = places.iter().position(|place| *place == here).unwrap_or(0);
        let next = if down {
            (at + 1) % places.len()
        } else {
            (at + places.len() - 1) % places.len()
        };
        self.go_to(places[next].clone())
    }

    /// Ctrl+Alt+Right: from a server to the DMs, and from the DMs back to
    /// the server left last.
    fn previous_server(&mut self) -> Task<Message> {
        match self.client.state().navigation.clone() {
            // `App::sync` keeps the server left as the last one, however it
            // was left.
            Navigation::Server(_) => self.go_to(None),
            Navigation::DirectMessages | Navigation::Favorites => match self.last_server.clone() {
                Some(id)
                    if self
                        .client
                        .state()
                        .servers
                        .iter()
                        .any(|server| server.id == id) =>
                {
                    self.go_to(Some(id))
                }
                _ => Task::none(),
            },
        }
    }

    /// Opens a server, or with `None` the DMs, as the rail does.
    fn go_to(&mut self, place: Option<String>) -> Task<Message> {
        match place {
            Some(id) => self.update(Message::Rail(crate::rail::Event::Server(id))),
            None => self.update(Message::Rail(crate::rail::Event::Home)),
        }
    }

    /// The open conversation marked read, if it has anything unread.
    pub fn mark_channel_read(&mut self) -> Task<Message> {
        let state = self.client.state();
        let Some(room) = state.selected.clone() else {
            return Task::none();
        };
        let unread = state
            .rooms
            .iter()
            .any(|each| each.id == room && (each.unread > 0 || each.mentions > 0));
        if !unread {
            return Task::none();
        }
        self.client.dispatch(Action::MarkRead(room));
        self.sync()
    }

    /// Shift+Escape: every channel of the open server marked read.
    pub fn mark_server_read(&mut self) -> Task<Message> {
        let Navigation::Server(server) = self.client.state().navigation.clone() else {
            return Task::none();
        };
        self.client.dispatch(Action::MarkRead(server));
        self.sync()
    }
}

/// Keyboard Combos' width.
const WIDTH: f32 = 720.0;

/// One of Keyboard Combos' rows: what it does, in Discord's words, and its
/// keys.
type Combo = (&'static str, &'static [&'static str]);

/// What Keyboard Combos lists, those BACKCORD has, under headings.
fn combos() -> Vec<(&'static str, Vec<Combo>)> {
    let mut messages: Vec<Combo> = vec![
        ("Edit Message", &["E"]),
        ("Delete Message", &["Delete"]),
        ("Add Reaction", &["+"]),
        ("Reply", &["R"]),
        ("Forward Message", &["F"]),
        ("Copy Text", &["C"]),
        ("Mark Unread", &["Alt", "Enter"]),
    ];
    // The plug-ins' keys, while they're on.
    if backcord_core::quick_tools::quick_delete() {
        messages.push(("Delete your last message", &["Ctrl", "Shift", "Delete"]));
    }
    if backcord_core::quick_tools::convert_times() {
        messages.push(("Turn written times into timestamps", &["Alt", "T"]));
    }
    vec![
        (
            "NAVIGATION",
            vec![
                ("Navigate between servers", &["Ctrl", "Alt", "↑", "↓"]),
                ("Navigate between channels", &["Alt", "↑", "↓"]),
                (
                    "Navigate between unread channels",
                    &["Alt", "Shift", "↑", "↓"],
                ),
                (
                    "Navigate between unread channels with mentions",
                    &["Ctrl", "Shift", "Alt", "↑", "↓"],
                ),
                (
                    "Navigate forward and backward in page history",
                    &["Alt", "←", "→"],
                ),
                ("Toggle between last server and DMs", &["Ctrl", "Alt", "→"]),
                ("Navigate to current call", &["Ctrl", "Shift", "Alt", "V"]),
                ("Toggle QuickSwitcher", &["Ctrl", "K"]),
                ("Toggle Command Palette", &["Ctrl", "Shift", "K"]),
                ("Search", &["Ctrl", "F"]),
                ("Move between the lists, messages and composer", &["F6"]),
                ("Create or join a server", &["Ctrl", "Shift", "N"]),
                ("Create a private group", &["Ctrl", "Shift", "T"]),
            ],
        ),
        (
            "VOICE AND VIDEO",
            vec![
                ("Toggle Mute", &["Ctrl", "Shift", "M"]),
                ("Toggle Deafen", &["Ctrl", "Shift", "D"]),
                ("Open Soundboard", &["Ctrl", "Shift", "B"]),
                ("Start Voice Call", &["Ctrl", "'"]),
                ("Answer Incoming Call", &["Ctrl", "Enter"]),
            ],
        ),
        (
            "CHAT",
            vec![
                ("Mark channel as read", &["Esc"]),
                ("Mark server read", &["Shift", "Esc"]),
                ("Jump to oldest unread message", &["Shift", "Page Up"]),
                ("Toggle pins popout", &["Ctrl", "P"]),
                ("Toggle inbox popout", &["Ctrl", "I"]),
                ("Mark top inbox channel read", &["Ctrl", "Shift", "E"]),
                ("Toggle channel member list", &["Ctrl", "U"]),
                ("Toggle emoji picker", &["Ctrl", "E"]),
                ("Toggle GIF picker", &["Ctrl", "G"]),
                ("Toggle sticker picker", &["Ctrl", "S"]),
                ("Upload a file", &["Ctrl", "Shift", "U"]),
                ("Record a voice message", &["Alt", "R"]),
                ("Create a thread", &["Ctrl", "Shift", "Alt", "N"]),
            ],
        ),
        ("SELECTED MESSAGE", messages),
        (
            "WINDOW",
            vec![
                ("Keyboard Combos", &["Ctrl", "/"]),
                ("Open context menu", &["Shift", "F10"]),
                ("Get Help", &["Ctrl", "Shift", "H"]),
            ],
        ),
    ]
}

/// A key as Discord's list draws it: its name on a small raised cap.
fn key_cap<'a>(ctx: Ctx<'a>, name: &'static str) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let (ground, edge, ink) = (theme.sunken, theme.edge, theme.text);
    container(text(tr(name)).size(12).font(SEMIBOLD).color(ink))
        .padding([2, 6])
        .style(move |_| container::Style {
            background: Some(ground.into()),
            border: crate::style::edge(edge, 4.0),
            ..Default::default()
        })
        .into()
}

/// Keyboard Combos over the dimmed window, while it's open: Discord's
/// title and line under it, then each shortcut with its keys under its
/// section's heading, in two columns.
pub fn view(ctx: Ctx<'_>, open: bool) -> Option<Element<'_, Message>> {
    if !open {
        return None;
    }
    let theme = ctx.look.theme;
    let close = Message::Combos(false);
    let line = |(what, keys): Combo| -> Element<'_, Message> {
        let mut caps = row![].spacing(4).align_y(Alignment::Center);
        for key in keys {
            caps = caps.push(key_cap(ctx, key));
        }
        row![
            text(tr(what))
                .size(14)
                .color(theme.secondary)
                .width(Length::Fill),
            caps
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    };
    let sections = combos();
    let half = sections.iter().map(|(_, rows)| rows.len()).sum::<usize>() / 2;
    let mut left = column![].spacing(20).width(Length::Fill);
    let mut right = column![].spacing(20).width(Length::Fill);
    let mut listed = 0;
    for (heading, rows) in sections {
        let count = rows.len();
        // Each section whole, in the column its middle falls in.
        let first = listed + count / 2 < half;
        let mut part = column![crate::form::heading(theme, tr(heading))].spacing(12);
        for each in rows {
            part = part.push(line(each));
        }
        if first {
            left = left.push(part);
        } else {
            right = right.push(part);
        }
        listed += count;
    }
    let body = vec![
        ctx.look.dialog_head(tr("Keyboard Combos"), close.clone()),
        text(tr(
            "Master these to be the greatest Discord Discord Revolution player",
        ))
        .size(14)
        .font(BOLD)
        .color(theme.muted)
        .into(),
        Space::new().height(4).into(),
        row![left, right].spacing(32).into(),
    ];
    Some(ctx.look.framed(body, WIDTH, close))
}

#[cfg(test)]
mod tests {
    use iced::keyboard::{Key, Modifiers, key::Named};

    use super::{Shortcut, of, passes, passes_ringing};

    fn with(ctrl: bool, alt: bool, shift: bool) -> Modifiers {
        let mut modifiers = Modifiers::empty();
        modifiers.set(Modifiers::CTRL, ctrl);
        modifiers.set(Modifiers::ALT, alt);
        modifiers.set(Modifiers::SHIFT, shift);
        modifiers
    }

    #[test]
    fn ctrl_enter_leaves_the_composer_only_while_a_call_rings() {
        let enter = Key::Named(Named::Enter);
        let ctrl = with(true, false, false);
        assert_eq!(of(&enter, ctrl), Some(Shortcut::AnswerCall));
        assert!(!passes(&enter, ctrl, false));
        assert!(passes_ringing(&enter, ctrl, false));
        for plain in [with(false, false, false), with(false, false, true)] {
            assert_eq!(of(&enter, plain), None);
            assert!(!passes_ringing(&enter, plain, false), "Enter sends");
        }
    }

    #[test]
    fn discords_default_keys_are_the_shortcuts() {
        let down = Key::Named(Named::ArrowDown);
        let up = Key::Named(Named::ArrowUp);
        assert_eq!(
            of(&down, with(false, true, false)),
            Some(Shortcut::Channel(true))
        );
        assert_eq!(
            of(&up, with(false, true, true)),
            Some(Shortcut::Unread(false))
        );
        assert_eq!(
            of(&up, with(true, true, true)),
            Some(Shortcut::Mention(false))
        );
        assert_eq!(
            of(&down, with(true, true, false)),
            Some(Shortcut::Server(true))
        );
        assert_eq!(
            of(&down, with(false, false, false)),
            None,
            "the arrows alone move"
        );
        let letter = |c: &str| Key::Character(c.into());
        assert_eq!(
            of(&letter("i"), with(true, false, false)),
            Some(Shortcut::Inbox)
        );
        assert_eq!(
            of(&letter("E"), with(true, false, true)),
            Some(Shortcut::MarkTopInboxRead)
        );
        assert_eq!(
            of(&letter("p"), with(true, false, false)),
            Some(Shortcut::Pins)
        );
        assert_eq!(
            of(&letter("U"), with(true, false, true)),
            Some(Shortcut::UploadFile)
        );
        assert_eq!(
            of(&letter("r"), with(false, true, false)),
            Some(Shortcut::RecordVoiceMessage)
        );
        assert_eq!(
            of(&letter("N"), with(true, true, true)),
            Some(Shortcut::CreateThread)
        );
        // Ctrl+/, also where / needs Shift, as on an Italian keyboard.
        assert_eq!(
            of(&letter("/"), with(true, false, false)),
            Some(Shortcut::Combos)
        );
        assert_eq!(
            of(&letter("/"), with(true, false, true)),
            Some(Shortcut::Combos)
        );
        assert_eq!(
            of(&Key::Named(Named::PageUp), with(false, false, true)),
            Some(Shortcut::JumpToFirstUnread)
        );
    }

    #[test]
    fn the_calls_keys_are_heard_anywhere_only_with_shift_as_discords() {
        assert_eq!(super::anywhere('m', true), Some(Shortcut::ToggleMute));
        assert_eq!(super::anywhere('d', true), Some(Shortcut::ToggleDeafen));
        assert_eq!(super::anywhere('b', false), None, "bold, in a field");
        assert_eq!(super::anywhere('\'', false), Some(Shortcut::StartCall));
    }

    #[test]
    fn a_field_keeps_its_own_keys_and_formats_a_selection() {
        let letter = |c: &str| Key::Character(c.into());
        let ctrl = with(true, false, false);
        assert!(
            !passes(&letter("e"), ctrl, false),
            "the field's emoji picker"
        );
        assert!(!passes(&letter("a"), ctrl, false));
        assert!(passes(&letter("i"), ctrl, false), "the inbox");
        assert!(!passes(&letter("i"), ctrl, true), "italic");
        assert!(passes(
            &Key::Named(Named::ArrowUp),
            with(false, true, false),
            false
        ));
        assert!(!passes(
            &Key::Named(Named::ArrowUp),
            Modifiers::empty(),
            false
        ));
    }
}
