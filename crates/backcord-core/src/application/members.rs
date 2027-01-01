//! A Discord server member's menu, as Discord's client offers it: what it
//! shows depends on this account's permissions in the server and on its
//! highest role against theirs. Each check reads the server the latest
//! snapshot shares, and the member's roles and timeout from the service's
//! names, only when a menu opens or a choice is made.

use super::*;
use crate::chat::{MemberChange, ServerRole};

#[cfg(feature = "discord")]
use crate::chat::Permission;

/// How long [`MenuChoice::Timeout`] times someone out, in seconds, as
/// Discord's client offers it: 60 seconds, 5 or 10 minutes, an hour, a day
/// or a week. Discord allows up to 28 days.
pub const TIMEOUT_TIMES: [u32; 6] = [60, 5 * 60, 10 * 60, 3600, 24 * 3600, 7 * 24 * 3600];

/// The longest timeout Discord allows, 28 days, in seconds.
pub const LONGEST_TIMEOUT: u32 = 28 * 24 * 3600;

/// A timeout's own length written out, in seconds: numbers each with a
/// unit, in English or Italian (`90s`, `45m`, `2h 30m`, `3d` or `3g`,
/// `1w`), a bare number in minutes. None for anything else, nothing, or
/// past [`LONGEST_TIMEOUT`].
pub fn timeout_length(text: &str) -> Option<u32> {
    let text = text.trim().to_lowercase();
    let mut rest = text.as_str();
    let mut total: u64 = 0;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
        if rest.is_empty() {
            break;
        }
        let digits = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        let number: u64 = rest[..digits].parse().ok()?;
        rest = rest[digits..].trim_start();
        let letters = rest
            .find(|c: char| !c.is_alphabetic())
            .unwrap_or(rest.len());
        let unit: u64 = match &rest[..letters] {
            "s" | "sec" | "secs" | "second" | "seconds" | "secondo" | "secondi" => 1,
            "" | "m" | "min" | "mins" | "minute" | "minutes" | "minuto" | "minuti" => 60,
            "h" | "hr" | "hrs" | "hour" | "hours" | "o" | "ora" | "ore" => 3600,
            "d" | "g" | "day" | "days" | "giorno" | "giorni" => 24 * 3600,
            "w" | "wk" | "week" | "weeks" | "sett" | "settimana" | "settimane" => 7 * 24 * 3600,
            _ => return None,
        };
        rest = &rest[letters..];
        total = total.checked_add(number.checked_mul(unit)?)?;
    }
    (1..=u64::from(LONGEST_TIMEOUT))
        .contains(&total)
        .then_some(total as u32)
}

/// How far back [`MenuChoice::Ban`] deletes the member's messages, in
/// seconds, as Discord's client offers it: none, the last hour, 6, 12 or 24
/// hours, 3 days or 7 days.
pub const BAN_HISTORY: [u32; 7] = [
    0,
    3600,
    6 * 3600,
    12 * 3600,
    24 * 3600,
    3 * 24 * 3600,
    7 * 24 * 3600,
];

/// A role in a member's roles submenu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleChoice {
    pub role: ServerRole,
    /// The member holds it.
    pub held: bool,
    /// This account may give it or take it away; the rest show greyed.
    pub grantable: bool,
}

/// The change a member's dialog makes, with its choice and what was written.
/// `length`, in seconds, is a timeout's own, chosen past [`TIMEOUT_TIMES`].
pub(super) fn change(
    ask: PersonAsk,
    choice: usize,
    length: Option<u32>,
    text: String,
) -> MemberChange {
    let pick = |times: &[u32]| times[choice.min(times.len() - 1)];
    match ask {
        PersonAsk::Timeout => MemberChange::Timeout {
            until_ms: Some(
                crate::clock::now_ms()
                    + u64::from(length.unwrap_or_else(|| pick(&TIMEOUT_TIMES))) * 1000,
            ),
            reason: text,
        },
        PersonAsk::Kick => MemberChange::Kick { reason: text },
        PersonAsk::Ban => MemberChange::Ban {
            delete_seconds: pick(&BAN_HISTORY),
            reason: text,
        },
        _ => MemberChange::Nickname(text),
    }
}

