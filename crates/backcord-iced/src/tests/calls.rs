//! The call: joining and coming back to it, its keybinds, the details of its
//! connection, stages, the card it shares with the account, the corner's
//! picture, the overlay and the call's time.

use backcord_core::{
    application::{Action, Navigation, StageInput},
    voice,
};
use iced::{Point, Rectangle, Size};

use super::{change, interact, last, preview, shows};
use crate::{
    app::App,
    call::{Event, Popup},
};

/// In the preview's call in Lounge, its channel open: a click on it joins,
/// as Discord's does, and a second shows it.
pub(super) fn in_call() -> (App, tempfile::TempDir, String) {
    let (mut app, folder) = preview();
    let room = "lounge".to_owned();
    app.client.dispatch(Action::SelectRoom(room.clone()));
    let _ = app.sync();
    assert!(app.client.state().voice.active(), "the preview joins");
    assert_ne!(app.client.state().selected.as_deref(), Some("lounge"));
    app.client.dispatch(Action::SelectRoom(room.clone()));
    let _ = app.sync();
    (app, folder, room)
}

/// [`in_call`] out of the preview, signed in: what the call is told goes to
/// the backend, which the preview has none of.
pub(super) fn in_real_call() -> (App, tempfile::TempDir) {
    let (mut app, folder, _) = in_call();
    leave_preview(&mut app);
    (app, folder)
}

/// Out of the preview, signed in, its rooms and its call kept.
pub(super) fn leave_preview(app: &mut App) {
    change(app, |state| {
        state.preview = false;
        state.account = Some("1".into());
    });
}

/// Navigate to Current Call shows the call from another channel, as the
/// window's Ctrl+Shift+Alt+V does; out of a call it does nothing.
#[test]
fn navigate_to_current_call_shows_the_call() {
    use crate::keybinds::Told;
    use backcord_core::keybinds::Action as Bind;
    let (mut app, _folder, room) = in_call();
    app.client.dispatch(Action::SelectRoom("general".into()));
    let _ = app.sync();
    assert_ne!(app.client.state().selected.as_deref(), Some(room.as_str()));
    let count = app.keybinds.count;
    let _ = app.update(crate::app::Message::Keybinds(
        count,
        Told::Toggled(Bind::NavigateToCall),
    ));
    assert_eq!(app.client.state().selected.as_deref(), Some(room.as_str()));
}

/// The voice and video keybinds act on the call this account is in, as
/// Discord's: the camera, the soundboard (held, or pressed again), the
/// voice channel's chat, Go Live's window and leaving; out of a call they
/// do nothing.
#[test]
fn the_call_keybinds_act_on_the_call_and_do_nothing_out_of_one() {
    use crate::keybinds::Told;
    use backcord_core::keybinds::Action as Bind;
    let (mut app, _folder, room) = in_call();
    let told = |app: &mut App, told: Told| {
        let count = app.keybinds.count;
        let _ = app.update(crate::app::Message::Keybinds(count, told));
    };
    told(&mut app, Told::Toggled(Bind::Soundboard));
    assert_eq!(app.call.popup, Some(Popup::Soundboard));
    told(&mut app, Told::Toggled(Bind::Soundboard));
    assert_eq!(app.call.popup, None, "pressed again, it closes");
    told(&mut app, Told::Toggled(Bind::SoundboardHold));
    assert_eq!(app.call.popup, Some(Popup::Soundboard));
    told(&mut app, Told::Released(Bind::SoundboardHold));
    assert_eq!(app.call.popup, None, "let go, it closes");
    let camera = app.client.state().voice.camera_phase;
    told(&mut app, Told::Toggled(Bind::ToggleCamera));
    assert!(app.call.camera_preview.is_some(), "it asks first");
    let _ = crate::call::update(
        &mut app,
        Event::CameraPreview(crate::call::camera_preview::Event::Confirm),
    );
    assert_ne!(app.client.state().voice.camera_phase, camera);
    told(&mut app, Told::Toggled(Bind::ToggleCamera));
    assert!(app.call.camera_preview.is_none(), "turning it off doesn't");
    // A preview voice room has no chat; a Discord voice channel's has.
    let lounge = app
        .client
        .app
        .state
        .rooms
        .iter_mut()
        .find(|found| found.id == room);
    std::sync::Arc::make_mut(lounge.unwrap()).network = backcord_core::network::Network::Discord;
    let chat = app.client.state().voice_chat;
    told(&mut app, Told::Toggled(Bind::ToggleVoiceChannelChat));
    assert_eq!(app.client.state().selected.as_deref(), Some(room.as_str()));
    assert_ne!(app.client.state().voice_chat, chat);
    told(&mut app, Told::Toggled(Bind::ToggleVoiceChannelChat));
    assert_eq!(app.client.state().voice_chat, chat);
    // Nothing shared yet: Go Live's window is listed to open.
    told(&mut app, Told::Toggled(Bind::ToggleGoLive));
    assert!(app.call.share_listing.is_some());
    told(&mut app, Told::Toggled(Bind::DisconnectVoice));
    assert!(!app.client.state().voice.active(), "it left");
    told(&mut app, Told::Toggled(Bind::Soundboard));
    assert_eq!(app.call.popup, None, "out of a call, nothing");
}

/// Discord's client keeps the user's own mute apart from deafening: a
/// call joined deafened undeafens to the microphone its other preference
/// asks for, and deafening in a call leaves the mute as it was.
#[test]
fn undeafening_leaves_the_mute_as_it_was() {
    let call = |app: &App| {
        let voice = &app.client.state().voice;
        (voice.muted, voice.deafened)
    };
    let deafen = |app: &mut App| {
        let _ = app.update(crate::app::Message::Account(crate::account::Event::Deafen));
        let _ = app.sync();
    };
    for unmute in [true, false] {
        let (mut app, _folder) = preview();
        app.layout.deafen_on_join = true;
        app.layout.unmute_on_join = Some(unmute);
        app.client
            .dispatch(Action::Voice(voice::Command::Join("lounge".into())));
        // Once for the join, which deafens, and once for the deafening.
        let _ = app.sync();
        let _ = app.sync();
        assert_eq!(call(&app), (true, true), "joined deafened, and so muted");
        deafen(&mut app);
        assert_eq!(call(&app), (!unmute, false));
        deafen(&mut app);
        assert_eq!(call(&app), (true, true));
        deafen(&mut app);
        assert_eq!(call(&app), (!unmute, false), "and so each time");
    }
}

#[test]
fn clicking_the_docks_channel_line_opens_the_call() {
    let (mut app, _folder, room) = in_call();
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    let _ = app.sync();
    assert_ne!(app.client.state().selected.as_deref(), Some(room.as_str()));
    assert!(shows(&app, "Preview voice"));
    interact(&mut app, |ui| {
        let line = super::starting(ui, "Lounge").expect("the dock's line");
        ui.point_at(line);
        ui.simulate(iced_test::simulator::click());
    });
    assert_eq!(app.client.state().selected.as_deref(), Some(room.as_str()));
}

#[test]
fn a_voice_channel_this_account_isnt_in_offers_to_join() {
    let (mut app, _folder, _) = in_call();
    let _ = crate::call::update(&mut app, Event::Leave);
    let _ = app.sync();
    assert!(!app.client.state().voice.active());
    assert!(shows(&app, "Join voice"));
    let description = crate::call::stage::voice_description(&app);
    assert!(description.contains("Join and hang out."), "{description}");
    assert!(shows(&app, &description));
}

/// A channel offered to join shows who is in it, counting those whose faces
/// don't fit, and says when it's full.
#[test]
fn a_voice_channels_join_shows_who_is_there_and_when_its_full() {
    let (mut app, _folder, room) = in_call();
    let _ = crate::call::update(&mut app, Event::Leave);
    let fill = |app: &mut App, count: usize| {
        change(app, |state| {
            let lounge = state.rooms.iter_mut().find(|found| found.id == room);
            let lounge = std::sync::Arc::make_mut(lounge.expect("the Lounge"));
            lounge.voice_limit = 20;
            lounge.people = (0..count)
                .map(|at| backcord_core::chat::VoicePerson {
                    id: at.to_string(),
                    name: format!("Person {at}"),
                    ..Default::default()
                })
                .collect();
        });
    };
    fill(&mut app, 3);
    assert!(shows(&app, "Join voice"));
    assert!(!shows(&app, "This voice channel is full."));
    fill(&mut app, 20);
    assert!(shows(&app, "+13"), "seven faces, and the others counted");
    assert!(shows(&app, "This voice channel is full."));
}

/// A DM's call ringing while Settings covers the window shows over it, also
/// the open DM's, whose own panel is under it; it's answered with the
/// camera too.
#[test]
fn a_call_ringing_shows_over_settings() {
    use crate::app::Message;
    let (mut app, _folder) = preview();
    app.client.dispatch(Action::Open("riley".into()));
    let _ = app.sync();
    change(&mut app, |state| {
        let riley = state.rooms.iter_mut().find(|room| room.id == "riley");
        let riley = std::sync::Arc::make_mut(riley.expect("Riley's DM"));
        riley.capabilities.dm_calls = true;
        riley.incoming = true;
    });
    assert!(crate::call::dm::incoming_view(&app).is_none(), "its panel");
    assert!(shows(&app, "Accept"));
    let _ = app.update(Message::Settings(crate::settings::Event::Open(
        crate::settings::Section::Appearance,
    )));
    assert!(crate::call::dm::incoming_view(&app).is_some());
    for label in ["Incoming call", "Decline", "Accept", "Video"] {
        assert!(shows(&app, label), "{label}");
    }
    // Offline it can't be answered, nor known to ring still.
    change(&mut app, |state| {
        state.preview = false;
        state.discord_online = false;
    });
    assert!(crate::call::ringing(app.client.state()).next().is_none());
}

/// While the call's connection comes back, the line over its stage says so
/// and its people stay, rather than say this account is alone.
#[test]
fn a_call_coming_back_says_so_over_its_stage() {
    let (mut app, _folder, _) = in_call();
    change(&mut app, |state| {
        state.voice.participants.truncate(1);
        state.voice.phase = voice::Phase::Reconnecting;
    });
    let line = crate::call::stage::voice_description(&app);
    assert_eq!(line, "Reconnecting voice...");
    assert!(shows(&app, &line));
    change(&mut app, |state| {
        state.voice.phase = voice::Phase::Connected;
    });
    assert!(crate::call::stage::voice_description(&app).starts_with("You're here alone."));
}

