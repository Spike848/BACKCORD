//! Bot Accounts: a bot's token as an account, against the fake's bots.

use super::*;
use backcord_discord::botlogin::{self, intent};

const BOT: &str = "backcord-test-bot-token";
const LIMITED: &str = "backcord-test-bot-limited";

/// What the fake's bots identified with, asked, and sent amiss.
fn seen(server: &str) -> serde_json::Value {
    serde_json::from_str(&control(server, "GET", "/_control/bot", "")).unwrap()
}

/// The first snapshot of a bot's session with its server arrived.
async fn arrived(discord: &Discord) -> Arc<Snapshot> {
    snapshot_where(discord, |snapshot| {
        snapshot.status == Status::Online
            && snapshot.servers.first().is_some_and(|server| {
                !server.unavailable && server.text_channels().next().is_some()
            })
            && !snapshot.voice.is_empty()
    })
    .await
}

/// A bot's token, added as Switch Accounts' Add a Bot Account does and
/// switched to: its requests are a bot's, its session identifies with
/// intents and takes READY's unavailable servers from their GUILD_CREATEs,
/// messages go and change, and what only a person's account may ask or
/// send stays in BACKCORD.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn a_bot_signs_in_with_its_token() {
    let (_fake, server) = Fixture::launch("a_bot_signs_in_with_its_token", false).await;
    token::store(client::TEST_TOKEN).unwrap();
    // Discord checks the token; the account is kept beside the others.
    assert!(botlogin::add("not-a-bot-token").await.is_err());
    let name = botlogin::add(BOT).await.unwrap();
    let saved = token::saved();
    let bot = saved.iter().find(|saved| saved.name == name).expect("kept");
    assert!(botlogin::is_bot_account(&bot.id));
    assert_eq!(
        token::load().unwrap(),
        client::TEST_TOKEN,
        "not switched to"
    );
    token::use_saved(&bot.id).unwrap();
    let login = token::load().unwrap();
    assert_eq!(login, format!("Bot {BOT}"));

    let discord = Discord::start(login).unwrap();
    assert!(botlogin::active());
    let snapshot = arrived(&discord).await;
    let shown = &snapshot.servers[0];
    let (guild, general) = (
        shown.id.clone(),
        shown.text_channels().next().unwrap().id.clone(),
    );
    let lounge = shown.voice_channels[0].id.clone();
    assert!(
        !shown.name.is_empty() && shown.name != guild,
        "{}",
        shown.name
    );
    assert!(
        !snapshot.voice[&lounge].is_empty(),
        "its calls came with it"
    );
    assert!(snapshot.conversations.is_empty() && snapshot.friends.is_empty());
    assert!(botlogin::missing_intents().is_empty());

    // IDENTIFY: intents and BACKCORD's name, nothing of a person's client.
    let identified = seen(server)["identifies"][0].clone();
    assert_eq!(identified["intents"], botlogin::INTENTS);
    assert_eq!(
        identified["properties"],
        serde_json::json!({"os": "BACKCORD", "browser": "BACKCORD", "device": "BACKCORD"})
    );
    for field in ["capabilities", "client_state"] {
        assert!(identified.get(field).is_none(), "{field}");
    }

    // Messages: sent, reacted to, edited, deleted; history reads.
    let sent = discord
        .send(&guild, &general, "beep", sending("bot-1", None), vec![])
        .await
        .unwrap();
    discord.react(&general, &sent.id, "🎉", true).await.unwrap();
    let edited = discord
        .edit(&general, &sent.id, "boop", None)
        .await
        .unwrap();
    assert_eq!(edited.content, "boop");
    let latest = discord
        .history(&guild, &general, Span::Latest)
        .await
        .unwrap();
    assert!(latest.messages.iter().any(|message| message.id == sent.id));
    discord.delete(&general, &sent.id).await.unwrap();
    discord.typing(&general).await.unwrap();

    // A channel on screen subscribes a person's session, which a bot's
    // gateway would close for; members are asked a server at a time. A
    // bot's member list comes from the server's members, laid out here.
    let mut live = discord.live();
    discord.view(&guild, Some(&general));
    let listed = live_where(&mut live, |live| match live {
        Live::Members {
            channel, members, ..
        } if channel == general && members.len() > 1 => Some(members),
        _ => None,
    })
    .await;
    assert!(
        listed
            .iter()
            .any(|member| member.presence != Presence::Offline)
    );
    assert!(
        listed.iter().all(|member| !member.group.is_empty()),
        "{listed:?}"
    );
    let groups: Vec<&str> = listed.iter().map(|member| member.group.as_str()).collect();
    assert!(
        groups.last().is_none_or(|last| last.starts_with("Offline")
            || groups.iter().all(|group| !group.starts_with("Offline"))),
        "the offline come last: {groups:?}"
    );
    discord.mark_read(&guild, &general, true);
    let found = discord.search_members(&guild, "car").await.unwrap();
    assert!(!found.is_empty());

    // Voice: the gateway gives a bot its voice server as it does a person.
    discord.join(&guild, &lounge).await.unwrap();

    // Search is a person's: it fails here, and never reaches Discord.
    let searched = discord
        .search(&guild, None, "beep", Sort::Newest, 0, &|| {})
        .await;
    let Err(error) = searched else {
        panic!("a bot's search went to Discord");
    };
    assert!(botlogin::is_bot_only(&error), "{error:#}");

    tokio::time::sleep(Duration::from_millis(1500)).await;
    let seen = seen(server);
    assert_eq!(
        seen["amiss"],
        serde_json::json!([]),
        "commands a bot can't send"
    );
    assert_eq!(seen["identifies"].as_array().unwrap().len(), 1);
    let requests = seen["requests"].as_array().unwrap();
    assert!(requests.len() >= 6, "{requests:?}");
    for request in requests {
        assert_eq!(request["client"], serde_json::json!([]), "{request}");
        assert!(
            request["agent"]
                .as_str()
                .unwrap()
                .starts_with("DiscordBot ("),
            "{request}"
        );
        let path = request["path"].as_str().unwrap();
        assert_eq!(
            botlogin::verdict(request["method"].as_str().unwrap(), path),
            botlogin::Verdict::Send,
            "{path}"
        );
    }
    assert_eq!(
        discord.snapshots().borrow().status,
        Status::Online,
        "the session stayed up"
    );

    drop(discord);
    token::forget_saved(&bot.id).unwrap();
    token::store(client::TEST_TOKEN).unwrap();
}

