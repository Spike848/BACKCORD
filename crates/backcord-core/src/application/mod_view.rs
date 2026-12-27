//! Mod View: Discord's panel on one member of a server, for those who
//! moderate it. It opens from the member's menu or their profile's More
//! ("Open in Mod View"), and asks Discord, as its client does, for the
//! member by their id with `POST /guilds/{id}/members-search` (when they
//! joined, how, Discord's signals) and for their newest messages with the
//! server's message search, `author_id` theirs. Their roles, the
//! permissions those give and what this account may do to them are the
//! service's, read as the window draws, so a role given or taken shows at
//! once. See "Mod View" in docs/discord/server-settings.md.

use super::*;
use crate::chat::{ListedMember, ModViewMessages, Permission};

/// How many of the newest things moderators did to them Mod View lists.
const ACTIONS_SHOWN: usize = 10;

/// The permissions this account needs in a server for Mod View, as for its
/// Members: any of them.
pub(super) const MODERATES: [Permission; 6] = [
    Permission::ManageServer,
    Permission::Ban,
    Permission::Kick,
    Permission::Moderate,
    Permission::ManageRoles,
    Permission::ManageNicknames,
];

/// Mod View, while it's open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModView {
    /// The server, by its server id.
    pub server: String,
    /// Where it opened: the place the member's menu was in, which its
    /// actions act in.
    pub place: String,
    pub user: String,
    /// The member as Discord's member search finds them; none when it
    /// doesn't.
    pub member: Fetched<Option<ListedMember>>,
    /// Their messages in the server, newest first.
    pub messages: Fetched<ModViewMessages>,
    /// What moderators did to them lately, newest first, as Audit Log words
    /// it; none without View Audit Log.
    pub actions: Option<Fetched<Vec<AuditRow>>>,
}

/// Something Mod View asked Discord for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Fetched<T> {
    #[default]
    Loading,
    Found(T),
    /// Why it didn't come.
    Failed(String),
}

impl<T> Fetched<T> {
    pub fn found(&self) -> Option<&T> {
        match self {
            Fetched::Found(found) => Some(found),
            _ => None,
        }
    }
}

impl<T> From<Result<T, String>> for Fetched<T> {
    fn from(result: Result<T, String>) -> Self {
        match result {
            Ok(found) => Fetched::Found(found),
            Err(why) => Fetched::Failed(why),
        }
    }
}

impl<T> Fetched<T> {
    /// No answer can come any more.
    fn stopped(&mut self) {
        if matches!(self, Fetched::Loading) {
            *self = Fetched::Failed(STOPPED.into());
        }
    }

    fn failed(&self) -> bool {
        matches!(self, Fetched::Failed(_))
    }
}

impl ModView {
    /// No answer can come any more: what was on its way says why, and may
    /// be tried again.
    pub(super) fn stopped(&mut self) {
        self.member.stopped();
        self.messages.stopped();
        if let Some(actions) = &mut self.actions {
            actions.stopped();
        }
    }

    /// Something didn't come, so Try Again shows.
    pub fn failed(&self) -> bool {
        self.member.failed()
            || self.messages.failed()
            || self.actions.as_ref().is_some_and(Fetched::failed)
    }
}

/// A member's permissions in the server, as Mod View sums them up.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModPermissions {
    /// The titles of the elevated ones they hold, those Discord asks
    /// moderators' two-factor authentication for, in Discord's order.
    pub elevated: Vec<&'static str>,
    /// How many permissions they hold in all.
    pub all: usize,
}

impl Application {
    /// Whether a member's menu in `place` offers Mod View: another member
    /// of a Discord server where this account moderates.
    pub fn offers_mod_view(&self, place: &str, user: &str) -> bool {
        #[cfg(feature = "discord")]
        {
            self.is_member_place(place, user)
                && self.state.relation(user) != Relation::Me
                && MODERATES
                    .into_iter()
                    .any(|permission| self.may_in_server(place, permission))
        }
        #[cfg(not(feature = "discord"))]
        {
            let _ = (place, user);
            false
        }
    }

