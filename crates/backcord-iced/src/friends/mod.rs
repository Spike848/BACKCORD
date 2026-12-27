//! The Discord friends list and the requests screen, in place of a
//! conversation on the DM home: the header's Online and All tabs and Add
//! Friend; the friends with their presence, voice channel and status, a
//! message button and their menu; friend and message requests with their
//! answers, those sent, and spam folded away; the dialog that adds a
//! friend by username; and the list's sections (`sections.rs`) and friend
//! groups (`groups.rs`).

use crate::widgets::scroll_view;
use backcord_core::{
    application::{Action, AddFriend, DmScreen, Navigation},
    chat::{Friend, Presence},
};
use iced::{
    Alignment, Element, Length, Padding, Point, Task,
    widget::{Space, button, column, container, mouse_area, operation, row, stack, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    controls::{self, Kind, action, field, lit_style},
    dialog::dialog,
    fonts::{BOLD, MEDIUM, SEMIBOLD},
    looks::Status,
    people::StatusInk,
    people::{Person, voice_spots},
    pictures::{Face, Icon},
    style::rounded,
    sync::Scroll,
    theme::rgb,
    widgets::{RightPress, Rows},
};

pub mod groups;
pub mod requests;
pub mod sections;

use requests::request_rows;
pub use requests::waiting;

/// A friend's row, and the list's room above its first.
const ROW: f32 = 62.0;
/// A section's heading in the list.
const HEAD: f32 = 42.0;
/// The note under the headings when no friend shows.
const NONE_SHOWN: f32 = 40.0;
/// The search field's and the add dialog's field's ids.
pub const SEARCH: &str = "friend-search";
pub const ADD_FIELD: &str = "add-friend";
/// The narrowest conversation whose header names the screen beside its tabs.
const NAMED: f32 = 600.0;
/// Under this, Add Friend and In Voice are their icons, as the longest
/// language's words need; more with In Voice there.
const TIGHT: f32 = 560.0;
const TIGHT_IN_VOICE: f32 = 720.0;
/// The add dialog's width.
const ADD_WIDTH: f32 = 460.0;
/// The friends list's id, which a switch of tab scrolls back to its top.
const LIST: &str = "friends";

/// What the friends and requests screens keep.
#[derive(Default)]
pub struct Friends {
    /// All friends, rather than those around.
    pub all: bool,
    pub filter: String,
    pub scroll: Option<Scroll>,
    pub spam_open: bool,
    /// The add dialog's username, and whether its last request went.
    pub add_name: String,
    add_sent: bool,
    /// The note about blocked or ignored accounts was closed.
    pub note_closed: bool,
    /// The friend group being made or edited.
    pub group: Option<groups::Draft>,
    /// Add Friend's friend link, as made or why not, and whether it's
    /// being made or revoked.
    pub link: Option<Result<backcord_core::friend_link::Link, String>>,
    pub link_busy: bool,
    /// Counts what's asked of friend links, and the accounts: an answer to
    /// an older ask is of an account left.
    pub link_ask: u64,
    /// What accepting a friend link pasted in the field came to: who's a
    /// friend now, or why not.
    link_note: Option<Result<String, String>>,
    /// The Discord account they're of.
    link_user: Option<String>,
    /// What the All Events page shows (`all_events.rs`).
    pub events: crate::all_events::State,
}

impl Friends {
    /// The account was left: what was typed, its group and its link go. The
    /// asks count on, so none is answered for the next one.
    pub(crate) fn account_left(&mut self) {
        *self = Self {
            all: self.all,
            note_closed: self.note_closed,
            link_ask: self.link_ask.wrapping_add(1),
            ..Self::default()
        };
    }

    /// Something is asked of friend links: its number, which its answer has.
    fn ask_link(&mut self) -> u64 {
        self.link_ask = self.link_ask.wrapping_add(1);
        self.link_busy = true;
        self.link_ask
    }

    /// The answer to `ask` came: whether it's the one waited for.
    fn link_answered(&mut self, ask: u64) -> bool {
        let waited = self.link_ask == ask;
        if waited {
            self.link_busy = false;
        }
        waited
    }
}

#[derive(Clone, Debug)]
pub enum Event {
    /// Something done on the All Events page.
    AllEvents(crate::all_events::Event),
    /// Something done with the birthdays kept here, or one's reminder due.
    Birthday(crate::birthdays::Event),
    All(bool),
    Filter(String),
    Scrolled(iced::widget::scrollable::Viewport),
    /// Their DM, from the row or its button.
    Message(String),
    /// Their menu, by a right click on their row.
    Menu(String),
    Accept(String),
    Remove(String),
    /// A message request's conversation.
    Open(String),
    Spam,
    OpenAdd,
    /// Discord's note over the list was closed.
    DismissNote,
    /// Its link: the settings, where the blocked and ignored are.
    Settings,
    /// Someone Discord suggests: a request sent, or the suggestion
    /// dismissed; and the suggestions asked for again.
    AddSuggested(String),
    DismissSuggested(String),
    Suggestions,
    AddName(String),
    Send,
    CloseAdd,
    /// Customize Friends List's menu, under its button.
    Customize,
    /// Friends in Voice's menu, under its button: the friends in voice,
    /// each joined by a click.
    InVoice,
    /// A section folded, or unfolded, by its key.
    Fold(String),
    /// Create Friend Group, and Edit Group by its id; then the dialog's
    /// name, a friend ticked or unticked, Create or Save, Delete Group and
    /// Cancel.
    NewGroup,
    EditGroup(String),
    GroupName(String),
    GroupMember(String),
    SaveGroup,
    DeleteGroup,
    CloseGroup,
    /// Add Friend's friend link: make (or show) it, then what came of it;
    /// copy it; revoke them, then what came of it. Each answer has its
    /// ask's number (`Friends::link_ask`).
    MakeLink,
    LinkMade(u64, Result<backcord_core::friend_link::Link, String>),
    CopyLink,
    RevokeLinks,
    LinksRevoked(u64, Result<(), String>),
    /// A friend link pasted in the field was accepted: who, or why not.
    LinkAccepted(u64, Result<String, String>),
}

/// The DM home's screen in place of a conversation, if one shows.
pub fn dm_screen(app: &App) -> Option<DmScreen> {
    let state = app.client.state();
    (state.navigation == Navigation::DirectMessages && state.selected.is_none())
        .then_some(state.dm_screen)
        .flatten()
}

/// The friends list opens in place of the requests, whose header has its
/// tabs too.
fn show_friends(app: &mut App) {
    if dm_screen(app) == Some(DmScreen::Requests) {
        app.client.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    }
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::AllEvents(event) => return crate::all_events::update(app, event),
        Event::Birthday(event) => return crate::birthdays::update(app, event),
        Event::All(all) => {
            show_friends(app);
            // A tab shows its list in place of the Add Friend page.
            if app.client.state().add_friend.is_some() {
                app.client.dispatch(Action::CloseAddFriend);
            }
            app.friends.all = all;
            app.friends.scroll = None;
            return Task::batch([
                operation::scroll_to(
                    LIST,
                    iced::widget::scrollable::AbsoluteOffset {
                        x: None,
                        y: Some(0.0),
                    },
                ),
                app.sync(),
                app.ask(),
            ]);
        }
        Event::Filter(filter) => {
            app.friends.filter = filter;
            // From the top: a shorter list under the old place would show
            // nothing.
            app.friends.scroll = None;
            return Task::batch([
                operation::scroll_to(
                    LIST,
                    iced::widget::scrollable::AbsoluteOffset {
                        x: None,
                        y: Some(0.0),
                    },
                ),
                app.ask(),
            ]);
        }
        Event::Scrolled(viewport) => {
            app.friends.scroll = Some(Scroll::of(viewport));
            return app.ask();
        }
        Event::Message(user) => app.client.dispatch(Action::MessagePerson(user)),
        Event::Menu(user) => {
            let at = app.pressed.get();
            return crate::person_menu::open_person_menu(
                app,
                &user,
                at,
                crate::person_menu::CONTEXT_MENU,
            );
        }
        Event::Accept(user) => app.client.dispatch(Action::Befriend(user)),
        Event::Remove(user) => app.client.dispatch(Action::RemoveFriendRequest(user)),
        Event::AddSuggested(user) => app
            .client
            .dispatch(Action::AnswerSuggestion { user, add: true }),
        Event::DismissSuggested(user) => app
            .client
            .dispatch(Action::AnswerSuggestion { user, add: false }),
        Event::Suggestions => app.client.dispatch(Action::LoadFriendSuggestions),
        Event::Open(room) => {
            return app.update(Message::Side(crate::sidebar::Event::Select(room)));
        }
        Event::Spam => {
            app.friends.spam_open = !app.friends.spam_open;
            return app.ask();
        }
        Event::OpenAdd => {
            show_friends(app);
            app.client.dispatch(Action::OpenAddFriend);
            app.friends.add_name.clear();
            app.friends.add_sent = false;
            return Task::batch([app.sync(), operation::focus(ADD_FIELD)]);
        }
        Event::DismissNote => app.friends.note_closed = true,
        Event::Settings => {
            return app.update(Message::Settings(crate::settings::Event::Reopen));
        }
        Event::AddName(name) => {
            app.friends.add_name = name;
            app.friends.link_note = None;
            return Task::none();
        }
        Event::Send => {
            let name = app.friends.add_name.clone();
            // A friend link pasted in place of a username is accepted.
            if let Some(code) = backcord_core::friend_link::code_in(&name) {
                // Once: a second Enter while it's accepted would be told
                // the link was used, over the first's success.
                if app.friends.link_busy {
                    return Task::none();
                }
                let ask = app.friends.ask_link();
                app.friends.link_note = None;
                return Task::batch([
                    app.sync(),
                    Task::perform(backcord_core::friend_link::accept(code), move |accepted| {
                        Message::Friends(Event::LinkAccepted(ask, accepted))
                    }),
                ]);
            }
            if !name.trim().is_empty() {
                app.client.dispatch(Action::AddFriend(name));
            }
        }
        Event::LinkAccepted(ask, accepted) => {
            if !app.friends.link_answered(ask) {
                return Task::none();
            }
            if accepted.is_ok() {
                app.friends.add_name.clear();
            }
            app.friends.link_note = Some(accepted);
        }
        Event::MakeLink => {
            let ask = app.friends.ask_link();
            return Task::batch([
                app.sync(),
                Task::perform(backcord_core::friend_link::make(), move |made| {
                    Message::Friends(Event::LinkMade(ask, made))
                }),
            ]);
        }
        Event::LinkMade(ask, made) => {
            if !app.friends.link_answered(ask) {
                return Task::none();
            }
            app.friends.link = Some(made);
        }
        Event::CopyLink => {
            if let Some(Ok(link)) = &app.friends.link {
                return iced::clipboard::write(link.url.clone());
            }
        }
        Event::RevokeLinks => {
            let ask = app.friends.ask_link();
            return Task::batch([
                app.sync(),
                Task::perform(backcord_core::friend_link::revoke(), move |revoked| {
                    Message::Friends(Event::LinksRevoked(ask, revoked))
                }),
            ]);
        }
        Event::LinksRevoked(ask, revoked) => {
            if !app.friends.link_answered(ask) {
                return Task::none();
            }
            app.friends.link = revoked.err().map(Err);
        }
        Event::CloseAdd => {
            app.client.dispatch(Action::CloseAddFriend);
            return Task::batch([app.sync(), crate::composer::refocus(app)]);
        }
        Event::Customize => return customize(app),
        Event::InVoice => return in_voice_menu(app),
        Event::Fold(key) => {
            let collapsed = &mut app.layout.friends_list.collapsed;
            if !collapsed.remove(&key) {
                collapsed.insert(key);
            }
            keep_list(app);
            return app.ask();
        }
        Event::NewGroup => {
            app.friends.group = Some(groups::Draft::default());
            return operation::focus(groups::GROUP_FIELD);
        }
        Event::EditGroup(id) => {
            let Some(group) = app
                .layout
                .friends_list
                .groups
                .iter()
                .find(|group| group.id == id)
            else {
                return Task::none();
            };
            app.friends.group = Some(groups::Draft {
                id: Some(id),
                name: group.name.clone(),
                users: group.users.iter().cloned().collect(),
            });
            return operation::focus(groups::GROUP_FIELD);
        }
        Event::GroupName(name) => {
            if let Some(draft) = &mut app.friends.group {
                draft.name = name.chars().take(groups::NAME_LENGTH).collect();
            }
            return Task::none();
        }
        Event::GroupMember(user) => {
            if let Some(draft) = &mut app.friends.group
                && !draft.users.remove(&user)
            {
                draft.users.insert(user);
            }
            return Task::none();
        }
        Event::SaveGroup => {
            let Some(draft) = app
                .friends
                .group
                .take_if(|draft| !draft.name.trim().is_empty())
            else {
                return Task::none();
            };
            let list = &mut app.layout.friends_list;
            let users = draft.users.into_iter().collect();
            let name = draft.name.trim().to_owned();
            match draft
                .id
                .and_then(|id| list.groups.iter_mut().find(|group| group.id == id))
            {
                Some(group) => {
                    group.name = name;
                    group.users = users;
                }
                None => {
                    let id = list.new_id(backcord_core::clock::now_ms());
                    list.groups.push(sections::FriendGroup { id, name, users });
                }
            }
            keep_list(app);
            return Task::batch([app.ask(), crate::composer::refocus(app)]);
        }
        Event::DeleteGroup => {
            let Some(id) = app.friends.group.take().and_then(|draft| draft.id) else {
                return Task::none();
            };
            let list = &mut app.layout.friends_list;
            list.groups.retain(|group| group.id != id);
            list.collapsed.remove(&format!("group:{id}"));
            keep_list(app);
            return Task::batch([app.ask(), crate::composer::refocus(app)]);
        }
        Event::CloseGroup => {
            app.friends.group = None;
            return crate::composer::refocus(app);
        }
    }
    app.sync()
}

