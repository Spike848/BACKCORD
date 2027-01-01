//! Profiles and cards: what they show, and what they ask Discord for and when.

use super::*;

#[test]
#[cfg(feature = "discord")]
fn a_profiles_note_is_never_saved_over_one_not_seen() {
    let mut app = discord_server();
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::Open("discord:10:11".into()));
    app.dispatch(Action::ShowProfile {
        user: "4242".into(),
        large: true,
    });
    app.state.discord_user = Some("1".into());
    let load = |app: &Application| app.state.profile.as_ref().expect("the profile").note_load;
    let save = |app: &mut Application| {
        app.dispatch(Action::SaveNote {
            user: "4242".into(),
            note: "New".into(),
        })
    };
    let ask = |app: &mut Application| app.dispatch(Action::LoadNote("4242".into()));
    let noted = |result: Result<&str, &str>| Event::Note {
        user: "4242".into(),
        result: result.map(str::to_owned).map_err(str::to_owned),
    };
    let came = || Event::Profile {
        room: None,
        user: "4242".into(),
        result: Ok(Profile {
            id: "4242".into(),
            ..Default::default()
        }),
    };
    assert_eq!(load(&app), NoteLoad::Loading);
    assert!(save(&mut app).is_empty(), "not before it came");
    app.apply(came());
    assert!(save(&mut app).is_empty(), "nor once only the rest did");
    assert!(ask(&mut app).is_empty(), "it's on its way");

    // It didn't come: asked for again, once at a time.
    app.apply(noted(Err("503")));
    assert_eq!(load(&app), NoteLoad::Failed);
    assert!(save(&mut app).is_empty(), "nor over one that didn't come");
    assert!(matches!(
        ask(&mut app).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Note { user }))] if user == "4242"
    ));
    assert!(ask(&mut app).is_empty(), "once at a time");
    // The backend stopped: no answer can come, and it can be asked again.
    app.stopped();
    assert_eq!(load(&app), NoteLoad::Failed);
    assert_eq!(ask(&mut app).len(), 1);

    // None there is known too, and a later failure doesn't undo that.
    app.apply(noted(Ok("")));
    app.apply(noted(Err("503")));
    assert_eq!(load(&app), NoteLoad::Came);
    assert!(matches!(
        save(&mut app).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::SetNote { user, note }))]
            if user == "4242" && note == "New"
    ));
}

#[test]
#[cfg(feature = "discord")]
fn a_profile_that_doesnt_come_leaves_its_note_to_ask_for() {
    let mut app = discord_server();
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::Open("discord:10:11".into()));
    app.dispatch(Action::ShowProfile {
        user: "4242".into(),
        large: true,
    });
    app.apply(Event::Profile {
        room: None,
        user: "4242".into(),
        result: Err("503".into()),
    });
    let load = |app: &Application| app.state.profile.as_ref().expect("the profile").note_load;
    assert_eq!(load(&app), NoteLoad::Failed);
    // Try Again asks for both.
    app.dispatch(Action::RetryProfile { panel: false });
    assert_eq!(load(&app), NoteLoad::Loading);
}

#[test]
#[cfg(feature = "discord")]
fn a_linked_discord_profile_loads_for_someone_not_listed() {
    let mut app = discord_server();
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::Open("discord:10:11".into()));

    let effects = app.dispatch(Action::ShowProfile {
        user: "4242".into(),
        large: true,
    });
    assert!(
        effects.iter().any(|effect| matches!(
            effect,
            Effect::Backend(Command::Discord(DiscordCommand::Profile { room, user, .. }))
                if room == "discord:10:11" && user == "4242"
        )),
        "Discord's profile is fetched"
    );
    let view = app.state.profile.as_ref().unwrap();
    assert!(view.large && view.loading);
    assert_eq!(view.profile.id, "4242");
    assert_eq!(view.profile.name, "4242", "the id stands in while it loads");

    app.apply(Event::Profile {
        room: None,
        user: "4242".into(),
        result: Ok(Profile {
            id: "4242".into(),
            name: "Nia".into(),
            handle: "nia".into(),
            ..Default::default()
        }),
    });
    let view = app.state.profile.as_ref().unwrap();
    assert!(!view.loading);
    assert_eq!(view.profile.name, "Nia");
    assert_eq!(view.profile.handle, "nia");
}

#[test]
fn matrix_profiles_show_what_the_member_list_knows() {
    let mut app = connected();
    app.dispatch(Action::Navigate(Navigation::Server("friends".into())));
    app.dispatch(Action::SelectRoom("general".into()));
    app.apply(Event::Members {
        room: "general".into(),
        readers: None,
        members: Ok(vec![ChatMember {
            bot: false,
            id: "@bob:test".into(),
            name: "Bob".into(),
            username: None,
            role: Role::Moderator,
            avatar: Some("bob.png".into()),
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
        }]),
    });
    let effects = app.dispatch(Action::ShowProfile {
        user: "@bob:test".into(),
        large: false,
    });
    assert!(
        !effects.iter().any(|effect| matches!(
            effect,
            Effect::Backend(Command::Discord(DiscordCommand::Profile { .. }))
        )),
        "Matrix has nothing more to fetch"
    );
    let view = app.state.profile.as_ref().unwrap();
    assert!(!view.large && !view.loading);
    assert_eq!(view.profile.handle, "@bob:test");
    assert_eq!(view.profile.roles[0].name, "Moderator");
    app.dispatch(Action::EnlargeProfile);
    assert!(app.state.profile.as_ref().unwrap().large);
    app.dispatch(Action::SelectRoom("games".into()));
    assert!(app.state.profile.is_none(), "another room closes it");

    app.dispatch(Action::Navigate(Navigation::DirectMessages));
    app.dispatch(Action::ShowDmProfile("dm".into()));
    let view = app.state.profile.as_ref().unwrap();
    assert!(view.large, "a DM's profile opens full size");
    assert_eq!(view.profile.name, "DM");
    app.dispatch(Action::CloseProfile);
    assert!(app.state.profile.is_none());
    app.dispatch(Action::ShowDmProfile("general".into()));
    assert!(app.state.profile.is_none(), "a room has no one person");
}

