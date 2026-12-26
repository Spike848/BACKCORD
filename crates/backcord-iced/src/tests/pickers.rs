//! The expression picker: the custom emoji's pictures asked for and let go
//! of as the emoji grid scrolls and closes, and the keys, the rail's names,
//! the tooltips and the GIFs' Trending as a person uses them.

use std::sync::Arc;

use backcord_core::{
    application::{Action, GifView},
    backcord_discord::ready,
    chat::{Command, CustomStatus, DiscordCommand, Gif, Picture},
};
use iced::{
    Point, Rectangle, Size,
    keyboard::{self, key},
    mouse,
    widget::Id,
};
use iced_test::Simulator;

use super::{centred_in_button, change, hover_draws, interact, preview, shows};
use crate::{
    app::{App, Message},
    ctx::{Focus, Request},
    picker::{Event, Tab, Target, kit::FIELD},
};

/// The test server's #general open, and the composer's picker on its GIFs.
fn gifs_open(app: &mut App) {
    change(app, |state| {
        state.selected = Some("discord:10:11".into());
        state.room_ready = true;
    });
    let _ = app.update(Message::OpenPicker(Target::Composer, Tab::Gifs));
    assert_eq!(
        app.win.picker.get().map(|picker| picker.tab),
        Some(Tab::Gifs)
    );
}

/// The picker's tabs: each name in the middle of its pill, the open one's
/// lit pill included.
#[test]
fn the_pickers_tabs_centre_their_names_in_their_pills() {
    let (mut app, _folder) = super::server::discord_server(0, |_, _| {});
    gifs_open(&mut app);
    for tab in ["GIFs", "Emoji", "Stickers"] {
        centred_in_button(&app, tab, true);
    }
}

/// The GIFs showing `view`, as the core says it.
fn gifs_view(app: &mut App, view: GifView, results: Vec<Gif>) {
    change(app, |state| {
        state.gifs.view = view;
        state.gifs.loading = false;
        state.gifs.results = results;
    });
}

/// Whether the picker asked for the keys to go back to its search.
fn keys_to_search(app: &App) -> bool {
    app.requests
        .iter()
        .any(|request| matches!(request, Request::Focus(Focus::Id(id)) if *id == FIELD))
}

/// The window on the test server holding `count` custom emoji, and their
/// pictures' addresses in the picker's order.
fn server_with_emoji(count: usize) -> (App, tempfile::TempDir, Vec<String>) {
    let (app, folder) = super::server::discord_server(0, |server, _| {
        server.emojis = Arc::new(
            (0..count)
                .map(|index| ready::Emoji {
                    id: format!("{}", 5000 + index),
                    name: format!("e{index:03}"),
                    animated: false,
                    available: true,
                })
                .collect(),
        );
    });
    let urls = app
        .client
        .app
        .emoji_sets()
        .into_iter()
        .flat_map(|set| set.emoji)
        .map(|emoji| emoji.picture)
        .collect();
    (app, folder, urls)
}

