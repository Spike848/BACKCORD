//! GIF Collections as tags: the chips over Favorites, a GIF's list of ticks
//! in the picker and in a message's menu, and a tag's new name.

use std::sync::Arc;

use backcord_core::{
    application::GifView,
    chat::{Attachment, ChatMessage, FavoriteGif, Gif},
};
use iced::{Point, keyboard::Modifiers};

use super::{change, preview, shows};
use crate::{
    app::{App, Message},
    controls::Check,
    field,
    menus::{self, Menu, MenuAct},
    picker::{Event, Tab, Target, kit::Way},
};

const CAT: &str = "https://klipy.com/gifs/cat";
const DOG: &str = "https://klipy.com/gifs/dog";
const LONE: &str = "https://klipy.com/gifs/lone";

fn gif(url: &str) -> Gif {
    Gif {
        url: url.into(),
        src: format!("{url}.webp"),
        width: 200,
        height: 200,
        ..Gif::default()
    }
}

/// Two collections, and three favourites, the cat the newest.
fn favorites_open() -> (App, tempfile::TempDir) {
    let (mut app, folder) = super::server::discord_server(0, |_, _| {});
    app.layout.prefs.gif_collections_on = Some(true);
    app.layout.prefs.gif_collections = vec![
        ("Animals".into(), vec![CAT.into(), DOG.into()]),
        ("Sleepy".into(), vec![CAT.into()]),
    ];
    change(&mut app, |state| {
        state.selected = Some("discord:10:11".into());
        state.room_ready = true;
    });
    let _ = app.update(Message::OpenPicker(Target::Composer, Tab::Gifs));
    change(&mut app, |state| {
        let kept = [LONE, DOG, CAT].into_iter().zip(1..);
        state.favorite_gifs = Some(
            kept.map(|(url, order)| FavoriteGif {
                order,
                ..FavoriteGif::of(&gif(url), &[])
            })
            .collect(),
        );
        state.favorite_gifs_changed += 1;
        state.gifs.view = GifView::Favorites;
        state.gifs.loading = false;
    });
    (app, folder)
}

fn picked(app: &mut App, event: Event) {
    let _ = app.update(Message::Picker(event));
}

/// The GIFs in the grid, in its order.
fn grid(app: &App) -> Vec<&str> {
    let picker = app.win.picker.get().expect("open");
    (0..).map_while(|index| picker.gif_url(index)).collect()
}

#[test]
fn chips_show_a_tag_several_together_or_the_gifs_without_one() {
    let (mut app, _folder) = favorites_open();
    assert_eq!(grid(&app), [CAT, DOG, LONE]);
    assert!(shows(&app, "Animals (2)") && shows(&app, "Untagged"));
    picked(&mut app, Event::Collection(Some(0)));
    assert_eq!(grid(&app), [CAT, DOG]);
    app.modifiers = Modifiers::CTRL;
    picked(&mut app, Event::Collection(Some(1)));
    assert_eq!(grid(&app), [CAT], "in both");
    app.modifiers = Modifiers::empty();
    assert!(!shows(&app, "Rename"), "not of two at once");
    picked(&mut app, Event::Untagged);
    assert_eq!(grid(&app), [LONE]);
    picked(&mut app, Event::Collection(None));
    assert_eq!(grid(&app).len(), 3);
}

#[test]
fn a_gifs_list_ticks_its_tags_and_makes_a_new_one() {
    let (mut app, folder) = favorites_open();
    picked(&mut app, Event::Tags(1));
    let checks = |app: &App| {
        let menu = app.win.menu.as_ref().expect("the list");
        menu.rows.iter().map(|row| row.check).collect::<Vec<_>>()
    };
    assert!(checks(&app) == [Check::Box(true), Check::Box(false), Check::None]);
    let _ = app.update(Message::Menu(menus::Event::Choose(1)));
    assert!(checks(&app)[1] == Check::Box(true), "it stays open");
    assert_eq!(app.layout.prefs.gif_collections[1].1, [CAT, DOG]);
    let _ = app.update(Message::Menu(menus::Event::Choose(2)));
    assert!(app.win.menu.is_none() && app.win.picker.is_open());
    assert_eq!(app.layout.prefs.gif_collections[2].1, [DOG]);
    crate::layout::flush(folder.path());
    let stored = std::fs::read(folder.path().join("layout.json")).expect("kept");
    let stored: serde_json::Value = serde_json::from_slice(&stored).expect("read");
    assert_eq!(stored["gif_collections"][1][1][1], DOG);
    // Off, a right click opens nothing.
    app.layout.prefs.gif_collections_on = None;
    picked(&mut app, Event::Tags(1));
    assert!(app.win.menu.is_none());
}