#[test]
#[cfg(feature = "discord")]
fn decorations_and_nameplates_reach_profiles_and_the_account() {
    use backcord_discord::{
        collectibles::{Nameplate, Style},
        service::{Account, Conversation, Snapshot, Status},
    };
    let mut app = Application::default();
    let mut names = backcord_discord::message::Names::default();
    names.learn_user(&serde_json::json!({
        "id": "9", "username": "me",
        "display_name_styles": {"font_id": 11, "effect_id": 2, "colors": [255, 65280]},
    }));
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("9".into()),
        names: backcord_discord::service::SharedNames::new(Arc::new(std::sync::RwLock::new(names))),
        conversations: vec![Arc::new(Conversation {
            id: "30".into(),
            name: "Ann".into(),
            decoration: Some("ring.png".into()),
            style: Style::parse(&serde_json::json!(
                {"font_id": 4, "effect_id": 3, "colors": [65280]}
            )),
            person: Some("7".into()),
            people: 2,
            ..Default::default()
        })],
        account: Some(Account {
            username: String::new(),
            name: "Me".into(),
            avatar: "me.png".into(),
            decoration: Some("mine.png".into()),
            nameplate: Some(Nameplate {
                picture: "plate.png".into(),
                colors: Some([0x730bc8, 0x972fed]),
            }),
            premium_type: 0,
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
    // The DM's card shows their decoration before Discord's profile
    // arrives.
    app.dispatch(Action::ShowDmProfile("discord:@me:30".into()));
    let view = app.state.profile.as_ref().unwrap();
    assert_eq!(view.profile.decoration.as_deref(), Some("ring.png"));
    let style = view.profile.style.as_ref().unwrap();
    assert_eq!(
        (style.font, style.effect, style.colors()),
        (4, 3, &[0x00ff00][..])
    );
    // Without Matrix the account is Discord's, and its card has both.
    if cfg!(not(feature = "matrix")) {
        assert_eq!(app.state.account_decoration.as_deref(), Some("mine.png"));
        let plate = app.state.account_nameplate.as_ref().unwrap();
        assert_eq!(
            (&*plate.picture, plate.colors),
            ("plate.png", Some([0x730bc8, 0x972fed]))
        );
        let style = app.state.account_style.expect("its name's style");
        assert_eq!((style.font, style.effect), (11, 2));
        assert_eq!(style.colors(), [0x00_00_ff, 0x00_ff_00]);
    }
}

#[test]
#[cfg(feature = "discord")]
fn profile_switches_that_are_off_ask_for_nothing() {
    use backcord_discord::{
        collectibles::Nameplate,
        service::{Account, Conversation, Snapshot, Status},
    };
    let open = |cosmetics: Cosmetics| {
        let mut app = Application::default();
        app.dispatch(Action::SetCosmetics(cosmetics));
        // Nameplates have their own switch, which follows decorations here.
        app.dispatch(Action::HideNameplates(!cosmetics.decorations));
        app.apply(discord_event(Snapshot {
            status: Status::Online,
            conversations: vec![Arc::new(Conversation {
                id: "30".into(),
                name: "Ann".into(),
                decoration: Some("ring.png".into()),
                person: Some("7".into()),
                people: 2,
                ..Default::default()
            })],
            account: Some(Account {
                username: String::new(),
                name: "Me".into(),
                avatar: "me.png".into(),
                decoration: Some("mine.png".into()),
                nameplate: Some(Nameplate {
                    picture: "plate.png".into(),
                    colors: Some([0x730bc8, 0x730bc8]),
                }),
                premium_type: 0,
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
        let effects = app.dispatch(Action::ShowDmProfile("discord:@me:30".into()));
        let effect = effects.iter().find_map(|effect| match effect {
            Effect::Backend(Command::Discord(DiscordCommand::Profile {
                effect, frame, ..
            })) => Some((*effect, *frame)),
            _ => None,
        });
        (app, effect)
    };
    let off = Cosmetics {
        effects: false,
        decorations: false,
        moving: false,
        name_styles: false,
        server_tags: false,
        frames: false,
    };
    let (app, effect) = open(off);
    assert_eq!(
        effect,
        Some((false, false)),
        "neither the effect nor the frame is asked about"
    );
    for url in ["ring.png", "mine.png", "plate.png"] {
        assert!(!app.requested_pictures.contains(url), "{url} isn't fetched");
    }
    // By default everything shows, as the stack draws it.
    let (app, effect) = open(Cosmetics::default());
    assert_eq!(
        effect,
        Some((true, true)),
        "the effect and frame are asked about"
    );
    assert!(app.requested_pictures.contains("ring.png"));
    if cfg!(not(feature = "matrix")) {
        assert!(app.requested_pictures.contains("mine.png"));
        assert!(app.requested_pictures.contains("plate.png"));
    }
    // Effects alone off asks for no effect, and still for decorations.
    let (app, effect) = open(Cosmetics {
        effects: false,
        ..Cosmetics::default()
    });
    assert_eq!(
        effect,
        Some((false, true)),
        "an effect that may not play isn't asked about"
    );
    assert!(app.requested_pictures.contains("ring.png"));
}

#[test]
#[cfg(feature = "discord")]
fn discord_profiles_load_the_rest_from_discord() {
    use backcord_discord::service::{Conversation, Snapshot, Status};
    let mut app = Application::default();
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        conversations: vec![Arc::new(Conversation {
            id: "30".into(),
            name: "Ann".into(),
            avatar: Some("ann.png".into()),
            person: Some("7".into()),
            people: 2,
            ..Default::default()
        })],
        ..Default::default()
    }));
    let effects = app.dispatch(Action::ShowDmProfile("discord:@me:30".into()));
    assert!(
        effects.iter().any(|effect| matches!(
            effect,
            Effect::Backend(Command::Discord(DiscordCommand::Profile { room, user, .. })) if room == "discord:@me:30" && user == "7"
        )),
        "Discord's profile is fetched"
    );
    let view = app.state.profile.as_ref().unwrap();
    assert!(view.loading && view.profile.handle.is_empty());
    assert_eq!(view.profile.avatar.as_deref(), Some("ann.png"));

    app.apply(Event::Profile {
        room: None,
        user: "8".into(),
        result: Err("gone".into()),
    });
    assert!(
        app.state.profile.as_ref().unwrap().loading,
        "another person's answer is stale"
    );
    let effects = app.apply(Event::Profile {
        room: None,
        user: "7".into(),
        result: Ok(Profile {
            id: "7".into(),
            name: "Ann".into(),
            handle: "ann".into(),
            banner: Some("ann-banner.png".into()),
            bio: "Hi".into(),
            ..Default::default()
        }),
    });
    assert!(
        effects.iter().any(|effect| matches!(
            effect,
            Effect::Backend(Command::Discord(DiscordCommand::Pictures(urls))) if urls.iter().any(|url| url == "ann-banner.png")
        )),
        "the banner downloads"
    );
    let view = app.state.profile.as_ref().unwrap();
    assert!(!view.loading && view.note.is_none());
    assert_eq!(
        (view.profile.handle.as_str(), view.profile.bio.as_str()),
        ("ann", "Hi")
    );

    app.dispatch(Action::ShowDmProfile("discord:@me:30".into()));
    app.apply(Event::Profile {
        room: None,
        user: "7".into(),
        result: Err("Missing Access".into()),
    });
    let view = app.state.profile.as_ref().unwrap();
    assert!(!view.loading && view.note.is_some());
}

#[test]
#[cfg(feature = "discord")]
fn discord_profiles_show_the_kept_one_until_discord_answers() {
    use backcord_discord::service::{Conversation, Snapshot, Status};
    let mut app = Application::default();
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        conversations: vec![Arc::new(Conversation {
            id: "30".into(),
            name: "Ann".into(),
            person: Some("7".into()),
            people: 2,
            ..Default::default()
        })],
        ..Default::default()
    }));
    let ann = |bio: &str| Profile {
        id: "7".into(),
        name: "Ann".into(),
        handle: "ann".into(),
        bio: bio.into(),
        ..Default::default()
    };
    app.dispatch(Action::ShowDmProfile("discord:@me:30".into()));
    app.apply(Event::KeptProfile {
        user: "7".into(),
        profile: ann("Old"),
    });
    let view = app.state.profile.as_ref().unwrap();
    assert!(view.loading && view.kept);
    assert_eq!(view.profile.bio, "Old");
    app.apply(Event::Profile {
        room: None,
        user: "7".into(),
        result: Ok(ann("New")),
    });
    let view = app.state.profile.as_ref().unwrap();
    assert!(!view.loading && !view.kept);
    assert_eq!(view.profile.bio, "New");

    // Offline, the kept one stays, without a note.
    app.dispatch(Action::ShowDmProfile("discord:@me:30".into()));
    app.apply(Event::KeptProfile {
        user: "7".into(),
        profile: ann("Old"),
    });
    app.apply(Event::Profile {
        room: None,
        user: "7".into(),
        result: Err("offline".into()),
    });
    let view = app.state.profile.as_ref().unwrap();
    assert!(!view.loading && view.note.is_none());
    assert_eq!(view.profile.bio, "Old");
}

#[test]
#[cfg(feature = "discord")]
fn a_profile_card_messages_its_person_in_their_dm() {
    use backcord_discord::service::{Conversation, Snapshot, Status};
    let snapshot = |dms: &[(&str, &str)]| Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        friends: vec!["2".into(), "3".into()].into(),
        conversations: dms
            .iter()
            .map(|(id, person)| Conversation {
                id: (*id).into(),
                name: "DM".into(),
                person: Some((*person).into()),
                people: 2,
                ..Default::default()
            })
            .map(Arc::new)
            .collect(),
        ..Default::default()
    };
    let sends = |effects: &[Effect], to: &str, text: &str| {
        effects.iter().any(|effect| matches!(
            effect,
            Effect::Backend(Command::Send { room, body, reply: None, .. }) if room == to && body == text
        ))
    };
    let message = |user: &str, text: &str| Action::MessageFromProfile {
        user: user.into(),
        text: text.into(),
    };
    let mut app = Application::default();
    app.apply(discord_event(snapshot(&[("30", "2")])));
    app.dispatch(Action::OpenDmScreen(DmScreen::Friends));

    let ready = |app: &mut Application, room: &str| {
        app.apply(Event::Timeline {
            room: room.into(),
            messages: timeline(vec![]),
        })
    };

    // A listed DM opens and the message goes once it can, leaving its
    // composer as it was.
    app.state
        .drafts
        .insert("discord:@me:30".into(), "half written".into());
    let effects = app.dispatch(message("2", "hi Ann"));
    assert_eq!(app.state.selected.as_deref(), Some("discord:@me:30"));
    assert!(
        !sends(&effects, "discord:@me:30", "hi Ann"),
        "not before it's ready"
    );
    assert!(sends(
        &ready(&mut app, "discord:@me:30"),
        "discord:@me:30",
        "hi Ann"
    ));
    assert_eq!(app.state.drafts["discord:@me:30"], "half written");
    app.apply(Event::SendResult {
        room: "discord:@me:30".into(),
        body: "hi Ann".into(),
        result: Ok(()),
    });
    assert_eq!(app.state.drafts["discord:@me:30"], "half written");

    // Nothing goes empty, to oneself, or to someone BACKCORD can't message.
    for (user, text) in [("2", "  "), ("1", "hi me"), ("Bob", "hi")] {
        assert!(app.dispatch(message(user, text)).is_empty(), "{user}");
    }

    // Without a DM, one starts, and the message goes once it opens; another
    // DM opening first gets nothing.
    app.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    assert!(matches!(
        app.dispatch(message("3", "hi Bob")).as_slice(),
        [Effect::Backend(Command::StartDm { id, discord: true })] if id == "3"
    ));
    app.apply(Event::DmStarted(Ok("discord:@me:31".into())));
    app.apply(discord_event(snapshot(&[("30", "2"), ("31", "3")])));
    assert_eq!(app.state.selected.as_deref(), Some("discord:@me:31"));
    assert!(sends(
        &ready(&mut app, "discord:@me:31"),
        "discord:@me:31",
        "hi Bob"
    ));
    assert!(app.pending_message.is_none());

    // Leaving the DM before it's ready drops the message.
    app.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    app.dispatch(message("3", "hi"));
    app.dispatch(Action::Open("discord:@me:30".into()));
    assert!(!sends(
        &ready(&mut app, "discord:@me:30"),
        "discord:@me:30",
        "hi"
    ));
    assert!(app.pending_message.is_none());
    assert_eq!(app.state.drafts["discord:@me:31"], "hi", "kept to send");

    // One too long to go waits in the DM's composer.
    let long = "x".repeat(2001);
    app.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    app.apply(Event::SendResult {
        room: "discord:@me:31".into(),
        body: "hi Bob".into(),
        result: Ok(()),
    });
    app.dispatch(message("2", &long));
    let effects = ready(&mut app, "discord:@me:30");
    assert!(!sends(&effects, "discord:@me:30", &long));
    assert_eq!(
        app.state.drafts["discord:@me:30"],
        format!("half written\n{long}")
    );

    // One that couldn't start keeps its message for when the DM is there.
    app.apply(discord_event(snapshot(&[("30", "2")])));
    app.dispatch(message("3", "hi again"));
    app.apply(Event::DmStarted(Err("Could not start the DM".into())));
    assert!(app.pending_message.is_none());
    app.state.drafts.remove("discord:@me:31");
    app.apply(discord_event(snapshot(&[("30", "2"), ("31", "3")])));
    assert_eq!(app.state.drafts["discord:@me:31"], "hi again");
}

