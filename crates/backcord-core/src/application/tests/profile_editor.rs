//! Editing the main profile and a server's.

use super::*;

#[test]
#[cfg(feature = "discord")]
fn a_server_profile_is_edited_as_discords_per_server_profile_editor_does() {
    use MenuChoice::*;
    use chat::{OwnProfile, PickedPicture, ProfilePicture};
    let mut app = discord_server();
    let choices = app.menu_choices("discord:10");
    let at = |choice| choices.iter().position(|known| *known == choice);
    assert!(
        at(HideMuted) < at(EditServerProfile) && at(EditServerProfile) < at(CopyLink),
        "anyone may, though she may not change her nickname"
    );
    assert_eq!(
        app.header_choices("discord:10"),
        [
            ServerSettings,
            ServerNotifications,
            PrivacySettings,
            EditServerProfile,
            HideMuted,
            LeaveServer,
            CopyId
        ],
        "as Discord's dropdown orders them"
    );

    // Opening it asks Discord for her profile there.
    assert!(matches!(
        app.dispatch(Action::EditServerProfile("discord:10:11".into())).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::OwnProfile { server }))]
            if server.as_deref() == Some("discord:10")
    ));
    let editor = app.state.profile_editor.as_ref().unwrap();
    assert!(editor.loading() && !editor.may_rename && !editor.nitro());
    assert_eq!(editor.server_name, "Test");
    let profile = OwnProfile {
        name: String::new(),
        pronouns: "she/her".into(),
        bio: String::new(),
        avatar: Some("server-avatar.png".into()),
        banner: None,
        accent: None,
        fallback: chat::Profile {
            name: "Alice".into(),
            avatar: Some("alice.png".into()),
            ..Default::default()
        },
    };
    let pictures = |app: &mut Application| {
        app.apply(Event::OwnProfile {
            server: Some("discord:10".into()),
            result: Ok(profile.clone()),
        })
        .into_iter()
        .flat_map(|effect| match effect {
            Effect::Backend(Command::Discord(DiscordCommand::Pictures(urls))) => urls,
            _ => vec![],
        })
        .collect::<Vec<_>>()
    };
    assert_eq!(
        pictures(&mut app),
        ["server-avatar.png", "alice.png"],
        "the server's avatar and the main profile's, through the picture cache"
    );
    let editor = app.state.profile_editor.as_ref().unwrap();
    assert_eq!(editor.pronouns, "she/her");
    assert!(editor.change().is_none());

    // Without Nitro, she changes her pronouns, not her bio or pictures.
    for (field, text) in [
        (ProfileText::Name, "Ally"),
        (ProfileText::Pronouns, "they/them "),
        (ProfileText::Bio, "Hi"),
    ] {
        app.dispatch(Action::WriteProfile {
            field,
            text: text.into(),
        });
    }
    assert!(
        app.dispatch(Action::PickProfilePicture {
            kind: ProfilePicture::Avatar,
            path: "cat.png".into(),
        })
        .is_empty()
    );
    let saved = |effects: Vec<Effect>| match effects.as_slice() {
        [Effect::Backend(Command::Discord(DiscordCommand::SaveProfile { server, change }))] => {
            assert_eq!(server.as_deref(), Some("discord:10"));
            change.clone()
        }
        other => panic!("{} effects", other.len()),
    };
    let change = saved(app.dispatch(Action::SaveProfile));
    assert_eq!(change.pronouns.as_deref(), Some("they/them"));
    assert!(change.name.is_none() && change.bio.is_none() && change.avatar.is_none());
    assert!(app.dispatch(Action::SaveProfile).is_empty(), "once");
    app.apply(Event::ProfileSaved {
        server: Some("discord:10".into()),
        result: Err("Discord said no".into()),
    });
    let editor = app.state.profile_editor.as_ref().unwrap();
    assert!(!editor.saving && editor.error.as_deref() == Some("Discord said no"));
    app.dispatch(Action::CloseProfileEditor);
    assert!(app.state.profile_editor.is_none());

    // With Nitro and Change Nickname, everything; a new avatar, then the
    // banner left to the main profile's.
    change_server(&mut app, |server| {
        use backcord_discord::ready::permission;
        let bits =
            permission::VIEW_CHANNEL | permission::SEND_MESSAGES | permission::CHANGE_NICKNAME;
        server.put_role(
            &serde_json::json!({"id": "10", "name": "@everyone", "position": 0,
                                            "permissions": bits.to_string()}),
        );
    });
    let mut snapshot = backcord_discord::service::Snapshot::clone(app.discord.as_ref().unwrap());
    snapshot.account = Some(backcord_discord::service::Account {
        username: String::new(),
        name: "Alice".into(),
        avatar: "alice.png".into(),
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
    app.apply(discord_event(snapshot));
    app.dispatch(Action::EditServerProfile("discord:10".into()));
    pictures(&mut app);
    let editor = app.state.profile_editor.as_ref().unwrap();
    assert!(editor.may_rename && editor.nitro() && !editor.upgrade());
    app.dispatch(Action::WriteProfile {
        field: ProfileText::Name,
        text: "Ally".into(),
    });
    app.dispatch(Action::WriteProfile {
        field: ProfileText::Bio,
        text: "x".repeat(BIO_LIMIT + 1),
    });
    let editor = app.state.profile_editor.as_ref().unwrap();
    assert_eq!(editor.too_long(), Some(ProfileText::Bio));
    assert!(app.dispatch(Action::SaveProfile).is_empty(), "too long");
    app.dispatch(Action::WriteProfile {
        field: ProfileText::Bio,
        text: "Here for #general.".into(),
    });
    assert!(matches!(
        app.dispatch(Action::PickProfilePicture {
            kind: ProfilePicture::Avatar,
            path: "cat.png".into(),
        })
        .as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::ProfilePicture {
                kind: ProfilePicture::Avatar,
                ..
            }
        ))]
    ));
    assert!(
        app.dispatch(Action::SaveProfile).is_empty(),
        "while it reads"
    );
    let picked = PickedPicture {
        mime: "image/png",
        data: Arc::from(&b"png"[..]),
        preview: Arc::default(),
        studio: None,
    };
    app.apply(Event::ProfilePicture {
        kind: ProfilePicture::Avatar,
        path: "cat.png".into(),
        result: Ok(picked),
    });
    let editor = app.state.profile_editor.as_ref().unwrap();
    assert!(editor.picture(ProfilePicture::Avatar).1.is_some());
    assert!(editor.resettable(ProfilePicture::Avatar));
    assert!(
        !editor.resettable(ProfilePicture::Banner),
        "it has none of its own"
    );
    app.dispatch(Action::ResetProfilePicture(ProfilePicture::Banner));
    let change = saved(app.dispatch(Action::SaveProfile));
    assert_eq!(change.name.as_deref(), Some("Ally"));
    assert_eq!(change.bio.as_deref(), Some("Here for #general."));
    assert!(matches!(&change.avatar, Some(Some(picked)) if &*picked.data == b"png"));
    assert!(change.banner.is_none(), "nothing to reset");
    app.apply(Event::ProfileSaved {
        server: Some("discord:10".into()),
        result: Ok(()),
    });
    assert!(
        app.state
            .profile_editor
            .as_ref()
            .unwrap()
            .change()
            .is_none(),
        "it stays open with nothing left to save"
    );

    // Resetting the server avatar sends none, so the main one shows.
    app.dispatch(Action::EditServerProfile("discord:10".into()));
    pictures(&mut app);
    app.dispatch(Action::ResetProfilePicture(ProfilePicture::Avatar));
    let editor = app.state.profile_editor.as_ref().unwrap();
    assert_eq!(editor.picture(ProfilePicture::Avatar), (None, None));
    let change = saved(app.dispatch(Action::SaveProfile));
    assert!(matches!(change.avatar, Some(None)));
    assert!(matches!(
        app.dispatch(Action::UnlockNitro).as_slice(),
        [Effect::OpenPage(page)] if page == "https://discord.com/nitro"
    ));
}

