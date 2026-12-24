//! Who someone is in a Discord server, as the window shows it by their
//! name: Show Me Your Name's other names, Show Roles in Chat's highest role
//! and Staff Tags' owner, administrator or moderator. Each is read from the
//! service's names and the server the latest snapshot shares, only when
//! the window asks: as a timeline's rows are made, or a card opens.

use super::*;

/// What Staff Tags marks someone as in a Discord server: its owner, an
/// administrator, or a moderator, who may delete others' messages, kick,
/// ban or time out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Staff {
    Owner,
    Admin,
    Moderator,
}

/// A message author's names and highest role, as far as BACKCORD knows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuthorFacts {
    /// Their Discord username, such as `ann`.
    pub username: Option<String>,
    /// Their display name outside any server.
    pub display: Option<String>,
    /// Their nickname in the server, when they set one that shows.
    pub nick: Option<String>,
    /// Their highest role in the server, by name, and its colour when it
    /// has one.
    pub role: Option<(String, Option<u32>)>,
}

impl Application {
    /// What Staff Tags marks `user` (a Discord user id) as in the Discord
    /// server a place names; none outside one, or for a member whose roles
    /// give neither.
    pub fn staff(&self, place: &str, user: &str) -> Option<Staff> {
        #[cfg(feature = "discord")]
        if let Some((server, _, _)) = self.discord_place(place) {
            use backcord_discord::ready::permission::{
                ADMINISTRATOR, BAN_MEMBERS, KICK_MEMBERS, MANAGE_MESSAGES, MODERATE_MEMBERS,
            };
            if server.owner_id.as_deref() == Some(user) {
                return Some(Staff::Owner);
            }
            let roles = self.member_roles(place, user);
            // What their roles give them, @everyone's included.
            let mut held = server.roles.get(&server.id).copied().unwrap_or_default();
            for role in roles.iter() {
                held |= server.roles.get(role).copied().unwrap_or_default();
            }
            return if held & ADMINISTRATOR != 0 {
                Some(Staff::Admin)
            } else if held & (MANAGE_MESSAGES | KICK_MEMBERS | BAN_MEMBERS | MODERATE_MEMBERS) != 0
            {
                Some(Staff::Moderator)
            } else {
                None
            };
        }
        let _ = (place, user);
        None
    }

    /// `user`'s names (a Discord user id), and their highest role in the
    /// Discord server a place names; nothing known outside Discord.
    pub fn author_facts(&self, place: &str, user: &str) -> AuthorFacts {
        #[cfg(feature = "discord")]
        if let Some(snapshot) = self.discord.as_ref() {
            let guild = discord::parse_room(place).map_or("", |(guild, _)| guild);
            let mut facts = {
                let names = snapshot.names.read();
                AuthorFacts {
                    username: names.username(user).map(str::to_owned),
                    display: names.user_name(user).map(str::to_owned),
                    nick: names
                        .nickname(guild, user)
                        .filter(|nick| !backcord_discord::ready::blank_name(nick))
                        .map(str::to_owned),
                    role: None,
                }
            };
            // The names' lock is let go: the roles read it again.
            if let Some((server, _, _)) = self.discord_place(place) {
                let roles = self.member_roles(place, user);
                facts.role = roles
                    .iter()
                    .filter(|role| **role != server.id)
                    .filter_map(|role| Some((role, server.role_names.get(role)?)))
                    .max_by_key(|(role, _)| {
                        (
                            server
                                .role_positions
                                .get(*role)
                                .copied()
                                .unwrap_or_default(),
                            std::cmp::Reverse((*role).clone()),
                        )
                    })
                    .map(|(role, name)| {
                        (
                            name.clone(),
                            server.role_colors.get(role).map(|(_, color)| *color),
                        )
                    });
            }
            return facts;
        }
        let _ = (place, user);
        AuthorFacts::default()
    }
}

#[cfg(all(test, feature = "discord"))]
mod tests {
    use super::*;

    const GENERAL: &str = "discord:10:11";

    #[test]
    fn staff_is_the_owner_an_administrator_or_who_may_moderate() {
        let app = member_server(&["30"]);
        assert_eq!(app.staff(GENERAL, "99"), Some(Staff::Owner), "Owen");
        assert_eq!(app.staff(GENERAL, "6"), Some(Staff::Admin), "Gus, a Warden");
        assert_eq!(
            app.staff(GENERAL, "1"),
            Some(Staff::Moderator),
            "Alice, Staff"
        );
        assert_eq!(app.staff(GENERAL, "4"), None, "Dave, Crew");
        assert_eq!(app.staff(GENERAL, "3"), None, "Cara: Leads may do nothing");
        assert_eq!(app.staff("discord:@me:5", "99"), None, "outside a server");
    }

    #[test]
    fn an_authors_facts_are_their_names_and_highest_role() {
        let app = member_server(&["30"]);
        let alice = app.author_facts(GENERAL, "1");
        assert_eq!(alice.username.as_deref(), Some("alice"));
        assert_eq!(alice.display.as_deref(), Some("Alice"));
        assert_eq!(alice.nick.as_deref(), Some("Al"));
        assert_eq!(alice.role, Some(("Staff".into(), None)));
        let dave = app.author_facts(GENERAL, "4");
        assert_eq!(dave.nick, None);
        assert_eq!(
            dave.role,
            Some(("Crew".into(), Some(0x3498db))),
            "in its colour"
        );
        assert_eq!(app.author_facts(GENERAL, "99").role, None, "no role");
        let outside = app.author_facts("discord:@me:5", "1");
        assert_eq!((outside.nick, outside.role), (None, None));
        assert_eq!(outside.username.as_deref(), Some("alice"));
    }
}
