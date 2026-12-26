//! Joining and making servers: invites, membership questions, templates,
//! gifts and app permissions.

/// The kind of a field of a Discord server's form for new members.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberFieldKind {
    /// The server's rules, to agree to.
    Rules,
    /// A short answer, up to 150 characters.
    Short,
    /// A paragraph, up to 1000 characters.
    Paragraph,
    /// One of its choices.
    Choice,
    /// That this account's email address is verified: nothing to answer.
    Verification,
    /// One BACKCORD doesn't know.
    Unknown,
}

/// A field of a Discord server's form for new members.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberField {
    pub kind: MemberFieldKind,
    pub label: String,
    pub description: Option<String>,
    pub placeholder: Option<String>,
    pub rules: Vec<String>,
    pub choices: Vec<String>,
    pub required: bool,
}

/// What this account answers to a field of a server's form.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum MemberAnswer {
    #[default]
    Nothing,
    Agreed,
    Text(String),
    Choice(usize),
}

/// A choice of a Discord server's onboarding question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberOption {
    pub id: String,
    pub title: String,
    pub description: Option<String>,
    /// A Unicode emoji, or a custom one's picture.
    pub emoji: Option<String>,
    pub emoji_picture: Option<String>,
    /// The channels picking it adds and the roles it gives, by Discord id.
    pub channels: Vec<String>,
    pub roles: Vec<String>,
}

/// One of a Discord server's onboarding questions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberQuestion {
    pub id: String,
    pub title: String,
    /// Only one choice may be picked.
    pub single: bool,
    pub required: bool,
    /// Its choices are a dropdown list rather than buttons.
    pub dropdown: bool,
    pub options: Vec<MemberOption>,
}

/// What a Discord server asks of this account as a member: its form, while
/// the account still has to fill it in, and its onboarding questions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Membership {
    pub description: Option<String>,
    pub form: Vec<MemberField>,
    pub questions: Vec<MemberQuestion>,
    /// The choices this account picked before.
    pub chosen: Vec<String>,
    /// The channels every new member follows, by Discord id.
    pub defaults: Vec<String>,
}

/// A Discord server DISBOARD lists, for Explore servers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExploreServer {
    /// Its Discord id.
    pub guild: String,
    pub name: String,
    pub icon: Option<String>,
    pub description: String,
    pub tags: Vec<String>,
    /// How many of its members are online, as DISBOARD last counted.
    pub online: Option<u64>,
}

/// What an invite to a Discord server shows before joining by it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvitePreview {
    pub code: String,
    /// The server, by its server id, its name and the address of its icon.
    pub server: String,
    pub name: String,
    pub icon: Option<String>,
    /// The channel joining lands in, by its room id, its name, Discord's
    /// type of it, which joining names, and whether it's a voice channel.
    pub room: String,
    pub channel: String,
    pub channel_type: u64,
    pub voice: bool,
    /// How many members the server has, and how many are online, when
    /// Discord counts them.
    pub members: Option<u64>,
    pub online: Option<u64>,
    /// Better Invites: when it runs out, in Unix milliseconds, for one
    /// that does, and the name of who made it, when Discord says.
    pub expires: Option<u64>,
    pub inviter: Option<String>,
    /// What the server says of itself, the address of its invite
    /// background (or its banner), and whether Discord verified it.
    pub description: Option<String>,
    pub background: Option<String>,
    pub verified: bool,
}

/// What the card of a Discord server's emoji shows of it beyond the name and
/// icon BACKCORD already has, as `GET /guilds/{guild.id}/preview` answers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerPreview {
    /// How many of its members are online, when Discord counts them.
    pub online: Option<u64>,
    /// Discover lists it, as the features it lists say.
    pub discoverable: bool,
}

