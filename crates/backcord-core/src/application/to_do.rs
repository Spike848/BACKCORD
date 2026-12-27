//! What someone means to come back to: the searches saved in the search box,
//! and the inbox's To do, whose four lists are off until their switches in
//! Settings › Plugins: chats to read later, tasks made from messages or
//! typed, the drafts written, and the conversations whose latest message
//! waits for an answer. Kept on this computer only, encrypted
//! (`backcord_discord::cache`'s `KeptToDo`); the drafts are the composer's
//! own. Discord and the others hear of none of it.

use super::{bookmarks::inbox_line, *};
use crate::chat::Bookmark;

/// The most searches saved, chats put off, and tasks, done ones among them.
const SEARCHES: usize = 50;
const LATER: usize = 100;
const TASKS: usize = 500;
/// The most conversations remembered as needing no reply.
const ANSWERED: usize = 500;
/// Said of a change that wasn't made, as no login's files are here for it.
#[cfg(feature = "discord")]
pub(super) const NOT_TAKEN: &str =
    "That wasn't saved: BACKCORD has no linked account on this computer to save it for.";
/// The longest name of a saved search and text of a task, in characters.
pub const SEARCH_NAME: usize = 48;
pub const TASK_TEXT: usize = 300;

/// A search saved: the place it searches, what it looks for, and the name
/// given it, empty for none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SavedSearch {
    pub place: String,
    pub text: String,
    pub name: String,
}

/// A chat to read later: the message reached when it was last left, by its
/// item, and when it was put off, in Unix milliseconds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Later {
    pub room: String,
    pub reached: Option<String>,
    pub added_at: u64,
}

/// A task, and a copy of the message it was made from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToDoTask {
    pub id: String,
    /// Empty for a message's with no words.
    pub text: String,
    pub made_at: u64,
    /// When it was ticked, in Unix milliseconds.
    pub done_at: Option<u64>,
    pub message: Option<Bookmark>,
}

/// This account's, as this computer keeps them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToDo {
    pub searches: Vec<SavedSearch>,
    /// In the order they were put off.
    pub later: Vec<Later>,
    /// In the order they were made.
    pub tasks: Vec<ToDoTask>,
    /// The conversations that need no reply, each with when its latest
    /// message came then, in Unix milliseconds.
    answered: Vec<(String, u64)>,
    /// The account they were read for, or are being.
    read_for: Option<String>,
    /// They came from disk for it.
    known: bool,
    /// The number of the read on its way ([`super::bookmarks::next_read`]),
    /// and whether they changed here since it was asked for.
    asked: Option<u64>,
    changed: bool,
    /// They couldn't be read the last time.
    failed: bool,
}

/// What's asked of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToDoInput {
    /// Read them, unless they were for this account; `again` as another
    /// window may have changed them.
    Read {
        again: bool,
    },
    /// Save a search of a place, or name one saved.
    SaveSearch {
        place: String,
        text: String,
        name: String,
    },
    /// Take a saved search away.
    RemoveSearch {
        place: String,
        text: String,
    },
    /// Put a chat off to read later, or take it off the list.
    Later {
        room: String,
        later: bool,
    },
    /// The chat was left with this message, by its item, the last one seen.
    Reached {
        room: String,
        item: String,
    },
    /// Open a chat put off, at the message reached.
    Continue(String),
    /// Make a task of a message on screen, by its item.
    TaskOf(String),
    /// Make a task of what's typed.
    TaskTyped(String),
    /// A task's text, tick and removal, by its id.
    TaskText {
        id: String,
        text: String,
    },
    Tick {
        id: String,
        done: bool,
    },
    RemoveTask(String),
    /// Take the ticked tasks away.
    ClearDone,
    /// The conversation needs no reply until something more comes.
    NoReply(String),
    /// Ask for the drafts on disk, once.
    Drafts,
    /// Write a chat's draft: nothing to delete it, or what was deleted.
    Draft {
        room: String,
        text: String,
    },
}

