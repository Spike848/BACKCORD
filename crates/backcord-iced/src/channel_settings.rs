//! A Discord channel's or category's settings: on the settings frame
//! (`sheet.rs`), the channel's name over Overview and Permissions, with
//! Delete Channel (or Category) after a line where the channel's menu
//! offers it; Overview's name, a text channel's topic, slowmode, content
//! visibility, Announcement Channel and Hide After Inactivity, a voice
//! channel's bitrate, video quality, user limit and region; Permissions'
//! sync with its category, Private Channel, and the overwrites beside the
//! chosen one's permissions, each denied, left to the roles or allowed.
//! Discord's bar saves the page's draft, and leaving with changes shakes it
//! instead.
//!
//! What it holds and may change is the core's (`ChannelSettingsScreen`,
//! opened by `Action::OpenChannelSettings` from the channel's or the
//! category's menu); the screen keeps only its own while it's open
//! ([`Screen`]: the bar's shake, whether Add's search had the keys) and
//! lets go of it when the settings close.

mod copy_rights;

use crate::widgets::scroll_view;
use backcord_core::{
    application::{
        ARCHIVE_AFTER, Action, BITRATE_FLOOR, ChannelInput, ChannelSection, ChannelSettingsScreen,
        CopyRightsInput, DEFAULT_ARCHIVE_AFTER, ForumSort, ForumTagsInput, LEAVE_TRIES,
        OverwriteConfirm, OverwriteState, Overwrites, REQUIRE_TAG, SLOWMODES, SPOILER_CHANNEL,
        USER_LIMIT_MOST, WebhookInput, WebhooksPage, channel_groups, channel_permission,
    },
    chat::{ChannelKind, ChannelOverwrite, ChannelSettings, ForumDefaults, RoleMember, ServerRole},
};
use iced::{
    Alignment, Element, Length, Padding, Task,
    widget::{Space, button, column, container, operation, row, text},
};

use crate::{
    app::Message,
    controls::{self, Kind, action},
    ctx::{Ctx, Cx, Focus, Request},
    elide::elide,
    field::{self, Draft},
    fonts::{BOLD, SEMIBOLD},
    form::{self, Tri},
    pictures::Icon,
    server_settings::{
        people::{invite_headings, invite_row},
        roles::role_colour,
        webhooks::Hooks,
    },
    sheet::{Nav, sheet},
    slot::{Closes, Slot, Why},
    style::rounded,
};

/// How long Copy Webhook URL says it copied.
const COPIED_FOR: std::time::Duration = std::time::Duration::from_secs(1);
/// The fields' ids.
const NAME: &str = "channel-name";
const TOPIC: &str = "channel-topic";
const ADD_SEARCH: &str = "channel-add-search";
/// A slowmode as Overview names it, in its largest whole unit; one set
/// elsewhere (3 s, 20 s) reads as it is.
fn slowmode_name(seconds: u32) -> String {
    let (count, unit) = match seconds {
        0 => return backcord_iced_kit::i18n::tr("Off").to_owned(),
        _ if seconds.is_multiple_of(3600) => (seconds / 3600, "hour"),
        _ if seconds.is_multiple_of(60) => (seconds / 60, "minute"),
        _ => (seconds, "second"),
    };
    let plural = if count == 1 { "" } else { "s" };
    backcord_iced_kit::i18n::t(format!("{count} {unit}{plural}"))
}

/// Slowmode's choices: Discord's, after the one set when it's another.
fn slowmode_choices(now: u32) -> Vec<u32> {
    let own = (!SLOWMODES.contains(&now)).then_some(now);
    own.into_iter().chain(SLOWMODES).collect()
}

/// Hide After Inactivity's choices as Overview names them, as
/// [`ARCHIVE_AFTER`] lists them.
const ARCHIVE_NAMES: [&str; 4] = ["1 Hour", "24 Hours", "3 Days", "1 Week"];
/// Discord's words for a permission this account can't change.
const NOT_HELD: &str = "You cannot modify this permission because none of your roles have it.";
/// Overview's groups are further apart than a form's.
const OVERVIEW_GAP: f32 = 20.0;
/// The bitrate past which Overview warns of poor connections.
const BITRATE_FAIR: u32 = 64_000;
/// Permissions' list of roles and members, a row of it, its mark.
const OVERWRITES: f32 = 180.0;
const OVERWRITE_HEAD: f32 = 28.0;
const OVERWRITE_ROW: f32 = 32.0;
const OVERWRITE_DOT: f32 = 10.0;
const OVERWRITE_MARK: f32 = 18.0;
/// A window lower than this scrolls Permissions whole.
const LOW: f32 = 640.0;
const ADD_BUTTON: f32 = 28.0;
const ADD_GLYPH: u32 = 16;
/// The dialogs: the question's width, and Add's size and its rows.
const CONFIRM: f32 = 440.0;
const ADD_WIDTH: f32 = 400.0;
const ADD_HEIGHT: f32 = 480.0;
const ADD_ROOM: f32 = 80.0;
const ROLE_ROW: f32 = 36.0;
const MEMBER_ROW: f32 = 40.0;
const MEMBER_AVATAR: f32 = 26.0;

/// The settings' own state while they're open.
#[derive(Default)]
pub struct Screen {
    room: String,
    shake: form::Shake,
    /// Add's search took the keys as it opened.
    adding: bool,
    /// The sidebar's pages, and whether it offers Delete, as they were
    /// while Discord was last online: while it's away the core names no
    /// page, and the sidebar stays as it was.
    sections: Vec<ChannelSection>,
    deletes: bool,
    /// The topic's field, which follows the core's draft.
    topic: Draft,
    /// The open list, at most one.
    open: Option<List>,
    /// The webhook's address just copied, whose button says so.
    copied: Option<String>,
}

/// A list the settings open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    Slowmode,
    /// A forum's new posts' slowmode.
    PostSlowmode,
    Archive,
    Region,
    /// Integrations' channels for the open webhook.
    Webhook,
}

/// What's done in the settings.
#[derive(Clone, Debug)]
pub enum Event {
    Input(ChannelInput),
    /// A list opens or closes.
    List(List),
    Topic(field::Event),
    /// The emoji picker for a forum's default reaction, beside its button.
    PickReaction,
    /// Integrations' Copy Webhook URL.
    CopyWebhook(String),
    /// Its button stops saying so, unless another's was copied since.
    CopiedDone(String),
    /// The bar's shake steps and its red ending.
    Shake(form::ShakeStep),
}

fn shake(step: form::ShakeStep) -> Message {
    Message::ChannelSettings(Event::Shake(step))
}

fn input(input: ChannelInput) -> Message {
    Message::ChannelSettings(Event::Input(input))
}

fn webhook(change: WebhookInput) -> Message {
    input(ChannelInput::Webhook(change))
}

fn copy_webhook(url: String) -> Message {
    Message::ChannelSettings(Event::CopyWebhook(url))
}

