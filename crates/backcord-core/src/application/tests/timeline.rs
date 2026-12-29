//! The timeline: its members and typing line, history, jumps, and what is done to a message.

use super::*;

#[test]
fn typing_shows_for_the_open_conversation() {
    let mut app = connected();
    let typing = |app: &mut Application, room: &str, names: &[&str]| {
        app.apply(Event::Typing {
            room: room.into(),
            names: names.iter().map(|name| (*name).to_owned()).collect(),
            style: None,
        });
        app.state.typing_line()
    };
    assert_eq!(typing(&mut app, "dm", &["Sam"]), "Sam is typing...");
    assert_eq!(
        typing(&mut app, "dm", &["Sam", "Riley"]),
        "Sam and Riley are typing..."
    );
    assert_eq!(
        typing(&mut app, "dm", &["A", "B", "C", "D"]),
        "Several people are typing..."
    );
    // Typing elsewhere doesn't show here.
    assert_eq!(
        typing(&mut app, "games", &["Sam"]),
        "Several people are typing..."
    );
    assert_eq!(typing(&mut app, "dm", &[]), "");
    // Someone typing alone with a custom typing indicator: its word, as
    // Discord's line says it; with another, the plain line again.
    let style = chat::TypingStyle {
        emojis: vec![],
        animation: chat::TypingAnimation::None,
        suggestion: 1,
    };
    app.apply(Event::Typing {
        room: "dm".into(),
        names: vec!["Sam".into()],
        style: Some(style.clone()),
    });
    assert_eq!(app.state.typing_line(), "Sam is yapping...");
    app.apply(Event::Typing {
        room: "dm".into(),
        names: vec!["Riley".into(), "Sam".into()],
        style: Some(style),
    });
    assert_eq!(app.state.typing_line(), "Riley and Sam are typing...");
    assert!(app.state.typing_styles.is_empty());
    // Clearing the draft says this account stopped.
    app.dispatch(Action::SetDraft("Hi".into()));
    assert!(matches!(
        app.dispatch(Action::SetDraft(String::new())).as_slice(),
        [Effect::Backend(Command::Typing { typing: false, .. }), ..]
    ));
}

#[test]
fn members_belong_to_the_selected_text_room() {
    let mut app = connected();
    assert!(!app.state.lists_members(), "one-to-one DMs list no members");
    app.dispatch(Action::Navigate(Navigation::Server("friends".into())));
    assert!(app.state.lists_members() && app.state.members.is_none());
    let member = ChatMember {
        bot: false,
        id: "@bob:test".into(),
        name: "Bob".into(),
        username: None,
        role: Role::Member,
        avatar: None,
        decoration: None,
        nameplate: None,
        style: None,
        group: None,
        presence: None,
        color: None,
        activity: None,
        activities: Default::default(),
        roles: Default::default(),
        timed_out_until: None,
        tag: None,
        group_icon: None,
        role_icon: None,
        boosting_since: None,
    };
    app.apply(Event::Members {
        room: "games".into(),
        readers: None,
        members: Ok(vec![member.clone()]),
    });
    assert!(
        app.state.members.is_none(),
        "another room's members are stale"
    );
    app.apply(Event::Members {
        room: "general".into(),
        readers: None,
        members: Ok(vec![member]),
    });
    assert!(matches!(&app.state.members, Some(Ok(members)) if members.len() == 1));
    let late = "Discord didn't send this channel's member list.";
    app.apply(Event::Members {
        room: "general".into(),
        readers: None,
        members: Err(late),
    });
    assert!(
        matches!(&app.state.members, Some(Ok(members)) if members.len() == 1),
        "the list that came stays"
    );
    app.dispatch(Action::SelectRoom("games".into()));
    assert!(app.state.members.is_none());
    app.apply(Event::Members {
        room: "games".into(),
        readers: None,
        members: Err(late),
    });
    assert_eq!(app.state.members, Some(Err(late)), "loading ends");
    app.dispatch(Action::Open("lounge".into()));
    assert!(!app.state.lists_members());

    let mut preview = Application::default();
    preview.dispatch(Action::Preview);
    let Some(Ok(members)) = &preview.state.members else {
        panic!("the preview lists sample members");
    };
    assert_eq!(members[0].role, Role::Admin);
    assert_eq!(
        members.len() as u64,
        preview.state.selected_room().unwrap().members
    );
}

#[test]
fn frequent_reactions_follow_use_and_fill_with_defaults() {
    let mut app = Application::default();
    app.dispatch(Action::Preview);
    assert_eq!(app.frequent_reactions(3), ["👍", "❤️", "😂"]);
    let item = app.state.messages[0].item.clone();
    for key in ["🔥", "🔥", "👀"] {
        app.dispatch(Action::React {
            item: item.clone(),
            key: key.into(),
        });
        // Removing a reaction is not a use.
        if key == "🔥" {
            app.dispatch(Action::React {
                item: item.clone(),
                key: key.into(),
            });
        }
    }
    assert_eq!(app.frequent_reactions(4), ["🔥", "👀", "👍", "❤️"]);
    app.dispatch(Action::Logout);
    assert_eq!(
        app.frequent_reactions(1),
        ["🔥"],
        "counts outlive the session"
    );
    let mut next = Application::default();
    next.remember_reaction_uses(app.reaction_uses().clone());
    assert_eq!(next.frequent_reactions(2), ["🔥", "👀"]);
}

#[test]
fn blocked_messages_can_leave_the_timeline_and_come_back() {
    let mut app = connected();
    let blocked = ChatMessage {
        blocked: true,
        ..message("e:$troll", false)
    };
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![message("e:$bob", false), blocked]),
    });
    let items = |app: &Application| -> Vec<String> {
        app.state
            .messages
            .iter()
            .map(|message| message.item.clone())
            .collect()
    };
    assert_eq!(items(&app), ["e:$bob", "e:$troll"], "collapsed, not hidden");
    app.dispatch(Action::HideBlocked(true));
    assert_eq!(items(&app), ["e:$bob"]);
    app.dispatch(Action::HideBlocked(false));
    assert_eq!(items(&app), ["e:$bob", "e:$troll"]);
}

