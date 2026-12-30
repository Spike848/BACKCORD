//! Members, as Discord's server settings list them: the server's members,
//! newest first or in an order chosen, a page at a time, found by name or
//! id. Discord sends them in chunks; the page keeps those fetched and asks
//! for the next once a page goes past them, as Discord's client does.

use crate::chat::{
    BulkAction, ListedMember, MemberLookup, MemberSignal, MembersFilter, MembersQuery,
};

/// How many members Discord sends at a time, at least, as Discord's client
/// asks: five pages, or 250; a chunk this full may have more after it.
pub const MEMBERS_CHUNK: usize = 250;

/// For how long after they came all the members a search found are put in
/// another order here, in milliseconds: later, Discord is asked again, as
/// others may have joined.
const WHOLE_FOR: u64 = 60_000;

/// The page sizes Members offers, as Discord's footer does.
pub const MEMBER_PAGE_SIZES: [usize; 4] = [12, 25, 50, 100];

/// Discord's orders, after its own: by when members joined the server,
/// newest or oldest first, then by when they joined Discord.
pub const MEMBER_SORTS: [&str; 4] = [
    "Member Since (Newest first)",
    "Member Since (Oldest first)",
    "Joined Discord (Newest first)",
    "Joined Discord (Oldest first)",
];

/// The times Members filters when members joined the server or Discord
/// by, as Discord's Member Since and Joined Discord offer them: the name
/// and how far back, in seconds; the first, All, filters nothing.
pub const MEMBER_DATES: [(&str, u64); 7] = [
    ("All", 0),
    ("Past 1 hr", 3_600),
    ("Past 24 hrs", 86_400),
    ("Past 7 days", 7 * 86_400),
    ("Past 2 weeks", 14 * 86_400),
    ("Past 4 weeks", 28 * 86_400),
    ("Past 3 months", 90 * 86_400),
];

/// The join methods Members filters by, Discord's `join_source_type` and
/// its name.
pub const MEMBER_JOIN_METHODS: [(u8, &str); 8] = [
    (5, "Server Invite"),
    (6, "Vanity URL"),
    (1, "Bot Invite"),
    (2, "Integration"),
    (3, "Server Discovery"),
    (4, "Student Hub"),
    (7, "Manual Verification"),
    (8, "Linked Channel"),
];

/// Discord's safety signals, as Members' Signals filter names them.
pub const MEMBER_SIGNALS: [(MemberSignal, &str); 4] = [
    (MemberSignal::UnusualDms, "Unusual DM Activity"),
    (MemberSignal::TimedOut, "Timed Out"),
    (MemberSignal::Spammer, "Unusual Account Activity"),
    (MemberSignal::Quarantined, "Quarantined"),
];

/// How many members may be selected at once, as many as Discord's bulk
/// ban takes, and how many entries Select by List reads.
pub const SELECT_LIMIT: usize = 200;

/// The roles Edit Roles gives or takes at a time.
pub const BULK_ROLES_LIMIT: usize = 10;

/// Discord's preset reasons for a ban, the last letting one be written.
pub const BAN_REASONS: [&str; 4] = [
    "Suspicious or spam account",
    "Compromised or hacked account",
    "Breaking server rules",
    "Other",
];

/// How long members may have gone unseen for Prune Members to kick them,
/// in days.
pub const PRUNE_DAYS: [u8; 3] = [1, 7, 30];

/// Prune Members' dialog: how long unseen, the roles whose holders count
/// too, and how many Discord says it would kick.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PruneDialog {
    pub days: u8,
    pub roles: Vec<String>,
    /// Discord's count for these, once it answers.
    pub count: Option<u64>,
    pub pruning: bool,
    pub error: Option<String>,
}

/// What's done to the members selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BulkKind {
    Roles,
    Timeout,
    RemoveTimeout,
    Kick,
    Ban,
}