#[test]
#[cfg(feature = "discord")]
fn the_main_profile_is_edited_as_discords_profile_editor_does() {
    use chat::{OwnProfile, PickedPicture, ProfilePicture};
    let mut app = Application::default();
    assert!(
        app.dispatch(Action::EditProfile).is_empty(),
        "not without Discord"
    );
    let mut app = discord_server();
    // The account's own profile comes too, for its theme and name style,
    // when the account is known.
    assert!(matches!(
        app.dispatch(Action::EditProfile).as_slice(),
        [
            Effect::Backend(Command::Discord(DiscordCommand::OwnProfile {
                server: None
            })),
            ..
        ]
    ));
    let profile = OwnProfile {
        name: "Alice".into(),
        bio: "Hi".into(),
        avatar: Some("alice.png".into()),
        accent: Some(0xff0000),
        fallback: chat::Profile {
            name: "alice".into(),
            avatar: Some("default.png".into()),
            ..Default::default()
        },
        ..Default::default()
    };
    let load = |app: &mut Application| {
        app.apply(Event::OwnProfile {
            server: None,
            result: Ok(profile.clone()),
        });
    };
    // A server's answer doesn't fill it.
    app.apply(Event::OwnProfile {
        server: Some("discord:10".into()),
        result: Ok(OwnProfile::default()),
    });
    assert!(app.state.profile_editor.as_ref().unwrap().loading());
    load(&mut app);
    let editor = app.state.profile_editor.as_ref().unwrap();
    assert_eq!(
        (editor.name.as_str(), editor.colour.as_str()),
        ("Alice", "#ff0000")
    );
    // Without Nitro: everything but the banner, which the colour stands in for.
    assert!(editor.may_write(ProfileText::Name) && editor.may_write(ProfileText::Bio));
    assert!(editor.may_write(ProfileText::Colour));
    assert!(
        editor.may_picture(ProfilePicture::Avatar) && !editor.may_picture(ProfilePicture::Banner)
    );
    assert!(editor.change().is_none());

    let write = |app: &mut Application, field, text: &str| {
        app.dispatch(Action::WriteProfile {
            field,
            text: text.into(),
        });
    };
    write(&mut app, ProfileText::Name, "Ally");
    write(&mut app, ProfileText::Bio, "Hello");
    write(&mut app, ProfileText::Colour, "teal");
    assert!(app.dispatch(Action::SaveProfile).is_empty(), "not a colour");
    write(&mut app, ProfileText::Colour, "#00f");
    // The bar's Reset puts back what Discord has.
    app.dispatch(Action::UndoProfileEdits);
    let editor = app.state.profile_editor.as_ref().unwrap();
    assert_eq!((editor.name.as_str(), editor.bio.as_str()), ("Alice", "Hi"));
    assert_eq!(editor.colour, "#ff0000");
    assert!(editor.change().is_none());
    write(&mut app, ProfileText::Name, "Ally");
    write(&mut app, ProfileText::Bio, "Hello");
    write(&mut app, ProfileText::Colour, "#00f");
    assert!(
        app.dispatch(Action::PickProfilePicture {
            kind: ProfilePicture::Banner,
            path: "sky.png".into(),
        })
        .is_empty(),
        "a banner takes Nitro"
    );
    let gif = PickedPicture {
        mime: "image/gif",
        data: Arc::from(&b"gif"[..]),
        preview: Arc::default(),
        studio: None,
    };
    let read = |app: &mut Application, picked: &PickedPicture| {
        assert_eq!(
            app.dispatch(Action::PickProfilePicture {
                kind: ProfilePicture::Avatar,
                path: "cat.gif".into(),
            })
            .len(),
            1
        );
        app.apply(Event::ProfilePicture {
            kind: ProfilePicture::Avatar,
            path: "cat.gif".into(),
            result: Ok(picked.clone()),
        });
    };
    read(&mut app, &gif);
    let editor = app.state.profile_editor.as_ref().unwrap();
    assert_eq!(
        editor.error.as_deref(),
        Some("An animated avatar takes Nitro.")
    );
    assert_eq!(editor.picture(ProfilePicture::Avatar).0, Some("alice.png"));
    // Remove Avatar goes back to Discord's default.
    app.dispatch(Action::ResetProfilePicture(ProfilePicture::Avatar));
    let saved = |effects: Vec<Effect>| match effects.as_slice() {
        [
            Effect::Backend(Command::Discord(DiscordCommand::SaveProfile {
                server: None,
                change,
            })),
        ] => change.clone(),
        other => panic!("{} effects", other.len()),
    };
    let change = saved(app.dispatch(Action::SaveProfile));
    assert_eq!(change.name.as_deref(), Some("Ally"));
    assert_eq!(change.bio.as_deref(), Some("Hello"));
    assert_eq!(change.accent, Some(Some(0x0000ff)));
    assert!(matches!(change.avatar, Some(None)));
    assert!(change.pronouns.is_none() && change.banner.is_none());
    app.apply(Event::ProfileSaved {
        server: None,
        result: Ok(()),
    });
    assert!(
        app.state
            .profile_editor
            .as_ref()
            .unwrap()
            .change()
            .is_none()
    );

    // With Nitro: a banner and an animated avatar, and no banner colour,
    // which Discord shows only without.
    let mut snapshot = backcord_discord::service::Snapshot::clone(app.discord.as_ref().unwrap());
    snapshot.account = Some(backcord_discord::service::Account {
        username: String::new(),
        name: "Alice".into(),
        avatar: "alice.png".into(),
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
    app.apply(discord_event(snapshot));
    app.dispatch(Action::EditProfile);
    load(&mut app);
    write(&mut app, ProfileText::Colour, "");
    let editor = app.state.profile_editor.as_ref().unwrap();
    assert!(editor.may_picture(ProfilePicture::Banner) && !editor.may_write(ProfileText::Colour));
    assert!(editor.change().is_none(), "the colour isn't sent");
    read(&mut app, &gif);
    let change = saved(app.dispatch(Action::SaveProfile));
    assert!(matches!(&change.avatar, Some(Some(picked)) if picked.mime == "image/gif"));
    assert!(change.accent.is_none());
}

#[test]
#[cfg(feature = "discord")]
fn a_chosen_server_tag_saves_and_the_account_profile_is_fetched_again() {
    use chat::OwnProfile;
    let mut app = discord_server();
    app.state.discord_user = Some("1".into());
    app.dispatch(Action::EditProfile);
    app.apply(Event::OwnProfile {
        server: None,
        result: Ok(OwnProfile::default()),
    });
    assert!(
        app.state
            .profile_editor
            .as_ref()
            .unwrap()
            .change()
            .is_none()
    );

    let saved = |effects: Vec<Effect>| match effects.as_slice() {
        [
            Effect::Backend(Command::Discord(DiscordCommand::SaveProfile {
                server: None,
                change,
            })),
        ] => change.primary_server.clone(),
        other => panic!("{} effects", other.len()),
    };
    app.dispatch(Action::ChooseServerTag("9".into()));
    assert_eq!(
        saved(app.dispatch(Action::SaveProfile)),
        Some(Some("9".into()))
    );
    let effects = app.apply(Event::ProfileSaved {
        server: None,
        result: Ok(()),
    });
    let editor = app.state.profile_editor.as_ref().unwrap();
    assert!(editor.change().is_none(), "it stays open, saved");
    assert_eq!(
        editor.chosen_tag,
        Some(Some("9".into())),
        "the tag stays shown"
    );
    let profile = editor.profile.clone().unwrap();
    app.apply(Event::OwnProfile {
        server: None,
        result: Ok(profile),
    });
    let editor = app.state.profile_editor.as_ref().unwrap();
    assert!(!editor.refreshing);
    assert!(
        editor.change().is_none(),
        "the saved tag is no longer a change"
    );
    assert!(
        matches!(
            effects.as_slice(),
            [Effect::Backend(Command::Discord(
                DiscordCommand::OwnProfile { server: None }
            ))]
        ),
        "the profile is read back once, and its answer fills the card too"
    );
    assert!(
        app.dispatch(Action::LoadOwnProfile).iter().any(|effect| matches!(
            effect,
            Effect::Backend(Command::Discord(DiscordCommand::Profile { user, .. })) if user == "1"
        )),
        "what the popout shows comes fresh as it opens"
    );

    // An empty id takes the tag off; a refusal stays on screen.
    app.dispatch(Action::EditProfile);
    app.apply(Event::OwnProfile {
        server: None,
        result: Ok(OwnProfile::default()),
    });
    app.dispatch(Action::ChooseServerTag(String::new()));
    assert_eq!(saved(app.dispatch(Action::SaveProfile)), Some(None));
    let effects = app.apply(Event::ProfileSaved {
        server: None,
        result: Err("no".into()),
    });
    // Requests before the one refused went through, so what Discord has is
    // asked for again, once; the popout asks as it next opens.
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::OwnProfile { server: None }
        ))]
    ));
    let editor = app.state.profile_editor.as_ref().unwrap();
    assert_eq!(editor.error.as_deref(), Some("no"));
    assert!(!editor.saving);
    app.apply(Event::OwnProfile {
        server: None,
        result: Ok(OwnProfile::default()),
    });
    let editor = app.state.profile_editor.as_ref().unwrap();
    assert_eq!(editor.error.as_deref(), Some("no"), "the refusal stays");
    assert_eq!(
        editor.change().and_then(|change| change.primary_server),
        Some(None),
        "what was refused is still a change"
    );
}

