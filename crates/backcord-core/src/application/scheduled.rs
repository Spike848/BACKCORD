//! Scheduled Messages, in Extra Features: a message written now that goes
//! by itself at a time chosen, in the Discord channel or DM it was written
//! in. The composer's calendar button opens Schedule Message over the window
//! with what's written: a time as a day and an hour of this computer's
//! clock, or one of a few delays, and whether it goes silently. The queue is
//! kept on this computer, encrypted for the login as the drafts are, so it
//! outlives a restart; what came due while BACKCORD was closed isn't sent
//! by itself: the window asks first, each to send or to throw away. See
//! "Scheduled Messages" in docs/client/writing.md.

use super::*;

/// A message waiting for its time, as it's kept on disk.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ScheduledMessage {
    pub id: u64,
    /// The room it goes in, and its name as it was scheduled, which the
    /// list shows.
    pub room: String,
    #[serde(default)]
    pub place: String,
    pub text: String,
    /// The text with the people, roles and channels it names as Discord's
    /// tags, where that differs: they're those of the room on screen as it
    /// was scheduled, which may not be the one on screen when it goes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wired: Option<String>,
    /// It notifies nobody, as `@silent` does.
    #[serde(default)]
    pub silent: bool,
    /// When it goes, in Unix milliseconds.
    pub due_ms: u64,
    /// It was handed over once and Discord may have it, or a part of it:
    /// kept as it goes, so a crash meanwhile doesn't ask to send it as if it
    /// never went.
    #[serde(default)]
    pub maybe_sent: bool,
}

/// Schedule Message's dialog: a new message, or one waiting, edited.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScheduleDialog {
    /// The waiting message it changes, by id; none for a new one.
    pub editing: Option<u64>,
    pub room: String,
    pub place: String,
    pub text: String,
    /// `YYYY-MM-DD` and `HH:MM`, on this computer's clock.
    pub date: String,
    pub time: String,
    /// The moment they were written from, in Unix milliseconds, until either
    /// is typed over: they alone don't tell apart an hour that comes twice.
    pub(super) at: Option<u64>,
    pub silent: bool,
    /// What's wrong, after Schedule.
    pub error: Option<&'static str>,
}

/// The queue, the dialog and what was missed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scheduled {
    /// Waiting, the soonest first.
    pub list: Vec<ScheduledMessage>,
    pub dialog: Option<ScheduleDialog>,
    /// Those whose time passed while BACKCORD was closed, by id: they wait
    /// until the person sends them or throws them away.
    pub missed: Vec<u64>,
    /// The window asks about those missed: from the start that found them
    /// until Later; they stay listed in the plug-in's settings meanwhile.
    pub asking: bool,
    /// Another BACKCORD window has the account's queue: it's changed and sent
    /// there, and isn't listed here.
    pub elsewhere: bool,
    /// Read from disk since Discord connected.
    loaded: bool,
    /// Those scheduled here before it was, by id, the ones gone since too:
    /// each change says all of them again ([`Self::early`]).
    early: Vec<u64>,
    /// Those sent and not answered for yet: each stays listed, and kept on
    /// disk, until Discord took it. It used to leave the queue as it went,
    /// and one Discord refused was gone.
    in_flight: Vec<InFlight>,
}

/// A scheduled message sent, until Discord says how it ended.
#[derive(Clone, Debug, PartialEq, Eq)]
struct InFlight {
    id: u64,
    room: String,
    /// The parts it went in Discord hasn't answered for yet, one unless
    /// Split Long Messages split it, and whether it refused one.
    parts: usize,
    refused: bool,
    /// Discord may have it, or a part of it: an earlier try of the message
    /// had no answer, a part had none, or a part went.
    maybe: bool,
    /// The backend took it: its [`Event::SendResult`] came.
    taken: bool,
    /// The message Message Burst added it to, by an edit, in place of
    /// sending it.
    edits: Option<String>,
}

/// What keeps the account's queue this window's, and when it was last asked
/// for while another had it, or read while it couldn't be.
#[derive(Default)]
pub(super) struct Hold {
    /// Only held.
    #[cfg(feature = "discord")]
    _file: Option<std::fs::File>,
    /// It's this window's: asked for again, it would seem another's.
    #[cfg(feature = "discord")]
    here: bool,
    #[cfg(feature = "discord")]
    asked: Option<std::time::Instant>,
    /// The number of the read of it on its way ([`bookmarks::next_read`]).
    #[cfg(feature = "discord")]
    reading: Option<u64>,
}

/// How long after another window had the queue, or it couldn't be read, it's
/// asked for again.
#[cfg(feature = "discord")]
const HOLD_AGAIN: std::time::Duration = std::time::Duration::from_secs(5);

/// Set in a chat window (`chatwin::ROOM` in backcord-iced).
const CHAT_WINDOW: &str = "BACKCORD_CHAT_WINDOW";

#[cfg(test)]
thread_local! {
    /// Makes this test's thread a chat window.
    pub(super) static AS_CHAT_WINDOW: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
    /// Makes it the chat window of this conversation.
    pub(super) static AS_WINDOW_OF: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
}

