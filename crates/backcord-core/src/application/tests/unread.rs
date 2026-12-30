//! Unread messages: the new divider, what marks a channel read, and highlighted replies.

use super::*;

#[cfg(feature = "discord")]
fn unread_channel(unread: bool, last_read: u64) -> Event {
    use backcord_discord::{
        ready::{Channel, Server},
        service::{Snapshot, Status},
    };
    discord_event(Snapshot {
        status: Status::Online,
        servers: vec![marked(
            Server {
                id: "10".into(),
                name: "Test".into(),
                text_channels: vec![
                    Channel {
                        id: "21".into(),
                        name: "general".into(),
                        ..Default::default()
                    },
                    Channel {
                        id: "22".into(),
                        name: "news".into(),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
            &[(
                "21",
                ChannelMarks {
                    unread,
                    last_read,
                    ..Default::default()
                },
            )],
        )],
        ..Default::default()
    })
}

/// Channel Peek reads a channel and touches nothing: it isn't opened, it stays
/// unread, and only its messages are asked for, once while they're fresh.
#[test]
#[cfg(feature = "discord")]
fn peeking_a_channel_opens_nothing_and_marks_nothing_read() {
    let mut app = connected();
    app.apply(unread_channel(true, 5));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom("discord:10:22".into()));
    let room = "discord:10:21";
    let place = |app: &Application| {
        let marks = app
            .state
            .room(room)
            .map(|room| (room.unread, room.mentions, room.last_read.clone()));
        (app.state.selected.clone(), marks)
    };
    let before = place(&app);
    let look = || Action::Peek(Some(room.into()));
    assert!(matches!(
        app.dispatch(look()).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Peek { room }))] if room == "discord:10:21"
    ));
    assert!(app.dispatch(look()).is_empty(), "on its way");
    let message = chat::InboxMessage {
        id: "9".into(),
        ..Default::default()
    };
    // Another room's answer, late, is left.
    app.apply(Event::Peeked {
        room: "discord:10:22".into(),
        result: Err("late".into()),
    });
    let came = |app: &Application| {
        app.state
            .peek
            .as_ref()
            .and_then(|peek| peek.messages.clone())
    };
    assert!(came(&app).is_none());
    let effects = app.apply(Event::Peeked {
        room: room.into(),
        result: Ok(vec![message.clone()]),
    });
    assert!(effects.is_empty(), "nothing told Discord");
    assert_eq!(came(&app), Some(Ok(vec![message])));
    assert!(app.dispatch(Action::Peek(None)).is_empty());
    assert!(app.state.peek.as_ref().is_some_and(|peek| !peek.shown));
    assert!(app.dispatch(look()).is_empty(), "looked at a moment ago");
    assert!(app.state.peek.as_ref().is_some_and(|peek| peek.shown));
    assert_eq!(place(&app), before);
    // One that isn't listed is never asked for.
    let nowhere = Action::Peek(Some("discord:10:99".into()));
    assert!(app.dispatch(nowhere).is_empty() && app.state.peek.is_none());
}

/// The inbox's Mentions asks with its filters: without all servers, only
/// the open channel's server's; marked read, a mention leaves the list and
/// Discord's.
#[test]
#[cfg(feature = "discord")]
fn the_inbox_mentions_ask_with_their_filters_and_mark_one_read() {
    let mut app = connected();
    app.apply(unread_channel(false, 0));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom("discord:10:21".into()));
    let asked = |effects: Vec<Effect>| {
        effects.into_iter().find_map(|effect| match effect {
            Effect::Backend(Command::Discord(DiscordCommand::Inbox {
                mentions: true,
                filter,
                ..
            })) => Some(filter),
            _ => None,
        })
    };
    let all = asked(app.dispatch(Action::LoadInbox {
        mentions: true,
        everyone: true,
        roles: true,
        all_servers: true,
    }));
    assert_eq!(all, Some(chat::MentionFilter::default()));
    let here = asked(app.dispatch(Action::LoadInbox {
        mentions: true,
        everyone: false,
        roles: true,
        all_servers: false,
    }))
    .expect("asked");
    assert_eq!(here.server.as_deref(), Some("10"));
    assert!(!here.everyone && here.roles);
    // An answer for other filters is late, and left.
    app.apply(Event::Inbox {
        mentions: true,
        filter: chat::MentionFilter::default(),
        result: Ok(vec![chat::InboxMessage::default()]),
    });
    assert!(app.state.inbox.messages.is_empty());
    let found = |id: &str| chat::InboxMessage {
        id: id.into(),
        ..Default::default()
    };
    app.apply(Event::Inbox {
        mentions: true,
        filter: here,
        result: Ok(vec![found("9"), found("8")]),
    });
    assert_eq!(app.state.inbox.messages.len(), 2);
    let effects = app.dispatch(Action::MarkMentionRead("9".into()));
    assert_eq!(app.state.inbox.messages, vec![found("8")]);
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::DeleteRecentMention { message }))
            if message == "9"
    )));
}

/// The inbox's Unreads show each chat as it answers, those read since go,
/// and leaving them asks about no more. Each tab keeps its list while the
/// other shows, until its answer; signing out lets go of both.
#[test]
#[cfg(feature = "discord")]
fn the_inbox_shows_each_unread_chat_as_it_answers_and_stops_once_left() {
    let room = "discord:10:21";
    let mut app = connected();
    app.apply(unread_channel(true, 5));
    let load = |app: &mut Application, mentions: bool| {
        let effects = app.dispatch(Action::LoadInbox {
            mentions,
            everyone: true,
            roles: true,
            all_servers: true,
        });
        effects
            .into_iter()
            .find_map(|effect| match effect {
                Effect::Backend(Command::Discord(DiscordCommand::Inbox {
                    wanted, rooms, ..
                })) => Some((wanted, rooms)),
                _ => None,
            })
            .expect("asked")
    };
    let said = |id: &str| chat::InboxMessage {
        id: id.into(),
        room: room.into(),
        ..Default::default()
    };
    let came = |id: &str| Event::InboxRoom {
        room: room.into(),
        messages: vec![said(id)],
    };
    let (first, rooms) = load(&mut app, false);
    assert_eq!(rooms, [(room.to_owned(), Some("d:5".to_owned()))]);
    assert!(first.still());
    app.apply(came("7"));
    assert_eq!(app.state.inbox.messages, [said("7")]);
    assert!(app.state.inbox.loading, "the rest is on its way");
    // The same chat again takes its own place.
    app.apply(came("8"));
    assert_eq!(app.state.inbox.messages, [said("8")]);

    // Mentions: the Unreads are asked about no more, and none show there.
    let (mentions, _) = load(&mut app, true);
    assert!(!first.still() && mentions.still());
    assert!(app.state.inbox.messages.is_empty());
    app.apply(came("9"));
    assert!(app.state.inbox.messages.is_empty(), "late");
    app.apply(Event::Inbox {
        mentions: true,
        filter: chat::MentionFilter::default(),
        result: Ok(vec![said("3")]),
    });

    // Back: what came shows at once, then the mentions do.
    let (again, _) = load(&mut app, false);
    assert_eq!(app.state.inbox.messages, [said("8")]);
    app.dispatch(Action::LeaveUnreads);
    assert!(!again.still() && !app.state.inbox.loading);
    app.apply(came("9"));
    assert_eq!(app.state.inbox.messages, [said("8")], "nobody waits");
    let (mentions, _) = load(&mut app, true);
    assert_eq!(app.state.inbox.messages, [said("3")]);
    app.dispatch(Action::LeaveUnreads);
    assert!(mentions.still(), "the Mentions aren't the Unreads");
    // Discord refused: it says so.
    app.apply(Event::Inbox {
        mentions: true,
        filter: chat::MentionFilter::default(),
        result: Err("busy".into()),
    });
    assert_eq!(app.state.inbox.error.as_deref(), Some("busy"));

    // Read up to 8 meanwhile, the kept one isn't unread.
    app.apply(unread_channel(true, 8));
    load(&mut app, false);
    assert!(app.state.inbox.messages.is_empty());

    app.apply(came("9"));
    load(&mut app, true);
    app.forget_put_aside();
    load(&mut app, false);
    assert!(app.state.inbox.messages.is_empty(), "let go of");
}

/// Bob's Discord messages with these snowflakes, and Alice's where `own`.
#[cfg(feature = "discord")]
fn discord_messages(ids: impl IntoIterator<Item = u64>, own: &[u64]) -> Vec<ChatMessage> {
    ids.into_iter()
        .map(|id| message(&format!("d:{id}"), own.contains(&id)))
        .collect()
}

/// What comes is new only once the channel's newest page came, each time it
/// opens.
#[test]
#[cfg(feature = "discord")]
fn a_channel_follows_its_newest_once_their_page_came() {
    let general = "discord:10:21";
    let mut app = connected();
    app.apply(unread_channel(false, 0));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom(general.into()));
    app.apply(window(general, chat::Direction::Kept, true));
    app.apply(Event::Timeline {
        room: general.into(),
        messages: timeline(discord_messages(95..=106, &[])),
    });
    assert!(app.state.room_ready && !app.state.follows_newest());
    app.apply(Event::HistoryLoaded {
        room: general.into(),
        direction: chat::Direction::Latest,
        history: chat::History::Failed,
    });
    assert!(!app.state.follows_newest(), "it didn't come");
    app.apply(window(general, chat::Direction::Latest, true));
    assert!(app.state.follows_newest());

    app.dispatch(Action::SelectRoom("discord:10:22".into()));
    assert!(!app.state.follows_newest(), "another opens");
    app.dispatch(Action::SelectRoom(general.into()));
    assert!(app.state.room_ready, "from memory");
    assert!(!app.state.follows_newest(), "opened again");
}

