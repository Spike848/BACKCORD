//! Who loses what: what a change to a role, or to the roles of some members,
//! takes from its holders and gives them, worked out before it's made with
//! the same [`Server::explain`] Permissions Viewer asks.

use std::sync::Arc;

use crate::ready::{Grant, Server, permission};

/// The most holders of a role Discord lists.
pub const HOLDERS_LISTED: usize = 100;

/// A change to look at before it's made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoleCheckAsk {
    /// A role, by id, with these permissions.
    Permissions { role: String, permissions: u64 },
    /// A role deleted.
    Delete(String),
    /// Roles given to these members and taken from them.
    Members {
        members: Vec<String>,
        add: Vec<String>,
        remove: Vec<String>,
    },
}

/// Someone the change touches: their roles before it and after.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holder {
    pub id: String,
    pub name: String,
    pub before: Vec<String>,
    pub after: Vec<String>,
}

/// What becomes of one permission.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changed {
    /// Its bit's number.
    pub bit: u32,
    /// Whether the change itself gives it or takes it away; none for one
    /// that only comes or goes with Administrator.
    pub given: Option<bool>,
    /// Who loses it and who gains it, by name.
    pub lose: Vec<String>,
    pub gain: Vec<String>,
    /// Who keeps it though it's taken away, by name, and the role it still
    /// comes from, by its name: none for the server's owner.
    pub keep: Vec<(String, Option<String>)>,
}

/// What a change would do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoleCheck {
    pub permissions: Vec<Changed>,
    /// The channels, by name, that stop showing and that start: to those
    /// with only the role, or to any of the members changed.
    pub hidden: Vec<String>,
    pub shown: Vec<String>,
    /// How many people were looked at.
    pub checked: usize,
    /// Why Discord didn't say who holds the role.
    pub failed: Option<String>,
}

/// The permissions `roles` give by themselves.
fn given(server: &Server, roles: &[String]) -> u64 {
    roles
        .iter()
        .filter_map(|role| server.roles.get(role))
        .fold(0, |all, bits| all | bits)
}

/// A role's name; @everyone's is the server's id.
fn role_name(server: &Server, role: &str) -> String {
    if role == server.id {
        return "@everyone".to_owned();
    }
    let name = server.role_names.get(role).cloned();
    name.unwrap_or_else(|| role.to_owned())
}

impl RoleCheckAsk {
    /// The role it's about, for one role's change.
    pub fn role(&self) -> Option<&str> {
        match self {
            Self::Permissions { role, .. } | Self::Delete(role) => Some(role),
            Self::Members { .. } => None,
        }
    }

    /// The roles someone with `before` has once it's made.
    pub fn after(&self, before: &[String]) -> Vec<String> {
        let mut after = before.to_vec();
        match self {
            Self::Permissions { .. } => {}
            Self::Delete(role) => after.retain(|held| held != role),
            Self::Members { add, remove, .. } => {
                after.retain(|held| !remove.contains(held));
                for role in add {
                    if !after.contains(role) {
                        after.push(role.clone());
                    }
                }
            }
        }
        after
    }

    /// The server once it's made.
    fn made(&self, server: &Server) -> Server {
        let mut after = server.clone();
        match self {
            Self::Permissions { role, permissions } => {
                Arc::make_mut(&mut after.roles).insert(role.clone(), *permissions);
            }
            Self::Delete(role) => {
                Arc::make_mut(&mut after.roles).remove(role);
            }
            Self::Members { .. } => {}
        }
        after
    }

    /// The permissions it takes away by itself, and those it gives.
    fn bits(&self, server: &Server) -> (u64, u64) {
        match self {
            Self::Permissions { role, permissions } => {
                let was = server.roles.get(role).copied().unwrap_or_default();
                (was & !permissions, permissions & !was)
            }
            Self::Delete(role) => (given(server, std::slice::from_ref(role)), 0),
            Self::Members { add, remove, .. } => (given(server, remove), given(server, add)),
        }
    }
}

