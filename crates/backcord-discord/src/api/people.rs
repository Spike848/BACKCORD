//! Friends, DMs, groups, profiles and notes.

use super::*;

impl Api {
    /// A user's profile, with what they share with this account, and their
    /// profile in `guild`.
    pub async fn profile(&self, user: &str, guild: Option<&str>) -> Result<Value> {
        let mut path = format!(
            "/users/{user}/profile?with_mutual_guilds=true&with_mutual_friends=true&with_mutual_friends_count=false"
        );
        if let Some(guild) = guild {
            let _ = write!(path, "&guild_id={guild}");
        }
        self.json(self.request(Method::GET, &path)).await
    }

    /// The feed behind the member list's Activity panel, from where
    /// `refresh_token` left off; see [`crate::activity_feed`].
    pub async fn activity_feed(&self, refresh_token: Option<&str>) -> Result<Value> {
        let mut path =
            "/content-inventory/users/@me?for_game_profile=false&feature=inbox".to_owned();
        if let Some(token) = refresh_token {
            let _ = write!(path, "&refresh_token={}", encode(token));
        }
        self.json(self.request(Method::GET, &path)).await
    }

    /// A user's levelling badges, with their levels and how far along they
    /// are: `{"badges": [...]}`. The tooltips of a profile's badges show it.
    pub async fn badges(&self, user: &str) -> Result<Value> {
        self.json(self.request(Method::GET, &format!("/users/{user}/badges")))
            .await
    }

    /// A shop product, such as the profile effect of a SKU, as the client
    /// fetches it to show the effect.
    /// Every category the shop has sold, each with its products, as the
    /// shop's catalog reads them: some 3 MB, which [`crate::profile::shop_frames`]
    /// reads. `/collectibles-shop` holds only the featured categories, and
    /// takes no `tab` of frames.
    pub async fn collectibles_categories(&self) -> Result<impl std::ops::Deref<Target = [u8]>> {
        let response = self
            .execute(self.request(
                Method::GET,
                "/collectibles-categories/v2?include_bundles=false",
            ))
            .await?;
        noted_bytes(response, self.stall)
            .await
            .context("could not read Discord's answer")
    }

    /// This account's badges, every one Discord has, as the profile editor
    /// fetches them: `{badges: [{badge_id, name, owned, hidden, ...}]}`.
    /// This account with its analytics token, which `/science` takes.
    pub(crate) async fn analytics_token(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me?with_analytics_token=true"))
            .await
    }

    /// The desktop client's telemetry, as BadgeFarmer sends it.
    pub(crate) async fn science(&self, body: &Value) -> Result<()> {
        self.empty(with_json(self.request(Method::POST, "/science"), body))
            .await
    }

    pub async fn my_badges(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/badges"))
            .await
    }

    /// Saves which of this account's badges show, and in what order.
    pub async fn badge_settings(&self, body: &Value) -> Result<Value> {
        self.json(with_json(
            self.request(Method::PATCH, "/users/@me/badges/settings"),
            body,
        ))
        .await
    }

    /// Replaces this account's board with `{widgets: [...]}`; Discord
    /// answers with the widgets it kept.
    pub(crate) async fn set_widgets(&self, body: &Value) -> Result<()> {
        self.empty(with_json(
            self.request(Method::PUT, "/users/@me/widgets"),
            body,
        ))
        .await
    }

    /// The games Discord suggests for this account's board:
    /// `{suggested_games: [id], suggested_wishlist_games: [id]}`.
    pub(crate) async fn suggested_games(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/widgets/suggested-games"))
            .await
    }

    /// The people Discord suggests as friends: `[{suggested_user, reasons,
    /// mutual_friends_count, contact_names}]`.
    pub(crate) async fn friend_suggestions(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/friend-suggestions"))
            .await
    }

