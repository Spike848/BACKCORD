//! A Discord stage the call is on: who may do what, and what each sends.

use super::*;
use crate::application::{StageInput, StageRole};
use crate::chat::StageChange;

const HALL: &str = "discord:10:14";

/// `discord_server` with its Lounge a stage, live with `topic` or not,
/// Alice owning the server (so moderating it) or not, and her in the call
/// there, in the audience or not, her hand raised or not.
fn on_stage(topic: Option<&str>, owner: bool, audience: bool, requested: bool) -> Application {
    let mut app = discord_server();
    change_server(&mut app, |server| {
        server.voice_channels[0].stage = true;
        if owner {
            server.owner_id = Some("1".into());
        }
        server.stages = topic
            .map(|topic| backcord_discord::ready::StageInstance {
                id: "90".into(),
                channel: "14".into(),
                topic: topic.into(),
            })
            .into_iter()
            .collect();
    });
    let voice = &mut app.state.voice;
    voice.phase = voice::Phase::Connected;
    voice.room = Some(HALL.into());
    voice.participants = vec![voice::Participant {
        id: "1".into(),
        user: "Alice".into(),
        person: "1".into(),
        local: true,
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
        audience,
        requested_to_speak: requested.then_some(1),
    }];
    app
}

fn stage(app: &mut Application, input: StageInput) -> Option<StageChange> {
    match <[_; 1]>::try_from(app.dispatch(Action::StageChannel(input))).ok()? {
        [Effect::Backend(Command::Discord(DiscordCommand::Stage { room, change }))] => {
            assert_eq!(room, HALL);
            Some(change)
        }
        _ => None,
    }
}

#[test]
fn a_call_in_a_voice_channel_is_on_no_stage() {
    let mut app = on_stage(None, true, false, false);
    change_server(&mut app, |server| server.voice_channels[0].stage = false);
    assert!(app.call_stage().is_none());
    assert!(stage(&mut app, StageInput::End).is_none());
}

/// A click on a stage joins it and shows it at once, where a voice channel
/// waits for a second click, as Discord's client does.
#[test]
fn a_stage_opens_as_its_joined() {
    let mut app = on_stage(Some("News"), true, true, false);
    app.state.voice = voice::State::default();
    let general = "discord:10:11";
    app.dispatch(Action::Open(general.into()));
    assert_eq!(app.state.selected.as_deref(), Some(general));
    let joins = |effects: &[Effect]| {
        effects.iter().any(|effect| {
            matches!(effect, Effect::Backend(Command::Voice(voice::Command::Join(room))) if room == HALL)
        })
    };
    assert!(joins(&app.dispatch(Action::SelectRoom(HALL.into()))));
    assert_eq!(app.state.selected.as_deref(), Some(HALL));
    assert!(!app.state.voice_chat, "its stage, not its chat");

    // The same channel as a plain voice one leaves what's on screen.
    app.state.voice = voice::State::default();
    change_server(&mut app, |server| server.voice_channels[0].stage = false);
    app.dispatch(Action::Open(general.into()));
    assert!(joins(&app.dispatch(Action::SelectRoom(HALL.into()))));
    assert_eq!(app.state.selected.as_deref(), Some(general));
}

/// Whether `effects` join the stage.
fn joins_hall(effects: &[Effect]) -> bool {
    effects.iter().any(|effect| {
        matches!(effect, Effect::Backend(Command::Voice(voice::Command::Join(room))) if room == HALL)
    })
}

/// A stage's chat open before it's joined stays open as a click joins it.
#[test]
fn a_stages_open_chat_stays_as_its_joined() {
    let mut app = on_stage(Some("News"), true, true, false);
    app.state.voice = voice::State::default();
    app.dispatch(Action::OpenChat(HALL.into()));
    assert!(app.state.voice_chat, "its chat");
    let shown = app.state.selection_version;
    assert!(joins_hall(&app.dispatch(Action::SelectRoom(HALL.into()))));
    assert_eq!(app.state.selected.as_deref(), Some(HALL));
    assert!(app.state.voice_chat, "still open");
    assert_eq!(app.state.selection_version, shown, "nothing opened anew");
}