/// The quick reactions leave out the custom emoji Discord would refuse here:
/// a server's left or an emoji's deleted, and without Nitro another
/// server's or one that moves. The defaults fill in.
#[test]
#[cfg(feature = "discord")]
fn frequent_reactions_leave_out_emoji_unusable_here() {
    use backcord_discord::{
        ready::{Emoji, Server},
        service::{Account, Snapshot},
    };
    let emoji = |id: &str, animated: bool, available: bool| Emoji {
        id: id.into(),
        name: "e".into(),
        animated,
        available,
    };
    let server = |id: &str, emojis: Vec<Emoji>| {
        MarkedServer::from(Server {
            id: id.into(),
            name: "Test".into(),
            emojis: Arc::new(emojis),
            ..Default::default()
        })
    };
    let mut snapshot = Snapshot {
        user_id: Some("1".into()),
        servers: vec![
            server(
                "10",
                vec![
                    emoji("101", false, true),
                    emoji("102", true, true),
                    emoji("103", false, false),
                ],
            ),
            server("20", vec![emoji("201", false, true)]),
        ],
        ..Default::default()
    };
    let mut app = Application::default();
    app.state.selected = Some("discord:10:21".into());
    let uses = [
        ("gone:999", 9),
        ("e:201", 8),
        ("e:103", 7),
        ("e:102", 6),
        ("e:101", 5),
    ];
    app.remember_reaction_uses(
        uses.into_iter()
            .map(|(key, count)| (key.to_owned(), count))
            .collect(),
    );
    app.discord = Some(Arc::new(snapshot.clone()));
    assert_eq!(app.frequent_reactions(3), ["e:101", "👍", "❤️"]);
    snapshot.account = Some(Account {
        username: String::new(),
        name: "Alice".into(),
        avatar: String::new(),
        decoration: None,
        nameplate: None,
        premium_type: 2,
        mfa_enabled: false,
        has_email: true,
        nsfw_allowed: false,
        nsfw_commands_in_dms: false,
        premium_group: 0,
        reaction_notifications: 0,
        convert_emoticons: true,
        email_verified: false,
        required_action: None,
        typing_style: None,
        auth_session: None,
    });
    app.discord = Some(Arc::new(snapshot));
    assert_eq!(app.frequent_reactions(4), ["e:201", "e:102", "e:101", "👍"]);
}

/// A click on a custom emoji's reaction counted it as `:pog:`, which the
/// quick reactions then offered and Discord refuses, and its picker's
/// `pog:6` wasn't known for the reaction already there.
#[test]
fn a_custom_reaction_counts_by_its_id_however_it_was_given() {
    let mut app = connected();
    let custom = |text: &str, id: &str| crate::chat::CustomEmoji {
        text: text.into(),
        id: id.into(),
        animated: false,
        usable: true,
        picture: String::new(),
    };
    let shown = ChatMessage {
        emoji: vec![custom(":pog:", "6"), custom(":pog~1:", "7")],
        reactions: vec![
            Reaction {
                key: ":pog:".into(),
                count: 2,
                ..Reaction::default()
            },
            Reaction {
                key: ":pog~1:".into(),
                count: 1,
                mine: true,
                ..Reaction::default()
            },
        ],
        ..message("e:$bob", false)
    };
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![shown]),
    });
    let mut react = |key: &str| {
        let effects = app.dispatch(Action::React {
            item: "e:$bob".into(),
            key: key.into(),
        });
        assert!(
            matches!(
                effects.as_slice(),
                [Effect::Backend(Command::React { key: sent, .. })] if sent == key
            ),
            "{key} goes as it was"
        );
    };
    react(":pog:");
    react("pog:6");
    // Taking one's own back is no use of it, by either key.
    react(":pog~1:");
    react("pog:7");
    assert_eq!(
        app.reaction_uses(),
        &HashMap::from([("pog:6".to_owned(), 2)])
    );
    // Those counted by name before are offered no more in Discord's rooms.
    app.remember_reaction_uses(HashMap::from([(":old:".to_owned(), 9)]));
    app.state.selected = Some("discord:10:21".into());
    assert!(!app.frequent_reactions(3).contains(&":old:".to_owned()));
}

/// In the preview, a custom emoji from the picker joins the reaction shown
/// by its name, where it made a second one, and takes it back.
#[test]
fn a_previews_reaction_is_found_however_it_is_named() {
    let mut app = Application::default();
    app.dispatch(Action::Preview);
    let room = app.state.selected.clone().unwrap();
    let item = app.state.messages[0].item.clone();
    app.update_sample(&room, &item, |message| {
        message.can_react = true;
        message.emoji = vec![crate::chat::CustomEmoji {
            text: ":pog:".into(),
            id: "6".into(),
            animated: false,
            usable: true,
            picture: String::new(),
        }];
        message.reactions = vec![Reaction {
            key: ":pog:".into(),
            count: 2,
            ..Reaction::default()
        }];
    });
    for (key, count, mine) in [
        ("pog:6", 3, true),
        ("pog:6", 2, false),
        (":pog:", 3, true),
        ("pog:6", 2, false),
    ] {
        let effects = app.dispatch(Action::React {
            item: item.clone(),
            key: key.into(),
        });
        assert!(effects.is_empty(), "nothing leaves the preview");
        let shown = &app.state.message(&item).unwrap().reactions;
        assert_eq!(shown.len(), 1, "{key} is the one there");
        assert_eq!(
            (shown[0].key.as_str(), shown[0].count, shown[0].mine),
            (":pog:", count, mine)
        );
    }
}

/// Super reactions count as the others do: a custom emoji by its id, however
/// it was given, and one taken back not at all.
#[test]
#[cfg(feature = "discord")]
fn a_super_reaction_counts_by_its_id_unless_taken_back() {
    use backcord_discord::service::{Account, Snapshot};
    let mut app = connected();
    let shown = |burst_mine| ChatMessage {
        emoji: vec![crate::chat::CustomEmoji {
            text: ":pog:".into(),
            id: "6".into(),
            animated: false,
            usable: true,
            picture: String::new(),
        }],
        reactions: vec![Reaction {
            key: ":pog:".into(),
            count: 2,
            burst_mine,
            ..Reaction::default()
        }],
        ..message("e:$bob", false)
    };
    let show = |app: &mut Application, burst_mine| {
        app.apply(Event::Timeline {
            room: "dm".into(),
            messages: timeline(vec![shown(burst_mine)]),
        });
    };
    let react = |app: &mut Application, key: &str| {
        app.dispatch(Action::SuperReact {
            item: "e:$bob".into(),
            key: key.into(),
        })
    };
    show(&mut app, false);
    assert!(react(&mut app, ":pog:").is_empty(), "it takes Nitro");
    assert!(app.reaction_uses().is_empty());
    app.discord = Some(Arc::new(Snapshot {
        account: Some(Account {
            username: String::new(),
            name: "Alice".into(),
            avatar: String::new(),
            decoration: None,
            nameplate: None,
            premium_type: 2,
            mfa_enabled: false,
            has_email: true,
            nsfw_allowed: false,
            nsfw_commands_in_dms: false,
            premium_group: 0,
            reaction_notifications: 0,
            convert_emoticons: true,
            email_verified: false,
            required_action: None,
            typing_style: None,
            auth_session: None,
        }),
        ..Default::default()
    }));
    for (burst_mine, key) in [(false, ":pog:"), (false, "pog:6"), (true, ":pog:")] {
        show(&mut app, burst_mine);
        assert!(
            matches!(
                react(&mut app, key).as_slice(),
                [Effect::Backend(Command::SuperReact { key: sent, .. })] if sent == key
            ),
            "{key} goes as it was"
        );
    }
    assert_eq!(
        app.reaction_uses(),
        &HashMap::from([("pog:6".to_owned(), 2)])
    );
}

