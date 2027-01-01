//! The emoji, GIF and sticker pickers.

use super::*;

#[test]
#[cfg(feature = "discord")]
fn the_picker_finds_every_emoji_by_id_and_says_which_it_may_use() {
    use backcord_discord::{
        ready::{Emoji, Server},
        service::{Snapshot, Status},
    };
    let mut app = connected();
    let emoji = |id: &str, name: &str, animated| Emoji {
        id: id.into(),
        name: name.into(),
        animated,
        available: true,
    };
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        servers: vec![MarkedServer::from(Server {
            id: "10".into(),
            name: "Elsewhere".into(),
            emojis: vec![emoji("5", "talk", false), emoji("6", "party", true)].into(),
            ..Default::default()
        })],
        ..Default::default()
    }));
    // Without Nitro, another server's emoji are found, locked.
    let found = app.emoji_by_id(&["6", "7"].into_iter().collect());
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].text, ":party:");
    assert!(found[0].animated && !found[0].usable);
    assert!(found[0].picture.contains("/emojis/6"));
}

#[test]
#[cfg(feature = "discord")]
fn an_emoji_names_the_server_that_lists_it() {
    use backcord_discord::ready::{Emoji, Server};
    use backcord_discord::service::{Snapshot, Status};
    let mut app = connected();
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        servers: vec![marked(
            Server {
                id: "10".into(),
                name: "Test".into(),
                emojis: Arc::new(vec![Emoji {
                    id: "77".into(),
                    name: "gg".into(),
                    animated: false,
                    available: true,
                }]),
                ..Default::default()
            },
            &[],
        )],
        ..Default::default()
    }));
    // The server's id as the rail and navigation name it, not Discord's own.
    let server = app.emoji_server("77").expect("the server that lists it");
    assert_eq!(server, "discord:10");
    assert!(app.state.servers.iter().any(|listed| listed.id == server));
    assert_eq!(app.emoji_server("78"), None, "no server lists it");
}

#[cfg(feature = "discord")]
#[test]
fn a_start_asks_for_the_gif_pickers_home_and_favourites_once() {
    let asks = |effects: &[Effect]| {
        effects
            .iter()
            .filter(|effect| {
                matches!(
                    effect,
                    Effect::Backend(Command::Discord(
                        DiscordCommand::GifCategories | DiscordCommand::FavoriteGifs
                    ))
                )
            })
            .count()
    };
    let snapshot = || discord_event(backcord_discord::service::Snapshot::default());
    let mut app = Application::default();
    assert_eq!(asks(&app.apply(snapshot())), 2);
    // Discord failing doesn't make every later snapshot ask again; opening the
    // picker does.
    app.apply(Event::GifCategories {
        provider: None,
        result: Err("down".into()),
    });
    app.apply(Event::FavoriteGifs(Err("down".into())));
    assert_eq!(asks(&app.apply(snapshot())), 0);
}

/// GIF Provider: what one answered isn't shown as another's.
#[cfg(feature = "test-fixtures")]
#[test]
fn another_gif_provider_is_asked_again() {
    use crate::chat::{Gif, GifCategory};
    use crate::image_extras::{GifProvider, set_gif_provider};
    let mut app = Application::default();
    app.state.gifs.open = true;
    app.dispatch(Action::ShowGifs(GifView::Trending));
    app.apply(Event::Gifs {
        provider: None,
        query: None,
        result: Ok(vec![Gif::default()]),
    });
    app.apply(Event::GifCategories {
        provider: None,
        result: Ok((
            vec![GifCategory {
                name: "happy".into(),
                src: String::new(),
            }],
            None,
        )),
    });
    assert!(app.dispatch(Action::ShowGifs(GifView::Trending)).is_empty());
    set_gif_provider(Some((GifProvider::Tenor, "key".into())));
    let asked = app.dispatch(Action::ShowGifs(GifView::Trending));
    set_gif_provider(None);
    assert!(matches!(
        asked.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Gifs(
            None
        )))]
    ));
    assert!(app.state.gifs.results.is_empty() && app.state.gifs.categories.is_empty());
}

/// An answer of the GIF provider left, coming after the new one was asked
/// the same, isn't taken for its own.
#[cfg(feature = "test-fixtures")]
#[test]
fn a_late_answer_of_the_gif_provider_left_is_dropped() {
    use crate::chat::{Gif, GifCategory};
    use crate::image_extras::{GifProvider, set_gif_provider};
    let mut app = Application::default();
    app.state.gifs.open = true;
    let ask = |app: &mut Application| {
        app.dispatch(Action::ShowGifs(GifView::Home));
        app.dispatch(Action::SearchGifs("cat".into()));
        assert!(app.state.gifs.home_loading && app.state.gifs.loading);
    };
    ask(&mut app);
    set_gif_provider(Some((GifProvider::Tenor, "key".into())));
    ask(&mut app);
    set_gif_provider(None);
    let answer = |app: &mut Application, provider| {
        app.apply(Event::GifCategories {
            provider,
            result: Ok((
                vec![GifCategory {
                    name: "happy".into(),
                    src: String::new(),
                }],
                None,
            )),
        });
        app.apply(Event::Gifs {
            provider,
            query: Some("cat".into()),
            result: Ok(vec![Gif::default()]),
        });
        app.apply(Event::GifSuggestions {
            provider,
            query: "cat".into(),
            terms: vec!["kitten".into()],
        });
        let picker = &app.state.gifs;
        (
            [picker.home_loading, picker.loading],
            [
                picker.categories.len(),
                picker.results.len(),
                picker.suggestions.len(),
            ],
        )
    };
    let waits = ([true, true], [0, 0, 0]);
    assert_eq!(answer(&mut app, None), waits, "Discord's, late");
    assert_eq!(answer(&mut app, Some(GifProvider::Giphy)), waits);
    let came = ([false, false], [1, 1, 1]);
    assert_eq!(answer(&mut app, Some(GifProvider::Tenor)), came);
    // Nor does a late one replace what the new one said.
    app.apply(Event::Gifs {
        provider: None,
        query: Some("cat".into()),
        result: Err("down".into()),
    });
    assert!(app.state.gifs.error.is_none() && app.state.gifs.results.len() == 1);
}

#[test]
fn discords_list_of_favourite_gifs_is_what_is_fetched_ahead() {
    use crate::chat::{FavoriteGif, Gif};
    let mut app = Application::default();
    let gif = |name: &str, src: &str| Gif {
        url: format!("https://klipy.com/gifs/{name}"),
        src: src.into(),
        ..Default::default()
    };
    let favorite = |name: &str, src: &str| FavoriteGif::of(&gif(name, src), &[]);
    // The list kept on disk may be out of date, and fetches nothing.
    let kept = app.apply(Event::KeptFavoriteGifs(vec![favorite("old", "old.webp")]));
    assert!(kept.is_empty());
    // Each picture once.
    let effects = app.apply(Event::FavoriteGifs(Ok(vec![
        favorite("one", "one.webp"),
        favorite("again", "one.webp"),
        favorite("two", "two.webp"),
        favorite("none", ""),
    ])));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::PrefetchFavorites(urls)))]
            if urls == &["one.webp", "two.webp"]
    ));
}

#[test]
fn no_favourite_gifs_left_still_lets_go_of_those_kept() {
    let mut app = Application::default();
    let effects = app.apply(Event::FavoriteGifs(Ok(vec![])));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::PrefetchFavorites(urls)))]
            if urls.is_empty()
    ));
}

