//! Bans: the server's bans, as Discord's client lists them. They're
//! fetched [`BANS_BATCH`] at a time, in Discord's order, and shown
//! [`BANS_PER_PAGE`] to a page; a search asks Discord for more by name or
//! id, and filters those fetched. A ban opens a dialog with its reason and
//! Revoke Ban, which takes Ban Members.

use std::collections::HashSet;

use super::STOPPED;
use crate::chat::{Ban, BansAction};

/// How many bans Discord sends at a time; a batch this full may have more
/// after it.
pub const BANS_BATCH: usize = 1000;
/// How many bans a page shows.
pub const BANS_PER_PAGE: usize = 100;

/// What's done on Bans.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BanInput {
    /// The search box's text, as it's typed.
    Query(String),
    /// Search for it, as Enter and Search do.
    Search,
    /// Ask again for the bans Discord didn't send.
    Retry,
    /// Go to a page, from 0.
    Page(usize),
    /// Show a ban, by the user's id, or no longer.
    Open(String),
    Close,
    /// Lift the shown ban, as Revoke Ban does.
    Unban,
}

/// Bans, as far as Discord sent them.
#[derive(Clone, Debug, Default)]
pub struct BansPage {
    /// In Discord's order: the batches, then what searches found and bans
    /// made since.
    pub bans: Vec<Ban>,
    /// The last batch was full, so Discord may have more, after this
    /// user's id: the last batch's last, not a search's.
    pub more: bool,
    after: Option<String>,
    /// Discord is sending a batch or a search's bans.
    pub fetching: bool,
    /// Whether a search's bans, or a batch, didn't come, and why.
    failed: Option<(bool, String)>,
    /// The page shown, from 0.
    pub page: usize,
    /// What the search box has, and the search shown, once asked for.
    pub query: String,
    pub search: Option<String>,
    /// The ban shown, by the user's id.
    pub open: Option<String>,
    /// Discord is lifting the ban shown.
    pub unbanning: bool,
    /// The bans Discord is lifting, by user id, the one shown among them or
    /// put away meanwhile, so none is asked for twice.
    lifting: Vec<String>,
    /// Why Discord didn't lift it.
    pub open_error: Option<String>,
    /// A search asked for while Discord was sending bans, which goes once
    /// they came.
    waiting: Option<String>,
}

impl BansPage {
    pub(super) fn new(bans: Vec<Ban>) -> Self {
        Self {
            more: bans.len() == BANS_BATCH,
            after: bans.last().map(|ban| ban.user.id.clone()),
            bans,
            ..Default::default()
        }
    }

    /// Why Discord didn't send the bans last asked for.
    pub fn failed(&self) -> Option<&str> {
        self.failed.as_ref().map(|(_, why)| why.as_str())
    }

    /// The bans the search shows, or all of them.
    pub fn shown(&self) -> Vec<&Ban> {
        self.listed().collect()
    }

    /// Those [`Self::shown`] gives, one by one: a server's bans can be
    /// thousands, and a page shows a hundred.
    fn listed(&self) -> impl Iterator<Item = &Ban> {
        let search = self.search.as_deref().map(|search| {
            let (ids, names) = split(search);
            (ids, names.first().map(|name| name.to_lowercase()))
        });
        self.bans.iter().filter(move |ban| {
            let Some((ids, name)) = &search else {
                return true;
            };
            let user = &ban.user;
            ids.contains(&user.id.as_str())
                || name.as_ref().is_some_and(|name| {
                    user.name.to_lowercase().contains(name)
                        || user
                            .username
                            .as_ref()
                            .is_some_and(|username| username.to_lowercase().contains(name))
                })
        })
    }

    /// How many [`Self::shown`] gives.
    fn count(&self) -> usize {
        match self.search {
            Some(_) => self.listed().count(),
            None => self.bans.len(),
        }
    }

    /// Whether Discord may have bans past those fetched, which a page
    /// past them asks for; a search doesn't.
    fn may_have_more(&self) -> bool {
        self.more && self.search.is_none()
    }

    /// How many pages there are: one more than those fetched fill when
    /// Discord may have more, as in Discord's client.
    pub fn pages(&self) -> usize {
        self.count().div_ceil(BANS_PER_PAGE) + usize::from(self.may_have_more())
    }

    /// The bans on the page shown.
    pub fn on_page(&self) -> Vec<&Ban> {
        self.listed()
            .skip(self.page * BANS_PER_PAGE)
            .take(BANS_PER_PAGE)
            .collect()
    }

    /// Goes to a page, giving the user id to fetch the next batch after
    /// when it reaches past those fetched.
    pub(super) fn go(&mut self, page: usize) -> Option<String> {
        if page >= self.pages() {
            return None;
        }
        self.page = page;
        let past = (page + 1) * BANS_PER_PAGE > self.count();
        if past && self.may_have_more() && !self.fetching {
            self.fetching = true;
            self.failed = None;
            return self.after.clone();
        }
        None
    }

