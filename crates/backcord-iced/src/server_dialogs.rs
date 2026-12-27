//! The dialogs a Discord server's, category's or channel's menu opens: the
//! invite link, Join a Server and a clicked invite's, and making, copying
//! or deleting a channel or category, which asks before leaving a server or
//! group too, and whether a channel dragged into a category takes its
//! permissions. What each shows and does is the core's (`state.invite`,
//! `state.join`, `state.channel_dialog`, `state.leave`, `state.group_member`,
//! `state.move_sync`);
//! the dialogs keep only what's being chosen or typed in them
//! ([`Dialogs`]), from when the core opens one to when it closes it. Each
//! is drawn in `dialog::dialog`'s frame; Escape or a click outside closes
//! it.

use backcord_core::{
    application::{
        AccessInput, Action, AppState, ChannelAsk, ChannelDialog, FollowAction, INVITE_AGES,
        INVITE_USES, InviteDialog, InvitePerson, PublishAction, StageInput,
    },
    chat::{ChannelKind, ChannelSettings, MemberAnswer},
};
use backcord_iced_kit::{
    i18n::{t, tr},
    widgets::scroll_view,
};
use iced::{
    Alignment, Element, Length, Task,
    keyboard::key,
    widget::{Id, button, column, container, operation, row, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{Message, NOBODY},
    controls::{self, Kind, action},
    ctx::{Ctx, Cx, Focus, Request},
    dialog::buttons,
    elide::elide,
    field::{self, Draft},
    form,
    pictures::Icon,
    server_settings::roles::role_colour,
    style::rounded,
    widgets::press::{Role, key_row},
};

mod call_sound;
mod clean_up;
mod copy_expressions;
mod events;
mod explore;
mod guide;
mod membership;
mod new_server;
mod notifications;
mod quests;
mod stage;

pub use events::{about_pictures, abouts_sync};

/// The dialogs' widths: the invite's and the channel's, and Join a
/// Server's.
const WIDE: f32 = 460.0;
const NARROW: f32 = 440.0;
/// The invite link's box.
const LINK: f32 = 44.0;
/// How tall the invite dialog's list of people is, and how many of each
/// kind it shows at most; the search finds the rest.
const PEOPLE_HEIGHT: f32 = 300.0;
const PEOPLE_SHOWN: usize = 200;
/// How wide the invite link's choices are: the dialog's width inside its
/// padding, so the Italian words fit.
const CHOICES_WIDTH: f32 = WIDE - 40.0;
/// The fields' ids.
const INVITE_SEARCH: &str = "invite-search";
const JOIN_FIELD: &str = "join-invite";
const CHANNEL_FIELD: &str = "channel-name";
const ACCESS_FIELD: &str = "channel-access";
/// How tall a private channel's list of roles and members is, a role's dot
/// and a member's picture in it.
const ACCESS_HEIGHT: f32 = 280.0;
const ACCESS_DOT: f32 = 10.0;
const ACCESS_AVATAR: f32 = 26.0;

/// The choices for a new invite link, as Discord's dialog words them, in
/// the order of `INVITE_AGES` and `INVITE_USES`.
const AGES: [&str; 7] = [
    "30 min", "1 hr", "6 hr", "12 hr", "1 day", "7 days", "Never",
];
const USES: [&str; 7] = ["No limit", "1", "5", "10", "25", "50", "100"];

/// What's being chosen or typed in the open dialogs.
#[derive(Default)]
pub struct Dialogs {
    /// The invite dialog's next link (each an index into its list), and the
    /// link last copied, while it's open.
    invite: Option<InviteChoice>,
    /// Join a Server's field, while it's open.
    join: Option<String>,
    /// The link last looked up from it, whose server shows.
    join_found: Option<String>,
    /// The channel dialog's name and kind, while it's open.
    channel: Option<ChannelDraft>,
    /// Whether the leave dialog showed at the last sync.
    leave_shown: bool,
    /// Whether Explore servers showed at the last sync.
    explore_shown: bool,
    /// Follow's open list: its server's (false) or its channel's (true).
    follow_open: Option<bool>,
    /// Whether the event form's Event Frequency is open, and Notification
    /// Settings' list of channels to add.
    frequency: bool,
    /// The event form's description, which its field edits in place.
    event_about: Draft,
    notify_pick: bool,
    /// An onboarding question's dropdown list is open.
    member_drop: bool,
    /// The call sound form's list of servers is open.
    sound_server_open: bool,
    /// The Events dialog's descriptions laid out, each by its event's id
    /// (none for the form's), with what it was made from.
    abouts: Vec<(String, String, crate::markdown::Body)>,
    /// The picture chosen for a new server's or a group's icon, by its
    /// file, once it's read; none for one that doesn't read.
    icon: Option<(String, iced::advanced::image::Handle)>,
}

struct InviteChoice {
    age: usize,
    uses: usize,
    /// Grant temporary membership, and Invite a Guest.
    temporary: bool,
    guest: bool,
    copied: Option<String>,
    /// What's typed in its search, and whether it shows the choices for a
    /// new link rather than the people.
    search: String,
    editing: bool,
}

struct ChannelDraft {
    name: String,
    kind: ChannelKind,
    /// Whether it picked who sees the channel at the last sync.
    picking: bool,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// The invite's "Joining as": another saved account, by its id, to
    /// switch to and see the invite again with (`join_as`).
    JoinAs(String),
    InviteAge(usize),
    InviteUses(usize),
    InviteTemporary,
    InviteGuest,
    InviteSearch(String),
    /// Edit invite link, or Cancel back from its choices.
    EditInvite,
    InvitePerson(String),
    Copy(String),
    Remake,
    CloseInvite,
    JoinLink(String),
    Find,
    /// Join Server's main button: find the invite, join, or open the form.
    Confirm,
    OpenCaptcha,
    CloseJoin,
    ChannelName(String),
    ChannelType(ChannelKind),
    ChannelAccess(AccessInput),
    /// A group's Change icon: the system's dialog, then the file chosen for
    /// that group's dialog.
    GroupIcon,
    GroupIconPicked(ChannelAsk, Option<String>),
    /// Remove Icon: the group's goes as the dialog is saved.
    GroupIconRemove,
    SaveChannel,
    CloseChannel,
    Leave,
    ToggleSilent,
    CloseLeave,
    /// A group DM owner's Remove From Group or Make Group Owner: do it, or
    /// close the dialog.
    GroupMember,
    CloseGroupMember,
    /// Cancella tutto's dialog: delete, or close it.
    DeleteAll,
    CloseDeleteAll,
    /// Something done in Clean Up Inactive Group DMs.
    CleanUp(backcord_core::application::CleanUpInput),
    CopyExpressions(backcord_core::application::CopyInput),
    /// The moved channel takes its category's permissions (true), keeps
    /// its own (false), or stays where it was (none).
    MoveSync(Option<bool>),
    /// A server's rules and questions: an answer to its form's field, by
    /// index; sending the form; a question's choice, by the question's
    /// index; going to a question; sending the choices; the server in the
    /// browser; closing.
    /// Explore servers: what's searched, an order, joining or opening a
    /// server (by its Discord id), its invite from DISBOARD, more servers,
    /// reading them again, closing.
    ExploreSearch(String),
    ExploreSort(backcord_core::application::ExploreSort),
    ExploreJoin(String),
    ExploreExpand(String),
    ExploreBrowser(String),
    ExploreMore,
    ExploreAgain,
    CloseExplore,
    /// Something done on the Quests page.
    Quest(backcord_core::application::QuestInput),
    /// A video quest's Watch video, at the window's pixels.
    QuestWatch(String),
    /// A reward's code, copied.
    QuestCopy(String),
    MemberField(usize, MemberAnswer),
    SendMemberForm,
    MemberChoice(usize, String),
    /// A dropdown question's list, opened or closed.
    MemberDrop,
    MemberQuestion(usize),
    FinishOnboarding,
    MembershipBrowser,
    CloseMembership,
    /// Withdraw on an application waiting for review: ask, or back; then
    /// take it back.
    AskWithdraw(bool),
    Withdraw,
    /// A Server Guide's channel, by Discord id; closing the guide.
    GuideChannel(String),
    CloseGuide,
    /// A server's Events dialog: what's done in it, choosing a cover
    /// file and the one chosen, and copying an event's link.
    Events(backcord_core::application::EventsAction),
    PickCover,
    /// The event form's description's field.
    About(field::Event),
    /// Open or close the event form's Event Frequency.
    Frequency,
    /// The cover chosen, for the server and the event whose form asked.
    CoverPicked(events::FormOf, Option<String>),
    /// Copies an event's link, or in developer mode its or an
    /// occurrence's id.
    CopyEventLink(String),
    /// Add to Calendar's "Download ICS file" for an event of the open
    /// Events dialog, by its id.
    SaveIcs(String),
    /// Create a server: what's done in it, and choosing its icon.
    NewServer(backcord_core::application::NewServerAction),
    NewServerIcon,
    NewServerIconPicked(Option<String>),
    /// The file chosen for a new server's or a group's icon, read.
    IconRead(String, Option<iced::advanced::image::Handle>),
    /// Publish's question, and Follow's dialog, for an announcement
    /// channel; Follow's server or channel list opening or closing.
    Publish(backcord_core::application::PublishAction),
    Follow(backcord_core::application::FollowAction),
    FollowList(bool),
    /// The question about a channel that can't be dragged: Unpin Channel
    /// or Take Me There (true), or closing it.
    Reorder(bool),
    /// Notification Settings: a change to the server or one of its
    /// channels or categories, by its server or room id; the list of
    /// channels to add opening or closing; one added, by room id; closing.
    Notify(String, backcord_core::chat::NotificationChange),
    NotifyPick,
    NotifyAdd(String),
    CloseNotify,
    /// The call soundboard's Upload a Sound or Edit Sound; its list of
    /// servers opening or closing; Browse for its file.
    CallSound(backcord_core::application::CallSoundInput),
    CallSoundList,
    PickCallSound,
    /// The call's stage: its topic's dialog, and End Stage's question.
    Stage(backcord_core::application::StageInput),
}

fn message(event: Event) -> Message {
    Message::ServerDialog(event)
}

/// One of these dialogs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Which {
    EndEvent,
    StageEnd,
    StageTopic,
    CallSound,
    Events,
    NewServer,
    Reorder,
    Notify,
    Publish,
    Follow,
    MoveSync,
    Leave,
    GroupMember,
    DeleteAll,
    CleanUp,
    CopyExpressions,
    Channel,
    Guide,
    Membership,
    Join,
    Explore,
    Quests,
    Invite,
}

