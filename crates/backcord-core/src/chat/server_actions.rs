//! What a server's settings and menus ask for: emoji, members, invites,
//! bans, AutoMod, roles and stages.

use super::*;

/// What Emoji asks of Discord. Each is followed by the server's emoji
/// again, as Discord's client fetches them after GUILD_EMOJIS_UPDATE.
#[derive(Clone, Debug)]
pub enum EmojiAction {
    Reload,
    /// A new emoji: its name and its picture, read for it.
    Upload {
        name: String,
        picture: PickedPicture,
        /// How Emoji Studio cuts a moving picture, whose frames are cut as
        /// it's sent.
        framing: crate::emoji_studio::Framing,
    },
    Rename {
        id: String,
        name: String,
    },
    Delete(String),
}

/// What Stickers asks of Discord; each is followed by the stickers again.
#[derive(Clone, Debug)]
pub enum StickerAction {
    Reload,
    /// A new sticker: what the form says, and its file, read for it.
    Upload {
        form: StickerForm,
        file: PickedPicture,
    },
    Edit {
        id: String,
        form: StickerForm,
    },
    Delete(String),
}

/// A sticker's name, related emoji, as a Unicode emoji or a custom emoji's
/// id, and description, which may be empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StickerForm {
    pub name: String,
    pub tags: String,
    pub description: String,
}

/// Which members Members asks Discord for: those named like `text`, in an
/// order, Discord's `sort`, 0 for its own, after a member's join time in
/// Unix milliseconds and user id, `limit` at most, 0 for Discord's chunk of
/// 250.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MembersQuery {
    pub text: String,
    pub sort: u8,
    pub after: Option<(u64, String)>,
    pub limit: usize,
    /// Members' filters, as Discord's client sends them with the search.
    pub filter: Box<MembersFilter>,
}

/// Members' filters, as Discord's client puts them in its search's
/// `and_query` and `or_query`: the roles members hold (all of them), when
/// they joined the server or Discord, how they joined, and Discord's
/// safety signals (any of them). Times are Unix milliseconds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MembersFilter {
    pub roles: Vec<String>,
    /// Joined the server at this time or later.
    pub joined_since: Option<u64>,
    /// Joined Discord at this time or later.
    pub created_since: Option<u64>,
    /// Discord's `join_source_type`s.
    pub join_methods: Vec<u8>,
    pub signals: Vec<MemberSignal>,
    /// When the search was made, from which a timeout or unusual DMs
    /// still count.
    pub now: u64,
}

impl MembersFilter {
    pub fn is_empty(&self) -> bool {
        self.roles.is_empty()
            && self.joined_since.is_none()
            && self.created_since.is_none()
            && self.join_methods.is_empty()
            && self.signals.is_empty()
    }
}

/// One of Discord's safety signals on a member, which Members filters by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MemberSignal {
    UnusualDms,
    TimedOut,
    Spammer,
    Quarantined,
}

/// What Members does to the members selected, all at once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BulkAction {
    /// Ban them with Discord's bulk ban, deleting what they wrote in the
    /// last `delete_seconds`.
    Ban {
        delete_seconds: u32,
        reason: String,
    },
    Kick {
        reason: String,
    },
    /// Time them out until then, in Unix milliseconds.
    Timeout {
        until_ms: u64,
        reason: String,
    },
    RemoveTimeout,
    /// Give them these roles and take these away.
    Roles {
        add: Vec<String>,
        remove: Vec<String>,
    },
}

/// What Select by List found: the members, and each entry it didn't
/// match, in Discord's words ("bob (no member found)").
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemberLookup {
    pub found: Vec<ListedMember>,
    pub unmatched: Vec<String>,
}

impl MembersQuery {
    /// How many Discord is asked for.
    pub fn chunk(&self) -> usize {
        if self.limit == 0 {
            crate::application::MEMBERS_CHUNK
        } else {
            self.limit
        }
    }
}

/// What Invites asks of Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InvitesAction {
    /// The list again, as after making one.
    Reload,
    Revoke(String),
    /// Pause invites, DMs or both for some hours, or resume both. A pause
    /// on already keeps its end, in Unix seconds, when `kept` has it:
    /// invites', then DMs'.
    Pause {
        invites: bool,
        dms: bool,
        hours: u8,
        kept: (Option<u64>, Option<u64>),
    },
}

/// What Bans asks of Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BansAction {
    /// The next batch, after a user's id; [`Event::BansLoaded`] follows.
    More(String),
    /// Bans of users named, or by id, as Discord's search finds them;
    /// [`Event::BansLoaded`] follows.
    Search(String),
    /// Lift a user's ban; [`Event::Unbanned`] follows.
    Unban(String),
}

/// What AutoMod asks of Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AutomodAsk {
    /// Make a rule; Discord gives it its id.
    Create(Box<AutomodRule>),
    /// Change a rule, by its id, to this.
    Edit(Box<AutomodRule>),
    /// Turn a rule on or off, by its id.
    Enable {
        rule: String,
        enabled: bool,
    },
    Delete(String),
}

/// What an [`AutomodAsk`] did, by the rule's id once it has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AutomodDid {
    Created,
    Edited(String),
    Enabled(String),
    Deleted(String),
}

