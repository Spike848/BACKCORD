//! Quests on Discord: the Quests page's asks, and the heartbeats that tell
//! Discord a quest's game runs on this computer, or is streamed with Go
//! Live, while it really does. See docs/discord/quests.md.
//!
//! The heartbeats follow what's true here and nothing else: the game
//! BACKCORD's game detection finds running ([`Discord::detected_game`],
//! never a Custom Activity or Rich Presence), and this account's own Go
//! Live stream as the gateway tells of it. Discord counts the time between
//! heartbeats itself, up to two minutes at a time, so one goes each minute
//! while the game runs, and a last one (`terminal`) once it stops.

use std::collections::HashMap;

use backcord_discord::service::{Discord, Live};
use tokio::{
    sync::{broadcast::error::RecvError, mpsc},
    time::{Duration, Instant},
};

use super::*;
use crate::quests::{Quest, QuestAnswer, QuestAsk, QuestList, QuestStatus, RewardCode, TaskKind};

/// How often a heartbeat goes while the game runs: within the two minutes
/// Discord counts at once.
const BEAT_EVERY: Duration = Duration::from_secs(60);
/// How often what runs is looked at again while a quest has heartbeats.
const LOOK_EVERY: Duration = Duration::from_secs(5);
/// Discord's code for a claim of a reward this account already claimed.
const ALREADY_CLAIMED: u64 = 260_010;

/// The quests' heartbeats while the account is connected.
#[derive(Default)]
pub(super) struct Quests {
    /// The heartbeats' task, and the quests it hears of.
    driver: Option<(
        tokio::task::JoinHandle<()>,
        mpsc::UnboundedSender<QuestList>,
    )>,
}

impl Drop for Quests {
    fn drop(&mut self) {
        if let Some((task, _)) = &self.driver {
            task.abort();
        }
    }
}

impl Quests {
    /// Discord connected: the quests are read again, and their heartbeats
    /// start over from them.
    pub(super) fn start(&mut self, discord: &Discord, events: &UnboundedSender<Event>) {
        if let Some((task, _)) = self.driver.take() {
            task.abort();
        }
        let (lists, heard) = mpsc::unbounded_channel();
        let task = tokio::spawn(beat(discord.clone(), events.clone(), heard));
        self.driver = Some((task, lists));
        // Questify's "Disable all Quest features" reads none.
        if !crate::extras::quests_off() {
            self.command(QuestAsk::Load, discord, events);
        }
    }

