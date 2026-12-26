//! People: friends, statuses, members, contacts and their presence.

use super::*;

/// A Discord custom status: its text and emoji, and when it clears itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CustomStatus {
    pub text: String,
    /// A Unicode emoji, or a custom emoji's name.
    pub emoji: Option<String>,
    /// A custom emoji's id.
    pub emoji_id: Option<String>,
    /// The custom emoji moves.
    pub emoji_animated: bool,
    /// Unix milliseconds when it clears itself; none when it stays.
    pub expires_at_ms: Option<u64>,
}

/// What asked for a change of the custom status, which is told how it went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusFrom {
    /// Its dialog, open until it's saved.
    Dialog,
    /// A Mode picked, with no dialog open.
    Mode,
    /// Status Cycler or the lyrics, which nobody waits for.
    Itself,
}

/// The game the Discord account shows it plays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Playing {
    pub name: String,
    /// When it started, in Unix milliseconds, when the game says.
    pub started_ms: Option<u64>,
}

/// What the Discord account's linked Spotify plays, playing or paused, for
/// BACKCORD's own player (the Dynamic Island).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NowPlaying {
    pub title: String,
    /// The artists, or an episode's show.
    pub artists: String,
    /// The cover's address.
    pub cover: Option<String>,
    pub playing: bool,
    /// Whether it's a song, which may be liked, and whether it is, once
    /// Spotify said.
    pub likeable: bool,
    pub liked: Option<bool>,
}

/// What BACKCORD's player asks of the linked Spotify.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpotifyControl {
    Play,
    Pause,
    Next,
    Previous,
    /// The song added to the liked songs, or taken out.
    Like(bool),
}

/// A Discord friend request waiting for an answer.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FriendRequest {
    /// Their Discord user id.
    pub id: String,
    pub name: String,
    /// Their username, such as `ann`, when their name is a display name.
    pub username: Option<String>,
    /// The address of their avatar; see [`DiscordCommand::Pictures`].
    pub avatar: Option<String>,
    /// Sent to this account, rather than by it.
    pub incoming: bool,
    /// Discord took it for spam.
    pub spam: bool,
    /// When it was sent, in Unix milliseconds, when Discord says.
    pub since: Option<u64>,
}

/// Someone the Discord account blocked, as the blocked list shows them.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Blocked {
    /// Their Discord user id.
    pub id: String,
    pub name: String,
    /// Their username, such as `ann`, when their name is a display name.
    pub username: Option<String>,
    /// The address of their avatar; see [`DiscordCommand::Pictures`].
    pub avatar: Option<String>,
}

/// A Discord friend, as the friends list shows them.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Friend {
    /// Their Discord user id.
    pub id: String,
    /// The nickname this account gave them, else their name.
    pub name: String,
    pub nickname: Option<String>,
    /// The address of their avatar; see [`DiscordCommand::Pictures`].
    pub avatar: Option<String>,
    /// The address of the decoration they wear around it.
    pub decoration: Option<Arc<str>>,
    /// Whether they're around, when Discord says, and their custom status or
    /// what they're doing.
    pub presence: Option<Presence>,
    pub activity: Option<String>,
    pub activities: Activities,
    /// When they became friends, in Unix milliseconds; written out only for
    /// the profile on screen.
    pub since: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatMember {
    pub id: String,
    /// A Discord application's account, which the list marks APP.
    pub bot: bool,
    /// The display name, or the user ID without one, as on the member's messages.
    pub name: String,
    /// Their Discord username, such as `ann`.
    pub username: Option<String>,
    pub role: Role,
    /// The address of their avatar; see [`DiscordCommand::Pictures`].
    pub avatar: Option<String>,
    /// The address of the decoration they wear around it, and their
    /// nameplate, which a member list draws behind their row.
    pub decoration: Option<Arc<str>>,
    pub nameplate: Option<Nameplate>,
    /// How they draw their name.
    pub style: Option<Arc<NameStyle>>,
    /// The heading Discord lists them under, with its size, such as
    /// `Online — 12`. Matrix members are grouped by `role` instead.
    pub group: Option<String>,
    /// The address of the picture of the role their group is, and of the
    /// highest of their roles that has one, which a member list draws by
    /// the group's heading and by their name.
    pub group_icon: Option<Arc<str>>,
    pub role_icon: Option<Arc<str>>,
    /// Whether they're around; Matrix members have no presence here.
    pub presence: Option<Presence>,
    /// The RGB colour of their name, from their highest coloured Discord role.
    pub color: Option<u32>,
    /// Their custom status, else what they're doing, from Discord, and
    /// what they're doing in full.
    pub activity: Option<String>,
    pub activities: Activities,
    /// Their Discord roles' ids, as far as they're known, shared with what
    /// learned them; empty for Matrix. See [`crate::application::Application::server_roles`].
    pub roles: Arc<[String]>,
    /// When their Discord timeout ends, in Unix milliseconds, while they're
    /// timed out as far as BACKCORD knows.
    pub timed_out_until: Option<u64>,
    /// The server tag they wear by their name, on Discord.
    pub tag: Option<ServerTag>,
    /// Since when they've boosted the Discord server, in Unix milliseconds,
    /// while they do.
    pub boosting_since: Option<u64>,
}

/// Someone to start a DM with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contact {
    /// Their Discord or Matrix user id.
    pub id: String,
    pub name: String,
    /// The address of their avatar; see [`DiscordCommand::Pictures`].
    pub avatar: Option<String>,
    /// Who they are to this account, such as "Discord friend", or their Matrix id.
    pub detail: String,
    pub discord: bool,
}

/// Someone the quick switcher found on Discord: a friend, someone known
/// already, or a member of a server in common.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwitcherPerson {
    /// Their Discord user id.
    pub id: String,
    pub name: String,
    pub username: Option<String>,
    /// The address of their avatar; see [`DiscordCommand::Pictures`].
    pub avatar: Option<String>,
    pub friend: bool,
    /// A server they share with this account, by name.
    pub server: Option<String>,
    /// The server tag they wear beside their name.
    pub tag: Option<ServerTag>,
}

/// A role or group a message can mention, such as a Discord role or @everyone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentionGroup {
    pub name: String,
    /// How a message says it on its network, such as `<@&20>` or `@everyone`.
    pub mention: String,
    /// The RGB colour of the role.
    pub color: Option<u32>,
    /// A channel, which `#` mentions, rather than a role or group.
    pub channel: bool,
    /// A voice channel, which the suggestions mark with a speaker.
    pub voice: bool,
}

/// Whether a Discord member is around, as their status dot shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Presence {
    Online,
    /// Online, and only on a phone.
    Mobile,
    Idle,
    DoNotDisturb,
    Offline,
}

/// A change to how the Discord account stands with someone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelationshipChange {
    Unfriend,
    Block,
    Unblock,
    /// Discord hides an ignored user's messages and quiets their DMs, and
    /// doesn't tell them.
    Ignore,
    Unignore,
}

pub fn sort_members(members: &mut [ChatMember]) {
    // Each name is lowered once, not again on every comparison.
    members
        .sort_by_cached_key(|member| (member.role, member.name.to_lowercase(), member.id.clone()));
}
