//! A Discord server's settings, as Discord's client shows them: a page for
//! each part of the server, listed by what this account may change. Only
//! the open page's settings are held, from when it opens to when it
//! closes. Each page edits a draft against what Discord has; once the draft
//! differs, Discord's bar offers to reset or save it, and leaving the page
//! waits until one is chosen. See "Server settings" in docs/discord/server-settings.md.

use super::*;
use crate::{
    application::profile_editor::PictureEdit,
    chat::{
        AuditLog, AuditQuery, AutomodDid, AutomodRule, Ban, BansAction, GuildSettings, Permission,
        PickedPicture, ServerPicture, ServerSettingsChange, ServerSettingsPage, SettingsSection,
        WebhooksAction,
    },
};

mod applications;
mod audit_log;
mod automod;
mod bans;
mod boost;
mod command_permissions;
mod community;
mod engagement;
mod expressions;
mod insights;
mod invites;
mod members;
mod official;
mod ownership;
mod people_input;
mod permissions;
mod profile;
mod role_input;
mod roles;
mod safety;
mod server_tag;
mod soundboard;
mod webhooks;

pub use applications::{ApplicationInput, ApplicationsPage};
use audit_log::Known;
pub use audit_log::{
    AUDIT_ACTIONS, AUDIT_PAGE, AuditInput, AuditKind, AuditLine, AuditLogPage, AuditRow,
    Span as AuditSpan, Words as AuditWords,
};
pub use automod::{
    AUTOMOD_PRESETS, AUTOMOD_TIMEOUTS, AutomodForm, AutomodInput, AutomodPage, AutomodText,
};
pub use bans::{BANS_BATCH, BANS_PER_PAGE, BanInput, BansPage};
pub use boost::BoostPage;
pub use command_permissions::{
    COMMAND_OVERRIDE_LIMIT, CommandContext, CommandEdit, CommandInput, CommandLock, CommandPerms,
    DenyLock, OVERWRITE_CHANNEL, OVERWRITE_ROLE, OVERWRITE_USER, Picker, PickerRow, SelfDeny,
    all_channels,
};
pub use community::{
    CommunityInput, CommunityPage, EnableForm, EnableTick, LOCALES, NEW_CHANNEL, OnboardingPage,
    PromptFlag, TEMPLATE_DESCRIPTION_LIMIT, TEMPLATE_NAME_LIMIT, TemplatePage, WelcomePage,
};
pub use engagement::{AFK_TIMEOUTS, BOOSTED, EngagementPage, SETUP_TIPS, WELCOME, WELCOME_STICKER};
pub use expressions::{
    EMOJI_NAME_LIMIT, EmojiInput, EmojiPage, EmojiUpload, ExpressionRules, LEVEL_BOOSTS,
    STICKER_DESCRIPTION_LIMIT, STICKER_NAME_LIMIT, StickerCard, StickerDraft, StickerInput,
    StickersPage, emoji_name,
};
pub use insights::{InsightsInput, InsightsPage};
pub use invites::{InviteInput, InvitesPage, PAUSE_HOURS, SecurityDraft};
pub use members::{
    BAN_REASONS, BULK_ROLES_LIMIT, BulkDialog, BulkKind, ListDialog, MEMBER_DATES,
    MEMBER_JOIN_METHODS, MEMBER_PAGE_SIZES, MEMBER_SIGNALS, MEMBER_SORTS, MEMBERS_CHUNK,
    MemberFilters, MemberInput, MembersPage, PRUNE_DAYS, PruneDialog, SELECT_LIMIT, list_entries,
};
pub use official::{OFFICIAL_DEFAULT_COLOR, OfficialPage};
pub use ownership::{DeleteAsk, Ownership, OwnershipInput, TransferAsk};
pub use permissions::{PermissionGroup, PermissionInfo, ROLE_PERMISSIONS, elevated_permissions};
pub use profile::{DESCRIPTION_LIMIT, ProfilePage, SettingsText};
pub use role_input::RoleInput;
pub use roles::{
    ADD_MEMBERS_LIMIT, AddMembers, DEFAULT_ROLE_COLOR, HOLOGRAPHIC, PermissionLock, ROLE_COLORS,
    ROLE_ICON_LIMIT, ROLE_NAME_LIMIT, RoleConfirm, RoleDraft, RoleLock, RoleRules, RoleStyle,
    RoleTab, RolesPage,
};
pub use safety::{FILTER_ALL, HIGHEST_VERIFICATION, MfaRule, SafetyChoice, SafetyPage};
pub use server_tag::{TAG_PALETTES, TagPage};
pub use soundboard::{SOUND_NAME_LIMIT, SOUND_NAME_MIN, SoundForm, SoundInput, SoundsPage};
pub use webhooks::{
    IntegrationsTab, WEBHOOK_NAME_LIMIT, WEBHOOK_NAMES, WebhookDraft, WebhookInput, WebhooksPage,
};

/// The settings of a Discord server, while they're open.
#[derive(Clone, Debug)]
pub struct ServerSettings {
    /// The server's id.
    pub server: String,
    pub section: SettingsSection,
    /// What the page shows; none while Discord sends it.
    pub page: Option<Page>,
    /// A picture being read for the page.
    pub reading: Option<(ServerPicture, PathBuf)>,
    /// Discord is taking the changes.
    pub saving: bool,
    pub error: Option<String>,
    /// How many times leaving was refused for unsaved changes: the bar
    /// shakes each time, as Discord's does.
    pub nudge: u32,
    /// Leaving refused in a row for unsaved changes. Past [`LEAVE_TRIES`]
    /// the settings close anyway, dropping the draft, so a draft that can't
    /// be saved or reset never keeps them open.
    pub refused: u8,
    /// Delete Server's or Transfer Ownership's dialog, while open.
    pub ownership: Option<Ownership>,
}

/// How many times in a row leaving with unsaved changes shakes the bar
/// before the settings close anyway, without them.
pub const LEAVE_TRIES: u8 = 2;

