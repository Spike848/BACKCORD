//! Writing: breaking lines, the reply's bar and Escape, editing in place,
//! `:name` suggestions, the emoji picker, the message's menu leading to
//! Forward, and the keyboard's steps through messages.

use backcord_core::application::Compose;
use iced::{
    keyboard::{self, key},
    widget::Id,
};
use iced_test::Simulator;

use super::{interact, preview, right_click, shows};
use crate::{
    app::Message,
    composer::{COMPOSER, EDIT},
    picker::{Tab, Target, kit::FIELD},
};

/// Riley's message and one of this account's in the preview.
const RILEYS: &str = "Yep. I should be free after dinner.";
const OWN: &str = "Nice, let's get a game going.";

/// A key pressed and let go with `modifiers` held.
fn chord(ui: &mut Simulator<'_, Message>, named: key::Named, modifiers: keyboard::Modifiers) {
    let key = keyboard::Key::Named(named);
    let text = (named == key::Named::Enter).then(|| "\n".into());
    ui.simulate([
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key.clone(),
            physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers,
            repeat: false,
            text,
        }),
        iced::Event::Keyboard(keyboard::Event::KeyReleased {
            key: key.clone(),
            modified_key: key,
            physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers,
        }),
    ]);
}

/// A key no field takes, as the window's subscription hands it on.
fn window_key(app: &mut crate::app::App, key: keyboard::Key) {
    let _ = app.update(Message::Key(key, keyboard::Modifiers::default()));
}

/// A channel's name that's also a word of the table's stays a name.
#[test]
fn the_composer_names_the_channel_as_it_is_in_italian() {
    let (mut app, _folder) = preview();
    app.header.name = "games".into();
    app.header.direct = false;
    app.header.thread = false;
    assert_eq!(crate::composer::message_to(&app.header), "Message #games");
    let _italian = backcord_iced_kit::i18n::italian_here();
    assert_eq!(crate::composer::message_to(&app.header), "Scrivi in #games");
}

#[test]
fn shift_enter_breaks_the_line_and_enter_sends_both() {
    let (mut app, _folder) = preview();
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        ui.typewrite("one");
        chord(ui, key::Named::Enter, keyboard::Modifiers::SHIFT);
        ui.typewrite("two");
        ui.tap_key(keyboard::Key::Named(key::Named::Enter));
    });
    let sent = app.client.state().messages.last().expect("sent").clone();
    assert_eq!(sent.body, "one\ntwo");
}

#[test]
fn escape_in_the_composer_cancels_a_reply_and_keeps_the_draft() {
    let (mut app, _folder) = preview();
    interact(&mut app, |ui| right_click(ui, RILEYS));
    interact(&mut app, |ui| {
        ui.click("Reply").expect("Reply");
    });
    let ping = |app: &crate::app::App| match app.client.state().compose() {
        Some(Compose::Reply { ping, .. }) => *ping,
        _ => panic!("not replying"),
    };
    let before = ping(&app);
    let label = if before { "@ On" } else { "@ Off" };
    interact(&mut app, |ui| {
        ui.click(label).expect("the mention's toggle");
    });
    assert_ne!(ping(&app), before, "the toggle turned it over");
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        ui.typewrite("on my way");
        ui.tap_key(keyboard::Key::Named(key::Named::Escape));
    });
    assert!(
        app.client.state().compose().is_none(),
        "Escape cancels the reply"
    );
    assert_eq!(
        app.composer.draft.text(),
        "on my way",
        "and keeps the draft"
    );
}

#[test]
fn up_in_an_empty_composer_edits_ones_last_message_in_its_row() {
    let (mut app, _folder) = preview();
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        ui.tap_key(keyboard::Key::Named(key::Named::ArrowUp));
    });
    let item = app.composer.editing.clone().expect("an edit started");
    let own = app.client.state().message(&item).expect("the message");
    assert!(own.own, "the last of this account's own");
    let before = own.body.clone();
    assert_eq!(
        app.composer.edit.text(),
        before,
        "the edit starts with its text"
    );
    // Escape cancels it, and the text stays.
    interact(&mut app, |ui| {
        ui.click(Id::new(EDIT)).expect("the edit's field");
        ui.tap_key(keyboard::Key::Named(key::Named::Escape));
    });
    assert!(app.composer.editing.is_none());
    // Again, and Enter saves what was added at its end.
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        ui.tap_key(keyboard::Key::Named(key::Named::ArrowUp));
    });
    interact(&mut app, |ui| {
        ui.click(Id::new(EDIT)).expect("the edit's field");
        ui.tap_key(keyboard::Key::Named(key::Named::End));
        chord(ui, key::Named::End, keyboard::Modifiers::CTRL);
        ui.typewrite(" Now?");
        ui.tap_key(keyboard::Key::Named(key::Named::Enter));
    });
    assert!(app.composer.editing.is_none(), "Enter saves and ends it");
    let saved = app.client.state().message(&item).expect("the message");
    assert_eq!(saved.body, format!("{before} Now?"));
}

#[test]
fn a_colon_word_suggests_emoji_and_enter_takes_the_first() {
    let (mut app, _folder) = preview();
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        ui.typewrite("nice :thumbsu");
    });
    assert!(
        !app.composer.suggest.emoji.is_empty(),
        "emoji are suggested"
    );
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        ui.tap_key(keyboard::Key::Named(key::Named::End));
        ui.tap_key(keyboard::Key::Named(key::Named::Enter));
    });
    assert!(
        app.composer.draft.text().starts_with("nice 👍"),
        "the emoji took the word's place: {:?}",
        app.composer.draft.text()
    );
    assert!(app.composer.suggest.emoji.is_empty(), "and the list closed");
}

#[test]
fn up_on_the_first_suggestion_goes_round_to_the_last() {
    let (mut app, _folder) = preview();
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        ui.typewrite("nice :smil");
    });
    let last = app
        .composer
        .suggest
        .emoji
        .last()
        .expect("emoji are suggested")
        .clone();
    assert!(app.composer.suggest.emoji.len() > 1, "more than one");
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        ui.tap_key(keyboard::Key::Named(key::Named::End));
        ui.tap_key(keyboard::Key::Named(key::Named::ArrowUp));
        ui.tap_key(keyboard::Key::Named(key::Named::Enter));
    });
    assert!(
        app.composer.draft.text().starts_with(&format!(
            "nice {}",
            backcord_core::emoji::composer_text(&last.key)
        )),
        "the last took the word's place: {:?}",
        app.composer.draft.text()
    );
}

#[test]
fn the_emoji_pickers_search_puts_its_first_match_in_the_composer() {
    let (mut app, _folder) = preview();
    let _ = app.update(Message::OpenPicker(Target::Composer, Tab::Emoji));
    assert!(app.win.picker.is_open());
    interact(&mut app, |ui| {
        ui.click(Id::new(FIELD)).expect("the picker's search");
        ui.typewrite("grinning face");
    });
    interact(&mut app, |ui| {
        ui.click(Id::new(FIELD)).expect("the picker's search");
        ui.tap_key(keyboard::Key::Named(key::Named::Enter));
    });
    assert!(
        app.win.picker.is_open(),
        "the picker stays open for the next emoji"
    );
    assert!(
        app.composer.draft.text().contains('😀'),
        "{:?}",
        app.composer.draft.text()
    );
}

#[test]
fn forward_in_a_messages_menu_opens_the_dialog_which_ticks_and_closes() {
    let (mut app, _folder) = preview();
    interact(&mut app, |ui| right_click(ui, OWN));
    interact(&mut app, |ui| {
        ui.click("Forward").expect("Forward");
    });
    assert!(app.client.state().forwarding.is_some());
    assert!(shows(&app, "Forward To"));
    let first = app
        .client
        .state()
        .forward_places()
        .first()
        .map(|room| room.id.clone())
        .expect("somewhere to forward to");
    let _ = app.update(Message::Forward(crate::forward::Event::Choose(first)));
    let chosen = &app.client.state().forwarding.as_ref().expect("open").chosen;
    assert_eq!(chosen.len(), 1, "the place is ticked");
    window_key(&mut app, keyboard::Key::Named(key::Named::Escape));
    assert!(app.client.state().forwarding.is_none(), "Escape closes it");
}

#[test]
fn shift_tab_steps_into_the_messages_and_r_replies_to_the_one_stepped_on() {
    let (mut app, _folder) = preview();
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        chord(ui, key::Named::Tab, keyboard::Modifiers::SHIFT);
    });
    let newest = app.timeline.messages.last().expect("messages").item.clone();
    assert_eq!(
        app.keyed.as_ref(),
        Some(&newest),
        "the newest is stepped on"
    );
    assert_eq!(
        app.pointed.message.as_deref(),
        Some(newest.as_str()),
        "and lit"
    );
    window_key(&mut app, keyboard::Key::Named(key::Named::ArrowUp));
    let stepped = app.keyed.clone().expect("still stepping");
    assert_ne!(stepped, newest, "Up steps to an earlier message");
    let author = app
        .client
        .state()
        .message(&stepped)
        .expect("the message")
        .author
        .clone();
    window_key(&mut app, keyboard::Key::Character("r".into()));
    match app.client.state().compose() {
        Some(Compose::Reply { author: to, .. }) => assert_eq!(*to, author),
        _ => panic!("R didn't reply"),
    }
    assert!(app.keyed.is_none(), "replying goes back to the composer");
}

/// A key nothing took with `modifiers` held, as the window hands it on.
fn window_chord(app: &mut crate::app::App, key: keyboard::Key, modifiers: keyboard::Modifiers) {
    let _ = app.update(Message::Key(key, modifiers));
}

#[test]
fn typing_with_nothing_focused_goes_to_the_composer() {
    let (mut app, _folder) = preview();
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        ui.typewrite("Hello");
    });
    let letter = |text: &str| keyboard::Key::Character(text.into());

    // Not under the settings or a popup.
    let _ = app.open_settings(crate::settings::Section::Account);
    window_key(&mut app, letter("x"));
    let _ = app.close_settings();
    app.call.popup = Some(crate::call::Popup::Link);
    window_key(&mut app, letter("x"));
    app.call.popup = None;
    // Nor with Ctrl held, nor keys that write nothing, nor Enter.
    window_chord(&mut app, letter("x"), keyboard::Modifiers::CTRL);
    window_key(&mut app, keyboard::Key::Named(key::Named::ArrowDown));
    window_key(&mut app, keyboard::Key::Named(key::Named::Enter));
    assert_eq!(app.composer.draft.text(), "Hello");
    assert!(
        app.client
            .state()
            .messages
            .iter()
            .all(|m| m.body != "Hello")
    );

    // The text goes on the end, and Backspace edits it there.
    window_key(&mut app, keyboard::Key::Named(key::Named::Space));
    window_key(&mut app, letter("w"));
    window_key(&mut app, keyboard::Key::Named(key::Named::Backspace));
    window_key(&mut app, letter("Y"));
    assert_eq!(app.composer.draft.text(), "Hello Y");
    assert_eq!(app.client.state().draft(), "Hello Y");
    assert_eq!(app.composer.draft.caret(), "Hello Y".len());
}

#[test]
fn ctrl_v_with_nothing_focused_pastes_in_the_composer() {
    let (mut app, _folder) = preview();
    // The tasks don't run here: work for them means the clipboard is read
    // for the composer, and the composer takes the keys.
    let paste = |app: &mut crate::app::App| {
        app.update(Message::Key(
            keyboard::Key::Character("v".into()),
            keyboard::Modifiers::CTRL,
        ))
        .units()
    };
    app.call.popup = Some(crate::call::Popup::Link);
    // The first message after a popup opens takes the keys off what's under.
    let _ = paste(&mut app);
    assert_eq!(paste(&mut app), 0, "not under a popup, as typing isn't");
    app.call.popup = None;
    assert!(paste(&mut app) > 0);

    // Stepping through the messages, it leaves them, as Discord's paste
    // with a message focused goes to the composer.
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        chord(ui, key::Named::Tab, keyboard::Modifiers::SHIFT);
    });
    assert!(app.keyed.is_some());
    assert!(paste(&mut app) > 0);
    assert!(app.keyed.is_none());
}

#[test]
fn stepping_through_the_messages_only_letters_and_digits_leave_them() {
    let (mut app, _folder) = preview();
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        chord(ui, key::Named::Tab, keyboard::Modifiers::SHIFT);
    });
    assert!(app.keyed.is_some());
    window_key(&mut app, keyboard::Key::Character("?".into()));
    assert!(app.keyed.is_some(), "a sign stays");
    assert_eq!(app.composer.draft.text(), "");
    window_key(&mut app, keyboard::Key::Character("x".into()));
    assert!(app.keyed.is_none(), "a letter leaves");
    assert_eq!(app.composer.draft.text(), "x");
}

#[test]
fn show_more_under_a_long_message_unfolds_it() {
    let (mut app, _folder) = preview();
    app.layout.collapse_long = true;
    // Quoted and plain lines in turn, each a part of its own.
    let mut lines: Vec<String> = (1..=20)
        .map(|line| {
            let quote = if line % 2 == 1 { "> " } else { "" };
            format!("{quote}line {line}")
        })
        .collect();
    lines.push("> the end".into());
    super::change(&mut app, |state| {
        state.messages = std::sync::Arc::new(vec![std::sync::Arc::new(
            backcord_core::chat::ChatMessage {
                item: "long".into(),
                author: "Sam".into(),
                body: format!("{}\n\nlast words", lines.join("\n")),
                formatted: true,
                edited: true,
                timestamp: 1,
                ..Default::default()
            },
        )]);
    });
    assert!(shows(&app, "line 2"));
    assert!(!shows(&app, "the end"), "cut off");
    assert!(shows(&app, "(edited)"), "its mark beside Show more");
    // The body's cut-off lines lie under Show more: the press is its.
    interact(&mut app, |ui| {
        ui.click("Show more").expect("Show more");
    });
    assert!(
        app.timeline
            .revealed
            .contains(&crate::message::fold_key("long")),
        "unfolded"
    );
    // Laid out again at its whole height, as the rows measure it.
    interact(&mut app, |_| {});
    assert!(shows(&app, "Show less"));
    assert!(shows(&app, "the end"));
}

#[test]
fn an_at_words_suggestions_follow_the_members_as_they_change() {
    let (mut app, _folder) = preview();
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        ui.typewrite("hi @Zo");
    });
    assert!(!shows(&app, "Zoe"), "no Zoe yet");
    // Zoe joins while the word is open.
    super::change(&mut app, |state| {
        for members in state.members.iter_mut().flatten() {
            let members = std::sync::Arc::make_mut(members);
            let mut zoe = members[0].clone();
            zoe.id = "zoe".into();
            zoe.name = "Zoe".into();
            zoe.username = Some("zoe".into());
            members.push(zoe);
        }
    });
    assert!(crate::suggest::suggesting(
        app.ctx(),
        crate::composer::Writing::Draft
    ));
    assert!(shows(&app, "Zoe"), "suggested once she's a member");
}

#[test]
fn push_to_talks_own_key_types_nothing_in_a_call_and_the_others_do() {
    use backcord_core::application::Action;
    let (mut app, _folder) = preview();
    // In the preview's call, a channel open to write in.
    for room in ["lounge", "general"] {
        app.client.dispatch(Action::SelectRoom(room.into()));
        let _ = app.sync();
    }
    assert!(app.client.state().voice.active(), "the preview joins");
    super::change(&mut app, |state| state.voice.muted = false);
    let v = key::Physical::Code(key::Code::KeyV);
    app.layout.voice.input_mode = crate::layout::InputMode::PushToTalk;
    app.layout.voice.push_to_talk_key =
        backcord_core::keybinds::Shortcut::new(vec![backcord_core::keybinds::Key {
            scancode: crate::keybinds::scancode(v).expect("V's scan code"),
            name: "V".into(),
            trigger: None,
        }]);
    let _ = crate::keybinds::watch_keybinds(&mut app);
    let press = |app: &mut crate::app::App, text: &str, code: key::Code| {
        let _ = app.update(Message::Pressed(
            keyboard::Key::Character(text.into()),
            keyboard::Modifiers::default(),
            key::Physical::Code(code),
            Some(text.to_owned()),
        ));
    };
    // Other keys type while it's held; its own press doesn't.
    press(&mut app, "h", key::Code::KeyH);
    press(&mut app, "v", key::Code::KeyV);
    press(&mut app, "i", key::Code::KeyI);
    assert_eq!(app.composer.draft.text(), "hi");
    // Muted, it sends nothing, so it types.
    super::change(&mut app, |state| state.voice.muted = true);
    press(&mut app, "v", key::Code::KeyV);
    assert_eq!(app.composer.draft.text(), "hiv");
}

