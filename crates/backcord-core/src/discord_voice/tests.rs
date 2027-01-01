use super::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[test]
fn a_failed_join_shows_the_step_that_failed() {
    let failed =
        anyhow::anyhow!("the voice server didn't answer address discovery, asked 5 times over 5 s");
    assert_eq!(
        join_failed("1", Step::Connecting, failed).to_string(),
        "Couldn't connect to Discord voice: the voice server didn't answer address discovery, \
         asked 5 times over 5 s."
    );
    // The gateway's errors are sentences of their own.
    let failed = anyhow::anyhow!("Discord disconnected while joining voice.");
    assert_eq!(
        join_failed(PRIVATE, Step::Asking, failed).to_string(),
        "Discord disconnected while joining voice."
    );
}

#[test]
fn a_paused_stream_has_only_its_still_pictures_preview_uploaded() {
    assert!(preview_goes(false, false) && preview_goes(false, true));
    assert!(preview_goes(true, true));
    assert!(!preview_goes(true, false), "made before the pause");
}

/// A device let go of while it opens closes once it has, rather than going
/// on with nobody to stop it; one waited for comes, or says why not.
#[tokio::test]
async fn a_device_given_up_while_it_opens_closes() {
    let device = Arc::new(());
    let (go, gone) = std::sync::mpsc::channel::<()>();
    let opened = device.clone();
    let opening = open_aside(move || {
        let _ = gone.recv();
        Ok(opened)
    });
    drop(opening);
    go.send(()).expect("still opening");
    for _ in 0..200 {
        if Arc::strong_count(&device) == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(Arc::strong_count(&device), 1, "closed");
    assert_eq!(
        device_opened(&mut open_aside(|| Ok(7)), "late")
            .await
            .unwrap(),
        7
    );
    let refused = device_opened(&mut open_aside::<()>(|| bail!("in use")), "late").await;
    assert_eq!(refused.unwrap_err().to_string(), "in use");
}

/// A stream stopped and watched again at once waits for Discord to say the
/// last watching ended, which doesn't end the new one; its next end does.
#[tokio::test]
async fn a_stream_watched_again_outlives_the_last_ones_end() {
    let mut stopping = Stopping::default();
    assert!(stopping.until("a").is_none() && !stopping.ended("a"));
    stopping.stopped("a");
    stopping.stopped("b");
    let until = stopping.until("a").expect("just stopped");
    let (live, received) = tokio::sync::broadcast::channel(4);
    for key in ["b", "a"] {
        live.send(Live::StreamEnded {
            stream_key: key.into(),
            reason: None,
        })
        .expect("heard");
    }
    stream_ended(received, "a", until).await;
    assert!(
        tokio::time::Instant::now() < until,
        "it goes on once Discord said so"
    );
    assert!(stopping.ended("a"), "the last one's end");
    assert!(!stopping.ended("a"), "the new one's");
    assert!(stopping.until("a").is_none() && stopping.until("b").is_some());
}

/// Back in a new gateway session, Discord watches nothing: every stream is
/// asked for again. Resumed, only one cut off meanwhile is.
/// What Discord said while the computer slept may be read only once the call
/// is back: it's told apart from what comes after, also when some was missed.
#[tokio::test]
async fn events_from_before_the_call_came_back_are_told_apart() {
    let (sender, mut live) = tokio::sync::broadcast::channel(4);
    for event in 1..=2 {
        sender.send(event).expect("heard");
    }
    let mut old = live.len();
    sender.send(3).expect("heard");
    assert_eq!(next_live(&mut live, &mut old).await, Some((1, true)));
    assert_eq!(next_live(&mut live, &mut old).await, Some((2, true)));
    assert_eq!(next_live(&mut live, &mut old).await, Some((3, false)));

    sender.send(4).expect("heard");
    old = live.len();
    for event in 5..=9 {
        sender.send(event).expect("heard");
    }
    assert_eq!(
        next_live(&mut live, &mut old).await,
        None,
        "some were missed"
    );
    assert_eq!(next_live(&mut live, &mut old).await, Some((6, false)));
}

#[test]
fn streams_are_asked_for_again_once_the_gateway_is_back() {
    for (asking, shown) in [(false, false), (true, false), (false, true), (true, true)] {
        assert!(Watch::asks_again(true, asking, shown), "a new session");
    }
    assert!(Watch::asks_again(false, false, false), "cut off");
    assert!(!Watch::asks_again(false, true, false), "being asked for");
    assert!(!Watch::asks_again(false, false, true), "still playing");
}

/// A stream cut off while the gateway is away keeps its place, waiting.
#[test]
fn a_watched_stream_cut_off_keeps_its_tile() {
    let mut state = State::default();
    state.watching.push(Watching {
        user: "2".into(),
        name: "Ann".into(),
        opening: false,
        frames: None,
        viewers: vec![],
        quality: None,
        paused: false,
        frozen: true,
    });
    let mut watch = Watch {
        key: "call:1:2".into(),
        user: "2".into(),
        opening: Some(Box::pin(std::future::pending::<Result<StreamServer>>())),
        worker: None,
        lowered: 0,
        liveness: Liveness::default(),
    };
    watch.interrupted(&mut state);
    assert!(watch.opening.is_none());
    assert!(state.watching.len() == 1 && state.watching[0].opening);
    assert!(!state.watching[0].frozen, "it comes back live");
    // Showing nothing, it can't be frozen, nor give a still.
    Watch::freeze(std::slice::from_mut(&mut watch), "2", true, &mut state);
    assert!(!state.watching[0].frozen);
    ask_still(&mut state, &mut [watch], "2", "still.png".into());
    assert!(matches!(state.clip, Some(ClipNote::Failed(..))));
}

/// On a stage, the audience may not speak, nor one invited to until they
/// say yes; a speaker, and anyone in a voice channel, may.
#[test]
fn the_audience_and_the_invited_are_silenced() {
    use backcord_discord::service::VoiceMember;
    let member = |suppressed: bool, requested: Option<u64>| VoiceMember {
        user_id: "1".into(),
        name: "Me".into(),
        avatar: String::new(),
        decoration: None,
        muted: false,
        deafened: false,
        server_muted: false,
        server_deafened: false,
        streaming: false,
        video: false,
        suppressed,
        requested_to_speak: requested,
        elsewhere: false,
        session: None,
        tag: None,
        style: None,
        color: None,
    };
    let mut snapshot = Snapshot::default();
    let silent = |snapshot: &mut Snapshot, me: VoiceMember| {
        snapshot.voice.insert("13".into(), vec![me]);
        silenced(snapshot, "13", "1")
    };
    assert!(silent(&mut snapshot, member(true, None)), "the audience");
    assert!(
        silent(&mut snapshot, member(true, Some(1))),
        "a hand raised"
    );
    assert!(silent(&mut snapshot, member(false, Some(1))), "invited");
    assert!(!silent(&mut snapshot, member(false, None)), "a speaker");
    assert!(!silenced(&snapshot, "14", "1"), "elsewhere");
}

/// Becoming a speaker, or moved out of the audience, opens no microphone:
/// one unmuted before, or to be unmuted by undeafening, is muted first.
#[test]
fn out_of_a_stages_audience_the_microphone_stays_closed() {
    let mut state = State {
        muted: false,
        ..State::default()
    };
    assert!(stay_muted(&mut state) && state.muted);
    assert!(!stay_muted(&mut state), "muted already");
    state.deafened = true;
    state.unmute_on_undeafen = true;
    assert!(stay_muted(&mut state));
    silence_joining(&mut state, &Command::Deafen(false));
    assert!(state.muted, "undeafening opens nothing");

    let mut snapshot = Snapshot::default();
    assert!(!is_stage(&snapshot, "13"));
    let mut server = backcord_discord::ready::Server::default();
    server
        .voice_channels
        .push(backcord_discord::ready::Channel {
            id: "13".into(),
            stage: true,
            ..Default::default()
        });
    snapshot.servers = vec![server.into()];
    assert!(is_stage(&snapshot, "13") && !is_stage(&snapshot, "14"));
}

/// A sound Discord refuses after this account deafened doesn't go through
/// the microphone instead.
#[test]
fn no_soundboard_sound_plays_while_deafened() {
    let mut state = State::default();
    assert!(plays_sounds(&state));
    state.deafened = true;
    assert!(!plays_sounds(&state));
}

/// A blip of the connection says nothing; one that lasts says the call is
/// reconnecting, until it's back.
#[test]
fn a_lasting_drop_says_the_call_is_reconnecting() {
    let now = std::time::Instant::now();
    assert_eq!(connected_phase(None), Phase::Connected);
    assert_eq!(connected_phase(Some(now)), Phase::Connected);
    let since = now.checked_sub(RECONNECTING_AFTER).expect("up a second");
    assert_eq!(connected_phase(Some(since)), Phase::Reconnecting);
}

/// A server named again without a move isn't where a later move goes; and a
/// call whose old connection ended before Discord said of the move asks
/// where it is, once, rather than end.
#[test]
fn a_moved_call_goes_to_its_own_server_or_asks_where_it_is() {
    let server = |token: &str| VoiceServer {
        user_id: "1".into(),
        session_id: "session".into(),
        token: token.into(),
        endpoint: "voice.test".into(),
    };
    let mut moving = Moving {
        named: Some(server("old")),
        ..Default::default()
    };
    assert!(moving.ended().is_none(), "not moved");
    moving = Moving::to_channel();
    let named = moving.ended().expect("it follows");
    assert!(named.is_none(), "it asks Discord");
    assert!(!moving.asks(), "and only once");

    moving = Moving::to_channel();
    moving.named = Some(server("new"));
    let named = moving.ended().flatten().expect("the one named since");
    assert_eq!(named.token, "new");
    assert!(moving.asks(), "that one refused it");

    // The connection's end came first.
    moving = Moving::default();
    assert!(moving.ended().is_none());
    moving = Moving::to_channel();
    assert!(moving.asks());
    assert!(!moving.asks());
    moving = Moving::default();
    assert!(moving.asks() && moving.asks(), "the network's");
    // Refused by the server it had, it asks Discord.
    moving.goes_back();
    assert!(moving.has_none() && moving.ended().is_none());
    assert!(moving.asks() && !moving.asks(), "once");
}

/// A call that keeps losing its voice server asks again after longer and
/// longer, a minute at most, instead of ending at its second loss; one that
/// held a while asks at once.
#[test]
fn a_call_that_keeps_dropping_asks_less_and_less() {
    let mut asking = Asking::default();
    let mut now = tokio::time::Instant::now();
    assert_eq!(asking.waits_until(now), None, "the first ask goes at once");
    for wait in [8, 16, 32, 60, 60] {
        asking.asks(now);
        let until = now + Duration::from_secs(wait);
        assert_eq!(asking.waits_until(now), Some(until));
        assert_eq!(asking.waits_until(until), None, "after {wait} s");
        now = until;
    }
    now += ASK_LONGEST;
    asking.asks(now);
    assert_eq!(
        asking.waits_until(now),
        Some(now + ASK_AGAIN),
        "started over"
    );
}

/// Back after the gateway dropped, the call asks for its place again only
/// when Discord doesn't count this session in it.
#[test]
fn only_this_session_in_the_channel_is_in_the_call() {
    let member = |user: &str, elsewhere: bool| backcord_discord::service::VoiceMember {
        user_id: user.into(),
        name: "Me".into(),
        avatar: String::new(),
        decoration: None,
        muted: false,
        deafened: false,
        server_muted: false,
        server_deafened: false,
        streaming: false,
        video: false,
        suppressed: false,
        requested_to_speak: None,
        elsewhere,
        session: None,
        tag: None,
        style: None,
        color: None,
    };
    let mut snapshot = Snapshot::default();
    assert!(!in_call(&snapshot, "13", "1"), "nobody there");
    snapshot
        .voice
        .insert("13".into(), vec![member("2", false), member("1", true)]);
    assert!(!in_call(&snapshot, "13", "1"), "the old session's");
    snapshot
        .voice
        .insert("13".into(), vec![member("2", false), member("1", false)]);
    assert!(in_call(&snapshot, "13", "1"));
    assert!(!in_call(&snapshot, "14", "1"), "another channel");
}

/// Back in a new session, a call another client took over meanwhile stays
/// there; the place this client's own old session left behind is taken again.
#[test]
fn a_call_moved_to_another_client_while_away_isnt_taken_back() {
    let me = |session: &str, elsewhere: bool| backcord_discord::service::VoiceMember {
        user_id: "1".into(),
        name: "Me".into(),
        avatar: String::new(),
        decoration: None,
        muted: false,
        deafened: false,
        server_muted: false,
        server_deafened: false,
        streaming: false,
        video: false,
        suppressed: false,
        requested_to_speak: None,
        elsewhere,
        session: Some(session.into()),
        tag: None,
        style: None,
        color: None,
    };
    let mut snapshot = Snapshot::default();
    assert!(!taken_over(&snapshot, "1", "old"), "in no call");
    for (session, elsewhere, taken) in [
        ("phone", true, true),
        ("old", true, false),
        ("new", false, false),
    ] {
        // In another channel than the call's, or its own.
        snapshot
            .voice
            .insert("14".into(), vec![me(session, elsewhere)]);
        assert_eq!(taken_over(&snapshot, "1", "old"), taken, "{session}");
    }
    assert!(!taken_over(&snapshot, "2", "old"), "someone else");
}

/// Someone in voice, on this session or `elsewhere` in another.
fn in_voice(user: &str, session: &str, elsewhere: bool) -> backcord_discord::service::VoiceMember {
    backcord_discord::service::VoiceMember {
        user_id: user.into(),
        name: "Someone".into(),
        avatar: String::new(),
        decoration: None,
        muted: false,
        deafened: false,
        server_muted: false,
        server_deafened: false,
        streaming: false,
        video: false,
        suppressed: false,
        requested_to_speak: None,
        elsewhere,
        session: Some(session.into()),
        tag: None,
        style: None,
        color: None,
    }
}

/// A server's call comes back after a sleep once Discord answers, whoever
/// is in it, but not one another client took over meanwhile.
#[test]
fn a_call_slept_through_returns_unless_taken_elsewhere() {
    let mut snapshot = Snapshot::default();
    let now = Some(Duration::ZERO);
    let after =
        |snapshot: &Snapshot, answered| after_sleep(snapshot, "100", "13", "1", "old", answered);
    assert_eq!(after(&snapshot, None), AfterSleep::Waits);
    assert_eq!(after(&snapshot, now), AfterSleep::Returns);
    snapshot
        .voice
        .insert("13".into(), vec![in_voice("1", "old", true)]);
    assert_eq!(after(&snapshot, now), AfterSleep::Returns, "its own place");
    snapshot
        .voice
        .insert("14".into(), vec![in_voice("1", "phone", true)]);
    assert_eq!(after(&snapshot, now), AfterSleep::Over);
}

/// A DM's call with nobody left in it would be a new one: it isn't joined,
/// once Discord had the time to say who is there.
#[test]
fn an_empty_dm_call_is_not_joined_again_after_a_sleep() {
    let mut snapshot = Snapshot::default();
    let after = |snapshot: &Snapshot, answered| {
        after_sleep(snapshot, PRIVATE, "13", "1", "old", Some(answered))
    };
    assert_eq!(after(&snapshot, Duration::ZERO), AfterSleep::Waits);
    assert_eq!(after(&snapshot, WAKE_CALL), AfterSleep::Over);
    let me = in_voice("1", "old", false);
    snapshot.voice.insert("13".into(), vec![me.clone()]);
    assert_eq!(after(&snapshot, WAKE_CALL), AfterSleep::Over, "alone");
    let other = in_voice("2", "theirs", false);
    snapshot.voice.insert("13".into(), vec![me, other]);
    assert_eq!(after(&snapshot, Duration::ZERO), AfterSleep::Returns);
}

/// What the gateway said before the sleep doesn't count: it answers once it
/// came back since, or noticed nothing wrong for a while.
#[test]
fn after_a_sleep_the_gateway_answers_once_it_is_back() {
    use backcord_discord::gateway_stats::{Drop, Health};
    let seconds = Duration::from_secs;
    let mut health = Health {
        resumed: Some(seconds(500)),
        began: Some(seconds(900)),
        ..Health::default()
    };
    assert!(!answers(seconds(1), &health), "before the sleep");
    assert!(answers(WAKE_PROBE, &health), "its probe was answered");
    health.dropped = Some((seconds(4), Drop::Broken));
    assert!(!answers(seconds(9), &health), "dropped since");
    health.resumed = Some(seconds(2));
    assert!(answers(seconds(9), &health), "and resumed");
    health.dropped = Some((seconds(1), Drop::Broken));
    assert!(!answers(seconds(9), &health), "dropped again");
}

/// A stream whose end was said while the gateway was away ends by its
/// person's voice state, after a moment; one never seen live there, or live
/// again meanwhile, goes on.
#[test]
fn a_watched_stream_ends_once_its_person_is_live_no_more() {
    let start = std::time::Instant::now();
    let mut unseen = Liveness::default();
    assert!(!unseen.over(false, start));
    assert!(!unseen.over(false, start + STREAM_OVER * 3));
    let mut watched = Liveness::default();
    assert!(!watched.over(true, start));
    assert!(!watched.over(false, start));
    assert!(!watched.over(true, start + STREAM_OVER / 2), "live again");
    assert!(!watched.over(false, start + STREAM_OVER));
    assert!(watched.over(false, start + STREAM_OVER * 2));
    assert!(!is_live(&Snapshot::default(), "13", "2"), "nobody there");
}

/// Who speaks changes many times a second, and each change copied the whole
/// call to the window: they keep one light while they're in the call, and
/// its turning on and off leaves the call's people as they were.
#[test]
fn a_change_of_who_speaks_changes_nothing_of_the_call() {
    let member = |user: &str| backcord_discord::service::VoiceMember {
        user_id: user.into(),
        name: "Someone".into(),
        avatar: String::new(),
        decoration: None,
        muted: false,
        deafened: false,
        server_muted: false,
        server_deafened: false,
        streaming: false,
        video: false,
        suppressed: false,
        requested_to_speak: None,
        elsewhere: false,
        session: None,
        tag: None,
        style: None,
        color: None,
    };
    let mut snapshot = Snapshot::default();
    snapshot
        .voice
        .insert("13".into(), vec![member("2"), member("1")]);
    let (state, cameras) = (State::default(), Cameras::start(None));
    let mut lights = HashMap::new();
    let mut people = |snapshot: &Snapshot| {
        discord_participants(
            snapshot,
            "13",
            "1",
            &state,
            &mut lights,
            None,
            &cameras,
            &[],
        )
    };
    let quiet = people(&snapshot);
    crate::voice::turn([(&quiet[1].speaking, true)]);
    let talking = people(&snapshot);
    assert!(talking == quiet, "nothing to publish");
    assert!(talking[1].speaking.now() && !talking[0].speaking.now());
    // Gone and back, they're someone new.
    snapshot.voice.insert("13".into(), vec![member("1")]);
    assert_eq!(people(&snapshot).len(), 1);
    snapshot
        .voice
        .insert("13".into(), vec![member("2"), member("1")]);
    assert!(!people(&snapshot)[1].speaking.now());
}

/// What a watched stream measures each second is kept for the details, and
/// publishes nothing; what changes the call still does.
#[test]
fn a_watched_streams_measures_publish_nothing() {
    let user = "measured-only";
    let second = Report::Receiving {
        width: 1280,
        height: 720,
        fps: 30,
        kbps: 2500,
        decoded: None,
        inbound: None,
    };
    assert!(beyond_measures(user, second).is_none());
    assert!(
        crate::video_in::read()
            .iter()
            .any(|video| video.user == user && video.kbps == 2500),
        "the details read it"
    );
    let traffic = |straight| Report::Traffic {
        sent_kbps: 1,
        received_kbps: 2,
        tasks: Vec::new(),
        straight,
    };
    assert!(beyond_measures(user, traffic(false)).is_none());
    // Voice Relay failing is told once.
    assert!(beyond_measures(user, traffic(true)).is_some());
    assert!(beyond_measures(user, traffic(true)).is_none());
    assert!(matches!(
        beyond_measures(user, Report::Streaming),
        Some(Report::Streaming)
    ));
}

/// Held by each test that joins a call in the fake Discord, so one runs at
/// a time: they join as the same account, which sees another's join as
/// joining elsewhere and ends its call, and the fake's voice controls are
/// for every call.
use crate::clock::ALONE as CALLS;

/// Posts to one of the fake Discord's controls.
async fn control(path: &str) -> String {
    let server = backcord_discord::client::test_server().unwrap();
    let address = server.trim_start_matches("http://").trim_end_matches('/');
    let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
    stream
        .write_all(
            format!(
                "POST {path} HTTP/1.1\r\nHost: {address}\r\n\
                 Content-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .as_bytes(),
        )
        .await
        .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    answer
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_call_that_cant_connect_says_why() {
    assert!(
        backcord_discord::client::test_server().is_some(),
        "set BACKCORD_DISCORD_TEST_SERVER to the fake Discord"
    );
    let _alone = CALLS.lock().await;
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let discord = Discord::start(backcord_discord::token::load().unwrap()).unwrap();
    let mut online = discord.snapshots();
    tokio::time::timeout(
        Duration::from_secs(10),
        online.wait_for(|snapshot| snapshot.status == Status::Online),
    )
    .await
    .expect("the fake Discord answers")
    .unwrap();
    assert!(
        control("/_control/voice-discovery?off")
            .await
            .contains("ignored")
    );
    let (commands, mut received) = mpsc::unbounded_channel();
    let (snapshots, states) = watch::channel(State::default());
    let mut state = State::default();
    // Chosen while it connects, which left it out: the next stream went at
    // the quality before.
    let chosen = StreamQuality {
        fps: 15,
        ..state.quality
    };
    assert_ne!(chosen, state.quality);
    commands.send(Command::StreamQuality(chosen)).unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(20),
        call(
            &discord,
            "1400000000000000100",
            "1400000000000000103",
            &mut state,
            &mut received,
            &snapshots,
            None,
        ),
    )
    .await;
    control("/_control/voice-discovery").await;
    // What the voice worker puts in the state the UI shows.
    let error = result.expect("the call gave up").unwrap_err().to_string();
    assert!(
        error.starts_with(
            "Couldn't connect to Discord voice: the voice server didn't answer address discovery"
        ),
        "{error}"
    );
    assert_eq!(state.quality, chosen);
    assert_eq!(states.borrow().quality, chosen, "the menu shows it at once");
}

/// Discord's client keeps the user's own mute apart from deafening:
/// undeafening gives the microphone back to one who wasn't muted, leaves
/// one who was, and a call joined deafened and unmuted starts talking once
/// it hears.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn undeafening_leaves_the_mute_as_it_was() {
    assert!(
        backcord_discord::client::test_server().is_some(),
        "set BACKCORD_DISCORD_TEST_SERVER to the fake Discord"
    );
    let _alone = CALLS.lock().await;
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let discord = Discord::start(backcord_discord::token::load().unwrap()).unwrap();
    let mut online = discord.snapshots();
    tokio::time::timeout(
        Duration::from_secs(10),
        online.wait_for(|snapshot| snapshot.status == Status::Online),
    )
    .await
    .expect("the fake Discord answers")
    .unwrap();
    let (commands, mut received) = mpsc::unbounded_channel();
    let (snapshots, mut states) = watch::channel(State::default());
    let mut state = State::default();
    let call = call(
        &discord,
        "1400000000000000100",
        "1400000000000000103",
        &mut state,
        &mut received,
        &snapshots,
        None,
    );
    let steps = async {
        tokio::time::timeout(
            Duration::from_secs(20),
            states.wait_for(|state| state.phase == Phase::Connected),
        )
        .await
        .expect("the call connects")
        .unwrap();
        // Each step's command, and the call after it: muted, deafened.
        // Every one differs from the one before, so none passes unanswered.
        for (step, (command, after)) in [
            (Command::Mute(false), (false, false)),
            (Command::Deafen(true), (true, true)),
            (Command::Deafen(false), (false, false)),
            (Command::Mute(true), (true, false)),
            (Command::Deafen(true), (true, true)),
            (Command::Deafen(false), (true, false)),
            (Command::DeafenUnmuted, (true, true)),
            (Command::Deafen(false), (false, false)),
            // Unmuting while deafened undeafens.
            (Command::Deafen(true), (true, true)),
            (Command::Mute(false), (false, false)),
        ]
        .into_iter()
        .enumerate()
        {
            commands.send(command).unwrap();
            let reached = tokio::time::timeout(
                Duration::from_secs(5),
                states.wait_for(|state| (state.muted, state.deafened) == after),
            )
            .await
            .is_ok();
            let now = states.borrow().clone();
            assert!(
                reached,
                "step {step}: muted {}, deafened {}, error {:?}",
                now.muted, now.deafened, now.error
            );
        }
        commands.send(Command::Leave).unwrap();
    };
    tokio::pin!(call);
    tokio::select! {
        ended = &mut call => panic!("the call ended: {ended:?}"),
        () = steps => {}
    }
    call.await.unwrap();
}

/// Mute and Deafen while the call connects say how it starts, by the rules
/// of a connected call's.
#[test]
fn muting_and_deafening_count_while_the_call_connects() {
    let mut state = State::default();
    assert_eq!((state.muted, state.deafened), (true, false), "joined so");
    for (step, (command, after)) in [
        (Command::Mute(false), (false, false)),
        (Command::Deafen(true), (true, true)),
        (Command::Deafen(false), (false, false)),
        (Command::Mute(true), (true, false)),
        (Command::Deafen(true), (true, true)),
        (Command::Deafen(false), (true, false)),
        (Command::DeafenUnmuted, (true, true)),
        (Command::Deafen(false), (false, false)),
        (Command::Deafen(true), (true, true)),
        (Command::Mute(false), (false, false)),
    ]
    .into_iter()
    .enumerate()
    {
        silence_joining(&mut state, &command);
        assert_eq!((state.muted, state.deafened), after, "step {step}");
    }
}

/// Someone disconnecting this account ends the call with an error, leaving
/// on its way out: what Anti-Disconnect joins again after.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_call_someone_disconnects_ends_with_an_error() {
    assert!(
        backcord_discord::client::test_server().is_some(),
        "set BACKCORD_DISCORD_TEST_SERVER to the fake Discord"
    );
    let _alone = CALLS.lock().await;
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let discord = Discord::start(backcord_discord::token::load().unwrap()).unwrap();
    let mut online = discord.snapshots();
    tokio::time::timeout(
        Duration::from_secs(10),
        online.wait_for(|snapshot| snapshot.status == Status::Online),
    )
    .await
    .expect("the fake Discord answers")
    .unwrap();
    let (_commands, mut received) = mpsc::unbounded_channel();
    let (snapshots, mut states) = watch::channel(State::default());
    let mut state = State::default();
    let call = call(
        &discord,
        "1400000000000000100",
        "1400000000000000103",
        &mut state,
        &mut received,
        &snapshots,
        None,
    );
    let kick = async {
        tokio::time::timeout(
            Duration::from_secs(20),
            states.wait_for(|state| state.phase == Phase::Connected),
        )
        .await
        .expect("the call connects")
        .unwrap();
        control("/_control/voice-kick").await;
        std::future::pending::<()>().await;
    };
    let ended = tokio::time::timeout(Duration::from_secs(20), async {
        tokio::select! {
            ended = call => ended,
            () = kick => unreachable!(),
        }
    })
    .await
    .expect("the call ended");
    assert_eq!(
        ended.unwrap_err().to_string(),
        "You were disconnected from the voice channel."
    );
    assert_eq!(states.borrow().phase, Phase::Leaving);
}

