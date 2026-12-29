//! Profiles: the card a member's line, a message's author or a friend
//! opens; the same card docked beside a one-to-one DM; and the full profile
//! over the window, the card down its left and tabs of what they do and
//! share.
//!
//! [`look`] works out what a profile shows once each time the core's view
//! of it changes; `body` draws the card in each of its three places;
//! `bump` what stands before a blocked or ignored person's;
//! `full` the full profile's tabs and [`wishlist`] its Wishlist's;
//! `activity` an activity's card;
//! [`editor`] the profile editor, drawn with the card's parts,
//! [`name_style`] its Display Name Style window and [`typing_style`] its
//! Custom Typing Indicator window.

pub(crate) mod activity;
pub mod body;
mod bump;
mod cosmetic;
pub(crate) use cosmetic::{cycle_time, layer_shown, next_change};
pub mod editor;
mod full;
pub mod look;
pub mod name_style;
pub mod typing_style;
pub(crate) mod wishlist;

use crate::widgets::scroll_view;
use std::{cell::RefCell, collections::HashMap, sync::Arc};

use backcord_core::{
    application::{Action, NoteLoad, ProfileTab, ProfileView},
    chat,
};
use iced::{
    Alignment, Element, Length, Point, Task,
    advanced::{graphics::text::Version, image::Handle},
    widget::{column, container, opaque, row, stack},
};

use crate::{
    app::{App, Message},
    controls::{Kind, action},
    ctx::{Cx, Focus, Request},
    looks, paint,
    pictures::shared,
    style::card_shadow,
    widgets::{
        Place,
        come::{self, Arrivals, How},
    },
};
use look::{Look, Tab};

/// The card's width beside a list.
pub const WIDTH: f32 = 300.0;
/// The panel beside a one-to-one DM, and the card's inset in it where it
/// wears no frame.
pub const PANEL_WIDTH: f32 = 320.0;
const PANEL_INSET: f32 = 8.0;
/// The panel's View Full Profile button, and the room it keeps.
const PANEL_BUTTON: f32 = 40.0;
const PANEL_FOOT: f32 = 56.0;
/// The card's edge under what scrolls in it, as tall as its corners are
/// round: whatever it's scrolled to, nothing runs into them.
const FOOT: f32 = 12.0;
/// The full profile's card, for the tests.
pub(crate) const SIDE_CARD: &str = "profile-side-card";
/// What scrolls in it, and the note with its title, for them too.
pub(crate) const SIDE_BODY: &str = "profile-side-body";
pub(crate) const NOTE_BOX: &str = "profile-note-box";
/// The message box's id, and the note's.
pub const MESSAGE_FIELD: &str = "profile-message";
pub const NOTE_FIELD: &str = "profile-note";

/// Where a profile shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// A card beside a list or a message.
    Card,
    /// The full profile's left column.
    Side,
    /// Docked beside a one-to-one DM.
    Docked,
}

impl Mode {
    /// It shows everything: the bio in full, the dates.
    fn full(self) -> bool {
        self != Mode::Card
    }

    fn large(self) -> bool {
        self == Mode::Side
    }
}

/// What a one-to-one DM's opening does about its person, as Discord's:
/// befriend them or accept their request, ignore their request, unfriend
/// or block them (both asked first), or unblock them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relate {
    Befriend,
    Ignore,
    Unfriend,
    Block,
    Unblock,
}

/// What's done on a profile.
#[derive(Clone, Debug)]
pub enum Event {
    /// The full profile, on a tab or the first: from the card, or from the
    /// DM's panel.
    Enlarge(Option<Tab>, bool),
    Close,
    /// Show Profile, on what stands before a blocked or ignored person's;
    /// the second, on the panel beside their DM.
    Reveal,
    RevealPanel,
    /// Try Again, when Discord didn't share the rest of a profile: the
    /// panel's beside a DM, or the card's.
    Retry(bool),
    /// What a one-to-one DM's opening does about its person, by their id.
    Relate(String, Relate),
    Message(String),
    /// Their menu, from the More or Friends button, where it was pressed.
    More(String),
    /// Ctrl+C on the name or username selected.
    Copy(String),
    /// A right click on the name or username selected: Copy, with it.
    CopyMenu(String),
    /// A right click on a bio, by its selection row
    /// ([`body::bio_row`]): Copy what's selected of it, Copy Text, and
    /// on a link Copy Link and Open Link.
    BioMenu(usize),
    /// The message box's text, and Enter in it.
    Field(String),
    Send,
    /// The note's text, and Enter in it.
    Note(String),
    SaveNote,
    /// The field pressed while it says the note didn't come.
    LoadNote,
    Tab(Tab),
    /// The Shop, on a wishlist's item by its SKU, or at its top.
    OpenShop(Option<String>),
    /// Try Again, when a wishlist didn't load.
    WishlistRetry,
    /// A wishlist's item picked up, by its place, or let go.
    WishLifted(Option<usize>),
    /// It was let go in another's place: from where to where.
    WishMoved(usize, usize),
    /// A game on this account's own board let go at another place.
    MoveGame(chat::BoardList, String, usize),
    /// A wishlist's tiles were scrolled.
    WishlistScrolled(iced::widget::scrollable::Viewport),
    /// A mutual friend's profile: in full from the full profile.
    Friend(String),
    Server(String),
    /// Mutual Group DMs: a shared group DM, by room id, to open.
    OpenGroup(String),
    /// An activity's more menu on the card, with Manage Privacy for one's
    /// own game.
    ActivityMenu(bool),
    /// An activity's Rich Presence button whose link Discord must be asked.
    ActivityButton {
        user: String,
        session: String,
        application: String,
        at: usize,
    },
    /// Listen Along on someone's Spotify song.
    ListenAlong(String),
    /// Ask to Join on someone's joinable game.
    AskToJoin {
        user: String,
        application: String,
        party: Option<String>,
    },
    /// Its View All Activity and Manage Privacy.
    AllActivity,
    ActivityPrivacy,
    /// Show all their roles, or only the first.
    Roles,
    /// Clickable Roles: a role's chip pressed, by its id: the card of who
    /// holds it, at the press.
    Role(String),
    /// The roles' "+", by whose profile it is: a menu of the roles this
    /// account may give them. A role's X, by their id and the role's: it
    /// takes the role away.
    AddRole(String),
    RemoveRole(String, String),
    Bubble(bool),
    /// The status's bubble clicked: the message box replies to it, as
    /// Discord's Reply to status.
    ReplyToStatus,
    /// A layer of a playing effect shows or goes, by the clock's
    /// generation it was asked in.
    EffectTick(u64),
    /// The header's profile button: the panel beside a DM shows or goes.
    TogglePanel,
    /// Edit Profile on one's own: the card or full profile goes and the
    /// editor opens.
    EditProfile,
    Editor(editor::Event),
}

