//! The account's popover, the custom status's dialog and the quick
//! switcher: the custom status starts from the one set and saves what's
//! written; the quick switcher finds a place and goes there with the keys.

use backcord_core::chat::CustomStatus;
use iced::keyboard::{Key, key};

use super::{change, interact, preview, shows};
use crate::{
    app::{App, Message},
    status::Event as StatusEvent,
    switcher::Event as SwitcherEvent,
};

fn press(app: &mut App, named: key::Named) {
    let _ = app.update(Message::Key(Key::Named(named), Default::default()));
}

#[test]
fn the_custom_status_starts_from_the_one_set_and_saves_whats_written() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        state.discord_user = Some("42".into());
        state.custom_status = Some(CustomStatus {
            text: "Testing".into(),
            emoji: Some("🧪".into()),
            ..Default::default()
        });
    });
    // The account card opens the popover, and its row the dialog.
    let _ = app.update(Message::Status(StatusEvent::Toggle));
    assert!(shows(&app, "Change custom status") && shows(&app, "User Settings"));
    interact(&mut app, |ui| {
        ui.click("Change custom status").expect("the row");
    });
    assert!(app.status.popover.is_none(), "the popover goes");
    assert!(shows(&app, "Set a custom status") && shows(&app, "CLEAR AFTER"));
    let draft = app.status.draft.clone().expect("open");
    assert_eq!(draft.text, "Testing");
    assert_eq!(draft.emoji.as_deref(), Some("🧪"));
    let _ = app.update(Message::Status(StatusEvent::Text("Away".into())));
    interact(&mut app, |ui| {
        ui.click("1 hour").expect("Clear after");
    });
    assert_eq!(app.status.draft.as_ref().expect("open").clear, 2);
    interact(&mut app, |ui| {
        ui.click("Save").expect("Save");
    });
    // The core sent what was written, clearing in an hour...
    let sent = app
        .client
        .sent
        .iter()
        .rev()
        .find_map(|command| match command {
            backcord_core::chat::Command::Discord(
                backcord_core::chat::DiscordCommand::SetCustomStatus(status, _),
            ) => Some(status.clone()),
            _ => None,
        });
    let status = sent.flatten().expect("a status sent");
    assert_eq!(status.text, "Away");
    assert_eq!(status.emoji.as_deref(), Some("🧪"));
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("after 1970")
        .as_millis() as u64;
    let left = status.expires_at_ms.expect("it clears") as i64 - now as i64;
    assert!((left - 3_600_000).abs() < 60_000, "{left} ms left");
    // ...and, with no Discord here, its backend said why it couldn't.
    let editor = app.client.state().status_editor.clone().expect("open");
    assert!(
        editor.saving
            || editor
                .error
                .as_deref()
                .is_some_and(|error| error.contains("connessione")),
        "{editor:?}"
    );
    // Escape closes it, and what was written goes with it.
    press(&mut app, key::Named::Escape);
    assert!(app.client.state().status_editor.is_none());
    assert!(app.status.draft.is_none());
}

#[test]
fn the_quick_switchers_arrows_keep_the_lit_place_in_view() {
    let (mut app, _folder) = preview();
    super::change(&mut app, |state| {
        let template = (*state.rooms[0]).clone();
        for index in 0..20 {
            state
                .rooms
                .push(std::sync::Arc::new(backcord_core::chat::ChatRoom {
                    id: format!("garden-{index}"),
                    name: format!("garden-{index}"),
                    ..template.clone()
                }));
        }
    });
    let _ = app.update(Message::Switcher(SwitcherEvent::Toggle));
    let _ = app.update(Message::Switcher(SwitcherEvent::Search("garden".into())));
    assert!(app.quick.places.len() >= 20, "{}", app.quick.places.len());
    for _ in 0..12 {
        press(&mut app, key::Named::ArrowDown);
    }
    assert_eq!(app.quick.chosen, 12);
    let top = 12.0 * 40.0;
    let height = ((app.window.height - 48.0).min(440.0) - 2.0 * 16.0 - 52.0 - 60.0).max(40.0);
    assert!(
        app.quick.offset <= top && top + 40.0 <= app.quick.offset + height,
        "row 12 at {top} px in view of {} px from {} px",
        height,
        app.quick.offset
    );
    // Up past the first goes round to the last, at the list's end.
    for _ in 0..13 {
        press(&mut app, key::Named::ArrowUp);
    }
    let last = app.quick.places.len() - 1;
    assert_eq!(app.quick.chosen, last);
    assert!(app.quick.offset + height >= (last + 1) as f32 * 40.0);
}

