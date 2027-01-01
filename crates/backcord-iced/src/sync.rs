//! Taking in what changed in the core's state, and what follows from it:
//! the rows' heights, the member list held while people change, the rows
//! in view reported to the core, and the pictures the built rows want,
//! asked for in batches.
//!
//! Work per event touches only what changed: lists are compared with what
//! the window shows and replaced only when they differ, the timeline's
//! heights are kept for rows that are the same `Arc` as before, and
//! pictures the core let go of are let go of here too.

use std::{sync::Arc, time::Instant};

use backcord_core::application::Navigation;
use iced::{
    Task,
    widget::{
        operation,
        scrollable::{AbsoluteOffset, Viewport},
    },
};

use crate::{
    after,
    app::{App, Message, Messages},
    client::REPORT_EVERY,
    lists_seen::{RailSeen, SideSeen},
    looks::{self, MemberLine},
    members::{TOP, pitch},
    rail::rail,
    sidebar::sidebar,
    theme::rgb,
    timeline::{self, Edge, RowLook, TIMELINE, row_height},
};

/// Rows built beyond each edge of a list's viewport.
pub const MARGIN: f32 = 300.0;

/// A list whose scrolling asks for its rows' pictures ([`App::ask_scrolled`]).
#[derive(Clone, Copy, Debug)]
pub enum Scrolled {
    /// The chat's messages, or the thread's beside it.
    Messages,
    Sidebar,
    Members,
    /// A forum's posts.
    Forum,
    /// The faces of a stage's audience.
    Audience,
}

#[cfg(test)]
thread_local! {
    /// How many times every picture the window shows was gathered
    /// ([`App::pictures_shown`]).
    pub static WHOLE: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// A list's viewport, as its scrollable last reported it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Scroll {
    pub offset: f32,
    pub height: f32,
}

impl Scroll {
    pub fn new(height: f32) -> Self {
        Self {
            offset: 0.0,
            height,
        }
    }

    pub fn of(viewport: Viewport) -> Self {
        Self {
            offset: viewport.absolute_offset().y,
            height: viewport.bounds().height,
        }
    }

    /// The rows of `height` each, after `top`, to build out of `count`: those
    /// in view and [`MARGIN`] beyond. A list grown short enough to fit reports
    /// nothing, so one scrolled further than its rows reach is at their end.
    pub fn range(&self, count: usize, height: f32, top: f32) -> (usize, usize) {
        let most = (top + count as f32 * height - self.height).max(0.0);
        let offset = self.offset.min(most);
        let first = ((offset - top - MARGIN) / height).floor().max(0.0) as usize;
        let last = (((offset - top + self.height + MARGIN) / height)
            .ceil()
            .max(0.0) as usize)
            .min(count);
        (first.min(last), last)
    }
}

/// A timeline's rows before and now, for [`App::measured_rows`].
pub struct Measuring<'a> {
    pub old: &'a Messages,
    pub old_looks: &'a [RowLook],
    pub old_heights: &'a [f32],
    pub messages: &'a Messages,
    pub marks: timeline::Marks<'a>,
    pub width: f32,
    /// The history's edge's height over the first row, and whether it
    /// changed since; and the newer messages' under the last.
    pub edge: f32,
    pub edge_changed: bool,
    pub foot: f32,
}

/// Most faces of servers' voice cards fetched ahead at once.
const CARD_PICTURES: usize = 60;
/// The people under a voice channel whose pictures are kept, past those in
/// view on either side: several screens of them, so scrolling finds them
/// ready, but not the hundreds in a stage's crowd.
const PEOPLE_AHEAD: usize = 50;

/// What the rail, the sidebar, the header and the history's edge are made
/// from, as one number: the rooms' and servers' changes, and the rest
/// ([`lists_rest`]).
pub fn lists_key(state: &backcord_core::application::AppState, rest: u64) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::hash::DefaultHasher::new();
    (state.list_changes, rest).hash(&mut hasher);
    hasher.finish()
}

/// What the lists are made from besides the rooms and servers, as one
/// number: where the window is, the people lists' changes but for what
/// friends are up to, the topic, the history's state.
pub fn lists_rest(state: &backcord_core::application::AppState, theme: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::hash::DefaultHasher::new();
    (
        state.category_changes,
        &state.navigation,
        &state.selected,
        state.dm_screen,
        state.discord_online,
        state.preview,
        backcord_iced_kit::i18n::language(),
        &state.voice.room,
        state
            .topic
            .as_ref()
            .map(|topic| Arc::as_ptr(topic) as usize),
        (
            state.room_ready,
            state.loading_history,
            state.history_failed,
            state.history_start,
            state.detached,
            state.loading_later,
            state.later_failed,
            state.voice_chat,
        ),
    )
        .hash(&mut hasher);
    // What a call can be joined by, for the header's call buttons.
    let moving = matches!(
        state.voice.phase,
        backcord_core::voice::Phase::Joining | backcord_core::voice::Phase::Leaving
    );
    (moving, state.busy, state.online, state.trusted).hash(&mut hasher);
    (state.people_set_changes, theme).hash(&mut hasher);
    hasher.finish()
}

impl App {
    /// Makes the rail, the sidebar, the header and the history's edge
    /// again, keeping each that comes out the same.
    pub(crate) fn make_lists(&mut self) {
        self.remake_lists(false);
    }

    /// [`Self::make_lists`]; with `rooms_only`, nothing but the rooms and
    /// servers changed since, so the rail and the sidebar are made again
    /// only when what they show of those did (`lists_seen.rs`).
    fn remake_lists(&mut self, rooms_only: bool) {
        let state = self.client.state();
        let local = crate::rail::Local::of(&self.layout);
        let seen = RailSeen::of(state, &local);
        let kept =
            rooms_only && matches!(&self.lists_seen.rail, Some(before) if before.same(&seen));
        if !kept {
            #[cfg(test)]
            {
                self.lists_seen.made.0 += 1;
            }
            let mut rail = rail(state, local);
            crate::questify::rail_tile(&mut rail, state, &self.layout.prefs);
            if self.rail.items != rail {
                self.rail.take(rail);
            }
            self.rail.spaces = crate::place_tools::spaces(&self.layout.prefs, state);
            self.lists_seen.rail = Some(seen);
        }
        let home = crate::rail::home(state);
        if self.rail.home != home {
            self.rail.home = home;
        }
        let categories = match &state.navigation {
            Navigation::Server(server) => self.client.app.categories(server),
            Navigation::DirectMessages | Navigation::Favorites => Vec::new(),
        };
        let state = self.client.state();
        // A server's channels in an order of one's own, while they have one,
        // and the DMs' folder of muted and quiet ones, while it's on.
        let arranged = self.sidebar.own.as_ref();
        let arranging = arranged.is_some();
        let own = crate::own_order::placed(&self.layout.prefs, arranged, state, &categories);
        let categories = own
            .as_ref()
            .map_or(&categories[..], |own| &own.categories[..]);
        let quiet = (state.navigation == Navigation::DirectMessages)
            .then(|| {
                let now = backcord_core::clock::now_ms();
                crate::quiet_chats::Quiet::of(&self.layout.prefs, &self.client.app, now)
            })
            .flatten();
        let head = crate::sidebar::side_header(&self.client.app);
        let extras = crate::sidebar::Extras::of(&self.layout.prefs);
        let sets_status = self.client.app.voice_status_offered();
        // The Terminal theme's tree lists every server's place too.
        let terminal = crate::terminal::on(&self.theme) && !arranging;
        let seen = (!terminal)
            .then(|| {
                SideSeen::of(
                    state,
                    categories,
                    &self.layout.collapsed,
                    &self.sidebar.filter,
                    self.theme.dark,
                    sets_status,
                    extras,
                )
            })
            .flatten();
        let kept = rooms_only
            && self.sidebar.header == head
            && matches!(
                (&self.lists_seen.side, &seen),
                (Some(before), Some(now)) if before.same(now)
            );
        self.lists_seen.side = seen;
        if kept {
            // A stage starts, ends or fills with no change to its channel.
            for row in &mut self.sidebar.rows {
                if let crate::sidebar::SideRow::Room(room) = row
                    && !arranging
                    && room.voice
                    && !room.direct
                {
                    let stage = self.client.app.live_stage(&room.id);
                    if room.stage != stage {
                        room.stage = stage;
                    }
                }
            }
        } else {
            #[cfg(test)]
            {
                self.lists_seen.made.1 += 1;
            }
            let mut side = if arranging {
                Vec::new()
            } else {
                crate::sidebar::lead_rows(&head)
            };
            if let (Some(mode), Some(own)) = (arranged, &own) {
                side = crate::sidebar::own_order::rows(
                    state,
                    own,
                    mode,
                    self.layout.collapsed.get(&mode.server),
                    self.theme.dark,
                    extras,
                );
            } else if state.navigation == Navigation::Favorites {
                let new_category = self
                    .sidebar
                    .renaming
                    .as_ref()
                    .is_some_and(|(id, _)| id == crate::sidebar::favorites::NEW_CATEGORY);
                side.extend(crate::sidebar::favorites::rows(
                    state,
                    &self.sidebar.filter,
                    self.theme.dark,
                    sets_status,
                    new_category,
                    extras,
                ));
            } else {
                side.extend(sidebar(
                    state,
                    (categories, own.as_ref(), quiet.as_ref()),
                    &self.layout.collapsed,
                    &self.sidebar.filter,
                    self.theme.dark,
                    sets_status,
                    extras,
                ));
            }
            // A stage channel's live stage, for its card.
            for row in &mut side {
                if let crate::sidebar::SideRow::Room(room) = row
                    && !arranging
                    && room.voice
                    && !room.direct
                {
                    room.stage = self.client.app.live_stage(&room.id);
                }
            }
            // The Terminal theme's tree: the DMs and every server at the
            // top, the open one's rows under it, each led by its branch.
            let side = if terminal {
                let (side, leads) = crate::terminal::tree(state, side);
                if self.sidebar.tree != leads {
                    self.sidebar.tree = leads;
                }
                side
            } else {
                side
            };
            if self.sidebar.rows != side {
                self.sidebar.take(side, &state.navigation, !terminal);
            }
        }
        // User Voice Show: who in the member list is in voice, and where.
        let voices = crate::members::voices(state, &self.layout.prefs);
        if self.roster.voices != voices {
            self.roster.voices = voices;
        }
        let discord = match &state.navigation {
            Navigation::Server(server) => state
                .servers
                .iter()
                .any(|known| known.discord && &known.id == server),
            Navigation::DirectMessages | Navigation::Favorites => false,
        };
        // Nothing moves on Discord while an order of one's own is made.
        let places = crate::arrange::places(
            &self.sidebar.rows,
            discord && !arranging,
            !self.sidebar.filter.is_empty(),
        );
        if self.sidebar.places != places {
            self.sidebar.places = places;
            // What's dragged may have gone, or moved to another place.
            self.sidebar.arranging = None;
        }
        if self.sidebar.header != head {
            if self.sidebar.header.server != head.server {
                self.sidebar.open_top();
            }
            self.sidebar.header = head;
        }
        let header = crate::header::header(state, &self.header, rgb(self.theme.mention));
        if self.header != header {
            self.header = header;
        }
        let edge = Edge::of(state);
        if self.timeline.edge != edge {
            self.timeline.edge = edge;
            self.timeline.edge_changed = true;
        }
        // Someone dragged may drop where their menu's Move to offers, of
        // the channels listed now.
        crate::arrange::moving_targets(self);
        crate::arrange::dm_moving_listed(self);
        crate::sidebar::folders::keep_listed(self);
        crate::rail::keep_picked(self);
        // The open inbox follows the rooms' unread marks.
        crate::window_bar::inbox_sync(self);
        // The tab in front follows the room on screen.
        crate::tabs::follow(self);
    }