#[test]
fn the_composer_sends_on_enter() {
    let (mut app, _folder) = preview();
    let before = app.client.state().messages.len();
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        ui.typewrite("hello there");
        ui.tap_key(keyboard::Key::Named(key::Named::Enter));
    });
    let messages = &app.client.state().messages;
    assert_eq!(messages.len(), before + 1);
    assert_eq!(messages.last().expect("sent").body, "hello there");
    assert!(
        app.composer.draft.is_empty(),
        "the core empties the draft once sent"
    );
    assert!(shows(&app, "hello there"));
}

/// The window on #general of a Discord server whose app, Status Bot, has
/// `ping` (no options), `echo` (a text option) and `extra` more commands
/// named `cmd0`, `cmd1`…, with `/` typed in the composer.
/// #general of Discord server "Test", where Alice holds `extra` too.
pub(super) fn in_general(extra: u64) -> (crate::app::App, tempfile::TempDir) {
    in_general_slowed(extra, 0)
}

/// #general, with a slowmode of `slowmode` seconds.
fn in_general_slowed(extra: u64, slowmode: u32) -> (crate::app::App, tempfile::TempDir) {
    use backcord_core::{
        application::{Action, Navigation},
        chat::Event,
    };
    let (mut app, folder) = super::server::discord_server(extra, |server, _| {
        server.text_channels[0].slowmode = slowmode;
    });
    app.client
        .dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.client
        .dispatch(Action::SelectRoom("discord:10:11".into()));
    app.client.apply(Event::Timeline {
        room: "discord:10:11".into(),
        messages: Vec::new(),
    });
    let _ = app.sync();
    (app, folder)
}

fn with_commands(extra: usize) -> (crate::app::App, tempfile::TempDir) {
    let mut commands = vec![
        serde_json::json!({"id": "501", "application_id": "500", "version": "1", "type": 1,
                           "name": "ping", "description": "Pong", "default_member_permissions": null}),
        serde_json::json!({"id": "502", "application_id": "500", "version": "1", "type": 1,
                           "name": "echo", "description": "Says it back", "default_member_permissions": null,
                           "options": [{"type": 3, "name": "text", "description": "What to say", "required": true}]}),
    ];
    for at in 0..extra {
        commands.push(
            serde_json::json!({"id": (600 + at).to_string(), "application_id": "500",
            "version": "1", "type": 1, "name": format!("cmd{at}"), "description": "More",
            "default_member_permissions": null}),
        );
    }
    with_these_commands(&commands)
}

/// As [`with_commands`], the app's commands being `commands`.
fn with_these_commands(commands: &[serde_json::Value]) -> (crate::app::App, tempfile::TempDir) {
    use backcord_core::{
        application::{Action, Navigation},
        backcord_discord::{
            commands::USE_APPLICATION_COMMANDS,
            ready::{Channel, permission},
        },
        chat::{CommandIndex, Event},
    };
    use std::sync::Arc;
    // Files may go, as the tests of a command's file option and of waiting
    // files need.
    // Writing in the thread takes a permission of its own, its commands too.
    let (mut app, folder) = super::server::discord_server(
        USE_APPLICATION_COMMANDS | permission::ATTACH_FILES | permission::SEND_MESSAGES_IN_THREADS,
        // The thread that shows beside in some: a command's place is
        // Discord's own, not the window's list of rooms.
        |server, _| {
            server.threads.push(Channel {
                id: "30".into(),
                name: "Plans".into(),
                parent: Some("11".into()),
                thread: Some(Box::default()),
                ..Default::default()
            });
        },
    );
    app.client
        .dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.client
        .dispatch(Action::SelectRoom("discord:10:11".into()));
    app.client.apply(Event::Timeline {
        room: "discord:10:11".into(),
        messages: Vec::new(),
    });
    let _ = app.sync();
    let index = serde_json::json!({
        "version": "1",
        "applications": [{"id": "500", "name": "Status Bot", "description": "", "icon": null, "flags": "0"}],
        "application_commands": commands,
    });
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        ui.typewrite("/");
    });
    app.client.apply(Event::CommandIndex {
        room: "discord:10:11".into(),
        index: Ok(Arc::new(CommandIndex::parse(&index, false))),
    });
    let _ = app.sync();
    (app, folder)
}

/// The `/` list offers Discord's built-in commands after the apps', each
/// labelled "Built-In"; a click writes its name, and Enter sends what
/// Discord's client sends for it.
#[test]
fn a_built_in_command_is_picked_and_sent() {
    let (mut app, _folder) = with_commands(0);
    crate::composer::replace_text(&mut app, crate::composer::Writing::Draft, "/shr".into(), 4);
    let _ = app.sync();
    assert!(shows(&app, "BUILT-IN"), "only built-in commands fit");
    assert!(shows(&app, "Built-In"));
    assert!(shows(&app, r"Appends ¯\_(ツ)_/¯ to your message."));
    interact(&mut app, |ui| {
        ui.click("/shrug").expect("shrug in the list");
    });
    assert_eq!(app.client.state().draft(), "/shrug ");
    assert!(app.client.state().command_draft().is_none());
    crate::composer::replace_text(
        &mut app,
        crate::composer::Writing::Draft,
        "/shrug ok".into(),
        9,
    );
    app.client.sent.clear();
    let _ = app.update(Message::Write(crate::composer::Event::Field(
        crate::composer::Writing::Draft,
        crate::field::Event::Send,
    )));
    let sent: Vec<&str> = app
        .client
        .sent
        .iter()
        .filter_map(|command| match command {
            backcord_core::chat::Command::Send { body, .. } => Some(body.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(sent, [r"ok ¯\_(ツ)_/¯"]);
}

#[test]
fn escape_stops_a_command_once_its_list_is_gone() {
    let (mut app, _folder) = with_commands(0);
    assert!(shows(&app, "/ping"), "the list offers the commands");
    interact(&mut app, |ui| {
        ui.click("/ping").expect("ping in the list");
    });
    assert!(
        app.client.state().command_draft().is_some(),
        "ping is written"
    );
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        ui.tap_key(keyboard::Key::Named(key::Named::Escape));
    });
    assert!(
        app.client.state().command_draft().is_none(),
        "Escape stops writing a command with no options"
    );
    assert!(app.composer.draft.is_empty(), "and empties the composer");
    assert!(!shows(&app, "/ping"));
}

#[test]
fn the_command_list_scrolls_past_its_eight_rows() {
    use iced::{Settings, mouse};
    let (mut app, _folder) = with_commands(20);
    assert!(shows(&app, "/ping"));
    assert!(!shows(&app, "/cmd10"), "eight rows show at once");
    let mut ui = Simulator::with_size(Settings::default(), app.shell.frame, app.view());
    let first = ui
        .find("/ping")
        .expect("the list")
        .visible_bounds()
        .expect("in view");
    ui.point_at(first.center());
    ui.simulate(crate::widgets::swipe(-10.0 * 44.0));
    let scrolled: Vec<f32> = ui
        .into_messages()
        .filter_map(|message| match message {
            Message::Write(crate::composer::Event::CommandsScrolled(down)) => Some(down),
            _ => None,
        })
        .collect();
    assert_eq!(scrolled.last(), Some(&440.0), "{scrolled:?}");
    let _ = app.update(Message::Write(crate::composer::Event::CommandsScrolled(
        440.0,
    )));
    // The rows down there are built, and a click on one picks it.
    let mut ui = Simulator::with_size(Settings::default(), app.shell.frame, app.view());
    ui.point_at(first.center());
    ui.simulate(crate::widgets::swipe(-10.0 * 44.0));
    let row = ui
        .find("/cmd10")
        .expect("a row scrolled to")
        .visible_bounds()
        .expect("in view");
    ui.point_at(row.center());
    ui.simulate([
        iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
    ]);
    for message in ui.into_messages() {
        let _ = app.update(message);
    }
    assert_eq!(
        app.client
            .state()
            .command_draft()
            .map(|command| command.name.as_str()),
        Some("cmd10")
    );
}

/// A text that starts with a slash and no command fits is a message, so it's
/// previewed as one.
#[test]
fn a_path_is_previewed_and_a_command_being_looked_for_isnt() {
    let (mut app, _folder) = with_commands(0);
    let mut write = |words: &str| {
        let at = words.len();
        crate::composer::replace_text(&mut app, crate::composer::Writing::Draft, words.into(), at);
        let _ = app.sync();
        shows(&app, "Preview")
    };
    assert!(!write("/pi"), "/ping is offered");
    assert!(write("/usr/share is a folder"));
}

/// The rail beside the list goes to a section, and lights its first command;
/// Page Down goes over several and stops at the last.
#[test]
fn the_command_lists_rail_goes_to_a_section() {
    use crate::composer::{Event, Writing};
    let (mut app, _folder) = with_commands(20);
    assert!(shows(&app, "Status Bot"), "its section is named");
    assert!(!shows(&app, "/nick"));
    // No row has a slash for its app's icon, and what's typed so far isn't
    // previewed as a message under the list.
    assert!(!shows(&app, "/"));
    assert!(!shows(&app, "Preview"));
    let _ = app.update(Message::Write(Event::CommandSection(1)));
    let count = app.client.app.command_rows().len();
    assert_eq!(app.composer.suggest.lit(count), 22, "the first built-in");
    let down = app.composer.suggest.command_offset;
    assert!(down > 20.0 * 44.0, "{down}");
    let _ = app.update(Message::Write(Event::CommandSection(0)));
    assert_eq!(app.composer.suggest.command_offset, 0.0);
    let page = || {
        let step = crate::field::Event::Step(crate::field::PAGE);
        Message::Write(Event::Field(Writing::Draft, step))
    };
    let _ = app.update(page());
    assert_eq!(app.composer.suggest.lit(count), 7);
    for _ in 0..10 {
        let _ = app.update(page());
    }
    assert_eq!(app.composer.suggest.lit(count), count - 1);
}

/// On its way to a section the list says where it is on every frame: that
/// moves nothing, until it goes somewhere else.
#[test]
fn a_list_on_its_way_to_a_section_is_taken_as_there() {
    use crate::composer::Event;
    let (mut app, _folder) = with_commands(20);
    let _ = app.update(Message::Write(Event::CommandSection(1)));
    let there = app.composer.suggest.command_offset;
    let mut says = |down: f32| {
        let _ = app.update(Message::Write(Event::CommandsScrolled(down)));
        app.composer.suggest.command_offset
    };
    for left in [300.0, 120.0, 0.0] {
        assert_eq!(says(there - left), there, "{left} left");
    }
    assert_eq!(says(there - 60.0), there - 60.0, "a wheel took it back");
}

/// With two thousand commands the list is worked out once for all that's
/// drawn and pressed between two syncs, and only the rows near its view are
/// built.
#[test]
fn two_thousand_commands_are_gone_through_once_and_few_are_built() {
    let (mut app, _folder) = with_commands(2_000);
    let list = |app: &crate::app::App| {
        crate::commands::command_list(app.ctx(), crate::composer::Writing::Draft).expect("open")
    };
    let first = list(&app);
    assert!(first.rows.len() > 2_000);
    assert!(std::rc::Rc::ptr_eq(&first, &list(&app)), "worked out once");
    let mut built = 0;
    {
        let size = app.shell.frame;
        let mut ui = Simulator::with_size(iced::Settings::default(), size, app.view());
        let _ = ui.find(|candidate: iced_test::selector::Candidate<'_>| {
            if let iced_test::selector::Candidate::Text { content, .. } = &candidate {
                built += usize::from(content.starts_with("/cmd"));
            }
            None::<()>
        });
    }
    assert!((8..=16).contains(&built), "{built}");
    assert!(std::rc::Rc::ptr_eq(&first, &list(&app)), "drawn from it");
    let _ = app.sync();
    assert!(
        !std::rc::Rc::ptr_eq(&first, &list(&app)),
        "a sync asks anew"
    );
}

/// A list under a still pointer leaves the light alone; moved, it lights the
/// row it's on, told from the list's foot.
#[test]
fn a_moved_pointer_lights_its_command() {
    use crate::composer::Event;
    let (mut app, _folder) = with_commands(20);
    let at = |app: &mut crate::app::App, y: f32| {
        let at = iced::Point::new(40.0, 8.0 * 44.0 - y);
        let _ = app.update(Message::Write(Event::CommandPointer(at)));
        app.composer.suggest.lit(1000)
    };
    assert_eq!(at(&mut app, 100.0), 0, "it opened there");
    assert_eq!(at(&mut app, 100.0), 0);
    assert_eq!(at(&mut app, 101.0), 2);
}

/// Enter runs a command that needs nothing more, though the options it may
/// take are listed; the arrows go to them first.
#[test]
fn enter_runs_a_command_past_its_optional_options() {
    use crate::composer::{Event, Writing};
    let (mut app, _folder) = with_these_commands(&[serde_json::json!({
        "id": "501", "application_id": "500", "version": "1", "type": 1,
        "name": "roll", "description": "Rolls", "default_member_permissions": null,
        "options": [{"type": 4, "name": "sides", "description": "How many"}]
    })]);
    interact(&mut app, |ui| {
        ui.click("/roll").expect("roll in the list");
    });
    assert!(shows(&app, "+1 more"));
    assert!(shows(&app, "How many"), "the option is offered");
    let pills = |app: &crate::app::App| app.composer.suggest.kept(Writing::Draft).pills.shown();
    assert_eq!(pills(&app), [1], "+1 more comes in");
    let field = |event| Message::Write(Event::Field(Writing::Draft, event));
    let _ = app.update(field(crate::field::Event::Step(1)));
    let _ = app.update(field(crate::field::Event::Choose));
    let focused = |app: &crate::app::App| {
        let command = app.client.state().command_draft().expect("written");
        command.focused
    };
    assert_eq!(focused(&app), 0);
    assert!(!shows(&app, "+1 more"));
    assert_eq!(pills(&app), [0], "then the option");
    assert!(shows(&app, "How many"), "what it's for, over the composer");
    let _ = app.update(field(crate::field::Event::BackFromEmpty));
    assert_eq!(focused(&app), 1, "it's taken off");
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        ui.tap_key(keyboard::Key::Named(key::Named::Enter));
    });
    assert!(app.client.state().command_draft().is_none(), "it ran");
}

/// A command's name longer than the composer's line is cut to it.
#[test]
fn a_long_commands_name_stays_in_the_composer() {
    use crate::composer::{Event, Writing};
    let name = "announcement-".repeat(12);
    let (mut app, _folder) = with_these_commands(&[serde_json::json!({
        "id": "501", "application_id": "500", "version": "1", "type": 1,
        "name": name, "description": "Says it", "default_member_permissions": null
    })]);
    let choose = Event::Field(Writing::Draft, crate::field::Event::Choose);
    let _ = app.update(Message::Write(choose));
    let command = app.client.state().command_draft().expect("written");
    assert_eq!(command.name, name);
    let edge = crate::conversation::chat_right(&app);
    let mut ui = Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    let mut found = Vec::new();
    let _ = ui.find(|candidate: iced_test::selector::Candidate<'_>| {
        if let iced_test::selector::Candidate::Text {
            content, bounds, ..
        } = candidate
            && content.starts_with("/announcement-")
        {
            found.push((content.to_owned(), bounds));
        }
        None::<()>
    });
    assert!(!found.is_empty(), "its name shows");
    for (shown, at) in found {
        assert!(shown.ends_with('…'), "{shown}");
        assert!(at.x + at.width < edge, "{at:?} past {edge}");
    }
}

