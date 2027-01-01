//! A Discord channel's list of its threads, as its header's Threads button
//! opens it in Discord's client: the active threads this account is in,
//! the other active ones, then older, archived ones, a page at a time, or
//! the threads a search of their names finds. The active ones are the
//! server's, as its snapshot shares them; only the archived pages and a
//! search's results are kept, and only while the list is open.
//!
//! Starting a thread, from a message's menu, the list or the composer's
//! menu, opens Discord's "New Thread" form beside the channel, in place of
//! its member list: a name, whether it's private, and the first message,
//! which BACKCORD sends once the thread opens beside the channel.

use super::*;
use crate::chat::ListedThread;

/// How many archived threads a page holds, as Discord's client asks.
const THREAD_PAGE: u32 = 25;

/// How many replies a chain needs, the one being written among them,
/// before the composer suggests a thread, as Discord's does ("Want to make
/// it easier to follow this chain of N replies?"). Discord's client keeps
/// its own count out of its strings; this is BACKCORD's.
pub const THREAD_SUGGESTION_REPLIES: usize = 4;

/// The longest a thread's name may be, in characters.
pub const THREAD_NAME_LIMIT: usize = 100;
/// How long a name Discord's client makes from a message may grow before
/// it's cut.
const DEFAULT_NAME: usize = 40;

/// Where in Discord's client a thread starts, which it tells Discord.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreadFrom {
    /// A message's menu.
    Message,
    /// The list of threads' Create button, or its empty list's.
    List,
    /// The composer's + menu.
    PlusButton,
}

impl ThreadFrom {
    fn location(self) -> &'static str {
        match self {
            Self::Message => "Message",
            Self::List => "Thread Browser Toolbar",
            Self::PlusButton => "Plus Button",
        }
    }
}

/// Discord's "New Thread" form, while it's open beside its channel.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewThread {
    /// The channel's room id.
    pub room: String,
    /// The message it starts from, by item, if any.
    pub message: Option<String>,
    pub name: String,
    /// What an empty name becomes: one made from the message, as Discord's
    /// client makes it; empty without one, when a name is required.
    pub default_name: String,
    /// The first message, which BACKCORD sends once the thread opens.
    pub body: String,
    pub private: bool,
    /// The form offers a private thread, and offers only that.
    pub can_private: bool,
    pub only_private: bool,
    pub starting: bool,
    pub error: Option<String>,
    /// Closing it asks first, as something was written.
    pub leaving: bool,
    location: &'static str,
}

/// A channel's list of its threads, while it's open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThreadList {
    /// The channel's room id.
    pub room: String,
    /// The archived threads loaded, in Discord's order.
    pub archived: Vec<ListedThread>,
    /// Discord has more archived threads after them.
    pub more: bool,
    /// Where the next page starts.
    pub next: u32,
    /// A page is on its way.
    pub loading: bool,
    /// Those loaded are from when a forum last showed, until its first page
    /// answers.
    pub kept: bool,
    pub error: Option<String>,
    /// A search of the threads' names, while it shows.
    pub search: Option<ThreadSearch>,
}

/// A search of a channel's threads by name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThreadSearch {
    pub query: String,
    /// What it found, in Discord's order, or why it failed; `None` while
    /// it's on its way.
    pub found: Option<Result<Vec<ListedThread>, String>>,
    /// Discord found more after them, and where their next page starts;
    /// whether it's on its way, and why it failed.
    pub more: bool,
    pub next: u32,
    pub loading: bool,
    pub error: Option<String>,
}

impl ThreadList {
    /// A list of a channel's threads, by room id, that loads its archived
    /// ones with `archived`, from the first page.
    pub(super) fn open(room: String, archived: bool) -> (Self, Vec<Effect>) {
        let list = Self {
            room: room.clone(),
            loading: archived,
            ..Self::default()
        };
        let effects = match archived {
            true => vec![Effect::Backend(Command::Discord(DiscordCommand::Threads {
                room,
                query: None,
                offset: 0,
            }))],
            false => vec![],
        };
        (list, effects)
    }