/// Join voice from another place shows a stage, in its server; a plain
/// voice channel leaves what's on screen, and so does any join that nobody
/// pressed there.
#[test]
fn a_stage_joined_from_elsewhere_opens_too() {
    use crate::application::Navigation;
    let joined = |stage: bool, join: fn(String) -> Action| {
        let mut app = on_stage(Some("News"), true, true, false);
        app.state.voice = voice::State::default();
        change_server(&mut app, |server| server.voice_channels[0].stage = stage);
        app.dispatch(Action::Open("discord:10:11".into()));
        app.dispatch(Action::Navigate(Navigation::DirectMessages));
        assert!(joins_hall(&app.dispatch(join(HALL.into()))));
        app.state.selected.as_deref() == Some(HALL)
            && app.state.navigation == Navigation::Server("discord:10".into())
    };
    assert!(joined(true, Action::JoinAndShow));
    assert!(joined(true, Action::JoinVoiceQuietly));
    assert!(!joined(true, Action::RequestJoinVoice), "a rejoin");
    assert!(!joined(false, Action::JoinAndShow));
    assert!(!joined(false, Action::JoinVoiceQuietly));
}

#[test]
fn the_audience_raises_a_hand_and_says_yes_to_an_invitation() {
    // Members without Request to Speak may only lower a hand.
    let mut app = on_stage(Some("News"), false, true, false);
    let shown = app.call_stage().unwrap();
    assert_eq!(shown.topic.as_deref(), Some("News"));
    assert!(!shown.moderator);
    assert_eq!(shown.role, StageRole::Audience { hand: false });
    assert!(!shown.may_request);
    assert!(stage(&mut app, StageInput::Hand(true)).is_none());
    assert!(
        stage(&mut app, StageInput::End).is_none(),
        "only moderators end it"
    );
    assert!(
        stage(&mut app, StageInput::Speak).is_none(),
        "only when invited"
    );

    let mut app = on_stage(Some("News"), true, true, true);
    assert_eq!(
        app.call_stage().unwrap().role,
        StageRole::Audience { hand: true }
    );
    assert_eq!(
        stage(&mut app, StageInput::Hand(false)),
        Some(StageChange::Hand(false))
    );

    // Invited: not suppressed, asked; yes speaks, no goes to the audience.
    let mut app = on_stage(Some("News"), false, false, true);
    assert_eq!(app.call_stage().unwrap().role, StageRole::Invited);
    assert_eq!(stage(&mut app, StageInput::Speak), Some(StageChange::Speak));
    assert_eq!(
        stage(&mut app, StageInput::ToAudience),
        Some(StageChange::Audience)
    );
}

