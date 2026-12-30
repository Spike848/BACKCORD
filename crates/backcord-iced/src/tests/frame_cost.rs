//! What a frame costs on a large account: the window's tree built
//! (`App::view`), laid out, and a message handled before it, measured
//! rather than checked. Run with `cargo test -p backcord-iced --lib
//! frame_cost -- --ignored --nocapture`, or under `perf`.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use backcord_core::application::{Action, Navigation};
use iced_test::Simulator;

use super::{change, search_speed::crowded};
use crate::app::{App, Message};

/// The median and the slowest of `rounds` runs of `work`.
fn measured(rounds: usize, mut work: impl FnMut()) -> (Duration, Duration) {
    let mut times: Vec<Duration> = (0..rounds)
        .map(|_| {
            let started = Instant::now();
            work();
            started.elapsed()
        })
        .collect();
    times.sort();
    (times[times.len() / 2], times[times.len() - 1])
}

/// The crowded account with 300 messages in the open conversation, each
/// a little different, as a busy channel's are.
pub(super) fn busy() -> (App, tempfile::TempDir) {
    let (mut app, folder) = crowded();
    change(&mut app, |state| {
        let last = (**state.messages.last().expect("a message")).clone();
        let mut messages = (*state.messages).clone();
        for at in 0..300 {
            let mut message = last.clone();
            message.id = format!("busy-{at}");
            message.item = format!("busy-{at}");
            message.body = format!(
                "Message {at}: the ferry leaves at nine, bring the big one and **the map** <:{}:1> {}",
                at % 7,
                "and some more words ".repeat(at % 5)
            );
            messages.push(Arc::new(message));
        }
        state.messages = Arc::new(messages);
    });
    let _ = app.sync();
    (app, folder)
}

#[test]
#[ignore = "measures what a frame costs; run it by name with --ignored --nocapture"]
fn frame_cost() {
    let (mut app, _folder) = busy();
    let rounds = std::env::var("FRAME_ROUNDS")
        .ok()
        .and_then(|rounds| rounds.parse().ok())
        .unwrap_or(60);
    let frame = app.shell.frame;
    let view = measured(rounds, || drop(app.view()));
    let laid_out = measured(rounds, || {
        drop(Simulator::with_size(
            iced::Settings::default(),
            frame,
            app.view(),
        ));
    });
    let handled = measured(rounds, || drop(app.update(Message::Nothing)));
    let synced = measured(rounds, || drop(app.sync()));
    // One more unread message in a server that isn't on screen, as a busy
    // account gets many times a second: in the DMs, then in a server.
    let elsewhere = |app: &mut App| {
        let mut unread = 1;
        measured(rounds, || {
            unread += 1;
            let state = &mut app.client.app.state;
            let room = state.rooms.last_mut().expect("a channel");
            Arc::make_mut(room).unread = unread;
            state.list_changes += 1;
            drop(app.sync());
        })
    };
    let unread_in_dms = elsewhere(&mut app);
    app.client
        .dispatch(Action::Navigate(Navigation::Server("discord:g0".into())));
    let _ = app.sync();
    let unread_in_server = elsewhere(&mut app);
    eprintln!("frame on a large account ({rounds} rounds; median, slowest):");
    for (what, (median, slowest)) in [
        ("view", view),
        ("view + layout", laid_out),
        ("update(Nothing)", handled),
        ("sync", synced),
        ("unread, in DMs", unread_in_dms),
        ("unread, server", unread_in_server),
    ] {
        eprintln!("  {what:<16} {median:>12?} {slowest:>12?}");
    }
}

