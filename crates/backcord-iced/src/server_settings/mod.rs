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

mod access;
mod applications;
mod automod;
mod backup;
mod command_permissions;
mod community;
mod expressions;
mod insights;
mod mod_board;
pub(crate) mod moderation;
mod near_end;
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
        CommunityInput, DmScreen, EmojiInput, InviteInput, ManyInput, MemberInput, OwnershipInput,
        RoleInput, ServerAccessInput, ServerSettings, SettingsChoice, SettingsPage, SettingsText,
        SettingsToggle, SoundInput, StickerInput, WebhookInput,
    },
    chat::{ServerPicture, SettingsSection},
};
use backcord_iced_kit::i18n::tr;
use iced::{
    Alignment, Element, Length, Task,
    widget::{column, container, operation, row, text},
};

use crate::{
    app::Message,
    controls::{Kind, action},
    ctx::{Ctx, Cx, Focus, Request},
    field::{self, Draft},
    form,
    pictures::Icon,
    sheet::{Nav, sheet},
    slot::{Closes, Slot, Why},
    sync::Scroll,
};

/// The description's field on Server Profile.
const DESCRIPTION: &str = "server-description";
/// What stands for the copied list of bans while its button says so.
const BANS_COPIED: &str = "bans";
/// How long a copied text's button says so.
const COPIED_FOR: std::time::Duration = std::time::Duration::from_secs(1);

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
    /// A member's roles, by their row on the page.
    MemberRoles(usize),
    BulkTime,
    BulkHistory,
    /// The selection's More Options.
    BulkMore,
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
    /// The channels, or the roles, an onboarding answer gives, by its place.
    OptionChannels(usize),
    OptionRoles(usize),
    /// Server Tag's custom colours.
    TagColors,
    /// Safety Setup's verification levels, and its content filters.
    SafetyLevel,
    SafetyFilter,
    /// Compare Roles' two roles.
    CompareLeft,
    CompareRight,
}

/// A part of a Community server's Safety Setup, opened from its checklist.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SafetyPart {
    Raid,
    Messages,
    Permissions,
}

/// The settings' own state while they're open.
#[derive(Default)]
pub struct Screen {
    /// The server whose settings these are.
    server: String,
    open: Option<Drop>,
    /// The part of Safety Setup open over its checklist.
    safety: Option<SafetyPart>,
    shake: form::Shake,
    /// Server Profile's description, which the field edits in place.
    description: Draft,
    /// The colour of its icon's picture, by the picture's address in
    /// memory, worked out once.
    icon_colour: std::cell::Cell<Option<(usize, Option<u32>)>>,
    /// Roles' own: the custom colour being typed or picked, a role's More
    /// menu, the row being dragged.
    roles: roles::Local,
    /// Members' row whose menu is open.
    people: people::Local,
    /// Emoji's own: a name being written, the list's viewport.
    expressions: expressions::Local,
    /// The Community pages' own: Onboarding's part open, a preview.
    community: community::Local,
    /// Server Tag's own: its custom colours' pads, the locked badges shown.
    tag: server_tag::Local,
    /// AutoMod's form's lists, as they're typed.
    automod: automod::Local,
    /// Bans' list's viewport, once scrolled.
    bans: Option<Scroll>,
    /// Audit Log's list: the part in view, its rows' heights.
    audit: moderation::AuditList,
    /// What's typed in the search of Audit Log's or Members' open filter.
    filter: String,
    /// The open dialog's field that took the keys when it showed.
    focused: Option<&'static str>,
    /// The Server Widget's text or the webhook's address just copied, whose
    /// button says so a moment.
    copied: Option<String>,
}

