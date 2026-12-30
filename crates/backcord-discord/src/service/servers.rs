//! Running a server: its settings, roles, members, bans, webhooks and sounds.

use super::*;

/// A server's webhook, as Discord's Integrations lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Webhook {
    pub id: String,
    pub name: String,
    /// The channel it posts in.
    pub channel: String,
    /// 1 for an incoming webhook, 2 for a followed channel's, 3 for an
    /// app's.
    pub kind: u8,
    /// The link that posts with it, for an incoming one.
    pub url: Option<String>,
    /// Its avatar's address, or the default one Discord gives it.
    pub avatar: String,
    /// Who made it, by the name Discord shows.
    pub creator: Option<String>,
    /// When it was made, in Unix milliseconds, from its id.
    pub created_ms: u64,
    /// A followed channel's: the server and the announcement channel it
    /// brings posts from, by name.
    pub source_guild: Option<String>,
    pub source_channel: Option<String>,
}

impl Webhook {
    fn of(hook: &Value) -> Option<Self> {
        let id = hook["id"].as_str()?.to_owned();
        let url = hook["url"].as_str().map(str::to_owned).or_else(|| {
            hook["token"]
                .as_str()
                .map(|token| format!("https://discord.com/api/webhooks/{id}/{token}"))
        });
        let user = &hook["user"];
        Some(Self {
            created_ms: id
                .parse::<u64>()
                .map(|id| (id >> 22) + 1_420_070_400_000)
                .unwrap_or_default(),
            name: hook["name"].as_str().unwrap_or_default().to_owned(),
            channel: hook["channel_id"].as_str().unwrap_or_default().to_owned(),
            kind: hook["type"]
                .as_u64()
                .and_then(|kind| u8::try_from(kind).ok())
                .unwrap_or(1),
            url,
            avatar: ready::avatar(&id, hook["avatar"].as_str()),
            creator: user["global_name"]
                .as_str()
                .or_else(|| user["username"].as_str())
                .map(str::to_owned),
            source_guild: hook["source_guild"]["name"].as_str().map(str::to_owned),
            source_channel: hook["source_channel"]["name"].as_str().map(str::to_owned),
            id,
        })
    }
}

/// An application to join a server, as Review Applications lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JoinRequest {
    pub id: String,
    pub user_id: String,
    /// The name Discord shows for them.
    pub user: String,
    pub username: String,
    /// Their avatar's address.
    pub avatar: String,
    /// When they applied, in Unix milliseconds.
    pub created_ms: u64,
    /// Their answers to the server's questions: each question and answer.
    pub answers: Vec<(String, String)>,
    pub rejection_reason: Option<String>,
    /// When it was approved or rejected, in Unix milliseconds, 0 while it
    /// waits, and by whom.
    pub reviewed_ms: u64,
    pub reviewed_by: Option<String>,
}

impl JoinRequest {
    pub(crate) fn of(request: &Value) -> Option<Self> {
        let user = &request["user"];
        let answers = request["form_responses"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|field| {
                let label = field["label"].as_str()?.to_owned();
                let answer = match &field["response"] {
                    Value::String(text) => text.clone(),
                    Value::Number(index) => {
                        let index = usize::try_from(index.as_u64()?).ok()?;
                        field["choices"][index].as_str()?.to_owned()
                    }
                    _ => return None,
                };
                Some((label, answer))
            })
            .collect();
        let user_id = request["user_id"]
            .as_str()
            .or_else(|| user["id"].as_str())?;
        // The review is a snowflake of when it was, or a date.
        let reviewed_ms = request["actioned_at"].as_str().and_then(|at| {
            at.parse::<u64>()
                .ok()
                .map(|id| (id >> 22) + 1_420_070_400_000)
                .or_else(|| crate::message::iso_ms(at))
        });
        let reviewer = &request["actioned_by_user"];
        Some(Self {
            id: request["id"].as_str()?.to_owned(),
            user_id: user_id.to_owned(),
            username: user["username"].as_str().unwrap_or_default().to_owned(),
            avatar: crate::ready::avatar(user_id, user["avatar"].as_str()),
            user: user["global_name"]
                .as_str()
                .or_else(|| user["username"].as_str())
                .unwrap_or_default()
                .to_owned(),
            created_ms: request["created_at"]
                .as_str()
                .and_then(crate::message::iso_ms)
                .unwrap_or_default(),
            answers,
            rejection_reason: request["rejection_reason"].as_str().map(str::to_owned),
            reviewed_ms: reviewed_ms.unwrap_or_default(),
            reviewed_by: reviewer["global_name"]
                .as_str()
                .or_else(|| reviewer["username"].as_str())
                .map(str::to_owned),
        })
    }
}

/// A server's soundboard sound, as its settings' Soundboard lists it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GuildSound {
    pub id: String,
    pub name: String,
    /// How loud it plays, from 0 to 1.
    pub volume: f32,
    /// Its emoji: a custom one's id and name, or a Unicode one's name.
    pub emoji_id: Option<String>,
    pub emoji_name: Option<String>,
    /// Who added it: their id, and as a user when Discord says.
    pub user_id: Option<String>,
    pub user: Option<crate::server_settings::BannedUser>,
}

