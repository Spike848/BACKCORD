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
        Key::Named(Named::PageDown) if shift && !ctrl && !alt => Some(Shortcut::MarkChannelRead),
        Key::Named(Named::PageUp) if shift && !ctrl && !alt => Some(Shortcut::JumpToFirstUnread),
        Key::Character(typed) => {
            let typed = typed.to_lowercase();
            match (typed.as_str(), ctrl, alt, shift) {
                ("/", true, false, _) => Some(Shortcut::Combos),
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

/// Whether a composer's field leaves `key` to the window, given whether
/// text is selected in it ([`backcord_iced_kit::field::Passes`]).
pub fn passes(key: &Key, modifiers: Modifiers, selected: bool) -> bool {
    match of(key, modifiers) {
        // The field opens the emoji picker itself.
        None | Some(Shortcut::Emoji) => false,
        // Ctrl+I and Ctrl+U make the selection italic or underlined.
        Some(Shortcut::Inbox | Shortcut::Members) => !selected,
        Some(_) => true,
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
            for id in ids {
                if let Some(room) = rooms.get(id)
                    && !room.voice
                    && !room.locked
                {
                    order.push((
                        room.id.clone(),
                        wanted(room.unread > 0, room.mentions, room.muted),
                    ));
                }
            }
        }
        let selected = state.selected.clone();
        let at = order
            .iter()
            .position(|(id, _)| Some(id) == selected.as_ref())
            .unwrap_or(0);
        let count = order.len();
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

    fn step_server(&mut self, down: bool) -> Task<Message> {
        let state = self.client.state();
        let mut places: Vec<Option<String>> = vec![None];
        places.extend(state.servers.iter().map(|server| Some(server.id.clone())));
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
            Navigation::Server(id) => {
                self.last_server = Some(id);
                self.go_to(None)
            }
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
        if let Navigation::Server(id) = &self.client.state().navigation {
            self.last_server = Some(id.clone());
        }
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

/// The rows Keyboard Combos lists: what each does, in Discord's words, and
/// its keys, those BACKCORD has.
fn combos() -> Vec<(&'static str, &'static [&'static str])> {
    let mut rows: Vec<(&'static str, &'static [&'static str])> = vec![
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
        ("Mark channel as read", &["Esc"]),
        ("Mark server read", &["Shift", "Esc"]),
        ("Jump to oldest unread message", &["Shift", "Page Up"]),
        ("Toggle QuickSwitcher", &["Ctrl", "K"]),
        ("Toggle Command Palette", &["Ctrl", "Shift", "K"]),
        ("Create a private group", &["Ctrl", "Shift", "T"]),
        ("Create or join a server", &["Ctrl", "Shift", "N"]),
        ("Create a thread", &["Ctrl", "Shift", "Alt", "N"]),
        ("Toggle pins popout", &["Ctrl", "P"]),
        ("Toggle inbox popout", &["Ctrl", "I"]),
        ("Mark top inbox channel read", &["Ctrl", "Shift", "E"]),
        ("Toggle channel member list", &["Ctrl", "U"]),
        ("Toggle emoji picker", &["Ctrl", "E"]),
        ("Toggle GIF picker", &["Ctrl", "G"]),
        ("Toggle sticker picker", &["Ctrl", "S"]),
        ("Upload a file", &["Ctrl", "Shift", "U"]),
        ("Record a voice message", &["Alt", "R"]),
        ("Search", &["Ctrl", "F"]),
        ("Open context menu", &["Shift", "F10"]),
        ("Edit Message", &["E"]),
        ("Delete Message", &["Delete"]),
        ("Add Reaction", &["+"]),
        ("Reply", &["R"]),
        ("Forward Message", &["F"]),
        ("Copy Text", &["C"]),
        ("Mark Unread", &["Alt", "Enter"]),
        ("Keyboard Combos", &["Ctrl", "/"]),
    ];
    // The plug-ins' keys, while they're on.
    if backcord_core::quick_tools::quick_delete() {
        rows.push(("Delete your last message", &["Ctrl", "Shift", "Delete"]));
    }
    if backcord_core::quick_tools::convert_times() {
        rows.push(("Turn written times into timestamps", &["Alt", "T"]));
    }
    rows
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
/// title and line under it, then each shortcut with its keys, in two
/// columns.
pub fn view(ctx: Ctx<'_>, open: bool) -> Option<Element<'_, Message>> {
    if !open {
        return None;
    }
    let theme = ctx.look.theme;
    let close = Message::Combos(false);
    let line = |(what, keys): (&'static str, &'static [&'static str])| -> Element<'_, Message> {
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
    let rows = combos();
    let half = rows.len().div_ceil(2);
    let mut left = column![].spacing(12).width(Length::Fill);
    let mut right = column![].spacing(12).width(Length::Fill);
    for (index, each) in rows.into_iter().enumerate() {
        if index < half {
            left = left.push(line(each));
        } else {
            right = right.push(line(each));
        }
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

    use super::{Shortcut, of, passes};

    fn with(ctrl: bool, alt: bool, shift: bool) -> Modifiers {
        let mut modifiers = Modifiers::empty();
        modifiers.set(Modifiers::CTRL, ctrl);
        modifiers.set(Modifiers::ALT, alt);
        modifiers.set(Modifiers::SHIFT, shift);
        modifiers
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
