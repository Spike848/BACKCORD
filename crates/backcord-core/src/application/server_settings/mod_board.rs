//! Moderator Board: who joined and left a server, and its bans, kicks,
//! timeouts and what AutoMod did, on one page, newest first. The log's part
//! is Audit Log's own (`audit_log.rs`), asked for one action at a time; the
//! newest members come from the member search Members makes; who left is what
//! was seen while BACKCORD ran (`server_watch.rs`), as Discord lists it
//! nowhere. What Discord tells of while the page is open goes on top without
//! asking again. See "Moderator Board" in docs/discord/server-settings.md.

use super::*;
use crate::{
    application::server_watch::Coming,
    chat::{AuditUser, ListedMember, MembersQuery},
};

/// How many rows show at first, and how many more each time.
const SHOWN: usize = 50;

/// How many of the newest members are asked for at a time.
const JOINS: usize = 50;

/// What a row of the board tells of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoardKind {
    Join,
    Leave,
    Ban,
    Kick,
    Timeout,
    AutoMod,
}

impl BoardKind {
    pub const ALL: [BoardKind; 6] = [
        BoardKind::Join,
        BoardKind::Leave,
        BoardKind::Ban,
        BoardKind::Kick,
        BoardKind::Timeout,
        BoardKind::AutoMod,
    ];
}

/// The audit log's actions the board asks for. Timeouts are among Update
/// Member's, with nicknames, which are left out.
const ASKED: [(BoardKind, u16); 6] = [
    (BoardKind::Ban, 22),
    (BoardKind::Kick, 20),
    (BoardKind::Timeout, 24),
    (BoardKind::AutoMod, 143),
    (BoardKind::AutoMod, 144),
    (BoardKind::AutoMod, 145),
];

/// Something done on the board.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoardInput {
    /// Only one kind of row, or all.
    Only(Option<BoardKind>),
    /// Older ones.
    More,
    /// Asks again for what Discord didn't send.
    Retry,
}

/// Someone who joined or left: their id and name, and when, in Unix
/// seconds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoardPerson {
    pub id: String,
    pub name: String,
    pub at: u64,
}

