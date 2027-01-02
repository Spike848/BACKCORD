//! What's open over the window, in one list: the window's keys, its Escape
//! and the subscription that hands a field's Escape on all read it, so a
//! new dialog is one [`Layer`] and one line in [`LAYERS`].

use std::{cell::Cell, time::Instant};

use backcord_core::application::Action;
use backcord_iced_kit::{i18n::tr, widgets::press};
use iced::{
    Task,
    keyboard::{self, key},
    widget::operation,
};

use crate::{
    app::{App, Message},
    field, mfa, picker,
    widgets::{ghost, motion},
};

/// The popups' place in what's drawn going, each by its bit ([`ghost`]).
const POPUPS: &str = "popup";

/// Something open over the window. [`LAYERS`] holds them in the order they
/// take keys and Escape, topmost first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// Parla con Loquendo's panel, floating over everything
    /// (`tts_panel.rs`): its keys first.
    TtsPanel,
    /// Set Custom Reminder, over the inbox whose Snooze Reminder may open
    /// it.
    CustomReminder,
    /// Schedule Message, or the question about scheduled messages missed
    /// (`composing.rs`); Send Timestamps' dialog (`quick_tools.rs`) shares
    /// it, as the two never open together.
    ScheduleMessage,
    Inbox,
    /// Recently Closed, under the title bar's tabs (`tabs.rs`).
    TabsClosed,
    Mfa,
    ConfirmDelete,
    /// The question before removing a message's reactions or embeds.
    AskMessage,
    /// A bot's select menu, over the app's form it may be on.
    SelectMenu,
    /// An app's form, unless its select menu is open over it.
    Modal,
    Viewer,
    /// View Icons' picture.
    IconViewer,
    Switcher,
    NewDm,
    Poll,
    LinkDialog,
    ServerDialog,
    /// Export Chat's dialog.
    ChatExport,
    /// Report Message, Report User and Report User Profile's dialog.
    Report,
    /// A rail folder's name and colour.
    FolderColour,
    /// A nickname for one of the Favorites, or a category of them deleted.
    FavoriteDialog,
    /// Message Logger's log, over Settings it opens from.
    MessageLog,
    /// Keyboard Combos.
    Combos,
    /// The first steps after the first sign-in (`first_steps.rs`).
    FirstSteps,
    /// Modify Attachment, for a file waiting to go.
    ModifyAttachment,
    /// Where a message too long is cut (`split_cuts.rs`).
    SplitCuts,
    /// Link Check's report on a message's links.
    LinkCheck,
    /// Move People (`crowd.rs`).
    Crowd,
    MetadataScan,
    InvisibleChat,
    /// View Raw's, Decode Base64's or Unit Converter's dialog.
    TextTool,
    /// The "text_extras" plug-ins' dialog: Edit Locally, or Confirm First's question.
    TextExtras,
    /// Image Folder's dialog (`compose_extras.rs`).
    ComposeExtras,
    /// The "reply_extras" plug-ins' dialog (`reply_extras.rs`).
    ReplyExtras,
    /// Image Compare's dialog (`image_compare.rs`).
    ImageCompare,
    /// Show Changes' and Message Compare's (`message_changes.rs`).
    MessageWords,
    /// LarpCord's panel (`larpcord.rs`).
    LarpCord,
    /// Identity's dialog (`identity.rs`).
    Identity,
    /// A henchman's Edit Profile (`henchman_profile.rs`).
    HenchProfile,
    /// Backy activity's popout, the title bar's clock's (`backy.rs`).
    BackyActivity,
    /// The "channel_extras" plug-ins' dialog: Channel Statistics, Conversation
    /// Summaries or Server Hub.
    ChannelExtras,
    /// The "fun_extras" plug-ins' panels: Idle Games or Plugin Playground
    /// (`fun_extras.rs`), over Settings they open from.
    FunExtras,
    /// Encrypted Messages' password for a chat.
    SecretChat,
    /// A search's Filters dialog.
    SearchFilters,
    /// The badge directory, over the profile whose badge opened it.
    Badges,
    Shop,
    /// The App Launcher, over the composer.
    AppLauncher,
    /// An app's store's purchase dialog.
    AppPurchase,
    StatusEditor,
    /// Channel Gallery's (`gallery.rs`).
    Gallery,
    /// Media Wall's (`media_wall.rs`).
    MediaWall,
    /// What did I miss's panel (`missed.rs`), under the unread bar.
    Missed,
    AccountPopover,
    HeaderPopover,
    ProfileEditor,
    /// Permissions Viewer's window, over a server's settings it may open
    /// from.
    Permissions,
    /// Mod View's window, over the settings' Members it may open from;
    /// its Add Role menu, Permissions Viewer and its dialogs go over it.
    ModView,
    Settings,
    ServerSettings,
    ChannelSettings,
    Forwarding,
    SwitchVoice,
    /// "Ready to video chat?", before the camera goes on in a call.
    CameraPreview,
    PersonDialog,
    Reactions,
    AddFriend,
    /// Create Friend Group, or Edit Friend Group.
    FriendGroup,
    Leaving,
    /// "Your message is too long.", offering it as a file.
    TooLong,
    /// Secret Guard's and Confirm Mass Mentions' question (`sendguard.rs`).
    Sendguard,
    Menu,
    CallPopup,
    ClipFull,
    FullCall,
    Picker,
    ServerCard,
    ExpressionCard,
    TagCard,
    Card,
    RoleCard,
    Selection,
    TagsMenu,
    /// Then in Discord's order: the search (or a web page beside the chat,
    /// in its place), an edit, a reply.
    Search,
    Editing,
    Compose,
    /// The thread beside's New Thread form, then its reply.
    AsideForm,
    AsideReply,
    /// A voice channel's call over the whole screen: last, so Escape
    /// leaves its chat's reply or picker first.
    Theatre,
}

/// Every layer, in the order they take keys and Escape.
const LAYERS: [Layer; 88] = [
    Layer::TtsPanel,
    // Over Schedule Message and Forward To, which it may ask about.
    Layer::Sendguard,
    Layer::CustomReminder,
    Layer::ScheduleMessage,
    Layer::Inbox,
    Layer::TabsClosed,
    Layer::Mfa,
    Layer::ConfirmDelete,
    Layer::AskMessage,
    // Asked from over a screen, a dialog or a card, and drawn over them.
    Layer::PersonDialog,
    Layer::Reactions,
    Layer::AddFriend,
    Layer::FriendGroup,
    Layer::Leaving,
    Layer::TooLong,
    Layer::SelectMenu,
    Layer::Modal,
    Layer::Viewer,
    Layer::IconViewer,
    Layer::Switcher,
    Layer::NewDm,
    Layer::Poll,
    Layer::LinkDialog,
    Layer::ServerDialog,
    Layer::ChatExport,
    Layer::Report,
    Layer::FolderColour,
    Layer::FavoriteDialog,
    Layer::MessageLog,
    Layer::Combos,
    Layer::FirstSteps,
    Layer::ModifyAttachment,
    Layer::SplitCuts,
    Layer::LinkCheck,
    Layer::Crowd,
    Layer::MetadataScan,
    Layer::InvisibleChat,
    Layer::TextTool,
    Layer::TextExtras,
    Layer::ComposeExtras,
    Layer::ReplyExtras,
    Layer::ImageCompare,
    Layer::MessageWords,
    Layer::LarpCord,
    Layer::Identity,
    Layer::HenchProfile,
    Layer::BackyActivity,
    Layer::ChannelExtras,
    Layer::FunExtras,
    Layer::SecretChat,
    Layer::SearchFilters,
    Layer::Badges,
    Layer::Shop,
    Layer::AppLauncher,
    Layer::AppPurchase,
    Layer::StatusEditor,
    Layer::MediaWall,
    Layer::Missed,
    Layer::Gallery,
    Layer::AccountPopover,
    Layer::HeaderPopover,
    Layer::ProfileEditor,
    Layer::Permissions,
    Layer::ModView,
    Layer::Settings,
    Layer::ServerSettings,
    Layer::ChannelSettings,
    Layer::Forwarding,
    Layer::SwitchVoice,
    Layer::CameraPreview,
    Layer::Menu,
    Layer::CallPopup,
    Layer::ClipFull,
    Layer::FullCall,
    Layer::Picker,
    Layer::ServerCard,
    Layer::ExpressionCard,
    Layer::TagCard,
    Layer::Card,
    Layer::RoleCard,
    Layer::Selection,
    Layer::TagsMenu,
    Layer::Search,
    Layer::Editing,
    Layer::Compose,
    Layer::AsideForm,
    Layer::AsideReply,
    Layer::Theatre,
];

/// The popups that open and close in motion (`widgets::motion`), layer by
/// layer. A profile's full view opens on its own, as
/// [`Popup::FullProfile`], over the card it may open from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Popup {
    Layer(Layer),
    FullProfile,
}

