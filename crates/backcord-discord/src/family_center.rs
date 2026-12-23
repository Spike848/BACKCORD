//! Family Center, Discord's link between a parent's account and their
//! teen's: the links with their state, and what the teen did in the last 7
//! days (`GET /family-center/@me`), the code a teen shows a parent (`GET
//! /family-center/@me/link-code`), a parent's request with it (`POST
//! /users/@me/linked-users`), and a link accepted, declined or removed
//! (`PATCH` and `DELETE` there). See
//! <https://docs.discord.food/resources/family-center>. Nothing here says
//! what anyone wrote: Discord doesn't share it.

use serde_json::{Value, json};

/// The address a teen's QR code carries, before their id and the code.
const LINK_PATH: &str = "/feature/family-center/my-family/";
/// How many accounts a parent may be linked to.
pub const MOST_TEENS: usize = 8;

/// Someone, a server or a group DM, as Family Center names them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    /// Empty when Discord didn't name it, as for a group DM.
    pub name: String,
    /// The address of its picture.
    pub picture: Option<String>,
}

/// How a link stands, by its `link_status`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Pending,
    Connected,
    Disconnected,
    Declined,
    Expired,
}

impl State {
    fn read(status: &Value) -> Option<Self> {
        Some(match status.as_u64()? {
            1 => State::Pending,
            2 => State::Connected,
            3 => State::Disconnected,
            4 => State::Declined,
            5 => State::Expired,
            _ => return None,
        })
    }
}

/// A link between this account and another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// Who is at its other end.
    pub other: Entry,
    /// This account asked for it: it's the parent's.
    pub parent: bool,
    pub state: State,
    /// When it came to stand so, in Unix milliseconds.
    pub since: Option<u64>,
}

/// What an activity is listed under, by its `display_type`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    FriendsAdded,
    PeopleMessaged,
    PeopleCalled,
    ServersJoined,
    ServersActive,
    VoiceMinutes,
    Purchases,
    Gifts,
}

impl Kind {
    /// In the order the page shows them.
    pub const ALL: [Kind; 8] = [
        Kind::FriendsAdded,
        Kind::PeopleMessaged,
        Kind::PeopleCalled,
        Kind::ServersJoined,
        Kind::ServersActive,
        Kind::VoiceMinutes,
        Kind::Purchases,
        Kind::Gifts,
    ];

    fn number(self) -> u64 {
        match self {
            Kind::FriendsAdded => 1,
            Kind::ServersJoined => 2,
            Kind::PeopleMessaged => 3,
            Kind::ServersActive => 4,
            Kind::PeopleCalled => 5,
            Kind::VoiceMinutes => 6,
            Kind::Purchases => 7,
            Kind::Gifts => 8,
        }
    }

    /// Whether it has a list, not only a number.
    pub fn listed(self) -> bool {
        !matches!(self, Kind::VoiceMinutes | Kind::Purchases | Kind::Gifts)
    }
}

/// One kind of a week's activity: how many, and those Discord listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tally {
    pub kind: Kind,
    pub total: u64,
    pub entries: Vec<Entry>,
}

/// What a teen did in the last 7 days.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Week {
    /// Whose it is, by user id.
    pub teen: Option<String>,
    /// When the 7 days start, in Unix milliseconds.
    pub since: Option<u64>,
    /// In [`Kind::ALL`]'s order; those that are only a number are there
    /// when Discord gave one.
    pub tallies: Vec<Tally>,
}

/// Family Center as `GET /family-center/@me` has it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Overview {
    pub links: Vec<Link>,
    /// None while nobody's activity is shared.
    pub week: Option<Week>,
}

