//! Discord's Shop: the catalog with what this account owns, its Orbs and
//! payment methods; the price of a purchase, taxes and all; and a purchase
//! or a claim with Orbs, each sent once. See docs/discord/shop.md.

use backcord_discord::shop;

use super::*;
use crate::chat::{
    PaymentMethod, ShopAnswer, ShopAsk, ShopCatalog, ShopCategory, ShopInvoice, ShopKind,
    ShopOutcome, ShopPrice, ShopProduct, ShopPurchase, ShopTier, ShopVariant,
};

/// Carries out a command of the Shop, or gives back any other.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    let Command::Discord(DiscordCommand::Shop(ask)) = command else {
        return Some(command);
    };
    let discord = match discord {
        Ok(discord) => discord.clone(),
        Err(why) => {
            if let Some(answer) = failed(ask, why.to_owned()) {
                let _ = events.send(Event::Shop(answer));
            }
            return None;
        }
    };
    let events = events.clone();
    if ask == ShopAsk::Precache {
        tokio::spawn(async move { precache(&discord, &events).await });
        return None;
    }
    tokio::spawn(async move {
        let answer = run(ask, &discord, &events).await;
        let _ = events.send(Event::Shop(answer));
    });
    None
}

/// How long after the start the catalog kept on disk is read.
const KEPT_AFTER: std::time::Duration = std::time::Duration::from_secs(5);
/// How long after that Discord's is asked for: after what the start itself
/// asks for, so it takes nothing from it.
const PRECACHE_AFTER: std::time::Duration = std::time::Duration::from_secs(15);

/// The categories alone, with nothing of the account's.
fn categories_alone(categories: Vec<shop::Category>) -> ShopCatalog {
    catalog(shop::Shop {
        categories,
        ..shop::Shop::default()
    })
}

/// The categories kept on disk, as [`ShopAnswer::Kept`].
fn send_kept(events: &UnboundedSender<Event>, categories: Vec<shop::Category>) {
    let _ = events.send(Event::Shop(ShopAnswer::Kept(categories_alone(categories))));
}

/// Reads the Shop's catalog ahead, in the background: what's kept on disk
/// at once, as [`ShopAnswer::Kept`], then Discord's unless that's recent, as
/// [`ShopAnswer::Ahead`]. Nothing of the account's (what it owns, its Orbs,
/// how it pays) is asked: that's read as the Shop opens.
async fn precache(discord: &Discord, events: &UnboundedSender<Event>) {
    tokio::time::sleep(KEPT_AFTER).await;
    let kept = discord.kept_shop_catalog().await;
    let fresh = kept.as_ref().is_some_and(|(_, fresh)| *fresh);
    if let Some((categories, _)) = kept {
        tracing::debug!(
            categories = categories.len(),
            "the Shop's catalog kept on disk"
        );
        send_kept(events, categories);
    }
    if fresh {
        return;
    }
    tokio::time::sleep(PRECACHE_AFTER).await;
    match discord.shop_catalog().await {
        Ok(categories) => {
            tracing::debug!(
                categories = categories.len(),
                "read the Shop's catalog ahead"
            );
            let _ = events.send(Event::Shop(ShopAnswer::Ahead(categories_alone(categories))));
        }
        Err(error) => {
            tracing::debug!(
                error = format!("{error:#}"),
                "could not read the Shop's catalog ahead"
            );
        }
    }
}

fn failed(ask: ShopAsk, why: String) -> Option<ShopAnswer> {
    Some(match ask {
        ShopAsk::Load => ShopAnswer::Loaded(Err(why)),
        ShopAsk::Account => ShopAnswer::Account(Err(why)),
        ShopAsk::Precache => return None,
        ShopAsk::Preview {
            load_id, source, ..
        } => ShopAnswer::Previewed {
            load_id,
            source,
            result: Err(why),
        },
        ShopAsk::GiftCheck { recipient, sku } => ShopAnswer::GiftChecked {
            recipient,
            sku,
            result: Err(why),
        },
        ShopAsk::Buy(purchase) => ShopAnswer::Bought {
            load_id: purchase.load_id,
            outcome: ShopOutcome::Unsent(why),
        },
        ShopAsk::Redeem { checkout_id, .. } => ShopAnswer::Redeemed {
            checkout_id,
            outcome: ShopOutcome::Unsent(why),
        },
    })
}

