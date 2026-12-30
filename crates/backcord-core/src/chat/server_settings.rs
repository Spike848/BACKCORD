//! What a server's settings pages show: roles, bans, AutoMod, webhooks,
//! apps, the audit log and the server's own profile.

use super::*;

/// A picture of a Discord server's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerPicture {
    Icon,
    Banner,
    /// The invite background.
    Splash,
    /// The icon of the role open on Roles.
    RoleIcon,
    /// The avatar of the webhook open on Integrations.
    Webhook,
    /// A new emoji's or sticker's.
    Emoji,
    Sticker,
}

/// What a page of a Discord server's settings shows, as Discord sent it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerSettingsPage {
    Profile(ServerProfile),
    /// Server Tag's, which the server's profile holds.
    Tag(TagSettings),
    /// Engagement's and Boost Perks', which the guild object holds.
    Guild(GuildSettings),
    Roles(ServerRoles),
    /// The first batch of the server's bans.
    Bans(Vec<Ban>),
    /// The server's AutoMod rules.
    AutoMod(Vec<AutomodRule>),
    /// The audit log's newest page.
    AuditLog(AuditLog),
    /// The newest members, as Members first finds them, and how many there
    /// are in all.
    Members {
        members: Vec<ListedMember>,
        total: Option<u64>,
    },
    /// The server's invites, and its settings, which say whether invites
    /// are paused.
    Invites {
        invites: Vec<ServerInvite>,
        settings: GuildSettings,
    },
    /// The server's emoji or stickers, and its settings, which give its
    /// slots.
    Emoji {
        emojis: Vec<ServerEmoji>,
        settings: GuildSettings,
    },
    Stickers {
        stickers: Vec<ServerSticker>,
        settings: GuildSettings,
    },
    Webhooks(Vec<Webhook>),
    Soundboard(Vec<ServerSound>),
    /// The pending applications to join, and how many there are.
    Applications {
        requests: Vec<JoinRequest>,
        total: u64,
    },
    /// The server's template, if it has one.
    Templates(Vec<ServerTemplate>),
    WelcomeScreen(WelcomeScreen),
    Onboarding(OnboardingSetup),
    Access(AccessSettings),
    /// Server Insights' first tab, Overview.
    Insights(Box<Insights>),
}

/// A page of a Discord server's audit log, as Discord sends it: its
/// entries, newest first, and the names they refer to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuditLog {
    pub entries: Vec<AuditEntry>,
    /// The users the entries name, by id.
    pub users: HashMap<String, AuditUser>,
    /// The names of the webhooks, integrations, threads, events, AutoMod
    /// rules and app commands the entries name, by id.
    pub names: HashMap<String, String>,
}

/// Something done in a Discord server, as its audit log records it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuditEntry {
    /// A snowflake, which holds when.
    pub id: String,
    /// Discord's `action_type`, such as 20 for a kick.
    pub action: u16,
    pub target: Option<String>,
    /// Who did it, by user id.
    pub user: Option<String>,
    pub reason: Option<String>,
    pub changes: Vec<AuditChange>,
    /// What Discord adds for some actions, such as a count or a channel.
    pub options: serde_json::Value,
}

/// A field an entry changed, from and to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuditChange {
    pub key: String,
    pub old: serde_json::Value,
    pub new: serde_json::Value,
}

/// A user an audit log names: their username, as Discord's log shows it,
/// and their avatar's address.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuditUser {
    pub name: String,
    pub avatar: String,
}

/// Which audit log entries to fetch: before an entry's id, by a user, of
/// an action, or done to someone or something, as Mod View asks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuditQuery {
    pub before: Option<String>,
    pub user: Option<String>,
    pub action: Option<u16>,
    pub target: Option<String>,
}

/// Someone banned from a Discord server, as Bans lists them: their name,
/// and their username under it once they have a display name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ban {
    pub user: RoleMember,
    /// Why, as the moderator gave it; none from a ban made while Bans was
    /// open, as in Discord's client.
    pub reason: Option<String>,
}

/// What sets off an AutoMod rule: Discord's trigger type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutomodKind {
    /// Words and regex patterns in a message (1).
    Keyword,
    /// What Discord takes for spam (3).
    Spam,
    /// Discord's lists of commonly flagged words (4).
    Preset,
    /// Too many mentions in a message (5).
    MentionSpam,
    /// Words in a member's names (6), when they join or change them.
    MemberProfile,
    /// A trigger BACKCORD doesn't set up, such as a server policy's.
    Other(u8),
}