/// The pictures the core asked its backend for since `sent` was emptied,
/// each batch in its order.
fn asked(app: &App) -> Vec<Vec<String>> {
    app.client
        .sent
        .iter()
        .filter_map(|command| match command {
            Command::Discord(DiscordCommand::Pictures(urls)) => Some(urls.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn the_emoji_picker_asks_for_what_shows_first_and_lets_go_as_it_scrolls_and_closes() {
    let (mut app, _folder, urls) = server_with_emoji(400);
    assert_eq!(urls.len(), 400);
    // The account's status wears a custom emoji, which its card shows.
    let status = backcord_core::discord::emoji_picture("9999").expect("a picture");
    change(&mut app, |state| {
        state.online = true;
        state.custom_status = Some(CustomStatus {
            emoji_id: Some("9999".into()),
            text: "Out".into(),
            ..Default::default()
        });
        state
            .pictures
            .insert(status.clone(), Arc::new(Picture::default()));
    });
    app.client.sent.clear();
    let _ = app.update(Message::OpenPicker(Target::Composer, Tab::Emoji));
    let first = asked(&app);
    let first = first.first().expect("the grid's pictures asked for");
    assert_eq!(first[0], urls[0], "those in sight first");
    assert!(first.contains(&urls[60]), "and those a scroll away");
    assert!(!first.contains(&urls[399]), "not those far down");
    // They come.
    change(&mut app, |state| {
        for url in [&urls[0], &urls[1], &urls[399]] {
            state
                .pictures
                .insert(url.clone(), Arc::new(Picture::default()));
        }
    });
    let held = |app: &App, url: &String| app.client.state().pictures.contains_key(url);
    // Far down in Unicode's categories, the server's go but the one its
    // rail shows, and the status's stays.
    let _ = app.update(Message::Picker(Event::Jump(4)));
    assert!(!held(&app, &urls[1]) && !held(&app, &urls[399]));
    assert!(held(&app, &urls[0]), "the rail's");
    assert!(held(&app, &status), "the status's");
    // Back at the server's, the missing are asked for again.
    app.client.sent.clear();
    let _ = app.update(Message::Picker(Event::Jump(0)));
    assert_eq!(
        asked(&app).first().map(|urls| urls[0].clone()),
        Some(urls[1].clone())
    );
    // One picked for the custom status being written shows in its dialog.
    let picked = backcord_core::discord::emoji_picture("5002").expect("a picture");
    change(&mut app, |state| {
        state.status_editor = Some(backcord_core::application::StatusEditor {
            saving: false,
            error: None,
        });
        state
            .pictures
            .insert(picked.clone(), Arc::new(Picture::default()));
    });
    app.status.draft = Some(crate::status::Draft {
        emoji: Some("e002:5002".into()),
        ..Default::default()
    });
    // Closed, every custom emoji goes but what the window shows elsewhere.
    let _ = crate::picker::close_picker(&mut app);
    assert!(!held(&app, &urls[0]));
    assert!(held(&app, &status), "the status's");
    assert!(held(&app, &picked), "the one picked for the status");
}

/// A click on a section's heading folds it to that heading, kept for the
/// next time, and the rail opens it again.
#[test]
fn a_pickers_section_folds_on_its_heading_and_the_rail_opens_it() {
    let (mut app, _folder, _) = server_with_emoji(60);
    let _ = app.update(Message::OpenPicker(Target::Composer, Tab::Emoji));
    let height = |app: &App| {
        let picker = app.win.picker.get().expect("open");
        picker.emoji_tab().expect("the emoji").height()
    };
    let fold = |app: &App, index| {
        let picker = app.win.picker.get().expect("open");
        picker.emoji_tab().expect("the emoji").fold_of(index)
    };
    // The server's section is the first: nothing is a favourite here.
    let (open, (key, folded)) = (height(&app), fold(&app, 0).expect("a section"));
    assert!(key.starts_with("emoji/") && !folded, "{key}");
    app.requests.clear();
    let _ = app.update(Message::Picker(Event::Fold(0)));
    assert_eq!(app.layout.prefs.folded_picker, std::slice::from_ref(&key));
    assert_eq!(fold(&app, 0), Some((key.clone(), true)));
    let shut = height(&app);
    assert!(shut < open, "{shut} is under {open}");
    // Closed and opened again, it's still folded.
    let _ = crate::picker::close_picker(&mut app);
    let _ = app.update(Message::OpenPicker(Target::Composer, Tab::Emoji));
    assert_eq!(height(&app), shut);
    // The rail opens it.
    let _ = app.update(Message::Picker(Event::Jump(0)));
    assert_eq!(fold(&app, 0), Some((key, false)));
    assert_eq!(height(&app), open);
    assert!(app.layout.prefs.folded_picker.is_empty());
}

#[test]
fn ctrl_g_closes_the_gif_picker_its_search_passing_it_on() {
    let (mut app, _folder) = super::server::discord_server(0, |_, _| {});
    gifs_open(&mut app);
    let g = keyboard::Key::Character("g".into());
    let mut passed = Vec::new();
    interact(&mut app, |ui| {
        ui.click(Id::new(FIELD)).expect("the GIFs' search");
        passed = ui.simulate([iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: g.clone(),
            modified_key: g.clone(),
            physical_key: key::Physical::Code(key::Code::KeyG),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::CTRL,
            repeat: false,
            text: None,
        })]);
    });
    assert_eq!(
        passed,
        [iced::event::Status::Ignored],
        "the field passes it on"
    );
    let on_g = key::Physical::Code(key::Code::KeyG);
    let _ = app.update(Message::Pressed(g, keyboard::Modifiers::CTRL, on_g, None));
    assert!(app.win.picker.get().is_none(), "Ctrl+G closed it");
    // A Russian layout's key in G's place closes it as it opened it.
    gifs_open(&mut app);
    let pe = keyboard::Key::Character("п".into());
    let _ = app.update(Message::Pressed(pe, keyboard::Modifiers::CTRL, on_g, None));
    assert!(
        app.win.picker.get().is_none(),
        "the key in G's place closed it"
    );
}

/// The picker grows out of its button as Phoenix's does, and its state goes
/// at once: only its last drawing closes.
#[test]
fn the_picker_opens_as_a_popup_and_goes_at_once() {
    let (mut app, _folder) = preview();
    let _ = app.update(Message::OpenPicker(Target::Composer, Tab::Emoji));
    assert_eq!(app.popups_moving().len(), 1, "opening");
    assert!(app.win.picker.is_open());
    let _ = app.update(Message::Picker(Event::Close));
    assert!(app.popups_moving().is_empty(), "gone at once");
}

#[test]
fn a_click_in_the_picker_leaves_the_keys_with_its_search() {
    let (mut app, _folder) = preview();
    let _ = app.update(Message::OpenPicker(Target::Composer, Tab::Emoji));
    // A press on its foot, which takes no click itself.
    let pressed: Vec<Message> = {
        let mut ui = Simulator::with_size(Default::default(), app.shell.frame, app.view());
        ui.click("Pick an emoji for your message.")
            .expect("the foot");
        ui.into_messages().collect()
    };
    assert!(
        pressed
            .iter()
            .any(|message| matches!(message, Message::Picker(Event::Pressed))),
        "the picker hears the press"
    );
    assert!(
        !pressed
            .iter()
            .any(|message| matches!(message, Message::Picker(Event::Close))),
        "and nothing under it does"
    );
    for event in [Event::Pressed, Event::Jump(1), Event::Star(1)] {
        app.requests.clear();
        let _ = crate::picker::picker_event(&mut app, event.clone());
        assert!(keys_to_search(&app), "{event:?} gives the keys back");
    }
    let _ = app.update(Message::Nothing);
    assert!(app.win.picker.is_open(), "and it stays open");
}

#[test]
fn trending_gifs_keep_their_search_out_of_sight_so_typing_searches() {
    let (mut app, _folder) = super::server::discord_server(0, |_, _| {});
    gifs_open(&mut app);
    app.client.dispatch(Action::ShowGifs(GifView::Trending));
    gifs_view(&mut app, GifView::Trending, Vec::new());
    assert!(shows(&app, "Trending GIFs"));
    let mut ui = Simulator::with_size(Default::default(), app.shell.frame, app.view());
    let field = ui
        .find(Id::new(FIELD))
        .expect("the search, there to type into")
        .bounds();
    let title = ui.find("Trending GIFs").expect("the title").bounds();
    assert!(
        field.contains(title.center()),
        "under the title: {field:?} {title:?}"
    );
    drop(ui);
    // The search leaves Trending, whose header goes: the field keeps the keys.
    app.requests.clear();
    let _ = crate::picker::picker_event(&mut app, Event::SearchDue(99));
    assert!(!keys_to_search(&app), "a search overtaken asks nothing");
    let _ = crate::picker::picker_event(&mut app, Event::Field(crate::field::Event::Send));
    assert!(keys_to_search(&app), "the search keeps the keys");
}

#[test]
fn the_rail_names_the_section_under_the_pointer_at_the_foot() {
    let (mut app, _folder, _) = server_with_emoji(3);
    gifs_open(&mut app);
    let _ = app.update(Message::Picker(Event::Tab(Tab::Emoji)));
    let hint = "Pick an emoji for your message.";
    assert!(shows(&app, hint));
    // The pointer down the rail, under the search, comes onto each
    // section's button in turn.
    let hovered: Vec<Message> = {
        let mut ui = Simulator::with_size(Default::default(), app.shell.frame, app.view());
        let field = ui.find(Id::new(FIELD)).expect("the search").bounds();
        for down in (10..200).step_by(40) {
            let at = Point::new(field.x + 14.0, field.y + field.height + down as f32);
            ui.point_at(at);
            ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved {
                position: at,
            })]);
        }
        ui.into_messages().collect()
    };
    let mut named = Vec::new();
    for message in hovered {
        let on = matches!(message, Message::Picker(Event::RailHover(_)));
        let _ = app.update(message);
        if on {
            assert!(!shows(&app, hint), "a section named in the hint's place");
            named.extend(
                ["Smileys & emotion", "People & body"]
                    .into_iter()
                    .filter(|name| shows(&app, name)),
            );
        }
    }
    assert!(
        named.contains(&"Smileys & emotion") && named.contains(&"People & body"),
        "{named:?}"
    );
    let _ = app.update(Message::Picker(Event::RailLeft(4)));
    assert!(shows(&app, hint), "and the hint again once it leaves");
}

