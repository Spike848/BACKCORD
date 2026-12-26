//! Invites, scheduled events, server templates, gifts and apps'
//! authorisations.

use super::*;

/// An invite's flag that lets whoever takes it only into its voice
/// channel, for as long as they stay: Discord's `IS_GUEST_INVITE`.
const GUEST_INVITE: u64 = 1;
/// An invite's `target_type` for an Activity: an embedded application,
/// which opens in the voice channel it lands in.
const EMBEDDED_APPLICATION: u64 = 2;

impl Api {
    /// Makes an invite to a server's channel that lasts `max_age` seconds,
    /// 0 for good, and works `max_uses` times, 0 for any number, as
    /// Discord's invite dialog asks, `temporary` granting only temporary
    /// membership, and `guest` only a visit to a voice channel (Discord's
    /// `IS_GUEST_INVITE` flag); its code.
    pub async fn create_invite(
        &self,
        channel: &str,
        max_age: u32,
        max_uses: u32,
        temporary: bool,
        guest: bool,
    ) -> Result<String> {
        let path = format!("/channels/{channel}/invites");
        let mut body = json!({"max_age": max_age, "max_uses": max_uses, "temporary": temporary});
        if guest {
            body["flags"] = json!(GUEST_INVITE);
        }
        self.invite(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Makes an invite to an Activity in a server's voice channel, as
    /// Discord's "Invite friends to" an Activity does: an invite of
    /// `target_type` 2, an embedded application, naming the application
    /// by `target_application_id`; it lasts `max_age` seconds and works
    /// `max_uses` times as [`Self::create_invite`]'s; its code.
    pub async fn create_activity_invite(
        &self,
        channel: &str,
        application: &str,
        max_age: u32,
        max_uses: u32,
    ) -> Result<String> {
        let path = format!("/channels/{channel}/invites");
        let body = json!({
            "max_age": max_age,
            "max_uses": max_uses,
            "target_type": EMBEDDED_APPLICATION,
            "target_application_id": application,
        });
        self.invite(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Makes an invite to a server's channel for one person, as Discord's
    /// Invite to Server does: it works once and lasts Discord's default of
    /// a day, and `unique` asks for a new one rather than a similar one
    /// reused; its code.
    pub async fn create_invite_once(&self, channel: &str) -> Result<String> {
        let path = format!("/channels/{channel}/invites");
        let body = json!({"max_uses": 1, "unique": true});
        let request = with_json(self.request(Method::POST, &path), &body)
            .header("X-Context-Properties", context("User Invite Context Menu"));
        self.invite(request).await
    }

    /// The code of the invite a request made.
    pub(super) async fn invite(&self, request: RequestBuilder) -> Result<String> {
        let response = self.execute(request).await?;
        // Discord answers 204, with nothing, when the server paused invites.
        if response.status() == StatusCode::NO_CONTENT {
            bail!("This server has paused invites.");
        }
        let invite: Value = serde_json::from_slice(
            &response
                .bytes()
                .await
                .context("could not read Discord's answer")?,
        )
        .context("could not understand Discord's answer")?;
        invite["code"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| anyhow!("Discord made no invite."))
    }

    /// An invite, as Discord's client asks before joining by it: with the
    /// server's member and online counts, when it expires and what joining
    /// would let this account do. `typed` is what someone typed into Join a
    /// Server, which the client sends along.
    pub async fn resolve_invite(&self, code: &str, typed: Option<&str>) -> Result<Value> {
        let mut path = format!(
            "/invites/{}?with_counts=true&with_expiration=true&with_permissions=true",
            encode(code)
        );
        if let Some(typed) = typed {
            let _ = write!(path, "&inputValue={}", encode(typed));
        }
        self.json(self.request(Method::GET, &path)).await
    }

    /// A server's scheduled event, with how many people are interested
    /// in it, as Discord's client asks before showing it.
    pub async fn scheduled_event(&self, guild: &str, event: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/scheduled-events/{event}?with_user_count=true");
        self.json(self.request(Method::GET, &path)).await
    }

    /// This account's scheduled-event subscriptions in a server.
    pub async fn own_scheduled_events(&self, guild: &str) -> Result<Value> {
        let path = format!("/users/@me/scheduled-events?guild_ids={guild}");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Marks this account interested in a server's scheduled event, or
    /// no longer interested in it.
    pub async fn set_scheduled_event_interest(
        &self,
        guild: &str,
        event: &str,
        interested: bool,
    ) -> Result<()> {
        let path = format!("/guilds/{guild}/scheduled-events/{event}/users/@me");
        let request = if interested {
            with_json(
                self.request(Method::PUT, &path),
                &json!({ "response": scheduled_event::INTERESTED }),
            )
        } else {
            self.request(Method::DELETE, &path)
        };
        self.empty(request).await
    }

    /// Answers for one occurrence of a recurring event, by its id
    /// ([`scheduled_event::occurrence_id`]): interested in it, not
    /// interested in it, or no answer of its own (none), following the
    /// series again.
    pub async fn set_scheduled_event_occurrence(
        &self,
        guild: &str,
        event: &str,
        occurrence: &str,
        interested: Option<bool>,
    ) -> Result<()> {
        let path = format!("/guilds/{guild}/scheduled-events/{event}/{occurrence}/users/@me");
        let request = match interested {
            Some(interested) => with_json(
                self.request(Method::PUT, &path),
                &json!({ "response": if interested {
                    scheduled_event::INTERESTED
                } else {
                    scheduled_event::UNINTERESTED
                } }),
            ),
            None => self.request(Method::DELETE, &path),
        };
        self.empty(request).await
    }

    /// A server's scheduled and active events, with how many are
    /// interested in each, as Discord's client asks when its Events
    /// dialog opens.
    pub async fn scheduled_events(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/scheduled-events?with_user_count=true");
        self.json(self.request(Method::GET, &path)).await
    }

    /// The first hundred people interested in an event, with their
    /// server profiles, for Who's interested.
    pub async fn scheduled_event_users(&self, guild: &str, event: &str) -> Result<Value> {
        let path =
            format!("/guilds/{guild}/scheduled-events/{event}/users?limit=100&with_member=true");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Makes a scheduled event, or changes the one `event` names, with
    /// `body` as [`scheduled_event::EventForm::body`] or a status
    /// change gives it.
    pub async fn save_scheduled_event(
        &self,
        guild: &str,
        event: Option<&str>,
        body: &Value,
    ) -> Result<Value> {
        let request = match event {
            Some(event) => self.request(
                Method::PATCH,
                &format!("/guilds/{guild}/scheduled-events/{event}"),
            ),
            None => self.request(Method::POST, &format!("/guilds/{guild}/scheduled-events")),
        };
        self.json(with_json(request, body)).await
    }

    /// Changes or skips one occurrence of a recurring event, with `body`
    /// as [`scheduled_event::exception_body`] gives it.
    pub async fn save_scheduled_event_exception(
        &self,
        guild: &str,
        event: &str,
        body: &Value,
    ) -> Result<Value> {
        let path = format!("/guilds/{guild}/scheduled-events/{event}/exceptions");
        self.json(with_json(self.request(Method::POST, &path), body))
            .await
    }

    /// Puts one occurrence of a recurring event back as its series has it,
    /// by its exception id.
    pub async fn delete_scheduled_event_exception(
        &self,
        guild: &str,
        event: &str,
        exception: &str,
    ) -> Result<()> {
        let path = format!("/guilds/{guild}/scheduled-events/{event}/exceptions/{exception}");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// Deletes a scheduled event.
    pub async fn delete_scheduled_event(&self, guild: &str, event: &str) -> Result<()> {
        let path = format!("/guilds/{guild}/scheduled-events/{event}");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// Makes a server, with `body` as
    /// [`crate::guild_template::create_body`] gives it.
    pub async fn create_guild(&self, body: &Value) -> Result<Value> {
        self.json(with_json(self.request(Method::POST, "/guilds"), body))
            .await
    }

    /// A server template, by its code.
    pub async fn guild_template(&self, code: &str) -> Result<Value> {
        let path = format!("/guilds/templates/{}", encode(code));
        self.json(self.request(Method::GET, &path)).await
    }

    /// Makes a server from a template.
    pub async fn create_guild_from_template(&self, code: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/templates/{}", encode(code));
        self.json(with_json(self.request(Method::POST, &path), body))
            .await
    }

    /// A gift code, with the subscription plan it grants, as Discord's
    /// client asks for a gift link in a message: without the SKU's
    /// application, which BACKCORD doesn't show.
    pub async fn gift_code(&self, code: &str) -> Result<Value> {
        let path = format!(
            "/entitlements/gift-codes/{}?with_application=false&with_subscription_plan=true",
            encode(code)
        );
        self.json(self.request(Method::GET, &path)).await
    }

    /// Redeems a gift code for this account, in the channel its link was
    /// opened in when it was one, as Discord's client sends it without a
    /// payment source; the entitlement it grants.
    pub async fn redeem_gift_code(&self, code: &str, channel: Option<&str>) -> Result<Value> {
        let path = format!("/entitlements/gift-codes/{}/redeem", encode(code));
        let body = json!({"channel_id": channel, "gateway_checkout_context": null});
        self.json(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// What authorizing an application would do, as Discord's client asks
    /// before showing it; `query` is [`crate::oauth::Request::preview_query`].
    pub async fn oauth_preview(&self, query: &str) -> Result<Value> {
        let path = format!("/oauth2/authorize?{query}");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Authorizes an application, with the query
    /// [`crate::oauth::Request::authorize_query`] makes, in the server
    /// `guild` when it installs to one, with a bot's `permissions`; the
    /// answer says where Discord sends the person next.
    pub async fn authorize_oauth(
        &self,
        query: &str,
        user_install: bool,
        guild: Option<&str>,
        permissions: Option<u64>,
    ) -> Result<Value> {
        let path = format!("/oauth2/authorize?{query}");
        let body = json!({
            "authorize": true,
            "integration_type": u64::from(user_install),
            "guild_id": guild,
            "permissions": permissions.map(|bits| bits.to_string()),
        });
        self.json(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// This account's friend invites (`type` 2), as Add Friend lists them.
    pub async fn friend_invites(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/invites"))
            .await
    }

    /// Makes a friend invite: a link anyone opens to become this account's
    /// friend, for a week and a few uses, as Discord gives it.
    pub async fn create_friend_invite(&self) -> Result<Value> {
        self.json(with_json(
            self.request(Method::POST, "/users/@me/invites"),
            &json!({}),
        ))
        .await
    }

    /// Revokes every friend invite of this account.
    pub async fn revoke_friend_invites(&self) -> Result<()> {
        self.json_or_null(self.request(Method::DELETE, "/users/@me/invites"))
            .await
            .map(drop)
    }

    /// Joins a server by an invite, from this gateway `session`, as
    /// Discord's client does; `context` says where, as
    /// [`crate::invite::Preview::context`] makes it. Discord may ask for a
    /// [`Captcha`] first, whose solution goes with the next try.
    pub async fn accept_invite(
        &self,
        code: &str,
        session: &str,
        context: &Value,
        solved: Option<(&Captcha, &str)>,
    ) -> Result<Value> {
        let path = format!("/invites/{}", encode(code));
        let body = json!({"session_id": session});
        let mut request = with_json(self.request(Method::POST, &path), &body)
            .header("X-Context-Properties", encoded_context(context));
        if let Some((captcha, solution)) = solved {
            for (name, value) in captcha.headers(solution) {
                request = request.header(name, value);
            }
        }
        self.json_unless_solved(request, solved.is_some()).await
    }
}
