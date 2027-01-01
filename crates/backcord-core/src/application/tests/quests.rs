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
    assert_eq!(
        asked(&input(&mut app, QuestInput::Open)),
        [&QuestAsk::Load, &QuestAsk::Claimed, &QuestAsk::Orbs]
    );
    assert_eq!(
        asked(&input(&mut app, QuestInput::Open)),
        [&QuestAsk::Orbs],
        "one read of the quests at a time"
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
    // Claimed Quests read as the page opens, and again once the tab
    // opens after.
    app.apply(Event::Quests(QuestAnswer::Claimed(Ok(Vec::new()))));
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

/// A last report Discord didn't take was never told again: the quest stayed
/// short of what was watched.
#[test]
fn a_video_report_that_failed_goes_again_as_it_stops() {
    let mut app = opened();
    input(
        &mut app,
        QuestInput::Watch {
            quest: "1".into(),
            width: 640,
            height: 360,
        },
    );
    if let Some((_, watch)) = &mut app.state.quests.video {
        watch.played(0, 0, 30);
        assert_eq!(watch.played(30_000, 30_000, 30), Some(30), "the target");
    }
    app.apply(Event::Quests(QuestAnswer::VideoFailed {
        quest: "1".into(),
        error: "offline".into(),
    }));
    let effects = input(&mut app, QuestInput::StopVideo);
    assert_eq!(
        asked(&effects),
        [&QuestAsk::VideoProgress {
            quest: "1".into(),
            timestamp: 30
        }]
    );
}

/// A quest for Questify's tests: its id, when it ends, and its status.
fn questify_quest(
    id: &str,
    starts: &str,
    ends: &str,
    status: serde_json::Value,
) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "config": {
            "starts_at": starts, "expires_at": ends,
            "messages": {"quest_name": format!("Game {id} Quest"), "game_title": "Game"},
            "task_config_v2": {"join_operator": "or", "tasks": {
                "WATCH_VIDEO": {"type": "WATCH_VIDEO", "target": 30}
            }},
            "rewards_config": {"rewards": [{"type": 4, "orb_quantity": 700, "messages": {"name": "Orbs"}}], "platforms": [0]}
        },
        "user_status": status
    })
}

fn questify_list(quests: Vec<serde_json::Value>, excluded: &[&str]) -> QuestList {
    let excluded: Vec<serde_json::Value> = excluded
        .iter()
        .map(|id| serde_json::json!({"id": id, "replacement_id": null}))
        .collect();
    QuestList::parse(&serde_json::json!({"quests": quests, "excluded_quests": excluded}))
}

fn notices(effects: &[Effect]) -> Vec<(chat::OwnNotice, String)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Notify(alert) => alert.notice.map(|notice| (notice, alert.body.clone())),
            _ => None,
        })
        .collect()
}

fn with_questify(app: &mut Application, questify: crate::application::Questify) -> Vec<Effect> {
    input(app, QuestInput::Questify(Some(Box::new(questify))))
}

const LONG_AGO: &str = "2026-01-01T00:00:00+00:00";
const LATER: &str = "2999-01-01T00:00:00+00:00";
const SOONER: &str = "2998-01-01T00:00:00+00:00";
const ENDED: &str = "2026-02-01T00:00:00+00:00";