/// A voice server that gives the session up (4006) while Discord still
/// counts this account in the call: the call asks for a server again and goes
/// on, where it ended.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_call_its_voice_server_gives_up_goes_on() {
    goes_on_after("/_control/voice-drop?code=4006", 1).await;
}

/// Given up again as soon as it's back, the call comes back again, where the
/// second time within a minute ended it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_call_given_up_again_and_again_goes_on() {
    goes_on_after("/_control/voice-drop?code=4006", 3).await;
}

/// An outage longer than the connection's own tries, after which Discord
/// still has the account in the call and names no server for it: the call
/// goes back to the one it had, where it ended.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_call_goes_on_after_an_outage() {
    goes_on_after("/_control/voice-drop?away=6", 1).await;
}

/// Joins, has the fake Discord drop the call by `dropped`, and waits for it to
/// be connected again, as many `times`.
async fn goes_on_after(dropped: &str, times: usize) {
    assert!(
        backcord_discord::client::test_server().is_some(),
        "set BACKCORD_DISCORD_TEST_SERVER to the fake Discord"
    );
    let _alone = CALLS.lock().await;
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let discord = Discord::start(backcord_discord::token::load().unwrap()).unwrap();
    let mut online = discord.snapshots();
    tokio::time::timeout(
        Duration::from_secs(10),
        online.wait_for(|snapshot| snapshot.status == Status::Online),
    )
    .await
    .expect("the fake Discord answers")
    .unwrap();
    let (commands, mut received) = mpsc::unbounded_channel();
    let (snapshots, mut states) = watch::channel(State::default());
    let mut state = State::default();
    let call = call(
        &discord,
        "1400000000000000100",
        "1400000000000000103",
        &mut state,
        &mut received,
        &snapshots,
        None,
    );
    let steps = async {
        let drops = [(20, Phase::Reconnecting), (60, Phase::Connected)];
        let drops = drops.into_iter().cycle().take(2 * times);
        for (wait, phase) in std::iter::once((20, Phase::Connected)).chain(drops) {
            if phase == Phase::Reconnecting {
                control(dropped).await;
            }
            tokio::time::timeout(
                Duration::from_secs(wait),
                states.wait_for(|state| state.phase == phase),
            )
            .await
            .unwrap_or_else(|_| panic!("the call never got to {phase:?}"))
            .unwrap();
        }
        commands.send(Command::Leave).unwrap();
    };
    tokio::pin!(call);
    tokio::select! {
        ended = &mut call => panic!("the call ended: {ended:?}"),
        () = steps => {}
    }
    call.await.unwrap();
}