#[test]
fn the_gifs_back_and_star_say_what_they_do_under_the_pointer() {
    let (mut app, _folder) = super::server::discord_server(0, |_, _| {});
    gifs_open(&mut app);
    gifs_view(&mut app, GifView::Trending, Vec::new());
    {
        let mut ui = Simulator::with_size(Default::default(), app.shell.frame, app.view());
        let title = ui
            .find("Trending GIFs")
            .expect("the title")
            .visible_bounds()
            .expect("in view");
        let back = Point::new(title.x - 8.0 - 17.0, title.center_y());
        let above = Rectangle::new(
            Point::new(back.x - 12.0, back.y - 17.0 - 34.0),
            Size::new(24.0, 24.0),
        );
        assert!(hover_draws(&mut ui, back, above), "Back's tooltip");
    }
    let gif = Gif {
        url: "https://klipy.com/gifs/1".into(),
        src: "https://static.klipy.com/1.webp".into(),
        width: 200,
        height: 200,
        ..Default::default()
    };
    gifs_view(&mut app, GifView::Search, vec![gif]);
    let _ = app.update(Message::Picker(Event::Hover(0)));
    let mut ui = Simulator::with_size(Default::default(), app.shell.frame, app.view());
    let field = ui.find(Id::new(FIELD)).expect("the search").bounds();
    // The first GIF's corner, 12 px into the grid under the header.
    let (left, grid) = (field.x - 8.0 - 34.0 - 16.0, field.center_y() + 17.0 + 12.0);
    let star = Point::new(left + 12.0 + 231.0 - 4.0 - 16.0, grid + 12.0 + 4.0 + 16.0);
    let above = Rectangle::new(
        Point::new(star.x - 10.0, star.y - 16.0 - 30.0),
        Size::new(20.0, 20.0),
    );
    assert!(hover_draws(&mut ui, star, above), "the star's tooltip");
}

