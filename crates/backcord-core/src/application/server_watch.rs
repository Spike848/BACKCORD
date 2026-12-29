//! Who joins and leaves the servers this account moderates, as Discord says
//! it, kept in memory while BACKCORD runs, for Moderator Board; and Join
//! Rush Warning, in Plugins, which says once that many people joined one of
//! them in a short time. It only says so: nothing is done to anyone, and
//! nothing runs between one join and the next.

use std::collections::{HashMap, VecDeque};

use super::*;

/// How many are kept for a server.
const KEPT: usize = 200;

/// How long a time a rush is counted over, and how long nothing more is said
/// of a server after a warning, in milliseconds.
const RUSH: u64 = 60_000;
const QUIET: u64 = 10 * 60_000;

/// How many joins in a minute are a rush, unless chosen, and the fewest and
/// most that can be.
pub const RUSH_JOINS: usize = 10;
pub const RUSH_LEAST: usize = 3;
pub const RUSH_MOST: usize = 100;

/// Someone who joined a server or left it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Coming {
    pub user: String,
    pub name: String,
    /// When, in Unix milliseconds.
    pub at: u64,
    pub joined: bool,
}

#[derive(Default)]
pub(super) struct ServerWatch {
    /// How many joins in a minute make a rush; none while the warning is
    /// off.
    rush: Option<usize>,
    /// The account they're for.
    account: Option<String>,
    /// By server id, the newest last.
    seen: HashMap<String, VecDeque<Coming>>,
    /// When a server's rush was last said, in Unix milliseconds.
    told: HashMap<String, u64>,
}

impl ServerWatch {
    /// Those kept of a server for the account `me`, the oldest first.
    pub(super) fn of(&self, server: &str, me: Option<&str>) -> impl Iterator<Item = &Coming> {
        self.seen
            .get(server)
            .filter(|_| self.account.as_deref() == me)
            .into_iter()
            .flatten()
    }

    /// Keeps it, and says how many joined in the last minute when that's a
    /// rush nobody was told of lately.
    fn note(&mut self, server: &str, coming: Coming, now: u64) -> Option<usize> {
        let joined = coming.joined;
        let seen = self.seen.entry(server.to_owned()).or_default();
        if seen.len() >= KEPT {
            seen.pop_front();
        }
        seen.push_back(coming);
        let rush = self.rush.filter(|_| joined)?;
        let count = seen
            .iter()
            .filter(|coming| coming.joined && coming.at + RUSH > now)
            .count();
        let quiet = self.told.get(server).is_some_and(|told| told + QUIET > now);
        if count < rush || quiet {
            return None;
        }
        self.told.insert(server.to_owned(), now);
        Some(count)
    }
}

impl Application {
    /// Join Rush Warning, from this many joins in a minute, or off.
    pub(super) fn warn_of_rushes(&mut self, joins: Option<usize>) {
        self.server_watch.rush = joins.map(|joins| joins.clamp(RUSH_LEAST, RUSH_MOST));
        self.server_watch.told.clear();
    }

    /// Someone joined a server or left it; `name` as Discord gave it.
    pub(super) fn member_came(
        &mut self,
        server: &str,
        user: String,
        name: Option<String>,
        joined: Option<u64>,
    ) {
        let now = crate::clock::now_ms();
        self.member_came_at(server, user, name, joined, now);
    }

    pub(super) fn member_came_at(
        &mut self,
        server: &str,
        user: String,
        name: Option<String>,
        joined: Option<u64>,
        now: u64,
    ) {
        if !self.may_see_board(server) {
            return;
        }
        if self.server_watch.account != self.state.discord_user {
            self.server_watch
                .account
                .clone_from(&self.state.discord_user);
            self.server_watch.seen.clear();
            self.server_watch.told.clear();
        }
        let coming = Coming {
            name: self
                .known_name(server, &user)
                .or(name)
                .unwrap_or_else(|| user.clone()),
            user,
            at: joined.filter(|at| *at > 0).unwrap_or(now),
            joined: joined.is_some(),
        };
        self.board_coming(server, &coming);
        let Some(count) = self.server_watch.note(server, coming, now) else {
            return;
        };
        if let Some(server) = self.state.servers.iter().find(|known| known.id == server) {
            self.state.notice = Some(format!(
                "Many people are joining {}: {count} in the last minute.",
                server.name
            ));
        }
    }
}
