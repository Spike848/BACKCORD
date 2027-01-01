//! Videos, voice messages, the image viewer, and the pictures asked for.

use super::*;

#[test]
fn videos_play_in_the_open_room_until_it_closes() {
    let mut app = connected();
    let file = |name: &str, video: bool| chat::Attachment {
        name: name.into(),
        size: None,
        image: false,
        dimensions: None,
        preview: None,
        preview_failed: false,
        placeholder: None,
        shown_size: None,
        placement: chat::Placement::Message,
        gif: None,
        spoiler: false,
        video,
        url: None,
        description: None,
        ..Default::default()
    };
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![ChatMessage {
            id: "m".into(),
            item: "e:m".into(),
            attachments: vec![
                file("notes.txt", false),
                file("clip.mp4", true),
                chat::Attachment {
                    url: Some("https://cdn.discordapp.com/attachments/1/2/song.mp3".into()),
                    ..file("song.mp3", false)
                },
            ],
            ..Default::default()
        }]),
    });
    let play = |index| Action::PlayVideo {
        item: "e:m".into(),
        index,
        width: 720,
        height: 404,
    };
    assert!(app.dispatch(play(0)).is_empty(), "a file isn't a video");
    // The pointer on a video readies it; on a file it does nothing.
    let warm = |index| Action::WarmVideo {
        item: "e:m".into(),
        index,
    };
    assert!(app.dispatch(warm(0)).is_empty());
    assert!(matches!(
        app.dispatch(warm(1)).as_slice(),
        [Effect::Backend(Command::WarmVideo { room, index: 1, .. })] if room == "dm"
    ));
    assert!(
        matches!(
            app.dispatch(warm(2)).as_slice(),
            [Effect::Backend(Command::WarmVideo { index: 2, .. })]
        ),
        "a sound file is readied too"
    );
    assert!(matches!(
        app.dispatch(play(1)).as_slice(),
        [Effect::Backend(Command::PlayVideo { room, index: 1, width: 720, .. })] if room == "dm"
    ));
    let video = |room: &str| chat::Video {
        room: room.into(),
        item: "e:m".into(),
        index: 1,
        frames: None,
        duration_ms: Some(6000),
        size: Some((480, 270)),
        loading: false,
        playing: true,
        ended: false,
        sound: true,
        muted: false,
        volume: 1.0,
        speed: 1.0,
        error: None,
    };
    app.apply(Event::Video(Some(video("elsewhere"))));
    assert!(
        app.state.video.is_none(),
        "another room's video doesn't show"
    );
    app.apply(Event::Video(Some(video("dm"))));
    assert!(app.state.video.as_ref().is_some_and(|video| video.playing));
    assert!(matches!(
        app.dispatch(Action::Video(chat::VideoCommand::Pause))
            .as_slice(),
        [Effect::Backend(Command::Video(chat::VideoCommand::Pause))]
    ));
    app.state.aside = Some(aside::Aside {
        room: "thread".into(),
        ..Default::default()
    });
    app.apply(Event::Video(Some(video("thread"))));
    assert!(
        app.state
            .video
            .as_ref()
            .is_some_and(|video| video.room == "thread"),
        "the thread beside's video shows"
    );
    app.dispatch(Action::Navigate(Navigation::Server("friends".into())));
    assert!(app.state.video.is_none(), "leaving the room stops it");
}

/// Speakers chosen as something plays take it along; with nothing playing,
/// or the same ones again, nothing is asked.
#[test]
fn what_plays_moves_to_the_speakers_chosen() {
    let mut app = connected();
    let choose = |app: &mut Application, id: &str| {
        let effects = app.apply(Event::Voice(crate::voice::State {
            speaker: Some(id.into()),
            ..Default::default()
        }));
        effects
            .into_iter()
            .filter_map(|effect| match effect {
                Effect::Backend(Command::PlayOn(speakers)) => speakers,
                _ => None,
            })
            .collect::<Vec<String>>()
    };
    assert!(choose(&mut app, "one").is_empty(), "nothing plays");
    app.state.voice_message = Some(chat::VoicePlayback {
        room: "dm".into(),
        item: "d:1".into(),
        playing: true,
        ..Default::default()
    });
    assert_eq!(choose(&mut app, "two"), ["two"]);
    assert!(choose(&mut app, "two").is_empty(), "there already");
}

