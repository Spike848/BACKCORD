//! Places to go, searched as Discord's clients search them: where a
//! message may be forwarded, in the order Discord's Forward To dialog lists
//! them, and where the quick switcher goes. With nothing searched for,
//! Forward To lists those chosen, and both then list the conversations
//! opened lately, then those this account uses most as Discord's clients
//! count it, fifteen at most, without the message's own conversation or the
//! one open. A search ranks every place by how well its name matches,
//! raised by how much it's used, and ties by name. A Matrix message's
//! Forward To lists its rooms as the sidebar does, those whose name holds
//! the search.

use std::{
    cell::{OnceCell, RefCell},
    collections::{HashMap, HashSet},
    sync::Arc,
};

use super::{AppState, Application, Effect, PlacesUsed};
use crate::chat::{
    ChatRoom, ChatServer, Command, DiscordCommand, Friend, PlaceUses, SwitcherPerson,
};
use crate::discord;
use crate::name_search::{self, EXACT, JOINED, LETTERS, PREFIX, WITHIN, WORD, WORDS};
use crate::network::Network;

/// The most places listed before a search.
const LISTED: usize = 15;
/// The conversations opened lately that are listed, and that are kept.
const VISITED: usize = 8;
const VISITED_KEPT: usize = 16;
/// The most places the quick switcher lists for a search.
const FOUND: usize = 50;
/// What a person's id starts with among the quick switcher's places, as
/// [`Action::SwitchTo`](super::Action::SwitchTo) is given it.
pub const SWITCHER_PERSON: &str = "discord-person:";
/// What [`Action::SwitchTo`](super::Action::SwitchTo) is given for the
/// Discord link pasted in the quick switcher: where
/// [`AppState::switcher_link`] goes.
pub const SWITCHER_LINK: &str = "discord-link";
/// The most places each of the quick switcher's sections lists before a
/// search, besides Previous Channels.
const SECTION: usize = 10;
/// The fewest letters a search for people looks across servers for: from
/// the first, as Discord's quick switcher.
const PEOPLE_FROM: usize = 1;
/// The most used places that count, and the uses of each kept.
const FREQUENT: usize = 100;
const SAMPLES: usize = 10;
/// The emoji Discord's client keeps as frequently used.
const FREQUENT_EMOJIS: usize = 42;
const DAY_MS: i64 = 86_400_000;

impl PlacesUsed {
    /// The conversations opened this session, the latest first.
    pub fn visited(&self) -> &[String] {
        &self.visited
    }

    /// Asks for Discord's counts once, the first time a Discord message is
    /// forwarded or the quick switcher opens.
    pub(super) fn ask(&mut self) -> bool {
        let ask = !self.fresh && !self.asked;
        self.asked |= ask;
        ask
    }

    /// Counts a conversation opened at `now`: any as opened lately, and a
    /// Discord one for Discord's counts too.
    pub(super) fn visit(&mut self, room: &str, now: u64) {
        self.visited.retain(|id| id != room);
        self.visited.insert(0, room.to_owned());
        self.visited.truncate(VISITED_KEPT);
        self.changes += 1;
        let Some((_, channel)) = discord::parse_room(room) else {
            return;
        };
        self.pending.push((channel.to_owned(), now));
        track(&mut self.uses, channel, now);
    }

    /// Takes Discord's counts in place of the old, with this session's uses
    /// added again, as Discord's client does until it saves its own.
    pub(super) fn came(&mut self, result: Result<Vec<(String, PlaceUses)>, String>) {
        self.asked = false;
        match result {
            Ok(places) => {
                self.fresh = true;
                self.changes += 1;
                self.uses = places.into_iter().collect();
                for (id, at) in &self.pending {
                    track(&mut self.uses, id, *at);
                }
            }
            Err(error) => tracing::debug!(%error, "could not fetch the places used"),
        }
    }

    /// Counts the changes to what ranks places, so a client can tell when
    /// its list of them is out of date.
    pub fn changes(&self) -> u64 {
        self.changes
    }

    /// The most used places' frecency at `now`, as Discord's client works it
    /// out, by channel id; and the highest.
    fn frequent(&self, now: u64) -> (HashMap<&str, u32>, u32) {
        let mut ranked: Vec<(&str, u32)> = self
            .uses
            .iter()
            .map(|(id, uses)| (id.as_str(), frecency(uses, now)))
            .filter(|(_, frecency)| *frecency > 0)
            .collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        ranked.truncate(FREQUENT);
        let highest = ranked.first().map_or(0, |(_, frecency)| *frecency);
        (ranked.into_iter().collect(), highest)
    }
}

/// Adds a use of `id` at `at`, keeping the latest [`SAMPLES`].
pub(super) fn track(uses: &mut HashMap<String, PlaceUses>, id: &str, at: u64) {
    let place = uses.entry(id.to_owned()).or_default();
    place.total += 1;
    let after = place.recent.partition_point(|used| *used <= at);
    place.recent.insert(after, at);
    let over = place.recent.len().saturating_sub(SAMPLES);
    place.recent.drain(..over);
}