impl AutomodKind {
    /// The kinds a rule may be made of, in Discord's order.
    pub const ALL: [Self; 5] = [
        Self::Keyword,
        Self::Preset,
        Self::Spam,
        Self::MentionSpam,
        Self::MemberProfile,
    ];

    pub fn from_trigger(trigger: u8) -> Self {
        match trigger {
            1 => Self::Keyword,
            3 => Self::Spam,
            4 => Self::Preset,
            5 => Self::MentionSpam,
            6 => Self::MemberProfile,
            other => Self::Other(other),
        }
    }

    pub fn trigger(self) -> u8 {
        match self {
            Self::Keyword => 1,
            Self::Spam => 3,
            Self::Preset => 4,
            Self::MentionSpam => 5,
            Self::MemberProfile => 6,
            Self::Other(other) => other,
        }
    }

    /// Discord's event type: 2 for a member's profile, 1 for a message.
    pub fn event(self) -> u8 {
        if self == Self::MemberProfile { 2 } else { 1 }
    }
}

/// What an AutoMod rule does when it's set off.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AutomodAction {
    /// Block the message, saying this to its author if given (1).
    Block { message: Option<String> },
    /// Post an alert in a channel, by its id (2).
    Alert { channel: String },
    /// Time the member out (3).
    Timeout { seconds: u32 },
    /// Keep the member from talking in the server until their names
    /// change (4).
    BlockInteraction,
    /// An action BACKCORD doesn't know, kept as Discord sent it.
    Other {
        kind: u8,
        metadata: serde_json::Value,
    },
}

/// One of a server's AutoMod rules, as AutoMod lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutomodRule {
    pub id: String,
    pub name: String,
    pub kind: AutomodKind,
    pub enabled: bool,
    /// What a Keyword or Member Profile rule looks for, and the words it
    /// lets through (a Preset rule's too).
    pub keywords: Vec<String>,
    pub regex: Vec<String>,
    pub allowed: Vec<String>,
    /// A Preset rule's lists: 1 profanity, 2 sexual content, 3 slurs.
    pub presets: Vec<u8>,
    /// A Mention Spam rule's most mentions, and whether it also watches
    /// for mention raids.
    pub mention_limit: u8,
    pub raid_protection: bool,
    pub actions: Vec<AutomodAction>,
    /// Role and channel ids the rule leaves alone.
    pub exempt_roles: Vec<String>,
    pub exempt_channels: Vec<String>,
}

/// What Roles shows: a server's roles and what they may have.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerRoles {
    /// Highest first, @everyone last.
    pub roles: Vec<RoleDetail>,
    /// The server's boost level or features give roles icons
    /// (`ROLE_ICONS`).
    pub role_icons: bool,
    /// A Community server, whose roles have Stage and Insights permissions.
    pub community: bool,
    /// The server's boosts give roles Gradient and Holographic styles
    /// (`ENHANCED_ROLE_COLORS`).
    pub role_styles: bool,
    /// A role to open, which the action that sent these just made.
    pub open: Option<String>,
}

/// A role of a Discord server in full, as Roles shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoleDetail {
    pub id: String,
    pub name: String,
    pub permissions: u64,
    /// Higher roles list first; @everyone is 0.
    pub position: i64,
    /// Its colour, 0 for none, and a gradient's others, which BACKCORD
    /// keeps as they are.
    pub color: u32,
    pub secondary_color: Option<u32>,
    pub tertiary_color: Option<u32>,
    /// Listed apart from online members.
    pub hoist: bool,
    pub mentionable: bool,
    /// What gives it, when not people.
    pub managed: Option<RoleManager>,
    /// Its icon's address, or a Unicode emoji in its place.
    pub icon: Option<String>,
    pub unicode_emoji: Option<String>,
    /// How many members hold it.
    pub members: u64,
}