/// A bot whose application lacks privileged intents: Discord closes its
/// first IDENTIFY with 4014, and the next asks only for those the
/// application has, which BACKCORD names for the person.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn a_bot_goes_without_the_privileged_intents_it_lacks() {
    let (_fake, server) =
        Fixture::launch("a_bot_goes_without_the_privileged_intents_it_lacks", false).await;
    // Emulate Platforms is for a person's session: a bot says BACKCORD.
    client::set_emulation(Some(client::Emulated::Android));
    let discord = Discord::start(format!("Bot {LIMITED}")).unwrap();
    arrived(&discord).await;
    client::set_emulation(None);
    assert_eq!(botlogin::missing_intents(), ["Presence", "Message Content"]);
    let notice = botlogin::take_notice().expect("said once");
    assert!(notice.contains("Presence, Message Content"), "{notice}");
    assert!(botlogin::take_notice().is_none());
    let seen = seen(server);
    assert_eq!(seen["refused"], 1);
    let identifies = seen["identifies"].as_array().unwrap();
    assert_eq!(identifies.len(), 2);
    assert_eq!(identifies[0]["intents"], botlogin::INTENTS);
    for identified in identifies {
        assert_eq!(identified["properties"]["os"], "BACKCORD", "{identified}");
        assert_eq!(identified["properties"]["browser"], "BACKCORD");
    }
    assert_eq!(
        identifies[1]["intents"],
        botlogin::INTENTS & !(intent::GUILD_PRESENCES | intent::MESSAGE_CONTENT)
    );
    assert_eq!(
        botlogin::intents_for(&format!("Bot {LIMITED}")),
        botlogin::INTENTS & !(intent::GUILD_PRESENCES | intent::MESSAGE_CONTENT),
        "the next sessions ask the same"
    );
    drop(discord);
    token::store(client::TEST_TOKEN).unwrap();
}