/// The one of these dialogs that shows and takes the keys, if any: the
/// first open, in this order. Whether one is open, the one drawn and the
/// one Escape closes all ask here, so they can't disagree.
fn open(state: &AppState) -> Option<Which> {
    let shown = [
        (state.end_event.is_some(), Which::EndEvent),
        (state.stage.ending, Which::StageEnd),
        (state.stage.editor.is_some(), Which::StageTopic),
        (state.call_sound.is_some(), Which::CallSound),
        (state.events_dialog.is_some(), Which::Events),
        (state.new_server.is_some(), Which::NewServer),
        (state.reorder_ask.is_some(), Which::Reorder),
        (state.notification_settings.is_some(), Which::Notify),
        (state.publish.is_some(), Which::Publish),
        (state.follow.is_some(), Which::Follow),
        (state.move_sync.is_some(), Which::MoveSync),
        (state.leave.is_some(), Which::Leave),
        (state.group_member.is_some(), Which::GroupMember),
        (state.delete_all.is_some(), Which::DeleteAll),
        (state.clean_up.is_some(), Which::CleanUp),
        (state.copy_expressions.is_some(), Which::CopyExpressions),
        (state.channel_dialog.is_some(), Which::Channel),
        (state.server_guide.is_some(), Which::Guide),
        (
            state
                .membership
                .as_ref()
                .is_some_and(|dialog| dialog.shown()),
            Which::Membership,
        ),
        (
            state
                .join
                .as_ref()
                .is_some_and(|join| join.explore.is_none()),
            Which::Join,
        ),
        (state.explore.is_some(), Which::Explore),
        (state.quests.open, Which::Quests),
        (state.invite.is_some(), Which::Invite),
    ];
    shown
        .into_iter()
        .find_map(|(open, which)| open.then_some(which))
}

/// Whether one of these dialogs is open, which takes the keys.
pub fn is_open(state: &AppState) -> bool {
    open(state).is_some()
}

/// The pictures the dialogs show: the server an invite is to, and the
/// people the invite dialog lists.
pub fn pictures(state: &AppState) -> Vec<String> {
    let people = state.invite.iter().flat_map(|invite| {
        invite
            .people
            .iter()
            .filter_map(|person| person.avatar.clone())
            .take(2 * PEOPLE_SHOWN)
    });
    // A group's picture, in its Edit Group dialog.
    let group = state
        .channel_dialog
        .as_ref()
        .and_then(|dialog| match &dialog.ask {
            ChannelAsk::Group(room) => state.rooms.iter().find(|known| &known.id == room),
            _ => None,
        })
        .and_then(|room| room.avatar.clone());
    // The members a private channel being made may take.
    let access = state.channel_dialog.iter().flat_map(|dialog| {
        dialog
            .access
            .members
            .iter()
            .chain(&dialog.access.found)
            .map(|member| member.avatar.clone())
            .filter(|url| !url.is_empty())
    });
    // The icons of the servers Explore servers shows.
    let explored = state.explore.iter().flat_map(|explore| {
        explore
            .shown()
            .into_iter()
            .take(explore::SHOWN)
            .filter_map(|server| server.icon.clone())
            .collect::<Vec<_>>()
    });
    // The emoji and stickers Copy Emoji & Stickers lists.
    let copied = state
        .copy_expressions
        .iter()
        .flat_map(|dialog| dialog.items.iter().map(|item| item.picture.clone()));
    // The icons of the groups Clean Up lists.
    let inactive = state.clean_up.iter().flat_map(|dialog| {
        dialog
            .groups
            .iter()
            .take(clean_up::SHOWN)
            .filter_map(|group| group.avatar.clone())
    });
    // The pictures of a Server Guide's tasks and resource pages.
    let guide = state
        .server_guide
        .iter()
        .filter_map(|dialog| dialog.guide.as_ref())
        .flat_map(|guide| {
            let tasks = guide.actions.iter().map(|task| &task.picture);
            tasks.chain(guide.resources.iter().map(|page| &page.picture))
        })
        .flatten()
        .cloned();
    // The faces of those who sign its welcome.
    let signed = state
        .server_guide
        .iter()
        .filter_map(|dialog| dialog.guide.as_ref())
        .flat_map(|guide| guide.authors.iter().map(|author| author.avatar.clone()))
        .filter(|url| !url.is_empty());
    // A question's custom emoji.
    let emoji = state
        .membership
        .iter()
        .filter_map(|dialog| match dialog.step {
            backcord_core::application::MembershipStep::Question(at) => {
                dialog.gate.as_ref()?.questions.get(at)
            }
            _ => None,
        })
        .flat_map(|question| &question.options)
        .filter_map(|option| option.emoji_picture.clone());
    state
        .join
        .as_ref()
        .and_then(|join| join.preview.as_ref())
        .into_iter()
        .flat_map(|preview| [&preview.icon, &preview.background])
        .flatten()
        .cloned()
        .chain(events::pictures(state))
        .chain(people)
        .chain(group)
        .chain(access)
        .chain(inactive)
        .chain(copied)
        .chain(emoji)
        .chain(guide)
        .chain(signed)
        .chain(explored)
        .chain(state.quests.pictures().map(str::to_owned))
        .collect()
}

impl Dialogs {
    /// Takes in the core's dialogs: what's typed in one starts as it opens
    /// (a copy's name from its channel, Join's field empty) and goes when it
    /// closes. An opening dialog's field takes the keys, else nothing under
    /// it does.
    pub fn sync(&mut self, state: &AppState) -> Task<Message> {
        let local = &mut *self;
        let mut focus = None;
        if state.new_server.is_none() && state.channel_dialog.is_none() {
            local.icon = None;
        }
        match &state.invite {
            Some(invite) if local.invite.is_none() => {
                let index = |list: &[u32], value| {
                    list.iter().position(|known| *known == value).unwrap_or(0)
                };
                local.invite = Some(InviteChoice {
                    age: index(&INVITE_AGES, invite.max_age),
                    uses: index(&INVITE_USES, invite.max_uses),
                    temporary: invite.temporary,
                    guest: invite.guest,
                    copied: None,
                    search: String::new(),
                    editing: false,
                });
                focus = Some(NOBODY);
            }
            Some(_) => {}
            None => local.invite = None,
        }
        if state.explore.is_some() && !local.explore_shown {
            focus = Some(explore::SEARCH);
        }
        local.explore_shown = state.explore.is_some();
        // The description's field follows its form, and is let go of with it.
        let about = events::form_about(state);
        if local.event_about.text() != about {
            local.event_about.reset(about);
        }
        match &state.join {
            Some(join) if local.join.is_none() && join.explore.is_none() => {
                local.join = Some(String::new());
                local.join_found = None;
                focus = Some(if join.from_link { NOBODY } else { JOIN_FIELD });
            }
            Some(_) => {}
            None => local.join = None,
        }
        match &state.channel_dialog {
            Some(asked) if local.channel.is_none() => {
                local.channel = Some(ChannelDraft {
                    name: asked
                        .settings
                        .as_ref()
                        .map(|settings| settings.name.clone())
                        .unwrap_or_default(),
                    kind: asked.kind,
                    picking: false,
                });
                let named = !matches!(asked.ask, ChannelAsk::Delete(_));
                focus = Some(if named { CHANNEL_FIELD } else { NOBODY });
            }
            Some(asked) => {
                // Each step's field takes the keys as it shows.
                if let Some(draft) = &mut local.channel
                    && draft.picking != asked.access.picking
                {
                    draft.picking = asked.access.picking;
                    focus = Some(if draft.picking {
                        ACCESS_FIELD
                    } else {
                        CHANNEL_FIELD
                    });
                }
            }
            None => local.channel = None,
        }
        let asking = state.leave.is_some()
            || state.group_member.is_some()
            || state.delete_all.is_some()
            || state.clean_up.is_some();
        if asking && !local.leave_shown {
            focus = Some(NOBODY);
        }
        local.leave_shown = asking;
        match focus {
            Some(id) => operation::focus(Id::new(id)),
            None => Task::none(),
        }
    }