/// What the Shop says when it couldn't be read.
fn not_loaded(error: &anyhow::Error) -> String {
    tracing::warn!(error = format!("{error:#}"), "could not open the shop");
    format!("Couldn't load the Shop: {error}")
}

async fn run(ask: ShopAsk, discord: &Discord, events: &UnboundedSender<Event>) -> ShopAnswer {
    // A captcha's page opens in the browser; the purchase waits for it.
    let captcha = |page: &str| {
        let _ = events.send(Event::Shop(ShopAnswer::Captcha(page.to_owned())));
    };
    match ask {
        ShopAsk::Load => {
            // What's kept on disk shows while Discord answers: the core
            // takes it only until the Shop has been read once.
            let kept = async {
                if let Some((categories, _)) = discord.kept_shop_catalog().await {
                    send_kept(events, categories);
                }
            };
            let (found, ()) = tokio::join!(discord.shop(), kept);
            ShopAnswer::Loaded(found.map(catalog).map_err(|error| not_loaded(&error)))
        }
        ShopAsk::Account => ShopAnswer::Account(
            discord
                .shop_account()
                .await
                .map(catalog)
                .map_err(|error| not_loaded(&error)),
        ),
        // Carried out by [`precache`], which answers as it goes.
        ShopAsk::Precache => ShopAnswer::Kept(ShopCatalog::default()),
        ShopAsk::Preview {
            sku,
            source,
            currency,
            gift,
            load_id,
        } => {
            let result = discord
                .purchase_preview(&sku, &source, currency.as_deref(), gift, &load_id)
                .await
                .map(|invoice| ShopInvoice {
                    subtotal: invoice.subtotal,
                    tax: invoice.tax,
                    total: invoice.total,
                    currency: invoice.currency,
                    tax_inclusive: invoice.tax_inclusive,
                })
                .map_err(|error| format!("Couldn't get the price: {error}"));
            ShopAnswer::Previewed {
                load_id,
                source,
                result,
            }
        }
        ShopAsk::GiftCheck { recipient, sku } => {
            let result = discord
                .gift_recipient(&recipient, &sku)
                .await
                .map_err(|error| error.to_string());
            ShopAnswer::GiftChecked {
                recipient,
                sku,
                result,
            }
        }
        ShopAsk::Buy(purchase) => {
            let ShopPurchase {
                sku,
                source,
                amount,
                currency,
                gift_to,
                load_id,
            } = *purchase;
            tracing::info!(%sku, gift = gift_to.is_some(), "buying from the shop");
            let outcome = discord
                .buy(
                    &sku,
                    &source,
                    (amount, &currency),
                    gift_to.as_deref(),
                    &load_id,
                    captcha,
                )
                .await;
            ShopAnswer::Bought {
                load_id,
                outcome: self::outcome(outcome),
            }
        }
        ShopAsk::Redeem { sku, checkout_id } => {
            tracing::info!(%sku, "claiming with Orbs");
            let outcome = discord.redeem_orbs(&sku, &checkout_id, captcha).await;
            ShopAnswer::Redeemed {
                checkout_id,
                outcome: self::outcome(outcome),
            }
        }
    }
}

pub(super) fn outcome(outcome: shop::Outcome) -> ShopOutcome {
    match outcome {
        shop::Outcome::Done { gift_code } => ShopOutcome::Done { gift_code },
        shop::Outcome::Authenticate { url } => ShopOutcome::Authenticate { url },
        shop::Outcome::Refused(why) => ShopOutcome::Refused(why),
        shop::Outcome::Unsent(why) => ShopOutcome::Unsent(why),
        shop::Outcome::Unsure(why) => ShopOutcome::Unsure(why),
    }
}

