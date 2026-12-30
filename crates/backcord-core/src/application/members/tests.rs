use super::{
    fixture::{member_server as server, with_clubs},
    *,
};
use MenuChoice::*;

const SERVER: &str = "discord:10";
const GENERAL: &str = "discord:10:11";

fn staff() -> Application {
    server(&["30"])
}

#[test]
fn a_member_below_gets_every_choice_in_discords_order() {
    let app = staff();
    assert_eq!(
        app.person_choices("4"),
        [
            Profile,
            Mention,
            Message,
            Call,
            AddNote,
            AddNickname,
            ServerNickname,
            Unfriend,
            Ignore,
            Block,
            ReportUser,
            Roles,
            ModView,
            // Out of voice: waiting for them to join.
            ServerMute,
            ServerDeafen,
            Timeout,
            RemoveTimeout,
            Kick,
            Ban,
            CopyId
        ]
    );
}

#[test]
fn nobody_acts_on_those_above_them_or_the_owner() {
    let app = staff();
    // Server mute and deafen go by the permission alone, as in voice.
    let personal = [
        Profile,
        Mention,
        Message,
        Call,
        AddNote,
        AddFriend,
        Ignore,
        Block,
        ReportUser,
        Roles,
        ModView,
        ServerMute,
        ServerDeafen,
        CopyId,
    ];
    assert_eq!(app.person_choices("3"), personal, "Cara, a Lead");
    assert_eq!(app.person_choices("99"), personal, "Owen, the owner");
    // An equal: Staff can't act on Staff.
    let app = server(&["40"]);
    assert_eq!(
        app.person_choices("3"),
        [
            Profile, Mention, Message, Call, AddNote, AddFriend, Ignore, Block, ReportUser, CopyId
        ],
        "Leads may do nothing, to another Lead"
    );
}

#[test]
fn a_timeouts_own_length_is_read_in_either_language_up_to_28_days() {
    assert_eq!(timeout_length("90s"), Some(90));
    assert_eq!(
        timeout_length("45"),
        Some(45 * 60),
        "a bare number is minutes"
    );
    assert_eq!(timeout_length("2h 30m"), Some(2 * 3600 + 30 * 60));
    assert_eq!(timeout_length("1 ora, 15 minuti"), Some(3600 + 15 * 60));
    assert_eq!(timeout_length("3g"), Some(3 * 24 * 3600));
    assert_eq!(timeout_length("3 Days"), Some(3 * 24 * 3600));
    assert_eq!(timeout_length("4w"), Some(LONGEST_TIMEOUT));
    for wrong in ["", "0m", "29d", "2x", "h", "99999999999999999999"] {
        assert_eq!(timeout_length(wrong), None, "{wrong}");
    }
}

#[test]
fn administrators_are_never_timed_out_and_a_timeout_can_end() {
    let app = staff();
    let gus = app.person_choices("6");
    assert!(gus.ends_with(&[Kick, Ban, CopyId]), "{gus:?}");
    let hal = app.person_choices("7");
    assert!(
        hal.ends_with(&[RemoveTimeout, Kick, Ban, CopyId]),
        "{hal:?}"
    );
}

#[test]
fn ones_own_entry_has_no_friend_or_moderation_choices() {
    // Her own nickname is in her per-server profile, as Discord's menu
    // has it, whether or not she may change it.
    assert_eq!(
        staff().person_choices("1"),
        [Profile, EditServerProfile, Roles, CopyId]
    );
    // Without Manage Roles.
    assert_eq!(
        server(&["20"]).person_choices("1"),
        [Profile, EditServerProfile, CopyId]
    );
}

#[test]
fn without_permissions_only_personal_choices_show() {
    let app = server(&["20"]);
    assert_eq!(
        app.person_choices("4"),
        [
            Profile,
            Mention,
            Message,
            Call,
            AddNote,
            AddNickname,
            Unfriend,
            Ignore,
            Block,
            ReportUser,
            CopyId
        ]
    );
    // Outside a server's channel, someone's menu is the usual one.
    let mut app = staff();
    app.dispatch(Action::Navigate(Navigation::DirectMessages));
    assert!(!app.person_choices("4").contains(&Kick));
}

#[test]
fn the_roles_submenu_ticks_held_roles_and_greys_those_out_of_reach() {
    let app = staff();
    let roles: Vec<_> = app
        .role_choices(GENERAL, "4")
        .into_iter()
        .map(|choice| (choice.role.name, choice.held, choice.grantable))
        .collect();
    let row = |name: &str, held, grantable| (name.to_owned(), held, grantable);
    assert_eq!(
        roles,
        [
            row("Leads", false, false),
            row("Staff", false, false),
            row("Crew", true, true),
            row("Bot", false, false),
            row("Wardens", false, true),
        ],
        "highest first: above or at her own, or managed, she can't"
    );
    assert!(
        Arc::ptr_eq(
            &app.member_roles(GENERAL, "4"),
            &app.member_roles(SERVER, "4")
        ),
        "shared with the names, not copied"
    );
}