/// What moving roles sends: those whose position changes, as `(id,
/// position)`, highest first. `before` is each role but @everyone with its
/// position, highest first, and `order` the ids as they should stand.
///
/// Only the span that moved is placed anew, on the positions it held:
/// deleting a role leaves a gap, and numbering them all again would move
/// roles above this account's too, which Discord refuses. Roles that share
/// a position are told apart, going past the span only where there's no
/// room left.
pub(crate) fn role_moves(before: &[(&str, i64)], order: &[&str]) -> Vec<(String, i64)> {
    let moved = |index: &usize| before[*index].0 != order[*index];
    let count = before.len().min(order.len());
    let (Some(first), Some(last)) = ((0..count).find(moved), (0..count).rev().find(moved)) else {
        return vec![];
    };
    let mut below = before.get(last + 1).map_or(0, |(_, position)| *position);
    let mut moves = Vec::new();
    for index in (0..=last).rev() {
        let slot = before[index].1;
        if index < first && slot > below {
            break;
        }
        let position = slot.max(below + 1);
        below = position;
        let id = order[index];
        if before
            .iter()
            .any(|(known, was)| *known == id && *was != position)
        {
            moves.push((id.to_owned(), position));
        }
    }
    moves.reverse();
    moves
}

/// What gives a role, when people don't.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoleManager {
    Bot,
    Booster,
    Integration,
}

/// A role as saving it sends it: every field, as Discord's client sends
/// them, and its icon only when it changes.
#[derive(Clone, Debug)]
pub struct RoleChange {
    pub id: String,
    pub name: String,
    pub permissions: u64,
    pub color: u32,
    pub secondary_color: Option<u32>,
    pub tertiary_color: Option<u32>,
    pub hoist: bool,
    pub mentionable: bool,
    /// A new icon, or `None` to remove it, which removes the emoji too.
    pub icon: Option<Option<PickedPicture>>,
    pub unicode_emoji: Option<String>,
}

/// A Discord channel's or category's change to what a role or member may
/// do there: the bits it allows and those it denies, over the server's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChannelOverwrite {
    /// The role's id, the server's for @everyone, or the member's user id.
    pub id: String,
    pub member: bool,
    pub allow: u64,
    pub deny: u64,
}

/// What Channel Permissions has Discord do with a channel's overwrites.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OverwriteChange {
    /// Set these, one at a time: a save, or a role or member added.
    Put(Vec<ChannelOverwrite>),
    /// Take a role's or member's off.
    Delete(String),
    /// Replace them all with these, the category's, as Sync Now does.
    Sync(Vec<ChannelOverwrite>),
}

/// A member as Members lists them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedMember {
    /// Their name here, username and avatar.
    pub person: RoleMember,
    pub roles: Vec<String>,
    /// When they joined the server, in Unix milliseconds.
    pub joined: u64,
    /// Until when they're timed out, in Unix milliseconds; 0 for not.
    pub timed_out_until: u64,
    /// Discord's safety signals: unusual DMs lately, an account it
    /// suspects of spam, a name AutoMod quarantined.
    pub unusual_dms: bool,
    pub spammer: bool,
    pub quarantined: bool,
    /// They haven't agreed to the server's rules yet (`pending`), or a
    /// moderator let them past its verification (`BYPASSES_VERIFICATION`).
    pub pending: bool,
    pub bypassed: bool,
    pub joined_by: JoinMethod,
    /// A bot, which can't be given the server.
    pub bot: bool,
}

/// How a member joined a server, as Members' Join Method shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum JoinMethod {
    #[default]
    Unknown,
    Bot,
    /// An integration, such as `twitch` or `youtube`.
    Integration(Option<String>),
    Discovery,
    Hub,
    /// An invite's code.
    Invite(String),
    Vanity(String),
    /// Manual verification, with the invite's code if any.
    Manual(Option<String>),
    LinkedChannel,
}

/// A member's messages in a server, as Mod View's Server Activity shows
/// them: how many Discord's search finds, and the newest.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModViewMessages {
    pub total: u32,
    pub recent: Vec<ModViewMessage>,
}

/// One of them, with only what its row shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModViewMessage {
    /// Its channel's room id, and its item there to jump to.
    pub room: String,
    pub item: String,
    pub body: String,
    /// When it was sent, as the timeline words it.
    pub time: String,
    /// How many files it has.
    pub files: usize,
}

/// A server's custom emoji, as Emoji lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerEmoji {
    pub id: String,
    pub name: String,
    pub animated: bool,
    /// Usable: a server that lost boosts keeps emoji past its slots,
    /// unavailable.
    pub available: bool,
    /// Who uploaded it, when Discord says.
    pub user: Option<RoleMember>,
    /// Its picture's address, the one the emoji picker shows.
    pub picture: String,
}