    pub fn update(&mut self, event: Event, cx: &mut Cx<'_>) -> Task<Message> {
        let local = &mut *self;
        let action = match event {
            Event::InviteAge(age) => {
                if let Some(invite) = &mut local.invite {
                    invite.age = age;
                }
                return Task::none();
            }
            Event::InviteUses(uses) => {
                if let Some(invite) = &mut local.invite {
                    invite.uses = uses;
                }
                return Task::none();
            }
            Event::InviteTemporary => {
                if let Some(invite) = &mut local.invite {
                    invite.temporary = !invite.temporary;
                }
                return Task::none();
            }
            Event::InviteGuest => {
                if let Some(invite) = &mut local.invite {
                    invite.guest = !invite.guest;
                }
                return Task::none();
            }
            Event::Copy(link) => {
                if let Some(invite) = &mut local.invite {
                    invite.copied = Some(link.clone());
                }
                return iced::clipboard::write(link);
            }
            Event::InviteSearch(typed) => {
                if let Some(invite) = &mut local.invite {
                    invite.search = typed;
                }
                return Task::none();
            }
            Event::EditInvite => {
                if let Some(invite) = &mut local.invite {
                    invite.editing = !invite.editing;
                }
                return Task::none();
            }
            Event::InvitePerson(user) => Action::InviteFromDialog(user),
            Event::Remake => {
                let Some(invite) = &mut local.invite else {
                    return Task::none();
                };
                invite.editing = false;
                Action::MakeInvite {
                    max_age: INVITE_AGES[invite.age],
                    max_uses: INVITE_USES[invite.uses],
                    temporary: invite.temporary,
                    guest: invite.guest,
                }
            }
            Event::CloseInvite => Action::CloseInvite,
            Event::JoinLink(link) => {
                local.join = Some(link);
                return Task::none();
            }
            Event::Find => {
                let busy = cx
                    .state()
                    .join
                    .as_ref()
                    .is_some_and(|join| join.resolving || join.joining);
                let link = match &local.join {
                    Some(link) if !busy => link.clone(),
                    _ => return Task::none(),
                };
                cx.dispatch(Action::FindInvite(link.clone()));
                // One that isn't a link leaves the server found before.
                if cx.state().join.as_ref().is_some_and(|join| join.resolving) {
                    local.join_found = Some(link);
                }
                return Task::none();
            }
            Event::Confirm => {
                let Some(join) = cx.state().join.as_ref() else {
                    return Task::none();
                };
                if join.preview.is_some() && !local.other_link() {
                    Action::JoinServer
                } else {
                    return self.update(Event::Find, cx);
                }
            }
            Event::OpenCaptcha => Action::OpenJoinCaptcha,
            Event::ExploreSearch(typed) => Action::ExploreSearch(typed),
            Event::ExploreSort(sort) => Action::ExploreSort(sort),
            Event::ExploreJoin(guild) => Action::ExploreJoin(guild),
            Event::ExploreExpand(guild) => Action::ExploreExpand(guild),
            Event::ExploreBrowser(guild) => Action::ExploreInBrowser(guild),
            Event::ExploreMore => Action::ExploreMore,
            Event::ExploreAgain => Action::ExploreAgain,
            Event::CloseExplore => Action::CloseExplore,
            // Questify remembers the page's sort and filters.
            Event::Quest(
                input @ (backcord_core::application::QuestInput::Sort(_)
                | backcord_core::application::QuestInput::Filter(_)
                | backcord_core::application::QuestInput::ClearFilters),
            ) => {
                cx.dispatch(Action::Quests(input));
                crate::questify::remember_page(cx);
                return Task::none();
            }
            Event::Quest(input) => Action::Quests(input),
            Event::QuestWatch(quest) => {
                let pixels = |side: f32| ((side * cx.scale).round() as u32).max(1);
                Action::Quests(backcord_core::application::QuestInput::Watch {
                    quest,
                    width: pixels(quests::VIDEO.0),
                    height: pixels(quests::VIDEO.1),
                })
            }
            Event::QuestCopy(code) => return iced::clipboard::write(code),
            Event::MemberField(index, answer) => Action::AnswerMemberField { index, answer },
            Event::SendMemberForm => Action::SendMemberForm,
            Event::MemberChoice(question, option) => {
                // A dropdown of one choice closes as it's picked.
                let single = cx
                    .state()
                    .membership
                    .as_ref()
                    .and_then(|dialog| dialog.gate.as_ref())
                    .and_then(|gate| gate.questions.get(question))
                    .is_some_and(|asked| asked.single);
                if single {
                    local.member_drop = false;
                }
                Action::ToggleMemberChoice { question, option }
            }
            Event::MemberDrop => {
                local.member_drop = !local.member_drop;
                return Task::none();
            }
            Event::MemberQuestion(question) => {
                local.member_drop = false;
                Action::MemberQuestion(question)
            }
            Event::FinishOnboarding => {
                // The next step's questions start with their lists shut.
                local.member_drop = false;
                Action::FinishOnboarding
            }
            Event::MembershipBrowser => Action::OpenMembershipInBrowser,
            Event::CloseMembership => {
                local.member_drop = false;
                Action::CloseMembership
            }
            Event::AskWithdraw(ask) => Action::AskWithdraw(ask),
            Event::Withdraw => Action::WithdrawApplication,
            Event::GuideChannel(channel) => Action::GuideChannel(channel),
            Event::CloseGuide => Action::CloseServerGuide,
            Event::CloseJoin => Action::CloseJoin,
            // The root switches accounts (`join_as`).
            Event::JoinAs(_) => return Task::none(),
            Event::ChannelName(name) => {
                if let Some(draft) = &mut local.channel {
                    draft.name = name;
                }
                return Task::none();
            }
            Event::ChannelType(kind) => {
                if let Some(draft) = &mut local.channel {
                    draft.kind = kind;
                }
                return Task::none();
            }
            Event::ChannelAccess(input) => Action::ChannelAccess(input),
            Event::GroupIcon => {
                let Some(dialog) = cx.state().channel_dialog.as_ref() else {
                    return Task::none();
                };
                let ask = dialog.ask.clone();
                return pick_picture(backcord_iced_kit::i18n::tr("Group icon"), move |picked| {
                    message(Event::GroupIconPicked(ask.clone(), picked))
                });
            }
            Event::GroupIconPicked(_, None) => return Task::none(),
            Event::GroupIconRemove => Action::GroupIcon(Some(String::new())),
            Event::GroupIconPicked(ask, Some(path)) => {
                // Another group's dialog may be open by now: it doesn't take
                // the picture.
                let open = cx.state().channel_dialog.as_ref();
                if open.is_none_or(|dialog| dialog.ask != ask) {
                    return Task::none();
                }
                cx.dispatch(Action::GroupIcon(Some(path.clone())));
                local.icon = None;
                return new_server::read_icon(path);
            }
            Event::SaveChannel => {
                // The core ignores a save while one is under way.
                let Some(draft) = &local.channel else {
                    return Task::none();
                };
                Action::SaveChannel {
                    kind: draft.kind,
                    settings: ChannelSettings {
                        name: draft.name.clone(),
                        ..Default::default()
                    },
                }
            }
            Event::CloseChannel => Action::CloseChannelDialog,
            Event::Leave => Action::Leave,
            Event::ToggleSilent => Action::ToggleSilentLeave,
            Event::CloseLeave => Action::CloseLeave,
            Event::GroupMember => Action::AnswerGroupMember,
            Event::CloseGroupMember => Action::CloseGroupMember,
            Event::DeleteAll => Action::DeleteAll,
            Event::CloseDeleteAll => Action::CloseDeleteAll,
            Event::CleanUp(input) => Action::CleanUp(input),
            Event::CopyExpressions(input) => Action::CopyExpressions(input),
            Event::MoveSync(sync) => Action::AnswerMoveSync(sync),
            Event::Publish(action) => Action::Publish(action),
            // Take Me There turns Show All Channels on, where Discord's
            // opens the server's menu to tick it.
            Event::Reorder(true)
                if cx.state().reorder_ask.as_ref().is_some_and(|asked| {
                    asked.refusal == backcord_core::application::ReorderRefusal::FollowsOnly
                }) =>
            {
                let room = cx
                    .state()
                    .reorder_ask
                    .as_ref()
                    .map(|asked| asked.room.clone())
                    .unwrap_or_default();
                cx.dispatch(Action::AnswerReorder(false));
                match backcord_core::discord::parse_room(&room) {
                    Some((guild, _)) => Action::ShowAllChannels {
                        server: backcord_core::discord::server_id(guild),
                        show: true,
                    },
                    None => return Task::none(),
                }
            }
            Event::Reorder(go) => Action::AnswerReorder(go),
            Event::Notify(place, change) => Action::ChangeNotifications { place, change },
            Event::NotifyPick => {
                local.notify_pick = !local.notify_pick;
                return Task::none();
            }
            // Added, it takes the level it follows as its own, as Discord's
            // dialog adds it.
            Event::NotifyAdd(room) => {
                local.notify_pick = false;
                let Some(settings) = cx.client.app.notifications(&room) else {
                    return Task::none();
                };
                Action::ChangeNotifications {
                    place: room,
                    change: backcord_core::chat::NotificationChange::Level(Some(
                        settings.level.unwrap_or(settings.inherited),
                    )),
                }
            }
            Event::CloseNotify => {
                local.notify_pick = false;
                Action::CloseNotificationSettings
            }
            Event::Follow(action) => {
                local.follow_open = None;
                Action::Follow(action)
            }
            Event::CallSound(input) => {
                local.sound_server_open = false;
                Action::CallSound(input)
            }
            Event::CallSoundList => {
                local.sound_server_open = !local.sound_server_open;
                return Task::none();
            }
            Event::PickCallSound => return call_sound::pick_file(),
            Event::FollowList(channel) => {
                local.follow_open = (local.follow_open != Some(channel)).then_some(channel);
                return Task::none();
            }
            Event::Frequency => {
                local.frequency = !local.frequency;
                return Task::none();
            }
            Event::About(event) => match event {
                // The field's own text, which a second key of the same
                // frame may have taken further than the event's.
                field::Event::Edited(..) => {
                    Action::Events(backcord_core::application::EventsAction::Field(
                        backcord_core::application::EventField::Description(
                            local.event_about.text(),
                        ),
                    ))
                }
                _ => return Task::none(),
            },
            Event::Events(action) => {
                local.frequency = false;
                // Its channel isn't one of the kind just chosen, which the
                // picker no longer lists.
                if let backcord_core::application::EventsAction::Field(
                    backcord_core::application::EventField::Kind(kind),
                ) = &action
                    && let Some(room) = events::channel_of_kind(cx.state(), *kind)
                {
                    cx.dispatch(Action::Events(
                        backcord_core::application::EventsAction::Field(
                            backcord_core::application::EventField::Room(room),
                        ),
                    ));
                }
                Action::Events(action)
            }
            Event::PickCover => {
                let Some(form) = events::form_of(cx.state()) else {
                    return Task::none();
                };
                return pick_picture(backcord_iced_kit::i18n::tr("Event cover"), move |picked| {
                    message(Event::CoverPicked(form.clone(), picked))
                });
            }
            Event::CoverPicked(_, None) | Event::NewServerIconPicked(None) => {
                return Task::none();
            }
            Event::CoverPicked(form, Some(path)) => {
                // Another event's form may be open by now.
                if events::form_of(cx.state()) != Some(form) {
                    return Task::none();
                }
                Action::Events(backcord_core::application::EventsAction::Field(
                    backcord_core::application::EventField::Cover(Some(path)),
                ))
            }
            Event::CopyEventLink(link) => return iced::clipboard::write(link),
            Event::SaveIcs(event) => return save_ics(cx, &event),
            Event::NewServer(action) => Action::NewServer(action),
            Event::Stage(input) => Action::StageChannel(input),
            Event::NewServerIcon => {
                return pick_picture(backcord_iced_kit::i18n::tr("Server icon"), |picked| {
                    message(Event::NewServerIconPicked(picked))
                });
            }
            Event::NewServerIconPicked(Some(path)) => {
                cx.dispatch(Action::NewServer(
                    backcord_core::application::NewServerAction::Icon(Some(path.clone())),
                ));
                local.icon = None;
                return new_server::read_icon(path);
            }
            Event::IconRead(path, picture) => {
                // Another may be chosen by now, or the dialog closed.
                let state = cx.state();
                let server = state.new_server.as_ref();
                let group = state.channel_dialog.as_ref();
                let chosen = [
                    server.and_then(|dialog| dialog.icon.as_deref()),
                    group.and_then(|dialog| dialog.icon.as_deref()),
                ];
                if chosen.contains(&Some(path.as_str())) {
                    local.icon = picture.map(|picture| (path, picture));
                }
                return Task::none();
            }
        };
        cx.dispatch(action);
        if !is_open(cx.state()) {
            cx.request(Request::Focus(Focus::Default));
        }
        Task::none()
    }

    /// The picture of the file chosen for an icon, if it's read.
    pub(crate) fn icon_of(&self, path: &str) -> Option<iced::advanced::image::Handle> {
        let (of, picture) = self.icon.as_ref()?;
        (of == path).then(|| picture.clone())
    }

    /// Whether another link was typed since the one whose server shows was
    /// looked up: the button finds that one rather than joining the first.
    fn other_link(&self) -> bool {
        self.join_found
            .as_ref()
            .is_some_and(|found| self.join.as_ref().is_some_and(|typed| typed != found))
    }

    /// Closes the list open in `which`; whether there was one.
    fn shut_list(&mut self, which: Which) -> bool {
        match which {
            Which::Events => std::mem::take(&mut self.frequency),
            Which::Notify => std::mem::take(&mut self.notify_pick),
            Which::CallSound => std::mem::take(&mut self.sound_server_open),
            Which::Membership => std::mem::take(&mut self.member_drop),
            Which::Follow => self.follow_open.take().is_some(),
            _ => false,
        }
    }

