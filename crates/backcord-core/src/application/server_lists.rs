//! Boost Counts and Mutual Server Members, from Plugins: a Discord
//! server's boosters, and the people two servers share, as far as BACKCORD
//! has met them. Each reads the member objects Discord has sent; nothing
//! is asked of Discord for them.

use super::*;

/// A server's boosts, as Boost Counts shows them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Boosters {
    /// How many boosts the server has, all told, as Discord counts them.
    pub total: u32,
    /// Its boosters known, each by user id and name, with since when they
    /// boost, in Unix milliseconds: the longest first.
    pub known: Vec<(String, String, u64)>,
}

impl Application {
    /// The name a person goes by in a place: their nickname there, else
    /// their display name, else their username, else their id.
    #[cfg_attr(
        not(feature = "discord"),
        allow(dead_code, reason = "only Discord uses it")
    )]
    fn member_name(&self, place: &str, user: &str) -> String {
        let facts = self.author_facts(place, user);
        facts
            .nick
            .or(facts.display)
            .or(facts.username)
            .unwrap_or_else(|| user.to_owned())
    }

    /// Boost Counts: the boosters of the Discord server `server` (its
    /// server id), when it's known.
    pub fn boosters(&self, server: &str) -> Option<Boosters> {
        #[cfg(feature = "discord")]
        if let Some((found, None, _)) = self.discord_place(server) {
            let snapshot = self.discord.as_ref()?;
            let ids = snapshot.names.read().boosters(&found.id);
            let mut known: Vec<(String, String, u64)> = ids
                .into_iter()
                .map(|(user, since)| {
                    let name = self.member_name(server, &user);
                    (user, name, since)
                })
                .collect();
            known.sort_by(|a, b| a.2.cmp(&b.2).then_with(|| a.1.cmp(&b.1)));
            return Some(Boosters {
                total: found.boosts,
                known,
            });
        }
        let _ = server;
        None
    }

    /// Mutual Server Members: the people known to be members of both
    /// Discord servers (by server id), by user id and name, in the order of
    /// their names.
    pub fn common_members(&self, first: &str, second: &str) -> Vec<(String, String)> {
        #[cfg(feature = "discord")]
        if let (Some(a), Some(b), Some(snapshot)) = (
            discord::parse_server(first),
            discord::parse_server(second),
            self.discord.as_ref(),
        ) && a != b
        {
            let (ours, theirs) = {
                let names = snapshot.names.read();
                (names.known_members(a), names.known_members(b))
            };
            let theirs: std::collections::HashSet<String> = theirs.into_iter().collect();
            let me = snapshot.user_id.as_deref();
            let mut common: Vec<(String, String)> = ours
                .into_iter()
                .filter(|user| theirs.contains(user) && Some(user.as_str()) != me)
                .map(|user| {
                    let name = self.member_name(first, &user);
                    (user, name)
                })
                .collect();
            common.sort_by_key(|(_, name)| name.to_lowercase());
            return common;
        }
        let _ = (first, second);
        Vec::new()
    }
}