/// The conversation this BACKCORD is the chat window of; none in the main
/// window.
pub(super) fn window_room() -> Option<String> {
    #[cfg(test)]
    if let Some(room) = AS_WINDOW_OF.with_borrow(Clone::clone) {
        return Some(room);
    }
    std::env::var(CHAT_WINDOW)
        .ok()
        .filter(|room| !room.is_empty())
}

/// Whether this BACKCORD is a chat window. Scheduled Messages are the main
/// window's, and so is the login they share: switching accounts, the saved
/// ones, and signing out.
pub(super) fn chat_window() -> bool {
    #[cfg(test)]
    if AS_CHAT_WINDOW.get() || AS_WINDOW_OF.with_borrow(Option::is_some) {
        return true;
    }
    std::env::var_os(CHAT_WINDOW).is_some_and(|room| !room.is_empty())
}

/// Why nothing can be scheduled here.
const ELSEWHERE: &str = "Scheduled messages are open in another BACKCORD window.";

/// Said when the queue couldn't be written: what's here is only in memory,
/// and written again until it's on disk (`cache::keep_scheduled_soon`).
#[cfg(feature = "discord")]
const UNKEPT: &str = "Scheduled messages couldn't be saved on this computer yet. BACKCORD keeps trying: check that the disk has room.";
/// The same of a queue left empty, whose file couldn't be deleted.
#[cfg(feature = "discord")]
const UNDELETED: &str = "The last scheduled message left the list, but its copy on this computer couldn't be deleted yet. BACKCORD keeps trying.";
/// The same of Private Bookmarks, the bookmarks' folders and Pin for Me.
#[cfg(feature = "discord")]
const BOOKMARKS_UNKEPT: &str = "Your private bookmarks, folders or pins couldn't be saved on this computer yet. BACKCORD keeps trying: check that the disk has room.";
/// The same of the birthdays written.
#[cfg(feature = "discord")]
const BIRTHDAYS_UNKEPT: &str = "The birthdays you wrote couldn't be saved on this computer yet. BACKCORD keeps trying: check that the disk has room.";
/// The same of the saved searches and the inbox's To do.
#[cfg(feature = "discord")]
const TO_DO_UNKEPT: &str = "Your saved searches or your To do couldn't be saved on this computer yet. BACKCORD keeps trying: check that the disk has room.";
/// The same of the places saved with Move People.
#[cfg(feature = "discord")]
const SEATS_UNKEPT: &str = "The places you saved in voice couldn't be saved on this computer yet. BACKCORD keeps trying: check that the disk has room.";
/// Said once when the credential store gives no key to encrypt them with.
#[cfg(feature = "discord")]
const NO_KEY: &str = "BACKCORD can't save your drafts, scheduled messages and bookmarks: this computer's password store isn't answering. They stay here while BACKCORD is open and are saved as soon as it answers.";
/// Said when the account was signed out of first: none is tried again.
#[cfg(feature = "discord")]
const LOST: &str = "Signed out before your last changes to scheduled messages, private bookmarks, folders, pins, saved searches or To do were saved on this computer: they're lost.";

/// Has `tell` hear, from the thread that writes them, what to say when the
/// scheduled messages or the bookmarks kept on this computer couldn't be
/// written, in English; they're tried again until they are.
#[cfg(feature = "discord")]
pub fn on_not_kept(tell: impl Fn(&'static str) + Send + 'static) {
    use backcord_discord::cache::NotKept;
    backcord_discord::cache::on_not_kept(move |what| {
        tell(match what {
            NotKept::Scheduled => UNKEPT,
            NotKept::Unscheduled => UNDELETED,
            NotKept::Bookmarks => BOOKMARKS_UNKEPT,
            NotKept::Birthdays => BIRTHDAYS_UNKEPT,
            NotKept::ToDo => TO_DO_UNKEPT,
            NotKept::Seats => SEATS_UNKEPT,
            NotKept::NoKey => NO_KEY,
            NotKept::Lost => LOST,
        });
    });
}

/// What's done to scheduled messages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScheduleAction {
    /// The composer's button: the dialog, with what's written in the open
    /// room.
    Open,
    /// A waiting message's Edit, by id.
    Edit(u64),
    /// The dialog's fields, a delay chosen (in minutes from now), Schedule
    /// and Cancel.
    Text(String),
    Date(String),
    Time(String),
    Silent(bool),
    In(u32),
    Set,
    Close,
    /// A waiting message's Cancel, by id.
    Remove(u64),
    /// Time passed: what's due goes, one at a time.
    Due,
    /// Those missed: one, or all, sent now, or thrown away.
    SendMissed(Option<u64>),
    DropMissed(Option<u64>),
    /// The question about those missed put off: they wait, unsent.
    Later,
}

/// The delays the dialog offers, in minutes.
pub const SCHEDULE_DELAYS: [u32; 5] = [5, 30, 60, 180, 24 * 60];

impl ScheduledMessage {
    /// When it goes, as a day and a time on this computer's clock.
    pub fn when(&self) -> String {
        let (date, time) = local_at(self.due_ms);
        format!("{date} {time}")
    }
}

impl Scheduled {
    /// The soonest a message waiting (and not missed) goes, in Unix
    /// milliseconds, which the window's clock follows.
    pub fn next_due(&self) -> Option<u64> {
        self.list
            .iter()
            .filter(|message| !self.missed.contains(&message.id) && !self.went(message.id))
            .map(|message| message.due_ms)
            .min()
    }