#[cfg(feature = "discord")]
#[test]
fn favourite_gifs_show_from_disk_and_stars_wait_for_discords() {
    use crate::chat::{FavoriteGif, Gif};
    let mut app = connected();
    let gif = Gif {
        url: "https://klipy.com/gifs/cat-9100".into(),
        src: "https://static.klipy.com/cat.webp".into(),
        width: 200,
        height: 100,
        ..Default::default()
    };
    let with_gif = ChatMessage {
        attachments: vec![crate::chat::Attachment {
            name: "cat.webp".into(),
            size: None,
            image: true,
            dimensions: Some((200, 100)),
            preview: None,
            preview_failed: false,
            placeholder: None,
            shown_size: None,
            placement: crate::chat::Placement::Message,
            gif: Some(gif.clone()),
            spoiler: false,
            video: false,
            url: None,
            description: None,
            ..Default::default()
        }],
        ..message("e:$1", false)
    };
    app.apply(discord_event(backcord_discord::service::Snapshot {
        status: backcord_discord::service::Status::Online,
        servers: vec![MarkedServer::from(backcord_discord::ready::Server {
            id: "10".into(),
            name: "Test".into(),
            text_channels: vec![backcord_discord::ready::Channel {
                id: "21".into(),
                name: "general".into(),
                ..Default::default()
            }],
            ..Default::default()
        })],
        ..Default::default()
    }));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom("discord:10:21".into()));
    app.apply(Event::Timeline {
        room: "discord:10:21".into(),
        messages: timeline(vec![with_gif]),
    });
    assert!(app.state.message("e:$1").is_some());
    let backend = |effects: Vec<Effect>| -> Vec<Command> {
        effects
            .into_iter()
            .filter_map(|effect| match effect {
                Effect::Backend(command) => Some(command),
                _ => None,
            })
            .collect()
    };

    // The start asked for the favourites already, so pointing at the star asks
    // for nothing more; those kept on disk show until Discord's come.
    let asked = backend(app.dispatch(Action::LoadFavoriteGifs));
    assert!(asked.is_empty(), "the start asked for the favourites");
    let other = |name: &str| Gif {
        url: format!("https://klipy.com/gifs/{name}"),
        src: format!("https://static.klipy.com/{name}.webp"),
        ..gif.clone()
    };
    let old = FavoriteGif::of(&other("old"), &[]);
    app.apply(Event::KeptFavoriteGifs(vec![old.clone()]));
    assert!(app.state.is_favorite_gif(&old.url));
    // A click meanwhile shows at once, and waits for Discord's favourites,
    // so what another client changed meanwhile stays.
    let star = || Action::FavoriteMessageGif {
        item: "e:$1".into(),
        index: 0,
    };
    let changed = app.state.favorite_gifs_changed;
    assert!(backend(app.dispatch(star())).is_empty());
    assert!(app.state.is_favorite_gif(&gif.url));
    assert!(app.state.favorite_gifs_changed > changed);
    let elsewhere = FavoriteGif::of(&other("new"), &[]);
    let saved = backend(app.apply(Event::FavoriteGifs(Ok(vec![elsewhere.clone()]))));
    // Their pictures are fetched ahead as well, which
    // `discords_list_of_favourite_gifs_is_what_is_fetched_ahead` covers; what
    // Discord is told is the set of favourites.
    let sent = saved
        .iter()
        .find_map(|command| match command {
            Command::Discord(DiscordCommand::SetFavoriteGifs(favorites)) => Some(favorites),
            _ => None,
        })
        .expect("the favourites are sent to Discord");
    assert_eq!(
        sent,
        &[
            elsewhere.clone(),
            FavoriteGif::of(&gif, std::slice::from_ref(&elsewhere))
        ]
    );
    assert!(app.state.is_favorite_gif(&gif.url) && !app.state.is_favorite_gif(&old.url));
    // Those kept on disk don't replace Discord's.
    app.apply(Event::KeptFavoriteGifs(vec![old]));
    assert!(app.state.is_favorite_gif(&elsewhere.url));

    // Its star again takes it out.
    let saved = backend(app.dispatch(star()));
    assert!(matches!(
        saved.as_slice(),
        [Command::Discord(DiscordCommand::SetFavoriteGifs(favorites))] if favorites == &[elsewhere]
    ));
    assert!(backend(app.dispatch(Action::LoadFavoriteGifs)).is_empty());
}

#[cfg(feature = "discord")]
#[test]
fn the_gif_picker_searches_sends_and_keeps_favorites() {
    use crate::chat::{FavoriteGif, Gif, GifCategory};
    use backcord_discord::ready::{Channel, Server};
    let mut app = connected();
    app.apply(discord_event(backcord_discord::service::Snapshot {
        status: backcord_discord::service::Status::Online,
        servers: vec![MarkedServer::from(Server {
            id: "10".into(),
            name: "Test".into(),
            text_channels: vec![Channel {
                id: "21".into(),
                name: "general".into(),
                ..Default::default()
            }],
            ..Default::default()
        })],
        ..Default::default()
    }));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom("discord:10:21".into()));
    app.apply(Event::Timeline {
        room: "discord:10:21".into(),
        messages: timeline(vec![]),
    });
    assert!(app.state.can_pick_gifs());
    let gif = |name: &str| Gif {
        id: Some(format!("id-{name}")),
        url: format!("https://klipy.com/gifs/{name}"),
        src: format!("https://static.klipy.com/{name}.webp"),
        width: 200,
        height: 100,
        ..Default::default()
    };
    let backend = |effects: Vec<Effect>| -> Vec<Command> {
        effects
            .into_iter()
            .filter_map(|effect| match effect {
                Effect::Backend(command) => Some(command),
                _ => None,
            })
            .collect()
    };

    // The start asked for the home and the favourites so their pictures could
    // be fetched ahead; opening asks for nothing more.
    let asked = backend(app.dispatch(Action::OpenGifs));
    assert!(
        asked.is_empty(),
        "the start asked for the home and the favourites"
    );
    app.apply(Event::GifCategories {
        provider: None,
        result: Ok((
            vec![GifCategory {
                name: "happy".into(),
                src: "https://static.klipy.com/happy.webp".into(),
            }],
            Some(gif("trend")),
        )),
    });
    app.apply(Event::FavoriteGifs(Ok(vec![])));
    app.dispatch(Action::CloseGifs);
    assert!(backend(app.dispatch(Action::OpenGifs)).is_empty());

    // A term's tile searches for it; the results show, their pictures load
    // only while in sight, and a short list suggests other terms.
    let asked = backend(app.dispatch(Action::SearchGifCategory("happy".into())));
    assert!(matches!(
        asked.as_slice(),
        [Command::Discord(DiscordCommand::Gifs(Some(query)))] if query == "happy"
    ));
    assert_eq!(app.state.gifs.view, GifView::Search);
    app.apply(Event::Gifs {
        provider: None,
        query: Some("happy".into()),
        result: Ok(vec![gif("cat"), gif("dog")]),
    });
    let shown = |names: &[&str]| -> Vec<(String, u32, u32)> {
        names
            .iter()
            .map(|name| (format!("https://static.klipy.com/{name}.webp"), 231, 115))
            .collect()
    };
    let asked = backend(app.dispatch(Action::GifsShown {
        shown: shown(&["cat", "dog"]),
        near_end: true,
    }));
    assert!(matches!(
        asked.as_slice(),
        [
            Command::Discord(DiscordCommand::GifPicture { .. }),
            Command::Discord(DiscordCommand::GifPicture { .. }),
            Command::Discord(DiscordCommand::GifSuggestions(query)),
        ] if query == "happy"
    ));
    assert!(
        backend(app.dispatch(Action::GifsShown {
            shown: shown(&["dog"]),
            near_end: true,
        }))
        .is_empty()
    );
    assert_eq!(app.state.gifs.pictures.len(), 1, "cat's picture goes");
    // Another coming into sight asks again for the one still on its way,
    // which only moves it up beside it.
    let asked = backend(app.dispatch(Action::GifsShown {
        shown: shown(&["dog", "cat"]),
        near_end: true,
    }));
    assert!(matches!(
        asked.as_slice(),
        [
            Command::Discord(DiscordCommand::GifPicture { url: dog, .. }),
            Command::Discord(DiscordCommand::GifPicture { url: cat, .. }),
        ] if dog.contains("dog") && cat.contains("cat")
    ));
    app.dispatch(Action::GifsShown {
        shown: shown(&["dog"]),
        near_end: true,
    });

    // A picture whose tile grows past a tenth, as the picker widens, is
    // fetched again larger, once; the smaller one shows until it comes.
    let src = gif("dog").src;
    let came = |app: &mut Application, width: u32, picture: bool| {
        app.apply(Event::GifPicture {
            url: src.clone(),
            picture: picture.then(|| {
                Arc::new(Picture {
                    width,
                    height: width / 2,
                    ..Default::default()
                })
            }),
        });
    };
    let shown_width = |app: &Application| match &app.state.gifs.pictures[&src].picture {
        GifPicture::Shown(picture) => picture.width,
        other => panic!("{other:?}"),
    };
    let sized = |app: &mut Application, width: u32, height: u32| {
        backend(app.dispatch(Action::GifsShown {
            shown: vec![(src.clone(), width, height)],
            near_end: true,
        }))
    };
    came(&mut app, 231, true);
    assert!(
        sized(&mut app, 250, 124).is_empty(),
        "a tenth larger isn't worth it"
    );
    assert!(matches!(
        sized(&mut app, 293, 146).as_slice(),
        [Command::Discord(DiscordCommand::GifPicture {
            width: 293,
            height: 146,
            ..
        })]
    ));
    assert!(sized(&mut app, 293, 146).is_empty());
    assert_eq!(shown_width(&app), 231);
    // One that doesn't come, or comes no larger, leaves the one shown.
    came(&mut app, 0, false);
    came(&mut app, 231, true);
    assert_eq!(shown_width(&app), 231);
    came(&mut app, 293, true);
    assert_eq!(shown_width(&app), 293);
    // A picture smaller than its tile keeps its own size, so a still larger
    // tile asks for none.
    assert_eq!(sized(&mut app, 400, 200).len(), 1);
    came(&mut app, 300, true);
    assert!(sized(&mut app, 600, 300).is_empty());

    // Starring keeps the GIF among the favourites on Discord, the newest
    // first.
    let saved = backend(app.dispatch(Action::FavoriteGif(gif("dog").url)));
    assert!(matches!(
        saved.as_slice(),
        [Command::Discord(DiscordCommand::SetFavoriteGifs(favorites))]
            if favorites == &[FavoriteGif::of(&gif("dog"), &[])]
    ));
    assert!(app.state.is_favorite_gif(&gif("dog").url));

    // A click sends the page as its own message and reports the pick; the
    // picker closes, letting go of its pictures.
    let sent = backend(app.dispatch(Action::PickGif {
        url: gif("cat").url,
        insert: false,
    }));
    assert!(matches!(
        sent.as_slice(),
        [
            ..,
            Command::Send { room, body, reply: None, files, .. },
            Command::Discord(DiscordCommand::GifPicked { id, query }),
        ] if room == "discord:10:21" && body == &gif("cat").url && files.is_empty()
            && id == "id-cat" && query == "happy"
    ));
    assert!(!app.state.gifs.open && app.state.gifs.pictures.is_empty());
    // The search stays for next time.
    assert_eq!(app.state.gifs.query, "happy");

    // Shift and a click puts the page in the message instead.
    app.dispatch(Action::SetDraft("Look".into()));
    app.dispatch(Action::OpenGifs);
    app.dispatch(Action::PickGif {
        url: gif("dog").url,
        insert: true,
    });
    assert_eq!(app.state.draft(), "Look https://klipy.com/gifs/dog");

    // Favourites changed elsewhere replace these; starring one again takes
    // it out.
    app.apply(Event::FavoriteGifs(Ok(vec![
        FavoriteGif::of(&gif("dog"), &[]),
        FavoriteGif {
            order: 7,
            ..FavoriteGif::of(&gif("wave"), &[])
        },
    ])));
    app.dispatch(Action::ShowGifs(GifView::Favorites));
    let shown: Vec<&str> = app
        .state
        .shown_favorite_gifs()
        .iter()
        .map(|favorite| favorite.url.as_str())
        .collect();
    assert_eq!(shown, [gif("wave").url, gif("dog").url]);
    // A GIF given a tag is starred whole, though no result has it any more,
    // and one starred already stays.
    let kept = app.state.favorite_gifs.clone();
    let saved = backend(app.dispatch(Action::KeepFavoriteGif(gif("gone"))));
    assert_eq!(saved.len(), 1);
    assert!(app.state.is_favorite_gif(&gif("gone").url));
    assert!(backend(app.dispatch(Action::KeepFavoriteGif(gif("gone")))).is_empty());
    app.state.favorite_gifs = kept;
    // The search finds a GIF by its tag's name too, where there are tags.
    app.dispatch(Action::SearchGifs("sea side".into()));
    let tags = [("Seaside".to_owned(), vec![gif("wave").url])];
    let found: Vec<&str> = app
        .state
        .tagged_favorite_gifs(&tags)
        .iter()
        .map(|favorite| favorite.url.as_str())
        .collect();
    assert_eq!(found, [gif("wave").url]);
    assert!(app.state.shown_favorite_gifs().is_empty());
    app.dispatch(Action::SearchGifs(String::new()));
    let saved = backend(app.dispatch(Action::FavoriteGif(gif("wave").url)));
    assert!(matches!(
        saved.as_slice(),
        [Command::Discord(DiscordCommand::SetFavoriteGifs(favorites))] if favorites.len() == 1
    ));
}