/// A command's options stand on the composer's own line, which stays as tall:
/// the field in the pill of the one written, whose ends Left and Right leave
/// for the pill beside, and a click goes to any.
#[test]
fn a_commands_options_are_written_inside_their_pills() {
    let option = |name: &str, required: bool| {
        serde_json::json!({"type": 3, "name": name, "description": "Some words",
                           "required": required})
    };
    let (mut app, _folder) = with_these_commands(&[serde_json::json!({
        "id": "501", "application_id": "500", "version": "1", "type": 1,
        "name": "pick", "description": "Picks", "default_member_permissions": null,
        "options": [option("shape", true), option("colour", true), option("size", false)]
    })]);
    // Room for all of it on one line, beside the channels and the members.
    let wide = iced::Size::new(1500.0, 760.0);
    app.shell.frame = wide;
    let _ = app.update(Message::Shell(crate::shell::Event::Resized(wide)));
    interact(&mut app, |ui| {
        ui.click("/pick").expect("pick in the list");
    });
    let focused = |app: &crate::app::App| {
        let command = app.client.state().command_draft().expect("written");
        command.focused
    };
    assert_eq!(focused(&app), 0);
    {
        let size = app.shell.frame;
        let mut ui = Simulator::with_size(iced::Settings::default(), size, app.view());
        let name = ui.find("/pick").expect("the command's name");
        let name = name.visible_bounds().expect("in view");
        let field = ui.find(Id::new(COMPOSER)).expect("the field");
        let field = field.visible_bounds().expect("in view");
        let off = field.center_y() - name.center_y();
        assert!(off.abs() < 3.0, "on one line: {off}");
        assert!(field.x > name.x + name.width, "after the name");
        assert!(field.width < 60.0, "as wide as its text: {}", field.width);
    }
    assert_eq!(app.composer.draft.height(), crate::composer::HEIGHT);
    assert!(shows(&app, "colour"));
    assert!(shows(&app, "+1 more"));
    let press = |app: &mut crate::app::App, words: &str, keys: &[key::Named]| {
        interact(app, |ui| {
            ui.click(Id::new(COMPOSER)).expect("the field");
            ui.typewrite(words);
            for named in keys {
                ui.tap_key(keyboard::Key::Named(*named));
            }
        });
    };
    press(&mut app, "hi", &[key::Named::ArrowRight]);
    assert_eq!(focused(&app), 1, "past the end of the first");
    assert!(app.composer.draft.is_empty());
    assert!(shows(&app, "hi"), "the first shows its value");
    press(&mut app, "", &[key::Named::ArrowLeft]);
    assert_eq!(focused(&app), 0, "back past the start of the second");
    assert_eq!(app.composer.draft.text(), "hi");
    assert!(!shows(&app, "Preview"), "an option isn't a message");
    assert_eq!(app.composer.draft.caret(), 2, "at the end of the first");
    press(&mut app, "", &[key::Named::Home, key::Named::ArrowLeft]);
    assert_eq!(focused(&app), 0, "nothing before the first");
    interact(&mut app, |ui| {
        ui.click("colour").expect("its pill");
    });
    assert_eq!(focused(&app), 1, "a click takes it");
}

/// A timeout says for how much longer, in minutes rounded up, and until
/// when, by the twelve-hour clock when chosen: under the composer, and in
/// the call's dock when it took this account out of voice.
#[test]
fn the_timed_out_line_says_for_how_long_and_until_when() {
    use std::sync::Arc;
    let (mut app, _folder) = with_commands(0);
    app.layout.prefs.twelve_hour_clock = true;
    let until = backcord_core::clock::now_ms() + 90 * 60_000;
    super::change(&mut app, |state| {
        let room = state
            .rooms
            .iter_mut()
            .find(|room| room.id == "discord:10:11")
            .expect("#general");
        Arc::make_mut(room).timed_out_until = Some(until);
    });
    let line = format!(
        "You're timed out in this server for 1h 30m, until {}.",
        crate::place_menus::until(until / 1000, true)
    );
    assert!(line.contains(" PM.") || line.contains(" AM."), "{line}");
    assert!(shows(&app, &line), "under the composer: {line}");
    super::change(&mut app, |state| {
        state.voice.room = Some("discord:10:11".into());
        state.voice.error = Some("You were disconnected from the voice channel.".into());
    });
    assert!(shows(&app, "You were disconnected from the voice channel."));
    assert_eq!(
        crate::composer::timed_out_line(until, true),
        line,
        "the dock says it the same"
    );
    let mut ui =
        super::Simulator::with_size(super::Settings::default(), app.shell.frame, app.view());
    let mut lines = 0;
    let _ = ui.find(|candidate: super::Candidate<'_>| {
        if let super::Candidate::Text { content, .. } = candidate
            && content == line
        {
            lines += 1;
        }
        None::<()>
    });
    assert_eq!(lines, 2, "the composer's and the dock's");
}

/// With Matrix, the line under the composer says whether the room is
/// end-to-end encrypted, and why an unencrypted one can't be written in.
#[cfg(feature = "matrix")]
#[test]
fn a_matrix_rooms_composer_says_whether_it_is_encrypted() {
    use backcord_core::network::Network;
    use std::sync::Arc;
    let (mut app, _folder) = preview();
    let matrix = |app: &mut crate::app::App, encrypted: bool| {
        super::change(app, |state| {
            // Signed in, out of the preview, on a verified device.
            state.preview = false;
            state.account = Some("@me:example.org".into());
            state.trusted = true;
            let selected = state.selected.clone();
            let room = state
                .rooms
                .iter_mut()
                .find(|room| Some(&room.id) == selected.as_ref())
                .expect("a room open");
            let room = Arc::make_mut(room);
            room.network = Network::Matrix;
            room.encrypted = encrypted;
        });
    };
    matrix(&mut app, true);
    assert!(shows(
        &app,
        "End-to-end encrypted. Enter to send, Shift+Enter for a new line."
    ));
    matrix(&mut app, false);
    assert!(shows(&app, "Unencrypted room. Reading only in this build."));
}

#[test]
fn a_waiting_file_without_a_preview_shows_its_spoiler_cover() {
    use backcord_core::application::Action;
    let (mut app, folder) = with_commands(0);
    let notes = folder.path().join("notes.txt");
    std::fs::write(&notes, "plans").expect("a file");
    app.client.dispatch(Action::Stage(vec![notes]));
    let _ = app.sync();
    assert!(shows(&app, "notes.txt"), "the file waits");
    assert!(!shows(&app, "SPOILER"));
    let _ = app.update(Message::Write(crate::composer::Event::Uploads(
        crate::uploads::Event::Spoiler(0),
    )));
    assert!(shows(&app, "SPOILER"), "its icon is covered");
}

/// A tile among others has every button in reach: Remove on top, and Move
/// Later at the picture's lower right, where they'd been squeezed out.
#[test]
fn a_waiting_file_among_others_keeps_all_its_buttons() {
    use backcord_core::application::Action;
    use iced_test::simulator::click;
    let (mut app, folder) = with_commands(0);
    let files: Vec<_> = ["one.txt", "two.txt", "three.txt"]
        .into_iter()
        .map(|name| {
            let path = folder.path().join(name);
            std::fs::write(&path, name).expect("a file");
            path
        })
        .collect();
    app.client.dispatch(Action::Stage(files));
    let _ = app.sync();
    let names = |app: &crate::app::App| -> Vec<String> {
        app.client
            .state()
            .staged()
            .iter()
            .map(|file| file.name.clone())
            .collect()
    };
    // From the middle tile's name, 6 px in and under its 86 px picture.
    let press = |app: &mut crate::app::App, name: &str, x: f32, y: f32| {
        interact(app, |ui| {
            let at = ui.find(name).expect("the tile's name").bounds();
            ui.point_at(iced::Point::new(at.x - 6.0 + x, at.y - 94.0 + y));
            ui.simulate(click());
        });
    };
    press(&mut app, "two.txt", 120.0 - 22.0, 74.0);
    assert_eq!(names(&app), ["one.txt", "three.txt", "two.txt"], "later");
    press(&mut app, "three.txt", 22.0, 74.0);
    assert_eq!(names(&app), ["three.txt", "one.txt", "two.txt"], "earlier");
    press(&mut app, "one.txt", 120.0 - 18.0, 18.0);
    assert_eq!(names(&app), ["three.txt", "two.txt"], "removed");
}

/// The counter keeps its place under an empty composer: the box doesn't
/// move up as the first letter is typed.
#[test]
fn the_first_letter_typed_leaves_the_composer_where_it_is() {
    let (mut app, _folder) = in_general(0);
    let empty = crate::composer::composer_top(&app);
    assert!(!shows(&app, "0/2000"));
    crate::composer::replace_text(&mut app, crate::composer::Writing::Draft, "a".into(), 1);
    assert_eq!(crate::composer::composer_top(&app), empty);
    assert!(shows(&app, "1/2000"));
}

/// A command picked took the counter's line away, and the box dropped.
#[test]
fn a_command_picked_leaves_the_composers_foot_as_tall() {
    let (mut app, _folder) = with_commands(0);
    let foot = |app: &crate::app::App| {
        let drawn = app.composer.draft.height().max(crate::composer::HEIGHT);
        app.window.height - crate::composer::composer_top(app) - drawn
    };
    let before = foot(&app);
    interact(&mut app, |ui| {
        ui.click("/echo").expect("echo in the list");
    });
    assert!(app.client.state().command_draft().is_some());
    assert!((foot(&app) - before).abs() < 0.01);
    let count = crate::composer::composer_look(app.ctx()).count;
    assert_eq!(count.expect("its place kept").length, 0, "nothing counted");
}

/// An address pasted over selected words links them; pasted as plain text,
/// it takes their place.
#[test]
fn an_address_pasted_over_words_links_them() {
    use crate::composer::{Event, Writing, linked_words};
    let address = "https://example.org/a_(b)";
    let (mut app, _folder) = in_general(0);
    for (plain, expected) in [
        (false, "[the plan](https://example.org/a_(b))"),
        (true, address),
    ] {
        crate::composer::replace_text(&mut app, Writing::Draft, "the plan".into(), 8);
        app.composer
            .draft
            .act(crate::field::MenuEdit::SelectAll, None);
        let _ = app.update(Message::Write(Event::Pasted(
            Writing::Draft,
            Some(address.into()),
            plain,
        )));
        assert_eq!(app.composer.draft.text(), expected);
    }
    assert_eq!(linked_words("", "a\nb", address), None, "several lines");
    assert_eq!(linked_words("", "https://example.com", address), None);
    assert_eq!(linked_words("`a ", "b", address), None, "in code");
    assert_eq!(linked_words("", "a", "https://example.org and more"), None);
    assert_eq!(linked_words("", "a", "plain words"), None);
}

/// Files waiting in the composer go on Enter with no text written, as in
/// Discord's client: the message is the files alone.
#[test]
fn files_alone_send_on_enter_without_text() {
    use backcord_core::application::{Action, Navigation};
    let (mut app, folder) = super::server::discord_server(
        backcord_core::backcord_discord::ready::permission::ATTACH_FILES,
        |_, _| {},
    );
    app.client
        .dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.client
        .dispatch(Action::SelectRoom("discord:10:11".into()));
    app.client.apply(backcord_core::chat::Event::Timeline {
        room: "discord:10:11".into(),
        messages: Vec::new(),
    });
    let _ = app.sync();
    let picture = folder.path().join("cat.png");
    std::fs::write(&picture, "not really a picture").expect("a file");
    let _ = app.update(Message::Write(crate::composer::Event::Uploads(
        crate::uploads::Event::Chosen("discord:10:11".into(), vec![picture]),
    )));
    assert_eq!(app.client.state().staged().len(), 1, "the file waits");
    assert!(app.composer.draft.is_empty(), "nothing written");
    assert!(app.client.state().can_send(), "the file alone can go");
    app.client.sent.clear();
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        ui.tap_key(keyboard::Key::Named(key::Named::Enter));
    });
    let sent: Vec<_> = app
        .client
        .sent
        .iter()
        .filter_map(|command| match command {
            backcord_core::chat::Command::Send {
                room, body, files, ..
            } => Some((room.as_str(), body.as_str(), files.len())),
            _ => None,
        })
        .collect();
    assert_eq!(
        sent,
        [("discord:10:11", "", 1)],
        "Enter sends the file without text"
    );
}

/// A picture pasted takes a moment to be read: it waits in the channel it was
/// pasted in, not in the one gone to meanwhile, and nor does a text.
#[test]
fn a_paste_stays_in_the_channel_it_was_made_in() {
    use backcord_core::application::{Action, Navigation};
    let (mut app, folder) = super::server::discord_server(
        backcord_core::backcord_discord::ready::permission::ATTACH_FILES,
        |_, _| {},
    );
    app.client
        .dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.client
        .dispatch(Action::SelectRoom("discord:10:11".into()));
    let _ = app.sync();
    super::change(&mut app, |state| state.selected = None);
    let picture = folder.path().join("cat.png");
    std::fs::write(&picture, "not really a picture").expect("a file");
    let pasted = |files| crate::uploads::Event::Clipboard("discord:10:11".into(), files);
    let read = crate::uploads::update(&mut app, pasted(None));
    assert_eq!(read.units(), 0, "no text is read");
    let _ = crate::uploads::update(&mut app, pasted(Some(vec![picture])));
    assert!(app.client.state().staged().is_empty(), "nothing here");
    super::change(&mut app, |state| {
        state.selected = Some("discord:10:11".into());
    });
    assert_eq!(app.client.state().staged().len(), 1, "it waits there");
}

#[test]
fn the_typing_lines_words_breathe_while_animations_play_and_hold_still_otherwise() {
    use iced::{Settings, window};
    use std::time::{Duration, Instant};
    let (mut app, _folder) = preview();
    super::change(&mut app, |state| {
        let room = state.selected.clone().expect("a room open");
        state.typing.insert(room, vec!["Sam".into()]);
    });
    assert!(shows(&app, "Sam is typing..."));
    // How bright the words are drawn `into` their breathing: the sum of
    // each pixel's brightest channel over them.
    let brightness = |app: &crate::app::App, into: Duration| -> u64 {
        let mut ui = Simulator::with_size(Settings::default(), app.shell.frame, app.view());
        let words = ui
            .find("Sam is typing...")
            .expect("the line")
            .visible_bounds()
            .expect("in view");
        ui.simulate([iced::Event::Window(window::Event::RedrawRequested(
            Instant::now() - into,
        ))]);
        let (width, _, rgba) = super::drawn(&mut ui);
        let scale = 2.0;
        let rows = (words.y * scale) as usize..((words.y + words.height) * scale) as usize;
        let columns = (words.x * scale) as usize..((words.x + words.width) * scale) as usize;
        rows.flat_map(|y| columns.clone().map(move |x| (y * width as usize + x) * 4))
            .map(|at| u64::from(rgba[at..at + 3].iter().copied().max().unwrap_or(0)))
            .sum()
    };
    // A quarter of a breath in, they're at their brightest; three
    // quarters in, at half of it. The picture is taken at the clock's time,
    // so a machine busy with other tests draws later into the breath than
    // asked: measured again, up to three times.
    let mut seen = (0, 0);
    let breathes = (0..3).any(|_| {
        seen = (
            brightness(&app, Duration::from_millis(360)),
            brightness(&app, Duration::from_millis(1080)),
        );
        seen.1 * 10 < seen.0 * 9
    });
    let (full, dim) = seen;
    assert!(breathes, "dimmer: {dim} against {full}");
    app.layout.prefs.animate = crate::layout::Animate::Never;
    let (full, dim) = (
        brightness(&app, Duration::from_millis(360)),
        brightness(&app, Duration::from_millis(1080)),
    );
    assert_eq!(dim, full, "held still");
}

/// The composer's "Aa" opens the formatting panel by it, whose Bold puts
/// Discord's Markdown around the selected words, still selected.
#[test]
fn the_formatting_buttons_bold_wraps_the_selected_words() {
    let (mut app, _folder) = preview();
    app.composer.draft.replace_selecting("say hi now", 4..6);
    crate::composer::keep_text(
        &mut app,
        crate::composer::Writing::Draft,
        "say hi now".into(),
    );
    interact(&mut app, |ui| {
        let _ = ui.click("Aa").expect("the formatting button");
    });
    assert!(app.format.is_some(), "the panel opened");
    assert!(shows(&app, "Italic"));
    interact(&mut app, |ui| {
        let _ = ui.click("Bold").expect("Bold in the panel");
    });
    assert!(app.format.is_none(), "the panel closed");
    assert_eq!(app.composer.draft.text(), "say **hi** now");
    assert_eq!(app.composer.draft.selected(), Some(6..8));
    assert_eq!(app.client.state().draft(), "say **hi** now");
}

/// A letter pressed and let go with Ctrl held.
fn ctrl_letter(ui: &mut Simulator<'_, Message>, letter: &str) {
    let key = keyboard::Key::Character(letter.into());
    ui.simulate([
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key.clone(),
            physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::CTRL,
            repeat: false,
            text: None,
        }),
        iced::Event::Keyboard(keyboard::Event::KeyReleased {
            key: key.clone(),
            modified_key: key,
            physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::CTRL,
        }),
    ]);
}