    pub(super) fn open_mod_view(&mut self, place: String, user: String) -> Vec<Effect> {
        #[cfg(feature = "discord")]
        {
            if !self.offers_mod_view(&place, &user) {
                return vec![];
            }
            let Some((server, _, _)) = self.discord_place(&place) else {
                return vec![];
            };
            let server = discord::server_id(&server.id);
            let audits = self.may_in_server(&place, Permission::ViewAuditLog);
            self.state.mod_view = Some(ModView {
                server: server.clone(),
                place,
                user: user.clone(),
                member: Fetched::Loading,
                messages: Fetched::Loading,
                actions: audits.then_some(Fetched::Loading),
            });
            let mut effects = vec![Effect::Backend(Command::Discord(DiscordCommand::ModView {
                server: server.clone(),
                user: user.clone(),
            }))];
            if audits {
                effects.push(Effect::Backend(Command::Discord(
                    DiscordCommand::AuditLog {
                        server,
                        query: chat::AuditQuery {
                            target: Some(user),
                            ..chat::AuditQuery::default()
                        },
                    },
                )));
            }
            effects
        }
        #[cfg(not(feature = "discord"))]
        {
            let _ = (place, user);
            vec![]
        }
    }

    /// Mod View's Try Again: asks for everything anew, once something in it
    /// didn't come.
    pub(super) fn retry_mod_view(&mut self) -> Vec<Effect> {
        let asked = self
            .state
            .mod_view
            .as_ref()
            .filter(|shown| shown.failed())
            .map(|shown| (shown.place.clone(), shown.user.clone()));
        asked.map_or_else(Vec::new, |(place, user)| self.open_mod_view(place, user))
    }

    /// Show All in Audit Log: Mod View closes for the server's Audit Log,
    /// showing only what was done to its member.
    pub(super) fn mod_view_audit_log(&mut self) -> Vec<Effect> {
        let Some(shown) = self.state.mod_view.clone() else {
            return vec![];
        };
        if !self
            .settings_sections(&shown.server)
            .contains(&chat::SettingsSection::AuditLog)
        {
            return vec![];
        }
        let name = self
            .state
            .person(&shown.user)
            .map(|person| person.name)
            .or_else(|| {
                let member = shown.member.found()?.as_ref()?;
                Some(member.person.name.clone())
            })
            .unwrap_or_else(|| shown.user.clone());
        self.state.mod_view = None;
        self.open_audit_log_of(shown.server, shown.user, name)
    }

    /// What Discord found for Mod View, if it's still open on them.
    pub(super) fn mod_view_loaded(
        &mut self,
        server: String,
        user: String,
        member: Result<Option<ListedMember>, String>,
        messages: Result<ModViewMessages, String>,
    ) {
        if let Some(shown) = self
            .state
            .mod_view
            .as_mut()
            .filter(|shown| shown.server == server && shown.user == user)
        {
            shown.member = member.into();
            shown.messages = messages.into();
        }
    }

    /// What the audit log has of `user`, if Mod View is still open on them.
    pub(super) fn mod_view_audited(
        &mut self,
        server: &str,
        user: &str,
        result: Result<crate::chat::AuditLog, String>,
    ) {
        let open = self
            .state
            .mod_view
            .as_ref()
            .is_some_and(|shown| shown.server == server && shown.user == user);
        if !open {
            return;
        }
        let rows = result.map(|log| {
            let mut rows = self.audit_rows(server, log);
            rows.truncate(ACTIONS_SHOWN);
            rows
        });
        if let Some(shown) = self.state.mod_view.as_mut() {
            shown.actions = Some(rows.into());
        }
    }

    /// Whether new members of a server agree to its rules before talking,
    /// so Mod View says whether one did.
    pub fn asks_rules(&self, server: &str) -> bool {
        #[cfg(feature = "discord")]
        {
            self.discord_place(server)
                .is_some_and(|(server, _, _)| server.rules_gate)
        }
        #[cfg(not(feature = "discord"))]
        {
            let _ = server;
            false
        }
    }

