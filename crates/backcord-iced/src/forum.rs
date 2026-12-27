//! A Discord forum in place of a channel's messages: a search of its posts'
//! titles and New Post, then its posts as cards (the active ones, then
//! older ones a page at a time as the list nears its end, or what a search
//! found), a click opening one beside the forum and Shift and a click in
//! its place. New Post shows the form for one (`new_post_view`) in the
//! list's place: its title, its tags from a menu, the forum's guidelines,
//! and its first message with files, Post making it. The cards are built
//! again only when what they show changed, and go as the forum closes.

use crate::widgets::scroll_view;
use std::{
    hash::{Hash, Hasher},
    sync::Arc,
};

use backcord_core::emoji::table as emojis;
use backcord_core::{
    application::{
        Action, ForumInfo, ForumPost, ForumSeen, ForumSort, ForumTagsInput, ForumViewChange,
        MenuChoice, POST_TAGS,
    },
    chat::{CustomEmoji, ForumTag, ForumTagEdit, Permission, ShownEmoji, Topic},
    network::Network,
};
use iced::{
    Alignment, Element, Length, Padding, Size, Task,
    widget::{Space, button, column, container, row, stack, text},
};

use crate::{
    app::{App, Message},
    composer::Writing,
    controls::{self, Kind},
    elide::elide,
    field::Draft,
    fonts::{BOLD, SEMIBOLD},
    markdown::{Body, FIRST_PART, Look},
    media::Cover,
    pictures::Icon,
    popover::{Popover, Side, Width},
    style::{hex, rounded},
    theme::rgb,
    thread::SideComposer,
    widgets::Pic,
};

/// The new post's first message and title, and the forum's search.
pub const BODY: &str = "new-post-body";
pub const TITLE: &str = "new-post-title";
const SEARCH: &str = "forum-search";
/// The search box's height.
const SEARCH_HEIGHT: f32 = 36.0;
/// A card with tags, and without; its picture; the tags it shows.
const CARD_TAGS: f32 = 120.0;
const CARD: f32 = 96.0;
/// The gap under a card, and a heading's height under the room above it.
const CARD_GAP: f32 = 8.0;
const HEADING: f32 = 24.0;
const PICTURE: f32 = 72.0;
const SHOWN_TAGS: usize = 3;
const NEAR_END: f32 = 200.0;
/// The posts' list, which another order or filter shows from its top.
const POSTS: &str = "forum-posts";
const TAGS_MENU: f32 = 320.0;
/// The most of its tags' height that shows at once: eight and a half.
const TAGS_MOST: f32 = 306.0;
/// Sort & View's menu, and a gallery's tile and its picture.
const SORT_MENU: f32 = 240.0;
const TILE: f32 = 260.0;
const TILE_PICTURE: f32 = 140.0;
const GUIDELINES: f32 = 220.0;
/// A post's bar under the header, with its line, and the bar's buttons.
const POST_BAR: f32 = 45.0;
const POST_BUTTON: f32 = 31.0;

/// What the forum keeps while it shows: the form's first message as typed,
/// the guidelines laid out, the cards, the search.
#[derive(Default)]
pub struct Post {
    pub body: Draft,
    pub body_known: String,
    pub query: String,
    pub tags_menu: bool,
    /// Sort & View's menu is open.
    pub sort_menu: bool,
    /// Forum New First: only new posts and posts with new replies show.
    pub new_only: bool,
    pub guidelines_hidden: bool,
    guidelines: Option<(Arc<Topic>, Body)>,
    cards: Vec<Card>,
    /// How far down the posts are scrolled, as their list last reported.
    scrolled: f32,
    shown: Option<u64>,
    /// What the posts were last gathered from.
    seen: Option<Seen>,
    /// What shows in place of the cards: searching, loading or an error;
    /// and whether there are none, and of a search.
    note: Option<String>,
    empty: bool,
    searched: bool,
    /// The search failed: it can be tried again.
    failed: bool,
    /// The cards show as a gallery's tiles, and only those with the tags
    /// chosen show.
    pub(crate) gallery: bool,
    filtered: bool,
    /// The posts sort by when they were made.
    by_creation: bool,
    /// They need all of the tags chosen, rather than any.
    match_all: bool,
    /// The forum showing, by room id: another starts without its search.
    room: String,
    /// The custom emoji pictures of the forum's tags, which the header and
    /// Edit Tags show.
    tag_pictures: Vec<String>,
    /// The bar under the header of a post opened in place.
    bar: Option<PostBar>,
    /// Where the bar's React to post is, as it's pressed: the picker opens
    /// under it.
    pub(crate) react_spot: std::cell::Cell<iced::Rectangle>,
}

/// What the forum's posts, cards and words are made from: the core's posts,
/// the minute, Forum New First and its Only new, and the language.
type Seen = (
    Option<ForumSeen>,
    u64,
    bool,
    bool,
    backcord_iced_kit::i18n::Language,
);