/// A page of the settings, holding what Discord has and the draft.
#[derive(Clone, Debug)]
pub enum Page {
    Profile(ProfilePage),
    ServerTag(TagPage),
    Engagement(EngagementPage),
    BoostPerks(BoostPage),
    Emoji(Box<EmojiPage>),
    Stickers(Box<StickersPage>),
    Members(Box<MembersPage>),
    Roles(Box<RolesPage>),
    Invites(Box<InvitesPage>),
    Safety(SafetyPage),
    AutoMod(Box<AutomodPage>),
    AuditLog(Box<AuditLogPage>),
    Bans(Box<BansPage>),
    Webhooks(Box<WebhooksPage>),
    Soundboard(Box<SoundsPage>),
    Applications(Box<ApplicationsPage>),
    Community(Box<CommunityPage>),
    WelcomeScreen(Box<WelcomePage>),
    Onboarding(Box<OnboardingPage>),
    Template(Box<TemplatePage>),
    Official(OfficialPage),
    Insights(Box<InsightsPage>),
}

/// A switch of a settings page: one of Engagement's system messages, by
/// its bit, or Boost Perks' progress bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsToggle {
    SystemMessage(u64),
    ProgressBar,
    /// Engagement's Enable Server Widget.
    Widget,
    /// Enable Server Tag.
    ServerTag,
}

/// A choice from a settings page's lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsChoice {
    /// A text channel by its Discord id, or none.
    SystemChannel(Option<String>),
    /// 0 for all messages, 1 for only mentions.
    Notifications(u8),
    /// A voice channel by its Discord id, or none.
    AfkChannel(Option<String>),
    /// Seconds, one of [`AFK_TIMEOUTS`].
    AfkTimeout(u32),
    /// Safety Setup's, saved as it's made.
    Safety(SafetyChoice),
    /// The channel the widget's invite is to, by Discord id, or none.
    WidgetChannel(Option<String>),
    /// Server Tag's badge, by Discord's type, and its colours, by their
    /// place in [`TAG_PALETTES`].
    TagBadge(u8),
    TagColors(usize),
    /// Official Messages' colour, 0xrrggbb, or Default.
    OfficialColor(Option<u32>),
}

impl ServerSettings {
    /// Waiting for Discord to send the page.
    pub fn loading(&self) -> bool {
        self.page.is_none() && self.error.is_none()
    }

    /// Whether the draft differs from what Discord has.
    pub fn changed(&self) -> bool {
        self.change().is_some()
    }

    /// What saving would change.
    pub fn change(&self) -> Option<ServerSettingsChange> {
        match self.page.as_ref()? {
            Page::Profile(page) => page.change(),
            Page::ServerTag(page) => page.change(),
            Page::Official(page) => page.change(),
            Page::Engagement(page) => page.change(),
            Page::BoostPerks(page) => page.change(),
            Page::Roles(page) => page.change(),
            Page::Community(page) => page.change(),
            Page::WelcomeScreen(page) => page.change(),
            Page::Onboarding(page) => page.change(),
            // Saved as they're made, as in Discord's client.
            Page::Template(_)
            | Page::Emoji(_)
            | Page::Stickers(_)
            | Page::Members(_)
            | Page::Invites(_)
            | Page::Safety(_)
            | Page::AutoMod(_)
            | Page::AuditLog(_)
            | Page::Bans(_)
            | Page::Webhooks(_)
            | Page::Soundboard(_)
            | Page::Applications(_)
            | Page::Insights(_) => None,
        }
    }

    /// Whether the page saves each change as it's made, without the bar.
    pub fn immediate(&self) -> bool {
        matches!(
            self.section,
            SettingsSection::Emoji
                | SettingsSection::Stickers
                | SettingsSection::Members
                | SettingsSection::Invites
                | SettingsSection::Safety
                | SettingsSection::AutoMod
                | SettingsSection::AuditLog
                | SettingsSection::Bans
                | SettingsSection::Webhooks
                | SettingsSection::Soundboard
                | SettingsSection::Applications
                | SettingsSection::Template
                | SettingsSection::Insights
        )
    }

    /// Why the draft can't be saved as it is.
    pub fn problem(&self) -> Option<String> {
        match self.page.as_ref()? {
            Page::Profile(page) => page.problem(),
            Page::ServerTag(page) => page.problem(),
            Page::Official(page) => page.problem(),
            Page::BoostPerks(page) => page.problem(),
            Page::Roles(page) => page.problem(),
            Page::Community(page) => page.problem(),
            Page::WelcomeScreen(page) => page.problem(),
            Page::Onboarding(page) => page.problem(),
            Page::Template(_)
            | Page::Engagement(_)
            | Page::Emoji(_)
            | Page::Stickers(_)
            | Page::Members(_)
            | Page::Invites(_)
            | Page::Safety(_)
            | Page::AutoMod(_)
            | Page::AuditLog(_)
            | Page::Bans(_)
            | Page::Webhooks(_)
            | Page::Soundboard(_)
            | Page::Applications(_)
            | Page::Insights(_) => None,
        }
    }

    /// Whether the draft may be saved: it has no problem, and no picture is
    /// being read.
    pub fn ready(&self) -> bool {
        !self.saving && self.reading.is_none() && self.problem().is_none()
    }
}

impl Application {
    /// The pages of a Discord server's settings this account may open, in
    /// the order the sidebar lists them.
    pub fn settings_sections(&self, server: &str) -> Vec<SettingsSection> {
        let mut sections = vec![];
        if !self.may(server, Permission::Settings) {
            return sections;
        }
        let manage = self.may(server, Permission::ManageServer);
        if manage {
            sections.push(SettingsSection::Profile);
            if self.guild_tags(server) {
                sections.push(SettingsSection::ServerTag);
            }
            sections.extend([
                SettingsSection::Engagement,
                SettingsSection::BoostPerks,
                SettingsSection::Template,
            ]);
        }
        // Discord's Expression.
        if self.may(server, Permission::ManageExpressions)
            || self.may(server, Permission::CreateExpressions)
        {
            sections.extend([
                SettingsSection::Emoji,
                SettingsSection::Stickers,
                SettingsSection::Soundboard,
            ]);
        }
        // Discord's People.
        if crate::application::mod_view::MODERATES
            .into_iter()
            .any(|bit| self.may(server, bit))
        {
            sections.push(SettingsSection::Members);
        }
        // Member Applications, which Discord's client shows beside Members
        // to those who may kick.
        if self.may(server, Permission::Kick) {
            sections.push(SettingsSection::Applications);
        }
        if self.may(server, Permission::ManageRoles) {
            sections.push(SettingsSection::Roles);
        }
        if manage {
            sections.push(SettingsSection::Invites);
            // Discord's Moderation.
            sections.extend([SettingsSection::Safety, SettingsSection::AutoMod]);
        }
        if self.may(server, Permission::ViewAuditLog) {
            sections.push(SettingsSection::AuditLog);
        }
        if self.may(server, Permission::Ban) || self.may(server, Permission::ViewAuditLog) {
            sections.push(SettingsSection::Bans);
        }
        // Discord's Apps: Official Messages, on a verified server, and
        // Integrations, its Webhooks.
        if manage && self.server_verified(server) {
            sections.push(SettingsSection::Official);
        }
        if self.may(server, Permission::ManageWebhooks) {
            sections.push(SettingsSection::Webhooks);
        }
        // Discord's Community: Enable Community, which takes
        // Administrator, or once it's on, its Overview, Onboarding and
        // Welcome Screen.
        let community = self.community_server(server);
        // Server Insights, read-only, for those who may view them.
        let insights = self.may(server, Permission::ViewInsights);
        if manage && (community || self.may(server, Permission::Administrator)) {
            sections.push(SettingsSection::Community);
        }
        if community && manage {
            sections.extend([SettingsSection::Onboarding, SettingsSection::WelcomeScreen]);
        }
        if insights {
            sections.push(SettingsSection::Insights);
        }
        sections
    }