/// What Hide Messages hides leaves the thread beside too: at once, and from
/// the timelines that come after.
#[test]
fn a_hidden_message_leaves_the_thread_beside() {
    let mut app = connected();
    app.state.aside = Some(aside::Aside {
        room: "thread".into(),
        ..Default::default()
    });
    let came = || Event::Timeline {
        room: "thread".into(),
        messages: timeline(vec![
            message("e:$beside", false),
            message("e:$hidden-beside", false),
        ]),
    };
    let count = |app: &Application| app.state.aside.as_ref().unwrap().messages.len();
    app.apply(came());
    assert_eq!(count(&app), 2);
    crate::extras::hide_item("e:$hidden-beside");
    app.dispatch(Action::RefilterHidden);
    assert_eq!(count(&app), 1);
    app.apply(came());
    assert_eq!(count(&app), 1);
}

/// Blocked messages shown again come back to the thread beside at once.
#[test]
fn blocked_messages_come_back_to_the_thread_beside() {
    let mut app = connected();
    app.state.aside = Some(aside::Aside {
        room: "thread".into(),
        ..Default::default()
    });
    app.dispatch(Action::HideBlocked(true));
    let blocked = ChatMessage {
        blocked: true,
        ..message("e:$troll", false)
    };
    app.apply(Event::Timeline {
        room: "thread".into(),
        messages: timeline(vec![message("e:$bob", false), blocked]),
    });
    let count = |app: &Application| app.state.aside.as_ref().unwrap().messages.len();
    assert_eq!(count(&app), 1);
    app.dispatch(Action::HideBlocked(false));
    assert_eq!(count(&app), 2);
}

/// The edit of a message of the thread beside ends as the thread closes,
/// and one of the open room's stays.
#[test]
fn an_edit_ends_with_the_thread_beside() {
    let mut app = connected();
    for (room, stays) in [("thread", false), ("dm", true)] {
        app.state.aside = Some(aside::Aside {
            room: "thread".into(),
            ..Default::default()
        });
        app.state.edit = Some(Editing {
            room: room.into(),
            item: "e:$mine".into(),
            text: "Hi".into(),
            original: "Hi".into(),
            own_files: 0,
            removed: Vec::new(),
            added: Vec::new(),
            silent: false,
        });
        app.close_aside();
        assert_eq!(app.state.edit().is_some(), stays);
    }
}

#[test]
fn pinning_a_message_takes_leave_and_unpins_a_pinned_one() {
    let mut app = connected();
    let mut pinned = message("e:$pinned", false);
    pinned.can_pin = true;
    pinned.pinned = true;
    let mut pinnable = message("e:$pinnable", false);
    pinnable.can_pin = true;
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![message("e:$bob", false), pinnable, pinned]),
    });
    assert!(app.dispatch(Action::PinMessage("e:$bob".into())).is_empty());
    assert!(matches!(
        app.dispatch(Action::PinMessage("e:$pinnable".into())).as_slice(),
        [Effect::Backend(Command::Pin { room, item, pinned: true })]
            if room == "dm" && item == "e:$pinnable"
    ));
    assert!(matches!(
        app.dispatch(Action::PinMessage("e:$pinned".into()))
            .as_slice(),
        [Effect::Backend(Command::Pin { pinned: false, .. })]
    ));
}

#[test]
fn only_an_answer_only_this_account_sees_is_dismissed() {
    let mut app = connected();
    let mut ephemeral = message("d:5", false);
    ephemeral.flags = 1 << 6;
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![message("d:4", false), ephemeral]),
    });
    assert!(
        app.dispatch(Action::DismissEphemeral("d:4".into()))
            .is_empty()
    );
    assert!(matches!(
        app.dispatch(Action::DismissEphemeral("d:5".into())).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::DismissEphemeral { room, item }))]
            if room == "dm" && item == "d:5"
    ));
}

/// Someone marked, or a plugin's switch that changes how messages are
/// drawn, has those shown made again at once.
#[test]
fn marking_someone_and_plugin_switches_draw_the_messages_again() {
    let mut app = connected();
    for action in [
        Action::RenderAgain,
        Action::MarkUser {
            user: "77001".into(),
            on: false,
        },
    ] {
        assert!(matches!(
            app.dispatch(action).as_slice(),
            [Effect::Backend(Command::Discord(
                DiscordCommand::RenderAgain
            ))]
        ));
    }
}

#[test]
fn deleted_messages_go_from_a_room_on_screen_only_when_it_shows_some() {
    let mut app = connected();
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![message("d:4", false)]),
    });
    assert!(!app.state.shows_deleted("dm"));
    assert!(app.dispatch(Action::DismissDeleted("dm".into())).is_empty());
    let mut deleted = message("d:5", false);
    deleted.deleted = true;
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![message("d:4", false), deleted]),
    });
    assert!(app.state.shows_deleted("dm"));
    assert!(!app.state.shows_deleted("elsewhere"));
    assert!(
        app.dispatch(Action::DismissDeleted("elsewhere".into()))
            .is_empty()
    );
    assert!(matches!(
        app.dispatch(Action::DismissDeleted("dm".into())).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::DismissDeleted { room }))]
            if room == "dm"
    ));
}

/// Clean Delete scrubs one's own messages before deleting them: those this
/// account may edit, only while it's on.
#[test]
fn clean_delete_scrubs_only_ones_own_messages() {
    let mut app = connected();
    let mut mine = message("e:$mine", true);
    mine.can_edit = true;
    let mut theirs = message("e:$theirs", true);
    theirs.can_edit = false;
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![mine, theirs]),
    });
    let scrubbed = |app: &mut Application, item: &str| match app
        .dispatch(Action::DeleteNow(item.into()))
        .as_slice()
    {
        [Effect::Backend(Command::Delete { scrub, .. })] => *scrub,
        _ => panic!("no deletion"),
    };
    assert!(!scrubbed(&mut app, "e:$mine"), "off unless turned on");
    crate::security::test_clean_delete(true);
    assert!(scrubbed(&mut app, "e:$mine"));
    assert!(!scrubbed(&mut app, "e:$theirs"));
    crate::security::test_clean_delete(false);
}