#[test]
#[cfg(feature = "discord")]
fn what_is_written_while_a_save_is_read_back_stays() {
    use chat::OwnProfile;
    let mut app = discord_server();
    app.state.discord_user = Some("1".into());
    app.dispatch(Action::EditProfile);
    let profile = |name: &str, bio: &str| OwnProfile {
        name: name.into(),
        bio: bio.into(),
        ..Default::default()
    };
    app.apply(Event::OwnProfile {
        server: None,
        result: Ok(profile("Ann", "old")),
    });
    app.dispatch(Action::WriteProfile {
        field: ProfileText::Name,
        text: "Annie".into(),
    });
    app.dispatch(Action::WriteProfile {
        field: ProfileText::Bio,
        text: "new".into(),
    });
    app.dispatch(Action::SaveProfile);
    // Typed while the save is on its way, and while it's read back.
    app.dispatch(Action::WriteProfile {
        field: ProfileText::Bio,
        text: "newer".into(),
    });
    app.apply(Event::ProfileSaved {
        server: None,
        result: Ok(()),
    });
    app.dispatch(Action::WriteProfile {
        field: ProfileText::Pronouns,
        text: "she/her".into(),
    });
    // Discord's answer, with what it now has and a name it changed.
    app.apply(Event::OwnProfile {
        server: None,
        result: Ok(profile("Annie!", "new")),
    });
    let editor = app.state.profile_editor.as_ref().unwrap();
    assert!(!editor.refreshing);
    assert_eq!(
        editor.name, "Annie!",
        "what wasn't touched since comes from Discord"
    );
    assert_eq!(editor.bio, "newer");
    assert_eq!(editor.pronouns, "she/her");
    let change = editor.change().expect("the later edits are still to save");
    assert_eq!(change.name, None);
    assert_eq!(change.bio.as_deref(), Some("newer"));
    assert_eq!(change.pronouns.as_deref(), Some("she/her"));
}

