//! A Discord server's settings: on the settings frame (`sheet.rs`), the
//! pages this account may change down the left under Discord's groups,
//! headed by the server's name, with Delete Server last for its owner; the
//! open page on the right, and Discord's bar over its foot once its draft
//! differs from what Discord has. Leaving the page or the settings with
//! changes shakes the bar instead.
//!
//! What each page holds, and what this account may do there, is the core's
//! (`ServerSettings`, opened by `Action::OpenServerSettings`); the screen
//! keeps only what's its own while it's open ([`Screen`]: an open
//! dropdown, a multi-line text, the bar's shake) and lets go of it, and of
//! the pages' pictures, when the settings close. Each page's view and
//! controls are in its module.

mod applications;
mod automod;
mod command_permissions;
mod community;
mod expressions;
mod insights;
mod moderation;
mod official;
mod ownership;
pub(crate) mod people;
mod profile;
pub(crate) mod roles;
mod selection;
mod server_tag;
mod soundboard;
pub(crate) mod webhooks;

use std::path::PathBuf;

use backcord_core::{
    application::{
        Action, AppState, ApplicationInput, AuditInput, AutomodInput, BanInput, CommandInput,
        CommunityInput, EmojiInput, IntegrationsTab, InviteInput, MemberInput, OwnershipInput,
        RoleInput, ServerSettings, SettingsChoice, SettingsPage, SettingsText, SettingsToggle,
        SoundInput, StickerInput, WebhookInput,
    },
    chat::{ServerPicture, SettingsSection},
};
use iced::{
    Element, Length, Task,
    widget::{column, operation},
};

use crate::{
    app::Message,
    ctx::{Ctx, Cx, Focus, Request},
    field::{self, Draft},
    form,
    pictures::Icon,
    sheet::{Nav, sheet},
    slot::{Closes, Slot, Why},
};

/// The description's field on Server Profile.
const DESCRIPTION: &str = "server-description";

/// Which dropdown is open, at most one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drop {
    SystemChannel,
    AfkChannel,
    AfkTimeout,
    AuditUser,
    AuditAction,
    MembersSort,
    MembersPage,
    MembersJoined,
    MembersAge,
    MembersJoin,
    MembersRoles,
    MembersSignals,
    BulkTime,
    BulkHistory,
    PruneDays,
    WebhookChannel,
    AlertsChannel,
    PauseHours,
    AutomodAlert,
    AutomodTimeout,
    /// The roles, or the channels, an AutoMod rule leaves alone.
    AutomodRoles,
    AutomodChannels,
    /// Engagement's Server Widget's invite channel.
    ServerWidgetChannel,
    CommunityRules,
    CommunityUpdates,
    CommunityLocale,
    EnableRules,
    EnableUpdates,
    WelcomeAdd,
    DefaultChannels,
    /// The channels, or the roles, an onboarding answer gives, by its place.
    OptionChannels(usize),
    OptionRoles(usize),
    /// Server Tag's badge.
    TagBadge,
}

/// The settings' own state while they're open.
#[derive(Default)]
pub struct Screen {
    /// The server whose settings these are.
    server: String,
    open: Option<Drop>,
    shake: form::Shake,
    /// Server Profile's description, which the field edits in place.
    description: Draft,
    /// Roles' own: the custom colour and the emoji being typed, a role's
    /// More menu, the row being dragged.
    roles: roles::Local,
    /// Members' row whose menu is open.
    people: people::Local,
    /// Emoji's own: a name being written, the list's viewport.
    expressions: expressions::Local,
    /// AutoMod's form's lists, as they're typed.
    automod: automod::Local,
    /// The open dialog's field that took the keys when it showed.
    focused: Option<&'static str>,
}

