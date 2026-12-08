//! Quick Delete's key, Send Timestamps' dialog and key, and Game Activity
//! Toggle's gamepad.

use iced::keyboard::{self, Key, key};

use super::{change, preview, shows};
use crate::{
    app::{App, Message},
    composer::Writing,
    pictures::Icon,
    quick_tools::Event,
    settings::QuickSetting as Setting,
};

/// Turns one on or off as its card or switch in Settings does, Settings
/// closed again after.
fn set(app: &mut App, setting: Setting) {
    let _ = app.update(Message::Settings(crate::settings::Event::Open(
        crate::settings::Section::Extras,
    )));
    let _ = app.update(Message::Settings(crate::settings::Event::Pref(
        crate::settings::Pref::QuickTools(setting),
    )));
    let _ = app.update(Message::Key(
        Key::Named(key::Named::Escape),
        keyboard::Modifiers::empty(),
    ));
    assert!(!app.win.settings.is_open(), "Settings closed");
}

fn newest_own(app: &App) -> Option<String> {
    app.timeline
        .messages
        .iter()
        .rev()
        .find(|message| message.own && message.can_delete && !message.deleted)
        .map(|message| message.item.clone())
}

#[test]
fn quick_delete_deletes_ones_newest_message_at_once() {
    let (mut app, _folder) = preview();
    let press = |app: &mut App| {
        let _ = app.update(Message::Key(
            Key::Named(key::Named::Delete),
            keyboard::Modifiers::CTRL | keyboard::Modifiers::SHIFT,
        ));
    };
    let item = newest_own(&app).expect("one's own message");
    press(&mut app);
    assert_eq!(newest_own(&app), Some(item.clone()), "off, as it starts");

    set(&mut app, Setting::QuickDelete(true));
    assert_eq!(app.layout.prefs.quick_delete, Some(true));
    press(&mut app);
    assert!(
        app.client.state().confirm_delete.is_none(),
        "it isn't asked about"
    );
    let gone = app
        .client
        .state()
        .message(&item)
        .is_none_or(|message| message.deleted);
    assert!(gone, "the key deleted it");
    assert_ne!(newest_own(&app), Some(item));
    set(&mut app, Setting::QuickDelete(false));
}

#[test]
fn send_timestamps_inserts_the_timestamp_chosen() {
    use backcord_core::{
        application::{Action, Navigation},
        chat::Event as ChatEvent,
    };
    let (mut app, _folder) = super::server::discord_server(0, |_, _| {});
    app.client
        .dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.client
        .dispatch(Action::SelectRoom("discord:10:11".into()));
    app.client.apply(ChatEvent::Timeline {
        room: "discord:10:11".into(),
        messages: Vec::new(),
    });
    let _ = app.sync();
    assert!(
        crate::quick_tools::composer_button(app.ctx(), true).is_none(),
        "off, as it starts"
    );
    set(&mut app, Setting::SendTimestamps(true));
    assert!(crate::quick_tools::composer_button(app.ctx(), true).is_some());

    let _ = app.update(Message::QuickTools(Event::Open));
    assert!(app.stamp.is_some());
    let _ = app.update(Message::QuickTools(Event::Date("2026-12-07".into())));
    let _ = app.update(Message::QuickTools(Event::Time("15:30".into())));
    assert!(shows(&app, "Insert a Timestamp"));
    assert!(shows(&app, "Long date and time"));
    assert!(shows(&app, "Relative"));
    let seconds =
        backcord_core::quick_tools::local_seconds("2026-12-07", "15:30").expect("the moment");
    assert!(
        shows(&app, &format!("<t:{seconds}:F>")),
        "the default style"
    );
    let _ = app.update(Message::QuickTools(Event::Style(0)));
    assert!(shows(&app, &format!("<t:{seconds}:t>")));

    // What doesn't read can't go in.
    let _ = app.update(Message::QuickTools(Event::Time("25:99".into())));
    assert!(shows(
        &app,
        "Enter a date as YYYY-MM-DD and a time as HH:MM."
    ));
    let _ = app.update(Message::QuickTools(Event::Insert));
    assert!(app.stamp.is_some(), "Insert waits for a time that reads");

    let _ = app.update(Message::QuickTools(Event::Time("15:30".into())));
    let _ = app.update(Message::QuickTools(Event::Insert));
    assert!(app.stamp.is_none(), "it closes");
    assert!(
        app.client
            .state()
            .draft()
            .contains(&format!("<t:{seconds}:t>")),
        "the timestamp went in the draft"
    );

    // Escape closes it.
    let _ = app.update(Message::QuickTools(Event::Open));
    let _ = app.update(Message::Key(
        Key::Named(key::Named::Escape),
        keyboard::Modifiers::empty(),
    ));
    assert!(app.stamp.is_none());
}

#[test]
fn written_times_turn_into_timestamps_only_on_the_key() {
    let (mut app, _folder) = preview();
    let alt_t = |app: &mut App| {
        let _ = app.update(Message::Key(
            Key::Character("t".into()),
            keyboard::Modifiers::ALT,
        ));
    };
    crate::composer::replace_text(&mut app, Writing::Draft, "see you at 15:30".into(), 16);
    set(&mut app, Setting::SendTimestamps(true));
    alt_t(&mut app);
    assert!(
        app.client.state().draft().starts_with("see you at 15:30"),
        "nothing changes by itself, nor on the key while it's off"
    );
    crate::composer::replace_text(&mut app, Writing::Draft, "see you at 15:30".into(), 16);
    set(&mut app, Setting::TimestampKeys(true));
    alt_t(&mut app);
    let draft = app.client.state().draft();
    assert!(
        draft.starts_with("see you at <t:") && draft.ends_with(":t>"),
        "{draft}"
    );
    set(&mut app, Setting::TimestampKeys(false));
    set(&mut app, Setting::SendTimestamps(false));
}

#[test]
fn the_gamepad_shares_the_game_or_stops() {
    let (mut app, _folder) = preview();
    assert!(
        crate::quick_tools::game_button(app.ctx(), true).is_none(),
        "off, as it starts"
    );
    set(&mut app, Setting::GameActivityToggle(true));
    assert!(
        crate::quick_tools::game_button(app.ctx(), false).is_none(),
        "only with Discord linked"
    );
    change(&mut app, |state| {
        state.preview = false;
        state.discord_user = Some("42".into());
        state.discord_show_game = true;
    });
    let (icon, ..) = crate::quick_tools::game_button(app.ctx(), true).expect("the gamepad");
    assert_eq!(icon, Icon::Gamepad);
    let _ = app.update(Message::QuickTools(Event::ToggleGame));
    assert!(!app.client.state().discord_show_game, "it stops sharing");
    let (icon, _, off, _) = crate::quick_tools::game_button(app.ctx(), true).expect("the gamepad");
    assert_eq!(icon, Icon::GamepadOff, "struck through");
    assert!(off);
}
