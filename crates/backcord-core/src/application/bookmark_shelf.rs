//! The folders of the inbox's Bookmarks and Pin for Me, off until their
//! switches in Settings › Chat: which folder each bookmark is in, and the
//! messages pinned on top of a chat for this account alone. Both are kept on
//! this computer only, encrypted (`backcord_discord::cache`'s
//! `BookmarkShelf`), and Discord hears of neither. A pin is a copy of the
//! message as it was, as a Private Bookmark is.

use super::{birthdays::Birthday, bookmarks::inbox_line, *};
use crate::chat::Bookmark;

/// The most messages Pin for Me pins in one chat.
const PINS_FOR_ME: usize = 50;
/// The most folders, and the longest name of one, in characters.
const BOOKMARK_FOLDERS: usize = 50;
pub const FOLDER_NAME: usize = 32;

/// The folders and pins of this account, as this computer keeps them, and
/// the birthdays it wrote (`birthdays.rs`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shelf {
    /// The folders' names, in the order they were made.
    pub folders: Vec<String>,
    /// The bookmarks in a folder: their item, and its name.
    placed: Vec<(String, String)>,
    /// The messages pinned, the latest first.
    pins: Vec<Bookmark>,
    /// People's birthdays, by their Discord id; how many days before them
    /// a reminder comes too; and the day whose reminders were shown last,
    /// with which: whose, and how many days before.
    pub(super) birthdays: Vec<(String, Birthday)>,
    pub(super) birthdays_ahead: Vec<u8>,
    pub(super) birthdays_told: Option<chrono::NaiveDate>,
    pub(super) birthdays_told_of: Vec<(String, u8)>,
    /// The account they were read for, or are being.
    read_for: Option<String>,
    /// They came from disk for it.
    known: bool,
    /// The last read of them couldn't.
    failed: bool,
    /// The number of the read on its way ([`super::bookmarks::next_read`]),
    /// and whether they changed here since it was asked for.
    asked: Option<u64>,
    changed: bool,
}

/// What's asked of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShelfInput {
    /// Read them, unless they were for this account; `again` as another
    /// window may have changed them.
    Read { again: bool },
    /// Pin the message `item` of a chat on screen, or unpin it.
    Pin { item: String, pinned: bool },
    /// Make a folder, with the bookmark `item` in it.
    NewFolder { name: String, item: Option<String> },
    /// Take a folder away; its bookmarks stay, in none.
    DeleteFolder(String),
    /// Put a bookmark in a folder, or in none.
    Place {
        item: String,
        folder: Option<String>,
    },
    /// Keep someone's birthday, or forget it.
    Birthday { user: String, day: Option<Birthday> },
    /// Remind of birthdays `days` before too, or no longer.
    BirthdayAhead { days: u8, on: bool },
    /// These reminders were shown that day: whose, and how many days before.
    BirthdaysTold {
        day: chrono::NaiveDate,
        of: Vec<(String, u8)>,
    },
}

/// A change to them, the same here and on disk, which another window may
/// have changed since. Made twice, it does what it does once.
#[derive(Clone)]
pub(super) enum Change {
    Pin(Box<Bookmark>),
    Unpin(String),
    NewFolder(String, Option<String>),
    DeleteFolder(String),
    Place(String, Option<String>),
    Birthday(String, Option<Birthday>),
    BirthdayAhead(u8, bool),
    BirthdaysTold(chrono::NaiveDate, Vec<(String, u8)>),
}

impl Change {
    /// Whether it's to the birthdays, which have a file of their own.
    #[cfg(feature = "discord")]
    fn of_birthdays(&self) -> bool {
        matches!(
            self,
            Self::Birthday(..) | Self::BirthdayAhead(..) | Self::BirthdaysTold(..)
        )
    }
}

impl Shelf {
    /// The folder the bookmark `item` is in.
    pub fn folder_of(&self, item: &str) -> Option<&str> {
        self.placed
            .iter()
            .rev()
            .find(|(placed, _)| placed == item)
            .map(|(_, folder)| folder.as_str())
    }

    /// Whether the message `item` is pinned.
    pub fn pinned(&self, item: &str) -> bool {
        self.pins.iter().any(|pin| pin.item == item)
    }

