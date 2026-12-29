//! What a screen reads and does besides its own state.
//!
//! A view reads a [`Ctx`]: the look, the pictures made to draw, the core's
//! state and the root's, borrowed together and passed by value, so a
//! closure kept in an element can hold it. `App::ctx` makes one.
//!
//! An update works through a [`Cx`]: it dispatches to the core, changes
//! what `layout.json` keeps, and asks the root for anything outside the
//! screen with a [`Request`]. It never syncs: after each message the root
//! runs one pass (`App::settle`) that takes the requests, works out the
//! theme shown, syncs while anything changed, moves the focus and places
//! the videos. `cx!(self)` makes one from the App's fields.

use std::sync::Arc;

use backcord_core::application::{Action, AppState, Application};

use crate::{
    account::Account, client::Client, keybinds::Keybinds, layout::Layout, look::Look,
    pictures::Pictures, settings::Build, theme::Theme, themes::Themes, video,
};

#[derive(Clone, Copy)]
pub struct Ctx<'a> {
    pub look: Look<'a>,
    /// The pictures made to draw, and the moving ones playing.
    pub pictures: &'a Pictures,
    /// The core, and its state.
    pub app: &'a Application,
    pub state: &'a AppState,
    /// Whether moving pictures play (`pictures::plays`).
    pub plays: bool,
    /// Themes' Flaming buttons: none while off, else whether the fire
    /// moves (moving pictures play and the window is in front).
    pub flames: Option<bool>,
    /// What `layout.json` keeps, and the themes it offers.
    pub layout: &'a Layout,
    pub themes: &'a Themes,
    /// The account's card, as the rail's foot shows it.
    pub account: &'a Account,
    /// Which build this is.
    pub build: &'a Build,
    /// The window's video sources, and its pixels to the display's.
    pub video: &'a Arc<video::Shared>,
    pub scale: f32,
    /// The keybinds' watcher and what it said of where they work.
    pub keybinds: &'a Keybinds,
    /// BACKCORD draws the window's title bar itself.
    pub own_title_bar: bool,
    /// Stream Proof is on, and with it messages hide.
    pub stream_proof: bool,
    pub stream_hidden: bool,
    /// The desktop has a tray to close the window to.
    pub tray: bool,
    /// That the GPU failed to start, until dismissed.
    pub gpu_notice: bool,
    /// What became of a `layout.json` that didn't read, until dismissed.
    pub settings_notice: Option<crate::layout::Recovered>,
    /// The last start's crash report, until its banner is dismissed.
    pub crash_report: Option<&'a std::path::Path>,
    /// That a new version kept failing, so this one is back, in English,
    /// until dismissed.
    pub went_back: Option<&'a str>,
    /// Safe Mode and the culprit finder's search (`sysplus_safe.rs`).
    pub sysplus: &'a crate::sysplus_safe::State,
    /// Linking Discord's form, which the sign-in screen and Settings'
    /// Discord page show.
    pub sign_in: &'a crate::signin::SignIn,
    /// The channel's timeline and the thread's: their rows' looks and the
    /// selection, which message text draws itself with.
    pub lanes: crate::timeline::Lanes<'a>,
    /// Where a link in message text was last pressed, for what opens under
    /// it.
    pub link_spot: &'a std::cell::Cell<iced::Rectangle>,
    /// The profiles shown (the card, the full profile, the DM's panel, the
    /// editor), which several areas draw.
    pub profiles: &'a crate::profile::Profiles,
    /// Appearance's custom background as made.
    pub backdrop: &'a crate::backdrop::Backdrop,
    /// The minute now, as clocks that show minutes read it.
    pub minute: u64,
    /// What the pointer is on: a member, a message, a row.
    pub pointed: &'a crate::app::Pointed,
    /// Where the pointer was last pressed, for what opens there, and the
    /// menu open, if any, which its button shows lit.
    pub pressed: &'a std::cell::Cell<iced::Point>,
    pub menu: Option<&'a crate::menus::Menu>,
    /// The expression picker, while it's open.
    pub picker: Option<&'a crate::picker::Picker>,
    /// How far the content starts below the window's top: the title bar
    /// BACKCORD draws, when it does.
    pub above: f32,
    /// The composer and the edit in its row, and what the timeline's voice
    /// messages and videos show of their playing.
    pub composer: &'a crate::composer::Composer,
    pub playback: &'a crate::playback::Playback,
    /// The keys held, which a message's hover bar swaps its actions by.
    pub modifiers: iced::keyboard::Modifiers,
    /// The open room is in a server, and what the conversation's header
    /// shows of it.
    pub in_server: bool,
    /// Who wrote the open forum post, whom its messages tag OP.
    pub post_author: Option<&'a str>,
    pub header: &'a crate::header::Header,
    /// The thread's and the forum's drafts, the files waiting, the search,
    /// and the call.
    pub drafts: &'a crate::thread::Drafts,
    pub forum_post: &'a crate::forum::Post,
    pub uploads: &'a crate::uploads::Uploads,
    pub searching: &'a crate::search::Searching,
    pub call: &'a crate::call::Call,
    /// Where the header's button was last pressed.
    pub header_spot: &'a std::cell::Cell<iced::Rectangle>,
    /// The friends list and Active Now's cards, the account's card's
    /// pointer, and Browse Channels' search.
    pub friends: &'a crate::friends::Friends,
    pub active_now: &'a [crate::active_now::Card],
    pub account_pointed: bool,
    pub browse_filter: &'a str,
    /// The thread's width beside the conversation, as dragged and kept.
    pub aside_width: f32,
    /// What shows beside and over the conversation, as the root decides.
    pub open: Open,
}