/// What's done in the settings.
#[derive(Clone, Debug)]
pub enum Event {
    Section(SettingsSection),
    /// Delete Server, from the column.
    DeleteServer,
    Close,
    Write(SettingsText, String),
    Description(field::Event),
    Toggle(SettingsToggle),
    Choose(SettingsChoice),
    Drop(Drop),
    /// A picture's button: the file dialog, then what was chosen.
    Pick(ServerPicture),
    Picked(ServerPicture, PathBuf),
    Remove(ServerPicture),
    Undo,
    Save,
    /// The bar's shake steps and its red ending.
    Shake(form::ShakeStep),
    Role(RoleInput),
    RoleLocal(roles::Event),
    Member(MemberInput),
    MemberLocal(people::Event),
    Invite(InviteInput),
    Webhook(WebhookInput),
    /// Copy Webhook URL.
    CopyWebhook(String),
    Sound(SoundInput),
    Application(ApplicationInput),
    /// A Server Insights tab, or reading it again.
    Insights(backcord_core::application::InsightsInput),
    /// Upload a Sound's Browse: the system's dialog for a sound file.
    PickSound,
    Ban(BanInput),
    Automod(AutomodInput),
    /// One of AutoMod's form's lists.
    AutomodArea(automod::Area, field::Event),
    Audit(AuditInput),
    Emoji(EmojiInput),
    Sticker(StickerInput),
    ExpressionLocal(expressions::Event),
    Ownership(OwnershipInput),
    /// Something done on a Community page or Server Template.
    Community(CommunityInput),
    /// Server Template's Copy.
    CopyLink(String),
    /// Bans' Copy List: the bans loaded, written out only on the click.
    CopyBans,
}

fn message(event: Event) -> Message {
    Message::ServerSettings(event)
}

impl Screen {
    /// The settings open on `server`.
    fn open(server: String, _cx: &mut Cx<'_>) -> Self {
        Self {
            server,
            ..Self::default()
        }
    }

    /// Takes in the core's settings: the description's field follows the
    /// core, a dialog's field takes the keys as it shows, and the bar
    /// shakes when leaving was refused.
    fn sync(&mut self, core: &ServerSettings) -> Task<Message> {
        // The description's field follows the core, as after Reset.
        if let Some(SettingsPage::Profile(page)) = &core.page
            && self.description.text() != page.description
        {
            self.description.reset(&page.description);
        }
        // A dialog's field takes the keys when it shows: Upload Emoji's
        // name, the server's name to delete it, the emailed code.
        let field = core
            .ownership
            .as_ref()
            .and_then(ownership::dialog_field)
            .or(match &core.page {
                Some(SettingsPage::Emoji(page)) => expressions::dialog_field(page),
                _ => None,
            });
        // AutoMod's lists follow its form, as it opens on a rule.
        self.automod.sync(match &core.page {
            Some(SettingsPage::AutoMod(page)) => page.form.as_deref(),
            _ => None,
        });
        let mut tasks = vec![];
        if self.focused != field {
            self.focused = field;
            tasks.extend(field.map(|id| operation::focus(iced::widget::Id::new(id))));
        }
        tasks.push(
            self.shake
                .start(core.nudge, |step| message(Event::Shake(step))),
        );
        Task::batch(tasks)
    }

    /// The pictures the open page shows, its lists' in view of a window
    /// `height` tall.
    pub fn pictures(&self, state: &AppState, height: f32) -> Vec<String> {
        let Some(core) = state.server_settings.as_ref() else {
            return Vec::new();
        };
        let mut urls = Vec::new();
        match &core.page {
            Some(SettingsPage::Profile(page)) => {
                urls.extend(page.icon().0.map(str::to_owned));
            }
            Some(SettingsPage::ServerTag(page)) => {
                urls.extend(page.original.badge_url.clone());
            }
            Some(SettingsPage::BoostPerks(page)) => {
                for kind in [ServerPicture::Banner, ServerPicture::Splash] {
                    urls.extend(page.picture(kind).0.map(str::to_owned));
                }
            }
            Some(SettingsPage::Roles(page)) => urls.extend(roles::pictures(page)),
            Some(SettingsPage::Members(page)) => {
                urls.extend(people::member_pictures(page, &self.people, height));
            }
            Some(SettingsPage::Invites(page)) => urls.extend(people::invite_pictures(page)),
            Some(SettingsPage::Bans(page)) => urls.extend(moderation::ban_pictures(page)),
            Some(SettingsPage::AuditLog(page)) => urls.extend(moderation::audit_pictures(page)),
            Some(SettingsPage::Emoji(page)) => {
                urls.extend(expressions::emoji_pictures(page, &self.expressions, height));
            }
            Some(SettingsPage::Stickers(page)) => urls.extend(expressions::sticker_pictures(page)),
            // Bots and Apps' icons.
            Some(SettingsPage::Webhooks(page)) if page.tab == IntegrationsTab::Apps => {
                urls.extend(
                    page.apps
                        .iter()
                        .flatten()
                        .filter_map(|app| app.icon.clone()),
                );
            }
            _ => {}
        }
        if let Some(ownership) = &core.ownership {
            urls.extend(ownership::pictures(state, ownership));
        }
        urls
    }