#[test]
#[cfg(feature = "discord")]
fn only_the_open_servers_emoji_are_fetched_ahead_once() {
    use backcord_discord::{
        ready::{Channel, Emoji, Server},
        service::{Snapshot, Status},
    };
    let mut app = connected();
    let server = |id: &str, emoji: &[&str]| {
        MarkedServer::from(Server {
            id: id.into(),
            name: format!("Server {id}"),
            text_channels: vec![Channel {
                id: format!("{id}1"),
                name: "general".into(),
                ..Default::default()
            }],
            emojis: emoji
                .iter()
                .map(|id| Emoji {
                    id: (*id).into(),
                    name: format!("emoji_{id}"),
                    available: true,
                    animated: false,
                })
                .collect::<Vec<_>>()
                .into(),
            ..Default::default()
        })
    };
    let snapshot = |ours: &[&str]| {
        discord_event(Snapshot {
            status: Status::Online,
            servers: vec![server("10", ours), server("20", &["7"])],
            ..Default::default()
        })
    };
    let prefetched = |effects: Vec<Effect>| -> Vec<String> {
        effects
            .into_iter()
            .filter_map(|effect| match effect {
                Effect::Backend(Command::Discord(DiscordCommand::PrefetchPictures(urls))) => {
                    Some(urls)
                }
                _ => None,
            })
            .flatten()
            .filter(|url| url.contains("/emojis/"))
            .collect()
    };
    // A start with no channel open fetches no server's emoji ahead: every
    // server's at once outgrew the picture cache.
    assert!(prefetched(app.apply(snapshot(&["5"]))).is_empty());
    // Opening the server opens its channel, which fetches its emoji ahead.
    let mut opened =
        prefetched(app.dispatch(Action::Navigate(Navigation::Server("discord:10".into()))));
    opened.extend(prefetched(
        app.dispatch(Action::SelectRoom("discord:10:101".into())),
    ));
    assert_eq!(opened.len(), 1, "the open server's own, not another's");
    assert!(opened[0].contains("/emojis/5.png"));
    assert!(prefetched(app.dispatch(Action::CacheEmojiPictures)).is_empty());
    assert!(prefetched(app.apply(snapshot(&["5"]))).is_empty());
    // A later snapshot adds an emoji; only that picture is queued.
    let added = prefetched(app.apply(snapshot(&["5", "6"])));
    assert_eq!(added.len(), 1);
    assert!(added[0].contains("/emojis/6.png"));
    assert!(
        app.state.pictures.is_empty(),
        "prefetch never requests decoded pictures"
    );
}

/// The application runs on the window's thread: opening a server asked the
/// disk there for each of its emoji and stickers, some hundreds of looks
/// before the channel drew. The fetcher asks, off that thread.
#[test]
fn the_window_never_looks_on_disk_for_pictures_fetched_ahead() {
    fn walk(path: &std::path::Path, found: &mut Vec<String>) {
        if path.ends_with("tests") {
            return;
        }
        if path.is_dir() {
            for entry in std::fs::read_dir(path).expect("a folder").flatten() {
                walk(&entry.path(), found);
            }
        } else if std::fs::read_to_string(path).is_ok_and(|text| text.contains("picture_is_kept")) {
            found.push(path.display().to_string());
        }
    }
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = Vec::new();
    walk(&source.join("application.rs"), &mut found);
    walk(&source.join("application"), &mut found);
    assert!(found.is_empty(), "{found:?}");
}

#[test]
#[cfg(feature = "discord")]
fn server_icons_are_fetched_ahead_once_for_the_pickers_rails() {
    use backcord_discord::ready::Server;
    let mut app = connected();
    let icon = "https://cdn.discordapp.com/icons/10/abc.png?size=128".to_string();
    let snapshot = || {
        discord_event(backcord_discord::service::Snapshot {
            status: backcord_discord::service::Status::Online,
            servers: vec![MarkedServer::from(Server {
                id: "10".into(),
                name: "Test".into(),
                icon: Some(icon.clone()),
                ..Default::default()
            })],
            ..Default::default()
        })
    };
    let asked = |effects: &[Effect], url: &str| {
        effects.iter().any(|effect| {
            matches!(
                effect,
                Effect::Backend(Command::Discord(DiscordCommand::PrefetchPictures(urls)))
                    if urls == &[url.to_owned()]
            )
        })
    };
    // The rails show every server's icon, so they are fetched ahead.
    let first = app.apply(snapshot());
    assert!(asked(&first, &icon), "the server's icon is fetched ahead");
    // Each is fetched once, not on every snapshot.
    let again = app.apply(snapshot());
    assert!(!asked(&again, &icon));
}

/// Chat's "Show stickers in autocomplete results" on, a `:word` suggests
/// the stickers this account may send here, those starting with it first,
/// Lottie ones left out; one chosen is sent and counted.
#[test]
#[cfg(feature = "discord")]
fn stickers_named_for_a_word_are_suggested_once_discord_says_so() {
    use backcord_discord::ready::{Channel, Server};
    use backcord_discord::stickers::Sticker;
    use std::sync::Arc;
    let sticker = |id: &str, name: &str, format: u64| Sticker {
        id: id.into(),
        name: name.into(),
        format,
        unavailable: false,
    };
    let mut app = connected();
    app.apply(discord_event(backcord_discord::service::Snapshot {
        status: backcord_discord::service::Status::Online,
        servers: vec![MarkedServer::from(Server {
            id: "10".into(),
            name: "Test".into(),
            text_channels: vec![Channel {
                id: "21".into(),
                name: "general".into(),
                ..Default::default()
            }],
            stickers: Arc::new(vec![
                sticker("5", "Big wave", 1),
                sticker("6", "Wave", 1),
                sticker("7", "Wavy lottie", 3),
                sticker("8", "Cat", 1),
            ]),
            ..Default::default()
        })],
        ..Default::default()
    }));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom("discord:10:21".into()));
    app.apply(Event::Timeline {
        room: "discord:10:21".into(),
        messages: timeline(vec![]),
    });
    assert!(
        app.sticker_suggestions("wav", 4).is_empty(),
        "off unless Discord's setting is on"
    );
    app.state.discord_privacy = Arc::new(crate::chat::Privacy {
        stickers_in_autocomplete: true,
        ..Default::default()
    });
    let names = |app: &Application, word: &str| {
        app.sticker_suggestions(word, 4)
            .into_iter()
            .map(|sticker| sticker.name)
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&app, "wav"), ["Wave", "Big wave"]);
    assert_eq!(names(&app, "cat"), ["Cat"]);
    let sent = app.dispatch(Action::SendSuggestedSticker("6".into()));
    assert!(matches!(
        sent.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::SendSticker { room, id }))]
            if room == "discord:10:21" && id == "6"
    ));
    assert_eq!(app.state.stickers.uses[0].uses, 1);
    // A Lottie one, which isn't offered, isn't sent either.
    assert!(
        app.dispatch(Action::SendSuggestedSticker("7".into()))
            .is_empty()
    );
}