/// An activity's more menu's width.
pub(crate) const ACTIVITY_MENU: f32 = 170.0;

/// The floating card: whose, where.
pub struct Card {
    pub user: String,
    pub at: Point,
    /// It opened before Discord's profile came, and has room to grow
    /// without moving up.
    grows: bool,
}

/// The height a card that's still to grow is placed for.
const CARD_ROOM: f32 = 360.0;

impl Card {
    /// `content` where the card opened.
    fn place<'a>(&self, content: Element<'a, Message>) -> Element<'a, Message> {
        Place::new(content, self.at, 8.0)
            .reserve(if self.grows { CARD_ROOM } else { 0.0 })
            .into()
    }
}

/// One picture's handles, by the size each is drawn at.
type Sizes = HashMap<(u32, u32), Handle>;

/// A profile on screen: what it shows, and what it alone draws, let go of
/// when it closes.
pub struct Shown {
    pub look: Look,
    /// Its pictures at the sizes it draws them, by address.
    pictures: RefCell<HashMap<String, Sizes>>,
    /// The name drawn with its whole style, at each size it shows at (the
    /// editor's card and its tile), and what it was drawn of.
    name: RefCell<Vec<StyledName>>,
    /// Pictures chosen in the editor, not yet sent or just saved, by the
    /// names its card gives them.
    picked: RefCell<HashMap<String, Arc<backcord_core::chat::Picture>>>,
    /// The avatar's colour, by its address, once it has arrived.
    avatar_colour: RefCell<Option<(String, u32)>>,
    /// It's the account's own card in its popover, whose menu has Edit
    /// Profile, so the card doesn't.
    popover: bool,
    /// How its parts come in; none for one that only previews.
    came: Option<Arrivals>,
}

impl Shown {
    fn new(look: Look) -> Self {
        Self {
            look,
            pictures: Default::default(),
            name: Default::default(),
            picked: Default::default(),
            avatar_colour: Default::default(),
            popover: false,
            came: None,
        }
    }

    /// Takes in the pictures picked in the editor, by the names its card
    /// gives them; what was drawn of those gone goes.
    fn pick(&mut self, picked: HashMap<String, Arc<chat::Picture>>) {
        let gone = |url: &str| url.starts_with(editor::PICKED) && !picked.contains_key(url);
        self.pictures.get_mut().retain(|url, _| !gone(url));
        self.avatar_colour.get_mut().take_if(|(url, _)| gone(url));
        *self.picked.get_mut() = picked;
    }

    /// Whether `url` names a picture picked in the editor.
    fn picks(&self, url: Option<&str>) -> bool {
        url.is_some_and(|url| self.picked.borrow().contains_key(url))
    }

    /// The avatar `size` across, one just picked in the editor too, for
    /// [`crate::ctx::Ctx::face`].
    pub(crate) fn face(&self, size: f32) -> crate::pictures::Face<'_> {
        let profile = self.look.profile();
        let url = profile.avatar.as_deref();
        crate::pictures::Face {
            picked: url.and_then(|url| self.picked.borrow().get(url).cloned()),
            ..crate::pictures::Face::new(url, &profile.name, size)
        }
    }

    /// One whose parts come in as it opens.
    fn arriving(look: Look) -> Self {
        Self {
            came: Some(Arrivals::default()),
            ..Self::new(look)
        }
    }

    /// `what`, its part `id` ([`Arrivals::part`]), coming in after the
    /// `order` before it.
    fn part<'a>(
        &'a self,
        what: impl Into<Element<'a, Message>>,
        id: u32,
        order: u32,
        how: How,
    ) -> Element<'a, Message> {
        match &self.came {
            Some(came) => came.part(what, id, order, how),
            None => what.into(),
        }
    }

    /// `what`, which stands for its part `id` until it comes, and fades out
    /// under it then ([`Arrivals::melts`]).
    fn bone<'a>(&'a self, what: impl Into<Element<'a, Message>>, id: u32) -> Element<'a, Message> {
        match &self.came {
            Some(came) => came.bone(what, id),
            None => what.into(),
        }
    }

    /// `parts`, all its card's, with what stood for the late ones going
    /// under them.
    fn melts<'a>(&'a self, parts: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
        match &self.came {
            Some(came) => came.melts(parts),
            None => parts.into(),
        }
    }

    /// Takes in its view changing to `view`: opened large its parts come in
    /// again, and what was still being asked for comes in as it's there.
    fn follow(&self, view: &ProfileView) {
        let Some(came) = &self.came else {
            return;
        };
        let before = &self.look.view;
        if before.large != view.large {
            came.restart();
        } else if before.loading && !before.kept && !view.loading {
            came.fill();
        }
    }
}

struct StyledName {
    name: String,
    /// The style, its size, the font system's
    /// version (a font loaded since for a script the name uses draws it
    /// again), and whether the theme is dark, which its colours are made
    /// readable on.
    key: (Option<chat::NameStyle>, u32, Version, bool),
    picture: paint::NamePicture,
}

/// What the profiles on screen keep beyond the core's state.
#[derive(Default)]
pub struct Profiles {
    /// The core's `profile`, as the card or the full profile shows it.
    pub shown: Option<Shown>,
    /// The core's `panel_profile`, beside a one-to-one DM.
    pub panel: Option<Shown>,
    /// The full profile's tab chosen, and the tab and person told to the
    /// core last.
    pub tab: Option<Tab>,
    told: Option<(String, Tab)>,
    /// The message box's and the note's text, and whose note it is.
    pub field: String,
    pub note: String,
    note_of: String,
    /// Whether `note` was typed in since it was the profile's: only then
    /// is it saved, and until then it follows the profile's as it loads.
    note_typed: bool,
    /// All their roles show, not the first few and how many more.
    pub roles_open: bool,
    pub bubble: bool,
    /// The message box replies to their custom status: what it sends
    /// quotes it.
    pub status_reply: bool,
    /// When the cards' effects began to play.
    effect: cosmetic::EffectClock,
    /// The profile editor, while the core has one open.
    pub editor: crate::slot::Slot<editor::Editor>,
    /// The account's own profile as its popover shows it, while it's open.
    pub account: Option<(Arc<chat::Profile>, Shown)>,
    /// The floating card, while it shows.
    pub card: Option<Card>,
    /// The blocked or ignored person whose profile was asked for all the
    /// same, by their id, until it closes; and the one beside their DM.
    revealed: Option<String>,
    panel_revealed: Option<String>,
}

