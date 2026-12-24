//! Subscriptions and payments: read as their pages show, and changed one
//! request at a time. An order goes only at the price just confirmed,
//! checked again right before; one that got no answer is never sent again:
//! the account is read instead, to learn whether it went. See
//! docs/discord/billing.md.

use std::time::Duration;

use anyhow::{Context, Result};
use serde_json::Value;

use super::Discord;
use crate::billing::{
    self, Before, Order, Overview, Payment, Plan, Purpose, Quote, Subscription, Went,
};

/// How long a change waits for Discord before it counts as unanswered.
const ANSWER: Duration = Duration::from_secs(60);
/// How long after an order without an answer the account is read again.
#[cfg(not(test))]
const LOOK_AGAIN: Duration = Duration::from_secs(3);
#[cfg(test)]
const LOOK_AGAIN: Duration = Duration::from_millis(10);

/// The account's request to change something that got an answer, or not.
enum Answered {
    Yes,
    /// What it means for the account.
    No(Went),
}

impl Discord {
    /// The account's subscriptions, each with what it renews at; its
    /// saved methods; and Nitro's plans.
    pub async fn billing(&self) -> Result<Overview> {
        let (subscriptions, methods, plans) = tokio::join!(
            self.api.subscriptions(),
            self.api.payment_sources(),
            self.nitro_plans(),
        );
        let mut subscriptions = billing::subscriptions(&subscriptions?);
        for found in &mut subscriptions {
            if matches!(
                found.status,
                billing::Status::Active | billing::Status::PastDue | billing::Status::Retrying
            ) && !found.elsewhere
            {
                // Without it the page says the renewal's date alone.
                found.renewal = self
                    .api
                    .next_invoice(&found.id)
                    .await
                    .ok()
                    .as_ref()
                    .and_then(billing::invoice);
            }
        }
        Ok(Overview {
            subscriptions,
            methods: billing::methods(&methods?),
            plans: plans.unwrap_or_default(),
        })
    }

    async fn nitro_plans(&self) -> Result<Vec<Plan>> {
        let [basic, nitro] = billing::SOLD;
        let (basic, nitro) = tokio::try_join!(
            self.api.subscription_plans(basic),
            self.api.subscription_plans(nitro),
        )?;
        let mut plans = billing::plans(&basic);
        plans.extend(billing::plans(&nitro));
        Ok(plans)
    }

    /// Up to `limit` payments, the latest first, or those before one.
    pub async fn billing_payments(&self, limit: u8, before: Option<&str>) -> Result<Vec<Payment>> {
        Ok(billing::payments(&self.api.payments(limit, before).await?))
    }

    /// A saved method's billing address.
    pub async fn billing_address(&self, method: &str) -> Result<billing::Address> {
        Ok(billing::address(&self.api.payment_source(method).await?))
    }

    /// Makes a saved method the one Discord charges first.
    pub async fn default_method(&self, method: &str) -> Result<()> {
        self.stepping_up(|| self.api.default_payment_source(method))
            .await
    }

    /// Takes a saved method off the account.
    pub async fn remove_method(&self, method: &str) -> Result<()> {
        self.stepping_up(|| self.api.delete_payment_source(method))
            .await
    }

    /// Cancels a subscription at the end of the period paid for.
    pub async fn cancel_subscription(&self, id: &str) -> Went {
        let body = billing::cancel_body();
        let went = match self.change(Some(id), &body).await {
            Answered::Yes => return Went::Done,
            Answered::No(went) => went,
        };
        let Went::Unsure(why) = went else {
            return went;
        };
        tokio::time::sleep(LOOK_AGAIN).await;
        match self.api.subscriptions().await {
            Ok(found) => {
                let going = billing::subscriptions(&found)
                    .into_iter()
                    .any(|found| found.id == id && found.status != billing::Status::Canceled);
                if going {
                    Went::NotSeen(why)
                } else {
                    Went::Done
                }
            }
            Err(_) => Went::Unsure(why),
        }
    }

