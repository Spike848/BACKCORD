//! What the rail and the sidebar were made from last, so that a change in
//! one channel makes again only what shows it: an unread message in a
//! server not on screen leaves the sidebar as it is, and one more in a
//! channel already unread leaves the rail. And what the title, the tray
//! and the taskbar count over every room, counted once per change.

use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap},
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
};

use backcord_core::{
    application::{AppState, Cosmetics, ListedCategory, Navigation, network_id},
    chat::{ChatRoom, ChatServer},
};

use crate::{rail::Local, sidebar::Extras, view_extras::MutedBadges};

/// Which list of rooms something was made from: the core's count of its
/// changes, and where the list is and how long.
pub type RoomsKey = (u64, usize, usize);

/// The rooms listed now, as a [`RoomsKey`].
pub fn rooms_key(state: &AppState) -> RoomsKey {
    (
        state.list_changes,
        state.rooms.as_ptr().addr(),
        state.rooms.len(),
    )
}

/// What the window counts over every room.
#[derive(Clone, Default)]
pub struct Totals {
    /// Every conversation's mentions, for the window's title.
    pub mentions: u64,
    /// The taskbar's number: mentions, and unread DMs that aren't muted.
    pub badge: u64,
    /// A mention, or an unread DM that isn't muted: the tray's dot.
    pub marked: bool,
    /// The voice channels with a status or an Activity, whose pictures
    /// show in the lists.
    pub voiced: Arc<[Arc<ChatRoom>]>,
}

impl Totals {
    fn of(state: &AppState) -> Self {
        let (mut mentions, mut badge, mut marked) = (0, 0, false);
        let mut voiced = Vec::new();
        for room in &state.rooms {
            let loud = room.direct && !room.muted;
            mentions += room.mentions;
            badge += if loud {
                room.mentions.max(room.unread)
            } else {
                room.mentions
            };
            marked |= room.mentions > 0 || (loud && room.unread > 0);
            if room.voice_status.is_some() || !room.voice_activities.is_empty() {
                voiced.push(Arc::clone(room));
            }
        }
        Self {
            mentions,
            badge,
            marked,
            voiced: voiced.into(),
        }
    }
}

/// What the lists were made from last.
#[derive(Default)]
pub struct ListsSeen {
    /// Everything they're made from but the rooms and servers
    /// ([`crate::sync::lists_rest`]).
    pub rest: Option<u64>,
    pub rail: Option<RailSeen>,
    pub side: Option<SideSeen>,
    totals: RefCell<Option<(RoomsKey, Totals)>>,
    /// How many times the rail and the sidebar were made.
    #[cfg(test)]
    pub made: (u32, u32),
}

impl ListsSeen {
    /// The counts over every room, counted again once the rooms change.
    pub fn totals(&self, state: &AppState) -> Totals {
        let key = rooms_key(state);
        let mut kept = self.totals.borrow_mut();
        match &*kept {
            Some((made_for, totals)) if *made_for == key => totals.clone(),
            _ => {
                let totals = Totals::of(state);
                *kept = Some((key, totals.clone()));
                totals
            }
        }
    }
}

/// Whether two lists hold the very same rooms or servers. Each holds what
/// it lists, so an address stays its own.
fn same_list<T>(one: &[Arc<T>], other: &[Arc<T>]) -> bool {
    one.len() == other.len() && one.iter().zip(other).all(|(a, b)| Arc::ptr_eq(a, b))
}

/// What the rail shows of the rooms and servers.
pub struct RailSeen {
    /// The unread rooms' marks, and the window's own choices.
    key: u64,
    muted: MutedBadges,
    /// The rooms with people in them, for the voice cards and speakers.
    people: Vec<Arc<ChatRoom>>,
    servers: Vec<Arc<ChatServer>>,
}

impl RailSeen {
    pub fn of(state: &AppState, local: &Local<'_>) -> Self {
        let mut hasher = DefaultHasher::new();
        let mut people = Vec::new();
        for room in &state.rooms {
            if !room.people.is_empty() {
                people.push(Arc::clone(room));
            }
            // A read room marks nothing.
            if room.unread == 0 && room.mentions == 0 {
                continue;
            }
            (
                &room.id,
                room.mentions,
                room.unread > 0,
                room.muted,
                room.unlisted,
                room.voice,
                room.direct,
            )
                .hash(&mut hasher);
            // An unread DM has a tile of its own, with its count.
            if room.direct {
                (
                    room.unread,
                    room.request,
                    &room.name,
                    &room.category,
                    &room.avatar,
                )
                    .hash(&mut hasher);
            }
        }
        for favorite in &state.favorites {
            (&favorite.id, favorite.category).hash(&mut hasher);
        }
        state.discord_ignored.hash(&mut hasher);
        (
            state.quests.open,
            state.explore.is_some(),
            state.voice.active(),
            state.voice.sharing.is_some(),
            backcord_core::botlogin::active(),
            local.open_folders,
            local.hidden,
            local.pinned,
            local.hidden_folder,
        )
            .hash(&mut hasher);
        Self {
            key: hasher.finish(),
            muted: local.muted,
            people,
            servers: state.servers.clone(),
        }
    }