#[test]
#[cfg(feature = "discord")]
fn the_new_divider_waits_for_the_newest_page_when_kept_messages_show_first() {
    let general = "discord:10:21";
    let open = || {
        let mut app = connected();
        app.apply(unread_channel(true, 103));
        app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
        app.dispatch(Action::SelectRoom(general.into()));
        app.apply(window(general, chat::Direction::Kept, true));
        app.apply(Event::Timeline {
            room: general.into(),
            messages: timeline(discord_messages(95..=106, &[])),
        });
        app
    };
    let newest = |app: &mut Application, ids: std::ops::RangeInclusive<u64>| {
        app.apply(Event::Timeline {
            room: general.into(),
            messages: timeline(discord_messages(ids, &[])),
        })
    };
    // What was kept holds unread messages, and shows at once, but newer ones
    // may be missing: no divider yet, and the view at its end reads nothing.
    let mut app = open();
    assert_eq!(app.state.first_unread, None);
    assert_eq!(app.state.unread_jump, 0);
    assert!(app.dispatch(Action::Reading(true)).is_empty());
    assert!(newest(&mut app, 95..=130).is_empty());
    assert_eq!(app.state.first_unread, None, "nor as a timeline comes");

    // The newest page came: the view goes to the divider, reading nothing.
    assert!(
        app.apply(window(general, chat::Direction::Latest, true))
            .is_empty()
    );
    assert_eq!(app.state.first_unread.as_deref(), Some("d:104"));
    assert_eq!(app.state.unread_jump, 1);
    assert!(!app.state.reading && !app.state.caught_up);
    assert!(matches!(
        app.dispatch(Action::Reading(true)).as_slice(),
        [Effect::Backend(Command::MarkRead { room, .. })] if room == general
    ));

    // Without the newest page, it goes in from what's kept.
    let mut app = open();
    app.apply(Event::HistoryLoaded {
        room: general.into(),
        direction: chat::Direction::Latest,
        history: chat::History::Failed,
    });
    assert_eq!(app.state.first_unread.as_deref(), Some("d:104"));

    // A newest page that no longer reaches the last read message asks for the
    // messages around it, once.
    let mut app = open();
    let effects = newest(&mut app, 200..=249);
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Around { room, .. })] if room == general
    ));
    assert!(
        app.apply(window(general, chat::Direction::Latest, true))
            .is_empty()
    );
    assert_eq!(app.state.first_unread, None);
    app.apply(window(general, chat::Direction::Around, false));
    app.apply(Event::Timeline {
        room: general.into(),
        messages: timeline(discord_messages(90..=115, &[])),
    });
    assert_eq!(app.state.first_unread.as_deref(), Some("d:104"));
}

/// A jump into a channel whose kept messages don't reach the one asked for
/// said it was deleted, while the newest page was still on its way.
#[test]
#[cfg(feature = "discord")]
fn a_jump_waits_for_the_newest_page_when_kept_messages_lack_its_message() {
    let general = "discord:10:21";
    let show = |app: &mut Application, ids: std::ops::RangeInclusive<u64>| {
        app.apply(Event::Timeline {
            room: general.into(),
            messages: timeline(discord_messages(ids, &[])),
        })
    };
    let open = || {
        let mut app = connected();
        app.apply(unread_channel(false, 106));
        app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
        app.dispatch(Action::JumpInRoom {
            room: general.into(),
            item: "d:120".into(),
        });
        app.apply(window(general, chat::Direction::Kept, true));
        show(&mut app, 95..=106);
        assert!(app.state.notice.is_none(), "it may still come");
        assert!(app.state.jump.is_none());
        app
    };
    let jumped = |app: &Application| app.state.jump.as_ref().map(|(item, _)| item.clone());

    let mut app = open();
    show(&mut app, 95..=130);
    app.apply(window(general, chat::Direction::Latest, true));
    assert_eq!(jumped(&app).as_deref(), Some("d:120"));

    // A newest page past it asks for the messages around it.
    let mut app = open();
    show(&mut app, 200..=249);
    let effects = app.apply(window(general, chat::Direction::Latest, true));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Around { room, item })] if room == general && item == "d:120"
    ));
    app.apply(window(general, chat::Direction::Around, false));
    show(&mut app, 110..=130);
    assert_eq!(jumped(&app).as_deref(), Some("d:120"));
    assert!(app.state.detached && app.state.notice.is_none());
}

/// An unread channel opened by a jump asked for the messages around the last
/// read one too, whose answer from what was kept ended the jump: its window
/// then showed as if it were the newest messages.
#[test]
#[cfg(feature = "discord")]
fn a_jump_into_an_unread_channel_asks_only_for_its_own_message() {
    let general = "discord:10:21";
    let mut app = connected();
    app.apply(unread_channel(true, 103));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    let effects = app.dispatch(Action::JumpInRoom {
        room: general.into(),
        item: "d:50".into(),
    });
    let around: Vec<&str> = effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Backend(Command::Around { item, .. }) => Some(item.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(around, ["d:50"]);
    // Opened again, the channel says what it kept before the window comes.
    app.apply(window(general, chat::Direction::Kept, true));
    app.apply(Event::Timeline {
        room: general.into(),
        messages: timeline(discord_messages(95..=106, &[])),
    });
    app.apply(window(general, chat::Direction::Around, false));
    app.apply(Event::Timeline {
        room: general.into(),
        messages: timeline(discord_messages(40..=60, &[])),
    });
    assert!(app.state.notice.is_none());
    assert!(app.state.detached, "Jump to present is offered");
    assert_eq!(
        app.state.jump.as_ref().map(|(item, _)| item.as_str()),
        Some("d:50")
    );
}

#[test]
#[cfg(feature = "discord")]
fn mark_as_read_on_the_unread_banner_reads_the_channel_and_takes_the_banner_away() {
    let general = "discord:10:21";
    let mut app = connected();
    app.apply(unread_channel(true, 103));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom(general.into()));
    app.apply(window(general, chat::Direction::Around, true));
    app.apply(Event::Timeline {
        room: general.into(),
        messages: timeline(discord_messages(95..=110, &[104])),
    });
    assert!(!app.state.caught_up, "the banner shows");
    assert!(matches!(
        app.dispatch(Action::MarkRead(general.into())).as_slice(),
        [Effect::Backend(Command::MarkRead { room, .. })] if room == general
    ));
    assert!(app.state.caught_up, "the banner went");
    assert_eq!(
        app.state.first_unread.as_deref(),
        Some("d:105"),
        "the divider stays"
    );
}

#[test]
#[cfg(feature = "discord")]
fn the_new_divider_marks_the_first_unread_message_until_the_channel_is_left() {
    let general = "discord:10:21";
    let mut app = connected();
    app.apply(unread_channel(true, 103));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom(general.into()));
    // The backend answers the messages around the last read one from
    // what it kept, which reaches it.
    app.apply(window(general, chat::Direction::Around, true));
    assert_eq!(app.state.first_unread, None);
    // The view still at the end of what showed before reads nothing: the
    // divider isn't placed yet.
    assert!(app.dispatch(Action::Reading(true)).is_empty());
    let effects = app.apply(Event::Timeline {
        room: general.into(),
        messages: timeline(discord_messages(95..=110, &[104])),
    });
    assert!(
        effects.is_empty(),
        "the last read message is loaded, so no earlier history is, and \
         the view goes to the divider, not reading the channel yet"
    );
    // Alice's own message after the last read one isn't new to her.
    assert_eq!(app.state.first_unread.as_deref(), Some("d:105"));
    assert_eq!(app.state.unread_jump, 1, "shown once");
    assert!(!app.state.reading && !app.state.caught_up);
    assert!(
        !app.apply(unread_channel(true, 103))
            .iter()
            .any(|effect| matches!(effect, Effect::Backend(Command::MarkRead { .. }))),
        "news of the channel doesn't read it either"
    );

    // Read down to the newest message, the channel is read, and the bar
    // back to the divider goes.
    app.dispatch(Action::Reading(false));
    assert!(matches!(
        app.dispatch(Action::Reading(true)).as_slice(),
        [Effect::Backend(Command::MarkRead { room, .. })] if room == general
    ));
    assert!(app.state.caught_up);

    // Reading the channel and newer messages leave the divider where it is.
    app.apply(unread_channel(false, 110));
    app.apply(Event::Timeline {
        room: general.into(),
        messages: timeline(discord_messages(95..=111, &[104])),
    });
    assert_eq!(app.state.first_unread.as_deref(), Some("d:105"));
    assert_eq!(app.state.unread_jump, 1);
    assert!(app.dispatch(Action::JumpToUnread).is_empty());
    assert_eq!(app.state.unread_jump, 2);
    assert_eq!(app.state.jump, None, "the jump doesn't highlight");

    // Its message deleted, the divider goes above the next one.
    let mut fewer = discord_messages(95..=111, &[104]);
    fewer.retain(|message| message.item != "d:105");
    app.apply(Event::Timeline {
        room: general.into(),
        messages: timeline(fewer),
    });
    assert_eq!(app.state.first_unread.as_deref(), Some("d:106"));
    assert_eq!(app.state.unread_jump, 2, "the view doesn't go to it");

    // Left and read, the channel has no divider when it opens again.
    app.dispatch(Action::SelectRoom("discord:10:22".into()));
    assert_eq!(app.state.first_unread, None);
    assert!(!app.state.caught_up);
    app.dispatch(Action::SelectRoom(general.into()));
    // The backend answers the messages around the last read one from
    // what it kept, which reaches it.
    app.apply(window(general, chat::Direction::Around, true));
    app.apply(Event::Timeline {
        room: general.into(),
        messages: timeline(discord_messages(95..=111, &[104])),
    });
    assert_eq!(app.state.first_unread, None);
    assert!(app.dispatch(Action::JumpToUnread).is_empty());
    assert_eq!(app.state.unread_jump, 2);
}