    /// The keys while one is open: Escape closes its open list, else the
    /// dialog, and Enter carries out a channel dialog or a leave without a
    /// field.
    pub fn key(&mut self, named: Option<key::Named>, cx: &mut Cx<'_>) -> Task<Message> {
        let state = cx.state();
        let Some(which) = open(state) else {
            return Task::none();
        };
        // An open list closes first, keeping what's typed around it.
        if named == Some(key::Named::Escape) && self.shut_list(which) {
            return Task::none();
        }
        let (close, enter) = match which {
            Which::CallSound => (
                Event::CallSound(backcord_core::application::CallSoundInput::Form(
                    backcord_core::application::SoundInput::Close,
                )),
                None,
            ),
            Which::EndEvent => {
                let end = |choice| {
                    Event::Events(backcord_core::application::EventsAction::EndOnLeave(choice))
                };
                (end(None), Some(end(Some(true))))
            }
            Which::StageEnd => (
                Event::Stage(StageInput::AskEnd(false)),
                Some(Event::Stage(StageInput::End)),
            ),
            // Enter in its field saves it there; twice saves once.
            Which::StageTopic => (
                Event::Stage(StageInput::EditTopic(false)),
                Some(Event::Stage(StageInput::SaveTopic)),
            ),
            Which::Events => (
                Event::Events(backcord_core::application::EventsAction::Close),
                None,
            ),
            Which::NewServer => (
                Event::NewServer(backcord_core::application::NewServerAction::Close),
                None,
            ),
            Which::Reorder => (Event::Reorder(false), Some(Event::Reorder(true))),
            Which::Notify => (Event::CloseNotify, None),
            Which::Publish => (
                Event::Publish(PublishAction::Cancel),
                Some(Event::Publish(PublishAction::Confirm)),
            ),
            Which::Follow => (Event::Follow(FollowAction::Close), None),
            Which::MoveSync => (Event::MoveSync(None), Some(Event::MoveSync(Some(true)))),
            Which::Leave => (Event::CloseLeave, Some(Event::Leave)),
            Which::GroupMember => (Event::CloseGroupMember, Some(Event::GroupMember)),
            Which::DeleteAll => (Event::CloseDeleteAll, Some(Event::DeleteAll)),
            Which::CleanUp => (
                Event::CleanUp(backcord_core::application::CleanUpInput::Close),
                None,
            ),
            Which::CopyExpressions => (
                Event::CopyExpressions(backcord_core::application::CopyInput::Close),
                Some(Event::CopyExpressions(
                    backcord_core::application::CopyInput::Add,
                )),
            ),
            // Enter in the search for who sees it doesn't make it yet.
            Which::Channel => (
                Event::CloseChannel,
                self.channel
                    .as_ref()
                    .is_none_or(|draft| !draft.picking)
                    .then_some(Event::SaveChannel),
            ),
            Which::Guide => (Event::CloseGuide, None),
            Which::Membership => (Event::CloseMembership, None),
            Which::Join => (Event::CloseJoin, None),
            Which::Explore => (Event::CloseExplore, None),
            Which::Quests => (
                Event::Quest(backcord_core::application::QuestInput::Close),
                None,
            ),
            Which::Invite => (Event::CloseInvite, None),
        };
        // A leave or a group member's answer already under way is ignored
        // by the core, so Enter needs no guard of its own here.
        match (named, enter) {
            (Some(key::Named::Escape), _) => self.update(close, cx),
            (Some(key::Named::Enter), Some(enter)) => self.update(enter, cx),
            _ => Task::none(),
        }
    }
}

/// The open one of these dialogs, if any.
pub fn view<'a>(dialogs: &'a Dialogs, cx: Ctx<'a>) -> Option<Element<'a, Message>> {
    View { s: dialogs, cx }.view()
}

/// What's typed in the dialogs and what they read, as their parts draw
/// them.
#[derive(Clone, Copy)]
struct View<'a> {
    s: &'a Dialogs,
    cx: Ctx<'a>,
}

