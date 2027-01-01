//! Links BACKCORD opens itself: invites, events, gifts and authorizations.

use super::*;

#[test]
#[cfg(feature = "discord")]
fn a_programs_game_invites_wait_for_the_persons_answer() {
    use crate::{application::MessageAsk, chat::RpcAsk};
    let mut app = discord_server();
    app.state.discord_online = true;
    let asks = |app: &mut Application, id: u64| {
        app.apply(Event::Rpc(RpcAsk::Invites {
            id,
            application: "test-links-invites".into(),
            name: "Factorio".into(),
        }))
    };
    let answered = |effects: &[Effect], id: u64, yes: bool| {
        matches!(effects, [Effect::Backend(Command::Discord(
            DiscordCommand::RpcAnswer { id: answered, answer },
        ))] if *answered == id && answer.is_ok() == yes)
    };
    let effects = asks(&mut app, 7);
    assert!(matches!(effects.as_slice(), [Effect::ShowWindow(None)]));
    assert!(matches!(
        app.state.asked.as_ref().map(|asked| &asked.ask),
        Some(MessageAsk::GameInvites { id: 7, .. })
    ));
    // One question at a time: another program hears no at once.
    let effects = asks(&mut app, 8);
    assert!(answered(&effects, 8, false));
    let effects = app.dispatch(Action::AnswerAboutMessage(false));
    assert!(answered(&effects, 7, false));
    assert!(app.state.asked.is_none());
    asks(&mut app, 9);
    let effects = app.dispatch(Action::AnswerAboutMessage(true));
    assert!(answered(&effects, 9, true));
    // Another conversation opening takes the question away: the program
    // hears no, or its next invites were refused.
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    asks(&mut app, 10);
    let effects = app.dispatch(Action::SelectRoom("discord:10:12".into()));
    assert!(app.state.asked.is_none());
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::RpcAnswer {
            id: 10,
            answer: Err(_)
        }))
    )));
}

#[test]
#[cfg(feature = "discord")]
fn an_activitys_question_never_takes_anothers_place() {
    use crate::application::{ActivityConsent, MessageAsk};
    let mut app = discord_server();
    app.state.discord_online = true;
    let consent = |id: u64| ActivityConsent {
        id,
        account: "1".into(),
        application: "77".into(),
        name: "Putt Party".into(),
        scopes: vec!["identify".into()],
    };
    let shown = |app: &Application| match app.state.asked.as_ref().map(|asked| &asked.ask) {
        Some(MessageAsk::Activity(consent)) => Some(consent.id),
        _ => None,
    };
    // Ids no Activity's own question has here.
    let (first, second) = (u64::MAX, u64::MAX - 1);
    let effects = app.dispatch(Action::AskActivity(consent(first)));
    assert!(matches!(effects.as_slice(), [Effect::ShowWindow(None)]));
    assert!(
        app.dispatch(Action::AskActivity(consent(second)))
            .is_empty()
    );
    assert_eq!(shown(&app), Some(first));
    app.dispatch(Action::WithdrawActivity(Some(second)));
    assert_eq!(shown(&app), Some(first), "another's");
    app.dispatch(Action::WithdrawActivity(Some(first)));
    assert_eq!(shown(&app), None);
    app.dispatch(Action::AskActivity(consent(first)));
    app.dispatch(Action::AnswerAboutMessage(true));
    assert_eq!(shown(&app), None);
}

#[test]
#[cfg(feature = "discord")]
fn discord_links_backcord_cant_show_are_left_to_the_browser() {
    use discord::DiscordRoute;
    let channel = |guild: &str, channel: &str| DiscordRoute::Channel {
        guild: guild.into(),
        channel: channel.into(),
    };
    let user = DiscordRoute::User {
        user: "4242".into(),
    };
    let event = |guild: &str| DiscordRoute::Event {
        guild: guild.into(),
        event: "12".into(),
    };
    let mut app = discord_server();
    let state = &app.state;
    assert!(state.opens_discord_route(&DiscordRoute::Server { guild: "10".into() }));
    assert!(state.opens_discord_route(&channel("10", "11")));
    assert!(
        state.opens_discord_route(&channel("10", "77")),
        "a thread, which opening asks for"
    );
    assert!(state.opens_discord_route(&user));
    assert!(state.opens_discord_route(&event("10")));
    assert!(
        !state.opens_discord_route(&DiscordRoute::Server { guild: "50".into() }),
        "a server the account isn't in"
    );
    assert!(!state.opens_discord_route(&event("50")));
    assert!(!state.opens_discord_route(&channel("50", "51")));
    assert!(
        !state.opens_discord_route(&channel("@me", "77")),
        "an unknown DM"
    );

    app.state.discord_online = false;
    let state = &app.state;
    assert!(state.opens_discord_route(&channel("10", "11")), "listed");
    assert!(!state.opens_discord_route(&channel("10", "77")));
    assert!(!state.opens_discord_route(&user));
    assert!(!state.opens_discord_route(&DiscordRoute::Invite { code: "abc".into() }));
    assert!(
        !state.opens_discord_route(&event("10")),
        "the server is listed, but the event can't be looked up"
    );
}

#[cfg(feature = "discord")]
fn invite_to(code: &str, guild: &str, channel: &str) -> chat::InvitePreview {
    chat::InvitePreview {
        code: code.into(),
        server: format!("discord:{guild}"),
        name: "Builders".into(),
        icon: None,
        room: format!("discord:{guild}:{channel}"),
        channel: "general".into(),
        channel_type: 0,
        voice: false,
        members: Some(42),
        online: Some(7),
        expires: None,
        inviter: None,
        description: None,
        background: None,
        verified: false,
    }
}

#[test]
#[cfg(feature = "discord")]
fn join_a_server_shows_the_invite_and_joins_on_the_click() {
    let mut app = discord_server();
    app.dispatch(Action::OpenJoinServer);
    assert!(
        app.dispatch(Action::FindInvite("two words".into()))
            .is_empty()
    );
    assert!(app.state.join.as_ref().unwrap().error.is_some());

    let effects = app.dispatch(Action::FindInvite(" https://discord.gg/abc ".into()));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::ResolveInvite { code, typed: Some(typed) }))]
            if code == "abc" && typed == " https://discord.gg/abc "
    ));
    let join = app.state.join.clone().unwrap();
    assert!(join.resolving && join.error.is_none());
    // An answer about another invite, typed before, changes nothing.
    app.apply(Event::InviteResolved {
        code: "old".into(),
        result: Ok(invite_to("old", "30", "31")),
    });
    assert!(app.state.join.as_ref().unwrap().preview.is_none());
    app.apply(Event::InviteResolved {
        code: "abc".into(),
        result: Ok(invite_to("abc", "20", "21")),
    });
    let join = app.state.join.clone().unwrap();
    assert!(!join.resolving && !join.member);
    assert_eq!(join.preview.unwrap().name, "Builders");

    let effects = app.dispatch(Action::JoinServer);
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::JoinServer { preview, from_link: false }))]
            if preview.code == "abc"
    ));
    assert!(
        app.dispatch(Action::JoinServer).is_empty(),
        "one join at a time"
    );
    let effects = app.apply(Event::JoinCaptcha {
        code: "abc".into(),
        page: "http://127.0.0.1:1/captcha/x".into(),
    });
    assert!(matches!(effects.as_slice(), [Effect::OpenPage(page)] if page.ends_with("/x")));
    assert!(matches!(
        app.dispatch(Action::OpenJoinCaptcha).as_slice(),
        [Effect::OpenPage(_)]
    ));

    // Joined: the dialog closes, and the invite's channel opens once
    // Discord lists the server.
    app.apply(Event::ServerJoined {
        code: "abc".into(),
        result: Ok(chat::JoinedServer {
            server: "discord:20".into(),
            room: "discord:20:21".into(),
            form: false,
        }),
    });
    assert!(app.state.join.is_none());
    let mut snapshot = backcord_discord::service::Snapshot::clone(app.discord.as_ref().unwrap());
    let joined = backcord_discord::ready::server(&serde_json::json!({
        "id": "20", "owner_id": "99",
        "properties": {"name": "Builders"},
        "roles": [{"id": "20", "name": "@everyone", "position": 0,
                   "permissions": backcord_discord::ready::permission::VIEW_CHANNEL.to_string()}],
        "channels": [{"id": "21", "type": 0, "name": "general", "position": 0}],
    }))
    .unwrap();
    snapshot.servers.push(MarkedServer::from(joined));
    app.apply(discord_event(snapshot));
    assert_eq!(app.state.selected.as_deref(), Some("discord:20:21"));
    assert_eq!(
        app.state.navigation,
        Navigation::Server("discord:20".into())
    );
}