    /// Carries out what the Quests page asks.
    pub(super) fn command(
        &self,
        ask: QuestAsk,
        discord: &Discord,
        events: &UnboundedSender<Event>,
    ) {
        let (discord, events) = (discord.clone(), events.clone());
        let lists = self.driver.as_ref().map(|(_, lists)| lists.clone());
        let say = move |answer| {
            let _ = events.send(Event::Quests(answer));
        };
        let words = |error: anyhow::Error| format!("{error:#}");
        tokio::spawn(async move {
            match ask {
                QuestAsk::Load => {
                    let heartbeats = discord.quest_heartbeats_taken();
                    let result = discord
                        .quests()
                        .await
                        .map(|answer| QuestList {
                            heartbeats,
                            ..QuestList::parse(&answer)
                        })
                        .map_err(|error| format!("Couldn't load the Quests: {error:#}"));
                    if let (Ok(list), Some(lists)) = (&result, &lists) {
                        let _ = lists.send(list.clone());
                    }
                    say(QuestAnswer::List(result));
                }
                QuestAsk::Claimed => say(QuestAnswer::Claimed(
                    discord
                        .claimed_quests()
                        .await
                        .map(|answer| crate::quests::claimed(&answer))
                        .map_err(|error| format!("Couldn't load the Quests: {error:#}")),
                )),
                QuestAsk::Enroll(quest) => {
                    let result = discord
                        .enroll_quest(&quest)
                        .await
                        .map(|status| QuestStatus::parse(&status).map(|(_, status)| status))
                        .map_err(words)
                        .and_then(|status| {
                            status.ok_or_else(|| "Discord didn't accept it.".to_owned())
                        });
                    let enrolled = result.is_ok();
                    say(QuestAnswer::Enrolled { quest, result });
                    // The heartbeats hear of it with the list.
                    if enrolled && let (Some(lists), Ok(answer)) = (&lists, discord.quests().await)
                    {
                        let _ = lists.send(QuestList::parse(&answer));
                    }
                }
                QuestAsk::Claim { quest, platform } => {
                    let page = |url: &str| {
                        say(QuestAnswer::Captcha {
                            quest: quest.clone(),
                            url: url.to_owned(),
                        });
                    };
                    let claimed = discord.claim_quest_reward(&quest, platform, page).await;
                    // Discord's "User has already claimed a reward for the
                    // given quest": the reward is this account's already.
                    if let Err(error) = &claimed
                        && backcord_discord::api::code(error) == Some(ALREADY_CLAIMED)
                    {
                        say(QuestAnswer::AlreadyClaimed { quest });
                        return;
                    }
                    let result = claimed.map_err(words).and_then(|answer| {
                        // Discord may claim and still say why an
                        // entitlement didn't come.
                        let errors = crate::quests::claim_errors(&answer);
                        if errors.is_empty() || answer["claimed_at"].is_string() {
                            Ok(())
                        } else {
                            Err(errors.join(" "))
                        }
                    });
                    say(QuestAnswer::Rewarded { quest, result });
                }
                QuestAsk::Orbs => {
                    let result = discord
                        .orbs_balance()
                        .await
                        .map_err(|error| format!("Couldn't read your Orbs: {error:#}"));
                    say(QuestAnswer::Orbs(result));
                }
                QuestAsk::Code(quest) => {
                    let result = discord
                        .quest_reward_code(&quest)
                        .await
                        .map_err(words)
                        .and_then(|answer| {
                            RewardCode::parse(&answer)
                                .ok_or_else(|| "Discord's answer had no code.".to_owned())
                        });
                    say(QuestAnswer::Code { quest, result });
                }
                QuestAsk::Hide(quest) => {
                    let result = discord
                        .hide_quest(&quest)
                        .await
                        .map_err(words)
                        .map(|status| {
                            QuestStatus::parse(&status)
                                .map_or_else(QuestStatus::default, |(_, status)| status)
                        });
                    say(QuestAnswer::Hidden { quest, result });
                }
                QuestAsk::VideoProgress { quest, timestamp } => {
                    match discord.quest_video_progress(&quest, timestamp).await {
                        Ok(status) => {
                            if let Some((_, status)) = QuestStatus::parse(&status) {
                                say(QuestAnswer::Status { quest, status });
                            }
                        }
                        Err(error) => {
                            tracing::warn!(
                                error = format!("{error:#}"),
                                "a quest's video progress wasn't taken"
                            );
                            say(QuestAnswer::VideoFailed {
                                quest,
                                error: words(error),
                            });
                        }
                    }
                }
                QuestAsk::AutoVideoProgress { quest, timestamp } => {
                    match discord.auto_quest_video_progress(&quest, timestamp).await {
                        Ok(status) => {
                            if let Some((_, status)) = QuestStatus::parse(&status) {
                                say(QuestAnswer::Status { quest, status });
                            }
                        }
                        Err(error) => {
                            tracing::warn!(
                                error = format!("{error:#}"),
                                "auto-complete video progress wasn't taken"
                            );
                            say(QuestAnswer::VideoFailed {
                                quest,
                                error: words(error),
                            });
                        }
                    }
                }
                QuestAsk::AutoHeartbeat {
                    quest,
                    application,
                    stream_key,
                    terminal,
                } => {
                    match discord
                        .auto_quest_heartbeat(
                            &quest,
                            application.as_deref(),
                            stream_key.as_deref(),
                            terminal,
                        )
                        .await
                    {
                        Ok(status) => {
                            if let Some((_, status)) = QuestStatus::parse(&status) {
                                say(QuestAnswer::Status { quest, status });
                            }
                        }
                        Err(error) => tracing::warn!(
                            error = format!("{error:#}"),
                            "auto-complete heartbeat wasn't taken"
                        ),
                    }
                }
                // One at a time, a second apart, as Questify reads them.
                QuestAsk::Excluded(ids) => {
                    let mut found = Vec::new();
                    for (index, id) in ids.iter().enumerate() {
                        if index > 0 {
                            tokio::time::sleep(Duration::from_secs(1)).await;
                        }
                        match discord.quest_config(id).await {
                            Ok(config) => found.extend(Quest::from_config(&config)),
                            Err(error) => tracing::warn!(
                                error = format!("{error:#}"),
                                "an excluded quest's config wasn't read"
                            ),
                        }
                    }
                    say(QuestAnswer::Excluded(found));
                }
                QuestAsk::Linked(quest) => {
                    let result = match discord.quest_config(&quest).await {
                        Ok(config) => Quest::from_config(&config)
                            .map(Box::new)
                            .ok_or_else(|| "Discord's answer had no quest.".to_owned()),
                        Err(error) => {
                            tracing::warn!(
                                error = format!("{error:#}"),
                                "a linked quest wasn't read"
                            );
                            Err(crate::chat::failure_text(&error))
                        }
                    };
                    say(QuestAnswer::Linked { quest, result });
                }
                // The chat plays it, as it plays a message's.
                QuestAsk::PlayVideo { .. } => {}
            }
        });
    }
}