/// What shows beside and over the conversation, which the root works out
/// from what's open, so a view doesn't read other screens' state.
#[derive(Clone, Copy, Debug, Default)]
pub struct Open {
    /// The member list, and the thread or the New Thread form beside the
    /// conversation.
    pub members: bool,
    pub aside: bool,
    /// The panels out in windows of their own, and whether the view being
    /// made is one of theirs: it fills its window, under its bar.
    pub out: crate::panel_windows::Out,
    pub apart: bool,
}

/// What a screen asks of the root, after its update: the whole list of
/// what screens may ask of each other, in one place.
#[derive(Clone, Debug)]
pub enum Request {
    /// Stream Proof's settings changed: its rows and the window again.
    StreamProof,
    /// The spellcheck's settings changed: its speller made again, or let go.
    Spelling,
    /// The game overlay was turned on or off, or moved: its window again.
    Overlay,
    /// A screen the window opened closes, its own close run.
    Close(Screen),
    /// The menu open, if any, closes.
    CloseMenus,
    /// The call's popups close, and the signal's pointer is let go.
    ClosePopups,
    /// Where the keys go next; the last asked wins.
    Focus(Focus),
    /// A preference changed that others show: each screen hears of it.
    Changed(Pref),
    /// The window's title bar: the system's, or BACKCORD's own.
    TitleBar(bool),
    /// Appearance's window corners changed: the window rounded again.
    WindowCorners,
    /// A look at the releases, telling of a newer one if `true`.
    LookForUpdates(bool),
    /// The pictures in view are asked for, as a list scrolls.
    Ask,
    /// Of the custom emoji pictures in memory, only those `near` what the
    /// emoji picker shows stay, with those the window shows elsewhere;
    /// `first` are the near ones still to come, asked for ahead of what
    /// was asked for before.
    KeepEmoji {
        near: Vec<String>,
        first: Vec<String>,
    },
    /// BACKCORD starts again, as Settings' Restart BACKCORD does for the GPU
    /// setting.
    Restart,
    /// An emoji picked, for where the picker was opened for.
    PlaceEmoji {
        target: crate::picker::Target,
        key: String,
        /// A reaction goes as a super reaction.
        burst: bool,
    },
    /// Someone's menu, where the pointer was pressed, as the place the
    /// core's analytics name (`person_menu::CONTEXT_MENU`).
    PersonMenu {
        user: String,
        location: &'static str,
    },
    /// A device's permission was taken away: what it has open stops.
    StopDevice(backcord_core::hardening::Device),
    /// Startup Integrity Check was turned on: its copy of the settings made.
    CopySettings,
    /// This account was taken off the list of those kept: what the window
    /// holds of it goes.
    AccountForgotten(String),
}