/// With Split Long Messages on, the counter past the limit opens where the
/// message is cut: a line clicked starts one, Save keeps the cuts for that
/// text, and they show again as it opens.
#[test]
fn a_long_message_is_cut_where_its_lines_are_clicked() {
    crate::tests::install_fonts();
    let (mut app, _folder) = in_general(0);
    let long = format!("Hello there\nSecond\nThird\n{}", "word ".repeat(450));
    let end = long.len();
    crate::composer::replace_text(&mut app, crate::composer::Writing::Draft, long.clone(), end);
    assert!(app.client.app.chosen_cuts("discord:10:11", &long).is_none());
    let over = (2_000 - i64::try_from(long.chars().count()).expect("small")).to_string();
    assert!(shows(&app, &over), "the counter, which opens it");
    let _ = app.update(Message::SplitCuts(crate::split_cuts::Event::Open));
    assert!(app.split_cuts.is_some());
    assert!(shows(&app, "Choose where the message is cut"));
    interact(&mut app, |ui| {
        ui.click("Second").expect("the second line");
    });
    assert!(shows(&app, "Message 1 · 11 characters"));
    interact(&mut app, |ui| {
        ui.click("Save").expect("Save");
    });
    assert!(app.split_cuts.is_none());
    let cuts = app.client.app.chosen_cuts("discord:10:11", &long);
    let cuts = cuts.expect("kept").to_vec();
    assert_eq!(cuts[0], 12);
    assert_eq!(cuts.len(), 2, "and the one it had by itself");
    assert_eq!(app.client.state().draft(), long, "nothing sent or changed");
    let _ = app.update(Message::SplitCuts(crate::split_cuts::Event::Open));
    assert!(shows(&app, "Message 1 · 11 characters"));
    let _ = app.update(Message::SplitCuts(crate::split_cuts::Event::Close));
    assert!(app.split_cuts.is_none());
}

/// Ctrl+B, Ctrl+I and Ctrl+U put Discord's Markdown round the selection,
/// as Discord's composer does, and take it off again.
#[test]
fn ctrl_b_i_and_u_wrap_the_selection_in_markdown() {
    let (mut app, _folder) = preview();
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        ui.typewrite("hi");
        ctrl_letter(ui, "a");
        ctrl_letter(ui, "b");
        ctrl_letter(ui, "i");
    });
    assert_eq!(app.composer.draft.text(), "***hi***");
    assert_eq!(app.client.state().draft(), "***hi***");
    assert_eq!(app.composer.draft.selected(), Some(3..5), "still selected");
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        ctrl_letter(ui, "a");
        ctrl_letter(ui, "u");
    });
    assert_eq!(app.composer.draft.text(), "__***hi***__");
}

/// Near Discord's limit the composer counts what's left, and past it, with
/// Split Long Messages off, Enter asks as Discord does and Upload as File
/// sends the text as message.txt.
#[test]
fn a_message_past_the_limit_is_counted_and_goes_as_a_file() {
    let (mut app, _folder) =
        in_general(backcord_core::backcord_discord::ready::permission::ATTACH_FILES);
    let long = "a".repeat(1_900);
    crate::composer::replace_text(&mut app, crate::composer::Writing::Draft, long, 1_900);
    assert!(shows(&app, "100"), "the characters left");
    let longer = "a".repeat(2_005);
    crate::composer::replace_text(
        &mut app,
        crate::composer::Writing::Draft,
        longer.clone(),
        2_005,
    );
    assert!(shows(&app, "-5"), "how many too many");
    backcord_core::extras::set_split_long(false);
    let _ = app.update(Message::Write(crate::composer::Event::Field(
        crate::composer::Writing::Draft,
        crate::field::Event::Send,
    )));
    backcord_core::extras::set_split_long(true);
    assert_eq!(app.composer.too_long, Some((2_005, 2_000)));
    assert!(shows(&app, "Your message is too long."));
    let _ = app.update(Message::Write(crate::composer::Event::TooLong(true)));
    assert!(app.composer.too_long.is_none());
    let staged = app.client.state().staged();
    assert_eq!(staged.len(), 1, "the text waits as a file");
    assert_eq!(staged[0].name, "message.txt");
    assert_eq!(std::fs::read_to_string(&staged[0].path).ok(), Some(longer));
    assert_eq!(app.client.state().draft(), "", "the composer emptied");
    assert_eq!(app.composer.draft.text(), "");
}

/// In a slowed channel the composer says so, and once a message goes, counts
/// down until the next may, holding Enter until then; those who may manage
/// messages aren't slowed.
#[test]
fn slowmode_shows_and_counts_down_after_a_message() {
    use backcord_core::backcord_discord::ready::permission;
    let (mut app, _folder) = in_general_slowed(0, 10);
    app.client.gone = true;
    // Without Send Queue, on from the start, which queues a message instead.
    app.layout.prefs.send_queue = Some(false);
    backcord_core::extras::set_send_queue(false);
    assert!(shows(&app, "Slowmode is enabled."));
    let send = |app: &mut crate::app::App| {
        let _ = app.update(Message::Write(crate::composer::Event::Field(
            crate::composer::Writing::Draft,
            crate::field::Event::Send,
        )));
    };
    // Here no session sends it, so no countdown starts.
    crate::composer::replace_text(&mut app, crate::composer::Writing::Draft, "hi".into(), 2);
    send(&mut app);
    assert!(app.composer.cooling("discord:10:11").is_none());
    // As once a message has gone.
    app.composer.slow_until.push((
        "discord:10:11".into(),
        std::time::Instant::now() + std::time::Duration::from_millis(9_500),
    ));
    assert!(shows(&app, "0:10"));
    crate::composer::replace_text(&mut app, crate::composer::Writing::Draft, "again".into(), 5);
    send(&mut app);
    assert_eq!(
        app.client.state().draft(),
        "again",
        "held until the countdown ends"
    );
    assert_eq!(
        crate::composer::slowmode_description(90),
        "Slowmode is enabled. Members can send one message every 1 minute 30 seconds."
    );
    let (app, _folder) = in_general_slowed(permission::MANAGE_MESSAGES, 10);
    assert!(
        !shows(&app, "Slowmode is enabled."),
        "managers aren't slowed"
    );
}

/// Its times take the form their count does in Italian, whose lines for
/// several list both.
#[test]
fn a_slowmodes_description_reads_right_in_italian() {
    let _italian = backcord_iced_kit::i18n::italian_here();
    for (every, time) in [
        (1, "1 secondo"),
        (10, "10 secondi"),
        (90, "1 minuto 30 secondi"),
        (3_600, "1 ora"),
        (7_200, "2 ore"),
    ] {
        assert_eq!(
            crate::composer::slowmode_description(every),
            format!(
                "La modalità lenta è attiva. I membri possono inviare un messaggio ogni {time}."
            )
        );
    }
}

/// The countdown reads itself again each second with nothing built, and only
/// its words are drawn; the app hears of a slowmode once it's over.
#[test]
fn a_slowmodes_countdown_counts_with_no_whole_frame() {
    use crate::widgets::parts::rehearsal::Rehearsal;
    use std::time::{Duration, Instant};
    let (mut app, _folder) = in_general_slowed(0, 10);
    let mut window = Rehearsal::default();
    let mark = crate::composer::slowmode(app.ctx(), 10, Some(Duration::from_millis(9_900)));
    let played = window.draws(mark, iced::Size::new(400.0, 40.0), None);
    assert_eq!(played.whole, iced::window::RedrawRequest::Wait);
    let due = played.parts.expect("it counts");
    assert!(due <= played.now + Duration::from_secs(1));
    let (new, next) = window.frame(due).expect("no whole frame");
    assert!(new.is_empty(), "the same second");
    assert!(next.is_some(), "it goes on");

    assert_eq!(crate::composer::slowed_until(&app.composer), None);
    let first = Instant::now() + Duration::from_secs(5);
    app.composer.slow_until = vec![
        ("discord:10:11".into(), first + Duration::from_secs(9)),
        ("discord:10:12".into(), first),
    ];
    assert_eq!(crate::composer::slowed_until(&app.composer), Some(first));
}

/// A message Discord refused, or one cancelled while Send Queue held it,
/// started no slowmode there: the countdown went on all the same, up to six
/// hours, and held the next message back.
#[test]
fn a_message_that_didnt_go_leaves_no_slowmode_countdown() {
    use backcord_core::chat::{Delivery, Event as Told, UnsentMessage};
    use std::time::{Duration, Instant, SystemTime};
    let room = "discord:10:11";
    let (mut app, _folder) = in_general_slowed(0, 21_600);
    let tell = |app: &mut crate::app::App, item: &str, delivery: Option<Delivery>| {
        let unsent = delivery.map(|delivery| UnsentMessage {
            room: room.into(),
            item: item.into(),
            body: "hi".into(),
            delivery,
            kept: true,
            editable: true,
            report: None,
        });
        let unsent = std::sync::Arc::new(unsent.into_iter().collect());
        app.client.apply(Told::Unsent(unsent));
        let _ = app.sync();
    };
    let counts = |app: &mut crate::app::App, hours: u64| {
        let until = Instant::now() + Duration::from_secs(hours * 3600);
        app.composer.slow_until = vec![(room.into(), until)];
    };
    counts(&mut app, 6);
    tell(&mut app, "n:1", Some(Delivery::Sending));
    assert!(app.composer.cooling(room).is_some(), "it may still go");
    tell(&mut app, "n:1", Some(Delivery::Failed));
    assert!(app.composer.cooling(room).is_none(), "refused");
    // The next goes, and starts one the row of the refused leaves alone.
    counts(&mut app, 6);
    tell(&mut app, "n:1", Some(Delivery::Failed));
    assert!(app.composer.cooling(room).is_some());
    tell(&mut app, "n:1", None);
    assert!(app.composer.cooling(room).is_some());
    // One held until the first's countdown ends, then cancelled.
    counts(&mut app, 12);
    let ends = SystemTime::now() + Duration::from_secs(6 * 3600);
    tell(&mut app, "n:2", Some(Delivery::Queued(ends)));
    assert!(app.composer.cooling(room) > Some(Duration::from_secs(11 * 3600)));
    tell(&mut app, "n:2", None);
    let left = app.composer.cooling(room).expect("the first's countdown");
    assert!(left <= Duration::from_secs(6 * 3600));
    assert!(left > Duration::from_secs(5 * 3600));
}

/// App Lock: with a password set, the window locks, a wrong password keeps
/// it locked, the right one opens it.
#[test]
fn app_lock_opens_only_with_its_password() {
    use crate::app_lock::Event;
    let (mut app, _folder) = in_general(0);
    app.layout.prefs.app_lock = Some(true);
    app.layout.prefs.app_lock_password_hash = backcord_core::security::lock_hash("open sesame");
    let _ = app.update(Message::AppLock(Event::LockNow));
    assert!(app.lock.locked);
    assert!(shows(&app, "BACKCORD is locked"));
    // A key the password's field didn't take writes nothing under the lock.
    let _ = app.update(Message::Key(
        keyboard::Key::Character("x".into()),
        keyboard::Modifiers::default(),
    ));
    assert_eq!(app.client.state().draft(), "");
    let _ = app.update(Message::AppLock(Event::Typed("wrong one".into())));
    let _ = app.update(Message::AppLock(Event::Unlock));
    assert!(app.lock.locked);
    assert!(shows(&app, "Wrong password."));
    let _ = app.update(Message::AppLock(Event::Typed("open sesame".into())));
    let _ = app.update(Message::AppLock(Event::Unlock));
    assert!(!app.lock.locked);
}

/// Locked, what was open over the window isn't drawn, the other windows
/// show nothing, and what a person asks for waits, until it's opened.
#[test]
fn app_lock_hides_every_layer_and_refuses_what_is_asked() {
    use crate::app_lock::Event;
    use crate::window_bar::Event as Bar;
    let (mut app, _folder) = in_general(0);
    let _ = app.update(Message::Bar(Bar::Inbox));
    assert!(app.inbox.is_some());
    app.layout.prefs.app_lock = Some(true);
    app.layout.prefs.app_lock_password_hash = backcord_core::security::lock_hash("open sesame");
    app.shell.notified.push(("riley".into(), true));
    let _ = app.update(Message::AppLock(Event::LockNow));
    assert!(shows(&app, "BACKCORD is locked"));
    assert!(!shows(&app, "Inbox"));
    assert!(app.shell.notified.is_empty(), "what named someone went");
    assert!(!app.reads(), "nobody reads under the lock");
    assert_eq!(app.title(iced::window::Id::unique()), "BACKCORD");
    let _ = app.update(Message::Bar(Bar::BackyActivity));
    assert!(!app.backy_activity);
    let _ = app.update(Message::Bar(Bar::Inbox));
    assert!(app.inbox.is_some(), "neither opened nor closed");
    let _ = app.update(Message::AppLock(Event::Typed("open sesame".into())));
    let _ = app.update(Message::AppLock(Event::Unlock));
    assert!(!app.lock.locked);
    let _ = app.update(Message::Bar(Bar::BackyActivity));
    assert!(app.backy_activity);
}

/// Changing App Lock's password and turning it off ask for the current one.
#[test]
fn app_lock_changes_only_with_the_current_password() {
    use crate::app_lock::Event;
    use crate::settings::{Event as Settings, Section};
    let (mut app, _folder) = in_general(0);
    app.layout.prefs.app_lock = Some(true);
    let first = backcord_core::security::lock_hash("open sesame");
    app.layout.prefs.app_lock_password_hash.clone_from(&first);
    let _ = app.update(Message::Settings(Settings::Open(Section::Security)));
    let _ = app.update(Message::AppLock(Event::NewPassword("another one".into())));
    let _ = app.update(Message::AppLock(Event::SetPassword));
    assert_eq!(app.layout.prefs.app_lock_password_hash, first);
    let _ = app.update(Message::AppLock(Event::TurnOff));
    assert_eq!(app.layout.prefs.app_lock, Some(true));
    let refused = |app: &crate::app::App| {
        app.win
            .settings
            .get()
            .is_some_and(|settings| settings.lock_refused)
    };
    assert!(refused(&app));
    assert_eq!(app.lock.failures, 0, "nothing written is no try");
    let _ = app.update(Message::AppLock(Event::CurrentPassword(
        "open sesame".into(),
    )));
    assert!(!refused(&app));
    let _ = app.update(Message::AppLock(Event::SetPassword));
    assert_ne!(app.layout.prefs.app_lock_password_hash, first);
    let _ = app.update(Message::AppLock(Event::CurrentPassword(
        "another one".into(),
    )));
    let _ = app.update(Message::AppLock(Event::TurnOff));
    assert_eq!(app.layout.prefs.app_lock, Some(false));
}

/// Encryption Password's dialog takes a password of 8 characters or more,
/// and closes on Save; a short one keeps it open and says why.
#[test]
fn encryption_password_asks_for_a_long_enough_password() {
    use crate::secret_chat::Event;
    let (mut app, _folder) = in_general(0);
    let room = app.client.state().selected.clone().expect("a channel");
    let _ = app.update(Message::SecretChat(Event::Open(room)));
    assert!(shows(&app, "Encryption Password"));
    assert!(shows(&app, "Encrypt the messages I send here"));
    let _ = app.update(Message::SecretChat(Event::Password("short".into())));
    assert!(shows(&app, "Use at least 8 characters."));
    let _ = app.update(Message::SecretChat(Event::Save));
    assert!(app.secret_chat.is_some(), "a short password isn't saved");
    let _ = app.update(Message::SecretChat(Event::Password(
        "long enough now".into(),
    )));
    assert!(!shows(&app, "Use at least 8 characters."));
    let _ = app.update(Message::SecretChat(Event::Save));
    assert!(app.secret_chat.is_none(), "closed");
}