impl Application {
    /// What someone's menu offers: in a Discord server's channel, their
    /// menu as a member of it; elsewhere [`AppState::person_choices`]. Each
    /// invites them to a server, as Discord's do, and offers the open room's
    /// apps' user commands.
    pub fn person_choices(&self, user: &str) -> Vec<MenuChoice> {
        #[cfg(feature = "discord")]
        let mut choices = match self.member_place(user) {
            Some(place) => self.member_choices(place, user),
            None => self.state.person_choices(user),
        };
        #[cfg(not(feature = "discord"))]
        let mut choices = self.state.person_choices(user);
        #[cfg(feature = "discord")]
        if self.member_place(user).is_none()
            && self
                .state
                .friend_requests
                .iter()
                .any(|request| request.id == user)
        {
            choices = self.request_choices(user);
            // Their own DM is where one writes to them.
            let here = self
                .state
                .dm_with(user)
                .is_some_and(|dm| self.state.selected.as_ref() == Some(&dm.id));
            if here {
                choices.retain(|choice| *choice != MenuChoice::Message);
            }
        }
        self.offer_invite(user, &mut choices);
        self.offer_group(user, &mut choices);
        if let Some(room) = self.state.selected.as_deref() {
            self.offer_group_owner(room, user, &mut choices);
            self.offer_apps(room, user, &mut choices);
        }
        choices
    }

    /// Someone's menu in a voice channel, from a right click on them in its
    /// call or under it in the channel list: their menu as a member of its
    /// server, with what the call offers, as Discord's has it. In a group
    /// DM's call, what its owner may do with them; nothing in a DM's or a
    /// Matrix room's call, where the right click sets only their volume.
    pub fn voice_person_choices(&self, room: &str, user: &str) -> Vec<MenuChoice> {
        #[cfg(feature = "discord")]
        if self.is_member_place(room, user) {
            let mut choices = self.member_choices(room, user);
            self.offer_invite(user, &mut choices);
            self.offer_group(user, &mut choices);
            return choices;
        }
        // A DM's or group's call: what its owner may do, and a report of
        // the person, as a member's menu has it.
        let mut choices = self.group_owner_choices(room, user);
        if self.state.may_report_user(user)
            && self.state.rooms.iter().any(|known| {
                known.id == room
                    && known.direct
                    && known.people.iter().any(|person| person.id == user)
            })
        {
            choices.push(MenuChoice::ReportUser);
        }
        choices
    }

    /// Where someone's menu is a Discord server member's: the server whose
    /// Members is open in its settings, else the open channel of a known
    /// server; for a Discord user.
    #[cfg(feature = "discord")]
    pub fn member_place(&self, user: &str) -> Option<&str> {
        if let Some(settings) = self.state.server_settings.as_ref() {
            let place = settings.server.as_str();
            let members = matches!(settings.page, Some(SettingsPage::Members(_)));
            return (members && self.is_member_place(place, user)).then_some(place);
        }
        let place = self.state.selected.as_deref()?;
        (self.state.discord_server_open() && self.is_member_place(place, user)).then_some(place)
    }

    /// Someone as the open Members of a server's settings lists them.
    #[cfg(feature = "discord")]
    pub(super) fn listed_member(
        &self,
        place: &str,
        user: &str,
    ) -> Option<&crate::chat::ListedMember> {
        let settings = self.state.server_settings.as_ref()?;
        let Some(SettingsPage::Members(page)) = settings.page.as_ref() else {
            return None;
        };
        let (server, _, _) = self.discord_place(place)?;
        (discord::server_id(&server.id) == settings.server).then(|| {
            page.members
                .iter()
                .chain(&page.selected)
                .find(|member| member.person.id == user)
        })?
    }

    /// Whether someone's menu in `place` is a Discord server member's.
    #[cfg(feature = "discord")]
    pub(super) fn is_member_place(&self, place: &str, user: &str) -> bool {
        let state = &self.state;
        !state.preview
            && state.discord_user.is_some()
            && !user.starts_with('@')
            && self.discord_place(place).is_some()
    }

    /// Someone in the voice channel `place`, as its list shows them.
    /// Someone in any voice channel of `place`'s server, as its room lists
    /// them: their menu from a mention or the member list mutes them there.
    #[cfg(feature = "discord")]
    pub fn voice_person_in_server(
        &self,
        place: &str,
        user: &str,
    ) -> Option<&crate::chat::VoicePerson> {
        let (server, _, _) = self.discord_place(place)?;
        let guild = server.id.as_str();
        self.state
            .rooms
            .iter()
            .filter(|room| room.voice)
            .filter(|room| discord::parse_room(&room.id).is_some_and(|(of, _)| of == guild))
            .flat_map(|room| &room.people)
            .find(|person| person.id == user)
    }

