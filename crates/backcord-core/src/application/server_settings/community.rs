//! Discord's Community pages of a server's settings: Enable Community
//! (its three steps in one form) or, once on, Community Overview with
//! Disable Community; the Welcome Screen; Onboarding's default channels and
//! questions; and Server Template. Each edits a draft against what Discord
//! has, saved with the bar, but for Enable Community, Disable Community and
//! Server Template's buttons, which act at once as Discord's do. See
//! "Community" in docs/discord/server-settings.md.

use crate::chat::{
    CommunityChange, GuildSettings, ONBOARDING_BEFORE, ONBOARDING_CHANNELS,
    ONBOARDING_OPTION_DESCRIPTION_LIMIT, ONBOARDING_OPTION_TITLE_LIMIT, ONBOARDING_OPTIONS,
    ONBOARDING_PROMPTS, ONBOARDING_TITLE_LIMIT, OnboardingOption, OnboardingPrompt,
    OnboardingSetup, ServerSettingsChange, ServerTemplate, TemplateAction,
    WELCOME_CHANNEL_DESCRIPTION_LIMIT, WELCOME_CHANNELS, WELCOME_DESCRIPTION_LIMIT, WelcomeChannel,
    WelcomeScreen,
};

/// What a rules or updates channel is set to for Discord to make one:
/// Enable Community's "Create one for me".
pub const NEW_CHANNEL: &str = "1";

/// The languages Discord offers as a server's primary language, by its
/// locale codes, with their names in English as its list has them.
pub const LOCALES: [(&str, &str); 32] = [
    ("id", "Indonesian"),
    ("da", "Danish"),
    ("de", "German"),
    ("en-GB", "English, UK"),
    ("en-US", "English, US"),
    ("es-ES", "Spanish"),
    ("es-419", "Spanish, LATAM"),
    ("fr", "French"),
    ("hr", "Croatian"),
    ("it", "Italian"),
    ("lt", "Lithuanian"),
    ("hu", "Hungarian"),
    ("nl", "Dutch"),
    ("no", "Norwegian"),
    ("pl", "Polish"),
    ("pt-BR", "Portuguese, Brazilian"),
    ("ro", "Romanian, Romania"),
    ("fi", "Finnish"),
    ("sv-SE", "Swedish"),
    ("vi", "Vietnamese"),
    ("tr", "Turkish"),
    ("cs", "Czech"),
    ("el", "Greek"),
    ("bg", "Bulgarian"),
    ("ru", "Russian"),
    ("uk", "Ukrainian"),
    ("hi", "Hindi"),
    ("th", "Thai"),
    ("zh-CN", "Chinese, China"),
    ("ja", "Japanese"),
    ("zh-TW", "Chinese, Taiwan"),
    ("ko", "Korean"),
];

/// Discord's limits on a template's title and description.
pub const TEMPLATE_NAME_LIMIT: usize = 100;
pub const TEMPLATE_DESCRIPTION_LIMIT: usize = 120;

/// Discord's limit on Community Overview's server description.
pub const COMMUNITY_DESCRIPTION_LIMIT: usize = 300;

/// Something done on a Community page or Server Template.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommunityInput {
    // Enable Community.
    /// Get Started: opens the form.
    EnableOpen,
    EnableCancel,
    /// The form's next and previous step.
    EnableNext,
    EnableBack,
    EnableTick(EnableTick),
    /// The rules channel, or the updates channel, by Discord id, or
    /// [`NEW_CHANNEL`].
    EnableRules(String),
    EnableUpdates(String),
    /// Finish Setup.
    EnableFinish,
    // Community Overview.
    Rules(Option<String>),
    Updates(Option<String>),
    SafetyChannel(String),
    Description(String),
    Locale(String),
    /// Disable Community asks first; Confirm disables, Cancel doesn't.
    Disable,
    DisableConfirm,
    DisableCancel,
    // Welcome Screen.
    WelcomeEnabled,
    WelcomeDescription(String),
    /// Adds a recommended channel, by Discord id.
    WelcomeAdd(String),
    WelcomeRemove(usize),
    /// Moves a channel from its place to another.
    WelcomeMove(usize, usize),
    WelcomeChannelDescription(usize, String),
    /// A channel's emoji: a Unicode one's text, a custom one as Discord writes
    /// it in a message (`<:name:id>`), or nothing for none.
    WelcomeChannelEmoji(usize, String),
    // Onboarding.
    OnboardingEnabled,
    /// Ticks or unticks a default channel, by Discord id.
    DefaultChannel(String),
    /// Adds a question and opens it: one asked before joining, or after.
    AddPrompt(bool),
    /// Opens a question, or closes it when it's open.
    OpenPrompt(usize),
    RemovePrompt(usize),
    /// Moves a question from its place to another.
    MovePrompt(usize, usize),
    PromptTitle(String),
    PromptFlag(PromptFlag),
    AddOption,
    RemoveOption(usize),
    OptionTitle(usize, String),
    OptionDescription(usize, String),
    /// As [`CommunityInput::WelcomeChannelEmoji`].
    OptionEmoji(usize, String),
    /// Ticks or unticks a channel, or a role, an answer gives.
    OptionChannel(usize, String),
    OptionRole(usize, String),
    // Server Template.
    TemplateName(String),
    TemplateDescription(String),
    /// Generate Template, or Save Changes to the title and description.
    TemplateSave,
    TemplateSync,
    /// Delete Template asks first; Confirm deletes, Cancel doesn't.
    TemplateDelete,
    TemplateConfirm,
    TemplateCancel,
}