fn list(list: List) -> Message {
    Message::ChannelSettings(Event::List(list))
}

/// The tri-state's choice for a permission's state, and back.
fn tri(state: OverwriteState) -> Tri {
    match state {
        OverwriteState::Deny => Tri::Deny,
        OverwriteState::Neutral => Tri::Pass,
        OverwriteState::Allow => Tri::Allow,
    }
}

fn overwrite_state(tri: Tri) -> OverwriteState {
    match tri {
        Tri::Deny => OverwriteState::Deny,
        Tri::Pass => OverwriteState::Neutral,
        Tri::Allow => OverwriteState::Allow,
    }
}

impl Screen {
    /// The settings open on `room`: the composer lets go of the keys
    /// under them.
    fn open(room: String, cx: &mut Cx<'_>) -> Self {
        cx.request(Request::Focus(Focus::Nobody));
        Self {
            room,
            ..Self::default()
        }
    }

    /// Takes in the core's settings: the sidebar's pages while Discord is
    /// online, the topic's field after Reset, the bar shakes when leaving
    /// was refused, and Add's search takes the keys as it opens.
    fn sync(
        &mut self,
        core: &ChannelSettingsScreen,
        app: &backcord_core::application::Application,
    ) -> Task<Message> {
        if app.state.discord_online {
            let sections = app.channel_sections(&core.room);
            if self.sections != sections {
                self.sections = sections;
            }
            self.deletes = app.may_delete_channel(&core.room);
        }
        if let Some((_, draft)) = &core.overview
            && self.topic.text() != draft.topic
        {
            self.topic.reset(&draft.topic);
        }
        let adding = core.permissions.adding.is_some();
        let mut tasks = vec![];
        if self.adding != adding {
            self.adding = adding;
            if adding {
                tasks.push(operation::focus(iced::widget::Id::new(ADD_SEARCH)));
            }
        }
        tasks.push(self.shake.start(core.nudge, shake));
        Task::batch(tasks)
    }

    pub fn update(&mut self, event: Event, cx: &mut Cx<'_>) -> Task<Message> {
        match event {
            Event::List(list) => {
                self.open = (self.open != Some(list)).then_some(list);
                Task::none()
            }
            Event::Topic(event) => {
                if let field::Event::Edited(text, _) = event {
                    cx.dispatch(Action::ChannelSettings(ChannelInput::Topic(text)));
                }
                Task::none()
            }
            // The window opens the picker, before it gets here.
            Event::PickReaction => Task::none(),
            Event::CopyWebhook(url) => {
                self.copied = Some(url.clone());
                let done = Message::ChannelSettings(Event::CopiedDone(url.clone()));
                Task::batch([crate::copy_secret(url), crate::after(COPIED_FOR, done)])
            }
            Event::CopiedDone(url) => {
                self.copied.take_if(|copied| *copied == url);
                Task::none()
            }
            Event::Input(input) => {
                self.open = None;
                let page = matches!(input, ChannelInput::Section(_));
                // The core refuses a switch while there are changes, and
                // shakes the bar instead: the page keeps its place then.
                let nudge = |cx: &Cx<'_>| {
                    cx.state()
                        .channel_settings
                        .as_ref()
                        .map(|screen| screen.nudge)
                };
                let before = nudge(cx);
                cx.dispatch(Action::ChannelSettings(input));
                if page && nudge(cx) == before {
                    return operation::snap_to(
                        iced::widget::Id::new(crate::sheet::PAGE),
                        iced::widget::scrollable::RelativeOffset::START,
                    );
                }
                Task::none()
            }
            Event::Shake(step) => self.shake.step(step, shake),
        }
    }

    /// Escape in the settings: an open list closes, Add's picker, then the
    /// question, then the settings (unless they have changes, which shakes
    /// the bar).
    pub fn escape(&mut self, cx: &mut Cx<'_>) -> Task<Message> {
        if self.open.take().is_some() {
            return Task::none();
        }
        let Some(core) = cx.state().channel_settings.as_ref() else {
            return Task::none();
        };
        let deleting = core.webhooks.as_ref().is_some_and(|page| page.deleting);
        let close = if deleting {
            ChannelInput::Webhook(WebhookInput::Cancel)
        } else if core.permissions.copying.is_some() {
            ChannelInput::Copy(CopyRightsInput::Close)
        } else if core.permissions.adding.is_some() {
            ChannelInput::Adding(false)
        } else if core.permissions.confirm.is_some() {
            ChannelInput::Cancel
        } else {
            ChannelInput::Close
        };
        self.update(Event::Input(close), cx)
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
/// another channel), closed as they close.
pub fn follow(slot: &mut Slot<Screen>, cx: &mut Cx<'_>) -> Task<Message> {
    let key = cx
        .state()
        .channel_settings
        .as_ref()
        .map(|core| core.room.clone());
    let Some(screen) = slot.follow(key, cx, |screen, room| screen.room == *room, Screen::open)
    else {
        return Task::none();
    };
    match cx.state().channel_settings.as_ref() {
        Some(core) => screen.sync(core, &cx.client.app),
        None => Task::none(),
    }
}

/// The avatars Permissions' and Add's members and the channel's webhooks
/// show, and a forum's custom default reaction.
pub fn pictures(state: &backcord_core::application::AppState) -> impl Iterator<Item = String> + '_ {
    let core = state.channel_settings.as_ref();
    let webhooks = core
        .and_then(|core| core.webhooks.as_ref())
        .into_iter()
        .flat_map(|page| &page.webhooks)
        .map(|hook| hook.avatar.clone());
    let tags = core
        .and_then(|core| core.tags.as_ref())
        .into_iter()
        .flat_map(|editor| &editor.tags)
        .filter_map(|tag| tag.shown.as_ref()?.picture.clone());
    let reaction = core
        .and_then(|core| core.overview.as_ref()?.1.forum.as_ref()?.reaction.as_ref())
        .and_then(|emoji| emoji.shown.picture.clone());
    let named = core
        .filter(|core| core.section == ChannelSection::Permissions)
        .into_iter()
        .flat_map(|core| &core.permissions.names)
        .map(|member| member.avatar.clone());
    core.and_then(|core| core.permissions.adding.as_ref())
        .into_iter()
        .flat_map(|adding| &adding.found)
        .map(|member| member.avatar.clone())
        .chain(named)
        .chain(webhooks)
        .chain(reaction)
        .chain(tags)
        .filter(|url| !url.is_empty())
}

/// The settings over the dimmed window, with what's open over them.
pub fn view<'a>(screen: &'a Screen, cx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let core = cx.state.channel_settings.as_ref()?;
    Some(View { s: screen, cx }.view(core))
}

/// The settings' state and what they read, as their parts draw them.
#[derive(Clone, Copy)]
struct View<'a> {
    s: &'a Screen,
    cx: Ctx<'a>,
}

