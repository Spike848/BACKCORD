//! Voice channels: the soundboard, moderation, when a call started, their
//! status, and the Activities going on in them.

use super::*;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn plays_the_soundboard() {
    let Fixture {
        _fake,
        discord,
        server,
        snapshot,
        guild,
        lounge,
        bob,
        ..
    } = Fixture::start("plays_the_soundboard").await;
    let mut live = discord.live();
    let me = snapshot.user_id.clone().unwrap();
    // Discord's own sounds, asked for once, and the server's, with op 31.
    let defaults = discord.default_sounds().await.unwrap();
    assert_eq!(defaults.len(), 6);
    assert!(defaults.iter().all(|sound| sound.guild.is_none()));
    assert!(Arc::ptr_eq(
        &defaults,
        &discord.default_sounds().await.unwrap()
    ));
    discord.request_soundboard(vec![guild.clone()]);
    let sounds = live_where(&mut live, |event| match event {
        Live::SoundboardSounds { guild: of, sounds } if of == guild => Some(sounds),
        _ => None,
    })
    .await;
    let names: Vec<&str> = sounds.iter().map(|sound| sound.name.as_str()).collect();
    assert_eq!(names, ["Bob's laugh", "Applause"]);
    assert_eq!(sounds[0].emoji_id.as_deref(), Some("1400000000000000300"));
    // The server's most played, the best ranked first.
    let top = discord.top_sounds(&guild).await.unwrap();
    assert_eq!(top, [sounds[1].id.clone(), sounds[0].id.clone()]);

    // Playing one takes being in the call; then everyone there hears of
    // it, Alice too, with the sound's volume.
    let quack = defaults.iter().find(|sound| sound.name == "quack").unwrap();
    assert!(discord.send_sound(&lounge, quack).await.is_err());
    discord.join(&guild, &lounge).await.unwrap();
    discord.send_sound(&lounge, quack).await.unwrap();
    discord.send_sound(&lounge, &sounds[0]).await.unwrap();
    let played = |user: String| {
        move |event| match event {
            Live::SoundPlayed(played) if played.user == user => Some(played),
            _ => None,
        }
    };
    let heard = live_where(&mut live, played(me.clone())).await;
    assert_eq!(
        (heard.channel.as_str(), heard.sound.as_str()),
        (lounge.as_str(), "1")
    );
    let heard = live_where(&mut live, played(me.clone())).await;
    assert_eq!(
        (heard.sound.as_str(), heard.volume),
        (sounds[0].id.as_str(), 0.8)
    );
    // As Discord's client sends them: the server only for a server's sound.
    let sent: serde_json::Value =
        serde_json::from_str(&control(server, "GET", "/_control/soundboard-sends", "")).unwrap();
    assert_eq!(sent[1]["sound_id"], "1");
    assert_eq!(sent[1]["emoji_name"], "🦆");
    assert!(sent[1].get("source_guild_id").is_none(), "{sent}");
    assert_eq!(sent[2]["source_guild_id"], guild.as_str());
    assert_eq!(sent[2]["emoji_id"], "1400000000000000300");

    // An emoji sent in the call, the standard animation without Nitro,
    // which everyone there hears of.
    discord
        .send_voice_effect(&lounge, None, "🔥", false)
        .await
        .unwrap();
    let effect = live_where(&mut live, |event| match event {
        Live::VoiceEffect(effect) if effect.user == me => Some(effect),
        _ => None,
    })
    .await;
    assert_eq!(
        (effect.channel.as_str(), effect.emoji_name.as_deref()),
        (lounge.as_str(), Some("🔥"))
    );
    assert!(!effect.join_sound && effect.emoji_id.is_none());
    let sent: serde_json::Value =
        serde_json::from_str(&control(server, "GET", "/_control/voice-effects", "")).unwrap();
    assert_eq!(sent[0]["emoji_name"], "🔥");
    assert_eq!(sent[0]["animation_type"], 1);
    assert_eq!(sent[0]["animation_id"], 0);

    // Bob plays one; its file comes from the CDN, Ogg for the server's.
    post_control(server, "/_control/soundboard-play?user=bob", "");
    let heard = live_where(&mut live, played(bob.clone())).await;
    let file = discord.sound_file(&heard.sound).await.unwrap();
    assert!(file.starts_with(b"OggS"));
    assert!(discord.sound_file(&quack.id).await.unwrap().len() > 1000);

    // A sound added to the server arrives on its own.
    let added = control(server, "POST", "/_control/soundboard-add?name=Bell", "");
    let sound = live_where(&mut live, |event| match event {
        Live::SoundboardSound(sound) => Some(sound),
        _ => None,
    })
    .await;
    assert_eq!(
        (sound.id.as_str(), sound.name.as_str()),
        (added.trim(), "Bell")
    );
    assert_eq!(sound.guild.as_deref(), Some(guild.as_str()));
    discord.leave(&guild);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn keeps_the_soundboards_settings() {
    let Fixture {
        _fake,
        discord,
        server,
        snapshot,
        guild,
        lounge,
        ..
    } = Fixture::start("keeps_the_soundboards_settings").await;
    let mut live = discord.live();
    let me = snapshot.user_id.clone().unwrap();
    assert_eq!(snapshot.soundboard_volume, None);
    assert!(snapshot.join_sounds.is_empty());

    // The favourites, in their order, and changed, which every session
    // hears of; the same settings count the sounds she played, the quack
    // most.
    assert_eq!(
        discord.favorite_sounds().await.unwrap(),
        ["1400000000000000321", "2"]
    );
    let (_, played) = discord.sound_frecency().await.unwrap();
    let played: Vec<_> = played
        .iter()
        .map(|(id, uses)| (id.as_str(), uses.total))
        .collect();
    assert_eq!(played, [("1", 6), ("1400000000000000321", 1)]);
    // A play counts there, for every client, the rest as it was.
    discord.count_sound_play("1").await.unwrap();
    discord.count_sound_play("3").await.unwrap();
    let (favorites, played) = discord.sound_frecency().await.unwrap();
    let totals: Vec<_> = played
        .iter()
        .map(|(id, uses)| (id.as_str(), uses.total))
        .collect();
    assert_eq!(totals, [("1", 7), ("1400000000000000321", 1), ("3", 1)]);
    assert_eq!(favorites, ["1400000000000000321", "2"]);
    discord
        .set_favorite_sounds(&["2".to_owned(), "1".to_owned()])
        .await
        .unwrap();
    let favorites = live_where(&mut live, |event| match event {
        Live::FavoriteSounds(favorites) => Some(favorites),
        _ => None,
    })
    .await;
    assert_eq!(favorites, ["2", "1"]);
    assert_eq!(discord.favorite_sounds().await.unwrap(), ["2", "1"]);

    // The volume, and a join sound for the server and one for every
    // server, keeping the custom status beside them.
    discord.set_soundboard_volume(42.5).await.unwrap();
    discord
        .set_join_sound(Some(&guild), Some(("1400000000000000320", Some(&guild))))
        .await
        .unwrap();
    discord
        .set_join_sound(None, Some(("2", None)))
        .await
        .unwrap();
    let snapshot = snapshot_where(&discord, |snapshot| snapshot.join_sounds.len() == 2).await;
    assert_eq!(snapshot.soundboard_volume, Some(42.5));
    // Stream previews hidden, beside the soundboard's volume in the same
    // voice settings, and shown again.
    assert!(!snapshot.stream_previews_hidden);
    discord.set_stream_previews_hidden(true).await.unwrap();
    let hidden = snapshot_where(&discord, |snapshot| snapshot.stream_previews_hidden).await;
    assert_eq!(hidden.soundboard_volume, Some(42.5));
    discord.set_stream_previews_hidden(false).await.unwrap();
    snapshot_where(&discord, |snapshot| !snapshot.stream_previews_hidden).await;
    // Allow my voice to be recorded in Clips: on until turned off, in the
    // settings' `clips`, which comes back whole.
    assert!(
        snapshot_where(&discord, |snapshot| snapshot.clips_voice_allowed)
            .await
            .clips_voice_allowed
    );
    discord.set_clips_voice_allowed(false).await.unwrap();
    let off = snapshot_where(&discord, |snapshot| !snapshot.clips_voice_allowed).await;
    assert_eq!(off.soundboard_volume, Some(42.5), "the rest stays");
    discord.set_clips_voice_allowed(true).await.unwrap();
    snapshot_where(&discord, |snapshot| snapshot.clips_voice_allowed).await;
    assert_eq!(
        snapshot
            .custom_status
            .as_ref()
            .map(|custom| custom.text.as_str()),
        Some("Testing BACKCORD")
    );

    // Joining with Nitro, the server's own plays for the others.
    post_control(server, "/_control/nitro", "");
    discord.join(&guild, &lounge).await.unwrap();
    discord.play_join_sound(&lounge).await.unwrap();
    let played = live_where(&mut live, |event| match event {
        Live::SoundPlayed(played) if played.user == me => Some(played),
        _ => None,
    })
    .await;
    assert_eq!(played.sound, "1400000000000000320");
    let asked: serde_json::Value =
        serde_json::from_str(&control(server, "GET", "/_control/custom-call-sounds", "")).unwrap();
    let animation = asked[0]["animation_id"].as_u64().unwrap();
    assert!((10..=15).contains(&animation), "{asked}");

    // Taken away, the one for every server is left.
    discord.set_join_sound(Some(&guild), None).await.unwrap();
    let snapshot = snapshot_where(&discord, |snapshot| snapshot.join_sounds.len() == 1).await;
    assert_eq!(snapshot.join_sounds[0].server, None);
    assert_eq!(snapshot.join_sounds[0].sound, "2");
    discord.leave(&guild);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn moderates_voice() {
    let Fixture {
        _fake,
        discord,
        server,
        snapshot,
        guild,
        lounge,
        ..
    } = Fixture::start("moderates_voice").await;
    let create_room = snapshot
        .servers
        .iter()
        .flat_map(|server| &server.voice_channels)
        .find(|found| found.name == "Create Room")
        .unwrap()
        .id
        .clone();
    // Alice's Staff role may mute, deafen and move members in voice, as
    // the voice menu does: Dave, muted and deafened by himself, is server
    // muted and deafened, then not, moved to Create Room and disconnected.
    let dave_in = |channel: &str| {
        let channel = channel.to_owned();
        move |snapshot: &Snapshot| {
            snapshot.voice.get(&channel).and_then(|members| {
                members
                    .iter()
                    .find(|member| member.name == "Dave")
                    .map(|member| (member.server_muted, member.server_deafened, member.muted))
            })
        }
    };
    let dave = snapshot_where(&discord, |snapshot| dave_in(&lounge)(snapshot).is_some())
        .await
        .voice[&lounge]
        .iter()
        .find(|member| member.name == "Dave")
        .unwrap()
        .user_id
        .clone();
    discord.server_mute(&guild, &dave, true).await.unwrap();
    snapshot_where(&discord, |snapshot| {
        dave_in(&lounge)(snapshot) == Some((true, false, true))
    })
    .await;
    discord.server_deafen(&guild, &dave, true).await.unwrap();
    snapshot_where(&discord, |snapshot| {
        dave_in(&lounge)(snapshot) == Some((true, true, true))
    })
    .await;
    discord.server_mute(&guild, &dave, false).await.unwrap();
    discord.server_deafen(&guild, &dave, false).await.unwrap();
    // Still muted by himself.
    snapshot_where(&discord, |snapshot| {
        dave_in(&lounge)(snapshot) == Some((false, false, true))
    })
    .await;
    discord
        .move_member(&guild, &dave, Some(&create_room))
        .await
        .unwrap();
    snapshot_where(&discord, |snapshot| {
        dave_in(&create_room)(snapshot).is_some() && dave_in(&lounge)(snapshot).is_none()
    })
    .await;
    discord.move_member(&guild, &dave, None).await.unwrap();
    snapshot_where(&discord, |snapshot| {
        dave_in(&create_room)(snapshot).is_none()
    })
    .await;
    discord
        .server_mute(&guild, &dave, true)
        .await
        .expect_err("he isn't in voice");
    let changes: serde_json::Value = serde_json::from_str(&crate::control(
        server,
        "GET",
        "/_control/voice-changes",
        "",
    ))
    .unwrap();
    assert_eq!(
        changes,
        serde_json::json!([
            {"user": dave, "mute": true},
            {"user": dave, "deaf": true},
            {"user": dave, "mute": false},
            {"user": dave, "deaf": false},
            {"user": dave, "channel_id": create_room},
            {"user": dave, "channel_id": null},
        ])
    );
    post_control(server, "/_control/voice-reset", "");
    snapshot_where(&discord, |snapshot| dave_in(&lounge)(snapshot).is_some()).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn knows_when_voice_channels_calls_started() {
    let Fixture {
        _fake,
        discord,
        server,
        snapshot,
        guild,
        lounge,
        ..
    } = Fixture::start("knows_when_voice_channels_calls_started").await;
    let create_room = snapshot
        .servers
        .iter()
        .flat_map(|server| &server.voice_channels)
        .find(|found| found.name == "Create Room")
        .unwrap()
        .id
        .clone();
    let now = || {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
    };
    // Opening the server asks once when its voice channels' calls started:
    // the Lounge's, 47 minutes before the fake started.
    discord.view(&guild, None);
    let snapshot = snapshot_where(&discord, |snapshot| {
        snapshot.voice_started.contains_key(&lounge)
    })
    .await;
    let started = snapshot.voice_started[&lounge];
    assert!(
        (46 * 60..=60 * 60).contains(&(now() - started)),
        "{started}"
    );
    assert!(!snapshot.voice_started.contains_key(&create_room));
    discord.view(&guild, Some(&lounge));

    // Someone joining an empty channel starts its call, and the last to
    // leave ends it, as VOICE_CHANNEL_START_TIME_UPDATE says.
    let dave = snapshot.voice[&lounge]
        .iter()
        .find(|member| member.name == "Dave")
        .unwrap()
        .user_id
        .clone();
    discord
        .move_member(&guild, &dave, Some(&create_room))
        .await
        .unwrap();
    let snapshot = snapshot_where(&discord, |snapshot| {
        snapshot.voice_started.contains_key(&create_room)
    })
    .await;
    assert!(now() - snapshot.voice_started[&create_room] < 60);
    assert_eq!(
        snapshot.voice_started[&lounge], started,
        "the Lounge's goes on"
    );
    discord.move_member(&guild, &dave, None).await.unwrap();
    snapshot_where(&discord, |snapshot| {
        !snapshot.voice_started.contains_key(&create_room)
    })
    .await;
    // Viewing another of its channels, after all that, asked nothing more.
    let asked = || -> serde_json::Value {
        serde_json::from_str(&control(server, "GET", "/_control/channel-info", "")).unwrap()
    };
    assert_eq!(asked(), serde_json::json!([guild]));
    post_control(server, "/_control/voice-reset", "");

    // A resumed session missed nothing, and asks nothing again.
    post_control(server, "/_control/gateway-reconnect", "");
    timeout(WAIT, async {
        while control(server, "GET", "/_control/sessions", "") != r#"{"identifies":1,"resumes":1}"#
        {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the session didn't resume");
    discord.set_status("idle").await.unwrap();
    presence_where(server, |presence| presence["status"] == "idle").await;
    discord.set_status("online").await.unwrap();
    assert_eq!(asked(), serde_json::json!([guild]));
    assert!(
        discord
            .snapshots()
            .borrow()
            .voice_started
            .contains_key(&lounge)
    );

    // Leaving takes its times; joined again, the server on screen is asked
    // again, once.
    discord.leave_server(&guild).await.unwrap();
    snapshot_where(&discord, |snapshot| snapshot.voice_started.is_empty()).await;
    post_control(server, "/_control/rejoin", "");
    let snapshot = snapshot_where(&discord, |snapshot| {
        snapshot.voice_started.get(&lounge) == Some(&started)
    })
    .await;
    assert!(snapshot.servers.iter().any(|known| known.id == guild));
    assert_eq!(asked(), serde_json::json!([guild, guild]));
}

/// A stage, as Discord's client runs one: joining puts Alice in the
/// audience; as its moderator she starts it with a topic, telling
/// @everyone, which
/// STAGE_INSTANCE_CREATE tells, becoming a speaker; she edits and ends it;
/// someone in the audience raises a hand, she invites them, and moves them
/// back, and dismisses their next request; invited herself, she says yes or no.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn runs_a_stage() {
    let fixture = Fixture::start("runs_a_stage").await;
    let (discord, server, guild) = (&fixture.discord, fixture.server, fixture.guild.as_str());
    let hall = "1400000000000000107";
    // Alice owns "Server", so she moderates its stage.
    post_control(
        server,
        "/_control/guild",
        r#"{"owner": "1400000000000000001"}"#,
    );
    post_control(server, "/_control/stage", "");
    snapshot_where(discord, |snapshot| {
        snapshot.servers[0]
            .voice_channels
            .iter()
            .any(|channel| channel.id == hall && channel.stage)
    })
    .await;
    // Its chat is asked for as any channel's.
    let chat = discord.history(guild, hall, Span::Latest).await.unwrap();
    assert!(chat.messages.is_empty());
    discord.join(guild, hall).await.unwrap();
    let me = fixture.snapshot.user_id.clone().unwrap();
    let mine = |snapshot: &Snapshot| {
        snapshot
            .voice
            .get(hall)
            .and_then(|members| members.iter().find(|member| member.user_id == me).cloned())
    };
    snapshot_where(discord, |snapshot| {
        mine(snapshot).is_some_and(|me| me.suppressed)
    })
    .await;

    discord
        .start_stage(guild, hall, "Town news", true, None)
        .await
        .unwrap();
    let snapshot = snapshot_where(discord, |snapshot| {
        mine(snapshot).is_some_and(|me| !me.suppressed) && snapshot.servers[0].stage(hall).is_some()
    })
    .await;
    assert_eq!(snapshot.servers[0].stage(hall).unwrap().topic, "Town news");
    // Telling @everyone, which her Mention @everyone allows.
    let starts: serde_json::Value =
        serde_json::from_str(&control(server, "GET", "/_control/stage-starts", "")).unwrap();
    assert_eq!(starts[0]["send_start_notification"], true);
    assert_eq!(snapshot.servers[0].stage_video_limit, 50);
    discord.edit_stage_topic(hall, "Questions").await.unwrap();
    snapshot_where(discord, |snapshot| {
        snapshot.servers[0]
            .stage(hall)
            .is_some_and(|stage| stage.topic == "Questions")
    })
    .await;

    let carol = "1400000000000000003";
    post_control(
        server,
        "/_control/stage-audience",
        &format!(r#"{{"user": "{carol}", "hand": true}}"#),
    );
    let person = |snapshot: &Snapshot| {
        snapshot.voice.get(hall).and_then(|members| {
            members
                .iter()
                .find(|member| member.user_id == carol)
                .cloned()
        })
    };
    snapshot_where(discord, |snapshot| {
        person(snapshot).is_some_and(|carol| carol.suppressed && carol.requested_to_speak.is_some())
    })
    .await;
    discord.set_speaker(guild, hall, carol, true).await.unwrap();
    snapshot_where(discord, |snapshot| {
        person(snapshot).is_some_and(|carol| !carol.suppressed)
    })
    .await;
    discord
        .set_speaker(guild, hall, carol, false)
        .await
        .unwrap();
    snapshot_where(discord, |snapshot| {
        person(snapshot).is_some_and(|carol| carol.suppressed && carol.requested_to_speak.is_none())
    })
    .await;

    // A hand raised again and dismissed: she stays in the audience.
    post_control(
        server,
        "/_control/stage-audience",
        &format!(r#"{{"user": "{carol}", "hand": true}}"#),
    );
    snapshot_where(discord, |snapshot| {
        person(snapshot).is_some_and(|carol| carol.suppressed && carol.requested_to_speak.is_some())
    })
    .await;
    discord
        .set_speaker(guild, hall, carol, false)
        .await
        .unwrap();
    snapshot_where(discord, |snapshot| {
        person(snapshot).is_some_and(|carol| carol.suppressed && carol.requested_to_speak.is_none())
    })
    .await;

    // To the audience and back: a hand raised, lowered, an invitation
    // declined and one accepted.
    discord.move_to_audience(guild, hall).await.unwrap();
    discord.request_to_speak(guild, hall, true).await.unwrap();
    snapshot_where(discord, |snapshot| {
        mine(snapshot).is_some_and(|me| me.suppressed && me.requested_to_speak.is_some())
    })
    .await;
    discord.request_to_speak(guild, hall, false).await.unwrap();
    post_control(server, "/_control/stage-invite", "");
    snapshot_where(discord, |snapshot| {
        mine(snapshot).is_some_and(|me| !me.suppressed && me.requested_to_speak.is_some())
    })
    .await;
    discord.move_to_audience(guild, hall).await.unwrap();
    post_control(server, "/_control/stage-invite", "");
    discord.become_speaker(guild, hall).await.unwrap();
    snapshot_where(discord, |snapshot| {
        mine(snapshot).is_some_and(|me| !me.suppressed && me.requested_to_speak.is_none())
    })
    .await;
    let changes: serde_json::Value =
        serde_json::from_str(&control(server, "GET", "/_control/stage-changes", "")).unwrap();
    let users: Vec<&str> = changes
        .as_array()
        .unwrap()
        .iter()
        .map(|change| change["user"].as_str().unwrap())
        .collect();
    assert_eq!(
        users,
        [
            "@me", carol, carol, carol, "@me", "@me", "@me", "@me", "@me"
        ]
    );

    discord.end_stage(hall).await.unwrap();
    snapshot_where(discord, |snapshot| {
        snapshot.servers[0].stage(hall).is_none()
    })
    .await;
}

/// A stage and its scheduled event, each request doing both as on Discord:
/// the event started makes the stage live with its name, and ended ends it;
/// a stage started as an event starts it, and ended completes it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn a_stage_and_its_event_start_and_end_together() {
    use backcord_discord::{ready::EVENT_STAGE, scheduled_event::EventForm};
    let fixture = Fixture::start("a_stage_and_its_event_start_and_end_together").await;
    let (discord, server, guild) = (&fixture.discord, fixture.server, fixture.guild.as_str());
    let hall = "1400000000000000107";
    post_control(
        server,
        "/_control/guild",
        r#"{"owner": "1400000000000000001"}"#,
    );
    post_control(server, "/_control/stage", "");
    snapshot_where(discord, |snapshot| {
        snapshot.servers[0]
            .voice_channels
            .iter()
            .any(|channel| channel.id == hall && channel.stage)
    })
    .await;
    discord.join(guild, hall).await.unwrap();
    let me = fixture.snapshot.user_id.clone().unwrap();
    snapshot_where(discord, |snapshot| {
        snapshot
            .voice
            .get(hall)
            .is_some_and(|members| members.iter().any(|member| member.user_id == me))
    })
    .await;
    let plan = async |name: &str| {
        let form = EventForm {
            kind: EVENT_STAGE,
            channel: Some(hall.into()),
            name: name.into(),
            start: "2030-06-01T20:00:00Z".into(),
            ..EventForm::default()
        };
        discord.save_event(guild, None, &form.body()).await.unwrap();
        let snapshot = snapshot_where(discord, |snapshot| {
            snapshot.servers[0]
                .events
                .iter()
                .any(|event| event.name == name)
        })
        .await;
        let events = &snapshot.servers[0].events;
        let event = events.iter().find(|event| event.name == name).unwrap();
        event.id.clone()
    };
    let live = |snapshot: &Snapshot, event: &str| {
        snapshot.servers[0]
            .stage(hall)
            .is_some_and(|stage| stage.event.as_deref() == Some(event))
            && snapshot.servers[0]
                .events
                .iter()
                .any(|known| known.id == event && known.status == 2)
    };
    let over = |snapshot: &Snapshot, event: &str| {
        snapshot.servers[0].stage(hall).is_none()
            && snapshot.servers[0]
                .events
                .iter()
                .all(|known| known.id != event)
    };
    let status = |status: u8| serde_json::json!({"status": status});

    // By the event.
    let talk = plan("Town talk").await;
    discord
        .save_event(guild, Some(&talk), &status(2))
        .await
        .unwrap();
    let snapshot = snapshot_where(discord, |snapshot| live(snapshot, &talk)).await;
    assert_eq!(snapshot.servers[0].stage(hall).unwrap().topic, "Town talk");
    discord
        .save_event(guild, Some(&talk), &status(3))
        .await
        .unwrap();
    snapshot_where(discord, |snapshot| over(snapshot, &talk)).await;

    // By the stage.
    let quiz = plan("Quiz").await;
    discord
        .start_stage(guild, hall, "Quiz night", false, Some(&quiz))
        .await
        .unwrap();
    snapshot_where(discord, |snapshot| live(snapshot, &quiz)).await;
    let starts: serde_json::Value =
        serde_json::from_str(&control(server, "GET", "/_control/stage-starts", "")).unwrap();
    assert_eq!(starts[0]["guild_scheduled_event_id"], quiz.as_str());
    discord.end_stage(hall).await.unwrap();
    snapshot_where(discord, |snapshot| over(snapshot, &quiz)).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn a_voice_channel_made_and_deleted_shows_and_goes_at_once() {
    let Fixture {
        _fake,
        discord,
        guild,
        lounge,
        ..
    } = Fixture::start("a_voice_channel_made_and_deleted_shows_and_goes_at_once").await;
    // As a join to create bot does: a voice channel made for Dave, him
    // moved into it, then the channel deleted with him still there. Each
    // shows in the snapshot that follows its event, who is in it included.
    let dave = snapshot_where(&discord, |snapshot| {
        snapshot
            .voice
            .get(&lounge)
            .is_some_and(|members| members.iter().any(|member| member.name == "Dave"))
    })
    .await
    .voice[&lounge]
        .iter()
        .find(|member| member.name == "Dave")
        .unwrap()
        .user_id
        .clone();
    use backcord_discord::service::ChannelSettings;
    let room = discord
        .create_channel(
            &guild,
            2,
            None,
            None,
            &ChannelSettings {
                name: "Dave's Channel".into(),
                ..Default::default()
            },
            &[],
        )
        .await
        .unwrap();
    let listed = |snapshot: &Snapshot, room: &str| {
        snapshot.servers[0]
            .voice_channels
            .iter()
            .any(|channel| channel.id == room && channel.name == "Dave's Channel")
    };
    snapshot_where(&discord, |snapshot| listed(snapshot, &room)).await;
    discord
        .move_member(&guild, &dave, Some(&room))
        .await
        .unwrap();
    snapshot_where(&discord, |snapshot| {
        snapshot
            .voice
            .get(&room)
            .is_some_and(|members| members.iter().any(|member| member.user_id == dave))
    })
    .await;
    discord.delete_channel(&room).await.unwrap();
    let snapshot = snapshot_where(&discord, |snapshot| !listed(snapshot, &room)).await;
    assert!(
        !snapshot.voice.contains_key(&room),
        "Dave goes with the channel"
    );
}

/// The Activities in voice channels: READY_SUPPLEMENTAL lists Bob's Watch
/// Together in the Lounge, EMBEDDED_ACTIVITY_UPDATE_V2 ends it and starts it
/// again, and its name and limit come with its icon from GET
/// /applications/public; an invite of target_type 2 is to it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn shows_the_activities_in_voice_channels() {
    let Fixture {
        _fake,
        discord,
        server,
        snapshot,
        lounge,
        bob,
        ..
    } = Fixture::start("shows_the_activities_in_voice_channels").await;
    let watch = "1400000000000000960";
    let running = &snapshot.voice_activities[&lounge];
    assert_eq!(running.len(), 1);
    assert_eq!(&*running[0].application, watch);
    assert_eq!(
        running[0]
            .users
            .iter()
            .map(|user| &**user)
            .collect::<Vec<_>>(),
        [bob.as_str()]
    );
    // Its icon names it.
    let icon = backcord_discord::activity::application_icon(watch).unwrap();
    discord.download(&icon, 1 << 20).await.unwrap();
    assert_eq!(
        backcord_discord::activity::application_name(watch).as_deref(),
        Some("Watch Together")
    );
    assert_eq!(
        backcord_discord::activity::application_limit(watch),
        Some(8),
        "Up to 8 participants"
    );
    // An invite to it: target_type 2, naming its application.
    let code = discord
        .create_activity_invite(&lounge, watch, 3600, 0)
        .await
        .unwrap();
    let invites: serde_json::Value =
        serde_json::from_str(&control(server, "GET", "/_control/invites", "")).unwrap();
    let made = invites
        .as_array()
        .unwrap()
        .iter()
        .find(|invite| invite["code"] == code.as_str())
        .unwrap();
    assert_eq!(made["target_type"], 2);
    assert_eq!(made["target_application"]["id"], watch);
    assert_eq!(made["channel"]["id"], lounge.as_str());
    assert!(
        discord
            .create_activity_invite(&lounge, "1", 3600, 0)
            .await
            .is_err(),
        "not an Activity"
    );
    post_control(server, "/_control/activity?stop", "");
    snapshot_where(&discord, |snapshot| {
        !snapshot.voice_activities.contains_key(&lounge)
    })
    .await;
    post_control(server, "/_control/activity", "");
    snapshot_where(&discord, |snapshot| {
        snapshot.voice_activities.contains_key(&lounge)
    })
    .await;
}

/// A voice channel's status, as Discord's client sets it: it takes Set
/// Voice Channel Status, which the server's owner holds; VOICE_CHANNEL_STATUS_UPDATE
/// shows it, op 43's answer gives it, and none clears it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn sets_a_voice_channels_status() {
    let Fixture {
        _fake,
        discord,
        server,
        snapshot,
        guild,
        lounge,
        ..
    } = Fixture::start("sets_a_voice_channels_status").await;
    let me = snapshot.user_id.clone().unwrap();
    // Managing channels isn't enough.
    assert!(
        discord
            .set_voice_status(&lounge, Some("Chilling"))
            .await
            .is_err()
    );
    post_control(
        server,
        "/_control/guild",
        &serde_json::json!({ "owner": me }).to_string(),
    );
    discord
        .set_voice_status(&lounge, Some("Chilling"))
        .await
        .unwrap();
    snapshot_where(&discord, |snapshot| {
        snapshot.voice_status.get(&lounge).map(|status| &**status) == Some("Chilling")
    })
    .await;
    // Op 43 gives it too, to a client that asks.
    discord.view(&guild, None);
    snapshot_where(&discord, |snapshot| {
        snapshot.voice_started.contains_key(&lounge)
    })
    .await;
    assert_eq!(
        discord
            .snapshots()
            .borrow()
            .voice_status
            .get(&lounge)
            .map(|status| &**status),
        Some("Chilling")
    );
    // Over 500 characters is refused; none clears it.
    let long = "a".repeat(501);
    assert!(
        discord
            .set_voice_status(&lounge, Some(&long))
            .await
            .is_err()
    );
    discord.set_voice_status(&lounge, None).await.unwrap();
    snapshot_where(&discord, |snapshot| {
        !snapshot.voice_status.contains_key(&lounge)
    })
    .await;
    let sent: serde_json::Value =
        serde_json::from_str(&control(server, "GET", "/_control/voice-statuses", "")).unwrap();
    assert_eq!(
        sent,
        serde_json::json!([
            {"channel": lounge, "status": "Chilling"},
            {"channel": lounge, "status": "Chilling"},
            {"channel": lounge, "status": long},
            {"channel": lounge, "status": null},
        ])
    );
}

/// Discord's undocumented VOICE_STATE_UPDATE_BATCH, as the fake guesses it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn takes_in_voice_states_sent_in_batches() {
    let Fixture {
        _fake,
        discord,
        server,
        snapshot,
        lounge,
        bob,
        ..
    } = Fixture::start("takes_in_voice_states_sent_in_batches").await;
    let room = snapshot
        .servers
        .iter()
        .flat_map(|server| &server.voice_channels)
        .find(|found| found.name == "Create Room")
        .unwrap()
        .id
        .clone();
    let named = |name: &str| {
        let found = snapshot.voice[&lounge].iter().find(|one| one.name == name);
        found.unwrap().user_id.clone()
    };
    let (carol, dave) = (named("Carol"), named("Dave"));
    let is_in = |snapshot: &Snapshot, channel: &str, user: &str| {
        let members = snapshot.voice.get(channel);
        members.is_some_and(|members| members.iter().any(|one| one.user_id == user))
    };

    // Dave moves and Carol leaves: the first snapshot with one has both.
    let moves = serde_json::json!([
        {"user": dave, "channel": room}, {"user": carol, "channel": null}]);
    post_control(server, "/_control/voice-batch", &moves.to_string());
    let moved = snapshot_where(&discord, |snapshot| {
        is_in(snapshot, &room, &dave) || !is_in(snapshot, &lounge, &carol)
    })
    .await;
    assert!(is_in(&moved, &room, &dave) && !is_in(&moved, &lounge, &dave));
    assert!(!is_in(&moved, &lounge, &carol) && is_in(&moved, &lounge, &bob));

    // One that can't be read moves nobody, and its fields are kept. Then one
    // by servers, its states sent alone too, is read, and it isn't new.
    let odd = serde_json::json!({"voice_states": [{"user_id": bob}]});
    post_control(server, "/_control/voice-batch?raw", &odd.to_string());
    let noted = || {
        backcord_discord::changes::list()
            .into_iter()
            .find(|change| change.what.detail() == "VOICE_STATE_UPDATE_BATCH")
    };
    timeout(WAIT, async {
        while noted().is_none_or(|change| change.fields.is_empty()) {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the odd batch is noted");
    let back = serde_json::json!([
        {"user": dave, "channel": lounge}, {"user": carol, "channel": lounge}]);
    post_control(
        server,
        "/_control/voice-batch?servers&also",
        &back.to_string(),
    );
    let back = snapshot_where(&discord, |snapshot| is_in(snapshot, &lounge, &dave)).await;
    assert!(is_in(&back, &lounge, &carol) && is_in(&back, &lounge, &bob));
    assert!(!is_in(&back, &room, &dave));
    assert!(noted().is_none());
}