/// A row, as the page draws it.
#[derive(Clone, Copy, Debug)]
pub enum BoardRow<'a> {
    Person(BoardKind, &'a BoardPerson),
    Logged(BoardKind, &'a AuditRow),
}

/// Where a row's words are.
#[derive(Clone, Copy, Debug)]
enum Place {
    Person(usize),
    Logged(usize, usize),
}

/// One action of the audit log's.
#[derive(Clone, Debug)]
struct Source {
    kind: BoardKind,
    log: AuditLogPage,
    /// It's to be asked for: at first, or for older ones.
    wanted: bool,
}

/// The newest members, as the member search gives them.
#[derive(Clone, Debug, Default)]
struct Joins {
    wanted: bool,
    asking: Option<MembersQuery>,
    /// The last one it gave, after whom older ones come; none once there
    /// are no more, or before it answered.
    last: Option<(u64, String)>,
}

/// Moderator Board, while it's open.
#[derive(Clone, Debug, Default)]
pub struct ModBoardPage {
    pub only: Option<BoardKind>,
    /// Why Discord didn't send something, until it's asked again.
    pub error: Option<String>,
    /// Empty without View Audit Log.
    logs: Vec<Source>,
    /// None for one who may not search members.
    joins: Option<Joins>,
    people: Vec<(BoardKind, BoardPerson)>,
    /// The rows `only` lets through, newest first.
    rows: Vec<Place>,
    shown: usize,
}

/// What to ask Discord for next.
enum Ask {
    Log(AuditQuery),
    Members(MembersQuery),
}

impl ModBoardPage {
    fn new(audits: bool, searches: bool, seen: Vec<(BoardKind, BoardPerson)>) -> Self {
        let logs = ASKED
            .into_iter()
            .filter(|_| audits)
            .map(|(kind, action)| Source {
                kind,
                log: AuditLogPage::only(action),
                wanted: true,
            })
            .collect();
        let mut page = Self {
            logs,
            joins: searches.then(|| Joins {
                wanted: true,
                ..Joins::default()
            }),
            people: seen,
            shown: SHOWN,
            ..Self::default()
        };
        page.sort();
        page
    }

    /// Whether this account may see the audit log's part.
    pub fn audits(&self) -> bool {
        !self.logs.is_empty()
    }

    fn lets(&self, kind: BoardKind) -> bool {
        self.only.is_none_or(|only| only == kind)
    }

    /// Something that shows is still to come.
    pub fn loading(&self) -> bool {
        self.error.is_none()
            && (self
                .joins
                .as_ref()
                .is_some_and(|joins| joins.wanted && self.lets(BoardKind::Join))
                || self
                    .logs
                    .iter()
                    .any(|source| source.wanted && self.lets(source.kind)))
    }

    /// Whether there may be older rows than those that show.
    pub fn older(&self) -> bool {
        self.rows.len() > self.shown || self.edge().is_some()
    }

    /// The rows that show, newest first.
    pub fn rows(&self) -> impl Iterator<Item = BoardRow<'_>> {
        self.rows
            .iter()
            .take(self.shown)
            .filter_map(|place| match *place {
                Place::Person(at) => {
                    let (kind, person) = self.people.get(at)?;
                    Some(BoardRow::Person(*kind, person))
                }
                Place::Logged(source, row) => {
                    let source = self.logs.get(source)?;
                    Some(BoardRow::Logged(source.kind, source.log.rows.get(row)?))
                }
            })
    }

    /// Up to where every kind that shows is known, in Unix seconds, and
    /// which it is that isn't known further back: a log, by its place, or
    /// the joins. None when all of them are known to their end.
    fn edge(&self) -> Option<(u64, Option<usize>)> {
        let logs = self
            .logs
            .iter()
            .enumerate()
            .filter(|(_, source)| self.lets(source.kind) && source.log.older)
            .map(|(at, source)| (source.log.oldest_at(), Some(at)));
        let joins = self
            .joins
            .as_ref()
            .filter(|_| self.lets(BoardKind::Join))
            .and_then(|joins| joins.last.as_ref())
            .map(|(joined, _)| (joined / 1000, None));
        logs.chain(joins).max()
    }

    /// Puts the rows in order. Older ones than what's known of every kind
    /// wait, so that a gap never looks like a quiet day.
    fn sort(&mut self) {
        let edge = self.edge().map_or(0, |(at, _)| at);
        let mut rows: Vec<(u64, Place)> = self
            .people
            .iter()
            .enumerate()
            .filter(|(_, (kind, _))| self.lets(*kind))
            .map(|(at, (_, person))| (person.at, Place::Person(at)))
            .collect();
        for (at, source) in self.logs.iter().enumerate() {
            if self.lets(source.kind) {
                let of = |(row, entry): (usize, &AuditRow)| (entry.end, Place::Logged(at, row));
                rows.extend(source.log.rows.iter().enumerate().map(of));
            }
        }
        rows.retain(|(at, _)| *at >= edge);
        rows.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        self.rows = rows.into_iter().map(|(_, place)| place).collect();
    }

    /// What to ask for next: one thing at a time, and nothing more after a
    /// refusal until Try Again.
    fn next(&mut self) -> Option<Ask> {
        let busy = self.logs.iter().any(|source| source.log.fetching())
            || self
                .joins
                .as_ref()
                .is_some_and(|joins| joins.asking.is_some());
        if busy || self.error.is_some() {
            return None;
        }
        if let Some(joins) = self.joins.as_mut().filter(|joins| joins.wanted) {
            let query = MembersQuery {
                // Members' "Member Since (Newest first)".
                sort: 1,
                after: joins.last.clone(),
                limit: JOINS,
                ..MembersQuery::default()
            };
            joins.asking = Some(query.clone());
            return Some(Ask::Members(query));
        }
        let source = self.logs.iter_mut().find(|source| source.wanted)?;
        source.log.ask_on().map(Ask::Log)
    }

    fn input(&mut self, input: BoardInput) {
        match input {
            BoardInput::Only(only) => {
                self.only = only;
                self.shown = SHOWN;
                self.sort();
            }
            BoardInput::Retry => self.error = None,
            BoardInput::More => {
                self.shown += SHOWN;
                if self.shown <= self.rows.len() {
                    return;
                }
                match self.edge() {
                    Some((_, Some(at))) => self.logs[at].wanted = true,
                    Some((_, None)) => {
                        if let Some(joins) = &mut self.joins {
                            joins.wanted = true;
                        }
                    }
                    None => {}
                }
            }
        }
    }

    fn person(&mut self, kind: BoardKind, person: BoardPerson) {
        let known = |(known, other): &(BoardKind, BoardPerson)| {
            *known == kind && other.id == person.id && other.at == person.at
        };
        if !self.people.iter().any(known) {
            self.people.push((kind, person));
        }
    }

    fn members(&mut self, result: Result<Vec<ListedMember>, String>) {
        let Some(joins) = &mut self.joins else {
            return;
        };
        joins.asking = None;
        match result {
            Ok(found) => {
                joins.wanted = false;
                joins.last = found
                    .last()
                    .filter(|_| found.len() >= JOINS)
                    .map(|member| (member.joined, member.person.id.clone()));
                for member in found {
                    let person = BoardPerson {
                        id: member.person.id,
                        name: member.person.name,
                        at: member.joined / 1000,
                    };
                    self.person(BoardKind::Join, person);
                }
            }
            Err(error) => self.error = Some(error),
        }
        self.sort();
    }

    /// No answer can come any more.
    pub(super) fn stopped(&mut self, why: String) {
        let mut waited = false;
        for source in &mut self.logs {
            if source.log.fetching() {
                source.log.refused();
                waited = true;
            }
        }
        if let Some(joins) = &mut self.joins {
            waited |= joins.asking.take().is_some();
        }
        if waited {
            self.error = Some(why);
        }
    }
}