impl<'a> View<'a> {
    /// The channel as its settings name it: a text channel with its `#`.
    fn channel_label(self, core: &ChannelSettingsScreen) -> String {
        let title = self.cx.app.channel_title(&core.room);
        if core.kind == ChannelKind::Text {
            format!("#{title}")
        } else {
            title
        }
    }

    /// Whether the window is too low for Permissions' lists to scroll on
    /// their own under what's over them: the page scrolls whole.
    fn low(self) -> bool {
        self.cx.look.window.height < LOW
    }

    /// The settings over the dimmed window, with what's open over them.
    fn view(self, core: &'a ChannelSettingsScreen) -> Element<'a, Message> {
        let screen = self.s;
        let theme = self.cx.look.theme;
        let app = &self.cx.app;
        let label = self.channel_label(core);
        let mut nav = vec![Nav::Heading(label.to_uppercase().into())];
        for &section in &screen.sections {
            let (words, icon) = match section {
                ChannelSection::Overview => (backcord_iced_kit::i18n::tr("Overview"), Icon::Pencil),
                ChannelSection::Permissions => {
                    (backcord_iced_kit::i18n::tr("Permissions"), Icon::Shield)
                }
                ChannelSection::Invites => (backcord_iced_kit::i18n::tr("Invites"), Icon::UserPlus),
                ChannelSection::Integrations => {
                    (backcord_iced_kit::i18n::tr("Integrations"), Icon::Puzzle)
                }
            };
            nav.push(Nav::Page {
                label: words.into(),
                icon,
                selected: core.section == section,
                danger: false,
                press: input(ChannelInput::Section(section)),
            });
        }
        // Delete last, after a line, as Discord's sidebar has it.
        if screen.deletes {
            nav.push(Nav::Line);
            nav.push(Nav::Page {
                label: if core.kind == ChannelKind::Category {
                    backcord_iced_kit::i18n::tr("Delete Category")
                } else {
                    backcord_iced_kit::i18n::tr("Delete Channel")
                }
                .into(),
                icon: Icon::Trash,
                selected: false,
                danger: true,
                press: input(ChannelInput::Delete),
            });
        }
        let loading = core.section == ChannelSection::Overview
            && core.overview.is_none()
            && core.error.is_none();
        let permissions = !loading && core.section == ChannelSection::Permissions;
        let listing = matches!(
            core.section,
            ChannelSection::Invites | ChannelSection::Integrations
        );
        // What Discord didn't send, which isn't an empty list.
        let unsent = core.error.as_ref().filter(|_| core.unsent());
        let low = self.low();
        let mut page = column![].spacing(form::GAP).width(Length::Fill);
        if let Some(why) = unsent {
            let again = input(ChannelInput::Section(core.section));
            page = page.push(crate::server_settings::unsent(self.cx, why, again));
        } else if loading {
            page = page.push(form::coming(
                theme,
                backcord_iced_kit::i18n::tr("Loading..."),
            ));
        } else if permissions {
            page = page.push(self.channel_permissions(core));
        } else if core.section == ChannelSection::Invites {
            page = page.push(self.channel_invites(core));
        } else if core.section == ChannelSection::Integrations {
            page = page.push(self.channel_webhooks(core));
        } else {
            page = page.push(self.channel_overview(core));
        }
        if let Some(problem) = core.problem() {
            page = page.push(form::error(theme, backcord_iced_kit::i18n::t(problem)));
        }
        if let Some(error) = core.error.as_ref().filter(|_| unsent.is_none()) {
            page = page.push(form::error(theme, backcord_iced_kit::i18n::t(error)));
        }
        let bar = (core.changed() || core.saving).then(|| {
            form::Unsaved {
                pad: 12.0,
                radius: crate::sheet::BAR_RADIUS,
                saving: core.saving,
                may_reset: true,
                may_save: core.ready() && app.state.discord_online,
                shake: screen.shake,
                undo: input(ChannelInput::Undo),
                save: input(ChannelInput::Save),
                // The next try leaves without the changes.
                hint: (core.refused >= LEAVE_TRIES).then(|| {
                    backcord_iced_kit::i18n::tr(
                        "Press Esc again to leave without saving the changes.",
                    )
                }),
            }
            .view(theme)
        });
        let frame = sheet(
            nav,
            page,
            input(ChannelInput::Close),
            backcord_iced_kit::i18n::tr("Channel settings"),
        )
        .bar(bar)
        .fill((permissions && !low) || listing)
        .view(self.cx.look);
        let mut layers = iced::widget::stack![frame];
        if let Some(dialog) = core
            .webhooks
            .as_ref()
            .filter(|_| core.section == ChannelSection::Integrations)
            .and_then(|page| self.hooks(core, page).delete_dialog())
        {
            layers = layers.push(dialog);
        }
        if let Some(confirm) = &core.permissions.confirm {
            layers = layers.push(self.overwrite_confirm(core, confirm, label));
        }
        if core.permissions.adding.is_some() {
            layers = layers.push(self.add_overwrite(core));
        }
        if let Some(copying) = &core.permissions.copying {
            layers = layers.push(self.copy_rights(core, copying, self.channel_label(core)));
        }
        layers.into()
    }

    /// Invites: the channel's invites as a server's Invites lists them,
    /// each revoked by its X.
    fn channel_invites(self, core: &'a ChannelSettingsScreen) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut parts = column![
            form::headline(theme, backcord_iced_kit::i18n::tr("Invites")),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "Here's a list of all active invite links. You can revoke any one."
                ),
            ),
        ]
        .spacing(form::GAP)
        .height(Length::Fill);
        let Some(invites) = &core.invites else {
            return parts
                .push(form::coming(
                    theme,
                    backcord_iced_kit::i18n::tr("Loading..."),
                ))
                .into();
        };
        if invites.is_empty() {
            return parts
                .push(form::heading(
                    theme,
                    backcord_iced_kit::i18n::tr("NO ACTIVE INVITE LINKS"),
                ))
                .into();
        }
        let roles = self.cx.app.server_roles(&core.server);
        let list = column(invites.iter().map(|listed| {
            invite_row(
                self.cx,
                listed,
                &roles,
                1.0,
                input(ChannelInput::Revoke(listed.code.clone())),
            )
        }))
        .width(Length::Fill);
        parts = parts
            .push(invite_headings(self.cx.look))
            .push(scroll_view(list).height(Length::Fill));
        parts.into()
    }

    /// Integrations: the channel's webhooks, as a server's Webhooks lists
    /// them, a new one posting in this channel.
    fn channel_webhooks(self, core: &'a ChannelSettingsScreen) -> Element<'a, Message> {
        match &core.webhooks {
            Some(page) => self.hooks(core, page).view(),
            None => form::coming(
                self.cx.look.theme,
                backcord_iced_kit::i18n::tr("Loading..."),
            ),
        }
    }

    /// The channel's webhooks as [`Hooks`] shows them: any of the server's
    /// text channels to move one to.
    fn hooks(self, core: &'a ChannelSettingsScreen, page: &'a WebhooksPage) -> Hooks<'a> {
        Hooks {
            cx: self.cx,
            page,
            guild: &core.server,
            channels: self.cx.app.webhook_channels(&core.server),
            input: webhook,
            copy: copy_webhook,
            channel_list: || list(List::Webhook),
            open: self.s.open == Some(List::Webhook),
            copied: self.s.copied.as_deref(),
            server: false,
        }
    }

    /// Overview, in Discord's order: the name, a text channel's topic, its or
    /// a voice channel's slowmode and content visibility, Announcement
    /// Channel and Hide After Inactivity, then a voice channel's own.
    fn channel_overview(self, core: &'a ChannelSettingsScreen) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let Some((_, draft)) = &core.overview else {
            return Space::new().into();
        };
        let ready = !core.saving;
        let category = core.kind == ChannelKind::Category;
        let mut parts = vec![
            form::headline(theme, backcord_iced_kit::i18n::tr("Overview")),
            form::group([
                form::heading(
                    theme,
                    if category {
                        backcord_iced_kit::i18n::tr("CATEGORY NAME")
                    } else {
                        backcord_iced_kit::i18n::tr("CHANNEL NAME")
                    },
                ),
                form::entry(theme, NAME, "", &draft.name)
                    .on_input_maybe(ready.then_some(|text| input(ChannelInput::Name(text))))
                    .into(),
            ]),
        ];
        let text = core.kind == ChannelKind::Text;
        if text {
            let left = backcord_core::application::topic_limit(draft.forum.is_some()) as i64
                - draft.topic.chars().count() as i64;
            parts.push(form::group([
                form::heading(
                    theme,
                    if draft.forum.is_some() {
                        backcord_iced_kit::i18n::tr("POST GUIDELINES")
                    } else {
                        backcord_iced_kit::i18n::tr("CHANNEL TOPIC")
                    },
                ),
                form::area(
                    theme,
                    &self.s.topic,
                    TOPIC,
                    if draft.forum.is_some() {
                        backcord_iced_kit::i18n::tr(
                            "Say what makes a good post here. It shows to whoever writes one.",
                        )
                    } else {
                        backcord_iced_kit::i18n::tr("Let everyone know how to use this channel!")
                    },
                    left,
                    ready,
                    |event| Message::ChannelSettings(Event::Topic(event)),
                ),
            ]));
        }
        if text || core.voice {
            parts.extend([self.slowmode(draft, ready), self.visibility(draft, ready)]);
        }
        if let Some(forum) = &draft.forum {
            parts.extend(self.forum_overview(core, draft, forum, ready));
        }
        if text {
            if draft.announcement.is_some() && self.cx.app.may_announce(&core.room) {
                parts.push(self.announcement(draft.announcement == Some(true), ready));
            }
            parts.push(self.archive(draft, ready));
        }
        if core.voice {
            parts.push(form::rule(theme));
            parts.extend(self.voice_overview(core, draft, ready));
        }
        column(parts)
            .spacing(OVERVIEW_GAP)
            .width(Length::Fill)
            .into()
    }

    /// Slowmode's list, over what it does.
    fn slowmode(self, draft: &ChannelSettings, ready: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let choices = slowmode_choices(draft.slowmode);
        form::group([
            form::heading(theme, backcord_iced_kit::i18n::tr("SLOWMODE")),
            form::dropdown(
                choices.iter().copied().map(slowmode_name).collect(),
                choices.iter().position(|step| *step == draft.slowmode),
                self.s.open == Some(List::Slowmode),
                list(List::Slowmode),
                move |at| input(ChannelInput::Slowmode(choices[at])),
            )
            .enabled(ready)
            .view(self.cx.look),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "Members will be restricted to sending one message and creating one thread per this interval, unless they have the Bypass Slowmode permission.",
                ),
            ),
        ])
    }

    /// Content Visibility: always visible, a spoiler or age-restricted.
    fn visibility(self, draft: &ChannelSettings, ready: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let choices = [
            ("Default", "Channel content is always visible."),
            ("Spoiler Channel", "Mark this channel as containing spoilers, so that plot twists, heavy topics, or other sensitive discussions are hidden until users choose to view."),
            ("Age-Restricted Channel", "Users will need to confirm they are of over the legal age to view in the content in this channel. Age-restricted channels are exempt from the explicit content filter."),
        ]
        .map(|(title, description)| form::Choice {
            title: backcord_iced_kit::i18n::tr(title).into(),
            description: backcord_iced_kit::i18n::tr(description).into(),
            colour: None,
            offered: true,
        });
        let chosen = if draft.nsfw {
            2
        } else {
            usize::from(draft.flags & SPOILER_CHANNEL != 0)
        };
        form::group([
            form::heading(theme, backcord_iced_kit::i18n::tr("CONTENT VISIBILITY")),
            form::options(theme, choices.into(), Some(chosen), ready, |at| {
                input(ChannelInput::Visibility {
                    spoiler: at == 1,
                    nsfw: at == 2,
                })
            }),
        ])
    }

    /// A forum's tags: Edit Tags, or once pressed its fields, which save on
    /// their own.
    fn forum_tags(self, core: &'a ChannelSettingsScreen) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let press = |input: ForumTagsInput| Message::Forum(crate::forum::Event::Tags(input));
        let heading = form::heading(theme, backcord_iced_kit::i18n::tr("TAGS"));
        let Some(editor) = &core.tags else {
            let may = self.cx.app.may_edit_forum_tags(&core.room);
            let edit = action(
                theme,
                backcord_iced_kit::i18n::tr("Edit Tags"),
                Kind::Plain,
                may.then(|| press(ForumTagsInput::Open)),
            )
            .small();
            return form::group([heading, edit.into()]);
        };
        let close = action(
            theme,
            backcord_iced_kit::i18n::tr("Close"),
            Kind::Ghost,
            Some(press(ForumTagsInput::Close)),
        )
        .small();
        form::group([
            row![container(heading).width(Length::Fill), close]
                .align_y(Alignment::Center)
                .into(),
            crate::forum::tags_fields(self.cx, editor),
        ])
    }

    /// What a forum chooses for its posts: the slowmode in new ones, the
    /// emoji they offer to react with, whether each takes a tag, and how they
    /// sort and show until the person looking chooses.
    fn forum_overview(
        self,
        core: &'a ChannelSettingsScreen,
        draft: &ChannelSettings,
        forum: &'a ForumDefaults,
        ready: bool,
    ) -> Vec<Element<'a, Message>> {
        let look = self.cx.look;
        let theme = look.theme;
        let slowmodes = slowmode_choices(forum.post_slowmode);
        let choices = |names: [&'static str; 2]| -> Vec<form::Choice<'a>> {
            names
                .map(|name| form::Choice {
                    title: backcord_iced_kit::i18n::tr(name).into(),
                    description: "".into(),
                    colour: None,
                    offered: true,
                })
                .into()
        };
        let mut reaction = row![].spacing(form::TIGHT).align_y(Alignment::Center);
        if let Some(emoji) = &forum.reaction {
            reaction = reaction.push(crate::forum::post_emoji(self.cx, &emoji.shown, 24));
        }
        reaction = reaction.push(
            action(
                theme,
                backcord_iced_kit::i18n::tr("Choose Emoji"),
                Kind::Plain,
                ready.then_some(Message::ChannelSettings(Event::PickReaction)),
            )
            .small(),
        );
        if forum.reaction.is_some() {
            reaction = reaction.push(
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Remove"),
                    Kind::Ghost,
                    ready.then(|| input(ChannelInput::PostReaction(None))),
                )
                .small(),
            );
        }
        let requires = draft.flags & REQUIRE_TAG != 0;
        let mut parts = vec![
            form::group([
                form::heading(theme, backcord_iced_kit::i18n::tr("SLOWMODE IN NEW POSTS")),
                form::dropdown(
                    slowmodes.iter().copied().map(slowmode_name).collect(),
                    slowmodes
                        .iter()
                        .position(|step| *step == forum.post_slowmode),
                    self.s.open == Some(List::PostSlowmode),
                    list(List::PostSlowmode),
                    move |at| input(ChannelInput::PostSlowmode(slowmodes[at])),
                )
                .enabled(ready)
                .view(look),
                form::note(
                    theme,
                    backcord_iced_kit::i18n::tr(
                        "How long members wait between messages in a new post. Posts already made keep theirs.",
                    ),
                ),
            ]),
            form::group([
                form::heading(theme, backcord_iced_kit::i18n::tr("DEFAULT REACTION")),
                reaction.into(),
                form::note(
                    theme,
                    backcord_iced_kit::i18n::tr(
                        "Posts without reactions offer this emoji to react with.",
                    ),
                ),
            ]),
            form::switch(
                backcord_iced_kit::i18n::tr("Require tags on posts"),
                requires,
                ready.then(|| input(ChannelInput::RequireTag(!requires))),
            )
            .description(backcord_iced_kit::i18n::tr(
                "Whoever makes a post has to choose at least one tag.",
            ))
            .view(look),
            self.forum_tags(core),
            form::group([
                form::heading(theme, backcord_iced_kit::i18n::tr("DEFAULT SORT ORDER")),
                form::options(
                    theme,
                    choices(["Recent Activity", "Creation Date"]),
                    Some(usize::from(forum.by_creation)),
                    ready,
                    |at| {
                        input(ChannelInput::PostSort(if at == 1 {
                            ForumSort::Creation
                        } else {
                            ForumSort::Activity
                        }))
                    },
                ),
            ]),
        ];
        // A media channel is always a gallery.
        if !forum.media {
            parts.push(form::group([
                form::heading(theme, backcord_iced_kit::i18n::tr("DEFAULT LAYOUT")),
                form::options(
                    theme,
                    choices(["List", "Gallery"]),
                    Some(usize::from(forum.gallery)),
                    ready,
                    |at| input(ChannelInput::PostGallery(at == 1)),
                ),
            ]));
        }
        parts
    }

    /// Announcement Channel's switch, over what it shows of the server.
    fn announcement(self, on: bool, ready: bool) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let raised = theme.raised;
        form::group([
            form::switch(
                backcord_iced_kit::i18n::tr("Announcement Channel"),
                on,
                ready.then(|| input(ChannelInput::Announcement(!on))),
            )
            .description(backcord_iced_kit::i18n::tr(
                "Users can Follow this channel in their own servers. Posts you \"Publish\" from this channel will appear in those servers.",
            ))
            .view(look),
            container(
                row![
                    look.glyph(Icon::CircleInfoFilled, 20, theme.secondary),
                    form::note_in(
                        backcord_iced_kit::i18n::tr("By creating an announcement channel, your server profile will be visible to others outside your server members. You can control Profile privacy in Server Settings > Profile."),
                        theme.secondary,
                    ),
                ]
                .spacing(form::TIGHT)
                .align_y(Alignment::Center),
            )
            .padding(form::TIGHT)
            .width(Length::Fill)
            .style(move |_| rounded(raised, 8))
            .into(),
        ])
    }

    /// Hide After Inactivity's list, over what it does.
    fn archive(self, draft: &ChannelSettings, ready: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let now = match draft.archive_after {
            0 => DEFAULT_ARCHIVE_AFTER,
            chosen => chosen,
        };
        form::group([
            form::heading(theme, backcord_iced_kit::i18n::tr("HIDE AFTER INACTIVITY")),
            form::dropdown(
                ARCHIVE_NAMES
                    .into_iter()
                    .map(|name| backcord_iced_kit::i18n::tr(name).to_owned())
                    .collect(),
                ARCHIVE_AFTER.iter().position(|minutes| *minutes == now),
                self.s.open == Some(List::Archive),
                list(List::Archive),
                |at| input(ChannelInput::ArchiveAfter(ARCHIVE_AFTER[at])),
            )
            .enabled(ready)
            .view(self.cx.look),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "New threads will not show in the channel list after being inactive for the specified duration.",
                ),
            ),
        ])
    }

    /// A voice channel's Bitrate, Video Quality, User Limit and Region
    /// Override, as Discord's Overview has them.
    fn voice_overview(
        self,
        core: &'a ChannelSettingsScreen,
        draft: &'a ChannelSettings,
        ready: bool,
    ) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let limit = draft.user_limit;
        let users = if limit == 0 {
            backcord_iced_kit::i18n::tr("No Limit").to_owned()
        } else {
            let plural = if limit == 1 { "" } else { "s" };
            backcord_iced_kit::i18n::t(format!("{limit} user{plural}"))
        };
        let user_limit = crate::controls::slider("", limit, USER_LIMIT_MOST, |limit| {
            input(ChannelInput::UserLimit(limit))
        })
        .step(1)
        .mark(false)
        .shown(users);
        let most = self.cx.app.bitrate_limit(&core.room);
        let kbps = |bits: u32| bits / 1000;
        let floor = kbps(BITRATE_FLOOR);
        let bitrate = crate::controls::slider(
            "",
            kbps(draft.bitrate).saturating_sub(floor),
            kbps(most).saturating_sub(floor),
            move |kbps| input(ChannelInput::Bitrate((kbps + floor) * 1000)),
        )
        .step(1)
        .mark(false)
        .shown(format!("{}kbps", kbps(draft.bitrate)));
        let qualities = vec![
            form::Choice {
                title: backcord_iced_kit::i18n::tr("Auto").into(),
                description: "".into(),
                colour: None,
                offered: true,
            },
            form::Choice {
                title: "720p".into(),
                description: "".into(),
                colour: None,
                offered: true,
            },
        ];
        let mut regions = vec![backcord_iced_kit::i18n::tr("Automatic").to_owned()];
        regions.extend(core.regions.iter().map(|region| region.name.clone()));
        let chosen = match &draft.region {
            None => Some(0),
            Some(id) => core
                .regions
                .iter()
                .position(|region| region.id == *id)
                .map(|at| at + 1),
        };
        let offered: Vec<Option<String>> = std::iter::once(None)
            .chain(core.regions.iter().map(|region| Some(region.id.clone())))
            .collect();
        let region = form::dropdown(
            regions,
            chosen,
            self.s.open == Some(List::Region),
            list(List::Region),
            move |at| input(ChannelInput::Region(offered.get(at).cloned().flatten())),
        )
        .enabled(ready);
        // One Discord no longer offers, or before its list came.
        let region = match &draft.region {
            Some(id) if chosen.is_none() => region.face(id.clone()),
            _ => region,
        }
        .view(self.cx.look);
        let mut rate = vec![
            form::heading(theme, backcord_iced_kit::i18n::tr("BITRATE")),
            bitrate.view(theme),
        ];
        // Only where the server's limit goes past it.
        if most > BITRATE_FAIR {
            rate.push(form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "ALL THE BITS! Going above 64 kbps may adversely affect people on poor connections.",
                ),
            ));
        }
        vec![
            form::group(rate),
            form::group([
                form::heading(theme, backcord_iced_kit::i18n::tr("VIDEO QUALITY")),
                form::options(
                    theme,
                    qualities,
                    Some(usize::from(draft.video_quality == 2)),
                    ready,
                    |at| input(ChannelInput::VideoQuality(if at == 1 { 2 } else { 1 })),
                ),
                form::note(
                    theme,
                    backcord_iced_kit::i18n::tr(
                        "Sets camera video quality for all channel participants. Choose Auto for optimal performance.",
                    ),
                ),
            ]),
            form::group([
                form::heading(theme, backcord_iced_kit::i18n::tr("USER LIMIT")),
                user_limit.view(theme),
                form::note(
                    theme,
                    backcord_iced_kit::i18n::tr(
                        "Limits the number of users that can connect to this voice channel. Users with the Move Members permission ignore this limit and can move other users into the channel.",
                    ),
                ),
            ]),
            form::group([
                form::heading(theme, backcord_iced_kit::i18n::tr("REGION OVERRIDE")),
                form::note(
                    theme,
                    backcord_iced_kit::i18n::tr(
                        "Anyone in this channel will attempt to connect to the region you set, regardless of where they live. Regions affect voice and video quality. Leave it on Automatic and Discord will figure out what works best.",
                    ),
                ),
                region,
            ]),
        ]
    }

    /// Permissions: the sync notice, Private Channel, and the overwrites
    /// beside the shown one's permissions.
    fn channel_permissions(self, core: &'a ChannelSettingsScreen) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let app = &self.cx.app;
        let room = &core.room;
        let page = &core.permissions;
        let rules = app.overwrite_rules(room);
        let category = core.kind == ChannelKind::Category;
        let voice = core.kind == ChannelKind::Voice;
        let may_edit = app
            .channel_sections(room)
            .contains(&ChannelSection::Permissions);
        let ready = may_edit && !core.saving;
        let low = self.low();
        let fill = if low { Length::Shrink } else { Length::Fill };
        let mut parts = column![
            form::headline(
                theme,
                if category {
                    backcord_iced_kit::i18n::tr("Category Settings")
                } else {
                    backcord_iced_kit::i18n::tr("Channel Permissions")
                }
            ),
            form::note(
                theme,
                if category {
                    backcord_iced_kit::i18n::tr(
                        "Use permissions to customize who can do what in this category.",
                    )
                } else {
                    backcord_iced_kit::i18n::tr(
                        "Use permissions to customize who can do what in this channel.",
                    )
                }
            ),
        ]
        .spacing(form::GAP)
        .height(fill);
        if !category && let Some((_, name)) = app.sync_category(room) {
            let synced = app.synced(room);
            let mut notice = row![
                text(format!(
                    "{}{name}",
                    if synced {
                        backcord_iced_kit::i18n::tr("Permissions synced with category: ")
                    } else {
                        backcord_iced_kit::i18n::tr("Permissions not synced with category: ")
                    }
                ))
                .size(14)
                .color(theme.secondary)
                .width(Length::Fill)
            ]
            .spacing(12)
            .align_y(Alignment::Center);
            if !synced {
                notice = notice.push(action(
                    theme,
                    backcord_iced_kit::i18n::tr("Sync Now"),
                    Kind::Primary,
                    ready.then(|| input(ChannelInput::Sync)),
                ));
            }
            let raised = theme.raised;
            parts = parts.push(
                container(notice)
                    .padding(Padding {
                        top: 10.0,
                        right: 10.0,
                        bottom: 10.0,
                        left: 12.0,
                    })
                    .width(Length::Fill)
                    .style(move |_| rounded(raised, 6)),
            );
        }
        // Discord's private channel takes these from @everyone.
        let access = if voice {
            (1 << 10) | (1 << 20)
        } else {
            1 << 10
        };
        let private = page.private(access);
        let locked = (0..64).any(|bit| access & (1u64 << bit) != 0 && rules.locked(bit));
        let mut switch = form::switch(
            if category {
                backcord_iced_kit::i18n::tr("Private Category")
            } else {
                backcord_iced_kit::i18n::tr("Private Channel")
            },
            private,
            (ready && !locked).then(|| input(ChannelInput::Private(!private))),
        )
        .description(if category {
            backcord_iced_kit::i18n::tr("By making a category private, only select members and roles will be able to view this category. Linked channels in this category will automatically match to this setting.")
        } else if voice {
            backcord_iced_kit::i18n::tr("By making a channel private, only select members and roles will have access to view or connect to this channel.")
        } else {
            backcord_iced_kit::i18n::tr("By making a channel private, only select members and roles will be able to view this channel.")
        });
        if locked {
            switch = switch.locked(backcord_iced_kit::i18n::tr(NOT_HELD));
        }
        let raised = theme.raised;
        parts = parts
            .push(
                container(switch.view(self.cx.look))
                    .padding(14)
                    .width(Length::Fill)
                    .style(move |_| rounded(raised, 8)),
            )
            .push(self.copy_line(ready && !core.changed()))
            .push(form::heading(
                theme,
                backcord_iced_kit::i18n::tr("ADVANCED PERMISSIONS"),
            ));
        let shown = page.shown();
        let everyone = page.is_everyone(&shown);
        let set = move |bit: u32| {
            move |choice: Tri| input(ChannelInput::Set(bit, overwrite_state(choice)))
        };
        let mut list = column![];
        for (heading, bits) in channel_groups(core.kind) {
            list = list.push(
                container(form::heading(
                    theme,
                    backcord_iced_kit::i18n::tr(heading).to_uppercase(),
                ))
                .padding(Padding {
                    top: 12.0,
                    ..Padding::ZERO
                }),
            );
            for &bit in *bits {
                let (title, description) = channel_permission(bit, core.kind, everyone);
                let chose = set(bit);
                let on: Option<&dyn Fn(Tri) -> Message> = ready.then_some(&chose);
                list = list.push(
                    container(form::tri_line(
                        self.cx.look,
                        backcord_iced_kit::i18n::tr(title),
                        backcord_iced_kit::i18n::tr(description),
                        tri(Overwrites::state(&shown, bit)),
                        rules
                            .locked(bit)
                            .then_some(backcord_iced_kit::i18n::tr(NOT_HELD)),
                        on,
                    ))
                    .padding(Padding {
                        top: 4.0,
                        ..Padding::ZERO
                    }),
                );
            }
        }
        let list: Element<'a, Message> = if low {
            list.into()
        } else {
            scroll_view(list).height(Length::Fill).into()
        };
        let mut right = column![list].spacing(form::TIGHT).width(Length::Fill);
        if !everyone {
            right = right.push(action(
                theme,
                backcord_iced_kit::i18n::t(format!("Remove {}", app.overwrite_name(room, &shown))),
                Kind::Danger,
                ready.then(|| input(ChannelInput::Remove)),
            ));
        }
        parts
            .push(
                row![self.overwrite_list(core, ready).width(OVERWRITES), right]
                    .spacing(form::GAP)
                    .height(fill),
            )
            .into()
    }

    /// The roles and members with an overwrite, the shown one lit, under
    /// their heading and Add.
    fn overwrite_list(
        self,
        core: &'a ChannelSettingsScreen,
        ready: bool,
    ) -> iced::widget::Column<'a, Message> {
        let theme = self.cx.look.theme;
        let app = &self.cx.app;
        let page = &core.permissions;
        let roles = app.server_roles(&core.room);
        let head = row![
            text(backcord_iced_kit::i18n::tr("ROLES/MEMBERS"))
                .size(12)
                .font(BOLD)
                .color(theme.muted)
                .width(Length::Fill),
            self.cx
                .look
                .icon_button(
                    Icon::CirclePlus,
                    backcord_iced_kit::i18n::tr("Add a role or member"),
                    ready.then(|| input(ChannelInput::Adding(true)))
                )
                .size(ADD_BUTTON, ADD_GLYPH)
                .fill(iced::Color::TRANSPARENT)
        ]
        .height(OVERWRITE_HEAD)
        .align_y(Alignment::Center);
        let rows = column(app.listed_overwrites().into_iter().map(|overwrite| {
            let name = app.overwrite_name(&core.room, &overwrite);
            let colour = if page.is_everyone(&overwrite) {
                None
            } else {
                role_of(&roles, &overwrite.id).and_then(|role| role.color)
            };
            let person = page.names.iter().find(|known| known.id == overwrite.id);
            self.overwrite_row(
                &overwrite,
                name,
                colour,
                person,
                overwrite.id == page.selected,
            )
        }));
        let rows: Element<'a, Message> = if self.low() {
            rows.into()
        } else {
            scroll_view(rows).height(Length::Fill).into()
        };
        column![head, rows].spacing(4)
    }

    /// A role's or member's row: its colour's dot or the member's avatar,
    /// its name.
    fn overwrite_row(
        self,
        overwrite: &ChannelOverwrite,
        name: String,
        colour: Option<u32>,
        person: Option<&'a RoleMember>,
        selected: bool,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mark: Element<'a, Message> = match person.filter(|_| overwrite.member) {
            Some(person) => self.cx.avatar(
                Some(person.avatar.as_str()).filter(|url| !url.is_empty()),
                &person.name,
                OVERWRITE_MARK,
                OVERWRITE_MARK / 2.0,
                1.0,
            ),
            // Until Discord names them.
            None if overwrite.member => self.cx.look.glyph(Icon::User, 14, theme.muted).into(),
            None => dot(role_colour(colour.unwrap_or(0))),
        };
        let mark = container(mark).center(OVERWRITE_MARK);
        let (active, hover) = (theme.active, theme.hover);
        crate::widgets::press::press(
            name.as_str(),
            crate::widgets::press::Role::Option { chosen: selected },
            theme.text,
            Some(input(ChannelInput::Select(overwrite.id.clone()))),
        )
        .round(4.0, -1.0)
        .wrap(
            button(
                container(
                    row![
                        mark,
                        elide(name).size(14).color(if selected {
                            theme.text
                        } else {
                            theme.secondary
                        })
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .height(Length::Fill)
                .align_y(Alignment::Center)
                .clip(true),
            )
            .padding([0, 8])
            .width(Length::Fill)
            .height(OVERWRITE_ROW)
            .on_press(input(ChannelInput::Select(overwrite.id.clone())))
            .style(controls::lit_style(
                selected.then_some(active),
                if selected { active } else { hover },
                4.0,
            )),
        )
    }

    /// What Permissions asks before removing an overwrite or syncing, or
    /// tells when a change would take a permission from this account.
    fn overwrite_confirm(
        self,
        core: &'a ChannelSettingsScreen,
        confirm: &'a OverwriteConfirm,
        channel: String,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let app = &self.cx.app;
        let category = app
            .sync_category(&core.room)
            .map(|(_, name)| name)
            .unwrap_or_default();
        let (title, question) = match confirm {
            OverwriteConfirm::Remove(id) => {
                let listed = app.listed_overwrites();
                let overwrite = listed
                    .iter()
                    .find(|known| known.id == *id)
                    .cloned()
                    .unwrap_or_else(|| ChannelOverwrite {
                        id: id.clone(),
                        ..Default::default()
                    });
                (
                    backcord_iced_kit::i18n::tr("Delete Permission Settings"),
                    backcord_iced_kit::i18n::t(format!(
                        "Are you sure you want to delete {} permissions? This action cannot be undone.",
                        app.overwrite_name(&core.room, &overwrite)
                    )),
                )
            }
            OverwriteConfirm::Sync => (
                backcord_iced_kit::i18n::tr("Sync permissions?"),
                backcord_iced_kit::i18n::t(format!(
                    "Would you like to sync {channel} permissions with {category}?"
                )),
            ),
            OverwriteConfirm::DenySelf(name) => (
                backcord_iced_kit::i18n::tr("Pretty sure you don't want to do this"),
                backcord_iced_kit::i18n::t(format!(
                    "You cannot deny this permission to {name} because it will deny it to you as well. Allow another role or yourself before trying again."
                )),
            ),
        };
        let cancel = input(ChannelInput::Cancel);
        let mut answers = row![].spacing(form::TIGHT);
        match confirm {
            OverwriteConfirm::DenySelf(_) => {
                answers = answers.push(action(
                    theme,
                    backcord_iced_kit::i18n::tr("Okay"),
                    Kind::Primary,
                    Some(cancel.clone()),
                ));
            }
            OverwriteConfirm::Remove(_) => {
                answers = answers
                    .push(action(
                        theme,
                        backcord_iced_kit::i18n::tr("Cancel"),
                        Kind::Ghost,
                        Some(cancel.clone()),
                    ))
                    .push(action(
                        theme,
                        backcord_iced_kit::i18n::tr("Delete"),
                        Kind::Danger,
                        Some(input(ChannelInput::Confirm)),
                    ));
            }
            OverwriteConfirm::Sync => {
                answers = answers
                    .push(action(
                        theme,
                        backcord_iced_kit::i18n::tr("Keep Current Permissions"),
                        Kind::Ghost,
                        Some(cancel.clone()),
                    ))
                    .push(action(
                        theme,
                        backcord_iced_kit::i18n::tr("Sync Permissions"),
                        Kind::Primary,
                        Some(input(ChannelInput::Confirm)),
                    ));
            }
        }
        let body = column![
            text(title).size(20).font(BOLD).color(theme.text),
            text(question).size(16).color(theme.secondary),
            // One under the other where they don't fit side by side.
            container(answers.wrap().align_x(Alignment::End)).align_right(Length::Fill)
        ]
        .spacing(12)
        .padding(16);
        crate::dialog::panel(theme, body.into(), CONFIRM, None, cancel)
    }

    /// Add's picker: the roles without an overwrite, then the members
    /// found by what's typed; one chosen is added at once.
    fn add_overwrite(self, core: &'a ChannelSettingsScreen) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let app = &self.cx.app;
        let Some(adding) = &core.permissions.adding else {
            return Space::new().into();
        };
        let listed = app.listed_overwrites();
        let free = |id: &str| !listed.iter().any(|known| known.id == id);
        let query = adding.query.trim().to_lowercase();
        let roles: Vec<ServerRole> = app
            .server_roles(&core.room)
            .into_iter()
            .filter(|role| free(&role.id))
            .filter(|role| query.is_empty() || role.name.to_lowercase().contains(&query))
            .collect();
        let members: Vec<&RoleMember> = adding
            .found
            .iter()
            .filter(|member| free(&member.id))
            .collect();
        let mut list = column![];
        if let Some(why) = &adding.failed {
            list = list.push(form::error(theme, backcord_iced_kit::i18n::t(why)));
        } else if roles.is_empty() && members.is_empty() {
            list = list.push(form::note(
                theme,
                backcord_iced_kit::i18n::tr("No results found"),
            ));
        }
        if !roles.is_empty() {
            list = list.push(form::heading(theme, backcord_iced_kit::i18n::tr("ROLES")));
        }
        for role in roles {
            list = list.push(
                self.add_row(
                    role.name.clone(),
                    row![
                        dot(role_colour(role.color.unwrap_or(0))),
                        elide(role.name).size(16).color(theme.text)
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center)
                    .into(),
                    ROLE_ROW,
                    Padding {
                        left: 8.0,
                        ..Padding::ZERO
                    },
                    input(ChannelInput::Add(role.id, None)),
                ),
            );
        }
        if !members.is_empty() {
            list = list.push(form::heading(theme, backcord_iced_kit::i18n::tr("MEMBERS")));
        }
        for member in members {
            let mut names = row![
                crate::elide::elide(member.name.as_str())
                    .size(16)
                    .font(SEMIBOLD)
                    .color(theme.text)
            ]
            // The name first, the username in what it leaves.
            .width(Length::Shrink)
            .spacing(6)
            .align_y(Alignment::Center);
            if let Some(username) = &member.username {
                names = names.push(
                    crate::elide::elide(username.as_str())
                        .size(14)
                        .color(theme.muted),
                );
            }
            list = list.push(
                self.add_row(
                    member.name.clone(),
                    row![
                        self.cx.avatar(
                            Some(member.avatar.as_str()).filter(|url| !url.is_empty()),
                            &member.name,
                            MEMBER_AVATAR,
                            MEMBER_AVATAR / 2.0,
                            1.0,
                        ),
                        container(names.width(Length::Shrink))
                            .width(Length::Fill)
                            .clip(true)
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center)
                    .into(),
                    MEMBER_ROW,
                    Padding {
                        left: 6.0,
                        ..Padding::ZERO
                    },
                    input(ChannelInput::Add(member.id.clone(), Some(member.clone()))),
                ),
            );
        }
        let close = input(ChannelInput::Adding(false));
        let body = column![
            text(backcord_iced_kit::i18n::tr("Add:"))
                .size(20)
                .font(BOLD)
                .color(theme.text),
            controls::field(
                theme,
                ADD_SEARCH,
                backcord_iced_kit::i18n::tr("Role/Member"),
                &adding.query,
                false,
                true
            )
            .size(14)
            .padding([10.9, 12.0])
            .on_input(|text| input(ChannelInput::FindMembers(text))),
            scroll_view(list).height(Length::Fill),
            row![
                Space::new().width(Length::Fill),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Cancel"),
                    Kind::Ghost,
                    Some(close.clone())
                )
            ]
        ]
        .spacing(12)
        .padding(16)
        .height(Length::Fill);
        let height = ADD_HEIGHT.min(self.cx.look.window.height - ADD_ROOM);
        crate::dialog::panel(theme, body.into(), ADD_WIDTH, Some(height), close)
    }

    /// A row of Add's picker, lit under the pointer; `words` name it to a
    /// screen reader.
    fn add_row(
        self,
        words: String,
        face: Element<'a, Message>,
        height: f32,
        padding: Padding,
        press: Message,
    ) -> Element<'a, Message> {
        crate::widgets::press::key_button(
            words,
            self.cx.look.theme.text,
            4.0,
            Some(press.clone()),
            button(
                container(face)
                    .height(Length::Fill)
                    .align_y(Alignment::Center),
            )
            .padding(padding)
            .width(Length::Fill)
            .height(height)
            .on_press(press)
            .style(controls::lit_style(None, self.cx.look.theme.hover, 4.0)),
        )
    }
}

/// A role among the server's, by id.
fn role_of<'a>(roles: &'a [ServerRole], id: &str) -> Option<&'a ServerRole> {
    roles.iter().find(|role| role.id == id)
}

/// A role's colour as a dot.
fn dot<'a>(colour: iced::Color) -> Element<'a, Message> {
    container(Space::new())
        .width(OVERWRITE_DOT)
        .height(OVERWRITE_DOT)
        .style(move |_| rounded(colour, OVERWRITE_DOT / 2.0))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slowmode_set_elsewhere_reads_as_it_is_and_leads_the_choices() {
        assert_eq!(slowmode_name(0), "Off");
        assert_eq!(slowmode_name(20), "20 seconds");
        assert_eq!(slowmode_name(60), "1 minute");
        assert_eq!(slowmode_name(10_800), "3 hours");
        assert_eq!(slowmode_choices(20)[..2], [20, 0]);
        assert_eq!(slowmode_choices(10), SLOWMODES);
    }
}
