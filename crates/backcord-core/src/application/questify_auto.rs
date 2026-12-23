//! Questify's auto-complete (off by default): progress reported to Discord
//! without being made. Each tick (every five seconds while it's on) looks at
//! the accepted, unfinished quests: a video quest gets `video-progress` a
//! few seconds further on, never ahead of the time since it was accepted by
//! more than Discord lets through; a quest played on the desktop gets a
//! heartbeat each minute with its game's application, and one played in an
//! Activity a heartbeat with a call's stream key. Streamed quests are left
//! alone: they need a real Go Live stream's key.

use std::collections::HashMap;

use super::*;
use crate::quests::{Quest, QuestAsk, QuestTask, TaskKind};

/// How many seconds of video each report adds.
const VIDEO_STEP: u64 = 7;
/// How far past the time since the quest was accepted a video's progress
/// may go, in seconds.
const VIDEO_AHEAD: u64 = 10;
/// How often a played quest's heartbeat goes, within the two minutes
/// Discord counts at once.
const BEAT_EVERY_MS: u64 = 60_000;

/// What auto-complete has sent, by quest.
#[derive(Clone, Debug, Default)]
pub struct AutoComplete {
    pub on: bool,
    /// The last video timestamp reported.
    sent: HashMap<String, u64>,
    /// When the last heartbeat went, or a video report failed, in Unix
    /// milliseconds.
    beats: HashMap<String, u64>,
}

impl AutoComplete {
    /// Discord didn't take a quest's last video report: the next starts from
    /// what Discord has, after a heartbeat's wait.
    pub(super) fn video_failed(&mut self, quest: &str) {
        if self.sent.remove(quest).is_some() {
            self.beats.insert(quest.to_owned(), crate::clock::now_ms());
        }
    }

    /// Whether a quest's last heartbeat, or failed video report, is too
    /// recent for another.
    fn waits(&self, quest: &str, now: u64) -> bool {
        self.beats
            .get(quest)
            .is_some_and(|at| now.saturating_sub(*at) < BEAT_EVERY_MS)
    }
}

impl Application {
    /// Questify's auto-complete turned on or off.
    pub(super) fn questify_auto_set(&mut self, on: bool) {
        let auto = &mut self.state.quests.auto;
        if auto.on != on {
            *auto = AutoComplete {
                on,
                ..AutoComplete::default()
            };
        }
    }

    /// The reports due now.
    pub(super) fn questify_auto_tick(&mut self) -> Vec<Effect> {
        if self.state.preview || !self.state.quests.auto.on {
            return vec![];
        }
        let now = crate::clock::now_ms();
        let channel = self.auto_channel();
        let page = &mut self.state.quests;
        let Some(list) = &page.list.value else {
            return vec![];
        };
        let mut asks = Vec::new();
        for quest in &list.quests {
            if !quest.accepted() || quest.completed() || quest.expired(now) {
                continue;
            }
            let (Some(status), Some(task)) = (&quest.status, auto_task(quest)) else {
                continue;
            };
            let done = status.value(&task.key);
            if done >= task.target {
                continue;
            }
            match task.kind {
                TaskKind::WatchVideo | TaskKind::WatchVideoOnMobile => {
                    if page.auto.waits(&quest.id, now) {
                        continue;
                    }
                    let enrolled = status.enrolled_ms.unwrap_or(now);
                    let allowed = now.saturating_sub(enrolled) / 1000 + VIDEO_AHEAD;
                    let from = done.max(page.auto.sent.get(&quest.id).copied().unwrap_or(0));
                    let timestamp = (from + VIDEO_STEP).min(task.target).min(allowed);
                    if timestamp <= from {
                        continue;
                    }
                    page.auto.sent.insert(quest.id.clone(), timestamp);
                    asks.push(QuestAsk::AutoVideoProgress {
                        quest: quest.id.clone(),
                        timestamp,
                    });
                }
                TaskKind::PlayOnDesktop | TaskKind::PlayActivity => {
                    if page.auto.waits(&quest.id, now) {
                        continue;
                    }
                    let (application, stream_key) = if task.kind == TaskKind::PlayOnDesktop {
                        let Some(application) = task
                            .applications
                            .first()
                            .cloned()
                            .or_else(|| quest.application.clone())
                        else {
                            continue;
                        };
                        (Some(application), None)
                    } else {
                        let Some(channel) = &channel else {
                            continue;
                        };
                        (None, Some(format!("call:{channel}:1")))
                    };
                    page.auto.beats.insert(quest.id.clone(), now);
                    asks.push(QuestAsk::AutoHeartbeat {
                        quest: quest.id.clone(),
                        application,
                        stream_key,
                        terminal: false,
                    });
                }
                _ => {}
            }
        }
        asks.into_iter()
            .map(|ask| Effect::Backend(Command::Discord(DiscordCommand::Quests(ask))))
            .collect()
    }

    /// A Discord channel for an Activity's stream key: the call's, else any
    /// listed channel's.
    fn auto_channel(&self) -> Option<String> {
        self.state
            .voice
            .room
            .iter()
            .chain(self.state.rooms.iter().map(|room| &room.id))
            .filter_map(|id| id.strip_prefix("discord:")?.split_once(':'))
            .map(|(_, channel)| channel)
            .find(|channel| {
                !channel.is_empty() && channel.bytes().all(|byte| byte.is_ascii_digit())
            })
            .map(str::to_owned)
    }
}

/// The task auto-complete can report: a video, or a game played.
fn auto_task(quest: &Quest) -> Option<&QuestTask> {
    quest.tasks.iter().find(|task| {
        matches!(
            task.kind,
            TaskKind::WatchVideo
                | TaskKind::WatchVideoOnMobile
                | TaskKind::PlayOnDesktop
                | TaskKind::PlayActivity
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_video_report_starts_again_from_what_discord_has() {
        let mut auto = AutoComplete::default();
        auto.video_failed("1");
        assert!(auto.beats.is_empty(), "none of auto-complete's went");
        auto.sent.insert("1".into(), 21);
        auto.video_failed("1");
        assert!(auto.sent.is_empty());
        let now = crate::clock::now_ms();
        assert!(auto.waits("1", now) && !auto.waits("1", now + BEAT_EVERY_MS));
    }
}