#[test]
#[cfg(feature = "discord")]
fn a_save_that_fails_part_way_keeps_what_was_written_and_reads_back_the_rest() {
    use chat::OwnProfile;
    let mut app = discord_server();
    app.state.discord_user = Some("1".into());
    app.dispatch(Action::EditProfile);
    app.apply(Event::OwnProfile {
        server: None,
        result: Ok(OwnProfile {
            name: "Ann".into(),
            ..Default::default()
        }),
    });
    app.dispatch(Action::WriteProfile {
        field: ProfileText::Name,
        text: "Annie".into(),
    });
    app.dispatch(Action::WriteProfile {
        field: ProfileText::Bio,
        text: "hi".into(),
    });
    app.dispatch(Action::SaveProfile);
    // The name went through; the bio was refused.
    app.apply(Event::ProfileSaved {
        server: None,
        result: Err("too long".into()),
    });
    assert!(
        app.state
            .profile_editor
            .as_ref()
            .unwrap()
            .change()
            .is_none()
    );
    app.apply(Event::OwnProfile {
        server: None,
        result: Ok(OwnProfile {
            name: "Annie".into(),
            ..Default::default()
        }),
    });
    let editor = app.state.profile_editor.as_ref().unwrap();
    assert_eq!((editor.name.as_str(), editor.bio.as_str()), ("Annie", "hi"));
    assert_eq!(editor.error.as_deref(), Some("too long"));
    let change = editor.change().expect("the bio is still to save");
    assert_eq!(change.name, None, "the name Discord took is no change");
    assert_eq!(change.bio.as_deref(), Some("hi"));
}

/// A save that failed after the look went through: Reset goes back to what
/// Discord has now, not to what it had. Until it's read back, Save neither
/// sends anything nor closes the editor over what's written since.
#[test]
#[cfg(feature = "discord")]
fn a_save_that_fails_part_way_leaves_reset_the_look_discord_has_now() {
    use chat::OwnProfile;
    let mut app = discord_server();
    app.state.discord_user = Some("1".into());
    app.dispatch(Action::EditProfile);
    let (old, new) = ([0x11_11_11, 0x22_22_22], [0x33_33_33, 0x44_44_44]);
    let profile = |theme| OwnProfile {
        fallback: Profile {
            id: "1".into(),
            theme: Some(theme),
            ..Default::default()
        },
        ..Default::default()
    };
    app.apply(Event::OwnProfile {
        server: None,
        result: Ok(profile(old)),
    });
    app.state.profile_editor.as_mut().unwrap().premium = 2;
    for (field, text) in [
        (ProfileText::ThemeTop, "#333333"),
        (ProfileText::ThemeBottom, "#444444"),
    ] {
        app.dispatch(Action::WriteProfile {
            field,
            text: text.into(),
        });
    }
    assert_eq!(app.dispatch(Action::SaveProfile).len(), 1);
    app.apply(Event::ProfileSaved {
        server: None,
        result: Err("the board was refused".into()),
    });
    app.dispatch(Action::WriteProfile {
        field: ProfileText::Bio,
        text: "since".into(),
    });
    assert!(app.dispatch(Action::SaveProfile).is_empty());
    assert!(app.state.profile_editor.is_some(), "still open");
    app.apply(Event::OwnProfile {
        server: None,
        result: Ok(profile(new)),
    });
    let change = app.state.profile_editor.as_ref().unwrap().change();
    let change = change.expect("the bio is still to save");
    assert_eq!(change.bio.as_deref(), Some("since"));
    assert_eq!(change.theme, None, "Discord has it");
    app.dispatch(Action::UndoProfileEdits);
    let editor = app.state.profile_editor.as_ref().unwrap();
    assert_eq!(editor.theme(), Ok(Some(new)));
    assert!(editor.change().is_none());
}

/// Removing the avatar while one chosen is still being read leaves it
/// removed when that comes.
#[test]
#[cfg(feature = "discord")]
fn a_picture_read_after_a_reset_doesnt_come_back() {
    use chat::{OwnProfile, ProfilePicture};
    let mut app = discord_server();
    app.state.discord_user = Some("1".into());
    app.dispatch(Action::EditProfile);
    app.apply(Event::OwnProfile {
        server: None,
        result: Ok(OwnProfile {
            avatar: Some("old.webp".into()),
            ..Default::default()
        }),
    });
    let path = std::path::PathBuf::from("new.png");
    let pick = Action::PickProfilePicture {
        kind: ProfilePicture::Avatar,
        path: path.clone(),
    };
    assert_eq!(app.dispatch(pick).len(), 1);
    app.dispatch(Action::ResetProfilePicture(ProfilePicture::Avatar));
    app.apply(Event::ProfilePicture {
        kind: ProfilePicture::Avatar,
        path,
        result: Err("read too late".into()),
    });
    let editor = app.state.profile_editor.as_ref().unwrap();
    assert!(editor.reading.is_none() && editor.error.is_none());
    let change = editor.change().expect("the avatar goes");
    assert!(matches!(change.avatar, Some(None)));
}