impl Popup {
    /// How the popup on `bit` moves: Settings and a server's or a
    /// channel's as a screen over the whole window, the rest as popups.
    fn kind(bit: u32) -> motion::Kind {
        match LAYERS.get(bit as usize) {
            Some(Layer::Settings | Layer::ServerSettings | Layer::ChannelSettings) => {
                motion::Kind::Screen
            }
            // What opens from the call's controls: only the soundboard's
            // panel grows (`call_popup_view`), the menus show at once.
            Some(Layer::CallPopup) => motion::Kind::Panel,
            // Under or over the button each is from.
            Some(
                Layer::AccountPopover
                | Layer::Inbox
                | Layer::TabsClosed
                | Layer::TtsPanel
                | Layer::Missed,
            ) => motion::Kind::Panel,
            Some(Layer::Picker) => motion::Kind::Picker,
            Some(Layer::Viewer) => motion::Kind::Picture,
            // The full profile's bit is past the layers'.
            Some(Layer::Card) | None => motion::Kind::Profile,
            _ => motion::Kind::Popup,
        }
    }

    /// Its bit in [`Opening`]'s mask: a layer's place in [`LAYERS`], the
    /// full profile's past them.
    fn bit(self) -> u32 {
        match self {
            Popup::Layer(layer) => LAYERS
                .iter()
                .position(|each| *each == layer)
                .expect("every layer is in LAYERS") as u32,
            Popup::FullProfile => LAYERS.len() as u32,
        }
    }
}

/// The popups moving: each open one, and each closed one still drawn
/// going ([`crate::slot::Slot::leaving`]). Kept here rather than in the
/// widget tree, whose state goes with the layers' places as one under
/// them opens or closes.
#[derive(Default)]
pub struct Opening {
    open: Mask,
    leaving: Mask,
    moving: Vec<Moving>,
    /// The dialog or screen a screen reader was last told of.
    told: Option<Layer>,
    /// What a control pressed with a key opened, one over the last: which
    /// press it was (`press::last_pressed`), for the keys to go back to that
    /// control once Escape closes it.
    came: Vec<Came>,
    /// Escape was pressed in the message being handled.
    escaped: bool,
}

/// What a control pressed with a key opened: which press it was, the layer,
/// and the one that was then under it.
#[derive(Clone, Copy)]
struct Came {
    pressed: u64,
    layer: Layer,
    under: Option<Layer>,
}

/// [`Opening`]'s mask of popups, a bit each ([`Popup::bit`]): wide enough
/// for every layer and the full profile, which the assertion below holds
/// to as layers are added.
type Mask = u128;

const _: () = assert!(
    LAYERS.len() < Mask::BITS as usize,
    "Opening's mask is too narrow for LAYERS"
);

/// `bit`'s place in a [`Mask`].
fn mask(bit: u32) -> Mask {
    Mask::checked_shl(1, bit).expect("every popup's bit fits in the mask")
}

/// The popups whose opening and closing leave the keys as they were: the
/// picker's search takes them as it opens, the viewers have no control under
/// them to give them back to, and the rest see to the keys themselves.
const KEYLESS: [Layer; 14] = [
    Layer::Picker,
    Layer::Viewer,
    Layer::IconViewer,
    Layer::TtsPanel,
    Layer::CustomReminder,
    Layer::ScheduleMessage,
    Layer::Inbox,
    Layer::TabsClosed,
    Layer::Missed,
    Layer::ConfirmDelete,
    Layer::AskMessage,
    Layer::Modal,
    Layer::AccountPopover,
    Layer::Gallery,
];

/// A popup opening or closing: its bit, when it was first drawn so (empty
/// until then) and how far open it was then, which its `Motion` reads.
struct Moving {
    bit: u32,
    start: Cell<Option<Instant>>,
    from: motion::Open,
    closing: bool,
}

impl Layer {
    /// Whether it opens as a popup, growing and its dim fading in
    /// ([`Popup`]); the call's popups as a panel, without a dim.
    fn moves(self) -> bool {
        matches!(
            self,
            Layer::Mfa
                | Layer::TtsPanel
                | Layer::CustomReminder
                | Layer::ScheduleMessage
                | Layer::Inbox
                | Layer::TabsClosed
                | Layer::ConfirmDelete
                | Layer::AskMessage
                | Layer::Modal
                | Layer::IconViewer
                | Layer::AccountPopover
                | Layer::Gallery
                | Layer::MediaWall
                | Layer::Missed
                | Layer::Switcher
                | Layer::NewDm
                | Layer::Poll
                | Layer::LinkDialog
                | Layer::ServerDialog
                | Layer::ChatExport
                | Layer::Report
                | Layer::FolderColour
                | Layer::FavoriteDialog
                | Layer::MessageLog
                | Layer::Combos
                | Layer::FirstSteps
                | Layer::ModifyAttachment
                | Layer::SplitCuts
                | Layer::LinkCheck
                | Layer::Crowd
                | Layer::MetadataScan
                | Layer::InvisibleChat
                | Layer::TextTool
                | Layer::TextExtras
                | Layer::ComposeExtras
                | Layer::ReplyExtras
                | Layer::ImageCompare
                | Layer::MessageWords
                | Layer::LarpCord
                | Layer::Identity
                | Layer::HenchProfile
                | Layer::BackyActivity
                | Layer::ChannelExtras
                | Layer::FunExtras
                | Layer::SecretChat
                | Layer::SearchFilters
                | Layer::Badges
                | Layer::Shop
                | Layer::AppLauncher
                | Layer::AppPurchase
                | Layer::StatusEditor
                | Layer::HeaderPopover
                | Layer::Picker
                | Layer::Viewer
                | Layer::ProfileEditor
                | Layer::Permissions
                | Layer::ModView
                | Layer::Settings
                | Layer::ServerSettings
                | Layer::ChannelSettings
                | Layer::Forwarding
                | Layer::SwitchVoice
                | Layer::CameraPreview
                | Layer::PersonDialog
                | Layer::Reactions
                | Layer::AddFriend
                | Layer::FriendGroup
                | Layer::Leaving
                | Layer::TooLong
                | Layer::Sendguard
                | Layer::ServerCard
                | Layer::ExpressionCard
                | Layer::TagCard
                | Layer::Card
                | Layer::RoleCard
                | Layer::CallPopup
        )
    }

    /// Whether it opens over the window, so the menus' glass is taken
    /// as it does: the reply bar, the edit in its row, a selection and
    /// the threads' forms stay in the window, open beside what opens.
    pub fn floats(self) -> bool {
        !matches!(
            self,
            Layer::Selection
                | Layer::Search
                | Layer::Editing
                | Layer::Compose
                | Layer::AsideForm
                | Layer::AsideReply
        )
    }

    /// Whether it takes every key no field took while it's open; the
    /// others take only Escape, the rest of the keys going on to the
    /// timeline and the composer.
    fn takes_keys(self) -> bool {
        !matches!(
            self,
            Layer::Inbox
                | Layer::TabsClosed
                | Layer::Missed
                | Layer::SelectMenu
                | Layer::Forwarding
                | Layer::CallPopup
                | Layer::FullCall
                | Layer::Picker
                | Layer::ServerCard
                | Layer::ExpressionCard
                | Layer::TagCard
                | Layer::Card
                | Layer::RoleCard
                | Layer::Selection
                | Layer::TagsMenu
                | Layer::Search
                | Layer::Editing
                | Layer::Compose
                | Layer::AsideForm
                | Layer::AsideReply
                | Layer::Theatre
        )
    }

    /// Whether an Escape a field passed on ([`App::escape`]) closes it:
    /// those that take only Escape, the menu, and the switch-voice prompt,
    /// which no field is in.
    fn closes_on_escape(self) -> bool {
        !self.takes_keys()
            || matches!(
                self,
                Layer::Menu | Layer::SwitchVoice | Layer::CameraPreview
            )
    }

    /// Whether it's a dialog or a screen whose fields and controls Tab goes
    /// among, a popover of buttons (the account's, a profile card, the inbox)
    /// or a call, a video or a picture full screen; the switcher's moves its
    /// rows instead, a menu has its own keys, the picker's go by what it's
    /// over ([`App::picker_has_keys`]), and Delete's confirmation has its own
    /// two buttons.
    fn tabs_fields(self) -> bool {
        matches!(
            self,
            Layer::Mfa
                | Layer::AskMessage
                | Layer::Leaving
                | Layer::TooLong
                | Layer::Sendguard
                | Layer::Combos
                | Layer::FirstSteps
                | Layer::Badges
                | Layer::Shop
                | Layer::AppLauncher
                | Layer::AppPurchase
                | Layer::Permissions
                | Layer::ModView
                | Layer::Reactions
                | Layer::Gallery
                | Layer::MediaWall
                | Layer::Missed
                | Layer::SwitchVoice
                | Layer::CameraPreview
                | Layer::AccountPopover
                | Layer::Card
                | Layer::ServerCard
                | Layer::RoleCard
                | Layer::ExpressionCard
                | Layer::TagCard
                | Layer::CallPopup
                | Layer::Inbox
                | Layer::TabsClosed
                | Layer::SelectMenu
                | Layer::BackyActivity
                | Layer::FullCall
                | Layer::Theatre
                | Layer::Viewer
                | Layer::IconViewer
                | Layer::ClipFull
        ) || (self.field_keeps_escape()
            && !matches!(self, Layer::TtsPanel | Layer::Switcher | Layer::Search))
    }