/// Something done on Members.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemberInput {
    /// Search for this, as typed and settled.
    Search(String),
    /// One of [`MEMBER_SORTS`], from 1.
    Sort(u8),
    Page(usize),
    PageSize(usize),
    /// One of [`MEMBER_DATES`] for when members joined the server, or
    /// Discord.
    Joined(usize),
    AccountAge(usize),
    /// A role, join method or signal filtered by, or no longer.
    FilterRole(String),
    FilterJoin(u8),
    FilterSignal(MemberSignal),
    ClearFilters,
    /// A member selected, or no longer.
    Select(String),
    /// Ask again for what Discord didn't send.
    Retry,
    /// Every member on the page selected, or none of them if all were.
    SelectPage,
    ClearSelection,
    /// The selection's dialog for this.
    Bulk(BulkKind),
    /// A timeout's length or a ban's history, by its index.
    BulkChoice(usize),
    /// One of [`BAN_REASONS`].
    BulkPreset(usize),
    BulkReason(String),
    /// A role to give, or to take away, ticked or no longer.
    BulkRole {
        role: String,
        add: bool,
    },
    BulkConfirm,
    BulkCancel,
    /// Select by List's dialog, its text, finding and selecting.
    ListOpen,
    ListText(String),
    ListFind,
    ListSelect,
    ListCancel,
    /// Prune Members' dialog, its days and roles, and pruning.
    PruneOpen,
    PruneDays(u8),
    PruneRole(String),
    PruneConfirm,
    PruneCancel,
}

/// Members' filters as chosen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemberFilters {
    /// Of [`MEMBER_DATES`].
    pub joined: usize,
    pub account_age: usize,
    pub roles: Vec<String>,
    pub join_methods: Vec<u8>,
    pub signals: Vec<MemberSignal>,
}

impl MemberFilters {
    pub fn any(&self) -> bool {
        *self != Self::default()
    }

    /// What Discord is asked for, with the times back from `now`.
    fn query(&self, now: u64) -> MembersFilter {
        let since = |chosen: usize| {
            MEMBER_DATES
                .get(chosen)
                .filter(|(_, back)| *back > 0)
                .map(|(_, back)| now.saturating_sub(back * 1000))
        };
        MembersFilter {
            roles: self.roles.clone(),
            joined_since: since(self.joined),
            created_since: since(self.account_age),
            join_methods: self.join_methods.clone(),
            signals: self.signals.clone(),
            now: if self.signals.is_empty() { 0 } else { now },
        }
    }
}

/// The dialog acting on the members selected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BulkDialog {
    pub kind: BulkKind,
    /// A timeout's length of [`crate::application::TIMEOUT_TIMES`], or a
    /// ban's history of [`crate::application::BAN_HISTORY`].
    pub choice: usize,
    /// A ban's preset reason, of [`BAN_REASONS`].
    pub preset: Option<usize>,
    /// The reason written.
    pub reason: String,
    /// Edit Roles' roles to give and to take away.
    pub add: Vec<String>,
    pub remove: Vec<String>,
    pub sending: bool,
    pub error: Option<String>,
}

/// Select by List's dialog.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListDialog {
    pub text: String,
    pub finding: bool,
    pub found: Option<MemberLookup>,
    pub error: Option<String>,
}

/// The entries of Select by List's text: split at commas, spaces and new
/// lines, each once.
pub fn list_entries(text: &str) -> Vec<String> {
    let mut entries: Vec<String> = Vec::new();
    for entry in text
        .split(|c: char| c == ',' || c.is_whitespace())
        .map(|entry| entry.trim_start_matches('@'))
        .filter(|entry| !entry.is_empty())
    {
        if !entries
            .iter()
            .any(|known| known.eq_ignore_ascii_case(entry))
        {
            entries.push(entry.to_owned());
        }
    }
    entries
}