/// A server's sticker, as Stickers lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerSticker {
    pub id: String,
    pub form: StickerForm,
    /// Discord's `format_type`: 1 PNG, 2 APNG, 3 Lottie, 4 GIF.
    pub format: u8,
    pub available: bool,
    /// Who uploaded it, by id, and as a user when Discord says.
    pub user_id: Option<String>,
    pub user: Option<RoleMember>,
    /// Its picture's address, when known.
    pub picture: Option<String>,
}

/// A server's webhook, as Discord's Integrations lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Webhook {
    pub id: String,
    pub name: String,
    /// The channel it posts in, by Discord id.
    pub channel: String,
    /// 1 for an incoming webhook, 2 for a followed channel's, 3 for an
    /// app's.
    pub kind: u8,
    /// The link that posts with it, for an incoming one.
    pub url: Option<String>,
    /// Its avatar's address, or the default one Discord gives it.
    pub avatar: String,
    /// Who made it.
    pub creator: Option<String>,
    /// When it was made, in Unix milliseconds.
    pub created_ms: u64,
    /// A followed channel's: the server and the announcement channel it
    /// brings posts from, by name.
    pub source_guild: Option<String>,
    pub source_channel: Option<String>,
}

/// An app added to a server, as Integrations' Bots and Apps lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerApp {
    /// Its integration's id, which Remove App deletes.
    pub id: String,
    /// The application's id, which its commands' permissions go by.
    pub application: String,
    pub name: String,
    /// Its icon's address.
    pub icon: Option<String>,
    /// Who added it, and when, in Unix milliseconds.
    pub added_by: Option<String>,
    pub added_ms: u64,
    /// The OAuth2 scopes it was added with.
    pub scopes: Vec<String>,
    /// What its bot's role allows; none when it has no bot in the server.
    pub permissions: Option<u64>,
}

/// An application to join a server, as Review Applications lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JoinRequest {
    pub id: String,
    pub user_id: String,
    pub user: String,
    pub username: String,
    /// Their avatar's address.
    pub avatar: String,
    /// When they applied, in Unix milliseconds.
    pub created_ms: u64,
    /// Each of the server's questions and their answer.
    pub answers: Vec<(String, String)>,
    pub rejection_reason: Option<String>,
    /// When it was approved or rejected, in Unix milliseconds, 0 while it
    /// waits, and by whom.
    pub reviewed_ms: u64,
    pub reviewed_by: Option<String>,
}

impl JoinRequest {
    /// The date it's listed with: when it was reviewed, or made.
    pub fn dated(&self) -> u64 {
        if self.reviewed_ms > 0 {
            self.reviewed_ms
        } else {
            self.created_ms
        }
    }
}

/// A tab of Review Applications: those waiting, approved or rejected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ApplicationStatus {
    #[default]
    Pending,
    Approved,
    Rejected,
}

impl ApplicationStatus {
    pub const ALL: [Self; 3] = [Self::Pending, Self::Approved, Self::Rejected];

    /// Discord's `application_status`.
    pub fn discord(self) -> &'static str {
        match self {
            Self::Pending => "SUBMITTED",
            Self::Approved => "APPROVED",
            Self::Rejected => "REJECTED",
        }
    }

    /// The tab for Discord's `application_status`; none for one still
    /// being filled in.
    pub fn of(status: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|known| known.discord() == status)
    }
}

/// What Review Applications asks of Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApplicationsAction {
    /// A tab's applications.
    Load(ApplicationStatus),
    /// Approve or reject a pending one, by id; the pending tab follows.
    Decide { id: String, approve: bool },
}

/// A server's soundboard sound, as Soundboard lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerSound {
    pub id: String,
    pub name: String,
    /// How loud it plays, from 0 to 100.
    pub volume: u8,
    /// Its emoji: a Unicode one, or a custom one's name.
    pub emoji: Option<String>,
    /// A custom emoji's id.
    pub emoji_id: Option<String>,
    /// Who added it: their Discord id, and as a user when Discord says.
    pub user_id: Option<String>,
    pub user: Option<RoleMember>,
}

