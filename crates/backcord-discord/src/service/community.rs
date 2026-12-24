//! A server's Community pages and gates, as its settings and its members
//! use them: the widget, the server template, Community's Welcome Screen
//! and onboarding, the Server Guide, and an application to join. Discord's
//! answers are given as it sends them, for the window's core to read. See
//! docs/discord/server-settings.md.

use anyhow::Result;
use serde_json::{Value, json};

use super::Discord;

/// Discord's code for a server without a form for new members.
const NO_MEMBER_FORM: u64 = 10068;

impl Discord {
    /// A server's widget settings, `{enabled, channel_id}`.
    pub async fn guild_widget(&self, guild: &str) -> Result<Value> {
        self.api.guild_widget(guild).await
    }

    /// Sets a server's widget: on or off, and the channel its invite is to.
    pub async fn save_guild_widget(
        &self,
        guild: &str,
        enabled: bool,
        channel: Option<&str>,
    ) -> Result<Value> {
        let body = json!({"enabled": enabled, "channel_id": channel});
        self.api.modify_guild_widget(guild, &body).await
    }

    /// A server's templates.
    pub async fn guild_templates(&self, guild: &str) -> Result<Value> {
        self.api.guild_templates(guild).await
    }

    /// Makes a server's template, with its title and description, giving
    /// it as Discord answers.
    pub async fn create_guild_template(
        &self,
        guild: &str,
        name: &str,
        description: &str,
    ) -> Result<Value> {
        let body = json!({"name": name, "description": description});
        self.api.create_guild_template(guild, &body).await
    }

    /// Changes a template's title and description.
    pub async fn edit_guild_template(
        &self,
        guild: &str,
        code: &str,
        name: &str,
        description: &str,
    ) -> Result<()> {
        let body = json!({"name": name, "description": description});
        self.api
            .modify_guild_template(guild, code, &body)
            .await
            .map(drop)
    }

    pub async fn sync_guild_template(&self, guild: &str, code: &str) -> Result<()> {
        self.api.sync_guild_template(guild, code).await.map(drop)
    }

    pub async fn delete_guild_template(&self, guild: &str, code: &str) -> Result<()> {
        self.api.delete_guild_template(guild, code).await
    }

    /// A server's Welcome Screen.
    pub async fn welcome_screen(&self, guild: &str) -> Result<Value> {
        self.api.welcome_screen(guild).await
    }

    pub async fn save_welcome_screen(&self, guild: &str, body: &Value) -> Result<Value> {
        self.api.modify_welcome_screen(guild, body).await
    }

    /// A server's form for new members as its settings edit it, `null` when
    /// it has none.
    pub async fn member_form(&self, guild: &str) -> Result<Value> {
        match self.api.member_verification(guild).await {
            Err(error) if crate::api::code(&error) == Some(NO_MEMBER_FORM) => Ok(Value::Null),
            answer => answer,
        }
    }

    pub async fn save_member_form(&self, guild: &str, body: &Value) -> Result<Value> {
        self.api.modify_member_verification(guild, body).await
    }

    /// A server's onboarding as its settings edit it.
    pub async fn onboarding_setup(&self, guild: &str) -> Result<Value> {
        self.api.onboarding(guild).await
    }

    pub async fn save_onboarding(&self, guild: &str, body: &Value) -> Result<Value> {
        self.api.modify_onboarding(guild, body).await
    }

    /// A server's Server Guide and this account's progress through its
    /// tasks, each `null` when it has none; a failed progress reads as none.
    pub async fn server_guide(&self, guild: &str) -> Result<(Value, Value)> {
        let (guide, progress) = tokio::join!(
            self.api.new_member_welcome(guild),
            self.api.new_member_actions(guild)
        );
        Ok((guide?, progress.unwrap_or(Value::Null)))
    }

    /// Marks one of a Server Guide's tasks done, by its channel.
    pub async fn complete_guide_task(&self, guild: &str, channel: &str) -> Result<()> {
        self.api.complete_new_member_action(guild, channel).await
    }

    /// The @everyone role's permissions, as a server's guild object has
    /// them.
    pub async fn everyone_permissions(&self, guild: &str) -> Result<u64> {
        let answer = self.api.guild(guild).await?;
        let everyone = answer["roles"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|role| role["id"].as_str() == Some(guild));
        Ok(everyone
            .and_then(|role| role["permissions"].as_str())
            .and_then(|bits| bits.parse().ok())
            .unwrap_or_default())
    }

    /// Takes Discord's risky permissions from @everyone, as Enable
    /// Community's "Disable risky permissions for @everyone" does:
    /// Administrator, Manage Server, Manage Channels, Manage Roles, Kick
    /// Members, Ban Members, Manage Messages and Mention @everyone.
    pub async fn remove_risky_permissions(&self, guild: &str) -> Result<()> {
        const RISKY: u64 = 1 << 1 | 1 << 2 | 1 << 3 | 1 << 4 | 1 << 5 | 1 << 13 | 1 << 17 | 1 << 28;
        let held = self.everyone_permissions(guild).await?;
        if held & RISKY == 0 {
            return Ok(());
        }
        let body = json!({"permissions": (held & !RISKY).to_string()});
        self.api.modify_role(guild, guild, &body).await.map(drop)
    }

    /// Withdraws this account's application to join a server.
    pub async fn withdraw_join_request(&self, guild: &str) -> Result<()> {
        self.api.withdraw_join_request(guild).await
    }
}