/// One of Enable Community's boxes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnableTick {
    /// Verified email required.
    Verification,
    /// Scan media content from all members.
    ContentFilter,
    /// Set default settings to Mentions Only.
    MentionsOnly,
    /// Disable risky permissions for @everyone.
    RemoveRisky,
    /// I agree and understand.
    Agreed,
}

/// A switch of an onboarding question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptFlag {
    SingleSelect,
    Required,
    /// Asked before joining, rather than only in Channels & Roles.
    InOnboarding,
    /// Shown as a dropdown, rather than as buttons.
    Dropdown,
}

/// Enable Community's form, as it's filled in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EnableForm {
    /// 0, 1 or 2: Safety Check, Basics, Finishing touches.
    pub step: u8,
    pub verification: bool,
    pub content_filter: bool,
    pub rules: Option<String>,
    pub updates: Option<String>,
    pub mentions_only: bool,
    pub remove_risky: bool,
    pub agreed: bool,
}

impl EnableForm {
    /// Whether the open step may go on: the safety settings are ticked
    /// (or already set), both channels chosen, and the guidelines agreed.
    pub fn may_go_on(&self, settings: &GuildSettings) -> bool {
        match self.step {
            0 => {
                (self.verification || settings.verification_level >= 1)
                    && (self.content_filter || settings.explicit_content_filter == 2)
            }
            1 => self.rules.is_some() && self.updates.is_some(),
            _ => self.agreed,
        }
    }

    fn change(&self, settings: &GuildSettings) -> CommunityChange {
        let mut features = settings.features.clone();
        if !features.iter().any(|feature| feature == "COMMUNITY") {
            features.push("COMMUNITY".into());
        }
        CommunityChange {
            features: Some(features),
            rules_channel: Some(self.rules.clone()),
            updates_channel: Some(self.updates.clone()),
            safety_channel: None,
            description: None,
            locale: None,
            verification_level: (settings.verification_level == 0).then_some(1),
            explicit_content_filter: (settings.explicit_content_filter != 2).then_some(2),
            default_notifications: self.mentions_only.then_some(1),
            remove_risky: self.remove_risky,
        }
    }
}

/// Enable Community or Community Overview, with its draft.
#[derive(Clone, Debug)]
pub struct CommunityPage {
    pub original: GuildSettings,
    pub rules: Option<String>,
    pub updates: Option<String>,
    pub safety: Option<String>,
    pub description: String,
    pub locale: String,
    /// Enable Community's form, while open.
    pub enable: Option<EnableForm>,
    /// Disable Community's question is showing.
    pub disabling: bool,
}

impl CommunityPage {
    pub(super) fn new(original: GuildSettings) -> Self {
        Self {
            rules: original.rules_channel.clone(),
            updates: original.updates_channel.clone(),
            safety: original.safety_alerts_channel.clone(),
            description: original.description.clone(),
            locale: original.locale.clone(),
            enable: None,
            disabling: false,
            original,
        }
    }

    /// How many more characters the description may take.
    pub fn description_left(&self) -> i64 {
        COMMUNITY_DESCRIPTION_LIMIT as i64 - self.description.chars().count() as i64
    }

    /// Whether the server is a Community one.
    pub fn community(&self) -> bool {
        self.original.has("COMMUNITY")
    }

    pub(super) fn follow(&mut self, settings: GuildSettings) {
        let old = &self.original;
        if self.rules == old.rules_channel {
            self.rules.clone_from(&settings.rules_channel);
        }
        if self.updates == old.updates_channel {
            self.updates.clone_from(&settings.updates_channel);
        }
        if self.safety == old.safety_alerts_channel {
            self.safety.clone_from(&settings.safety_alerts_channel);
        }
        if self.description == old.description {
            self.description.clone_from(&settings.description);
        }
        if self.locale == old.locale {
            self.locale.clone_from(&settings.locale);
        }
        self.original = settings;
    }

    /// Community Overview's change; none before Community is on.
    pub fn change(&self) -> Option<ServerSettingsChange> {
        if !self.community() {
            return None;
        }
        let old = &self.original;
        let change = CommunityChange {
            rules_channel: (self.rules != old.rules_channel).then(|| self.rules.clone()),
            updates_channel: (self.updates != old.updates_channel).then(|| self.updates.clone()),
            safety_channel: (self.safety != old.safety_alerts_channel)
                .then(|| self.safety.clone())
                .flatten(),
            description: (self.description != old.description).then(|| self.description.clone()),
            locale: (self.locale != old.locale).then(|| self.locale.clone()),
            ..CommunityChange::default()
        };
        (change != CommunityChange::default())
            .then(|| ServerSettingsChange::Community(Box::new(change)))
    }