#[test]
#[cfg(feature = "discord")]
fn the_sticker_picker_opens_sends_and_lists_the_servers_stickers() {
    use crate::chat::{Sticker, StickerCollection};
    use backcord_discord::ready::{Channel, Server};
    use std::sync::Arc;
    let mut app = connected();
    let at_start = app.apply(discord_event(backcord_discord::service::Snapshot {
        status: backcord_discord::service::Status::Online,
        servers: vec![MarkedServer::from(Server {
            id: "10".into(),
            name: "Test".into(),
            text_channels: vec![Channel {
                id: "21".into(),
                name: "general".into(),
                ..Default::default()
            }],
            stickers: Arc::new(vec![
                backcord_discord::stickers::Sticker {
                    id: "5".into(),
                    name: "Wave".into(),
                    format: 1,
                    unavailable: false,
                },
                // One the server's boosts no longer cover, which isn't listed.
                backcord_discord::stickers::Sticker {
                    id: "8".into(),
                    name: "Gone".into(),
                    format: 1,
                    unavailable: true,
                },
            ]),
            ..Default::default()
        })],
        ..Default::default()
    }));
    let mut opened = app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    opened.extend(app.dispatch(Action::SelectRoom("discord:10:21".into())));
    app.apply(Event::Timeline {
        room: "discord:10:21".into(),
        messages: timeline(vec![]),
    });
    let backend = |effects: Vec<Effect>| -> Vec<Command> {
        effects
            .into_iter()
            .filter_map(|effect| match effect {
                Effect::Backend(command) => Some(command),
                _ => None,
            })
            .collect()
    };
    let wave = "https://cdn.discordapp.com/stickers/5.png?size=96";
    assert!(app.state.can_pick_stickers());
    // A start asks Discord for its default packs; the stickers of a server
    // are fetched ahead as it opens, those its boosts cover, and no server's
    // list is asked for, as READY gave them. The GIFs' picker is asked for at
    // the same start, so only the stickers' asks are read here.
    let stickers_asked = |effects: Vec<Effect>| -> Vec<Command> {
        backend(effects)
            .into_iter()
            .filter(|command| match command {
                Command::Discord(DiscordCommand::StickerPacks) => true,
                Command::Discord(DiscordCommand::PrefetchPictures(urls)) => {
                    urls.iter().any(|url| url.contains("/stickers/"))
                }
                _ => false,
            })
            .collect()
    };
    assert!(
        matches!(
            stickers_asked(at_start).as_slice(),
            [Command::Discord(DiscordCommand::StickerPacks)]
        ),
        "a start asks for the packs, and fetches no server's stickers ahead"
    );
    assert!(
        matches!(
            stickers_asked(opened).as_slice(),
            [Command::Discord(DiscordCommand::PrefetchPictures(urls))] if urls == &[wave.to_owned()]
        ),
        "opening the server fetches its stickers ahead"
    );
    // A snapshot that leaves the list as it was fetches nothing again.
    assert!(
        app.state.stickers.servers.is_empty(),
        "a closed picker holds no list"
    );

    // Opening lists the stickers the snapshot gave, without asking Discord;
    // their pictures were fetched ahead already.
    let asked = backend(app.dispatch(Action::OpenStickers));
    assert!(asked.is_empty(), "the list and its pictures were there");
    assert_eq!(
        app.state
            .stickers
            .servers
            .iter()
            .find(|server| server.id == "10")
            .map(|server| {
                (
                    server.name.as_str(),
                    server
                        .stickers
                        .iter()
                        .map(|sticker| sticker.name.as_str())
                        .collect::<Vec<_>>(),
                )
            }),
        Some(("Test", vec!["Wave"]))
    );

    // The packs come, whose pictures are fetched ahead too.
    let packs = vec![StickerCollection {
        id: "1".into(),
        name: "Wumpus".into(),
        stickers: vec![Sticker {
            id: "7".into(),
            name: "Party".into(),
            format: 1,
            picture: "https://cdn.discordapp.com/stickers/7.png?size=96".into(),
            usable: true,
        }],
    }];
    // The packs a start kept show at once, and their pictures are fetched
    // ahead then too; Discord's answer asks for none again.
    let kept = backend(app.apply(Event::KeptStickerPacks(packs.clone())));
    assert!(
        matches!(
            kept.as_slice(),
            [Command::Discord(DiscordCommand::PrefetchPictures(urls))]
                if urls == &["https://cdn.discordapp.com/stickers/7.png?size=96"]
        ),
        "a start fetches the kept packs' pictures ahead"
    );
    let fetched = backend(app.apply(Event::StickerPacks(Ok(packs))));
    assert!(
        fetched.is_empty(),
        "every picture was fetched ahead already"
    );
    let listed: Vec<String> = app
        .state
        .stickers
        .collections(false)
        .iter()
        .map(|collection| collection.name.clone())
        .collect();
    // Frequently Used, every server's stickers, and Discord's packs.
    assert_eq!(listed, ["Frequently Used", "Test", "Wumpus"]);
    // Nothing was sent yet, so Frequently Used shows Discord's own first.
    let seeded: Vec<String> = app
        .state
        .stickers
        .collections(true)
        .into_iter()
        .find(|collection| collection.name == "Frequently Used")
        .map(|collection| {
            collection
                .stickers
                .iter()
                .map(|sticker| sticker.name.clone())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(seeded, ["Party"]);
    fn usable(app: &Application, nitro: bool, collection: &str) -> bool {
        app.state
            .stickers
            .collections(nitro)
            .into_iter()
            .find(|listed| listed.name == collection)
            .is_some_and(|listed| listed.stickers.iter().all(|sticker| sticker.usable))
    }
    assert!(
        usable(&app, false, "Test"),
        "the open server's stickers are usable"
    );
    // Discord's packs are anyone's, as its client has them.
    assert!(
        usable(&app, false, "Wumpus"),
        "Discord's packs need no Nitro"
    );
    assert!(usable(&app, true, "Wumpus"));
    // Before this device has sent one, Frequently Used shows Discord's own.
    assert!(usable(&app, false, "Frequently Used"));
    // Another server's stickers need Nitro: in a DM, none is the open one's.
    app.state.stickers.server_for = None;
    app.state.stickers.external = true;
    assert!(
        !usable(&app, false, "Test"),
        "another server's stickers need Nitro"
    );
    assert!(usable(&app, true, "Test"));
    app.state.stickers.server_for = Some("10".into());
    let with_nitro: Vec<String> = app
        .state
        .stickers
        .collections(true)
        .iter()
        .map(|collection| collection.name.clone())
        .collect();
    assert_eq!(with_nitro, ["Frequently Used", "Test", "Wumpus"]);

    // A tile in sight is asked for, once.
    let shown = backend(app.dispatch(Action::StickersShown(vec![wave.to_owned()])));
    assert!(matches!(
        shown.as_slice(),
        [Command::Discord(DiscordCommand::StickerPicture { url })] if url == wave
    ));
    assert!(backend(app.dispatch(Action::StickersShown(vec![wave.to_owned()]))).is_empty());
    app.apply(Event::StickerPicture {
        url: wave.to_owned(),
        picture: None,
    });
    assert!(matches!(
        app.state.stickers.pictures.get(wave),
        Some(StickerPicture::Failed)
    ));

    // A click sends the sticker as a message of its own, and the picker
    // closes, letting go of its pictures and its lists.
    let sent = backend(app.dispatch(Action::PickSticker("5".into())));
    assert!(matches!(
        sent.as_slice(),
        [Command::Discord(DiscordCommand::SendSticker { room, id })]
            if room == "discord:10:21" && id == "5"
    ));
    assert!(!app.state.stickers.open && app.state.stickers.pictures.is_empty());
    assert!(app.state.stickers.servers.is_empty());
    // The rest is read with the picker open again.
    app.dispatch(Action::OpenStickers);

    // A sticker that couldn't be sent says why in the room.
    app.apply(Event::StickerSent {
        room: "discord:10:21".into(),
        result: Err("Couldn't send the sticker: no".into()),
    });
    assert_eq!(
        app.state.notice.as_deref(),
        Some("Couldn't send the sticker: no")
    );

    // Sending a sticker counts it, and Frequently Used lists it first.
    let frequent: Vec<String> = app
        .state
        .stickers
        .collections(false)
        .iter()
        .map(|collection| collection.name.clone())
        .collect();
    assert_eq!(
        frequent.first().map(String::as_str),
        Some("Frequently Used"),
        "the sticker sent lists under Frequently Used first"
    );
    assert_eq!(app.sticker_uses().len(), 1);
    assert!(app.sticker_uses()[0].uses >= 1);

    // The search keeps the stickers whose names hold it, and Enter picks the
    // first of those.
    app.dispatch(Action::SearchStickers("part".into()));
    let found: Vec<(String, Vec<String>)> = app
        .state
        .stickers
        .collections(true)
        .into_iter()
        .map(|collection| {
            (
                collection.name,
                collection
                    .stickers
                    .iter()
                    .map(|sticker| sticker.name.clone())
                    .collect(),
            )
        })
        .collect();
    // Frequently Used holds the sticker this device sent, whose name the
    // search doesn't hold; only Discord's pack's is left.
    assert_eq!(found, [("Wumpus".to_string(), vec!["Party".to_string()])]);
    app.dispatch(Action::SearchStickers(String::new()));
    assert_eq!(
        app.state.stickers.collections(true).len(),
        3,
        "Frequently Used, the server's stickers and the pack's"
    );
}

#[test]
#[cfg(feature = "discord")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
fn the_sticker_picker_lists_the_servers_own_stickers_from_discord() {
    use crate::{backend::Backend, chat::Start, runtime::BackgroundRuntime};
    use std::sync::Arc;
    use std::time::{Duration, Instant};
    // The fake's server and #general.
    let (guild, general) = ("1400000000000000100", "1400000000000000102");
    let runtime = Arc::new(BackgroundRuntime::new().unwrap());
    let root = tempfile::tempdir().unwrap();
    let (backend, mut events) = Backend::start(runtime, root.path().into(), Start::Restore);
    let mut app = Application::default();
    // What the window does with every event and effect.
    let send = |backend: &Backend, effects: Vec<Effect>| {
        for effect in effects {
            if let Effect::Backend(command) = effect {
                let _ = backend.send(command);
            }
        }
    };
    let deadline = Instant::now() + Duration::from_secs(30);
    while !app.state.discord_online {
        let Ok(event) = events.try_recv() else {
            assert!(
                Instant::now() < deadline,
                "the fake Discord never came online"
            );
            std::thread::sleep(Duration::from_millis(2));
            continue;
        };
        let effects = app.apply(event);
        send(&backend, effects);
    }
    // Open the fake's channel, then the sticker picker as the button does.
    for action in [
        Action::Navigate(Navigation::Server(discord::server_id(guild))),
        Action::SelectRoom(discord::room_id(guild, general)),
    ] {
        let effects = app.dispatch(action);
        send(&backend, effects);
    }
    // READY gave the server's stickers, which list as the picker opens.
    let opened = app.dispatch(Action::OpenStickers);
    send(&backend, opened);
    // Discord's answer, applied as the window applies it.
    let server_stickers = |app: &Application| {
        app.state
            .stickers
            .servers
            .iter()
            .find(|server| server.id == guild)
            .is_none_or(|server| server.stickers.is_empty())
    };
    while server_stickers(&app) {
        let Ok(event) = events.try_recv() else {
            assert!(
                Instant::now() < deadline,
                "no server stickers: collections {:?}, error {:?}",
                app.state
                    .stickers
                    .collections(true)
                    .iter()
                    .map(|collection| collection.name.clone())
                    .collect::<Vec<_>>(),
                app.state.stickers.error
            );
            std::thread::sleep(Duration::from_millis(2));
            continue;
        };
        let effects = app.apply(event);
        send(&backend, effects);
    }
    let server = app
        .state
        .stickers
        .servers
        .iter()
        .find(|server| server.id == guild)
        .unwrap();
    assert_eq!(server.name, "Server");
    assert!(
        server.stickers.iter().any(|sticker| sticker.name == "Wave"),
        "the server's own stickers list: {:?}",
        server.stickers
    );
    // The picker lists them before Discord's packs, after those used most.
    let names: Vec<String> = app
        .state
        .stickers
        .collections(true)
        .iter()
        .map(|collection| collection.name.clone())
        .collect();
    assert_eq!(
        names
            .iter()
            .map(String::as_str)
            .find(|name| *name != "Frequently Used"),
        Some("Server"),
        "the server's stickers come before the packs: {names:?}"
    );
}

#[test]
fn discord_emoji_favourites_and_uses_rank_and_last_through_partial_updates() {
    let mut app = connected();
    let now = crate::clock::now_ms();
    let used = |total, days: &[u64]| crate::chat::PlaceUses {
        total,
        recent: days.iter().map(|days| now - days * 86_400_000).collect(),
    };
    app.apply(Event::DiscordEmojis(crate::chat::DiscordEmojis {
        favorites: Some(vec!["skull_crossbones".into()]),
        used: Some(vec![
            ("thumbsup".into(), used(2, &[300])),
            ("joy".into(), used(9, &[0, 0])),
            ("sob".into(), used(1, &[])),
        ]),
        reactions: Some(vec![("fire".into(), used(1, &[0]))]),
    }));
    // Used most lately first; even an old use counts for something, but one
    // with no recent uses isn't frequent.
    let lists = &app.state.discord_emojis;
    assert_eq!(lists.frequent, ["joy", "thumbsup"]);
    assert_eq!(lists.reactions, ["fire"]);
    // An update that leaves the uses out didn't change them.
    app.apply(Event::DiscordEmojis(crate::chat::DiscordEmojis {
        favorites: Some(vec!["heart".into()]),
        ..Default::default()
    }));
    let lists = &app.state.discord_emojis;
    assert_eq!(lists.favorites, ["heart"]);
    assert_eq!(lists.frequent, ["joy", "thumbsup"]);
    assert_eq!(lists.reactions, ["fire"]);
}

#[test]
#[cfg(feature = "discord")]
fn another_servers_emoji_and_stickers_need_the_channels_leave() {
    use backcord_discord::{
        marked::MarkedServer,
        ready::{
            Channel, Emoji, Overwrite, Server,
            permission::{SEND_MESSAGES, USE_EXTERNAL_EMOJIS, USE_EXTERNAL_STICKERS, VIEW_CHANNEL},
        },
        service::{Account, Snapshot, Status},
        stickers::Sticker,
    };
    let mut app = connected();
    let everyone = VIEW_CHANNEL | SEND_MESSAGES | USE_EXTERNAL_EMOJIS | USE_EXTERNAL_STICKERS;
    let channel = |id: &str, deny| Channel {
        id: id.into(),
        name: id.into(),
        overwrites: std::sync::Arc::new(vec![Overwrite {
            id: "10".into(),
            member: false,
            allow: 0,
            deny,
        }]),
        ..Default::default()
    };
    // Nitro, in "Test", whose #22 denies using other servers' emoji and
    // stickers; "Other" has its own of each.
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        account: Some(Account {
            username: String::new(),
            name: "Alice".into(),
            avatar: String::new(),
            decoration: None,
            nameplate: None,
            premium_type: 2,
            mfa_enabled: false,
            has_email: true,
            nsfw_allowed: false,
            nsfw_commands_in_dms: false,
            premium_group: 0,
            reaction_notifications: 0,
            convert_emoticons: true,
            email_verified: false,
            required_action: None,
            typing_style: None,
            auth_session: None,
        }),
        servers: vec![
            MarkedServer::from(Server {
                id: "10".into(),
                name: "Test".into(),
                roles: std::collections::HashMap::from([("10".to_owned(), everyone)]).into(),
                text_channels: vec![
                    channel("21", 0),
                    channel("22", USE_EXTERNAL_EMOJIS | USE_EXTERNAL_STICKERS),
                ],
                ..Default::default()
            }),
            MarkedServer::from(Server {
                id: "30".into(),
                name: "Other".into(),
                emojis: vec![Emoji {
                    id: "5".into(),
                    name: "wave".into(),
                    animated: false,
                    available: true,
                }]
                .into(),
                stickers: std::sync::Arc::new(vec![Sticker {
                    id: "7".into(),
                    name: "Hi".into(),
                    format: 1,
                    unavailable: false,
                }]),
                ..Default::default()
            }),
        ],
        ..Default::default()
    }));
    let other_usable = |app: &mut Application, room: &str| {
        app.dispatch(Action::SelectRoom(room.into()));
        app.dispatch(Action::OpenStickers);
        let emoji = app
            .emoji_sets()
            .into_iter()
            .find(|set| set.id == "30")
            .map(|set| set.emoji[0].usable);
        let sticker = app
            .state
            .stickers
            .collections(true)
            .into_iter()
            .find(|collection| collection.id == "30")
            .map(|collection| collection.stickers[0].usable);
        app.dispatch(Action::CloseStickers);
        (emoji, sticker)
    };
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    assert_eq!(
        other_usable(&mut app, "discord:10:21"),
        (Some(true), Some(true)),
        "with Nitro, where the channel leaves it"
    );
    assert_eq!(
        other_usable(&mut app, "discord:10:22"),
        (Some(false), Some(false)),
        "not where it denies Use External Emojis and Stickers, Nitro or not"
    );
}