    /// Searches the threads' names; an empty query shows the list again.
    pub(super) fn search(&mut self, query: String) -> Vec<Effect> {
        let query = query.trim().to_owned();
        if query.is_empty() {
            self.search = None;
            return vec![];
        }
        self.search = Some(ThreadSearch {
            query: query.clone(),
            ..ThreadSearch::default()
        });
        vec![Effect::Backend(Command::Discord(DiscordCommand::Threads {
            room: self.room.clone(),
            query: Some(query),
            offset: 0,
        }))]
    }

    /// There are archived threads still to load, or a page that failed, the
    /// first one too, to ask for again; while a search shows, more of what
    /// it found.
    pub fn wants_more(&self) -> bool {
        match &self.search {
            Some(search) => search.more || search.error.is_some(),
            None => self.more || self.error.is_some(),
        }
    }

    /// A page of what shows is on its way: of the archived threads, or of
    /// what a search found after its first.
    pub fn page_coming(&self) -> bool {
        self.search
            .as_ref()
            .map_or(self.loading, |search| search.loading)
    }

    /// Why the last page of what shows didn't come.
    pub fn page_error(&self) -> Option<&String> {
        match &self.search {
            Some(search) => search.error.as_ref(),
            None => self.error.as_ref(),
        }
    }

    /// Loads the next page of archived threads, or of what a search found
    /// while one shows, or the one that failed, unless one is on its way or
    /// there are no more.
    pub(super) fn more(&mut self) -> Vec<Effect> {
        if !self.wants_more() || self.page_coming() {
            return vec![];
        }
        if let Some(search) = &mut self.search {
            search.loading = true;
            search.error = None;
            return vec![Effect::Backend(Command::Discord(DiscordCommand::Threads {
                room: self.room.clone(),
                query: Some(search.query.clone()),
                offset: search.next,
            }))];
        }
        self.loading = true;
        self.error = None;
        vec![Effect::Backend(Command::Discord(DiscordCommand::Threads {
            room: self.room.clone(),
            query: None,
            offset: self.next,
        }))]
    }

    /// No answer can come any more: a page or a search under way fails, to
    /// be asked for again.
    pub(super) fn stopped(&mut self) {
        if std::mem::take(&mut self.loading) {
            self.error = Some(STOPPED.into());
        }
        if let Some(search) = &mut self.search {
            if search.found.is_none() {
                search.found = Some(Err(STOPPED.into()));
            }
            if std::mem::take(&mut search.loading) {
                search.error = Some(STOPPED.into());
            }
        }
    }

    /// Leaves out a thread that was deleted. Discord counts pages from the
    /// first archived thread: with one fewer before it, the next starts one
    /// earlier.
    pub(super) fn forget(&mut self, room: &str) {
        let before = self.archived.len();
        self.archived.retain(|thread| thread.room != room);
        // A page on its way is known by where it was asked to start.
        if self.archived.len() < before && !self.loading && !self.kept {
            self.next = self.next.saturating_sub(1).max(1);
        }
        if let Some(ThreadSearch {
            found: Some(Ok(found)),
            next,
            loading,
            ..
        }) = &mut self.search
        {
            let before = found.len();
            found.retain(|thread| thread.room != room);
            if found.len() < before && !*loading {
                *next = next.saturating_sub(1).max(1);
            }
        }
    }

    /// Leaves out of the loaded pages the threads that opened again since,
    /// which show among the active ones: Discord no longer counts them, so
    /// the next page starts that many earlier, or it would skip as many.
    pub(super) fn reopened(&mut self, known: &[ListedThread]) {
        let open: HashSet<&str> = known
            .iter()
            .filter(|thread| !thread.archived)
            .map(|thread| thread.room.as_str())
            .collect();
        let before = self.archived.len();
        self.archived
            .retain(|thread| !open.contains(thread.room.as_str()));
        let gone = (before - self.archived.len()) as u32;
        if gone > 0 && !self.kept {
            self.next = self.next.saturating_sub(gone).max(1);
        }
    }

    /// Puts the threads the server knows in place of those a search found.
    #[cfg(feature = "discord")]
    fn follow_found(&mut self, known: Vec<ListedThread>) {
        let Some(ThreadSearch {
            found: Some(Ok(found)),
            ..
        }) = &mut self.search
        else {
            return;
        };
        let mut known: HashMap<String, ListedThread> = known
            .into_iter()
            .map(|thread| (thread.room.clone(), thread))
            .collect();
        for thread in found {
            if let Some(now) = known.remove(&thread.room) {
                *thread = now;
            }
        }
    }