    /// Opens a Discord server's settings, by its server id or one of its
    /// channels' room ids, at their first page.
    pub(super) fn open_server_settings(&mut self, place: String) -> Vec<Effect> {
        let guild = discord::parse_server(&place)
            .or_else(|| discord::parse_room(&place).map(|(guild, _)| guild));
        let Some(server) = guild.map(discord::server_id) else {
            return vec![];
        };
        if !self
            .menu_choices(&server)
            .contains(&MenuChoice::ServerSettings)
        {
            return vec![];
        }
        let Some(&section) = self.settings_sections(&server).first() else {
            return vec![];
        };
        self.state.server_settings = Some(ServerSettings {
            server: server.clone(),
            section,
            page: None,
            reading: None,
            saving: false,
            error: None,
            nudge: 0,
            refused: 0,
            ownership: None,
        });
        load(server, section)
    }

    /// Goes to another page, unless the draft has changes, which the bar
    /// asks to reset or save first.
    pub(super) fn server_settings_section(&mut self, section: SettingsSection) -> Vec<Effect> {
        let Some(server) = self
            .state
            .server_settings
            .as_ref()
            .map(|settings| settings.server.clone())
        else {
            return vec![];
        };
        if !self.settings_sections(&server).contains(&section) {
            return vec![];
        }
        let Some(settings) = self.state.server_settings.as_mut() else {
            return vec![];
        };
        if settings.section == section {
            return vec![];
        }
        if settings.changed() || settings.saving {
            settings.nudge = settings.nudge.wrapping_add(1);
            return vec![];
        }
        settings.section = section;
        settings.ownership = None;
        settings.page = None;
        settings.reading = None;
        settings.error = None;
        load(server, section)
    }

    /// Closes the settings, unless the draft has changes: those shake the
    /// bar, and past [`LEAVE_TRIES`] the settings close without them.
    pub(super) fn close_server_settings(&mut self) {
        let Some(settings) = self.state.server_settings.as_mut() else {
            return;
        };
        if (settings.changed() || settings.saving) && settings.refused < LEAVE_TRIES {
            settings.refused += 1;
            settings.nudge = settings.nudge.wrapping_add(1);
            return;
        }
        // Not while Discord deletes the server or gives it away.
        if let Some(Ownership::Delete(DeleteAsk { sending: true, .. }))
        | Some(Ownership::Transfer(TransferAsk { sending: true, .. })) = &settings.ownership
        {
            return;
        }
        self.state.server_settings = None;
    }