#[test]
#[cfg(feature = "discord")]
fn an_emoji_star_keeps_the_discord_accounts_favourites() {
    let mut app = connected();
    app.apply(Event::DiscordEmojis(crate::chat::DiscordEmojis {
        favorites: Some(vec!["skull_crossbones".into()]),
        ..Default::default()
    }));
    let saved = |effects: Vec<Effect>| -> Option<Vec<String>> {
        effects.into_iter().find_map(|effect| match effect {
            Effect::Backend(Command::Discord(DiscordCommand::SetFavoriteEmojis(favorites))) => {
                Some(favorites)
            }
            _ => None,
        })
    };
    // A star puts it last, and Discord keeps them all, in that order.
    assert_eq!(
        saved(app.dispatch(Action::FavoriteEmoji("1400000000000000300".into()))),
        Some(vec![
            "skull_crossbones".to_owned(),
            "1400000000000000300".to_owned()
        ])
    );
    assert_eq!(
        app.state.discord_emojis.favorites,
        ["skull_crossbones", "1400000000000000300"]
    );
    // Starred again, it goes.
    assert_eq!(
        saved(app.dispatch(Action::FavoriteEmoji("skull_crossbones".into()))),
        Some(vec!["1400000000000000300".to_owned()])
    );
    // Discord keeps 250 at most, as its client says.
    app.state.discord_emojis.favorites = (0..250).map(|index| index.to_string()).collect();
    assert_eq!(
        saved(app.dispatch(Action::FavoriteEmoji("joy".into()))),
        None
    );
    assert_eq!(app.state.discord_emojis.favorites.len(), 250);
    assert!(app.state.notice.is_some());
}

