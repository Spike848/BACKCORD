//! Bot Accounts: a channel's member list for a bot. Discord sends member
//! lists only to a person's subscribed session, so a bot asks for the
//! server's members (gateway op 8, or `GET /guilds/{id}/members` when the
//! gateway holds its requests back or didn't answer) and BACKCORD lays them
//! out as Discord would: those who can read the channel, under their highest
//! hoisted role, then online, then offline. The rows go to the member list
//! as the GUILD_MEMBER_LIST_UPDATE a person's session would get.

use std::{collections::HashMap, sync::Arc};

use anyhow::Result;
use serde_json::{Value, json};
use tokio::{
    sync::mpsc,
    time::{Duration, Instant},
};

use super::{member_lists::MemberLists, tracker::Tracker};
use crate::{
    api::Api,
    botlogin::{intent, intents_for},
    event::Event,
    gateway::Gateway,
    member_list::ROWS,
    ready::{Access, Server},
};

/// What the nonce of the chunks that answer a list's request starts with,
/// then the request's number.
pub(super) const NONCE: &str = "botlogin-list";
/// How many servers' lists are kept besides the one on screen.
const PAST: usize = 3;
/// The most members kept of a server: past it, only those around, as the
/// list shows 300 rows and the offline come last.
const MOST: usize = 2000;
/// How long a request may go unanswered before the next view asks again,
/// over HTTP.
const UNANSWERED: Duration = Duration::from_secs(20);

/// The members of the server on screen, as asked for a bot's member list.
#[derive(Default)]
pub(super) struct BotMembers {
    guild: Option<String>,
    members: Vec<Value>,
    /// The presences that came with them, by user id.
    presences: HashMap<String, Value>,
    /// Every chunk arrived.
    whole: bool,
    /// They came over HTTP, without presences, or none did.
    over_http: bool,
    asked: Option<Instant>,
    /// The nonce of the request under way, and how many were made.
    nonce: String,
    requests: u64,
    /// The lists of the servers seen before, whole, newest first: asked for
    /// again while Discord holds requests back, they'd come without
    /// presences, everyone offline.
    past: Vec<Self>,
}

impl BotMembers {
    /// Goes to `guild`'s list, the one kept or a new one.
    fn turn(&mut self, guild: &str) {
        if self.guild.as_deref() == Some(guild) {
            return;
        }
        let requests = self.requests;
        let mut past = std::mem::take(&mut self.past);
        let next = past
            .iter()
            .position(|kept| kept.guild.as_deref() == Some(guild))
            .map(|at| past.remove(at))
            .unwrap_or_else(|| Self {
                guild: Some(guild.to_owned()),
                ..Self::default()
            });
        let was = std::mem::replace(self, next);
        if was.whole && !was.over_http {
            past.insert(0, was);
            past.truncate(PAST);
        }
        self.past = past;
        self.requests = requests;
    }

    /// Numbers a request: an earlier one's chunks are then nobody's.
    fn number(&mut self) -> String {
        self.requests += 1;
        self.nonce = format!("{NONCE}-{}", self.requests);
        self.nonce.clone()
    }

    /// Whether a chunk is of the request under way.
    fn awaits(&self, data: &Value) -> bool {
        !self.whole
            && data["guild_id"].as_str() == self.guild.as_deref()
            && data["nonce"].as_str() == Some(&self.nonce)
    }

    /// Shows the list on screen from the members kept, or asks for them.
    /// Chunks asked over HTTP come back through `answers`.
    pub(super) async fn show(
        &mut self,
        tracker: &Tracker,
        lists: &mut MemberLists,
        gateway: &mut Gateway,
        api: &Arc<Api>,
        answers: &mpsc::UnboundedSender<Value>,
    ) -> Result<bool> {
        let Some((guild, channel, readers)) = lists.showing() else {
            return Ok(false);
        };
        self.turn(&guild);
        if self.whole {
            return Ok(self.lay_out(tracker, lists, &guild, &channel, &readers));
        }
        let again = match self.asked {
            Some(asked) if asked.elapsed() < UNANSWERED => return Ok(false),
            Some(_) => true,
            None => false,
        };
        self.asked = Some(Instant::now());
        let intents = intents_for(&api.login());
        // Without the Server Members intent Discord lists nobody: the
        // list shows empty rather than waiting.
        if intents & intent::GUILD_MEMBERS == 0 {
            self.whole = true;
            return Ok(self.lay_out(tracker, lists, &guild, &channel, &readers));
        }
        self.members.clear();
        self.presences.clear();
        let presences = intents & intent::GUILD_PRESENCES != 0;
        let nonce = self.number();
        if !again
            && gateway
                .request_all_members(&guild, presences, &nonce)
                .await?
        {
            return Ok(false);
        }
        tokio::spawn(over_http(api.clone(), guild, nonce, answers.clone()));
        Ok(false)
    }