/// Members, as fetched so far.
#[derive(Clone, Debug)]
pub struct MembersPage {
    /// Those fetched, in the order chosen.
    pub members: Vec<ListedMember>,
    /// How many match in all, as Discord counts them.
    pub total: Option<u64>,
    /// The last chunk was full: Discord may have more.
    pub more: bool,
    /// The last member of Discord's last chunk, in its order, by when they
    /// joined and their id: where the next chunk starts.
    after: Option<(u64, String)>,
    /// The search and order asked for.
    pub text: String,
    pub sort: u8,
    /// From 0.
    pub page: usize,
    pub page_size: usize,
    /// What Discord is asked for.
    pub asking: Option<MembersQuery>,
    /// All it was asked and hasn't answered, the same search twice too: an
    /// older answer isn't the newer one's.
    sent: Vec<MembersQuery>,
    /// Discord is indexing the server first.
    pub indexing: bool,
    /// What Discord didn't answer, and why, until it's asked again.
    failed: Option<(MembersQuery, String)>,
    /// When the search's first chunk came, in Unix milliseconds.
    came: u64,
    pub filters: MemberFilters,
    /// The members selected, as they were listed, in the order chosen.
    pub selected: Vec<ListedMember>,
    pub bulk: Option<BulkDialog>,
    pub list: Option<ListDialog>,
    pub prune: Option<PruneDialog>,
    /// What the last action on the selection came to, in Discord's words.
    pub notice: Option<String>,
    /// Why Discord refused some of it, under the notice.
    pub notice_why: Option<String>,
}

impl MembersPage {
    pub fn new(members: Vec<ListedMember>, total: Option<u64>) -> Self {
        let mut page = Self {
            members: vec![],
            total: None,
            more: false,
            after: None,
            text: String::new(),
            sort: 0,
            page: 0,
            page_size: MEMBER_PAGE_SIZES[0],
            asking: None,
            sent: Vec::new(),
            indexing: false,
            failed: None,
            came: 0,
            filters: MemberFilters::default(),
            selected: Vec::new(),
            bulk: None,
            list: None,
            prune: None,
            notice: None,
            notice_why: None,
        };
        page.take(&MembersQuery::default(), members, total);
        page
    }

    pub fn fetching(&self) -> bool {
        self.asking.is_some()
    }

    /// Why Discord didn't send the members last asked for.
    pub fn failed(&self) -> Option<&str> {
        self.failed.as_ref().map(|(_, why)| why.as_str())
    }

    /// An answer to `query` came: whether it's the one waited for.
    pub(super) fn answered(&mut self, query: &MembersQuery) -> bool {
        if let Some(at) = self.sent.iter().position(|sent| sent == query) {
            self.sent.swap_remove(at);
        }
        self.asking.as_ref() == Some(query) && !self.sent.contains(query)
    }

    /// No answer can come any more.
    pub(super) fn stopped(&mut self, why: String) {
        self.sent.clear();
        self.refused(why);
    }

    /// Discord didn't send what was asked, which [`Self::retry`] asks for
    /// again.
    pub(super) fn refused(&mut self, why: String) {
        self.indexing = false;
        if let Some(query) = self.asking.take() {
            self.failed = Some((query, why));
        }
    }

    /// Asks again for what Discord didn't send.
    pub(super) fn retry(&mut self) -> Option<MembersQuery> {
        if self.fetching() {
            return None;
        }
        let (query, _) = self.failed.take()?;
        self.asking = Some(query.clone());
        self.sent.push(query.clone());
        Some(query)
    }

    /// Says what an action came to, and why Discord refused part of it.
    pub(super) fn say(&mut self, words: String, why: Option<String>) {
        self.notice = Some(words);
        self.notice_why = why;
    }

    /// Whether a search or an order is chosen, which Discord's client
    /// heads "Search Results".
    pub fn searched(&self) -> bool {
        !self.text.is_empty() || self.sort != 0 || self.filters.any()
    }

    pub fn is_selected(&self, user: &str) -> bool {
        self.selected.iter().any(|member| member.person.id == user)
    }

    /// Whether every member on the page is selected.
    pub fn page_selected(&self) -> bool {
        let shown = self.on_page();
        !shown.is_empty()
            && shown
                .iter()
                .all(|member| self.is_selected(&member.person.id))
    }