impl<'a> View<'a> {
    fn view(self) -> Option<Element<'a, Message>> {
        match open(self.cx.state)? {
            Which::EndEvent => self.end_event_view(),
            Which::StageEnd => self.stage_end_view(),
            Which::StageTopic => self.stage_topic_view(),
            Which::CallSound => self.call_sound_view(),
            Which::Events => self.events_view(),
            Which::NewServer => self.new_server_view(),
            Which::Reorder => self.reorder_view(),
            Which::Notify => self.notifications_view(),
            Which::Publish => self.publish_view(),
            Which::Follow => self.follow_view(),
            Which::MoveSync => self.move_sync_view(),
            Which::Leave => self.leave_view(),
            Which::GroupMember => self.group_member_view(),
            Which::DeleteAll => self.delete_all_view(),
            Which::CleanUp => self.clean_up_view(),
            Which::CopyExpressions => self.copy_expressions_view(),
            Which::Channel => self.channel_dialog_view(),
            Which::Guide => self.guide_view(),
            Which::Membership => self.membership_view(),
            Which::Join => self.join_server_view(),
            Which::Explore => self.explore_view(),
            Which::Quests => self.quests_view(),
            Which::Invite => self.invite_view(),
        }
    }

    /// The invite dialog, as Discord's: whom it lands in, the people to
    /// send the link to with Invite each, found by the search, then the link
    /// with Copy and how long it lasts; Edit invite link turns it to the
    /// choices for a new one.
    fn invite_view(self) -> Option<Element<'a, Message>> {
        let invite = self.cx.state.invite.as_ref()?;
        let choice = self.s.invite.as_ref()?;
        if choice.editing {
            return Some(self.invite_settings_view(invite, choice));
        }
        let theme = self.cx.look.theme;
        let place = if invite.voice {
            invite.channel.clone()
        } else {
            format!("#{}", invite.channel)
        };
        // A stage's, as Discord's: "Invite friends to Stage".
        let stage = self.cx.state.rooms.iter().any(|room| {
            room.id == invite.room && room.mark.kind == backcord_core::chat::MarkKind::Stage
        });
        // To an Activity, as Discord's "Invite friends to" it: named, and
        // the channel it runs in, in its server.
        let activity = invite.activity.as_deref().map(|application| {
            backcord_core::chat::application_name(application)
                .unwrap_or_else(|| tr("An Activity").to_owned())
        });
        let (title, lands) = match &activity {
            Some(name) => (
                t(format!("Invite friends to {name}")),
                tr("{place} in {server}")
                    .replace("{place}", &place)
                    .replace("{server}", &invite.server),
            ),
            None => (
                if invite.event.is_some() {
                    tr("Invite friends to event").to_owned()
                } else if stage {
                    tr("Invite friends to Stage").to_owned()
                } else {
                    format!("{} {}", tr("Invite friends to"), invite.server)
                },
                format!("{} {place}", tr("Recipients will land in")),
            ),
        };
        let mut body = vec![
            self.cx.look.dialog_head(title, message(Event::CloseInvite)),
            form::note(theme, lands),
            form::field(
                theme,
                INVITE_SEARCH,
                tr("Search for friends"),
                &choice.search,
            )
            .padding([8.0, 10.0])
            .on_input(|typed| message(Event::InviteSearch(typed)))
            .into(),
        ];
        let wanted = choice.search.trim().to_lowercase();
        let found = |person: &&InvitePerson| {
            wanted.is_empty()
                || person.name.to_lowercase().contains(&wanted)
                || person
                    .username
                    .as_deref()
                    .is_some_and(|username| username.to_lowercase().contains(&wanted))
        };
        let mut list = column![].spacing(2);
        let mut any = false;
        for (friends, heading) in [(true, "FRIENDS"), (false, "SERVER MEMBERS")] {
            let mut shown = invite
                .people
                .iter()
                .filter(|person| person.friend == friends)
                .filter(found)
                .take(PEOPLE_SHOWN)
                .peekable();
            if shown.peek().is_none() {
                continue;
            }
            any = true;
            list = list.push(form::heading(theme, tr(heading)));
            for person in shown {
                list = list.push(self.invite_row(invite, person));
            }
        }
        if !any {
            list = list.push(form::note(theme, tr("No one found")));
        }
        body.push(
            container(
                scroll_view(list.padding(iced::Padding {
                    right: 10.0,
                    ..iced::Padding::ZERO
                }))
                .width(Length::Fill),
            )
            .height(PEOPLE_HEIGHT)
            .into(),
        );
        body.extend([
            text(if activity.is_some() {
                tr("Send an activity invite link to a friend")
            } else if invite.event.is_some() {
                tr("Or, send an event invite link to a friend")
            } else if stage {
                tr("Or, send a Stage invite link to a friend")
            } else {
                tr("Or, send a server invite link to a friend")
            })
            .size(16)
            .font(backcord_iced_kit::fonts::BOLD)
            .color(theme.text)
            .width(Length::Fill)
            .into(),
            self.link_box(invite, choice),
        ]);
        if let Some(error) = &invite.error {
            body.push(form::note_in(
                backcord_iced_kit::i18n::t(error),
                theme.danger_text,
            ));
        }
        let edit = button(text(tr("Edit invite link.")).size(14).color(theme.link))
            .padding(0)
            .on_press(message(Event::EditInvite))
            .style(|_, _| button::Style::default())
            .by_keys(tr("Edit invite link."), theme.text);
        let mut note = row![].spacing(4).align_y(Alignment::Center);
        if invite.link.is_some() {
            note = note.push(form::note(
                theme,
                format!("{}{}.", lasts(invite.max_age), works(invite.max_uses)),
            ));
        }
        body.push(
            iced::widget::Column::new()
                .push(note.push(edit).wrap())
                .width(Length::Fill)
                .into(),
        );
        Some(self.cx.look.framed(body, WIDE, message(Event::CloseInvite)))
    }

    /// Someone the invite dialog lists: their picture, name and username,
    /// and Invite, or Sent once it went.
    fn invite_row(
        self,
        invite: &'a InviteDialog,
        person: &'a InvitePerson,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let sent = invite.sent.contains(&person.id);
        // A guest's or temporary member's invite is the link being made.
        let waits = (invite.making || invite.link.is_none()) && (invite.temporary || invite.guest);
        let sending = waits || invite.sending.contains(&person.id);
        let mut words = column![
            crate::elide::elide(person.name.as_str())
                .size(16)
                .font(backcord_iced_kit::fonts::BOLD)
                .color(theme.text),
        ];
        if let Some(username) = &person.username {
            words = words.push(
                crate::elide::elide(username.as_str())
                    .size(12)
                    .color(theme.muted),
            );
        }
        let button_ = action(
            theme,
            if sent { tr("Sent") } else { tr("Invite") },
            Kind::Plain,
            (!sent && !sending).then(|| message(Event::InvitePerson(person.id.clone()))),
        );
        row![
            self.cx
                .avatar(person.avatar.as_deref(), &person.name, 32.0, 16.0, 1.0),
            container(words).width(Length::Fill).clip(true),
            button_,
        ]
        .spacing(10)
        .padding([4, 0])
        .align_y(Alignment::Center)
        .into()
    }

    /// The link with Copy, or Copied once it was.
    fn link_box(self, invite: &'a InviteDialog, choice: &'a InviteChoice) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let link = invite.link.as_deref().unwrap_or_default();
        let copied = !link.is_empty() && choice.copied.as_deref() == Some(link);
        let shown = if invite.making {
            text(tr("Making a link...")).color(theme.muted)
        } else if crate::hide_personal::streaming(self.cx) {
            // Stream Proof: Copy still takes the link.
            text(crate::hide_personal::dots(link)).color(theme.text)
        } else {
            text(link).color(theme.text)
        };
        let sunken = theme.sunken;
        let copy = action(
            theme,
            if copied { tr("Copied") } else { tr("Copy") },
            if copied { Kind::Plain } else { Kind::Primary },
            // While another is made, the one before isn't what's shown.
            (!link.is_empty() && !invite.making).then(|| message(Event::Copy(link.to_owned()))),
        );
        container(
            row![
                container(shown.size(16).wrapping(text::Wrapping::None))
                    .width(Length::Fill)
                    .clip(true),
                copy
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding(iced::Padding {
            left: 12.0,
            right: 4.0,
            ..iced::Padding::ZERO
        })
        .height(LINK)
        .align_y(Alignment::Center)
        .style(move |_| rounded(sunken, 8))
        .into()
    }

    /// The choices for a new link: how long it lasts and how often it
    /// works, with Cancel back and Generate a new link.
    fn invite_settings_view(
        self,
        invite: &'a InviteDialog,
        choice: &'a InviteChoice,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ages = AGES.map(tr);
        let uses = USES.map(tr);
        let mut body = vec![
            self.cx
                .look
                .dialog_head(tr("Invite link settings"), message(Event::CloseInvite)),
            form::heading(theme, tr("EXPIRE AFTER")),
            controls::choices_within(theme, &ages, choice.age, CHOICES_WIDTH, |index| {
                message(Event::InviteAge(index))
            }),
            form::heading(theme, tr("MAX NUMBER OF USES")),
            controls::choices_within(theme, &uses, choice.uses, CHOICES_WIDTH, |index| {
                message(Event::InviteUses(index))
            }),
        ];
        // An Activity's invite takes neither: it's to the Activity.
        if invite.activity.is_none() {
            body.push(
                form::switch(
                    tr("Grant temporary membership"),
                    choice.temporary,
                    Some(message(Event::InviteTemporary)),
                )
                .description(tr(
                    "Temporary members are automatically kicked when they disconnect unless a role has been assigned",
                ))
                .view(self.cx.look),
            );
        }
        // Phoenix's Invite a Guest, for a voice channel alone.
        if invite.voice && invite.activity.is_none() {
            body.push(
                form::switch(
                    tr("Invite a Guest"),
                    choice.guest,
                    Some(message(Event::InviteGuest)),
                )
                .description(tr(
                    "Guests are automatically kicked when they leave the voice channel. They cannot see other channels in the server.",
                ))
                .view(self.cx.look),
            );
        }
        if let Some(error) = &invite.error {
            body.push(form::note_in(
                backcord_iced_kit::i18n::t(error),
                theme.danger_text,
            ));
        }
        body.push(buttons([
            action(
                theme,
                tr("Cancel"),
                Kind::Ghost,
                Some(message(Event::EditInvite)),
            )
            .into(),
            action(
                theme,
                tr("Generate a new link"),
                Kind::Primary,
                (!invite.making).then(|| message(Event::Remake)),
            )
            .into(),
        ]));
        self.cx.look.framed(body, WIDE, message(Event::CloseInvite))
    }

    /// Join a Server, or the dialog a clicked invite link opens: the field
    /// (Join's alone), the server once found, how joining goes, and its
    /// buttons.
    fn join_server_view(self) -> Option<Element<'a, Message>> {
        let join = self.cx.state.join.as_ref()?;
        let typed = self.s.join.as_deref()?;
        let theme = self.cx.look.theme;
        let preview = join.preview.as_ref();
        let busy = join.resolving || join.joining;
        let title = if join.from_link {
            backcord_iced_kit::i18n::tr("You've been invited to join a server")
        } else {
            backcord_iced_kit::i18n::tr("Join a Server")
        };
        let mut body = vec![
            self.cx
                .look
                .dialog_head(title.to_owned(), message(Event::CloseJoin)),
        ];
        if !join.from_link {
            body.extend([
                form::note(
                    theme,
                    backcord_iced_kit::i18n::tr(
                        "Paste an invite link or code to join a server you were invited to.",
                    ),
                ),
                form::heading(theme, backcord_iced_kit::i18n::tr("INVITE LINK")),
                form::field(theme, JOIN_FIELD, "https://discord.gg/backdoor666", typed)
                    .padding([8.0, 10.0])
                    .on_input(|link| message(Event::JoinLink(link)))
                    .on_submit(message(Event::Find))
                    .into(),
            ]);
        }
        if let Some(preview) = preview {
            let detail = match (preview.members, preview.online) {
                (Some(1), Some(online)) if online > 0 => t(format!("{online} online, 1 member")),
                (Some(members), Some(online)) if members >= 5 || online > 0 => {
                    use crate::shop::grouped;
                    t(format!(
                        "{} online, {} members",
                        grouped(online),
                        grouped(members)
                    ))
                }
                _ if preview.voice => preview.channel.clone(),
                _ => format!("#{}", preview.channel),
            };
            // When the server was made, by its id.
            let made = backcord_core::discord::parse_server(&preview.server)
                .and_then(|id| id.parse::<u64>().ok())
                .map(|id| (id >> 22) + crate::server_settings::people::DISCORD_EPOCH)
                .map(|ms| t(format!("Est. {}", backcord_core::clock::month(ms / 1000))))
                .unwrap_or_default();
            // Its invite background, whose place is kept until it comes.
            if let Some(url) = &preview.background {
                let width = (NARROW.min(self.cx.look.window.width - 48.0) - 40.0).max(1.0);
                let size = iced::Size::new(width.floor(), 120.0);
                let ground = theme.sunken;
                body.push(
                    match self
                        .cx
                        .picture(url, size.width as u32, size.height as u32, true)
                    {
                        Some(picture) => crate::widgets::Pic::new(picture, size).radius(8.0).into(),
                        None => controls::bar(ground, size.width, size.height)
                            .style(move |_| rounded(ground, 8))
                            .into(),
                    },
                );
            }
            let radius = crate::rail::icon_radius(48.0 * 0.3);
            body.push(
                self.cx.look.found_card(
                    Some(
                        self.cx
                            .avatar(preview.icon.as_deref(), &preview.name, 48.0, radius, 1.0),
                    ),
                    preview.name.clone(),
                    [detail, made],
                ),
            );
            if preview.verified {
                body.push(
                    row![
                        self.cx.look.drawn(Icon::Verified, 16),
                        text(tr("Verified")).size(14).color(theme.secondary),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center)
                    .into(),
                );
            }
            if let Some(description) = &preview.description {
                body.push(form::note_in(description.as_str(), theme.secondary));
            }
        }
        // Phoenix's "Joining as", with more than one account kept: the
        // account the invite joins, and the others to switch to.
        let accounts = &self.cx.state.saved_accounts;
        if let Some(current) = self.cx.state.discord_user.as_deref()
            && preview.is_some()
            && !join.member
            && !busy
            && accounts.iter().any(|saved| saved.id != current)
        {
            let mut names: Vec<&'a str> =
                vec![self.cx.state.account_name.as_deref().unwrap_or(current)];
            let mut ids = vec![current.to_owned()];
            for saved in accounts.iter().filter(|saved| saved.id != current) {
                names.push(saved.name.as_str());
                ids.push(saved.id.clone());
            }
            body.push(form::heading(
                theme,
                backcord_iced_kit::i18n::tr("Joining as"),
            ));
            body.push(crate::controls::choices_within(
                theme,
                &names,
                0,
                360.0,
                move |index| message(Event::JoinAs(ids[index].clone())),
            ));
        }
        let status = if join.captcha.is_some() {
            backcord_iced_kit::i18n::tr(
                "Discord asks for a captcha first. Solve it in your browser.",
            )
        } else if join.joining {
            backcord_iced_kit::i18n::tr("Joining...")
        } else if join.resolving {
            backcord_iced_kit::i18n::tr("Looking up the invite...")
        } else if join.member {
            backcord_iced_kit::i18n::tr("You're already in this server.")
        } else {
            ""
        };
        if !status.is_empty() {
            body.push(form::note(theme, backcord_iced_kit::i18n::t(status)));
        }
        if let Some(error) = &join.error {
            body.push(form::note_in(
                backcord_iced_kit::i18n::t(error),
                theme.danger_text,
            ));
        }
        let confirm = if self.s.other_link() {
            backcord_iced_kit::i18n::tr("Find Invite")
        } else if join.member {
            backcord_iced_kit::i18n::tr("Open Server")
        } else if preview.is_some() {
            backcord_iced_kit::i18n::tr("Join Server")
        } else if join.from_link {
            ""
        } else {
            backcord_iced_kit::i18n::tr("Find Invite")
        };
        let mut row_ = vec![
            action(
                theme,
                if confirm.is_empty() {
                    backcord_iced_kit::i18n::tr("Close")
                } else {
                    backcord_iced_kit::i18n::tr("Cancel")
                },
                Kind::Ghost,
                Some(message(Event::CloseJoin)),
            )
            .into(),
        ];
        if join.captcha.is_some() {
            row_.push(
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Open the captcha again"),
                    Kind::Plain,
                    Some(message(Event::OpenCaptcha)),
                )
                .into(),
            );
        }
        if !confirm.is_empty() {
            row_.push(
                action(
                    theme,
                    confirm,
                    Kind::Primary,
                    (!busy).then(|| message(Event::Confirm)),
                )
                .into(),
            );
        }
        body.push(buttons(row_));
        Some(self.cx.look.framed(body, NARROW, message(Event::CloseJoin)))
    }

    /// Making, copying or deleting a channel or category: where it goes or
    /// what deleting does, a new channel's kind, the name, and the button.
    fn channel_dialog_view(self) -> Option<Element<'a, Message>> {
        let asked = self.cx.state.channel_dialog.as_ref()?;
        let draft = self.s.channel.as_ref()?;
        if asked.access.picking {
            return Some(self.channel_access_view(asked, draft));
        }
        let theme = self.cx.look.theme;
        let category = asked.kind == ChannelKind::Category;
        let thing = if category { "category" } else { "channel" };
        let named = |name: &str| {
            if asked.kind == ChannelKind::Text {
                format!("#{name}")
            } else {
                name.to_owned()
            }
        };
        let (title, detail, confirm) = match &asked.ask {
            ChannelAsk::Create { .. } => (
                backcord_iced_kit::i18n::t(format!("Create {thing}")),
                if asked.name.is_empty() {
                    backcord_iced_kit::i18n::t(format!("In {}", asked.server_name))
                } else {
                    backcord_iced_kit::i18n::t(format!("In {}", asked.name))
                },
                backcord_iced_kit::i18n::t(format!("Create {thing}")),
            ),
            ChannelAsk::Duplicate(_) => (
                backcord_iced_kit::i18n::tr("Duplicate channel").to_owned(),
                backcord_iced_kit::i18n::t(format!(
                    "A copy of {}, with its settings and permissions, in the same category.",
                    named(&asked.name)
                )),
                backcord_iced_kit::i18n::tr("Create channel").to_owned(),
            ),
            // Discord's own words for its status dialog.
            ChannelAsk::Status(_) => (
                backcord_iced_kit::i18n::tr("What are we chatting about?").to_owned(),
                backcord_iced_kit::i18n::tr(
                    "Let others know what you're up to in the voice channel!",
                )
                .to_owned(),
                backcord_iced_kit::i18n::tr("Set Status").to_owned(),
            ),
            ChannelAsk::Group(_) => (
                backcord_iced_kit::i18n::tr("Edit Group").to_owned(),
                backcord_iced_kit::i18n::tr(
                    "Change the group's name and icon. Without a name it takes its members'.",
                )
                .to_owned(),
                backcord_iced_kit::i18n::tr("Save").to_owned(),
            ),
            ChannelAsk::Delete(_) => (
                backcord_iced_kit::i18n::t(format!("Delete {thing}")),
                backcord_iced_kit::i18n::t(format!(
                    "Are you sure you want to delete {}? This cannot be undone.",
                    named(&asked.name)
                )),
                backcord_iced_kit::i18n::t(format!("Delete {thing}")),
            ),
        };
        let deleting = matches!(asked.ask, ChannelAsk::Delete(_));
        let ready = !asked.saving;
        let mut body = vec![
            self.cx
                .look
                .dialog_head(title, message(Event::CloseChannel)),
            form::note(theme, detail),
        ];
        let creating = matches!(asked.ask, ChannelAsk::Create { .. });
        if creating && !category {
            body.extend([
                form::heading(theme, backcord_iced_kit::i18n::tr("CHANNEL TYPE")),
                self.channel_types(&asked.server, draft.kind),
            ]);
        }
        if let ChannelAsk::Group(room) = &asked.ask {
            body.push(self.group_icon_row(room, asked.icon.as_deref()));
        }
        if !deleting {
            let (field, placeholder) = if matches!(asked.ask, ChannelAsk::Status(_)) {
                (
                    backcord_iced_kit::i18n::tr("STATUS"),
                    backcord_iced_kit::i18n::tr("Set a channel status"),
                )
            } else if matches!(asked.ask, ChannelAsk::Group(_)) {
                (
                    backcord_iced_kit::i18n::tr("GROUP NAME"),
                    asked.name.as_str(),
                )
            } else if category {
                (
                    backcord_iced_kit::i18n::tr("CATEGORY NAME"),
                    backcord_iced_kit::i18n::tr("New Category"),
                )
            } else {
                (
                    backcord_iced_kit::i18n::tr("CHANNEL NAME"),
                    backcord_iced_kit::i18n::tr("new-channel"),
                )
            };
            body.extend([
                form::heading(theme, field),
                form::field(theme, CHANNEL_FIELD, placeholder, &draft.name)
                    .padding([8.0, 10.0])
                    .on_input(|name| message(Event::ChannelName(name)))
                    .on_submit(message(Event::SaveChannel))
                    .into(),
            ]);
        }
        if creating {
            let (label, about) = if category {
                (
                    tr("Private Category"),
                    tr(
                        "By making a category private, only select members and roles will be able to view this category. Linked channels in this category will automatically match to this setting.",
                    ),
                )
            } else if matches!(draft.kind, ChannelKind::Voice | ChannelKind::Stage) {
                (
                    tr("Private Channel"),
                    tr(
                        "By making a channel private, only select members and roles will have access to view or connect to this channel.",
                    ),
                )
            } else {
                (
                    tr("Private Channel"),
                    tr(
                        "By making a channel private, only select members and roles will be able to view this channel.",
                    ),
                )
            };
            let private = asked.access.private;
            // One left as its category is sees who the category does.
            if let ChannelAsk::Create {
                parent: Some(parent),
            } = &asked.ask
                && !private
                && self.cx.app.private_category(parent).is_some()
            {
                body.push(form::note(
                    theme,
                    backcord_iced_kit::i18n::tf(
                        "{} is private, so only those who see it will see this channel.",
                        std::slice::from_ref(&asked.name),
                    ),
                ));
            }
            body.push(
                form::switch(
                    label,
                    private,
                    ready.then(|| message(Event::ChannelAccess(AccessInput::Private(!private)))),
                )
                .description(about)
                .view(self.cx.look),
            );
        }
        // A private one goes on to who sees it.
        let confirm = if creating && asked.access.private {
            tr("Next").to_owned()
        } else {
            confirm
        };
        if let Some(error) = &asked.error {
            body.push(form::note_in(
                backcord_iced_kit::i18n::t(error),
                theme.danger_text,
            ));
        }
        body.push(buttons([
            action(
                theme,
                backcord_iced_kit::i18n::tr("Cancel"),
                Kind::Ghost,
                Some(message(Event::CloseChannel)),
            )
            .into(),
            action(
                theme,
                confirm,
                if deleting {
                    Kind::Danger
                } else {
                    Kind::Primary
                },
                ready.then(|| message(Event::SaveChannel)),
            )
            .into(),
        ]));
        Some(
            self.cx
                .look
                .framed(body, WIDE, message(Event::CloseChannel)),
        )
    }

    /// The kinds of channel a server may make, as Discord's dialog lists
    /// them: each with its icon and what it's for; announcement channels
    /// and stages only in a Community server.
    fn channel_types(self, server: &str, chosen: ChannelKind) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let mut kinds = vec![
            (
                ChannelKind::Text,
                Icon::Hash,
                tr("Text"),
                tr("Send messages, images, GIFs, emoji, opinions, and puns"),
            ),
            (
                ChannelKind::Voice,
                Icon::Voice,
                tr("Voice"),
                tr("Hang out together with voice, video, and screen share"),
            ),
            (
                ChannelKind::Forum,
                Icon::Forum,
                tr("Forum"),
                tr("Create a space for organized discussions"),
            ),
        ];
        if self.cx.app.community_server(server) {
            kinds.extend([
                (
                    ChannelKind::Announcement,
                    Icon::Announcement,
                    tr("Announcement"),
                    tr("Important updates for people in and out of the server"),
                ),
                // Discord's own name for them, Italian's too.
                (
                    ChannelKind::Stage,
                    Icon::Stage,
                    "Stage",
                    tr("Host events, panels, and Q&As for an audience"),
                ),
            ]);
        }
        let mut list = column![].spacing(4);
        for (kind, icon, title, about) in kinds {
            let on = kind == chosen;
            let ground = on.then(|| theme.wash(0.08));
            list = list.push(key_row(
                title,
                Role::Option { chosen: on },
                theme.text,
                Some(message(Event::ChannelType(kind))),
                button(
                    row![
                        look.glyph(icon, 24, if on { theme.text } else { theme.muted }),
                        column![
                            text(title)
                                .size(16)
                                .font(crate::fonts::SEMIBOLD)
                                .color(theme.text),
                            text(about).size(13).color(theme.secondary),
                        ]
                        .spacing(2)
                        .width(Length::Fill),
                        form::radio(on, theme.accent, theme.secondary),
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center),
                )
                .padding([8, 12])
                .width(Length::Fill)
                .on_press(message(Event::ChannelType(kind)))
                .style(controls::lit_style(ground, theme.hover, 6.0)),
            ));
        }
        list.into()
    }

    /// The step after a private channel's or category's name: the roles and
    /// members who see it, each ticked or not, those picked first, then
    /// what the search finds; Skip makes it with none.
    fn channel_access_view(
        self,
        asked: &'a ChannelDialog,
        draft: &'a ChannelDraft,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let access = &asked.access;
        let ready = !asked.saving;
        let close = message(Event::CloseChannel);
        let input = |input: AccessInput| message(Event::ChannelAccess(input));
        let entry =
            |face: Element<'a, Message>, said: &str, name: Element<'a, Message>, on, press| {
                let press = ready.then_some(press);
                key_row(
                    said,
                    Role::Switch(on),
                    theme.text,
                    press.clone(),
                    button(
                        row![face, name, look.checkbox(on, false)]
                            .spacing(10)
                            .align_y(Alignment::Center),
                    )
                    .padding([6, 8])
                    .width(Length::Fill)
                    .on_press_maybe(press)
                    .style(controls::lit_style(None, theme.hover, 4.0)),
                )
            };
        let query = access.query.trim().to_lowercase();
        let roles: Vec<_> = self
            .cx
            .app
            .server_roles(&asked.server)
            .into_iter()
            .filter(|role| query.is_empty() || role.name.to_lowercase().contains(&query))
            .collect();
        // This account sees it anyway.
        let me = self.cx.state.discord_user.as_deref();
        let picked = |id: &str| access.members.iter().any(|known| known.id == id);
        let members: Vec<_> = access
            .members
            .iter()
            .chain(access.found.iter().filter(|member| !picked(&member.id)))
            .filter(|member| me != Some(member.id.as_str()))
            .collect();
        let mut list = column![].width(Length::Fill);
        if roles.is_empty() && members.is_empty() {
            list = list.push(form::note(theme, tr("No results found")));
        }
        if !roles.is_empty() {
            list = list.push(form::heading(theme, tr("ROLES")));
        }
        for role in roles {
            let on = access.roles.contains(&role.id);
            let colour = role_colour(role.color.unwrap_or(0));
            let dot = container(iced::widget::Space::new())
                .width(ACCESS_DOT)
                .height(ACCESS_DOT)
                .style(move |_| rounded(colour, ACCESS_DOT / 2.0));
            list = list.push(entry(
                dot.into(),
                &role.name.clone(),
                elide(role.name).size(16).color(theme.text).into(),
                on,
                input(AccessInput::Role(role.id)),
            ));
        }
        if !members.is_empty() {
            list = list.push(form::heading(theme, tr("MEMBERS")));
        }
        for member in members {
            let picture = self.cx.avatar(
                Some(member.avatar.as_str()).filter(|url| !url.is_empty()),
                &member.name,
                ACCESS_AVATAR,
                ACCESS_AVATAR / 2.0,
                1.0,
            );
            let name = column![elide(member.name.as_str()).size(16).color(theme.text)]
                .push(
                    member
                        .username
                        .as_deref()
                        .map(|username| elide(username).size(13).color(theme.muted)),
                )
                .width(Length::Fill);
            list = list.push(entry(
                picture,
                &member.name,
                name.into(),
                picked(&member.id),
                input(AccessInput::Member(member.clone())),
            ));
        }
        let none = access.roles.is_empty() && access.members.is_empty();
        let confirm = if none {
            tr("Skip")
        } else if asked.kind == ChannelKind::Category {
            tr("Create category")
        } else {
            tr("Create channel")
        };
        let mut body = vec![
            look.dialog_head(tr("Add members or roles"), close.clone()),
            form::note(theme, draft.name.trim()),
            form::field(
                theme,
                ACCESS_FIELD,
                tr("e.g. Moderators, @wumpus"),
                &access.query,
            )
            .padding([8.0, 10.0])
            .on_input(move |query| input(AccessInput::Find(query)))
            .into(),
            container(scroll_view(list).width(Length::Fill))
                .height(ACCESS_HEIGHT)
                .into(),
        ];
        if let Some(error) = &asked.error {
            body.push(form::note_in(t(error), theme.danger_text));
        }
        body.push(buttons([
            action(
                theme,
                tr("Back"),
                Kind::Ghost,
                ready.then(|| input(AccessInput::Back)),
            )
            .into(),
            action(
                theme,
                confirm,
                Kind::Primary,
                ready.then(|| message(Event::SaveChannel)),
            )
            .into(),
        ]));
        look.framed(body, WIDE, close)
    }

    /// A group's icon as it is, or the file chosen for it, and the button
    /// that chooses one.
    fn group_icon_row(self, room: &str, chosen: Option<&'a str>) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let group = self.cx.state.rooms.iter().find(|known| known.id == room);
        let (avatar, name) = group.map_or((None, ""), |group| {
            (group.avatar.as_deref(), group.name.as_str())
        });
        let removed = chosen == Some("");
        let removable = !removed && (avatar.is_some() || chosen.is_some());
        let avatar = avatar.filter(|_| !removed);
        // The file chosen as it will show, cut round; the icon there is
        // until it's read, and for one that doesn't read.
        let picked = chosen.and_then(|path| self.s.icon_of(path));
        let face: Element<'a, Message> = match picked {
            Some(picture) => crate::widgets::Pic::square(picture, 64.0)
                .radius(32.0)
                .into(),
            None => self.cx.avatar(avatar, name, 64.0, 32.0, 1.0),
        };
        let said = match chosen {
            Some("") => backcord_iced_kit::i18n::tr("The icon goes when you save.").to_owned(),
            Some(path) => std::path::Path::new(path)
                .file_name()
                .map(|file| file.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_owned()),
            None => backcord_iced_kit::i18n::tr("No new icon chosen").to_owned(),
        };
        row![
            face,
            column![
                row![action(
                    theme,
                    backcord_iced_kit::i18n::tr("Change Icon"),
                    Kind::Primary,
                    Some(message(Event::GroupIcon)),
                ),]
                .push(removable.then(|| action(
                    theme,
                    backcord_iced_kit::i18n::tr("Remove Icon"),
                    Kind::Plain,
                    Some(message(Event::GroupIconRemove)),
                )))
                .spacing(8)
                .wrap(),
                text(said).size(12).color(theme.muted),
            ]
            .spacing(6)
            .width(Length::Fill),
        ]
        .spacing(16)
        .align_y(Alignment::Center)
        .into()
    }

    /// Asks before leaving a server or group DM, in red; a group's offers
    /// to leave without telling its other members.
    fn leave_view(self) -> Option<Element<'a, Message>> {
        let leave = self.cx.state.leave.as_ref()?;
        let theme = self.cx.look.theme;
        let what = if leave.group { "group" } else { "server" };
        let ready = !leave.leaving;
        let mut body = vec![
            self.cx.look.dialog_head(
                backcord_iced_kit::i18n::t(format!("Leave '{}'", leave.name)),
                message(Event::CloseLeave),
            ),
            form::note(
                theme,
                backcord_iced_kit::i18n::t(format!(
                    "Are you sure you want to leave {}? You won't be able to rejoin this {what} unless you are re-invited.",
                    leave.name
                )),
            ),
        ];
        match leave.blocked {
            0 => {}
            1 => body.push(form::note_in(
                backcord_iced_kit::i18n::tr("Someone you blocked is in this group."),
                theme.loud,
            )),
            blocked => body.push(form::note_in(
                backcord_iced_kit::i18n::t(format!(
                    "{blocked} people you blocked are in this group."
                )),
                theme.loud,
            )),
        }
        if leave.group {
            let silent = tr("Leave without notifying other members");
            let toggle = ready.then(|| message(Event::ToggleSilent));
            body.push(key_row(
                silent,
                Role::Switch(leave.silent),
                theme.text,
                toggle.clone(),
                button(
                    row![
                        container(self.cx.look.checkbox(leave.silent, false)).padding(
                            iced::Padding {
                                top: 1.0,
                                ..iced::Padding::ZERO
                            }
                        ),
                        text(silent)
                            .size(14)
                            .color(theme.secondary)
                            .width(Length::Fill)
                    ]
                    .spacing(10),
                )
                .padding(0)
                .width(Length::Fill)
                .on_press_maybe(toggle)
                .style(|_, _| button::Style::default()),
            ));
        }
        if let Some(error) = &leave.error {
            body.push(form::note_in(
                backcord_iced_kit::i18n::t(error),
                theme.danger_text,
            ));
        }
        body.push(buttons([
            action(
                theme,
                backcord_iced_kit::i18n::tr("Cancel"),
                Kind::Ghost,
                Some(message(Event::CloseLeave)),
            )
            .into(),
            action(
                theme,
                backcord_iced_kit::i18n::t(format!("Leave {what}")),
                Kind::Danger,
                ready.then(|| message(Event::Leave)),
            )
            .into(),
        ]));
        Some(self.cx.look.framed(body, WIDE, message(Event::CloseLeave)))
    }
}