/// What a use counts for by its age, as Discord's client weighs it.
fn weight(days: i64) -> u32 {
    match days {
        0 => 100,
        1 => 70,
        2..=3 => 50,
        4..=6 => 30,
        7.. => 10,
        _ => 1,
    }
}

/// What a use of an emoji counts for by its age: Discord's client weighs
/// these otherwise than places.
fn emoji_weight(days: i64) -> u32 {
    match days {
        ..=3 => 100,
        4..=15 => 70,
        16..=30 => 50,
        31..=45 => 30,
        46..=80 => 10,
        _ => 1,
    }
}

/// A place's frecency: its uses in all, scaled by how recent the latest were;
/// none for a place not used lately.
pub(super) fn frecency(uses: &PlaceUses, now: u64) -> u32 {
    frecency_by(weight, uses, now)
}

fn frecency_by(weight: fn(i64) -> u32, uses: &PlaceUses, now: u64) -> u32 {
    let score: u32 = uses
        .recent
        .iter()
        .take(SAMPLES)
        .map(|at| weight((now as i64 - *at as i64) / DAY_MS))
        .sum();
    if score == 0 {
        return 0;
    }
    (u64::from(uses.total) * u64::from(score)).div_ceil(uses.recent.len() as u64) as u32
}

/// `used`'s emoji as Discord's client ranks them, the most used lately first,
/// and as many as it keeps.
pub(super) fn rank_emojis(used: Vec<(String, PlaceUses)>, now: u64) -> Vec<String> {
    let mut ranked: Vec<(String, u32)> = used
        .into_iter()
        .map(|(name, uses)| {
            let frecency = frecency_by(emoji_weight, &uses, now);
            (name, frecency)
        })
        .filter(|(_, frecency)| *frecency > 0)
        .collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    ranked.truncate(FREQUENT_EMOJIS);
    ranked.into_iter().map(|(name, _)| name).collect()
}

/// `text` as a search compares it: see [`name_search::fold`].
fn fold(text: &str) -> String {
    name_search::fold(text)
}

/// How well `name` matches `query`, both folded, as Discord's search
/// scores a channel or group: the whole name, its start, a word's start,
/// within it, each word within it, its letters in order. A channel's
/// dashes match spaces, as folding makes them.
fn name_score(name: &str, query: &str) -> u32 {
    name_search::score(name, query)
}

/// How well a person's `name` matches `query`, both folded, as Discord's
/// search scores people: by its start most, then a word's start, within
/// it, and its letters in order.
fn person_score(name: &str, query: &str) -> u32 {
    match name_search::score(name, query) {
        EXACT | PREFIX => 10,
        WORD => 7,
        WITHIN => 4,
        JOINED | WORDS => 3,
        LETTERS => 1,
        _ => 0,
    }
}

/// The Discord channel a room is.
fn channel(room: &ChatRoom) -> Option<&str> {
    discord::parse_room(&room.id).map(|(_, channel)| channel)
}

/// A place the quick switcher goes to: a conversation, a server, or
/// someone on Discord without a DM listed, whose DM opens: found by
/// Discord's search, or a friend this account knows already, found as the
/// search is typed.
#[derive(Clone, Copy)]
pub enum Place<'a> {
    Room(&'a ChatRoom),
    Server(&'a ChatServer),
    Person(&'a SwitcherPerson),
    Friend(&'a Friend),
}

impl Place<'_> {
    pub fn name(&self) -> &str {
        match self {
            Place::Room(room) => &room.name,
            Place::Server(server) => &server.name,
            Place::Person(person) => &person.name,
            Place::Friend(friend) => &friend.name,
        }
    }
}

/// A section of the quick switcher's list before a search, as Discord's
/// names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwitcherSection {
    /// The conversations opened lately, then those used most.
    Previous,
    /// Those with a draft written and not sent.
    Drafts,
    /// Those whose unread messages mention this account.
    Mentions,
    /// The rest of those with unread messages, unless muted.
    Unread,
}

impl SwitcherSection {
    /// Its heading, as Discord's quick switcher shows it.
    pub fn heading(self) -> &'static str {
        match self {
            SwitcherSection::Previous => "PREVIOUS CHANNELS",
            SwitcherSection::Drafts => "DRAFTS",
            SwitcherSection::Mentions => "MENTIONS",
            SwitcherSection::Unread => "UNREAD CHANNELS",
        }
    }
}

/// One of Discord's links pasted in the quick switcher, and where it goes,
/// as Discord's quick switcher offers it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SwitcherLink {
    /// Go to message: its room, and its timeline item.
    Message { room: String, item: String },
    /// Open invite, by its code.
    Invite(String),
    /// Go to link: a channel, by its room id.
    Channel(String),
    /// Go to link: a server, by its id.
    Server(String),
    /// A message, channel or server this account can't open here.
    NoAccess,
}

/// What a search looks for, by the character it starts with.
#[derive(Clone, Copy)]
enum Only {
    Everything,
    /// `@`: people.
    People,
    /// `#` in Forward To: channels.
    Channels,
    /// `#` in the quick switcher: text channels.
    Text,
    /// `!`: voice channels.
    Voice,
    /// `*`: servers.
    Servers,
}