impl GuildSound {
    fn of(sound: &Value) -> Option<Self> {
        let parsed = crate::soundboard::parse(sound)?;
        let user = &sound["user"];
        Some(Self {
            id: parsed.id,
            name: parsed.name,
            volume: parsed.volume,
            emoji_id: parsed.emoji_id,
            emoji_name: parsed.emoji_name,
            user_id: sound["user_id"]
                .as_str()
                .or_else(|| user["id"].as_str())
                .map(str::to_owned),
            user: crate::server_settings::parse_banned_user(user),
        })
    }
}

impl Discord {
    /// A server's Custom Invite Link's code, if it has one, as any member
    /// reads it from the server.
    pub async fn vanity_code(&self, guild: &str) -> Result<Option<String>> {
        let answer = self.api.guild(guild).await?;
        Ok(answer["vanity_url_code"]
            .as_str()
            .filter(|code| !code.is_empty())
            .map(str::to_owned))
    }

    /// A server's Custom Invite Link's settings, which only those who manage
    /// it may read.
    pub async fn vanity(&self, guild: &str) -> Result<server_settings::Vanity> {
        let answer = self.api.vanity_url(guild).await?;
        Ok(server_settings::parse_vanity(&answer))
    }

    /// Sets a server's Custom Invite Link, or takes it off with `None`;
    /// GUILD_UPDATE follows.
    pub async fn save_vanity(
        &self,
        guild: &str,
        code: Option<&str>,
    ) -> Result<server_settings::Vanity> {
        let _changing = self.kept_settings.changing(guild);
        let answer = self.api.modify_vanity_url(guild, code).await?;
        Ok(server_settings::parse_vanity(&answer))
    }

    /// A server's settings, for its Engagement and Boost Perks pages.
    pub async fn guild_settings(&self, guild: &str) -> Result<server_settings::GuildSettings> {
        let asked = self.kept_settings.asking();
        let settings = self.api.guild(guild).await?;
        let settings = server_settings::parse_guild(&settings);
        self.kept_settings.keep(guild, &settings, asked);
        Ok(settings)
    }

    /// A server's settings as a page opens: those another page asked for
    /// just before, while connected and Discord hasn't said they changed,
    /// else asked for. After a change, or to look again, there's
    /// [`Self::guild_settings`].
    pub async fn guild_settings_lately(
        &self,
        guild: &str,
    ) -> Result<server_settings::GuildSettings> {
        let connected = self.snapshots.borrow().status == Status::Online;
        if let Some(kept) = self.kept_settings.get(guild).filter(|_| connected) {
            return Ok(kept);
        }
        self.guild_settings(guild).await
    }

    /// Whether a server has a Custom Invite Link, by what the gateway said.
    pub fn has_vanity(&self, guild: &str) -> bool {
        let snapshot = self.snapshots.borrow();
        let server = snapshot.servers.iter().find(|server| server.id == guild);
        server.is_some_and(|server| server.vanity.is_some())
    }

    /// Changes a server's settings with `body`'s fields, giving them as
    /// they now stand; GUILD_UPDATE follows.
    pub async fn save_guild_settings(
        &self,
        guild: &str,
        body: &Value,
    ) -> Result<server_settings::GuildSettings> {
        let _changing = self.kept_settings.changing(guild);
        let settings = self.api.modify_guild(guild, body).await?;
        Ok(server_settings::parse_guild(&settings))
    }

    /// Up to [`api::BANS_PAGE`] of a server's bans, after a user's id.
    pub async fn bans(
        &self,
        guild: &str,
        after: Option<&str>,
    ) -> Result<Vec<server_settings::Ban>> {
        let bans = self.api.bans(guild, after).await?;
        Ok(parse_bans(&bans))
    }

