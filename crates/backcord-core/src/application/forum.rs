//! A Discord forum, which shows its posts in place of messages, as Discord's
//! client shows one: its active posts, pinned ones first, then its older,
//! archived ones a page at a time, or the posts a search of their titles
//! finds. Each post shows as a card with its first message. The active posts
//! are the server's, as its snapshot shares them; their first messages are
//! asked for ten at a time, for the cards near the top and then for more as
//! the list scrolls, as Discord's client asks for those it shows. Archived
//! pages and a search's results bring their own. The forum closed last keeps
//! its cards, which show at once when it opens again while all of it is
//! asked for anew.

use std::collections::{HashMap, HashSet};

use super::*;
use crate::chat::{ForumTag, ForumTagEdit, ListedThread, PostStarter, PostStarters, ShownEmoji};
use threads::ThreadList;

/// The most tags a forum has, and the longest a tag's name may be, as
/// Discord takes them.
pub const FORUM_TAGS: usize = 20;
pub const FORUM_TAG_NAME: usize = 50;

/// How a forum's posts are sorted, as its Sort & View menu offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ForumSort {
    /// By their latest message, Discord's Recent Activity.
    Activity,
    /// By when they were made, Discord's Creation Date.
    Creation,
}

/// A change to how the forum on screen shows its posts, from its header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForumViewChange {
    Sort(ForumSort),
    /// As a gallery of tiles, or with false a list.
    Gallery(bool),
    /// Whether a post needs all of the tags chosen to show, rather than any.
    MatchAll(bool),
    /// Shows only posts with this tag, by id, or any other chosen; chosen
    /// again, no longer.
    Tag(String),
    ClearTags,
}

/// What Edit Tags was given: in the channel settings while they're open,
/// else for the forum on screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForumTagsInput {
    Open,
    /// A tag's name, its emoji as Unicode text (none when empty), and
    /// whether only moderators give it, by its place in the list.
    Name(usize, String),
    Emoji(usize, String),
    /// A tag's emoji as the emoji picker gives it, a custom one too.
    Pick(usize, String),
    Moderated(usize, bool),
    Add,
    Remove(usize),
    Save,
    Close,
}

/// The forum's tags as Edit Tags changes them, while it's open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ForumTagsEditor {
    pub tags: Vec<ForumTagEdit>,
    /// Discord is taking them.
    pub saving: bool,
    pub error: Option<String>,
    /// Something was changed since it opened.
    edited: bool,
}

impl ForumTagsEditor {
    /// Whether closing it now would lose what was changed.
    pub(super) fn unsaved(&self) -> bool {
        self.edited && !self.saving
    }

    /// No answer can come any more: it can save again.
    pub(super) fn stopped(&mut self) {
        if std::mem::take(&mut self.saving) {
            self.error = Some(STOPPED.into());
        }
    }
}

/// How many cards want their first messages at first, and how many more
/// each time the list scrolls near its end: a page.
const CARDS: usize = 25;
/// How many posts' first messages one request asks for, as Discord's client
/// asks for them.
const STARTERS_PER_ASK: usize = 10;

/// The forum on screen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ForumView {
    /// Its archived posts and a search, as a channel's list of threads keeps
    /// them.
    pub list: ThreadList,
    /// Posts' first messages, by room id; none where it was deleted.
    pub starters: HashMap<String, Option<PostStarter>>,
    /// Those of them from when it last showed, to ask for again.
    stale: HashSet<String>,
    /// Posts whose first messages are on their way, by request.
    asking: Vec<Vec<String>>,
    /// Asking failed: it waits for the list to scroll before asking again.
    stalled: bool,
    /// How many cards, from the top, want their first messages.
    shown: usize,
    /// The last message read here when it opened, a snowflake: posts made
    /// after it, which this account never opened, are new.
    read: u64,
    /// How its header sorts and lays out its posts, where chosen, else as
    /// the forum's defaults say; and the tags it shows only posts with.
    pub sort: Option<ForumSort>,
    pub gallery: Option<bool>,
    pub tags: Vec<String>,
    /// Whether a post needs every tag chosen, rather than any, where
    /// chosen, else as the forum says.
    pub match_all: Option<bool>,
    /// Edit Tags, while it's open.
    pub editor: Option<ForumTagsEditor>,
}