/// A banner applied while the save is on its way was dropped without a
/// word: it stays as a change, and the avatar that was saved doesn't.
#[test]
#[cfg(feature = "discord")]
fn a_picture_chosen_while_the_profile_saves_stays_a_change() {
    use chat::{OwnProfile, PickedPicture, ProfilePicture};
    let mut app = discord_server();
    app.state.discord_user = Some("1".into());
    app.dispatch(Action::EditProfile);
    // A banner takes Nitro.
    app.state.profile_editor.as_mut().unwrap().premium = 2;
    let profile = |avatar: &str| Event::OwnProfile {
        server: None,
        result: Ok(OwnProfile {
            avatar: Some(avatar.into()),
            ..Default::default()
        }),
    };
    app.apply(profile("old.webp"));
    let pick = |app: &mut Application, kind: ProfilePicture, bytes: &[u8]| {
        let path = std::path::PathBuf::from("new.png");
        let asked = app.dispatch(Action::PickProfilePicture {
            kind,
            path: path.clone(),
        });
        assert_eq!(asked.len(), 1, "{kind:?} is read");
        app.apply(Event::ProfilePicture {
            kind,
            path,
            result: Ok(PickedPicture {
                mime: "image/png",
                data: Arc::from(bytes),
                preview: Arc::default(),
                studio: None,
            }),
        });
    };
    let change = |app: &Application| app.state.profile_editor.as_ref().unwrap().change();
    pick(&mut app, ProfilePicture::Avatar, b"face");
    assert_eq!(app.dispatch(Action::SaveProfile).len(), 1);
    pick(&mut app, ProfilePicture::Banner, b"sky");
    app.apply(Event::ProfileSaved {
        server: None,
        result: Ok(()),
    });
    app.apply(profile("new.webp"));
    let left = change(&app).expect("the banner is still to save");
    assert!(matches!(&left.banner, Some(Some(picked)) if &*picked.data == b"sky"));
    assert!(
        left.avatar.is_none(),
        "the avatar went, and isn't sent twice"
    );
    // Another of the kind that's being saved stays too.
    assert_eq!(app.dispatch(Action::SaveProfile).len(), 1);
    pick(&mut app, ProfilePicture::Banner, b"sea");
    app.apply(Event::ProfileSaved {
        server: None,
        result: Ok(()),
    });
    app.apply(profile("new.webp"));
    let left = change(&app).expect("the second banner");
    assert!(matches!(&left.banner, Some(Some(picked)) if &*picked.data == b"sea"));
    // With nothing chosen meanwhile, nothing is left.
    assert_eq!(app.dispatch(Action::SaveProfile).len(), 1);
    app.apply(Event::ProfileSaved {
        server: None,
        result: Ok(()),
    });
    app.apply(profile("new.webp"));
    assert!(change(&app).is_none());
}

/// A colour's code is hexadecimal digits alone: a sign isn't one.
#[test]
fn a_colours_code_takes_no_sign() {
    use crate::application::{NotAColour, parse_colour};
    assert_eq!(parse_colour("#+12345"), Err(NotAColour));
    assert_eq!(parse_colour("+12"), Err(NotAColour));
    assert_eq!(parse_colour("€"), Err(NotAColour));
    assert_eq!(parse_colour(" #0Af "), Ok(Some(0x00_aa_ff)));
    assert_eq!(parse_colour(""), Ok(None));
}

/// The editor names its board's games once, from the profile it reads, as
/// the full profile does; the look comes with that profile too.
#[cfg(feature = "discord")]
#[test]
fn the_profile_editor_names_its_boards_games_once() {
    use chat::OwnProfile;
    let mut app = discord_server();
    app.state.discord_user = Some("1".into());
    let opened = app.dispatch(Action::EditProfile);
    assert!(
        matches!(
            opened.as_slice(),
            [Effect::Backend(Command::Discord(
                DiscordCommand::OwnProfile { server: None }
            ))]
        ),
        "the profile is asked for once"
    );
    let widgets = vec![chat::ProfileWidget {
        title: "Want to Play".into(),
        lists_games: true,
        games: vec![chat::ProfileGame {
            id: "7".into(),
            name: "Unknown game".into(),
            ..Default::default()
        }],
        ..Default::default()
    }];
    let profile = OwnProfile {
        fallback: Profile {
            id: "1".into(),
            theme: Some([0x11_22_33, 0x44_55_66]),
            widgets: widgets.clone(),
            ..Default::default()
        },
        ..Default::default()
    };
    let effects = app.apply(Event::OwnProfile {
        server: None,
        result: Ok(profile.clone()),
    });
    let asked = |effects: &[Effect]| {
        effects
            .iter()
            .filter(|effect| {
                matches!(
                    effect,
                    Effect::Backend(Command::Discord(DiscordCommand::ProfileBoard { user, .. }))
                        if user == "1"
                )
            })
            .count()
    };
    assert_eq!(asked(&effects), 1);
    let editor = app.state.profile_editor.as_ref().unwrap();
    assert_eq!(editor.theme(), Ok(Some([0x11_22_33, 0x44_55_66])));

    let mut named = widgets;
    named[0].games[0].name = "Celeste".into();
    app.apply(Event::ProfileBoard {
        user: "1".into(),
        widgets: named.clone(),
    });
    let fallback = &app
        .state
        .profile_editor
        .as_ref()
        .unwrap()
        .profile
        .as_ref()
        .unwrap()
        .fallback;
    assert_eq!(fallback.widgets, named);
    assert!(fallback.board_named);
    // Read back after a save, it keeps its names and isn't asked for again.
    app.dispatch(Action::ChooseServerTag("9".into()));
    app.dispatch(Action::SaveProfile);
    app.apply(Event::ProfileSaved {
        server: None,
        result: Ok(()),
    });
    let effects = app.apply(Event::OwnProfile {
        server: None,
        result: Ok(profile),
    });
    assert_eq!(asked(&effects), 0);
    let fallback = &app
        .state
        .profile_editor
        .as_ref()
        .unwrap()
        .profile
        .as_ref()
        .unwrap()
        .fallback;
    assert_eq!(fallback.widgets, named);
}

