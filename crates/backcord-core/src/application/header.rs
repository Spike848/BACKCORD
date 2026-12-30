//! What a conversation's header opens: its pinned messages, a search of a
//! DM's messages or a whole server's, and the picker that adds friends to a
//! DM.

use super::*;
#[cfg(feature = "discord")]
use backcord_discord::search::{MAX_LENGTH, asks_anything};

/// Without Discord nothing is searched: a search is Discord's.
#[cfg(not(feature = "discord"))]
const MAX_LENGTH: usize = 512;

#[cfg(not(feature = "discord"))]
fn asks_anything(_query: &str, _server: bool) -> bool {
    false
}

impl Pins {
    /// Takes `item` off the list, as it's being unpinned.
    pub(super) fn take_off(&mut self, item: &str) {
        if let Some(Ok(pinned)) = self.messages.as_mut()
            && let Some(mut place) = pinned.iter().position(|message| message.item == item)
        {
            let message = pinned.remove(place);
            // Its place with those taken off before it still there.
            self.removed.sort_by_key(|(known, _)| *known);
            for (known, _) in &self.removed {
                place += usize::from(*known <= place);
            }
            self.removed.push((place, message));
        }
        self.unpinned.push(item.to_owned());
    }

    /// Lists `item` again where it was, still pinned.
    fn put_back(&mut self, item: &str) {
        self.unpinned.retain(|known| known != item);
        let Some(at) = self
            .removed
            .iter()
            .position(|(_, message)| message.item == item)
        else {
            return;
        };
        let (place, message) = self.removed.remove(at);
        let before = self.removed.iter().filter(|(known, _)| *known < place);
        let place = place.saturating_sub(before.count());
        if let Some(Ok(pinned)) = self.messages.as_mut()
            && pinned.iter().all(|known| known.item != item)
        {
            pinned.insert(place.min(pinned.len()), message);
        }
    }
}

/// How many pages of a search's results are kept as they were seen.
const SEEN_PAGES: usize = 5;

impl Search {
    /// Keeps the results on screen as their page's, without their pictures,
    /// and shows `page` as it was seen, if it was.
    fn show_seen(&mut self, page: u32) {
        if let Some(of) = self.results_of {
            let left = self.results.iter().map(|hit| chat::SearchHit {
                room: hit.room.clone(),
                message: put_aside::without_pictures(hit.message.clone()),
                thread: hit.thread.clone(),
            });
            let left = (of, left.collect());
            self.seen.retain(|(known, _)| *known != of);
            self.seen.push(left);
        }
        if let Some(at) = self.seen.iter().position(|(known, _)| *known == page) {
            self.results = self.seen.remove(at).1;
            self.results_of = Some(page);
        }
        if self.seen.len() > SEEN_PAGES {
            self.seen.remove(0);
        }
    }

    /// Lets go of the pages seen: they're of another order, or may not stay.
    pub(super) fn forget_seen(&mut self) {
        self.seen = Vec::new();
        self.results_of = None;
    }
}

impl Application {
    /// Shows the open conversation's pins, or closes them. Those it had
    /// when they last closed show at once, until Discord's come.
    pub(super) fn show_pins(&mut self, shown: bool) -> Vec<Effect> {
        self.close_pins();
        let Some(room) = self
            .state
            .conversation_that(|can| can.pins)
            // A forum's messages are its posts'.
            .filter(|room| shown && !room.forum)
            .map(|room| room.id.clone())
        else {
            return vec![];
        };
        self.state.add_people = None;
        let mut effects = self.close_threads();
        let kept = self.put_aside.pins_of(&room);
        self.put_aside.pins_waiting = kept.is_some().then(|| room.clone());
        self.state.pins = Some(Pins {
            room: room.clone(),
            messages: kept.map(Ok),
            unpinned: Vec::new(),
            removed: Vec::new(),
        });
        effects.push(Effect::Backend(Command::Discord(DiscordCommand::Pins {
            room,
        })));
        effects
    }

    pub(super) fn pins_came(&mut self, room: String, result: Result<Vec<ChatMessage>, String>) {
        if let Some(pins) = self.state.pins.as_mut().filter(|pins| pins.room == room) {
            self.put_aside.pins_waiting = None;
            if result.is_err() {
                self.put_aside.forget_pins(&room);
            }
            pins.messages = Some(result.map(|pinned| {
                let mut kept = Vec::with_capacity(pinned.len());
                for (place, message) in pinned.into_iter().enumerate() {
                    if pins.unpinned.contains(&message.item) {
                        // Pages and pictures still come after a pin's X took
                        // it off.
                        pins.removed.retain(|(_, known)| known.item != message.item);
                        pins.removed.push((place, message));
                    } else {
                        kept.push(message);
                    }
                }
                kept
            }));
        }
    }