/// A change to them, the same here and on disk, which another window may
/// have changed since. Made twice, it does what it does once.
#[derive(Clone)]
enum Change {
    SaveSearch(SavedSearch),
    RemoveSearch { place: String, text: String },
    Later(String, u64),
    NotLater(String),
    Reached(String, String),
    Task(Box<ToDoTask>),
    TaskText(String, String),
    Tick(String, Option<u64>),
    RemoveTask(String),
    ClearDone,
    NoReply(String, u64),
}

/// Whether the message `item` comes after `known`.
fn further(item: &str, known: Option<&str>) -> bool {
    match (
        discord::item_order(item),
        known.and_then(discord::item_order),
    ) {
        (Some(item), Some(known)) => item > known,
        (Some(_), None) => true,
        (None, _) => false,
    }
}

impl ToDo {
    /// The searches saved for `place`.
    pub fn searches_of<'a>(&'a self, place: &'a str) -> impl Iterator<Item = &'a SavedSearch> {
        self.searches
            .iter()
            .filter(move |search| search.place == place)
    }

    /// Whether `text` is saved for `place`.
    pub fn saved(&self, place: &str, text: &str) -> bool {
        self.searches_of(place)
            .any(|search| search.text == text.trim())
    }

    /// Whether the chat `room` is to be read later.
    pub fn is_later(&self, room: &str) -> bool {
        self.later.iter().any(|later| later.room == room)
    }

    /// Whether the message `item` has a task still to do.
    pub fn has_task(&self, item: &str) -> bool {
        self.tasks
            .iter()
            .any(|task| task.id == item && task.done_at.is_none())
    }

    /// Whether they couldn't be read the last time: some may be missing here,
    /// and they're to be asked for again.
    pub fn failed(&self) -> bool {
        self.failed
    }

    /// Whether they're being read now.
    pub fn reading(&self) -> bool {
        self.asked.is_some()
    }