impl Profiles {
    /// The account was left: what was typed on its cards goes. The editor
    /// closes with the core's.
    pub(crate) fn account_left(&mut self) {
        *self = Self {
            editor: std::mem::take(&mut self.editor),
            // Its timers are told apart by their number.
            effect: std::mem::take(&mut self.effect),
            ..Self::default()
        };
    }

    /// Opens `user`'s card at `at`.
    pub fn open_card(&mut self, user: String, at: Point, cx: &mut Cx<'_>) {
        cx.dispatch(Action::ShowProfile {
            user: user.clone(),
            large: false,
        });
        let grows = cx.state().profile.as_ref().is_some_and(|view| view.loading);
        self.card = Some(Card { user, at, grows });
        self.field.clear();
        self.status_reply = false;
        self.restart_effect();
    }

    /// The full profile's tab, once per tab and person: Board, Activity and
    /// Wishlist ask Discord for what they show. The tab is settled as the
    /// profile opens and as another person's shows in it, so a Board that
    /// comes with Discord's answer doesn't take over, and a chosen tab
    /// that goes falls back to the first for good.
    fn tell_tab(&mut self, cx: &mut Cx<'_>) {
        let Some(shown) = self.shown.as_ref().filter(|shown| shown.look.view.large) else {
            self.told = None;
            return;
        };
        let look = &shown.look;
        let other = self
            .told
            .as_ref()
            .is_some_and(|(person, _)| *person != look.profile().id);
        if other || self.tab.is_none_or(|tab| !look.tabs.contains(&tab)) {
            self.tab = Some(look.tabs[0]);
        }
        let tab = self.tab_for(&shown.look);
        let told = (shown.look.profile().id.clone(), tab);
        if self.told.as_ref() == Some(&told) {
            return;
        }
        self.told = Some(told);
        let tab = match tab {
            Tab::Activity => ProfileTab::Activity,
            Tab::Board => ProfileTab::Board,
            Tab::Wishlist => ProfileTab::Wishlist,
            Tab::Friends | Tab::Servers => return,
        };
        cx.dispatch(Action::OpenProfileTab(tab));
    }

    /// The tab the full profile shows: the one chosen while it's there,
    /// else the first.
    pub fn tab_for(&self, look: &Look) -> Tab {
        self.tab
            .filter(|tab| look.tabs.contains(tab))
            .unwrap_or(look.tabs[0])
    }

    /// The note typed on the shown profile goes to the core, if it
    /// changed: as Enter does, before the profile closes or changes.
    fn save_note(&self, cx: &mut Cx<'_>) {
        let Some(shown) = &self.shown else {
            return;
        };
        let profile = shown.look.profile();
        // Only what was typed on this person: never a note that was
        // someone else's, nor one still loading.
        if self.note_typed && self.note_of == profile.id && self.note != profile.note {
            let (user, note) = (profile.id.clone(), self.note.clone());
            cx.dispatch(Action::SaveNote { user, note });
        }
    }

    /// Whether Discord told this account's note on the shown person.
    fn note_known(&self) -> bool {
        self.shown
            .as_ref()
            .is_some_and(|shown| shown.look.view.note_load == NoteLoad::Came)
    }

    /// Escape: what was typed in the note goes back to what's kept.
    pub fn revert_note(&mut self) {
        if let Some(shown) = &self.shown {
            self.note = shown.look.profile().note.clone();
        }
        self.note_typed = false;
    }

