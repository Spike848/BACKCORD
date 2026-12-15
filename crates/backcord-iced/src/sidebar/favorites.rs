//! The Favorites in the sidebar, as Discord's Favorites server lists them:
//! the channels, threads and DMs in no category first, then each category's
//! heading and what it holds, each row with its unread mark and mentions as
//! anywhere else. A category's heading folds and opens it, is renamed in
//! place and opens its menu, as a DM folder's (`folders.rs`); one made
//! from a menu is named in place before it's kept. Conversations dragged
//! (`arrange.rs`) onto a heading go into its category, last; onto another
//! conversation, before it, in its category. The core keeps them, and
//! Discord with it (`favorites.rs` there).

use std::collections::HashMap;

use backcord_core::{
    application::{
        Action, AppState, FAVORITE_CATEGORY, FavoriteChange, MenuChoice, Navigation, network_id,
    },
    chat::{ChatRoom, Favorite},
};
use iced::{Task, widget::operation};

use crate::{
    app::{App, Message, NOBODY},
    arrange::DmTarget,
    controls::count_badge,
};

use super::{
    Event, SideRow,
    folders::RENAME,
    rows::{Made, room_row},
};

/// The heading of a category being made, while it's named.
pub const NEW_CATEGORY: &str = "favorites-category:new";

/// The Favorites' rows, from the core's state: those in no category, then
/// each category's heading and what it holds, a folded one showing only
/// the conversation open; with `new_category`, the heading of one being
/// named, last. `filter` keeps the conversations whose names hold it.
pub fn rows(
    state: &AppState,
    filter: &str,
    dark: bool,
    sets_status: Option<&str>,
    new_category: bool,
    extras: super::rows::Extras,
) -> Vec<SideRow> {
    let query = filter.to_lowercase();
    let rooms: HashMap<&str, &ChatRoom> = state
        .scoped_rooms()
        .map(|room| (network_id(&room.id), room))
        .collect();
    // A forum's unread posts and their mentions, as its row counts them.
    let mut posts: HashMap<&str, (u64, u64)> = HashMap::new();
    for room in &state.rooms {
        if let Some(parent) = room.parent.as_deref()
            && (room.unread > 0 || room.mentions > 0)
            && rooms.contains_key(network_id(parent))
        {
            let (unread, mentions) = posts.entry(parent).or_default();
            *unread += u64::from(room.unread > 0);
            *mentions += room.mentions;
        }
    }
    let spots = crate::people::voice_spots(state);
    let made = Made {
        dark,
        spots: &spots,
        posts: &posts,
        sets_status,
        extras,
        server_muted: false,
    };
    let categories: Vec<&Favorite> = state
        .favorites
        .iter()
        .filter(|item| item.category)
        .collect();
    let in_category = |item: &Favorite| {
        item.parent
            .as_deref()
            .is_some_and(|parent| categories.iter().any(|category| category.id == parent))
    };
    // A conversation's row, named as the Favorites name it, if they do.
    let row_of = |item: &Favorite| {
        let room = rooms.get(item.id.as_str())?;
        let mut row = room_row(state, room, &made);
        if !item.name.is_empty() {
            row.name.clone_from(&item.name);
        }
        if !query.is_empty() {
            let name = backcord_core::name_search::fold(&row.name);
            if !backcord_core::name_search::holds(&name, &backcord_core::name_search::fold(filter))
            {
                return None;
            }
        }
        row.folder = item
            .parent
            .as_deref()
            .filter(|_| in_category(item))
            .map(|id| format!("{FAVORITE_CATEGORY}{id}"));
        // Away from its channel, a thread's row is a row of its own.
        row.thread = false;
        Some((row, room.mentions))
    };
    let mut listed = Vec::new();
    for item in state
        .favorites
        .iter()
        .filter(|item| !item.category && !in_category(item))
    {
        if let Some((row, _)) = row_of(item) {
            listed.push(SideRow::Room(Box::new(row)));
        }
    }
    for category in &categories {
        let held: Vec<_> = state
            .favorites
            .iter()
            .filter(|item| !item.category && item.parent.as_deref() == Some(&category.id))
            .filter_map(row_of)
            .collect();
        if !query.is_empty() && held.is_empty() {
            continue;
        }
        listed.push(SideRow::DmFolder {
            id: format!("{FAVORITE_CATEGORY}{}", category.id),
            name: category.name.clone(),
            count: held.len(),
            collapsed: category.collapsed,
            unread: held.iter().any(|(row, _)| row.unread),
            badge: count_badge(held.iter().map(|(_, mentions)| mentions).sum()),
        });
        listed.extend(
            held.into_iter()
                .filter(|(row, _)| !category.collapsed || row.selected)
                .map(|(row, _)| SideRow::Room(Box::new(row))),
        );
    }
    if new_category {
        listed.push(SideRow::DmFolder {
            id: NEW_CATEGORY.to_owned(),
            name: String::new(),
            count: 0,
            collapsed: false,
            unread: false,
            badge: String::new(),
        });
    }
    if listed.is_empty() {
        listed.push(SideRow::Empty(if query.is_empty() {
            backcord_iced_kit::i18n::tr(
                "Right-click any channel or DM and add to your Favorites for quick access.",
            )
        } else {
            backcord_iced_kit::i18n::tr("No matching conversations.")
        }));
    }
    listed
}