    /// Takes in a GUILD_MEMBERS_CHUNK, or [`over_http`]'s answer in its
    /// shape: none for a chunk that answers something else, else whether
    /// the list's counts changed.
    pub(super) fn chunk(
        &mut self,
        tracker: &Tracker,
        lists: &mut MemberLists,
        data: &Value,
    ) -> Option<bool> {
        if !data["nonce"].as_str()?.starts_with(NONCE) {
            return None;
        }
        if !self.awaits(data) {
            return Some(false);
        }
        for presence in data["presences"].as_array().into_iter().flatten() {
            if let Some(user) = presence["user"]["id"].as_str() {
                self.presences.insert(user.to_owned(), presence.clone());
            }
        }
        for member in data["members"].as_array().into_iter().flatten() {
            let around = member["user"]["id"]
                .as_str()
                .is_some_and(|user| self.around(user));
            if self.members.len() < MOST || around {
                self.members.push(member.clone());
            }
        }
        let index = data["chunk_index"].as_u64().unwrap_or(0);
        let count = data["chunk_count"].as_u64().unwrap_or(1);
        if index + 1 < count {
            return Some(false);
        }
        self.whole = true;
        self.over_http = data["over_http"] == true;
        let (guild, channel, readers) = lists.showing()?;
        Some(self.lay_out(tracker, lists, &guild, &channel, &readers))
    }

    /// Keeps the members fetched current with the gateway's member and
    /// presence events, as the list a view lays out again comes from them:
    /// without, each view brought back the first fetch's statuses and left
    /// out who joined since.
    pub(super) fn note(&mut self, event: &Event, data: &Value) {
        for kept in &mut self.past {
            kept.note(event, data);
        }
        if !self.whole || data["guild_id"].as_str() != self.guild.as_deref() {
            return;
        }
        let Some(user) = data["user"]["id"].as_str() else {
            return;
        };
        let at = self
            .members
            .iter()
            .position(|member| member["user"]["id"].as_str() == Some(user));
        match event {
            Event::PresenceUpdate => {
                self.presences.insert(user.to_owned(), data.clone());
            }
            Event::GuildMemberAdd | Event::GuildMemberUpdate => match at {
                Some(at) => self.members[at] = data.clone(),
                None if self.members.len() < MOST || self.around(user) => {
                    self.members.push(data.clone());
                }
                None => {}
            },
            Event::GuildMemberRemove => {
                if let Some(at) = at {
                    self.members.remove(at);
                }
                self.presences.remove(user);
            }
            _ => {}
        }
    }

    /// Discord held back the gateway request for the list (RATE_LIMITED
    /// with its nonce): the members come over HTTP at once, rather than
    /// after the next view past [`UNANSWERED`].
    pub(super) fn rate_limited(
        &mut self,
        data: &Value,
        api: &Arc<Api>,
        answers: &mpsc::UnboundedSender<Value>,
    ) {
        if self.whole || data["meta"]["nonce"].as_str() != Some(&self.nonce) {
            return;
        }
        let Some(guild) = self.guild.clone() else {
            return;
        };
        self.asked = Some(Instant::now());
        let nonce = self.nonce.clone();
        tokio::spawn(over_http(api.clone(), guild, nonce, answers.clone()));
    }

    fn around(&self, user: &str) -> bool {
        self.presences
            .get(user)
            .is_some_and(|presence| !matches!(presence["status"].as_str(), None | Some("offline")))
    }

    /// Gives the list on screen its rows; whether its counts changed.
    fn lay_out(
        &self,
        tracker: &Tracker,
        lists: &mut MemberLists,
        guild: &str,
        channel: &str,
        readers: &str,
    ) -> bool {
        if self.guild.as_deref() != Some(guild) {
            return false;
        }
        let server = tracker.servers.iter().find(|server| server.id == guild);
        let update = rows(
            guild,
            channel,
            readers,
            server.map(|server| &**server),
            &self.members,
            &self.presences,
        );
        lists.update(tracker, &update)
    }
}