/// Where the keys go.
#[derive(Clone, Debug)]
pub enum Focus {
    /// Where they go with nothing open: the composer, or nothing.
    Default,
    /// Nowhere, so no field takes them (`app::NOBODY`).
    Nobody,
    /// The field with this id.
    Id(&'static str),
}

/// The screens the window opens, by their slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Settings,
    Picker,
    TagCard,
}

/// A preference others show, changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pref {
    /// Message times read on another clock.
    Clock,
    /// The timeline's rows look otherwise: text size, link previews,
    /// collapsing long messages.
    Rows,
    /// The member list's rows look otherwise: boost gems.
    Roster,
    /// Push to talk's key, the input mode or the Keybinds page's: the
    /// keybinds are watched again.
    Keybinds,
    /// The theme chosen, or the one a screen previews: the window shows
    /// it again.
    Theme,
    /// The theme as a slider or a colour pad being dragged makes it: the
    /// grounds and inks at once, what's laid out in the old ones a moment
    /// after the last move (`App::move_theme`).
    ThemeMoves,
    /// Noise suppression chosen: the call's switch puts back the last one
    /// that wasn't off.
    Noise,
    /// Black Glass's blur turned on or off: the theme shown again, and
    /// the desktop asked for its backdrop again.
    Glass,
    /// The rail's and the sidebar's rows look otherwise: servers hidden
    /// or pinned, unread counts, DMs' latest messages: they're made again.
    Lists,
}

/// What an update works through: the core, what `layout.json` keeps, the
/// themes, and the requests it makes of the root.
pub struct Cx<'a> {
    pub client: &'a mut Client,
    pub layout: &'a mut Layout,
    pub themes: &'a mut Themes,
    /// The theme shown, to read.
    pub theme: &'a Theme,
    /// The window's pixels to the display's.
    pub scale: f32,
    /// The window's size, for what a screen lays out by it.
    pub window: iced::Size,
    /// The keyboard's modifiers held.
    pub modifiers: iced::keyboard::Modifiers,
    pub build: &'a Build,
    pub requests: &'a mut Vec<Request>,
    /// Something changed that the window shows: sync after the update.
    pub dirty: &'a mut bool,
}

impl Ctx<'_> {
    /// [`crate::message::spoilers_shown`] in the open room.
    pub fn spoilers_shown(self) -> bool {
        crate::message::spoilers_shown(&self.layout.prefs, self.app, self.state.selected.as_deref())
    }
}

impl Cx<'_> {
    pub fn state(&self) -> &AppState {
        self.client.state()
    }

    /// Hands `action` to the core; the window syncs after the update.
    pub fn dispatch(&mut self, action: Action) {
        self.client.dispatch(action);
        *self.dirty = true;
    }

    /// Something the window shows changed without a dispatch.
    pub fn touch(&mut self) {
        *self.dirty = true;
    }

    pub fn request(&mut self, request: Request) {
        self.requests.push(request);
    }

    /// Keeps `value` as `key` in `layout.json`.
    pub fn keep(&self, key: &str, value: impl serde::Serialize) {
        crate::layout::store(self.client.root(), key, value);
    }
}

/// A [`Cx`] over `$app`'s fields, borrowed apart so the screens beside
/// them can be borrowed too.
macro_rules! cx {
    ($app:expr) => {{
        let scale = $app.device_scale();
        $crate::ctx::Cx {
            client: &mut $app.client,
            layout: &mut $app.layout,
            themes: &mut $app.themes,
            theme: &$app.theme,
            scale,
            window: $app.window,
            modifiers: $app.modifiers,
            build: &$app.build,
            requests: &mut $app.requests,
            dirty: &mut $app.dirty,
        }
    }};
}
pub(crate) use cx;