    /// What an input asks of Discord at once: Finish Setup and Disable
    /// Community.
    pub(super) fn input(&mut self, input: CommunityInput) -> Option<ServerSettingsChange> {
        let settings = &self.original;
        match input {
            CommunityInput::EnableOpen if !self.community() => {
                self.enable = Some(EnableForm {
                    rules: settings.rules_channel.clone(),
                    updates: settings.updates_channel.clone(),
                    mentions_only: true,
                    remove_risky: true,
                    ..EnableForm::default()
                });
            }
            CommunityInput::EnableCancel => self.enable = None,
            CommunityInput::EnableNext => {
                if let Some(form) = &mut self.enable
                    && form.step < 2
                    && form.may_go_on(settings)
                {
                    form.step += 1;
                }
            }
            CommunityInput::EnableBack => {
                if let Some(form) = &mut self.enable {
                    form.step = form.step.saturating_sub(1);
                }
            }
            CommunityInput::EnableTick(tick) => {
                if let Some(form) = &mut self.enable {
                    let flag = match tick {
                        EnableTick::Verification => &mut form.verification,
                        EnableTick::ContentFilter => &mut form.content_filter,
                        EnableTick::MentionsOnly => &mut form.mentions_only,
                        EnableTick::RemoveRisky => &mut form.remove_risky,
                        EnableTick::Agreed => &mut form.agreed,
                    };
                    *flag = !*flag;
                }
            }
            CommunityInput::EnableRules(channel) => {
                if let Some(form) = &mut self.enable {
                    form.rules = Some(channel);
                }
            }
            CommunityInput::EnableUpdates(channel) => {
                if let Some(form) = &mut self.enable {
                    form.updates = Some(channel);
                }
            }
            CommunityInput::EnableFinish => {
                let form = self.enable.as_ref()?;
                let ready =
                    form.step == 2 && form.agreed && form.rules.is_some() && form.updates.is_some();
                return ready
                    .then(|| ServerSettingsChange::Community(Box::new(form.change(settings))));
            }
            CommunityInput::Rules(channel) => self.rules = channel,
            CommunityInput::Updates(channel) => self.updates = channel,
            CommunityInput::SafetyChannel(channel) => self.safety = Some(channel),
            CommunityInput::Description(text) => {
                self.description = text.chars().take(COMMUNITY_DESCRIPTION_LIMIT).collect();
            }
            CommunityInput::Locale(locale) => {
                if LOCALES.iter().any(|(code, _)| *code == locale) {
                    self.locale = locale;
                }
            }
            CommunityInput::Disable => self.disabling = self.community(),
            CommunityInput::DisableCancel => self.disabling = false,
            CommunityInput::DisableConfirm if self.disabling => {
                let features = settings
                    .features
                    .iter()
                    .filter(|feature| *feature != "COMMUNITY")
                    .cloned()
                    .collect();
                return Some(ServerSettingsChange::Community(Box::new(CommunityChange {
                    features: Some(features),
                    ..CommunityChange::default()
                })));
            }
            _ => {}
        }
        None
    }
}

/// The Welcome Screen, with its draft.
#[derive(Clone, Debug)]
pub struct WelcomePage {
    pub original: WelcomeScreen,
    pub draft: WelcomeScreen,
}

impl WelcomePage {
    pub(super) fn new(original: WelcomeScreen) -> Self {
        Self {
            draft: original.clone(),
            original,
        }
    }

    /// Takes in the screen as it now stands, changed elsewhere: what the
    /// draft didn't change follows it.
    pub(super) fn follow(&mut self, now: WelcomeScreen) {
        let (draft, old) = (&mut self.draft, &self.original);
        if draft.enabled == old.enabled {
            draft.enabled = now.enabled;
        }
        if draft.description == old.description {
            draft.description.clone_from(&now.description);
        }
        if draft.channels == old.channels {
            draft.channels.clone_from(&now.channels);
        }
        self.original = now;
    }

    pub fn change(&self) -> Option<ServerSettingsChange> {
        (self.draft != self.original)
            .then(|| ServerSettingsChange::WelcomeScreen(self.draft.clone()))
    }

    /// Discord wants each recommended channel described.
    pub fn problem(&self) -> Option<String> {
        self.draft
            .channels
            .iter()
            .any(|channel| channel.description.trim().is_empty())
            .then(|| "Each recommended channel needs a description.".to_owned())
    }