    /// Bans' search: the first name in `query` and every user id in it,
    /// split at commas, as Discord's client splits it.
    pub async fn search_bans(&self, guild: &str, query: &str) -> Result<Vec<server_settings::Ban>> {
        let (ids, names): (Vec<&str>, Vec<&str>) = query
            .split(',')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .partition(|part| {
                (17..=19).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit())
            });
        let ids: Vec<String> = ids.into_iter().map(str::to_owned).collect();
        let bans = self
            .api
            .search_bans(guild, names.first().copied(), &ids)
            .await?;
        Ok(parse_bans(&bans))
    }

    /// A page of a server's audit log, as Discord sends it; see
    /// [`Api::audit_log`].
    pub async fn audit_log(
        &self,
        guild: &str,
        before: Option<&str>,
        user: Option<&str>,
        action: Option<u16>,
        target: Option<&str>,
    ) -> Result<Value> {
        self.api
            .audit_log(guild, before, user, action, target)
            .await
    }

    /// A chunk of Members' search; see [`crate::api::Api::search_members`].
    pub async fn members_search(
        &self,
        guild: &str,
        body: &Value,
    ) -> Result<crate::api::MembersSearch> {
        self.api.search_members(guild, body).await
    }

    pub async fn guild_invites(&self, guild: &str) -> Result<Vec<server_settings::Invite>> {
        let invites = self.api.guild_invites(guild).await?;
        Ok(invites
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(server_settings::parse_invite)
            .collect())
    }

    /// A channel's invites, as Invites in its settings lists them.
    pub async fn channel_invites(&self, channel: &str) -> Result<Vec<server_settings::Invite>> {
        let invites = self.api.channel_invites(channel).await?;
        Ok(invites
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(server_settings::parse_invite)
            .collect())
    }

    pub async fn revoke_invite(&self, code: &str) -> Result<()> {
        self.api.revoke_invite(code).await
    }

    pub async fn guild_emojis(&self, guild: &str) -> Result<Vec<server_settings::GuildEmoji>> {
        let emojis = self.api.guild_emojis(guild).await?;
        Ok(emojis
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(server_settings::parse_emoji)
            .collect())
    }

    /// Adds a custom emoji, `image` a data URI; gives back the emoji.
    pub async fn create_emoji(
        &self,
        guild: &str,
        name: &str,
        image: &str,
    ) -> Result<server_settings::GuildEmoji> {
        let emoji = self.api.create_emoji(guild, name, image).await?;
        server_settings::parse_emoji(&emoji).context("could not understand Discord's answer")
    }

    pub async fn rename_emoji(&self, guild: &str, emoji: &str, name: &str) -> Result<()> {
        self.api.rename_emoji(guild, emoji, name).await.map(drop)
    }

    pub async fn delete_emoji(&self, guild: &str, emoji: &str) -> Result<()> {
        self.api.delete_emoji(guild, emoji).await
    }

    pub async fn guild_stickers(&self, guild: &str) -> Result<Vec<server_settings::GuildSticker>> {
        let stickers = self.api.guild_stickers(guild).await?;
        Ok(stickers
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(server_settings::parse_sticker)
            .collect())
    }

    /// Uploads a sticker: its name, related emoji and description, and the
    /// file by its name, type and bytes.
    pub async fn create_sticker(
        &self,
        guild: &str,
        fields: [(&str, &str); 3],
        file: (&str, &str, &[u8]),
    ) -> Result<()> {
        self.api.create_sticker(guild, fields, file).await.map(drop)
    }

    pub async fn edit_sticker(
        &self,
        guild: &str,
        sticker: &str,
        name: &str,
        tags: &str,
        description: &str,
    ) -> Result<()> {
        let body = serde_json::json!({"name": name, "tags": tags, "description": description});
        self.api.edit_sticker(guild, sticker, &body).await.map(drop)
    }

    pub async fn delete_sticker(&self, guild: &str, sticker: &str) -> Result<()> {
        self.api.delete_sticker(guild, sticker).await
    }

    /// Pauses invites and DMs for `hours`, or resumes them; gives back when
    /// each pause ends, in Unix seconds. A pause whose end is in `kept`
    /// (invites', then DMs') keeps it, `u64::MAX` being none.
    pub async fn pause_server(
        &self,
        guild: &str,
        invites: bool,
        dms: bool,
        hours: u8,
        kept: (Option<u64>, Option<u64>),
    ) -> Result<(Option<u64>, Option<u64>)> {
        let _changing = self.kept_settings.changing(guild);
        // Pause Invites Forever: hours 0 turns on the server's old
        // INVITES_DISABLED, which has no end; any other choice takes it
        // off, a timed pause too, else invites stayed off past its end.
        {
            let guild_now = self.api.guild(guild).await?;
            let mut features: Vec<String> = guild_now["features"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
            let had = features.iter().any(|known| known == "INVITES_DISABLED");
            let wanted = invites && kept.0.map_or(hours == 0, |end| end == u64::MAX);
            if had != wanted {
                features.retain(|known| known != "INVITES_DISABLED");
                if wanted {
                    features.push("INVITES_DISABLED".to_owned());
                }
                self.api
                    .modify_guild(guild, &serde_json::json!({"features": features}))
                    .await?;
            }
            if wanted {
                // DMs can't pause for ever: a day. Not through pause_server
                // again, which with invites off would take the pause off.
                // DMs unticked still go through: it lifts a DM pause.
                let hours = if hours == 0 { 24 } else { hours };
                let (_, dms_until) = self
                    .pause_incidents(guild, false, dms, hours, (None, kept.1))
                    .await?;
                return Ok((Some(u64::MAX), dms_until));
            }
        }
        // Forever with DMs alone: DMs pause for a day, as above, not for
        // no time at all.
        let hours = if hours == 0 && dms { 24 } else { hours };
        self.pause_incidents(guild, invites, dms, hours, kept).await
    }

    /// Pauses invites and DMs for `hours` with Discord's incident actions,
    /// or resumes them, each until its end in `kept` while that's ahead;
    /// gives back when each pause ends, in Unix seconds.
    async fn pause_incidents(
        &self,
        guild: &str,
        invites: bool,
        dms: bool,
        hours: u8,
        kept: (Option<u64>, Option<u64>),
    ) -> Result<(Option<u64>, Option<u64>)> {
        let now = chrono::Utc::now();
        let until = |on: bool, kept: Option<u64>| {
            on.then(|| {
                kept.and_then(|end| {
                    chrono::DateTime::<chrono::Utc>::from_timestamp(i64::try_from(end).ok()?, 0)
                })
                .filter(|end| *end > now)
                .unwrap_or_else(|| now + chrono::Duration::hours(i64::from(hours)))
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
            })
        };
        let body = serde_json::json!({
            "invites_disabled_until": until(invites, kept.0),
            "dms_disabled_until": until(dms, kept.1),
            "lockdown_duration_hours": (invites || dms).then_some(hours),
        });
        let incidents = self.api.incident_actions(guild, &body).await?;
        Ok(server_settings::parse_incidents(&incidents))
    }

    pub async fn unban(&self, guild: &str, user: &str) -> Result<()> {
        self.api.unban(guild, user).await
    }

    /// Lifts the ban this account gave with `reason`: Discord is asked for
    /// the ban first, and one with another reason, or by another moderator,
    /// stays. Who gave it is in the audit log, which takes View Audit Log:
    /// without it only the reason tells.
    pub async fn lift_own_ban(&self, guild: &str, user: &str, reason: &str) -> Result<()> {
        let (me, sees_log) = {
            let snapshot = self.snapshots.borrow();
            let me = snapshot.user_id.clone().unwrap_or_default();
            let server = snapshot.servers.iter().find(|server| server.id == guild);
            let sees = server.is_some_and(|server| {
                server.really_overwritten(&[], &me, &server.marks.roles)
                    & ready::permission::VIEW_AUDIT_LOG
                    != 0
            });
            (me, sees)
        };
        let ban = self.api.ban_of(guild, user).await?;
        let log = if sees_log {
            let given = Some(server_settings::BAN_GIVEN);
            Some(
                self.api
                    .audit_log(guild, None, None, given, Some(user))
                    .await?,
            )
        } else {
            None
        };
        let reason = crate::api::sent_reason(reason);
        if !server_settings::ban_is_own(&ban, log.as_ref(), &me, reason) {
            anyhow::bail!("This ban isn't the one you gave.");
        }
        self.api.unban(guild, user).await
    }

    /// A server's AutoMod rules, as Discord sends them.
    pub async fn automod_rules(&self, guild: &str) -> Result<Value> {
        self.api.automod_rules(guild).await
    }

    /// Makes an AutoMod rule, giving it as Discord made it.
    pub async fn create_automod_rule(&self, guild: &str, body: &Value) -> Result<Value> {
        self.api.create_automod_rule(guild, body).await
    }

    /// Changes an AutoMod rule with `body`'s fields, giving it as it now
    /// stands.
    pub async fn edit_automod_rule(&self, guild: &str, rule: &str, body: &Value) -> Result<Value> {
        self.api.modify_automod_rule(guild, rule, body).await
    }

    pub async fn delete_automod_rule(&self, guild: &str, rule: &str) -> Result<()> {
        self.api.delete_automod_rule(guild, rule).await
    }

    /// Sets whether a server's moderators need two-factor authentication.
    pub async fn set_mfa_level(&self, guild: &str, level: u8) -> Result<()> {
        let _changing = self.kept_settings.changing(guild);
        self.api.set_mfa_level(guild, level).await?;
        Ok(())
    }

    /// Deletes a server, as its owner.
    pub async fn delete_guild(&self, guild: &str) -> Result<()> {
        self.api.delete_guild(guild).await
    }

    /// Gives a server to another member, as its owner: with the code
    /// Discord emailed, or none when two-factor authentication confirms
    /// it.
    pub async fn transfer_guild(&self, guild: &str, owner: &str, code: Option<&str>) -> Result<()> {
        self.api.transfer_guild(guild, owner, code).await
    }

    /// Has Discord email this account the code that gives a server away.
    pub async fn send_guild_pincode(&self, guild: &str) -> Result<()> {
        self.api.send_guild_pincode(guild).await
    }

    /// What Roles shows: the server's roles in full and how many members
    /// hold each.
    pub async fn roles_page(&self, guild: &str) -> Result<server_settings::Roles> {
        let (settings, counts) =
            tokio::join!(self.api.guild(guild), self.api.role_member_counts(guild));
        Ok(server_settings::parse_roles_page(&settings?, &counts?))
    }

    /// How many members hold each role, by role id.
    pub async fn role_member_counts(&self, guild: &str) -> Result<HashMap<String, u64>> {
        let counts = self.api.role_member_counts(guild).await?;
        Ok(server_settings::parse_roles_page(&Value::Null, &counts).counts)
    }

    /// Moves roles to new positions, as `(id, position)`, then changes one
    /// role with `body`'s fields, as Roles' Save Changes does, in that
    /// order. GUILD_ROLE_UPDATE follows each.
    pub async fn save_roles(
        &self,
        guild: &str,
        positions: &[(String, i64)],
        role: Option<(&str, &Value)>,
    ) -> Result<()> {
        if !positions.is_empty() {
            let positions: Vec<Value> = positions
                .iter()
                .map(|(id, position)| serde_json::json!({"id": id, "position": position}))
                .collect();
            self.api.move_roles(guild, &Value::Array(positions)).await?;
        }
        if let Some((role, body)) = role {
            self.api.modify_role(guild, role, body).await?;
        }
        Ok(())
    }

    /// Makes a role with `body`'s fields, giving it as Discord made it;
    /// GUILD_ROLE_CREATE follows.
    pub async fn create_role(&self, guild: &str, body: &Value) -> Result<server_settings::Role> {
        let role = self.api.create_role(guild, body).await?;
        server_settings::parse_role(&role).context("Discord gave no id for the role")
    }

    /// Deletes a role; GUILD_ROLE_DELETE follows.
    pub async fn delete_role(&self, guild: &str, role: &str) -> Result<()> {
        self.api.delete_role(guild, role).await
    }

    /// Up to 100 members holding a role, by id, whose names, avatars and
    /// roles are known once this answers.
    pub async fn role_members(&self, guild: &str, role: &str) -> Result<Vec<String>> {
        let ids = self.api.role_member_ids(guild, role).await?;
        let ids: Vec<String> = ids
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|id| Some(id.as_str()?.to_owned()))
            .collect();
        self.ask_members(guild, ids.iter().map(String::as_str))
            .await;
        Ok(ids)
    }

    /// The server's settings, roles, categories and channels as Discord has
    /// them now, for a backup: two requests, made together, and nothing is
    /// changed.
    pub async fn server_backup(&self, guild: &str) -> Result<crate::server_backup::ServerBackup> {
        let (settings, channels) =
            tokio::join!(self.api.guild(guild), self.api.guild_channels(guild));
        let (settings, channels) = (settings?, channels?);
        let taken = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        crate::server_backup::ServerBackup::read(&settings, &channels, taken)
    }

    /// What `ask` would do, before it's made: Discord is asked who holds the
    /// role, up to 100, and for the roles of those not known yet. `bits` are
    /// the permissions looked at, by number.
    pub async fn check_roles(
        &self,
        guild: &str,
        ask: &crate::role_check::RoleCheckAsk,
        bits: &[u32],
    ) -> Result<crate::role_check::RoleCheck> {
        use crate::role_check::{Holder, RoleCheck, RoleCheckAsk, check};
        let mut failed = None;
        let ids = match (ask, ask.role()) {
            (RoleCheckAsk::Members { members, .. }, _) => {
                self.ask_members(guild, members.iter().map(String::as_str))
                    .await;
                members.clone()
            }
            // Everyone holds @everyone, whom Discord doesn't list.
            (_, Some(role)) if role != guild => match self.role_members(guild, role).await {
                Ok(ids) => ids,
                Err(error) => {
                    failed = Some(error.to_string());
                    Vec::new()
                }
            },
            _ => Vec::new(),
        };
        let server = self
            .snapshots
            .borrow()
            .servers
            .iter()
            .find(|server| server.id == guild)
            .map(|server| server.server.clone())
            .context("That server isn't here any more")?;
        let mut holders: Vec<Holder> = {
            let names = self.read_names();
            ids.into_iter()
                .filter_map(|id| {
                    let before = names.shared_roles(guild, &id)?.to_vec();
                    let name = names.name(guild, &id).unwrap_or(&id).to_owned();
                    Some(Holder {
                        after: ask.after(&before),
                        before,
                        name,
                        id,
                    })
                })
                .collect()
        };
        holders.sort_by_key(|holder| holder.name.to_lowercase());
        Ok(RoleCheck {
            failed,
            ..check(&server, ask, &holders, bits)
        })
    }

    /// A role's Linked Roles requirements, in their groups.
    pub async fn role_requirements(
        &self,
        guild: &str,
        role: &str,
    ) -> Result<Vec<Vec<crate::server_settings::RoleRequirement>>> {
        let answer = self.api.role_connections(guild, role).await?;
        Ok(crate::server_settings::role_requirements(&answer))
    }

    /// Clears a role's Linked Roles requirements.
    pub async fn clear_role_requirements(&self, guild: &str, role: &str) -> Result<()> {
        self.api
            .set_role_connections(guild, role, &serde_json::json!([]))
            .await
            .map(drop)
    }

    /// Gives a role to these members at once.
    pub async fn add_role_members(
        &self,
        guild: &str,
        role: &str,
        members: &[String],
    ) -> Result<()> {
        self.api
            .add_role_members(guild, role, members)
            .await
            .map(drop)
    }

    /// Takes a role from a member, that role alone: setting the member's
    /// other roles instead, as known here, also took away any given since.
    pub async fn remove_role_member(&self, guild: &str, role: &str, user: &str) -> Result<()> {
        self.api.member_role(guild, user, role, false).await
    }

    /// A tab of Server Insights over the last four weeks: each of its lists
    /// asked at once. A list that fails leaves its charts empty; if they
    /// all do, the first one's error is the tab's (no View Server
    /// Insights, or a server too small for them).
    pub async fn insights(
        &self,
        guild: &str,
        tab: crate::insights::Tab,
    ) -> Result<crate::insights::Insights> {
        let query = crate::insights::query(chrono::Utc::now());
        let sources = crate::insights::sources(tab);
        let answers = futures_util::future::join_all(
            sources
                .iter()
                .map(|source| self.api.guild_analytics(guild, source.path, &query)),
        )
        .await;
        if let Some(Err(_)) = answers.first()
            && answers.iter().all(Result::is_err)
        {
            return Err(answers.into_iter().find_map(Result::err).expect("an error"));
        }
        let answers: Vec<Value> = answers
            .into_iter()
            .map(|answer| answer.unwrap_or(Value::Null))
            .collect();
        Ok(crate::insights::read(tab, &answers))
    }

    /// This account's Server Boosts, used or not, each with until when it
    /// lasts, as far as Discord says.
    pub async fn boost_slots(&self) -> Result<Vec<crate::inventory::BoostSlot>> {
        let mut slots = crate::inventory::boost_slots(&self.api.boost_slots().await?);
        self.date_boosts(&mut slots).await;
        Ok(slots)
    }

    /// Dates boosts by the subscriptions that pay for them. Without those
    /// the boosts still show, their dates unknown.
    async fn date_boosts(&self, slots: &mut [crate::inventory::BoostSlot]) {
        if slots
            .iter()
            .all(|slot| slot.term != crate::inventory::Term::Unknown)
        {
            return;
        }
        match self.api.subscriptions().await {
            Ok(found) => crate::inventory::date(slots, &crate::billing::subscriptions(&found)),
            Err(error) => tracing::warn!(
                error = format!("{error:#}"),
                "could not read until when the boosts last"
            ),
        }
    }

    /// A server's boosts: who gave them, and how many are spent. Without
    /// the perks' prices, those Discord's page gives count.
    pub async fn guild_boosts(&self, guild: &str) -> Result<crate::boosts::GuildBoosts> {
        let (given, perks, settings) = tokio::join!(
            self.api.guild_boosts(guild),
            self.api.guild_powerups(guild),
            self.guild_settings(guild)
        );
        let settings = settings?;
        let perks = perks.unwrap_or_default();
        let ending = crate::boosts::ending(&perks);
        let spent = crate::boosts::spent(&perks)
            .filter(|spent| *spent > 0)
            .or_else(|| crate::boosts::spent_on(settings.premium_tier, &settings.features));
        let (given, refused) = match given {
            Ok(given) => (crate::boosts::boosts(&given), None),
            Err(error) => (Vec::new(), Some(error.to_string())),
        };
        Ok(crate::boosts::GuildBoosts {
            given,
            refused,
            features: settings.features,
            spent,
            ending,
        })
    }

    /// Puts the boost `slot` on the server `guild`, moving it from the
    /// one it boosted.
    pub async fn apply_boost(&self, guild: &str, slot: &str) -> Result<()> {
        self.api.apply_boosts(guild, &[slot]).await.map(drop)
    }

    /// Cancels a boost at the end of the billing period, or with `cancel`
    /// false keeps it again; the boost as changed comes back.
    pub async fn cancel_boost(
        &self,
        slot: &str,
        cancel: bool,
    ) -> Result<crate::inventory::BoostSlot> {
        let answer = self.api.cancel_boost_slot(slot, cancel).await?;
        let mut changed =
            crate::inventory::boost_slot(&answer).context("Discord's answer had no boost")?;
        self.date_boosts(std::slice::from_mut(&mut changed)).await;
        Ok(changed)
    }

    /// Sets the nickname of `user` in a server, this account's own included;
    /// empty resets it. Names change when Discord confirms it.
    pub async fn set_member_nick(&self, guild: &str, user: &str, nick: &str) -> Result<()> {
        let me = self.snapshots.borrow().user_id.as_deref() == Some(user);
        if me {
            keep_nick::expect(guild, Some(nick));
        }
        let set = self
            .api
            .set_member_nick(guild, (!me).then_some(user), nick)
            .await;
        if me && set.is_err() {
            keep_nick::forget(guild);
        }
        set
    }

    /// Gives a member a role, or takes it away.
    pub async fn member_role(&self, guild: &str, user: &str, role: &str, add: bool) -> Result<()> {
        self.api.member_role(guild, user, role, add).await
    }

    /// Times a member out until `until_ms`, in Unix milliseconds, or with
    /// none ends their timeout; `reason` goes to the audit log.
    pub async fn time_out(
        &self,
        guild: &str,
        user: &str,
        until_ms: Option<u64>,
        reason: &str,
    ) -> Result<()> {
        let until = until_ms
            .and_then(|ms| chrono::DateTime::from_timestamp_millis(i64::try_from(ms).ok()?))
            .map(|until| until.to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
        self.api
            .time_out(guild, user, until.as_deref(), reason)
            .await
    }

    /// Mutes a member in the server's voice channels, or unmutes them.
    pub async fn server_mute(&self, guild: &str, user: &str, mute: bool) -> Result<()> {
        let body = serde_json::json!({ "mute": mute });
        self.api.modify_member_voice(guild, user, &body).await
    }

    /// Deafens a member in the server's voice channels, or undeafens them.
    pub async fn server_deafen(&self, guild: &str, user: &str, deaf: bool) -> Result<()> {
        let body = serde_json::json!({ "deaf": deaf });
        self.api.modify_member_voice(guild, user, &body).await
    }

    /// Moves a member to another voice channel of the server, or with none
    /// disconnects them from voice.
    pub async fn move_member(&self, guild: &str, user: &str, channel: Option<&str>) -> Result<()> {
        let body = serde_json::json!({ "channel_id": channel });
        self.api.modify_member_voice(guild, user, &body).await
    }

    /// How many changes to `guild`'s members, a move in voice among them,
    /// Discord's limits let go now.
    pub fn members_room(&self, guild: &str) -> crate::limits::Room {
        self.api.members_room(guild)
    }

    /// Whether who is in voice is known now: online, and Discord said so.
    pub fn voice_known(&self) -> bool {
        let snapshot = self.snapshots.borrow();
        snapshot.status == Status::Online && !snapshot.voice_unknown
    }

    /// The voice channel `user` is in, in `guild`, as Discord last said. One
    /// no server lists, as a channel this account can't see, counts too.
    pub fn voice_place(&self, guild: &str, user: &str) -> Option<String> {
        let snapshot = self.snapshots.borrow();
        let elsewhere = |channel: &str| {
            snapshot
                .servers
                .iter()
                .any(|server| server.id != guild && server.channel(channel).is_some())
        };
        snapshot
            .voice
            .iter()
            .filter(|(_, people)| people.iter().any(|person| person.user_id == user))
            .map(|(channel, _)| channel)
            .find(|channel| !elsewhere(channel))
            .cloned()
    }

    /// Removes a member from a server.
    pub async fn kick(&self, guild: &str, user: &str, reason: &str) -> Result<()> {
        self.api.kick(guild, user, reason).await
    }

    /// Bans a member, deleting what they wrote in the last `delete_seconds`.
    pub async fn ban(
        &self,
        guild: &str,
        user: &str,
        delete_seconds: u32,
        reason: &str,
    ) -> Result<()> {
        self.api.ban(guild, user, delete_seconds, reason).await
    }

    /// A server's webhooks, as Integrations lists them, oldest first.
    pub async fn webhooks(&self, guild: &str) -> Result<Vec<Webhook>> {
        let answer = self.api.guild_webhooks(guild).await?;
        let mut hooks: Vec<Webhook> = answer
            .as_array()
            .map(|hooks| hooks.iter().filter_map(Webhook::of).collect())
            .unwrap_or_default();
        hooks.sort_by_key(|hook| hook.id.parse::<u64>().unwrap_or_default());
        Ok(hooks)
    }

    /// A channel's webhooks, oldest first, as Integrations in its settings
    /// lists them.
    pub async fn channel_webhooks(&self, channel: &str) -> Result<Vec<Webhook>> {
        let answer = self.api.channel_webhooks(channel).await?;
        let mut hooks: Vec<Webhook> = answer
            .as_array()
            .map(|hooks| hooks.iter().filter_map(Webhook::of).collect())
            .unwrap_or_default();
        hooks.sort_by_key(|hook| hook.id.parse::<u64>().unwrap_or_default());
        Ok(hooks)
    }

    /// Makes a webhook named `name` posting in `channel`, giving it when
    /// Discord's answer says what it made.
    pub async fn create_webhook(&self, channel: &str, name: &str) -> Result<Option<Webhook>> {
        let made = self.api.create_webhook(channel, name).await?;
        Ok(Webhook::of(&made))
    }

    /// Changes a webhook's name, the channel it posts in and its avatar (a
    /// data URI, or null for the default): those given.
    pub async fn edit_webhook(
        &self,
        webhook: &str,
        name: Option<&str>,
        channel: Option<&str>,
        avatar: Option<&Value>,
    ) -> Result<()> {
        self.api
            .edit_webhook(webhook, name, channel, avatar)
            .await
            .map(drop)
    }

    pub async fn delete_webhook(&self, webhook: &str) -> Result<()> {
        self.api.delete_webhook(webhook).await
    }

    /// Removes an app from a server, by its integration's id, as Remove
    /// App does.
    pub async fn remove_integration(&self, guild: &str, integration: &str) -> Result<()> {
        self.api.delete_integration(guild, integration).await
    }

    /// A server's applications to join with a status, newest first, and
    /// how many it has.
    pub async fn join_requests(
        &self,
        guild: &str,
        status: &str,
    ) -> Result<(Vec<JoinRequest>, u64)> {
        let answer = self.api.join_requests(guild, status).await?;
        let requests: Vec<JoinRequest> = answer["guild_join_requests"]
            .as_array()
            .map(|requests| requests.iter().filter_map(JoinRequest::of).collect())
            .unwrap_or_default();
        let total = answer["total"].as_u64().unwrap_or(requests.len() as u64);
        Ok((requests, total))
    }

    /// Approves an application to join, or rejects it.
    pub async fn act_on_join_request(
        &self,
        guild: &str,
        request: &str,
        approve: bool,
    ) -> Result<()> {
        let action = if approve { "APPROVED" } else { "REJECTED" };
        self.api
            .act_on_join_request(guild, request, action)
            .await
            .map(drop)
    }

    /// A server's soundboard sounds, oldest first.
    pub async fn guild_sounds(&self, guild: &str) -> Result<Vec<GuildSound>> {
        let answer = self.api.guild_sounds(guild).await?;
        let mut sounds: Vec<GuildSound> = answer["items"]
            .as_array()
            .map(|sounds| sounds.iter().filter_map(GuildSound::of).collect())
            .unwrap_or_default();
        sounds.sort_by_key(|sound| sound.id.parse::<u64>().unwrap_or_default());
        Ok(sounds)
    }

    /// Adds a sound (`sound` none, `file` its data URI) or changes one:
    /// its name, volume from 0 to 1, and emoji: a custom one's id, else a
    /// Unicode one or none. Gives the sound when Discord's answer has it.
    pub async fn save_guild_sound(
        &self,
        guild: &str,
        sound: Option<&str>,
        name: &str,
        volume: f32,
        (emoji_id, emoji): (Option<&str>, Option<&str>),
        file: Option<&str>,
    ) -> Result<Option<GuildSound>> {
        let mut body = json!({
            "name": name,
            "volume": volume,
            "emoji_id": emoji_id,
            "emoji_name": emoji.filter(|_| emoji_id.is_none()),
        });
        if let Some(file) = file {
            body["sound"] = Value::String(file.to_owned());
        }
        let saved = self.api.save_guild_sound(guild, sound, &body).await?;
        Ok(GuildSound::of(&saved))
    }

    pub async fn delete_guild_sound(&self, guild: &str, sound: &str) -> Result<()> {
        self.api.delete_guild_sound(guild, sound).await
    }

    /// How many members a prune would kick; see
    /// [`crate::api::Api::prune_count`].
    pub async fn prune_count(&self, guild: &str, days: u8, roles: &[String]) -> Result<u64> {
        let answer = self.api.prune_count(guild, days, roles).await?;
        Ok(answer["pruned"].as_u64().unwrap_or_default())
    }

    /// Prunes members, and how many Discord kicked, if it says.
    pub async fn prune(&self, guild: &str, days: u8, roles: &[String]) -> Result<Option<u64>> {
        let answer = self.api.prune(guild, days, roles).await?;
        Ok(answer["pruned"].as_u64())
    }

    /// Bans several members at once; the ids Discord banned.
    pub async fn bulk_ban(
        &self,
        guild: &str,
        users: &[String],
        delete_seconds: u32,
        reason: &str,
    ) -> Result<Vec<String>> {
        let answer = self
            .api
            .bulk_ban(guild, users, delete_seconds, reason)
            .await?;
        Ok(answer["banned_users"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|id| id.as_str().map(str::to_owned))
            .collect())
    }

    /// Changes this account's notification settings for a server, or with
    /// `channel` for a channel or category in it, or with [`PRIVATE`] for a
    /// DM. Snapshots show it when Discord confirms it.
    pub async fn change_notifications(
        &self,
        guild: &str,
        channel: Option<&str>,
        change: Change,
    ) -> Result<()> {
        let body = change
            .body(channel)
            .ok_or_else(|| anyhow!("Only a server has that setting."))?;
        self.api.guild_settings(guild, &body).await
    }

    /// Sets the `flags` of a server's channel's override, which pin it to
    /// the top of the channel list or unpin it, see
    /// [`crate::notifications::Override::pin_flags`], and add it to the
    /// list or remove it, see [`crate::notifications::Override::follow_flags`].
    /// Snapshots show it when Discord confirms it.
    pub async fn channel_flags(&self, guild: &str, channel: &str, flags: u64) -> Result<()> {
        let body = crate::notifications::flags_body(guild, channel, flags);
        self.api.guilds_settings(&body).await
    }

    /// Turns a server's Show All Channels on or off by setting its own
    /// `flags`, following the channels `follow` names with theirs; see
    /// [`crate::notifications::show_all_body`]. Snapshots show it when
    /// Discord confirms it.
    pub async fn show_all_channels(
        &self,
        guild: &str,
        flags: u64,
        follow: &[(String, u64)],
    ) -> Result<()> {
        let body = crate::notifications::show_all_body(flags, follow);
        self.api.guild_settings(guild, &body).await
    }

    /// A server's preview, by its id; see [`Api::guild_preview`].
    pub async fn guild_preview(&self, guild: &str) -> Result<guild::Preview> {
        let preview = self.api.guild_preview(guild).await?;
        guild::Preview::of(&preview).context("Discord didn't answer with a server.")
    }

    /// Deletes a scheduled event.
    pub async fn delete_event(&self, guild: &str, event: &str) -> Result<()> {
        self.api.delete_scheduled_event(guild, event).await
    }

    /// Makes a server from nothing, or from the template `code` names,
    /// and answers with its id; its GUILD_CREATE lists it.
    pub async fn create_server(
        &self,
        name: &str,
        icon: Option<&str>,
        template: Option<&str>,
    ) -> Result<String> {
        let made = match template {
            Some(code) => {
                self.api
                    .create_guild_from_template(
                        code,
                        &crate::guild_template::template_body(name, icon),
                    )
                    .await?
            }
            None => {
                self.api
                    .create_guild(&crate::guild_template::create_body(name, icon))
                    .await?
            }
        };
        made["id"]
            .as_str()
            .map(str::to_owned)
            .context("Discord made the server but didn't say which.")
    }

    /// A server template's preview, by its code.
    pub async fn guild_template(&self, code: &str) -> Result<crate::guild_template::Template> {
        let found = self.api.guild_template(code).await?;
        crate::guild_template::Template::parse(&found).context("That template couldn't be read.")
    }

    /// Leaves a server this account doesn't own. Snapshots drop it once its
    /// GUILD_DELETE comes.
    pub async fn leave_server(&self, guild: &str) -> Result<()> {
        self.api.leave_guild(guild).await
    }
}

/// The bans in a list of them, skipping any without a user.
fn parse_bans(bans: &Value) -> Vec<server_settings::Ban> {
    bans.as_array()
        .into_iter()
        .flatten()
        .filter_map(server_settings::parse_ban)
        .collect()
}

/// An overwrite as Discord's client sends it: type 0 for a role and 1 for
/// a member, and the bits as decimal strings.
pub(super) fn overwrite_body(overwrite: &ready::Overwrite) -> Value {
    json!({
        "id": overwrite.id,
        "type": u8::from(overwrite.member),
        "allow": overwrite.allow.to_string(),
        "deny": overwrite.deny.to_string(),
    })
}
