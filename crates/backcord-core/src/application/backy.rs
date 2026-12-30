//! Backy Presence Lab and Backy Scanner, from what the core already holds:
//! someone's name and avatar by id, the people the lab's picker offers,
//! and the members of the servers chosen with what they share with this
//! account, or those of a Member Export file read in. Neither asks Discord
//! for anything by itself; a match's Load profile opens that one profile,
//! as clicking a name does, and Export and analyse runs Member Export's own
//! profile requests, started by the user's click.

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

    /// Presence Lab's picker: the people BACKCORD already knows whose name
    /// or username has a word starting with `query`, or whose id does,
    /// any case: friends first, then DMs, then anyone the cache names (a
    /// member list, a message, a voice channel); at most `most`, this
    /// account and `skip` left out. An empty `query` offers friends and
    /// DMs alone. It looks no further once it has `most`.
    #[cfg(feature = "discord")]
    pub fn known_people(
        &self,
        query: &str,
        skip: &[String],
        most: usize,
    ) -> Vec<crate::presence_lab::Known> {
        use crate::presence_lab::{Known, KnownFrom};
        let query = query.trim().to_lowercase();
        let me = self.state.discord_user.as_deref();
        let fits = |id: &str, name: &str| {
            if query.is_empty() || id.starts_with(&query) {
                return true;
            }
            let name = name.to_lowercase();
            name.starts_with(&query) || name.split_whitespace().any(|word| word.starts_with(&query))
        };
        let mut found: Vec<Known> = Vec::new();
        let offer = |found: &mut Vec<Known>, known: Known| {
            if found.len() < most
                && known.id.parse::<u64>().is_ok()
                && Some(known.id.as_str()) != me
                && !skip.contains(&known.id)
                && !found.iter().any(|each| each.id == known.id)
            {
                found.push(known);
            }
        };
        for friend in &self.state.friends {
            if found.len() >= most {
                return found;
            }
            if fits(&friend.id, &friend.name) {
                offer(
                    &mut found,
                    Known {
                        id: friend.id.clone(),
                        name: friend.name.clone(),
                        avatar: friend.avatar.clone(),
                        from: KnownFrom::Friend,
                    },
                );
            }
        }
        for room in self
            .state
            .rooms
            .iter()
            .filter(|room| room.direct && room.network == Network::Discord)
        {
            if found.len() >= most {
                return found;
            }
            if let Some(person) = room.person.as_deref()
                && fits(person, &room.name)
            {
                offer(
                    &mut found,
                    Known {
                        id: person.to_owned(),
                        name: room.name.clone(),
                        avatar: room.avatar.clone(),
                        from: KnownFrom::Dm,
                    },
                );
            }
        }
        if !query.is_empty()
            && found.len() < most
            && let Some(snapshot) = self.discord.as_ref()
        {
            let names = snapshot.names.read();
            let mut ids = names.find_users(&query);
            ids.extend(names.find_usernames(&query));
            if query.bytes().all(|byte| byte.is_ascii_digit()) && names.user_name(&query).is_some()
            {
                ids.insert(0, query.clone());
            }
            for id in ids {
                if found.len() >= most {
                    break;
                }
                let Some(name) = names.user_name(&id).or_else(|| names.username(&id)) else {
                    continue;
                };
                let known = Known {
                    name: name.to_owned(),
                    avatar: Some(names.avatar(None, &id)),
                    id,
                    from: KnownFrom::Member,
                };
                offer(&mut found, known);
            }
        }
        found
    }

    /// What [`Self::known_people`] searches the names of: their version and
    /// how many people they hold. A username changed alone doesn't show in
    /// it, nor does someone learned in the place of one forgotten.
    #[cfg(feature = "discord")]
    pub fn names_known(&self) -> (u64, usize) {
        self.discord
            .as_ref()
            .map_or((0, 0), |snapshot| snapshot.names.read().state_in(""))
    }

    /// Presence Lab: where the people followed are in voice now, as the
    /// snapshot the core holds says, so someone followed or made active
    /// while in voice has their session opened at once. The window asks
    /// only while the lab is on.
    #[cfg(feature = "discord")]
    pub fn presence_lab_catch_up(&self) {
        if let Some(snapshot) = self.discord.as_ref() {
            crate::presence_lab::take_in(snapshot);
        }
    }

    /// Mutual Scanner's Load profile: `user`'s profile opens, large, and is
    /// fetched, as clicking their name does, in `guild` (a server scanned,
    /// by id) or outside any: one request, made by the click.
    pub(super) fn show_scanned_profile(
        &mut self,
        guild: Option<String>,
        user: String,
    ) -> Vec<Effect> {
        if user.is_empty() || !user.bytes().all(|byte| byte.is_ascii_digit()) {
            return vec![];
        }
        let (name, avatar) = self
            .known_user(&user)
            .unwrap_or_else(|| (user.clone(), None));
        let guild = guild
            .filter(|guild| !guild.is_empty())
            .unwrap_or_else(|| crate::discord::DM_GUILD.to_owned());
        self.open_profile(
            crate::discord::room_id(&guild, "0"),
            Profile {
                id: user,
                name,
                avatar,
                ..Default::default()
            },
            true,
        )
    }

    /// Backy Scanner: the members BACKCORD holds of `servers` (the
    /// window's server ids) who share more with this account, as
    /// [`crate::mutual_scanner::scan`] picks them, and the servers'
    /// names. It reads the cache alone.
    #[cfg(feature = "discord")]
    pub fn mutual_scan(
        &self,
        servers: &[String],
        options: crate::mutual_scanner::Options,
    ) -> (Vec<crate::mutual_scanner::Match>, Vec<String>) {
        use crate::mutual_scanner;
        let (members, scanned) = self.mutual_members(servers);
        let found =
            mutual_scanner::with_learned(|learned| mutual_scanner::scan(members, learned, options));
        (found, scanned)
    }

    /// The members BACKCORD holds of `servers` (the window's server ids),
    /// each once, as a scan takes them, and the servers' names. It reads
    /// the cache alone.
    #[cfg(feature = "discord")]
    pub fn mutual_members(
        &self,
        servers: &[String],
    ) -> (Vec<crate::mutual_scanner::Member>, Vec<String>) {
        use crate::mutual_scanner::Member;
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
                        .filter(|nick| !backcord_discord::ready::blank_name(nick))
                        .or_else(|| names.user_name(&user))
                        .or_else(|| names.username(&user))
                        .unwrap_or(&user)
                        .to_owned();
                    Member {
                        guild: guild.to_owned(),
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
        let scanned = guilds
            .iter()
            .filter_map(|guild| named.get(guild))
            .map(|name| (*name).to_owned())
            .collect();
        (members, scanned)
    }

    /// Backy Scanner's Export and analyse: the members BACKCORD holds of
    /// `server` (the window's id) as Member Export lists a member list's,
    /// its Discord id and its name; none for a server it doesn't know.
    #[cfg(feature = "discord")]
    pub fn mutual_export(&self, server: &str) -> Option<(String, String, Vec<ChatMember>)> {
        let guild = discord::parse_server(server)?.to_owned();
        let (members, names) = self.mutual_members(&[server.to_owned()]);
        let place = names.into_iter().next()?;
        let members = members
            .into_iter()
            .map(|member| ChatMember {
                bot: member.bot,
                id: member.id,
                name: member.name,
                username: None,
                role: crate::chat::Role::Member,
                avatar: member.avatar,
                decoration: None,
                nameplate: None,
                style: None,
                group: None,
                presence: None,
                color: None,
                activity: None,
                activities: Default::default(),
                roles: Default::default(),
                timed_out_until: None,
                tag: None,
                group_icon: None,
                role_icon: None,
                boosting_since: None,
            })
            .collect();
        Some((guild, place, members))
    }

    /// Backy Scanner reads in a Member Export file (`text`, its JSON):
    /// its members and what their profiles said, as
    /// [`crate::mutual_scanner::import`] does, and the matches among them
    /// as [`crate::mutual_scanner::scan`] picks them. It asks Discord for
    /// nothing.
    #[cfg(feature = "discord")]
    pub fn mutual_import(
        &self,
        text: &str,
        options: crate::mutual_scanner::Options,
    ) -> Result<
        (
            crate::mutual_scanner::Imported,
            Vec<crate::mutual_scanner::Match>,
        ),
        String,
    > {
        use crate::mutual_scanner;
        let (servers, friends) = match self.discord.as_ref() {
            Some(snapshot) => (
                snapshot
                    .servers
                    .iter()
                    .map(|marked| (marked.server.id.clone(), marked.server.name.clone()))
                    .collect(),
                snapshot.friends.iter().cloned().collect(),
            ),
            None => Default::default(),
        };
        let imported = mutual_scanner::import(text, &servers, &friends)?;
        let found = mutual_scanner::with_learned(|learned| {
            mutual_scanner::scan(imported.members.clone(), learned, options)
        });
        Ok((imported, found))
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
        assert_eq!(found[0].guild, "10", "the server their profile opens for");
    }

    #[test]
    fn the_lab_s_picker_offers_people_known_friends_first() {
        // Alice, "1", is this account; Dave, "4", her friend.
        let app = member_server(&["30"]);
        let ids = |query: &str, skip: &[String]| -> Vec<String> {
            app.known_people(query, skip, 8)
                .into_iter()
                .map(|known| known.id)
                .collect()
        };
        assert_eq!(ids("", &[]), ["4"], "friends and DMs alone");
        assert_eq!(ids("ca", &[]), ["3"], "Cara, from the cache");
        assert_eq!(ids("al", &[]), Vec::<String>::new(), "not this account");
        assert_eq!(ids("dave", &["4".to_owned()]), Vec::<String>::new());
        assert_eq!(ids("99", &[]), ["99"], "by id");
        // Stopping once it has enough offers the first of them all.
        for query in ["", "d", "ca", "a", "4"] {
            let all = app.known_people(query, &[], usize::MAX);
            for most in 0..=all.len() {
                let some = app.known_people(query, &[], most);
                assert_eq!(some, all[..most], "{query:?}, {most}");
            }
        }
        let dave = &app.known_people("d", &[], 8)[0];
        assert_eq!(
            (dave.name.as_str(), dave.from),
            ("Dave", crate::presence_lab::KnownFrom::Friend)
        );
    }

    #[test]
    fn load_profile_opens_and_fetches_that_one_profile() {
        let mut app = member_server(&["30"]);
        let effects = app.dispatch(Action::ShowScannedProfile {
            guild: Some("10".into()),
            user: "3".into(),
        });
        let fetches: Vec<&Effect> = effects
            .iter()
            .filter(|effect| {
                matches!(
                    effect,
                    Effect::Backend(Command::Discord(DiscordCommand::Profile { .. }))
                )
            })
            .collect();
        assert_eq!(fetches.len(), 1, "one request");
        assert!(matches!(
            fetches[0],
            Effect::Backend(Command::Discord(DiscordCommand::Profile { room, user, .. }))
                if room == "discord:10:0" && user == "3"
        ));
        let view = app.state.profile.as_ref().expect("the profile opens");
        assert_eq!((view.profile.name.as_str(), view.large), ("Cara", true));
        assert!(
            app.dispatch(Action::ShowScannedProfile {
                guild: None,
                user: "../3".into(),
            })
            .is_empty()
        );
    }
}
