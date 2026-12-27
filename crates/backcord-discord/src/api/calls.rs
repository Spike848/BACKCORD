//! Calls: ringing, streams, stages and the soundboard.

use super::*;

impl Api {
    /// Starts a stage on a stage channel with a topic, as its moderator,
    /// seen by the server's members alone (privacy level 2), and with
    /// `notify` telling @everyone it started (`send_start_notification`,
    /// which Mention @everyone allows). With an `event`, the server's
    /// scheduled event of that channel, Discord starts the event too.
    pub async fn create_stage_instance(
        &self,
        channel: &str,
        topic: &str,
        notify: bool,
        event: Option<&str>,
    ) -> Result<Value> {
        let mut body = json!({
            "channel_id": channel,
            "topic": topic,
            "privacy_level": 2,
            "send_start_notification": notify,
        });
        if let Some(event) = event {
            body["guild_scheduled_event_id"] = json!(event);
        }
        self.json(with_json(
            self.request(Method::POST, "/stage-instances"),
            &body,
        ))
        .await
    }

    /// Changes a live stage's topic.
    pub async fn edit_stage_instance(&self, channel: &str, topic: &str) -> Result<Value> {
        let path = format!("/stage-instances/{}", encode(channel));
        self.json(with_json(
            self.request(Method::PATCH, &path),
            &json!({"topic": topic}),
        ))
        .await
    }

    /// Ends a live stage, and with it the event it's of: Discord does both.
    pub async fn delete_stage_instance(&self, channel: &str) -> Result<()> {
        let path = format!("/stage-instances/{}", encode(channel));
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// Changes this account's voice state on a stage of `guild`: whether
    /// it's in the audience, and when it asked to speak.
    pub async fn modify_own_voice_state(&self, guild: &str, body: &Value) -> Result<()> {
        let path = format!("/guilds/{}/voice-states/@me", encode(guild));
        self.empty(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    /// Moves someone on a stage of `guild` to its speakers, inviting them,
    /// or to its audience, as a moderator.
    pub async fn modify_voice_state(&self, guild: &str, user: &str, body: &Value) -> Result<()> {
        let path = format!("/guilds/{}/voice-states/{}", encode(guild), encode(user));
        self.empty(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    /// Whether this account may ring the others in a DM, beyond calling them.
    pub async fn ringable(&self, channel: &str) -> Result<bool> {
        let path = format!("/channels/{channel}/call");
        let answer = self.json(self.request(Method::GET, &path)).await?;
        Ok(answer["ringable"].as_bool().unwrap_or(false))
    }

    /// Rings everyone in a DM or group DM call who isn't in it yet.
    pub async fn ring(&self, channel: &str) -> Result<()> {
        let path = format!("/channels/{channel}/call/ring");
        let body = json!({"recipients": null});
        self.empty(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Rings `recipients` alone for a DM or group DM call, as Discord's
    /// client does for someone added to a group while its call goes on.
    pub async fn ring_people(&self, channel: &str, recipients: &[String]) -> Result<()> {
        let path = format!("/channels/{channel}/call/ring");
        let body = json!({ "recipients": recipients });
        self.empty(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Stops ringing this account for a call, which declines it.
    pub async fn stop_ringing(&self, channel: &str, me: &str) -> Result<()> {
        let path = format!("/channels/{channel}/call/stop-ringing");
        let body = json!({"recipients": [me]});
        self.empty(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Shows `thumbnail`, a JPEG as a data URI, as the preview of this
    /// account's live stream, as Discord's client does every few minutes.
    pub async fn stream_preview(&self, stream_key: &str, thumbnail: &str) -> Result<()> {
        let path = format!("/streams/{stream_key}/preview");
        let body = json!({"thumbnail": thumbnail});
        self.empty(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Tells this account's friends in the stream's server, those who want
    /// stream notifications, that it went live, as Discord's client does when
    /// "Notify my friends in the server" is ticked. Only the streamer, and only
    /// in a server.
    pub async fn notify_stream(&self, stream_key: &str) -> Result<()> {
        let path = format!("/streams/{stream_key}/notify");
        self.empty(self.request(Method::POST, &path)).await
    }

    /// The address of someone's live stream's preview, as Discord's client
    /// asks for it beside their profile: `{url}`; none before the first.
    pub async fn stream_preview_url(&self, stream_key: &str) -> Result<Option<String>> {
        let version = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_millis());
        let path = format!("/streams/{stream_key}/preview?version={version}");
        let answer = self.json(self.request(Method::GET, &path)).await?;
        Ok(answer["url"].as_str().map(String::from))
    }

    /// Discord's own soundboard sounds, which every account may play.
    pub async fn default_soundboard_sounds(&self) -> Result<Vec<crate::soundboard::Sound>> {
        let sounds = self
            .json(self.request(Method::GET, "/soundboard-default-sounds"))
            .await?;
        Ok(crate::soundboard::parse_all(&sounds))
    }

    /// The server `guild`'s most played sounds, by id, the best ranked
    /// first; see [`crate::soundboard::parse_top`].
    pub async fn top_soundboard_sounds(&self, guild: &str) -> Result<Vec<String>> {
        let path = format!("/guilds/{guild}/top-soundboard-sounds");
        let top = self.json(self.request(Method::GET, &path)).await?;
        Ok(crate::soundboard::parse_top(&top))
    }

    /// Plays `sound` in the call `channel`, as Discord's client does: with
    /// its emoji, and its server unless it's one of Discord's own. Discord
    /// sends everyone there VOICE_CHANNEL_EFFECT_SEND, and plays nothing
    /// itself.
    pub async fn send_soundboard_sound(
        &self,
        channel: &str,
        sound: &crate::soundboard::Sound,
    ) -> Result<()> {
        let path = format!("/channels/{channel}/send-soundboard-sound");
        let mut body = json!({
            "sound_id": sound.id,
            "emoji_id": sound.emoji_id,
            "emoji_name": sound.emoji_name,
        });
        if let Some(guild) = &sound.guild {
            body["source_guild_id"] = json!(guild);
        }
        self.empty(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Plays this account's join sound, which its settings name, for the
    /// call `channel` it just joined, with one of Discord's emoji
    /// animations, as Discord's client does: premium animations 10 to 15.
    pub async fn custom_call_sound(&self, channel: &str, animation: u32) -> Result<()> {
        let path = format!("/channels/{channel}/custom-call-sounds");
        let body = json!({"animation_type": 0, "animation_id": animation});
        self.empty(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Sends an emoji to everyone in the call `channel`, which this account
    /// is in, unmuted by the server and undeafened: Discord sends them
    /// VOICE_CHANNEL_EFFECT_SEND. `animation_type` is 0 for Nitro's, whose
    /// `animation_id` picks one of 0 to 20, or 1 for the standard one.
    pub async fn voice_channel_effect(
        &self,
        channel: &str,
        emoji_id: Option<&str>,
        emoji_name: &str,
        animation_type: u32,
        animation_id: u32,
    ) -> Result<()> {
        let path = format!("/channels/{channel}/voice-channel-effects");
        let body = json!({
            "emoji_id": emoji_id,
            "emoji_name": emoji_name,
            "animation_type": animation_type,
            "animation_id": animation_id,
        });
        self.empty(with_json(self.request(Method::POST, &path), &body))
            .await
    }
}