/// Keeps the friends list's order, sections and groups in `layout.json`.
fn keep_list(app: &App) {
    crate::layout::store(app.client.root(), "friends_list", &app.layout.friends_list);
}

/// Opens Customize Friends List's menu where its button was pressed:
/// Phoenix's orders, each ticked while chosen, with what Active Now and
/// Game do; Group Friends in Voice, a box to tick; and Create Friend Group.
fn customize(app: &mut App) -> Task<Message> {
    use crate::menus::{Menu, MenuAct, MenuRow};
    use backcord_iced_kit::i18n::tr;
    use sections::Grouping;
    let list = &app.layout.friends_list;
    let mut rows: Vec<MenuRow> = Grouping::ALL
        .into_iter()
        .map(|grouping| {
            let (label, about) = match grouping {
                Grouping::ActiveNow => (
                    tr("Active Now"),
                    Some(tr("Friends with live activity at the top")),
                ),
                Grouping::Alphabetical => (tr("Alphabetical"), None),
                Grouping::Game => (
                    tr("Game"),
                    Some(tr("Friends organized by the game they're playing now")),
                ),
            };
            MenuRow {
                check: if list.grouping == grouping {
                    crate::controls::Check::Current
                } else {
                    crate::controls::Check::None
                },
                subtitle: about.map(Into::into),
                ..MenuRow::plain(MenuAct::FriendsList, label).key(grouping.key())
            }
        })
        .collect();
    rows.push(MenuRow {
        separated: true,
        check: crate::controls::Check::Box(list.group_voice),
        subtitle: Some(tr("Friends in the same voice channel will be grouped together").into()),
        ..MenuRow::plain(MenuAct::FriendsList, tr("Group Friends in Voice")).key("group_voice")
    });
    rows.push(MenuRow {
        separated: true,
        ..MenuRow::new(MenuAct::FriendsList, tr("Create Friend Group"), Icon::Plus).key("new_group")
    });
    let at = app.pressed.get();
    app.win.menu = Some(Menu::new(at, rows));
    operation::focus(crate::app::NOBODY)
}