    pub fn update(&mut self, event: Event, cx: &mut Cx<'_>) -> Task<Message> {
        self.rename_written(&event, cx);
        let action = match event {
            Event::Section(section) => {
                self.open = None;
                let shown = |cx: &Cx<'_>| {
                    cx.state()
                        .server_settings
                        .as_ref()
                        .map(|settings| settings.section)
                };
                let before = shown(cx);
                cx.dispatch(Action::ServerSettingsSection(section));
                if shown(cx) != before {
                    self.people.leave();
                    // Emoji's list starts at its top again too: with the
                    // offset kept, only the rows further down were built.
                    self.expressions = expressions::Local::default();
                }
                return operation::snap_to(
                    iced::widget::Id::new(crate::sheet::PAGE),
                    iced::widget::scrollable::RelativeOffset::START,
                );
            }
            Event::DeleteServer => Action::Ownership(OwnershipInput::Delete),
            Event::Close => Action::CloseServerSettings,
            Event::Write(field, text) => Action::WriteServerSetting { field, text },
            Event::Description(event) => match event {
                field::Event::Edited(text, _) => Action::WriteServerSetting {
                    field: SettingsText::Description,
                    text,
                },
                _ => return Task::none(),
            },
            Event::Toggle(toggle) => Action::ToggleServerSetting(toggle),
            Event::Choose(choice) => {
                self.open = None;
                Action::ChooseServerSetting(choice)
            }
            Event::Drop(drop) => {
                self.open = (self.open != Some(drop)).then_some(drop);
                return Task::none();
            }
            Event::Pick(kind) => return pick(kind),
            Event::Picked(kind, path) => Action::PickServerPicture { kind, path },
            Event::Remove(kind) => Action::RemoveServerPicture(kind),
            Event::Undo => {
                self.roles.forget_hex();
                Action::UndoServerSettings
            }
            Event::Save => Action::SaveServerSettings,
            Event::Shake(step) => {
                return self.shake.step(step, |step| message(Event::Shake(step)));
            }
            Event::Role(input) => {
                // Add members' search takes the keys as it opens.
                let focus = matches!(input, RoleInput::AddMembers);
                // A colour set another way leaves the typed hex behind.
                if matches!(
                    input,
                    RoleInput::Color(_)
                        | RoleInput::SecondaryColor(_)
                        | RoleInput::Style(_)
                        | RoleInput::Open(_)
                ) {
                    self.roles.forget_hex();
                }
                // A choice from a row's More menu is the end of it.
                self.roles.close_menu();
                cx.dispatch(Action::Roles(input));
                return if focus {
                    roles::focus_candidates()
                } else {
                    Task::none()
                };
            }
            Event::RoleLocal(event) => return self.roles_local(event, cx),
            Event::Member(input) => {
                // A filter's list stays open while its boxes are ticked.
                if !matches!(
                    input,
                    MemberInput::FilterRole(_)
                        | MemberInput::FilterJoin(_)
                        | MemberInput::FilterSignal(_)
                ) {
                    self.open = None;
                }
                Action::Members(input)
            }
            Event::MemberLocal(event) => return self.members_local(event, cx),
            Event::Invite(input) => {
                self.open = None;
                Action::Invites(input)
            }
            Event::Webhook(input) => {
                self.open = None;
                Action::Webhooks(input)
            }
            Event::CopyWebhook(url) | Event::CopyLink(url) => return iced::clipboard::write(url),
            Event::CopyBans => {
                let listed = match cx
                    .state()
                    .server_settings
                    .as_ref()
                    .and_then(|core| core.page.as_ref())
                {
                    Some(SettingsPage::Bans(page)) => moderation::ban_list_text(&page.bans),
                    _ => String::new(),
                };
                if listed.is_empty() {
                    return Task::none();
                }
                return iced::clipboard::write(listed);
            }
            Event::Community(input) => {
                // A ticked list stays open while it's ticked.
                if !matches!(
                    input,
                    CommunityInput::DefaultChannel(_)
                        | CommunityInput::OptionChannel(..)
                        | CommunityInput::OptionRole(..)
                ) {
                    self.open = None;
                }
                Action::Community(input)
            }
            Event::Sound(input) => Action::Sounds(input),
            Event::Application(input) => Action::Applications(input),
            Event::Insights(input) => Action::Insights(input),
            Event::PickSound => {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .set_title(backcord_iced_kit::i18n::tr("Upload a Sound"))
                            // Discord takes MP3 and Ogg sounds.
                            .add_filter("MP3, Ogg", &["mp3", "ogg"])
                            .pick_file()
                            .await
                            .map(|file| file.path().to_string_lossy().into_owned())
                    },
                    |path| match path {
                        Some(path) => message(Event::Sound(SoundInput::File(path))),
                        None => Message::Nothing,
                    },
                );
            }
            Event::Ban(input) => Action::Bans(input),
            Event::Automod(input) => {
                // The exemptions' lists stay open while they're ticked.
                if !matches!(
                    input,
                    AutomodInput::ExemptRole(_) | AutomodInput::ExemptChannel(_)
                ) {
                    self.open = None;
                }
                Action::Automod(input)
            }
            Event::AutomodArea(area, event) => match event {
                field::Event::Edited(text, _) => {
                    Action::Automod(AutomodInput::Write(area.text(), text))
                }
                _ => return Task::none(),
            },
            Event::Audit(input) => {
                self.open = None;
                Action::AuditLog(input)
            }
            Event::Emoji(input) => Action::Emoji(input),
            Event::Sticker(input) => Action::Stickers(input),
            Event::ExpressionLocal(event) => return self.expressions_local(event, cx),
            Event::Ownership(input) => Action::Ownership(input),
        };
        cx.dispatch(action);
        Task::none()
    }

    /// Escape in the settings: an open dropdown or menu closes, then a
    /// dialog over the page, then the settings (unless they have changes,
    /// which shakes the bar). A member's menu or profile over them is the
    /// root's, which closes it first.
    pub fn escape(&mut self, cx: &mut Cx<'_>) -> Task<Message> {
        if self.open.take().is_some() || self.roles.close_menu() {
            return Task::none();
        }
        let close = dialog_cancel(cx.state().server_settings.as_ref()).unwrap_or(Event::Close);
        self.update(close, cx)
    }
}