/// A bio longer than the limit, which Discord kept, doesn't stop saving a
/// new name; writing it longer still, or making it so, does.
#[test]
#[cfg(feature = "discord")]
fn a_long_bio_discord_kept_doesnt_stop_a_rename() {
    use chat::OwnProfile;
    let mut app = discord_server();
    app.state.discord_user = Some("1".into());
    app.dispatch(Action::EditProfile);
    let long = "x".repeat(BIO_LIMIT + 100);
    app.apply(Event::OwnProfile {
        server: None,
        result: Ok(OwnProfile {
            name: "Ann".into(),
            bio: long.clone(),
            ..Default::default()
        }),
    });
    app.dispatch(Action::WriteProfile {
        field: ProfileText::Name,
        text: "DARVO'd:".into(),
    });
    let editor = app.state.profile_editor.as_ref().unwrap();
    assert_eq!(editor.too_long(), None, "the bio is as Discord has it");
    let change = editor.change().expect("the name to save");
    assert_eq!(change.name.as_deref(), Some("DARVO'd:"));
    assert_eq!(change.bio, None);
    assert!(!app.dispatch(Action::SaveProfile).is_empty(), "it saves");
    // Changed, the limit counts again.
    let mut app = discord_server();
    app.state.discord_user = Some("1".into());
    app.dispatch(Action::EditProfile);
    app.apply(Event::OwnProfile {
        server: None,
        result: Ok(OwnProfile {
            name: "Ann".into(),
            bio: long.clone(),
            ..Default::default()
        }),
    });
    app.dispatch(Action::WriteProfile {
        field: ProfileText::Bio,
        text: format!("{long}y"),
    });
    let editor = app.state.profile_editor.as_ref().unwrap();
    assert_eq!(editor.too_long(), Some(ProfileText::Bio));
}

/// A bio Discord kept with spaces or lines at its edges isn't a change
/// still to save.
#[test]
#[cfg(feature = "discord")]
fn a_bio_kept_with_spaces_at_its_edges_is_unchanged() {
    use chat::OwnProfile;
    let mut app = discord_server();
    app.state.discord_user = Some("1".into());
    app.dispatch(Action::EditProfile);
    app.apply(Event::OwnProfile {
        server: None,
        result: Ok(OwnProfile {
            name: "Ann".into(),
            bio: "\nhi there \n".into(),
            ..Default::default()
        }),
    });
    let editor = app.state.profile_editor.as_ref().unwrap();
    assert!(editor.change().is_none());
    // Written there, they're saved: they indent its first line.
    app.dispatch(Action::WriteProfile {
        field: ProfileText::Bio,
        text: "   *hi  *\n ".into(),
    });
    let editor = app.state.profile_editor.as_ref().unwrap();
    let bio = editor.change().and_then(|change| change.bio);
    assert_eq!(bio.as_deref(), Some("   *hi  *\n "));
    app.dispatch(Action::SaveProfile);
    app.apply(Event::ProfileSaved {
        server: None,
        result: Ok(()),
    });
    let editor = app.state.profile_editor.as_ref().unwrap();
    assert_eq!(editor.profile.as_ref().unwrap().bio, "   *hi  *\n ");
    // Nothing but blanks is no bio.
    app.apply(Event::OwnProfile {
        server: None,
        result: Ok(OwnProfile {
            name: "Ann".into(),
            ..Default::default()
        }),
    });
    app.dispatch(Action::WriteProfile {
        field: ProfileText::Bio,
        text: " \n".into(),
    });
    let editor = app.state.profile_editor.as_ref().unwrap();
    assert!(editor.change().is_none());
}

#[test]
#[cfg(feature = "discord")]
fn a_bios_emoji_are_written_by_name_and_saved_as_discord_has_them() {
    use backcord_discord::ready::{Emoji, Server};
    use backcord_discord::service::{Snapshot, Status};
    use chat::OwnProfile;
    let mut app = connected();
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        servers: vec![MarkedServer::from(Server {
            id: "10".into(),
            name: "Elsewhere".into(),
            emojis: vec![Emoji {
                id: "7".into(),
                name: "backporta".into(),
                animated: false,
                available: true,
            }]
            .into(),
            ..Default::default()
        })],
        ..Default::default()
    }));
    app.state.discord_user = Some("1".into());
    app.dispatch(Action::EditProfile);
    app.apply(Event::OwnProfile {
        server: None,
        result: Ok(OwnProfile {
            name: "Ann".into(),
            bio: "hi <a:party:6>".into(),
            ..Default::default()
        }),
    });
    let editor = app.state.profile_editor.as_ref().unwrap();
    assert_eq!(
        editor.bio, "hi <a:party:6>",
        "in Discord's form, which the field shows as its picture"
    );
    assert_eq!(editor.change().map(|change| change.bio), None);
    app.dispatch(Action::WriteProfile {
        field: ProfileText::Bio,
        text: "hi <a:party:6> :backporta: :nope:".into(),
    });
    let effects = app.dispatch(Action::SaveProfile);
    let bio = effects.iter().find_map(|effect| match effect {
        Effect::Backend(Command::Discord(DiscordCommand::SaveProfile { change, .. })) => {
            change.bio.clone()
        }
        _ => None,
    });
    assert_eq!(
        bio.as_deref(),
        Some("hi <a:party:6> <:backporta:7> :nope:"),
        "the bio's own emoji and any server's go out in Discord's form"
    );
}

/// The profile brings the effect it wears by its SKU alone: what draws it
/// is asked for as the editor reads the profile, once.
#[test]
#[cfg(feature = "discord")]
fn the_effect_worn_is_asked_for_as_the_editor_reads_the_profile() {
    let mut app = discord_server();
    app.state.discord_user = Some("1".into());
    let read = |app: &mut Application| {
        app.dispatch(Action::EditProfile);
        app.apply(Event::OwnProfile {
            server: None,
            result: Ok(chat::OwnProfile {
                fallback: chat::Profile {
                    effect: Some("9".into()),
                    ..Default::default()
                },
                ..Default::default()
            }),
        })
    };
    let asks = |effects: &[Effect]| {
        effects.iter().any(|effect| {
            matches!(effect, Effect::Backend(Command::Discord(
                DiscordCommand::ProfileEffect { sku }
            )) if sku == "9")
        })
    };
    assert!(asks(&read(&mut app)));
    app.apply(Event::ProfileEffect(Arc::new(chat::ProfileEffect {
        sku: "9".into(),
        still: None,
        layers: Vec::new(),
    })));
    app.dispatch(Action::CloseProfileEditor);
    assert!(!asks(&read(&mut app)), "it's known now");
}