/// Something made in a server's settings, as Discord's answer has it; see
/// [`Event::Made`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Made {
    Sound(ServerSound),
    Webhook(Webhook),
    Role(RoleDetail),
    /// A new role, told as soon as it's made: the roles' list follows, or
    /// [`Made::RoleUnlisted`] when Discord doesn't send one.
    RoleFirst(RoleDetail),
    /// The list that was to follow a new role, by its id, won't come.
    RoleUnlisted(String),
}

/// What Soundboard asks of Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SoundsAction {
    /// Adds a sound from a file (`id` none), or changes one, by id.
    Save {
        id: Option<String>,
        name: String,
        volume: u8,
        /// A Unicode emoji.
        emoji: Option<String>,
        /// Or a custom one, by id.
        emoji_id: Option<String>,
        file: Option<String>,
    },
    Delete(String),
}

/// A picture to send: its type and its bytes.
pub type TypedBytes = (&'static str, Arc<[u8]>);

/// What Webhooks asks of Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WebhooksAction {
    /// New Webhook, in a channel, by Discord id.
    Create {
        channel: String,
        name: String,
    },
    Edit {
        id: String,
        /// Its new name, and the channel it moves to, by Discord id; none
        /// for what stays.
        name: Option<String>,
        channel: Option<String>,
        /// A new avatar, as its type and bytes, or its own removed; none
        /// while it stays.
        avatar: Option<Option<TypedBytes>>,
    },
    Delete(String),
    /// Lists the apps added to the server, as Bots and Apps does;
    /// [`Event::ServerAppsLoaded`] answers instead.
    LoadApps,
    /// Remove App, by its integration's id; the apps and the webhooks
    /// are listed again.
    RemoveApp(String),
    /// An app's commands and who may use them, by the application's id;
    /// [`Event::AppCommandsLoaded`] answers.
    LoadCommands(String),
    /// Replaces who may use a command of an app, or all of its commands
    /// (`command` is then the application's id);
    /// [`Event::AppCommandsLoaded`] answers with all again.
    SaveCommandPermissions {
        app: String,
        command: String,
        overwrites: Vec<CommandOverwrite>,
    },
}

/// One permission a command gives a role, a member or a channel in a
/// server, as Discord's application command permissions are.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandOverwrite {
    /// The role, user or channel; the server's id is @everyone's, and its
    /// id less one all channels'.
    pub id: String,
    /// 1 for a role, 2 for a user, 3 for a channel.
    pub kind: u8,
    pub allowed: bool,
}

/// A command an app has in a server.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppCommand {
    pub id: String,
    pub name: String,
    pub description: String,
    /// What members need to hold to use it unless overridden.
    pub required: Option<u64>,
}

/// An app's commands in a server and who may use them, for Command
/// Permissions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppCommands {
    pub commands: Vec<AppCommand>,
    /// By command id; the application's id holds all of its commands'.
    pub overwrites: Vec<(String, Vec<CommandOverwrite>)>,
    /// The server's roles, highest first: id, name and position.
    pub roles: Vec<(String, String, i64)>,
    /// The members the overwrites name, by what Discord's client shows.
    pub members: Vec<RoleMember>,
}

/// An invite to a Discord server, as Invites lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerInvite {
    pub code: String,
    pub inviter: Option<RoleMember>,
    /// The channel it leads to, as `#name`.
    pub channel: String,
    pub uses: u64,
    /// Its limit, 0 for none.
    pub max_uses: u64,
    /// When it expires, in Unix seconds; none for never.
    pub expires: Option<u64>,
    /// The roles it gives, by id.
    pub roles: Vec<String>,
    /// New members skip join applications.
    pub bypass: bool,
}

/// A member holding a role, as Manage Members lists them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoleMember {
    pub id: String,
    pub name: String,
    pub username: Option<String>,
    pub avatar: String,
}