impl Only {
    /// What `query` looks for, and the rest of it. Forward To knows `@` and
    /// `#`, and the quick switcher `!` and `*` too, as Discord's do.
    fn of(query: &str, switcher: bool) -> (Self, &str) {
        let only = match query.chars().next() {
            Some('@') => Only::People,
            Some('#') if switcher => Only::Text,
            Some('#') => Only::Channels,
            Some('!') if switcher => Only::Voice,
            Some('*') if switcher => Only::Servers,
            _ => return (Only::Everything, query),
        };
        (only, query[1..].trim_start())
    }
}

/// Ranks places by name and by how much this account uses them.
struct Ranking<'a> {
    state: &'a AppState,
    /// The most used places' frecency, by Discord id, and the highest.
    frequent: HashMap<&'a str, u32>,
    highest: u32,
    /// The conversations opened lately, the latest first, by room id.
    visited: HashMap<&'a str, usize>,
    /// Discord friends, and the people Discord's search found, by user id.
    friends: HashSet<&'a str>,
    found: HashMap<&'a str, &'a SwitcherPerson>,
    /// The servers' names folded, and each Discord server's place in
    /// [`AppState::servers`] by its guild id, made the first time a search
    /// needs them.
    server_names: OnceCell<Vec<String>>,
    guilds: OnceCell<HashMap<&'a str, usize>>,
    /// A name folded, reused from one place to the next.
    folded: RefCell<String>,
    /// The search as typed, in lower case, when folding leaves nothing of it:
    /// an emoji or a sign alone.
    sign: Option<String>,
}

impl<'a> Ranking<'a> {
    fn new(state: &'a AppState) -> Self {
        let (frequent, highest) = state.places_used.frequent(crate::clock::now_ms());
        Self {
            state,
            frequent,
            highest,
            visited: state
                .places_used
                .visited
                .iter()
                .enumerate()
                .map(|(at, id)| (id.as_str(), at))
                .collect(),
            friends: state.discord_friends.iter().map(String::as_str).collect(),
            found: state
                .switcher_people
                .iter()
                .map(|person| (person.id.as_str(), person))
                .collect(),
            server_names: OnceCell::new(),
            guilds: OnceCell::new(),
            folded: RefCell::new(String::new()),
            sign: None,
        }
    }

    /// `typed` folded, for this ranking to search for. An emoji alone folds
    /// to nothing, which every name starts with: it's looked for as it is.
    fn search(&mut self, typed: &str) -> String {
        let query = fold(typed);
        self.sign = (query.is_empty() && !typed.is_empty()).then(|| typed.to_lowercase());
        query
    }

    /// What using the Discord server or channel `id` raises a score by: up
    /// to twice for the most used.
    fn boost(&self, id: Option<&str>) -> f64 {
        let used = id.and_then(|id| self.frequent.get(id));
        1.0 + used.map_or(0.0, |used| {
            f64::from(*used) / f64::from(self.highest.max(1))
        })
    }

    /// What a conversation's state raises its score by, as Discord's
    /// switcher favours them: opened lately, the latest most, and its
    /// mentions or unread messages.
    fn lately(&self, room: &ChatRoom) -> f64 {
        let opened = self
            .visited
            .get(room.id.as_str())
            .map_or(0.0, |at| 0.3 * (1.0 - *at as f64 / VISITED_KEPT as f64));
        let unread = if room.mentions > 0 {
            0.2
        } else if room.unread > 0 && !room.muted {
            0.05
        } else {
            0.0
        };
        opened + unread
    }

    /// `name` folded, scored by `score` against `query`, without allocating.
    fn folded(&self, name: &str, query: &str, score: fn(&str, &str) -> u32) -> u32 {
        if let Some(sign) = &self.sign {
            let holds = name.to_lowercase().contains(sign.as_str());
            return if holds { score("", "") } else { 0 };
        }
        let mut folded = self.folded.borrow_mut();
        name_search::fold_into(name, &mut folded);
        score(&folded, query)
    }