    /// Selects a member listed, or lets them go; past [`SELECT_LIMIT`]
    /// says so instead.
    pub(super) fn select(&mut self, user: &str) {
        if let Some(at) = self
            .selected
            .iter()
            .position(|member| member.person.id == user)
        {
            self.selected.remove(at);
            return;
        }
        let Some(member) = self.members.iter().find(|member| member.person.id == user) else {
            return;
        };
        if self.selected.len() >= SELECT_LIMIT {
            self.say(format!("Select {SELECT_LIMIT} or fewer members"), None);
            return;
        }
        self.selected.push(member.clone());
    }

    /// Selects every member on the page, or lets them all go if they were.
    pub(super) fn select_page(&mut self) {
        let shown: Vec<ListedMember> = self.on_page().to_vec();
        if self.page_selected() {
            self.selected
                .retain(|member| !shown.iter().any(|on| on.person.id == member.person.id));
            return;
        }
        for member in shown {
            if self.is_selected(&member.person.id) {
                continue;
            }
            if self.selected.len() >= SELECT_LIMIT {
                self.say(format!("Select {SELECT_LIMIT} or fewer members"), None);
                break;
            }
            self.selected.push(member);
        }
    }

    /// Selects those Select by List found, as many as there's room for.
    pub(super) fn select_found(&mut self, found: Vec<ListedMember>) {
        for member in found {
            if self.selected.len() >= SELECT_LIMIT {
                self.say(format!("Select {SELECT_LIMIT} or fewer members"), None);
                break;
            }
            if !self.is_selected(&member.person.id) {
                self.selected.push(member);
            }
        }
    }

    /// Changes the filters as `input` says, searching again from the start
    /// when they changed.
    pub(super) fn filter(&mut self, input: MemberInput) -> Option<MembersQuery> {
        let was = self.filters.clone();
        let filters = &mut self.filters;
        fn flip<T: PartialEq>(list: &mut Vec<T>, item: T) {
            match list.iter().position(|known| *known == item) {
                Some(at) => {
                    list.remove(at);
                }
                None => list.push(item),
            }
        }
        match input {
            MemberInput::Joined(chosen) if chosen < MEMBER_DATES.len() => filters.joined = chosen,
            MemberInput::AccountAge(chosen) if chosen < MEMBER_DATES.len() => {
                filters.account_age = chosen;
            }
            MemberInput::FilterRole(role) => flip(&mut filters.roles, role),
            MemberInput::FilterJoin(method) => flip(&mut filters.join_methods, method),
            MemberInput::FilterSignal(signal) => flip(&mut filters.signals, signal),
            MemberInput::ClearFilters => *filters = MemberFilters::default(),
            _ => {}
        }
        (self.filters != was).then(|| self.restart()).flatten()
    }

    /// How many members match: Discord's count, or those fetched when it
    /// gives none, or fewer than a chunk.
    pub fn count(&self) -> u64 {
        let fetched = self.members.len() as u64;
        self.total
            .filter(|total| *total >= MEMBERS_CHUNK as u64 && *total >= fetched)
            .unwrap_or(fetched)
    }

    pub fn pages(&self) -> usize {
        usize::try_from(self.count())
            .unwrap_or(usize::MAX)
            .div_ceil(self.page_size)
            .max(1)
    }

    /// The members on the page shown, of those fetched.
    pub fn on_page(&self) -> &[ListedMember] {
        let start = (self.page * self.page_size).min(self.members.len());
        let end = (start + self.page_size).min(self.members.len());
        &self.members[start..end]
    }

    /// Discord sent `members` for `query`: the first chunk, or the next.
    pub(super) fn take(
        &mut self,
        query: &MembersQuery,
        members: Vec<ListedMember>,
        total: Option<u64>,
    ) {
        self.asking = None;
        self.indexing = false;
        self.failed = None;
        self.more = members.len() >= query.chunk();
        self.total = total;
        if let Some(last) = members.last() {
            self.after = Some((last.joined, last.person.id.clone()));
        }
        if query.after.is_none() {
            self.members = members;
            self.came = crate::clock::now_ms();
        } else {
            self.members.extend(members);
        }
        self.put_in_order();
        self.page = self.page.min(self.pages() - 1);
    }