    /// What's done on a profile. Its More, an activity's menu, Manage
    /// Privacy, a server's card and the editor are the root's
    /// (`App::profile_event`).
    pub fn update(&mut self, event: Event, cx: &mut Cx<'_>) -> Task<Message> {
        match event {
            Event::Reveal => {
                self.revealed = self
                    .shown
                    .as_ref()
                    .map(|shown| shown.look.profile().id.clone());
            }
            Event::RevealPanel => {
                self.panel_revealed = self
                    .panel
                    .as_ref()
                    .map(|shown| shown.look.profile().id.clone());
            }
            Event::Retry(panel) => cx.dispatch(Action::RetryProfile { panel }),
            Event::Enlarge(tab, panel) => {
                self.save_note(cx);
                self.tab = tab;
                if panel {
                    let Some(room) = cx.state().selected.clone() else {
                        return Task::none();
                    };
                    cx.dispatch(Action::ShowDmProfile(room));
                } else {
                    cx.dispatch(Action::EnlargeProfile);
                }
                self.card = None;
                self.restart_effect();
            }
            Event::Close => {
                self.save_note(cx);
                cx.dispatch(Action::CloseProfile);
                self.card = None;
                cx.request(Request::Focus(Focus::Default));
            }
            Event::Relate(user, relate) => {
                use backcord_core::{application::PersonAsk, chat::RelationshipChange};
                let location = crate::person_menu::CONTEXT_MENU;
                let ask = |ask| Action::AskPerson {
                    user: user.clone(),
                    ask,
                    location,
                };
                cx.dispatch(match relate {
                    Relate::Befriend => Action::Befriend(user.clone()),
                    Relate::Ignore => Action::RemoveFriendRequest(user.clone()),
                    Relate::Unfriend => ask(PersonAsk::Unfriend),
                    Relate::Block => ask(PersonAsk::Block),
                    Relate::Unblock => Action::ChangeRelationship {
                        user: user.clone(),
                        change: RelationshipChange::Unblock,
                        location,
                    },
                });
            }
            Event::Message(user) => {
                self.save_note(cx);
                cx.dispatch(Action::CloseProfile);
                cx.dispatch(Action::MessagePerson(user));
            }
            Event::OpenGroup(room) => {
                self.save_note(cx);
                cx.dispatch(Action::CloseProfile);
                cx.dispatch(Action::SelectRoom(room));
            }
            Event::More(user) => cx.request(Request::PersonMenu {
                user,
                location: crate::person_menu::PROFILE_OVERFLOW,
            }),
            Event::Field(text) => {
                self.field = text;
                return Task::none();
            }
            Event::Copy(text) => return iced::clipboard::write(text),
            Event::Send => {
                let user = self
                    .card
                    .as_ref()
                    .map(|card| card.user.clone())
                    .or_else(|| {
                        self.panel
                            .as_ref()
                            .map(|shown| shown.look.profile().id.clone())
                    });
                let Some(user) = user else {
                    return Task::none();
                };
                if self.field.trim().is_empty() {
                    return Task::none();
                }
                let mut text = std::mem::take(&mut self.field);
                // A reply to their status quotes it, so the DM says what
                // it answers.
                let status = [&self.shown, &self.panel]
                    .into_iter()
                    .flatten()
                    .find(|shown| shown.look.profile().id == user)
                    .map(|shown| shown.look.thought.words.trim())
                    .filter(|words| !words.is_empty());
                if std::mem::take(&mut self.status_reply)
                    && let Some(status) = status
                {
                    text = status_reply(status, &text);
                }
                self.card = None;
                cx.dispatch(Action::MessageFromProfile { user, text });
            }
            // Only over a note that's known.
            Event::Note(_) if !self.note_known() => return Task::none(),
            Event::LoadNote => {
                if let Some(shown) = &self.shown {
                    cx.dispatch(Action::LoadNote(shown.look.profile().id.clone()));
                }
            }
            Event::Note(text) => {
                self.note = text;
                self.note_typed = true;
                return Task::none();
            }
            Event::SaveNote => {
                self.save_note(cx);
                self.note_typed = false;
            }
            Event::Tab(tab) => {
                self.tab = Some(tab);
                self.tell_tab(cx);
            }
            Event::Friend(user) => {
                self.save_note(cx);
                let large = self
                    .shown
                    .as_ref()
                    .is_some_and(|shown| shown.look.view.large);
                self.tab = None;
                cx.dispatch(Action::ShowFriendProfile { user, large });
            }
            // The card's person's full profile, on its Activity tab.
            Event::AllActivity => {
                return self.update(Event::Enlarge(Some(Tab::Activity), false), cx);
            }
            Event::Roles => {
                self.roles_open = !self.roles_open;
                cx.touch();
            }
            // The root opens it, at the press (`App::profile_event`).
            Event::Role(_) => {}
            // Reduce motion holds effects still, with nothing to time.
            Event::EffectTick(_) if cx.layout.prefs.reduce_motion == Some(true) => {
                self.effect.held = true;
                return Task::none();
            }
            Event::EffectTick(generation) => return self.effect_tick(generation, cx.state()),
            Event::Bubble(pointed) => {
                self.bubble = pointed;
                return Task::none();
            }
            Event::ReplyToStatus => {
                self.status_reply = true;
                return iced::widget::operation::focus(iced::widget::Id::new(MESSAGE_FIELD));
            }
            Event::EditProfile => {
                cx.dispatch(Action::CloseProfile);
                self.card = None;
                cx.dispatch(Action::EditProfile);
            }
            Event::TogglePanel if cx.layout.reading.on => {
                // For as long as it's read: what's kept stays.
                let hidden = !cx.state().profile_panel;
                let reading = &mut cx.layout.reading;
                reading.profile = hidden || !reading.profile;
                if hidden {
                    reading.panel_raised = true;
                    cx.dispatch(Action::ShowProfilePanel(true));
                }
                cx.touch();
            }
            Event::TogglePanel => {
                let shown = !cx.state().profile_panel;
                cx.keep("profile_panel_hidden", !shown);
                cx.dispatch(Action::ShowProfilePanel(shown));
            }
            Event::ActivityButton {
                user,
                session,
                application,
                at,
            } => cx.dispatch(Action::ActivityButton {
                user,
                session,
                application,
                at,
            }),
            Event::ListenAlong(user) => cx.dispatch(Action::ListenAlong {
                user,
                message: None,
            }),
            Event::AskToJoin {
                user,
                application,
                party,
            } => cx.dispatch(Action::AskToJoin {
                user,
                application,
                party,
            }),
            // The profile is of the open channel's server.
            Event::RemoveRole(user, role) => {
                if let Some(place) = cx.state().selected.clone() {
                    cx.dispatch(Action::ChangeMember {
                        place,
                        user,
                        change: chat::MemberChange::Role { role, add: false },
                    });
                }
            }
            Event::MoveGame(list, game, to) => {
                cx.dispatch(Action::MoveBoardGame { list, game, to });
            }
            Event::WishlistRetry => cx.dispatch(Action::OpenProfileTab(ProfileTab::Wishlist)),
            Event::ActivityMenu(_)
            | Event::OpenShop(_)
            | Event::WishlistScrolled(_)
            | Event::WishLifted(_)
            | Event::WishMoved(..)
            | Event::AddRole(_)
            | Event::CopyMenu(_)
            | Event::BioMenu(_)
            | Event::ActivityPrivacy
            | Event::Server(_)
            | Event::Editor(_) => {}
        }
        cx.touch();
        Task::none()
    }
}