#[test]
fn deletion_needs_confirmation_and_queue_actions_need_a_pending_message() {
    let mut app = connected();
    let mut pending = message("t:txn", true);
    pending.delivery = chat::Delivery::Failed;
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![
            message("e:$bob", false),
            message("e:$mine", true),
            message("e:$other", true),
            pending,
        ]),
    });
    app.dispatch(Action::RequestDelete("e:$bob".into()));
    assert!(app.state.confirm_delete.is_none());
    app.dispatch(Action::RequestDelete("e:$mine".into()));
    app.dispatch(Action::CancelDelete);
    assert!(app.dispatch(Action::ConfirmDelete).is_empty());
    app.dispatch(Action::RequestDelete("e:$mine".into()));
    assert!(matches!(
        app.dispatch(Action::ConfirmDelete).as_slice(),
        [Effect::Backend(Command::Delete { item, .. })] if item == "e:$mine"
    ));
    // Shift's quick Delete doesn't ask, and leaves another message's
    // question alone.
    app.dispatch(Action::RequestDelete("e:$mine".into()));
    assert!(app.dispatch(Action::DeleteNow("e:$bob".into())).is_empty());
    assert_eq!(app.state.confirm_delete.as_deref(), Some("e:$mine"));
    assert!(matches!(
        app.dispatch(Action::DeleteNow("e:$other".into())).as_slice(),
        [Effect::Backend(Command::Delete { item, .. })] if item == "e:$other"
    ));
    assert_eq!(app.state.confirm_delete.as_deref(), Some("e:$mine"));
    // A quick Delete of the message being asked about ends the question.
    assert!(matches!(
        app.dispatch(Action::DeleteNow("e:$mine".into())).as_slice(),
        [Effect::Backend(Command::Delete { item, .. })] if item == "e:$mine"
    ));
    assert!(app.state.confirm_delete.is_none());
    assert!(app.dispatch(Action::Retry("e:$mine".into())).is_empty());
    assert!(matches!(
        app.dispatch(Action::Retry("t:txn".into())).as_slice(),
        [Effect::Backend(Command::Retry { .. })]
    ));
    assert!(matches!(
        app.dispatch(Action::CancelSend("t:txn".into())).as_slice(),
        [Effect::Backend(Command::Cancel { .. })]
    ));
    assert!(matches!(
        app.dispatch(Action::React { item: "e:$bob".into(), key: "👍".into() }).as_slice(),
        [Effect::Backend(Command::React { key, .. })] if key == "👍"
    ));
    // A super reaction needs a Discord account with Nitro.
    assert!(
        app.dispatch(Action::SuperReact {
            item: "e:$bob".into(),
            key: "👍".into()
        })
        .is_empty()
    );
    app.state.trusted = false;
    assert!(
        app.dispatch(Action::React {
            item: "e:$bob".into(),
            key: "👍".into()
        })
        .is_empty()
    );
    assert!(!app.state.can_attach());
}

#[test]
fn jumping_shows_a_loaded_message_or_a_window_of_the_messages_around_it() {
    let mut app = connected();
    let message = |item: &str| ChatMessage {
        id: item.into(),
        item: item.into(),
        body: item.into(),
        ..Default::default()
    };
    let show = |app: &mut Application, items: &[&str]| {
        app.apply(Event::Timeline {
            room: "dm".into(),
            messages: timeline(items.iter().map(|item| message(item)).collect()),
        })
    };
    show(&mut app, &["e:20", "e:30"]);
    assert!(app.dispatch(Action::Jump("e:30".into())).is_empty());
    assert_eq!(app.state.jump, Some(("e:30".into(), 0)));

    // One the timeline doesn't have loads the messages around it, which
    // show in its place, rather than every page between.
    let effects = app.dispatch(Action::Jump("e:10".into()));
    assert!(matches!(
        &effects[..],
        [Effect::Backend(Command::Around { room, item })] if room == "dm" && item == "e:10"
    ));
    assert!(
        app.dispatch(Action::Earlier).is_empty(),
        "the window has its own start"
    );
    // One that's loaded, asked for before that window came, has its own
    // window in place of it, which would replace what's loaded.
    assert!(matches!(
        app.dispatch(Action::Jump("e:30".into())).as_slice(),
        [Effect::Backend(Command::Around { item, .. })] if item == "e:30"
    ));
    app.dispatch(Action::Jump("e:10".into()));
    let before = app.state.messages.clone();
    show(&mut app, &["e:20", "e:30", "e:40"]);
    assert!(
        Arc::ptr_eq(&before, &app.state.messages),
        "the window replaces what showed before"
    );
    app.apply(window("dm", chat::Direction::Around, false));
    assert!(app.state.detached);
    assert_eq!(app.state.jump, Some(("e:30".into(), 0)), "not yet");
    show(&mut app, &["e:9", "e:10", "e:11"]);
    assert_eq!(app.state.jump, Some(("e:10".into(), 1)));
    assert!(app.state.notice.is_none());

    // Scrolling down its end loads newer pages, one at a time, until they
    // reach the newest message.
    let later = |app: &mut Application| {
        matches!(
            app.dispatch(Action::Later).as_slice(),
            [Effect::Backend(Command::Later(room))] if room == "dm"
        )
    };
    assert!(later(&mut app));
    assert!(!later(&mut app), "one page at a time");
    app.apply(Event::HistoryLoaded {
        room: "dm".into(),
        direction: chat::Direction::Later,
        history: chat::History::Failed,
    });
    assert!(app.state.later_failed);
    assert!(later(&mut app), "asking again retries");
    app.apply(window("dm", chat::Direction::Later, false));
    assert!(app.state.detached && !app.state.loading_later);
    assert!(later(&mut app));
    app.apply(window("dm", chat::Direction::Later, true));
    assert!(!app.state.detached, "the window reached the present");
    assert!(!later(&mut app), "nothing is after the newest message");

    // Jump to present shows the newest messages again.
    app.dispatch(Action::Jump("e:1".into()));
    app.apply(window("dm", chat::Direction::Around, false));
    show(&mut app, &["e:1", "e:2"]);
    assert!(matches!(
        app.dispatch(Action::JumpToPresent).as_slice(),
        [Effect::Backend(Command::Present(room))] if room == "dm"
    ));
    assert!(!app.state.detached);
    assert!(app.dispatch(Action::JumpToPresent).is_empty());

    // So does sending a message.
    app.dispatch(Action::Jump("e:3".into()));
    app.apply(window("dm", chat::Direction::Around, false));
    show(&mut app, &["e:3"]);
    app.dispatch(Action::SetDraft("Back to now".into()));
    let effects = app.dispatch(Action::Send);
    assert!(matches!(
        &effects[..],
        [
            Effect::Backend(Command::Present(room)),
            Effect::Backend(Command::Send { .. })
        ] if room == "dm"
    ));
    assert!(!app.state.detached);

    // A message that isn't there once its window came was deleted.
    app.dispatch(Action::Jump("e:5".into()));
    app.apply(window("dm", chat::Direction::Around, false));
    show(&mut app, &["e:4", "e:6"]);
    assert!(
        app.state
            .notice
            .as_deref()
            .is_some_and(|notice| notice.contains("couldn't find"))
    );
    // A window that failed to load leaves what showed.
    let jumped = app.state.jump.clone();
    app.dispatch(Action::Jump("e:7".into()));
    app.apply(Event::HistoryLoaded {
        room: "dm".into(),
        direction: chat::Direction::Around,
        history: chat::History::Failed,
    });
    show(&mut app, &["e:4", "e:6"]);
    assert_eq!(app.state.jump, jumped);
    assert_eq!(app.state.messages.len(), 2);

    // Leaving the room lets the window go.
    assert!(app.state.detached);
    app.dispatch(Action::Navigate(Navigation::Server("friends".into())));
    assert!(!app.state.detached);
}

