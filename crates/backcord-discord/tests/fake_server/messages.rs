//! Reading, sending and changing messages, and what they hold.

use super::*;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn reads_history_and_member_lists() {
    let Fixture {
        _fake,
        discord,
        server,
        snapshot,
        guild,
        general,
        lounge,
        bob,
    } = Fixture::start("reads_history_and_member_lists").await;
    // READY, then the voice states from READY_SUPPLEMENTAL, which the
    // fixture waited for.
    assert_eq!(snapshot.servers.len(), 1);
    let server_shown = &snapshot.servers[0];
    assert_eq!(server_shown.name, "Server");
    let general_shown = server_shown.text_channels().next().unwrap();
    assert_eq!(general_shown.name, "general");
    assert!(
        general_shown.marks.unread,
        "the fixture leaves the last messages unread"
    );
    assert_eq!(server_shown.voice_channels[0].name, "Lounge");
    let in_voice: Vec<_> = snapshot.voice[&lounge]
        .iter()
        .map(|member| member.name.as_str())
        .collect();
    assert_eq!(in_voice, ["Bob", "Carol", "Dave"]);
    assert!(snapshot.voice[&lounge][0].streaming, "Bob is live");
    assert_eq!(snapshot.voice[&lounge][0].user_id, bob);
    let last_read = general_shown.marks.last_read;

    // Two pages of history: 50, then the rest, oldest first. The latest
    // starts with a boost, which shows as Discord's notice of it.
    let latest = discord
        .history(&guild, &general, Span::Latest)
        .await
        .unwrap();
    assert!(latest.full);
    let (oldest, latest) = (latest.oldest.unwrap(), latest.messages);
    assert_eq!(latest.len(), 50);
    assert_eq!(oldest, latest[0].order());
    assert_eq!(
        latest[0].system.as_deref(),
        Some("just boosted the server!")
    );
    assert_eq!(
        last_read.to_string(),
        latest[latest.len() - 6].id,
        "read up to the fixture's last five messages"
    );
    let older = discord
        .history(&guild, &general, Span::Before(&oldest.to_string()))
        .await
        .unwrap();
    assert!(!older.full);
    let older = older.messages;
    assert_eq!(older.len(), 10);
    assert!(older[0].content.starts_with("Welcome to **BACKCORD**"));
    assert_eq!(
        (older[0].reactions[0].count, older[0].reactions[0].me),
        (2, true)
    );
    assert!(older[3].reply.is_some());
    // A jump asks for the messages around one, and scrolling down from
    // there for those after, as Discord's client does.
    let welcome = &older[0].id;
    let around = discord
        .history(&guild, &general, Span::Around(welcome))
        .await
        .unwrap();
    assert_eq!(
        &around.messages[0].id, welcome,
        "nothing is before the first"
    );
    assert!(around.messages.len() >= 20 && around.messages.len() <= 26);
    assert!(!around.full, "so it reaches the channel's start");
    assert!(!around.newest, "half a page from it on, so more may follow");
    let last = &latest.last().unwrap().id;
    let around_last = discord
        .history(&guild, &general, Span::Around(last))
        .await
        .unwrap();
    assert!(around_last.newest, "the newest message is the last");
    assert!(around_last.full, "and half a page is before it");
    // Jump to Date asks around the first snowflake of a time, which no
    // message has: Discord answers with those before it and from it on.
    let at = (older[0].order() + 1).to_string();
    let dated = discord
        .history(&guild, &general, Span::Around(&at))
        .await
        .unwrap();
    assert_eq!(&dated.messages[0].id, welcome, "the one before it");
    assert!(dated.messages[1].order() > older[0].order());
    let newest = around.messages.last().unwrap().id.clone();
    let after = discord
        .history(&guild, &general, Span::After(&newest))
        .await
        .unwrap();
    assert!(!after.full, "the rest of the channel");
    assert!(after.messages[0].order() > around.messages.last().unwrap().order());
    assert_eq!(
        after.messages.last().map(|message| &message.id),
        latest.last().map(|message| &message.id),
        "up to the newest, oldest first"
    );
    let image = &older[1].attachments[0];
    let preview = discord
        .download(image.preview_url.as_deref().unwrap(), 1 << 20)
        .await
        .unwrap();
    assert!(preview.starts_with(b"\x89PNG"));
    assert_eq!(&preview[16..24], &[0, 0, 2, 38, 0, 0, 1, 88], "550x344");

    // The channel's member list arrives once it's on screen, grouped as in
    // Discord: the hoisted Mods role, then online, then offline.
    let mut live = discord.live();
    discord.view(&guild, Some(&general));
    let members = live_where(&mut live, |event| match event {
        Live::Members {
            channel, members, ..
        } if channel == general => Some(members),
        _ => None,
    })
    .await;
    let listed: Vec<_> = members
        .iter()
        .map(|member| (member.name.as_str(), member.group.as_str(), member.presence))
        .collect();
    assert_eq!(
        listed,
        [
            ("Bob", "Mods — 1", Presence::DoNotDisturb),
            ("Alice", "Online — 2", Presence::Online),
            ("Carol", "Online — 2", Presence::Idle),
            ("Dave", "Offline — 1", Presence::Offline)
        ]
    );
    assert_eq!(members[0].color, Some(0x3498db), "the Mods role's blue");
    assert_eq!(members[0].activity.as_deref(), Some("Playing Factorio"));
    assert_eq!(
        members[2].activity.as_deref(),
        Some("🌙 back later\nafter dinner, probably")
    );
    assert!(
        members[2].avatar.contains("/guilds/"),
        "Carol's server avatar"
    );

    // Lounge has the same readers as #general, so it shares the list
    // without asking Discord again, and so does going back.
    discord.view(&guild, Some(&lounge));
    let shared = live_where(&mut live, |event| match event {
        Live::Members {
            channel, members, ..
        } if channel == lounge => Some(members),
        _ => None,
    })
    .await;
    assert_eq!(shared, members);
    discord.view(&guild, Some(&general));
    live_where(&mut live, |event| match event {
        Live::Members { channel, .. } if channel == general => Some(()),
        _ => None,
    })
    .await;
    assert_eq!(
        self::control(server, "GET", "/_control/list-requests", ""),
        "1"
    );

    // Hidden from Bots, Lounge has a list of its own. Asking for it stops
    // #general's, whose rows show again at once while BACKCORD subscribes
    // again, so the list stays live.
    post_control(server, "/_control/hide-from-bots", &lounge);
    snapshot_where(&discord, |snapshot| {
        snapshot.servers.iter().any(|server| {
            server
                .voice_channels
                .iter()
                .any(|channel| channel.id == lounge && !channel.overwrites.is_empty())
        })
    })
    .await;
    discord.view(&guild, Some(&lounge));
    let own = live_where(&mut live, |event| match event {
        Live::Members {
            channel, members, ..
        } if channel == lounge => Some(members),
        _ => None,
    })
    .await;
    assert_eq!(own, members);
    discord.view(&guild, Some(&general));
    let again = live_where(&mut live, |event| match event {
        Live::Members {
            channel, members, ..
        } if channel == general => Some(members),
        _ => None,
    })
    .await;
    assert_eq!(again, members, "#general's list as it was");
    until("#general's list was asked for again", || {
        self::control(server, "GET", "/_control/list-requests", "") == "3"
    })
    .await;
    // Discord's sync for it, which replaces the kept rows.
    live_where(&mut live, |event| match event {
        Live::Members { channel, .. } if channel == general => Some(()),
        _ => None,
    })
    .await;

    // Invisible, Alice's row shows her offline, as Discord's apps show
    // their own account, though Discord still lists her online.
    let alice = |members: std::sync::Arc<[ListedMember]>| {
        members
            .iter()
            .find(|member| member.name == "Alice")
            .map(|member| member.presence)
    };
    for (status, presence) in [
        ("invisible", Presence::Offline),
        ("online", Presence::Online),
    ] {
        discord.set_status(status).await.unwrap();
        let shown = live_where(&mut live, |event| match event {
            Live::Members {
                channel, members, ..
            } if channel == general => Some(members),
            _ => None,
        })
        .await;
        assert_eq!(alice(shown), Some(presence), "{status}");
    }
    post_control(server, "/_control/hide-from-bots", "");

    let account = snapshot.account.as_ref().expect("the account");
    assert_eq!(account.name, "Alice");
    assert!(
        account
            .avatar
            .contains("/avatars/1400000000000000001/alice1.webp")
    );

    // Reading the channel clears its unread mark.
    discord.mark_read(&guild, &general, true);
    let newest = latest.last().unwrap().id.clone();
    snapshot_where(&discord, |snapshot| {
        let general = snapshot.servers[0].text_channels().next().unwrap().marks;
        !general.unread && general.last_read.to_string() == newest
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn a_message_link_looks_up_the_message_it_links_to() {
    let Fixture {
        _fake,
        discord,
        guild,
        general,
        ..
    } = Fixture::start("a_message_link_looks_up_the_message_it_links_to").await;
    let first = discord
        .history(&guild, &general, Span::Latest)
        .await
        .unwrap()
        .messages
        .swap_remove(0);
    let linked = discord
        .linked_message(&guild, &general, &first.id)
        .await
        .unwrap()
        .expect("the message");
    assert_eq!(
        (&linked.id, &linked.author_id, &linked.content),
        (&first.id, &first.author_id, &first.content)
    );
    // Asking around one that's gone answers with its neighbour, which
    // isn't it.
    let gone = (first.id.parse::<u64>().unwrap() - 1).to_string();
    assert_eq!(
        discord
            .linked_message(&guild, &general, &gone)
            .await
            .unwrap(),
        None
    );
    // Discord refuses a channel this account can't see.
    assert!(
        discord
            .linked_message(&guild, "1", &first.id)
            .await
            .is_err()
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn a_reply_looks_up_the_original_discord_left_out() {
    let Fixture {
        _fake,
        discord,
        server,
        guild,
        general,
        ..
    } = Fixture::start("a_reply_looks_up_the_original_discord_left_out").await;
    let history = async || {
        discord
            .history(&guild, &general, Span::Latest)
            .await
            .unwrap()
            .messages
    };
    let first = history().await.swap_remove(0);
    let reply = control(
        server,
        "POST",
        &format!("/_control/unlooked-reply?channel={general}&to={}", first.id),
        "",
    );
    let replied = history()
        .await
        .into_iter()
        .find(|message| message.id == reply.trim())
        .unwrap();
    assert_eq!(
        replied.reply,
        Some(Reply::Unknown {
            id: first.id.clone()
        })
    );
    let original = discord.original(&guild, &general, &first.id).await.unwrap();
    assert!(
        matches!(&original, Some(Reply::Message { id, content, .. })
            if *id == first.id && *content == first.content),
        "{original:?}"
    );
    // Asking around one that's gone answers with its neighbor.
    let gone = (first.id.parse::<u64>().unwrap() - 1).to_string();
    assert_eq!(
        discord.original(&guild, &general, &gone).await.unwrap(),
        None
    );
}

/// `/tts` sends with `tts`, which Discord keeps in a DM and where the
/// account holds Send TTS Messages; Alice doesn't in "Server".
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn a_message_goes_read_aloud() {
    let Fixture {
        _fake,
        discord,
        server,
        snapshot,
        guild,
        general,
        ..
    } = Fixture::start("a_message_goes_read_aloud").await;
    let dm_bob = snapshot
        .conversations
        .iter()
        .find(|dm| dm.name == "Bob")
        .unwrap()
        .id
        .clone();
    for (guild, channel, said) in [
        (guild.as_str(), general.as_str(), "in the server"),
        (backcord_discord::ready::PRIVATE, dm_bob.as_str(), "to Bob"),
    ] {
        let nonce = backcord_discord::message::nonce();
        discord
            .send(
                guild,
                channel,
                said,
                backcord_discord::api::Sending {
                    tts: true,
                    ..sending(&nonce, None)
                },
                vec![],
            )
            .await
            .unwrap();
    }
    assert_eq!(control(server, "GET", "/_control/tts", ""), r#"["to Bob"]"#);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn sends_edits_and_deletes_messages() {
    let Fixture {
        _fake,
        discord,
        server,
        snapshot,
        guild,
        general,
        ..
    } = Fixture::start("sends_edits_and_deletes_messages").await;
    let mut live = discord.live();
    // Bob chats live until stopped.
    let control = reqwest::Client::new();
    control
        .post(format!("{server}/_control/chat-start"))
        .send()
        .await
        .unwrap();
    let message = live_where(&mut live, |event| match event {
        Live::Created(message) => Some(message),
        _ => None,
    })
    .await;
    control
        .post(format!("{server}/_control/chat-stop"))
        .send()
        .await
        .unwrap();
    assert_eq!(message.author, "Bob");
    assert!(message.content.starts_with("Live Message 0"));
    assert_eq!(
        discord.color(&snapshot.servers[0], &message.author_id),
        Some(0x3498db),
        "Bob's name takes the Mods role's blue"
    );
    snapshot_where(&discord, |snapshot| {
        snapshot.servers[0]
            .text_channels()
            .next()
            .unwrap()
            .marks
            .unread
    })
    .await;

    // Sending, reacting, editing and deleting.
    let nonce = backcord_discord::message::nonce();
    let sent = discord
        .send(
            &guild,
            &general,
            "hello from BACKCORD",
            sending(&nonce, Some(&message.id)),
            vec![],
        )
        .await
        .unwrap();
    assert!(sent.reply.is_some());
    // A reply to a message deleted meanwhile goes as a plain message.
    let orphan = discord
        .send(
            &guild,
            &general,
            "replying to nothing",
            sending(&backcord_discord::message::nonce(), Some("1")),
            vec![],
        )
        .await
        .expect("sent without its reply");
    assert!(orphan.reply.is_none());
    let echoed = live_where(&mut live, |event| match event {
        Live::Created(message) if message.id == sent.id => Some(message),
        _ => None,
    })
    .await;
    assert_eq!(echoed.nonce.as_deref(), Some(nonce.as_str()));
    discord.react(&general, &sent.id, "🎉", true).await.unwrap();
    live_where(&mut live, |event| match event {
        Live::Reaction {
            me: true,
            added: true,
            ..
        } => Some(()),
        _ => None,
    })
    .await;
    let edited = discord
        .edit(&general, &sent.id, "edited", None)
        .await
        .unwrap();
    assert!(edited.edited);
    // An edit takes a file off by naming those to keep, as Discord's
    // client does, and refuses to leave nothing at all. The files are
    // counted as they go.
    let progress = std::sync::Arc::new(backcord_discord::upload_progress::Progress::new(2));
    // A time before that got nowhere, as when the connection was lost, isn't
    // counted with this one.
    progress.prepared(1_000_000);
    let nonce = backcord_discord::message::nonce();
    let files = discord
        .send(
            &guild,
            &general,
            "",
            backcord_discord::api::Sending {
                progress: Some(&progress),
                ..sending(&nonce, None)
            },
            vec![
                backcord_discord::api::NewFile {
                    name: "a.txt".into(),
                    data: b"a".to_vec().into(),
                    description: Some("The letter a".into()),
                },
                backcord_discord::api::NewFile {
                    name: "b.txt".into(),
                    data: b"b".to_vec().into(),
                    description: None,
                },
            ],
        )
        .await
        .unwrap();
    assert_eq!(files.attachment_ids.len(), 2);
    assert_eq!(
        progress.stage(),
        backcord_discord::upload_progress::Stage::Uploading { percent: 100 }
    );
    // A file's description (alt text) goes with it, as Discord's client
    // sends it beside the upload.
    assert_eq!(
        files.attachments[0].description.as_deref(),
        Some("The letter a")
    );
    assert_eq!(files.attachments[1].description, None);
    let kept = discord
        .edit(&general, &files.id, "", Some(&files.attachment_ids[1..]))
        .await
        .unwrap();
    let names: Vec<&str> = kept
        .attachments
        .iter()
        .map(|file| file.name.as_str())
        .collect();
    assert_eq!(names, ["b.txt"]);
    assert_eq!(kept.attachment_ids, files.attachment_ids[1..]);
    assert!(
        discord
            .edit(&general, &files.id, "", Some(&[]))
            .await
            .is_err()
    );
    // Add Attachments: an edit adds files after those it keeps, uploaded as
    // a new message's are and named by their place among the uploads.
    let added = discord
        .edit_adding(
            &general,
            &files.id,
            "with more",
            &kept.attachment_ids,
            vec![backcord_discord::api::NewFile {
                name: "c.txt".into(),
                data: b"c".to_vec().into(),
                description: Some("The letter c".into()),
            }],
        )
        .await
        .unwrap();
    let names: Vec<&str> = added
        .attachments
        .iter()
        .map(|file| file.name.as_str())
        .collect();
    assert_eq!(names, ["b.txt", "c.txt"]);
    assert_eq!(added.attachment_ids[0], kept.attachment_ids[0]);
    assert_eq!(
        added.attachments[1].description.as_deref(),
        Some("The letter c")
    );
    assert_eq!(added.content, "with more");
    let uploads = self::control(server, "GET", "/_control/edit-uploads", "");
    assert_eq!(uploads, format!("[\"{} c.txt\"]", files.id));
    discord.delete(&general, &sent.id).await.unwrap();
    live_where(&mut live, |event| match event {
        Live::Deleted { id, .. } if id == sent.id => Some(()),
        _ => None,
    })
    .await;
    // Deleting one Discord no longer has, as from a timeline that still
    // showed it, does what was asked.
    discord.delete(&general, &sent.id).await.unwrap();

    // Someone else's message goes only with Manage Messages, which Mods
    // gives.
    post_control(server, "/_control/mention", "");
    let bobs = live_where(&mut live, |event| match event {
        Live::Created(message) if message.content.contains("co-op tonight") => Some(message),
        _ => None,
    })
    .await;
    assert!(discord.delete(&general, &bobs.id).await.is_err());
    let alice = discord.snapshots().borrow().user_id.clone().unwrap();
    let mods = "1400000000000000110";
    for add in [true, false] {
        discord
            .member_role(&guild, &alice, mods, add)
            .await
            .unwrap();
        let snapshot = snapshot_where(&discord, |snapshot| {
            snapshot.servers[0]
                .marks
                .roles
                .iter()
                .any(|role| role == mods)
                == add
        })
        .await;
        let joined = &snapshot.servers[0];
        assert_eq!(
            joined.deletes(&joined.text_channels[0], &alice, &joined.marks.roles),
            if add { Deletes::Any } else { Deletes::Own }
        );
        if add {
            discord.delete(&general, &bobs.id).await.unwrap();
            live_where(&mut live, |event| match event {
                Live::Deleted { id, .. } if id == bobs.id => Some(()),
                _ => None,
            })
            .await;
        }
    }

    // Timed out, Alice only reads "Server" until the timeout ends by
    // itself.
    post_control(server, "/_control/timeout-alice", "2");
    let timed_out = snapshot_where(&discord, |snapshot| {
        snapshot.servers[0].my_timeout.is_some()
    })
    .await;
    let access = |snapshot: &backcord_discord::service::Snapshot| {
        snapshot.servers[0]
            .text_channels()
            .next()
            .unwrap()
            .marks
            .access
    };
    assert_eq!(access(&timed_out), Access::Locked);
    let nonce = backcord_discord::message::nonce();
    assert!(
        discord
            .send(&guild, &general, "let me in", sending(&nonce, None), vec![])
            .await
            .is_err()
    );
    let lifted = snapshot_where(&discord, |snapshot| {
        snapshot.servers[0].my_timeout.is_none()
    })
    .await;
    assert_eq!(access(&lifted), Access::Join);
    let nonce = backcord_discord::message::nonce();
    discord
        .send(&guild, &general, "back", sending(&nonce, None), vec![])
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn votes_in_and_posts_polls() {
    let Fixture {
        _fake,
        discord,
        server,
        guild,
        general,
        ..
    } = Fixture::start("votes_in_and_posts_polls").await;
    let control = reqwest::Client::new();
    let mut live = discord.live();
    // Polls: a vote comes back live, who voted lists by answer, and Alice's
    // own poll ends early with a notice of its winner.
    let posted = control
        .post(format!("{server}/_control/poll?alice"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    let poll = live_where(&mut live, |event| match event {
        Live::Created(message) if message.poll.is_some() => Some(message),
        _ => None,
    })
    .await;
    assert_eq!(poll.id, posted.trim());
    assert!(!poll.editable && !poll.forwardable);
    discord.vote(&general, &poll.id, &[2]).await.unwrap();
    live_where(&mut live, |event| match event {
        Live::Vote {
            answer: 2,
            me: true,
            added: true,
            ..
        } => Some(()),
        _ => None,
    })
    .await;
    let voters = discord
        .voters(&guild, &general, &poll.id, 2, None, 100)
        .await
        .unwrap();
    assert_eq!(voters.len(), 3);
    assert_eq!(voters.iter().filter(|voter| voter.me).count(), 1);
    discord.end_poll(&general, &poll.id).await.unwrap();
    let closed = live_where(&mut live, |event| match event {
        Live::Updated(message) if message.id == poll.id => Some(message),
        _ => None,
    })
    .await;
    assert!(closed.poll.as_ref().is_some_and(|poll| poll.finalized));
    let notice = live_where(&mut live, |event| match event {
        Live::Created(message) if message.system.is_some() => Some(message),
        _ => None,
    })
    .await;
    assert!(
        notice
            .system
            .as_deref()
            .is_some_and(|said| said.ends_with("Winning answer: 🍜 Ramen, 3 votes (75%).")),
        "{notice:?}"
    );

    // Posting a poll, as Discord's "Create a Poll" dialog does.
    let new_poll = backcord_discord::api::NewPoll {
        question: "Movie tonight?".into(),
        answers: vec![
            backcord_discord::api::NewAnswer {
                text: "Yes".into(),
                emoji: Some("🍿".into()),
            },
            backcord_discord::api::NewAnswer {
                text: "No".into(),
                emoji: None,
            },
        ],
        hours: 4,
        multiselect: false,
    };
    discord
        .send_poll(&guild, &general, &new_poll)
        .await
        .unwrap();
    let posted = live_where(&mut live, |event| match event {
        Live::Created(message) => message
            .poll
            .clone()
            .filter(|poll| poll.question == "Movie tonight?"),
        _ => None,
    })
    .await;
    let answers: Vec<_> = posted
        .answers
        .iter()
        .map(|answer| (answer.id, answer.text.as_str(), answer.emoji.clone()))
        .collect();
    assert_eq!(
        answers,
        [(1, "Yes", Some(("🍿".to_owned(), None))), (2, "No", None)]
    );
    let expiry = posted.expiry.unwrap();
    let now = backcord_discord::message::snowflake_ms(&backcord_discord::message::nonce());
    assert!(
        expiry.abs_diff(now + 4 * 3_600_000) < 60_000,
        "it takes votes for four hours"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn forwards_messages() {
    let Fixture {
        _fake,
        discord,
        server,
        guild,
        general,
        ..
    } = Fixture::start("forwards_messages").await;
    let control = reqwest::Client::new();
    let mut live = discord.live();
    // A message of Bob's to forward.
    post_control(server, "/_control/chat-start", "");
    let message = live_where(&mut live, |event| match event {
        Live::Created(message) => Some(message),
        _ => None,
    })
    .await;
    post_control(server, "/_control/chat-stop", "");
    // Forwarding, as Discord's client does: a message of its own that
    // carries the original, then the message added as another.
    discord
        .forward((&guild, &general, &message.id), (&guild, &general), false)
        .await
        .unwrap();
    let forward = live_where(&mut live, |event| match event {
        Live::Created(forward) if forward.forwarded => Some(forward),
        _ => None,
    })
    .await;
    assert_eq!(forward.content, message.content);
    assert!(!forward.editable && forward.forwardable);
    discord
        .send_forward_note((&guild, &general), "look at this", false)
        .await
        .unwrap();
    live_where(&mut live, |event| match event {
        Live::Created(note) if note.content == "look at this" => Some(()),
        _ => None,
    })
    .await;
    let forwards: serde_json::Value = serde_json::from_str(
        &control
            .get(format!("{server}/_control/forwards"))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(forwards[0]["target"], general.as_str());
    // {"location":"forwarding"}
    assert_eq!(
        forwards[0]["context"],
        "eyJsb2NhdGlvbiI6ImZvcndhcmRpbmcifQ=="
    );
    // A message Discord doesn't have isn't forwarded.
    assert!(
        discord
            .forward((&guild, &general, "1"), (&guild, &general), false)
            .await
            .is_err()
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn types_and_mentions() {
    let Fixture {
        _fake,
        discord,
        server,
        guild,
        general,
        ..
    } = Fixture::start("types_and_mentions").await;
    let control = reqwest::Client::new();
    let mut live = discord.live();
    // Bob starts typing, and BACKCORD says Alice is typing.
    control
        .post(format!("{server}/_control/typing"))
        .send()
        .await
        .unwrap();
    let typing = live_where(&mut live, |event| match event {
        Live::Typing {
            guild,
            channel,
            name,
            ..
        } => Some((guild, channel, name)),
        _ => None,
    })
    .await;
    assert_eq!(
        typing,
        (Some(guild.clone()), general.clone(), "Bob".to_owned())
    );
    // With his custom typing indicator: three cats, a wave and "meowing".
    control
        .post(format!("{server}/_control/typing?styled"))
        .send()
        .await
        .unwrap();
    let style = live_where(&mut live, |event| match event {
        Live::Typing {
            style: Some(style), ..
        } => Some(style),
        _ => None,
    })
    .await;
    assert_eq!(
        (
            style.shown_emojis().len(),
            style.shown_animation(),
            style.word()
        ),
        (
            3,
            backcord_discord::typing_style::TypingAnimation::Wave,
            "meowing"
        )
    );
    discord.typing(&general).await.unwrap();
    let typed = control
        .get(format!("{server}/_control/typed"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    let typed: Vec<String> = serde_json::from_str(&typed).unwrap();
    assert_eq!(typed, vec![general.clone()]);

    // Mentions: a search finds members by name, and only Mods may be mentioned,
    // since Alice can't mention everyone.
    let found = discord.search_members(&guild, "car").await.unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(discord.name(&guild, &found[0]).as_deref(), Some("Carol"));
    let listed = discord.snapshots().borrow().servers[0].clone();
    assert!(
        !listed
            .text_channels()
            .next()
            .unwrap()
            .marks
            .mention_everyone
    );
    let mentionable: Vec<_> = listed
        .mentionable(false)
        .into_iter()
        .map(|(_, name, _)| name)
        .collect();
    assert_eq!(mentionable, ["Mods"]);
    assert_eq!(
        listed.mentionable(true).len(),
        5,
        "Bots, Crew, Staff and Leads too, for those who may"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn shows_embeds_and_media() {
    let Fixture {
        _fake,
        discord,
        server,
        guild,
        general,
        ..
    } = Fixture::start("shows_embeds_and_media").await;
    let control = reqwest::Client::new();
    let mut live = discord.live();
    // Link previews: the article's arrives in an update, as Discord crawls
    // the page after the message is sent. A GIF link shows as a picture,
    // without its address.
    control
        .post(format!("{server}/_control/embeds"))
        .send()
        .await
        .unwrap();
    let article = live_where(&mut live, |event| match event {
        Live::Updated(message) if !message.embeds.is_empty() => Some(message),
        _ => None,
    })
    .await;
    assert_eq!(article.embeds[0].provider.as_deref(), Some("Example News"));
    assert_eq!(article.attachments[0].shown, Shown::Embed(0));
    let latest = discord
        .history(&guild, &general, Span::Latest)
        .await
        .unwrap()
        .messages;
    let [.., video, gif, card] = latest.as_slice() else {
        panic!("the embeds were posted");
    };
    assert!(video.embeds[0].video);
    assert_eq!(video.attachments[0].shown, Shown::Poster(0));
    assert!(gif.content.is_empty() && gif.embeds.is_empty());
    assert_eq!(gif.attachments[0].shown, Shown::Message);
    assert_eq!(card.author, "Status Bot");
    assert_eq!(card.embeds[0].fields.len(), 4);
    // Pictures come from Discord's proxy; the linked site is never asked.
    // The GIF is an MP4, with its first frame as a picture.
    let preview = gif.attachments[0].preview_url.as_deref().unwrap();
    assert_eq!(
        &discord.download(preview, 1 << 20).await.unwrap()[4..8],
        b"ftyp"
    );
    let still = gif.attachments[0].still_url.as_deref().unwrap();
    assert!(!discord.download(still, 1 << 20).await.unwrap().is_empty());
    assert!(
        discord
            .download("https://example.com/bike.png", 1 << 20)
            .await
            .is_err()
    );

    // An attached video plays from its file, which downloads as it plays,
    // under a poster the media proxy makes.
    control
        .post(format!("{server}/_control/clip"))
        .send()
        .await
        .unwrap();
    let posted = live_where(&mut live, |event| match event {
        Live::Created(message) if message.content == "Watch this" => Some(message),
        _ => None,
    })
    .await;
    let clip = &posted.attachments[0];
    assert!(!clip.image && clip.dimensions == Some((480, 270)));
    let poster = clip.preview_url.as_deref().unwrap();
    assert!(!discord.download(poster, 1 << 20).await.unwrap().is_empty());
    // A link that ran out is signed anew; one that isn't a Discord file's
    // isn't taken.
    let signed = clip.video_url.as_deref().unwrap();
    assert_eq!(discord.renew_attachment(signed).await.unwrap(), signed);
    // Several go in one request, each beside its new one.
    let several = [signed.to_owned(), poster.to_owned()];
    let renewed = discord.renew_attachments(&several).await.unwrap();
    assert_eq!(renewed[0], (signed.to_owned(), signed.to_owned()));
    assert!(
        discord
            .renew_attachment("https://example.com/bike.png")
            .await
            .is_err()
    );
    // It downloads in parts, as a browser asks for a video's: the whole
    // file from its start, or its last bytes alone, where an MP4's index
    // may be.
    let video_url = clip.video_url.as_deref().unwrap();
    let (start, size, downloaded) = download_part(&discord, video_url, 0, None).await;
    assert_eq!((start, size), (0, clip.size));
    assert_eq!(Some(downloaded.len() as u64), clip.size);
    assert_eq!(&downloaded[4..8], b"ftyp");
    let end = downloaded.len() as u64;
    let (start, size, tail) = download_part(&discord, video_url, end - 100, None).await;
    assert_eq!((start, size), (end - 100, clip.size));
    assert_eq!(tail, downloaded[downloaded.len() - 100..]);
    let (start, _, middle) = download_part(&discord, video_url, 10, Some(20)).await;
    assert_eq!((start, middle.as_slice()), (10, &downloaded[10..20]));
    assert!(
        discord
            .download_part(video_url, 0, None, end - 1)
            .await
            .is_err(),
        "too large"
    );
    // A forward of it shows the clip it carries.
    let forward = live_where(&mut live, |event| match event {
        Live::Created(message) if message.forwarded => Some(message),
        _ => None,
    })
    .await;
    assert_eq!(forward.content, "Watch this");
    assert_eq!(forward.attachments, posted.attachments);
    // So does a linked post's, its card's thumbnail the poster.
    let linked = live_where(&mut live, |event| match event {
        Live::Created(message) if message.content.starts_with("https://vxtwitter.com/") => {
            Some(message)
        }
        _ => None,
    })
    .await;
    assert!(linked.embeds[0].video);
    let poster = &linked.attachments[0];
    assert_eq!(poster.shown, Shown::Poster(0));
    let (_, _, linked) =
        download_part(&discord, poster.video_url.as_deref().unwrap(), 0, None).await;
    assert_eq!(&linked[4..8], b"ftyp");
}

/// A part of a file, as [`Discord::download_part`] gives it: where it
/// starts, the file's size, and its bytes.
async fn download_part(
    discord: &Discord,
    url: &str,
    from: u64,
    to: Option<u64>,
) -> (u64, Option<u64>, Vec<u8>) {
    use futures_util::StreamExt;
    let mut part = discord.download_part(url, from, to, 1 << 20).await.unwrap();
    let mut data = Vec::new();
    while let Some(chunk) = part.chunks.next().await {
        data.extend_from_slice(&chunk.unwrap());
    }
    (part.start, part.size, data)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn highlights_mentions() {
    let Fixture {
        _fake,
        discord,
        server,
        guild,
        general,
        ..
    } = Fixture::start("highlights_mentions").await;
    // Bob calls on Alice every way Discord highlights for her, through her
    // Crew role among them, and two ways it doesn't.
    post_control(server, "/_control/mentions", "");
    let snapshot = discord.snapshots().borrow().clone();
    let me = snapshot.user_id.clone().unwrap();
    assert!(
        snapshot.servers[0]
            .marks
            .roles
            .contains(&"1400000000000000112".to_owned())
    );
    let latest = discord
        .history(&guild, &general, Span::Latest)
        .await
        .unwrap()
        .messages;
    let highlighted: Vec<bool> = latest[latest.len() - 7..]
        .iter()
        .map(|message| message.mentions_me(&me, Some(&snapshot.servers[0].marks)))
        .collect();
    assert_eq!(
        highlighted,
        [true, true, true, true, true, false, false],
        "by name, Crew, @everyone, @here and a reply; not Mods, nor nothing"
    );
}

/// Who reacted to a message, a page at a time, as a reaction's tooltip and
/// the Reactions window ask; and a moderator removing someone's reaction.
/// Part of [`talks_to_the_fake_server`], whose session it shares.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn lists_who_reacted_as_discords_client_does() {
    let fixture = Fixture::start("lists_who_reacted_as_discords_client_does").await;
    let discord = &fixture.discord;
    let server = fixture.server;
    let guild = fixture.guild.as_str();
    let general = fixture.general.as_str();
    let latest = discord.history(guild, general, Span::Latest).await.unwrap();
    let newest = latest
        .messages
        .iter()
        .find(|message| {
            message
                .reactions
                .iter()
                .any(|reaction| reaction.key == "🎉")
        })
        .expect("the fixture's newest message, with reactions");
    let id = newest.id.clone();
    let names = |people: &[backcord_discord::service::Reactor]| -> Vec<(String, String, bool)> {
        people
            .iter()
            .map(|person| (person.name.clone(), person.username.clone(), person.me))
            .collect()
    };
    let first = discord
        .reactors(guild, general, &id, "🎉", None, 2)
        .await
        .unwrap();
    assert_eq!(
        names(&first),
        [
            ("Alice".into(), "alice".into(), true),
            ("Bob".into(), "bob".into(), false)
        ]
    );
    let rest = discord
        .reactors(guild, general, &id, "🎉", Some(&first[1].id), 100)
        .await
        .unwrap();
    assert_eq!(
        rest.iter()
            .map(|person| person.name.as_str())
            .collect::<Vec<_>>(),
        ["Carol", "Dave"]
    );
    assert!(!rest[0].avatar.is_empty());
    let pages = self::control(server, "GET", "/_control/reactor-pages", "");
    assert!(pages.contains("limit=2&type=0"), "{pages}");
    assert!(pages.contains(&format!("after={}", first[1].id)), "{pages}");

    // A moderator removes Dave's.
    discord
        .remove_reaction(general, &id, "🎉", &rest[1].id)
        .await
        .unwrap();
    let removed = self::control(server, "GET", "/_control/reactor-removals", "");
    assert!(removed.contains(&format!("🎉 {}", rest[1].id)), "{removed}");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn super_reactions_need_nitro_and_arrive_with_their_colours() {
    let fixture = Fixture::start("super_reactions_need_nitro_and_arrive_with_their_colours").await;
    let discord = &fixture.discord;
    let server = fixture.server;
    let (guild, general) = (fixture.guild.as_str(), fixture.general.as_str());
    let nonce = backcord_discord::message::nonce();
    let sent = discord
        .send(guild, general, "make it pop", sending(&nonce, None), vec![])
        .await
        .unwrap();
    let mut live = discord.live();
    // Discord turns it down without Nitro.
    assert!(
        discord
            .super_react(general, &sent.id, "🎉", true)
            .await
            .is_err()
    );
    post_control(server, "/_control/nitro", "");
    discord
        .super_react(general, &sent.id, "🎉", true)
        .await
        .unwrap();
    let colors = live_where(&mut live, |event| match event {
        Live::Reaction {
            me: true,
            added: true,
            burst: Some(colors),
            ..
        } => Some(colors),
        _ => None,
    })
    .await;
    assert_eq!(colors, ["#f0ca59", "#e07f45"]);
    // Carol's, on the newest message, arrives the same way.
    post_control(server, "/_control/react?burst", "");
    live_where(&mut live, |event| match event {
        Live::Reaction {
            me: false,
            added: true,
            burst: Some(_),
            ..
        } => Some(()),
        _ => None,
    })
    .await;
    discord
        .super_react(general, &sent.id, "🎉", false)
        .await
        .unwrap();
    live_where(&mut live, |event| match event {
        Live::Reaction {
            me: true,
            added: false,
            burst: Some(_),
            ..
        } => Some(()),
        _ => None,
    })
    .await;
    let sent_burst = self::control(server, "GET", "/_control/burst-reactions", "");
    assert!(
        sent_burst.contains(&format!("add {} 🎉", sent.id)),
        "{sent_burst}"
    );
    assert!(
        sent_burst.contains(&format!("remove {} 🎉", sent.id)),
        "{sent_burst}"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn moderators_clear_reactions_and_remove_embeds() {
    let fixture = Fixture::start("moderators_clear_reactions_and_remove_embeds").await;
    let discord = &fixture.discord;
    let server = fixture.server;
    let guild = fixture.guild.as_str();
    let general = fixture.general.as_str();
    let latest = discord.history(guild, general, Span::Latest).await.unwrap();
    let newest = latest
        .messages
        .iter()
        .find(|message| {
            message
                .reactions
                .iter()
                .any(|reaction| reaction.key == "🎉")
        })
        .expect("the fixture's newest message, with reactions");
    let (id, flags) = (newest.id.clone(), newest.flags);
    // Without Manage Messages, Discord refuses.
    assert!(discord.remove_reactions(general, &id, None).await.is_err());
    assert!(discord.suppress_embeds(general, &id, flags).await.is_err());
    let alice = discord.snapshots().borrow().user_id.clone().unwrap();
    let mods = "1400000000000000110";
    discord
        .member_role(guild, &alice, mods, true)
        .await
        .unwrap();
    snapshot_where(discord, |snapshot| {
        snapshot.servers[0]
            .marks
            .roles
            .iter()
            .any(|role| role == mods)
    })
    .await;
    discord
        .remove_reactions(general, &id, Some("🎉"))
        .await
        .unwrap();
    discord.remove_reactions(general, &id, None).await.unwrap();
    let cleared = self::control(server, "GET", "/_control/reaction-clears", "");
    assert!(cleared.contains(&format!("{id} 🎉")), "{cleared}");
    assert!(cleared.contains(&format!("{id} all")), "{cleared}");
    discord.suppress_embeds(general, &id, flags).await.unwrap();
    let edits = self::control(server, "GET", "/_control/flag-edits", "");
    assert!(edits.contains(&format!("{id} {}", flags | 4)), "{edits}");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn deletes_all_of_its_own_messages_in_a_dm_or_a_server() {
    use backcord_discord::service::Purged;
    use std::sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    };
    let Fixture {
        _fake,
        discord,
        snapshot,
        guild,
        general,
        ..
    } = Fixture::start("deletes_all_of_its_own_messages_in_a_dm_or_a_server").await;
    let dm_bob = snapshot
        .conversations
        .iter()
        .find(|dm| dm.name == "Bob")
        .unwrap()
        .id
        .clone();
    let counts = Mutex::new(vec![]);
    let progress = |done: Purged| counts.lock().unwrap().push(done.deleted);
    let stop = AtomicBool::new(false);

    // A DM's: Alice's go, one at a time, after Discord indexed the DM;
    // Bob's stay, and a second time finds none.
    let done = discord
        .delete_own_messages(None, &dm_bob, &stop, &progress)
        .await
        .unwrap();
    assert!(done.deleted > 0, "{done:?}");
    assert_eq!(
        std::mem::take(&mut *counts.lock().unwrap()),
        (1..=done.deleted).collect::<Vec<_>>()
    );
    let left = discord
        .history(PRIVATE, &dm_bob, Span::Latest)
        .await
        .unwrap()
        .messages;
    assert!(
        left.iter()
            .any(|message| message.content == "See you at nine")
    );
    assert!(
        left.iter()
            .all(|message| message.content != "Yes, bringing snacks")
    );
    let again = discord
        .delete_own_messages(None, &dm_bob, &stop, &progress)
        .await
        .unwrap();
    assert_eq!(again.deleted, 0);

    // A server's, across its channels; stopped, it deletes nothing more.
    for words in ["one", "two"] {
        let nonce = backcord_discord::message::nonce();
        discord
            .send(&guild, &general, words, sending(&nonce, None), vec![])
            .await
            .unwrap();
    }
    stop.store(true, Ordering::Relaxed);
    let stopped = discord
        .delete_own_messages(Some(&guild), "", &stop, &progress)
        .await
        .unwrap();
    assert_eq!(stopped, Purged::default());
    stop.store(false, Ordering::Relaxed);
    let done = discord
        .delete_own_messages(Some(&guild), "", &stop, &progress)
        .await
        .unwrap();
    assert_eq!(done.deleted, 2, "{done:?}");
    let left = discord
        .history(&guild, &general, Span::Latest)
        .await
        .unwrap()
        .messages;
    assert!(
        left.iter()
            .all(|message| message.content != "one" && message.content != "two")
    );
    let again = discord
        .delete_own_messages(Some(&guild), "", &stop, &progress)
        .await
        .unwrap();
    assert_eq!(again.deleted, 0);
}

/// Delete all DMs' own parts: a DM found by its person, not opened again
/// while it's listed, and its history read through without the search.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn sweeps_its_own_messages_from_a_dms_whole_history() {
    use backcord_discord::service::Purged;
    use std::sync::atomic::{AtomicBool, Ordering};
    let Fixture {
        _fake,
        discord,
        snapshot,
        ..
    } = Fixture::start("sweeps_its_own_messages_from_a_dms_whole_history").await;
    let bob = snapshot
        .conversations
        .iter()
        .find(|dm| dm.name == "Bob")
        .unwrap()
        .clone();
    let stop = AtomicBool::new(true);
    let person = bob.person.clone().unwrap();
    assert_eq!(discord.dm_to_wipe(&person, &stop).await.unwrap(), None);
    assert_eq!(
        discord
            .sweep_own_messages(&bob.id, &stop, &|_| {})
            .await
            .unwrap(),
        Purged::default()
    );
    stop.store(false, Ordering::Relaxed);
    assert_eq!(
        discord.dm_to_wipe(&person, &stop).await.unwrap(),
        Some((bob.id.clone(), false))
    );
    let done = discord
        .sweep_own_messages(&bob.id, &stop, &|_| {})
        .await
        .unwrap();
    assert!(done.deleted > 0, "{done:?}");
    let left = discord
        .history(PRIVATE, &bob.id, Span::Latest)
        .await
        .unwrap()
        .messages;
    assert!(
        left.iter()
            .any(|message| message.content == "See you at nine")
    );
    assert!(
        left.iter()
            .all(|message| message.content != "Yes, bringing snacks")
    );
    let again = discord
        .sweep_own_messages(&bob.id, &stop, &|_| {})
        .await
        .unwrap();
    assert_eq!(again.deleted, 0);
}

/// Delete all DMs finds a DM once closed, and deletes from it as it is.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn finds_a_closed_dm_and_sweeps_it_without_opening_it() {
    use std::sync::atomic::AtomicBool;
    let Fixture { _fake, discord, .. } =
        Fixture::start("finds_a_closed_dm_and_sweeps_it_without_opening_it").await;
    let carol = discord.find_people("carol")[0].id.clone();
    let stop = AtomicBool::new(false);
    let (dm, new) = discord.dm_to_wipe(&carol, &stop).await.unwrap().unwrap();
    assert!(new, "she had none with Carol");
    for words in ["one", "two"] {
        let nonce = backcord_discord::message::nonce();
        discord
            .send(PRIVATE, &dm, words, sending(&nonce, None), vec![])
            .await
            .unwrap();
    }
    discord.close_dm(&dm).await.unwrap();
    let mut found = vec![];
    for _ in 0..100 {
        found = discord.unlisted_reads().await.unwrap();
        if found.contains(&dm) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(found.contains(&dm), "{found:?}");
    let closed = discord.unlisted_dm(&dm, &stop).await.unwrap().unwrap();
    assert!(!closed.group);
    assert_eq!(closed.recipients, [carol]);
    assert_eq!(discord.unlisted_dm("1", &stop).await.unwrap(), None, "gone");
    let done = discord
        .sweep_own_messages(&dm, &stop, &|_| {})
        .await
        .unwrap();
    assert_eq!(done.deleted, 2, "{done:?}");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn exports_a_channels_history_a_page_at_a_time() {
    use std::sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    };
    /// What an export takes, oldest first; none when stopped. `counts`
    /// gets how many came after each page.
    async fn exported(
        discord: &Discord,
        channel: &str,
        most: Option<usize>,
        since: Option<u64>,
        stop: &AtomicBool,
        counts: &Mutex<Vec<usize>>,
    ) -> Option<Vec<serde_json::Value>> {
        let mut all = vec![];
        let count = discord
            .export_history(channel, most, since, stop, &mut |page| {
                all.extend(page);
                counts.lock().unwrap().push(all.len());
                Ok(())
            })
            .await
            .unwrap()?;
        assert_eq!(count, all.len());
        all.reverse();
        Some(all)
    }
    let Fixture {
        _fake,
        discord,
        server,
        guild,
        general,
        ..
    } = Fixture::start("exports_a_channels_history_a_page_at_a_time").await;
    // #general's sixty, and forty-five more: more than a page of a hundred.
    for at in 0..45 {
        let nonce = backcord_discord::message::nonce();
        discord
            .send(
                &guild,
                &general,
                &format!("export {at}"),
                sending(&nonce, None),
                vec![],
            )
            .await
            .unwrap();
    }
    post_control(server, "/_control/history", "");
    let counts = Mutex::new(vec![]);
    let stop = AtomicBool::new(false);

    // All of it: a whole page, then the rest before its oldest, oldest first.
    let all = exported(&discord, &general, None, None, &stop, &counts)
        .await
        .unwrap();
    assert_eq!(all.len(), 105);
    assert!(
        all[0]["content"]
            .as_str()
            .unwrap()
            .starts_with("Welcome to **BACKCORD**")
    );
    assert_eq!(all[104]["content"], "export 44");
    let ids: Vec<u64> = all
        .iter()
        .map(|value| value["id"].as_str().unwrap().parse().unwrap())
        .collect();
    assert!(ids.windows(2).all(|pair| pair[0] < pair[1]), "oldest first");
    assert_eq!(std::mem::take(&mut *counts.lock().unwrap()), [100, 105]);
    let asked: Vec<String> =
        serde_json::from_str(&control(server, "GET", "/_control/history", "")).unwrap();
    assert_eq!(
        asked,
        [
            "?limit=100".to_owned(),
            format!("?limit=100&before={}", ids[5]),
        ]
    );

    // The newest thirty, in one page of thirty.
    post_control(server, "/_control/history", "");
    let newest = exported(&discord, &general, Some(30), None, &stop, &counts)
        .await
        .unwrap();
    assert_eq!(newest, all[75..]);
    let asked: Vec<String> =
        serde_json::from_str(&control(server, "GET", "/_control/history", "")).unwrap();
    assert_eq!(asked, ["?limit=30"]);

    // From a snowflake on: the messages from it, and no page more.
    let since = exported(&discord, &general, None, Some(ids[90]), &stop, &counts)
        .await
        .unwrap();
    assert_eq!(since, all[90..]);

    // Stopped, it gives nothing.
    stop.store(true, Ordering::Relaxed);
    assert!(
        exported(&discord, &general, None, None, &stop, &counts)
            .await
            .is_none()
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn auto_delete_deletes_this_accounts_messages_in_time() {
    /// Auto Delete, off again however the test ends.
    struct On;
    impl Drop for On {
        fn drop(&mut self) {
            backcord_discord::service::set_auto_delete(0, 0);
        }
    }
    let Fixture {
        _fake,
        discord,
        guild,
        general,
        ..
    } = Fixture::start("auto_delete_deletes_this_accounts_messages_in_time").await;
    let mut live = discord.live();
    let _on = On;
    backcord_discord::service::set_auto_delete(1_000, 0);
    let nonce = backcord_discord::message::nonce();
    let started = std::time::Instant::now();
    let sent = discord
        .send(
            &guild,
            &general,
            "gone in a second",
            sending(&nonce, None),
            vec![],
        )
        .await
        .unwrap();
    live_where(&mut live, |event| match event {
        Live::Deleted { id, .. } if id == sent.id => Some(()),
        _ => None,
    })
    .await;
    assert!(
        started.elapsed() >= Duration::from_millis(900),
        "not before its time"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn sends_a_voice_message() {
    let Fixture {
        _fake,
        discord,
        guild,
        general,
        ..
    } = Fixture::start("sends_a_voice_message").await;
    let mut live = discord.live();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let recording = std::fs::read(root.join("testing/fixtures/voice-tone.ogg")).unwrap();
    let nonce = backcord_discord::message::nonce();
    // Its waveform: silent, half and full, as base64.
    let clip = backcord_discord::api::VoiceClip {
        duration_secs: 2.0,
        waveform: "AID/".into(),
    };
    let sent = discord
        .send_voice_message(&guild, &general, sending(&nonce, None), recording, clip)
        .await
        .unwrap();
    let echoed = live_where(&mut live, |event| match event {
        Live::Created(message) if message.id == sent.id => Some(message),
        _ => None,
    })
    .await;
    let voice = echoed.voice.as_ref().expect("a voice message");
    assert_eq!(voice.duration_ms, 2000);
    assert_eq!(&voice.waveform[..], [0, 128, 255]);
    assert_eq!(echoed.attachments[0].name, "voice-message.ogg");
    assert!(echoed.content.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn lists_reads_and_removes_the_inboxs_for_you() {
    let fixture = Fixture::start("lists_reads_and_removes_the_inboxs_for_you").await;
    let discord = &fixture.discord;
    let items = discord.notification_items().await.unwrap();
    assert_eq!(items[0]["type"], "friend_request_pending");
    assert_eq!(items[0]["acked"], false);
    let id = items[0]["id"].as_str().unwrap();
    discord.read_notification_item(id).await.unwrap();
    let items = discord.notification_items().await.unwrap();
    assert_eq!(items[0]["acked"], true);
    discord.delete_notification_item(id).await.unwrap();
    let items = discord.notification_items().await.unwrap();
    assert!(items.iter().all(|item| item["id"] != id));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn lists_recent_mentions_with_the_inboxs_filters() {
    let fixture = Fixture::start("lists_recent_mentions_with_the_inboxs_filters").await;
    let discord = &fixture.discord;
    let server = fixture.server;
    let guild = fixture.guild.as_str();
    self::control(server, "POST", "/_control/mentions", "");
    let said = |found: &[serde_json::Value]| -> Vec<String> {
        found
            .iter()
            .map(|message| message["content"].as_str().unwrap_or_default().to_owned())
            .collect()
    };
    let name = "can you check the route?";
    let all = said(&discord.recent_mentions(true, true, None).await.unwrap());
    for words in [
        name,
        "meet at the bridge",
        "the ferry is cancelled",
        "anyone still online?",
    ] {
        assert!(
            all.iter().any(|text| text.contains(words)),
            "{words} in {all:?}"
        );
    }
    assert!(
        !all.iter().any(|text| text.contains("please pin the plan")),
        "{all:?}"
    );
    // Without @everyone and @here, then without roles too.
    let some = said(&discord.recent_mentions(false, true, None).await.unwrap());
    assert!(some.iter().any(|text| text.contains("meet at the bridge")));
    assert!(
        !some
            .iter()
            .any(|text| text.contains("ferry") || text.contains("still online"))
    );
    let named = said(&discord.recent_mentions(false, false, None).await.unwrap());
    assert!(
        named
            .iter()
            .all(|text| !text.contains("meet at the bridge")),
        "{named:?}"
    );
    assert!(named.iter().any(|text| text.contains(name)));
    // Of another server, none of these.
    let elsewhere = said(
        &discord
            .recent_mentions(true, true, Some("1"))
            .await
            .unwrap(),
    );
    assert!(
        !elsewhere.iter().any(|text| text.contains(name)),
        "{elsewhere:?}"
    );
    let here = discord
        .recent_mentions(true, true, Some(guild))
        .await
        .unwrap();
    let top = here[0]["id"].as_str().unwrap().to_owned();
    assert_eq!(here[0]["guild_id"], guild);

    // Marked read, the top one leaves the list.
    discord.delete_recent_mention(&top).await.unwrap();
    let left = discord
        .recent_mentions(true, true, Some(guild))
        .await
        .unwrap();
    assert!(left.iter().all(|message| message["id"] != top.as_str()));
    let sent: serde_json::Value = serde_json::from_str(&self::control(
        server,
        "GET",
        "/_control/recent-mentions",
        "",
    ))
    .unwrap();
    assert_eq!(sent["deleted"], serde_json::json!([top]));
    assert_eq!(
        sent["queries"][1], "limit=25&roles=true&everyone=false",
        "{sent}"
    );
    assert_eq!(
        sent["queries"][4],
        format!("limit=25&roles=true&everyone=true&guild_id={guild}")
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn bookmarks_messages_as_discords_client_does() {
    let fixture = Fixture::start("bookmarks_messages_as_discords_client_does").await;
    let discord = &fixture.discord;
    let server = fixture.server;
    let (guild, general) = (fixture.guild.as_str(), fixture.general.as_str());
    assert!(discord.saved_messages().await.unwrap().is_empty());
    // Alice's own message, which she then deletes, and someone else's.
    let nonce = backcord_discord::message::nonce();
    let mine = discord
        .send(guild, general, "keep this", sending(&nonce, None), vec![])
        .await
        .unwrap()
        .id;
    let latest = discord.history(guild, general, Span::Latest).await.unwrap();
    let theirs = latest
        .messages
        .iter()
        .rev()
        .find(|message| message.id != mine)
        .expect("the fixture's history")
        .id
        .clone();
    discord.bookmark(general, &theirs, true).await.unwrap();
    discord.bookmark(general, &mine, true).await.unwrap();
    assert_eq!(
        self::control(server, "GET", "/_control/saved-messages", ""),
        format!(r#"["{general}/{mine}","{general}/{theirs}"]"#)
    );
    let saved = discord.saved_messages().await.unwrap();
    assert_eq!(saved.len(), 2);
    assert_eq!(saved[0]["save_data"]["message_id"], mine.as_str());
    assert_eq!(saved[0]["save_data"]["guild_id"], guild);
    assert!(saved[0]["save_data"]["due_at"].is_null());
    assert_eq!(saved[0]["message"]["content"], "keep this");

    // Deleted, it stays saved without its message.
    discord.delete(general, &mine).await.unwrap();
    let saved = discord.saved_messages().await.unwrap();
    assert!(saved[0]["message"].is_null(), "{saved:?}");

    discord.bookmark(general, &mine, false).await.unwrap();
    discord.bookmark(general, &theirs, false).await.unwrap();
    assert!(discord.saved_messages().await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn reminds_of_messages_as_discords_client_does() {
    let fixture = Fixture::start("reminds_of_messages_as_discords_client_does").await;
    let discord = &fixture.discord;
    let server = fixture.server;
    let (guild, general) = (fixture.guild.as_str(), fixture.general.as_str());
    let latest = discord.history(guild, general, Span::Latest).await.unwrap();
    let id = latest
        .messages
        .last()
        .expect("the fixture's history")
        .id
        .clone();
    let mut live = discord.live();

    // Remind Me: the save with its `due_at`, which the gateway tells of.
    let due = "2099-06-01T09:00:00.000Z";
    discord.remind(general, &id, due).await.unwrap();
    let made = live_where(&mut live, |event| match event {
        Live::SavedMessage(saved) => Some(saved),
        _ => None,
    })
    .await;
    assert_eq!(made["save_data"]["message_id"], id.as_str());
    assert_eq!(made["save_data"]["due_at"], due);
    assert_eq!(made["save_data"]["guild_id"], guild);
    assert!(made["message"].is_object());
    assert_eq!(
        self::control(server, "GET", "/_control/saved-messages", ""),
        format!(r#"["{general}/{id}"]"#)
    );

    // Snooze Reminder: the same save, due later.
    let later = "2099-06-02T09:00:00.000Z";
    discord.remind(general, &id, later).await.unwrap();
    let saved = discord.saved_messages().await.unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0]["save_data"]["due_at"], later);

    // Mark Complete: taken away, and the gateway says so.
    discord.bookmark(general, &id, false).await.unwrap();
    let gone = live_where(&mut live, |event| match event {
        Live::SavedMessageDeleted { channel, message } => Some((channel, message)),
        _ => None,
    })
    .await;
    assert_eq!(gone, (general.to_owned(), id.clone()));
    assert!(discord.saved_messages().await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn reactions_to_its_messages_notify_as_its_settings_say() {
    let fixture = Fixture::start("reactions_to_its_messages_notify_as_its_settings_say").await;
    let discord = &fixture.discord;
    let server = fixture.server;
    let (guild, general) = (fixture.guild.as_str(), fixture.general.as_str());
    let nonce = backcord_discord::message::nonce();
    discord
        .send(
            guild,
            general,
            "react to this",
            sending(&nonce, None),
            vec![],
        )
        .await
        .unwrap();
    let mut live = discord.live();
    let (added, notified) = next_reaction(server, &mut live).await;
    assert!(added);
    let (user, name, emoji, in_guild) = notified.expect("a notification");
    assert_eq!((name.as_deref(), emoji.as_str()), (Some("Carol"), "🎉"));
    assert!(!user.is_empty());
    assert_eq!(in_guild.as_deref(), Some(guild));
    assert!(!next_reaction(server, &mut live).await.0, "taken back");

    // Only DMs: a server's reaction doesn't notify.
    discord
        .set_reaction_notifications(settings::REACTIONS_ONLY_DMS)
        .await
        .unwrap();
    timeout(WAIT, async {
        while discord
            .snapshots()
            .borrow()
            .account
            .as_ref()
            .is_none_or(|account| account.reaction_notifications != settings::REACTIONS_ONLY_DMS)
        {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the setting came back");
    let (added, notified) = next_reaction(server, &mut live).await;
    assert!(added);
    assert_eq!(notified, None);
}

/// Carol reacts to #general's newest message, or takes it back: whether she
/// added it, and the notification that came right after, if any: who, their
/// name, the emoji and the server.
#[allow(clippy::type_complexity, reason = "a test's tuple of what it reads")]
async fn next_reaction(
    server: &str,
    live: &mut tokio::sync::broadcast::Receiver<Live>,
) -> (
    bool,
    Option<(String, Option<String>, String, Option<String>)>,
) {
    post_control(server, "/_control/react", "");
    let added = live_where(live, |event| match event {
        Live::Reaction { added, .. } => Some(added),
        _ => None,
    })
    .await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let mut notified = None;
    while let Ok(event) = live.try_recv() {
        if let Live::ReactionNotify {
            user,
            name,
            emoji,
            guild,
            ..
        } = event
        {
            notified = Some((user, name, emoji, guild));
        }
    }
    (added, notified)
}

/// Solo media and Solo testo: a run over a DM deletes Alice's messages that
/// don't fit what it keeps and leaves Bob's; the next run, after the newest
/// the first read, looks only at what came since.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn solo_media_and_solo_testo_delete_what_a_chat_does_not_keep() {
    use backcord_discord::{purge_kind::Keep, service::Purged};
    use std::sync::atomic::AtomicBool;
    let Fixture {
        _fake,
        discord,
        snapshot,
        bob,
        ..
    } = Fixture::start("solo_media_and_solo_testo_delete_what_a_chat_does_not_keep").await;
    let dm_bob = snapshot
        .conversations
        .iter()
        .find(|dm| dm.name == "Bob")
        .unwrap()
        .id
        .clone();
    let say = async |words: &str, file: bool| {
        let nonce = backcord_discord::message::nonce();
        let files = if file {
            vec![backcord_discord::api::NewFile {
                name: "a.png".into(),
                data: b"a".to_vec().into(),
                description: None,
            }]
        } else {
            vec![]
        };
        discord
            .send(PRIVATE, &dm_bob, words, sending(&nonce, None), files)
            .await
            .unwrap()
            .id
    };
    let history = async || {
        discord
            .history(PRIVATE, &dm_bob, Span::Latest)
            .await
            .unwrap()
            .messages
    };
    let words = say("only words", false).await;
    let picture = say("look at this", true).await;
    let stop = AtomicBool::new(false);
    let ignore = |_: Purged| {};

    // Solo media's first run reads the whole DM: Alice's words go, her
    // picture with words stays, and so does all of Bob's.
    let ran = discord
        .purge_kind(&dm_bob, Keep::Media, None, false, &stop, &ignore)
        .await
        .unwrap();
    assert!(ran.whole);
    assert!(ran.done.deleted >= 1, "{ran:?}");
    let left = history().await;
    assert!(left.iter().all(|message| message.id != words));
    assert!(left.iter().any(|message| message.id == picture));
    assert!(left.iter().any(|message| message.author_id == bob));
    let newest = ran.newest.clone().expect("the newest read");

    // Solo testo after it: only the picture sent since goes.
    let later_picture = say("", true).await;
    let later_words = say("more words", false).await;
    let ran = discord
        .purge_kind(&dm_bob, Keep::Text, Some(&newest), false, &stop, &ignore)
        .await
        .unwrap();
    assert!(ran.whole);
    assert_eq!(ran.done.deleted, 1, "{ran:?}");
    assert_eq!(ran.newest.as_deref(), Some(later_words.as_str()));
    let left = history().await;
    assert!(left.iter().all(|message| message.id != later_picture));
    assert!(left.iter().any(|message| message.id == later_words));
    assert!(left.iter().any(|message| message.id == picture));

    // Nothing new: nothing to read, nothing deleted.
    let ran = discord
        .purge_kind(
            &dm_bob,
            Keep::Text,
            Some(&later_words),
            false,
            &stop,
            &ignore,
        )
        .await
        .unwrap();
    assert_eq!(ran.done, Purged::default());
    assert!(ran.whole);
}

/// Henchmen's "react with all": an account adds every reaction a message
/// has, one after another, then takes them back; a channel it can't see
/// does nothing.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn a_henchman_reacts_with_every_reaction_and_takes_them_back() {
    let Fixture {
        _fake,
        discord,
        guild,
        general,
        ..
    } = Fixture::start("a_henchman_reacts_with_every_reaction_and_takes_them_back").await;
    let token = client::TEST_TOKEN.to_owned();
    let nonce = backcord_discord::message::nonce();
    let sent = discord
        .send(
            &guild,
            &general,
            "react to me",
            sending(&nonce, None),
            vec![],
        )
        .await
        .unwrap();
    let emojis = vec!["🎉".to_owned(), "👍".to_owned()];
    let reacted =
        backcord_discord::hench_react::react_all("alt", &token, &general, &sent.id, &emojis, true)
            .await
            .unwrap()
            .expect("it sees #general");
    assert_eq!(reacted.done, 2);
    let mine = |emoji: &str| {
        let (discord, guild, general, id) = (
            discord.clone(),
            guild.clone(),
            general.clone(),
            sent.id.clone(),
        );
        let emoji = emoji.to_owned();
        async move {
            discord
                .reactors(&guild, &general, &id, &emoji, None, 10)
                .await
                // A reaction no one has any more is gone: none react with it.
                .map_or(0, |reactors| reactors.len())
        }
    };
    assert_eq!(mine("🎉").await, 1);
    assert_eq!(mine("👍").await, 1);
    let taken =
        backcord_discord::hench_react::react_all("alt", &token, &general, &sent.id, &emojis, false)
            .await
            .unwrap()
            .expect("it sees #general");
    assert_eq!(taken.done, 2);
    assert_eq!(mine("🎉").await, 0);
    // A channel there isn't: nothing, and no error.
    let unseen =
        backcord_discord::hench_react::react_all("alt", &token, "1", &sent.id, &emojis, true)
            .await
            .unwrap();
    assert_eq!(unseen, None);
}

/// Delete my messages in servers: a count deletes nothing, and a run takes
/// only what the count's filter does, of this account alone.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn deletes_only_its_own_matching_messages_in_a_server() {
    use backcord_discord::{own_filter::OwnFilter, service::AnotherAccount};
    use std::sync::{Mutex, atomic::AtomicBool};
    let Fixture {
        _fake,
        discord,
        snapshot,
        guild,
        general,
        ..
    } = Fixture::start("deletes_only_its_own_matching_messages_in_a_server").await;
    let me = snapshot.user_id.clone().unwrap();
    let send = async |words: &str| {
        let nonce = backcord_discord::message::nonce();
        discord
            .send(&guild, &general, words, sending(&nonce, None), vec![])
            .await
            .unwrap();
        // Ids go by the millisecond.
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    let read = async || {
        discord
            .history(&guild, &general, Span::Latest)
            .await
            .unwrap()
            .messages
    };
    for words in ["zebra one", "zebra two", "zebra three"] {
        send(words).await;
    }
    let sent = read().await;
    let id = |words: &str| -> u64 {
        let message = sent.iter().find(|message| message.content == words);
        message.unwrap().id.parse().unwrap()
    };
    // The third is as one sent after the count.
    let filter = OwnFilter {
        max_id: id("zebra three"),
        words: vec!["zebra".into()],
        skip_pinned: true,
        ..OwnFilter::default()
    };
    let stop = AtomicBool::new(false);
    let count = discord
        .count_own(&guild, &me, &filter, &stop)
        .await
        .unwrap()
        .unwrap();
    assert_eq!((count.messages, count.incomplete), (2, false));
    // Where the count ended, by Discord's ids rather than a clock.
    assert_eq!(count.newest, Some(id("zebra two")));
    assert_eq!(read().await.len(), sent.len(), "a count deletes nothing");

    // Another account's run doesn't touch this one's messages.
    let error = discord
        .delete_own_matching(&guild, "1", &filter, &stop, &|_| {})
        .await
        .unwrap_err();
    assert!(error.is::<AnotherAccount>());
    assert_eq!(read().await.len(), sent.len());

    let counts = Mutex::new(vec![]);
    let done = discord
        .delete_own_matching(&guild, &me, &filter, &stop, &|deleted| {
            counts.lock().unwrap().push(deleted);
        })
        .await
        .unwrap();
    assert_eq!((done.deleted, done.refused, done.gone), (2, 0, 0));
    assert_eq!(*counts.lock().unwrap(), [1, 2]);
    let left = read().await;
    let zebras: Vec<_> = left
        .iter()
        .filter(|message| message.content.starts_with("zebra"))
        .map(|message| message.content.as_str())
        .collect();
    assert_eq!(zebras, ["zebra three"]);
    // Everything else that showed still does.
    assert!(
        sent.iter()
            .filter(|message| !message.content.starts_with("zebra"))
            .all(|message| left.iter().any(|kept| kept.id == message.id))
    );
}

/// A message someone else deleted first is gone, but not deleted by a purge.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn a_purge_does_not_count_what_was_gone_already() {
    use backcord_discord::service::Purged;
    use std::sync::{Mutex, atomic::AtomicBool};
    let Fixture {
        _fake,
        discord,
        general,
        ..
    } = Fixture::start("a_purge_does_not_count_what_was_gone_already").await;
    let gone = "1400000000000000999";
    let heard = Mutex::new(vec![]);
    let done = discord
        .delete_listed_messages(
            &[(general.clone(), gone.to_owned())],
            Duration::ZERO,
            &AtomicBool::new(false),
            &|_, id, went| heard.lock().unwrap().push((id.to_owned(), went)),
        )
        .await
        .unwrap();
    assert_eq!(done, Purged::default());
    assert_eq!(*heard.lock().unwrap(), [(gone.to_owned(), true)]);
    // Deleting one alone still takes it as done.
    discord.delete(&general, gone).await.unwrap();
}