#[cfg(test)]
thread_local! {
    /// How many times the forum's posts were gathered.
    pub static GATHERED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// A forum post's bar, as Discord's client shows it under the header: React
/// to post (for its first message, while that has loaded), Follow or
/// Following (where its menu joins or leaves it), and Copy link.
#[derive(Debug, PartialEq)]
struct PostBar {
    room: String,
    /// Whether the post's own message has loaded and takes a new reaction.
    first: bool,
    /// Whether this account follows the post, where it may follow or stop.
    following: Option<bool>,
}

/// A post as its card shows it, as Discord's client does.
struct Card {
    room: String,
    heading: Option<&'static str>,
    name: String,
    pinned: bool,
    new: bool,
    unread: bool,
    tags: Vec<(String, Option<ShownEmoji>)>,
    more_tags: usize,
    /// Who wrote its first message, in their role colour, and its text.
    person: Option<(String, Option<u32>)>,
    text: String,
    /// The custom emoji in its text.
    emoji: Vec<CustomEmoji>,
    reaction: Option<(ShownEmoji, String)>,
    replies: u64,
    time: String,
    /// Its first picture, and what hides it.
    picture: Option<(String, Option<Cover>)>,
}

#[derive(Clone, Debug)]
pub enum Event {
    Query(String),
    Search,
    Scrolled(f32, f32, f32),
    /// Show more, under posts too few to scroll.
    More,
    Open(String),
    NewPost,
    Title(String),
    TagsMenu(bool),
    ToggleTag(String),
    Guidelines,
    Attach,
    Create,
    Close,
    Leave,
    Stay,
    /// The post bar's buttons, for the post open in place.
    ReactToPost,
    Follow(bool),
    CopyLink,
    /// The header's Sort & View menu, its choices, and its tags to show
    /// only the posts with.
    SortMenu(bool),
    Sort(ForumSort),
    Gallery(bool),
    FilterTag(String),
    ClearTags,
    /// Forum New First's New only.
    NewOnly(bool),
    /// Edit Tags, with Manage Channels; a tag's emoji as typed, by its
    /// place.
    Tags(ForumTagsInput),
    TagEmoji(usize, String),
    /// The emoji picker for a tag, by its place, beside its button.
    PickTagEmoji(usize),
    /// Whether posts need all of the tags chosen, or any.
    MatchAll(bool),
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    // Other posts, or in another order: they show from the first.
    let to_top = match &event {
        Event::Sort(_)
        | Event::Gallery(_)
        | Event::NewOnly(_)
        | Event::FilterTag(_)
        | Event::ClearTags
        | Event::MatchAll(_)
        | Event::Search => true,
        Event::Query(query) => query.is_empty() && !app.forum_post.query.is_empty(),
        _ => false,
    };
    match event {
        Event::ReactToPost => {
            let Some(item) = app
                .forum_post
                .bar
                .as_ref()
                .filter(|bar| bar.first)
                .and_then(|bar| post_item(&bar.room))
            else {
                return Task::none();
            };
            // Under the button, their left edges level.
            let button = app.forum_post.react_spot.get();
            let at = iced::Point::new(button.x, button.y + button.height + 4.0);
            return crate::picker::open_picker(
                app,
                crate::picker::Target::React(item, at),
                crate::picker::Tab::Emoji,
            );
        }
        Event::Follow(follow) => {
            let Some(room) = app.forum_post.bar.as_ref().map(|bar| bar.room.clone()) else {
                return Task::none();
            };
            let choice = if follow {
                MenuChoice::JoinThread
            } else {
                MenuChoice::LeaveThread
            };
            return crate::place_menus::choose_place(app, room, choice);
        }
        Event::CopyLink => {
            let Some(room) = app.forum_post.bar.as_ref().map(|bar| bar.room.clone()) else {
                return Task::none();
            };
            return crate::place_menus::choose_place(app, room, MenuChoice::CopyLink);
        }
        Event::SortMenu(open) => app.forum_post.sort_menu = open,
        Event::NewOnly(only) => {
            app.forum_post.new_only = only;
        }
        Event::Sort(sort) => {
            app.forum_post.sort_menu = false;
            app.client
                .dispatch(Action::ForumView(ForumViewChange::Sort(sort)));
        }
        Event::Gallery(gallery) => {
            app.forum_post.sort_menu = false;
            app.client
                .dispatch(Action::ForumView(ForumViewChange::Gallery(gallery)));
        }
        Event::FilterTag(tag) => app
            .client
            .dispatch(Action::ForumView(ForumViewChange::Tag(tag))),
        Event::ClearTags => app
            .client
            .dispatch(Action::ForumView(ForumViewChange::ClearTags)),
        Event::MatchAll(all) => {
            app.forum_post.sort_menu = false;
            app.client
                .dispatch(Action::ForumView(ForumViewChange::MatchAll(all)));
        }
        Event::PickTagEmoji(at) => {
            let pressed = app.pressed.get();
            return crate::picker::open_picker(
                app,
                crate::picker::Target::ForumTag(at, pressed),
                crate::picker::Tab::Emoji,
            );
        }
        Event::Tags(input) => app.client.dispatch(Action::ForumTags(input)),
        // An emoji pasted or picked takes the tag's place; anything else
        // typed is left out, and taking a character away clears it.
        Event::TagEmoji(at, typed) => {
            let typed = typed.trim();
            let was = app
                .client
                .state()
                .forum_tags_editor()
                .and_then(|editor| editor.tags.get(at))
                .map(emoji_text)
                .unwrap_or_default();
            // Pasted beside the tag's own, it comes with it.
            let beside = typed
                .strip_prefix(was.as_str())
                .or_else(|| typed.strip_suffix(was.as_str()))
                .unwrap_or(typed)
                .trim();
            let emoji = if typed.is_empty() || emojis::get(typed).is_some() {
                typed.to_owned()
            } else if emojis::get(beside).is_some() {
                beside.to_owned()
            } else if typed.chars().count() < was.chars().count() {
                String::new()
            } else {
                return Task::none();
            };
            app.client
                .dispatch(Action::ForumTags(ForumTagsInput::Emoji(at, emoji)));
        }
        Event::Query(query) => {
            let cleared = query.is_empty() && !app.forum_post.query.is_empty();
            app.forum_post.query = query;
            if cleared {
                app.client.dispatch(Action::SearchPosts(String::new()));
            }
        }
        Event::Search => {
            let query = app.forum_post.query.trim().to_owned();
            app.client.dispatch(Action::SearchPosts(query));
        }
        Event::Scrolled(top, seen, whole) => {
            app.forum_post.scrolled = top;
            let cards = app.forum_post.cards.len();
            let more = app
                .client
                .state()
                .forum()
                .is_some_and(|forum| forum.wants_more(cards) && !forum.loading());
            // Only a page asked for changes what shows, but for the
            // pictures of the cards come near.
            if !(more && top > 0.0 && top + seen >= whole - NEAR_END) {
                return app.ask_scrolled(crate::sync::Scrolled::Forum);
            }
            app.client.dispatch(Action::MorePosts);
        }
        Event::More => {
            let cards = app.forum_post.cards.len();
            if app
                .client
                .state()
                .forum()
                .is_some_and(|forum| forum.wants_more(cards) && !forum.loading())
            {
                app.client.dispatch(Action::MorePosts);
            }
        }
        Event::Open(room) => app.client.dispatch(if app.modifiers.shift() {
            Action::Open(room)
        } else {
            Action::OpenAside(room)
        }),
        Event::NewPost => {
            app.client.dispatch(Action::NewPost);
            return Task::batch([app.sync(), iced::widget::operation::focus(TITLE)]);
        }
        Event::Title(title) => app.client.dispatch(Action::WriteNewPost {
            title: Some(title),
            body: None,
        }),
        Event::TagsMenu(open) => app.forum_post.tags_menu = open,
        Event::ToggleTag(tag) => app.client.dispatch(Action::TogglePostTag(tag)),
        Event::Guidelines => app.forum_post.guidelines_hidden = !app.forum_post.guidelines_hidden,
        Event::Attach => return crate::uploads::attach(app),
        Event::Create => app.client.dispatch(Action::CreatePost),
        Event::Close => app.client.dispatch(Action::CloseNewPost),
        Event::Leave => app.client.dispatch(Action::LeaveNewPost),
        Event::Stay => app.client.dispatch(Action::StayInNewPost),
    }
    if to_top {
        app.forum_post.scrolled = 0.0;
    }
    let synced = app.sync();
    if !to_top {
        return synced;
    }
    Task::batch([synced, posts_to_top()])
}

/// The post's first message as typed.
pub fn forum_body(app: &mut App, body: String) {
    app.client.dispatch(Action::WriteNewPost {
        title: None,
        body: Some(body.clone()),
    });
    app.forum_post.body_known = body;
}

/// Takes in the forum's posts and the form, and lets go of them as the
/// forum or the form closes.
pub fn forum_sync(app: &mut App) -> Task<Message> {
    post_bar(&app.client.app, &mut app.forum_post.bar);
    let state = app.client.state();
    match state.new_post() {
        Some(post) => {
            if post.body != app.forum_post.body_known {
                if post.body != app.forum_post.body.text() {
                    app.forum_post.body.reset(&post.body);
                }
                app.forum_post.body_known = post.body.clone();
            }
            let topic = state
                .topic
                .as_ref()
                .filter(|topic| !topic.body.trim().is_empty());
            let same = matches!(
                (topic, &app.forum_post.guidelines),
                (Some(topic), Some((shown, _))) if Arc::ptr_eq(topic, shown)
            );
            if !same {
                let link = rgb(app.theme.mention);
                app.forum_post.guidelines = topic.map(|topic| {
                    let mut body = crate::markdown::parse_among(
                        &topic.body,
                        &topic.mentions,
                        &topic.emoji,
                        link,
                        "topic",
                        |_| true,
                    );
                    crate::markdown::with_emoji(&mut body, &topic.emoji);
                    (topic.clone(), body)
                });
            }
        }
        None => {
            if !app.forum_post.body_known.is_empty() || !app.forum_post.body.is_empty() {
                app.forum_post.body.reset("");
                app.forum_post.body_known.clear();
            }
            app.forum_post.tags_menu = false;
            app.forum_post.guidelines = None;
        }
    }
    let state = app.client.state();
    let Some(forum) = state.forum() else {
        app.forum_post.seen = None;
        if app.forum_post.shown.take().is_some() {
            app.forum_post.cards = Vec::new();
            app.forum_post.query.clear();
            app.forum_post.sort_menu = false;
            // Opened again, it shows from its first post.
            app.forum_post.room.clear();
            app.forum_post.scrolled = 0.0;
        }
        return Task::none();
    };
    let room = forum.list.room.clone();
    // Another forum's posts show from the first, in the same list.
    let mut place = if app.forum_post.room == room {
        Task::none()
    } else {
        app.forum_post.room.clone_from(&room);
        app.forum_post.query.clear();
        app.forum_post.sort_menu = false;
        app.forum_post.scrolled = 0.0;
        posts_to_top()
    };
    // Forum New First: new posts and those with new replies first, or
    // alone.
    let new_first = crate::settings::call_rules_page::is_on(
        &app.layout.prefs,
        crate::settings::call_rules_page::CallRules::ForumNewFirst,
    );
    let new_only = new_first && app.forum_post.new_only;
    let now = backcord_core::clock::now_ms();
    let covered = forum.editor.is_some() || state.new_post().is_some();
    // Gathering thousands of posts, sorting them and looking through each
    // is for when something of them changed, not for each event.
    let seen = Some((
        app.client.app.forum_seen(),
        now / 60_000,
        new_first,
        new_only,
        backcord_iced_kit::i18n::language(),
    ));
    if app.forum_post.seen == seen {
        if covered || app.forum_post.note.is_some() || app.forum_post.empty {
            app.forum_post.scrolled = 0.0;
        }
        return place;
    }
    app.forum_post.seen = seen;
    #[cfg(test)]
    GATHERED.set(GATHERED.get() + 1);
    let posts = app.client.app.forum_posts().unwrap_or_default();
    let cards = posts.active.len() + posts.older.len();
    let (note, empty) = match &posts.found {
        Some(None) => (
            Some(backcord_iced_kit::i18n::tr("Searching...").to_owned()),
            false,
        ),
        Some(Some(Err(error))) => (Some(backcord_iced_kit::i18n::t(error)), false),
        Some(Some(Ok(found))) => (None, found.is_empty()),
        None if cards == 0 && forum.list.loading => (
            Some(backcord_iced_kit::i18n::tr("Loading posts...").into()),
            false,
        ),
        None if cards == 0 => (
            forum.list.error.as_ref().map(backcord_iced_kit::i18n::t),
            forum.list.error.is_none(),
        ),
        None => (None, false),
    };
    let note = match note {
        None if new_only
            && posts.found.is_none()
            && cards > 0
            && !posts.active.iter().chain(&posts.older).any(fresh) =>
        {
            Some(backcord_iced_kit::i18n::tr("No new posts or replies.").to_owned())
        }
        note => note,
    };
    app.forum_post.note = note;
    app.forum_post.empty = empty;
    app.forum_post.searched = posts.found.is_some();
    app.forum_post.failed = matches!(posts.found, Some(Some(Err(_))));
    // Something else in the list's place: the list comes back at its top.
    if app.forum_post.note.is_some() || empty || covered {
        app.forum_post.scrolled = 0.0;
    }
    app.forum_post.gallery = posts.gallery;
    app.forum_post.filtered = posts.filtered;
    app.forum_post.by_creation = posts.by_creation;
    app.forum_post.match_all = posts.match_all;
    // A card's time is when it was made while they sort by that.
    let info = ForumInfo {
        by_creation: posts.by_creation,
        ..app.client.app.forum_info(&room).unwrap_or_default()
    };
    let tag_pictures: Vec<String> = info
        .tags
        .iter()
        .filter_map(|tag| tag.emoji.as_ref()?.picture.clone())
        .chain(
            forum
                .editor
                .iter()
                .flat_map(|editor| &editor.tags)
                .filter_map(|tag| tag.shown.as_ref()?.picture.clone()),
        )
        .collect();
    if tag_pictures != app.forum_post.tag_pictures {
        app.forum_post.tag_pictures = tag_pictures;
    }
    let mut hasher = std::hash::DefaultHasher::new();
    (&posts, &room, now / 60_000, new_first, new_only).hash(&mut hasher);
    backcord_iced_kit::i18n::language().hash(&mut hasher);
    info.reaction.hash(&mut hasher);
    // How the content filters show each picture.
    let state = app.client.state();
    for post in [&posts.active, &posts.older].into_iter().flatten() {
        if let Some(Some(first)) = &post.starter {
            let shown = state.redaction("", first.sensitive);
            std::mem::discriminant(&shown).hash(&mut hasher);
        }
    }
    if let Some(Some(Ok(found))) = &posts.found {
        for post in found {
            if let Some(Some(first)) = &post.starter {
                let shown = state.redaction("", first.sensitive);
                std::mem::discriminant(&shown).hash(&mut hasher);
            }
        }
    }
    let shown = hasher.finish();
    if app.forum_post.shown == Some(shown) {
        return place;
    }
    app.forum_post.shown = Some(shown);
    let state = app.client.state();
    let card = |post| {
        let mut made = card(post, &info, now);
        // The account's content filters go for its picture too.
        if let Some((_, cover)) = &mut made.picture
            && let Some(Some(first)) = &post.starter
        {
            use backcord_core::chat::privacy::Redaction;
            *cover = match state.redaction("", first.sensitive) {
                Redaction::Show => *cover,
                Redaction::Blur => Some(Cover::Sensitive),
                Redaction::Block => Some(Cover::Blocked),
            };
        }
        made
    };
    let cards: Vec<Card> = match &posts.found {
        Some(Some(Ok(found))) => found.iter().map(card).collect(),
        _ => {
            let (active, older) = if new_first {
                fresh_first(&posts.active, &posts.older, new_only)
            } else {
                (posts.active.iter().collect(), posts.older.iter().collect())
            };
            let mut cards: Vec<Card> = active.into_iter().map(card).collect();
            let older = older
                .into_iter()
                .map(card)
                .enumerate()
                .map(|(index, mut card)| {
                    if index == 0 {
                        card.heading = Some(backcord_iced_kit::i18n::tr("OLDER POSTS"));
                    }
                    card
                });
            cards.extend(older);
            cards
        }
    };
    // Scrolled down, what's looked at stays put as posts come above it. A
    // gallery's rows depend on its width, so it stays where it's scrolled.
    let scrolled = app.forum_post.scrolled;
    if scrolled > 2.0 && !posts.gallery {
        let by = moved(&app.forum_post.cards, &cards, scrolled);
        if by.abs() > 0.5 {
            app.forum_post.scrolled = (scrolled + by).max(0.0);
            place = iced::widget::operation::scroll_by(
                POSTS,
                iced::widget::scrollable::AbsoluteOffset { x: 0.0, y: by },
            );
        }
    }
    app.forum_post.cards = cards;
    place
}

/// The height a card's heading takes over it, at `index` in the list.
fn heading_height(card: &Card, index: usize) -> f32 {
    match card.heading {
        Some(_) => heading_gap(index) + HEADING,
        None => 0.0,
    }
}

/// The room above a heading, less over the list's first.
fn heading_gap(index: usize) -> f32 {
    if index == 0 { 8.0 } else { 32.0 }
}

/// A card's height in the list, with the gap under it.
fn card_pitch(card: &Card) -> f32 {
    let tags = card.pinned || !card.tags.is_empty();
    CARD_GAP + if tags { CARD_TAGS } else { CARD }
}

/// Where each card starts in the list.
fn card_tops(cards: &[Card]) -> Vec<f32> {
    let mut next = 0.0;
    cards
        .iter()
        .enumerate()
        .map(|(index, card)| {
            let top = next + heading_height(card, index);
            next = top + card_pitch(card);
            top
        })
        .collect()
}

/// Which cards are in a view `tall`, `scrolled` down the list, or within
/// `margin` of it.
fn cards_near(
    tops: &[f32],
    cards: &[Card],
    scrolled: f32,
    tall: f32,
    margin: f32,
) -> std::ops::Range<usize> {
    let total = match (tops.last(), cards.last()) {
        (Some(top), Some(card)) => top + card_pitch(card),
        _ => 0.0,
    };
    let offset = scrolled.min((total - tall).max(0.0));
    let (from, to) = (offset - margin, offset + tall + margin);
    let first = tops.partition_point(|top| top + CARD_GAP + CARD_TAGS < from);
    let last = tops.partition_point(|top| *top <= to);
    first..last.max(first)
}

/// How far the cards at the view's top, `scrolled` down the `old` ones, went
/// in the `new`: of the first two still listed the one that went least, as a
/// reply takes a post to the list's top alone.
fn moved(old: &[Card], new: &[Card], scrolled: f32) -> f32 {
    let (before, after) = (card_tops(old), card_tops(new));
    old.iter()
        .zip(before)
        .filter(|(card, top)| top + card_pitch(card) > scrolled)
        .filter_map(|(card, top)| {
            let at = new.iter().position(|listed| listed.room == card.room)?;
            Some(after[at] - top)
        })
        .take(2)
        .min_by(|a, b| a.abs().total_cmp(&b.abs()))
        .unwrap_or(0.0)
}

/// Scrolls the posts back to the first.
fn posts_to_top() -> Task<Message> {
    iced::widget::operation::scroll_to(
        POSTS,
        iced::widget::scrollable::AbsoluteOffset {
            x: None,
            y: Some(0.0),
        },
    )
}

/// Whether a post is new, or has replies this account hasn't read.
fn fresh(post: &ForumPost) -> bool {
    post.new || post.thread.unread
}

/// Forum New First: the active posts with the new ones, and those with
/// new replies, before the rest, pinned ones still on top; only those of
/// the active and the older ones when asked.
fn fresh_first<'p>(
    active: &'p [ForumPost],
    older: &'p [ForumPost],
    only: bool,
) -> (Vec<&'p ForumPost>, Vec<&'p ForumPost>) {
    let keep = |post: &&ForumPost| !only || fresh(post);
    let mut active: Vec<&ForumPost> = active.iter().filter(keep).collect();
    active.sort_by_key(|post| (!post.thread.pinned, !fresh(post)));
    (active, older.iter().filter(keep).collect())
}