    /// Whether the message `id` was sent, and isn't answered for yet.
    fn went(&self, id: u64) -> bool {
        self.in_flight.iter().any(|going| going.id == id)
    }

    /// Those whose time passed while BACKCORD was closed.
    pub fn missed(&self) -> impl Iterator<Item = &ScheduledMessage> {
        self.list
            .iter()
            .filter(|message| self.missed.contains(&message.id))
    }

    /// The messages scheduled before the queue was read, by id, as they're
    /// kept among those on disk: one that's no longer listed leaves them.
    #[cfg_attr(
        not(feature = "discord"),
        allow(dead_code, reason = "only Discord keeps them")
    )]
    fn early(&mut self) -> Vec<u64> {
        for message in &self.list {
            if !self.early.contains(&message.id) {
                self.early.push(message.id);
            }
        }
        self.early.clone()
    }

    /// The queue as read from disk at `now`: those already due are missed.
    /// What was scheduled here before it was read joins it, and what was
    /// taken back since leaves it: the read may have begun before.
    fn loaded(&mut self, mut list: Vec<ScheduledMessage>, now: u64) {
        list.retain(|kept| {
            !self.early.contains(&kept.id) && !self.list.iter().any(|message| message.id == kept.id)
        });
        self.missed.extend(
            list.iter()
                .filter(|message| message.due_ms <= now)
                .map(|message| message.id),
        );
        self.asking = !self.missed.is_empty();
        self.list.append(&mut list);
        self.list.sort_by_key(|message| message.due_ms);
        self.loaded = true;
    }
}

