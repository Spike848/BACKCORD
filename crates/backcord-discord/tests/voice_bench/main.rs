//! Two people in a call, both BACKCORD's own connections, over a voice server
//! of the bench's on loopback (`server.rs`), each behind a line that can lose,
//! delay and reorder what passes (`line.rs`). It needs no Discord, no fake of
//! it, no microphone and no camera, so `cargo test -p backcord-discord --test
//! voice_bench` runs it anywhere, and so does the workspace's test run.
//!
//! The tests wait for things to happen, for up to [`PATIENCE`], and never
//! measure how long they took.

use std::{
    net::{IpAddr, Ipv4Addr},
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};

use backcord_discord::network;

mod line;
mod person;
mod picture;
mod practice;
mod server;

use line::{Line, Rough};
use person::{Person, Stream, Viewer};
use server::VoiceServer;

const GUILD: &str = "501";
const CHANNEL: &str = "502";
const ANN: u64 = 11;
const BOB: u64 = 12;

/// How long anything may take before the bench gives up on it.
const PATIENCE: Duration = Duration::from_secs(20);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Waits until `check` holds.
fn until(what: &str, mut check: impl FnMut() -> bool) {
    let started = Instant::now();
    while !check() {
        assert!(started.elapsed() < PATIENCE, "gave up waiting until {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Runs the test `name` in a process of its own, with `environment`, and
/// says so; in that process, which `mark` tells, it does nothing.
fn alone(name: &str, mark: &str, environment: &[(&str, &str)]) -> bool {
    if std::env::var_os(mark).is_some() {
        return false;
    }
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture", "--include-ignored"])
        .env(mark, "1")
        .envs(environment.iter().copied())
        .status()
        .unwrap();
    assert!(status.success(), "{status}");
    true
}

/// Waits until `listener` heard `frames` more of 20 ms of `speaker`.
fn until_heard(listener: &Person, speaker: u64, frames: u32) {
    let before = listener.heard(speaker).frames;
    until(&format!("{} hears {speaker}", listener.user), || {
        listener.heard(speaker).frames >= before + frames
    });
}

/// Waits until `viewer` is shown a newer picture than now.
fn until_shown(viewer: &Person) {
    let before = viewer.screen.latest();
    until(&format!("{} sees a new picture", viewer.user), || {
        viewer.screen.past(before)
    });
}

#[test]
fn two_people_hear_each_other() {
    let server = VoiceServer::start();
    let mut ann = Person::join(&server, ANN, BOB, Line::good());
    let mut bob = Person::join(&server, BOB, ANN, Line::good());
    ann.say(440.0);
    bob.say(880.0);
    until_heard(&ann, BOB, 100);
    until_heard(&bob, ANN, 100);
    // Each hears the other, not themselves or a mix.
    for (heard, said) in [(ann.heard(BOB), 880.0), (bob.heard(ANN), 440.0)] {
        assert!(
            (heard.pitch() / said - 1.0).abs() < 0.1,
            "{heard:?}, {said}"
        );
    }
    assert_eq!(ann.heard(ANN).frames + bob.heard(BOB).frames, 0);
    assert!(server.stats().voice >= 200, "{:?}", server.stats());
    ann.check();
    bob.check();
}

#[test]
fn voices_survive_loss_delay_and_reordering() {
    let server = VoiceServer::start();
    let rough = Rough {
        loss: 0.08,
        reordered: 0.05,
        delay: Duration::from_millis(30),
        jitter: Duration::from_millis(30),
    };
    let lines = [Line::new(1, rough), Line::new(2, rough)];
    let mut ann = Person::join(&server, ANN, BOB, lines[0].clone());
    let mut bob = Person::join(&server, BOB, ANN, lines[1].clone());
    ann.say(440.0);
    bob.say(880.0);
    ann.film();
    until_heard(&ann, BOB, 200);
    until_heard(&bob, ANN, 200);
    until_shown(&bob);
    for line in &lines {
        let (lost, held_back) = line.harm();
        assert!(lost > 0 && held_back > 0, "{lost} lost, {held_back} late");
    }
    until("a lost packet of the camera is sent again", || {
        server.stats().resent > 0
    });

    // Ann's line goes for a moment, and all of it comes back.
    lines[0].cut(true);
    std::thread::sleep(Duration::from_secs(1));
    lines[0].cut(false);
    until_heard(&ann, BOB, 50);
    until_heard(&bob, ANN, 50);
    until_shown(&bob);
    ann.check();
    bob.check();
}

#[test]
fn a_move_to_another_server_keeps_sound_and_camera() {
    let first = VoiceServer::start();
    let second = VoiceServer::start();
    let mut ann = Person::join(&first, ANN, BOB, Line::good());
    let mut bob = Person::join(&first, BOB, ANN, Line::good());
    ann.say(440.0);
    bob.say(880.0);
    ann.film();
    bob.film();
    let both_ways = |ann: &Person, bob: &Person| {
        until_heard(ann, BOB, 50);
        until_heard(bob, ANN, 50);
        until_shown(ann);
        until_shown(bob);
    };
    both_ways(&ann, &bob);

    // Discord ends Ann's connection there before it names the next; Bob's
    // goes on until he moves.
    first.close(ANN, 4022);
    ann.move_to(&second);
    bob.move_to(&second);
    both_ways(&ann, &bob);
    assert_eq!(second.stats().joined, 2);

    // And back, where nothing is left of before.
    ann.move_to(&first);
    bob.move_to(&first);
    both_ways(&ann, &bob);
    ann.screen.check();
    bob.check();
}

/// The network changes under Ann alone: the server hears nothing more from
/// where she was, and she connects again from where she is, while Bob, whom
/// it still answers, goes on. Pretending an address is only for a program
/// with a fake Discord, and for all of it, so the test runs itself again as
/// one, naming a fake that isn't there and that nothing here asks for.
#[test]
fn a_change_of_network_brings_sound_and_camera_back() {
    if alone(
        "a_change_of_network_brings_sound_and_camera_back",
        "BACKCORD_VOICE_BENCH_NETWORK",
        &[("BACKCORD_DISCORD_TEST_SERVER", "http://127.0.0.1:9")],
    ) {
        return;
    }
    let server = VoiceServer::start();
    let mut ann = Person::join(&server, ANN, BOB, Line::good());
    let mut bob = Person::join(&server, BOB, ANN, Line::good());
    ann.say(440.0);
    bob.say(880.0);
    ann.film();
    bob.film();
    let both_ways = || {
        until_heard(&ann, BOB, 50);
        until_heard(&bob, ANN, 50);
        until_shown(&ann);
        until_shown(&bob);
    };
    both_ways();
    server.deafen(ANN);
    network::pretend_address(Some(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 2))));
    network::nudge();
    until("Ann connects again", || server.stats().joined > 2);
    network::pretend_address(None);
    both_ways();
    assert_eq!(server.stats().joined, 3, "Bob's connection goes on");
    ann.check();
    bob.check();
}

#[test]
fn a_camera_toggled_a_hundred_times_always_shows_the_new_picture() {
    let server = VoiceServer::start();
    let mut ann = Person::join(&server, ANN, BOB, Line::good());
    let bob = Person::join(&server, BOB, ANN, Line::good());
    let mut film = ann.film();
    until("the first picture shows", || bob.screen.shows(film));
    for round in 0..100 {
        match round % 4 {
            // Off and on at once.
            0 => ann.stop_filming(),
            // Off long enough for Bob's tile to go.
            1 => {
                ann.stop_filming();
                until("Bob hears the camera is off", || !bob.told_of_a_camera());
            }
            // Another camera in place of the one filming.
            2 => {}
            // Off, on, off and on, faster than a picture crosses.
            _ => {
                ann.stop_filming();
                ann.film();
                ann.stop_filming();
            }
        }
        film = ann.film();
        until(&format!("film {film} shows, in round {round}"), || {
            bob.screen.shows(film)
        });
    }
    ann.check();
    bob.check();
}

/// The viewer stays while the streamer comes back each time on a connection
/// and SSRCs of its own; now and then a new viewer comes to a stream that
/// goes on.
#[test]
fn a_stream_restarted_a_hundred_times_never_freezes() {
    let server = VoiceServer::start();
    let rough = Rough {
        loss: 0.01,
        reordered: 0.02,
        ..Rough::default()
    };
    let (uplink, downlink) = (Line::new(3, rough), Line::new(4, rough));
    let mut viewer = Viewer::watch(&server, BOB, ANN, &downlink);
    for film in 1..=100 {
        let _stream = Stream::start(&server, ANN, &uplink, film, false);
        until(&format!("stream {film} shows"), || {
            viewer.screen.shows(film)
        });
        if film % 20 == 0 {
            viewer.screen.check();
            viewer = Viewer::watch(&server, BOB, ANN, &downlink);
            until(&format!("a new viewer sees stream {film}"), || {
                viewer.screen.shows(film)
            });
        }
    }
    viewer.screen.check();
}

/// A picture lost, and then the keyframe sent for it too, soon after: the
/// second loss was forgotten, as a keyframe had been asked for less than half
/// a second before. On a screen that changes no more nothing said so again,
/// and the old picture stayed.
#[test]
fn a_still_screens_picture_lost_twice_is_asked_for_again() {
    let server = VoiceServer::start();
    let line = Line::good();
    let viewer = Viewer::watch(&server, BOB, ANN, &line);
    let stream = Stream::start(&server, ANN, &line, 1, true);
    until("the stream shows", || viewer.screen.shows(1));
    // Past the keyframes a viewer asks for as it comes.
    std::thread::sleep(Duration::from_millis(1200));
    let before = viewer.screen.latest();
    server.spoil(BOB, 2);
    stream.change();
    until("the changed screen shows", || viewer.screen.past(before));
    assert_eq!(server.stats().spoiled, 2);
    viewer.screen.check();
}

/// A camera's pictures held up on the way, its last keyframe among them, all
/// coming at once after it was turned off and on: more than 32 in a row
/// behind the new camera's were taken for a camera numbering anew, and the old
/// pictures played over the new.
#[test]
fn an_old_cameras_late_pictures_never_show_over_the_new_ones() {
    let server = VoiceServer::start();
    let mut ann = Person::join(&server, ANN, BOB, Line::good());
    let bob = Person::join(&server, BOB, ANN, Line::good());
    // Something always goes through the server.
    ann.say(440.0);
    ann.film();
    until_shown(&bob);
    practice::an_old_keyframe_comes_late(&server, &mut ann, &bob);
    // Past the time a missing packet is waited for.
    std::thread::sleep(Duration::from_millis(500));
    until_shown(&bob);
    ann.check();
    bob.check();
}