#[test]
fn a_voice_message_plays_and_pauses_one_at_a_time() {
    let mut app = connected();
    let recorded = |id: &str, voice: bool| {
        Arc::new(ChatMessage {
            id: id.into(),
            item: format!("d:{id}"),
            voice: voice.then(|| chat::VoiceMessage {
                duration_ms: 5000,
                waveform: [0, 128, 255].into(),
            }),
            ..Default::default()
        })
    };
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: vec![
            recorded("1", true),
            recorded("2", true),
            recorded("3", false),
        ],
    });
    let toggle = |app: &mut Application, item: &str| {
        app.dispatch(Action::ToggleVoiceMessage(item.into(), 0))
    };
    assert!(toggle(&mut app, "d:3").is_empty(), "not a voice message");
    assert!(matches!(
        toggle(&mut app, "d:1").as_slice(),
        [Effect::Backend(Command::PlayVoiceMessage { room, item, .. })] if room == "dm" && item == "d:1"
    ));
    let playing = app.state.voice_message.clone().unwrap();
    assert!(playing.playing && playing.loading);
    app.apply(Event::VoiceMessage(Some(chat::VoicePlayback {
        loading: false,
        position_ms: 1200,
        ..playing
    })));
    assert!(matches!(
        toggle(&mut app, "d:1").as_slice(),
        [Effect::Backend(Command::PauseVoiceMessage)]
    ));
    let paused = app.state.voice_message.clone().unwrap();
    assert!(!paused.playing);
    assert_eq!(paused.position_ms, 1200, "it pauses where it was");
    // Played again, it goes on from there; another starts from the start.
    toggle(&mut app, "d:1");
    let resumed = app.state.voice_message.clone().unwrap();
    assert!(resumed.playing && !resumed.loading);
    assert_eq!(resumed.position_ms, 1200);
    assert!(matches!(
        toggle(&mut app, "d:2").as_slice(),
        [Effect::Backend(Command::PlayVoiceMessage { item, .. })] if item == "d:2"
    ));
    let other = app.state.voice_message.clone().unwrap();
    assert_eq!((other.item.as_str(), other.position_ms), ("d:2", 0));
    // Its waveform moves it, playing as it was; another's waits there
    // paused in its place.
    let moved = |app: &mut Application, item: &str, fraction| {
        app.dispatch(Action::MoveVoiceMessage(item.into(), 0, fraction))
    };
    assert!(matches!(
        moved(&mut app, "d:2", 0.5).as_slice(),
        [Effect::Backend(Command::MoveVoiceMessage { item, at_ms: 2500, .. })] if item == "d:2"
    ));
    let playback = app.state.voice_message.clone().unwrap();
    assert!(playback.playing && playback.position_ms == 2500);
    assert!(matches!(
        moved(&mut app, "d:1", 2.0).as_slice(),
        [Effect::Backend(Command::MoveVoiceMessage { item, at_ms: 5000, .. })] if item == "d:1"
    ));
    let playback = app.state.voice_message.clone().unwrap();
    assert_eq!(playback.item, "d:1");
    assert!(!playback.playing && playback.position_ms == 5000);
    assert!(
        moved(&mut app, "d:3", 0.5).is_empty(),
        "not a voice message"
    );
    app.state.voice_message = Some(other.clone());
    // Its speed and volume change as it plays, and last for the next.
    app.dispatch(Action::CycleVoiceMessageSpeed);
    assert!(matches!(
        app.dispatch(Action::VoiceMessageVolume(0.5)).as_slice(),
        [Effect::Backend(Command::TuneVoiceMessage(tuning))]
            if *tuning == chat::VoiceTuning { speed: 1.5, volume: 0.5, muted: false }
    ));
    // Muting keeps its volume to unmute to; the slider at 0 mutes it too.
    app.dispatch(Action::MuteVoiceMessages(true));
    assert!(app.state.voice_tuning.muted);
    app.dispatch(Action::VoiceMessageVolume(0.25));
    assert!(!app.state.voice_tuning.muted, "turning it up unmutes it");
    app.dispatch(Action::VoiceMessageVolume(0.0));
    assert_eq!(
        (app.state.voice_tuning.muted, app.state.voice_tuning.volume),
        (true, 0.25)
    );
    app.dispatch(Action::MuteVoiceMessages(false));
    app.dispatch(Action::CycleVoiceMessageSpeed);
    assert_eq!(app.state.voice_tuning.speed, 2.0);
    app.dispatch(Action::CycleVoiceMessageSpeed);
    assert_eq!(app.state.voice_tuning.speed, 1.0);
    app.apply(Event::VoiceMessage(Some(chat::VoicePlayback {
        room: "elsewhere".into(),
        ..other
    })));
    assert!(
        app.state.voice_message.is_none(),
        "another room's voice message doesn't show"
    );
}