    /// Discord refused to unpin `item`: the pins on screen list it again,
    /// where it was.
    pub(super) fn unpin_refused(&mut self, room: &str, item: &str) {
        if let Some(pins) = self.state.pins.as_mut().filter(|pins| pins.room == room) {
            pins.put_back(item);
        }
    }

    /// Searches for `query` from the box, the newest first, as each new
    /// search from Discord's box does; or with nothing typed, ends the
    /// search. Discord doesn't search a box holding only filters' keys, nor
    /// past its longest.
    pub(super) fn search(&mut self, query: String) -> Vec<Effect> {
        self.search_by(query, chat::SearchSort::Newest)
    }

    /// Searches for `query` in the order the results shown have: another of
    /// their tabs.
    pub(super) fn search_tab(&mut self, query: String) -> Vec<Effect> {
        let sort = self
            .state
            .search
            .as_ref()
            .map_or(chat::SearchSort::Newest, |search| search.sort);
        self.search_by(query, sort)
    }

    fn search_by(&mut self, query: String, sort: chat::SearchSort) -> Vec<Effect> {
        let query: String = query.trim().chars().take(MAX_LENGTH).collect();
        let (Some(place), false) = (self.state.search_place(), query.is_empty()) else {
            self.state.search = None;
            return vec![];
        };
        if !asks_anything(&query, discord::parse_server(&place).is_some()) {
            return vec![];
        }
        // The count shown stays while the same search runs again, as the
        // client keeps it for the same query and order.
        let total = self
            .state
            .search
            .as_ref()
            .filter(|known| known.place == place && known.query == query && known.sort == sort)
            .map_or(0, |known| known.total);
        let search = Search {
            place,
            query,
            sort,
            total,
            loading: true,
            ..Search::default()
        };
        let command = search_command(&search);
        self.state.search = Some(search);
        vec![command]
    }

    /// Shows `page` of the results, unless a page is on its way, as the
    /// client's pages wait for the one asked for. One seen a moment ago
    /// shows at once as it was, until Discord's answer.
    pub(super) fn search_page(&mut self, page: u32) -> Vec<Effect> {
        let Some(search) = self
            .state
            .search
            .as_mut()
            .filter(|search| !search.loading && page < search.pages().max(1))
        else {
            return vec![];
        };
        search.show_seen(page);
        search.page = page;
        search.loading = true;
        search.error = None;
        vec![search_command(search)]
    }

    /// Searches again in `sort`'s order from the first page; not while a
    /// search is on its way, as the client's Sort menu waits.
    pub(super) fn search_sort(&mut self, sort: chat::SearchSort) -> Vec<Effect> {
        let Some(search) = self
            .state
            .search
            .as_mut()
            .filter(|search| !search.loading && search.sort != sort)
        else {
            return vec![];
        };
        search.forget_seen();
        search.sort = sort;
        search.page = 0;
        search.loading = true;
        search.error = None;
        search.kept = KeptSearch::default();
        vec![search_command(search)]
    }