    /// Takes in what changed in the client's state; returns the work that
    /// follows (a scroll, pictures to ask for, rows to report).
    /// Rejoin Voice: the Discord server voice channel this account is in is
    /// kept in `layout.json` as it changes, so a restart, a crash or a
    /// closed BACKCORD finds it there and joins it again once Discord is
    /// online, muted and deafened as it was (`Layout::hushed`). Leaving it,
    /// or being disconnected from it, while Discord is online forgets it:
    /// that was meant. A dropped connection doesn't.
    fn rejoin_voice_sync(&mut self) {
        let state = self.client.state();
        let user = state.discord_user.clone();
        note_call(user.as_deref(), &state.voice);
        let here = state
            .voice
            .active()
            .then(|| state.voice.room.clone())
            .flatten()
            .filter(|id| {
                state.room(id).is_some_and(|room| {
                    room.voice
                        && !room.direct
                        && room.network == backcord_core::network::Network::Discord
                })
            });
        if here != self.shell.voice_seen {
            let kept = voice_kept(
                here.as_deref(),
                user.as_deref(),
                state.discord_online,
                self.layout.last_voice.as_ref(),
            );
            if kept != self.layout.last_voice {
                self.layout.last_voice.clone_from(&kept);
                crate::layout::store(self.client.root(), "last_voice", kept);
            }
            // In a call already: nothing to join again in this session.
            if here.is_some() {
                self.shell.voice_rejoined = true;
            }
            self.shell.voice_seen = here;
        }
        if self.lost_call_sync() {
            return;
        }
        let state = self.client.state();
        if self.shell.voice_rejoined || !self.layout.prefs.rejoin_voice.unwrap_or(true) {
            return;
        }
        let Some(room) = voice_to_rejoin(
            self.layout.last_voice.as_ref(),
            user.as_deref(),
            state.discord_online && !state.voice.active(),
            |id| state.rooms.iter().any(|room| room.id == id),
        ) else {
            return;
        };
        self.join_left_open(user, room);
    }

    /// Joins again the call the graphics card's loss ended, a DM's too and
    /// with Rejoin Voice off as well: nobody closed BACKCORD. Whether it's
    /// still being seen to.
    fn lost_call_sync(&mut self) -> bool {
        if let Some(lost) = self.layout.lost_call.take() {
            crate::layout::forget(self.client.root(), "lost_call");
            self.shell.lost_call = Some(lost);
        }
        let Some(mut lost) = self.shell.lost_call.take() else {
            return false;
        };
        match lost_call_now(&lost, self.client.state(), backcord_core::clock::now_ms()) {
            LostNow::Waits => {
                self.shell.lost_call = Some(lost);
                true
            }
            LostNow::Over => false,
            LostNow::Joins => {
                // It went on in a chat window, which opens again and joins it.
                if let Some(window) = lost.window.take()
                    && !crate::chatwin::is_child()
                {
                    self.shell.voice_rejoined = true;
                    crate::chatwin::rejoin(self, &window, Some(&lost), false);
                    return true;
                }
                self.shell.lost_call_back = Some(lost.room.clone());
                self.join_left_open(Some(lost.user), lost.room);
                true
            }
        }
    }

    /// Joins `room`, the call `user` was in as BACKCORD last ended.
    fn join_left_open(&mut self, user: Option<String>, room: String) {
        self.shell.voice_rejoined = true;
        // It starts as the account was left. A file from before that was
        // kept doesn't say: muted, never the microphone opened unasked.
        if let Some(user) = user
            && !self.layout.hushed.contains_key(&user)
        {
            let muted = crate::layout::Hushed {
                deafened: self.layout.deafen_on_join,
                ..Default::default()
            };
            self.layout.hushed.insert(user, muted);
            crate::layout::store_now(self.client.root(), "hushed", &self.layout.hushed);
        }
        crate::call::tell_start(self);
        tracing::info!("joining the call left open last time");
        self.client
            .dispatch(backcord_core::application::Action::RequestJoinVoice(room));
    }

    /// Keeps when Auto-bump last bumped, so a restart waits from it.
    fn auto_bump_sync(&mut self) {
        let last = self.client.state().auto_bump.last_ms;
        if last.is_none() || last == self.layout.prefs.auto_bump_last {
            return;
        }
        self.layout.prefs.auto_bump_last = last;
        crate::layout::store(self.client.root(), "auto_bump_last", last);
    }

    /// Keeps the status Auto Voice Status learned as the one chosen.
    fn learned_status_sync(&mut self) {
        let Some(learned) = self.client.state().voice_status_learned.clone() else {
            return;
        };
        if !self.layout.prefs.auto_voice_status_learn.unwrap_or(false)
            || self.layout.prefs.auto_voice_status_text.as_deref() == Some(learned.as_str())
        {
            return;
        }
        let mut cx = crate::ctx::cx!(self);
        match self.win.settings.get_mut() {
            Some(settings) => settings.learned_status(learned, &mut cx),
            // With Settings closed, what they'd keep is kept here.
            None => {
                cx.layout.prefs.auto_voice_status_text = Some(learned.clone());
                let wanted = crate::settings::auto_voice_status(&cx.layout.prefs);
                cx.dispatch(backcord_core::application::Action::AutoVoiceStatus(wanted));
                cx.keep("auto_voice_status_text", learned);
            }
        }
    }

