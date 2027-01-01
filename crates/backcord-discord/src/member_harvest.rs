//! Every member of a server, as Member Export and Backy Scanner's Export
//! and analyse collect them: the way a user account can, within Discord's
//! limits.
//!
//! - With Manage Server, Kick, Ban or Manage Roles, Discord's own
//!   moderators' list, `POST /guilds/{id}/members-search`, a page at a
//!   time until it ends.
//! - Without, the gateway's Request Guild Members (op 8) by name. Discord
//!   won't list everyone to a user account (an empty query), and gives at
//!   most [`LIMIT`] members a query, so the names are searched breadth
//!   first: every first character ([`FIRST`], and any other a name seen
//!   starts with), and a query that comes back full is asked again one
//!   character longer, until none does. The member list's rows (op 37,
//!   stepping a range through the whole list) come first, and the members
//!   BACKCORD already knows of (message authors, voice channels) are in
//!   from the start.
//!
//! Each request waits [`EVERY`] after the one before ([`Pacer`]), well
//! under the 120 commands a minute Discord allows a gateway connection,
//! which everything else shares. A run stopped keeps its [`Harvest`], and
//! the next one carries on from it.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use serde_json::Value;

/// The most members Discord sends a user account for one query.
pub const LIMIT: usize = 100;
/// The rows of the member list asked for at a time.
pub const ROWS: usize = 100;
/// A members-search page.
pub const PAGE: usize = 1000;
/// The longest name Discord allows: no query is made longer.
const LONGEST: usize = 32;
/// The characters usernames are made of, each a first query.
pub const FIRST: &str = "abcdefghijklmnopqrstuvwxyz0123456789_.";
/// How long apart requests go: 40 a minute, a third of what Discord
/// allows a gateway connection, leaving the rest to everything else.
pub const EVERY: Duration = Duration::from_millis(1500);
/// How long to wait when Discord holds member requests back.
pub const HELD: Duration = Duration::from_secs(15);
/// How often a query is tried before it's given up.
const TRIES: u32 = 3;

/// A member found, with what an export keeps of them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub id: String,
    pub username: String,
    pub global_name: Option<String>,
    pub nick: Option<String>,
    pub bot: bool,
    pub roles: Vec<String>,
    /// When they joined, in Unix milliseconds.
    pub joined_at: Option<u64>,
}

impl Found {
    /// A member as Discord sends one: with `user`, `nick`, `roles` and
    /// `joined_at`, as op 8's chunks, the member list's rows and
    /// members-search's `member` give it.
    pub fn parse(member: &Value) -> Option<Self> {
        let user = &member["user"];
        let text = |value: &Value| {
            value
                .as_str()
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
        };
        Some(Self {
            id: user["id"].as_str()?.to_owned(),
            username: user["username"].as_str().unwrap_or_default().to_owned(),
            global_name: text(&user["global_name"]),
            nick: text(&member["nick"]),
            bot: user["bot"].as_bool().unwrap_or_default(),
            roles: member["roles"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|role| Some(role.as_str()?.to_owned()))
                .collect(),
            joined_at: member["joined_at"]
                .as_str()
                .and_then(crate::message::iso_ms),
        })
    }

    /// The name they show with: their nickname, else their display name,
    /// else their username, passing over one of which nothing shows.
    pub fn name(&self) -> &str {
        [self.nick.as_deref(), self.global_name.as_deref()]
            .into_iter()
            .flatten()
            .find(|name| !crate::ready::blank_name(name))
            .unwrap_or(&self.username)
    }

    /// Every name a query may match, lowercased.
    fn names(&self) -> impl Iterator<Item = String> + '_ {
        [
            Some(self.username.as_str()),
            self.global_name.as_deref(),
            self.nick.as_deref(),
        ]
        .into_iter()
        .flatten()
        .filter(|name| !name.is_empty())
        .map(str::to_lowercase)
    }
}