/// The message a post opens with, by the post's room: its id is the
/// thread's.
fn post_item(room: &str) -> Option<String> {
    Some(format!("d:{}", room.rsplit(':').next()?))
}

/// Keeps the bar of the open room, when it's a Discord forum's post. A room
/// without a parent, as most are, costs one look.
fn post_bar(app: &backcord_core::application::Application, bar: &mut Option<PostBar>) {
    let state = &app.state;
    let post = state.selected_room().filter(|room| {
        room.network == Network::Discord
            && !room.forum
            && room.parent.as_deref().is_some_and(|parent| {
                state
                    .rooms
                    .iter()
                    .any(|listed| listed.id == parent && listed.forum)
            })
    });
    let Some(room) = post else {
        *bar = None;
        return;
    };
    // Messages run oldest first, so the post's is the first.
    let id = room.id.rsplit(':').next();
    // Without Add Reactions there there's nothing to pick.
    let first = state.messages.first().is_some_and(|message| {
        message.item.strip_prefix("d:") == id
            && message.can_react
            && state.reactable(room) == backcord_core::chat::Reacts::Any
    });
    let following = app.thread_followed(&room.id);
    match bar {
        Some(bar) if bar.room == room.id => {
            bar.first = first;
            bar.following = following;
        }
        _ => {
            *bar = Some(PostBar {
                room: room.id.clone(),
                first,
                following,
            });
        }
    }
}

/// The bar under the header of a forum's post opened in place.
pub fn post_bar_view<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let bar = ctx.forum_post.bar.as_ref()?;
    let theme = ctx.look.theme;
    let pill = |icon: Icon, words: Option<&'static str>, gap: u32, message: Event| {
        // Copy link shows its icon alone.
        let said = words.unwrap_or(backcord_iced_kit::i18n::tr("Copy link"));
        let mut face = row![ctx.look.glyph(icon, 18, theme.text)].spacing(gap);
        if let Some(words) = words {
            face = face.push(text(words).size(14).font(SEMIBOLD).color(theme.text));
        }
        let padding = if words.is_some() { 12 } else { 7 };
        crate::widgets::press::key_button(
            said,
            theme.text,
            8.0,
            Some(Message::Forum(message.clone())),
            button(face.align_y(Alignment::Center).height(Length::Fill))
                .padding([0, padding])
                .height(POST_BUTTON)
                .style(controls::lit_style(Some(theme.raised), theme.field, 8.0))
                .on_press(Message::Forum(message)),
        )
    };
    let mut buttons = row![].spacing(4).align_y(Alignment::Center);
    if bar.first {
        buttons = buttons.push(crate::widgets::Spot::new(
            pill(
                Icon::Smile,
                Some(backcord_iced_kit::i18n::tr("React to post")),
                8,
                Event::ReactToPost,
            ),
            &ctx.forum_post.react_spot,
        ));
    }
    buttons = buttons.push(Space::new().width(Length::Fill));
    if let Some(following) = bar.following {
        buttons = buttons.push(if following {
            pill(
                Icon::Check,
                Some(backcord_iced_kit::i18n::tr("Following")),
                6,
                Event::Follow(false),
            )
        } else {
            pill(
                Icon::Plus,
                Some(backcord_iced_kit::i18n::tr("Follow")),
                6,
                Event::Follow(true),
            )
        });
    }
    buttons = buttons.push(
        iced::widget::tooltip(
            pill(Icon::Link, None, 0, Event::CopyLink),
            controls::tip(theme, backcord_iced_kit::i18n::tr("Copy link")),
            iced::widget::tooltip::Position::Bottom,
        )
        .gap(6),
    );
    let (ground, line) = (theme.chat, theme.outline_chat);
    Some(
        column![
            container(buttons)
                .padding([0, 16])
                .height(POST_BAR - 1.0)
                .width(Length::Fill)
                .align_y(Alignment::Center)
                .style(move |_| crate::style::fill(ground)),
            controls::bar(line, Length::Fill, 1),
        ]
        .into(),
    )
}