    pub fn sync(&mut self) -> Task<Message> {
        crate::chat_extras::on_sync(self);
        self.composer.follow_unsent(&self.client.state().unsent);
        // Bot Accounts: which privileged intents the bot lacks, said once,
        // in the window's language.
        if let Some(notice) = backcord_core::botlogin::take_notice() {
            self.client.app.state.notice = Some(backcord_iced_kit::i18n::t(notice));
        }
        // The status to give back after a game, should BACKCORD close first.
        if self.client.app.game_before() != self.layout.game_before.as_ref() {
            self.layout.game_before = self.client.app.game_before().cloned();
            crate::layout::store_now(self.client.root(), "game_before", &self.layout.game_before);
        }
        let state = self.client.state();
        // The DM search's filter is the DM home's: it goes as the rail
        // goes to a server, or back home.
        // The list comes back where it was in each place, as Discord's
        // does, and at its top in one not seen yet; the offset is set
        // before the rows are built, since one kept from another list
        // would build rows out of view.
        let mut kept_offset = None;
        if self.sidebar.filtered_in.as_ref() != Some(&state.navigation) {
            if let Some(left) = self.sidebar.filtered_in.take() {
                if let Navigation::Server(server) = &left {
                    self.last_server = Some(server.clone());
                }
                let offset = self.sidebar.viewport().offset;
                self.sidebar.kept_offsets.insert(left, offset);
                kept_offset = Some(
                    self.sidebar
                        .kept_offsets
                        .get(&state.navigation)
                        .copied()
                        .unwrap_or(0.0),
                );
            }
            self.sidebar.filtered_in = Some(state.navigation.clone());
            self.sidebar.scroll.offset = kept_offset.unwrap_or(0.0);
            // A folder or category being named belongs to the list left: its
            // name is kept however it was left (a key, a link, a
            // notification), but never in another account's.
            let same =
                self.account.username == state.account_username.as_deref().unwrap_or_default();
            if same && !self.client.started {
                crate::sidebar::folders::keep_name(self);
            } else {
                self.sidebar.renaming = None;
            }
            if !self.sidebar.filter.is_empty() {
                self.sidebar.filter.clear();
                self.lists_shown = None;
            }
        }
        crate::place_tools::sync(self);
        crate::own_order::follow(self);
        let state = self.client.state();
        // The lists and the header change with the rooms and servers, not
        // with each message or presence: they're made again only then.
        let rest = lists_rest(state, &self.theme.id)
            ^ crate::questify::rail_key(state, &self.layout.prefs)
            ^ crate::place_tools::rail_key(&self.layout.prefs)
            ^ crate::own_order::list_key(&self.layout.prefs, state)
            ^ crate::quiet_chats::list_key(&self.layout.prefs);
        let key = lists_key(state, rest);
        if self.lists_shown != Some(key) {
            let rooms_only = self.lists_shown.is_some() && self.lists_seen.rest == Some(rest);
            self.lists_shown = Some(key);
            self.lists_seen.rest = Some(rest);
            self.remake_lists(rooms_only);
        } else if self.inbox.is_some() {
            // The open inbox takes in what Discord sent back (mentions,
            // bookmarks), which the lists' key doesn't count.
            crate::window_bar::inbox_sync(self);
        }
        crate::window_bar::unreads_left(self);
        crate::ways_around::sync(self);
        let state = self.client.state();
        // In the Favorites, a server's channel open is in its server.
        self.server = match state.navigation {
            Navigation::Server(_) => true,
            Navigation::Favorites => state.selected_room().is_some_and(|room| !room.direct),
            Navigation::DirectMessages => false,
        };
        self.in_server = looks::in_server(state.selected.as_deref());
        let author = looks::post_author(state);
        if self.post_author.as_deref() != author {
            self.post_author = author.map(str::to_owned);
        }
        let account = crate::account::account(state);
        if self.account != account {
            self.account = account;
        }
        crate::game_mentions::sync(self);
        crate::saved_groups::sync(self);
        crate::larpcord::sync(self);
        let mut tasks = vec![
            crate::voice_note::follow_account(self),
            crate::profile::profile_sync(self),
            self.status.sync(self.client.state()),
            crate::look_plugins::sync(self),
            crate::view_extras::sync(self),
            crate::mermaid::sync(self),
            crate::shop::follow(self),
            crate::profile::wishlist::follow(self),
            // The season's theme, over which a server's own shows.
            crate::seasons::follow(self),
            // The lists are the new server's by now: its background and its
            // theme come after.
            crate::server_wallpapers::follow(self),
            crate::server_themes::follow(self),
        ];
        if let Some(offset) = kept_offset {
            tasks.push(iced::widget::operation::scroll_to(
                crate::sidebar::LIST,
                iced::widget::scrollable::AbsoluteOffset {
                    x: None,
                    y: Some(offset),
                },
            ));
        }
        self.cards.sync(&self.client.app, &self.profiles);
        crate::friends::friends_sync(self);
        if !crate::palette::sync(self) {
            self.quick.sync(
                self.client.state(),
                self.layout.prefs.voice_channel_search.unwrap_or(false),
                crate::rail::hidden_servers(&self.layout.prefs),
            );
        }
        crate::active_now::active_now_sync(self);
        {
            let height = self.window.height;
            let mut cx = crate::ctx::cx!(self);
            self.reactions.page(height, &mut cx);
        }
        // An account signing in opens each server where this device left
        // it: signing out forgot that, and the backend's first word of the
        // servers comes after this.
        if std::mem::take(&mut self.client.started) {
            self.client
                .app
                .remember_channels(self.layout.channels.clone());
        }
        // The commands an account used here before are its again.
        if self.client.app.commands_used_here().is_empty()
            && let Some(user) = self.client.state().discord_user.as_deref()
            && let Some(kept) = self.layout.command_uses.get(user)
        {
            self.client.app.restore_commands_used(kept);
        }
        let state = self.client.state();
        let switched = self.selected != state.selected;
        self.layout
            .keep_uses(self.client.root(), &self.client.app, switched);
        // Not the edit an earlier run left in the room just opened.
        let left = state
            .edit_come_back()
            .is_none_or(|edit| Some(&edit.item) == self.composer.editing.as_ref());
        if switched && left && self.composer.editing.is_some() {
            self.client
                .dispatch(backcord_core::application::Action::CancelEdit);
        }
        let state = self.client.state();
        // The edit ended (saved, cancelled, or its room left): its field
        // goes.
        if self.composer.editing.is_some() && state.edit().is_none() {
            self.composer.editing = None;
            self.composer.edit.reset("");
        }
        // An edit an earlier run left opened with its message: its field
        // shows, and the keys stay where they are.
        if let Some(edit) = state
            .edit_come_back()
            .filter(|edit| Some(&edit.item) != self.composer.editing.as_ref())
        {
            self.composer.editing = Some(edit.item.clone());
            self.composer.edit.reset(&edit.text);
        }
        if switched {
            crate::timeline::scroll::moved_room(self);
            self.selected = self.client.state().selected.clone();
            self.timeline.from_end = 0.0;
            self.timeline.at_end = true;
            self.timeline.latest_due = false;
            self.timeline.left_at = None;
            // The core counts a room's jumps anew as it opens.
            self.timeline.jumped = None;
            self.timeline.forget_origins();
            // The composer shows the room's own draft.
            let state = self.client.state();
            self.composer.draft.reset(state.draft());
            self.composer.draft_known = state.draft().to_owned();
            self.timeline.selection = None;
            self.timeline.selecting = false;
            self.win.menu = None;
            // An emoji's or sticker's card was on the room left.
            self.cards.expression = None;
            self.composer.suggest.clear(&mut self.client);
            tasks.push(crate::voice_note::moved_room(self));
            tasks.push(operation::scroll_to(
                TIMELINE,
                AbsoluteOffset {
                    x: None,
                    y: Some(0.0),
                },
            ));
        }
        // Another place's members show from the first: another server's, or
        // another group's.
        if kept_offset.is_some()
            || (switched && !matches!(self.client.state().navigation, Navigation::Server(_)))
        {
            self.roster.scroll.offset = 0.0;
            tasks.push(crate::members::to_top());
        }
        // The core changed the draft itself, as when a message it sent went.
        let state = self.client.state();
        if !switched && state.draft() != self.composer.draft_known {
            self.composer.draft_known = state.draft().to_owned();
            if self.composer.draft_known != self.composer.draft.text() {
                self.composer.draft.reset(&self.composer.draft_known);
            }
        }
        crate::composer::refresh_preview(self);
        let seen = {
            let state = self.client.state();
            let (staged, aside) = (state.staged(), state.aside_staged());
            [
                staged.as_ptr().addr(),
                staged.len(),
                aside.as_ptr().addr(),
                aside.len(),
            ]
        };
        if seen != self.uploads.staged_seen {
            self.uploads.staged_seen = seen;
            tasks.push(crate::uploads::previews(self));
        }
        tasks.push(self.roster(switched));
        // The feed came or changed whom it may show.
        let state = self.client.state();
        let people = state.activity_people.as_ref().map(|(_, people)| people);
        let (feed, made_from) = &self.roster.activity_for;
        if !Arc::ptr_eq(feed, &state.activity_feed)
            || made_from.as_ref().map(Arc::as_ptr) != people.map(Arc::as_ptr)
        {
            self.roster.activity_for = (state.activity_feed.clone(), people.cloned());
            crate::members::make_activity_cards(self);
        }
        let state = self.client.state();
        // Compared borrowed, copied only when they moved.
        let marks_moved = self.timeline.marks_for.0.as_deref() != state.first_unread.as_deref()
            || self.timeline.marks_for.1.as_deref() != state.seen.as_deref();
        let edge_changed = std::mem::take(&mut self.timeline.edge_changed);
        let messages_changed = !Arc::ptr_eq(&self.timeline.messages, &self.client.state().messages);
        let older = self.client.state().detached;
        let windowed = std::mem::replace(&mut self.timeline.windowed, older) && !switched;
        let follows = self.client.state().follows_newest();
        let followed = std::mem::replace(&mut self.timeline.follows, follows) && follows;
        if messages_changed || edge_changed || marks_moved {
            let state = self.client.state();
            self.timeline.marks_for = (state.first_unread.clone(), state.seen.clone());
            // While someone reads earlier messages, what they read stays
            // put as messages come, go or change around it.
            let reading = if switched {
                None
            } else if windowed && messages_changed {
                // At a window's foot too: following its end would skip the
                // page that came, and the next, up to the present. While
                // its rows fit, the list's height is only told here.
                let height = self.timeline.floor.get();
                if height > 0.0 {
                    self.timeline.height = height;
                }
                crate::timeline::scroll::place_read(self)
            } else {
                crate::timeline::scroll::reading(self)
            };
            let messages = self.client.state().messages.clone();
            let reading = crate::timeline::scroll::still_there(self, reading, &messages);
            let old = std::mem::replace(&mut self.timeline.messages, messages);
            self.measure(&old, edge_changed);
            if messages_changed && !switched && followed && !windowed && !older {
                crate::timeline::keys::tell_new(self, &old);
            }
            if messages_changed {
                let now = self.timeline.messages.clone();
                tasks.push(crate::menus::close_deleted(self, &old, &now));
            }
            if messages_changed && !switched && crate::widgets::come::arrivals() {
                let at_end = self.timeline.at_end && !self.client.state().detached;
                let view = self.timeline.in_view(0.0);
                let timeline = &mut self.timeline;
                timeline
                    .fresh
                    .follow(&old, &timeline.messages, at_end, view);
            }
            tasks.push(crate::timeline::scroll::keep_reading(self, reading));
            if windowed {
                self.timeline.at_end = self.timeline.from_end <= 2.0;
            }
            // Sent from a window of older messages, or Jump to present: the
            // newest show at the end once they've replaced the window.
            if messages_changed && !self.client.state().detached && self.timeline.latest_due {
                self.timeline.latest_due = false;
                tasks.push(crate::timeline::scroll::go_to_end(self));
            }
            // Whatever was sent here while earlier messages were read shows.
            if messages_changed
                && !switched
                && !self.timeline.at_end
                && !self.client.state().detached
                && crate::timeline::scroll::sent_here(&old, &self.timeline.messages)
            {
                tasks.push(crate::timeline::scroll::go_to_end(self));
            }
            tasks.push(crate::timeline::scroll::return_to_place(self));
            tasks.push(self.report());
        }
        tasks.push(crate::timeline::scroll::follow_jumps(self));
        crate::message::linked::linked_sync(self);
        crate::picker::thin_emoji(self);
        // Images of pictures the core let go of go too.
        self.win.pictures.prune();
        crate::call::call_sync(self);
        tasks.push(crate::call::popout::popout_sync(self));
        tasks.push(crate::pip::sync(self));
        tasks.push(crate::panel_windows::sync(self));
        tasks.push(crate::playback::clip_sync(self));
        tasks.push(crate::overlay::sync(self));
        {
            let mut cx = crate::ctx::cx!(self);
            tasks.push(self.viewer.sync(&mut cx));
        }
        crate::image_viewer::fetch_ahead(self);
        tasks.push(crate::thread::thread_sync(self));
        crate::playback::volume_sync(self);
        crate::header_popovers::popovers_sync(self);
        crate::search::search_sync(self);
        crate::bookmark_shelf::sync(self);
        crate::inbox_to_do::sync(self);
        crate::media_wall::wall_sync(self);
        crate::missed::missed_sync(self);
        tasks.push(crate::forum::forum_sync(self));
        self.modal.sync(self.client.state(), &self.theme);
        tasks.push(crate::menus::menu_apps_sync(self));
        crate::menus::menu_used_sync(self);
        if self.client.state().browse.is_none() && !self.sidebar.browse_filter.is_empty() {
            self.sidebar.browse_filter.clear();
        }
        {
            let mut cx = crate::ctx::cx!(self);
            if let Some(picker) = self.win.picker.get_mut() {
                picker.sync(&mut cx);
            }
        }
        // Locked, its meter would open the microphone again.
        if !self.lock.locked {
            let mut cx = crate::ctx::cx!(self);
            if let Some(settings) = self.win.settings.get_mut() {
                settings.voice_sync(&mut cx);
            }
        }
        self.learned_status_sync();
        self.auto_bump_sync();
        self.rejoin_voice_sync();
        // An activity's button link Discord has told, followed as any link
        // of a stranger's wording: it asks first.
        if let Some(url) = self.client.app.state.activity_link.take() {
            let url = backcord_core::links::labelled("", &url);
            tasks.push(crate::links::follow_link(self, &url, iced::Point::ORIGIN));
        }
        crate::suggest::mentions_sync(self);
        self.person.sync(self.client.state());
        tasks.push(self.server_settings_sync());
        tasks.push(self.server_dialogs.sync(self.client.state()));
        crate::server_dialogs::abouts_sync(self);
        tasks.push(self.channel_settings_sync());
        // Who Reacted: the faces of the reactions in view.
        crate::server_plugins::want_faces(self);
        tasks.push(self.ask());
        tasks.push(self.sign_in.sync(self.client.state(), self.client.root()));
        // The sign-in screen offers the accounts used here before.
        let state = self.client.state();
        let version = state.reset_version;
        if !state.discord_linked
            && !state.preview
            && !state.busy
            && self.sign_in.accounts_for != Some(version)
        {
            self.sign_in.accounts_for = Some(version);
            self.client
                .dispatch(backcord_core::application::Action::LoadAccounts);
        }
        // The card shows its code as it opens, as Discord's login page;
        // the code goes once the screen does. The tests start none: it
        // would reach Discord's login service.
        let state = self.client.state();
        if !cfg!(test) && crate::signin::wants_code(&self.sign_in, state, self.window.width) {
            self.client
                .dispatch(backcord_core::application::Action::LinkDiscord);
        } else if state.discord_qr.is_some()
            && (state.preview
                || state.discord_linked
                || !crate::signin::shows_code(&self.sign_in, state, self.window.width))
        {
            // Out of sight (a narrower window, a step or the register form
            // on the card), no code goes on being made to be scanned.
            self.client
                .dispatch(backcord_core::application::Action::StopDiscordQr);
        }
        tasks.push(self.shell_sync());
        tasks.push(self.mfa.sync(&self.client.app));
        tasks.push(self.follow_backend());
        tasks.push(crate::timeline::clocks::arm_clocks(self));
        Task::batch(tasks)
    }

