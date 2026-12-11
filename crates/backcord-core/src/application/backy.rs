//! Backy Scanner's Presence Lab and Mutual Scanner, from what the core
//! already holds: someone's name and avatar by id, and the members of the
//! servers chosen with what they share with this account. Neither asks
//! Discord for anything.

use super::*;

impl Application {
    /// Presence Lab: someone BACKCORD already knows, by user id: their name
    /// and avatar's address; none for someone it never met.
    pub fn known_user(&self, user: &str) -> Option<(String, Option<String>)> {
        if let Some(person) = self.state.person(user) {
            return Some((person.name, person.avatar));
        }
        #[cfg(feature = "discord")]
        if let Some(snapshot) = self.discord.as_ref() {
            let names = snapshot.names.read();
            let name = names.user_name(user).or_else(|| names.username(user))?;
            return Some((name.to_owned(), Some(names.avatar(None, user))));
        }
        None
    }

    /// Mutual Scanner: the members BACKCORD holds of `servers` (the
    /// window's server ids) who share more with this account, as
    /// [`crate::mutual_scanner::scan`] picks them, and the servers'
    /// names. It reads the cache alone.
    #[cfg(feature = "discord")]
    pub fn mutual_scan(
        &self,
        servers: &[String],
        options: crate::mutual_scanner::Options,
    ) -> (Vec<crate::mutual_scanner::Match>, Vec<String>) {
        use crate::mutual_scanner::{self, Member};
        let Some(snapshot) = self.discord.as_ref() else {
            return Default::default();
        };
        let me = snapshot.user_id.as_deref();
        let named: HashMap<&str, &str> = snapshot
            .servers
            .iter()
            .map(|marked| (marked.server.id.as_str(), marked.server.name.as_str()))
            .collect();
        let guilds: Vec<&str> = servers
            .iter()
            .filter_map(|server| discord::parse_server(server))
            .filter(|guild| named.contains_key(guild))
            .collect();
        let members = {
            let names = snapshot.names.read();
            // Each person once, with the first server scanned they're in,
            // whose nickname and avatar they show with.
            let mut first: HashMap<String, &str> = HashMap::new();
            let mut people: Vec<String> = Vec::new();
            for guild in &guilds {
                for user in names.known_members(guild) {
                    if Some(user.as_str()) != me && !first.contains_key(&user) {
                        first.insert(user.clone(), guild);
                        people.push(user);
                    }
                }
            }
            let shared = names.servers_of(&people);
            people
                .into_iter()
                .map(|user| {
                    let guild = first.get(&user).copied().unwrap_or_default();
                    let name = names
                        .nickname(guild, &user)
                        .or_else(|| names.user_name(&user))
                        .or_else(|| names.username(&user))
                        .unwrap_or(&user)
                        .to_owned();
                    Member {
                        avatar: Some(names.avatar(Some(guild), &user)),
                        bot: names.is_bot(&user),
                        friend: snapshot.friends.contains(&user),
                        servers: shared
                            .get(&user)
                            .into_iter()
                            .flatten()
                            .filter_map(|server| {
                                Some((server.clone(), (*named.get(server.as_str())?).to_owned()))
                            })
                            .collect(),
                        name,
                        id: user,
                    }
                })
                .collect()
        };
        let found =
            mutual_scanner::with_learned(|learned| mutual_scanner::scan(members, learned, options));
        let scanned = guilds
            .iter()
            .filter_map(|guild| named.get(guild))
            .map(|name| (*name).to_owned())
            .collect();
        (found, scanned)
    }
}

#[cfg(all(test, feature = "discord"))]
mod tests {
    use super::*;
    use crate::mutual_scanner::Options;

    #[test]
    fn mutual_scan_reads_only_the_cached_members() {
        // Alice, "1", is this account; Dave, "4", her friend.
        let app = member_server(&["30"]);
        let (found, scanned) = app.mutual_scan(&[discord::server_id("10")], Options::default());
        assert_eq!(scanned, ["Test"]);
        assert!(
            found.is_empty(),
            "one server shared, no profile opened: no one matches"
        );
        assert_eq!(
            app.known_user("3").map(|known| known.0).as_deref(),
            Some("Cara")
        );
        assert_eq!(app.known_user("12345"), None);

        // Cara's profile, opened, names a mutual friend and another server.
        crate::mutual_scanner::learn(
            "3",
            vec![("77".into(), "Elsewhere".into())],
            vec![("4".into(), "Dave".into())],
        );
        let (found, _) = app.mutual_scan(&[discord::server_id("10")], Options::default());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Cara");
        assert_eq!(found[0].servers, ["Test", "Elsewhere"]);
        assert_eq!(found[0].friends.as_deref(), Some(&["Dave".to_owned()][..]));
    }
}
