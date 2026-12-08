//! Discord's Quests: the list, Accept Quest, a game's heartbeat refused
//! from anything but Discord's desktop app, a video's progress, the reward claimed and its code, and Hide This, each
//! with the body Discord's API takes, against the fake's routes.

use super::*;

const VIDEO: &str = "1610000000000000001";
const PLAY: &str = "1610000000000000002";
const DONE: &str = "1610000000000000003";
const GAME: &str = "1600000000000000077";
const EXCLUDED: &str = "1610000000000000004";

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn accepts_watches_and_claims_quests() {
    let fixture = Fixture::start("accepts_watches_and_claims_quests").await;
    let (discord, server) = (&fixture.discord, fixture.server);
    let listed = discord.quests().await.unwrap();
    assert_eq!(listed["quests"].as_array().unwrap().len(), 3);
    assert!(listed["quests"][0]["user_status"].is_null(), "not accepted");
    // An excluded quest's config alone, as Questify reads it.
    assert_eq!(listed["excluded_quests"][0]["id"], EXCLUDED);
    let config = discord.quest_config(EXCLUDED).await.unwrap();
    assert_eq!(config["id"], EXCLUDED);
    assert_eq!(config["messages"]["quest_name"], "Space Game on Xbox");
    assert!(discord.quest_config("1").await.is_err(), "an unknown quest");

    let mut live = discord.live();
    let status = discord.enroll_quest(PLAY).await.unwrap();
    assert!(status["enrolled_at"].is_string());
    let told = live_where(&mut live, |event| match event {
        Live::QuestStatus(status) => Some(status),
        _ => None,
    })
    .await;
    assert_eq!(told["quest_id"], PLAY);

    // Discord takes heartbeats only from its desktop app; BACKCORD's go
    // with its User-Agent (`client::quest_user_agent`), so they're taken.
    assert!(discord.quest_heartbeats_taken());
    discord
        .quest_heartbeat(PLAY, Some(GAME), None, false)
        .await
        .unwrap();

    // A video quest's progress, from where it was watched.
    discord.enroll_quest(VIDEO).await.unwrap();
    let watched = discord.quest_video_progress(VIDEO, 10).await.unwrap();
    assert_eq!(watched["progress"]["WATCH_VIDEO"]["value"], 10);
    let done = discord.quest_video_progress(VIDEO, 30).await.unwrap();
    assert!(done["completed_at"].is_string(), "its target reached");

    // Claimed for any platform; its code once claimed.
    assert!(discord.quest_reward_code(DONE).await.is_err());
    let claimed = discord
        .claim_quest_reward(DONE, 0, |_| panic!("no captcha asked"))
        .await
        .unwrap();
    assert!(claimed["claimed_at"].is_string());
    // A second claim: Discord's 260010, which the Quests page reads as
    // claimed already.
    let again = discord
        .claim_quest_reward(DONE, 0, |_| panic!("no captcha asked"))
        .await
        .unwrap_err();
    assert_eq!(backcord_discord::api::code(&again), Some(260_010));
    // The Orbs the Quests window's header shows.
    assert_eq!(discord.orbs_balance().await.unwrap(), 1500);
    let code = discord.quest_reward_code(DONE).await.unwrap();
    assert_eq!(code["code"], "SPACE-PACK-1234");
    let listed = discord.claimed_quests().await.unwrap();
    assert_eq!(listed["quests"][0]["id"], DONE);

    let hidden = discord.hide_quest(VIDEO).await.unwrap();
    assert_eq!(hidden["dismissed_quest_content"].as_u64().unwrap() & 2, 2);

    let state: serde_json::Value =
        serde_json::from_str(&control(server, "GET", "/_control/quest-state", "")).unwrap();
    assert_eq!(state["heartbeats"].as_array().unwrap().len(), 1);
    assert_eq!(
        state["progress"],
        serde_json::json!([{"quest": VIDEO, "timestamp": 10}, {"quest": VIDEO, "timestamp": 30}])
    );
    assert_eq!(
        state["claims"][0],
        serde_json::json!({"quest": DONE, "platform": 0, "location": 11})
    );
}