    /// Takes a page, if it's the one asked for.
    pub(super) fn came(
        &mut self,
        query: Option<String>,
        offset: u32,
        result: Result<(Vec<ListedThread>, bool), String>,
    ) {
        match query {
            Some(query) => {
                let Some(search) = self.search.as_mut().filter(|search| search.query == query)
                else {
                    return;
                };
                if offset == 0 {
                    search.more = matches!(result, Ok((_, true)));
                    search.next = THREAD_PAGE;
                    search.loading = false;
                    search.error = None;
                    search.found = Some(result.map(|(threads, _)| threads));
                } else if search.loading && search.next == offset {
                    search.loading = false;
                    match (result, &mut search.found) {
                        (Ok((threads, more)), Some(Ok(found))) => {
                            for thread in threads {
                                if !found.iter().any(|known| known.room == thread.room) {
                                    found.push(thread);
                                }
                            }
                            search.more = more;
                            search.next = offset + THREAD_PAGE;
                        }
                        (Err(error), _) => search.error = Some(error),
                        (Ok(_), _) => {}
                    }
                }
            }
            None if self.loading && self.next == offset => {
                self.loading = false;
                match result {
                    Ok((threads, more)) => {
                        if std::mem::take(&mut self.kept) {
                            self.archived.clear();
                        }
                        for thread in threads {
                            if !self.archived.iter().any(|known| known.room == thread.room) {
                                self.archived.push(thread);
                            }
                        }
                        self.more = more;
                        self.next = offset + THREAD_PAGE;
                    }
                    Err(error) => self.error = Some(error),
                }
            }
            None => {}
        }
    }
}

/// What a list of threads shows, as Discord's client groups it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ThreadSections {
    /// Active threads this account is in, then the other active ones, each
    /// with the newest message first.
    pub joined: Vec<ListedThread>,
    pub other: Vec<ListedThread>,
    /// Archived threads, the newest message first.
    pub older: Vec<ListedThread>,
}

impl ThreadSections {
    pub fn is_empty(&self) -> bool {
        self.joined.is_empty() && self.other.is_empty() && self.older.is_empty()
    }
}

impl AppState {
    /// The channel whose threads the header's Threads button lists: the
    /// open Discord server text or announcement channel, or the channel of
    /// the open thread; not a forum.
    pub fn threads_channel(&self) -> Option<&str> {
        let room = self.conversation_that(|can| can.threads)?;
        if room.direct || room.voice || !self.discord_online {
            return None;
        }
        let channel = room.parent.as_deref().unwrap_or(&room.id);
        // A forum's posts show in it, and its posts have no threads.
        // Only a thread has a parent to look for; a channel was asked above.
        let forum = room.forum
            || (room.parent.is_some()
                && self
                    .rooms
                    .iter()
                    .any(|listed| listed.id == channel && listed.forum));
        (!forum).then_some(channel)
    }

    /// The list of threads on screen.
    pub fn thread_list(&self) -> Option<&ThreadList> {
        let room = self.threads_channel()?;
        self.threads.as_ref().filter(|list| list.room == room)
    }

    /// The "New Thread" form beside the open channel.
    pub fn new_thread(&self) -> Option<&NewThread> {
        self.new_thread
            .as_ref()
            .filter(|form| self.selected.as_ref() == Some(&form.room))
    }
}

/// The name Discord's client gives a thread started from a message whose
/// name was left empty: its embed's title, else the first line of its
/// text, each cut near 40 characters, else "Thread".
pub fn default_thread_name(message: &ChatMessage) -> String {
    let cut = |text: &str| -> String {
        if text.chars().count() <= DEFAULT_NAME {
            return text.to_owned();
        }
        // Whole words while they fit, else the first characters.
        let mut name = String::new();
        for word in text.split_whitespace() {
            let longer = match name.is_empty() {
                true => word.to_owned(),
                false => format!("{name} {word}"),
            };
            if longer.chars().count() > DEFAULT_NAME {
                break;
            }
            name = longer;
        }
        if name.is_empty() {
            name = text.chars().take(DEFAULT_NAME).collect();
        }
        name + "..."
    };
    if let Some(title) = message
        .embeds
        .iter()
        .map(|embed| embed.title.trim())
        .find(|title| !title.is_empty())
    {
        return cut(title);
    }
    let line = message
        .body
        .lines()
        .map(|line| line.trim_start_matches([' ', '#', '-']).trim())
        .find(|line| !line.is_empty());
    line.map_or_else(|| "Thread".to_owned(), cut)
}

