//! Running a server: its settings, roles, members, bans, webhooks and sounds.

use super::*;

/// What a members search gave: Discord's answer, or the seconds to wait
/// while it indexes the server.
#[derive(Debug)]
pub enum MembersSearch {
    Found(Value),
    Indexing(f64),
}

impl Api {
    /// A server's form for new members, if it has one.
    pub async fn member_verification(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/member-verification?with_guild=false");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Changes a server's form for new members: `enabled` and
    /// `form_fields`, whole; takes Manage Server.
    pub async fn modify_member_verification(&self, guild: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/member-verification");
        self.json(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    /// Sends this account's filled-in form to a server.
    pub async fn join_request(&self, guild: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/requests/@me");
        self.json(with_json(self.request(Method::PUT, &path), body))
            .await
    }

    /// A server's onboarding questions, with this account's answers.
    pub async fn onboarding(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/onboarding");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Sends this account's answers to a server's onboarding questions.
    pub async fn onboarding_responses(&self, guild: &str, body: &Value) -> Result<()> {
        let path = format!("/guilds/{guild}/onboarding-responses");
        self.empty(with_json(self.request(Method::POST, &path), body))
            .await
    }

    /// This account's member object in a server.
    pub async fn own_member(&self, guild: &str) -> Result<Value> {
        let path = format!("/users/@me/guilds/{guild}/member");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Changes this account's notification settings for a server, or with
    /// [`crate::ready::PRIVATE`] its DMs, by `body`, a partial settings
    /// object; see [`crate::notifications::Change::body`]. Discord answers
    /// with USER_GUILD_SETTINGS_UPDATE too.
    pub async fn guild_settings(&self, guild: &str, body: &Value) -> Result<()> {
        let path = format!("/users/@me/guilds/{guild}/settings");
        self.json(with_json(self.request(Method::PATCH, &path), body))
            .await
            .map(drop)
    }

    /// Changes this account's settings for one or more servers, never its
    /// DMs, by `body`, `{"guilds": {"<id>": <partial settings>}}`, as
    /// Discord's client does; see [`crate::notifications::flags_body`].
    /// Discord answers with USER_GUILD_SETTINGS_UPDATE for each server.
    pub async fn guilds_settings(&self, body: &Value) -> Result<()> {
        self.json(with_json(
            self.request(Method::PATCH, "/users/@me/guilds/settings"),
            body,
        ))
        .await
        .map(drop)
    }

    // A server member's menu: nicknames, roles and moderation. Each fires
    // GUILD_MEMBER_UPDATE, or for a kick GUILD_MEMBER_REMOVE and a ban
    // GUILD_BAN_ADD; see <https://docs.discord.food/resources/guild>.

    /// Sets the nickname of `user` in a server, or with none this account's
    /// own, which takes Change Nickname rather than Manage Nicknames; empty
    /// resets it.
    pub async fn set_member_nick(&self, guild: &str, user: Option<&str>, nick: &str) -> Result<()> {
        let path = format!("/guilds/{guild}/members/{}", user.unwrap_or("@me"));
        let body = json!({"nick": (!nick.is_empty()).then_some(nick)});
        self.empty(with_json(self.request(Method::PATCH, &path), &body))
            .await
    }

    /// Changes this account's member object in a server: its nickname and
    /// server avatar, as Discord's per-server profile editor sends them.
    /// Discord answers with the member, and GUILD_MEMBER_UPDATE.
    pub async fn modify_member_me(&self, guild: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/members/@me");
        self.json(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    /// Changes this account's profile in a server: its banner, bio and
    /// pronouns. Discord answers with the profile, and no gateway event.
    pub async fn modify_guild_profile(&self, guild: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/profile/@me");
        self.json(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    /// A server's profile, as its settings' Server Profile page and a server
    /// tag's card show it: its name, icon and description, among more.
    pub async fn server_profile(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/profile");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Changes a server's profile, as Server Profile's Save Changes does;
    /// it takes Manage Server. Discord answers with the profile, and
    /// GUILD_UPDATE.
    pub async fn modify_server_profile(&self, guild: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/profile");
        self.json(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    /// A server's Custom Invite Link, as Boost Perks shows it: its code and
    /// uses. It takes Manage Server and the `VANITY_URL` feature.
    pub async fn vanity_url(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/vanity-url");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Sets a server's Custom Invite Link, or takes it off with `None`, as
    /// Boost Perks' Save Changes does; it takes Manage Server and Create
    /// Invite, and may ask for two-factor authentication. Discord answers
    /// with the code and its uses, and GUILD_UPDATE.
    pub async fn modify_vanity_url(&self, guild: &str, code: Option<&str>) -> Result<Value> {
        let path = format!("/guilds/{guild}/vanity-url");
        let body = json!({ "code": code });
        self.json(with_json(self.request(Method::PATCH, &path), &body))
            .await
    }

    /// A server's guild object, with its settings.
    pub async fn guild(&self, guild: &str) -> Result<Value> {
        self.json(self.request(Method::GET, &format!("/guilds/{guild}")))
            .await
    }

    /// Changes a server's settings, as Discord's Engagement, Boost Perks and
    /// Safety Setup pages do; it takes Manage Server. Discord answers with
    /// the guild, and GUILD_UPDATE.
    pub async fn modify_guild(&self, guild: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}");
        let body = &*crate::localedit::real_out(crate::localedit::Kind::Server, Some(guild), body);
        self.json(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    /// A server's widget settings, `{enabled, channel_id}`, as Engagement's
    /// Server Widget shows them; takes Manage Server.
    pub async fn guild_widget(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/widget");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Turns a server's widget on or off, or sets its invite channel.
    pub async fn modify_guild_widget(&self, guild: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/widget");
        self.json(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    /// A server's templates, at most one, as Server Template shows them;
    /// takes Manage Server.
    pub async fn guild_templates(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/templates");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Makes a template of a server, as Generate Template does.
    pub async fn create_guild_template(&self, guild: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/templates");
        self.json(with_json(self.request(Method::POST, &path), body))
            .await
    }

    /// Changes a template's title and description.
    pub async fn modify_guild_template(
        &self,
        guild: &str,
        code: &str,
        body: &Value,
    ) -> Result<Value> {
        let path = format!("/guilds/{guild}/templates/{code}");
        self.json(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    /// Brings a template up to the server as it now is, as Sync Template
    /// does.
    pub async fn sync_guild_template(&self, guild: &str, code: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/templates/{code}");
        self.json(self.request(Method::PUT, &path)).await
    }

    pub async fn delete_guild_template(&self, guild: &str, code: &str) -> Result<()> {
        let path = format!("/guilds/{guild}/templates/{code}");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// A Community server's Welcome Screen; takes Manage Server while it's
    /// off.
    pub async fn welcome_screen(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/welcome-screen");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Changes a server's Welcome Screen: `enabled`, `description` and
    /// `welcome_channels`.
    pub async fn modify_welcome_screen(&self, guild: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/welcome-screen");
        self.json(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    /// Sets a server's onboarding whole, as Onboarding's Save Changes does:
    /// `prompts`, `default_channel_ids`, `enabled` and `mode`.
    pub async fn modify_onboarding(&self, guild: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/onboarding");
        self.json(with_json(self.request(Method::PUT, &path), body))
            .await
    }

    /// A server's Server Guide (`new-member-welcome`), or `null` when it
    /// has none (204).
    pub async fn new_member_welcome(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/new-member-welcome");
        self.json_or_null(self.request(Method::GET, &path)).await
    }

    /// This account's progress through a server's Server Guide tasks, or
    /// `null` (204).
    pub async fn new_member_actions(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/new-member-actions");
        self.json_or_null(self.request(Method::GET, &path)).await
    }

    /// Marks one of a Server Guide's tasks done for this account, by its
    /// channel.
    pub async fn complete_new_member_action(&self, guild: &str, channel: &str) -> Result<()> {
        let path = format!("/guilds/{guild}/new-member-action/{channel}");
        self.empty(self.request(Method::POST, &path)).await
    }

    /// Withdraws this account's application to join a server, as Discord's
    /// Withdraw does.
    pub async fn withdraw_join_request(&self, guild: &str) -> Result<()> {
        let path = format!("/guilds/{guild}/requests/@me");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// Up to [`BANS_PAGE`] of a server's bans, after a user's id, as Bans
    /// fetches them; it takes Ban Members or View Audit Log.
    pub async fn bans(&self, guild: &str, after: Option<&str>) -> Result<Value> {
        let mut path = format!("/guilds/{guild}/bans?limit={BANS_PAGE}");
        if let Some(after) = after {
            let _ = write!(path, "&after={after}");
        }
        self.json(self.request(Method::GET, &path)).await
    }

    /// A server's bans of users named like `query`, or by id, up to 10,
    /// as Bans' search asks; `user_ids` repeats for each.
    pub async fn search_bans(
        &self,
        guild: &str,
        query: Option<&str>,
        user_ids: &[String],
    ) -> Result<Value> {
        let mut path = format!("/guilds/{guild}/bans/search?limit=10");
        if let Some(query) = query {
            let _ = write!(path, "&query={}", encode(query));
        }
        for id in user_ids {
            let _ = write!(path, "&user_ids={}", encode(id));
        }
        self.json(self.request(Method::GET, &path)).await
    }

    /// A user's ban, with its reason; Discord answers 404 for one who isn't
    /// banned. It takes Ban Members.
    pub async fn ban_of(&self, guild: &str, user: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/bans/{user}");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Lifts a ban, as Bans' Revoke Ban does, without a reason; Discord
    /// sends GUILD_BAN_REMOVE.
    pub async fn unban(&self, guild: &str, user: &str) -> Result<()> {
        let path = format!("/guilds/{guild}/bans/{user}");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// A server's AutoMod rules, as AutoMod lists them; it takes Manage
    /// Server.
    pub async fn automod_rules(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/auto-moderation/rules");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Makes an AutoMod rule from `body`, answered with the rule, and
    /// AUTO_MODERATION_RULE_CREATE.
    pub async fn create_automod_rule(&self, guild: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/auto-moderation/rules");
        self.json(with_json(self.request(Method::POST, &path), body))
            .await
    }

    /// Changes an AutoMod rule with `body`'s fields, answered with the
    /// rule, and AUTO_MODERATION_RULE_UPDATE.
    pub async fn modify_automod_rule(
        &self,
        guild: &str,
        rule: &str,
        body: &Value,
    ) -> Result<Value> {
        let path = format!("/guilds/{guild}/auto-moderation/rules/{rule}");
        self.json(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    /// Deletes an AutoMod rule; Discord answers 204, and
    /// AUTO_MODERATION_RULE_DELETE.
    pub async fn delete_automod_rule(&self, guild: &str, rule: &str) -> Result<()> {
        let path = format!("/guilds/{guild}/auto-moderation/rules/{rule}");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// A page of a server's audit log, newest first: before an entry's id,
    /// by one user, or of one action, as Audit Log asks, or what was done
    /// to `target` alone, as Mod View asks; it takes View Audit Log.
    pub async fn audit_log(
        &self,
        guild: &str,
        before: Option<&str>,
        user: Option<&str>,
        action: Option<u16>,
        target: Option<&str>,
    ) -> Result<Value> {
        let mut path = format!("/guilds/{guild}/audit-logs?limit={AUDIT_PAGE}");
        if let Some(before) = before {
            let _ = write!(path, "&before={}", encode(before));
        }
        if let Some(user) = user {
            let _ = write!(path, "&user_id={}", encode(user));
        }
        if let Some(action) = action {
            let _ = write!(path, "&action_type={action}");
        }
        if let Some(target) = target {
            let _ = write!(path, "&target_id={}", encode(target));
        }
        self.json(self.request(Method::GET, &path)).await
    }

    /// Members of a server as Members in its settings searches them, a
    /// chunk at a time: `body` is Discord's `members-search` query. Discord
    /// answers 202 while it indexes the server, with how many seconds to
    /// wait before asking again.
    pub async fn search_members(&self, guild: &str, body: &Value) -> Result<MembersSearch> {
        let path = format!("/guilds/{guild}/members-search");
        let response = self
            .execute(with_json(self.request(Method::POST, &path), body))
            .await?;
        let indexing = response.status() == StatusCode::ACCEPTED;
        let body = understood(response, self.stall).await?;
        Ok(if indexing {
            MembersSearch::Indexing(body["retry_after"].as_f64().unwrap_or(5.0))
        } else {
            MembersSearch::Found(body)
        })
    }

    /// A server's invites, as Invites in its settings lists them; it takes
    /// Manage Server.
    pub async fn guild_invites(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/invites");
        self.json(self.request(Method::GET, &path)).await
    }

    /// A channel's invites, as Invites in its settings lists them; it takes
    /// Manage Channels there.
    pub async fn channel_invites(&self, channel: &str) -> Result<Value> {
        let path = format!("/channels/{channel}/invites");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Revokes an invite, as Invites' X does.
    pub async fn revoke_invite(&self, code: &str) -> Result<()> {
        let path = format!("/invites/{}", encode(code));
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// A server's custom emoji, each with who uploaded it, as Emoji in its
    /// settings lists them.
    pub async fn guild_emojis(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/emojis");
        self.json(self.request(Method::GET, &path)).await
    }

    /// A server's preview: its name, its icon, how many of its members are
    /// online, and the features it lists, as Discord's client asks for a
    /// server's card.
    pub async fn guild_preview(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/preview");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Adds a custom emoji: `image` is a data URI. Discord answers with
    /// the emoji.
    pub async fn create_emoji(&self, guild: &str, name: &str, image: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/emojis");
        let body = json!({"name": name, "image": image});
        self.json(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Renames a custom emoji, as Emoji's name field does.
    pub async fn rename_emoji(&self, guild: &str, emoji: &str, name: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/emojis/{emoji}");
        let body = json!({ "name": name });
        self.json(with_json(self.request(Method::PATCH, &path), &body))
            .await
    }

    pub async fn delete_emoji(&self, guild: &str, emoji: &str) -> Result<()> {
        let path = format!("/guilds/{guild}/emojis/{emoji}");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// Discord's default sticker packs, as its own client offers them:
    /// every account has them, so it takes no permission.
    pub async fn sticker_packs(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/sticker-packs")).await
    }

    /// A server's stickers, each with who uploaded it.
    pub async fn guild_stickers(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/stickers");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Uploads a sticker as Discord's client does: a form with `name`,
    /// `tags`, `description` and the file, in that order. Discord answers
    /// with the sticker.
    pub async fn create_sticker(
        &self,
        guild: &str,
        fields: [(&str, &str); 3],
        file: (&str, &str, &[u8]),
    ) -> Result<Value> {
        let path = format!("/guilds/{guild}/stickers");
        let (content_type, body) = form(&fields, file);
        self.json(
            self.request(Method::POST, &path)
                .header(header::CONTENT_TYPE, content_type)
                .body(body),
        )
        .await
    }

    /// Changes a sticker's name, related emoji and description; its file
    /// stays.
    pub async fn edit_sticker(&self, guild: &str, sticker: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/stickers/{sticker}");
        self.json(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    pub async fn delete_sticker(&self, guild: &str, sticker: &str) -> Result<()> {
        let path = format!("/guilds/{guild}/stickers/{sticker}");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// Pauses a server's invites or DMs until a time, or resumes them, as
    /// Security Actions does: `body` has `invites_disabled_until`,
    /// `dms_disabled_until` and `lockdown_duration_hours`. Discord answers
    /// with the server's `incidents_data`, and GUILD_UPDATE.
    pub async fn incident_actions(&self, guild: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/incident-actions");
        self.json(with_json(self.request(Method::PUT, &path), body))
            .await
    }

    /// Whether a server's moderators need two-factor authentication, 1, or
    /// not, 0; only its owner may, with two-factor authentication on.
    /// Discord answers with `{level}`.
    pub async fn set_mfa_level(&self, guild: &str, level: u8) -> Result<Value> {
        let path = format!("/guilds/{guild}/mfa");
        self.json(with_json(
            self.request(Method::POST, &path),
            &json!({ "level": level }),
        ))
        .await
    }

    /// Deletes a server, as only its owner may.
    pub async fn delete_guild(&self, guild: &str) -> Result<()> {
        let path = format!("/guilds/{guild}/delete");
        self.empty(self.request(Method::POST, &path)).await
    }

    /// Gives a server to `owner`, with the code emailed for it, or none
    /// when two-factor authentication confirms it instead.
    pub async fn transfer_guild(&self, guild: &str, owner: &str, code: Option<&str>) -> Result<()> {
        let path = format!("/guilds/{guild}");
        self.empty(with_json(
            self.request(Method::PATCH, &path),
            &json!({ "owner_id": owner, "code": code }),
        ))
        .await
    }

    /// Has Discord email the owner a code to give the server away.
    pub async fn send_guild_pincode(&self, guild: &str) -> Result<()> {
        let path = format!("/guilds/{guild}/pincode");
        self.empty(self.request(Method::PUT, &path)).await
    }

    /// How many members hold each role, by role id.
    pub async fn role_member_counts(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/roles/member-counts");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Makes a role with `body`'s fields; it takes Manage Roles. Discord
    /// answers with the role, and GUILD_ROLE_CREATE.
    pub async fn create_role(&self, guild: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/roles");
        let body = &*crate::localedit::real_out(crate::localedit::Kind::Role, None, body);
        self.json(with_json(self.request(Method::POST, &path), body))
            .await
    }

    /// Changes a role with `body`'s fields. Discord answers with the role,
    /// and GUILD_ROLE_UPDATE.
    pub async fn modify_role(&self, guild: &str, role: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/roles/{role}");
        let body = &*crate::localedit::real_out(crate::localedit::Kind::Role, Some(role), body);
        self.json(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    /// Moves roles, `[{"id", "position"}, ...]`. Discord answers with every
    /// role, and GUILD_ROLE_UPDATE for each moved.
    pub async fn move_roles(&self, guild: &str, positions: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/roles");
        self.json(with_json(self.request(Method::PATCH, &path), positions))
            .await
    }

    /// Deletes a role, and GUILD_ROLE_DELETE follows.
    pub async fn delete_role(&self, guild: &str, role: &str) -> Result<()> {
        let path = format!("/guilds/{guild}/roles/{role}");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// The ids of up to 100 members holding a role.
    pub async fn role_member_ids(&self, guild: &str, role: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/roles/{role}/member-ids");
        self.json(self.request(Method::GET, &path)).await
    }

    /// A role's Linked Roles requirements, as its Links tab reads them:
    /// groups of requirements, any group of which a member meets in full.
    pub async fn role_connections(&self, guild: &str, role: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/roles/{role}/connections/configuration");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Sets a role's Linked Roles requirements, all of them; an empty list
    /// clears them, as the Links tab's Clear all does.
    pub async fn set_role_connections(
        &self,
        guild: &str,
        role: &str,
        groups: &Value,
    ) -> Result<Value> {
        let path = format!("/guilds/{guild}/roles/{role}/connections/configuration");
        self.json(with_json(self.request(Method::PUT, &path), groups))
            .await
    }

    /// Gives a role to these members at once, as Add Members does.
    pub async fn add_role_members(
        &self,
        guild: &str,
        role: &str,
        members: &[String],
    ) -> Result<Value> {
        let path = format!("/guilds/{guild}/roles/{role}/members");
        let body = json!({ "member_ids": members });
        self.json(with_json(self.request(Method::PATCH, &path), &body))
            .await
    }

    /// Changes a member's voice state, as the voice menu does: `mute` and
    /// `deaf` for the server's, and `channel_id` to move them, which with
    /// null disconnects them. Discord answers with the member, and
    /// VOICE_STATE_UPDATE.
    pub async fn modify_member_voice(&self, guild: &str, user: &str, body: &Value) -> Result<()> {
        let path = format!("/guilds/{guild}/members/{user}");
        self.empty(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    /// How many changes to `guild`'s members Discord's limits let go now.
    pub fn members_room(&self, guild: &str) -> limits::Room {
        let path = format!("/guilds/{guild}/members/0");
        self.limits.room(&limits::route(&Method::PATCH, &path))
    }

    /// Gives a member a role, or with `add` false takes it away.
    pub async fn member_role(&self, guild: &str, user: &str, role: &str, add: bool) -> Result<()> {
        let path = format!("/guilds/{guild}/members/{user}/roles/{role}");
        let method = if add { Method::PUT } else { Method::DELETE };
        self.empty(self.request(method, &path)).await
    }

    /// Times a member out until `until`, an ISO 8601 time at most 28 days
    /// away, or with none ends their timeout.
    pub async fn time_out(
        &self,
        guild: &str,
        user: &str,
        until: Option<&str>,
        reason: &str,
    ) -> Result<()> {
        let path = format!("/guilds/{guild}/members/{user}");
        let body = json!({"communication_disabled_until": until});
        let request = with_json(self.request(Method::PATCH, &path), &body);
        self.empty(audit_reason(request, reason)).await
    }

    /// Removes a member from a server; they may join again with an invite.
    pub async fn kick(&self, guild: &str, user: &str, reason: &str) -> Result<()> {
        let path = format!("/guilds/{guild}/members/{user}");
        self.empty(audit_reason(self.request(Method::DELETE, &path), reason))
            .await
    }

    /// Bans a member, deleting what they wrote in the last `delete_seconds`,
    /// up to a week.
    pub async fn ban(
        &self,
        guild: &str,
        user: &str,
        delete_seconds: u32,
        reason: &str,
    ) -> Result<()> {
        let path = format!("/guilds/{guild}/bans/{user}");
        let body = json!({"delete_message_seconds": delete_seconds.min(MAX_BAN_DELETE)});
        let request = with_json(self.request(Method::PUT, &path), &body);
        self.empty(audit_reason(request, reason)).await
    }

    /// A server's webhooks, as Integrations' Webhooks lists them; takes
    /// Manage Webhooks.
    pub async fn guild_webhooks(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/webhooks");
        self.json(self.request(Method::GET, &path)).await
    }

    /// A channel's webhooks, as Integrations in its settings lists them;
    /// takes Manage Webhooks there.
    pub async fn channel_webhooks(&self, channel: &str) -> Result<Value> {
        let path = format!("/channels/{channel}/webhooks");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Makes a webhook posting in a channel, as New Webhook does.
    pub async fn create_webhook(&self, channel: &str, name: &str) -> Result<Value> {
        let path = format!("/channels/{channel}/webhooks");
        self.json(with_json(
            self.request(Method::POST, &path),
            &json!({"name": name}),
        ))
        .await
    }

    /// Changes a webhook's name, its channel and its `avatar` (a data URI,
    /// or null for the default): those given, the rest staying as they are.
    pub async fn edit_webhook(
        &self,
        webhook: &str,
        name: Option<&str>,
        channel: Option<&str>,
        avatar: Option<&Value>,
    ) -> Result<Value> {
        let path = format!("/webhooks/{webhook}");
        let mut body = json!({});
        if let Some(name) = name {
            body["name"] = json!(name);
        }
        if let Some(channel) = channel {
            body["channel_id"] = json!(channel);
        }
        if let Some(avatar) = avatar {
            body["avatar"] = avatar.clone();
        }
        self.json(with_json(self.request(Method::PATCH, &path), &body))
            .await
    }

    pub async fn delete_webhook(&self, webhook: &str) -> Result<()> {
        let path = format!("/webhooks/{webhook}");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// A server's integrations, as Integrations' Bots and Apps lists them;
    /// takes Manage Server.
    pub async fn guild_integrations(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/integrations");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Removes an integration from a server, as Remove App does: Discord
    /// kicks its bot and deletes its webhooks. Takes Manage Server.
    pub async fn delete_integration(&self, guild: &str, integration: &str) -> Result<()> {
        let path = format!("/guilds/{guild}/integrations/{integration}");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// The permissions an app's commands have in a server, one entry for
    /// each command with any and one for the app's own: `[{id, application_id,
    /// guild_id, permissions: [{id, type, permission}]}]`.
    pub async fn command_permissions(&self, app: &str, guild: &str) -> Result<Value> {
        let path = format!("/applications/{app}/guilds/{guild}/commands/permissions");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Replaces who may use a command, or all of the app's (`command` is
    /// the app's id), in a server. It takes Manage Server and Manage Roles.
    pub async fn edit_command_permissions(
        &self,
        app: &str,
        guild: &str,
        command: &str,
        permissions: &[(String, u8, bool)],
    ) -> Result<()> {
        let path = format!("/applications/{app}/guilds/{guild}/commands/{command}/permissions");
        let permissions: Vec<Value> = permissions
            .iter()
            .map(|(id, kind, allowed)| json!({"id": id, "type": kind, "permission": allowed}))
            .collect();
        let body = json!({"permissions": permissions});
        self.empty(with_json(self.request(Method::PUT, &path), &body))
            .await
    }

    /// Up to 100 of a server's applications to join with a status,
    /// `SUBMITTED`, `APPROVED` or `REJECTED`, as Review Applications
    /// lists them: `{guild_join_requests, total}`.
    pub async fn join_requests(&self, guild: &str, status: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/requests?status={status}&limit=100");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Approves or rejects an application to join, `action` `APPROVED` or
    /// `REJECTED`.
    pub async fn act_on_join_request(
        &self,
        guild: &str,
        request: &str,
        action: &str,
    ) -> Result<Value> {
        let path = format!("/guilds/{guild}/requests/id/{request}");
        self.json(with_json(
            self.request(Method::PATCH, &path),
            &json!({"action": action}),
        ))
        .await
    }

    /// A server's soundboard sounds, as its settings' Soundboard lists
    /// them: `{items: [sound]}`.
    pub async fn guild_sounds(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/soundboard-sounds");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Adds a sound, `body` holding its `name`, `sound` (a data URI),
    /// `volume` and emoji; or changes one, without `sound`.
    pub async fn save_guild_sound(
        &self,
        guild: &str,
        sound: Option<&str>,
        body: &Value,
    ) -> Result<Value> {
        let request = match sound {
            Some(sound) => self.request(
                Method::PATCH,
                &format!("/guilds/{guild}/soundboard-sounds/{sound}"),
            ),
            None => self.request(Method::POST, &format!("/guilds/{guild}/soundboard-sounds")),
        };
        self.json(with_json(request, body)).await
    }

    pub async fn delete_guild_sound(&self, guild: &str, sound: &str) -> Result<()> {
        let path = format!("/guilds/{guild}/soundboard-sounds/{sound}");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// How many members a prune would kick: those not seen for `days`
    /// holding no role but `roles`.
    pub async fn prune_count(&self, guild: &str, days: u8, roles: &[String]) -> Result<Value> {
        let mut path = format!("/guilds/{guild}/prune?days={days}");
        for role in roles {
            let _ = write!(path, "&include_roles={}", encode(role));
        }
        self.json(self.request(Method::GET, &path)).await
    }

    /// Kicks the members a prune counts, as Prune Members does, waiting
    /// for Discord's count of them.
    pub async fn prune(&self, guild: &str, days: u8, roles: &[String]) -> Result<Value> {
        let path = format!("/guilds/{guild}/prune");
        let body = json!({"days": days, "compute_prune_count": true, "include_roles": roles});
        self.json(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Bans several members at once, as Members' selection does, deleting
    /// what they wrote in the last `delete_seconds`: Discord answers with
    /// `banned_users` and `failed_users`, and refuses when it bans none.
    pub async fn bulk_ban(
        &self,
        guild: &str,
        users: &[String],
        delete_seconds: u32,
        reason: &str,
    ) -> Result<Value> {
        let path = format!("/guilds/{guild}/bulk-ban");
        let body = json!({
            "user_ids": users,
            "delete_message_seconds": delete_seconds.min(MAX_BAN_DELETE),
        });
        let request = with_json(self.request(Method::POST, &path), &body);
        self.json(audit_reason(request, reason)).await
    }

    /// Leaves a server, as a member rather than one lurking in it.
    pub async fn leave_guild(&self, guild: &str) -> Result<()> {
        let path = format!("/users/@me/guilds/{guild}");
        self.empty(with_json(
            self.request(Method::DELETE, &path),
            &json!({"lurking": false}),
        ))
        .await
    }
}

/// Percent-encodes a path segment.
/// The most of a banned member's messages a ban deletes: a week.
pub const MAX_BAN_DELETE: u32 = 7 * 24 * 3600;

/// Discord keeps up to 512 characters of an audit log's reason.
const MAX_REASON: usize = 512;

/// Gives a moderation request the reason the audit log shows, URL-encoded as
/// Discord reads it; none when it's empty.
fn audit_reason(request: RequestBuilder, reason: &str) -> RequestBuilder {
    let reason = sent_reason(reason);
    if reason.is_empty() {
        return request;
    }
    request.header("X-Audit-Log-Reason", encode(reason))
}

/// As much of a reason as goes to Discord.
pub(crate) fn sent_reason(reason: &str) -> &str {
    let reason = reason.trim();
    let end = reason
        .char_indices()
        .nth(MAX_REASON)
        .map_or(reason.len(), |(end, _)| end);
    &reason[..end]
}