/// Takes in the core's profiles: each one's look is made again only
/// when its view changed. The full profile tells the core which tab
/// shows, once per tab and person.
pub fn profile_sync(app: &mut App) -> Task<Message> {
    let state = app.client.state();
    // The card the core closed, or one shown large, goes.
    if app.profiles.card.is_some() && state.profile.as_ref().is_none_or(|view| view.large) {
        app.profiles.card = None;
    }
    let link = crate::theme::rgb(app.theme.link);
    let (shown, panel) = (app.profiles.shown.take(), app.profiles.panel.take());
    let core = &app.client.app;
    let state = &core.state;
    let panel_view = state.panel_profile.as_ref().filter(|_| state.profile_panel);
    app.profiles.shown = make_shown(core, shown, state.profile.as_ref(), None, link);
    if app.profiles.shown.is_none() {
        app.profiles.revealed = None;
    }
    let live = panel_view
        .and(state.selected_room())
        .map(|room| look::Live {
            presence: room.presence,
            activity: room.activity.clone(),
            activities: room.activities.clone(),
        });
    app.profiles.panel = make_shown(core, panel, panel_view, live, link);
    if app.profiles.panel_revealed.as_ref()
        != app
            .profiles
            .panel
            .as_ref()
            .map(|shown| &shown.look.profile().id)
    {
        app.profiles.panel_revealed = None;
    }
    {
        let mut cx = crate::ctx::cx!(app);
        editor::follow(&mut app.profiles.editor, &mut cx);
    }
    let card_effects = app.profiles.follow_card_effects(app.client.state());
    let mut account_effect = account_card_sync(app, link);
    // Its effect described after the card opened, or changed since, begins.
    let worn = app
        .profiles
        .account
        .as_ref()
        .and_then(|(_, shown)| cosmetic::worn_effect(app.client.state(), shown))
        .map(|effect| effect.sku.clone());
    if worn != app.profiles.effect.account_sku {
        if worn.is_some() {
            app.profiles.effect.account = Some(std::time::Instant::now());
            account_effect = true;
        }
        app.profiles.effect.account_sku = worn;
    }
    let editor_effect = app.profiles.follow_editor_effect(app.client.state());
    // The note follows the profile's while it isn't being written, and
    // starts again from the next person's: what was typed stays theirs.
    if let Some((profile, loading)) = app
        .profiles
        .shown
        .as_ref()
        .filter(|shown| shown.look.view.large)
        .map(|shown| (shown.look.profile(), shown.look.view.loading))
    {
        if app.profiles.note_of != profile.id {
            app.profiles.note_of = profile.id.clone();
            app.profiles.note_typed = false;
        }
        if !app.profiles.note_typed {
            app.profiles.note = if loading {
                String::new()
            } else {
                profile.note.clone()
            };
        }
    } else {
        app.profiles.note_of.clear();
        app.profiles.note_typed = false;
        app.profiles.note.clear();
    }
    let mut cx = crate::ctx::cx!(app);
    app.profiles.tell_tab(&mut cx);
    // Pictures play again with an effect shown: it plays on.
    let resumed = effects_play(app) && std::mem::take(&mut app.profiles.effect.held);
    // A card's, the popover's or the editor's effect began: its layers'
    // times are asked for.
    if card_effects || account_effect || editor_effect || resumed {
        return app.profiles.time_effects(app.client.state());
    }
    Task::none()
}

/// Whether profiles' effects move: the window shows and pictures play.
pub fn effects_play(app: &App) -> bool {
    app.window_shows() && crate::pictures::plays(app)
}

/// A tick fell due while effects don't move: none is asked for till they do.
pub fn hold_effects(app: &mut App) -> Task<Message> {
    app.profiles.effect.held = true;
    Task::none()
}

/// Effects move again after a hold: their layers' times are asked for.
pub fn resume_effects(app: &mut App) -> Task<Message> {
    if effects_play(app) && std::mem::take(&mut app.profiles.effect.held) {
        return app.profiles.time_effects(app.client.state());
    }
    Task::none()
}

/// The account's own card while its popover shows: made again only
/// when the core's profile of it changes, and let go as it closes.
/// Its effect plays from the popover opening, as Discord's does; says when
/// it began to, for its layers' times to be asked.
fn account_card_sync(app: &mut App, link: u32) -> bool {
    let state = app.client.state();
    let Some(profile) = state
        .account_profile
        .as_ref()
        .filter(|_| app.status.popover.is_some())
    else {
        app.profiles.account = None;
        app.profiles.effect.account = None;
        return false;
    };
    if let Some((kept, shown)) = &app.profiles.account
        && Arc::ptr_eq(kept, profile)
        && shown.look.spoofer == state.badge_spoofer
        && shown.look.larp == crate::larpcord::generation()
        && shown.look.status_stands(state)
        && shown.look.presence == look::around(state, shown.look.profile(), None)
    {
        return false;
    }
    let view = Arc::new(ProfileView {
        profile: chat::Profile::clone(profile),
        ..Default::default()
    });
    let look = Look::new(state, &view, None, &[], link);
    let mut shown = Shown::arriving(look);
    shown.popover = true;
    // Made again as it changes, what's there stays.
    let before = app.profiles.account.take();
    let opened = before.is_none();
    if let Some((_, before)) = before {
        shown.came = before.came;
    }
    app.profiles.account = Some((profile.clone(), shown));
    if opened {
        app.profiles.effect.account = Some(std::time::Instant::now());
    }
    opened
}

/// The account's own card as its popover shows it, `width` wide: Discord's
/// card, with its moving avatar, its effect and its frame, and `below` it
/// what the popover adds.
pub(crate) fn account_card<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    width: f32,
    below: Element<'a, Message>,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let inks = inks(ctx, &shown.look, Mode::Card);
    let body = crate::profile::body::profile_body(ctx, shown, Mode::Card, width);
    let body = container(body).padding(iced::Padding::ZERO.bottom(FOOT));
    let card = container(column![body, below])
        .width(width)
        .style(frame_style(inks, theme.line, 8.0, true));
    let card = crate::backdrop::profile_frost(ctx, 8.0, card.into());
    let since = ctx.profiles.effect.account;
    cosmetic::dressed_since(ctx, shown, Mode::Card, width, card, since)
}

/// The card's frame: its ground (a theme's gradient, or plain), corners and
/// outline, and the shadow of one that floats.
pub(crate) fn frame_style(
    inks: look::Inks,
    edge: iced::Color,
    radius: f32,
    floats: bool,
) -> impl Fn(&iced::Theme) -> container::Style {
    move |_| {
        let background: iced::Background = if inks.themed {
            iced::gradient::Linear::new(iced::Radians(std::f32::consts::PI))
                .add_stop(0.0, inks.start)
                .add_stop(1.0, inks.end)
                .into()
        } else {
            inks.ground.into()
        };
        container::Style {
            background: Some(background),
            border: iced::Border {
                color: edge,
                width: if inks.themed { 0.0 } else { 1.0 },
                radius: radius.into(),
            },
            shadow: if floats {
                card_shadow()
            } else {
                iced::Shadow::default()
            },
            ..Default::default()
        }
    }
}

