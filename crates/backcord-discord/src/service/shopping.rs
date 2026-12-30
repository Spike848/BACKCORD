//! Discord's shop, the App Directory and what a server asks of new members.

use super::*;

impl Discord {
    /// The App Directory's categories.
    pub async fn directory_categories(&self) -> Result<Vec<crate::app_directory::Category>> {
        let answer = self.api.directory_categories().await?;
        Ok(crate::app_directory::categories(&answer))
    }

    /// A SKU of an app's store a premium button offers, and the payment
    /// methods it could be bought through.
    pub async fn app_sku(
        &self,
        sku: &str,
    ) -> Result<(crate::app_store::AppSku, Vec<crate::shop::PaymentSource>)> {
        let (listing, sources) =
            tokio::join!(self.api.published_listing(sku), self.api.payment_sources());
        let found =
            crate::app_store::listing(&listing?).context("Discord's store has no such item.")?;
        Ok((found, crate::shop::payment_sources(&sources?)))
    }

    /// A page of the App Directory's search: by words (at most 100
    /// characters), in a category or all.
    pub async fn directory_search(
        &self,
        query: &str,
        category: Option<u64>,
        page: u32,
    ) -> Result<crate::app_directory::Page> {
        let query: String = query
            .trim()
            .chars()
            .take(crate::app_directory::QUERY_LENGTH)
            .collect();
        let answer = self.api.directory_search(&query, category, page).await?;
        Ok(crate::app_directory::page(&answer))
    }

    /// An app's page in the App Directory.
    pub async fn directory_application(
        &self,
        application: &str,
    ) -> Result<crate::app_directory::Details> {
        let answer = self.api.directory_application(application).await?;
        crate::app_directory::details(&answer)
            .ok_or_else(|| anyhow::anyhow!("Discord's App Directory has no such app."))
    }

    /// Discord's Shop as its pages open: the categories on sale, the SKUs
    /// this account owns, its Orbs and its saved payment methods. Only the
    /// catalog must come; the rest are empty when Discord doesn't send them.
    pub async fn shop(&self) -> Result<crate::shop::Shop> {
        let (catalog, (account, _)) = tokio::join!(self.api.shop_catalog(), self.shop_own());
        Ok(crate::shop::Shop {
            categories: Self::keep_shop_catalog(&catalog?).await?,
            ..account
        })
    }

    /// What of the Shop is this account's alone, with no categories: for a
    /// catalog just read ahead ([`Self::shop_catalog`]). Each part Discord
    /// doesn't send is empty, as in [`Self::shop`]; only when none came does
    /// it fail.
    pub async fn shop_account(&self) -> Result<crate::shop::Shop> {
        match self.shop_own().await {
            (_, Some(error)) => Err(error),
            (account, None) => Ok(account),
        }
    }

    /// The SKUs this account owns, its Orbs and its saved payment methods,
    /// and why they didn't come when none did.
    async fn shop_own(&self) -> (crate::shop::Shop, Option<anyhow::Error>) {
        let (owned, orbs, sources) = tokio::join!(
            self.api.collectibles_purchases(),
            self.api.orbs_balance(),
            self.api.payment_sources(),
        );
        for (what, error) in [
            ("the collectibles owned", owned.as_ref().err()),
            ("the Orbs balance", orbs.as_ref().err()),
            ("the payment methods", sources.as_ref().err()),
        ] {
            if let Some(error) = error {
                tracing::warn!(error = format!("{error:#}"), "could not fetch {what}");
            }
        }
        let none = owned.is_err() && orbs.is_err() && sources.is_err();
        let account = crate::shop::Shop {
            categories: Vec::new(),
            owned: owned.as_ref().map(crate::shop::owned).unwrap_or_default(),
            orbs: orbs.as_ref().ok().and_then(crate::shop::balance),
            sources: sources
                .as_ref()
                .map(crate::shop::payment_sources)
                .unwrap_or_default(),
        };
        (account, owned.err().filter(|_| none))
    }

    /// The categories in the Shop's catalog Discord answered with, kept on
    /// disk for the next start when it sells anything.
    async fn keep_shop_catalog(answer: &[u8]) -> Result<Vec<crate::shop::Category>> {
        let catalog: Value =
            serde_json::from_slice(answer).context("could not understand Discord's answer")?;
        let categories = crate::shop::catalog(&catalog, now_ms());
        drop(catalog);
        if !categories.is_empty() {
            let kept = answer.to_vec();
            let _ = tokio::task::spawn_blocking(move || cache::keep_shop_catalog(&kept)).await;
        }
        Ok(categories)
    }

    /// The Shop's catalog alone, without what this account owns or how it
    /// pays: what's read ahead in the background, so the Shop opens at
    /// once. Kept on disk for the next start.
    pub async fn shop_catalog(&self) -> Result<Vec<crate::shop::Category>> {
        let answer = self.api.shop_catalog().await?;
        Self::keep_shop_catalog(&answer).await
    }

    /// The Shop's catalog as it was kept on disk, unless it has expired,
    /// and whether it's recent enough not to ask Discord again.
    pub async fn kept_shop_catalog(&self) -> Option<(Vec<crate::shop::Category>, bool)> {
        let kept = tokio::task::spawn_blocking(cache::shop_catalog)
            .await
            .ok()
            .flatten()?;
        let answer: Value = serde_json::from_slice(&kept.answer).ok()?;
        let categories = crate::shop::catalog(&answer, now_ms());
        (!categories.is_empty()).then(|| (categories, kept.fresh()))
    }

