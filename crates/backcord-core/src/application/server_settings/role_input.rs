//! What Roles does with what's done to it: the role list's search and
//! order, the editor's tabs and fields, and what Discord's client does at
//! once, making, copying and deleting roles and giving them to members.

use super::roles::{HolderChange, Listing, TakenHolder};
use super::*;
use crate::chat::{RoleAction, RoleChange, RoleDetail, RoleLink, RoleMember, ServerRoles};

/// Something done on Roles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoleInput {
    /// Filter the list by name.
    Search(String),
    /// Open a role in the editor, by id, or go back to the list.
    Open(Option<String>),
    Tab(RoleTab),
    Name(String),
    /// One of Discord's colours, or its default for none, or any other;
    /// a gradient keeps its second.
    Color(u32),
    /// A gradient's second colour.
    SecondaryColor(u32),
    /// Role Style: Solid, Gradient or Holographic, where the server's
    /// boosts allow the last two.
    Style(RoleStyle),
    /// A Unicode emoji for the role's icon, in a picture's place.
    Emoji(String),
    Hoist,
    Mentionable,
    /// Flip a permission, by its bit.
    Permission(u64),
    ClearPermissions,
    /// The Links tab's Clear all: the role's Linked Roles requirements go.
    ClearLinks,
    PermissionSearch(String),
    /// Move a role to a place in the list, 0 the top.
    Move {
        role: String,
        to: usize,
    },
    Create,
    Duplicate(String),
    /// Ask before deleting a role.
    Delete(String),
    /// Ask before taking the open role from a member.
    RemoveMember(String),
    /// Answer what Roles asked.
    Confirm,
    Cancel,
    MemberSearch(String),
    /// Open Add Members, search in it, pick or unpick someone, add those
    /// picked, or close it.
    AddMembers,
    FindCandidates(String),
    Pick(String),
    AddPicked,
    CloseAdding,
    /// View the server as a role holds it, from its menu.
    ViewAs(String),
    /// Who loses what by this change, over the page, or close it.
    Check(Option<crate::chat::RoleCheckAsk>),
    /// Two roles, by id, side by side over the page, or close it.
    Compare(Option<[String; 2]>),
    /// Manage Members' From a List (`many_members.rs`).
    Many(ManyInput),
    /// The roles with a lot of power, or those nobody uses, over the list,
    /// or close it.
    Report(Option<RoleReport>),
}

impl Application {
    /// What this account may do on a server's Roles.
    pub fn role_rules(&self, server: &str) -> RoleRules {
        #[cfg(feature = "discord")]
        if let Some((known, _, me)) = self.discord_place(server) {
            let roles = &known.marks.roles;
            let without = roles
                .iter()
                .map(|role| {
                    let rest: Vec<String> =
                        roles.iter().filter(|held| *held != role).cloned().collect();
                    (role.clone(), known.server_permissions(me, &rest))
                })
                .collect();
            return RoleRules {
                owner: known.owner_id.as_deref() == Some(me),
                top: known.top_position(roles),
                roles: roles.clone(),
                held: known.server_permissions(me, roles),
                without,
            };
        }
        let _ = server;
        RoleRules {
            // Nothing is this account's to change without Discord.
            top: i64::MIN,
            ..Default::default()
        }
    }