#[test]
fn a_sound_file_sent_plays_in_place_and_moves_once_its_length_is_known() {
    let mut app = connected();
    let file = |name: &str| chat::Attachment {
        name: name.into(),
        size: Some(1000),
        image: false,
        dimensions: None,
        preview: None,
        preview_failed: false,
        placeholder: None,
        shown_size: None,
        placement: chat::Placement::Message,
        spoiler: false,
        video: false,
        gif: None,
        url: Some(format!("https://cdn/{name}").into()),
        description: None,
        ..Default::default()
    };
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: vec![Arc::new(ChatMessage {
            id: "1".into(),
            item: "d:1".into(),
            attachments: vec![file("notes.txt"), file("Song.MP3")],
            ..Default::default()
        })],
    });
    assert!(
        app.dispatch(Action::ToggleVoiceMessage("d:1".into(), 0))
            .is_empty(),
        "a text file doesn't play"
    );
    assert!(
        app.dispatch(Action::MoveVoiceMessage("d:1".into(), 1, 0.5))
            .is_empty(),
        "its length isn't known before it opens"
    );
    assert!(matches!(
        app.dispatch(Action::ToggleVoiceMessage("d:1".into(), 1)).as_slice(),
        [Effect::Backend(Command::PlayVoiceMessage { item, index: 1, .. })] if item == "d:1"
    ));
    let playing = app.state.voice_message.clone().unwrap();
    app.apply(Event::VoiceMessage(Some(chat::VoicePlayback {
        loading: false,
        duration_ms: Some(180_000),
        ..playing
    })));
    assert!(matches!(
        app.dispatch(Action::MoveVoiceMessage("d:1".into(), 1, 0.5))
            .as_slice(),
        [Effect::Backend(Command::MoveVoiceMessage {
            index: 1,
            at_ms: 90_000,
            ..
        })]
    ));
}

#[test]
fn an_image_under_the_pointer_is_fetched_ahead_for_the_viewer() {
    let mut app = connected();
    let picture = chat::Attachment {
        name: "a.png".into(),
        size: None,
        image: true,
        dimensions: Some((800, 600)),
        preview: None,
        preview_failed: false,
        placeholder: None,
        shown_size: None,
        placement: chat::Placement::Message,
        spoiler: false,
        video: false,
        gif: None,
        url: None,
        description: None,
        ..Default::default()
    };
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: vec![Arc::new(ChatMessage {
            id: "1".into(),
            item: "d:1".into(),
            attachments: vec![picture],
            ..Default::default()
        })],
    });
    assert!(matches!(
        app.dispatch(Action::ImageAhead {
            item: "d:1".into(),
            index: 0
        })
        .as_slice(),
        [Effect::Backend(Command::ViewImage {
            ahead: true,
            index: 0,
            ..
        })]
    ));
    assert!(
        app.dispatch(Action::ImageAhead {
            item: "d:1".into(),
            index: 1
        })
        .is_empty(),
        "no such image"
    );
    app.dispatch(Action::ViewImage {
        item: "d:1".into(),
        index: 0,
    });
    assert!(
        app.dispatch(Action::ImageAhead {
            item: "d:1".into(),
            index: 0
        })
        .is_empty(),
        "the viewer has it"
    );
    // The viewer fetches the next of its message's pictures ahead.
    let mut messages = (*app.state.messages).clone();
    let message = Arc::make_mut(&mut messages[0]);
    let second = message.attachments[0].clone();
    message.attachments.push(second);
    app.state.messages = Arc::new(messages);
    assert!(matches!(
        app.dispatch(Action::ImageAhead {
            item: "d:1".into(),
            index: 1
        })
        .as_slice(),
        [Effect::Backend(Command::ViewImage {
            ahead: true,
            index: 1,
            ..
        })]
    ));
}