/// The forum on screen with a number of its own, another each time it's
/// lent to be changed: who gathered its posts knows whether to again
/// ([`Application::forum_seen`]).
#[derive(Debug)]
pub struct ShownForum {
    view: ForumView,
    change: u64,
}

impl ShownForum {
    fn next() -> u64 {
        static CHANGES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        CHANGES.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    }
}

impl From<ForumView> for ShownForum {
    fn from(view: ForumView) -> Self {
        Self {
            view,
            change: Self::next(),
        }
    }
}

impl std::ops::Deref for ShownForum {
    type Target = ForumView;

    fn deref(&self) -> &ForumView {
        &self.view
    }
}

impl std::ops::DerefMut for ShownForum {
    fn deref_mut(&mut self) -> &mut ForumView {
        self.change = Self::next();
        &mut self.view
    }
}

/// What [`Application::forum_posts`] and the content filters' word on its
/// pictures are made from, cheap to compare: a busy account's window looks
/// many times a second, and a forum has thousands of posts.
#[derive(Clone, Debug)]
pub struct ForumSeen {
    change: u64,
    privacy: std::sync::Weak<chat::Privacy>,
    /// Its server and this account's marks there, as the snapshot shares
    /// them until they change, and the people's names there.
    #[cfg(feature = "discord")]
    server: Option<ServerSeen>,
}

#[cfg(feature = "discord")]
type ServerSeen = (
    std::sync::Weak<backcord_discord::ready::Server>,
    std::sync::Weak<backcord_discord::marked::ServerMarks>,
    (u64, usize),
);

impl PartialEq for ForumSeen {
    fn eq(&self, other: &Self) -> bool {
        #[cfg(feature = "discord")]
        let server = match (&self.server, &other.server) {
            (Some((server, marks, names)), Some((server_then, marks_then, names_then))) => {
                server.ptr_eq(server_then) && marks.ptr_eq(marks_then) && names == names_then
            }
            (None, None) => true,
            _ => false,
        };
        #[cfg(not(feature = "discord"))]
        let server = true;
        server && self.change == other.change && self.privacy.ptr_eq(&other.privacy)
    }
}

/// A forum's posts as it shows them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ForumPosts {
    /// Its active posts, pinned ones first, then by their latest message,
    /// or by when they were made, as the forum sorts them.
    pub active: Vec<ForumPost>,
    /// Older, archived ones, by their latest message.
    pub older: Vec<ForumPost>,
    /// What a search of their titles found, while one shows: `None` while
    /// it's on its way, or why it failed.
    pub found: Option<Option<Result<Vec<ForumPost>, String>>>,
    /// They're sorted by when they were made, and show as a gallery.
    pub by_creation: bool,
    pub gallery: bool,
    /// Only posts with the tags chosen show, with all of them or any.
    pub filtered: bool,
    pub match_all: bool,
}

/// A post as its card shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ForumPost {
    pub thread: ListedThread,
    /// Its tags, in the forum's order.
    pub tags: Vec<ForumTag>,
    /// Its first message: `None` until it comes, `Some(None)` when it was
    /// deleted.
    pub starter: Option<Option<PostStarter>>,
    /// Made since the forum was last read, and never opened.
    pub new: bool,
}

/// What a forum says of its posts, besides them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ForumInfo {
    pub tags: Vec<ForumTag>,
    pub by_creation: bool,
    /// A post must take one of its tags.
    pub require_tag: bool,
    /// The emoji a post without reactions offers.
    pub reaction: Option<chat::ShownEmoji>,
    /// Its posts show as a gallery by default.
    pub gallery: bool,
    /// Several tags chosen show the posts with all of them by default.
    pub match_all: bool,
}

/// What the emoji picker gives (`name:id` for a custom one, or a Unicode
/// one), as a forum's tag or default reaction takes it, `known` the custom
/// ones this account has.
fn picked(key: &str, known: &[chat::CustomEmoji]) -> chat::PickedEmoji {
    match key.split_once(':') {
        Some((name, id)) if !name.is_empty() && !id.is_empty() => chat::PickedEmoji {
            id: Some(id.to_owned()),
            name: name.to_owned(),
            shown: ShownEmoji {
                text: format!(":{name}:"),
                picture: known
                    .iter()
                    .find(|emoji| emoji.id == id)
                    .map(|emoji| emoji.picture.clone()),
            },
        },
        _ => chat::PickedEmoji {
            id: None,
            name: key.to_owned(),
            shown: ShownEmoji {
                text: key.to_owned(),
                picture: None,
            },
        },
    }
}