    /// A backend started (signing in, linking Discord, a saved session) or
    /// linking began: their events come as messages, and whatever came from
    /// the one before stops.
    fn follow_backend(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        if let Some(events) = self.client.take_events() {
            self.backend_generation += 1;
            self.backend_left = false;
            let generation = self.backend_generation;
            let batches = crate::app::batches(events);
            let (task, handle) =
                Task::run(batches, move |batch| Message::Events(generation, batch))
                    .chain(Task::done(Message::Stopped(generation)))
                    .abortable();
            self.backend_events = Some(handle.abort_on_drop());
            tasks.push(task);
        }
        if let Some(progress) = self.client.take_linking() {
            let (task, handle) = Task::run(
                iced::futures::stream::unfold(progress, |mut progress| async move {
                    let step = progress.recv().await?;
                    Some((step, progress))
                }),
                Message::Linking,
            )
            // A linking that ends without its result (a task that failed
            // on the way) doesn't leave the card waiting.
            .chain(Task::done(Message::LinkingEnded {
                qr: false,
                generation: self.client.link_generation(false),
            }))
            .abortable();
            self.linking = Some(handle.abort_on_drop());
            tasks.push(task);
        }
        if self.client.link_stopped() {
            self.linking = None;
        }
        // The QR code's linking, beside the form's.
        if let Some(progress) = self.client.take_qr() {
            let (task, handle) = Task::run(
                iced::futures::stream::unfold(progress, |mut progress| async move {
                    let step = progress.recv().await?;
                    Some((step, progress))
                }),
                Message::LinkingQr,
            )
            .chain(Task::done(Message::LinkingEnded {
                qr: true,
                generation: self.client.link_generation(true),
            }))
            .abortable();
            self.linking_qr = Some(handle.abort_on_drop());
            tasks.push(task);
        }
        if self.client.qr_stopped() {
            self.linking_qr = None;
        }
        // A username's check, beside the register form's sending.
        if let Some(progress) = self.client.take_username_check() {
            let (task, handle) = Task::run(
                iced::futures::stream::unfold(progress, |mut progress| async move {
                    let step = progress.recv().await?;
                    Some((step, progress))
                }),
                Message::Linking,
            )
            .abortable();
            self.username_check = Some(handle.abort_on_drop());
            tasks.push(task);
        }
        Task::batch(tasks)
    }

    /// The member list, held while people change (`ROSTER_PAUSE`): the
    /// first change shows at once, those in the pause after it together at
    /// its end. A new room shows at once.
    fn roster(&mut self, switched: bool) -> Task<Message> {
        let members = self.roster_source();
        let same = match (&members, &self.roster.members) {
            (Some(new), Some(old)) => Arc::ptr_eq(new, old),
            (None, None) => true,
            _ => false,
        };
        // A new room shows at once, even during a pause: the pending
        // timer's show then finds nothing changed.
        if switched {
            self.roster.over = false;
            self.show_roster(false);
            return Task::none();
        }
        if same || self.roster.waiting {
            return Task::none();
        }
        let since = self.roster.shown.map(|shown| shown.elapsed());
        // Shown or hidden at once; only churn waits.
        if self.roster.members.is_none()
            || members.is_none()
            || since.is_none_or(|since| since >= looks::ROSTER_PAUSE)
        {
            self.show_roster(false);
            return Task::none();
        }
        self.roster.waiting = true;
        after(
            looks::ROSTER_PAUSE - since.unwrap_or_default(),
            Message::Members(crate::members::Event::Due),
        )
    }

    /// The core's members for the list, while it shows: a hidden list
    /// (its toggle off, a thread or search in its place) keeps no lines,
    /// cards or pictures, and builds none as the roster churns. A group
    /// DM's list shows as a server channel's does.
    fn roster_source(&self) -> Option<Arc<Vec<backcord_core::chat::ChatMember>>> {
        match &self.client.state().members {
            Some(Ok(members)) if crate::panel_windows::members_listed(self) => {
                Some(members.clone())
            }
            _ => None,
        }
    }

    /// Shows the member list as the core has it; `held`, at the end of a
    /// pause, only if it changed meanwhile.
    pub fn show_roster(&mut self, held: bool) {
        let members = self.roster_source();
        let state = self.client.state();
        if held
            && members.as_ref().map(Arc::as_ptr) == self.roster.members.as_ref().map(Arc::as_ptr)
        {
            return;
        }
        let owner = self.client.server_owner();
        let tags = crate::name_tags::Shown::of(&self.layout.prefs);
        let made = looks::LooksMadeWith::of(state, owner.clone(), self.theme.dark, &tags);
        // The looks of members who didn't change stay as made.
        let before = self
            .roster
            .members
            .as_deref()
            .filter(|_| self.roster.made.as_ref() == Some(&made))
            .map(|members| (members.as_slice(), self.roster.lines.as_slice()));
        // Freeze Presence: the members kept where they were shown, their
        // looks made again, as they're in another order than the core's.
        let frozen = crate::look_plugins::freeze(
            &mut self.look,
            &self.layout.prefs,
            state.selected.as_deref(),
            members.as_deref().map(Vec::as_slice),
        );
        let before = before.filter(|_| frozen.is_none());
        self.roster.lines = match &members {
            Some(members) => {
                let members: &[backcord_core::chat::ChatMember] =
                    frozen.as_deref().unwrap_or(members);
                let place = state.selected.as_deref().unwrap_or_default();
                let app = &self.client.app;
                looks::member_lines(
                    state,
                    members,
                    owner.as_deref(),
                    self.theme.dark,
                    before,
                    |member| {
                        // The owner's crown shows whatever Staff Tags says.
                        if !(tags.staff[1] || tags.staff[2]) {
                            return None;
                        }
                        app.staff(place, &member.id)
                            .filter(|staff| tags.marks(*staff))
                    },
                    |member| app.role_gradient(place, &member.roles),
                )
            }
            None => Vec::new(),
        };
        // No Role Headers: the members alone, without their groups' headings.
        if crate::settings::Tweak::NoRoleHeaders.on(&self.layout.prefs) {
            self.roster
                .lines
                .retain(|line| !matches!(line, looks::MemberLine::Heading { .. }));
        }
        self.roster.made = members.is_some().then_some(made);
        self.roster.members = members;
        self.roster.shown = Some(Instant::now());
        crate::members::make_activity_cards(self);
    }

