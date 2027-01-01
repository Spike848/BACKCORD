//! Channel Peek and Mouse Gestures (`ways_around.rs`), off until turned on.

use backcord_core::chat::{Command, DiscordCommand, Event as CoreEvent, InboxMessage};
use iced::{Point, keyboard::Modifiers, mouse};

use super::{interact, preview, server::discord_server, shows};
use crate::{
    app::{App, Message},
    settings::ways_around_page::WaysAround,
    sidebar::Event as Side,
    ways_around::Event,
    widgets::Stroke,
};

fn turn_on(app: &mut App, plugin: WaysAround) {
    app.layout.prefs.mw1_on.insert(plugin.key().into(), true);
}

/// A server with two text channels, the first open.
fn two_channels() -> (App, tempfile::TempDir) {
    let (mut app, folder) = discord_server(0, |server, _| {
        let mut second = server.text_channels[0].clone();
        second.id = "12".into();
        second.name = "news".into();
        server.text_channels.push(second);
    });
    use backcord_core::application::{Action, Navigation};
    app.client
        .dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.client
        .dispatch(Action::SelectRoom("discord:10:11".into()));
    app.shell.focused = true;
    let _ = app.sync();
    (app, folder)
}

/// How many times a room was looked into.
fn asked(app: &App) -> usize {
    app.client
        .sent
        .iter()
        .filter(|command| matches!(command, Command::Discord(DiscordCommand::Peek { .. })))
        .count()
}

/// The pointer rests on the second channel with Alt held.
fn rest(app: &mut App) {
    let _ = app.update(Message::Side(Side::Point("discord:10:12".into(), true)));
    let _ = app.update(Message::Modifiers(Modifiers::ALT));
    let _ = app.update(Message::WaysAround(Event::Rested(app.ways.wait)));
}

#[test]
fn a_channel_shows_while_alt_is_held_and_leaves_no_trace() {
    let (mut app, _folder) = two_channels();
    rest(&mut app);
    assert_eq!(asked(&app), 0, "off");
    let _ = app.update(Message::Modifiers(Modifiers::empty()));

    turn_on(&mut app, WaysAround::ChannelPeek);
    let open = app.client.state().selected.clone();
    rest(&mut app);
    assert_eq!(asked(&app), 1);
    assert!(shows(&app, "Loading…"));
    app.client.apply(CoreEvent::Peeked {
        room: "discord:10:12".into(),
        result: Ok(vec![InboxMessage {
            id: "900".into(),
            room: "discord:10:12".into(),
            author: "Someone Peeked".into(),
            author_id: "77".into(),
            text: "hello".into(),
            ..Default::default()
        }]),
    });
    let _ = app.sync();
    assert!(shows(&app, "Someone Peeked"));
    let _ = app.update(Message::Modifiers(Modifiers::empty()));
    assert!(!shows(&app, "Someone Peeked"), "let go");
    assert_eq!(app.client.state().selected, open);
}

#[test]
fn a_short_hold_the_open_channel_or_another_key_asks_for_nothing() {
    let (mut app, _folder) = two_channels();
    turn_on(&mut app, WaysAround::ChannelPeek);
    // Let go before the pointer rested.
    let _ = app.update(Message::Side(Side::Point("discord:10:12".into(), true)));
    let _ = app.update(Message::Modifiers(Modifiers::ALT));
    let wait = app.ways.wait;
    let _ = app.update(Message::Modifiers(Modifiers::empty()));
    let _ = app.update(Message::WaysAround(Event::Rested(wait)));
    // With another key held too.
    let both = Modifiers::ALT | Modifiers::CTRL;
    let _ = app.update(Message::Modifiers(both));
    let _ = app.update(Message::WaysAround(Event::Rested(app.ways.wait)));
    let _ = app.update(Message::Modifiers(Modifiers::empty()));
    // On the channel that's open.
    let _ = app.update(Message::Side(Side::Point("discord:10:11".into(), true)));
    let _ = app.update(Message::Modifiers(Modifiers::ALT));
    let _ = app.update(Message::WaysAround(Event::Rested(app.ways.wait)));
    assert_eq!(asked(&app), 0);
}

#[test]
fn a_stroke_to_the_left_goes_back_and_only_while_its_on() {
    let (mut app, _folder) = preview();
    let first = app.client.state().selected.clone();
    let second = app
        .client
        .state()
        .rooms
        .iter()
        .find(|room| room.has_text() && !room.voice && Some(&room.id) != first.as_ref())
        .map(|room| room.id.clone())
        .expect("another chat");
    app.client
        .dispatch(backcord_core::application::Action::SwitchTo(second.clone()));
    let _ = app.sync();
    let draw = |app: &mut App| {
        interact(app, |ui| {
            let right = mouse::Button::Right;
            ui.point_at(Point::new(700.0, 300.0));
            ui.simulate([iced::Event::Mouse(mouse::Event::ButtonPressed(right))]);
            let position = Point::new(560.0, 310.0);
            ui.point_at(position);
            ui.simulate([
                iced::Event::Mouse(mouse::Event::CursorMoved { position }),
                iced::Event::Mouse(mouse::Event::ButtonReleased(right)),
            ]);
        });
        app.win.menu = None;
    };
    draw(&mut app);
    assert_eq!(app.client.state().selected, Some(second), "off");
    turn_on(&mut app, WaysAround::MouseGestures);
    draw(&mut app);
    assert_eq!(app.client.state().selected, first);
    // Under Settings nothing moves.
    let _ = app.update(Message::Settings(crate::settings::Event::Reopen));
    let _ = app.update(Message::WaysAround(Event::Drawn(Stroke::Right)));
    assert_eq!(app.client.state().selected, first);
}

/// Under Stream Proof the messages are hidden on this screen: the peek's too.
#[test]
fn a_peek_shows_nothing_while_stream_proof_hides_messages() {
    let (mut app, _folder) = two_channels();
    turn_on(&mut app, WaysAround::ChannelPeek);
    app.stream_proof.active = true;
    assert!(app.stream_hidden());
    rest(&mut app);
    assert_eq!(asked(&app), 0);
}