#[test]
fn a_moderator_starts_edits_and_ends_the_stage() {
    let mut app = on_stage(None, true, false, false);
    let shown = app.call_stage().unwrap();
    assert!(shown.moderator && shown.topic.is_none());
    app.dispatch(Action::StageChannel(StageInput::EditTopic(true)));
    assert!(app.state.stage.editor.as_ref().unwrap().starting);
    assert!(
        stage(&mut app, StageInput::SaveTopic).is_none(),
        "a topic first"
    );
    app.dispatch(Action::StageChannel(StageInput::WriteTopic(
        "  Town news ".into(),
    )));
    assert_eq!(
        stage(&mut app, StageInput::SaveTopic),
        Some(StageChange::Start {
            topic: "Town news".into(),
            notify: false
        })
    );
    app.apply(Event::StageChanged {
        room: HALL.into(),
        change: StageChange::Start {
            topic: "Town news".into(),
            notify: false,
        },
        result: Err("Missing Permissions".into()),
    });
    let editor = app.state.stage.editor.as_ref().unwrap();
    assert_eq!(editor.error.as_deref(), Some("Missing Permissions"));
    assert!(!editor.busy);
    assert!(stage(&mut app, StageInput::SaveTopic).is_some(), "again");
    app.apply(Event::StageChanged {
        room: HALL.into(),
        change: StageChange::Start {
            topic: "Town news".into(),
            notify: false,
        },
        result: Ok(()),
    });
    assert!(app.state.stage.editor.is_none());

    let mut app = on_stage(Some("Town news"), true, false, false);
    app.dispatch(Action::StageChannel(StageInput::EditTopic(true)));
    let editor = app.state.stage.editor.as_ref().unwrap();
    assert!(!editor.starting);
    assert_eq!(editor.topic, "Town news");
    app.dispatch(Action::StageChannel(StageInput::WriteTopic(
        "x".repeat(200),
    )));
    assert_eq!(app.state.stage.editor.as_ref().unwrap().topic.len(), 120);
    assert!(stage(&mut app, StageInput::End).is_none(), "it asks first");
    stage(&mut app, StageInput::AskEnd(true));
    assert_eq!(stage(&mut app, StageInput::End), Some(StageChange::End));
    assert_eq!(
        stage(&mut app, StageInput::Invite("2".into())),
        Some(StageChange::Invite("2".into()))
    );
    assert_eq!(
        stage(&mut app, StageInput::MoveToAudience("2".into())),
        Some(StageChange::ToAudience("2".into()))
    );
    // Another change Discord refused is said until dismissed.
    app.apply(Event::StageChanged {
        room: HALL.into(),
        change: StageChange::End,
        result: Err("Unknown Stage Instance".into()),
    });
    assert_eq!(
        app.state.stage.error.as_deref(),
        Some("Unknown Stage Instance")
    );
    app.dispatch(Action::StageChannel(StageInput::DismissError));
    assert!(app.state.stage.error.is_none());
}

/// A stage gone live while its topic is written takes it as a change:
/// Discord refuses a second start.
#[test]
fn a_topic_written_as_the_stage_goes_live_changes_it() {
    let mut app = on_stage(None, true, false, false);
    app.dispatch(Action::StageChannel(StageInput::EditTopic(true)));
    app.dispatch(Action::StageChannel(StageInput::WriteTopic("Mine".into())));
    change_server(&mut app, |server| {
        server.stages = vec![backcord_discord::ready::StageInstance {
            id: "90".into(),
            channel: server.voice_channels[0].id.clone(),
            topic: "Theirs".into(),
        }];
    });
    assert_eq!(
        stage(&mut app, StageInput::SaveTopic),
        Some(StageChange::Topic("Mine".into()))
    );
}

#[test]
fn a_moderator_in_the_audience_steps_up_without_asking() {
    let mut app = on_stage(Some("News"), true, true, false);
    assert_eq!(stage(&mut app, StageInput::Speak), Some(StageChange::Speak));
}

/// Ending asks first, and a change Discord hasn't answered isn't sent again.
#[test]
fn ending_asks_and_nothing_is_sent_twice() {
    let mut app = on_stage(Some("News"), true, false, false);
    assert!(stage(&mut app, StageInput::AskEnd(true)).is_none());
    assert!(app.state.stage.ending && app.state.dialog_open());
    assert!(stage(&mut app, StageInput::AskEnd(false)).is_none());
    assert!(!app.state.stage.ending);
    stage(&mut app, StageInput::AskEnd(true));
    assert_eq!(stage(&mut app, StageInput::End), Some(StageChange::End));
    assert!(!app.state.stage.ending);
    stage(&mut app, StageInput::AskEnd(true));
    assert!(stage(&mut app, StageInput::End).is_none(), "on its way");
    app.apply(Event::StageChanged {
        room: HALL.into(),
        change: StageChange::End,
        result: Err("no".into()),
    });
    stage(&mut app, StageInput::AskEnd(true));
    assert_eq!(stage(&mut app, StageInput::End), Some(StageChange::End));
    app.apply(Event::StageChanged {
        room: HALL.into(),
        change: StageChange::End,
        result: Ok(()),
    });
    assert!(app.state.stage.waiting.is_empty());

    // Someone else ended it while it asked.
    stage(&mut app, StageInput::AskEnd(true));
    change_server(&mut app, |server| server.stages.clear());
    assert!(!app.state.stage.ending);
    // The backend stopping answers nothing more.
    let mut app = on_stage(Some("News"), true, false, false);
    stage(&mut app, StageInput::AskEnd(true));
    assert!(stage(&mut app, StageInput::End).is_some());
    app.stopped();
    assert!(app.state.stage.waiting.is_empty());
    // Not a moderator, or nothing live: no question.
    let mut app = on_stage(Some("News"), false, false, false);
    stage(&mut app, StageInput::AskEnd(true));
    assert!(!app.state.stage.ending);
}