/// What Roles does at once: each but [`RoleAction::Members`] and the
/// searches is followed by [`Event::ServerSettingsSaved`]
/// with the roles as they then stand.
#[derive(Clone, Debug)]
pub enum RoleAction {
    /// Make a role, "new role", and open it.
    Create,
    /// Copy a role, as its draft stands, as `name`, just below it, and
    /// open the copy.
    Duplicate {
        role: Box<RoleChange>,
        name: String,
    },
    Delete(String),
    /// The members holding a role; [`Event::RoleHolders`] follows.
    Members(String),
    /// The same, with how many hold it now, once many were given it or lost
    /// it.
    Recount(String),
    /// Members whose names start with a text, for Add Members;
    /// [`Event::RoleCandidates`] follows, or [`Event::RoleFindFailed`].
    FindMembers(String),
    /// Those holding a role that a text finds, past the ones
    /// [`RoleAction::Members`] lists; [`Event::RoleSearched`] follows.
    FindHolders {
        role: String,
        query: String,
    },
    AddMembers {
        role: String,
        members: Vec<String>,
    },
    RemoveMember {
        role: String,
        member: String,
    },
    /// What a change to roles would do to those who hold them, before it's
    /// made; [`Event::RoleChecked`] follows.
    Check(super::RoleCheckAsk),
    /// A role's Linked Roles requirements, for its Links tab;
    /// [`Event::RoleLinks`] follows.
    Links(String),
    /// Clear all of a role's Linked Roles requirements;
    /// [`Event::RoleLinks`] follows.
    ClearLinks(String),
}

/// One of a Linked Role's requirements, as the Links tab lists it: the
/// connection (its service's name, or an app's id) and what it must say
/// of the member, when anything.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoleLink {
    pub connection: String,
    /// Its field, operator and value, as "account_age ≥ 30".
    pub test: Option<String>,
}

/// A change to a Discord stage, as its controls make it; see
/// docs/discord/voice.md, "Stages".
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StageChange {
    /// Start it with this topic, as its moderator, and speak; `notify`
    /// tells @everyone, and `event` is the scheduled event it starts, by its
    /// Discord id.
    Start {
        topic: String,
        notify: bool,
        event: Option<String>,
    },
    Topic(String),
    End,
    /// Raise this account's hand, or lower it.
    Hand(bool),
    /// Become a speaker: saying yes to an invitation, or as a moderator.
    Speak,
    /// Go to the audience: from the speakers, or saying no to an
    /// invitation.
    Audience,
    /// Invite someone in the audience to speak, by user id, as a moderator.
    Invite(String),
    /// Move a speaker to the audience, by user id, as a moderator.
    ToAudience(String),
    /// Set @everyone's overwrite on the stage channel to these allowed and
    /// denied permissions: the moderators' Allow requests to speak from
    /// @everyone.
    EveryoneRequests {
        allow: u64,
        deny: u64,
    },
}

/// A change to a member of a Discord server, which their server's
/// permissions and role hierarchy allow; see
/// [`crate::application::Application::member_choices`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemberChange {
    /// Their nickname in the server; empty resets it.
    Nickname(String),
    /// Give them a role, or take it away.
    Role {
        role: String,
        add: bool,
    },
    /// Time them out until then, in Unix milliseconds, or with none end
    /// their timeout. The reason goes to the server's audit log.
    Timeout {
        until_ms: Option<u64>,
        reason: String,
    },
    Kick {
        reason: String,
    },
    /// Ban them, deleting what they wrote in the last `delete_seconds`.
    Ban {
        delete_seconds: u32,
        reason: String,
    },
    /// Lift the ban this account gave with `reason`, as Undo Moderation
    /// Actions does; one given otherwise since stays. They come back only if
    /// they join again.
    Unban {
        reason: String,
    },
    /// Mute or deafen them in the server's voice channels, or undo it.
    ServerMute(bool),
    ServerDeafen(bool),
    /// Move them to another voice channel of the server, by its room id,
    /// or with none disconnect them from voice.
    Move(Option<String>),
}

/// What a paced bulk action ([`DiscordCommand::Paced`]) does, which sets
/// how far apart its steps go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PacedKind {
    /// Deletes messages.
    Delete,
    /// Moves members to another voice channel.
    Move,
    /// Changes members otherwise: mutes, deafens, disconnects them, ends
    /// their timeouts.
    Members,
    /// Mutes servers for this account, or unmutes them.
    Servers,
    /// Gives channels another's permissions.
    Channels,
}

/// One step of a paced bulk action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PacedStep {
    /// Delete a Discord message, by its room and item; `scrub` edits it to
    /// a dot first, as Clean Delete does.
    Delete {
        room: String,
        item: String,
        scrub: bool,
    },
    /// Change a member of a Discord server, by its server id.
    Member {
        server: String,
        user: String,
        change: MemberChange,
    },
    /// Change how a Discord server, by its server id, notifies this account.
    Notify {
        server: String,
        change: NotificationChange,
    },
    /// Give a Discord channel, by its room id, these overwrites: those alone
    /// with `replace`, else its own but for the roles and members they're
    /// for. With `expects`, as an undo has it, only while the channel's are
    /// still those, or `rights` already.
    Overwrites {
        room: String,
        rights: Vec<super::ChannelOverwrite>,
        replace: bool,
        expects: Option<Vec<super::ChannelOverwrite>>,
    },
}

/// How long a Discord DM, server, channel or category stays muted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Muting {
    Off,
    Minutes(u32),
    /// Until it's unmuted.
    Always,
}