/// The call's details are at most `width` wide and inside the window, and
/// every text in them inside them: none spills past their edge, however
/// long.
fn assert_texts_inside(app: &App, width: f32) {
    use iced_test::{Simulator, selector::Candidate};
    let window = Rectangle::with_size(app.shell.frame);
    let mut ui = Simulator::with_size(iced::Settings::default(), window.size(), app.view());
    let (debug, popout) = (
        iced::widget::Id::new(crate::call::details::DEBUG_CARD),
        iced::widget::Id::new(crate::call::details::LINK_CARD),
    );
    let mut card = None;
    let mut texts: Vec<(String, Rectangle)> = Vec::new();
    let _ = ui.find(|candidate: Candidate<'_>| {
        match candidate {
            Candidate::Container {
                id: Some(id),
                bounds,
                ..
            } if *id == debug || *id == popout => card = Some(bounds),
            Candidate::Text {
                content, bounds, ..
            } if card.is_some() => texts.push((content.to_owned(), bounds)),
            _ => {}
        }
        None::<()>
    });
    let card = card.expect("the call's details");
    assert!(
        card.width <= width + 0.5,
        "{} wide, at most {width}",
        card.width
    );
    assert!(
        card.x >= window.x && card.x + card.width <= window.width + 0.5,
        "{card:?} in {window:?}"
    );
    let inside = |bounds: &Rectangle| {
        bounds.x >= card.x - 0.5 && bounds.x + bounds.width <= card.x + card.width + 0.5
    };
    // The card's own texts come after it, and lie where it does.
    let mine: Vec<_> = texts
        .iter()
        .filter(|(_, bounds)| bounds.y >= card.y && bounds.y < card.y + card.height)
        .filter(|(_, bounds)| bounds.x < card.x + card.width && bounds.x + bounds.width > card.x)
        .collect();
    assert!(!mine.is_empty(), "texts in the card");
    for (content, bounds) in mine {
        assert!(
            inside(bounds),
            "{content:?} at {bounds:?} spills out of {card:?}"
        );
    }
}

#[test]
fn the_signal_opens_the_connections_details_with_their_tabs() {
    use crate::call::{DebugTab, LinkEvent, LinkTab};
    let (mut app, _folder, _) = in_call();
    assert!(
        !crate::call::details::link_measured(app.ctx()),
        "the preview doesn't measure"
    );
    let stats = voice::LinkStats {
        pings: vec![40, 80],
        loss: Some(1.5),
        privacy_code: Some("123456789012345678901234567890".into()),
        peers: vec![voice::PeerCode {
            user: "8".into(),
            key: "k1".into(),
            code: Some("111112222233333444445555566666777778888899999".into()),
        }],
        stream: Some(voice::StreamStats {
            engine: "h264_nvenc".into(),
            codec: "H264".into(),
            width: 1920,
            height: 1080,
            fps: 60,
            target_kbps: 4000,
            sent_kbps: 3812,
            keyframe_requests: 2,
            resent: 5,
            pacing: Some(voice::Pacing {
                target_kbps: 4000,
                sending_kbps: Some(3900),
                received_kbps: Some(3700),
                estimate_kbps: Some(6000),
                lost: Some(3),
                round_trip_ms: Some(48),
                lowest_ms: Some(40),
                ..Default::default()
            }),
            privacy_code: Some("999998888877777666665555544444".into()),
            ..Default::default()
        }),
        incoming: vec![voice::IncomingVideo {
            user: "8".into(),
            stream: false,
            width: 1280,
            height: 720,
            fps: 30,
            kbps: 2100,
            decoded: Some(voice::Decoded {
                decoder: "FFmpeg H264".into(),
                shown_fps: 24,
                errors: 1,
                freezes: 2,
                freeze_ms: 650,
            }),
            inbound: Some(backcord_core::backcord_discord::inbound::InboundStats {
                codec: "H264".into(),
                packets: 990,
                lost: 10,
                jitter_ms: 4,
                gap_ms: 180,
                nacks: 3,
                nacked: 12,
                ..Default::default()
            }),
        }],
        server: Some("c-mxp06-1a2b3c4d.discord.media:443".into()),
        sent_kbps: Some(4200),
        received_kbps: Some(2300),
        camera: Some(voice::Pacing {
            target_kbps: 900,
            sending_kbps: Some(850),
            ..voice::Pacing::default()
        }),
        speakers: vec![voice::SpeakerAudio {
            user: "8".into(),
            received: 998,
            lost: 2,
            late: 1,
            duplicates: 0,
            cushion_ms: 60,
            concealed: 7,
            recovered: 2,
            kbps: 40,
            bytes: 120_000,
            buffered_ms: 40,
            rebuffers: 3,
            level: Some(-24),
        }],
        sections: vec![
            voice::Section {
                title: "Transport",
                place: voice::Place::Overview,
                lines: vec![
                    ("Protocol:", "UDP".into()),
                    ("Transport encryption:", "aead_aes256_gcm_rtpsize".into()),
                    ("Audio SSRC:", "424242".into()),
                ],
            },
            voice::Section {
                title: "Failures",
                place: voice::Place::Overview,
                lines: vec![("Send errors:", "0".into())],
            },
            voice::Section {
                title: "Audio out",
                place: voice::Place::AudioOut,
                lines: vec![("Encoder bitrate:", "128 kbit/s".into())],
            },
            voice::Section {
                title: "Video out",
                place: voice::Place::VideoOut,
                lines: vec![
                    ("Keyframes sent:", "17".into()),
                    ("NACKs received:", "5".into()),
                ],
            },
            voice::Section {
                title: "End-to-end encryption",
                place: voice::Place::Encryption,
                lines: vec![("Epoch:", "4".into()), ("People in the group:", "3".into())],
            },
        ],
        timings: vec![
            voice::Timing {
                name: "receive packet".into(),
                count: 2_000,
                total_us: 400_000,
                max_us: 12_000,
                slow: 1,
                ..voice::Timing::default()
            },
            voice::Timing {
                name: "20 ms audio tick".into(),
                timer: true,
                count: 500,
                total_us: 200_000,
                max_us: 3_000,
                slow: 0,
                ..voice::Timing::default()
            },
            voice::Timing {
                name: "camera: encode".into(),
                count: 300,
                total_us: 1_500_000,
                max_us: 9_000,
                ..voice::Timing::default()
            },
            voice::Timing {
                name: "camera: picture to sent".into(),
                count: 300,
                total_us: 3_000_000,
                max_us: 25_000,
                p50_us: Some(9_000),
                p95_us: Some(20_000),
                ..voice::Timing::default()
            },
        ],
    };
    app.client.app.state.voice.link = Some(voice::Link::new(move || stats.clone()));
    let _ = app.sync();
    assert!(crate::call::details::link_measured(app.ctx()));
    // The pointer on the signal reads the ping for its tooltip.
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Pointed(true)));
    assert!(app.call.details.stats.is_some());
    let _ = crate::call::update(&mut app, Event::Open(Popup::Link));
    for words in [
        "Average ping:",
        "60 ms",
        "Last ping:",
        "Voice server:",
        "Milan (c-mxp06-1a2b3c4d)",
        "80 ms",
        "1.5%",
        "100 ms",
        "50 ms",
        "Connection",
        "Stream",
        "Debug",
        "Secure connection",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    // What only the debug panel shows.
    let debugging = [
        "Total sent:",
        "Bandwidth",
        "Audio",
        "Incoming",
        "Trace route",
        "Copy stats",
        "Overview",
    ];
    for words in debugging {
        assert!(!shows(&app, words), "{words} behind Debug");
    }
    assert!(!shows(&app, "Privacy"), "alone, no code to compare");
    // Someone else joins to compare it with.
    let voice = &mut app.client.app.state.voice;
    let mut other = voice.participants[0].clone();
    other.id = "other".into();
    voice.participants.push(other);
    let _ = app.sync();
    interact(&mut app, |ui| {
        ui.click("Privacy").expect("the privacy tab");
    });
    assert_eq!(app.call.details.tab, LinkTab::Privacy);
    assert!(shows(&app, "Voice Privacy Code"));
    assert!(shows(&app, "67890"));
    // The shared screen's, which its viewers see too.
    assert!(shows(&app, "Stream Privacy Code"));
    assert!(shows(&app, "Your screen"));
    assert!(shows(&app, "88888"));
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Copy));
    assert!(shows(&app, "Copied"));
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::CopiedDone));
    assert!(shows(&app, "Copy"));
    // Each other person's code, to verify them by, remembered with their
    // key; a key changed since says so. Under the stream's codes, a scroll
    // down; without a stream, at once.
    if let Some(stream) = app
        .call
        .details
        .stats
        .as_mut()
        .and_then(|stats| stats.stream.as_mut())
    {
        stream.privacy_code = None;
    }
    assert!(shows(&app, "Verify People"));
    assert!(shows(
        &app,
        "11111 22222 33333 44444 55555 66666 77777 88888 99999"
    ));
    interact(&mut app, |ui| {
        ui.click("Mark as Verified").expect("Mark as Verified");
    });
    assert_eq!(
        app.layout.dave_verified.get("8").map(String::as_str),
        Some("k1")
    );
    assert!(shows(&app, "Verified"));
    assert!(shows(&app, "Unverify"));
    app.layout.dave_verified.insert("8".into(), "k0".into());
    assert!(shows(&app, "Key changed"));
    assert!(shows(&app, "Mark as Verified"));
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Tab(LinkTab::Stream)));
    for words in [
        "NVENC on the GPU",
        "H264",
        "1920×1080 at 60 fps",
        "3.8 Mbit/s",
        "4.0 Mbit/s",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    assert_texts_inside(&app, crate::call::details::WIDTH);
    // The Debug button opens the debug panel in the popout's place.
    interact(&mut app, |ui| {
        ui.click("Debug").expect("the debug button");
    });
    assert!(app.call.details.debug);
    for words in debugging {
        assert!(shows(&app, words), "{words} in the debug panel");
    }
    for words in [
        "Total received:",
        "4.2 Mbit/s",
        "2.3 Mbit/s",
        "c-mxp06-1a2b3c4d.discord.media:443",
        "Region:",
        "Milan",
        "Encryption:",
        "Back",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    assert!(!shows(&app, "Average ping:") || shows(&app, "Overview"));
    assert_texts_inside(&app, crate::call::details::DEBUG_WIDTH);
    let _ = crate::call::update(
        &mut app,
        Event::Link(LinkEvent::DebugTab(DebugTab::Bandwidth)),
    );
    for words in [
        "Camera",
        "Encoder target:",
        "900 kbit/s",
        "Sent, with resends:",
        "850 kbit/s",
        "Encoder output:",
        "Server estimate (REMB):",
        "6.0 Mbit/s",
        "Loss in the last report:",
        "1.2%",
        "Lowest round trip:",
        "40 ms",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    assert_texts_inside(&app, crate::call::details::DEBUG_WIDTH);
    // The camera's stages, found by the search.
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Filter("stages".into())));
    for words in [
        "Camera stages",
        "encode",
        "300 · 5.0 ms · 9.0 ms · 0 slow",
        "picture to sent",
        "300 · 10.0 ms · 25.0 ms · 0 slow · p50 9.0 ms · p95 20.0 ms",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    assert!(!shows(&app, "Encoder target:"), "the rest filtered out");
    // A step of the video's, not a Stage channel.
    assert!(shows(&app, "Stage"));
    {
        let _italian = backcord_iced_kit::i18n::italian_here();
        assert!(shows(&app, "Fase"));
    }
    assert_texts_inside(&app, crate::call::details::DEBUG_WIDTH);
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Filter(String::new())));
    // The microphone measured lately shows its level.
    backcord_core::backcord_discord::level::MICROPHONE_IN.note((-30.0, -20.0));
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::DebugTab(DebugTab::Audio)));
    for words in [
        "Input level:",
        "-30.0 dBFS (peak -20.0)",
        "dBFS",
        "-24 dBFS",
        "Person",
        "Recv.",
        "998",
        "2 (0.2%)",
        "60 ms",
        "40 kbit/s",
        "120.0 kB",
        "Rebuf.",
        "Audio out",
        "Encoder bitrate:",
        "128 kbit/s",
        "Audio devices",
        "Noise suppression:",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    assert_texts_inside(&app, crate::call::details::DEBUG_WIDTH);
    let _ = crate::call::update(
        &mut app,
        Event::Link(LinkEvent::DebugTab(DebugTab::Encryption)),
    );
    for words in [
        "End-to-end encryption",
        "Epoch:",
        "4",
        "People in the group:",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    assert_texts_inside(&app, crate::call::details::DEBUG_WIDTH);
    // Each video coming in, all that's measured of it.
    let _ = crate::call::update(
        &mut app,
        Event::Link(LinkEvent::DebugTab(DebugTab::Incoming)),
    );
    for words in [
        "Codec:",
        "H264",
        "Decoder:",
        "FFmpeg H264 on the CPU",
        "Shown:",
        "24 fps",
        "Freezes:",
        "2 (650 ms)",
        "Decode errors:",
        "Packets lost:",
        "10 (1.0%)",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    assert_texts_inside(&app, crate::call::details::DEBUG_WIDTH);
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Filter("nack".into())));
    assert!(shows(&app, "NACKs sent:") && shows(&app, "3 (12 packets)"));
    assert!(!shows(&app, "Freezes:") && !shows(&app, "Codec:"));
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Filter("jitter".into())));
    assert!(shows(&app, "Jitter:") && shows(&app, "4 ms"));
    assert!(!shows(&app, "NACKs sent:"));
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Filter(String::new())));
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::DebugTab(DebugTab::Engine)));
    for words in [
        "BACKCORD version:",
        "Tasks",
        "receive packet",
        "2000 · 0.2 ms · 12.0 ms · 1 slow",
        "Timers, how late",
        "20 ms audio tick",
        "500 · 0.4 ms · 3.0 ms · 0 slow",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    assert_texts_inside(&app, crate::call::details::DEBUG_WIDTH);
    // The search keeps the rows whose label holds it, whatever the case,
    // on every tab, and a section whole when its title does.
    let _ = crate::call::update(
        &mut app,
        Event::Link(LinkEvent::DebugTab(DebugTab::Overview)),
    );
    assert!(shows(&app, "Audio SSRC:") && shows(&app, "Voice server:"));
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Filter("ssrc".into())));
    assert!(shows(&app, "Audio SSRC:") && shows(&app, "424242"));
    for gone in [
        "Voice server:",
        "Protocol:",
        "Send errors:",
        "Average ping:",
    ] {
        assert!(!shows(&app, gone), "{gone} filtered out");
    }
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Filter("TRANSPORT".into())));
    assert!(shows(&app, "Protocol:") && shows(&app, "Audio SSRC:"));
    assert!(!shows(&app, "Send errors:"));
    let _ = crate::call::update(
        &mut app,
        Event::Link(LinkEvent::DebugTab(DebugTab::Bandwidth)),
    );
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Filter("nack".into())));
    assert!(shows(&app, "NACKs received:") && !shows(&app, "Keyframes sent:"));
    assert!(!shows(&app, "Encoder target:"));
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::DebugTab(DebugTab::Engine)));
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Filter("tick".into())));
    assert!(shows(&app, "20 ms audio tick") && !shows(&app, "receive packet"));
    assert_texts_inside(&app, crate::call::details::DEBUG_WIDTH);
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::DebugTab(DebugTab::Audio)));
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Filter("rebuf".into())));
    assert!(shows(&app, "998"), "the table holds a column searched");
    assert!(!shows(&app, "Encoder bitrate:"));
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Filter("zzz".into())));
    assert!(!shows(&app, "998") && !shows(&app, "Encoder bitrate:"));
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Filter(String::new())));
    assert!(shows(&app, "998") && shows(&app, "Encoder bitrate:"));
    let _ = crate::call::update(
        &mut app,
        Event::Link(LinkEvent::DebugTab(DebugTab::TraceRoute)),
    );
    for words in ["Trace route to c-mxp06-1a2b3c4d.discord.media", "Start"] {
        assert!(shows(&app, words), "{words}");
    }
    // A trace's progress shows as it comes, but not an earlier trace's.
    let mut hops = Vec::new();
    for number in 1..=30 {
        let mut hop = backcord_core::trace_route::Hop::new(
            number,
            Some(format!("2001:db8:85a3:8d3:1319:8a2e:370:{number}")),
        );
        hop.take(&[Some(3), None]);
        hop.pinged = true;
        hops.push(hop);
    }
    hops[0].address = Some("192.168.1.1".into());
    let traced = backcord_core::trace_route::Trace {
        host: "c-mxp06-1a2b3c4d.discord.media".into(),
        hops,
        done: true,
        ..Default::default()
    };
    app.call.details.traces = 2;
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Traced(1, traced.clone())));
    assert!(app.call.details.trace.is_none(), "an earlier trace's");
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Traced(2, traced)));
    for words in ["192.168.1.1", "50%", "Run again", "Copy report"] {
        assert!(shows(&app, words), "{words}");
    }
    // Thirty routers scroll inside the panel, which stays in the window.
    assert_texts_inside(&app, crate::call::details::DEBUG_WIDTH);
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::CopyStats));
    assert!(app.call.details.stats_copied);
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::CopiedDone));
    assert!(!app.call.details.stats_copied);
    // In a narrow window the panel narrows, its texts still inside it.
    let frame = app.shell.frame;
    app.shell.frame = Size::new(420.0, frame.height);
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::DebugTab(DebugTab::Audio)));
    assert_texts_inside(&app, 420.0 - 16.0);
    app.shell.frame = frame;
    // Back returns to the popout.
    interact(&mut app, |ui| {
        ui.click("Back").expect("the back button");
    });
    assert!(!app.call.details.debug);
    assert!(shows(&app, "Debug"));
    assert!(!shows(&app, "Copy stats"));
    // Closing the popout leaves the debug panel too.
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Debug(true)));
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Filter("ping".into())));
    let _ = crate::call::update(&mut app, Event::Close);
    assert!(!app.call.details.debug);
    assert!(
        app.call.details.filter.is_empty(),
        "the search goes with it"
    );
    let _ = crate::call::update(&mut app, Event::Open(Popup::Link));
    assert!(shows(&app, "Debug") && !shows(&app, "Copy stats"));
    // Closed with the pointer gone, nothing is copied out of the call.
    let _ = crate::call::update(&mut app, Event::Link(LinkEvent::Pointed(false)));
    let _ = crate::call::update(&mut app, Event::Close);
    assert!(app.call.details.stats.is_none());
    assert_eq!(app.call.details.tab, LinkTab::Connection);
}