/// An invite to a channel this account can't see opens its server.
#[test]
#[cfg(feature = "discord")]
fn an_invite_whose_channel_never_lists_opens_its_server() {
    let mut app = discord_server();
    app.dispatch(Action::OpenInviteLink("new".into()));
    app.apply(Event::InviteResolved {
        code: "new".into(),
        result: Ok(invite_to("new", "30", "31")),
    });
    app.dispatch(Action::JoinServer);
    app.apply(Event::ServerJoined {
        code: "new".into(),
        result: Ok(chat::JoinedServer {
            server: "discord:30".into(),
            room: "discord:30:31".into(),
            form: false,
        }),
    });
    let mut snapshot = backcord_discord::service::Snapshot::clone(app.discord.as_ref().unwrap());
    let joined = backcord_discord::ready::server(&serde_json::json!({
        "id": "30", "owner_id": "99",
        "properties": {"name": "Builders"},
        "roles": [{"id": "30", "name": "@everyone", "position": 0,
                   "permissions": backcord_discord::ready::permission::VIEW_CHANNEL.to_string()}],
        "channels": [{"id": "32", "type": 0, "name": "general", "position": 0}],
    }))
    .unwrap();
    snapshot.servers.push(MarkedServer::from(joined));
    app.apply(discord_event(snapshot));
    assert_eq!(
        app.state.navigation,
        Navigation::Server("discord:30".into())
    );
    assert!(app.pending_open.is_none(), "nor does it jump there later");
}

#[test]
#[cfg(feature = "discord")]
fn an_invite_link_opens_the_server_or_the_dialog() {
    let mut app = discord_server();
    // A link to a server she's in goes straight there.
    let effects = app.dispatch(Action::OpenInviteLink("in".into()));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::ResolveInvite { typed: None, .. }
        ))]
    ));
    app.apply(Event::InviteResolved {
        code: "in".into(),
        result: Ok(invite_to("in", "10", "13")),
    });
    assert!(app.state.join.is_none());
    assert_eq!(app.state.selected.as_deref(), Some("discord:10:13"));

    // One she isn't in shows it, and Discord's refusal stays in the dialog.
    app.dispatch(Action::OpenInviteLink("new".into()));
    app.apply(Event::InviteResolved {
        code: "new".into(),
        result: Ok(invite_to("new", "30", "31")),
    });
    let effects = app.dispatch(Action::JoinServer);
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::JoinServer {
                from_link: true,
                ..
            }
        ))]
    ));
    app.apply(Event::ServerJoined {
        code: "new".into(),
        result: Err("Couldn't join the server: This server is full.".into()),
    });
    let join = app.state.join.clone().unwrap();
    assert!(!join.joining);
    assert!(join.error.unwrap().ends_with("full."));

    // A server with a form to fill in asks for it, and shows it.
    app.dispatch(Action::JoinServer);
    let effects = app.apply(Event::ServerJoined {
        code: "new".into(),
        result: Ok(chat::JoinedServer {
            server: "discord:30".into(),
            room: "discord:30:31".into(),
            form: true,
        }),
    });
    assert!(app.state.join.is_none());
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::Membership { server, form: true }))
            if server == "discord:30"
    )));
    assert!(app.state.membership.as_ref().unwrap().shown());
}

#[test]
#[cfg(feature = "discord")]
fn the_invites_messages_on_screen_link_to_are_looked_up_once_for_their_cards() {
    use crate::application::InviteCard;
    let looked_up = |effects: &[Effect]| -> Vec<String> {
        effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Backend(Command::Discord(DiscordCommand::ResolveInvite {
                    code,
                    typed: None,
                })) => Some(code.clone()),
                _ => None,
            })
            .collect()
    };
    let visible = |items: &[&str]| Action::VisibleMessages {
        room: "discord:10:11".into(),
        items: items.iter().map(|item| (*item).to_owned()).collect(),
        at_end: false,
    };
    let mut app = discord_server();
    app.dispatch(Action::Open("discord:10:11".into()));
    // Each invite once, three at most, and none in code.
    let mut linking = message("a", false);
    linking.body = "Come to https://discord.gg/abc, again https://discordapp.com/invite/abc \
                    `https://discord.gg/code` https://discord.com/invite/new \
                    https://discord.gg/gone https://discord.gg/fourth"
        .into();
    let mut again = message("b", false);
    again.body = "<https://discord.gg/abc>".into();
    let mut later = message("c", false);
    later.body = "[the server](https://discord.gg/far)".into();
    let effects = app.apply(Event::Timeline {
        room: "discord:10:11".into(),
        messages: timeline(vec![linking, again, later]),
    });
    assert!(looked_up(&effects).is_empty(), "nothing shows yet");
    let effects = app.dispatch(visible(&["a", "b"]));
    assert_eq!(looked_up(&effects), ["abc", "new", "gone"]);
    assert_eq!(
        app.state.invite_cards.get("abc"),
        Some(&InviteCard::Loading)
    );
    assert!(!app.state.invite_cards.contains_key("fourth"));
    // Events and redraws ask nothing again; a message scrolled to asks for
    // its own.
    assert!(
        looked_up(&app.apply(Event::InviteSent {
            user: "2".into(),
            room: "discord:10:11".into(),
            result: Ok(()),
        }))
        .is_empty()
    );
    assert_eq!(looked_up(&app.dispatch(visible(&["a", "c"]))), ["far"]);

    // What Discord answers shows on the cards, and a server's icon is
    // asked for.
    let mut found = invite_to("abc", "10", "13");
    found.icon = Some("https://cdn.discordapp.com/icons/10/abc.png".into());
    let effects = app.apply(Event::InviteResolved {
        code: "abc".into(),
        result: Ok(found.clone()),
    });
    assert_eq!(
        app.state.invite_cards.get("abc"),
        Some(&InviteCard::Found(found))
    );
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::Pictures(urls)))
            if urls.iter().any(|url| url.ends_with("abc.png"))
    )));
    app.apply(Event::InviteResolved {
        code: "gone".into(),
        result: Err("Unknown Invite".into()),
    });
    assert_eq!(
        app.state.invite_cards.get("gone"),
        Some(&InviteCard::Invalid)
    );
    assert!(app.state.join.is_none(), "a card opens no dialog");
    assert!(
        app.dispatch(Action::JoinFromInviteCard("gone".into()))
            .is_empty()
    );

    // The button opens a server she's in, at the invite's channel.
    app.dispatch(Action::JoinFromInviteCard("abc".into()));
    assert_eq!(app.state.selected.as_deref(), Some("discord:10:13"));
    assert!(app.state.join.is_none());

    // Another joins it, Join a Server showing how it goes.
    app.apply(Event::InviteResolved {
        code: "new".into(),
        result: Ok(invite_to("new", "30", "31")),
    });
    let effects = app.dispatch(Action::JoinFromInviteCard("new".into()));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::JoinServer {
            from_link: true,
            preview,
        }))] if preview.code == "new"
    ));
    let join = app.state.join.clone().expect("the dialog");
    assert!(join.joining && join.from_link);
    assert_eq!(
        join.preview.map(|preview| preview.server),
        Some("discord:30".into())
    );

    // Discord refuses: the server is full, which its card says too, and it
    // can be tried again.
    app.apply(Event::ServerJoined {
        code: "new".into(),
        result: Err("Couldn't join the server: This server is full.".into()),
    });
    assert!(matches!(
        app.state.invite_cards.get("new"),
        Some(InviteCard::Full(preview)) if preview.code == "new"
    ));
    assert!(
        app.state
            .join
            .as_ref()
            .is_some_and(|join| join.error.is_some())
    );
    app.state.join = None;
    assert!(
        !app.dispatch(Action::JoinFromInviteCard("new".into()))
            .is_empty()
    );
    // By then it ran out, though the dialog was closed meanwhile.
    app.state.join = None;
    app.apply(Event::ServerJoined {
        code: "new".into(),
        result: Err("Couldn't join the server: This invite is invalid or has expired.".into()),
    });
    assert_eq!(
        app.state.invite_cards.get("new"),
        Some(&InviteCard::Invalid)
    );
}