/// Whether a heading's id is a Favorites category's, or one being made.
pub fn is_category(id: &str) -> bool {
    id.starts_with(FAVORITE_CATEGORY)
}

/// What's done to the Favorites' categories from the sidebar: one folded
/// or opened, or its name kept, which makes one being made; nothing for a
/// DM folder's.
pub fn update(app: &mut App, event: &Event) -> Option<Task<Message>> {
    match event {
        Event::ToggleFolder(id) if is_category(id) => {
            app.client
                .dispatch(Action::Favorite(FavoriteChange::Toggle(id.clone())));
            Some(app.sync())
        }
        Event::FolderRenamed
            if app
                .sidebar
                .renaming
                .as_ref()
                .is_some_and(|(id, _)| is_category(id)) =>
        {
            let (category, name) = app.sidebar.renaming.take()?;
            let change = if category == NEW_CATEGORY {
                (!name.trim().is_empty()).then_some(FavoriteChange::NewCategory(name))
            } else {
                Some(FavoriteChange::Rename { category, name })
            };
            if let Some(change) = change {
                app.client.dispatch(Action::Favorite(change));
            }
            app.lists_shown = None;
            Some(Task::batch([app.sync(), operation::focus(NOBODY)]))
        }
        _ => None,
    }
}

/// What conversations dragged in the Favorites onto `target` become: onto
/// a category's heading, last in it; onto another conversation, before
/// it, in its category or in none.
pub fn drop_rooms(app: &mut App, rooms: Vec<String>, target: DmTarget) -> Task<Message> {
    let state = app.client.state();
    let (category, before) = match target {
        DmTarget::Folder(category) if category == NEW_CATEGORY => return Task::none(),
        DmTarget::Folder(category) => (Some(category), None),
        DmTarget::Room(onto) if rooms.contains(&onto) => return Task::none(),
        DmTarget::Room(onto) => (
            state
                .favorite(&onto)
                .and_then(|item| item.parent.as_deref())
                .map(|parent| format!("{FAVORITE_CATEGORY}{parent}"))
                .filter(|category| state.favorite_category(category).is_some()),
            Some(onto),
        ),
        DmTarget::Loose => (None, None),
    };
    app.client.dispatch(Action::Favorite(FavoriteChange::Move {
        rooms,
        category,
        before,
    }));
    app.sync()
}

/// A menu's row about the Favorites: a conversation added or taken out, a
/// category made or renamed in place, or deleted.
pub fn choose(app: &mut App, place: String, choice: MenuChoice) -> Task<Message> {
    let change = match choice {
        MenuChoice::AddToFavorites => FavoriteChange::Add(place),
        MenuChoice::RemoveFromFavorites => FavoriteChange::Remove(place),
        MenuChoice::DeleteFavoriteCategory => FavoriteChange::Delete(place),
        MenuChoice::RenameFavoriteCategory | MenuChoice::CreateFavoriteCategory => {
            let mut went = Task::none();
            let renaming = if choice == MenuChoice::CreateFavoriteCategory {
                // Named in the Favorites, where it shows: taken in first,
                // as going to another list lets go of a name being written.
                app.client.dispatch(Action::Navigate(Navigation::Favorites));
                went = app.sync();
                (NEW_CATEGORY.to_owned(), String::new())
            } else {
                let name = app
                    .client
                    .state()
                    .favorite_category(&place)
                    .map(|category| category.name.clone())
                    .unwrap_or_default();
                (place, name)
            };
            app.sidebar.renaming = Some(renaming);
            app.lists_shown = None;
            return Task::batch([went, app.sync(), operation::focus(RENAME)]);
        }
        _ => return Task::none(),
    };
    app.client.dispatch(Action::Favorite(change));
    app.sync()
}