#[test]
fn the_banners_show_over_a_voice_channels_call_too() {
    let (mut app, _folder, _) = in_call();
    super::change(&mut app, |state| {
        state.notice = Some("Discord asked BACKCORD to slow down.".into());
    });
    assert!(crate::call::stage::voice_selected(&app), "the call's view");
    assert!(shows(&app, "Discord asked BACKCORD to slow down."));
}

/// In a narrow window a banner's words wrap: the call's stage leaves it the
/// room it takes there, so the controls under it stay in the window.
#[test]
fn a_banner_whose_words_wrap_leaves_the_call_its_controls() {
    let words = "Discord asked BACKCORD to slow down, so what you just asked for waits \
                 a little: it goes on by itself in a moment, with nothing for you to do, \
                 and what you write meanwhile is sent in its turn.";
    let (mut app, _folder, _) = in_call();
    super::change(&mut app, |state| state.notice = Some(words.into()));
    let wide = crate::banners::height(app.ctx(), 4000.0);
    assert_eq!(wide, 34.0 + 42.0, "a line each, the preview's note first");
    let _ = app.update(crate::app::Message::Shell(crate::shell::Event::Resized(
        Size::new(900.0, 600.0),
    )));
    let stage = crate::call::stage::stage_size(&app);
    let narrow = crate::banners::height(app.ctx(), stage.width);
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    let found = ui.find(words).expect("the banner");
    let tall = found.visible_bounds().expect("in view").height;
    assert!(tall > 40.0, "it wraps: {tall}");
    // Its room above and under its words, and the preview's note.
    assert!(
        (narrow - (34.0 + tall + 12.0)).abs() < 1.0,
        "{narrow}, {tall}"
    );
}

/// Someone who speaks has only their ring drawn again in the game overlay.
#[test]
fn who_speaks_draws_only_their_ring_on_the_overlay() {
    use crate::widgets::parts::rehearsal::Rehearsal;

    let (mut app, _folder, _) = in_call();
    let light = voice::Light::from(false);
    let own = light.clone();
    super::change(&mut app, |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.local = false;
        bob.speaking = own;
        state.voice.participants.push(bob);
    });
    let mut window = Rehearsal::default();
    let drawn = window.draws(crate::overlay::view(&app), Size::new(300.0, 460.0), None);
    for on in [true, false] {
        voice::turn([(&light, on)]);
        let (new, _) = window.frame(drawn.now).expect("no whole frame");
        assert_eq!(new.len(), 1, "their ring");
    }
}

/// Only While Speaking, on the game overlay: who speaks is there, or their
/// name is, and goes with their light; who never spoke isn't built.
#[test]
fn the_overlay_shows_who_speaks_only_while_they_do() {
    use crate::overlay::Display;

    let (mut app, _folder, _) = in_call();
    let light = voice::Light::from(false);
    let own = light.clone();
    super::change(&mut app, |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.user = "Bob".into();
        bob.local = false;
        bob.muted = true;
        bob.speaking = own;
        state.voice.participants = [bob].into();
    });
    let size = Size::new(300.0, 460.0);
    let there = |app: &App| {
        let mut ui = super::Simulator::with_size(
            super::Settings::default(),
            size,
            crate::overlay::view(app),
        );
        ui.find("Bob").is_ok()
    };
    for (users, names, always) in [
        (Display::Always, Display::Always, true),
        (Display::OnlyWhileSpeaking, Display::Always, false),
        (Display::Always, Display::OnlyWhileSpeaking, false),
        (
            Display::OnlyWhileSpeaking,
            Display::OnlyWhileSpeaking,
            false,
        ),
    ] {
        app.layout.overlay.users = users;
        app.layout.overlay.names = names;
        assert_eq!(there(&app), always, "silent: {users:?}, {names:?}");
        voice::turn([(&light, true)]);
        assert!(there(&app), "speaking: {users:?}, {names:?}");
        voice::turn([(&light, false)]);
        assert_eq!(there(&app), always, "silent again: {users:?}, {names:?}");
    }
    app.layout.overlay.names = Display::Never;
    voice::turn([(&light, true)]);
    assert!(!there(&app));
}