/// Answers the Quests page's asks without Discord, with why.
pub(super) fn refused(
    command: Command,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    let (Command::Discord(DiscordCommand::Quests(ask)), Err(why)) = (&command, discord) else {
        return Some(command);
    };
    let why = why.to_owned();
    let answer = match ask.clone() {
        QuestAsk::Load => QuestAnswer::List(Err(why)),
        QuestAsk::Claimed => QuestAnswer::Claimed(Err(why)),
        QuestAsk::Enroll(quest) => QuestAnswer::Enrolled {
            quest,
            result: Err(why),
        },
        QuestAsk::Claim { quest, .. } => QuestAnswer::Rewarded {
            quest,
            result: Err(why),
        },
        QuestAsk::Code(quest) => QuestAnswer::Code {
            quest,
            result: Err(why),
        },
        QuestAsk::Hide(quest) => QuestAnswer::Hidden {
            quest,
            result: Err(why),
        },
        QuestAsk::VideoProgress { quest, .. } | QuestAsk::PlayVideo { quest, .. } => {
            QuestAnswer::VideoFailed { quest, error: why }
        }
        QuestAsk::Excluded(_) => QuestAnswer::Excluded(Vec::new()),
        // Offline: asked again as it shows again.
        QuestAsk::Linked(quest) => QuestAnswer::Linked {
            quest,
            result: Err(format!("{}{why}", crate::chat::PASSING)),
        },
        QuestAsk::Orbs => QuestAnswer::Orbs(Err(why)),
        QuestAsk::AutoVideoProgress { quest, .. } => QuestAnswer::VideoFailed { quest, error: why },
        QuestAsk::AutoHeartbeat { .. } => return None,
    };
    let _ = events.send(Event::Quests(answer));
    None
}

/// What a quest's heartbeat says runs here.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Beat {
    /// The game, by its application, detected running.
    Play(String),
    /// This account's Go Live stream, of the game detected running.
    Stream(String),
}

