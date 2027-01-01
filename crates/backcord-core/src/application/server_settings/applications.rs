//! Review Applications, Discord's Member Applications: a server's
//! applications to join, pending, approved or rejected, each with who
//! applied and when, by either end of the dates; opening one shows their
//! answers, and a pending one Approve and Reject. See "Member Applications" in
//! docs/discord/server-settings.md.

use crate::chat::{ApplicationStatus, ApplicationsAction, JoinRequest};

/// Something done on Review Applications.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApplicationInput {
    Tab(ApplicationStatus),
    /// Opens an application's answers, by id, or closes them.
    Open(String),
    /// Lists the oldest first, or the newest again.
    Sort,
    Approve(String),
    Reject(String),
}

/// Review Applications: the tab shown and its applications.
#[derive(Clone, Debug, Default)]
pub struct ApplicationsPage {
    pub status: ApplicationStatus,
    pub requests: Vec<JoinRequest>,
    /// How many the tab has; the pending tab's shows on its name.
    pub total: u64,
    pub pending: u64,
    pub open: Option<String>,
    /// The oldest come first, not the newest.
    pub oldest: bool,
    /// Discord is answering.
    pub busy: bool,
    pub error: Option<String>,
}

impl ApplicationsPage {
    pub fn new(requests: Vec<JoinRequest>, total: u64) -> Self {
        let mut page = Self {
            requests,
            total,
            pending: total,
            ..Self::default()
        };
        page.arrange();
        page
    }

    /// Puts the tab's applications in the order chosen, by the date each
    /// shows.
    fn arrange(&mut self) {
        if self.oldest {
            self.requests.sort_by_key(JoinRequest::dated);
        } else {
            self.requests
                .sort_by_key(|request| std::cmp::Reverse(request.dated()));
        }
    }

