//! Nitro, Subscriptions and Billing, as Discord's settings read and change
//! them, each answered as [`Event::Billing`]. Nothing of them is logged.
//! See docs/discord/billing.md.

use super::*;
use crate::chat::{BillingAnswer, BillingAsk, BillingWent, PAYMENTS_READ};

/// Carries out a command of these pages, or gives back any other.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    let Command::Discord(DiscordCommand::Billing(ask)) = command else {
        return Some(command);
    };
    let discord = match discord {
        Ok(discord) => discord.clone(),
        Err(why) => {
            let _ = events.send(Event::Billing(failed(ask, why.to_owned())));
            return None;
        }
    };
    let events = events.clone();
    tokio::spawn(async move {
        let answer = run(ask, &discord).await;
        let _ = events.send(Event::Billing(answer));
    });
    None
}

fn failed(ask: BillingAsk, why: String) -> BillingAnswer {
    match ask {
        BillingAsk::Overview => BillingAnswer::Overview(Err(why)),
        BillingAsk::Payments { before } => BillingAnswer::Payments {
            before,
            result: Err(why),
        },
        BillingAsk::Address(method) => BillingAnswer::Address {
            method,
            result: Err(why),
        },
        BillingAsk::Quote {
            source, load_id, ..
        } => BillingAnswer::Quote {
            source,
            load_id,
            result: Err(why),
        },
        BillingAsk::Pay(order) => BillingAnswer::Paid {
            load_id: order.load_id,
            went: BillingWent::Unsent(why),
        },
        BillingAsk::Cancel(subscription) => BillingAnswer::Canceled {
            subscription,
            went: BillingWent::Refused(why),
        },
        BillingAsk::MakeDefault(_) => BillingAnswer::DefaultMade(Err(why)),
        BillingAsk::RemoveMethod(method) => BillingAnswer::MethodRemoved {
            method,
            result: Err(why),
        },
    }
}

async fn run(ask: BillingAsk, discord: &Discord) -> BillingAnswer {
    let words = |error: anyhow::Error| error.to_string();
    match ask {
        BillingAsk::Overview => {
            BillingAnswer::Overview(discord.billing().await.map(Box::new).map_err(words))
        }
        BillingAsk::Payments { before } => {
            let result = discord
                .billing_payments(PAYMENTS_READ, before.as_deref())
                .await
                .map_err(words);
            BillingAnswer::Payments { before, result }
        }
        BillingAsk::Address(method) => {
            let result = discord.billing_address(&method).await.map_err(words);
            BillingAnswer::Address { method, result }
        }
        BillingAsk::Quote {
            purpose,
            source,
            load_id,
        } => {
            let result = discord.quote(&purpose, &source).await.map_err(words);
            BillingAnswer::Quote {
                source,
                load_id,
                result,
            }
        }
        BillingAsk::Pay(order) => {
            let went = discord.pay(&order).await;
            BillingAnswer::Paid {
                load_id: order.load_id,
                went,
            }
        }
        BillingAsk::Cancel(subscription) => {
            let went = discord.cancel_subscription(&subscription).await;
            BillingAnswer::Canceled { subscription, went }
        }
        BillingAsk::MakeDefault(method) => {
            BillingAnswer::DefaultMade(discord.default_method(&method).await.map_err(words))
        }
        BillingAsk::RemoveMethod(method) => {
            let result = discord.remove_method(&method).await.map_err(words);
            BillingAnswer::MethodRemoved { method, result }
        }
    }
}