/// The box to message someone showed beside their own DM while a friend
/// request waited, and what was written in it went nowhere.
#[test]
#[cfg(feature = "discord")]
fn a_request_offers_no_message_in_its_own_dm() {
    use backcord_discord::service::{Conversation, Snapshot, Status};
    let mut app = Application::default();
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        conversations: vec![Arc::new(Conversation {
            id: "30".into(),
            name: "DM".into(),
            person: Some("2".into()),
            people: 2,
            ..Default::default()
        })],
        ..Default::default()
    }));
    app.state.friend_requests = vec![chat::FriendRequest {
        id: "2".into(),
        name: "Ann".into(),
        username: None,
        avatar: None,
        incoming: true,
        spam: false,
        since: None,
    }];
    app.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    assert!(app.person_choices("2").contains(&MenuChoice::Message));
    app.dispatch(Action::Open("discord:@me:30".into()));
    assert!(!app.person_choices("2").contains(&MenuChoice::Message));
}

#[test]
#[cfg(feature = "discord")]
fn a_one_to_one_dm_shows_its_persons_profile_beside_it() {
    use backcord_discord::service::{Conversation, Snapshot, Status};
    let dm = |id: &str, person: &str, people| Conversation {
        id: id.into(),
        name: format!("DM {id}"),
        person: Some(person.into()),
        people,
        group: people > 2,
        ..Default::default()
    };
    let mut app = Application::default();
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        conversations: vec![
            Arc::new(dm("30", "7", 2)),
            Arc::new(dm("31", "8", 2)),
            Arc::new(dm("32", "9", 3)),
        ],
        ..Default::default()
    }));
    assert_eq!(app.state.selected.as_deref(), Some("discord:@me:30"));
    assert!(app.state.panel_profile.is_none(), "hidden until shown");

    let fetches = |effects: &[Effect]| -> Vec<String> {
        effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Backend(Command::Discord(DiscordCommand::Profile { user, .. })) => {
                    Some(user.clone())
                }
                _ => None,
            })
            .collect()
    };
    assert_eq!(
        fetches(&app.dispatch(Action::ShowProfilePanel(true))),
        ["7"]
    );
    let view = app.state.panel_profile.as_ref().unwrap();
    assert!(view.loading && view.profile.name == "DM 30");
    app.apply(Event::Profile {
        room: None,
        user: "7".into(),
        result: Ok(Profile {
            id: "7".into(),
            name: "Ann".into(),
            bio: "Hi".into(),
            ..Default::default()
        }),
    });
    assert_eq!(app.state.panel_profile.as_ref().unwrap().profile.bio, "Hi");
    assert!(
        fetches(&app.dispatch(Action::SelectRoom("discord:@me:30".into()))).is_empty(),
        "the same person isn't fetched again"
    );

    // It follows the open DM, and a group DM has none.
    assert_eq!(
        fetches(&app.dispatch(Action::SelectRoom("discord:@me:31".into()))),
        ["8"]
    );
    // A mutual friend opens full size, fetched as their DM shows them.
    app.apply(Event::Profile {
        room: None,
        user: "8".into(),
        result: Ok(Profile {
            id: "8".into(),
            name: "Bea".into(),
            friends: vec![chat::ProfileFriend {
                id: "7".into(),
                name: "Ann".into(),
                avatar: Some("ann.png".into()),
            }],
            ..Default::default()
        }),
    });
    let effects = app.dispatch(Action::ShowFriendProfile {
        user: "7".into(),
        large: false,
    });
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::Profile { room, user, .. })) if room == "discord:@me:30" && user == "7"
    )));
    let view = app.state.profile.as_ref().unwrap();
    assert!(!view.large && view.profile.name == "Ann");
    assert_eq!(view.profile.avatar.as_deref(), Some("ann.png"));
    assert!(
        app.dispatch(Action::ShowFriendProfile {
            user: "99".into(),
            large: true
        })
        .is_empty(),
        "only those listed"
    );

    app.dispatch(Action::SelectRoom("discord:@me:32".into()));
    assert!(app.state.panel_profile.is_none());
    app.dispatch(Action::SelectRoom("discord:@me:31".into()));
    app.dispatch(Action::ShowProfilePanel(false));
    assert!(app.state.panel_profile.is_none());
}