    pub(super) fn input(&mut self, input: CommunityInput) {
        let draft = &mut self.draft;
        match input {
            CommunityInput::WelcomeEnabled => draft.enabled = !draft.enabled,
            CommunityInput::WelcomeDescription(text) => {
                draft.description = text.chars().take(WELCOME_DESCRIPTION_LIMIT).collect();
            }
            CommunityInput::WelcomeAdd(channel) => {
                if draft.channels.len() < WELCOME_CHANNELS
                    && !draft.channels.iter().any(|known| known.channel == channel)
                {
                    draft.channels.push(WelcomeChannel {
                        channel,
                        ..WelcomeChannel::default()
                    });
                }
            }
            CommunityInput::WelcomeRemove(at) => {
                if at < draft.channels.len() {
                    draft.channels.remove(at);
                }
            }
            CommunityInput::WelcomeMove(from, to) => move_item(&mut draft.channels, from, to),
            CommunityInput::WelcomeChannelDescription(at, text) => {
                if let Some(channel) = draft.channels.get_mut(at) {
                    channel.description = text
                        .chars()
                        .take(WELCOME_CHANNEL_DESCRIPTION_LIMIT)
                        .collect();
                }
            }
            CommunityInput::WelcomeChannelEmoji(at, text) => {
                if let Some(channel) = draft.channels.get_mut(at) {
                    let emoji = Written::read(&text);
                    channel.emoji_id = emoji.id;
                    channel.emoji_name = emoji.name;
                }
            }
            _ => {}
        }
    }
}

/// Onboarding, with its draft and the question open.
#[derive(Clone, Debug)]
pub struct OnboardingPage {
    pub original: OnboardingSetup,
    pub draft: OnboardingSetup,
    /// The question open for editing, by its place.
    pub open: Option<usize>,
    /// Makes new questions' and answers' ids.
    made: u64,
}

impl OnboardingPage {
    pub(super) fn new(original: OnboardingSetup) -> Self {
        Self {
            draft: original.clone(),
            original,
            open: None,
            made: 0,
        }
    }

    /// Takes what Discord now has, keeping the open question open.
    pub(super) fn carry(mut self, was: &Self) -> Self {
        self.open = was.open.filter(|at| *at < self.draft.prompts.len());
        self.made = was.made;
        self
    }

    /// Takes in the setup as it now stands, changed elsewhere: what the
    /// draft didn't change follows it, and the open question stays open
    /// wherever it now is.
    pub(super) fn follow(&mut self, now: OnboardingSetup) {
        let (draft, old) = (&mut self.draft, &self.original);
        if draft.enabled == old.enabled {
            draft.enabled = now.enabled;
        }
        if draft.mode == old.mode {
            draft.mode = now.mode;
        }
        if draft.default_channels == old.default_channels {
            draft.default_channels.clone_from(&now.default_channels);
        }
        if draft.prompts == old.prompts {
            let open = self.open.and_then(|at| draft.prompts.get(at));
            self.open =
                open.and_then(|open| now.prompts.iter().position(|prompt| prompt.id == open.id));
            draft.prompts.clone_from(&now.prompts);
        }
        // Discord's word on it, which nothing here changes.
        draft.below_requirements = now.below_requirements;
        self.original = now;
    }

    pub fn change(&self) -> Option<ServerSettingsChange> {
        (self.draft != self.original).then(|| ServerSettingsChange::Onboarding(self.draft.clone()))
    }

    /// What Discord would refuse: a question without a title or answers,
    /// an answer without a title, and turning onboarding on with fewer
    /// channels than it wants. One already on may be saved with fewer, as
    /// Discord only marks it then, but not without any.
    pub fn problem(&self) -> Option<String> {
        let draft = &self.draft;
        if draft.enabled && !self.original.enabled && draft.counted().len() < ONBOARDING_CHANNELS {
            return Some(
                "Onboarding needs at least 7 channels for new members before it can be turned on."
                    .to_owned(),
            );
        }
        if draft.enabled && draft.default_channels.is_empty() {
            return Some("Onboarding needs at least one default channel.".to_owned());
        }
        for prompt in &draft.prompts {
            if prompt.title.trim().is_empty() {
                return Some("Each question needs a title.".to_owned());
            }
            if prompt.options.is_empty() {
                return Some("Each question needs at least one answer.".to_owned());
            }
            if prompt
                .options
                .iter()
                .any(|option| option.title.trim().is_empty())
            {
                return Some("Each answer needs a title.".to_owned());
            }
        }
        None
    }

    /// A new id for a question or answer, as Discord's client makes them:
    /// a snowflake of now, which Discord takes as it is.
    fn new_id(&mut self, now_ms: u64) -> String {
        self.made += 1;
        let at = now_ms.saturating_sub(1_420_070_400_000);
        ((at << 22) | (self.made & 0xfff)).to_string()
    }

    /// Whether one more question may be asked before joining.
    pub fn room_before(&self) -> bool {
        let before = self.draft.prompts.iter();
        before.filter(|prompt| prompt.in_onboarding).count() < ONBOARDING_BEFORE
    }