    /// Those listed with nothing searched for: `first`, then the
    /// conversations opened lately, then those used most.
    fn unsearched<'b>(
        &self,
        places: impl Iterator<Item = &'b ChatRoom>,
        first: &[&str],
    ) -> Vec<&'b ChatRoom> {
        let places: Vec<&ChatRoom> = places.collect();
        let visited: Vec<&str> = self
            .state
            .places_used
            .visited
            .iter()
            .map(String::as_str)
            .filter(|id| !first.contains(id) && places.iter().any(|room| room.id == *id))
            .take(VISITED)
            .collect();
        let mut listed: Vec<(usize, &ChatRoom)> = places
            .into_iter()
            .filter_map(|room| {
                let at = first
                    .iter()
                    .position(|id| *id == room.id)
                    .or_else(|| {
                        let at = visited.iter().position(|id| *id == room.id);
                        at.map(|at| first.len() + at)
                    })
                    .or_else(|| {
                        let used = *self.frequent.get(channel(room)?)?;
                        Some(usize::MAX - used as usize)
                    })?;
                Some((at, room))
            })
            .collect();
        listed.sort_by_key(|(at, _)| *at);
        listed
            .into_iter()
            .take(LISTED)
            .map(|(_, room)| room)
            .collect()
    }

    /// How well a conversation matches `query`, folded; not at all if it
    /// isn't what the search looks for.
    fn room(&self, room: &ChatRoom, only: Only, query: &str) -> f64 {
        let person = room.person.as_deref().filter(|_| room.direct);
        let wanted = match only {
            Only::Everything => true,
            Only::People => person.is_some(),
            Only::Channels => !room.direct,
            Only::Text => !room.direct && !room.voice,
            Only::Voice => !room.direct && room.voice,
            Only::Servers => false,
        };
        if !wanted {
            return 0.0;
        }
        let (score, boost) = match person {
            Some(person) => {
                // Their username counts as their name does, as Discord's:
                // the search for people knows it.
                let mut score = self.folded(&room.name, query, person_score);
                if score < 10
                    && let Some(username) = self
                        .found
                        .get(person)
                        .and_then(|found| found.username.as_deref())
                {
                    score = score.max(self.folded(username, query, person_score));
                }
                // People get more for being friends, and for a DM.
                let friend = self.friends.contains(person);
                (score, if friend { 0.3 } else { 0.1 })
            }
            None if room.direct => (self.folded(&room.name, query, name_score), 0.0),
            None => {
                let score = match self.folded(&room.name, query, name_score) {
                    // A channel's server's name may hold words of it too.
                    0 if query.contains(' ') && self.in_server(room, query) => WORDS,
                    score => score,
                };
                (score, 0.0)
            }
        };
        // Only what matched is weighed by its use.
        if score == 0 {
            return 0.0;
        }
        f64::from(score) * (self.boost(channel(room)) + self.lately(room) + boost)
    }

    /// Each word of `query` is in the channel's name or its server's.
    fn in_server(&self, room: &ChatRoom, query: &str) -> bool {
        let servers = &self.state.servers;
        let guilds = self.guilds.get_or_init(|| {
            servers
                .iter()
                .enumerate()
                .filter_map(|(at, server)| Some((server.id.strip_prefix(discord::PREFIX)?, at)))
                .collect()
        });
        // A Discord channel's server by the guild its id names, checked;
        // else by looking for it.
        let at = discord::parse_room(&room.id)
            .and_then(|(guild, _)| guilds.get(guild).copied())
            .filter(|at| servers[*at].channels.contains(&room.id))
            .or_else(|| self.state.server_at(&room.id));
        let Some(at) = at else {
            return false;
        };
        let names = self
            .server_names
            .get_or_init(|| servers.iter().map(|server| fold(&server.name)).collect());
        let server = &names[at];
        let mut name = self.folded.borrow_mut();
        name_search::fold_into(&room.name, &mut name);
        query
            .split(' ')
            .all(|word| name.contains(word) || server.contains(word))
    }

    /// How well someone found on Discord matches `query`, folded: by their
    /// name or username, or found in a server by a nickname. A little
    /// below a DM with them as good, which is listed first. `found_for`:
    /// the people were found for this very search, so those matching by a
    /// nickname alone still count.
    fn person(&self, person: &SwitcherPerson, only: Only, query: &str, found_for: bool) -> f64 {
        if !matches!(only, Only::Everything | Only::People) {
            return 0.0;
        }
        let username = person.username.as_deref().unwrap_or_default();
        let score = self
            .folded(&person.name, query, person_score)
            .max(self.folded(username, query, person_score));
        let score = match score {
            0 if found_for && person.server.is_some() => 5,
            score => score,
        };
        f64::from(score) * if person.friend { 1.2 } else { 1.0 }
    }

    /// How well a friend with no DM listed matches `query`, folded: by the
    /// name this account knows them by, or the one they gave themselves; as
    /// a friend Discord found would.
    fn friend(&self, friend: &Friend, only: Only, query: &str) -> f64 {
        if !matches!(only, Only::Everything | Only::People) {
            return 0.0;
        }
        let mut score = self.folded(&friend.name, query, person_score);
        if let Some(nickname) = friend.nickname.as_deref() {
            score = score.max(self.folded(nickname, query, person_score));
        }
        f64::from(score) * 1.2
    }

    /// How well a server matches `query`, folded.
    fn server(&self, server: &ChatServer, query: &str) -> f64 {
        let score = self.folded(&server.name, query, name_score);
        f64::from(score) * self.boost(server.id.strip_prefix(discord::PREFIX))
    }
}

/// `name`'s letters in lower case, for ordering without allocating.
fn lower(name: &str) -> impl Iterator<Item = char> + '_ {
    name.chars().flat_map(char::to_lowercase)
}