/// This account's own card follows a change made in another client, asked
/// for once however many events tell of it, with its frame.
#[test]
#[cfg(feature = "discord")]
fn the_accounts_own_card_follows_its_changes() {
    use backcord_discord::service::{Snapshot, Status};
    let mut app = Application::default();
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        ..Default::default()
    }));
    app.state.cosmetics.frames = true;
    let asks = |effects: &[Effect]| {
        effects
            .iter()
            .filter(|effect| {
                matches!(
                    effect,
                    Effect::Backend(Command::Discord(DiscordCommand::Profile {
                        user,
                        frame: true,
                        ..
                    })) if user == "1"
                )
            })
            .count()
    };
    let changed = || Event::ProfileChanged { user: "1".into() };
    assert_eq!(asks(&app.apply(changed())), 0, "no card shown yet");
    app.apply(Event::Profile {
        room: None,
        user: "1".into(),
        result: Ok(Profile {
            id: "1".into(),
            ..Default::default()
        }),
    });
    assert_eq!(asks(&app.apply(changed())), 1);
    assert_eq!(asks(&app.apply(changed())), 0, "asked just now");
    let frame: Arc<[chat::ProfileFrameLayer]> = Arc::from([chat::ProfileFrameLayer::default()]);
    app.apply(Event::ProfileFrame {
        user: "1".into(),
        frame: frame.clone(),
    });
    assert_eq!(app.state.account_profile.as_ref().unwrap().frame, frame);
}

/// The profile beside a DM stays open for hours: it follows its person's
/// changes, and is asked for again now and then for those Discord sends no
/// event for, with nothing on screen saying so.
#[test]
#[cfg(feature = "discord")]
fn an_open_profile_is_asked_for_again_as_its_person_changes() {
    use backcord_discord::service::{Conversation, Snapshot, Status};
    use std::time::{Duration, Instant};
    let mut app = Application::default();
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        conversations: vec![Arc::new(Conversation {
            id: "30".into(),
            name: "Ann".into(),
            person: Some("7".into()),
            people: 2,
            ..Default::default()
        })],
        ..Default::default()
    }));
    let asks = |effects: &[Effect]| {
        effects
            .iter()
            .filter(|effect| {
                matches!(
                    effect,
                    Effect::Backend(Command::Discord(DiscordCommand::Profile { user, .. }))
                        if user == "7"
                )
            })
            .count()
    };
    let answer = |banner: &str| Event::Profile {
        room: Some("discord:@me:30".into()),
        user: "7".into(),
        result: Ok(Profile {
            id: "7".into(),
            name: "Ann".into(),
            banner: Some(banner.into()),
            ..Default::default()
        }),
    };
    let long_ago = |app: &mut Application, seconds: u64| {
        let view = app.state.panel_profile.as_mut().unwrap();
        Arc::make_mut(view).asked = Instant::now().checked_sub(Duration::from_secs(seconds));
    };
    let changed = || Event::ProfileChanged { user: "7".into() };
    assert_eq!(asks(&app.dispatch(Action::ShowProfilePanel(true))), 1);
    app.apply(answer("old.png"));

    // They changed: asked again, what shows staying meanwhile.
    long_ago(&mut app, 20);
    assert_eq!(asks(&app.apply(changed())), 1);
    let view = app.state.panel_profile.as_ref().unwrap();
    assert!(view.refreshing && !view.loading);
    assert_eq!(view.profile.banner.as_deref(), Some("old.png"));
    app.apply(answer("new.png"));
    let view = app.state.panel_profile.as_ref().unwrap();
    assert!(!view.refreshing);
    assert_eq!(view.profile.banner.as_deref(), Some("new.png"));

    // Changing over and over asks once in a while, and loses no change.
    assert_eq!(asks(&app.apply(changed())), 0, "asked just now");
    long_ago(&mut app, 20);
    let stranger = Event::ProfileChanged { user: "8".into() };
    assert_eq!(asks(&app.apply(stranger)), 1, "the change still waits");
    // Without an answer what shows stays, with no note.
    app.apply(Event::Profile {
        room: Some("discord:@me:30".into()),
        user: "7".into(),
        result: Err("offline".into()),
    });
    let view = app.state.panel_profile.as_ref().unwrap();
    assert!(!view.refreshing && view.note.is_none());
    assert_eq!(view.profile.banner.as_deref(), Some("new.png"));

    // A banner comes with no event: asked for as the window is looked at.
    long_ago(&mut app, 100);
    assert_eq!(asks(&app.dispatch(Action::WindowFocused(false))), 0);
    assert_eq!(asks(&app.dispatch(Action::WindowFocused(true))), 1);
    app.apply(answer("newer.png"));
    long_ago(&mut app, 100);
    let nobody = || Event::ProfileChanged { user: "8".into() };
    assert_eq!(asks(&app.apply(nobody())), 0, "not yet");
    long_ago(&mut app, 400);
    assert_eq!(asks(&app.apply(nobody())), 1);
}

#[test]
#[cfg(feature = "discord")]
fn the_dm_panel_asks_for_the_frame_and_wears_it() {
    use backcord_discord::service::{Conversation, Snapshot, Status};
    let mut app = Application::default();
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        conversations: vec![Arc::new(Conversation {
            id: "30".into(),
            name: "Ann".into(),
            person: Some("7".into()),
            people: 2,
            ..Default::default()
        })],
        ..Default::default()
    }));
    let frame_asked = |effects: &[Effect]| {
        effects.iter().find_map(|effect| match effect {
            Effect::Backend(Command::Discord(DiscordCommand::Profile { frame, .. })) => {
                Some(*frame)
            }
            _ => None,
        })
    };
    assert_eq!(
        frame_asked(&app.dispatch(Action::ShowProfilePanel(true))),
        Some(true),
        "the panel's profile asks for its frame, as the card's does"
    );
    app.apply(Event::Profile {
        room: None,
        user: "7".into(),
        result: Ok(Profile {
            id: "7".into(),
            name: "Ann".into(),
            ..Default::default()
        }),
    });
    // The shop's description of it comes after the profile.
    app.apply(Event::ProfileFrame {
        user: "7".into(),
        frame: Arc::from([crate::chat::ProfileFrameLayer {
            src: "frame.png".into(),
            kind: "staple".into(),
            anchor: "top".into(),
            front: true,
        }]),
    });
    let panel = app.state.panel_profile.as_ref().unwrap();
    assert_eq!(panel.profile.frame.len(), 1, "the panel wears it");

    // With frames off in Settings, the panel asks for none.
    app.dispatch(Action::ShowProfilePanel(false));
    app.state.cosmetics.frames = false;
    assert_eq!(
        frame_asked(&app.dispatch(Action::ShowProfilePanel(true))),
        Some(false)
    );
}

