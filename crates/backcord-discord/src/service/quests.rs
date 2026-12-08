//! Quests, as Discord's desktop client takes part in them: the account's
//! quests and those it claimed, accepting one, claiming its reward (showing
//! a captcha Discord asks for first), the code a reward gives, the progress
//! a video quest's video and a game played or streamed on this computer
//! report, and a quest dismissed from the Quest bar. See
//! https://docs.discord.food/resources/quests and docs/discord/quests.md.
//!
//! The answers are Discord's JSON as it sends them; the core reads them.

use std::sync::Arc;

use anyhow::{Context, Result};
use serde_json::{Value, json};
use tokio::sync::watch;

use super::Discord;

/// Where on Discord's desktop client the quests BACKCORD shows live: the
/// Quest Home's content type, which accepting and claiming name.
pub const QUEST_HOME_DESKTOP: u8 = 11;
/// The Quest bar's content type, which "Hide This" dismisses.
pub const QUEST_BAR: u8 = 1;

impl Discord {
    /// This account's quests, as `GET /quests/@me` lists them.
    pub async fn quests(&self) -> Result<Value> {
        self.api.quests().await
    }

    /// A quest's config alone, as `GET /quests/{id}` gives it: one of the
    /// quests this account is excluded from, which Questify tells of.
    pub async fn quest_config(&self, quest: &str) -> Result<Value> {
        self.api.quest_config(quest).await
    }

    /// The quests whose rewards this account claimed.
    pub async fn claimed_quests(&self) -> Result<Value> {
        self.api.claimed_quests().await
    }

    /// Accepts a quest from the Quest Home; its user status comes back.
    pub async fn enroll_quest(&self, quest: &str) -> Result<Value> {
        self.api.enroll_quest(quest, QUEST_HOME_DESKTOP).await
    }

    /// Claims a completed quest's reward for `platform`, showing each captcha
    /// Discord asks for first: `captcha` hears its page's address.
    pub async fn claim_quest_reward(
        &self,
        quest: &str,
        platform: u8,
        captcha: impl FnMut(&str),
    ) -> Result<Value> {
        let api = &self.api;
        crate::captcha::solving(
            |solved| async move {
                let solved = solved
                    .as_ref()
                    .map(|(captcha, solution)| (captcha, solution.as_str()));
                api.claim_quest_reward(quest, platform, QUEST_HOME_DESKTOP, solved)
                    .await
            },
            captcha,
        )
        .await
    }

    /// This account's Orbs, as the Quests window shows them.
    pub async fn orbs_balance(&self) -> Result<u64> {
        let answer = self.api.orbs_balance().await?;
        crate::shop::balance(&answer).context("Discord's answer had no Orbs balance")
    }

    /// The code a claimed quest's reward gave this account.
    pub async fn quest_reward_code(&self, quest: &str) -> Result<Value> {
        self.api.quest_reward_code(quest).await
    }

    /// Tells Discord the quest's game runs here (`application`) or is
    /// streamed with Go Live (`stream_key`), or with `terminal` that it
    /// stopped. Discord counts the time between heartbeats itself, up to two
    /// minutes at a time.
    pub async fn quest_heartbeat(
        &self,
        quest: &str,
        application: Option<&str>,
        stream_key: Option<&str>,
        terminal: bool,
    ) -> Result<Value> {
        let mut body = json!({"terminal": terminal});
        if let Some(key) = stream_key {
            body["stream_key"] = json!(key);
        }
        if let Some(application) = application {
            body["application_id"] = json!(application);
        }
        self.api.quest_heartbeat(quest, &body).await
    }

    /// How far into a video quest's video this account watched, in whole
    /// seconds.
    pub async fn quest_video_progress(&self, quest: &str, timestamp: u64) -> Result<Value> {
        self.api.quest_video_progress(quest, timestamp).await
    }

    /// Dismisses a quest from the Quest bar ("Hide This").
    pub async fn hide_quest(&self, quest: &str) -> Result<Value> {
        self.api.dismiss_quest_content(quest, QUEST_BAR).await
    }

    /// Whether Discord takes quest heartbeats from BACKCORD: they go with
    /// the desktop app's User-Agent (`client::quest_user_agent`), so it does.
    pub fn quest_heartbeats_taken(&self) -> bool {
        true
    }

    /// Questify's auto-complete: a video's progress without the video
    /// playing.
    pub async fn auto_quest_video_progress(&self, quest: &str, timestamp: u64) -> Result<Value> {
        self.quest_video_progress(quest, timestamp).await
    }

    /// Questify's auto-complete: a heartbeat without the game running.
    pub async fn auto_quest_heartbeat(
        &self,
        quest: &str,
        application: Option<&str>,
        stream_key: Option<&str>,
        terminal: bool,
    ) -> Result<Value> {
        self.quest_heartbeat(quest, application, stream_key, terminal)
            .await
    }

    /// The game BACKCORD's game detection finds running, as the activity it
    /// shares (`application_id` for a game Discord knows); none while
    /// sharing the game is off or none runs. A Custom Activity and Rich
    /// Presence never show here.
    pub fn detected_game(&self) -> watch::Receiver<Option<Arc<Value>>> {
        self.detected.clone()
    }
}
