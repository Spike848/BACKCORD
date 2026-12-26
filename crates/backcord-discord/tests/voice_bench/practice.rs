//! The practice call: rounds of all that happens to a call, one after another
//! in one process, with two people who talk, film and stream over bad lines.
//! After each round nobody was heard twice or in one ear, no picture stayed
//! frozen, the sound was back in time every time, and the memory, the open
//! files and the threads are as they were.
//!
//! The normal tests run [`ROUNDS`] short ones. `scripts/practice-call MINUTES`
//! runs long ones for as long as asked and keeps a table of them: see
//! docs/client/tests.md.

use std::{
    alloc::{GlobalAlloc, Layout, System},
    io::Write as _,
    sync::atomic::{AtomicIsize, Ordering::Relaxed},
    time::{Duration, Instant},
};

use backcord_discord::spatial;

use crate::{
    ANN, BOB, alone,
    line::{Line, Rough},
    person::{Person, Stream, Viewer},
    server::VoiceServer,
    until, until_shown,
};

/// How soon someone is heard again whatever happened to the call, and the
/// voice that has to come for it to count.
const BACK: Duration = Duration::from_secs(5);
const VOICE: u32 = 15;

/// The rounds the normal tests run, and how often each turns the camera and
/// the stream off and on; a long run's do it a hundred times each.
const ROUNDS: u32 = 4;
const TURNS: u32 = 25;
const LONG_TURNS: u32 = 100;

/// How many minutes to go on for, and the file its table is added to.
const MINUTES: &str = "BACKCORD_PRACTICE_MINUTES";
const REPORT: &str = "BACKCORD_PRACTICE_REPORT";

/// What a round may leave behind: the heap grows by about 500 KB as the
/// tables that keep the last so many of something fill, and stays there from
/// the twentieth long round on.
const HEAP_SLACK: isize = 1024 * 1024;
const HANDLES_SLACK: usize = if cfg!(windows) { 16 } else { 2 };

/// The bytes allocated and not freed, whoever asked for them in Rust.
struct Counting;

static LIVE: AtomicIsize = AtomicIsize::new(0);