/// Encrypted Archives: Modify Attachment packs a waiting file in an
/// encrypted ZIP, which goes in its place.
#[test]
fn encrypt_as_zip_replaces_a_waiting_file_with_its_archive() {
    use crate::modify_attachment::Event;
    let (mut app, folder) =
        in_general(backcord_core::backcord_discord::ready::permission::ATTACH_FILES);
    let notes = folder.path().join("notes.txt");
    std::fs::write(&notes, b"meet at nine").expect("written");
    let _ = app.update(Message::Write(crate::composer::Event::Uploads(
        crate::uploads::Event::Chosen("discord:10:11".into(), vec![notes]),
    )));
    backcord_core::security::set_encrypted_archives(true);
    let _ = app.update(Message::ModifyAttachment(Event::Open(false, 0)));
    assert!(shows(&app, "Encrypt as ZIP"));
    let _ = app.update(Message::ModifyAttachment(Event::ZipPassword(
        "a long password".into(),
    )));
    let packing = app.update(Message::ModifyAttachment(Event::Zip));
    super::bring(&mut app, packing, |message| {
        matches!(message, Message::ModifyAttachment(Event::Zipped(..)))
    });
    backcord_core::security::set_encrypted_archives(false);
    assert!(app.modify_attachment.is_none(), "closed");
    let file = &app.client.state().staged()[0];
    assert_eq!(file.name, "notes.zip");
    assert!(
        std::fs::read(&file.path)
            .expect("its archive")
            .starts_with(b"PK")
    );
}

/// A waiting file's pencil opens Modify Attachment, whose Save renames it,
/// describes it and marks it as a spoiler.
#[test]
fn modify_attachment_renames_and_describes_a_waiting_picture() {
    use crate::modify_attachment::Event;
    let (mut app, folder) =
        in_general(backcord_core::backcord_discord::ready::permission::ATTACH_FILES);
    let picture = folder.path().join("cat.png");
    std::fs::write(&picture, b"not really a png").expect("written");
    let _ = app.update(Message::Write(crate::composer::Event::Uploads(
        crate::uploads::Event::Chosen("discord:10:11".into(), vec![picture]),
    )));
    assert_eq!(app.client.state().staged().len(), 1);
    let _ = app.update(Message::ModifyAttachment(Event::Open(false, 0)));
    assert!(shows(&app, "Description (Alt Text)"));
    for event in [
        Event::Name("sleepy.png".into()),
        Event::Description("A cat asleep".into()),
        Event::Spoiler(true),
        Event::Save,
    ] {
        let _ = app.update(Message::ModifyAttachment(event));
    }
    assert!(app.modify_attachment.is_none(), "closed");
    let file = &app.client.state().staged()[0];
    assert_eq!(
        (file.name.as_str(), file.description.as_str(), file.spoiler),
        ("sleepy.png", "A cat asleep", true)
    );
}

/// A picture pasted as pixels has its preview as its tile comes: its file
/// isn't read for it.
#[test]
fn a_pasted_bitmap_shows_at_once() {
    use crate::uploads::Event as Uploads;
    let (mut app, folder) =
        in_general(backcord_core::backcord_discord::ready::permission::ATTACH_FILES);
    let picture = folder.path().join("image.png");
    std::fs::write(&picture, "not read").expect("a file");
    let preview = std::sync::Arc::new(backcord_core::chat::Picture::default());
    let paste = Uploads::Clipboard("discord:10:11".into(), Some(vec![picture.clone()]));
    let _ = app.update(Message::Write(crate::composer::Event::Uploads(
        Uploads::Previewed(preview.clone(), Box::new(paste)),
    )));
    assert_eq!(app.client.state().staged().len(), 1);
    let shown = app.uploads.thumbnails[&picture].as_ref().expect("shown");
    assert!(std::sync::Arc::ptr_eq(shown, &preview));
    app.client
        .dispatch(backcord_core::application::Action::Unstage(0));
    let _ = app.sync();
    assert!(app.uploads.thumbnails.is_empty(), "it goes with its file");
}

/// A spoiler uncovered while it goes stays so once Discord has it.
#[test]
fn an_own_spoiler_stays_uncovered_as_it_arrives() {
    let (mut app, _folder) = in_general(0);
    let mut message = backcord_core::chat::ChatMessage {
        id: "n:7".into(),
        item: "n:7".into(),
        attachments: vec![backcord_core::chat::Attachment {
            image: true,
            spoiler: true,
            ..Default::default()
        }],
        ..Default::default()
    };
    let covered = |app: &crate::app::App, message: &backcord_core::chat::ChatMessage| {
        crate::message::attachments::covered(app.ctx(), message, 0)
    };
    assert!(covered(&app, &message));
    let _ = crate::timeline::reveal(&mut app, "n:7", 0);
    assert!(!covered(&app, &message));
    message.item = "d:9".into();
    assert!(!covered(&app, &message));
    message.id = "d:9".into();
    assert!(covered(&app, &message), "another message's");
}

/// A picture pasted with Paste Size on opens Modify Attachment, where its size
/// and format are chosen: Save writes it again in its place. Off, the paste is
/// as ever.
#[test]
fn a_pasted_picture_goes_at_the_size_and_format_chosen() {
    use crate::modify_attachment::Event;
    let (mut app, folder) =
        in_general(backcord_core::backcord_discord::ready::permission::ATTACH_FILES);
    let picture = folder.path().join("cat.png");
    image::RgbaImage::from_pixel(80, 40, image::Rgba([9, 80, 200, 255]))
        .save(&picture)
        .expect("written");
    let paste = |app: &mut crate::app::App| {
        app.update(Message::Write(crate::composer::Event::Uploads(
            crate::uploads::Event::Clipboard("discord:10:11".into(), Some(vec![picture.clone()])),
        )))
    };
    let _ = paste(&mut app);
    assert!(app.modify_attachment.is_none(), "off, it only waits");
    app.client
        .dispatch(backcord_core::application::Action::Unstage(0));
    let on = &mut app.layout.prefs.mq2_on;
    on.insert("paste_size".to_owned(), true);
    let opened = paste(&mut app);
    assert!(app.modify_attachment.is_some(), "asked at once");
    super::bring(&mut app, opened, |message| {
        matches!(message, Message::ModifyAttachment(Event::Measured(..)))
    });
    assert!(shows(&app, "80 × 40"));
    for event in [
        Event::Size(2),
        Event::Format(2),
        Event::Description("A cat".into()),
    ] {
        let _ = app.update(Message::ModifyAttachment(event));
    }
    assert!(shows(&app, "40 × 20"));
    let writing = app.update(Message::ModifyAttachment(Event::Save));
    assert!(app.client.state().staged()[0].packing.is_some(), "it waits");
    super::bring(&mut app, writing, |message| {
        matches!(message, Message::ModifyAttachment(Event::Zipped(..)))
    });
    let file = &app.client.state().staged()[0];
    assert_eq!(
        (file.name.as_str(), file.description.as_str()),
        ("cat.jpg", "A cat")
    );
    assert!(file.packing.is_none());
    assert_eq!(image::image_dimensions(&file.path).expect("read"), (40, 20));
}

/// Modify Attachment knew its file by its place in the open room: once the
/// room changed, or an earlier file went, Save changed another one.
#[test]
fn modify_attachment_keeps_to_its_file() {
    use crate::modify_attachment::Event;
    use backcord_core::application::Action;
    let (mut app, folder) =
        in_general(backcord_core::backcord_discord::ready::permission::ATTACH_FILES);
    let files = ["a.txt", "b.txt"].map(|name| {
        let path = folder.path().join(name);
        std::fs::write(&path, name).expect("written");
        path
    });
    app.client.dispatch(Action::Stage(files.to_vec()));
    let _ = app.update(Message::ModifyAttachment(Event::Open(false, 1)));
    let _ = app.update(Message::ModifyAttachment(Event::Name("c.txt".into())));
    app.client.dispatch(Action::Unstage(0));
    app.client.app.state.selected = None;
    let _ = app.update(Message::ModifyAttachment(Event::Save));
    let waiting = app.client.state().staged_in("discord:10:11");
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].name, "c.txt");
}

/// `<t:` suggests Discord's timestamp formats for the seconds typed after
/// it, each shown as it reads; Up goes round to Relative Time, which Enter
/// writes.
#[test]
fn a_timestamp_word_suggests_its_formats() {
    let (mut app, _folder) = preview();
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        ui.typewrite("at <t:1700000000");
    });
    assert!(shows(&app, "TIME FORMATS FOR <t:1700000000"));
    assert!(shows(&app, "Relative Time · <t:1700000000:R>"));
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        ui.tap_key(keyboard::Key::Named(key::Named::ArrowUp));
        ui.tap_key(keyboard::Key::Named(key::Named::Enter));
    });
    assert_eq!(app.composer.draft.text(), "at <t:1700000000:R> ");
    assert!(!shows(&app, "TIME FORMATS"), "closed once taken");
}

/// A word picked with a double click, as the pointer selects one, is all
/// the formatting panel changes.
#[test]
fn the_formatting_panel_changes_only_a_double_clicked_word() {
    let (mut app, _folder) = preview();
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        ui.typewrite("say hi now");
    });
    interact(&mut app, |ui| {
        let field = ui.find(Id::new(COMPOSER)).expect("the composer");
        let bounds = field.visible_bounds().expect("in view");
        // Inside "say", the first word, as the field lays it out.
        ui.point_at(iced::Point::new(bounds.x + 22.0, bounds.center_y()));
        ui.simulate(iced_test::simulator::click());
        ui.simulate(iced_test::simulator::click());
    });
    assert_eq!(
        app.composer.draft.selection().as_deref(),
        Some("say"),
        "the word selected"
    );
    assert_eq!(app.composer.draft.selected(), Some(0..3), "where");
    let _ = app.update(Message::Format(crate::format::Event::Open(
        crate::format::Target::Writing(crate::composer::Writing::Draft),
    )));
    let _ = app.update(Message::Format(crate::format::Event::Apply(
        crate::format::Style::Upper,
    )));
    assert_eq!(app.composer.draft.text(), "SAY hi now");
}

/// The composer's voice message: only where voice messages may go, it
/// records, waits to go once stopped as its file, and goes with its file
/// when thrown away.
#[test]
fn a_voice_message_records_waits_to_go_and_is_thrown_away() {
    use crate::voice_note::{Event as Voice, VoiceNote};
    let (mut app, _folder) = preview();
    let voice = |event| Message::Write(crate::composer::Event::Voice(event));
    let _ = app.update(voice(Voice::Start));
    assert!(app.composer.voice.is_none(), "not where it may not");
    super::change(&mut app, |state| {
        let selected = state.selected.clone().expect("a room open");
        for room in state.rooms.iter_mut().map(std::sync::Arc::make_mut) {
            if room.id == selected {
                room.voice_messages = true;
            }
        }
    });
    let _ = app.update(voice(Voice::Start));
    assert!(matches!(
        app.composer.voice,
        Some(VoiceNote::Recording { .. })
    ));
    assert!(shows(&app, "0:00"), "how long it has gone");
    std::thread::sleep(std::time::Duration::from_millis(800));
    let _ = app.update(voice(Voice::Tick));
    let _ = app.update(voice(Voice::Stop));
    let Some(VoiceNote::Recorded { path, clip, .. }) = &app.composer.voice else {
        panic!("it waits to go");
    };
    assert!(path.ends_with("voice-message.ogg"));
    assert!(std::fs::metadata(path).is_ok_and(|file| file.len() > 0));
    assert!(clip.duration_ms >= 500, "{}", clip.duration_ms);
    let path = path.clone();
    let _ = app.update(voice(Voice::Cancel));
    assert!(app.composer.voice.is_none());
    assert!(!path.exists(), "thrown away with its file");
}

/// Another room opened while a voice message is recorded: its bar shows only
/// in its own, and the microphone stayed open with nothing to say so.
#[test]
fn a_recording_stops_as_its_room_is_left() {
    use crate::voice_note::{Event as Voice, VoiceNote};
    let (mut app, _folder) = preview();
    let voice = |event| Message::Write(crate::composer::Event::Voice(event));
    let mut other = String::new();
    super::change(&mut app, |state| {
        let selected = state.selected.clone().expect("a room open");
        for room in state.rooms.iter_mut().map(std::sync::Arc::make_mut) {
            if room.id == selected {
                room.voice_messages = true;
            } else if other.is_empty() && !room.voice && !room.direct {
                other = room.id.clone();
            }
        }
    });
    let _ = app.update(voice(Voice::Start));
    assert!(matches!(
        app.composer.voice,
        Some(VoiceNote::Recording { .. })
    ));
    app.client
        .dispatch(backcord_core::application::Action::SelectRoom(
            other.clone(),
        ));
    let _ = app.sync();
    assert_eq!(app.client.state().selected.as_deref(), Some(&*other));
    assert!(!matches!(
        app.composer.voice,
        Some(VoiceNote::Recording { .. })
    ));
}

/// Closed to the tray, or locked, nothing says the microphone is open: a
/// recording going stops, and waits to go.
#[test]
fn a_recording_stops_as_the_window_closes_or_locks() {
    use crate::voice_note::{Event as Voice, VoiceNote};
    let recording = |app: &mut crate::app::App| {
        super::change(app, |state| {
            let selected = state.selected.clone().expect("a room open");
            for room in state.rooms.iter_mut().map(std::sync::Arc::make_mut) {
                if room.id == selected {
                    room.voice_messages = true;
                }
            }
        });
        let _ = app.update(Message::Write(crate::composer::Event::Voice(Voice::Start)));
        assert!(going(app));
    };
    fn going(app: &crate::app::App) -> bool {
        matches!(app.composer.voice, Some(VoiceNote::Recording { .. }))
    }
    let (mut app, _folder) = preview();
    recording(&mut app);
    app.shell.window = Some(iced::window::Id::unique());
    let _ = app.drop_window_keeping(crate::app::Keep { settings: true });
    assert!(going(&app), "a window made again at once");
    app.shell.window = Some(iced::window::Id::unique());
    let _ = app.drop_window_keeping(crate::app::Keep::default());
    assert!(!going(&app), "closed");

    let (mut app, _folder) = preview();
    recording(&mut app);
    let _ = crate::app_lock::shut(&mut app);
    assert!(going(&app), "no lock to shut");
    app.layout.prefs.app_lock = Some(true);
    app.layout.prefs.app_lock_password_hash = backcord_core::security::lock_hash("open sesame");
    let _ = crate::app_lock::shut(&mut app);
    assert!(!going(&app), "locked");
}

/// A voice message waiting in a conversation closed since can't be reached:
/// no other could be recorded anywhere until BACKCORD started again.
#[test]
fn a_voice_message_whose_room_is_gone_makes_way_for_another() {
    use crate::voice_note::{Event as Voice, VoiceNote};
    let (mut app, folder) = preview();
    super::change(&mut app, |state| {
        let selected = state.selected.clone().expect("a room open");
        for room in state.rooms.iter_mut().map(std::sync::Arc::make_mut) {
            if room.id == selected {
                room.voice_messages = true;
            }
        }
    });
    let path = folder.path().join("voice-message.ogg");
    std::fs::write(&path, b"OggS").expect("written");
    app.composer.voice = Some(VoiceNote::Recorded {
        room: "closed since".into(),
        path: path.clone(),
        clip: backcord_core::chat::VoiceClip {
            duration_ms: 3_000,
            waveform: vec![100; 150],
        },
    });
    assert!(crate::voice_note::offers_file(&app));
    let _ = app.update(Message::Write(crate::composer::Event::Voice(Voice::Start)));
    assert!(matches!(
        app.composer.voice,
        Some(VoiceNote::Recording { .. })
    ));
    assert!(!path.exists(), "thrown away with its file");
}

/// A recording that failed in one room took the microphone button from every
/// other, until dismissed where it failed.
#[test]
fn a_voice_message_that_failed_elsewhere_makes_way() {
    use crate::voice_note::VoiceNote;
    let (mut app, _folder) = preview();
    let (mut here, mut elsewhere) = (String::new(), String::new());
    super::change(&mut app, |state| {
        here = state.selected.clone().expect("a room open");
        for room in state.rooms.iter_mut().map(std::sync::Arc::make_mut) {
            if room.id == here {
                room.voice_messages = true;
            } else {
                elsewhere.clone_from(&room.id);
            }
        }
    });
    let failed = |room: &String| {
        Some(VoiceNote::Failed {
            room: room.clone(),
            from_file: false,
        })
    };
    app.composer.voice = failed(&elsewhere);
    assert!(crate::voice_note::offers_file(&app));
    app.composer.voice = failed(&here);
    assert!(!crate::voice_note::offers_file(&app), "it says so here");
}