    /// Search on This PC: looks for what's searched among the messages kept
    /// on disk of `rooms`, those the window may show; once for each search,
    /// and not once Discord's answer is there.
    pub(super) fn search_kept(&mut self, rooms: Vec<String>) -> Vec<Effect> {
        let Some(search) = self
            .state
            .search
            .as_mut()
            .filter(|search| !search.kept.asked)
        else {
            return vec![];
        };
        search.kept.asked = true;
        if rooms.is_empty() || !search.shows_kept() {
            return vec![];
        }
        search.kept.loading = true;
        let mut previews = Vec::new();
        if crate::extras::search_files_here() {
            for (key, preview) in &self.state.file_previews {
                // As `file_preview_key` writes it.
                if let FilePreview::Shown(text, _) = preview
                    && let Some((item, index)) = key.rsplit_once('/')
                    && let Ok(index) = index.parse::<usize>()
                {
                    previews.push((item.to_owned(), index, text.clone()));
                }
            }
        }
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::SearchKept {
                place: search.place.clone(),
                query: search.query.clone(),
                sort: search.sort,
                rooms,
                previews,
            },
        ))]
    }

    /// Takes what this computer had for the search on screen: once Discord's
    /// answer came, only what's in files, with Search Inside Files. What the
    /// timeline hides stays hidden: Hide Messages' and Block Keywords'
    /// messages, and those of people blocked, ignored or hidden.
    pub(super) fn found_kept(
        &mut self,
        (place, query, sort): (String, String, chat::SearchSort),
        mut total: u32,
        mut hits: Vec<chat::SearchHit>,
        words: String,
        mut files: chat::FilesFound,
    ) {
        let state = &self.state;
        // `line` is what shows of a file.
        let hides = |message: &ChatMessage, line: &str| {
            let user = discord::sender_user(&message.sender);
            let own = user.is_some() && user == state.discord_user.as_deref();
            crate::extras::hides_item(&message.item)
                || !own
                    && (crate::extras::blocks_text(&message.body)
                        || crate::extras::blocks_text(line)
                        || crate::extras::hides_person(&message.sender)
                        || user.is_some_and(|user| {
                            state.is_blocked(user)
                                || state.discord_ignored.iter().any(|ignored| ignored == user)
                        }))
        };
        hits.retain(|hit| {
            let hidden = hides(&hit.message, "");
            if hidden {
                total = total.saturating_sub(1);
            }
            !hidden
        });
        files.hits.retain(|found| {
            let hidden = hides(&found.hit.message, &found.line);
            if hidden {
                files.total = files.total.saturating_sub(1);
            }
            !hidden
        });
        let Some(search) = self.state.search.as_mut().filter(|search| {
            search.kept.loading
                && search.place == place
                && search.query == query
                && search.sort == sort
        }) else {
            return;
        };
        if !search.shows_kept() {
            total = 0;
            hits.clear();
        }
        search.kept = KeptSearch {
            asked: true,
            loading: false,
            total,
            hits,
            words,
            files,
        };
    }

    /// Takes a page of results for the search on screen, if it's the page
    /// it asked for, or Discord's word that it's still indexing. A page
    /// comes again once its pictures have.
    pub(super) fn found(
        &mut self,
        place: String,
        query: String,
        sort: chat::SearchSort,
        offset: u32,
        result: Result<chat::Searched, String>,
    ) {
        let Some(search) = self.state.search.as_mut().filter(|search| {
            search.place == place
                && search.query == query
                && search.sort == sort
                && search.page * SEARCH_PAGE == offset
        }) else {
            return;
        };
        // The page shown again, with its pictures; anything else nobody
        // waits for is late.
        if !search.loading {
            if let Ok(chat::Searched::Page { hits, .. }) = result
                && hits.len() == search.results.len()
                && hits
                    .iter()
                    .zip(&search.results)
                    .all(|(hit, shown)| hit.message.item == shown.message.item)
            {
                search.results = hits;
            }
            return;
        }
        if let Ok(chat::Searched::Indexing { again }) = result {
            search.indexing = true;
            search.loading = again;
            return;
        }
        search.loading = false;
        search.indexing = false;
        match result {
            Ok(chat::Searched::Indexing { .. }) => {}
            Ok(chat::Searched::Page {
                total,
                hits,
                words,
                indexing_older,
            }) => {
                search.indexing_older = indexing_older;
                search.total = total;
                search.words = words;
                search.results = hits;
                search.results_of = Some(search.page);
                // This computer's give way to them, and aren't held, but
                // for what's in files, which may be still on its way.
                let kept = std::mem::take(&mut search.kept);
                search.kept = KeptSearch {
                    asked: kept.asked,
                    loading: kept.loading && crate::extras::search_files_here(),
                    words: kept.words,
                    files: kept.files,
                    ..KeptSearch::default()
                };
            }
            Err(error) => search.error = Some(error),
        }
    }

    pub(super) fn open_add_people(&mut self) -> Vec<Effect> {
        let room = self
            .state
            .dm_that(|can| can.group_dms)
            .filter(|_| self.state.discord_online)
            .map(|room| room.id.clone());
        if let Some(room) = room {
            self.close_pins();
            self.state.add_people = Some(AddPeople {
                room,
                ..AddPeople::default()
            });
        }
        vec![]
    }

    pub(super) fn choose_person(&mut self, user: String) -> Vec<Effect> {
        let room = self.state.group_room();
        let Some(picker) = self
            .state
            .add_people
            .as_mut()
            .filter(|picker| !picker.adding)
        else {
            return vec![];
        };
        if let Some(index) = picker.chosen.iter().position(|chosen| chosen == &user) {
            picker.chosen.remove(index);
        } else if picker.chosen.len() < room {
            picker.chosen.push(user);
        }
        picker.error = None;
        let same = self.same_group();
        if let Some(picker) = self.state.add_people.as_mut() {
            picker.same = same;
        }
        vec![]
    }

    /// Adds those chosen to the group DM, or with a one-to-one DM, makes a
    /// group of them and its other person, as Discord's client does; the
    /// DM itself stays as it was.
    pub(super) fn add_people(&mut self) -> Vec<Effect> {
        let person = self.state.one_to_one().and_then(|room| room.person.clone());
        let Some(picker) = self
            .state
            .add_people
            .as_mut()
            .filter(|picker| !picker.adding && !picker.chosen.is_empty())
        else {
            return vec![];
        };
        picker.adding = true;
        picker.error = None;
        let command = match person {
            Some(person) => DiscordCommand::AddToGroup {
                room: None,
                users: std::iter::once(person)
                    .chain(picker.chosen.iter().cloned())
                    .collect(),
                ring: false,
            },
            None => DiscordCommand::AddToGroup {
                room: Some(picker.room.clone()),
                users: picker.chosen.clone(),
                ring: false,
            },
        };
        vec![Effect::Backend(Command::Discord(command))]
    }

    /// Makes an invite link to the group DM the picker adds to, as its "Or,
    /// send an invite link" does: a group's, not a one-to-one DM's, while
    /// Discord is connected; it lasts a day.
    pub(super) fn group_invite_link(&mut self) -> Vec<Effect> {
        let one_to_one = self.state.one_to_one().is_some();
        let Some(picker) = self
            .state
            .add_people
            .as_mut()
            .filter(|picker| !one_to_one && !picker.making_link && picker.link.is_none())
        else {
            return vec![];
        };
        if self.state.preview {
            picker.link_error = Some("The preview can't make invite links.".into());
            return vec![];
        }
        picker.making_link = true;
        picker.link_error = None;
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::CreateInvite {
                room: picker.room.clone(),
                max_age: GROUP_INVITE_AGE,
                max_uses: 0,
                temporary: false,
                guest: false,
                // The picker asks once: the room tells its answer.
                ask: 0,
            },
        ))]
    }

    /// The group's invite link made, or why not, while its picker shows.
    pub(super) fn group_link_made(&mut self, room: &str, result: &Result<String, String>) {
        let Some(picker) = self
            .state
            .add_people
            .as_mut()
            .filter(|picker| picker.room == room && picker.making_link)
        else {
            return;
        };
        picker.making_link = false;
        match result {
            Ok(code) => picker.link = Some(format!("https://discord.gg/{code}")),
            Err(error) => picker.link_error = Some(error.clone()),
        }
    }

    /// A group made opens once the DM list has it.
    pub(super) fn group_changed(&mut self, result: Result<String, String>) {
        // New message's, of the friends ticked there.
        if let Some(new_dm) = self
            .state
            .new_dm
            .as_mut()
            .filter(|new_dm| new_dm.grouping())
        {
            match result {
                Ok(room) => {
                    self.state.new_dm = None;
                    self.pending_open = Some(room);
                }
                Err(error) => {
                    new_dm.starting = false;
                    new_dm.error = Some(error);
                }
            }
            return;
        }
        match result {
            Ok(room) => {
                // One added from a menu leaves a picker opened since alone.
                if self
                    .state
                    .add_people
                    .take_if(|picker| picker.adding)
                    .is_some()
                    && self.state.selected.as_ref() != Some(&room)
                {
                    self.pending_open = Some(room);
                }
            }
            Err(error) => match &mut self.state.add_people {
                Some(picker) if picker.adding => {
                    picker.adding = false;
                    picker.error = Some(error);
                }
                _ => self.state.notice = Some(error),
            },
        }
    }
}

/// The command that loads `search`'s page.
fn search_command(search: &Search) -> Effect {
    Effect::Backend(Command::Discord(DiscordCommand::Search {
        place: search.place.clone(),
        query: search.query.clone(),
        sort: search.sort,
        offset: search.page * SEARCH_PAGE,
    }))
}