#[test]
fn questify_sorts_by_status_groups_hides_and_counts() {
    use crate::application::{QuestGroup, Questify};
    let mut app = discord_server();
    with_questify(&mut app, Questify::default());
    input(&mut app, QuestInput::Open);
    let done =
        serde_json::json!({"quest_id": "done", "enrolled_at": LONG_AGO, "completed_at": LONG_AGO});
    let claimed = serde_json::json!({"quest_id": "claimed", "enrolled_at": LONG_AGO,
        "completed_at": LONG_AGO, "claimed_at": "2026-03-01T00:00:00+00:00"});
    app.apply(Event::Quests(QuestAnswer::List(Ok(questify_list(
        vec![
            questify_quest("claimed", LONG_AGO, LATER, claimed),
            questify_quest("expired", LONG_AGO, ENDED, serde_json::Value::Null),
            questify_quest("done", LONG_AGO, LATER, done),
            questify_quest(
                "late",
                "2026-01-05T00:00:00+00:00",
                LATER,
                serde_json::Value::Null,
            ),
            questify_quest(
                "soon",
                "2026-01-04T00:00:00+00:00",
                SOONER,
                serde_json::Value::Null,
            ),
            questify_quest("ignored", LONG_AGO, LATER, serde_json::Value::Null),
        ],
        &[],
    )))));
    let now = crate::clock::now_ms();
    let ids = |app: &Application| {
        app.state
            .quests
            .shown(now)
            .iter()
            .map(|quest| quest.id.clone())
            .collect::<Vec<_>>()
    };
    // The page opens in Questify's order: by group, those still to do
    // before the completed, each group by its subsort.
    assert_eq!(app.state.quests.sort, QuestSort::Questify);
    assert_eq!(
        ids(&app),
        ["soon", "late", "ignored", "done", "claimed", "expired"]
    );
    assert_eq!(app.state.quests.unclaimed(now), 4);

    // Ignored on this device, a group of its own; hidden groups go.
    let questify = Questify {
        ignored: vec!["ignored".into(), "expired".into()],
        order: [
            QuestGroup::Ignored,
            QuestGroup::Unclaimed,
            QuestGroup::Expired,
            QuestGroup::Claimed,
        ],
        hidden: vec![QuestGroup::Claimed],
        ..Questify::default()
    };
    with_questify(&mut app, questify.clone());
    assert_eq!(ids(&app), ["ignored", "soon", "late", "done", "expired"]);
    assert_eq!(
        app.state.quests.unclaimed(now),
        3,
        "the ignored don't count"
    );
    input(&mut app, QuestInput::Sort(QuestSort::Suggested));
    assert_eq!(ids(&app), ["done", "late", "soon", "ignored"]);

    // Orbs left out of what counts.
    with_questify(
        &mut app,
        Questify {
            skipped_rewards: 1,
            ..questify
        },
    );
    assert_eq!(app.state.quests.unclaimed(now), 0);

    // Opened again without remembering: Questify's sort.
    with_questify(
        &mut app,
        Questify {
            remember_sort: false,
            ..Questify::default()
        },
    );
    input(&mut app, QuestInput::Close);
    input(&mut app, QuestInput::Open);
    assert_eq!(app.state.quests.sort, QuestSort::Questify);

    // Off: no count, and Questify's sort goes.
    input(&mut app, QuestInput::Questify(None));
    assert_eq!(app.state.quests.unclaimed(now), 0);
    assert_eq!(app.state.quests.sort, QuestSort::Suggested);
}