fn came(coming: &Coming) -> (BoardKind, BoardPerson) {
    let kind = if coming.joined {
        BoardKind::Join
    } else {
        BoardKind::Leave
    };
    let person = BoardPerson {
        id: coming.user.clone(),
        name: coming.name.clone(),
        at: coming.at / 1000,
    };
    (kind, person)
}

impl Application {
    /// Whether this account may see Moderator Board in a server.
    pub(in crate::application) fn may_see_board(&self, server: &str) -> bool {
        self.may(server, Permission::ViewAuditLog) || self.manages_members(server)
    }

    /// Whether this account may do anything to a server's members.
    fn manages_members(&self, server: &str) -> bool {
        crate::application::mod_view::MODERATES
            .into_iter()
            .any(|permission| self.may(server, permission))
    }

    /// The board of a server, opened, and what it asks for first.
    pub(super) fn open_board(&mut self, server: &str) -> Vec<Effect> {
        let me = self.state.discord_user.as_deref();
        let seen = self.server_watch.of(server, me).map(came).collect();
        let page = ModBoardPage::new(
            self.may(server, Permission::ViewAuditLog),
            self.manages_members(server),
            seen,
        );
        if let Some(settings) = self.state.server_settings.as_mut() {
            settings.page = Some(Page::ModBoard(Box::new(page)));
        }
        self.ask_board()
    }

    fn board_page(&mut self, server: Option<&str>) -> Option<(String, &mut ModBoardPage)> {
        let settings = self
            .state
            .server_settings
            .as_mut()
            .filter(|settings| server.is_none_or(|server| settings.server == server))?;
        match &mut settings.page {
            Some(Page::ModBoard(page)) => {
                let page: &mut ModBoardPage = page;
                Some((settings.server.clone(), page))
            }
            _ => None,
        }
    }

    fn ask_board(&mut self) -> Vec<Effect> {
        let Some((server, page)) = self.board_page(None) else {
            return vec![];
        };
        let command = match page.next() {
            Some(Ask::Log(query)) => DiscordCommand::AuditLog { server, query },
            Some(Ask::Members(query)) => DiscordCommand::Members { server, query },
            None => return vec![],
        };
        vec![Effect::Backend(Command::Discord(command))]
    }

    pub(in crate::application) fn board_input(&mut self, input: BoardInput) -> Vec<Effect> {
        if let Some((_, page)) = self.board_page(None) {
            page.input(input);
        }
        self.ask_board()
    }

    /// Whether the board asked for this page of the audit log.
    pub(in crate::application) fn board_asked(&mut self, server: &str, query: &AuditQuery) -> bool {
        self.board_page(Some(server)).is_some_and(|(_, page)| {
            page.logs
                .iter()
                .any(|source| source.log.asking.as_ref() == Some(query))
        })
    }

