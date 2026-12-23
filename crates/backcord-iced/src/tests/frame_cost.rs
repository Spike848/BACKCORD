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
fn busy() -> (App, tempfile::TempDir) {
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