#[test]
#[cfg(feature = "discord")]
fn the_messages_linked_to_on_screen_are_taken_or_looked_up_once_for_their_cards() {
    use crate::application::MessageCard;
    let looked_up = |effects: &[Effect]| -> Vec<(String, String)> {
        effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Backend(Command::Discord(DiscordCommand::LinkedMessage { room, id })) => {
                    Some((room.clone(), id.clone()))
                }
                _ => None,
            })
            .collect()
    };
    let visible = |items: &[&str]| Action::VisibleMessages {
        room: "discord:10:11".into(),
        items: items.iter().map(|item| (*item).to_owned()).collect(),
        at_end: false,
    };
    let mut app = discord_server();
    app.dispatch(Action::Open("discord:10:11".into()));
    // Two links at most for a message, each once, none in code; one to a
    // message loaded already is taken from the timeline.
    let loaded = Arc::new(message("d:500", false));
    let mut linking = message("a", false);
    linking.body = "See https://discord.com/channels/10/11/500 and \
                    `https://discord.com/channels/10/12/700` \
                    <https://ptb.discord.com/channels/10/12/600> \
                    https://discordapp.com/channels/10/12/600 \
                    https://discord.com/channels/10/12/900"
        .into();
    let mut dm = message("b", false);
    dm.body = "[this](https://canary.discord.com/channels/@me/20/800)".into();
    let mut later = message("c", false);
    later.body = "https://discord.com/channels/10/13/950".into();
    app.apply(Event::Timeline {
        room: "discord:10:11".into(),
        messages: vec![
            loaded.clone(),
            Arc::new(linking),
            Arc::new(dm),
            Arc::new(later),
        ],
    });
    let effects = app.dispatch(visible(&["a", "b"]));
    assert_eq!(
        looked_up(&effects),
        [
            ("discord:10:12".to_owned(), "600".to_owned()),
            ("discord:@me:20".to_owned(), "800".to_owned()),
        ]
    );
    assert!(matches!(
        app.state.message_cards.get("500"),
        Some(MessageCard::Found(found)) if Arc::ptr_eq(found, &loaded)
    ));
    assert_eq!(
        app.state.message_cards.get("600"),
        Some(&MessageCard::Loading)
    );
    assert!(!app.state.message_cards.contains_key("700"), "in code");
    assert!(!app.state.message_cards.contains_key("900"), "a third");
    // Redraws ask nothing again; a message scrolled to asks for its own.
    assert!(looked_up(&app.dispatch(visible(&["a", "b"]))).is_empty());
    assert_eq!(
        looked_up(&app.dispatch(visible(&["a", "c"]))),
        [("discord:10:13".to_owned(), "950".to_owned())]
    );

    // What Discord answers shows on the cards.
    let mut found = message("d:600", false);
    found.body = "The news".into();
    app.apply(Event::LinkedMessage {
        id: "600".into(),
        result: Ok(Some(Box::new(found.clone()))),
    });
    assert!(matches!(
        app.state.message_cards.get("600"),
        Some(MessageCard::Found(shown)) if **shown == found
    ));
    app.apply(Event::LinkedMessage {
        id: "800".into(),
        result: Err("Missing Access".into()),
    });
    app.apply(Event::LinkedMessage {
        id: "950".into(),
        result: Ok(None),
    });
    for gone in ["800", "950"] {
        assert_eq!(
            app.state.message_cards.get(gone),
            Some(&MessageCard::Unavailable),
            "{gone}"
        );
    }
    // One Discord couldn't answer for now isn't kept as gone: it's asked
    // again as it shows again.
    app.state
        .message_cards
        .insert("700".into(), MessageCard::Loading);
    app.apply(Event::LinkedMessage {
        id: "700".into(),
        result: Err(format!("{}error sending request", crate::chat::PASSING)),
    });
    assert!(!app.state.message_cards.contains_key("700"));

    // Turned off, links aren't looked up; turned on again, those on screen
    // are.
    app.dispatch(Action::HideMessageLinks(true));
    let mut newer = message("e", false);
    newer.body = "https://discord.com/channels/10/12/990".into();
    let mut messages = (*app.state.messages).clone();
    messages.push(Arc::new(newer));
    app.apply(Event::Timeline {
        room: "discord:10:11".into(),
        messages,
    });
    assert!(looked_up(&app.dispatch(visible(&["e"]))).is_empty());
    assert_eq!(
        looked_up(&app.dispatch(Action::HideMessageLinks(false))),
        [("discord:10:12".to_owned(), "990".to_owned())]
    );
}

#[test]
#[cfg(feature = "discord")]
fn a_form_asking_for_a_verified_email_waits_for_one() {
    use chat::{MemberField, MemberFieldKind};
    let mut app = discord_server();
    app.dispatch(Action::OpenMembership("discord:30".into()));
    app.apply(Event::Membership {
        server: "discord:30".into(),
        result: Ok(chat::Membership {
            form: vec![MemberField {
                kind: MemberFieldKind::Verification,
                label: String::new(),
                description: None,
                placeholder: None,
                rules: vec![],
                choices: vec![],
                required: true,
            }],
            ..chat::Membership::default()
        }),
    });
    let dialog = app.state.membership.as_mut().unwrap();
    assert_eq!(dialog.step, MembershipStep::Form);
    assert!(!dialog.email_verified && !dialog.form_ready());
    assert!(app.dispatch(Action::SendMemberForm).is_empty());
    app.state.membership.as_mut().unwrap().email_verified = true;
    assert!(matches!(
        app.dispatch(Action::SendMemberForm).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::SendMemberForm { answers, .. }))]
            if answers == &[chat::MemberAnswer::Nothing]
    ));
}

