//! Calls and voice channels: joining, watching, devices and sounds.

use super::*;

/// The sounds among effects, in order.
fn sounds(effects: &[Effect]) -> Vec<Sound> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Sound(sound) => Some(*sound),
            _ => None,
        })
        .collect()
}

#[test]
fn the_voice_panels_channel_line_opens_the_call_unless_it_shows() {
    let mut app = connected();
    assert!(app.dispatch(Action::GoToCall).is_empty(), "no call");
    app.state.voice.room = Some("lounge".into());
    app.state.voice.phase = voice::Phase::Connected;
    // From a DM: to the channel's server, and the channel's call.
    app.dispatch(Action::GoToCall);
    assert_eq!(app.state.navigation, Navigation::Server("friends".into()));
    assert_eq!(app.state.selected.as_deref(), Some("lounge"));
    assert!(!app.state.voice_chat);
    assert!(app.dispatch(Action::GoToCall).is_empty(), "already there");
    // A preview voice room has no chat; a Discord voice channel's has.
    let lounge = app.state.rooms.iter_mut().find(|room| room.id == "lounge");
    Arc::make_mut(lounge.unwrap()).network = Network::Discord;
    app.dispatch(Action::ShowVoiceChat(true));
    assert!(
        app.dispatch(Action::GoToCall).is_empty(),
        "its chat is beside the same call"
    );
    assert!(app.state.voice_chat);
    // From another channel of the server.
    app.dispatch(Action::SelectRoom("games".into()));
    app.dispatch(Action::GoToCall);
    assert_eq!(app.state.selected.as_deref(), Some("lounge"));
    // A DM's call goes to the DM, from the server or the friends list.
    app.state.voice.room = Some("dm".into());
    app.dispatch(Action::GoToCall);
    assert_eq!(app.state.navigation, Navigation::DirectMessages);
    assert_eq!(app.state.selected.as_deref(), Some("dm"));
    app.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    app.dispatch(Action::GoToCall);
    assert_eq!(app.state.dm_screen, None);
    assert_eq!(app.state.selected.as_deref(), Some("dm"));
}

/// The streams effects watch, by user id.
fn watches(effects: &[Effect]) -> Vec<&str> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Backend(Command::Voice(voice::Command::Watch(user))) => Some(user.as_str()),
            _ => None,
        })
        .collect()
}

fn in_call(id: &str, local: bool, streaming: bool) -> voice::Participant {
    voice::Participant {
        id: id.into(),
        user: id.into(),
        person: id.into(),
        local,
        muted: false,
        deafened: false,
        server_muted: false,
        server_deafened: false,
        speaking: false.into(),
        connected: true,
        problem: None,
        streaming,
        video: None,
        avatar: None,
        decoration: None,
        audience: false,
        requested_to_speak: None,
    }
}

fn call(phase: Phase, room: &str, participants: Vec<voice::Participant>) -> Event {
    Event::Voice(voice::State {
        phase,
        room: Some(room.into()),
        participants,
        ..Default::default()
    })
}

/// `connected()`, with Bob sharing his screen in the Lounge.
fn bob_live_in_lounge() -> Application {
    let mut app = connected();
    let lounge = app
        .state
        .rooms
        .iter_mut()
        .map(Arc::make_mut)
        .find(|room| room.id == "lounge")
        .unwrap();
    lounge.people = vec![chat::VoicePerson {
        id: "@bob:test".into(),
        name: "Bob".into(),
        streaming: true,
        ..Default::default()
    }];
    app
}

fn show_bob(app: &mut Application) -> Vec<Effect> {
    app.dispatch(Action::ShowVoicePerson {
        room: "lounge".into(),
        user: "@bob:test".into(),
    })
}

#[test]
fn someone_in_a_voice_channel_has_a_card_without_being_listed() {
    let mut app = bob_live_in_lounge();
    app.dispatch(Action::SelectRoom("lounge".into()));
    app.dispatch(Action::ShowProfile {
        user: "@bob:test".into(),
        large: false,
    });
    let view = app.state.profile.as_ref().expect("a card");
    assert_eq!(view.profile.name, "Bob");
}

#[test]
fn clicking_someone_sharing_from_outside_a_call_asks_then_watches_once_connected() {
    let mut app = bob_live_in_lounge();
    assert!(watches(&show_bob(&mut app)).is_empty());
    assert_eq!(app.state.selected.as_deref(), Some("lounge"));
    assert_eq!(app.state.switch_voice.as_deref(), Some("lounge"));
    assert!(app.state.pending_watch.is_some());
    // Cancelling keeps the channel shown and forgets the stream.
    app.dispatch(Action::CancelVoiceSwitch);
    assert!(app.state.pending_watch.is_none() && app.state.switch_voice.is_none());
    assert_eq!(app.state.selected.as_deref(), Some("lounge"));

    show_bob(&mut app);
    // Not in a call, joining leaves none.
    assert!(matches!(
        app.dispatch(Action::ConfirmVoiceSwitch).as_slice(),
        [Effect::Backend(Command::Voice(voice::Command::Join(room)))] if room == "lounge"
    ));
    let me = || in_call("@alice:test", true, false);
    assert!(watches(&app.apply(call(Phase::Joining, "lounge", vec![me()]))).is_empty());
    // Discord drops a watch before the call connects, and Bob may show
    // sharing only after.
    assert!(watches(&app.apply(call(Phase::Connected, "lounge", vec![me()]))).is_empty());
    let bob = in_call("@bob:test", false, true);
    assert_eq!(
        watches(&app.apply(call(Phase::Connected, "lounge", vec![me(), bob.clone()]))),
        ["@bob:test"]
    );
    assert!(app.state.pending_watch.is_none());
    // Watched once.
    assert!(watches(&app.apply(call(Phase::Connected, "lounge", vec![me(), bob]))).is_empty());
}

#[test]
fn clicking_someone_sharing_from_another_call_switches_and_forgets_a_failed_join() {
    let mut app = bob_live_in_lounge();
    let me = || in_call("@alice:test", true, false);
    app.apply(call(Phase::Connected, "party-voice", vec![me()]));
    show_bob(&mut app);
    assert_eq!(app.state.switch_voice.as_deref(), Some("lounge"));
    assert!(matches!(
        app.dispatch(Action::ConfirmVoiceSwitch).as_slice(),
        [
            Effect::Backend(Command::Voice(voice::Command::Leave)),
            Effect::Backend(Command::Voice(voice::Command::Join(room))),
        ] if room == "lounge"
    ));
    // Leaving the other call keeps the stream to watch.
    app.apply(Event::Voice(voice::State::default()));
    app.apply(call(Phase::Joining, "lounge", vec![]));
    assert!(app.state.pending_watch.is_some());
    // Joining failed.
    app.apply(Event::Voice(voice::State {
        error: Some("Discord voice took too long to connect. Try again.".into()),
        ..Default::default()
    }));
    assert!(app.state.pending_watch.is_none());
    let bob = in_call("@bob:test", false, true);
    assert!(watches(&app.apply(call(Phase::Connected, "lounge", vec![me(), bob]))).is_empty());
}

#[test]
fn clicking_someone_in_the_call_shows_it_and_watches_at_once() {
    let mut app = bob_live_in_lounge();
    let me = |streaming| in_call("@alice:test", true, streaming);
    let bob = in_call("@bob:test", false, true);
    app.apply(call(Phase::Connected, "lounge", vec![me(true), bob]));
    assert_eq!(watches(&show_bob(&mut app)), ["@bob:test"]);
    assert_eq!(app.state.selected.as_deref(), Some("lounge"));
    assert!(app.state.switch_voice.is_none() && app.state.pending_watch.is_none());
    // Not one's own stream.
    app.dispatch(Action::Open("general".into()));
    let effects = app.dispatch(Action::ShowVoicePerson {
        room: "lounge".into(),
        user: "@alice:test".into(),
    });
    assert!(watches(&effects).is_empty() && app.state.pending_watch.is_none());
    assert_eq!(app.state.selected.as_deref(), Some("lounge"));

    // Until Bob shows sharing in the call, it waits; another room or
    // leaving forgets it.
    app.apply(call(Phase::Connected, "lounge", vec![me(false)]));
    assert!(watches(&show_bob(&mut app)).is_empty());
    assert!(app.state.pending_watch.is_some());
    app.dispatch(Action::Open("general".into()));
    assert!(app.state.pending_watch.is_none());
    show_bob(&mut app);
    app.dispatch(Action::Voice(voice::Command::Leave));
    assert!(app.state.pending_watch.is_none());
}

#[test]
fn clicking_someone_with_only_a_camera_shows_the_channel_without_joining() {
    let mut app = connected();
    let lounge = app
        .state
        .rooms
        .iter_mut()
        .map(Arc::make_mut)
        .find(|room| room.id == "lounge")
        .unwrap();
    lounge.people = vec![chat::VoicePerson {
        id: "@bob:test".into(),
        name: "Bob".into(),
        video: true,
        ..Default::default()
    }];
    let effects = show_bob(&mut app);
    assert_eq!(app.state.selected.as_deref(), Some("lounge"));
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::Backend(Command::Voice(_))))
    );
    assert!(app.state.switch_voice.is_none() && app.state.pending_watch.is_none());
    assert!(!app.state.voice.active());
}

