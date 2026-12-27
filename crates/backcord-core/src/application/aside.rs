//! A Discord thread shown beside the open channel, in place of its member
//! list, as Discord opens a thread from a message: its timeline, history and
//! composer, beside the selected room's. Expanding it shows it in place of
//! the channel.
//!
//! Side by Side keeps a whole conversation in the same place
//! ([`AppState::split`]): another channel of the open one's server, or
//! another DM beside a DM. A thread or its form takes its place while open,
//! and it waits while the window or the open conversation has no place for
//! it: [`Application::settle_split`] shows and hides it after every action
//! and event, so nothing else needs to know of it.

use super::*;

/// The thread beside the open channel, or the conversation kept there.
#[derive(Clone, Debug, Default)]
pub struct Aside {
    /// Its room id.
    pub room: String,
    /// Its timeline came.
    pub ready: bool,
    pub messages: Arc<Vec<Arc<ChatMessage>>>,
    pub loading_history: bool,
    /// Its first message is loaded.
    pub history_start: bool,
    pub history_failed: bool,
    /// The message its new ones follow, as [`AppState::seen`] is the
    /// selected room's: the last read when it showed, or the newest its
    /// first messages had.
    pub seen: Option<String>,
}

impl AppState {
    /// Whether what shows beside is the conversation Side by Side keeps
    /// there, not a thread.
    pub fn split_shown(&self) -> bool {
        self.split.is_some() && self.split.as_ref() == self.aside.as_ref().map(|aside| &aside.room)
    }

    /// Whether `room` may show beside the conversation open now: a text
    /// channel of the same server, or a DM beside a DM. Someone's menu, a
    /// profile, the emoji and the mentions go by the open conversation's
    /// server, so beside another server's they would act in the wrong one
    /// (docs/split-chat.md).
    pub fn can_split(&self, room: &str) -> bool {
        let Some(open) = self.selected_room().filter(|_| self.shows_text()) else {
            return false;
        };
        let Some(beside) = self.room(room).map(Arc::as_ref) else {
            return false;
        };
        let discord = |room: &ChatRoom| room.network == Network::Discord;
        open.id != beside.id
            && !beside.voice
            && !beside.forum
            && !beside.locked
            && !beside.request
            && beside.parent.is_none()
            && (self.preview || discord(open) && discord(beside))
            && self.same_place(open, beside)
    }

    /// Whether two conversations are of one server, or both direct.
    fn same_place(&self, one: &ChatRoom, other: &ChatRoom) -> bool {
        if one.direct || other.direct {
            return one.direct && other.direct;
        }
        if let (Some((one, _)), Some((other, _))) =
            (discord::parse_room(&one.id), discord::parse_room(&other.id))
        {
            return one == other;
        }
        // The preview's rooms don't name their server.
        self.servers
            .iter()
            .any(|server| server.channels.contains(&one.id) && server.channels.contains(&other.id))
    }

    /// The thread beside the open channel, as it lists.
    pub fn aside_room(&self) -> Option<&ChatRoom> {
        let aside = self.aside.as_ref()?;
        self.rooms
            .iter()
            .map(Arc::as_ref)
            .find(|room| room.id == aside.room)
    }

    /// What the composer of the thread beside holds: its draft, or the text
    /// of the option written with a command there.
    pub fn aside_draft(&self) -> &str {
        let aside = self.aside.as_ref();
        aside.map_or("", |aside| self.composer_text(&aside.room))
    }

    /// The message the thread beside's composer replies to.
    pub fn aside_compose(&self) -> Option<&Compose> {
        self.compose.get(&self.aside.as_ref()?.room)
    }

    /// The files waiting in the thread beside's composer.
    pub fn aside_staged(&self) -> &[chat::Staged] {
        self.aside
            .as_ref()
            .and_then(|aside| self.staged.get(&aside.room))
            .map_or(&[], Vec::as_slice)
    }

    /// Whether files can be added to the thread beside's next message.
    pub fn aside_can_attach(&self) -> bool {
        self.aside.as_ref().is_some_and(|aside| {
            self.can_write_in(&aside.room)
                && !self.preview
                && self.aside_staged().len() < chat::MAX_FILES
        })
    }

    /// Why files dropped on the thread beside can't go with its next
    /// message, if they can't.
    pub fn aside_drop_refusal(&self, paths: &[PathBuf]) -> Option<chat::Refusal> {
        let limit = self.aside_room().map_or(0, |room| room.upload_limit);
        chat::Refusal::of(paths, self.aside_staged().len(), limit)
    }