/// The places that matched, the best first, and those as good by `name`
/// regardless of case; `keep` at most. Only those kept are put in order:
/// the rest are left behind as they're found.
fn found<T>(
    scored: impl Iterator<Item = (f64, T)>,
    name: impl Fn(&T) -> &str,
    keep: usize,
) -> Vec<T> {
    let mut found: Vec<(f64, usize, T)> = scored
        .enumerate()
        .filter(|(_, (score, _))| *score > 0.0)
        .map(|(at, (score, place))| (score, at, place))
        .collect();
    // As found, among those as good and named alike.
    let order = |a: &(f64, usize, T), b: &(f64, usize, T)| {
        b.0.total_cmp(&a.0)
            .then_with(|| lower(name(&a.2)).cmp(lower(name(&b.2))))
            .then(a.1.cmp(&b.1))
    };
    if keep == 0 {
        return Vec::new();
    }
    if found.len() > keep {
        found.select_nth_unstable_by(keep - 1, order);
        found.truncate(keep);
    }
    found.sort_unstable_by(order);
    found.into_iter().map(|(_, _, place)| place).collect()
}

impl Application {
    /// The quick switcher's search: and with enough of a name for someone,
    /// Discord is asked for them, in every server in common too.
    pub(super) fn search_switcher(&mut self, query: String) -> Vec<Effect> {
        let Some(switcher) = &mut self.state.switcher else {
            return vec![];
        };
        *switcher = query;
        // A link pasted goes where it names, not to a search for people;
        // a search starting with `>` is the window's command palette.
        if switcher.trim_start().starts_with('>') || self.state.switcher_link().is_some() {
            return vec![];
        }
        let (only, name) = self.state.switcher_search();
        let people =
            matches!(only, Only::Everything | Only::People) && name.chars().count() >= PEOPLE_FROM;
        if !people || !self.state.discord_linked || self.state.preview {
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::SwitcherPeople { query: name },
        ))]
    }

    /// People found for the quick switcher, while its search still holds
    /// what they were found for.
    pub(super) fn switcher_people_came(&mut self, query: &str, people: Vec<SwitcherPerson>) {
        if self.state.switcher.is_none() {
            return;
        }
        let (_, name) = self.state.switcher_search();
        if !name.starts_with(&query.to_lowercase()) {
            return;
        }
        self.state.switcher_people = people;
        self.state.switcher_people_for = query.to_lowercase();
        self.state.switcher_found += 1;
    }

    /// Goes where the link pasted in the quick switcher names.
    pub(super) fn follow_switcher_link(&mut self, link: SwitcherLink) -> Vec<Effect> {
        match link {
            SwitcherLink::Message { room, item } => self.jump_in_room(room, item),
            SwitcherLink::Invite(code) => self.dispatch(super::Action::OpenInviteLink(code)),
            SwitcherLink::Channel(room) => self.dispatch(super::Action::Open(room)),
            SwitcherLink::Server(server) => self.navigate(super::Navigation::Server(server)),
            SwitcherLink::NoAccess => vec![],
        }
    }

    /// Asks for the drafts Discord's rooms keep on disk, for the quick
    /// switcher's Drafts: once, as those written later are the core's
    /// already.
    pub(super) fn ask_drafts(&mut self) -> Vec<Effect> {
        if self.state.preview || !self.state.discord_linked || self.state.switcher_drafts {
            return vec![];
        }
        self.state.switcher_drafts = true;
        vec![Effect::Backend(Command::Discord(DiscordCommand::Drafts))]
    }

    /// Asks for Discord's counts of the places this account uses, the first
    /// time they rank places.
    pub(super) fn ask_places_used(&mut self) -> Vec<Effect> {
        if self.state.preview || !self.state.places_used.ask() {
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::PlacesUsed,
        ))]
    }
}

impl AppState {
    /// What the switcher's search looks for, and the name in it, in lower
    /// case.
    fn switcher_search(&self) -> (Only, String) {
        let lower = self
            .switcher
            .as_deref()
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        let (only, name) = Only::of(&lower, true);
        (only, name.to_owned())
    }

    /// The place in [`Self::servers`] of the server `room` is a channel
    /// of: a Discord channel's by the server its id names, without looking
    /// through every server's channels.
    pub(crate) fn server_at(&self, room: &str) -> Option<usize> {
        let in_it = |server: &ChatServer| server.channels.iter().any(|channel| channel == room);
        if let Some((guild, _)) = discord::parse_room(room) {
            return self.servers.iter().position(|server| {
                server.id.strip_prefix(discord::PREFIX) == Some(guild) && in_it(server)
            });
        }
        self.servers.iter().position(|server| in_it(server))
    }

    /// The server `room` is a channel of.
    pub fn server_of(&self, room: &str) -> Option<&ChatServer> {
        self.server_at(room).map(|at| self.servers[at].as_ref())
    }