/// The quests BACKCORD counts for here, at `now`, and what their heartbeat
/// says: each accepted, not completed, not ended, whose game detection finds
/// running (`game`), streamed when it's a stream's (`stream`).
fn beats(
    quests: &[Quest],
    game: Option<&str>,
    stream: Option<&str>,
    now: u64,
) -> Vec<(String, Beat)> {
    let Some(game) = game else {
        return Vec::new();
    };
    quests
        .iter()
        .filter(|quest| quest.accepted() && !quest.completed() && !quest.expired(now))
        .filter_map(|quest| {
            let beat = quest.tasks.iter().find_map(|task| {
                let counts = if task.applications.is_empty() {
                    quest.application.as_deref() == Some(game)
                } else {
                    task.applications.iter().any(|id| id == game)
                };
                match task.kind {
                    TaskKind::PlayOnDesktop if counts => Some(Beat::Play(game.to_owned())),
                    TaskKind::StreamOnDesktop if counts => Some(Beat::Stream(stream?.to_owned())),
                    _ => None,
                }
            })?;
            Some((quest.id.clone(), beat))
        })
        .collect()
}

/// Sends the quests' heartbeats while they're true, from the lists of
/// quests heard, the game detected and this account's stream, until the
/// account goes.
async fn beat(
    discord: Discord,
    events: UnboundedSender<Event>,
    mut lists: mpsc::UnboundedReceiver<QuestList>,
) {
    if !discord.quest_heartbeats_taken() {
        tracing::debug!("Discord takes quest heartbeats only from its desktop app: none sent");
        return;
    }
    let mut live = discord.live();
    let mut detected = discord.detected_game();
    let mut detecting = true;
    let mut quests: Vec<Quest> = Vec::new();
    let mut stream: Option<String> = None;
    let mut beating: HashMap<String, (Instant, Beat)> = HashMap::new();
    let mut look = tokio::time::interval(LOOK_EVERY);
    look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            list = lists.recv() => match list {
                Some(list) => quests = list.quests,
                None => return,
            },
            event = live.recv() => match event {
                Ok(Live::QuestStatus(status)) => {
                    if let Some((id, status)) = QuestStatus::parse(&status)
                        && let Some(quest) = quests.iter_mut().find(|quest| quest.id == id)
                    {
                        quest.status = Some(status);
                    }
                }
                Ok(Live::StreamUpdated { stream_key, .. }) if own(&discord, &stream_key) => {
                    stream = Some(stream_key);
                }
                Ok(Live::StreamEnded { stream_key, .. }) if stream.as_ref() == Some(&stream_key) => {
                    stream = None;
                }
                Ok(_) | Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => return,
            },
            changed = detected.changed(), if detecting => detecting = changed.is_ok(),
            // Only for the next heartbeat of a quest that has them: what
            // starts one is told above.
            _ = look.tick(), if !beating.is_empty() => {}
        }
        let game = detected
            .borrow()
            .as_ref()
            .filter(|_| detecting)
            .and_then(|activity| activity["application_id"].as_str().map(str::to_owned));
        let now = Instant::now();
        let due = beats(
            &quests,
            game.as_deref(),
            stream.as_deref(),
            crate::clock::now_ms(),
        );
        for (quest, beat) in &due {
            let last = beating.get(quest);
            if last.is_some_and(|(at, was)| was == beat && now.duration_since(*at) < BEAT_EVERY) {
                continue;
            }
            beating.insert(quest.clone(), (now, beat.clone()));
            send(&discord, &events, &mut quests, quest, beat, false).await;
        }
        // A last heartbeat for each whose game stopped or stream ended.
        let stopped: Vec<(String, Beat)> = beating
            .iter()
            .filter(|(quest, _)| !due.iter().any(|(id, _)| id == *quest))
            .map(|(quest, (_, beat))| (quest.clone(), beat.clone()))
            .collect();
        for (quest, beat) in stopped {
            beating.remove(&quest);
            send(&discord, &events, &mut quests, &quest, &beat, true).await;
        }
    }
}

/// Whether a stream key is this account's own stream.
fn own(discord: &Discord, key: &str) -> bool {
    let me = discord.snapshots().borrow().user_id.clone();
    me.is_some_and(|me| key.rsplit(':').next() == Some(me.as_str()))
}

