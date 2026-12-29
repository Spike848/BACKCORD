//! Manage Members' From a List: a role given to many members, or taken from
//! them, by the ids or usernames pasted. Who they are is asked first and
//! shown before anything changes; then they go as one paced job
//! (`paced.rs`), a member at a time, which waits out Discord's limits, shows
//! how far it is and stops. After it the dialog names those Discord refused,
//! each with why. See "Roles" in docs/discord/server-settings.md.

use std::collections::HashSet;

use super::*;
use crate::chat::{ListedMember, MemberChange, MemberLookup, PacedKind, PacedStep, RoleAction};

/// Something done in the dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManyInput {
    /// Opens it on the open role.
    Open,
    Text(String),
    /// Give the role (true) or take it (false).
    Adding(bool),
    /// Looks up those pasted, which changes nothing.
    Find,
    /// Changes those found, or those who didn't go the last time.
    Send,
    Close,
}

/// How the last job went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ManyDone {
    pub adding: bool,
    /// How many were changed.
    pub went: usize,
    /// Who Discord refused, by name, and why.
    pub failed: Vec<(String, String)>,
    /// Who wasn't reached before Stop, by name.
    pub missed: Vec<String>,
}

/// The dialog, while it's open, and its job while that goes on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ManyMembers {
    /// The role's id.
    pub role: String,
    pub text: String,
    /// The role is given, or taken.
    pub adding: bool,
    /// Discord is asked who they are.
    pub finding: bool,
    pub found: Option<MemberLookup>,
    pub error: Option<String>,
    pub done: Option<ManyDone>,
    /// Closed while its job goes on.
    pub hidden: bool,
    /// Those the job going on changes, by id; empty without one.
    sent: Vec<String>,
    /// Those Discord changed and those it refused, as it said.
    answered: Option<(HashSet<String>, Vec<String>)>,
}

impl ManyMembers {
    fn new(role: String) -> Self {
        Self {
            role,
            adding: true,
            ..Self::default()
        }
    }

    /// Whether its job goes on.
    pub fn sending(&self) -> bool {
        !self.sent.is_empty()
    }

    /// Those found the change is for.
    pub fn changes(&self) -> impl Iterator<Item = &ListedMember> {
        self.split(true)
    }

    /// Those found it does nothing to: they have the role already, or don't.
    pub fn already(&self) -> impl Iterator<Item = &ListedMember> {
        self.split(false)
    }

    fn split(&self, changes: bool) -> impl Iterator<Item = &ListedMember> {
        self.found
            .iter()
            .flat_map(|found| &found.found)
            .filter(move |member| (member.roles.contains(&self.role) != self.adding) == changes)
    }

    /// No answer can come any more.
    pub(super) fn stopped(&mut self, why: String) {
        if self.finding || self.sending() {
            self.finding = false;
            self.sent.clear();
            self.answered = None;
            self.error = Some(why);
        }
    }

    /// Notes what Discord said of `steps`, if they're this job's.
    fn note(&mut self, server: &str, steps: &[PacedStep], ok: bool) {
        for step in steps {
            let PacedStep::Member {
                server: of,
                user,
                change: MemberChange::Role { role, add },
            } = step
            else {
                continue;
            };
            if of != server
                || *role != self.role
                || *add != self.adding
                || !self.sent.contains(user)
            {
                continue;
            }
            let (went, failed) = self.answered.get_or_insert_default();
            if ok {
                went.insert(user.clone());
            } else {
                failed.push(user.clone());
            }
        }
    }

    /// The job ended: says how it went, and keeps those it didn't change, to
    /// try again.
    fn finish(&mut self, reasons: &[String]) {
        self.sent.clear();
        let Some((went, failed)) = self.answered.take() else {
            // Nobody was reached: stopped before it began, or no connection.
            self.error = Some(
                reasons
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "Stopped before anyone was changed.".to_owned()),
            );
            return;
        };
        let name = |id: &str| {
            self.found
                .iter()
                .flat_map(|found| &found.found)
                .find(|member| member.person.id == id)
                .map_or_else(|| id.to_owned(), |member| member.person.name.clone())
        };
        // A job tells its reasons in the order of those it failed at.
        let told = reasons.len() == failed.len();
        let done = ManyDone {
            adding: self.adding,
            went: went.len(),
            failed: failed
                .iter()
                .enumerate()
                .map(|(at, id)| {
                    let why = reasons.get(at).filter(|_| told).cloned();
                    (name(id), why.unwrap_or_default())
                })
                .collect(),
            missed: self
                .changes()
                .filter(|member| {
                    !went.contains(&member.person.id) && !failed.contains(&member.person.id)
                })
                .map(|member| member.person.name.clone())
                .collect(),
        };
        self.done = Some(done);
        if let Some(found) = &mut self.found {
            for member in &mut found.found {
                if went.contains(&member.person.id) {
                    if self.adding {
                        member.roles.push(self.role.clone());
                    } else {
                        member.roles.retain(|role| *role != self.role);
                    }
                }
            }
        }
    }
}

impl RolesPage {
    /// Whether people may be given `role` or lose it by hand, by this
    /// account.
    fn takes_people(&self, id: &str, rules: &RoleRules) -> bool {
        !self.is_everyone(id)
            && self.role(id).is_some_and(|role| {
                role.managed.is_none() && rules.lock(id, role.position).is_none()
            })
    }

    /// Puts From a List away; its job goes on, if there's one.
    pub(super) fn hide_many(&mut self) {
        match &mut self.many {
            Some(many) if many.sending() => many.hidden = true,
            many => *many = None,
        }
    }
}