/// The divider's message deleted, it goes above the next one of somebody
/// else's, and waits where it was while only what's on one side shows.
#[test]
#[cfg(feature = "discord")]
fn the_new_divider_skips_ones_own_and_waits_for_both_sides() {
    let general = "discord:10:21";
    let mut app = connected();
    app.apply(unread_channel(true, 103));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom(general.into()));
    app.apply(window(general, chat::Direction::Around, true));
    let show = |app: &mut Application, ids: std::ops::RangeInclusive<u64>, gone: &[&str]| {
        let mut messages = discord_messages(ids, &[105]);
        messages.retain(|message| !gone.contains(&message.item.as_str()));
        app.apply(Event::Timeline {
            room: general.into(),
            messages: timeline(messages),
        });
        app.state.first_unread.clone()
    };
    assert_eq!(show(&mut app, 95..=110, &[]).as_deref(), Some("d:104"));
    assert_eq!(
        show(&mut app, 95..=110, &["d:104"]).as_deref(),
        Some("d:106"),
        "not above her own"
    );
    assert_eq!(show(&mut app, 107..=110, &[]).as_deref(), Some("d:106"));
    assert_eq!(show(&mut app, 95..=105, &[]).as_deref(), Some("d:106"));
    assert_eq!(
        show(&mut app, 95..=110, &["d:106"]).as_deref(),
        Some("d:107")
    );
}

/// A channel marked unread stayed so after sending in it, or marking it
/// read by hand.
#[test]
#[cfg(feature = "discord")]
fn sending_in_or_reading_a_channel_marked_unread_lets_go_of_it() {
    let general = "discord:10:11";
    let mut app = discord_server();
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom(general.into()));
    app.apply(Event::Timeline {
        room: general.into(),
        messages: timeline(discord_messages(1..=3, &[])),
    });
    app.held_unread = Some(general.into());
    app.dispatch(Action::SetDraft("  ".into()));
    assert!(app.dispatch(Action::Send).is_empty());
    assert!(app.held_unread.is_some(), "nothing was sent");
    app.dispatch(Action::SetDraft("Hi".into()));
    assert!(!app.dispatch(Action::Send).is_empty());
    assert_eq!(app.held_unread, None);

    for read in [
        Action::MarkRead("discord:10:21".into()),
        Action::MarkRead("discord:10".into()),
        Action::MarkAllRead,
    ] {
        let mut app = connected();
        app.apply(unread_channel(true, 103));
        app.held_unread = Some("discord:10:21".into());
        assert!(app.dispatch(read).iter().any(|effect| matches!(
            effect,
            Effect::Backend(Command::MarkRead { room, .. }) if room == "discord:10:21"
        )));
        assert_eq!(app.held_unread, None);
    }
}

/// Mark All as Read leaves message requests as they are: only opening one
/// reads it.
#[test]
fn marking_everything_read_leaves_the_message_requests() {
    let reads_the_dm = |request: bool| {
        let mut app = connected();
        for room in &mut app.state.rooms {
            if room.id == "dm" {
                let room = Arc::make_mut(room);
                room.unread = 1;
                room.request = request;
            }
        }
        app.dispatch(Action::MarkAllRead).iter().any(|effect| {
            matches!(effect, Effect::Backend(Command::MarkRead { room, .. }) if room == "dm")
        })
    };
    assert!(reads_the_dm(false));
    assert!(!reads_the_dm(true));
}

/// A category's Mark as read takes in the threads under its channels, and
/// is offered for one of those alone.
#[test]
#[cfg(feature = "discord")]
fn marking_a_category_read_reads_its_channels_threads() {
    use backcord_discord::ready::{Channel, Thread};
    let (category, thread) = ("discord:10:4", "discord:10:30");
    let mut app = discord_server();
    change_server(&mut app, |server| {
        server.threads.push(Channel {
            id: "30".into(),
            name: "Plans".into(),
            parent: Some("11".into()),
            thread: Some(Box::new(Thread {
                joined: true,
                ..Default::default()
            })),
            ..Default::default()
        });
    });
    // Only the thread has something to read.
    change_marks(&mut app, |server, marks| {
        for channel in &mut marks.channels {
            channel.unread = false;
            channel.mentions = 0;
        }
        let marks = marks.channel_mut(server, "30").expect("the thread");
        marks.unread = true;
        marks.mentions = 1;
        marks.opened = true;
    });
    assert!(app.state.rooms.iter().any(|room| room.id == thread));
    assert!(app.menu_choices(category).contains(&MenuChoice::MarkRead));
    let read: Vec<String> = app
        .dispatch(Action::MarkRead(category.into()))
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::Backend(Command::MarkRead { room, .. }) => Some(room),
            _ => None,
        })
        .collect();
    assert_eq!(read, [thread]);
}

/// What comes in a forum or a thread beside while the window is behind
/// another isn't read: nobody saw it.
#[test]
#[cfg(feature = "discord")]
fn a_forum_and_a_thread_beside_read_only_with_the_window_in_front() {
    let reads = |effects: &[Effect], id: &str| {
        effects.iter().any(
            |effect| matches!(effect, Effect::Backend(Command::MarkRead { room, .. }) if room == id),
        )
    };
    let mut app = connected();
    app.apply(unread_channel(true, 103));
    let forum = "discord:10:21";
    app.state.selected = Some(forum.into());
    app.state.room_ready = true;
    for room in &mut app.state.rooms {
        if room.id == forum {
            Arc::make_mut(room).forum = true;
        }
    }
    app.window_focused(false);
    assert!(!reads(&app.mark_discord_read(), forum));
    app.window_focused(true);
    assert!(reads(&app.mark_discord_read(), forum));

    // The other channel stands in for a thread: only its room matters.
    let thread = "discord:10:22";
    for room in &mut app.state.rooms {
        if room.id == thread {
            Arc::make_mut(room).unread = 1;
        }
    }
    app.show_aside(thread.into());
    app.window_focused(false);
    let messages = timeline(discord_messages(1..=3, &[]));
    assert!(!reads(&app.aside_timeline(messages), thread));
    assert!(reads(&app.dispatch(Action::WindowFocused(true)), thread));
}

/// A muted channel shows no unread mark, yet reading it tells Discord:
/// unmuted, what was read came back as unread.
#[test]
#[cfg(feature = "discord")]
fn a_muted_channel_reads_as_its_new_messages_do() {
    let general = "discord:10:21";
    let mut app = connected();
    app.apply(unread_channel(false, 103));
    app.state.selected = Some(general.into());
    app.state.room_ready = true;
    app.state.reading = true;
    let set = |app: &mut Application, muted: bool, forum: bool| {
        for room in &mut app.state.rooms {
            if room.id == general {
                let room = Arc::make_mut(room);
                room.muted = muted;
                room.behind = muted;
                room.forum = forum;
            }
        }
    };
    let reads = |app: &Application| {
        matches!(
            app.mark_discord_read().as_slice(),
            [Effect::Backend(Command::MarkRead { room, .. })] if room == general
        )
    };
    assert!(!reads(&app), "nothing to read");
    set(&mut app, true, false);
    assert!(reads(&app));
    app.held_unread = Some(general.into());
    assert!(!reads(&app), "marked unread by hand");
    app.held_unread = None;
    // A muted forum reads on showing it.
    app.state.reading = false;
    assert!(!reads(&app));
    set(&mut app, true, true);
    app.window_focused(true);
    assert!(reads(&app));
    // Its menu and its notification mark it read as well.
    assert!(
        app.state
            .menu_choices(general)
            .contains(&MenuChoice::MarkRead)
    );
    assert!(matches!(
        app.dispatch(Action::MarkRead(general.into())).as_slice(),
        [Effect::Backend(Command::MarkRead { room, .. })] if room == general
    ));
    set(&mut app, false, false);
    assert!(
        !app.state
            .menu_choices(general)
            .contains(&MenuChoice::MarkRead)
    );
    assert!(app.dispatch(Action::MarkRead(general.into())).is_empty());
}

#[test]
#[cfg(feature = "discord")]
fn mark_unread_reads_up_to_the_message_before_and_holds_until_the_channel_is_left() {
    let general = "discord:10:21";
    let mut app = connected();
    app.apply(unread_channel(false, 110));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom(general.into()));
    app.apply(window(general, chat::Direction::Latest, true));
    let mut messages = discord_messages(95..=110, &[104]);
    // One later message mentions Alice.
    messages[14].mentions_me = true;
    app.apply(Event::Timeline {
        room: general.into(),
        messages: timeline(messages),
    });
    app.dispatch(Action::Reading(true));
    assert!(app.marks_unread("d:107"));
    assert!(!app.marks_unread("d:999"), "not loaded");
    assert_eq!(
        app.state.message_link("d:107"),
        Some((
            "https://discord.com/channels/10/21/107".into(),
            "107".into()
        ))
    );
    // Reads stay in BACKCORD here, so this does too.
    assert!(matches!(
        app.dispatch(Action::MarkUnread("d:107".into())).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::MarkUnread {
            room,
            last: 106,
            mentions: 1,
            sync: false,
        }))] if room == general
    ));
    assert_eq!(app.state.first_unread.as_deref(), Some("d:107"));
    // Discord says it's unread, and the newest message in view doesn't
    // read it while it shows.
    let reads = |effects: &[Effect]| {
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::Backend(Command::MarkRead { .. })))
    };
    assert!(!reads(&app.apply(unread_channel(true, 106))));
    app.dispatch(Action::Reading(false));
    assert!(!reads(&app.dispatch(Action::Reading(true))));
    // Left, it reads again as it opens.
    app.dispatch(Action::SelectRoom("discord:10:22".into()));
    assert_eq!(app.held_unread, None);
}