#[test]
fn jumping_to_a_date_shows_that_days_first_message() {
    let mut app = connected();
    assert!(
        !app.state.may_jump_to_date("dm"),
        "Matrix has no Jump to Date"
    );
    assert!(app.dispatch(Action::JumpToDate(1_700_000_000)).is_empty());
    for room in &mut app.state.rooms {
        if room.id == "dm" {
            Arc::make_mut(room).network = Network::Discord;
        }
    }
    assert!(app.state.may_jump_to_date("dm"));
    let show = |app: &mut Application, messages: &[(&str, u64)]| {
        let messages = messages
            .iter()
            .map(|(item, timestamp)| ChatMessage {
                id: (*item).into(),
                item: (*item).into(),
                timestamp: *timestamp,
                ..Default::default()
            })
            .collect();
        app.apply(Event::Timeline {
            room: "dm".into(),
            messages: timeline(messages),
        })
    };
    show(
        &mut app,
        &[("d:20", 1_700_000_000), ("d:30", 1_700_000_100)],
    );
    // A day the loaded messages hold shows its first message at once.
    assert!(app.dispatch(Action::JumpToDate(1_700_000_050)).is_empty());
    assert_eq!(app.state.jump, Some(("d:30".into(), 0)));
    // One after the newest shows the newest.
    assert!(app.dispatch(Action::JumpToDate(1_800_000_000)).is_empty());
    assert_eq!(app.state.jump, Some(("d:30".into(), 1)));
    // One before them loads the messages around its first snowflake.
    let since = 1_600_000_000;
    let snowflake = (since * 1000 - 1_420_070_400_000) << 22;
    let effects = app.dispatch(Action::JumpToDate(since));
    assert!(matches!(
        &effects[..],
        [Effect::Backend(Command::Around { room, item })]
            if room == "dm" && *item == format!("d:{snowflake}")
    ));
    // Until they come, a day that's loaded is asked for too.
    assert!(matches!(
        app.dispatch(Action::JumpToDate(1_700_000_050)).as_slice(),
        [Effect::Backend(Command::Around { .. })]
    ));
    app.dispatch(Action::JumpToDate(since));
    app.apply(window("dm", chat::Direction::Around, false));
    show(&mut app, &[("d:5", 1_599_999_000), ("d:6", 1_600_000_500)]);
    assert_eq!(app.state.jump, Some(("d:6".into(), 2)));
    assert!(app.state.notice.is_none(), "no message is missing");
}

#[test]
fn jumping_into_another_room_opens_it_on_the_message() {
    let mut app = connected();
    let effects = app.dispatch(Action::JumpInRoom {
        room: "games".into(),
        item: "e:1".into(),
    });
    assert_eq!(app.state.selected.as_deref(), Some("games"));
    assert_eq!(
        app.state.navigation,
        Navigation::Server("friends".into()),
        "its server shows"
    );
    let around = effects.iter().position(|effect| {
        matches!(effect, Effect::Backend(Command::Around { room, item }) if room == "games" && item == "e:1")
    });
    let open = effects.iter().rposition(
        |effect| matches!(effect, Effect::Backend(Command::Open(room)) if room == "games"),
    );
    assert!(open < around && around.is_some(), "opened, then focused");
    // What the room shows at first isn't the window, which it waits for.
    app.apply(Event::Timeline {
        room: "games".into(),
        messages: timeline(vec![message("e:50", false)]),
    });
    assert!(!app.state.room_ready);
    app.apply(window("games", chat::Direction::Around, false));
    app.apply(Event::Timeline {
        room: "games".into(),
        messages: timeline(vec![message("e:1", false), message("e:2", false)]),
    });
    assert!(app.state.room_ready && app.state.detached);
    assert_eq!(app.state.jump, Some(("e:1".into(), 0)));
    // In the open room it's an ordinary jump.
    let effects = app.dispatch(Action::JumpInRoom {
        room: "games".into(),
        item: "e:2".into(),
    });
    assert!(effects.is_empty());
    assert_eq!(app.state.jump, Some(("e:2".into(), 1)));
}

#[test]
fn stale_timeline_and_history_events_do_not_replace_the_selected_room() {
    let mut app = connected();
    app.dispatch(Action::Earlier);
    assert!(app.state.loading_history);
    app.apply(more("other"));
    assert!(app.state.loading_history);
    let messages = app.state.messages.clone();
    app.apply(Event::Timeline {
        room: "other".into(),
        messages: timeline(vec![ChatMessage {
            id: "other-0".into(),
            author: "Other".into(),
            body: "Stale".into(),
            time: "now".into(),
            ..Default::default()
        }]),
    });
    assert!(Arc::ptr_eq(&messages, &app.state.messages));
    app.dispatch(Action::Navigate(Navigation::Server("friends".into())));
    assert!(!app.state.room_ready);
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![]),
    });
    assert!(!app.state.room_ready);
    app.apply(more("dm"));
    assert!(!app.state.loading_history);
}

/// A page of earlier history arrived, with more before it.
fn more(room: &str) -> Event {
    Event::HistoryLoaded {
        room: room.into(),
        direction: chat::Direction::Earlier,
        history: chat::History::Loaded {
            start: false,
            present: true,
        },
    }
}