impl Application {
    pub(super) fn show_threads(&mut self, shown: bool) -> Vec<Effect> {
        let mut effects = self.close_threads();
        let Some(room) = self
            .state
            .threads_channel()
            .filter(|_| shown)
            .map(str::to_owned)
        else {
            return effects;
        };
        self.close_pins();
        self.state.add_people = None;
        // Without its history, Discord's client lists only the active ones.
        let archived = self.may(&room, chat::Permission::ReadHistory);
        let (list, asked) = ThreadList::open(room, archived);
        self.state.threads = Some(list);
        effects.extend(asked);
        effects
    }

    /// Closes the list of threads, which forgets what it found.
    pub(super) fn close_threads(&mut self) -> Vec<Effect> {
        match self.state.threads.take() {
            Some(_) => vec![Effect::Backend(Command::Discord(
                DiscordCommand::CloseThreads,
            ))],
            None => vec![],
        }
    }

    /// Searches the threads' names, as Enter in the list's search does; an
    /// empty query shows the list again.
    pub(super) fn search_threads(&mut self, query: String) -> Vec<Effect> {
        self.state
            .threads
            .as_mut()
            .map_or_else(Vec::new, |list| list.search(query))
    }

    /// Loads the next page of archived threads, or of what a search found,
    /// as the list does when scrolled near its end.
    pub(super) fn more_threads(&mut self) -> Vec<Effect> {
        let known = self.known_before_more(self.state.threads.as_ref());
        self.state.threads.as_mut().map_or_else(Vec::new, |list| {
            list.reopened(&known);
            list.more()
        })
    }

    /// The threads the server knows of `list`'s channel, for
    /// [`ThreadList::reopened`]; none unless its next page would be asked
    /// for, as a page on its way is known by where it was asked to start.
    pub(super) fn known_before_more(&self, list: Option<&ThreadList>) -> Vec<ListedThread> {
        list.filter(|list| {
            list.wants_more() && !list.loading && list.search.is_none() && !list.archived.is_empty()
        })
        .map_or_else(Vec::new, |list| self.known_threads(&list.room))
    }

    /// Takes a page for the list on screen, or for the forum, if it's the
    /// one it asked for.
    pub(super) fn threads_came(
        &mut self,
        room: String,
        query: Option<String>,
        offset: u32,
        result: Result<(Vec<ListedThread>, bool), String>,
        starters: chat::PostStarters,
    ) -> Vec<Effect> {
        if let Some(list) = self.state.threads.as_mut().filter(|list| list.room == room) {
            list.came(query, offset, result);
            return vec![];
        }
        self.forum_page_came(room, query, offset, result, starters)
    }

    /// A thread was deleted: the open list of threads or forum leaves it
    /// out, archived pages and search alike.
    pub(super) fn thread_deleted(&mut self, room: &str) {
        if let Some(list) = &mut self.state.threads {
            list.forget(room);
        }
        if let Some(forum) = &mut self.state.forum {
            forum.list.forget(room);
            forum.starters.remove(room);
        }
        if let Some(forum) = &mut self.put_aside.forum {
            forum.list.forget(room);
            forum.starters.remove(room);
        }
    }

    /// What a search found, in the open list of threads or forum, takes the
    /// name, tags and state its threads now have, for those the server's
    /// new snapshot knows; the sections read them there themselves.
    #[cfg(feature = "discord")]
    pub(super) fn follow_found_threads(&mut self) {
        let searched = |list: &&ThreadList| {
            let search = list.search.as_ref();
            search
                .is_some_and(|search| matches!(&search.found, Some(Ok(found)) if !found.is_empty()))
        };
        let lists = [
            self.state.threads.as_ref(),
            self.state.forum.as_ref().map(|forum| &forum.list),
        ];
        let rooms = lists.map(|list| list.filter(searched).map(|list| list.room.clone()));
        let [threads, forum] =
            rooms.map(|room| room.map_or_else(Vec::new, |room| self.known_threads(&room)));
        if let Some(list) = &mut self.state.threads {
            list.follow_found(threads);
        }
        if let Some(open) = &mut self.state.forum
            && !forum.is_empty()
        {
            open.list.follow_found(forum);
        }
    }