#[test]
fn roles_and_the_end_of_a_timeout_change_straight_from_the_menu() {
    let mut app = staff();
    let mut change = |user: &str, change| {
        app.dispatch(Action::ChangeMember {
            place: GENERAL.into(),
            user: user.into(),
            change,
        })
    };
    let crew = MemberChange::Role {
        role: "20".into(),
        add: false,
    };
    assert!(matches!(
        change("4", crew.clone()).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Member { server, user, change }))]
            if server == SERVER && user == "4" && *change == crew
    ));
    let leads = MemberChange::Role {
        role: "40".into(),
        add: true,
    };
    assert!(change("4", leads).is_empty(), "above her");
    let end = MemberChange::Timeout {
        until_ms: None,
        reason: String::new(),
    };
    assert_eq!(change("7", end.clone()).len(), 1);
    // Discord may not have said Dave is timed out: ending it goes anyway.
    assert_eq!(change("4", end.clone()).len(), 1);
    assert!(change("6", end).is_empty(), "Gus is an administrator");
    assert!(
        change(
            "4",
            MemberChange::Kick {
                reason: String::new()
            }
        )
        .is_empty(),
        "a kick asks first"
    );
}

#[test]
fn moderation_asks_first_with_a_reason() {
    let mut app = staff();
    let mut ask = |user: &str, ask| {
        app.dispatch(Action::AskMember {
            place: GENERAL.into(),
            user: user.into(),
            ask,
        });
        app.state.person_dialog.clone()
    };
    assert!(ask("3", PersonAsk::Kick).is_none(), "Cara is above her");
    assert!(ask("99", PersonAsk::Ban).is_none(), "the owner");
    assert!(ask("6", PersonAsk::Timeout).is_none(), "an administrator");
    assert!(ask("7", PersonAsk::Timeout).is_none(), "timed out already");
    let dialog = ask("4", PersonAsk::Kick).unwrap();
    assert_eq!(
        (dialog.name.as_str(), dialog.server.as_deref()),
        ("Dave", Some(SERVER))
    );
    let sent = |effects: Vec<Effect>| match effects.as_slice() {
        [Effect::Backend(Command::Discord(DiscordCommand::Member { change, .. }))] => {
            change.clone()
        }
        other => panic!("{:?}", other.len()),
    };
    assert_eq!(
        sent(app.dispatch(Action::AnswerPerson(" spam ".into()))),
        MemberChange::Kick {
            reason: "spam".into()
        }
    );
    assert!(app.state.person_dialog.as_ref().unwrap().saving);
    app.apply(Event::PersonSaved(Ok(())));
    assert!(app.state.person_dialog.is_none());

    app.dispatch(Action::AskMember {
        place: GENERAL.into(),
        user: "4".into(),
        ask: PersonAsk::Ban,
    });
    app.dispatch(Action::ChoosePersonOption(6));
    assert_eq!(
        sent(app.dispatch(Action::AnswerPerson(String::new()))),
        MemberChange::Ban {
            delete_seconds: 7 * 24 * 3600,
            reason: String::new()
        }
    );
    app.apply(Event::PersonSaved(Err("Could not ban them: 403".into())));
    let dialog = app.state.person_dialog.as_ref().unwrap();
    assert!(
        !dialog.saving && dialog.error.is_some(),
        "it stays, saying why"
    );

    app.dispatch(Action::AskMember {
        place: GENERAL.into(),
        user: "4".into(),
        ask: PersonAsk::Timeout,
    });
    app.dispatch(Action::ChoosePersonOption(3));
    let before = crate::clock::now_ms();
    let MemberChange::Timeout {
        until_ms: Some(until),
        reason,
    } = sent(app.dispatch(Action::AnswerPerson("calm down".into())))
    else {
        panic!("a timeout");
    };
    assert_eq!(reason, "calm down");
    assert!(
        (before + 3_600_000..before + 3_610_000).contains(&until),
        "an hour"
    );
}

#[test]
fn a_timeout_takes_its_own_length_once_it_reads() {
    let mut app = staff();
    app.dispatch(Action::AskMember {
        place: GENERAL.into(),
        user: "4".into(),
        ask: PersonAsk::Timeout,
    });
    app.dispatch(Action::PersonLength("2 ore".into()));
    assert_eq!(
        app.state.person_dialog.as_ref().unwrap().choice,
        TIMEOUT_TIMES.len(),
        "writing chooses it"
    );
    app.dispatch(Action::PersonLength("2 days ago".into()));
    assert!(app.dispatch(Action::AnswerPerson(String::new())).is_empty());
    let dialog = app.state.person_dialog.as_ref().unwrap();
    assert!(dialog.error.is_some() && !dialog.saving, "it says why");
    app.dispatch(Action::PersonLength("2h 30m".into()));
    let before = crate::clock::now_ms();
    let effects = app.dispatch(Action::AnswerPerson(String::new()));
    let [
        Effect::Backend(Command::Discord(DiscordCommand::Member {
            change:
                MemberChange::Timeout {
                    until_ms: Some(until),
                    ..
                },
            ..
        })),
    ] = effects.as_slice()
    else {
        panic!("a timeout");
    };
    let length = (2 * 3600 + 30 * 60) * 1000;
    assert!((before + length..before + length + 10_000).contains(until));
}