/// A channel whose messages are refused looked as if it loaded for ever.
#[test]
fn a_room_whose_messages_dont_come_says_so_and_asks_again() {
    let mut app = connected();
    app.dispatch(Action::Navigate(Navigation::Server("friends".into())));
    app.dispatch(Action::SelectRoom("general".into()));
    assert!(!app.state.room_ready);
    let refused = || Event::HistoryLoaded {
        room: "general".into(),
        direction: chat::Direction::Latest,
        history: chat::History::Failed,
    };
    app.apply(refused());
    assert!(app.state.history_failed);
    assert!(matches!(
        app.dispatch(Action::Earlier).as_slice(),
        [Effect::Backend(Command::Open(room))] if room == "general"
    ));
    assert!(!app.state.history_failed, "it loads again");
    assert!(app.dispatch(Action::Earlier).is_empty(), "asked for once");
    // Its messages come after all: nothing says they failed.
    app.apply(refused());
    app.apply(Event::Timeline {
        room: "general".into(),
        messages: timeline(vec![message("e:$one", false)]),
    });
    assert!(app.state.room_ready && !app.state.history_failed);
}

#[test]
fn history_loads_a_page_at_a_time_until_the_first_message() {
    let mut app = connected();
    let earlier = |app: &mut Application| {
        matches!(
            app.dispatch(Action::Earlier).as_slice(),
            [Effect::Backend(Command::Earlier(room))] if room == "dm"
        )
    };
    assert!(earlier(&mut app));
    assert!(!earlier(&mut app), "one page at a time");
    app.apply(more("dm"));
    assert!(earlier(&mut app));
    // A page that fails stops loading until asked again.
    app.apply(Event::HistoryLoaded {
        room: "dm".into(),
        direction: chat::Direction::Earlier,
        history: chat::History::Failed,
    });
    assert!(app.state.history_failed);
    assert!(earlier(&mut app), "asking again retries");
    assert!(!app.state.history_failed);
    app.apply(start("dm"));
    assert!(app.state.history_start);
    assert!(!earlier(&mut app), "nothing is before the first message");
    // Another room starts over.
    app.dispatch(Action::Navigate(Navigation::Server("friends".into())));
    assert!(!app.state.history_start);
    app.dispatch(Action::SelectRoom("dm".into()));
    app.dispatch(Action::Navigate(Navigation::DirectMessages));
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![]),
    });
    assert!(!app.state.history_start);
    assert!(earlier(&mut app));
}

#[test]
fn a_timeline_that_drops_its_oldest_messages_has_history_to_load_again() {
    let mut app = connected();
    let message = |item: &str| ChatMessage {
        id: item.into(),
        item: item.into(),
        ..Default::default()
    };
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![message("d:1"), message("d:2")]),
    });
    app.dispatch(Action::Earlier);
    app.apply(start("dm"));
    // A new message keeps the first one loaded.
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![message("d:1"), message("d:2"), message("d:3")]),
    });
    assert!(app.state.history_start);
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![message("d:9")]),
    });
    assert!(!app.state.history_start);
}

/// A notification waits for its author's picture, asked for as it comes, and
/// goes without it once its time is up; the next of theirs doesn't wait.
#[test]
fn a_notification_waits_a_moment_for_its_authors_picture() {
    let mut app = connected();
    let from = |avatar: &str| {
        Event::Notify(chat::Notification {
            room: "games".into(),
            author: "Sam".into(),
            body: "Co-op?".into(),
            avatar: Some(avatar.into()),
            mention: false,
            english_body: false,
            told: Default::default(),
        })
    };
    let asked = app.apply(Event::NotifyPicture("sam.png".into()));
    assert!(asked.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::Pictures(urls))) if urls == &["sam.png"]
    )));
    let told = |effects: Vec<Effect>| -> Vec<bool> {
        effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Notify(alert) => Some(alert.picture.is_some()),
                _ => None,
            })
            .collect()
    };
    assert!(told(app.apply(from("sam.png"))).is_empty(), "it waits");
    let came = app.apply(Event::Picture {
        url: "sam.png".into(),
        picture: Arc::new(chat::Picture::default()),
    });
    assert_eq!(told(came), [true]);
    assert!(told(app.apply(Event::NotifyDue("sam.png".into()))).is_empty());
    // One that doesn't come in time goes without its picture.
    app.apply(Event::NotifyPicture("ann.png".into()));
    assert!(told(app.apply(from("ann.png"))).is_empty());
    assert_eq!(told(app.apply(Event::NotifyDue("ann.png".into()))), [false]);
    app.apply(Event::NotifyPicture("ann.png".into()));
    assert_eq!(told(app.apply(from("ann.png"))), [false], "at once");
}

#[test]
fn notifications_say_whether_they_mention_this_account() {
    let mut app = connected();
    let effects = app.apply(Event::Notify(chat::Notification {
        room: "games".into(),
        author: "Sam".into(),
        body: "@alice co-op?".into(),
        avatar: None,
        mention: true,
        english_body: false,
        told: Default::default(),
    }));
    assert!(matches!(effects.as_slice(), [Effect::Notify(alert)] if alert.mention && !alert.call));
}

#[test]
fn a_message_that_failed_to_send_notifies_unless_do_not_disturb() {
    let mut app = connected();
    let failed = || Event::SendFailed {
        room: "games".into(),
        body: "**co-op?**".into(),
    };
    let effects = app.apply(failed());
    assert!(matches!(effects.as_slice(), [Effect::Notify(alert)]
        if alert.notice == Some(chat::OwnNotice::Unsent)
            && alert.title == "Your message failed to send!"
            && alert.body == "co-op?"));
    app.state.discord_presence = Some("dnd".into());
    assert!(app.apply(failed()).is_empty());
}

/// Who reacted couldn't be had: the tooltip used to stay empty for as long
/// as the reaction's count did.
#[test]
fn a_reactions_tooltip_that_failed_asks_again_when_next_hovered() {
    let mut app = connected();
    let mut reacted = message("e:$bob", false);
    reacted.reactions = vec![Reaction {
        key: "🎉".into(),
        count: 5,
        mine: false,
        ..Default::default()
    }];
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![reacted]),
    });
    let hover = |app: &mut Application| {
        app.dispatch(Action::HoverReaction(Some(("e:$bob".into(), "🎉".into()))))
    };
    assert_eq!(hover(&mut app).len(), 1);
    app.dispatch(Action::HoverReaction(None));
    assert!(hover(&mut app).is_empty(), "still on its way");
    app.apply(Event::Reactors {
        room: "dm".into(),
        item: "e:$bob".into(),
        key: "🎉".into(),
        after: None,
        limit: TIP_PEOPLE,
        result: Err("no".into()),
    });
    app.dispatch(Action::HoverReaction(None));
    assert_eq!(hover(&mut app).len(), 1, "asked again");
}