/// A picture still going to Discord has nothing larger to open.
#[test]
fn a_picture_still_being_sent_opens_no_viewer() {
    let mut app = connected();
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: vec![Arc::new(ChatMessage {
            id: "n:1".into(),
            item: "n:1".into(),
            attachments: vec![chat::Attachment {
                name: "a.png".into(),
                image: true,
                ..Default::default()
            }],
            ..Default::default()
        })],
    });
    let (item, index) = ("n:1".to_owned(), 0);
    let ahead = Action::ImageAhead {
        item: item.clone(),
        index,
    };
    assert!(app.dispatch(ahead).is_empty());
    assert!(app.dispatch(Action::ViewImage { item, index }).is_empty());
    assert!(app.state.viewer.is_none());
}

/// The viewer lets go of the pictures furthest from the one shown once
/// they take too much, and never of the one shown.
#[test]
fn the_viewer_keeps_a_few_large_pictures() {
    let large = || {
        let bytes = 40 * 1024 * 1024;
        Ok(Arc::new(chat::Picture {
            rgba: chat::Pixels::new(0, 0, vec![0; bytes]),
            ..Default::default()
        }))
    };
    let mut viewer = Viewer {
        index: 2,
        ..Default::default()
    };
    for index in [0, 1, 2, 3] {
        viewer.keep(index, 4, large());
    }
    let mut kept: Vec<usize> = viewer.pictures.keys().copied().collect();
    kept.sort_unstable();
    assert_eq!(kept, [1, 2, 3]);
}

/// What the viewer's pictures took goes back to the system soon after it
/// closes, not up to two minutes later; closing nothing asks for nothing.
#[test]
fn closing_the_viewer_hands_back_its_memory_once() {
    let mut app = connected();
    let asked = || crate::memory::ASKED.with(std::cell::Cell::get);
    let before = asked();
    app.dispatch(Action::CloseImage);
    assert_eq!(asked(), before, "it wasn't open");
    app.state.viewer = Some(Viewer::default());
    app.dispatch(Action::CloseImage);
    assert!(app.state.viewer.is_none());
    assert_eq!(asked(), before + 1);
    app.dispatch(Action::CloseImage);
    assert_eq!(asked(), before + 1);
}