impl Application {
    /// The open Roles, if it's `server`'s.
    fn many_page(&mut self, server: &str) -> Option<&mut RolesPage> {
        let settings = self
            .state
            .server_settings
            .as_mut()
            .filter(|settings| settings.server == server)?;
        match settings.page.as_mut()? {
            Page::Roles(page) => Some(page),
            _ => None,
        }
    }

    pub(super) fn many_input(&mut self, input: ManyInput) -> Vec<Effect> {
        let Some(server) = self
            .state
            .server_settings
            .as_ref()
            .map(|settings| settings.server.clone())
        else {
            return vec![];
        };
        let rules = self.role_rules(&server);
        let Some(page) = self.many_page(&server) else {
            return vec![];
        };
        if matches!(input, ManyInput::Open) {
            let Some(id) = page.open.as_ref().map(|draft| draft.id.clone()) else {
                return vec![];
            };
            if !page.takes_people(&id, &rules) {
                return vec![];
            }
            // The job going on shows again.
            match &mut page.many {
                Some(many) if many.sending() => many.hidden = false,
                many => *many = Some(ManyMembers::new(id)),
            }
            return vec![];
        }
        if matches!(input, ManyInput::Close) {
            page.hide_many();
            return vec![];
        }
        let allowed = page
            .many
            .as_ref()
            .is_some_and(|many| page.takes_people(&many.role, &rules));
        let Some(many) = page.many.as_mut().filter(|many| !many.sending()) else {
            return vec![];
        };
        match input {
            ManyInput::Text(text) => {
                many.text = text;
                many.found = None;
                many.finding = false;
                many.done = None;
                many.error = None;
            }
            ManyInput::Adding(adding) => {
                many.adding = adding;
                many.done = None;
                many.error = None;
            }
            ManyInput::Find if !many.finding => {
                let entries = list_entries(&many.text);
                many.found = None;
                many.done = None;
                if entries.is_empty() {
                    many.error = Some("Enter at least one user ID or username".to_owned());
                    return vec![];
                }
                if entries.len() > SELECT_LIMIT {
                    many.error = Some(format!("Enter {SELECT_LIMIT} entries or fewer"));
                    return vec![];
                }
                many.error = None;
                many.finding = true;
                return vec![Effect::Backend(Command::Discord(
                    DiscordCommand::MembersByList { server, entries },
                ))];
            }
            ManyInput::Send => {
                if !allowed {
                    many.error = Some("You may not give or take this role any more.".to_owned());
                    return vec![];
                }
                let users: Vec<String> = many
                    .changes()
                    .map(|member| member.person.id.clone())
                    .collect();
                if users.is_empty() {
                    return vec![];
                }
                let steps = users
                    .iter()
                    .map(|user| PacedStep::Member {
                        server: server.clone(),
                        user: user.clone(),
                        change: MemberChange::Role {
                            role: many.role.clone(),
                            add: many.adding,
                        },
                    })
                    .collect();
                many.sent = users;
                many.answered = None;
                many.done = None;
                many.error = None;
                return vec![self.paced_job(PacedKind::Members, steps)];
            }
            ManyInput::Find | ManyInput::Open | ManyInput::Close => {}
        }
        vec![]
    }

    /// Who those pasted are, if From a List asked.
    pub(in crate::application) fn many_listed(
        &mut self,
        server: &str,
        entries: &[String],
        result: &Result<MemberLookup, String>,
    ) {
        let Some(many) = self
            .many_page(server)
            .and_then(|page| page.many.as_mut())
            .filter(|many| many.finding && list_entries(&many.text) == entries)
        else {
            return;
        };
        many.finding = false;
        match result {
            Ok(found) => many.found = Some(found.clone()),
            Err(_) => many.error = Some("Couldn't look up members. Try again.".to_owned()),
        }
    }

    /// Discord answered changes to members, which may be From a List's.
    pub(in crate::application) fn many_answered(
        &mut self,
        went: &[PacedStep],
        failed: &[PacedStep],
    ) {
        let Some(server) = self
            .state
            .server_settings
            .as_ref()
            .map(|settings| settings.server.clone())
        else {
            return;
        };
        if let Some(many) = self
            .many_page(&server)
            .and_then(|page| page.many.as_mut())
            .filter(|many| many.sending())
        {
            many.note(&server, went, true);
            many.note(&server, failed, false);
        }
    }

    /// A paced job ended: From a List's says how it went, and who holds the
    /// role is asked again.
    pub(in crate::application) fn many_over(
        &mut self,
        kind: PacedKind,
        done: usize,
        total: usize,
        reasons: &[String],
    ) -> Vec<Effect> {
        if kind != PacedKind::Members {
            return vec![];
        }
        let Some(server) = self
            .state
            .server_settings
            .as_ref()
            .map(|settings| settings.server.clone())
        else {
            return vec![];
        };
        let Some(page) = self.many_page(&server) else {
            return vec![];
        };
        let Some(many) = page.many.as_mut().filter(|many| {
            // Without an answer it's this one's only if it reached nobody.
            many.sending() && (many.answered.is_some() || (done == 0 && total == many.sent.len()))
        }) else {
            return vec![];
        };
        many.finish(reasons);
        let role = many.role.clone();
        if many.hidden {
            page.many = None;
        }
        if done == 0 || page.role(&role).is_none() {
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::RoleAction {
                server,
                action: RoleAction::Recount(role),
            },
        ))]
    }
}
