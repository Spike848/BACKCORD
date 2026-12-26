//! Secret Guard, Undo Send and Confirm Mass Mentions (`sendguard.rs`).

use backcord_core::backcord_discord::ready::permission;
use iced::{
    keyboard::{self, key},
    widget::Id,
};

use super::{interact, preview, shows};
use crate::{
    app::{App, Message},
    composer::COMPOSER,
    sendguard::Event,
};

/// A token shaped as Discord's, made up.
const TOKEN: &str = "MTIzNDU2Nzg5MDEyMzQ1Njc4.GaBcDe.abcdefghijklmnopqrstuvwxyz0123456789AB";

/// `written` typed in the composer, and Enter.
fn enter(app: &mut App, written: &str) {
    interact(app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        ui.typewrite(written);
        ui.tap_key(keyboard::Key::Named(key::Named::Enter));
    });
}

fn sent(app: &App, body: &str) -> bool {
    app.client
        .state()
        .messages
        .iter()
        .any(|message| message.body == body)
}

/// What Undo Send holds: on in the Discord tests, where nothing answers a
/// message sent, it tells one that passed the questions from one stopped.
fn held(app: &App) -> Vec<&str> {
    app.client
        .app
        .sendguard_held()
        .iter()
        .map(|held| held.text.as_str())
        .collect()
}

/// #general of the Discord server "Test", where Alice holds `extra`, with
/// Undo Send on.
fn in_general(extra: u64) -> (App, tempfile::TempDir) {
    use backcord_core::{
        application::{Action, Navigation},
        chat::Event,
    };
    let (mut app, folder) = super::server::discord_server(extra, |_, _| {});
    app.client
        .dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.client
        .dispatch(Action::SelectRoom("discord:10:11".into()));
    app.client.apply(Event::Timeline {
        room: "discord:10:11".into(),
        messages: Vec::new(),
    });
    let _ = app.sync();
    app.layout.prefs.undo_send = Some(true);
    (app, folder)
}

#[test]
fn secret_guard_asks_before_a_token_goes() {
    let (mut app, _folder) = preview();
    // Off, it goes as ever.
    enter(&mut app, "plain words");
    assert!(sent(&app, "plain words"));
    app.layout.prefs.secret_guard = Some(true);
    let written = format!("here {TOKEN}");
    enter(&mut app, &written);
    assert!(shows(&app, "This message may contain a secret"));
    assert!(shows(&app, "• Discord token: MTIz•••89AB"), "masked");
    assert!(!sent(&app, &written), "held back");
    // Edit: back in the composer, as written.
    interact(&mut app, |ui| {
        ui.click("Edit").expect("Edit");
    });
    assert!(app.sendguard.ask.is_none());
    assert_eq!(app.client.state().draft(), written);
    // Enter over the question doesn't send a secret; Send Anyway does.
    let _ = app.update(Message::Write(crate::composer::Event::Field(
        crate::composer::Writing::Draft,
        crate::field::Event::Send,
    )));
    assert!(app.sendguard.ask.is_some());
    let _ = app.update(Message::Key(
        keyboard::Key::Named(key::Named::Enter),
        keyboard::Modifiers::default(),
    ));
    assert!(!sent(&app, &written), "Enter isn't yes");
    interact(&mut app, |ui| {
        ui.click("Send Anyway").expect("Send Anyway");
    });
    assert!(app.sendguard.ask.is_none());
    assert!(sent(&app, &written));
    // Words without a secret pass unasked.
    enter(&mut app, "nothing to see");
    assert!(sent(&app, "nothing to see"));
}

/// Send Anyway answers for the room it asked about: another showing by then
/// keeps its own text, never looked in.
#[test]
fn send_anyway_sends_nothing_from_another_room() {
    use backcord_core::application::Action;
    let (mut app, _folder) = preview();
    app.layout.prefs.secret_guard = Some(true);
    enter(&mut app, &format!("here {TOKEN}"));
    assert!(app.sendguard.ask.is_some());
    let state = app.client.state();
    let other = state
        .rooms
        .iter()
        .find(|room| room.has_text() && !room.voice && Some(&room.id) != state.selected.as_ref())
        .map(|room| room.id.clone())
        .expect("another room");
    app.client.dispatch(Action::SwitchTo(other));
    app.client
        .dispatch(Action::SetDraft("not asked about".into()));
    let _ = app.sync();
    let _ = app.update(Message::Sendguard(Event::Proceed));
    assert!(app.sendguard.ask.is_none());
    assert!(!sent(&app, "not asked about"));
    assert_eq!(app.client.state().draft(), "not asked about");
}