/// Voice Channel Search, off unless turned on: `!` in the quick switcher
/// lists each voice channel, those with people first, with who's in them;
/// someone in one finds it; Join joins it there and then.
#[test]
fn voice_channel_search_lists_the_voice_channels_with_whos_in_them() {
    let (mut app, _folder) = preview();
    super::change(&mut app, |state| {
        let party = state
            .rooms
            .iter_mut()
            .find(|room| room.id == "party-voice")
            .expect("the preview's Party");
        std::sync::Arc::make_mut(party).people = ["Riley", "Sam", "Ann", "Bo"]
            .map(|name| backcord_core::chat::VoicePerson {
                id: name.to_lowercase(),
                name: name.into(),
                ..Default::default()
            })
            .to_vec();
    });
    let _ = app.update(Message::Switcher(SwitcherEvent::Toggle));
    let _ = app.update(Message::Switcher(SwitcherEvent::Search("!".into())));
    assert!(
        app.quick.places.iter().all(|found| found.join.is_none()),
        "off unless turned on"
    );
    app.layout.prefs.voice_channel_search = Some(true);
    let _ = app.sync();
    let names: Vec<&str> = app
        .quick
        .places
        .iter()
        .map(|found| found.name.as_str())
        .collect();
    assert_eq!(names, ["Party", "Lounge"], "those with people first");
    let party = &app.quick.places[0];
    assert_eq!(
        (party.place.as_str(), party.detail.as_str()),
        ("Co-op crew", "4 · Riley, Sam, Ann +1")
    );
    assert_eq!(party.join.as_deref(), Some("party-voice"));
    assert!(shows(&app, "Join"));
    // Someone in it finds it.
    let _ = app.update(Message::Switcher(SwitcherEvent::Search("!bo".into())));
    let names: Vec<&str> = app
        .quick
        .places
        .iter()
        .map(|found| found.name.as_str())
        .collect();
    assert_eq!(names, ["Party"]);
    interact(&mut app, |ui| {
        ui.click("Join").expect("Party's Join");
    });
    let state = app.client.state();
    assert!(state.switcher.is_none(), "it closes");
    assert_eq!(state.voice.room.as_deref(), Some("party-voice"), "joined");
}

