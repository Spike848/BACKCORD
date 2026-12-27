//! Bookmarks and reminders, as Discord's client has them: Bookmark Message
//! and Remind Me in a message's menu, the inbox's Bookmarks listing those
//! bookmarked, the newest first, and its Reminders those with a reminder,
//! the soonest due first, with Mark Complete and Snooze Reminder; Remove
//! Bookmark there or in the menu. Discord keeps them for the account, as
//! saved messages, a reminder being one with a time it's due; they're
//! fetched once in each session with Discord, so the menu knows which
//! messages are saved, again as the inbox's Bookmarks or Reminders opens,
//! and follow SAVED_MESSAGE_CREATE and SAVED_MESSAGE_DELETE from the
//! account's other devices. A reminder that comes due while BACKCORD runs notifies. See
//! "Bookmarks" and "Reminders" in docs/discord/messages.md.

use super::*;
use crate::chat::Bookmark;

/// The window looks for reminders come due every 10 seconds from
/// [`REMINDER_NEAR`] before one is: this long without a look, in
/// milliseconds, and the computer may have slept.
const LOOKS_STOPPED: u64 = 30_000;

/// How long before a reminder is due, in milliseconds, the window's looks
/// for it begin. The first comes after a while without any, which has
/// reminders wait [`SETTLE`]: that's over before this one is due.
const REMINDER_NEAR: u64 = 40_000;

/// Whether the window looks, at `now`, for the reminder due at `due`.
pub fn reminder_near(due: u64, now: u64) -> bool {
    due <= now.saturating_add(REMINDER_NEAR)
}

/// Whether the clock was put back since `then`, a time it had shown: by more
/// than the moment a clock kept in step goes back at times.
fn put_back(then: u64, now: u64) -> bool {
    then > now.saturating_add(LOOKS_STOPPED)
}

/// How long after that reminders wait, in milliseconds: the connection may
/// be gone without a word, which takes the gateway some seconds to find,
/// and what the account's other devices changed comes only then.
const SETTLE: u64 = 15_000;

/// The account's bookmarks and reminders, as Discord last gave them, with
/// this device's changes since.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bookmarks {
    /// The newest saved first: bookmarks, and reminders, which have a
    /// `due_at`.
    pub list: Vec<Bookmark>,
    /// Asked for, and not come yet.
    pub loading: bool,
    pub error: Option<String>,
    /// Set Custom Reminder's dialog, while it's open.
    pub custom: Option<CustomReminder>,
    /// Fetched in [`Self::session`], or being fetched.
    asked: bool,
    /// The gateway session they were last fetched in: a new one doesn't say
    /// what other devices changed before it, as a resumed one does.
    session: Option<String>,
    /// Reminders due by this time, in Unix milliseconds, were told of, or
    /// were already due as the list first came.
    told: u64,
    /// When reminders were last looked at, and until when they wait after
    /// the looks stopped for a while; both in Unix milliseconds.
    looked: u64,
    hold_until: u64,
    /// Until when they wait for the list being fetched, from the first look
    /// that found it on its way.
    fetch_hold: Option<u64>,
    /// Those told of since `told`, which stays while the list may be
    /// behind: the item, and the second it was due, as one snoozed rings
    /// again.
    rung: std::collections::HashSet<(String, u64)>,
    /// Private Bookmarks, in Settings › Security: the items in `list` kept
    /// on this computer only, encrypted, which Discord never hears of.
    pub private: std::collections::HashSet<String>,
    /// Those kept on disk were read into `list`.
    private_read: bool,
    /// Those of `private` on disk, or soon to be, as this window last read or
    /// changed them: one gone from there since was taken away in another window.
    private_kept: std::collections::HashSet<String>,
    /// The number of the read of them on its way ([`next_read`]), and whether
    /// one was saved or taken away since it was asked for.
    private_asked: Option<u64>,
    private_changed: bool,
    /// Bookmark Folders' and Pin for Me's, kept on this computer only.
    pub shelf: Shelf,
    /// The saved searches and the inbox's To do, kept here only too.
    pub to_do: ToDo,
}