/// Quit waits for what Undo Send held to go, a second Quit changes nothing,
/// and what's still on its way at the end is back as its room's draft.
#[test]
fn quit_waits_for_what_was_held_and_keeps_what_doesnt_go() {
    use backcord_core::chat::{ChatMessage, Delivery};
    use std::{sync::Arc, time::Duration};
    let (mut app, _folder) = in_general(0);
    enter(&mut app, "see you");
    assert_eq!(held(&app), ["see you"]);
    let _ = app.quit();
    assert!(held(&app).is_empty(), "on its way");
    let since = app.sendguard.leaving.as_ref().expect("waiting").since;
    let _ = app.quit();
    let leaving = app.sendguard.leaving.as_mut().expect("still waiting");
    assert_eq!(leaving.since, since, "a second Quit changes nothing");
    leaving.since = since
        .checked_sub(Duration::from_secs(60))
        .expect("a minute ago");
    app.client.app.state.messages = Arc::new(vec![Arc::new(ChatMessage {
        item: "n:1".into(),
        delivery: Delivery::Sending,
        ..ChatMessage::default()
    })]);
    let _ = app.update(Message::Sendguard(Event::Leave));
    assert_eq!(app.client.state().draft(), "see you");
}

/// Quit waits for an ordinary message on its way too; what the next start
/// shows again isn't put back as a draft, which would send it twice.
#[test]
fn quit_waits_for_what_is_on_its_way_and_puts_back_nothing_kept() {
    use backcord_core::chat::{Delivery, Event as Told, UnsentMessage};
    use std::{sync::Arc, time::Duration};
    let unsent = |delivery| {
        Told::Unsent(Arc::new(vec![UnsentMessage {
            room: "discord:10:11".into(),
            item: "n:1".into(),
            body: "see you".into(),
            delivery,
            kept: true,
            editable: true,
            report: None,
        }]))
    };
    let (mut app, _folder) = in_general(0);
    app.client.apply(unsent(Delivery::Waiting));
    let _ = app.quit();
    assert!(app.sendguard.leaving.is_none(), "the next start shows it");
    app.client.apply(unsent(Delivery::Sending));
    let _ = app.quit();
    assert!(app.sendguard.leaving.is_some());

    let (mut app, _folder) = in_general(0);
    enter(&mut app, "see you");
    let _ = app.quit();
    app.client.apply(unsent(Delivery::Waiting));
    let leaving = app.sendguard.leaving.as_mut().expect("waiting");
    leaving.since = leaving
        .since
        .checked_sub(Duration::from_secs(60))
        .expect("a minute ago");
    let _ = app.update(Message::Sendguard(Event::Leave));
    assert_eq!(app.client.state().draft(), "");
}

/// A message not sent in a conversation left behind shows over the composer.
#[test]
fn what_didnt_go_elsewhere_shows_over_the_composer() {
    use backcord_core::chat::{Delivery, Event as Told, UnsentMessage};
    let (mut app, _folder) = preview();
    app.client
        .apply(Told::Unsent(std::sync::Arc::new(vec![UnsentMessage {
            room: "discord:10:99".into(),
            item: "n:1".into(),
            body: "left behind".into(),
            delivery: Delivery::Failed,
            kept: true,
            editable: true,
            report: None,
        }])));
    let _ = app.sync();
    // Its server was left: it can't go any more, only be let go.
    assert!(shows(&app, "left behind") && shows(&app, "Delete"));
    assert!(!shows(&app, "Send again") && !shows(&app, "Go to"));
    // In a server still there, a thread that isn't listed included.
    super::change(&mut app, |state| {
        let server = std::sync::Arc::make_mut(&mut state.servers[0]);
        server.id = backcord_core::discord::server_id("10");
    });
    assert!(shows(&app, "Send again") && !shows(&app, "Go to"));
}