#[test]
fn a_reactions_tooltip_and_window_ask_for_who_reacted() {
    use crate::chat::Reactor;
    let mut app = connected();
    let mut reacted = message("e:$bob", false);
    let reaction = |key: &str, count| Reaction {
        key: key.into(),
        count,
        mine: false,
        ..Default::default()
    };
    reacted.reactions = vec![reaction("👍", 2), reaction("🎉", 5)];
    reacted.reactions[1].mine = true;
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![reacted]),
    });
    let person = |id: &str, me| Reactor {
        id: id.into(),
        name: id.to_uppercase(),
        me,
        ..Default::default()
    };
    let hover = |app: &mut Application, key: &str| {
        app.dispatch(Action::HoverReaction(Some(("e:$bob".into(), key.into()))))
    };

    // Hovering asks for the first three, once.
    assert!(matches!(
        hover(&mut app, "🎉").as_slice(),
        [Effect::Backend(Command::Reactors { key, after: None, limit: 3, .. })] if key == "🎉"
    ));
    assert!(
        app.state.reaction_tip().is_none(),
        "nothing shows until they come"
    );
    app.apply(Event::Reactors {
        room: "dm".into(),
        item: "e:$bob".into(),
        key: "🎉".into(),
        after: None,
        limit: TIP_PEOPLE,
        result: Ok(vec![
            person("a", true),
            person("b", false),
            person("c", false),
        ]),
    });
    let (tip, shown) = app.state.reaction_tip().unwrap();
    assert_eq!(
        tip.names.as_deref(),
        Some(&["A".into(), "B".into(), "C".into()][..])
    );
    assert_eq!(shown.count, 5);
    app.dispatch(Action::HoverReaction(None));
    assert!(app.state.reaction_tip().is_none());
    assert!(
        hover(&mut app, "🎉").is_empty(),
        "kept while its count stays"
    );

    // The window opens on the reaction most reacted with, a page at a time.
    assert!(matches!(
        app.dispatch(Action::ShowReactions { item: "e:$bob".into(), key: None }).as_slice(),
        [Effect::Backend(Command::Reactors { key, after: None, limit: 100, .. })] if key == "🎉"
    ));
    let keys: Vec<&str> = app
        .state
        .window_reactions()
        .iter()
        .map(|reaction| reaction.key.as_str())
        .collect();
    assert_eq!(keys, ["🎉", "👍"]);
    // The tooltip's page doesn't fill it.
    app.apply(Event::Reactors {
        room: "dm".into(),
        item: "e:$bob".into(),
        key: "🎉".into(),
        after: None,
        limit: TIP_PEOPLE,
        result: Ok(vec![person("a", true)]),
    });
    assert!(app.state.reactions.as_ref().unwrap().people.is_empty());
    app.apply(Event::Reactors {
        room: "dm".into(),
        item: "e:$bob".into(),
        key: "🎉".into(),
        after: None,
        limit: 100,
        result: Ok(vec![person("a", true), person("b", false)]),
    });
    // Fewer than a page: no one's after them, whatever the count.
    assert!(!app.state.more_reactors());
    assert!(app.dispatch(Action::MoreReactors).is_empty());

    // Only this account's own reaction goes from a Matrix room's window.
    assert!(app.dispatch(Action::RemoveReactor("b".into())).is_empty());
    assert!(matches!(
        app.dispatch(Action::RemoveReactor("a".into())).as_slice(),
        [Effect::Backend(Command::React { key, .. })] if key == "🎉"
    ));
    let people = &app.state.reactions.as_ref().unwrap().people;
    assert_eq!(people.len(), 1);

    // Another reaction asks again, from the start.
    assert!(matches!(
        app.dispatch(Action::ShowReactors("👍".into())).as_slice(),
        [Effect::Backend(Command::Reactors { key, after: None, .. })] if key == "👍"
    ));
    assert!(app.state.reactions.as_ref().unwrap().people.is_empty());
    app.dispatch(Action::CloseReactions);
    assert!(app.state.reactions.is_none());
}

/// Who gave a super reaction is asked for apart from who reacted, in the
/// tooltip and in the window, by its own count.
#[test]
fn super_reactions_list_their_own_people() {
    use crate::chat::super_key;
    let mut app = connected();
    let mut reacted = message("e:$bob", false);
    reacted.reactions = vec![Reaction {
        key: "🎉".into(),
        burst: 2,
        ..Default::default()
    }];
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![reacted]),
    });
    let supers = super_key("🎉");
    assert!(matches!(
        app.dispatch(Action::HoverReaction(Some(("e:$bob".into(), supers.clone())))).as_slice(),
        [Effect::Backend(Command::Reactors { key, .. })] if *key == supers
    ));
    // Nobody reacted with it otherwise: the window opens on them.
    assert!(matches!(
        app.dispatch(Action::ShowReactions { item: "e:$bob".into(), key: None }).as_slice(),
        [Effect::Backend(Command::Reactors { key, after: None, .. })] if *key == supers
    ));
    assert!(app.state.more_reactors());
}

/// One's own reaction taken back elsewhere while the window lists it: its X
/// there toggled it, which gave it again.
#[test]
fn a_reaction_taken_back_elsewhere_isnt_given_again_from_the_window() {
    use crate::chat::Reactor;
    let mut app = connected();
    let reacted = |mine| {
        let mut reacted = message("e:$bob", false);
        reacted.reactions = vec![Reaction {
            key: "🎉".into(),
            count: 2,
            mine,
            ..Default::default()
        }];
        Event::Timeline {
            room: "dm".into(),
            messages: timeline(vec![reacted]),
        }
    };
    app.apply(reacted(true));
    app.dispatch(Action::ShowReactions {
        item: "e:$bob".into(),
        key: None,
    });
    app.apply(Event::Reactors {
        room: "dm".into(),
        item: "e:$bob".into(),
        key: "🎉".into(),
        after: None,
        limit: 100,
        result: Ok(vec![Reactor {
            id: "me".into(),
            me: true,
            ..Default::default()
        }]),
    });
    app.apply(reacted(false));
    assert!(app.dispatch(Action::RemoveReactor("me".into())).is_empty());
    let window = app.state.reactions.as_ref().expect("still open");
    assert!(window.people.is_empty(), "no longer listed");
}