/// The fake Discord's account, once it's online.
async fn online() -> Discord {
    assert!(
        backcord_discord::client::test_server().is_some(),
        "set BACKCORD_DISCORD_TEST_SERVER to the fake Discord"
    );
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let discord = Discord::start(backcord_discord::token::load().unwrap()).unwrap();
    let mut online = discord.snapshots();
    tokio::time::timeout(
        Duration::from_secs(10),
        online.wait_for(|snapshot| snapshot.status == Status::Online),
    )
    .await
    .expect("the fake Discord answers")
    .unwrap();
    discord
}

/// Waits for the call to be as `reached` says.
async fn reaches(
    states: &mut watch::Receiver<State>,
    what: &str,
    reached: impl FnMut(&State) -> bool,
) {
    let found = tokio::time::timeout(Duration::from_secs(40), states.wait_for(reached))
        .await
        .is_ok();
    assert!(found, "never {what}: error {:?}", states.borrow().error);
}

/// A call the computer slept through comes back muted, whatever it was
/// before, and says so until unmuted; one deafened stays deafened, and
/// undeafening doesn't open the microphone.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_call_slept_through_comes_back_muted() {
    let _alone = CALLS.lock().await;
    let discord = online().await;
    let (commands, mut received) = mpsc::unbounded_channel();
    let (snapshots, mut states) = watch::channel(State::default());
    let mut state = State::default();
    let call = call(
        &discord,
        "1400000000000000100",
        "1400000000000000103",
        &mut state,
        &mut received,
        &snapshots,
        None,
    );
    let steps = async {
        let back = |state: &State| {
            state.phase == Phase::Connected && state.warning.as_deref() == Some(BACK_MUTED)
        };
        let connected = |state: &State| state.phase == Phase::Connected;
        reaches(&mut states, "connected", connected).await;
        commands.send(Command::Mute(false)).unwrap();
        reaches(&mut states, "unmuted", |state| !state.muted).await;
        crate::clock::pretend_slept(Duration::from_secs(300));
        reaches(&mut states, "muted", |state| state.muted).await;
        reaches(&mut states, "back", back).await;
        {
            let now = states.borrow();
            assert!(now.muted && !now.deafened);
            assert!(now.camera_phase == CameraPhase::Off && now.sharing.is_none());
        }
        commands.send(Command::Mute(false)).unwrap();
        let unmuted = |state: &State| !state.muted && state.warning.is_none();
        reaches(&mut states, "unmuted again", unmuted).await;

        commands.send(Command::Deafen(true)).unwrap();
        reaches(&mut states, "deafened", |state| state.deafened).await;
        crate::clock::pretend_slept(Duration::from_secs(300));
        reaches(&mut states, "back deafened", back).await;
        assert!(states.borrow().muted && states.borrow().deafened);
        commands.send(Command::Deafen(false)).unwrap();
        reaches(&mut states, "undeafened", |state| !state.deafened).await;
        assert!(states.borrow().muted, "the mute stays");
        commands.send(Command::Leave).unwrap();
    };
    tokio::pin!(call);
    tokio::select! {
        ended = &mut call => panic!("the call ended: {ended:?}"),
        () = steps => {}
    }
    call.await.unwrap();
}