#[test]
fn the_call_this_account_is_in_lists_it_first_under_its_channel() {
    let (mut app, _folder, room) = in_call();
    let person = |id: &str, name: &str| backcord_core::chat::VoicePerson {
        id: id.into(),
        name: name.into(),
        avatar: None,
        decoration: None,
        muted: false,
        deafened: false,
        server_muted: false,
        server_deafened: false,
        streaming: false,
        video: false,
        elsewhere: false,
        tag: None,
        style: None,
        color: None,
    };
    // Discord lists a channel's people by name; this account is among them.
    let you = app.client.state().voice.participants[0].person.clone();
    super::change(&mut app, |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.local = false;
        state.voice.participants.push(bob);
        let lounge = state
            .rooms
            .iter_mut()
            .find(|listed| listed.id == room)
            .expect("Lounge");
        std::sync::Arc::make_mut(lounge).people = vec![
            person("ann", "Ann Listed"),
            person("bob", "Bob Listed"),
            person(&you, "Zed Listed"),
        ];
    });
    let mut at = Vec::new();
    interact(&mut app, |ui| {
        for name in ["Zed Listed", "Ann Listed", "Bob Listed"] {
            at.push(last(ui, name).y);
        }
    });
    // This account first, then the call's others in its order, then
    // anyone the call hasn't got yet.
    assert!(at[0] < at[2] && at[2] < at[1], "{at:?}");
}

/// A Discord stage the call is on: its topic over the tiles, its speakers
/// as the tiles and its audience under them, a raised hand first, and for
/// its moderator Edit Topic, End Stage and Invite to Speak; invited to
/// speak, Accept and Decline.
#[test]
fn a_stage_shows_its_topic_speakers_and_audience() {
    use backcord_core::backcord_discord::ready::StageInstance;
    let (mut app, _folder) = super::server::discord_server(0, |server, _| {
        server.voice_channels[0].stage = true;
        server.owner_id = Some("1".into());
        server.stages = vec![StageInstance {
            id: "90".into(),
            channel: "14".into(),
            topic: "Town news".into(),
            event: None,
        }];
    });
    let room = "discord:10:14";
    app.client.dispatch(Action::Open(room.into()));
    let _ = app.sync();
    let person =
        |id: &str, name: &str, local: bool, audience: bool, hand: bool| voice::Participant {
            id: id.into(),
            user: name.into(),
            person: id.into(),
            local,
            muted: audience,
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
            audience,
            requested_to_speak: hand.then_some(1),
        };
    super::change(&mut app, |state| {
        state.voice.room = Some(room.into());
        state.voice.phase = voice::Phase::Connected;
        state.voice.participants = vec![
            person("1", "Alice", true, false, false),
            person("2", "Bob", false, true, false),
            person("3", "Carol", false, true, true),
        ];
    });
    assert!(crate::call::stage::voice_here(&app));
    assert!(shows(&app, "Town news"));
    assert!(shows(&app, "Live stage · 1 speaking"));
    assert!(shows(&app, "Edit Topic") && shows(&app, "End Stage"));
    assert!(shows(&app, "Move to Audience"), "her own, as a speaker");
    assert!(shows(&app, "AUDIENCE — 2"));
    // Under the pointer on each listener, and with the keys.
    assert!(!super::placed(&app, "Invite to Speak").is_empty());
    assert!(!shows(&app, "Invite to Speak"), "no button in every cell");
    // The tiles are the speakers': Alice alone.
    let (slots, ..) = crate::call::stage::stage(&app);
    assert_eq!(slots.len(), 1);

    // Its topic in a dialog, with no @everyone for one already live.
    interact(&mut app, |ui| {
        ui.click("Edit Topic").expect("Edit Topic");
    });
    assert!(app.client.state().stage.editor.is_some());
    assert!(shows(&app, "Save") && shows(&app, "9/120"));
    assert!(!shows(&app, "Notify @everyone"));
    interact(&mut app, |ui| {
        ui.click("Cancel").expect("Cancel");
    });
    assert!(app.client.state().stage.editor.is_none());

    // Ending it asks first.
    interact(&mut app, |ui| {
        ui.click("End Stage").expect("End Stage");
    });
    assert!(app.client.state().stage.ending);
    assert!(shows(&app, "End this Stage?") && shows(&app, "Leave Quietly"));
    interact(&mut app, |ui| {
        ui.click("Cancel").expect("Cancel");
    });
    assert!(!app.client.state().stage.ending);

    // Invited to speak: Accept and Decline.
    super::change(&mut app, |state| {
        state.voice.participants[0].requested_to_speak = Some(1);
    });
    assert!(shows(&app, "You're invited to speak."));
    assert!(shows(&app, "Accept") && shows(&app, "Decline"));

    // As much in Italian in a window 1000 wide, its chat open or not.
    let _italian = backcord_iced_kit::i18n::italian_here();
    app.window = Size::new(1000.0, 680.0);
    app.shell.frame = app.window;
    for chat in [false, true] {
        super::change(&mut app, |state| state.voice_chat = chat);
        assert!(shows(&app, "Accetta") && shows(&app, "Rifiuta"), "{chat}");
    }
    super::change(&mut app, |state| {
        state.voice_chat = false;
        state.voice.participants[0].requested_to_speak = None;
    });
    assert!(shows(&app, "Town news"));
    assert!(!super::placed(&app, "Sposta nel pubblico").is_empty());
}

/// Over a stage's audience, the requests waiting, its search and for a
/// moderator Allow requests to speak from @everyone, a raised hand saying
/// how new its person is; a moderator wears the Stage Moderator mark; the
/// channel list's card shows the live stage; Invite opens the stage's
/// invite dialog; and the first time in an audience, Welcome to Stages!
/// until Got it!.
#[test]
fn a_stages_audience_searches_counts_hands_and_welcomes() {
    use crate::call::stage_channel::{StageEvent, update};
    use backcord_core::backcord_discord::ready::StageInstance;
    let (mut app, _folder) = super::server::discord_server(0, |server, _| {
        server.voice_channels[0].stage = true;
        server.owner_id = Some("1".into());
        server.stages = vec![StageInstance {
            id: "90".into(),
            channel: "14".into(),
            topic: "Town news".into(),
            event: None,
        }];
    });
    let room = "discord:10:14";
    app.client.dispatch(Action::Open(room.into()));
    let _ = app.sync();
    assert!(
        shows(&app, "Live Now") && shows(&app, "Listen In"),
        "the card"
    );
    let person =
        |id: &str, name: &str, local: bool, audience: bool, hand: bool| voice::Participant {
            id: id.into(),
            user: name.into(),
            person: id.into(),
            local,
            muted: audience,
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
            audience,
            requested_to_speak: hand.then_some(1),
        };
    super::change(&mut app, |state| {
        state.voice.room = Some(room.into());
        state.voice.phase = voice::Phase::Connected;
        state.voice.participants = vec![
            person("1", "Alice", true, false, false),
            person("2", "Bob", false, true, false),
            person("3", "Carol", false, true, true),
        ];
    });
    assert!(shows(&app, "1 request to speak pending"));
    assert!(shows(&app, "Allow requests to speak from @everyone"));
    assert!(
        !super::placed(&app, "Carol, Member").is_empty(),
        "Carol's raised hand, to a moderator"
    );
    let _ = update(&mut app, StageEvent::Requests(true));
    assert!(shows(&app, "Member"), "in words by her request");
    let _ = update(&mut app, StageEvent::Requests(false));
    assert!(crate::call::stage_channel::moderates(&app, "1"));
    let alice = app.client.state().voice.participants[0].clone();
    assert!(
        crate::call::stage::person_marks(&app, &alice, false)
            .iter()
            .any(|(_, _, label)| *label == Some("Stage Moderator"))
    );
    // An error makes the bar taller, so it isn't cut off.
    let height = crate::call::stage_channel::height(&app);
    super::change(&mut app, |state| state.stage.error = Some("No".into()));
    assert!(crate::call::stage_channel::height(&app) > height);
    super::change(&mut app, |state| state.stage.error = None);
    let _ = update(&mut app, StageEvent::Search("bo".into()));
    assert!(shows(&app, "Bob") && !shows(&app, "Carol"));
    let _ = update(&mut app, StageEvent::Search("zed".into()));
    assert!(shows(&app, "No audience members matching \"zed\""));
    // Another stage starts without it.
    super::change(&mut app, |state| {
        state.voice.room = Some("discord:10:15".into());
    });
    assert_eq!(app.call.audience_search, "");
    super::change(&mut app, |state| state.voice.room = Some(room.into()));

    let _ = update(&mut app, StageEvent::InviteFriends);
    let _ = app.sync();
    assert!(shows(&app, "Invite friends to Stage"));
    assert!(shows(&app, "Or, send a Stage invite link to a friend"));
    app.client.dispatch(Action::CloseInvite);

    // In the audience for the first time.
    super::change(&mut app, |state| {
        state.voice.participants[0].audience = true;
    });
    assert!(shows(&app, "Welcome to Stages!"));
    assert!(shows(&app, "AUDIENCE — 3") && shows(&app, "Bob"), "with it");
    interact(&mut app, |ui| {
        ui.click("Got it!").expect("Got it!");
    });
    assert!(app.layout.stage_welcomed);
    assert!(!shows(&app, "Welcome to Stages!"));
}