    pub(in crate::application) fn board_audited(
        &mut self,
        server: &str,
        query: &AuditQuery,
        result: Result<AuditLog, String>,
    ) -> Vec<Effect> {
        self.with_board(server, |page, known| {
            let Some(source) = page
                .logs
                .iter_mut()
                .find(|source| source.log.asking.as_ref() == Some(query))
            else {
                return;
            };
            match result {
                Ok(log) => {
                    source.wanted = false;
                    let timeouts = source.kind == BoardKind::Timeout;
                    source
                        .log
                        .take_only(query, log, known, |entry| !timeouts || is_timeout(entry));
                }
                Err(error) => {
                    source.log.refused();
                    page.error = Some(error);
                }
            }
            page.sort();
        });
        self.ask_board()
    }

    /// Whether the board asked for these members.
    pub(in crate::application) fn board_searched(
        &mut self,
        server: &str,
        query: &MembersQuery,
    ) -> bool {
        self.board_page(Some(server))
            .and_then(|(_, page)| page.joins.as_ref())
            .is_some_and(|joins| joins.asking.as_ref() == Some(query))
    }

    pub(in crate::application) fn board_found(
        &mut self,
        server: &str,
        result: Result<Vec<ListedMember>, String>,
    ) -> Vec<Effect> {
        if let Some((_, page)) = self.board_page(Some(server)) {
            page.members(result);
        }
        self.ask_board()
    }

    /// Someone joined or left, for an open board.
    pub(in crate::application) fn board_coming(&mut self, server: &str, coming: &Coming) {
        if let Some((_, page)) = self.board_page(Some(server)) {
            let (kind, person) = came(coming);
            page.person(kind, person);
            page.sort();
        }
    }

    /// Something a moderator or AutoMod just did, for an open board: its
    /// entry names people by id alone.
    pub(in crate::application) fn board_entry(&mut self, server: &str, mut log: AuditLog) {
        if self.board_page(Some(server)).is_none() {
            return;
        }
        let ids: Vec<String> = log
            .entries
            .iter()
            .flat_map(|entry| [&entry.user, &entry.target])
            .flatten()
            .cloned()
            .collect();
        for id in ids {
            if let Some(name) = self.known_name(server, &id) {
                let user = AuditUser {
                    name,
                    avatar: String::new(),
                };
                log.users.insert(id, user);
            }
        }
        self.with_board(server, |page, known| {
            let action = log.entries.first().map(|entry| entry.action);
            if let Some(source) = page
                .logs
                .iter_mut()
                .find(|source| action.is_some() && source.log.action == action)
            {
                source.log.added(log, known);
                page.sort();
            }
        });
    }

    /// Someone's name in a server, or at all, as far as it's known.
    #[cfg(feature = "discord")]
    pub(in crate::application) fn known_name(&self, server: &str, user: &str) -> Option<String> {
        let names = self.state.discord_names.as_ref()?.read();
        let guild = discord::parse_server(server)?;
        names
            .name(guild, user)
            .or_else(|| names.user_name(user))
            .map(str::to_owned)
    }

    #[cfg(not(feature = "discord"))]
    pub(in crate::application) fn known_name(&self, _: &str, _: &str) -> Option<String> {
        None
    }

    /// Changes the open board with what names a log's channels and roles:
    /// taken out meanwhile, as that reads the server.
    fn with_board(&mut self, server: &str, change: impl FnOnce(&mut ModBoardPage, &Known<'_>)) {
        let Some(settings) = self
            .state
            .server_settings
            .as_mut()
            .filter(|settings| settings.server == server)
            .filter(|settings| matches!(settings.page, Some(Page::ModBoard(_))))
        else {
            return;
        };
        let Some(Page::ModBoard(mut page)) = settings.page.take() else {
            return;
        };
        change(&mut page, &Known { app: self, server });
        if let Some(settings) = self.state.server_settings.as_mut() {
            settings.page = Some(Page::ModBoard(page));
        }
    }
}

/// Whether an Update Member entry gave or ended a timeout.
fn is_timeout(entry: &crate::chat::AuditEntry) -> bool {
    entry
        .changes
        .iter()
        .any(|change| change.key == "communication_disabled_until")
}