/// The pictures of the forum's cards in view and of those a window's height
/// above and below, asked for before they scroll into it, or of a gallery's
/// tiles built: first pictures, custom emoji of tags and reactions.
pub fn forum_pictures(app: &App) -> Vec<&str> {
    let mut urls: Vec<&str> = app
        .forum_post
        .tag_pictures
        .iter()
        .map(String::as_str)
        .collect();
    let post = &app.forum_post;
    let cards = if !post.gallery {
        let tall = app.window.height;
        let near = cards_near(
            &card_tops(&post.cards),
            &post.cards,
            post.scrolled,
            tall,
            tall,
        );
        &post.cards[near]
    } else if post.searched {
        &post.cards[..]
    } else {
        let forum = app.client.state().forum();
        let built = forum.map_or(0, backcord_core::application::ForumView::shown);
        &post.cards[..built.min(post.cards.len())]
    };
    for card in cards {
        urls.extend(
            card.picture
                .as_ref()
                .filter(|(_, cover)| cover.is_none())
                .map(|(url, _)| url.as_str()),
        );
        let emoji = card.tags.iter().filter_map(|(_, emoji)| emoji.as_ref());
        for emoji in emoji.chain(card.reaction.as_ref().map(|(emoji, _)| emoji)) {
            urls.extend(emoji.picture.as_deref());
        }
        urls.extend(card.emoji.iter().map(|emoji| emoji.picture.as_str()));
    }
    urls
}

/// Lets go of the guidelines, laid out in the old theme's inks.
pub fn forget_guidelines(app: &mut App) {
    app.forum_post.guidelines = None;
}

/// A post's card from what the core lists of it.
fn card(post: &ForumPost, info: &ForumInfo, now: u64) -> Card {
    let thread = &post.thread;
    let starter = post.starter.as_ref();
    let first = starter.and_then(Option::as_ref);
    let (person, words) = match starter {
        Some(Some(first)) => (Some(&first.author), first.text.as_str()),
        Some(None) => (
            None,
            backcord_iced_kit::i18n::tr("Original message was deleted"),
        ),
        None => (None, ""),
    };
    let reaction = match first.and_then(|first| first.reaction.as_ref()) {
        Some((emoji, count)) => Some((emoji.clone(), count.to_string())),
        // A post without reactions offers the forum's own.
        None if first.is_some() => info.reaction.clone().map(|emoji| (emoji, String::new())),
        None => None,
    };
    let at = if info.by_creation {
        thread.created_ms
    } else {
        thread.active_ms
    };
    Card {
        room: thread.room.clone(),
        heading: None,
        name: thread.name.clone(),
        pinned: thread.pinned,
        new: post.new,
        unread: thread.unread,
        tags: post
            .tags
            .iter()
            .take(SHOWN_TAGS)
            .map(|tag| (tag.name.clone(), tag.emoji.clone()))
            .collect(),
        more_tags: post.tags.len().saturating_sub(SHOWN_TAGS),
        person: person.map(|person| (person.name.clone(), person.color)),
        text: words.to_owned(),
        emoji: first.map(|first| first.emoji.clone()).unwrap_or_default(),
        reaction,
        replies: thread.replies,
        time: backcord_iced_kit::i18n::t(crate::header_popovers::ago(at, now)),
        picture: first.and_then(|first| {
            let cover = first.spoiler.then_some(Cover::Spoiler);
            first.picture.clone().map(|url| (url, cover))
        }),
    }
}

/// The forum, in place of the timeline and composer.
pub fn view<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let state = ctx.state;
    let forum = state.forum()?;
    if state.new_post().is_some() {
        return Some(new_post_view(ctx));
    }
    if let Some(editor) = &forum.editor {
        return Some(tags_editor_view(ctx, editor));
    }
    let theme = ctx.look.theme;
    let app = &ctx.app;
    let searchable = app.may(&forum.list.room, Permission::ReadHistory);
    let can_post = app.can_post();
    let mut top = row![].spacing(8).align_y(Alignment::Center);
    if searchable {
        // The header's search box, across the room New Post leaves.
        top = top.push(
            crate::search::search_field(
                ctx,
                SEARCH,
                backcord_iced_kit::i18n::tr("Search posts"),
                &ctx.forum_post.query,
                |query| Message::Forum(Event::Query(query)),
                Message::Forum(Event::Search),
                Message::Forum(Event::Query(String::new())),
            )
            .width(Length::Fill)
            .height(SEARCH_HEIGHT),
        );
    } else {
        top = top.push(Space::new().width(Length::Fill));
    }
    if can_post {
        top = top.push(
            controls::action(
                theme,
                backcord_iced_kit::i18n::tr("New Post"),
                Kind::Primary,
                Some(Message::Forum(Event::NewPost)),
            )
            .icon(ctx.look.icon(Icon::Thread, 18, rgb(theme.text))),
        );
    }
    let mut page = column![];
    if searchable || can_post {
        page = page.push(container(top).padding(Padding::new(16.0).bottom(8)));
    }
    page = page.push(filter_row(ctx, &forum.list.room, &forum.tags));
    // Scrolling asks for older posts; a list too short to scroll, as one of
    // the tags chosen may be, or one that failed to load, has a button for them.
    let more = (forum.wants_more(ctx.forum_post.cards.len()) && !forum.loading()).then(|| {
        container(
            controls::action(
                theme,
                backcord_iced_kit::i18n::tr("Show more"),
                Kind::Plain,
                Some(Message::Forum(Event::More)),
            )
            .small(),
        )
        .padding(8)
        .center_x(Length::Fill)
    });
    if let Some(note) = &ctx.forum_post.note {
        page = page.push(
            container(text(note).size(14).color(theme.muted).center())
                .padding(24)
                .center(Length::Fill),
        );
        if ctx.forum_post.failed {
            page = page.push(
                container(
                    controls::action(
                        theme,
                        backcord_iced_kit::i18n::tr("Try again"),
                        Kind::Plain,
                        Some(Message::Forum(Event::Search)),
                    )
                    .small(),
                )
                .padding(8)
                .center_x(Length::Fill),
            );
        }
        if let Some(more) = more {
            page = page.push(more);
        }
    } else if ctx.forum_post.empty {
        let words = if ctx.forum_post.searched {
            backcord_iced_kit::i18n::tr("No results found")
        } else if ctx.forum_post.filtered {
            backcord_iced_kit::i18n::tr("No posts match the tags chosen.")
        } else {
            backcord_iced_kit::i18n::tr("There are no posts yet.")
        };
        let mut said = column![
            ctx.look.glyph(Icon::Thread, 48, theme.faint),
            text(words).size(18).font(BOLD).color(theme.text),
        ]
        .spacing(8)
        .align_x(Alignment::Center);
        // What there is to do about it: the tags cleared, or the first post
        // made.
        if ctx.forum_post.filtered {
            said = said.push(
                controls::action(
                    theme,
                    backcord_iced_kit::i18n::tr("Clear Tags"),
                    Kind::Plain,
                    Some(Message::Forum(Event::ClearTags)),
                )
                .small(),
            );
        } else if can_post && !ctx.forum_post.searched {
            said = said.push(
                text(backcord_iced_kit::i18n::tr(
                    "Be the first to start one with New Post.",
                ))
                .size(14)
                .color(theme.muted),
            );
        }
        page = page.push(container(said).padding(32).center(Length::Fill));
        if let Some(more) = more {
            page = page.push(more);
        }
    } else {
        let mut list = column![];
        // A gallery's tiles fill rows as wide as the forum, a heading
        // starting a row of its own.
        let mut tiles = row![].spacing(8);
        let mut any_tiles = false;
        // As many tiles as asked for their first messages, and more as the
        // list nears its end; a search's all at once.
        let most = match (ctx.forum_post.gallery, ctx.forum_post.searched) {
            (false, _) => 0,
            (true, true) => usize::MAX,
            (true, false) => forum.shown(),
        };
        for (index, card) in ctx.forum_post.cards.iter().enumerate().take(most) {
            if let Some(heading) = card.heading {
                if any_tiles {
                    let shown = std::mem::replace(&mut tiles, row![].spacing(8));
                    list = list.push(
                        container(shown.wrap().vertical_spacing(8))
                            .padding(Padding::ZERO.left(16).right(16)),
                    );
                }
                let above = heading_gap(index);
                list = list.push(
                    container(elide(heading).size(12).font(BOLD).color(theme.muted))
                        .padding(Padding::ZERO.top(above).left(16).right(16))
                        .height(above + HEADING)
                        .align_y(Alignment::End),
                );
            }
            tiles = tiles.push(post_tile(ctx, card));
            any_tiles = true;
        }
        if any_tiles {
            list = list.push(
                container(tiles.wrap().vertical_spacing(8))
                    .padding(Padding::ZERO.left(16).right(16)),
            );
        }
        if !ctx.forum_post.gallery {
            list = list.push(card_rows(ctx));
        }
        if forum.loading() {
            list = list.push(
                container(
                    text(backcord_iced_kit::i18n::tr("Loading..."))
                        .size(14)
                        .color(theme.muted),
                )
                .padding(8)
                .center_x(Length::Fill),
            );
        }
        if let Some(more) = more {
            list = list.push(more);
        }
        page = page.push(
            scroll_view(list)
                .id(iced::widget::Id::new(POSTS))
                .on_scroll(|viewport| {
                    Message::Forum(Event::Scrolled(
                        viewport.absolute_offset().y,
                        viewport.bounds().height,
                        viewport.content_bounds().height,
                    ))
                })
                .height(Length::Fill),
        );
    }
    Some(page.width(Length::Fill).height(Length::Fill).into())
}