#[test]
#[cfg(feature = "discord")]
fn a_channel_whose_new_messages_dont_show_reads_once_its_newest_came() {
    let general = "discord:10:21";
    let latest = |history| Event::HistoryLoaded {
        room: general.into(),
        direction: chat::Direction::Latest,
        history,
    };
    let reads = |effects: &[Effect]| {
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::Backend(Command::MarkRead { room, .. }) if room == general))
    };
    let mut app = connected();
    // Discord's newest message is 104, deleted, of a kind BACKCORD doesn't
    // show or hidden as blocked.
    app.apply(unread_channel(true, 103));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom(general.into()));
    // The backend answers the messages around the last read one from
    // what it kept, which reaches it.
    app.apply(window(general, chat::Direction::Around, true));
    app.dispatch(Action::Reading(true));
    // What was kept on disk shows first; newer messages may come with the
    // newest page.
    let effects = app.apply(Event::Timeline {
        room: general.into(),
        messages: timeline(discord_messages(95..=103, &[])),
    });
    assert!(!reads(&effects));
    assert!(!reads(&app.apply(latest(chat::History::Failed))));
    assert!(!reads(&app.dispatch(Action::Reading(true))));

    // The newest page came with nothing new: no divider, and the channel reads.
    app.apply(Event::Timeline {
        room: general.into(),
        messages: timeline(discord_messages(95..=103, &[])),
    });
    let effects = app.apply(latest(chat::History::Loaded {
        start: false,
        present: true,
    }));
    assert!(reads(&effects));
    assert_eq!(app.state.first_unread, None);
    assert!(app.state.caught_up);

    // When it brings new messages, the divider goes above them as before,
    // and the view goes there first.
    app.dispatch(Action::SelectRoom("discord:10:22".into()));
    app.apply(unread_channel(true, 103));
    app.dispatch(Action::SelectRoom(general.into()));
    // The backend answers the messages around the last read one from
    // what it kept, which reaches it.
    app.apply(window(general, chat::Direction::Around, true));
    app.dispatch(Action::Reading(true));
    app.apply(Event::Timeline {
        room: general.into(),
        messages: timeline(discord_messages(95..=106, &[])),
    });
    let effects = app.apply(latest(chat::History::Loaded {
        start: false,
        present: true,
    }));
    assert!(!reads(&effects));
    assert_eq!(app.state.first_unread.as_deref(), Some("d:104"));
}

#[test]
#[cfg(feature = "discord")]
fn opening_a_channel_shows_the_messages_around_its_last_read_one() {
    let general = "discord:10:21";
    let around = |effects: &[Effect]| {
        effects.iter().find_map(|effect| match effect {
            Effect::Backend(Command::Around { room, item }) if room == general => {
                Some(item.clone())
            }
            _ => None,
        })
    };
    let show = |app: &mut Application, ids: Vec<u64>| {
        app.apply(Event::Timeline {
            room: general.into(),
            messages: timeline(discord_messages(ids, &[])),
        })
    };
    let mut app = connected();
    app.apply(unread_channel(true, 50));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    let effects = app.dispatch(Action::SelectRoom(general.into()));
    let open = effects.iter().position(
        |effect| matches!(effect, Effect::Backend(Command::Open(room)) if room == general),
    );
    assert!(open.is_some(), "it opens");
    assert_eq!(
        around(&effects).as_deref(),
        Some("d:50"),
        "nothing shows yet, so the messages around the last read one load with the newest"
    );
    let effects = show(&mut app, (100..110).collect());
    assert!(around(&effects).is_none(), "asked once");
    assert_eq!(app.state.first_unread, None);
    // Until the window comes, timelines are of what showed before.
    assert!(around(&show(&mut app, (100..111).collect())).is_none());
    assert_eq!(app.state.first_unread, None);
    app.apply(window(general, chat::Direction::Around, false));
    // Messages 49 and 50 were deleted: the divider goes above the next one.
    let effects = show(&mut app, (40..48).chain(100..110).collect());
    assert!(around(&effects).is_none());
    assert_eq!(app.state.first_unread.as_deref(), Some("d:100"));
    assert_eq!(app.state.unread_jump, 1);
    assert!(app.state.detached);
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::Backend(Command::MarkRead { .. }))),
        "a window of older messages doesn't read the channel"
    );

    // Scrolled on to the present, the first unread message was let go;
    // the jump loads the messages around it again.
    app.apply(window(general, chat::Direction::Later, true));
    show(&mut app, (105..120).collect());
    assert_eq!(app.state.first_unread.as_deref(), Some("d:100"), "it stays");
    assert_eq!(
        around(&app.dispatch(Action::JumpToUnread)).as_deref(),
        Some("d:100")
    );
    app.apply(window(general, chat::Direction::Around, false));
    show(&mut app, (95..110).collect());
    assert_eq!(app.state.unread_jump, 2);
    assert_eq!(app.state.jump, None, "the jump doesn't highlight");

    // When even the messages around the last read one are all newer, the
    // divider goes above the oldest loaded.
    app.dispatch(Action::SelectRoom("discord:10:22".into()));
    app.apply(unread_channel(true, 1));
    assert!(around(&app.dispatch(Action::SelectRoom(general.into()))).is_some());
    show(&mut app, (1000..1010).collect());
    app.apply(window(general, chat::Direction::Around, false));
    assert!(around(&show(&mut app, (1000..1010).collect())).is_none());
    assert_eq!(app.state.first_unread.as_deref(), Some("d:1000"));
}

#[test]
fn a_matrix_room_divider_follows_its_read_receipt_once_loaded() {
    let mut app = connected();
    app.apply(Event::Rooms(RoomIndex {
        rooms: vec![
            preview_room("dm", "DM", true, 2),
            ChatRoom {
                unread: 2,
                last_read: Some("e:2".into()),
                ..preview_room("general", "general", false, 3)
            },
        ],
        servers: vec![ChatServer {
            id: "friends".into(),
            name: "Friends".into(),
            channels: vec!["general".into()],
            discord: false,
            muted: false,
            unavailable: false,
            icon: None,
            folder: None,
            hide_muted: false,
            community: false,
            pinned: Vec::new(),
            ..Default::default()
        }],
    }));
    app.dispatch(Action::Navigate(Navigation::Server("friends".into())));
    app.dispatch(Action::SelectRoom("general".into()));
    let messages = |items: &[&str]| items.iter().map(|item| message(item, false)).collect();
    // The receipt's message isn't loaded: Matrix can't tell where it is,
    // so no history loads for it.
    let effects = app.apply(Event::Timeline {
        room: "general".into(),
        messages: timeline(messages(&["e:3", "e:4"])),
    });
    assert!(effects.is_empty());
    assert_eq!(app.state.first_unread, None);
    app.apply(Event::Timeline {
        room: "general".into(),
        messages: timeline(messages(&["e:1", "e:2", "e:3", "e:4"])),
    });
    assert_eq!(app.state.first_unread.as_deref(), Some("e:3"));
    assert_eq!(app.state.unread_jump, 1);
}

/// Which of the selected room's or `aside`'s messages the timeline
/// highlights, by item.
fn highlighted(app: &Application, aside: bool) -> Vec<String> {
    let (messages, seen) = match (&app.state.aside, aside) {
        (Some(aside), true) => (&aside.messages, aside.seen.as_deref()),
        _ => (&app.state.messages, app.state.seen.as_deref()),
    };
    let first_new = chat::first_new(messages, seen);
    messages
        .iter()
        .enumerate()
        .filter(|(index, message)| message.highlighted(*index >= first_new))
        .map(|(_, message)| message.item.clone())
        .collect()
}

/// Bob's messages with these items, replying to Alice's where `replies`
/// says and mentioning her where `mentions` does.
fn calling(items: &[&str], replies: &[&str], mentions: &[&str]) -> Vec<Arc<ChatMessage>> {
    timeline(
        items
            .iter()
            .map(|item| ChatMessage {
                replies_to_me: replies.contains(item),
                mentions_me: mentions.contains(item),
                ..message(item, false)
            })
            .collect(),
    )
}

#[test]
#[cfg(feature = "discord")]
fn replies_to_this_account_are_highlighted_while_new_and_mentions_always() {
    let general = "discord:10:21";
    let replies = ["d:100", "d:106", "d:111"];
    let mentions = ["d:99"];
    let show = |app: &mut Application, last: &str| {
        let items: Vec<String> = (95..=last.parse().unwrap())
            .map(|id| format!("d:{id}"))
            .collect();
        let items: Vec<&str> = items.iter().map(String::as_str).collect();
        app.apply(Event::Timeline {
            room: general.into(),
            messages: calling(&items, &replies, &mentions),
        });
    };
    let mut app = connected();
    app.apply(unread_channel(true, 103));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom(general.into()));
    // The backend answers the messages around the last read one from
    // what it kept, which reaches it.
    app.apply(window(general, chat::Direction::Around, true));
    show(&mut app, "110");
    assert_eq!(app.state.first_unread.as_deref(), Some("d:104"));
    // A reply from the "New" divider down is highlighted, an older one
    // isn't, and a mention is however old.
    assert_eq!(highlighted(&app, false), ["d:99", "d:106"]);
    // One arriving while the channel is open is new too, even once read.
    app.apply(unread_channel(false, 110));
    show(&mut app, "111");
    assert_eq!(highlighted(&app, false), ["d:99", "d:106", "d:111"]);

    // Opened again with nothing unread, only what comes after is new.
    app.dispatch(Action::SelectRoom("discord:10:22".into()));
    app.apply(unread_channel(false, 111));
    app.dispatch(Action::SelectRoom(general.into()));
    // The backend answers the messages around the last read one from
    // what it kept, which reaches it.
    app.apply(window(general, chat::Direction::Around, true));
    show(&mut app, "111");
    assert_eq!(app.state.first_unread, None);
    assert_eq!(highlighted(&app, false), ["d:99"]);
    let mut replies = replies.to_vec();
    replies.push("d:112");
    app.apply(Event::Timeline {
        room: general.into(),
        messages: calling(&["d:110", "d:111", "d:112"], &replies, &mentions),
    });
    assert_eq!(highlighted(&app, false), ["d:112"]);
}