#[test]
fn clicking_a_voice_channel_joins_it_where_you_are_and_asks_before_leaving_another() {
    let mut app = Application::default();
    app.dispatch(Action::Preview);
    assert_eq!(app.state.selected.as_deref(), Some("general"));
    // Joining keeps the channel on screen, as Discord's client does: the
    // call shows in the voice dock.
    app.dispatch(Action::SelectRoom("lounge".into()));
    assert_eq!(app.state.voice.room.as_deref(), Some("lounge"));
    assert_eq!(app.state.selected.as_deref(), Some("general"));
    // Clicking the channel you are in shows its call.
    app.dispatch(Action::SelectRoom("lounge".into()));
    assert_eq!(app.state.selected.as_deref(), Some("lounge"));
    assert!(app.state.switch_voice.is_none());
    // Another server's channel asks first, and still doesn't show.
    app.dispatch(Action::Navigate(Navigation::Server("coop".into())));
    app.dispatch(Action::SelectRoom("looking-for-group".into()));
    app.dispatch(Action::SelectRoom("party-voice".into()));
    assert_eq!(app.state.voice.room.as_deref(), Some("lounge"));
    assert_eq!(app.state.switch_voice.as_deref(), Some("party-voice"));
    app.dispatch(Action::CancelVoiceSwitch);
    assert_eq!(app.state.voice.room.as_deref(), Some("lounge"));
    app.dispatch(Action::SelectRoom("party-voice".into()));
    app.dispatch(Action::ConfirmVoiceSwitch);
    assert_eq!(app.state.voice.room.as_deref(), Some("party-voice"));
    assert_eq!(app.state.selected.as_deref(), Some("looking-for-group"));
    // The voice dock's channel line goes to the call.
    app.dispatch(Action::Navigate(Navigation::Server("friends".into())));
    app.dispatch(Action::Open("party-voice".into()));
    assert_eq!(app.state.selected.as_deref(), Some("party-voice"));
    assert!(!app.state.voice_chat);
    // Coming back to a server restores its voice channel without joining it.
    app.dispatch(Action::Navigate(Navigation::Server("friends".into())));
    app.dispatch(Action::Voice(voice::Command::Leave));
    app.dispatch(Action::Navigate(Navigation::Server("coop".into())));
    assert_eq!(app.state.selected.as_deref(), Some("party-voice"));
    assert!(!app.state.voice.active() && app.state.switch_voice.is_none());
    app.dispatch(Action::SelectRoom("party-voice".into()));
    assert_eq!(app.state.voice.room.as_deref(), Some("party-voice"));
}

#[test]
fn a_voice_channel_whose_chat_mentions_you_opens_its_chat_as_it_joins() {
    let mut app = connected();
    let id = "discord:10:11";
    let mut room = preview_room(id, "Lounge", false, 3);
    room.voice = true;
    room.mentions = 1;
    app.state.discord_online = true;
    app.state.rooms.push(Arc::new(room));
    Arc::make_mut(&mut app.state.servers[0])
        .channels
        .push(id.into());
    assert!(
        app.state
            .rooms
            .iter()
            .any(|room| room.id == id && room.voice_chat())
    );
    let server = app.state.servers[0].id.clone();
    app.dispatch(Action::Navigate(Navigation::Server(server)));

    let effects = app.dispatch(Action::SelectRoom(id.into()));
    assert_eq!(app.state.selected.as_deref(), Some(id));
    assert!(app.state.voice_chat);
    assert!(effects.iter().any(|effect| matches!(
        effect, Effect::Backend(Command::Voice(voice::Command::Join(room))) if room == id
    )));
}

#[test]
fn a_full_voice_channel_says_so_and_leaves_the_others_to_join() {
    let mut app = connected();
    app.state.discord_online = true;
    let joins = |effects: &[Effect], id: &str| {
        effects.iter().any(|effect| {
            matches!(effect, Effect::Backend(Command::Voice(voice::Command::Join(room))) if room == id)
        })
    };
    let leaves = |effects: &[Effect]| {
        effects.iter().any(|effect| {
            matches!(
                effect,
                Effect::Backend(Command::Voice(voice::Command::Leave))
            )
        })
    };
    let person = |id: &str| chat::VoicePerson {
        id: id.into(),
        ..Default::default()
    };
    for (id, people) in [
        ("discord:10:11", 2),
        ("discord:10:12", 1),
        ("discord:10:13", 0),
    ] {
        let mut room = preview_room(id, "Lounge", false, 3);
        room.network = Network::Discord;
        room.voice = true;
        room.voice_limit = 2;
        room.people = (0..people).map(|at| person(&at.to_string())).collect();
        app.state.rooms.push(Arc::new(room));
        Arc::make_mut(&mut app.state.servers[0])
            .channels
            .push(id.into());
    }
    let server = app.state.servers[0].id.clone();
    app.dispatch(Action::Navigate(Navigation::Server(server)));

    // Two of two: Discord would answer nothing, so it says why at once.
    let effects = app.dispatch(Action::SelectRoom("discord:10:11".into()));
    assert!(!joins(&effects, "discord:10:11"));
    assert_eq!(
        app.state.notice.as_deref(),
        Some("This voice channel is full.")
    );
    assert!(!app.state.voice.active());
    // One with room joins.
    let effects = app.dispatch(Action::SelectRoom("discord:10:12".into()));
    assert!(joins(&effects, "discord:10:12"));
    // While that join waits for Discord, another channel may be chosen,
    // which leaves it.
    app.state.voice.room = Some("discord:10:12".into());
    app.state.voice.phase = voice::Phase::Joining;
    app.state.skip_switch_prompt = true;
    let effects = app.dispatch(Action::SelectRoom("discord:10:13".into()));
    assert!(leaves(&effects) && joins(&effects, "discord:10:13"));
    // One who may move members joins a full one, as in Discord.
    app.state.voice.phase = voice::Phase::Disconnected;
    app.state.voice.room = None;
    let full = app
        .state
        .rooms
        .iter_mut()
        .find(|room| room.id == "discord:10:11");
    Arc::make_mut(full.unwrap()).voice_moves = true;
    let effects = app.dispatch(Action::SelectRoom("discord:10:11".into()));
    assert!(joins(&effects, "discord:10:11"));
}

/// Join Without Entrance Sound shows where a join sound would play: the
/// account's settings give one for the channel's server or every server.
#[test]
fn a_voice_channel_offers_joining_without_the_join_sound_when_one_would_play() {
    let mut app = connected();
    let id = "discord:10:11";
    let mut room = preview_room(id, "Lounge", false, 3);
    room.voice = true;
    room.network = Network::Discord;
    app.state.discord_online = true;
    app.state.rooms.push(Arc::new(room));
    let quiet = |app: &Application| {
        app.state
            .menu_choices(id)
            .contains(&MenuChoice::JoinQuietly)
    };
    assert!(app.state.menu_choices(id).contains(&MenuChoice::JoinVoice));
    assert!(!quiet(&app), "no join sound");
    app.state.join_sounds.push(voice::JoinSound {
        server: Some("99".into()),
        sound: "1".into(),
        guild: None,
    });
    assert!(!quiet(&app), "another server's");
    app.state.join_sounds[0].server = None;
    assert!(quiet(&app), "every server's");
    app.state.join_sounds[0].server = Some("10".into());
    assert!(quiet(&app), "this server's");
    assert!(matches!(
        app.dispatch(Action::JoinVoiceQuietly(id.into())).as_slice(),
        [Effect::Backend(Command::Voice(voice::Command::Join(room))), ..] if room == id
    ));
}

#[test]
fn a_discord_voice_channels_chat_opens_without_joining_it() {
    let mut app = connected();
    let id = "discord:10:11";
    let mut room = preview_room(id, "Lounge", false, 3);
    room.voice = true;
    room.join_locked = true;
    app.state.discord_online = true;
    app.state.rooms.push(Arc::new(room));
    Arc::make_mut(&mut app.state.servers[0])
        .channels
        .push(id.into());
    let opens = |effects: &[Effect]| {
        effects.iter().any(|effect| {
            matches!(
                effect, Effect::Backend(Command::Open(room)) if room == id
            )
        })
    };

    // Going to it shows its call, and loads no messages.
    let effects = app.dispatch(Action::Open(id.into()));
    assert!(!opens(&effects));
    assert!(!app.state.shows_text() && !app.state.can_write());
    assert!(app.dispatch(Action::Earlier).is_empty());
    assert!(app.state.menu_choices(id).contains(&MenuChoice::OpenChat));

    // Its chat opens without joining, which its roles don't allow.
    let effects = app.dispatch(Action::OpenChat(id.into()));
    assert!(opens(&effects));
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::Backend(Command::Voice(_))))
    );
    assert!(app.state.voice_chat && !app.state.can_join_voice(id));
    app.apply(Event::Timeline {
        room: id.into(),
        messages: timeline(vec![]),
    });
    assert!(app.state.can_write());
    app.dispatch(Action::SetDraft("Hello from voice chat".into()));
    assert!(matches!(
        send_command(app.dispatch(Action::Send)),
        Command::Send { room, body, .. } if room == id && body == "Hello from voice chat"
    ));
    assert!(app.dispatch(Action::Earlier).iter().any(|effect| matches!(
        effect, Effect::Backend(Command::Earlier(room)) if room == id
    )));

    // The header switches back to its call and to its chat again.
    let effects = app.dispatch(Action::ShowVoiceChat(false));
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::Backend(Command::CloseRoom)))
    );
    assert!(!app.state.voice_chat && !app.state.can_write());
    assert!(opens(&app.dispatch(Action::ShowVoiceChat(true))));
    assert!(
        app.state.voice_chat && app.state.room_ready,
        "its messages stay"
    );

    app.state
        .rooms
        .iter_mut()
        .map(Arc::make_mut)
        .find(|room| room.id == id)
        .unwrap()
        .read_only = true;
    assert!(!app.state.can_write());
}