async fn send(
    discord: &Discord,
    events: &UnboundedSender<Event>,
    quests: &mut [Quest],
    quest: &str,
    beat: &Beat,
    last: bool,
) {
    let (application, stream_key) = match beat {
        Beat::Play(application) => (Some(application.as_str()), None),
        Beat::Stream(key) => (None, Some(key.as_str())),
    };
    let answer = discord
        .quest_heartbeat(quest, application, stream_key, last)
        .await;
    let result = match answer {
        Ok(status) => {
            if let Some((id, status)) = QuestStatus::parse(&status) {
                if let Some(known) = quests.iter_mut().find(|known| known.id == id) {
                    known.status = Some(status.clone());
                }
                let _ = events.send(Event::Quests(QuestAnswer::Status { quest: id, status }));
            }
            Ok(())
        }
        Err(error) => {
            tracing::warn!(
                error = format!("{error:#}"),
                last,
                "a quest's heartbeat wasn't taken"
            );
            Err(format!("{error:#}"))
        }
    };
    let _ = events.send(Event::Quests(QuestAnswer::Beat {
        quest: quest.to_owned(),
        stream: matches!(beat, Beat::Stream(_)),
        last,
        result,
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn quest(id: &str, kind: &str, enrolled: bool, completed: bool) -> Quest {
        Quest::parse(&json!({
            "id": id,
            "config": {
                "expires_at": "2999-01-01T00:00:00+00:00",
                "application": {"id": "77"},
                "task_config_v2": {"join_operator": "or", "tasks": {
                    kind: {"type": kind, "target": 900, "applications": [{"id": "77"}]}
                }},
                "rewards_config": {"rewards": [], "platforms": [0]}
            },
            "user_status": {
                "quest_id": id,
                "enrolled_at": if enrolled { json!("2026-01-01T00:00:00+00:00") } else { json!(null) },
                "completed_at": if completed { json!("2026-01-01T00:20:00+00:00") } else { json!(null) },
                "progress": {}
            }
        }))
        .unwrap()
    }

    #[test]
    fn heartbeats_only_for_what_really_runs_here() {
        let quests = [
            quest("1", "PLAY_ON_DESKTOP", true, false),
            quest("2", "STREAM_ON_DESKTOP", true, false),
            quest("3", "PLAY_ON_DESKTOP", false, false),
            quest("4", "PLAY_ON_DESKTOP", true, true),
            quest("5", "WATCH_VIDEO", true, false),
            quest("6", "PLAY_ON_XBOX", true, false),
        ];
        let now = crate::clock::now_ms();
        // Nothing detected: no heartbeat, whatever is accepted.
        assert!(beats(&quests, None, Some("guild:1:2:3"), now).is_empty());
        // Another game: none.
        assert!(beats(&quests, Some("99"), None, now).is_empty());
        // The game runs: the accepted play quest, not the stream's
        // without a stream.
        assert_eq!(
            beats(&quests, Some("77"), None, now),
            [("1".to_owned(), Beat::Play("77".into()))]
        );
        // Streamed with Go Live too: the stream's as well.
        assert_eq!(
            beats(&quests, Some("77"), Some("guild:1:2:3"), now),
            [
                ("1".to_owned(), Beat::Play("77".into())),
                ("2".to_owned(), Beat::Stream("guild:1:2:3".into()))
            ]
        );
    }

    #[test]
    fn reads_claimed_quests() {
        let claimed = crate::quests::claimed(&json!({"quests": [{
            "id": "8", "config": {"messages": {"quest_name": "Q", "game_title": "G"},
                "assets": {"game_tile": "t.png"},
                "rewards": [{"type": 4, "name": "Orbs", "name_with_article": "700 Orbs", "asset": "o.png", "orb_quantity": 700}]},
            "user_status": {"claimed_at": "2026-01-01T00:00:00+00:00"}
        }]}));
        assert_eq!(claimed.len(), 1);
        assert_eq!(claimed[0].rewards[0].orbs, Some(700));
        assert!(claimed[0].claimed_ms.is_some());
    }
}