/// A Discord server's settings, as its Engagement and Boost Perks pages
/// show them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GuildSettings {
    /// The channel system messages go to, by its Discord id.
    pub system_channel: Option<String>,
    /// Which system messages Discord leaves out, each bit suppressing one:
    /// Discord's `system_channel_flags`.
    pub system_flags: u64,
    /// Whether members who set nothing are notified of every message, 0,
    /// or only of mentions, 1.
    pub default_notifications: u8,
    /// The voice channel idle members move to, by its Discord id, and
    /// after how many seconds.
    pub afk_channel: Option<String>,
    pub afk_timeout: u32,
    /// The addresses of its banner and invite background, when set.
    pub banner: Option<String>,
    pub splash: Option<String>,
    pub progress_bar: bool,
    /// Its boost level, 0 to 3, and Discord's features, which the level
    /// unlocks, such as `BANNER`.
    pub premium_tier: u8,
    pub features: Vec<String>,
    /// Safety Setup's: what members must have done before they may talk,
    /// 0 nothing to 4 a verified phone; whose images Discord filters, 0 no
    /// one, 1 those without roles, 2 everyone's; and whether moderators
    /// need two-factor authentication, 1, or not, 0.
    pub verification_level: u8,
    pub explicit_content_filter: u8,
    pub mfa_level: u8,
    /// When paused invites and DMs resume, in Unix seconds.
    pub invites_paused_until: Option<u64>,
    pub dms_paused_until: Option<u64>,
    /// The emoji slots its boosts add to each kind's 50, when Discord says.
    pub extra_emoji_slots: Option<u16>,
    /// The text channel Activity Alerts go to, by its Discord id.
    pub safety_alerts_channel: Option<String>,
    /// A Community server's rules channel and the channel Discord's
    /// updates go to, by their Discord ids, and its primary language.
    pub rules_channel: Option<String>,
    pub updates_channel: Option<String>,
    pub locale: String,
    /// What its invites' embeds say of it.
    pub description: String,
    /// The widget, as Engagement fetches it beside the rest; none
    /// elsewhere, or when Discord didn't send it.
    pub widget: Option<ServerWidget>,
    /// Its Custom Invite Link's code, and how many joined by it, which
    /// Boost Perks fetches beside the rest when the server has one.
    pub vanity_code: Option<String>,
    pub vanity_uses: Option<u64>,
    /// The colour its official messages show in, 0xrrggbb, when it has
    /// chosen one.
    pub official_color: Option<u32>,
    /// The whole server is age-restricted.
    pub age_restricted: bool,
}

/// The feature of a server whose new members agree to its rules, or fill
/// in its form, before they take part.
pub const RULES_GATE: &str = "MEMBER_VERIFICATION_GATE_ENABLED";

/// How people come into a Discord server.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum JoinWay {
    /// With an invite.
    #[default]
    Invite,
    /// With an application its moderators approve.
    Apply,
    /// Anyone, from Server Discovery.
    Discoverable,
}

/// Access's settings, from the guild object and its member verification.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AccessSettings {
    pub way: JoinWay,
    /// New members agree to `rules` first.
    pub rules_on: bool,
    pub rules: Vec<String>,
    /// How many questions an application asks beside the rules.
    pub questions: usize,
    pub age_restricted: bool,
}

impl GuildSettings {
    /// How people join it, as its features say.
    pub fn join_way(&self) -> JoinWay {
        if self.has("DISCOVERABLE") {
            JoinWay::Discoverable
        } else if self.has("MEMBER_VERIFICATION_MANUAL_APPROVAL") {
            JoinWay::Apply
        } else {
            JoinWay::Invite
        }
    }

    /// Whether Discord gives the server a feature.
    pub fn has(&self, feature: &str) -> bool {
        self.features.iter().any(|known| known == feature)
    }
}

/// A Discord server's profile, as Server Profile shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerProfile {
    pub name: String,
    pub description: String,
    /// The address of its icon, when it has one; see
    /// [`DiscordCommand::Pictures`].
    pub icon: Option<String>,
    /// Its banner's colour, `#rrggbb`; none for its icon's.
    pub banner: Option<String>,
    pub traits: Vec<ServerTrait>,
    /// Who sees the profile: 1 anyone, 2 only members, 3 anyone, with
    /// recruiting on; none when Discord didn't say.
    pub visibility: Option<u8>,
    /// Listed in Server Discovery, which keeps the profile public.
    pub discoverable: bool,
    pub members: Option<u64>,
    pub online: Option<u64>,
    /// When the server was made, in Unix milliseconds.
    pub created_ms: u64,
}

/// A trait of a server's profile: an emoji, a custom one by id or a Unicode
/// one by its shortcode's name, and its words.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerTrait {
    pub emoji_id: Option<String>,
    pub emoji: Option<String>,
    pub animated: bool,
    pub label: String,
}

