//! Server Boost and Gift Inventory, Discord's settings pages for what the
//! account bought: its boosts, each moved to another server or put on one
//! after asking, once its cooldown has ended, and canceled or kept again
//! after asking; and its gifts by kind, a link made for one, copied, or
//! revoked. Each list is read as its page shows. See "Server Boosts and
//! gifts" in docs/discord/README.md.

use super::*;
use crate::chat::{BoostSlot, BoostTerm, Gift, GiftLink, InventoryAnswer, InventoryAsk, PowerUp};

/// What the preview can't do, without Discord.
const PREVIEW: &str = "The preview can't change a Discord account.";

/// What Server Boost asks before it's done, or the server being chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BoostQuestion {
    /// Choosing the server the boost `slot` goes to.
    Pick {
        slot: String,
    },
    /// Putting the boost `slot` on `server`, from wherever it was.
    Move {
        slot: String,
        server: String,
    },
    Cancel {
        slot: String,
    },
    Uncancel {
        slot: String,
    },
}

/// What the last change on Server Boost did, on the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BoostNotice {
    /// A boost went to the server of this name.
    Boosted(String),
    Canceled,
    Saved,
}

/// Server Boost and Gift Inventory, as their pages show them.
#[derive(Clone, Debug, Default)]
pub struct Inventory {
    pub boosts: Loaded<Vec<BoostSlot>>,
    /// When the boosts were read, in Unix milliseconds; 0 before they are,
    /// and once the connection was lost, as a change meanwhile isn't known.
    pub boosts_read: u64,
    /// They changed while they were being read: they're read again after.
    pub(super) boosts_stale: bool,
    /// The power-ups with an end, of the servers whose Server Boosts page
    /// was opened since BACKCORD started.
    pub power_ups: Vec<PowerUp>,
    pub gifts: Loaded<Vec<Gift>>,
    /// The question being asked, before it's confirmed.
    pub asking: Option<BoostQuestion>,
    /// Waiting for Discord to do what was asked.
    pub busy: bool,
    /// Why what was asked failed, in its dialog.
    pub error: Option<String>,
    pub notice: Option<BoostNotice>,
    /// Why making or revoking a gift link failed, on Gift Inventory.
    pub gift_error: Option<String>,
    /// The kinds of gift (SKU and plan) whose link is being made.
    pub making: Vec<(String, Option<String>)>,
}

/// Something done on Server Boost or Gift Inventory.
#[derive(Clone, Debug)]
pub enum InventoryInput {
    /// The page showed, or Retry was pressed: the list is read again.
    LoadBoosts,
    LoadGifts,
    /// Asks, or with none stops asking.
    Ask(Option<BoostQuestion>),
    Confirm,
    /// Makes a link for one of the gifts of `sku` and `plan`.
    MakeLink {
        sku: String,
        plan: Option<String>,
    },
    /// Revokes a gift link by its code.
    Revoke(String),
}

/// The preview's boosts: one on its first server, on cooldown; one
/// canceled there; one unused.
fn preview_boosts(state: &AppState) -> Vec<BoostSlot> {
    let server = state.servers.first().map(|server| server.id.clone());
    let now = crate::clock::now_ms();
    const DAY: u64 = 86_400_000;
    vec![
        BoostSlot {
            id: "1".into(),
            server: server.clone(),
            since: Some(now.saturating_sub(3 * DAY)),
            canceled: false,
            term: BoostTerm::Renews(now + 12 * DAY),
            cooldown: Some(now + 4 * DAY),
        },
        BoostSlot {
            id: "2".into(),
            server,
            since: Some(now.saturating_sub(40 * DAY)),
            canceled: true,
            term: BoostTerm::Ends(now + 12 * DAY),
            cooldown: None,
        },
        BoostSlot {
            id: "3".into(),
            server: None,
            since: None,
            canceled: false,
            term: BoostTerm::Paid(now + 26 * DAY),
            cooldown: None,
        },
    ]
}

/// The preview's gifts: two months of Nitro, one with a link.
fn preview_gifts() -> Vec<Gift> {
    vec![Gift {
        sku: "521847234246082599".into(),
        plan: Some("511651880837840896".into()),
        name: "Nitro".into(),
        interval: Some((1, 1)),
        copies: 2,
        codes: vec![GiftLink {
            code: "PreviewGiftLink1".into(),
            expires: Some(crate::clock::now_ms() + 30 * 3_600_000),
        }],
    }]
}

fn ask(ask: InventoryAsk) -> Vec<Effect> {
    vec![Effect::Backend(Command::Discord(
        DiscordCommand::Inventory(ask),
    ))]
}