/// The star writes the whole list, so one before Discord's came would put its
/// emoji in place of all the account's favourites.
#[test]
#[cfg(feature = "discord")]
fn an_emoji_star_waits_for_the_discord_accounts_favourites() {
    let saves = |effects: &[Effect]| {
        effects.iter().any(|effect| {
            matches!(
                effect,
                Effect::Backend(Command::Discord(DiscordCommand::SetFavoriteEmojis(_)))
            )
        })
    };
    let asks = |effects: &[Effect]| {
        effects.iter().any(|effect| {
            matches!(
                effect,
                Effect::Backend(Command::Discord(DiscordCommand::FavoriteGifs))
            )
        })
    };
    let star = || Action::FavoriteEmoji("joy".into());
    let mut app = connected();
    let effects = app.dispatch(star());
    assert!(!saves(&effects) && asks(&effects), "asks, writing nothing");
    assert!(app.state.notice.is_some(), "saying why");
    assert!(app.state.discord_emojis.favorites.is_empty());
    assert!(app.dispatch(star()).is_empty(), "already asked for");
    // The list failed to come: nothing is written, and it's asked for again.
    app.apply(Event::FavoriteGifs(Err("offline".into())));
    let effects = app.dispatch(star());
    assert!(!saves(&effects) && asks(&effects), "asks, writing nothing");
    // An update of the emoji used alone doesn't tell the favourites.
    app.apply(Event::DiscordEmojis(crate::chat::DiscordEmojis {
        used: Some(vec![]),
        ..Default::default()
    }));
    assert!(!saves(&app.dispatch(star())));
    // An account with none yet may star its first.
    app.apply(Event::DiscordEmojis(crate::chat::DiscordEmojis {
        favorites: Some(vec![]),
        ..Default::default()
    }));
    assert!(saves(&app.dispatch(star())));
}

#[test]
#[cfg(feature = "discord")]
fn an_unlinked_accounts_favourite_emoji_never_go_to_the_next() {
    let mut app = connected();
    app.apply(Event::DiscordEmojis(crate::chat::DiscordEmojis {
        favorites: Some(vec!["skull_crossbones".into()]),
        ..Default::default()
    }));
    app.forget_discord();
    assert!(app.state.discord_emojis.favorites.is_empty());
    let effects = app.dispatch(Action::FavoriteEmoji("joy".into()));
    assert!(!effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::SetFavoriteEmojis(_)))
    )));
}

#[test]
fn only_as_many_frequent_emoji_as_discord_keeps_stay() {
    let mut app = connected();
    let now = crate::clock::now_ms();
    let used = (0..100)
        .map(|index| {
            (
                format!("emoji{index:03}"),
                crate::chat::PlaceUses {
                    total: 100 - index,
                    recent: vec![now],
                },
            )
        })
        .collect();
    app.apply(Event::DiscordEmojis(crate::chat::DiscordEmojis {
        used: Some(used),
        ..Default::default()
    }));
    let frequent = &app.state.discord_emojis.frequent;
    assert_eq!(frequent.len(), 42);
    assert_eq!(frequent[0], "emoji000");
}

/// The servers Fake Nitro's tests write in, without Nitro: the open server
/// "10" with a still emoji, an animated one and a sticker, and "20" with an
/// emoji, a sticker and a Lottie sticker, which has no picture to link.
#[cfg(feature = "discord")]
fn without_nitro() -> Application {
    use backcord_discord::{
        ready::{Channel, Emoji, Server},
        service::{Snapshot, Status},
        stickers::Sticker,
    };
    use std::sync::Arc;
    let emoji = |id: &str, name: &str, animated| Emoji {
        id: id.into(),
        name: name.into(),
        animated,
        available: true,
    };
    let sticker = |id: &str, name: &str, format| Sticker {
        id: id.into(),
        name: name.into(),
        format,
        unavailable: false,
    };
    let mut app = connected();
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        servers: vec![
            MarkedServer::from(Server {
                id: "10".into(),
                name: "Test".into(),
                text_channels: vec![Channel {
                    id: "21".into(),
                    name: "general".into(),
                    ..Default::default()
                }],
                emojis: vec![emoji("5", "talk", false), emoji("7", "dance", true)].into(),
                stickers: Arc::new(vec![sticker("8", "Wave", 1)]),
                ..Default::default()
            }),
            MarkedServer::from(Server {
                id: "20".into(),
                name: "Elsewhere".into(),
                emojis: vec![emoji("6", "party", false)].into(),
                stickers: Arc::new(vec![sticker("9", "Dance", 1), sticker("11", "Spin", 3)]),
                ..Default::default()
            }),
        ],
        ..Default::default()
    }));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom("discord:10:21".into()));
    app.apply(Event::Timeline {
        room: "discord:10:21".into(),
        messages: timeline(vec![]),
    });
    app
}

#[test]
#[cfg(feature = "discord")]
fn fake_nitro_unlocks_every_emoji_and_sends_those_it_may_not_use_as_links() {
    use crate::extras::{FakeNitro, test_fake_nitro};
    let mut app = without_nitro();
    let usable = |app: &Application| -> Vec<(String, bool)> {
        app.emoji_sets()
            .into_iter()
            .flat_map(|set| set.emoji)
            .map(|emoji| (emoji.text, emoji.usable))
            .collect()
    };
    let sent = |app: &mut Application, draft: &str| -> String {
        app.dispatch(Action::SetDraft(draft.into()));
        let Command::Send { body, room, .. } = send_command(app.dispatch(Action::Send)) else {
            unreachable!()
        };
        app.apply(Event::SendResult {
            room,
            body: body.clone(),
            result: Ok(()),
        });
        body
    };
    // Off, as it starts: the animated emoji and another server's are locked,
    // and go as their names.
    assert_eq!(
        usable(&app),
        [
            (":talk:".into(), true),
            (":dance:".into(), false),
            (":party:".into(), false)
        ]
    );
    assert_eq!(sent(&mut app, ":talk: :party:"), "<:talk:5> :party:");

    // On, every one is usable, and those this account may not use go as
    // links to their pictures at the size chosen, bare or masked.
    test_fake_nitro(FakeNitro {
        on: true,
        size: 64,
        masked: false,
        received: true,
    });
    assert!(usable(&app).iter().all(|(_, usable)| *usable));
    assert!(
        app.emoji_by_id(&["6"].into_iter().collect())
            .iter()
            .all(|emoji| emoji.usable)
    );
    assert!(app.usable_emoji().any(|emoji| emoji.server == "Elsewhere"));
    assert_eq!(
        sent(&mut app, ":talk: :dance: hi:party:"),
        "<:talk:5> https://cdn.discordapp.com/emojis/7.gif?size=64&quality=lossless&name=dance \
         hi https://cdn.discordapp.com/emojis/6.webp?size=64&quality=lossless&name=party"
    );
    test_fake_nitro(FakeNitro {
        on: true,
        ..FakeNitro::OFF
    });
    assert_eq!(
        sent(&mut app, ":party:"),
        "[party](https://cdn.discordapp.com/emojis/6.webp?size=48&quality=lossless&name=party)"
    );
}

#[test]
#[cfg(feature = "discord")]
fn fake_nitro_sends_a_sticker_it_may_not_use_as_its_picture() {
    use crate::extras::{FakeNitro, test_fake_nitro};
    let mut app = without_nitro();
    let usable = |app: &Application, id: &str| {
        app.state
            .stickers
            .collections(false)
            .into_iter()
            .flat_map(|collection| collection.stickers)
            .find(|sticker| sticker.id == id)
            .map(|sticker| sticker.usable)
    };
    app.dispatch(Action::OpenStickers);
    // Off, another server's sticker is locked and goes nowhere.
    assert_eq!(usable(&app, "9"), Some(false));
    assert!(app.dispatch(Action::PickSticker("9".into())).is_empty());

    test_fake_nitro(FakeNitro {
        on: true,
        ..FakeNitro::OFF
    });
    assert_eq!(usable(&app, "9"), Some(true));
    assert_eq!(
        usable(&app, "11"),
        Some(false),
        "a Lottie sticker has no picture"
    );
    let effects = app.dispatch(Action::PickSticker("9".into()));
    assert!(
        effects.iter().any(|effect| matches!(
            effect,
            Effect::Backend(Command::Send { body, .. })
                if body == "[Dance](https://media.discordapp.net/stickers/9.png?size=160)"
        )),
        "the sticker's picture goes as a message"
    );
    assert!(!app.state.stickers.open, "the picker closes");
    // The open server's own sticker still goes as a sticker.
    app.dispatch(Action::OpenStickers);
    assert!(
        app.dispatch(Action::PickSticker("8".into()))
            .iter()
            .any(|effect| matches!(
                effect,
                Effect::Backend(Command::Discord(DiscordCommand::SendSticker { id, .. })) if id == "8"
            ))
    );
}