    /// The Discord link the quick switcher's search is, when it's one of a
    /// message, an invite, a channel or a server: with or without its
    /// `https://`, from discord.com, its PTB and Canary, discordapp.com or
    /// discord.gg. One to a place this account can't open says so; an
    /// invite while Discord is offline isn't one.
    #[cfg(feature = "discord")]
    pub fn switcher_link(&self) -> Option<SwitcherLink> {
        use discord::DiscordRoute;
        let query = self.switcher.as_deref()?.trim();
        if query.is_empty() || query.contains(char::is_whitespace) {
            return None;
        }
        let route = discord::discord_route(query).or_else(|| {
            if query.contains("://") {
                return None;
            }
            discord::discord_route(&format!("https://{query}"))
        })?;
        let opens = self.opens_discord_route(&route);
        Some(match route {
            DiscordRoute::Invite { code } if opens => SwitcherLink::Invite(code),
            DiscordRoute::Message { .. }
            | DiscordRoute::Channel { .. }
            | DiscordRoute::Server { .. }
                if !opens =>
            {
                SwitcherLink::NoAccess
            }
            DiscordRoute::Message {
                guild,
                channel,
                message,
            } => SwitcherLink::Message {
                room: discord::room_id(&guild, &channel),
                item: format!("d:{message}"),
            },
            DiscordRoute::Channel { guild, channel } => {
                SwitcherLink::Channel(discord::room_id(&guild, &channel))
            }
            DiscordRoute::Server { guild } => SwitcherLink::Server(discord::server_id(&guild)),
            _ => return None,
        })
    }

    /// Without Discord, no link is one.
    #[cfg(not(feature = "discord"))]
    pub fn switcher_link(&self) -> Option<SwitcherLink> {
        None
    }