#[test]
fn the_preview_lists_and_chooses_real_devices_across_calls() {
    let mut app = Application::default();
    app.dispatch(Action::Preview);
    let effects = app.dispatch(Action::Voice(voice::Command::Devices));
    assert!(matches!(effects.as_slice(), [Effect::ListDevices]));
    let device = |id: &str| voice::Device {
        id: id.into(),
        name: id.into(),
    };
    app.preview_devices(Ok(voice::Devices {
        microphones: vec![device("mic-a"), device("mic-b")],
        speakers: vec![device("out")],
        cameras: vec![device("camera-a"), device("camera-b")],
    }));
    assert!(
        app.dispatch(Action::Voice(voice::Command::Microphone("mic-b".into())))
            .is_empty()
    );
    app.dispatch(Action::Voice(voice::Command::Camera("camera-b".into())));
    app.dispatch(Action::RequestJoinVoice("lounge".into()));
    app.dispatch(Action::Voice(voice::Command::Leave));
    assert_eq!(app.state.voice.microphones.len(), 2);
    assert_eq!(app.state.voice.microphone.as_deref(), Some("mic-b"));
    assert_eq!(app.state.voice.cameras.len(), 2);
    assert_eq!(app.state.voice.camera.as_deref(), Some("camera-b"));
    app.preview_devices(Err("No sound server.".into()));
    assert_eq!(app.state.voice.error.as_deref(), Some("No sound server."));
    // A signed-in session lists devices in its voice worker instead.
    app.dispatch(Action::Logout);
    app.preview_devices(Ok(voice::Devices::default()));
    assert!(app.state.voice.error.is_none());
}

#[test]
fn preview_and_voice_switching_need_no_backend_and_voice_survives_navigation() {
    let mut app = Application::default();
    assert!(app.dispatch(Action::Preview).is_empty());
    assert_eq!(app.state.messages.len(), 5);
    app.dispatch(Action::SetDraft("Local message".into()));
    assert!(app.dispatch(Action::Send).is_empty());
    assert_eq!(app.state.messages.len(), 6);
    assert_eq!(app.state.messages.last().unwrap().body, "Local message");
    assert!(app.state.draft().is_empty());
    // The preview's calls sound as real ones do.
    assert_eq!(
        sounds(&app.dispatch(Action::RequestJoinVoice("lounge".into()))),
        [Sound::Join]
    );
    assert_eq!(app.state.voice.phase, Phase::Connected);
    assert!(app.state.voice.muted);
    assert!(
        app.dispatch(Action::Navigate(Navigation::DirectMessages))
            .is_empty()
    );
    assert_eq!(app.state.voice.room.as_deref(), Some("lounge"));
    assert!(
        app.dispatch(Action::RequestJoinVoice("party-voice".into()))
            .is_empty()
    );
    assert_eq!(app.state.switch_voice.as_deref(), Some("party-voice"));
    app.dispatch(Action::CancelVoiceSwitch);
    assert_eq!(app.state.voice.room.as_deref(), Some("lounge"));
    app.dispatch(Action::RequestJoinVoice("party-voice".into()));
    assert_eq!(
        sounds(&app.dispatch(Action::ConfirmVoiceSwitch)),
        [Sound::Leave, Sound::Join]
    );
    assert_eq!(app.state.voice.room.as_deref(), Some("party-voice"));
    assert_eq!(
        sounds(&app.dispatch(Action::Voice(voice::Command::Deafen(true)))),
        [Sound::Deafen]
    );
    assert_eq!(
        sounds(&app.dispatch(Action::Voice(voice::Command::Deafen(false)))),
        [Sound::Undeafen]
    );
    // Muted before the deafening, and so after it.
    assert!(app.state.voice.muted);
    // Unmuting while deafened undeafens too.
    app.dispatch(Action::Voice(voice::Command::Deafen(true)));
    assert_eq!(
        sounds(&app.dispatch(Action::Voice(voice::Command::Mute(false)))),
        [Sound::Undeafen]
    );
    assert!(!app.state.voice.muted && !app.state.voice.deafened);
    // Deafening mutes one who talks, and undeafening gives the microphone
    // back, as Discord's client does.
    app.dispatch(Action::Voice(voice::Command::Deafen(true)));
    assert!(app.state.voice.muted && app.state.voice.deafened);
    assert_eq!(
        sounds(&app.dispatch(Action::Voice(voice::Command::Deafen(false)))),
        [Sound::Undeafen]
    );
    assert!(!app.state.voice.muted && !app.state.voice.deafened);
    assert_eq!(
        sounds(&app.dispatch(Action::Voice(voice::Command::Mute(true)))),
        [Sound::Mute]
    );
    // The preference that unmutes on joining does so without a sound.
    assert!(app.dispatch(Action::UnmuteOnJoin).is_empty());
    assert!(!app.state.voice.muted);
    // And the one that deafens, which mutes as well, until undeafened.
    assert!(
        app.dispatch(Action::DeafenOnJoin { unmuted: false })
            .is_empty()
    );
    assert!(app.state.voice.muted && app.state.voice.deafened);
    app.dispatch(Action::Voice(voice::Command::Deafen(false)));
    assert!(!app.state.voice.muted, "unmuted before the deafening");
    // Joined muted and deafened, undeafening leaves the mute; with the
    // preference to join unmuted, it turns the microphone on.
    for unmuted in [false, true] {
        app.dispatch(Action::Voice(voice::Command::Mute(true)));
        app.dispatch(Action::DeafenOnJoin { unmuted });
        assert!(app.state.voice.muted && app.state.voice.deafened);
        app.dispatch(Action::Voice(voice::Command::Deafen(false)));
        assert_eq!(app.state.voice.muted, !unmuted);
    }
    // Muting while deafened is the user's own mute, which stays.
    app.dispatch(Action::Voice(voice::Command::Deafen(true)));
    app.dispatch(Action::Voice(voice::Command::Mute(true)));
    app.dispatch(Action::Voice(voice::Command::Deafen(false)));
    assert!(app.state.voice.muted && !app.state.voice.deafened);
    assert!(app.dispatch(Action::Logout).is_empty());
    assert!(!app.state.preview);
    assert!(!app.state.voice.active());
}

#[test]
fn streams_sound_as_others_start_and_stop_watching() {
    let mut app = connected();
    let person = |id: &str, local: bool| voice::Participant {
        id: id.into(),
        user: id.into(),
        person: id.into(),
        local,
        muted: false,
        deafened: false,
        server_muted: false,
        server_deafened: false,
        speaking: false.into(),
        connected: true,
        problem: None,
        streaming: false,
        video: None,
        avatar: None,
        decoration: None,
        audience: false,
        requested_to_speak: None,
    };
    let frames = std::sync::Arc::new(crate::frames::Frames::create(2, 2).unwrap());
    let call = |sharing: Option<&[&str]>, watching: Option<&[&str]>| voice::State {
        phase: Phase::Connected,
        room: Some("lounge".into()),
        name: "Lounge".into(),
        participants: vec![
            person("me", true),
            person("sam", false),
            person("kim", false),
        ],
        sharing: sharing.map(|viewers| voice::Sharing {
            phase: voice::SharePhase::Live,
            frames: frames.clone(),
            viewers: viewers.iter().map(|&viewer| viewer.into()).collect(),
            blurred: false,
            showing: Default::default(),
        }),
        watching: watching
            .into_iter()
            .map(|viewers| voice::Watching {
                user: "sam".into(),
                name: "sam".into(),
                opening: false,
                frames: None,
                viewers: viewers.iter().map(|&viewer| viewer.into()).collect(),
                quality: None,
                paused: false,
                frozen: false,
            })
            .collect(),
        ..Default::default()
    };
    let mut heard = |state: voice::State| sounds(&app.apply(Event::Voice(state)));
    assert_eq!(heard(call(None, None)), [Sound::Join]);
    // Going live, with no one watching yet, and someone starting.
    assert_eq!(heard(call(Some(&[]), None)), []);
    assert_eq!(heard(call(Some(&["sam"]), None)), [Sound::ViewerJoin]);
    assert_eq!(heard(call(Some(&["sam"]), None)), []);
    assert_eq!(heard(call(Some(&[]), None)), [Sound::ViewerLeave]);
    // Watching Sam's stream: this account among its viewers makes no sound,
    // and nor do those already watching; others coming and going do.
    assert_eq!(heard(call(Some(&[]), Some(&["me", "kim"]))), []);
    assert_eq!(
        heard(call(Some(&["kim"]), Some(&["me", "kim"]))),
        [Sound::ViewerJoin]
    );
    assert_eq!(
        heard(call(Some(&["kim"]), Some(&["me"]))),
        [Sound::ViewerLeave]
    );
    // A stream ending makes no viewer sound.
    assert_eq!(heard(call(None, Some(&["me"]))), []);
}

/// Moved by someone, this account's camera, and a call that ends by itself
/// each have their sound; leaving keeps its own, whatever was said before.
#[test]
fn a_move_the_camera_and_a_lost_call_have_sounds() {
    let mut app = connected();
    let call = |room: &str, camera: voice::CameraPhase| voice::State {
        phase: Phase::Connected,
        room: Some(room.into()),
        camera_phase: camera,
        error: Some("Discord ended your stream.".into()),
        ..Default::default()
    };
    let gone = |error: &str| voice::State {
        phase: Phase::Leaving,
        error: Some(error.into()),
        ..Default::default()
    };
    let mut heard = |state: voice::State| sounds(&app.apply(Event::Voice(state)));
    let (off, on) = (voice::CameraPhase::Off, voice::CameraPhase::On);
    assert_eq!(heard(call("lounge", off)), [Sound::Join]);
    assert_eq!(heard(call("lounge", voice::CameraPhase::Starting)), []);
    assert_eq!(heard(call("lounge", on)), [Sound::CameraOn]);
    assert_eq!(heard(call("lounge", off)), [Sound::CameraOff]);
    assert_eq!(heard(call("den", off)), [Sound::Moved]);
    assert_eq!(heard(gone("Discord ended your stream.")), [Sound::Leave]);
    assert_eq!(heard(call("den", off)), [Sound::Join]);
    assert_eq!(
        heard(gone("Discord voice disconnected.")),
        [Sound::Disconnected]
    );
}

