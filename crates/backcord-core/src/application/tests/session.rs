//! Signing in, trust, and what happens when the connection or the session goes.

use super::*;

#[test]
fn stopped_transport_unblocks_retry_and_failed_logout_keeps_session() {
    let mut app = connected();
    app.dispatch(Action::SetDraft("Retry me".into()));
    let first = send_command(app.dispatch(Action::Send));
    app.backend_failed(&first);
    assert!(app.state.sending.is_none());
    assert_eq!(app.state.draft(), "Retry me");
    let retry = send_command(app.dispatch(Action::Send));
    app.backend_failed(&retry);
    assert!(matches!(
        app.dispatch(Action::Logout).as_slice(),
        [Effect::Backend(Command::Logout)]
    ));
    assert!(app.state.sign_out_deletes);
    app.backend_failed(&Command::Logout);
    assert!(!app.state.busy && !app.state.sign_out_deletes);
    assert_eq!(app.state.account.as_deref(), Some("@alice:test"));
    app.dispatch(Action::Logout);
    app.apply(Event::Error(
        "Sign-out failed. Your session is kept.".into(),
    ));
    assert_eq!(app.state.account.as_deref(), Some("@alice:test"));
    app.dispatch(Action::Logout);
    app.apply(Event::LoggedOut);
    assert!(app.state.account.is_none());
    assert!(app.state.rooms.is_empty());
    assert!(app.state.draft().is_empty());
    assert_eq!(app.state.reset_version, 1);
}

/// Keeping the data says so before the login goes; an account that can't be
/// offered again isn't signed out with its data deleted instead.
#[test]
fn signing_out_may_keep_the_accounts_data() {
    let mut app = connected();
    app.state.discord_user = Some("1".into());
    app.state.account_name = None;
    assert!(app.dispatch(Action::LogoutKeeping).is_empty());
    assert!(!app.state.busy);
    app.state.account_name = Some("Alice".into());
    let effects = app.dispatch(Action::LogoutKeeping);
    let [
        ..,
        Effect::Backend(Command::Discord(DiscordCommand::SignedOut(account))),
        Effect::Backend(Command::Logout),
    ] = effects.as_slice()
    else {
        panic!("not signed out with its data kept");
    };
    assert_eq!((account.id.as_str(), account.name.as_str()), ("1", "Alice"));
    assert!(!app.state.sign_out_deletes);
}

#[test]
fn signing_out_keeps_what_the_window_told_of_this_device() {
    let mut app = connected();
    let folder = DmFolder {
        id: "dm-folder:1".into(),
        name: "Amici".into(),
        rooms: vec!["dm".into()],
        collapsed: false,
    };
    app.dispatch(Action::SetDmFolders(vec![folder.clone()]));
    app.dispatch(Action::SetPinned(vec!["dm".into()]));
    app.dispatch(Action::HideBlocked(true));
    app.dispatch(Action::Logout);
    app.apply(Event::LoggedOut);
    assert!(app.state.account.is_none() && app.state.rooms.is_empty());
    assert_eq!(app.state.dm_folders, [folder]);
    assert_eq!(app.state.pinned, ["dm"]);
    assert!(app.state.hide_blocked);
}

/// Signing out or switching account keeps this device's sticker uses and
/// favourites, which the window would otherwise save back empty, and
/// leaves BadgeFarmer on, reading the next account's badges once Discord
/// is online for it.
#[cfg(feature = "discord")]
#[test]
fn starting_over_keeps_the_stickers_and_badgefarmer_of_this_device() {
    use crate::badge_farm::FarmAsk;
    let mut app = connected();
    let sticker = crate::chat::Sticker {
        id: "5".into(),
        name: "Wave".into(),
        ..Default::default()
    };
    app.remember_sticker_uses(vec![StickerUse {
        sticker: sticker.clone(),
        uses: 3,
    }]);
    app.remember_sticker_favorites(vec![sticker.clone()]);
    app.dispatch(Action::BadgeFarm(FarmInput::Enable(true)));
    app.dispatch(Action::Quests(QuestInput::Questify(Some(Box::new(
        Questify {
            ignored: vec!["7".into()],
            auto_enroll: true,
            ..Questify::default()
        },
    )))));
    app.dispatch(Action::Logout);
    app.apply(Event::LoggedOut);
    assert!(app.state.account.is_none());
    assert_eq!(app.sticker_uses().len(), 1);
    assert_eq!(app.sticker_uses()[0].uses, 3);
    assert_eq!(app.sticker_favorites(), [sticker]);
    assert!(app.state.badge_farm.on, "as its setting still shows");
    let questify = app.state.quests.questify.as_ref().unwrap();
    assert_eq!(questify.ignored, ["7"]);
    assert!(!questify.auto_enroll, "not on the next account by itself");
    assert!(
        app.badge_farm_reload().is_empty(),
        "Discord isn't online yet"
    );
    app.state.discord_online = true;
    let effects = app.badge_farm_reload();
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::BadgeFarm(FarmAsk::Load)))
    )));
    assert!(app.state.badge_farm.loading);
    assert!(app.badge_farm_reload().is_empty(), "read once");
}

