//! Two lists over Roles that change nothing: the roles that can do a lot,
//! with what each lets its holders do in words, and the roles nobody uses,
//! with what makes it look so. Worked out from what's here already, Roles'
//! page and the channels' permissions: Discord is asked nothing.

use super::*;
use crate::chat::{RoleDetail, RoleManager};

/// Which of the two is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoleReport {
    /// Roles with a lot of power.
    Powerful,
    /// Roles nobody uses.
    Unused,
}

/// Why a role is listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoleWhy {
    /// What it lets whoever holds it do, in words.
    Can(&'static str),
    /// Powers it has only in some channels: their names, and each power's
    /// permission by its bit's number.
    Channels(Vec<String>, Vec<u32>),
    /// @everyone's: every member has it.
    Everyone,
    /// A bot's own.
    Bot,
    /// Nobody holds it and no channel names it.
    Unheld,
    /// Nobody holds it, but these channels' permissions name it.
    UnheldIn(Vec<String>),
    /// It's held, but gives nothing everyone hasn't.
    GivesNothing,
}

/// A role listed, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleFinding {
    pub id: String,
    pub name: String,
    pub members: u64,
    pub why: Vec<RoleWhy>,
}

/// What a list came to: its parts, each under its heading, and how many
/// roles it leaves out because Discord or an app gives them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoleFindings {
    pub parts: Vec<(&'static str, Vec<RoleFinding>)>,
    pub managed: usize,
}

const ADMINISTRATOR: u32 = 3;

/// A list worked out and what it was worked out from, for a view to keep
/// while it's open: made again only once one of those changed.
#[derive(Clone, Debug, Default)]
pub struct KeptReport(Option<Reported>);

#[derive(Clone, Debug)]
struct Reported {
    report: RoleReport,
    roles: Vec<RoleDetail>,
    /// The server its channels were read from, which another takes the place
    /// of with any change.
    #[cfg(feature = "discord")]
    server: std::sync::Weak<backcord_discord::ready::Server>,
    found: Arc<RoleFindings>,
}

/// The permissions that change the server itself, by their bit's number, and
/// what each lets its holders do.
const SERVER_POWERS: [(u32, &str); 4] = [
    (
        5,
        "Can change the server's settings, invites and AutoMod rules, and add bots.",
    ),
    (
        28,
        "Can make roles, and give or take any role under their own highest one.",
    ),
    (4, "Can delete channels, with everything written in them."),
    (
        29,
        "Can make webhooks, which post under any name and keep working after they leave.",
    ),
];

/// Those over other people and what they write.
const PEOPLE_POWERS: [(u32, &str); 6] = [
    (2, "Can ban people and delete what they wrote."),
    (1, "Can kick people out."),
    (40, "Can time people out, so they can't write or speak."),
    (13, "Can delete anyone's messages."),
    (
        34,
        "Can delete threads and posts, and read private threads.",
    ),
    (17, "Can notify the whole server at once with @everyone."),
];

/// Whether the permission with this bit's number is among `permissions`.
fn has(permissions: u64, bit: u32) -> bool {
    permissions & (1 << bit) != 0
}

/// Every power's bit, the strongest first.
fn powers() -> impl Iterator<Item = u32> {
    std::iter::once(ADMINISTRATOR)
        .chain(SERVER_POWERS.iter().map(|(bit, _)| *bit))
        .chain(PEOPLE_POWERS.iter().map(|(bit, _)| *bit))
}

/// A channel's or category's name, and what its permissions allow and deny a
/// role, by the role's id.
type Named = (String, Vec<(String, u64, u64)>);

/// The roles with a lot of power among `roles`, highest first, the most
/// powerful parts first.
fn powerful(roles: &[RoleDetail], channels: &[Named]) -> RoleFindings {
    let everyone = roles.last().map(|role| role.id.as_str());
    let (mut all, mut server, mut people) = (Vec::new(), Vec::new(), Vec::new());
    for role in roles {
        let admin = has(role.permissions, ADMINISTRATOR);
        let mut why = Vec::new();
        let mut serious = false;
        if admin {
            why.push(RoleWhy::Can(
                "Can do everything, and no channel's permissions stop it.",
            ));
        } else {
            for (bit, words) in SERVER_POWERS {
                if has(role.permissions, bit) {
                    serious = true;
                    why.push(RoleWhy::Can(words));
                }
            }
            for (bit, words) in PEOPLE_POWERS {
                if has(role.permissions, bit) {
                    why.push(RoleWhy::Can(words));
                }
            }
            // What only some channels give it, on top.
            let mut names = Vec::new();
            let mut bits = 0;
            for (name, rights) in channels {
                let more = rights
                    .iter()
                    .filter(|(id, ..)| *id == role.id)
                    .fold(0, |more, (_, allow, _)| more | allow)
                    & !role.permissions;
                let more = powers()
                    .filter(|bit| has(more, *bit))
                    .fold(0u64, |held, bit| held | 1 << bit);
                if more != 0 {
                    names.push(name.clone());
                    bits |= more;
                }
            }
            if !names.is_empty() {
                let bits = powers().filter(|bit| has(bits, *bit)).collect();
                why.push(RoleWhy::Channels(names, bits));
            }
        }
        if why.is_empty() {
            continue;
        }
        if Some(role.id.as_str()) == everyone {
            why.push(RoleWhy::Everyone);
        } else if role.managed == Some(RoleManager::Bot) {
            why.push(RoleWhy::Bot);
        }
        let part = if admin {
            &mut all
        } else if serious {
            &mut server
        } else {
            &mut people
        };
        part.push(finding(role, why));
    }
    parts([
        ("CAN DO EVERYTHING", all),
        ("CAN CHANGE THE SERVER", server),
        ("CAN ACT ON OTHER PEOPLE", people),
    ])
}