    /// A member's permissions in the server `place` is in, summed up.
    pub fn mod_permissions(&self, place: &str, user: &str) -> ModPermissions {
        #[cfg(feature = "discord")]
        if let Some((server, _, _)) = self.discord_place(place) {
            let roles = self.member_roles(place, user);
            let bits = server.server_permissions(user, &roles);
            let all = ROLE_PERMISSIONS
                .iter()
                .flat_map(|group| group.permissions)
                .filter(|info| bits & (1 << info.bit) != 0)
                .count();
            return ModPermissions {
                elevated: elevated_permissions(bits),
                all,
            };
        }
        let _ = (place, user);
        ModPermissions::default()
    }

    /// Until when a member of the server `place` is in is timed out, in
    /// Unix milliseconds, while they are, as far as BACKCORD knows.
    pub fn timed_out_until(&self, place: &str, user: &str) -> Option<u64> {
        #[cfg(feature = "discord")]
        {
            let (server, _, _) = self.discord_place(place)?;
            let found = self
                .state
                .mod_view
                .as_ref()
                .filter(|shown| shown.user == user)
                .and_then(|shown| shown.member.found()?.as_ref())
                .map(|member| member.timed_out_until);
            self.discord
                .as_ref()
                .and_then(|snapshot| snapshot.names.read().timed_out_until(&server.id, user))
                .or_else(|| {
                    self.state
                        .person(user)
                        .and_then(|person| person.timed_out_until)
                })
                .or_else(|| {
                    self.listed_member(place, user)
                        .map(|member| member.timed_out_until)
                })
                .or(found)
                .filter(|until| *until > crate::clock::now_ms())
        }
        #[cfg(not(feature = "discord"))]
        {
            let _ = (place, user);
            None
        }
    }

    /// Forgets the timeout Discord's search found on a member, as it's
    /// asked to end: no event changes that answer, and Mod View and Members
    /// would show it until its time ran out. One the snapshot knows of
    /// shows until GUILD_MEMBER_UPDATE ends it.
    #[cfg(feature = "discord")]
    pub(super) fn forget_found_timeout(&mut self, server: &str, user: &str) {
        if let Some(shown) = self.state.mod_view.as_mut()
            && shown.server == server
            && shown.user == user
            && let Fetched::Found(Some(member)) = &mut shown.member
        {
            member.timed_out_until = 0;
        }
        if let Some(settings) = self.state.server_settings.as_mut()
            && settings.server == server
            && let Some(SettingsPage::Members(page)) = settings.page.as_mut()
        {
            let MembersPage {
                members, selected, ..
            } = &mut **page;
            for member in members.iter_mut().chain(selected) {
                if member.person.id == user {
                    member.timed_out_until = 0;
                }
            }
        }
    }

    /// What Mod View's buttons may do to its member, in the order they
    /// show: a message, their nickname, a timeout or its end, a kick, a
    /// ban, their id; as their menu offers them where it opened.
    pub fn mod_view_actions(&self) -> Vec<MenuChoice> {
        #[cfg(feature = "discord")]
        if let Some(shown) = self.state.mod_view.as_ref() {
            let offered = self.member_choices(&shown.place, &shown.user);
            // One of Timeout and Remove Timeout, as Discord's button.
            let timed_out = self.timed_out_until(&shown.place, &shown.user).is_some();
            return [
                MenuChoice::Message,
                MenuChoice::ServerNickname,
                MenuChoice::Timeout,
                MenuChoice::RemoveTimeout,
                MenuChoice::Kick,
                MenuChoice::Ban,
                MenuChoice::CopyId,
            ]
            .into_iter()
            .filter(|choice| offered.contains(choice))
            .filter(|choice| *choice != MenuChoice::RemoveTimeout || timed_out)
            .collect();
        }
        vec![]
    }
}