    /// Whether nothing is known of them yet, the first read being on its way.
    pub fn coming(&self) -> bool {
        !self.known && !self.failed && self.reading()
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
            Change::SaveSearch(new) => {
                let same =
                    |known: &&mut SavedSearch| known.place == new.place && known.text == new.text;
                match self.searches.iter_mut().find(same) {
                    Some(known) => known.name.clone_from(&new.name),
                    None => self.searches.push(new.clone()),
                }
            }
            Change::RemoveSearch { place, text } => self
                .searches
                .retain(|known| known.place != *place || known.text != *text),
            Change::Later(room, added_at) => {
                if !self.is_later(room) {
                    self.later.push(Later {
                        room: room.clone(),
                        reached: None,
                        added_at: *added_at,
                    });
                }
            }
            Change::NotLater(room) => self.later.retain(|later| later.room != *room),
            Change::Reached(room, item) => {
                if let Some(later) = self.later.iter_mut().find(|later| later.room == *room)
                    && further(item, later.reached.as_deref())
                {
                    later.reached = Some(item.clone());
                }
            }
            Change::Task(new) => {
                match self.tasks.iter_mut().find(|task| task.id == new.id) {
                    // Made again from the same message: it's to do again.
                    Some(known) => known.done_at = None,
                    None => self.tasks.push(ToDoTask::clone(new)),
                }
                while self.tasks.len() > TASKS && self.drop_oldest_done() {}
            }
            Change::TaskText(id, text) => {
                if let Some(task) = self.tasks.iter_mut().find(|task| task.id == *id) {
                    task.text.clone_from(text);
                }
            }
            Change::Tick(id, done_at) => {
                if let Some(task) = self.tasks.iter_mut().find(|task| task.id == *id) {
                    task.done_at = *done_at;
                }
            }
            Change::RemoveTask(id) => self.tasks.retain(|task| task.id != *id),
            Change::ClearDone => self.tasks.retain(|task| task.done_at.is_none()),
            Change::NoReply(room, at) => {
                self.answered.retain(|(known, _)| known != room);
                self.answered.push((room.clone(), *at));
                let over = self.answered.len().saturating_sub(ANSWERED);
                self.answered.drain(..over);
            }
        }
    }

    /// Lets go of the task ticked longest ago; whether there was one.
    fn drop_oldest_done(&mut self) -> bool {
        let oldest = self
            .tasks
            .iter()
            .enumerate()
            .filter_map(|(at, task)| Some((task.done_at?, at)))
            .min();
        if let Some((_, at)) = oldest {
            self.tasks.remove(at);
        }
        oldest.is_some()
    }

    #[cfg(feature = "discord")]
    fn from_kept(kept: backcord_discord::cache::KeptToDo) -> Self {
        let mut read = Self::default();
        // Two logins' joined may have one twice: the last of them holds.
        for search in kept.searches {
            read.change(&Change::SaveSearch(SavedSearch {
                place: search.place,
                text: search.text,
                name: search.name,
            }));
        }
        for later in kept.later {
            read.change(&Change::Later(later.room.clone(), later.added_at));
            if let Some(reached) = later.reached {
                read.change(&Change::Reached(later.room, reached));
            }
        }
        for task in kept.tasks {
            let task = ToDoTask {
                id: task.id,
                text: task.text,
                made_at: task.made_at,
                done_at: task.done_at,
                message: task.message.map(super::bookmarks::private_bookmark),
            };
            match read.tasks.iter_mut().find(|known| known.id == task.id) {
                Some(known) => *known = task,
                None => read.tasks.push(task),
            }
        }
        for (room, at) in kept.answered {
            read.change(&Change::NoReply(room, at));
        }
        read
    }

    #[cfg(feature = "discord")]
    fn kept(self) -> backcord_discord::cache::KeptToDo {
        use backcord_discord::cache::{KeptLater, KeptSearch, KeptTask, KeptToDo};
        KeptToDo {
            searches: self
                .searches
                .into_iter()
                .map(|search| KeptSearch {
                    place: search.place,
                    text: search.text,
                    name: search.name,
                })
                .collect(),
            later: self
                .later
                .into_iter()
                .map(|later| KeptLater {
                    room: later.room,
                    reached: later.reached,
                    added_at: later.added_at,
                })
                .collect(),
            tasks: self
                .tasks
                .into_iter()
                .map(|task| KeptTask {
                    message: task.message.as_ref().map(super::bookmarks::private_kept),
                    id: task.id,
                    text: task.text,
                    made_at: task.made_at,
                    done_at: task.done_at,
                })
                .collect(),
            answered: self.answered,
        }
    }
}

impl AppState {
    /// Whether they're still to be read for this account.
    pub fn to_do_unread(&self) -> bool {
        !self.preview
            && self.discord_user.is_some()
            && self.bookmarks.to_do.read_for != self.discord_user
    }

    /// Whether the latest message of the conversation `room` was said to
    /// need no reply.
    pub fn needs_no_reply(&self, room: &ChatRoom) -> bool {
        room.preview.as_deref().is_some_and(|preview| {
            let mut answered = self.bookmarks.to_do.answered.iter();
            answered.any(|(known, at)| *known == room.id && *at >= preview.at)
        })
    }

