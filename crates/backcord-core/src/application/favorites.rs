//! The Discord account's Favorites, as Discord's Favorites server lists
//! them: channels, threads and DMs from any server, each added from its
//! menu, and categories of the account's own they sit in, which fold, are
//! renamed and deleted. Discord keeps them in the account's settings, so
//! they're the same wherever it signs in; a change shows at once and goes
//! to Discord whole (`DiscordCommand::SetFavorites`). The rail's
//! Favorites opens them as a place of their own
//! (`Navigation::Favorites`), where a conversation opens without leaving
//! them.

use super::*;
use crate::chat::Favorite;

/// The place id of the Favorites themselves, whose menu (the rail's star,
/// the header) makes a category.
pub const FAVORITES: &str = "favorites";
/// The start of a Favorites category's place id, before Discord's id.
pub const FAVORITE_CATEGORY: &str = "favorites-category:";
/// The longest name a category takes, or a conversation is given, in
/// characters.
pub const FAVORITE_CATEGORY_NAME: usize = 100;

/// A change to the Favorites.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FavoriteChange {
    /// A conversation added, by room id, last of those in no category.
    Add(String),
    Remove(String),
    /// A conversation, by room id, named so among the Favorites alone; with
    /// no name, by its own again.
    Nickname {
        room: String,
        name: String,
    },
    /// A new category, named, last.
    NewCategory(String),
    /// A category, by its place id, named; a new one given no name goes.
    Rename {
        category: String,
        name: String,
    },
    /// A category goes; what it held stays, in no category.
    Delete(String),
    /// A category folds, or opens.
    Toggle(String),
    /// Conversations, by room id, moved into a category (by its place id)
    /// or out of any, before another conversation or last.
    Move {
        rooms: Vec<String>,
        category: Option<String>,
        before: Option<String>,
    },
}

impl AppState {
    /// A conversation's entry among the Favorites, by its room id.
    pub fn favorite(&self, room: &str) -> Option<&Favorite> {
        let id = network_id(room);
        self.favorites
            .iter()
            .find(|favorite| !favorite.category && favorite.id == id)
    }

    /// A category of the Favorites, by its place id.
    pub fn favorite_category(&self, id: &str) -> Option<&Favorite> {
        let id = id.strip_prefix(FAVORITE_CATEGORY)?;
        self.favorites
            .iter()
            .find(|favorite| favorite.category && favorite.id == id)
    }

    /// Whether the Favorites list a conversation.
    pub fn is_favorite(&self, room: &str) -> bool {
        self.favorite(room).is_some()
    }

    /// The Discord ids of the conversations the Favorites list.
    pub fn favorite_ids(&self) -> HashSet<&str> {
        self.favorites
            .iter()
            .filter(|favorite| !favorite.category)
            .map(|favorite| favorite.id.as_str())
            .collect()
    }

    /// What a conversation's menu offers of the Favorites: adding it, or
    /// taking it out. A listed Discord channel, thread or DM may be in
    /// them; a message request may not.
    pub fn favorite_choice(&self, room: &str) -> Option<MenuChoice> {
        if self.preview || !self.favoritable(room) {
            return None;
        }
        Some(if self.is_favorite(room) {
            MenuChoice::RemoveFromFavorites
        } else {
            MenuChoice::AddToFavorites
        })
    }

    /// Whether a conversation's menu offers it a nickname: in the Favorites,
    /// for one of them, as it shows nowhere else.
    pub fn may_nickname_favorite(&self, room: &str) -> bool {
        !self.preview && self.navigation == Navigation::Favorites && self.is_favorite(room)
    }

    fn favoritable(&self, room: &str) -> bool {
        self.rooms.iter().any(|listed| {
            listed.id == room && listed.network == Network::Discord && !listed.request
        })
    }

    /// The menu of the Favorites themselves, or of one of their categories.
    pub(super) fn favorites_choices(&self, id: &str) -> Vec<MenuChoice> {
        if self.preview {
            return vec![];
        }
        if id == FAVORITES {
            vec![MenuChoice::CreateFavoriteCategory]
        } else {
            vec![
                MenuChoice::CreateFavoriteCategory,
                MenuChoice::RenameFavoriteCategory,
                MenuChoice::DeleteFavoriteCategory,
            ]
        }
    }