/// The command palette: Ctrl+Shift+K opens the switcher at `>`, which
/// lists the app's actions, Settings' pages, the plugins with whether each
/// is on, the statuses and the themes; a fuzzy search finds one, and Enter
/// runs it and closes the palette. Pressed again, it closes.
#[test]
fn the_command_palette_finds_a_command_and_runs_it() {
    let (mut app, _folder) = preview();
    let _ = app.update(Message::Switcher(SwitcherEvent::Commands));
    assert_eq!(app.client.state().switcher.as_deref(), Some(">"));
    let names = |app: &App| -> Vec<String> {
        app.quick
            .places
            .iter()
            .map(|found| found.name.clone())
            .collect()
    };
    for wanted in [
        "Toggle Mute",
        "Open Friends",
        "Voice & Video",
        "Plugins",
        "Send Queue",
        "Invisible",
        "Discord Phoenix",
    ] {
        assert!(names(&app).iter().any(|name| name == wanted), "{wanted}");
    }
    assert!(
        app.quick.places.iter().all(|found| found.run.is_some()),
        "each runs a command"
    );
    assert!(shows(&app, "Toggle Mute"));
    // Out of a call, leaving isn't offered.
    assert!(
        !names(&app)
            .iter()
            .any(|name| name == "Disconnect From Voice Channel")
    );
    // Calls start unmuted, as the account's card shows, until it's muted.
    let mute = |app: &App| -> String {
        let mut places = app.quick.places.iter();
        let found = places.find(|found| found.name == "Toggle Mute");
        found.expect("listed").detail.clone()
    };
    assert_eq!(mute(&app), "Off");
    let _ = app.update(Message::Account(crate::account::Event::Mute));
    let _ = app.update(Message::Switcher(SwitcherEvent::Commands));
    let _ = app.update(Message::Switcher(SwitcherEvent::Commands));
    assert_eq!(mute(&app), "On");
    // A plugin, with whether it's on, found by its letters.
    let _ = app.update(Message::Switcher(SwitcherEvent::Search(">sndque".into())));
    let first = &app.quick.places[0];
    assert_eq!(
        (first.name.as_str(), first.detail.as_str()),
        ("Send Queue", "On")
    );
    press(&mut app, key::Named::Enter);
    assert!(app.client.state().switcher.is_none(), "it closes");
    assert_eq!(app.layout.prefs.send_queue, Some(false), "turned off");
    // Again, it shows off, and turns it on.
    let _ = app.update(Message::Switcher(SwitcherEvent::Commands));
    let _ = app.update(Message::Switcher(SwitcherEvent::Search(
        ">send queue".into(),
    )));
    assert_eq!(app.quick.places[0].detail, "Off");
    let _ = app.update(Message::Switcher(SwitcherEvent::Go));
    assert_eq!(app.layout.prefs.send_queue, Some(true), "turned on");
    // A page of Settings.
    let _ = app.update(Message::Switcher(SwitcherEvent::Commands));
    let _ = app.update(Message::Switcher(SwitcherEvent::Search(
        ">voice video".into(),
    )));
    assert_eq!(app.quick.places[0].name, "Voice & Video");
    press(&mut app, key::Named::Enter);
    assert!(app.win.settings.is_open());
    assert_eq!(app.win.settings_section, crate::settings::Section::Voice);
    let _ = app.close_settings();
    // A theme, with Settings closed.
    let _ = app.update(Message::Switcher(SwitcherEvent::Commands));
    let _ = app.update(Message::Switcher(SwitcherEvent::Search(">phoenix".into())));
    assert_eq!(app.quick.places[0].name, "Discord Phoenix");
    press(&mut app, key::Named::Enter);
    assert_eq!(app.themes.chosen_id(), "discord");
    // Ctrl+Shift+K again closes it; Ctrl+K's search leaves the commands.
    let _ = app.update(Message::Switcher(SwitcherEvent::Commands));
    let _ = app.update(Message::Switcher(SwitcherEvent::Commands));
    assert!(app.client.state().switcher.is_none());
    let _ = app.update(Message::Switcher(SwitcherEvent::Commands));
    let _ = app.update(Message::Switcher(SwitcherEvent::Search("gen".into())));
    assert!(app.quick.commands.is_empty());
    assert!(app.quick.places.iter().all(|found| found.run.is_none()));
}

/// What's typed in the command palette, with all of Settings laid out for it.
fn command_search(app: &mut App, words: &str) {
    if app.client.state().switcher.is_none() {
        let _ = app.update(Message::Switcher(SwitcherEvent::Commands));
    }
    let search = SwitcherEvent::Search(format!(">{words}"));
    let _ = app.update(Message::Switcher(search));
    while !app.quick.finder.is_whole(app.client.state()) {
        let _ = app.update(Message::Switcher(SwitcherEvent::Gather));
    }
}

/// The place the command palette lists called `name`, and what's beside it.
fn command_place(app: &App, name: &str) -> Option<(usize, String)> {
    let mut places = app.quick.places.iter().enumerate();
    let (at, found) = places.find(|(_, found)| found.name == name)?;
    Some((at, found.detail.clone()))
}