/// The posts' cards and their headings, only those near the view built: a
/// forum has thousands.
fn card_rows<'a>(ctx: crate::ctx::Ctx<'a>) -> crate::widgets::Rows<'a, Message> {
    let theme = ctx.look.theme;
    let cards = &ctx.forum_post.cards;
    let tops = card_tops(cards);
    let total = match (tops.last(), cards.last()) {
        (Some(top), Some(card)) => top + card_pitch(card),
        _ => 0.0,
    };
    // The view is no taller than the window.
    let tall = ctx.look.window.height;
    let near = cards_near(&tops, cards, ctx.forum_post.scrolled, tall, NEAR_END);
    let mut rows = crate::widgets::Rows::new(total);
    for index in near {
        let (card, top) = (&cards[index], tops[index]);
        if let Some(heading) = card.heading {
            rows.push(
                u64::MAX - index as u64,
                top - HEADING,
                HEADING,
                container(elide(heading).size(12).font(BOLD).color(theme.muted))
                    .padding(Padding::ZERO.left(16).right(16))
                    .align_y(Alignment::End),
            );
        }
        // By its post: a card keeps its state as others come over it.
        let mut hasher = std::hash::DefaultHasher::new();
        card.room.hash(&mut hasher);
        rows.push(hasher.finish(), top, card_pitch(card), post_card(ctx, card));
    }
    rows
}

/// Under the search, as Discord's forum header has it: Sort & View, which
/// sorts the posts and lays them out, then the forum's tags, a click
/// showing only the posts with those chosen, Clear, and Edit Tags for
/// those who may change them.
fn filter_row<'a>(
    ctx: crate::ctx::Ctx<'a>,
    room: &str,
    chosen: &'a [String],
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let app = &ctx.app;
    let info = app.forum_info(room).unwrap_or_default();
    let open = ctx.forum_post.sort_menu;
    let sort = controls::action(
        theme,
        backcord_iced_kit::i18n::tr("Sort & View"),
        Kind::Plain,
        Some(Message::Forum(Event::SortMenu(!open))),
    )
    .icon(ctx.look.icon(Icon::ArrowsUpDown, 16, rgb(theme.text)))
    .small();
    let menu = open.then(|| sort_menu(ctx, ctx.forum_post.gallery, !info.tags.is_empty()));
    let mut line = row![
        Popover::new(sort, menu, Side::Below)
            .width(Width::Own(SORT_MENU))
            .gap(4.0)
            .outside(Message::Forum(Event::SortMenu(false)))
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    for tag in info.tags {
        let lit = chosen.contains(&tag.id);
        let mut chip = row![].spacing(4).align_y(Alignment::Center);
        if let Some(emoji) = &tag.emoji {
            chip = chip.push(post_emoji(ctx, emoji, 14));
        }
        let ink = if lit { theme.accent_ink() } else { theme.text };
        let words = tag.name.clone();
        chip = chip.push(text(tag.name).size(14).font(SEMIBOLD).color(ink));
        let rest = if lit { theme.accent } else { theme.raised };
        line = line.push(
            crate::widgets::press::press(
                words,
                crate::widgets::press::Role::Switch(lit),
                theme.text,
                Some(Message::Forum(Event::FilterTag(tag.id.clone()))),
            )
            .round(14.0, -1.0)
            .wrap(
                button(
                    container(chip)
                        .padding([0, 10])
                        .height(28)
                        .align_y(Alignment::Center),
                )
                .padding(0)
                .on_press(Message::Forum(Event::FilterTag(tag.id)))
                .style(controls::lit_style(Some(rest), theme.active, 14.0)),
            ),
        );
    }
    // Forum New First: New only, lit while on.
    if crate::settings::call_rules_page::is_on(
        &ctx.layout.prefs,
        crate::settings::call_rules_page::CallRules::ForumNewFirst,
    ) {
        let lit = ctx.forum_post.new_only;
        let ink = if lit { theme.accent_ink() } else { theme.text };
        let rest = if lit { theme.accent } else { theme.raised };
        line = line.push(
            crate::widgets::press::press(
                backcord_iced_kit::i18n::tr("New only"),
                crate::widgets::press::Role::Switch(lit),
                theme.text,
                Some(Message::Forum(Event::NewOnly(!lit))),
            )
            .round(14.0, -1.0)
            .wrap(
                button(
                    container(
                        text(backcord_iced_kit::i18n::tr("New only"))
                            .size(14)
                            .font(SEMIBOLD)
                            .color(ink),
                    )
                    .padding([0, 10])
                    .height(28)
                    .align_y(Alignment::Center),
                )
                .padding(0)
                .on_press(Message::Forum(Event::NewOnly(!lit)))
                .style(controls::lit_style(Some(rest), theme.active, 14.0)),
            ),
        );
    }
    if !chosen.is_empty() {
        line = line.push(
            controls::action(
                theme,
                backcord_iced_kit::i18n::tr("Clear"),
                Kind::Ghost,
                Some(Message::Forum(Event::ClearTags)),
            )
            .small(),
        );
    }
    if app.may_edit_forum_tags(room) {
        line = line.push(
            controls::action(
                theme,
                backcord_iced_kit::i18n::tr("Edit Tags"),
                Kind::Ghost,
                Some(Message::Forum(Event::Tags(ForumTagsInput::Open))),
            )
            .icon(ctx.look.icon(Icon::Pencil, 14, rgb(theme.text)))
            .small(),
        );
    }
    container(line.wrap().vertical_spacing(6))
        .padding(Padding::ZERO.left(16).right(16).bottom(8))
        .into()
}

/// Sort & View's menu: Sort by Recent Activity or Creation Date, and View
/// as a List or a Gallery, and where the forum has tags, whether posts show
/// with any of those chosen or need all, the ones that apply checked.
fn sort_menu<'a>(ctx: crate::ctx::Ctx<'a>, gallery: bool, tags: bool) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let by_creation = ctx.forum_post.by_creation;
    let heading = |words: &'static str| {
        container(text(words).size(12).font(BOLD).color(theme.muted))
            .padding(Padding::ZERO.left(8))
            .height(28)
            .align_y(Alignment::Center)
    };
    let choice = |words: &'static str, ticked: bool, message: Event| {
        let mut line = row![container(text(words).size(14).color(theme.text)).width(Length::Fill)]
            .align_y(Alignment::Center);
        if ticked {
            line = line.push(ctx.look.glyph(Icon::Check, 16, theme.accent));
        }
        crate::widgets::press::press(
            words,
            crate::widgets::press::Role::Option { chosen: ticked },
            theme.text,
            Some(Message::Forum(message.clone())),
        )
        .round(4.0, -1.0)
        .wrap(
            button(
                container(line)
                    .padding([0, 8])
                    .height(36)
                    .align_y(Alignment::Center),
            )
            .padding(0)
            .width(Length::Fill)
            .on_press(Message::Forum(message))
            .style(controls::lit_style(None, theme.hover, 4.0)),
        )
    };
    let mut list = column![
        heading(backcord_iced_kit::i18n::tr("Sort by")),
        choice(
            backcord_iced_kit::i18n::tr("Recent Activity"),
            !by_creation,
            Event::Sort(ForumSort::Activity)
        ),
        choice(
            backcord_iced_kit::i18n::tr("Creation Date"),
            by_creation,
            Event::Sort(ForumSort::Creation)
        ),
        heading(backcord_iced_kit::i18n::tr("View as")),
        choice(
            backcord_iced_kit::i18n::tr("List"),
            !gallery,
            Event::Gallery(false)
        ),
        choice(
            backcord_iced_kit::i18n::tr("Gallery"),
            gallery,
            Event::Gallery(true)
        ),
    ];
    if tags {
        let all = ctx.forum_post.match_all;
        list = list
            .push(heading(backcord_iced_kit::i18n::tr("Tag matching")))
            .push(choice(
                backcord_iced_kit::i18n::tr("Any chosen tag"),
                !all,
                Event::MatchAll(false),
            ))
            .push(choice(
                backcord_iced_kit::i18n::tr("All chosen tags"),
                all,
                Event::MatchAll(true),
            ));
    }
    container(list.padding(6))
        .style(controls::menu_panel(theme))
        .into()
}