    /// Takes someone off the friend suggestions.
    pub(crate) async fn dismiss_friend_suggestion(&self, user: &str) -> Result<()> {
        let path = format!("/friend-suggestions/{}", encode(user));
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// Opens the DM with `user`, or finds the one already open; returns its channel id.
    pub async fn open_dm(&self, user: &str) -> Result<String> {
        let channel = self.open_dm_channel(user).await?;
        crate::changes::text("/users/@me/channels", &channel, "id")
            .map(str::to_owned)
            .context("Discord didn't open the DM.")
    }

    /// The DM with `user` as Discord opens it: its channel object. A bot
    /// names the person as `recipient_id`, as Discord documents for bots.
    pub async fn open_dm_channel(&self, user: &str) -> Result<Value> {
        let body = if crate::botlogin::is_bot(&self.token()) {
            json!({"recipient_id": user})
        } else {
            json!({"recipients": [user]})
        };
        let channel = self
            .json(with_json(
                self.request(Method::POST, "/users/@me/channels"),
                &body,
            ))
            .await?;
        anyhow::ensure!(
            crate::changes::text("/users/@me/channels", &channel, "id").is_some(),
            "Discord didn't open the DM."
        );
        Ok(channel)
    }

    /// Makes a group DM with `recipients`, as adding friends to a one-to-one
    /// DM does, which stays as it was; returns its channel id.
    pub async fn create_group(&self, recipients: &[String]) -> Result<String> {
        let body = json!({"recipients": recipients});
        let channel = self
            .json(with_json(
                self.request(Method::POST, "/users/@me/channels"),
                &body,
            ))
            .await?;
        crate::changes::text("/users/@me/channels", &channel, "id")
            .map(str::to_owned)
            .context("Discord didn't make the group.")
    }

    /// Adds `user` to a group DM.
    pub async fn add_recipient(&self, channel: &str, user: &str) -> Result<()> {
        let path = format!("/channels/{channel}/recipients/{user}");
        self.empty(with_json(self.request(Method::PUT, &path), &json!({})))
            .await
    }

    /// Takes `user` out of a group DM, as only its owner may; Discord
    /// answers with CHANNEL_RECIPIENT_REMOVE.
    pub async fn remove_recipient(&self, channel: &str, user: &str) -> Result<()> {
        let path = format!("/channels/{channel}/recipients/{user}");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// Gives a group DM to `user`, one of its recipients, as only its owner
    /// may: `PATCH /channels/{id}` with `{"owner": user}`. Discord answers
    /// with CHANNEL_UPDATE, whose `owner_id` is theirs.
    pub async fn set_group_owner(&self, channel: &str, user: &str) -> Result<()> {
        self.edit_channel(channel, &json!({ "owner": user })).await
    }

    /// Sends `user` a friend request. `place` is where in Discord's client this
    /// happens, which it tells Discord with each change to a relationship, such
    /// as "User Profile" or "Friends".
    pub async fn add_friend(&self, user: &str, place: &str) -> Result<()> {
        let path = format!("/users/@me/relationships/{user}");
        let request = with_json(self.request(Method::PUT, &path), &json!({}));
        self.empty(request.header("X-Context-Properties", context(place)))
            .await
    }

    /// Sends `user`, whom Discord suggested, a friend request from the
    /// suggestions.
    pub(crate) async fn add_suggested_friend(&self, user: &str) -> Result<()> {
        let path = format!("/users/@me/relationships/{user}");
        let body = json!({ "from_friend_suggestion": true });
        let request = with_json(self.request(Method::PUT, &path), &body);
        self.empty(request.header("X-Context-Properties", context("Friends")))
            .await
    }

    /// Accepts the friend request `user` sent this account. Discord wants it
    /// said that a stranger's request is welcome: one from someone with no
    /// friend and no small server in common needs `confirm_stranger_request`,
    /// and is refused with 80013 without it.
    pub async fn accept_friend(&self, user: &str, place: &str) -> Result<()> {
        let path = format!("/users/@me/relationships/{user}");
        let body = json!({ "confirm_stranger_request": true });
        let request = with_json(self.request(Method::PUT, &path), &body);
        self.empty(request.header("X-Context-Properties", context(place)))
            .await
    }

    /// Sends a friend request to whoever has `username`.
    pub async fn add_friend_by_username(&self, username: &str) -> Result<()> {
        let body = json!({"username": username, "discriminator": null});
        let request = with_json(
            self.request(Method::POST, "/users/@me/relationships"),
            &body,
        );
        self.empty(request.header("X-Context-Properties", context("Add Friend")))
            .await
    }

    /// Ignores a friend request, cancels one, or ends a friendship.
    pub async fn remove_relationship(&self, user: &str, place: &str) -> Result<()> {
        let path = format!("/users/@me/relationships/{user}");
        let request = self.request(Method::DELETE, &path);
        self.empty(request.header("X-Context-Properties", context(place)))
            .await
    }

    /// Blocks `user`, which ends a friendship or friend request with them.
    pub async fn block(&self, user: &str, place: &str) -> Result<()> {
        let path = format!("/users/@me/relationships/{user}");
        let request = with_json(self.request(Method::PUT, &path), &json!({"type": 2}));
        self.empty(request.header("X-Context-Properties", context(place)))
            .await
    }

    /// Ignores `user`, or stops ignoring them: Discord hides their messages
    /// and quiets their DMs, and they aren't told.
    pub async fn ignore(&self, user: &str, ignore: bool) -> Result<()> {
        let path = format!("/users/@me/relationships/{user}/ignore");
        let method = if ignore { Method::PUT } else { Method::DELETE };
        self.empty(self.request(method, &path)).await
    }

    /// Sets the nickname this account gives a friend, or clears it with an
    /// empty one.
    pub async fn set_friend_nickname(&self, user: &str, nickname: &str) -> Result<()> {
        let path = format!("/users/@me/relationships/{user}");
        let nickname = (!nickname.is_empty()).then_some(nickname);
        let body = json!({"nickname": nickname});
        self.empty(with_json(self.request(Method::PATCH, &path), &body))
            .await
    }

    /// This account's note on `user`; empty when it has none.
    pub async fn note(&self, user: &str) -> Result<String> {
        let path = format!("/users/@me/notes/{user}");
        match self.json(self.request(Method::GET, &path)).await {
            Ok(answer) => Ok(answer["note"].as_str().unwrap_or_default().to_owned()),
            // Discord keeps no empty notes.
            Err(error)
                if matches!(
                    error.downcast_ref::<Refused>(),
                    Some(Refused(StatusCode::NOT_FOUND))
                ) =>
            {
                Ok(String::new())
            }
            Err(error) => Err(error),
        }
    }

    /// Sets this account's note on `user`, or removes it with an empty one.
    pub async fn set_note(&self, user: &str, note: &str) -> Result<()> {
        let path = format!("/users/@me/notes/{user}");
        let body = json!({"note": note});
        self.empty(with_json(self.request(Method::PUT, &path), &body))
            .await
    }

    /// Closes a DM, which leaves the DM list until either side writes again.
    pub async fn close_dm(&self, channel: &str) -> Result<()> {
        let path = format!("/channels/{channel}");
        self.json(self.request(Method::DELETE, &path))
            .await
            .map(drop)
    }

    /// Leaves a group DM; with `silent`, as its dialog's "Leave without
    /// notifying other members" does, Discord posts no message that this
    /// account left. Discord's client sends `silent` either way.
    pub async fn leave_group(&self, channel: &str, silent: bool) -> Result<()> {
        let path = format!("/channels/{channel}?silent={silent}");
        self.json(self.request(Method::DELETE, &path))
            .await
            .map(drop)
    }

    /// Leaves up to [`BULK_LEAVE_MOST`] group DMs at once, telling none of
    /// their members, as Clean Up Inactive Group DMs does. Discord sends
    /// a CHANNEL_DELETE for each.
    pub async fn bulk_leave_groups(&self, channels: &[String]) -> Result<()> {
        let body = json!({ "channel_ids": channels });
        self.empty(with_json(
            self.request(Method::POST, "/users/@me/channels/bulk-leave"),
            &body,
        ))
        .await
    }

    /// Makes an invite link to a group DM, as its Add Friends popout's "Or,
    /// send an invite link" does: a group's invite takes only `max_age`,
    /// and lasts [`GROUP_INVITE_AGE`]; its code.
    pub async fn create_group_invite(&self, channel: &str) -> Result<String> {
        let path = format!("/channels/{channel}/invites");
        let body = json!({ "max_age": GROUP_INVITE_AGE });
        self.invite(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Chooses the server whose tag this account wears, or none, as Discord's
    /// profile editor saves it. USER_UPDATE follows.
    pub async fn set_server_tag(&self, server: Option<&str>) -> Result<()> {
        let body = serde_json::json!({
            "identity_guild_id": server,
            "identity_enabled": server.is_some(),
        });
        self.empty(with_json(
            self.request(Method::PUT, "/users/@me/clan"),
            &body,
        ))
        .await
    }
}