    /// The list of threads on screen, by section: the active ones from the
    /// server as its snapshot shares it, the archived ones Discord gave
    /// with those the snapshot knows were archived since, as Discord's
    /// client merges them. `None` while no list shows.
    pub fn thread_sections(&self) -> Option<ThreadSections> {
        Some(self.sections(self.state.thread_list()?))
    }

    /// A list's threads by section, as [`Self::thread_sections`] gives
    /// them.
    pub(super) fn sections(&self, list: &ThreadList) -> ThreadSections {
        let mut sections = ThreadSections::default();
        let known = self.known_threads(&list.room);
        // Loaded pages reach back to the oldest of them; those the server
        // knows were archived after it join them. Until the first page
        // answers, none do, so they don't show and vanish again.
        let reach = match (list.next, list.more) {
            (0, _) if !list.kept => None,
            (0, _) | (_, true) => list.archived.iter().map(|thread| thread.last).min(),
            (_, false) => Some(0),
        };
        for thread in &known {
            let section = match (thread.archived, thread.joined) {
                (false, true) => &mut sections.joined,
                (false, false) => &mut sections.other,
                (true, _) if reach.is_some_and(|reach| thread.last >= reach) => &mut sections.older,
                (true, _) => continue,
            };
            section.push(thread.clone());
        }
        // Looked up, not searched for: a forum has thousands of both.
        let listed: HashSet<&str> = known.iter().map(|thread| thread.room.as_str()).collect();
        for thread in &list.archived {
            if !listed.contains(thread.room.as_str()) {
                sections.older.push(thread.clone());
            }
        }
        for section in [
            &mut sections.joined,
            &mut sections.other,
            &mut sections.older,
        ] {
            section.sort_by_key(|thread| std::cmp::Reverse(thread.last));
        }
        sections
    }

    /// Which threads this account may start in a Discord server's text or
    /// announcement channel, by room id, as Discord's client decides:
    /// public ones with Create Public Threads and Read Message History,
    /// private ones with Create Private Threads, in a text channel only.
    pub fn thread_starts(&self, room: &str) -> (bool, bool) {
        #[cfg(feature = "discord")]
        if let Some((server, Some(channel), _)) = self.discord_place(room)
            && let Some(channel) = server
                .text_channels
                .iter()
                .find(|known| known.id == channel)
        {
            let public = self.may(room, chat::Permission::CreatePublicThreads)
                && self.may(room, chat::Permission::ReadHistory);
            let private =
                !channel.announcement && self.may(room, chat::Permission::CreatePrivateThreads);
            return (public, private);
        }
        let _ = room;
        (false, false)
    }

    /// Discord's "Create a thread?" over the composer's reply: the message
    /// replied to, and how many replies its chain holds with the one being
    /// written, followed back through the messages loaded, once that is
    /// [`THREAD_SUGGESTION_REPLIES`] or more where a thread could start
    /// from it.
    pub fn thread_suggestion(&self) -> Option<(&str, usize)> {
        let Some(Compose::Reply { item, .. }) = self.state.compose() else {
            return None;
        };
        if !item.starts_with("d:") || !self.can_start_threads() {
            return None;
        }
        let mut replies = 1;
        let mut at = item.as_str();
        // A chain longer than the messages loaded can't loop forever.
        for _ in 0..self.state.messages.len() {
            let Some(parent) = self
                .state
                .messages
                .iter()
                .find(|message| message.item == at)
                .and_then(|message| message.reply.as_ref())
                .and_then(|reply| reply.item.as_deref())
            else {
                break;
            };
            replies += 1;
            at = parent;
        }
        (replies >= THREAD_SUGGESTION_REPLIES).then_some((item.as_str(), replies))
    }