#[test]
#[cfg(feature = "discord")]
fn a_servers_rules_then_questions() {
    use chat::{MemberAnswer, MemberField, MemberFieldKind, MemberOption, MemberQuestion};
    let mut app = discord_server();
    app.dispatch(Action::OpenMembership("discord:30".into()));
    let option = |id: &str| MemberOption {
        id: id.into(),
        title: id.into(),
        description: None,
        emoji: None,
        emoji_picture: None,
        channels: vec![],
        roles: vec![],
    };
    app.apply(Event::Membership {
        server: "discord:30".into(),
        result: Ok(chat::Membership {
            description: None,
            form: vec![MemberField {
                kind: MemberFieldKind::Rules,
                label: "Rules".into(),
                description: None,
                placeholder: None,
                rules: vec!["Be kind".into()],
                choices: vec![],
                required: true,
            }],
            questions: vec![MemberQuestion {
                id: "1".into(),
                title: "Games?".into(),
                single: true,
                required: true,
                dropdown: false,
                options: vec![option("a"), option("b")],
            }],
            chosen: vec![],
            defaults: vec![],
        }),
    });
    let dialog = app.state.membership.clone().unwrap();
    assert_eq!(dialog.step, MembershipStep::Form);
    // Not before the rules are agreed to.
    assert!(app.dispatch(Action::SendMemberForm).is_empty());
    app.dispatch(Action::AnswerMemberField {
        index: 0,
        answer: MemberAnswer::Agreed,
    });
    assert!(matches!(
        app.dispatch(Action::SendMemberForm).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::SendMemberForm { answers, .. }))]
            if answers == &[MemberAnswer::Agreed]
    ));
    app.apply(Event::MemberFormSent {
        server: "discord:30".into(),
        result: Ok(true),
    });
    assert_eq!(
        app.state.membership.as_ref().unwrap().step,
        MembershipStep::Question(0)
    );
    assert!(app.dispatch(Action::FinishOnboarding).is_empty());
    for option in ["a", "b"] {
        app.dispatch(Action::ToggleMemberChoice {
            question: 0,
            option: option.into(),
        });
    }
    // One question of a single choice keeps the last.
    assert_eq!(app.state.membership.as_ref().unwrap().chosen, ["b"]);
    assert!(matches!(
        app.dispatch(Action::FinishOnboarding).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::AnswerOnboarding { chosen, .. }))]
            if chosen == &["b"]
    ));
    app.apply(Event::OnboardingAnswered {
        server: "discord:30".into(),
        result: Ok(()),
    });
    assert!(app.state.membership.is_none());
}

#[test]
#[cfg(feature = "discord")]
fn a_server_just_joined_lists_its_default_channels_and_those_picked() {
    use chat::{MemberOption, MemberQuestion};
    let mut app = discord_server();
    let option = |id: &str, channel: &str| MemberOption {
        id: id.into(),
        title: id.into(),
        description: None,
        emoji: None,
        emoji_picture: None,
        channels: vec![channel.into()],
        roles: vec![],
    };
    let gate = |questions: bool, chosen: &[&str]| chat::Membership {
        questions: if questions {
            vec![MemberQuestion {
                id: "1".into(),
                title: "Games?".into(),
                single: false,
                required: false,
                dropdown: false,
                options: vec![option("a", "12"), option("b", "13")],
            }]
        } else {
            vec![]
        },
        chosen: chosen.iter().map(|id| (*id).to_owned()).collect(),
        defaults: vec!["11".into()],
        ..chat::Membership::default()
    };
    let load = |app: &mut Application, gate| {
        app.apply(Event::Membership {
            server: "discord:10".into(),
            result: Ok(gate),
        })
    };
    // No questions: its default channels alone, at once.
    app.ask_membership("discord:10".into(), false, false);
    assert!(matches!(
        load(&mut app, gate(false, &[])).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::ShowAllChannels { server, flags: 16384, follow }))]
            if server == "discord:10" && *follow == [("11".into(), 4096)]
    ));
    assert!(app.state.membership.is_none());
    // Its questions: those of the choices picked too.
    app.ask_membership("discord:10".into(), false, false);
    assert!(load(&mut app, gate(true, &[])).is_empty());
    app.dispatch(Action::ToggleMemberChoice {
        question: 0,
        option: "b".into(),
    });
    assert!(matches!(
        app.dispatch(Action::FinishOnboarding).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::AnswerOnboarding { follow: Some((16384, follow)), .. }))]
            if *follow == [("11".into(), 4096), ("13".into(), 4096)]
    ));
    // Channels & Roles, in a server that shows every channel: the list
    // stays as it is.
    app.state.membership = None;
    app.dispatch(Action::OpenMembership("discord:10".into()));
    load(&mut app, gate(true, &["a"]));
    app.dispatch(Action::ToggleMemberChoice {
        question: 0,
        option: "b".into(),
    });
    assert!(matches!(
        app.dispatch(Action::FinishOnboarding).as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::AnswerOnboarding { follow: None, .. }
        ))]
    ));
}

#[test]
#[cfg(feature = "discord")]
fn an_application_in_review_can_be_withdrawn() {
    let mut app = discord_server();
    app.dispatch(Action::OpenMembership("discord:30".into()));
    app.apply(Event::Membership {
        server: "discord:30".into(),
        result: Ok(chat::Membership {
            description: None,
            form: vec![chat::MemberField {
                kind: chat::MemberFieldKind::Rules,
                label: "Rules".into(),
                description: None,
                placeholder: None,
                rules: vec!["Be kind".into()],
                choices: vec![],
                required: true,
            }],
            questions: vec![],
            chosen: vec![],
            defaults: vec![],
        }),
    });
    app.dispatch(Action::AnswerMemberField {
        index: 0,
        answer: chat::MemberAnswer::Agreed,
    });
    app.dispatch(Action::SendMemberForm);
    app.apply(Event::MemberFormSent {
        server: "discord:30".into(),
        result: Ok(false),
    });
    let step = |app: &Application| app.state.membership.as_ref().unwrap().step;
    assert_eq!(step(&app), MembershipStep::Waiting);
    // Withdraw asks first; Never Mind goes back.
    assert!(app.dispatch(Action::WithdrawApplication).is_empty());
    app.dispatch(Action::AskWithdraw(true));
    assert_eq!(step(&app), MembershipStep::Withdraw);
    app.dispatch(Action::AskWithdraw(false));
    assert_eq!(step(&app), MembershipStep::Waiting);
    app.dispatch(Action::AskWithdraw(true));
    assert!(matches!(
        app.dispatch(Action::WithdrawApplication).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::WithdrawApplication { server }))]
            if server == "discord:30"
    ));
    app.apply(Event::ApplicationWithdrawn {
        server: "discord:30".into(),
        result: Err("nope".into()),
    });
    assert_eq!(
        app.state.membership.as_ref().unwrap().error.as_deref(),
        Some("nope")
    );
    app.dispatch(Action::WithdrawApplication);
    app.apply(Event::ApplicationWithdrawn {
        server: "discord:30".into(),
        result: Ok(()),
    });
    assert!(app.state.membership.is_none());
}

#[test]
#[cfg(feature = "discord")]
fn the_server_guide_opens_its_channels() {
    let mut app = discord_server();
    assert!(matches!(
        app.dispatch(Action::OpenServerGuide("discord:10".into())).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::ServerGuide { server }))]
            if server == "discord:10"
    ));
    assert!(app.state.server_guide.as_ref().unwrap().loading);
    let guide = chat::ServerGuide {
        welcome: "Hi [@username]".into(),
        authors: vec![],
        actions: vec![chat::GuideAction {
            channel: "11".into(),
            title: "Say hello".into(),
            ..chat::GuideAction::default()
        }],
        resources: vec![],
    };
    app.apply(Event::ServerGuide {
        server: "discord:10".into(),
        result: Ok(Some(guide.clone())),
    });
    let dialog = app.state.server_guide.clone().unwrap();
    assert!(!dialog.loading);
    assert_eq!(dialog.guide, Some(guide.clone()));
    // Discord names its authors a moment later, which changes only them.
    app.apply(Event::ServerGuide {
        server: "discord:10".into(),
        result: Ok(Some(chat::ServerGuide {
            welcome: "Another".into(),
            authors: vec![chat::RoleMember {
                id: "5".into(),
                name: "Bob".into(),
                ..chat::RoleMember::default()
            }],
            ..guide
        })),
    });
    let shown = app
        .state
        .server_guide
        .as_ref()
        .and_then(|dialog| dialog.guide.as_ref())
        .unwrap();
    assert_eq!(
        (shown.welcome.as_str(), shown.authors[0].name.as_str()),
        ("Hi [@username]", "Bob")
    );
    let done = |effects: &[Effect]| {
        effects.iter().any(|effect| {
            matches!(effect, Effect::Backend(Command::Discord(
                DiscordCommand::GuideTaskDone { server, channel }
            )) if server == "discord:10" && channel == "11")
        })
    };
    // A task to visit a channel is done as it opens.
    let effects = app.dispatch(Action::GuideChannel("11".into()));
    assert!(app.state.server_guide.is_none());
    assert!(done(&effects));

    // One to talk there, once a message goes, and once.
    app.dispatch(Action::OpenServerGuide("discord:10".into()));
    app.apply(Event::ServerGuide {
        server: "discord:10".into(),
        result: Ok(Some(chat::ServerGuide {
            actions: vec![chat::GuideAction {
                channel: "11".into(),
                chat: true,
                ..chat::GuideAction::default()
            }],
            ..chat::ServerGuide::default()
        })),
    });
    let effects = app.dispatch(Action::GuideChannel("11".into()));
    assert!(!done(&effects));
    assert_eq!(app.state.guide_task.as_deref(), Some("discord:10:11"));
    let mut sent = vec![Effect::Backend(Command::Send {
        room: "discord:10:11".into(),
        body: "Hi".into(),
        reply: None,
        options: chat::SendOptions::default(),
        files: vec![],
    })];
    app.guide_talked("discord:10:12", &mut sent);
    assert!(!done(&sent), "elsewhere");
    app.guide_talked("discord:10:11", &mut sent);
    assert!(done(&sent) && app.state.guide_task.is_none());
}

