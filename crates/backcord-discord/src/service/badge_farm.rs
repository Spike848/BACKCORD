//! BadgeFarmer's requests; see `crate::badge_farm`.

use std::sync::Arc;

use anyhow::{Context, Result, bail};
use serde_json::json;

use super::Discord;
use crate::badge_farm::{FarmGame, GAMES, ScienceEvent, TOKEN, TOKEN_AGE, events};

impl Discord {
    /// The games of Discord's list with a Windows executable, read once a
    /// run.
    pub async fn farm_games(&self) -> Result<Arc<Vec<FarmGame>>> {
        if let Some(games) = GAMES.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            return Ok(games);
        }
        let games = Arc::new(crate::game_detection::windows_games(&self.api).await?);
        if games.is_empty() {
            bail!("Discord's game list came empty.");
        }
        *GAMES.lock().unwrap_or_else(|e| e.into_inner()) = Some(games.clone());
        Ok(games)
    }

    /// This account's badges, as Discord's badge directory lists them.
    pub async fn farm_badges(&self) -> Result<Vec<crate::badges::Badge>> {
        let answer = self.api.my_badges().await?;
        crate::badges::parse(&answer).context("Discord's answer had no badges")
    }

    /// Sends `sent` to `/science` for `user` (this account's id) whose
    /// status shows as `status`.
    pub async fn farm_science(
        &self,
        user: &str,
        status: &str,
        sent: &[ScienceEvent],
    ) -> Result<()> {
        let token = self.analytics_token(user).await?;
        let body = json!({
            "token": token,
            "events": events(user, status, &crate::client::properties(), sent),
        });
        let result = self.api.science(&body).await;
        if result.is_err() {
            // A refused token is asked for again next time.
            *TOKEN.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
        result
    }

    async fn analytics_token(&self, user: &str) -> Result<String> {
        if let Some((known, token, at)) = TOKEN.lock().unwrap_or_else(|e| e.into_inner()).clone()
            && known == user
            && at.elapsed() < TOKEN_AGE
        {
            return Ok(token);
        }
        let answer = self.api.analytics_token().await?;
        let Some(token) = answer["analytics_token"]
            .as_str()
            .filter(|token| !token.is_empty())
        else {
            bail!(
                "Discord gave no analytics token: turn on \"Use data to personalize my Discord experience\" in Data & Privacy."
            );
        };
        if answer["id"].as_str() != Some(user) {
            bail!("The account changed meanwhile: start again.");
        }
        *TOKEN.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((user.to_owned(), token.to_owned(), std::time::Instant::now()));
        Ok(token.to_owned())
    }
}