#[test]
fn nicknames_change_for_oneself_and_those_below() {
    let mut app = staff();
    app.dispatch(Action::AskMember {
        place: SERVER.into(),
        user: "1".into(),
        ask: PersonAsk::ServerNickname,
    });
    let dialog = app.state.person_dialog.clone().unwrap();
    assert_eq!(dialog.text.as_deref(), Some("Al"), "her nickname as it is");
    assert!(matches!(
        app.dispatch(Action::AnswerPerson("Alice".into())).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Member { user, change: MemberChange::Nickname(nick), .. }))]
            if user == "1" && nick == "Alice"
    ));
    app.dispatch(Action::ClosePersonDialog);
    app.dispatch(Action::AskMember {
        place: SERVER.into(),
        user: "3".into(),
        ask: PersonAsk::ServerNickname,
    });
    assert!(app.state.person_dialog.is_none(), "not a Lead's");
    app.dispatch(Action::AskMember {
        place: SERVER.into(),
        user: "4".into(),
        ask: PersonAsk::ServerNickname,
    });
    assert_eq!(
        app.state.person_dialog.as_ref().unwrap().text.as_deref(),
        Some(""),
        "Dave has none"
    );
}

/// Mod View's Reset Nickname has no dialog: it goes to Discord for those
/// this account may rename, and why it didn't is a notice. The answer
/// leaves another dialog, open and not saving, as it is.
#[test]
fn a_nickname_resets_with_no_dialog() {
    let mut app = staff();
    let reset = |app: &mut Application, user: &str| {
        app.dispatch(Action::ChangeMember {
            place: SERVER.into(),
            user: user.into(),
            change: MemberChange::Nickname(String::new()),
        })
    };
    assert!(reset(&mut app, "3").is_empty(), "above her");
    assert!(matches!(
        reset(&mut app, "4").as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Member { user, change: MemberChange::Nickname(nick), .. }))]
            if user == "4" && nick.is_empty()
    ));
    app.dispatch(Action::AskMember {
        place: SERVER.into(),
        user: "4".into(),
        ask: PersonAsk::Kick,
    });
    app.apply(Event::PersonSaved(Ok(())));
    assert!(app.state.person_dialog.is_some(), "not its answer");
    app.apply(Event::PersonSaved(Err("Discord refused".into())));
    assert_eq!(app.state.person_dialog.as_ref().unwrap().error, None);
    assert_eq!(app.state.notice.as_deref(), Some("Discord refused"));
}

#[test]
fn a_members_note_and_dm_need_no_dm_first() {
    let mut app = staff();
    assert!(matches!(
        app.dispatch(Action::AskPerson { user: "3".into(), ask: PersonAsk::Note, location: "ContextMenu" }).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Note { user }))] if user == "3"
    ));
    assert_eq!(app.state.person_dialog.as_ref().unwrap().name, "Cara");
    app.dispatch(Action::ClosePersonDialog);
    app.dispatch(Action::AskPerson {
        user: "3".into(),
        ask: PersonAsk::Nickname,
        location: "ContextMenu",
    });
    assert!(app.state.person_dialog.is_none(), "Cara isn't a friend");
    assert!(matches!(
        app.dispatch(Action::MessagePerson("3".into())).as_slice(),
        [Effect::Backend(Command::StartDm { id, discord: true })] if id == "3"
    ));
}

#[test]
fn a_member_the_channel_hasnt_loaded_is_messaged_from_any_list() {
    // Someone in a voice list, a server's settings or a mention whom the open
    // channel's member list hasn't loaded: their menu offers Message, and it
    // starts their DM rather than doing nothing.
    let mut app = staff();
    assert!(app.state.person("77").is_none());
    assert!(app.state.person_choices("77").contains(&Message));
    app.state.profile = Some(Arc::new(ProfileView::default()));
    assert!(matches!(
        app.dispatch(Action::MessagePerson("77".into())).as_slice(),
        [Effect::Backend(Command::StartDm { id, discord: true })] if id == "77"
    ));
    assert!(app.state.profile.is_none(), "their card closes");
}

#[test]
fn mentioning_a_member_puts_their_name_in_the_draft() {
    let mut app = staff();
    app.dispatch(Action::SetDraft("thanks".into()));
    app.dispatch(Action::MentionPerson("3".into()));
    assert_eq!(app.state.draft(), "thanks @Cara ");
    app.dispatch(Action::MentionPerson("1".into()));
    assert_eq!(app.state.draft(), "thanks @Cara ", "not oneself");
}

#[test]
fn calling_someone_starts_the_dm_and_then_its_call() {
    let mut app = staff();
    assert!(matches!(
        app.dispatch(Action::CallPerson("4".into())).as_slice(),
        [Effect::Backend(Command::StartDm { id, discord: true })] if id == "4"
    ));
    assert_eq!(app.pending_call.as_deref(), Some("4"));
    app.apply(Event::DmStarted(Err("no".into())));
    assert!(app.pending_call.is_none(), "nothing to call once it failed");
    assert!(
        matches!(
            app.dispatch(Action::CallPerson("3".into())).as_slice(),
            [Effect::Backend(Command::StartDm { id, discord: true })] if id == "3"
        ),
        "Cara isn't a friend, and can be called all the same"
    );
    app.apply(Event::DmStarted(Err("no".into())));
    assert!(
        app.dispatch(Action::CallPerson("1".into())).is_empty(),
        "not oneself"
    );
    app.state.discord_blocked.push(chat::Blocked {
        id: "3".into(),
        name: "Cara".into(),
        username: None,
        avatar: None,
    });
    assert!(
        app.dispatch(Action::CallPerson("3".into())).is_empty(),
        "not someone blocked"
    );
}