    /// The read on its way doesn't come: the account's first is asked for
    /// again.
    pub(super) fn stopped(&mut self) {
        if self.asked.take().is_some() && !self.known {
            self.read_for = None;
        }
    }

    fn change(&mut self, change: &Change) {
        match change {
            Change::Pin(pin) => {
                self.pins.retain(|known| known.item != pin.item);
                self.pins.insert(0, Bookmark::clone(pin));
            }
            Change::Unpin(item) => self.pins.retain(|known| known.item != *item),
            Change::NewFolder(name, item) => {
                if !self.folders.contains(name) {
                    self.folders.push(name.clone());
                }
                if let Some(item) = item {
                    self.place(item, Some(name));
                }
            }
            Change::DeleteFolder(name) => {
                self.folders.retain(|folder| folder != name);
                self.placed.retain(|(_, folder)| folder != name);
            }
            Change::Place(item, folder) => self.place(item, folder.as_deref()),
            Change::Birthday(user, birthday) => {
                self.birthdays.retain(|(known, _)| known != user);
                if let Some(birthday) = birthday
                    && self.birthdays.len() < super::birthdays::MOST
                {
                    self.birthdays.push((user.clone(), *birthday));
                }
            }
            Change::BirthdayAhead(days, on) => {
                self.birthdays_ahead.retain(|known| known != days);
                if *on {
                    self.birthdays_ahead.push(*days);
                }
            }
            Change::BirthdaysTold(day, of) => {
                if self.birthdays_told != Some(*day) {
                    self.birthdays_told = Some(*day);
                    self.birthdays_told_of.clear();
                }
                for one in of {
                    if !self.birthdays_told_of.contains(one) {
                        self.birthdays_told_of.push(one.clone());
                    }
                }
            }
        }
    }

    /// Whether what this account has is here: read from disk, or there's
    /// nothing to read.
    pub(super) fn came(&self) -> bool {
        self.known || (self.read_for.is_some() && self.asked.is_none() && !self.failed)
    }

    /// Whether they couldn't be read the last time, so they're to be asked
    /// for again.
    pub fn failed(&self) -> bool {
        self.failed
    }

    fn place(&mut self, item: &str, folder: Option<&str>) {
        self.placed.retain(|(placed, _)| placed != item);
        if let Some(folder) = folder.filter(|folder| self.folders.iter().any(|one| one == folder)) {
            self.placed.push((item.to_owned(), folder.to_owned()));
        }
    }

    #[cfg(feature = "discord")]
    pub(super) fn from_kept(kept: backcord_discord::cache::BookmarkShelf) -> Self {
        let mut pins: Vec<Bookmark> = Vec::with_capacity(kept.pins.len());
        // Two logins' joined may have one twice.
        for pin in kept.pins {
            if !pins.iter().any(|known| known.item == pin.item) {
                pins.push(super::bookmarks::private_bookmark(pin));
            }
        }
        pins.sort_by_key(|pin| std::cmp::Reverse(pin.saved_at));
        let mut folders: Vec<String> = Vec::with_capacity(kept.folders.len());
        for folder in kept.folders {
            if !folders.contains(&folder) {
                folders.push(folder);
            }
        }
        Self {
            folders,
            placed: kept.placed,
            pins,
            ..Self::default()
        }
    }

    /// These with the birthdays `kept`.
    #[cfg(feature = "discord")]
    pub(super) fn with_birthdays(self, kept: backcord_discord::cache::KeptBirthdays) -> Self {
        let mut birthdays: Vec<(String, Birthday)> = Vec::with_capacity(kept.birthdays.len());
        // Two logins' joined may have someone twice: the last holds.
        for (user, day) in kept.birthdays {
            if let Some(birthday) = Birthday::parse(&day) {
                birthdays.retain(|(known, _)| *known != user);
                birthdays.push((user, birthday));
            }
        }
        Self {
            birthdays,
            birthdays_ahead: kept.ahead,
            birthdays_told: kept.told.and_then(|day| day.parse().ok()),
            birthdays_told_of: kept.told_of,
            ..self
        }
    }