/// The key of Friends in Voice's rows: what follows is the voice channel
/// to join.
const JOIN_VOICE: &str = "join_voice:";

/// Friends in Voice: the friends in a voice channel of a server this
/// account is in, in the friends list's order, each with their avatar and
/// the channel and server; a click joins them, greyed where this account
/// may not join or is in that call already.
pub fn in_voice(app: &App) -> Vec<crate::menus::MenuRow> {
    use crate::menus::{MenuAct, MenuRow};
    let state = app.client.state();
    let spots = voice_spots(state);
    let voice = &state.voice;
    state
        .friends
        .iter()
        .filter_map(|friend| {
            let (room, channel, server) = spots.get(friend.id.as_str())?;
            let here = voice.active() && voice.room.as_deref() == Some(*room);
            Some(MenuRow {
                subtitle: Some(format!("{channel} — {server}").into()),
                picture: friend.avatar.clone(),
                disabled: here || !state.can_join_voice(room),
                ..MenuRow::plain(MenuAct::FriendsList, friend.name.clone())
                    .key(format!("{JOIN_VOICE}{room}"))
            })
        })
        .collect()
}

/// Opens Friends in Voice's menu where its button was pressed.
fn in_voice_menu(app: &mut App) -> Task<Message> {
    use crate::menus::{Menu, MenuAct, MenuRow};
    let mut rows = in_voice(app);
    if rows.is_empty() {
        rows.push(MenuRow {
            disabled: true,
            ..MenuRow::plain(
                MenuAct::FriendsList,
                backcord_iced_kit::i18n::tr("No friends in voice right now"),
            )
        });
    }
    let at = app.pressed.get();
    app.win.menu = Some(Menu::new(at, rows));
    operation::focus(crate::app::NOBODY)
}

/// A row of Customize Friends List's menu chosen: an order, Group Friends
/// in Voice (`ticked` its box's new state) or Create Friend Group; or one
/// of Friends in Voice's, which joins that friend's voice channel.
pub fn choose(app: &mut App, key: &str, ticked: Option<bool>) -> Task<Message> {
    if let Some(room) = key.strip_prefix(JOIN_VOICE) {
        app.client.dispatch(Action::JoinAndShow(room.to_owned()));
        return app.sync();
    }
    let list = &mut app.layout.friends_list;
    match key {
        "group_voice" => list.group_voice = ticked.unwrap_or(!list.group_voice),
        "new_group" => return update(app, Event::NewGroup),
        key => match sections::Grouping::of(key) {
            Some(grouping) => list.grouping = grouping,
            None => return Task::none(),
        },
    }
    keep_list(app);
    app.ask()
}

/// A request that went clears the name, ready for the next.
pub fn friends_sync(app: &mut App) {
    let sent = app
        .client
        .state()
        .add_friend
        .as_ref()
        .is_some_and(|dialog| matches!(dialog.outcome, Some(Ok(_))));
    if sent && !app.friends.add_sent {
        app.friends.add_name.clear();
    }
    app.friends.add_sent = sent;
    // Another account's link isn't this one's to share, nor is one still
    // being made for it, whose answer is no longer waited for.
    let user = &app.client.state().discord_user;
    if app.friends.link_user != *user {
        app.friends.link_user.clone_from(user);
        app.friends.link = None;
        app.friends.link_busy = false;
        app.friends.link_ask = app.friends.link_ask.wrapping_add(1);
        app.friends.link_note = None;
    }
}

/// The pictures the friends and requests screens show: the avatars of
/// the friends in view, the requests', and Active Now's.
pub fn friends_pictures(app: &App) -> Vec<String> {
    let mut urls = Vec::new();
    match dm_screen(app) {
        Some(DmScreen::Friends) => {
            let ctx = app.ctx();
            let (lines, _) = list_lines(ctx);
            let scroll = app.friends.scroll.unwrap_or(Scroll::new(app.window.height));
            let cosmetics = app.client.state().cosmetics;
            for line in sections::in_view(&lines, scroll) {
                let sections::Entry::Friend(friend) = line.entry else {
                    continue;
                };
                urls.extend(friend.avatar.clone());
                let decoration = cosmetics.decoration(friend.decoration.as_deref());
                urls.extend(decoration.map(str::to_owned));
                // Their status's custom emoji, which nothing else asks for.
                urls.extend(Status::of(friend.activity.as_deref()).emoji);
            }
            urls.extend(crate::active_now::active_now_pictures(app));
            // Those suggested on the Add Friend page.
            if let Some(page) = app.client.state().add_friend.as_ref()
                && let Some(Ok(people)) = &page.suggestions.people
            {
                urls.extend(people.iter().map(|person| person.avatar.clone()));
            }
        }
        Some(DmScreen::Requests) => {
            let rows = request_rows(app.client.state(), false);
            for request in rows.incoming.iter().chain(&rows.sent).chain(&rows.spam) {
                urls.extend(request.avatar.map(str::to_owned));
                urls.extend(
                    request
                        .message
                        .iter()
                        .flat_map(|message| &message.emoji)
                        .map(|emoji| emoji.picture.clone()),
                );
            }
        }
        Some(DmScreen::Shop) => urls.extend(crate::shop::pictures(app.ctx())),
        Some(DmScreen::Apps) => urls.extend(crate::app_directory::pictures(app.ctx())),
        Some(DmScreen::Events) => urls.extend(crate::all_events::pictures(app.ctx())),
        None => {}
    }
    urls
}

/// A friend counts as around unless offline.
fn around(friend: &Friend) -> bool {
    friend
        .presence
        .is_some_and(|presence| presence != Presence::Offline)
}

/// A presence in words, as the friends list says it.
fn presence_word(presence: Presence) -> &'static str {
    match presence {
        Presence::DoNotDisturb => backcord_iced_kit::i18n::tr("Do Not Disturb"),
        Presence::Idle => backcord_iced_kit::i18n::tr("Idle"),
        Presence::Online | Presence::Mobile => backcord_iced_kit::i18n::tr("Online"),
        _ => backcord_iced_kit::i18n::tr("Offline"),
    }
}