/// A stage's moderator lists the requests to speak, invites one, whose
/// button then waits for Discord, and dismisses another; one invited shows as
/// that; the dock says what this account is on the stage, and answers an
/// invitation; a listener's controls start no video and leave quietly; all of
/// it fits a narrow window in Italian.
#[test]
fn a_stages_requests_are_answered_and_a_listener_shares_nothing() {
    use crate::call::stage_channel::{StageEvent, update};
    use backcord_core::{backcord_discord::ready::StageInstance, chat::StageChange};
    let (mut app, _folder) = super::server::discord_server(0, |server, _| {
        server.voice_channels[0].stage = true;
        server.owner_id = Some("1".into());
        server.stages = vec![StageInstance {
            id: "90".into(),
            channel: "14".into(),
            topic: "Town news".into(),
            event: None,
        }];
    });
    app.layout.stage_welcomed = true;
    let room = "discord:10:14";
    app.client.dispatch(Action::Open(room.into()));
    let _ = app.sync();
    // Before joining: what it is, and Join Stage.
    assert!(shows(&app, "You join its audience, muted.") && shows(&app, "Join Stage"));
    let person =
        |id: &str, name: &str, local: bool, audience: bool, hand: bool| voice::Participant {
            id: id.into(),
            user: name.into(),
            person: id.into(),
            local,
            muted: audience,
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
            audience,
            requested_to_speak: hand.then_some(1),
        };
    super::change(&mut app, |state| {
        state.voice.room = Some(room.into());
        state.voice.phase = voice::Phase::Connected;
        state.voice.participants = vec![
            person("1", "Alice", true, false, false),
            person("2", "Bob", false, true, false),
            person("3", "Carol", false, true, true),
        ];
    });
    interact(&mut app, |ui| {
        ui.click("1 request to speak pending")
            .expect("the requests");
    });
    assert!(app.call.stage_requests);
    assert!(
        shows(&app, "Carol") && !shows(&app, "Bob"),
        "raised hands alone"
    );
    interact(&mut app, |ui| {
        ui.click("Invite to Speak").expect("Carol's");
    });
    let sent = |app: &App| app.client.state().stage.waiting.clone();
    assert_eq!(sent(&app), [StageChange::Invite("3".into())]);
    let _ = update(&mut app, StageEvent::MoveToAudience("3".into()));
    assert_eq!(
        sent(&app).last(),
        Some(&StageChange::ToAudience("3".into()))
    );
    // None left, it says so until it's closed.
    super::change(&mut app, |state| {
        state.stage.waiting.clear();
        state.voice.participants[2].requested_to_speak = None;
    });
    assert!(shows(&app, "No requests to speak right now."));
    interact(&mut app, |ui| {
        ui.click("Back to the audience").expect("the way back");
    });
    assert!(shows(&app, "Bob") && shows(&app, "Carol"));
    // Invited, she's in the audience until she says yes.
    super::change(&mut app, |state| {
        (
            state.voice.participants[2].audience,
            state.voice.participants[2].requested_to_speak,
        ) = (false, Some(1));
    });
    assert!(!super::placed(&app, "Carol, Invited").is_empty());
    assert!(shows(&app, "AUDIENCE — 2"));
    assert_eq!(crate::call::stage::stage(&app).0.len(), 1, "Alice's tile");

    // This account in the audience, then invited, with another channel open.
    super::change(&mut app, |state| {
        state.voice.participants[0].audience = true;
    });
    assert_eq!(
        app.client.app.stage_video_refused(),
        Some("Only speakers can share video on a Stage.")
    );
    app.client
        .dispatch(Action::SelectRoom("discord:10:11".into()));
    let _ = app.sync();
    assert!(shows(&app, "You're in the audience"));
    super::change(&mut app, |state| {
        (
            state.voice.participants[0].audience,
            state.voice.participants[0].requested_to_speak,
        ) = (false, Some(1));
    });
    interact(&mut app, |ui| {
        ui.click("Accept").expect("the dock's Accept");
    });
    assert_eq!(sent(&app), [StageChange::Speak]);

    // A narrow window in Italian keeps the answers and the requests.
    let _italian = backcord_iced_kit::i18n::italian_here();
    super::change(&mut app, |state| {
        state.stage.waiting.clear();
        state.selected = Some(room.into());
        state.voice.participants[0].requested_to_speak = None;
        state.voice.participants[1].requested_to_speak = Some(1);
    });
    app.window = Size::new(800.0, 640.0);
    app.shell.frame = app.window;
    let _ = update(&mut app, StageEvent::Requests(true));
    assert!(shows(&app, "Torna al pubblico") || shows(&app, "1 richiesta di parola in attesa"));
    assert!(shows(&app, "Bob"));
}

/// Lounge as a live stage of Alice's own server, open and joined with
/// `people`: each one's id and name, whether they listen and whether their
/// hand is raised. Alice is "1".
pub(super) fn on_stage(people: &[(&str, &str, bool, bool)]) -> (App, tempfile::TempDir) {
    use backcord_core::backcord_discord::ready::StageInstance;
    let (mut app, folder) = super::server::discord_server(0, |server, _| {
        server.voice_channels[0].stage = true;
        server.owner_id = Some("1".into());
        server.stages = vec![StageInstance {
            id: "90".into(),
            channel: "14".into(),
            topic: "Game night".into(),
            event: None,
        }];
    });
    app.layout.stage_welcomed = true;
    let room = "discord:10:14";
    app.client.dispatch(Action::Open(room.into()));
    let _ = app.sync();
    let participants = people
        .iter()
        .map(|&(id, name, audience, hand)| voice::Participant {
            id: id.into(),
            user: name.into(),
            person: id.into(),
            local: id == "1",
            muted: audience,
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
            audience,
            requested_to_speak: hand.then_some(1),
        })
        .collect();
    super::change(&mut app, |state| {
        state.voice.room = Some(room.into());
        state.voice.phase = voice::Phase::Connected;
        state.voice.participants = participants;
    });
    (app, folder)
}

/// A live stage names its scheduled event before it's joined and on its page,
/// the event's card says how the stage goes and leads to it, and End
/// Stage's question says the event ends too; Start Stage offers one due.
#[test]
fn a_stage_and_its_event_show_each_other() {
    use crate::call::stage_channel::{StageEvent, update};
    use backcord_core::{
        application::EventsAction,
        backcord_discord::ready::{ScheduledEvent, StageInstance},
    };
    let room = "discord:10:14";
    let hall = |live: bool| {
        let (mut app, folder) = super::server::discord_server(0, |server, _| {
            server.voice_channels[0].stage = true;
            server.owner_id = Some("1".into());
            server.put_events(
                ScheduledEvent::parse(&serde_json::json!({
                    "id": "60", "name": "Town talk", "status": if live { 2 } else { 1 },
                    "scheduled_start_time": "2020-01-01T10:00:00+00:00",
                    "entity_type": 1, "channel_id": "14", "creator_id": "2",
                }))
                .into_iter()
                .collect(),
            );
            server.stages = live
                .then(|| StageInstance {
                    id: "90".into(),
                    channel: "14".into(),
                    topic: "Town news".into(),
                    event: Some("60".into()),
                })
                .into_iter()
                .collect();
        });
        app.layout.stage_welcomed = true;
        app.client.dispatch(Action::Open(room.into()));
        let _ = app.sync();
        (app, folder)
    };
    let join = |app: &mut App| {
        super::change(app, |state| {
            state.voice.room = Some(room.into());
            state.voice.phase = voice::Phase::Connected;
        });
    };
    let (mut app, _folder) = hall(true);
    assert!(shows(&app, "Event: Town talk"), "before joining");
    let open = Action::Events(EventsAction::Open("discord:10".into()));
    app.client.dispatch(open);
    let _ = app.sync();
    assert!(shows(&app, "Happening now"));
    assert!(shows(&app, "Live stage · 0 speaking · 0 in audience"));
    app.client
        .dispatch(Action::Events(EventsAction::GoToStage("60".into())));
    let _ = app.sync();
    assert!(app.client.state().events_dialog.is_none());

    join(&mut app);
    assert!(!super::placed(&app, "Event: Town talk").is_empty());
    let _ = update(&mut app, StageEvent::ViewEvent);
    let _ = app.sync();
    assert!(shows(&app, "Open Stage"), "she's on it");
    app.client.dispatch(Action::Events(EventsAction::Close));
    let _ = update(&mut app, StageEvent::AskEnd(true));
    assert!(shows(&app, "Its event \"Town talk\" ends too."));

    let (mut app, _folder) = hall(false);
    assert!(!shows(&app, "Event: Town talk"));
    join(&mut app);
    let _ = update(&mut app, StageEvent::EditTopic(true));
    assert!(shows(&app, "Start the event \"Town talk\""));
    app.client
        .dispatch(Action::StageChannel(StageInput::ForEvent(true)));
    let editor = app.client.state().stage.editor.as_ref().expect("open");
    assert!(editor.for_event && editor.topic == "Town talk");
}

/// With nobody speaking the audience starts at the page's top; with someone
/// speaking the tiles take about half and the audience follows them in the
/// same page. Everyone's name is as far down as their neighbours', a raised
/// hand or an invitation changing nothing.
#[test]
fn a_stages_audience_takes_the_room_the_tiles_leave() {
    let (mut app, _folder) = on_stage(&[
        ("1", "Alice", true, false),
        ("2", "Bob", true, false),
        ("3", "Carol", true, true),
        ("4", "Dave", false, true),
    ]);
    let rows = |app: &mut App| {
        let mut at = Vec::new();
        interact(app, |ui| {
            at = ["Bob", "Carol", "Dave"]
                .map(|name| last(ui, name).y)
                .to_vec();
        });
        at
    };
    let quiet = rows(&mut app);
    assert_eq!(crate::call::stage::stage_size(&app).height, 0.0);
    assert!(
        quiet.iter().all(|y| (y - quiet[0]).abs() < 0.5),
        "{quiet:?}"
    );
    let room = crate::call::stage::stage_room(&app).height;
    let top = app.window.height - room - crate::call::stage::CONTROLS;
    assert!(quiet[0] < top + 0.5 * room, "{quiet:?} in {room}");

    super::change(&mut app, |state| {
        state.voice.participants.iter_mut().for_each(|person| {
            if person.local {
                person.audience = false;
            }
        });
    });
    let tiles = crate::call::stage::stage_size(&app).height;
    assert!((0.44..=0.61).contains(&(tiles / room)), "{tiles} of {room}");
    assert!(shows(&app, "AUDIENCE — 3") && shows(&app, "Bob"));
    // Scrolled past, the tiles are out of sight, as far as they go.
    let _ = crate::call::update(&mut app, Event::Scrolled(9000.0));
    let content = crate::call::stage::stage(&app).3;
    assert!((app.call.scrolled - content).abs() < 0.5);
}

/// The bar keeps its line on the live stage whole at every width, in
/// Italian: its buttons go to icons, then under it.
#[test]
fn a_stages_bar_keeps_its_words_whole() {
    let _italian = backcord_iced_kit::i18n::italian_here();
    let (mut app, _folder) = on_stage(&[("1", "Alice", false, false), ("2", "Bob", true, false)]);
    for chat in [false, true] {
        super::change(&mut app, |state| state.voice_chat = chat);
        for wide in (1000..=1600).step_by(100) {
            app.window = Size::new(wide as f32, 760.0);
            app.shell.frame = app.window;
            assert!(shows(&app, "Game night"), "{wide} {chat}");
            assert!(
                shows(&app, "Stage in diretta · 1 sta parlando"),
                "{wide} {chat}"
            );
            for button in ["Modifica argomento", "Termina Stage", "Sposta nel pubblico"] {
                let at = super::placed(&app, button);
                assert!(
                    at.iter().any(|at| at.width > 27.0),
                    "{button} at {wide} {chat}: {at:?}"
                );
            }
        }
    }
}

