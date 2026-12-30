//! A call whose network is cut a hundred times, at different moments: the
//! voice, both cameras, the stream shared and the one watched each come back
//! every time, and nothing is left running. Four tests share the cuts out,
//! side by side; one makes them all in a row, for `scripts/test-fake-discord
//! --long`.

use std::{
    ops::Range,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::Instant,
};

use super::*;

/// The cuts of the call, of each stream, and of the gateway: a hundred.
const VOICE: usize = 62;
const STREAM: usize = 17;
const GATEWAY: usize = 4;
/// The tests that share the cuts out.
const PARTS: usize = 4;
/// The longest a cut takes to be over: a stream dropped again and again
/// waits up to 8 s between tries, the gateway longer.
const BACK: Duration = Duration::from_secs(40);
/// The most memory kept after the cuts past a third of them, and the most
/// files and sockets: the streams may be down as they're first counted.
#[cfg(target_os = "linux")]
const GROWTH: (usize, usize) = (24 << 10, 24);

/// Which of the cuts a test makes, by their numbers: when each comes and what
/// goes with it depend on its number.
struct Cuts {
    voice: Range<usize>,
    stream: Range<usize>,
    gateway: Range<usize>,
}

impl Cuts {
    const ALL: Self = Self {
        voice: 0..VOICE,
        stream: 0..STREAM,
        gateway: 0..GATEWAY,
    };

    /// The share of the test `number` of [`PARTS`], from 0.
    fn part(number: usize) -> Self {
        let share = |all: usize| (all * number / PARTS)..(all * (number + 1) / PARTS);
        Self {
            voice: share(VOICE),
            stream: share(STREAM),
            gateway: share(GATEWAY),
        }
    }
}

/// The parts leave no cut out and make none twice, and each has every kind:
/// one in eight of the call's and one in four of a stream's differ.
#[test]
fn the_parts_make_the_hundred_cuts() {
    assert_eq!(VOICE + 2 * STREAM + GATEWAY, 100);
    let parts: Vec<Cuts> = (0..PARTS).map(Cuts::part).collect();
    let all = |of: fn(&Cuts) -> Range<usize>| parts.iter().flat_map(of).collect::<Vec<_>>();
    let whole = |range: Range<usize>| range.collect::<Vec<_>>();
    assert_eq!(all(|cuts| cuts.voice.clone()), whole(Cuts::ALL.voice));
    assert_eq!(all(|cuts| cuts.stream.clone()), whole(Cuts::ALL.stream));
    assert_eq!(all(|cuts| cuts.gateway.clone()), whole(Cuts::ALL.gateway));
    for part in &parts {
        assert!(part.voice.len() >= 8 && part.stream.len() >= 4 && !part.gateway.is_empty());
    }
}

/// How many of the fake's connections came up for `what`: "call", or a
/// stream's key.
fn came_up(server: &str, what: &str) -> u64 {
    voice_open(server)["cameUp"][what].as_u64().unwrap_or(0)
}

fn voice_open(server: &str) -> serde_json::Value {
    serde_json::from_str(&control(server, "GET", "/_control/voice-open", "")).unwrap()
}

/// The `field` of all `entries` together, of those `which` takes.
fn total<'a>(
    entries: impl Iterator<Item = &'a serde_json::Value>,
    field: &str,
    which: impl Fn(&serde_json::Value) -> bool,
) -> u64 {
    entries
        .filter(|entry| which(entry))
        .filter_map(|entry| entry[field].as_u64())
        .sum()
}

/// What goes through the call: spoken words the fake heard, frames of
/// Alice's camera, and frames of Bob's that came.
fn call_traffic(server: &str, bobs: &AtomicU64) -> [u64; 3] {
    let calls: serde_json::Value =
        serde_json::from_str(&control(server, "GET", "/_control/call-audio", "")).unwrap();
    let cameras = call_video(server);
    [
        total(calls.as_object().unwrap().values(), "voiced", |_| true),
        total(
            cameras["cameras"].as_array().unwrap().iter(),
            "frames",
            |_| true,
        ),
        bobs.load(Ordering::Relaxed),
    ]
}

/// The frames of the stream `key` the fake put together.
fn shared_frames(server: &str, key: &str) -> u64 {
    let video: serde_json::Value =
        serde_json::from_str(&control(server, "GET", "/_control/video", "")).unwrap();
    total(
        video["received"].as_array().unwrap().iter(),
        "frames",
        |stream| stream["stream"] == key,
    )
}