/// The command palette finds a single setting: Enter flips a plain switch
/// with Settings closed, and opens any other at its page.
#[test]
fn the_command_palette_flips_a_setting_or_opens_it() {
    let (mut app, _folder) = preview();
    // Nothing is laid out before a word is typed.
    let _ = app.update(Message::Switcher(SwitcherEvent::Commands));
    assert!(!app.quick.finder.begun() && app.quick.gathering.is_none());
    let _ = app.update(Message::Switcher(SwitcherEvent::Search(">show".into())));
    assert!(app.quick.gathering.is_some(), "the first page is coming");
    let seconds = app.layout.prefs.clock_seconds;
    let said = |on: bool| if on { "On" } else { "Off" };
    command_search(&mut app, "show seconds");
    assert_eq!(
        command_place(&app, "Show seconds"),
        Some((0, said(seconds).to_owned()))
    );
    press(&mut app, key::Named::Enter);
    assert!(app.client.state().switcher.is_none(), "it closes");
    assert!(!app.win.settings.is_open(), "with Settings closed");
    assert_eq!(app.layout.prefs.clock_seconds, !seconds);
    // Closed, it keeps nothing of Settings.
    assert!(!app.quick.finder.begun() && app.quick.gathering.is_none());
    command_search(&mut app, "show seconds");
    assert_eq!(
        command_place(&app, "Show seconds"),
        Some((0, said(!seconds).to_owned()))
    );
    // One that's no switch opens its page.
    command_search(&mut app, "speaker volume");
    assert_eq!(
        command_place(&app, "Speaker volume"),
        Some((0, String::new()))
    );
    press(&mut app, key::Named::Enter);
    assert!(app.win.settings.is_open());
    assert_eq!(app.win.settings_section, crate::settings::Section::Voice);
}

/// Toggle Command Palette, a keybind of any keys, opens it and closes it;
/// on the palette's own keys too, one press toggles it once.
#[test]
fn a_keybind_opens_the_command_palette_once() {
    use crate::keybinds::Told;
    use backcord_core::keybinds::Action;
    let (mut app, _folder) = preview();
    let keybind = |app: &mut App| {
        let told = Told::Toggled(Action::ToggleCommandPalette);
        let count = app.keybinds.count;
        let _ = app.update(Message::Keybinds(count, told));
    };
    let search = |app: &App| app.client.state().switcher.clone();
    keybind(&mut app);
    assert_eq!(search(&app).as_deref(), Some(">"));
    let _ = app.update(Message::Switcher(SwitcherEvent::Commands));
    assert_eq!(search(&app).as_deref(), Some(">"), "the same press");
    // The other way round, the window's keys first.
    let (mut app, _folder) = preview();
    let _ = app.update(Message::Switcher(SwitcherEvent::Commands));
    keybind(&mut app);
    assert_eq!(search(&app).as_deref(), Some(">"), "the same press");
}

#[test]
fn the_quick_switcher_finds_a_place_and_goes_there() {
    let (mut app, _folder) = preview();
    let _ = app.update(Message::Switcher(SwitcherEvent::Toggle));
    assert!(app.client.state().switcher.is_some());
    assert!(shows(
        &app,
        "Protip: start searches with @ # ! * to narrow results."
    ));
    let _ = app.update(Message::Switcher(SwitcherEvent::Search("gen".into())));
    assert!(shows(&app, "general"));
    let found = app.client.state().switcher_places().len();
    assert!(found >= 1);
    // Down goes round to the first again past the last.
    for _ in 0..found {
        press(&mut app, key::Named::ArrowDown);
    }
    assert_eq!(app.quick.chosen, 0);
    let first = match &app.client.state().switcher_places()[0] {
        backcord_core::application::Place::Room(room) => room.id.clone(),
        backcord_core::application::Place::Server(server) => server.id.clone(),
        backcord_core::application::Place::Person(person) => person.id.clone(),
        backcord_core::application::Place::Friend(friend) => friend.id.clone(),
    };
    press(&mut app, key::Named::Enter);
    let state = app.client.state();
    assert!(state.switcher.is_none(), "it closes");
    let there = match &state.navigation {
        backcord_core::application::Navigation::Server(server) => *server == first,
        _ => false,
    };
    assert!(
        state.selected.as_deref() == Some(first.as_str()) || there,
        "it went there"
    );
    // Nothing found says so; Escape closes it.
    let _ = app.update(Message::Switcher(SwitcherEvent::Toggle));
    let _ = app.update(Message::Switcher(SwitcherEvent::Search("zzzz".into())));
    assert!(shows(&app, "Nothing goes by that name."));
    press(&mut app, key::Named::Escape);
    assert!(app.client.state().switcher.is_none());
}