/// `count` messages for the room `room`, as mixed as a busy channel's: plain
/// ones, Markdown, custom emoji, links, code, and cards of an app.
fn mixed(app: &App, room: &str, count: usize) -> crate::app::Messages {
    use backcord_core::chat::{ChatMessage, CustomEmoji, Embed, EmbedField};
    let last = (**app.client.state().messages.last().expect("a message")).clone();
    let field = |at: usize| EmbedField {
        name: format!("Field {at}"),
        name_mentions: Vec::new(),
        value: "**Nine** o'clock, at [the pier](https://example.com/pier)".into(),
        value_mentions: Vec::new(),
        inline: at.is_multiple_of(2),
    };
    let messages = (0..count)
        .map(|at| {
            let words = "and some more words ".repeat(at % 9);
            let body = match at % 8 {
                0 | 1 => format!("Message {at}: the ferry leaves at nine {words}"),
                2 => format!("**Message {at}** with _marks_, ~~more~~ and ||one hidden|| {words}"),
                3 => format!("Look, :pog: 😀 {words} :pog:"),
                4 => format!("https://example.com/{at}/page?q=ferry {words}"),
                5 => format!("```rust\nfn at() -> usize {{ {at} }}\n```\n{words}"),
                6 => format!("> as said\n- one\n- two\n- three {words}"),
                _ => String::new(),
            };
            Arc::new(ChatMessage {
                id: format!("{room}-mixed-{at}"),
                item: format!("{room}-mixed-{at}"),
                formatted: at % 8 > 1,
                body,
                emoji: if at % 8 == 3 {
                    vec![CustomEmoji {
                        text: ":pog:".into(),
                        id: "6000".into(),
                        animated: false,
                        usable: true,
                        picture: "https://cdn.discordapp.com/emojis/6000.png?size=64".into(),
                    }]
                } else {
                    Vec::new()
                },
                embeds: if at % 8 == 7 {
                    vec![Embed {
                        title: format!("Departures {at}"),
                        description: format!("The **next** ones: `nine`, ten. {words}"),
                        fields: (0..4).map(field).collect(),
                        ..Default::default()
                    }]
                } else {
                    Vec::new()
                },
                timestamp: last.timestamp + at as u64 * 400,
                ..last.clone()
            })
        })
        .collect();
    Arc::new(messages)
}

/// What going from one room to another costs before its first frame:
/// `App::sync` alone, between two rooms of 200 mixed messages and between the
/// same two with one message each, which is what the rest of a switch takes;
/// then the parts of it that grow with the messages, by themselves: the rows
/// (looks and heights), the looks, and the text laid out in them (`body_of`),
/// of all 200 and of the last 30, about what shows.
#[test]
#[ignore = "measures what opening a room costs; run it by name with --ignored --nocapture"]
fn switch_cost() {
    let (mut app, _folder) = crowded();
    let rooms = ["games", "general"];
    let switched = |app: &mut App, count: usize| {
        let messages = rooms.map(|room| mixed(app, room, count));
        let mut times: Vec<Duration> = (0..60)
            .map(|round| {
                app.client
                    .dispatch(Action::SelectRoom(rooms[round % 2].into()));
                let state = &mut app.client.app.state;
                state.messages = messages[round % 2].clone();
                state.room_ready = true;
                let started = Instant::now();
                drop(app.sync());
                let took = started.elapsed();
                assert_eq!(app.timeline.looks.len(), count, "the room's own rows");
                took
            })
            .collect();
        times.sort();
        (times[times.len() / 2], times[times.len() - 1])
    };
    let one = switched(&mut app, 1);
    let whole = switched(&mut app, 200);
    let messages = app.timeline.messages.clone();
    let none = crate::app::Messages::default();
    let rows = measured(60, || {
        drop(app.measured_rows(crate::sync::Measuring {
            old: &none,
            old_looks: &[],
            old_heights: &[],
            messages: &messages,
            marks: crate::timeline::Marks::default(),
            width: app.timeline.width,
            edge: 0.0,
            edge_changed: true,
            foot: 0.0,
        }));
    });
    let body = |message: &backcord_core::chat::ChatMessage| {
        Arc::new(crate::timeline::body_of(message, 0, 0, 0, |_| false))
    };
    let looks = measured(60, || {
        drop(crate::timeline::row_looks(
            &messages,
            crate::timeline::Marks::default(),
            crate::timeline::Clock::default(),
            |_| None,
            |index| body(&messages[index]),
            |_| None,
        ));
    });
    let bodies = measured(60, || {
        messages.iter().for_each(|message| drop(body(message)));
    });
    let near = measured(60, || {
        messages[170..]
            .iter()
            .for_each(|message| drop(body(message)));
    });
    eprintln!("another room opened (60 rounds; median, slowest):");
    for (what, (median, slowest)) in [
        ("sync, 1 message", one),
        ("sync, 200 messages", whole),
        ("rows of 200", rows),
        ("looks of 200", looks),
        ("body_of, 200", bodies),
        ("body_of, last 30", near),
    ] {
        eprintln!("  {what:<18} {median:>12?} {slowest:>12?}");
    }
}