#[test]
fn the_emoji_pickers_animated_emoji_play_in_their_cells_until_it_closes() {
    let (mut app, _folder) = super::server::discord_server(0, |server, _| {
        server.emojis = Arc::new(vec![
            ready::Emoji {
                id: "6001".into(),
                name: "party".into(),
                animated: true,
                available: true,
            },
            ready::Emoji {
                id: "6002".into(),
                name: "calm".into(),
                animated: false,
                available: true,
            },
        ]);
    });
    app.layout.prefs.animate = crate::layout::Animate::Always;
    let party = super::animated_emoji();
    let calm = Arc::new(Picture {
        width: 64,
        height: 64,
        rgba: backcord_core::chat::Pixels::new(64, 64, vec![200; 64 * 64 * 4]),
        ..Default::default()
    });
    let _ = app.update(Message::OpenPicker(Target::Composer, Tab::Emoji));
    let emoji: Vec<_> = app
        .client
        .app
        .emoji_sets()
        .into_iter()
        .flat_map(|set| set.emoji)
        .collect();
    assert_eq!(emoji.len(), 2);
    change(&mut app, |state| {
        for emoji in emoji {
            let picture = if emoji.animated { &party } else { &calm };
            state.pictures.insert(emoji.picture, picture.clone());
        }
    });
    let playing = |app: &App| {
        super::redraw(app);
        app.win
            .picker
            .get()
            .and_then(|picker| picker.emoji_tab())
            .map(|tab| tab.players().keys())
            .unwrap_or_default()
    };
    let keys = playing(&app);
    assert_eq!(keys.len(), 1, "the animated one plays, the still doesn't");
    assert_eq!(keys[0].0, Arc::as_ptr(&party) as usize);
    // Held still by Animate's Never, it has no player.
    app.layout.prefs.animate = crate::layout::Animate::Never;
    assert!(playing(&app).is_empty());
    app.layout.prefs.animate = crate::layout::Animate::Always;
    assert_eq!(playing(&app).len(), 1);
    // Closed, nothing holds its picture but this test: its player went
    // with the close, before the heap is given back and with no view
    // since, and the core let go of it.
    let _ = crate::picker::close_picker(&mut app);
    assert_eq!(Arc::strong_count(&party), 1, "its player went");
}