#[test]
fn the_quick_switcher_heads_its_sections_and_opens_a_pasted_invite() {
    let (mut app, _folder) = preview();
    // Two conversations opened, so one is listed before a search.
    let rooms: Vec<String> = app
        .client
        .state()
        .rooms
        .iter()
        .filter(|room| !room.locked && !room.voice)
        .take(2)
        .map(|room| room.id.clone())
        .collect();
    for room in rooms {
        app.client
            .dispatch(backcord_core::application::Action::Open(room));
        let _ = app.sync();
    }
    let _ = app.update(Message::Switcher(SwitcherEvent::Toggle));
    assert!(shows(&app, "PREVIOUS CHANNELS"));
    let headed = app
        .quick
        .places
        .iter()
        .filter(|found| found.heading.is_some());
    assert!(headed.count() >= 1);
    assert_eq!(
        app.quick.places.first().and_then(|found| found.heading),
        Some("PREVIOUS CHANNELS")
    );
    // A Discord invite pasted is the one place, and Enter opens it.
    let _ = app.update(Message::Switcher(SwitcherEvent::Search(
        "discord.gg/backcord".into(),
    )));
    assert!(shows(&app, "Open invite"));
    assert_eq!(app.quick.places.len(), 1);
    press(&mut app, key::Named::Enter);
    assert!(app.client.state().switcher.is_none(), "it closes");
}

#[test]
fn the_account_popover_shows_the_accounts_own_card_while_open() {
    use backcord_core::chat::{Playing, Profile, ServerTag};
    use std::sync::Arc;
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        state.discord_user = Some("42".into());
        state.account_profile = Some(Arc::new(Profile {
            id: "42".into(),
            name: "Alice".into(),
            tag: Some(ServerTag {
                text: "BKC".into(),
                badge: None,
                guild: None,
            }),
            ..Default::default()
        }));
        state.discord_playing = Some(Playing {
            name: "Factorio".into(),
            started_ms: Some(backcord_core::clock::now_ms() - 125 * 60_000),
        });
    });
    assert!(app.profiles.account.is_none(), "made only while it shows");
    let _ = app.update(Message::Status(StatusEvent::Toggle));
    assert!(app.profiles.account.is_some());
    // The server tag beside the name, and the game played, as Discord's.
    assert!(shows(&app, "BKC"));
    assert!(shows(&app, "Playing") && shows(&app, "Factorio"));
    assert!(shows(&app, "2 hr 5 min") || shows(&app, "2 hr 4 min"));
    assert!(
        crate::status::popover_playing(&app),
        "its time kept up to the minute"
    );
    press(&mut app, key::Named::Escape);
    assert!(app.status.popover.is_none());
    assert!(app.profiles.account.is_none(), "let go as it closes");
}

/// A dialog that opens over Settings has the keys: Escape closes it and
/// leaves Settings, and nothing gives them to the composer meanwhile.
#[test]
fn a_dialog_over_settings_takes_escape_and_the_keys() {
    use crate::settings::{Event as SettingsEvent, Section};
    let (mut app, _folder) = preview();
    assert!(!app.dialog_holds_keys());
    let _ = app.update(Message::Settings(SettingsEvent::Open(Section::Voice)));
    app.leaving = Some("https://example.org".into());
    assert!(app.dialog_holds_keys());
    press(&mut app, key::Named::Escape);
    assert!(app.leaving.is_none(), "the dialog on top goes");
    assert!(app.win.settings.is_open(), "Settings stays");
    press(&mut app, key::Named::Escape);
    assert!(!app.win.settings.is_open());
    assert!(!app.dialog_holds_keys());
}