#[test]
fn a_tag_takes_the_name_written_in_the_search() {
    let (mut app, _folder) = favorites_open();
    let named = |app: &mut App, name: &str, save: bool| {
        picked(app, Event::RenameCollection(0));
        assert!(shows(app, "Save") && !shows(app, "+ New"));
        let picker = app.win.picker.get_mut().expect("open");
        assert_eq!(picker.field.text(), "Animals");
        picker.field.reset(name);
        picked(app, Event::NameCollection(save));
        app.layout.prefs.gif_collections[0].0.clone()
    };
    assert_eq!(named(&mut app, "Pets", false), "Animals", "cancelled");
    assert_eq!(named(&mut app, "Pets", true), "Pets");
    assert_eq!(app.layout.prefs.gif_collections[0].1, [CAT, DOG]);
    assert!(shows(&app, "Pets (2)"));
}

#[test]
fn enter_while_renaming_keeps_the_name_and_sends_no_gif() {
    let (mut app, _folder) = favorites_open();
    picked(&mut app, Event::Step(Way::Down));
    let keyed = |app: &App| app.win.picker.get().expect("open").pointed();
    assert_eq!(keyed(&app), Some(0));
    picked(&mut app, Event::RenameCollection(0));
    picked(&mut app, Event::Step(Way::Down));
    assert_eq!(keyed(&app), None);
    let write = |app: &mut App, name: &str| {
        let picker = app.win.picker.get_mut().expect("open");
        picker.field.reset(name);
        picked(app, Event::Field(field::Event::Send));
    };
    write(&mut app, "Sleepy");
    assert!(shows(&app, "Another collection has this name."));
    write(&mut app, "Pets");
    assert!(!shows(&app, "Another collection has this name."));
    assert_eq!(app.layout.prefs.gif_collections[0].0, "Pets");
    assert!(app.win.picker.is_open(), "a GIF sent would close it");
}

#[test]
fn a_gif_found_says_it_is_starred_and_is_though_the_results_went() {
    let (mut app, _folder) = favorites_open();
    const NEW: &str = "https://klipy.com/gifs/new";
    change(&mut app, |state| {
        state.gifs.view = GifView::Trending;
        state.gifs.results = vec![gif(NEW)];
    });
    picked(&mut app, Event::Tags(0));
    assert!(shows(&app, "A GIF with a tag is a favorite too"));
    change(&mut app, |state| state.gifs.results.clear());
    // Under the line that says so.
    let _ = app.update(Message::Menu(menus::Event::Choose(1)));
    assert_eq!(app.layout.prefs.gif_collections[0].1, [CAT, DOG, NEW]);
    assert!(app.client.state().is_favorite_gif(NEW));
    // A favourite's list has nothing to say.
    change(&mut app, |state| state.gifs.view = GifView::Favorites);
    picked(&mut app, Event::Tags(1));
    assert_eq!(app.win.menu.as_ref().map(|menu| menu.rows.len()), Some(3));
}

#[test]
fn a_messages_gif_is_tagged_from_its_menu_and_starred() {
    let (mut app, _folder) = preview();
    app.layout.prefs.gif_collections = vec![("Animals".into(), Vec::new())];
    change(&mut app, |state| {
        state.preview = false;
        state.account = Some("1".into());
        state.favorite_gifs = Some(Vec::new());
        state.messages = Arc::new(vec![Arc::new(ChatMessage {
            item: "i0".into(),
            attachments: vec![Attachment {
                image: true,
                gif: Some(gif(CAT)),
                ..Attachment::default()
            }],
            ..ChatMessage::default()
        })]);
    });
    let mut rows = Vec::new();
    crate::picker::gif_tags::media_row(&mut app, &mut rows, "i0", 0);
    assert!(rows.is_empty(), "off until GIF Collections is on");
    app.layout.prefs.gif_collections_on = Some(true);
    crate::picker::gif_tags::media_row(&mut app, &mut rows, "i0", 0);
    assert!(rows.len() == 1 && rows[0].act == MenuAct::GifTag);
    assert_eq!(rows[0].submenu.len(), 2, "the collection and New Tag");
    app.win.menu = Some(Menu {
        item: Some("i0".into()),
        sub: Some(0),
        ..Menu::new(Point::ORIGIN, rows)
    });
    let _ = app.update(Message::Menu(menus::Event::SubChoose(0)));
    assert_eq!(app.layout.prefs.gif_collections[0].1, [CAT]);
    assert!(app.client.state().is_favorite_gif(CAT), "a favourite too");
}