    /// Whether a field in it keeps Escape to itself, only letting go of the
    /// keys: while one is open, a captured Escape closes it all the same.
    fn field_keeps_escape(self) -> bool {
        matches!(
            self,
            Layer::AddFriend
                | Layer::TtsPanel
                | Layer::CustomReminder
                | Layer::ScheduleMessage
                | Layer::FriendGroup
                | Layer::PersonDialog
                | Layer::Forwarding
                | Layer::Settings
                | Layer::ServerSettings
                | Layer::ChannelSettings
                | Layer::ProfileEditor
                | Layer::StatusEditor
                | Layer::NewDm
                | Layer::Poll
                | Layer::Switcher
                | Layer::ServerDialog
                | Layer::ChatExport
                | Layer::Report
                | Layer::FolderColour
                | Layer::FavoriteDialog
                | Layer::MessageLog
                | Layer::ModifyAttachment
                | Layer::SplitCuts
                | Layer::LinkCheck
                | Layer::Crowd
                | Layer::MetadataScan
                | Layer::InvisibleChat
                | Layer::TextTool
                | Layer::TextExtras
                | Layer::ComposeExtras
                | Layer::ReplyExtras
                | Layer::ImageCompare
                | Layer::MessageWords
                | Layer::LarpCord
                | Layer::Identity
                | Layer::HenchProfile
                | Layer::ChannelExtras
                | Layer::FunExtras
                | Layer::SecretChat
                | Layer::LinkDialog
                | Layer::SearchFilters
                | Layer::HeaderPopover
                | Layer::Search
                | Layer::TagsMenu
                | Layer::Modal
        )
    }
}

impl App {
    /// Whether `layer` is open now.
    fn is_open(&self, layer: Layer) -> bool {
        let state = self.client.state();
        match layer {
            Layer::TtsPanel => self.tts_panel.open,
            Layer::CustomReminder => state.bookmarks.custom.is_some(),
            Layer::ScheduleMessage => crate::composing::schedule_open(self) || self.stamp.is_some(),
            Layer::Inbox => self.inbox.is_some(),
            Layer::TabsClosed => self.tabs_popout && self.layout.channel_tabs.shown(),
            Layer::Mfa => self.client.app.mfa_prompt().is_some(),
            Layer::ConfirmDelete => state.confirm_delete.is_some(),
            Layer::AskMessage => state.asked.is_some(),
            Layer::SelectMenu => state.select_menu.is_some(),
            Layer::Modal => state.interaction_modal.is_some() && state.select_menu.is_none(),
            Layer::Viewer => state.viewer.is_some() && self.win.menu.is_none(),
            Layer::IconViewer => self.icon.is_some() && self.win.menu.is_none(),
            Layer::Switcher => state.switcher.is_some(),
            Layer::NewDm => state.new_dm.is_some(),
            Layer::Poll => state.poll_draft.is_some(),
            Layer::LinkDialog => crate::link_dialogs::is_open(state),
            Layer::SearchFilters => crate::search_filters::is_open(self),
            Layer::ServerDialog => crate::server_dialogs::is_open(state),
            Layer::ChatExport => state.chat_export.is_some(),
            Layer::Report => state.report.is_some(),
            Layer::FolderColour => self.folder_colour.is_some(),
            Layer::FavoriteDialog => self.favorite_dialog.is_some(),
            Layer::MessageLog => self.message_log.is_some(),
            Layer::Combos => self.combos,
            Layer::FirstSteps => self.first_steps.is_some(),
            Layer::ModifyAttachment => {
                self.modify_attachment.is_some()
                    || self.image_extras.markup.is_some()
                    || self.file_view.is_some()
            }
            Layer::SplitCuts => self.split_cuts.is_some(),
            Layer::LinkCheck => self.link_check.is_some(),
            Layer::Crowd => self.crowd.shown.is_some(),
            Layer::MetadataScan => self.look.scan.is_some(),
            Layer::InvisibleChat => crate::look_more::dialog_open(&self.look.more),
            Layer::TextTool => self.text_tool.is_some(),
            Layer::TextExtras => crate::writing_extras::open(&self.text_extras),
            Layer::ComposeExtras => crate::compose_extras::open(&self.compose_extras),
            Layer::ReplyExtras => crate::reply_extras::open(&self.reply_extras),
            Layer::ImageCompare => crate::image_compare::open(&self.inspect_tools.compare),
            Layer::MessageWords => self.inspect_tools.words.shown.is_some(),
            Layer::LarpCord => crate::larpcord::open(&self.larpcord),
            Layer::Identity => crate::identity::open(&self.identity),
            Layer::HenchProfile => crate::henchman_profile::open(self),
            Layer::BackyActivity => self.backy_activity,
            Layer::ChannelExtras => crate::channel_extras::open(&self.channel_extras),
            Layer::FunExtras => crate::fun_extras::open(&self.fun_extras),
            Layer::SecretChat => self.secret_chat.is_some(),
            Layer::StatusEditor => state.status_editor.is_some(),
            Layer::AccountPopover => self.status.popover.is_some(),
            Layer::HeaderPopover => crate::header_popovers::popover_open(self),
            Layer::ProfileEditor => self.editor_open(),
            Layer::Permissions => state.permissions.is_some(),
            Layer::ModView => state.mod_view.is_some(),
            Layer::Badges => state.badges.is_some(),
            Layer::Shop => crate::shop::dialog_open(state),
            Layer::AppLauncher => self.composer.launcher.is_some(),
            Layer::AppPurchase => state.app_purchase.is_some(),
            Layer::Settings => self.win.settings.is_open(),
            Layer::ServerSettings => self.server_screen.is_open(),
            Layer::ChannelSettings => self.channel_screen.is_open(),
            Layer::Forwarding => state.forwarding.is_some(),
            Layer::SwitchVoice => state.switch_voice.is_some(),
            Layer::CameraPreview => crate::call::camera_preview::view_open(self),
            Layer::PersonDialog => state.person_dialog.is_some(),
            Layer::Reactions => state.reactions.is_some(),
            Layer::AddFriend => state.add_friend.is_some(),
            Layer::FriendGroup => self.friends.group.is_some(),
            Layer::Leaving => self.leaving.is_some(),
            Layer::TooLong => self.composer.too_long.is_some(),
            Layer::Sendguard => crate::sendguard::is_open(self),
            Layer::Menu => self.win.menu.is_some(),
            Layer::CallPopup => self.call.popup.is_some() || self.call.share_listing.is_some(),
            Layer::ClipFull => self.playback.clip_full,
            Layer::FullCall => crate::call::stage::full_shown(self),
            Layer::Gallery => self.gallery_open,
            Layer::MediaWall => state.media_wall.is_some(),
            Layer::Missed => self.missed.is_some(),
            Layer::Theatre => crate::call::stage::theatre_shown(self),
            Layer::Picker => self.win.picker.is_open(),
            Layer::ServerCard => self.cards.server.is_some(),
            Layer::ExpressionCard => self.cards.expression.is_some(),
            Layer::TagCard => self.win.tag_card.is_open(),
            Layer::Card => self.profiles.card.is_some() || self.profiles.shown.is_some(),
            Layer::RoleCard => state.role.is_some(),
            Layer::Selection => self.timeline.selection.is_some(),
            Layer::TagsMenu => self.forum_post.tags_menu || self.forum_post.sort_menu,
            Layer::Search => {
                crate::search::beside(self)
                    || crate::web_extras::beside(self)
                    || crate::reply_chain::beside(self)
            }
            Layer::Editing => self.composer.editing.is_some(),
            Layer::Compose => state.compose().is_some(),
            Layer::AsideForm => crate::thread::aside_shown(self) && state.new_thread().is_some(),
            Layer::AsideReply => {
                crate::thread::aside_shown(self) && state.aside_compose().is_some()
            }
        }
    }

