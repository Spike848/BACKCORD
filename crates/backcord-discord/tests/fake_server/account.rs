//! The account: its session, status, games and activity.

use super::*;

/// A real SDK-shaped IPC exchange all the way to the fake Gateway, while
/// Alice has a custom status. The normal service runner opts in with a private
/// directory so this test never takes the desktop's Discord IPC socket.
#[cfg(target_os = "linux")]
async fn plays_through_rpc(discord: &Discord, server: &str, directory: &std::path::Path) {
    use serde_json::{Value, json};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::UnixStream,
    };

    struct GameProcess {
        child: std::process::Child,
        _directory: tempfile::TempDir,
    }
    impl Drop for GameProcess {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
    let mut detected = if let Some(cache) = std::env::var_os("BACKCORD_DISCORD_GAMES_CACHE") {
        let executable = std::env::current_exe().unwrap();
        let directory = tempfile::tempdir_in(executable.parent().unwrap()).unwrap();
        let game = directory.path().join("backcord_detected_game");
        std::fs::hard_link(executable, &game).unwrap();
        let child = std::process::Command::new(game)
            .args(["--exact", "waits_as_detected_game"])
            .env("BACKCORD_TEST_DETECTED_GAME", "1")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let process = GameProcess {
            child,
            _directory: directory,
        };
        presence_where(server, |p| {
            p["activities"]
                .as_array()
                .is_some_and(|a| a.iter().any(|a| a["name"] == "Detected Fixture"))
        })
        .await;
        let cache = std::path::PathBuf::from(cache);
        let cached: Value = serde_json::from_slice(&std::fs::read(&cache).unwrap()).unwrap();
        assert!(
            cached[0].get("description").is_none(),
            "discard unused remote metadata"
        );
        assert_eq!(
            std::fs::read_to_string(cache.with_extension("etag")).unwrap(),
            r#"compact-v1 W/"fixture-games""#,
            "the CDN's version, to ask with tomorrow, after the compact list's own"
        );
        Some(process)
    } else {
        None
    };

    async fn send(stream: &mut UnixStream, opcode: u32, value: Value) {
        let payload = serde_json::to_vec(&value).unwrap();
        stream.write_u32_le(opcode).await.unwrap();
        stream.write_u32_le(payload.len() as u32).await.unwrap();
        stream.write_all(&payload).await.unwrap();
    }
    async fn receive(stream: &mut UnixStream) -> Value {
        timeout(Duration::from_secs(20), async {
            assert_eq!(stream.read_u32_le().await.unwrap(), 1);
            let size = stream.read_u32_le().await.unwrap();
            assert!(size <= 65536);
            let mut payload = vec![0; size as usize];
            stream.read_exact(&mut payload).await.unwrap();
            serde_json::from_slice(&payload).unwrap()
        })
        .await
        .unwrap()
    }
    async fn connect(directory: &std::path::Path) -> UnixStream {
        let mut stream = UnixStream::connect(directory.join("discord-ipc-0"))
            .await
            .unwrap();
        send(
            &mut stream,
            0,
            json!({"v":1,"client_id":"123456789012345678"}),
        )
        .await;
        assert_eq!(receive(&mut stream).await["evt"], "READY");
        stream
    }
    let mut first = connect(directory).await;
    // PING is an opaque IPC payload and must be echoed as PONG.
    send(&mut first, 3, json!({"ping":1})).await;
    assert_eq!(first.read_u32_le().await.unwrap(), 4);
    let size = first.read_u32_le().await.unwrap();
    let mut pong = vec![0; size as usize];
    first.read_exact(&mut pong).await.unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&pong).unwrap(),
        json!({"ping":1})
    );
    let activity = json!({"details":"In a match","timestamps":{"start":1700000000_u64},
        "assets":{"large_image":"game_cover","large_text":"Fixture",
            "small_image":"https://example.com/badge.png"},
        "buttons":[{"label":"Website","url":"https://example.com/game"}]});
    send(
        &mut first,
        1,
        json!({"cmd":"SET_ACTIVITY","nonce":"game","args":{"pid":42,"activity":activity}}),
    )
    .await;
    let response = receive(&mut first).await;
    assert_eq!(response["nonce"], "game");
    assert!(response["evt"].is_null());
    assert_eq!(response["data"]["name"], "Fixture Game");
    presence_where(server, |presence| {
        let activities = presence["activities"].as_array().unwrap();
        activities
            .iter()
            .any(|a| a["type"] == 4 && a["state"] == "Testing BACKCORD")
            && activities.iter().any(|a| {
                a["name"] == "Fixture Game"
                    && a["application_id"] == "123456789012345678"
                    && a["timestamps"]["start"] == 1700000000000_u64
                    && a["assets"]["large_image"] == "123456789012345679"
                    && a["assets"]["small_image"]
                        == "mp:external/fixture/https/example.com/badge.png"
                    && a["metadata"]["button_urls"][0] == "https://example.com/game"
            })
    })
    .await;
    send(
        &mut first,
        1,
        json!({"cmd":"SET_ACTIVITY","nonce":"invalid",
        "args":{"pid":42,"activity":{"type":4,"state":"Cannot replace custom status"}}}),
    )
    .await;
    let refused = receive(&mut first).await;
    assert_eq!(refused["evt"], "ERROR");
    assert_eq!(refused["nonce"], "invalid");

    let mut second = connect(directory).await;
    send(
        &mut second,
        1,
        json!({"cmd":"SET_ACTIVITY","nonce":"second",
        "args":{"pid":43,"activity":{"details":"Second game"}}}),
    )
    .await;
    assert!(receive(&mut second).await["evt"].is_null());
    presence_where(server, |p| {
        p["activities"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["details"] == "Second game")
    })
    .await;
    // Explicit clear restores the other connected application.
    send(
        &mut second,
        1,
        json!({"cmd":"SET_ACTIVITY","nonce":"clear","args":{"pid":43,"activity":null}}),
    )
    .await;
    assert!(receive(&mut second).await["data"].is_null());
    presence_where(server, |p| {
        p["activities"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["details"] == "In a match")
    })
    .await;
    drop(second);
    // Disconnect without a clear must remove the game, preserving custom status.
    drop(first);
    if detected.is_some() {
        use backcord_discord::game_detection::custom_games::{self, CustomGame};
        custom_games::set(vec![CustomGame {
            executable: "backcord_detected_game".into(),
            name: "My custom game".into(),
        }]);
        presence_where(server, |p| {
            p["activities"]
                .as_array()
                .is_some_and(|a| a.iter().any(|a| a["name"] == "My custom game"))
        })
        .await;
        // The account's menu shows the same game.
        snapshot_where(discord, |snapshot| {
            snapshot
                .playing
                .as_ref()
                .is_some_and(|playing| playing.name == "My custom game")
        })
        .await;
        let mut disabled_client = connect(directory).await;
        send(&mut disabled_client, 1, json!({"cmd":"SET_ACTIVITY","nonce":"before-disable","args":{"pid":44,"activity":{"details":"Before disabling"}}})).await;
        receive(&mut disabled_client).await;
        presence_where(server, |p| {
            p["activities"]
                .as_array()
                .is_some_and(|a| a.iter().any(|a| a["details"] == "Before disabling"))
        })
        .await;
        discord.set_show_game(false).await.unwrap();
        presence_where(server, |p| {
            p["activities"]
                .as_array()
                .is_some_and(|a| a.len() == 1 && a[0]["type"] == 4)
        })
        .await;
        // RPC stays for links and invites while the game isn't shared; what
        // a game says waits for sharing.
        assert!(directory.join("discord-ipc-0").exists());
        send(&mut disabled_client, 1, json!({"cmd":"SET_ACTIVITY","nonce":"hidden","args":{"pid":44,"activity":{"details":"While hidden"}}})).await;
        assert!(receive(&mut disabled_client).await["evt"].is_null());
        snapshot_where(discord, |snapshot| {
            !snapshot.show_game && snapshot.playing.is_none()
        })
        .await;
        assert_eq!(
            control(server, "GET", "/_control/presence", "")
                .matches("While hidden")
                .count(),
            0
        );
        drop(disabled_client);
        discord.set_show_game(true).await.unwrap();
        presence_where(server, |p| {
            p["activities"]
                .as_array()
                .is_some_and(|a| a.iter().any(|a| a["name"] == "My custom game"))
        })
        .await;
        custom_games::set(Vec::new());
        drop(connect(directory).await);
        presence_where(server, |p| {
            p["activities"]
                .as_array()
                .is_some_and(|a| a.iter().any(|a| a["name"] == "Detected Fixture"))
        })
        .await;
        // With no RPC clients left, stopping the actual detected process
        // eventually removes the game, preserving Alice's custom status.
        drop(detected.take());
    }
    presence_where(server, |p| {
        p["activities"]
            .as_array()
            .is_some_and(|a| a.len() == 1 && a[0]["type"] == 4)
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn shows_status_and_games() {
    let Fixture {
        _fake,
        discord,
        server,
        ..
    } = Fixture::start_with_games("shows_status_and_games").await;
    // Alice's custom status from her settings shows from this session, and
    // changing it changes what the session shows.
    let custom = snapshot_where(&discord, |snapshot| snapshot.custom_status.is_some())
        .await
        .custom_status
        .clone()
        .unwrap();
    assert_eq!(
        (custom.text.as_str(), custom.emoji_name.as_deref()),
        ("Testing BACKCORD", Some("🧪"))
    );
    presence_where(server, |presence| {
        presence["activities"][0]["state"] == "Testing BACKCORD"
    })
    .await;
    #[cfg(target_os = "linux")]
    if let Some(directory) = std::env::var_os("BACKCORD_DISCORD_RPC_DIR") {
        plays_through_rpc(&discord, server, std::path::Path::new(&directory)).await;
    }
    let away = CustomStatus {
        text: "Fixing the bridge".into(),
        emoji_name: Some("🔧".into()),
        ..Default::default()
    };
    discord.set_custom_status(Some(away.clone())).await.unwrap();
    snapshot_where(&discord, |snapshot| {
        snapshot.custom_status.as_ref() == Some(&away)
    })
    .await;
    presence_where(server, |presence| {
        presence["activities"][0]["emoji"]["name"] == "🔧"
    })
    .await;
    discord.set_custom_status(None).await.unwrap();
    snapshot_where(&discord, |snapshot| snapshot.custom_status.is_none()).await;
    presence_where(server, |presence| {
        presence["activities"] == serde_json::json!([])
    })
    .await;
    // So does the status.
    discord.set_status("dnd").await.unwrap();
    snapshot_where(&discord, |snapshot| snapshot.presence == "dnd").await;
    presence_where(server, |presence| presence["status"] == "dnd").await;
    discord.set_status("online").await.unwrap();
    presence_where(server, |presence| presence["status"] == "online").await;
}

/// What Alice's settings on the fake say of her status.
fn status_settings(server: &str) -> settings::StatusSettings {
    let answer: serde_json::Value =
        serde_json::from_str(&control(server, "GET", "/_control/settings", "")).unwrap();
    settings::read(answer["settings"].as_str().unwrap())
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn status_custom_status_and_game_sharing_keep_each_other() {
    let Fixture {
        _fake,
        discord,
        server,
        ..
    } = Fixture::start("status_custom_status_and_game_sharing_keep_each_other").await;
    snapshot_where(&discord, |snapshot| snapshot.custom_status.is_some()).await;
    // A new custom status keeps the status: Discord resets what a write of
    // the settings' status leaves out.
    discord.set_status("dnd").await.unwrap();
    let away = CustomStatus {
        text: "Fixing the bridge".into(),
        emoji_name: Some("🔧".into()),
        ..Default::default()
    };
    discord.set_custom_status(Some(away.clone())).await.unwrap();
    let settings = status_settings(server);
    assert_eq!(settings.status.as_deref(), Some("dnd"));
    assert_eq!(settings.custom, Some(Some(away.clone())));
    presence_where(server, |presence| {
        presence["status"] == "dnd" && presence["activities"][0]["emoji"]["name"] == "🔧"
    })
    .await;
    // Sharing games or not keeps both.
    discord.set_show_game(false).await.unwrap();
    let settings = status_settings(server);
    assert_eq!(
        (
            settings.status.as_deref(),
            settings.custom,
            settings.show_game
        ),
        (Some("dnd"), Some(Some(away.clone())), Some(false))
    );
    // A new status keeps the custom status and the game sharing.
    discord.set_status("idle").await.unwrap();
    let settings = status_settings(server);
    assert_eq!(
        (
            settings.status.as_deref(),
            settings.custom,
            settings.show_game
        ),
        (Some("idle"), Some(Some(away.clone())), Some(false))
    );
    presence_where(server, |presence| {
        presence["status"] == "idle" && presence["activities"][0]["state"] == "Fixing the bridge"
    })
    .await;
    // Two saves at once each keep what the other changed.
    let lunch = CustomStatus {
        text: "Lunch".into(),
        ..Default::default()
    };
    let (status, custom) = tokio::join!(
        discord.set_status("dnd"),
        discord.set_custom_status(Some(lunch.clone()))
    );
    status.unwrap();
    custom.unwrap();
    let settings = status_settings(server);
    assert_eq!(
        (
            settings.status.as_deref(),
            settings.custom,
            settings.show_game
        ),
        (Some("dnd"), Some(Some(lunch)), Some(false))
    );
    presence_where(server, |presence| {
        presence["status"] == "dnd" && presence["activities"][0]["state"] == "Lunch"
    })
    .await;
    // Two changes to the same field keep the order they were asked in,
    // however their requests end up going.
    let idle_later = discord.set_status("idle");
    let invisible = discord.set_status("invisible");
    invisible.await.unwrap();
    idle_later.await.unwrap();
    assert_eq!(
        status_settings(server).status.as_deref(),
        Some("invisible"),
        "the last asked for wins"
    );
    presence_where(server, |presence| presence["status"] == "invisible").await;
    // As in Discord's client, each change starts from the settings Discord
    // sent, never from asking for them.
    let answer: serde_json::Value =
        serde_json::from_str(&control(server, "GET", "/_control/settings", "")).unwrap();
    assert_eq!(answer["reads"], 0, "no GET /users/@me/settings-proto/1");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn a_change_another_device_undid_goes_again() {
    let Fixture {
        _fake,
        discord,
        server,
        ..
    } = Fixture::start("a_change_another_device_undid_goes_again").await;
    let started = snapshot_where(&discord, |snapshot| snapshot.status_settings.is_some())
        .await
        .status_settings
        .clone();
    let before: serde_json::Value =
        serde_json::from_str(&control(server, "GET", "/_control/settings", "")).unwrap();
    discord.set_show_game(false).await.unwrap();
    assert_eq!(status_settings(server).show_game, Some(false));
    snapshot_where(&discord, |snapshot| snapshot.status_settings != started).await;
    // The phone puts the settings back as they were.
    let answer = reqwest::Client::new()
        .patch(format!("{server}/api/v9/users/@me/settings-proto/1"))
        .header("authorization", client::TEST_TOKEN)
        .header("content-type", "application/json")
        .body(serde_json::json!({"settings": before["settings"]}).to_string())
        .send()
        .await
        .unwrap();
    assert!(answer.status().is_success(), "{}", answer.status());
    snapshot_where(&discord, |snapshot| snapshot.status_settings == started).await;
    assert_ne!(status_settings(server).show_game, Some(false));
    // The same change as before, byte for byte, still goes.
    discord.set_show_game(false).await.unwrap();
    assert_eq!(status_settings(server).show_game, Some(false));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn shows_the_accounts_own_activities_from_its_other_sessions() {
    let Fixture {
        _fake,
        discord,
        server,
        ..
    } = Fixture::start("shows_the_accounts_own_activities_from_its_other_sessions").await;
    // A custom status has its own line, so this session shows nothing yet.
    let snapshot = snapshot_where(&discord, |snapshot| snapshot.custom_status.is_some()).await;
    assert!(snapshot.own_activities.is_empty());
    // Her phone plays a song, which her own profile shows, as Discord's
    // client shows another session's activities.
    post_control(server, "/_control/other-session", "");
    let snapshot = snapshot_where(&discord, |snapshot| !snapshot.own_activities.is_empty()).await;
    let song = &snapshot.own_activities[0];
    assert_eq!(song.kind, backcord_discord::activity::Kind::Listening);
    assert_eq!(song.details.as_deref(), Some("Song on the phone"));
    assert!(song.start.is_some() && song.end.is_some());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn fetches_the_activity_feed_and_who_a_channel_may_show() {
    let Fixture {
        _fake,
        discord,
        server,
        guild,
        general,
        bob,
        ..
    } = Fixture::start("activity_feed").await;
    let feed = discord.activity_feed().await.unwrap();
    assert_eq!(feed.refresh_token.as_deref(), Some("fake-feed-token"));
    assert_eq!(feed.wait_ms, Some(300_000));
    let titles: Vec<&str> = feed.entries.iter().map(|entry| &*entry.title).collect();
    assert_eq!(
        titles,
        [
            "Factorio",
            "Marconi Union",
            "Celeste",
            "Factorio",
            "Marconi Union",
            "Nobody's game",
        ],
    );
    assert!(feed.entries[0].live);
    assert!(!feed.entries[2].live);
    assert_eq!(feed.entries[3].hours, Some(13));
    assert_eq!(feed.entries[4].tracks, Some(31));

    // The second asks from where the first left off.
    discord.activity_feed().await.unwrap();
    let fetches = control(server, "GET", "/_control/activity-fetches", "");
    assert_eq!(fetches, r#"[null,"fake-feed-token"]"#);

    let mut live = discord.live();
    post_control(server, "/_control/activity-stale", "");
    let stale = live_where(&mut live, |event| match event {
        Live::ActivityFeedStale { refresh_after_ms } => Some(refresh_after_ms),
        _ => None,
    })
    .await;
    assert_eq!(stale, Some(0));

    let users: Vec<std::sync::Arc<str>> = feed
        .entries
        .iter()
        .map(|entry| entry.author.clone())
        .collect();
    let people = discord.activity_people(&guild, &general, &users).await;
    assert!(people.iter().any(|person| &*person.id == bob.as_str()));
    assert!(
        people
            .iter()
            .all(|person| &*person.id != "1400000000000000999"),
        "someone in no server shared with the account stays out",
    );
    assert_eq!(
        people
            .iter()
            .find(|person| &*person.id == bob.as_str())
            .map(|person| &*person.name),
        Some("Bob"),
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn resumes_the_gateway() {
    let Fixture {
        _fake,
        discord,
        server,
        ..
    } = Fixture::start("resumes_the_gateway").await;
    let mut live = discord.live();
    // Discord asks the gateway to reconnect: the session resumes, without a
    // new identify, and carries on.
    post_control(server, "/_control/gateway-reconnect", "");
    timeout(WAIT, async {
        while self::control(server, "GET", "/_control/sessions", "")
            != r#"{"identifies":1,"resumes":1}"#
        {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the session didn't resume");
    post_control(server, "/_control/typing", "");
    live_where(&mut live, |event| {
        matches!(event, Live::Typing { .. }).then_some(())
    })
    .await;
    assert_eq!(discord.snapshots().borrow().status, Status::Online);
}

/// The gateway says the login failed (4004) while the account still answers:
/// BACKCORD checks, connects again and stays signed in, never signing out on
/// Discord's gateway's word alone.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn a_4004_the_account_still_answers_to_keeps_the_login() {
    let Fixture {
        _fake,
        discord,
        server,
        ..
    } = Fixture::start("a_4004_the_account_still_answers_to_keeps_the_login").await;
    let mut live = discord.live();
    post_control(server, "/_control/gateway-close?code=4004", "");
    timeout(WAIT, async {
        while !self::control(server, "GET", "/_control/sessions", "").contains(r#""identifies":2"#)
        {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("BACKCORD didn't connect again after a 4004 the account still answers to");
    post_control(server, "/_control/typing", "");
    live_where(&mut live, |event| {
        matches!(event, Live::Typing { .. }).then_some(())
    })
    .await;
    assert_eq!(discord.snapshots().borrow().status, Status::Online);
}

/// A close about how BACKCORD connected (4013, invalid intents) stops the
/// session but never reads as a refused login: the account stays.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn a_close_about_the_connection_keeps_the_login() {
    let Fixture {
        _fake,
        discord,
        server,
        ..
    } = Fixture::start("a_close_about_the_connection_keeps_the_login").await;
    let mut snapshots = discord.snapshots();
    post_control(server, "/_control/gateway-close?code=4013", "");
    let status = timeout(WAIT, async {
        loop {
            let status = snapshots.borrow_and_update().status.clone();
            if let Status::Offline(reason) = &status
                && reason.contains("4013")
            {
                return status;
            }
            snapshots.changed().await.expect("the session went on");
        }
    })
    .await
    .expect("the session didn't stop on 4013");
    let Status::Offline(reason) = status else {
        unreachable!()
    };
    assert_ne!(reason, backcord_discord::service::REFUSED_LOGIN);
    assert!(reason.contains("Your login is kept"), "{reason}");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn links_by_qr_code() {
    let Fixture { _fake, server, .. } = Fixture::start("links_by_qr_code").await;
    // Linking by QR code: the code shows, Alice scans it and confirms on her
    // phone, and the login arrives.
    let (steps, mut shown) = tokio::sync::mpsc::unbounded_channel();
    let linking = tokio::spawn(remote_auth::link(move |step| {
        let _ = steps.send(step);
    }));
    let Step::Code(code) = next_step(&mut shown).await else {
        panic!("no code")
    };
    assert!(code.starts_with("https://discord.com/ra/"), "{code}");
    post_control(server, "/_control/qr-scan", "");
    assert!(matches!(next_step(&mut shown).await, Step::Scanned { name, .. } if name == "alice"));
    post_control(server, "/_control/qr-confirm", "");
    let login = timeout(WAIT, linking).await.unwrap().unwrap().unwrap();
    assert_eq!(login, client::TEST_TOKEN);

    // Saying no on the phone stops linking.
    let (steps, mut shown) = tokio::sync::mpsc::unbounded_channel();
    let linking = tokio::spawn(remote_auth::link(move |step| {
        let _ = steps.send(step);
    }));
    assert!(matches!(next_step(&mut shown).await, Step::Code(_)));
    post_control(server, "/_control/qr-cancel", "");
    let refused = timeout(WAIT, linking).await.unwrap().unwrap().unwrap_err();
    assert_eq!(
        refused.downcast_ref(),
        Some(&remote_auth::Stopped::Cancelled)
    );

    // Discord asks for a captcha after phone approval (the gateway closing
    // normally), and spends the ticket as it asks: each solution goes with a
    // new code's ticket, scanned and confirmed again, and a second challenge
    // with its own data does the same.
    post_control(server, "/_control/qr-captcha?twice", "");
    let traded_before = qr_exchanges(server).len();
    let (steps, mut shown) = tokio::sync::mpsc::unbounded_channel();
    let linking = tokio::spawn(remote_auth::link(move |step| {
        let _ = steps.send(step);
    }));
    assert!(matches!(next_step(&mut shown).await, Step::Code(_)));
    post_control(server, "/_control/qr-scan", "");
    assert!(matches!(next_step(&mut shown).await, Step::Scanned { .. }));
    post_control(server, "/_control/qr-confirm?close", "");
    let browser = reqwest::Client::new();
    for (rqdata, solution) in [
        ("fake-rqdata", "solved"),
        ("second-rqdata", "second-solution"),
    ] {
        let Step::Captcha(page) = next_step(&mut shown).await else {
            panic!("no captcha")
        };
        let html = browser
            .get(&page)
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert!(html.contains(r#""fake-sitekey""#));
        assert!(html.contains(rqdata));
        let answer = browser.post(&page).body(solution).send().await.unwrap();
        assert_eq!(answer.status(), reqwest::StatusCode::NO_CONTENT);
        rescan(server, &mut shown).await;
    }
    let login = timeout(WAIT, linking).await.unwrap().unwrap().unwrap();
    assert_eq!(login, client::TEST_TOKEN);
    // Each ticket went once, as the login page sends it, the first without
    // a captcha and each after with the solution before it.
    let traded = qr_exchanges(server).split_off(traded_before);
    let captchas: Vec<_> = traded
        .iter()
        .map(|trade| trade["captcha"].as_str())
        .collect();
    assert_eq!(captchas, [None, Some("solved"), Some("second-solution")]);
    let tickets: std::collections::HashSet<_> =
        traded.iter().map(|trade| trade["ticket"].clone()).collect();
    assert_eq!(tickets.len(), traded.len(), "a ticket went twice");
    for trade in &traded {
        assert_eq!(trade["origin"], "https://discord.com", "{trade}");
        assert_eq!(trade["referer"], "https://discord.com/login", "{trade}");
        assert!(trade["fingerprint"].is_string(), "{trade}");
    }

    // BACKCORD sent back the device cookie the API set, once it had it: the API
    // set it once, or twice if the first requests went together.
    let cookies: serde_json::Value =
        serde_json::from_str(&self::control(server, "GET", "/_control/cookies", "")).unwrap();
    // The cookie jar outlives each test's fake, so this one may find it
    // already set.
    assert!(cookies["returned"].as_u64().unwrap() > 0, "{cookies}");
    assert!(cookies["set"].as_u64().unwrap() <= 2, "{cookies}");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn reports_a_rejected_qr_ticket_after_two_captchas() {
    let Fixture { _fake, server, .. } =
        Fixture::start("reports_a_rejected_qr_ticket_after_two_captchas").await;
    post_control(server, "/_control/qr-captcha?twice&reject", "");
    let (steps, mut shown) = tokio::sync::mpsc::unbounded_channel();
    let linking = tokio::spawn(remote_auth::link(move |step| {
        let _ = steps.send(step);
    }));
    assert!(matches!(next_step(&mut shown).await, Step::Code(_)));
    post_control(server, "/_control/qr-scan", "");
    assert!(matches!(next_step(&mut shown).await, Step::Scanned { .. }));
    post_control(server, "/_control/qr-confirm", "");
    let browser = reqwest::Client::new();
    for solution in ["solved", "second-solution"] {
        let Step::Captcha(page) = next_step(&mut shown).await else {
            panic!("no captcha");
        };
        let status = browser
            .post(&page)
            .body(solution)
            .send()
            .await
            .unwrap()
            .status();
        assert_eq!(status, reqwest::StatusCode::NO_CONTENT);
        rescan(server, &mut shown).await;
    }
    let error = timeout(WAIT, linking).await.unwrap().unwrap().unwrap_err();
    assert_eq!(backcord_discord::api::code(&error), Some(20042));
    assert_eq!(
        error.to_string(),
        "Discord rejected the QR sign-in ticket. Try again with a new code."
    );
    assert!(shown.recv().await.is_none());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn refreshes_the_login_and_signs_out() {
    let Fixture {
        _fake,
        discord,
        server,
        guild,
        ..
    } = Fixture::start("refreshes_the_login_and_signs_out").await;
    // Discord refreshes the login in a READY: BACKCORD asks with the new one
    // from then on, and keeps it, and so does the account saved to switch
    // back to, which would otherwise sign in later with the replaced one.
    // The fake takes only the latest, and hands the first back the same way
    // for the tests after these.
    let saved = token::Saved {
        id: "alice-saved".into(),
        name: "alice".into(),
        avatar: None,
    };
    token::keep_saved(&saved, client::TEST_TOKEN).unwrap();
    for login in ["backcord-refreshed-token", client::TEST_TOKEN] {
        post_control(server, "/_control/refresh-token", login);
        timeout(Duration::from_secs(30), async {
            while token::load().unwrap() != login || token::saved_login(&saved.id).unwrap() != login
            {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("the refreshed login wasn't kept, linked and saved");
        discord.own_profile(Some(&guild)).await.unwrap();
    }

    // Discord ends the saved account's login: it stays, with no login, for
    // the sign-in to offer again with what it signs in with typed; not
    // among those to switch to. Signing in to it again makes it one.
    token::note_sign_in_name(&saved.id, "alice@example.com").unwrap();
    // Another account is kept after it: it stays before that one.
    let other = token::Saved {
        id: "bob-saved".into(),
        name: "bob".into(),
        avatar: None,
    };
    token::keep_saved(&other, client::TEST_TOKEN).unwrap();
    token::ended(&saved).unwrap();
    assert!(token::saved().iter().all(|kept| kept.id != saved.id));
    assert!(token::saved_login(&saved.id).is_err());
    let out = token::signed_out();
    assert!(
        out.iter().any(|account| account.id == saved.id
            && account.name == "alice"
            && account.sign_in_name.as_deref() == Some("alice@example.com")
            && account.before == 1),
        "{out:?}"
    );
    token::forget_saved(&other.id).unwrap();
    token::keep_saved(&saved, client::TEST_TOKEN).unwrap();
    assert!(
        token::signed_out()
            .iter()
            .all(|account| account.id != saved.id)
    );
    assert_eq!(token::saved_login(&saved.id).unwrap(), client::TEST_TOKEN);
    token::forget_saved(&saved.id).unwrap();
    assert!(
        token::signed_out().is_empty() && token::saved().iter().all(|kept| kept.id != saved.id)
    );

    // A saved account that can't be linked leaves the one linked as it was.
    let broken = token::Saved {
        id: "broken-saved".into(),
        name: "broken".into(),
        avatar: None,
    };
    token::keep_saved(&broken, "not a login").unwrap();
    assert!(token::use_saved(&broken.id).is_err());
    assert_eq!(token::load().unwrap(), client::TEST_TOKEN);
    token::forget_saved(&broken.id).unwrap();

    // One Discord refuses is offered as signed out, and the login linked
    // stays; a check of a login it no longer has changes nothing.
    let refused = token::Saved {
        id: "refused-saved".into(),
        name: "refused".into(),
        avatar: None,
    };
    token::keep_saved(&refused, "refused-login").unwrap();
    assert!(!token::saved_ended(&refused.id, "an-older-login").unwrap());
    assert!(token::saved_login(&refused.id).is_ok());
    assert!(token::saved_ended(&refused.id, "refused-login").unwrap());
    assert!(token::saved_login(&refused.id).is_err());
    assert!(token::saved().iter().all(|kept| kept.id != refused.id));
    let out = token::signed_out();
    assert!(
        out.iter()
            .any(|account| account.id == refused.id && account.name == "refused")
    );
    assert_eq!(token::load().unwrap(), client::TEST_TOKEN);
    // Nor is the linked one's taken for it.
    token::keep_saved(&refused, client::TEST_TOKEN).unwrap();
    assert!(!token::saved_ended(&refused.id, client::TEST_TOKEN).unwrap());
    token::forget_saved(&refused.id).unwrap();

    // Signing out ends the session on Discord.
    discord.logout().await.unwrap();
    assert_eq!(self::control(server, "GET", "/_control/logouts", ""), "1");
}

/// What linking showed next.
/// After a captcha, the new code that takes its solution: shown, scanned
/// and confirmed on the phone again.
async fn rescan(server: &str, shown: &mut tokio::sync::mpsc::UnboundedReceiver<Step>) {
    assert!(
        matches!(next_step(shown).await, Step::Code(_)),
        "no new code after the captcha"
    );
    post_control(server, "/_control/qr-scan", "");
    assert!(matches!(next_step(shown).await, Step::Scanned { .. }));
    post_control(server, "/_control/qr-confirm", "");
}

/// Each QR ticket the fake was sent, with the headers it came with.
fn qr_exchanges(server: &str) -> Vec<serde_json::Value> {
    serde_json::from_str(&self::control(server, "GET", "/_control/qr-exchanges", "")).unwrap()
}

async fn next_step(shown: &mut tokio::sync::mpsc::UnboundedReceiver<Step>) -> Step {
    timeout(WAIT, shown.recv())
        .await
        .expect("timed out linking")
        .expect("linking stopped")
}

/// Devices, as Discord's Devices settings list them: this one marked by
/// READY's session hash, one signed out, which Discord confirms with 2FA
/// while it asks, then the rest but this one.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn lists_and_signs_out_devices() {
    use backcord_discord::mfa::Method;
    let fixture = Fixture::start("lists_and_signs_out_devices").await;
    let (discord, server) = (&fixture.discord, fixture.server);
    let account = fixture.snapshot.account.as_ref().unwrap();
    assert_eq!(account.auth_session.as_deref(), Some("fake"));
    assert!(account.email_verified);
    let devices = discord.devices().await.unwrap();
    let hashes: Vec<&str> = devices
        .iter()
        .map(|device| device.id_hash.as_str())
        .collect();
    assert_eq!(hashes, ["fake", "fake-phone", "fake-browser"]);
    assert_eq!(devices[1].os.as_deref(), Some("Android"));
    assert_eq!(devices[1].platform.as_deref(), Some("Discord Android"));
    assert_eq!(
        devices[1].location.as_deref(),
        Some("Milan, Lombardy, Italy")
    );
    assert_eq!(devices[2].location, None);

    post_control(server, "/_control/mfa", "");
    let mut live = discord.live();
    let phone = vec!["fake-phone".to_owned()];
    let logout = tokio::spawn({
        let discord = discord.clone();
        async move {
            discord
                .stepping_up(|| discord.log_out_devices(&phone))
                .await
        }
    });
    let id = live_where(&mut live, |live| match live {
        Live::MfaRequired { id, .. } => Some(id),
        _ => None,
    })
    .await;
    discord
        .finish_mfa(id, Method::Totp, "123456")
        .await
        .unwrap();
    logout.await.unwrap().unwrap();
    post_control(server, "/_control/mfa?off", "");
    let left: Vec<String> =
        serde_json::from_str(&control(server, "GET", "/_control/devices", "")).unwrap();
    assert_eq!(left, ["fake", "fake-browser"]);
    discord
        .log_out_devices(&["fake-browser".to_owned()])
        .await
        .unwrap();
    let left: Vec<String> =
        serde_json::from_str(&control(server, "GET", "/_control/devices", "")).unwrap();
    assert_eq!(left, ["fake"]);
}

/// The username, the email and the password, as My Account changes them:
/// each needs the password, a username taken is said before and refused,
/// a verified email changes with the code emailed there first, and a new
/// password gives a new login, which BACKCORD asks with and keeps.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn changes_the_username_email_and_password() {
    let fixture = Fixture::start("changes_the_username_email_and_password").await;
    let (discord, server) = (&fixture.discord, fixture.server);
    assert!(discord.username_taken("bob").await.unwrap());
    assert!(!discord.username_taken("alice_new").await.unwrap());
    let wrong = discord
        .change_username("alice_new", "nope")
        .await
        .unwrap_err();
    assert_eq!(wrong.to_string(), "Password: Password does not match.");
    let taken = discord
        .change_username("bob", "password")
        .await
        .unwrap_err();
    assert!(
        taken
            .to_string()
            .starts_with("Username: Username is unavailable"),
        "{taken}"
    );
    discord
        .change_username("alice_new", "password")
        .await
        .unwrap();

    let unverified = discord
        .change_email("alice@new.example", "password", None)
        .await
        .unwrap_err();
    assert_eq!(
        unverified.to_string(),
        "Email token: Verify your current email first."
    );
    discord.send_email_code().await.unwrap();
    assert!(discord.verify_email_code("000000").await.is_err());
    let token = discord.verify_email_code("123456").await.unwrap();
    discord
        .change_email("alice@new.example", "password", Some(&token))
        .await
        .unwrap();

    let short = discord
        .change_password("password", "short")
        .await
        .unwrap_err();
    assert_eq!(
        short.to_string(),
        "New password: Must be between 8 and 72 in length."
    );
    let changes = token::login_changes();
    discord
        .change_password("password", "a much longer password")
        .await
        .unwrap();
    // The new login asks from now on, and is the one kept.
    assert!(!discord.devices().await.unwrap().is_empty());
    // Kept a moment later, and told to what signed in by itself.
    for _ in 0..100 {
        if token::login_changes() > changes {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(token::login_changes() > changes);
    assert_eq!(
        token::load().unwrap(),
        format!("{}.new1", client::TEST_TOKEN)
    );
    let changes: serde_json::Value =
        serde_json::from_str(&control(server, "GET", "/_control/account-changes", "")).unwrap();
    assert_eq!(
        changes,
        serde_json::json!([
            {"username": "alice_new"},
            {"email": "alice@new.example"},
            {"new_password": true},
        ])
    );
}

/// Two-factor authentication with an authenticator app, as Discord's
/// client turns it on: the password checked first, then the secret with
/// a code from the app, which gives a new login and the backup codes; the
/// backup codes shown again with the key emailed; and turning it off,
/// which Discord confirms with it first.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn turns_two_factor_authentication_on_and_off() {
    use backcord_discord::mfa::Method;
    let fixture = Fixture::start("turns_two_factor_authentication_on_and_off").await;
    let (discord, server) = (&fixture.discord, fixture.server);
    assert!(discord.check_totp_password("nope").await.is_err());
    discord.check_totp_password("password").await.unwrap();
    let secret = backcord_discord::security::new_totp_secret();
    let wrong = discord.enable_totp("password", &secret, "000000").await;
    assert!(wrong.is_err());
    let code = control(
        server,
        "GET",
        &format!("/_control/totp-code?secret={secret}"),
        "",
    );
    let codes = discord
        .enable_totp("password", &secret, &code)
        .await
        .unwrap();
    assert_eq!(codes.len(), 8);
    assert!(codes[0].consumed && !codes[1].consumed);
    snapshot_where(discord, |snapshot| {
        snapshot
            .account
            .as_ref()
            .is_some_and(|account| account.mfa_enabled)
    })
    .await;
    assert_ne!(
        token::load().unwrap(),
        client::TEST_TOKEN,
        "the new login is kept"
    );

    let nonce = discord.backup_codes_challenge("password").await.unwrap();
    assert!(discord.backup_codes("wrong", &nonce).await.is_err());
    let nonce = discord.backup_codes_challenge("password").await.unwrap();
    assert_eq!(
        discord.backup_codes("backupkey", &nonce).await.unwrap(),
        codes
    );

    let mut live = discord.live();
    let disable = tokio::spawn({
        let discord = discord.clone();
        async move { discord.stepping_up(|| discord.disable_totp()).await }
    });
    let id = live_where(&mut live, |live| match live {
        Live::MfaRequired { id, .. } => Some(id),
        _ => None,
    })
    .await;
    discord
        .finish_mfa(id, Method::Totp, "123456")
        .await
        .unwrap();
    disable.await.unwrap().unwrap();
    snapshot_where(discord, |snapshot| {
        snapshot
            .account
            .as_ref()
            .is_some_and(|account| !account.mfa_enabled)
    })
    .await;
}

/// Account Info and Password & Security as Discord's settings read and
/// change them: the email, the phone (none, then added with the code
/// texted and the password, then removed), the age group, the security
/// key (removed), texted codes refused without 2FA, and the verifying
/// email sent again.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn reads_and_changes_the_phone_and_security_keys() {
    let fixture = Fixture::start("reads_and_changes_the_phone_and_security_keys").await;
    let (discord, server) = (&fixture.discord, fixture.server);
    let (info, keys) = discord.account_info().await.unwrap();
    assert_eq!(info.email.as_deref(), Some("alice@example.org"));
    assert!(info.verified);
    assert_eq!(info.phone, None);
    assert_eq!(info.age, 4, "an adult by Discord's signals");
    assert!(!info.sms);
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0].name, "AlienKey");

    assert!(discord.send_phone_code("333").await.is_err());
    discord.send_phone_code("+393331234567").await.unwrap();
    assert!(
        discord
            .verify_phone("+393331234567", "000000")
            .await
            .is_err()
    );
    let token = discord
        .verify_phone("+393331234567", "654321")
        .await
        .unwrap();
    let wrong = discord.add_phone(&token, "nope").await.unwrap_err();
    assert_eq!(wrong.to_string(), "Password: Password does not match.");
    discord.add_phone(&token, "password").await.unwrap();
    let (info, _) = discord.account_info().await.unwrap();
    assert_eq!(info.phone.as_deref(), Some("+393331234567"));
    assert!(
        discord.set_sms_mfa(true, "password").await.is_err(),
        "texted codes need 2FA on"
    );

    // Renamed as its Options' Rename does, 1 to 32 characters.
    assert!(
        discord
            .rename_security_key(&keys[0].id, &"k".repeat(33))
            .await
            .is_err()
    );
    discord
        .rename_security_key(&keys[0].id, "Desk key")
        .await
        .unwrap();
    let (_, renamed) = discord.account_info().await.unwrap();
    assert_eq!(renamed[0].name, "Desk key");

    discord.remove_security_key(&keys[0].id).await.unwrap();
    discord.remove_phone("password").await.unwrap();
    discord.resend_verification().await.unwrap();
    discord.accept_agreements().await.unwrap();
    let state: serde_json::Value =
        serde_json::from_str(&control(server, "GET", "/_control/account-state", "")).unwrap();
    assert_eq!(state["agreements"], 1);
    assert_eq!(state["phone"], serde_json::Value::Null);
    assert_eq!(state["keys"], serde_json::json!([]));
    assert_eq!(state["resent"], 1);
}

/// Register a Security Key: Discord's ticket and creation options, the
/// new credential's JSON as Windows' authenticator would answer, a name too
/// long refused, and the key then listed.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn adds_a_passkey_with_the_ticket_and_its_options() {
    use backcord_discord::webauthn::{Attestation, Creation};
    let fixture = Fixture::start("adds_a_passkey_with_the_ticket_and_its_options").await;
    let discord = &fixture.discord;
    let made = |options: &str| {
        let creation = Creation::parse(options).expect("creation options");
        assert_eq!(creation.exclude, [b"key-one".to_vec()], "the key she has");
        Attestation {
            credential_id: b"key-two".to_vec(),
            attestation_object: vec![0xa3, 1, 2],
            client_data_json: creation.client_data_json(),
            transports: vec!["internal"],
            attachment: Some("platform"),
        }
        .credential_json()
    };
    let (ticket, options) = discord.start_security_key().await.unwrap();
    assert!(
        discord
            .finish_security_key(&"k".repeat(33), &ticket, &made(&options))
            .await
            .is_err(),
        "a name of 33 characters"
    );
    let (ticket, options) = discord.start_security_key().await.unwrap();
    // A ticket is taken once.
    discord
        .finish_security_key("Laptop", &ticket, &made(&options))
        .await
        .unwrap();
    assert!(
        discord
            .finish_security_key("Again", &ticket, &made(&options))
            .await
            .is_err()
    );
    let (_, keys) = discord.account_info().await.unwrap();
    assert_eq!(
        keys.iter().map(|key| key.name.as_str()).collect::<Vec<_>>(),
        ["AlienKey", "Laptop"]
    );
}

/// Account Status and the account's removal: the standing with a
/// violation still counting and one expired, a review asked with a reason
/// (and one out of range refused), after which it's pending; the page that
/// checks the age; and deleting the account, which takes the password and
/// waits for 2FA while Discord asks for it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn reads_the_standing_asks_a_review_and_deletes_the_account() {
    use backcord_discord::{mfa::Method, safety_hub::Appeal};
    let fixture = Fixture::start("reads_the_standing_asks_a_review_and_deletes_the_account").await;
    let (discord, server) = (&fixture.discord, fixture.server);
    let hub = discord.safety_hub().await.unwrap();
    assert_eq!(hub.state, 200, "limited");
    assert_eq!(hub.violations.len(), 2);
    let spam = &hub.violations[0];
    assert_eq!(spam.description, "Spam");
    assert_eq!(spam.actions, ["Warning"]);
    assert_eq!(spam.appeal, Appeal::InApp);
    assert!(discord.request_review(&spam.id, 9, "").await.is_err());
    discord
        .request_review(&spam.id, 2, "It was one message.")
        .await
        .unwrap();
    let hub = discord.safety_hub().await.unwrap();
    assert_eq!(hub.violations[0].appeal, Appeal::Pending);
    assert_eq!(
        discord.verify_age().await.unwrap(),
        "https://example.org/age-check"
    );

    assert!(discord.remove_account(true, "nope").await.is_err());
    post_control(server, "/_control/mfa", "");
    let mut live = discord.live();
    let delete = tokio::spawn({
        let discord = discord.clone();
        async move {
            discord
                .stepping_up(|| discord.remove_account(true, "password"))
                .await
        }
    });
    let id = live_where(&mut live, |live| match live {
        Live::MfaRequired { id, .. } => Some(id),
        _ => None,
    })
    .await;
    discord
        .finish_mfa(id, Method::Totp, "123456")
        .await
        .unwrap();
    delete.await.unwrap().unwrap();
    let state: serde_json::Value =
        serde_json::from_str(&control(server, "GET", "/_control/account-state", "")).unwrap();
    assert_eq!(state["removed"], "deleted");
    assert_eq!(state["reviews"][0]["signal"], 2);
}

/// Connections and Authorized Apps: Steam's choices changed and kept, the
/// revoked GitHub unlinked, the page that links Twitch (and none for a
/// service Discord doesn't add, or Bluesky without a handle), a domain
/// linked once proved, a server joined, and the authorized app revoked.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn changes_connections_and_revokes_an_authorized_app() {
    use backcord_discord::connections::Setting;
    let fixture = Fixture::start("changes_connections_and_revokes_an_authorized_app").await;
    let (discord, server) = (&fixture.discord, fixture.server);
    let found = discord.connections().await.unwrap();
    assert_eq!(found.len(), 2);
    let steam = &found[0];
    assert_eq!(steam.kind, "steam");
    assert_eq!(steam.metadata_visible, Some(false));
    assert!(found[1].revoked, "GitHub's access was revoked");
    let changed = discord
        .change_connection("steam", &steam.id, Setting::MetadataVisible, true)
        .await
        .unwrap();
    assert_eq!(changed.metadata_visible, Some(true));
    let changed = discord
        .change_connection("steam", &steam.id, Setting::Visible, false)
        .await
        .unwrap();
    assert!(!changed.visible);
    discord.disconnect("github", &found[1].id).await.unwrap();
    assert!(
        discord.disconnect("github", &found[1].id).await.is_err(),
        "gone"
    );
    assert_eq!(
        discord.connect_page("twitch", None).await.unwrap(),
        "https://example.org/connect/twitch"
    );
    assert!(discord.connect_page("skype", None).await.is_err());
    // Bluesky's page is the handle's server's, so it needs one.
    assert!(discord.connect_page("bluesky", None).await.is_err());
    assert_eq!(
        discord
            .connect_page("bluesky", Some("alice.bsky.social"))
            .await
            .unwrap(),
        "https://example.org/connect/bluesky?handle=alice.bsky.social"
    );

    // A domain is refused with its proof until the proof is where it says.
    let proof = discord.link_domain("example.org").await.unwrap();
    assert_eq!(proof.as_deref(), Some("dh=fakeproof"));
    control(server, "POST", "/_control/domain-proved", "");
    assert_eq!(discord.link_domain("example.org").await.unwrap(), None);
    let domain = discord.connections().await.unwrap().pop().unwrap();
    assert_eq!(
        (domain.kind.as_str(), domain.name.as_str()),
        ("domain", "example.org")
    );
    discord.disconnect("domain", &domain.id).await.unwrap();

    // The server a connection opens is joined through its integration.
    discord
        .join_integration(&steam.servers[0].id)
        .await
        .unwrap();
    assert!(discord.join_integration("1").await.is_err());

    let apps = discord.authorized_apps().await.unwrap();
    assert_eq!(apps.len(), 1);
    assert_eq!(apps[0].name, "Statbot");
    assert_eq!(apps[0].scopes, ["identify", "guilds"]);
    assert!(apps[0].icon.is_some());
    discord.deauthorize(&apps[0].id).await.unwrap();
    assert!(discord.authorized_apps().await.unwrap().is_empty());

    let state: serde_json::Value =
        serde_json::from_str(&control(server, "GET", "/_control/linked-state", "")).unwrap();
    assert_eq!(state["connections"].as_array().map(Vec::len), Some(1));
    assert_eq!(state["connections"][0]["visibility"], 0);
    assert_eq!(state["connections"][0]["metadata_visibility"], 1);
    assert_eq!(state["tokens"], serde_json::json!([]));
}

/// Family Center: a parent's links and the week of the teen linked, a
/// request sent with a teen's code and taken back, and unlinking; then a
/// teen's code, and a request accepted; and an account it isn't for.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn links_a_parent_and_a_teen_in_family_center() {
    use backcord_discord::family_center::{Change, Kind, State};
    const BOB: &str = "1400000000000000002";
    const DAVE: &str = "1400000000000000004";
    const ERIN: &str = "1400000000000000005";
    let fixture = Fixture::start("links_a_parent_and_a_teen_in_family_center").await;
    let (discord, server) = (&fixture.discord, fixture.server);
    let found = discord.family_center().await.unwrap();
    assert_eq!(found.links.len(), 2);
    assert_eq!(found.links[0].other.id, BOB);
    assert!(found.links[0].parent && found.links[0].state == State::Connected);
    let week = found.week.unwrap();
    assert_eq!(week.teen.as_deref(), Some(BOB));
    let messaged = week
        .tallies
        .iter()
        .find(|tally| tally.kind == Kind::PeopleMessaged)
        .unwrap();
    assert_eq!((messaged.total, messaged.entries.len()), (12, 3));
    assert_eq!(messaged.entries[1].name, "Erin");

    let mut live = discord.live();
    let request = |code: &str| Change::Request {
        teen: ERIN.into(),
        code: code.into(),
    };
    assert!(discord.change_family_link(&request("wrong")).await.is_err());
    discord
        .change_family_link(&request("fake-family-code"))
        .await
        .unwrap();
    live_where(&mut live, |live| {
        matches!(live, Live::FamilyLinks).then_some(())
    })
    .await;
    discord
        .change_family_link(&Change::Cancel(ERIN.into()))
        .await
        .unwrap();
    discord
        .change_family_link(&Change::Unlink(BOB.into()))
        .await
        .unwrap();
    let found = discord.family_center().await.unwrap();
    assert_eq!(found.links.len(), 2, "Erin's request is gone");
    assert_eq!(found.links[0].state, State::Disconnected);
    assert!(found.week.is_none(), "nobody's activity is shared");
    let refused = discord.family_link_code().await.unwrap_err();
    assert!(backcord_discord::api::forbidden(&refused), "a parent's");

    post_control(server, "/_control/family-state?as=teen", "");
    assert_eq!(
        discord.family_link_code().await.unwrap().code,
        "fake-family-code"
    );
    discord
        .change_family_link(&Change::Accept(DAVE.into()))
        .await
        .unwrap();
    let found = discord.family_center().await.unwrap();
    assert_eq!(found.links[0].other.id, DAVE);
    assert!(!found.links[0].parent && found.links[0].state == State::Connected);

    post_control(server, "/_control/family-state?as=none", "");
    let refused = discord.family_center().await.unwrap_err();
    assert!(backcord_discord::api::forbidden(&refused));
}

/// Alice's Server Boosts: where each is, the unused one put on "Server"
/// (which starts its cooldown), one on cooldown and a server she isn't in
/// refused, one canceled and kept again; her gifts by kind with their
/// links, another link made while a gift has none, and one revoked.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn moves_and_cancels_boosts_and_makes_gift_links() {
    use backcord_discord::inventory::Term;
    const SERVER: &str = "1400000000000000100";
    let fixture = Fixture::start("moves_and_cancels_boosts_and_makes_gift_links").await;
    let (discord, server) = (&fixture.discord, fixture.server);
    let slots = discord.boost_slots().await.unwrap();
    assert_eq!(slots.len(), 3);
    assert_eq!(slots[0].guild.as_deref(), Some(SERVER));
    assert!(slots[0].since.is_some());
    assert!(slots[1].guild.is_none(), "unused");
    assert!(slots[2].cooldown.is_some(), "on cooldown");
    // The subscription that pays for them says when they renew.
    assert!(
        slots
            .iter()
            .all(|slot| matches!(slot.term, Term::Renews(at) if at > 0)),
        "{slots:?}"
    );
    discord.apply_boost(SERVER, &slots[1].id).await.unwrap();
    assert!(discord.apply_boost(SERVER, &slots[2].id).await.is_err());
    assert!(
        discord.apply_boost("1", &slots[0].id).await.is_err(),
        "not her server"
    );
    let canceled = discord.cancel_boost(&slots[0].id, true).await.unwrap();
    assert!(canceled.canceled && matches!(canceled.term, Term::Ends(_)));
    assert!(
        !discord
            .cancel_boost(&slots[0].id, false)
            .await
            .unwrap()
            .canceled
    );
    let state: serde_json::Value =
        serde_json::from_str(&control(server, "GET", "/_control/boost-state", "")).unwrap();
    assert_eq!(state[1]["premium_guild_subscription"]["guild_id"], SERVER);
    assert!(
        state[1]["cooldown_ends_at"].is_string(),
        "its cooldown began"
    );
    let moved = discord.boost_slots().await.unwrap();
    assert_eq!(moved[1].guild.as_deref(), Some(SERVER));

    // Everyone's on the server, those ended too, and what they pay for.
    let boosts = discord.guild_boosts(SERVER).await.unwrap();
    assert_eq!(boosts.given.len(), 40);
    assert_eq!(boosts.given.iter().filter(|one| one.ended).count(), 9);
    assert!(boosts.given[0].ends.is_some() && boosts.given[0].name.is_some());
    assert_eq!(boosts.spent, Some(5));
    assert_eq!(boosts.ending.len(), 1, "one power-up has an end");

    let gifts = discord.gifts().await.unwrap();
    assert_eq!(gifts.len(), 2, "a month of Nitro and a year of it");
    assert_eq!(gifts[0].name.as_deref(), Some("Nitro"));
    assert_eq!((gifts[0].copies, gifts[0].codes.len()), (2, 1));
    assert_eq!(gifts[1].interval, Some((2, 1)));
    let made = discord
        .make_gift_code(&gifts[0].sku, gifts[0].plan.as_deref())
        .await
        .unwrap();
    assert!(
        discord
            .make_gift_code(&gifts[0].sku, gifts[0].plan.as_deref())
            .await
            .is_err(),
        "each has a link"
    );
    let first = &gifts[0].codes[0].code;
    discord.revoke_gift_code(first).await.unwrap();
    assert!(discord.revoke_gift_code(first).await.is_err(), "gone");
    let left: Vec<String> =
        serde_json::from_str(&control(server, "GET", "/_control/gift-state", "")).unwrap();
    assert_eq!(left, [made.code]);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn buys_from_the_shop_once_at_the_price_it_showed() {
    use backcord_discord::shop::Outcome;
    const GHOST: &str = "1600000000000000011";
    const BONSAI: &str = "1600000000000000012";
    const HAUNTED: &str = "1600000000000000013";
    const LANTERN: &str = "1600000000000000014";
    const BOB: &str = "1400000000000000002";
    const CAROL: &str = "1400000000000000003";
    let fixture = Fixture::start("buys_from_the_shop_once_at_the_price_it_showed").await;
    let (discord, server) = (&fixture.discord, fixture.server);
    let shop = discord.shop().await.unwrap();
    let ghostly = shop
        .categories
        .iter()
        .find(|category| category.name == "Ghostly")
        .expect("the shop's category");
    let ghost = &ghostly.products[0];
    assert_eq!(ghost.name, "Ghost");
    assert_eq!(ghost.standard.money.as_ref().unwrap().amount, 599);
    assert_eq!(ghost.standard.orbs, Some(1200));
    assert_eq!(
        ghost.nitro.as_ref().unwrap().money.as_ref().unwrap().amount,
        449
    );
    assert!(shop.owned.contains("1600000000000000010"), "Wisp is hers");
    assert_eq!(shop.orbs, Some(1500));
    assert_eq!(shop.sources.len(), 2);
    let visa = shop.sources[0].id.clone();
    assert_eq!(
        shop.sources[0].last_4.as_deref(),
        Some("4242"),
        "the default first"
    );

    // With Orbs, once per checkout.
    let claimed = discord.redeem_orbs(GHOST, "checkout-1", |_| {}).await;
    assert_eq!(claimed, Outcome::Done { gift_code: None });
    let again = discord.redeem_orbs(GHOST, "checkout-1", |_| {}).await;
    assert_eq!(again, Outcome::Done { gift_code: None });

    // With money: the preview says the taxes, and only its total is taken.
    let invoice = discord
        .purchase_preview(BONSAI, &visa, Some("eur"), false, "load-1")
        .await
        .unwrap();
    assert_eq!(
        (invoice.subtotal, invoice.tax, invoice.total),
        (499, 110, 609)
    );
    assert_eq!(invoice.currency, "eur");
    let cheaper = discord
        .buy(BONSAI, &visa, (499, "eur"), None, "load-0", |_| {})
        .await;
    assert!(matches!(cheaper, Outcome::Refused(_)), "{cheaper:?}");
    for _ in 0..2 {
        let bought = discord
            .buy(BONSAI, &visa, (609, "eur"), None, "load-1", |_| {})
            .await;
        assert_eq!(bought, Outcome::Done { gift_code: None });
    }

    // A gift, for a friend who may have it.
    assert!(discord.gift_recipient(BOB, HAUNTED).await.unwrap());
    assert!(!discord.gift_recipient(CAROL, HAUNTED).await.unwrap());
    let gift = discord
        .buy(HAUNTED, &visa, (1097, "eur"), Some(BOB), "load-2", |_| {})
        .await;
    assert_eq!(
        gift,
        Outcome::Done {
            gift_code: Some("ShopGift0001".into())
        }
    );

    // A payment the bank must confirm isn't done here.
    let strict = discord
        .buy(LANTERN, &visa, (365, "eur"), None, "load-3", |_| {})
        .await;
    assert_eq!(strict, Outcome::Authenticate { url: None });

    let sent: Vec<serde_json::Value> =
        serde_json::from_str(&control(server, "GET", "/_control/shop-purchases", "")).unwrap();
    let charged: Vec<_> = sent
        .iter()
        .map(|one| (one["sku"].as_str().unwrap(), one["charged"] == true))
        .collect();
    assert_eq!(
        charged,
        [
            (GHOST, true),
            (GHOST, false),
            (BONSAI, true),
            (BONSAI, true),
            (BONSAI, false),
            (HAUNTED, true),
            (LANTERN, true),
        ],
        "a checkout sent twice is charged once"
    );
    let bonsai = &sent[3];
    assert_eq!(bonsai["expected_amount"], 609);
    assert_eq!(bonsai["expected_currency"], "eur");
    assert_eq!(bonsai["payment_source_id"], visa.as_str());
    assert_eq!(bonsai["gift"], false);
    assert!(
        bonsai["purchase_token"]
            .as_str()
            .is_some_and(|token| !token.is_empty())
    );
    assert_eq!(sent[5]["gift_info_options"]["recipient_id"], BOB);
    assert_eq!(sent[0]["checkout_session_id"], "checkout-1");
    let previews: Vec<String> =
        serde_json::from_str(&control(server, "GET", "/_control/shop-previews", "")).unwrap();
    assert!(
        previews[0].contains(&format!("payment_source_id={visa}")),
        "{previews:?}"
    );
    assert!(previews[0].contains("currency=eur"));

    let after = discord.shop().await.unwrap();
    assert!(after.owned.contains(GHOST) && after.owned.contains(BONSAI));
    assert!(!after.owned.contains(HAUNTED), "a gift is the friend's");
    assert_eq!(after.orbs, Some(300));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn a_status_set_for_a_while_goes_back_to_online() {
    let Fixture {
        _fake,
        discord,
        server,
        ..
    } = Fixture::start("a_status_set_for_a_while_goes_back_to_online").await;
    snapshot_where(&discord, |snapshot| snapshot.status_settings.is_some()).await;
    let until = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
        + 1500;
    discord.set_status_until("dnd", Some(until)).await.unwrap();
    let answer: serde_json::Value =
        serde_json::from_str(&control(server, "GET", "/_control/settings", "")).unwrap();
    let kept = answer["settings"].as_str().unwrap();
    assert_eq!(settings::read(kept).status.as_deref(), Some("dnd"));
    assert_eq!(settings::status_until(kept), Some(Some(until)));
    snapshot_where(&discord, |snapshot| {
        snapshot.presence == "dnd" && snapshot.status_until == Some(until)
    })
    .await;
    presence_where(server, |presence| presence["status"] == "dnd").await;
    // Then it ends by itself, there and in the settings.
    presence_where(server, |presence| presence["status"] == "online").await;
    snapshot_where(&discord, |snapshot| {
        snapshot.presence == "online" && snapshot.status_until.is_none()
    })
    .await;
    for _ in 0..50 {
        if status_settings(server).status.as_deref() == Some("online") {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("the settings still hold the status that ended");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn privacy_settings_are_kept_by_discord() {
    use backcord_discord::privacy::{Change, MediaFrom, Redaction, SpamFilter};
    let Fixture {
        _fake,
        discord,
        server,
        ..
    } = Fixture::start("privacy_settings_are_kept_by_discord").await;
    snapshot_where(&discord, |snapshot| snapshot.status_settings.is_some()).await;
    for change in [
        Change::DmsIn {
            server: "100".into(),
            allowed: false,
        },
        Change::FriendSources(backcord_discord::privacy::FROM_SERVER_MEMBERS),
        Change::Spam(SpamFilter::All),
        Change::Media(MediaFrom::FriendDms, Redaction::Blur),
        Change::ActivityIn {
            server: "100".into(),
            shared: false,
        },
    ] {
        discord.set_privacy(change).await.unwrap();
    }
    // The settings update brings each back to this session.
    snapshot_where(&discord, |snapshot| {
        let privacy = &snapshot.privacy;
        !privacy.dms_allowed_in("100")
            && privacy.friend_sources == backcord_discord::privacy::FROM_SERVER_MEMBERS
            && privacy.spam == SpamFilter::All
            && privacy.media[MediaFrom::FriendDms as usize] == Redaction::Blur
            && !privacy.activity_shared_in("100")
    })
    .await;
    // And the status, in another field, is as it was.
    assert!(status_settings(server).custom.flatten().is_some());
}

/// Two privacy changes at once: the second, made on settings read before
/// the first was written, undid it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn privacy_changes_made_together_are_all_kept() {
    use backcord_discord::privacy::Change;
    let Fixture { _fake, discord, .. } =
        Fixture::start("privacy_changes_made_together_are_all_kept").await;
    snapshot_where(&discord, |snapshot| snapshot.status_settings.is_some()).await;
    let dms = Change::DmsIn {
        server: "100".into(),
        allowed: false,
    };
    let activity = Change::ActivityIn {
        server: "100".into(),
        shared: false,
    };
    let (first, second, volume, previews) = tokio::join!(
        discord.set_privacy(dms),
        discord.set_privacy(activity),
        discord.set_soundboard_volume(37.0),
        discord.set_stream_previews_hidden(true),
    );
    first.and(second).and(volume).and(previews).unwrap();
    snapshot_where(&discord, |snapshot| {
        let privacy = &snapshot.privacy;
        !privacy.dms_allowed_in("100") && !privacy.activity_shared_in("100")
    })
    .await;
}

/// The Favorites go to Alice's settings whole, show at once and come back
/// with Discord's settings update; her status, in another field, stays as
/// it was.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn favorites_are_kept_by_discord() {
    use backcord_discord::favorites::{self, Favorite};
    let Fixture {
        _fake,
        discord,
        server,
        ..
    } = Fixture::start("favorites_are_kept_by_discord").await;
    snapshot_where(&discord, |snapshot| snapshot.status_settings.is_some()).await;
    let items = vec![
        Favorite {
            id: "900".into(),
            category: true,
            nickname: "Games".into(),
            ..Favorite::default()
        },
        Favorite {
            id: "200".into(),
            parent: Some("900".into()),
            ..Favorite::default()
        },
        Favorite {
            id: "201".into(),
            ..Favorite::default()
        },
    ];
    discord.set_favorites(items.clone());
    snapshot_where(&discord, |snapshot| snapshot.favorites.items == items).await;
    // Discord keeps them, after the moment changes close together wait.
    let kept = || {
        let answer: serde_json::Value =
            serde_json::from_str(&control(server, "GET", "/_control/settings", "")).unwrap();
        favorites::read(answer["settings"].as_str().unwrap()).map(|kept| kept.items)
    };
    for _ in 0..100 {
        if kept().as_ref() == Some(&items) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert_eq!(kept(), Some(items));
    assert!(status_settings(server).custom.flatten().is_some());
}

/// Approve a Login: another device's QR code link gives its fingerprint,
/// which Discord trades for a handshake token that approves the login
/// (with a token that doesn't expire) or turns it down; an expired code's
/// is refused.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn approves_and_turns_down_another_devices_login() {
    let fixture = Fixture::start("approves_and_turns_down_another_devices_login").await;
    let (discord, server) = (&fixture.discord, fixture.server);
    let link = "https://discord.com/ra/AbCdEf0123456789_-xyz";
    let fingerprint = remote_auth::fingerprint(link).unwrap();
    let approved = discord.remote_login(fingerprint).await.unwrap();
    discord.answer_remote_login(&approved, true).await.unwrap();
    assert!(
        discord.answer_remote_login(&approved, true).await.is_err(),
        "answered once"
    );
    let declined = discord.remote_login(fingerprint).await.unwrap();
    discord.answer_remote_login(&declined, false).await.unwrap();
    assert!(discord.remote_login("gone0123456789abcdef").await.is_err());
    let logins: serde_json::Value =
        serde_json::from_str(&control(server, "GET", "/_control/remote-logins", "")).unwrap();
    assert_eq!(
        logins,
        serde_json::json!([
            {"fingerprint": fingerprint, "handshake": approved, "answer": "finished", "temporary": false},
            {"fingerprint": fingerprint, "handshake": declined, "answer": "cancelled"},
        ])
    );
}

// RPC's WebSocket on 127.0.0.1: discord.com's pages open links here and
// nothing more, a page its application doesn't name is turned away, and
// the application's own page controls the call once Alice authorized it.
#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn opens_links_and_authorizes_apps_over_websocket_rpc() {
    use backcord_discord::service::RpcAsk;
    use futures_util::{SinkExt, StreamExt};
    use serde_json::{Value, json};
    use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

    let Fixture {
        _fake,
        discord,
        snapshot,
        ..
    } = Fixture::start_with_games("opens_links_and_authorizes_apps_over_websocket_rpc").await;
    let port = std::env::var("BACKCORD_DISCORD_RPC_PORT").unwrap();
    type Socket = tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >;
    let open = |query: &str, origin: &str| {
        let mut request = format!("ws://127.0.0.1:{port}/?{query}")
            .into_client_request()
            .unwrap();
        request
            .headers_mut()
            .insert("origin", origin.parse().unwrap());
        async move {
            let mut socket = None;
            // The server starts with the session; wait for it.
            for _ in 0..100 {
                if let Ok((opened, _)) = tokio_tungstenite::connect_async(request.clone()).await {
                    socket = Some(opened);
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            socket.expect("RPC's WebSocket answers")
        }
    };
    async fn receive(socket: &mut Socket) -> Option<Value> {
        loop {
            match timeout(Duration::from_secs(20), socket.next())
                .await
                .unwrap()?
            {
                Ok(Message::Text(text)) => return Some(serde_json::from_str(&text).unwrap()),
                Ok(Message::Close(_)) | Err(_) => return None,
                Ok(_) => {}
            }
        }
    }
    async fn command(socket: &mut Socket, value: Value) -> Value {
        socket.send(Message::text(value.to_string())).await.unwrap();
        receive(socket).await.unwrap()
    }
    let mut live = discord.live();

    let mut page = open("v=1&encoding=json", "https://discord.com").await;
    assert_eq!(receive(&mut page).await.unwrap()["evt"], "READY");
    let invite = command(
        &mut page,
        json!({"cmd":"INVITE_BROWSER","nonce":"1","args":{"code":"server"}}),
    )
    .await;
    assert!(invite["evt"].is_null(), "{invite}");
    assert_eq!(invite["data"]["code"], "server");
    live_where(&mut live, |event| match event {
        Live::Rpc(RpcAsk::OpenLink(link)) => {
            (link == "https://discord.com/invite/server").then_some(())
        }
        _ => None,
    })
    .await;
    let refused = command(
        &mut page,
        json!({"cmd":"SET_ACTIVITY","nonce":"2","args":{"pid":1,"activity":{"details":"x"}}}),
    )
    .await;
    assert_eq!(refused["evt"], "ERROR");

    // With Settings' switch off, discord.com's pages are turned away as any
    // page without an application is.
    backcord_discord::own_activity::allow_discord_pages(false);
    let mut kept_out = open("v=1&encoding=json", "https://discord.com").await;
    let closed = timeout(Duration::from_secs(20), kept_out.next())
        .await
        .unwrap();
    backcord_discord::own_activity::allow_discord_pages(true);
    match closed {
        Some(Ok(Message::Close(Some(frame)))) => assert_eq!(u16::from(frame.code), 4000),
        other => panic!("expected INVALID_CLIENTID, got {other:?}"),
    }

    // A page the application doesn't name is closed with INVALID_ORIGIN.
    let mut stranger = open("v=1&client_id=123456789012345678", "https://evil.example").await;
    match timeout(Duration::from_secs(20), stranger.next())
        .await
        .unwrap()
    {
        Some(Ok(Message::Close(Some(frame)))) => assert_eq!(u16::from(frame.code), 4001),
        other => panic!("expected INVALID_ORIGIN, got {other:?}"),
    }

    let mut app = open(
        "v=1&client_id=123456789012345678",
        "https://fixture.example",
    )
    .await;
    // The page isn't told whose account this is until it authenticates, and
    // sets no activity.
    let ready = receive(&mut app).await.unwrap();
    assert_eq!(ready["evt"], "READY");
    assert_eq!(ready["data"]["user"]["id"], "0");
    assert_eq!(ready["data"]["user"]["username"], "user");
    for early in [
        json!({"cmd":"SET_ACTIVITY","nonce":"e1","args":{"pid":1,"activity":{"details":"x"}}}),
        json!({"cmd":"SUBSCRIBE","evt":"ACTIVITY_JOIN_REQUEST","nonce":"e2"}),
    ] {
        let refused = command(&mut app, early).await;
        assert_eq!(refused["data"]["code"], 4006, "{refused}");
    }
    let unauthenticated = command(
        &mut app,
        json!({"cmd":"GET_SELECTED_VOICE_CHANNEL","nonce":"3"}),
    )
    .await;
    assert_eq!(unauthenticated["data"]["code"], 4006);
    let wrong = command(
        &mut app,
        json!({"cmd":"AUTHENTICATE","nonce":"4","args":{"access_token":"stolen"}}),
    )
    .await;
    assert_eq!(wrong["data"]["code"], 4009);
    let authenticated = command(
        &mut app,
        json!({"cmd":"AUTHENTICATE","nonce":"5","args":{"access_token":"fake-rpc-token"}}),
    )
    .await;
    assert!(authenticated["evt"].is_null(), "{authenticated}");
    assert_eq!(
        authenticated["data"]["user"]["id"].as_str(),
        snapshot.user_id.as_deref()
    );
    let cleared = command(
        &mut app,
        json!({"cmd":"SET_ACTIVITY","nonce":"5b","args":{"pid":1,"activity":null}}),
    )
    .await;
    assert!(cleared["evt"].is_null(), "{cleared}");
    let selected = command(
        &mut app,
        json!({"cmd":"GET_SELECTED_VOICE_CHANNEL","nonce":"6"}),
    )
    .await;
    assert!(selected["evt"].is_null(), "{selected}");
    let subscribed = command(
        &mut app,
        json!({"cmd":"SUBSCRIBE","evt":"VOICE_SETTINGS_UPDATE","nonce":"7"}),
    )
    .await;
    assert_eq!(subscribed["data"]["evt"], "VOICE_SETTINGS_UPDATE");
    let muted = command(
        &mut app,
        json!({"cmd":"SET_VOICE_SETTINGS","nonce":"8","args":{"mute":true}}),
    )
    .await;
    assert_eq!(muted["data"]["mute"], true);
    live_where(&mut live, |event| match event {
        Live::Rpc(RpcAsk::Mute(true)) => Some(()),
        _ => None,
    })
    .await;
    // The window says it muted; the application hears of it.
    discord.rpc_voice(backcord_discord::service::RpcVoice {
        mute: true,
        ..Default::default()
    });
    let update = receive(&mut app).await.unwrap();
    assert_eq!(update["evt"], "VOICE_SETTINGS_UPDATE");
    assert_eq!(update["data"]["mute"], true);

    // AUTHORIZE waits for Alice, in the window, and answers with the code.
    app.send(Message::text(
        json!({"cmd":"AUTHORIZE","nonce":"9",
            "args":{"client_id":"123456789012345678","scopes":["rpc","identify"]}})
        .to_string(),
    ))
    .await
    .unwrap();
    let (id, query) = live_where(&mut live, |event| match event {
        Live::Rpc(RpcAsk::Authorize { id, query }) => Some((id, query)),
        _ => None,
    })
    .await;
    assert!(query.contains("client_id=123456789012345678"), "{query}");
    assert!(query.contains("scope=rpc+identify"), "{query}");
    discord.rpc_answer(id, Ok("the-code".into()));
    let authorized = receive(&mut app).await.unwrap();
    assert_eq!(authorized["nonce"], "9");
    assert_eq!(authorized["data"]["code"], "the-code");

    // Stream Deck: its other commands are answered only with its switch on.
    let ask = |cmd: &str, args: Value| json!({"cmd": cmd, "nonce": "d", "args": args});
    let off = command(&mut app, ask("GET_GUILDS", json!({}))).await;
    assert_eq!(off["data"]["code"], 4002, "{off}");
    backcord_discord::own_activity::stream_deck(true);
    let guilds = command(&mut app, ask("GET_GUILDS", json!({}))).await;
    let guild = snapshot.servers[0].id.clone();
    assert!(
        guilds["data"]["guilds"]
            .as_array()
            .is_some_and(|guilds| guilds.iter().any(|listed| listed["id"] == guild.as_str())),
        "{guilds}"
    );
    let channels = command(&mut app, ask("GET_CHANNELS", json!({"guild_id": guild}))).await;
    let general = snapshot.servers[0]
        .text_channels()
        .next()
        .unwrap()
        .id
        .clone();
    assert!(
        channels["data"]["channels"]
            .as_array()
            .is_some_and(|channels| channels
                .iter()
                .any(|listed| listed["id"] == general.as_str())),
        "{channels}"
    );
    let opened = command(
        &mut app,
        ask("SELECT_TEXT_CHANNEL", json!({"channel_id": general})),
    )
    .await;
    assert_eq!(opened["data"]["id"], general.as_str(), "{opened}");
    let link = format!("https://discord.com/channels/{guild}/{general}");
    live_where(&mut live, |event| match event {
        Live::Rpc(RpcAsk::OpenLink(opened)) => (opened == link).then_some(()),
        _ => None,
    })
    .await;
    let settings = command(&mut app, ask("GET_VOICE_SETTINGS", json!({}))).await;
    assert_eq!(
        settings["data"]["mode"]["type"], "VOICE_ACTIVITY",
        "{settings}"
    );
    assert_eq!(settings["data"]["mute"], true);
    let sounds = command(&mut app, ask("GET_SOUNDBOARD_SOUNDS", json!({}))).await;
    assert!(
        sounds["data"]
            .as_array()
            .is_some_and(|sounds| !sounds.is_empty()),
        "{sounds}"
    );
    // Out of a call, there's nowhere to play one.
    let played = command(
        &mut app,
        ask(
            "PLAY_SOUNDBOARD_SOUND",
            json!({"sound_id": "1", "guild_id": "DEFAULT"}),
        ),
    )
    .await;
    assert_eq!(played["evt"], "ERROR", "{played}");
    backcord_discord::own_activity::stream_deck(false);
}

/// Rich Presence invites both ways: Join on Bob's invite hands its join
/// secret to Factorio running here, subscribed to ACTIVITY_JOIN, and Ask to
/// Join on Bob's joinable Factorio asks him in their DM.
#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn joins_game_invites_and_asks_to_join() {
    use backcord_discord::{message::ActivityInvite, service::GameJoin};
    use serde_json::{Value, json};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::UnixStream,
    };
    const BOB: &str = "1400000000000000002";
    const CAROL: &str = "1400000000000000003";
    const FACTORIO: &str = "1400000000000000900";

    async fn send(stream: &mut UnixStream, opcode: u32, value: Value) {
        let payload = serde_json::to_vec(&value).unwrap();
        stream.write_u32_le(opcode).await.unwrap();
        stream.write_u32_le(payload.len() as u32).await.unwrap();
        stream.write_all(&payload).await.unwrap();
    }
    async fn receive(stream: &mut UnixStream) -> Value {
        timeout(Duration::from_secs(20), async {
            assert_eq!(stream.read_u32_le().await.unwrap(), 1);
            let size = stream.read_u32_le().await.unwrap();
            let mut payload = vec![0; size as usize];
            stream.read_exact(&mut payload).await.unwrap();
            serde_json::from_slice(&payload).unwrap()
        })
        .await
        .unwrap()
    }

    let Fixture {
        _fake,
        discord,
        server,
        ..
    } = Fixture::start_with_games("joins_game_invites_and_asks_to_join").await;
    let directory = std::path::PathBuf::from(std::env::var_os("BACKCORD_DISCORD_RPC_DIR").unwrap());
    // Bob's presence says others may join his Factorio, in his party.
    let factorio = timeout(WAIT, async {
        loop {
            let found = backcord_discord::sightings::of(BOB).and_then(|(_, activities)| {
                activities
                    .iter()
                    .find(|activity| activity.joinable)
                    .cloned()
            });
            if let Some(found) = found {
                return found;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("Bob's game");
    assert_eq!(factorio.party_id.as_deref(), Some("bob-party"));

    let mut live = discord.live();
    control(server, "POST", "/_control/game-invite", "");
    let invite = live_where(&mut live, |event| match event {
        Live::Created(message) if message.invite.is_some() => Some(message),
        _ => None,
    })
    .await;
    assert_eq!(invite.invite, Some(ActivityInvite::Join("Factorio".into())));
    assert_eq!(invite.application_id.as_deref(), Some(FACTORIO));
    assert_eq!(invite.party_id.as_deref(), Some("bob-party"));
    let join = |user| discord.join_game(user, &invite.channel_id, &invite.id, FACTORIO);
    // Nothing here plays Factorio yet.
    assert_eq!(join(BOB).await.unwrap(), GameJoin::NotRunning);

    let mut game = UnixStream::connect(directory.join("discord-ipc-0"))
        .await
        .unwrap();
    send(&mut game, 0, json!({"v":1,"client_id":FACTORIO})).await;
    assert_eq!(receive(&mut game).await["evt"], "READY");
    send(
        &mut game,
        1,
        json!({"cmd":"SUBSCRIBE","evt":"ACTIVITY_JOIN","nonce":"join","args":{}}),
    )
    .await;
    assert_eq!(receive(&mut game).await["data"]["evt"], "ACTIVITY_JOIN");
    assert_eq!(join(BOB).await.unwrap(), GameJoin::Joined);
    let joined = receive(&mut game).await;
    assert_eq!(joined["evt"], "ACTIVITY_JOIN");
    assert_eq!(joined["data"]["secret"], "bob-join-secret");
    // Carol plays no Factorio: an invite of hers has ended.
    assert_eq!(join(CAROL).await.unwrap(), GameJoin::Ended);

    // Ask to Join: a request of type 5 in Bob's DM, for his party.
    discord
        .ask_to_join(BOB, FACTORIO, Some("bob-party"))
        .await
        .unwrap();
    let asked = live_where(&mut live, |event| match event {
        Live::Created(message) if message.activity == Some(5) => Some(message),
        _ => None,
    })
    .await;
    assert_eq!(
        asked.invite,
        Some(ActivityInvite::JoinRequest("Factorio".into()))
    );
    assert_eq!(asked.party_id.as_deref(), Some("bob-party"));
}

/// Listen Along: the invite message Alice sends names her session and her
/// Spotify's party and no application, one Bob sends reads as an invite to
/// listen, and listening along with someone not listening, with oneself,
/// or with no Spotify linked says so, as the fake has no Spotify.
#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn invites_to_listen_along_and_listens_along() {
    use backcord_discord::{ListenAlong, message::ActivityInvite};
    const BOB: &str = "1400000000000000002";
    const CAROL: &str = "1400000000000000003";

    let Fixture {
        _fake,
        discord,
        server,
        snapshot,
        ..
    } = Fixture::start("invites_to_listen_along_and_listens_along").await;
    let me = snapshot.user_id.clone().unwrap();
    // Carol's Spotify song shows in her presence; Bob plays a game.
    timeout(WAIT, async {
        while !backcord_discord::sightings::of(CAROL).is_some_and(|(_, activities)| {
            activities
                .iter()
                .any(|activity| activity.spotify_uri().is_some())
        }) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("Carol's song");
    assert_eq!(
        discord.listen_along(&me).await.unwrap(),
        ListenAlong::Yourself
    );
    assert_eq!(discord.listen_along(BOB).await.unwrap(), ListenAlong::Ended);
    assert_eq!(
        discord.listen_along(CAROL).await.unwrap(),
        ListenAlong::NoSpotify,
        "no Spotify follows the player in tests"
    );

    let mut live = discord.live();
    control(server, "POST", "/_control/listen-invite", "");
    let invite = live_where(&mut live, |event| match event {
        Live::Created(message) if message.invite.is_some() => Some(message),
        _ => None,
    })
    .await;
    assert_eq!(invite.invite, Some(ActivityInvite::Listen));
    assert_eq!(
        invite.party_id.as_deref(),
        Some(format!("spotify:{BOB}").as_str())
    );
    assert_eq!(invite.application_id, None);

    discord
        .invite_to_listen_along(&invite.channel_id)
        .await
        .unwrap();
    let sent = live_where(&mut live, |event| match event {
        Live::Created(message) if message.activity == Some(3) && message.author_id == me => {
            Some(message)
        }
        _ => None,
    })
    .await;
    assert_eq!(sent.invite, Some(ActivityInvite::Listen));
    assert_eq!(
        sent.party_id.as_deref(),
        Some(format!("spotify:{me}").as_str())
    );
}

/// The data requests and email preferences: no data request at first, then
/// one asked for kinds of data (and all when every kind is chosen) whose
/// second ask the fake refuses within its cooldown; the consent to
/// personalize Discord granted and revoked, and the one to improve it, which
/// Discord's own consent says is on; and the email categories, one turned
/// off and another on.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn requests_the_data_and_changes_consents_and_email_settings() {
    use backcord_discord::data_privacy::{BACKENDS, Consents};
    let fixture = Fixture::start("requests_the_data_and_changes_consents_and_email_settings").await;
    let (discord, server) = (&fixture.discord, fixture.server);
    assert_eq!(discord.harvest().await.unwrap(), None, "204 until asked");
    let harvest = discord
        .request_harvest(&["messages", "guilds"])
        .await
        .unwrap();
    assert!(harvest.pending());
    assert_eq!(harvest.email, "alice@example.org");
    assert!(harvest.again_at().is_some());
    assert!(
        discord.request_harvest(&["messages"]).await.is_err(),
        "cooldown"
    );
    assert_eq!(discord.harvest().await.unwrap(), Some(harvest));
    let state: serde_json::Value =
        serde_json::from_str(&control(server, "GET", "/_control/data-state", "")).unwrap();
    assert_eq!(
        state["requests"],
        serde_json::json!([{"backends": ["users", "messages", "guilds"]}])
    );

    assert_eq!(
        discord.consents().await.unwrap(),
        Consents {
            personalization: false,
            usage_statistics: true
        }
    );
    let granted = discord.set_consent("personalization", true).await.unwrap();
    assert!(granted.personalization && granted.usage_statistics);
    let revoked = discord
        .set_consent("usage_statistics", false)
        .await
        .unwrap();
    assert!(revoked.personalization && !revoked.usage_statistics);
    assert!(discord.set_consent("ads", true).await.is_err());
    let state: serde_json::Value =
        serde_json::from_str(&control(server, "GET", "/_control/data-state", "")).unwrap();
    assert_eq!(
        state["consents"],
        serde_json::json!([
            {"grant": ["personalization"], "revoke": []},
            {"grant": [], "revoke": ["usage_statistics"]},
        ])
    );

    let email = discord.email_settings().await.unwrap();
    assert!(email.initialized && email.on("tips") && !email.on("recommendations_and_events"));
    let email = discord.set_email_category("tips", false).await.unwrap();
    assert!(!email.on("tips") && email.on("social"));
    let email = discord
        .set_email_category("recommendations_and_events", true)
        .await
        .unwrap();
    assert!(email.on("recommendations_and_events"));
    assert!(discord.set_email_category("spam", true).await.is_err());
    let state: serde_json::Value =
        serde_json::from_str(&control(server, "GET", "/_control/data-state", "")).unwrap();
    assert_eq!(
        state["emails"],
        serde_json::json!([{"tips": false}, {"recommendations_and_events": true}])
    );
    // Every kind chosen asks for all of Discord's.
    let all: Vec<&str> = BACKENDS.iter().map(|(kind, _)| *kind).collect();
    assert_eq!(
        backcord_discord::data_privacy::harvest_body(&all),
        serde_json::json!({})
    );
}

/// Signing in when Discord asks for more than a password, and account
/// recovery, all without a login: a new location held back until the email's
/// token (or a phone's texted code) authorizes it, a suspended account's
/// appeal, a forgotten password, a one-time login link, an account taken back
/// and a report's review.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn signs_in_and_recovers_accounts_without_a_login() {
    use backcord_discord::api::{
        AccountDisabled, Api, Forgot, LoginVerification, PasswordLogin, Reset, Suspended,
    };
    use serde_json::{Value, json};
    let fixture = Fixture::start("signs_in_and_recovers_accounts_without_a_login").await;
    let server = fixture.server;
    let api = Api::anonymous().unwrap();

    // A wrong password is a form error; the right one gives the login.
    assert!(
        api.password_login("alice@example.com", "nope", false, None)
            .await
            .is_err()
    );
    assert_eq!(
        api.password_login("alice@example.com", "password", false, None)
            .await
            .unwrap(),
        PasswordLogin::Token(client::TEST_TOKEN.into())
    );

    // A new location: held back, then authorized by the email's token.
    let held = api
        .password_login("newplace@example.com", "password", false, None)
        .await
        .unwrap_err();
    assert!(!held.downcast_ref::<LoginVerification>().unwrap().phone);
    assert!(api.authorize_ip("wrong").await.is_err());
    api.authorize_ip("ip-token").await.unwrap();
    assert!(matches!(
        api.password_login("newplace@example.com", "password", false, None)
            .await,
        Ok(PasswordLogin::Token(_))
    ));

    // A phone number gets a texted code, whose token authorizes the location.
    let held = api
        .password_login("+393331234567", "password", false, None)
        .await
        .unwrap_err();
    assert!(held.downcast_ref::<LoginVerification>().unwrap().phone);
    api.resend_phone_code("+393331234567").await.unwrap();
    assert!(api.verify_phone("+393331234567", "000000").await.is_err());
    let token = api.verify_phone("+393331234567", "654321").await.unwrap();
    api.authorize_ip(&token).await.unwrap();
    assert!(
        api.password_login("+393331234567", "password", false, None)
            .await
            .is_ok()
    );

    // Two-factor authentication still finishes with its ticket.
    let PasswordLogin::Mfa {
        ticket,
        webauthn,
        sms,
        ..
    } = api
        .password_login("mfa@example.com", "password", false, None)
        .await
        .unwrap()
    else {
        panic!("no ticket")
    };
    // Or with a code texted for the ticket, as "Receive auth code via SMS"
    // has Discord send; one not texted isn't taken.
    assert!(sms, "the account takes texted codes");
    assert!(api.sms_login(&ticket, "135790", None).await.is_err());
    assert_eq!(api.send_mfa_sms(&ticket).await.unwrap(), "+*******4567");
    assert!(api.sms_login(&ticket, "000000", None).await.is_err());
    assert_eq!(
        api.sms_login(&ticket, "135 790", None).await.unwrap(),
        client::TEST_TOKEN
    );
    assert!(api.mfa_login(&ticket, "000000", None).await.is_err());
    assert_eq!(
        api.mfa_login(&ticket, "123456", None).await.unwrap(),
        client::TEST_TOKEN
    );
    // Or with the account's passkey, whose request came with the ticket:
    // the credential Windows would give for the fake's key, not another's.
    let options = webauthn.expect("the passkey's request");
    assert!(
        api.webauthn_login(&ticket, &passkey(&options, b"other-key"), None)
            .await
            .is_err()
    );
    assert_eq!(
        api.webauthn_login(&ticket, &passkey(&options, b"key-one"), None)
            .await
            .unwrap(),
        client::TEST_TOKEN
    );

    // A passkey alone signs in: its request names no key, and the
    // credential must answer that request's challenge.
    let started = api.passwordless_start(None).await.unwrap();
    assert!(
        backcord_discord::webauthn::Request::parse(&started.challenge)
            .unwrap()
            .allow
            .is_empty()
    );
    assert!(
        api.passwordless_finish(&started, &passkey(&options, b"key-one"), None)
            .await
            .is_err()
    );
    assert_eq!(
        api.passwordless_finish(&started, &passkey(&started.challenge, b"key-one"), None)
            .await
            .unwrap(),
        client::TEST_TOKEN
    );

    // An account its owner disabled, or scheduled for deletion, is held
    // back until the sign-in restores it, as "Restore Account" does.
    for (login, scheduled) in [
        ("disabled@example.com", false),
        ("deleted@example.com", true),
    ] {
        let held = api
            .password_login(login, "password", false, None)
            .await
            .unwrap_err();
        assert_eq!(
            held.downcast_ref::<AccountDisabled>(),
            Some(&AccountDisabled { scheduled }),
            "{login}"
        );
        assert!(matches!(
            api.password_login(login, "password", true, None).await,
            Ok(PasswordLogin::Token(_))
        ));
    }

    // A suspended account: its token reads the standing and asks a review.
    let refused = api
        .password_login("suspended@example.com", "password", false, None)
        .await
        .unwrap_err();
    let suspended = refused.downcast_ref::<Suspended>().unwrap();
    assert_eq!(
        format!("{suspended:?}"),
        "Suspended(..)",
        "its token never shows"
    );
    let token = suspended.token.clone();
    assert!(api.suspended_safety_hub("wrong").await.is_err());
    let hub =
        backcord_discord::safety_hub::safety_hub(&api.suspended_safety_hub(&token).await.unwrap());
    assert_eq!(hub.state, 500);
    let violation = &hub.violations[0];
    assert_eq!(violation.description, "Spam");
    assert!(
        api.suspended_request_review(&token, &violation.id, 9, "")
            .await
            .is_err()
    );
    api.suspended_request_review(&token, &violation.id, 2, "It was one message.")
        .await
        .unwrap();
    let hub =
        backcord_discord::safety_hub::safety_hub(&api.suspended_safety_hub(&token).await.unwrap());
    assert_eq!(
        hub.violations[0].appeal,
        backcord_discord::safety_hub::Appeal::Pending
    );

    // A forgotten password: a link by email, a login link, or a texted code.
    assert_eq!(
        api.forgot_password("reset@example.com", None)
            .await
            .unwrap(),
        Forgot::PasswordReset
    );
    assert_eq!(
        api.forgot_password("once@example.com", None).await.unwrap(),
        Forgot::OneTimeLogin
    );
    let texted = api
        .forgot_password("+393331234567", None)
        .await
        .unwrap_err();
    assert!(
        texted
            .downcast_ref::<LoginVerification>()
            .is_some_and(|needed| needed.phone)
    );
    assert!(
        api.reset_password("reset-token", "short", None, None)
            .await
            .is_err()
    );
    assert!(
        api.reset_password("wrong", "a new password", None, None)
            .await
            .is_err()
    );
    assert!(matches!(
        api.reset_password("reset-token", "a new password", None, None)
            .await,
        Ok(Reset::Token(_))
    ));
    assert_eq!(
        api.one_time_login("once-token").await.unwrap(),
        client::TEST_TOKEN
    );
    assert!(api.one_time_login("wrong").await.is_err());

    // An account taken back with its recovery link, and a report's review.
    assert!(api.revert_account("revert-token", "short").await.is_err());
    assert_eq!(
        api.revert_account("revert-token", "a new password")
            .await
            .unwrap(),
        "alice@example.com"
    );
    assert!(api.report_review("wrong").await.is_err());
    api.report_review("review-token").await.unwrap();

    let sent: Vec<Value> =
        serde_json::from_str(&control(server, "GET", "/_control/sign-ins", "")).unwrap();
    let paths: Vec<&str> = sent
        .iter()
        .filter_map(|sent| sent["path"].as_str())
        .collect();
    for path in [
        "/auth/authorize-ip",
        "/auth/forgot",
        "/auth/reset",
        "/auth/one-time-login",
        "/auth/revert",
        "/reporting/review",
        "/safety-hub/suspended/request-review",
        "/phone-verifications/resend",
    ] {
        assert!(paths.contains(&path), "{path} wasn't asked: {paths:?}");
    }
    let review = sent
        .iter()
        .find(|sent| sent["path"] == "/safety-hub/suspended/request-review")
        .unwrap();
    assert_eq!(review["body"]["signal"], json!(2));
}

/// A password reset for an account with two-factor authentication, as
/// Discord's client does it: `POST /auth/reset` answers with the ticket and
/// the methods, and goes again with the ticket, the method and its code;
/// an authenticator's code, a texted one (after `POST /auth/mfa/sms/send`)
/// and a backup code each finish it with the login, while a passkey, a wrong
/// code, a wrong ticket, an expired token or a short password don't, and
/// wrong codes in a row are rate limited. An account without it gets the
/// login at once.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn resets_a_password_with_two_factor_authentication() {
    use backcord_discord::{
        api::{Api, Reset, ResetMfa},
        mfa::Method,
    };
    use serde_json::Value;
    let fixture = Fixture::start("resets_a_password_with_two_factor_authentication").await;
    let server = fixture.server;
    let api = Api::anonymous().unwrap();
    let reset = |mfa: Option<ResetMfa<'static>>| {
        let api = &api;
        async move {
            api.reset_password("mfa-reset-token", "a new password", mfa, None)
                .await
        }
    };
    let answer = |method, code| {
        Some(ResetMfa {
            ticket: "reset-ticket",
            method,
            code,
        })
    };

    // Without two-factor authentication, the login comes at once.
    assert!(matches!(
        api.reset_password("reset-token", "a new password", None, None)
            .await,
        Ok(Reset::Token(_))
    ));
    // An expired token, or a password Discord's rules refuse, fails first.
    let expired = api
        .reset_password("expired-token", "a new password", None, None)
        .await
        .unwrap_err();
    assert!(
        expired.to_string().contains("Invalid or expired token."),
        "{expired}"
    );
    let short = api
        .reset_password("mfa-reset-token", "short", None, None)
        .await
        .unwrap_err();
    assert!(
        short.to_string().contains("Must be between 8 and 72"),
        "{short}"
    );

    // With it: the ticket and the methods, in Discord's order.
    let Ok(Reset::Mfa(required)) = reset(None).await else {
        panic!("no two-factor step")
    };
    assert_eq!(required.ticket, "reset-ticket");
    assert_eq!(
        required.methods,
        [Method::Webauthn, Method::Totp, Method::Sms, Method::Backup]
    );

    // The authenticator's code.
    assert!(reset(answer(Method::Totp, "000000")).await.is_err());
    assert!(matches!(
        reset(answer(Method::Totp, "123456")).await,
        Ok(Reset::Token(token)) if token == client::TEST_TOKEN
    ));
    // A texted code, once Discord texted it.
    assert!(reset(answer(Method::Sms, "135790")).await.is_err());
    assert!(api.send_mfa_sms("wrong").await.is_err());
    assert_eq!(
        api.send_mfa_sms("reset-ticket").await.unwrap(),
        "+*******4567"
    );
    assert!(matches!(
        reset(answer(Method::Sms, "135790")).await,
        Ok(Reset::Token(_))
    ));
    // A backup code.
    assert!(matches!(
        reset(answer(Method::Backup, "12345678")).await,
        Ok(Reset::Token(_))
    ));
    // A passkey: its credential for the reset's request, not anything else.
    let options = required.webauthn.as_deref().expect("the passkey's request");
    let credential: &'static str = Box::leak(passkey(options, b"key-one").into_boxed_str());
    assert!(matches!(
        reset(answer(Method::Webauthn, credential)).await,
        Ok(Reset::Token(_))
    ));
    assert!(reset(answer(Method::Webauthn, "{}")).await.is_err());
    // A wrong ticket is a form error.
    let ticket = reset(Some(ResetMfa {
        ticket: "old-ticket",
        method: Method::Totp,
        code: "123456",
    }))
    .await
    .unwrap_err();
    assert!(
        ticket
            .downcast_ref::<backcord_discord::api::DiscordError>()
            .is_some_and(|refused| refused.code == 50035)
    );
    // A wrong code is Discord's own error; three in a row ask for a wait.
    let wrong = reset(answer(Method::Totp, "111111")).await.unwrap_err();
    assert!(
        wrong
            .downcast_ref::<backcord_discord::api::DiscordError>()
            .is_some_and(|refused| refused.code == backcord_discord::mfa::INVALID_MFA)
    );
    assert!(reset(answer(Method::Totp, "222222")).await.is_err());
    let limited = Api::anonymous()
        .unwrap()
        .reset_password(
            "mfa-reset-token",
            "a new password",
            answer(Method::Totp, "123456"),
            None,
        )
        .await
        .unwrap_err();
    assert!(limited.to_string().contains("slow down"), "{limited}");

    // What went: the retries carried the ticket, the method and the code.
    let sent: Vec<Value> =
        serde_json::from_str(&control(server, "GET", "/_control/sign-ins", "")).unwrap();
    assert!(sent.iter().any(|sent| sent["path"] == "/auth/mfa/sms/send"));
    let retried = sent
        .iter()
        .find(|sent| sent["path"] == "/auth/reset" && sent["body"]["method"] == "backup")
        .expect("the backup code's retry");
    assert_eq!(retried["body"]["ticket"], "reset-ticket");
    assert_eq!(retried["body"]["code"], "12345678");
    assert_eq!(retried["body"]["password"], "a new password");
}

/// Reports: the fake's message and user menus, a report walked through the
/// message menu's abuse branch and one through the user menu's spam branch,
/// each taken once as sent and listed by the control; a report the menu
/// wouldn't allow (a node it doesn't lead to, a message that isn't there, a menu of a
/// type BACKCORD doesn't report, a postback that isn't the report endpoint)
/// is refused, and none of those reached the list.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn reports_a_message_and_a_user_through_the_menus() {
    use serde_json::json;
    let fixture = Fixture::start("reports_a_message_and_a_user_through_the_menus").await;
    let (discord, server) = (&fixture.discord, fixture.server);
    let page = discord
        .history(&fixture.guild, &fixture.general, Span::Latest)
        .await
        .unwrap();
    let bobs = page
        .messages
        .iter()
        .find(|message| message.author_id == fixture.bob)
        .expect("Bob posted");

    let menu = discord.report_menu("message").await.unwrap();
    assert_eq!(menu["name"], "message");
    assert_eq!(menu["postback_url"], "/api/reporting/message");
    assert_eq!(
        menu["nodes"][menu["root_node_id"].to_string()]["children"][0][1],
        2
    );
    assert_eq!(discord.report_menu("user").await.unwrap()["name"], "user");
    assert!(
        discord.report_menu("guild").await.is_err(),
        "not a menu BACKCORD reports"
    );

    let message_body = |message: &str, path: Vec<u32>, elements: serde_json::Value| {
        json!({
            "version": menu["version"], "variant": menu["variant"], "name": "message", "language": "en",
            "breadcrumbs": path, "elements": elements,
            "channel_id": fixture.general, "message_id": message,
        })
    };
    let postback = menu["postback_url"].as_str().unwrap();
    let abuse = json!({"abuse_kinds": ["harassment"], "details": ["he was rude"]});
    // A path the menu doesn't take, a missing answer and a message that isn't there.
    for refused in [
        message_body(&bobs.id, vec![1, 3, 5], abuse.clone()),
        message_body(&bobs.id, vec![1, 2, 5], json!({"details": ["no choice"]})),
        message_body("1", vec![1, 2, 5], abuse.clone()),
    ] {
        assert!(
            discord
                .submit_report(postback, "message", &refused)
                .await
                .is_err()
        );
    }
    assert!(
        discord
            .submit_report(
                "/api/reporting/user",
                "message",
                &message_body(&bobs.id, vec![1, 3], json!({}))
            )
            .await
            .is_err(),
        "a postback of another type"
    );
    let answer = discord
        .submit_report(
            postback,
            "message",
            &message_body(&bobs.id, vec![1, 2, 5], abuse.clone()),
        )
        .await
        .unwrap();
    assert!(answer["report_id"].is_string());

    let user_menu = discord.report_menu("user").await.unwrap();
    let spam = json!({
        "version": user_menu["version"], "variant": user_menu["variant"], "name": "user", "language": "en",
        "breadcrumbs": [1, 3], "elements": {}, "user_id": fixture.bob, "reported_user_id": fixture.bob,
    });
    discord
        .submit_report(user_menu["postback_url"].as_str().unwrap(), "user", &spam)
        .await
        .unwrap();
    let taken: serde_json::Value =
        serde_json::from_str(&control(server, "GET", "/_control/reports", "")).unwrap();
    assert_eq!(taken.as_array().unwrap().len(), 2);
    assert_eq!(taken[0]["breadcrumbs"], json!([1, 2, 5]));
    assert_eq!(taken[0]["message_id"], bobs.id);
    assert_eq!(taken[1]["user_id"], fixture.bob);
}

/// The credential Windows would give for a passkey `key` answering Discord's
/// request `options`: well-formed, its signature made up (the fake checks
/// none).
fn passkey(options: &str, key: &[u8]) -> String {
    use backcord_discord::webauthn::{Assertion, Request};
    let request = Request::parse(options).expect("a passkey's request");
    Assertion {
        credential_id: key.to_vec(),
        authenticator_data: vec![0; 37],
        signature: vec![1; 64],
        user_handle: None,
        client_data_json: request.client_data_json(),
    }
    .credential_json()
}

/// The App Directory: its categories, a search paged two at a time and
/// narrowed to a category, and an app's page with the queries that add it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn browses_the_app_directory() {
    let fixture = Fixture::start("browses_the_app_directory").await;
    let (discord, server) = (&fixture.discord, fixture.server);
    let categories = discord.directory_categories().await.unwrap();
    assert_eq!(categories[0].name, "Games");
    let first = discord.directory_search("dice", None, 1).await.unwrap();
    assert_eq!(first.pages, 2);
    assert_eq!(first.apps.len(), 2);
    let games = discord.directory_search("dice", Some(1), 1).await.unwrap();
    assert!(games.apps.iter().all(|app| app.categories == ["Games"]));
    let dicey = discord
        .directory_application("1450000000000000001")
        .await
        .unwrap();
    assert_eq!(dicey.commands[0].name, "roll");
    assert_eq!(dicey.pictures.len(), 1);
    assert!(dicey.install.query(&dicey.listing.id, true).is_some());
    let sitely = discord
        .directory_application("1450000000000000004")
        .await
        .unwrap();
    assert_eq!(sitely.install.query(&sitely.listing.id, false), None);
    assert!(sitely.install.custom_url.is_some());
    assert!(discord.directory_application("9").await.is_err());
    assert_eq!(
        control(server, "GET", "/_control/directory-searches", ""),
        r#"[{"query":"dice","category":null,"page":1},{"query":"dice","category":1,"page":1}]"#
    );
}

/// An app's premium button: its SKU's listing and the payment methods,
/// then the same preview and one purchase as the Shop's, at the total.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn buys_an_apps_sku_once_at_the_previewed_total() {
    let fixture = Fixture::start("buys_an_apps_sku_once_at_the_previewed_total").await;
    let (discord, server) = (&fixture.discord, fixture.server);
    let (sku, sources) = discord.app_sku("1650000000000000001").await.unwrap();
    assert_eq!(
        (sku.name.as_str(), sku.app_name.as_str()),
        ("Dice Pack", "Dicey")
    );
    assert!(sku.one_time());
    let source = sources.iter().find(|source| source.default).unwrap();
    let (plus, _) = discord.app_sku("1650000000000000002").await.unwrap();
    assert!(!plus.one_time(), "a subscription");
    assert!(discord.app_sku("1650000000000000009").await.is_err());
    let invoice = discord
        .purchase_preview(&sku.id, &source.id, Some("eur"), false, "load-1")
        .await
        .unwrap();
    assert_eq!(invoice.total, 243);
    let outcome = discord
        .buy(
            &sku.id,
            &source.id,
            (invoice.total, &invoice.currency),
            None,
            "load-1",
            |_| {},
        )
        .await;
    assert_eq!(
        outcome,
        backcord_discord::shop::Outcome::Done { gift_code: None }
    );
    let purchases: serde_json::Value =
        serde_json::from_str(&control(server, "GET", "/_control/shop-purchases", "")).unwrap();
    assert_eq!(purchases[0]["sku"], "1650000000000000001");
    assert_eq!(purchases[0]["expected_amount"], 243);
}

/// Server Insights: each tab asks for its lists over the last four weeks
/// by day and reads them; a server without the permission says why.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn reads_server_insights_tab_by_tab() {
    use backcord_discord::insights::Tab;
    let fixture = Fixture::start("reads_server_insights_tab_by_tab").await;
    let (discord, server) = (&fixture.discord, fixture.server);
    let overview = discord
        .insights("1400000000000000100", Tab::Overview)
        .await
        .unwrap();
    assert_eq!(overview.charts[0].title, "New members");
    assert_eq!(overview.charts[0].value(), Some(7.0));
    assert_eq!(overview.charts[2].value(), Some(45.0), "visitors a day");
    let growth = discord
        .insights("1400000000000000100", Tab::Growth)
        .await
        .unwrap();
    assert_eq!(growth.charts[0].value(), Some(251.0), "members now");
    assert_eq!(growth.tables[0].rows[0], ("Invites".to_owned(), vec![6.0]));
    let engagement = discord
        .insights("1400000000000000100", Tab::Engagement)
        .await
        .unwrap();
    assert_eq!(
        engagement.tables[0].rows[0],
        ("general".to_owned(), vec![200.0, 6.0])
    );
    let audience = discord
        .insights("1400000000000000100", Tab::Audience)
        .await
        .unwrap();
    assert_eq!(audience.tables[1].rows[0], ("IT".to_owned(), vec![25.0]));
    let refused = discord.insights("1400000000000000999", Tab::Overview).await;
    assert!(format!("{:#}", refused.unwrap_err()).contains("Missing Permissions"));
    let asked: serde_json::Value =
        serde_json::from_str(&control(server, "GET", "/_control/insights", "")).unwrap();
    assert_eq!(asked[0]["list"], "growth-activation/overview");
    assert_eq!(asked[1]["list"], "engagement/overview");
    let query = asked[0]["query"].as_str().unwrap();
    assert!(
        query.starts_with("start=") && query.ends_with("&interval=1"),
        "{query}"
    );
}

/// Game Mentions: the game search finds games by name, and games come by
/// id with what their profile shows, without those Discord doesn't know.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn searches_games_and_fetches_them_by_id() {
    let fixture = Fixture::start("searches_games_and_fetches_them_by_id").await;
    let (discord, server) = (&fixture.discord, fixture.server);
    let found = discord.reply_extras_game_search("Star fall").await.unwrap();
    assert_eq!(found.as_array().map(Vec::len), Some(0));
    let found = discord.reply_extras_game_search("starf").await.unwrap();
    assert_eq!(found[0]["id"], "1402418696126992445");
    assert_eq!(found[0]["name"], "Starfall Tactics");
    assert_eq!(
        control(server, "GET", "/_control/game-searches", ""),
        r#"["star fall","starf"]"#
    );
    let named = discord
        .game_mentions(&["1402418696126992445", "9"])
        .await
        .unwrap();
    assert_eq!(named.as_array().map(Vec::len), Some(1));
    assert_eq!(named[0]["summary"], "Fleets in space.");
    assert_eq!(named[0]["companies"][0]["name"], "Orbit Games");
}

/// Change HypeSquad: a house is joined with its number, HypeSquad left
/// with a DELETE, and a house Discord doesn't have is refused.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn joins_and_leaves_a_hypesquad_house() {
    let fixture = Fixture::start("joins_and_leaves_a_hypesquad_house").await;
    let (discord, server) = (&fixture.discord, fixture.server);
    discord.set_hypesquad(Some(2)).await.unwrap();
    discord.set_hypesquad(None).await.unwrap();
    assert!(discord.set_hypesquad(Some(9)).await.is_err());
    assert_eq!(control(server, "GET", "/_control/hypesquad", ""), "[2,0]");
}

/// A Discord account made from BACKCORD's register form: the username's
/// check before it, the form's mistakes field by field, the captcha Discord
/// asks for, and the login once it's solved.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn registers_an_account_with_its_captcha() {
    use backcord_discord::{
        api::{Api, NewAccount, RegisterRefused},
        captcha::Captcha,
    };
    let fixture = Fixture::start("registers_an_account_with_its_captcha").await;
    let server = fixture.server;
    let api = Api::anonymous().unwrap();

    assert!(!api.username_free("Alice").await.unwrap());
    assert!(api.username_free("someone_new").await.unwrap());

    // Every mistake comes back under its field.
    let wrong = NewAccount {
        email: "alice@example.com",
        display_name: "",
        username: "taken",
        password: "short",
        date_of_birth: "2020-01-01",
        consent: false,
    };
    let refused = api.register(&wrong, None).await.unwrap_err();
    let fields: Vec<&str> = refused
        .downcast_ref::<RegisterRefused>()
        .expect("the form's mistakes")
        .0
        .iter()
        .map(|(field, _)| field.as_str())
        .collect();
    for field in ["email", "username", "password", "date_of_birth", "consent"] {
        assert!(fields.contains(&field), "{field} in {fields:?}");
    }

    // A right form asks for the captcha, and with it solved gives the login.
    let right = NewAccount {
        email: "new@example.com",
        display_name: "Nuova Persona",
        username: "someone_new",
        password: "a-long-password",
        date_of_birth: "1990-05-17",
        consent: true,
    };
    let asked = api.register(&right, None).await.unwrap_err();
    let captcha = asked.downcast_ref::<Captcha>().expect("a captcha").clone();
    assert_eq!(captcha.sitekey, "fake-sitekey");
    let login = api
        .register(&right, Some((&captcha, "solved")))
        .await
        .unwrap();
    assert_eq!(login, client::TEST_TOKEN);

    // The form went with the fingerprint, the date as Discord writes it and
    // the display name.
    let sent: serde_json::Value =
        serde_json::from_str(&self::control(server, "GET", "/_control/sign-ins", "")).unwrap();
    let last = sent
        .as_array()
        .unwrap()
        .iter()
        .rfind(|sent| sent["path"] == "/auth/register")
        .unwrap();
    assert_eq!(last["body"]["fingerprint"], "fake-fingerprint");
    assert_eq!(last["body"]["date_of_birth"], "1990-05-17");
    assert_eq!(last["body"]["global_name"], "Nuova Persona");
    assert_eq!(last["body"]["consent"], true);
}