#[test]
#[cfg(feature = "discord")]
fn a_servers_card_asks_for_what_it_shows_once() {
    use backcord_discord::ready::Server;
    use backcord_discord::service::{Snapshot, Status};
    let mut app = connected();
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        servers: vec![marked(
            Server {
                id: "10".into(),
                name: "Test".into(),
                ..Default::default()
            },
            &[],
        )],
        ..Default::default()
    }));
    let asked = |effects: &[Effect]| -> Vec<String> {
        effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Backend(Command::Discord(DiscordCommand::ServerPreview { server })) => {
                    Some(server.clone())
                }
                _ => None,
            })
            .collect()
    };
    assert_eq!(
        asked(&app.dispatch(Action::PreviewServer("discord:10".into()))),
        ["discord:10"]
    );
    assert!(
        app.state.server_previews.is_empty(),
        "nothing shows until Discord answers"
    );
    app.apply(Event::ServerPreview {
        server: "discord:10".into(),
        result: Ok(chat::ServerPreview {
            online: Some(3999),
            discoverable: true,
        }),
    });
    let preview = app
        .state
        .server_previews
        .get("discord:10")
        .expect("what Discord said");
    assert_eq!(preview.online, Some(3999));
    assert!(preview.discoverable);
    assert!(
        asked(&app.dispatch(Action::PreviewServer("discord:10".into()))).is_empty(),
        "the server's answer stands"
    );
    assert!(
        asked(&app.dispatch(Action::PreviewServer("friends".into()))).is_empty(),
        "only Discord's servers have one"
    );
}

#[test]
#[cfg(feature = "discord")]
fn a_server_tags_card_asks_for_its_servers_profile_and_keeps_the_answer() {
    use backcord_discord::service::{Snapshot, Status};
    let mut app = connected();
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        ..Default::default()
    }));
    let asked = |effects: &[Effect]| -> Vec<String> {
        effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Backend(Command::Discord(DiscordCommand::TagServer { server })) => {
                    Some(server.clone())
                }
                _ => None,
            })
            .collect()
    };
    // The account needn't be in the server: the tag's card asks all the same.
    assert_eq!(
        asked(&app.dispatch(Action::OpenServerTag("discord:10".into()))),
        ["discord:10"]
    );
    assert_eq!(
        app.state.tag_server, None,
        "the card shows the tag alone until Discord answers"
    );
    let shown = chat::TagServer {
        name: "Aliens".into(),
        description: "We come in peace".into(),
        members: Some(4644),
        online: Some(1200),
        ..Default::default()
    };
    let answer = |server: &str, result: chat::TagServerAnswer| Event::TagServer {
        server: server.into(),
        result,
    };
    app.apply(answer("discord:10", Ok(Some(shown.clone()))));
    let kept = Some(("discord:10".to_owned(), Ok(Some(shown))));
    assert_eq!(app.state.tag_server, kept);
    // Opened again, it asks again, which Discord's service answers from what
    // it fetched lately; a failure then leaves what the card showed.
    assert_eq!(
        asked(&app.dispatch(Action::OpenServerTag("discord:10".into()))),
        ["discord:10"]
    );
    app.apply(answer("discord:10", Err("Discord is out of reach".into())));
    assert_eq!(app.state.tag_server, kept);
    // Only the last server's answer is kept: a private one, then one that
    // failed, which opening its card again forgets while it asks anew. An
    // earlier card's, late, is left.
    app.dispatch(Action::OpenServerTag("discord:11".into()));
    app.apply(answer("discord:11", Ok(None)));
    app.apply(answer("discord:10", Ok(None)));
    assert_eq!(app.state.tag_server, Some(("discord:11".into(), Ok(None))));
    app.dispatch(Action::OpenServerTag("discord:12".into()));
    app.apply(answer("discord:12", Err("Discord is out of reach".into())));
    assert_eq!(
        asked(&app.dispatch(Action::OpenServerTag("discord:12".into()))),
        ["discord:12"]
    );
    assert_eq!(app.state.tag_server, None, "it loads again");
    assert!(
        asked(&app.dispatch(Action::OpenServerTag("friends".into()))).is_empty(),
        "only Discord's servers have tags"
    );
}

/// A profile whose wishlist is at `id`.
#[cfg(feature = "discord")]
fn profile_with_wishlist(id: Option<&str>) -> chat::OwnProfile {
    chat::OwnProfile {
        fallback: chat::Profile {
            wishlist_place: id.map(|id| chat::WishlistPlace {
                id: id.to_owned(),
                private: false,
            }),
            ..Default::default()
        },
        ..Default::default()
    }
}

#[cfg(feature = "discord")]
fn wishlist_asked(effects: &[Effect]) -> Option<&str> {
    match effects {
        [Effect::Backend(Command::Discord(DiscordCommand::Wishlist { id }))] => Some(id),
        _ => None,
    }
}

/// The account's card keeps its main profile: a card of the account opened
/// in a server, whose banner, bio and theme are the server's, leaves it be.
#[test]
fn the_account_card_keeps_the_main_profile_not_a_servers() {
    let mut app = Application::default();
    app.state.discord_user = Some("1".into());
    let main = Profile {
        id: "1".into(),
        bio: "main".into(),
        theme: Some([1, 2]),
        ..Default::default()
    };
    app.apply(Event::Profile {
        room: None,
        user: "1".into(),
        result: Ok(main.clone()),
    });
    app.apply(Event::KeptProfile {
        user: "1".into(),
        profile: Profile {
            bio: "server".into(),
            theme: Some([3, 4]),
            joined: Some("1 September 2026".into()),
            ..main.clone()
        },
    });
    app.apply(Event::Profile {
        room: None,
        user: "1".into(),
        result: Ok(Profile {
            bio: "server".into(),
            joined: Some("1 September 2026".into()),
            ..main.clone()
        }),
    });
    assert_eq!(app.state.account_profile.as_deref(), Some(&main));
}

#[cfg(feature = "discord")]
#[test]
fn the_wishlist_is_asked_for_only_when_its_tab_opens() {
    let mut app = discord_server();
    app.dispatch(Action::EditProfile);
    let loaded = app.apply(Event::OwnProfile {
        server: None,
        result: Ok(profile_with_wishlist(Some("90"))),
    });
    assert_eq!(wishlist_asked(&loaded), None, "not with the profile");
    assert_eq!(
        wishlist_asked(&app.dispatch(Action::OpenWishlist)),
        Some("90")
    );
    let editor = |app: &Application| app.state.profile_editor.clone().unwrap();
    assert_eq!(editor(&app).wishlist, chat::Wishlist::Loading);
    assert_eq!(
        wishlist_asked(&app.dispatch(Action::OpenWishlist)),
        None,
        "once"
    );

    // Another's answer changes nothing, and this one's stays.
    let items = chat::Wishlist::Loaded(crate::application::shop::preview_wishlist());
    app.apply(Event::Wishlist {
        id: "91".into(),
        wishlist: items.clone(),
    });
    assert_eq!(editor(&app).wishlist, chat::Wishlist::Loading);
    app.apply(Event::Wishlist {
        id: "90".into(),
        wishlist: items.clone(),
    });
    assert_eq!(editor(&app).wishlist, items);
    assert_eq!(wishlist_asked(&app.dispatch(Action::OpenWishlist)), None);
}