/// The Friends page with 1,000 friends on that account, a few of them in
/// voice: its view with the list's lines kept, with them made again at each
/// (as every view made them once), and after one friend's presence.
#[test]
#[ignore = "measures what the Friends page costs; run it by name with --ignored --nocapture"]
fn friends_cost() {
    use backcord_core::{
        application::DmScreen,
        chat::{Friend, Presence, VoicePerson},
    };
    let (mut app, _folder) = crowded();
    change(&mut app, |state| {
        state.friends = (0..1000)
            .map(|at| Friend {
                id: format!("f{at}"),
                name: format!("{} {at}", ["Ann", "bea", "Zoë", "Marlo"][at % 4]),
                nickname: None,
                avatar: None,
                decoration: None,
                presence: Some(Presence::Online),
                activity: None,
                activities: Default::default(),
                since: None,
            })
            .collect();
        let voice = state.rooms.iter_mut().filter(|room| room.voice);
        for (at, room) in voice.enumerate() {
            Arc::make_mut(room).people = (0..5)
                .map(|person| VoicePerson {
                    id: format!("f{}", at * 5 + person),
                    name: "In voice".into(),
                    ..Default::default()
                })
                .collect();
        }
    });
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    app.client.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    let _ = app.sync();
    assert_eq!(crate::friends::dm_screen(&app), Some(DmScreen::Friends));
    let anew = measured(200, || {
        app.friends.lines.forget();
        drop(app.view());
    });
    let kept = measured(200, || drop(app.view()));
    let mut around = true;
    let presence = measured(200, || {
        around = !around;
        let state = &mut app.client.app.state;
        state.friends[500].presence = Some(if around {
            Presence::Online
        } else {
            Presence::Idle
        });
        state.friends_moved();
        drop(app.sync());
        drop(app.view());
    });
    eprintln!("Friends page, 1,000 friends (median, slowest):");
    for (what, (median, slowest)) in [
        ("view, list anew", anew),
        ("view, list kept", kept),
        ("a presence", presence),
    ] {
        eprintln!("  {what:<16} {median:>12?} {slowest:>12?}");
    }
}

/// The emoji picker over the window, its grid as many emoji as show, most
/// of them servers' own.
#[test]
#[ignore = "measures what the picker costs; run it by name with --ignored --nocapture"]
fn picker_cost() {
    use backcord_core::{backcord_discord::ready, chat::Picture};

    let (mut app, _folder) = super::server::discord_server(0, |server, _| {
        server.emojis = Arc::new(
            (0..200)
                .map(|at| ready::Emoji {
                    id: format!("{}", 6000 + at),
                    name: format!("emoji{at}"),
                    animated: at % 2 == 0,
                    available: true,
                })
                .collect(),
        );
    });
    app.layout.prefs.animate = crate::layout::Animate::Always;
    let bare = measured(200, || drop(app.view()));
    let _ = app.update(Message::OpenPicker(
        crate::picker::Target::Composer,
        crate::picker::Tab::Emoji,
    ));
    let without = measured(200, || drop(app.view()));
    let sets = app.client.app.emoji_sets();
    let moving = super::animated_emoji();
    change(&mut app, |state| {
        for emoji in sets.into_iter().flat_map(|set| set.emoji) {
            let still = Arc::new(Picture {
                width: 64,
                height: 64,
                rgba: backcord_core::chat::Pixels::new(64, 64, vec![200; 64 * 64 * 4]),
                ..Default::default()
            });
            let picture = if emoji.animated {
                moving.clone()
            } else {
                still
            };
            state.pictures.insert(emoji.picture, picture);
        }
    });
    app.layout.prefs.animate = crate::layout::Animate::Never;
    let still = measured(1, || drop(app.view()));
    let stills = measured(5, || drop(app.view()));
    println!("still: first {still:?}, then {stills:?}");
    app.layout.prefs.animate = crate::layout::Animate::Always;
    let first = measured(1, || drop(app.view()));
    let after = measured(200, || drop(app.view()));
    println!(
        "no picker {bare:?}, no pictures {without:?}, their first view {first:?}, after {after:?}"
    );
    let rounds = std::env::var("PICKER_ROUNDS")
        .ok()
        .and_then(|rounds| rounds.parse().ok());
    measured(rounds.unwrap_or(1), || drop(app.view()));
}