#[test]
fn the_pointed_animated_emoji_plays_at_the_pickers_foot_too() {
    let (mut app, _folder) = super::server::discord_server(0, |server, _| {
        server.emojis = Arc::new(vec![ready::Emoji {
            id: "6001".into(),
            name: "party".into(),
            animated: true,
            available: true,
        }]);
    });
    app.layout.prefs.animate = crate::layout::Animate::Always;
    let party = super::animated_emoji();
    let _ = app.update(Message::OpenPicker(Target::Composer, Tab::Emoji));
    let urls: Vec<String> = app
        .client
        .app
        .emoji_sets()
        .into_iter()
        .flat_map(|set| set.emoji)
        .map(|emoji| emoji.picture)
        .collect();
    change(&mut app, |state| {
        for url in urls {
            state.pictures.insert(url, party.clone());
        }
    });
    // The sizes the party plays at in the picker.
    let sizes = |app: &App| {
        super::redraw(app);
        let mut sizes: Vec<(u32, u32)> = app
            .win
            .picker
            .get()
            .and_then(|picker| picker.emoji_tab())
            .map(|tab| tab.players().keys())
            .unwrap_or_default()
            .into_iter()
            .map(|key| (key.1, key.2))
            .collect();
        sizes.sort_unstable();
        sizes
    };
    assert_eq!(sizes(&app).len(), 1, "its cell's");
    // Pointed at, it plays larger at the foot as well.
    let pointed = (0..8).find(|index| {
        let _ = app.update(Message::Picker(Event::Hover(*index)));
        sizes(&app).len() == 2
    });
    assert!(pointed.is_some(), "the foot's plays: {:?}", sizes(&app));
    assert!(sizes(&app).contains(&(26, 26)), "{:?}", sizes(&app));
    // Held still by Animate's Never, neither has a player.
    app.layout.prefs.animate = crate::layout::Animate::Never;
    assert!(sizes(&app).is_empty());
}