#[test]
fn others_going_live_and_ending_sounds_but_not_as_anyone_comes_or_goes_streaming() {
    let mut app = connected();
    let person = |id: &str, local: bool, streaming: bool| voice::Participant {
        id: id.into(),
        user: id.into(),
        person: id.into(),
        local,
        muted: false,
        deafened: false,
        server_muted: false,
        server_deafened: false,
        speaking: false.into(),
        connected: true,
        problem: None,
        streaming,
        video: None,
        avatar: None,
        decoration: None,
        audience: false,
        requested_to_speak: None,
    };
    let call = |me: bool, people: &[(&str, bool)]| voice::State {
        phase: Phase::Connected,
        room: Some("lounge".into()),
        name: "Lounge".into(),
        participants: std::iter::once(person("me", true, me))
            .chain(
                people
                    .iter()
                    .map(|&(id, streaming)| person(id, false, streaming)),
            )
            .collect(),
        ..Default::default()
    };
    let mut heard = |state: voice::State| sounds(&app.apply(Event::Voice(state)));
    // Sam streams already as this account joins, and Kim as they arrive.
    assert_eq!(heard(call(false, &[("sam", true)])), [Sound::Join]);
    assert_eq!(
        heard(call(false, &[("sam", true), ("kim", true)])),
        [Sound::Join]
    );
    assert_eq!(
        heard(call(false, &[("sam", true), ("kim", false)])),
        [Sound::StreamStop]
    );
    assert_eq!(
        heard(call(false, &[("sam", true), ("kim", true)])),
        [Sound::StreamStart]
    );
    assert_eq!(heard(call(false, &[("sam", true), ("kim", true)])), []);
    assert_eq!(
        heard(call(false, &[("sam", false), ("kim", true)])),
        [Sound::StreamStop]
    );
    // Kim leaving mid-stream makes only the sound of leaving.
    assert_eq!(heard(call(false, &[("sam", false)])), [Sound::Leave]);
    // This account going live and ending makes none.
    assert_eq!(heard(call(true, &[("sam", false)])), []);
    assert_eq!(heard(call(false, &[("sam", false)])), []);
}

#[test]
fn camera_sounds_tell_of_cameras_turned_on_and_off() {
    let mut app = connected();
    let person = |id: &str, local: bool, filming: bool| voice::Participant {
        id: id.into(),
        user: id.into(),
        person: id.into(),
        local,
        muted: false,
        deafened: false,
        server_muted: false,
        server_deafened: false,
        speaking: false.into(),
        connected: true,
        problem: None,
        streaming: false,
        video: filming.then(crate::picture::Feed::new),
        avatar: None,
        decoration: None,
        audience: false,
        requested_to_speak: None,
    };
    let call = |filming: bool| voice::State {
        phase: Phase::Connected,
        room: Some("lounge".into()),
        name: "Lounge".into(),
        participants: vec![person("me", true, false), person("sam", false, filming)],
        ..Default::default()
    };
    app.apply(Event::Voice(call(false)));
    assert_eq!(
        sounds(&app.apply(Event::Voice(call(true)))),
        [],
        "off unless turned on"
    );
    app.apply(Event::Voice(call(false)));
    crate::extras::test_camera_sounds(true);
    let on = sounds(&app.apply(Event::Voice(call(true))));
    let off = sounds(&app.apply(Event::Voice(call(false))));
    crate::extras::test_camera_sounds(false);
    assert_eq!(on, [Sound::StreamStart]);
    assert_eq!(off, [Sound::StreamStop]);
}

#[test]
fn screen_share_alert_tells_who_started_sharing() {
    let mut app = connected();
    let person = |id: &str, local: bool, streaming: bool| voice::Participant {
        id: id.into(),
        user: id.into(),
        person: id.into(),
        local,
        muted: false,
        deafened: false,
        server_muted: false,
        server_deafened: false,
        speaking: false.into(),
        connected: true,
        problem: None,
        streaming,
        video: None,
        avatar: None,
        decoration: None,
        audience: false,
        requested_to_speak: None,
    };
    let call = |people: &[(&str, bool)]| voice::State {
        phase: Phase::Connected,
        room: Some("lounge".into()),
        name: "Lounge".into(),
        participants: std::iter::once(person("me", true, false))
            .chain(
                people
                    .iter()
                    .map(|&(id, streaming)| person(id, false, streaming)),
            )
            .collect(),
        ..Default::default()
    };
    let alerts = |effects: Vec<Effect>| -> Vec<String> {
        effects
            .into_iter()
            .filter_map(|effect| match effect {
                Effect::Notify(alert) => Some(alert.body),
                _ => None,
            })
            .collect()
    };
    app.apply(Event::Voice(call(&[("sam", false)])));
    // Off, nothing tells.
    assert!(alerts(app.apply(Event::Voice(call(&[("sam", true)])))).is_empty());
    app.apply(Event::Voice(call(&[("sam", false)])));
    crate::extras::test_screen_share_alert(true);
    let told = alerts(app.apply(Event::Voice(call(&[("sam", true)]))));
    let again = alerts(app.apply(Event::Voice(call(&[("sam", true)]))));
    app.apply(Event::Voice(call(&[("sam", false)])));
    app.state.discord_presence = Some("dnd".into());
    let effects = app.apply(Event::Voice(call(&[("sam", true)])));
    let sounded = effects
        .iter()
        .any(|effect| matches!(effect, Effect::Sound(Sound::StreamStart)));
    assert!(sounded, "a call still sounds in Do Not Disturb");
    let disturbed = alerts(effects);
    crate::extras::test_screen_share_alert(false);
    assert!(disturbed.is_empty(), "none in Do Not Disturb");
    assert_eq!(told, ["sam started sharing their screen."]);
    assert!(again.is_empty(), "once");
}

#[test]
fn calls_sound_as_people_come_and_go_but_not_while_reconnecting_or_ringing() {
    let mut app = connected();
    let person = |id: &str, local: bool, connected: bool| voice::Participant {
        id: id.into(),
        user: id.into(),
        person: id.into(),
        local,
        muted: false,
        deafened: false,
        server_muted: false,
        server_deafened: false,
        speaking: false.into(),
        connected,
        problem: None,
        streaming: false,
        video: None,
        avatar: None,
        decoration: None,
        audience: false,
        requested_to_speak: None,
    };
    let call = |phase: Phase, people: &[(&str, bool)]| voice::State {
        phase,
        room: Some("lounge".into()),
        name: "Lounge".into(),
        muted: false,
        participants: std::iter::once(person("me", true, true))
            .chain(
                people
                    .iter()
                    .map(|&(id, connected)| person(id, false, connected)),
            )
            .collect(),
        ..Default::default()
    };
    let mut heard = |state: voice::State| sounds(&app.apply(Event::Voice(state)));
    assert_eq!(heard(call(Phase::Joining, &[])), []);
    // Those already there when this account arrives make no sound of their own.
    assert_eq!(
        heard(call(Phase::Connected, &[("sam", true)])),
        [Sound::Join]
    );
    // Someone a DM call is ringing isn't there until they answer.
    assert_eq!(
        heard(call(Phase::Connected, &[("sam", true), ("kim", false)])),
        []
    );
    assert_eq!(
        heard(call(Phase::Connected, &[("sam", true), ("kim", true)])),
        [Sound::Join]
    );
    // Two going at once make one sound.
    assert_eq!(heard(call(Phase::Connected, &[])), [Sound::Leave]);
    assert_eq!(heard(call(Phase::Reconnecting, &[])), []);
    assert_eq!(heard(call(Phase::Connected, &[("sam", true)])), []);
    assert_eq!(heard(call(Phase::Leaving, &[])), [Sound::Leave]);
    assert_eq!(heard(voice::State::default()), []);

    // Muting sounds as it's asked for, rather than once the call confirms it.
    app.apply(Event::Voice(call(Phase::Connected, &[])));
    let effects = app.dispatch(Action::Voice(voice::Command::Mute(true)));
    assert!(matches!(
        effects.as_slice(),
        [
            Effect::Backend(Command::Voice(voice::Command::Mute(true))),
            Effect::Sound(Sound::Mute)
        ]
    ));
    // Pause Camera, Mic and Stream makes no sound of it, either way.
    for muted in [true, false] {
        let effects = app.dispatch(Action::MuteQuietly(muted));
        assert!(matches!(
            effects.as_slice(),
            [Effect::Backend(Command::Voice(voice::Command::Mute(told)))] if *told == muted
        ));
    }
    assert!(matches!(
        app.dispatch(Action::UnmuteOnJoin).as_slice(),
        [Effect::Backend(Command::Voice(voice::Command::Mute(false)))]
    ));
    assert!(matches!(
        app.dispatch(Action::DeafenOnJoin { unmuted: false })
            .as_slice(),
        [Effect::Backend(Command::Voice(voice::Command::Deafen(
            true
        )))]
    ));
    assert!(matches!(
        app.dispatch(Action::DeafenOnJoin { unmuted: true })
            .as_slice(),
        [Effect::Backend(Command::Voice(
            voice::Command::DeafenUnmuted
        ))]
    ));
}