fn catalog(found: shop::Shop) -> ShopCatalog {
    ShopCatalog {
        categories: found
            .categories
            .into_iter()
            .map(|category| ShopCategory {
                sku: category.sku,
                name: category.name,
                summary: category.summary,
                orbs_only: category.orbs_only,
                ends: category.ends,
                banner: category.banner,
                products: category.products.into_iter().map(product).collect(),
            })
            .collect(),
        owned: found.owned,
        orbs: found.orbs,
        sources: found
            .sources
            .into_iter()
            .map(|source| PaymentMethod {
                id: source.id,
                kind: source.kind,
                brand: source.brand,
                last_4: source.last_4,
                email: source.email,
                invalid: source.invalid,
                default: source.default,
            })
            .collect(),
    }
}

fn kind(kind: shop::ProductKind) -> ShopKind {
    match kind {
        shop::ProductKind::Decoration => ShopKind::Decoration,
        shop::ProductKind::Effect => ShopKind::Effect,
        shop::ProductKind::Nameplate => ShopKind::Nameplate,
        shop::ProductKind::Frame => ShopKind::Frame,
        shop::ProductKind::Bundle => ShopKind::Bundle,
        shop::ProductKind::Other => ShopKind::Other,
    }
}

/// A wishlist's item as the Shop's product, which the Shop's previews draw;
/// the list says no price.
pub(super) fn wished(item: backcord_discord::wishlist::Item) -> ShopProduct {
    ShopProduct {
        sku: item.sku,
        kind: kind(item.kind),
        name: item.name,
        summary: String::new(),
        items: item
            .items
            .into_iter()
            .map(super::own_profile::collectible)
            .collect(),
        picture: item.picture,
        animated: None,
        standard: ShopTier::default(),
        nitro: None,
        nitro_only: false,
        ends: None,
        variant: None,
    }
}

fn product(product: shop::Product) -> ShopProduct {
    ShopProduct {
        sku: product.sku,
        kind: kind(product.kind),
        name: product.name,
        summary: product.summary,
        items: product
            .items
            .into_iter()
            .map(super::own_profile::collectible)
            .collect(),
        picture: product.picture,
        animated: product.animated,
        standard: tier(product.standard),
        nitro: product.nitro.map(tier),
        nitro_only: product.nitro_only,
        ends: product.ends,
        variant: product.variant.map(|variant| ShopVariant {
            base: variant.base,
            label: variant.label,
            colour: variant.colour,
        }),
    }
}

fn tier(tier: shop::Tier) -> ShopTier {
    ShopTier {
        money: tier.money.map(price),
        orbs: tier.orbs,
        by_source: tier
            .by_source
            .into_iter()
            .map(|(source, found)| (source, price(found)))
            .collect(),
    }
}

fn price(price: shop::Price) -> ShopPrice {
    ShopPrice {
        amount: price.amount,
        currency: price.currency,
        exponent: price.exponent,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Taken as Discord's refusal, a retry pressed while offline gave the
    /// checkout a new id, though the try before it may have been charged.
    #[test]
    fn a_purchase_without_discord_is_unsent_not_refused() {
        let buy = failed(
            ShopAsk::Buy(Box::new(ShopPurchase {
                sku: "12".into(),
                source: "91".into(),
                amount: 609,
                currency: "eur".into(),
                gift_to: None,
                load_id: "id".into(),
            })),
            "offline".into(),
        );
        assert_eq!(
            buy,
            Some(ShopAnswer::Bought {
                load_id: "id".into(),
                outcome: ShopOutcome::Unsent("offline".into()),
            })
        );
        let redeem = failed(
            ShopAsk::Redeem {
                sku: "11".into(),
                checkout_id: "id".into(),
            },
            "offline".into(),
        );
        assert_eq!(
            redeem,
            Some(ShopAnswer::Redeemed {
                checkout_id: "id".into(),
                outcome: ShopOutcome::Unsent("offline".into()),
            })
        );
    }
}
