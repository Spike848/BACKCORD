//! A channel's member list, as Discord's sidebar shows it: the people who can
//! read the channel, under their highest hoisted role, then online, then
//! offline. Discord sends the rows a client subscribed to in
//! GUILD_MEMBER_LIST_UPDATE events, and keeps them current with operations
//! on those rows.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use serde_json::Value;

use crate::{
    activity::{Activities, Activity, activities},
    collectibles::{Nameplate, Style},
    message::{self, CustomEmoji, Names, Tag},
    ready::Server,
};

/// The rows BACKCORD asks for, group headings included, until the list is
/// scrolled past them ([`MemberList::scroll`]).
pub const ROWS: usize = 300;
/// The rows of one range asked of Discord.
pub const RANGE: usize = 100;
/// The most rows kept of a list scrolled down: past them it ends.
pub const MOST_ROWS: usize = 2000;

/// The rows of a list whose first in view is `first`, as Discord's client
/// asks for them: the first hundred always, then the two ranges about the
/// ones in view; near the top, the first [`ROWS`].
pub fn window(first: usize) -> usize {
    let at = ((first + 10) / RANGE).min(MOST_ROWS / RANGE - 2);
    if at < 2 { 0 } else { at }
}

/// The ranges asked for at a [`window`].
pub fn ranges(window: usize) -> [[usize; 2]; 3] {
    let from = window.max(1) * RANGE;
    [
        [0, RANGE - 1],
        [from, from + RANGE - 1],
        [from + RANGE, from + 2 * RANGE - 1],
    ]
}

/// `count` with its thousands marked, as Discord writes a group's size.
fn grouped(count: u64) -> String {
    let digits = count.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (at, digit) in digits.char_indices() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// One person in the list, ready to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedMember {
    pub user_id: String,
    /// An application's account.
    pub bot: bool,
    pub name: String,
    pub username: Option<String>,
    /// The address of the avatar Discord shows for them on this server.
    pub avatar: String,
    /// The decoration they wear around their avatar, and the nameplate
    /// behind their row.
    pub decoration: Option<Arc<str>>,
    pub nameplate: Option<Nameplate>,
    /// How they draw their name, when they have a display name style.
    pub style: Option<Style>,
    /// The heading they're listed under, with its size, such as `Mods — 2`.
    pub group: String,
    /// The address of the picture of the role their group is, and of the
    /// highest of their roles that has one.
    pub group_icon: Option<Arc<str>>,
    pub role_icon: Option<Arc<str>>,
    /// The server tag they wear by their name.
    pub tag: Option<Tag>,
    pub presence: Presence,
    /// The RGB colour of their highest coloured role.
    pub color: Option<u32>,
    /// Their custom status, else what they're doing, as Discord shows it.
    pub activity: Option<String>,
    /// What they're doing, in full, as their profile shows it.
    pub activities: Activities,
    /// Their roles' ids, shared with [`Names`]; empty outside a server.
    pub roles: Arc<[String]>,
    /// When their timeout ends, in Unix milliseconds, while they're timed
    /// out as far as BACKCORD knows.
    pub timed_out_until: Option<u64>,
    /// Since when they've boosted the server, in Unix milliseconds, while
    /// they do, as Discord's member list marks them.
    pub boosting_since: Option<u64>,
}

/// Whether someone is around, as their status dot shows.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum Presence {
    Online,
    /// Online, and only on a phone.
    Mobile,
    Idle,
    DoNotDisturb,
    /// Offline or invisible.
    #[default]
    Offline,
}

impl Presence {
    /// Reads a presence object: its status, and from `client_status` whether
    /// they're online only on a phone, which Discord marks with a phone.
    pub fn parse(presence: &Value) -> Self {
        let clients = &presence["client_status"];
        match presence["status"].as_str() {
            Some("online")
                if clients["mobile"] == "online"
                    && clients["desktop"] != "online"
                    && clients["web"] != "online" =>
            {
                Self::Mobile
            }
            Some("online") => Self::Online,
            Some("idle") => Self::Idle,
            Some("dnd") => Self::DoNotDisturb,
            _ => Self::Offline,
        }
    }
}

/// What the list says about one member besides their name.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Person {
    /// Shared with [`Names`] while it knows them.
    roles: Arc<[String]>,
    presence: Presence,
    activity: Option<String>,
    /// Not saved: a game is over by the next start, and the line above
    /// says enough until Discord sends the presence again.
    #[serde(skip)]
    activities: Activities,
    /// Where they're online; see [`crate::platforms`].
    #[serde(skip)]
    clients: crate::platforms::Clients,
}

/// What a presence says of someone, read once for every list that has them.
pub(crate) struct Told {
    presence: Presence,
    activity: Option<String>,
    activities: Activities,
    clients: crate::platforms::Clients,
}