impl Closes for Screen {
    /// The keys go back to where they were, unless the window went.
    fn close(&mut self, cx: &mut Cx<'_>, why: Why) {
        if why != Why::Window {
            cx.request(Request::Focus(Focus::Default));
        }
    }
}

/// The screen follows the core's settings: made as they open (or open on
/// another server), closed as they close.
pub fn follow(slot: &mut Slot<Screen>, cx: &mut Cx<'_>) -> Task<Message> {
    let key = cx
        .state()
        .server_settings
        .as_ref()
        .map(|core| core.server.clone());
    let Some(screen) = slot.follow(
        key,
        cx,
        |screen, server| screen.server == *server,
        Screen::open,
    ) else {
        return Task::none();
    };
    match cx.state().server_settings.as_ref() {
        Some(core) => screen.sync(core),
        None => Task::none(),
    }
}

/// What closes the dialog open over the page, if one is.
fn dialog_cancel(core: Option<&ServerSettings>) -> Option<Event> {
    let core = core?;
    if core.ownership.is_some() {
        return Some(Event::Ownership(OwnershipInput::Cancel));
    }
    match core.page.as_ref()? {
        SettingsPage::Roles(page) if page.confirm.is_some() => Some(Event::Role(RoleInput::Cancel)),
        SettingsPage::Roles(page) if page.adding.is_some() => {
            Some(Event::Role(RoleInput::CloseAdding))
        }
        SettingsPage::Bans(page) if page.open.is_some() => Some(Event::Ban(BanInput::Close)),
        SettingsPage::AutoMod(page)
            if page.deleting.is_some() || page.form.is_some() || page.picking =>
        {
            Some(Event::Automod(AutomodInput::Cancel))
        }
        SettingsPage::Members(page) if page.bulk.is_some() => {
            Some(Event::Member(MemberInput::BulkCancel))
        }
        SettingsPage::Members(page) if page.list.is_some() => {
            Some(Event::Member(MemberInput::ListCancel))
        }
        SettingsPage::Members(page) if page.prune.is_some() => {
            Some(Event::Member(MemberInput::PruneCancel))
        }
        SettingsPage::Webhooks(page)
            if page
                .commands
                .as_ref()
                .is_some_and(|commands| commands.edit.is_some())
                && !page.deleting
                && !page.removing =>
        {
            let edit = page
                .commands
                .as_ref()
                .and_then(|commands| commands.edit.as_ref())?;
            Some(Event::Webhook(WebhookInput::Command(
                if edit.refusal.is_some() {
                    CommandInput::Dismiss
                } else if edit.picker.is_some() {
                    CommandInput::AddCancel
                } else {
                    CommandInput::Close
                },
            )))
        }
        SettingsPage::Webhooks(page) if page.deleting || page.removing => {
            Some(Event::Webhook(WebhookInput::Cancel))
        }
        SettingsPage::Soundboard(page) if page.deleting.is_some() => {
            Some(Event::Sound(SoundInput::Cancel))
        }
        SettingsPage::Soundboard(page) if page.form.is_some() => {
            Some(Event::Sound(SoundInput::Close))
        }
        SettingsPage::Invites(page) if page.security.is_some() => {
            Some(Event::Invite(InviteInput::CloseSecurity))
        }
        SettingsPage::Emoji(page) if page.upload.is_some() => {
            Some(Event::Emoji(EmojiInput::Cancel))
        }
        SettingsPage::Stickers(page) if page.draft.is_some() => {
            Some(Event::Sticker(StickerInput::Cancel))
        }
        SettingsPage::Community(page) if page.disabling => {
            Some(Event::Community(CommunityInput::DisableCancel))
        }
        SettingsPage::Community(page) if page.enable.is_some() => {
            Some(Event::Community(CommunityInput::EnableCancel))
        }
        SettingsPage::Template(page) if page.deleting => {
            Some(Event::Community(CommunityInput::TemplateCancel))
        }
        _ => None,
    }
}