#[test]
fn questify_tells_of_new_quests_and_a_quest_completed() {
    use crate::application::{Questify, TOLD_EXCLUDED};
    let mut app = discord_server();
    let mut questify = Questify::default();
    questify.told[TOLD_EXCLUDED] = true;
    with_questify(&mut app, questify);
    let first = || {
        questify_quest(
            "1",
            LONG_AGO,
            LATER,
            serde_json::json!({"quest_id": "1", "enrolled_at": LONG_AGO}),
        )
    };
    let effects = app.apply(Event::Quests(QuestAnswer::List(Ok(questify_list(
        vec![first()],
        &["9"],
    )))));
    assert!(
        notices(&effects).is_empty(),
        "nothing is new at the first reading"
    );

    // Read again (Questify's fetch interval): a new quest, and a new
    // excluded one, whose config is read first.
    assert_eq!(
        asked(&input(&mut app, QuestInput::Refresh)),
        [&QuestAsk::Load]
    );
    let effects = app.apply(Event::Quests(QuestAnswer::List(Ok(questify_list(
        vec![
            first(),
            questify_quest("2", LONG_AGO, LATER, serde_json::Value::Null),
        ],
        &["9", "8"],
    )))));
    assert_eq!(
        notices(&effects),
        [(
            chat::OwnNotice::NewQuests,
            "The GAME 2 Quest is now available.".to_owned()
        )]
    );
    assert_eq!(asked(&effects), [&QuestAsk::Excluded(vec!["8".into()])]);
    let excluded = crate::quests::Quest::from_config(
        &questify_quest("8", LONG_AGO, LATER, serde_json::Value::Null)["config"]
            .as_object()
            .map(|config| {
                let mut config = config.clone();
                config.insert("id".into(), "8".into());
                serde_json::Value::Object(config)
            })
            .unwrap(),
    )
    .unwrap();
    let effects = app.apply(Event::Quests(QuestAnswer::Excluded(vec![excluded])));
    assert_eq!(
        notices(&effects),
        [(
            chat::OwnNotice::NewExcludedQuests,
            "The excluded GAME 8 Quest was detected. ID: 8".to_owned()
        )]
    );

    // Completed: told once.
    let completed = || QuestStatus {
        enrolled_ms: Some(1),
        completed_ms: Some(2),
        ..QuestStatus::default()
    };
    let effects = app.apply(Event::Quests(QuestAnswer::Status {
        quest: "1".into(),
        status: completed(),
    }));
    assert_eq!(
        notices(&effects),
        [(
            chat::OwnNotice::QuestCompleted,
            "The GAME 1 Quest has completed.".to_owned()
        )]
    );
    let effects = app.apply(Event::Quests(QuestAnswer::Status {
        quest: "1".into(),
        status: completed(),
    }));
    assert!(notices(&effects).is_empty());
}

#[test]
fn questify_auto_enrolls_one_quest_at_a_time_until_refused() {
    use crate::application::Questify;
    let mut app = discord_server();
    let list = || {
        questify_list(
            vec![
                questify_quest("1", LONG_AGO, LATER, serde_json::Value::Null),
                questify_quest("2", LONG_AGO, LATER, serde_json::Value::Null),
                questify_quest("3", LONG_AGO, LATER, serde_json::Value::Null),
                questify_quest("ended", LONG_AGO, ENDED, serde_json::Value::Null),
            ],
            &[],
        )
    };
    // Off unless turned on.
    with_questify(&mut app, Questify::default());
    let effects = app.apply(Event::Quests(QuestAnswer::List(Ok(list()))));
    assert!(asked(&effects).is_empty());

    let effects = with_questify(
        &mut app,
        Questify {
            auto_enroll: true,
            ignored: vec!["2".into()],
            ..Questify::default()
        },
    );
    assert!(asked(&effects).is_empty(), "the first waits a little");
    app.state.quests.auto_enroll.skip_wait();
    let effects = app.questify_enroll();
    assert_eq!(asked(&effects), [&QuestAsk::Enroll("1".into())]);
    let effects = app.apply(Event::Quests(QuestAnswer::Enrolled {
        quest: "1".into(),
        result: Ok(QuestStatus {
            enrolled_ms: Some(1),
            ..QuestStatus::default()
        }),
    }));
    assert_eq!(app.state.quests.accepted, None, "no Quest Accepted for it");
    assert!(asked(&effects).is_empty(), "the next waits too");
    app.state.quests.auto_enroll.skip_wait();
    let effects = app.questify_enroll();
    assert_eq!(
        asked(&effects),
        [&QuestAsk::Enroll("3".into())],
        "the ignored is left"
    );
    let effects = app.apply(Event::Quests(QuestAnswer::Enrolled {
        quest: "3".into(),
        result: Err("Too many".into()),
    }));
    assert!(asked(&effects).is_empty());
    assert!(app.state.quests.auto_enroll.stopped);
}

