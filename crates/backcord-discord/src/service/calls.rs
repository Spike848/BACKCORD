//! Joining calls and what goes on in them: streams, stages, the soundboard.

use super::*;

/// The most profile effects kept: a few cards' worth.
pub(super) const EFFECTS: usize = 8;

impl Discord {
    /// Rings the others in a DM or group DM call this account started, as
    /// Discord's client does: in a DM, a friend at once, and anyone else only
    /// if Discord says they may be rung. Returns whether it rang.
    pub async fn ring(&self, channel: &str) -> Result<bool> {
        let stranger = {
            let snapshot = self.snapshots.borrow();
            snapshot
                .conversations
                .iter()
                .find(|conversation| conversation.id == channel)
                .and_then(|conversation| conversation.person.clone())
                .is_some_and(|person| !snapshot.friends.contains(&person))
        };
        if stranger && !self.api.ringable(channel).await? {
            return Ok(false);
        }
        self.api.ring(channel).await?;
        Ok(true)
    }

    /// Rings `users` for the call going on in a group DM they were added to.
    pub async fn ring_people(&self, channel: &str, users: &[String]) -> Result<()> {
        self.api.ring_people(channel, users).await
    }

    /// Starts a stage on `channel` of `guild` with `topic`, as its
    /// moderator, and makes this account one of its speakers, as Discord's
    /// client does; `notify` tells @everyone it started, and `event` is the
    /// scheduled event it starts, by its id.
    pub async fn start_stage(
        &self,
        guild: &str,
        channel: &str,
        topic: &str,
        notify: bool,
        event: Option<&str>,
    ) -> Result<()> {
        self.api
            .create_stage_instance(channel, topic, notify, event)
            .await?;
        self.become_speaker(guild, channel).await
    }

    /// Changes a live stage's topic.
    pub async fn edit_stage_topic(&self, channel: &str, topic: &str) -> Result<()> {
        self.api.edit_stage_instance(channel, topic).await.map(drop)
    }

    /// Ends a live stage.
    pub async fn end_stage(&self, channel: &str) -> Result<()> {
        self.api.delete_stage_instance(channel).await
    }