/// A post as a gallery's tile, as Discord's grid layout shows it: its
/// first picture across the top, then its tags, title and replies.
fn post_tile<'a>(ctx: crate::ctx::Ctx<'a>, card: &'a Card) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let ground = theme.raised;
    let handle = card
        .picture
        .as_ref()
        .filter(|(_, cover)| cover.is_none())
        .and_then(|(url, _)| ctx.picture(url, TILE as u32, TILE_PICTURE as u32, true));
    let picture: Element<'a, Message> = match handle {
        Some(handle) => Pic::new(handle, Size::new(TILE, TILE_PICTURE))
            .radius(8.0)
            .into(),
        None => {
            let mark: Element<'a, Message> = match &card.picture {
                Some((_, Some(cover))) => text(cover.word())
                    .size(10)
                    .font(BOLD)
                    .color(theme.muted)
                    .into(),
                _ => ctx.look.glyph(Icon::Thread, 32, theme.faint).into(),
            };
            container(mark)
                .center_x(TILE)
                .center_y(TILE_PICTURE)
                .style(move |_| rounded(ground, 8))
                .into()
        }
    };
    let mut words = column![].spacing(6).padding(Padding::new(10.0).top(8));
    if card.pinned || !card.tags.is_empty() {
        let mut tags = row![].spacing(6).align_y(Alignment::Center).height(20);
        if card.pinned {
            tags = tags.push(ctx.look.glyph(Icon::Pin, 14, theme.muted));
        }
        for (name, emoji) in card.tags.iter().take(2) {
            tags = tags.push(tag_pill(ctx, name, emoji.as_ref()));
        }
        words = words.push(container(tags).clip(true));
    }
    let ink = if card.unread || card.new {
        theme.text
    } else {
        theme.secondary
    };
    words = words.push(elide(card.name.as_str()).size(16).font(BOLD).color(ink));
    words = words.push(
        row![
            ctx.look.glyph(Icon::MessageCircle, 14, theme.muted),
            text(card.replies.to_string())
                .size(14)
                .font(SEMIBOLD)
                .color(theme.muted),
            text("•").size(14).color(theme.faint),
            elide(card.time.as_str()).size(14).color(theme.muted),
        ]
        .spacing(6)
        .height(18)
        .align_y(Alignment::Center),
    );
    let (rest, lit, edge, edge_lit) = (theme.hover, theme.raised, theme.line, theme.active);
    crate::widgets::press::key_button(
        card.name.as_str(),
        theme.text,
        8.0,
        Some(Message::Forum(Event::Open(card.room.clone()))),
        button(column![picture, words].width(TILE))
            .padding(0)
            .width(TILE)
            .on_press(Message::Forum(Event::Open(card.room.clone())))
            .style(crate::controls::outlined_lit_style(
                rest, lit, edge, edge_lit, 8.0,
            )),
    )
}

/// Edit Tags, in place of the posts: each tag's emoji, name and whether
/// only moderators give it, with Delete; Add Tag, and Save, which sends
/// them whole.
fn tags_editor_view<'a>(
    ctx: crate::ctx::Ctx<'a>,
    editor: &'a backcord_core::application::ForumTagsEditor,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let head = crate::thread::panel_head(
        ctx,
        row![
            ctx.look.glyph(Icon::Pencil, 18, theme.muted),
            container(
                text(backcord_iced_kit::i18n::tr("Edit Tags"))
                    .size(16)
                    .font(BOLD)
                    .color(theme.text)
            )
            .width(Length::Fill),
            ctx.look
                .icon_button(
                    Icon::X,
                    backcord_iced_kit::i18n::tr("Close"),
                    Message::Forum(Event::Tags(ForumTagsInput::Close))
                )
                .below(),
        ],
    );
    column![
        head,
        scroll_view(container(tags_fields(ctx, editor)).padding(16)).height(Length::Fill),
    ]
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

/// Edit Tags' own fields, in the forum's place or in its settings: each
/// tag's row, Add Tag, why the last save failed, and Save.
pub(crate) fn tags_fields<'a>(
    ctx: crate::ctx::Ctx<'a>,
    editor: &'a backcord_core::application::ForumTagsEditor,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let saving = editor.saving;
    let tags_input = |input: ForumTagsInput| Message::Forum(Event::Tags(input));
    let mut fields = column![
        text(backcord_iced_kit::i18n::tr(
            "Tags help people find posts. Moderated tags can only be given by members with Manage Threads."
        ))
        .size(14)
        .color(theme.secondary)
    ]
    .spacing(12);
    for (at, tag) in editor.tags.iter().enumerate() {
        fields = fields.push(tag_row(ctx, at, tag, saving));
    }
    let more = editor.tags.len() < backcord_core::application::FORUM_TAGS;
    fields = fields.push(
        controls::action(
            theme,
            backcord_iced_kit::i18n::tr("Add Tag"),
            Kind::Ghost,
            (!saving && more).then(|| tags_input(ForumTagsInput::Add)),
        )
        .icon(ctx.look.icon(Icon::CirclePlus, 16, rgb(theme.text)))
        .small(),
    );
    if let Some(error) = &editor.error {
        fields = fields.push(crate::form::error(theme, backcord_iced_kit::i18n::t(error)));
    }
    let label = if saving {
        backcord_iced_kit::i18n::tr("Saving...")
    } else {
        backcord_iced_kit::i18n::tr("Save")
    };
    fields = fields.push(
        container(controls::action(
            theme,
            label,
            Kind::Primary,
            (!saving).then(|| tags_input(ForumTagsInput::Save)),
        ))
        .align_right(Length::Fill),
    );
    fields.into()
}

/// A tag's emoji as Edit Tags writes it: a Unicode one itself, a custom
/// one by its name between colons, which it keeps until replaced.
fn emoji_text(tag: &ForumTagEdit) -> String {
    match (&tag.emoji_id, &tag.emoji_name) {
        (Some(_), Some(name)) if !name.is_empty() => format!(":{name}:"),
        (None, Some(name)) => name.clone(),
        _ => String::new(),
    }
}

/// A tag in Edit Tags: its emoji as a picture and as text, its name, the
/// moderated box and Delete.
fn tag_row<'a>(
    ctx: crate::ctx::Ctx<'a>,
    at: usize,
    tag: &'a ForumTagEdit,
    saving: bool,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let face: Element<'a, Message> = match &tag.shown {
        Some(emoji) => post_emoji(ctx, emoji, 20),
        None => ctx.look.glyph(Icon::SmilePlus, 20, theme.muted).into(),
    };
    // Its emoji opens the picker, custom ones and all.
    let face = crate::widgets::press::key_button(
        backcord_iced_kit::i18n::tr("Add an emoji"),
        theme.text,
        4.0,
        (!saving).then_some(Message::Forum(Event::PickTagEmoji(at))),
        button(face)
            .padding(4)
            .on_press_maybe((!saving).then_some(Message::Forum(Event::PickTagEmoji(at))))
            .style(controls::lit_style(None, theme.hover, 4.0)),
    );
    let mut emoji = controls::field(
        theme,
        iced::widget::Id::from(format!("forum-tag-emoji-{at}")),
        backcord_iced_kit::i18n::tr("Emoji"),
        &emoji_text(tag),
        false,
        !saving,
    )
    .width(90);
    let mut name = controls::field(
        theme,
        iced::widget::Id::from(format!("forum-tag-name-{at}")),
        backcord_iced_kit::i18n::tr("Tag name"),
        &tag.name,
        false,
        !saving,
    )
    .width(Length::Fill);
    if !saving {
        emoji = emoji.on_input(move |text| Message::Forum(Event::TagEmoji(at, text)));
        name =
            name.on_input(move |text| Message::Forum(Event::Tags(ForumTagsInput::Name(at, text))));
    }
    let moderated = crate::widgets::press::press(
        backcord_iced_kit::i18n::tr("Moderated"),
        crate::widgets::press::Role::Switch(tag.moderated),
        theme.text,
        (!saving)
            .then(|| Message::Forum(Event::Tags(ForumTagsInput::Moderated(at, !tag.moderated)))),
    )
    .round(4.0, -1.0)
    .wrap(
        button(
            row![
                ctx.look.checkbox(tag.moderated, false),
                text(backcord_iced_kit::i18n::tr("Moderated"))
                    .size(14)
                    .color(theme.secondary),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding([4, 6])
        .on_press_maybe(
            (!saving).then(|| {
                Message::Forum(Event::Tags(ForumTagsInput::Moderated(at, !tag.moderated)))
            }),
        )
        .style(controls::lit_style(None, theme.hover, 4.0)),
    );
    let delete = ctx
        .look
        .icon_button(
            Icon::Trash,
            backcord_iced_kit::i18n::tr("Delete Tag"),
            Message::Forum(Event::Tags(ForumTagsInput::Remove(at))),
        )
        .below();
    row![face, emoji, name, moderated, delete]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
}

/// A tag's or reaction's emoji: Twemoji's, or a custom one's picture,
/// playing when it moves.
pub(crate) fn post_emoji<'a>(
    ctx: crate::ctx::Ctx<'a>,
    emoji: &ShownEmoji,
    size: u32,
) -> Element<'a, Message> {
    let playing = emoji
        .picture
        .as_deref()
        .and_then(|url| ctx.playing_emoji(url, size, &ctx.pictures.players));
    if let Some(playing) = playing {
        return playing.into();
    }
    let handle = match &emoji.picture {
        Some(url) => ctx.sharp_picture(url, size, false),
        None => emojis::get(&emoji.text).and_then(|found| ctx.emoji_picture(found.as_str(), size)),
    };
    match handle {
        Some(handle) => Pic::square(handle, size as f32).into(),
        None => Space::new().width(size as f32).height(size as f32).into(),
    }
}