/// Muted or deafened by a command while the call connects, it starts so:
/// the preferences that act as it connects don't undo it. The next call
/// starts as they ask again.
#[test]
fn what_is_asked_while_a_call_connects_outlives_the_join_preferences() {
    use crate::voice::Command::{Deafen, DeafenUnmuted, Mute};
    let sent = |effects: Vec<Effect>| {
        effects
            .into_iter()
            .map(|effect| match effect {
                Effect::Backend(Command::Voice(Mute(muted))) => format!("mute {muted}"),
                Effect::Backend(Command::Voice(Deafen(deafened))) => format!("deafen {deafened}"),
                Effect::Backend(Command::Voice(DeafenUnmuted)) => "deafen unmuted".to_owned(),
                _ => "something else".to_owned(),
            })
            .collect::<Vec<_>>()
    };
    // Each command asked meanwhile, then what the preference to join
    // unmuted sends, and the one to join deafened and unmuted.
    for (asked, unmuting, deafening) in [
        (vec![], vec!["mute false"], "deafen unmuted"),
        (vec![Mute(true)], vec![], "deafen true"),
        (
            vec![Mute(true), Mute(false)],
            vec!["mute false"],
            "deafen unmuted",
        ),
        (vec![Deafen(true)], vec!["deafen unmuted"], "deafen unmuted"),
        (vec![Mute(true), Deafen(true)], vec![], "deafen true"),
        (
            vec![Deafen(true), Deafen(false)],
            vec!["mute false"],
            "deafen unmuted",
        ),
    ] {
        let mut app = connected();
        app.apply(Event::Voice(voice::State {
            phase: Phase::Joining,
            room: Some("lounge".into()),
            ..Default::default()
        }));
        for command in asked {
            assert_eq!(
                app.dispatch(Action::Voice(command)).len(),
                1,
                "sent to the call, with no sound"
            );
        }
        app.apply(Event::Voice(voice::State {
            phase: Phase::Connected,
            room: Some("lounge".into()),
            ..Default::default()
        }));
        assert_eq!(sent(app.dispatch(Action::UnmuteOnJoin)), unmuting);
        assert_eq!(
            sent(app.dispatch(Action::DeafenOnJoin { unmuted: true })),
            [deafening]
        );
        // The next call, once out of this one.
        app.apply(Event::Voice(voice::State::default()));
        app.dispatch(Action::Voice(voice::Command::Join("lounge".into())));
        assert_eq!(sent(app.dispatch(Action::UnmuteOnJoin)), ["mute false"]);
    }
}

#[test]
fn a_call_moved_to_another_channel_takes_its_view_along() {
    let mut app = connected();
    let call = |room: &str| {
        Event::Voice(voice::State {
            phase: Phase::Connected,
            room: Some(room.into()),
            ..Default::default()
        })
    };
    app.dispatch(Action::Open("lounge".into()));
    app.apply(call("lounge"));
    app.apply(call("party-voice"));
    assert_eq!(app.state.selected.as_deref(), Some("party-voice"));
    // Viewing another room, the view stays.
    app.dispatch(Action::Open("games".into()));
    app.apply(call("lounge"));
    assert_eq!(app.state.selected.as_deref(), Some("games"));
}

#[test]
fn native_voice_switch_is_explicit_and_rechecks_trust_before_leaving() {
    let mut app = connected();
    app.apply(Event::Voice(voice::State {
        phase: Phase::Connected,
        room: Some("lounge".into()),
        name: "Lounge".into(),
        ..Default::default()
    }));
    app.dispatch(Action::Navigate(Navigation::Server("friends".into())));
    assert_eq!(app.state.voice.room.as_deref(), Some("lounge"));
    assert!(
        app.dispatch(Action::RequestJoinVoice("party-voice".into()))
            .is_empty()
    );
    assert_eq!(app.state.voice.room.as_deref(), Some("lounge"));
    app.apply(Event::Trust {
        trusted: false,
        error: None,
    });
    assert!(app.dispatch(Action::ConfirmVoiceSwitch).is_empty());
    assert!(app.state.switch_voice.is_none());
    app.apply(Event::Trust {
        trusted: true,
        error: None,
    });
    app.dispatch(Action::RequestJoinVoice("party-voice".into()));
    assert!(matches!(
        app.dispatch(Action::ConfirmVoiceSwitch).as_slice(),
        [
            Effect::Backend(Command::Voice(voice::Command::Leave)),
            Effect::Backend(Command::Voice(voice::Command::Join(id)))
        ] if id == "party-voice"
    ));
}

#[test]
#[cfg(feature = "discord")]
fn discord_dm_calls_start_ring_and_are_answered() {
    use backcord_discord::service::{Conversation, Snapshot, Status, VoiceMember};
    let person = |id: &str, name: &str| VoiceMember {
        user_id: id.into(),
        name: name.into(),
        avatar: format!("{id}.png"),
        decoration: None,
        muted: false,
        deafened: false,
        streaming: false,
        video: false,
        elsewhere: false,
        session: None,
        tag: None,
        style: None,
        server_muted: false,
        server_deafened: false,
        suppressed: false,
        requested_to_speak: None,
        color: None,
    };
    let snapshot = |ringing: Vec<VoiceMember>, in_call: Vec<VoiceMember>| Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        conversations: vec![
            Arc::new(Conversation {
                id: "30".into(),
                name: "Ann".into(),
                people: 2,
                person: Some("2".into()),
                ringing,
                ..Default::default()
            }),
            Arc::new(Conversation {
                id: "40".into(),
                name: "Erin".into(),
                people: 2,
                request: true,
                ..Default::default()
            }),
        ],
        voice: [("30".to_owned(), in_call)].into(),
        ..Default::default()
    };
    let mut app = Application::default();
    app.apply(discord_event(snapshot(vec![], vec![])));
    let dm = "discord:@me:30".to_owned();
    assert!(app.state.can_join_voice(&dm), "a DM has a call");
    assert!(
        !app.state.can_join_voice("discord:@me:40"),
        "a request waits for an answer"
    );

    // Ann calls: the DM rings once, with a notification, until answered.
    let effects = app.apply(discord_event(snapshot(
        vec![person("1", "Me")],
        vec![person("2", "Ann")],
    )));
    let alerts: Vec<_> = effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Notify(alert) => Some((alert.call, alert.room.as_str(), alert.title.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(alerts, [(true, dm.as_str(), "Ann")]);
    assert!(
        effects
            .iter()
            .all(|effect| !matches!(effect, Effect::Notify(alert) if !alert.english_body)),
        "its words are translated"
    );
    let room = app.state.rooms.iter().find(|room| room.id == dm).unwrap();
    assert!(room.incoming && room.ringing.is_empty());
    assert_eq!(room.people[0].name, "Ann");
    assert!(
        !app.apply(discord_event(snapshot(
            vec![person("1", "Me")],
            vec![person("2", "Ann")],
        )))
        .iter()
        .any(|effect| matches!(effect, Effect::Notify(_))),
        "a call notifies once"
    );
    assert!(matches!(
        app.dispatch(Action::DeclineCall(dm.clone())).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::DeclineCall { room }))] if *room == dm
    ));
    let erin = "discord:@me:40";
    app.dispatch(Action::Open(erin.into()));
    assert_eq!(app.state.selected.as_deref(), Some(erin));
    let effects = app.dispatch(Action::AcceptCall(dm.clone()));
    assert_eq!(
        app.state.selected.as_deref(),
        Some(erin),
        "answering leaves what shows, as Discord's client does"
    );
    assert!(matches!(
        effects.last(),
        Some(Effect::Backend(Command::Voice(voice::Command::Join(id)))) if *id == dm
    ));
    // Without video, a camera an earlier call left waiting stays off; with
    // it, the camera waits for this call.
    app.state.pending_camera = Some(dm.clone());
    app.dispatch(Action::AcceptCall(dm.clone()));
    assert_eq!(app.state.pending_camera, None);
    let effects = app.dispatch(Action::AcceptVideoCall(dm.clone()));
    assert_eq!(app.state.pending_camera.as_ref(), Some(&dm));
    assert!(matches!(
        effects.last(),
        Some(Effect::Backend(Command::Voice(voice::Command::Join(id)))) if *id == dm
    ));
}

#[test]
#[cfg(feature = "discord")]
fn do_not_disturb_shows_a_call_without_notifying() {
    use backcord_discord::service::{Conversation, DO_NOT_DISTURB, Snapshot, Status, VoiceMember};
    let ann = VoiceMember {
        user_id: "2".into(),
        name: "Ann".into(),
        avatar: "2.png".into(),
        decoration: None,
        muted: false,
        deafened: false,
        streaming: false,
        video: false,
        elsewhere: false,
        session: None,
        tag: None,
        style: None,
        server_muted: false,
        server_deafened: false,
        suppressed: false,
        requested_to_speak: None,
        color: None,
    };
    let mut app = Application::default();
    let effects = app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        presence: DO_NOT_DISTURB.into(),
        conversations: vec![Arc::new(Conversation {
            id: "30".into(),
            name: "Ann".into(),
            people: 2,
            person: Some("2".into()),
            ringing: vec![VoiceMember {
                user_id: "1".into(),
                name: "Me".into(),
                ..ann.clone()
            }],
            ..Default::default()
        })],
        voice: [("30".to_owned(), vec![ann])].into(),
        ..Default::default()
    }));
    assert!(app.state.do_not_disturb());
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::Notify(_))),
        "Do Not Disturb doesn't notify"
    );
    let room = app
        .state
        .rooms
        .iter()
        .find(|room| room.id == "discord:@me:30");
    assert!(
        room.is_some_and(|room| room.incoming),
        "the call still shows"
    );
}