impl<'a> View<'a> {
    /// Asks before a group DM's owner removes someone from it, in red, or
    /// makes them its owner.
    fn group_member_view(self) -> Option<Element<'a, Message>> {
        let asked = self.cx.state.group_member.as_ref()?;
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let (title, note, kind) = if asked.remove {
            (
                tr("Remove From Group"),
                tr("Are you sure you want to remove {name} from {group}?"),
                Kind::Danger,
            )
        } else {
            (
                tr("Make Group Owner"),
                tr(
                    "Are you sure you want to make {name} the owner of {group}? You will no longer be able to remove people from it or give it away.",
                ),
                Kind::Primary,
            )
        };
        let group = if asked.group.is_empty() {
            tr("this group")
        } else {
            asked.group.as_str()
        };
        let note = note
            .replace("{name}", &asked.name)
            .replace("{group}", group);
        let mut body = vec![
            self.cx
                .look
                .dialog_head(title, message(Event::CloseGroupMember)),
            form::note(theme, note),
        ];
        if let Some(error) = &asked.error {
            body.push(form::note_in(
                backcord_iced_kit::i18n::t(error),
                theme.danger_text,
            ));
        }
        body.push(buttons([
            action(
                theme,
                tr("Cancel"),
                Kind::Ghost,
                Some(message(Event::CloseGroupMember)),
            )
            .into(),
            action(
                theme,
                title,
                kind,
                (!asked.sending).then(|| message(Event::GroupMember)),
            )
            .into(),
        ]));
        Some(
            self.cx
                .look
                .framed(body, WIDE, message(Event::CloseGroupMember)),
        )
    }

    /// Asks before Cancella tutto in a DM or server, in red.
    fn delete_all_view(self) -> Option<Element<'a, Message>> {
        let asked = self.cx.state.delete_all.as_ref()?;
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let note = if asked.server {
            tr(
                "Every message you sent in {name}, in all of its channels, will be deleted, one at a time. This can't be undone.",
            )
        } else {
            tr(
                "Every message you sent in your DM with {name} will be deleted, one at a time. This can't be undone.",
            )
        };
        let body = vec![
            self.cx.look.dialog_head(
                tr("Delete all in '{name}'").replace("{name}", &asked.name),
                message(Event::CloseDeleteAll),
            ),
            form::note(theme, note.replace("{name}", &asked.name)),
            buttons([
                action(
                    theme,
                    tr("Cancel"),
                    Kind::Ghost,
                    Some(message(Event::CloseDeleteAll)),
                )
                .into(),
                action(
                    theme,
                    tr("Delete all"),
                    Kind::Danger,
                    Some(message(Event::DeleteAll)),
                )
                .into(),
            ]),
        ];
        Some(
            self.cx
                .look
                .framed(body, WIDE, message(Event::CloseDeleteAll)),
        )
    }

    /// Why a channel can't be dragged, as Discord's client asks: unpin it
    /// first, or turn Show All Channels on.
    fn reorder_view(self) -> Option<Element<'a, Message>> {
        let asked = self.cx.state.reorder_ask.as_ref()?;
        let theme = self.cx.look.theme;
        let pinned = asked.refusal == backcord_core::application::ReorderRefusal::Pinned;
        let (title, words, go) = if pinned {
            (
                tr("Trying to reorder a pinned channel?"),
                tr(
                    "Unpin this channel before reordering. Pinning is only for you, but channel order applies to everyone.",
                ),
                tr("Unpin Channel"),
            )
        } else {
            (
                tr("Trying to reorder channels?"),
                tr(
                    "Turn on Show All Channels in your server menu. You can reorder channels when this view is enabled.",
                ),
                tr("Take Me There"),
            )
        };
        let close = message(Event::Reorder(false));
        let body = vec![
            self.cx.look.dialog_head(title.to_owned(), close.clone()),
            form::note(theme, words),
            buttons([
                action(theme, tr("Cancel"), Kind::Ghost, Some(close.clone())).into(),
                action(
                    theme,
                    go,
                    Kind::Primary,
                    Some(message(Event::Reorder(true))),
                )
                .into(),
            ]),
        ];
        Some(self.cx.look.framed(body, NARROW, close))
    }

    /// Publish's question, as Discord's: where the message goes, Cancel
    /// and Publish, and why it failed.
    fn publish_view(self) -> Option<Element<'a, Message>> {
        let asked = self.cx.state.publish.as_ref()?;
        let theme = self.cx.look.theme;
        let mut body = vec![
            self.cx.look.dialog_head(
                tr("Publish Message").to_owned(),
                message(Event::Publish(PublishAction::Cancel)),
            ),
            form::note(
                theme,
                tr(
                    "This message will be sent to all servers following this channel. You can edit or delete this message later, and it will update correspondingly in each following server.",
                ),
            ),
        ];
        if let Some(error) = &asked.error {
            body.push(form::error(theme, backcord_iced_kit::i18n::t(error)).into());
        }
        body.push(buttons([
            action(
                theme,
                tr("Cancel"),
                Kind::Ghost,
                Some(message(Event::Publish(PublishAction::Cancel))),
            )
            .into(),
            action(
                theme,
                tr("Publish"),
                Kind::Primary,
                (!asked.sending).then(|| message(Event::Publish(PublishAction::Confirm))),
            )
            .into(),
        ]));
        Some(
            self.cx
                .look
                .framed(body, NARROW, message(Event::Publish(PublishAction::Cancel))),
        )
    }

    /// Follow's dialog, as Discord's: the server to send the updates to and
    /// its channel, each among those this account manages webhooks in,
    /// then Follow; once followed, Discord's cheer.
    fn follow_view(self) -> Option<Element<'a, Message>> {
        let dialog = self.cx.state.follow.as_ref()?;
        let theme = self.cx.look.theme;
        let app = &self.cx.app;
        let close = message(Event::Follow(FollowAction::Close));
        let mut body = vec![
            self.cx.look.dialog_head(
                if dialog.followed {
                    tr("What a nice addition to your server. Lookin' real spiffy in here.")
                } else {
                    tr("Add this channel's updates to your server!")
                }
                .to_owned(),
                close.clone(),
            ),
        ];
        if dialog.followed {
            body.push(buttons([action(
                theme,
                tr("Done"),
                Kind::Primary,
                Some(close.clone()),
            )
            .into()]));
            return Some(self.cx.look.framed(body, NARROW, close));
        }
        body.push(form::note(
            theme,
            tr("Select where you want these updates to go. You can remove this at any time in Server Settings > Integrations > Channels Followed."),
        ));
        let servers = app.follow_servers();
        if servers.is_empty() {
            body.push(form::note(
                theme,
                tr("Uh oh, you don't have webhook permissions in any server you're in. Ask your server admin to give you the permission or ask them to come follow themselves!"),
            ));
            return Some(self.cx.look.framed(body, NARROW, close));
        }
        let chosen = dialog
            .server
            .as_ref()
            .and_then(|id| servers.iter().position(|known| known.id == *id));
        let ids: Vec<String> = servers.iter().map(|known| known.id.clone()).collect();
        let server = form::dropdown(
            servers.into_iter().map(|known| known.name).collect(),
            chosen,
            self.s.follow_open == Some(false),
            message(Event::FollowList(false)),
            move |at| message(Event::Follow(FollowAction::Server(ids[at].clone()))),
        )
        .enabled(!dialog.sending);
        let server = if chosen.is_none() {
            server.face(tr("Make a selection").to_owned())
        } else {
            server
        }
        .view(self.cx.look);
        body.push(form::group([form::heading(theme, tr("SEND TO")), server]));
        if let Some(server) = &dialog.server {
            let channels = app.follow_channels(server);
            let chosen = dialog
                .into
                .as_ref()
                .and_then(|id| channels.iter().position(|known| known.id == *id));
            let ids: Vec<String> = channels.iter().map(|known| known.id.clone()).collect();
            let channel = form::dropdown(
                channels
                    .into_iter()
                    .map(|known| format!("#{}", known.name))
                    .collect(),
                chosen,
                self.s.follow_open == Some(true),
                message(Event::FollowList(true)),
                move |at| message(Event::Follow(FollowAction::Channel(ids[at].clone()))),
            )
            .enabled(!dialog.sending);
            let channel = if chosen.is_none() {
                channel.face(tr("Select a channel").to_owned())
            } else {
                channel
            }
            .view(self.cx.look);
            body.push(form::group([
                form::heading(theme, tr("SELECT CHANNEL")),
                channel,
            ]));
        }
        body.push(form::note(
            theme,
            tr("Only servers and channels you have webhook permissions in are shown."),
        ));
        if let Some(error) = &dialog.error {
            body.push(form::error(theme, backcord_iced_kit::i18n::t(error)).into());
        }
        body.push(buttons([
            action(theme, tr("Cancel"), Kind::Ghost, Some(close.clone())).into(),
            action(
                theme,
                tr("Follow"),
                Kind::Primary,
                (dialog.into.is_some() && !dialog.sending)
                    .then(|| message(Event::Follow(FollowAction::Confirm))),
            )
            .into(),
        ]));
        Some(self.cx.look.framed(body, NARROW, close))
    }

    /// Asks whether a channel dragged into a category takes its
    /// permissions, as Discord's client does (the core's `MoveSync`):
    /// Sync Permissions, or Keep Current Permissions; closing it leaves
    /// the channel where it was.
    fn move_sync_view(self) -> Option<Element<'a, Message>> {
        let asked = self.cx.state.move_sync.as_ref()?;
        let theme = self.cx.look.theme;
        let body = vec![
            self.cx.look.dialog_head(
                backcord_iced_kit::i18n::tr("Sync permissions?").to_owned(),
                message(Event::MoveSync(None)),
            ),
            form::note(
                theme,
                backcord_iced_kit::i18n::t(format!(
                    "Would you like to sync {} permissions with {}?",
                    asked.channel, asked.category
                )),
            ),
            buttons([
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Keep Current Permissions"),
                    Kind::Ghost,
                    Some(message(Event::MoveSync(Some(false)))),
                )
                .into(),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Sync Permissions"),
                    Kind::Primary,
                    Some(message(Event::MoveSync(Some(true)))),
                )
                .into(),
            ]),
        ];
        Some(
            self.cx
                .look
                .framed(body, WIDE, message(Event::MoveSync(None))),
        )
    }
}