impl ForumView {
    /// A page of posts, or first messages, is on its way.
    pub fn loading(&self) -> bool {
        self.list.page_coming() || !self.asking.is_empty()
    }

    /// No answer can come any more: what was on its way is asked for again
    /// as the list scrolls, and Edit Tags can save again.
    pub(super) fn stopped(&mut self) {
        self.list.stopped();
        if !self.asking.is_empty() {
            self.asking.clear();
            self.stalled = true;
        }
        if let Some(editor) = &mut self.editor {
            editor.stopped();
        }
    }

    /// Scrolling further wants more: of `cards`, some beyond those that
    /// have asked for their first messages, first messages that failed to
    /// come, or older posts still to load; while a search shows, more of
    /// what it found.
    pub fn wants_more(&self, cards: usize) -> bool {
        self.list.wants_more()
            || (self.list.search.is_none() && (self.stalled || cards > self.shown))
    }

    /// How many cards, from the top, asked for their first messages: a
    /// gallery shows as many, and more as it scrolls near its end.
    pub fn shown(&self) -> usize {
        self.shown
    }
}

impl AppState {
    /// The Discord forum on screen.
    pub fn forum(&self) -> Option<&ForumView> {
        self.forum
            .as_ref()
            .filter(|forum| self.selected.as_ref() == Some(&forum.list.room))
            .map(|forum| &**forum)
    }

    /// Edit Tags while it's open: in the channel settings, which cover the
    /// rest, or in the forum on screen.
    pub fn forum_tags_editor(&self) -> Option<&ForumTagsEditor> {
        match &self.channel_settings {
            Some(screen) => screen.tags.as_ref(),
            None => self.forum()?.editor.as_ref(),
        }
    }

    /// Where Edit Tags is kept, open or not, as
    /// [`AppState::forum_tags_editor`] finds it.
    fn forum_tags_place(&mut self) -> Option<&mut Option<ForumTagsEditor>> {
        match &mut self.channel_settings {
            Some(screen) => Some(&mut screen.tags),
            None => self.forum.as_mut().map(|forum| &mut forum.editor),
        }
    }
}

impl Application {
    /// Shows a forum, by room id, in place of messages: its posts, and the
    /// first messages of those on top. Discord sends its active posts, and
    /// any made while it shows, with the server's threads.
    pub(super) fn show_forum(&mut self, room: String) -> Vec<Effect> {
        let archived = self.may(&room, chat::Permission::ReadHistory);
        let (mut list, mut effects) = ThreadList::open(room.clone(), archived);
        // As it was left, until what's asked for comes; another's goes.
        let kept = self.put_aside.forum.take();
        let kept = kept.filter(|kept| archived && kept.list.room == room);
        let kept = kept.unwrap_or_default();
        list.kept = !kept.list.archived.is_empty();
        list.archived = kept.list.archived;
        let view = ForumView {
            list,
            stale: kept.starters.keys().cloned().collect(),
            starters: kept.starters,
            shown: CARDS,
            read: self.forum_read(&room),
            ..ForumView::default()
        };
        self.state.forum = Some(view.into());
        effects.push(Effect::Backend(Command::Discord(
            DiscordCommand::ViewForum { room },
        )));
        effects.extend(self.ask_starters());
        effects
    }