    /// Starts the search typed, giving the text to ask Discord with; a
    /// blank one shows every ban again.
    pub(super) fn search(&mut self) -> Option<String> {
        let query = self.query.trim().to_owned();
        self.page = 0;
        if query.is_empty() {
            self.search = None;
            self.forget_search();
            return None;
        }
        self.search = Some(query.clone());
        if self.fetching {
            self.waiting = Some(query);
            return None;
        }
        self.fetching = true;
        self.failed = None;
        Some(query)
    }

    /// Drops why a search failed, which no longer shows.
    fn forget_search(&mut self) {
        self.failed.take_if(|(searched, _)| *searched);
    }

    /// Discord didn't send a batch, or a search's bans, giving the search
    /// to ask it with next, as [`Self::fetched`] does.
    pub(super) fn refused(&mut self, searched: bool, why: String) -> Option<String> {
        let next = self.fetched();
        // One since cleared or typed over has nothing to say.
        if next.is_none() && (!searched || self.search.is_some()) {
            self.failed = Some((searched, why));
        }
        next
    }

    /// What to ask Discord again, after it didn't send it.
    pub(super) fn retry(&mut self) -> Option<BansAction> {
        if self.fetching {
            return None;
        }
        let (searched, _) = self.failed.take()?;
        let action = if searched {
            BansAction::Search(self.search.clone()?)
        } else {
            BansAction::More(self.after.clone()?)
        };
        self.fetching = true;
        Some(action)
    }

    /// Ends the fetch going on, giving the search waiting for it to ask
    /// Discord with next.
    pub(super) fn fetched(&mut self) -> Option<String> {
        self.fetching = false;
        let query = self.waiting.take()?;
        self.fetching = true;
        Some(query)
    }

    /// No answer can come any more: a ban being lifted stays, saying why.
    /// The list says why the bans being fetched didn't come. True if one
    /// being lifted isn't shown, so the page has to say why.
    pub(super) fn stopped(&mut self) -> bool {
        if self.fetching {
            let searched = self.search.is_some();
            self.waiting = None;
            self.refused(searched, STOPPED.to_owned());
        }
        let shown = std::mem::take(&mut self.unbanning);
        if shown {
            self.open_error = Some(STOPPED.to_owned());
        }
        std::mem::take(&mut self.lifting).len() > usize::from(shown)
    }

    /// Takes the search box's text; emptying it shows every ban again, as
    /// in Discord's client.
    pub(super) fn write(&mut self, query: String) {
        if query.trim().is_empty() && self.search.is_some() {
            self.search = None;
            self.waiting = None;
            self.forget_search();
            self.page = 0;
        }
        self.query = query;
    }

    /// Takes a batch, or a search's bans, after those fetched, giving the
    /// search to ask Discord with next, as [`Self::fetched`] does.
    pub(super) fn take(&mut self, bans: Vec<Ban>, searched: bool) -> Option<String> {
        self.failed = None;
        if !searched {
            self.more = bans.len() == BANS_BATCH;
            if let Some(last) = bans.last() {
                self.after = Some(last.user.id.clone());
            }
        }
        // Told apart by a set: comparing each with every one before it took
        // longer with each batch, on the window's thread.
        let mut known: HashSet<String> = self.bans.iter().map(|ban| ban.user.id.clone()).collect();
        self.bans.extend(
            bans.into_iter()
                .filter(|ban| known.insert(ban.user.id.clone())),
        );
        // An empty batch after a full one leaves no page past the last.
        self.page = self.page.min(self.pages().saturating_sub(1));
        self.fetched()
    }

    fn add(&mut self, ban: Ban) {
        if !self.bans.iter().any(|known| known.user.id == ban.user.id) {
            self.bans.push(ban);
        }
    }

    /// A ban made or lifted, here or elsewhere.
    pub(super) fn follow(&mut self, ban: Ban, banned: bool) {
        if banned {
            self.add(ban);
            return;
        }
        self.bans.retain(|known| known.user.id != ban.user.id);
        if self.open.as_ref() == Some(&ban.user.id) {
            self.close();
        }
        self.page = self.page.min(self.pages().saturating_sub(1));
    }

    pub fn open_ban(&self) -> Option<&Ban> {
        let open = self.open.as_ref()?;
        self.bans.iter().find(|ban| ban.user.id == *open)
    }

    /// Shows a ban, by the user's id; one Discord is lifting says so.
    pub(super) fn show(&mut self, user: String) {
        if self.bans.iter().any(|ban| ban.user.id == user) {
            self.close();
            self.unbanning = self.lifting.contains(&user);
            self.open = Some(user);
        }
    }

    /// Starts lifting the ban shown, giving its user's id, unless Discord
    /// is lifting it already.
    pub(super) fn lift(&mut self) -> Option<String> {
        let user = self.open.clone().filter(|_| !self.unbanning)?;
        self.unbanning = true;
        self.open_error = None;
        self.lifting.push(user.clone());
        Some(user)
    }

