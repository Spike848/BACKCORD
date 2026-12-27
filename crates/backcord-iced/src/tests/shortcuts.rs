//! Discord's keyboard shortcuts (`shortcuts.rs`) and the composer's
//! spellcheck (`spelling.rs`).

use backcord_core::{
    application::{Action, Navigation},
    spelling::{Language, Speller},
};
use iced::{
    Point,
    keyboard::{self, Key, Modifiers, key},
    widget::Id,
};

use super::{change, interact, preview, shows, unread};
use crate::{
    app::{App, Message},
    composer::{COMPOSER, Event, Writing},
    field,
};

/// Keys no field took, as the window hands them on.
fn press(app: &mut App, key: Key, modifiers: Modifiers) {
    let _ = app.update(Message::Key(key, modifiers));
}

fn arrow(down: bool) -> Key {
    Key::Named(if down {
        key::Named::ArrowDown
    } else {
        key::Named::ArrowUp
    })
}

fn selected(app: &App) -> Option<String> {
    app.client.state().selected.clone()
}

#[test]
fn alt_and_the_arrows_step_through_the_channels_listed() {
    let (mut app, _folder) = preview();
    app.client.dispatch(Action::SelectRoom("general".into()));
    let _ = app.sync();
    press(&mut app, arrow(true), Modifiers::ALT);
    assert_eq!(selected(&app).as_deref(), Some("games"));
    press(&mut app, arrow(true), Modifiers::ALT);
    assert_eq!(selected(&app).as_deref(), Some("weekend"));
    press(&mut app, arrow(true), Modifiers::ALT);
    assert_eq!(
        selected(&app).as_deref(),
        Some("general"),
        "past the last, the first; the voice channel is passed by"
    );
    press(&mut app, arrow(false), Modifiers::ALT);
    assert_eq!(selected(&app).as_deref(), Some("weekend"));
}

#[test]
fn the_composer_leaves_the_channels_keys_to_the_window() {
    let (mut app, _folder) = preview();
    app.client.dispatch(Action::SelectRoom("general".into()));
    let _ = app.sync();
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        let down = Key::Named(key::Named::ArrowDown);
        let status = ui.simulate([iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: down.clone(),
            modified_key: down,
            physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers: Modifiers::ALT,
            repeat: false,
            text: None,
        })]);
        // The field leaves it, for the window's subscription to hear.
        assert_eq!(status, [iced::event::Status::Ignored]);
    });
}

#[test]
fn ctrl_alt_and_the_arrows_step_through_the_dms_and_servers() {
    let (mut app, _folder) = preview();
    let place = |app: &App| app.client.state().navigation.clone();
    assert_eq!(place(&app), Navigation::Server("friends".into()));
    press(&mut app, arrow(true), Modifiers::CTRL | Modifiers::ALT);
    assert_eq!(place(&app), Navigation::Server("coop".into()));
    press(&mut app, arrow(true), Modifiers::CTRL | Modifiers::ALT);
    assert_eq!(place(&app), Navigation::DirectMessages, "round to the DMs");
    press(&mut app, arrow(false), Modifiers::CTRL | Modifiers::ALT);
    assert_eq!(place(&app), Navigation::Server("coop".into()));
    // Ctrl+Alt+Right: to the DMs and back to the server left.
    let right = Key::Named(key::Named::ArrowRight);
    press(&mut app, right.clone(), Modifiers::CTRL | Modifiers::ALT);
    assert_eq!(place(&app), Navigation::DirectMessages);
    press(&mut app, right, Modifiers::CTRL | Modifiers::ALT);
    assert_eq!(place(&app), Navigation::Server("coop".into()));
}

/// The server left with a click on the rail counts too: the keys went back
/// only to one they had left themselves.
#[test]
fn ctrl_alt_right_goes_back_to_a_server_left_with_the_mouse() {
    let (mut app, _folder) = preview();
    let friends = Navigation::Server("friends".into());
    assert_eq!(app.client.state().navigation, friends);
    let _ = app.update(Message::Rail(crate::rail::Event::Home));
    assert_eq!(
        app.client.state().navigation,
        Navigation::DirectMessages,
        "left"
    );
    let right = Key::Named(key::Named::ArrowRight);
    press(&mut app, right, Modifiers::CTRL | Modifiers::ALT);
    assert_eq!(app.client.state().navigation, friends);
}

/// With no channel open, the first unread one is the list's first: it was
/// passed over for the second.
#[test]
fn with_nothing_open_the_first_unread_channel_is_stepped_to_first() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        for room in state.rooms.iter_mut().map(std::sync::Arc::make_mut) {
            room.unread = 0;
            room.mentions = 0;
        }
    });
    unread(&mut app, "general", 0);
    unread(&mut app, "games", 0);
    change(&mut app, |state| state.selected = None);
    press(&mut app, arrow(true), Modifiers::ALT | Modifiers::SHIFT);
    assert_eq!(selected(&app).as_deref(), Some("general"));
}