/// The quick switcher's, the command palette's and the channel tabs' keys
/// do nothing under a dialog.
#[test]
fn a_dialog_open_keeps_the_switchers_and_the_tabs_keys_out() {
    use crate::{tabs::Event as Tabs, window_bar};
    let (mut app, _folder) = preview();
    app.shell.own_title_bar = true;
    window_bar::fit_window(&mut app);
    app.leaving = Some("https://example.org".into());
    let _ = app.update(Message::Switcher(SwitcherEvent::Toggle));
    let _ = app.update(Message::Switcher(SwitcherEvent::Commands));
    assert!(app.client.state().switcher.is_none());
    let open = app.layout.channel_tabs.open.len();
    let _ = app.update(Message::Bar(window_bar::Event::Tabs(Tabs::NewFromCurrent)));
    assert_eq!(app.layout.channel_tabs.open.len(), open, "under a dialog");
    app.leaving = None;
    let _ = app.update(Message::Bar(window_bar::Event::Tabs(Tabs::NewFromCurrent)));
    assert!(app.layout.channel_tabs.open.len() > open);
}

/// F6 passes over the servers and the channels where the conversation is
/// alone, in a chat window and in Reading mode: it would stay at a list with
/// no rows.
#[test]
fn f6_passes_over_the_lists_a_conversation_alone_hides() {
    use crate::{app::focus::list_shown, widgets::press::Listed};
    let (mut app, _folder) = preview();
    let lists = [Listed::Servers, Listed::Channels];
    assert!(lists.iter().all(|list| list_shown(&app, *list)));
    app.layout.conversation_alone = true;
    assert!(!lists.iter().any(|list| list_shown(&app, *list)));
    app.layout.conversation_alone = false;
    app.layout.reading.on = true;
    assert!(!lists.iter().any(|list| list_shown(&app, *list)));
}

/// The title bar's buttons are among those F6 and Tab reach, each with its
/// name.
#[test]
fn the_title_bars_buttons_have_names_and_take_the_keys() {
    use crate::widgets::press::Role;
    let (mut app, _folder) = preview();
    app.shell.own_title_bar = true;
    crate::window_bar::fit_window(&mut app);
    let met = super::keyed(&app);
    for name in ["Minimize", "Maximize", "Close"] {
        assert!(
            met.iter()
                .any(|(words, role, _)| words == name && *role == Role::Button),
            "{name}"
        );
    }
}

/// F6 goes from the composer up into the messages and back, not under a
/// dialog.
#[test]
fn f6_goes_between_the_composer_and_the_messages() {
    let f6 = |app: &mut App, back: bool| {
        let modifiers = if back {
            iced::keyboard::Modifiers::SHIFT
        } else {
            Default::default()
        };
        let _ = app.update(Message::Key(Key::Named(key::Named::F6), modifiers));
    };
    let (mut app, _folder) = preview();
    assert!(!app.timeline.messages.is_empty());
    app.leaving = Some("https://example.org".into());
    f6(&mut app, true);
    assert!(app.keyed.is_none(), "under a dialog");
    app.leaving = None;
    f6(&mut app, true);
    let last = app.timeline.messages.last().expect("one").item.clone();
    assert_eq!(app.keyed.as_ref(), Some(&last));
    f6(&mut app, false);
    assert!(app.keyed.is_none(), "the composer's");
}