    /// The one-to-one conversations whose latest message, as far as it's
    /// known, is the other person's, the longest wait first: not the
    /// requests, those with someone blocked, Discord's own, nor those said
    /// to need no reply.
    pub fn waiting_for_you(&self) -> Vec<&ChatRoom> {
        // Each conversation's answer, found once.
        let answered = self.bookmarks.to_do.answered.iter();
        let answered: HashMap<&str, u64> =
            answered.map(|(room, at)| (room.as_str(), *at)).collect();
        let mut waiting: Vec<(u64, &ChatRoom)> = self
            .rooms
            .iter()
            .filter(|room| room.direct && !room.request && !room.official)
            .filter_map(|room| {
                let person = room.person.as_deref()?;
                let preview = room.preview.as_deref()?;
                let says = !preview.text.is_empty() || preview.files > 0;
                let user = discord::sender_user(person).unwrap_or(person);
                let needs = answered
                    .get(room.id.as_str())
                    .is_none_or(|at| *at < preview.at);
                (!preview.own && says && needs && !self.is_blocked(user))
                    .then_some((preview.at, &**room))
            })
            .collect();
        waiting.sort_by_key(|(at, _)| *at);
        waiting.into_iter().map(|(_, room)| room).collect()
    }

    /// Every half-written text, by its room: those of the rooms listed in
    /// their order, then the others.
    pub fn written_drafts(&self) -> Vec<(&str, &str)> {
        let mut places: HashMap<&str, usize> = HashMap::new();
        let mut drafts: Vec<(&str, &str)> = self
            .drafts
            .iter()
            .filter(|(_, text)| !text.trim().is_empty())
            .map(|(room, text)| (room.as_str(), text.as_str()))
            .collect();
        for (at, room) in self.rooms.iter().enumerate() {
            places.insert(&room.id, at);
        }
        drafts.sort_by_key(|(room, _)| (places.get(room).copied().unwrap_or(usize::MAX), *room));
        drafts
    }
}

impl Application {
    /// Does what's asked of the saved searches and the inbox's To do.
    pub(super) fn run_to_do(&mut self, input: ToDoInput) -> Vec<Effect> {
        let again = matches!(input, ToDoInput::Read { again: true });
        let mut effects: Vec<Effect> = self.read_to_do(again).into_iter().collect();
        let now = crate::clock::now_ms();
        let to_do = &self.state.bookmarks.to_do;
        let change = match input {
            ToDoInput::Read { .. } => return effects,
            ToDoInput::SaveSearch { place, text, name } => {
                let text = text.trim().to_owned();
                if text.is_empty() || place.is_empty() {
                    return effects;
                }
                if to_do.searches.len() >= SEARCHES && !to_do.saved(&place, &text) {
                    self.state.notice = Some("You can save at most 50 searches.".into());
                    return effects;
                }
                Change::SaveSearch(SavedSearch {
                    place,
                    text,
                    name: cut(&name, SEARCH_NAME),
                })
            }
            ToDoInput::RemoveSearch { place, text } => Change::RemoveSearch { place, text },
            ToDoInput::Later { room, later: true } => {
                if to_do.is_later(&room) {
                    return effects;
                }
                if to_do.later.len() >= LATER {
                    self.state.notice =
                        Some("You can keep at most 100 chats to read later.".into());
                    return effects;
                }
                Change::Later(room, now)
            }
            ToDoInput::Later { room, later: false } => Change::NotLater(room),
            ToDoInput::Reached { room, item } => {
                let moves =
                    |later: &Later| later.room == room && further(&item, later.reached.as_deref());
                if !to_do.later.iter().any(moves) {
                    return effects;
                }
                Change::Reached(room, item)
            }
            ToDoInput::Continue(room) => {
                let reached = to_do
                    .later
                    .iter()
                    .find(|later| later.room == room)
                    .and_then(|later| later.reached.clone());
                effects.extend(match reached {
                    Some(item) => self.jump_in_room(room, item),
                    None => self.switch_to(room),
                });
                return effects;
            }
            ToDoInput::TaskOf(item) => {
                let state = &self.state;
                let (Some(room), Some(message), true) = (
                    state.room_of(&item).cloned(),
                    state.message(&item),
                    state.bookmarks_message(&item),
                ) else {
                    return effects;
                };
                let message = inbox_line(&room, message);
                let words = chat::notification_text(&crate::spoiler::hide(&message.text));
                let task = ToDoTask {
                    id: item.clone(),
                    text: cut(&words.replace('\n', " "), TASK_TEXT),
                    made_at: now,
                    done_at: None,
                    message: Some(Bookmark {
                        room,
                        item,
                        saved_at: now,
                        due_at: None,
                        message: Some(message),
                    }),
                };
                match self.room_for_task(task) {
                    Some(change) => change,
                    None => return effects,
                }
            }
            ToDoInput::TaskTyped(text) => {
                let text = cut(&text, TASK_TEXT);
                if text.is_empty() {
                    return effects;
                }
                let task = ToDoTask {
                    // No two windows' the same.
                    id: format!("t:{now}-{:08x}", rand::random::<u32>()),
                    text,
                    made_at: now,
                    ..ToDoTask::default()
                };
                match self.room_for_task(task) {
                    Some(change) => change,
                    None => return effects,
                }
            }
            ToDoInput::TaskText { id, text } => {
                let text = cut(&text, TASK_TEXT);
                if text.is_empty() {
                    return effects;
                }
                Change::TaskText(id, text)
            }
            ToDoInput::Tick { id, done } => Change::Tick(id, done.then_some(now)),
            ToDoInput::RemoveTask(id) => Change::RemoveTask(id),
            ToDoInput::ClearDone => Change::ClearDone,
            ToDoInput::NoReply(room) => {
                let latest = self
                    .state
                    .rooms
                    .iter()
                    .find(|known| known.id == room)
                    .and_then(|known| known.preview.as_ref());
                let Some(at) = latest.map(|preview| preview.at) else {
                    return effects;
                };
                Change::NoReply(room, at)
            }
            ToDoInput::Drafts => {
                effects.extend(self.ask_drafts());
                return effects;
            }
            ToDoInput::Draft { room, text } => {
                effects.extend(self.write_draft(room, text));
                return effects;
            }
        };
        self.change_to_do(change);
        effects
    }