    /// The birthdays, as their file has them.
    #[cfg(feature = "discord")]
    pub(super) fn kept_birthdays(self) -> backcord_discord::cache::KeptBirthdays {
        backcord_discord::cache::KeptBirthdays {
            birthdays: self
                .birthdays
                .into_iter()
                .map(|(user, birthday)| (user, birthday.written()))
                .collect(),
            ahead: self.birthdays_ahead,
            told: self.birthdays_told.map(|day| day.to_string()),
            told_of: self.birthdays_told_of,
        }
    }

    #[cfg(feature = "discord")]
    pub(super) fn kept(self) -> backcord_discord::cache::BookmarkShelf {
        backcord_discord::cache::BookmarkShelf {
            folders: self.folders,
            placed: self.placed,
            pins: self
                .pins
                .iter()
                .map(super::bookmarks::private_kept)
                .collect(),
        }
    }
}

impl AppState {
    /// Whether the folders and pins are still to be read for this account.
    pub fn shelf_unread(&self) -> bool {
        !self.preview
            && self.discord_user.is_some()
            && self.bookmarks.shelf.read_for != self.discord_user
    }

    /// Pin for Me's messages of `room`, the latest pinned first. In the chat
    /// on screen, one that belongs among the messages loaded and isn't there
    /// any more, as it was deleted or is hidden, stays out.
    pub fn pins_for_me(&self, room: &str) -> Vec<&Bookmark> {
        let here = self.selected.as_deref() == Some(room);
        let order = |message: &Arc<ChatMessage>| discord::item_order(&message.item);
        let loaded = here
            .then(|| {
                let first = self.messages.iter().find_map(order)?;
                let last = self.messages.iter().rev().find_map(order)?;
                Some(first..=last)
            })
            .flatten();
        self.bookmarks
            .shelf
            .pins
            .iter()
            .filter(|pin| pin.room == room)
            .filter(|pin| {
                let (Some(loaded), Some(at)) = (&loaded, discord::item_order(&pin.item)) else {
                    return true;
                };
                !loaded.contains(&at)
                    || self.messages.iter().any(|message| message.item == pin.item)
            })
            .collect()
    }

    /// Whether a message's menu offers Pin for Me, or its undoing: on those
    /// it offers Bookmark Message on.
    pub fn pins_message_for_me(&self, item: &str) -> bool {
        self.bookmarks.shelf.pinned(item) || self.bookmarks_message(item)
    }
}

impl Application {
    /// Does what's asked of the bookmarks' folders and Pin for Me.
    pub(super) fn shelf(&mut self, input: ShelfInput) -> Vec<Effect> {
        let again = matches!(input, ShelfInput::Read { again: true });
        let read: Vec<Effect> = self.read_shelf(again).into_iter().collect();
        if let Some(change) = super::birthdays::change(&input) {
            self.change_shelf(&change);
            return read;
        }
        let change = match input {
            ShelfInput::Read { .. }
            | ShelfInput::Birthday { .. }
            | ShelfInput::BirthdayAhead { .. }
            | ShelfInput::BirthdaysTold { .. } => return read,
            ShelfInput::Pin {
                item,
                pinned: false,
            } => Change::Unpin(item),
            ShelfInput::Pin { item, pinned: true } => {
                let state = &self.state;
                let (Some(room), Some(message), true) = (
                    state.room_of(&item).cloned(),
                    state.message(&item),
                    state.bookmarks_message(&item),
                ) else {
                    return read;
                };
                let pins = &state.bookmarks.shelf.pins;
                if pins.iter().filter(|pin| pin.room == room).count() >= PINS_FOR_ME {
                    self.state.notice =
                        Some("You can pin at most 50 messages for yourself in a chat.".into());
                    return read;
                }
                Change::Pin(Box::new(Bookmark {
                    message: Some(inbox_line(&room, message)),
                    room,
                    item,
                    saved_at: crate::clock::now_ms(),
                    due_at: None,
                }))
            }
            ShelfInput::NewFolder { name, item } => {
                let name: String = name.trim().chars().take(FOLDER_NAME).collect();
                let name = name.trim_end().to_owned();
                let folders = &self.state.bookmarks.shelf.folders;
                // One there already, however it's written, takes the bookmark.
                let known = folders
                    .iter()
                    .find(|folder| folder.to_lowercase() == name.to_lowercase())
                    .cloned();
                if name.is_empty() || (known.is_none() && folders.len() >= BOOKMARK_FOLDERS) {
                    return read;
                }
                Change::NewFolder(known.unwrap_or(name), item)
            }
            ShelfInput::DeleteFolder(name) => Change::DeleteFolder(name),
            ShelfInput::Place { item, folder } => Change::Place(item, folder),
        };
        self.change_shelf(&change);
        read
    }