/// How long an invite link lasts, as the dialog says it.
fn lasts(age: u32) -> &'static str {
    tr(match age {
        0 => "Your invite link never expires",
        1800 => "Your invite link expires in 30 minutes",
        3600 => "Your invite link expires in 1 hour",
        21_600 => "Your invite link expires in 6 hours",
        43_200 => "Your invite link expires in 12 hours",
        86_400 => "Your invite link expires in 1 day",
        _ => "Your invite link expires in 7 days",
    })
}

/// How often it works, after how long it lasts.
fn works(uses: u32) -> &'static str {
    tr(match uses {
        0 => "",
        1 => " and works once",
        5 => " and works 5 times",
        10 => " and works 10 times",
        25 => " and works 25 times",
        50 => " and works 50 times",
        _ => " and works 100 times",
    })
}

/// "Joining as" another saved account: BACKCORD switches to it, and the
/// invite opens again once it's online, to join with it.
pub fn join_as(app: &mut crate::app::App, account: String) -> Task<Message> {
    let state = app.client.state();
    let code = state.join.as_ref().and_then(|join| join.code.clone());
    if state.discord_user.as_deref() == Some(account.as_str()) {
        return Task::none();
    }
    let Some(code) = code else {
        return Task::none();
    };
    app.shell.pending_link = Some(format!("https://discord.gg/{code}"));
    app.client.dispatch(Action::CloseJoin);
    app.client.dispatch(Action::SwitchAccount(Some(account)));
    app.sync()
}