/// Whether Discord's Add Friend page takes the friends list's place.
pub fn add_page(ctx: crate::ctx::Ctx<'_>) -> bool {
    let state = ctx.state;
    state.add_friend.is_some()
        && state.navigation == Navigation::DirectMessages
        && state.selected.is_none()
        && state.dm_screen == Some(DmScreen::Friends)
}

/// The header over the friends list or the requests: the screen's icon
/// and name (the icon alone where the conversation is narrow), the tabs,
/// Pending with how many wait for an answer, Add Friend and the button for
/// a new group DM.
pub fn friends_header<'a>(ctx: crate::ctx::Ctx<'a>, screen: DmScreen) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let (icon, name) = match screen {
        DmScreen::Friends => (Icon::Users, backcord_iced_kit::i18n::tr("Friends")),
        DmScreen::Requests => (Icon::Inbox, backcord_iced_kit::i18n::tr("Requests")),
        DmScreen::Shop => (Icon::Shop, backcord_iced_kit::i18n::tr("Shop")),
        DmScreen::Apps => (Icon::Explore, backcord_iced_kit::i18n::tr("App Directory")),
        DmScreen::Events => (
            Icon::CalendarFilled,
            backcord_iced_kit::i18n::tr("All Events"),
        ),
    };
    let tabs = matches!(screen, DmScreen::Friends | DmScreen::Requests);
    let room = ctx.look.window.width - crate::conversation::navigation(ctx.layout);
    let in_voice = ctx.layout.prefs.friends_in_voice.unwrap_or(false);
    // Narrower still, the tabs alone stay with their words: the screen's
    // icon goes, and Add Friend and In Voice are their icons.
    let tight = tabs && (room < TIGHT || (in_voice && room < TIGHT_IN_VOICE));
    let mut head = row![]
        .spacing(if tight { 6 } else { 10 })
        .align_y(Alignment::Center);
    if !tight {
        head = head.push(ctx.look.glyph(icon, 22, theme.channel_read));
    }
    if !tabs || room >= NAMED {
        head = head.push(
            text(name)
                .size(16)
                .font(SEMIBOLD)
                .color(theme.channel_white)
                .wrapping(iced::widget::text::Wrapping::None),
        );
    }
    if tabs {
        let pending = screen == DmScreen::Requests;
        let all = ctx.friends.all;
        let page = add_page(ctx);
        // The tabs sit 16 px apart, 6 px more than the header's spacing.
        let apart = |tab| container(tab).padding(Padding::ZERO.right(if tight { 0 } else { 6 }));
        head = head
            .push((!tight).then(|| crate::header::dot(theme)))
            .push(apart(header_tab(
                ctx,
                backcord_iced_kit::i18n::tr("Online"),
                !all && !page && !pending,
                false,
                0,
                Some(Message::Friends(Event::All(false))),
            )))
            .push(apart(header_tab(
                ctx,
                backcord_iced_kit::i18n::tr("All"),
                all && !page && !pending,
                false,
                0,
                Some(Message::Friends(Event::All(true))),
            )))
            .push(apart(header_tab(
                ctx,
                backcord_iced_kit::i18n::tr("Pending"),
                pending,
                false,
                waiting(ctx.state),
                Some(Message::Side(crate::sidebar::Event::Requests)),
            )));
        head = if tight {
            let (ink, ground) = if page {
                (theme.accent, crate::style::faded(theme.accent, 0.2))
            } else {
                (theme.on_accent, theme.accent)
            };
            head.push(
                ctx.look
                    .icon_button(
                        Icon::UserPlus,
                        backcord_iced_kit::i18n::tr("Add Friend"),
                        (!page).then_some(Message::Friends(Event::OpenAdd)),
                    )
                    .size(32.0, 18)
                    .ink(ink)
                    .fill(ground)
                    .below(),
            )
        } else if page {
            head.push(header_tab(
                ctx,
                backcord_iced_kit::i18n::tr("Add Friend"),
                true,
                true,
                0,
                None,
            ))
        } else {
            head.push(
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Add Friend"),
                    Kind::Primary,
                    Some(Message::Friends(Event::OpenAdd)),
                )
                .small()
                .height(32.0),
            )
        };
        // Friends in Voice: how many friends are in voice, whose menu lists
        // them to join.
        if in_voice {
            let spots = voice_spots(ctx.state);
            let count = ctx
                .state
                .friends
                .iter()
                .filter(|friend| spots.contains_key(friend.id.as_str()))
                .count();
            head = head.push(
                container(
                    action(
                        theme,
                        if tight {
                            count.to_string()
                        } else {
                            backcord_iced_kit::i18n::t(format!("In Voice ({count})"))
                        },
                        Kind::Plain,
                        Some(Message::Friends(Event::InVoice)),
                    )
                    .icon(ctx.look.icon(Icon::Volume, 16, rgb(theme.live)))
                    .small()
                    .height(32.0),
                )
                .padding(Padding::ZERO.left(if tight { 0 } else { 8 })),
            );
        }
        head = head.push(Space::new().width(Length::Fill));
        // Discord's header ends with the button for a new group DM, which
        // opens the same chooser as a new message.
        if !ctx.state.preview {
            head = head.push(
                container(
                    ctx.look
                        .icon_button(
                            Icon::MessageCirclePlus,
                            backcord_iced_kit::i18n::tr("New Group DM"),
                            Message::Switcher(crate::switcher::Event::OpenNewDm),
                        )
                        .size(32.0, 20)
                        .ink(theme.nav_read)
                        .below(),
                )
                .padding(Padding::ZERO.right(8).top(2)),
            );
        }
    } else {
        head = head.push(Space::new().width(Length::Fill));
    }
    container(head)
        .padding([0, 16])
        .width(Length::Fill)
        .height(crate::header::HEIGHT)
        .align_y(Alignment::Center)
        .into()
}

/// A tab in the friends header: 32 px tall, the chosen one a step lighter
/// (the Add Friend page's tab a pill tinted with the accent), with the
/// `count` waiting there after its name.
fn header_tab<'a>(
    ctx: crate::ctx::Ctx<'a>,
    label: &'static str,
    chosen: bool,
    brand: bool,
    count: usize,
    message: Option<Message>,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let (text_ink, secondary, accent, hover) =
        (theme.text, theme.secondary, theme.accent, theme.hover);
    let chosen_ground = theme.active;
    let mut face = row![
        text(label)
            .size(16)
            .font(MEDIUM)
            .wrapping(iced::widget::text::Wrapping::None)
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    if count > 0 {
        face = face.push(controls::count_pill(
            theme,
            &controls::count_badge(count as u64),
            controls::ROW_COUNT,
            None,
        ));
    }
    // The chosen one's ground is under it, fading.
    let ground = match (chosen, brand) {
        (true, true) => crate::style::faded(accent, 0.2),
        (true, false) => chosen_ground,
        (false, true) => crate::style::faded(accent, 0.0),
        (false, false) => crate::style::faded(chosen_ground, 0.0),
    };
    let tab = button(
        container(face)
            .padding([0, 12])
            .height(32)
            .align_y(Alignment::Center),
    )
    .padding(0)
    .on_press_maybe(message.clone())
    .style(move |_, status| {
        let lit = controls::lights(status);
        button::Style {
            background: (lit && !chosen).then(|| hover.into()),
            text_color: if chosen && brand {
                accent
            } else if chosen || lit {
                text_ink
            } else {
                secondary
            },
            border: crate::style::round(6),
            ..Default::default()
        }
    });
    let tab = crate::widgets::press::key_button(label, text_ink, 6.0, message, tab);
    crate::widgets::motion::ground(tab, ground, 6.0)
}