    /// Asks to speak on the stage this account is in the audience of, now,
    /// or lowers the hand.
    pub async fn request_to_speak(&self, guild: &str, channel: &str, raise: bool) -> Result<()> {
        let at =
            raise.then(|| chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
        let body = json!({"channel_id": channel, "request_to_speak_timestamp": at});
        self.api.modify_own_voice_state(guild, &body).await
    }

    /// Makes this account a speaker on the stage it's in: accepting an
    /// invitation to speak, or as a moderator.
    pub async fn become_speaker(&self, guild: &str, channel: &str) -> Result<()> {
        let body = json!({
            "channel_id": channel,
            "suppress": false,
            "request_to_speak_timestamp": null,
        });
        self.api.modify_own_voice_state(guild, &body).await
    }

    /// Moves this account to the audience of the stage it's in, or declines
    /// an invitation to speak.
    pub async fn move_to_audience(&self, guild: &str, channel: &str) -> Result<()> {
        let body = json!({"channel_id": channel, "suppress": true});
        self.api.modify_own_voice_state(guild, &body).await
    }

    /// Invites someone in a stage's audience to speak, or moves a speaker
    /// to the audience, as its moderator.
    pub async fn set_speaker(
        &self,
        guild: &str,
        channel: &str,
        user: &str,
        speak: bool,
    ) -> Result<()> {
        let body = json!({"channel_id": channel, "suppress": !speak});
        self.api.modify_voice_state(guild, user, &body).await
    }

    /// Chooses the key a call about to connect shows in end-to-end
    /// encryption; see [`crate::dave_keys`].
    pub async fn prepare_dave_key(&self) {
        let user = self.snapshots.borrow().user_id.clone();
        crate::dave_keys::prepare(self.api.clone(), user).await;
    }

    /// Asks Discord to join a voice channel, muted, and waits for the voice
    /// server it assigns.
    pub async fn join(&self, guild: &str, channel: &str) -> Result<VoiceServer> {
        self.join_as(guild, channel, (true, false)).await
    }

    /// Joins a voice channel muted, and deafened, or not from the first: said
    /// a moment after joining, it names the channel again, which takes the
    /// account back out of one a bot has just moved it to.
    pub async fn join_as(
        &self,
        guild: &str,
        channel: &str,
        (mute, deaf): (bool, bool),
    ) -> Result<VoiceServer> {
        let (reply, answer) = oneshot::channel();
        self.requests
            .send(Request::Join {
                guild: guild.into(),
                channel: channel.into(),
                mute,
                deaf,
                reply,
            })
            .map_err(|_| anyhow!("Discord isn't connected. Restart BACKCORD and try again."))?;
        answer
            .await
            .map_err(|_| anyhow!("Discord disconnected while joining voice."))?
    }

    pub fn leave(&self, guild: &str) {
        let _ = self.requests.send(Request::Leave {
            guild: guild.into(),
        });
    }

    /// Shows others whether this account is muted or deafened, and whether
    /// its camera is on.
    pub fn set_self(&self, guild: &str, channel: &str, mute: bool, deaf: bool, video: bool) {
        let _ = self.requests.send(Request::SelfState {
            guild: guild.into(),
            channel: channel.into(),
            mute,
            deaf,
            video,
        });
    }

    /// Starts sharing to the voice channel this account is in, and waits for
    /// the server Discord assigns the stream.
    pub async fn go_live(&self, guild: &str, channel: &str) -> Result<StreamServer> {
        let (reply, answer) = oneshot::channel();
        self.requests
            .send(Request::GoLive {
                guild: guild.into(),
                channel: channel.into(),
                reply,
            })
            .map_err(|_| anyhow!("Discord isn't connected. Restart BACKCORD and try again."))?;
        answer
            .await
            .map_err(|_| anyhow!("Discord disconnected while starting the stream."))?
    }

    /// Starts watching a stream in the voice channel this account is in.
    pub async fn watch(&self, stream_key: &str) -> Result<StreamServer> {
        let (reply, answer) = oneshot::channel();
        self.requests
            .send(Request::Watch {
                stream_key: stream_key.into(),
                reply,
            })
            .map_err(|_| anyhow!("Discord isn't connected. Restart BACKCORD and try again."))?;
        answer
            .await
            .map_err(|_| anyhow!("Discord disconnected while opening the stream."))?
    }

    /// Ends this account's stream, or stops watching someone else's.
    pub fn end_stream(&self, stream_key: &str) {
        let _ = self.requests.send(Request::EndStream {
            stream_key: stream_key.into(),
        });
    }

    pub fn pause_stream(&self, stream_key: &str, paused: bool) {
        let _ = self.requests.send(Request::PauseStream {
            stream_key: stream_key.into(),
            paused,
        });
    }

    /// Asks for these servers' soundboard sounds, which come as
    /// [`Live::SoundboardSounds`], one for each.
    pub fn request_soundboard(&self, guilds: Vec<String>) {
        if !guilds.is_empty() {
            let _ = self.requests.send(Request::Soundboard { guilds });
        }
    }

    /// Discord's own soundboard sounds, asked for the first time only.
    pub async fn default_sounds(&self) -> Result<Arc<[soundboard::Sound]>> {
        let mut kept = self.default_sounds.lock().await;
        if let Some(sounds) = kept.as_ref() {
            return Ok(sounds.clone());
        }
        let sounds: Arc<[soundboard::Sound]> = self.api.default_soundboard_sounds().await?.into();
        *kept = Some(sounds.clone());
        Ok(sounds)
    }

    /// The server `guild`'s most played sounds, by id, the best ranked
    /// first: its soundboard's "Top Sounds in {guildName}".
    pub async fn top_sounds(&self, guild: &str) -> Result<Vec<String>> {
        self.api.top_soundboard_sounds(guild).await
    }

    /// Plays `sound` for everyone in the call `channel`; see
    /// [`Api::send_soundboard_sound`].
    pub async fn send_sound(&self, channel: &str, sound: &soundboard::Sound) -> Result<()> {
        self.api.send_soundboard_sound(channel, sound).await
    }

    /// The account's favourite sounds, in the order the picker shows them.
    pub async fn favorite_sounds(&self) -> Result<Vec<String>> {
        let settings = self.api.frecency_settings().await?;
        Ok(soundboard::read_favorites(&settings).unwrap_or_default())
    }

    /// The account's favourite sounds, as [`Self::favorite_sounds`], and
    /// those it played and how often, as Discord's client counts them for
    /// its suggestions, from one request.
    pub async fn sound_frecency(
        &self,
    ) -> Result<(Vec<String>, Vec<(String, crate::frecency::Uses)>)> {
        let settings = self.api.frecency_settings().await?;
        Ok((
            soundboard::read_favorites(&settings).unwrap_or_default(),
            soundboard::read_played(&settings).unwrap_or_default(),
        ))
    }

    /// Counts a play of the sound `id` in the account's
    /// `played_sound_frecency`, as Discord's client does, for every client's
    /// suggestions: the settings are read, the play counted and the whole
    /// field written back. One count at a time, so none is lost. The
    /// sounds played, counted, come back in USER_SETTINGS_PROTO_UPDATE.
    pub async fn count_sound_play(&self, id: &str) -> Result<()> {
        let _one = self.sound_plays.lock().await;
        let settings = self.api.frecency_settings().await?;
        let mut played = soundboard::read_played(&settings).unwrap_or_default();
        soundboard::count_play(&mut played, id, now_ms());
        self.api
            .set_frecency_settings(&soundboard::write_played(&played))
            .await
    }

    /// Sends an emoji in the call `channel` for everyone there, a custom
    /// one by its id; see [`Api::voice_channel_effect`]. With Nitro it
    /// takes one of Discord's fun animations at random, as Discord's
    /// client does, else the standard one.
    pub async fn send_voice_effect(
        &self,
        channel: &str,
        emoji_id: Option<&str>,
        emoji_name: &str,
        nitro: bool,
    ) -> Result<()> {
        let (animation_type, animation_id) = if nitro {
            (
                soundboard::ANIMATION_PREMIUM,
                rand::random_range(0..=soundboard::LAST_PREMIUM_ANIMATION),
            )
        } else {
            (soundboard::ANIMATION_BASIC, 0)
        };
        self.api
            .voice_channel_effect(channel, emoji_id, emoji_name, animation_type, animation_id)
            .await
    }

    /// Keeps `favorites` as the account's favourite sounds, in place of
    /// the old.
    pub async fn set_favorite_sounds(&self, favorites: &[String]) -> Result<()> {
        self.api
            .set_frecency_settings(&soundboard::write_favorites(favorites))
            .await
    }

    /// Game Mentions: the games Discord's game search finds for `query`, as
    /// it answers: `[{id, name, icon}]`.
    pub async fn reply_extras_game_search(&self, query: &str) -> Result<Value> {
        self.api.games_autocomplete(query).await
    }

    /// Game Mentions: the games with these ids, at most
    /// [`crate::widgets::GAMES_AT_ONCE`], as Discord answers: each with its
    /// summary, companies and websites; those it doesn't know left out.
    pub async fn game_mentions(&self, ids: &[&str]) -> Result<Value> {
        self.api.games(ids).await
    }

    /// Change HypeSquad: joins the house (1 Bravery, 2 Brilliance, 3
    /// Balance) or leaves HypeSquad for none.
    pub async fn set_hypesquad(&self, house: Option<u8>) -> Result<()> {
        self.api.set_hypesquad(house).await
    }

    /// Developer Portal's requests (`developer_tools`): the account's applications,
    /// their bots and its teams, on the developer portal's own routes
    /// (`developer_portal_paths`); any other is refused. When Discord holds one back for
    /// two-factor authentication, it asks as Discord's client does.
    pub async fn developer_tools_dev(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value> {
        anyhow::ensure!(
            crate::developer_portal_paths::allowed(method, path),
            "not a request Developer Portal makes"
        );
        self.stepping_up(|| self.api.developer_tools_dev(method, path, body))
            .await
    }

    /// The "channel_extras" plug-ins' reads: a channel's conversation summaries,
    /// a server's profile, its Server Hub and its widgets' data, and games'
    /// names. Any other path is refused, so the window can't ask Discord
    /// for anything else this way.
    pub async fn channel_extras_read(&self, path: &str) -> Result<Value> {
        anyhow::ensure!(
            crate::channel_extras_paths::allowed(path),
            "not a path these plug-ins read"
        );
        self.api.channel_extras_read(path).await
    }

    /// Sets which reactions to this account's messages notify it, for every
    /// client of the account: `settings::REACTIONS_ALL`, `REACTIONS_ONLY_DMS`
    /// or `REACTIONS_NEVER`. The settings come back in
    /// USER_SETTINGS_PROTO_UPDATE.
    pub async fn set_reaction_notifications(&self, kind: u8) -> Result<()> {
        let _turn = self.settings_writes.lock().await;
        let current = self.api.user_settings().await?;
        self.api
            .set_user_settings(&settings::write_reaction_notifications(&current, kind))
            .await
    }

    /// Sets how loud the soundboard plays, from 0 to 100, for every client
    /// of the account. The settings come back in USER_SETTINGS_PROTO_UPDATE.
    pub async fn set_soundboard_volume(&self, volume: f32) -> Result<()> {
        let _turn = self.settings_writes.lock().await;
        let current = self.api.user_settings().await?;
        self.api
            .set_user_settings(&soundboard::write_volume(&current, volume))
            .await
    }

    /// Hides this account's stream previews, or shows them again, for every
    /// client of the account (`disable_stream_previews`). The settings come
    /// back in USER_SETTINGS_PROTO_UPDATE.
    pub async fn set_stream_previews_hidden(&self, hidden: bool) -> Result<()> {
        let _turn = self.settings_writes.lock().await;
        let current = self.api.user_settings().await?;
        self.api
            .set_user_settings(&settings::write_stream_previews_hidden(&current, hidden))
            .await
    }

    /// Allows this account's voice in Clips, or not, for every client of the
    /// account (`clips.allow_voice_recording`). The settings come back in
    /// USER_SETTINGS_PROTO_UPDATE.
    pub async fn set_clips_voice_allowed(&self, allowed: bool) -> Result<()> {
        let _turn = self.settings_writes.lock().await;
        let current = self.api.user_settings().await?;
        self.api
            .set_user_settings(&settings::write_clips_voice_allowed(&current, allowed))
            .await
    }

    /// Sets the sound that plays as this account joins a voice channel of
    /// `server`, or of any server without one of its own, or takes it away.
    /// `sound` is its id and its own server's, none for Discord's own.
    pub async fn set_join_sound(
        &self,
        server: Option<&str>,
        sound: Option<(&str, Option<&str>)>,
    ) -> Result<()> {
        let _turn = self.settings_writes.lock().await;
        let current = self.api.user_settings().await?;
        self.api
            .set_user_settings(&soundboard::write_join_sound(&current, server, sound))
            .await
    }

    /// Has Discord play this account's join sound for the others in the
    /// call `channel`; see [`Api::custom_call_sound`].
    pub async fn play_join_sound(&self, channel: &str) -> Result<()> {
        let animation = rand::random_range(10..=15);
        self.api.custom_call_sound(channel, animation).await
    }

    /// A sound's file, MP3 or Ogg, at once rather than behind the pictures
    /// queued: it plays as soon as it's here.
    pub async fn sound_file(&self, id: &str) -> Result<Vec<u8>> {
        self.api
            .download_now(&soundboard::file(id), SOUND_FILE_LIMIT)
            .await
    }
}