#[test]
fn unread_and_mentioning_channels_are_stepped_to_across_servers_and_escape_reads_them() {
    let (mut app, _folder) = preview();
    app.client.dispatch(Action::SelectRoom("general".into()));
    let _ = app.sync();
    unread(&mut app, "weekend", 0);
    unread(&mut app, "looking-for-group", 2);
    press(&mut app, arrow(true), Modifiers::ALT | Modifiers::SHIFT);
    assert_eq!(selected(&app).as_deref(), Some("weekend"));
    press(&mut app, arrow(true), Modifiers::ALT | Modifiers::SHIFT);
    assert_eq!(
        selected(&app).as_deref(),
        Some("looking-for-group"),
        "on into the next server"
    );
    assert_eq!(
        app.client.state().navigation,
        Navigation::Server("coop".into())
    );
    // Back to the first channel, then the mentions alone.
    app.client.dispatch(Action::Open("general".into()));
    let _ = app.sync();
    press(
        &mut app,
        arrow(true),
        Modifiers::CTRL | Modifiers::ALT | Modifiers::SHIFT,
    );
    assert_eq!(selected(&app).as_deref(), Some("looking-for-group"));
    // Escape, with nothing to close, marks it read: the core counts it
    // caught up (the preview's rooms, not Discord's, keep their counts).
    change(&mut app, |state| state.caught_up = false);
    press(&mut app, Key::Named(key::Named::Escape), Modifiers::empty());
    assert!(app.client.state().caught_up);
}

#[test]
fn a_muted_servers_and_unlisted_channels_are_stepped_to_only_for_a_mention() {
    let (mut app, _folder) = preview();
    // Whether the next unread is looking-for-group, in the next server.
    let reached = |app: &mut App, server_muted: bool, unlisted: bool, mentions: u64| {
        app.client.dispatch(Action::Open("general".into()));
        change(app, |state| {
            for room in state.rooms.iter_mut().map(std::sync::Arc::make_mut) {
                room.unread = 0;
                room.mentions = 0;
                room.unlisted = unlisted && room.id == "looking-for-group";
            }
            for server in state.servers.iter_mut().map(std::sync::Arc::make_mut) {
                server.muted = server_muted && server.id == "coop";
            }
        });
        unread(app, "looking-for-group", mentions);
        press(app, arrow(true), Modifiers::ALT | Modifiers::SHIFT);
        selected(app).as_deref() == Some("looking-for-group")
    };
    assert!(reached(&mut app, false, false, 0));
    assert!(!reached(&mut app, true, false, 0), "its server is muted");
    assert!(!reached(&mut app, false, true, 0), "the list leaves it out");
    assert!(reached(&mut app, true, false, 1), "a mention counts anyway");
    assert!(reached(&mut app, false, true, 1));
    // Muted Badges shows a muted server's dot on the rail.
    use crate::settings::view_extras_page::ViewExtras;
    let prefs = &mut app.layout.prefs;
    prefs
        .mp3_on
        .insert(ViewExtras::MutedBadges.key().into(), true);
    prefs
        .mp3_text
        .insert("muted_server_unread".into(), "1".into());
    assert!(reached(&mut app, true, false, 0), "its dot shows");
}

#[test]
fn ctrl_slash_opens_keyboard_combos_and_closes_it_again() {
    let (mut app, _folder) = preview();
    let slash = Key::Character("/".into());
    press(&mut app, slash.clone(), Modifiers::CTRL);
    assert!(app.combos);
    assert!(shows(&app, "Keyboard Combos"));
    assert!(shows(&app, "Navigate between unread channels"));
    press(&mut app, slash.clone(), Modifiers::CTRL);
    assert!(!app.combos, "Ctrl+/ again closes it");
    press(&mut app, slash, Modifiers::CTRL);
    press(&mut app, Key::Named(key::Named::Escape), Modifiers::empty());
    assert!(!app.combos, "as Escape does");
}

#[test]
fn ctrl_shift_m_and_d_mute_and_deafen_unless_a_keybind_does_on_the_same_key() {
    use backcord_core::keybinds as bound;

    use crate::shortcuts::Shortcut;
    let (mut app, _folder) = preview();
    let was = app.layout.deafen_on_join;
    app.account.in_call = false;
    let _ = app.update(Message::Shortcut(Shortcut::ToggleDeafen));
    assert_ne!(app.layout.deafen_on_join, was, "how the next call starts");
    let _ = app.update(Message::Shortcut(Shortcut::ToggleDeafen));
    assert_eq!(app.layout.deafen_on_join, was);
    app.layout.keybinds = vec![bound::Binding {
        id: 1,
        action: bound::Action::ToggleDeafen,
        keys: bound::Shortcut::new(vec![bound::Key {
            scancode: 32,
            name: "D".to_owned(),
            trigger: None,
        }]),
        disabled: false,
    }];
    let _ = app.update(Message::Shortcut(Shortcut::ToggleDeafen));
    assert_eq!(app.layout.deafen_on_join, was, "the keybind did it");
    let key = |name: &str| bound::Key {
        scancode: 0,
        name: name.to_owned(),
        trigger: None,
    };
    app.layout.keybinds[0].keys =
        bound::Shortcut::new(vec![key("Left Ctrl"), key("Left Alt"), key("D")]);
    let _ = app.update(Message::Shortcut(Shortcut::ToggleDeafen));
    assert_ne!(
        app.layout.deafen_on_join, was,
        "Ctrl+Alt+D isn't what was pressed"
    );
}