/// The friends list, or the Add Friend page, beside Active Now when
/// there's room for it.
pub fn friends_screen<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let wide = crate::active_now::active_now_fits(ctx);
    let list = if add_page(ctx) {
        add_friend_page(ctx)
    } else {
        friends_list(ctx)
    };
    if !wide {
        return list;
    }
    row![
        container(list).width(Length::Fill).clip(true),
        crate::active_now::view(ctx)
    ]
    .into()
}

fn friends_list<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let state = ctx.state;
    if state.friends.is_empty() {
        return ctx.look.empty_screen(
            Icon::Users,
            backcord_iced_kit::i18n::tr("No friends yet"),
            backcord_iced_kit::i18n::tr("Add someone with their Discord username."),
            Some((
                backcord_iced_kit::i18n::tr("Add a friend"),
                Message::Friends(Event::OpenAdd),
            )),
        );
    }
    let (lines, total) = list_lines(ctx);
    // A friend's line anywhere makes `all` false.
    let nobody = lines.iter().all(|line| match &line.entry {
        sections::Entry::Head(section, _) => section.friends.is_empty(),
        sections::Entry::Friend(_) => false,
    });
    // Discord's field: a 1 px border, a magnifier, 40 px in all.
    let (ink, hint, selection) = (theme.text, theme.muted, theme.selection);
    let input =
        iced::widget::text_input(backcord_iced_kit::i18n::tr("Search"), &ctx.friends.filter)
            .id(iced::widget::Id::new(SEARCH))
            .size(16)
            .padding(0)
            .on_input(|text| Message::Friends(Event::Filter(text)))
            .style(move |_, _| iced::widget::text_input::Style {
                background: iced::Color::TRANSPARENT.into(),
                border: iced::Border::default(),
                icon: ink,
                placeholder: hint,
                value: ink,
                selection,
            });
    let (ground, line) = (theme.sunken, iced::Color::TRANSPARENT);
    let search = container(
        row![ctx.look.glyph(Icon::Search, 16, theme.secondary), input]
            .spacing(8)
            .align_y(Alignment::Center),
    )
    .padding([0, 14])
    .height(40)
    .width(Length::Fill)
    .align_y(Alignment::Center)
    .style(move |_| crate::style::outlined(ground, line, 8.0));
    // Discord's heading is white, mixed case, set lower, with an en dash.
    // Phoenix's Customize Friends List, beside the field.
    let customize = ctx
        .look
        .icon_button(
            Icon::Filter,
            backcord_iced_kit::i18n::tr("Customize Friends List"),
            Message::Friends(Event::Customize),
        )
        .size(40.0, 20)
        .below();
    let search = row![search, customize]
        .spacing(8)
        .align_y(Alignment::Center);
    // Discord's list runs to the Active Now divider; the field, note and heading keep 16 px off it themselves.
    let mut page = column![].spacing(8).padding(Padding {
        top: 16.0,
        left: 24.0,
        right: 0.0,
        bottom: 0.0,
    });
    // Discord's note shows once some account is blocked or ignored.
    let anyone = !ctx.state.discord_blocked.is_empty() || !ctx.state.discord_ignored.is_empty();
    if anyone && !ctx.friends.note_closed {
        page = page.push(blocked_note(ctx)).push(Space::new().height(4));
    }
    page = page
        .push(container(search).padding(Padding::ZERO.right(16)))
        .height(Length::Fill);
    let scroll = ctx
        .friends
        .scroll
        .unwrap_or(Scroll::new(ctx.look.window.height));
    let extra = if nobody { NONE_SHOWN } else { 0.0 };
    let spots = voice_spots(state);
    let mut rows = Rows::new(total + extra + 16.0);
    for line in sections::in_view(&lines, scroll) {
        match &line.entry {
            sections::Entry::Head(section, folded) => rows.push(
                crate::app::key(&format!("head:{}", section.key())),
                line.top,
                line.height,
                container(section_head(ctx, section, *folded)).padding(Padding::ZERO.right(16)),
            ),
            sections::Entry::Friend(friend) => rows.push(
                crate::app::key(&friend.id),
                line.top,
                line.height,
                container(friend_row(
                    ctx,
                    friend,
                    spots.get(friend.id.as_str()).copied(),
                ))
                .padding(Padding::ZERO.right(16)),
            ),
        }
    }
    if nobody {
        let words = if ctx.friends.filter.is_empty() {
            backcord_iced_kit::i18n::tr("None of your friends are around right now.")
        } else {
            backcord_iced_kit::i18n::tr("No friend's name matches that.")
        };
        rows.push(
            crate::app::key("friends-none"),
            total,
            NONE_SHOWN,
            container(text(words).size(14).color(theme.secondary)).padding([0, 8]),
        );
    }
    let list = crate::widgets::Settle::new(
        scroll_view(rows)
            .id(iced::widget::Id::new(LIST))
            .on_scroll(|viewport| Message::Friends(Event::Scrolled(viewport)))
            .height(Length::Fill),
        |message| match message {
            Message::Friends(Event::Scrolled(viewport)) => Some(viewport),
            _ => None,
        },
    );
    page.push(list).into()
}

/// The list's lines, as [`sections::sections`] and [`sections::place`]
/// make them from the friends shown, and their height in all.
fn list_lines<'a>(ctx: crate::ctx::Ctx<'a>) -> (Vec<sections::Placed<'a>>, f32) {
    let shown = friends_shown(ctx);
    let spots = voice_spots(ctx.state);
    let people: std::collections::HashMap<&str, usize> = ctx
        .state
        .rooms
        .iter()
        .filter(|room| room.voice && !room.people.is_empty())
        .map(|room| (room.id.as_str(), room.people.len()))
        .collect();
    let list = &ctx.layout.friends_list;
    let around = sections::Around {
        spots: &spots,
        people: &people,
        rest: if ctx.friends.all {
            backcord_iced_kit::i18n::tr("All Friends")
        } else {
            backcord_iced_kit::i18n::tr("Online")
        },
        searching: !ctx.friends.filter.trim().is_empty(),
        by_date: crate::settings::call_rules_page::friends_by_date(&ctx.layout.prefs),
    };
    let made = sections::sections(&shown, list, &around);
    // A search shows whom it finds in folded sections too.
    let none = std::collections::BTreeSet::new();
    let folded = if around.searching {
        &none
    } else {
        &list.collapsed
    };
    sections::place(made, folded, HEAD, ROW)
}