/// How far a collection got: what it found, and what's left to ask.
#[derive(Clone, Debug)]
pub struct Harvest {
    found: HashMap<String, Found>,
    /// Queries still to ask, breadth first, and every query ever queued.
    queue: VecDeque<String>,
    queued: HashSet<String>,
    /// Queries asked, and those given up after [`TRIES`].
    pub asked: usize,
    pub missed: usize,
    /// The member list's next row to ask for; none once it ended.
    rows_from: Option<usize>,
    /// Members-search: the last member of the last page (when they
    /// joined, their id), and whether it reached the end.
    after: Option<(u64, String)>,
    pub searched: bool,
    /// Whether members-search was refused, and names searched instead.
    pub by_name: bool,
    tries: u32,
}

impl Default for Harvest {
    fn default() -> Self {
        Self::new()
    }
}

impl Harvest {
    /// A collection from the start: every first character queued.
    pub fn new() -> Self {
        let mut harvest = Self {
            found: HashMap::new(),
            queue: VecDeque::new(),
            queued: HashSet::new(),
            asked: 0,
            missed: 0,
            rows_from: Some(0),
            after: None,
            searched: false,
            by_name: false,
            tries: 0,
        };
        for first in FIRST.chars() {
            harvest.enqueue(first.to_string());
        }
        harvest
    }

    fn enqueue(&mut self, query: String) {
        if self.queued.insert(query.clone()) {
            self.queue.push_back(query);
        }
    }

    /// Takes in a member, once; the first character of each of their
    /// names becomes a query too. Whether they're new.
    pub fn add(&mut self, member: Found) -> bool {
        let firsts: Vec<String> = member
            .names()
            .filter_map(|name| name.chars().next())
            .filter(|first| !first.is_whitespace() && !first.is_control())
            .map(|first| first.to_string())
            .collect();
        for first in firsts {
            self.enqueue(first);
        }
        match self.found.get_mut(&member.id) {
            // Kept, filled in by what's newer.
            Some(known) => {
                if !member.username.is_empty() {
                    *known = member;
                }
                false
            }
            None => {
                self.found.insert(member.id.clone(), member);
                true
            }
        }
    }

    /// The next query to ask, if any is left.
    pub fn next(&self) -> Option<&str> {
        self.queue.front().map(String::as_str)
    }

    /// Takes in the answer to `query`: its members, and when it came back
    /// full, the query one character longer, for each character that may
    /// follow (every one of [`FIRST`] and those the names found have).
    pub fn answered(&mut self, query: &str, members: Vec<Found>) {
        if self.next() == Some(query) {
            self.queue.pop_front();
        }
        self.asked += 1;
        self.tries = 0;
        let full = members.len() >= LIMIT;
        let length = query.chars().count();
        let mut follow: Vec<char> = Vec::new();
        if full && length < LONGEST {
            follow.extend(FIRST.chars());
            for member in &members {
                for name in member.names() {
                    if let Some(rest) = name.strip_prefix(query)
                        && let Some(next) = rest.chars().next()
                        && !follow.contains(&next)
                    {
                        follow.push(next);
                    }
                }
            }
        }
        for member in members {
            self.add(member);
        }
        for next in follow {
            self.enqueue(format!("{query}{next}"));
        }
    }

    /// `query` went unanswered: asked again later, or given up after
    /// [`TRIES`]. Whether it was given up.
    pub fn unanswered(&mut self, query: &str) -> bool {
        self.tries += 1;
        if self.tries < TRIES {
            return false;
        }
        self.tries = 0;
        if self.next() == Some(query) {
            self.queue.pop_front();
        }
        self.missed += 1;
        true
    }

    /// How many members were found.
    pub fn len(&self) -> usize {
        self.found.len()
    }

    pub fn is_empty(&self) -> bool {
        self.found.is_empty()
    }

    /// How many queries are left to ask.
    pub fn left(&self) -> usize {
        self.queue.len()
    }

    /// Whether nothing is left to ask.
    pub fn finished(&self) -> bool {
        self.searched || (self.rows_from.is_none() && self.queue.is_empty())
    }

    /// The members found, by name.
    pub fn members(&self) -> Vec<Found> {
        let mut members: Vec<Found> = self.found.values().cloned().collect();
        members.sort_by_cached_key(|member| (member.name().to_lowercase(), member.id.clone()));
        members
    }
}

