//! A server's Server Boosts page, in place of a conversation, as Discord's
//! client opens it from the Boost Goal bar: its levels, what else its boosts
//! unlock, how many it has and has spent, and who gave them. The page is
//! kept only while it shows. See "Server Boosts" in docs/discord/servers.md.

use std::time::Instant;

use super::*;
use crate::chat::ServerBoosts;

/// Server Boosts on screen, for the server navigated to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoostsPage {
    /// The server's id.
    pub server: String,
    /// Its boosts and its level, as Discord's gateway has them.
    pub total: u32,
    pub tier: u8,
    pub loading: bool,
    pub error: Option<String>,
    pub found: Option<ServerBoosts>,
    /// When the page opened, which its levels' lines fill from.
    pub opened: Instant,
    /// What its boosts are spent on changed while it was being read: it's
    /// read again after.
    pub stale: bool,
}

impl BoostsPage {
    /// How many boosts are left to spend, when that's known.
    pub fn available(&self) -> Option<u32> {
        let spent = self.found.as_ref()?.spent?;
        Some(self.total.saturating_sub(spent))
    }

    /// Whether the server has one of Discord's features, or one that starts
    /// with `feature` when it ends in "_".
    pub fn has(&self, feature: &str) -> bool {
        self.found.as_ref().is_some_and(|found| {
            found.features.iter().any(|known| {
                known == feature || (feature.ends_with('_') && known.starts_with(feature))
            })
        })
    }
}

impl AppState {
    /// Whether a server has the page: a Discord server, while connected.
    pub(super) fn offers_boosts(&self, server: &str) -> bool {
        self.discord_online
            && self
                .servers
                .iter()
                .any(|known| known.id == server && known.discord)
    }
}

impl Application {
    /// How many members a Discord server has, by its server id, as Discord
    /// counts them.
    pub fn member_total(&self, server: &str) -> Option<u64> {
        #[cfg(feature = "discord")]
        if let Some((found, None, _)) = self.discord_place(server) {
            return found.member_count;
        }
        let _ = server;
        None
    }

    /// A server's boosts and its level.
    fn boost_counts(&self, server: &str) -> (u32, u8) {
        #[cfg(feature = "discord")]
        if let Some((found, None, _)) = self.discord_place(server) {
            return (found.boosts, found.premium_tier);
        }
        let _ = server;
        (0, 0)
    }

    /// Opens Server Boosts for the server navigated to, in place of its
    /// conversation.
    pub(super) fn open_boosts(&mut self) -> Vec<Effect> {
        let Navigation::Server(server) = self.state.navigation.clone() else {
            return vec![];
        };
        if self.state.boosts_page.is_some() || !self.state.offers_boosts(&server) {
            return vec![];
        }
        let previous = self.state.place();
        let mut effects = self.deselect();
        self.state.browse = None;
        let (total, tier) = self.boost_counts(&server);
        self.state.boosts_page = Some(BoostsPage {
            server: server.clone(),
            total,
            tier,
            loading: false,
            error: None,
            found: None,
            opened: Instant::now(),
            stale: false,
        });
        if !self.state.nav_walking {
            self.state
                .record_visit(previous, &HistoryPlace::Boosts(server));
        }
        effects.extend(self.ask_boosts());
        effects
    }

    /// Asks Discord for the open page's boosts, unless it's asked already,
    /// and for this account's, whose dates the page shows, when they aren't
    /// read yet.
    pub(super) fn ask_boosts(&mut self) -> Vec<Effect> {
        let Some(page) = self.state.boosts_page.as_mut().filter(|page| !page.loading) else {
            return vec![];
        };
        page.loading = true;
        page.error = None;
        let mut effects = vec![Effect::Backend(Command::Discord(
            DiscordCommand::ServerBoosts {
                server: page.server.clone(),
            },
        ))];
        if self.state.inventory.boosts.value.is_none() {
            effects.extend(self.inventory_input(InventoryInput::LoadBoosts));
        }
        effects
    }

    pub(super) fn boosts_loaded(&mut self, server: &str, result: Result<ServerBoosts, String>) {
        if self
            .state
            .boosts_page
            .as_ref()
            .is_none_or(|page| page.server != server)
        {
            return;
        }
        #[cfg(feature = "discord")]
        let result = result.map(|mut found| {
            self.name_boosters(server, &mut found);
            found
        });
        let Some(page) = self.state.boosts_page.as_mut() else {
            return;
        };
        page.loading = false;
        match result {
            Ok(found) if page.found.as_ref().is_some_and(|had| had.read > found.read) => {}
            Ok(found) => {
                page.error.clone_from(&found.refused);
                let known = &mut self.state.inventory.power_ups;
                known.retain(|one| one.server != server);
                known.extend(found.power_ups.iter().cloned());
                page.found = Some(found);
            }
            Err(error) => page.error = Some(error),
        }
    }

    /// Those who gave boosts as the server's members see them: their names
    /// there, in the colours of their highest coloured role.
    #[cfg(feature = "discord")]
    fn name_boosters(&self, server: &str, found: &mut ServerBoosts) {
        let Some((place, None, _)) = self.discord_place(server) else {
            return;
        };
        for line in &mut found.activity {
            let facts = self.author_facts(server, &line.user);
            if let Some(name) = facts.nick.or(facts.display).or(facts.username) {
                line.name = name;
            }
            let roles = self.member_roles(server, &line.user);
            line.color = roles
                .iter()
                .filter_map(|role| place.role_colors.get(role))
                .max_by_key(|(position, _)| *position)
                .map(|(_, color)| *color);
            line.gradient = self.role_gradient(server, &roles);
        }
    }

    /// Shows Discord's latest word on the open page: another boost has its
    /// list read again. It closes when its server is gone.
    #[cfg(feature = "discord")]
    pub(super) fn refresh_boosts(&mut self) -> Vec<Effect> {
        let Some(server) = self
            .state
            .boosts_page
            .as_ref()
            .map(|page| page.server.clone())
        else {
            return vec![];
        };
        if !self.state.servers.iter().any(|known| known.id == server) {
            self.state.boosts_page = None;
            return vec![];
        }
        let (total, tier) = self.boost_counts(&server);
        // One being read may not have it yet: it's asked for again after.
        let Some(page) = self.state.boosts_page.as_mut().filter(|page| !page.loading) else {
            return vec![];
        };
        let stale = std::mem::take(&mut page.stale);
        if !stale && (page.total, page.tier) == (total, tier) {
            return vec![];
        }
        page.total = total;
        page.tier = tier;
        self.ask_boosts()
    }
}