/// Moved to another stage by someone, what was open and asked on the first
/// goes: its question ends nothing there, its topic isn't saved there, and
/// its late answers say nothing there.
#[test]
fn moved_to_another_stage_nothing_of_the_first_stays() {
    const OTHER: &str = "discord:10:77";
    let mut app = on_stage(Some("News"), true, false, false);
    change_server(&mut app, |server| {
        let mut other = server.voice_channels[0].clone();
        other.id = "77".into();
        server.voice_channels.push(other);
        server.stages.push(backcord_discord::ready::StageInstance {
            id: "91".into(),
            channel: "77".into(),
            topic: "Music".into(),
        });
    });
    let go = |app: &mut Application, room: &str| {
        let mut voice = app.state.voice.clone();
        voice.room = Some(room.into());
        app.apply(Event::Voice(voice));
        assert_eq!(app.call_stage().unwrap().room, room);
    };
    let hand = StageChange::Invite("2".into());
    assert!(stage(&mut app, StageInput::Invite("2".into())).is_some());
    stage(&mut app, StageInput::EditTopic(true));
    stage(&mut app, StageInput::WriteTopic("Mine".into()));
    assert!(stage(&mut app, StageInput::SaveTopic).is_some());
    stage(&mut app, StageInput::AskEnd(true));
    app.state.stage.error = Some("no".into());

    go(&mut app, OTHER);
    let kept = &app.state.stage;
    assert!(kept.editor.is_none() && !kept.ending);
    assert!(kept.waiting.is_empty() && kept.error.is_none());
    for late in [StageInput::End, StageInput::SaveTopic] {
        assert!(app.dispatch(Action::StageChannel(late)).is_empty());
    }

    // The same asked on this one waits for its own answer.
    let asked = app.dispatch(Action::StageChannel(StageInput::Invite("2".into())));
    assert_eq!(asked.len(), 1);
    app.dispatch(Action::StageChannel(StageInput::EditTopic(true)));
    let answer = |app: &mut Application, room: &str, change: StageChange, ok: bool| {
        app.apply(Event::StageChanged {
            room: room.into(),
            change,
            result: if ok { Ok(()) } else { Err("late".into()) },
        });
    };
    answer(&mut app, HALL, hand.clone(), false);
    answer(&mut app, HALL, StageChange::Topic("Mine".into()), true);
    let kept = &app.state.stage;
    assert!(kept.error.is_none() && kept.editor.is_some());
    assert_eq!(kept.waiting, std::slice::from_ref(&hand));
    answer(&mut app, OTHER, hand, false);
    assert_eq!(app.state.stage.error.as_deref(), Some("late"));
    assert!(app.state.stage.waiting.is_empty());

    // Back on the first, an answer from before says nothing either.
    go(&mut app, HALL);
    stage(&mut app, StageInput::EditTopic(true));
    answer(&mut app, HALL, StageChange::Topic("Mine".into()), true);
    assert!(app.state.stage.editor.is_some());
}