#[test]
fn the_viewer_steps_through_a_messages_images() {
    let mut app = connected();
    let file = |name: &str, image: bool| chat::Attachment {
        name: name.into(),
        size: None,
        image,
        dimensions: None,
        preview: None,
        preview_failed: false,
        placeholder: None,
        shown_size: None,
        placement: chat::Placement::Message,
        gif: None,
        spoiler: false,
        video: false,
        url: None,
        description: None,
        ..Default::default()
    };
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![ChatMessage {
            id: "m".into(),
            item: "e:m".into(),
            attachments: vec![
                file("a.png", true),
                file("notes.txt", false),
                file("b.png", true),
            ],
            ..Default::default()
        }]),
    });
    let viewed = |effects: Vec<Effect>| -> Vec<usize> {
        effects
            .into_iter()
            .filter_map(|effect| match effect {
                Effect::Backend(Command::ViewImage { index, .. }) => Some(index),
                _ => None,
            })
            .collect()
    };
    let view = |index| Action::ViewImage {
        item: "e:m".into(),
        index,
    };
    assert!(
        viewed(app.dispatch(view(1))).is_empty(),
        "a file isn't an image"
    );
    assert!(app.state.viewer.is_none());
    assert_eq!(viewed(app.dispatch(view(0))), [0]);
    assert_eq!(
        viewed(app.dispatch(Action::StepImage(1))),
        [2],
        "the file is skipped"
    );
    assert!(
        viewed(app.dispatch(Action::StepImage(1))).is_empty(),
        "back to the first, which is already loading"
    );
    assert_eq!(
        app.state.viewer.as_ref().map(|viewer| viewer.index),
        Some(0)
    );
    app.dispatch(Action::StepImage(-1));
    assert_eq!(
        app.state.viewer.as_ref().map(|viewer| viewer.index),
        Some(2),
        "and around backwards"
    );
    app.apply(Event::Image {
        room: "dm".into(),
        item: "e:m".into(),
        index: 2,
        picture: Err("gone"),
    });
    assert_eq!(
        app.state.viewer.as_ref().unwrap().pictures[&2],
        Some(Err("gone"))
    );
    app.dispatch(Action::Navigate(Navigation::Server("friends".into())));
    assert!(app.state.viewer.is_none(), "another room closes it");
}

/// The viewer knew its file by its place in the message: an edit that took
/// an earlier one away left it on another picture, or on nothing.
#[test]
fn the_viewer_follows_its_file_as_the_message_is_edited() {
    let mut app = connected();
    let edited = |names: &[&str]| Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![ChatMessage {
            id: "m".into(),
            item: "e:m".into(),
            attachments: names
                .iter()
                .map(|name| chat::Attachment {
                    name: (*name).into(),
                    image: true,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }]),
    };
    let view = |index| Action::ViewImage {
        item: "e:m".into(),
        index,
    };
    app.apply(edited(&["a.png", "b.png", "c.png"]));
    app.dispatch(view(1));
    app.apply(Event::Image {
        room: "dm".into(),
        item: "e:m".into(),
        index: 1,
        picture: Err("b's"),
    });
    app.apply(edited(&["b.png", "c.png"]));
    let viewer = app.state.viewer.as_ref().expect("still open");
    assert_eq!(viewer.index, 0, "b.png's place now");
    assert_eq!(viewer.pictures[&0], Some(Err("b's")), "with its picture");
    app.apply(edited(&["c.png"]));
    assert!(app.state.viewer.is_none(), "its file was taken away");
    // One still loading would come to another file's place.
    app.apply(edited(&["a.png", "b.png", "c.png"]));
    app.dispatch(view(1));
    app.apply(edited(&["b.png", "c.png"]));
    assert!(app.state.viewer.is_none());
}

/// Fast PFP's download is a file of the cropper's, which reading removes,
/// and an editor opened while it's on its way doesn't lose it.
#[test]
fn a_messages_picture_for_the_profile_is_kept_until_read_and_no_longer() {
    let mut app = connected();
    app.state.discord_user = Some("1".into());
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![ChatMessage {
            id: "m".into(),
            item: "e:m".into(),
            attachments: vec![chat::Attachment {
                name: "cat.png".into(),
                image: true,
                ..Default::default()
            }],
            ..Default::default()
        }]),
    });
    let effects = app.dispatch(Action::SetPictureFrom {
        item: "e:m".into(),
        index: 0,
        kind: chat::ProfilePicture::Avatar,
    });
    let [Effect::Backend(Command::SaveAttachment { room, path, .. })] = effects.as_slice() else {
        panic!("{} effects", effects.len());
    };
    assert!(chat::is_cut(path), "{path:?}");
    let own = || Event::OwnProfile {
        server: None,
        result: Ok(Default::default()),
    };
    app.edit_profile();
    app.apply(own());
    app.apply(Event::Saved {
        room: room.clone(),
        name: path.file_name().unwrap().to_string_lossy().into_owned(),
        result: Ok(()),
    });
    assert!(app.apply(own()).iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::ProfilePicture { path: read, .. }))
            if read == path
    )));
}

