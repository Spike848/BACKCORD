//! Mentions: who and what they name, and what a click on one shows.

use super::*;

#[test]
fn clicked_mentions_show_people_and_roles() {
    use crate::mention::{Mentioned, Target};
    let mut app = connected();
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![ChatMessage {
            body: "@Riley ask @Mods".into(),
            mentions: vec![
                Mentioned {
                    text: "@Riley".into(),
                    target: Target::User("@riley:test".into()),
                    color: None,
                    at: vec![0],
                },
                Mentioned {
                    text: "@Mods".into(),
                    target: Target::Role("30".into()),
                    color: Some(0x3498db),
                    at: vec![11],
                },
            ],
            ..message("e:$bob", false)
        }]),
    });
    // Riley isn't listed, but the mention names them.
    app.dispatch(Action::ShowProfile {
        user: "@riley:test".into(),
        large: false,
    });
    let view = app.state.profile.as_ref().expect("a card");
    assert_eq!(view.profile.name, "Riley");
    assert_eq!(view.profile.handle, "@riley:test");
    app.dispatch(Action::CloseProfile);

    // A role shows by the name the message gives it; Matrix asks no backend.
    assert!(app.dispatch(Action::ShowRole("30".into())).is_empty());
    let role = app.state.role.clone().expect("a role card");
    assert_eq!((role.name.as_str(), role.members), ("Mods", None));
    app.apply(Event::RoleMembers {
        room: "dm".into(),
        role: "30".into(),
        name: "Mods".into(),
        color: Some(0x3498db),
        members: vec![member("@sam:test", "Sam")],
    });
    assert_eq!(
        app.state
            .role
            .as_ref()
            .unwrap()
            .members
            .as_ref()
            .unwrap()
            .len(),
        1
    );
    // Someone on the role's list opens over it.
    app.dispatch(Action::ShowProfile {
        user: "@sam:test".into(),
        large: false,
    });
    assert_eq!(app.state.profile.as_ref().unwrap().profile.name, "Sam");
    assert!(app.state.role.is_some());
    app.dispatch(Action::CloseRole);
    assert!(app.state.role.is_none());
}

#[test]
fn matrix_mentions_link_to_the_person() {
    let mut app = connected();
    app.apply(Event::Members {
        room: "dm".into(),
        readers: None,
        members: Ok(vec![member("@sam:test", "Sam")]),
    });
    // Matrix lists every member, so nothing is searched for.
    assert!(
        app.dispatch(Action::MentionQuery(Some(('@', "s".into()))))
            .is_empty()
    );
    let names: Vec<_> = app
        .state
        .mention_suggestions()
        .into_iter()
        .map(|candidate| candidate.name)
        .collect();
    assert_eq!(names, ["Sam"]);
    app.dispatch(Action::SetDraft("@Sam are you in?".into()));
    let Command::Send { body, .. } = send_command(app.dispatch(Action::Send)) else {
        unreachable!()
    };
    assert_eq!(body, "[Sam](https://matrix.to/#/@sam:test) are you in?");
    assert_eq!(app.state.mention_query, None);
    app.apply(Event::SendResult {
        room: "dm".into(),
        body,
        result: Ok(()),
    });
    assert_eq!(app.state.draft(), "", "the sent draft is cleared");
}

#[test]
fn whoever_wrote_last_is_suggested_first() {
    let mut app = connected();
    app.apply(Event::Members {
        room: "dm".into(),
        readers: None,
        members: Ok(vec![
            member("@sam:test", "Sam"),
            member("@sara:test", "Sara"),
            member("@sana:test", "Sana"),
        ]),
    });
    let wrote = |item: &str, sender: &str, author: &str| ChatMessage {
        sender: sender.into(),
        author: author.into(),
        ..message(item, false)
    };
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![
            wrote("e:$1", "@sana:test", "Sana"),
            wrote("e:$2", "@sara:test", "Sara"),
        ]),
    });
    app.dispatch(Action::MentionQuery(Some(('@', "sa".into()))));
    let names: Vec<_> = app
        .state
        .mention_suggestions()
        .into_iter()
        .map(|candidate| candidate.name)
        .collect();
    assert_eq!(names, ["Sara", "Sana", "Sam"]);
}