    pub(super) fn server_settings_loaded(
        &mut self,
        server: String,
        section: SettingsSection,
        result: Result<ServerSettingsPage, String>,
    ) -> Vec<Effect> {
        let waiting = |settings: &ServerSettings| {
            settings.server == server && settings.section == section && settings.loading()
        };
        if !self.state.server_settings.as_ref().is_some_and(waiting) {
            return vec![];
        }
        // Integrations lists the apps too, with Manage Server, which
        // Discord's Bots and Apps takes.
        let apps = section == SettingsSection::Webhooks
            && result.is_ok()
            && self.may(&server, Permission::ManageServer);
        // Audit Log's entries are put into words as they arrive, naming
        // the channels and roles the server has.
        let result = result.map(|page| match page {
            ServerSettingsPage::AuditLog(log) if section == SettingsSection::AuditLog => {
                let mut page = AuditLogPage::default();
                let known = Known {
                    app: self,
                    server: &server,
                };
                page.take(&AuditQuery::default(), log, &known);
                Some(Page::AuditLog(Box::new(page)))
            }
            page => Page::new(section, page),
        });
        let Some(settings) = self.state.server_settings.as_mut() else {
            return vec![];
        };
        match result {
            Ok(page) => settings.page = page,
            Err(error) => settings.error = Some(error),
        }
        #[cfg(feature = "discord")]
        self.follow_emojis();
        if !apps {
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::Webhooks {
                server,
                action: WebhooksAction::LoadApps,
            },
        ))]
    }

    /// Something done on Audit Log.
    pub(super) fn audit_log_input(&mut self, input: AuditInput) -> Vec<Effect> {
        let Some(settings) = self.state.server_settings.as_mut() else {
            return vec![];
        };
        let server = settings.server.clone();
        let Some(Page::AuditLog(page)) = settings.page.as_mut() else {
            return vec![];
        };
        let query = match input {
            AuditInput::User(user) => page.filter(user, page.action),
            AuditInput::Action(action) => page.filter(page.user.clone(), action),
            AuditInput::More => page.more(),
            AuditInput::Toggle(row) => {
                page.toggle(row);
                None
            }
        };
        query
            .map(|query| {
                Effect::Backend(Command::Discord(DiscordCommand::AuditLog { server, query }))
            })
            .into_iter()
            .collect()
    }

    /// The audit log page asked for, unless another was asked for since.
    pub(super) fn audit_log_loaded(
        &mut self,
        server: String,
        query: AuditQuery,
        result: Result<AuditLog, String>,
    ) {
        let asked = |settings: &ServerSettings| {
            settings.server == server
                && matches!(&settings.page, Some(Page::AuditLog(page))
                    if page.asking.as_ref() == Some(&query))
        };
        let Some(settings) = self.state.server_settings.as_mut().filter(|s| asked(s)) else {
            return;
        };
        // Taken out while it's put into words, which reads the server.
        let Some(Page::AuditLog(mut page)) = settings.page.take() else {
            return;
        };
        match result {
            Ok(log) => {
                let known = Known {
                    app: self,
                    server: &server,
                };
                page.take(&query, log, &known);
            }
            Err(_) => page.refused(),
        }
        if let Some(settings) = self.state.server_settings.as_mut() {
            settings.page = Some(Page::AuditLog(page));
        }
    }

    /// Changes a text of the page's draft.
    pub(super) fn write_server_setting(&mut self, field: SettingsText, text: String) {
        match (self.editable_page(), field) {
            (Some(Page::ServerTag(page)), SettingsText::Tag) => page.write(&text),
            (Some(Page::Official(page)), SettingsText::OfficialColor) => page.write(&text),
            (Some(Page::BoostPerks(page)), SettingsText::Vanity) => page.vanity = text,
            (Some(Page::Profile(page)), SettingsText::Name | SettingsText::Description) => {
                page.write(field, text);
            }
            _ => {}
        }
    }

    /// Flips a switch of the page's draft.
    pub(super) fn toggle_server_setting(&mut self, toggle: SettingsToggle) {
        match (self.editable_page(), toggle) {
            (Some(Page::Engagement(page)), SettingsToggle::SystemMessage(bit)) => page.toggle(bit),
            (Some(Page::BoostPerks(page)), SettingsToggle::ProgressBar) => {
                page.progress_bar = !page.progress_bar;
            }
            (Some(Page::ServerTag(page)), SettingsToggle::ServerTag) => page.toggle(),
            (Some(Page::Engagement(page)), SettingsToggle::Widget) => {
                if let Some(widget) = &mut page.widget {
                    widget.enabled = !widget.enabled;
                }
            }
            _ => {}
        }
    }

    /// Takes a choice from one of the page's lists; Safety Setup's goes
    /// to Discord at once.
    pub(super) fn choose_server_setting(&mut self, choice: SettingsChoice) -> Vec<Effect> {
        if let SettingsChoice::Safety(choice) = choice {
            return self.choose_safety(choice);
        }
        if let (Some(Page::Official(page)), SettingsChoice::OfficialColor(color)) =
            (self.editable_page(), &choice)
        {
            page.choose(*color);
            return vec![];
        }
        if let Some(Page::ServerTag(page)) = self.editable_page() {
            match choice {
                SettingsChoice::TagBadge(badge) => page.choose_badge(badge),
                SettingsChoice::TagColors(palette) => page.choose_colors(palette),
                _ => {}
            }
            return vec![];
        }
        let Some(Page::Engagement(page)) = self.editable_page() else {
            return vec![];
        };
        match choice {
            SettingsChoice::SystemChannel(channel) => page.system_channel = channel,
            SettingsChoice::Notifications(level) if level <= 1 => {
                page.default_notifications = level;
            }
            SettingsChoice::AfkChannel(channel) => page.afk_channel = channel,
            SettingsChoice::WidgetChannel(channel) => {
                if let Some(widget) = &mut page.widget {
                    widget.channel = channel;
                }
            }
            // Discord greys the timeout out without a channel.
            SettingsChoice::AfkTimeout(seconds)
                if AFK_TIMEOUTS.contains(&seconds) && page.afk_channel.is_some() =>
            {
                page.afk_timeout = seconds;
            }
            _ => {}
        }
        vec![]
    }

    /// Who may change whether a server's moderators need two-factor
    /// authentication: its owner, with it on.
    pub fn mfa_rule(&self, server: &str) -> MfaRule {
        #[cfg(feature = "discord")]
        if let Some((known, _, me)) = self.discord_place(server)
            && known.owner_id.as_deref() == Some(me)
        {
            let on = self
                .discord
                .as_ref()
                .and_then(|snapshot| snapshot.account.as_ref())
                .is_some_and(|account| account.mfa_enabled);
            return if on {
                MfaRule::May
            } else {
                MfaRule::OwnerWithoutMfa
            };
        }
        let _ = server;
        MfaRule::NotOwner
    }

    /// Sends a choice on Safety Setup, which shows while Discord takes it.
    fn choose_safety(&mut self, choice: SafetyChoice) -> Vec<Effect> {
        let Some(server) = self
            .state
            .server_settings
            .as_ref()
            .map(|settings| settings.server.clone())
        else {
            return vec![];
        };
        let rule = self.mfa_rule(&server);
        let Some(settings) = self.state.server_settings.as_mut() else {
            return vec![];
        };
        let Some(Page::Safety(page)) = settings.page.as_mut().filter(|_| !settings.saving) else {
            return vec![];
        };
        let Some(change) = page.choose(&choice, rule) else {
            return vec![];
        };
        page.choosing = Some(choice);
        settings.saving = true;
        settings.error = None;
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::SaveServerSettings {
                server,
                change: Box::new(change),
            },
        ))]
    }

    /// Something done on Bans.
    pub(super) fn ban_input(&mut self, input: BanInput) -> Vec<Effect> {
        let Some(settings) = self.state.server_settings.as_ref() else {
            return vec![];
        };
        let server = settings.server.clone();
        let may_unban = self.may(&server, Permission::Ban);
        let Some(Page::Bans(page)) = self
            .state
            .server_settings
            .as_mut()
            .and_then(|settings| settings.page.as_mut())
        else {
            return vec![];
        };
        let action = match input {
            BanInput::Query(query) => {
                page.write(query);
                None
            }
            BanInput::Search => page.search().map(BansAction::Search),
            BanInput::Page(to) => page.go(to).map(BansAction::More),
            BanInput::Open(user) => {
                if page.bans.iter().any(|ban| ban.user.id == user) {
                    page.close();
                    page.open = Some(user);
                }
                None
            }
            BanInput::Close => {
                page.close();
                None
            }
            BanInput::Unban => {
                let user = page.open.clone().filter(|_| may_unban && !page.unbanning);
                if user.is_some() {
                    page.unbanning = true;
                    page.open_error = None;
                }
                user.map(BansAction::Unban)
            }
        };
        action
            .map(|action| {
                Effect::Backend(Command::Discord(DiscordCommand::Bans { server, action }))
            })
            .into_iter()
            .collect()
    }

    /// Something done on AutoMod.
    pub(super) fn automod_input(&mut self, input: AutomodInput) -> Vec<Effect> {
        let Some(settings) = self.state.server_settings.as_mut() else {
            return vec![];
        };
        let server = settings.server.clone();
        let Some(Page::AutoMod(page)) = settings.page.as_mut() else {
            return vec![];
        };
        page.input(input)
            .map(|ask| Effect::Backend(Command::Discord(DiscordCommand::Automod { server, ask })))
            .into_iter()
            .collect()
    }

    /// What Discord did with what AutoMod asked, for the open AutoMod.
    pub(super) fn automod_done(
        &mut self,
        server: String,
        did: AutomodDid,
        result: Result<Option<Box<AutomodRule>>, String>,
    ) {
        let page = self
            .state
            .server_settings
            .as_mut()
            .filter(|settings| settings.server == server)
            .and_then(|settings| settings.page.as_mut());
        if let Some(Page::AutoMod(page)) = page {
            page.done(did, result);
        }
    }

    /// The open Bans, if it's this server's.
    fn bans_page(&mut self, server: &str) -> Option<&mut BansPage> {
        let settings = self
            .state
            .server_settings
            .as_mut()
            .filter(|settings| settings.server == server)?;
        match settings.page.as_mut()? {
            Page::Bans(page) => Some(page),
            _ => None,
        }
    }

    pub(super) fn bans_loaded(
        &mut self,
        server: String,
        searched: bool,
        result: Result<Vec<Ban>, String>,
    ) -> Vec<Effect> {
        let Some(page) = self.bans_page(&server) else {
            return vec![];
        };
        let next = match result {
            Ok(bans) => page.take(bans, searched),
            Err(error) => {
                let next = page.fetched();
                if let Some(settings) = self.state.server_settings.as_mut() {
                    settings.error = Some(error);
                }
                next
            }
        };
        next.map(|query| {
            Effect::Backend(Command::Discord(DiscordCommand::Bans {
                server,
                action: BansAction::Search(query),
            }))
        })
        .into_iter()
        .collect()
    }

    pub(super) fn unbanned(&mut self, server: String, user: String, result: Result<(), String>) {
        let Some(page) = self.bans_page(&server) else {
            return;
        };
        match result {
            Ok(()) => {
                let ban = page.bans.iter().find(|ban| ban.user.id == user).cloned();
                if let Some(ban) = ban {
                    page.follow(ban, false);
                }
            }
            Err(error) if page.open.as_ref() == Some(&user) => {
                page.unbanning = false;
                page.open_error = Some(error);
            }
            Err(_) => {}
        }
    }

    /// A ban made or lifted, for an open Bans.
    pub(super) fn server_ban(&mut self, server: String, ban: Ban, banned: bool) {
        if let Some(page) = self.bans_page(&server) {
            page.follow(ban, banned);
        }
    }

    /// Someone left a server, as GUILD_MEMBER_REMOVE says: its open Members
    /// and the people found by name for mentions leave them out at once.
    pub(super) fn member_left(&mut self, server: &str, user: &str) {
        if let Some(settings) = self
            .state
            .server_settings
            .as_mut()
            .filter(|settings| settings.server == server)
            && let Some(Page::Members(page)) = settings.page.as_mut()
        {
            page.forget(user);
        }
        let in_server = self.state.selected.as_deref().is_some_and(|room| {
            crate::discord::parse_room(room)
                .is_some_and(|(guild, _)| crate::discord::server_id(guild) == server)
        });
        if in_server {
            self.state.found_members.retain(|member| member.id != user);
        }
    }

    /// What this account may do on the open settings' Roles.
    fn settings_rules(&self) -> RoleRules {
        self.state
            .server_settings
            .as_ref()
            .map(|settings| self.role_rules(&settings.server))
            .unwrap_or_default()
    }

    /// The open page, unless Discord is taking its changes.
    fn editable_page(&mut self) -> Option<&mut Page> {
        self.state
            .server_settings
            .as_mut()
            .filter(|settings| !settings.saving)?
            .page
            .as_mut()
    }

    /// Reads a picture chosen for the server: its icon on Server Profile,
    /// its banner or invite background on Boost Perks, once its level
    /// unlocks it.
    pub(super) fn pick_server_picture(
        &mut self,
        kind: ServerPicture,
        path: PathBuf,
    ) -> Vec<Effect> {
        let rules = self.settings_rules();
        let creates = self.state.server_settings.as_ref().is_some_and(|settings| {
            self.may(&settings.server, Permission::CreateExpressions)
                || self.may(&settings.server, Permission::ManageExpressions)
        });
        let Some(settings) = self
            .state
            .server_settings
            .as_mut()
            .filter(|settings| !settings.saving)
        else {
            return vec![];
        };
        let fits = match (&settings.page, kind) {
            (Some(Page::Profile(_)), ServerPicture::Icon) => true,
            (Some(Page::BoostPerks(page)), ServerPicture::Banner | ServerPicture::Splash) => {
                page.unlocked(kind)
            }
            (Some(Page::Roles(page)), ServerPicture::RoleIcon) => page.icon_editable(&rules),
            (Some(Page::Emoji(page)), ServerPicture::Emoji) => {
                creates && page.upload.is_none() && (page.free(false) > 0 || page.free(true) > 0)
            }
            (Some(Page::Stickers(page)), ServerPicture::Sticker) => page
                .draft
                .as_ref()
                .is_some_and(|draft| draft.editing.is_none() && !draft.saving),
            _ => false,
        };
        if !fits {
            return vec![];
        }
        settings.reading = Some((kind, path.clone()));
        settings.error = None;
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::ServerPicture { kind, path },
        ))]
    }

    pub(super) fn server_picture_read(
        &mut self,
        kind: ServerPicture,
        path: PathBuf,
        result: Result<PickedPicture, String>,
    ) {
        let Some(server) = self
            .state
            .server_settings
            .as_ref()
            .map(|settings| settings.server.clone())
        else {
            return;
        };
        // An animated icon takes level 1, as Discord's ANIMATED_ICON.
        let animated_icon = self.premium_tier(&server) >= 1;
        let Some(settings) = self
            .state
            .server_settings
            .as_mut()
            .filter(|settings| settings.reading.as_ref() == Some(&(kind, path.clone())))
        else {
            return;
        };
        settings.reading = None;
        let picked = match result {
            Ok(picked) => picked,
            Err(error) => {
                match &mut settings.page {
                    Some(Page::Stickers(page)) if page.draft.is_some() => {
                        if let Some(draft) = &mut page.draft {
                            draft.error = Some(error);
                        }
                    }
                    _ => settings.error = Some(error),
                }
                return;
            }
        };
        let gif = picked.mime == "image/gif";
        settings.error = match (&mut settings.page, kind) {
            (Some(Page::Profile(_)), ServerPicture::Icon) if gif && !animated_icon => {
                Some("An animated icon unlocks at boost level 1.".to_owned())
            }
            (Some(Page::Profile(page)), ServerPicture::Icon) => {
                page.icon = PictureEdit::New(picked);
                None
            }
            (Some(Page::BoostPerks(page)), ServerPicture::Banner | ServerPicture::Splash)
                if gif && !page.animated(kind) =>
            {
                Some(
                    match kind {
                        ServerPicture::Banner => "An animated banner unlocks at boost level 3.",
                        _ => "An invite background can't be animated.",
                    }
                    .to_owned(),
                )
            }
            (Some(Page::BoostPerks(page)), ServerPicture::Banner | ServerPicture::Splash) => {
                if let Some(edit) = page.edit(kind) {
                    *edit = PictureEdit::New(picked);
                }
                None
            }
            (Some(Page::Roles(_)), ServerPicture::RoleIcon) if gif => {
                Some("A role icon can't be animated.".to_owned())
            }
            (Some(Page::Roles(_)), ServerPicture::RoleIcon)
                if picked.data.len() > ROLE_ICON_LIMIT =>
            {
                Some("Role icons must be under 256 KB.".to_owned())
            }
            (Some(Page::Roles(page)), ServerPicture::RoleIcon) => {
                if let Some(draft) = &mut page.open {
                    draft.icon = PictureEdit::New(picked);
                    draft.emoji = None;
                }
                None
            }
            // The dialog opens with the picture, named after its file.
            (Some(Page::Emoji(page)), ServerPicture::Emoji) => {
                let stem = path.file_stem().unwrap_or_default().to_string_lossy();
                page.upload = Some(EmojiUpload {
                    name: emoji_name(&stem),
                    picture: Some(picked),
                    ..EmojiUpload::default()
                });
                None
            }
            (Some(Page::Stickers(page)), ServerPicture::Sticker) => {
                if let Some(draft) = &mut page.draft {
                    draft.file = Some(picked);
                    draft.file_name = path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    draft.error = None;
                }
                None
            }
            _ => None,
        };
    }

    /// Removes the server's icon, banner or invite background, as the
    /// pages' Remove buttons do.
    pub(super) fn remove_server_picture(&mut self, kind: ServerPicture) {
        let rules = self.settings_rules();
        let Some(settings) = self
            .state
            .server_settings
            .as_mut()
            .filter(|settings| !settings.saving)
        else {
            return;
        };
        if settings
            .reading
            .as_ref()
            .is_some_and(|(reading, _)| *reading == kind)
        {
            settings.reading = None;
        }
        let (edit, kept) = match (&mut settings.page, kind) {
            (Some(Page::Profile(page)), ServerPicture::Icon) => {
                (&mut page.icon, page.original.icon.is_some())
            }
            (Some(Page::BoostPerks(page)), ServerPicture::Banner) => {
                (&mut page.banner, page.original.banner.is_some())
            }
            (Some(Page::BoostPerks(page)), ServerPicture::Splash) => {
                (&mut page.splash, page.original.splash.is_some())
            }
            (Some(Page::Roles(page)), ServerPicture::RoleIcon) => {
                let kept = page
                    .open_role()
                    .is_some_and(|role| role.icon.is_some() || role.unicode_emoji.is_some());
                if !page.icon_editable(&rules) {
                    return;
                }
                let Some(draft) = &mut page.open else {
                    return;
                };
                draft.emoji = None;
                (&mut draft.icon, kept)
            }
            _ => return,
        };
        *edit = if kept {
            PictureEdit::Reset
        } else {
            PictureEdit::Keep
        };
    }

    /// Puts back what Discord has, as the bar's Reset does.
    pub(super) fn undo_server_settings(&mut self) {
        let Some(settings) = self
            .state
            .server_settings
            .as_mut()
            .filter(|settings| !settings.saving)
        else {
            return;
        };
        settings.error = None;
        settings.reading = None;
        settings.refused = 0;
        match &mut settings.page {
            Some(Page::Profile(page)) => page.undo(),
            Some(Page::ServerTag(page)) => *page = TagPage::new(page.original.clone()),
            Some(Page::Official(page)) => *page = OfficialPage::new(page.original),
            Some(Page::Engagement(page)) => *page = EngagementPage::new(page.original.clone()),
            Some(Page::BoostPerks(page)) => *page = BoostPage::new(page.original.clone()),
            Some(Page::Roles(page)) => page.undo(),
            Some(Page::Community(page)) => **page = CommunityPage::new(page.original.clone()),
            Some(Page::WelcomeScreen(page)) => **page = WelcomePage::new(page.original.clone()),
            Some(Page::Onboarding(page)) => **page = OnboardingPage::new(page.original.clone()),
            Some(
                Page::Emoji(_)
                | Page::Stickers(_)
                | Page::Members(_)
                | Page::Invites(_)
                | Page::Safety(_)
                | Page::AutoMod(_)
                | Page::AuditLog(_)
                | Page::Bans(_)
                | Page::Webhooks(_)
                | Page::Soundboard(_)
                | Page::Applications(_)
                | Page::Template(_)
                | Page::Insights(_),
            )
            | None => {}
        }
    }

    /// Sends what changed, as the bar's Save Changes does.
    pub(super) fn save_server_settings(&mut self) -> Vec<Effect> {
        let Some(settings) = self
            .state
            .server_settings
            .as_mut()
            .filter(|settings| settings.ready())
        else {
            return vec![];
        };
        let Some(change) = settings.change() else {
            return vec![];
        };
        settings.saving = true;
        settings.error = None;
        settings.refused = 0;
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::SaveServerSettings {
                server: settings.server.clone(),
                change: Box::new(change),
            },
        ))]
    }

    /// Discord took the changes, giving the page as it now stands, or
    /// refused them; the draft stays to try again.
    pub(super) fn server_settings_saved(
        &mut self,
        server: String,
        result: Result<ServerSettingsPage, String>,
    ) {
        let Some(settings) = self
            .state
            .server_settings
            .as_mut()
            .filter(|settings| settings.saving && settings.server == server)
        else {
            return;
        };
        settings.saving = false;
        match result {
            Ok(page) => {
                let new = Page::new(settings.section, page);
                settings.page = match (new, settings.page.take()) {
                    (Some(Page::Roles(new)), Some(Page::Roles(was))) => {
                        Some(Page::Roles(Box::new((*new).carry(*was))))
                    }
                    (Some(Page::Onboarding(new)), Some(Page::Onboarding(was))) => {
                        Some(Page::Onboarding(Box::new((*new).carry(&was))))
                    }
                    (Some(Page::ServerTag(new)), Some(Page::ServerTag(was))) => {
                        Some(Page::ServerTag(new.carry(&was)))
                    }
                    // Saving the rest leaves out the link's uses.
                    (Some(Page::BoostPerks(mut new)), Some(Page::BoostPerks(was))) => {
                        new.follow_uses(&was.original);
                        Some(Page::BoostPerks(new))
                    }
                    (new, _) => new,
                };
            }
            Err(error) => {
                if let Some(Page::Safety(page)) = &mut settings.page {
                    page.choosing = None;
                }
                settings.error = Some(error);
            }
        }
    }

    /// A server's settings changed elsewhere, or by this account's save:
    /// the open page takes what its draft didn't change.
    pub(super) fn server_settings_changed(&mut self, server: String, changed: GuildSettings) {
        let Some(settings) = self
            .state
            .server_settings
            .as_mut()
            .filter(|settings| settings.server == server && !settings.saving)
        else {
            return;
        };
        match &mut settings.page {
            Some(Page::Engagement(page)) => page.follow(changed),
            Some(Page::BoostPerks(page)) => page.follow(changed),
            Some(Page::Safety(page)) => page.settings = changed,
            Some(Page::Invites(page)) => page.settings = changed,
            Some(Page::Community(page)) => page.follow(changed),
            Some(Page::ServerTag(page)) => page.follow(&changed.features),
            Some(Page::Official(page)) => page.follow(changed.official_color),
            Some(
                Page::Profile(_)
                | Page::Emoji(_)
                | Page::Stickers(_)
                | Page::Members(_)
                | Page::Roles(_)
                | Page::AutoMod(_)
                | Page::AuditLog(_)
                | Page::Bans(_)
                | Page::Webhooks(_)
                | Page::Soundboard(_)
                | Page::Applications(_)
                | Page::WelcomeScreen(_)
                | Page::Onboarding(_)
                | Page::Template(_)
                | Page::Insights(_),
            )
            | None => {}
        }
    }

    /// Keeps the open settings to what this account may still change, as
    /// a new snapshot says: they close once it may change nothing, or the
    /// server is gone, and the page follows a name or icon changed
    /// elsewhere that the draft didn't.
    #[cfg(feature = "discord")]
    pub(super) fn follow_server_settings(&mut self) -> Vec<Effect> {
        let Some(server) = self
            .state
            .server_settings
            .as_ref()
            .map(|settings| settings.server.clone())
        else {
            return vec![];
        };
        let sections = self.settings_sections(&server);
        let known = self.state.servers.iter().find(|known| known.id == server);
        let (name, icon) = match known {
            Some(known) => (known.name.clone(), known.icon.clone()),
            None => (String::new(), None),
        };
        // As Discord has them, whatever Local Edits shows here: they seed
        // what the Server Profile page sends back.
        let (name, icon) = match self.discord_place(&server) {
            Some((listed, _, _)) if listed.server.real.is_some() => {
                let real = listed.server.real();
                (real.name.clone(), real.icon.clone())
            }
            _ => (name, icon),
        };
        let Some(settings) = self.state.server_settings.as_mut() else {
            return vec![];
        };
        if known.is_none() || !sections.contains(&settings.section) {
            self.state.server_settings = None;
            return vec![];
        }
        if let Some(Page::Profile(page)) = &mut settings.page {
            page.follow(name, icon);
        }
        self.follow_emojis()
    }

    /// The text channels a server's system messages may go to, or its
    /// voice channels for the inactive channel: each Discord id and name,
    /// in the sidebar's order.
    pub fn settings_channels(&self, server: &str, voice: bool) -> Vec<(String, String)> {
        self.listed_channels(server, voice, false)
    }

    /// Every text channel of a server, announcement and forum channels
    /// too, which the Welcome Screen, Onboarding and AutoMod's exemptions
    /// take as Discord's do: each Discord id and name, in the sidebar's
    /// order.
    pub fn settings_text_channels(&self, server: &str) -> Vec<(String, String)> {
        self.listed_channels(server, false, true)
    }

    fn listed_channels(&self, server: &str, voice: bool, any_text: bool) -> Vec<(String, String)> {
        #[cfg(feature = "discord")]
        if let Some((known, _, _)) = self.discord_place(server) {
            let channels = if voice {
                &known.voice_channels
            } else {
                &known.text_channels
            };
            let mut found: Vec<_> = channels
                .iter()
                .filter(|channel| {
                    voice || any_text || (channel.forum.is_none() && !channel.announcement)
                })
                .collect();
            found.sort_by_key(|channel| (channel.position, channel.id.clone()));
            return found
                .into_iter()
                .map(|channel| (channel.id.clone(), channel.name.clone()))
                .collect();
        }
        let _ = (server, voice, any_text);
        vec![]
    }
}