/// What didn't go before BACKCORD closed says so in its conversation, with
/// Send again and Delete.
#[test]
fn a_message_left_by_the_last_start_offers_send_again_and_delete() {
    use backcord_core::chat::{ChatMessage, Delivery, Event as Told};
    use std::sync::Arc;
    let (mut app, _folder) = in_general(0);
    app.client.apply(Told::Timeline {
        room: "discord:10:11".into(),
        messages: vec![Arc::new(ChatMessage {
            item: "n:1".into(),
            id: "1".into(),
            body: "see you".into(),
            own: true,
            delivery: Delivery::Failed,
            refused: Some("BACKCORD closed before it went.".into()),
            ..ChatMessage::default()
        })],
    });
    let _ = app.sync();
    assert!(shows(&app, "Not sent. BACKCORD closed before it went."));
    assert!(shows(&app, "Send again") && shows(&app, "Delete"));
    assert!(!shows(&app, "Retry") && !shows(&app, "Cancel"));
}

#[test]
fn secret_guard_set_to_block_only_goes_back() {
    let (mut app, _folder) = preview();
    app.layout.prefs.secret_guard = Some(true);
    app.layout.prefs.secret_guard_blocks = Some(true);
    enter(&mut app, "card 4111 1111 1111 1111");
    assert!(shows(&app, "Not sent: it may contain a secret"));
    assert!(shows(&app, "• Card number: 4111 •••• 1111"));
    assert!(!shows(&app, "Send Anyway"));
    let _ = app.update(Message::Key(
        keyboard::Key::Named(key::Named::Escape),
        keyboard::Modifiers::default(),
    ));
    assert!(app.sendguard.ask.is_none(), "Escape closes it");
    assert_eq!(app.client.state().draft(), "card 4111 1111 1111 1111");
    // A kind turned off isn't looked for.
    app.layout.prefs.secret_guard_cards = Some(false);
    let _ = app.update(Message::Write(crate::composer::Event::Field(
        crate::composer::Writing::Draft,
        crate::field::Event::Send,
    )));
    assert!(sent(&app, "card 4111 1111 1111 1111"));
}

#[test]
fn secret_guard_asks_about_an_edit_too() {
    let (mut app, _folder) = preview();
    app.layout.prefs.secret_guard = Some(true);
    let own = app
        .client
        .state()
        .messages
        .iter()
        .find(|message| message.own)
        .expect("a message of one's own")
        .item
        .clone();
    let _ = crate::edit::begin_edit(&mut app, own.clone());
    let edited = "password: hunter2!";
    crate::composer::replace_text(
        &mut app,
        crate::composer::Writing::Edit,
        edited.into(),
        edited.len(),
    );
    let _ = crate::edit::save_edit(&mut app);
    assert!(shows(&app, "This edit may contain a secret"));
    assert!(app.client.state().edit().is_some(), "still being edited");
    let _ = app.update(Message::Sendguard(Event::Proceed));
    assert!(app.client.state().edit().is_none(), "saved");
    let body = |app: &App| {
        app.client
            .state()
            .messages
            .iter()
            .find(|message| message.item == own)
            .map(|message| message.body.clone())
    };
    assert_eq!(body(&app).as_deref(), Some(edited));
}

#[test]
fn undo_send_holds_a_message_under_its_bar() {
    let (mut app, _folder) = preview();
    app.layout.prefs.undo_send = Some(true);
    enter(&mut app, "wait for it");
    assert!(shows(&app, "Sending in 5…"), "the bar counts down");
    assert!(shows(&app, "Undo") && shows(&app, "Send Now"));
    assert!(!sent(&app, "wait for it"), "not yet");
    assert_eq!(app.client.state().draft(), "", "the composer is free");
    assert_eq!(app.composer.draft.text(), "");
    // Undo: back in the composer.
    interact(&mut app, |ui| {
        ui.click("Undo").expect("Undo");
    });
    assert!(!shows(&app, "Sending in 5…"));
    assert_eq!(app.client.state().draft(), "wait for it");
    assert_eq!(app.composer.draft.text(), "wait for it");
    assert!(!sent(&app, "wait for it"));
    // Held again, Send Now sends it.
    let _ = app.update(Message::Write(crate::composer::Event::Field(
        crate::composer::Writing::Draft,
        crate::field::Event::Send,
    )));
    assert!(!sent(&app, "wait for it"));
    // A beat before its time changes nothing.
    let _ = app.update(Message::Sendguard(Event::Tick));
    assert!(!sent(&app, "wait for it"));
    interact(&mut app, |ui| {
        ui.click("Send Now").expect("Send Now");
    });
    assert!(sent(&app, "wait for it"));
    assert!(app.client.app.sendguard_held().is_empty());
    assert!(!shows(&app, "Send Now"), "the bar goes");
}