    /// Whether a thread can start from the open channel's messages, which
    /// their menus offer.
    pub fn can_start_threads(&self) -> bool {
        self.state.discord_online
            && self
                .state
                .conversation_that(|can| can.threads)
                .is_some_and(|room| !room.direct && !room.voice && room.parent.is_none())
            && self
                .state
                .selected
                .as_deref()
                .is_some_and(|room| self.thread_starts(room).0)
    }

    /// Opens the "New Thread" form beside a channel: the open one, or for
    /// the list of threads, its channel, which opens if a thread of it
    /// shows. From a message, by item, it's a public thread named after it
    /// unless named; otherwise it needs a name, and may be private. The
    /// channel composer's text moves into the form's first message.
    pub(super) fn open_new_thread(
        &mut self,
        message: Option<String>,
        from: ThreadFrom,
    ) -> Vec<Effect> {
        let room = match from {
            ThreadFrom::List => self.state.thread_list().map(|list| list.room.clone()),
            ThreadFrom::Message | ThreadFrom::PlusButton => self
                .state
                .selected_room()
                .filter(|room| room.parent.is_none())
                .map(|room| room.id.clone()),
        };
        // Not while Discord makes another, whose form holds its first
        // message until then.
        let starting = self
            .state
            .new_thread
            .as_ref()
            .is_some_and(|form| form.starting);
        let Some(room) = room.filter(|_| self.state.discord_online && !starting) else {
            return vec![];
        };
        let (public, private) = self.thread_starts(&room);
        let default_name = match &message {
            Some(item) => match self.state.messages.iter().find(|known| &known.item == item) {
                Some(found) if public && item.starts_with("d:") => default_thread_name(found),
                _ => return vec![],
            },
            None if public || private => String::new(),
            None => return vec![],
        };
        // What the form already open for the channel has written stays;
        // another channel's goes back to its composer.
        let mut effects = vec![];
        if self
            .state
            .new_thread
            .as_ref()
            .is_some_and(|form| form.room != room)
        {
            effects.extend(self.drop_new_thread());
        }
        let (name, mut body) = self
            .state
            .new_thread
            .take()
            .map(|form| (form.name, form.body))
            .unwrap_or_default();
        effects.extend(self.close_threads());
        if self.state.selected.as_ref() != Some(&room) {
            effects.extend(self.open(room.clone(), false));
        }
        effects.extend(self.close_aside());
        if let Some(draft) = self
            .state
            .drafts
            .remove(&room)
            .filter(|draft| !draft.is_empty())
        {
            if !body.is_empty() {
                body.push('\n');
            }
            body.push_str(&draft);
            effects.push(Effect::Backend(Command::SaveDraft {
                room: room.clone(),
                body: String::new(),
            }));
        }
        let only_private = message.is_none() && private && !public;
        self.state.new_thread = Some(NewThread {
            room,
            can_private: message.is_none() && private,
            only_private,
            private: only_private,
            message,
            default_name,
            name,
            body,
            location: from.location(),
            ..NewThread::default()
        });
        effects
    }

    /// Writes the form's name, as a single line of at most
    /// [`THREAD_NAME_LIMIT`] characters, or its first message.
    pub(super) fn write_new_thread(&mut self, name: Option<String>, body: Option<String>) {
        let Some(form) = self.state.new_thread.as_mut().filter(|form| !form.starting) else {
            return;
        };
        if let Some(name) = name {
            form.name = name
                .replace(['\n', '\r'], " ")
                .chars()
                .take(THREAD_NAME_LIMIT)
                .collect();
        }
        if let Some(body) = body {
            form.body = body;
        }
        form.error = None;
    }

    pub(super) fn set_thread_private(&mut self, private: bool) {
        if let Some(form) = self
            .state
            .new_thread
            .as_mut()
            .filter(|form| form.can_private && !form.only_private && !form.starting)
        {
            form.private = private;
        }
    }