/// The roles nobody seems to use among `roles`, highest first.
fn unused(roles: &[RoleDetail], channels: &[Named]) -> RoleFindings {
    let Some((everyone, roles)) = roles.split_last() else {
        return RoleFindings::default();
    };
    let (mut unheld, mut kept, mut idle) = (Vec::new(), Vec::new(), Vec::new());
    let mut managed = 0;
    for role in roles {
        if role.managed.is_some() {
            managed += 1;
            continue;
        }
        let named: Vec<String> = channels
            .iter()
            .filter(|(_, rights)| rights.iter().any(|(id, ..)| *id == role.id))
            .map(|(name, _)| name.clone())
            .collect();
        if role.members == 0 {
            if named.is_empty() {
                unheld.push(finding(role, vec![RoleWhy::Unheld]));
            } else {
                kept.push(finding(role, vec![RoleWhy::UnheldIn(named)]));
            }
            continue;
        }
        let shows = role.color != 0
            || role.secondary_color.is_some()
            || role.hoist
            || role.mentionable
            || role.icon.is_some()
            || role.unicode_emoji.is_some();
        if !shows && named.is_empty() && role.permissions & !everyone.permissions == 0 {
            idle.push(finding(role, vec![RoleWhy::GivesNothing]));
        }
    }
    RoleFindings {
        managed,
        ..parts([
            ("NOBODY HOLDS THEM", unheld),
            ("NOBODY HOLDS THEM, BUT CHANNELS NAME THEM", kept),
            ("HELD, BUT THEY GIVE NOTHING", idle),
        ])
    }
}

fn finding(role: &RoleDetail, why: Vec<RoleWhy>) -> RoleFinding {
    RoleFinding {
        id: role.id.clone(),
        name: role.name.clone(),
        members: role.members,
        why,
    }
}