#[test]
fn undo_send_lets_go_when_the_time_comes_and_after_secret_guard() {
    let (mut app, _folder) = preview();
    app.layout.prefs.undo_send = Some(true);
    app.layout.prefs.undo_send_secs = Some(1);
    app.layout.prefs.secret_guard = Some(true);
    // Guarded first, then held.
    enter(&mut app, "pwd=Tr0ub4dor");
    assert!(app.sendguard.ask.is_some());
    assert!(app.client.app.sendguard_held().is_empty());
    let _ = app.update(Message::Sendguard(Event::Proceed));
    assert_eq!(app.client.app.sendguard_held().len(), 1, "then held");
    assert!(!sent(&app, "pwd=Tr0ub4dor"));
    std::thread::sleep(std::time::Duration::from_millis(1_100));
    let _ = app.update(Message::Sendguard(Event::Tick));
    assert!(sent(&app, "pwd=Tr0ub4dor"), "its time came");
}

/// Undo Send's bar wakes the window as it counts a second less, not five
/// times a second.
#[test]
fn undo_sends_bar_wakes_the_window_once_a_second() {
    let (mut app, _folder) = preview();
    app.layout.prefs.undo_send = Some(true);
    app.layout.prefs.undo_send_secs = Some(5);
    assert!(crate::sendguard::subscription(&app).is_none(), "none held");
    enter(&mut app, "wait for it");
    assert_eq!(app.client.app.sendguard_held().len(), 1);
    let bar = crate::sendguard::subscription(&app).expect("it counts down");
    let window = std::time::Duration::from_millis(2_500);
    let ticks = super::plugin_audit::ticks_of(bar, window);
    assert!((1..=3).contains(&ticks), "{ticks} in 2.5 s");
}

#[test]
fn mentioning_everyone_asks_where_it_would_notify() {
    let (mut app, _folder) = in_general(permission::MENTION_EVERYONE);
    app.layout.prefs.confirm_mentions = Some(true);
    enter(&mut app, "hello @everyone");
    assert!(shows(&app, "Mention everyone?"));
    assert!(shows(&app, "This message mentions @everyone."));
    assert!(held(&app).is_empty(), "nothing went on");
    // Edit, and it's still written.
    interact(&mut app, |ui| {
        ui.click("Edit").expect("Edit");
    });
    assert_eq!(app.client.state().draft(), "hello @everyone");
    // Asked again, Enter says yes.
    let _ = app.update(Message::Write(crate::composer::Event::Field(
        crate::composer::Writing::Draft,
        crate::field::Event::Send,
    )));
    assert!(app.sendguard.ask.is_some());
    let _ = app.update(Message::Key(
        keyboard::Key::Named(key::Named::Enter),
        keyboard::Modifiers::default(),
    ));
    assert!(app.sendguard.ask.is_none());
    assert_eq!(held(&app), ["hello @everyone"], "it goes on");
}

#[test]
fn mentioning_everyone_without_the_permission_asks_only_if_set_to() {
    let (mut app, _folder) = in_general(0);
    app.layout.prefs.confirm_mentions = Some(true);
    enter(&mut app, "hello @here");
    assert!(app.sendguard.ask.is_none(), "it would notify nobody");
    assert_eq!(held(&app), ["hello @here"], "it went on");
    let (mut app, _folder) = in_general(0);
    app.layout.prefs.confirm_mentions = Some(true);
    app.layout.prefs.confirm_mentions_always = Some(true);
    enter(&mut app, "hello @here");
    assert!(shows(&app, "Mention everyone?"));
    assert!(shows(
        &app,
        "You may not mention everyone in this channel: it would notify nobody."
    ));
}

