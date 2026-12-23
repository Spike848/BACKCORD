//! People that messages mention whom BACKCORD has no name for: a bot's
//! message that calls on nobody, or an embed, names them by id alone. Each is
//! asked of Discord once, those of one screen together, as the authors of
//! messages are ([`super::Request::Members`]).

use std::collections::HashSet;

/// The most asked for at a time, as many as one request to the gateway takes.
const TOGETHER: usize = 100;

/// The most waiting to be asked for: a text can name any number of ids.
const WAITING: usize = 1000;

/// The most remembered as asked for, a few hundred KB.
const ASKED: usize = 10_000;

/// Each by their server's id and their own.
#[derive(Debug, Default)]
pub(super) struct Unnamed {
    waiting: HashSet<(u64, u64)>,
    asked: HashSet<(u64, u64)>,
}

impl Unnamed {
    /// Has `users` of `guild` asked for next, but for those asked before.
    pub(super) fn note(&mut self, guild: &str, users: Vec<u64>) {
        let Ok(guild) = guild.parse() else {
            return;
        };
        for user in users {
            if self.waiting.len() >= WAITING {
                return;
            }
            if !self.asked.contains(&(guild, user)) {
                self.waiting.insert((guild, user));
            }
        }
    }

    /// Those of `guild` to ask for now, asked for from here on.
    pub(super) fn take(&mut self, guild: &str) -> Vec<String> {
        let Ok(guild) = guild.parse::<u64>() else {
            return Vec::new();
        };
        let users: Vec<u64> = self
            .waiting
            .iter()
            .filter(|(server, _)| *server == guild)
            .map(|(_, user)| *user)
            .take(TOGETHER)
            .collect();
        if self.asked.len() >= ASKED {
            self.asked.clear();
        }
        for user in &users {
            self.waiting.remove(&(guild, *user));
            self.asked.insert((guild, *user));
        }
        users.iter().map(u64::to_string).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_is_asked_for_once_in_their_own_server() {
        let mut unnamed = Unnamed::default();
        unnamed.note("10", vec![2, 3, 2]);
        unnamed.note("20", vec![2]);
        let mut first = unnamed.take("10");
        first.sort_unstable();
        assert_eq!(first, ["2", "3"]);
        assert!(unnamed.take("10").is_empty());
        unnamed.note("10", vec![2, 3]);
        assert!(unnamed.take("10").is_empty(), "asked for before");
        assert_eq!(unnamed.take("20"), ["2"], "another server's own");
        unnamed.note("@me", vec![4]);
        assert!(unnamed.take("@me").is_empty(), "a DM has no members");
    }

    #[test]
    fn many_go_a_hundred_at_a_time() {
        let mut unnamed = Unnamed::default();
        unnamed.note("10", (1..=150).collect());
        assert_eq!(unnamed.take("10").len(), 100);
        assert_eq!(unnamed.take("10").len(), 50);
        unnamed.note("10", (1000..9000).collect());
        assert_eq!(unnamed.waiting.len(), WAITING);
    }
}