    /// The change that makes `task`, or a notice when there are too many
    /// left to do.
    fn room_for_task(&mut self, task: ToDoTask) -> Option<Change> {
        let tasks = &self.state.bookmarks.to_do.tasks;
        let known = tasks.iter().any(|known| known.id == task.id);
        if !known && tasks.iter().filter(|task| task.done_at.is_none()).count() >= TASKS {
            self.state.notice = Some("You can have at most 500 tasks.".into());
            return None;
        }
        Some(Change::Task(Box::new(task)))
    }

    /// Deletes a chat's draft, or puts back one deleted where nothing was
    /// written since; the other side isn't shown typing for it.
    fn write_draft(&mut self, room: String, text: String) -> Vec<Effect> {
        let written = self.state.drafts.get(&room);
        let blank = written.is_none_or(|draft| draft.trim().is_empty());
        if blank == text.is_empty() {
            return vec![];
        }
        self.state.drafts.insert(room.clone(), text.clone());
        if self.state.preview {
            return vec![];
        }
        vec![Effect::Backend(Command::SaveDraft { room, body: text })]
    }

    /// Has them read from disk for this account, once, or `again`, off the
    /// window's thread, which a file another program holds kept waiting.
    /// [`Event::KeptToDo`] follows.
    pub(super) fn read_to_do(&mut self, again: bool) -> Option<Effect> {
        if self.state.preview || !(again || self.state.to_do_unread()) {
            return None;
        }
        // Another account's never show in this one.
        if self.state.to_do_unread() {
            self.state.bookmarks.to_do = ToDo::default();
        }
        self.state
            .bookmarks
            .to_do
            .read_for
            .clone_from(&self.state.discord_user);
        #[cfg(feature = "discord")]
        if backcord_discord::cache::keeps_files() {
            return Some(self.ask_to_do());
        }
        // Without the key they can't be read yet, which isn't having none.
        // The tests keep no files.
        #[cfg(feature = "discord")]
        {
            let tests = cfg!(any(test, feature = "test-fixtures"));
            self.state.bookmarks.to_do.failed = !tests;
        }
        None
    }