impl Bookmarks {
    /// No answer can come any more: a list on its way is asked for again
    /// once Discord is back.
    pub(super) fn stopped(&mut self) {
        if std::mem::take(&mut self.loading) {
            self.asked = false;
        }
        self.kept_stopped();
    }

    /// The reads from disk on their way don't come: they're asked for again.
    pub(super) fn kept_stopped(&mut self) {
        if self.private_asked.take().is_some() {
            self.private_read = false;
        }
        self.shelf.stopped();
        self.to_do.stopped();
    }

    /// Takes in the Private Bookmarks on disk now, which another window may
    /// have added to or taken from; whether any went.
    #[cfg(feature = "discord")]
    pub(super) fn follow_private(&mut self, kept: Vec<Bookmark>) -> bool {
        let on_disk = kept.iter().map(|kept| kept.item.clone()).collect();
        let before = std::mem::replace(&mut self.private_kept, on_disk);
        let mut went = false;
        for item in before.difference(&self.private_kept) {
            if self.private.remove(item) {
                went = true;
                // One with a reminder went to Discord, and stays listed.
                self.list
                    .retain(|listed| listed.item != *item || listed.due_at.is_some());
            }
        }
        self.take_private(kept);
        went
    }

    /// Takes in the Private Bookmarks kept on disk, among those listed.
    #[cfg(feature = "discord")]
    pub(super) fn take_private(&mut self, kept: Vec<Bookmark>) {
        for bookmark in kept {
            if self.private.insert(bookmark.item.clone()) {
                self.list.retain(|listed| listed.item != bookmark.item);
                self.list.push(bookmark);
            }
        }
        self.list
            .sort_by_key(|bookmark| std::cmp::Reverse(bookmark.saved_at));
    }
}

/// Set Custom Reminder's dialog: the message, and the day and time typed,
/// in this computer's time zone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CustomReminder {
    pub item: String,
    /// `YYYY-MM-DD` and `HH:MM`.
    pub date: String,
    pub time: String,
    /// The moment they were written from, in Unix milliseconds, until either
    /// is typed over: they alone don't tell apart an hour that comes twice.
    pub(super) at: Option<u64>,
    /// What's wrong with them, after Set Reminder.
    pub error: Option<&'static str>,
}

/// Remind Me's and Snooze Reminder's times, as Discord's client offers
/// them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReminderChoice {
    ThirtyMinutes,
    OneHour,
    FourHours,
    /// Tomorrow at 9:00.
    Tomorrow,
    /// Next Monday at 9:00.
    NextWeek,
}

impl ReminderChoice {
    pub const ALL: [Self; 5] = [
        Self::ThirtyMinutes,
        Self::OneHour,
        Self::FourHours,
        Self::Tomorrow,
        Self::NextWeek,
    ];

    /// When a reminder set at `now` (Unix milliseconds) is due, in Unix
    /// milliseconds: a day's time is this computer's.
    pub fn due(self, now: u64) -> u64 {
        use chrono::{Datelike, TimeZone};
        const MINUTE: u64 = 60_000;
        let days = match self {
            Self::ThirtyMinutes => return now + 30 * MINUTE,
            Self::OneHour => return now + 60 * MINUTE,
            Self::FourHours => return now + 240 * MINUTE,
            Self::Tomorrow => 1,
            Self::NextWeek => {
                let today = chrono::Local
                    .timestamp_millis_opt(i64::try_from(now).unwrap_or_default())
                    .single()
                    .map_or(0, |now| now.weekday().num_days_from_monday());
                7 - u64::from(today)
            }
        };
        let day = chrono::Local
            .timestamp_millis_opt(i64::try_from(now).unwrap_or_default())
            .single()
            .map(|now| now.date_naive() + chrono::Days::new(days));
        day.and_then(|day| day.and_hms_opt(9, 0, 0))
            .and_then(|at| chrono::Local.from_local_datetime(&at).earliest())
            .and_then(|at| u64::try_from(at.timestamp_millis()).ok())
            .unwrap_or(now + days * 24 * 60 * MINUTE)
    }
}