/// Tab reaches what a dialog asks to tick or choose, by its own words: a
/// ban's reasons and how much it deletes, an app's form's files, where to
/// forward to.
#[test]
fn tab_reaches_a_dialogs_rows_to_tick() {
    use crate::widgets::press::Role;
    use backcord_core::application::{Forwarding, PersonAsk, PersonDialog};
    fn reached(app: &App, name: &str, wanted: Role) {
        let met = super::keyed(app);
        assert!(
            met.iter().any(|(words, role, topmost)| {
                words.starts_with(name) && *role == wanted && *topmost
            }),
            "{name}: {met:?}"
        );
    }
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        state.person_dialog = Some(PersonDialog {
            user: "50".into(),
            name: "Mallory".into(),
            ask: PersonAsk::Ban,
            location: "ContextMenu",
            text: Some(String::new()),
            saving: false,
            error: None,
            server: Some("discord:10".into()),
            choice: 0,
            length: String::new(),
            others: Vec::new(),
            pending: 0,
            done: Vec::new(),
        });
    });
    let first = backcord_core::application::BAN_REASONS[0];
    reached(&app, first, Role::Option { chosen: false });
    reached(&app, "Don't delete any", Role::Option { chosen: true });

    let (mut app, _folder) = preview();
    app.client
        .apply(backcord_core::chat::Event::InteractionModal(
            serde_json::json!({
                "id": "42", "channel_id": "7", "guild_id": "10", "custom_id": "report",
                "application": {"id": "3"}, "title": "Report",
                "components": [{"type": 18, "label": "Logs",
                                "component": {"type": 19, "custom_id": "logs"}}]
            }),
        ));
    let _ = app.sync();
    reached(&app, "Choose files", Role::Button);

    let (mut app, _folder) = super::writing::in_general(0);
    change(&mut app, |state| {
        state.discord_online = true;
        state.forwarding = Some(Forwarding {
            room: "discord:10:11".into(),
            items: vec!["d:900".into()],
            chosen: vec!["discord:10:11".into()],
            ..Default::default()
        });
    });
    reached(&app, "Close", Role::Button);
    reached(&app, "general", Role::Switch(true));
}

/// A menu of members opened in a form left the keys where they were, though
/// it has a search; one of plain options has none.
#[test]
fn a_menu_in_a_form_focuses_its_search() {
    use crate::bot_modal::Event;
    let opened = |kind: u64| {
        let (mut app, _folder) = preview();
        app.client
            .apply(backcord_core::chat::Event::InteractionModal(
                serde_json::json!({
                    "id": "42", "channel_id": "7", "guild_id": "10", "custom_id": "report",
                    "application": {"id": "3"}, "title": "Report",
                    "components": [{"type": 18, "label": "Who",
                                    "component": {"type": kind, "custom_id": "who",
                                                  "options": [{"label": "A", "value": "a"}]}}]
                }),
            ));
        let _ = app.sync();
        let task = app.update(Message::Modal(Event::OpenSelect(0)));
        assert!(app.client.state().select_menu.is_some());
        task.units()
    };
    assert!(opened(5) > opened(3));
}

/// Files chosen for an app's form go to that form, not to another opened
/// while the file dialog was.
#[test]
fn files_chosen_for_a_form_dont_go_to_another() {
    use crate::bot_modal::Event;
    let (mut app, _folder) = preview();
    app.client
        .apply(backcord_core::chat::Event::InteractionModal(
            serde_json::json!({
                "id": "42", "channel_id": "7", "guild_id": "10", "custom_id": "report",
                "application": {"id": "3"}, "title": "Report",
                "components": [{"type": 18, "label": "Logs",
                                "component": {"type": 19, "custom_id": "logs"}}]
            }),
        ));
    let _ = app.sync();
    let files = |app: &App| {
        let form = app.client.state().interaction_modal.as_ref();
        form.expect("the form").fields[0].files.len()
    };
    let chosen =
        |form: &str| Message::Modal(Event::Chosen(form.into(), 0, vec!["/tmp/log.txt".into()]));
    let _ = app.update(chosen("41"));
    assert_eq!(files(&app), 0, "chosen for a form that's gone");
    let _ = app.update(chosen("42"));
    assert_eq!(files(&app), 1);
}

/// Login With QR: the link read goes in Approve a Login, not in another of
/// the account's dialogs opened meanwhile.
#[test]
fn a_login_link_read_goes_only_in_approve_a_login() {
    use backcord_core::application::{AccountDialog, Action, SecurityInput};
    let (mut app, _folder) = preview();
    let mut read = |editing| {
        app.client
            .dispatch(Action::Security(SecurityInput::Edit(Some(editing))));
        let editor = app.client.state().security.editor.as_ref();
        assert_eq!(editor.and_then(|editor| editor.editing), Some(editing));
        let link = Ok("https://discord.com/ra/abc".into());
        crate::look_more::update(&mut app, crate::look_more::Event::QrRead(link)).units()
    };
    assert_eq!(read(AccountDialog::Username), 0);
    assert_eq!(read(AccountDialog::ApproveLogin), 1);
}