/// A section's heading, as Discord's: white, mixed case, set lower, its
/// name, an em dash and its count; with a chevron that folds it (a click
/// anywhere on it does), how many others share a voice channel's, and a
/// friend group's Edit Group.
fn section_head<'a>(
    ctx: crate::ctx::Ctx<'a>,
    section: &sections::Section<'a>,
    folded: bool,
) -> Element<'a, Message> {
    use backcord_iced_kit::i18n::t;
    let theme = ctx.look.theme;
    let key = section.key();
    let mut words = row![
        ctx.look.glyph(
            if folded {
                Icon::ChevronRight
            } else {
                Icon::ChevronDown
            },
            14,
            theme.secondary
        ),
        // A group's long name ends in "…", its others' count after it.
        crate::elide::elide(format!(
            "{} \u{2014} {}",
            section.title,
            section.friends.len()
        ))
        .size(14)
        .font(SEMIBOLD)
        .color(theme.text)
        .reserve(match section.kind {
            sections::Kind::Voice { others, .. } if others > 0 => 160.0,
            _ => 0.0,
        }),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    if let sections::Kind::Voice { others, .. } = section.kind
        && others > 0
    {
        let others = if others == 1 {
            t(format!("{others} other in voice"))
        } else {
            t(format!("{others} others in voice"))
        };
        words = words.push(text(others).size(13).color(theme.muted));
    }
    let tip = if folded {
        t(format!("Expand {}", section.title))
    } else {
        t(format!("Collapse {}", section.title))
    };
    let fold = iced::widget::tooltip(
        button(words)
            .padding([4, 6])
            .width(Length::Shrink)
            .on_press(Message::Friends(Event::Fold(key)))
            .style(controls::ink_style(theme.text, theme.text))
            .by_keys(tip.as_str(), theme.text),
        controls::tip(theme, tip),
        iced::widget::tooltip::Position::Top,
    )
    .gap(4);
    let mut head = row![fold, Space::new().width(Length::Fill)].align_y(Alignment::Center);
    if let sections::Kind::Group(id) = section.kind {
        head = head.push(
            ctx.look
                .icon_button(
                    Icon::Pencil,
                    backcord_iced_kit::i18n::tr("Edit Group"),
                    Message::Friends(Event::EditGroup(id.to_owned())),
                )
                .size(28.0, 16),
        );
    }
    container(head.padding(Padding::ZERO.right(20)))
        .height(HEAD)
        .padding(Padding::ZERO.top(7))
        .align_y(Alignment::Center)
        .into()
}

/// Discord's note over the friends: accounts blocked or ignored are in
/// the settings. It can be closed.
fn blocked_note<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let link = button(
        text(backcord_iced_kit::i18n::tr("Go to Settings"))
            .size(16)
            .font(SEMIBOLD)
            .color(theme.link),
    )
    .padding(0)
    .on_press(Message::Friends(Event::Settings))
    .style(controls::ink_style(theme.link, theme.link))
    .by_keys(backcord_iced_kit::i18n::tr("Go to Settings"), theme.text);
    let note = container(
        row![
            ctx.look.glyph(Icon::CircleInfoFilled, 20, theme.secondary),
            row![
                text(backcord_iced_kit::i18n::tr(
                    "Looking for accounts you've blocked or ignored?"
                ))
                .size(16)
                .font(SEMIBOLD)
                .color(theme.text),
                link
            ]
            .spacing(4)
            .width(Length::Fill)
            // The link under the words where both don't fit on a line.
            .wrap(),
            ctx.look
                .icon_button(
                    Icon::X,
                    backcord_iced_kit::i18n::tr("Dismiss"),
                    Message::Friends(Event::DismissNote)
                )
                .size(28.0, 18)
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    // 59 px with its words on one line, taller as they wrap.
    .padding(Padding::from([15.5, 0.0]).left(16).right(12))
    .width(Length::Fill)
    .align_y(Alignment::Center)
    .style(move |_| rounded(theme.sunken, 8.0));
    container(note)
        .padding(Padding::ZERO.left(6).right(20))
        .into()
}

/// Discord's Add Friend page, in place of the list while its tab is
/// chosen: the title, then the username and its button in one box.
fn add_friend_page<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let Some(dialog_state) = ctx.state.add_friend.as_ref() else {
        return Space::new().into();
    };
    let sending = dialog_state.sending;
    let name = &ctx.friends.add_name;
    // Spaces alone send nothing, nor a friend link while one is being taken.
    let ready = !sending
        && !name.trim().is_empty()
        && !(ctx.friends.link_busy && backcord_core::friend_link::code_in(name).is_some());
    let (ink, hint, selection) = (theme.text, theme.muted, theme.selection);
    let mut input = iced::widget::text_input(backcord_iced_kit::i18n::tr("Enter a username"), name)
        .id(iced::widget::Id::new(ADD_FIELD))
        .size(16)
        .padding(12)
        .width(Length::Fill)
        .on_input(|text| Message::Friends(Event::AddName(text)))
        .style(move |_, _| iced::widget::text_input::Style {
            background: iced::Color::TRANSPARENT.into(),
            border: iced::Border::default(),
            icon: ink,
            placeholder: hint,
            value: ink,
            selection,
        });
    if ready {
        input = input.on_submit(Message::Friends(Event::Send));
    }
    let send = action(
        theme,
        // Shorter where it would leave the username no room.
        if ctx.look.window.width - crate::conversation::navigation(ctx.layout) < NAMED {
            backcord_iced_kit::i18n::tr("Send request")
        } else {
            backcord_iced_kit::i18n::tr("Send Friend Request")
        },
        Kind::Primary,
        ready.then_some(Message::Friends(Event::Send)),
    )
    .small()
    .height(32.0);
    let (ground, line) = (theme.sunken, theme.line);
    // 56 px inside its 1 px border, the button 12 px from the right edge.
    let field = container(
        row![input, send]
            .spacing(12)
            .padding(Padding::ZERO.right(12))
            .align_y(Alignment::Center),
    )
    .height(58)
    .width(Length::Fill)
    .align_y(Alignment::Center)
    .style(move |_| crate::style::outlined(ground, line, 8.0));
    let mut page = column![
        container(
            text(backcord_iced_kit::i18n::tr("Add Friend"))
                .size(20)
                .font(BOLD)
                .color(theme.text)
        )
        .height(24)
        .align_y(Alignment::Center),
        // As tall as its lines: two where the page is narrow.
        text(backcord_iced_kit::i18n::tr(
            "You can add friends with their Discord username, or paste their friend link."
        ))
        .size(16)
        .font(SEMIBOLD)
        .color(theme.text),
        Space::new().height(8),
        field,
    ]
    .spacing(7)
    .padding(Padding {
        top: 20.0,
        left: 30.0,
        right: 30.0,
        bottom: 0.0,
    });
    let (note, ink) = match dialog_state {
        AddFriend { sending: true, .. } => (
            backcord_iced_kit::i18n::tr("Sending...").to_owned(),
            theme.muted,
        ),
        AddFriend {
            outcome: Some(Ok(name)),
            ..
        } => (
            backcord_iced_kit::i18n::t(format!("Sent {name} a friend request.")),
            crate::style::good(theme),
        ),
        AddFriend {
            outcome: Some(Err(error)),
            ..
        } => (backcord_iced_kit::i18n::t(error), theme.danger_text),
        _ => (String::new(), theme.muted),
    };
    if !note.is_empty() {
        page = page.push(text(note).size(14).color(ink));
    }
    match &ctx.friends.link_note {
        Some(Ok(name)) => {
            page = page.push(
                text(backcord_iced_kit::i18n::t(format!(
                    "You and {name} are friends now."
                )))
                .size(14)
                .color(crate::style::good(theme)),
            );
        }
        Some(Err(error)) => {
            page = page.push(
                text(backcord_iced_kit::i18n::t(error))
                    .size(14)
                    .color(theme.danger_text),
            );
        }
        None => {}
    }
    page = page
        .push(Space::new().height(24))
        .push(friend_link(ctx))
        .push(Space::new().height(24))
        .push(suggestions(ctx, &dialog_state.suggestions));
    // It scrolls where the suggestions are longer than the window.
    scroll_view(page.width(Length::Fill))
        .height(Length::Fill)
        .into()
}