#[cfg(feature = "discord")]
#[test]
fn a_wishlist_that_failed_is_asked_for_again() {
    let mut app = discord_server();
    app.dispatch(Action::EditProfile);
    app.apply(Event::OwnProfile {
        server: None,
        result: Ok(profile_with_wishlist(Some("90"))),
    });
    app.dispatch(Action::OpenWishlist);
    app.apply(Event::Wishlist {
        id: "90".into(),
        wishlist: chat::Wishlist::Failed,
    });
    assert_eq!(
        app.state.profile_editor.as_ref().unwrap().wishlist,
        chat::Wishlist::Failed
    );
    assert_eq!(
        wishlist_asked(&app.dispatch(Action::OpenWishlist)),
        Some("90")
    );
}

#[cfg(feature = "discord")]
#[test]
fn a_wishlist_opened_early_waits_for_the_profile() {
    let mut app = discord_server();
    app.dispatch(Action::EditProfile);
    assert_eq!(wishlist_asked(&app.dispatch(Action::OpenWishlist)), None);
    let wishlist = |app: &Application| app.state.profile_editor.clone().unwrap().wishlist;
    assert_eq!(wishlist(&app), chat::Wishlist::Loading);
    let loaded = app.apply(Event::OwnProfile {
        server: None,
        result: Ok(profile_with_wishlist(Some("90"))),
    });
    assert_eq!(wishlist_asked(&loaded), Some("90"));

    // A profile that didn't come can't say where it is, and that's the end of it.
    let mut app = discord_server();
    app.dispatch(Action::EditProfile);
    app.dispatch(Action::OpenWishlist);
    app.apply(Event::OwnProfile {
        server: None,
        result: Err("no".into()),
    });
    assert_eq!(wishlist(&app), chat::Wishlist::Failed);
}

/// A profile asked for in one server doesn't fill the card opened since in
/// another.
#[test]
fn a_late_profile_of_another_server_is_left() {
    let mut app = Application::default();
    app.state.profile = Some(Arc::new(ProfileView {
        profile: Profile {
            id: "7".into(),
            ..Default::default()
        },
        room: Some("discord:11:1".into()),
        loading: true,
        ..Default::default()
    }));
    for (room, loading) in [("discord:10:1", true), ("discord:11:1", false)] {
        app.apply(Event::Profile {
            room: Some(room.into()),
            user: "7".into(),
            result: Ok(Profile {
                id: "7".into(),
                bio: room.into(),
                ..Default::default()
            }),
        });
        let view = app.state.profile.as_ref().unwrap();
        assert_eq!(view.loading, loading);
        assert_eq!(view.profile.bio == room, !loading);
    }
}