#[test]
fn their_settings_open_from_the_gear_and_are_kept() {
    use crate::settings::{
        Event as Settings, Extra, Pref, Section,
        sendguard_settings::{Setting, Switch},
    };
    let (mut app, folder) = preview();
    app.shell.frame.height = 2400.0;
    crate::window_bar::fit_window(&mut app);
    let _ = app.update(Message::Settings(Settings::Open(Section::Extras)));
    for card in ["Secret Guard", "Undo Send", "Confirm Mass Mentions"] {
        // Secret Guard's card is at home on Security: Plugins' search finds it.
        let _ = app.update(Message::Settings(Settings::PluginSearch(card.into())));
        assert!(shows(&app, card), "{card}'s card");
    }
    let _ = app.update(Message::Settings(Settings::PluginSearch(String::new())));
    let set = |app: &mut App, setting| {
        let _ = app.update(Message::Settings(Settings::Pref(Pref::Sendguard(setting))));
    };
    set(&mut app, Setting::Flip(Switch::UndoSend, true));
    let _ = app.update(Message::Settings(Settings::Extra(Some(Extra::UndoSend))));
    assert!(shows(&app, "HOLD EACH MESSAGE FOR"));
    assert!(!shows(&app, "Seconds"), "no field until Custom");
    set(&mut app, Setting::Secs(2));
    assert_eq!(app.layout.prefs.undo_send_secs, Some(10));
    set(&mut app, Setting::Secs(3));
    set(&mut app, Setting::CustomSecs("7s".into()));
    assert_eq!(app.layout.prefs.undo_send_secs, Some(7));
    // Custom again after a preset waits what Custom says, not the preset.
    set(&mut app, Setting::Secs(1));
    assert_eq!(app.layout.prefs.undo_send_secs, Some(5));
    set(&mut app, Setting::Secs(3));
    assert_eq!(app.layout.prefs.undo_send_secs, Some(7));
    let _ = app.update(Message::Settings(Settings::Extra(Some(Extra::SecretGuard))));
    assert!(shows(&app, "LOOK FOR") && shows(&app, "Card numbers"));
    set(&mut app, Setting::Kind(3, false));
    assert_eq!(app.layout.prefs.secret_guard_cards, Some(false));
    let _ = app.update(Message::Settings(Settings::Extra(Some(
        Extra::ConfirmMentions,
    ))));
    assert!(shows(&app, "Ask everywhere"));
    crate::layout::flush(folder.path());
    let kept = crate::layout::Layout::read(folder.path());
    assert_eq!(kept.prefs.undo_send, Some(true), "kept in layout.json");
    assert_eq!(kept.prefs.undo_send_secs, Some(7));
    assert_eq!(kept.prefs.undo_send_custom, Some(true));
    assert_eq!(kept.prefs.secret_guard_cards, Some(false));
}

#[test]
fn undo_send_holds_the_threads_messages_under_a_bar_of_its_own() {
    use std::sync::Arc;
    let (mut app, _folder) = preview();
    super::change(&mut app, |state| {
        let channel = state.selected.clone().expect("an open channel");
        let mut thread = (*state.rooms[0]).clone();
        thread.id = "plans".into();
        thread.name = "Plans".into();
        thread.parent = Some(channel);
        state.rooms.push(Arc::new(thread));
        state.aside = Some(Default::default());
        let aside = state.aside.as_mut().expect("the thread beside");
        aside.room = "plans".into();
        aside.ready = true;
        aside.history_start = true;
    });
    app.layout.prefs.undo_send = Some(true);
    interact(&mut app, |ui| {
        ui.click(Id::new(crate::thread::COMPOSER))
            .expect("the thread's composer");
        ui.typewrite("in the thread");
    });
    let _ = app.update(Message::Thread(crate::thread::Event::Send));
    let [held] = app.client.app.sendguard_held() else {
        panic!("one message held");
    };
    assert_eq!(
        (held.room.as_str(), held.text.as_str()),
        ("plans", "in the thread")
    );
    assert_eq!(app.client.state().aside_draft(), "", "its composer is free");
    assert!(
        shows(&app, "Sending in 5…"),
        "the bar, in the thread's pane"
    );
    interact(&mut app, |ui| {
        ui.click("Undo").expect("Undo");
    });
    assert_eq!(app.client.state().aside_draft(), "in the thread");
    assert!(app.client.app.sendguard_held().is_empty());
    assert_eq!(
        app.client.state().draft(),
        "",
        "the channel's stays its own"
    );
}