    /// What `purpose` costs through the saved method `source`: what's charged
    /// now and at each renewal, taxes and all.
    pub async fn quote(&self, purpose: &Purpose, source: &str) -> Result<Quote> {
        self.quote_with_items(purpose, source)
            .await
            .map(|(quote, _)| quote)
    }

    /// [`Self::quote`], with the items the order sends, if it changes them.
    async fn quote_with_items(
        &self,
        purpose: &Purpose,
        source: &str,
    ) -> Result<(Quote, Option<Value>)> {
        const NO_PRICE: &str = "Discord didn't say what it would charge.";
        let (id, items, ends) = match purpose {
            Purpose::Subscribe { plan } => (None, billing::new_items(plan), None),
            Purpose::Change { subscription, plan } => {
                let (found, plans) =
                    tokio::try_join!(self.subscription(subscription), self.nitro_plans())?;
                let nitro: Vec<String> = plans.into_iter().map(|plan| plan.id).collect();
                let items = billing::changed_items(&found.items, plan, &nitro)
                    .context("This plan can only be changed on Discord.")?;
                (Some(subscription), items, found.ends)
            }
            Purpose::Resume { subscription } => {
                let found = self.subscription(subscription).await?;
                let items = billing::kept_items(&found.items);
                (Some(subscription), items, found.ends)
            }
        };
        let id = id.map(String::as_str);
        // The renewal in the currency of what's charged now.
        let now = if matches!(purpose, Purpose::Resume { .. }) {
            None
        } else {
            let body = billing::preview_body(&items, source, None, false);
            let answer = self.api.subscription_preview(id, &body).await?;
            Some(billing::invoice(&answer).context(NO_PRICE)?)
        };
        let currency = now.as_ref().map(|now| now.currency.as_str());
        let body = billing::preview_body(&items, source, currency, true);
        let answer = self.api.subscription_preview(id, &body).await?;
        let renewal = billing::invoice(&answer).context(NO_PRICE)?;
        let renews = now
            .as_ref()
            .and_then(|now| now.until)
            .or(ends)
            .context("Discord didn't say when it would renew.")?;
        let quote = Quote {
            now,
            renewal,
            renews,
        };
        let items = (!matches!(purpose, Purpose::Resume { .. })).then_some(items);
        Ok((quote, items))
    }

    async fn subscription(&self, id: &str) -> Result<Subscription> {
        billing::subscriptions(&self.api.subscriptions().await?)
            .into_iter()
            .find(|found| found.id == id)
            .context("This subscription has ended.")
    }

    /// Sends `order`, once, if it still costs what was confirmed.
    pub async fn pay(&self, order: &Order) -> Went {
        let looked = tokio::try_join!(
            self.quote_with_items(&order.purpose, &order.source),
            self.before(),
        );
        // Nothing was sent yet, whatever failed.
        let ((quote, items), before) = match looked {
            Ok(looked) => looked,
            Err(error) => return Went::Unsent(error.to_string()),
        };
        if !quote.same(&order.quote) {
            return Went::Repriced(quote);
        }
        let id = match &order.purpose {
            Purpose::Subscribe { .. } if before.nitro => {
                return Went::Refused(
                    "This account already has a subscription of this kind.".to_owned(),
                );
            }
            Purpose::Subscribe { .. } => None,
            Purpose::Change { subscription, .. } | Purpose::Resume { subscription } => {
                Some(subscription.as_str())
            }
        };
        let token = tokio::task::spawn_blocking(crate::cache::purchase_token)
            .await
            .unwrap_or_else(|_| crate::shop::checkout_id());
        let body = billing::order_body(order, items.as_ref(), &token);
        let went = match self.change(id, &body).await {
            Answered::Yes => return Went::Done,
            Answered::No(went) => went,
        };
        let Went::Unsure(why) = went else {
            return went;
        };
        // Never sent again: whether it went shows on the account.
        tokio::time::sleep(LOOK_AGAIN).await;
        let after = tokio::try_join!(self.api.subscriptions(), self.api.payments(5, None));
        match after {
            Ok((subscriptions, payments)) => billing::settled(
                &order.purpose,
                &before.known,
                &billing::subscriptions(&subscriptions),
                &billing::payments(&payments),
            )
            .unwrap_or(Went::NotSeen(why)),
            Err(_) => Went::Unsure(why),
        }
    }