#[test]
fn a_call_from_a_menu_asks_first_unless_told_not_to() {
    let mut app = staff();
    let ask = || Action::AskPerson {
        user: "4".into(),
        ask: PersonAsk::Call,
        location: "ContextMenu",
    };
    assert!(app.dispatch(ask()).is_empty(), "nothing goes yet");
    assert!(app.pending_call.is_none());
    assert!(app.state.person_dialog.is_some());
    assert!(matches!(
        app.dispatch(Action::AnswerPerson(String::new())).as_slice(),
        [Effect::Backend(Command::StartDm { id, discord: true })] if id == "4"
    ));
    assert!(app.state.person_dialog.is_none());
    app.apply(Event::DmStarted(Err("no".into())));
    app.dispatch(Action::SkipCallPrompt(true));
    assert!(matches!(
        app.dispatch(ask()).as_slice(),
        [Effect::Backend(Command::StartDm { id, discord: true })] if id == "4"
    ));
    assert!(app.state.person_dialog.is_none());
}

fn names(servers: Vec<&ChatServer>) -> Vec<&str> {
    servers
        .into_iter()
        .map(|server| server.name.as_str())
        .collect()
}

#[test]
fn invite_to_server_lists_where_one_may_invite_but_the_server_theyre_shown_in() {
    let mut app = staff();
    assert!(
        !app.person_choices("4").contains(&InviteToServer),
        "nowhere to invite to"
    );
    with_clubs(&mut app);
    // Discord's client lists every other server, as it doesn't know whom
    // they share with this account.
    assert_eq!(names(app.invite_servers("3")), ["Club"]);
    assert_eq!(
        app.person_choices("4"),
        [
            Profile,
            Mention,
            Message,
            Call,
            AddNote,
            AddNickname,
            ServerNickname,
            InviteToServer,
            Unfriend,
            Ignore,
            Block,
            ReportUser,
            Roles,
            ModView,
            ServerMute,
            ServerDeafen,
            Timeout,
            RemoveTimeout,
            Kick,
            Ban,
            CopyId
        ],
        "after Change nickname, before Remove friend, as in Discord's"
    );
    assert!(app.invite_servers("1").is_empty(), "not oneself");
    assert!(app.invite_servers("8").is_empty(), "not a bot");
    // Discord refuses friend requests to bots, so none is offered or sent.
    assert_eq!(app.state.relation("8"), Relation::Bot);
    assert!(!app.person_choices("8").contains(&AddFriend));
    assert!(!app.person_choices("8").contains(&Call), "nor a call");
    assert!(app.dispatch(Action::Befriend("8".into())).is_empty());
    assert!(!app.person_choices("1").contains(&InviteToServer));
    // Away from the server, its own members may be invited to it too.
    app.dispatch(Action::Navigate(Navigation::DirectMessages));
    assert_eq!(names(app.invite_servers("4")), ["Test", "Club"]);
    assert_eq!(
        app.person_choices("4"),
        [Message, InviteToServer, Block, ReportUser, CopyId],
        "a friend's"
    );
}

#[test]
fn inviting_someone_sends_them_a_link_to_the_first_channel_by_position() {
    let mut app = staff();
    with_clubs(&mut app);
    let invite = |app: &mut Application, server: &str| {
        app.dispatch(Action::InviteToServer {
            user: "3".into(),
            server: server.into(),
        })
    };
    assert!(matches!(
        invite(&mut app, "discord:50").as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::SendInvite { user, room, event: None }))]
            if user == "3" && room == "discord:50:54"
    ));
    assert!(
        invite(&mut app, "discord:60").is_empty(),
        "the server doesn't let her"
    );
    assert!(
        invite(&mut app, SERVER).is_empty(),
        "Cara is shown as its member"
    );
    // With a Custom Invite Link, that one goes instead.
    let mut snapshot = backcord_discord::service::Snapshot::clone(app.discord.as_ref().unwrap());
    let club = snapshot
        .servers
        .iter_mut()
        .find(|server| server.id == "60")
        .unwrap();
    Arc::make_mut(&mut club.server).vanity = Some("crew".into());
    app.apply(Event::Discord(Arc::new(snapshot)));
    assert!(matches!(
        invite(&mut app, "discord:60").as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::SendInviteLink { user, link, .. }))]
            if user == "3" && link == "https://discord.gg/crew"
    ));
    app.apply(Event::InviteSent {
        user: "3".into(),
        room: "discord:50:54".into(),
        result: Err("Couldn't send the invite: no".into()),
    });
    assert_eq!(
        app.state.notice.as_deref(),
        Some("Couldn't send the invite: no")
    );
}