/// What a server asks, its guide, an event's link and the cards under
/// messages don't wait for good once the backend stopped.
#[test]
#[cfg(feature = "discord")]
fn the_backend_stopping_ends_what_a_servers_dialogs_and_link_cards_wait_for() {
    use crate::application::{EventCard, MessageCard};
    let mut app = discord_server();
    app.dispatch(Action::OpenMembership("discord:10".into()));
    app.dispatch(Action::OpenServerGuide("discord:10".into()));
    app.dispatch(Action::OpenEventLink {
        guild: "10".into(),
        event: "11".into(),
    });
    app.state
        .event_cards
        .insert("11".into(), EventCard::Loading);
    app.state
        .message_cards
        .insert("700".into(), MessageCard::Loading);
    app.stopped();
    let membership = app.state.membership.as_ref().unwrap();
    assert!(!membership.loading);
    assert_eq!(membership.error.as_deref(), Some(STOPPED));
    let guide = app.state.server_guide.as_ref().unwrap();
    assert!(!guide.loading);
    assert_eq!(guide.error.as_deref(), Some(STOPPED));
    let event = app.state.scheduled_event.as_ref().unwrap();
    assert!(!event.resolving && !event.marking);
    assert_eq!(event.error.as_deref(), Some(STOPPED));
    // The links are asked about again as they show.
    assert!(app.state.event_cards.is_empty() && app.state.message_cards.is_empty());

    // Asked as a server was joined, it never showed: it goes unsaid.
    let mut app = discord_server();
    app.ask_membership("discord:10".into(), false, false);
    app.stopped();
    assert!(app.state.membership.is_none());
}

#[test]
#[cfg(feature = "discord")]
fn an_unknown_invite_says_so() {
    let mut app = discord_server();
    app.dispatch(Action::OpenJoinServer);
    app.dispatch(Action::FindInvite("gone".into()));
    app.apply(Event::InviteResolved {
        code: "gone".into(),
        result: Err("This invite is invalid or has expired.".into()),
    });
    let join = app.state.join.clone().unwrap();
    assert!(join.preview.is_none() && !join.resolving);
    assert_eq!(
        join.error.as_deref(),
        Some("This invite is invalid or has expired.")
    );
}

#[test]
#[cfg(feature = "discord")]
fn an_event_link_shows_the_event_and_marks_interest_on_the_click() {
    let event = |interested: bool, over: bool| chat::EventPreview {
        event: "11".into(),
        guild: "10".into(),
        name: "Alien meetup".into(),
        description: Some("Aliens only!".into()),
        starts_at: 1_800_000_000,
        ends_at: None,
        room: Some("discord:10:13".into()),
        location: None,
        creator: Some("Dziurwa".into()),
        interested_count: Some(7),
        active: false,
        over,
        interested,
    };
    let mut app = discord_server();
    let effects = app.dispatch(Action::OpenEventLink {
        guild: "10".into(),
        event: "11".into(),
    });
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::ResolveEvent { guild, event }))]
            if guild == "10" && event == "11"
    ));
    assert!(app.state.scheduled_event.as_ref().unwrap().resolving);
    // Interest changes only from the click, once the event shows.
    assert!(app.dispatch(Action::ToggleEventInterest).is_empty());
    app.apply(Event::EventResolved {
        event: "other".into(),
        result: Ok(event(false, false)),
    });
    assert!(
        app.state
            .scheduled_event
            .as_ref()
            .unwrap()
            .preview
            .is_none()
    );
    app.apply(Event::EventResolved {
        event: "11".into(),
        result: Ok(event(false, false)),
    });
    let shown = app.state.scheduled_event.clone().unwrap();
    assert!(!shown.resolving);
    assert_eq!(shown.preview.unwrap().name, "Alien meetup");

    let effects = app.dispatch(Action::ToggleEventInterest);
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::SetEventInterest { preview, interested: true }))]
            if preview.event == "11"
    ));
    assert!(
        app.dispatch(Action::ToggleEventInterest).is_empty(),
        "one change at a time"
    );
    app.apply(Event::EventInterestSet {
        event: "11".into(),
        interested: true,
        result: Ok(()),
    });
    let shown = app.state.scheduled_event.clone().unwrap();
    let preview = shown.preview.unwrap();
    assert!(preview.interested && !shown.marking);
    assert_eq!(preview.interested_count, Some(8));

    // And back again, on the next click.
    let effects = app.dispatch(Action::ToggleEventInterest);
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::SetEventInterest {
                interested: false,
                ..
            }
        ))]
    ));
    app.apply(Event::EventInterestSet {
        event: "11".into(),
        interested: false,
        result: Ok(()),
    });
    let preview = app.state.scheduled_event.clone().unwrap().preview.unwrap();
    assert!(!preview.interested);
    assert_eq!(preview.interested_count, Some(7));

    // An event that's over offers no change, and Discord's refusal to
    // show one stays in the dialog.
    app.dispatch(Action::OpenEventLink {
        guild: "10".into(),
        event: "11".into(),
    });
    app.apply(Event::EventResolved {
        event: "11".into(),
        result: Ok(event(false, true)),
    });
    assert!(app.dispatch(Action::ToggleEventInterest).is_empty());
    app.dispatch(Action::OpenEventLink {
        guild: "10".into(),
        event: "gone".into(),
    });
    app.apply(Event::EventResolved {
        event: "gone".into(),
        result: Err("Unknown Guild Scheduled Event".into()),
    });
    let shown = app.state.scheduled_event.clone().unwrap();
    assert!(shown.preview.is_none() && !shown.resolving);
    assert_eq!(
        shown.error.as_deref(),
        Some("Unknown Guild Scheduled Event")
    );
}