#[test]
fn a_video_call_joins_then_turns_the_camera_on_once_connected_and_forgets_a_failed_join() {
    let films = |effects: &[Effect]| {
        effects
            .iter()
            .filter(|effect| {
                matches!(
                    effect,
                    Effect::Backend(Command::Voice(voice::Command::Video(true)))
                )
            })
            .count()
    };
    let mut app = bob_live_in_lounge();
    let me = || in_call("@alice:test", true, false);
    assert!(matches!(
        app.dispatch(Action::StartVideoCall("lounge".into())).as_slice(),
        [Effect::Backend(Command::Voice(voice::Command::Join(room)))] if room == "lounge"
    ));
    assert_eq!(app.state.pending_camera.as_deref(), Some("lounge"));
    assert_eq!(
        films(&app.apply(call(Phase::Joining, "lounge", vec![me()]))),
        0
    );
    assert_eq!(
        films(&app.apply(call(Phase::Connected, "lounge", vec![me()]))),
        1
    );
    assert!(app.state.pending_camera.is_none());

    // From another call: leaving that one keeps the camera to turn on.
    let mut other = bob_live_in_lounge();
    other.apply(call(Phase::Connected, "party-voice", vec![me()]));
    other.dispatch(Action::StartVideoCall("lounge".into()));
    other.dispatch(Action::ConfirmVoiceSwitch);
    other.apply(Event::Voice(voice::State::default()));
    other.apply(call(Phase::Joining, "lounge", vec![me()]));
    assert_eq!(
        films(&other.apply(call(Phase::Connected, "lounge", vec![me()]))),
        1
    );

    // Filmed once.
    assert_eq!(
        films(&app.apply(call(Phase::Connected, "lounge", vec![me()]))),
        0
    );

    // A join that fails forgets the camera.
    let mut app = bob_live_in_lounge();
    app.dispatch(Action::StartVideoCall("lounge".into()));
    app.apply(call(Phase::Joining, "lounge", vec![]));
    app.apply(Event::Voice(voice::State {
        error: Some("Discord voice took too long to connect. Try again.".into()),
        ..Default::default()
    }));
    assert!(app.state.pending_camera.is_none());
}

/// The voice channels effects join.
fn joins(effects: &[Effect]) -> Vec<&str> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Backend(Command::Voice(voice::Command::Join(room))) => Some(room.as_str()),
            _ => None,
        })
        .collect()
}

/// `connected()`, with the Lounge a Discord server's voice channel and
/// Discord online.
fn discord_lounge() -> Application {
    let mut app = connected();
    let lounge = app
        .state
        .rooms
        .iter_mut()
        .map(Arc::make_mut)
        .find(|room| room.id == "lounge")
        .unwrap();
    lounge.network = Network::Discord;
    lounge.voice = true;
    app.state.discord_online = true;
    app
}

/// The Lounge of [`server_lounge`].
const LOUNGE: &str = "discord:10:14";

/// `discord_lounge`, the Lounge under an id as a Discord server's channel has.
fn server_lounge() -> Application {
    let mut app = discord_lounge();
    let lounge = app
        .state
        .rooms
        .iter_mut()
        .map(Arc::make_mut)
        .find(|room| room.id == "lounge");
    lounge.unwrap().id = LOUNGE.into();
    app
}

#[test]
fn anti_disconnect_joins_a_channel_again_when_someone_disconnects_this_account() {
    let mut app = server_lounge();
    let disconnected = || {
        Event::Voice(voice::State {
            error: Some("You were disconnected from the voice channel.".into()),
            ..Default::default()
        })
    };
    app.apply(call(Phase::Connected, LOUNGE, vec![]));
    assert!(joins(&app.apply(disconnected())).is_empty(), "off");
    app.dispatch(Action::AntiDisconnect(true));
    app.apply(call(Phase::Connected, LOUNGE, vec![]));
    assert_eq!(joins(&app.apply(disconnected())), [LOUNGE]);
    // As a call ends: leaving first, then the error.
    app.apply(call(Phase::Connected, LOUNGE, vec![]));
    app.rejoined_at = 0;
    assert!(joins(&app.apply(call(Phase::Leaving, LOUNGE, vec![]))).is_empty());
    assert_eq!(joins(&app.apply(disconnected())), [LOUNGE]);
    // A join that failed isn't joined again.
    app.apply(call(Phase::Joining, LOUNGE, vec![]));
    app.apply(call(Phase::Leaving, LOUNGE, vec![]));
    assert!(
        joins(&app.apply(disconnected())).is_empty(),
        "never connected"
    );
    // Leaving by hand stays left.
    app.apply(call(Phase::Connected, LOUNGE, vec![]));
    assert!(joins(&app.apply(Event::Voice(voice::State::default()))).is_empty());
    // Not into a channel this account may no longer join.
    app.apply(call(Phase::Connected, LOUNGE, vec![]));
    let lounge = app
        .state
        .rooms
        .iter_mut()
        .map(Arc::make_mut)
        .find(|room| room.id == LOUNGE);
    lounge.unwrap().join_locked = true;
    app.rejoined_at = 0;
    assert!(joins(&app.apply(disconnected())).is_empty());
    assert!(
        app.state.rejoining.is_none(),
        "done with it, not ticking on"
    );
}

#[test]
fn anti_disconnect_never_gives_up() {
    let mut app = server_lounge();
    app.dispatch(Action::AntiDisconnect(true));
    let mut rejoined = 0;
    for _ in 0..8 {
        app.apply(call(Phase::Connected, LOUNGE, vec![]));
        app.rejoined_at = 0;
        let effects = app.apply(Event::Voice(voice::State {
            error: Some("Discord voice disconnected. Join again to reconnect.".into()),
            ..Default::default()
        }));
        rejoined += joins(&effects).len();
    }
    assert_eq!(rejoined, 8);
    // A join again that failed is tried again as its time comes, until
    // it's back in the call.
    app.apply(call(Phase::Joining, LOUNGE, vec![]));
    app.apply(Event::Voice(voice::State {
        error: Some("Discord voice disconnected. Join again to reconnect.".into()),
        ..Default::default()
    }));
    assert_eq!(app.state.rejoining.as_deref(), Some(LOUNGE));
    assert_eq!(joins(&app.voice_retries(u64::MAX)), [LOUNGE]);
    app.apply(call(Phase::Connected, LOUNGE, vec![]));
    assert!(app.state.rejoining.is_none());
    assert!(joins(&app.voice_retries(u64::MAX)).is_empty());
}

#[test]
fn anti_disconnect_waits_between_joins_when_dropped_again_at_once() {
    let mut app = server_lounge();
    app.dispatch(Action::AntiDisconnect(true));
    let now = 1_000_000;
    assert_eq!(joins(&app.rejoin_voice_at(LOUNGE.into(), now)), [LOUNGE]);
    // Dropped again a moment after joining: no join straight away...
    assert!(joins(&app.rejoin_voice_at(LOUNGE.into(), now + 100)).is_empty());
    assert_eq!(app.state.rejoining.as_deref(), Some(LOUNGE));
    assert!(joins(&app.voice_retries(now + 200)).is_empty());
    // ...but once the gap has passed, as the window ticks.
    assert_eq!(
        joins(&app.voice_retries(now + crate::application::calls::RETRY_MS)),
        [LOUNGE]
    );
}

/// Something went wrong in the call before it was left (a stream ended, a
/// camera didn't open), which its end still says: it stays left, whichever
/// way it was left, and only the next call is joined again.
#[test]
fn anti_disconnect_never_joins_again_a_call_that_was_left() {
    let ways: [fn(&mut Application) -> Vec<Effect>; 3] = [
        // The dock, a keybind, Call Sleep Timer.
        |app| app.dispatch(Action::Voice(voice::Command::Leave)),
        // Exit Sounds, once its sound played, and an answered call.
        |app| app.voice_command_quietly(voice::Command::Leave),
        // Another channel instead.
        |app| {
            app.state.switch_voice = Some("party-voice".into());
            app.dispatch(Action::ConfirmVoiceSwitch)
        },
    ];
    let wrong = |phase: Phase| {
        Event::Voice(voice::State {
            phase,
            room: (phase != Phase::Disconnected).then(|| LOUNGE.into()),
            error: Some("Discord ended your stream.".into()),
            ..Default::default()
        })
    };
    for (index, leave) in ways.into_iter().enumerate() {
        let mut app = server_lounge();
        app.dispatch(Action::AntiDisconnect(true));
        app.apply(call(Phase::Connected, LOUNGE, vec![]));
        app.apply(wrong(Phase::Connected));
        assert!(
            leave(&mut app).iter().any(|effect| matches!(
                effect,
                Effect::Backend(Command::Voice(voice::Command::Leave))
            )),
            "way {index}"
        );
        // Said before the call heard it was left, then its end.
        app.apply(wrong(Phase::Connected));
        app.apply(wrong(Phase::Leaving));
        assert!(
            joins(&app.apply(wrong(Phase::Disconnected))).is_empty(),
            "way {index}"
        );
        assert!(app.state.rejoining.is_none(), "way {index}");
        app.apply(call(Phase::Joining, LOUNGE, vec![]));
        app.apply(call(Phase::Connected, LOUNGE, vec![]));
        assert_eq!(
            joins(&app.apply(wrong(Phase::Disconnected))),
            [LOUNGE],
            "the next call, way {index}"
        );
    }
}