/// A moderator's search over the audience keeps room to write in at every
/// width, in both languages, with requests waiting beside the count.
#[test]
fn the_audiences_search_is_never_squeezed() {
    use crate::call::stage_channel::AUDIENCE_SEARCH;
    let (mut app, _folder) = on_stage(&[
        ("1", "Alice", false, false),
        ("2", "Bob", true, true),
        ("3", "Carol", true, true),
    ]);
    let mut check = |language: &str| {
        for chat in [false, true] {
            super::change(&mut app, |state| state.voice_chat = chat);
            for wide in (1000..=1600).step_by(30) {
                app.window = Size::new(wide as f32, 760.0);
                app.shell.frame = app.window;
                let mut ui = iced_test::Simulator::with_size(
                    iced::Settings::default(),
                    app.shell.frame,
                    app.view(),
                );
                let search = ui
                    .find(iced::widget::Id::new(AUDIENCE_SEARCH))
                    .expect("the search");
                let search = search.visible_bounds().expect("in view");
                assert!(
                    search.width > 119.5,
                    "{language} at {wide}, chat {chat}: {search:?}"
                );
            }
        }
    };
    check("English");
    let _italian = backcord_iced_kit::i18n::italian_here();
    check("Italian");
}

/// More's list closes, not only out of sight, once the row holds all its
/// buttons or the call no longer shows, so the keys go to the composer.
#[test]
fn more_closes_with_what_its_for() {
    let (mut app, _folder) = on_stage(&[("1", "Alice", false, false), ("2", "Bob", true, false)]);
    let narrow = |app: &mut App, narrow: bool| {
        super::change(app, |state| {
            state.voice.can_film = true;
            state.voice.soundboard = Some(Default::default());
            state.voice_chat = narrow;
        });
        app.window = Size::new(if narrow { 1000.0 } else { 1620.0 }, 760.0);
        app.shell.frame = app.window;
        let _ = app.settle();
    };
    let more = |app: &mut App| {
        let _ = crate::call::update(app, Event::Open(Popup::More));
        let _ = app.settle();
        assert_eq!(app.call.popup, Some(Popup::More), "it stays while narrow");
    };
    narrow(&mut app, true);
    more(&mut app);
    narrow(&mut app, false);
    assert_eq!(app.call.popup, None, "wide enough for all");
    narrow(&mut app, true);
    assert_eq!(app.call.popup, None, "it doesn't come back by itself");
    more(&mut app);
    app.client.dispatch(Action::Open("discord:10:11".into()));
    let _ = app.sync();
    let _ = app.settle();
    assert_eq!(app.call.popup, None, "another channel shows");
}

/// Join from the switcher, Friends in Voice and a channel's menu shows a
/// stage as it's joined.
#[test]
fn a_stage_joined_from_the_windows_menus_shows() {
    use crate::app::Message;
    use backcord_core::application::MenuChoice;
    let hall = "discord:10:14";
    let presses: [fn(&mut App, &str); 4] = [
        |app, room| {
            let _ = app.update(Message::Switcher(crate::switcher::Event::Join(room.into())));
        },
        |app, room| {
            let _ = crate::friends::choose(app, &format!("join_voice:{room}"), None);
        },
        |app, room| {
            let _ = crate::place_menus::choose_place(app, room.into(), MenuChoice::JoinVoice);
        },
        |app, room| {
            let _ = crate::place_menus::choose_place(app, room.into(), MenuChoice::JoinQuietly);
        },
    ];
    for (at, press) in presses.into_iter().enumerate() {
        let (mut app, _folder) = super::server::discord_server(0, |server, _| {
            server.voice_channels[0].stage = true;
        });
        app.client.app.state.discord_online = true;
        app.client.dispatch(Action::Open("discord:10:11".into()));
        let _ = app.sync();
        press(&mut app, hall);
        assert_eq!(app.client.state().selected.as_deref(), Some(hall), "{at}");
    }
}

/// A listener's decoration is asked for with their picture, and so is
/// one's near the view alone.
#[test]
fn a_listeners_decoration_is_asked_for() {
    let (mut app, _folder) = on_stage(&[("1", "Alice", false, false), ("2", "Bob", true, false)]);
    let worn = "https://cdn.discordapp.com/avatar-decoration-presets/a_bob.png";
    super::change(&mut app, |state| {
        state.voice.participants[1].decoration = Some(worn.into());
    });
    assert!(app.pictures_shown(false).iter().any(|url| *url == worn));
}

/// The button that leaves keeps its whole size, inside the call, from the
/// widest window to the narrowest with the chat beside the call, on a stage
/// and in a DM's call; what doesn't fit is behind More, whose list does it.
#[test]
fn leaving_is_whole_at_every_width() {
    let whole = |app: &App, leaves: &str, at: &str| {
        // The dock's is among them.
        let found = super::placed(app, leaves);
        let stage = crate::call::stage::stage_size(app).width;
        let left = crate::free_layout::left_width(&app.layout);
        let whole = |leave: &Rectangle| {
            (leave.width - 76.0).abs() < 0.5
                && (leave.height - 52.0).abs() < 0.5
                && leave.x >= left
                && leave.x + leave.width <= left + stage
        };
        assert!(
            found.iter().any(whole),
            "{found:?} at {at}, the call {stage} wide from {left}"
        );
    };
    let (mut app, _folder) = on_stage(&[("1", "Alice", false, false), ("2", "Bob", true, false)]);
    super::change(&mut app, |state| {
        state.voice.can_film = true;
        state.voice.soundboard = Some(Default::default());
    });
    let mut more = false;
    for chat in [false, true] {
        super::change(&mut app, |state| state.voice_chat = chat);
        for wide in (780..=1620).step_by(60) {
            app.window = Size::new(wide as f32, 760.0);
            app.shell.frame = app.window;
            whole(&app, "Leave voice", &format!("{wide}, chat {chat}"));
            more |= crate::call::stage::more_menu(&app).is_some();
        }
    }
    assert!(more, "the narrowest hold some behind More");
    // The narrowest with its chat: the full screen button is in the list.
    app.window = Size::new(1000.0, 760.0);
    app.shell.frame = app.window;
    assert!(super::placed(&app, "Full screen call").is_empty());
    let _ = crate::call::update(&mut app, Event::Open(Popup::More));
    assert!(shows(&app, "Full screen call"));
    interact(&mut app, |ui| {
        ui.click("Full screen call").expect("its line");
    });
    assert_eq!(app.call.popup, None, "it goes as one is chosen");
    assert!(app.call.theatre);

    // A DM's call, over its messages.
    let (mut app, _folder) = super::preview();
    super::change(&mut app, |state| {
        let riley = state
            .rooms
            .iter_mut()
            .find(|room| room.id == "riley")
            .expect("Riley's DM");
        std::sync::Arc::make_mut(riley).capabilities.dm_calls = true;
    });
    app.client.dispatch(Action::Open("riley".into()));
    let _ = app.sync();
    super::change(&mut app, |state| {
        state.voice.room = Some("riley".into());
        state.voice.phase = voice::Phase::Connected;
        state.voice.can_film = true;
    });
    for wide in (800..=1600).step_by(100) {
        app.window = Size::new(wide as f32, 760.0);
        app.shell.frame = app.window;
        whole(&app, "Leave voice", &format!("{wide} in a DM"));
    }
}

/// A stage's audience of hundreds builds only the faces near what's in
/// view, wherever its grid is scrolled, and no blank as it shortens.
#[test]
fn a_large_audience_builds_only_the_faces_near_the_view() {
    use super::present;
    use crate::call::stage_channel::{StageEvent, update};
    let (mut app, _folder) = super::server::discord_server(0, |server, _| {
        server.voice_channels[0].stage = true;
        server.owner_id = Some("1".into());
    });
    let room = "discord:10:14";
    app.client.dispatch(Action::Open(room.into()));
    let _ = app.sync();
    let face =
        |at: usize| format!("https://cdn.discordapp.com/avatars/{at}/listener.webp?size=128");
    let person = |at: usize, name: String| voice::Participant {
        id: at.to_string(),
        user: name,
        person: at.to_string(),
        local: at == 1,
        muted: at != 1,
        deafened: false,
        server_muted: false,
        server_deafened: false,
        speaking: false.into(),
        connected: true,
        problem: None,
        streaming: false,
        video: None,
        avatar: Some(face(at)),
        decoration: None,
        audience: at != 1,
        requested_to_speak: None,
    };
    let down = |app: &App| crate::call::stage_channel::face_down(app, true, 200);
    let everyone = |count: usize| -> Vec<voice::Participant> {
        std::iter::once(person(1, "Alice".into()))
            .chain((0..count).map(|at| person(at + 2, format!("Listener {at}"))))
            .collect()
    };
    super::change(&mut app, |state| {
        state.voice.room = Some(room.into());
        state.voice.phase = voice::Phase::Connected;
        state.voice.participants = everyone(400);
    });
    assert!(shows(&app, "AUDIENCE — 400"));
    assert!(present(&app, "Listener 0"));
    assert!(!present(&app, "Listener 200") && !present(&app, "Listener 399"));
    // Only theirs are the pictures asked for, with the speakers'.
    let asked = |app: &App, at: usize| app.pictures_shown(false).contains(&face(at));
    assert!(asked(&app, 1) && asked(&app, 2));
    assert!(!asked(&app, 202) && !asked(&app, 401));
    // Nor does the core ask for everyone's on its own.
    assert!(!app.client.app.picture_requested(&face(202)));
    // Scrolled down, those there are built and the first ones aren't.
    app.asking = false;
    let at = down(&app);
    let _ = update(&mut app, StageEvent::AudienceScrolled(at));
    assert!(app.asking, "their pictures are asked for as they come near");
    assert!(asked(&app, 202) && !asked(&app, 2));
    assert!(present(&app, "Listener 200"));
    assert!(!present(&app, "Listener 0") && !present(&app, "Listener 399"));
    // Most leave: the last of the few left show.
    super::change(&mut app, |state| state.voice.participants = everyone(3));
    assert!(present(&app, "Listener 0") && present(&app, "Listener 2"));

    // Another channel read and the stage opened again in the same call: the
    // grid starts anew, and so do the faces built.
    super::change(&mut app, |state| state.voice.participants = everyone(400));
    let _ = update(&mut app, StageEvent::AudienceScrolled(at));
    let _ = app.sync();
    assert!(present(&app, "Listener 200"), "still open, it stays");
    app.client
        .dispatch(Action::SelectRoom("discord:10:11".into()));
    let _ = app.sync();
    super::change(&mut app, |state| state.selected = Some(room.into()));
    assert!(present(&app, "Listener 0") && !present(&app, "Listener 200"));
    // Full screen has no audience: back from it, it starts anew too.
    let _ = update(&mut app, StageEvent::AudienceScrolled(at));
    let _ = crate::call::update(&mut app, Event::Theatre(true));
    let _ = crate::call::update(&mut app, Event::Theatre(false));
    assert!(present(&app, "Listener 0") && !present(&app, "Listener 200"));

    // The wheel over the grid tells nothing for the faces already built, and
    // where it is as it nears their end, not at every step.
    let told = |app: &App, steps: usize| -> Vec<f32> {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        let over = last(&mut ui, "Listener 0");
        ui.point_at(over);
        for _ in 0..steps {
            let _ = ui.simulate([
                iced::Event::Mouse(iced::mouse::Event::WheelScrolled {
                    delta: iced::mouse::ScrollDelta::Pixels { x: 0.0, y: -20.0 },
                }),
                iced::Event::Window(iced::window::Event::RedrawRequested(
                    std::time::Instant::now(),
                )),
            ]);
        }
        ui.into_messages()
            .filter_map(|message| match message {
                crate::app::Message::Call(Event::Stage(StageEvent::AudienceScrolled(at))) => {
                    Some(at)
                }
                _ => None,
            })
            .collect()
    };
    assert!(told(&app, 5).is_empty(), "100 px down");
    let far = told(&app, 60);
    assert!(!far.is_empty() && far.len() < 12, "{far:?}");
    assert!(far[0] > 100.0, "{far:?}");
}