    /// A server mute or deafen waiting for someone to join a voice channel
    /// of `place`'s server, as Discord takes them only there: whether it
    /// mutes (or deafens) them, if one waits.
    #[cfg(feature = "discord")]
    pub fn pending_voice_change(&self, place: &str, user: &str, deafen: bool) -> Option<bool> {
        let (server, _, _) = self.discord_place(place)?;
        let guild = discord::server_id(&server.id);
        self.state
            .pending_server_voice
            .iter()
            .rev()
            .find_map(|(of, who, change)| match change {
                MemberChange::ServerMute(on) if !deafen && of == &guild && who == user => Some(*on),
                MemberChange::ServerDeafen(on) if deafen && of == &guild && who == user => {
                    Some(*on)
                }
                _ => None,
            })
    }

    /// Sends the server mutes and deafens that waited for someone now in a
    /// voice channel of their server.
    #[cfg(feature = "discord")]
    pub(super) fn send_pending_voice(&mut self) -> Vec<Effect> {
        if self.state.pending_server_voice.is_empty() || !self.state.discord_online {
            return vec![];
        }
        let waiting = std::mem::take(&mut self.state.pending_server_voice);
        let mut effects = Vec::new();
        for (guild, user, change) in waiting {
            let joined = self.state.rooms.iter().any(|room| {
                room.voice
                    && discord::parse_room(&room.id)
                        .is_some_and(|(of, _)| discord::parse_server(&guild) == Some(of))
                    && room.people.iter().any(|person| person.id == user)
            });
            if joined {
                tracing::info!(%user, ?change, "they joined voice: the server mute or deafen goes");
                effects.push(Effect::Backend(Command::Discord(DiscordCommand::Member {
                    server: guild,
                    user,
                    change,
                })));
            } else {
                self.state.pending_server_voice.push((guild, user, change));
            }
        }
        effects
    }

    pub fn voice_person(&self, place: &str, user: &str) -> Option<&crate::chat::VoicePerson> {
        self.state
            .rooms
            .iter()
            .find(|room| room.id == place && room.voice)?
            .people
            .iter()
            .find(|person| person.id == user)
    }

    /// Whether `user`, listed in the voice channel `place`, is one of the
    /// henchmen summoned.
    fn henchman_listed(&self, place: &str, user: &str) -> bool {
        let id = super::rooms::network_id(user);
        self.state.henchmen.on
            && self.voice_person(place, user).is_some()
            && self
                .state
                .henchmen
                .members
                .iter()
                .any(|member| member.account == id)
    }

    /// The voice channels someone in the voice channel `place` may be moved
    /// to, by room id and name, in the channel list's order, as Discord's
    /// Move to offers them: for this account, those it may join, which it
    /// joins; for someone else, with Move Members here, those it may move
    /// them to, which it or they may join.
    pub fn move_targets(&self, place: &str, user: &str) -> Vec<(String, String)> {
        // A henchman summoned goes anywhere in the server on its own.
        #[cfg(feature = "discord")]
        if self.henchman_listed(place, user)
            && let Some((server, Some(current), _)) = self.discord_place(place)
        {
            return server
                .voice_channels
                .iter()
                .filter(|channel| channel.id != current)
                .map(|channel| {
                    (
                        discord::room_id(&server.id, &channel.id),
                        channel.name.clone(),
                    )
                })
                .collect();
        }
        #[cfg(feature = "discord")]
        if let Some((server, Some(current), me)) = self.discord_place(place)
            && self.voice_person(place, user).is_some()
            && (user == me || self.may(place, Permission::MoveMembers))
        {
            use backcord_discord::ready::permission::CONNECT;
            let roles = self.member_roles(place, user);
            return server
                .voice_channels
                .iter()
                .filter(|channel| channel.id != current)
                .filter_map(|channel| {
                    let room = discord::room_id(&server.id, &channel.id);
                    let may = |permission| self.may(&room, permission);
                    let allowed = if user == me {
                        may(Permission::Connect)
                    } else {
                        may(Permission::MoveMembers)
                            && (may(Permission::Connect)
                                || server.channel_permissions(channel, user, &roles) & CONNECT != 0)
                    };
                    allowed.then(|| (room, channel.name.clone()))
                })
                .collect();
        }
        let _ = (place, user);
        vec![]
    }