/// The settings over the dimmed window, with what's open over them.
pub fn view<'a>(screen: &'a Screen, cx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let core = cx.state.server_settings.as_ref()?;
    Some(View { s: screen, cx }.view(core))
}

/// The settings' state and what they read, as their pages draw them.
#[derive(Clone, Copy)]
pub(crate) struct View<'a> {
    pub(crate) s: &'a Screen,
    pub(crate) cx: Ctx<'a>,
}

impl<'a> View<'a> {
    /// The settings over the dimmed window, with what's open over them.
    fn view(self, core: &'a ServerSettings) -> Element<'a, Message> {
        let screen = self.s;
        let theme = self.cx.look.theme;
        let mut page = column![].spacing(form::GAP).width(Length::Fill);
        let mut fill = false;
        if core.loading() {
            page = page.push(form::note(theme, backcord_iced_kit::i18n::tr("Loading...")));
        }
        if let Some(shown) = &core.page {
            let (view, fills) = match shown {
                SettingsPage::Profile(page) => {
                    (self.server_profile_page(core, page, screen), false)
                }
                SettingsPage::ServerTag(page) => (self.server_tag_page(core, page), false),
                SettingsPage::Official(page) => (self.official_page(core, page), false),
                SettingsPage::Engagement(page) => (self.engagement_page(core, page, screen), false),
                SettingsPage::BoostPerks(page) => (self.boost_page(core, page), false),
                SettingsPage::Roles(page) => self.roles_page(core, page, screen),
                SettingsPage::Safety(page) => (self.safety_page(core, page), false),
                SettingsPage::AutoMod(page) => (self.automod_page(core, page, screen), false),
                SettingsPage::Bans(page) => (self.bans_page(page), true),
                SettingsPage::AuditLog(page) => (self.audit_page(page, screen), true),
                SettingsPage::Members(page) => (self.members_page(core, page, screen), true),
                SettingsPage::Invites(page) => (self.invites_page(core, page), true),
                SettingsPage::Emoji(page) => (self.emoji_page(core, page, screen), true),
                SettingsPage::Stickers(page) => (self.stickers_page(core, page), false),
                SettingsPage::Webhooks(page) => (self.webhooks_page(core, page), true),
                SettingsPage::Soundboard(page) => (self.sounds_page(core, page), true),
                SettingsPage::Applications(page) => (self.applications_page(page), true),
                SettingsPage::Community(page) => (self.community_page(core, page), false),
                SettingsPage::WelcomeScreen(page) => (self.welcome_page(core, page), false),
                SettingsPage::Onboarding(page) => (self.onboarding_page(core, page), false),
                SettingsPage::Template(page) => (self.template_page(core, page), false),
                SettingsPage::Insights(page) => (self.insights_page(page), false),
            };
            fill = fills;
            page = page.push(view);
        }
        if let Some(problem) = core.problem() {
            page = page.push(form::error(theme, backcord_iced_kit::i18n::t(problem)));
        }
        if let Some(error) = &core.error {
            page = page.push(form::error(theme, backcord_iced_kit::i18n::t(error)));
        }
        let bar = ((core.changed() || core.saving) && !core.immediate()).then(|| {
            form::Unsaved {
                pad: 12.0,
                radius: crate::sheet::BAR_RADIUS,
                saving: core.saving,
                may_reset: true,
                may_save: core.ready(),
                shake: screen.shake,
                undo: message(Event::Undo),
                save: message(Event::Save),
                // The next try leaves without the changes.
                hint: (core.refused >= backcord_core::application::LEAVE_TRIES).then(|| {
                    backcord_iced_kit::i18n::tr(
                        "Press Esc again to leave without saving the changes.",
                    )
                }),
            }
            .view(theme)
        });
        let frame = sheet(
            self.server_nav(core),
            page,
            message(Event::Close),
            backcord_iced_kit::i18n::tr("Server settings"),
        )
        .bar(bar)
        .fill(fill)
        .view(self.cx.look);
        let mut layers = iced::widget::stack![frame];
        for dialog in self.server_dialogs(core, screen) {
            layers = layers.push(dialog);
        }
        layers.into()
    }

    /// The dialogs a page opens over the settings.
    fn server_dialogs(
        self,
        core: &'a ServerSettings,
        screen: &'a Screen,
    ) -> Vec<Element<'a, Message>> {
        let mut dialogs = Vec::new();
        match &core.page {
            Some(SettingsPage::Roles(page)) => dialogs.extend(self.roles_dialogs(page)),
            Some(SettingsPage::Bans(page)) => dialogs.extend(self.ban_dialog(core, page)),
            Some(SettingsPage::AutoMod(page)) => dialogs.extend(self.automod_dialog(page)),
            Some(SettingsPage::Invites(page)) => dialogs.extend(self.security_dialog(page, screen)),
            Some(SettingsPage::Members(page)) => dialogs.extend(self.members_dialogs(core, page)),
            Some(SettingsPage::Emoji(page)) => dialogs.extend(self.emoji_dialog(page)),
            Some(SettingsPage::Stickers(page)) => dialogs.extend(self.sticker_dialog(core, page)),
            Some(SettingsPage::Webhooks(page)) => dialogs.extend(self.webhook_dialogs(core, page)),
            Some(SettingsPage::Soundboard(page)) => dialogs.extend(self.sound_dialog(page)),
            Some(SettingsPage::Community(page)) => {
                dialogs.extend(self.community_dialog(core, page));
            }
            Some(SettingsPage::Template(page)) => dialogs.extend(self.template_dialog(core, page)),
            _ => {}
        }
        if let Some(ownership) = &core.ownership {
            dialogs.push(self.ownership_dialog(&core.server, ownership));
        }
        dialogs
    }