    /// Works out the rows' looks and heights for the current messages,
    /// keeping the text laid out for messages that are the same `Arc` as in
    /// `old`, and the heights of those laid out the same way; row 0's only
    /// while the history's edge is the same.
    pub fn measure(&mut self, old: &Messages, edge_changed: bool) {
        let state = self.client.state();
        let marks = timeline::Marks {
            seen: state.seen.as_deref(),
            first_unread: state.first_unread.as_deref(),
        };
        let (looks, heights) = self.measured_rows(Measuring {
            old,
            old_looks: &self.timeline.looks,
            old_heights: &self.timeline.heights,
            messages: &self.timeline.messages,
            marks,
            width: self.timeline.width,
            edge: self.timeline.edge.height(),
            edge_changed,
            foot: self.timeline.edge.foot(),
        });
        self.timeline.looks = looks;
        self.timeline.heights = heights;
        self.timeline.clocks.polls = crate::polls::open_poll(&self.timeline.messages, self.minute);
        self.timeline.clocks.relative = self
            .timeline
            .messages
            .iter()
            .chain(self.aside.iter().flat_map(|aside| aside.messages.iter()))
            .any(|message| crate::timeline::clocks::relative_time(message));
        self.place_rows();
    }

    /// A timeline's rows' looks and heights for its messages now, keeping
    /// what's the same from its rows before (see [`App::measure`]).
    pub fn measured_rows(&self, rows: Measuring<'_>) -> (Vec<RowLook>, Vec<f32>) {
        let Measuring {
            old,
            old_looks,
            old_heights,
            messages,
            marks,
            width,
            edge,
            edge_changed,
            foot,
        } = rows;
        // Where the old rows are among the new: earlier history goes in
        // above them, and the oldest go as the newest come. The core makes
        // every message anew when names or roles change, so rows are found
        // by their item.
        let shift: Option<isize> = old
            .first()
            .and_then(|first| {
                messages
                    .iter()
                    .position(|message| message.item == first.item)
                    .map(|at| at as isize)
            })
            .or_else(|| {
                messages.first().and_then(|first| {
                    old.iter()
                        .position(|message| message.item == first.item)
                        .map(|at| -(at as isize))
                })
            });
        // One deleted or come among them moves those after it by one more:
        // they're looked for by item.
        let by_item = std::cell::OnceCell::<std::collections::HashMap<&str, usize>>::new();
        let before = |index: usize| {
            let item = messages[index].item.as_str();
            let near = shift
                .and_then(|shift| usize::try_from(index as isize - shift).ok())
                .filter(|&near| old.get(near).is_some_and(|message| message.item == item));
            let there = if let Some(near) = near {
                near
            } else {
                let places = by_item.get_or_init(|| {
                    let old = old.iter().enumerate();
                    old.map(|(place, message)| (message.item.as_str(), place))
                        .collect()
                });
                *places.get(item)?
            };
            (there < old_looks.len()).then_some(there)
        };
        // The same message: its look and height stay.
        let old_at = |index: usize| {
            before(index).filter(|&before| {
                Arc::ptr_eq(&old[before], &messages[index]) || old[before] == messages[index]
            })
        };
        // Its text the same: its text's layout stays.
        let same_text = |index: usize| {
            before(index).filter(|&before| timeline::same_text(&old[before], &messages[index]))
        };
        let (mention, ink, muted) = (
            rgb(self.theme.mention),
            rgb(self.theme.text),
            rgb(self.theme.muted),
        );
        let revealed = &self.timeline.revealed;
        let prefs = &self.layout.prefs;
        let spoilers = crate::message::spoilers_shown(
            prefs,
            &self.client.app,
            self.client.state().selected.as_deref(),
        );
        let clock = timeline::Clock {
            twelve_hour: prefs.twelve_hour_clock,
            seconds: prefs.clock_seconds,
        };
        // Show Me Your Name's, Show Roles in Chat's and Staff Tags': the
        // thread beside a channel is in its server.
        let tags = crate::name_tags::Shown::of(prefs);
        let place = self.client.state().selected.as_deref().unwrap_or_default();
        let looks = timeline::row_looks(
            messages,
            marks,
            clock,
            |index| old_at(index).map(|before| &old_looks[before]),
            |index| {
                if let Some(before) = same_text(index) {
                    return old_looks[before].body.clone();
                }
                let message = &messages[index];
                Arc::new(timeline::body_of(message, mention, ink, muted, |spoiler| {
                    spoilers || revealed.contains(&timeline::spoiler_key(&message.item, spoiler))
                }))
            },
            |message| crate::name_tags::author_tags(&self.client.app, place, &tags, message),
        );
        let heights: Vec<f32> = looks
            .iter()
            .enumerate()
            .map(|(index, look)| {
                // The last row is measured each time, as it may carry the
                // newer messages' edge, or have carried it.
                let last = index + 1 == looks.len();
                let same = old_at(index).filter(|&before| {
                    before < old_heights.len()
                        && old_looks[before].same_place(look)
                        && (before == 0) == (index == 0)
                        && !(index == 0 && edge_changed)
                        && !last
                        && before + 1 != old_heights.len()
                });
                match same {
                    Some(before) => old_heights[before],
                    None => {
                        let folds = self.layout.collapse_long
                            && !revealed.contains(&crate::message::fold_key(&messages[index].item));
                        let edge = if index == 0 { edge } else { 0.0 };
                        let estimate = row_height(&messages[index], look, width, edge, folds);
                        if last {
                            return estimate + foot;
                        }
                        // The same message changed (a reaction, a bot's card
                        // edited): what it was drawn at says more than an
                        // estimate anew, so it changes as the estimate does.
                        let was = before(index).filter(|&before| {
                            before + 1 < old_heights.len()
                                && old_looks[before].same_spot(look)
                                && (before == 0) == (index == 0)
                                && !(index == 0 && edge_changed)
                        });
                        match was {
                            Some(before) => timeline::changed_height(
                                old_heights[before],
                                row_height(&old[before], &old_looks[before], width, edge, folds),
                                estimate,
                            ),
                            None => estimate,
                        }
                    }
                }
            })
            .collect();
        (looks, heights)
    }

    /// Where each row starts, from the rows' heights.
    pub fn place_rows(&mut self) {
        self.timeline.tops.clear();
        self.timeline.tops.reserve(self.timeline.heights.len() + 1);
        let mut top = 0.0;
        self.timeline.tops.push(top);
        for height in &self.timeline.heights {
            top += height;
            self.timeline.tops.push(top);
        }
    }

    /// The timeline's viewport moved or changed size.
    pub fn timeline_scrolled(&mut self, viewport: Viewport) -> Task<Message> {
        let was = self.timeline.height;
        self.timeline.from_end = viewport.absolute_offset().y;
        self.timeline.height = viewport.bounds().height;
        let mut resized = (self.timeline.height - was).abs() > 1.0;
        self.timeline.place.set(viewport.bounds());
        self.timeline.at_end = self.timeline.from_end <= 2.0;
        let width = viewport.bounds().width;
        if (width - self.timeline.width).abs() > 1.0 {
            resized = true;
            self.timeline.width = width;
            self.timeline.heights.clear();
            let same = self.timeline.messages.clone();
            self.measure(&same, true);
        }
        // A window opened again, its list at the end: back to the earlier
        // messages the last one was closed on, before the end is reported
        // as read.
        if let Some(left_at) = self.timeline.left_at.take() {
            let back = crate::timeline::scroll::keep_reading(self, Some(left_at));
            self.timeline.at_end = self.timeline.from_end <= 2.0;
            return Task::batch([back, self.report(), self.ask()]);
        }
        crate::playback::volume_sync(self);
        // Another size may show more elsewhere too.
        let ask = if resized {
            self.ask()
        } else {
            self.ask_scrolled(Scrolled::Messages)
        };
        Task::batch([self.report(), ask])
    }

    /// Tells the core which rows are in view, at most every 50 ms. One put
    /// off is a message, which builds the view again though nothing on it
    /// changed: a scroll that goes on reports with its own next step
    /// instead, and calls that one off.
    pub fn report(&mut self) -> Task<Message> {
        if self.timeline.messages.is_empty() {
            return Task::none();
        }
        let (first, last) = self.timeline.in_view(0.0);
        let reads = self.reads();
        if !self.client.visible(
            first,
            last.saturating_sub(1).max(first),
            self.timeline.at_end,
            reads,
        ) {
            if self.reporting.is_some() {
                return Task::none();
            }
            let (task, due) = after(REPORT_EVERY, Message::Report).abortable();
            self.reporting = Some(due);
            return task;
        }
        if let Some(due) = self.reporting.take() {
            due.abort();
        }
        // What the report changed (earlier history asked for) shows later,
        // through events; the state it set is taken in here.
        if Arc::ptr_eq(&self.timeline.messages, &self.client.state().messages) {
            Task::none()
        } else {
            self.sync()
        }
    }

    /// Pictures the rows built show but the core doesn't have yet: avatars
    /// and icons, decorations' and nameplates' stills, tag badges, and the
    /// moving versions of those that move.
    fn wanted(&self) -> Vec<String> {
        self.pictures_shown(true)
    }