/// What's done to a message's reminder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReminderAction {
    /// Remind Me, Edit Reminder or Snooze Reminder: `item`'s reminder at
    /// one of Discord's times.
    Set {
        item: String,
        choice: ReminderChoice,
    },
    /// Mark Complete: the reminder taken away.
    Complete(String),
    /// Custom...: Set Custom Reminder's dialog for `item`, and what's
    /// typed in it, and its Set Reminder and Cancel.
    Custom(String),
    CustomDate(String),
    CustomTime(String),
    CustomSet,
    CustomCancel,
    /// Time passed: the reminders come due since tell of it.
    Due,
}

impl AppState {
    /// Whether the message `item` is bookmarked, without a reminder.
    pub fn bookmarked(&self, item: &str) -> bool {
        self.bookmarks
            .list
            .iter()
            .any(|bookmark| bookmark.item == item && bookmark.due_at.is_none())
    }

    /// The message `item`'s reminder, if it has one.
    pub fn reminder(&self, item: &str) -> Option<&Bookmark> {
        self.bookmarks
            .list
            .iter()
            .find(|bookmark| bookmark.item == item && bookmark.due_at.is_some())
    }

    /// The inbox's Bookmarks, the newest first, or its Reminders, the
    /// soonest due first.
    pub fn saved_messages(&self, reminders: bool) -> Vec<&Bookmark> {
        let mut list: Vec<&Bookmark> = self
            .bookmarks
            .list
            .iter()
            .filter(|bookmark| bookmark.due_at.is_some() == reminders)
            .collect();
        if reminders {
            list.sort_by_key(|bookmark| bookmark.due_at);
        }
        list
    }

    /// Whether a reminder is still to come due.
    pub fn reminders_ahead(&self) -> bool {
        self.next_reminder().is_some()
    }

    /// When the soonest reminder still to be told of is due, in Unix
    /// milliseconds: the window's clock looks for it as that nears
    /// ([`reminder_near`], [`ReminderAction::Due`]).
    pub fn next_reminder(&self) -> Option<u64> {
        self.next_reminder_after(self.bookmarks.told)
    }

    /// [`Self::next_reminder`] at `now`: with the clock put back since they
    /// were last told of, those from `now` on are still to be.
    pub fn next_reminder_at(&self, now: u64) -> Option<u64> {
        let told = self.bookmarks.told;
        self.next_reminder_after(if put_back(told, now) { now } else { told })
    }

    fn next_reminder_after(&self, told: u64) -> Option<u64> {
        self.bookmarks
            .list
            .iter()
            .filter_map(|bookmark| bookmark.due_at)
            .filter(|due| *due > told)
            .min()
    }

    /// Whether a message's menu offers Bookmark Message and Remind Me: a
    /// sent message in a Discord channel or DM, as Discord's client offers
    /// them.
    pub fn bookmarks_message(&self, item: &str) -> bool {
        self.message_link(item).is_some()
    }
}

