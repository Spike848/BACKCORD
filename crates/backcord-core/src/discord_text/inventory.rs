//! Server Boost and Gift Inventory, as Discord's settings read and change
//! them: the account's boosts, each moved to another server or canceled
//! and kept again, and the gifts it bought, each with its links, made and
//! revoked. See "Server Boosts and gifts" in docs/discord/README.md.

use backcord_discord::inventory;

use super::*;
use crate::chat::{BoostSlot, BoostTerm, Gift, GiftLink, InventoryAnswer, InventoryAsk};

/// Carries out a command of Server Boost or Gift Inventory, or gives back
/// any other.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    let Command::Discord(DiscordCommand::Inventory(ask)) = command else {
        return Some(command);
    };
    let discord = match discord {
        Ok(discord) => discord.clone(),
        Err(why) => {
            let _ = events.send(Event::Inventory(failed(ask, why.to_owned())));
            return None;
        }
    };
    let events = events.clone();
    tokio::spawn(async move {
        let answer = run(ask, &discord).await;
        let _ = events.send(Event::Inventory(answer));
    });
    None
}

fn failed(ask: InventoryAsk, why: String) -> InventoryAnswer {
    match ask {
        InventoryAsk::Boosts => InventoryAnswer::Boosts(Err(why)),
        InventoryAsk::Boost { slot, server } => InventoryAnswer::Boosted {
            slot,
            server,
            result: Err(why),
        },
        InventoryAsk::Cancel { slot, cancel } => InventoryAnswer::Canceled {
            slot,
            cancel,
            result: Err(why),
        },
        InventoryAsk::Gifts => InventoryAnswer::Gifts(Err(why)),
        InventoryAsk::MakeLink { sku, plan } => InventoryAnswer::LinkMade {
            sku,
            plan,
            result: Err(why),
        },
        InventoryAsk::Revoke(code) => InventoryAnswer::Revoked {
            code,
            result: Err(why),
        },
    }
}

async fn run(ask: InventoryAsk, discord: &Discord) -> InventoryAnswer {
    let words = |error: anyhow::Error| error.to_string();
    match ask {
        InventoryAsk::Boosts => InventoryAnswer::Boosts(
            discord
                .boost_slots()
                .await
                .map(|found| found.into_iter().map(boost_slot).collect())
                .map_err(|error| format!("Couldn't read your Server Boosts: {error}")),
        ),
        InventoryAsk::Boost { slot, server } => {
            let result = match discord::parse_server(&server) {
                Some(guild) => discord.apply_boost(guild, &slot).await.map_err(words),
                None => Err("That isn't a Discord server.".to_owned()),
            };
            InventoryAnswer::Boosted {
                slot,
                server,
                result,
            }
        }
        InventoryAsk::Cancel { slot, cancel } => {
            let result = discord
                .cancel_boost(&slot, cancel)
                .await
                .map(boost_slot)
                .map_err(words);
            InventoryAnswer::Canceled {
                slot,
                cancel,
                result,
            }
        }
        InventoryAsk::Gifts => InventoryAnswer::Gifts(
            discord
                .gifts()
                .await
                .map(|found| found.into_iter().map(gift).collect())
                .map_err(|error| format!("Couldn't read your gifts: {error}")),
        ),
        InventoryAsk::MakeLink { sku, plan } => {
            let result = discord
                .make_gift_code(&sku, plan.as_deref())
                .await
                .map(gift_link)
                .map_err(words);
            InventoryAnswer::LinkMade { sku, plan, result }
        }
        InventoryAsk::Revoke(code) => {
            let result = discord.revoke_gift_code(&code).await.map_err(words);
            InventoryAnswer::Revoked { code, result }
        }
    }
}

fn boost_slot(found: inventory::BoostSlot) -> BoostSlot {
    BoostSlot {
        id: found.id,
        server: found.guild.as_deref().map(discord::server_id),
        since: found.since,
        canceled: found.canceled,
        term: match found.term {
            inventory::Term::Unknown => BoostTerm::Unknown,
            inventory::Term::Renews(at) => BoostTerm::Renews(at),
            inventory::Term::Ends(at) => BoostTerm::Ends(at),
            inventory::Term::Paid(at) => BoostTerm::Paid(at),
        },
        cooldown: found.cooldown,
    }
}

fn gift_link(found: inventory::GiftCode) -> GiftLink {
    GiftLink {
        code: found.code,
        expires: found.expires,
    }
}

fn gift(found: inventory::Gifts) -> Gift {
    Gift {
        name: found.name.unwrap_or_else(|| "Gift".to_owned()),
        sku: found.sku,
        plan: found.plan,
        interval: found.interval,
        copies: found.copies,
        codes: found.codes.into_iter().map(gift_link).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::commands::NOT_DISCORD;
    use super::*;

    #[tokio::test]
    async fn without_discord_each_fails_with_why() {
        let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
        let rest = command(
            Command::Discord(DiscordCommand::Inventory(InventoryAsk::Revoke("x".into()))),
            Err(NOT_DISCORD),
            &events,
        );
        assert!(rest.is_none());
        assert!(matches!(
            received.recv().await,
            Some(Event::Inventory(InventoryAnswer::Revoked { code, result: Err(why) }))
                if code == "x" && why == NOT_DISCORD
        ));
    }

    #[test]
    fn a_boost_names_its_server_as_backcord_does() {
        let slot = boost_slot(inventory::BoostSlot {
            id: "1".into(),
            guild: Some("42".into()),
            since: None,
            canceled: false,
            term: inventory::Term::Renews(5),
            cooldown: None,
            subscription: None,
        });
        assert_eq!(slot.server, Some(discord::server_id("42")));
        assert_eq!(slot.term, BoostTerm::Renews(5));
    }
}