    pub(crate) fn role_input(&mut self, input: RoleInput) -> Vec<Effect> {
        if let RoleInput::ViewAs(role) = input {
            return self.view_as_role(role);
        }
        if let RoleInput::Check(ask) = input {
            return self.check_roles(ask);
        }
        if let RoleInput::Compare(roles) = input {
            self.compare_roles(roles);
            return vec![];
        }
        if let RoleInput::Many(input) = input {
            return self.many_input(input);
        }
        let Some(settings) = self.state.server_settings.as_ref() else {
            return vec![];
        };
        let rules = self.role_rules(&settings.server);
        let Some(settings) = self.state.server_settings.as_mut() else {
            return vec![];
        };
        let server = settings.server.clone();
        let changed = settings.changed();
        let saving = settings.saving;
        settings.edited();
        let Some(Page::Roles(page)) = settings.page.as_mut() else {
            return vec![];
        };
        // A list still to come was read before what's done now.
        let listing = page.awaits_list();
        let action = |action: RoleAction| {
            vec![Effect::Backend(Command::Discord(
                DiscordCommand::RoleAction {
                    server: server.clone(),
                    action,
                },
            ))]
        };
        // A role this account may change, as the page has it.
        let unlocked = |page: &RolesPage, id: &str| {
            page.role(id)
                .is_some_and(|role| rules.lock(id, role.position).is_none())
        };
        // Neither managed nor @everyone: one people hold by hand.
        let assignable = |page: &RolesPage, id: &str| {
            unlocked(page, id)
                && !page.is_everyone(id)
                && page.role(id).is_some_and(|role| role.managed.is_none())
        };
        match input {
            RoleInput::Search(text) => page.search = text,
            RoleInput::PermissionSearch(text) => page.permission_search = text,
            RoleInput::MemberSearch(text) => {
                let held = page.open_role().map_or(0, |role| role.members);
                if let Some(draft) = &mut page.open {
                    draft.member_search = text;
                    if let Some(query) = draft.search_all(held)
                        && !matches!(&draft.searched, Some((known, Ok(_))) if *known == query)
                    {
                        draft.searched = None;
                        return action(RoleAction::FindHolders {
                            role: draft.id.clone(),
                            query,
                        });
                    }
                }
            }
            RoleInput::Open(id) => {
                if page.role_changed() {
                    settings.nudge = settings.nudge.wrapping_add(1);
                    return vec![];
                }
                // An icon still being read was for the role left.
                settings.reading = None;
                page.adding = None;
                page.hide_many();
                page.report = None;
                page.confirm = None;
                page.permission_search.clear();
                page.open = id.as_deref().and_then(|id| {
                    let role = page.role(id)?;
                    // @everyone has only permissions to show.
                    let tab = if page.is_everyone(id) {
                        RoleTab::Permissions
                    } else {
                        RoleTab::Display
                    };
                    Some(RoleDraft::new(role, tab))
                });
            }
            RoleInput::ClearLinks => {
                let Some(id) = page.open.as_ref().map(|draft| draft.id.clone()) else {
                    return vec![];
                };
                let assignable = assignable(page, &id);
                let Some(draft) = page.open.as_mut() else {
                    return vec![];
                };
                let any = matches!(&draft.links, Some(Ok(groups)) if !groups.is_empty());
                if !assignable || !any || draft.clearing_links {
                    return vec![];
                }
                draft.clearing_links = true;
                // Why the last try didn't go through.
                settings.error = None;
                return action(RoleAction::ClearLinks(id));
            }
            RoleInput::Tab(tab) => {
                let everyone = page
                    .open
                    .as_ref()
                    .is_some_and(|draft| page.is_everyone(&draft.id));
                let Some(draft) = &mut page.open else {
                    return vec![];
                };
                if everyone && tab != RoleTab::Permissions {
                    return vec![];
                }
                draft.tab = tab;
                // What didn't come is asked for again, by Try Again too.
                draft.members.take_if(|members| members.is_err());
                draft.links.take_if(|links| links.is_err());
                if tab == RoleTab::Members && draft.members.is_none() {
                    return action(RoleAction::Members(draft.id.clone()));
                }
                if tab == RoleTab::Links && draft.links.is_none() {
                    return action(RoleAction::Links(draft.id.clone()));
                }
            }
            RoleInput::Name(_)
            | RoleInput::Color(_)
            | RoleInput::SecondaryColor(_)
            | RoleInput::Style(_)
            | RoleInput::Hoist
            | RoleInput::Mentionable
            | RoleInput::Permission(_)
            | RoleInput::ClearPermissions => {
                let Some(id) = page.open.as_ref().map(|draft| draft.id.clone()) else {
                    return vec![];
                };
                if saving || !unlocked(page, &id) {
                    return vec![];
                }
                let everyone = page.is_everyone(&id);
                let Some(draft) = &mut page.open else {
                    return vec![];
                };
                match input {
                    RoleInput::Name(text) if !everyone => draft.name = text,
                    RoleInput::Color(color) if !everyone => {
                        // A gradient keeps its second colour; a solid or
                        // holographic role becomes a solid one.
                        if draft.style() == RoleStyle::Gradient {
                            draft.color = color;
                        } else {
                            draft.color = if color == DEFAULT_ROLE_COLOR {
                                0
                            } else {
                                color
                            };
                            draft.secondary_color = None;
                            draft.tertiary_color = None;
                        }
                    }
                    RoleInput::SecondaryColor(color)
                        if !everyone && draft.style() == RoleStyle::Gradient =>
                    {
                        draft.secondary_color = Some(color);
                    }
                    RoleInput::Style(style) if !everyone => match style {
                        RoleStyle::Solid => {
                            // A gradient starts from the default colour,
                            // which a solid role has as none.
                            if draft.color == DEFAULT_ROLE_COLOR {
                                draft.color = 0;
                            }
                            draft.secondary_color = None;
                            draft.tertiary_color = None;
                        }
                        _ if !page.original.role_styles => {}
                        RoleStyle::Gradient => {
                            let was = draft.style();
                            if was == RoleStyle::Holographic || draft.color == 0 {
                                draft.color = DEFAULT_ROLE_COLOR;
                            }
                            draft.secondary_color = Some(match was {
                                RoleStyle::Gradient => {
                                    draft.secondary_color.unwrap_or(DEFAULT_ROLE_COLOR)
                                }
                                _ => DEFAULT_ROLE_COLOR,
                            });
                            draft.tertiary_color = None;
                        }
                        RoleStyle::Holographic => {
                            let (first, second, third) = HOLOGRAPHIC;
                            draft.color = first;
                            draft.secondary_color = Some(second);
                            draft.tertiary_color = Some(third);
                        }
                    },
                    RoleInput::Hoist if !everyone => draft.hoist = !draft.hoist,
                    RoleInput::Mentionable if !everyone => draft.mentionable = !draft.mentionable,
                    RoleInput::Permission(bit) => {
                        let on = draft.permissions & bit != 0;
                        if rules.permission_lock(&id, bit, on).is_none() {
                            draft.permissions ^= bit;
                        }
                    }
                    RoleInput::ClearPermissions => {
                        let all = draft.permissions;
                        let held = (0..64)
                            .map(|bit| 1u64 << bit)
                            .filter(|bit| all & bit != 0)
                            .all(|bit| rules.permission_lock(&id, bit, true).is_none());
                        if held {
                            draft.permissions = 0;
                        }
                    }
                    _ => {}
                }
            }
            RoleInput::Emoji(text) => {
                let emoji = text.trim();
                // Only an emoji: ASCII alone is no emoji, though a keycap
                // has a digit in it.
                if saving || !page.icon_editable(&rules) || emoji.is_ascii() {
                    return vec![];
                }
                let picture = page.open_role().is_some_and(|role| role.icon.is_some());
                let Some(draft) = &mut page.open else {
                    return vec![];
                };
                draft.emoji = Some(emoji.to_owned());
                draft.icon = if picture {
                    PictureEdit::Reset
                } else {
                    PictureEdit::Keep
                };
                // A picture still being read would take the emoji's place.
                settings.reading = None;
            }
            RoleInput::Move { role, to } => {
                if !saving {
                    let locked: Vec<String> = page
                        .order
                        .iter()
                        .filter(|id| !unlocked(page, id))
                        .cloned()
                        .collect();
                    page.move_role(&role, to, |id| locked.iter().any(|known| known == id));
                }
            }
            // Done before the page is borrowed.
            RoleInput::ViewAs(_)
            | RoleInput::Check(_)
            | RoleInput::Compare(_)
            | RoleInput::Many(_) => {}
            RoleInput::Report(report) => page.report = report,
            RoleInput::Create => {
                // An icon being read is a change to come.
                if changed || saving || listing || settings.reading.is_some() {
                    settings.nudge = settings.nudge.wrapping_add(1);
                    return vec![];
                }
                settings.saving = true;
                settings.error = None;
                return action(RoleAction::Create);
            }
            RoleInput::Duplicate(id) => {
                if changed || saving || listing || settings.reading.is_some() {
                    settings.nudge = settings.nudge.wrapping_add(1);
                    return vec![];
                }
                if !assignable(page, &id) {
                    return vec![];
                }
                let Some(role) = page.role(&id) else {
                    return vec![];
                };
                let name = page.copy_name(&role.name);
                let copy = RoleChange {
                    id: role.id.clone(),
                    name: name.clone(),
                    permissions: role.permissions,
                    color: role.color,
                    secondary_color: role.secondary_color,
                    tertiary_color: role.tertiary_color,
                    hoist: role.hoist,
                    mentionable: role.mentionable,
                    icon: None,
                    unicode_emoji: role.unicode_emoji.clone(),
                };
                settings.saving = true;
                settings.error = None;
                return action(RoleAction::Duplicate {
                    role: Box::new(copy),
                    name,
                });
            }
            RoleInput::Delete(id) => {
                if assignable(page, &id) {
                    page.confirm = Some(RoleConfirm::Delete(id));
                }
            }
            RoleInput::RemoveMember(member) => {
                let Some(id) = page.open.as_ref().map(|draft| draft.id.clone()) else {
                    return vec![];
                };
                let found = page
                    .shown_members()
                    .into_iter()
                    .find(|known| known.id == member)
                    .cloned();
                if let Some(member) = found
                    && assignable(page, &id)
                {
                    page.confirm = Some(RoleConfirm::RemoveMember(member));
                }
            }
            RoleInput::Cancel => page.confirm = None,
            RoleInput::Confirm => match page.confirm.take() {
                Some(RoleConfirm::Delete(id)) => {
                    if changed || saving || listing {
                        page.confirm = Some(RoleConfirm::Delete(id));
                        settings.nudge = settings.nudge.wrapping_add(1);
                        return vec![];
                    }
                    settings.saving = true;
                    settings.error = None;
                    return action(RoleAction::Delete(id));
                }
                Some(RoleConfirm::RemoveMember(member)) => {
                    let Some(draft) = &mut page.open else {
                        return vec![];
                    };
                    // The others stay listed, in place, until Discord's
                    // answer lists them anew or says why not.
                    let mut taken = TakenHolder {
                        member: member.clone(),
                        listed: None,
                        searched: None,
                    };
                    if let Some(Ok(listed)) = &mut draft.members {
                        taken.listed = listed.iter().position(|known| known.id == member.id);
                        listed.retain(|known| known.id != member.id);
                    } else {
                        draft.members = None;
                    }
                    // The search's own list loses them too.
                    if let Some((text, Ok(found))) = &mut draft.searched {
                        taken.searched = found
                            .iter()
                            .position(|known| known.id == member.id)
                            .map(|at| (text.clone(), at));
                        found.retain(|known| known.id != member.id);
                    }
                    let role = draft.id.clone();
                    if let Some(known) = page.original.roles.iter_mut().find(|r| r.id == role) {
                        known.members = known.members.saturating_sub(1);
                    }
                    page.changing.push(HolderChange {
                        role: role.clone(),
                        members: vec![member.id.clone()],
                        taken: Some(taken),
                        counted: true,
                    });
                    return action(RoleAction::RemoveMember {
                        role,
                        member: member.id,
                    });
                }
                None => {}
            },
            RoleInput::AddMembers => {
                let Some(id) = page.open.as_ref().map(|draft| draft.id.clone()) else {
                    return vec![];
                };
                if assignable(page, &id) {
                    page.adding = Some(AddMembers {
                        finding: true,
                        ..AddMembers::default()
                    });
                    return action(RoleAction::FindMembers(String::new()));
                }
            }
            RoleInput::FindCandidates(query) => {
                if let Some(adding) = &mut page.adding {
                    adding.query.clone_from(&query);
                    adding.finding = true;
                    adding.failed = None;
                    return action(RoleAction::FindMembers(query));
                }
            }
            RoleInput::Pick(member) => {
                let Some(adding) = &mut page.adding else {
                    return vec![];
                };
                if let Some(at) = adding.chosen.iter().position(|known| known.id == member) {
                    adding.chosen.remove(at);
                } else if adding.chosen.len() < ADD_MEMBERS_LIMIT
                    && let Some(found) = adding.found.iter().find(|known| known.id == member)
                {
                    adding.chosen.push(found.clone());
                }
            }
            RoleInput::AddPicked => {
                let Some(adding) = page.adding.take() else {
                    return vec![];
                };
                let Some(draft) = &mut page.open else {
                    return vec![];
                };
                if adding.chosen.is_empty() {
                    return vec![];
                }
                // Those added show, whoever was searched for before.
                draft.member_search.clear();
                draft.searched = None;
                let role = draft.id.clone();
                let members: Vec<String> =
                    adding.chosen.iter().map(|added| added.id.clone()).collect();
                let count = adding.chosen.len() as u64;
                if let Some(Ok(listed)) = &mut draft.members {
                    listed.extend(adding.chosen);
                } else {
                    draft.members = None;
                }
                if let Some(known) = page.original.roles.iter_mut().find(|r| r.id == role) {
                    known.members += count;
                }
                page.changing.push(HolderChange {
                    role: role.clone(),
                    members: members.clone(),
                    taken: None,
                    counted: true,
                });
                return action(RoleAction::AddMembers { role, members });
            }
            RoleInput::CloseAdding => page.adding = None,
        }
        vec![]
    }