/// Discord giving up on the sleeper, heard as the computer wakes and before
/// the call saw to the sleep, ended it with an error, which Anti-Disconnect
/// joined again after: the call comes back by itself, muted.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_call_discord_ended_during_a_sleep_comes_back_muted() {
    let _alone = CALLS.lock().await;
    let discord = online().await;
    let (commands, mut received) = mpsc::unbounded_channel();
    let (snapshots, mut states) = watch::channel(State::default());
    let mut state = State::default();
    let call = call(
        &discord,
        "1400000000000000100",
        "1400000000000000103",
        &mut state,
        &mut received,
        &snapshots,
        None,
    );
    let steps = async {
        reaches(&mut states, "connected", |state| {
            state.phase == Phase::Connected
        })
        .await;
        commands.send(Command::Mute(false)).unwrap();
        reaches(&mut states, "unmuted", |state| !state.muted).await;
        crate::clock::pretend_slept(Duration::from_secs(300));
        control("/_control/voice-kick").await;
        reaches(&mut states, "back", |state| {
            state.phase == Phase::Connected && state.warning.as_deref() == Some(BACK_MUTED)
        })
        .await;
        assert!(states.borrow().muted);
        commands.send(Command::Leave).unwrap();
    };
    tokio::pin!(call);
    tokio::select! {
        ended = &mut call => panic!("the call ended: {ended:?}"),
        () = steps => {}
    }
    call.await.unwrap();
}