impl Application {
    /// Has the queue read the first time Discord is connected, off the
    /// window's thread, which a file another program holds kept waiting.
    /// [`Event::KeptScheduled`] follows; until then nothing of it goes, and
    /// what's scheduled here is kept to join it ([`Self::keep_scheduled`]).
    #[cfg_attr(
        not(feature = "discord"),
        allow(dead_code, reason = "only Discord uses it")
    )]
    pub(super) fn load_scheduled(&mut self) -> Option<Effect> {
        if self.state.scheduled.loaded || self.state.preview || !self.state.discord_online {
            return None;
        }
        #[cfg(feature = "discord")]
        {
            if self.scheduled_hold.reading.is_some() || !self.hold_scheduled() {
                return None;
            }
            if backcord_discord::cache::reads_scheduled() {
                return Some(self.ask_scheduled());
            }
        }
        // No login's files here: there are none.
        self.scheduled_came(Vec::new());
        None
    }

    #[cfg(feature = "discord")]
    fn ask_scheduled(&mut self) -> Effect {
        let number = bookmarks::next_read();
        self.scheduled_hold.reading = Some(number);
        Effect::Backend(Command::Discord(DiscordCommand::KeptScheduled(number)))
    }

    /// The queue came from disk, or couldn't be read now: it's asked for
    /// again then. Taken as empty, what waits in it wouldn't go until BACKCORD
    /// starts again.
    #[cfg(feature = "discord")]
    pub(super) fn scheduled_read(&mut self, number: u64, kept: Option<Vec<ScheduledMessage>>) {
        // Another account's, or an earlier read's.
        if self.scheduled_hold.reading != Some(number) {
            return;
        }
        self.scheduled_hold.reading = None;
        match kept {
            Some(list) => self.scheduled_came(list),
            None => self.scheduled_hold.asked = Some(std::time::Instant::now()),
        }
    }

    /// The read on its way doesn't come, as the backend stopped: it's asked
    /// for again.
    pub(super) fn scheduled_read_stopped(&mut self) {
        #[cfg(feature = "discord")]
        {
            self.scheduled_hold.reading = None;
        }
    }

    #[cfg_attr(
        not(feature = "discord"),
        allow(dead_code, reason = "only Discord uses it")
    )]
    fn scheduled_came(&mut self, list: Vec<ScheduledMessage>) {
        let scheduled = &self.state.scheduled;
        let since = !scheduled.list.is_empty() || !scheduled.early.is_empty();
        self.state.scheduled.loaded(list, crate::clock::now_ms());
        if since {
            self.keep_scheduled();
        }
    }

    /// The key of the account's files came late: the scheduled messages and
    /// the bookmarks kept are read now, rather than at the next snapshot, or
    /// as they're next opened, by when one may be due.
    pub(super) fn files_key_came(&mut self) -> Vec<Effect> {
        #[cfg(feature = "discord")]
        {
            self.scheduled_hold.asked = None;
            // One on its way was asked for without the key.
            self.scheduled_hold.reading = None;
        }
        let mut effects: Vec<Effect> = self.load_scheduled().into_iter().collect();
        effects.extend(self.read_bookmarks_again());
        effects
    }

    /// Takes the account's queue for this window before Discord connected, as
    /// something is about to be scheduled: it's kept at once then too.
    #[cfg(feature = "discord")]
    fn hold_before_loaded(&mut self) {
        let known = self
            .discord_real
            .as_ref()
            .is_some_and(|snapshot| snapshot.user_id.as_deref().is_some_and(|id| !id.is_empty()));
        let waits = !self.state.scheduled.loaded && !self.state.preview;
        if known && waits && !self.scheduled_hold.here {
            self.hold_scheduled();
        }
    }

    /// Whether the account's queue is this window's: two that read it each
    /// sent all of it, and wrote over what the other changed.
    #[cfg(feature = "discord")]
    fn hold_scheduled(&mut self) -> bool {
        use backcord_discord::cache::{ScheduledHold, hold_scheduled};
        if chat_window() {
            self.state.scheduled.elsewhere = true;
            return false;
        }
        if self
            .scheduled_hold
            .asked
            .is_some_and(|asked| asked.elapsed() < HOLD_AGAIN)
        {
            return false;
        }
        if self.scheduled_hold.here {
            return true;
        }
        let user = self
            .discord_real
            .as_ref()
            .and_then(|snapshot| snapshot.user_id.as_deref())
            .unwrap_or_default();
        let held = hold_scheduled(user);
        let here = matches!(held, ScheduledHold::Here(_));
        self.scheduled_hold = match held {
            ScheduledHold::Here(file) => Hold {
                _file: file,
                here,
                asked: None,
                reading: None,
            },
            ScheduledHold::Elsewhere => Hold {
                _file: None,
                here,
                asked: Some(std::time::Instant::now()),
                reading: None,
            },
        };
        self.state.scheduled.elsewhere = !here;
        here
    }

    /// Keeps the queue on disk, encrypted for the login; none deletes it. A
    /// thread of its own writes it, and [`on_not_kept`] says when it can't.
    /// Before it was read, which would write over it, what's scheduled here
    /// joins it there instead.
    fn keep_scheduled(&mut self) {
        if self.state.preview {
            return;
        }
        if !self.state.scheduled.loaded {
            #[cfg(feature = "discord")]
            if self.scheduled_hold.here {
                let ids = self.state.scheduled.early();
                let list = &self.state.scheduled.list;
                backcord_discord::cache::change_scheduled_soon(ids, list);
            }
            return;
        }
        #[cfg(feature = "discord")]
        {
            let list = &self.state.scheduled.list;
            backcord_discord::cache::keep_scheduled_soon((!list.is_empty()).then_some(list));
        }
    }

    pub(super) fn schedule_action(&mut self, action: ScheduleAction) -> Vec<Effect> {
        let now = crate::clock::now_ms();
        let mut effects = Vec::new();
        if matches!(
            action,
            ScheduleAction::Open | ScheduleAction::Edit(_) | ScheduleAction::Set
        ) {
            // The window that had it may have closed since.
            effects.extend(self.load_scheduled());
            #[cfg(feature = "discord")]
            self.hold_before_loaded();
            if self.state.scheduled.elsewhere {
                match &mut self.state.scheduled.dialog {
                    Some(dialog) => dialog.error = Some(ELSEWHERE),
                    None => self.state.notice = Some(ELSEWHERE.into()),
                }
                return effects;
            }
        }
        // Those kept are this window's, but couldn't be read yet.
        #[cfg(feature = "discord")]
        if matches!(action, ScheduleAction::Due) && self.scheduled_hold.here {
            effects.extend(self.load_scheduled());
        }
        effects.extend(self.schedule_done(action, now));
        effects
    }

    /// [`Self::schedule_action`], on the queue as it's known.
    fn schedule_done(&mut self, action: ScheduleAction, now: u64) -> Vec<Effect> {
        let scheduled = &mut self.state.scheduled;
        match action {
            ScheduleAction::Open => {
                let Some(room) = self.state.selected.clone() else {
                    return vec![];
                };
                if Network::of(&room) != Network::Discord || !self.state.can_write_in(&room) {
                    return vec![];
                }
                let place = self
                    .state
                    .rooms
                    .iter()
                    .find(|listed| listed.id == room)
                    .map(|listed| listed.name.clone())
                    .unwrap_or_default();
                let at = server_events::whole_minute(now + 60 * 60_000);
                let (date, time) = local_at(at);
                self.state.scheduled.dialog = Some(ScheduleDialog {
                    editing: None,
                    // Not a command's option: that's no message.
                    text: self.state.draft_in(&room).to_owned(),
                    room,
                    place,
                    date,
                    time,
                    at: Some(at),
                    silent: self.state.silent_send,
                    error: None,
                });
                vec![]
            }
            ScheduleAction::Edit(id) => {
                if let Some(message) = scheduled.list.iter().find(|message| message.id == id) {
                    let at = server_events::whole_minute(message.due_ms.max(now));
                    let (date, time) = local_at(at);
                    scheduled.dialog = Some(ScheduleDialog {
                        editing: Some(id),
                        room: message.room.clone(),
                        place: message.place.clone(),
                        text: message.text.clone(),
                        date,
                        time,
                        at: Some(at),
                        silent: message.silent,
                        error: None,
                    });
                }
                vec![]
            }
            ScheduleAction::Text(text) => {
                if let Some(dialog) = &mut scheduled.dialog {
                    dialog.text = text;
                    dialog.error = None;
                }
                vec![]
            }
            ScheduleAction::Date(date) => {
                if let Some(dialog) = &mut scheduled.dialog {
                    dialog.date = date;
                    dialog.at = None;
                    dialog.error = None;
                }
                vec![]
            }
            ScheduleAction::Time(time) => {
                if let Some(dialog) = &mut scheduled.dialog {
                    dialog.time = time;
                    dialog.at = None;
                    dialog.error = None;
                }
                vec![]
            }
            ScheduleAction::Silent(silent) => {
                if let Some(dialog) = &mut scheduled.dialog {
                    dialog.silent = silent;
                }
                vec![]
            }
            ScheduleAction::In(minutes) => {
                if let Some(dialog) = &mut scheduled.dialog {
                    let at = server_events::whole_minute(now + u64::from(minutes) * 60_000);
                    (dialog.date, dialog.time) = local_at(at);
                    dialog.at = Some(at);
                    dialog.error = None;
                }
                vec![]
            }
            ScheduleAction::Set => self.schedule_set(now),
            ScheduleAction::Close => {
                scheduled.dialog = None;
                vec![]
            }
            ScheduleAction::Remove(id) => {
                let went = scheduled.went(id);
                // Refused, its row goes too: Retry there would send it.
                let mut effects = self.cancel_refused(&[id]);
                if went {
                    // On its way: it's cancelled there first, if it still
                    // waits, or it would go all the same.
                    let parts: Vec<chat::Delivery> = self
                        .state
                        .unsent
                        .iter()
                        .filter(|part| part.report == Some(id))
                        .map(|part| part.delivery)
                        .collect();
                    if parts.is_empty() || parts.contains(&chat::Delivery::Sending) {
                        self.state.notice =
                            Some("That message is still sending, so it can't be cancelled.".into());
                        return vec![];
                    }
                    effects = self.cancel_parts(|part| part.report == Some(id));
                }
                let scheduled = &mut self.state.scheduled;
                scheduled.in_flight.retain(|going| going.id != id);
                scheduled.list.retain(|message| message.id != id);
                scheduled.missed.retain(|missed| *missed != id);
                if scheduled
                    .dialog
                    .as_ref()
                    .is_some_and(|dialog| dialog.editing == Some(id))
                {
                    scheduled.dialog = None;
                }
                self.keep_scheduled();
                effects
            }
            ScheduleAction::Due => self.send_scheduled(now),
            // Sent: no longer missed, they go as the next ones due do.
            ScheduleAction::SendMissed(id) => {
                let sent: Vec<u64> = scheduled
                    .missed
                    .iter()
                    .copied()
                    .filter(|missed| id.is_none_or(|id| id == *missed))
                    .collect();
                scheduled.missed.retain(|missed| !sent.contains(missed));
                let mut effects = self.cancel_refused(&sent);
                effects.extend(self.send_scheduled(now));
                effects
            }
            ScheduleAction::Later => {
                scheduled.asking = false;
                vec![]
            }
            ScheduleAction::DropMissed(id) => {
                let dropped: Vec<u64> = scheduled
                    .missed
                    .iter()
                    .copied()
                    .filter(|missed| id.is_none_or(|id| id == *missed))
                    .collect();
                scheduled.missed.retain(|missed| !dropped.contains(missed));
                scheduled
                    .list
                    .retain(|message| !dropped.contains(&message.id));
                self.keep_scheduled();
                self.cancel_refused(&dropped)
            }
        }
    }

    /// Cancels the messages not sent yet that `which` picks, in their
    /// channels.
    fn cancel_parts(&self, which: impl Fn(&chat::UnsentMessage) -> bool) -> Vec<Effect> {
        self.state
            .unsent
            .iter()
            .filter(|part| which(part))
            .map(|part| {
                Effect::Backend(Command::Cancel {
                    room: part.room.clone(),
                    item: part.item.clone(),
                })
            })
            .collect()
    }

    /// Takes the rows Discord refused of these scheduled messages out of
    /// their channels, as they're sent anew or thrown away: Retry there
    /// would send them once more.
    fn cancel_refused(&self, ids: &[u64]) -> Vec<Effect> {
        self.cancel_parts(|part| {
            part.delivery == chat::Delivery::Failed
                && part.report.is_some_and(|id| ids.contains(&id))
        })
    }

    /// Schedule: the dialog's message waits for its time, or a waiting one
    /// changes; one written in the composer leaves it.
    fn schedule_set(&mut self, now: u64) -> Vec<Effect> {
        let Some(dialog) = &mut self.state.scheduled.dialog else {
            return vec![];
        };
        let text = dialog.text.trim();
        if text.is_empty() {
            dialog.error = Some("Write a message to schedule.");
            return vec![];
        }
        // A saved reply with blanks still to fill, as from the composer.
        let (room, text) = (dialog.room.clone(), text.to_owned());
        let unfilled = self
            .saved_reply(&room, &text)
            .is_some_and(|filled| filled.refusal().is_some());
        let Some(dialog) = &mut self.state.scheduled.dialog else {
            return vec![];
        };
        if unfilled {
            dialog.error = Some(crate::saved_replies::UNFILLED);
            return vec![];
        }
        let due = dialog
            .at
            .or_else(|| server_events::local_ms_after(&dialog.date, &dialog.time, now));
        let due_ms = match due {
            None => {
                dialog.error = Some("Enter a date as YYYY-MM-DD and a time as HH:MM.");
                return vec![];
            }
            Some(due) if due <= now => {
                dialog.error = Some("Pick a time in the future.");
                return vec![];
            }
            Some(due) => due,
        };
        // A waiting message edited while it went, or after: saving queued
        // it again, and it went twice.
        let (list, in_flight) = (&self.state.scheduled.list, &self.state.scheduled.in_flight);
        let gone = dialog.editing.is_some_and(|id| {
            in_flight.iter().any(|going| going.id == id)
                || !list.iter().any(|message| message.id == id)
        });
        if gone {
            dialog.error = Some("This message has already been sent.");
            return vec![];
        }
        let Some(dialog) = self.state.scheduled.dialog.take() else {
            return vec![];
        };
        let text = dialog.text.trim().to_owned();
        let wired = if self.state.preview {
            None
        } else if self.state.shows_room(&dialog.room) {
            Some(mention::wire(&text, &self.state.mention_candidates()))
        } else {
            // Another room shows, whose people aren't this one's: what the
            // same text named before stands.
            self.state
                .scheduled
                .list
                .iter()
                .find(|message| Some(message.id) == dialog.editing && message.text == text)
                .and_then(|message| message.wired.clone())
        }
        .filter(|wired| *wired != text);
        let scheduled = &mut self.state.scheduled;
        let id = dialog.editing.unwrap_or_else(|| {
            scheduled
                .list
                .iter()
                .map(|message| message.id + 1)
                .max()
                .unwrap_or(1)
                .max(now)
        });
        scheduled.list.retain(|message| message.id != id);
        scheduled.missed.retain(|missed| *missed != id);
        let from_composer =
            dialog.editing.is_none() && self.state.drafts.get(&dialog.room) == Some(&dialog.text);
        scheduled.list.push(ScheduledMessage {
            id,
            text,
            wired,
            silent: dialog.silent,
            due_ms,
            maybe_sent: false,
            place: dialog.place,
            room: dialog.room.clone(),
        });
        scheduled.list.sort_by_key(|message| message.due_ms);
        self.keep_scheduled();
        // Refused before, it goes at its new time alone, not by Retry too.
        let mut effects = self.cancel_refused(&[id]);
        if from_composer {
            effects.extend(self.set_draft_in(dialog.room, String::new()));
        }
        effects
    }

    /// Sends the first message due by `now` that can go: not missed, in a
    /// room this account may still write in, on screen or not, while
    /// nothing else is being sent and Discord is connected. The rest go on
    /// the next ticks. It used to go only from the room's composer on
    /// screen, and waited, past its time, until the room was opened.
    fn send_scheduled(&mut self, now: u64) -> Vec<Effect> {
        if self.state.sending.is_some() || !(self.state.discord_online || self.state.preview) {
            return vec![];
        }
        let scheduled = &self.state.scheduled;
        let Some(at) = scheduled.list.iter().position(|message| {
            message.due_ms <= now
                && !scheduled.missed.contains(&message.id)
                && !scheduled.went(message.id)
                // Nor one going again from its row in the channel.
                && !self.state.unsent.iter().any(|part| {
                    part.report == Some(message.id) && part.delivery != chat::Delivery::Failed
                })
                && (self.state.can_write_in(&message.room)
                    || self.state.can_send_unopened(&message.room))
        }) else {
            return vec![];
        };
        let message = self.state.scheduled.list[at].clone();
        let text = message.wired.unwrap_or(message.text);
        let says_so = text
            .strip_prefix("@silent")
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace));
        let text = if message.silent && !says_so {
            format!("@silent {text}")
        } else {
            text
        };
        // Whether it notifies was chosen as it was scheduled, which the
        // Silent Message Toggle lit now doesn't change.
        let toggle = std::mem::replace(&mut self.state.silent_send, false);
        let mut effects = self.send_reply_in(message.room.clone(), text);
        self.state.silent_send = toggle;
        // Message Burst may have it join the last message, by an edit.
        let joins = effects
            .iter()
            .any(|effect| matches!(effect, Effect::Backend(Command::Edit { .. })));
        if joins && let Some(saving) = self.state.saving.last_mut() {
            // Refused, it waits among those missed, not in the composer.
            saving.joined = None;
        }
        let goes = joins || self.state.sending.as_ref() == Some(&message.room);
        let scheduled = &mut self.state.scheduled;
        if !self.state.preview && goes {
            // It went: it leaves the queue once Discord took it, which each
            // part's own answer tells.
            let (mut parts, mut edits) = (0, None);
            for effect in &mut effects {
                match effect {
                    Effect::Backend(Command::Send { options, .. }) => {
                        options.report = Some(message.id);
                        parts += 1;
                    }
                    Effect::Backend(Command::Edit { item, .. }) => edits = Some(item.clone()),
                    _ => {}
                }
            }
            scheduled.in_flight.push(InFlight {
                id: message.id,
                room: message.room,
                parts,
                refused: false,
                maybe: message.maybe_sent,
                taken: false,
                edits,
            });
            self.scheduled_maybe(message.id, true);
            self.keep_scheduled();
        } else if effects.is_empty() && !self.state.preview {
            // It couldn't go, as one too long for Discord without Split
            // Long Messages: the notice says why, and it waits among those
            // missed, to be sent again or thrown away, rather than lost.
            scheduled.missed.push(message.id);
            scheduled.asking = true;
        } else {
            // Done with at once: what a command made of it, or the
            // preview's message.
            scheduled.list.retain(|waiting| waiting.id != message.id);
            self.keep_scheduled();
        }
        effects
    }

    /// The backend's answer about a message sent in `room`, before Discord
    /// has it: the scheduled one going there waits for Discord's
    /// ([`Self::scheduled_ended`]), or ended if the backend didn't take it.
    pub(super) fn scheduled_result(&mut self, room: &str, taken: bool) {
        let in_flight = &mut self.state.scheduled.in_flight;
        let Some(at) = in_flight
            .iter()
            .position(|going| going.room == room && !going.taken && going.edits.is_none())
        else {
            return;
        };
        if taken {
            in_flight[at].taken = true;
        } else {
            let going = in_flight.remove(at);
            self.scheduled_maybe(going.id, going.maybe);
            self.scheduled_done(going.id, false);
        }
    }

    /// Notes whether Discord may have the scheduled message `id`, which
    /// didn't go.
    fn scheduled_maybe(&mut self, id: u64, maybe: bool) {
        let list = &mut self.state.scheduled.list;
        if let Some(message) = list.iter_mut().find(|message| message.id == id) {
            message.maybe_sent = maybe;
        }
    }

    /// Discord took a part of the scheduled message `id`, or didn't, and may
    /// have it all the same where that's `unsure` ([`Event::SendEnded`]).
    pub(super) fn scheduled_ended(&mut self, id: u64, sent: bool, unsure: bool) {
        let scheduled = &mut self.state.scheduled;
        let Some(at) = scheduled.in_flight.iter().position(|going| going.id == id) else {
            // One refused, sent again since from its row in the channel.
            if sent && scheduled.missed.contains(&id) {
                self.scheduled_done(id, true);
            } else if unsure {
                self.scheduled_maybe(id, true);
                self.keep_scheduled();
            }
            return;
        };
        let going = &mut scheduled.in_flight[at];
        going.parts = going.parts.saturating_sub(1);
        going.refused |= !sent;
        going.maybe |= sent || unsure;
        if going.parts == 0 {
            let going = scheduled.in_flight.remove(at);
            self.scheduled_maybe(id, going.maybe);
            self.scheduled_done(id, !going.refused);
        }
    }

    /// Discord's answer about an edit: the scheduled message Message Burst
    /// added to `item` by it went, or didn't, and Discord may have it all the
    /// same where that's `unsure`. Its edit then closes, as the message waits
    /// among those missed.
    pub(super) fn scheduled_edited(&mut self, room: &str, item: &str, saved: bool, unsure: bool) {
        let in_flight = &mut self.state.scheduled.in_flight;
        let Some(at) = in_flight
            .iter()
            .position(|going| going.room == room && going.edits.as_deref() == Some(item))
        else {
            return;
        };
        let going = in_flight.remove(at);
        if !saved {
            self.scheduled_maybe(going.id, going.maybe || unsure);
            self.state.edit.take_if(|edit| edit.item == item);
        }
        self.scheduled_done(going.id, saved);
    }

    /// A scheduled message ended: one Discord took leaves the queue; one
    /// refused waits among those missed, for the person to send again or
    /// throw away, as one whose time passed while BACKCORD was closed does.
    fn scheduled_done(&mut self, id: u64, sent: bool) {
        let scheduled = &mut self.state.scheduled;
        if sent {
            scheduled.list.retain(|message| message.id != id);
            scheduled.missed.retain(|missed| *missed != id);
        } else if scheduled.list.iter().any(|message| message.id == id) {
            if !scheduled.missed.contains(&id) {
                scheduled.missed.push(id);
            }
            scheduled.asking = true;
        }
        self.keep_scheduled();
    }

    /// The backend stopped with scheduled messages sent and not answered
    /// for: whether they went isn't known, so they wait among those missed
    /// rather than going twice by themselves.
    pub(super) fn scheduled_unanswered(&mut self) {
        for going in std::mem::take(&mut self.state.scheduled.in_flight) {
            self.scheduled_done(going.id, false);
        }
    }
}