// SAFETY: every call goes straight to the system allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        LIVE.fetch_add(layout.size() as isize, Relaxed);
        // SAFETY: the caller keeps GlobalAlloc's contract, which this passes on.
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size() as isize, Relaxed);
        // SAFETY: the caller keeps GlobalAlloc's contract, which this passes on.
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        LIVE.fetch_add(size as isize - layout.size() as isize, Relaxed);
        // SAFETY: the caller keeps GlobalAlloc's contract, which this passes on.
        unsafe { System.realloc(ptr, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The files, sockets and, on Windows, threads and all else this process has
/// open; and its threads, where they're counted apart.
#[cfg(windows)]
fn held() -> (usize, usize) {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn GetProcessHandleCount(process: *mut std::ffi::c_void, count: *mut u32) -> i32;
    }
    let mut count = 0;
    // SAFETY: this process's own handle needs no closing, and the count is
    // written in `count`, which outlives the call.
    unsafe { GetProcessHandleCount(GetCurrentProcess(), &raw mut count) };
    (count as usize, 0)
}

#[cfg(not(windows))]
fn held() -> (usize, usize) {
    let count = |path| std::fs::read_dir(path).map_or(0, Iterator::count);
    (count("/proc/self/fd"), count("/proc/self/task"))
}

/// The longest each thing took to come back, for the table.
#[derive(Default)]
struct Took(Vec<(&'static str, Duration)>);

impl Took {
    /// Waits until each of `pairs` hears the other's voice again, in stereo
    /// and once, within [`BACK`] of what just happened.
    fn heard_again(&mut self, what: &'static str, pairs: &[(&Person, u64)]) {
        let started = Instant::now();
        let before: Vec<_> = pairs.iter().map(|(who, of)| who.heard(*of)).collect();
        until(what, || {
            pairs
                .iter()
                .zip(&before)
                .all(|((who, of), before)| who.heard(*of).frames >= before.frames + VOICE)
        });
        let took = started.elapsed();
        assert!(took < BACK, "{what}: the sound came back after {took:?}");
        self.0.push((what, took));
    }

    /// What `cell` says of each, as cells of the table.
    fn cells(&self, cell: impl Fn(&(&'static str, Duration)) -> String) -> String {
        let cells: Vec<String> = self.0.iter().map(cell).collect();
        cells.join(" | ")
    }
}

/// Fails if `who` heard `of` in one ear, or twice at once, or their call
/// ended, or a picture came out of turn.
fn heard_well(who: &Person, of: u64) {
    let heard = who.heard(of);
    assert!(heard.stereo * 10 >= heard.frames * 9, "one ear: {heard:?}");
    assert_eq!(heard.doubled, 0, "{of} heard twice: {heard:?}");
    who.check();
}

/// `ann`'s camera, on, has two new keyframes and what follows each held up on
/// the way to `bob`, and goes off and on; the new camera shows, and then the old
/// pictures come.
pub fn an_old_keyframe_comes_late(server: &VoiceServer, ann: &mut Person, bob: &Person) {
    server.hold(bob.user, true);
    // Another film starts with a keyframe.
    ann.film();
    until("the old pictures are held", || server.held(bob.user) > 40);
    ann.film();
    let before = server.held(bob.user);
    until("one more keyframe is", || {
        server.held(bob.user) > before + 10
    });
    ann.stop_filming();
    until("the camera is off", || !bob.told_of_a_camera());
    server.hold(bob.user, false);
    let film = ann.film();
    until("the new camera shows", || bob.screen.shows(film));
    server.release(bob.user);
    until_shown(bob);
}

/// The camera, off and on `turns` times in four ways.
fn turn_the_camera(ann: &mut Person, bob: &Person, turns: u32) {
    for turn in 0..turns {
        match turn % 4 {
            0 => ann.stop_filming(),
            1 => {
                ann.stop_filming();
                until("the camera is off", || !bob.told_of_a_camera());
            }
            2 => {}
            _ => {
                ann.stop_filming();
                ann.film();
                ann.stop_filming();
            }
        }
        let film = ann.film();
        until(&format!("film {film} shows, turn {turn}"), || {
            bob.screen.shows(film)
        });
    }
}

/// Bob's stream, started and stopped `turns` times while Ann watches.
fn turn_the_stream(server: &VoiceServer, lines: &[Line; 2], turns: u32) {
    let viewer = Viewer::watch(server, ANN, BOB, &lines[0]);
    for film in 1..=turns {
        let _stream = Stream::start(server, BOB, &lines[1], film, false);
        until(&format!("stream {film} shows"), || {
            viewer.screen.shows(film)
        });
    }
    viewer.screen.check();
}

/// One round, from two voice servers with nobody on them to none.
fn round(number: u32, turns: u32) -> Took {
    let mut took = Took::default();
    let first = VoiceServer::start();
    let second = VoiceServer::start();
    let rough = Rough {
        loss: 0.02,
        reordered: 0.02,
        delay: Duration::from_millis(15),
        jitter: Duration::from_millis(15),
    };
    let seed = u64::from(number) * 2;
    let lines = [Line::new(seed, rough), Line::new(seed + 1, rough)];
    let [ann_line, bob_line] = lines.clone();
    let mut ann = Person::join(&first, ANN, BOB, ann_line.clone());
    let mut bob = Person::join(&first, BOB, ANN, bob_line.clone());
    ann.say(440.0);
    bob.say(880.0);
    ann.film();
    bob.film();
    took.heard_again("join", &[(&ann, BOB), (&bob, ANN)]);

    std::thread::scope(|scope| {
        scope.spawn(|| turn_the_stream(&first, &lines, turns));
        turn_the_camera(&mut ann, &bob, turns);
    });
    an_old_keyframe_comes_late(&first, &mut ann, &bob);

    // Bob leaves and comes back.
    heard_well(&bob, ANN);
    let films = bob.films;
    drop(bob);
    let mut bob = Person::join(&first, BOB, ANN, bob_line);
    bob.films = films;
    bob.say(880.0);
    bob.film();
    took.heard_again("rejoin", &[(&ann, BOB), (&bob, ANN)]);

    let resumed = first.stats().resumed;
    first.cut(ANN);
    took.heard_again("cut socket", &[(&ann, BOB), (&bob, ANN)]);
    until("Ann's connection resumed", || {
        first.stats().resumed > resumed
    });
    until_shown(&ann);
    until_shown(&bob);

    // Discord moves the call to another server.
    ann.move_to(&second);
    bob.move_to(&second);
    took.heard_again("server move", &[(&ann, BOB), (&bob, ANN)]);
    until_shown(&ann);
    until_shown(&bob);

    // A moderator moves Ann: her connection ends before the next is named.
    second.close(ANN, 4014);
    ann.sent_off();
    ann.move_to(&second);
    took.heard_again("moderator's move", &[(&ann, BOB), (&bob, ANN)]);
    until_shown(&ann);
    until_shown(&bob);

    // Bob's computer sleeps, and all that came meanwhile waits for him.
    bob.sleep(Duration::from_secs(2));
    std::thread::sleep(Duration::from_secs(2));
    took.heard_again("sleep", &[(&ann, BOB), (&bob, ANN)]);
    until_shown(&bob);

    // Ann's account goes on from her phone: this call ends, and Bob hears
    // the phone alone.
    second.close(ANN, 4014);
    ann.sent_off();
    let mut phone = Person::join(&second, ANN, BOB, ann_line);
    phone.films = ann.films;
    phone.say(660.0);
    phone.film();
    took.heard_again("taken over", &[(&phone, BOB), (&bob, ANN)]);
    until_shown(&phone);
    heard_well(&ann, BOB);
    drop(ann);
    took.heard_again("old one left", &[(&phone, BOB), (&bob, ANN)]);
    heard_well(&phone, BOB);
    heard_well(&bob, ANN);
    took
}

/// Writes `line` in the report, when one is kept, and in the test's output.
fn tell(line: &str) {
    println!("{line}");
    if let Some(path) = std::env::var_os(REPORT) {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path);
        writeln!(file.expect("the report"), "{line}").expect("the report");
    }
}

#[test]
fn a_practice_call_comes_back_every_time_and_leaves_nothing_behind() {
    // What the process holds is its own only alone, and so are the
    // microphone's settings.
    if alone(
        "practice::a_practice_call_comes_back_every_time_and_leaves_nothing_behind",
        "BACKCORD_PRACTICE_ALONE",
        &[],
    ) {
        return;
    }
    let minutes: Option<f64> = std::env::var(MINUTES)
        .ok()
        .map(|minutes| minutes.parse().expect("a number of minutes"));
    let turns = if minutes.is_some() { LONG_TURNS } else { TURNS };
    spatial::set_wide(true);
    spatial::set_width(1.0);
    let started = Instant::now();
    let mut start = None;
    for number in 1.. {
        let began = Instant::now();
        let took = round(number, turns);
        // What everyone held goes as their threads end.
        std::thread::sleep(Duration::from_millis(300));
        let (heap, (handles, threads)) = (LIVE.load(Relaxed), held());
        if number == 1 {
            let names = took.cells(|(what, _)| (*what).to_owned());
            tell(&format!(
                "| round | seconds | {names} | heap KB | handles | threads |"
            ));
            tell(&format!("|{}", "---|".repeat(took.0.len() + 5)));
        }
        tell(&format!(
            "| {number} | {:.0} | {} | {} | {handles} | {threads} |",
            began.elapsed().as_secs_f64(),
            took.cells(|(_, took)| took.as_millis().to_string()),
            heap / 1024
        ));
        // The first round leaves what's made once for the process.
        let (heap_then, handles_then, threads_then) =
            *start.get_or_insert((heap, handles, threads));
        assert!(
            heap <= heap_then + HEAP_SLACK
                && handles <= handles_then + HANDLES_SLACK
                && threads <= threads_then,
            "round {number} left something behind: {heap} bytes, {handles} handles, {threads} \
             threads, against {heap_then}, {handles_then} and {threads_then}"
        );
        let over = minutes.map_or(number >= ROUNDS, |minutes| {
            started.elapsed().as_secs_f64() >= minutes * 60.0
        });
        if over {
            break;
        }
    }
}