/// A tag on a card, as a pill.
fn tag_pill<'a>(
    ctx: crate::ctx::Ctx<'a>,
    name: &'a str,
    emoji: Option<&ShownEmoji>,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let mut pill = row![].spacing(4).align_y(Alignment::Center);
    if let Some(emoji) = emoji {
        pill = pill.push(post_emoji(ctx, emoji, 12));
    }
    pill = pill.push(
        container(elide(name).size(12).font(SEMIBOLD).color(theme.secondary)).width(Length::Shrink),
    );
    let ground = theme.raised;
    container(pill)
        .padding([0, 8])
        .height(20)
        .align_y(Alignment::Center)
        .style(move |_| rounded(ground, 10))
        .into()
}

/// A post's card.
fn post_card<'a>(ctx: crate::ctx::Ctx<'a>, card: &'a Card) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let has_tags = card.pinned || !card.tags.is_empty();
    let mut words = column![].spacing(6).width(Length::Fill);
    if has_tags {
        let mut tags = row![].spacing(6).align_y(Alignment::Center).height(20);
        if card.pinned {
            tags = tags.push(ctx.look.glyph(Icon::Pin, 14, theme.muted));
        }
        for (name, emoji) in &card.tags {
            tags = tags.push(tag_pill(ctx, name, emoji.as_ref()));
        }
        if card.more_tags > 0 {
            tags = tags.push(
                text(format!("+{}", card.more_tags))
                    .size(12)
                    .font(SEMIBOLD)
                    .color(theme.muted),
            );
        }
        words = words.push(tags);
    }
    let ink = if card.unread || card.new {
        theme.text
    } else {
        theme.secondary
    };
    let mut title = row![elide(card.name.as_str()).size(16).font(BOLD).color(ink)]
        .spacing(8)
        .align_y(Alignment::Center);
    if card.new {
        let accent = theme.accent;
        title = title.push(
            container(
                text(backcord_iced_kit::i18n::tr("NEW"))
                    .size(10)
                    .font(BOLD)
                    .color(theme.accent_ink()),
            )
            .padding([0, 5])
            .height(16)
            .align_y(Alignment::Center)
            .style(move |_| rounded(accent, 8)),
        );
    }
    words = words.push(container(title).width(Length::Fill));
    let mut said = row![].height(18).align_y(Alignment::Center);
    if let Some((person, color)) = &card.person {
        said = said.push(
            elide(person.as_str())
                .size(14)
                .font(SEMIBOLD)
                .color(color.map_or(theme.secondary, hex))
                .shrink(),
        );
    }
    let lead = if card.person.is_some() && !card.text.is_empty() {
        ": "
    } else {
        ""
    };
    said = said.push(ctx.inline_emoji_line(
        &[lead],
        &card.text,
        &card.emoji,
        Look {
            size: 14.0,
            line_height: 18.0,
            ink: theme.muted,
        },
        18,
        true,
    ));
    words = words.push(said);
    let mut foot = row![].spacing(8).height(22).align_y(Alignment::Center);
    if let Some((emoji, count)) = &card.reaction {
        let mut chip = row![post_emoji(ctx, emoji, 14)]
            .spacing(4)
            .align_y(Alignment::Center);
        if !count.is_empty() {
            chip = chip.push(
                text(count.as_str())
                    .size(14)
                    .font(SEMIBOLD)
                    .color(theme.secondary),
            );
        }
        let (ground, edge) = (theme.raised, theme.line);
        foot = foot.push(
            container(chip)
                .padding([0, 6])
                .height(22)
                .align_y(Alignment::Center)
                .style(move |_| crate::style::outlined(ground, edge, 6.0)),
        );
    }
    foot = foot
        .push(ctx.look.glyph(Icon::MessageCircle, 14, theme.muted))
        .push(
            text(card.replies.to_string())
                .size(14)
                .font(SEMIBOLD)
                .color(theme.muted),
        )
        .push(text("•").size(14).color(theme.faint))
        .push(text(card.time.as_str()).size(14).color(theme.muted));
    words = words.push(foot);
    let mut content = row![words].spacing(16).align_y(Alignment::Center);
    if let Some((url, cover)) = &card.picture {
        let ground = theme.raised;
        let handle = cover
            .is_none()
            .then(|| ctx.sharp_picture(url, PICTURE as u32, true))
            .flatten();
        let picture: Element<'a, Message> = match handle {
            Some(handle) => Pic::new(handle, Size::new(PICTURE, PICTURE))
                .radius(8.0)
                .into(),
            None => {
                let words: Element<'a, Message> = if let Some(cover) = cover {
                    text(cover.word())
                        .size(10)
                        .font(BOLD)
                        .color(theme.muted)
                        .into()
                } else {
                    Space::new().into()
                };
                container(words)
                    .center(PICTURE)
                    .style(move |_| rounded(ground, 8))
                    .into()
            }
        };
        content = content.push(picture);
    }
    let (rest, lit, edge, edge_lit) = (theme.hover, theme.raised, theme.line, theme.active);
    let face = crate::widgets::press::key_button(
        card.name.as_str(),
        theme.text,
        8.0,
        Some(Message::Forum(Event::Open(card.room.clone()))),
        button(
            container(content)
                .padding(Padding::new(12.0).left(16))
                .height(if has_tags { CARD_TAGS } else { CARD })
                .align_y(Alignment::Center),
        )
        .padding(0)
        .width(Length::Fill)
        .on_press(Message::Forum(Event::Open(card.room.clone())))
        .style(crate::controls::outlined_lit_style(
            rest, lit, edge, edge_lit, 8.0,
        )),
    );
    container(face)
        .padding(Padding::ZERO.left(16).right(16).bottom(CARD_GAP))
        .into()
}

/// The form for a post.
fn new_post_view<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let app = &ctx.app;
    let state = ctx.state;
    let Some(post) = state.new_post() else {
        return Space::new().into();
    };
    let posting = post.posting;
    let head = crate::thread::panel_head(
        ctx,
        row![
            ctx.look.glyph(Icon::Thread, 18, theme.muted),
            container(
                text(backcord_iced_kit::i18n::tr("New Post"))
                    .size(16)
                    .font(BOLD)
                    .color(theme.text)
            )
            .width(Length::Fill),
            ctx.look
                .icon_button(
                    Icon::X,
                    backcord_iced_kit::i18n::tr("Close"),
                    Message::Forum(Event::Close)
                )
                .below(),
        ],
    );
    let heading = |words: &'static str| text(words).size(12).font(BOLD).color(theme.muted);
    let title = controls::field(
        theme,
        TITLE,
        backcord_iced_kit::i18n::tr("Title"),
        &post.title,
        false,
        !posting,
    );
    let title = if posting {
        title
    } else {
        title
            .on_input(|title| Message::Forum(Event::Title(title)))
            .on_submit(Message::Focus(BODY))
    };
    let mut fields =
        column![column![heading(backcord_iced_kit::i18n::tr("POST TITLE")), title].spacing(8)]
            .spacing(16)
            .padding(16);
    let info = app.forum_info(&post.room).unwrap_or_default();
    let choices = app.post_tags(&post.room);
    if !choices.is_empty() {
        let more = post.tags.len() < POST_TAGS;
        let mut chips = row![].spacing(6).align_y(Alignment::Center);
        for id in &post.tags {
            if let Some(tag) = choices.iter().find(|tag| &tag.id == id) {
                chips = chips.push(chosen_tag(ctx, tag, posting));
            }
        }
        let add = controls::action(
            theme,
            backcord_iced_kit::i18n::tr("Add tags"),
            Kind::Ghost,
            (!posting && more).then_some(Message::Forum(Event::TagsMenu(true))),
        )
        .icon(ctx.look.icon(Icon::CirclePlus, 16, rgb(theme.text)))
        .small();
        let menu = ctx
            .forum_post
            .tags_menu
            .then(|| tags_menu(ctx, &choices, &post.tags, more));
        chips = chips.push(
            Popover::new(add, menu, Side::Below)
                .width(Width::Own(TAGS_MENU))
                .gap(4.0)
                .outside(Message::Forum(Event::TagsMenu(false))),
        );
        let label = if info.require_tag {
            backcord_iced_kit::i18n::tr("TAGS (REQUIRED)")
        } else {
            backcord_iced_kit::i18n::tr("TAGS")
        };
        // Five tags' chips go on to another line in a narrow window.
        fields = fields.push(column![heading(label), chips.wrap().vertical_spacing(6)].spacing(8));
    }
    if let Some((_, guidelines)) = &ctx.forum_post.guidelines {
        fields = fields.push(guidelines_view(ctx, guidelines));
    }
    let mut composer = SideComposer::new(
        Writing::NewPost,
        backcord_iced_kit::i18n::tr("Enter a message...").into(),
    )
    .enabled(!posting)
    .attach((state.can_attach() && !posting).then_some(Message::Forum(Event::Attach)));
    if let Some(tray) = crate::uploads::tray(ctx) {
        composer = composer.tray(tray);
    }
    fields = fields.push(composer.view(ctx));
    if let Some(error) = &post.error {
        fields = fields.push(crate::form::error(theme, backcord_iced_kit::i18n::t(error)));
    }
    let label = if posting {
        backcord_iced_kit::i18n::tr("Posting...")
    } else {
        backcord_iced_kit::i18n::tr("Post")
    };
    fields = fields.push(
        container(controls::action(
            theme,
            label,
            Kind::Primary,
            (!posting).then_some(Message::Forum(Event::Create)),
        ))
        .align_right(Length::Fill),
    );
    let form: Element<'a, Message> = column![head, scroll_view(fields).height(Length::Fill),]
        .width(Length::Fill)
        .height(Length::Fill)
        .into();
    if post.leaving {
        stack![
            form,
            crate::thread::leave_question(
                ctx,
                Message::Forum(Event::Stay),
                Message::Forum(Event::Leave)
            )
        ]
        .into()
    } else {
        form
    }
}