/// Save All Attachments: "Saved" for a later file took the place of why an
/// earlier one wasn't.
#[test]
fn a_file_not_saved_is_said_though_later_ones_are() {
    let mut app = connected();
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![ChatMessage {
            id: "m".into(),
            item: "e:m".into(),
            attachments: vec![chat::Attachment::default(); 2],
            ..Default::default()
        }]),
    });
    let save = |index| Action::SaveAttachment {
        item: "e:m".into(),
        index,
        path: "a.png".into(),
    };
    let saved = |name: &str, result| Event::Saved {
        room: "dm".into(),
        name: name.into(),
        result,
    };
    app.dispatch(save(0));
    app.dispatch(save(1));
    app.apply(saved("a.png", Err("No room on the disk.")));
    app.apply(saved("b.png", Ok(())));
    assert_eq!(app.state.notice.as_deref(), Some("No room on the disk."));
    // Asked for again, it's said once it's there.
    app.dispatch(save(0));
    app.apply(saved("a.png", Ok(())));
    assert_eq!(app.state.notice.as_deref(), Some("Saved a.png."));
}

#[test]
fn a_picture_with_an_address_is_copied_to_the_clipboard() {
    let mut app = connected();
    let file = |url: Option<&str>| chat::Attachment {
        name: "cat.png".into(),
        size: None,
        image: true,
        dimensions: None,
        preview: None,
        preview_failed: false,
        placeholder: None,
        shown_size: None,
        placement: chat::Placement::Message,
        gif: None,
        spoiler: false,
        video: false,
        url: url.map(Into::into),
        description: None,
        ..Default::default()
    };
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![ChatMessage {
            id: "m".into(),
            item: "e:m".into(),
            attachments: vec![file(None), file(Some("https://cdn.example/cat.png"))],
            ..Default::default()
        }]),
    });
    let copy = |index| Action::CopyAttachment {
        item: "e:m".into(),
        index,
    };
    assert!(
        app.dispatch(copy(0)).is_empty(),
        "a picture without an address can't be downloaded to copy"
    );
    assert!(matches!(
        app.dispatch(copy(1)).as_slice(),
        [Effect::Backend(Command::CopyAttachment { room, index: 1, .. })] if room == "dm"
    ));
    assert!(matches!(
        app.apply(Event::Copied(Ok(b"png".to_vec()))).as_slice(),
        [Effect::CopyPicture(picture)] if picture == b"png"
    ));
    app.apply(Event::Copied(Err(
        "BACKCORD couldn't copy this picture. Save it instead.",
    )));
    assert_eq!(
        app.state.notice.as_deref(),
        Some("BACKCORD couldn't copy this picture. Save it instead.")
    );
}

#[test]
#[cfg(feature = "discord")]
fn asks_once_for_the_pictures_on_screen() {
    use backcord_discord::{
        ready::{Channel, Server},
        service::{Snapshot, Status, VoiceMember},
    };
    let snapshot = |member: &str| Snapshot {
        status: Status::Online,
        servers: vec![MarkedServer::from(Server {
            id: "10".into(),
            name: "Test".into(),
            icon: Some("icon.png".into()),
            voice_channels: vec![Channel {
                id: "11".into(),
                name: "Lounge".into(),
                ..Default::default()
            }],
            ..Default::default()
        })],
        voice: [(
            "11".to_owned(),
            vec![VoiceMember {
                user_id: member.into(),
                name: member.into(),
                avatar: format!("{member}.png"),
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
            }],
        )]
        .into(),
        ..Default::default()
    };
    let asked = |effects: Vec<Effect>| -> Vec<String> {
        effects
            .into_iter()
            .flat_map(|effect| match effect {
                Effect::Backend(Command::Discord(DiscordCommand::Pictures(urls))) => urls,
                _ => vec![],
            })
            .collect()
    };
    let mut app = connected();
    assert_eq!(
        asked(app.apply(discord_event(snapshot("ann")))),
        Vec::<String>::new(),
        "virtualized server icons are requested by the UI"
    );
    assert_eq!(
        asked(app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())))),
        ["ann.png"]
    );
    assert!(asked(app.apply(discord_event(snapshot("ann")))).is_empty());
    assert_eq!(
        asked(app.apply(discord_event(snapshot("bob")))),
        ["bob.png"]
    );
    app.apply(Event::Picture {
        url: "icon.png".into(),
        picture: Arc::new(Picture {
            width: 1,
            height: 1,
            rgba: crate::chat::Pixels::new(1, 1, vec![0; 4]),
            ..Default::default()
        }),
    });
    assert!(app.state.pictures.contains_key("icon.png"));
    assert_eq!(
        asked(app.dispatch(Action::LoadPictures(vec!["icon.png".into()]))),
        ["icon.png"]
    );
    assert!(asked(app.dispatch(Action::LoadPictures(vec!["icon.png".into()]))).is_empty());
}