    /// Starts the thread the form describes, as its Create Thread does,
    /// unless it lacks a name or a first message.
    pub(super) fn create_thread(&mut self) -> Vec<Effect> {
        let Some(form) = self.state.new_thread.as_mut().filter(|form| !form.starting) else {
            return vec![];
        };
        let name = match form.name.trim() {
            "" => form.default_name.clone(),
            name => name.to_owned(),
        };
        if name.is_empty() {
            form.error = Some("Thread Name is required".into());
            return vec![];
        }
        if form.body.trim().is_empty() {
            form.error = Some("Starter Message is required".into());
            return vec![];
        }
        form.starting = true;
        form.error = None;
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::StartThread {
                room: form.room.clone(),
                message: form.message.clone(),
                name,
                private: form.private,
                location: form.location,
            },
        ))]
    }

    /// Lets go of the form as something else shows: its first message,
    /// which had left the channel's draft, is that draft again.
    pub(super) fn drop_new_thread(&mut self) -> Vec<Effect> {
        let Some(form) = self.state.new_thread.take() else {
            return vec![];
        };
        if form.body.trim().is_empty() {
            return vec![];
        }
        let (room, body) = (form.room, form.body);
        self.leave_command(&room);
        let body = match self.state.drafts.get(&room) {
            Some(written) if !written.trim().is_empty() => format!("{body}\n{written}"),
            _ => body,
        };
        self.state.drafts.insert(room.clone(), body.clone());
        vec![Effect::Backend(Command::SaveDraft { room, body })]
    }

    /// Closes the form, as its close button does, asking first when
    /// something was written in it; with `sure`, closes it anyway.
    pub(super) fn close_new_thread(&mut self, sure: bool) {
        let Some(form) = self.state.new_thread.as_mut().filter(|form| !form.starting) else {
            return;
        };
        let written = !form.name.trim().is_empty() || !form.body.trim().is_empty();
        if written && !sure {
            form.leaving = true;
        } else {
            self.state.new_thread = None;
        }
    }

    /// The thread started: it opens beside its channel, now if it lists,
    /// as Discord tells of it before answering, else once it does; the
    /// form's first message goes into it once its timeline has come.
    pub(super) fn thread_started(
        &mut self,
        room: String,
        result: Result<String, String>,
    ) -> Vec<Effect> {
        let Some(form) = self
            .state
            .new_thread
            .as_mut()
            .filter(|form| form.room == room && form.starting)
        else {
            return vec![];
        };
        // Another room showed while Discord made it: the first message
        // isn't sent unseen, and isn't lost either. It waits as the new
        // thread's draft, or on a refusal as the channel's again.
        if self.state.selected.as_ref() != Some(&room) {
            let body = std::mem::take(&mut form.body);
            self.state.new_thread = None;
            let room = match result {
                Ok(thread) => thread,
                Err(error) => {
                    self.state.notice = Some(error);
                    room
                }
            };
            if body.trim().is_empty() {
                return vec![];
            }
            self.leave_command(&room);
            let body = match self.state.drafts.get(&room) {
                Some(written) if !written.trim().is_empty() => format!("{body}\n{written}"),
                _ => body,
            };
            self.state.drafts.insert(room.clone(), body.clone());
            return vec![Effect::Backend(Command::SaveDraft { room, body })];
        }
        match result {
            Ok(thread) => {
                let body = std::mem::take(&mut form.body);
                self.state.new_thread = None;
                self.state.drafts.insert(thread.clone(), body);
                self.first_message = Some(thread.clone());
                if self.state.rooms.iter().any(|listed| listed.id == thread) {
                    return self.open_aside(thread);
                }
                self.pending_aside = Some(thread);
                vec![]
            }
            Err(error) => {
                form.starting = false;
                form.error = Some(error);
                vec![]
            }
        }
    }

    /// The threads of a channel, by room id, that the server's snapshot
    /// knows and this account may see.
    fn known_threads(&self, room: &str) -> Vec<ListedThread> {
        #[cfg(feature = "discord")]
        if let Some((server, Some(channel), _)) = self.discord_place(room)
            && let Some(snapshot) = &self.discord
        {
            let names = snapshot.names.read();
            return server
                .threads()
                .filter(|thread| {
                    thread.parent.as_deref() == Some(channel)
                        && thread.marks.access != backcord_discord::ready::Access::Hidden
                })
                .filter_map(|thread| {
                    discord::listed_thread(server, &names, thread.channel, thread.marks)
                })
                .collect();
        }
        let _ = room;
        vec![]
    }
}