    /// Every picture the rows built show, or with `missing` only those the
    /// core doesn't have and hasn't asked for, each once. The whole list
    /// may name a picture twice: it's made to say what stays.
    pub fn pictures_shown(&self, missing: bool) -> Vec<String> {
        #[cfg(test)]
        WHOLE.set(WHOLE.get() + 1);
        let state = self.client.state();
        let cosmetics = state.cosmetics;
        // None where what shows them names its own.
        let all = self.moving_wanted();
        let follow = std::cell::Cell::new(all);
        let mut urls: Vec<String> = Vec::new();
        // After every still, which stand in for them until they come.
        let mut movers: Vec<String> = Vec::new();
        let lacks = |url: &str, wanted: &[String]| {
            !missing
                || (self.client.app.lacks_picture(url)
                    && !wanted.iter().any(|wanted| wanted == url))
        };
        let mut want = |url: Option<&str>| {
            let Some(url) = url.filter(|url| !url.is_empty()) else {
                return;
            };
            if lacks(url, &urls) {
                urls.push(url.to_owned());
            }
            if let Some(moving) = follow
                .get()
                .and_then(|cosmetics| looks::moving_face(url, cosmetics))
                && lacks(&moving, &movers)
            {
                movers.push(moving);
            }
        };
        let moving = |still: Option<&str>| still.and_then(backcord_core::chat::moving_banner);
        // The open profile's first: it's what the person is looking at,
        // and its moving avatar and banner are the largest to come. It and
        // the editor name the decorations of theirs that play.
        follow.set(all.map(|_| false));
        for url in crate::profile::profile_pictures(self.ctx()) {
            want(Some(&url));
        }
        follow.set(all);
        // LarpCord's: the profiles shown with it, and its panel's preview.
        for url in crate::larpcord::pictures(self) {
            want(Some(&url));
        }
        // The icons of the servers the call's soundboard has sounds from,
        // for its rail.
        for group in state.voice.soundboard.as_deref().unwrap_or(&[]) {
            let Some(guild) = group.server.as_deref() else {
                continue;
            };
            let place = backcord_core::discord::server_id(guild);
            want(
                state
                    .servers
                    .iter()
                    .find(|server| server.id == place)
                    .and_then(|server| server.icon.as_deref()),
            );
        }
        // The custom emoji rising over the call's tiles.
        for reaction in &state.voice.reactions {
            want(reaction.picture.as_deref());
        }
        // The Dynamic Island's cover.
        if crate::island::shown(self) {
            want(state.spotify.as_ref().and_then(|now| now.cover.as_deref()));
        }
        // The previews of the streams in the call not watched.
        for person in &state.voice.participants {
            if person.streaming
                && !person.local
                && !state
                    .voice
                    .watching
                    .iter()
                    .any(|watching| watching.user == person.id)
            {
                want(state.stream_previews.get(&person.id).map(String::as_str));
            }
        }
        // Stream Peek: the previews asked for from the voice channels' lists.
        if backcord_core::extras::stream_peek() {
            for url in state.stream_previews.values() {
                want(Some(url.as_str()));
            }
        }
        // The custom emoji of voice channels' statuses, and the icons of the
        // Activities going on in them.
        for room in self.lists_seen.totals(state).voiced.iter() {
            if room.voice_status.is_some() {
                for (_, picture, _) in &room.voice_status_emoji {
                    want(Some(picture));
                }
            }
            for activity in &room.voice_activities {
                let icon = backcord_core::chat::application_icon(&activity.application);
                want(icon.as_deref());
            }
        }
        // The custom emoji of the topic over the messages, and of the
        // topics in Browse Channels.
        let browsed = state.browse.iter().flat_map(|browse| &browse.rows);
        for emoji in state
            .topic
            .iter()
            .flat_map(|topic| &topic.emoji)
            .chain(browsed.flat_map(|channel| &channel.topic_emoji))
        {
            want(Some(&emoji.picture));
        }
        // Those of a bot's form, and of Message Preview.
        let form = state.interaction_modal.iter().flat_map(|form| &form.fields);
        for emoji in form.flat_map(|field| &field.emoji) {
            want(Some(&emoji.picture));
        }
        let laid = self.composer.preview.iter();
        for run in laid
            .flat_map(|(_, body)| &body.parts)
            .flat_map(|part| &part.runs)
        {
            want(run.emoji.as_ref().map(|(url, _)| url.as_str()));
        }
        let mut faces = 0;
        let hidden = crate::rail::hidden_people(state);
        for item in &self.rail.items {
            want(item.icon.as_deref());
            // A closed folder shows its first servers' icons.
            if let crate::rail::Kind::Folder { preview, .. } = &item.kind {
                for (_, icon) in preview {
                    want(icon.as_deref());
                }
            }
            // The faces on a server's voice card are fetched ahead, a few
            // at a time, so the card finds them ready when the pointer comes.
            // The server pointed at: every face its card shows, past the
            // cap on those fetched ahead.
            if self.pointed.rail.as_deref() == Some(item.id.as_str()) {
                for face in crate::rail::card_pictures(&item.busy, &hidden) {
                    want(Some(face));
                }
                want(moving(item.icon.as_deref()).as_deref());
            }
            follow.set(None);
            for face in crate::rail::card_pictures(&item.busy, &hidden) {
                if faces == CARD_PICTURES {
                    break;
                }
                faces += 1;
                want(Some(face));
            }
            follow.set(all);
        }
        self.side_pictures(&mut want);
        for url in self.cards.pictures(&self.client.app, &self.profiles) {
            want(Some(&url));
        }
        if let Some(card) = self.win.tag_card.get() {
            for url in card.pictures(self.client.state()) {
                want(Some(&url));
            }
        }
        // The Shop names those of its previews that play.
        if crate::shop::dialog_open(self.client.state()) {
            follow.set(None);
            for url in crate::shop::pictures(self.ctx()) {
                want(Some(&url));
            }
            follow.set(all);
        }
        for url in crate::badge_directory::pictures(self.client.state()) {
            want(Some(&url));
        }
        if let Some(url) = crate::app_purchase::pictures(self.ctx()) {
            want(Some(&url));
        }
        for url in crate::suggest::suggestion_pictures(self) {
            want(Some(&url));
        }
        for url in self
            .win
            .picker
            .get()
            .map(crate::picker::Picker::pictures)
            .unwrap_or_default()
        {
            want(Some(&url));
        }
        // A custom emoji among the reactions the hover bar and menus offer.
        if self.pointed.message.is_some() || self.win.menu.is_some() {
            for key in self.client.app.frequent_reactions(crate::menus::QUICK) {
                if let Some((_, id)) = key.split_once(':') {
                    want(crate::suggest::custom_emoji(self.ctx(), id).as_deref());
                }
            }
        }
        // A custom emoji picked for the custom status being written, or
        // for an answer of the poll being made.
        let answers = state.poll_draft.iter().flat_map(|poll| &poll.answers);
        let picked = self
            .status
            .draft
            .iter()
            .filter_map(|draft| draft.emoji.as_deref())
            .chain(answers.filter_map(|answer| answer.emoji.as_deref()));
        for key in picked {
            if let Some((_, id)) = key.split_once(':') {
                want(crate::suggest::custom_emoji(self.ctx(), id).as_deref());
            }
        }
        // The faces and server tags' badges of what the switcher found,
        // people found in the servers among them, whom nothing else shows.
        for found in &self.quick.places {
            if let crate::switcher::Face::Avatar(picture) = &found.face {
                want(picture.as_deref());
            }
            want(found.tag.as_ref().and_then(|(_, badge)| badge.as_deref()));
        }
        want(self.account.avatar.as_deref());
        for saved in &state.saved_accounts {
            want(saved.avatar.as_deref());
        }
        // Those Discord signed out, on the sign-in screen, show their faces
        // too: only their initials showed.
        for account in &state.signed_out_accounts {
            want(account.avatar.as_deref());
        }
        // The account card's decoration and nameplate.
        let decoration = cosmetics.decoration(state.account_decoration.as_deref());
        let plate = state
            .account_nameplate
            .as_ref()
            .filter(|_| !state.hide_nameplates)
            .map(|plate| &*plate.picture);
        want(decoration);
        want(plate);
        // The open server's banner, over its channels.
        if self.sidebar.header.server.is_some() {
            want(self.sidebar.header.banner.as_deref());
            // Its moving one, when it has one.
            let moving = self
                .sidebar
                .header
                .banner
                .as_deref()
                .and_then(backcord_core::chat::moving_banner);
            want(moving.as_deref());
        }
        want(self.header.avatar.as_deref());
        want(self.header.activity.emoji.as_deref());
        // A call ringing shows who calls, wherever the window is.
        for room in crate::call::ringing(state) {
            want(room.avatar.as_deref());
        }
        want(self.account.status.emoji.as_deref());
        for compose in [state.compose(), state.aside_compose()]
            .into_iter()
            .flatten()
        {
            let backcord_core::application::Compose::Reply { emoji, .. } = compose;
            for emoji in emoji {
                want(Some(&emoji.picture));
            }
        }
        self.row_pictures(&mut want);
        self.roster_pictures(&mut want);
        for url in crate::members::activity_pictures(self) {
            want(Some(url));
        }
        // The custom emoji being written, in any field that shows them.
        let mut drafts = vec![
            &self.composer.draft,
            &self.composer.edit,
            &self.drafts.aside,
            &self.drafts.first,
            &self.forum_post.body,
        ];
        drafts.extend(
            self.win
                .settings
                .get()
                .map(|settings| &settings.auto_status),
        );
        drafts.extend(self.profiles.editor.get().map(|editor| editor.bio()));
        for (_, emoji) in drafts.into_iter().flat_map(|draft| draft.emoji()) {
            want(Some(&crate::composer::field_emoji_url(&emoji)));
        }
        for url in crate::header_popovers::popover_pictures(self)
            .into_iter()
            .chain(crate::forum::forum_pictures(self))
        {
            want(Some(url));
        }
        if crate::call::stage::stage_shown(self) {
            // A stage's audience may be thousands: those near its row's view.
            let speakers = state.voice.participants.iter();
            let audience = crate::call::stage_channel::audience_near(self);
            for person in speakers.filter(|person| !person.listens()).chain(audience) {
                want(person.avatar.as_deref());
                // A listener's decoration, as a tile's below.
                if person.listens() {
                    want(state.cosmetics.decoration(person.decoration.as_deref()));
                }
                // The game they play, its icon in its pill.
                want(
                    crate::call::stage::game(self, person)
                        .and_then(|game| game.large_image.as_deref()),
                );
            }
        }
        // The decorations round the call's avatars, which play for as long
        // as it shows, and the faces in a call offered to join.
        for decoration in crate::call::stage::decorations(self)
            .into_iter()
            .chain(crate::call::dm::offered_pictures(self))
        {
            want(Some(decoration));
        }
        for url in crate::search_popout::pictures(self)
            .into_iter()
            .chain(crate::search_filters::pictures(self))
        {
            want(Some(&url));
        }
        if let Some(url) = self.icon.as_ref().map(|icon| icon.url.clone()) {
            want(Some(&url));
        }
        // The media wall's near the view, asked for again after the window
        // was away, and What did I miss's cards'.
        for url in &self.media_wall.near {
            want(Some(url));
        }
        for url in crate::missed::pictures(self) {
            want(Some(&url));
        }
        // The Shop's page names its own.
        if crate::friends::dm_screen(self) == Some(backcord_core::application::DmScreen::Shop) {
            follow.set(None);
        }
        for url in crate::friends::friends_pictures(self) {
            want(Some(&url));
        }
        follow.set(all);
        for url in crate::window_bar::inbox_pictures(self) {
            want(Some(&url));
        }
        for url in crate::ways_around::pictures(self) {
            want(Some(&url));
        }
        for url in crate::reactions::pictures(self.client.state()) {
            want(Some(&url));
        }
        let server_settings = self
            .server_screen
            .get()
            .map(|screen| screen.pictures(self.client.state(), self.window.height))
            .unwrap_or_default();
        for url in server_settings {
            want(Some(&url));
        }
        if let Some(backcord_core::application::SettingsPage::Soundboard(page)) = self
            .client
            .state()
            .server_settings
            .as_ref()
            .and_then(|core| core.page.as_ref())
        {
            for url in page.pictures() {
                want(Some(&url));
            }
        }
        for url in crate::server_dialogs::about_pictures(&self.server_dialogs) {
            want(Some(url));
        }
        for url in crate::server_dialogs::pictures(self.client.state())
            .into_iter()
            .chain(crate::link_dialogs::pictures(self.client.state()))
        {
            want(Some(&url));
        }
        // The open menu's pictures, and its submenus': roles'.
        if let Some(menu) = &self.win.menu {
            for row in menu
                .rows
                .iter()
                .flat_map(|row| std::iter::once(row).chain(&row.submenu))
            {
                want(row.picture.as_deref());
            }
        }
        for url in crate::channel_settings::pictures(self.client.state())
            .collect::<Vec<_>>()
            .into_iter()
            .chain(crate::settings::voice::entrance_pictures(self))
            .chain(crate::settings::blocked_pictures(self))
            .chain(crate::settings::app_pictures(self))
            .chain(crate::backy::pictures(self))
            .chain(
                self.win
                    .settings
                    .get()
                    .into_iter()
                    .flat_map(crate::settings::Settings::preview_pictures),
            )
        {
            want(Some(&url));
        }
        // Every server tag's badge, so the tag picker has them at once; after what shows now.
        for server in state.servers.iter() {
            want(server.tag.as_ref().and_then(|tag| tag.badge.as_deref()));
        }
        urls.append(&mut movers);
        urls
    }

