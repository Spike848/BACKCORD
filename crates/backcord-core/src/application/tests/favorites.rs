//! The Discord account's Favorites: channels and DMs added from their
//! menus, categories of them, and the Favorites as a place of their own.

use super::*;
use backcord_discord::service::{Conversation, Snapshot};

/// The test server, with a DM with Annie too.
fn with_dm() -> Application {
    let mut app = discord_server();
    let mut snapshot = Snapshot::clone(app.discord.as_ref().unwrap());
    snapshot.conversations = vec![Arc::new(Conversation {
        id: "30".into(),
        name: "Annie".into(),
        person: Some("2".into()),
        people: 2,
        ..Default::default()
    })];
    app.apply(discord_event(snapshot));
    app
}

/// What the Favorites hold, each by its id and the category it's in.
fn held(app: &Application) -> Vec<(String, Option<String>)> {
    app.state
        .favorites
        .iter()
        .map(|item| (item.id.clone(), item.parent.clone()))
        .collect()
}

fn sent(effects: &[Effect]) -> Option<&Vec<chat::Favorite>> {
    effects.iter().find_map(|effect| match effect {
        Effect::Backend(Command::Discord(DiscordCommand::SetFavorites(items))) => Some(items),
        _ => None,
    })
}

#[test]
fn favorites_are_added_put_in_categories_and_go_to_discord() {
    use MenuChoice::*;
    let mut app = with_dm();
    let (general, dm) = ("discord:10:11", "discord:@me:30");
    assert_eq!(app.state.favorite_choice(general), Some(AddToFavorites));
    assert_eq!(app.state.favorite_choice(dm), Some(AddToFavorites));
    let effects = app.dispatch(Action::Favorite(FavoriteChange::Add(general.into())));
    assert_eq!(
        sent(&effects).map(|items| items.len()),
        Some(1),
        "whole, by Discord's id"
    );
    assert_eq!(sent(&effects).unwrap()[0].id, "11");
    assert_eq!(
        app.state.favorite_choice(general),
        Some(RemoveFromFavorites)
    );
    assert!(
        app.dispatch(Action::Favorite(FavoriteChange::Add(general.into())))
            .is_empty(),
        "once"
    );
    app.dispatch(Action::Favorite(FavoriteChange::Add(dm.into())));

    // A category, with its own menu; the Favorites' own makes one.
    app.dispatch(Action::Favorite(FavoriteChange::NewCategory(
        "Games".into(),
    )));
    let category = app.state.favorites.last().unwrap().clone();
    assert!(category.category && category.name == "Games");
    let place = format!("{FAVORITE_CATEGORY}{}", category.id);
    assert_eq!(
        app.state.menu_choices(&place),
        [
            CreateFavoriteCategory,
            RenameFavoriteCategory,
            DeleteFavoriteCategory
        ]
    );
    assert_eq!(app.state.menu_choices(FAVORITES), [CreateFavoriteCategory]);

    // Moved into it, the DM; then #general before it.
    app.dispatch(Action::Favorite(FavoriteChange::Move {
        rooms: vec![dm.into()],
        category: Some(place.clone()),
        before: None,
    }));
    app.dispatch(Action::Favorite(FavoriteChange::Move {
        rooms: vec![general.into()],
        category: Some(place.clone()),
        before: Some(dm.into()),
    }));
    let inside = Some(category.id.clone());
    assert_eq!(
        held(&app),
        [
            (category.id, None),
            ("11".into(), inside.clone()),
            ("30".into(), inside),
        ]
    );

    app.dispatch(Action::Favorite(FavoriteChange::Toggle(place.clone())));
    app.dispatch(Action::Favorite(FavoriteChange::Rename {
        category: place.clone(),
        name: "  Friends  ".into(),
    }));
    let renamed = app.state.favorite_category(&place).unwrap();
    assert!(renamed.collapsed);
    assert_eq!(renamed.name, "Friends");

    // Deleted, it leaves what it held in no category.
    let effects = app.dispatch(Action::Favorite(FavoriteChange::Delete(place)));
    assert_eq!(sent(&effects).map(Vec::len), Some(2));
    assert_eq!(held(&app), [("11".into(), None), ("30".into(), None)]);
    app.dispatch(Action::Favorite(FavoriteChange::Remove(dm.into())));
    assert_eq!(held(&app), [("11".into(), None)]);
}