/// Sticker Preview sends its sticker after the picker closed, which let go
/// of the servers' lists: nothing went.
#[test]
#[cfg(feature = "discord")]
fn a_servers_sticker_goes_once_the_picker_has_closed() {
    let mut app = without_nitro();
    app.dispatch(Action::OpenStickers);
    app.dispatch(Action::SearchStickers("nothing named so".into()));
    app.dispatch(Action::CloseStickers);
    let effects = app.dispatch(Action::PickSticker("8".into()));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::SendSticker { id, .. })) if id == "8"
    )));
    // Another server's stays locked, and the picker as it was.
    assert!(app.dispatch(Action::PickSticker("9".into())).is_empty());
    assert!(!app.state.stickers.open && app.state.stickers.servers.is_empty());
    assert_eq!(app.state.stickers.query, "nothing named so");
}

#[test]
fn the_sticker_picker_lists_the_servers_in_the_rails_order() {
    let mut picker = StickerPicker::default();
    picker.server_for = Some("2".into());
    picker.servers = [("3", "Zebra"), ("1", "Apple"), ("2", "Middle")]
        .into_iter()
        .map(|(id, name)| ServerStickers {
            id: id.into(),
            name: name.into(),
            stickers: vec![crate::chat::Sticker {
                id: format!("{id}0"),
                name: "Wave".into(),
                format: 1,
                picture: String::new(),
                usable: true,
            }],
        })
        .collect();
    let listed: Vec<&str> = picker
        .listed_as(false, false)
        .iter()
        .map(|collection| collection.name)
        .filter(|name| *name != "Frequently Used")
        .collect();
    assert_eq!(listed, ["Middle", "Zebra", "Apple"], "the open one first");
}

/// The star is lit for a favourite kept in a skin tone or by another name,
/// and a click on it added the emoji again rather than taking it out.
#[test]
#[cfg(feature = "discord")]
fn an_emoji_star_takes_out_a_favourite_by_any_of_its_names() {
    let mut app = connected();
    app.apply(Event::DiscordEmojis(crate::chat::DiscordEmojis {
        favorites: Some(vec![
            "thumbsup_tone2".into(),
            "joy".into(),
            "thumbs_up".into(),
        ]),
        ..Default::default()
    }));
    let effects = app.dispatch(Action::FavoriteEmoji("thumbsup".into()));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::SetFavoriteEmojis(kept)))]
            if kept == &["joy"]
    ));
    assert_eq!(app.state.discord_emojis.favorites, ["joy"]);
}

/// Fake Nitro's links can't be reactions: the picker for one keeps locked
/// what this account may not use.
#[test]
#[cfg(feature = "discord")]
fn fake_nitro_unlocks_no_emoji_for_a_reaction() {
    use crate::extras::{FakeNitro, test_fake_nitro};
    let app = without_nitro();
    test_fake_nitro(FakeNitro {
        on: true,
        ..FakeNitro::OFF
    });
    let usable: Vec<(String, bool)> = app
        .reaction_emoji_sets()
        .into_iter()
        .flat_map(|set| set.emoji)
        .map(|emoji| (emoji.text, emoji.usable))
        .collect();
    assert_eq!(
        usable,
        [
            (":talk:".into(), true),
            (":dance:".into(), false),
            (":party:".into(), false)
        ]
    );
}

/// Better GIF Picker opens on the favourites, all of them: the last search
/// was left filtering them.
#[test]
#[cfg(feature = "discord")]
fn the_favourite_gifs_open_unfiltered_by_the_last_search() {
    let mut app = without_nitro();
    app.dispatch(Action::OpenGifs);
    app.dispatch(Action::SearchGifCategory("happy".into()));
    app.apply(Event::Gifs {
        provider: None,
        query: Some("happy".into()),
        result: Ok(vec![]),
    });
    app.dispatch(Action::CloseGifs);
    crate::compose_plus::set(crate::compose_plus::Config {
        gif_favorites: true,
        ..Default::default()
    });
    app.dispatch(Action::OpenGifs);
    assert_eq!(app.state.gifs.view, GifView::Favorites);
    assert_eq!(app.state.gifs.query, "");
    // What filters the favourites themselves stays for next time.
    app.dispatch(Action::SearchGifs("cat".into()));
    app.dispatch(Action::CloseGifs);
    app.dispatch(Action::OpenGifs);
    crate::compose_plus::set(crate::compose_plus::Config::default());
    assert_eq!(app.state.gifs.query, "cat");
}

/// GIF Provider changed with the picker closed on a search: it said nothing
/// matched, having asked nobody.
#[cfg(all(feature = "test-fixtures", feature = "discord"))]
#[test]
fn a_search_left_open_asks_the_new_gif_provider() {
    use crate::image_extras::{GifProvider, set_gif_provider};
    let mut app = without_nitro();
    app.dispatch(Action::OpenGifs);
    app.dispatch(Action::SearchGifCategory("happy".into()));
    app.apply(Event::Gifs {
        provider: None,
        query: Some("happy".into()),
        result: Ok(vec![crate::chat::Gif::default()]),
    });
    app.dispatch(Action::CloseGifs);
    set_gif_provider(Some((GifProvider::Tenor, "key".into())));
    let asked = app.dispatch(Action::OpenGifs);
    set_gif_provider(None);
    assert!(asked.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::Gifs(Some(query)))) if query == "happy"
    )));
    assert!(app.state.gifs.loading);
}

/// An account with Nitro.
#[cfg(feature = "discord")]
fn with_nitro() -> backcord_discord::service::Account {
    backcord_discord::service::Account {
        username: String::new(),
        name: "Alice".into(),
        avatar: String::new(),
        decoration: None,
        nameplate: None,
        premium_type: 2,
        mfa_enabled: false,
        has_email: true,
        nsfw_allowed: false,
        nsfw_commands_in_dms: false,
        premium_group: 0,
        reaction_notifications: 0,
        convert_emoticons: true,
        email_verified: false,
        required_action: None,
        typing_style: None,
        auth_session: None,
    }
}

/// An account with Nitro in `servers` servers of `each` emoji, some of one
/// name, the last server's channel open.
#[cfg(feature = "discord")]
fn many_emoji(servers: usize, each: usize) -> Application {
    use backcord_discord::{
        ready::{Emoji, Server},
        service::Snapshot,
    };
    let names = ["smile", "Smirk", "POGGERS", "wave_hi", "bigSmile", "cat"];
    let mut app = connected();
    app.discord = Some(Arc::new(Snapshot {
        user_id: Some("1".into()),
        account: Some(with_nitro()),
        servers: (0..servers)
            .map(|server| {
                MarkedServer::from(Server {
                    id: format!("{}", 100 + server),
                    name: format!("Server {server}"),
                    emojis: Arc::new(
                        (0..each)
                            .map(|at| Emoji {
                                id: format!("{}", 1_400_000_000_000_000_000 + server * each + at),
                                name: match at % 7 {
                                    6 => names[at % names.len()].to_owned(),
                                    kind => format!("{}{at}", names[kind]),
                                },
                                animated: at % 3 == 0,
                                available: at % 11 != 0,
                            })
                            .collect(),
                    ),
                    ..Default::default()
                })
            })
            .collect(),
        ..Default::default()
    }));
    app.state.selected = Some(format!("discord:{}:1", 99 + servers));
    app
}

/// The usable emoji as they were once listed: every server's copied, then
/// those that aren't usable left out.
#[cfg(feature = "discord")]
fn copied_usable(app: &Application) -> Vec<crate::chat::EmojiSet> {
    app.emoji_sets()
        .into_iter()
        .map(|mut set| {
            set.emoji.retain(|emoji| emoji.usable);
            set
        })
        .filter(|set| !set.emoji.is_empty())
        .collect()
}

/// What a `:name` suggested as once worked out, from [`copied_usable`]: each
/// one's key, name, picture and server.
#[cfg(feature = "discord")]
fn copied_suggestions(
    app: &Application,
    query: &str,
    limit: usize,
) -> Vec<(String, String, Option<String>, Option<String>)> {
    let sets = copied_usable(app);
    let query = query.to_lowercase();
    let rank = |name: &str| {
        let lower = name.to_lowercase();
        if lower == query {
            Some(0)
        } else if lower.starts_with(&query) {
            Some(1)
        } else if lower.contains(&query) {
            Some(2)
        } else {
            None
        }
    };
    let mut found = Vec::new();
    for emoji in sets.iter().flat_map(|set| &set.emoji) {
        let name = emoji.text.trim_matches(':');
        if let Some(rank) = rank(name) {
            found.push((
                rank,
                false,
                name.to_owned(),
                crate::emoji::custom_key(emoji),
            ));
        }
    }
    for emoji in crate::emoji::table::iter().filter(|emoji| crate::emoji::offered(emoji, |_| true))
    {
        if let Some((rank, code)) = emoji
            .shortcodes()
            .filter_map(|code| Some((rank(code)?, code)))
            .min_by_key(|(rank, _)| *rank)
        {
            found.push((rank, true, code.to_owned(), emoji.as_str().to_owned()));
        }
    }
    found.sort_by_key(|(rank, unicode, ..)| (*rank, *unicode));
    found
        .into_iter()
        .take(limit)
        .map(|(_, _, name, key)| {
            let custom = key.split_once(':').and_then(|(_, id)| {
                sets.iter()
                    .flat_map(|set| set.emoji.iter().map(move |emoji| (set, emoji)))
                    .find(|(_, emoji)| emoji.id == id)
            });
            let picture = custom.map(|(_, emoji)| emoji.picture.clone());
            let server = custom.map(|(set, _)| set.server.clone());
            (key, format!(":{name}:"), picture, server)
        })
        .collect()
}