#[test]
fn secret_guard_looks_in_a_forwards_note_and_a_scheduled_message() {
    use backcord_core::application::{Action, ScheduleAction};
    let (mut app, _folder) = preview();
    app.layout.prefs.secret_guard = Some(true);
    // The message added to what's forwarded.
    let own = app
        .client
        .state()
        .messages
        .iter()
        .find(|message| message.own)
        .expect("a message of one's own")
        .item
        .clone();
    app.client.dispatch(Action::StartForward(own));
    let first = app
        .client
        .state()
        .forward_places()
        .first()
        .map(|room| room.id.clone())
        .expect("somewhere to forward to");
    let forward = |app: &mut App, event| {
        let _ = app.update(Message::Forward(event));
    };
    forward(&mut app, crate::forward::Event::Choose(first));
    forward(
        &mut app,
        crate::forward::Event::Note("password: hunter2!".into()),
    );
    forward(&mut app, crate::forward::Event::Send);
    assert!(shows(&app, "This message may contain a secret"));
    assert!(app.client.state().forwarding.is_some(), "not forwarded yet");
    let _ = app.update(Message::Sendguard(Event::Back));
    assert!(app.sendguard.ask.is_none());
    assert!(app.client.state().forwarding.is_some(), "still open");
    forward(&mut app, crate::forward::Event::Send);
    let _ = app.update(Message::Sendguard(Event::Proceed));
    assert!(app.sendguard.ask.is_none());
    assert!(app.client.state().forwarding.is_none(), "forwarded");
    // A message as it's scheduled, which Discord's channels offer.
    let (mut app, _folder) = in_general(0);
    app.layout.prefs.secret_guard = Some(true);
    let written = "pwd=Tr0ub4dor";
    crate::composer::replace_text(
        &mut app,
        crate::composer::Writing::Draft,
        written.into(),
        written.len(),
    );
    let schedule = |app: &mut App, action| {
        let _ = app.update(Message::Composing(crate::composing::Event::Schedule(
            action,
        )));
    };
    schedule(&mut app, ScheduleAction::Open);
    assert!(app.client.state().scheduled.dialog.is_some());
    schedule(&mut app, ScheduleAction::In(60));
    schedule(&mut app, ScheduleAction::Set);
    assert!(app.sendguard.ask.is_some(), "asked as it's scheduled");
    assert!(app.client.state().scheduled.list.is_empty());
    let _ = app.update(Message::Sendguard(Event::Proceed));
    assert!(app.sendguard.ask.is_none());
    assert_eq!(app.client.state().scheduled.list.len(), 1, "scheduled");
}

#[test]
fn a_role_mentioned_asks_with_what_is_known_of_its_members() {
    let (mut app, _folder) = in_general(0);
    super::change(&mut app, |state| {
        state.mention_groups = vec![backcord_core::chat::MentionGroup {
            name: "Mods".into(),
            mention: "<@&20>".into(),
            color: None,
            channel: false,
            voice: false,
        }];
    });
    app.layout.prefs.confirm_mentions = Some(true);
    // Roles aren't asked about unless set to.
    enter(&mut app, "ping @Mods");
    assert_eq!(held(&app), ["ping @Mods"]);
    app.layout.prefs.confirm_mentions_roles = Some(true);
    enter(&mut app, "again @Mods");
    assert!(shows(&app, "This message mentions @Mods."));
    assert!(shows(
        &app,
        "How many members @Mods has isn't known: the member list isn't loaded."
    ));
    let _ = app.update(Message::Sendguard(Event::Back));
    // Past the number written, only roles with more loaded members ask.
    app.layout.prefs.confirm_mentions_roles_over = Some("5".into());
    let _ = app.update(Message::Write(crate::composer::Event::Field(
        crate::composer::Writing::Draft,
        crate::field::Event::Send,
    )));
    assert!(app.sendguard.ask.is_none());
    assert_eq!(held(&app).len(), 2, "it went on");
}

/// Secret Guard can't ask over a notification: a reply from one with what
/// seems a secret in it isn't sent, and says why; one without goes.
#[test]
fn secret_guard_keeps_a_secret_out_of_a_reply_from_a_notification() {
    let (mut app, _folder) = preview();
    app.layout.prefs.secret_guard = Some(true);
    let room = app
        .client
        .state()
        .selected
        .clone()
        .expect("a conversation open");
    let reply = |app: &mut App, text: &str| {
        let _ = app.update(Message::Shell(crate::shell::Event::Heard(
            crate::desktop::Heard::Replied {
                room: room.clone(),
                text: text.into(),
            },
        )));
    };
    let written = format!("here {TOKEN}");
    reply(&mut app, &written);
    assert!(!sent(&app, &written));
    assert_eq!(
        app.client.state().notice.as_deref(),
        Some(
            "Not sent: Secret Guard found what seems a secret in it. Send it from the conversation."
        )
    );
    reply(&mut app, "plain words");
    assert!(sent(&app, "plain words"));
}