    /// Whether the thread beside's next files can be marked as spoilers.
    pub fn aside_can_mark_spoilers(&self) -> bool {
        self.aside_room()
            .is_some_and(|room| room.capabilities.spoilers)
    }

    /// Whether a room's timeline is on screen: it's selected, or the thread
    /// beside the open channel.
    pub fn shows_room(&self, room: &str) -> bool {
        self.selected.as_deref() == Some(room)
            || self.aside.as_ref().is_some_and(|aside| aside.room == room)
    }

    /// The room whose timeline shows an item: the thread beside the open
    /// channel, or the selected room.
    pub fn room_of(&self, item: &str) -> Option<&String> {
        match &self.aside {
            Some(aside) if aside.messages.iter().any(|message| message.item == item) => {
                Some(&aside.room)
            }
            _ => self.selected.as_ref(),
        }
    }

    /// Whether this account can write in a room on screen: the selected one
    /// or the thread beside it, once its timeline came.
    pub fn can_write_in(&self, room: &str) -> bool {
        let ready = match &self.aside {
            Some(aside) if aside.room == room => aside.ready,
            _ => self.selected.as_deref() == Some(room) && self.room_ready,
        };
        !self.busy
            && ready
            && self
                .rooms
                .iter()
                .find(|listed| listed.id == room)
                .is_some_and(|listed| self.writable(listed))
    }

    /// What reacting this account may do in a room on screen, once its
    /// timeline came, as [`Self::can_write_in`] asks of writing.
    pub fn reacts_in(&self, room: &str) -> Reacts {
        let ready = match &self.aside {
            Some(aside) if aside.room == room => aside.ready,
            _ => self.selected.as_deref() == Some(room) && self.room_ready,
        };
        if !ready || self.busy {
            return Reacts::None;
        }
        // Asked for each message in view: the open room is known without
        // looking through them all.
        self.selected_room()
            .filter(|open| open.id == room)
            .or_else(|| {
                let listed = self.rooms.iter().find(|listed| listed.id == room)?;
                Some(&**listed)
            })
            .map_or(Reacts::None, |listed| self.reactable(listed))
    }

    /// The room of the composer an action names: the thread's beside, when
    /// `aside`, else the selected room's.
    pub fn composer_room(&self, aside: bool) -> Option<String> {
        if aside {
            self.aside.as_ref().map(|aside| aside.room.clone())
        } else {
            self.selected.clone()
        }
    }

    /// Whether the composer of a room on screen can send what it holds.
    pub fn can_send_in(&self, room: &str) -> bool {
        let draft = self.drafts.get(room).map_or("", String::as_str);
        let staged = self
            .staged
            .get(room)
            .is_some_and(|staged| !staged.is_empty());
        self.can_write_in(room) && self.sending.is_none() && (!draft.trim().is_empty() || staged)
    }

    /// Whether a message can go to a Discord room that isn't on screen,
    /// straight to Discord, as a reply from its notification does: this
    /// account may write there while Discord is connected. The preview
    /// sends nowhere.
    pub fn can_send_unopened(&self, room: &str) -> bool {
        Network::of(room) == Network::Discord
            && !self.busy
            && !self.preview
            && self
                .rooms
                .iter()
                .find(|listed| listed.id == room)
                .is_some_and(|listed| self.writable(listed))
    }

    /// Why text written outside the window, a reply from a notification or
    /// an agent's message, can't go to `room` now; none when it can. A
    /// Matrix room sends only from its open timeline.
    pub fn send_refusal(&self, room: &str) -> Option<&'static str> {
        if self.sending.is_some() {
            Some("Couldn't send your reply: another message is still sending.")
        } else if self.can_write_in(room) || self.can_send_unopened(room) {
            None
        } else if Network::of(room) != Network::Discord {
            Some("Couldn't send your reply. Open the conversation to send it.")
        } else {
            Some("Couldn't send your reply: you can't send messages there now.")
        }
    }

    /// Why a voice message recorded in `room` can't go now; none when it
    /// can. The window keeps the recording until it can.
    pub fn voice_message_refusal(&self, room: &str) -> Option<&'static str> {
        if self.sending.is_some() {
            Some("Another message is still sending. Send your voice message after it.")
        } else if !self.can_write_in(room) {
            Some("Your voice message can't go now. It's kept here to send later.")
        } else if !self
            .rooms
            .iter()
            .any(|known| known.id == room && known.voice_messages)
        {
            Some(Disabled::VOICE_MESSAGES)
        } else {
            None
        }
    }
}