/// A profile's look for `view`, made again only when the view changed; the
/// same person's pictures and name stay drawn.
fn make_shown(
    app: &backcord_core::application::Application,
    shown: Option<Shown>,
    view: Option<&Arc<ProfileView>>,
    live: Option<look::Live>,
    link: u32,
) -> Option<Shown> {
    let view = view?;
    // The core shares a view while it stays the same.
    let same = |shown: &Shown| {
        Arc::ptr_eq(&shown.look.source, view)
            && shown.look.larp == crate::larpcord::generation()
            && shown.look.relation == app.state.relation(&view.profile.id)
            && shown.look.live == live
            && shown.look.spoofer == app.state.badge_spoofer
            && shown.look.status_stands(&app.state)
            && shown.look.presence == look::around(&app.state, shown.look.profile(), live.as_ref())
    };
    if shown.as_ref().is_some_and(same) {
        return shown;
    }
    let look = || {
        let choices = app.person_choices(&view.profile.id);
        Look::new(&app.state, view, live, &choices, link)
    };
    Some(match shown {
        Some(mut shown) if shown.look.view.profile.id == view.profile.id => {
            shown.follow(view);
            shown.look = look();
            shown
        }
        _ => Shown::arriving(look()),
    })
}

/// The tab the full profile shows.
pub fn profile_tab(ctx: crate::ctx::Ctx<'_>, look: &Look) -> Tab {
    ctx.profiles.tab_for(look)
}

/// The floating card's container, where Tab's places in it begin.
fn tabs() -> iced::widget::Id {
    iced::widget::Id::new(backcord_iced_kit::popover::POPUP)
}

/// The floating card, beside its list or message, as far up as the
/// window lets it; it scrolls once it's taller than the window.
pub fn card_view<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let card = ctx.profiles.card.as_ref()?;
    let shown = ctx
        .profiles
        .shown
        .as_ref()
        .filter(|shown| !shown.look.view.large)?;
    if let Some(standing) = bump::standing(ctx, shown, ctx.profiles.revealed.as_ref()) {
        let content = container(opaque(bump::view(ctx, shown, standing))).id(tabs());
        return Some(card.place(crate::widgets::motion::grow(content)));
    }
    let limit = ctx.look.window.height - 16.0;
    // The Terminal theme's: plain lines, no decoration, frame or glass.
    if crate::terminal::on(ctx.look.theme) {
        let content = container(scroll_view(crate::terminal::profile(ctx, shown, true)))
            .id(tabs())
            .width(WIDTH)
            .max_height(limit);
        return Some(card.place(opaque(content)));
    }
    // Its decoration and its effect play while it's open.
    let body = crate::profile::body::profile_body(ctx, shown, Mode::Card, WIDTH);
    let inks = inks(ctx, &shown.look, Mode::Card);
    let content = container(scroll_view(body))
        .id(tabs())
        .width(WIDTH)
        .max_height(limit)
        .padding(iced::Padding::ZERO.bottom(FOOT))
        .style(frame_style(inks, ctx.look.theme.edge, 12.0, true));
    // The card's frosted glass, as round as its frame.
    let content = crate::backdrop::profile_frost(ctx, 12.0, content.into());
    let content = crate::profile::cosmetic::dressed(ctx, shown, Mode::Card, WIDTH, content);
    Some(card.place(crate::widgets::motion::grow(opaque(content))))
}

/// How wide the full profile is.
fn full_width(ctx: crate::ctx::Ctx<'_>) -> f32 {
    let window = ctx.look.window.width;
    // Discord's size, not the window's: a wide window doesn't stretch it.
    (window * 0.7).clamp(720.0, 960.0).min(window - 32.0)
}

/// The full profile over the window, dimmed under it; a click outside
/// closes it.
pub fn full_profile_view<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let shown = ctx
        .profiles
        .shown
        .as_ref()
        .filter(|shown| shown.look.view.large)?;
    if let Some(standing) = bump::standing(ctx, shown, ctx.profiles.revealed.as_ref()) {
        let content = opaque(bump::view(ctx, shown, standing));
        return Some(opaque(stack![
            crate::controls::dimmed(Message::Profile(Event::Close), crate::sheet::DIM),
            container(crate::widgets::motion::grow(content)).center(Length::Fill),
        ]));
    }
    let window_height = ctx.look.window.height;
    let width = full_width(ctx);
    // Room above and below for the frame's top, which reaches past the card.
    let above =
        crate::profile::cosmetic::frame_room_above(ctx, shown, Mode::Side, full::side_width(width));
    let height = (window_height * 0.75)
        .clamp(520.0, 760.0)
        .min(window_height - 2.0 * (above + 8.0).max(16.0));
    let modal = crate::profile::full::full_view(ctx, shown, width, height);
    let modal = crate::backdrop::profile_frost(ctx, 8.0, modal);
    // Over the window dimmed as under a settings card.
    Some(opaque(stack![
        crate::controls::dimmed(Message::Profile(Event::Close), crate::sheet::DIM),
        container(crate::widgets::motion::grow(opaque(modal))).center(Length::Fill),
    ]))
}

/// `panel` with the button that takes it to its own window at its top right,
/// where it has no foot for one.
fn with_button<'a>(ctx: crate::ctx::Ctx<'a>, panel: Element<'a, Message>) -> Element<'a, Message> {
    let button = crate::panel_windows::button(ctx, crate::panel_windows::Panel::Profile);
    match button {
        Some(button) => stack![
            panel,
            container(button.below())
                .align_right(Length::Fill)
                .padding(8),
        ]
        .into(),
        None => panel,
    }
}

