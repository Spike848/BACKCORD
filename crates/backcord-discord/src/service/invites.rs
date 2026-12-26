//! Invites, scheduled events, gifts and apps' authorisations.

use super::*;

impl Discord {
    /// The gifts this account may give, by kind, each with the links made
    /// for it that still work.
    pub async fn gifts(&self) -> Result<Vec<crate::inventory::Gifts>> {
        let (giftable, codes) =
            tokio::try_join!(self.api.giftable_entitlements(), self.api.gift_codes())?;
        Ok(crate::inventory::gifts(
            crate::inventory::giftables(&giftable),
            crate::inventory::gift_codes(&codes),
            now_ms(),
        ))
    }

    /// Makes a link for one of the gifts of `sku` and `plan`.
    pub async fn make_gift_code(
        &self,
        sku: &str,
        plan: Option<&str>,
    ) -> Result<crate::inventory::GiftCode> {
        let answer = self.api.create_gift_code(sku, plan).await?;
        crate::inventory::gift_code(&answer).context("Discord's answer had no gift link")
    }

    /// Revokes a gift link this account made.
    pub async fn revoke_gift_code(&self, code: &str) -> Result<()> {
        self.api.revoke_gift_code(code).await
    }

    /// Makes an invite to a server's channel; its code. See
    /// [`Api::create_invite`].
    pub async fn create_invite(
        &self,
        channel: &str,
        max_age: u32,
        max_uses: u32,
        temporary: bool,
        guest: bool,
    ) -> Result<String> {
        self.api
            .create_invite(channel, max_age, max_uses, temporary, guest)
            .await
    }

    /// Makes an invite to an Activity, by its application, in a server's
    /// voice channel; its code. See [`Api::create_activity_invite`].
    pub async fn create_activity_invite(
        &self,
        channel: &str,
        application: &str,
        max_age: u32,
        max_uses: u32,
    ) -> Result<String> {
        self.api
            .create_activity_invite(channel, application, max_age, max_uses)
            .await
    }

    /// Invites `user` to a server as Discord's Invite to Server does: makes
    /// an invite to its `channel` that works once and sends its link in a
    /// message to their DM, which opening finds or starts. The DM's and the
    /// message's gateway events show both.
    ///
    /// With `event`, the link is to a scheduled event, `?event=` its id, as
    /// Discord's "Invite friends to event" sends it.
    pub async fn send_invite(&self, user: &str, channel: &str, event: Option<&str>) -> Result<()> {
        let code = self.api.create_invite_once(channel).await?;
        let link = match event {
            Some(event) => format!("https://discord.gg/{code}?event={event}"),
            None => format!("https://discord.gg/{code}"),
        };
        self.send_invite_link(user, &link).await
    }

    /// Sends a Discord user an invite link already made, such as an
    /// Activity's, in a message to their DM, opening it if need be.
    pub async fn send_invite_link(&self, user: &str, link: &str) -> Result<()> {
        let dm = self.dm_with(user).await?;
        let nonce = crate::message::nonce();
        let sent = self
            .api
            .send_from("context_menu", &dm, link, &nonce, false)
            .await?;
        self.write_names().learn_message(None, &sent);
        Ok(())
    }

    /// What an invite shows before joining by it, by its code; see
    /// [`Api::resolve_invite`]. An invite that isn't to a server, which
    /// BACKCORD doesn't join, is refused.
    pub async fn invite(&self, code: &str, typed: Option<&str>) -> Result<invite::Preview> {
        let invite = self.api.resolve_invite(code, typed).await?;
        invite::Preview::of(&invite).context("This invite isn't to a server.")
    }

    /// Joins a server by the invite `preview` shows, as Discord's client
    /// does from `from`, showing each captcha Discord asks for first:
    /// `captcha` hears its page's address. The server's GUILD_CREATE
    /// follows, and a snapshot lists it.
    pub async fn join_invite(
        &self,
        preview: &invite::Preview,
        from: invite::JoinFrom,
        captcha: impl FnMut(&str),
    ) -> Result<invite::Joined> {
        let (reply, answer) = oneshot::channel();
        self.requests
            .send(Request::Session(reply))
            .map_err(|_| anyhow!("Discord isn't connected. Restart BACKCORD and try again."))?;
        let session = answer
            .await
            .ok()
            .flatten()
            .context("Discord isn't connected yet. Try again in a moment.")?;
        let (api, session, context) = (&self.api, &session, &preview.context(from));
        let answer = crate::captcha::solving(
            |solved| async move {
                let solved = solved
                    .as_ref()
                    .map(|(captcha, solution)| (captcha, solution.as_str()));
                api.accept_invite(&preview.code, session, context, solved)
                    .await
            },
            captcha,
        )
        .await?;
        Ok(invite::Joined::of(&answer, preview))
    }