    /// Takes in a tab's list.
    pub(super) fn loaded(
        &mut self,
        status: ApplicationStatus,
        result: Result<(Vec<JoinRequest>, u64), String>,
    ) {
        if status != self.status {
            return;
        }
        self.busy = false;
        match result {
            Ok((requests, total)) => {
                if status == ApplicationStatus::Pending {
                    self.pending = total;
                }
                if !requests
                    .iter()
                    .any(|request| Some(&request.id) == self.open.as_ref())
                {
                    self.open = None;
                }
                self.requests = requests;
                self.arrange();
                self.total = total;
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
    }

    /// Follows an application made, reviewed or taken back anywhere: it
    /// joins the tab it's on now and leaves the one it was on, with the
    /// counts.
    pub(super) fn changed(
        &mut self,
        id: &str,
        status: Option<ApplicationStatus>,
        request: Option<JoinRequest>,
        created: bool,
    ) {
        let at = self.requests.iter().position(|known| known.id == id);
        let here = status == Some(self.status);
        match (at, request) {
            (Some(at), Some(request)) if here => {
                self.requests[at] = request;
                self.arrange();
            }
            (Some(_), None) if here => {}
            (Some(at), _) => {
                self.requests.remove(at);
                self.total = self.total.saturating_sub(1);
                if self.open.as_deref() == Some(id) {
                    self.open = None;
                }
            }
            (None, Some(request)) if here => {
                self.requests.push(request);
                self.total += 1;
                self.arrange();
            }
            (None, _) => {}
        }
        // Another tab open, Pending's count follows by itself: one made
        // waits, and one decided or taken back elsewhere no longer does.
        if self.status == ApplicationStatus::Pending {
            self.pending = self.total;
        } else if created && status == Some(ApplicationStatus::Pending) {
            self.pending += 1;
        } else if at.is_none() && !created && status != Some(ApplicationStatus::Pending) {
            self.pending = self.pending.saturating_sub(1);
        }
    }

    /// What an input asks of Discord.
    pub(super) fn input(&mut self, input: ApplicationInput) -> Option<ApplicationsAction> {
        if self.busy {
            return None;
        }
        let pending = |page: &Self, id: &str| {
            page.status == ApplicationStatus::Pending
                && page.requests.iter().any(|request| request.id == id)
        };
        let action = match input {
            ApplicationInput::Tab(status) => {
                // The tab shown is asked for again when it didn't come.
                let unsent = self.error.is_some() && self.requests.is_empty();
                if status == self.status && !unsent {
                    return None;
                }
                self.status = status;
                self.requests.clear();
                self.open = None;
                ApplicationsAction::Load(status)
            }
            ApplicationInput::Open(id) => {
                self.open = (self.open.as_ref() != Some(&id)).then_some(id);
                return None;
            }
            ApplicationInput::Sort => {
                self.oldest = !self.oldest;
                self.arrange();
                return None;
            }
            ApplicationInput::Approve(id) if pending(self, &id) => {
                ApplicationsAction::Decide { id, approve: true }
            }
            ApplicationInput::Reject(id) if pending(self, &id) => {
                ApplicationsAction::Decide { id, approve: false }
            }
            ApplicationInput::Approve(_) | ApplicationInput::Reject(_) => return None,
        };
        self.busy = true;
        self.error = None;
        Some(action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(id: &str) -> JoinRequest {
        JoinRequest {
            id: id.into(),
            user_id: format!("u{id}"),
            user: format!("User {id}"),
            ..Default::default()
        }
    }

    #[test]
    fn applications_go_by_the_date_they_show() {
        let at = |id: &str, created_ms, reviewed_ms| JoinRequest {
            created_ms,
            reviewed_ms,
            ..request(id)
        };
        let ids = |page: &ApplicationsPage| -> Vec<String> {
            page.requests
                .iter()
                .map(|request| request.id.clone())
                .collect()
        };
        let mut page = ApplicationsPage::new(vec![at("1", 10, 0), at("2", 20, 0)], 2);
        assert_eq!(ids(&page), ["2", "1"], "the newest first");
        assert_eq!(page.input(ApplicationInput::Sort), None);
        assert_eq!(ids(&page), ["1", "2"]);
        page.input(ApplicationInput::Tab(ApplicationStatus::Rejected));
        page.loaded(
            ApplicationStatus::Rejected,
            Ok((vec![at("3", 10, 50), at("4", 20, 40)], 2)),
        );
        assert_eq!(ids(&page), ["4", "3"], "by when they were reviewed");
    }

    #[test]
    fn applications_made_and_reviewed_elsewhere_follow() {
        use ApplicationStatus::{Approved, Pending, Rejected};
        let mut page = ApplicationsPage::new(vec![request("1")], 1);
        page.changed("2", Some(Pending), Some(request("2")), true);
        page.changed("2", Some(Pending), Some(request("2")), true);
        assert_eq!((page.requests.len(), page.total, page.pending), (2, 2, 2));
        page.input(ApplicationInput::Open("1".into()));
        page.changed("1", Some(Rejected), Some(request("1")), false);
        assert_eq!((page.requests.len(), page.pending), (1, 1));
        assert!(page.open.is_none());
        page.input(ApplicationInput::Tab(Approved));
        page.loaded(Approved, Ok((vec![], 0)));
        page.changed("3", Some(Pending), Some(request("3")), true);
        assert_eq!((page.requests.len(), page.pending), (0, 2));
        page.changed("3", Some(Approved), Some(request("3")), false);
        assert_eq!((page.requests.len(), page.pending), (1, 1));
        page.changed("3", None, None, false);
        assert!(page.requests.is_empty());
        // One turned down or taken back while another tab shows.
        page.changed("4", Some(Rejected), None, false);
        assert_eq!(page.pending, 0);
    }

    #[test]
    fn applications_are_reviewed_tab_by_tab() {
        let mut page = ApplicationsPage::new(vec![request("1"), request("2")], 2);
        page.input(ApplicationInput::Open("1".into()));
        assert_eq!(page.open.as_deref(), Some("1"));
        assert_eq!(
            page.input(ApplicationInput::Approve("1".into())),
            Some(ApplicationsAction::Decide {
                id: "1".into(),
                approve: true
            })
        );
        assert_eq!(
            page.input(ApplicationInput::Reject("2".into())),
            None,
            "busy"
        );
        page.loaded(ApplicationStatus::Pending, Ok((vec![request("2")], 1)));
        assert_eq!((page.pending, page.open.as_deref()), (1, None));
        assert_eq!(
            page.input(ApplicationInput::Tab(ApplicationStatus::Approved)),
            Some(ApplicationsAction::Load(ApplicationStatus::Approved))
        );
        page.loaded(ApplicationStatus::Approved, Ok((vec![request("1")], 1)));
        assert_eq!(page.pending, 1, "the pending count stays");
        assert_eq!(
            page.input(ApplicationInput::Tab(ApplicationStatus::Approved)),
            None,
            "it's listed already"
        );
        page.input(ApplicationInput::Tab(ApplicationStatus::Rejected));
        page.loaded(ApplicationStatus::Rejected, Err("no".into()));
        assert_eq!(
            page.input(ApplicationInput::Tab(ApplicationStatus::Rejected)),
            Some(ApplicationsAction::Load(ApplicationStatus::Rejected)),
            "a tab that didn't come is asked for again"
        );
        page.loaded(ApplicationStatus::Rejected, Ok((vec![], 0)));
        page.input(ApplicationInput::Tab(ApplicationStatus::Approved));
        page.loaded(ApplicationStatus::Approved, Ok((vec![request("1")], 1)));
        assert_eq!(
            page.input(ApplicationInput::Reject("1".into())),
            None,
            "only a pending one is decided"
        );
    }
}