    #[cfg(feature = "discord")]
    pub(super) fn ask_to_do(&mut self) -> Effect {
        let number = super::bookmarks::next_read();
        let to_do = &mut self.state.bookmarks.to_do;
        to_do.asked = Some(number);
        to_do.changed = false;
        Effect::Backend(Command::Discord(DiscordCommand::KeptToDo(number)))
    }

    /// They came from disk. What couldn't be read stays as it is here, and
    /// is tried again: the window asks while [`ToDo::failed`].
    #[cfg(feature = "discord")]
    pub(super) fn kept_to_do_came(&mut self, number: u64, kept: Option<ToDo>) -> Vec<Effect> {
        let to_do = &mut self.state.bookmarks.to_do;
        // Another account's, or an earlier read's.
        if to_do.asked != Some(number) {
            return vec![];
        }
        to_do.asked = None;
        // A change made meanwhile may not be in what was read.
        if to_do.changed {
            return vec![self.ask_to_do()];
        }
        to_do.failed = kept.is_none();
        if let Some(kept) = kept {
            *to_do = ToDo {
                read_for: to_do.read_for.take(),
                known: true,
                ..kept
            };
        }
        vec![]
    }

    /// Makes `change` here at once, and on disk soon, off the window's thread,
    /// to what the disk has by then; [`super::on_not_kept`] says when it can't.
    /// With no login to keep it for, it isn't made, and a notice says so.
    fn change_to_do(&mut self, change: Change) {
        #[cfg(feature = "discord")]
        if !self.state.preview && !taken(on_disk(change.clone())) {
            // Nobody asked for the place read in a chat to be kept.
            if !matches!(change, Change::Reached(..)) {
                self.state.notice = Some(NOT_TAKEN.into());
            }
            return;
        }
        self.state.bookmarks.to_do.change(&change);
        self.state.bookmarks.to_do.changed = true;
    }
}

/// Makes `change` on disk soon; whether there's a login to keep it for.
#[cfg(feature = "discord")]
fn on_disk(change: Change) -> bool {
    backcord_discord::cache::change_to_do_soon(move |kept| {
        let mut to_do = ToDo::from_kept(std::mem::take(kept));
        to_do.change(&change);
        *kept = to_do.kept();
    })
}

/// Keeps how far a chat to read later was read as BACKCORD ends, from any
/// thread: its window may be gone.
pub fn keep_reached(room: String, item: String) {
    #[cfg(feature = "discord")]
    on_disk(Change::Reached(room, item));
    #[cfg(not(feature = "discord"))]
    let _ = (room, item);
}

/// Whether the cache took a change to a login's files.
#[cfg(all(feature = "discord", not(any(test, feature = "test-fixtures"))))]
pub(super) fn taken(taken: bool) -> bool {
    taken
}

#[cfg(all(feature = "discord", any(test, feature = "test-fixtures")))]
thread_local! {
    static REFUSED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The tests link no login: each change is taken, unless they refuse them.
#[cfg(all(feature = "discord", any(test, feature = "test-fixtures")))]
pub(super) fn taken(_: bool) -> bool {
    !REFUSED.get()
}

/// Has this test's changes refused, as with no login linked.
#[cfg(all(feature = "discord", any(test, feature = "test-fixtures")))]
pub fn refuse_changes(refused: bool) {
    REFUSED.set(refused);
}

/// `text` without the room around it, at most `most` characters of it.
fn cut(text: &str, most: usize) -> String {
    let cut: String = text.trim().chars().take(most).collect();
    cut.trim_end().to_owned()
}

/// What's on disk for the login now, or none when it can't be read. It reads
/// the disk, and tries again for a while: never on the window's thread.
#[cfg(feature = "discord")]
pub(crate) fn kept_to_do() -> Option<ToDo> {
    backcord_discord::cache::read_to_do().map(ToDo::from_kept)
}