    /// Notes the popups that opened and closed since the last message: one
    /// that opened starts its motion as it's first drawn, one closed that's
    /// drawn going starts closing, and the rest forget theirs. Nothing
    /// changes while the same popups stay open and the same go. Says whether
    /// one opened, and whether one closed.
    pub(super) fn follow_popups(&mut self) -> (bool, bool) {
        let mut open: Mask = 0;
        for (at, layer) in LAYERS.iter().enumerate() {
            // These aren't over the menu open on them, but they're still there.
            let under = match layer {
                Layer::Viewer => self.client.state().viewer.is_some(),
                Layer::IconViewer => self.icon.is_some(),
                Layer::Modal => self.client.state().interaction_modal.is_some(),
                _ => false,
            };
            if layer.moves() && (under || self.is_open(*layer)) {
                open |= mask(at as u32);
            }
        }
        if self
            .profiles
            .shown
            .as_ref()
            .is_some_and(|shown| shown.look.view.large)
        {
            open |= mask(Popup::FullProfile.bit());
        }
        let leaving = self.popups_leaving();
        let opening = &mut self.opening;
        if open == opening.open && leaving == opening.leaving {
            return (false, false);
        }
        let keyed = !KEYLESS.iter().fold(0, |keyless, layer| {
            keyless | mask(Popup::Layer(*layer).bit())
        });
        let changed = (
            open & !opening.open & keyed != 0,
            opening.open & !open & keyed != 0,
        );
        let now = motion::moment();
        opening.moving.retain_mut(|moving| {
            let bit = mask(moving.bit);
            if open & bit != 0 || moving.closing {
                return open & bit != 0 || leaving & bit != 0;
            }
            if leaving & bit == 0 {
                return false;
            }
            // Just closed, and drawn going from as far open as it had got.
            let start = moving.start.take();
            moving.from = moving.from.at(start, now, Popup::kind(moving.bit), false);
            moving.closing = true;
            true
        });
        for bit in 0..Mask::BITS {
            if open & !opening.open & mask(bit) == 0 {
                continue;
            }
            // One opened again as it closes grows on from there.
            let from = match opening.moving.iter().position(|each| each.bit == bit) {
                Some(at) => {
                    let going = opening.moving.remove(at);
                    let start = going.start.get();
                    going.from.at(start, now, Popup::kind(bit), going.closing)
                }
                // Or still seen going, though it kept nothing.
                None => motion::Open::part(ghost::still_open(POPUPS, u64::from(bit), now)),
            };
            opening.moving.push(Moving {
                bit,
                start: Cell::new(None),
                from,
                closing: false,
            });
        }
        opening.open = open;
        opening.leaving = leaving;
        changed
    }

    /// The keys after a message: a control under what just opened lets them
    /// go, one that opened what just closed has them again, and a screen
    /// reader is told of the dialog or screen that's now on top.
    pub(super) fn follow_keys(&mut self, (opened, closed): (bool, bool)) -> Task<Message> {
        let home = self.keys_home();
        let keys = if opened {
            super::focus::settled(false)
        } else if let Some(pressed) = home {
            super::focus::home(pressed)
        } else if closed && self.dialog_holds_keys() {
            super::focus::back()
        } else {
            Task::none()
        };
        if self.lock.locked || !crate::desktop::desktop().reader_listens() {
            return keys;
        }
        let top = self.layers().find(|layer| {
            layer.takes_keys()
                && !matches!(
                    layer,
                    // Settings says its section's name itself; the rest are
                    // no dialogs.
                    Layer::Settings
                        | Layer::TtsPanel
                        | Layer::Viewer
                        | Layer::IconViewer
                        | Layer::ClipFull
                        | Layer::Switcher
                        | Layer::HeaderPopover
                        | Layer::AccountPopover
                        | Layer::Menu
                )
        });
        if top == self.opening.told {
            return keys;
        }
        self.opening.told = top;
        let Some(top) = top else {
            return keys;
        };
        let name = match top {
            Layer::ServerSettings => Some(tr("Server settings")),
            Layer::ChannelSettings => Some(tr("Channel settings")),
            Layer::ProfileEditor => Some(tr("Edit Profile")),
            _ => None,
        };
        // Those whose last button is what Enter does (`layer_key`).
        let enter = matches!(
            top,
            Layer::ConfirmDelete
                | Layer::AskMessage
                | Layer::Leaving
                | Layer::SwitchVoice
                | Layer::CameraPreview
        );
        keys.chain(super::focus::opened(name, enter))
    }

    /// A control was just pressed with a key: what it opened, if anything
    /// did, is noted with it.
    pub(super) fn note_pressed(&mut self) {
        let (top, under) = {
            let mut open = self.layers().filter(|layer| layer.floats());
            (open.next(), open.next())
        };
        let Some(layer) = top else {
            self.opening.came.clear();
            return;
        };
        if self
            .opening
            .came
            .last()
            .is_none_or(|last| last.layer != layer)
        {
            self.opening.came.push(Came {
                pressed: press::last_pressed(),
                layer,
                under,
            });
        }
    }

    /// The press of the control whose layer Escape just closed, or that closed
    /// some other way over the dialog the control is in. Where it opened
    /// another as it closed (a menu its dialog), that one stands in its place.
    fn keys_home(&mut self) -> Option<u64> {
        let escaped = std::mem::take(&mut self.opening.escaped);
        let mut closed = None;
        while let Some(last) = self.opening.came.last().copied() {
            if self.is_open(last.layer) {
                break;
            }
            self.opening.came.pop();
            closed = Some(last);
        }
        let closed = closed?;
        if escaped {
            return Some(closed.pressed);
        }
        let top = self.layers().find(|layer| layer.floats())?;
        if closed.under == Some(top) {
            return self.dialog_holds_keys().then_some(closed.pressed);
        }
        if self
            .opening
            .came
            .last()
            .is_none_or(|last| last.layer != top)
        {
            self.opening.came.push(Came {
                layer: top,
                ..closed
            });
        }
        None
    }

    /// The popups closed and still drawn going, by their bits: the
    /// screens the window keeps closed ([`crate::slot::Closes::LEAVES`]).
    fn popups_leaving(&self) -> Mask {
        let mut leaving: Mask = 0;
        if self.win.settings.leaving().is_some() {
            leaving |= mask(Popup::Layer(Layer::Settings).bit());
        }
        if self.win.tag_card.leaving().is_some() {
            leaving |= mask(Popup::Layer(Layer::TagCard).bit());
        }
        leaving
    }

    /// `popup` closed has been drawn going: what it showed goes.
    pub(super) fn popup_gone(&mut self, popup: Popup) {
        match popup {
            Popup::Layer(Layer::Settings) => self.win.settings.gone(),
            Popup::Layer(Layer::TagCard) => self.win.tag_card.gone(),
            _ => {}
        }
        let bit = popup.bit();
        self.opening
            .moving
            .retain(|moving| !(moving.closing && moving.bit == bit));
    }

    /// The popups moving, by their bits and whether each is closing, for
    /// the tests.
    #[cfg(test)]
    pub(crate) fn popups_moving(&self) -> Vec<(u32, bool)> {
        self.opening
            .moving
            .iter()
            .map(|moving| (moving.bit, moving.closing))
            .collect()
    }