/// A completed quest: Discord's 260010 for its claim ("already claimed")
/// marks it claimed, with no error, and reads Claimed Quests again; one
/// past the time to claim it can't be claimed; Claimed Quests' own mark
/// one the list has as unclaimed.
#[test]
fn an_already_claimed_or_expired_reward_is_not_claimed_again() {
    let mut app = opened();
    let now = crate::clock::now_ms();
    let (_, done) = QuestStatus::parse(&serde_json::json!({
        "quest_id": "1", "enrolled_at": "2026-01-02T00:00:00+00:00",
        "completed_at": "2026-01-03T00:00:00+00:00", "progress": {"WATCH_VIDEO": {"value": 30}}
    }))
    .unwrap();
    app.apply(Event::Quests(QuestAnswer::Status {
        quest: "1".into(),
        status: done,
    }));
    assert!(app.state.quests.quest("1").unwrap().claimable(now));
    input(&mut app, QuestInput::Claim("1".into()));
    let effects = app.apply(Event::Quests(QuestAnswer::AlreadyClaimed {
        quest: "1".into(),
    }));
    assert_eq!(asked(&effects), [&QuestAsk::Claimed]);
    let page = &app.state.quests;
    assert!(page.errors.is_empty(), "no error for it");
    assert!(page.busy.is_empty());
    assert!(page.quest("1").unwrap().claimed());
    assert!(page.shown(now).iter().all(|quest| quest.id != "1"));
    assert!(input(&mut app, QuestInput::Claim("1".into())).is_empty());
    // A reload of the list as Discord had it keeps it claimed.
    app.apply(Event::Quests(QuestAnswer::List(Ok(list()))));
    assert!(app.state.quests.quest("1").unwrap().claimed());

    // Past the time to claim it: no claim.
    let mut expired = list();
    let quest = &mut expired.quests[1];
    quest.status = Some(QuestStatus {
        enrolled_ms: Some(1),
        completed_ms: Some(2),
        ..QuestStatus::default()
    });
    quest.claim_by_ms = Some(now - 1000);
    app.apply(Event::Quests(QuestAnswer::List(Ok(expired))));
    let found = app.state.quests.quest("2").unwrap();
    assert!(found.completed() && found.claim_expired(now) && !found.claimable(now));
    assert!(input(&mut app, QuestInput::Claim("2".into())).is_empty());

    // Claimed Quests lists one the list has as unclaimed.
    let mut app = opened();
    let claimed = crate::quests::claimed(&serde_json::json!({"quests": [
        {"id": "2", "config": {"messages": {"quest_name": "2"}},
         "user_status": {"claimed_at": "2026-03-01T00:00:00+00:00"}}
    ]}));
    app.apply(Event::Quests(QuestAnswer::Claimed(Ok(claimed))));
    assert!(app.state.quests.quest("2").unwrap().claimed());
}

/// The Orbs balance: read as the page opens, and again after an Orbs
/// reward is claimed.
#[test]
fn reads_the_orbs_balance() {
    let mut app = opened();
    app.apply(Event::Quests(QuestAnswer::Orbs(Ok(1500))));
    assert_eq!(app.state.quests.orbs, Some(1500));
    app.apply(Event::Quests(QuestAnswer::Orbs(Err("no".into()))));
    assert_eq!(app.state.quests.orbs, Some(1500), "kept on a failed read");
    let mut list = list();
    list.quests[0].rewards[0].kind = crate::quests::RewardKind::Orbs;
    list.quests[0].status = Some(QuestStatus {
        enrolled_ms: Some(1),
        completed_ms: Some(2),
        ..QuestStatus::default()
    });
    app.apply(Event::Quests(QuestAnswer::List(Ok(list))));
    input(&mut app, QuestInput::Claim("1".into()));
    let effects = app.apply(Event::Quests(QuestAnswer::Rewarded {
        quest: "1".into(),
        result: Ok(()),
    }));
    assert_eq!(asked(&effects), [&QuestAsk::Load, &QuestAsk::Orbs]);
}