/// What's done in the settings.
#[derive(Clone, Debug)]
pub enum Event {
    Section(SettingsSection),
    /// Safety Setup's part to show, or its checklist.
    Safety(Option<SafetyPart>),
    /// A part of Safety Setup, from another page.
    ToSafety(SafetyPart),
    /// Delete Server, from the column.
    DeleteServer,
    Close,
    Write(SettingsText, String),
    Description(field::Event),
    Toggle(SettingsToggle),
    Choose(SettingsChoice),
    Drop(Drop),
    /// The button of an emoji by its place, a trait's, or a Community page's
    /// channel's or answer's: the root opens the picker.
    TraitEmoji(usize),
    /// The related emoji's button in a sticker's or a sound's form: the
    /// root opens the picker, which gives its key back.
    PickEmoji,
    EmojiPicked(String),
    /// A sound played: a server's by its id, or a file's by its path, each
    /// at its volume, 0 to 100.
    PlaySound(String, u8),
    PlayFile(String, u8),
    /// Why one couldn't play.
    Unplayed(String),
    /// A profile opened large, by the person's id.
    Profile(String),
    /// Official Messages' own colour: its field takes the keys.
    OwnColour,
    /// A trait's clear button: its words and its emoji go.
    ClearTrait(usize),
    /// A locked boost perk's button: the root opens Server Boost.
    BoostServer,
    /// A page of Discord's help, in the browser.
    Help(&'static str),
    /// A Server Widget text's Copy, a webhook's address's or the template
    /// link's, then a moment later.
    CopyEmbed(String),
    CopiedDone(String),
    /// A picture's button: the file dialog, then what was chosen and for
    /// what.
    Pick(ServerPicture),
    Picked(ServerPicture, PictureFor, PathBuf),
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
    Sound(SoundInput),
    Application(ApplicationInput),
    /// A Server Insights tab, or reading it again.
    Insights(backcord_core::application::InsightsInput),
    /// Upload a Sound's Browse: the system's dialog for a sound file, then
    /// the server it was opened for and the file's path.
    PickSound,
    SoundPicked(String, String),
    Ban(BanInput),
    /// Bans' list was scrolled near the end of its rows built.
    BansScrolled(Scroll),
    Automod(AutomodInput),
    /// One of AutoMod's form's lists.
    AutomodArea(automod::Area, field::Event),
    /// Opens or closes one of the form's optional lists.
    AutomodFold(automod::Area),
    Audit(AuditInput),
    /// Something done on Moderator Board.
    Board(backcord_core::application::BoardInput),
    /// Server Backup's file dialog, to save one or to compare with one,
    /// then what to do with the file.
    PickBackup(bool),
    Backup(backcord_core::application::BackupInput),
    /// Audit Log's list was scrolled near the end of its rows built.
    AuditSeen(Scroll),
    /// Its rows' heights, by row id, as they were laid out.
    AuditMeasured(Vec<(u64, f32)>),
    /// The search of Audit Log's or Members' open filter.
    Filter(String),
    Emoji(EmojiInput),
    Sticker(StickerInput),
    ExpressionLocal(expressions::Event),
    Tag(server_tag::TagEvent),
    Ownership(OwnershipInput),
    /// Something done on a Community page or Server Template.
    Community(CommunityInput),
    CommunityLocal(community::Event),
    /// Something done on Access.
    Access(ServerAccessInput),
    /// App Directory, from the column: it opens where the settings were.
    AppDirectory,
    /// Bans' Copy List: the bans loaded, written out only on the click.
    CopyBans,
}

/// The page back at its top.
fn to_top() -> Task<Message> {
    list_to_top(crate::sheet::PAGE)
}

/// The list named `id` back at its top.
fn list_to_top(id: &'static str) -> Task<Message> {
    operation::snap_to(
        iced::widget::Id::new(id),
        iced::widget::scrollable::RelativeOffset::START,
    )
}

/// The emoji picked for the trait at `index`, by the picker's key.
pub fn trait_emoji(index: usize, key: String) -> Message {
    message(Event::Write(SettingsText::TraitEmoji(index), key))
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
        self.community.sync(core);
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
                urls.extend(profile::profile_pictures(page));
                // The tag's badge, beside the preview's name.
                urls.extend(
                    state
                        .servers
                        .iter()
                        .find(|known| known.id == core.server)
                        .and_then(|known| known.tag.as_ref()?.badge.as_deref())
                        .map(str::to_owned),
                );
            }
            Some(SettingsPage::ServerTag(page)) => {
                urls.extend(page.original.badge_url.clone());
                urls.extend(state.account_avatar.clone());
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
            Some(SettingsPage::Invites(page)) => {
                urls.extend(people::invite_pictures(page, &self.people, height));
            }
            Some(SettingsPage::Applications(page)) => urls.extend(applications::pictures(page)),
            Some(SettingsPage::Bans(page)) => {
                urls.extend(moderation::ban_pictures(page, self.bans, height));
            }
            Some(SettingsPage::AuditLog(page)) => urls.extend(moderation::audit_pictures(page)),
            Some(SettingsPage::Emoji(page)) => {
                urls.extend(expressions::emoji_pictures(page, &self.expressions, height));
            }
            Some(SettingsPage::Stickers(page)) => urls.extend(expressions::sticker_pictures(page)),
            Some(SettingsPage::Soundboard(page)) => urls.extend(page.pictures()),
            Some(SettingsPage::Webhooks(page)) => {
                urls.extend(webhooks::pictures(page));
                urls.extend(command_permissions::pictures(page));
            }
            Some(SettingsPage::WelcomeScreen(_) | SettingsPage::Onboarding(_)) => {
                urls.extend(community::pictures(state, core));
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
                // A click on Safety Setup goes back to its checklist too, and
                // on Onboarding to its overview. The core refuses a switch
                // while there are changes: the page keeps its place then.
                if shown(cx) != Some(section) {
                    return Task::none();
                }
                self.safety = None;
                self.community.leave();
                if shown(cx) != before {
                    self.people.leave();
                    self.roles.leave();
                    self.bans = None;
                    self.audit = moderation::AuditList::default();
                    // Emoji's list starts at its top again too: with the
                    // offset kept, only the rows further down were built.
                    self.expressions = expressions::Local::default();
                }
                return to_top();
            }
            Event::Safety(part) => {
                self.open = None;
                self.safety = part;
                return to_top();
            }
            Event::ToSafety(part) => {
                let task = self.update(Event::Section(SettingsSection::Safety), cx);
                self.safety = Some(part);
                return task;
            }
            Event::Tag(event) => return self.tag_event(event, cx),
            Event::DeleteServer => Action::Ownership(OwnershipInput::Delete),
            Event::Close => Action::CloseServerSettings,
            Event::Write(SettingsText::TraitEmoji(at), key) => {
                // The picker gives its emoji to the page that asked for it.
                let written = |cx: &Cx<'_>| community::picked_emoji(cx, &key);
                let page = cx.state().server_settings.as_ref();
                match page.and_then(|core| core.page.as_ref()) {
                    Some(SettingsPage::WelcomeScreen(_)) => {
                        Action::Community(CommunityInput::WelcomeChannelEmoji(at, written(cx)))
                    }
                    Some(SettingsPage::Onboarding(_)) => {
                        Action::Community(CommunityInput::OptionEmoji(at, written(cx)))
                    }
                    _ => Action::WriteServerSetting {
                        field: SettingsText::TraitEmoji(at),
                        text: key,
                    },
                }
            }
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
                self.filter.clear();
                // A filter's search takes the keys as its list opens.
                return match self.open.and_then(|drop| {
                    moderation::filter_search(drop).or_else(|| selection::filter_search(drop))
                }) {
                    Some(id) => operation::focus(iced::widget::Id::new(id)),
                    None => Task::none(),
                };
            }
            Event::Filter(words) => {
                self.filter = words;
                return Task::none();
            }
            Event::AutomodFold(area) => {
                self.automod.fold(area);
                return Task::none();
            }
            // The root's (`App::server_settings_event`).
            Event::TraitEmoji(_) | Event::BoostServer | Event::PickEmoji => {
                return Task::none();
            }
            Event::EmojiPicked(key) => {
                let page = cx.state().server_settings.as_ref();
                let page = page.and_then(|core| core.page.as_ref());
                if matches!(page, Some(SettingsPage::Stickers(_))) {
                    Action::Stickers(StickerInput::Tags(expressions::tag_of(key)))
                } else {
                    Action::Sounds(SoundInput::Emoji(key))
                }
            }
            Event::PlaySound(id, volume) => {
                return soundboard::play(soundboard::Source::Server(id), volume, cx);
            }
            Event::PlayFile(path, volume) => {
                return soundboard::play(soundboard::Source::File(path), volume, cx);
            }
            Event::Unplayed(error) => Action::Notice(backcord_iced_kit::i18n::t(error)),
            Event::Profile(user) => Action::ShowProfile { user, large: true },
            Event::OwnColour => {
                return operation::focus(iced::widget::Id::new(official::COLOUR_FIELD));
            }
            Event::ClearTrait(index) => {
                cx.dispatch(Action::WriteServerSetting {
                    field: SettingsText::TraitEmoji(index),
                    text: String::new(),
                });
                Action::WriteServerSetting {
                    field: SettingsText::Trait(index),
                    text: String::new(),
                }
            }
            Event::Help(page) => {
                crate::browser::open(page);
                return Task::none();
            }
            Event::CopyEmbed(words) => {
                self.copied = Some(words.clone());
                let done = message(Event::CopiedDone(words.clone()));
                // With a webhook's address anyone may post.
                let write = if words.contains("/api/webhooks/") {
                    crate::copy_secret(words)
                } else {
                    iced::clipboard::write(words)
                };
                return Task::batch([write, crate::after(COPIED_FOR, done)]);
            }
            // Another copied since keeps its own.
            Event::CopiedDone(words) => {
                if self.copied.take_if(|copied| *copied == words).is_some() {
                    self.roles.copied(&words);
                }
                return Task::none();
            }
            Event::Pick(kind) => {
                return picture_for(cx.state()).map_or_else(Task::none, |to| pick(kind, to));
            }
            Event::Picked(kind, to, path) => {
                // Another server's settings, role or webhook may be open by
                // now: it doesn't take the picture.
                if picture_for(cx.state()) != Some(to) {
                    return Task::none();
                }
                self.icon_colour.set(None);
                Action::PickServerPicture { kind, path }
            }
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
                // A role chosen in Compare Roles closes its list.
                if matches!(input, RoleInput::Compare(_)) {
                    self.open = None;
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
                // Another page or order starts at the top.
                if matches!(
                    input,
                    MemberInput::Page(_)
                        | MemberInput::PageSize(_)
                        | MemberInput::Sort(_)
                        | MemberInput::Search(_)
                ) {
                    self.people.go_to_top();
                    cx.dispatch(Action::Members(input));
                    return list_to_top(people::MEMBERS_LIST);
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
                self.copied = Some(BANS_COPIED.to_owned());
                let done = message(Event::CopiedDone(BANS_COPIED.to_owned()));
                return Task::batch([
                    iced::clipboard::write(listed),
                    crate::after(COPIED_FOR, done),
                ]);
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
                cx.dispatch(Action::Community(input.clone()));
                self.community
                    .follow(&input, cx.state().server_settings.as_ref());
                return Task::none();
            }
            Event::CommunityLocal(event) => return self.community_local(event, cx),
            Event::Access(input) => return access::update(input, cx),
            Event::AppDirectory => {
                cx.dispatch(Action::CloseServerSettings);
                // Unsaved changes keep the settings open.
                if cx.state().server_settings.is_some() {
                    return Task::none();
                }
                Action::OpenDmScreen(DmScreen::Apps)
            }
            Event::Sound(input) => Action::Sounds(input),
            Event::Application(input) => Action::Applications(input),
            Event::Insights(input) => Action::Insights(input),
            Event::PickSound => {
                let Some(settings) = cx.state().server_settings.as_ref() else {
                    return Task::none();
                };
                let server = settings.server.clone();
                return Task::perform(
                    async {
                        crate::file_dialog::new()
                            .set_title(backcord_iced_kit::i18n::tr("Upload a Sound"))
                            // Discord takes MP3 and Ogg sounds.
                            .add_filter("MP3, Ogg", &["mp3", "ogg"])
                            .pick_file()
                            .await
                            .map(|file| file.path().to_string_lossy().into_owned())
                    },
                    move |path| match path {
                        Some(path) => message(Event::SoundPicked(server, path)),
                        None => Message::Nothing,
                    },
                );
            }
            Event::SoundPicked(server, path) => {
                let open = cx.state().server_settings.as_ref();
                if open.is_none_or(|settings| settings.server != server) {
                    return Task::none();
                }
                Action::Sounds(SoundInput::File(path))
            }
            Event::Ban(input) => {
                // Another page, a search or its end starts at the top.
                let top = match &input {
                    BanInput::Page(_) | BanInput::Search => true,
                    BanInput::Query(words) => words.is_empty(),
                    _ => false,
                };
                cx.dispatch(Action::Bans(input));
                if !top {
                    return Task::none();
                }
                self.bans = None;
                return list_to_top(moderation::BANS_LIST);
            }
            Event::BansScrolled(scroll) => {
                self.bans = Some(scroll);
                cx.request(Request::Ask);
                return Task::none();
            }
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
            Event::AuditSeen(scroll) => {
                self.audit.scroll = Some(scroll);
                return Task::none();
            }
            Event::AuditMeasured(heights) => {
                self.audit.heights.extend(heights);
                return Task::none();
            }
            Event::Audit(input) => {
                self.open = None;
                Action::AuditLog(input)
            }
            Event::Board(input) => Action::ModBoard(input),
            Event::Backup(input) => Action::ServerBackup(input),
            Event::PickBackup(save) => {
                let state = cx.state();
                let Some(settings) = state.server_settings.as_ref() else {
                    return Task::none();
                };
                let server = settings.server.clone();
                let name = state
                    .servers
                    .iter()
                    .find(|known| known.id == server)
                    .map_or("", |known| known.name.as_str());
                return backup::pick(server, name, save);
            }
            Event::Emoji(input @ EmojiInput::Delete(_)) => {
                return expressions::delete(Action::Emoji(input), cx);
            }
            Event::Sticker(input @ StickerInput::Delete(_)) => {
                return expressions::delete(Action::Stickers(input), cx);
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
    /// which shakes the bar). A form's draft is held back once, as leaving
    /// its page is. A member's menu or profile over them is the root's,
    /// which closes it first.
    pub fn escape(&mut self, cx: &mut Cx<'_>) -> Task<Message> {
        if self.open.take().is_some() || self.roles.close_menu() || self.community.back() {
            return Task::none();
        }
        let core = cx.state().server_settings.as_ref();
        let close = dialog_cancel(core)
            .filter(|_| !core.is_some_and(ServerSettings::holds_form))
            .unwrap_or(Event::Close);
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
    if core.role_check.is_some() {
        return Some(Event::Role(RoleInput::Check(None)));
    }
    if core.role_compare.is_some() {
        return Some(Event::Role(RoleInput::Compare(None)));
    }
    if core.ownership.is_some() {
        return Some(Event::Ownership(OwnershipInput::Cancel));
    }
    match core.page.as_ref()? {
        SettingsPage::Roles(page) if page.confirm.is_some() => Some(Event::Role(RoleInput::Cancel)),
        SettingsPage::Roles(page) if page.adding.is_some() => {
            Some(Event::Role(RoleInput::CloseAdding))
        }
        SettingsPage::Roles(page) if page.many.as_ref().is_some_and(|many| !many.hidden) => {
            Some(Event::Role(RoleInput::Many(ManyInput::Close)))
        }
        SettingsPage::Roles(page) if page.report.is_some() => {
            Some(Event::Role(RoleInput::Report(None)))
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

/// The settings over the window, with what's open over them.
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
    /// The settings over the window, with what's open over them.
    fn view(self, core: &'a ServerSettings) -> Element<'a, Message> {
        let screen = self.s;
        let theme = self.cx.look.theme;
        let mut page = column![].spacing(form::GAP).width(Length::Fill);
        // A Community server's AutoMod is opened from Safety Setup.
        if self.in_safety(core) {
            page = page.push(self.back(Event::Section(SettingsSection::Safety)));
        }
        let mut fill = false;
        if core.loading() {
            page = page.push(form::coming(
                theme,
                backcord_iced_kit::i18n::tr("Loading..."),
            ));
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
                SettingsPage::AuditLog(page) => (self.audit_page(page), true),
                SettingsPage::Members(page) => (self.members_page(core, page, screen), true),
                SettingsPage::Invites(page) => (self.invites_page(core, page, screen), true),
                SettingsPage::Emoji(page) => (self.emoji_page(core, page, screen), true),
                SettingsPage::Stickers(page) => (self.stickers_page(core, page), false),
                SettingsPage::Webhooks(page) => (self.webhooks_page(core, page), true),
                SettingsPage::Soundboard(page) => (self.sounds_page(core, page), true),
                SettingsPage::Applications(page) => (self.applications_page(page), true),
                SettingsPage::Community(page) => (self.community_page(core, page), false),
                SettingsPage::WelcomeScreen(page) => (self.welcome_page(core, page), false),
                SettingsPage::Onboarding(page) => (self.onboarding_page(core, page), false),
                SettingsPage::Access(page) => (self.access_page(core, page), false),
                SettingsPage::Template(page) => (self.template_page(core, page), false),
                SettingsPage::Insights(page) => (self.insights_page(page), false),
                SettingsPage::ModBoard(page) => (self.board_page(page), false),
                SettingsPage::Backup(page) => (self.backup_page(page), false),
            };
            fill = fills;
            page = page.push(view);
        }
        // Server Profile says it under the field.
        let under = matches!(&core.page, Some(SettingsPage::Profile(page)) if !page.name_fits());
        if let Some(problem) = core.problem().filter(|_| !under) {
            page = page.push(form::error(theme, backcord_iced_kit::i18n::t(problem)));
        }
        if let Some(error) = &core.error {
            page = page.push(if core.page.is_none() {
                self.unsent(error, message(Event::Section(core.section)))
            } else {
                form::error(theme, backcord_iced_kit::i18n::t(error)).into()
            });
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
        // Emoji and Stickers have no changes to save, but one to undo.
        let bar = bar.or_else(|| self.deleted_bar(core));
        let frame = sheet(
            self.server_nav(core),
            page,
            message(Event::Close),
            backcord_iced_kit::i18n::tr("Server settings"),
        )
        .bar(bar)
        .fill(fill)
        // Server Profile has its preview beside it, and the tables of people
        // take the room there is.
        .wide(match core.section {
            SettingsSection::Profile => profile::previews(self.cx.look.window.width),
            SettingsSection::Members | SettingsSection::Applications => true,
            _ => false,
        })
        .view(self.cx.look);
        let mut layers = iced::widget::stack![frame];
        for dialog in self.server_dialogs(core, screen) {
            layers = layers.push(dialog);
        }
        layers.into()
    }

    /// Why Discord didn't send what a page or a list shows, over Try Again,
    /// which sends `retry`.
    pub(crate) fn unsent(self, why: &str, retry: Message) -> Element<'a, Message> {
        unsent(self.cx, why, retry)
    }

    /// What a click beside a form does: `close`, unless it holds something
    /// unsaved, which only its Cancel or Escape lets go of.
    pub(crate) fn beside_form(self, close: Message) -> Message {
        let core = self.cx.state.server_settings.as_ref();
        if core.is_some_and(ServerSettings::holds_form) {
            Message::Nothing
        } else {
            close
        }
    }

    /// [`Self::unsent`] on a line, beside what the list already has.
    pub(crate) fn unsent_line(self, why: &str, retry: Message) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        row![
            form::error(theme, backcord_iced_kit::i18n::t(why)).width(Length::Fill),
            action(theme, tr("Try Again"), Kind::Plain, Some(retry)).small(),
        ]
        .spacing(form::TIGHT)
        .align_y(Alignment::Center)
        .into()
    }

    /// What a list without a row shows: the rows to come while Discord is
    /// asked, why it didn't answer with Try Again, or what `empty` makes of
    /// an answer with nothing in it. Only an answer is ever called empty.
    pub(crate) fn unlisted(
        self,
        fetching: bool,
        failed: Option<(&str, Message)>,
        empty: impl FnOnce() -> Element<'a, Message>,
    ) -> Element<'a, Message> {
        if fetching {
            return form::coming(self.cx.look.theme, tr("Loading..."));
        }
        match failed {
            Some((why, retry)) => self.unsent(why, retry),
            None => empty(),
        }
    }

    /// The dialogs a page opens over the settings.
    fn server_dialogs(
        self,
        core: &'a ServerSettings,
        screen: &'a Screen,
    ) -> Vec<Element<'a, Message>> {
        // Who loses what takes the place of the dialog that asks it, which
        // comes back as it closes.
        if let Some(panel) = &core.role_check {
            return vec![self.role_check(core, panel)];
        }
        if let Some(panel) = &core.role_compare {
            return vec![self.role_compare(core, panel)];
        }
        let mut dialogs = Vec::new();
        match &core.page {
            Some(SettingsPage::Roles(page)) => {
                dialogs.extend(self.roles_dialogs(core, page, screen));
            }
            Some(SettingsPage::Bans(page)) => dialogs.extend(self.ban_dialog(core, page)),
            Some(SettingsPage::Safety(page)) => dialogs.extend(self.level_dialog(core, page)),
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
            Some(SettingsPage::WelcomeScreen(page)) => {
                dialogs.extend(self.welcome_preview(core, page));
            }
            Some(SettingsPage::Onboarding(page)) => dialogs.extend(self.onboarding_preview(page)),
            Some(SettingsPage::Template(page)) => dialogs.extend(self.template_dialog(core, page)),
            _ => {}
        }
        if let Some(ownership) = &core.ownership {
            dialogs.push(self.ownership_dialog(&core.server, ownership));
        }
        dialogs
    }

    /// Whether AutoMod shows as a part of Safety Setup, as on a Community
    /// server.
    fn in_safety(self, core: &ServerSettings) -> bool {
        core.section == SettingsSection::AutoMod && self.cx.app.community_server(&core.server)
    }

    /// The pages' column: the server's name over the pages this account may
    /// change, a line before each of Discord's groups, and Delete Server
    /// last for its owner. A Community server's AutoMod is in Safety Setup.
    fn server_nav(self, core: &'a ServerSettings) -> Vec<Nav<'a, Message>> {
        let app = &self.cx.app;
        let name = app
            .state
            .servers
            .iter()
            .find(|known| known.id == core.server)
            .map(|known| known.name.clone())
            .unwrap_or_default();
        let community = app.community_server(&core.server);
        let shown = if self.in_safety(core) {
            SettingsSection::Safety
        } else {
            core.section
        };
        let mut rows = vec![Nav::Heading(name.into())];
        let mut last = 0;
        for section in app.settings_sections(&core.server) {
            if community && section == SettingsSection::AutoMod {
                continue;
            }
            let (group, heading) = section_group(section);
            if last < APPS && group > APPS {
                last = group_starts(&mut rows, last, (APPS, "Apps"));
            }
            if last == APPS && group > APPS {
                rows.push(app_directory());
            }
            last = group_starts(&mut rows, last, (group, heading));
            let (mut label, icon) = section_look(section);
            if section == SettingsSection::Community && !community {
                label = "Enable Community";
            }
            rows.push(Nav::Page {
                label: tr(label).into(),
                icon,
                selected: shown == section,
                danger: false,
                press: message(Event::Section(section)),
            });
        }
        // Nothing follows the Apps when this account may do no more.
        if last <= APPS {
            last = group_starts(&mut rows, last, (APPS, "Apps"));
            rows.push(app_directory());
        }
        if app.may_give_up(&core.server) {
            if last != LAST_GROUP {
                rows.push(Nav::Line);
            }
            rows.push(Nav::Page {
                label: tr("Delete Server").into(),
                icon: Icon::Trash,
                selected: false,
                danger: true,
                press: message(Event::DeleteServer),
            });
        }
        rows
    }
}

/// [`View::unsent`], for a channel's settings too.
pub(crate) fn unsent<'a>(cx: Ctx<'a>, why: &str, retry: Message) -> Element<'a, Message> {
    let look = cx.look;
    let theme = look.theme;
    container(
        column![
            look.glyph(Icon::TriangleAlert, 24, theme.danger_text),
            text(backcord_iced_kit::i18n::t(why))
                .size(14)
                .color(theme.text)
                .align_x(Alignment::Center),
            action(theme, tr("Try Again"), Kind::Plain, Some(retry)).small(),
        ]
        .spacing(12)
        .align_x(Alignment::Center),
    )
    .padding(40)
    .center_x(Length::Fill)
    .into()
}

/// Starts `group` of the column, under its line and heading, unless it's the
/// `last` one, and gives it back.
fn group_starts(
    rows: &mut Vec<Nav<'_, Message>>,
    last: u8,
    (group, heading): (u8, &'static str),
) -> u8 {
    if group != last {
        rows.push(Nav::Line);
        if !heading.is_empty() {
            rows.push(Nav::Heading(tr(heading).into()));
        }
    }
    group
}

/// App Directory's row, which leaves the settings for it.
fn app_directory<'a>() -> Nav<'a, Message> {
    Nav::Page {
        label: tr("App Directory").into(),
        icon: Icon::Explore,
        selected: false,
        danger: false,
        press: message(Event::AppDirectory),
    }
}

/// The column's group of Integrations and App Directory.
const APPS: u8 = 3;
/// The column's last group: Server Template, Server Backup and Delete Server.
const LAST_GROUP: u8 = 6;

/// The group of the column a page is in, in order, and its heading, if it
/// has one.
fn section_group(section: SettingsSection) -> (u8, &'static str) {
    use SettingsSection as S;
    match section {
        S::Profile | S::ServerTag | S::Engagement | S::BoostPerks => (0, ""),
        S::Emoji | S::Stickers | S::Soundboard | S::Official => (1, "Expression"),
        S::Members | S::Applications | S::Roles | S::Invites | S::Access => (2, "People"),
        S::Webhooks => (APPS, "Apps"),
        S::Safety | S::AuditLog | S::Bans | S::AutoMod | S::ModBoard => (4, "Moderation"),
        S::Community | S::Onboarding | S::Insights | S::WelcomeScreen => (5, ""),
        S::Template | S::Backup => (LAST_GROUP, ""),
    }
}

/// A page's name, in English, and icon in the column.
fn section_look(section: SettingsSection) -> (&'static str, Icon) {
    use SettingsSection as S;
    match section {
        S::Profile => ("Server Profile", Icon::User),
        S::ServerTag => ("Server Tag", Icon::Tag),
        S::Engagement => ("Engagement", Icon::Users),
        S::BoostPerks => ("Boost Perks", Icon::Gem),
        S::Emoji => ("Emoji", Icon::Smile),
        S::Stickers => ("Stickers", Icon::Sticker),
        S::Soundboard => ("Soundboard", Icon::Soundboard),
        S::Official => ("Official Messages", Icon::Forum),
        S::Members => ("Members", Icon::Users),
        S::Applications => ("Member Applications", Icon::UserCheck),
        S::Roles => ("Roles", Icon::Id),
        S::Invites => ("Invites", Icon::UserPlus),
        S::Access => ("Access", Icon::Lock),
        S::Webhooks => ("Integrations", Icon::Puzzle),
        S::Safety => ("Safety Setup", Icon::ShieldUser),
        S::AuditLog => ("Audit Log", Icon::ClipboardList),
        S::Bans => ("Bans", Icon::Ban),
        S::AutoMod => ("AutoMod", Icon::Rules),
        S::Community => ("Community Overview", Icon::Community),
        S::Onboarding => ("Onboarding", Icon::ListNumbered),
        S::Insights => ("Server Insights", Icon::ChartBar),
        S::WelcomeScreen => ("Welcome Screen", Icon::UserNew),
        S::Template => ("Server Template", Icon::ServerGrid),
        S::ModBoard => ("Moderator Board", Icon::Shield),
        S::Backup => ("Server Backup", Icon::Download),
    }
}

/// What a picture's file dialog is opened for: the server, and its role or
/// webhook open then, by their ids.
pub type PictureFor = (String, Option<String>);

fn picture_for(state: &AppState) -> Option<PictureFor> {
    let settings = state.server_settings.as_ref()?;
    let open = match &settings.page {
        Some(SettingsPage::Roles(page)) => page.open.as_ref().map(|role| role.id.clone()),
        Some(SettingsPage::Webhooks(page)) => page.open.as_ref().map(|hook| hook.id.clone()),
        _ => None,
    };
    Some((settings.server.clone(), open))
}

/// The system's file dialog for one of the server's pictures, which goes
/// `to` what was open.
fn pick(kind: ServerPicture, to: PictureFor) -> Task<Message> {
    Task::perform(
        async move {
            crate::file_dialog::new()
                .set_title(match kind {
                    ServerPicture::Icon => backcord_iced_kit::i18n::tr("Change Server Icon"),
                    ServerPicture::Banner => backcord_iced_kit::i18n::tr("Upload Server Banner"),
                    ServerPicture::Splash => {
                        backcord_iced_kit::i18n::tr("Upload Invite Background")
                    }
                    ServerPicture::RoleIcon => backcord_iced_kit::i18n::tr("Choose Role Icon"),
                    ServerPicture::Webhook => backcord_iced_kit::i18n::tr("Choose an avatar"),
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
            Some(path) => message(Event::Picked(kind, to, path)),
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