#[test]
fn a_new_category_left_unnamed_goes() {
    let mut app = with_dm();
    app.dispatch(Action::Favorite(FavoriteChange::NewCategory(String::new())));
    let place = format!("{FAVORITE_CATEGORY}{}", app.state.favorites[0].id);
    app.dispatch(Action::Favorite(FavoriteChange::Rename {
        category: place,
        name: " ".into(),
    }));
    assert!(app.state.favorites.is_empty());
}

#[test]
fn the_favorites_are_a_place_their_conversations_open_in() {
    let mut app = with_dm();
    let (general, memes, dm) = ("discord:10:11", "discord:10:13", "discord:@me:30");
    for room in [general, dm] {
        app.dispatch(Action::Favorite(FavoriteChange::Add(room.into())));
    }
    app.dispatch(Action::Navigate(Navigation::Favorites));
    let scoped: Vec<&str> = app
        .state
        .scoped_rooms()
        .map(|room| room.id.as_str())
        .collect();
    assert_eq!(scoped.len(), 2);
    assert!(scoped.contains(&general) && scoped.contains(&dm));
    assert!(app.state.selected.is_some(), "one of them shows");

    // One of them opens there; another channel goes to its server.
    app.dispatch(Action::Open(dm.into()));
    assert_eq!(app.state.navigation, Navigation::Favorites);
    assert_eq!(app.state.selected.as_deref(), Some(dm));
    // Taken out of them, the one open gives way to another.
    app.dispatch(Action::Favorite(FavoriteChange::Remove(dm.into())));
    assert_eq!(app.state.selected.as_deref(), Some(general));
    app.dispatch(Action::Open(memes.into()));
    assert_eq!(
        app.state.navigation,
        Navigation::Server("discord:10".into())
    );
}

#[test]
fn the_favorites_discord_keeps_show() {
    use backcord_discord::favorites::{Favorite, Favorites};
    let mut app = with_dm();
    let mut snapshot = Snapshot::clone(app.discord.as_ref().unwrap());
    snapshot.favorites = Arc::new(Favorites {
        items: vec![
            Favorite {
                id: "9".into(),
                category: true,
                nickname: "Games".into(),
                ..Favorite::default()
            },
            Favorite {
                id: "11".into(),
                parent: Some("9".into()),
                ..Favorite::default()
            },
        ],
        rest: Vec::new(),
    });
    app.apply(discord_event(snapshot));
    assert_eq!(
        held(&app),
        [("9".into(), None), ("11".into(), Some("9".into()))]
    );
    assert!(app.state.is_favorite("discord:10:11"));
    assert_eq!(
        app.state
            .favorite_category(&format!("{FAVORITE_CATEGORY}9"))
            .map(|category| category.name.as_str()),
        Some("Games")
    );
}

/// A nickname is the Favorites' alone: offered there, kept by Discord with
/// them, and taken off by leaving it empty.
#[test]
fn a_favorite_takes_a_nickname_there_alone() {
    let mut app = with_dm();
    let general = "discord:10:11";
    let named = |app: &Application| app.state.favorite(general).map(|item| item.name.clone());
    let nickname = |app: &mut Application, name: &str| {
        app.dispatch(Action::Favorite(FavoriteChange::Nickname {
            room: general.into(),
            name: name.into(),
        }))
    };
    assert!(nickname(&mut app, "Base").is_empty(), "not one of them");
    app.dispatch(Action::Favorite(FavoriteChange::Add(general.into())));
    assert!(!app.state.may_nickname_favorite(general), "outside them");
    app.dispatch(Action::Navigate(Navigation::Favorites));
    assert!(app.state.may_nickname_favorite(general));
    assert!(!app.state.may_nickname_favorite("discord:@me:30"));

    let effects = nickname(&mut app, "  Base  ");
    assert_eq!(sent(&effects).unwrap()[0].name, "Base");
    assert_eq!(named(&app).as_deref(), Some("Base"));
    assert!(nickname(&mut app, "Base").is_empty(), "the same again");
    nickname(&mut app, &"a".repeat(150));
    assert_eq!(named(&app).unwrap().len(), FAVORITE_CATEGORY_NAME);
    let effects = nickname(&mut app, " ");
    assert_eq!(sent(&effects).unwrap()[0].name, "");
}
