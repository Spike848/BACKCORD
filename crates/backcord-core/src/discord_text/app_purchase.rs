//! Buying from an app's store through a premium button: the SKU's
//! listing with the payment methods, the preview of what it would charge,
//! and the purchase, sent once, each answered as [`Event::AppPurchase`].
//! See "App purchases" in docs/discord/shop.md.

use super::*;
use crate::chat::{AppPurchaseAnswer, AppPurchaseAsk, PaymentMethod, ShopInvoice, ShopOutcome};

/// Carries out a command of an app purchase, or gives back any other.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    let Command::Discord(DiscordCommand::AppPurchase(ask)) = command else {
        return Some(command);
    };
    let discord = match discord {
        Ok(discord) => discord.clone(),
        Err(why) => {
            let _ = events.send(Event::AppPurchase(failed(ask, why.to_owned())));
            return None;
        }
    };
    let events = events.clone();
    tokio::spawn(async move {
        let answer = run(ask, &discord, &events).await;
        let _ = events.send(Event::AppPurchase(answer));
    });
    None
}

fn failed(ask: AppPurchaseAsk, why: String) -> AppPurchaseAnswer {
    match ask {
        AppPurchaseAsk::Load { sku } => AppPurchaseAnswer::Loaded {
            sku,
            result: Err(why),
        },
        AppPurchaseAsk::Preview {
            source, load_id, ..
        } => AppPurchaseAnswer::Previewed {
            load_id,
            source,
            result: Err(why),
        },
        AppPurchaseAsk::Buy(purchase) => AppPurchaseAnswer::Bought {
            load_id: purchase.load_id,
            outcome: ShopOutcome::Refused(why),
        },
    }
}

async fn run(
    ask: AppPurchaseAsk,
    discord: &Discord,
    events: &UnboundedSender<Event>,
) -> AppPurchaseAnswer {
    match ask {
        AppPurchaseAsk::Load { sku } => {
            let result = discord
                .app_sku(&sku)
                .await
                .map(|(found, sources)| {
                    let methods = sources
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
                        .collect();
                    Box::new((found, methods))
                })
                .map_err(|error| format!("Couldn't open the app's store: {error}"));
            AppPurchaseAnswer::Loaded { sku, result }
        }
        AppPurchaseAsk::Preview {
            sku,
            source,
            currency,
            load_id,
        } => {
            let result = discord
                .purchase_preview(&sku, &source, currency.as_deref(), false, &load_id)
                .await
                .map(|invoice| ShopInvoice {
                    subtotal: invoice.subtotal,
                    tax: invoice.tax,
                    total: invoice.total,
                    currency: invoice.currency,
                    tax_inclusive: invoice.tax_inclusive,
                })
                .map_err(|error| format!("Couldn't get the price: {error}"));
            AppPurchaseAnswer::Previewed {
                load_id,
                source,
                result,
            }
        }
        AppPurchaseAsk::Buy(purchase) => {
            tracing::info!(sku = %purchase.sku, "buying from an app's store");
            // A captcha's page opens in the browser; the purchase waits.
            let captcha = |page: &str| {
                let _ = events.send(Event::AppPurchase(AppPurchaseAnswer::Captcha(
                    page.to_owned(),
                )));
            };
            let outcome = discord
                .buy(
                    &purchase.sku,
                    &purchase.source,
                    (purchase.amount, &purchase.currency),
                    None,
                    &purchase.load_id,
                    captcha,
                )
                .await;
            AppPurchaseAnswer::Bought {
                load_id: purchase.load_id,
                outcome: super::shop::outcome(outcome),
            }
        }
    }
}