    /// The call's switch prompt, opening as a popup.
    pub fn switch_popup<'a>(
        &'a self,
        layer: iced::Element<'a, Message>,
    ) -> iced::Element<'a, Message> {
        self.popup(Popup::Layer(Layer::SwitchVoice), layer)
    }

    /// "Ready to video chat?", opening as a popup.
    pub fn camera_preview_popup<'a>(
        &'a self,
        layer: iced::Element<'a, Message>,
    ) -> iced::Element<'a, Message> {
        self.popup(Popup::Layer(Layer::CameraPreview), layer)
    }

    /// `layer`, opening or closing as `popup` does ([`Popup`]).
    pub(super) fn popup<'a>(
        &'a self,
        popup: Popup,
        layer: iced::Element<'a, Message>,
    ) -> iced::Element<'a, Message> {
        let (bit, kind) = (popup.bit(), Popup::kind(popup.bit()));
        let layer = self.popup_moving(popup, layer);
        // These two are kept, and close by themselves; the rest are gone at
        // once, and their last drawing goes as they came.
        if matches!(popup, Popup::Layer(Layer::Settings | Layer::TagCard)) {
            return layer;
        }
        ghost::shuts(layer, POPUPS, u64::from(bit), kind)
    }

    /// As [`App::popup`], for one over the title bar too: it isn't in the
    /// window's content.
    pub(super) fn popup_over<'a>(
        &'a self,
        layer: Layer,
        shown: iced::Element<'a, Message>,
    ) -> iced::Element<'a, Message> {
        let popup = Popup::Layer(layer);
        let (bit, kind) = (popup.bit(), Popup::kind(popup.bit()));
        ghost::shuts_over(
            self.popup_moving(popup, shown),
            POPUPS,
            u64::from(bit),
            kind,
        )
    }

    /// `layer`, on its way open or closed if `popup` is.
    fn popup_moving<'a>(
        &'a self,
        popup: Popup,
        layer: iced::Element<'a, Message>,
    ) -> iced::Element<'a, Message> {
        let bit = popup.bit();
        let kind = Popup::kind(bit);
        match self.opening.moving.iter().find(|each| each.bit == bit) {
            Some(moving) if moving.closing => motion::leave(
                layer,
                &moving.start,
                moving.from,
                Message::PopupGone(popup),
                kind,
            ),
            Some(moving) => motion::motion(layer, &moving.start, moving.from, kind),
            None => layer,
        }
    }

    /// What's open, in the order they take keys and Escape.
    pub fn layers(&self) -> impl Iterator<Item = Layer> + '_ {
        LAYERS.into_iter().filter(|layer| self.is_open(*layer))
    }

    /// Whether a layer that takes every key is open: a dialog, a menu, the
    /// settings.
    pub fn keys_held(&self) -> bool {
        self.layers().any(Layer::takes_keys)
    }

    /// Whether a dialog or a screen that takes every key is open: not a
    /// popover from the header or the account's panel, a page that shows in
    /// the window, nor a menu, which closes as something else opens.
    pub fn dialog_holds_keys(&self) -> bool {
        self.layers().any(|layer| {
            layer.takes_keys()
                && !matches!(
                    layer,
                    Layer::HeaderPopover | Layer::AccountPopover | Layer::Gallery | Layer::Menu
                )
        })
    }

    /// Whether an open layer's field keeps Escape, which the window then
    /// takes as captured (`App::subscription`).
    pub fn field_keeps_escape(&self) -> bool {
        self.searching.naming.is_some()
            || crate::inbox_to_do::editing(self)
            || self.layers().any(Layer::field_keeps_escape)
    }

    /// Whether Tab goes from field to field ([`super::focus`]): on the
    /// sign-in screen, and while the topmost thing open is a dialog or a
    /// screen of settings with fields, or the picker, over whatever it was
    /// opened from; not under a menu, which has its own keys, nor while a
    /// keybind is recorded, which may be Tab.
    fn tabs_fields(&self) -> bool {
        if !crate::signin::workspace(self) {
            return true;
        }
        !self.recording_keybind()
            && !self.is_open(Layer::Menu)
            && (self.picker_has_keys()
                || self
                    .layers()
                    .find(|layer| layer.floats())
                    .is_some_and(Layer::tabs_fields))
    }

    /// Whether the picker is open and the keys are its own: nothing that
    /// takes them is, but what it was opened from, under it.
    fn picker_has_keys(&self) -> bool {
        let Some(picker) = self.win.picker.get() else {
            return false;
        };
        let taker = self.layers().find(|layer| layer.takes_keys());
        taker.is_none_or(|layer| match layer {
            Layer::ProfileEditor
            | Layer::Settings
            | Layer::ServerSettings
            | Layer::ChannelSettings
            | Layer::StatusEditor => !self.is_open(Layer::Menu),
            Layer::Poll => matches!(picker.target, picker::Target::Poll(..)),
            _ => false,
        })
    }

    /// Keys no field took: Tab goes among a dialog's fields; the first open
    /// layer that takes every key has them; else Discord's shortcuts
    /// (`shortcuts.rs`), a voice message's volume open has its own, as has
    /// the video under the pointer playing, then the keyboard's steps
    /// through messages, Ctrl+C for the timeline's selection, Escape for the
    /// first thing it closes, and typing and Ctrl+V for the composer.
    pub fn key(&mut self, key: keyboard::Key, modifiers: keyboard::Modifiers) -> Task<Message> {
        // An Escape that closed a dropdown closes nothing else.
        if key == keyboard::Key::Named(key::Named::Escape) && press::took_escape() {
            return Task::none();
        }
        self.key_writing(key, modifiers, None)
    }

    /// [`App::key`], with `text`, what the system writes for the key, with
    /// Shift and Caps Lock in it: what typing puts in the composer.
    pub fn key_writing(
        &mut self,
        key: keyboard::Key,
        modifiers: keyboard::Modifiers,
        text: Option<&str>,
    ) -> Task<Message> {
        // A video popped out over its whole screen: Escape in its window
        // brings it back, and closes nothing in this one.
        if key == keyboard::Key::Named(key::Named::Escape)
            && let Some(id) = crate::call::popout::filled(self)
        {
            crate::call::popout::fill(self, id, false);
            return Task::none();
        }
        // App Lock: what's typed goes to the password's field, never to what
        // the lock hides.
        if self.lock.locked {
            return operation::focus(crate::app_lock::FIELD);
        }
        let named = match &key {
            keyboard::Key::Named(named) => Some(*named),
            _ => None,
        };
        self.opening.escaped = named == Some(key::Named::Escape);
        // With a panel's own window in front the keys are that one's.
        if let Some(task) = crate::panel_windows::key(self, &key, named, modifiers) {
            return task;
        }
        let ctrl_c = modifiers.command() && key.as_ref() == keyboard::Key::Character("c");
        // A bio's selection copies over the layer it's in: one's own card
        // from the account panel takes the keys.
        if ctrl_c && let Some(copied) = crate::timeline::selection::copied_bio(self) {
            return iced::clipboard::write(copied);
        }
        if named == Some(key::Named::Tab)
            && !modifiers.command()
            && !modifiers.control()
            && !modifiers.alt()
            && self.tabs_fields()
        {
            // A call's controls full screen show, as the pointer has them.
            crate::call::stage::stir_controls(self);
            return super::focus::step(!modifiers.shift());
        }
        // The Menu key and Shift+F10 open the context menu of the control
        // with the keys, as a right click on it does.
        let menu = match named {
            Some(key::Named::ContextMenu) => modifiers.is_empty(),
            Some(key::Named::F10) => modifiers == keyboard::Modifiers::SHIFT,
            _ => false,
        };
        if menu && press::held().is_some() && !self.is_open(Layer::Menu) {
            return super::focus::menu();
        }
        // A link in a text is pressed where it is, as by the mouse.
        if matches!(named, Some(key::Named::Enter | key::Named::Space))
            && modifiers.is_empty()
            && press::held() == Some(press::Role::Link)
            && !self.is_open(Layer::Menu)
        {
            return super::focus::follow();
        }
        // The arrows go through an open dropdown's rows and a screen's pages.
        if matches!(named, Some(key::Named::ArrowDown | key::Named::ArrowUp))
            && modifiers.is_empty()
            && press::held().is_some_and(press::Role::arrows)
            && self.tabs_fields()
        {
            return super::focus::step_rows(named == Some(key::Named::ArrowDown));
        }
        // The arrows the picker's search left go among its tiles, over what
        // it was opened from: the chat, or a screen of settings. Typing with
        // one of its controls held goes back to the search.
        let taker = self.layers().find(|layer| layer.takes_keys());
        if self.picker_has_keys() {
            if let Some(task) = crate::picker::step_key(self, named, modifiers) {
                return task;
            }
            if let Some(task) = crate::picker::control_key(self, &key, modifiers, text) {
                return task;
            }
        }
        // The arrows the soundboard's search left go among its sounds.
        if taker.is_none()
            && !self.is_open(Layer::Menu)
            && let Some(task) = crate::call::popups::soundboard::step_key(self, named, modifiers)
        {
            return task;
        }
        let f6 = named == Some(key::Named::F6)
            && (modifiers.is_empty() || modifiers == keyboard::Modifiers::SHIFT);
        if let Some(layer) = taker {
            // A menu opened from a screen has the keys until it closes.
            if self.is_open(Layer::Menu)
                && matches!(
                    layer,
                    Layer::ProfileEditor
                        | Layer::ModView
                        | Layer::Settings
                        | Layer::ServerSettings
                        | Layer::ChannelSettings
                )
            {
                return crate::menus::menu_key(self, named);
            }
            // F6 goes between a screen's list of pages and its page.
            if f6 && self.tabs_fields() {
                return super::focus::other_part();
            }
            return self.layer_key(layer, &key, named, modifiers);
        }
        // F6 goes among the window's parts; in one of its lists the arrows
        // step through the rows, and Escape goes back to the composer.
        if f6 && crate::signin::workspace(self) {
            return super::focus::next_place(self, !modifiers.shift());
        }
        // What one opened over the window has the keys first.
        let floats = self.layers().any(Layer::floats);
        if !floats && let Some(task) = self.message_key(&key, named, modifiers) {
            return task;
        }
        if !floats && let Some(task) = crate::call::board::key(self, &key, modifiers) {
            return task;
        }
        let held = press::held().filter(|_| !floats);
        if let Some(role) = held
            && let Some(task) = self.window_key(role, named, modifiers)
        {
            return task;
        }
        if let Some(shortcut) = crate::shortcuts::of(&key, modifiers) {
            return self.shortcut(shortcut);
        }
        if let Some(task) = crate::picker::gifs_key(self, &key, modifiers) {
            return task;
        }
        if let Some(task) = crate::playback::voice_key(self, named) {
            return task;
        }
        if !modifiers.command()
            && !modifiers.alt()
            && let Some(task) = crate::playback::clip_key(self, &key, false)
        {
            return task;
        }
        if !floats && let Some(task) = crate::timeline::vim::key(self, &key, modifiers, text) {
            return task;
        }
        if self.keyed.is_some()
            && let Some(task) = crate::timeline::keys::browse_key(self, &key, modifiers)
        {
            return task;
        }
        if ctrl_c && let Some(copied) = crate::timeline::selection::copied_selection(self) {
            return iced::clipboard::write(copied);
        }
        if named == Some(key::Named::Escape) {
            return self.escape();
        }
        crate::composer::type_anywhere(self, &key, modifiers, text)
    }

    /// A key while stepping through the messages, for what's in the one
    /// stepped on: Tab, and from one of its controls the left and right
    /// arrows, go round them; Escape lets go of the control and the keys that
    /// step go on from there, both with the message still the one stepped
    /// on. None for any other key.
    fn message_key(
        &mut self,
        key: &keyboard::Key,
        named: Option<key::Named>,
        modifiers: keyboard::Modifiers,
    ) -> Option<Task<Message>> {
        self.keyed.as_ref()?;
        let named = named?;
        let held = press::held();
        // An open dropdown's rows are its own ([`App::window_key`]).
        if matches!(
            held,
            Some(press::Role::List { open: true } | press::Role::Option { .. })
        ) {
            return None;
        }
        if named == key::Named::Tab {
            let alone = modifiers.is_empty() || modifiers == keyboard::Modifiers::SHIFT;
            return alone.then(|| super::focus::step_message(!modifiers.shift()));
        }
        if held.is_none() || !modifiers.is_empty() {
            return None;
        }
        match named {
            key::Named::ArrowLeft | key::Named::ArrowRight => {
                Some(super::focus::step_message(named == key::Named::ArrowRight))
            }
            key::Named::Escape => {
                backcord_iced_kit::field::take_keys();
                Some(Task::none())
            }
            key::Named::ArrowUp
            | key::Named::ArrowDown
            | key::Named::PageUp
            | key::Named::PageDown
            | key::Named::Home
            | key::Named::End => {
                backcord_iced_kit::field::take_keys();
                crate::timeline::keys::browse_key(self, key, modifiers)
            }
            _ => None,
        }
    }

    /// A key with one of the window's own controls held, and nothing over it:
    /// in a list the arrows, Home and End go through its rows; from a button
    /// Tab and the arrows go round the others; Escape goes back to the
    /// composer. None for any other key.
    fn window_key(
        &self,
        role: press::Role,
        named: Option<key::Named>,
        modifiers: keyboard::Modifiers,
    ) -> Option<Task<Message>> {
        let named = named?;
        // An open dropdown's rows are a popup's, as in a dialog.
        let dropdown = matches!(
            role,
            press::Role::List { open: true } | press::Role::Option { .. }
        );
        if named == key::Named::Tab && !matches!(role, press::Role::Row { .. }) {
            if !modifiers.is_empty() && modifiers != keyboard::Modifiers::SHIFT {
                return None;
            }
            return Some(if dropdown {
                super::focus::step(!modifiers.shift())
            } else {
                super::focus::step_button(!modifiers.shift())
            });
        }
        if !modifiers.is_empty() {
            return None;
        }
        let forward = matches!(named, key::Named::ArrowDown | key::Named::ArrowRight);
        match (role, named) {
            (press::Role::Row { list, .. }, key::Named::ArrowDown | key::Named::ArrowUp) => {
                Some(super::focus::step_list(list, forward))
            }
            (press::Role::Row { list, .. }, key::Named::Home | key::Named::End) => {
                Some(super::focus::list_end(list, named == key::Named::End))
            }
            (press::Role::Row { .. }, key::Named::Escape) => Some(crate::composer::refocus(self)),
            (press::Role::Row { .. }, _) => None,
            (_, key::Named::ArrowDown | key::Named::ArrowUp) if dropdown => {
                Some(super::focus::step_rows(forward))
            }
            _ if dropdown => None,
            (
                _,
                key::Named::ArrowDown
                | key::Named::ArrowUp
                | key::Named::ArrowLeft
                | key::Named::ArrowRight,
            ) => Some(super::focus::step_button(forward)),
            (_, key::Named::Escape) => Some(crate::composer::refocus(self)),
            _ => None,
        }
    }

    /// A key for a layer that takes them all: those with keys of their own
    /// have their handler, the rest close on Escape, and the switch-voice
    /// prompt and the leave dialog say yes on Enter.
    fn layer_key(
        &mut self,
        layer: Layer,
        pressed: &keyboard::Key,
        named: Option<key::Named>,
        modifiers: keyboard::Modifiers,
    ) -> Task<Message> {
        match (layer, named) {
            (Layer::TtsPanel, _) => crate::tts_panel::key(self, named),
            (Layer::ConfirmDelete, _) => crate::dialogs::confirm_key(self, named),
            (Layer::TextExtras, Some(key::Named::Enter)) => crate::writing_extras::key(self, named),
            (Layer::ReplyExtras, Some(key::Named::ArrowLeft | key::Named::ArrowRight)) => {
                crate::reply_extras::key(self, named)
            }
            (Layer::AskMessage, Some(key::Named::Escape | key::Named::Enter)) => {
                let yes = named == Some(key::Named::Enter);
                // A program's or an Activity's question can come while
                // typing: Enter isn't
                // its yes.
                let program = matches!(
                    self.client.state().asked.as_ref().map(|asked| &asked.ask),
                    Some(
                        backcord_core::application::MessageAsk::GameInvites { .. }
                            | backcord_core::application::MessageAsk::Activity(_)
                    )
                );
                if yes && program {
                    return Task::none();
                }
                self.update(Message::Dialog(crate::dialogs::Event::Answer(yes)))
            }
            (Layer::Viewer, Some(key::Named::ArrowLeft)) => {
                self.image_event(crate::image_viewer::Event::Step(-1))
            }
            (Layer::Viewer, Some(key::Named::ArrowRight)) => {
                self.image_event(crate::image_viewer::Event::Step(1))
            }
            (Layer::Viewer, _) => {
                let mut cx = crate::ctx::cx!(self);
                self.viewer.key(pressed, &mut cx)
            }
            // The media wall's pictures, one after another.
            (Layer::IconViewer, Some(key::Named::ArrowLeft)) => {
                crate::media_wall::update(self, crate::media_wall::Event::Step(-1))
            }
            (Layer::IconViewer, Some(key::Named::ArrowRight)) => {
                crate::media_wall::update(self, crate::media_wall::Event::Step(1))
            }
            // The root's, which runs the command palette's commands.
            (Layer::Switcher, Some(key::Named::Enter)) => {
                self.switcher_event(crate::switcher::Event::Go)
            }
            (Layer::Switcher, _) => {
                let mut cx = crate::ctx::cx!(self);
                self.quick.key(named, modifiers.shift(), &mut cx)
            }
            (Layer::LinkDialog, _) => {
                let mut cx = crate::ctx::cx!(self);
                self.link_dialogs.key(named, &mut cx)
            }
            (Layer::ServerDialog, _) => {
                let mut cx = crate::ctx::cx!(self);
                self.server_dialogs.key(named, &mut cx)
            }
            (Layer::PersonDialog, _) => {
                let mut cx = crate::ctx::cx!(self);
                self.person.key(named, &mut cx)
            }
            (Layer::Menu, _) => crate::menus::menu_key(self, named),
            // Ctrl+P again closes the pins.
            (Layer::HeaderPopover, _)
                if crate::shortcuts::of(pressed, modifiers)
                    == Some(crate::shortcuts::Shortcut::Pins) =>
            {
                self.shortcut(crate::shortcuts::Shortcut::Pins)
            }
            // Ctrl+/ again closes Keyboard Combos.
            (Layer::Combos, _)
                if crate::shortcuts::of(pressed, modifiers)
                    == Some(crate::shortcuts::Shortcut::Combos) =>
            {
                self.shut(layer)
            }
            (Layer::ClipFull, _) => {
                crate::playback::clip_key(self, pressed, true).unwrap_or_else(Task::none)
            }
            (Layer::SwitchVoice, Some(key::Named::Enter)) => {
                crate::call::update(self, crate::call::Event::Switch(true))
            }
            (Layer::CameraPreview, Some(key::Named::Enter)) => crate::call::update(
                self,
                crate::call::Event::CameraPreview(crate::call::camera_preview::Event::Confirm),
            ),
            (Layer::Leaving, Some(key::Named::Enter)) => crate::dialogs::leave(self, true),
            (Layer::TooLong, Some(key::Named::Enter)) => {
                crate::composer::update(self, crate::composer::Event::TooLong(true))
            }
            (Layer::Sendguard, Some(key::Named::Enter)) => {
                crate::sendguard::update(self, crate::sendguard::Event::Enter)
            }
            (_, Some(key::Named::Escape)) => self.shut(layer),
            _ => Task::none(),
        }
    }

    /// Escape where nothing else took it: the first open thing it closes.
    pub fn escape(&mut self) -> Task<Message> {
        // A server dragged on the rail goes back to its place.
        if self.rail.drag.take().is_some() {
            return Task::none();
        }
        // A saved search being named keeps the name it had.
        if self.searching.naming.take().is_some() {
            return Task::none();
        }
        let first = self.layers().find(|layer| layer.closes_on_escape());
        // With nothing over the list, a folder or a category being named
        // keeps the name it had.
        if first.is_none_or(|layer| !layer.floats())
            && let Some(left) = self.leave_name()
        {
            return left;
        }
        // A role's card over the profile it was opened from goes first.
        let first = match first {
            Some(Layer::Card) if self.cards.role_over && self.is_open(Layer::RoleCard) => {
                Some(Layer::RoleCard)
            }
            first => first,
        };
        match first {
            Some(layer) => self.shut(layer),
            // Shift+Escape marks the server read, as Discord's does.
            None if self.modifiers.shift() => self.mark_server_read(),
            // Then the messages picked with Ctrl.
            None if !self.timeline.picked.is_empty() => {
                self.timeline.picked.clear();
                Task::none()
            }
            // With nothing to close, Escape marks the channel read and goes
            // to its newest messages, as Discord's does.
            None => {
                let read = self.mark_channel_read();
                Task::batch([read, crate::timeline::scroll::to_present(self)])
            }
        }
    }

    /// The cards open, the topmost first; not the full profile, which is a
    /// dialog.
    fn cards_open(&self) -> Vec<Layer> {
        let over = self.cards.role_over;
        [
            Layer::TagCard,
            Layer::ExpressionCard,
            Layer::ServerCard,
            if over { Layer::RoleCard } else { Layer::Card },
            if over { Layer::Card } else { Layer::RoleCard },
        ]
        .into_iter()
        .filter(|layer| match layer {
            Layer::Card => self.profiles.card.is_some(),
            layer => self.is_open(*layer),
        })
        .collect()
    }

    /// Closes the topmost card, as Escape does; none open, nothing.
    pub fn shut_top_card(&mut self) -> Option<Task<Message>> {
        let top = self.cards_open().first().copied()?;
        Some(self.shut(top))
    }

    /// Closes every card, as a press outside them does: a note being written
    /// on one is kept.
    pub fn shut_cards(&mut self) -> Task<Message> {
        let open = self.cards_open();
        Task::batch(open.into_iter().map(|layer| match layer {
            // Not through `update`: App Lock, shutting, takes no message.
            Layer::Card => self.profile_event(crate::profile::Event::Close),
            layer => self.shut(layer),
        }))
    }

    /// Closes `layer` as Escape does.
    fn shut(&mut self, layer: Layer) -> Task<Message> {
        match layer {
            Layer::TtsPanel => crate::tts_panel::update(self, crate::tts_panel::Event::Close),
            Layer::CustomReminder => {
                crate::reminders::update(self, crate::reminders::Event::Cancel)
            }
            Layer::ScheduleMessage if self.stamp.is_some() => {
                crate::quick_tools::update(self, crate::quick_tools::Event::Close)
            }
            Layer::ScheduleMessage => crate::composing::schedule_escape(self),
            Layer::TabsClosed => {
                self.tabs_popout = false;
                Task::none()
            }
            // A Snooze Reminder's menu over it goes first.
            Layer::Inbox if self.win.menu.is_some() => {
                self.win.menu = None;
                Task::none()
            }
            // Its question goes first, then the inbox.
            Layer::Inbox => {
                // A task being written anew goes back to what it was first.
                if crate::inbox_to_do::leave_edit(self) {
                    return Task::none();
                }
                match &mut self.inbox {
                    Some(inbox) if inbox.asking_read => inbox.asking_read = false,
                    _ => self.inbox = None,
                }
                Task::none()
            }
            Layer::IconViewer => self.icon_event(crate::icon_viewer::Event::Close),
            // A file's whole text shares its layer: neither opens over the
            // other.
            Layer::ModifyAttachment if self.file_view.is_some() => crate::file_view::escape(self),
            // Image Markup's dialog is Modify Attachment's next step.
            Layer::ModifyAttachment if self.image_extras.markup.is_some() => {
                crate::image_markup::update(self, crate::image_markup::Event::Close)
            }
            Layer::ModifyAttachment => {
                crate::modify_attachment::update(self, crate::modify_attachment::Event::Close)
            }
            Layer::SplitCuts => crate::split_cuts::update(self, crate::split_cuts::Event::Close),
            Layer::LinkCheck => crate::link_check::update(self, crate::link_check::Event::Close),
            Layer::Crowd => crate::crowd::escape(self),
            Layer::MetadataScan => {
                crate::look_plugins::update(self, crate::look_plugins::Event::CloseScan)
            }
            Layer::TextTool => crate::text_tools::update(self, crate::text_tools::Event::Close),
            Layer::TextExtras => {
                crate::writing_extras::update(self, crate::writing_extras::Event::Close)
            }
            Layer::ComposeExtras => {
                crate::compose_extras::update(self, crate::compose_extras::Event::FolderClose)
            }
            Layer::ReplyExtras => {
                crate::reply_extras::update(self, crate::reply_extras::Event::Close)
            }
            Layer::ImageCompare => {
                crate::inspect_tools::update(self, crate::inspect_tools::Event::CompareClose)
            }
            Layer::MessageWords => {
                crate::message_changes::update(self, crate::message_changes::Event::Close)
            }
            Layer::LarpCord => crate::larpcord::update(self, crate::larpcord::Event::Close),
            Layer::Identity => crate::identity::update(self, crate::identity::Event::Close),
            Layer::HenchProfile => {
                crate::henchman_profile::update(self, crate::henchman_profile::Event::Close)
            }
            Layer::BackyActivity => crate::backy::popout(self, crate::backy::Popout::Close),
            Layer::ChannelExtras => {
                crate::channel_extras::update(self, crate::channel_extras::Event::Close)
            }
            Layer::FunExtras => crate::fun_extras::update(self, crate::fun_extras::Event::Close),
            Layer::InvisibleChat => crate::look_plugins::update(
                self,
                crate::look_plugins::Event::More(crate::look_more::Event::Close),
            ),
            Layer::SecretChat => crate::secret_chat::update(self, crate::secret_chat::Event::Close),
            Layer::FolderColour => {
                self.folder_colour = None;
                Task::none()
            }
            Layer::FavoriteDialog => {
                crate::favorite_dialog::update(self, crate::favorite_dialog::Event::Close)
            }
            Layer::MessageLog => crate::message_log::update(self, crate::message_log::Event::Close),
            Layer::Combos => {
                self.combos = false;
                Task::none()
            }
            Layer::FirstSteps => crate::first_steps::update(self, crate::first_steps::Event::Skip),
            Layer::Mfa => {
                let mut cx = crate::ctx::cx!(self);
                self.mfa.update(mfa::Event::Cancel, &mut cx)
            }
            Layer::SelectMenu => {
                let mut cx = crate::ctx::cx!(self);
                crate::bot_select::update(crate::bot_select::Event::Close, &mut cx)
            }
            Layer::Modal => {
                let mut cx = crate::ctx::cx!(self);
                self.modal.update(crate::bot_modal::Event::Close, &mut cx)
            }
            Layer::NewDm => self.switcher_event(crate::switcher::Event::CloseNewDm),
            // The picker over a poll or the status editor goes first.
            Layer::Poll | Layer::StatusEditor if self.win.picker.is_open() => {
                crate::picker::close_picker(self)
            }
            Layer::Poll => self.switcher_event(crate::switcher::Event::ClosePoll),
            Layer::StatusEditor => self.status_event(crate::status::Event::Cancel),
            Layer::AccountPopover => self.status_event(crate::status::Event::Close),
            Layer::HeaderPopover => {
                crate::header_popovers::popover_event(self, crate::header_popovers::Event::Close)
            }
            Layer::ProfileEditor => self.editor_escape(),
            Layer::Permissions => {
                let mut cx = crate::ctx::cx!(self);
                crate::permissions::update(crate::permissions::Event::Close, &mut cx)
            }
            // Its Add Role menu goes first.
            Layer::ModView if self.win.menu.is_some() => {
                self.win.menu = None;
                Task::none()
            }
            Layer::ModView => crate::mod_view::update(self, crate::mod_view::Event::Close),
            Layer::Badges => {
                let mut cx = crate::ctx::cx!(self);
                crate::badge_directory::update(crate::badge_directory::Event::Close, &mut cx)
            }
            Layer::ChatExport => {
                let mut cx = crate::ctx::cx!(self);
                crate::chat_export::update(crate::chat_export::Event::Close, &mut cx)
            }
            Layer::Report => {
                let mut cx = crate::ctx::cx!(self);
                crate::report::update(crate::report::Event::Close, &mut cx)
            }
            Layer::Shop => {
                let mut cx = crate::ctx::cx!(self);
                crate::shop::escape(&mut cx)
            }
            Layer::AppLauncher => {
                crate::app_launcher::update(self, crate::app_launcher::Event::Close)
            }
            Layer::AppPurchase => self.update(Message::AppPurchase(
                backcord_core::application::AppPurchaseInput::Close,
            )),
            Layer::Settings => self.settings_escape(),
            Layer::ServerSettings => self.server_settings_escape(),
            Layer::ChannelSettings => self.channel_settings_escape(),
            Layer::Forwarding => {
                let mut cx = crate::ctx::cx!(self);
                self.forward.update(crate::forward::Event::Close, &mut cx)
            }
            Layer::SwitchVoice => crate::call::update(self, crate::call::Event::Switch(false)),
            Layer::CameraPreview => crate::call::update(
                self,
                crate::call::Event::CameraPreview(crate::call::camera_preview::Event::Cancel),
            ),
            Layer::Reactions => {
                let mut cx = crate::ctx::cx!(self);
                self.reactions
                    .update(crate::reactions::Event::Close, &mut cx)
            }
            Layer::AddFriend => crate::friends::update(self, crate::friends::Event::CloseAdd),
            Layer::FriendGroup => crate::friends::update(self, crate::friends::Event::CloseGroup),
            Layer::SearchFilters => {
                crate::search_filters::update(self, crate::search_filters::FiltersEvent::Close)
            }
            Layer::Leaving => crate::dialogs::leave(self, false),
            Layer::TooLong => crate::composer::update(self, crate::composer::Event::TooLong(false)),
            Layer::Sendguard => crate::sendguard::update(self, crate::sendguard::Event::Back),
            Layer::Menu => {
                let back = crate::picker::gif_tags::keys_back(self);
                self.win.menu = None;
                back.unwrap_or_else(|| crate::composer::refocus(self))
            }
            Layer::CallPopup => crate::call::popups::soundboard::escape(self),
            Layer::ClipFull => {
                crate::playback::clip_event(self, crate::playback::Clip::Full(false))
            }
            Layer::FullCall => crate::call::update(self, crate::call::Event::Full(false)),
            Layer::Gallery => self.gallery_event(crate::gallery::Event::Close),
            Layer::MediaWall => crate::media_wall::update(self, crate::media_wall::Event::Close),
            Layer::Missed => crate::missed::update(self, crate::missed::Event::Close),
            Layer::Theatre => crate::call::update(self, crate::call::Event::Theatre(false)),
            Layer::Picker => {
                crate::picker::picker_event(self, picker::Event::Field(field::Event::Escape))
            }
            Layer::ServerCard => self.info_event(crate::info_cards::Event::CloseServer),
            Layer::ExpressionCard => self.info_event(crate::info_cards::Event::CloseExpression),
            Layer::TagCard => self.tag_card_event(crate::tag_card::Event::Close),
            Layer::Card => {
                self.profiles.revert_note();
                self.update(Message::Profile(crate::profile::Event::Close))
            }
            Layer::RoleCard => self.info_event(crate::info_cards::Event::CloseRole),
            Layer::Selection => {
                self.timeline.selection = None;
                Task::none()
            }
            Layer::TagsMenu => {
                self.forum_post.sort_menu = false;
                crate::forum::update(self, crate::forum::Event::TagsMenu(false))
            }
            // A web page beside the chat lies over the results.
            Layer::Search if crate::web_extras::beside(self) => {
                crate::web_extras::update(self, crate::web_extras::Event::CloseBeside)
            }
            Layer::Search if crate::reply_chain::beside(self) => {
                crate::reply_chain::update(self, crate::reply_chain::Event::Close)
            }
            Layer::Search => {
                let mut cx = crate::ctx::cx!(self);
                self.searching.update(crate::search::Event::Clear, &mut cx)
            }
            Layer::Editing => {
                self.client.dispatch(Action::CancelEdit);
                Task::batch([self.sync(), operation::focus(crate::composer::COMPOSER)])
            }
            Layer::Compose => {
                self.client.dispatch(Action::CancelCompose);
                self.sync()
            }
            Layer::AsideForm => crate::thread::update(self, crate::thread::Event::CloseForm),
            Layer::AsideReply => crate::thread::update(self, crate::thread::Event::CancelReply),
            // These take Escape in their own key handlers (`layer_key`).
            Layer::ConfirmDelete
            | Layer::AskMessage
            | Layer::Viewer
            | Layer::Switcher
            | Layer::LinkDialog
            | Layer::ServerDialog
            | Layer::PersonDialog => Task::none(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_layer_is_listed_once() {
        for (at, layer) in LAYERS.iter().enumerate() {
            assert!(!LAYERS[at + 1..].contains(layer), "{layer:?} twice");
        }
    }

    /// The account's popover and the profile card hold buttons Tab goes
    /// among; a menu's rows are the arrows'.
    #[test]
    fn tab_goes_among_the_buttons_of_the_account_popover_and_the_card() {
        assert!(Layer::AccountPopover.tabs_fields());
        assert!(Layer::Card.tabs_fields());
        for layer in [
            Layer::Inbox,
            Layer::HeaderPopover,
            Layer::CallPopup,
            Layer::RoleCard,
            Layer::Theatre,
            Layer::Viewer,
            Layer::ClipFull,
            Layer::TagsMenu,
        ] {
            assert!(layer.tabs_fields(), "{layer:?}");
        }
        assert!(!Layer::Menu.tabs_fields());
        assert!(!Layer::Picker.tabs_fields());
    }

    /// The keys go back to the control whose menu or dialog Escape closed, to
    /// the first one through a menu that opened a dialog, and to none once
    /// something else closed it.
    #[test]
    fn the_keys_go_back_to_what_opened_the_layer_escape_closed() {
        let (mut app, _folder) = crate::tests::preview();
        let came = |pressed, layer| Came {
            pressed,
            layer,
            under: None,
        };
        app.combos = true;
        app.opening.came.push(came(7, Layer::Combos));
        assert_eq!(app.keys_home(), None, "still open");
        app.combos = false;
        app.opening.escaped = true;
        assert_eq!(app.keys_home(), Some(7));
        assert_eq!(app.keys_home(), None, "once");

        // A menu whose row opened a dialog.
        app.opening.came.push(came(8, Layer::Menu));
        app.combos = true;
        assert_eq!(app.keys_home(), None);
        app.combos = false;
        app.opening.escaped = true;
        assert_eq!(app.keys_home(), Some(8));

        app.opening.came.push(came(9, Layer::Menu));
        assert_eq!(app.keys_home(), None, "chosen, nothing over the window");
        assert!(app.opening.came.is_empty());
    }

    /// What's drawn over a screen of settings has the keys and Escape before
    /// it, or they'd go to what's behind.
    #[test]
    fn what_is_drawn_over_a_settings_screen_takes_the_keys_first() {
        let view = include_str!("view.rs");
        let drawn = |layer: Layer| {
            let last = |end: char| view.rfind(&format!("Layer::{layer:?}{end}"));
            last(')').max(last(','))
        };
        let listed = |layer: Layer| LAYERS.iter().position(|each| *each == layer);
        let screens = [
            Layer::Settings,
            Layer::ServerSettings,
            Layer::ChannelSettings,
        ];
        let mut compared = 0;
        for under in screens {
            let at = drawn(under);
            assert!(at.is_some(), "{under:?} isn't drawn");
            for over in LAYERS {
                if screens.contains(&over) || !over.takes_keys() || drawn(over) <= at {
                    continue;
                }
                compared += 1;
                assert!(
                    listed(over) < listed(under),
                    "{over:?} is drawn over {under:?}, which takes its keys"
                );
            }
        }
        assert!(compared > 60, "only {compared} compared");
    }

    #[test]
    fn dialogs_over_other_windows_take_the_keys_first() {
        let listed = |layer: Layer| LAYERS.iter().position(|each| *each == layer);
        for over in [
            Layer::PersonDialog,
            Layer::Reactions,
            Layer::AddFriend,
            Layer::FriendGroup,
            Layer::Leaving,
            Layer::TooLong,
        ] {
            for under in [
                Layer::StatusEditor,
                Layer::ModView,
                Layer::ProfileEditor,
                Layer::HeaderPopover,
                Layer::SearchFilters,
            ] {
                assert!(listed(over) < listed(under), "{over:?} over {under:?}");
            }
        }
    }

    #[test]
    fn every_popup_has_its_own_bit_in_the_mask() {
        let popups = LAYERS
            .iter()
            .map(|layer| Popup::Layer(*layer))
            .chain([Popup::FullProfile]);
        let mut seen: Mask = 0;
        for popup in popups {
            let bit = popup.bit();
            assert!(bit < Mask::BITS, "{popup:?}'s bit {bit} is past the mask");
            let its = mask(bit);
            assert_eq!(its.count_ones(), 1, "{popup:?}");
            assert_eq!(seen & its, 0, "{popup:?} shares bit {bit}");
            seen |= its;
        }
        assert_eq!(seen.count_ones() as usize, LAYERS.len() + 1);
    }
}