impl Application {
    /// Fetches the bookmarks once in each gateway `session`, so a message's
    /// menu knows whether it's bookmarked, and a reminder changed on another
    /// device while Discord was away is known. A resumed session told of
    /// those itself.
    #[cfg_attr(
        not(feature = "discord"),
        allow(dead_code, reason = "only Discord uses it")
    )]
    pub(super) fn ask_bookmarks(&mut self, session: Option<String>) -> Vec<Effect> {
        if !self.state.discord_online || self.state.preview {
            return vec![];
        }
        let bookmarks = &mut self.state.bookmarks;
        if bookmarks.asked && bookmarks.session == session {
            return vec![];
        }
        bookmarks.session = session;
        self.load_bookmarks()
    }

    /// Asks Discord for the bookmarks, as the inbox's Bookmarks opens, and
    /// the disk for Private Bookmarks' own, which come first.
    pub(super) fn load_bookmarks(&mut self) -> Vec<Effect> {
        let bookmarks = &mut self.state.bookmarks;
        bookmarks.asked = true;
        if self.state.preview {
            return vec![];
        }
        bookmarks.loading = true;
        bookmarks.error = None;
        let mut effects: Vec<Effect> = self.read_private_bookmarks(true).into_iter().collect();
        effects.push(Effect::Backend(Command::Discord(DiscordCommand::Bookmarks)));
        effects
    }

    /// Bookmarks the message `item`, or takes its bookmark away.
    pub(super) fn bookmark(&mut self, item: String, saved: bool) -> Vec<Effect> {
        self.save_message(item, saved, None)
    }

    /// Has Private Bookmarks' messages read from disk, off the window's
    /// thread, which a file another program holds kept waiting: as the first
    /// is saved or taken away, so it's known which are, and `again` as
    /// Discord's list is asked for: another window on this folder may have
    /// changed them. [`Event::KeptBookmarks`] follows.
    fn read_private_bookmarks(&mut self, again: bool) -> Option<Effect> {
        let read = std::mem::replace(&mut self.state.bookmarks.private_read, true);
        if self.state.preview || (read && !again) {
            return None;
        }
        #[cfg(feature = "discord")]
        if backcord_discord::cache::keeps_files() {
            return Some(self.ask_private_bookmarks());
        }
        None
    }

    #[cfg(feature = "discord")]
    pub(super) fn ask_private_bookmarks(&mut self) -> Effect {
        let number = next_read();
        self.state.bookmarks.private_asked = Some(number);
        self.state.bookmarks.private_changed = false;
        Effect::Backend(Command::Discord(DiscordCommand::KeptBookmarks(number)))
    }

    /// Private Bookmarks' messages came from disk, or couldn't be read:
    /// those known stay then.
    #[cfg(feature = "discord")]
    pub(super) fn private_bookmarks_came(
        &mut self,
        number: u64,
        kept: Option<Vec<Bookmark>>,
    ) -> Vec<Effect> {
        let bookmarks = &mut self.state.bookmarks;
        // Another account's, or an earlier read's.
        if bookmarks.private_asked != Some(number) {
            return vec![];
        }
        bookmarks.private_asked = None;
        // One saved or taken away meanwhile may not be in what was read.
        if bookmarks.private_changed {
            return vec![self.ask_private_bookmarks()];
        }
        let went = kept.is_some_and(|kept| bookmarks.follow_private(kept));
        // Discord's list, there already, had left out its own of one that
        // went.
        if went && !bookmarks.loading && self.state.discord_online {
            return self.load_bookmarks();
        }
        vec![]
    }

    /// Reads from disk again what was read of the bookmarks for this account
    /// already, as it may have been nothing.
    pub(super) fn read_bookmarks_again(&mut self) -> Vec<Effect> {
        let mut effects = vec![];
        if self.state.bookmarks.private_read {
            effects.extend(self.read_private_bookmarks(true));
        }
        if !self.state.shelf_unread() {
            effects.extend(self.read_shelf(true));
        }
        if !self.state.to_do_unread() {
            effects.extend(self.read_to_do(true));
        }
        effects
    }

    /// Saves the message `item` as a bookmark, or with `due_at` (Unix
    /// milliseconds) a reminder, or takes it away (`saved` false): at once
    /// here, and undone if Discord says no. One saved already becomes the
    /// other, as Discord keeps one save a message. A saved message the
    /// inbox lists knows its room, even with the message no longer there.
    fn save_message(&mut self, item: String, saved: bool, due_at: Option<u64>) -> Vec<Effect> {
        let mut effects: Vec<Effect> = self.read_private_bookmarks(false).into_iter().collect();
        effects.extend(self.save_here(item, saved, due_at));
        effects
    }

    /// [`Self::save_message`], by what's known of the bookmarks.
    fn save_here(&mut self, item: String, saved: bool, due_at: Option<u64>) -> Vec<Effect> {
        let list = &mut self.state.bookmarks.list;
        let listed = list.iter().position(|bookmark| bookmark.item == item);
        // Private Bookmarks: a bookmark kept here only, or one kept so
        // taken away; a reminder is still Discord's.
        let private = match listed {
            Some(_) => self.state.bookmarks.private.contains(&item),
            None => saved && due_at.is_none() && crate::security::private_bookmarks(),
        };
        if private {
            return self.save_privately(item, saved, due_at);
        }
        let room = match listed {
            Some(at) => list[at].room.clone(),
            None if saved && self.state.bookmarks_message(&item) => {
                match self.state.room_of(&item) {
                    Some(room) => room.clone(),
                    None => return vec![],
                }
            }
            None => return vec![],
        };
        match (saved, listed) {
            (true, None) => {
                let message = self
                    .state
                    .message(&item)
                    .map(|message| inbox_line(&room, message));
                self.state.bookmarks.list.insert(
                    0,
                    Bookmark {
                        room: room.clone(),
                        item: item.clone(),
                        saved_at: crate::clock::now_ms(),
                        due_at,
                        message,
                    },
                );
            }
            (true, Some(at)) if self.state.bookmarks.list[at].due_at != due_at => {
                self.state.bookmarks.list[at].due_at = due_at;
            }
            (false, Some(at)) => {
                self.state.bookmarks.list.remove(at);
            }
            _ => return vec![],
        }
        if self.state.preview {
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::Bookmark {
                room,
                item,
                saved,
                due_at,
            },
        ))]
    }

    /// Private Bookmarks' side of [`Self::save_message`]: the list changed
    /// here and kept on disk, encrypted for the login. A reminder set on a
    /// private bookmark makes it Discord's, once Discord has it.
    fn save_privately(&mut self, item: String, saved: bool, due_at: Option<u64>) -> Vec<Effect> {
        let listed = self
            .state
            .bookmarks
            .list
            .iter()
            .position(|bookmark| bookmark.item == item);
        match (saved, listed, due_at) {
            (true, None, None) => {
                let Some(room) = self.state.room_of(&item).cloned() else {
                    return vec![];
                };
                let message = self
                    .state
                    .message(&item)
                    .map(|message| inbox_line(&room, message));
                self.state.bookmarks.list.insert(
                    0,
                    Bookmark {
                        room,
                        item: item.clone(),
                        saved_at: crate::clock::now_ms(),
                        due_at: None,
                        message,
                    },
                );
                self.state.bookmarks.private.insert(item.clone());
            }
            (false, Some(at), _) => {
                let gone = self.state.bookmarks.list.remove(at);
                self.state.bookmarks.private.remove(&item);
                self.keep_private_bookmark(&item);
                // Its reminder went to Discord, which hasn't answered yet.
                if gone.due_at.is_some() && !self.state.preview {
                    return vec![Effect::Backend(Command::Discord(
                        DiscordCommand::Bookmark {
                            room: gone.room,
                            item,
                            saved: false,
                            due_at: None,
                        },
                    ))];
                }
                return vec![];
            }
            // The private copy stays until Discord has the reminder: one it
            // refused would lose the bookmark.
            (true, Some(at), Some(_)) => {
                let bookmark = &mut self.state.bookmarks.list[at];
                bookmark.due_at = due_at;
                let room = bookmark.room.clone();
                if self.state.preview {
                    return vec![];
                }
                return vec![Effect::Backend(Command::Discord(
                    DiscordCommand::Bookmark {
                        room,
                        item,
                        saved: true,
                        due_at,
                    },
                ))];
            }
            _ => return vec![],
        }
        self.keep_private_bookmark(&item);
        vec![]
    }

    /// Keeps the Private Bookmark `item` on disk, encrypted for the login, or
    /// takes it from there when it isn't one any more. The rest stays as the
    /// disk has it, which another window may have changed, but for those of
    /// here an earlier write couldn't keep.
    fn keep_private_bookmark(&mut self, item: &str) {
        if self.state.preview {
            return;
        }
        #[cfg(not(feature = "discord"))]
        self.state.bookmarks.private_kept.remove(item);
        #[cfg(feature = "discord")]
        {
            let bookmarks = &mut self.state.bookmarks;
            bookmarks.private_changed = true;
            let unkept: Vec<_> = bookmarks
                .list
                .iter()
                .filter(|bookmark| {
                    bookmarks.private.contains(&bookmark.item)
                        && (bookmark.item == item
                            || !bookmarks.private_kept.contains(&bookmark.item))
                })
                .map(private_kept)
                .collect();
            let items: Vec<_> = unkept.iter().map(|kept| kept.item.clone()).collect();
            // Written off the window's thread, and tried again until it is.
            let (gone, written) = (item.to_owned(), items.clone());
            let keeps = backcord_discord::cache::change_private_bookmarks_soon(move |kept| {
                kept.retain(|kept| kept.item != gone && !written.contains(&kept.item));
                kept.extend(unkept.iter().cloned());
            });
            if keeps {
                bookmarks.private_kept.remove(item);
                bookmarks.private_kept.extend(items);
            }
        }
    }

    /// Remind Me and what follows it: a reminder set, moved, completed, or
    /// set at a time of one's own; or its coming due.
    pub(super) fn reminder_action(&mut self, action: ReminderAction) -> Vec<Effect> {
        let now = crate::clock::now_ms();
        match action {
            ReminderAction::Set { item, choice } => {
                self.save_message(item, true, Some(choice.due(now)))
            }
            ReminderAction::Complete(item) => match self.state.reminder(&item) {
                Some(_) => self.save_message(item, false, None),
                None => vec![],
            },
            ReminderAction::Custom(item) => {
                if self.state.reminder(&item).is_some() || self.state.bookmarks_message(&item) {
                    let at = self
                        .state
                        .reminder(&item)
                        .and_then(|reminder| reminder.due_at)
                        .unwrap_or(ReminderChoice::OneHour.due(now));
                    let at = server_events::whole_minute(at);
                    let (date, time) = server_events::local_date_time(
                        i64::try_from(at / 1000).unwrap_or_default(),
                    );
                    self.state.bookmarks.custom = Some(CustomReminder {
                        item,
                        date,
                        time,
                        at: Some(at),
                        error: None,
                    });
                }
                vec![]
            }
            ReminderAction::CustomDate(date) => {
                if let Some(custom) = &mut self.state.bookmarks.custom {
                    custom.date = date;
                    custom.at = None;
                    custom.error = None;
                }
                vec![]
            }
            ReminderAction::CustomTime(time) => {
                if let Some(custom) = &mut self.state.bookmarks.custom {
                    custom.time = time;
                    custom.at = None;
                    custom.error = None;
                }
                vec![]
            }
            ReminderAction::CustomSet => {
                let Some(custom) = &mut self.state.bookmarks.custom else {
                    return vec![];
                };
                let due = custom
                    .at
                    .or_else(|| server_events::local_ms_after(&custom.date, &custom.time, now));
                match due {
                    None => {
                        custom.error = Some("Enter a date as YYYY-MM-DD and a time as HH:MM.");
                        vec![]
                    }
                    Some(due) if due <= now => {
                        custom.error = Some("Pick a time in the future.");
                        vec![]
                    }
                    Some(due) => {
                        let item = std::mem::take(&mut custom.item);
                        self.state.bookmarks.custom = None;
                        self.save_message(item, true, Some(due))
                    }
                }
            }
            ReminderAction::CustomCancel => {
                self.state.bookmarks.custom = None;
                vec![]
            }
            ReminderAction::Due => self.reminders_due(now),
        }
    }

    /// Tells of each reminder come due since last asked, by `now`, unless
    /// Do Not Disturb holds them back; it stays in the inbox's Reminders.
    /// Just after the computer slept, or as the list is being fetched, they
    /// wait [`SETTLE`] at most, as one may have been completed on another
    /// device; then those known ring, online or not. While the list may be
    /// behind, `told` stays, so one made elsewhere that fell due meanwhile
    /// still rings once it's known.
    pub(super) fn reminders_due(&mut self, now: u64) -> Vec<Effect> {
        let away = !self.state.discord_online && !self.state.preview;
        let bookmarks = &mut self.state.bookmarks;
        let looked = std::mem::replace(&mut bookmarks.looked, now);
        // A clock that was ahead, set right: what was told of and the waits by
        // it would keep those due until then from ringing.
        if put_back(looked, now) || put_back(bookmarks.told, now) {
            bookmarks.told = bookmarks.told.min(now);
            bookmarks.rung.retain(|(_, due)| *due <= now / 1000);
            bookmarks.hold_until = 0;
            bookmarks.fetch_hold = None;
        }
        // Not twice in a row, or looks that come seldom would hold for good.
        if looked != 0
            && now.saturating_sub(looked) > LOOKS_STOPPED
            && bookmarks.hold_until <= looked
        {
            bookmarks.hold_until = now + SETTLE;
        }
        let fetching = if bookmarks.loading {
            now < *bookmarks.fetch_hold.get_or_insert(now + SETTLE)
        } else {
            bookmarks.fetch_hold = None;
            false
        };
        if fetching || now < bookmarks.hold_until {
            return vec![];
        }
        let told = bookmarks.told;
        let mut due = Vec::new();
        if told != 0 {
            for reminder in &bookmarks.list {
                if let Some(at) = reminder.due_at.filter(|at| *at > told && *at <= now)
                    && bookmarks.rung.insert((reminder.item.clone(), at / 1000))
                {
                    due.push(reminder.clone());
                }
            }
        }
        if !away && !bookmarks.loading {
            bookmarks.told = now;
            bookmarks.rung.clear();
        }
        if self.state.do_not_disturb() {
            return vec![];
        }
        due.into_iter()
            .map(|reminder| {
                let (body, english_body) = match &reminder.message {
                    Some(message) => (
                        chat::notification_text(&format!("{}: {}", message.author, message.text)),
                        false,
                    ),
                    None => (
                        "A message you set a reminder for could not be found.".to_owned(),
                        true,
                    ),
                };
                Effect::Notify(chat::Alert {
                    room: reminder.room,
                    title: "Reminder Due".into(),
                    body,
                    picture: None,
                    call: false,
                    mention: false,
                    relationship: false,
                    friend: None,
                    event: false,
                    notice: Some(chat::OwnNotice::Reminder),
                    english_body,
                })
            })
            .collect()
    }

    /// Discord's bookmarks came, or one changed here or elsewhere, or
    /// didn't.
    pub(super) fn bookmarks_event(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::Bookmarks(result) => {
                // Private Bookmarks' own stay among Discord's.
                let bookmarks = &mut self.state.bookmarks;
                bookmarks.loading = false;
                match result {
                    Ok(mut list) => {
                        let private = std::mem::take(&mut bookmarks.list)
                            .into_iter()
                            .filter(|bookmark| bookmarks.private.contains(&bookmark.item));
                        list.retain(|bookmark| !bookmarks.private.contains(&bookmark.item));
                        list.extend(private);
                        list.sort_by_key(|bookmark| std::cmp::Reverse(bookmark.saved_at));
                        bookmarks.list = list;
                        bookmarks.error = None;
                        if bookmarks.told == 0 {
                            bookmarks.told = crate::clock::now_ms();
                        }
                    }
                    Err(error) => bookmarks.error = Some(error),
                }
                vec![]
            }
            Event::SavedMessage { item, saved } => {
                let list = &mut self.state.bookmarks.list;
                let listed = list.iter().position(|bookmark| bookmark.item == item);
                match (saved, listed) {
                    (Some(mut saved), Some(at)) => {
                        // What Discord sends of a deleted message is none.
                        if saved.message.is_none() {
                            saved.message = list[at].message.take();
                        }
                        list[at] = saved;
                    }
                    (Some(saved), None) => list.insert(0, saved),
                    // Discord's went; a private one is only kept here, and
                    // stays.
                    (None, Some(at)) if !self.state.bookmarks.private.contains(&item) => {
                        list.remove(at);
                    }
                    (None, _) => {}
                }
                vec![]
            }
            // Discord has a private bookmark's reminder: it's Discord's now.
            Event::Bookmarked {
                item,
                saved: true,
                due_at: Some(_),
                result: Ok(()),
            } => {
                if self.state.bookmarks.private.remove(&item) {
                    self.keep_private_bookmark(&item);
                }
                vec![]
            }
            Event::Bookmarked {
                item,
                saved,
                due_at,
                result: Err(_),
            } => {
                // A private bookmark whose reminder Discord refused stays
                // the bookmark it was.
                let bookmarks = &mut self.state.bookmarks;
                if saved
                    && due_at.is_some()
                    && bookmarks.private.contains(&item)
                    && let Some(kept) = bookmarks.list.iter_mut().find(|kept| kept.item == item)
                {
                    kept.due_at = None;
                }
                self.state.notice = Some(match (saved, due_at) {
                    (true, Some(_)) => "Couldn't set the reminder. Try again.".into(),
                    (true, None) => "Couldn't bookmark the message. Try again.".into(),
                    (false, _) => "Couldn't remove the bookmark. Try again.".into(),
                });
                // What Discord keeps, as it is: `item`'s bookmark and any other.
                tracing::debug!(item, saved, "the bookmark didn't change");
                self.load_bookmarks()
            }
            _ => vec![],
        }
    }
}