/// What the channel's permissions turn off is said in Discord's words:
/// files don't wait where attachments are off, a link written where embeds
/// are off says it won't unfurl, and the microphone shows greyed where
/// voice messages are off.
#[test]
fn what_the_channel_turns_off_is_said() {
    use backcord_core::backcord_discord::ready::permission::{ATTACH_FILES, EMBED_LINKS};
    let (mut app, folder) = in_general(0);
    let picture = folder.path().join("cat.png");
    std::fs::write(&picture, b"not really a png").expect("written");
    let _ = app.update(Message::Write(crate::composer::Event::Uploads(
        crate::uploads::Event::Chosen("discord:10:11".into(), vec![picture]),
    )));
    assert!(app.client.state().staged().is_empty(), "nothing waits");
    assert_eq!(
        app.client.state().notice.as_deref(),
        Some("Attachments are disabled in this channel.")
    );
    let disabled = app.client.app.disabled_in("discord:10:11");
    assert!(disabled.attachments && disabled.embeds && disabled.voice_messages);
    let link = "see https://example.com".to_owned();
    let length = link.len();
    crate::composer::replace_text(
        &mut app,
        crate::composer::Writing::Draft,
        link.clone(),
        length,
    );
    assert!(shows(&app, "Embeds are disabled in this channel."));
    let (mut app, _folder) = in_general(ATTACH_FILES | EMBED_LINKS);
    crate::composer::replace_text(&mut app, crate::composer::Writing::Draft, link, length);
    assert!(!shows(&app, "Embeds are disabled in this channel."));
    assert!(!app.client.app.disabled_in("discord:10:11").attachments);
}

/// A command a message names, taken with something written, asks first as
/// Discord's client does: Cancel keeps the text, Clear writes the command.
#[test]
fn a_named_command_asks_before_clearing_the_composer() {
    use crate::{dialogs::Event as Dialog, timeline::Event};
    let (mut app, _folder) = in_general(0);
    crate::composer::replace_text(&mut app, crate::composer::Writing::Draft, "hello".into(), 5);
    let _ = app.update(Message::Timeline(Event::UseCommand("roll".into())));
    assert!(shows(&app, "Clear message?"));
    let _ = app.update(Message::Dialog(Dialog::Answer(false)));
    assert!(!shows(&app, "Clear message?"));
    assert_eq!(app.composer.draft.text(), "hello", "kept");
    let _ = app.update(Message::Timeline(Event::UseCommand("roll".into())));
    let _ = app.update(Message::Dialog(Dialog::Answer(true)));
    assert_eq!(app.client.state().draft(), "/roll");
    assert_eq!(app.composer.draft.text(), "/roll");
    // With nothing written, it's written at once.
    crate::composer::replace_text(&mut app, crate::composer::Writing::Draft, String::new(), 0);
    let _ = app.update(Message::Timeline(Event::UseCommand("ping".into())));
    assert!(!shows(&app, "Clear message?"));
    assert_eq!(app.composer.draft.text(), "/ping");
}

/// With a command half written, its option empty, Use Command wrote "/ping"
/// in the option: it asks, then takes the command's place.
#[test]
fn a_named_command_asks_before_leaving_the_one_being_written() {
    use crate::{dialogs::Event as Dialog, timeline::Event};
    let (mut app, _folder) = with_commands(0);
    interact(&mut app, |ui| {
        ui.click("/echo").expect("echo in the list");
    });
    assert_eq!(app.composer.draft.text(), "");
    let _ = app.update(Message::Timeline(Event::UseCommand("ping".into())));
    assert!(shows(&app, "Clear message?"));
    assert!(app.client.state().command_draft().is_some(), "still there");
    let _ = app.update(Message::Dialog(Dialog::Answer(true)));
    assert!(app.client.state().command_draft().is_none());
    assert_eq!(app.composer.draft.text(), "/ping");
}

/// So does a bot's text command, from a person's menu.
#[test]
fn a_bot_command_asks_before_leaving_the_command_being_written() {
    use crate::dialogs::Event as Dialog;
    let (mut app, _folder) = with_commands(0);
    interact(&mut app, |ui| {
        ui.click("/echo").expect("echo in the list");
    });
    let _ = crate::mod_tools::write_command(&mut app, "!warn <@1> ");
    assert!(shows(&app, "Clear message?"));
    let command = app.client.state().command_draft().expect("still there");
    assert_eq!(command.options[0].text, "");
    let _ = app.update(Message::Dialog(Dialog::Answer(true)));
    assert!(app.client.state().command_draft().is_none());
    assert_eq!(app.composer.draft.text(), "!warn <@1> ");
}

/// The thread beside in the tests of its commands, and its channel.
const BESIDE: &str = "discord:10:30";
const ITS_CHANNEL: &str = "discord:10:11";

/// The window of [`with_these_commands`], wide enough for both, with nothing
/// written in its composer and a thread beside, `/` typed in the thread's.
fn beside_with_commands(commands: &[serde_json::Value]) -> (crate::app::App, tempfile::TempDir) {
    use crate::composer::Writing;
    let (mut app, folder) = with_these_commands(commands);
    let wide = iced::Size::new(1500.0, 760.0);
    app.shell.frame = wide;
    let _ = app.update(Message::Shell(crate::shell::Event::Resized(wide)));
    write(&mut app, Writing::Draft, "");
    super::change(&mut app, |state| {
        let mut rooms = state.rooms.iter();
        let channel = rooms.find(|room| room.id == ITS_CHANNEL).expect("open");
        let mut room = (**channel).clone();
        room.id = BESIDE.into();
        room.name = "Plans".into();
        room.parent = state.selected.clone();
        state.rooms.retain(|room| room.id != BESIDE);
        state.rooms.push(std::sync::Arc::new(room));
        state.aside = Some(Default::default());
        let aside = state.aside.as_mut().expect("the thread beside");
        aside.room = BESIDE.into();
        aside.ready = true;
    });
    write(&mut app, Writing::Aside, "/");
    let kept = &app.client.state().app_commands;
    let index = kept.index(ITS_CHANNEL).cloned().expect("the channel's");
    app.client.apply(backcord_core::chat::Event::CommandIndex {
        room: BESIDE.into(),
        index: Ok(index),
    });
    let _ = app.sync();
    (app, folder)
}

/// `text` typed in place of what a composer holds.
fn write(app: &mut crate::app::App, which: crate::composer::Writing, text: &str) {
    crate::composer::writing(app.ctx(), which).replace(text, text.len());
    let typed = crate::field::Event::Edited(text.to_owned(), text.len());
    let _ = app.update(Message::Write(crate::composer::Event::Field(which, typed)));
    let _ = app.sync();
}

/// A click in the composer `field`, then these keys.
fn press_in(app: &mut crate::app::App, field: &'static str, keys: &[key::Named]) {
    interact(app, |ui| {
        ui.click(Id::new(field)).expect("the composer");
        for named in keys {
            ui.tap_key(keyboard::Key::Named(*named));
        }
    });
}

/// The rooms commands ran in since this was last asked.
fn ran_in(app: &mut crate::app::App) -> Vec<String> {
    use backcord_core::chat::{Command, DiscordCommand};
    std::mem::take(&mut app.client.sent)
        .into_iter()
        .filter_map(|command| match command {
            Command::Discord(DiscordCommand::RunCommand(run)) => Some(run.room),
            _ => None,
        })
        .collect()
}

/// Status Bot's `ping`, and `echo` with its text.
fn ping_and_echo() -> [serde_json::Value; 2] {
    [
        serde_json::json!({"id": "501", "application_id": "500", "version": "1", "type": 1,
                           "name": "ping", "description": "Pong",
                           "default_member_permissions": null}),
        serde_json::json!({"id": "502", "application_id": "500", "version": "1", "type": 1,
                           "name": "echo", "description": "Says it back",
                           "default_member_permissions": null,
                           "options": [{"type": 3, "name": "text",
                                        "description": "What to say", "required": true}]}),
    ]
}

/// A command written beside runs in the thread, while the channel's composer
/// keeps the one half written in it, which runs in the channel.
#[test]
fn a_command_beside_runs_in_its_thread_and_the_composer_keeps_its_own() {
    use crate::composer::Writing;
    let (mut app, _folder) = beside_with_commands(&ping_and_echo());
    write(&mut app, Writing::Draft, "/echo here");
    assert_eq!(app.composer.draft.text(), "here");
    write(&mut app, Writing::Aside, "/ec");
    assert!(!shows(&app, "/ping"), "typing narrows the thread's list");
    interact(&mut app, |ui| {
        ui.click("Says it back").expect("echo in the thread's list");
    });
    let written = |app: &crate::app::App, room: &str| {
        let command = app.client.state().command_draft_in(room);
        command.map(|command| command.name.clone())
    };
    assert_eq!(written(&app, BESIDE).as_deref(), Some("echo"));
    assert_eq!(app.drafts.aside.text(), "", "its option takes the field");
    assert!(shows(&app, "What to say"), "what the option is for");
    write(&mut app, Writing::Aside, "there");
    assert_eq!(app.composer.draft.text(), "here");
    let _ = ran_in(&mut app);
    press_in(&mut app, crate::thread::COMPOSER, &[key::Named::Enter]);
    assert_eq!(ran_in(&mut app), [BESIDE]);
    assert_eq!(written(&app, BESIDE), None);
    assert!(app.drafts.aside.is_empty());
    assert_eq!(written(&app, ITS_CHANNEL).as_deref(), Some("echo"));
    assert_eq!(app.composer.draft.text(), "here");
    press_in(&mut app, COMPOSER, &[key::Named::Enter]);
    assert_eq!(ran_in(&mut app), [ITS_CHANNEL]);
}

/// Both composers with their list open: it shows over the one with the keys,
/// and Escape closes that one's alone, then stops its command.
#[test]
fn the_commands_list_follows_the_keys_and_escape_is_the_fields_own() {
    use crate::composer::Writing;
    let (mut app, _folder) = beside_with_commands(&ping_and_echo());
    let edge = |app: &crate::app::App| app.shell.frame.width - crate::thread::aside_width(app);
    let list_at = |app: &crate::app::App| {
        let size = app.shell.frame;
        let mut ui = Simulator::with_size(iced::Settings::default(), size, app.view());
        let row = ui.find("/ping").expect("the list");
        row.visible_bounds().expect("in view").x
    };
    assert!(list_at(&app) > edge(&app), "over the thread's composer");
    write(&mut app, Writing::Draft, "/");
    assert!(list_at(&app) < edge(&app), "over the channel's");
    press_in(&mut app, crate::thread::COMPOSER, &[]);
    assert!(list_at(&app) > edge(&app), "the keys went to the thread");
    press_in(&mut app, crate::thread::COMPOSER, &[key::Named::Escape]);
    assert!(!shows(&app, "/ping"), "closed");
    let open = |app: &crate::app::App, room: &str| {
        let query = app.client.state().slash_query_in(room);
        query.is_some()
    };
    assert!(!open(&app, BESIDE));
    assert!(open(&app, ITS_CHANNEL), "the channel's waits");
    assert!(app.client.state().aside.is_some(), "the thread stays");
    press_in(&mut app, COMPOSER, &[]);
    assert!(list_at(&app) < edge(&app), "and shows with the keys there");
    // A command beside: Escape stops it, and leaves the channel's list.
    write(&mut app, Writing::Aside, "");
    write(&mut app, Writing::Aside, "/echo there");
    assert_eq!(app.drafts.aside.text(), "there");
    press_in(&mut app, crate::thread::COMPOSER, &[key::Named::Escape]);
    let state = app.client.state();
    assert!(state.command_draft_in(BESIDE).is_none(), "stopped");
    assert!(state.aside.is_some());
    assert!(app.drafts.aside.is_empty());
    assert!(open(&app, ITS_CHANNEL));
}

/// At the panel's least width, the list's rows and the command's pills stay
/// within it.
#[test]
fn a_command_beside_fits_the_narrowest_thread() {
    use crate::composer::{Event, Writing};
    let long = |word: &str| word.repeat(12);
    let option = |name: String| {
        serde_json::json!({"type": 3, "name": name, "description": long("words-"),
                           "required": true})
    };
    let (mut app, _folder) = beside_with_commands(&[serde_json::json!({
        "id": "501", "application_id": "500", "version": "1", "type": 1,
        "name": long("words-"), "description": long("words-"),
        "default_member_permissions": null,
        "options": [option(long("words-")), option("words-too".into())]
    })]);
    app.layout.aside_width = Some(320.0);
    let _ = app.sync();
    assert_eq!(crate::thread::aside_width(&app), 320.0);
    let within = |app: &crate::app::App| {
        let size = app.shell.frame;
        let edge = size.width - 320.0;
        let mut ui = Simulator::with_size(iced::Settings::default(), size, app.view());
        let mut found = 0;
        let _ = ui.find(|candidate: iced_test::selector::Candidate<'_>| {
            if let iced_test::selector::Candidate::Text {
                content, bounds, ..
            } = candidate
                && (content.contains("words-") || content == "Status Bot")
            {
                found += 1;
                assert!(bounds.x >= edge, "{content} at {bounds:?}");
                assert!(
                    bounds.x + bounds.width <= size.width,
                    "{content} at {bounds:?}"
                );
            }
            None::<()>
        });
        found
    };
    assert!(within(&app) >= 2, "the list");
    let choose = Event::Field(Writing::Aside, crate::field::Event::Choose);
    let _ = app.update(Message::Write(choose));
    let state = app.client.state();
    assert!(state.command_draft_in(BESIDE).is_some(), "picked");
    assert!(
        within(&app) >= 3,
        "its name, its options and what one is for"
    );
}

/// A file given to the thread is its command's file option's, though the
/// same command is being written in the channel.
#[test]
fn a_file_given_beside_goes_to_the_threads_command() {
    use crate::{
        composer::{Event, Writing},
        uploads::Event as Uploads,
    };
    let (mut app, folder) = beside_with_commands(&[serde_json::json!({
        "id": "501", "application_id": "500", "version": "1", "type": 1,
        "name": "scan", "description": "Takes a file", "default_member_permissions": null,
        "options": [{"type": 11, "name": "file", "description": "Which", "required": true}]
    })]);
    let choose = |which| Message::Write(Event::Field(which, crate::field::Event::Choose));
    write(&mut app, Writing::Draft, "/scan");
    let _ = app.update(choose(Writing::Draft));
    write(&mut app, Writing::Aside, "/sca");
    let _ = app.update(choose(Writing::Aside));
    let path = folder.path().join("a.png");
    std::fs::write(&path, "not really a picture").expect("a file");
    let file = |app: &crate::app::App, room: &str| {
        let command = app.client.state().command_draft_in(room).expect("written");
        command.options[0].file.clone()
    };
    let given = Uploads::ClipboardAside(BESIDE.into(), Some(vec![path.clone()]));
    let _ = app.update(Message::Write(Event::Uploads(given)));
    assert_eq!(file(&app, BESIDE), Some(path.clone()));
    assert_eq!(file(&app, ITS_CHANNEL), None);
    assert!(app.client.state().aside_staged().is_empty());
    // Its own dialog's answer, and its X, find the one they were opened for.
    let state = app.client.state();
    let id = |room: &str| state.command_draft_in(room).expect("written").id();
    let (here, beside) = (id(ITS_CHANNEL), id(BESIDE));
    let chosen = path.to_string_lossy().into_owned();
    let _ = app.update(Message::Write(Event::CommandFileChosen(here, 0, chosen)));
    let off = Event::CommandFileChosen(beside, 0, String::new());
    let _ = app.update(Message::Write(off));
    assert_eq!(file(&app, ITS_CHANNEL), Some(path));
    assert_eq!(file(&app, BESIDE), None);
}

/// A file chosen for an option after its channel was left, the dialog still
/// open, was lost: it waits there with the command.
#[test]
fn a_file_chosen_for_a_command_out_of_sight_reaches_it() {
    use crate::composer::{Event, Writing};
    let (mut app, folder) = beside_with_commands(&[serde_json::json!({
        "id": "501", "application_id": "500", "version": "1", "type": 1,
        "name": "scan", "description": "Takes a file", "default_member_permissions": null,
        "options": [{"type": 11, "name": "file", "description": "Which", "required": true}]
    })]);
    write(&mut app, Writing::Aside, "/sca");
    let choose = Event::Field(Writing::Aside, crate::field::Event::Choose);
    let _ = app.update(Message::Write(choose));
    let command = app.client.state().command_draft_in(BESIDE);
    let id = command.expect("written").id();
    super::change(&mut app, |state| state.aside = None);
    let path = folder.path().join("a.png");
    std::fs::write(&path, "not really a picture").expect("a file");
    let chosen = Event::CommandFileChosen(id, 0, path.to_string_lossy().into_owned());
    let _ = app.update(Message::Write(chosen));
    let state = app.client.state();
    let command = state.command_draft_in(BESIDE).expect("still written");
    assert_eq!(command.options[0].file.as_ref(), Some(&path));
    assert!(state.staged().is_empty());
}