/// Unmuted while it connected, and the computer slept before it had: it
/// connects muted.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_call_that_connects_after_a_sleep_is_muted() {
    let _alone = CALLS.lock().await;
    let discord = online().await;
    control("/_control/voice-discovery?off").await;
    let (commands, mut received) = mpsc::unbounded_channel();
    let (snapshots, mut states) = watch::channel(State::default());
    let mut state = State::default();
    commands.send(Command::Mute(false)).unwrap();
    let call = call(
        &discord,
        "1400000000000000100",
        "1400000000000000103",
        &mut state,
        &mut received,
        &snapshots,
        None,
    );
    let steps = async {
        reaches(&mut states, "unmuted", |state| !state.muted).await;
        crate::clock::pretend_slept(Duration::from_secs(300));
        control("/_control/voice-discovery").await;
        reaches(&mut states, "connected", |state| {
            state.phase == Phase::Connected
        })
        .await;
        assert!(states.borrow().muted);
        commands.send(Command::Leave).unwrap();
    };
    tokio::pin!(call);
    tokio::select! {
        ended = &mut call => panic!("the call ended: {ended:?}"),
        () = steps => {}
    }
    call.await.unwrap();
}

/// A DM's call everyone else left before the sleep ends with it, with no
/// error and nobody rung.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn an_empty_dm_call_slept_through_ends() {
    let _alone = CALLS.lock().await;
    let discord = online().await;
    let (_commands, mut received) = mpsc::unbounded_channel();
    let (snapshots, mut states) = watch::channel(State::default());
    let mut state = State::default();
    let dm = "1400000000000000120";
    let call = call(
        &discord,
        PRIVATE,
        dm,
        &mut state,
        &mut received,
        &snapshots,
        None,
    );
    let steps = async {
        let accompanied = |state: &State| {
            let mut others = state.participants.iter().filter(|one| !one.local);
            state.phase == Phase::Connected && others.any(|one| one.connected)
        };
        reaches(&mut states, "answered", accompanied).await;
        control("/_control/hang-up").await;
        reaches(&mut states, "alone", |state| !accompanied(state)).await;
        crate::clock::pretend_slept(Duration::from_secs(300));
        std::future::pending::<()>().await;
    };
    let ended = tokio::time::timeout(Duration::from_secs(90), async {
        tokio::select! {
            ended = call => ended,
            () = steps => unreachable!(),
        }
    })
    .await
    .expect("the call ended");
    ended.expect("quietly");
    assert_eq!(states.borrow().phase, Phase::Leaving);
}

const LOUNGE: &str = "1400000000000000103";
const CREATE_ROOM: &str = "1400000000000000104";
const ALICE: &str = "1400000000000000001";
const BOB: &str = "1400000000000000002";

