//! The Quests page: accepting, claiming with a captcha, a reward's code,
//! and a video quest's progress, told only as the video really played.

use super::*;
use crate::application::{QuestBusy, QuestInput, QuestSort, QuestTab};
use crate::quests::{QuestAnswer, QuestAsk, QuestList, QuestStatus};

fn input(app: &mut Application, input: QuestInput) -> Vec<Effect> {
    app.dispatch(Action::Quests(input))
}

fn asked(effects: &[Effect]) -> Vec<&QuestAsk> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Backend(Command::Discord(DiscordCommand::Quests(ask))) => Some(ask),
            _ => None,
        })
        .collect()
}

fn list() -> QuestList {
    let quest = |id: &str, kind: &str, starts: &str, ends: &str, status: serde_json::Value| {
        serde_json::json!({
            "id": id,
            "config": {
                "starts_at": starts, "expires_at": ends,
                "messages": {"quest_name": id, "game_title": "Game"},
                "task_config_v2": {"join_operator": "or", "tasks": {
                    kind: {"type": kind, "target": 30,
                        "assets": {"video": {"url": "quests/1/video.mp4"}}}
                }},
                "rewards_config": {"rewards": [{"type": 1, "messages": {"name": "Hat"}}], "platforms": [0]}
            },
            "user_status": status
        })
    };
    QuestList::parse(&serde_json::json!({"quests": [
        quest("1", "WATCH_VIDEO", "2026-01-01T00:00:00+00:00", "2999-01-01T00:00:00+00:00",
            serde_json::json!({"quest_id": "1", "enrolled_at": "2026-01-02T00:00:00+00:00", "progress": {}})),
        quest("2", "PLAY_ON_DESKTOP", "2026-02-01T00:00:00+00:00", "2998-01-01T00:00:00+00:00",
            serde_json::json!(null)),
    ]}))
}

fn opened() -> Application {
    let mut app = discord_server();
    assert_eq!(asked(&input(&mut app, QuestInput::Open)), [&QuestAsk::Load]);
    assert!(
        input(&mut app, QuestInput::Open).is_empty(),
        "one read at a time"
    );
    app.apply(Event::Quests(QuestAnswer::List(Ok(list()))));
    app
}

#[test]
fn lists_sorts_and_accepts_quests() {
    let mut app = opened();
    let now = crate::clock::now_ms();
    let ids = |app: &Application| {
        app.state
            .quests
            .shown(now)
            .iter()
            .map(|quest| quest.id.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&app), ["1", "2"]);
    input(&mut app, QuestInput::Sort(QuestSort::MostRecent));
    assert_eq!(ids(&app), ["2", "1"]);
    input(&mut app, QuestInput::Sort(QuestSort::ExpiringSoon));
    assert_eq!(ids(&app), ["2", "1"]);
    input(
        &mut app,
        QuestInput::Filter(crate::application::QuestFilter::Watch),
    );
    assert_eq!(ids(&app), ["1"]);
    input(&mut app, QuestInput::ClearFilters);

    let effects = input(&mut app, QuestInput::Accept("2".into()));
    assert_eq!(asked(&effects), [&QuestAsk::Enroll("2".into())]);
    assert!(input(&mut app, QuestInput::Accept("2".into())).is_empty());
    let (_, status) = QuestStatus::parse(&serde_json::json!({
        "quest_id": "2", "enrolled_at": "2026-03-01T00:00:00+00:00"
    }))
    .unwrap();
    app.apply(Event::Quests(QuestAnswer::Enrolled {
        quest: "2".into(),
        result: Ok(status),
    }));
    assert!(app.state.quests.quest("2").unwrap().accepted());
    assert_eq!(app.state.quests.accepted.as_deref(), Some("2"));
    // Claimed Quests read once the tab opens.
    let effects = input(&mut app, QuestInput::Tab(QuestTab::Claimed));
    assert_eq!(asked(&effects), [&QuestAsk::Claimed]);
}