/// An invite made for one person would let a guest, or a temporary member,
/// in for good: the dialog's own link goes instead, once it's made.
#[test]
fn a_guests_invite_goes_as_the_dialogs_own_link() {
    let mut app = staff();
    app.state.invite = Some(InviteDialog {
        room: "discord:50:54".into(),
        people: vec![InvitePerson {
            id: "3".into(),
            name: "Cara".into(),
            friend: true,
            ..InvitePerson::default()
        }],
        voice: true,
        link: Some("https://discord.gg/full".into()),
        ..InviteDialog::default()
    });
    app.dispatch(Action::MakeInvite {
        max_age: 3600,
        max_uses: 0,
        temporary: false,
        guest: true,
    });
    let send = |app: &mut Application| app.dispatch(Action::InviteFromDialog("3".into()));
    assert!(send(&mut app).is_empty(), "the full link isn't a guest's");
    let ask = app.invite_asks;
    app.apply(Event::InviteMade {
        room: "discord:50:54".into(),
        ask,
        result: Ok("guest".into()),
    });
    assert!(matches!(
        send(&mut app).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::SendInviteLink { user, link, .. }))]
            if user == "3" && link == "https://discord.gg/guest"
    ));
}

#[test]
fn the_invite_dialog_sends_its_link_to_someone_it_lists_once() {
    let mut app = staff();
    app.state.invite = Some(InviteDialog {
        room: "discord:50:54".into(),
        people: vec![InvitePerson {
            id: "3".into(),
            name: "Cara".into(),
            friend: true,
            ..InvitePerson::default()
        }],
        ..InviteDialog::default()
    });
    assert!(matches!(
        app.dispatch(Action::InviteFromDialog("3".into())).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::SendInvite { user, room, event: None }))]
            if user == "3" && room == "discord:50:54"
    ));
    assert!(
        app.dispatch(Action::InviteFromDialog("3".into()))
            .is_empty(),
        "once"
    );
    assert!(
        app.dispatch(Action::InviteFromDialog("9".into()))
            .is_empty(),
        "not listed"
    );
    app.apply(Event::InviteSent {
        user: "3".into(),
        room: "discord:50:54".into(),
        result: Ok(()),
    });
    let invite = app.state.invite.as_ref().expect("open");
    assert_eq!(
        (invite.sending.len(), invite.sent.as_slice()),
        (0, ["3".to_owned()].as_slice())
    );
}

const LOUNGE: &str = "discord:10:12";

#[test]
fn in_a_voice_channel_the_menu_adds_what_the_call_offers_in_discords_order() {
    let app = staff();
    assert_eq!(
        app.voice_person_choices(LOUNGE, "4"),
        [
            Profile,
            Mention,
            Message,
            Call,
            AddNote,
            AddNickname,
            LocalMute,
            SoundboardMute,
            DisableVideo,
            BypassEffects,
            ServerNickname,
            Unfriend,
            Ignore,
            Block,
            ReportUser,
            Roles,
            ModView,
            MoveTo,
            ServerMute,
            ServerDeafen,
            Disconnect,
            Timeout,
            RemoveTimeout,
            Kick,
            Ban,
            CopyId
        ]
    );
    // Her own, in the call on another client: no mute of her own here,
    // and she moves by joining, so not disconnecting.
    assert_eq!(
        app.voice_person_choices(LOUNGE, "1"),
        [
            Profile,
            EditServerProfile,
            Roles,
            MoveTo,
            ServerMute,
            ServerDeafen,
            CopyId
        ]
    );
    // Without the voice permissions, and for someone not in the call.
    let crew = server(&["20"]);
    let dave = crew.voice_person_choices(LOUNGE, "4");
    assert!(!dave.contains(&ServerMute) && !dave.contains(&Disconnect) && !dave.contains(&MoveTo));
    assert!(dave.contains(&LocalMute));
    assert!(!app.voice_person_choices(LOUNGE, "3").contains(&LocalMute));
    // Elsewhere than a server's channel, only the volume.
    assert!(
        app.voice_person_choices("!room:test", "@bob:test")
            .is_empty()
    );
}

#[test]
fn move_to_lists_the_other_voice_channels_one_may_move_them_to() {
    let app = staff();
    let names = |targets: Vec<(String, String)>| {
        targets
            .into_iter()
            .map(|(_, name)| name)
            .collect::<Vec<_>>()
    };
    // Vault is closed to Dave and to her alike, but Cara, a Lead, may join it.
    assert_eq!(names(app.move_targets(LOUNGE, "4")), ["Den"]);
    assert_eq!(names(app.move_targets(LOUNGE, "1")), ["Den"]);
    assert!(
        app.move_targets(LOUNGE, "3").is_empty(),
        "Cara isn't in voice"
    );
    assert!(
        server(&["20"]).move_targets(LOUNGE, "4").is_empty(),
        "no Move Members"
    );
}