#[test]
fn the_skin_tone_chosen_tones_the_picker_and_what_it_places() {
    let (mut app, folder) = preview();
    let _ = app.update(Message::OpenPicker(Target::Composer, Tab::Emoji));
    let _ = app.update(Message::Picker(Event::Tones));
    let _ = app.update(Message::Picker(Event::Tone(4)));
    assert_eq!(app.layout.prefs.skin_tone, 4);
    let kept = crate::layout::Layout::read(folder.path());
    assert_eq!(kept.prefs.skin_tone, 4, "kept in layout.json");
    let search = |app: &mut App, text: &str| {
        interact(app, |ui| {
            ui.click(Id::new(FIELD)).expect("the picker's search");
            ui.typewrite(text);
        });
        interact(app, |ui| {
            ui.click(Id::new(FIELD)).expect("the picker's search");
            ui.tap_key(keyboard::Key::Named(key::Named::Enter));
        });
    };
    search(&mut app, "thumbs up");
    assert!(
        app.composer.draft.text().contains("👍🏾"),
        "{:?}",
        app.composer.draft.text()
    );
    // One without tones stays as it is; None takes the tone away.
    let _ = app.update(Message::Picker(Event::Tone(0)));
    interact(&mut app, |ui| {
        ui.click(Id::new(FIELD)).expect("the picker's search");
        ui.tap_key(keyboard::Key::Named(key::Named::Enter));
    });
    assert!(
        app.composer.draft.text().ends_with("👍"),
        "{:?}",
        app.composer.draft.text()
    );
}

/// A favourite found by a search shows its star lit, so a click on it isn't
/// taken for adding it, and the star follows the account's list.
#[test]
fn a_search_keeps_the_favourites_stars() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        state.discord_emojis.favorites = vec!["joy".into()];
    });
    let _ = app.update(Message::OpenPicker(Target::Composer, Tab::Emoji));
    interact(&mut app, |ui| {
        ui.click(Id::new(FIELD)).expect("the picker's search");
        ui.typewrite("joy");
    });
    let starred = |app: &App| {
        let picker = app.win.picker.get().expect("the picker");
        picker.emoji_tab().expect("the emoji").starred()
    };
    assert_eq!(starred(&app), ["😂"]);
    change(&mut app, |state| state.discord_emojis.favorites.clear());
    assert!(starred(&app).is_empty(), "taken out, its star goes");
}

#[test]
fn the_picker_stays_inside_a_short_window() {
    let (mut app, _folder) = preview();
    let _ = app.update(Message::OpenPicker(Target::Composer, Tab::Emoji));
    let picker = app.win.picker.get().expect("open");
    let own = picker.size();
    assert!((picker.fitted(900.0).height - own.height).abs() < 0.1);
    assert!((picker.fitted(400.0).height - 384.0).abs() < 0.1);
    assert!((picker.fitted(400.0).width - own.width).abs() < 0.1);
}

/// The arrows go from the search among the tiles, Enter picks the one they
/// chose, and typing goes back to the search.
#[test]
fn the_arrows_choose_an_emoji_and_enter_picks_it() {
    let (mut app, _folder) = preview();
    let _ = app.update(Message::OpenPicker(Target::Composer, Tab::Emoji));
    let press = |app: &mut App, named: key::Named| {
        interact(app, |ui| {
            ui.click(Id::new(FIELD)).expect("the picker's search");
            ui.tap_key(keyboard::Key::Named(named));
        });
    };
    let key = |app: &mut App, named: key::Named| {
        let _ = app.update(Message::Key(
            keyboard::Key::Named(named),
            keyboard::Modifiers::empty(),
        ));
    };
    let chosen = |app: &App| app.win.picker.get().and_then(|picker| picker.pointed());
    // Nothing chosen, Enter with no search picks nothing.
    press(&mut app, key::Named::Enter);
    assert_eq!(app.composer.draft.text(), "");
    key(&mut app, key::Named::ArrowRight);
    assert_eq!(chosen(&app), None, "the caret's, until Down goes in");
    key(&mut app, key::Named::ArrowDown);
    let first = chosen(&app).expect("the first emoji");
    key(&mut app, key::Named::ArrowRight);
    assert!(chosen(&app) > Some(first), "on to the next");
    key(&mut app, key::Named::ArrowLeft);
    assert_eq!(chosen(&app), Some(first));
    press(&mut app, key::Named::Enter);
    assert_ne!(app.composer.draft.text(), "", "Enter picks it");
    // Up from the top row leaves the grid.
    key(&mut app, key::Named::ArrowDown);
    key(&mut app, key::Named::ArrowUp);
    key(&mut app, key::Named::ArrowUp);
    assert_eq!(chosen(&app), None);
}