#[test]
#[cfg(feature = "discord")]
fn an_event_linked_in_a_message_has_a_card_that_marks_interest() {
    use crate::application::EventCard;
    let resolved = |effects: &[Effect]| -> Vec<String> {
        effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Backend(Command::Discord(DiscordCommand::ResolveEvent {
                    guild,
                    event,
                })) if guild == "10" => Some(event.clone()),
                _ => None,
            })
            .collect()
    };
    let mut app = discord_server();
    app.dispatch(Action::Open("discord:10:11".into()));
    let mut linking = message("a", false);
    linking.body = "https://discord.com/events/10/11 and https://discord.com/events/10/12 \
                    `https://discord.com/events/10/13`"
        .into();
    app.apply(Event::Timeline {
        room: "discord:10:11".into(),
        messages: timeline(vec![linking]),
    });
    let visible = || Action::VisibleMessages {
        room: "discord:10:11".into(),
        items: vec!["a".into()],
        at_end: false,
    };
    assert_eq!(resolved(&app.dispatch(visible())), ["11", "12"]);
    assert_eq!(app.state.event_cards.get("11"), Some(&EventCard::Loading));
    app.apply(Event::EventResolved {
        event: "11".into(),
        result: Ok(chat::EventPreview {
            event: "11".into(),
            guild: "10".into(),
            name: "Alien meetup".into(),
            description: None,
            starts_at: 1_800_000_000,
            ends_at: None,
            room: Some("discord:10:13".into()),
            location: None,
            creator: None,
            interested_count: Some(7),
            active: false,
            over: false,
            interested: false,
        }),
    });
    app.apply(Event::EventResolved {
        event: "12".into(),
        result: Err("Unknown Guild Scheduled Event".into()),
    });
    assert_eq!(
        app.state.event_cards.get("12"),
        Some(&EventCard::Unavailable)
    );
    assert!(
        app.state.scheduled_event.is_none(),
        "a card opens no dialog"
    );
    // Interested, once at a time; the card shows it once Discord took it.
    let toggle = || Action::ToggleEventCard("11".into());
    assert!(matches!(
        app.dispatch(toggle()).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::SetEventInterest { preview, interested: true }))]
            if preview.event == "11"
    ));
    assert!(app.dispatch(toggle()).is_empty());
    app.apply(Event::EventInterestSet {
        event: "11".into(),
        interested: true,
        result: Ok(()),
    });
    let Some(EventCard::Found { preview, marking }) = app.state.event_cards.get("11") else {
        panic!("no card");
    };
    assert!(preview.interested && !marking);
    assert_eq!(preview.interested_count, Some(8));
}

#[test]
#[cfg(feature = "discord")]
fn a_gift_link_shows_the_gift_and_redeems_on_the_click() {
    let gift = |redeemed: bool, spent: bool| chat::GiftPreview {
        name: "Nitro".into(),
        plan: Some("Nitro Monthly".into()),
        gifter: Some("Gift Giver".into()),
        redeemed,
        spent,
        in_discord: false,
    };
    let code = "2CG6SV9QtRxerJTgCYNDnU7M";
    let mut app = discord_server();
    let effects = app.dispatch(Action::OpenGiftLink(code.into()));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::ResolveGift { code: asked }))]
            if asked == code
    ));
    assert!(app.state.gift.as_ref().unwrap().resolving);
    // Redeeming before the gift shows, or from looking it up, never
    // happens; only the click does it.
    assert!(app.dispatch(Action::RedeemGift).is_empty());
    app.apply(Event::GiftResolved {
        code: "other".into(),
        result: Ok(gift(false, false)),
    });
    assert!(app.state.gift.as_ref().unwrap().preview.is_none());
    app.apply(Event::GiftResolved {
        code: code.into(),
        result: Ok(gift(false, false)),
    });
    let shown = app.state.gift.clone().unwrap();
    assert!(!shown.resolving && !shown.redeemed);
    assert_eq!(shown.preview.unwrap().name, "Nitro");

    let effects = app.dispatch(Action::RedeemGift);
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::RedeemGift { code: redeemed, .. }))]
            if redeemed == code
    ));
    assert!(
        app.dispatch(Action::RedeemGift).is_empty(),
        "one redemption at a time"
    );
    app.apply(Event::GiftRedeemed {
        code: code.into(),
        result: Ok(()),
    });
    let shown = app.state.gift.clone().unwrap();
    assert!(shown.redeemed && app.state.redeeming_gifts.is_empty());
    assert!(shown.preview.unwrap().redeemed);
    assert!(app.dispatch(Action::RedeemGift).is_empty(), "and not twice");

    // A gift this account redeemed, or anyone used up, shows but offers
    // nothing to redeem.
    for preview in [gift(true, false), gift(false, true)] {
        app.dispatch(Action::OpenGiftLink(code.into()));
        app.apply(Event::GiftResolved {
            code: code.into(),
            result: Ok(preview),
        });
        assert!(app.dispatch(Action::RedeemGift).is_empty());
    }

    // Discord's refusal stays in the dialog.
    app.dispatch(Action::OpenGiftLink("gone".into()));
    app.apply(Event::GiftResolved {
        code: "gone".into(),
        result: Err("Unknown Gift Code".into()),
    });
    let shown = app.state.gift.clone().unwrap();
    assert!(shown.preview.is_none() && !shown.resolving);
    assert_eq!(shown.error.as_deref(), Some("Unknown Gift Code"));
}

#[test]
#[cfg(feature = "discord")]
fn a_gift_only_discord_can_redeem_opens_in_the_browser() {
    let mut app = discord_server();
    app.dispatch(Action::OpenGiftLink("AbCdEfGhIjKlMnOp".into()));
    app.apply(Event::GiftResolved {
        code: "AbCdEfGhIjKlMnOp".into(),
        result: Ok(chat::GiftPreview {
            name: "Nitro".into(),
            plan: None,
            gifter: None,
            redeemed: false,
            spent: false,
            in_discord: true,
        }),
    });
    assert!(app.dispatch(Action::RedeemGift).is_empty());
    assert!(matches!(
        app.dispatch(Action::OpenGiftInBrowser).as_slice(),
        [Effect::OpenPage(page)] if page == "https://discord.com/gifts/AbCdEfGhIjKlMnOp"
    ));
    assert!(app.state.gift.is_none());
}

#[test]
#[cfg(feature = "discord")]
fn a_gift_closed_while_redeeming_shows_the_answer_when_opened_again() {
    let gift = || chat::GiftPreview {
        name: "Nitro".into(),
        plan: None,
        gifter: None,
        redeemed: false,
        spent: false,
        in_discord: false,
    };
    let code = "2CG6SV9QtRxerJTgCYNDnU7M";
    let mut app = discord_server();
    let open = |app: &mut Application| {
        app.dispatch(Action::OpenGiftLink(code.into()));
        app.apply(Event::GiftResolved {
            code: code.into(),
            result: Ok(gift()),
        });
    };
    open(&mut app);
    assert_eq!(app.dispatch(Action::RedeemGift).len(), 1);
    app.dispatch(Action::CloseGift);

    // Opened again before Discord answers, and looked up before it does:
    // the gift is still redeeming, so it isn't redeemed a second time.
    open(&mut app);
    assert_eq!(app.state.redeeming_gifts, [code]);
    assert!(app.dispatch(Action::RedeemGift).is_empty());
    app.apply(Event::GiftRedeemed {
        code: code.into(),
        result: Ok(()),
    });
    let shown = app.state.gift.clone().unwrap();
    assert!(shown.redeemed && shown.preview.unwrap().redeemed);
    assert!(app.state.redeeming_gifts.is_empty());

    // A refusal reaches the reopened dialog too, and the gift can be
    // tried again.
    open(&mut app);
    app.dispatch(Action::RedeemGift);
    app.dispatch(Action::CloseGift);
    app.dispatch(Action::OpenGiftLink(code.into()));
    app.apply(Event::GiftRedeemed {
        code: code.into(),
        result: Err("Couldn't redeem the gift".into()),
    });
    let shown = app.state.gift.clone().unwrap();
    assert_eq!(shown.error.as_deref(), Some("Couldn't redeem the gift"));
    app.apply(Event::GiftResolved {
        code: code.into(),
        result: Ok(gift()),
    });
    assert_eq!(app.dispatch(Action::RedeemGift).len(), 1);
}

