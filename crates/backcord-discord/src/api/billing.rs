//! The billing routes of https://docs.discord.food/resources/subscription,
//! .../billing, .../payment and .../store. Those that change something go
//! once: never again by themselves, not even after a 429.

use anyhow::Result;
use reqwest::Method;
use serde_json::{Value, json};

use super::{Api, encode, with_json};

impl Api {
    /// The account's subscriptions still going.
    pub(crate) async fn subscriptions(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/billing/subscriptions"))
            .await
    }

    /// What a subscription's next invoice will be.
    pub(crate) async fn next_invoice(&self, subscription: &str) -> Result<Value> {
        let path = format!(
            "/users/@me/billing/subscriptions/{}/preview",
            encode(subscription)
        );
        self.json(self.request(Method::GET, &path)).await
    }

    /// What subscribing, or with `subscription` changing it, would cost.
    pub(crate) async fn subscription_preview(
        &self,
        subscription: Option<&str>,
        body: &Value,
    ) -> Result<Value> {
        let request = match subscription {
            Some(id) => self.request(
                Method::PATCH,
                &format!("/users/@me/billing/subscriptions/{}/preview", encode(id)),
            ),
            None => self.request(Method::POST, "/users/@me/billing/subscriptions/preview"),
        };
        self.json(with_json(request, body)).await
    }

    /// Subscribes, or with `subscription` changes it, once.
    pub(crate) async fn subscribe(
        &self,
        subscription: Option<&str>,
        body: &Value,
    ) -> Result<Value> {
        let request = match subscription {
            Some(id) => self.request(
                Method::PATCH,
                &format!("/users/@me/billing/subscriptions/{}", encode(id)),
            ),
            None => self.request(Method::POST, "/users/@me/billing/subscriptions"),
        };
        self.purchase_once(with_json(request, body)).await
    }

    /// The plans `sku` is subscribed to by, at this country's prices.
    pub(crate) async fn subscription_plans(&self, sku: &str) -> Result<Value> {
        let path = format!(
            "/store/published-listings/skus/{}/subscription-plans",
            encode(sku)
        );
        self.json(self.request(Method::GET, &path)).await
    }

    /// The latest `limit` payments, or those before one.
    pub(crate) async fn payments(&self, limit: u8, before: Option<&str>) -> Result<Value> {
        let mut path = format!("/users/@me/billing/payments?limit={limit}");
        if let Some(before) = before {
            path.push_str("&before=");
            path.push_str(&encode(before));
        }
        self.json(self.request(Method::GET, &path)).await
    }

    /// One saved method, with its billing address.
    pub(crate) async fn payment_source(&self, id: &str) -> Result<Value> {
        let path = format!("/users/@me/billing/payment-sources/{}", encode(id));
        self.json(self.request(Method::GET, &path)).await
    }

    pub(crate) async fn default_payment_source(&self, id: &str) -> Result<()> {
        let path = format!("/users/@me/billing/payment-sources/{}", encode(id));
        self.purchase_once(with_json(
            self.request(Method::PATCH, &path),
            &json!({"default": true}),
        ))
        .await
        .map(drop)
    }

    pub(crate) async fn delete_payment_source(&self, id: &str) -> Result<()> {
        let path = format!("/users/@me/billing/payment-sources/{}", encode(id));
        self.purchase_once(self.request(Method::DELETE, &path))
            .await
            .map(drop)
    }
}