#[test]
fn security_gates_are_shared_by_every_ui_adapter() {
    let mut app = connected();
    app.dispatch(Action::SetDraft("Hello".into()));
    app.state.trusted = false;
    assert!(app.dispatch(Action::Send).is_empty());
    assert!(
        app.dispatch(Action::RequestJoinVoice("lounge".into()))
            .is_empty()
    );
    app.state.trusted = true;
    app.state
        .rooms
        .iter_mut()
        .map(Arc::make_mut)
        .find(|room| room.id == "dm")
        .unwrap()
        .encrypted = false;
    assert!(app.dispatch(Action::Send).is_empty());
    app.state
        .rooms
        .iter_mut()
        .map(Arc::make_mut)
        .find(|room| room.id == "lounge")
        .unwrap()
        .encrypted = false;
    assert!(
        app.dispatch(Action::RequestJoinVoice("lounge".into()))
            .is_empty()
    );
    app.dispatch(Action::Navigate(Navigation::Server("friends".into())));
    app.dispatch(Action::SelectRoom("party-voice".into()));
    app.dispatch(Action::SetDraft("Never send text to voice".into()));
    assert!(app.dispatch(Action::Send).is_empty());
    assert!(matches!(
        app.dispatch(Action::RequestJoinVoice("party-voice".into()))
            .as_slice(),
        [Effect::Backend(Command::Voice(voice::Command::Join(_)))]
    ));
}

#[test]
fn login_recovery_and_error_state_do_not_depend_on_widgets() {
    let mut app = Application::default();
    assert!(
        app.dispatch(Action::Login {
            homeserver: "".into(),
            username: "alice".into(),
            password: "secret".into()
        })
        .is_empty()
    );
    assert!(!app.state.busy);
    let effects = app.dispatch(Action::Login {
        homeserver: " https://example.org ".into(),
        username: " @alice:example.org ".into(),
        password: " secret ".into(),
    });
    assert!(
        matches!(effects.as_slice(), [Effect::Start(chat::Start::Login { homeserver, username, password })] if homeserver == "https://example.org" && username == "@alice:example.org" && password == " secret ")
    );
    assert!(app.state.busy);
    assert!(app.dispatch(Action::Restore).is_empty());
    app.apply(Event::Error("Wrong credentials".into()));
    app.stopped();
    assert_eq!(app.state.notice.as_deref(), Some("Wrong credentials"));
    assert!(!app.state.busy);
    app = connected();
    assert!(
        matches!(app.dispatch(Action::Recover(" key ".into())).as_slice(), [Effect::Backend(Command::Recover(key))] if key == "key")
    );
    assert!(app.state.busy);
    app.backend_failed(&Command::Recover("key".into()));
    assert!(!app.state.busy);
    app.apply(Event::Voice(voice::State {
        phase: Phase::Connected,
        room: Some("lounge".into()),
        ..Default::default()
    }));
    assert!(app.dispatch(Action::Recover("key".into())).is_empty());
    assert!(!app.state.busy);
}

#[test]
fn signing_out_stops_deleting_and_keeps_what_undo_send_held() {
    let mut app = connected();
    app.state.deleting_all.push(DeletingAll {
        place: "discord:@me:30".into(),
        name: "Bob".into(),
        deleted: 2,
        stopping: false,
    });
    app.dispatch(Action::SetDraft("Held".into()));
    app.dispatch(Action::Sendguard(SendguardAct::Hold(
        std::time::SystemTime::now() + std::time::Duration::from_secs(5),
    )));
    assert_eq!(app.sendguard_held().len(), 1);
    let effects = app.dispatch(Action::Logout);
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::StopDeleteAll { place }))
            if *place == "discord:@me:30"
    )));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::SaveDraft { room, body }) if *room == "dm" && *body == "Held"
    )));
    assert!(matches!(
        effects.last(),
        Some(Effect::Backend(Command::Logout))
    ));
    assert!(app.state.deleting_all.is_empty());
    assert!(app.sendguard_held().is_empty());
    assert_eq!(app.state.draft(), "Held", "back in its composer");
}