    /// In the order chosen, as Discord's client sorts what it fetched.
    fn put_in_order(&mut self) {
        let sort = self.sort;
        self.members.sort_by(|a, b| {
            let id = |member: &ListedMember| member.person.id.parse::<u64>().unwrap_or_default();
            match sort {
                2 => a.joined.cmp(&b.joined),
                3 => id(b).cmp(&id(a)),
                4 => id(a).cmp(&id(b)),
                _ => b.joined.cmp(&a.joined),
            }
        });
    }

    /// Whether every member the search finds is here, as it found them
    /// moments ago: nothing more to fetch, on its way or refused.
    fn whole(&self) -> bool {
        !self.more
            && !self.fetching()
            && self.failed.is_none()
            && self
                .total
                .is_none_or(|total| total <= self.members.len() as u64)
            && crate::clock::now_ms().saturating_sub(self.came) < WHOLE_FOR
    }

    /// `user` left the server: off the page and the selection, and counted
    /// out of the members Discord matched when they were listed.
    pub(super) fn forget(&mut self, user: &str) {
        let before = self.members.len();
        self.members.retain(|member| member.person.id != user);
        self.selected.retain(|member| member.person.id != user);
        if self.members.len() != before
            && let Some(total) = self.total.as_mut()
        {
            *total = total.saturating_sub(1);
        }
        self.page = self.page.min(self.pages() - 1);
    }

    /// What to ask for to search for `text`, from the start.
    pub(super) fn search(&mut self, text: String) -> Option<MembersQuery> {
        let text = text.trim().to_owned();
        if text == self.text {
            // Searching for the same again asks again when it failed.
            return self.retry();
        }
        self.text = text;
        self.restart()
    }

    /// Another order. All those found, just fetched, are put in it here;
    /// else Discord is asked, whose first chunk is another in each order.
    pub(super) fn sort_by(&mut self, sort: u8) -> Option<MembersQuery> {
        if sort == self.sort || usize::from(sort) > MEMBER_SORTS.len() {
            return None;
        }
        self.sort = sort;
        if self.whole() {
            self.put_in_order();
            self.page = 0;
            return None;
        }
        self.restart()
    }

    /// A new search: the list empties until Discord answers.
    fn restart(&mut self) -> Option<MembersQuery> {
        self.members.clear();
        self.total = None;
        self.more = false;
        self.after = None;
        self.page = 0;
        Some(self.ask(None))
    }

    /// The same search again, keeping the page, as after a member's change.
    pub(super) fn again(&mut self) -> MembersQuery {
        self.ask(None)
    }

    /// Goes to a page; one past those fetched asks for the next chunk.
    pub(super) fn go(&mut self, page: usize) -> Option<MembersQuery> {
        if page >= self.pages() {
            return None;
        }
        self.page = page;
        self.fetch_for_page()
    }

    /// Shows `size` members a page, keeping the first one shown in view.
    pub(super) fn resize(&mut self, size: usize) -> Option<MembersQuery> {
        if !MEMBER_PAGE_SIZES.contains(&size) || size == self.page_size {
            return None;
        }
        let first = self.page * self.page_size;
        self.page_size = size;
        self.page = (first / size).min(self.pages() - 1);
        self.fetch_for_page()
    }

    /// Asks for the next chunk when the page shown goes past those
    /// fetched.
    pub(super) fn fetch_for_page(&mut self) -> Option<MembersQuery> {
        let end = (self.page + 1) * self.page_size;
        if end <= self.members.len() || !self.more || self.fetching() {
            return None;
        }
        let after = self.after.clone()?;
        Some(self.ask(Some(after)))
    }

    fn ask(&mut self, after: Option<(u64, String)>) -> MembersQuery {
        let query = MembersQuery {
            text: self.text.clone(),
            sort: self.sort,
            after,
            limit: (5 * self.page_size).max(MEMBERS_CHUNK),
            filter: Box::new(self.filters.query(crate::clock::now_ms())),
        };
        self.asking = Some(query.clone());
        self.sent.push(query.clone());
        self.failed = None;
        query
    }
}