    /// Whether the rail made from `other` would come out the same.
    pub fn same(&self, other: &Self) -> bool {
        self.key == other.key
            && self.muted == other.muted
            && same_list(&self.people, &other.people)
            && same_list(&self.servers, &other.servers)
    }
}

/// What the sidebar shows, of the rooms listed in it and beside them.
pub struct SideSeen {
    key: u64,
    dark: bool,
    extras: Extras,
    cosmetics: Cosmetics,
    categories: Vec<ListedCategory>,
    rooms: Vec<Arc<ChatRoom>>,
    server: Option<Arc<ChatServer>>,
}

impl SideSeen {
    /// None where the rows show what nothing here tells of, so they're made
    /// each time: DMs, in the Favorites too, with Last Online or Streaks.
    pub fn of(
        state: &AppState,
        categories: &[ListedCategory],
        collapsed: &HashMap<String, BTreeSet<String>>,
        filter: &str,
        dark: bool,
        sets_status: Option<&str>,
        extras: Extras,
    ) -> Option<Self> {
        let mut hasher = DefaultHasher::new();
        let server = match &state.navigation {
            Navigation::DirectMessages | Navigation::Favorites => {
                if extras.last_online || backcord_core::backcord_discord::people_plus::streaks_on()
                {
                    return None;
                }
                state.pinned.hash(&mut hasher);
                for folder in &state.dm_folders {
                    (&folder.id, &folder.name, &folder.rooms, folder.collapsed).hash(&mut hasher);
                }
                crate::settings::call_rules_page::fake_requests().hash(&mut hasher);
                // Where the DMs' people are in voice, in no order.
                let mut spots = 0_u64;
                for spot in crate::people::voice_spots(state) {
                    let mut hasher = DefaultHasher::new();
                    spot.hash(&mut hasher);
                    spots = spots.wrapping_add(hasher.finish());
                }
                spots.hash(&mut hasher);
                if state.navigation == Navigation::Favorites {
                    favorites(state, &mut hasher);
                }
                None
            }
            Navigation::Server(id) => {
                collapsed.get(id).hash(&mut hasher);
                let open = |server: &&Arc<ChatServer>| server.id == *id;
                state.servers.iter().find(open).cloned()
            }
        };
        (
            filter,
            sets_status,
            state.browse.is_some(),
            state.boosts_page.is_some(),
            state.discord_linked,
            state.hide_nameplates,
            state.voice.active(),
            backcord_core::botlogin::active(),
        )
            .hash(&mut hasher);
        Some(Self {
            key: hasher.finish(),
            dark,
            extras,
            cosmetics: state.cosmetics,
            categories: categories.to_vec(),
            rooms: state.scoped_room_arcs().cloned().collect(),
            server,
        })
    }

    /// Whether the rows made from `other` would come out the same.
    pub fn same(&self, other: &Self) -> bool {
        self.key == other.key
            && self.dark == other.dark
            && self.extras == other.extras
            && self.cosmetics == other.cosmetics
            && self.categories == other.categories
            && same_list(&self.rooms, &other.rooms)
            && match (&self.server, &other.server) {
                (Some(one), Some(other)) => Arc::ptr_eq(one, other),
                (None, None) => true,
                _ => false,
            }
    }
}

/// What the Favorites' rows show beside their rooms: how they're named,
/// ordered and folded, and the unread posts of the forums among them,
/// which aren't listed themselves. A category being made shows too, and
/// whoever starts or ends that has the lists made whole.
fn favorites(state: &AppState, hasher: &mut DefaultHasher) {
    for favorite in &state.favorites {
        (
            &favorite.id,
            favorite.category,
            &favorite.name,
            &favorite.parent,
            favorite.collapsed,
        )
            .hash(hasher);
    }
    let listed = state.favorite_ids();
    for room in &state.rooms {
        if let Some(parent) = room.parent.as_deref()
            && (room.unread > 0 || room.mentions > 0)
            && listed.contains(network_id(parent))
        {
            (parent, room.unread > 0, room.mentions).hash(hasher);
        }
    }
}