/// The search leaves Up and Down to the grid, and Left and Right only once
/// a tile is chosen.
#[test]
fn the_pickers_search_leaves_the_arrows_to_the_grid() {
    let (mut app, _folder) = preview();
    let _ = app.update(Message::OpenPicker(Target::Composer, Tab::Emoji));
    let taken = |app: &mut App, named: key::Named| {
        let pressed = keyboard::Key::Named(named);
        let mut status = Vec::new();
        interact(app, |ui| {
            ui.click(Id::new(FIELD)).expect("the picker's search");
            status = ui.simulate([iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: pressed.clone(),
                modified_key: pressed.clone(),
                physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
                location: keyboard::Location::Standard,
                modifiers: keyboard::Modifiers::empty(),
                repeat: false,
                text: None,
            })]);
        });
        status == [iced::event::Status::Captured]
    };
    assert!(!taken(&mut app, key::Named::ArrowDown));
    assert!(taken(&mut app, key::Named::ArrowLeft));
    let _ = app.update(Message::Picker(Event::Step(crate::picker::kit::Way::Down)));
    assert!(!taken(&mut app, key::Named::ArrowLeft));
}

/// Unicode's categories were headed in English in every language; they fold
/// by the same key in each.
#[test]
fn the_emoji_categories_are_named_in_the_windows_language() {
    let (mut app, _folder) = preview();
    let _italian = backcord_iced_kit::i18n::italian_here();
    let _ = app.update(Message::OpenPicker(Target::Composer, Tab::Emoji));
    let tab = app.win.picker.get().and_then(|picker| picker.emoji_tab());
    let tab = tab.expect("the emoji");
    let names = tab.section_names();
    for name in ["Faccine ed emozioni", "Persone e corpo", "Bandiere"] {
        assert!(names.contains(&name), "{name}: {names:?}");
    }
    let last = tab.fold_of(names.len() - 1);
    assert_eq!(last, Some(("emoji/Flags".to_owned(), false)));
}

/// One emoji the account keeps in two tones shows once where the skin tone
/// chosen makes them the same.
#[test]
fn a_favourite_in_two_tones_shows_once() {
    let (mut app, _folder) = preview();
    app.layout.prefs.skin_tone = 2;
    let _ = app.update(Message::OpenPicker(Target::Composer, Tab::Emoji));
    let starred = |app: &mut App, names: &[&str]| {
        change(app, |state| {
            state.discord_emojis.favorites = names.iter().map(|name| (*name).into()).collect();
        });
        let picker = app.win.picker.get().expect("the picker");
        picker.emoji_tab().expect("the emoji").starred()
    };
    let one = starred(&mut app, &["thumbsup"]);
    assert_eq!(one.first().map(String::as_str), Some("👍🏼"));
    assert_eq!(starred(&mut app, &["thumbsup", "thumbsup_tone2"]), one);
}