    /// What moving someone in the voice channel `place` to the voice
    /// channel `to` does, from their menu's Move to or by dragging them onto
    /// it: this account joins it, and someone else is moved there. Nothing
    /// unless `to` is one of their [`move_targets`](Self::move_targets).
    pub fn move_to(&self, place: &str, user: &str, to: &str) -> Option<Action> {
        if !self
            .move_targets(place, user)
            .iter()
            .any(|(room, _)| room == to)
        {
            return None;
        }
        // A henchman moves itself, and stays there until called back.
        if self.henchman_listed(place, user) {
            return Some(Action::Henchmen(super::HenchInput::Move {
                account: super::rooms::network_id(user).to_owned(),
                room: to.to_owned(),
            }));
        }
        Some(if self.state.relation(user) == Relation::Me {
            Action::RequestJoinVoice(to.to_owned())
        } else {
            Action::ChangeMember {
                place: place.to_owned(),
                user: user.to_owned(),
                change: MemberChange::Move(Some(to.to_owned())),
            }
        })
    }

    /// A server member's menu, in the order of Discord's: who they are and
    /// how to reach them, in a voice channel they're in its mute, their
    /// nickname and how this account stands with them, their roles and
    /// where to move them, moderation in red, then copying their ID. This
    /// account's own leaves out what it can't do to itself.
    #[cfg(feature = "discord")]
    pub(super) fn member_choices(&self, place: &str, user: &str) -> Vec<MenuChoice> {
        self.member_choices_among(place, user, None)
    }