#[cfg(feature = "discord")]
/// A full profile on screen with a public wishlist at 90, and a game on its board.
fn full_profile_with_tabs(large: bool) -> Application {
    let mut app = Application::default();
    app.state.profile = Some(Arc::new(ProfileView {
        profile: Profile {
            id: "2".into(),
            wishlist_place: Some(chat::WishlistPlace {
                id: "90".into(),
                private: false,
            }),
            widgets: vec![chat::ProfileWidget {
                title: "Want to Play".into(),
                lists_games: true,
                games: vec![chat::ProfileGame {
                    id: "7".into(),
                    name: "Unknown game".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        },
        large,
        ..Default::default()
    }));
    app
}

#[cfg(feature = "discord")]
#[test]
fn someone_elses_lists_are_asked_for_only_when_a_full_profiles_tab_opens() {
    // A card asks for nothing.
    let mut card = full_profile_with_tabs(false);
    assert!(
        card.dispatch(Action::OpenProfileTab(ProfileTab::Wishlist))
            .is_empty()
    );

    let mut app = full_profile_with_tabs(true);
    let asked = app.dispatch(Action::OpenProfileTab(ProfileTab::Wishlist));
    assert_eq!(wishlist_asked(&asked), Some("90"));
    assert!(
        app.dispatch(Action::OpenProfileTab(ProfileTab::Wishlist))
            .is_empty(),
        "once"
    );
    // Only the list it asked for counts.
    app.apply(Event::Wishlist {
        id: "91".into(),
        wishlist: chat::Wishlist::Hidden,
    });
    let wishlist = |app: &Application| app.state.profile.as_ref().unwrap().profile.wishlist.clone();
    assert_eq!(wishlist(&app), chat::Wishlist::Loading);
    app.apply(Event::Wishlist {
        id: "90".into(),
        wishlist: chat::Wishlist::Hidden,
    });
    assert_eq!(wishlist(&app), chat::Wishlist::Hidden);
    assert!(
        app.dispatch(Action::OpenProfileTab(ProfileTab::Wishlist))
            .is_empty(),
        "private stays private"
    );

    let asked = app.dispatch(Action::OpenProfileTab(ProfileTab::Board));
    let [Effect::Backend(Command::Discord(DiscordCommand::ProfileBoard { user, widgets }))] =
        asked.as_slice()
    else {
        panic!("it should ask for the names on the board");
    };
    assert_eq!(user, "2");
    let mut named = widgets.clone();
    named[0].games[0].name = "Made-up Racers".into();
    assert!(
        app.dispatch(Action::OpenProfileTab(ProfileTab::Board))
            .is_empty(),
        "once"
    );
    app.apply(Event::ProfileBoard {
        user: "2".into(),
        widgets: named,
    });
    let profile = app.state.profile.as_ref().unwrap().profile.clone();
    assert!(profile.board_named);
    assert_eq!(profile.widgets[0].games[0].name, "Made-up Racers");
}

/// A game moved from one list to another between two answers: the board kept
/// for its names was the old one, as the games alone were the same.
#[cfg(feature = "discord")]
#[test]
fn a_game_moved_to_another_list_shows_there_once_read_again() {
    let mut app = full_profile_with_tabs(true);
    app.dispatch(Action::OpenProfileTab(ProfileTab::Board));
    let mut fetched = app.state.profile.as_ref().unwrap().profile.clone();
    fetched.widgets[0].title = "Games I Like".into();
    let view = app.state.profile.as_mut().map(Arc::make_mut).unwrap();
    view.refreshing = true;
    app.apply(Event::Profile {
        room: None,
        user: "2".into(),
        result: Ok(fetched),
    });
    let profile = &app.state.profile.as_ref().unwrap().profile;
    assert_eq!(profile.widgets[0].title, "Games I Like");
}

#[cfg(feature = "discord")]
#[test]
fn a_profile_coming_after_a_tab_opened_keeps_what_it_asked_and_asks_what_it_didnt() {
    let mut app = full_profile_with_tabs(true);
    {
        let view = app.state.profile.as_mut().map(Arc::make_mut).unwrap();
        view.loading = true;
        view.profile.wishlist_place = None;
    }
    assert!(
        app.dispatch(Action::OpenProfileTab(ProfileTab::Wishlist))
            .is_empty(),
        "the profile will say where it is"
    );
    let fresh = Profile {
        id: "2".into(),
        wishlist_place: Some(chat::WishlistPlace {
            id: "90".into(),
            private: false,
        }),
        ..Default::default()
    };
    let asked = app.apply(Event::Profile {
        room: None,
        user: "2".into(),
        result: Ok(fresh),
    });
    assert_eq!(wishlist_asked(&asked), Some("90"));
}

#[cfg(feature = "discord")]
#[test]
fn recent_activity_is_asked_for_once_when_the_activity_tab_opens() {
    let mut app = full_profile_with_tabs(true);
    let asked = app.dispatch(Action::OpenProfileTab(ProfileTab::Activity));
    assert!(matches!(
        asked.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::ProfileRecent { user }))] if user == "2"
    ));
    assert!(
        app.dispatch(Action::OpenProfileTab(ProfileTab::Activity))
            .is_empty()
    );
    app.apply(Event::ProfileRecent {
        user: "2".into(),
        recent: vec![chat::RecentActivity {
            title: "A song".into(),
            ..Default::default()
        }],
    });
    let view = app.state.profile.as_ref().unwrap();
    assert_eq!(view.profile.recent[0].title, "A song");
    // A card asks for none of it.
    let mut card = full_profile_with_tabs(false);
    assert!(
        card.dispatch(Action::OpenProfileTab(ProfileTab::Activity))
            .is_empty()
    );
}

/// The backend stopped with a tab's answer owed: it used to show as on its
/// way for good, and was never asked for again.
#[cfg(feature = "discord")]
#[test]
fn a_tab_waiting_as_the_backend_stops_is_asked_for_again() {
    let mut app = full_profile_with_tabs(true);
    let asked = app.dispatch(Action::OpenProfileTab(ProfileTab::Wishlist));
    assert_eq!(wishlist_asked(&asked), Some("90"));
    app.dispatch(Action::OpenProfileTab(ProfileTab::Activity));
    app.stopped();
    let profile = &app.state.profile.as_ref().unwrap().profile;
    assert_eq!(profile.wishlist, chat::Wishlist::Failed);
    assert!(!profile.recent_asked);
    let asked = app.dispatch(Action::OpenProfileTab(ProfileTab::Wishlist));
    assert_eq!(asked.len(), 2, "both are asked for again");
}

#[cfg(feature = "discord")]
#[test]
fn a_profile_without_a_wishlist_has_an_empty_one() {
    let mut app = discord_server();
    app.dispatch(Action::EditProfile);
    app.apply(Event::OwnProfile {
        server: None,
        result: Ok(profile_with_wishlist(None)),
    });
    assert_eq!(wishlist_asked(&app.dispatch(Action::OpenWishlist)), None);
    assert_eq!(
        app.state.profile_editor.as_ref().unwrap().wishlist,
        chat::Wishlist::Loaded(Vec::new())
    );
}

/// Badge Spoofer shows the badges chosen on this account's own profile
/// alone, sends Discord nothing, and leaves anyone else's as Discord said.
#[test]
fn badge_spoofer_dresses_only_this_accounts_profile_and_tells_discord_nothing() {
    use crate::badge_spoofer::{BadgeSpoofer, NITRO};
    let mut app = Application::default();
    app.state.discord_user = Some("42".into());
    let bravery = crate::chat::ProfileBadge {
        id: "hypesquad_house_1".into(),
        description: "HypeSquad Bravery".into(),
        icon: crate::badge_spoofer::icon("8a88d63823d8a71cd5e390baa45efa02"),
        link: None,
        level: None,
        level_icon: None,
    };
    let profile = |id: &str| Profile {
        id: id.into(),
        badges: vec![bravery.clone()],
        ..Default::default()
    };
    let (own, other) = (profile("42"), profile("7"));
    assert_eq!(
        app.state.badge_spoofer,
        BadgeSpoofer::OFF,
        "off as it starts"
    );
    assert_eq!(
        *app.state.shown_badges(&own),
        *std::slice::from_ref(&bravery)
    );

    let settings = BadgeSpoofer {
        on: true,
        nitro: 1 << 2,
        ..BadgeSpoofer::OFF
    }
    .with(0, true);
    assert!(
        app.dispatch(Action::SpoofBadges(settings)).is_empty(),
        "nothing goes to Discord"
    );
    let shown = app.state.shown_badges(&own);
    assert_eq!(
        shown
            .iter()
            .map(|badge| badge.description.as_str())
            .collect::<Vec<_>>(),
        ["Discord Staff", "HypeSquad Bravery", "Nitro Silver"]
    );
    assert!(shown[2].icon.contains(NITRO[2].hash));
    assert_eq!(
        *app.state.shown_badges(&other),
        *std::slice::from_ref(&bravery)
    );
    assert_eq!(
        own.badges,
        *std::slice::from_ref(&bravery),
        "the profile itself stays"
    );

    app.dispatch(Action::SpoofBadges(BadgeSpoofer {
        on: false,
        ..settings
    }));
    assert_eq!(*app.state.shown_badges(&own), [bravery]);
}

/// A fetched profile's theme stays known for the person's call tile, which
/// runs down its colours as Phoenix's does, and goes once they take it
/// off; no profile is fetched for it.
#[test]
fn a_fetched_profiles_theme_is_kept_for_call_tiles() {
    let mut app = Application::default();
    let themed = Profile {
        id: "7".into(),
        theme: Some([0x44_10_07, 0x06_01_00]),
        ..Default::default()
    };
    app.apply(Event::Profile {
        room: None,
        user: "7".into(),
        result: Ok(themed.clone()),
    });
    assert_eq!(
        app.state.profile_themes.get("7"),
        Some(&[0x44_10_07, 0x06_01_00])
    );
    app.apply(Event::Profile {
        room: None,
        user: "7".into(),
        result: Ok(Profile {
            theme: None,
            ..themed
        }),
    });
    assert!(app.state.profile_themes.is_empty(), "taken off");
}

#[test]
#[cfg(feature = "discord")]
fn a_chosen_typing_indicator_saves_and_reset_sends_discords_own_line() {
    use crate::chat::typing_style::{TypingAnimation, TypingEmoji, TypingStyle};
    let mut app = discord_server();
    app.state.discord_user = Some("1".into());
    app.dispatch(Action::EditProfile);
    app.apply(Event::OwnProfile {
        server: None,
        result: Ok(chat::OwnProfile::default()),
    });
    let editor = app.state.profile_editor.as_ref().unwrap();
    assert!(editor.change().is_none() && editor.typing_style.is_none());

    let saved = |effects: Vec<Effect>| match effects.as_slice() {
        [
            Effect::Backend(Command::Discord(DiscordCommand::SaveProfile {
                server: None,
                change,
            })),
        ] => change.typing_style.clone(),
        other => panic!("{} effects", other.len()),
    };
    let style = TypingStyle {
        emojis: ["🔥", "✨", "💬"]
            .map(|emoji| TypingEmoji::Unicode(emoji.into()))
            .to_vec(),
        animation: TypingAnimation::Wave,
        suggestion: 1,
    };
    app.dispatch(Action::ChooseTypingStyle(Some(style.clone())));
    assert_eq!(
        saved(app.dispatch(Action::SaveProfile)),
        Some(Some(style.clone()))
    );
    app.apply(Event::ProfileSaved {
        server: None,
        result: Ok(()),
    });
    let profile = app.state.profile_editor.as_ref().unwrap().profile.clone();
    app.apply(Event::OwnProfile {
        server: None,
        result: Ok(profile.unwrap()),
    });
    let editor = app.state.profile_editor.as_ref().unwrap();
    assert!(editor.change().is_none(), "saved, it's no longer a change");
    assert_eq!(editor.kept_typing.as_ref(), Some(&style));
    assert_eq!(editor.typing_style.as_ref(), Some(&style), "it stays shown");

    // One that says nothing is Discord's own line, which goes as null.
    app.dispatch(Action::ChooseTypingStyle(Some(TypingStyle::default())));
    assert!(
        app.state
            .profile_editor
            .as_ref()
            .unwrap()
            .typing_style
            .is_none()
    );
    assert_eq!(saved(app.dispatch(Action::SaveProfile)), Some(None));
}

/// The connection stopping while the board is saved leaves nothing waiting
/// for an answer: the order goes back, and the next one is sent.
#[cfg(feature = "discord")]
#[test]
fn a_board_being_saved_as_the_connection_stops_can_be_saved_again() {
    let mut app = full_profile_with_tabs(true);
    app.state.discord_online = true;
    app.state.discord_user = Some("2".into());
    let view = Arc::make_mut(app.state.profile.as_mut().expect("the profile"));
    view.profile.widgets[0].games = ["7", "8", "9"]
        .map(|id| chat::ProfileGame {
            id: id.into(),
            ..Default::default()
        })
        .into();
    let carry = |game: &str, to: usize| Action::MoveBoardGame {
        list: chat::BoardList::WantToPlay,
        game: game.into(),
        to,
    };
    assert_eq!(app.dispatch(carry("7", 2)).len(), 1);
    assert!(app.dispatch(carry("9", 0)).is_empty(), "it waits");
    app.stopped();
    let view = app.state.profile.as_ref().expect("the profile");
    let ids: Vec<&str> = view.profile.widgets[0]
        .games
        .iter()
        .map(|game| game.id.as_str())
        .collect();
    assert_eq!(ids, ["7", "8", "9"], "as Discord has it");
    app.state.discord_online = true;
    assert!(matches!(
        app.dispatch(carry("7", 2)).as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::SaveProfile { server: None, .. }
        ))]
    ));
}