    pub(super) fn input(&mut self, input: CommunityInput, now_ms: u64) {
        let room = self.room_before();
        match input {
            CommunityInput::OnboardingEnabled => self.draft.enabled = !self.draft.enabled,
            CommunityInput::DefaultChannel(channel) => {
                toggle(&mut self.draft.default_channels, channel);
            }
            CommunityInput::AddPrompt(before) => {
                if self.draft.prompts.len() < ONBOARDING_PROMPTS && (room || !before) {
                    let id = self.new_id(now_ms);
                    self.draft.prompts.push(OnboardingPrompt {
                        id,
                        in_onboarding: before,
                        ..OnboardingPrompt::default()
                    });
                    self.open = Some(self.draft.prompts.len() - 1);
                }
            }
            CommunityInput::OpenPrompt(at) => {
                self.open = (self.open != Some(at) && at < self.draft.prompts.len()).then_some(at);
            }
            CommunityInput::RemovePrompt(at) => {
                if at < self.draft.prompts.len() {
                    self.draft.prompts.remove(at);
                    self.open = None;
                }
            }
            CommunityInput::MovePrompt(from, to) => {
                move_item(&mut self.draft.prompts, from, to);
                self.open = None;
            }
            CommunityInput::AddOption => {
                let id = self.new_id(now_ms);
                if let Some(prompt) = self.open_prompt()
                    && prompt.options.len() < ONBOARDING_OPTIONS
                {
                    prompt.options.push(OnboardingOption {
                        id,
                        ..OnboardingOption::default()
                    });
                }
            }
            input => {
                let Some(prompt) = self.open_prompt() else {
                    return;
                };
                let asks = input == CommunityInput::PromptFlag(PromptFlag::InOnboarding);
                if asks && !prompt.in_onboarding && !room {
                    return;
                }
                prompt_input(prompt, input);
            }
        }
    }

    fn open_prompt(&mut self) -> Option<&mut OnboardingPrompt> {
        self.draft.prompts.get_mut(self.open?)
    }
}

/// An edit of the open question.
fn prompt_input(prompt: &mut OnboardingPrompt, input: CommunityInput) {
    match input {
        CommunityInput::PromptTitle(text) => {
            prompt.title = text.chars().take(ONBOARDING_TITLE_LIMIT).collect();
        }
        CommunityInput::PromptFlag(flag) => match flag {
            PromptFlag::SingleSelect => prompt.single_select = !prompt.single_select,
            PromptFlag::Required => prompt.required = !prompt.required,
            PromptFlag::InOnboarding => prompt.in_onboarding = !prompt.in_onboarding,
            PromptFlag::Dropdown => prompt.kind = 1 - prompt.kind.min(1),
        },
        CommunityInput::RemoveOption(at) => {
            if at < prompt.options.len() {
                prompt.options.remove(at);
            }
        }
        CommunityInput::OptionTitle(at, text) => {
            if let Some(option) = prompt.options.get_mut(at) {
                option.title = text.chars().take(ONBOARDING_OPTION_TITLE_LIMIT).collect();
            }
        }
        CommunityInput::OptionDescription(at, text) => {
            if let Some(option) = prompt.options.get_mut(at) {
                option.description = text
                    .chars()
                    .take(ONBOARDING_OPTION_DESCRIPTION_LIMIT)
                    .collect();
            }
        }
        CommunityInput::OptionEmoji(at, text) => {
            if let Some(option) = prompt.options.get_mut(at) {
                let emoji = Written::read(&text);
                option.emoji_id = emoji.id;
                option.emoji_animated = emoji.animated;
                option.emoji_name = emoji.name;
            }
        }
        CommunityInput::OptionChannel(at, channel) => {
            if let Some(option) = prompt.options.get_mut(at) {
                toggle(&mut option.channels, channel);
            }
        }
        CommunityInput::OptionRole(at, role) => {
            if let Some(option) = prompt.options.get_mut(at) {
                toggle(&mut option.roles, role);
            }
        }
        _ => {}
    }
}

/// Server Template, with its title and description as they're written.
#[derive(Clone, Debug, Default)]
pub struct TemplatePage {
    /// The server's template, if it has one.
    pub template: Option<ServerTemplate>,
    pub name: String,
    pub description: String,
    /// Delete Template's question is showing.
    pub deleting: bool,
}

impl TemplatePage {
    pub(super) fn new(templates: Vec<ServerTemplate>) -> Self {
        let template = templates.into_iter().next();
        Self {
            name: template
                .as_ref()
                .map(|t| t.name.clone())
                .unwrap_or_default(),
            description: template
                .as_ref()
                .map(|t| t.description.clone())
                .unwrap_or_default(),
            template,
            deleting: false,
        }
    }

    /// The template's link, as Discord's client copies it.
    pub fn link(&self) -> Option<String> {
        let template = self.template.as_ref()?;
        Some(format!("https://discord.new/{}", template.code))
    }

    /// Whether the title and description differ from the template's.
    pub fn edited(&self) -> bool {
        self.template.as_ref().is_some_and(|template| {
            // Spaces Discord keeps around them are no change.
            template.name.trim() != self.name.trim()
                || template.description.trim() != self.description.trim()
        })
    }

    /// Whether leaving would lose what's written: changes to the template's
    /// texts, or a new one's.
    pub(super) fn unsaved(&self) -> bool {
        let written = !self.name.trim().is_empty() || !self.description.trim().is_empty();
        self.edited() || (self.template.is_none() && written)
    }