/// A server's members over HTTP, a thousand a page up to [`MOST`], sent as
/// one chunk; an empty one when Discord refuses, so the list stops waiting.
async fn over_http(
    api: Arc<Api>,
    guild: String,
    nonce: String,
    answers: mpsc::UnboundedSender<Value>,
) {
    let mut members: Vec<Value> = Vec::new();
    loop {
        let after = members
            .last()
            .and_then(|member| member["user"]["id"].as_str())
            .map(str::to_owned);
        let page = match api.bot_members(&guild, after.as_deref()).await {
            Ok(Value::Array(page)) => page,
            Ok(_) => Vec::new(),
            Err(error) => {
                tracing::warn!(
                    error = format!("{error:#}"),
                    "could not list a server's members"
                );
                Vec::new()
            }
        };
        let last = page.len() < 1000;
        members.extend(page);
        if last || members.len() >= MOST {
            break;
        }
    }
    let _ = answers.send(http_answer(&guild, &nonce, members));
}

fn http_answer(guild: &str, nonce: &str, members: Vec<Value>) -> Value {
    json!({
        "guild_id": guild,
        "members": members,
        "chunk_index": 0,
        "chunk_count": 1,
        "nonce": nonce,
        "over_http": true,
    })
}

/// The GUILD_MEMBER_LIST_UPDATE that syncs a channel's list from a
/// server's `members` and their `presences`: its first [`ROWS`] rows, and
/// every group's size.
pub(super) fn rows(
    guild: &str,
    channel: &str,
    readers: &str,
    server: Option<&Server>,
    members: &[Value],
    presences: &HashMap<String, Value>,
) -> Value {
    let shown = server.and_then(|server| server.channel(channel));
    let position = |role: &str| {
        server
            .and_then(|server| server.role_positions.get(role))
            .copied()
            .unwrap_or_default()
    };
    // Each group's members, by the name the list sorts them by.
    let mut groups: HashMap<String, Vec<(String, &Value)>> = HashMap::new();
    for member in members {
        let Some(user) = member["user"]["id"].as_str() else {
            continue;
        };
        let roles: Vec<String> = member["roles"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|role| role.as_str().map(str::to_owned))
            .collect();
        if let (Some(server), Some(shown)) = (server, shown)
            && server.access(shown, user, &roles) == Access::Hidden
        {
            continue;
        }
        let around = presences
            .get(user)
            .is_some_and(|presence| !matches!(presence["status"].as_str(), None | Some("offline")));
        let group = if !around {
            "offline".to_owned()
        } else {
            roles
                .iter()
                .filter(|role| server.is_some_and(|server| server.hoisted_roles.contains(*role)))
                .max_by_key(|role| position(role))
                .cloned()
                .unwrap_or_else(|| "online".to_owned())
        };
        let name = crate::ready::member_name(member, &member["user"])
            .unwrap_or_default()
            .to_lowercase();
        groups.entry(group).or_default().push((name, member));
    }
    let mut order: Vec<String> = groups.keys().cloned().collect();
    let rank = |group: &str| match group {
        "online" => (1, 0),
        "offline" => (2, 0),
        role => (0, -position(role)),
    };
    order.sort_by_key(|group| rank(group));
    let total: usize = groups.values().map(Vec::len).sum();
    let offline = groups.get("offline").map_or(0, Vec::len);
    let mut items = Vec::new();
    let mut sizes = Vec::new();
    for group in &order {
        let Some(mut listed) = groups.remove(group) else {
            continue;
        };
        sizes.push(json!({"id": group, "count": listed.len()}));
        if items.len() >= ROWS {
            continue;
        }
        listed.sort_by(|a, b| a.0.cmp(&b.0));
        items.push(json!({"group": {"id": group}}));
        for (_, member) in listed.into_iter().take(ROWS - items.len()) {
            let mut member = member.clone();
            let user = member["user"]["id"].as_str().unwrap_or_default();
            member["presence"] = presences
                .get(user)
                .cloned()
                .unwrap_or_else(|| json!({"status": "offline", "activities": []}));
            items.push(json!({"member": member}));
        }
    }
    json!({
        "guild_id": guild,
        "id": readers,
        "member_count": total,
        "online_count": total - offline,
        "groups": sizes,
        "ops": [{"op": "SYNC", "range": [0, ROWS - 1], "items": items}],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{member_list::MemberList, message::Names, ready};

    fn member(id: &str, name: &str, roles: &[&str]) -> Value {
        json!({"user": {"id": id, "username": name}, "roles": roles})
    }

    #[test]
    fn lays_members_out_under_hoisted_roles_then_online_then_offline() {
        let server = ready::server(&json!({
            "id": "1",
            "name": "Server",
            "roles": [
                {"id": "1", "name": "@everyone", "permissions": "1024", "position": 0},
                {"id": "10", "name": "Mods", "permissions": "0", "position": 2, "hoist": true},
                {"id": "11", "name": "Painted", "permissions": "0", "position": 3},
                {"id": "12", "name": "Staff", "permissions": "0", "position": 1},
            ],
            "channels": [
                {"id": "5", "type": 0, "name": "general"},
                {"id": "6", "type": 0, "name": "staff", "permission_overwrites": [
                    {"id": "1", "type": 0, "allow": "0", "deny": "1024"},
                    {"id": "12", "type": 0, "allow": "1024", "deny": "0"},
                ]},
            ],
        }))
        .unwrap();
        let members = [
            member("20", "zed", &["10", "11"]),
            member("21", "amy", &[]),
            member("22", "Bea", &["12"]),
            member("23", "cal", &["10"]),
            member("24", "dan", &[]),
        ];
        let online = |id: &str| {
            (
                id.to_owned(),
                json!({"user": {"id": id}, "status": "online"}),
            )
        };
        let presences: HashMap<String, Value> = [
            online("20"),
            online("21"),
            online("22"),
            ("23".into(), json!({"status": "offline"})),
        ]
        .into();

        let update = rows("1", "5", "everyone", Some(&server), &members, &presences);
        assert_eq!(update["member_count"], 5);
        assert_eq!(update["online_count"], 3);
        assert_eq!(
            update["groups"],
            json!([
                {"id": "10", "count": 1},
                {"id": "online", "count": 2},
                {"id": "offline", "count": 2},
            ])
        );
        // The member list takes it as Discord's own.
        let mut list = MemberList::new("1".into(), "5".into(), "everyone".into());
        let mut names = Names::default();
        assert!(list.apply(&update, &mut names));
        let listed = list.members(Some(&server), &names);
        let shown: Vec<(&str, &str)> = listed
            .iter()
            .map(|member| (member.name.as_str(), member.group.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                ("zed", "Mods — 1"),
                ("amy", "Online — 2"),
                ("Bea", "Online — 2"),
                ("cal", "Offline — 2"),
                ("dan", "Offline — 2"),
            ]
        );
        assert_eq!(listed[0].presence, crate::member_list::Presence::Online);
        assert_eq!((list.count(), list.online()), (Some(5), Some(3)));

        // A channel only some can read lists only them.
        let update = rows("1", "6", "staff", Some(&server), &members, &presences);
        assert_eq!(update["member_count"], 1);
        assert_eq!(update["ops"][0]["items"][1]["member"]["user"]["id"], "22");
    }

    #[test]
    fn a_servers_list_is_kept_while_another_shows() {
        let mut bot = BotMembers::default();
        bot.turn("1");
        bot.whole = true;
        bot.presences
            .insert("20".into(), json!({"status": "online"}));
        bot.turn("2");
        assert!(bot.presences.is_empty() && !bot.whole);
        let gone = json!({"guild_id": "1", "user": {"id": "20"}, "status": "offline"});
        bot.note(&Event::PresenceUpdate, &gone);
        bot.turn("1");
        assert!(bot.whole);
        assert_eq!(bot.presences["20"]["status"], "offline", "kept current");
    }

    /// The end of a first request's chunks made the second's list whole.
    #[test]
    fn an_earlier_requests_chunks_are_not_taken() {
        let mut bot = BotMembers::default();
        bot.turn("1");
        let first = bot.number();
        bot.turn("2");
        bot.number();
        bot.turn("1");
        let second = bot.number();
        let chunk = |nonce: &str| json!({"guild_id": "1", "nonce": nonce});
        assert!(!bot.awaits(&chunk(&first)));
        assert!(bot.awaits(&chunk(&second)));
    }

    /// Over HTTP nobody has a status, and a refusal lists nobody: kept, such
    /// a list showed everyone offline until the session ended.
    #[tokio::test]
    async fn a_list_got_over_http_is_asked_for_again() {
        let mut bot = BotMembers::default();
        bot.turn("1");
        let nonce = bot.number();
        let answer = http_answer("1", &nonce, vec![member("20", "amy", &[])]);
        let tracker = Tracker::from_ready("1".into(), &json!({}), Default::default());
        let live = tokio::sync::broadcast::channel(1).0;
        let online = crate::member_list::Presence::Online;
        let mut lists = MemberLists::new(vec![], live, Default::default(), online);
        bot.chunk(&tracker, &mut lists, &answer);
        assert!(bot.whole, "shown meanwhile");
        bot.turn("2");
        bot.turn("1");
        assert!(!bot.whole);
    }
}