#[test]
fn a_text_files_preview_loads_once_shown_and_goes_when_hidden() {
    use crate::application::{FilePreview, file_preview_key};
    let mut app = connected();
    let file = |name: &str, size: u64| chat::Attachment {
        name: name.into(),
        size: Some(size),
        image: false,
        dimensions: None,
        preview: None,
        preview_failed: false,
        placeholder: None,
        shown_size: None,
        placement: chat::Placement::Message,
        gif: None,
        spoiler: false,
        video: false,
        url: Some(format!("https://cdn.example/{name}").into()),
        description: None,
        ..Default::default()
    };
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![ChatMessage {
            id: "m".into(),
            item: "e:m".into(),
            attachments: vec![
                file("main.rs", 300),
                file("song.mp3", 300),
                file("huge.log", chat::FILE_PREVIEW_LIMIT + 1),
            ],
            ..Default::default()
        }]),
    });
    let preview = |index| Action::PreviewFile {
        item: "e:m".into(),
        index,
    };
    assert!(app.dispatch(preview(1)).is_empty(), "not text");
    assert!(app.dispatch(preview(2)).is_empty(), "too big");
    assert!(matches!(
        app.dispatch(preview(0)).as_slice(),
        [Effect::Backend(Command::PreviewFile { room, index: 0, .. })] if room == "dm"
    ));
    let key = file_preview_key("e:m", 0);
    assert_eq!(app.state.file_previews[&key], FilePreview::Loading);
    app.apply(Event::FilePreview {
        item: "e:m".into(),
        index: 0,
        text: Ok(("fn main() {}".into(), false)),
    });
    assert_eq!(
        app.state.file_previews[&key],
        FilePreview::Shown("fn main() {}".into(), false)
    );
    // Hidden, it goes; what comes for one hidden is let go.
    assert!(app.dispatch(preview(0)).is_empty());
    assert!(app.state.file_previews.is_empty());
    app.apply(Event::FilePreview {
        item: "e:m".into(),
        index: 0,
        text: Ok(("late".into(), false)),
    });
    assert!(app.state.file_previews.is_empty());
}

#[test]
fn a_files_preview_keeps_its_start_and_refuses_what_isnt_text() {
    assert_eq!(
        chat::file_preview_text(b"hello"),
        Some(("hello".into(), false))
    );
    // Cut at the limit, a character cut in two goes.
    let mut long = vec![b'a'; chat::FILE_PREVIEW_KEPT - 1];
    long.extend("é and more".as_bytes());
    let (kept, cut) = chat::file_preview_text(&long).expect("text");
    assert!(cut && kept.len() == chat::FILE_PREVIEW_KEPT - 1);
    assert_eq!(chat::file_preview_text(b"\x00\x01binary"), None);
    assert_eq!(chat::file_preview_text(&[0xff, 0xfe]), None);
}

/// The system's dialog was up while another channel opened, or the message
/// went: no file was written, and nothing said so.
#[test]
fn a_file_whose_message_went_is_said_not_to_be_saved() {
    let mut app = connected();
    let effects = app.dispatch(Action::SaveAttachment {
        item: "e:gone".into(),
        index: 0,
        path: "a.png".into(),
    });
    assert!(effects.is_empty());
    assert!(
        app.state
            .notice
            .as_deref()
            .is_some_and(|notice| notice.starts_with("Couldn't save the file"))
    );
}