/// Escape closes the options to add, Enter still running the command; the
/// next one stops it.
#[test]
fn escape_on_the_options_to_add_keeps_the_command() {
    use crate::composer::{Event, Writing};
    let (mut app, _folder) = with_these_commands(&[serde_json::json!({
        "id": "501", "application_id": "500", "version": "1", "type": 1,
        "name": "roll", "description": "Rolls", "default_member_permissions": null,
        "options": [{"type": 4, "name": "sides", "description": "How many"}]
    })]);
    let escape = |app: &mut crate::app::App| {
        let event = Event::Field(Writing::Draft, crate::field::Event::Escape);
        let _ = app.update(Message::Write(event));
    };
    let pick = |app: &mut crate::app::App| {
        interact(app, |ui| {
            ui.click("/roll").expect("roll in the list");
        });
        assert!(shows(app, "How many"));
        escape(app);
        assert!(!shows(app, "How many"), "the list is closed");
        assert!(!shows(app, "No options match your search"));
        assert!(app.client.state().command_draft().is_some());
    };
    pick(&mut app);
    escape(&mut app);
    assert!(app.client.state().command_draft().is_none(), "stopped");
    crate::composer::replace_text(&mut app, Writing::Draft, "/".into(), 1);
    pick(&mut app);
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        ui.tap_key(keyboard::Key::Named(key::Named::Enter));
    });
    assert!(app.client.state().command_draft().is_none(), "it ran");
}

/// Fun Commands rewrite a message before it goes, and Sent From My Uname
/// signs it.
#[test]
fn fun_commands_rewrite_and_sign() {
    let (mut app, _folder) = in_general(0);
    app.client.gone = true;
    let send = |app: &mut crate::app::App, text: &str| -> Vec<String> {
        crate::composer::replace_text(
            app,
            crate::composer::Writing::Draft,
            text.into(),
            text.chars().count(),
        );
        app.client.sent.clear();
        let _ = app.update(Message::Write(crate::composer::Event::Field(
            crate::composer::Writing::Draft,
            crate::field::Event::Send,
        )));
        app.client
            .sent
            .iter()
            .filter_map(|command| match command {
                backcord_core::chat::Command::Send { body, .. } => Some(body.clone()),
                _ => None,
            })
            .collect()
    };
    app.layout.prefs.fun_commands = Some(true);
    assert_eq!(send(&mut app, "/reverse abc"), ["cba"]);
    app.layout.prefs.sent_from = Some(true);
    let signed = send(&mut app, "/clap a b");
    assert_eq!(signed.len(), 1, "{signed:?}");
    assert!(signed[0].starts_with("a 👏 b\n-# Sent from"), "{signed:?}");
}

/// `/roll-dice` sends an ordinary message saying what came up, in
/// Discord's words.
#[test]
fn a_dice_roll_sends_what_came_up() {
    use backcord_core::dice::Roll;
    assert_eq!(
        crate::composer::dice_message(Roll {
            count: 2,
            sides: 6,
            total: 9
        }),
        "I rolled 2 D6 and got **9**!"
    );
    assert_eq!(
        crate::composer::dice_message(Roll {
            count: 1,
            sides: 20,
            total: 4
        }),
        "I rolled a D20 and got **4**!"
    );
    let (mut app, _folder) = in_general(0);
    crate::composer::replace_text(
        &mut app,
        crate::composer::Writing::Draft,
        "/roll-dice 3 1000".into(),
        17,
    );
    app.client.sent.clear();
    let _ = app.update(Message::Write(crate::composer::Event::Field(
        crate::composer::Writing::Draft,
        crate::field::Event::Send,
    )));
    let sent: Vec<&str> = app
        .client
        .sent
        .iter()
        .filter_map(|command| match command {
            backcord_core::chat::Command::Send { body, .. } => Some(body.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(
        sent[0].starts_with("I rolled 3 D1000 and got **"),
        "{sent:?}"
    );
}

/// A message whose files go says how far: "Processing (1/2)..." while
/// Discord is asked where they go, then "Uploading 2 Files".
#[test]
fn a_message_whose_files_go_says_how_far() {
    use backcord_core::chat::{ChatMessage, Delivery, UploadStage};
    let mut message = ChatMessage {
        delivery: Delivery::Sending,
        upload: Some(UploadStage::Processing {
            prepared: 1,
            total: 2,
        }),
        ..Default::default()
    };
    assert_eq!(
        crate::message::upload_words(&message),
        "Processing (1/2)..."
    );
    message.upload = Some(UploadStage::Uploading { percent: 40 });
    assert_eq!(crate::message::upload_words(&message), "Uploading 0 Files");
    let file = backcord_core::chat::Attachment {
        name: "cat.png".into(),
        size: Some(1),
        image: false,
        dimensions: None,
        preview: None,
        preview_failed: false,
        placeholder: None,
        shown_size: None,
        placement: Default::default(),
        spoiler: false,
        video: false,
        gif: None,
        url: None,
        description: None,
        ..Default::default()
    };
    message.attachments = vec![file.clone(), file.clone()];
    assert_eq!(crate::message::upload_words(&message), "Uploading 2 Files");
    message.attachments = vec![file];
    assert_eq!(crate::message::upload_words(&message), "Uploading 1 File");
    message.upload = None;
    assert_eq!(crate::message::upload_words(&message), "Sending...");
}

/// Forward To greys a place that can't take what's forwarded, saying why,
/// and finds a friend with no DM, which it then forwards to.
#[test]
fn a_bot_command_puts_the_caret_after_itself_whatever_its_letters() {
    let (mut app, _folder) = preview();
    let command = "!châtiment @";
    let _ = crate::mod_tools::write_command(&mut app, command);
    assert_eq!(app.client.state().draft(), command);
    let caret = crate::composer::writing(app.ctx(), crate::composer::Writing::Draft).caret();
    assert_eq!(caret, command.len(), "at the end");
    // What was written stays, after the command.
    crate::composer::replace_text(&mut app, crate::composer::Writing::Draft, "spam".into(), 4);
    let _ = crate::mod_tools::write_command(&mut app, "!warn <@1> ");
    assert_eq!(app.client.state().draft(), "!warn <@1> spam");
}

#[test]
fn a_forward_that_fails_opens_again_with_its_note() {
    use backcord_core::{
        application::Action,
        chat::{ChatMessage, Event, ForwardFailure, Friend},
        discord::person_target,
    };
    use std::sync::Arc;
    let (mut app, _folder) = in_general(0);
    app.client.apply(Event::Timeline {
        room: "discord:10:11".into(),
        messages: vec![Arc::new(ChatMessage {
            id: "d:900".into(),
            item: "d:900".into(),
            body: "look".into(),
            can_forward: true,
            ..Default::default()
        })],
    });
    app.client.app.state.friends.push(Friend {
        id: "7".into(),
        name: "Sam".into(),
        nickname: None,
        avatar: None,
        decoration: None,
        presence: None,
        activity: None,
        activities: Default::default(),
        since: None,
    });
    app.client.dispatch(Action::StartForward("d:900".into()));
    let _ = app.forward.open();
    let target = person_target("7");
    let forward = |app: &mut crate::app::App, event| {
        let _ = app.update(Message::Forward(event));
    };
    forward(&mut app, crate::forward::Event::Choose(target.clone()));
    forward(&mut app, crate::forward::Event::Note("see this".into()));
    forward(&mut app, crate::forward::Event::Send);
    assert!(app.client.state().forwarding.is_none(), "sent");
    app.client.apply(Event::Forwarded {
        room: target,
        result: Err(ForwardFailure::Forward("Missing Access".into())),
    });
    let _ = app.sync();
    assert!(app.client.state().forwarding.is_some(), "open again");
    assert_eq!(app.forward.note(app.client.state()), "see this");
}

#[test]
fn forward_greys_places_that_refuse_and_finds_friends_without_a_dm() {
    use backcord_core::{
        application::Action,
        chat::{ChatMessage, Embed, Event, Friend},
        discord::person_target,
    };
    use std::sync::Arc;
    let (mut app, _folder) = in_general(0);
    app.client.apply(Event::Timeline {
        room: "discord:10:11".into(),
        messages: vec![Arc::new(ChatMessage {
            id: "d:900".into(),
            item: "d:900".into(),
            body: "look".into(),
            embeds: vec![Embed::default()],
            can_forward: true,
            ..Default::default()
        })],
    });
    app.client.app.state.friends.push(Friend {
        id: "7".into(),
        name: "Sam".into(),
        nickname: None,
        avatar: None,
        decoration: None,
        presence: None,
        activity: None,
        activities: Default::default(),
        since: None,
    });
    app.client.dispatch(Action::StartForward("d:900".into()));
    let general = app
        .client
        .state()
        .rooms
        .iter()
        .find(|room| room.id == "discord:10:11")
        .cloned()
        .expect("#general");
    assert_eq!(
        app.client.app.forward_refusal(&general),
        Some("Embeds are disabled in this channel.")
    );
    app.client
        .dispatch(Action::ChooseForward("discord:10:11".into()));
    assert!(
        app.client
            .state()
            .forwarding
            .as_ref()
            .is_some_and(|f| f.chosen.is_empty()),
        "not chosen"
    );
    app.client.dispatch(Action::SearchForward("sa".into()));
    let _ = app.sync();
    assert!(shows(&app, "Sam"));
    let sam = person_target("7");
    app.client.dispatch(Action::ChooseForward(sam.clone()));
    app.client.sent.clear();
    app.client.dispatch(Action::Forward(String::new()));
    let forwarded = app.client.sent.iter().any(|command| {
        matches!(command, backcord_core::chat::Command::Forward { target, .. } if *target == sam)
    });
    assert!(forwarded, "forwarded to Sam");
}

#[test]
fn compose_mode_breaks_on_enter_and_sends_on_ctrl_enter() {
    let (mut app, _folder) = preview();
    app.layout.prefs.compose_mode = Some(true);
    let before = app.client.state().messages.len();
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        ui.typewrite("one");
        ui.tap_key(keyboard::Key::Named(key::Named::Enter));
        ui.typewrite("two");
    });
    assert_eq!(
        app.client.state().messages.len(),
        before,
        "Enter sent nothing"
    );
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        chord(ui, key::Named::Enter, keyboard::Modifiers::CTRL);
    });
    let sent = app.client.state().messages.last().expect("sent").clone();
    assert_eq!(sent.body, "one\ntwo");
}

#[test]
fn repeat_message_in_the_menu_sends_the_text_again() {
    let (mut app, _folder) = preview();
    interact(&mut app, |ui| right_click(ui, RILEYS));
    assert!(
        !shows(&app, "Repeat Message"),
        "off, the menu doesn't offer it"
    );
    app.win.menu = None;
    app.layout.prefs.repeat_message = Some(true);
    interact(&mut app, |ui| right_click(ui, RILEYS));
    interact(&mut app, |ui| {
        ui.click("Repeat Message").expect("Repeat Message");
    });
    let sent = app.client.state().messages.last().expect("sent").clone();
    assert!(sent.own);
    assert_eq!(sent.body, RILEYS);
}

#[test]
fn chat_buttons_show_the_custom_commands_over_the_composer() {
    let (mut app, _folder) = preview();
    app.layout.prefs.custom_commands = Some("hi = Hello all; bye = See you".into());
    assert!(!shows(&app, "/hi"));
    app.layout.prefs.chat_buttons = Some(true);
    assert!(shows(&app, "/hi") && shows(&app, "/bye"));
    let before = app.client.state().messages.len();
    interact(&mut app, |ui| {
        ui.click("/bye").expect("the button");
    });
    assert_eq!(
        app.client.state().messages.len(),
        before + 1,
        "a click sends"
    );
}

/// The +'s voice message from a sound file: offered only where voice
/// messages may go, it waits to go as a recording does, and a file that
/// couldn't be made one says so.
#[test]
fn a_sound_file_waits_to_go_as_a_voice_message() {
    use crate::voice_note::{Event as Voice, VoiceNote};
    let (mut app, folder) = preview();
    let voice = |event| Message::Write(crate::composer::Event::Voice(event));
    assert!(
        !crate::voice_note::offers_file(&app),
        "not where it may not"
    );
    let mut selected = String::new();
    super::change(&mut app, |state| {
        selected = state.selected.clone().expect("a room open");
        for room in state.rooms.iter_mut().map(std::sync::Arc::make_mut) {
            if room.id == selected {
                room.voice_messages = true;
            }
        }
    });
    assert!(crate::voice_note::offers_file(&app));
    let me = app.composer.voice_left.choosing();
    let _ = app.update(voice(Voice::FromFileDone(
        me.clone(),
        selected.clone(),
        Some(Err("not a sound".into())),
    )));
    assert!(shows(
        &app,
        "BACKCORD couldn't make a voice message of that file."
    ));
    let _ = app.update(voice(Voice::Cancel));
    let path = folder.path().join("voice-message.ogg");
    std::fs::write(&path, b"OggS").expect("written");
    let clip = backcord_core::chat::VoiceClip {
        duration_ms: 3_000,
        waveform: vec![100; 150],
    };
    let _ = app.update(voice(Voice::FromFileDone(
        me,
        selected,
        Some(Ok((path.clone(), clip.clone()))),
    )));
    assert!(matches!(
        &app.composer.voice,
        Some(VoiceNote::Recorded { path: waiting, clip: made, .. }) if *waiting == path && *made == clip
    ));
    assert!(!crate::voice_note::offers_file(&app), "one at a time");
}

/// Send while another message is still going, or where nothing can be
/// written now, threw the recording away and sent nothing.
#[test]
fn a_voice_message_that_cant_go_yet_stays() {
    use crate::voice_note::{Event as Voice, VoiceNote};
    let (mut app, folder) = preview();
    let voice = |event| Message::Write(crate::composer::Event::Voice(event));
    let mut selected = String::new();
    super::change(&mut app, |state| {
        selected = state.selected.clone().expect("a room open");
        for room in state.rooms.iter_mut().map(std::sync::Arc::make_mut) {
            if room.id == selected {
                room.voice_messages = true;
            }
        }
        state.sending = Some(selected.clone());
    });
    let path = folder.path().join("voice-message.ogg");
    std::fs::write(&path, b"OggS").expect("written");
    app.composer.voice = Some(VoiceNote::Recorded {
        room: selected,
        path,
        clip: backcord_core::chat::VoiceClip {
            duration_ms: 3_000,
            waveform: vec![100; 150],
        },
    });
    let _ = app.update(voice(Voice::Send));
    assert!(matches!(
        app.composer.voice,
        Some(VoiceNote::Recorded { .. })
    ));
    assert_eq!(
        app.client.state().notice.as_deref(),
        Some("Another message is still sending. Send your voice message after it.")
    );
    super::change(&mut app, |state| {
        state.sending = None;
        state.room_ready = false;
    });
    let _ = app.update(voice(Voice::Send));
    assert!(matches!(
        app.composer.voice,
        Some(VoiceNote::Recorded { .. })
    ));
    super::change(&mut app, |state| state.room_ready = true);
    let _ = app.update(voice(Voice::Send));
    assert!(app.composer.voice.is_none(), "it goes once it can");
}

/// A letter typed with Caps Lock on: the key as the layout has it
/// unmodified is in lower case, the text the system writes in capitals.
fn caps_lock_letter(letter: &str) -> [iced::Event; 2] {
    let key = keyboard::Key::Character(letter.to_lowercase().into());
    let modified = keyboard::Key::Character(letter.into());
    [
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: modified.clone(),
            physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::default(),
            repeat: false,
            text: Some(letter.into()),
        }),
        iced::Event::Keyboard(keyboard::Event::KeyReleased {
            key,
            modified_key: modified,
            physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::default(),
        }),
    ]
}