    /// What a server's scheduled event shows from its link, and
    /// whether this account is interested in it; see
    /// [`Api::scheduled_event`].
    pub async fn scheduled_event(
        &self,
        guild: &str,
        event: &str,
    ) -> Result<scheduled_event::Preview> {
        let (found, own) = tokio::try_join!(
            self.api.scheduled_event(guild, event),
            self.api.own_scheduled_events(guild)
        )?;
        let interested = scheduled_event::interested_in(&own, event);
        scheduled_event::Preview::of(&found, interested)
            .context("This event is not in that server.")
    }

    /// A server's scheduled and active events, with their counts and this
    /// account's interest, which the snapshot then keeps in place of those
    /// GUILD_CREATE gave; the gateway's events keep them current after.
    pub async fn load_events(&self, guild: &str) -> Result<()> {
        let (list, own) = tokio::try_join!(
            self.api.scheduled_events(guild),
            self.api.own_scheduled_events(guild)
        )?;
        let _ = self.requests.send(Request::Events {
            guild: guild.to_owned(),
            events: scheduled_event::listed(&list, &own),
        });
        Ok(())
    }

    /// Who is interested in a server's event, the first hundred.
    pub async fn event_users(
        &self,
        guild: &str,
        event: &str,
    ) -> Result<Vec<scheduled_event::EventUser>> {
        let answer = self.api.scheduled_event_users(guild, event).await?;
        Ok(scheduled_event::users(&answer))
    }

    /// Makes a scheduled event, or changes the one `event` names; its
    /// GUILD_SCHEDULED_EVENT_CREATE or _UPDATE lists it.
    pub async fn save_event(&self, guild: &str, event: Option<&str>, body: &Value) -> Result<()> {
        self.api.save_scheduled_event(guild, event, body).await?;
        Ok(())
    }

    /// Changes or skips the occurrence of a recurring event that would
    /// start at `original` (ISO 8601): skipped when `canceled`, else at
    /// `start` and `end`; its GUILD_SCHEDULED_EVENT_EXCEPTION_CREATE or
    /// _UPDATE keeps it.
    pub async fn save_event_exception(
        &self,
        guild: &str,
        event: &str,
        original: &str,
        canceled: bool,
        start: Option<&str>,
        end: Option<&str>,
    ) -> Result<()> {
        let body = scheduled_event::exception_body(original, canceled, start, end);
        self.api
            .save_scheduled_event_exception(guild, event, &body)
            .await?;
        Ok(())
    }

    /// Puts an occurrence back as its series has it, by its id; its
    /// GUILD_SCHEDULED_EVENT_EXCEPTION_DELETE forgets the exception.
    pub async fn delete_event_exception(
        &self,
        guild: &str,
        event: &str,
        exception: &str,
    ) -> Result<()> {
        self.api
            .delete_scheduled_event_exception(guild, event, exception)
            .await
    }

    /// Marks this account interested in a server's scheduled event, or
    /// no longer interested in it.
    pub async fn set_event_interest(
        &self,
        guild: &str,
        event: &str,
        interested: bool,
    ) -> Result<()> {
        self.api
            .set_scheduled_event_interest(guild, event, interested)
            .await
    }

    /// Answers for one occurrence of a recurring event; see
    /// [`Api::set_scheduled_event_occurrence`]. Its USER_ADD or _REMOVE
    /// keeps the event's answer.
    pub async fn set_occurrence_interest(
        &self,
        guild: &str,
        event: &str,
        occurrence: &str,
        interested: Option<bool>,
    ) -> Result<()> {
        self.api
            .set_scheduled_event_occurrence(guild, event, occurrence, interested)
            .await
    }

    /// What a gift shows before it is redeemed, by its code; see
    /// [`Api::gift_code`]. An answer without a gift code is refused.
    pub async fn gift(&self, code: &str) -> Result<gift::Preview> {
        let gift = self.api.gift_code(code).await?;
        gift::Preview::of(&gift).context("Discord didn't answer with a gift.")
    }

    /// Redeems the gift with this code for this account; `channel` is
    /// where its link was opened, when it was a channel. Discord sends
    /// the entitlement it grants over the gateway.
    pub async fn redeem_gift(&self, code: &str, channel: Option<&str>) -> Result<()> {
        self.api.redeem_gift_code(code, channel).await.map(drop)
    }

    /// What authorizing the application `request` names would do; see
    /// [`Api::oauth_preview`].
    pub async fn oauth_preview(&self, request: &oauth::Request) -> Result<oauth::Preview> {
        let answer = self.api.oauth_preview(&request.preview_query()).await?;
        oauth::Preview::of(&answer, request).context("Discord doesn't know that application.")
    }

    /// Authorizes the application `request` names, in the server
    /// `guild` when it installs to one; the address Discord sends the
    /// person to next.
    pub async fn authorize_oauth(
        &self,
        request: &oauth::Request,
        guild: Option<&str>,
    ) -> Result<String> {
        let answer = self
            .api
            .authorize_oauth(
                &request.authorize_query(),
                request.user_install,
                guild,
                request.permissions,
            )
            .await?;
        // Discord's client reads `location`; docs.discord.food names it
        // `url`.
        answer["location"]
            .as_str()
            .or_else(|| answer["url"].as_str())
            .map(str::to_owned)
            .context("Discord authorized it without saying where to go next.")
    }
}