    /// What buying `sku` through `source` would charge, taxes and all.
    pub async fn purchase_preview(
        &self,
        sku: &str,
        source: &str,
        currency: Option<&str>,
        gift: bool,
        load_id: &str,
    ) -> Result<crate::shop::Invoice> {
        let answer = self
            .api
            .purchase_preview(sku, source, currency, gift, load_id)
            .await?;
        crate::shop::invoice(&answer).context("Discord didn't say what it would charge.")
    }

    /// Whether `recipient` may be given `sku`.
    pub async fn gift_recipient(&self, recipient: &str, sku: &str) -> Result<bool> {
        let answer = self.api.gift_recipient(recipient, sku).await?;
        Ok(answer["valid"].as_bool() == Some(true))
    }

    /// Buys `sku` through the saved method `source` for the `amount` in
    /// `currency` the preview said, as a gift to `gift_to` if any, sent once
    /// as the checkout `load_id`. A captcha Discord asks for first is shown
    /// (`captcha` hears its page) and the purchase sent with its solution:
    /// Discord didn't take the first.
    pub async fn buy(
        &self,
        sku: &str,
        source: &str,
        (amount, currency): (i64, &str),
        gift_to: Option<&str>,
        load_id: &str,
        captcha: impl FnMut(&str),
    ) -> crate::shop::Outcome {
        let token = tokio::task::spawn_blocking(crate::cache::purchase_token)
            .await
            .unwrap_or_else(|_| crate::shop::checkout_id());
        let body = crate::shop::purchase_body(source, amount, currency, gift_to, &token, load_id);
        let (api, body) = (&self.api, &body);
        let answer = crate::captcha::solving_while_open(
            |solved| async move {
                let solved = solved
                    .as_ref()
                    .map(|(captcha, solution)| (captcha, solution.as_str()));
                api.purchase(sku, body, solved).await
            },
            captcha,
        )
        .await;
        purchase_outcome(answer)
    }

    /// Claims `sku` with Orbs, once, as the checkout `checkout_id`, showing
    /// a captcha first as [`Self::buy`] does.
    pub async fn redeem_orbs(
        &self,
        sku: &str,
        checkout_id: &str,
        captcha: impl FnMut(&str),
    ) -> crate::shop::Outcome {
        let api = &self.api;
        let answer = crate::captcha::solving_while_open(
            |solved| async move {
                let solved = solved
                    .as_ref()
                    .map(|(captcha, solution)| (captcha, solution.as_str()));
                api.redeem_orbs(sku, checkout_id, solved).await
            },
            captcha,
        )
        .await;
        purchase_outcome(answer)
    }

    /// A server's gate for this account: its form, when this account still
    /// has to fill it in (or `form` says so, just after joining), and its
    /// onboarding questions, if it asks any.
    pub async fn membership(
        &self,
        guild: &str,
        form: bool,
    ) -> Result<(
        Option<crate::membership::Form>,
        crate::membership::Onboarding,
    )> {
        let (member, onboarding) =
            tokio::join!(self.api.own_member(guild), self.api.onboarding(guild));
        let pending = match member {
            Ok(member) => crate::membership::pending(&member),
            Err(error) => {
                tracing::warn!(error = format!("{error:#}"), "could not fetch own member");
                form
            }
        };
        let form = if pending || form {
            crate::membership::form(&self.api.member_verification(guild).await?)
        } else {
            None
        };
        let onboarding = match onboarding {
            Ok(answer) => crate::membership::onboarding(&answer),
            Err(error) => {
                tracing::info!(error = format!("{error:#}"), "no onboarding");
                crate::membership::Onboarding::default()
            }
        };
        Ok((form, onboarding))
    }

    /// Sends this account's answers to a server's form; whether it lets
    /// the account in now, rather than waiting for the moderators.
    pub async fn send_member_form(
        &self,
        guild: &str,
        answers: &[crate::membership::Answer],
    ) -> Result<bool> {
        let verification = self.api.member_verification(guild).await?;
        let body = crate::membership::filled(&verification, answers);
        let answer = self.api.join_request(guild, &body).await?;
        Ok(crate::membership::approved(&answer))
    }

    /// Sends this account's choices to a server's onboarding questions.
    pub async fn answer_onboarding(&self, guild: &str, chosen: &[String]) -> Result<()> {
        let onboarding = crate::membership::onboarding(&self.api.onboarding(guild).await?);
        let body = crate::membership::responses(&onboarding, chosen, now_ms());
        self.api.onboarding_responses(guild, &body).await
    }
}

/// What a purchase's or a claim's answer means; an error that isn't
/// Discord's refusal, such as a lost connection, says so, for the person to
/// check before buying again.
fn purchase_outcome(answer: Result<Value>) -> crate::shop::Outcome {
    match answer {
        Ok(answer) => crate::shop::outcome(Ok(&answer)),
        Err(error) => match error.downcast_ref::<crate::shop::Refusal>() {
            Some(refusal) => crate::shop::outcome(Err(refusal)),
            None if crate::api::slow_down(&error).is_some()
                || error.is::<crate::captcha::Closed>() =>
            {
                crate::shop::Outcome::Unsent(error.to_string())
            }
            None => crate::shop::Outcome::Unsure(format!("{error:#}")),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A captcha closed before buying never let the purchase go: it isn't
    /// one to check on before trying again, as a lost answer is.
    #[test]
    fn a_purchase_whose_captcha_was_closed_charged_nothing() {
        use crate::shop::Outcome;
        assert_eq!(
            purchase_outcome(Err(crate::captcha::Closed.into())),
            Outcome::Unsent("The captcha was closed. Try again.".into())
        );
        assert_eq!(
            purchase_outcome(Err(anyhow!("Can't reach Discord."))),
            Outcome::Unsure("Can't reach Discord.".into())
        );
    }
}
