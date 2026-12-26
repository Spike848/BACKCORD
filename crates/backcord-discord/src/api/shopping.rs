//! Discord's shop, boosts, gift codes, quests, and what the pickers show.

use super::*;

impl Api {
    /// The collectible products this account owns, as the client's shop and
    /// profile editor fetch them.
    pub async fn collectibles_purchases(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/collectibles-purchases"))
            .await
    }

    pub async fn collectibles_product(&self, sku: &str) -> Result<Value> {
        self.json(self.request(Method::GET, &format!("/collectibles-products/{sku}")))
            .await
    }

    /// The shop's catalog as its pages read it: every category on sale,
    /// bundles and each variant of a product among its products.
    pub async fn shop_catalog(&self) -> Result<impl std::ops::Deref<Target = [u8]>> {
        let response = self
            .execute(self.request(
                Method::GET,
                "/collectibles-categories/v2?include_bundles=true&variants_return_style=1",
            ))
            .await?;
        noted_bytes(response, self.stall)
            .await
            .context("could not read Discord's answer")
    }

    /// This account's Orbs: `{balance}`.
    pub async fn orbs_balance(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/virtual-currency/balance"))
            .await
    }

    /// This account's saved payment methods, as Discord's checkout lists
    /// them: a card's brand and last four digits, never its number.
    pub async fn payment_sources(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/billing/payment-sources"))
            .await
    }

    /// What buying `sku` through the saved method `source` would charge,
    /// taxes and all, as Discord's checkout previews it.
    pub async fn purchase_preview(
        &self,
        sku: &str,
        source: &str,
        currency: Option<&str>,
        gift: bool,
        load_id: &str,
    ) -> Result<Value> {
        let mut path = format!(
            "/store/skus/{sku}/purchase?payment_source_id={source}&gift={gift}&load_id={}",
            encode(load_id)
        );
        if let Some(currency) = currency {
            let _ = write!(path, "&currency={}", encode(currency));
        }
        self.json(self.request(Method::GET, &path)).await
    }

    /// Buys `sku` with `body` (see [`crate::shop::purchase_body`]), once,
    /// with the solution of the captcha Discord asked for before, if any.
    pub async fn purchase(
        &self,
        sku: &str,
        body: &Value,
        solved: Option<(&Captcha, &str)>,
    ) -> Result<Value> {
        let mut request = self.request(Method::POST, &format!("/store/skus/{sku}/purchase"));
        if let Some((captcha, solution)) = solved {
            for (name, value) in captcha.headers(solution) {
                request = request.header(name, value);
            }
        }
        self.purchase_once(with_json(request, body)).await
    }

    /// Claims `sku` with Orbs, once, as the checkout `checkout_id`.
    pub async fn redeem_orbs(
        &self,
        sku: &str,
        checkout_id: &str,
        solved: Option<(&Captcha, &str)>,
    ) -> Result<Value> {
        let mut request = self.request(
            Method::POST,
            &format!("/virtual-currency/skus/{sku}/redeem"),
        );
        if let Some((captcha, solution)) = solved {
            for (name, value) in captcha.headers(solution) {
                request = request.header(name, value);
            }
        }
        self.purchase_once(with_json(
            request,
            &json!({"checkout_session_id": checkout_id}),
        ))
        .await
    }

    /// Whether `recipient` may be given `sku`: `{valid}`.
    pub async fn gift_recipient(&self, recipient: &str, sku: &str) -> Result<Value> {
        self.json(self.request(
            Method::GET,
            &format!(
                "/users/@me/valid-collectibles-gift-recipient?recipient_id={recipient}&sku_id={sku}"
            ),
        ))
        .await
    }

    /// This account's last avatars, at most six: `{avatars: [{id,
    /// storage_hash, description}]}`.
    pub(crate) async fn recent_avatars(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/avatars"))
            .await
    }