#[test]
fn a_matrix_rooms_new_replies_follow_its_receipt_or_its_newest_message() {
    let mut app = connected();
    let rooms = |last_read: &str| {
        Event::Rooms(RoomIndex {
            rooms: vec![
                ChatRoom {
                    last_read: Some(last_read.into()),
                    ..preview_room("dm", "DM", true, 2)
                },
                preview_room("other", "Other", true, 2),
            ],
            servers: vec![],
        })
    };
    let show = |app: &mut Application, items: &[&str]| {
        app.apply(Event::Timeline {
            room: "dm".into(),
            messages: calling(items, &["e:1", "e:3", "e:5"], &[]),
        });
    };
    // Its receipt is on the second message: the third is new.
    app.apply(rooms("e:2"));
    app.dispatch(Action::SelectRoom("dm".into()));
    show(&mut app, &["e:1", "e:2", "e:3"]);
    assert_eq!(highlighted(&app, false), ["e:3"]);

    // A receipt the timeline doesn't have, as on an event it leaves out,
    // makes what's newest when it opens the last message seen.
    app.dispatch(Action::SelectRoom("other".into()));
    app.apply(rooms("e:0"));
    app.dispatch(Action::SelectRoom("dm".into()));
    show(&mut app, &["e:1", "e:2", "e:3"]);
    assert!(highlighted(&app, false).is_empty());
    show(&mut app, &["e:1", "e:2", "e:3", "e:4", "e:5"]);
    assert_eq!(highlighted(&app, false), ["e:5"]);
}

#[test]
#[cfg(feature = "discord")]
fn the_thread_beside_highlights_new_replies_from_its_own_read_point() {
    use backcord_discord::{
        ready::{Channel, Server, Thread},
        service::{Snapshot, Status},
    };
    let snapshot = |last_read: u64| {
        discord_event(Snapshot {
            status: Status::Online,
            servers: vec![marked(
                Server {
                    id: "10".into(),
                    name: "Test".into(),
                    text_channels: vec![Channel {
                        id: "21".into(),
                        name: "general".into(),
                        ..Default::default()
                    }],
                    threads: vec![Channel {
                        id: "30".into(),
                        name: "Plans".into(),
                        parent: Some("21".into()),
                        thread: Some(Box::new(Thread {
                            joined: true,
                            ..Default::default()
                        })),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
                &[(
                    "30",
                    ChannelMarks {
                        last_read,
                        ..Default::default()
                    },
                )],
            )],
            ..Default::default()
        })
    };
    let show = |app: &mut Application, items: &[&str]| {
        app.apply(Event::Timeline {
            room: "discord:10:30".into(),
            messages: calling(items, &["d:5", "d:7", "d:9"], &["d:4"]),
        });
    };
    let mut app = connected();
    app.apply(snapshot(6));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom("discord:10:21".into()));
    app.dispatch(Action::OpenAside("discord:10:30".into()));
    show(&mut app, &["d:4", "d:5", "d:6", "d:7"]);
    assert_eq!(highlighted(&app, true), ["d:4", "d:7"]);
    show(&mut app, &["d:4", "d:5", "d:6", "d:7", "d:8", "d:9"]);
    assert_eq!(highlighted(&app, true), ["d:4", "d:7", "d:9"]);

    // Never read, it has its newest message as its read point.
    app.dispatch(Action::CloseAside);
    app.apply(snapshot(0));
    app.dispatch(Action::OpenAside("discord:10:30".into()));
    show(&mut app, &["d:4", "d:5", "d:6", "d:7"]);
    assert_eq!(highlighted(&app, true), ["d:4"]);
    show(&mut app, &["d:4", "d:5", "d:6", "d:7", "d:8", "d:9"]);
    assert_eq!(highlighted(&app, true), ["d:4", "d:9"]);
}

#[test]
#[cfg(feature = "discord")]
fn bookmarks_are_fetched_as_discord_connects_and_change_at_once() {
    let general = "discord:10:21";
    let bookmarks = |effects: &[Effect]| {
        effects
            .iter()
            .filter(|effect| {
                matches!(
                    effect,
                    Effect::Backend(Command::Discord(DiscordCommand::Bookmarks))
                )
            })
            .count()
    };
    let mut app = connected();
    // Asked for once, as Discord connects.
    assert_eq!(bookmarks(&app.apply(unread_channel(false, 110))), 1);
    assert_eq!(bookmarks(&app.apply(unread_channel(false, 110))), 0);
    assert!(app.state.bookmarks.loading);
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom(general.into()));
    app.apply(window(general, chat::Direction::Latest, true));
    app.apply(Event::Timeline {
        room: general.into(),
        messages: timeline(discord_messages(100..=105, &[])),
    });
    app.apply(Event::Bookmarks(Ok(vec![chat::Bookmark {
        room: general.into(),
        item: "d:42".into(),
        saved_at: 1,
        due_at: None,
        message: None,
    }])));
    assert!(!app.state.bookmarks.loading);
    assert!(app.state.bookmarks_message("d:103"));
    assert!(!app.state.bookmarked("d:103"));

    // Bookmarked, it shows first at once.
    assert!(matches!(
        app.dispatch(Action::Bookmark { item: "d:103".into(), saved: true }).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Bookmark { room, item, saved: true, due_at: None }))]
            if room == general && item == "d:103"
    ));
    assert!(app.state.bookmarked("d:103"));
    assert_eq!(app.state.bookmarks.list[0].item, "d:103");
    assert_eq!(
        app.state.bookmarks.list[0]
            .message
            .as_ref()
            .map(|message| message.id.as_str()),
        Some("103")
    );
    // One whose message is gone is taken away by its room.
    assert!(matches!(
        app.dispatch(Action::Bookmark { item: "d:42".into(), saved: false }).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Bookmark { room, saved: false, .. }))]
            if room == general
    ));
    assert!(!app.state.bookmarked("d:42"));
    // Discord said no: it says so, and asks for them again.
    let effects = app.apply(Event::Bookmarked {
        item: "d:42".into(),
        saved: false,
        due_at: None,
        result: Err("no".into()),
    });
    assert_eq!(bookmarks(&effects), 1);
    assert!(app.state.notice.is_some());
}

#[test]
#[cfg(feature = "discord")]
fn private_bookmarks_kept_on_disk_join_those_listed() {
    let bookmark = |item: &str, saved_at| chat::Bookmark {
        room: "discord:10:21".into(),
        item: item.into(),
        saved_at,
        due_at: None,
        message: None,
    };
    // One saved before the disk was read stays, among those kept there.
    let mut bookmarks = Bookmarks::default();
    bookmarks.list.push(bookmark("d:3", 30));
    bookmarks.private.insert("d:3".into());
    bookmarks.take_private(vec![bookmark("d:1", 10), bookmark("d:3", 5)]);
    let items: Vec<(&str, u64)> = bookmarks
        .list
        .iter()
        .map(|kept| (kept.item.as_str(), kept.saved_at))
        .collect();
    assert_eq!(items, [("d:3", 30), ("d:1", 10)]);
    assert_eq!(bookmarks.private.len(), 2);
}

/// The main window and a chat window each showed, and wrote back, only what
/// they had read first.
#[test]
#[cfg(feature = "discord")]
fn private_bookmarks_follow_what_another_window_did() {
    let bookmark = |item: &str, saved_at| chat::Bookmark {
        room: "discord:10:21".into(),
        item: item.into(),
        saved_at,
        due_at: None,
        message: None,
    };
    let mut bookmarks = Bookmarks::default();
    bookmarks.follow_private(vec![bookmark("d:1", 10), bookmark("d:2", 20)]);
    // One whose write failed is only here yet.
    bookmarks.list.push(bookmark("d:3", 30));
    bookmarks.private.insert("d:3".into());
    // The other took away one and added another.
    bookmarks.follow_private(vec![bookmark("d:2", 20), bookmark("d:4", 40)]);
    let mut items: Vec<&str> = bookmarks
        .list
        .iter()
        .map(|kept| kept.item.as_str())
        .collect();
    items.sort_unstable();
    assert_eq!(items, ["d:2", "d:3", "d:4"]);
    assert_eq!(bookmarks.private.len(), 3);
    assert!(!bookmarks.private.contains("d:1"));
}