#[cfg(feature = "discord")]
#[test]
fn ones_own_board_is_put_in_another_order_and_saved_one_save_at_a_time() {
    let mut app = full_profile_with_tabs(true);
    app.state.discord_online = true;
    let ids = |app: &Application| -> Vec<String> {
        let view = app.state.profile.as_ref().expect("the profile");
        let games = &view.profile.widgets[0].games;
        games.iter().map(|game| game.id.clone()).collect()
    };
    let view = Arc::make_mut(app.state.profile.as_mut().expect("the profile"));
    view.profile.widgets[0].games = ["7", "8", "9"]
        .map(|id| chat::ProfileGame {
            id: id.into(),
            ..Default::default()
        })
        .into();
    let carry = |game: &str, to: usize| Action::MoveBoardGame {
        list: chat::BoardList::WantToPlay,
        game: game.into(),
        to,
    };
    let sent = |effects: &[Effect]| -> Vec<String> {
        let [
            Effect::Backend(Command::Discord(DiscordCommand::SaveProfile {
                server: None,
                change,
            })),
        ] = effects
        else {
            panic!("it should save the board");
        };
        assert_eq!(change.board.len(), 1);
        let games = change.board[0].games.iter();
        games.map(|game| game.id.clone()).collect()
    };
    assert!(app.dispatch(carry("7", 2)).is_empty(), "someone else's");
    app.state.discord_user = Some("2".into());
    assert!(app.dispatch(carry("7", 0)).is_empty(), "where it was");
    let effects = app.dispatch(carry("7", 2));
    assert_eq!(sent(&effects), ["8", "9", "7"]);
    assert_eq!(ids(&app), ["8", "9", "7"], "it shows at once");
    // Another waits for the first to be saved.
    assert!(app.dispatch(carry("9", 0)).is_empty());
    let effects = app.apply(Event::ProfileSaved {
        server: None,
        result: Ok(()),
    });
    assert_eq!(sent(&effects), ["9", "8", "7"]);
    // Refused, it goes back as Discord has it.
    let effects = app.apply(Event::ProfileSaved {
        server: None,
        result: Err("No.".into()),
    });
    assert!(effects.is_empty());
    assert_eq!(ids(&app), ["8", "9", "7"]);
    assert_eq!(app.state.notice.as_deref(), Some("No."));
    // One made while another is saved goes, with the profile closed by then.
    app.dispatch(carry("7", 0));
    assert!(app.dispatch(carry("9", 0)).is_empty());
    app.state.profile = None;
    let effects = app.apply(Event::ProfileSaved {
        server: None,
        result: Ok(()),
    });
    assert_eq!(sent(&effects), ["9", "7", "8"]);
}

/// The profile asked for again while it shows came back with the board as it
/// was before a game was dragged, and undid the drag on screen.
#[cfg(feature = "discord")]
#[test]
fn a_refresh_from_before_ones_board_was_moved_leaves_it_as_moved() {
    let ids = |app: &Application| -> Vec<String> {
        let view = app.state.profile.as_ref().expect("the profile");
        let games = &view.profile.widgets[0].games;
        games.iter().map(|game| game.id.clone()).collect()
    };
    let opened = || {
        let mut app = full_profile_with_tabs(true);
        app.state.discord_online = true;
        app.state.discord_user = Some("2".into());
        let view = Arc::make_mut(app.state.profile.as_mut().expect("the profile"));
        view.room = Some("discord:@me:0".into());
        view.profile.widgets[0].games = ["7", "8", "9"]
            .map(|id| chat::ProfileGame {
                id: id.into(),
                ..Default::default()
            })
            .into();
        let before = view.profile.clone();
        (app, before)
    };
    let refresh = |app: &mut Application| {
        let view = Arc::make_mut(app.state.profile.as_mut().expect("the profile"));
        view.asked = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(20));
        app.apply(Event::ProfileChanged { user: "2".into() });
        assert!(app.state.profile.as_ref().expect("the profile").refreshing);
    };
    let carry = || Action::MoveBoardGame {
        list: chat::BoardList::WantToPlay,
        game: "7".into(),
        to: 2,
    };
    let answer = |profile: &Profile| Event::Profile {
        room: Some("discord:@me:0".into()),
        user: "2".into(),
        result: Ok(profile.clone()),
    };
    let saved = |result| Event::ProfileSaved {
        server: None,
        result,
    };

    // Asked for before the drag, answered after it was saved.
    let (mut app, before) = opened();
    refresh(&mut app);
    assert_eq!(app.dispatch(carry()).len(), 1);
    app.apply(saved(Ok(())));
    app.apply(answer(&before));
    assert_eq!(ids(&app), ["8", "9", "7"]);
    // One asked for since says what Discord has.
    refresh(&mut app);
    app.apply(answer(&before));
    assert_eq!(ids(&app), ["7", "8", "9"]);

    // Asked for while it's saved.
    let (mut app, before) = opened();
    app.dispatch(carry());
    refresh(&mut app);
    app.apply(answer(&before));
    assert_eq!(ids(&app), ["8", "9", "7"]);
    // Refused, it's as Discord has it, and is read again.
    app.apply(saved(Err("No.".into())));
    assert_eq!(ids(&app), ["7", "8", "9"]);
    assert!(app.state.profile.as_ref().expect("the profile").changed);
}