/// What a server tag's card shows of the server it's from, as `GET
/// /guilds/{guild.id}/profile` answers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TagServer {
    pub name: String,
    /// The address of its icon, when it has one.
    pub icon: Option<String>,
    /// What it says of itself; empty without it.
    pub description: String,
    /// How many members it has, and how many are online, when Discord
    /// counts them.
    pub members: Option<u64>,
    pub online: Option<u64>,
    /// When it was made, from its id, in Unix milliseconds.
    pub created_ms: u64,
}

/// What Discord answered for a server tag's card: the server's profile, none
/// for a server that shows it only to its members, or why it failed.
pub type TagServerAnswer = Result<Option<TagServer>, String>;

/// A Discord server joined by an invite.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JoinedServer {
    /// The server, by its server id, and the channel the invite lands in,
    /// by its room id.
    pub server: String,
    pub room: String,
    /// Whether the server asks new members to fill in its form, such as
    /// accepting its rules, before they may talk.
    pub form: bool,
}

/// What making a server asks of Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NewServerCommand {
    /// Look a template up by its code. [`NewServerAnswer::Template`]
    /// follows.
    Template { code: String },
    /// Make a server named `name`, with the picture file `icon`, from
    /// nothing or from the template `template` names.
    /// [`NewServerAnswer::Created`] follows.
    Create {
        name: String,
        icon: Option<String>,
        template: Option<String>,
    },
}

/// What Discord answered a [`NewServerCommand`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NewServerAnswer {
    Template {
        code: String,
        result: Result<TemplatePreview, String>,
    },
    /// The new server's Discord id.
    Created { result: Result<String, String> },
}

/// A server template, as its preview shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TemplatePreview {
    pub code: String,
    pub name: String,
    pub description: Option<String>,
    pub usage_count: u64,
    /// Its channels in order, each with its type (4 a category, 2 voice)
    /// and name, and its roles' names.
    pub channels: Vec<(u8, String)>,
    pub roles: Vec<String>,
}

/// What a Discord gift, such as Nitro, shows before it is redeemed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GiftPreview {
    /// What the gift grants, such as "Nitro", and the name of the
    /// subscription plan it grants, when it is one.
    pub name: String,
    pub plan: Option<String>,
    /// Who made the gift, by the name Discord shows for them, when it
    /// says.
    pub gifter: Option<String>,
    /// This account has redeemed the gift already.
    pub redeemed: bool,
    /// Every use of the gift has been redeemed, by anyone.
    pub spent: bool,
    /// Only Discord can redeem the gift: it needs a payment source, or
    /// it's from a promotion. BACKCORD offers its link in the browser.
    pub in_discord: bool,
}

impl GiftPreview {
    /// Whether this account may still redeem the gift here.
    pub fn redeemable(&self) -> bool {
        !self.redeemed && !self.spent && !self.in_discord
    }
}

/// A server an application could be added to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OAuthGuild {
    /// The server, by its Discord id, its name and its icon's address.
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    /// This account may add applications to the server.
    pub can_add: bool,
}

/// What authorizing a Discord application from its link shows first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OAuthPreview {
    /// The link's query, which names the dialog the preview is for.
    /// Authorizing reads the link again, so it sends what this shows.
    pub query: String,
    /// The application, what it says about itself, and its icon.
    pub name: String,
    pub about: Option<String>,
    pub icon: Option<String>,
    /// The bot the link would add, when it adds one.
    pub bot: Option<String>,
    /// What each scope it asks for lets it do, in the words of Discord's
    /// authorization page, and a bot's permissions in the server.
    pub wants: Vec<&'static str>,
    pub permissions: Option<u64>,
    /// It asks to control the person's Discord client (the `rpc` scope).
    pub controls_client: bool,
    /// This account authorized it for these scopes before.
    pub authorized: bool,
    /// Where Discord sends the person afterwards, for a sign-in flow.
    pub redirect: Option<String>,
    /// It installs to a server, whose picking the link may lock to
    /// `wanted_guild`; the servers it could go to.
    pub guild_install: bool,
    pub guild_locked: bool,
    pub wanted_guild: Option<String>,
    pub guilds: Vec<OAuthGuild>,
}