/// The bookmarks this computer keeps were read on the window's thread, which
/// waited for a file another program held.
#[test]
#[cfg(feature = "discord")]
fn kept_bookmarks_come_later_and_lose_nothing_done_meanwhile() {
    let general = "discord:10:21";
    let kept = |items: &[&str]| -> Vec<chat::Bookmark> {
        let one = |item: &&str| chat::Bookmark {
            room: general.into(),
            item: (*item).into(),
            saved_at: 1,
            due_at: None,
            message: None,
        };
        items.iter().map(one).collect()
    };
    let asked = |effect: &Effect| match effect {
        Effect::Backend(Command::Discord(
            DiscordCommand::KeptBookmarks(number) | DiscordCommand::KeptShelf(number),
        )) => *number,
        _ => panic!("no read of the disk"),
    };
    let mut app = discord_server();
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom(general.into()));
    app.apply(window(general, chat::Direction::Latest, true));
    app.apply(Event::Timeline {
        room: general.into(),
        messages: timeline(discord_messages(100..=105, &[])),
    });

    // Two reads: the first's answer, late, isn't taken.
    let first = asked(&app.ask_private_bookmarks());
    let second = asked(&app.ask_private_bookmarks());
    let came = |app: &mut Application, number, items: &[&str]| {
        app.apply(Event::KeptBookmarks {
            number,
            kept: Some(kept(items)),
        })
    };
    assert!(came(&mut app, first, &["d:7"]).is_empty());
    assert!(!app.state.bookmarked("d:7"));
    // One saved before the answer isn't in it: it stays, and the disk is read
    // again.
    crate::security::test_private_bookmarks(true);
    app.dispatch(Action::Bookmark {
        item: "d:103".into(),
        saved: true,
    });
    crate::security::test_private_bookmarks(false);
    let effects = came(&mut app, second, &["d:8"]);
    assert!(app.state.bookmarked("d:103"));
    assert_eq!(effects.len(), 1);
    came(&mut app, asked(&effects[0]), &["d:8", "d:103"]);
    assert!(app.state.bookmarked("d:103") && app.state.bookmarked("d:8"));
    // What couldn't be read leaves them.
    let number = asked(&app.ask_private_bookmarks());
    app.apply(Event::KeptBookmarks { number, kept: None });
    assert!(app.state.bookmarked("d:8"));

    // The folders the same.
    let folder = |name: &str| {
        Action::Shelf(ShelfInput::NewFolder {
            name: name.into(),
            item: None,
        })
    };
    app.dispatch(folder("Trips"));
    let trips = app.state.bookmarks.shelf.clone();
    let number = asked(&app.ask_shelf());
    app.dispatch(folder("Work"));
    let effects = app.apply(Event::KeptShelf {
        number,
        kept: Some(trips.clone()),
    });
    assert_eq!(app.state.bookmarks.shelf.folders, ["Trips", "Work"]);
    let number = asked(&effects[0]);
    app.apply(Event::KeptShelf {
        number,
        kept: Some(trips),
    });
    assert_eq!(app.state.bookmarks.shelf.folders, ["Trips"]);
}

/// Pin for Me and the bookmarks' folders: Discord hears of neither.
#[test]
#[cfg(feature = "discord")]
fn pins_for_me_and_bookmark_folders_stay_on_this_computer() {
    let general = "discord:10:11";
    let mut app = discord_server();
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom(general.into()));
    app.apply(window(general, chat::Direction::Latest, true));
    app.apply(Event::Timeline {
        room: general.into(),
        messages: timeline(discord_messages(100..=105, &[])),
    });
    let pin = |item: &str, pinned| {
        Action::Shelf(ShelfInput::Pin {
            item: item.into(),
            pinned,
        })
    };
    assert!(app.dispatch(pin("d:101", true)).is_empty());
    assert!(app.dispatch(pin("d:103", true)).is_empty());
    let pins = |app: &Application, room: &str| -> Vec<String> {
        let pins = app.state.pins_for_me(room);
        pins.iter().map(|pin| pin.item.clone()).collect()
    };
    assert_eq!(pins(&app, general).len(), 2);
    assert!(pins(&app, "discord:10:99").is_empty(), "each chat its own");
    // One whose message goes leaves the strip.
    app.apply(Event::Timeline {
        room: general.into(),
        messages: timeline(discord_messages([100, 102, 103, 104, 105], &[])),
    });
    assert_eq!(pins(&app, general), ["d:103"]);
    app.dispatch(pin("d:103", false));
    assert!(pins(&app, general).is_empty());

    let shelf = |input| Action::Shelf(input);
    app.dispatch(shelf(ShelfInput::NewFolder {
        name: "  Trips ".into(),
        item: Some("d:104".into()),
    }));
    // The same name again, however it's written, is the same folder.
    app.dispatch(shelf(ShelfInput::NewFolder {
        name: "trips".into(),
        item: Some("d:105".into()),
    }));
    let kept = &app.state.bookmarks.shelf;
    assert_eq!(kept.folders, ["Trips"]);
    assert_eq!(kept.folder_of("d:104"), Some("Trips"));
    assert_eq!(kept.folder_of("d:105"), Some("Trips"));
    app.dispatch(shelf(ShelfInput::Place {
        item: "d:105".into(),
        folder: None,
    }));
    assert_eq!(app.state.bookmarks.shelf.folder_of("d:105"), None);
    app.dispatch(shelf(ShelfInput::DeleteFolder("Trips".into())));
    let kept = &app.state.bookmarks.shelf;
    assert!(kept.folders.is_empty());
    assert_eq!(kept.folder_of("d:104"), None);
}

#[test]
#[cfg(feature = "discord")]
fn a_private_bookmark_stays_here_and_among_discords_bookmarks() {
    let general = "discord:10:21";
    let mut app = discord_server();
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom(general.into()));
    app.apply(window(general, chat::Direction::Latest, true));
    app.apply(Event::Timeline {
        room: general.into(),
        messages: timeline(discord_messages(100..=105, &[])),
    });
    app.apply(Event::Bookmarks(Ok(vec![])));
    crate::security::test_private_bookmarks(true);
    // Discord hears nothing of it.
    let effects = app.dispatch(Action::Bookmark {
        item: "d:103".into(),
        saved: true,
    });
    crate::security::test_private_bookmarks(false);
    assert!(effects.is_empty(), "{} effects", effects.len());
    assert!(app.state.bookmarked("d:103"));
    assert!(app.state.bookmarks.private.contains("d:103"));
    // Discord's list coming again keeps it, the newest first.
    app.apply(Event::Bookmarks(Ok(vec![chat::Bookmark {
        room: general.into(),
        item: "d:42".into(),
        saved_at: 1,
        due_at: None,
        message: None,
    }])));
    let items: Vec<&str> = app
        .state
        .bookmarks
        .list
        .iter()
        .map(|b| b.item.as_str())
        .collect();
    assert_eq!(items, ["d:103", "d:42"]);
    // The same message's bookmark on Discord, made and taken away elsewhere,
    // leaves it.
    app.apply(Event::SavedMessage {
        item: "d:103".into(),
        saved: None,
    });
    assert!(app.state.bookmarked("d:103"));
    // A reminder on it goes to Discord, and the private copy stays until
    // Discord has it: refused, it's the bookmark it was.
    let remind = |app: &mut Application| {
        app.dispatch(Action::Reminder(crate::application::ReminderAction::Set {
            item: "d:103".into(),
            choice: crate::application::ReminderChoice::OneHour,
        }))
    };
    let answer = |result| Event::Bookmarked {
        item: "d:103".into(),
        saved: true,
        due_at: Some(1),
        result,
    };
    assert_eq!(remind(&mut app).len(), 1);
    assert!(app.state.reminder("d:103").is_some());
    assert!(app.state.bookmarks.private.contains("d:103"));
    app.apply(answer(Err("no".into())));
    assert!(app.state.bookmarked("d:103"));
    assert!(app.state.bookmarks.private.contains("d:103"));
    remind(&mut app);
    app.apply(answer(Ok(())));
    assert!(app.state.reminder("d:103").is_some());
    assert!(app.state.bookmarks.private.is_empty(), "Discord's now");
    app.state.bookmarks.private.insert("d:103".into());
    app.state.bookmarks.list[0].due_at = None;
    // Taken away here too, with the switch off since.
    assert!(
        app.dispatch(Action::Bookmark {
            item: "d:103".into(),
            saved: false
        })
        .is_empty()
    );
    assert!(!app.state.bookmarked("d:103"));
    // Discord's own still goes to Discord.
    assert!(
        !app.dispatch(Action::Bookmark {
            item: "d:42".into(),
            saved: false
        })
        .is_empty()
    );
}