impl BulkDialog {
    pub(super) fn new(kind: BulkKind) -> Self {
        Self {
            kind,
            choice: 0,
            preset: None,
            reason: String::new(),
            add: Vec::new(),
            remove: Vec::new(),
            sending: false,
            error: None,
        }
    }

    /// What to ask Discord for, or why not yet, in Discord's words.
    pub fn action(&self) -> Result<BulkAction, &'static str> {
        use crate::application::{BAN_HISTORY, TIMEOUT_TIMES};
        let reason = self.reason.trim().to_owned();
        Ok(match self.kind {
            BulkKind::Ban => {
                let reason = match self.preset {
                    None => return Err("Ban reason must be provided"),
                    Some(other) if other + 1 == BAN_REASONS.len() => {
                        if reason.is_empty() {
                            return Err("Ban reason must be provided");
                        }
                        reason
                    }
                    Some(preset) => BAN_REASONS[preset.min(BAN_REASONS.len() - 1)].to_owned(),
                };
                BulkAction::Ban {
                    delete_seconds: BAN_HISTORY[self.choice.min(BAN_HISTORY.len() - 1)],
                    reason,
                }
            }
            BulkKind::Kick => BulkAction::Kick { reason },
            BulkKind::Timeout => BulkAction::Timeout {
                until_ms: crate::clock::now_ms()
                    + u64::from(TIMEOUT_TIMES[self.choice.min(TIMEOUT_TIMES.len() - 1)]) * 1000,
                reason,
            },
            BulkKind::RemoveTimeout => BulkAction::RemoveTimeout,
            BulkKind::Roles => {
                if self.add.is_empty() && self.remove.is_empty() {
                    return Err("");
                }
                BulkAction::Roles {
                    add: self.add.clone(),
                    remove: self.remove.clone(),
                }
            }
        })
    }
}

/// What a bulk action came to, as Discord's toasts word it.
pub(super) fn bulk_notice(action: &BulkAction, succeeded: usize, failed: usize) -> String {
    let members = |count: usize| {
        if count == 1 {
            format!("{count} member")
        } else {
            format!("{count} members")
        }
    };
    let (done, refused) = match action {
        BulkAction::Ban { .. } => ("Banned", "Mass ban failed"),
        BulkAction::Kick { .. } => ("Kicked", "Kick failed"),
        BulkAction::Timeout { .. } => ("Timed out", "Timeout failed"),
        BulkAction::RemoveTimeout => ("Removed timeout for", "Couldn't remove timeouts"),
        BulkAction::Roles { .. } => ("Roles updated for", "Role update failed"),
    };
    match (succeeded, failed) {
        (0, _) => refused.to_owned(),
        (_, 0) => format!("{done} {}", members(succeeded)),
        _ => format!("{done} {}, {failed} failed", members(succeeded)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_splits_at_commas_spaces_and_lines_each_once() {
        assert_eq!(
            list_entries("bob, 1400000000000000901\n@Carol  bob\tBOB,,"),
            ["bob", "1400000000000000901", "Carol"]
        );
        assert!(list_entries(" ,\n").is_empty());
    }

    #[test]
    fn a_ban_needs_a_reason_and_toasts_count_as_discords_do() {
        let mut ban = BulkDialog::new(BulkKind::Ban);
        assert_eq!(ban.action(), Err("Ban reason must be provided"));
        ban.preset = Some(3);
        assert_eq!(
            ban.action(),
            Err("Ban reason must be provided"),
            "Other, empty"
        );
        ban.reason = " raid ".into();
        assert_eq!(
            ban.action(),
            Ok(BulkAction::Ban {
                delete_seconds: 0,
                reason: "raid".into()
            })
        );
        ban.preset = Some(0);
        assert!(
            matches!(ban.action(), Ok(BulkAction::Ban { reason, .. }) if reason == "Suspicious or spam account")
        );
        let kick = BulkAction::Kick {
            reason: String::new(),
        };
        assert_eq!(bulk_notice(&kick, 1, 0), "Kicked 1 member");
        assert_eq!(bulk_notice(&kick, 3, 1), "Kicked 3 members, 1 failed");
        assert_eq!(bulk_notice(&kick, 0, 2), "Kick failed");
    }
}