impl Application {
    pub(super) fn inventory_input(&mut self, input: InventoryInput) -> Vec<Effect> {
        let preview = self.state.preview;
        match input {
            InventoryInput::LoadBoosts => {
                if preview {
                    let boosts = preview_boosts(&self.state);
                    self.state.inventory.boosts.value.get_or_insert(boosts);
                    return vec![];
                }
                if !self.state.inventory.boosts.start() {
                    return vec![];
                }
                ask(InventoryAsk::Boosts)
            }
            InventoryInput::LoadGifts => {
                let gifts = &mut self.state.inventory.gifts;
                if preview {
                    gifts.value.get_or_insert_with(preview_gifts);
                    return vec![];
                }
                if !gifts.start() {
                    return vec![];
                }
                ask(InventoryAsk::Gifts)
            }
            InventoryInput::Ask(asking) => {
                let inventory = &mut self.state.inventory;
                if !inventory.busy {
                    inventory.asking = asking;
                    inventory.error = None;
                }
                vec![]
            }
            InventoryInput::Confirm => {
                let inventory = &mut self.state.inventory;
                let Some(asking) = inventory.asking.clone().filter(|_| !inventory.busy) else {
                    return vec![];
                };
                let asked = match asking {
                    BoostQuestion::Pick { .. } => return vec![],
                    BoostQuestion::Move { slot, server } => InventoryAsk::Boost { slot, server },
                    BoostQuestion::Cancel { slot } => InventoryAsk::Cancel { slot, cancel: true },
                    BoostQuestion::Uncancel { slot } => InventoryAsk::Cancel {
                        slot,
                        cancel: false,
                    },
                };
                if preview {
                    inventory.error = Some(PREVIEW.into());
                    return vec![];
                }
                inventory.busy = true;
                inventory.error = None;
                inventory.notice = None;
                ask(asked)
            }
            InventoryInput::MakeLink { sku, plan } => {
                let inventory = &mut self.state.inventory;
                if preview {
                    inventory.gift_error = Some(PREVIEW.into());
                    return vec![];
                }
                let kind = (sku, plan);
                if inventory.making.contains(&kind) {
                    return vec![];
                }
                inventory.gift_error = None;
                inventory.making.push(kind.clone());
                ask(InventoryAsk::MakeLink {
                    sku: kind.0,
                    plan: kind.1,
                })
            }
            InventoryInput::Revoke(code) => {
                let inventory = &mut self.state.inventory;
                if preview {
                    inventory.gift_error = Some(PREVIEW.into());
                    return vec![];
                }
                inventory.gift_error = None;
                ask(InventoryAsk::Revoke(code))
            }
        }
    }

    /// Discord changed this account's boosts, or with a server what its
    /// boosts are spent on: what was read of them is read again, once the
    /// read under way ends. What nobody read yet stays unread.
    pub(super) fn boosts_changed(&mut self, server: Option<&str>) -> Vec<Effect> {
        let Some(server) = server else {
            let inventory = &mut self.state.inventory;
            if inventory.boosts.loading {
                inventory.boosts_stale = true;
            } else if inventory.boosts.value.is_some() {
                return self.inventory_input(InventoryInput::LoadBoosts);
            }
            return vec![];
        };
        match &mut self.state.boosts_page {
            Some(page) if page.server == server && page.loading => page.stale = true,
            Some(page) if page.server == server => return self.ask_boosts(),
            _ => {}
        }
        vec![]
    }

    pub(super) fn inventory_answered(&mut self, answer: InventoryAnswer) -> Vec<Effect> {
        let inventory = &mut self.state.inventory;
        match answer {
            InventoryAnswer::Boosts(result) => {
                if result.is_ok() {
                    inventory.boosts_read = crate::clock::now_ms();
                }
                inventory.boosts.finish(result);
                if std::mem::take(&mut inventory.boosts_stale) {
                    return self.inventory_input(InventoryInput::LoadBoosts);
                }
            }
            InventoryAnswer::Boosted { server, result, .. } => {
                inventory.busy = false;
                match result {
                    Ok(()) => {
                        inventory.asking = None;
                        let name = self
                            .state
                            .servers
                            .iter()
                            .find(|found| found.id == server)
                            .map(|found| found.name.clone())
                            .unwrap_or_default();
                        self.state.inventory.notice = Some(BoostNotice::Boosted(name));
                        // Where each boost is, and its cooldown, as Discord
                        // has them now.
                        return self.inventory_input(InventoryInput::LoadBoosts);
                    }
                    Err(error) => inventory.error = Some(error),
                }
            }
            InventoryAnswer::Canceled {
                slot,
                cancel,
                result,
            } => {
                inventory.busy = false;
                match result {
                    Ok(changed) => {
                        inventory.asking = None;
                        inventory.notice = Some(if cancel {
                            BoostNotice::Canceled
                        } else {
                            BoostNotice::Saved
                        });
                        if let Some(found) = inventory
                            .boosts
                            .value
                            .iter_mut()
                            .flatten()
                            .find(|found| found.id == slot)
                        {
                            *found = changed;
                        }
                    }
                    Err(error) => inventory.error = Some(error),
                }
            }
            InventoryAnswer::Gifts(result) => inventory.gifts.finish(result),
            InventoryAnswer::LinkMade { sku, plan, result } => {
                inventory
                    .making
                    .retain(|kind| !(kind.0 == sku && kind.1 == plan));
                match result {
                    Ok(link) => {
                        if let Some(gift) = inventory
                            .gifts
                            .value
                            .iter_mut()
                            .flatten()
                            .find(|gift| gift.sku == sku && gift.plan == plan)
                        {
                            gift.codes.push(link);
                        }
                    }
                    Err(error) => inventory.gift_error = Some(error),
                }
            }
            InventoryAnswer::Revoked { code, result } => match result {
                Ok(()) => {
                    for gift in inventory.gifts.value.iter_mut().flatten() {
                        gift.codes.retain(|link| link.code != code);
                    }
                }
                Err(error) => inventory.gift_error = Some(error),
            },
        }
        vec![]
    }
}