/// A Discord server's tag, as its settings' Server Tag shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TagSettings {
    /// Its 2 to 4 letters, or none while it has no tag.
    pub tag: Option<String>,
    /// Discord's badge type, 0 for the sword.
    pub badge: u8,
    /// The badge's two colours, as `#rrggbb`, when set.
    pub primary: Option<String>,
    pub secondary: Option<String>,
    /// The address of the badge's picture as Discord drew it; see
    /// [`DiscordCommand::Pictures`].
    pub badge_url: Option<String>,
    /// The badge packs its boosts unlock: its features that start
    /// `GUILD_TAGS_BADGE_PACK_`, from the guild object.
    pub packs: Vec<String>,
    /// The server's profile is private: the tag's card doesn't show it.
    pub private: bool,
}

/// What saving a page of a Discord server's settings changes: each field
/// that does.
#[derive(Clone, Debug)]
pub enum ServerSettingsChange {
    Profile {
        name: Option<String>,
        description: Option<String>,
        /// A new icon, or `None` to remove it.
        icon: Option<Option<PickedPicture>>,
        /// The banner's colour, or `None` for its icon's.
        banner: Option<Option<String>>,
        /// Every trait, in order.
        traits: Option<Vec<ServerTrait>>,
        visibility: Option<u8>,
    },
    /// Engagement's and Boost Perks', saved with `PATCH /guilds/{id}`.
    Guild {
        /// A channel by its Discord id, or `None` for none.
        system_channel: Option<Option<String>>,
        system_flags: Option<u64>,
        default_notifications: Option<u8>,
        afk_channel: Option<Option<String>>,
        afk_timeout: Option<u32>,
        banner: Option<Option<PickedPicture>>,
        splash: Option<Option<PickedPicture>>,
        progress_bar: Option<bool>,
        verification_level: Option<u8>,
        explicit_content_filter: Option<u8>,
        /// Engagement's Server Widget, saved with `PATCH
        /// /guilds/{id}/widget`.
        widget: Option<ServerWidget>,
        /// Boost Perks' Custom Invite Link, `None` to take it off, saved
        /// with `PATCH /guilds/{id}/vanity-url`.
        vanity: Option<Option<String>>,
    },
    /// Server Tag's, saved with `PATCH /guilds/{id}/profile`: the tag with
    /// its badge and colours, or none to take it off.
    Tag(Option<TagChange>),
    /// Official Messages': the colour official messages show in, 0xrrggbb,
    /// or none for Discord's default; saved with `PATCH /guilds/{id}`.
    OfficialColor(Option<u32>),
    /// Enable Community's or Community Overview's, saved with `PATCH
    /// /guilds/{id}`.
    Community(Box<CommunityChange>),
    /// The Welcome Screen whole, saved with `PATCH
    /// /guilds/{id}/welcome-screen`.
    WelcomeScreen(WelcomeScreen),
    /// Onboarding whole, saved with `PUT /guilds/{id}/onboarding`.
    Onboarding(OnboardingSetup),
    /// Access's: whether new members agree to the rules and the rules
    /// whole, saved with `PATCH /guilds/{id}/member-verification`, and
    /// whether the server is age-restricted, with `PATCH /guilds/{id}`.
    Access {
        rules: Option<(bool, Vec<String>)>,
        age_restricted: Option<bool>,
    },
    /// What Server Template does at once.
    Template(TemplateAction),
    /// Whether moderators need two-factor authentication, 1, or not, 0,
    /// saved with `POST /guilds/{id}/mfa`.
    MfaLevel(u8),
    /// What Safety Setup keeps in the server's features (whether Activity
    /// Alerts are on, whether only administrators prune), saved with `PATCH
    /// /guilds/{id}` as the whole list, and the channel the alerts go to,
    /// each when it changes.
    SafetyFeatures {
        features: Option<Vec<String>>,
        channel: Option<String>,
    },
    /// Roles': the roles that move, as `(id, position)`, then the open
    /// role, if it changed.
    Roles {
        positions: Vec<(String, i64)>,
        role: Option<Box<RoleChange>>,
    },
}

/// A server tag as Server Tag saves it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TagChange {
    pub tag: String,
    pub badge: u8,
    /// `#rrggbb`, or none for the badge's own colours.
    pub primary: Option<String>,
    pub secondary: Option<String>,
}