#[test]
#[cfg(feature = "discord")]
fn discord_mentions_search_the_server_and_name_roles() {
    use backcord_discord::{
        ready::{Channel, Emoji, Server},
        service::{Account, Snapshot, Status},
    };
    let mut app = connected();
    let emoji = |id: &str, name: &str, animated| Emoji {
        id: id.into(),
        name: name.into(),
        animated,
        available: true,
    };
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        // Nitro, for the animated emoji.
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
        servers: vec![MarkedServer::from(Server {
            id: "10".into(),
            name: "Test".into(),
            text_channels: vec![Channel {
                id: "21".into(),
                name: "general".into(),
                ..Default::default()
            }],
            emojis: vec![emoji("5", "talk", false), emoji("6", "party", true)].into(),
            ..Default::default()
        })],
        ..Default::default()
    }));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom("discord:10:21".into()));
    let room = "discord:10:21".to_owned();
    app.apply(Event::Timeline {
        room: room.clone(),
        messages: timeline(vec![]),
    });
    app.apply(Event::Members {
        room: room.clone(),
        readers: None,
        members: Ok(vec![
            ChatMember {
                bot: false,
                username: Some("bob".into()),
                ..member("2", "Bob")
            },
            member("1", "Alice"),
        ]),
    });
    app.apply(Event::MentionGroups {
        room: room.clone(),
        groups: vec![
            MentionGroup {
                name: "Mods".into(),
                mention: "<@&30>".into(),
                color: Some(0x3498db),
                channel: false,
                voice: false,
            },
            MentionGroup {
                name: "general".into(),
                mention: "<#11>".into(),
                color: None,
                channel: true,
                voice: false,
            },
        ],
    });
    // People with their usernames, then roles; never this account, nor
    // channels, which `#` mentions.
    app.dispatch(Action::MentionQuery(Some(('@', String::new()))));
    let suggested: Vec<_> = app
        .state
        .mention_suggestions()
        .into_iter()
        .map(|candidate| (candidate.name, candidate.username, candidate.group))
        .collect();
    assert_eq!(
        suggested,
        [
            ("Bob".into(), Some("bob".into()), false),
            ("Mods".into(), None, true)
        ]
    );
    // Few listed members match, so the server is searched, once per name.
    assert!(matches!(
        app.dispatch(Action::MentionQuery(Some(('@', "Bo".into())))).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::SearchMembers { query, .. }))] if query == "Bo"
    ));
    assert!(
        app.dispatch(Action::MentionQuery(Some(('@', "bo".into()))))
            .is_empty()
    );
    app.apply(Event::MemberMatches {
        room: room.clone(),
        query: "bo".into(),
        members: vec![member("2", "Bob"), member("9", "Bobby")],
    });
    let names: Vec<_> = app
        .state
        .mention_suggestions()
        .into_iter()
        .map(|candidate| candidate.name)
        .collect();
    assert_eq!(names, ["Bob", "Bobby"]);
    // `#` suggests the server's channels alone, without a search.
    assert!(
        app.dispatch(Action::MentionQuery(Some(('#', "ge".into()))))
            .is_empty()
    );
    let channels: Vec<_> = app
        .state
        .mention_suggestions()
        .into_iter()
        .map(|candidate| (candidate.name, candidate.channel))
        .collect();
    assert_eq!(channels, [("general".into(), true)]);
    // Custom emoji from the picker go out in Discord's form.
    app.dispatch(Action::SetDraft(
        "@Bobby and @mods, look in #general :talk: :party:".into(),
    ));
    let Command::Send { body, .. } = send_command(app.dispatch(Action::Send)) else {
        unreachable!()
    };
    assert_eq!(body, "<@9> and <@&30>, look in <#11> <:talk:5> <a:party:6>");
    app.apply(Event::SendResult {
        room,
        body,
        result: Ok(()),
    });
    // `@silent` sends a message that notifies nobody, and links lose their
    // tracking.
    app.dispatch(Action::StripTracking(true));
    app.dispatch(Action::SetDraft(
        "@silent see https://a.example/p?utm_source=x&id=2".into(),
    ));
    let Command::Send { body, options, .. } = send_command(app.dispatch(Action::Send)) else {
        unreachable!()
    };
    assert_eq!(body, "see https://a.example/p?id=2");
    assert!(options.silent && !options.quiet_reply);
    // Another conversation starts afresh.
    app.dispatch(Action::Navigate(Navigation::DirectMessages));
    app.dispatch(Action::SelectRoom("dm".into()));
    assert!(app.state.mention_groups.is_empty() && app.state.found_members.is_empty());
}