    /// Whether whatever moves plays wherever it shows (`pictures::plays`),
    /// so each still's moving picture is wanted with it: decided here for
    /// them all, and whether those of decorations and nameplates are, too.
    /// The window's focus or its being minimized doesn't count, or they'd
    /// be let go and fetched again each time.
    fn moving_wanted(&self) -> Option<bool> {
        // Data Saver keeps to the stills.
        if backcord_core::data_saver::on() {
            return None;
        }
        let prefs = &self.layout.prefs;
        crate::when_animated::everywhere(
            prefs.animate,
            prefs.reduce_motion == Some(true),
            false,
            true,
        )
        .then_some(self.client.state().cosmetics.moving)
    }

    /// The pictures of the sidebar's rows in view.
    fn side_pictures(&self, want: &mut impl FnMut(Option<&str>)) {
        let state = self.client.state();
        let cosmetics = state.cosmetics;
        let in_call = state.voice.room.as_deref().filter(|_| state.voice.active());
        let mut top = 0.0;
        let viewport = self.sidebar.viewport();
        let (from, to) = (
            viewport.offset - MARGIN,
            viewport.offset + viewport.height + MARGIN,
        );
        for row in &self.sidebar.rows {
            let height = row.height();
            if let crate::sidebar::SideRow::Room(room) = row
                && top + height >= from
                && top <= to
            {
                want(room.avatar.as_deref());
                want(room.status.emoji.as_deref());
                for emoji in &room.peek_emoji {
                    want(Some(&emoji.picture));
                }
                want(room.decoration.as_deref());
                want(room.tag.as_ref().and_then(|(_, badge)| badge.as_deref()));
                want(room.nameplate.as_ref().map(|(plate, _)| &**plate));
                let mut people: Vec<_> = room.people.iter().collect();
                // The call this account is in lists them in its own order,
                // as the rows do (`sidebar/channels.rs`).
                if in_call == Some(room.id.as_str()) {
                    let mut places = std::collections::HashMap::new();
                    for (place, live) in state.voice.participants.iter().enumerate() {
                        places.entry(live.person.as_str()).or_insert(place);
                        places.entry(live.id.as_str()).or_insert(place);
                    }
                    people.sort_by_key(|person| {
                        places
                            .get(person.id.as_str())
                            .copied()
                            .unwrap_or(usize::MAX)
                    });
                }
                let start = top + room.people_offset();
                let (first, last) = viewport.range(people.len(), crate::sidebar::PERSON, start);
                let first = first.saturating_sub(PEOPLE_AHEAD);
                let last = (last + PEOPLE_AHEAD).min(people.len());
                for person in &people[first..last] {
                    want(person.avatar.as_deref());
                    // The server tag's badge after their name, which
                    // otherwise came only once something else (their
                    // profile) had fetched it.
                    want(
                        cosmetics
                            .tag(person.tag.as_ref())
                            .and_then(|tag| tag.badge.as_deref()),
                    );
                }
            }
            top += height;
        }
    }

    /// The pictures of the messages in view, the chat's and the thread's
    /// beside it.
    fn row_pictures(&self, want: &mut impl FnMut(Option<&str>)) {
        let state = self.client.state();
        let cosmetics = state.cosmetics;
        let prefs = &self.layout.prefs;
        let (first, last) = self.timeline.in_view(MARGIN);
        let main = (first..last).map(|index| {
            (
                &self.timeline.messages[index],
                self.timeline.looks.get(index),
            )
        });
        let aside = self.aside.iter().flat_map(|aside| {
            crate::thread::aside_rows_in_view(self)
                .map(move |index| (&aside.messages[index], aside.looks.get(index)))
        });
        for (message, look) in main.chain(aside) {
            // Show Badges in Chat's badges by the author's name.
            for (hash, _) in look
                .and_then(|look| look.author.as_deref())
                .into_iter()
                .flat_map(|tags| &tags.badges)
            {
                want(Some(crate::server_plugins::badge_url(hash).as_str()));
            }
            // Who Reacted's faces in its reaction chips.
            for url in crate::server_plugins::face_pictures(state, message) {
                want(Some(url));
            }
            if let Some(reply) = &message.reply {
                want(reply.avatar.as_deref());
                for emoji in &reply.emoji {
                    want(Some(&emoji.picture));
                }
            }
            if let Some(used) = &message.used {
                want(used.avatar.as_deref());
            }
            for emoji in &message.emoji {
                want(Some(&emoji.picture));
            }
            for sound in &message.sounds {
                want(sound.picture.as_deref());
            }
            // Twitch Emotes: the emotes its text names.
            if let Some(look) = look {
                crate::emojiplus::pictures_of(&look.body.body, |url| want(Some(url)));
            }
            // Its cards' authors' and footers' icons.
            for embed in &message.embeds {
                want(embed.author_icon.as_deref());
                want(embed.footer_icon.as_deref());
            }
            // The cards of the messages it links to: their authors and
            // custom emoji.
            for link in look.iter().flat_map(|look| &look.body.linked) {
                if let Some(backcord_core::application::MessageCard::Found(linked)) =
                    state.message_cards.get(&link.message)
                {
                    want(linked.avatar.as_deref());
                    for emoji in &linked.emoji {
                        want(Some(&emoji.picture));
                    }
                }
            }
            if !look.is_some_and(|look| look.first) {
                continue;
            }
            want(message.avatar.as_deref());
            // Message Listening Cover's album cover.
            want(
                look.and_then(|look| look.author.as_deref())
                    .and_then(|tags| tags.cover.as_ref())
                    .map(|(cover, _)| cover.as_str()),
            );
            let decoration = cosmetics.decoration(message.decoration.as_deref());
            want(decoration);
            want(
                cosmetics
                    .tag(message.tag.as_ref())
                    .and_then(|tag| tag.badge.as_deref()),
            );
            // The message under the pointer, where it alone plays.
            if prefs.animate == crate::layout::Animate::Pointed
                && !backcord_core::data_saver::on()
                && self.pointed.message.as_deref() == Some(message.item.as_str())
            {
                for still in [decoration, message.avatar.as_deref()] {
                    want(
                        still
                            .and_then(|url| looks::moving_face(url, cosmetics.moving))
                            .as_deref(),
                    );
                }
            }
        }
    }

    /// The pictures of the member list's rows in view.
    fn roster_pictures(&self, want: &mut impl FnMut(Option<&str>)) {
        let (first, last) = self
            .roster
            .scroll
            .range(self.roster.lines.len(), pitch(), TOP);
        for line in &self.roster.lines[first..last] {
            match line {
                MemberLine::Heading { icon, .. } => want(icon.as_deref()),
                MemberLine::Member(look) => {
                    want(look.avatar.as_deref());
                    want(look.decoration.as_deref());
                    want(look.nameplate.as_ref().map(|(picture, _)| &**picture));
                    want(look.role_icon.as_deref());
                    want(look.tag.as_ref().and_then(|(_, badge)| badge.as_deref()));
                    want(look.status.emoji.as_deref());
                }
            }
        }
    }

    /// Asks for missing pictures after `list` was scrolled: only its rows
    /// are looked through, as a scroll brings no others into view. Every
    /// other list's were asked for when they changed ([`Self::ask`]), and
    /// looking through them all for each step of a scroll cost more than
    /// the step itself.
    pub fn ask_scrolled(&mut self, list: Scrolled) -> Task<Message> {
        if self.asking || !self.scrolled_lacks(list) {
            return Task::none();
        }
        self.ask_soon()
    }