#[test]
fn a_wait_to_join_again_ends_when_the_person_says_so() {
    use crate::application::calls::RETRY_MS;
    let now = 1_000_000;
    let waiting = || {
        let mut app = server_lounge();
        app.dispatch(Action::AntiDisconnect(true));
        app.state.discord_online = false;
        app.rejoin_voice_at(LOUNGE.into(), now);
        app.state.voice.error = Some("Lost the connection to Discord.".into());
        app.state.discord_online = true;
        app
    };
    let later = |app: &mut Application| joins(&app.voice_retries(now + 2 * RETRY_MS)).len();
    assert_eq!(later(&mut waiting()), 1, "left alone, it joins");
    for stop in [
        Action::DismissVoiceError,
        Action::Voice(voice::Command::Leave),
    ] {
        let mut app = waiting();
        // A join may be on its way already: it's left too.
        assert!(app.dispatch(stop).iter().any(|effect| matches!(
            effect,
            Effect::Backend(Command::Voice(voice::Command::Leave))
        )));
        assert!(app.state.rejoining.is_none() && app.rejoin_waits.is_none());
        assert!(app.state.voice.error.is_none());
        assert_eq!(later(&mut app), 0);
    }
    // Another channel joined by hand takes its place.
    let mut app = waiting();
    app.voice_command_quietly(voice::Command::Join("party-voice".into()));
    assert_eq!(later(&mut app), 0);
    // Nor is the call taken back from another client in another channel.
    let mut app = waiting();
    app.state.discord_user = Some("7".into());
    let party = app
        .state
        .rooms
        .iter_mut()
        .map(Arc::make_mut)
        .find(|room| room.id == "party-voice")
        .unwrap();
    party.network = Network::Discord;
    party.people = vec![chat::VoicePerson {
        id: "7".into(),
        ..Default::default()
    }];
    assert_eq!(later(&mut app), 0);
    assert!(app.state.rejoining.is_none());
}

#[test]
fn anti_disconnect_waits_for_discord_to_be_back() {
    use crate::application::calls::{REJOIN_WAIT_MS, RETRY_MS};
    let mut app = server_lounge();
    app.dispatch(Action::AntiDisconnect(true));
    // The network went, Discord's connection and the call with it.
    app.state.discord_online = false;
    let now = 1_000_000;
    assert!(joins(&app.rejoin_voice_at(LOUNGE.into(), now)).is_empty());
    assert!(joins(&app.voice_retries(now + RETRY_MS)).is_empty());
    assert_eq!(app.state.rejoining.as_deref(), Some(LOUNGE));
    app.state.discord_online = true;
    assert_eq!(joins(&app.voice_retries(now + 2 * RETRY_MS)), [LOUNGE]);
    // Away for too long, it isn't joined out of the blue once back.
    app.state.discord_online = false;
    let now = 2_000_000;
    assert!(joins(&app.rejoin_voice_at(LOUNGE.into(), now)).is_empty());
    assert!(joins(&app.voice_retries(now + REJOIN_WAIT_MS)).is_empty());
    assert!(app.state.rejoining.is_none());
    // Nor with the account signed out.
    app.rejoin_voice_at(LOUNGE.into(), 2 * now);
    assert!(app.state.rejoining.is_some());
    app.forget_discord();
    assert!(app.state.rejoining.is_none());
}

#[test]
fn anti_disconnect_stops_ticking_once_the_channel_is_gone() {
    let mut app = server_lounge();
    app.dispatch(Action::AntiDisconnect(true));
    let now = 1_000_000;
    app.rejoin_voice_at(LOUNGE.into(), now);
    app.state.rooms.retain(|room| room.id != LOUNGE);
    assert!(joins(&app.voice_retries(now + crate::application::calls::RETRY_MS)).is_empty());
    assert!(app.state.rejoining.is_none());
}

/// Voice settings opened, or a headset plugged in, has the voice thread say
/// there is no call and no error: the wait to join again goes on.
#[test]
fn news_of_something_else_doesnt_end_a_wait_to_join_again() {
    use crate::application::calls::RETRY_MS;
    let mut app = server_lounge();
    app.dispatch(Action::AntiDisconnect(true));
    let now = 1_000_000;
    app.rejoin_voice_at(LOUNGE.into(), now);
    app.apply(Event::Voice(voice::State::default()));
    assert_eq!(app.state.rejoining.as_deref(), Some(LOUNGE));
    assert_eq!(joins(&app.voice_retries(now + RETRY_MS)), [LOUNGE]);
    // The join it made, left without an error, ends it.
    app.apply(call(Phase::Joining, LOUNGE, vec![]));
    app.apply(Event::Voice(voice::State::default()));
    assert!(app.state.rejoining.is_none());
}

/// Only a server's channel is joined again: a DM's or a Matrix room's call
/// that dropped doesn't say it's about to be, offline or not.
#[test]
fn a_dms_call_that_drops_promises_no_join() {
    for room in ["discord:@me:30", "!call:test"] {
        for online in [true, false] {
            let mut app = server_lounge();
            app.dispatch(Action::AntiDisconnect(true));
            app.state.discord_online = online;
            app.apply(call(Phase::Connected, room, vec![]));
            let effects = app.apply(Event::Voice(voice::State {
                error: Some("Discord voice disconnected. Join again to reconnect.".into()),
                ..Default::default()
            }));
            assert!(joins(&effects).is_empty(), "{room}");
            assert!(app.state.rejoining.is_none(), "{room}");
            assert!(app.state.voice.error.is_some(), "it says so instead");
        }
    }
}

/// The place this account's dropped call still holds is its own to take.
#[test]
fn a_channel_isnt_full_for_the_account_already_in_it() {
    let mut app = server_lounge();
    app.dispatch(Action::AntiDisconnect(true));
    app.state.discord_user = Some("7".into());
    let fill = |app: &mut Application, who: &str| {
        let lounge = app
            .state
            .rooms
            .iter_mut()
            .map(Arc::make_mut)
            .find(|room| room.id == LOUNGE)
            .unwrap();
        lounge.voice_limit = 1;
        lounge.people = vec![chat::VoicePerson {
            id: who.into(),
            ..Default::default()
        }];
    };
    fill(&mut app, "8");
    assert!(app.state.voice_full(LOUNGE));
    fill(&mut app, "7");
    assert!(!app.state.voice_full(LOUNGE));
    let joined = app.rejoin_voice_at(LOUNGE.into(), 1_000_000);
    assert_eq!(joins(&joined), [LOUNGE]);
}

#[test]
fn follow_joins_the_channel_the_person_goes_to_once() {
    let mut app = discord_lounge();
    assert!(
        joins(&app.dispatch(Action::FollowVoice(Some("bob".into())))).is_empty(),
        "not in voice"
    );
    let lounge = app
        .state
        .rooms
        .iter_mut()
        .map(Arc::make_mut)
        .find(|room| room.id == "lounge");
    lounge.unwrap().people = vec![chat::VoicePerson {
        id: "bob".into(),
        name: "Bob".into(),
        ..Default::default()
    }];
    // As the lists show him there.
    assert_eq!(joins(&app.follow_into_voice()), ["lounge"]);
    // Left by hand: stays left until Bob moves.
    assert!(joins(&app.follow_into_voice()).is_empty());
    app.dispatch(Action::FollowVoice(None));
    assert!(app.state.following.is_none());
    assert!(joins(&app.follow_into_voice()).is_empty(), "stopped");
}

/// While Discord hasn't said who is in voice, an empty channel is neither
/// one the person followed left nor one with a spot.
#[cfg(feature = "discord")]
#[test]
fn a_reconnection_neither_follows_again_nor_frees_a_spot() {
    let mut app = discord_lounge();
    let show = |app: &mut Application, known: bool| {
        let lounge = app
            .state
            .rooms
            .iter_mut()
            .map(Arc::make_mut)
            .find(|room| room.id == "lounge")
            .unwrap();
        lounge.voice_limit = 1;
        lounge.people = known
            .then(|| chat::VoicePerson {
                id: "bob".into(),
                name: "Bob".into(),
                ..Default::default()
            })
            .into_iter()
            .collect();
        app.discord = Some(Arc::new(backcord_discord::service::Snapshot {
            voice_unknown: !known,
            ..Default::default()
        }));
    };
    show(&mut app, true);
    // Joined with him once, then left by hand.
    app.state.following = Some("bob".into());
    app.follow_seen = Some("lounge".into());
    app.state.spot_wait = Some(SpotWait {
        room: "lounge".into(),
        join: true,
    });
    for known in [true, false, true] {
        show(&mut app, known);
        assert!(app.follow_into_voice().is_empty());
        assert_eq!(app.follow_seen.as_deref(), Some("lounge"));
        assert!(app.watch_spot().is_empty());
        assert!(app.state.spot_wait.is_some(), "still waiting");
    }
}

/// `connected()`, with its DM a Discord group DM and Discord online.
fn discord_group() -> Application {
    let mut app = connected();
    let group = app
        .state
        .rooms
        .iter_mut()
        .map(Arc::make_mut)
        .find(|room| room.id == "dm")
        .unwrap();
    group.network = Network::Discord;
    group.person = None;
    app.state.discord_online = true;
    app
}

/// Someone is in the call of the room `id`.
fn call_in(app: &mut Application, id: &str) {
    let room = app
        .state
        .rooms
        .iter_mut()
        .map(Arc::make_mut)
        .find(|room| room.id == id)
        .unwrap();
    room.people = vec![chat::VoicePerson {
        id: "bob".into(),
        name: "Bob".into(),
        ..Default::default()
    }];
}