#[test]
#[cfg(feature = "discord")]
fn an_authorization_link_shows_the_app_and_authorizes_on_the_click() {
    let bot_preview = |locked: bool| chat::OAuthPreview {
        query: "client_id=157730590492196864&scope=bot&permissions=2048&guild_id=10".into(),
        name: "Alien App".into(),
        about: Some("Beams messages up.".into()),
        icon: None,
        bot: Some("Alien App".into()),
        wants: vec!["Add a bot to a server"],
        permissions: Some(2048),
        controls_client: false,
        authorized: false,
        redirect: None,
        guild_install: true,
        guild_locked: locked,
        wanted_guild: Some("10".into()),
        guilds: vec![
            chat::OAuthGuild {
                id: "10".into(),
                name: "Server".into(),
                icon: None,
                can_add: true,
            },
            chat::OAuthGuild {
                id: "20".into(),
                name: "Builders".into(),
                icon: None,
                can_add: true,
            },
            chat::OAuthGuild {
                id: "30".into(),
                name: "Elsewhere".into(),
                icon: None,
                can_add: false,
            },
        ],
    };
    let query = "client_id=157730590492196864&scope=bot&permissions=2048&guild_id=10";
    let mut app = discord_server();
    let effects = app.dispatch(Action::OpenOAuthLink(query.into()));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::ResolveOAuth { query: sent }))]
            if sent == query
    ));
    // Authorizing before the app shows, or from looking it up, never
    // happens; only the click does it.
    assert!(app.dispatch(Action::AuthorizeOAuth).is_empty());
    app.apply(Event::OAuthResolved {
        query: query.into(),
        result: Ok(bot_preview(false)),
    });
    let shown = app.state.oauth.clone().unwrap();
    assert!(!shown.resolving);
    assert_eq!(
        shown.guild.as_deref(),
        Some("10"),
        "the link's server first"
    );
    // Another managed server can be picked; one she doesn't manage can't.
    app.dispatch(Action::ChooseOAuthGuild("30".into()));
    assert_eq!(
        app.state.oauth.as_ref().unwrap().guild.as_deref(),
        Some("10")
    );
    app.dispatch(Action::ChooseOAuthGuild("20".into()));
    assert_eq!(
        app.state.oauth.as_ref().unwrap().guild.as_deref(),
        Some("20")
    );

    let effects = app.dispatch(Action::AuthorizeOAuth);
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::AuthorizeOAuth { guild: Some(guild), .. }))]
            if guild == "20"
    ));
    assert!(
        app.dispatch(Action::AuthorizeOAuth).is_empty(),
        "once at a time"
    );
    app.apply(Event::OAuthAuthorized {
        query: query.into(),
        result: Ok("https://discord.com/channels/@me".into()),
    });
    let shown = app.state.oauth.clone().unwrap();
    assert!(shown.done && !shown.authorizing);

    // A link that locks its server keeps it, whatever is picked.
    app.dispatch(Action::OpenOAuthLink(query.into()));
    app.apply(Event::OAuthResolved {
        query: query.into(),
        result: Ok(bot_preview(true)),
    });
    app.dispatch(Action::ChooseOAuthGuild("20".into()));
    assert_eq!(
        app.state.oauth.as_ref().unwrap().guild.as_deref(),
        Some("10")
    );

    // A sign-in flow sends her on to the app's own address, with its code.
    let sign_in = "response_type=code&client_id=157730590492196864&scope=identify";
    app.dispatch(Action::OpenOAuthLink(sign_in.into()));
    app.apply(Event::OAuthResolved {
        query: sign_in.into(),
        result: Ok(chat::OAuthPreview {
            query: sign_in.into(),
            guild_install: false,
            guilds: vec![],
            wanted_guild: None,
            ..bot_preview(false)
        }),
    });
    app.dispatch(Action::AuthorizeOAuth);
    let effects = app.apply(Event::OAuthAuthorized {
        query: sign_in.into(),
        result: Ok("https://nicememe.website/?code=fake".into()),
    });
    assert!(matches!(
        effects.as_slice(),
        [Effect::OpenPage(page)] if page == "https://nicememe.website/?code=fake"
    ));
    assert!(app.state.oauth.is_none());

    // Discord's refusal stays in the dialog.
    app.dispatch(Action::OpenOAuthLink(query.into()));
    app.apply(Event::OAuthResolved {
        query: query.into(),
        result: Err("Unknown Application".into()),
    });
    let shown = app.state.oauth.clone().unwrap();
    assert!(shown.preview.is_none() && !shown.resolving);
    assert_eq!(shown.error.as_deref(), Some("Unknown Application"));

    // A link locked to a server she can't add apps to is refused, never
    // moved to another server.
    let locked_elsewhere =
        "client_id=157730590492196864&scope=bot&guild_id=30&disable_guild_select=true";
    app.dispatch(Action::OpenOAuthLink(locked_elsewhere.into()));
    app.apply(Event::OAuthResolved {
        query: locked_elsewhere.into(),
        result: Ok(chat::OAuthPreview {
            query: locked_elsewhere.into(),
            wanted_guild: Some("30".into()),
            ..bot_preview(true)
        }),
    });
    let shown = app.state.oauth.clone().unwrap();
    assert_eq!(shown.guild, None);
    assert!(shown.error.is_some());
    app.dispatch(Action::ChooseOAuthGuild("10".into()));
    assert_eq!(app.state.oauth.as_ref().unwrap().guild, None);
    assert!(app.dispatch(Action::AuthorizeOAuth).is_empty());
}

#[test]
#[cfg(feature = "discord")]
fn an_authorization_never_opens_an_address_that_isnt_a_web_page() {
    let sign_in = "response_type=code&client_id=157730590492196864&scope=identify";
    for next in [
        "myapp://cb?code=x",
        "file:///etc/passwd",
        "javascript:alert(1)",
        "https://discord.com@evil.example/?code=x",
    ] {
        let mut app = discord_server();
        app.dispatch(Action::OpenOAuthLink(sign_in.into()));
        app.apply(Event::OAuthResolved {
            query: sign_in.into(),
            result: Ok(chat::OAuthPreview {
                query: sign_in.into(),
                name: "Alien App".into(),
                about: None,
                icon: None,
                bot: None,
                wants: vec!["Access your username, avatar, and banner"],
                permissions: None,
                controls_client: false,
                authorized: false,
                redirect: Some("myapp://cb".into()),
                guild_install: false,
                guild_locked: false,
                wanted_guild: None,
                guilds: vec![],
            }),
        });
        app.dispatch(Action::AuthorizeOAuth);
        let effects = app.apply(Event::OAuthAuthorized {
            query: sign_in.into(),
            result: Ok(next.into()),
        });
        assert!(effects.is_empty(), "{next}");
        let shown = app.state.oauth.clone().unwrap();
        assert!(shown.done, "{next}");
        assert_eq!(shown.next.as_deref(), Some(next), "shown to copy");
    }
}