/// Whom Discord suggests as friends, under Add Friend: each added with a
/// request or dismissed.
fn suggestions<'a>(
    ctx: crate::ctx::Ctx<'a>,
    suggestions: &'a backcord_core::application::FriendSuggestions,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let tr = backcord_iced_kit::i18n::tr;
    let note = |words: &'static str| text(words).size(14).color(theme.muted);
    let mut part = column![
        text(tr("PEOPLE YOU MAY KNOW"))
            .size(12)
            .font(BOLD)
            .color(theme.muted)
    ]
    .spacing(6);
    if let Some(error) = &suggestions.error {
        part = part.push(
            text(backcord_iced_kit::i18n::t(error))
                .size(14)
                .color(theme.danger_text),
        );
    }
    let people = match &suggestions.people {
        None => {
            return part
                .push(crate::form::coming(theme, tr("Loading...")))
                .into();
        }
        Some(Err(error)) => {
            return part
                .push(
                    text(backcord_iced_kit::i18n::t(error))
                        .size(14)
                        .color(theme.danger_text),
                )
                .push(
                    action(
                        theme,
                        tr("Try Again"),
                        Kind::Plain,
                        Some(Message::Friends(Event::Suggestions)),
                    )
                    .small(),
                )
                .into();
        }
        Some(Ok(people)) => people,
    };
    let mut shown = suggested(ctx.state, people).peekable();
    if shown.peek().is_none() {
        return part
            .push(note(tr("Discord has no one to suggest right now.")))
            .into();
    }
    for person in shown {
        let busy = suggestions.busy.contains(&person.id);
        part = part.push(suggestion_row(ctx, person, busy));
    }
    part.push(Space::new().height(20)).into()
}

/// The people suggested who aren't friends, blocked or asked already, which
/// may have changed since the list came.
fn suggested<'a>(
    state: &'a backcord_core::application::AppState,
    people: &'a [backcord_core::chat::FriendSuggestion],
) -> impl Iterator<Item = &'a backcord_core::chat::FriendSuggestion> {
    people.iter().filter(move |person| {
        state.relation(&person.id) == backcord_core::application::Relation::Stranger
            && !state.is_blocked(&person.id)
    })
}

/// Someone suggested: who they are, why, and what to do about it.
fn suggestion_row<'a>(
    ctx: crate::ctx::Ctx<'a>,
    person: &'a backcord_core::chat::FriendSuggestion,
    busy: bool,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let tr = backcord_iced_kit::i18n::tr;
    let mut about = person.username.clone();
    if let Some(name) = person
        .known_as
        .as_ref()
        .filter(|name| **name != person.name && **name != person.username)
    {
        about.push_str(" · ");
        about.push_str(name);
    }
    match person.mutual_friends {
        0 => {}
        1 => {
            about.push_str(" · ");
            about.push_str(tr("1 mutual friend"));
        }
        count => {
            about.push_str(" · ");
            about.push_str(&backcord_iced_kit::i18n::t(format!(
                "{count} mutual friends"
            )));
        }
    }
    row![
        ctx.avatar(Some(&person.avatar), &person.name, 40.0, 20.0, 1.0),
        column![
            crate::elide::elide(person.name.as_str())
                .size(16)
                .font(MEDIUM)
                .color(theme.text),
            crate::elide::elide(about).size(14).color(theme.muted),
        ]
        .spacing(1)
        .width(Length::Fill),
        action(
            theme,
            tr("Add Friend"),
            Kind::Primary,
            (!busy).then(|| Message::Friends(Event::AddSuggested(person.id.clone()))),
        )
        .small()
        .height(32.0),
        action(
            theme,
            tr("Dismiss"),
            Kind::Plain,
            (!busy).then(|| Message::Friends(Event::DismissSuggested(person.id.clone()))),
        )
        .small()
        .height(32.0),
    ]
    .spacing(12)
    .padding([6, 0])
    .align_y(Alignment::Center)
    .into()
}

/// Add Friend's friend link: a link anyone opens to become your friend,
/// made, copied and revoked here.
fn friend_link<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let tr = backcord_iced_kit::i18n::tr;
    let busy = ctx.friends.link_busy;
    let mut part = column![
        text(tr("YOUR FRIEND LINK")).size(12).font(BOLD).color(theme.muted),
        text(tr(
            "Anyone who opens it becomes your friend, without a request. Send it only to people you know."
        ))
        .size(14)
        .color(theme.secondary),
    ]
    .spacing(6);
    let line: Element<'a, Message> = match &ctx.friends.link {
        Some(Ok(link)) => {
            let mut about = String::new();
            if let Some(date) = link.expires.as_deref().and_then(|at| at.get(..10)) {
                let parts: Vec<&str> = date.split('-').collect();
                if let [year, month, day] = parts[..] {
                    about = backcord_iced_kit::i18n::t(format!("Works until {day}/{month}/{year}"));
                }
            }
            if let Some(left) = link.uses_left {
                if !about.is_empty() {
                    about.push_str(" · ");
                }
                about.push_str(&backcord_iced_kit::i18n::t(format!("{left} uses left")));
            }
            let (ground, edge) = (theme.sunken, theme.line);
            column![
                container(
                    row![
                        text(link.url.clone())
                            .size(15)
                            .color(theme.text)
                            .wrapping(text::Wrapping::WordOrGlyph)
                            .width(Length::Fill),
                        action(
                            theme,
                            tr("Copy"),
                            Kind::Primary,
                            Some(Message::Friends(Event::CopyLink))
                        )
                        .small()
                        .height(32.0),
                        action(
                            theme,
                            tr("Revoke"),
                            Kind::Danger,
                            (!busy).then_some(Message::Friends(Event::RevokeLinks)),
                        )
                        .small()
                        .height(32.0),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .padding(Padding::from([8, 12]))
                .style(move |_| crate::style::outlined(ground, edge, 8.0)),
                text(about).size(12).color(theme.muted),
            ]
            .spacing(6)
            .into()
        }
        other => {
            let mut line = row![
                action(
                    theme,
                    tr("Create Friend Link"),
                    Kind::Primary,
                    (!busy).then_some(Message::Friends(Event::MakeLink)),
                )
                .small()
                .height(32.0)
            ]
            .spacing(12)
            .align_y(Alignment::Center);
            if let Some(Err(error)) = other {
                line = line.push(
                    text(backcord_iced_kit::i18n::t(error))
                        .size(14)
                        .color(theme.danger_text),
                );
            }
            line.into()
        }
    };
    part = part.push(line);
    part.into()
}