/// A quest a message links to is looked up once, unless this account's list
/// has it; its link opens the Quests page at it, with its details.
#[test]
fn a_quest_link_shows_its_card_and_opens_its_details() {
    use crate::application::QuestCard;
    let mut app = discord_server();
    app.apply(Event::Quests(QuestAnswer::List(Ok(list()))));
    app.dispatch(Action::Open("discord:10:11".into()));
    let mut linking = message("a", false);
    linking.body = "https://discord.com/quests/1 https://discord.com/quests/41 \
                    https://discord.com/quests/42 `https://discord.com/quests/43`"
        .into();
    app.apply(Event::Timeline {
        room: "discord:10:11".into(),
        messages: timeline(vec![linking]),
    });
    let effects = app.dispatch(Action::VisibleMessages {
        room: "discord:10:11".into(),
        items: vec!["a".into()],
        at_end: false,
    });
    assert_eq!(
        asked(&effects),
        [
            &QuestAsk::Linked("41".into()),
            &QuestAsk::Linked("42".into())
        ],
        "the first is in the list, the last in code"
    );
    assert_eq!(app.state.quest_cards.get("41"), Some(&QuestCard::Loading));
    let mut found = list().quests.remove(0);
    found.id = "41".into();
    app.apply(Event::Quests(QuestAnswer::Linked {
        quest: "41".into(),
        result: Ok(Box::new(found)),
    }));
    app.apply(Event::Quests(QuestAnswer::Linked {
        quest: "42".into(),
        result: Err("Unknown Quest".into()),
    }));
    assert!(
        app.state
            .linked_quest("1")
            .is_some_and(|quest| quest.accepted())
    );
    assert!(app.state.linked_quest("41").is_some());
    assert_eq!(
        app.state.quest_cards.get("42"),
        Some(&QuestCard::Unavailable)
    );

    input(&mut app, QuestInput::Show("2".into()));
    let page = &app.state.quests;
    assert!(page.open);
    assert_eq!(page.details.as_deref(), Some("2"));
    assert_eq!(page.linked.as_deref(), Some("2"));
    // Opened from the rail, it's the plain page again.
    input(&mut app, QuestInput::Open);
    assert!(app.state.quests.linked.is_none());
}

/// The bar over the account's card: a reward to claim before a quest under
/// way, before one only suggested; never one ended, hidden or closed there.
#[test]
fn the_quest_bar_shows_the_one_that_matters_most() {
    let mut app = discord_server();
    let now = crate::clock::now_ms();
    let bar = |app: &Application| app.state.quests.bar(now).map(|quest| quest.id.clone());
    assert_eq!(bar(&app), None, "nothing read yet");
    let null = serde_json::Value::Null;
    let hidden = serde_json::json!({"quest_id": "hidden", "dismissed_quest_content": 2});
    let going = serde_json::json!({"quest_id": "going", "enrolled_at": LONG_AGO});
    let done =
        serde_json::json!({"quest_id": "done", "enrolled_at": LONG_AGO, "completed_at": LONG_AGO});
    app.apply(Event::Quests(QuestAnswer::List(Ok(questify_list(
        vec![
            questify_quest("ended", LONG_AGO, ENDED, null.clone()),
            questify_quest("hidden", LONG_AGO, LATER, hidden),
            questify_quest("new", LONG_AGO, LATER, null),
            questify_quest("going", LONG_AGO, LATER, going),
            questify_quest("done", LONG_AGO, LATER, done),
        ],
        &[],
    )))));
    assert_eq!(bar(&app).as_deref(), Some("done"));
    input(&mut app, QuestInput::BarClosed(vec!["done".into()]));
    assert_eq!(bar(&app).as_deref(), Some("going"));
    input(
        &mut app,
        QuestInput::BarClosed(vec!["done".into(), "going".into()]),
    );
    assert_eq!(bar(&app).as_deref(), Some("new"));
    with_questify(
        &mut app,
        crate::application::Questify {
            off: true,
            ..Default::default()
        },
    );
    assert_eq!(bar(&app), None, "every Quest feature off");
}

/// Claimed Quests, open as a reward was claimed, stayed on "Loading".
#[test]
fn claimed_quests_read_again_while_they_show() {
    let mut app = opened();
    app.apply(Event::Quests(QuestAnswer::Claimed(Ok(Vec::new()))));
    input(&mut app, QuestInput::Tab(QuestTab::Claimed));
    app.apply(Event::Quests(QuestAnswer::Claimed(Ok(Vec::new()))));
    let effects = app.apply(Event::Quests(QuestAnswer::Rewarded {
        quest: "1".into(),
        result: Ok(()),
    }));
    assert!(asked(&effects).contains(&&QuestAsk::Claimed));
}