impl Page {
    fn new(section: SettingsSection, page: ServerSettingsPage) -> Option<Self> {
        Some(match (section, page) {
            (SettingsSection::Profile, ServerSettingsPage::Profile(profile)) => {
                Self::Profile(ProfilePage::new(profile))
            }
            (SettingsSection::Official, ServerSettingsPage::Guild(settings)) => {
                Self::Official(OfficialPage::new(settings.official_color))
            }
            (SettingsSection::Insights, ServerSettingsPage::Insights(read)) => {
                Self::Insights(Box::new(InsightsPage::new(*read)))
            }
            (SettingsSection::ServerTag, ServerSettingsPage::Tag(tag)) => {
                Self::ServerTag(TagPage::new(tag))
            }
            (SettingsSection::Engagement, ServerSettingsPage::Guild(settings)) => {
                Self::Engagement(EngagementPage::new(settings))
            }
            (SettingsSection::BoostPerks, ServerSettingsPage::Guild(settings)) => {
                Self::BoostPerks(BoostPage::new(settings))
            }
            (SettingsSection::Emoji, ServerSettingsPage::Emoji { emojis, settings }) => {
                Self::Emoji(Box::new(EmojiPage::new(emojis, settings)))
            }
            (SettingsSection::Stickers, ServerSettingsPage::Stickers { stickers, settings }) => {
                Self::Stickers(Box::new(StickersPage::new(stickers, settings)))
            }
            (SettingsSection::Roles, ServerSettingsPage::Roles(roles)) => {
                Self::Roles(Box::new(RolesPage::new(roles)))
            }
            (SettingsSection::Safety, ServerSettingsPage::Guild(settings)) => {
                Self::Safety(SafetyPage::new(settings))
            }
            (SettingsSection::Members, ServerSettingsPage::Members { members, total }) => {
                Self::Members(Box::new(MembersPage::new(members, total)))
            }
            (SettingsSection::Invites, ServerSettingsPage::Invites { invites, settings }) => {
                Self::Invites(Box::new(InvitesPage::new(invites, settings)))
            }
            (SettingsSection::Webhooks, ServerSettingsPage::Webhooks(hooks)) => {
                Self::Webhooks(Box::new(WebhooksPage::new(hooks)))
            }
            (SettingsSection::Soundboard, ServerSettingsPage::Soundboard(sounds)) => {
                Self::Soundboard(Box::new(SoundsPage::new(sounds)))
            }
            (
                SettingsSection::Applications,
                ServerSettingsPage::Applications { requests, total },
            ) => Self::Applications(Box::new(ApplicationsPage::new(requests, total))),
            (SettingsSection::Bans, ServerSettingsPage::Bans(bans)) => {
                Self::Bans(Box::new(BansPage::new(bans)))
            }
            (SettingsSection::AutoMod, ServerSettingsPage::AutoMod(rules)) => {
                Self::AutoMod(Box::new(AutomodPage::new(rules)))
            }
            (SettingsSection::Community, ServerSettingsPage::Guild(settings)) => {
                Self::Community(Box::new(CommunityPage::new(settings)))
            }
            (SettingsSection::WelcomeScreen, ServerSettingsPage::WelcomeScreen(screen)) => {
                Self::WelcomeScreen(Box::new(WelcomePage::new(screen)))
            }
            (SettingsSection::Onboarding, ServerSettingsPage::Onboarding(setup)) => {
                Self::Onboarding(Box::new(OnboardingPage::new(setup)))
            }
            (SettingsSection::Template, ServerSettingsPage::Templates(templates)) => {
                Self::Template(Box::new(TemplatePage::new(templates)))
            }
            _ => return None,
        })
    }
}