#[test]
fn a_held_message_the_backend_refuses_comes_back() {
    let mut app = connected();
    app.dispatch(Action::SetDraft("Lost?".into()));
    app.dispatch(Action::Sendguard(SendguardAct::Hold(
        std::time::SystemTime::now() + std::time::Duration::from_secs(5),
    )));
    let id = app.sendguard_held()[0].id;
    let send = app
        .dispatch(Action::Sendguard(SendguardAct::Release {
            id,
            not_before: None,
        }))
        .into_iter()
        .find_map(|effect| match effect {
            Effect::Backend(command @ Command::Send { .. }) => Some(command),
            _ => None,
        })
        .expect("it goes");
    assert_eq!(app.state.draft(), "");
    app.backend_failed(&send);
    assert!(app.state.sending.is_none());
    assert_eq!(app.state.draft(), "Lost?");
}

#[test]
fn a_dm_that_couldnt_start_rings_nobody_later() {
    let mut app = connected();
    app.starting_dm = true;
    app.pending_call = Some("2".into());
    app.backend_failed(&Command::StartDm {
        id: "2".into(),
        discord: true,
    });
    assert!(!app.starting_dm && app.pending_call.is_none());
    assert!(app.pending_message.is_none());
}

/// A closed DM Discord hasn't indexed yet counted as one without the words.
#[test]
fn closed_dms_that_couldnt_be_searched_are_counted() {
    let mut app = connected();
    app.state.mass_actions = Some(MassActions {
        searching: true,
        query: "trip".into(),
        ..MassActions::default()
    });
    for (missed, ended) in [(1, false), (0, false), (1, false), (0, true)] {
        app.apply(Event::ClosedFound {
            hits: Vec::new(),
            missed,
            ended,
        });
    }
    let dialog = app.state.mass_actions.as_ref().expect("open");
    assert!(dialog.searched && !dialog.searching);
    assert_eq!(dialog.missed, 2);
}

#[test]
fn the_backend_stopping_ends_bulk_actions_and_an_export() {
    let mut app = connected();
    app.state.mass_actions = Some(MassActions {
        running: Some(3),
        ..MassActions::default()
    });
    app.state.exporting = Some(Exporting {
        room: "general".into(),
        name: "general".into(),
        messages: 5,
        stopping: false,
    });
    app.stopped();
    assert!(
        app.state
            .mass_actions
            .as_ref()
            .is_some_and(|dialog| dialog.running.is_none())
    );
    assert!(app.state.exporting.is_none());
}

#[test]
fn signed_out_a_command_the_backend_cant_take_keeps_why_discord_didnt_start() {
    let mut app = Application::default();
    app.apply(Event::Error(
        "Discord couldn't start: the credential store failed".into(),
    ));
    app.backend_failed(&Command::Earlier("general".into()));
    assert_eq!(
        app.state.notice.as_deref(),
        Some("Discord couldn't start: the credential store failed")
    );
    // Signed in, it says the connection stopped.
    let mut app = connected();
    app.backend_failed(&Command::Earlier("general".into()));
    assert_eq!(app.state.notice.as_deref(), Some(SIGN_IN_AGAIN));
}

/// The backend starting its actor again keeps the account signed in, ends
/// what waited on the actor that stopped, and says why rather than asking
/// to sign in again; the next actor's connection clears it.
#[test]
fn a_backend_starting_again_keeps_the_account_and_says_why() {
    let mut app = connected();
    app.state.exporting = Some(Exporting {
        room: "general".into(),
        name: "general".into(),
        messages: 5,
        stopping: false,
    });
    let why = "BACKCORD's connection stopped on an internal error. BACKCORD tries again in 2 s.";
    app.apply(Event::Restarting(why.into()));
    assert_eq!(app.state.account.as_deref(), Some("@alice:test"));
    assert!(app.state.exporting.is_none());
    assert_eq!(app.state.notice.as_deref(), Some(why));
    app.apply(Event::Connected {
        user: "@alice:test".into(),
        trusted: true,
        storage: "kept",
    });
    assert!(app.state.notice.is_none());
}