#[test]
#[cfg(feature = "discord")]
fn reminders_are_set_followed_and_told_of_when_due() {
    use crate::application::{ReminderAction, ReminderChoice};
    let general = "discord:10:21";
    let saved = |effects: &[Effect]| -> Vec<(String, bool, Option<u64>)> {
        effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Backend(Command::Discord(DiscordCommand::Bookmark {
                    item,
                    saved,
                    due_at,
                    ..
                })) => Some((item.clone(), *saved, *due_at)),
                _ => None,
            })
            .collect()
    };
    let mut app = connected();
    app.apply(unread_channel(false, 110));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom(general.into()));
    app.apply(window(general, chat::Direction::Latest, true));
    app.apply(Event::Timeline {
        room: general.into(),
        messages: timeline(discord_messages(100..=105, &[])),
    });
    let saved_one = |item: &str, due_at| chat::Bookmark {
        room: general.into(),
        item: item.into(),
        saved_at: 1,
        due_at,
        message: None,
    };
    // A reminder long overdue as BACKCORD starts isn't told of again.
    app.apply(Event::Bookmarks(Ok(vec![
        saved_one("d:42", None),
        saved_one("d:43", Some(5)),
    ])));
    assert!(app.state.bookmarked("d:42"));
    assert!(!app.state.bookmarked("d:43"));
    assert!(app.state.reminder("d:43").is_some());
    assert!(!app.state.reminders_ahead());

    // Remind Me: in an hour, at once here.
    let now = crate::clock::now_ms();
    let effects = app.dispatch(Action::Reminder(ReminderAction::Set {
        item: "d:103".into(),
        choice: ReminderChoice::OneHour,
    }));
    let sent = saved(&effects);
    assert_eq!(sent.len(), 1);
    assert_eq!((sent[0].0.as_str(), sent[0].1), ("d:103", true));
    let due = sent[0].2.expect("a reminder's time");
    assert!(due >= now + 3_600_000 && due < now + 3_700_000, "{due}");
    assert_eq!(
        app.state.reminder("d:103").and_then(|r| r.due_at),
        Some(due)
    );
    assert!(app.state.reminders_ahead());
    let reminders: Vec<&str> = app
        .state
        .saved_messages(true)
        .iter()
        .map(|r| r.item.as_str())
        .collect();
    assert_eq!(reminders, ["d:43", "d:103"]);
    assert_eq!(app.state.saved_messages(false).len(), 1);
    // A bookmark given a reminder becomes one, as Discord keeps one save.
    let effects = app.dispatch(Action::Reminder(ReminderAction::Set {
        item: "d:42".into(),
        choice: ReminderChoice::Tomorrow,
    }));
    assert_eq!(saved(&effects).len(), 1);
    assert!(!app.state.bookmarked("d:42"));
    assert_eq!(app.state.bookmarks.list.len(), 3);

    // Another device's: one made, one taken away.
    std::thread::sleep(std::time::Duration::from_millis(3));
    let soon = crate::clock::now_ms();
    app.apply(Event::SavedMessage {
        item: "d:104".into(),
        saved: Some(chat::Bookmark {
            message: Some(chat::InboxMessage {
                author: "Bob".into(),
                text: "the setlist".into(),
                ..Default::default()
            }),
            ..saved_one("d:104", Some(soon))
        }),
    });
    app.apply(Event::SavedMessage {
        item: "d:42".into(),
        saved: None,
    });
    assert!(app.state.reminder("d:42").is_none());
    assert!(app.state.reminder("d:104").is_some());

    // Come due, it's told of once.
    std::thread::sleep(std::time::Duration::from_millis(3));
    let told = app.dispatch(Action::Reminder(ReminderAction::Due));
    assert!(
        matches!(told.as_slice(), [Effect::Notify(alert)]
            if alert.title == "Reminder Due"
                && alert.body == "Bob: the setlist"
                && alert.room == general
                && alert.notice == Some(chat::OwnNotice::Reminder)),
        "{} effects",
        told.len()
    );
    assert!(
        app.dispatch(Action::Reminder(ReminderAction::Due))
            .is_empty()
    );

    // Snoozed, then Mark Complete.
    let effects = app.dispatch(Action::Reminder(ReminderAction::Set {
        item: "d:104".into(),
        choice: ReminderChoice::ThirtyMinutes,
    }));
    assert!(
        matches!(saved(&effects).as_slice(), [(item, true, Some(due))] if item == "d:104" && *due > soon)
    );
    assert_eq!(
        saved(&app.dispatch(Action::Reminder(ReminderAction::Complete("d:104".into())))),
        [("d:104".to_owned(), false, None)]
    );
    assert!(app.state.reminder("d:104").is_none());
    // A bookmark isn't a reminder to complete.
    app.dispatch(Action::Bookmark {
        item: "d:105".into(),
        saved: true,
    });
    assert!(
        saved(&app.dispatch(Action::Reminder(ReminderAction::Complete("d:105".into())))).is_empty()
    );

    // Custom...: a day and time of one's own, checked first.
    app.dispatch(Action::Reminder(ReminderAction::Custom("d:102".into())));
    assert!(app.state.bookmarks.custom.is_some());
    app.dispatch(Action::Reminder(ReminderAction::CustomDate(
        "someday".into(),
    )));
    assert!(
        app.dispatch(Action::Reminder(ReminderAction::CustomSet))
            .is_empty()
    );
    assert!(
        app.state
            .bookmarks
            .custom
            .as_ref()
            .is_some_and(|c| c.error.is_some())
    );
    app.dispatch(Action::Reminder(ReminderAction::CustomDate(
        "2001-01-01".into(),
    )));
    app.dispatch(Action::Reminder(ReminderAction::CustomTime("09:00".into())));
    assert!(
        app.dispatch(Action::Reminder(ReminderAction::CustomSet))
            .is_empty()
    );
    assert_eq!(
        app.state.bookmarks.custom.as_ref().and_then(|c| c.error),
        Some("Pick a time in the future.")
    );
    app.dispatch(Action::Reminder(ReminderAction::CustomDate(
        "2099-06-01".into(),
    )));
    let effects = app.dispatch(Action::Reminder(ReminderAction::CustomSet));
    assert!(matches!(saved(&effects).as_slice(), [(item, true, Some(_))] if item == "d:102"));
    assert!(app.state.bookmarks.custom.is_none());

    // Discord said no to a reminder: it says so, and asks for them again.
    app.apply(Event::Bookmarked {
        item: "d:102".into(),
        saved: true,
        due_at: Some(1),
        result: Err("no".into()),
    });
    assert_eq!(
        app.state.notice.as_deref(),
        Some("Couldn't set the reminder. Try again.")
    );
}

/// A reminder as Discord lists it, with a message that says `text`.
#[cfg(feature = "discord")]
fn reminder_of(item: &str, text: &str, due_at: u64) -> chat::Bookmark {
    chat::Bookmark {
        room: "discord:10:21".into(),
        item: item.into(),
        saved_at: 1,
        due_at: Some(due_at),
        message: Some(chat::InboxMessage {
            author: "Bob".into(),
            text: text.into(),
            ..Default::default()
        }),
    }
}

/// What the reminders told of by `effects` say.
#[cfg(feature = "discord")]
fn rung(effects: &[Effect]) -> Vec<&str> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Notify(alert) => Some(alert.body.as_str()),
            _ => None,
        })
        .collect()
}

/// A new session with Discord doesn't say which reminders the account's
/// other devices changed before it, so they're asked for again, once; a
/// resumed one does. One that fell due meanwhile rings once, and one
/// completed elsewhere doesn't.
#[test]
#[cfg(feature = "discord")]
fn bookmarks_are_fetched_again_with_each_new_session() {
    use backcord_discord::service::Status;
    let snapshot = |session: &str, status: Status| {
        let Event::Discord(snapshot) = unread_channel(false, 110) else {
            unreachable!("a snapshot");
        };
        let mut snapshot = Arc::unwrap_or_clone(snapshot);
        snapshot.session = Some(session.into());
        snapshot.status = status;
        discord_event(snapshot)
    };
    let asked = |effects: &[Effect]| {
        effects
            .iter()
            .filter(|effect| {
                matches!(
                    effect,
                    Effect::Backend(Command::Discord(DiscordCommand::Bookmarks))
                )
            })
            .count()
    };
    let gone = || Status::Offline("Reconnecting".into());
    let mut app = connected();
    assert_eq!(asked(&app.apply(snapshot("one", Status::Online))), 1);
    app.apply(Event::Bookmarks(Ok(vec![])));
    let now = crate::clock::now_ms();
    app.apply(Event::Bookmarks(Ok(vec![reminder_of(
        "d:103",
        "done on the phone",
        now + 75_000,
    )])));

    // Resumed, more than once: nothing to ask.
    for _ in 0..2 {
        assert_eq!(asked(&app.apply(snapshot("one", gone()))), 0);
        assert_eq!(asked(&app.apply(snapshot("one", Status::Online))), 0);
    }

    // It comes due as a new session's list is fetched: the list decides.
    app.apply(snapshot("one", gone()));
    assert!(rung(&app.reminders_due(now + 70_000)).is_empty());
    assert_eq!(asked(&app.apply(snapshot("two", Status::Online))), 1);
    assert_eq!(asked(&app.apply(snapshot("two", Status::Online))), 0);
    assert!(rung(&app.reminders_due(now + 80_000)).is_empty());
    app.apply(Event::Bookmarks(Ok(vec![reminder_of(
        "d:104",
        "made on the phone",
        now + 65_000,
    )])));
    assert!(app.state.reminders_ahead());
    assert_eq!(
        rung(&app.reminders_due(now + 90_000)),
        ["Bob: made on the phone"]
    );
    assert!(rung(&app.reminders_due(now + 100_000)).is_empty());
}

/// A long outage doesn't silence the reminders known: each rings on time,
/// once, and one made elsewhere meanwhile as the list comes. A list that
/// never comes holds them only a moment.
#[test]
#[cfg(feature = "discord")]
fn reminders_ring_on_time_while_discord_is_offline() {
    use backcord_discord::service::{Snapshot, Status};
    let mut app = connected();
    app.apply(unread_channel(false, 110));
    let now = crate::clock::now_ms();
    let known = reminder_of("d:103", "known", now + 60_000);
    let later = reminder_of("d:105", "later", now + 95_000);
    app.apply(Event::Bookmarks(Ok(vec![known.clone(), later.clone()])));
    app.apply(discord_event(Snapshot {
        status: Status::Offline("Reconnecting".into()),
        ..Default::default()
    }));
    assert!(rung(&app.reminders_due(now + 50_000)).is_empty());
    assert_eq!(rung(&app.reminders_due(now + 60_000)), ["Bob: known"]);
    assert!(rung(&app.reminders_due(now + 70_000)).is_empty());

    // Back, in a new session whose list is slow to come.
    let Event::Discord(snapshot) = unread_channel(false, 110) else {
        unreachable!("a snapshot");
    };
    let mut snapshot = Arc::unwrap_or_clone(snapshot);
    snapshot.session = Some("two".into());
    app.apply(discord_event(snapshot));
    assert!(app.state.bookmarks.loading);
    assert!(rung(&app.reminders_due(now + 90_000)).is_empty());
    assert!(rung(&app.reminders_due(now + 100_000)).is_empty());
    assert_eq!(rung(&app.reminders_due(now + 110_000)), ["Bob: later"]);
    let made = reminder_of("d:104", "made on the phone", now + 65_000);
    app.apply(Event::Bookmarks(Ok(vec![known, later, made])));
    assert_eq!(
        rung(&app.reminders_due(now + 120_000)),
        ["Bob: made on the phone"]
    );
    assert!(rung(&app.reminders_due(now + 130_000)).is_empty());
}