/// "CASDF" typed with Caps Lock on, the window drawn again after each
/// key as it is: the composer keeps the keys as the bars over it come with
/// the first letter, and what it writes is what was typed.
#[test]
fn caps_lock_typing_in_the_composer_keeps_the_capitals() {
    use iced_runtime::user_interface::{self, UserInterface};
    let (mut app, _folder) = preview();
    // Word Suggestions' bar comes over the field with the first letter.
    app.layout.prefs.word_suggestions = Some(true);
    let mut renderer = iced::futures::executor::block_on(
        <iced::Renderer as iced::advanced::renderer::Headless>::new(
            iced::Font::with_name("Fira Sans"),
            iced::Pixels(16.0),
            None,
        ),
    )
    .expect("a renderer");
    let mut cache = user_interface::Cache::default();
    for (at, letter) in ["C", "A", "S", "D", "F"].into_iter().enumerate() {
        let mut ui = UserInterface::build(app.view(), app.shell.frame, cache, &mut renderer);
        if at == 0 {
            let mut focus = iced::advanced::widget::operation::focusable::focus(Id::new(COMPOSER));
            ui.operate(&renderer, &mut focus);
        }
        let mut messages = Vec::new();
        let (_, statuses) = ui.update(
            &caps_lock_letter(letter),
            iced::mouse::Cursor::Unavailable,
            &mut renderer,
            &mut iced::advanced::clipboard::Null,
            &mut messages,
        );
        cache = ui.into_cache();
        for message in messages {
            let _ = app.update(message);
        }
        assert_eq!(
            statuses[0],
            iced::event::Status::Captured,
            "{letter}: the composer has the keys"
        );
    }
    assert_eq!(app.composer.draft.text(), "CASDF");
}

/// Typed with nothing focused, a letter goes to the composer as the system
/// writes it, with Caps Lock or Shift: not as the key is unmodified.
#[test]
fn caps_lock_typing_with_nothing_focused_keeps_the_capitals() {
    let (mut app, _folder) = preview();
    for letter in ["C", "A", "S", "D", "F"] {
        let _ = app.update(Message::Pressed(
            keyboard::Key::Character(letter.to_lowercase().into()),
            keyboard::Modifiers::default(),
            key::Physical::Unidentified(key::NativeCode::Unidentified),
            Some(letter.to_owned()),
        ));
    }
    assert_eq!(app.composer.draft.text(), "CASDF");
    // Shift with Caps Lock writes small letters, as the system says.
    let _ = app.update(Message::Pressed(
        keyboard::Key::Character("x".into()),
        keyboard::Modifiers::SHIFT,
        key::Physical::Unidentified(key::NativeCode::Unidentified),
        Some("x".to_owned()),
    ));
    assert_eq!(app.composer.draft.text(), "CASDFx");
}

/// A command's file option takes the file its own dialog chose, not one
/// chosen for another command's option at the same place.
#[test]
fn a_file_chosen_for_a_command_doesnt_go_to_another() {
    use crate::composer::Event;
    let command = |id: &str, name: &str| {
        serde_json::json!({"id": id, "application_id": "500", "version": "1", "type": 1,
                           "name": name, "description": "Takes a file",
                           "default_member_permissions": null,
                           "options": [{"type": 11, "name": "file", "description": "Which",
                                        "required": true}]})
    };
    let (mut app, folder) =
        with_these_commands(&[command("501", "scan"), command("502", "convert")]);
    let picked = folder.path().join("a.png");
    std::fs::write(&picked, "not really a picture").expect("a file");
    interact(&mut app, |ui| {
        ui.click("/convert").expect("convert in the list");
    });
    let draft = app.client.state().command_draft().expect("written");
    let id = draft.id();
    let other = id.replace("convert", "scan");
    assert_ne!(id, other);
    let file = |app: &crate::app::App| {
        let draft = app.client.state().command_draft().expect("still written");
        draft.options[0].file.clone()
    };
    let path = picked.to_string_lossy().into_owned();
    let chosen =
        |command: &str| Message::Write(Event::CommandFileChosen(command.into(), 0, path.clone()));
    let _ = app.update(chosen(&other));
    assert_eq!(file(&app), None, "chosen for the other command");
    let _ = app.update(chosen(&id));
    assert_eq!(file(&app), Some(picked));
    // One over the limit is refused there as anywhere, and the X takes off
    // the one it has.
    for room in &mut app.client.app.state.rooms {
        std::sync::Arc::make_mut(room).upload_limit = 4;
    }
    let large = folder.path().join("large.txt");
    std::fs::write(&large, "more than four").expect("a file");
    let own = |file: String| Message::Write(Event::CommandFileChosen(id.clone(), 0, file));
    let _ = app.update(own(String::new()));
    assert_eq!(file(&app), None, "taken off");
    let _ = app.update(own(large.to_string_lossy().into_owned()));
    assert_eq!(file(&app), None);
    assert!(app.uploads.drop.refusal.is_some(), "and says why");
}

/// A file pasted, dropped or chosen with the + in a command's file option is
/// that option's: it waited with the channel's next message instead. Of
/// several it takes the first, and says so.
#[test]
fn files_given_in_a_commands_file_option_go_to_it() {
    use crate::{composer::Event, uploads::Event as Uploads};
    let (mut app, folder) = with_these_commands(&[serde_json::json!({
        "id": "501", "application_id": "500", "version": "1", "type": 1,
        "name": "scan", "description": "Takes a file", "default_member_permissions": null,
        "options": [{"type": 11, "name": "file", "description": "Which", "required": true}]
    })]);
    interact(&mut app, |ui| {
        ui.click("/scan").expect("scan in the list");
    });
    let [first, second] = ["a.png", "b.png"].map(|name| {
        let path = folder.path().join(name);
        std::fs::write(&path, "not really a picture").expect("a file");
        path
    });
    let room = || "discord:10:11".to_owned();
    let one = vec![first.clone()];
    let two = vec![first.clone(), second];
    for (given, several) in [
        (Uploads::Clipboard(room(), Some(one.clone())), false),
        (Uploads::Chosen(room(), one.clone()), false),
        (Uploads::Drop, false),
        (Uploads::Chosen(room(), two), true),
    ] {
        app.uploads.drop.gathered = one.clone();
        app.client.app.state.notice = None;
        app.client
            .dispatch(backcord_core::application::Action::SetCommandOption {
                index: 0,
                value: String::new(),
            });
        let _ = app.update(Message::Write(Event::Uploads(given)));
        let state = app.client.state();
        let command = state.command_draft().expect("still written");
        assert_eq!(command.options[0].file.as_ref(), Some(&first));
        assert!(state.staged().is_empty());
        assert_eq!(state.notice.is_some(), several);
    }
    // A folder is no file.
    let _ = app.update(Message::Write(Event::Uploads(Uploads::Chosen(
        room(),
        vec![folder.path().to_owned()],
    ))));
    assert!(app.uploads.drop.refusal.is_some());
    let command = app.client.state().command_draft().expect("still written");
    assert_eq!(command.options[0].file.as_ref(), Some(&first));
}

/// A picture over the limit was refused in a command's file option, though
/// Compress Large Files makes it fit. The copy goes nowhere once the command
/// was left, even if it's picked again, or the option took another file.
#[test]
fn a_large_picture_is_made_smaller_for_a_commands_file_option() {
    use crate::{composer::Event, uploads::Event as Uploads};
    use backcord_core::application::Action;
    const LIMIT: u64 = 40_000;
    let (mut app, folder) = with_these_commands(&[serde_json::json!({
        "id": "501", "application_id": "500", "version": "1", "type": 1,
        "name": "scan", "description": "Takes a file", "default_member_permissions": null,
        "options": [{"type": 11, "name": "file", "description": "Which", "required": true}]
    })]);
    interact(&mut app, |ui| {
        ui.click("/scan").expect("scan in the list");
    });
    for room in &mut app.client.app.state.rooms {
        std::sync::Arc::make_mut(room).upload_limit = LIMIT;
    }
    // Noise, which a PNG can't make small.
    let mut seed = 1_u32;
    let noise = image::RgbaImage::from_fn(200, 200, |_, _| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let [_, red, green, blue] = seed.to_le_bytes();
        image::Rgba([red, green, blue, 255])
    });
    let large = folder.path().join("large.png");
    noise.save(&large).expect("a picture");
    assert!(std::fs::metadata(&large).expect("its size").len() > LIMIT);
    let small = folder.path().join("small.png");
    std::fs::write(&small, "small").expect("a file");
    let paste = |app: &mut crate::app::App, path: &std::path::Path| {
        app.update(Message::Write(Event::Uploads(Uploads::Clipboard(
            "discord:10:11".into(),
            Some(vec![path.to_owned()]),
        ))))
    };
    let done =
        |message: &Message| matches!(message, Message::Write(Event::Uploads(Uploads::Shrunk(..))));
    let file = |app: &crate::app::App| {
        let command = app.client.state().command_draft();
        command.expect("still written").options[0].file.clone()
    };

    let task = paste(&mut app, &large);
    assert!(app.client.state().notice.is_some(), "it's under way");
    assert!(app.uploads.drop.refusal.is_none());
    assert_eq!(file(&app), None);
    super::bring(&mut app, task, done);
    let made = file(&app).expect("the smaller copy");
    assert!(std::fs::metadata(&made).expect("its size").len() <= LIMIT);
    assert!(app.client.state().notice.is_none());
    std::fs::remove_dir_all(made.parent().expect("its folder")).ok();

    // Another file pasted meanwhile stays.
    let task = paste(&mut app, &large);
    let _ = paste(&mut app, &small);
    assert!(app.client.state().notice.is_none());
    super::bring(&mut app, task, done);
    assert_eq!(file(&app).as_ref(), Some(&small));

    // Left and picked again, it's another command.
    let task = paste(&mut app, &large);
    app.client.dispatch(Action::CloseCommand(false));
    assert!(app.client.state().command_draft().is_none());
    app.client.dispatch(Action::SetDraft("/scan".into()));
    app.client.dispatch(Action::PickCommand(0));
    super::bring(&mut app, task, done);
    assert_eq!(file(&app), None);
    assert!(app.client.state().notice.is_none());

    // One that can't be made smaller is refused, as is any with it off.
    let broken = folder.path().join("broken.png");
    std::fs::write(&broken, vec![7; LIMIT as usize + 1]).expect("a file");
    let task = paste(&mut app, &broken);
    super::bring(&mut app, task, done);
    assert!(app.uploads.drop.refusal.take().is_some());
    app.layout.prefs.shrink_files = Some(false);
    let _ = paste(&mut app, &large);
    assert!(app.uploads.drop.refusal.is_some());
    assert_eq!(file(&app), None);
}

/// A long text pasted in a command's option waited as message.txt, which
/// no command carries.
#[test]
fn a_long_text_pasted_in_a_commands_option_stays_text() {
    use crate::composer::{Event, Writing};
    let (mut app, _folder) = with_commands(0);
    interact(&mut app, |ui| {
        ui.click("/echo").expect("echo in the list");
    });
    let long = "a".repeat(2_005);
    backcord_core::extras::set_split_long(false);
    let _ = app.update(Message::Write(Event::Pasted(
        Writing::Draft,
        Some(long.clone()),
        false,
    )));
    backcord_core::extras::set_split_long(true);
    let state = app.client.state();
    assert!(state.staged().is_empty());
    let command = state.command_draft().expect("still written");
    assert_eq!(command.options[0].text, long);
}

/// Of two people named alike, picking the second mentioned the first.
#[test]
fn each_of_two_people_named_alike_can_be_mentioned() {
    use crate::composer::Writing;
    use backcord_core::{chat, discord, mention};
    let (mut app, _folder) = in_general(0);
    let wrote = |item: &str, user: &str| {
        std::sync::Arc::new(chat::ChatMessage {
            id: item.into(),
            item: item.into(),
            author: "Sam".into(),
            sender: discord::sender_id(user),
            body: "Hello".into(),
            ..Default::default()
        })
    };
    app.client.apply(chat::Event::Timeline {
        room: "discord:10:11".into(),
        messages: vec![wrote("d:5", "720"), wrote("d:6", "721")],
    });
    let _ = app.sync();
    let mut mentioned: Vec<String> = (0..2)
        .map(|index| {
            crate::composer::replace_text(&mut app, Writing::Draft, "@Sam".into(), 4);
            crate::suggest::caret_moved(&mut app, Writing::Draft, "@Sam", 4);
            app.composer.suggest.set_index(index);
            let _ = crate::suggest::choose_suggestion(&mut app, Writing::Draft);
            let written = app.composer.draft.text();
            mention::wire(&written, &app.client.state().mention_candidates())
        })
        .collect();
    mentioned.sort();
    assert_eq!(mentioned, ["<@720> ", "<@721> "]);
}

/// Two of a server's emoji of one name are told apart by their number, each
/// with its own picture; one this account may not use isn't offered, and a
/// name closed becomes the first of it, but not in code.
#[test]
fn a_colon_word_tells_emoji_of_one_name_apart() {
    use crate::composer::Writing;
    use backcord_core::{
        application::{Action, Navigation},
        backcord_discord::ready,
        chat::Event,
    };
    let (mut app, _folder) = super::server::discord_server(0, |server, _| {
        let emoji = |id: &str, name: &str, animated| ready::Emoji {
            id: id.into(),
            name: name.into(),
            animated,
            available: true,
        };
        server.emojis = std::sync::Arc::new(vec![
            emoji("61", "zqpog", false),
            emoji("62", "zqpog", false),
            emoji("63", "zqpogs", true),
        ]);
    });
    app.client
        .dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.client
        .dispatch(Action::SelectRoom("discord:10:11".into()));
    app.client.apply(Event::Timeline {
        room: "discord:10:11".into(),
        messages: Vec::new(),
    });
    let _ = app.sync();
    crate::composer::replace_text(&mut app, Writing::Draft, ":zqp".into(), 4);
    crate::suggest::caret_moved(&mut app, Writing::Draft, ":zqp", 4);
    let keys: Vec<&str> = app
        .composer
        .suggest
        .emoji
        .iter()
        .map(|found| found.key.as_str())
        .collect();
    assert_eq!(keys, ["zqpog:61", "zqpog:62"]);
    let pictures = crate::suggest::suggestion_pictures(&app);
    for id in ["61", "62"] {
        let picture = backcord_core::discord::custom_emoji_picture(id, false).expect("an address");
        assert!(pictures.contains(&picture), "{id}'s own");
    }
    assert!(shows(&app, ":zqpog~1:") && shows(&app, ":zqpog~2:"));
    for (written, becomes) in [
        (":zqpog:", "<:zqpog:61>"),
        ("note:", "note:"),
        ("`:zqpog:", "`:zqpog:"),
        (":zqpogs:", ":zqpogs:"),
    ] {
        crate::composer::edited(&mut app, Writing::Draft, written.into(), written.len());
        assert_eq!(app.client.state().draft(), becomes, "{written}");
    }
}

/// Hide a Message leaves what was written where it is.
#[test]
fn a_hidden_message_goes_after_what_was_written() {
    use crate::{app::Message, look_more, look_plugins};
    let (mut app, _folder) = in_general(0);
    crate::composer::replace_text(
        &mut app,
        crate::composer::Writing::Draft,
        "half written".into(),
        12,
    );
    app.look.more.hide = Some(look_more::Hide {
        secret: "a secret".into(),
        password: "PLACEHOLDER".into(),
        no_cover: true,
        ..Default::default()
    });
    let _ = app.update(Message::Look(look_plugins::Event::More(
        look_more::Event::HideDone,
    )));
    let written = app.composer.draft.text();
    assert!(written.starts_with("half written"), "{written:?}");
    assert_eq!(
        backcord_core::invisible_chat::reveal(&written, "PLACEHOLDER").as_deref(),
        Some("a secret")
    );
}

/// Enter pressed twice while Chinese Whispers works writes its answer once.
#[test]
fn an_answer_of_chinese_whispers_comes_once() {
    use crate::{app::Message, fun::Event};
    let (mut app, _folder) = in_general(0);
    let room = app.client.state().selected.clone().expect("a channel");
    app.layout.prefs.fun_commands = Some(true);
    app.layout.prefs.translator = Some(3);
    app.layout.prefs.google_translate_key = Some("PLACEHOLDER".into());
    crate::composer::replace_text(
        &mut app,
        crate::composer::Writing::Draft,
        "/whispers hello".into(),
        15,
    );
    let _ = app.sync();
    let asked = app.client.state().draft().to_owned();
    assert_eq!(asked, "/whispers hello");
    for _ in 0..2 {
        let _ = crate::fun::rewrite(&app, &mut asked.clone());
    }
    for _ in 0..2 {
        let _ = app.update(Message::Fun(Event::Whispered(
            room.clone(),
            asked.clone(),
            Ok("hallo".into()),
        )));
    }
    assert_eq!(app.composer.draft.text(), "hallo");
}