/// Keeps requests [`EVERY`] apart.
#[derive(Debug)]
pub struct Pacer {
    every: Duration,
    next: Option<Instant>,
}

impl Pacer {
    pub fn new(every: Duration) -> Self {
        Self { every, next: None }
    }

    /// How long to wait at `now` before the next request may go; it's
    /// counted as gone then.
    pub fn wait(&mut self, now: Instant) -> Duration {
        let at = self.next.map_or(now, |next| next.max(now));
        self.next = Some(at + self.every);
        at - now
    }
}

/// What one query brought back.
#[derive(Debug)]
pub enum Asked {
    Found(Vec<Value>),
    /// Discord holds member requests back for now.
    Held,
    /// No answer came.
    Failed,
}

/// What a members-search page brought back.
#[derive(Debug)]
pub enum Page {
    /// Its members, as members-search's `members` give them.
    Found(Vec<Value>),
    /// Discord is still indexing the server: wait this long.
    Indexing(Duration),
    /// Refused, as without the permissions: names are searched instead.
    Refused,
}

/// Where a collection asks: the account's connection to Discord, or a
/// test's fake.
pub(crate) trait Source {
    /// The members whose names start with `query`, at most [`LIMIT`].
    async fn query(&mut self, query: &str) -> Asked;
    /// The member list's rows from `from`, [`ROWS`] of them; none when
    /// the list can't be asked for.
    async fn rows(&mut self, from: usize) -> Option<Vec<Value>>;
    /// A members-search page, after this member (when they joined, id).
    async fn page(&mut self, after: Option<&(u64, String)>) -> Page;
}

/// How a collection goes.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// The account may list members: members-search is asked first.
    pub moderator: bool,
    /// Between requests, and when Discord holds them back.
    pub every: Duration,
    pub held: Duration,
}

/// Collects into `harvest` until nothing is left to ask or `stop` is
/// set; `progress` hears how far it got after each request.
pub(crate) async fn run(
    source: &mut impl Source,
    harvest: &mut Harvest,
    options: Options,
    stop: &AtomicBool,
    progress: &(dyn Fn(&Harvest) + Send + Sync),
) {
    let mut pacer = Pacer::new(options.every);
    let stopped = || stop.load(Ordering::Relaxed);
    if options.moderator && !harvest.by_name {
        while !harvest.searched && !stopped() {
            pause(pacer.wait(Instant::now())).await;
            match source.page(harvest.after.as_ref()).await {
                Page::Found(found) => {
                    let last = found.len() < PAGE;
                    let mut new = 0;
                    for member in found
                        .iter()
                        .filter_map(|found| Found::parse(&found["member"]))
                    {
                        if let Some(joined) = member.joined_at {
                            harvest.after = Some((joined, member.id.clone()));
                        }
                        new += usize::from(harvest.add(member));
                    }
                    // The end, or a page that brought no one new.
                    harvest.searched = last || new == 0;
                }
                Page::Indexing(wait) => pause(wait).await,
                Page::Refused => harvest.by_name = true,
            }
            progress(harvest);
            if harvest.by_name {
                break;
            }
        }
        if harvest.searched || stopped() {
            return;
        }
    }
    harvest.by_name = true;
    while let Some(from) = harvest.rows_from {
        if stopped() {
            return;
        }
        pause(pacer.wait(Instant::now())).await;
        harvest.rows_from = match source.rows(from).await {
            Some(rows) => {
                let ended = rows.len() < ROWS;
                for member in rows.iter().filter_map(|row| Found::parse(&row["member"])) {
                    harvest.add(member);
                }
                (!ended).then_some(from + ROWS)
            }
            None => None,
        };
        progress(harvest);
    }
    while let Some(query) = harvest.next().map(str::to_owned) {
        if stopped() {
            return;
        }
        pause(pacer.wait(Instant::now())).await;
        match source.query(&query).await {
            Asked::Found(members) => {
                let members = members.iter().filter_map(Found::parse).collect();
                harvest.answered(&query, members);
            }
            // Not asked at all: no try of its own is spent. Discord's hold
            // ends, in five minutes at most.
            Asked::Held => pause(options.held).await,
            Asked::Failed => {
                harvest.unanswered(&query);
            }
        }
        progress(harvest);
    }
}