/// A colon starts an emoji's name and looks for nothing yet: Enter picked
/// the first favourite.
#[test]
fn enter_after_a_colon_alone_picks_no_emoji() {
    let (mut app, _folder) = preview();
    let _ = app.update(Message::OpenPicker(Target::Composer, Tab::Emoji));
    interact(&mut app, |ui| {
        ui.click(Id::new(FIELD)).expect("the picker's search");
        ui.typewrite(":");
    });
    interact(&mut app, |ui| {
        ui.click(Id::new(FIELD)).expect("the picker's search");
        ui.tap_key(keyboard::Key::Named(key::Named::Enter));
    });
    assert_eq!(app.composer.draft.text(), "");
    assert!(app.win.picker.is_open());
}

/// A search that finds nothing has no picture to ask for, and never asked
/// for the other terms it's meant to offer.
#[test]
fn a_gif_search_that_finds_nothing_asks_for_other_terms() {
    let (mut app, _folder) = super::server::discord_server(0, |_, _| {});
    gifs_open(&mut app);
    app.client.dispatch(Action::SearchGifCategory("zzz".into()));
    let _ = app.sync();
    app.client.sent.clear();
    app.client.apply(backcord_core::chat::Event::Gifs {
        provider: None,
        query: Some("zzz".into()),
        result: Ok(Vec::new()),
    });
    let _ = app.sync();
    let asked = |app: &App| {
        app.client
            .sent
            .iter()
            .filter(|command| {
                matches!(
                    command,
                    Command::Discord(DiscordCommand::GifSuggestions(query)) if query == "zzz"
                )
            })
            .count()
    };
    assert_eq!(asked(&app), 1);
    change(&mut app, |_| {});
    assert_eq!(asked(&app), 1, "once");
}

/// A sticker renamed while the picker shows it kept its old name there.
#[test]
fn a_sticker_renamed_shows_its_new_name_in_the_open_picker() {
    let (mut app, _folder) = super::server::discord_server(0, |server, _| {
        server.stickers = Arc::new(vec![backcord_core::backcord_discord::stickers::Sticker {
            id: "70".into(),
            name: "Wave".into(),
            format: 1,
            unavailable: false,
        }]);
    });
    gifs_open(&mut app);
    let _ = app.update(Message::Picker(Event::Tab(Tab::Stickers)));
    let name = |app: &App| {
        let picker = app.win.picker.get().expect("the picker");
        (0..16)
            .filter_map(|index| picker.sticker_at(index))
            .find(|(id, ..)| id == "70")
            .map(|(_, name, _)| name)
    };
    assert_eq!(name(&app).as_deref(), Some("Wave"));
    change(&mut app, |state| {
        for server in &mut state.stickers.servers {
            for sticker in &mut server.stickers {
                sticker.name = "Hello".into();
            }
        }
    });
    assert_eq!(name(&app).as_deref(), Some("Hello"));
}

/// A sticker is locked, or free again, in the open picker as what this
/// account may use changes: only its name and id were looked at before.
#[test]
fn a_sticker_locked_or_freed_changes_in_the_open_picker() {
    let (mut app, _folder) = super::server::discord_server(0, |server, _| {
        server.stickers = Arc::new(vec![backcord_core::backcord_discord::stickers::Sticker {
            id: "70".into(),
            name: "Wave".into(),
            format: 1,
            unavailable: false,
        }]);
    });
    gifs_open(&mut app);
    let _ = app.update(Message::Picker(Event::Tab(Tab::Stickers)));
    // `sticker_at` gives only those that can be sent.
    let sendable = |app: &App| {
        let picker = app.win.picker.get().expect("the picker");
        (0..16)
            .filter_map(|index| picker.sticker_at(index))
            .any(|(id, ..)| id == "70")
    };
    assert!(sendable(&app), "the open server's own");
    let here = app.client.state().stickers.server_for.clone();
    assert!(here.is_some());
    change(&mut app, |state| state.stickers.server_for = None);
    assert!(!sendable(&app), "another server's, without Nitro");
    change(&mut app, |state| state.stickers.server_for = here);
    assert!(sendable(&app), "free again");
}