#[test]
fn move_to_moves_someone_else_and_joins_for_this_account() {
    const DEN: &str = "discord:10:13";
    let mut app = staff();
    let moved = |action: Option<Action>, who: &str| {
        matches!(action, Some(Action::ChangeMember {
            place,
            user,
            change: MemberChange::Move(Some(to)),
        }) if place == LOUNGE && user == who && to == DEN)
    };
    let joined =
        |action: Option<Action>| matches!(action, Some(Action::RequestJoinVoice(to)) if to == DEN);
    // Dave is moved there; Alice, on another client, joins it from here.
    assert!(moved(app.move_to(LOUNGE, "4", DEN), "4"));
    assert!(joined(app.move_to(LOUNGE, "1", DEN)));
    // Only onto a channel Move to offers: not the one they're in, one
    // closed to them or a text channel, and not for someone who isn't in
    // voice.
    for to in [LOUNGE, "discord:10:14", GENERAL] {
        assert!(app.move_to(LOUNGE, "4", to).is_none(), "{to}");
    }
    assert!(
        app.move_to(LOUNGE, "3", DEN).is_none(),
        "Cara isn't in voice"
    );
    // Without Move Members, only herself.
    let crew = server(&["20"]);
    assert!(crew.move_to(LOUNGE, "4", DEN).is_none());
    assert!(joined(crew.move_to(LOUNGE, "1", DEN)));
    // Moving Dave sends what Move to sends.
    let action = app.move_to(LOUNGE, "4", DEN).unwrap();
    let sent = app.dispatch(action);
    let [Effect::Backend(Command::Discord(DiscordCommand::Paced { steps, .. }))] = sent.as_slice()
    else {
        panic!("a job, though of one");
    };
    assert!(matches!(
        steps.as_slice(),
        [crate::chat::PacedStep::Member {
            server,
            user,
            change: MemberChange::Move(Some(to)),
        }] if server == SERVER && user == "4" && to == DEN
    ));
}

#[test]
fn server_mute_deafen_move_and_disconnect_change_straight_from_the_menu() {
    let mut app = staff();
    let mut change = |user: &str, change: MemberChange| {
        let sent = app.dispatch(Action::ChangeMember {
            place: LOUNGE.into(),
            user: user.into(),
            change: change.clone(),
        });
        let [Effect::Backend(Command::Discord(sent))] = sent.as_slice() else {
            return false;
        };
        // A move is a job even alone, which who is moved meanwhile joins;
        // the rest go as they are.
        let (server, to, sent) = match (sent, &change) {
            (DiscordCommand::Paced { steps, .. }, MemberChange::Move(Some(_))) => {
                let [
                    crate::chat::PacedStep::Member {
                        server,
                        user,
                        change,
                    },
                ] = steps.as_slice()
                else {
                    return false;
                };
                (server, user, change)
            }
            (_, MemberChange::Move(Some(_))) => return false,
            (
                DiscordCommand::Member {
                    server,
                    user,
                    change,
                },
                _,
            ) => (server, user, change),
            _ => return false,
        };
        server == SERVER && to == user && *sent == change
    };
    assert!(change("4", MemberChange::ServerMute(false)));
    assert!(change("4", MemberChange::ServerDeafen(true)));
    assert!(change(
        "4",
        MemberChange::Move(Some("discord:10:13".into()))
    ));
    assert!(change("4", MemberChange::Move(None)));
    assert!(
        !change("4", MemberChange::Move(Some("discord:10:14".into()))),
        "closed to him"
    );
    assert!(
        !change("1", MemberChange::Move(None)),
        "she leaves by herself"
    );
    assert!(
        !change("3", MemberChange::ServerMute(true)),
        "Cara isn't in voice"
    );
}

/// Sets this account's server mute and deafen in the Lounge, as the lists
/// would show them.
fn mute_alice(app: &mut Application, muted: bool, deafened: bool) {
    let lounge = app
        .state
        .rooms
        .iter_mut()
        .map(Arc::make_mut)
        .find(|room| room.id == "discord:10:12")
        .unwrap();
    let alice = lounge
        .people
        .iter_mut()
        .find(|person| crate::application::rooms::network_id(&person.id) == "1")
        .unwrap();
    alice.server_muted = muted;
    alice.server_deafened = deafened;
}