/// The parts with something in them.
fn parts<const N: usize>(parts: [(&'static str, Vec<RoleFinding>); N]) -> RoleFindings {
    RoleFindings {
        parts: parts
            .into_iter()
            .filter(|(_, roles)| !roles.is_empty())
            .collect(),
        managed: 0,
    }
}

impl Application {
    /// One of the lists over the open Roles, as Discord has the roles now;
    /// empty without Roles open.
    pub fn role_report(&self, report: RoleReport) -> RoleFindings {
        let Some(settings) = self.state.server_settings.as_ref() else {
            return RoleFindings::default();
        };
        let Some(Page::Roles(page)) = &settings.page else {
            return RoleFindings::default();
        };
        let channels = self.named_channels(&settings.server);
        match report {
            RoleReport::Powerful => powerful(&page.original.roles, &channels),
            RoleReport::Unused => unused(&page.original.roles, &channels),
        }
    }

    /// [`Self::role_report`], as `kept` has it while neither the roles nor the
    /// server changed since.
    pub fn role_report_kept(&self, report: RoleReport, kept: &mut KeptReport) -> Arc<RoleFindings> {
        let Some(settings) = &self.state.server_settings else {
            return Arc::default();
        };
        let Some(Page::Roles(page)) = &settings.page else {
            return Arc::default();
        };
        #[cfg(feature = "discord")]
        let server = self
            .discord_place(&settings.server)
            .map(|(server, ..)| Arc::downgrade(&server.server))
            .unwrap_or_default();
        let known = kept
            .0
            .as_ref()
            .filter(|known| known.report == report && known.roles == page.original.roles);
        #[cfg(feature = "discord")]
        let known = known.filter(|known| known.server.ptr_eq(&server));
        if let Some(known) = known {
            return known.found.clone();
        }
        let found = Arc::new(self.role_report(report));
        kept.0 = Some(Reported {
            report,
            roles: page.original.roles.clone(),
            #[cfg(feature = "discord")]
            server,
            found: found.clone(),
        });
        found
    }

    #[cfg(not(feature = "discord"))]
    fn named_channels(&self, _: &str) -> Vec<Named> {
        vec![]
    }

    /// The server's categories and channels, each with its roles' overwrites.
    #[cfg(feature = "discord")]
    fn named_channels(&self, server: &str) -> Vec<Named> {
        use backcord_discord::ready::Overwrite;

        let Some((listed, _, _)) = self.discord_place(server) else {
            return vec![];
        };
        let server = listed.server.real();
        let rights = |overwrites: &[Overwrite]| -> Vec<(String, u64, u64)> {
            overwrites
                .iter()
                .filter(|known| !known.member)
                .map(|known| (known.id.clone(), known.allow, known.deny))
                .collect()
        };
        let mut categories: Vec<_> = server.categories.iter().collect();
        categories.sort_by_key(|(id, category)| (category.position, id.as_str()));
        let categories = categories
            .into_iter()
            .map(|(_, category)| (category.name.clone(), rights(&category.overwrites)));
        let text = server
            .text_channels
            .iter()
            .map(|channel| (format!("#{}", channel.name), rights(&channel.overwrites)));
        let voice = server
            .voice_channels
            .iter()
            .map(|channel| (channel.name.clone(), rights(&channel.overwrites)));
        categories
            .chain(text)
            .chain(voice)
            .filter(|(_, rights)| !rights.is_empty())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn role(id: &str, members: u64, permissions: u64) -> RoleDetail {
        RoleDetail {
            id: id.into(),
            name: format!("Role {id}"),
            members,
            permissions,
            ..Default::default()
        }
    }

    fn listed(found: &RoleFindings) -> Vec<(&'static str, Vec<&str>)> {
        found
            .parts
            .iter()
            .map(|(heading, roles)| {
                let ids = roles.iter().map(|role| role.id.as_str()).collect();
                (*heading, ids)
            })
            .collect()
    }

    #[test]
    fn powerful_roles_are_told_apart_by_what_they_can_do() {
        let mut bot = role("4", 1, 1 << 5 | 1 << 13);
        bot.managed = Some(RoleManager::Bot);
        let roles = [
            role("5", 2, 1 << 3 | 1 << 2),
            bot,
            role("3", 9, 1 << 13),
            role("2", 9, 1 << 10),
            role("0", 0, 1 << 17),
        ];
        let channels = [(
            "#news".to_owned(),
            vec![("2".to_owned(), 1 << 13 | 1 << 11, 0)],
        )];
        let found = powerful(&roles, &channels);
        assert_eq!(
            listed(&found),
            [
                ("CAN DO EVERYTHING", vec!["5"]),
                ("CAN CHANGE THE SERVER", vec!["4"]),
                ("CAN ACT ON OTHER PEOPLE", vec!["3", "2", "0"]),
            ]
        );
        let whys = |part: usize, at: usize| &found.parts[part].1[at].why;
        assert_eq!(whys(0, 0).len(), 1, "everything says the rest too");
        assert!(whys(1, 0).contains(&RoleWhy::Bot));
        assert_eq!(
            *whys(2, 1),
            [RoleWhy::Channels(vec!["#news".into()], vec![13])],
            "sending messages is no power"
        );
        assert!(whys(2, 2).contains(&RoleWhy::Everyone));
        assert!(powerful(&[role("0", 0, 1 << 10)], &[]).parts.is_empty());
    }

    #[test]
    fn unused_roles_are_those_nobody_holds_or_that_give_nothing() {
        let mut bot = role("6", 0, 0);
        bot.managed = Some(RoleManager::Bot);
        let mut coloured = role("2", 3, 0);
        coloured.color = 0xff00;
        let roles = [
            bot,
            role("5", 0, 1 << 3),
            role("4", 0, 0),
            role("3", 3, 1 << 10),
            coloured,
            role("1", 3, 1 << 13),
            role("0", 0, 1 << 10),
        ];
        let channels = [("Staff".to_owned(), vec![("4".to_owned(), 0, 1 << 10)])];
        let found = unused(&roles, &channels);
        assert_eq!(
            listed(&found),
            [
                ("NOBODY HOLDS THEM", vec!["5"]),
                ("NOBODY HOLDS THEM, BUT CHANNELS NAME THEM", vec!["4"]),
                ("HELD, BUT THEY GIVE NOTHING", vec!["3"]),
            ]
        );
        assert_eq!(found.managed, 1);
        assert_eq!(unused(&[], &[]), RoleFindings::default());
    }
}
