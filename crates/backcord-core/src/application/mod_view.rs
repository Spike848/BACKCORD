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
            self.state.mod_view = Some(ModView {
                server: server.clone(),
                place,
                user: user.clone(),
                member: Fetched::Loading,
                messages: Fetched::Loading,
            });
            vec![Effect::Backend(Command::Discord(DiscordCommand::ModView {
                server,
                user,
            }))]
        }
        #[cfg(not(feature = "discord"))]
        {
            let _ = (place, user);
            vec![]
        }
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