    /// Closes the forum, as another room shows: its first cards are kept for
    /// when it opens again, in place of the last one's.
    pub(super) fn close_forum(&mut self) -> Vec<Effect> {
        let Some(ShownForum { mut view, .. }) = self.state.forum.take() else {
            return vec![];
        };
        // Only the first page of the older ones is asked for as it opens.
        let first = view.list.archived.len().min(CARDS);
        for thread in view.list.archived.drain(first..) {
            view.starters.remove(&thread.room);
        }
        self.put_aside.forum = Some(ForumView {
            list: ThreadList {
                room: view.list.room,
                archived: view.list.archived,
                ..ThreadList::default()
            },
            starters: view.starters,
            ..ForumView::default()
        });
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::CloseThreads,
        ))]
    }

    /// Searches the posts' titles, as Enter in the forum's search does; an
    /// empty query shows the posts again.
    pub(super) fn search_posts(&mut self, query: String) -> Vec<Effect> {
        match self.state.forum.as_mut() {
            Some(forum) => forum.list.search(query),
            None => vec![],
        }
    }

    /// Wants another page of cards, as the list does when scrolled near its
    /// end: their first messages, and older posts once the active ones run
    /// out; or more of what a search found, while one shows.
    pub(super) fn more_posts(&mut self) -> Vec<Effect> {
        if let Some(forum) = self.state.forum.as_mut()
            && forum.list.search.is_some()
        {
            return forum.list.more();
        }
        let active = self.forum_posts().map_or(0, |posts| posts.active.len());
        let known = self.known_before_more(self.state.forum.as_ref().map(|forum| &forum.list));
        let Some(forum) = self.state.forum.as_mut() else {
            return vec![];
        };
        forum.shown += CARDS;
        forum.stalled = false;
        let mut effects = vec![];
        if forum.shown > active {
            forum.list.reopened(&known);
            effects.extend(forum.list.more());
        }
        effects.extend(self.ask_starters());
        effects
    }

    /// Takes a page of posts for the forum, if it's the one it asked for,
    /// with their first messages.
    pub(super) fn forum_page_came(
        &mut self,
        room: String,
        query: Option<String>,
        offset: u32,
        result: Result<(Vec<ListedThread>, bool), String>,
        starters: PostStarters,
    ) -> Vec<Effect> {
        let Some(forum) = self
            .state
            .forum
            .as_mut()
            .filter(|forum| forum.list.room == room)
        else {
            return vec![];
        };
        for (post, starter) in starters {
            forum.stale.remove(&post);
            forum.starters.insert(post, starter);
        }
        forum.list.came(query, offset, result);
        self.ask_starters()
    }

    /// Takes first messages for the forum's cards, and asks for the next
    /// ones they want.
    pub(super) fn posts_came(
        &mut self,
        room: String,
        posts: Vec<String>,
        result: Result<PostStarters, String>,
    ) -> Vec<Effect> {
        // What an earlier visit asked for says nothing of the posts asked
        // for now: taken as theirs, it would call them deleted.
        let Some((forum, at)) = self
            .state
            .forum
            .as_mut()
            .filter(|forum| forum.list.room == room)
            .and_then(|forum| {
                let at = forum.asking.iter().position(|asked| *asked == posts)?;
                Some((forum, at))
            })
        else {
            return vec![];
        };
        let asked = forum.asking.remove(at);
        match result {
            Ok(starters) => {
                // One Discord didn't answer for was deleted, though its card
                // showed one from before.
                for post in asked {
                    if forum.stale.remove(&post) {
                        forum.starters.insert(post, None);
                    } else {
                        forum.starters.entry(post).or_insert(None);
                    }
                }
                forum.starters.extend(starters);
            }
            Err(error) => {
                tracing::debug!(%error, "a forum's first messages didn't come");
                forum.stalled = true;
            }
        }
        self.ask_starters()
    }

    /// Asks for the first messages the cards on top want, unless some are
    /// on their way: the posts the server's snapshot knows, as archived
    /// pages and searches bring their own. A page of cards is asked for
    /// together, ten posts to a request.
    pub(super) fn ask_starters(&mut self) -> Vec<Effect> {
        let wanted: Vec<String> = match self.state.forum.as_ref() {
            Some(forum) if forum.asking.is_empty() && !forum.stalled => {
                // Where Discord may refuse them, one request finds out.
                let most = match self.may(&forum.list.room, chat::Permission::ReadHistory) {
                    true => CARDS,
                    false => STARTERS_PER_ASK,
                };
                let posts = self.forum_posts().unwrap_or_default();
                // Older ones from before are answered for by their page.
                let older = posts.older.iter().filter(|_| !forum.list.kept);
                posts
                    .active
                    .iter()
                    .chain(older)
                    .take(forum.shown)
                    .filter(|post| {
                        post.starter.is_none() || forum.stale.contains(&post.thread.room)
                    })
                    .take(most)
                    .map(|post| post.thread.room.clone())
                    .collect()
            }
            _ => return vec![],
        };
        let Some(forum) = self.state.forum.as_mut().filter(|_| !wanted.is_empty()) else {
            return vec![];
        };
        forum.asking = wanted
            .chunks(STARTERS_PER_ASK)
            .map(<[String]>::to_vec)
            .collect();
        let room = &forum.list.room;
        let ask = |posts: &Vec<String>| {
            Effect::Backend(Command::Discord(DiscordCommand::Posts {
                room: room.clone(),
                posts: posts.clone(),
            }))
        };
        forum.asking.iter().map(ask).collect()
    }

    /// What the forum's posts are made from now, while one shows: they are
    /// the same as long as this is.
    pub fn forum_seen(&self) -> Option<ForumSeen> {
        self.state.forum()?;
        let forum = self.state.forum.as_ref()?;
        Some(ForumSeen {
            change: forum.change,
            privacy: Arc::downgrade(&self.state.discord_privacy),
            #[cfg(feature = "discord")]
            server: self
                .discord_place(&forum.list.room)
                .zip(self.discord.as_ref())
                .map(|((server, _, _), snapshot)| {
                    (
                        Arc::downgrade(&server.server),
                        Arc::downgrade(&server.marks),
                        snapshot.names.read().state_in(&server.id),
                    )
                }),
        })
    }

    /// The forum's posts as it shows them, while one shows.
    pub fn forum_posts(&self) -> Option<ForumPosts> {
        let forum = self.state.forum()?;
        let info = self.forum_info(&forum.list.room).unwrap_or_default();
        let sections = self.sections(&forum.list);
        let post = |thread: &ListedThread| ForumPost {
            tags: info
                .tags
                .iter()
                .filter(|tag| thread.tags.contains(&tag.id))
                .cloned()
                .collect(),
            starter: forum.starters.get(&thread.room).cloned(),
            new: !thread.archived && !thread.opened && created(thread) > forum.read,
            thread: thread.clone(),
        };
        let by_creation = forum
            .sort
            .map_or(info.by_creation, |sort| sort == ForumSort::Creation);
        // Only those with a tag chosen, or with all of them. One deleted
        // since it was chosen has no button to take it off: no filter.
        let match_all = forum.match_all.unwrap_or(info.match_all);
        let kept: Vec<&String> = forum
            .tags
            .iter()
            .filter(|chosen| info.tags.iter().any(|tag| tag.id == **chosen))
            .collect();
        let tagged = |thread: &&ListedThread| {
            let mut chosen = kept.iter();
            kept.is_empty()
                || if match_all {
                    chosen.all(|tag| thread.tags.contains(tag))
                } else {
                    chosen.any(|tag| thread.tags.contains(tag))
                }
        };
        let mut active: Vec<_> = sections
            .joined
            .iter()
            .chain(&sections.other)
            .filter(tagged)
            .map(post)
            .collect();
        let order = |post: &ForumPost| match by_creation {
            true => created(&post.thread),
            false => post.thread.last,
        };
        active.sort_by_key(|post| (!post.thread.pinned, std::cmp::Reverse(order(post))));
        let mut older: Vec<_> = sections.older.iter().filter(tagged).map(post).collect();
        if by_creation {
            older.sort_by_key(|post| std::cmp::Reverse(created(&post.thread)));
        }
        let found = forum.list.search.as_ref().map(|search| {
            search.found.as_ref().map(|found| {
                found
                    .clone()
                    .map(|found| found.iter().filter(tagged).map(post).collect())
            })
        });
        Some(ForumPosts {
            active,
            older,
            found,
            by_creation,
            gallery: forum.gallery.unwrap_or(info.gallery),
            filtered: !kept.is_empty(),
            match_all,
        })
    }

    /// An emoji picked for a forum, by the picker's key.
    pub(super) fn picked_emoji(&self, key: &str) -> chat::PickedEmoji {
        let ids = key.split_once(':').map(|(_, id)| id).into_iter().collect();
        picked(key, &self.emoji_by_id(&ids))
    }

    /// What the forum, by room id, says of its posts.
    pub fn forum_info(&self, room: &str) -> Option<ForumInfo> {
        #[cfg(feature = "discord")]
        if let Some((server, Some(channel), _)) = self.discord_place(room)
            && let Some(forum) = server
                .server
                .channel(channel)
                .and_then(|channel| channel.forum.as_deref())
        {
            return Some(ForumInfo {
                tags: discord::forum_tags(forum),
                by_creation: forum.by_creation,
                require_tag: forum.require_tag,
                reaction: forum.reaction.as_ref().map(discord::shown_emoji),
                gallery: forum.gallery,
                match_all: forum.match_all,
            });
        }
        let _ = room;
        None
    }

    /// Sorts, lays out or filters the forum's posts, as its header does;
    /// cards that come into view ask for their first messages.
    pub(super) fn change_forum_view(&mut self, change: ForumViewChange) -> Vec<Effect> {
        let room = match self.state.forum() {
            Some(forum) => forum.list.room.clone(),
            None => return vec![],
        };
        let known = self.forum_info(&room).unwrap_or_default().tags;
        let Some(forum) = self.state.forum.as_mut() else {
            return vec![];
        };
        match change {
            ForumViewChange::Sort(sort) => forum.sort = Some(sort),
            ForumViewChange::Gallery(gallery) => forum.gallery = Some(gallery),
            ForumViewChange::MatchAll(all) => forum.match_all = Some(all),
            ForumViewChange::Tag(tag) => {
                if let Some(at) = forum.tags.iter().position(|chosen| *chosen == tag) {
                    forum.tags.remove(at);
                } else if known.iter().any(|known| known.id == tag) {
                    forum.tags.push(tag);
                }
            }
            ForumViewChange::ClearTags => forum.tags.clear(),
        }
        self.ask_starters()
    }

    /// Whether this account may change a forum's tags, by its room id: with
    /// Manage Channels there, while Discord is connected.
    pub fn may_edit_forum_tags(&self, room: &str) -> bool {
        self.state.discord_online
            && !self.state.preview
            && self.may(room, chat::Permission::ManageChannels)
    }

    /// Edit Tags for the forum whose settings are open, else for the one on
    /// screen: opened with its tags as Discord has them, changed, then saved
    /// whole, as Discord's client saves them.
    pub(super) fn forum_tags_input(&mut self, input: ForumTagsInput) -> Vec<Effect> {
        let room = match &self.state.channel_settings {
            Some(screen) => screen
                .overview
                .as_ref()
                .is_some_and(|(original, _)| original.forum.is_some())
                .then(|| screen.room.clone()),
            None => self.state.forum().map(|forum| forum.list.room.clone()),
        };
        let Some(room) = room else {
            return vec![];
        };
        if input == ForumTagsInput::Open {
            if !self.may_edit_forum_tags(&room) {
                return vec![];
            }
            let tags = self.forum_tag_edits(&room);
            if let Some(place) = self.state.forum_tags_place() {
                *place = Some(ForumTagsEditor {
                    tags,
                    ..ForumTagsEditor::default()
                });
            }
            return vec![];
        }
        let chosen = match &input {
            ForumTagsInput::Pick(_, key) => Some(self.picked_emoji(key)),
            _ => None,
        };
        let Some(place) = self.state.forum_tags_place() else {
            return vec![];
        };
        if input == ForumTagsInput::Close {
            // Held back once, as the channel settings hold them.
            if let Some(editor) = place.as_mut().filter(|editor| editor.unsaved())
                && editor.error.as_deref() != Some(super::server_settings::UNSAVED)
            {
                editor.error = Some(super::server_settings::UNSAVED.to_owned());
                return vec![];
            }
            *place = None;
            return vec![];
        }
        let Some(editor) = place.as_mut().filter(|editor| !editor.saving) else {
            return vec![];
        };
        if input != ForumTagsInput::Save {
            editor.edited = true;
            // Changed since that was said, closing says it again.
            if editor.error.as_deref() == Some(super::server_settings::UNSAVED) {
                editor.error = None;
            }
        }
        match input {
            ForumTagsInput::Name(at, name) => {
                if let Some(tag) = editor.tags.get_mut(at) {
                    tag.name = name.chars().take(FORUM_TAG_NAME).collect();
                }
            }
            ForumTagsInput::Emoji(at, emoji) => {
                if let Some(tag) = editor.tags.get_mut(at) {
                    let emoji = emoji.trim();
                    tag.emoji_id = None;
                    tag.emoji_name = (!emoji.is_empty()).then(|| emoji.to_owned());
                    tag.shown = tag.emoji_name.clone().map(|text| ShownEmoji {
                        text,
                        picture: None,
                    });
                }
            }
            ForumTagsInput::Pick(at, _) => {
                if let Some((tag, emoji)) = editor.tags.get_mut(at).zip(chosen) {
                    tag.emoji_id = emoji.id;
                    tag.emoji_name = Some(emoji.name);
                    tag.shown = Some(emoji.shown);
                }
            }
            ForumTagsInput::Moderated(at, moderated) => {
                if let Some(tag) = editor.tags.get_mut(at) {
                    tag.moderated = moderated;
                }
            }
            ForumTagsInput::Add => {
                if editor.tags.len() < FORUM_TAGS {
                    editor.tags.push(ForumTagEdit::default());
                }
            }
            ForumTagsInput::Remove(at) => {
                if at < editor.tags.len() {
                    editor.tags.remove(at);
                }
            }
            ForumTagsInput::Save => {
                let tags: Vec<ForumTagEdit> = editor
                    .tags
                    .iter()
                    .map(|tag| ForumTagEdit {
                        name: tag.name.trim().to_owned(),
                        ..tag.clone()
                    })
                    .collect();
                if tags.iter().any(|tag| tag.name.is_empty()) {
                    editor.error = Some("Every tag needs a name.".into());
                    return vec![];
                }
                editor.saving = true;
                editor.error = None;
                return vec![Effect::Backend(Command::Discord(
                    DiscordCommand::ForumTags { room, tags },
                ))];
            }
            ForumTagsInput::Open | ForumTagsInput::Close => {}
        }
        vec![]
    }

    /// Discord took the forum's tags, which close Edit Tags, or says why not.
    pub(super) fn forum_tags_saved(&mut self, room: &str, result: Result<(), String>) {
        let settings = self
            .state
            .channel_settings
            .as_mut()
            .filter(|screen| screen.room == room)
            .map(|screen| &mut screen.tags);
        let forum = self
            .state
            .forum
            .as_mut()
            .filter(|forum| forum.list.room == room)
            .map(|forum| &mut forum.editor);
        // Closed while they saved and opened again, Edit Tags stays.
        let Some(place) = [settings, forum]
            .into_iter()
            .flatten()
            .find(|place| matches!(place, Some(editor) if editor.saving))
        else {
            return;
        };
        match result {
            Ok(()) => *place = None,
            Err(error) => {
                if let Some(editor) = place {
                    editor.saving = false;
                    editor.error = Some(error);
                }
            }
        }
    }

    /// A forum's tags, by room id, as Edit Tags starts from them.
    fn forum_tag_edits(&self, room: &str) -> Vec<ForumTagEdit> {
        #[cfg(feature = "discord")]
        if let Some((server, Some(channel), _)) = self.discord_place(room)
            && let Some(forum) = server
                .server
                .channel(channel)
                .and_then(|channel| channel.forum.as_deref())
        {
            use backcord_discord::forum::Emoji;
            return forum
                .tags
                .iter()
                .map(|tag| {
                    let (emoji_id, emoji_name) = match &tag.emoji {
                        // Discord may send its id alone.
                        Some(Emoji::Custom { id, name, .. }) if name.is_empty() => {
                            let ids = std::collections::HashSet::from([id.as_str()]);
                            let known = self.emoji_by_id(&ids).into_iter().next();
                            let name = known.map(|emoji| emoji.text.trim_matches(':').to_owned());
                            (Some(id.clone()), name)
                        }
                        Some(Emoji::Custom { id, name, .. }) => {
                            (Some(id.clone()), Some(name.clone()))
                        }
                        Some(Emoji::Unicode(name)) => (None, Some(name.clone())),
                        None => (None, None),
                    };
                    ForumTagEdit {
                        id: Some(tag.id.clone()),
                        name: tag.name.clone(),
                        moderated: tag.moderated,
                        emoji_id,
                        emoji_name,
                        shown: tag.emoji.as_ref().map(discord::shown_emoji),
                    }
                })
                .collect();
        }
        let _ = room;
        Vec::new()
    }

    /// The last message read in a forum, by room id, as a snowflake.
    fn forum_read(&self, room: &str) -> u64 {
        #[cfg(feature = "discord")]
        if let Some((server, Some(channel), _)) = self.discord_place(room)
            && let Some(channel) = server.channel(channel)
        {
            return channel.marks.last_read;
        }
        let _ = room;
        0
    }
}

/// When a post was made, as a snowflake: its room id's.
fn created(thread: &ListedThread) -> u64 {
    thread
        .room
        .rsplit(':')
        .next()
        .and_then(|id| id.parse().ok())
        .unwrap_or_default()
}