impl Application {
    /// Whether a Discord server is a Community one, as its snapshot says.
    pub fn community_server(&self, server: &str) -> bool {
        #[cfg(feature = "discord")]
        if let Some((known, _, _)) = self.discord_place(server) {
            return known.server.community;
        }
        let _ = server;
        false
    }

    /// Whether a Discord server's boosts unlock a Server Tag, as its
    /// snapshot says.
    pub fn guild_tags(&self, server: &str) -> bool {
        #[cfg(feature = "discord")]
        if let Some((known, _, _)) = self.discord_place(server) {
            return known.server.guild_tags;
        }
        let _ = server;
        false
    }

    /// Whether a Discord server is Verified or Partnered, as its snapshot
    /// says, which Official Messages are for.
    pub fn server_verified(&self, server: &str) -> bool {
        #[cfg(feature = "discord")]
        if let Some((known, _, _)) = self.discord_place(server) {
            return known.server.verified;
        }
        let _ = server;
        false
    }

    /// The colour official messages show in on the server a room is in:
    /// its own, or Discord's default; none outside Discord's servers.
    pub fn official_color(&self, room: &str) -> Option<u32> {
        #[cfg(feature = "discord")]
        if let Some((known, _, _)) = self.discord_place(room) {
            return Some(
                known
                    .server
                    .official_color
                    .unwrap_or(OFFICIAL_DEFAULT_COLOR),
            );
        }
        let _ = room;
        None
    }