    /// Takes Discord's answer to lifting a ban, giving back a refusal whose
    /// ban isn't shown any more.
    pub(super) fn lifted(&mut self, user: &str, result: Result<(), String>) -> Result<(), String> {
        self.lifting.retain(|known| known != user);
        match result {
            Ok(()) => {
                let ban = self.bans.iter().find(|ban| ban.user.id == user).cloned();
                if let Some(ban) = ban {
                    self.follow(ban, false);
                }
                Ok(())
            }
            Err(error) if self.open.as_deref() == Some(user) => {
                self.unbanning = false;
                self.open_error = Some(error);
                Ok(())
            }
            refused => refused,
        }
    }

    pub(super) fn close(&mut self) {
        self.open = None;
        self.unbanning = false;
        self.open_error = None;
    }
}

/// A search's user ids and names, split at commas as Discord's client
/// splits it: an id is 17 to 19 digits.
fn split(query: &str) -> (Vec<&str>, Vec<&str>) {
    query
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .partition(|part| {
            (17..=19).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit())
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::RoleMember;

    fn ban(id: &str, name: &str, username: Option<&str>) -> Ban {
        Ban {
            user: RoleMember {
                id: id.into(),
                name: name.into(),
                username: username.map(str::to_owned),
                avatar: String::new(),
            },
            reason: None,
        }
    }

    #[test]
    fn an_empty_batch_leaves_no_page_past_and_a_search_waits_for_a_fetch() {
        let full = || -> Vec<Ban> {
            (0..BANS_BATCH)
                .map(|n| ban(&n.to_string(), "someone", None))
                .collect()
        };
        let mut page = BansPage::new(full());
        assert_eq!(page.go(10), Some("999".into()));
        assert_eq!(page.take(Vec::new(), false), None);
        assert_eq!((page.pages(), page.page), (10, 9), "no empty page");

        let mut page = BansPage::new(full());
        page.go(10);
        page.write("eve".into());
        assert_eq!(page.search(), None, "Discord is sending a batch");
        assert_eq!(page.take(Vec::new(), false), Some("eve".into()));
        assert!(page.fetching);
        assert_eq!(page.take(Vec::new(), true), None);
        assert!(!page.fetching);
    }

    #[test]
    fn a_batch_adds_only_the_bans_not_listed_yet() {
        let mut page = BansPage::new(vec![ban("1", "eve", None), ban("2", "mal", None)]);
        page.take(
            vec![
                ban("2", "mal", None),
                ban("3", "bob", None),
                ban("3", "bob", None),
            ],
            true,
        );
        let ids: Vec<&str> = page.bans.iter().map(|ban| ban.user.id.as_str()).collect();
        assert_eq!(ids, ["1", "2", "3"]);
    }

    #[test]
    fn bans_discord_didnt_send_are_asked_for_again() {
        let full: Vec<Ban> = (0..BANS_BATCH)
            .map(|n| ban(&n.to_string(), "someone", None))
            .collect();
        let mut page = BansPage::new(full);
        page.go(10);
        assert_eq!(page.refused(false, "no".into()), None);
        assert!(page.on_page().is_empty() && page.failed() == Some("no"));
        assert_eq!(page.retry(), Some(BansAction::More("999".into())));
        assert!(page.fetching && page.failed().is_none());
        assert_eq!(page.retry(), None, "one at a time");
        page.take(Vec::new(), false);

        // A search that failed is sent again, and clearing it says nothing.
        page.write("eve".into());
        page.search();
        page.refused(true, "no".into());
        assert_eq!(page.retry(), Some(BansAction::Search("eve".into())));
        page.refused(true, "no".into());
        page.write(String::new());
        assert_eq!(page.failed(), None);
    }

    #[test]
    fn a_full_batch_offers_a_page_past_it_which_fetches_the_next() {
        let bans: Vec<Ban> = (0..BANS_BATCH)
            .map(|n| ban(&n.to_string(), "someone", None))
            .collect();
        let mut page = BansPage::new(bans);
        assert_eq!(page.pages(), 11);
        assert_eq!(page.on_page().len(), BANS_PER_PAGE);
        assert_eq!(page.go(9), None);
        // A search's find doesn't move where the next batch starts.
        page.take(vec![ban("5000", "found", None)], true);
        assert_eq!(page.go(10), Some("999".into()));
        assert_eq!(page.go(10), None, "once");
        page.take(vec![ban("1000", "last", None)], false);
        assert!(!page.more);
        assert_eq!(page.pages(), 11);
        assert_eq!(page.on_page().len(), 2);
    }

    #[test]
    fn a_search_filters_by_the_first_name_and_every_id() {
        let mut page = BansPage::new(vec![
            ban("1", "Mallory", Some("mal")),
            ban("123456789012345678", "trent", None),
            ban("3", "Eve", Some("eavesdrop")),
        ]);
        page.write("MAL, 123456789012345678, eve".into());
        assert_eq!(page.search(), Some("MAL, 123456789012345678, eve".into()));
        let names: Vec<&str> = page
            .shown()
            .iter()
            .map(|ban| ban.user.name.as_str())
            .collect();
        assert_eq!(names, ["Mallory", "trent"], "only the first name counts");
        page.take(vec![ban("3", "Eve", None), ban("4", "Malcolm", None)], true);
        assert_eq!(page.shown().len(), 3);
        page.write(String::new());
        assert_eq!(page.shown().len(), 4);
    }
}