    /// Whether a picture of `list`'s rows in view is neither here nor
    /// asked for, its moving one included, as in [`Self::wanted`].
    fn scrolled_lacks(&self, list: Scrolled) -> bool {
        let moving = self.moving_wanted();
        let lacks = |url: &str| self.client.app.lacks_picture(url);
        let mut found = false;
        let mut want = |url: Option<&str>| {
            let Some(url) = url.filter(|url| !found && !url.is_empty()) else {
                return;
            };
            found = lacks(url)
                || moving
                    .and_then(|cosmetics| looks::moving_face(url, cosmetics))
                    .is_some_and(|moving| lacks(&moving));
        };
        match list {
            Scrolled::Messages => self.row_pictures(&mut want),
            Scrolled::Sidebar => self.side_pictures(&mut want),
            Scrolled::Members => self.roster_pictures(&mut want),
            Scrolled::Forum => {
                for url in crate::forum::forum_pictures(self) {
                    want(Some(url));
                }
            }
            Scrolled::Audience => {
                let cosmetics = self.client.state().cosmetics;
                for person in crate::call::stage_channel::audience_near(self) {
                    want(person.avatar.as_deref());
                    want(cosmetics.decoration(person.decoration.as_deref()));
                }
            }
        }
        found
    }

    /// Asks for missing pictures in one batch 50 ms from now.
    pub fn ask(&mut self) -> Task<Message> {
        if self.asking || self.wanted().is_empty() {
            return Task::none();
        }
        self.ask_soon()
    }

    fn ask_soon(&mut self) -> Task<Message> {
        self.asking = true;
        after(timeline::ASK_EVERY, Message::AskPictures)
    }

    /// The batch fell due: asks for what the rows want now.
    pub fn ask_now(&mut self) -> Task<Message> {
        self.asking = false;
        let urls = self.wanted();
        self.client.want_pictures(urls);
        self.icons_ahead();
        self.effects_ahead();
        crate::rail::moving_ahead(self);
        self.sync()
    }

    /// The layers of the profile effects the cards shown wear, to the disk
    /// cache ahead, each once a session ([`crate::profile::Profiles::effect_layers_ahead`]).
    fn effects_ahead(&mut self) {
        let ahead: Vec<String> = self
            .profiles
            .effect_layers_ahead(self.client.state())
            .into_iter()
            .filter(|url| self.icons_ahead.insert(url.clone()))
            .collect();
        if !ahead.is_empty() {
            self.client
                .dispatch(backcord_core::application::Action::PrefetchPictures(ahead));
        }
    }

    /// View Icons: the large avatar and banner of each profile shown,
    /// downloaded ahead so they open at once.
    fn icons_ahead(&mut self) {
        if !self.layout.prefs.view_icons.unwrap_or(true) {
            return;
        }
        let mut held = Vec::new();
        for shown in [&self.profiles.shown, &self.profiles.panel]
            .into_iter()
            .flatten()
        {
            let profile = shown.look.profile();
            held.extend(profile.avatar.clone());
            held.extend(profile.banner.clone());
        }
        let ahead: Vec<String> =
            crate::icon_viewer::large_urls(held.iter().map(String::as_str), &self.layout.prefs)
                .into_iter()
                .filter(|url| self.icons_ahead.insert(url.clone()))
                .collect();
        if !ahead.is_empty() {
            self.client
                .dispatch(backcord_core::application::Action::PrefetchPictures(ahead));
        }
    }
}

thread_local! {
    /// The Discord call this window is in and whose, as last seen: on the
    /// window's thread, for [`keep_lost_call`], when the window is gone.
    static IN_CALL: std::cell::RefCell<Option<crate::layout::LastVoice>> =
        const { std::cell::RefCell::new(None) };
}

fn note_call(user: Option<&str>, voice: &backcord_core::voice::State) {
    use backcord_core::voice::Phase;
    let room = voice.room.as_deref().filter(|room| {
        !matches!(voice.phase, Phase::Disconnected | Phase::Leaving) && room.starts_with("discord:")
    });
    let now = user.zip(room);
    IN_CALL.with_borrow_mut(|kept| {
        if kept
            .as_ref()
            .map(|kept| (kept.user.as_str(), kept.room.as_str()))
            != now
        {
            *kept = now.map(|(user, room)| crate::layout::LastVoice {
                user: user.to_owned(),
                room: room.to_owned(),
            });
        }
    });
}

/// The Discord call this window is in and whose, as last seen.
pub(crate) fn discord_call() -> Option<crate::layout::LastVoice> {
    IN_CALL.with_borrow(Clone::clone)
}

/// The call going on as the graphics card was lost for good: this window's,
/// or one in a chat window, which ends with this BACKCORD.
fn take_lost_call() -> Option<crate::layout::LostCall> {
    let (call, window) = match IN_CALL.take() {
        Some(call) => (call, None),
        None => {
            let (window, call) = crate::chatwin::call_in_window()?;
            (call, Some(window))
        }
    };
    Some(crate::layout::LostCall {
        user: call.user,
        room: call.room,
        at: backcord_core::clock::now_ms(),
        window,
    })
}

/// Keeps the call going on for the next start, which joins it again: the
/// graphics card was lost for good, and BACKCORD starts again on the CPU.
pub(crate) fn keep_lost_call(root: &std::path::Path) {
    if let Some(lost) = take_lost_call() {
        crate::layout::store(root, "lost_call", lost);
    }
}

/// A chat window that lost the graphics card has the main window open it
/// again on the CPU, in its call. Whether that's seen to: the main window,
/// and one that can't tell it, start again by themselves.
pub(crate) fn hand_on_lost_call() -> bool {
    crate::chatwin::is_child() && crate::chatwin::hand_on_lost(take_lost_call())
}

/// How long after the graphics card was lost its call is joined again: a
/// start that takes longer, or comes later, leaves it.
const LOST_CALL_FOR_MS: u64 = 2 * 60 * 1000;

/// What to do now about a call the graphics card's loss ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LostNow {
    /// Discord isn't online yet, or doesn't list it yet.
    Waits,
    Joins,
    Over,
}

/// A DM's call is joined only while someone else is in it: joining an empty
/// one would ring them. One that rings here is for the person to answer.
fn lost_call_now(
    lost: &crate::layout::LostCall,
    state: &backcord_core::application::AppState,
    now: u64,
) -> LostNow {
    if state.voice.active() || now.saturating_sub(lost.at) > LOST_CALL_FOR_MS {
        return LostNow::Over;
    }
    let user = match state.discord_user.as_deref() {
        Some(user) if state.discord_online => user,
        _ => return LostNow::Waits,
    };
    if user != lost.user {
        return LostNow::Over;
    }
    let Some(room) = state.rooms.iter().find(|room| room.id == lost.room) else {
        return LostNow::Waits;
    };
    if room.incoming {
        return LostNow::Over;
    }
    let someone = room
        .people
        .iter()
        .any(|person| backcord_core::application::network_id(&person.id) != user);
    if state.can_join_voice(&lost.room) && (!room.direct || someone) {
        LostNow::Joins
    } else {
        LostNow::Waits
    }
}

/// What Rejoin Voice keeps as the voice channel changes: the one `here`, the
/// one kept before through a lost connection, none once it was left while
/// Discord is online.
fn voice_kept(
    here: Option<&str>,
    user: Option<&str>,
    online: bool,
    before: Option<&crate::layout::LastVoice>,
) -> Option<crate::layout::LastVoice> {
    match (here, user) {
        (Some(room), Some(user)) => Some(crate::layout::LastVoice {
            user: user.to_owned(),
            room: room.to_owned(),
        }),
        (None, _) if online => None,
        _ => before.cloned(),
    }
}

/// The voice channel Rejoin Voice joins again: the one kept, this account's,
/// once Discord is online with no call going (`ready`) and it's listed.
fn voice_to_rejoin(
    kept: Option<&crate::layout::LastVoice>,
    user: Option<&str>,
    ready: bool,
    listed: impl Fn(&str) -> bool,
) -> Option<String> {
    let kept = kept.filter(|kept| ready && user == Some(kept.user.as_str()))?;
    listed(&kept.room).then(|| kept.room.clone())
}

#[cfg(test)]
mod rejoin_voice_tests {
    use super::*;
    use crate::layout::LastVoice;

    fn kept(user: &str, room: &str) -> LastVoice {
        LastVoice {
            user: user.into(),
            room: room.into(),
        }
    }

    #[test]
    fn the_voice_channel_is_kept_until_left_while_online() {
        let lounge = kept("1", "discord:10:11");
        assert_eq!(
            voice_kept(Some("discord:10:11"), Some("1"), true, None),
            Some(lounge.clone())
        );
        // A lost connection keeps it, for the next start.
        assert_eq!(
            voice_kept(None, Some("1"), false, Some(&lounge)),
            Some(lounge.clone())
        );
        // Leaving it while online forgets it.
        assert_eq!(voice_kept(None, Some("1"), true, Some(&lounge)), None);
    }

    #[test]
    fn it_joins_again_only_this_accounts_channel_once_online_and_listed() {
        let lounge = kept("1", "discord:10:11");
        let listed = |id: &str| id == "discord:10:11";
        assert_eq!(
            voice_to_rejoin(Some(&lounge), Some("1"), true, listed),
            Some("discord:10:11".into())
        );
        assert_eq!(
            voice_to_rejoin(Some(&lounge), Some("1"), false, listed),
            None
        );
        assert_eq!(
            voice_to_rejoin(Some(&lounge), Some("2"), true, listed),
            None,
            "another account's"
        );
        assert_eq!(
            voice_to_rejoin(Some(&lounge), Some("1"), true, |_| false),
            None,
            "gone"
        );
        assert_eq!(voice_to_rejoin(None, Some("1"), true, listed), None);
    }

    /// A list that fits reports no scroll: one that was scrolled far down a
    /// longer list showed none of its rows.
    #[test]
    fn a_list_grown_short_still_builds_its_rows() {
        let scroll = super::Scroll {
            offset: 5000.0,
            height: 600.0,
        };
        assert_eq!(scroll.range(10, 44.0, 8.0), (0, 10));
        assert_eq!(scroll.range(1000, 44.0, 8.0).0, 106);
    }
}