    /// Has them read from disk for this account, once, or `again`, off the
    /// window's thread, which a file another program holds kept waiting.
    /// [`Event::KeptShelf`] follows.
    pub(super) fn read_shelf(&mut self, again: bool) -> Option<Effect> {
        if self.state.preview || !(again || self.state.shelf_unread()) {
            return None;
        }
        // Another account's never show in this one.
        if self.state.shelf_unread() {
            self.state.bookmarks.shelf = Shelf::default();
        }
        self.state
            .bookmarks
            .shelf
            .read_for
            .clone_from(&self.state.discord_user);
        #[cfg(feature = "discord")]
        if backcord_discord::cache::keeps_files() {
            return Some(self.ask_shelf());
        }
        // Without the key they can't be read yet, which isn't having none.
        // The core's tests keep no files.
        #[cfg(feature = "discord")]
        {
            self.state.bookmarks.shelf.failed = !cfg!(test);
        }
        None
    }

    #[cfg(feature = "discord")]
    pub(super) fn ask_shelf(&mut self) -> Effect {
        let number = super::bookmarks::next_read();
        let shelf = &mut self.state.bookmarks.shelf;
        shelf.asked = Some(number);
        shelf.changed = false;
        shelf.failed = false;
        Effect::Backend(Command::Discord(DiscordCommand::KeptShelf(number)))
    }

    /// They came from disk. What couldn't be read stays as it is here, and
    /// is tried again: the window asks while [`Shelf::failed`].
    #[cfg(feature = "discord")]
    pub(super) fn shelf_came(&mut self, number: u64, kept: Option<Shelf>) -> Vec<Effect> {
        let shelf = &mut self.state.bookmarks.shelf;
        // Another account's, or an earlier read's.
        if shelf.asked != Some(number) {
            return vec![];
        }
        shelf.asked = None;
        // A change made meanwhile may not be in what was read.
        if shelf.changed {
            return vec![self.ask_shelf()];
        }
        shelf.failed = kept.is_none();
        if let Some(kept) = kept {
            *shelf = Shelf {
                read_for: shelf.read_for.take(),
                known: true,
                ..kept
            };
        }
        vec![]
    }

    /// Makes `change` here at once, and on disk soon, off the window's thread,
    /// to what the disk has by then; [`super::on_not_kept`] says when it can't.
    /// With no login to keep it for, it isn't made, and a notice says so.
    fn change_shelf(&mut self, change: &Change) {
        #[cfg(feature = "discord")]
        if !self.state.preview {
            let made = change.clone();
            let taken = if made.of_birthdays() {
                backcord_discord::cache::change_birthdays_soon(move |kept| {
                    let mut shelf = Shelf::default().with_birthdays(std::mem::take(kept));
                    shelf.change(&made);
                    *kept = shelf.kept_birthdays();
                })
            } else {
                backcord_discord::cache::change_bookmark_shelf_soon(move |kept| {
                    let mut shelf = Shelf::from_kept(std::mem::take(kept));
                    shelf.change(&made);
                    *kept = shelf.kept();
                })
            };
            if !super::to_do::taken(taken) {
                self.state.notice = Some(super::to_do::NOT_TAKEN.into());
                return;
            }
        }
        self.state.bookmarks.shelf.change(change);
        self.state.bookmarks.shelf.changed = true;
    }
}

/// The folders, pins and birthdays on disk for the login now, or none when
/// some can't be read. It reads the disk, and tries again for a while: never on the
/// window's thread.
#[cfg(feature = "discord")]
pub(crate) fn kept_shelf() -> Option<Shelf> {
    let shelf = Shelf::from_kept(backcord_discord::cache::read_bookmark_shelf()?);
    Some(shelf.with_birthdays(backcord_discord::cache::read_birthdays()?))
}