    /// The quick switcher's list before a search, by section: Previous
    /// Channels, the conversations opened lately but the one open, then
    /// those used most; then those with a draft, those that mention this
    /// account and those unread, as Discord's lists them, but the one open.
    /// Conversations this account may not read stay out, and so do message
    /// requests, as the DM list leaves them out.
    pub fn switcher_sections(&self) -> Vec<(SwitcherSection, Place<'_>)> {
        if self.switcher.is_none() {
            return vec![];
        }
        let open = self.selected.as_deref();
        let places = || {
            self.rooms.iter().map(Arc::as_ref).filter(move |room| {
                !room.locked
                    && room.category != discord::REQUESTS
                    && room.category != discord::SPAM
                    && Some(room.id.as_str()) != open
            })
        };
        let mut listed: Vec<(SwitcherSection, Place<'_>)> = Ranking::new(self)
            .unsearched(places(), &[])
            .into_iter()
            .map(|room| (SwitcherSection::Previous, Place::Room(room)))
            .collect();
        for section in [
            SwitcherSection::Drafts,
            SwitcherSection::Mentions,
            SwitcherSection::Unread,
        ] {
            listed.extend(
                places()
                    .filter(|room| match section {
                        SwitcherSection::Previous => false,
                        SwitcherSection::Drafts => self
                            .drafts
                            .get(&room.id)
                            .is_some_and(|draft| !draft.trim().is_empty()),
                        SwitcherSection::Mentions => room.mentions > 0,
                        SwitcherSection::Unread => {
                            room.mentions == 0 && room.unread > 0 && !room.muted
                        }
                    })
                    .take(SECTION)
                    .map(|room| (section, Place::Room(room))),
            );
        }
        listed
    }

    /// Where the message being forwarded may go, in the order its dialog
    /// lists them.
    pub fn forward_places(&self) -> Vec<&ChatRoom> {
        let Some(forwarding) = &self.forwarding else {
            return vec![];
        };
        let places = self
            .rooms
            .iter()
            .map(Arc::as_ref)
            .filter(|room| self.can_forward_to(&forwarding.room, room));
        let query = forwarding.query.trim().to_lowercase();
        if Network::of(&forwarding.room) != Network::Discord {
            return places
                .filter(|room| room.name.to_lowercase().contains(&query))
                .collect();
        }
        let mut ranking = Ranking::new(self);
        if query.is_empty() {
            // Those chosen, the latest first, as when the search last
            // changed; and not the message's own conversation, unless it's
            // chosen.
            let first: Vec<&str> = forwarding.pinned.iter().rev().map(String::as_str).collect();
            let own = |room: &ChatRoom| {
                room.id == forwarding.room && !forwarding.chosen.contains(&room.id)
            };
            return ranking.unsearched(places.filter(|room| !own(room)), &first);
        }
        let (only, query) = Only::of(&query, false);
        let query = ranking.search(query);
        found(
            places.map(|room| (ranking.room(room, only, &query), room)),
            |room| &room.name,
            usize::MAX,
        )
    }

    /// Where the quick switcher goes, in the order it lists them: with
    /// nothing searched for, its [sections](Self::switcher_sections);
    /// otherwise the conversations and servers that match, the best first,
    /// up to [`FOUND`], and none for a [link](Self::switcher_link).
    /// Conversations this account may not read stay out, and so do message
    /// requests, as the DM list leaves them out.
    pub fn switcher_places(&self) -> Vec<Place<'_>> {
        let Some(query) = &self.switcher else {
            return vec![];
        };
        let places = self.rooms.iter().map(Arc::as_ref).filter(|room| {
            !room.locked && room.category != discord::REQUESTS && room.category != discord::SPAM
        });
        let query = query.trim();
        if query.is_empty() {
            return self
                .switcher_sections()
                .into_iter()
                .map(|(_, place)| place)
                .collect();
        }
        if self.switcher_link().is_some() {
            return vec![];
        }
        let mut ranking = Ranking::new(self);
        let (only, rest) = Only::of(query, true);
        let query = ranking.search(rest);
        let query = query.as_str();
        let rooms = places.map(|room| (ranking.room(room, only, query), Place::Room(room)));
        let servers = self
            .servers
            .iter()
            .filter(|_| matches!(only, Only::Everything | Only::Servers))
            .map(|server| (ranking.server(server, query), Place::Server(server)));
        // Those found on Discord, but those with a DM listed, which is; and
        // friends neither has, found as the search is typed rather than once
        // Discord answers.
        let people_wanted = matches!(only, Only::Everything | Only::People);
        let with_dm: HashSet<&str> = if people_wanted {
            self.rooms
                .iter()
                .filter(|room| room.direct)
                .filter_map(|room| room.person.as_deref())
                .collect()
        } else {
            HashSet::new()
        };
        let found_for = rest.to_lowercase() == self.switcher_people_for;
        let people = self
            .switcher_people
            .iter()
            .filter(|person| people_wanted && !with_dm.contains(person.id.as_str()))
            .map(|person| {
                (
                    ranking.person(person, only, query, found_for),
                    Place::Person(person),
                )
            });
        let friends = self
            .friends
            .iter()
            .filter(|friend| {
                people_wanted
                    && !with_dm.contains(friend.id.as_str())
                    && !ranking.found.contains_key(friend.id.as_str())
            })
            .map(|friend| (ranking.friend(friend, only, query), Place::Friend(friend)));
        found(
            rooms.chain(servers).chain(people).chain(friends),
            Place::name,
            FOUND,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000_000;

    /// An emoji alone listed every place there is.
    #[test]
    fn an_emoji_alone_finds_the_names_that_hold_it() {
        let room = |id: &str, name: &str| {
            let room = crate::application::preview::preview_room(id, name, false, 2);
            Arc::new(room)
        };
        let mut state = AppState {
            rooms: vec![room("a", "general"), room("b", "🎮 games")],
            ..AppState::default()
        };
        let mut found = |query: &str| -> Vec<String> {
            state.switcher = Some(query.into());
            let places = state.switcher_places();
            places.iter().map(|place| place.name().to_owned()).collect()
        };
        assert_eq!(found("🎮"), ["🎮 games"]);
        assert_eq!(found("#🎮"), ["🎮 games"]);
        assert_eq!(found("games"), ["🎮 games"]);
        assert_eq!(found("#").len(), 2, "every channel, as before");
    }

    /// A large account: 5,000 DMs, 300 servers with 20,000 channels,
    /// a thousand friends and a hundred people found.
    fn crowded() -> AppState {
        use crate::chat::ChatServer;
        let syllables = [
            "ka", "ri", "no", "ve", "lu", "ma", "to", "se", "gen", "ral", "chat", "bo", "ann",
            "ze", "pi", "ce", "ne", "re", "dra", "go",
        ];
        let name = |seed: usize, parts: usize| -> String {
            let mut seed = seed.wrapping_mul(2_654_435_761) ^ 0x9e37;
            (0..parts)
                .map(|_| {
                    seed = seed
                        .wrapping_mul(6_364_136_223_846_793_005)
                        .wrapping_add(1_442_695_040_888_963_407);
                    syllables[(seed >> 33) % syllables.len()]
                })
                .collect::<Vec<_>>()
                .join("")
        };
        let mut state = AppState::default();
        for index in 0..5_000 {
            let mut room = super::super::preview::preview_room(
                &discord::room_id("@me", &format!("{index}")),
                &name(index, 3),
                true,
                2,
            );
            room.person = Some(format!("u{index}"));
            state.rooms.push(Arc::new(room));
        }
        for server in 0..300 {
            let guild = format!("g{server}");
            let mut channels = Vec::new();
            for channel in 0..67 {
                let id = discord::room_id(&guild, &format!("{server}-{channel}"));
                let mut room = super::super::preview::preview_room(
                    &id,
                    &format!("{}-{}", name(server * 100 + channel, 2), name(channel, 1)),
                    false,
                    40,
                );
                room.voice = channel % 7 == 0;
                room.category = name(channel / 10, 2);
                channels.push(id);
                state.rooms.push(Arc::new(room));
            }
            state.servers.push(Arc::new(ChatServer {
                id: discord::server_id(&guild),
                name: name(server + 77_777, 2),
                channels,
                ..ChatServer::default()
            }));
        }
        state.discord_friends = (0..1_000).map(|index| format!("u{}", index * 5)).collect();
        state.switcher_people = (0..100)
            .map(|index| SwitcherPerson {
                id: format!("p{index}"),
                name: name(index + 999, 2),
                username: Some(name(index + 555, 3)),
                avatar: None,
                friend: index % 3 == 0,
                server: Some("Club".into()),
                tag: None,
            })
            .collect();
        state
    }

    /// How long the quick switcher takes for each search, as each letter
    /// typed makes it again.
    #[test]
    fn the_switcher_is_quick_over_a_large_account() {
        let mut state = crowded();
        let queries = [
            "", "k", "ka", "kar", "gen", "general", "gen chat", "@an", "#ge", "!lu", "*ka", "zzqx",
            "kaçe",
        ];
        let mut slowest = std::time::Duration::ZERO;
        for query in queries {
            state.switcher = Some(query.into());
            let started = std::time::Instant::now();
            let found = state.switcher_places().len();
            let took = started.elapsed();
            eprintln!("switcher {query:?}: {found} in {took:?}");
            slowest = slowest.max(took);
        }
        eprintln!("switcher slowest: {slowest:?}");
        // About 3 ms a search with the fast profile, 6 for one of two words,
        // where each took 20 ms and one of two words 300 before the names
        // were scored folded in place and a channel's server found by its
        // id. The bound leaves room for a slow or busy machine, and for an
        // unoptimised build.
        let bound =
            std::time::Duration::from_millis(if cfg!(debug_assertions) { 1_000 } else { 60 });
        assert!(slowest < bound, "the slowest search took {slowest:?}");
    }

    #[test]
    fn frecency_weighs_uses_by_age_as_discord_does() {
        let uses = |total, days: &[u64]| PlaceUses {
            total,
            recent: days
                .iter()
                .rev()
                .map(|days| NOW - days * DAY_MS as u64)
                .collect(),
        };
        assert_eq!(frecency(&uses(1, &[0]), NOW), 100);
        // Ten uses, five today and five a week or more ago, of twenty.
        let mixed = uses(20, &[0, 0, 0, 0, 0, 7, 8, 9, 30, 90]);
        assert_eq!(frecency(&mixed, NOW), (20 * 550u32).div_ceil(10));
        assert_eq!(
            frecency(&uses(4, &[1, 3, 5]), NOW),
            (4 * 150u32).div_ceil(3)
        );
        assert_eq!(frecency(&uses(3, &[]), NOW), 0);
    }

    #[test]
    fn tracking_keeps_the_latest_uses() {
        let mut places = PlacesUsed::default();
        for at in 0..12 {
            places.visit("discord:1:2", NOW + at);
        }
        let uses = &places.uses["2"];
        assert_eq!(uses.total, 12);
        assert_eq!(uses.recent, (2..12).map(|at| NOW + at).collect::<Vec<_>>());
        // Counts that come replace the old, with this session's added again.
        places.came(Ok(vec![(
            "2".into(),
            PlaceUses {
                total: 40,
                recent: vec![NOW - 1],
            },
        )]));
        assert_eq!(places.uses["2"].total, 52);
        assert_eq!(places.uses["2"].recent.len(), SAMPLES);
        assert_eq!(places.visited, ["discord:1:2"]);
    }

    #[test]
    fn people_in_servers_in_common_rank_by_name_and_where_found() {
        let state = AppState::default();
        let ranking = Ranking::new(&state);
        let person =
            |name: &str, username: Option<&str>, server: Option<&str>, friend| SwitcherPerson {
                id: "1".into(),
                name: name.into(),
                username: username.map(Into::into),
                avatar: None,
                friend,
                server: server.map(Into::into),
                tag: None,
            };
        let ann = person("Ann", Some("annie"), Some("Club"), false);
        assert_eq!(ranking.person(&ann, Only::Everything, "an", true), 10.0);
        assert_eq!(ranking.person(&ann, Only::People, "annie", true), 10.0);
        // Found by a nickname in the server: listed still, lower; but not
        // for another search, while its own is on the way.
        assert_eq!(ranking.person(&ann, Only::Everything, "zed", true), 5.0);
        assert_eq!(ranking.person(&ann, Only::Everything, "zedd", false), 0.0);
        assert_eq!(ranking.person(&ann, Only::Servers, "an", true), 0.0);
        let friend = person("Bob", None, None, true);
        assert_eq!(ranking.person(&friend, Only::Everything, "bo", true), 12.0);
        assert_eq!(ranking.person(&friend, Only::Everything, "zz", true), 0.0);
    }

    #[test]
    fn names_score_as_discords_search_does() {
        let name_score = |name: &str, query: &str| name_score(&fold(name), &fold(query));
        assert_eq!(name_score("general", "general"), 10);
        assert_eq!(name_score("general-chat", "general chat"), 10);
        assert_eq!(name_score("general", "gen"), 8);
        assert_eq!(name_score("off-topic", "topic"), 6);
        assert_eq!(name_score("lightopic", "topic"), 5);
        assert_eq!(name_score("weekend plans", "plans week"), 3);
        assert_eq!(name_score("general", "gnl"), 1);
        assert_eq!(name_score("general", "xyz"), 0);
        assert_eq!(person_score("bob", "bo"), 10);
        assert_eq!(person_score("mary ann", "ann"), 7);
        assert_eq!(person_score("joanna", "ann"), 4);
        assert_eq!(person_score("bob", "bb"), 1);
        assert_eq!(person_score("bob", "x"), 0);
        // Small capitals and accents too.
        assert_eq!(person_score(&fold("ᴄᴇɴᴇʀᴇ"), "cenere"), 10);
        assert_eq!(name_score("Café-Crème", "cafe creme"), 10);
        // Fancy letters match plain ones.
        assert_eq!(person_score(&fold("𝖊𝖒𝖆"), "ema"), 10);
        assert_eq!(fold("Ｅｍａ"), "ema");
    }
}
