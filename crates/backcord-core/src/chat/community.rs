//! What a Discord server's Community pages hold, as its settings edit them
//! and its members see them: the widget, the server template, the Welcome
//! Screen, onboarding as it's set up, and the Server Guide. See
//! docs/discord/server-settings.md and docs/discord/servers.md.

use super::RoleMember;

/// A server's widget, as Engagement's Server Widget sets it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerWidget {
    pub enabled: bool,
    /// The channel its invite is to, by Discord id; none for no invite.
    pub channel: Option<String>,
}

/// What Enable Community, Community Overview or Disable Community sends:
/// each field that changes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommunityChange {
    /// The server's features after the change, when `COMMUNITY` is put on
    /// or taken off.
    pub features: Option<Vec<String>>,
    /// A channel by Discord id, `"1"` for Discord to make one, or none.
    pub rules_channel: Option<Option<String>>,
    pub updates_channel: Option<Option<String>>,
    /// The channel Discord's safety notifications go to.
    pub safety_channel: Option<String>,
    pub description: Option<String>,
    pub locale: Option<String>,
    pub verification_level: Option<u8>,
    pub explicit_content_filter: Option<u8>,
    pub default_notifications: Option<u8>,
    /// Takes Discord's risky permissions from @everyone first.
    pub remove_risky: bool,
}

/// A server's template, as Server Template shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerTemplate {
    pub code: String,
    pub name: String,
    pub description: String,
    /// How many servers were made from it.
    pub usage_count: u64,
    /// Who made it, by the name Discord shows.
    pub creator: Option<String>,
    /// When it was last brought up to the server, in Unix milliseconds.
    pub updated_ms: u64,
    /// The server changed since: Sync Template has something to do.
    pub dirty: bool,
}

/// What Server Template asks of Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TemplateAction {
    /// Generate Template, with its title and description.
    Create {
        name: String,
        description: String,
    },
    /// Save Changes to the title and description.
    Edit {
        code: String,
        name: String,
        description: String,
    },
    Sync(String),
    Delete(String),
}

/// A Community server's Welcome Screen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WelcomeScreen {
    pub enabled: bool,
    pub description: String,
    /// Its recommended channels, at most [`WELCOME_CHANNELS`].
    pub channels: Vec<WelcomeChannel>,
}

/// Discord's limits on a Welcome Screen: its channels, its description,
/// and each channel's description.
pub const WELCOME_CHANNELS: usize = 5;
pub const WELCOME_DESCRIPTION_LIMIT: usize = 140;
pub const WELCOME_CHANNEL_DESCRIPTION_LIMIT: usize = 50;

/// One of a Welcome Screen's recommended channels.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WelcomeChannel {
    /// The channel, by Discord id.
    pub channel: String,
    pub description: String,
    /// Its emoji: a custom one's id, or a Unicode one's text in `emoji_name`.
    pub emoji_id: Option<String>,
    pub emoji_name: Option<String>,
}

/// A server's onboarding, as its settings edit it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OnboardingSetup {
    pub enabled: bool,
    /// 0 counts only the default channels towards Discord's requirements, 1
    /// the questions' channels too (Discord's Advanced mode).
    pub mode: u8,
    /// The channels every member gets, by Discord id.
    pub default_channels: Vec<String>,
    pub prompts: Vec<OnboardingPrompt>,
    /// Discord says the setup falls short of its requirements.
    pub below_requirements: bool,
}

impl OnboardingSetup {
    /// The channels that count towards Discord's requirements, each once:
    /// the default ones, and in its Advanced mode those of the answers too.
    pub fn counted(&self) -> std::collections::BTreeSet<&str> {
        let answers = self
            .prompts
            .iter()
            .filter(|_| self.mode == 1)
            .flat_map(|prompt| &prompt.options)
            .flat_map(|option| &option.channels);
        self.default_channels
            .iter()
            .chain(answers)
            .map(String::as_str)
            .collect()
    }
}

/// One onboarding question as its settings edit it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OnboardingPrompt {
    /// Discord's id, or a new one's made here until Discord gives one.
    pub id: String,
    /// 0 multiple choice, 1 a dropdown.
    pub kind: u8,
    pub title: String,
    pub single_select: bool,
    pub required: bool,
    /// Asked as one joins (a pre-join question), not only in Channels &
    /// Roles.
    pub in_onboarding: bool,
    pub options: Vec<OnboardingOption>,
}

/// One answer of an onboarding question, with what it gives.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OnboardingOption {
    pub id: String,
    pub title: String,
    pub description: String,
    /// The channels and roles it gives, by Discord id.
    pub channels: Vec<String>,
    pub roles: Vec<String>,
    /// Its emoji: a custom one's id and name, or a Unicode one's text.
    pub emoji_id: Option<String>,
    pub emoji_name: Option<String>,
    pub emoji_animated: bool,
}

/// Discord's limits on onboarding: questions, a question's answers, and
/// the lengths of a title and an answer's description.
pub const ONBOARDING_PROMPTS: usize = 15;
/// How many of them may be asked before joining.
pub const ONBOARDING_BEFORE: usize = 4;
/// How many channels everyone sees Discord wants before onboarding is turned
/// on, and in how many of them @everyone may send messages.
pub const ONBOARDING_CHANNELS: usize = 7;
pub const ONBOARDING_WRITABLE: usize = 5;
pub const ONBOARDING_OPTIONS: usize = 50;
pub const ONBOARDING_TITLE_LIMIT: usize = 100;
pub const ONBOARDING_OPTION_TITLE_LIMIT: usize = 50;
pub const ONBOARDING_OPTION_DESCRIPTION_LIMIT: usize = 100;

/// A server's Server Guide, as a member sees it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerGuide {
    /// The welcome sign's message, with `[@username]` as Discord writes it.
    pub welcome: String,
    /// Who signs it, named once Discord says who they are.
    pub authors: Vec<RoleMember>,
    /// The New Member To Do's.
    pub actions: Vec<GuideAction>,
    /// The Resource Pages.
    pub resources: Vec<GuideResource>,
}

/// One of a Server Guide's tasks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GuideAction {
    /// The channel it's done in, by Discord id.
    pub channel: String,
    /// Done by talking there, rather than visiting.
    pub chat: bool,
    pub title: String,
    pub description: String,
    /// A Unicode emoji's text, when it has one.
    pub emoji: Option<String>,
    /// The address of its own picture, or of its custom emoji's.
    pub picture: Option<String>,
    /// This account did it.
    pub done: bool,
}

/// One of a Server Guide's resource pages.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GuideResource {
    /// The channel it shows, by Discord id.
    pub channel: String,
    pub title: String,
    pub description: String,
    /// Its emoji and picture, as a task's.
    pub emoji: Option<String>,
    pub picture: Option<String>,
}