#[test]
fn ctrl_i_opens_the_inbox_ctrl_p_the_pins_and_ctrl_u_folds_the_members() {
    let (mut app, _folder) = preview();
    app.client.dispatch(Action::SelectRoom("general".into()));
    let _ = app.sync();
    let letter = |c: &str| Key::Character(c.into());
    press(&mut app, letter("i"), Modifiers::CTRL);
    assert!(app.inbox.is_some());
    app.shell.own_title_bar = false;
    assert!(
        crate::window_bar::inbox_view(&app).is_some(),
        "it shows under the desktop's own title bar too"
    );
    app.shell.full_screen = true;
    assert!(
        crate::window_bar::inbox_view(&app).is_some(),
        "and in full screen"
    );
    app.shell.full_screen = false;
    press(&mut app, letter("i"), Modifiers::CTRL);
    assert!(app.inbox.is_none());
    // The preview's rooms have no pins of their own: as a Discord
    // channel's.
    change(&mut app, |state| {
        for room in state.rooms.iter_mut().map(std::sync::Arc::make_mut) {
            room.capabilities.pins = true;
        }
    });
    press(&mut app, letter("p"), Modifiers::CTRL);
    assert!(app.client.state().pins.is_some());
    press(&mut app, letter("p"), Modifiers::CTRL);
    assert!(app.client.state().pins.is_none(), "again, they close");
    let hidden = app.roster.hidden;
    press(&mut app, letter("u"), Modifiers::CTRL);
    assert_ne!(app.roster.hidden, hidden);
}

const AFF: &str = "SET UTF-8\nTRY esianrtolcdugmphbyfvkwz'\n";
const DIC: &str = "3\nhello\nworld\nthe\n";

/// The composer's menu, opened on the word at `caret` of `text`: its
/// rows' labels.
fn menu_on(app: &mut App, text: &str, caret: usize) -> Vec<String> {
    app.composer.draft.replace(text, caret);
    let _ = app.update(Message::Write(Event::Field(
        Writing::Draft,
        field::Event::Menu(Point::new(400.0, 600.0)),
    )));
    app.win
        .menu
        .as_ref()
        .expect("the menu")
        .rows
        .iter()
        .map(|row| row.label.to_string())
        .collect()
}

fn choose(app: &mut App, label: &str) {
    let index = app
        .win
        .menu
        .as_ref()
        .and_then(|menu| menu.rows.iter().position(|row| row.label == label))
        .expect("the row");
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(index)));
}

#[test]
fn a_misspelled_words_menu_offers_its_suggestions_and_the_dictionary() {
    let (mut app, _folder) = preview();
    app.client.dispatch(Action::SelectRoom("general".into()));
    let _ = app.sync();
    app.composer
        .spelling
        .set(Speller::from_hunspell(Language::English, AFF, DIC).expect("dictionary"));
    let rows = menu_on(&mut app, "hello wrold", 8);
    assert_eq!(rows[0], "world", "the suggestion first");
    assert!(rows.contains(&"Add to Dictionary".to_owned()));
    assert!(rows.contains(&"Paste".to_owned()));
    assert_eq!(&rows[rows.len() - 2..], ["Spellcheck", "Languages"]);
    choose(&mut app, "world");
    assert_eq!(app.composer.draft.text(), "hello world");
    assert_eq!(app.composer.draft.caret(), "hello world".len());

    // A correct word offers neither.
    let rows = menu_on(&mut app, "hello world", 2);
    assert!(!rows.contains(&"Add to Dictionary".to_owned()));

    // Added to the dictionary, it's kept and no longer marked.
    menu_on(&mut app, "hello backcord", 9);
    choose(&mut app, "Add to Dictionary");
    assert_eq!(app.layout.prefs.learned_words, ["backcord"]);
    let speller = app.composer.spelling.speller().expect("the speller");
    assert!(speller.misspelled("hello backcord").is_empty());
    let rows = menu_on(&mut app, "hello backcord", 9);
    assert_eq!(rows[0], "Remove from Dictionary");
    choose(&mut app, "Remove from Dictionary");
    assert!(app.layout.prefs.learned_words.is_empty());

    // Spellcheck turned off lets go of the speller.
    menu_on(&mut app, "hello", 0);
    choose(&mut app, "Spellcheck");
    assert_eq!(app.layout.prefs.spellcheck, Some(false));
    assert!(app.composer.spelling.speller().is_none());
    let stored = crate::layout::Layout::read(app.client.root());
    assert_eq!(stored.prefs.spellcheck, Some(false));
}