/// The queue on disk for the login now, or none when it can't be read. It
/// reads the disk, and tries again for a while: never on the window's thread.
#[cfg(feature = "discord")]
pub(crate) fn kept_scheduled() -> Option<Vec<ScheduledMessage>> {
    backcord_discord::cache::read_scheduled_messages()
}

/// Unix milliseconds as a date and a time on this computer's clock.
fn local_at(ms: u64) -> (String, String) {
    server_events::local_date_time(i64::try_from(ms / 1000).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn waiting(id: u64, due_ms: u64) -> ScheduledMessage {
        ScheduledMessage {
            id,
            room: "discord:10:11".into(),
            place: "general".into(),
            text: format!("message {id}"),
            wired: None,
            silent: false,
            due_ms,
            maybe_sent: false,
        }
    }

    /// Read without the files' key, the queue waited for the next snapshot
    /// to be read, and one due went late.
    #[test]
    #[cfg(feature = "discord")]
    fn the_queue_is_read_as_the_files_key_comes() {
        let mut app = Application::default();
        app.state.discord_online = true;
        app.scheduled_hold.here = true;
        app.scheduled_hold.asked = Some(std::time::Instant::now());
        app.load_scheduled();
        assert!(!app.state.scheduled.loaded, "asked for just now");
        app.apply(Event::FilesKeyCame);
        // At once without a login's files, else by a read.
        assert!(app.state.scheduled.loaded || app.scheduled_hold.reading.is_some());
    }

    /// The queue was read on the window's thread, which waited for a file
    /// another program held.
    #[test]
    #[cfg(feature = "discord")]
    fn the_queue_comes_later_and_loses_nothing_done_meanwhile() {
        let asked = |effect: &Effect| match effect {
            Effect::Backend(Command::Discord(DiscordCommand::KeptScheduled(number))) => *number,
            _ => panic!("no read of the disk"),
        };
        let ids = |app: &Application| -> Vec<u64> {
            let list = &app.state.scheduled.list;
            list.iter().map(|message| message.id).collect()
        };
        let mut app = Application::default();
        app.state.discord_online = true;
        app.scheduled_hold.here = true;
        // Two reads: the first's answer, late, isn't taken.
        let first = asked(&app.ask_scheduled());
        let second = asked(&app.ask_scheduled());
        assert!(app.load_scheduled().is_none(), "one read at a time");
        app.apply(Event::KeptScheduled {
            number: first,
            kept: Some(vec![waiting(9, 9_000)]),
        });
        assert!(ids(&app).is_empty() && !app.state.scheduled.loaded);
        // Meanwhile one is scheduled, and one scheduled before is taken back.
        app.state.scheduled.list = vec![waiting(3, 3_000), waiting(4, 4_000)];
        app.keep_scheduled();
        app.schedule_action(ScheduleAction::Remove(3));
        app.apply(Event::KeptScheduled {
            number: second,
            kept: Some(vec![waiting(1, 1_000), waiting(3, 3_000)]),
        });
        assert_eq!(ids(&app), [1, 4]);
        assert!(app.state.scheduled.loaded);
        assert_eq!(app.state.scheduled.missed, [1], "asked about, not sent");
    }

    /// Taken for an empty one, a queue that couldn't be read never went.
    #[test]
    #[cfg(feature = "discord")]
    fn a_queue_that_cant_be_read_is_asked_for_again() {
        let mut app = Application::default();
        app.state.discord_online = true;
        app.scheduled_hold.here = true;
        app.ask_scheduled();
        let number = app.scheduled_hold.reading.expect("asked");
        app.apply(Event::KeptScheduled { number, kept: None });
        assert!(!app.state.scheduled.loaded && app.scheduled_hold.reading.is_none());
        assert!(app.scheduled_hold.asked.is_some(), "in a while");
        // The backend stopped with one on its way: it doesn't wait for it.
        app.ask_scheduled();
        app.backend_failed(&Command::Discord(DiscordCommand::KeptScheduled(1)));
        assert!(app.scheduled_hold.reading.is_none());
    }

    #[test]
    fn what_came_due_while_closed_is_missed_and_waits_to_be_asked() {
        let mut scheduled = Scheduled::default();
        scheduled.loaded(vec![waiting(2, 5_000), waiting(1, 1_000)], 2_000);
        assert_eq!(scheduled.list[0].id, 1, "the soonest first");
        assert_eq!(scheduled.missed, [1]);
        assert!(scheduled.asking, "the window asks about it");
        assert_eq!(
            scheduled.next_due(),
            Some(5_000),
            "the missed one isn't due"
        );
        assert_eq!(
            scheduled
                .missed()
                .map(|message| message.id)
                .collect::<Vec<_>>(),
            [1]
        );
    }

    #[test]
    fn what_was_scheduled_before_the_queue_was_read_joins_it() {
        let mut scheduled = Scheduled {
            list: vec![waiting(3, 3_000)],
            ..Default::default()
        };
        scheduled.loaded(vec![waiting(2, 5_000), waiting(1, 1_000)], 2_000);
        let ids: Vec<u64> = scheduled.list.iter().map(|message| message.id).collect();
        assert_eq!(ids, [1, 3, 2]);
        assert_eq!(scheduled.missed, [1]);
    }

    /// Taken back before the queue was read, one stayed among those kept and
    /// would have gone.
    #[test]
    fn those_scheduled_early_are_named_once_gone() {
        let mut scheduled = Scheduled {
            list: vec![waiting(3, 3_000), waiting(4, 4_000)],
            ..Default::default()
        };
        assert_eq!(scheduled.early(), [3, 4]);
        scheduled.list.remove(0);
        scheduled.list.push(waiting(5, 5_000));
        assert_eq!(scheduled.early(), [3, 4, 5]);
    }

    #[test]
    fn a_queue_another_window_has_isnt_changed_here() {
        let mut app = Application::default();
        app.state.scheduled.elsewhere = true;
        assert!(app.schedule_action(ScheduleAction::Open).is_empty());
        assert_eq!(app.state.notice.as_deref(), Some(ELSEWHERE));
        app.state.scheduled.dialog = Some(ScheduleDialog::default());
        assert!(app.schedule_action(ScheduleAction::Set).is_empty());
        let dialog = app.state.scheduled.dialog.as_ref().expect("still open");
        assert_eq!(dialog.error, Some(ELSEWHERE));
    }
}