/// The suggestions as they were once worked out: everyone copied, put in
/// order, then matched.
fn copied_suggestions(state: &AppState) -> Vec<Candidate> {
    let Some((sigil, query)) = &state.mention_query else {
        return vec![];
    };
    let (groups, mut people): (Vec<Candidate>, Vec<Candidate>) = state
        .mention_candidates()
        .into_iter()
        .filter(|candidate| candidate.sigil() == *sigil)
        .partition(|candidate| candidate.group);
    if *sigil == '#' {
        return mention::matching(&groups, query, MENTION_SUGGESTIONS)
            .into_iter()
            .cloned()
            .collect();
    }
    let mut wrote = HashMap::new();
    for (ago, message) in state.messages.iter().rev().enumerate() {
        let sender = message.sender.as_str();
        wrote
            .entry(discord::sender_user(sender).unwrap_or(sender))
            .or_insert(ago);
    }
    people.sort_by_cached_key(|person| {
        let id = match person.mention.strip_prefix("<@") {
            Some(id) => id.trim_end_matches('>'),
            None => person.username.as_deref().unwrap_or_default(),
        };
        wrote.get(id).copied().unwrap_or(usize::MAX)
    });
    let people = mention::matching(&people, query, MENTION_SUGGESTIONS);
    let groups = mention::matching(&groups, query, MENTION_GROUPS);
    people.into_iter().chain(groups).cloned().collect()
}

/// `room` open with `count` members, some found by name, messages of a few
/// of them and of one who left, and groups and channels.
fn crowd(room: &str, count: usize) -> Application {
    let names = [
        "Sam", "Sara", "Old Sam", "Zoé", "sa", "Marisa", "🎉", "Bob [x]",
    ];
    let person = |at: usize| ChatMember {
        username: at.is_multiple_of(3).then(|| format!("sammy{at}")),
        color: at.is_multiple_of(4).then_some(0x3498db),
        ..member(
            &format!("{}", 1000 + at),
            &match at / names.len() {
                0 => names[at].to_owned(),
                _ => format!("{} {at}", names[at % names.len()]),
            },
        )
    };
    let mut app = Application::default();
    app.state.selected = Some(room.into());
    app.state.discord_user = Some("1002".into());
    app.state.members = Some(Ok(Arc::new((0..count).map(person).collect())));
    // One of them listed already.
    app.state.found_members = (count - 1..count + 5).map(person).collect();
    app.state.messages = Arc::new(timeline(
        (0..200)
            .map(|at| ChatMessage {
                sender: match at % 5 {
                    0 => discord::sender_id("7777"),
                    kind => discord::sender_id(&format!("{}", 1000 + kind * 8 + at / 50)),
                },
                author: "Sally".into(),
                ..message(&format!("d:{at}"), false)
            })
            .collect(),
    ));
    app.state.mention_groups = (0..20)
        .map(|at| MentionGroup {
            name: format!("{} {at}", ["samples", "Mods"][at % 2]),
            mention: format!("<{}{at}>", if at % 4 < 2 { "@&" } else { "#" }),
            color: None,
            channel: at % 4 >= 2,
            voice: at % 8 == 2,
        })
        .collect();
    app
}

/// An `@` or `#` word suggests the same, in the same order, as with
/// everyone copied and put in order first.
#[test]
fn a_mention_suggests_as_with_everyone_copied() {
    for room in ["discord:10:21", "dm"] {
        for count in [5, 40] {
            let mut app = crowd(room, count);
            for sigil in ['@', '#'] {
                for query in ["", "s", "sa", "SAM", "zoe", "old", "mod", "🎉", "[", "qq"] {
                    app.state.mention_query = Some((sigil, query.into()));
                    assert_eq!(
                        app.state.mention_suggestions(),
                        copied_suggestions(&app.state),
                        "{sigil}{query} in {room}, {count}"
                    );
                }
            }
        }
    }
}