/// The window looks for a reminder only as it nears, and the wait after a
/// while without looks is over before it's due: it rings on time.
#[test]
#[cfg(feature = "discord")]
fn a_reminder_rings_on_time_after_no_looks_for_long() {
    let mut app = connected();
    app.apply(unread_channel(false, 110));
    let now = crate::clock::now_ms();
    let due = now + 3_600_000;
    let later = reminder_of("d:104", "later", due + 600_000);
    let first = reminder_of("d:103", "first", due);
    app.apply(Event::Bookmarks(Ok(vec![later, first])));
    assert_eq!(app.state.next_reminder(), Some(due), "the soonest");
    assert!(rung(&app.reminders_due(now + 1_000)).is_empty());
    let mut rang = None;
    for at in (now + 11_000..due + 60_000).step_by(10_000) {
        let next = app.state.next_reminder().expect("one ahead");
        if crate::application::reminder_near(next, at) && !rung(&app.reminders_due(at)).is_empty() {
            assert_eq!(rang.replace(at), None, "once");
        }
    }
    let rang = rang.expect("it rings");
    assert!((due..due + 10_000).contains(&rang), "on time");
    assert_eq!(app.state.next_reminder(), Some(due + 600_000));
}

/// With the clock put back, those due before what it had shown never rang,
/// nor did the window look for them. A small step back rings none twice.
#[test]
#[cfg(feature = "discord")]
fn a_clock_put_back_leaves_the_reminders_ringing() {
    let mut app = connected();
    app.apply(unread_channel(false, 110));
    let now = crate::clock::now_ms();
    let due = now + 60_000;
    app.apply(Event::Bookmarks(Ok(vec![reminder_of(
        "d:103", "soon", due,
    )])));
    assert!(rung(&app.reminders_due(now + 1_000)).is_empty());
    // Two hours ahead, the clock goes by it.
    let ahead = now + 7_200_000;
    assert!(rung(&app.reminders_due(ahead)).is_empty(), "a moment first");
    assert_eq!(rung(&app.reminders_due(ahead + 20_000)), ["Bob: soon"]);
    assert!(rung(&app.reminders_due(ahead + 10_000)).is_empty());
    assert_eq!(app.state.next_reminder_at(ahead + 10_000), None);
    // Set right, it's still to come.
    assert_eq!(app.state.next_reminder_at(now + 30_000), Some(due));
    assert!(rung(&app.reminders_due(now + 30_000)).is_empty());
    assert_eq!(rung(&app.reminders_due(due)), ["Bob: soon"]);
    assert!(rung(&app.reminders_due(due + 10_000)).is_empty(), "once");
}

/// As the computer wakes, the connection still looks alive: reminders wait
/// for what a resumed session brings.
#[test]
#[cfg(feature = "discord")]
fn reminders_wait_a_moment_after_the_computer_slept() {
    let mut app = connected();
    app.apply(unread_channel(false, 110));
    let now = crate::clock::now_ms();
    app.apply(Event::Bookmarks(Ok(vec![reminder_of(
        "d:103",
        "done on the phone",
        now + 600_000,
    )])));
    assert!(rung(&app.reminders_due(now + 1_000)).is_empty());
    let woke = now + 3_600_000;
    assert!(rung(&app.reminders_due(woke)).is_empty());
    app.apply(Event::SavedMessage {
        item: "d:103".into(),
        saved: None,
    });
    app.apply(Event::SavedMessage {
        item: "d:104".into(),
        saved: Some(reminder_of("d:104", "made on the phone", now + 900_000)),
    });
    assert!(rung(&app.reminders_due(woke + 10_000)).is_empty());
    assert_eq!(
        rung(&app.reminders_due(woke + 20_000)),
        ["Bob: made on the phone"]
    );
    assert!(rung(&app.reminders_due(woke + 30_000)).is_empty());
}

#[test]
fn reminder_times_are_discords() {
    use crate::application::ReminderChoice;
    use chrono::{Datelike, TimeZone, Timelike};
    let now = crate::clock::now_ms();
    assert_eq!(ReminderChoice::ThirtyMinutes.due(now), now + 1_800_000);
    assert_eq!(ReminderChoice::FourHours.due(now), now + 14_400_000);
    let local = |ms: u64| {
        chrono::Local
            .timestamp_millis_opt(i64::try_from(ms).unwrap())
            .unwrap()
    };
    let today = local(now).date_naive();
    let tomorrow = local(ReminderChoice::Tomorrow.due(now));
    assert_eq!(
        (tomorrow.date_naive(), tomorrow.hour(), tomorrow.minute()),
        (today + chrono::Days::new(1), 9, 0)
    );
    let monday = local(ReminderChoice::NextWeek.due(now));
    assert_eq!(monday.weekday(), chrono::Weekday::Mon);
    assert_eq!(monday.hour(), 9);
    assert!(monday.date_naive() > today && monday.date_naive() <= today + chrono::Days::new(7));
}

#[test]
#[cfg(feature = "discord")]
fn reaction_notifications_go_to_discord_once_changed() {
    let mut app = connected();
    app.apply(unread_channel(false, 110));
    app.state.discord_user = Some("1".into());
    assert_eq!(app.state.reaction_notifications, 0);
    assert!(matches!(
        app.dispatch(Action::ReactionNotifications(1)).as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::ReactionNotifications(1)
        ))]
    ));
    assert_eq!(app.state.reaction_notifications, 1);
    assert!(
        app.dispatch(Action::ReactionNotifications(1)).is_empty(),
        "no change"
    );
    assert!(
        app.dispatch(Action::ReactionNotifications(7)).is_empty(),
        "no such kind"
    );
}

#[test]
#[cfg(feature = "discord")]
fn allowing_the_voice_in_clips_goes_to_discord_once_changed() {
    let mut app = connected();
    assert!(
        app.dispatch(Action::ClipsVoice(true)).is_empty(),
        "not signed in to Discord"
    );
    app.state.discord_user = Some("1".into());
    assert!(!app.state.clips_voice_allowed);
    assert!(matches!(
        app.dispatch(Action::ClipsVoice(true)).as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::ClipsVoice(true)
        ))]
    ));
    assert!(app.state.clips_voice_allowed);
    assert!(
        app.dispatch(Action::ClipsVoice(true)).is_empty(),
        "no change"
    );
    app.apply(Event::ClipsVoiceSet(Err("no".into())));
    assert!(app.state.notice.is_some(), "a failure says so");
}

#[test]
#[cfg(feature = "discord")]
fn hiding_stream_previews_goes_to_discord_once_changed() {
    let mut app = connected();
    app.state.discord_user = Some("1".into());
    assert!(!app.state.stream_previews_hidden);
    assert!(matches!(
        app.dispatch(Action::HideStreamPreviews(true)).as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::HideStreamPreviews(true)
        ))]
    ));
    assert!(app.state.stream_previews_hidden);
    assert!(
        app.dispatch(Action::HideStreamPreviews(true)).is_empty(),
        "no change"
    );
    app.apply(Event::StreamPreviewsSet(Err("no".into())));
    assert!(app.state.notice.is_some(), "a failure says so");
}

/// The inbox asked again before Discord took a mention off its list
/// brought back the one just marked read.
#[test]
#[cfg(feature = "discord")]
fn a_mention_marked_read_stays_gone_from_a_late_answer() {
    let mut app = connected();
    app.apply(unread_channel(false, 0));
    let filter = chat::MentionFilter::default();
    app.state.inbox.mentions = true;
    app.state.inbox.filter = filter.clone();
    let answer = |app: &mut Application| {
        let messages = ["9", "8"].map(|id| chat::InboxMessage {
            id: id.into(),
            ..Default::default()
        });
        app.apply(Event::Inbox {
            mentions: true,
            filter: filter.clone(),
            result: Ok(messages.to_vec()),
        });
        app.state.inbox.messages.len()
    };
    assert_eq!(answer(&mut app), 2);
    app.dispatch(Action::MarkMentionRead("9".into()));
    assert_eq!(answer(&mut app), 1);
    assert_eq!(app.state.inbox.messages[0].id, "8");
}

#[test]
#[cfg(feature = "discord")]
fn for_you_marks_read_and_removes_and_goes_with_its_account() {
    use crate::application::ForYouInput;
    let mut app = connected();
    app.state.preview = false;
    let load = || Action::ForYou(ForYouInput::Load);
    assert!(matches!(
        app.dispatch(load()).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::ForYou))]
    ));
    assert!(app.dispatch(load()).is_empty(), "asked for already");
    let item = |id: &str| chat::ForYou {
        id: id.into(),
        body: "Carol sent you a friend request.".into(),
        ..Default::default()
    };
    app.apply(Event::ForYou(Ok(vec![item("2"), item("1")])));
    let read = || Action::ForYou(ForYouInput::Read("2".into()));
    assert!(matches!(
        app.dispatch(read()).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::ReadForYou(id)))] if id == "2"
    ));
    assert!(app.dispatch(read()).is_empty(), "read already");
    let remove = || Action::ForYou(ForYouInput::Remove("2".into()));
    assert!(matches!(
        app.dispatch(remove()).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::RemoveForYou(id)))] if id == "2"
    ));
    assert!(app.dispatch(remove()).is_empty(), "gone already");
    assert_eq!(app.state.for_you.value.as_ref().map(Vec::len), Some(1));

    app.dispatch(load());
    app.dispatch(Action::ForYou(ForYouInput::Remove("1".into())));
    app.apply(Event::ForYou(Ok(vec![item("1")])));
    assert_eq!(app.state.for_you.value.as_ref().map(Vec::len), Some(0));
    // Unlinked, nothing of the account's inbox is left for the next one.
    app.state.inbox.mentions = true;
    app.state.inbox.messages = vec![chat::InboxMessage::default()];
    app.forget_discord();
    assert!(app.state.inbox.messages.is_empty());
    assert!(app.state.for_you.value.is_none());
}