/// The forum's post guidelines, folding away.
fn guidelines_view<'a>(ctx: crate::ctx::Ctx<'a>, guidelines: &'a Body) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let shown = !ctx.forum_post.guidelines_hidden;
    let (icon, label) = if shown {
        (
            Icon::ChevronDown,
            backcord_iced_kit::i18n::tr("Hide post guidelines"),
        )
    } else {
        (
            Icon::ChevronRight,
            backcord_iced_kit::i18n::tr("Show post guidelines"),
        )
    };
    let mut guide = column![
        row![
            container(
                text(backcord_iced_kit::i18n::tr("Post Guidelines"))
                    .size(14)
                    .font(BOLD)
                    .color(theme.text)
            )
            .width(Length::Fill),
            ctx.look
                .icon_button(icon, label, Message::Forum(Event::Guidelines))
                .size(24.0, 16)
                .below(),
        ]
        .align_y(Alignment::Center)
    ]
    .spacing(8);
    if shown {
        let body = ctx.body_view(
            guidelines,
            usize::MAX,
            FIRST_PART,
            Look {
                size: 14.0,
                line_height: 20.0,
                ink: theme.secondary,
            },
        );
        guide = guide.push(
            container(scroll_view(
                container(body).padding(Padding::ZERO.right(12)),
            ))
            .max_height(GUIDELINES),
        );
    }
    let (ground, edge) = (theme.sidebar, theme.line);
    container(guide)
        .padding(12)
        .width(Length::Fill)
        .style(move |_| crate::style::outlined(ground, edge, 8.0))
        .into()
}

/// A tag chosen for the post: a click takes it away.
fn chosen_tag<'a>(ctx: crate::ctx::Ctx<'a>, tag: &ForumTag, posting: bool) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let mut chip = row![].spacing(4).align_y(Alignment::Center);
    if let Some(emoji) = &tag.emoji {
        chip = chip.push(post_emoji(ctx, emoji, 14));
    }
    chip = chip
        .push(
            text(tag.name.clone())
                .size(14)
                .font(SEMIBOLD)
                .color(theme.text),
        )
        .push(ctx.look.glyph(Icon::X, 14, theme.muted));
    crate::widgets::press::key_button(
        format!("{} {}", backcord_iced_kit::i18n::tr("Remove"), tag.name),
        theme.text,
        14.0,
        (!posting).then(|| Message::Forum(Event::ToggleTag(tag.id.clone()))),
        button(
            container(chip)
                .padding(Padding::ZERO.left(10).right(6))
                .height(28)
                .align_y(Alignment::Center),
        )
        .padding(0)
        .on_press_maybe((!posting).then(|| Message::Forum(Event::ToggleTag(tag.id.clone()))))
        .style(controls::lit_style(Some(theme.raised), theme.active, 14.0)),
    )
}

/// The menu of the forum's tags, each with its box.
fn tags_menu<'a>(
    ctx: crate::ctx::Ctx<'a>,
    choices: &[ForumTag],
    chosen: &[String],
    more: bool,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let head = container(
        text(backcord_iced_kit::i18n::tr("Select up to 5 tags"))
            .size(12)
            .font(BOLD)
            .color(theme.muted),
    )
    .padding(Padding::ZERO.left(8))
    .height(28)
    .align_y(Alignment::Center);
    let mut list = column![];
    for tag in choices {
        let ticked = chosen.contains(&tag.id);
        let enabled = ticked || more;
        let mut line = row![].spacing(8).align_y(Alignment::Center);
        if let Some(emoji) = &tag.emoji {
            line = line.push(post_emoji(ctx, emoji, 16));
        }
        let ink = if enabled { theme.text } else { theme.faint };
        line = line
            .push(container(text(tag.name.clone()).size(14).color(ink)).width(Length::Fill))
            .push(ctx.look.checkbox(ticked, false));
        list = list.push(
            crate::widgets::press::press(
                tag.name.as_str(),
                crate::widgets::press::Role::Switch(ticked),
                theme.text,
                enabled.then(|| Message::Forum(Event::ToggleTag(tag.id.clone()))),
            )
            .round(4.0, -1.0)
            .wrap(
                button(
                    container(line)
                        .padding([0, 8])
                        .height(36)
                        .align_y(Alignment::Center),
                )
                .padding(0)
                .width(Length::Fill)
                .on_press_maybe(enabled.then(|| Message::Forum(Event::ToggleTag(tag.id.clone()))))
                .style(controls::lit_style(None, theme.hover, 4.0)),
            ),
        );
    }
    // A forum has up to 20 tags: past a few they scroll, within the window.
    let list = container(scroll_view(list)).max_height(TAGS_MOST);
    container(column![head, list].padding(6))
        .style(controls::menu_panel(theme))
        .into()
}

#[cfg(test)]
mod tests {
    use backcord_core::chat::{ForumTag, ListedThread, PostStarter, ShownEmoji, ThreadPerson};

    use super::*;

    fn tag(name: &str) -> ForumTag {
        ForumTag {
            id: name.into(),
            name: name.into(),
            ..Default::default()
        }
    }

    #[test]
    fn forum_new_first_puts_new_posts_and_new_replies_before_the_rest() {
        let post = |name: &str, pinned, new, unread| {
            let mut post = ForumPost {
                new,
                ..ForumPost::default()
            };
            post.thread.name = name.into();
            post.thread.pinned = pinned;
            post.thread.unread = unread;
            post
        };
        let active = [
            post("pinned", true, false, false),
            post("read", false, false, false),
            post("replied", false, false, true),
            post("read too", false, false, false),
            post("new", false, true, false),
        ];
        let older = [
            post("old", false, false, false),
            post("old replied", false, false, true),
        ];
        let names = |posts: Vec<&ForumPost>| -> Vec<String> {
            posts.iter().map(|post| post.thread.name.clone()).collect()
        };
        let (first, rest) = fresh_first(&active, &older, false);
        assert_eq!(
            names(first),
            ["pinned", "replied", "new", "read", "read too"]
        );
        assert_eq!(names(rest), ["old", "old replied"]);
        let (first, rest) = fresh_first(&active, &older, true);
        assert_eq!(names(first), ["replied", "new"]);
        assert_eq!(names(rest), ["old replied"]);
    }

    #[test]
    fn cards_start_where_those_over_them_end() {
        let info = ForumInfo::default();
        let made = |pinned, heading| {
            let mut post = ForumPost::default();
            post.thread.pinned = pinned;
            let mut card = card(&post, &info, 0);
            card.heading = heading;
            card
        };
        let cards = [
            made(true, None),
            made(false, None),
            made(false, Some("OLDER")),
        ];
        let second = CARD_TAGS + CARD_GAP;
        let third = second + CARD + CARD_GAP + 32.0 + HEADING;
        assert_eq!(card_tops(&cards), [0.0, second, third]);
    }

    #[test]
    fn a_posts_card_reads_as_discords() {
        let now = 10 * 86_400_000;
        let forum_reaction = ShownEmoji {
            text: "👍".into(),
            picture: None,
        };
        let info = ForumInfo {
            reaction: Some(forum_reaction.clone()),
            ..Default::default()
        };
        let mut post = ForumPost {
            thread: ListedThread {
                room: "p".into(),
                name: "Idea".into(),
                active_ms: now - 120_000,
                replies: 3,
                ..Default::default()
            },
            tags: ["a", "b", "c", "d", "e"].map(tag).to_vec(),
            starter: Some(Some(PostStarter {
                author: ThreadPerson {
                    name: "Carol".into(),
                    ..Default::default()
                },
                text: "Hello".into(),
                ..Default::default()
            })),
            new: true,
        };
        let shown = card(&post, &info, now);
        assert_eq!(shown.tags.len(), SHOWN_TAGS);
        assert_eq!(shown.more_tags, 2);
        assert_eq!(shown.time, "2m ago");
        // Without reactions, the forum's own, without a count.
        assert_eq!(shown.reaction, Some((forum_reaction, String::new())));
        assert_eq!(shown.person.map(|(name, _)| name).as_deref(), Some("Carol"));
        post.starter = Some(None);
        let deleted = card(&post, &info, now);
        assert_eq!(deleted.text, "Original message was deleted");
        assert!(deleted.person.is_none() && deleted.reaction.is_none());
    }

    /// A post coming on top moved the ones being looked at down.
    #[test]
    fn posts_looked_at_stay_put_as_others_come_above_them() {
        let list = |rooms: &[&str]| -> Vec<Card> {
            rooms
                .iter()
                .map(|room| {
                    let post = ForumPost {
                        thread: ListedThread {
                            room: (*room).to_owned(),
                            ..Default::default()
                        },
                        tags: Vec::new(),
                        starter: None,
                        new: false,
                    };
                    card(&post, &ForumInfo::default(), 0)
                })
                .collect()
        };
        let pitch = CARD + CARD_GAP;
        let old = list(&["a", "b", "c", "d", "e"]);
        // The view's top is in "c".
        let scrolled = pitch * 2.0 + 10.0;
        assert_eq!(
            moved(&old, &list(&["new", "a", "b", "c", "d"]), scrolled),
            pitch
        );
        // A reply takes "c" itself to the top: "d" stays.
        assert_eq!(
            moved(&old, &list(&["c", "a", "b", "d", "e"]), scrolled),
            0.0
        );
        assert_eq!(moved(&old, &old, scrolled), 0.0);
    }
}