/// What Auto Unmute undid of this account's, in the server.
fn undone(effects: &[Effect]) -> Vec<MemberChange> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Backend(Command::Discord(DiscordCommand::Member {
                server,
                user,
                change,
            })) if server == SERVER && crate::application::rooms::network_id(user) == "1" => {
                Some(change.clone())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn auto_unmute_undoes_a_server_mute_of_this_account_once_each_time() {
    let mut app = staff();
    mute_alice(&mut app, true, false);
    assert!(undone(&app.unmute_myself()).is_empty(), "off");
    assert_eq!(
        undone(&app.dispatch(Action::AutoUnmute(true))),
        [MemberChange::ServerMute(false)]
    );
    assert!(
        undone(&app.unmute_myself()).is_empty(),
        "once, until Discord shows it changed"
    );
    mute_alice(&mut app, false, false);
    assert!(undone(&app.unmute_myself()).is_empty());
    mute_alice(&mut app, true, true);
    assert_eq!(
        undone(&app.unmute_myself()),
        [
            MemberChange::ServerMute(false),
            MemberChange::ServerDeafen(false)
        ]
    );
}

#[test]
fn auto_unmute_needs_the_permission_to_mute_members() {
    let mut app = server(&[]);
    mute_alice(&mut app, true, true);
    assert!(undone(&app.dispatch(Action::AutoUnmute(true))).is_empty());
}

#[test]
fn auto_unmute_never_gives_up() {
    let mut app = staff();
    app.dispatch(Action::AutoUnmute(true));
    let mut undid = 0;
    for _ in 0..8 {
        mute_alice(&mut app, false, false);
        app.unmute_myself();
        mute_alice(&mut app, true, false);
        undid += undone(&app.unmute_myself()).len();
    }
    assert_eq!(undid, 8);
    // A server mute that stays is undone again as the window ticks.
    assert!(undone(&app.unmute_myself()).is_empty(), "not at once");
    assert_eq!(
        undone(&app.unmute_myself_at(u64::MAX)),
        [MemberChange::ServerMute(false)]
    );
}

/// A server mute for someone out of voice waits, ticked, and goes when they
/// join a voice channel of the server.
#[test]
fn a_server_mute_out_of_voice_waits_for_them_to_join() {
    let mut app = staff();
    app.state.discord_online = true;
    // Dave, in Lounge, is muted at once, from #general's member list.
    assert_eq!(
        app.change_member(GENERAL.into(), "4".into(), MemberChange::ServerMute(true))
            .len(),
        1
    );
    // Cara, out of voice, waits.
    let effects = app.change_member(GENERAL.into(), "3".into(), MemberChange::ServerMute(true));
    assert!(
        effects.is_empty(),
        "nothing sent while they're out of voice"
    );
    assert_eq!(app.pending_voice_change(GENERAL, "3", false), Some(true));
    assert_eq!(app.pending_voice_change(GENERAL, "3", true), None);
    assert!(app.send_pending_voice().is_empty(), "still out of voice");
    assert_eq!(app.state.pending_server_voice.len(), 1);
}

/// What Discord says of Dave, in the Lounge, as its voice states come.
fn dave_is(app: &mut Application, muted: bool, deafened: bool) {
    app.state.discord_online = true;
    let lounge = app
        .state
        .rooms
        .iter_mut()
        .map(Arc::make_mut)
        .find(|room| room.id == LOUNGE)
        .unwrap();
    let dave = lounge
        .people
        .iter_mut()
        .find(|person| person.id == "4")
        .unwrap();
    (dave.server_muted, dave.server_deafened) = (muted, deafened);
    let now = std::time::Instant::now();
    app.state.asked_voice.said(&app.state.rooms, now);
}

/// Asks for a change to Dave in the Lounge; the step it goes to Discord as.
fn ask_dave(app: &mut Application, change: MemberChange) -> crate::chat::PacedStep {
    let effects = app.change_member(LOUNGE.into(), "4".into(), change.clone());
    assert_eq!(effects.len(), 1, "sent to Discord once");
    crate::chat::PacedStep::Member {
        server: SERVER.into(),
        user: "4".into(),
        change,
    }
}

/// How Dave shows: deafened in the lists, and his menu's two boxes.
fn dave_shows(app: &Application) -> (bool, Option<bool>, Option<bool>) {
    let said = app.voice_person(LOUNGE, "4").unwrap().server_deafened;
    let asked = &app.state.asked_voice;
    (
        asked.marked(LOUNGE, "4", true, said),
        asked.of(LOUNGE, "4", false),
        asked.of(LOUNGE, "4", true),
    )
}

/// A server deafen shows at once, without touching what Discord says, and
/// a refusal puts back what Discord says.
#[test]
fn a_server_deafen_shows_at_once_and_goes_when_discord_refuses() {
    let mut app = staff();
    dave_is(&mut app, false, false);
    let step = ask_dave(&mut app, MemberChange::ServerDeafen(true));
    assert_eq!(dave_shows(&app), (true, None, Some(true)));
    let said = app.voice_person(LOUNGE, "4").unwrap();
    assert!(!said.server_deafened, "Discord's own word is left alone");
    // Out of the other channels, servers and people.
    let asked = &app.state.asked_voice;
    assert_eq!(asked.of(GENERAL, "4", true), Some(true), "server-wide");
    assert_eq!(asked.of("discord:99:12", "4", true), None);
    assert_eq!(asked.of(LOUNGE, "1", true), None);
    // A snapshot from before Discord heard doesn't put it back.
    dave_is(&mut app, false, false);
    assert_eq!(dave_shows(&app), (true, None, Some(true)));
    app.apply(Event::ChangesMade {
        went: vec![],
        failed: vec![step],
    });
    assert_eq!(dave_shows(&app), (false, None, None));
}

/// Taken, it stays until the voice state says it, and what another
/// moderator does then shows.
#[test]
fn a_server_deafen_taken_is_let_go_as_discord_says_it() {
    let mut app = staff();
    dave_is(&mut app, false, false);
    let step = ask_dave(&mut app, MemberChange::ServerDeafen(true));
    app.apply(Event::ChangesMade {
        went: vec![step.clone()],
        failed: vec![],
    });
    assert_eq!(dave_shows(&app), (true, None, Some(true)), "no flash back");
    dave_is(&mut app, false, true);
    assert_eq!(dave_shows(&app), (true, None, None), "Discord's word now");
    dave_is(&mut app, false, false);
    assert_eq!(dave_shows(&app), (false, None, None));
    // The voice state can come before the answer.
    ask_dave(&mut app, MemberChange::ServerDeafen(true));
    dave_is(&mut app, false, true);
    app.apply(Event::ChangesMade {
        went: vec![step],
        failed: vec![],
    });
    assert_eq!(dave_shows(&app), (true, None, None));
}

/// Undone, the box unticks at once; the red mark waits for Discord, which
/// alone knows whether they muted themselves too.
#[test]
fn a_server_mute_taken_away_unticks_at_once() {
    let mut app = staff();
    dave_is(&mut app, true, false);
    let step = ask_dave(&mut app, MemberChange::ServerMute(false));
    let asked = &app.state.asked_voice;
    assert_eq!(asked.of(LOUNGE, "4", false), Some(false));
    assert!(asked.marked(LOUNGE, "4", false, true));
    app.apply(Event::ChangesMade {
        went: vec![],
        failed: vec![step],
    });
    assert_eq!(app.state.asked_voice.of(LOUNGE, "4", false), None);
}

/// An answer to the first of two opposite changes leaves the second.
#[test]
fn only_the_latest_server_mute_shows() {
    let mut app = staff();
    dave_is(&mut app, false, false);
    let mute = ask_dave(&mut app, MemberChange::ServerMute(true));
    let unmute = ask_dave(&mut app, MemberChange::ServerMute(false));
    app.apply(Event::ChangesMade {
        went: vec![],
        failed: vec![mute],
    });
    assert_eq!(
        app.state.asked_voice.of(LOUNGE, "4", false),
        Some(false),
        "the first one's refusal isn't the second's"
    );
    app.apply(Event::ChangesMade {
        went: vec![unmute],
        failed: vec![],
    });
    assert_eq!(app.state.asked_voice.of(LOUNGE, "4", false), None);
}

/// With no backend, a job stopped, the connection lost, or voice left, none
/// stays on screen.
#[test]
fn a_server_mute_on_its_way_never_outlives_what_would_answer_it() {
    let asked = |app: &Application| app.state.asked_voice.of(LOUNGE, "4", true);
    let mut app = staff();
    dave_is(&mut app, false, false);
    let deafen = MemberChange::ServerDeafen(true);
    ask_dave(&mut app, deafen.clone());
    app.backend_failed(&Command::Discord(DiscordCommand::Member {
        server: SERVER.into(),
        user: "4".into(),
        change: deafen.clone(),
    }));
    assert_eq!(asked(&app), None, "it never went");
    ask_dave(&mut app, deafen.clone());
    app.apply(Event::PacedDone {
        kind: crate::chat::PacedKind::Members,
        done: 0,
        total: 2,
        failures: vec![],
        stopped: true,
        jobs: 1,
    });
    assert_eq!(asked(&app), None, "stopped before its turn");
    ask_dave(&mut app, deafen.clone());
    app.stopped();
    assert_eq!(asked(&app), None, "the connection went");
    app.state.discord_online = true;
    ask_dave(&mut app, deafen);
    for room in app.state.rooms.iter_mut().map(Arc::make_mut) {
        room.people.clear();
    }
    let now = std::time::Instant::now();
    app.state.asked_voice.said(&app.state.rooms, now);
    assert_eq!(asked(&app), None, "he left voice");
}

/// An open profile follows the roles its person has now: given or taken
/// by anyone (GUILD_MEMBER_UPDATE), it shows at once, highest first, not
/// the roles it came with until it's opened again.
#[test]
fn an_open_profile_shows_roles_given_or_taken_by_anyone_at_once() {
    let mut app = staff();
    app.state.selected = Some(GENERAL.into());
    let mut view = ProfileView::default();
    view.profile.id = "4".into();
    view.profile.roles = vec![crate::chat::ProfileRole {
        id: "99".into(),
        name: "Gone".into(),
        color: None,
    }];
    app.state.profile = Some(Arc::new(view));
    let names = |app: &Application| -> Vec<String> {
        let view = app.state.profile.as_ref().expect("still open");
        view.profile
            .roles
            .iter()
            .map(|role| role.name.clone())
            .collect()
    };
    app.follow_profile_roles();
    assert_eq!(names(&app), ["Crew"], "the roles she has now");
    // Discord says she was given Wardens too.
    let guild = app.discord_place(GENERAL).expect("a server").0.id.clone();
    let wardens = app
        .role_choices(GENERAL, "4")
        .into_iter()
        .find(|choice| choice.role.name == "Wardens")
        .expect("Wardens")
        .role
        .id;
    let learn = |app: &mut Application, roles: serde_json::Value| {
        let mut names = backcord_discord::message::Names::default();
        names.learn_member(
            &guild,
            &serde_json::json!({"user": {"id": "4"}, "roles": roles}),
        );
        Arc::make_mut(app.discord.as_mut().expect("signed in")).names =
            backcord_discord::service::SharedNames::new(Arc::new(std::sync::RwLock::new(names)));
        app.follow_profile_roles();
    };
    learn(&mut app, serde_json::json!(["20", wardens]));
    assert_eq!(names(&app), ["Crew", "Wardens"]);
    // And Crew taken away.
    learn(&mut app, serde_json::json!([wardens]));
    assert_eq!(names(&app), ["Wardens"]);
}