/// Someone's menu on the stage: a listener may be invited to speak and a
/// speaker moved to the audience, by a moderator; this account's own offers
/// it the audience as it speaks. One invited listens until they say yes.
#[test]
fn a_menu_on_the_stage_invites_and_moves() {
    use crate::application::MenuChoice::{InviteToSpeak, MoveToAudience};
    let mut app = on_stage(Some("News"), true, false, false);
    let mut bo = app.state.voice.participants[0].clone();
    (bo.id, bo.person, bo.user) = ("2".into(), "2".into(), "Bo".into());
    (bo.local, bo.audience) = (false, true);
    app.state.voice.participants.push(bo);
    assert_eq!(app.stage_choice(HALL, "2"), Some(InviteToSpeak));
    assert_eq!(app.stage_choice(HALL, "1"), Some(MoveToAudience));
    assert_eq!(app.stage_choice("discord:10:11", "2"), None, "elsewhere");
    let bo = &mut app.state.voice.participants[1];
    (bo.audience, bo.requested_to_speak) = (false, Some(1));
    assert!(bo.invited() && bo.listens());
    assert_eq!(app.stage_choice(HALL, "2"), Some(MoveToAudience));

    let mut app = on_stage(Some("News"), false, true, false);
    assert_eq!(app.stage_choice(HALL, "1"), None, "already listening");
    let mut bo = app.state.voice.participants[0].clone();
    (bo.id, bo.local) = ("2".into(), false);
    app.state.voice.participants.push(bo);
    assert_eq!(app.stage_choice(HALL, "2"), None, "no moderator");
}

/// Only speakers start a camera or a stream on a stage; whoever isn't on it
/// yet is in its audience.
#[test]
fn the_audience_starts_no_video() {
    use crate::voice::Command as Voice;
    let mut app = on_stage(Some("News"), true, true, false);
    assert!(app.stage_video_refused().is_some());
    assert!(app.dispatch(Action::Voice(Voice::Video(true))).is_empty());
    assert_eq!(
        app.state.notice.as_deref(),
        Some("Only speakers can share video on a Stage.")
    );
    app.state.voice.participants.clear();
    assert_eq!(
        app.call_stage().unwrap().role,
        StageRole::Audience { hand: false }
    );
    let app = on_stage(Some("News"), true, false, false);
    assert!(app.stage_video_refused().is_none(), "a speaker");
}

/// The channel list's top says of a live stage, but not of the one the call
/// is on.
#[test]
fn a_live_stage_elsewhere_is_told() {
    let mut app = on_stage(Some("News"), true, true, false);
    assert_eq!(app.stage_to_hear("discord:10"), None, "on it");
    app.state.voice = voice::State::default();
    assert_eq!(
        app.stage_to_hear("discord:10"),
        Some((HALL.to_owned(), "News".to_owned()))
    );
    change_server(&mut app, |server| server.stages.clear());
    assert_eq!(app.stage_to_hear("discord:10"), None);
}