/// The profile docked beside a one-to-one DM, filling its height, with
/// View Full Profile at its foot.
pub fn profile_panel_view<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let shown = ctx.profiles.panel.as_ref()?;
    let theme = ctx.look.theme;
    if let Some(standing) = bump::standing(ctx, shown, ctx.profiles.panel_revealed.as_ref()) {
        return Some(with_button(ctx, bump::panel(ctx, shown, standing)));
    }
    // The Terminal theme's: plain lines, no decoration.
    if crate::terminal::on(theme) {
        let lines = scroll_view(crate::terminal::profile(ctx, shown, false)).height(Length::Fill);
        return Some(with_button(ctx, lines.into()));
    }
    let inks = inks(ctx, &shown.look, Mode::Docked);
    // A frame worn lies inside the panel: the card narrows and drops for it.
    let room = cosmetic::docked_room(ctx, shown, PANEL_WIDTH, PANEL_INSET);
    let width = PANEL_WIDTH - room.left - room.right;
    let body = crate::profile::body::profile_body(ctx, shown, Mode::Docked, width);
    let scroll = scroll_view(body).height(Length::Fill);
    let foot = container(
        row![
            action(
                theme,
                backcord_iced_kit::i18n::tr("View Full Profile"),
                Kind::Plain,
                Some(Message::Profile(Event::Enlarge(None, true))),
            )
            .wide(PANEL_BUTTON)
        ]
        .push(crate::panel_windows::button(
            ctx,
            crate::panel_windows::Panel::Profile,
        ))
        .spacing(4)
        .align_y(Alignment::Center),
    )
    // Room for the whole words beside the icon, in Italian too.
    .padding([0.0, 8.0])
    .height(PANEL_FOOT);
    // Another DM's profile comes in on the ground of the one before.
    let ground = if inks.themed {
        [inks.start, inks.end]
    } else {
        [inks.ground; 2]
    };
    // What was on it fades out under what's coming.
    let content = crate::widgets::ghost::swap(
        column![scroll, foot],
        crate::widgets::motion::key(&shown.look.profile().id),
    );
    let content: Element<'a, Message> = come::tint(content, ground, theme.panel, 8.0);
    let card = container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .clip(true)
        .style(frame_style(inks, theme.edge, 8.0, false));
    let card = crate::profile::cosmetic::dressed(ctx, shown, Mode::Docked, width, card.into());
    Some(
        container(card)
            .padding(room)
            .width(PANEL_WIDTH)
            .height(Length::Fill)
            .into(),
    )
}

/// The colour behind a banner: with a theme and no banner picture, the
/// theme's first colour, so the banner runs into the card as on Discord;
/// else the accent, else, with no banner and no theme, the avatar's
/// dominant colour once it has arrived, as Discord tints it.
pub(crate) fn banner_ground(ctx: crate::ctx::Ctx<'_>, shown: &Shown) -> Option<u32> {
    let profile = shown.look.profile();
    if profile.banner.is_none()
        && let Some([primary, _]) = profile.theme
    {
        return Some(primary);
    }
    if shown.look.accent.is_some() || profile.banner.is_some() || profile.theme.is_some() {
        return shown.look.accent;
    }
    let url = profile.avatar.as_deref()?;
    if let Some((known, colour)) = &*shown.avatar_colour.borrow()
        && known == url
    {
        return Some(*colour);
    }
    // One picked in the editor and not sent yet is the card's own, as
    // its avatar shows it.
    let picked = shown.picked.borrow().get(url).cloned();
    let picture = match &picked {
        Some(picture) => picture,
        None => ctx.state.pictures.get(url)?,
    };
    let order = crate::pictures::byte_order(picture);
    let colour = backcord_core::dominant_colour::dominant(&picture.rgba, order)?;
    *shown.avatar_colour.borrow_mut() = Some((url.to_owned(), colour));
    Some(colour)
}

/// What a banner is drawn over. On a themed card with a banner picture,
/// nothing of its own: where the picture is see-through (a transparent
/// PNG's clear parts) the card's theme runs up under it, as on Discord,
/// never the banner colour (the accent) the picture took the place of.
/// Else [`banner_ground`], else `otherwise`; under Black Glass, see-through
/// (`look_extras::glass_banner`), so a profile in the window stays glass.
pub(crate) fn banner_backing(
    ctx: crate::ctx::Ctx<'_>,
    shown: &Shown,
    themed: bool,
    otherwise: iced::Color,
) -> iced::Color {
    if themed && shown.look.profile().banner.is_some() {
        return iced::Color::TRANSPARENT;
    }
    let colour = banner_ground(ctx, shown).map_or(otherwise, crate::style::hex);
    crate::look_extras::glass_banner(ctx.look.theme, colour)
}

/// A picture for a profile at its size, made once while it's shown.
pub(crate) fn profile_picture(
    ctx: crate::ctx::Ctx<'_>,
    shown: &Shown,
    url: &str,
    width: u32,
    height: u32,
    cover: bool,
) -> Option<Handle> {
    if let Some(handle) = shown
        .pictures
        .borrow()
        .get(url)
        .and_then(|sizes| sizes.get(&(width, height)))
    {
        return Some(handle.clone());
    }
    let picked = shown.picked.borrow().get(url).cloned();
    let picture = match &picked {
        Some(picture) => picture,
        None => match ctx.state.pictures.get(url) {
            Some(picture) => picture,
            None => {
                if url.contains("/banners/") {
                    note_banner(url, 0, 0, false);
                }
                return None;
            }
        },
    };
    if picture.width == 0 || picture.height == 0 {
        return None;
    }
    let large =
        u64::from(picture.width) * u64::from(picture.height) > crate::pictures::INLINE_FIT_PIXELS;
    // A banner or a large avatar drawn smaller: the fitter's thread copies
    // it, and keeps the copy while it shows.
    if large && (picture.width, picture.height) != (width, height) {
        // One just picked takes the place of what showed: never bare.
        let fitted = if picked.is_some() {
            ctx.fit_now(picture, width, height)
        } else {
            ctx.fit(picture, width, height, cover)
        };
        if url.contains("/banners/") {
            note_banner(url, width, height, fitted.is_some());
        }
        return fitted;
    }
    let handle = if picture.width == width && picture.height == height {
        shared(picture)
    } else {
        let pixels = paint::fitted(
            &picture.rgba,
            (picture.width, picture.height),
            (width, height),
            cover,
        );
        Handle::from_rgba(width, height, pixels)
    };
    shown
        .pictures
        .borrow_mut()
        .entry(url.to_owned())
        .or_default()
        .insert((width, height), handle.clone());
    Some(handle)
}

/// The avatar or banner at `url` playing, where it moves: a card's once it
/// came, and one picked in the editor from its own file.
pub(crate) fn profile_moving<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &Shown,
    url: Option<&str>,
    size: iced::Size,
    at: iced::Rectangle,
) -> Option<crate::animated::Animated<'a>> {
    let url = url?;
    if let Some(picture) = shown.picked.borrow().get(url) {
        return ctx.playing(picture, size, at, true);
    }
    ctx.moving(&chat::moving_banner(url)?, size, at, true)
}