#[test]
#[cfg(feature = "discord")]
fn explore_servers_finds_sorts_and_joins_by_the_public_invite() {
    use super::super::{ExploreJoin, ExploreSort};
    let mut app = discord_server();
    let effects = app.dispatch(Action::OpenExplore);
    assert_eq!(effects.len(), 2, "its first two pages");
    let server = |guild: &str, name: &str, online: u64, tag: &str| chat::ExploreServer {
        guild: guild.into(),
        name: name.into(),
        icon: None,
        description: "Una community".into(),
        tags: vec![tag.into()],
        online: Some(online),
    };
    app.apply(Event::ExplorePage {
        source: 0,
        result: Ok(vec![
            server("30", "Zeta", 5, "chill"),
            server("10", "Alfa", 50, "gaming"),
        ]),
        saved: false,
    });
    app.apply(Event::ExplorePage {
        source: 1,
        result: Ok(vec![
            server("30", "Zeta", 5, "chill"),
            server("40", "Beta", 20, "anime"),
        ]),
        saved: true,
    });
    let explore = app.state.explore.clone().unwrap();
    assert!(!explore.loading);
    assert!(explore.saved, "a page kept from before says so");
    assert_eq!(explore.servers.len(), 3, "each server once");
    let names = |app: &Application| -> Vec<String> {
        let explore = app.state.explore.as_ref().unwrap();
        explore
            .shown()
            .iter()
            .map(|server| server.name.clone())
            .collect()
    };
    assert_eq!(
        names(&app),
        ["Alfa", "Beta", "Zeta"],
        "the most online first"
    );
    app.dispatch(Action::ExploreSort(ExploreSort::Online));
    assert_eq!(names(&app), ["Zeta", "Beta", "Alfa"]);
    app.dispatch(Action::ExploreSort(ExploreSort::Name));
    assert_eq!(names(&app), ["Alfa", "Beta", "Zeta"]);
    app.dispatch(Action::ExploreSearch("ANIME".into()));
    assert_eq!(names(&app), ["Beta"], "by tag");
    app.dispatch(Action::ExploreSearch(String::new()));
    app.dispatch(Action::ExploreExpand("40".into()));
    assert!(app.state.explore.as_ref().unwrap().expanded.contains("40"));

    // A server this account is in opens.
    assert!(app.explored_member("10").is_some());
    app.dispatch(Action::ExploreJoin("10".into()));
    assert!(app.state.explore.is_none());

    app.dispatch(Action::OpenExplore);
    app.apply(Event::ExplorePage {
        source: 0,
        result: Ok(vec![server("40", "Beta", 20, "anime")]),
        saved: false,
    });
    // Without a public invite, DISBOARD's check in the browser.
    app.dispatch(Action::ExploreJoin("40".into()));
    app.apply(Event::ExploreInvite {
        guild: "40".into(),
        result: Ok(None),
    });
    assert_eq!(
        app.state.explore.as_ref().unwrap().joining["40"],
        ExploreJoin::NoInvite
    );
    assert!(matches!(
        app.dispatch(Action::ExploreInBrowser("40".into())).as_slice(),
        [Effect::OpenPage(page)] if page == "https://disboard.org/it/server/join/40"
    ));

    // With one, it's looked up and joined unseen, then opened.
    app.state.explore.as_mut().unwrap().joining.clear();
    assert!(matches!(
        app.dispatch(Action::ExploreJoin("40".into())).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::ExploreInvite { guild }))] if guild == "40"
    ));
    let effects = app.apply(Event::ExploreInvite {
        guild: "40".into(),
        result: Ok(Some("beta".into())),
    });
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::ResolveInvite { code, .. }))] if code == "beta"
    ));
    let effects = app.apply(Event::InviteResolved {
        code: "beta".into(),
        result: Ok(invite_to("beta", "40", "41")),
    });
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::JoinServer { .. }
        ))]
    ));
    app.apply(Event::ServerJoined {
        code: "beta".into(),
        result: Err("Couldn't join the server: This server is full.".into()),
    });
    assert!(app.state.join.is_none());
    assert!(matches!(
        &app.state.explore.as_ref().unwrap().joining["40"],
        ExploreJoin::Failed(error) if error.ends_with("full.")
    ));

    // Closed while a join waits for its captcha, it lets go of the join.
    app.dispatch(Action::ExploreJoin("40".into()));
    app.apply(Event::ExploreInvite {
        guild: "40".into(),
        result: Ok(Some("beta".into())),
    });
    app.apply(Event::InviteResolved {
        code: "beta".into(),
        result: Ok(invite_to("beta", "40", "41")),
    });
    app.apply(Event::JoinCaptcha {
        code: "beta".into(),
        page: "http://127.0.0.1:1/".into(),
    });
    assert!(app.state.join.is_some());
    app.dispatch(Action::CloseExplore);
    assert!(app.state.join.is_none());
}

#[test]
#[cfg(feature = "discord")]
fn the_quick_switcher_goes_where_a_pasted_discord_link_does() {
    use crate::application::{SWITCHER_LINK, SwitcherLink};
    let mut app = discord_server();
    app.dispatch(Action::ToggleSwitcher);
    let link = |app: &mut Application, written: &str| {
        let effects = app.dispatch(Action::SearchSwitcher(written.into()));
        let link = app.state.switcher_link();
        let searched = effects.iter().any(|effect| {
            matches!(
                effect,
                Effect::Backend(Command::Discord(DiscordCommand::SwitcherPeople { .. }))
            )
        });
        assert!(
            link.is_none() || !searched,
            "no one is searched for by a link"
        );
        link
    };
    let message = Some(SwitcherLink::Message {
        room: "discord:10:11".into(),
        item: "d:99".into(),
    });
    for written in [
        "https://discord.com/channels/10/11/99",
        "ptb.discord.com/channels/10/11/99",
        " https://canary.discord.com/channels/10/11/99 ",
        "https://discordapp.com/channels/10/11/99",
    ] {
        assert_eq!(link(&mut app, written), message, "{written}");
        assert!(app.state.switcher_places().is_empty(), "{written}");
    }
    for written in ["discord.gg/abc", "https://discord.com/invite/abc"] {
        assert_eq!(
            link(&mut app, written),
            Some(SwitcherLink::Invite("abc".into())),
            "{written}"
        );
    }
    assert_eq!(
        link(&mut app, "https://discord.com/channels/10/11"),
        Some(SwitcherLink::Channel("discord:10:11".into()))
    );
    assert_eq!(
        link(&mut app, "https://discord.com/channels/50/51/52"),
        Some(SwitcherLink::NoAccess),
        "a server the account isn't in"
    );
    assert_eq!(link(&mut app, "general"), None);
    assert_eq!(
        link(&mut app, "https://example.com/channels/10/11/99"),
        None
    );

    // Enter goes there and closes it: a message opens on it.
    link(&mut app, "https://discord.com/channels/10/11/99");
    let effects = app.dispatch(Action::SwitchTo(SWITCHER_LINK.into()));
    assert!(app.state.switcher.is_none());
    assert_eq!(app.state.selected.as_deref(), Some("discord:10:11"));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Around { room, item }) if room == "discord:10:11" && item == "d:99"
    )));
    // An invite opens as one clicked does.
    app.dispatch(Action::ToggleSwitcher);
    link(&mut app, "discord.gg/abc");
    let effects = app.dispatch(Action::SwitchTo(SWITCHER_LINK.into()));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::ResolveInvite { .. }))
    )));
    // Offline, an invite can't be looked up, so it's no link.
    app.state.discord_online = false;
    app.dispatch(Action::ToggleSwitcher);
    assert_eq!(link(&mut app, "discord.gg/abc"), None);
}

/// An attachment whose link ran out is used by a new one Discord signs, for
/// what was asked; any other as it is.
#[test]
#[cfg(feature = "discord")]
fn an_attachment_whose_link_ran_out_is_signed_anew_to_open() {
    let mut app = discord_server();
    let old = "https://cdn.discordapp.com/attachments/1/2/a.png?ex=1&is=2&hm=3";
    let effects = app.dispatch(Action::AttachmentLink(old.into(), chat::LinkUse::Copy));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::AttachmentLink(url, chat::LinkUse::Copy)))
            if url == old
    )));
    let new = "https://cdn.discordapp.com/attachments/1/2/a.png?ex=ffffffff&is=2&hm=4";
    let used = |effects: &[Effect], wanted: chat::LinkUse| {
        effects.iter().any(|effect| {
            matches!(effect, Effect::AttachmentLink(link, to) if link == new && *to == wanted)
        })
    };
    let copy = chat::LinkUse::Copy;
    assert!(used(
        &app.apply(Event::AttachmentLink(new.into(), copy)),
        copy
    ));
    let search = chat::LinkUse::Search(1);
    assert!(used(
        &app.dispatch(Action::AttachmentLink(new.into(), search)),
        search
    ));
}