/// [`copied_suggestions`], as the window asks for them now.
#[cfg(feature = "discord")]
fn suggested(
    app: &Application,
    query: &str,
    limit: usize,
) -> Vec<(String, String, Option<String>, Option<String>)> {
    crate::emoji::suggestions(query, app.usable_emoji(), |_| true, limit)
        .into_iter()
        .map(|one| {
            let picture = one.custom.and_then(|custom| {
                crate::discord::custom_emoji_picture(custom.id, custom.animated)
            });
            let server = one.custom.map(|custom| custom.server.to_owned());
            (one.found.key, one.found.name, picture, server)
        })
        .collect()
}

/// A `:name` suggests the same emoji in the same order, with their pictures
/// and servers, as with every server's emoji copied first.
#[test]
#[cfg(feature = "discord")]
fn a_colon_word_suggests_as_with_every_emoji_copied() {
    let mut app = many_emoji(5, 40);
    for nitro in [true, false] {
        if !nitro {
            let mut snapshot = (**app.discord.as_ref().expect("the account")).clone();
            snapshot.account = None;
            app.discord = Some(Arc::new(snapshot));
        }
        for query in ["smi", "SMI", "smile", "pog", "_h", "2", "cat", "zzz"] {
            for limit in [10, 80] {
                assert_eq!(
                    suggested(&app, query, limit),
                    copied_suggestions(&app, query, limit),
                    "{query}, {limit}, Nitro: {nitro}"
                );
            }
        }
    }
    assert!(
        suggested(&app, "smi", 10)
            .iter()
            .any(|(.., server)| server.as_deref() == Some("Server 4")),
        "without Nitro, the open server's"
    );
}

/// The usable emoji are those the picker shows as usable, in its order,
/// whatever this account has and wherever it writes.
#[test]
#[cfg(feature = "discord")]
fn the_usable_emoji_are_the_pickers_usable_ones() {
    use crate::extras::{FakeNitro, test_fake_nitro};
    let mut app = many_emoji(3, 20);
    let same = |app: &Application| {
        let copied: Vec<_> = copied_usable(app)
            .into_iter()
            .flat_map(|set| {
                set.emoji
                    .into_iter()
                    .map(move |emoji| (emoji, set.server.clone()))
            })
            .map(|(emoji, server)| {
                let name = emoji.text.trim_matches(':').to_owned();
                (name, emoji.id, emoji.animated, server)
            })
            .collect();
        let usable: Vec<_> = app
            .usable_emoji()
            .map(|emoji| {
                let (name, id) = (emoji.name.to_owned(), emoji.id.to_owned());
                (name, id, emoji.animated, emoji.server.to_owned())
            })
            .collect();
        assert_eq!(usable, copied);
        usable.len()
    };
    let all = same(&app);
    app.state.selected = Some("dm".into());
    assert_eq!(same(&app), all, "Nitro's go anywhere");
    let mut snapshot = (**app.discord.as_ref().expect("the account")).clone();
    snapshot.account = None;
    app.discord = Some(Arc::new(snapshot));
    assert_eq!(same(&app), 0, "none in a DM without it");
    app.state.selected = Some("discord:101:1".into());
    assert!(same(&app) > 0, "the open server's still ones");
    test_fake_nitro(FakeNitro {
        on: true,
        ..FakeNitro::OFF
    });
    assert_eq!(same(&app), all);
    test_fake_nitro(FakeNitro::OFF);
}

/// A quick reaction's place is kept, never whether it may be used: another
/// room, Nitro come, the servers in another order, an emoji taken away.
#[test]
#[cfg(feature = "discord")]
fn an_emoji_known_by_id_follows_every_change() {
    use crate::extras::{FakeNitro, test_fake_nitro};
    let mut app = without_nitro();
    let usable = |app: &Application| {
        for id in ["5", "6", "7", "404"] {
            let ids = HashSet::from([id]);
            assert_eq!(
                app.known_emoji(id),
                app.emoji_by_id(&ids).into_iter().next(),
                "{id}"
            );
        }
        ["5", "6", "7"].map(|id| app.known_emoji(id).is_some_and(|emoji| emoji.usable))
    };
    app.remember_reaction_uses(HashMap::from([("party:6".to_owned(), 3)]));
    assert_eq!(usable(&app), [true, false, false]);
    assert_eq!(app.frequent_reactions(1), ["👍"]);
    app.state.selected = Some("discord:20:1".into());
    assert_eq!(usable(&app), [false, true, false], "in the other server");
    assert_eq!(app.frequent_reactions(1), ["party:6"]);
    app.state.selected = Some("discord:10:21".into());
    assert_eq!(usable(&app), [true, false, false]);
    // Nitro comes.
    let mut snapshot = (**app.discord.as_ref().expect("the account")).clone();
    snapshot.account = Some(with_nitro());
    app.discord = Some(Arc::new(snapshot.clone()));
    assert_eq!(usable(&app), [true; 3]);
    assert_eq!(app.frequent_reactions(1), ["party:6"]);
    // The servers in another order, then its emoji kept but not usable.
    snapshot.servers.reverse();
    app.discord = Some(Arc::new(snapshot.clone()));
    assert_eq!(usable(&app), [true; 3]);
    let elsewhere = Arc::make_mut(&mut snapshot.servers[0].server);
    let mut emojis = (*elsewhere.emojis).clone();
    emojis[0].available = false;
    elsewhere.emojis = Arc::new(emojis);
    app.discord = Some(Arc::new(snapshot.clone()));
    assert_eq!(usable(&app), [true, false, true]);
    assert!(app.known_emoji("6").is_none());
    assert_eq!(app.frequent_reactions(1), ["👍"]);
    // Nitro goes; Fake Nitro shows them, but not as reactions.
    snapshot.account = None;
    app.discord = Some(Arc::new(snapshot));
    assert_eq!(usable(&app), [true, false, false]);
    test_fake_nitro(FakeNitro {
        on: true,
        ..FakeNitro::OFF
    });
    assert_eq!(usable(&app), [true, false, true]);
    test_fake_nitro(FakeNitro::OFF);
    app.discord = None;
    assert_eq!(usable(&app), [false; 3], "signed out");
}

/// What a letter of a `:name`, a colon that closes none and the hover bar's
/// quick reactions cost with 100 servers of 100 emoji: with every one copied
/// or looked through, as they were, and as they are.
#[test]
#[cfg(feature = "discord")]
#[ignore = "measures what emoji cost; run it by name with --ignored --nocapture"]
fn emoji_typing_cost() {
    use std::hint::black_box;
    let mut app = many_emoji(100, 100);
    let ids: Vec<String> = (0..3)
        .map(|at| format!("{}", 1_400_000_000_000_009_000_u64 + at * 300 + 1))
        .collect();
    app.remember_reaction_uses(
        ids.iter()
            .map(|id| (format!("smile:{id}"), 1000))
            .chain((0..200).map(|at| (format!("gone:{at}"), at)))
            .collect(),
    );
    assert!(ids.iter().all(|id| app.known_emoji(id).is_some()));
    let rows = [
        (
            "`:smi`",
            median(60, || drop(black_box(copied_suggestions(&app, "smi", 80)))),
            median(60, || drop(black_box(suggested(&app, "smi", 80)))),
        ),
        (
            "`note:`",
            median(60, || drop(black_box(copied_usable(&app)))),
            median(60, || {
                black_box(crate::emoji::typed("note:", 5, app.usable_emoji()));
            }),
        ),
        (
            "3 quick reactions",
            median(200, || {
                let mut used: Vec<_> = app.reaction_uses.iter().collect();
                used.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
                black_box(&used);
                let snapshot = app.discord.as_ref().expect("the account");
                for id in &ids {
                    // Whether it may be used, then its picture.
                    black_box(
                        snapshot
                            .servers
                            .iter()
                            .find_map(|server| server.emojis.iter().find(|emoji| emoji.id == *id)),
                    );
                    black_box(app.emoji_by_id(&HashSet::from([id.as_str()])));
                }
            }),
            median(200, || {
                black_box(app.frequent_reactions(3));
                for id in &ids {
                    black_box(app.known_emoji(id));
                }
            }),
        ),
    ];
    eprintln!("100 servers of 100 emoji (median, as it was and as it is):");
    for (what, was, is) in rows {
        eprintln!("  {what:<18} {was:>12?} {is:>12?}");
    }
}

/// A GIF sent as a reply left the reply in the composer, and the next
/// message went as one too.
#[cfg(feature = "discord")]
#[test]
fn a_gif_takes_the_reply_with_it() {
    let (mut app, room) = super::slash_commands::in_discord_channel();
    app.apply(Event::Timeline {
        room: room.clone(),
        messages: timeline(vec![message("d:500", false)]),
    });
    let pick = |insert| Action::PickGif {
        url: "https://klipy.com/gifs/cat".into(),
        insert,
    };
    app.dispatch(Action::Reply("d:500".into()));
    app.dispatch(pick(true));
    assert!(
        app.state.compose.contains_key(&room),
        "only put in the text"
    );
    let effects = app.dispatch(pick(false));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Send { reply: Some(item), .. }) if item == "d:500"
    )));
    assert!(!app.state.compose.contains_key(&room));
    app.apply(Event::SendResult {
        room: room.clone(),
        body: "https://klipy.com/gifs/cat".into(),
        result: Err("no"),
    });
    assert!(app.state.compose.contains_key(&room), "to try again");
}