impl Told {
    pub(crate) fn read(user: &str, presence: &Value) -> Self {
        let (activity, activities) = doing(&presence["activities"]);
        Self {
            presence: Presence::parse(presence),
            activity,
            activities,
            clients: crate::platforms::learn(user, presence),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum Row {
    Group(String),
    Member(String),
    /// A row Discord hasn't sent.
    Unknown,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct MemberList {
    guild: String,
    /// The channel it shows for, of those sharing it.
    channel: String,
    /// Who can read its channels, as Discord's id for the list; see
    /// [`Server::readers`]. Channels with the same readers share a list.
    readers: String,
    /// Whether Discord has sent the list yet.
    #[serde(default)]
    synced: bool,
    rows: Vec<Row>,
    /// Each group's size, which may exceed the rows BACKCORD asked for.
    counts: HashMap<String, u64>,
    /// How many people can read the channel.
    count: Option<u64>,
    /// How many of them are online, as Discord last counted.
    #[serde(default)]
    online: Option<u64>,
    /// The listed members' roles and presence, by user id.
    people: HashMap<String, Person>,
    /// Those listed who left the server, as GUILD_MEMBER_REMOVE says, whose
    /// rows Discord hasn't taken away: [`Self::members`] leaves them out at
    /// once, while their rows stay so Discord's indexes still match ours.
    /// Not saved: a list saved is one Discord sent, and sends again.
    #[serde(skip)]
    gone: HashSet<String>,
    /// How far down it was scrolled, as [`window`] counts, and how many of
    /// its rows are kept because of it; [`ROWS`] at least.
    #[serde(skip)]
    window: usize,
    #[serde(skip)]
    scrolled: usize,
}

impl MemberList {
    pub fn new(guild: String, channel: String, readers: String) -> Self {
        Self {
            guild,
            channel,
            readers,
            synced: false,
            rows: Vec::new(),
            counts: HashMap::new(),
            count: None,
            online: None,
            people: HashMap::new(),
            gone: HashSet::new(),
            window: 0,
            scrolled: 0,
        }
    }

    /// The [`window`] of rows asked for.
    pub fn window(&self) -> usize {
        self.window
    }

    /// The list is scrolled to `first`, the first row in view: whether other
    /// rows are to be asked for. Back at the top, the rows past the first
    /// [`ROWS`] go.
    pub fn scroll(&mut self, first: usize) -> bool {
        // Nor past the rows there are, which would leave a hole before them.
        let mut at = window(first).min(self.rows.len() / RANGE);
        if at < 2 {
            at = 0;
        }
        // None past the list's end, as its groups' sizes tell it.
        if !self.counts.is_empty() {
            let rows = self.counts.values().fold(self.counts.len(), |rows, count| {
                rows.saturating_add(*count as usize)
            });
            let last = rows.saturating_sub(1) / RANGE;
            at = at.min(last.saturating_sub(1));
            if at < 2 {
                at = 0;
            }
        }
        if at == self.window {
            return false;
        }
        self.window = at;
        if at == 0 {
            self.scrolled = 0;
            self.rows.truncate(ROWS);
        } else {
            self.scrolled = self.scrolled.max((at + 2) * RANGE);
        }
        true
    }

    /// Takes the rows holding any of `users` as not known, but those in
    /// `except`, which Discord is sending again: a row nobody asked for
    /// lately may list someone who moved since, and nobody shows twice.
    fn forget_elsewhere(&mut self, users: &HashSet<&str>, except: std::ops::Range<usize>) {
        for (index, row) in self.rows.iter_mut().enumerate() {
            if !except.contains(&index)
                && matches!(&*row, Row::Member(user) if users.contains(user.as_str()))
            {
                *row = Row::Unknown;
            }
        }
    }

    pub fn guild(&self) -> &str {
        &self.guild
    }

    pub fn channel(&self) -> &str {
        &self.channel
    }

    /// Shows the list for another channel with the same readers.
    pub fn show_for(&mut self, channel: &str) {
        channel.clone_into(&mut self.channel);
    }

    pub fn readers(&self) -> &str {
        &self.readers
    }

    /// Whether a member list update is this list's.
    pub fn takes(&self, data: &Value) -> bool {
        data["guild_id"] == self.guild.as_str() && data["id"] == self.readers.as_str()
    }

    /// Whether `user` left `guild`, its server, and their row stays.
    pub fn lost(&self, guild: &str, user: &str) -> bool {
        guild == self.guild && self.gone.contains(user)
    }

    /// How many people can read the channel, once Discord has said.
    pub fn count(&self) -> Option<u64> {
        self.count
    }

    /// How many of them are online: Discord's `online_count`, else the
    /// sizes of its groups but Offline added up, once it has sent them.
    pub fn online(&self) -> Option<u64> {
        self.online.or_else(|| {
            (!self.counts.is_empty()).then(|| {
                self.counts
                    .iter()
                    .filter(|(id, _)| id.as_str() != "offline")
                    .fold(0, |online: u64, (_, count)| online.saturating_add(*count))
            })
        })
    }

    /// Whether it lists `user`.
    pub fn lists(&self, user: &str) -> bool {
        self.people.contains_key(user) && !self.gone.contains(user)
    }

    /// `user` left `guild`: the list leaves them out at once, and counts
    /// them out of their group, the members and those online, as Discord's
    /// operation on their row would. That operation, or the counts of the
    /// next update, still come and stand: they're Discord's own. Returns
    /// whether the list changed.
    pub fn left(&mut self, guild: &str, user: &str) -> bool {
        if guild != self.guild || !self.lists(user) {
            return false;
        }
        self.gone.insert(user.to_owned());
        let at = self
            .rows
            .iter()
            .position(|row| matches!(row, Row::Member(listed) if listed == user));
        let group = at.and_then(|at| {
            self.rows[..at].iter().rev().find_map(|row| match row {
                Row::Group(id) => Some(id.clone()),
                _ => None,
            })
        });
        if let Some(count) = group.as_ref().and_then(|group| self.counts.get_mut(group)) {
            *count = count.saturating_sub(1);
        }
        if let Some(count) = self.count.as_mut() {
            *count = count.saturating_sub(1);
        }
        if group.as_deref() != Some("offline")
            && let Some(online) = self.online.as_mut()
        {
            *online = online.saturating_sub(1);
        }
        true
    }

    /// `user` joined `guild`, maybe again: a row Discord sends for them
    /// shows. Their row itself comes with Discord's operation.
    pub fn joined(&mut self, guild: &str, user: &str) {
        if self.lost(guild, user) {
            self.gone.remove(user);
        }
    }

    /// Whether Discord has sent the list yet.
    pub fn synced(&self) -> bool {
        self.synced
    }

    /// Applies one GUILD_MEMBER_LIST_UPDATE, learning the members it carries.
    /// Returns whether this list changed. Updates to other lists, such as the
    /// one of a channel shown before, are left out.
    pub fn apply(&mut self, data: &Value, names: &mut Names) -> bool {
        if !self.takes(data) {
            return false;
        }
        let ops = data["ops"].as_array().map_or(&[][..], Vec::as_slice);
        // Operations on rows BACKCORD doesn't have yet mean nothing.
        self.synced |= ops.iter().any(|op| op["op"] == "SYNC");
        if !self.synced {
            return false;
        }
        if let Some(count) = data["member_count"].as_u64() {
            self.count = Some(count);
        }
        if let Some(online) = data["online_count"].as_u64() {
            self.online = Some(online);
        }
        if let Some(groups) = data["groups"].as_array() {
            self.counts = groups
                .iter()
                .filter_map(|group| {
                    Some((group["id"].as_str()?.to_owned(), group["count"].as_u64()?))
                })
                .collect();
        }
        // A row Discord sends for someone who left shows them again: they
        // came back.
        if !self.gone.is_empty() {
            for op in ops {
                let items = op["items"].as_array().map_or(&[][..], Vec::as_slice);
                for item in items.iter().chain([&op["item"]]) {
                    if let Some(user) = item["member"]["user"]["id"].as_str() {
                        self.gone.remove(user);
                    }
                }
            }
        }
        for op in ops {
            let index = op["index"].as_u64().map(|index| index as usize);
            let range = op["range"].as_array().and_then(|range| {
                Some((
                    range.first()?.as_u64()? as usize,
                    range.get(1)?.as_u64()? as usize,
                ))
            });
            match (op["op"].as_str(), index, range) {
                // Rows past those BACKCORD asks for would only take memory.
                (Some("SYNC"), _, Some((start, end))) if start < MOST_ROWS => {
                    let items: Vec<Row> = op["items"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|item| row(&self.guild, item, names, &mut self.people))
                        .collect();
                    // Fewer items than asked for: the list ends there.
                    let ended = items.len() <= end.saturating_sub(start);
                    if self.rows.len() < start {
                        self.rows.resize(start, Row::Unknown);
                    }
                    let after = start + items.len();
                    if self.scrolled > 0 {
                        let sent: HashSet<&str> = items
                            .iter()
                            .filter_map(|row| match row {
                                Row::Member(user) => Some(user.as_str()),
                                _ => None,
                            })
                            .collect();
                        self.forget_elsewhere(&sent, start..after);
                    }
                    let tail = if ended || self.rows.len() <= after {
                        Vec::new()
                    } else {
                        self.rows.split_off(after)
                    };
                    self.rows.truncate(start);
                    self.rows.extend(items);
                    self.rows.extend(tail);
                }
                (Some("INSERT"), Some(index), _) => {
                    let row = row(&self.guild, &op["item"], names, &mut self.people);
                    if self.scrolled > 0
                        && let Row::Member(user) = &row
                    {
                        self.forget_elsewhere(&HashSet::from([user.as_str()]), 0..0);
                    }
                    self.rows.insert(index.min(self.rows.len()), row);
                }
                (Some("UPDATE"), Some(index), _) => {
                    let row = row(&self.guild, &op["item"], names, &mut self.people);
                    if let Some(slot) = self.rows.get_mut(index) {
                        *slot = row;
                    }
                }
                (Some("DELETE"), Some(index), _) if index < self.rows.len() => {
                    self.rows.remove(index);
                }
                // INVALIDATE: Discord stops sending these rows, as when BACKCORD
                // subscribes to another channel's list. They stay as last
                // sent, shown when the channel is again, until a sync.
                _ => {}
            }
        }
        self.rows.truncate(self.scrolled.max(ROWS));
        // Those still listed, found once, not searched for each person.
        let listed: std::collections::HashSet<&str> = self
            .rows
            .iter()
            .filter_map(|row| match row {
                Row::Member(listed) => Some(listed.as_str()),
                _ => None,
            })
            .collect();
        self.people.retain(|user, _| listed.contains(user.as_str()));
        let people = &self.people;
        self.gone.retain(|user| people.contains_key(user));
        true
    }

    /// Applies the presence a PRESENCE_UPDATE of `guild` tells of `user`, if
    /// they're listed, which alone has it read; returns whether it changed.
    pub(crate) fn presence<'a>(
        &mut self,
        guild: &str,
        user: &str,
        told: impl FnOnce() -> &'a Told,
    ) -> bool {
        if guild != self.guild {
            return false;
        }
        let Some(person) = self.people.get_mut(user) else {
            return false;
        };
        let told = told();
        let changed = person.presence != told.presence
            || person.activity != told.activity
            || person.activities != told.activities
            || person.clients != told.clients;
        if changed {
            person.presence = told.presence;
            person.activity.clone_from(&told.activity);
            person.activities = told.activities.clone();
            person.clients = told.clients;
        }
        changed
    }

    /// The members in the rows BACKCORD has, in Discord's order.
    pub fn members(&self, server: Option<&Server>, names: &Names) -> Vec<ListedMember> {
        let mut members = Vec::new();
        let mut group: Option<(&str, String)> = None;
        for row in &self.rows {
            match row {
                Row::Group(id) => group = Some((id, self.heading(id, server))),
                // Left the server, before Discord took their row away.
                Row::Member(user) if self.gone.contains(user) => {}
                Row::Member(user) => {
                    let mut person = self.people.get(user).cloned().unwrap_or_default();
                    // GUILD_MEMBER_UPDATE changes them in Names, without
                    // a list operation for the row.
                    if let Some(roles) = names.shared_roles(&self.guild, user) {
                        person.roles = roles;
                    }
                    members.push(ListedMember {
                        user_id: user.clone(),
                        bot: names.is_bot(user),
                        name: names
                            .name(&self.guild, user)
                            .unwrap_or("Discord user")
                            .to_owned(),
                        username: names.username(user).map(str::to_owned),
                        avatar: names.avatar(Some(&self.guild), user),
                        decoration: names.decoration(Some(&self.guild), user),
                        nameplate: names.nameplate(Some(&self.guild), user),
                        style: names.style(Some(&self.guild), user),
                        group: group
                            .as_ref()
                            .map(|(_, heading)| heading.clone())
                            .unwrap_or_default(),
                        group_icon: group
                            .as_ref()
                            .and_then(|(id, _)| server?.group_role_icon(id)),
                        role_icon: server.and_then(|server| server.role_icon(&person.roles)),
                        tag: names.server_tag(user).cloned(),
                        presence: person.presence,
                        color: server.and_then(|server| server.color(&person.roles)),
                        activity: person.activity,
                        activities: person.activities,
                        roles: person.roles,
                        timed_out_until: names.timed_out_until(&self.guild, user),
                        boosting_since: names.boosting_since(&self.guild, user),
                    });
                }
                Row::Unknown => {}
            }
        }
        members
    }

    fn heading(&self, id: &str, server: Option<&Server>) -> String {
        let name = match id {
            "online" => "Online",
            "offline" => "Offline",
            role => server
                .and_then(|server| server.role_names.get(role))
                .map_or("Members", String::as_str),
        };
        match self.counts.get(id) {
            Some(count) => format!("{name} — {}", grouped(*count)),
            None => name.to_owned(),
        }
    }
}

/// One row from an item: a group heading, or a member, whose name, roles and
/// presence it learns.
fn row(guild: &str, item: &Value, names: &mut Names, people: &mut HashMap<String, Person>) -> Row {
    if let Some(group) = item["group"]["id"].as_str() {
        return Row::Group(group.to_owned());
    }
    let member = &item["member"];
    let Some(user) = member["user"]["id"].as_str() else {
        return Row::Unknown;
    };
    names.learn_member(guild, member);
    let told = Told::read(user, &member["presence"]);
    people.insert(
        user.to_owned(),
        Person {
            roles: names.shared_roles(guild, user).unwrap_or_default(),
            presence: told.presence,
            activity: told.activity,
            activities: told.activities,
            clients: told.clients,
        },
    );
    Row::Member(user.to_owned())
}

/// What Discord shows under a member's name: their custom status, else what
/// they're playing, streaming, listening to, watching or competing in. A
/// custom emoji starts the status in Discord's markup, `<:name:id>`; see
/// [`status_emoji`].
pub fn activity(presence: &Value) -> Option<String> {
    custom_status(presence).or_else(|| line(&activities(presence)))
}

/// A presence's [`activity`] and its [`activities`], read once for both.
pub(crate) fn doing(presence: &Value) -> (Option<String>, Activities) {
    let activities = activities(presence);
    let line = custom_status(presence).or_else(|| line(&activities));
    (line, activities)
}

/// The line of the first of someone's activities that has one.
fn line(activities: &[Activity]) -> Option<String> {
    activities.iter().find_map(Activity::line)
}

/// The words of the custom status among a presence's activities, unless
/// it's empty.
fn custom_status(activities: &Value) -> Option<String> {
    const CUSTOM: u64 = 4;
    let custom = activities
        .as_array()?
        .iter()
        .find(|activity| activity["type"] == CUSTOM)?;
    let emoji = &custom["emoji"];
    let emoji = match (emoji["name"].as_str(), emoji["id"].as_str()) {
        (name, Some(id)) => Some(format!(
            "<{}:{}:{id}>",
            if emoji["animated"] == true { "a" } else { "" },
            name.unwrap_or("emoji"),
        )),
        (Some(name), None) => Some(name.to_owned()),
        (None, None) => None,
    };
    let text: Vec<&str> = [emoji.as_deref(), custom["state"].as_str()]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect();
    (!text.is_empty()).then(|| text.join(" "))
}

/// The custom emoji an [`activity`] starts with, and the words after it.
pub fn status_emoji(activity: &str) -> Option<(CustomEmoji, &str)> {
    let end = activity.strip_prefix('<')?.find('>')? + 2;
    let emoji = message::custom_emoji(&activity[..end]).pop()?;
    Some((emoji, activity[end..].trim_start()))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn member(id: &str, name: &str) -> Value {
        json!({"member": {"user": {"id": id, "username": name}, "roles": [], "nick": null}})
    }

    #[test]
    fn someone_who_left_goes_at_once_and_discords_own_delete_still_lands() {
        let mut names = Names::default();
        let mut list = MemberList::new("10".into(), "11".into(), "everyone".into());
        list.apply(
            &json!({
                "guild_id": "10", "id": "everyone", "member_count": 2, "online_count": 2,
                "groups": [{"id": "online", "count": 2}],
                "ops": [{"op": "SYNC", "range": [0, 99], "items": [
                    {"group": {"id": "online", "count": 2}},
                    member("2", "bob"),
                    member("3", "carol"),
                ]}],
            }),
            &mut names,
        );
        let shown = |list: &MemberList, names: &Names| -> Vec<String> {
            list.members(None, names)
                .into_iter()
                .map(|member| member.user_id)
                .collect()
        };
        assert!(!list.left("20", "2"), "another server's");
        // GUILD_MEMBER_REMOVE: Bob goes before any operation on his row.
        assert!(list.left("10", "2"));
        assert_eq!(shown(&list, &names), ["3"]);
        assert_eq!((list.count(), list.online()), (Some(1), Some(1)));
        assert_eq!(list.members(None, &names)[0].group, "Online — 1");
        assert!(!list.lists("2"));
        assert!(!list.left("10", "2"), "counted out once");
        // Discord's DELETE of his row, at his index, takes his row, not Carol's.
        list.apply(
            &json!({
                "guild_id": "10", "id": "everyone", "member_count": 1, "online_count": 1,
                "groups": [{"id": "online", "count": 1}],
                "ops": [{"op": "DELETE", "index": 1}],
            }),
            &mut names,
        );
        assert_eq!(shown(&list, &names), ["3"]);
        // Back again, Discord's INSERT shows him.
        list.joined("10", "2");
        list.apply(
            &json!({
                "guild_id": "10", "id": "everyone", "member_count": 2,
                "ops": [{"op": "INSERT", "index": 1, "item": member("2", "bob")}],
            }),
            &mut names,
        );
        assert_eq!(shown(&list, &names), ["2", "3"]);
    }

    /// A range far past the rows asked for makes no rows up to it.
    #[test]
    fn rows_past_the_most_are_left_out() {
        let mut names = Names::default();
        let mut list = MemberList::new("10".into(), "11".into(), "everyone".into());
        for start in [0, MOST_ROWS as u64, u64::MAX] {
            list.apply(
                &json!({
                    "guild_id": "10", "id": "everyone",
                    "ops": [{
                        "op": "SYNC",
                        "range": [start, u64::MAX],
                        "items": [member(&start.to_string(), "bob")],
                    }],
                }),
                &mut names,
            );
            assert_eq!(list.rows.len(), 1);
        }
        assert!(list.lists("0"));
    }

    #[test]
    fn a_row_discord_sends_shows_someone_who_left_and_came_back() {
        let mut names = Names::default();
        let mut list = MemberList::new("10".into(), "11".into(), "everyone".into());
        let sync = json!({
            "guild_id": "10", "id": "everyone",
            "ops": [{"op": "SYNC", "range": [0, 99], "items": [member("2", "bob")]}],
        });
        list.apply(&sync, &mut names);
        list.left("10", "2");
        assert!(list.members(None, &names).is_empty());
        // Discord never took his row: he rejoined first, and its sync lists him.
        list.apply(&sync, &mut names);
        assert_eq!(list.members(None, &names).len(), 1);
    }

    #[test]
    fn the_line_and_the_activities_read_together_are_those_read_apart() {
        for presence in [
            json!([]),
            json!(null),
            json!([{"type": 0, "name": "Factorio"}, {"type": 2, "name": "Spotify"}]),
            json!([{"type": 6, "state": "chilling"}, {"type": 3, "name": "Films"}]),
            json!([{"type": 0, "name": "Factorio"}, {"type": 4, "state": "brb"}]),
            // An empty custom status leaves the line to the game.
            json!([{"type": 4, "state": ""}, {"type": 0, "name": "Factorio"}]),
        ] {
            let apart = (activity(&presence), activities(&presence));
            assert_eq!(doing(&presence), apart, "{presence}");
        }
        let game = doing(&json!([{"type": 4, "state": ""}, {"type": 0, "name": "Factorio"}]));
        assert_eq!(game.0.as_deref(), Some("Playing Factorio"));
    }

    #[test]
    fn shows_custom_status_before_activities() {
        assert_eq!(
            activity(&json!([
                {"type": 0, "name": "Factorio"},
                {"type": 4, "name": "Custom Status", "state": "brb", "emoji": {"name": "☕", "id": null}},
            ])),
            Some("☕ brb".into())
        );
        assert_eq!(
            activity(&json!([{"type": 4, "state": "hi", "emoji": {"name": "pog", "id": "5"}}])),
            Some("<:pog:5> hi".into())
        );
        assert_eq!(
            activity(
                &json!([{"type": 4, "emoji": {"name": "party", "id": "6", "animated": true}}])
            ),
            Some("<a:party:6>".into()),
            "a custom emoji alone is a status"
        );
        assert_eq!(
            activity(&json!([{"type": 2, "name": "Spotify"}])),
            Some("Listening to Spotify".into())
        );
        assert_eq!(activity(&json!([])), None);
    }

    #[test]
    fn takes_the_custom_emoji_off_a_status() {
        let (emoji, words) = status_emoji("<:pog:5> back soon").expect("an emoji");
        assert_eq!(
            (emoji.name.as_str(), emoji.id.as_str(), words),
            ("pog", "5", "back soon")
        );
        let (emoji, words) = status_emoji("<a:party:6>").expect("an emoji");
        assert!(emoji.animated);
        assert_eq!(words, "");
        assert_eq!(status_emoji("☕ brb"), None);
        assert_eq!(status_emoji("<3 you"), None);
    }

    #[test]
    fn marks_who_is_online_only_on_a_phone() {
        let parse = |status: &str, clients: Value| {
            Presence::parse(&json!({"status": status, "client_status": clients}))
        };
        assert_eq!(
            parse("online", json!({"mobile": "online"})),
            Presence::Mobile
        );
        assert_eq!(
            parse("online", json!({"mobile": "online", "desktop": "idle"})),
            Presence::Mobile,
            "the phone keeps them online"
        );
        assert_eq!(
            parse("online", json!({"mobile": "online", "desktop": "online"})),
            Presence::Online
        );
        assert_eq!(
            parse("online", json!({"mobile": "online", "web": "online"})),
            Presence::Online
        );
        assert_eq!(parse("idle", json!({"mobile": "idle"})), Presence::Idle);
        assert_eq!(
            Presence::parse(&json!({"status": "online"})),
            Presence::Online
        );
    }

    #[test]
    fn follows_syncs_and_row_operations() {
        let mut names = Names::default();
        let mut list = MemberList::new("10".into(), "11".into(), "everyone".into());
        let server = Server {
            id: "10".into(),
            role_names: HashMap::from([("20".into(), "Mods".into())]).into(),
            role_colors: HashMap::from([("20".into(), (1, 0x3498db))]).into(),
            ..Default::default()
        };
        assert!(
            !list.apply(
                &json!({"guild_id": "10", "id": "123", "ops": [{"op": "SYNC", "range": [0, 99], "items": [member("9", "x")]}]}),
                &mut names,
            ),
            "another channel's list, as one shown before, is left out"
        );
        assert!(
            !list.apply(
                &json!({"guild_id": "10", "id": "everyone", "ops": [{"op": "UPDATE", "index": 0, "item": member("9", "x")}]}),
                &mut names,
            ),
            "an update before the sync means nothing"
        );
        assert!(!list.synced());
        assert!(list.apply(
            &json!({
                "guild_id": "10", "id": "everyone", "member_count": 3,
                "groups": [{"id": "20", "count": 1}, {"id": "online", "count": 1}, {"id": "offline", "count": 1}],
                "ops": [{"op": "SYNC", "range": [0, 99], "items": [
                    {"group": {"id": "20", "count": 1}},
                    {"member": {"user": {"id": "1", "username": "ann"}, "roles": ["20"],
                                "premium_since": "2024-03-03T12:00:00+00:00",
                                "presence": {"status": "dnd", "activities": [{"type": 0, "name": "Chess"}]}}},
                    {"group": {"id": "online", "count": 1}}, member("2", "bob"),
                    {"group": {"id": "offline", "count": 1}}, member("3", "cat"),
                ]}],
            }),
            &mut names,
        ));
        assert_eq!(list.count(), Some(3));
        assert_eq!(
            list.online(),
            Some(2),
            "without online_count, the groups but Offline add up"
        );
        let members = list.members(Some(&server), &names);
        let shown: Vec<_> = members
            .iter()
            .map(|member| (member.name.as_str(), member.group.as_str(), member.presence))
            .collect();
        assert_eq!(
            shown,
            [
                ("ann", "Mods — 1", Presence::DoNotDisturb),
                ("bob", "Online — 1", Presence::Offline),
                ("cat", "Offline — 1", Presence::Offline)
            ]
        );
        assert_eq!(members[0].color, Some(0x3498db));
        assert_eq!(
            (members[0].boosting_since, members[1].boosting_since),
            (Some(1_709_467_200_000), None),
            "Ann boosts the server"
        );
        assert_eq!(members[0].activity.as_deref(), Some("Playing Chess"));
        assert_eq!(members[1].color, None);
        let idle = Told::read("2", &json!({"status": "idle", "activities": []}));
        assert!(list.presence("10", "2", || &idle));
        assert_eq!(
            list.members(Some(&server), &names)[1].presence,
            Presence::Idle
        );
        assert!(members[0].avatar.contains("/embed/avatars/"));

        // Cat comes online, above Bob; the empty offline group goes.
        assert!(list.apply(
            &json!({
                "guild_id": "10", "id": "everyone",
                "groups": [{"id": "20", "count": 1}, {"id": "online", "count": 2}],
                "ops": [
                    {"op": "DELETE", "index": 5},
                    {"op": "DELETE", "index": 4},
                    {"op": "INSERT", "index": 3, "item": member("3", "cat")},
                    {"op": "UPDATE", "index": 2, "item": {"group": {"id": "online", "count": 2}}},
                ],
            }),
            &mut names,
        ));
        let names_shown: Vec<_> = list
            .members(Some(&server), &names)
            .into_iter()
            .map(|member| (member.name, member.group))
            .collect();
        assert_eq!(
            names_shown,
            [
                ("ann".to_owned(), "Mods — 1".to_owned()),
                ("cat".to_owned(), "Online — 2".to_owned()),
                ("bob".to_owned(), "Online — 2".to_owned())
            ]
        );
        // BACKCORD subscribes to another channel's list: Discord stops sending
        // this one, whose rows stay to show it again.
        assert!(list.apply(
            &json!({"guild_id": "10", "id": "everyone", "ops": [{"op": "INVALIDATE", "range": [0, 99]}]}),
            &mut names,
        ));
        assert_eq!(list.online(), Some(3), "Mods and Online, Cat among them");
        let kept = list.members(Some(&server), &names);
        assert_eq!(kept.len(), 3);
        assert_eq!(kept[1].group, "Online — 2", "the groups' sizes stay");
    }

    /// A big server's list stopped at its first 300 rows, however far it
    /// was scrolled.
    #[test]
    fn a_list_scrolled_down_keeps_the_rows_it_reaches() {
        assert_eq!(ranges(window(0)), [[0, 99], [100, 199], [200, 299]]);
        assert_eq!(ranges(window(189)), ranges(0), "still within the first");
        assert_eq!(ranges(window(275)), [[0, 99], [200, 299], [300, 399]]);
        assert_eq!(ranges(window(usize::MAX / 2))[2][1], MOST_ROWS - 1);

        let mut names = Names::default();
        let mut list = MemberList::new("10".into(), "11".into(), "everyone".into());
        let sync = |from: usize, to: usize, users: std::ops::Range<usize>| {
            let items: Vec<Value> = users
                .map(|user| member(&user.to_string(), "someone"))
                .collect();
            json!({
                "guild_id": "10", "id": "everyone", "member_count": 5000,
                "groups": [{"id": "online", "count": 5000}],
                "ops": [{"op": "SYNC", "range": [from, to], "items": items}],
            })
        };
        for from in [0, 100, 200] {
            list.apply(&sync(from, from + 99, from..from + 100), &mut names);
        }
        list.apply(&sync(300, 399, 300..400), &mut names);
        assert_eq!(list.members(None, &names).len(), ROWS, "not scrolled yet");
        assert!(list.scroll(275));
        assert!(!list.scroll(280), "asked for already");
        list.apply(&sync(300, 399, 300..400), &mut names);
        assert_eq!(list.members(None, &names).len(), 400);
        // Someone of the first rows moved among those just sent: once only.
        list.apply(&sync(300, 399, 299..399), &mut names);
        let users: Vec<String> = list
            .members(None, &names)
            .into_iter()
            .map(|member| member.user_id)
            .collect();
        assert_eq!(users.iter().filter(|user| *user == "299").count(), 1);
        assert_eq!(users.len(), 399);
        // Back at the top, the rest goes.
        assert!(list.scroll(0));
        assert_eq!(list.members(None, &names).len(), 299);
    }

    /// Rows Discord no longer sends may list someone who moved among those it
    /// does; and a list just cut to its first rows is read on from its end.
    #[test]
    fn a_scrolled_list_shows_nobody_twice_and_leaves_no_hole() {
        let mut names = Names::default();
        let mut list = MemberList::new("10".into(), "11".into(), "everyone".into());
        for from in [0usize, 100, 200] {
            let items: Vec<Value> = (from..from + 100)
                .map(|user| member(&user.to_string(), "someone"))
                .collect();
            list.apply(
                &json!({
                    "guild_id": "10", "id": "everyone",
                    "groups": [{"id": "online", "count": 5000}],
                    "ops": [{"op": "SYNC", "range": [from, from + 99], "items": items}],
                }),
                &mut names,
            );
        }
        assert!(list.scroll(470));
        assert_eq!(list.window(), 3, "no further than the rows it has");
        list.apply(
            &json!({
                "guild_id": "10", "id": "everyone",
                "groups": [{"id": "online", "count": 5000}],
                "ops": [{"op": "INSERT", "index": 5, "item": member("150", "someone")}],
            }),
            &mut names,
        );
        let twice = list
            .members(None, &names)
            .into_iter()
            .filter(|member| member.user_id == "150")
            .count();
        assert_eq!(twice, 1);
    }

    #[test]
    fn a_short_list_asks_for_no_more_and_big_groups_mark_their_thousands() {
        let mut names = Names::default();
        let mut list = MemberList::new("10".into(), "11".into(), "everyone".into());
        list.apply(
            &json!({
                "guild_id": "10", "id": "everyone",
                "groups": [{"id": "online", "count": 260}],
                "ops": [{"op": "SYNC", "range": [0, 99], "items": [member("1", "ann")]}],
            }),
            &mut names,
        );
        assert!(!list.scroll(250), "its 261 rows are all asked for");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1_234_567), "1,234,567");
    }

    #[test]
    fn counts_who_is_online_as_discord_says() {
        let mut names = Names::default();
        let mut list = MemberList::new("10".into(), "11".into(), "everyone".into());
        assert_eq!((list.count(), list.online()), (None, None));
        assert!(list.apply(
            &json!({
                "guild_id": "10", "id": "everyone", "member_count": 5000, "online_count": 1234,
                "groups": [{"id": "online", "count": 1200}],
                "ops": [{"op": "SYNC", "range": [0, 99], "items": [
                    {"group": {"id": "online", "count": 1200}}, member("1", "ann"),
                ]}],
            }),
            &mut names,
        ));
        assert_eq!(
            (list.count(), list.online()),
            (Some(5000), Some(1234)),
            "Discord's count wins over the groups'"
        );
        assert!(list.apply(
            &json!({"guild_id": "10", "id": "everyone", "online_count": 1235, "ops": []}),
            &mut names,
        ));
        assert_eq!(list.online(), Some(1235), "an update counts again");
    }
}