/// The system's dialog for a picture file, then the file chosen.
/// Asks where to save an event of the open Events dialog as an ICS file,
/// and writes it there.
fn save_ics(cx: &Cx<'_>, event: &str) -> Task<Message> {
    let state = cx.state();
    let Some(server) = state
        .events_dialog
        .as_ref()
        .map(|dialog| dialog.server.clone())
    else {
        return Task::none();
    };
    let Some(calendar) = cx.client.app.event_calendar(&server, event) else {
        return Task::none();
    };
    if state.preview {
        return Task::none();
    }
    let file = backcord_core::application::event_ics(
        &calendar,
        i64::try_from(backcord_core::clock::now_ms() / 1000).unwrap_or_default(),
    );
    let name: String = calendar
        .title
        .chars()
        .map(|letter| {
            if letter.is_alphanumeric() {
                letter
            } else {
                '-'
            }
        })
        .collect();
    let name = backcord_core::saved_files::safe_name(&format!("{name}.ics"), "event.ics");
    save_calendar(tr("Download ICS file"), name, file)
}

/// Asks where to save an ICS file, as `name` in the system's dialog titled
/// `title`, and writes it there.
pub(crate) fn save_calendar(title: &'static str, name: String, file: String) -> Task<Message> {
    let save = async move {
        let picked = crate::file_dialog::new()
            .set_title(title)
            .set_file_name(name)
            .add_filter("ICS", &["ics"])
            .save_file()
            .await?;
        let path = picked.path().to_owned();
        let written =
            tokio::task::spawn_blocking(move || crate::small_tools::write_whole(&path, file));
        let error = written
            .await
            .unwrap_or_else(|error| Err(error.into()))
            .err()?;
        tracing::warn!(%error, "could not save an event's ICS file");
        Some(t(format!("Couldn't save the file: {error}")))
    };
    Task::perform(save, |failed| {
        failed.map_or(Message::Nothing, Message::RiskyNotice)
    })
}

fn pick_picture(
    title: &'static str,
    picked: impl Fn(Option<String>) -> Message + Send + 'static,
) -> Task<Message> {
    Task::perform(
        async move {
            let file = crate::file_dialog::new()
                .set_title(title)
                .add_filter(
                    "PNG, JPG, GIF, WebP",
                    &["png", "jpg", "jpeg", "gif", "webp"],
                )
                .pick_file()
                .await?;
            Some(file.path().to_string_lossy().into_owned())
        },
        picked,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_server_guide_takes_the_keys_as_it_shows() {
        let mut state = AppState::default();
        assert_eq!(open(&state), None);
        assert!(!is_open(&state));
        state.server_guide = Some(backcord_core::application::GuideDialog {
            server: "1".into(),
            name: "Server".into(),
            guide: None,
            loading: true,
            error: None,
        });
        assert_eq!(open(&state), Some(Which::Guide));
        assert!(is_open(&state), "Escape closes it, not the channel");
    }

    /// A file that isn't a picture leaves the icon there.
    #[test]
    fn a_chosen_icon_is_read_and_a_file_that_is_no_picture_is_not() {
        let folder = tempfile::tempdir().unwrap();
        let picture = folder.path().join("icon.png");
        image::RgbaImage::from_pixel(40, 20, image::Rgba([255, 0, 0, 255]))
            .save(&picture)
            .unwrap();
        assert!(crate::rail::square_picture(&picture.to_string_lossy(), 144).is_some());
        let words = folder.path().join("words.png");
        std::fs::write(&words, "not a picture").unwrap();
        assert!(crate::rail::square_picture(&words.to_string_lossy(), 144).is_none());
    }

    #[test]
    fn another_link_typed_is_looked_up_rather_than_the_first_joined() {
        let mut dialogs = Dialogs {
            join: Some("abc".into()),
            ..Dialogs::default()
        };
        assert!(!dialogs.other_link(), "none looked up yet");
        dialogs.join_found = Some("abc".into());
        assert!(!dialogs.other_link());
        dialogs.join = Some("def".into());
        assert!(dialogs.other_link());
    }

    #[test]
    fn escape_shuts_a_dialogs_open_list_before_the_dialog() {
        let mut dialogs = Dialogs {
            frequency: true,
            follow_open: Some(false),
            ..Dialogs::default()
        };
        assert!(!dialogs.shut_list(Which::Quests));
        assert!(dialogs.shut_list(Which::Events));
        assert!(!dialogs.shut_list(Which::Events), "then the dialog");
        assert!(dialogs.shut_list(Which::Follow));
        assert!(!dialogs.shut_list(Which::Follow));
    }
}