    /// The pages' column: the server's name over the pages this account may
    /// change, under Discord's Expression, People and Moderation, then
    /// Delete Server after a line for its owner. A heading with nothing
    /// under it goes, as the server's name does for someone who may only
    /// manage roles.
    fn server_nav(self, core: &'a ServerSettings) -> Vec<Nav<'a, Message>> {
        let app = &self.cx.app;
        let name = app
            .state
            .servers
            .iter()
            .find(|known| known.id == core.server)
            .map(|known| known.name.to_uppercase())
            .unwrap_or_default();
        let mut rows = vec![Nav::Heading(name.into())];
        let mut group = "";
        for section in app.settings_sections(&core.server) {
            let heading = match section {
                SettingsSection::Emoji
                | SettingsSection::Stickers
                | SettingsSection::Soundboard => backcord_iced_kit::i18n::tr("EXPRESSION"),
                SettingsSection::Members
                | SettingsSection::Applications
                | SettingsSection::Roles
                | SettingsSection::Invites => backcord_iced_kit::i18n::tr("PEOPLE"),
                SettingsSection::Safety
                | SettingsSection::AutoMod
                | SettingsSection::AuditLog
                | SettingsSection::Bans => backcord_iced_kit::i18n::tr("MODERATION"),
                SettingsSection::Official | SettingsSection::Webhooks => {
                    backcord_iced_kit::i18n::tr("APPS")
                }
                SettingsSection::Community
                | SettingsSection::Onboarding
                | SettingsSection::WelcomeScreen => backcord_iced_kit::i18n::tr("COMMUNITY"),
                SettingsSection::Insights => backcord_iced_kit::i18n::tr("INSIGHTS"),
                _ => "",
            };
            if heading != group {
                group = heading;
                rows.push(Nav::Heading(heading.into()));
            }
            let (mut label, icon) = section_look(section);
            if section == SettingsSection::Community && !app.community_server(&core.server) {
                label = backcord_iced_kit::i18n::tr("Enable Community");
            }
            rows.push(Nav::Page {
                label: label.into(),
                icon,
                selected: core.section == section,
                danger: false,
                press: message(Event::Section(section)),
            });
        }
        if app.may_give_up(&core.server) {
            rows.push(Nav::Line);
            rows.push(Nav::Page {
                label: backcord_iced_kit::i18n::tr("Delete Server").into(),
                icon: Icon::Trash,
                selected: false,
                danger: true,
                press: message(Event::DeleteServer),
            });
        }
        let mut kept: Vec<Nav<'a, Message>> = Vec::with_capacity(rows.len());
        for row in rows {
            let heading = matches!(row, Nav::Heading(_) | Nav::Line);
            if heading
                && kept
                    .last()
                    .is_some_and(|last| matches!(last, Nav::Heading(_)))
            {
                kept.pop();
            }
            kept.push(row);
        }
        if kept
            .last()
            .is_some_and(|last| matches!(last, Nav::Heading(_) | Nav::Line))
        {
            kept.pop();
        }
        kept
    }
}

/// A page's name and icon in the column.
fn section_look(section: SettingsSection) -> (&'static str, Icon) {
    match section {
        SettingsSection::Profile => (backcord_iced_kit::i18n::tr("Server Profile"), Icon::Pencil),
        SettingsSection::ServerTag => (backcord_iced_kit::i18n::tr("Server Tag"), Icon::Crown),
        SettingsSection::Engagement => (backcord_iced_kit::i18n::tr("Engagement"), Icon::Bell),
        SettingsSection::BoostPerks => (backcord_iced_kit::i18n::tr("Boost Perks"), Icon::Gem),
        SettingsSection::Members => (backcord_iced_kit::i18n::tr("Members"), Icon::Users),
        SettingsSection::Roles => (backcord_iced_kit::i18n::tr("Roles"), Icon::Shield),
        SettingsSection::Invites => (backcord_iced_kit::i18n::tr("Invites"), Icon::Chain),
        SettingsSection::Safety => (backcord_iced_kit::i18n::tr("Safety Setup"), Icon::Lock),
        SettingsSection::AutoMod => (backcord_iced_kit::i18n::tr("AutoMod"), Icon::Rules),
        SettingsSection::AuditLog => (backcord_iced_kit::i18n::tr("Audit Log"), Icon::History),
        SettingsSection::Bans => (backcord_iced_kit::i18n::tr("Bans"), Icon::Gavel),
        SettingsSection::Emoji => (backcord_iced_kit::i18n::tr("Emoji"), Icon::Smile),
        SettingsSection::Stickers => (backcord_iced_kit::i18n::tr("Stickers"), Icon::StickyNote),
        SettingsSection::Soundboard => (backcord_iced_kit::i18n::tr("Soundboard"), Icon::Volume),
        SettingsSection::Applications => (
            backcord_iced_kit::i18n::tr("Member Applications"),
            Icon::UserCheck,
        ),
        SettingsSection::Official => (
            backcord_iced_kit::i18n::tr("Official Messages"),
            Icon::Verified,
        ),
        SettingsSection::Webhooks => (backcord_iced_kit::i18n::tr("Integrations"), Icon::Slash),
        SettingsSection::Community => (
            backcord_iced_kit::i18n::tr("Community Overview"),
            Icon::Community,
        ),
        SettingsSection::Onboarding => (backcord_iced_kit::i18n::tr("Onboarding"), Icon::Explore),
        SettingsSection::WelcomeScreen => {
            (backcord_iced_kit::i18n::tr("Welcome Screen"), Icon::Hand)
        }
        SettingsSection::Template => (backcord_iced_kit::i18n::tr("Server Template"), Icon::Copy),
        SettingsSection::Insights => (
            backcord_iced_kit::i18n::tr("Server Insights"),
            Icon::ChartBar,
        ),
    }
}

/// The system's file dialog for one of the server's pictures.
fn pick(kind: ServerPicture) -> Task<Message> {
    Task::perform(
        async move {
            rfd::AsyncFileDialog::new()
                .set_title(match kind {
                    ServerPicture::Icon => backcord_iced_kit::i18n::tr("Change Server Icon"),
                    ServerPicture::Banner => backcord_iced_kit::i18n::tr("Upload Server Banner"),
                    ServerPicture::Splash => {
                        backcord_iced_kit::i18n::tr("Upload Invite Background")
                    }
                    ServerPicture::RoleIcon => backcord_iced_kit::i18n::tr("Choose Role Icon"),
                    ServerPicture::Emoji => backcord_iced_kit::i18n::tr("Upload Emoji"),
                    ServerPicture::Sticker => backcord_iced_kit::i18n::tr("Upload Sticker"),
                })
                .add_filter(
                    backcord_iced_kit::i18n::tr("Pictures"),
                    // Discord's stickers are PNG, APNG, JPEG or GIF.
                    if kind == ServerPicture::Sticker {
                        &["png", "apng", "jpg", "jpeg", "gif"][..]
                    } else {
                        &["png", "jpg", "jpeg", "gif", "webp"][..]
                    },
                )
                .pick_file()
                .await
                .map(|file| file.path().to_owned())
        },
        move |path| match path {
            Some(path) => message(Event::Picked(kind, path)),
            None => Message::Nothing,
        },
    )
}

/// A picture of the server's in a box: the one Discord has by its address,
/// or a new one's preview, cut to cover `width` by `height` with round
/// corners; `empty` without either.
fn picture_box<'a>(
    app: Ctx<'a>,
    url: Option<&str>,
    new: Option<&std::sync::Arc<backcord_core::chat::Picture>>,
    width: f32,
    height: f32,
    radius: f32,
    empty: Element<'a, Message>,
) -> Element<'a, Message> {
    let handle = match (new, url) {
        (Some(picture), _) => app.fit(picture, width as u32, height as u32, true),
        (None, Some(url)) => app.picture(url, width as u32, height as u32, true),
        (None, None) => None,
    };
    match handle {
        Some(handle) => crate::widgets::Pic::new(handle, iced::Size::new(width, height))
            .radius(radius)
            .into(),
        None => {
            // Drawn solid with an outline, so the box shows over a
            // see-through or blurred background too.
            let theme = app.look.theme;
            let (sunken, edge) = (theme.sunken, theme.edge);
            iced::widget::container(empty)
                .center_x(width)
                .center_y(height)
                .style(move |_| iced::widget::container::Style {
                    border: crate::style::edge(edge, radius),
                    ..crate::style::rounded(iced::Color { a: 1.0, ..sunken }, radius)
                })
                .into()
        }
    }
}