    /// Takes one of the last avatars off the list, by its id.
    pub(crate) async fn delete_recent_avatar(&self, id: &str) -> Result<()> {
        let path = format!("/users/@me/avatars/{}", encode(id));
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// What someone did lately, as the client fetches it for their profile's
    /// Activity tab: `{entries: [{content_type, extra, ...}]}`.
    pub async fn outbox(&self, user: &str) -> Result<Value> {
        let path = format!("/content-inventory/users/{user}/outbox");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Games by their ids, at most [`crate::widgets::GAMES_AT_ONCE`], as the
    /// client fetches them for a profile's widgets: `[{id, name, media: {icon,
    /// cover}, ...}]`, without those Discord doesn't know.
    pub async fn games(&self, ids: &[&str]) -> Result<Value> {
        let query: Vec<_> = ids.iter().map(|id| format!("game_ids={id}")).collect();
        let path = format!("/games?{}", query.join("&"));
        self.json(self.request(Method::GET, &path)).await
    }

    /// Game Mentions: the games whose names match `query`, as the client's
    /// game search fetches them: `[{id, name, icon}]`.
    pub async fn games_autocomplete(&self, query: &str) -> Result<Value> {
        let query: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
        let path = format!("/games/autocomplete?q={query}&filter_group=default");
        self.json(self.request(Method::GET, &path)).await
    }

    /// A wishlist, its owner's or anyone's, as the client fetches it for a
    /// profile: `{id, user_id, wishlist_items: [{sku_id, sku_name, sku, ...}]}`.
    pub async fn wishlist(&self, id: &str) -> Result<Value> {
        let path = format!("/wishlists/{id}?source=user_profile");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Accepts a message request, which makes it an ordinary DM.
    pub async fn accept_request(&self, channel: &str) -> Result<()> {
        let path = format!("/channels/{channel}/recipients/@me");
        // 2 is ACCEPTED.
        let body = json!({"consent_status": 2});
        self.empty(with_json(self.request(Method::PUT, &path), &body))
            .await
    }

    /// Ignores a message request: it leaves this account's DMs, and the
    /// sender isn't told.
    pub async fn ignore_request(&self, channel: &str) -> Result<()> {
        let path = format!("/channels/{channel}/recipients/@me");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// The GIF picker's home: trending terms, each with a GIF, and trending GIFs.
    pub async fn gifs_trending(&self) -> Result<Value> {
        let path = format!(
            "/gifs/trending?media_format={}&locale={}",
            crate::gifs::MEDIA_FORMAT,
            crate::gifs::LOCALE
        );
        self.json(self.request(Method::GET, &path)).await
    }

    /// The GIFs trending now, for the picker's "Trending GIFs".
    pub async fn gifs_trending_gifs(&self) -> Result<Value> {
        let path = format!(
            "/gifs/trending-gifs?media_format={}&locale={}",
            crate::gifs::MEDIA_FORMAT,
            crate::gifs::LOCALE
        );
        self.json(self.request(Method::GET, &path)).await
    }

    /// GIFs for `query`, as many as Discord gives at once.
    pub async fn gifs_search(&self, query: &str) -> Result<Value> {
        let path = format!(
            "/gifs/search?q={}&media_format={}&locale={}",
            encode(query),
            crate::gifs::MEDIA_FORMAT,
            crate::gifs::LOCALE
        );
        self.json(self.request(Method::GET, &path)).await
    }

    /// Terms like `query` to search for instead.
    pub async fn gifs_suggest(&self, query: &str, limit: u32) -> Result<Value> {
        let path = format!(
            "/gifs/suggest?q={}&limit={limit}&locale={}",
            encode(query),
            crate::gifs::LOCALE
        );
        self.json(self.request(Method::GET, &path)).await
    }

    /// Tells the provider which GIF a search for `query` led to.
    pub async fn gif_select(&self, id: &str, query: &str) -> Result<()> {
        let body = json!({"id": id, "q": query});
        self.empty(with_json(self.request(Method::POST, "/gifs/select"), &body))
            .await
    }

    /// This account's Server Boosts, used or not.
    pub(crate) async fn boost_slots(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/guilds/premium/subscription-slots"))
            .await
    }

    /// The boosts given to the server `guild`, those that ended included.
    pub(crate) async fn guild_boosts(&self, guild: &str) -> Result<Value> {
        let path = format!(
            "/guilds/{}/premium/subscriptions?include_ended=true",
            encode(guild)
        );
        self.json(self.request(Method::GET, &path)).await
    }

    /// The perks the boosts of the server `guild` are spent on.
    pub(crate) async fn guild_powerups(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{}/powerups", encode(guild));
        self.json(self.request(Method::GET, &path)).await
    }

    /// Puts the boosts `slots` on the server `guild`, moving them from
    /// where they were; the server's boosts made come back.
    pub(crate) async fn apply_boosts(&self, guild: &str, slots: &[&str]) -> Result<Value> {
        let path = format!("/guilds/{}/premium/subscriptions", encode(guild));
        let body = json!({"user_premium_guild_subscription_slot_ids": slots});
        self.json(with_json(self.request(Method::PUT, &path), &body))
            .await
    }

    /// Cancels the boost `slot` at the end of the billing period, or keeps
    /// it again; the slot as changed comes back.
    pub(crate) async fn cancel_boost_slot(&self, slot: &str, cancel: bool) -> Result<Value> {
        let path = format!(
            "/users/@me/guilds/premium/subscription-slots/{}/{}",
            encode(slot),
            if cancel { "cancel" } else { "uncancel" }
        );
        self.json(with_json(self.request(Method::POST, &path), &json!({})))
            .await
    }

    /// The entitlements this account may give away.
    pub(crate) async fn giftable_entitlements(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/entitlements/gifts"))
            .await
    }

    /// The gift links this account made.
    pub(crate) async fn gift_codes(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/entitlements/gift-codes"))
            .await
    }

    /// Makes a gift link for one of the gifts of `sku` and `plan`.
    pub(crate) async fn create_gift_code(&self, sku: &str, plan: Option<&str>) -> Result<Value> {
        let mut body = json!({"sku_id": sku});
        if let Some(plan) = plan {
            body["subscription_plan_id"] = json!(plan);
        }
        self.json(with_json(
            self.request(Method::POST, "/users/@me/entitlements/gift-codes"),
            &body,
        ))
        .await
    }

    /// Revokes the gift link `code` this account made.
    pub(crate) async fn revoke_gift_code(&self, code: &str) -> Result<()> {
        let path = format!("/users/@me/entitlements/gift-codes/{}", encode(code));
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// This account's quests: `quests`, `excluded_quests` and
    /// `quest_enrollment_blocked_until`.
    pub(crate) async fn quests(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/quests/@me")).await
    }

    /// A quest's config alone (`GET /quests/{id}`), as for one of
    /// `excluded_quests`; the quest must be active.
    pub(crate) async fn quest_config(&self, quest: &str) -> Result<Value> {
        let path = format!("/quests/{}", encode(quest));
        self.json(self.request(Method::GET, &path)).await
    }

    /// The quests whose rewards this account claimed.
    pub(crate) async fn claimed_quests(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/quests/@me/claimed"))
            .await
    }

    /// Accepts the quest `quest` from the content area `location`; its user
    /// status comes back.
    pub(crate) async fn enroll_quest(&self, quest: &str, location: u8) -> Result<Value> {
        let path = format!("/quests/{}/enroll", encode(quest));
        let body = json!({"location": location});
        self.json(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Claims a completed quest's reward for `platform`, from the content
    /// area `location`. Discord may ask for a [`Captcha`] first, whose
    /// solution goes with the next try.
    pub(crate) async fn claim_quest_reward(
        &self,
        quest: &str,
        platform: u8,
        location: u8,
        solved: Option<(&Captcha, &str)>,
    ) -> Result<Value> {
        let path = format!("/quests/{}/claim-reward", encode(quest));
        let body = json!({"platform": platform, "location": location});
        let mut request = with_json(self.request(Method::POST, &path), &body);
        if let Some((captcha, solution)) = solved {
            for (name, value) in captcha.headers(solution) {
                request = request.header(name, value);
            }
        }
        self.json_unless_solved(request, solved.is_some()).await
    }

    /// The reward code this account claimed for a quest.
    pub(crate) async fn quest_reward_code(&self, quest: &str) -> Result<Value> {
        let path = format!("/quests/{}/reward-code", encode(quest));
        self.json(self.request(Method::GET, &path)).await
    }

    /// A heartbeat of a quest played or streamed on this computer: `body`
    /// holds `application_id` or `stream_key`, and `terminal`. The user
    /// status comes back.
    pub(crate) async fn quest_heartbeat(&self, quest: &str, body: &Value) -> Result<Value> {
        let path = format!("/quests/{}/heartbeat", encode(quest));
        self.json(with_json(self.request(Method::POST, &path), body))
            .await
    }

    /// How far into a video quest's video this account watched, in whole
    /// seconds; the user status comes back.
    pub(crate) async fn quest_video_progress(&self, quest: &str, timestamp: u64) -> Result<Value> {
        let path = format!("/quests/{}/video-progress", encode(quest));
        let body = json!({"timestamp": timestamp});
        self.json(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Dismisses a quest from the content area `content`, such as the
    /// Quest bar (1); the user status comes back.
    pub(crate) async fn dismiss_quest_content(&self, quest: &str, content: u8) -> Result<Value> {
        let path = format!(
            "/quests/{}/dismissible-content/{content}/dismiss",
            encode(quest)
        );
        self.json(with_json(self.request(Method::POST, &path), &json!({})))
            .await
    }

    /// A token for the linked Spotify account `id`, which Discord renews.
    pub(crate) async fn spotify_access_token(&self, id: &str) -> Result<String> {
        let path = format!("/users/@me/connections/spotify/{}/access-token", encode(id));
        let answer = self.json(self.request(Method::GET, &path)).await?;
        answer["access_token"]
            .as_str()
            .map(str::to_owned)
            .context("Discord's answer had no token")
    }
}