/// The actor that starts in place of one that stopped has no conversation
/// open: the one on screen opens again there, once, when its lists come.
#[test]
fn a_backend_starting_again_opens_the_conversation_on_screen_again() {
    let mut app = connected();
    let room = app.state.selected.clone().expect("a conversation shows");
    let reply = Compose::Reply {
        item: "e:$bob".into(),
        author: "Bob".into(),
        body: "Hi".into(),
        emoji: vec![],
        ping: true,
    };
    app.sent_reply = Some((room.clone(), reply.clone()));
    app.state.sending = Some(room.clone());
    app.focusing = true;
    app.state.loading_later = true;
    app.apply(Event::Voice(voice::State {
        phase: Phase::Connected,
        room: Some("lounge".into()),
        ..Default::default()
    }));
    app.apply(Event::Restarting("Tries again in 2 s.".into()));
    assert!(!app.state.voice.active(), "its voice worker went with it");
    assert!(!app.focusing && !app.state.loading_later);
    assert!(app.state.sending.is_none());
    assert_eq!(app.state.compose.get(&room), Some(&reply), "not lost");
    let lists = |app: &Application| {
        Event::Rooms(RoomIndex {
            rooms: owned(&app.state.rooms),
            servers: owned(&app.state.servers),
        })
    };
    let opens = |effects: &[Effect]| {
        effects
            .iter()
            .filter(|effect| {
                matches!(effect, Effect::Backend(Command::Open(opened)) if *opened == room)
            })
            .count()
    };
    let event = lists(&app);
    assert_eq!(opens(&app.apply(event)), 1);
    let event = lists(&app);
    assert_eq!(opens(&app.apply(event)), 0, "once");
}

/// The window tells which rows are in view only as they change: what it
/// said last is forgotten with the actor it was said to, or the new one
/// never fetched their pictures.
#[test]
fn a_backend_starting_again_is_told_the_rows_in_view_again() {
    let mut app = connected();
    app.visible_messages = vec!["e:$bob".into()];
    app.aside_visible = vec!["d:5".into()];
    app.apply(Event::Restarting("Tries again in 2 s.".into()));
    let lists = Event::Rooms(RoomIndex {
        rooms: owned(&app.state.rooms),
        servers: owned(&app.state.servers),
    });
    app.apply(lists);
    assert!(app.visible_messages.is_empty());
    assert!(app.aside_visible.is_empty());
}

/// Signed out, Discord that couldn't start yet with a kept login says so
/// and when it tries again, and the sign-in stays usable meanwhile.
#[test]
fn signed_out_a_backend_starting_again_leaves_the_sign_in_usable() {
    let mut app = Application::default();
    assert!(!app.dispatch(Action::Restore).is_empty());
    assert!(app.state.busy);
    let why = "Discord couldn't start: the credential store is busy. BACKCORD tries again in 2 s.";
    app.apply(Event::Restarting(why.into()));
    assert!(!app.state.busy);
    assert!(app.state.account.is_none());
    assert_eq!(app.state.notice.as_deref(), Some(why));
}

#[test]
fn a_login_whose_start_failed_leaves_the_sign_in_usable() {
    let mut app = Application::default();
    app.state.discord_linked = true;
    app.apply(Event::Error("Discord couldn't start: no connection".into()));
    assert!(
        !app.state.discord_linked,
        "Log In and the QR code work again"
    );
    let mut app = Application::default();
    app.state.discord_linked = true;
    app.stopped();
    assert!(!app.state.discord_linked);
    // Signed in, the link stays.
    let mut app = connected();
    app.state.discord_linked = true;
    app.stopped();
    assert!(app.state.discord_linked);
}

/// A sound being uploaded from the call, and a server's boosts, waited for
/// good for an answer that couldn't come.
#[test]
fn a_stop_ends_what_the_call_sound_and_the_boosts_waited_for() {
    use crate::application::{boosts::BoostsPage, call_sound::CallSound};
    let mut app = connected();
    app.state.call_sound = Some(CallSound {
        server: Some("discord:10".into()),
        servers: vec!["discord:10".into()],
        page: Default::default(),
    });
    app.state.call_sound.as_mut().unwrap().page.busy = true;
    app.state.boosts_page = Some(BoostsPage {
        server: "discord:10".into(),
        total: 0,
        tier: 0,
        loading: true,
        error: None,
        found: None,
        opened: std::time::Instant::now(),
        stale: false,
    });
    app.stopped();
    let page = &app.state.call_sound.as_ref().unwrap().page;
    assert!(!page.busy && page.error.is_some());
    let boosts = app.state.boosts_page.as_ref().unwrap();
    assert!(!boosts.loading && boosts.error.is_some());
}