#[test]
fn claims_through_the_captcha_and_reads_the_code() {
    let mut app = opened();
    // Not completed: nothing to claim.
    assert!(input(&mut app, QuestInput::Claim("1".into())).is_empty());
    let (_, done) = QuestStatus::parse(&serde_json::json!({
        "quest_id": "1", "enrolled_at": "2026-01-02T00:00:00+00:00",
        "completed_at": "2026-01-03T00:00:00+00:00", "progress": {"WATCH_VIDEO": {"value": 30}}
    }))
    .unwrap();
    app.apply(Event::Quests(QuestAnswer::Status {
        quest: "1".into(),
        status: done,
    }));
    let effects = input(&mut app, QuestInput::Claim("1".into()));
    assert_eq!(
        asked(&effects),
        [&QuestAsk::Claim {
            quest: "1".into(),
            platform: 0
        }]
    );
    let effects = app.apply(Event::Quests(QuestAnswer::Captcha {
        quest: "1".into(),
        url: "http://127.0.0.1:1/captcha".into(),
    }));
    assert!(matches!(&effects[..], [Effect::OpenPage(_)]));
    assert!(matches!(
        app.state.quests.busy.get("1"),
        Some(QuestBusy::Captcha(_))
    ));
    let effects = app.apply(Event::Quests(QuestAnswer::Rewarded {
        quest: "1".into(),
        result: Ok(()),
    }));
    assert_eq!(
        asked(&effects),
        [&QuestAsk::Load, &QuestAsk::Code("1".into())]
    );
    assert_eq!(app.state.quests.rewarded.as_deref(), Some("1"));
}

fn playing(app: &mut Application) {
    app.apply(Event::Video(Some(chat::Video {
        room: crate::quests::VIDEO_ROOM.into(),
        item: "1".into(),
        index: 0,
        frames: None,
        duration_ms: Some(30_000),
        size: None,
        loading: false,
        playing: true,
        ended: false,
        sound: true,
        muted: false,
        volume: 1.0,
        speed: 1.0,
        error: None,
    })));
}

#[test]
fn a_video_quest_tells_only_what_played() {
    let mut app = opened();
    // Not accepted: no video.
    assert!(
        asked(&input(
            &mut app,
            QuestInput::Watch {
                quest: "2".into(),
                width: 640,
                height: 360
            }
        ))
        .is_empty()
    );
    let effects = input(
        &mut app,
        QuestInput::Watch {
            quest: "1".into(),
            width: 640,
            height: 360,
        },
    );
    assert!(matches!(
        asked(&effects)[..],
        [QuestAsk::PlayVideo { quest, url, .. }]
            if quest == "1" && url == "https://cdn.discordapp.com/assets/quests/1/video.mp4"
    ));
    playing(&mut app);
    assert!(input(&mut app, QuestInput::Watched(0)).is_empty());
    // A jump far ahead at once tells nothing.
    assert!(input(&mut app, QuestInput::Watched(29_000)).is_empty());
    assert_eq!(app.state.quests.video.as_ref().unwrap().1.watched_s, 0);
    // Played on from where it was watched, then paused: told at once.
    if let Some((_, watch)) = &mut app.state.quests.video {
        *watch = crate::quests::VideoWatch::from(0);
    }
    let now = crate::clock::now_ms();
    if let Some((_, watch)) = &mut app.state.quests.video {
        watch.played(0, now - 4_000, 30);
        watch.played(3_000, now - 1_000, 30);
    }
    let mut video = app.state.video.clone().unwrap();
    video.playing = false;
    let effects = app.apply(Event::Video(Some(video)));
    assert_eq!(
        asked(&effects),
        [&QuestAsk::VideoProgress {
            quest: "1".into(),
            timestamp: 3
        }]
    );
    // Stopping tells nothing more, as nothing more played.
    let effects = input(&mut app, QuestInput::StopVideo);
    assert!(asked(&effects).is_empty());
    assert!(app.state.quests.video.is_none());
}