/// What the account owns waited for the shop's catalog, far larger, to be
/// chosen from.
#[test]
#[cfg(feature = "discord")]
fn whats_owned_is_there_to_choose_before_the_shops() {
    use chat::{Collectible, CollectibleKind, Wardrobe};
    let item = |sku: &str| Collectible {
        kind: CollectibleKind::Decoration,
        sku: sku.into(),
        product: sku.into(),
        name: sku.into(),
        picture: None,
        frame: Vec::new(),
        effect: None,
    };
    let has = |app: &Application| {
        let editor = app.state.profile_editor.as_ref().unwrap();
        let Wardrobe::Loaded { owned, shop } = &editor.wardrobe else {
            return None;
        };
        let skus = |items: &[Collectible]| {
            items
                .iter()
                .map(|item| item.sku.clone())
                .collect::<Vec<_>>()
        };
        Some((skus(owned), skus(shop), editor.shop_coming))
    };
    let mut app = discord_server();
    app.state.discord_user = Some("1".into());
    app.dispatch(Action::EditProfile);
    app.dispatch(Action::OpenWardrobe);
    app.apply(Event::WardrobeOwned(vec![item("7")]));
    assert_eq!(has(&app), Some((vec!["7".into()], vec![], true)));
    app.apply(Event::WardrobeShop(vec![item("8")]));
    let both = Some((vec!["7".into()], vec!["8".into()], false));
    assert_eq!(has(&app), both);
    // Asked for by an editor closed since: the shop's stays meanwhile.
    app.apply(Event::WardrobeOwned(vec![item("7")]));
    assert_eq!(has(&app), both);

    // The backend stops between the two: asked for whole again, as ever.
    app.dispatch(Action::CloseProfileEditor);
    app.dispatch(Action::EditProfile);
    app.dispatch(Action::OpenWardrobe);
    app.apply(Event::WardrobeOwned(vec![item("7")]));
    app.apply(Event::Restarting("Tries again in 2 s.".into()));
    let editor = app.state.profile_editor.as_ref().unwrap();
    assert!(matches!(editor.wardrobe, Wardrobe::Failed(_)) && !editor.shop_coming);
    assert!(matches!(
        app.dispatch(Action::OpenWardrobe).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Wardrobe))]
    ));
}

/// A collectible worn from the editor shows in its preview once Discord
/// has it: the profile read again replaces what Discord had, and what's
/// written stays.
#[test]
#[cfg(feature = "discord")]
fn a_collectible_worn_shows_in_the_editor_and_whats_written_stays() {
    use chat::{Collectible, CollectibleKind, OwnProfile, Wardrobe};
    let mut app = discord_server();
    app.state.discord_user = Some("1".into());
    app.dispatch(Action::EditProfile);
    let profile = |decoration: Option<&str>| OwnProfile {
        name: "Alice".into(),
        fallback: chat::Profile {
            name: "Alice".into(),
            decoration: decoration.map(Arc::from),
            ..Default::default()
        },
        ..Default::default()
    };
    app.apply(Event::OwnProfile {
        server: None,
        result: Ok(profile(None)),
    });
    app.dispatch(Action::OpenWardrobe);
    app.apply(Event::Wardrobe(Wardrobe::Loaded {
        owned: vec![Collectible {
            kind: CollectibleKind::Decoration,
            sku: "7".into(),
            product: "7".into(),
            name: "Wisp".into(),
            picture: Some("wisp.png".into()),
            frame: Vec::new(),
            effect: None,
        }],
        shop: Vec::new(),
    }));
    app.dispatch(Action::WriteProfile {
        field: ProfileText::Pronouns,
        text: "she/her".into(),
    });
    assert!(matches!(
        app.dispatch(Action::Wear {
            kind: CollectibleKind::Decoration,
            sku: Some("7".into()),
        })
        .as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::Wear { .. }
        ))]
    ));
    let effects = app.apply(Event::Worn {
        kind: CollectibleKind::Decoration,
        result: Ok(()),
    });
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::OwnProfile { server: None }
        ))]
    ));
    app.apply(Event::OwnProfile {
        server: None,
        result: Ok(profile(Some("wisp.png"))),
    });
    let editor = app.state.profile_editor.as_ref().unwrap();
    assert!(!editor.rereading);
    assert_eq!(
        editor
            .profile
            .as_ref()
            .and_then(|profile| profile.fallback.decoration.as_deref()),
        Some("wisp.png"),
        "the preview wears what Discord now has"
    );
    assert_eq!(editor.pronouns, "she/her", "what's written stays");
    assert_eq!(
        editor.change().and_then(|change| change.pronouns),
        Some("she/her".into()),
        "and is still a change"
    );
    // A later answer, with nothing asked, changes nothing.
    app.apply(Event::OwnProfile {
        server: None,
        result: Ok(profile(None)),
    });
    assert!(
        app.state
            .profile_editor
            .as_ref()
            .unwrap()
            .profile
            .as_ref()
            .unwrap()
            .fallback
            .decoration
            .is_some()
    );
}

/// The main profile's editor with `fallback`'s board, already named.
#[cfg(feature = "discord")]
fn editing_a_board(widgets: Vec<chat::ProfileWidget>) -> Application {
    let mut app = discord_server();
    app.state.discord_user = Some("1".into());
    app.dispatch(Action::EditProfile);
    app.apply(Event::OwnProfile {
        server: None,
        result: Ok(chat::OwnProfile {
            name: "Alice".into(),
            fallback: chat::Profile {
                id: "1".into(),
                name: "Alice".into(),
                widgets: widgets.clone(),
                ..Default::default()
            },
            ..Default::default()
        }),
    });
    app.apply(Event::ProfileBoard {
        user: "1".into(),
        widgets,
    });
    app
}