/// Starting tells @everyone when asked; a moderator lets @everyone ask to
/// speak, or not, keeping the rest of their overwrite; the channel list
/// sees the live stage, who speaks and who listens; and each on it is
/// marked a Stage Moderator or not, and how new they are.
#[test]
fn a_moderator_tells_everyone_and_lets_them_ask_to_speak() {
    use backcord_discord::ready::{Overwrite, permission::REQUEST_TO_SPEAK};
    let mut app = on_stage(None, true, false, false);
    change_server(&mut app, |server| {
        server.voice_channels[0].overwrites = Arc::new(vec![Overwrite {
            id: "10".into(),
            member: false,
            allow: 1,
            deny: REQUEST_TO_SPEAK,
        }]);
    });
    let shown = app.call_stage().unwrap();
    assert!(shown.may_notify, "the owner may mention @everyone");
    assert!(!shown.everyone_requests);
    app.dispatch(Action::StageChannel(StageInput::EditTopic(true)));
    app.dispatch(Action::StageChannel(StageInput::WriteTopic("News".into())));
    app.dispatch(Action::StageChannel(StageInput::Notify(true)));
    assert_eq!(
        stage(&mut app, StageInput::SaveTopic),
        Some(StageChange::Start {
            topic: "News".into(),
            notify: true
        })
    );
    assert!(
        stage(&mut app, StageInput::EveryoneRequests(false)).is_none(),
        "already so"
    );
    assert_eq!(
        stage(&mut app, StageInput::EveryoneRequests(true)),
        Some(StageChange::EveryoneRequests {
            allow: 1 | REQUEST_TO_SPEAK,
            deny: 0
        })
    );
    // Not a moderator: no toggle.
    let mut app = on_stage(Some("News"), false, true, false);
    assert!(stage(&mut app, StageInput::EveryoneRequests(true)).is_none());

    let app = on_stage(Some("News"), true, false, false);
    assert_eq!(
        app.live_stage(HALL).map(|live| live.topic),
        Some("News".to_owned())
    );
    assert!(app.live_stage("discord:10:11").is_none(), "no stage there");
    let owner = app.stage_person(HALL, "1").unwrap();
    assert!(owner.moderator);
    // A snowflake of now: an account made this week.
    let new = ((crate::clock::now_ms() - 1_420_070_400_000) << 22).to_string();
    let person = app.stage_person(HALL, &new).unwrap();
    assert!(!person.moderator);
    assert_eq!(person.standing, crate::application::Standing::NewToDiscord);
    assert_eq!(
        app.stage_person(HALL, "1").unwrap().standing,
        crate::application::Standing::Member
    );
}

/// The dialog and the last error stayed for the next call's stage.
#[test]
fn the_topics_dialog_goes_with_the_stage_and_the_call() {
    let mut app = on_stage(Some("News"), true, false, false);
    stage(&mut app, StageInput::EditTopic(true));
    assert!(app.state.stage.editor.is_some());
    change_server(&mut app, |server| server.stages.clear());
    assert!(app.state.stage.editor.is_none(), "someone else ended it");

    let mut app = on_stage(None, true, false, false);
    stage(&mut app, StageInput::EditTopic(true));
    app.state.stage.error = Some("no".into());
    change_server(&mut app, |_| {});
    assert!(app.state.stage.editor.is_some(), "still starting one");
    app.apply(Event::Voice(voice::State::default()));
    assert!(app.state.stage.editor.is_none() && app.state.stage.error.is_none());
}

#[test]
fn the_backend_stopping_lets_the_topic_be_saved_again() {
    let mut app = on_stage(None, true, false, false);
    app.dispatch(Action::StageChannel(StageInput::EditTopic(true)));
    app.dispatch(Action::StageChannel(StageInput::WriteTopic("News".into())));
    assert!(stage(&mut app, StageInput::SaveTopic).is_some());
    app.stopped();
    let editor = app.state.stage.editor.as_ref().unwrap();
    assert!(editor.ready() && editor.topic == "News");
    assert_eq!(editor.error.as_deref(), Some(STOPPED));
}

#[test]
fn a_guest_on_the_stage_is_a_visitor() {
    let mut app = on_stage(Some("News"), true, false, false);
    assert!(!app.discord_guest(HALL, "2"));
    let mut names = backcord_discord::message::Names::default();
    names.learn_member(
        "10",
        &serde_json::json!({"user": {"id": "2", "username": "bo"}, "roles": [], "flags": 1 << 4}),
    );
    let mut snapshot = backcord_discord::service::Snapshot::clone(app.discord.as_ref().unwrap());
    snapshot.names = backcord_discord::service::SharedNames::new(std::sync::Arc::new(
        std::sync::RwLock::new(names),
    ));
    app.apply(discord_event(snapshot));
    assert!(app.discord_guest(HALL, "2"));
    assert!(!app.discord_guest(HALL, "1"));
    assert_eq!(
        app.stage_person(HALL, "2").unwrap().standing,
        crate::application::Standing::Visitor
    );
}