    /// Whether a Discord server has a Server Guide on, as its snapshot says.
    pub fn server_guide(&self, server: &str) -> bool {
        #[cfg(feature = "discord")]
        if let Some((known, _, _)) = self.discord_place(server) {
            return known.server.server_guide;
        }
        let _ = server;
        false
    }

    /// Something done on a Community page or Server Template: the draft
    /// changes, or what acts at once goes to Discord, waiting as a save
    /// does.
    pub(super) fn community_input(&mut self, input: CommunityInput) -> Vec<Effect> {
        let Some(settings) = self
            .state
            .server_settings
            .as_mut()
            .filter(|settings| !settings.saving)
        else {
            return vec![];
        };
        let change = match settings.page.as_mut() {
            Some(Page::Community(page)) => page.input(input),
            Some(Page::WelcomeScreen(page)) => {
                page.input(input);
                None
            }
            Some(Page::Onboarding(page)) => {
                page.input(input, crate::clock::now_ms());
                None
            }
            Some(Page::Template(page)) => page.input(input).map(ServerSettingsChange::Template),
            _ => None,
        };
        let Some(change) = change else {
            return vec![];
        };
        settings.saving = true;
        settings.error = None;
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::SaveServerSettings {
                server: settings.server.clone(),
                change: Box::new(change),
            },
        ))]
    }
}

/// Asks Discord for a page.
fn load(server: String, section: SettingsSection) -> Vec<Effect> {
    vec![Effect::Backend(Command::Discord(
        DiscordCommand::ServerSettings { server, section },
    ))]
}