/// What `ask` would do in `server` to `holders`, looking at the permissions
/// `bits`, by number, in their order.
pub fn check(server: &Server, ask: &RoleCheckAsk, holders: &[Holder], bits: &[u32]) -> RoleCheck {
    let made = ask.made(server);
    let (taken, gives) = ask.bits(server);
    let mut found = RoleCheck {
        checked: holders.len(),
        ..RoleCheck::default()
    };
    for &number in bits {
        let bit = 1u64 << number;
        let mut changed = Changed {
            bit: number,
            given: match (taken & bit != 0, gives & bit != 0) {
                (true, false) => Some(false),
                (false, true) => Some(true),
                _ => None,
            },
            ..Changed::default()
        };
        for holder in holders {
            let was = server.explain(bit, None, &holder.id, &holder.before, false);
            let now = made.explain(bit, None, &holder.id, &holder.after, false);
            match (was.held, now.held) {
                (true, false) => changed.lose.push(holder.name.clone()),
                (false, true) => changed.gain.push(holder.name.clone()),
                (true, true) if changed.given == Some(false) => {
                    let from = match now.grant {
                        Grant::Administrator(role) | Grant::Role(role) => {
                            Some(role_name(&made, &role))
                        }
                        _ => None,
                    };
                    changed.keep.push((holder.name.clone(), from));
                }
                _ => {}
            }
        }
        if changed.given.is_some() || !changed.lose.is_empty() || !changed.gain.is_empty() {
            found.permissions.push(changed);
        }
    }

    // Who the channels are looked at for: someone with only the role, or
    // each of the members changed.
    let alone;
    let eyes = match ask.role() {
        Some(role) => {
            let before = if role == server.id {
                vec![]
            } else {
                vec![role.to_owned()]
            };
            alone = [Holder {
                id: String::new(),
                name: String::new(),
                after: ask.after(&before),
                before,
            }];
            alone.as_slice()
        }
        None => holders,
    };
    for channel in server.text_channels.iter().chain(&server.voice_channels) {
        let overwrites = Some(channel.overwrites.as_slice());
        let sees = |server: &Server, user: &str, roles: &[String]| {
            server
                .explain(permission::VIEW_CHANNEL, overwrites, user, roles, false)
                .held
        };
        let (mut hides, mut shows) = (false, false);
        for eye in eyes {
            match (
                sees(server, &eye.id, &eye.before),
                sees(&made, &eye.id, &eye.after),
            ) {
                (true, false) => hides = true,
                (false, true) => shows = true,
                _ => {}
            }
        }
        if hides {
            found.hidden.push(channel.name.clone());
        }
        if shows {
            found.shown.push(channel.name.clone());
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::ready;

    const KICK: u32 = 1;
    const ADMIN: u32 = 3;
    const VIEW: u32 = 10;
    const SEND: u32 = 11;
    const BITS: [u32; 4] = [VIEW, KICK, ADMIN, SEND];

    /// @everyone writes; Mods (20) kick and see #staff; Helpers (30) kick;
    /// Heads (40) are administrators. 99 owns it.
    fn server() -> Server {
        let bits = |bits: u64| bits.to_string();
        ready::server(&json!({
            "id": "10", "owner_id": "99",
            "properties": {"name": "Test"},
            "roles": [
                {"id": "10", "name": "@everyone", "position": 0,
                 "permissions": bits(1 << VIEW | 1 << SEND)},
                {"id": "20", "name": "Mods", "position": 2, "permissions": bits(1 << KICK)},
                {"id": "30", "name": "Helpers", "position": 1, "permissions": bits(1 << KICK)},
                {"id": "40", "name": "Heads", "position": 3, "permissions": bits(1 << ADMIN)},
            ],
            "channels": [
                {"id": "11", "type": 0, "name": "general", "position": 0},
                {"id": "12", "type": 0, "name": "staff", "position": 1, "permission_overwrites": [
                    {"id": "10", "type": 0, "allow": "0", "deny": bits(1 << VIEW)},
                    {"id": "20", "type": 0, "allow": bits(1 << VIEW), "deny": "0"},
                ]},
            ],
        }))
        .expect("a server")
    }

    fn holders(ask: &RoleCheckAsk, people: &[(&str, &[&str])]) -> Vec<Holder> {
        people
            .iter()
            .map(|(id, roles)| {
                let before: Vec<String> = roles.iter().map(|role| (*role).to_owned()).collect();
                Holder {
                    id: (*id).to_owned(),
                    name: format!("P{id}"),
                    after: ask.after(&before),
                    before,
                }
            })
            .collect()
    }

    #[test]
    fn a_permission_turned_off_names_who_loses_it_and_who_keeps_it() {
        let ask = RoleCheckAsk::Permissions {
            role: "20".into(),
            permissions: 0,
        };
        let people = holders(
            &ask,
            &[
                ("1", &["20"]),
                ("2", &["20", "30"]),
                ("3", &["20", "40"]),
                ("99", &["20"]),
            ],
        );
        let found = check(&server(), &ask, &people, &BITS);
        assert_eq!(found.checked, 4);
        assert_eq!(found.permissions.len(), 1);
        let kick = &found.permissions[0];
        assert_eq!((kick.bit, kick.given), (KICK, Some(false)));
        assert_eq!(kick.lose, ["P1"]);
        let kept = |name: &str, role: Option<&str>| (name.to_owned(), role.map(str::to_owned));
        assert_eq!(
            kick.keep,
            [
                kept("P2", Some("Helpers")),
                kept("P3", Some("Heads")),
                kept("P99", None)
            ]
        );
        assert!(found.hidden.is_empty() && found.shown.is_empty());
    }

    #[test]
    fn a_role_deleted_takes_its_channels_with_it() {
        let ask = RoleCheckAsk::Delete("20".into());
        let people = holders(&ask, &[("1", &["20"])]);
        let found = check(&server(), &ask, &people, &BITS);
        assert_eq!(found.hidden, ["staff"]);
        assert!(found.shown.is_empty());
        assert_eq!(found.permissions[0].lose, ["P1"]);
    }

    #[test]
    fn administrator_brings_everything_with_it() {
        let ask = RoleCheckAsk::Permissions {
            role: "30".into(),
            permissions: 1 << ADMIN | 1 << KICK,
        };
        let people = holders(&ask, &[("1", &["30"])]);
        let found = check(&server(), &ask, &people, &BITS);
        assert_eq!(found.shown, ["staff"]);
        let admin = &found.permissions[0];
        assert_eq!((admin.bit, admin.given), (ADMIN, Some(true)));
        assert_eq!(admin.gain, ["P1"]);
        assert_eq!(found.permissions.len(), 1, "they kicked and wrote already");
        // And takes it away again, but for what @everyone gives.
        let ask = RoleCheckAsk::Permissions {
            role: "40".into(),
            permissions: 0,
        };
        let people = holders(&ask, &[("1", &["40"])]);
        let found = check(&server(), &ask, &people, &BITS);
        let lost: Vec<(u32, Option<bool>)> = found
            .permissions
            .iter()
            .map(|changed| (changed.bit, changed.given))
            .collect();
        assert_eq!(lost, [(KICK, None), (ADMIN, Some(false))]);
        assert_eq!(found.hidden, ["staff"]);
    }

    #[test]
    fn everyone_has_only_the_role_itself_to_go_by() {
        let ask = RoleCheckAsk::Permissions {
            role: "10".into(),
            permissions: 0,
        };
        let found = check(&server(), &ask, &[], &BITS);
        let changed: Vec<u32> = found.permissions.iter().map(|one| one.bit).collect();
        assert_eq!(changed, [VIEW, SEND]);
        assert_eq!(found.hidden, ["general"], "#staff was hidden already");
        assert_eq!(found.checked, 0);
    }

    #[test]
    fn members_change_by_the_roles_given_and_taken() {
        let ask = RoleCheckAsk::Members {
            members: vec!["1".into(), "2".into()],
            add: vec!["30".into()],
            remove: vec!["20".into()],
        };
        let people = holders(&ask, &[("1", &["20"]), ("2", &[])]);
        assert_eq!(people[0].after, ["30"]);
        let found = check(&server(), &ask, &people, &BITS);
        let kick = &found.permissions[0];
        assert_eq!(kick.given, None, "one role takes it, the other gives it");
        assert_eq!(
            (kick.gain.as_slice(), kick.lose.len()),
            (&["P2".to_owned()][..], 0)
        );
        assert_eq!(found.hidden, ["staff"]);
    }
}