fn groups_left(effects: &[Effect]) -> Vec<(&str, bool)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Backend(Command::Discord(DiscordCommand::LeaveGroup { room, silent })) => {
                Some((room.as_str(), *silent))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn anti_group_call_leaves_a_group_with_a_call_once_silently() {
    let mut app = discord_group();
    assert!(
        groups_left(&app.dispatch(Action::AntiGroupCall(true))).is_empty(),
        "no call"
    );
    call_in(&mut app, "dm");
    assert_eq!(groups_left(&app.leave_group_calls()), [("dm", true)]);
    assert!(groups_left(&app.leave_group_calls()).is_empty(), "once");
}

#[test]
fn anti_group_call_is_off_by_default_and_spares_one_to_one_dms() {
    let mut app = discord_group();
    call_in(&mut app, "dm");
    assert!(groups_left(&app.leave_group_calls()).is_empty(), "off");
    let dm = app
        .state
        .rooms
        .iter_mut()
        .map(Arc::make_mut)
        .find(|room| room.id == "dm")
        .unwrap();
    dm.person = Some("bob".into());
    assert!(groups_left(&app.dispatch(Action::AntiGroupCall(true))).is_empty());
}

#[test]
fn anti_group_call_leaves_the_call_this_account_is_in_first() {
    let mut app = discord_group();
    app.apply(call(Phase::Connected, "dm", vec![]));
    call_in(&mut app, "dm");
    let effects = app.dispatch(Action::AntiGroupCall(true));
    let left_call = effects.iter().position(|effect| {
        matches!(
            effect,
            Effect::Backend(Command::Voice(voice::Command::Leave))
        )
    });
    let left_group = effects.iter().position(|effect| {
        matches!(
            effect,
            Effect::Backend(Command::Discord(DiscordCommand::LeaveGroup { .. }))
        )
    });
    assert!(left_call.is_some() && left_call < left_group);
}

#[test]
fn a_call_asks_each_new_persons_profile_once_for_their_tiles_colours() {
    let asked = |effects: &[Effect]| -> Vec<Vec<String>> {
        effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Backend(Command::Discord(DiscordCommand::CallProfiles {
                    users, ..
                })) => Some(users.clone()),
                _ => None,
            })
            .collect()
    };
    let mut app = connected();
    let room = "discord:10:21";
    let effects = app.apply(call(
        Phase::Connected,
        room,
        vec![in_call("1", true, false), in_call("2", false, false)],
    ));
    assert_eq!(asked(&effects), vec![vec!["1".to_owned(), "2".to_owned()]]);
    // Someone joining is asked for alone; those known aren't again.
    let effects = app.apply(call(
        Phase::Connected,
        room,
        vec![
            in_call("1", true, false),
            in_call("2", false, false),
            in_call("3", false, false),
        ],
    ));
    assert_eq!(asked(&effects), vec![vec!["3".to_owned()]]);
    let effects = app.apply(call(
        Phase::Connected,
        room,
        vec![in_call("3", false, false)],
    ));
    assert!(asked(&effects).is_empty());
    // What comes back colours their tiles: a theme's two, else its own one.
    app.apply(Event::ProfileColours {
        user: "2".into(),
        theme: Some([0x11, 0x22]),
        accent: Some(0x33),
    });
    app.apply(Event::ProfileColours {
        user: "3".into(),
        theme: None,
        accent: Some(0x44),
    });
    assert_eq!(app.state.profile_themes.get("2"), Some(&[0x11, 0x22]));
    assert_eq!(app.state.profile_accents.get("2"), None);
    assert_eq!(app.state.profile_accents.get("3"), Some(&0x44));
    // A DM's call asks too.
    let mut app = connected();
    let effects = app.apply(call(
        Phase::Connected,
        "discord:@me:30",
        vec![in_call("4", false, false)],
    ));
    assert_eq!(asked(&effects), vec![vec!["4".to_owned()]]);
}

/// A new avatar of this account's comes as an event for each of its servers:
/// each asked for its profile again at once.
#[test]
fn someone_changing_over_and_over_in_a_call_is_asked_for_once_in_a_while() {
    use std::time::{Duration, Instant};
    let asks = |effects: &[Effect]| {
        effects
            .iter()
            .filter(|effect| {
                matches!(
                    effect,
                    Effect::Backend(Command::Discord(DiscordCommand::CallProfiles { .. }))
                )
            })
            .count()
    };
    let mut app = connected();
    let joined = app.apply(call(
        Phase::Connected,
        "discord:10:21",
        vec![in_call("1", true, false)],
    ));
    assert_eq!(asks(&joined), 1);
    let changed = || Event::ProfileChanged { user: "1".into() };
    for _ in 0..5 {
        assert_eq!(asks(&app.apply(changed())), 0, "asked just now");
    }
    // The change still waits: whatever comes next once it's been a while
    // asks, and only once.
    let long_ago = Instant::now().checked_sub(Duration::from_secs(20)).unwrap();
    app.state.call_profiles_asked.get_mut("1").unwrap().0 = long_ago;
    let stranger = || Event::ProfileChanged { user: "8".into() };
    assert_eq!(asks(&app.apply(stranger())), 1);
    app.state.call_profiles_asked.get_mut("1").unwrap().0 = long_ago;
    assert_eq!(asks(&app.apply(stranger())), 0, "nothing changed since");
}

/// A video call refused for a full channel doesn't turn the camera on at
/// a later join of it.
#[test]
fn a_video_call_refused_as_full_forgets_the_camera() {
    let mut app = connected();
    app.state.discord_online = true;
    let id = "discord:10:11";
    let mut room = preview_room(id, "Lounge", false, 3);
    room.network = Network::Discord;
    room.voice = true;
    room.voice_limit = 1;
    room.people = vec![chat::VoicePerson {
        id: "2".into(),
        ..Default::default()
    }];
    app.state.rooms.push(Arc::new(room));
    Arc::make_mut(&mut app.state.servers[0])
        .channels
        .push(id.into());
    assert!(app.dispatch(Action::StartVideoCall(id.into())).is_empty());
    assert_eq!(app.state.full_voice.as_deref(), Some(id));
    assert!(app.state.pending_camera.is_none());
}

#[test]
fn a_full_voice_channel_is_waited_on_and_told_of_or_joined_when_a_spot_frees_up() {
    let mut app = connected();
    app.state.discord_online = true;
    let id = "discord:10:11";
    let mut room = preview_room(id, "Lounge", false, 3);
    room.network = Network::Discord;
    room.voice = true;
    room.voice_limit = 1;
    room.people = vec![chat::VoicePerson {
        id: "2".into(),
        ..Default::default()
    }];
    app.state.rooms.push(Arc::new(room));
    Arc::make_mut(&mut app.state.servers[0])
        .channels
        .push(id.into());
    let set_people = |app: &mut Application, people: usize| {
        let room = app.state.rooms.iter_mut().find(|room| room.id == id);
        let room = Arc::make_mut(room.unwrap());
        room.people = (0..people)
            .map(|at| chat::VoicePerson {
                id: at.to_string(),
                ..Default::default()
            })
            .collect();
    };
    let choices = |app: &Application| app.state.menu_choices(id);
    // Joining it is refused, and the notice remembers which one, to offer
    // waiting.
    assert!(app.dispatch(Action::RequestJoinVoice(id.into())).is_empty());
    assert_eq!(app.state.notice.as_deref(), Some(FULL_VOICE_NOTICE));
    assert_eq!(app.state.full_voice.as_deref(), Some(id));
    assert!(choices(&app).contains(&MenuChoice::NotifyWhenFree));
    assert!(choices(&app).contains(&MenuChoice::JoinWhenFree));
    app.dispatch(Action::WaitForSpot(Some(SpotWait {
        room: id.into(),
        join: false,
    })));
    assert_eq!(app.state.notice, None, "waiting takes the notice's place");
    assert_eq!(app.state.full_voice, None);
    assert!(choices(&app).contains(&MenuChoice::StopWaitingForSpot));
    assert!(!choices(&app).contains(&MenuChoice::NotifyWhenFree));
    assert!(app.watch_spot().is_empty(), "still full");
    // A spot frees up: a notification, once.
    set_people(&mut app, 0);
    let effects = app.watch_spot();
    assert!(matches!(
        effects.as_slice(),
        [Effect::Notify(alert)] if alert.room == id
            && alert.notice == Some(chat::OwnNotice::Spot)
            && alert.body == "Lounge"
    ));
    assert_eq!(app.state.spot_wait, None);
    assert!(app.watch_spot().is_empty(), "once");
    // Not full, it offers no waiting.
    assert!(!choices(&app).contains(&MenuChoice::NotifyWhenFree));
    assert!(
        app.dispatch(Action::WaitForSpot(Some(SpotWait {
            room: id.into(),
            join: true,
        })))
        .is_empty()
    );
    assert_eq!(app.state.spot_wait, None, "nothing to wait for");
    // Join as soon as there is room joins then.
    set_people(&mut app, 1);
    app.dispatch(Action::WaitForSpot(Some(SpotWait {
        room: id.into(),
        join: true,
    })));
    set_people(&mut app, 0);
    let effects = app.watch_spot();
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::Notify(_)))
    );
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Voice(voice::Command::Join(room))) if room == id
    )));
    // Stopping waiting, or the channel going, forgets it.
    set_people(&mut app, 1);
    app.state.voice = Default::default();
    app.dispatch(Action::WaitForSpot(Some(SpotWait {
        room: id.into(),
        join: false,
    })));
    assert!(app.state.spot_wait.is_some());
    app.dispatch(Action::WaitForSpot(None));
    assert_eq!(app.state.spot_wait, None);
    app.dispatch(Action::WaitForSpot(Some(SpotWait {
        room: id.into(),
        join: false,
    })));
    app.state.rooms.retain(|room| room.id != id);
    assert!(app.watch_spot().is_empty());
    assert_eq!(app.state.spot_wait, None);
}