    /// A Discord id for a new category, as Discord makes its ids: the time,
    /// then bits that tell apart ids made in the same millisecond.
    fn new_favorite_id(&self) -> String {
        const DISCORD_EPOCH: u64 = 1_420_070_400_000;
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.subsec_nanos());
        let mut id = crate::clock::now_ms().saturating_sub(DISCORD_EPOCH) << 22
            | u64::from(nanos & 0x3f_ffff);
        while self
            .favorites
            .iter()
            .any(|favorite| favorite.id == id.to_string())
        {
            id += 1;
        }
        id.to_string()
    }
}

impl Application {
    pub(super) fn change_favorites(&mut self, change: FavoriteChange) -> Vec<Effect> {
        let state = &self.state;
        let mut items = state.favorites.clone();
        let category = |id: &str| {
            state
                .favorite_category(id)
                .map(|category| category.id.clone())
        };
        match change {
            FavoriteChange::Add(room) => {
                if !state.favoritable(&room) || state.is_favorite(&room) {
                    return vec![];
                }
                items.push(Favorite {
                    id: network_id(&room).to_owned(),
                    ..Favorite::default()
                });
            }
            FavoriteChange::Remove(room) => {
                let id = network_id(&room);
                items.retain(|item| item.category || item.id != id);
            }
            FavoriteChange::Nickname { room, name } => {
                let id = network_id(&room);
                if let Some(item) = items
                    .iter_mut()
                    .find(|item| !item.category && item.id == id)
                {
                    item.name = name.trim().chars().take(FAVORITE_CATEGORY_NAME).collect();
                }
            }
            FavoriteChange::NewCategory(name) => items.push(Favorite {
                id: state.new_favorite_id(),
                category: true,
                name: name.trim().chars().take(FAVORITE_CATEGORY_NAME).collect(),
                ..Favorite::default()
            }),
            FavoriteChange::Rename { category: id, name } => {
                let Some(id) = category(&id) else {
                    return vec![];
                };
                let name: String = name.trim().chars().take(FAVORITE_CATEGORY_NAME).collect();
                let Some(at) = items.iter().position(|item| item.category && item.id == id) else {
                    return vec![];
                };
                if !name.is_empty() {
                    items[at].name = name;
                } else if items[at].name.is_empty() {
                    // Made and left unnamed: it goes.
                    items.remove(at);
                }
            }
            FavoriteChange::Delete(id) => {
                let Some(id) = category(&id) else {
                    return vec![];
                };
                items.retain(|item| item.id != id);
                for item in &mut items {
                    item.parent.take_if(|parent| *parent == id);
                }
            }
            FavoriteChange::Toggle(id) => {
                let Some(id) = category(&id) else {
                    return vec![];
                };
                for item in items
                    .iter_mut()
                    .filter(|item| item.category && item.id == id)
                {
                    item.collapsed = !item.collapsed;
                }
            }
            FavoriteChange::Move {
                rooms,
                category: into,
                before,
            } => {
                let into = match into {
                    Some(id) => match category(&id) {
                        Some(id) => Some(id),
                        None => return vec![],
                    },
                    None => None,
                };
                let before = before.map(|room| network_id(&room).to_owned());
                let mut moved = Vec::new();
                for room in &rooms {
                    let id = network_id(room);
                    if before.as_deref() == Some(id) {
                        continue;
                    }
                    if let Some(at) = items
                        .iter()
                        .position(|item| !item.category && item.id == id)
                    {
                        let mut item = items.remove(at);
                        item.parent.clone_from(&into);
                        moved.push(item);
                    }
                }
                let at = before
                    .and_then(|before| {
                        items
                            .iter()
                            .position(|item| !item.category && item.id == before)
                    })
                    .unwrap_or(items.len());
                items.splice(at..at, moved);
            }
        }
        if items == self.state.favorites {
            return vec![];
        }
        self.state.favorites = items;
        self.state.list_changes = self.state.list_changes.wrapping_add(1);
        let mut effects = Vec::new();
        if !self.state.preview && self.state.discord_user.is_some() {
            effects.push(Effect::Backend(Command::Discord(
                DiscordCommand::SetFavorites(self.state.favorites.clone()),
            )));
        }
        effects.extend(self.leave_unfavorited());
        effects
    }

    /// In the Favorites, a conversation taken out of them gives way to
    /// another of them.
    pub(super) fn leave_unfavorited(&mut self) -> Vec<Effect> {
        let state = &self.state;
        if state.navigation != Navigation::Favorites
            || state
                .selected
                .as_deref()
                .is_none_or(|room| state.is_favorite(room))
        {
            return vec![];
        }
        self.restore_selection()
    }
}