fn text(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn user(found: &Value) -> Option<Entry> {
    let id = text(&found["id"])?;
    Some(Entry {
        name: crate::ready::display_name(found)
            .unwrap_or_default()
            .to_owned(),
        picture: Some(crate::ready::avatar(&id, found["avatar"].as_str())),
        id,
    })
}

fn guild(found: &Value) -> Option<Entry> {
    let id = text(&found["id"])?;
    Some(Entry {
        name: text(&found["name"]).unwrap_or_default(),
        picture: found["icon"]
            .as_str()
            .map(|hash| crate::ready::server_icon(&id, hash)),
        id,
    })
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

/// The one of `known` called `id`, or it without a name.
fn named(known: &[Entry], id: String) -> Entry {
    known
        .iter()
        .find(|entry| entry.id == id)
        .cloned()
        .unwrap_or(Entry {
            id,
            name: String::new(),
            picture: None,
        })
}

/// The overview in `GET /family-center/@me`'s answer.
pub fn overview(answer: &Value) -> Overview {
    let log = &answer["teen_audit_log"];
    let people: Vec<Entry> = list(&answer["users"])
        .chain(list(&log["users"]))
        .filter_map(user)
        .collect();
    let links = list(&answer["linked_users"])
        .filter_map(|found| {
            let parent = found["link_type"].as_u64()? == 2;
            // For a teen's own link both ids may be the parent's.
            let ends = if parent {
                ["user_id", "requestor_id"]
            } else {
                ["requestor_id", "user_id"]
            };
            let id = ends.into_iter().find_map(|end| text(&found[end]))?;
            Some(Link {
                other: named(&people, id),
                parent,
                state: State::read(&found["link_status"])?,
                since: ["updated_at", "created_at"]
                    .into_iter()
                    .find_map(|at| crate::message::iso_ms(found[at].as_str()?)),
            })
        })
        .collect();
    Overview {
        links,
        week: week(log, &people),
    }
}

fn week(log: &Value, people: &[Entry]) -> Option<Week> {
    let teen = text(&log["teen_user_id"]);
    let actions = log["actions"].as_array()?;
    if teen.is_none() && actions.is_empty() {
        return None;
    }
    let servers: Vec<Entry> = list(&log["guilds"]).filter_map(guild).collect();
    let tallies = Kind::ALL
        .into_iter()
        .filter_map(|kind| {
            let known = match kind {
                Kind::ServersJoined | Kind::ServersActive => servers.as_slice(),
                _ => people,
            };
            let mut entries: Vec<Entry> = Vec::new();
            for action in actions
                .iter()
                .filter(|_| kind.listed())
                .filter(|action| action["display_type"].as_u64() == Some(kind.number()))
            {
                if let Some(id) = text(&action["entity_id"])
                    && !entries.iter().any(|entry| entry.id == id)
                {
                    entries.push(named(known, id));
                }
            }
            // The docs call these keys action types, but their example has
            // them agree with the display types. Never less than the list.
            let total = log["totals"][kind.number().to_string()].as_u64();
            if !kind.listed() && total.is_none() {
                return None;
            }
            Some(Tally {
                kind,
                total: total.unwrap_or(0).max(entries.len() as u64),
                entries,
            })
        })
        .collect();
    Some(Week {
        teen,
        since: text(&log["range_start_id"]).map(|id| crate::message::snowflake_ms(&id)),
        tallies,
    })
}

/// A change to a link, each asked about before it's sent.
#[derive(Clone, PartialEq, Eq)]
pub enum Change {
    /// A parent asks a teen, with the code their device showed.
    Request {
        teen: String,
        code: String,
    },
    /// Answers or ends the link with this account, by its id.
    Accept(String),
    Decline(String),
    Cancel(String),
    Unlink(String),
}

/// Never the code.
impl std::fmt::Debug for Change {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Change::Request { .. } => "Request",
            Change::Accept(_) => "Accept",
            Change::Decline(_) => "Decline",
            Change::Cancel(_) => "Cancel",
            Change::Unlink(_) => "Unlink",
        })
    }
}

impl Change {
    /// How `/users/@me/linked-users` is asked for it.
    pub(crate) fn asks(&self) -> (reqwest::Method, Value) {
        use reqwest::Method;
        let status = |status: u8, id: &str| {
            (
                Method::PATCH,
                json!({"link_status": status, "linked_user_id": id}),
            )
        };
        match self {
            Change::Request { teen, code } => {
                (Method::POST, json!({"recipient_id": teen, "code": code}))
            }
            Change::Accept(id) => status(2, id),
            Change::Unlink(id) => status(3, id),
            Change::Decline(id) => status(4, id),
            Change::Cancel(id) => (Method::DELETE, json!({"linked_user_id": id})),
        }
    }
}

/// The code a teen shows a parent, and when it stops working, in Unix
/// milliseconds.
#[derive(Clone, PartialEq, Eq)]
pub struct Code {
    pub code: String,
    pub expires: u64,
}

/// Never the code.
impl std::fmt::Debug for Code {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Code")
    }
}

/// The code in `GET /family-center/@me/link-code`'s answer.
pub fn code(answer: &Value) -> Option<Code> {
    Some(Code {
        code: text(&answer["link_code"]).filter(|code| plain(code))?,
        expires: answer["expires_at"].as_u64()?,
    })
}

/// Whether a code goes in an address as it is.
fn plain(code: &str) -> bool {
    !code.is_empty()
        && code
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.~=".contains(&byte))
}

/// The address the QR code of the teen `user` carries.
pub fn link_address(user: &str, code: &str) -> String {
    format!("https://discord.com{LINK_PATH}{user}/{code}")
}