impl Application {
    /// Keeps `room` beside the open conversation, in place of what shows
    /// there.
    pub(super) fn open_beside(&mut self, room: String) -> Vec<Effect> {
        if !self.state.can_split(&room) {
            return vec![];
        }
        self.state.split = Some(room.clone());
        // The window asks only where there's room.
        self.state.split_folded = false;
        // A thread Discord is making keeps its form until it's there.
        let starting = self
            .state
            .new_thread
            .as_ref()
            .is_some_and(|form| form.starting);
        if starting || self.state.split_shown() {
            return vec![];
        }
        self.show_split(room)
    }

    fn show_split(&mut self, room: String) -> Vec<Effect> {
        let effects = self.show_aside(room);
        // The preview's samples are all there is.
        if self.state.preview
            && let Some(aside) = &mut self.state.aside
        {
            let samples = self.samples.get(&aside.room).cloned().unwrap_or_default();
            aside.seen = samples.last().map(|newest| newest.item.clone());
            aside.messages = Arc::new(samples);
            aside.ready = true;
            aside.history_start = true;
        }
        effects
    }

    /// Shows the conversation kept beside once it has a place and nothing
    /// else is there, and hides it once it has none. Runs after every action
    /// and event: with none kept, it's one look.
    pub(super) fn settle_split(&mut self) -> Vec<Effect> {
        let Some(room) = self.state.split.as_deref() else {
            return vec![];
        };
        let shown = self.state.split_shown();
        let fits = !self.state.split_folded && self.state.can_split(room);
        if shown && !fits {
            return self.close_aside();
        }
        if shown || !fits || self.state.aside.is_some() || self.state.new_thread.is_some() {
            return vec![];
        }
        let room = room.to_owned();
        self.show_split(room)
    }

    /// Closes what shows beside, as its Close does: the conversation kept
    /// there is let go of, and a thread gives its place back to it.
    pub(super) fn leave_aside(&mut self) -> Vec<Effect> {
        if self.state.split_shown() {
            self.state.split = None;
        }
        self.close_aside()
    }

    /// Shows a Discord thread beside the open channel, as clicking its link
    /// in a message does: at once when it's listed, else once Discord gives
    /// it. Anything but a thread opens as itself.
    pub(super) fn open_aside(&mut self, room: String) -> Vec<Effect> {
        if self.state.selected.as_ref() == Some(&room)
            || self
                .state
                .aside
                .as_ref()
                .is_some_and(|aside| aside.room == room)
        {
            return vec![];
        }
        match self.state.rooms.iter().find(|listed| listed.id == room) {
            Some(listed) if listed.parent.is_some() => self.show_aside(room),
            Some(_) => self.open(room, false),
            None => self.open_thread(room, true),
        }
    }

    pub(super) fn show_aside(&mut self, room: String) -> Vec<Effect> {
        let kept = self.drop_new_thread();
        // Undo Send: what it holds for the thread shown until now goes
        // before this one takes its place, as when it closes.
        let old = self.state.aside.as_ref().map(|aside| aside.room.clone());
        let mut effects = match old.filter(|old| *old != room) {
            Some(old) => self.sendguard_flush_in(&old),
            None => vec![],
        };
        self.end_aside_edit();
        self.let_go_unread();
        let seen = self
            .state
            .rooms
            .iter()
            .find(|listed| listed.id == room)
            .and_then(|listed| listed.last_read.clone());
        self.state.aside = Some(Aside {
            room: room.clone(),
            seen,
            ..Default::default()
        });
        self.aside_visible.clear();
        effects.extend(kept);
        effects.push(Effect::Backend(Command::Aside(Some(room.clone()))));
        // A new thread's first message is read as its timeline comes, just
        // before it goes: read now, it could end up half a command.
        if self.first_message.as_ref() != Some(&room) {
            effects.extend(self.slash_again(&room));
        }
        effects
    }

    pub(super) fn close_aside(&mut self) -> Vec<Effect> {
        self.pending_aside = None;
        // A new thread's first message stays in its composer.
        self.first_message = None;
        // Undo Send: what it holds for the thread goes before it closes.
        let mut effects = match self.state.aside.as_ref().map(|aside| aside.room.clone()) {
            Some(room) => self.sendguard_flush_in(&room),
            None => vec![],
        };
        self.end_aside_edit();
        self.aside_with_hidden = None;
        if self.state.aside.take().is_none() {
            return vec![];
        }
        self.let_go_unread();
        self.aside_visible.clear();
        effects.push(Effect::Backend(Command::Aside(None)));
        effects
    }