/// In a call, the account's card holds the call's dock over the account's
/// row, as Discord Phoenix's: one card in one edge, its microphone still
/// muting and its phone still hanging up.
#[test]
fn the_call_and_the_account_share_one_card_whose_buttons_still_work() {
    use crate::app::Message;
    let (mut app, _folder, _) = in_call();
    // The account row as it is without Mic Test Button, on until turned off.
    app.layout.prefs.mic_test_button = Some(false);
    const WIDTH: f32 = 300.0;
    const ROOM: f32 = 320.0;
    fn card(app: &App) -> iced_test::Simulator<'_, Message> {
        iced_test::Simulator::with_size(
            iced::Settings::default(),
            Size::new(WIDTH, ROOM),
            iced::widget::container(crate::account::view(app.ctx()))
                .height(iced::Length::Fill)
                .align_y(iced::Alignment::End),
        )
    }
    let (width, room) = (WIDTH, ROOM);
    let (wide, _, rgba) = super::drawn(&mut card(&app));
    let scale = wide as f32 / width;
    let pixel = |x: f32, y: f32| {
        let at = (((y * scale) as usize) * wide as usize + (x * scale) as usize) * 4;
        rgba[at..at + 3].to_vec()
    };
    // The card's top, the first line down its middle that isn't the
    // window's ground; the dock's buttons are 12 px under its edge, the
    // account's row ends over the card's edge and its inset.
    let top = (0..(room * scale) as usize)
        .map(|y| y as f32 / scale)
        .find(|&y| pixel(150.0, y) != pixel(150.0, 0.0))
        .expect("the card");
    let dock = top + 1.0 + 12.0 + 16.0;
    let row = room - crate::account::INSET - 1.0 - crate::account::ROW / 2.0;
    assert!(row - dock > 40.0, "the dock over the row: {dock} {row}");
    let theme = app.look().theme;
    let near = |drawn: Vec<u8>, want: iced::Color| {
        let close = |drawn: u8, want: f32| (drawn as f32 / 255.0 - want).abs() < 0.03;
        close(drawn[0], want.r) && close(drawn[1], want.g) && close(drawn[2], want.b)
    };
    // One edge round both, the raised ground inside it beside each.
    let edge = crate::account::seam(theme);
    for y in [dock, row] {
        assert!(
            near(pixel(8.0, y), edge),
            "the edge at {y}: {:?}",
            pixel(8.0, y)
        );
        assert!(near(pixel(12.0, y), theme.raised), "the ground at {y}");
    }
    let click = |app: &App, at: Point| -> Vec<Message> {
        let mut ui = card(app);
        ui.point_at(at);
        ui.simulate(iced_test::simulator::click());
        ui.into_messages().collect()
    };
    // The microphone, 148 px in, mutes and unmutes.
    let muted = app.client.state().voice.muted;
    for want in [!muted, muted] {
        for message in click(&app, Point::new(148.0, row)) {
            let _ = app.update(message);
        }
        let _ = app.sync();
        assert_eq!(app.client.state().voice.muted, want);
    }
    // The phone, the dock's last button, 12 px in from the card's end.
    let leave = click(&app, Point::new(width - 8.0 - 12.0 - 16.0, dock));
    assert!(
        leave
            .iter()
            .any(|message| matches!(message, Message::Call(Event::Leave))),
        "hangs up"
    );
    for message in leave {
        let _ = app.update(message);
    }
    let _ = app.sync();
    assert!(!app.client.state().voice.active(), "left");
}

/// The call's picture in the corner, while its panel is left, has its
/// corners cut round as the call's tiles have theirs, on the chat's
/// ground under it.
#[test]
fn the_corners_picture_is_cut_round_as_the_tiles_are() {
    let _corners = super::CORNERS_LOCK.lock();
    let (mut app, _folder) = preview();
    // Joined from the list, the window stays on the text channel.
    app.client.dispatch(Action::SelectRoom("lounge".into()));
    let _ = app.sync();
    super::change(&mut app, |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.user = "Bob".into();
        bob.local = false;
        bob.video = Some(backcord_core::picture::Feed::new());
        state.voice.participants.push(bob);
    });
    app.video.put("preview-bob", (160, 90));
    let behind = backcord_iced_kit::theme::rgb(app.theme_solid.chat).to_be_bytes();
    let behind = [behind[1], behind[2], behind[3]];
    for percent in [100, 200] {
        backcord_iced_kit::renderer::set_corners(percent);
        let at = crate::call::corner::placed(&app);
        let corner = crate::call::corner::corner_view(&app).expect("the corner's picture");
        let mut ui = iced_test::Simulator::with_size(iced::Settings::default(), app.window, corner);
        // Drawn again once the camera's first picture has faded in.
        let _ = super::drawn(&mut ui);
        std::thread::sleep(
            backcord_iced_kit::widgets::tile_motion::VIDEO_FADE
                + std::time::Duration::from_millis(30),
        );
        let (width, _height, rgba) = super::drawn(&mut ui);
        let scale = width as f32 / app.window.width;
        let pixel = |x: f32, y: f32| {
            let at = (((y * scale) as usize) * width as usize + (x * scale) as usize) * 4;
            [rgba[at], rgba[at + 1], rgba[at + 2]]
        };
        assert_eq!(
            pixel(at.x + at.width / 2.0, at.y + at.height / 2.0),
            [255, 255, 255],
            "{percent}%: the picture in the middle"
        );
        assert_eq!(
            pixel(at.x + 0.5, at.y + 0.5),
            behind,
            "{percent}%: the chat's ground past the top left corner's arc"
        );
        assert_eq!(
            pixel(at.x + at.width - 0.5, at.y + 0.5),
            behind,
            "{percent}%: past the top right one"
        );
    }
    backcord_iced_kit::renderer::set_corners(u32::from(crate::layout::CORNERS));
}

/// A camera zoomed with the wheel keeps its detail in the corner: its
/// frames are made as they come, not at the corner's size and enlarged;
/// and a press on the corner still opens the call (or moves the corner)
/// rather than dragging the zoomed picture.
#[test]
fn a_zoomed_camera_in_the_corner_stays_sharp_and_opens_the_call() {
    let (mut app, _folder) = preview();
    app.client.dispatch(Action::SelectRoom("lounge".into()));
    let _ = app.sync();
    let feed = backcord_core::picture::Feed::new();
    let camera = feed.clone();
    super::change(&mut app, move |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.user = "Bob".into();
        bob.local = false;
        bob.video = Some(camera);
        state.voice.participants.push(bob);
    });
    app.video.put("preview-bob", (160, 90));
    let _ = crate::call::stage::frames_found(&mut app, None);
    let small = feed.size_for(1280, 720).expect("made for the corner");
    assert!(small.0 < 1280, "made at the corner's size: {small:?}");

    app.video.zoom_to("preview-bob", 3.0, (0.0, 0.0));
    let _ = crate::call::stage::frames_found(&mut app, None);
    assert_eq!(feed.size_for(1280, 720), Some((1280, 720)), "as it comes");

    let at = crate::call::corner::placed(&app);
    let corner = crate::call::corner::corner_view(&app).expect("the corner's picture");
    let mut ui = iced_test::Simulator::with_size(iced::Settings::default(), app.window, corner);
    ui.point_at(Point::new(at.center_x(), at.center_y()));
    ui.simulate([
        iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
        iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
            iced::mouse::Button::Left,
        )),
    ]);
    let clicked = ui
        .into_messages()
        .filter(|message| matches!(message, crate::app::Message::Call(Event::Dropped)))
        .count();
    assert_eq!(clicked, 1, "the press goes to the corner, zoomed too");

    app.video.zoom_to("preview-bob", 1.0, (0.0, 0.0));
    let _ = crate::call::stage::frames_found(&mut app, None);
    assert_eq!(
        feed.size_for(1280, 720),
        Some(small),
        "back at the corner's size"
    );
}

/// The corner picture follows the pointer as it's drawn: a drag of a
/// hundred moves asks for one view as it begins and one as it ends, and it
/// stays where it's let go, inside the window.
#[test]
fn dragging_the_corner_picture_builds_no_view_for_each_move() {
    let (mut app, _folder) = preview();
    app.client.dispatch(Action::SelectRoom("lounge".into()));
    let _ = app.sync();
    super::change(&mut app, |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.user = "Bob".into();
        bob.local = false;
        bob.video = Some(backcord_core::picture::Feed::new());
        state.voice.participants.push(bob);
    });
    app.video.put("preview-bob", (160, 90));
    let _ = crate::call::stage::frames_found(&mut app, None);
    let drag = |app: &mut crate::app::App, by: iced::Vector| {
        let from = crate::call::corner::placed(app).center();
        let messages: Vec<_> = {
            let corner = crate::call::corner::corner_view(app).expect("the corner's picture");
            let mut ui =
                iced_test::Simulator::with_size(iced::Settings::default(), app.window, corner);
            ui.point_at(from);
            ui.simulate([iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
                iced::mouse::Button::Left,
            ))]);
            for step in 1..=100_u8 {
                let position = from + by * (f32::from(step) / 100.0);
                ui.point_at(position);
                ui.simulate([iced::Event::Mouse(iced::mouse::Event::CursorMoved {
                    position,
                })]);
            }
            ui.simulate([iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Left,
            ))]);
            ui.into_messages().collect()
        };
        assert!(
            matches!(
                messages[..],
                [
                    crate::app::Message::Call(Event::Carried),
                    crate::app::Message::Call(Event::Dropped)
                ]
            ),
            "{} messages",
            messages.len()
        );
        for message in messages {
            let _ = app.update(message);
        }
    };
    let before = crate::call::corner::placed(&app);
    drag(&mut app, iced::Vector::new(-60.0, 80.0));
    let after = crate::call::corner::placed(&app);
    let moved = after.position() - before.position();
    assert!(
        (moved.x + 60.0).abs() < 0.01 && (moved.y - 80.0).abs() < 0.01,
        "{moved:?}"
    );
    // Pulled far past the window's corner, it stops inside it.
    drag(&mut app, iced::Vector::new(5000.0, -5000.0));
    let back = crate::call::corner::placed(&app);
    assert!(
        (back.x - before.x).abs() < 0.01 && (back.y - before.y).abs() < 0.01,
        "{back:?}"
    );
}