    /// The members holding a role, as Discord sent them, and how many hold
    /// it, once a change to them makes it differ.
    pub(crate) fn role_holders(
        &mut self,
        server: String,
        role: String,
        result: Result<Vec<RoleMember>, String>,
        count: Option<u64>,
    ) -> Vec<Effect> {
        let Some(Page::Roles(page)) = self
            .state
            .server_settings
            .as_mut()
            .filter(|settings| settings.server == server)
            .and_then(|settings| settings.page.as_mut())
        else {
            return vec![];
        };
        // What Discord says stands: a refusal after it has nothing to undo.
        if result.is_ok() || count.is_some() {
            page.changing.retain(|change| change.role != role);
        }
        if let Some(wait) = &mut page.listing {
            wait.counted.push(role.clone());
        }
        // Without a count, no fewer than those listed.
        let least = result.as_ref().map_or(0, |listed| listed.len() as u64);
        if let Some(known) = page
            .original
            .roles
            .iter_mut()
            .find(|known| known.id == role)
        {
            known.members = count.unwrap_or(known.members.max(least));
        }
        let mut first = false;
        if let Some(draft) = page.open.as_mut().filter(|draft| draft.id == role) {
            first = !matches!(draft.members, Some(Ok(_)));
            draft.members = Some(result);
        }
        // A search written while they were on their way.
        let held = page.open_role().map_or(0, |role| role.members);
        let Some(draft) = page.open.as_ref().filter(|draft| draft.id == role) else {
            return vec![];
        };
        let Some(query) = draft
            .search_all(held)
            .filter(|_| first && draft.searched.is_none())
        else {
            return vec![];
        };
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::RoleAction {
                server,
                action: RoleAction::FindHolders { role, query },
            },
        ))]
    }

    /// Discord refused to give a role to members (`added`), or to take it
    /// from one: they and the count are as before, and the page says why.
    pub(crate) fn role_members_refused(
        &mut self,
        server: &str,
        role: &str,
        members: &[String],
        added: bool,
        why: String,
    ) {
        let Some(settings) = self
            .state
            .server_settings
            .as_mut()
            .filter(|settings| settings.server == server)
        else {
            return;
        };
        let Some(Page::Roles(page)) = settings.page.as_mut() else {
            return;
        };
        page.holders_kept(role, members, added);
        // Without a list to go back to, it would load for good.
        if let Some(draft) = page.open.as_mut().filter(|draft| draft.id == role)
            && draft.members.is_none()
        {
            draft.members = Some(Err(why.clone()));
        }
        settings.error = Some(why);
    }

    /// The list that was to follow a new role, by its id, won't come: Save
    /// waits for it no more. Whatever else is being saved goes on.
    pub(crate) fn role_unlisted(&mut self, server: &str, role: &str) {
        if let Some(settings) = self.state.server_settings.as_mut()
            && settings.server == server
            && let Some(Page::Roles(page)) = settings.page.as_mut()
        {
            page.listing.take_if(|wait| wait.made == role);
        }
    }

    /// Discord made a role: it opens among those known. The others' list is
    /// still to come (`listing`), which Save waits for, or won't.
    pub(crate) fn role_made(&mut self, server: &str, role: RoleDetail, listing: bool) {
        if self.left_answered(server) {
            return;
        }
        let Some(settings) = self
            .state
            .server_settings
            .as_mut()
            .filter(|settings| settings.saving && settings.server == server)
        else {
            return;
        };
        settings.saving = false;
        if let Some(Page::Roles(page)) = settings.page.as_mut() {
            page.listing = listing.then(|| Listing {
                made: role.id.clone(),
                ..Listing::default()
            });
            page.made(role);
        }
    }

    /// Whether `server`'s open Roles wait for the list that follows `made`,
    /// a role just made, by its id: one that follows another is older.
    pub(super) fn roles_listing(&self, server: &str, made: Option<&str>) -> bool {
        self.state.server_settings.as_ref().is_some_and(|settings| {
            settings.server == server
                && matches!(&settings.page, Some(Page::Roles(page))
                    if page.listing.as_ref().is_some_and(|wait| made == Some(wait.made.as_str())))
        })
    }

    /// Takes in that list.
    pub(super) fn roles_listed(&mut self, now: ServerRoles) {
        if let Some(settings) = self.state.server_settings.as_mut()
            && let Some(Page::Roles(page)) = settings.page.as_mut()
        {
            page.listed_anew(now);
        }
        self.compare_roles_again();
    }

    /// The members holding a role that a search of all of them found, or
    /// why not, unless something else was typed since.
    pub(crate) fn role_searched(
        &mut self,
        server: &str,
        role: &str,
        query: String,
        result: Result<Vec<RoleMember>, String>,
    ) {
        if let Some(settings) = self.state.server_settings.as_mut()
            && settings.server == server
            && let Some(Page::Roles(page)) = settings.page.as_mut()
            && let Some(draft) = page.open.as_mut()
            && draft.id == role
            && draft.member_search.trim() == query
        {
            draft.searched = Some((query, result));
        }
    }

    /// Discord didn't search for Add Members' text, which says why.
    pub(crate) fn role_find_failed(&mut self, server: &str, query: &str, why: String) {
        if let Some(settings) = self.state.server_settings.as_mut()
            && settings.server == server
            && let Some(Page::Roles(page)) = settings.page.as_mut()
            && let Some(adding) = page.adding.as_mut()
            && adding.query == query
        {
            adding.finding = false;
            adding.failed = Some(why);
        }
    }

    /// A role's Linked Roles requirements as Discord sent them, or why
    /// not, for its open Links tab.
    pub(crate) fn role_links(
        &mut self,
        server: String,
        role: String,
        result: Result<Vec<Vec<RoleLink>>, String>,
    ) {
        let Some(settings) = self
            .state
            .server_settings
            .as_mut()
            .filter(|settings| settings.server == server)
        else {
            return;
        };
        let Some(Page::Roles(page)) = settings.page.as_mut() else {
            return;
        };
        if let Some(draft) = page.open.as_mut().filter(|draft| draft.id == role) {
            draft.clearing_links = false;
            // A failed Clear all keeps what was listed, and says why.
            match (&draft.links, result) {
                (Some(Ok(_)), Err(why)) => settings.error = Some(why),
                (_, result) => draft.links = Some(result),
            }
        }
    }

    /// Members Add Members found for its search, without those who hold
    /// the role already.
    pub(crate) fn role_candidates(
        &mut self,
        server: String,
        query: String,
        found: Vec<RoleMember>,
    ) {
        let Some(Page::Roles(page)) = self
            .state
            .server_settings
            .as_mut()
            .filter(|settings| settings.server == server)
            .and_then(|settings| settings.page.as_mut())
        else {
            return;
        };
        let holding: Vec<String> = match &page.open {
            Some(RoleDraft {
                members: Some(Ok(members)),
                ..
            }) => members.iter().map(|member| member.id.clone()).collect(),
            _ => vec![],
        };
        if let Some(adding) = page.adding.as_mut().filter(|adding| adding.query == query) {
            adding.finding = false;
            adding.failed = None;
            adding.found = found
                .into_iter()
                .filter(|member| !holding.contains(&member.id))
                .collect();
        }
    }

    /// A role made, changed or deleted elsewhere, or by this account,
    /// reaching an open Roles, even while Discord takes a change: one that
    /// fails leaves the page as Discord now has it.
    pub(crate) fn server_role_changed(
        &mut self,
        server: String,
        role: Option<RoleDetail>,
        gone: Option<String>,
    ) {
        let Some(Page::Roles(page)) = self
            .state
            .server_settings
            .as_mut()
            .filter(|settings| settings.server == server)
            .and_then(|settings| settings.page.as_mut())
        else {
            return;
        };
        if let Some(role) = role {
            if let Some(wait) = &mut page.listing {
                wait.changed.push(role.id.clone());
            }
            page.follow(role);
        }
        if let Some(gone) = gone {
            page.forget(&gone);
            if let Some(wait) = &mut page.listing {
                wait.changed.push(gone);
            }
        }
        self.compare_roles_again();
    }
}
