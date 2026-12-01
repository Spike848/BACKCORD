//! Review Applications, Discord's Member Applications: a server's
//! applications to join, pending, approved or rejected, each with who
//! applied and when; opening one shows their answers, and a pending one
//! Approve and Reject. See "Member Applications" in
//! docs/discord/server-settings.md.

use crate::chat::{ApplicationStatus, ApplicationsAction, JoinRequest};

/// Something done on Review Applications.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApplicationInput {
    Tab(ApplicationStatus),
    /// Opens an application's answers, by id, or closes them.
    Open(String),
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
    /// Discord is answering.
    pub busy: bool,
    pub error: Option<String>,
}

impl ApplicationsPage {
    pub fn new(requests: Vec<JoinRequest>, total: u64) -> Self {
        Self {
            requests,
            total,
            pending: total,
            ..Self::default()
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
                self.total = total;
                self.error = None;
            }
            Err(error) => self.error = Some(error),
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
                if status == self.status {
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
            page.input(ApplicationInput::Reject("1".into())),
            None,
            "only a pending one is decided"
        );
    }
}