/// Logs a banner's copy as it is waited for and as it comes, once each, to
/// find one that never shows.
fn note_banner(url: &str, width: u32, height: u32, ready: bool) {
    // Without the log's debug lines there's nothing to remember them for.
    if !tracing::enabled!(tracing::Level::DEBUG) {
        return;
    }
    thread_local! {
        static NOTED: RefCell<HashMap<(String, u32, u32), bool>> = RefCell::new(HashMap::new());
    }
    NOTED.with(|noted| {
        let mut noted = noted.borrow_mut();
        let key = (url.to_owned(), width, height);
        if noted.get(&key) != Some(&ready) {
            tracing::debug!(url, width, height, ready, "a profile's banner copy");
            noted.insert(key, ready);
        }
    });
}

/// The pictures the profiles on screen show, with those that move.
pub fn profile_pictures(ctx: crate::ctx::Ctx<'_>) -> Vec<String> {
    let state = ctx.state;
    let cosmetics = state.cosmetics;
    let mut urls = crate::profile::editor::editor_pictures(ctx);
    for shown in [
        ctx.profiles.shown.as_ref(),
        ctx.profiles.panel.as_ref(),
        ctx.profiles.account.as_ref().map(|(_, shown)| shown),
    ]
    .into_iter()
    .flatten()
    {
        let profile = shown.look.profile();
        urls.extend(profile.avatar.clone());
        // Its larger copy, as a profile shows the avatar larger.
        urls.extend(profile.avatar.as_deref().and_then(crate::pictures::sharper));
        // Its moving avatar, which the profile plays.
        urls.extend(profile.avatar.as_deref().and_then(chat::moving_banner));
        let decoration = cosmetics.decoration(profile.decoration.as_deref());
        urls.extend(decoration.map(str::to_owned));
        // Each plays it while it's open.
        if cosmetics.moving {
            urls.extend(decoration.map(looks::animated_url));
        }
        urls.extend(cosmetic::effect_pictures(state, shown, ctx.plays));
        urls.extend(cosmetic::frame_pictures(state, shown));
        urls.extend(profile.banner.clone());
        urls.extend(profile.banner.as_deref().and_then(chat::moving_banner));
        urls.extend(
            cosmetics
                .tag(profile.tag.as_ref())
                .and_then(|tag| tag.badge.as_deref())
                .map(str::to_owned),
        );
        urls.extend(shown.look.thought.emoji.clone());
        urls.extend(shown.look.badges.iter().map(|badge| badge.icon.clone()));
        // A levelled badge's large picture, for its tooltip.
        urls.extend(
            shown
                .look
                .badges
                .iter()
                .filter_map(|badge| badge.level.as_ref())
                .map(|level| level.picture.clone())
                .filter(|picture| !picture.is_empty()),
        );
        urls.extend(profile.server_icon.clone());
        // The first mutual servers' icons, by the count of them.
        let servers = profile.servers.iter().take(3);
        urls.extend(servers.filter_map(|server| server.icon.clone()));
        // A live stream's preview, its server and who's in its call.
        if let Some(room) = look::streaming(state, &profile.id) {
            urls.extend(state.stream_previews.get(&profile.id).cloned());
            urls.extend(look::room_server(state, &room.id).and_then(|server| server.icon.clone()));
            urls.extend(
                room.people
                    .iter()
                    .take(3)
                    .filter_map(|person| person.avatar.clone()),
            );
        }
        // The board's covers, as the full profile shows them.
        if shown.look.view.large {
            let games = profile.widgets.iter().flat_map(|widget| &widget.games);
            urls.extend(games.filter_map(|game| game.cover.clone()));
        }
        for activity in &shown.look.activities {
            urls.extend(activity.large.clone());
            urls.extend(activity.small.clone());
            urls.extend(activity.name_emoji.clone());
        }
        if let Some(bio) = &shown.look.bio {
            let emoji = bio.parts.iter().flat_map(|part| &part.runs);
            urls.extend(emoji.filter_map(|run| run.emoji.as_ref().map(|(url, _)| url.clone())));
        }
        let friends = profile.friends.iter();
        urls.extend(friends.take(3).filter_map(|friend| friend.avatar.clone()));
        if !shown.look.view.large {
            continue;
        }
        match profile_tab(ctx, &shown.look) {
            Tab::Friends => {
                urls.extend(
                    profile
                        .friends
                        .iter()
                        .filter_map(|friend| friend.avatar.clone()),
                );
            }
            Tab::Servers => {
                urls.extend(
                    profile
                        .servers
                        .iter()
                        .filter_map(|server| server.icon.clone()),
                );
            }
            Tab::Activity => {
                urls.extend(
                    profile
                        .recent
                        .iter()
                        .filter_map(|recent| recent.picture.clone()),
                );
            }
            // Those of its tiles in view and near.
            Tab::Wishlist => urls.extend_from_slice(ctx.pointed.wishlist.pictures()),
            Tab::Board => {
                for widget in &profile.widgets {
                    urls.extend(widget.games.iter().filter_map(|game| game.icon.clone()));
                }
            }
        }
    }
    urls
}

/// The profile's ink, ground and the rest, from its theme or BACKCORD's.
pub fn inks(ctx: crate::ctx::Ctx<'_>, look: &Look, mode: Mode) -> look::Inks {
    let plain = if crate::look_extras::is_glass(ctx.look.theme) {
        // Black Glass: a card's glass, on the panel's or the window's.
        ctx.look.theme.raised
    } else if mode == Mode::Docked {
        ctx.look.theme.panel
    } else {
        ctx.look.theme.sidebar
    };
    // No Profile Themes: others' cards in BACKCORD's colours. Under Black
    // Glass, the window's own panel is glass, whatever the profile's.
    let theme = look.profile().theme.filter(|_| {
        !crate::look_extras::is_glass(ctx.look.theme)
            && (look.own
                || !crate::settings::profile_plugins::Plugin::NoProfileThemes.on(&ctx.layout.prefs))
    });
    look::Inks::new(ctx.look.theme, theme, plain)
}

/// Whether the profile panel shows beside the open DM: it takes room beside
/// the chat, which a narrow window hasn't (the header opens it in full).
pub fn panel_shown(app: &App) -> bool {
    app.header.profile_available
        && !app.panels.is_out(crate::panel_windows::Panel::Profile)
        && app.profiles.panel.is_some()
        && (!app.layout.reading.on || app.layout.reading.profile)
        && !crate::conversation::side_alone(app.window.width, &app.layout)
}

/// A reply to someone's custom status: the status quoted, then the reply.
pub fn status_reply(status: &str, reply: &str) -> String {
    format!("> {}\n{reply}", status.replace('\n', "\n> "))
}