    /// [`Self::member_choices`], or for one `among` many, what a menu of
    /// them all may offer of it, with where they may go worked out for them
    /// all and whether this one is in the voice channel `place`.
    #[cfg(feature = "discord")]
    pub(super) fn member_choices_among(
        &self,
        place: &str,
        user: &str,
        among: Option<(&mut super::picks::Ways<'_>, bool)>,
    ) -> Vec<MenuChoice> {
        let alone = among.is_none();
        let (in_voice, moves) = match among {
            Some((ways, in_voice)) => (in_voice, in_voice && ways.any(place, user)),
            None => {
                let in_voice = self.voice_person(place, user).is_some();
                (
                    in_voice,
                    in_voice && !self.move_targets(place, user).is_empty(),
                )
            }
        };
        let state = &self.state;
        let me = state.relation(user) == Relation::Me;
        let mut choices = vec![MenuChoice::Profile];
        if !me {
            // Not from a server's settings, which cover the channel.
            if state.server_settings.is_none()
                && state
                    .selected_room()
                    .is_some_and(|room| state.writable(room))
            {
                choices.push(MenuChoice::Mention);
            }
            choices.push(MenuChoice::Message);
            if self.can_call(user) {
                choices.push(MenuChoice::Call);
            }
            choices.push(MenuChoice::AddNote);
            match state.friends.iter().find(|friend| friend.id == user) {
                Some(friend) if friend.nickname.is_some() => choices.push(MenuChoice::EditNickname),
                Some(_) => choices.push(MenuChoice::AddNickname),
                None => {}
            }
            if crate::extras::local_nicknames() {
                choices.push(MenuChoice::LocalName);
            }
            if crate::extras::mark_users() {
                choices.push(MenuChoice::MarkUser);
            }
            if crate::localedit_status::on() {
                choices.push(MenuChoice::StatusAlerts);
            }
            if crate::extras::user_notes() {
                choices.push(MenuChoice::LocalNote);
            }
            if crate::extras::user_flags() {
                choices.push(MenuChoice::LocalFlag);
            }
            choices.extend(crate::people_plus::menu_choices());
            #[cfg(feature = "discord")]
            if backcord_discord::name_history::on() {
                choices.push(MenuChoice::NameHistory);
            }
        }
        // In a voice channel they're in: muting them or their soundboard,
        // or not showing their camera, for this account, or its own mute and deafen in the call it's in
        // there.
        if in_voice && !me {
            choices.extend([
                MenuChoice::LocalMute,
                MenuChoice::SoundboardMute,
                MenuChoice::DisableVideo,
                MenuChoice::BypassEffects,
            ]);
        } else if in_voice && state.voice.active() && state.voice.room.as_deref() == Some(place) {
            choices.extend([MenuChoice::SelfMute, MenuChoice::SelfDeafen]);
        }
        // One's own, as Discord's menu has it, opens the per-server profile
        // editor, of which the nickname is a part.
        if me {
            if state.discord_online {
                choices.push(MenuChoice::EditServerProfile);
            }
        } else if self.may_rename(place, user) {
            choices.push(MenuChoice::ServerNickname);
        }
        if !me {
            choices.extend(state.relationship_choices(user));
        }
        if alone
            && self.may_in_server(place, Permission::ManageRoles)
            && !self.server_roles(place).is_empty()
        {
            choices.push(MenuChoice::Roles);
        }
        if self.offers_mod_view(place, user) {
            choices.push(MenuChoice::ModView);
        }
        if moves {
            choices.push(MenuChoice::MoveTo);
        }
        if in_voice {
            choices.extend(self.stage_choice(place, user));
        }
        // Server mute and deafen wherever they are in the server's voice,
        // or, while they're in none, for when they join one: Discord takes
        // them only in voice.
        if in_voice || !me {
            if self.may(place, Permission::MuteMembers) {
                choices.push(MenuChoice::ServerMute);
            }
            if self.may(place, Permission::DeafenMembers) {
                choices.push(MenuChoice::ServerDeafen);
            }
        }
        if in_voice && !me && self.may(place, Permission::MoveMembers) {
            choices.push(MenuChoice::Disconnect);
        }
        // Ending a timeout is offered even when BACKCORD doesn't know of
        // one: Discord often doesn't say (a timeout someone else gave, a
        // large server), and ending none changes nothing.
        if self.may_moderate(place, user, Permission::Moderate) && !self.is_admin(place, user) {
            if !self.timed_out(place, user) {
                choices.push(MenuChoice::Timeout);
            }
            choices.push(MenuChoice::RemoveTimeout);
        }
        if self.may_moderate(place, user, Permission::Kick) {
            choices.push(MenuChoice::Kick);
        }
        if self.may_moderate(place, user, Permission::Ban) {
            choices.push(MenuChoice::Ban);
        }
        // Only from Members in the server's settings, as in Discord's.
        if self.may_transfer_to(place, user) {
            choices.push(MenuChoice::TransferOwnership);
        }
        choices.push(MenuChoice::CopyId);
        choices
    }

    /// The menu of someone a friend request is waiting with, as Discord's
    /// Requests list has it: their profile, a message, a call and a note,
    /// then how this account stands with them.
    #[cfg(feature = "discord")]
    fn request_choices(&self, user: &str) -> Vec<MenuChoice> {
        let mut choices = vec![MenuChoice::Profile, MenuChoice::Message];
        if self.can_call(user) {
            choices.push(MenuChoice::Call);
        }
        choices.push(MenuChoice::AddNote);
        choices.extend(self.state.relationship_choices(user));
        choices
    }

    /// Whether a member's call can start from their menu: their DM's, or a
    /// new DM's. Discord's menu doesn't offer an app a call.
    #[cfg(feature = "discord")]
    fn can_call(&self, user: &str) -> bool {
        let state = &self.state;
        if state.relation(user) == Relation::Bot {
            return false;
        }
        match state.dm_with(user) {
            Some(dm) => {
                state.can_join_voice(&dm.id)
                    && !(state.voice.active() && state.voice.room.as_ref() == Some(&dm.id))
            }
            None => self.may_start_dm_call(user),
        }
    }

    /// Whether a call with someone can start a DM first: Discord's member
    /// menu offers Call for anyone but oneself, an app or someone blocked,
    /// not only friends.
    fn may_start_dm_call(&self, user: &str) -> bool {
        let state = &self.state;
        !user.starts_with('@')
            && !matches!(state.relation(user), Relation::Me | Relation::Bot)
            && !state.is_blocked(user)
            && state.discord_online
            && !state.busy
    }

    /// A member's roles in the Discord server a place names, shared with
    /// what learned them: the service's names, else the member list's row.
    #[cfg(feature = "discord")]
    pub fn member_roles(&self, place: &str, user: &str) -> Arc<[String]> {
        self.known_roles(place, user).unwrap_or_default()
    }

    /// [`Self::member_roles`], or none when BACKCORD hasn't learned them:
    /// someone without roles has an empty list.
    #[cfg(feature = "discord")]
    pub(super) fn known_roles(&self, place: &str, user: &str) -> Option<Arc<[String]>> {
        let (server, _, me) = self.discord_place(place)?;
        let known = self
            .discord
            .as_ref()
            .and_then(|snapshot| snapshot.names.read().shared_roles(&server.id, user));
        known
            .or_else(|| (user == me).then(|| server.marks.roles.as_slice().into()))
            // One known by their messages alone has none there either way.
            .or_else(|| {
                let person = self.state.person(user)?;
                (!person.roles.is_empty()).then_some(person.roles)
            })
            .or_else(|| {
                self.listed_member(place, user)
                    .map(|member| member.roles.as_slice().into())
            })
    }

    #[cfg(not(feature = "discord"))]
    pub(super) fn known_roles(&self, _: &str, _: &str) -> Option<Arc<[String]>> {
        None
    }

    /// Whether a member of the Discord server a place names is timed out
    /// now, as far as BACKCORD knows.
    #[cfg(feature = "discord")]
    pub(super) fn timed_out(&self, place: &str, user: &str) -> bool {
        self.timed_out_until(place, user).is_some()
    }

    /// Whether a member is an administrator, or the owner, whom Discord
    /// doesn't let anyone time out.
    #[cfg(feature = "discord")]
    pub(super) fn is_admin(&self, place: &str, user: &str) -> bool {
        use backcord_discord::ready::permission::ADMINISTRATOR;
        let roles = self.member_roles(place, user);
        self.discord_place(place).is_some_and(|(server, _, _)| {
            server.server_permissions(user, &roles) & ADMINISTRATOR != 0
        })
    }

    /// Whether this account may act on another member as `permission`
    /// allows: it holds it and outranks them, which leaves out itself and
    /// the owner.
    #[cfg(feature = "discord")]
    pub(super) fn may_moderate(&self, place: &str, user: &str, permission: Permission) -> bool {
        self.may(place, permission) && self.outranks(place, user, &self.member_roles(place, user))
    }

    /// Whether this account may open a member's dialog asking `ask`: their
    /// nickname, or a timeout, a kick or a ban.
    #[cfg(feature = "discord")]
    pub(super) fn member_ask_allowed(&self, place: &str, user: &str, ask: PersonAsk) -> bool {
        match ask {
            PersonAsk::ServerNickname => self.may_rename(place, user),
            PersonAsk::Timeout => {
                self.may_moderate(place, user, Permission::Moderate)
                    && !self.is_admin(place, user)
                    && !self.timed_out(place, user)
            }
            PersonAsk::Kick => self.may_moderate(place, user, Permission::Kick),
            PersonAsk::Ban => self.may_moderate(place, user, Permission::Ban),
            _ => false,
        }
    }

    /// Whether this account may change a member's nickname: its own with
    /// Change Nickname, another's with Manage Nicknames over them.
    #[cfg(feature = "discord")]
    pub(super) fn may_rename(&self, place: &str, user: &str) -> bool {
        if self.state.relation(user) == Relation::Me {
            self.may(place, Permission::ChangeNickname)
                || self.may(place, Permission::ManageNicknames)
        } else {
            self.may_moderate(place, user, Permission::ManageNicknames)
        }
    }

    /// The server's roles for a member's roles submenu, highest first: each
    /// ticked when they hold it, greyed when this account may not give or
    /// take it. Built when the menu opens.
    pub fn role_choices(&self, place: &str, user: &str) -> Vec<RoleChoice> {
        #[cfg(feature = "discord")]
        {
            let held = self.member_roles(place, user);
            self.server_roles(place)
                .into_iter()
                .map(|role| RoleChoice {
                    held: held.contains(&role.id),
                    grantable: self.may_grant(place, &role.id),
                    role,
                })
                .collect()
        }
        #[cfg(not(feature = "discord"))]
        {
            let _ = (place, user);
            vec![]
        }
    }

    /// Puts `@Name ` in the open channel's draft, after what's there.
    pub(super) fn mention_person(&mut self, user: String) -> Vec<Effect> {
        let state = &self.state;
        let writable = state
            .selected_room()
            .is_some_and(|room| state.writable(room));
        let person = state.person(&user);
        let (true, Some(person), false) = (writable, person, state.relation(&user) == Relation::Me)
        else {
            return vec![];
        };
        let mut draft = state.draft().to_owned();
        if !draft.is_empty() && !draft.ends_with(char::is_whitespace) {
            draft.push(' ');
        }
        draft.push('@');
        draft.push_str(&person.name);
        draft.push(' ');
        self.dispatch(Action::SetDraft(draft))
    }

    /// Opens the DM with someone and starts its call, or starts a DM with
    /// them first, whose call starts once it opens.
    pub(super) fn call_person(&mut self, user: String) -> Vec<Effect> {
        if let Some(dm) = self.state.dm_with(&user) {
            let dm = dm.id.clone();
            if !self.state.can_join_voice(&dm) {
                return vec![];
            }
            let mut effects = self.dispatch(Action::Open(dm.clone()));
            effects.extend(self.dispatch(Action::RequestJoinVoice(dm)));
            return effects;
        }
        if !self.may_start_dm_call(&user) {
            return vec![];
        }
        self.starting_dm = true;
        self.pending_call = Some(user.clone());
        vec![Effect::Backend(Command::StartDm {
            id: user,
            discord: true,
        })]
    }

    /// Opens a member's dialog: their nickname, or for another member, a
    /// timeout, a kick or a ban, each only when this account may.
    #[cfg_attr(
        not(feature = "discord"),
        allow(
            clippy::needless_pass_by_ref_mut,
            reason = "builds with Discord change it"
        )
    )]
    pub(super) fn ask_member(
        &mut self,
        place: String,
        user: String,
        ask: PersonAsk,
    ) -> Vec<Effect> {
        #[cfg(feature = "discord")]
        {
            let allowed = self.member_ask_allowed(&place, &user, ask);
            let Some((server, _, _)) = self.discord_place(&place).filter(|_| allowed) else {
                return vec![];
            };
            if !self.state.discord_online {
                return vec![];
            }
            let guild = server.id.clone();
            let (name, nickname) = match &self.discord {
                Some(snapshot) => {
                    let names = snapshot.names.read();
                    let owned = |name: Option<&str>| name.map(str::to_owned);
                    (
                        owned(names.name(&guild, &user)),
                        owned(names.nickname(&guild, &user)),
                    )
                }
                None => (None, None),
            };
            let name = name
                .or_else(|| self.state.person(&user).map(|person| person.name))
                .unwrap_or_else(|| "this member".into());
            let text = match ask {
                PersonAsk::ServerNickname => nickname.unwrap_or_default(),
                _ => String::new(),
            };
            self.state.person_dialog = Some(PersonDialog {
                user,
                name,
                ask,
                location: "ContextMenu",
                text: Some(text),
                saving: false,
                error: None,
                server: Some(discord::server_id(&guild)),
                choice: 0,
                length: String::new(),
                others: Vec::new(),
                pending: 0,
                done: Vec::new(),
            });
        }
        #[cfg(not(feature = "discord"))]
        let _ = (place, user, ask);
        vec![]
    }

    /// Gives a member a role or takes it away, ends their timeout, or mutes,
    /// deafens, moves or disconnects them in voice, when this account may;
    /// Discord's GUILD_MEMBER_UPDATE or VOICE_STATE_UPDATE shows it. A role
    /// and a server mute or deafen show at once.
    pub(super) fn change_member(
        &mut self,
        place: String,
        user: String,
        change: MemberChange,
    ) -> Vec<Effect> {
        #[cfg(feature = "discord")]
        {
            let allowed = match &change {
                MemberChange::Role { role, .. } => self.may_grant(&place, role),
                MemberChange::Timeout { until_ms: None, .. } => {
                    self.may_moderate(&place, &user, Permission::Moderate)
                        && !self.is_admin(&place, &user)
                }
                // Mod View's Reset Nickname.
                MemberChange::Nickname(_) => self.may_rename(&place, &user),
                MemberChange::ServerMute(_) => self.may(&place, Permission::MuteMembers),
                MemberChange::ServerDeafen(_) => self.may(&place, Permission::DeafenMembers),
                MemberChange::Move(None) => {
                    self.voice_person(&place, &user).is_some()
                        && self.state.relation(&user) != Relation::Me
                        && self.may(&place, Permission::MoveMembers)
                }
                // This account moves itself by joining.
                MemberChange::Move(Some(to)) => {
                    self.state.relation(&user) != Relation::Me
                        && self
                            .move_targets(&place, &user)
                            .iter()
                            .any(|(room, _)| room == to)
                }
                _ => false,
            };
            let server = self
                .discord_place(&place)
                .filter(|_| allowed && self.state.discord_online)
                .map(|(server, _, _)| discord::server_id(&server.id));
            // Out of voice, a mute or deafen waits for them to join, the
            // latest of each kind kept.
            let voice = matches!(
                change,
                MemberChange::ServerMute(_) | MemberChange::ServerDeafen(_)
            );
            if let Some(server) = server.clone()
                && voice
                && self.voice_person_in_server(&place, &user).is_none()
            {
                let deafen = matches!(change, MemberChange::ServerDeafen(_));
                self.state
                    .pending_server_voice
                    .retain(|(of, who, waiting)| {
                        !(of == &server
                            && who == &user
                            && matches!(waiting, MemberChange::ServerDeafen(_)) == deafen)
                    });
                tracing::info!(%user, ?change, "not in voice: waiting for them to join");
                self.state.pending_server_voice.push((server, user, change));
                return vec![];
            }
            if let Some(server) = server {
                if let MemberChange::Role { role, add } = &change {
                    self.show_role_change(&place, &user, role, *add);
                }
                if let MemberChange::Timeout { until_ms: None, .. } = &change {
                    self.forget_found_timeout(&server, &user);
                }
                // No answer comes in the preview.
                if !self.state.preview {
                    self.state.asked_voice.ask(&server, &user, &change);
                }
                return vec![Effect::Backend(Command::Discord(DiscordCommand::Member {
                    server,
                    user,
                    change,
                }))];
            }
        }
        let _ = (place, user, change);
        vec![]
    }

    /// The open profile shows the roles its person has now in the server
    /// it's open in, named and coloured as that server's roles are now: a
    /// role given or taken by anyone, or renamed or recoloured, shows at
    /// once, as GUILD_MEMBER_UPDATE and GUILD_ROLE_UPDATE reach the
    /// snapshot. Before, its roles stayed as the profile came until it was
    /// opened again. A member whose roles aren't known keeps those shown.
    #[cfg(feature = "discord")]
    pub(super) fn follow_profile_roles(&mut self) {
        let (Some(place), Some(view)) = (self.state.selected.as_deref(), &self.state.profile)
        else {
            return;
        };
        let user = view.profile.id.as_str();
        let Some((server, _, me)) = self.discord_place(place) else {
            return;
        };
        let known = self
            .discord
            .as_ref()
            .and_then(|snapshot| snapshot.names.read().shared_roles(&server.id, user))
            .or_else(|| (user == me).then(|| server.marks.roles.as_slice().into()));
        let Some(roles) = known else {
            return;
        };
        let named: Vec<crate::chat::ProfileRole> = server
            .named_roles(&roles)
            .into_iter()
            .map(|(id, name, color)| crate::chat::ProfileRole { id, name, color })
            .collect();
        if view.profile.roles == named {
            return;
        }
        if let Some(view) = self.state.profile.as_mut().map(Arc::make_mut) {
            view.profile.roles = named;
        }
    }

    /// The open profile of `user`, opened in `place`'s server, shows a
    /// role given or taken at once, in its place among the server's
    /// roles, as Discord's popout does; it was Discord's when it came.
    #[cfg(feature = "discord")]
    fn show_role_change(&mut self, place: &str, user: &str, role: &str, add: bool) {
        let server = |place: &str| {
            self.discord_place(place)
                .map(|(server, _, _)| server.id.clone())
        };
        let here = self.state.selected.as_deref().and_then(server);
        if here.is_none() || here != server(place) {
            return;
        }
        let Some(view) = self
            .state
            .profile
            .as_ref()
            .filter(|view| view.profile.id == user)
        else {
            return;
        };
        let held = view.profile.roles.iter().any(|kept| kept.id == role);
        if held == add {
            return;
        }
        // Highest first, as the profile lists them.
        let order = if add {
            self.server_roles(place)
        } else {
            Vec::new()
        };
        let Some(view) = self.state.profile.as_mut().map(Arc::make_mut) else {
            return;
        };
        let roles = &mut view.profile.roles;
        if !add {
            roles.retain(|kept| kept.id != role);
            return;
        }
        let rank = |id: &str| order.iter().position(|known| known.id == id);
        let Some(at) = rank(role) else {
            return;
        };
        let given = &order[at];
        let index = roles
            .iter()
            .position(|kept| rank(&kept.id).is_none_or(|other| other > at))
            .unwrap_or(roles.len());
        roles.insert(
            index,
            crate::chat::ProfileRole {
                id: given.id.clone(),
                name: given.name.clone(),
                color: given.color.filter(|colour| *colour != 0),
            },
        );
    }
}

#[cfg(all(feature = "discord", any(test, feature = "test-fixtures")))]
mod fixture;
#[cfg(all(feature = "discord", any(test, feature = "test-fixtures")))]
pub use fixture::{member_server, with_clubs};
#[cfg(all(test, feature = "discord"))]
mod tests;