/// Waits until each of `counts` went on by some, from now.
async fn goes_on<const N: usize>(what: &str, mut counts: impl FnMut() -> [u64; N]) {
    let before = counts();
    let started = Instant::now();
    loop {
        tokio::time::sleep(Duration::from_millis(50)).await;
        let now = counts();
        if now
            .iter()
            .zip(&before)
            .all(|(now, before)| *now > before + 1)
        {
            return;
        }
        assert!(
            started.elapsed() < BACK,
            "{what}: {before:?} went to {now:?} only"
        );
    }
}

/// Cuts with the control `path`, sent `body`, and waits until the fake has
/// had a new connection for `what`, calling `meanwhile` until then.
async fn cut(
    server: &str,
    (path, body): (&str, &str),
    what: &str,
    mut meanwhile: impl AsyncFnMut(),
) {
    let before = came_up(server, what);
    let said = control(server, "POST", path, body);
    assert!(said.starts_with("dropped 1 "), "{path}: {said}");
    let started = Instant::now();
    while came_up(server, what) == before {
        assert!(started.elapsed() < BACK, "{path}: {what} never came back");
        meanwhile().await;
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Puts the call back as BACKCORD's core does once its own tries are over:
/// on the server it had, or the one Discord names when asked.
async fn bring_back(
    fixture: &Fixture,
    call: &Call,
    assigned: &mut backcord_discord::service::VoiceServer,
) {
    let mover = call.mover();
    let started = Instant::now();
    loop {
        if let Ok(Ok(())) = timeout(WAIT, mover.move_to(assigned, &fixture.lounge)).await {
            return;
        }
        assert!(started.elapsed() < BACK, "the call never came back");
        let asked = fixture.discord.join(&fixture.guild, &fixture.lounge);
        if let Ok(Ok(named)) = timeout(WAIT, asked).await {
            *assigned = named;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Cuts the call's connection, once for each of `cuts`: just after it came back and
/// later, sometimes again as it comes back, sometimes with its session gone
/// or its server away for a second.
async fn cut_the_call(
    fixture: &Fixture,
    (call, listener): (&Call, &Dropping),
    assigned: &mut backcord_discord::service::VoiceServer,
    bobs: &AtomicU64,
    cuts: Range<usize>,
    settled: impl Fn(),
) {
    let server = fixture.server;
    let drops = || listener.dropped.lock().unwrap().len();
    let mut handled = drops();
    let third = cuts.start + cuts.len() / 3;
    for number in cuts {
        if number == third {
            settled();
        }
        tokio::time::sleep(Duration::from_millis(number as u64 * 173 % 900)).await;
        let path = match number % 8 {
            3 => "/_control/voice-drop?code=4006",
            6 => "/_control/voice-drop?away=1",
            _ => "/_control/voice-drop",
        };
        let mut again = number % 8 == 5;
        cut(server, (path, ""), "call", async || {
            if std::mem::take(&mut again) {
                tokio::time::sleep(Duration::from_millis(number as u64 % 7 * 5)).await;
                // On a busy computer it may not be back yet to be cut.
                control(server, "POST", "/_control/voice-drop?maybe=1", "");
            }
            if drops() > handled {
                bring_back(fixture, call, assigned).await;
                handled = drops();
            }
        })
        .await;
        // Cut again as it came back, it may be away once more.
        let started = Instant::now();
        let before = call_traffic(server, bobs);
        loop {
            if drops() > handled {
                bring_back(fixture, call, assigned).await;
                handled = drops();
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
            let now = call_traffic(server, bobs);
            if now
                .iter()
                .zip(&before)
                .all(|(now, before)| *now > before + 1)
            {
                break;
            }
            assert!(
                started.elapsed() < BACK,
                "cut {number} of the call, {path}: {before:?} went to {now:?} only"
            );
        }
    }
}

/// Cuts the stream `key` once for each of `cuts`, each once it carried its video
/// for a while, one time in four with its session gone.
async fn cut_a_stream(server: &str, key: &str, cuts: Range<usize>, frames: impl Fn() -> u64) {
    for number in cuts {
        tokio::time::sleep(Duration::from_millis(2_200 + number as u64 * 419 % 1_500)).await;
        let path = if number % 4 == 3 {
            "/_control/stream-drop?code=4006"
        } else {
            "/_control/stream-drop"
        };
        cut(server, (path, key), key, async || {}).await;
        goes_on(&format!("cut {number} of {key}"), || [frames()]).await;
    }
}

/// Has the gateway reconnect once for each of `cuts`, which the voices and the
/// streams go on through.
async fn cut_the_gateway(server: &str, cuts: Range<usize>) {
    let resumes = || {
        let counts: serde_json::Value =
            serde_json::from_str(&control(server, "GET", "/_control/sessions", "")).unwrap();
        counts["resumes"].as_u64().unwrap()
    };
    for number in cuts {
        tokio::time::sleep(Duration::from_secs(12)).await;
        let before = resumes();
        post_control(server, "/_control/gateway-reconnect", "");
        let started = Instant::now();
        while resumes() == before {
            assert!(started.elapsed() < BACK, "gateway cut {number}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}

/// The threads of this process named as the system shortens `name`.
#[cfg(target_os = "linux")]
fn threads(name: &str) -> usize {
    let short = &name[..name.len().min(15)];
    std::fs::read_dir("/proc/self/task")
        .unwrap()
        .flatten()
        .filter_map(|thread| std::fs::read_to_string(thread.path().join("comm")).ok())
        .filter(|comm| comm.trim_end() == short)
        .count()
}

/// This process's memory, in KiB, and its files and sockets.
#[cfg(target_os = "linux")]
fn held() -> (usize, usize) {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let memory = status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))
        .and_then(|line| line.trim().strip_suffix(" kB"))
        .and_then(|size| size.parse().ok())
        .expect("the memory in use");
    let files = std::fs::read_dir("/proc/self/fd").unwrap().count();
    (memory, files)
}

/// The call's thread with every socket's reader, and the streams' threads,
/// sharing and watching: the system shortens their names alike.
#[cfg(target_os = "linux")]
fn connections() -> (usize, usize) {
    (
        threads("backcord-discord-call"),
        threads("backcord-stream-send"),
    )
}

/// The hundred cuts in a row, on one call: what a cut leaves behind adds up
/// over all of them. `scripts/test-fake-discord --long` runs it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord hundred_times"]
async fn a_call_cut_a_hundred_times_comes_back_each_time() {
    comes_back_each_time("a_call_cut_a_hundred_times_comes_back_each_time", Cuts::ALL).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn a_call_cut_again_and_again_comes_back_part_1() {
    comes_back_each_time(
        "a_call_cut_again_and_again_comes_back_part_1",
        Cuts::part(0),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn a_call_cut_again_and_again_comes_back_part_2() {
    comes_back_each_time(
        "a_call_cut_again_and_again_comes_back_part_2",
        Cuts::part(1),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn a_call_cut_again_and_again_comes_back_part_3() {
    comes_back_each_time(
        "a_call_cut_again_and_again_comes_back_part_3",
        Cuts::part(2),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn a_call_cut_again_and_again_comes_back_part_4() {
    comes_back_each_time(
        "a_call_cut_again_and_again_comes_back_part_4",
        Cuts::part(3),
    )
    .await;
}

/// Voice, cameras, a stream shared and one watched, cut as `cuts` says, at
/// different moments, for the test `name`. Each comes back every time; after
/// them only the connections up have threads, memory and sockets are as they
/// were after a third, and once left nothing is open on either side.
async fn comes_back_each_time(name: &str, cuts: Cuts) {
    let fixture = Fixture::start(name).await;
    let (discord, server, guild, lounge) = (
        &fixture.discord,
        fixture.server,
        &fixture.guild,
        &fixture.lounge,
    );
    let listener = Arc::new(Dropping::default());
    let (mut assigned, mut call) = join_lounge(&fixture, listener.clone()).await;
    let over = Arc::new(AtomicBool::new(false));

    // Alice speaks and films throughout.
    let (microphone, input) = backcord_discord::voice::live_microphone();
    let _track = call.play(input);
    let speaking = tokio::spawn(async move {
        loop {
            say(&microphone, 50).await;
        }
    });
    discord.set_self(guild, lounge, false, false, true);
    let camera = call.film(320, 180, 10, 500);
    let filming = tokio::spawn(async move {
        let frames = recording(Codec::H264);
        let mut from = 0;
        for place in 0u32.. {
            if camera.take_keyframe_request() {
                from = place as usize;
            }
            let index = (place as usize - from) % frames.len();
            camera.send(Frame {
                data: frames[index].clone(),
                codec: Codec::H264,
                timestamp: place.wrapping_mul(9_000),
                keyframe: index == 0,
                captured: None,
            });
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    });
    // Bob films too.
    let bob: u64 = fixture.bob.parse().unwrap();
    call.want_video([(bob, (100, 320 * 180))].into());
    post_control(server, "/_control/camera", "");
    let bobs = Arc::new(AtomicU64::new(0));
    let cameras = call.video_frames().expect("the call's camera frames");
    let taking = {
        let (bobs, over) = (bobs.clone(), over.clone());
        std::thread::spawn(move || {
            while !over.load(Ordering::Relaxed) {
                while cameras.frames.try_recv().is_ok() {
                    bobs.fetch_add(1, Ordering::Relaxed);
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        })
    };

    // She shares her screen, and watches Bob's stream.
    let mine = discord.go_live(guild, lounge).await.unwrap();
    let mine_key = mine.stream_key.clone();
    let sender = StreamSender::start(mine, 320, 180, 10, vec![SEND_CODEC]).unwrap();
    let sharing = tokio::spawn(async move {
        let frames = recording(SEND_CODEC);
        let mut from = 0;
        for place in 0u32.. {
            if let Link::Ended(why) = sender.link() {
                panic!("the stream shared ended: {why}");
            }
            if sender.take_keyframe_request() {
                from = place as usize;
            }
            let index = (place as usize - from) % frames.len();
            sender.send(Frame {
                data: frames[index].clone(),
                codec: SEND_CODEC,
                timestamp: place.wrapping_mul(9_000),
                keyframe: index == 0,
                captured: None,
            });
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    });
    let watched = discord
        .watch(&stream::key(guild, lounge, &fixture.bob))
        .await
        .unwrap();
    let watched_key = watched.stream_key.clone();
    let seen = Arc::new(AtomicU64::new(0));
    let watching = {
        let (seen, over) = (seen.clone(), over.clone());
        std::thread::spawn(move || {
            let receiver = StreamReceiver::start(watched, vec![Codec::H264, Codec::Vp8]).unwrap();
            while !over.load(Ordering::Relaxed) {
                if receiver.next(Duration::from_millis(50)).is_some() {
                    seen.fetch_add(1, Ordering::Relaxed);
                }
                if let Link::Ended(why) = receiver.link() {
                    panic!("the stream watched ended: {why}");
                }
            }
        })
    };
    let everything = || {
        let [voice, mine, bobs] = call_traffic(server, &bobs);
        let shared = shared_frames(server, &mine_key);
        [voice, mine, bobs, shared, seen.load(Ordering::Relaxed)]
    };
    goes_on("before any cut", everything).await;

    #[cfg(target_os = "linux")]
    let first = std::cell::Cell::new((0, 0));
    let settled = || {
        #[cfg(target_os = "linux")]
        first.set(held());
    };
    let mine_frames = || shared_frames(server, &mine_key);
    let watched_frames = || seen.load(Ordering::Relaxed);
    tokio::join!(
        cut_the_call(
            &fixture,
            (&call, listener.as_ref()),
            &mut assigned,
            &bobs,
            cuts.voice,
            settled
        ),
        cut_a_stream(server, &mine_key, cuts.stream.clone(), mine_frames),
        cut_a_stream(server, &watched_key, cuts.stream, watched_frames),
        cut_the_gateway(server, cuts.gateway),
    );
    goes_on("after the last cut", everything).await;
    assert_eq!(discord.snapshots().borrow().status, Status::Online);
    let mut up = vec!["call".to_owned(), mine_key.clone(), watched_key.clone()];
    up.sort();
    until("only the connections in use are open", || {
        voice_open(server)["open"] == serde_json::json!(up)
    })
    .await;
    #[cfg(target_os = "linux")]
    {
        // The call's thread, and a reader for each of the three sockets.
        until("the old connections' threads ended", || {
            connections() == (4, 2)
        })
        .await;
        let ((memory, files), (now, open)) = (first.get(), held());
        println!("{memory} KiB and {files} files after a third, then {now} KiB and {open}");
        assert!(now < memory + GROWTH.0, "{memory} KiB grew to {now}");
        assert!(open < files + GROWTH.1, "{files} files grew to {open}");
    }

    over.store(true, Ordering::Relaxed);
    taking.join().expect("Bob's camera");
    watching.join().expect("the stream watched");
    assert!(!sharing.is_finished(), "the stream shared");
    for task in [speaking, filming, sharing] {
        task.abort();
        let _ = task.await;
    }
    discord.end_stream(&mine_key);
    call.leave();
    discord.leave(guild);
    until("every connection closed", || {
        voice_open(server)["open"] == serde_json::json!([])
    })
    .await;
    #[cfg(target_os = "linux")]
    until("every thread of the call ended", || connections() == (0, 0)).await;
}