/// The server is searched for the same names as when the suggestions were
/// counted for each, and what was worked out is handed over once.
#[test]
#[cfg(feature = "discord")]
fn typing_a_mention_searches_the_same_names_and_works_them_out_once() {
    let mut app = crowd("discord:10:21", 60);
    let mut searched = HashSet::new();
    let typed = [
        "s", "sa", "sam", "sa", "SA", "zo", "zoe", "ZOE", "q", "qq", "", "q",
    ];
    for query in typed {
        app.state.mention_query = Some(('@', query.into()));
        let known = copied_suggestions(&app.state)
            .iter()
            .filter(|one| !one.group && mention::starts(one, query))
            .count();
        let searches = !query.is_empty()
            && known < MENTION_SUGGESTIONS
            && searched.insert(query.to_lowercase());
        let effects = app.dispatch(Action::MentionQuery(Some(('@', query.into()))));
        let sent = matches!(
            effects.as_slice(),
            [Effect::Backend(Command::Discord(DiscordCommand::SearchMembers { query: sent, .. }))]
                if sent == query
        );
        assert_eq!(sent, searches, "{query:?}");
        assert_eq!(effects.is_empty(), !searches, "{query:?}");
        if let Some(found) = app.take_mentions_found() {
            assert_eq!(found, app.state.mention_suggestions(), "{query:?}");
        } else {
            assert!(!searches, "{query:?}: worked out to know");
        }
        assert!(app.take_mentions_found().is_none(), "handed over once");
    }
    assert!(!searched.is_empty());
    // Left behind, it's never another word's.
    app.dispatch(Action::MentionQuery(Some(('@', "new".into()))));
    app.dispatch(Action::MentionQuery(None));
    assert!(app.take_mentions_found().is_none());
}

/// The search box names the same people, in the same order, as with every
/// person and group copied to be matched.
#[test]
#[cfg(feature = "discord")]
fn the_search_box_names_the_same_people_as_everyone_copied_would() {
    let app = crowd("discord:10:21", 60);
    let copied: Vec<Candidate> = app
        .state
        .mention_candidates()
        .into_iter()
        .filter(|candidate| !candidate.group && candidate.username.is_some())
        .collect();
    let other = |username: &str| Candidate {
        name: "Sam".into(),
        username: Some(username.into()),
        mention: String::new(),
        avatar: None,
        color: None,
        group: false,
        channel: false,
        voice: false,
    };
    assert!(copied.len() > 5);
    let known = copied[2].username.clone().expect("a username");
    let mut found = 0;
    for word in ["", "s", "sa", "SAM", "sammy1", "zoe", "🎉", "x", "nobody"] {
        for other in [None, Some(other("newcomer")), Some(other(&known))] {
            let mut all = copied.clone();
            if let Some(other) = &other
                && !all.iter().any(|one| one.username == other.username)
            {
                all.push(other.clone());
            }
            for most in [1, 3, 100] {
                let was: Vec<Candidate> = mention::matching(&all, word, most)
                    .into_iter()
                    .cloned()
                    .collect();
                found += was.len();
                let now = app.state.people_named(word, most, other.clone());
                assert_eq!(now, was, "{word:?}, at most {most}");
            }
        }
    }
    assert!(found > 0);
}

/// What a letter after an `@` costs with 1,000 members and 200 messages:
/// everyone copied, twice, as it was, and as it is.
#[test]
#[ignore = "measures what a mention costs; run it by name with --ignored --nocapture"]
fn mention_typing_cost() {
    use std::hint::black_box;
    let mut app = crowd("discord:10:21", 1000);
    app.state.mention_query = Some(('@', "sa".into()));
    let was = median(200, || {
        black_box(copied_suggestions(&app.state));
        black_box(copied_suggestions(&app.state));
    });
    let is = median(200, || {
        app.searched.clear();
        black_box(app.dispatch(Action::MentionQuery(Some(('@', "sa".into())))));
        let found = app.take_mentions_found();
        black_box(found.unwrap_or_else(|| app.state.mention_suggestions()));
    });
    eprintln!("`@sa` among 1,000 members (median): as it was {was:?}, as it is {is:?}");
}