/// The number of a read of what's kept of the bookmarks: an answer to an
/// earlier one, or for another account, isn't taken.
#[cfg(feature = "discord")]
pub(super) fn next_read() -> u64 {
    static READS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    READS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// Private Bookmarks' messages on disk for the login now, or none when they
/// can't be read. It reads the disk, and tries again for a while: never on
/// the window's thread.
#[cfg(feature = "discord")]
pub(crate) fn kept_privately() -> Option<Vec<Bookmark>> {
    let kept = backcord_discord::cache::read_private_bookmarks()?;
    Some(kept.into_iter().map(private_bookmark).collect())
}

/// A message of the timeline as the inbox shows it.
pub(super) fn inbox_line(room: &str, message: &ChatMessage) -> chat::InboxMessage {
    chat::InboxMessage {
        id: message
            .item
            .strip_prefix("d:")
            .unwrap_or(&message.item)
            .to_owned(),
        room: room.to_owned(),
        author: message.author.clone(),
        author_id: message.sender.clone(),
        avatar: message.avatar.clone(),
        at: message.timestamp * 1000,
        text: message.body.clone(),
        mentions: message.mentions.clone(),
        kind: if message.poll.is_some() {
            Some("Poll")
        } else {
            message
                .attachments
                .iter()
                .any(|file| file.placement == chat::Placement::Sticker)
                .then_some("Sticker")
        },
        picture: None,
        files: message.attachments.len(),
    }
}

/// A Private Bookmark as it's kept on disk.
#[cfg(feature = "discord")]
pub(super) fn private_kept(bookmark: &Bookmark) -> backcord_discord::cache::PrivateBookmark {
    let message = bookmark.message.clone().unwrap_or_default();
    backcord_discord::cache::PrivateBookmark {
        room: bookmark.room.clone(),
        item: bookmark.item.clone(),
        saved_at: bookmark.saved_at,
        id: message.id,
        author: message.author,
        author_id: message.author_id,
        avatar: message.avatar,
        at: message.at,
        text: message.text,
        files: message.files,
    }
}

/// A Private Bookmark read from disk, as the inbox lists it.
#[cfg(feature = "discord")]
pub(super) fn private_bookmark(kept: backcord_discord::cache::PrivateBookmark) -> Bookmark {
    let message = (!kept.id.is_empty()).then(|| crate::chat::InboxMessage {
        id: kept.id,
        room: kept.room.clone(),
        author: kept.author,
        author_id: kept.author_id,
        avatar: kept.avatar,
        at: kept.at,
        text: kept.text,
        mentions: Vec::new(),
        kind: None,
        picture: None,
        files: kept.files,
    });
    Bookmark {
        room: kept.room,
        item: kept.item,
        saved_at: kept.saved_at,
        due_at: None,
        message,
    }
}