    /// Whether Generate Template, or Save Changes, may be pressed.
    pub fn may_save(&self) -> bool {
        let name = self.name.trim();
        !name.is_empty() && (self.template.is_none() || self.edited())
    }

    pub(super) fn input(&mut self, input: CommunityInput) -> Option<TemplateAction> {
        match input {
            CommunityInput::TemplateName(text) => {
                self.name = text.chars().take(TEMPLATE_NAME_LIMIT).collect();
            }
            CommunityInput::TemplateDescription(text) => {
                self.description = text.chars().take(TEMPLATE_DESCRIPTION_LIMIT).collect();
            }
            CommunityInput::TemplateSave if self.may_save() => {
                let (name, description) = (
                    self.name.trim().to_owned(),
                    self.description.trim().to_owned(),
                );
                return Some(match &self.template {
                    Some(template) => TemplateAction::Edit {
                        code: template.code.clone(),
                        name,
                        description,
                    },
                    None => TemplateAction::Create { name, description },
                });
            }
            CommunityInput::TemplateSync => {
                return self
                    .template
                    .as_ref()
                    .map(|template| TemplateAction::Sync(template.code.clone()));
            }
            CommunityInput::TemplateDelete => self.deleting = self.template.is_some(),
            CommunityInput::TemplateCancel => self.deleting = false,
            CommunityInput::TemplateConfirm if self.deleting => {
                return self
                    .template
                    .as_ref()
                    .map(|template| TemplateAction::Delete(template.code.clone()));
            }
            _ => {}
        }
        None
    }
}

/// Ticks an id onto a list, or off it.
fn toggle(list: &mut Vec<String>, id: String) {
    match list.iter().position(|known| *known == id) {
        Some(at) => {
            list.remove(at);
        }
        None => list.push(id),
    }
}

/// Moves an item from its place to another, those between shifting by one.
fn move_item<T>(items: &mut Vec<T>, from: usize, to: usize) {
    if from < items.len() && to < items.len() {
        let item = items.remove(from);
        items.insert(to, item);
    }
}

/// An emoji as it's written: a Unicode one's text, or a custom one's
/// `<:name:id>`, `<a:name:id>` while it moves.
#[derive(Default)]
struct Written {
    id: Option<String>,
    name: Option<String>,
    animated: bool,
}