    /// Ends the edit of a message of the thread beside as it goes: open but
    /// out of sight, it kept other edits, such as a Sed Edit, from starting.
    fn end_aside_edit(&mut self) {
        let beside = self.state.aside.as_ref().map(|aside| &aside.room);
        if self
            .state
            .edit
            .as_ref()
            .is_some_and(|edit| Some(&edit.room) == beside)
        {
            self.cancel_edit();
        }
    }

    /// Shows the thread beside the open channel in place of the channel.
    pub(super) fn expand_aside(&mut self) -> Vec<Effect> {
        let Some(room) = self.state.aside.as_ref().map(|aside| aside.room.clone()) else {
            return vec![];
        };
        let mut effects = self.leave_aside();
        effects.extend(self.open(room, false));
        effects
    }

    /// Loads the page before the oldest message the thread beside shows.
    pub(super) fn aside_earlier(&mut self) -> Vec<Effect> {
        let Some(aside) = self.state.aside.as_mut() else {
            return vec![];
        };
        // Its messages didn't come: it's asked for anew.
        if !aside.ready && std::mem::take(&mut aside.history_failed) {
            return vec![Effect::Backend(Command::Aside(Some(aside.room.clone())))];
        }
        if !aside.ready || aside.loading_history || aside.history_start || self.state.busy {
            return vec![];
        }
        aside.loading_history = true;
        aside.history_failed = false;
        vec![Effect::Backend(Command::Earlier(aside.room.clone()))]
    }

    /// The thread beside shows its newest messages, and reads them.
    pub(super) fn aside_timeline(&mut self, messages: Vec<Arc<ChatMessage>>) -> Vec<Effect> {
        let messages = self.without_hidden_beside(Arc::new(messages));
        let Some(aside) = self.state.aside.as_mut() else {
            return vec![];
        };
        if let Some(first) = aside.messages.first()
            && !messages.iter().any(|message| message.item == first.item)
        {
            aside.history_start = false;
        }
        if !std::mem::replace(&mut aside.ready, true) {
            aside.history_failed = false;
        }
        // A thread is Discord's, ordered by snowflakes, so only one never
        // read needs its newest.
        if aside.seen.is_none() {
            aside.seen = messages.last().map(|newest| newest.item.clone());
        }
        let before = std::mem::replace(&mut aside.messages, messages.clone());
        let room = aside.room.clone();
        self.end_deleted(&room, &before, &messages);
        drop((before, messages));
        self.show_sent_commands();
        let mut effects = self.mark_aside_read();
        // A thread just started gets the first message its form held.
        // One that may be an app's command waits in the composer for the
        // thread's list, as any does, and is run by the person's Enter.
        if self.first_message.take_if(|first| *first == room).is_some()
            && !self.writes_command_in(&room)
        {
            let draft = self.state.draft_in(&room).to_owned();
            effects.extend(self.slash_draft(&room, &draft).unwrap_or_default());
            if !self.writes_command_in(&room) {
                effects.extend(self.send_from(room));
            }
        }
        effects
    }

    pub(super) fn aside_history(&mut self, direction: chat::Direction, history: chat::History) {
        let Some(aside) = self.state.aside.as_mut() else {
            return;
        };
        // Refused before any showed, it offers to try again rather than
        // looking as if it loaded for ever.
        if direction == chat::Direction::Latest && !aside.ready {
            aside.history_failed = history == chat::History::Failed;
        }
        if direction != chat::Direction::Earlier {
            return;
        }
        aside.loading_history = false;
        match history {
            chat::History::Loaded { start, .. } => aside.history_start = start,
            chat::History::Failed => aside.history_failed = true,
        }
    }

    /// Reads the thread beside, as the open channel is read while it shows,
    /// unless Mark Unread marked it unread since it opened.
    pub(super) fn mark_aside_read(&self) -> Vec<Effect> {
        match (self.state.aside.as_ref(), self.state.aside_room()) {
            (Some(aside), Some(room))
                if aside.ready
                    && self.looked_at()
                    && rooms::to_read(room)
                    && self.held_unread.as_ref() != Some(&room.id) =>
            {
                vec![Effect::Backend(Command::MarkRead {
                    room: room.id.clone(),
                    sync: self.state.sync_discord_reads,
                })]
            }
            _ => vec![],
        }
    }

    /// Sends what the thread beside's composer holds, or runs the command
    /// written there.
    pub(super) fn send_aside(&mut self) -> Vec<Effect> {
        match self.state.composer_room(true) {
            Some(room) => self.send_from(room),
            None => vec![],
        }
    }
}