    /// What the account has just before an order.
    async fn before(&self) -> Result<Known> {
        let (subscriptions, payments) =
            tokio::try_join!(self.api.subscriptions(), self.api.payments(1, None))?;
        let subscriptions = billing::subscriptions(&subscriptions);
        Ok(Known {
            nitro: subscriptions
                .iter()
                .any(|found| found.kind == billing::Kind::Nitro),
            known: Before {
                subscriptions: subscriptions.into_iter().map(|found| found.id).collect(),
                payment: billing::payments(&payments)
                    .into_iter()
                    .next()
                    .map(|payment| payment.id),
            },
        })
    }

    /// Sends a change of the account's subscriptions, once but for the
    /// two-factor authentication Discord may hold it back for.
    async fn change(&self, id: Option<&str>, body: &Value) -> Answered {
        let sent = self.stepping_up(|| async move {
            tokio::time::timeout(ANSWER, self.api.subscribe(id, body))
                .await
                .context("Discord didn't answer.")?
        });
        match sent.await {
            Ok(_) => Answered::Yes,
            Err(error) => Answered::No(refused(&error)),
        }
    }
}

/// The account before an order, and whether it has Nitro.
struct Known {
    nitro: bool,
    known: Before,
}

/// What a failed change means: refused, waiting for a step on Discord's
/// page, or unknown.
fn refused(error: &anyhow::Error) -> Went {
    // Discord doesn't act on what it limits, or holds back for a captcha
    // or a confirmation that was cancelled.
    if error.downcast_ref::<crate::captcha::Captcha>().is_some() {
        return Went::Elsewhere { url: None };
    }
    if crate::api::slow_down(error).is_some()
        || error.downcast_ref::<crate::mfa::Cancelled>().is_some()
        || error.downcast_ref::<crate::botlogin::BotOnly>().is_some()
    {
        return Went::Refused(error.to_string());
    }
    match error.downcast_ref::<crate::shop::Refusal>() {
        Some(refusal) => match crate::shop::outcome(Err(refusal)) {
            crate::shop::Outcome::Authenticate { url } => Went::Elsewhere { url },
            crate::shop::Outcome::Unsure(why) => Went::Unsure(why),
            crate::shop::Outcome::Refused(why) => Went::Refused(why),
            crate::shop::Outcome::Unsent(why) => Went::Unsent(why),
            crate::shop::Outcome::Done { .. } => Went::Done,
        },
        None => Went::Unsure(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn refusal(status: u16, body: Value) -> anyhow::Error {
        anyhow::Error::new(crate::shop::Refusal { status, body })
    }

    #[test]
    fn only_a_refusal_says_nothing_was_charged() {
        let declined = refusal(400, json!({"message": "Card declined"}));
        assert!(matches!(refused(&declined), Went::Refused(_)));
        assert!(matches!(
            refused(&refusal(502, Value::Null)),
            Went::Unsure(_)
        ));
        assert!(matches!(
            refused(&anyhow::anyhow!("Can't reach Discord.")),
            Went::Unsure(_)
        ));
        let bank = refusal(
            400,
            json!({"payment_id": "1", "adyen_redirect_url": "https://a.example"}),
        );
        assert_eq!(
            refused(&bank),
            Went::Elsewhere {
                url: Some("https://a.example".into())
            }
        );
    }
}