/// A friend in the list: ruled from the one above unless pointed at; a
/// click opens their DM.
fn friend_row<'a>(
    ctx: crate::ctx::Ctx<'a>,
    friend: &'a Friend,
    spot: Option<(&'a str, &'a str, &'a str)>,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let pointed = ctx.pointed.member.as_deref() == Some(friend.id.as_str());
    let surface = if pointed { theme.hover } else { theme.chat };
    let presence = friend.presence.unwrap_or(Presence::Offline);
    let face = Face::new(friend.avatar.as_deref(), &friend.name, 32.0)
        .decoration(
            ctx.state.cosmetics.decoration(friend.decoration.as_deref()),
            true,
        )
        .dot(Some((presence, rgb(surface), Point::new(20.0, 20.0))));
    let mut name = row![
        crate::elide::elide(friend.name.as_str())
            .size(16)
            .font(BOLD)
            .color(theme.text)
    ]
    .spacing(4)
    .align_y(Alignment::Center);
    // Platform Indicators: where they're online.
    if let Some(platforms) = ctx.platforms(&friend.id, 14, 1.0) {
        name = name.push(platforms);
    }
    let status = Status::of(friend.activity.as_deref());
    // Typing Friends: one typing in your DM says so in place of the status.
    let typing = backcord_core::extras::typing_friends()
        && ctx
            .state
            .rooms
            .iter()
            .find(|room| room.direct && room.person.as_deref() == Some(friend.id.as_str()))
            .and_then(|room| ctx.state.typing.get(&room.id))
            .is_some_and(|names| !names.is_empty());
    let sub: Element<'a, Message> = match (spot, status.is_empty()) {
        _ if typing => text(backcord_iced_kit::i18n::tr("Typing to you…"))
            .size(14)
            .font(BOLD)
            .color(theme.text)
            .into(),
        (Some(spot), true) => ctx.voice_spot(spot, 13.0, false),
        (spot, false) => {
            let mut line = row![].spacing(4).align_y(Alignment::Center);
            if let Some(spot) = spot {
                line = line.push(ctx.voice_spot(spot, 13.0, true));
            }
            line.push(ctx.status_line(
                status,
                StatusInk::words(13.0, iced::Font::default(), theme.muted),
            ))
            .into()
        }
        (None, true) => text(presence_word(presence))
            .size(14)
            .color(theme.muted)
            .into(),
    };
    let message = Message::Friends(Event::Message(friend.id.clone()));
    // Discord's buttons have no ground at rest, sit 10 px apart and 2 px
    // lower, the second the friend's menu behind a kebab.
    let round = |icon, label, message: Message| {
        let face = button(ctx.look.glyph(icon, 20, theme.secondary).boxed(36))
            .padding(0)
            .width(36)
            .height(36)
            .on_press(message)
            .style(lit_style(None, theme.active, 18.0))
            .by_keys(label, theme.text);
        iced::widget::tooltip(
            face,
            controls::tip(theme, label),
            iced::widget::tooltip::Position::Bottom,
        )
        .gap(6)
    };
    let buttons = row![
        round(
            Icon::MessageCircle,
            backcord_iced_kit::i18n::tr("Message"),
            message.clone()
        ),
        round(
            Icon::EllipsisVertical,
            backcord_iced_kit::i18n::tr("More"),
            Message::Friends(Event::Menu(friend.id.clone()))
        )
    ]
    .spacing(10);
    // Sort Friends by Date: since when, before the buttons.
    let since = crate::settings::call_rules_page::friend_date(&ctx.layout.prefs, friend.since);
    let content = row![
        ctx.person(Person::new(face, name).sub(sub)),
        text(since)
            .size(13)
            .color(theme.muted)
            .wrapping(text::Wrapping::None),
        container(buttons).padding(Padding::ZERO.top(2))
    ]
    .spacing(12)
    .padding(Padding::ZERO.right(20))
    .height(ROW)
    .align_y(Alignment::Center);
    let ground = theme.hover;
    let row_face = button(content)
        .padding(0)
        .width(Length::Fill)
        .on_press(message.clone())
        .style(crate::controls::lit_style(None, ground, 8.0));
    // One stop for the row: the Menu key on it opens what More does.
    let row_face = crate::widgets::press::key_button(
        friend.name.as_str(),
        theme.text,
        8.0,
        Some(message),
        row_face,
    );
    // Discord rules the rows from 6 px in to 20 px short of the right.
    let line = theme.line;
    let mut layers = stack![row_face];
    if !pointed {
        layers = layers.push(
            container(controls::bar(line, Length::Fill, 1))
                .padding(Padding::ZERO.left(6).right(20)),
        );
    }
    let id = friend.id.clone();
    let area = mouse_area(layers)
        .on_enter(Message::Members(crate::members::Event::Point(
            friend.id.clone(),
            true,
        )))
        .on_exit(Message::Members(crate::members::Event::Point(
            friend.id.clone(),
            false,
        )));
    RightPress::new(area, move |_| Message::Friends(Event::Menu(id.clone()))).into()
}

/// The dialog that adds a Discord friend by username.
pub fn add_friend_view<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let dialog_state = ctx.state.add_friend.as_ref()?;
    if add_page(ctx) {
        return None;
    }
    let theme = ctx.look.theme;
    let close = ctx.look.icon_button(
        Icon::X,
        backcord_iced_kit::i18n::tr("Close"),
        Message::Friends(Event::CloseAdd),
    );
    let sending = dialog_state.sending;
    let name = &ctx.friends.add_name;
    let mut input = field(
        theme,
        ADD_FIELD,
        backcord_iced_kit::i18n::tr("Username"),
        name,
        false,
        true,
    )
    .size(16)
    .padding(10)
    .on_input(|text| Message::Friends(Event::AddName(text)));
    if !sending && !name.trim().is_empty() {
        input = input.on_submit(Message::Friends(Event::Send));
    }
    let send = action(
        theme,
        backcord_iced_kit::i18n::tr("Send request"),
        Kind::Primary,
        (!sending && !name.trim().is_empty()).then_some(Message::Friends(Event::Send)),
    );
    let mut body = column![
        row![
            text(backcord_iced_kit::i18n::tr("Add a friend"))
                .size(18)
                .font(BOLD)
                .color(theme.text)
                .width(Length::Fill),
            close
        ]
        .align_y(Alignment::Center),
        text(backcord_iced_kit::i18n::tr(
            "Send someone a friend request on Discord with their username."
        ))
        .size(14)
        .color(theme.secondary),
        row![input, send].spacing(8).align_y(Alignment::Center),
    ]
    .spacing(12)
    .padding(20);
    let (note, ink) = match dialog_state {
        AddFriend { sending: true, .. } => (
            backcord_iced_kit::i18n::tr("Sending...").to_owned(),
            theme.muted,
        ),
        AddFriend {
            outcome: Some(Ok(name)),
            ..
        } => (
            backcord_iced_kit::i18n::t(format!("Sent {name} a friend request.")),
            crate::style::good(theme),
        ),
        AddFriend {
            outcome: Some(Err(error)),
            ..
        } => (backcord_iced_kit::i18n::t(error), theme.danger_text),
        _ => (String::new(), theme.muted),
    };
    if !note.is_empty() {
        body = body.push(text(note).size(14).color(ink));
    }
    let width = ADD_WIDTH.min(ctx.look.window.width - 48.0);
    Some(dialog(
        theme,
        body.into(),
        width,
        Message::Friends(Event::CloseAdd),
    ))
}

/// The friends shown: those around, or all, whose names hold the
/// search's text.
fn friends_shown<'a>(ctx: crate::ctx::Ctx<'a>) -> Vec<&'a Friend> {
    let typed = ctx.friends.filter.trim().to_lowercase();
    // As the switcher reads names too: "zoe" finds "Zoë".
    let query = backcord_core::name_search::fold(&typed);
    let mut name = String::new();
    ctx.state
        .friends
        .iter()
        .filter(|friend| ctx.friends.all || around(friend))
        .filter(|friend| {
            if typed.is_empty() || friend.name.to_lowercase().contains(&typed) {
                return true;
            }
            backcord_core::name_search::fold_into(&friend.name, &mut name);
            !query.is_empty() && name.contains(&query)
        })
        .collect()
}