/// Clipping on and a stream watched, the call offers Save Clip with
/// Discord's keybind in its tooltip; Save Clip asks the call for a clip
/// in the clips' folder, and what became of it shows under the call, with
/// Share Clip, until dismissed. Off, nothing is offered.
#[test]
fn save_clip_is_offered_while_clipping_and_tells_of_the_clip() {
    use backcord_core::voice::ClipNote;
    let (mut app, folder, _) = in_call();
    let watched = voice::Watching {
        user: "preview-bob".into(),
        name: "Bob".into(),
        opening: false,
        frames: None,
        viewers: Vec::new(),
        quality: None,
        paused: false,
        frozen: false,
    };
    change(&mut app, move |state| state.voice.watching.push(watched));
    assert!(!crate::clips::can_clip(app.ctx()), "off by default");
    app.layout.clips.enabled = true;
    app.layout.clips.folder = Some(folder.path().join("clips"));
    assert!(crate::clips::can_clip(app.ctx()));
    let _ = app.update(crate::app::Message::Clips(crate::clips::Event::Save));
    let _ = app.update(crate::app::Message::Clips(crate::clips::Event::Screenshot));
    let path = folder.path().join("clips").join("Clip.mp4");
    let note = 9_000_001;
    change(&mut app, move |state| {
        state.voice.clip = Some(ClipNote::Saved(note, path));
    });
    assert!(shows(&app, "Clip saved"));
    assert!(shows(&app, "Share Clip"));
    let _ = app.update(crate::app::Message::Clips(crate::clips::Event::Dismiss(
        note,
    )));
    assert!(!shows(&app, "Clip saved"), "dismissed");
    let failed = folder.path().join("clips").join("Clip.mp4");
    change(&mut app, move |state| {
        state.voice.clip = Some(ClipNote::Failed(
            note + 1,
            "Stream to Start Clipping".into(),
            failed,
        ));
    });
    assert!(shows(&app, "Unable to save clip"));
    assert!(shows(&app, "Stream to Start Clipping"));
    // A screenshot's notes say so, and its still can be shared.
    let still = folder.path().join("clips").join("Screenshot.png");
    let shot = note + 2;
    let saved = still.clone();
    change(&mut app, move |state| {
        state.voice.clip = Some(ClipNote::Saved(shot, saved));
    });
    assert!(shows(&app, "Screenshot saved"));
    assert!(shows(&app, "Share Screenshot"));
    let _ = app.update(crate::app::Message::Clips(crate::clips::Event::Dismiss(
        shot,
    )));
    change(&mut app, move |state| {
        state.voice.clip = Some(ClipNote::Failed(
            shot + 1,
            "Nothing to clip yet".into(),
            still,
        ));
    });
    assert!(shows(&app, "Unable to save screenshot"));
}

/// The game overlay is off until Settings turn it on; then it opens with
/// the call, transparent and above the others, shows who's in it, hides
/// and shows again with Toggle Overlay, lets the pointer on with Toggle
/// Overlay Lock, and closes as the call ends.
#[test]
fn the_overlay_is_off_until_turned_on_and_follows_the_call() {
    use crate::keybinds::Told;
    use backcord_core::keybinds::Action as Bind;
    let (mut app, _folder, _) = in_call();
    let _ = app.sync();
    assert!(app.overlay.id.is_none(), "off by default");
    app.layout.overlay.enabled = true;
    let _ = app.sync();
    let id = app.overlay.id.expect("open with the call");
    assert_ne!(Some(id), app.shell.window);
    assert_eq!(app.title(id), "BACKCORD Overlay");
    let ground = app
        .window_style(&crate::overlay::theme(&app))
        .background_color;
    assert_eq!(ground.a, 0.0, "transparent");
    let name = app.client.state().voice.participants[0].user.clone();
    let view = |app: &App| {
        let mut ui = iced_test::Simulator::with_size(
            iced::Settings::default(),
            Size::new(300.0, 460.0),
            app.view_of(id),
        );
        (
            ui.find(name.as_str()).is_ok(),
            ui.find("Overlay unlocked").is_ok(),
        )
    };
    assert_eq!(view(&app), (true, false), "who's in the call, locked");
    let told = |app: &mut App, told: Told| {
        let count = app.keybinds.count;
        let _ = app.update(crate::app::Message::Keybinds(count, told));
    };
    told(&mut app, Told::Toggled(Bind::ToggleOverlay));
    assert!(app.overlay.hidden);
    assert_eq!(view(&app), (false, false), "hidden");
    told(&mut app, Told::Toggled(Bind::ToggleOverlay));
    told(&mut app, Told::Toggled(Bind::ToggleOverlayLock));
    assert!(!app.overlay.locked);
    assert_eq!(view(&app), (true, true), "unlocked");
    // A notification's time running out closes it alone, also after the
    // overlay opened again, as a new corner opens it.
    let _ = crate::overlay::noted(&mut app, "Old note", "first");
    let _ = crate::overlay::reopen(&mut app);
    let again = app.overlay.id.expect("open again");
    let _ = crate::overlay::noted(&mut app, "New note", "second");
    let _ = app.update(crate::app::Message::Overlay(crate::overlay::Event::Expire(
        1,
    )));
    let stays = iced_test::Simulator::with_size(
        iced::Settings::default(),
        Size::new(300.0, 460.0),
        app.view_of(again),
    )
    .find("New note")
    .is_ok();
    assert!(stays, "the new note stays");
    let _ = crate::call::update(&mut app, Event::Leave);
    let _ = app.sync();
    assert!(app.overlay.id.is_none(), "closed with the call");
}

/// A quest completed shows on the overlay only where Questify notifies of
/// it, not where it only plays its sound.
#[test]
fn the_overlay_leaves_out_a_quest_told_by_its_sound_alone() {
    use backcord_core::chat::{Alert, OwnNotice};
    let (mut app, _folder, _) = in_call();
    app.layout.overlay.enabled = true;
    let _ = app.sync();
    let id = app.overlay.id.expect("open with the call");
    app.layout.prefs.questify_settings.sounds[0] = None;
    for notify in [false, true] {
        app.layout.prefs.questify_settings.notify[0] = notify;
        let _ = app.alert(Alert {
            room: String::new(),
            title: "Quest Completed!".into(),
            body: "A quest".into(),
            picture: None,
            call: false,
            mention: false,
            relationship: false,
            friend: None,
            event: false,
            notice: Some(OwnNotice::QuestCompleted),
            english_body: false,
        });
        let shown = iced_test::Simulator::with_size(
            iced::Settings::default(),
            Size::new(300.0, 460.0),
            app.view_of(id),
        )
        .find("Quest Completed!")
        .is_ok();
        assert_eq!(shown, notify);
    }
}

/// An Activity going on in a voice channel shows under it, by its name
/// once Discord has given it (until then, as An Activity) and how many are
/// in it, with Join Activity, which opens the channel in Discord.
#[test]
fn an_activity_in_a_voice_channel_shows_under_it() {
    let (mut app, _folder, room) = in_call();
    assert!(!shows(&app, "Join Activity"));
    change(&mut app, move |state| {
        let lounge = state
            .rooms
            .iter_mut()
            .find(|found| found.id == room)
            .unwrap();
        std::sync::Arc::make_mut(lounge).voice_activities =
            vec![backcord_core::chat::VoiceActivity {
                instance: "i-1-gc-lounge".into(),
                id: "".into(),
                application: "1400000000000000960".into(),
                users: vec!["bob".into(), "carol".into()],
            }];
    });
    assert!(shows(&app, "An Activity (2)"));
    assert!(shows(&app, "Join Activity"));
}

/// The clocks the window shows, such as `0:42` or `1:02:03`.
fn clocks(app: &App) -> usize {
    use iced_test::{Simulator, selector::Candidate};
    let mut ui = Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    let mut count = 0;
    let _ = ui.find(|candidate: Candidate<'_>| {
        if let Candidate::Text { content, .. } = &candidate {
            let parts: Vec<&str> = content.split(':').collect();
            let digits = |part: &&str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
            if (2..=3).contains(&parts.len())
                && parts.iter().all(digits)
                && parts[1..].iter().all(|part| part.len() == 2)
            {
                count += 1;
            }
        }
        None::<()>
    });
    count
}

/// Call Timer, on unless turned off: the call's clock beside the dock's
/// status, and each person in a voice channel timed from when they were
/// first seen there; someone gone is forgotten. Off, neither shows and
/// nobody is timed.
#[test]
fn call_timer_times_the_call_and_each_person_in_voice() {
    use std::sync::Arc;
    let (mut app, _folder, room) = in_call();
    let sam = backcord_core::chat::VoicePerson {
        id: "sam".into(),
        name: "Sam".into(),
        ..Default::default()
    };
    let riley = backcord_core::chat::VoicePerson {
        id: "riley".into(),
        name: "Riley".into(),
        ..Default::default()
    };
    let people = |app: &mut App, people: Vec<backcord_core::chat::VoicePerson>| {
        let room = room.clone();
        change(app, move |state| {
            let lounge = state.rooms.iter_mut().find(|found| found.id == room);
            Arc::make_mut(lounge.expect("the Lounge")).people = people;
        });
    };
    people(&mut app, vec![sam.clone()]);
    assert!(app.call.since.is_some(), "the call is timed");
    let since = app.call.seen.since(&room, "sam").expect("Sam is timed");
    assert_eq!(clocks(&app), 2, "the dock's clock and Sam's");
    // Riley comes: Sam keeps his time, and she starts hers.
    people(&mut app, vec![sam.clone(), riley.clone()]);
    assert_eq!(app.call.seen.since(&room, "sam"), Some(since));
    assert!(app.call.seen.since(&room, "riley").is_some());
    assert_eq!(clocks(&app), 3);
    // Sam leaves and comes back: timed again from then.
    people(&mut app, vec![riley.clone()]);
    assert_eq!(app.call.seen.since(&room, "sam"), None, "forgotten");
    people(&mut app, vec![riley, sam]);
    assert!(
        app.call
            .seen
            .since(&room, "sam")
            .is_some_and(|again| again > since)
    );
    // Off: no clocks, and nobody kept.
    app.layout.prefs.call_timer = Some(false);
    let _ = app.sync();
    assert_eq!(clocks(&app), 0);
    assert_eq!(app.call.seen.since(&room, "riley"), None);
}