async fn pause(wait: Duration) {
    if !wait.is_zero() {
        tokio::time::sleep(wait).await;
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn found(id: usize, username: &str, nick: Option<&str>) -> Found {
        Found {
            id: id.to_string(),
            username: username.to_owned(),
            nick: nick.map(str::to_owned),
            ..Found::default()
        }
    }

    #[test]
    fn a_full_query_is_asked_again_one_character_longer() {
        let mut harvest = Harvest::new();
        assert_eq!(harvest.next(), Some("a"));
        assert_eq!(harvest.left(), FIRST.chars().count());
        // "a" comes back full: one of them is "aé…", a character
        // usernames haven't.
        let mut members: Vec<Found> = (0..LIMIT)
            .map(|n| found(n, &format!("ab{n}"), None))
            .collect();
        members[0].nick = Some("Aéro".into());
        harvest.answered("a", members);
        assert_eq!(harvest.len(), LIMIT);
        assert_eq!(harvest.next(), Some("b"), "breadth first");
        let queued: Vec<&String> = harvest.queue.iter().collect();
        assert!(queued.contains(&&"ab".to_owned()));
        assert!(queued.contains(&&"az".to_owned()));
        assert!(queued.contains(&&"a.".to_owned()));
        assert!(queued.contains(&&"aé".to_owned()), "what the names have");
        assert_eq!(
            harvest.left(),
            FIRST.chars().count() - 1 + FIRST.chars().count() + 1
        );

        // A query that isn't full isn't split.
        harvest.answered("b", vec![found(500, "bob", None)]);
        assert!(!harvest.queue.iter().any(|query| query.starts_with("b")));
    }

    #[test]
    fn members_are_kept_once_and_their_first_characters_asked() {
        let mut harvest = Harvest::new();
        assert!(harvest.add(found(1, "ann", Some("Ünï"))));
        assert!(!harvest.add(found(1, "ann", None)), "the same id");
        assert_eq!(harvest.len(), 1);
        assert!(
            harvest.queue.contains(&"ü".to_owned()),
            "a first character seen"
        );
        // Answers bring the same people back.
        harvest.answered("a", vec![found(1, "ann", None), found(2, "amy", None)]);
        harvest.answered("a", vec![found(2, "amy", None)]);
        assert_eq!(harvest.len(), 2);
        assert_eq!(
            harvest
                .members()
                .iter()
                .map(Found::name)
                .collect::<Vec<_>>(),
            ["amy", "ann"]
        );
    }

    #[test]
    fn refining_ends() {
        // Every query of "a"s alone comes back full, for ever: the
        // queries still stop at the longest name.
        let mut harvest = Harvest::new();
        let mut asked = 0;
        while let Some(query) = harvest.next().map(str::to_owned) {
            asked += 1;
            assert!(asked < 10_000, "it ends");
            assert!(query.chars().count() <= LONGEST);
            let members = if query.chars().all(|c| c == 'a') {
                (0..LIMIT).map(|n| found(n, &query, None)).collect()
            } else {
                Vec::new()
            };
            harvest.answered(&query, members);
        }
        assert!(harvest.queued.contains(&"a".repeat(LONGEST)));
        assert!(!harvest.queued.contains(&"a".repeat(LONGEST + 1)));
        harvest.rows_from = None;
        assert!(harvest.finished());
    }

    #[test]
    fn an_unanswered_query_is_tried_again_then_given_up() {
        let mut harvest = Harvest::new();
        assert!(!harvest.unanswered("a"));
        assert!(!harvest.unanswered("a"));
        assert_eq!(harvest.next(), Some("a"));
        assert!(harvest.unanswered("a"));
        assert_eq!(harvest.next(), Some("b"));
        assert_eq!(harvest.missed, 1);
    }

    #[test]
    fn the_pacer_keeps_requests_apart() {
        let every = Duration::from_millis(1500);
        let mut pacer = Pacer::new(every);
        let start = Instant::now();
        assert_eq!(pacer.wait(start), Duration::ZERO, "the first goes at once");
        assert_eq!(pacer.wait(start), every);
        assert_eq!(
            pacer.wait(start + Duration::from_millis(500)),
            Duration::from_millis(2500)
        );
        // After a quiet while, at once again.
        assert_eq!(pacer.wait(start + Duration::from_secs(60)), Duration::ZERO);
        // In a minute, at most 41 go: well under Discord's 120.
        let mut pacer = Pacer::new(EVERY);
        let mut at = Duration::ZERO;
        let mut sent = 0;
        while at < Duration::from_secs(60) {
            sent += 1;
            at += pacer.wait(start + at);
        }
        assert!(sent <= 41, "{sent}");
    }

    #[test]
    fn parses_a_member() {
        let member = json!({
            "user": {"id": "5", "username": "eve", "global_name": "Eve", "bot": false},
            "nick": "", "roles": ["7"], "joined_at": "2024-01-01T00:00:00+00:00"
        });
        let found = Found::parse(&member).unwrap();
        assert_eq!(found.name(), "Eve");
        assert_eq!(found.nick, None);
        let blank = Found {
            nick: Some("\u{3164}".into()),
            ..found.clone()
        };
        assert_eq!(blank.name(), "Eve");
        assert_eq!(found.roles, ["7"]);
        assert_eq!(found.joined_at, Some(1_704_067_200_000));
        assert_eq!(Found::parse(&json!({"user": {}})), None);
    }

    /// A server whose op 8 gives at most [`LIMIT`] members a query, its
    /// member list only the first few hundred, and members-search
    /// everyone to a moderator.
    struct FakeServer {
        members: Vec<Value>,
        listed: usize,
        moderator: bool,
        queries: usize,
        held: usize,
    }

    impl FakeServer {
        fn new(count: usize) -> Self {
            // Names from a fixed shuffle of the username characters, some
            // sharing long beginnings, one with a name no first character
            // reaches but the member list shows.
            let alphabet: Vec<char> = FIRST.chars().collect();
            let mut seed: u64 = 7;
            let mut next = || {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                (seed >> 33) as usize
            };
            let members = (0..count)
                .map(|n| {
                    let length = 3 + next() % 10;
                    let mut name: String = if n % 5 == 0 {
                        "the".into()
                    } else {
                        String::new()
                    };
                    for _ in 0..length {
                        name.push(alphabet[next() % alphabet.len()]);
                    }
                    let nick = if n == 7 {
                        name = "Ωmega".into();
                        json!("Omega")
                    } else if n % 3 == 0 {
                        json!(format!("Nick{n}"))
                    } else {
                        json!(null)
                    };
                    json!({
                        "user": {"id": (1000 + n).to_string(), "username": name},
                        "nick": nick,
                        "roles": [],
                        "joined_at": format!("2024-01-01T00:{:02}:{:02}+00:00", n / 60 % 60, n % 60),
                    })
                })
                .collect();
            Self {
                members,
                listed: 300,
                moderator: false,
                queries: 0,
                held: 1,
            }
        }
    }

    impl Source for FakeServer {
        async fn query(&mut self, query: &str) -> Asked {
            assert!(!query.is_empty(), "users can't ask for everyone");
            self.queries += 1;
            if self.held > 0 {
                self.held -= 1;
                return Asked::Held;
            }
            let matches = |name: &Value| {
                name.as_str()
                    .is_some_and(|name| name.to_lowercase().starts_with(query))
            };
            Asked::Found(
                self.members
                    .iter()
                    .filter(|member| {
                        matches(&member["user"]["username"]) || matches(&member["nick"])
                    })
                    .take(LIMIT)
                    .cloned()
                    .collect(),
            )
        }

        async fn rows(&mut self, from: usize) -> Option<Vec<Value>> {
            let end = (from + ROWS).min(self.listed);
            // The list shows them in reverse, so the odd name is in it.
            Some(
                self.members
                    .iter()
                    .rev()
                    .take(end)
                    .skip(from)
                    .map(|member| json!({"member": member}))
                    .collect(),
            )
        }

        async fn page(&mut self, after: Option<&(u64, String)>) -> Page {
            if !self.moderator {
                return Page::Refused;
            }
            let start = after.map_or(0, |(_, id)| id.parse::<usize>().unwrap() - 1000 + 1);
            Page::Found(
                self.members
                    .iter()
                    .skip(start)
                    .take(PAGE)
                    .map(|member| json!({"member": member}))
                    .collect(),
            )
        }
    }

    fn options(moderator: bool) -> Options {
        Options {
            moderator,
            every: Duration::ZERO,
            held: Duration::ZERO,
        }
    }

    #[tokio::test]
    async fn finds_every_member_by_name_a_hundred_at_a_time() {
        let mut server = FakeServer::new(1500);
        server.listed = 1500;
        let mut harvest = Harvest::new();
        let stop = AtomicBool::new(false);
        // The list isn't walked this time: only names.
        harvest.rows_from = None;
        run(&mut server, &mut harvest, options(true), &stop, &|_| {}).await;
        assert!(harvest.by_name, "members-search refused");
        assert!(harvest.finished());
        let ids: HashSet<String> = harvest.members().into_iter().map(|m| m.id).collect();
        assert_eq!(ids.len(), 1500, "every member, once");
        assert!(ids.contains("1007"), "Ωmega, by their nickname");
        assert_eq!(harvest.missed, 0);
        assert!(server.queries > FIRST.len(), "full queries were split");
    }

    /// Discord asking to wait, five times over, lost the query waiting.
    #[tokio::test]
    async fn a_long_hold_loses_no_query() {
        let mut server = FakeServer::new(40);
        server.held = 5;
        let mut harvest = Harvest::new();
        harvest.rows_from = None;
        let stop = AtomicBool::new(false);
        run(&mut server, &mut harvest, options(true), &stop, &|_| {}).await;
        assert_eq!(harvest.missed, 0);
        assert_eq!(harvest.len(), 40);
    }

    #[tokio::test]
    async fn the_member_list_shows_names_no_first_character_reaches() {
        let mut server = FakeServer::new(40);
        // Ωmega has no nickname here: only the list shows them.
        server.members[7]["nick"] = json!(null);
        let mut harvest = Harvest::new();
        let stop = AtomicBool::new(false);
        run(&mut server, &mut harvest, options(false), &stop, &|_| {}).await;
        assert_eq!(harvest.len(), 40);
        assert!(
            harvest.queued.contains("ω"),
            "its first character asked too"
        );
    }

    #[tokio::test]
    async fn stops_and_carries_on_where_it_stopped() {
        let mut server = FakeServer::new(1500);
        let mut harvest = Harvest::new();
        let stop = AtomicBool::new(false);
        let seen = std::sync::Mutex::new(0);
        run(
            &mut server,
            &mut harvest,
            options(false),
            &stop,
            &|harvest| {
                let mut seen = seen.lock().unwrap();
                *seen += 1;
                if *seen == 10 {
                    stop.store(true, Ordering::Relaxed);
                }
                assert!(harvest.len() <= 1500);
            },
        )
        .await;
        assert!(!harvest.finished());
        let asked = harvest.asked;
        stop.store(false, Ordering::Relaxed);
        run(&mut server, &mut harvest, options(false), &stop, &|_| {}).await;
        assert!(harvest.finished());
        assert!(harvest.asked > asked);
        assert_eq!(harvest.len(), 1500);
    }

    #[tokio::test]
    async fn a_moderator_pages_through_members_search() {
        let mut server = FakeServer::new(2500);
        server.moderator = true;
        let mut harvest = Harvest::new();
        let stop = AtomicBool::new(false);
        run(&mut server, &mut harvest, options(true), &stop, &|_| {}).await;
        assert!(harvest.searched && !harvest.by_name);
        assert_eq!(harvest.len(), 2500);
        assert_eq!(server.queries, 0, "no names searched");
    }
}