#[test]
#[cfg(feature = "discord")]
fn the_boards_lists_are_edited_undone_and_saved_with_the_profile() {
    use chat::{BoardChange, BoardList, ListedGame, ProfileGame, ProfileWidget};
    let game = |id: &str| ProfileGame {
        id: id.into(),
        name: format!("Game {id}"),
        ..Default::default()
    };
    let mut app = editing_a_board(vec![ProfileWidget {
        title: "Games I Like".into(),
        lists_games: true,
        games: vec![game("1"), game("2")],
        application: None,
    }]);
    let editor = |app: &Application| app.state.profile_editor.clone().unwrap();
    assert!(editor(&app).may_edit_board() && editor(&app).change().is_none());

    // The favourite is one, which another takes the place of.
    for id in ["3", "4"] {
        app.dispatch(Action::EditBoard(BoardEdit::Add {
            list: BoardList::Favorite,
            game: game(id),
        }));
    }
    app.dispatch(Action::EditBoard(BoardEdit::Comment("Quiet ".into())));
    // One tag at most says how well one plays; a second click takes one off.
    for tag in ["noob", "love_it", "expert", "obsessed", "obsessed"] {
        app.dispatch(Action::EditBoard(BoardEdit::Tag {
            list: BoardList::Favorite,
            game: "4".into(),
            tag,
        }));
    }
    app.dispatch(Action::EditBoard(BoardEdit::Remove {
        list: BoardList::Played,
        game: "1".into(),
    }));
    let changes = vec![
        BoardChange {
            list: BoardList::Favorite,
            games: vec![ListedGame {
                id: "4".into(),
                comment: Some("Quiet".into()),
                tags: vec!["love_it".into(), "expert".into()],
            }],
        },
        BoardChange {
            list: BoardList::Played,
            games: vec![ListedGame {
                id: "2".into(),
                ..Default::default()
            }],
        },
    ];
    assert_eq!(editor(&app).change().unwrap().board, changes);
    // Undone, nothing is left to save.
    app.dispatch(Action::UndoProfileEdits);
    assert!(editor(&app).change().is_none());

    // A list takes no more than Discord does.
    for id in 10..20 {
        app.dispatch(Action::EditBoard(BoardEdit::Add {
            list: BoardList::Current,
            game: game(&id.to_string()),
        }));
    }
    assert_eq!(editor(&app).board_list(BoardList::Current).len(), 5);
    assert!(matches!(
        app.dispatch(Action::SaveProfile).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::SaveProfile { server: None, change }))]
            if change.board.len() == 1 && change.board[0].games.len() == 5
    ));
    app.dispatch(Action::EditBoard(BoardEdit::Comment("no".into())));
    app.apply(Event::ProfileSaved {
        server: None,
        result: Ok(()),
    });
    // What was saved shows with its names at once.
    let saved = editor(&app);
    assert!(saved.board.is_none());
    assert_eq!(saved.board_list(BoardList::Current)[0].name, "Game 10");
}

#[test]
#[cfg(feature = "discord")]
fn games_for_the_board_are_those_last_asked_for() {
    let mut app = editing_a_board(Vec::new());
    let asked = |effects: &[Effect], wanted: &str| {
        matches!(
            effects,
            [Effect::Backend(Command::Discord(DiscordCommand::BoardGames { query }))]
                if query == wanted
        )
    };
    assert!(asked(
        &app.dispatch(Action::FindBoardGames(String::new())),
        ""
    ));
    assert!(asked(
        &app.dispatch(Action::FindBoardGames(" moss".into())),
        "moss"
    ));
    assert!(
        app.dispatch(Action::FindBoardGames("moss".into()))
            .is_empty(),
        "asked already"
    );
    app.apply(Event::BoardGames {
        query: String::new(),
        games: Ok(vec![Default::default()]),
    });
    let waiting = |app: &Application| {
        app.state
            .profile_editor
            .as_ref()
            .unwrap()
            .board_games
            .waiting()
    };
    assert!(waiting(&app), "an earlier search's games are dropped");
    app.apply(Event::BoardGames {
        query: "moss".into(),
        games: Err("no".into()),
    });
    assert!(!waiting(&app));
    // After a failure the same is asked for again.
    assert!(asked(
        &app.dispatch(Action::FindBoardGames("moss".into())),
        "moss"
    ));
}

#[test]
#[cfg(feature = "discord")]
fn one_of_the_last_avatars_is_worn_again_or_taken_off_the_list() {
    use chat::{ProfilePicture, RecentAvatar, RecentAvatars};
    let mut app = editing_a_board(Vec::new());
    assert!(matches!(
        app.dispatch(Action::OpenRecentAvatars).as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::RecentAvatars
        ))]
    ));
    assert!(app.dispatch(Action::OpenRecentAvatars).is_empty(), "once");
    let avatar = |id: &str, animated| RecentAvatar {
        id: id.into(),
        picture: format!("{id}.webp"),
        animated,
        description: String::new(),
    };
    app.apply(Event::RecentAvatars(RecentAvatars::Loaded(vec![
        avatar("7", false),
        avatar("8", true),
    ])));
    let editor = |app: &Application| app.state.profile_editor.clone().unwrap();
    // One that moves takes Nitro.
    app.dispatch(Action::ChooseRecentAvatar("8".into()));
    assert!(editor(&app).change().is_none() && editor(&app).error.is_some());
    app.dispatch(Action::ChooseRecentAvatar("7".into()));
    let chosen = editor(&app);
    assert_eq!(chosen.picture(ProfilePicture::Avatar).0, Some("7.webp"));
    assert_eq!(chosen.change().unwrap().recent_avatar.as_deref(), Some("7"));
    // Deleted, it can't be worn.
    assert!(matches!(
        app.dispatch(Action::DeleteRecentAvatar("7".into())).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::DeleteRecentAvatar { id }))]
            if id == "7"
    ));
    app.apply(Event::RecentAvatarDeleted {
        id: "7".into(),
        result: Ok(()),
    });
    assert!(editor(&app).change().is_none());
    assert_eq!(
        editor(&app).recent_avatars,
        RecentAvatars::Loaded(vec![avatar("8", true)])
    );
}