/// The teen and the code of a QR code's address, if it's one of these.
pub fn read_link(address: &str) -> Option<(String, String)> {
    let rest = address.trim().strip_prefix("https://")?;
    let (host, _) = rest.split_once('/')?;
    if !["discord.com", "ptb.discord.com", "canary.discord.com"].contains(&host) {
        return None;
    }
    let rest = rest[host.len()..].strip_prefix(LINK_PATH)?;
    let rest = rest.split(['?', '#']).next()?.trim_end_matches('/');
    let (user, code) = rest.split_once('/')?;
    let known = !user.is_empty()
        && user.len() <= 20
        && user.bytes().all(|byte| byte.is_ascii_digit())
        && plain(code);
    known.then(|| (user.to_owned(), code.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_links_and_the_week() {
        let answer = json!({
            "linked_users": [
                {"link_type": 2, "link_status": 2, "requestor_id": "1", "user_id": "2",
                 "created_at": "2026-12-01T10:00:00+00:00", "updated_at": "2026-12-02T10:00:00+00:00"},
                {"link_type": 1, "link_status": 1, "requestor_id": "3", "user_id": "3",
                 "created_at": "2026-12-01T10:00:00+00:00"},
                {"link_type": 2, "link_status": 9, "requestor_id": "1", "user_id": "4"},
            ],
            "users": [{"id": "2", "username": "teen", "global_name": "Teen", "avatar": null}],
            "teen_audit_log": {
                "teen_user_id": "2", "range_start_id": "1328607677722394624",
                "actions": [
                    {"event_id": "1", "user_id": "2", "entity_id": "5", "display_type": 3},
                    {"event_id": "2", "user_id": "2", "entity_id": "5", "display_type": 3},
                    {"event_id": "3", "user_id": "2", "entity_id": "6", "display_type": 3},
                    {"event_id": "4", "user_id": "2", "entity_id": "7", "display_type": 2},
                ],
                "users": [{"id": "5", "username": "bob"}],
                "guilds": [{"id": "7", "name": "Chess", "icon": null}],
                "totals": {"2": 1, "3": 12, "6": 90},
            },
        });
        let read = overview(&answer);
        assert_eq!(read.links.len(), 2, "a state unknown here is left out");
        assert_eq!(read.links[0].other.name, "Teen");
        assert!(read.links[0].parent && read.links[0].state == State::Connected);
        assert_eq!(
            read.links[0].since,
            crate::message::iso_ms("2026-12-02T10:00:00+00:00")
        );
        assert_eq!(read.links[1].other.id, "3");
        assert!(!read.links[1].parent);
        let week = read.week.unwrap();
        let tally = |kind| week.tallies.iter().find(|tally| tally.kind == kind);
        let messaged = tally(Kind::PeopleMessaged).unwrap();
        assert_eq!((messaged.total, messaged.entries.len()), (12, 2));
        assert_eq!(messaged.entries[0].name, "bob");
        assert_eq!(messaged.entries[1].name, "", "a group DM has no name here");
        assert_eq!(tally(Kind::ServersJoined).unwrap().entries[0].name, "Chess");
        assert_eq!(tally(Kind::FriendsAdded).unwrap().total, 0);
        assert_eq!(tally(Kind::VoiceMinutes).unwrap().total, 90);
        assert!(tally(Kind::Purchases).is_none());
        assert_eq!(overview(&json!({})), Overview::default());
    }

    #[test]
    fn a_total_is_never_less_than_its_list() {
        let answer = json!({"teen_audit_log": {
            "teen_user_id": "2",
            "actions": [{"entity_id": "5", "display_type": 1}],
            "totals": {"1": 0},
        }});
        assert_eq!(overview(&answer).week.unwrap().tallies[0].total, 1);
    }

    #[test]
    fn a_qr_codes_address_goes_both_ways_and_others_are_refused() {
        let address = link_address("42", "aB-9");
        assert_eq!(read_link(&address), Some(("42".into(), "aB-9".into())));
        for other in [
            "https://discord.com/ra/abc",
            "https://discord.com.example.org/feature/family-center/my-family/42/a",
            "https://discord.com/feature/family-center/my-family/me/a",
            "https://discord.com/feature/family-center/my-family/42/",
            "https://discord.com/feature/family-center/my-family/42/a/b",
        ] {
            assert_eq!(read_link(other), None, "{other}");
        }
    }

    #[test]
    fn changes_ask_as_documented_and_never_print_the_code() {
        let request = Change::Request {
            teen: "2".into(),
            code: "SECRET".into(),
        };
        assert_eq!(
            request.asks(),
            (
                reqwest::Method::POST,
                json!({"recipient_id": "2", "code": "SECRET"})
            )
        );
        assert!(!format!("{request:?}").contains("SECRET"));
        assert_eq!(
            Change::Unlink("2".into()).asks(),
            (
                reqwest::Method::PATCH,
                json!({"link_status": 3, "linked_user_id": "2"})
            )
        );
        let read = code(&json!({"link_code": "SECRET", "expires_at": 5})).unwrap();
        assert!(!format!("{read:?}").contains("SECRET"));
    }
}