/// Everyone is in the call once, and this account in no other channel of the
/// server's, nor on another client: within a second, as a list follows
/// what Discord says apart from the voices.
async fn nobody_doubled(what: &str, states: &watch::Receiver<State>, discord: &Discord) {
    let snapshots = discord.snapshots();
    let started = std::time::Instant::now();
    loop {
        let people: Vec<(String, bool)> = states
            .borrow()
            .participants
            .iter()
            .map(|one| (one.id.clone(), one.local))
            .collect();
        let mut ids: Vec<&String> = people.iter().map(|(id, _)| id).collect();
        ids.sort_unstable();
        let once = ids.windows(2).all(|pair| pair[0] != pair[1]);
        assert!(once, "{what}: {people:?}");
        let own = people.iter().filter(|(_, local)| *local).count();
        let placed = snapshots
            .borrow()
            .voice
            .values()
            .flatten()
            .filter(|member| member.user_id == ALICE)
            .count();
        if (own, placed) == (1, 1) {
            return;
        }
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "{what}: this account is {own} times in {people:?} and in {placed} channels"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// How many times a call identified to the fake's voice server.
async fn identified() -> usize {
    let tokens = control("/_control/voice-identifies").await;
    tokens.matches("fake-voice-token").count()
}

/// Bob, Carol and Dave fall silent before `what` happens; after it they
/// speak again, and Bob is heard within `limit`: on the new connection, where
/// it takes one.
async fn heard_after(
    what: &str,
    happens: &str,
    limit: Duration,
    states: &watch::Receiver<State>,
) -> Duration {
    let bob_speaks = || {
        let state = states.borrow();
        let mut others = state.participants.iter();
        others.any(|one| one.id == BOB && one.speaking.now())
    };
    control("/_control/speakers-stop").await;
    while bob_speaks() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let again = happens.contains("voice-move") || happens.contains("4006");
    let before = identified().await;
    let started = std::time::Instant::now();
    match happens {
        "" => {}
        "sleep" => crate::clock::pretend_slept(Duration::from_secs(300)),
        path => {
            let answer = control(path).await;
            assert!(answer.starts_with("HTTP/1.1 200"), "{what}: {answer}");
        }
    }
    while again && identified().await == before {
        assert!(started.elapsed() < limit, "{what}: no new connection");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let mut asked: Option<std::time::Instant> = None;
    while !bob_speaks() {
        // They speak to the connections there are: again, as one comes back.
        if asked.is_none_or(|at| at.elapsed() >= Duration::from_millis(500)) {
            asked = Some(std::time::Instant::now());
            control("/_control/speakers-stop").await;
            control("/_control/speakers-start").await;
        }
        let state = states.borrow().clone();
        assert!(
            started.elapsed() < limit,
            "{what}: Bob isn't heard after {limit:?}: {:?}, {:?}",
            state.phase,
            state.error
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    started.elapsed()
}

/// The practice call's other half, with Discord's gateway: Bob is heard
/// again in time after the call's socket drops, its voice server changes or
/// gives it up, a moderator moves it there and back, and the computer sleeps;
/// his camera comes and goes; and another device takes the call over. The voices
/// themselves are `voice_bench`'s. `scripts/practice-call` repeats it for
/// BACKCORD_PRACTICE_MINUTES. Muted throughout, it opens no microphone.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_practice_call_goes_on_whatever_discord_does() {
    let _alone = CALLS.lock().await;
    let discord = online().await;
    let minutes: f64 = std::env::var("BACKCORD_PRACTICE_MINUTES")
        .map_or(0.0, |minutes| minutes.parse().expect("a number of minutes"));
    let began = std::time::Instant::now();
    let mut held = None;
    for round in 1.. {
        practice_round(&discord, round).await;
        // Linux lists the files and sockets open; elsewhere none are counted.
        tokio::time::sleep(Duration::from_millis(500)).await;
        let open = std::fs::read_dir("/proc/self/fd").map_or(0, Iterator::count);
        let first = *held.get_or_insert(open);
        assert!(
            open <= first + 8,
            "round {round}: {open} open, from {first}"
        );
        if began.elapsed().as_secs_f64() >= minutes * 60.0 {
            break;
        }
    }
}

async fn practice_round(discord: &Discord, round: u32) {
    let (_commands, mut received) = mpsc::unbounded_channel();
    let (snapshots, mut states) = watch::channel(State::default());
    let mut state = State::default();
    let call = call(
        discord,
        "1400000000000000100",
        LOUNGE,
        &mut state,
        &mut received,
        &snapshots,
        None,
    );
    let steps = async {
        reaches(&mut states, "connected", |state| {
            state.phase == Phase::Connected
        })
        .await;
        let seconds = Duration::from_secs;
        let move_to = |channel: &str| format!("/_control/voice-move?channel={channel}");
        let mut said = format!("| {round} |");
        // The voice server gives a session up for good after 5 s; a sleeper's
        // gateway is given 8 to answer.
        for (what, happens, limit) in [
            ("join", String::new(), seconds(5)),
            ("dropped", "/_control/voice-drop".into(), seconds(5)),
            ("server move", "/_control/voice-move".into(), seconds(5)),
            (
                "given up",
                "/_control/voice-drop?code=4006".into(),
                seconds(12),
            ),
            ("sleep", "sleep".into(), seconds(20)),
        ] {
            let took = heard_after(what, &happens, limit, &states).await;
            nobody_doubled(what, &states, discord).await;
            said.push_str(&[" ", what, " ", &took.as_millis().to_string(), " ms |"].concat());
        }
        // A moderator moves this account to an empty channel, and back:
        // first while the call still comes back from the sleep, which used
        // to ask Discord for the server it had named, and hear nothing.
        let before = identified().await;
        control(&move_to(CREATE_ROOM)).await;
        let started = std::time::Instant::now();
        while identified().await == before {
            assert!(started.elapsed() < seconds(15), "the move isn't followed");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        // Encrypted and at rest, not half made.
        tokio::time::sleep(Duration::from_millis(500)).await;
        reaches(&mut states, "alone there", |state| {
            state.phase == Phase::Connected && state.participants.len() == 1
        })
        .await;
        let took = heard_after("moved back", &move_to(LOUNGE), seconds(8), &states).await;
        nobody_doubled("moved back", &states, discord).await;
        said.push_str(&[" moved back ", &took.as_millis().to_string(), " ms |"].concat());
        for _ in 0..10 {
            for (path, on) in [("/_control/camera", true), ("/_control/camera?off", false)] {
                control(path).await;
                reaches(&mut states, "showing Bob's camera or not", |state| {
                    let mut others = state.participants.iter();
                    others.any(|one| one.id == BOB && one.video.is_some() == on)
                })
                .await;
            }
        }
        nobody_doubled("cameras", &states, discord).await;
        println!("{said}");
        if let Some(path) = std::env::var_os("BACKCORD_PRACTICE_REPORT") {
            use std::io::Write as _;
            let mut report = std::fs::OpenOptions::new();
            let report = report.create(true).append(true).open(path);
            writeln!(report.expect("the report"), "- {said}").expect("the report");
        }
        control("/_control/speakers-stop").await;
        control("/_control/elsewhere").await;
        std::future::pending::<()>().await;
    };
    let ended = tokio::time::timeout(Duration::from_secs(180), async {
        tokio::select! {
            ended = call => ended,
            () = steps => unreachable!(),
        }
    })
    .await
    .expect("the call ended");
    ended.expect("another device took it over, which is no error");
    control("/_control/elsewhere?leave").await;
}

/// Goes through `steps` with a call to the fake's Lounge, which must last
/// until they're over, then waits for it to end.
async fn call_through(
    discord: &Discord,
    received: &mut mpsc::UnboundedReceiver<Command>,
    (state, snapshots): (&mut State, &watch::Sender<State>),
    steps: impl Future<Output = ()>,
) -> Result<()> {
    let call = call(
        discord,
        "1400000000000000100",
        "1400000000000000103",
        state,
        received,
        snapshots,
        None,
    );
    tokio::pin!(call);
    tokio::select! {
        ended = &mut call => panic!("the call ended: {ended:?}"),
        () = steps => {}
    }
    tokio::time::timeout(Duration::from_secs(20), call)
        .await
        .expect("the call ends")
}

/// Something went wrong in the call, then the person left it: it doesn't end
/// with that error, which would read as a drop and join again.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_call_left_after_an_error_isnt_a_drop() {
    let _alone = CALLS.lock().await;
    let discord = online().await;
    let (commands, mut received) = mpsc::unbounded_channel();
    let (snapshots, mut states) = watch::channel(State::default());
    let mut state = State::default();
    let steps = async {
        reaches(&mut states, "connected", |state| {
            state.phase == Phase::Connected
        })
        .await;
        commands.send(Command::Join("another".into())).unwrap();
        reaches(&mut states, "refused", |state| state.error.is_some()).await;
        commands.send(Command::Leave).unwrap();
    };
    call_through(&discord, &mut received, (&mut state, &snapshots), steps)
        .await
        .unwrap();
    assert_eq!((state.phase, state.error), (Phase::Leaving, None));
}

/// A drop the call comes back from leaves the microphone as it was, muted or
/// not, and push to talk on.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_drop_keeps_the_mute_and_push_to_talk() {
    /// Puts voice activation back, however the test ends.
    struct Before(bool);
    impl Drop for Before {
        fn drop(&mut self) {
            crate::push_to_talk::set_on(self.0);
        }
    }
    let _alone = CALLS.lock().await;
    let _before = Before(crate::push_to_talk::on());
    crate::push_to_talk::set_on(true);
    let discord = online().await;
    for muted in [true, false] {
        let (commands, mut received) = mpsc::unbounded_channel();
        let (snapshots, mut states) = watch::channel(State::default());
        let mut state = State::default();
        commands.send(Command::Mute(muted)).unwrap();
        let steps = async {
            reaches(&mut states, "connected", |state| {
                state.phase == Phase::Connected && state.muted == muted
            })
            .await;
            // The mute goes to Discord as the call connects. The fake, asked
            // for anything of a call whose session it gave up, names a server
            // at once: hearing of it after the drop, it brought the call back
            // within the second a drop goes unsaid.
            let mut heard = discord.snapshots();
            let known = heard.wait_for(|snapshot| {
                let mut there = snapshot.voice.get(LOUNGE).into_iter().flatten();
                there.any(|one| one.user_id == ALICE && !one.elsewhere && one.muted == muted)
            });
            tokio::time::timeout(Duration::from_secs(10), known)
                .await
                .unwrap_or_else(|_| panic!("muted {muted}: Discord never heard of it"))
                .unwrap();
            let answer = control("/_control/voice-drop?code=4006").await;
            assert!(
                answer.starts_with("HTTP/1.1 200"),
                "muted {muted}: {answer}"
            );
            reaches(&mut states, &format!("dropped, muted {muted}"), |state| {
                state.phase == Phase::Reconnecting
            })
            .await;
            reaches(&mut states, "back", |state| state.phase == Phase::Connected).await;
            assert_eq!(states.borrow().muted, muted, "as before the drop");
            assert!(crate::push_to_talk::on());
            commands.send(Command::Leave).unwrap();
        };
        call_through(&discord, &mut received, (&mut state, &snapshots), steps)
            .await
            .unwrap();
        assert_eq!(state.muted, muted);
        assert!(crate::push_to_talk::on(), "the call's end leaves it on");
    }
}

/// Moved to another channel while live, the share ends by itself: the fake
/// says nothing of the stream, and the call goes on where the account is.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_call_moved_while_live_ends_the_share() {
    let _alone = CALLS.lock().await;
    let discord = online().await;
    moved_while_live(&discord, "").await;
    // What it said of itself crossed the move, as a mute may.
    moved_while_live(&discord, "&crossed").await;
}

/// Goes live in the Lounge, is moved away as `how` says, and leaves.
async fn moved_while_live(discord: &Discord, how: &str) {
    let (commands, mut received) = mpsc::unbounded_channel();
    let (snapshots, mut states) = watch::channel(State::default());
    let mut state = State::default();
    // This thread runs the call too, whose share takes it.
    let worker = stream_worker::play_share();
    let steps = async {
        reaches(&mut states, "connected", |state| {
            state.phase == Phase::Connected
        })
        .await;
        commands
            .send(Command::GoLive(StreamQuality::default(), false))
            .unwrap();
        reaches(&mut states, "sharing", |state| state.sharing.is_some()).await;
        worker
            .send(Report::Sharing {
                width: 1280,
                height: 720,
            })
            .expect("the share listens");
        worker.send(Report::Streaming).expect("the share listens");
        reaches(&mut states, "live", |state| {
            state
                .sharing
                .as_ref()
                .is_some_and(|sharing| sharing.phase == SharePhase::Live)
        })
        .await;
        // Once Discord has the stream, and all this account said with it.
        let live = |snapshot: &Snapshot| {
            let mut there = snapshot.voice.get(LOUNGE).into_iter().flatten();
            there.any(|one| one.user_id == ALICE && one.streaming)
        };
        let mut seen = discord.snapshots();
        tokio::time::timeout(Duration::from_secs(10), seen.wait_for(|now| live(now)))
            .await
            .expect("Discord shows the stream")
            .unwrap();
        let before = identified().await;
        control(&format!("/_control/voice-move?channel={CREATE_ROOM}{how}")).await;
        reaches(&mut states, "ended", |state| {
            state.sharing.is_none() && state.error.as_deref() == Some(MOVED_WHILE_LIVE)
        })
        .await;
        // A drop goes unsaid for a second: only a new connection tells that
        // the call followed.
        let moved = std::time::Instant::now();
        while identified().await == before {
            assert!(
                moved.elapsed() < Duration::from_secs(15),
                "the move isn't followed"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        reaches(&mut states, "on in the other channel", |state| {
            state.phase == Phase::Connected
        })
        .await;
        commands.send(Command::Leave).unwrap();
    };
    call_through(discord, &mut received, (&mut state, &snapshots), steps)
        .await
        .unwrap();
    assert_eq!(state.error, None);
}

/// A stream refused to a session gone stale keeps its tile while a new
/// session starts and the call joins again there, and is asked for once more.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_stream_refused_to_a_stale_session_is_asked_for_in_the_next() {
    let _alone = CALLS.lock().await;
    let discord = online().await;
    let (commands, mut received) = mpsc::unbounded_channel();
    let (snapshots, mut states) = watch::channel(State::default());
    let mut state = State::default();
    let steps = async {
        reaches(&mut states, "connected", |state| {
            state.phase == Phase::Connected
        })
        .await;
        control("/_control/stale-sessions").await;
        tokio::time::sleep(backcord_discord::service::stale_after()).await;
        let bob = states
            .borrow()
            .participants
            .iter()
            .find(|person| person.streaming)
            .expect("Bob streams")
            .id
            .clone();
        commands.send(Command::Watch(bob.clone())).unwrap();
        reaches(&mut states, "watching", |state| !state.watching.is_empty()).await;
        let asked = async {
            loop {
                let asks = control("/_control/watch-asks").await;
                let sessions: Vec<_> = asks.split("\"session\":").skip(1).collect();
                if sessions.len() > 1 {
                    assert_ne!(sessions[0], sessions[1], "the same session asks");
                    break;
                }
                let now = states.borrow().clone();
                assert!(!now.watching.is_empty(), "the tile went: {:?}", now.error);
                assert_eq!(now.error, None);
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(40), asked)
            .await
            .expect("the stream is asked for again");
        commands.send(Command::Leave).unwrap();
    };
    call_through(&discord, &mut received, (&mut state, &snapshots), steps)
        .await
        .unwrap();
}

/// The voice states asked of the fake since the first `before`, each muted
/// or not.
async fn asked_since(before: usize) -> Vec<bool> {
    let asks = control("/_control/voice-asks").await;
    asks.split("\"self_mute\":")
        .skip(1 + before)
        .map(|ask| ask.starts_with("true"))
        .collect()
}

/// A call that starts unmuted joins so, and the window unmuting it as it
/// connects tells Discord nothing more: that named the channel joined a
/// second time, which took the account back out of the room a bot had just
/// made and moved it to, and the bot disconnected it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_call_joins_as_it_starts_and_says_so_once() {
    let _alone = CALLS.lock().await;
    let discord = online().await;
    // How it joins and what the window asks, then what Discord is told.
    for (unmuted, asks, told) in [
        (true, Some(Command::Mute(false)), vec![false]),
        // Muted after all, which Discord hears a moment later.
        (true, None, vec![false, true]),
        (false, None, vec![true]),
    ] {
        let before = asked_since(0).await.len();
        discord_audio::set_joins(unmuted, false);
        let (commands, mut received) = mpsc::unbounded_channel();
        let (snapshots, mut states) = watch::channel(State::default());
        let mut state = State::default();
        let steps = async {
            reaches(&mut states, "connected", |state| {
                state.phase == Phase::Connected
            })
            .await;
            if let Some(command) = asks {
                commands.send(command).unwrap();
            }
            tokio::time::sleep(STARTS_WAIT + Duration::from_secs(1)).await;
            assert_eq!(asked_since(before).await, told, "unmuted: {unmuted}");
            commands.send(Command::Leave).unwrap();
        };
        let ended = call_through(&discord, &mut received, (&mut state, &snapshots), steps).await;
        discord_audio::set_joins(false, false);
        ended.unwrap();
        // Out of voice before the next one's are counted.
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
}

/// Moved by a bot while the first connection still opens, which Discord ends
/// a moment before it names the new channel's server: the call waits for it
/// and connects there, rather than leaving voice.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_call_moved_while_it_connects_follows() {
    let _alone = CALLS.lock().await;
    let discord = online().await;
    let (commands, mut received) = mpsc::unbounded_channel();
    let (snapshots, mut states) = watch::channel(State::default());
    let mut state = State::default();
    let before = identified().await;
    // Its first connection stays half open.
    control("/_control/voice-discovery?off").await;
    let steps = async {
        let started = std::time::Instant::now();
        while identified().await == before {
            assert!(started.elapsed() < Duration::from_secs(15), "never asked");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let moved =
            format!("/_control/voice-move?channel={CREATE_ROOM}&code=4022&opening&late=2000");
        assert!(control(&moved).await.starts_with("HTTP/1.1 200"));
        control("/_control/voice-discovery").await;
        reaches(&mut states, "connected", |state| {
            state.phase == Phase::Connected
        })
        .await;
        let there = crate::discord::room_id("1400000000000000100", CREATE_ROOM);
        assert_eq!(states.borrow().room.as_ref(), Some(&there));
        commands.send(Command::Leave).unwrap();
    };
    call_through(&discord, &mut received, (&mut state, &snapshots), steps)
        .await
        .unwrap();
    assert_eq!(state.error, None);
}

/// Moved by a moderator, the call goes on where Discord has the account,
/// whether the new server is named after the old one closes, before it, or
/// twice; and when something this account said of itself crossed the move,
/// which takes it back: the call then asked for the channel read first, went
/// to and fro, and ended.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_moved_call_goes_on_however_discord_says_it() {
    let _alone = CALLS.lock().await;
    let discord = online().await;
    for how in ["", "&named=before", "&named=twice", "&crossed"] {
        let (commands, mut received) = mpsc::unbounded_channel();
        let (snapshots, mut states) = watch::channel(State::default());
        let mut state = State::default();
        let steps = async {
            reaches(&mut states, "connected", |state| {
                state.phase == Phase::Connected
            })
            .await;
            let before = identified().await;
            let answer = control(&format!("/_control/voice-move?channel={CREATE_ROOM}{how}")).await;
            assert!(answer.starts_with("HTTP/1.1 200"), "{how}: {answer}");
            let started = std::time::Instant::now();
            while identified().await == before {
                let took = started.elapsed();
                assert!(took < Duration::from_secs(15), "{how}: not followed");
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            // Any going to and fro over, the call is where Discord has it.
            tokio::time::sleep(Duration::from_millis(500)).await;
            let limit = Duration::from_secs(15);
            loop {
                let at = {
                    let snapshot = discord.snapshots().borrow().clone();
                    let mut rooms = snapshot.voice.iter();
                    rooms
                        .find(|(_, there)| there.iter().any(|one| one.user_id == ALICE))
                        .map(|(channel, _)| crate::discord::room_id("1400000000000000100", channel))
                };
                let now = states.borrow().clone();
                if at.is_some() && now.room == at && now.phase == Phase::Connected {
                    break;
                }
                let took = started.elapsed();
                assert!(took < limit, "{how}: in {:?}, not {at:?}", now.room);
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            // And it hears there, or once moved back.
            let lounge = crate::discord::room_id("1400000000000000100", LOUNGE);
            let back = if states.borrow().room.as_ref() == Some(&lounge) {
                String::new()
            } else {
                format!("/_control/voice-move?channel={LOUNGE}")
            };
            heard_after(how, &back, limit, &states).await;
            control("/_control/speakers-stop").await;
            commands.send(Command::Leave).unwrap();
        };
        call_through(&discord, &mut received, (&mut state, &snapshots), steps)
            .await
            .unwrap();
        assert_eq!(state.error, None, "{how}");
    }
}

/// Disconnected by a moderator just as this account muted itself, which
/// Discord takes for joining again: the call ends, and the account isn't
/// left shown in the channel without one.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_kick_crossed_by_a_mute_leaves_nobody_behind() {
    let _alone = CALLS.lock().await;
    let discord = online().await;
    let mut live = discord.live();
    let (_commands, mut received) = mpsc::unbounded_channel();
    let (snapshots, mut states) = watch::channel(State::default());
    let mut state = State::default();
    let call = call(
        &discord,
        "1400000000000000100",
        LOUNGE,
        &mut state,
        &mut received,
        &snapshots,
        None,
    );
    let kick = async {
        reaches(&mut states, "connected", |state| {
            state.phase == Phase::Connected
        })
        .await;
        control("/_control/voice-kick?crossed").await;
        std::future::pending::<()>().await;
    };
    let ended = tokio::time::timeout(Duration::from_secs(20), async {
        tokio::select! {
            ended = call => ended,
            () = kick => unreachable!(),
        }
    })
    .await
    .expect("the call ended");
    assert_eq!(
        ended.unwrap_err().to_string(),
        "You were disconnected from the voice channel."
    );
    // Out, in again by the mute, and out for good.
    let mut seen = Vec::new();
    let settled = async {
        while seen != [false, true, false] {
            match live.recv().await {
                Ok(Live::VoiceLeft { .. }) => seen.push(false),
                // Its own join comes first.
                Ok(Live::VoiceChannel { .. }) if !seen.is_empty() => seen.push(true),
                _ => {}
            }
        }
    };
    let in_time = tokio::time::timeout(Duration::from_secs(10), settled).await;
    assert!(in_time.is_ok(), "left shown in the channel: {seen:?}");
}

/// Discord moves the call's server, and the new one refuses it while the old
/// one would still take it, where the others are no more: the call asks for
/// another rather than go back alone.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
async fn a_call_refused_by_its_new_server_doesnt_go_back_to_the_old() {
    let _alone = CALLS.lock().await;
    let discord = online().await;
    let (commands, mut received) = mpsc::unbounded_channel();
    let (snapshots, mut states) = watch::channel(State::default());
    let mut state = State::default();
    let steps = async {
        reaches(&mut states, "connected", |state| {
            state.phase == Phase::Connected
        })
        .await;
        let before = identified().await;
        control("/_control/voice-move?named=refused").await;
        let started = std::time::Instant::now();
        while identified().await == before {
            assert!(started.elapsed() < Duration::from_secs(30), "it's lost");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let tokens = control("/_control/voice-identifies").await;
        let last = tokens.rfind("fake-voice-token").map(|at| &tokens[at..]);
        assert!(
            last.is_some_and(|last| last.starts_with("fake-voice-token-moved")),
            "back on the old server: {tokens}"
        );
        heard_after("moved", "", Duration::from_secs(8), &states).await;
        control("/_control/speakers-stop").await;
        commands.send(Command::Leave).unwrap();
    };
    call_through(&discord, &mut received, (&mut state, &snapshots), steps)
        .await
        .unwrap();
    assert_eq!(state.error, None);
}