/// The last person listed removed while the next page is on its way: the
/// page still comes in.
#[test]
fn a_page_of_reactors_comes_after_the_last_one_is_removed() {
    use crate::chat::Reactor;
    let mut app = connected();
    let mut reacted = message("e:$bob", false);
    reacted.reactions = vec![Reaction {
        key: "🎉".into(),
        count: 150,
        ..Default::default()
    }];
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![reacted]),
    });
    app.dispatch(Action::ShowReactions {
        item: "e:$bob".into(),
        key: None,
    });
    let page = |after: Option<&str>, ids: std::ops::Range<u32>| Event::Reactors {
        room: "dm".into(),
        item: "e:$bob".into(),
        key: "🎉".into(),
        after: after.map(str::to_owned),
        limit: 100,
        result: Ok(ids
            .map(|id| Reactor {
                id: id.to_string(),
                me: id == 99,
                ..Default::default()
            })
            .collect()),
    };
    app.apply(page(None, 0..100));
    assert_eq!(app.dispatch(Action::MoreReactors).len(), 1);
    app.dispatch(Action::RemoveReactor("99".into()));
    app.apply(page(Some("99"), 100..150));
    let window = app.state.reactions.as_ref().unwrap();
    assert!(!window.loading);
    assert_eq!(window.people.len(), 149);
}

#[test]
fn the_preview_tells_no_backend_which_messages_show() {
    let mut app = Application::default();
    app.dispatch(Action::Preview);
    let room = app.state.selected.clone().expect("an open room");
    let items = app
        .state
        .messages
        .iter()
        .map(|message| message.item.clone())
        .collect();
    let effects = app.dispatch(Action::VisibleMessages {
        room,
        items,
        at_end: true,
    });
    // With no backend the command would fail, and the window would say
    // the connection stopped.
    assert!(effects.is_empty());
}

#[test]
fn who_reacted_asks_each_reactions_faces_once_per_count() {
    use crate::chat::Reactor;
    let mut app = connected();
    let mut reacted = message("e:$bob", false);
    let reaction = |key: &str, count| Reaction {
        key: key.into(),
        count,
        ..Default::default()
    };
    reacted.reactions = vec![reaction("👍", 2), reaction("🎉", 5)];
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![reacted.clone()]),
    });
    let want =
        |app: &mut Application| app.dispatch(Action::WantReactionFaces(vec!["e:$bob".into()]));
    let asked = want(&mut app);
    assert_eq!(asked.len(), 2, "each reaction once");
    assert!(asked.iter().all(|effect| matches!(
        effect,
        Effect::Backend(Command::Reactors { after: None, limit, .. }) if *limit == FACE_PEOPLE
    )));
    assert!(app.state.faces_asked("e:$bob"));
    assert!(want(&mut app).is_empty(), "not again while the counts stay");
    app.apply(Event::Reactors {
        room: "dm".into(),
        item: "e:$bob".into(),
        key: "🎉".into(),
        after: None,
        limit: FACE_PEOPLE,
        result: Ok(vec![Reactor {
            id: "a".into(),
            name: "A".into(),
            ..Default::default()
        }]),
    });
    assert_eq!(
        app.state
            .reaction_faces("e:$bob", "🎉")
            .map(<[Reactor]>::len),
        Some(1)
    );
    assert!(app.state.reaction_tip().is_none(), "no tooltip came of it");
    // A reaction added asks again, and what came shows meanwhile.
    reacted.reactions = vec![reaction("👍", 2), reaction("🎉", 6)];
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![reacted]),
    });
    assert!(!app.state.faces_asked("e:$bob"));
    assert_eq!(want(&mut app).len(), 1);
    assert!(app.state.reaction_faces("e:$bob", "🎉").is_some());
}

/// Channels with the same readers held a copy of the server's people each:
/// going back to any of them shows the list that came last, held once.
#[test]
#[cfg(feature = "discord")]
fn channels_with_the_same_readers_hold_one_member_list() {
    let mut app = discord_server();
    let open = |app: &mut Application, id: &str, readers: Option<(&str, &str)>, names: &[&str]| {
        let room = format!("discord:10:{id}");
        app.dispatch(Action::SelectRoom(room.clone()));
        // #memes mentions her, so it opens at her last read message: until
        // the messages around it come, no timeline is taken in, and a view
        // left meanwhile isn't kept. Here it shows its newest.
        app.focusing = false;
        app.apply(Event::Timeline {
            room: room.clone(),
            messages: timeline(vec![]),
        });
        assert!(app.state.room_ready && !app.focusing, "{id} shows");
        app.apply(Event::Members {
            room,
            readers: readers.map(|(server, readers)| (server.to_owned(), readers.to_owned())),
            members: Ok(names.iter().map(|name| member(name, name)).collect()),
        });
    };
    let kept = |app: &Application, id: &str| {
        let room = format!("discord:10:{id}");
        let shown = app.shown.iter().find(|shown| shown.room == room);
        let shown = shown.unwrap_or_else(|| panic!("no view kept of {id}"));
        match &shown.members {
            Some(Ok(list)) => list.clone(),
            other => panic!("no member list kept of {id}: {other:?}"),
        }
    };
    // As DevTools' memory table counts them: each list once.
    let people = |app: &Application| {
        let rows = app.held();
        let row = rows.iter().find(|row| row.name == "Members listed");
        row.and_then(|row| row.count)
    };
    let everyone = Some(("10", "everyone"));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    open(&mut app, "11", everyone, &["ann"]);
    open(&mut app, "12", everyone, &["ann", "bob"]);
    open(&mut app, "13", Some(("10", "3007946959")), &["cat"]);
    assert!(Arc::ptr_eq(&kept(&app, "11"), &kept(&app, "12")));
    assert_eq!(kept(&app, "11").len(), 2, "the latest");
    assert_eq!(people(&app), Some(3), "Ann and Bob once, and Cat");

    // Back in the first, its list is there in the same step; the one with
    // other readers is left alone.
    app.dispatch(Action::SelectRoom("discord:10:11".into()));
    assert!(matches!(&app.state.members, Some(Ok(members)) if members.len() == 2));
    assert_eq!(kept(&app, "13")[0].name, "cat");
    assert_eq!(people(&app), Some(3));

    // Another server's list with the same id, or one that says no readers,
    // as a group's, replaces none.
    open(&mut app, "11", Some(("20", "everyone")), &["dan"]);
    open(&mut app, "13", None, &["eve"]);
    assert_eq!(kept(&app, "11")[0].name, "dan");
    assert_eq!(kept(&app, "12").len(), 2);

    // One that failed doesn't either.
    open(&mut app, "11", everyone, &["ann"]);
    app.state.members = None;
    app.apply(Event::Members {
        room: "discord:10:11".into(),
        readers: None,
        members: Err("none came"),
    });
    app.dispatch(Action::SelectRoom("discord:10:13".into()));
    assert_eq!(kept(&app, "12").len(), 2);
}