impl Written {
    fn read(text: &str) -> Self {
        let text = text.trim();
        let custom = text
            .strip_prefix('<')
            .and_then(|rest| rest.strip_suffix('>'))
            .and_then(|rest| {
                let mut parts = rest.split(':');
                let (moving, name, id) = (parts.next()?, parts.next()?, parts.next()?);
                Some((moving == "a", name, id))
            });
        match custom {
            Some((animated, name, id)) => Self {
                id: Some(id.to_owned()),
                name: Some(name.to_owned()),
                animated,
            },
            None => Self {
                name: (!text.is_empty()).then(|| text.to_owned()),
                ..Self::default()
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(features: &[&str]) -> GuildSettings {
        GuildSettings {
            features: features.iter().map(|f| (*f).to_owned()).collect(),
            locale: "en-US".into(),
            ..GuildSettings::default()
        }
    }

    #[test]
    fn enable_community_goes_step_by_step_and_sends_its_settings() {
        let mut page = CommunityPage::new(settings(&["NEWS"]));
        page.input(CommunityInput::EnableOpen);
        page.input(CommunityInput::EnableNext);
        assert_eq!(page.enable.as_ref().unwrap().step, 0, "safety first");
        page.input(CommunityInput::EnableTick(EnableTick::Verification));
        page.input(CommunityInput::EnableTick(EnableTick::ContentFilter));
        page.input(CommunityInput::EnableNext);
        page.input(CommunityInput::EnableRules(NEW_CHANNEL.into()));
        page.input(CommunityInput::EnableUpdates("12".into()));
        page.input(CommunityInput::EnableNext);
        assert!(
            page.input(CommunityInput::EnableFinish).is_none(),
            "not agreed"
        );
        page.input(CommunityInput::EnableTick(EnableTick::Agreed));
        let Some(ServerSettingsChange::Community(change)) =
            page.input(CommunityInput::EnableFinish)
        else {
            panic!("a change");
        };
        assert_eq!(
            change.features,
            Some(vec!["NEWS".into(), "COMMUNITY".into()])
        );
        assert_eq!(change.rules_channel, Some(Some("1".into())));
        assert_eq!(change.verification_level, Some(1));
        assert_eq!(change.explicit_content_filter, Some(2));
        assert_eq!(change.default_notifications, Some(1));
        assert!(change.remove_risky);
    }

    #[test]
    fn the_overview_edits_and_disables() {
        let mut original = settings(&["COMMUNITY", "NEWS"]);
        original.rules_channel = Some("1".into());
        original.updates_channel = Some("2".into());
        let mut page = CommunityPage::new(original);
        assert!(page.change().is_none());
        page.input(CommunityInput::Locale("it".into()));
        page.input(CommunityInput::Locale("xx".into()));
        let Some(ServerSettingsChange::Community(change)) = page.change() else {
            panic!("a change");
        };
        assert_eq!(change.locale.as_deref(), Some("it"));
        page.input(CommunityInput::Updates(None));
        page.input(CommunityInput::SafetyChannel("3".into()));
        page.input(CommunityInput::Description("a".repeat(301)));
        let Some(ServerSettingsChange::Community(change)) = page.change() else {
            panic!("a change");
        };
        assert_eq!(change.updates_channel, Some(None), "as Discord's None");
        assert_eq!(change.safety_channel.as_deref(), Some("3"));
        assert_eq!(change.description.map(|text| text.len()), Some(300));
        assert!(
            page.input(CommunityInput::DisableConfirm).is_none(),
            "asks first"
        );
        page.input(CommunityInput::Disable);
        let Some(ServerSettingsChange::Community(change)) =
            page.input(CommunityInput::DisableConfirm)
        else {
            panic!("disables");
        };
        assert_eq!(change.features, Some(vec!["NEWS".into()]));
    }

    #[test]
    fn onboarding_questions_are_made_and_edited() {
        let mut page = OnboardingPage::new(OnboardingSetup::default());
        page.input(
            CommunityInput::DefaultChannel("5".into()),
            1_700_000_000_000,
        );
        page.input(CommunityInput::AddPrompt(true), 1_700_000_000_000);
        assert_eq!(page.open, Some(0));
        assert!(page.problem().is_some(), "no title yet");
        page.input(CommunityInput::PromptTitle("Pick".into()), 0);
        page.input(CommunityInput::AddOption, 1_700_000_000_000);
        page.input(CommunityInput::OptionTitle(0, "Games".into()), 0);
        page.input(CommunityInput::OptionChannel(0, "6".into()), 0);
        page.input(CommunityInput::OptionRole(0, "7".into()), 0);
        page.input(CommunityInput::OptionEmoji(0, " 🎮 ".into()), 0);
        page.input(CommunityInput::PromptFlag(PromptFlag::Required), 0);
        assert_eq!(page.problem(), None);
        let prompt = &page.draft.prompts[0];
        assert_ne!(prompt.id, prompt.options[0].id);
        assert_eq!(prompt.options[0].emoji_name.as_deref(), Some("🎮"));
        assert!(prompt.required && prompt.in_onboarding);
        assert!(page.change().is_some());
        page.input(CommunityInput::OptionChannel(0, "6".into()), 0);
        assert!(page.draft.prompts[0].options[0].channels.is_empty());
        page.input(CommunityInput::OptionEmoji(0, "<a:pog:42>".into()), 0);
        let option = &page.draft.prompts[0].options[0];
        assert_eq!(option.emoji_id.as_deref(), Some("42"));
        assert_eq!(option.emoji_name.as_deref(), Some("pog"));
        assert!(option.emoji_animated);
        page.input(CommunityInput::AddPrompt(false), 1_700_000_000_000);
        assert!(!page.draft.prompts[1].in_onboarding, "asked after joining");
        page.input(CommunityInput::MovePrompt(1, 0), 0);
        assert_eq!(page.draft.prompts[1].title, "Pick");
        page.input(CommunityInput::RemovePrompt(1), 0);
        page.input(CommunityInput::RemovePrompt(0), 0);
        assert!(page.draft.prompts.is_empty() && page.open.is_none());
    }

    #[test]
    fn onboarding_turns_on_with_seven_channels_and_asks_four_before() {
        let mut page = OnboardingPage::new(OnboardingSetup::default());
        for id in 0..6 {
            page.input(CommunityInput::DefaultChannel(id.to_string()), 0);
        }
        assert_eq!(page.problem(), None, "it may be prepared while off");
        page.input(CommunityInput::OnboardingEnabled, 0);
        assert!(page.problem().is_some(), "six aren't enough");
        page.input(CommunityInput::DefaultChannel("6".into()), 0);
        assert_eq!(page.problem(), None);
        // One that's on already may be saved with fewer.
        let mut on = OnboardingPage::new(page.draft.clone());
        on.input(CommunityInput::DefaultChannel("6".into()), 0);
        assert_eq!(on.problem(), None);

        for _ in 0..5 {
            page.input(CommunityInput::AddPrompt(true), 1_700_000_000_000);
        }
        assert_eq!(page.draft.prompts.len(), ONBOARDING_BEFORE);
        page.input(CommunityInput::AddPrompt(false), 1_700_000_000_000);
        page.input(CommunityInput::PromptFlag(PromptFlag::InOnboarding), 0);
        assert!(!page.draft.prompts[4].in_onboarding, "no fifth");
        page.input(CommunityInput::OpenPrompt(0), 0);
        page.input(CommunityInput::PromptFlag(PromptFlag::InOnboarding), 0);
        page.input(CommunityInput::OpenPrompt(4), 0);
        page.input(CommunityInput::PromptFlag(PromptFlag::InOnboarding), 0);
        assert!(page.draft.prompts[4].in_onboarding, "one made room");
    }

    #[test]
    fn answers_channels_count_only_in_the_advanced_mode() {
        let mut setup = OnboardingSetup {
            default_channels: vec!["1".into(), "2".into()],
            prompts: vec![OnboardingPrompt {
                options: vec![OnboardingOption {
                    channels: vec!["2".into(), "3".into()],
                    ..OnboardingOption::default()
                }],
                ..OnboardingPrompt::default()
            }],
            ..OnboardingSetup::default()
        };
        assert_eq!(setup.counted().len(), 2);
        setup.mode = 1;
        assert_eq!(setup.counted().len(), 3, "each once");
    }

    #[test]
    fn the_welcome_screen_keeps_five_channels() {
        let mut page = WelcomePage::new(WelcomeScreen::default());
        for id in 0..7 {
            page.input(CommunityInput::WelcomeAdd(id.to_string()));
        }
        assert_eq!(page.draft.channels.len(), WELCOME_CHANNELS);
        assert!(page.problem().is_some(), "undescribed");
        page.input(CommunityInput::WelcomeMove(0, 2));
        let order: Vec<&str> = page
            .draft
            .channels
            .iter()
            .map(|channel| channel.channel.as_str())
            .collect();
        assert_eq!(order, ["1", "2", "0", "3", "4"]);
        page.input(CommunityInput::WelcomeChannelEmoji(0, "<:pog:42>".into()));
        assert_eq!(page.draft.channels[0].emoji_id.as_deref(), Some("42"));
        page.input(CommunityInput::WelcomeChannelEmoji(0, String::new()));
        assert_eq!(page.draft.channels[0].emoji_id, None);
        assert_eq!(page.draft.channels[0].emoji_name, None);
        page.input(CommunityInput::WelcomeRemove(4));
        assert_eq!(page.draft.channels.len(), 4);
    }

    #[test]
    fn a_welcome_screen_changed_elsewhere_keeps_what_the_draft_changed() {
        let screen = |description: &str, enabled| WelcomeScreen {
            enabled,
            description: description.into(),
            channels: vec![],
        };
        let mut page = WelcomePage::new(screen("Hi", false));
        page.input(CommunityInput::WelcomeDescription("Mine".into()));
        page.follow(screen("Theirs", true));
        assert_eq!(page.draft, screen("Mine", true));
        assert_eq!(page.original, screen("Theirs", true));
        let mut page = WelcomePage::new(screen("Hi", false));
        page.follow(screen("Theirs", true));
        assert!(page.change().is_none(), "nothing was written");
    }

    #[test]
    fn onboarding_changed_elsewhere_keeps_what_the_draft_changed() {
        let question = |id: &str, title: &str| OnboardingPrompt {
            id: id.into(),
            title: title.into(),
            ..OnboardingPrompt::default()
        };
        let setup = |channels: &[&str], prompts| OnboardingSetup {
            default_channels: channels.iter().map(|id| (*id).to_owned()).collect(),
            prompts,
            ..OnboardingSetup::default()
        };
        let mut page = OnboardingPage::new(setup(&["11"], vec![question("1", "Games?")]));
        page.input(CommunityInput::OpenPrompt(0), 0);
        page.input(CommunityInput::DefaultChannel("12".into()), 0);
        let theirs = vec![question("2", "Pets?"), question("1", "Which games?")];
        page.follow(setup(&["11", "13"], theirs.clone()));
        assert_eq!(page.draft.default_channels, ["11", "12"], "the draft's");
        assert_eq!(page.draft.prompts, theirs);
        assert_eq!(page.open, Some(1), "the same question");

        // A question written stays, whatever became of it.
        page.input(CommunityInput::PromptTitle("Mine".into()), 0);
        page.follow(setup(&["11"], vec![]));
        assert_eq!(page.draft.prompts[1].title, "Mine");
        assert_eq!(page.open, Some(1));
    }

    #[test]
    fn a_template_is_generated_edited_and_deleted() {
        let mut page = TemplatePage::new(vec![]);
        assert!(!page.unsaved());
        assert_eq!(
            page.input(CommunityInput::TemplateSave),
            None,
            "a title first"
        );
        page.input(CommunityInput::TemplateName(" Crew ".into()));
        assert!(page.unsaved());
        assert_eq!(
            page.input(CommunityInput::TemplateSave),
            Some(TemplateAction::Create {
                name: "Crew".into(),
                description: String::new()
            })
        );
        let mut page = TemplatePage::new(vec![ServerTemplate {
            code: "abc".into(),
            name: "Crew".into(),
            ..ServerTemplate::default()
        }]);
        assert_eq!(page.link().as_deref(), Some("https://discord.new/abc"));
        assert!(!page.may_save());
        page.input(CommunityInput::TemplateDescription("Ours".into()));
        assert!(matches!(
            page.input(CommunityInput::TemplateSave),
            Some(TemplateAction::Edit { .. })
        ));
        assert_eq!(page.input(CommunityInput::TemplateConfirm), None);
        page.input(CommunityInput::TemplateDelete);
        assert_eq!(
            page.input(CommunityInput::TemplateConfirm),
            Some(TemplateAction::Delete("abc".into()))
        );
    }
}
