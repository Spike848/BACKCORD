//! Context menus (a message's, the composer's, a place's, someone's). While
//! one is open it has the keys: the window's focus goes to [`NOBODY`]. A
//! row may open a submenu beside it (mute times, notification levels,
//! roles, servers to invite to, apps, channels to move to), under the
//! pointer, on a click, or with Right; Left or Escape closes it. A row
//! whose submenu is a choice of how (a mute's times) does its own thing
//! when clicked itself.

use crate::widgets::scroll_view;
use backcord_core::application::{Action, ThreadFrom};
use iced::{
    Element, Length, Padding, Point, Task,
    advanced::layout,
    keyboard::key,
    widget::{Space, column, container, mouse_area, opaque, operation, row},
};

use crate::{
    app::{App, Message, NOBODY},
    controls::{Item, Light, menu_panel},
    ctx::Ctx,
    field::MenuEdit,
    picker::{Tab, Target},
    pictures::Icon,
    style::blend,
    widgets::{Anchor, Hooks, Place, Stateless, Wrap, ghost, motion, press::ByKeys as _},
};

/// How far a menu stays in from the window's edges.
const MENU_MARGIN: f32 = 8.0;

/// A message's menu's width; the composer's is wider.
pub const WIDTH: f32 = 224.0;
pub const FIELD_WIDTH: f32 = 255.0;
/// How many of the reactions this device uses most a message's menu
/// offers over its rows (the core fills them with Discord's until it has
/// reacted); the first three are on its hover bar.
pub const QUICK: usize = 4;

/// An open context menu.
pub struct Menu {
    pub at: Point,
    pub rows: Vec<MenuRow>,
    /// The row lit by the pointer or the arrow keys.
    pub lit: Option<usize>,
    /// The message's item, for a message's menu.
    pub item: Option<String>,
    /// A message's menu in the timeline, opened before its room's apps'
    /// commands came: its Apps row goes in once they have.
    pub apps_due: bool,
    /// The quick reactions above the rows, the most used first, taken as
    /// it opens; none for a menu without them.
    pub reactions: Vec<String>,
    /// The place whose menu it is (`place_menus.rs`), and whether it's a
    /// server's header menu.
    pub place: Option<String>,
    pub header: bool,
    /// Where Discord's client says someone's menu was opened from.
    pub location: &'static str,
    /// How its point is read, and its width.
    pub anchor: Anchor,
    pub width: f32,
    /// Someone in a call, by its room and their id: their voice menu, with
    /// their volumes over its rows while they're someone else.
    pub voice: Option<(String, String)>,
    pub volumes: Option<crate::call::Volumes>,
    /// The row whose submenu shows, and the submenu's row the keys light.
    pub sub: Option<usize>,
    pub sub_lit: Option<usize>,
    /// The quick reaction or the slider the keys are on in place of a row,
    /// by its place among them as they're drawn ([`controls`]).
    pub part: Option<usize>,
    /// How far down its rows are scrolled, when it's taller than the
    /// window: a submenu opens beside its row where it shows.
    pub scrolled: f32,
    /// How far down the open submenu is.
    pub sub_scrolled: f32,
    /// How tall someone's volumes over its rows were laid out.
    pub volumes_tall: std::cell::Cell<f32>,
    /// The keys scrolled it just now, which moved a row under a still
    /// pointer: that row coming under it doesn't take the light.
    pub key_scrolled: bool,
    /// How wide its rows need it, and each row's submenu, measured once
    /// as it first shows: the words don't change while it's open, and its
    /// folded rows count, so it keeps its width as they unfold.
    pub fits: std::cell::OnceCell<Vec<f32>>,
    /// The kind of menu it is, when its rows fold into sections
    /// (`menu_folds.rs`): `server`, `place`, `person`, `voice`,
    /// `message`, `media`.
    pub folds: Option<&'static str>,
}

impl Menu {
    /// A menu of `rows` opening at the pointer at `at`.
    pub fn new(at: Point, rows: Vec<MenuRow>) -> Self {
        crate::server_plugins::menu_opened();
        Self {
            at,
            rows,
            lit: None,
            item: None,
            apps_due: false,
            reactions: Vec::new(),
            place: None,
            header: false,
            location: crate::person_menu::CONTEXT_MENU,
            anchor: Anchor::Pointer,
            width: WIDTH,
            voice: None,
            volumes: None,
            sub: None,
            sub_lit: None,
            part: None,
            scrolled: 0.0,
            sub_scrolled: 0.0,
            volumes_tall: std::cell::Cell::new(0.0),
            key_scrolled: false,
            fits: Default::default(),
            folds: None,
        }
    }

    /// The menu with its rows folded into sections, as a menu of `kind`;
    /// [`crate::menu_folds::refold`] folds them once it's open.
    pub fn folding(mut self, kind: &'static str) -> Self {
        self.folds = Some(kind);
        self
    }

    /// Whether its rows leave room for an icon or tick: a message's always,
    /// others when a row has one.
    fn slot(&self) -> bool {
        self.place.is_none() || ticks(&self.rows) || self.rows.iter().any(|row| row.icon.is_some())
    }

    /// How wide the menu (`None`) or row `sub`'s submenu shows.
    fn fit(&self, sub: Option<usize>) -> f32 {
        let fits = self.fits.get_or_init(|| {
            let folded = self
                .rows
                .iter()
                .flat_map(|row| row.folded.iter().map(|inner| (inner, INDENT)));
            let whole = fit(&self.rows, self.slot()).max(width_of(folded, self.slot()));
            std::iter::once(whole)
                .chain(self.rows.iter().map(|row| {
                    if row.submenu.is_empty() {
                        0.0
                    } else {
                        fit(&row.submenu, ticks(&row.submenu))
                    }
                }))
                .collect()
        });
        match sub {
            None => fits[0].max(self.width),
            Some(sub) => fits.get(sub + 1).copied().unwrap_or(0.0).max(SUB_WIDTH),
        }
    }

    pub fn anchor(mut self, anchor: Anchor) -> Self {
        self.anchor = anchor;
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// What a chosen row acts in: the menu without its rows.
    fn context(&self) -> Context {
        Context {
            at: self.at,
            item: self.item.clone(),
            place: self.place.clone(),
            location: self.location,
            voice: self.voice.clone(),
        }
    }
}

/// What a menu's chosen row acts in.
pub struct Context {
    pub at: Point,
    pub item: Option<String>,
    pub place: Option<String>,
    pub location: &'static str,
    pub voice: Option<(String, String)>,
}

/// A server's Privacy Settings, as Discord's: its members' DMs, whether
/// it sees the activity, and whether its members can join it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ServerPrivacy {
    Dms,
    Activity,
    Joining,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MenuAct {
    /// A camera's or stream's Upscale, by its video's key.
    Upscale,
    /// A camera's or stream's AI Upscale, by its video's key.
    AiUpscale,
    /// A camera's or stream's AI Smoothness, by its video's key.
    Smooth,
    /// A camera or stream popped out into a window of its own, by its
    /// video's key.
    PopOut,
    /// A panel out in a window of its own, or back beside the chat
    /// (`panel_windows.rs`).
    PanelWindow(crate::panel_windows::Panel, bool),
    /// Someone's verification in the call's end-to-end encryption: the
    /// call's details open on Privacy, where their code is.
    VerifyEncryption,
    /// One of the call grid's choices, ticked or not, by its row's key
    /// (`call::popups::person::grid_choice`).
    Grid,
    AddReaction,
    ViewReactions,
    Edit,
    Reply,
    /// Repeat Message, in Plugins: the text sent again; `true` as a reply.
    Repeat(bool),
    Forward,
    /// The messages a text selection runs through, forwarded together.
    ForwardSelection,
    CopyText,
    CopySelection,
    /// Copy Emoji & Stickers: the message's custom emoji and stickers added
    /// to a server of one's own.
    CopyExpressions,
    /// Translate, or Revert Translation (`translate.rs`).
    Translate,
    EndPoll,
    /// An announcement channel's message, published to its followers.
    Publish,
    /// Pin, or unpin.
    Pin,
    MarkUnread,
    /// Bookmark Message, or Remove Bookmark.
    Bookmark,
    /// Remind Me and Edit Reminder, their times (`reminders.rs`) by the
    /// row's `key`, and Remove Reminder.
    Remind,
    /// Pin for Me's row, its list of pins and a bookmark's folders, by the
    /// row's `key` (`bookmark_shelf.rs`).
    BookmarkShelf,
    /// Someone's files and links on the media wall, by the row's `key`
    /// (`person_wall::choose`).
    PersonWall,
    /// Message Tasks' row, by its `key` (`inbox_to_do.rs`).
    ToDo,
    CopyLink,
    CopyId,
    Delete,
    /// Report Message: Discord's report dialog for the message.
    ReportMessage,
    /// Delete without asking, as Shift and the hover bar's Delete do.
    DeleteNow,
    /// Message Logger: a deleted message kept in the chat goes from it.
    Forget,
    /// Message Logger: every deleted message the chat kept goes from it.
    ForgetDeleted,
    /// A moderator's Remove Reactions (a submenu of the message's
    /// reactions, each by its key) and Remove All Reactions, each asked
    /// first.
    RemoveReactions,
    RemoveAllReactions,
    Field(crate::composer::Writing, MenuEdit),
    /// A field's spellcheck rows (`spelling.rs`).
    Spelling(crate::spelling::Act),
    /// The composer's + menu; its "Upload your message as a file".
    Upload,
    UploadText,
    /// The composer's +: a sound file sent as a voice message.
    VoiceFile,
    /// Anon.li Drop's upload, from the composer's +.
    AnonLi,
    /// External Upload: a file to Catbox or Litterbox.
    FileHost,
    /// Create Thread, from the composer's + or a message; View Thread.
    NewThread,
    ViewThread,
    NewPoll,
    /// Invite to Listen Along, from the composer's +.
    InviteListenAlong,
    /// Use Apps, from the composer's +: the App Launcher.
    UseApps,
    /// The command a message answers: its name and what it was used with,
    /// only said; and Use Command, which writes it in the composer.
    UsedCommand,
    UseCommand,
    Place(backcord_core::application::MenuChoice),
    /// A row of someone's menu (`person_menu.rs`).
    Person(backcord_core::application::MenuChoice),
    /// Voice Chat Utilities: everyone in the voice channel in the row's
    /// `key` (`mod_tools.rs`).
    VoiceAll(crate::mod_tools::VoiceAll),
    /// Pick everyone here: those in the voice channel in the row's `key`
    /// (`picks.rs`).
    PickHere,
    /// Move People, about the voice channel in the row's `key`
    /// (`crowd.rs`).
    MoveCrowd,
    /// Punishment Commands: the command in the row's `key`, written in the
    /// composer.
    BotCommand,
    /// A row of the menu of several picked together (`picks.rs`), and a
    /// voice channel to move them all to, in its `key`.
    Picked(backcord_core::application::MenuChoice),
    MovePicked,
    /// A row of the menu of messages picked together (`timeline::picks`).
    PickedMessages(crate::timeline::picks::MessagePick),
    /// A row of the menu of DMs picked together (`sidebar::folders`).
    DmPicked(backcord_core::application::MenuChoice),
    /// A row of the menu of servers picked together (`rail`).
    RailPicked(backcord_core::application::MenuChoice),
    /// A change to the place's notifications: a mute for a time, a level,
    /// a server's switch.
    Notify(backcord_core::chat::NotificationChange),
    /// A DM muted for a time, its own or the person's.
    MuteDm(backcord_core::chat::Muting),
    /// Every channel of a community server shown, or only those followed.
    ShowAll,
    /// One of a server's Privacy Settings, a box to tick.
    ServerPrivacy(ServerPrivacy),
    /// The rows that carry what they're about in their `key`: a role
    /// given or taken, a server to invite to, an app's command, a voice
    /// channel to move to.
    Role,
    InviteTo,
    /// A group DM to add someone to.
    AddTo,
    App,
    MoveTo,
    /// A message's picture or video, by its place in the row's `key`:
    /// copied, saved, its address copied or opened.
    CopyImage,
    SaveMedia,
    /// Fast PFP: the picture as this account's avatar, or its banner.
    SetAsAvatar,
    SetAsBanner,
    CopyMediaLink,
    OpenMediaLink,
    /// A picture uncovered with a click, covered again.
    CoverMedia,
    /// Reverse Image Search: the picture searched with the engine at this
    /// place of `image_viewer::IMAGE_SEARCHES`.
    SearchImage(u8),
    /// Image Colour Picker: the viewer opens on the picture, picking.
    SmallToolsPickColour,
    /// Image Text (OCR): the picture's text is read and copied.
    OutsideServicesReadText,
    /// Server Archive: the message forwarded to the archive (`server_archive.rs`).
    ServerArchive,
    /// Image Compare: this picture is the first, or is compared with it.
    ImageComparePick,
    ImageCompareWith,
    /// Image Markup: the picture is drawn on, for a reply to its message
    /// (`image_markup.rs`).
    DrawAndReply,
    /// GIF Collections: a GIF's collection, ticked, or a new one for it, by
    /// the row's `key` (`picker/gif_tags.rs`).
    GifTag,
    /// Show Changes, or a message picked to compare or compared.
    MessageWords(crate::message_changes::Act),
    /// Show Reply Chain (`reply_chain.rs`).
    ReplyChain,
    /// Save All Attachments: every file of the message, in a folder.
    SaveAllAttachments,
    /// Quote as Image: a picture of the message, staged to send.
    QuoteImage,
    /// Quick Mention: the message's author mentioned in the composer.
    Mention,
    /// Export Message: the message saved to a file in Downloads.
    ExportMessage,
    /// Silent Edit, in Plugins.
    SilentEdit,
    /// Find Reply: the first loaded reply to the message jumped to.
    FindReply,
    /// Hide Messages: the message hidden here until BACKCORD closes.
    HideMessage,
    /// Last Active: the newest loaded message of its author jumped to.
    LastActive,
    /// Hide Media: the message's media folded away, or shown again.
    HideMedia,
    /// Sticker Blocker: the message's stickers hidden from now on.
    BlockSticker,
    /// Link Check: where the message's links go.
    CheckLinks,
    /// Metadata Scanner's (`look_plugins.rs`).
    ScanMetadata,
    /// View Raw, Decode Base64 or Unit Converter (`text_tools.rs`).
    TextTool(crate::text_tools::Tool),
    /// Search Selection: the words selected searched on the engine chosen
    /// (0), Wikipedia (1) or Wiktionary (2).
    SearchWeb(u8),
    /// A link in the message's text, its address in the row's `key`:
    /// copied or opened.
    CopyTextLink,
    OpenTextLink,
    /// Page Preview: the link's page, beside the chat (`web_extras.rs`).
    PreviewPage,
    /// Video Download: the link in the row's `key` saved by yt-dlp.
    DownloadVideo,
    /// Words on a profile, selected or its whole bio, in the row's `key`:
    /// copied.
    CopyWords,
    /// An activity's more menu on a profile's card: the full profile's
    /// Activity tab, and one's own game's privacy.
    AllActivity,
    ActivityPrivacy,
    /// An order of the search's Sort menu, by its row's `key`.
    SearchSort,
    /// A row of the friends list's Customize Friends List menu, by its
    /// `key` (`friends::choose`).
    FriendsList,
    /// A watched stream's menu: stop watching it (the row's key is the
    /// streamer), and mute its sound (the key is whose volume it is).
    StopWatchingStream,
    MuteStream,
    /// A watched stream frozen on its picture, or live again, and that picture
    /// saved, by its streamer.
    FreezeStream,
    StillOfStream,
    /// The streams watched side by side, ticked or not.
    SideBySide,
    /// View Icons' picture: saved where the system's dialog says.
    SaveIcon,
    /// A section's header (`menu_folds.rs`): its rows unfold under it, or
    /// fold away.
    Fold,
    /// A channel tab's menu (`tabs.rs`), the tab's place in the row's
    /// `key`: Pin Tab or Unpin Tab, and Close Tab.
    TogglePinTab,
    CloseTab,
    /// A row of Questify's menus, the Quests button's and a quest card's,
    /// by its `key` (`questify::menu_act`).
    Quest,
    /// A row of the message and server plug-ins', by its `key`
    /// (`server_plugins::menu_act`).
    ServerPlugin,
    /// A row of the "text_extras" plug-ins', by its `key` (`writing_extras::menu_act`).
    TextExtras,
    /// A row of the plug-ins of `compose_extras.rs`, by its `key` (`compose_extras::menu_act`).
    ComposeExtras,
    /// A row of the "reply_extras" plug-ins', by its `key` (`reply_extras::menu_act`).
    ReplyExtras,
    /// A row of the "automation_extras" plugins', by its `key` (`automation_extras::menu_act`).
    AutomationExtras,
    /// Colour Labels' row and its colours, by the row's `key`
    /// (`colour_labels::chosen`).
    ViewExtrasLabel,
    /// Place Sounds' row and what it offers, by the row's `key`
    /// (`sound_extras::menu_act`).
    SoundExtrasSound,
    /// Bundle Alerts' box in a server's menu, by the server's id
    /// (`alert_extras::menu_act`).
    BundleAlerts,
    /// A row of the "channel_extras" plug-ins', by its `key` (`channel_extras::menu_act`).
    ChannelExtras,
    /// Notes', Workspaces' and Server Hours' rows, by the row's `key`
    /// (`place_tools::menu_act`).
    PlaceTools,
    /// Mute Topics' rows in a message's and a chat's menu, by the row's
    /// `key` (`mute_topics::menu_act`).
    MuteTopics,
    /// A theme of a server's "Theme here", by the row's `key`
    /// (`server_themes::menu_act`).
    ServerTheme,
    /// A row of a server's "Wallpaper here", by its `key`
    /// (`server_wallpapers::menu_act`).
    ServerWallpaper,
    /// Solo media's and Solo testo's rows, by their `key`
    /// (`auto_purge::menu_act`).
    AutoPurge,
    /// Summon Henchmen's "react with all" and "take the reactions back",
    /// on the menu's message.
    HenchReact,
    HenchUnreact,
    /// LarpCord's rows in a person's menu, by the row's `key`
    /// (`larpcord::menu_act`).
    LarpCord,
    /// Add to Presence Lab in a person's menu, by the row's `key`, their
    /// user id (`backy::lab_menu_act`).
    PresenceLab,
    /// Stalking's Stalk or Unstalk in a person's menu, by the row's
    /// `key`, their user id (`backy::stalk_menu_act`).
    Stalk,
    /// Follow Me or Anchor in a person's menu, by the row's `key`
    /// (`vc_tools::menu_act`).
    VcTools,
}

#[derive(Clone)]
pub struct MenuRow {
    pub act: MenuAct,
    pub label: std::borrow::Cow<'static, str>,
    /// Its icon; a row without one keeps its room where another row of
    /// the menu has one.
    pub icon: Option<Icon>,
    pub danger: bool,
    /// A line above it.
    pub separated: bool,
    /// Shown greyed, not to be chosen.
    pub disabled: bool,
    /// A second line under it, and its tick or checkbox.
    pub subtitle: Option<std::borrow::Cow<'static, str>>,
    pub check: crate::controls::Check,
    /// What the row is about, for the acts that need it (a role's or a
    /// server's id, a command, a channel).
    pub key: String,
    /// The submenu it opens beside it; empty for none.
    pub submenu: Vec<MenuRow>,
    /// The address of a picture in its icon's place, as a role's.
    pub picture: Option<String>,
    /// What a click on the row itself does instead of opening its submenu,
    /// as a mute row mutes until it's turned back on.
    pub click: Option<MenuAct>,
    /// A section's header: its rows while folded, and how many of the rows
    /// after it are its own while unfolded.
    pub folded: Vec<MenuRow>,
    pub unfolded: usize,
    /// It's in an unfolded section, indented under its header.
    pub inside: bool,
}

impl MenuRow {
    /// A row with its icon.
    pub fn new(act: MenuAct, label: &'static str, icon: Icon) -> Self {
        Self {
            icon: Some(icon),
            ..Self::plain(act, label)
        }
    }

    /// A row without an icon.
    pub fn plain(act: MenuAct, label: impl Into<std::borrow::Cow<'static, str>>) -> Self {
        Self {
            act,
            label: label.into(),
            icon: None,
            danger: false,
            separated: false,
            disabled: false,
            subtitle: None,
            check: crate::controls::Check::None,
            key: String::new(),
            submenu: Vec::new(),
            click: None,
            picture: None,
            folded: Vec::new(),
            unfolded: 0,
            inside: false,
        }
    }

    /// The row with `key`.
    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = key.into();
        self
    }
}

/// A submenu's width, the composer's menu's.
pub const SUB_WIDTH: f32 = FIELD_WIDTH;
/// Between a menu and its submenu.
const SUB_GAP: f32 = 4.0;
/// A menu's padding, which lifts a submenu so its first row is level with
/// the row that opened it.
const PAD: f32 = 9.0;
/// The menu's rows and its submenu's, as they scroll.
const ROWS: &str = "menu-rows";
const SUB_ROWS: &str = "submenu-rows";
/// The quick reactions' height over the rows, and the gap under someone's
/// volumes.
const REACTIONS: f32 = 48.0;
const VOLUMES_GAP: f32 = 8.0;

/// Its child, noting how tall it's laid out.
struct Tall<'a>(&'a std::cell::Cell<f32>);

impl Hooks<Message> for Tall<'_> {
    type State = Stateless;

    fn layout(
        &mut self,
        limits: &layout::Limits,
        child: &mut dyn FnMut(&layout::Limits) -> layout::Node,
    ) -> layout::Node {
        let node = child(limits);
        self.0.set(node.size().height);
        node
    }
}

/// What's done in the open menu, its submenu and a message's hover bar.
#[derive(Clone, Debug)]
pub enum Event {
    /// The menu's row under the pointer or the keys, by its place.
    Light(usize),
    Choose(usize),
    /// A menu taller than the window was scrolled this far down.
    Scrolled(f32),
    /// As was the open submenu.
    SubScrolled(f32),
    /// The open submenu's row under the pointer, or chosen.
    SubLight(usize),
    SubChoose(usize),
    /// Context Menu Select Fix: the right button let go over a row, by its
    /// place, in the submenu or not.
    RightUp(usize, bool),
    Close,
    /// A button of a message's hover bar: what it does, to which message,
    /// and where what it opens goes.
    Act(MenuAct, String, Point),
    /// One of the menu's quick reactions.
    React(String, String),
    /// A super reaction's chip pressed, by message and emoji.
    SuperReact(String, String),
}

/// What each of the menu's events does.
pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Light(index) => menu_light(app, index),
        Event::SubLight(index) => {
            if let Some(menu) = &mut app.win.menu
                && !std::mem::take(&mut menu.key_scrolled)
            {
                menu.sub_lit = Some(index);
            }
            Task::none()
        }
        Event::SubChoose(index) => choose_sub(app, index),
        Event::RightUp(index, sub) => {
            if !crate::server_plugins::right_release_chooses(&app.layout.prefs) {
                return Task::none();
            }
            if sub {
                choose_sub(app, index)
            } else {
                choose(app, index)
            }
        }
        Event::Choose(index) => {
            // Shift and a click on Delete message deletes without asking,
            // as the hover bar's Delete under Shift does.
            if app.modifiers.shift()
                && let Some(menu) = &mut app.win.menu
                && let Some(row) = menu.rows.get_mut(index)
                && matches!(row.act, MenuAct::Delete)
            {
                row.act = MenuAct::DeleteNow;
            }
            choose(app, index)
        }
        Event::Scrolled(down) => {
            if let Some(menu) = &mut app.win.menu {
                menu.scrolled = down;
                menu.key_scrolled = false;
            }
            Task::none()
        }
        Event::SubScrolled(down) => {
            if let Some(menu) = &mut app.win.menu {
                menu.sub_scrolled = down;
                menu.key_scrolled = false;
            }
            Task::none()
        }
        Event::Act(act, item, at) => self::act(app, act, item, at, None),
        Event::Close => {
            let back = crate::picker::gif_tags::keys_back(app);
            app.win.menu = None;
            back.unwrap_or_else(|| crate::composer::refocus(app))
        }
        Event::React(item, key) => {
            app.win.menu = None;
            app.client.dispatch(Action::React { item, key });
            Task::batch([app.sync(), crate::composer::refocus(app)])
        }
        Event::SuperReact(item, key) => {
            app.client.dispatch(Action::SuperReact { item, key });
            app.sync()
        }
    }
}

/// Summon Henchmen's rows in a message's menu, while the plug-in is on: its
/// henchmen react with all the message's reactions, or take them back. A
/// Discord message with reactions, and saved accounts besides this one,
/// or none listed yet: those are listed as it's chosen.
pub(crate) fn hench_rows(app: &App, message: &backcord_core::chat::ChatMessage) -> Vec<MenuRow> {
    let state = app.client.state();
    let me = state.discord_user.as_deref().unwrap_or_default();
    let others = state.saved_accounts.is_empty()
        || state.saved_accounts.iter().any(|account| account.id != me);
    let discord = state.room_of(&message.item).is_some_and(|room| {
        backcord_core::network::Network::of(room) == backcord_core::network::Network::Discord
    });
    if !app.layout.prefs.summon_henchmen.unwrap_or(false)
        || state.preview
        || !discord
        || !others
        || message.reactions.is_empty()
        || message.notice.is_some()
    {
        return Vec::new();
    }
    vec![
        MenuRow {
            separated: true,
            ..MenuRow::new(
                MenuAct::HenchReact,
                backcord_iced_kit::i18n::tr("Henchmen: react with all"),
                Icon::SmilePlus,
            )
        },
        MenuRow::new(
            MenuAct::HenchUnreact,
            backcord_iced_kit::i18n::tr("Henchmen: take the reactions back"),
            Icon::Trash,
        ),
    ]
}

/// Whether this account may add a reaction nobody added yet in row
/// `index`'s timeline, which Add reaction and the quick reactions need.
pub fn adds_reactions(app: &App, index: usize) -> bool {
    crate::message::reacts(app.ctx(), index) == backcord_core::chat::Reacts::Any
}

/// A right click on a message: what one may do with it.
/// The messages a text selection runs through that can be forwarded, in
/// order: none unless it runs through more than one.
fn selection_forwards(app: &App) -> Vec<String> {
    let lanes = crate::timeline::lanes(app);
    lanes
        .selected_items()
        .into_iter()
        .filter(|item| {
            app.client
                .state()
                .message(item)
                .is_some_and(|message| message.can_forward && !message.deleted)
        })
        .collect()
}

pub fn open_menu(app: &mut App, index: usize, at: Point) -> Task<Message> {
    let Some(message) = crate::timeline::row_message(app, index).cloned() else {
        return Task::none();
    };
    if message.deleted {
        // Message Logger keeps it: its words, and taking it out of the chat.
        let mut rows = Vec::new();
        if !message.body.is_empty() {
            rows.push(MenuRow::new(
                MenuAct::CopyText,
                backcord_iced_kit::i18n::tr("Copy text"),
                Icon::Copy,
            ));
        }
        rows.extend(crate::message_changes::message_rows(app, &message));
        rows.push(MenuRow {
            danger: true,
            ..MenuRow::new(
                MenuAct::Forget,
                backcord_iced_kit::i18n::tr("Remove from chat"),
                Icon::Trash,
            )
        });
        rows.push(MenuRow {
            danger: true,
            ..MenuRow::new(
                MenuAct::ForgetDeleted,
                backcord_iced_kit::i18n::tr("Remove deleted messages"),
                Icon::Trash,
            )
        });
        app.win.menu = Some(Menu {
            item: Some(message.item.clone()),
            ..Menu::new(at, rows)
        });
        return operation::focus(NOBODY);
    }
    let row = MenuRow::new;
    let mut rows = Vec::new();
    let state = app.client.state();
    // In the thread beside, its own composer says.
    let writes = if index >= crate::timeline::ASIDE {
        crate::thread::aside_writes(app.ctx())
    } else {
        crate::composer::composer_look(app.ctx()).enabled
    };
    let sent = message.delivery == backcord_core::chat::Delivery::default();
    let reacts = message.can_react && adds_reactions(app, index);
    if reacts {
        rows.push(row(
            MenuAct::AddReaction,
            backcord_iced_kit::i18n::tr("Add reaction"),
            Icon::SmilePlus,
        ));
    }
    if !message.reactions.is_empty() {
        rows.push(row(
            MenuAct::ViewReactions,
            backcord_iced_kit::i18n::tr("View Reactions"),
            Icon::Smile,
        ));
    }
    if message.can_edit && writes {
        rows.push(row(
            MenuAct::Edit,
            backcord_iced_kit::i18n::tr("Edit message"),
            Icon::Pencil,
        ));
        // Silent Edit, in Plugins: for one without files.
        if app.layout.prefs.silent_edit.unwrap_or(false) && message.attachments.is_empty() {
            rows.push(row(
                MenuAct::SilentEdit,
                backcord_iced_kit::i18n::tr("Silent Edit"),
                Icon::Pencil,
            ));
        }
    }
    if message.can_reply && writes {
        rows.push(row(
            MenuAct::Reply,
            backcord_iced_kit::i18n::tr("Reply"),
            Icon::Reply,
        ));
    }
    // Repeat Message, in Plugins.
    if writes && !message.body.trim().is_empty() && app.layout.prefs.repeat_message.unwrap_or(false)
    {
        rows.push(row(
            MenuAct::Repeat(false),
            backcord_iced_kit::i18n::tr("Repeat Message"),
            Icon::Forward,
        ));
        if message.can_reply {
            rows.push(row(
                MenuAct::Repeat(true),
                backcord_iced_kit::i18n::tr("Repeat as Reply"),
                Icon::Reply,
            ));
        }
    }
    if message.can_forward && crate::forward::allowed(app.client.state()) {
        rows.push(row(
            MenuAct::Forward,
            backcord_iced_kit::i18n::tr("Forward"),
            Icon::Forward,
        ));
    }
    rows.extend(crate::server_archive::row(app, &message.item));
    let selected = selection_forwards(app);
    if selected.len() >= 2 && crate::forward::allowed(app.client.state()) {
        rows.push(MenuRow {
            icon: Some(Icon::Forward),
            ..MenuRow::plain(
                MenuAct::ForwardSelection,
                backcord_iced_kit::i18n::t(format!("Forward selection ({})", selected.len())),
            )
        });
    }
    // A message someone wrote starts a thread, or leads to its own.
    if index < crate::timeline::ASIDE
        && app.client.app.can_start_threads()
        && message.can_reply
        && sent
        && message.thread.is_none()
    {
        rows.push(row(
            MenuAct::NewThread,
            backcord_iced_kit::i18n::tr("Create Thread"),
            Icon::Thread,
        ));
    }
    if message.can_reply && message.thread.is_some() {
        rows.push(row(
            MenuAct::ViewThread,
            backcord_iced_kit::i18n::tr("View Thread"),
            Icon::Thread,
        ));
    }
    if !message.body.is_empty() {
        rows.push(row(
            MenuAct::CopyText,
            backcord_iced_kit::i18n::tr("Copy text"),
            Icon::Copy,
        ));
    }
    if !backcord_core::application::steal::copyable_is_empty(&message) {
        rows.push(row(
            MenuAct::CopyExpressions,
            backcord_iced_kit::i18n::tr("Copy Emoji & Stickers"),
            Icon::Sticker,
        ));
    }
    // With a translation service chosen in Settings' Language.
    if !message.body.trim().is_empty() && crate::translate::service(&app.layout.prefs).is_some() {
        let translated = app
            .timeline
            .translations
            .get(&message.item, &message.body)
            .is_some();
        rows.push(row(
            MenuAct::Translate,
            if translated {
                backcord_iced_kit::i18n::tr("Revert Translation")
            } else {
                backcord_iced_kit::i18n::tr("Translate")
            },
            Icon::Globe,
        ));
    }
    if crate::timeline::selection::copied_selection(app).is_some() {
        rows.push(row(
            MenuAct::CopySelection,
            backcord_iced_kit::i18n::tr("Copy selection"),
            Icon::TextSelect,
        ));
        // Search Selection: the words on the web.
        if backcord_core::tweaks::Tweak::SearchSelection.on() {
            for (place, label, icon) in [
                (0, "Search the Web", Icon::Search),
                (1, "Look up on Wikipedia", Icon::Globe),
                (2, "Define", Icon::StickyNote),
            ] {
                rows.push(row(
                    MenuAct::SearchWeb(place),
                    backcord_iced_kit::i18n::tr(label),
                    icon,
                ));
            }
        }
    }
    if message.poll.as_ref().is_some_and(|poll| poll.can_end) {
        rows.push(row(
            MenuAct::EndPoll,
            backcord_iced_kit::i18n::tr("End Poll Now"),
            Icon::CircleStop,
        ));
    }
    if message.can_publish && sent {
        rows.push(row(
            MenuAct::Publish,
            backcord_iced_kit::i18n::tr("Publish"),
            Icon::Announcement,
        ));
    }
    if message.can_pin && sent {
        rows.push(if message.pinned {
            row(
                MenuAct::Pin,
                backcord_iced_kit::i18n::tr("Unpin message"),
                Icon::PinOff,
            )
        } else {
            row(
                MenuAct::Pin,
                backcord_iced_kit::i18n::tr("Pin message"),
                Icon::Pin,
            )
        });
    }
    // The apps' message commands, beside it as Discord's are; not in
    // the thread beside, whose room the index isn't for, nor on an answer
    // only this account sees or one still to come.
    let takes_apps = index < crate::timeline::ASIDE
        && sent
        && message.flags & (crate::message::EPHEMERAL | crate::message::LOADING) == 0;
    let apps = takes_apps.then(|| apps_row(app)).flatten();
    let apps_due = takes_apps && apps.is_none();
    rows.extend(apps);
    // After Apps, as in Discord's menu.
    if app.client.app.marks_unread(&message.item) {
        rows.push(row(
            MenuAct::MarkUnread,
            backcord_iced_kit::i18n::tr("Mark Unread"),
            Icon::MessageCircle,
        ));
    }
    // After Mark Unread, as Discord's Bookmark Message is.
    if state.bookmarks_message(&message.item) {
        rows.push(if state.bookmarked(&message.item) {
            row(
                MenuAct::Bookmark,
                backcord_iced_kit::i18n::tr("Remove Bookmark"),
                Icon::BookmarkFilled,
            )
        } else {
            row(
                MenuAct::Bookmark,
                if backcord_core::security::private_bookmarks() {
                    backcord_iced_kit::i18n::tr("Bookmark Privately")
                } else {
                    backcord_iced_kit::i18n::tr("Bookmark Message")
                },
                Icon::Bookmark,
            )
        });
        // Then Remind Me, as in Discord's menu.
        rows.extend(crate::reminders::message_rows(
            state.reminder(&message.item).is_some(),
        ));
    }
    if backcord_core::extras::pin_for_me() && state.pins_message_for_me(&message.item) {
        rows.push(crate::bookmark_shelf::message_row(
            state.bookmarks.shelf.pinned(&message.item),
        ));
    }
    if crate::settings::inbox_to_do_page::is_on(
        &app.layout.prefs,
        crate::settings::inbox_to_do_page::InboxToDo::Tasks,
    ) && state.bookmarks_message(&message.item)
    {
        rows.push(crate::inbox_to_do::message_row(
            state.bookmarks.to_do.has_task(&message.item),
        ));
    }
    let link = state.message_link(&message.item);
    if link.is_some() {
        rows.push(row(
            MenuAct::CopyLink,
            backcord_iced_kit::i18n::tr("Copy Message Link"),
            Icon::Chain,
        ));
    }
    // A moderator's, before Delete Message, as in Discord's menu.
    let moderates = app.client.app.removes_reactions(&message.item);
    if moderates {
        let reactions = message
            .reactions
            .iter()
            .map(|reaction| {
                let custom = message
                    .emoji
                    .iter()
                    .find(|emoji| emoji.text == reaction.key);
                MenuRow {
                    picture: custom.map(|emoji| emoji.picture.clone()),
                    ..MenuRow::plain(MenuAct::RemoveReactions, reaction.key.clone())
                        .key(reaction.key.clone())
                }
            })
            .collect();
        rows.push(MenuRow {
            danger: true,
            separated: true,
            submenu: reactions,
            ..row(
                MenuAct::RemoveReactions,
                backcord_iced_kit::i18n::tr("Remove Reactions"),
                Icon::Smile,
            )
        });
        rows.push(MenuRow {
            danger: true,
            ..row(
                MenuAct::RemoveAllReactions,
                backcord_iced_kit::i18n::tr("Remove All Reactions"),
                Icon::Trash,
            )
        });
    }
    // Where this account can't write too, as in a channel it moderates.
    if message.can_delete {
        rows.push(MenuRow {
            danger: true,
            separated: !moderates,
            ..row(
                MenuAct::Delete,
                backcord_iced_kit::i18n::tr("Delete message"),
                Icon::Trash,
            )
        });
    }
    // After Delete Message, as in Discord's menu.
    if state.may_report_message(&message.item) {
        rows.push(MenuRow {
            danger: true,
            separated: !moderates && !message.can_delete,
            ..row(
                MenuAct::ReportMessage,
                backcord_iced_kit::i18n::tr("Report Message"),
                Icon::Flag,
            )
        });
    }
    if backcord_core::extras::save_all_attachments()
        && !state.preview
        && message.attachments.len() > 1
    {
        rows.push(row(
            MenuAct::SaveAllAttachments,
            backcord_iced_kit::i18n::tr("Save All Attachments"),
            Icon::Download,
        ));
    }
    if !state.preview && backcord_core::extras::quote_image() && !message.body.trim().is_empty() {
        rows.push(row(
            MenuAct::QuoteImage,
            backcord_iced_kit::i18n::tr("Quote as Image"),
            Icon::Image,
        ));
    }
    if !state.preview
        && app.layout.prefs.hide_media.unwrap_or(false)
        && (!message.attachments.is_empty() || !message.embeds.is_empty())
    {
        let label = if app.layout.prefs.hidden_media.contains(&message.item) {
            "Show Media"
        } else {
            "Hide Media"
        };
        rows.push(row(
            MenuAct::HideMedia,
            backcord_iced_kit::i18n::tr(label),
            Icon::Image,
        ));
    }
    if !state.preview
        && app.layout.prefs.sticker_blocker.unwrap_or(false)
        && message
            .attachments
            .iter()
            .any(|attachment| attachment.placement == backcord_core::chat::Placement::Sticker)
    {
        rows.push(row(
            MenuAct::BlockSticker,
            backcord_iced_kit::i18n::tr("Block Sticker"),
            Icon::Image,
        ));
    }
    if !state.preview && crate::link_check::offered(&message.body) {
        rows.push(row(
            MenuAct::CheckLinks,
            backcord_iced_kit::i18n::tr("Check Links"),
            Icon::Link,
        ));
    }
    if !state.preview && crate::look_plugins::offered(&app.layout.prefs, &message.attachments) {
        rows.push(row(
            MenuAct::ScanMetadata,
            backcord_iced_kit::i18n::tr("Scan Metadata"),
            Icon::Image,
        ));
    }
    let prefs = &app.layout.prefs;
    // Only for a message some loaded one answers, so the row always finds.
    if prefs.find_reply.unwrap_or(true)
        && index < crate::timeline::ASIDE
        && crate::message_tools::first_reply(&app.timeline.messages, &message.item).is_some()
    {
        rows.push(row(
            MenuAct::FindReply,
            backcord_iced_kit::i18n::tr("Find Reply"),
            Icon::Reply,
        ));
    }
    if prefs.last_active.unwrap_or(false)
        && index < crate::timeline::ASIDE
        && !message.sender.is_empty()
    {
        rows.push(row(
            MenuAct::LastActive,
            backcord_iced_kit::i18n::tr("Author's Last Message"),
            Icon::History,
        ));
    }
    if prefs.export_message.unwrap_or(false) && !state.preview {
        rows.push(row(
            MenuAct::ExportMessage,
            backcord_iced_kit::i18n::tr("Export Message"),
            Icon::Download,
        ));
    }
    if prefs.hide_messages.unwrap_or(false) && index < crate::timeline::ASIDE {
        rows.push(row(
            MenuAct::HideMessage,
            backcord_iced_kit::i18n::tr("Hide Message"),
            Icon::EyeOff,
        ));
    }
    rows.extend(crate::message_changes::message_rows(app, &message));
    rows.extend(crate::reply_chain::message_rows(app, &message, index));
    rows.extend(crate::writing_extras::message_rows(app, &message));
    rows.extend(crate::reply_extras::message_rows(app, &message));
    rows.extend(crate::answer_tray::message_row(app, &message));
    rows.extend(crate::mute_topics::message_rows(app, &message));
    rows.extend(crate::automation_extras::message_rows(app, &message));
    rows.extend(hench_rows(app, &message));
    // Context Larp: its joke actions on the author.
    if message.notice.is_none() {
        rows.extend(crate::larpcord::joke_rows(
            app,
            backcord_core::application::network_id(&message.sender),
        ));
    }
    if !state.preview {
        for (tool, label, icon) in crate::text_tools::rows(&message.body) {
            rows.push(row(
                MenuAct::TextTool(tool),
                backcord_iced_kit::i18n::tr(label),
                icon,
            ));
        }
    }
    // Last, as Discord's client puts it.
    if link.is_some() {
        rows.push(MenuRow {
            separated: true,
            ..row(
                MenuAct::CopyId,
                backcord_iced_kit::i18n::tr("Copy Message ID"),
                Icon::Id,
            )
        });
    }
    if rows.is_empty() {
        return Task::none();
    }
    app.win.menu = Some(Menu {
        item: Some(message.item.clone()),
        apps_due,
        reactions: if reacts {
            // Custom Quick Reactions: up to six of its own.
            let most = if app.layout.prefs.quick_reactions_on.unwrap_or(false) {
                6
            } else {
                QUICK
            };
            crate::message::hover_bar::quick_keys(&app.layout.prefs, &app.client.app, most)
        } else {
            Vec::new()
        },
        ..Menu::new(at, rows).folding("message")
    });
    crate::menu_folds::refold(app);
    // Its Apps follow the permissions as they are now.
    app.client.dispatch(Action::AskAppCommands);
    operation::focus(NOBODY)
}

/// The open room's apps' message commands as a menu's Apps row; none
/// while there are none, or its index hasn't come.
fn apps_row(app: &App) -> Option<MenuRow> {
    let room = app.client.state().selected.as_deref()?;
    let apps: Vec<MenuRow> = app
        .client
        .app
        .commands_for_target(room, backcord_core::application::CommandTarget::Message)
        .into_iter()
        .map(|command| MenuRow {
            subtitle: Some(command.app_name.into()),
            ..MenuRow::plain(MenuAct::App, command.name).key(command.command)
        })
        .collect();
    (!apps.is_empty()).then(|| MenuRow {
        submenu: apps,
        ..MenuRow::new(
            MenuAct::App,
            backcord_iced_kit::i18n::tr("Apps"),
            Icon::Slash,
        )
    })
}

/// A message's menu, or the picker of a reaction to it, goes as the message
/// is deleted between `old` and `now`, its timeline's lists: nothing in
/// either would do anything any more. Nothing is looked for while neither
/// is open.
pub fn close_deleted(
    app: &mut App,
    old: &crate::app::Messages,
    now: &crate::app::Messages,
) -> Task<Message> {
    use backcord_core::application::deleted_since;
    let reacting = app.win.picker.get().is_some_and(|picker| {
        matches!(&picker.target, crate::picker::Target::React(item, _)
            if deleted_since(old, now, item))
    });
    if reacting {
        let mut cx = crate::ctx::cx!(app);
        app.win.picker.close(&mut cx, crate::slot::Why::User);
    }
    let gone = app
        .win
        .menu
        .as_ref()
        .and_then(|menu| menu.item.as_deref())
        .is_some_and(|item| deleted_since(old, now, item));
    if !gone {
        return Task::none();
    }
    app.win.menu = None;
    crate::composer::refocus(app)
}

/// A message's menu opened before its room's apps' commands came: its
/// Apps row goes in where it would have been, once they have, and the
/// rest of the menu (a picture's rows, the light, an open submenu)
/// stays as it is.
pub fn menu_apps_sync(app: &mut App) -> Task<Message> {
    if !app.win.menu.as_ref().is_some_and(|menu| menu.apps_due) {
        return Task::none();
    }
    let Some(apps) = apps_row(app) else {
        return Task::none();
    };
    let Some(menu) = &mut app.win.menu else {
        return Task::none();
    };
    // Before Mark Unread, Copy Message Link and what's set apart.
    let at = menu
        .rows
        .iter()
        .position(|row| row.separated || matches!(row.act, MenuAct::MarkUnread | MenuAct::CopyLink))
        .unwrap_or(menu.rows.len());
    menu.rows.insert(at, apps);
    menu.apps_due = false;
    // Rows after it moved down one.
    for index in [&mut menu.lit, &mut menu.sub].into_iter().flatten() {
        if *index >= at {
            *index += 1;
        }
    }
    menu.fits = Default::default();
    crate::menu_folds::refold(app);
    Task::none()
}

/// The longest value of a used command's option its menu shows.
const USED_VALUE: usize = 60;

/// The rows on the command `name` the message `item` answers: what it was
/// used with, or that it's on its way, and Use Command, which writes `slash`
/// in the composer.
fn used_rows(app: &App, item: &str, name: &str, slash: &str) -> Vec<MenuRow> {
    use backcord_iced_kit::i18n::{t, tr};
    let said = |label: String, subtitle: Option<String>| MenuRow {
        disabled: true,
        subtitle: subtitle.map(Into::into),
        ..MenuRow::plain(MenuAct::UsedCommand, label).key(item)
    };
    let used = app.client.state().used_options(item);
    let mut rows = vec![said(
        name.to_owned(),
        match used {
            Some(None) => Some(tr("Loading options…").to_owned()),
            Some(Some(Err(error))) => Some(t(error)),
            Some(Some(Ok(options))) if options.is_empty() => {
                Some(tr("Used without options").to_owned())
            }
            _ => None,
        },
    )];
    if let Some(Some(Ok(options))) = used {
        rows.extend(options.iter().map(|(name, value)| {
            let mut shown: String = value.chars().take(USED_VALUE).collect();
            if shown.len() < value.len() {
                shown.push('…');
            }
            said(name.clone(), Some(shown))
        }));
    }
    rows.push(MenuRow {
        separated: true,
        ..MenuRow::new(MenuAct::UseCommand, tr("Use Command"), Icon::Slash).key(slash)
    });
    rows
}

/// A click on the command a message answers: what it was used with, asked
/// of Discord then, and the way to use it too.
pub fn open_used(app: &mut App, item: &str, name: &str, slash: &str) -> Task<Message> {
    app.client.dispatch(Action::AskUsedOptions(item.to_owned()));
    let rows = used_rows(app, item, name, slash);
    app.win.menu = Some(Menu::new(app.pressed.get(), rows));
    Task::batch([app.sync(), operation::focus(crate::app::NOBODY)])
}

/// The open menu on a used command takes what Discord said of it.
pub fn menu_used_sync(app: &mut App) {
    let Some(menu) = &app.win.menu else {
        return;
    };
    let (Some(head), Some(last)) = (menu.rows.first(), menu.rows.last()) else {
        return;
    };
    if head.act != MenuAct::UsedCommand {
        return;
    }
    let rows = used_rows(app, &head.key, &head.label, &last.key);
    let same = rows.len() == menu.rows.len() && rows[0].subtitle == head.subtitle;
    if !same && let Some(menu) = &mut app.win.menu {
        // Use Command stays lit as the options come over it.
        if menu.lit.is_some() {
            menu.lit = Some(rows.len() - 1);
        }
        menu.rows = rows;
        menu.fits = Default::default();
    }
}

/// The pointer came onto a row: it's lit, and its submenu opens, or
/// another's closes.
pub fn menu_light(app: &mut App, index: usize) -> Task<Message> {
    if let Some(menu) = &mut app.win.menu
        && !std::mem::take(&mut menu.key_scrolled)
    {
        // A control past the rows lets the keys go: they're the lit row's.
        let let_go = if menu.part.take().is_some() {
            backcord_iced_kit::field::take_keys();
            operation::focus(NOBODY)
        } else {
            Task::none()
        };
        menu.lit = Some(index);
        let opens = menu
            .rows
            .get(index)
            .is_some_and(|row| !row.submenu.is_empty() && !row.disabled);
        if menu.sub != Some(index) {
            menu.sub = opens.then_some(index);
            menu.sub_lit = None;
            // One scrolled down doesn't leave the next so.
            if std::mem::take(&mut menu.sub_scrolled) > 0.0 {
                return Task::batch([let_go, scrolled_to(SUB_ROWS, 0.0)]);
            }
        }
        return let_go;
    }
    Task::none()
}

/// A row of the open menu was chosen, by click or key.
pub fn choose(app: &mut App, index: usize) -> Task<Message> {
    // A greyed row does nothing, and the menu stays.
    let Some(row) = app
        .win
        .menu
        .as_ref()
        .and_then(|menu| menu.rows.get(index))
        .filter(|row| !row.disabled)
        .cloned()
    else {
        return Task::none();
    };
    // A section's header unfolds its rows, or folds them, and the menu
    // stays.
    if row.act == MenuAct::Fold {
        let crate::app::Window {
            menu, menu_open, ..
        } = &mut app.win;
        if let Some(menu) = menu {
            crate::menu_folds::toggle(menu, menu_open, index);
        }
        return Task::none();
    }
    // One with a submenu opens it, unless clicking it does its own thing.
    if !row.submenu.is_empty() {
        match row.click {
            Some(click) => {
                let row = MenuRow {
                    act: click,
                    check: crate::controls::Check::None,
                    ..row
                };
                return pick(app, row, None);
            }
            None => {
                if let Some(menu) = &mut app.win.menu {
                    menu.sub = Some(index);
                    menu.lit = Some(index);
                }
                return Task::none();
            }
        }
    }
    pick(app, row, Some(index))
}

/// A row of the open submenu was chosen.
pub fn choose_sub(app: &mut App, index: usize) -> Task<Message> {
    let Some(row) = app
        .win
        .menu
        .as_ref()
        .and_then(|menu| menu.rows.get(menu.sub?)?.submenu.get(index))
        .filter(|row| !row.disabled)
        .cloned()
    else {
        return Task::none();
    };
    if let crate::controls::Check::Box(ticked) = row.check {
        if let Some(menu) = &mut app.win.menu
            && let Some(sub) = menu.sub
            && let Some(row) = menu.rows[sub].submenu.get_mut(index)
        {
            row.check = crate::controls::Check::Box(!ticked);
        }
        return carry_out(app, &row, Some(!ticked), true);
    }
    carry_out(app, &row, None, false)
}

/// Carries out a chosen row of the menu's own: a checkbox's flips and
/// the menu stays; anything else closes it.
fn pick(app: &mut App, row: MenuRow, index: Option<usize>) -> Task<Message> {
    if let (crate::controls::Check::Box(ticked), Some(index)) = (row.check, index) {
        if let Some(shown) = app
            .win
            .menu
            .as_mut()
            .and_then(|menu| menu.rows.get_mut(index))
        {
            shown.check = crate::controls::Check::Box(!ticked);
        }
        return carry_out(app, &row, Some(!ticked), true);
    }
    carry_out(app, &row, None, false)
}

/// What a chosen row does, in the open menu's place: `ticked` is a
/// checkbox's new state, and `stays` keeps the menu open.
fn carry_out(app: &mut App, row: &MenuRow, ticked: Option<bool>, stays: bool) -> Task<Message> {
    let Some(menu) = (if stays {
        app.win.menu.as_ref().map(Menu::context)
    } else {
        app.win.menu.take().map(|menu| menu.context())
    }) else {
        return Task::none();
    };
    let focus = if stays {
        Task::none()
    } else {
        crate::composer::refocus(app)
    };
    match row.act {
        MenuAct::Person(choice) => match &menu.voice {
            Some((room, user)) => {
                let task = crate::call::popups::person::choose_voice(
                    app,
                    room.clone(),
                    user.clone(),
                    choice,
                    ticked,
                );
                Task::batch([focus, task])
            }
            None => {
                let user = menu.place.clone().unwrap_or_default();
                Task::batch([
                    focus,
                    crate::person_menu::choose_person(app, user, menu.location, choice, ticked),
                ])
            }
        },
        MenuAct::Picked(choice) => Task::batch([focus, crate::picks::choose(app, choice, ticked)]),
        MenuAct::MovePicked => Task::batch([focus, crate::picks::move_picked(app, &row.key)]),
        MenuAct::PickedMessages(pick) => crate::timeline::picks::choose(app, pick),
        MenuAct::DmPicked(choice) => {
            Task::batch([focus, crate::sidebar::folders::choose_picked(app, choice)])
        }
        MenuAct::UseCommand => {
            let used = crate::timeline::Event::UseCommand(row.key.clone());
            Task::batch([focus, crate::timeline::update(app, used)])
        }
        MenuAct::UsedCommand => focus,
        MenuAct::RailPicked(choice) => {
            Task::batch([focus, crate::rail::choose_picked(app, choice)])
        }
        MenuAct::Notify(_)
        | MenuAct::MuteDm(_)
        | MenuAct::ShowAll
        | MenuAct::ServerPrivacy(_)
        | MenuAct::Role
        | MenuAct::InviteTo
        | MenuAct::AddTo
        | MenuAct::App
        | MenuAct::MoveTo => {
            Task::batch([focus, crate::place_menus::sub_act(app, &menu, row, ticked)])
        }
        MenuAct::CopyImage
        | MenuAct::SaveMedia
        | MenuAct::SetAsAvatar
        | MenuAct::SetAsBanner
        | MenuAct::CopyMediaLink
        | MenuAct::OpenMediaLink
        | MenuAct::CoverMedia
        | MenuAct::SmallToolsPickColour
        | MenuAct::OutsideServicesReadText
        | MenuAct::ImageComparePick
        | MenuAct::ImageCompareWith
        | MenuAct::DrawAndReply
        | MenuAct::SearchImage(_) => {
            let item = menu.item.clone().unwrap_or_default();
            let index = row.key.parse().unwrap_or_default();
            Task::batch([
                focus,
                crate::image_viewer::media_act(app, row.act, item, index),
            ])
        }
        MenuAct::GifTag => crate::picker::gif_tags::menu_act(app, &menu, row, ticked, focus),
        MenuAct::CopyTextLink => Task::batch([
            focus,
            crate::links::use_link(app, &row.key, backcord_core::chat::LinkUse::Copy),
        ]),
        MenuAct::CopyWords => Task::batch([focus, iced::clipboard::write(row.key.clone())]),
        MenuAct::VoiceAll(which) => {
            Task::batch([focus, crate::mod_tools::voice_all(app, which, &row.key)])
        }
        MenuAct::PickHere => Task::batch([focus, crate::picks::pick_here(app, &row.key)]),
        MenuAct::MoveCrowd => crate::crowd::open(app, &row.key),
        MenuAct::BotCommand => crate::mod_tools::write_command(app, &row.key),
        MenuAct::ServerPlugin => crate::server_plugins::menu_act(app, &row.key, menu.at, focus),
        MenuAct::TextExtras => {
            crate::writing_extras::menu_act(app, &row.key, menu.item.clone(), focus)
        }
        MenuAct::ComposeExtras => {
            crate::compose_extras::menu_act(app, &row.key, menu.item.clone(), focus)
        }
        MenuAct::ReplyExtras => {
            crate::reply_extras::menu_act(app, &row.key, menu.item.clone(), focus)
        }
        MenuAct::AutomationExtras => {
            crate::automation_extras::menu_act(app, &row.key, menu.item.clone(), focus)
        }
        MenuAct::ViewExtrasLabel => {
            crate::colour_labels::chosen(app, &row.key);
            focus
        }
        MenuAct::SoundExtrasSound => crate::sound_extras::menu_act(app, &row.key, focus),
        MenuAct::BundleAlerts => {
            crate::alert_extras::menu_act(app, &row.key);
            focus
        }
        MenuAct::ChannelExtras => crate::channel_extras::menu_act(app, &row.key, focus),
        MenuAct::PlaceTools => crate::place_tools::menu_act(app, &row.key, focus),
        MenuAct::MuteTopics => crate::mute_topics::menu_act(app, &row.key, focus),
        MenuAct::ServerTheme => crate::server_themes::menu_act(app, &row.key, focus),
        MenuAct::ServerWallpaper => crate::server_wallpapers::menu_act(app, &row.key, focus),
        MenuAct::AutoPurge => crate::auto_purge::menu_act(app, &row.key, focus),
        MenuAct::HenchReact | MenuAct::HenchUnreact => {
            let Some(item) = menu.item.clone() else {
                return focus;
            };
            app.client
                .dispatch(backcord_core::application::Action::Henchmen(
                    backcord_core::application::HenchInput::ReactAll {
                        item,
                        add: row.act == MenuAct::HenchReact,
                        skip: app.layout.prefs.henchmen_skip.clone(),
                    },
                ));
            Task::batch([focus, app.sync()])
        }
        MenuAct::LarpCord => crate::larpcord::menu_act(app, &row.key, focus),
        MenuAct::PresenceLab => crate::backy::lab_menu_act(app, &row.key, focus),
        MenuAct::Stalk => crate::backy::stalk_menu_act(app, &row.key, focus),
        MenuAct::VcTools => crate::vc_tools::menu_act(app, &row.key, focus),
        MenuAct::TogglePinTab | MenuAct::CloseTab => {
            let index = row.key.parse().unwrap_or(usize::MAX);
            let event = if row.act == MenuAct::CloseTab {
                crate::tabs::Event::Close(index)
            } else {
                crate::tabs::Event::TogglePin(index)
            };
            Task::batch([focus, crate::tabs::update(app, event)])
        }
        MenuAct::Remind => {
            let item = menu.item.clone().unwrap_or_default();
            Task::batch([focus, crate::reminders::choose(app, item, &row.key)])
        }
        MenuAct::PersonWall => Task::batch([focus, crate::person_wall::choose(app, &row.key)]),
        MenuAct::BookmarkShelf => {
            let item = menu.item.clone().unwrap_or_default();
            Task::batch([focus, crate::bookmark_shelf::choose(app, item, &row.key)])
        }
        MenuAct::ToDo => {
            let item = menu.item.clone().unwrap_or_default();
            Task::batch([focus, crate::inbox_to_do::choose(app, item, &row.key)])
        }
        MenuAct::RemoveReactions => {
            let item = menu.item.clone().unwrap_or_default();
            app.client.dispatch(Action::AskAboutMessage {
                item,
                ask: backcord_core::application::MessageAsk::RemoveReactions(row.key.clone()),
            });
            Task::batch([app.sync(), operation::focus(NOBODY)])
        }
        MenuAct::FriendsList => Task::batch([focus, crate::friends::choose(app, &row.key, ticked)]),
        MenuAct::Quest => Task::batch([focus, crate::questify::menu_act(app, &row.key)]),
        MenuAct::SearchSort => {
            let sort = crate::search::sort_of(&row.key);
            app.client
                .dispatch(backcord_core::application::Action::SearchSort(sort));
            Task::batch([focus, app.sync(), crate::search::to_top()])
        }
        MenuAct::OpenTextLink => Task::batch([
            focus,
            crate::links::use_link(app, &row.key, backcord_core::chat::LinkUse::Open),
        ]),
        MenuAct::PreviewPage => Task::batch([
            focus,
            crate::web_extras::update(app, crate::web_extras::Event::Beside(row.key.clone())),
        ]),
        MenuAct::DownloadVideo => {
            app.client
                .dispatch(Action::Notice(backcord_iced_kit::i18n::t(format!(
                    "Downloading the video of {}…",
                    row.key
                ))));
            Task::batch([
                focus,
                app.sync(),
                Task::perform(
                    backcord_core::video_download::download(row.key.clone()),
                    |done| Message::Settings(crate::settings::Event::VideoDownloaded(done)),
                ),
            ])
        }
        MenuAct::StopWatchingStream => {
            app.client
                .dispatch(Action::Voice(backcord_core::voice::Command::StopWatching(
                    Some(row.key.clone()),
                )));
            Task::batch([focus, app.sync()])
        }
        MenuAct::MuteStream => {
            let muted = ticked.unwrap_or(!backcord_core::volume::stream_muted(&row.key));
            crate::call::mute_stream(app, &row.key, muted);
            focus
        }
        MenuAct::FreezeStream => {
            let freeze = crate::call::Event::Freeze(row.key.clone());
            Task::batch([focus, crate::call::update(app, freeze)])
        }
        MenuAct::StillOfStream => Task::batch([focus, crate::clips::still(app, row.key.clone())]),
        MenuAct::PopOut => Task::batch([focus, crate::call::popout::pop_out(app, row.key.clone())]),
        MenuAct::PanelWindow(panel, true) => crate::panel_windows::open(app, panel),
        MenuAct::PanelWindow(panel, false) => crate::panel_windows::close(app, panel),
        MenuAct::SideBySide => {
            let on = ticked.unwrap_or(!crate::call::stage::side::shown(app));
            crate::call::stage::side::turn(app, on);
            focus
        }
        MenuAct::VerifyEncryption => {
            app.call.details.tab = crate::call::LinkTab::Privacy;
            let opened =
                crate::call::update(app, crate::call::Event::Open(crate::call::Popup::Link));
            Task::batch([focus, opened])
        }
        MenuAct::Spelling(spelling) => {
            Task::batch([focus, crate::spelling::act(app, spelling, &row.key)])
        }
        MenuAct::Grid => {
            crate::call::popups::person::grid_choice(app, &row.key, ticked);
            focus
        }
        MenuAct::Upscale | MenuAct::AiUpscale => {
            let kind = if row.act == MenuAct::AiUpscale {
                crate::upscale::Kind::Ai
            } else {
                crate::upscale::Kind::Plain
            };
            crate::call::popups::person::choose_upscale(app, &row.key, kind, ticked);
            focus
        }
        MenuAct::Smooth => {
            crate::call::popups::person::choose_smooth(app, &row.key, ticked);
            focus
        }
        act => {
            let item = menu.item.clone().unwrap_or_default();
            self::act(app, act, item, menu.at, menu.place)
        }
    }
}

/// Hide Media: the message `item`'s media hidden, or shown again, kept
/// in `layout.json` (the latest 2000 messages hidden).
pub fn toggle_hidden_media(app: &mut App, item: &str) {
    let hidden = &mut app.layout.prefs.hidden_media;
    if let Some(at) = hidden.iter().position(|kept| kept == item) {
        hidden.remove(at);
    } else {
        hidden.push(item.to_owned());
        if hidden.len() > 2000 {
            hidden.remove(0);
        }
    }
    crate::layout::store(app.client.root(), "hidden_media", hidden.clone());
    app.requests
        .push(crate::ctx::Request::Changed(crate::ctx::Pref::Rows));
    app.dirty = true;
}

/// Sticker Blocker: the stickers of the message `item` added to those it
/// hides, by id (else by name).
pub fn block_stickers(app: &mut App, item: &str) {
    let Some(message) = app.client.state().message(item) else {
        return;
    };
    let list = app
        .layout
        .prefs
        .blocked_stickers
        .clone()
        .unwrap_or_default();
    let mut entries: Vec<String> = list
        .split([',', ';', '\n'])
        .map(|entry| entry.trim().to_owned())
        .filter(|entry| !entry.is_empty())
        .collect();
    for attachment in &message.attachments {
        if attachment.placement != backcord_core::chat::Placement::Sticker
            || crate::message::attachments::sticker_blocked(&list, attachment)
        {
            continue;
        }
        let entry = attachment
            .url
            .as_deref()
            .and_then(crate::message::attachments::sticker_id)
            .map_or_else(|| attachment.name.trim().to_owned(), str::to_owned);
        if !entry.is_empty() && !entries.contains(&entry) {
            entries.push(entry);
        }
    }
    let list = entries.join(", ");
    crate::layout::store(app.client.root(), "blocked_stickers", list.clone());
    app.layout.prefs.blocked_stickers = Some(list);
    app.requests
        .push(crate::ctx::Request::Changed(crate::ctx::Pref::Rows));
    app.dirty = true;
}

/// The web address a link in a message's text leads to: a masked link's,
/// behind the question asked before leaving. A mention or one of BACKCORD's
/// own links has none.
pub fn web_address(link: &str) -> Option<&str> {
    let link = backcord_core::links::masked(link).unwrap_or(link);
    (backcord_core::links::openable(link) && backcord_core::mention::target(link).is_none())
        .then_some(link)
}

/// Adds Copy Link and Open Link, and Preview Page with pages beside the chat,
/// to the message's menu just opened, for the link in its text the pointer
/// was on, before Delete and Copy Message ID.
pub fn add_link_rows(app: &mut App, link: &str) {
    let (Some(address), Some(menu)) = (web_address(link), &mut app.win.menu) else {
        return;
    };
    let row = |act, label, icon| MenuRow::new(act, label, icon).key(address.to_owned());
    let at = menu
        .rows
        .iter()
        .position(|row| row.separated)
        .unwrap_or(menu.rows.len());
    let rows = [
        MenuRow {
            separated: true,
            ..row(
                MenuAct::CopyTextLink,
                backcord_iced_kit::i18n::tr("Copy Link"),
                Icon::Chain,
            )
        },
        row(
            MenuAct::OpenTextLink,
            backcord_iced_kit::i18n::tr("Open Link"),
            Icon::Link,
        ),
    ];
    let video = app.layout.prefs.video_download.unwrap_or(false).then(|| {
        row(
            MenuAct::DownloadVideo,
            backcord_iced_kit::i18n::tr("Download Video"),
            Icon::Download,
        )
    });
    let page = (crate::web_extras::beside_on(&app.layout.prefs)
        && backcord_core::page_preview::previewable(address))
    .then(|| {
        row(
            MenuAct::PreviewPage,
            backcord_iced_kit::i18n::tr("Preview Page"),
            Icon::Globe,
        )
    });
    menu.rows
        .splice(at..at, rows.into_iter().chain(page).chain(video));
    crate::menu_folds::refold(app);
}

/// What a menu's row, or the button of a message's hover bar, does:
/// to the message `item`, or the place `place`, opened at `at`.
pub fn act(
    app: &mut App,
    act: MenuAct,
    item: String,
    at: Point,
    place: Option<String>,
) -> Task<Message> {
    let focus = crate::composer::refocus(app);
    match act {
        MenuAct::AddReaction => {
            crate::picker::open_picker(app, Target::React(item, at), Tab::Emoji)
        }
        MenuAct::ViewReactions => {
            app.client
                .dispatch(Action::ShowReactions { item, key: None });
            Task::batch([app.sync(), operation::focus(crate::app::NOBODY)])
        }
        MenuAct::Edit => crate::edit::begin_edit(app, item),
        MenuAct::SilentEdit => {
            app.client.dispatch(Action::SilentEdit(item));
            crate::edit::take_edit(app)
        }
        MenuAct::Reply => {
            app.client.dispatch(Action::Reply(item));
            Task::batch([app.sync(), focus])
        }
        MenuAct::Repeat(reply) => {
            app.client.dispatch(Action::RepeatMessage { item, reply });
            Task::batch([app.sync(), focus])
        }
        MenuAct::CopyText => {
            let body = app
                .client
                .state()
                .message(&item)
                .map(|message| message.as_text())
                .unwrap_or_default();
            Task::batch([iced::clipboard::write(body), focus])
        }
        MenuAct::CopyExpressions => {
            app.client.dispatch(Action::CopyExpressions(
                backcord_core::application::CopyInput::Open(item),
            ));
            Task::batch([app.sync(), focus])
        }
        MenuAct::Translate => Task::batch([
            crate::translate::update(app, crate::translate::Event::Toggle(item)),
            focus,
        ]),
        MenuAct::CopySelection => match crate::timeline::selection::copied_selection(app) {
            Some(copied) => Task::batch([iced::clipboard::write(copied), focus]),
            None => focus,
        },
        MenuAct::SearchWeb(place) => {
            if let Some(words) = crate::timeline::selection::copied_selection(app) {
                crate::browser::open(&backcord_core::tweaks::search_page(place, &words));
            }
            focus
        }
        MenuAct::MessageWords(act) => {
            Task::batch([focus, crate::message_changes::act(app, act, &item)])
        }
        MenuAct::ReplyChain => Task::batch([
            focus,
            crate::reply_chain::update(app, crate::reply_chain::Event::Open(item)),
        ]),
        MenuAct::TextTool(tool) => Task::batch([
            focus,
            crate::text_tools::update(app, crate::text_tools::Event::Open(tool, item)),
        ]),
        MenuAct::Delete => {
            app.client.dispatch(Action::RequestDelete(item));
            app.confirm_focus = true;
            Task::batch([app.sync(), operation::focus(NOBODY)])
        }
        MenuAct::ReportMessage => {
            app.client.dispatch(Action::AskReportMessage(item));
            Task::batch([app.sync(), operation::focus(NOBODY)])
        }
        MenuAct::DeleteNow => {
            app.client.dispatch(Action::DeleteNow(item));
            Task::batch([app.sync(), focus])
        }
        MenuAct::Forget => {
            app.client.dispatch(Action::DismissEphemeral(item));
            Task::batch([app.sync(), focus])
        }
        MenuAct::ForgetDeleted => {
            if let Some(room) = app.client.state().room_of(&item).cloned() {
                app.client.dispatch(Action::DismissDeleted(room));
            }
            Task::batch([app.sync(), focus])
        }
        MenuAct::Forward => {
            app.client.dispatch(Action::StartForward(item));
            Task::batch([app.sync(), app.forward.open()])
        }
        MenuAct::ServerArchive => crate::server_archive::save(app, item),
        MenuAct::ForwardSelection => {
            let items = selection_forwards(app);
            crate::forward::start_many(app, items)
        }
        MenuAct::EndPoll => {
            app.client.dispatch(Action::AskEndPoll(item));
            Task::batch([app.sync(), operation::focus(NOBODY)])
        }
        MenuAct::RemoveAllReactions => {
            app.client.dispatch(Action::AskAboutMessage {
                item,
                ask: backcord_core::application::MessageAsk::RemoveAllReactions,
            });
            Task::batch([app.sync(), operation::focus(NOBODY)])
        }
        MenuAct::Publish => {
            app.client.dispatch(Action::Publish(
                backcord_core::application::PublishAction::Ask(item),
            ));
            Task::batch([app.sync(), operation::focus(NOBODY)])
        }
        MenuAct::Pin => {
            app.client.dispatch(Action::PinMessage(item));
            Task::batch([app.sync(), focus])
        }
        MenuAct::MarkUnread => {
            app.client.dispatch(Action::MarkUnread(item));
            Task::batch([app.sync(), focus])
        }
        MenuAct::Bookmark => {
            let saved = !app.client.state().bookmarked(&item);
            app.client.dispatch(Action::Bookmark { item, saved });
            Task::batch([app.sync(), focus])
        }
        MenuAct::CopyLink | MenuAct::CopyId => {
            let (link, id) = app.client.state().message_link(&item).unwrap_or_default();
            let copied = if act == MenuAct::CopyLink { link } else { id };
            Task::batch([iced::clipboard::write(copied), focus])
        }
        MenuAct::CheckLinks => Task::batch([
            focus,
            crate::link_check::update(app, crate::link_check::Event::Open(item)),
        ]),
        MenuAct::ScanMetadata => Task::batch([
            focus,
            crate::look_plugins::update(app, crate::look_plugins::Event::Scan(item)),
        ]),
        MenuAct::QuoteImage => {
            let drawing = crate::quote::quote(app, &item);
            Task::batch([focus, drawing, crate::composer::refocus(app)])
        }
        MenuAct::Mention => {
            let Some(sender) = app
                .client
                .state()
                .message(&item)
                .map(|message| message.sender.clone())
                .filter(|sender| !sender.is_empty())
            else {
                return focus;
            };
            let user = backcord_core::discord::sender_user(&sender)
                .unwrap_or(&sender)
                .to_owned();
            app.client.dispatch(Action::MentionPerson(user));
            let draft = app.client.state().draft().to_owned();
            app.composer.draft.reset(&draft);
            app.composer.draft_known = draft;
            Task::batch([app.sync(), operation::focus(crate::composer::COMPOSER)])
        }
        MenuAct::ExportMessage => {
            let export = crate::message_tools::export(app.client.state(), &item);
            // Written off the window's thread: Downloads may be a slow or a
            // network's folder.
            let written = async move {
                let (path, text) = export?;
                tokio::task::spawn_blocking(move || {
                    crate::small_tools::write_whole(&path, text)
                        .map_err(|error| error.to_string())?;
                    Ok::<_, String>(path)
                })
                .await
                .map_err(|error| error.to_string())?
            };
            let told = |written: Result<std::path::PathBuf, String>| {
                Message::RiskyNotice(match written {
                    Ok(path) => backcord_iced_kit::i18n::tr("Saved {name}.")
                        .replace("{name}", &path.display().to_string()),
                    Err(error) => format!(
                        "{} {error}",
                        backcord_iced_kit::i18n::tr("Could not export the message:")
                    ),
                })
            };
            Task::batch([Task::perform(written, told), focus])
        }
        MenuAct::FindReply => {
            match crate::message_tools::first_reply(&app.timeline.messages, &item) {
                Some(found) => app.client.dispatch(Action::Jump(found)),
                None => app.client.dispatch(Action::Notice(
                    backcord_iced_kit::i18n::tr("No reply to this message among those loaded.")
                        .to_owned(),
                )),
            }
            Task::batch([app.sync(), focus])
        }
        MenuAct::LastActive => {
            if let Some(found) = crate::message_tools::last_of_author(&app.timeline.messages, &item) {
                app.client.dispatch(Action::Jump(found));
            }
            Task::batch([app.sync(), focus])
        }
        MenuAct::HideMessage => {
            backcord_core::extras::hide_item(&item);
            app.client.dispatch(Action::RefilterHidden);
            app.client.dispatch(Action::Notice(
                backcord_iced_kit::i18n::tr(
                    "Message hidden until BACKCORD closes. Turn Hide Messages off to show it again.",
                )
                .to_owned(),
            ));
            Task::batch([app.sync(), focus])
        }
        MenuAct::HideMedia => {
            toggle_hidden_media(app, &item);
            focus
        }
        MenuAct::BlockSticker => {
            block_stickers(app, &item);
            focus
        }
        MenuAct::SaveAllAttachments => Task::batch([
            focus,
            crate::image_viewer::save_all(item, app.client.state()),
        ]),
        MenuAct::Field(which, edit) => crate::composer::field_menu(app, which, edit),
        MenuAct::Upload => Task::batch([focus, crate::uploads::attach(app)]),
        MenuAct::UploadText => crate::composer::upload_draft_as_file(app),
        MenuAct::VoiceFile => crate::voice_note::update(app, crate::voice_note::Event::FromFile),
        MenuAct::FileHost => Task::batch([
            focus,
            crate::file_hosts::update(app, crate::file_hosts::Event::Choose),
        ]),
        MenuAct::AnonLi => Task::batch([
            focus,
            crate::anonli::update(app, crate::anonli::Event::Choose),
        ]),
        MenuAct::NewThread if item.is_empty() => {
            app.client
                .dispatch(crate::thread::start_from(ThreadFrom::PlusButton));
            Task::batch([app.sync(), operation::focus(crate::thread::FIRST)])
        }
        MenuAct::NewThread => crate::thread::update(app, crate::thread::Event::Start(item)),
        MenuAct::ViewThread => {
            let room = app
                .client
                .state()
                .message(&item)
                .and_then(|message| message.thread.as_ref())
                .map(|thread| thread.room.clone());
            match room {
                Some(room) => crate::thread::update(app, crate::thread::Event::Open(room)),
                None => focus,
            }
        }
        MenuAct::AllActivity => {
            Task::batch([focus, app.profile_event(crate::profile::Event::AllActivity)])
        }
        MenuAct::SaveIcon => {
            Task::batch([focus, app.icon_event(crate::icon_viewer::Event::Download)])
        }
        MenuAct::ActivityPrivacy => Task::batch([
            focus,
            app.profile_event(crate::profile::Event::ActivityPrivacy),
        ]),
        MenuAct::NewPoll => app.switcher_event(crate::switcher::Event::OpenPoll),
        MenuAct::UseApps => {
            crate::app_launcher::update(app, crate::app_launcher::Event::Open)
        }
        MenuAct::InviteListenAlong => {
            app.client
                .dispatch(backcord_core::application::Action::InviteToListenAlong);
            Task::batch([focus, app.sync()])
        }
        // Server Info's card opens where the server's menu was.
        MenuAct::Place(backcord_core::application::MenuChoice::ServerInfo) => {
            crate::place_menus::open_server_info(app, place.unwrap_or_default(), at)
        }
        MenuAct::Place(choice) => {
            let place = place.unwrap_or_default();
            let chose = crate::place_menus::choose_place(app, place, choice);
            // Asked after the choice, which may have opened settings
            // that keep the keys from the composer.
            Task::batch([chose, crate::composer::refocus(app)])
        }
        MenuAct::Person(choice) => {
            let user = place.unwrap_or_default();
            Task::batch([
                focus,
                crate::person_menu::choose_person(
                    app,
                    user,
                    crate::person_menu::CONTEXT_MENU,
                    choice,
                    None,
                ),
            ])
        }
        // A menu's own, which `carry_out` hands to `sub_act`.
        MenuAct::SearchSort
        | MenuAct::FriendsList
        | MenuAct::Quest
        | MenuAct::StopWatchingStream
        | MenuAct::MuteStream
        | MenuAct::FreezeStream
        | MenuAct::StillOfStream
        | MenuAct::SideBySide
        | MenuAct::Upscale
        | MenuAct::AiUpscale
        | MenuAct::Smooth
        | MenuAct::Grid
        | MenuAct::PopOut
        | MenuAct::PanelWindow(..)
        | MenuAct::VerifyEncryption
        | MenuAct::Notify(_)
        | MenuAct::MuteDm(_)
        | MenuAct::ShowAll
        | MenuAct::ServerPrivacy(_)
        | MenuAct::Role
        | MenuAct::InviteTo
        | MenuAct::AddTo
        | MenuAct::App
        | MenuAct::UsedCommand
        | MenuAct::UseCommand
        | MenuAct::MoveTo
        | MenuAct::Picked(_)
        | MenuAct::MovePicked
        | MenuAct::PickedMessages(_)
        | MenuAct::DmPicked(_)
        | MenuAct::RailPicked(_)
        | MenuAct::CopyImage
        | MenuAct::SaveMedia
        | MenuAct::SetAsAvatar
        | MenuAct::SetAsBanner
        | MenuAct::CopyMediaLink
        | MenuAct::OpenMediaLink
        | MenuAct::CoverMedia
        | MenuAct::SearchImage(_)
        | MenuAct::SmallToolsPickColour
        | MenuAct::OutsideServicesReadText
        | MenuAct::ImageComparePick
        | MenuAct::ImageCompareWith
        | MenuAct::DrawAndReply
        | MenuAct::GifTag
        | MenuAct::CopyTextLink
        | MenuAct::OpenTextLink
        | MenuAct::PreviewPage
        | MenuAct::DownloadVideo
        | MenuAct::CopyWords
        | MenuAct::VoiceAll(_)
        | MenuAct::PickHere
        | MenuAct::MoveCrowd
        | MenuAct::BotCommand
        | MenuAct::ServerPlugin
        | MenuAct::TextExtras
        | MenuAct::ComposeExtras
        | MenuAct::ReplyExtras
        | MenuAct::AutomationExtras
        | MenuAct::ViewExtrasLabel
        | MenuAct::SoundExtrasSound
        | MenuAct::BundleAlerts
        | MenuAct::ChannelExtras
        | MenuAct::PlaceTools
        | MenuAct::MuteTopics
        | MenuAct::ServerTheme
        | MenuAct::ServerWallpaper
        | MenuAct::AutoPurge
        | MenuAct::HenchReact
        | MenuAct::HenchUnreact
        | MenuAct::LarpCord
        | MenuAct::PresenceLab
        | MenuAct::Stalk
        | MenuAct::VcTools
        | MenuAct::RemoveReactions
        | MenuAct::Remind
        | MenuAct::BookmarkShelf
        | MenuAct::PersonWall
        | MenuAct::ToDo
        // A section's header, which `choose` unfolds.
        | MenuAct::Fold
        | MenuAct::TogglePinTab
        | MenuAct::CloseTab
        | MenuAct::Spelling(_) => focus,
    }
}

/// The open menu's keys: the arrows, Tab, Home and End light a row
/// (Shift+Tab the one before, as Up), Enter or Space chooses it, Right
/// opens its submenu and Left leaves it, Escape closes the submenu, then
/// the menu. Past the last row Tab goes on to its quick reactions or
/// someone's sliders ([`control_key`]).
pub fn menu_key(app: &mut App, named: Option<key::Named>) -> Task<Message> {
    if let Some(task) = control_key(app, named) {
        return task;
    }
    let named = match named {
        Some(key::Named::Tab) if app.modifiers.shift() => Some(key::Named::ArrowUp),
        named => named,
    };
    let Some(menu) = &mut app.win.menu else {
        return Task::none();
    };
    // In a submenu the keys move through its rows.
    if let Some(sub) = menu.sub {
        let rows = &menu.rows[sub].submenu;
        if let Some(lit) = menu.sub_lit {
            match named {
                Some(key::Named::ArrowDown | key::Named::Tab) => {
                    menu.sub_lit = step(rows, lit + 1, 1).or(Some(lit));
                }
                Some(key::Named::ArrowUp) => {
                    let count = rows.len();
                    menu.sub_lit = step(rows, lit + count - 1, count - 1).or(Some(lit));
                }
                Some(key::Named::Home) => menu.sub_lit = step(rows, 0, 1),
                Some(key::Named::End) => {
                    let count = rows.len();
                    menu.sub_lit = step(rows, count - 1, count - 1);
                }
                Some(key::Named::Enter | key::Named::Space) => return choose_sub(app, lit),
                Some(key::Named::ArrowLeft | key::Named::Escape) => {
                    menu.sub = None;
                    menu.sub_lit = None;
                }
                _ => {}
            }
            return show_lit(app);
        }
        if named == Some(key::Named::Escape) || named == Some(key::Named::ArrowLeft) {
            menu.sub = None;
            return Task::none();
        }
    }
    let count = menu.rows.len();
    if count == 0 {
        return Task::none();
    }
    let lit = menu.lit;
    let rows = &menu.rows;
    match named {
        Some(key::Named::ArrowDown | key::Named::Tab) => {
            menu.lit = step(rows, lit.map_or(0, |lit| lit + 1), 1).or(lit);
            menu.sub = None;
        }
        Some(key::Named::ArrowUp) => {
            let from = lit.map_or(count - 1, |lit| lit + count - 1);
            menu.lit = step(rows, from, count - 1).or(lit);
            menu.sub = None;
        }
        Some(key::Named::Home) => {
            menu.lit = step(rows, 0, 1);
            menu.sub = None;
        }
        Some(key::Named::End) => {
            menu.lit = step(rows, count - 1, count - 1);
            menu.sub = None;
        }
        // Left folds the section lit, or the one the lit row is in.
        Some(key::Named::ArrowLeft) => {
            let header = lit.and_then(|lit| {
                if crate::menu_folds::open(menu, lit) {
                    Some(lit)
                } else {
                    crate::menu_folds::header_of(menu, lit)
                }
            });
            if let Some(header) = header {
                crate::menu_folds::toggle(menu, &mut app.win.menu_open, header);
            }
        }
        Some(key::Named::ArrowRight | key::Named::Enter | key::Named::Space) => {
            let Some(lit) = lit else {
                return Task::none();
            };
            if rows[lit].act == MenuAct::Fold {
                // Right only unfolds; Enter and Space unfold or fold.
                if named != Some(key::Named::ArrowRight) || !crate::menu_folds::open(menu, lit) {
                    crate::menu_folds::toggle(menu, &mut app.win.menu_open, lit);
                }
            } else if !rows[lit].submenu.is_empty() && !rows[lit].disabled {
                // Not shown yet, it opens at its top.
                if menu.sub != Some(lit) {
                    menu.sub_scrolled = 0.0;
                }
                menu.sub = Some(lit);
                menu.sub_lit = step(&rows[lit].submenu, 0, 1);
            } else if named != Some(key::Named::ArrowRight) {
                return choose(app, lit);
            }
        }
        Some(key::Named::Escape) => return app.escape(),
        _ => {}
    }
    show_lit(app)
}

/// How many of a menu's quick reactions it shows, for the keys.
fn reactions(menu: &Menu) -> usize {
    if menu.item.is_some() {
        menu.reactions.len()
    } else {
        0
    }
}

/// What the keys reach in a menu besides its rows: its quick reactions, or
/// someone's sliders.
fn controls(menu: &Menu) -> usize {
    let sliders = menu.volumes.as_ref();
    reactions(menu) + sliders.map_or(0, crate::call::popups::person::volume_controls)
}

/// A key for a menu's controls: Tab past its last row goes on to them, and
/// Shift+Tab from its first one, each to the next and past the last back to
/// the rows; Left and Right go among the quick reactions, Up and Down back to
/// the rows (a slider keeps the arrows for itself). None for a key that's the
/// rows' or a submenu's.
fn control_key(app: &mut App, named: Option<key::Named>) -> Option<Task<Message>> {
    let back = app.modifiers.shift();
    let menu = app.win.menu.as_mut()?;
    let count = menu.rows.len();
    let (all, quick) = (controls(menu), reactions(menu));
    if count == 0 || all == 0 || menu.sub_lit.is_some() {
        return None;
    }
    let first = step(&menu.rows, 0, 1);
    let last = step(&menu.rows, count - 1, count - 1);
    let forward = match named? {
        key::Named::Tab => !back,
        key::Named::ArrowRight | key::Named::ArrowDown => true,
        key::Named::ArrowLeft | key::Named::ArrowUp => false,
        key::Named::Escape => return None,
        _ => return menu.part.map(|_| Task::none()),
    };
    let to = match (menu.part, named?) {
        (None, key::Named::Tab) => {
            let edge = if forward { last } else { first };
            // From no row yet, Tab goes to the first one.
            if edge.is_some() && menu.lit != edge {
                return None;
            }
            Some(if forward { 0 } else { all - 1 })
        }
        (None, _) => return None,
        (Some(_), key::Named::ArrowDown | key::Named::ArrowUp) => None,
        (Some(at), pressed) => {
            let tab = pressed == key::Named::Tab;
            let next = if forward {
                Some(at + 1)
            } else {
                at.checked_sub(1)
            };
            let next = next.filter(|next| *next < if tab { all } else { quick });
            if next.is_none() && !tab {
                return Some(Task::none());
            }
            next
        }
    };
    menu.part = to;
    menu.sub = None;
    if to.is_some() {
        menu.lit = None;
        return Some(crate::app::focus::step(forward));
    }
    menu.lit = if forward { first } else { last };
    backcord_iced_kit::field::take_keys();
    Some(Task::batch([operation::focus(NOBODY), show_lit(app)]))
}

/// A row as a screen reader says it: its label, what it's set to, its second
/// line, and that it can't be chosen.
fn row_words(row: &MenuRow) -> String {
    use crate::{
        app::focus::{after, spoken},
        controls::Check,
        widgets::press::Role,
    };
    let label = backcord_iced_kit::i18n::t(&*row.label);
    let mut words = match row.check {
        _ if !row.submenu.is_empty() => spoken(&label, Role::List { open: false }),
        Check::Box(on) => spoken(&label, Role::Switch(on)),
        Check::Current => spoken(&label, Role::Option { chosen: true }),
        Check::Submenu => spoken(&label, Role::List { open: false }),
        Check::Fold(open) => spoken(&label, Role::List { open }),
        Check::None => label,
    };
    if let Some(subtitle) = &row.subtitle {
        after(&mut words, &backcord_iced_kit::i18n::t(&**subtitle));
    }
    if row.disabled {
        after(&mut words, backcord_iced_kit::i18n::tr("Not available"));
    }
    words
}

/// Scrolls the menu, or its submenu while the keys are in it, just as far
/// as shows the row they lit, when it's taller than the window.
fn show_lit(app: &mut App) -> Task<Message> {
    let Some(menu) = &app.win.menu else {
        return Task::none();
    };
    crate::app::focus::tell_lit(|| {
        let row = match (menu.sub, menu.sub_lit, menu.lit) {
            (Some(sub), Some(lit), _) => menu.rows[sub].submenu.get(lit),
            (_, _, Some(lit)) => menu.rows.get(lit),
            _ => None,
        };
        row.map(row_words).unwrap_or_default()
    });
    let (rows, lit, over, offset, id) = match (menu.sub, menu.sub_lit, menu.lit) {
        (Some(sub), Some(lit), _) => (
            &menu.rows[sub].submenu,
            lit,
            0.0,
            menu.sub_scrolled,
            SUB_ROWS,
        ),
        (_, _, Some(lit)) => {
            let quick = !menu.reactions.is_empty() && menu.item.is_some();
            let mut over = if quick { REACTIONS } else { 0.0 };
            if menu.volumes.is_some() {
                over += menu.volumes_tall.get() + VOLUMES_GAP;
            }
            (&menu.rows, lit, over, menu.scrolled, ROWS)
        }
        _ => return Task::none(),
    };
    let cx = app.ctx();
    let height = cx.look.window.height - 2.0 * MENU_MARGIN;
    let mut foot = PAD + over;
    let mut top = foot;
    for (index, row) in rows.iter().enumerate().take(lit + 1) {
        if row.separated && index > 0 {
            foot += SEPARATOR;
        }
        top = foot;
        foot += row_height(&View { s: menu, cx }.menu_entry(row, false));
    }
    // The first row with what's over it, where both fit, and any with the
    // padding past it.
    let head = if lit == 0 && foot + PAD <= height {
        0.0
    } else {
        top - PAD
    };
    let Some(next) = shown_from(offset, height, head, foot + PAD) else {
        return Task::none();
    };
    if let Some(menu) = &mut app.win.menu {
        menu.key_scrolled = true;
        if id == ROWS {
            menu.scrolled = next;
        } else {
            menu.sub_scrolled = next;
        }
    }
    scrolled_to(id, next)
}

/// How far down a view `height` tall, now at `offset`, goes to show what's
/// from `top` to `foot`; `None` when it shows already.
fn shown_from(offset: f32, height: f32, top: f32, foot: f32) -> Option<f32> {
    if top < offset {
        Some(top.max(0.0))
    } else if foot > offset + height {
        Some((foot - height).max(0.0))
    } else {
        None
    }
}

fn scrolled_to(id: &'static str, down: f32) -> Task<Message> {
    operation::scroll_to(
        id,
        iced::widget::scrollable::AbsoluteOffset {
            x: None,
            y: Some(down),
        },
    )
}

/// The line's between groups of rows, and a row's, as
/// `controls::menu_separator` and `Look::context_item` draw them.
const SEPARATOR: f32 = 17.0;

fn row_height(item: &Item<'_>) -> f32 {
    use crate::controls::Check;
    let iconic = item.icon.is_some()
        || item.picture.is_some()
        || matches!(item.check, Check::Current | Check::Box(_));
    match item.subtitle {
        Some(_) if iconic => 51.0,
        Some(_) => 53.0,
        None if iconic || matches!(item.check, Check::Submenu | Check::Fold(_)) => 36.0,
        None => crate::controls::ITEM + 2.0,
    }
}

/// The menu open, at its place, with its submenu beside its row.
pub fn view<'a>(menu: &'a Menu, cx: Ctx<'a>) -> Option<Element<'a, Message>> {
    View { s: menu, cx }.view()
}

/// The menu and what it reads, as its parts draw them.
#[derive(Clone, Copy)]
struct View<'a> {
    s: &'a Menu,
    cx: Ctx<'a>,
}

impl<'a> View<'a> {
    fn view(self) -> Option<Element<'a, Message>> {
        let menu = self.s;
        let theme = self.cx.look.theme;
        let mut rows = column![].padding(PAD);
        let volumes = menu
            .volumes
            .as_ref()
            .map(|volumes| crate::call::popups::person::volumes_view(self.cx, volumes));
        if !menu.reactions.is_empty()
            && let Some(item) = &menu.item
        {
            let mut quick = row![].spacing(4).padding(Padding {
                top: 0.0,
                right: 2.0,
                bottom: 4.0,
                left: 2.0,
            });
            // The quick reactions: the field's ground, lifted under the
            // pointer.
            let (ground, lifted) = (theme.field, blend(theme.field, theme.wash(0.12)));
            for key in &menu.reactions {
                quick = quick.push(
                    crate::suggest::emoji_button(
                        self.cx,
                        key,
                        24,
                        44.0,
                        (Some(ground), lifted),
                        Message::Menu(Event::React(item.clone(), key.clone())),
                    )
                    .by_keys(crate::message::hover_bar::react_words(key), theme.text),
                );
            }
            rows = rows.push(quick);
        }
        // Rows line up past a tick's room when one row has a tick, and the
        // menu widens to its widest row.
        let (slot, width) = (menu.slot(), menu.fit(None));
        // Context Menu Select Fix: letting go of the right button chooses.
        let release =
            crate::settings::server_plugins::Plugin::ContextMenuSelectFix.on(&self.cx.layout.prefs);
        // The child of the rows' column the open submenu lines up with.
        let mut children = usize::from(!menu.reactions.is_empty() && menu.item.is_some());
        let mut sub_child = None;
        for (index, entry) in menu.rows.iter().enumerate() {
            if entry.separated && index > 0 {
                rows = rows.push(crate::controls::menu_separator(theme));
                children += 1;
            }
            let lit =
                (menu.lit == Some(index) && menu.sub_lit.is_none()) || menu.sub == Some(index);
            let light = Light::Lit(lit && !entry.disabled);
            let mut item = mouse_area(self.cx.look.context_item(
                self.menu_entry(entry, slot),
                light,
                Message::Menu(Event::Choose(index)),
            ))
            .on_enter(Message::Menu(Event::Light(index)));
            if release {
                item = item.on_right_release(Message::Menu(Event::RightUp(index, false)));
            }
            // An unfolded section's rows sit in under its header.
            rows = rows.push(if entry.inside {
                Element::from(container(item).padding(Padding::ZERO.left(INDENT)))
            } else {
                item.into()
            });
            if menu.sub == Some(index) {
                sub_child = Some(children);
            }
            children += 1;
        }
        let panel: Element<'a, Message> = if menu.rows.is_empty() {
            Space::new().into()
        } else {
            // The frosted background under the panel's see-through ground.
            backcord_iced_kit::widgets::frost::Frost::new(
                [8.0; 4],
                container(rows).width(width).style(menu_panel(theme)),
            )
            .into()
        };
        // Someone's volumes, in a panel of their own over their rows.
        let panel: Element<'a, Message> = match volumes {
            Some(volumes) => column![
                Wrap::new(
                    backcord_iced_kit::widgets::frost::Frost::new(
                        [8.0; 4],
                        container(volumes).width(width).style(menu_panel(theme)),
                    ),
                    Tall(&menu.volumes_tall),
                ),
                panel
            ]
            .spacing(VOLUMES_GAP)
            .into(),
            None => panel,
        };
        // A menu taller than the window scrolls.
        let panel = container(
            scroll_view(panel)
                .id(ROWS)
                .height(Length::Shrink)
                .on_scroll(|viewport| Message::Menu(Event::Scrolled(viewport.absolute_offset().y))),
        )
        .max_height(self.cx.look.window.height - 2.0 * MENU_MARGIN);
        // Another place is another menu, which opens anew.
        let key = motion::key(&(menu.at.x.to_bits(), menu.at.y.to_bits()));
        let panel: Element<'a, Message> = motion::pop(panel, key, Some(menu.at));
        let mut place = Place::new(opaque(panel), menu.at, MENU_MARGIN).anchor(menu.anchor);
        if let (Some(sub), Some(child)) = (menu.sub, sub_child) {
            // Through the frame, the scrollable and the frosted glass under
            // them to the rows.
            let mut path = if menu.volumes.is_some() {
                vec![0, 0, 1, 0, 0]
            } else {
                vec![0, 0, 0, 0]
            };
            path.push(child);
            // The layout's places are the rows' unscrolled ones.
            let lift = PAD + menu.scrolled;
            let rows: Element<'a, Message> =
                motion::pop(self.submenu_view(menu, sub), sub as u64, Some(menu.at));
            // It goes by itself as the pointer leaves its row, the menu open.
            let shut = ghost::Leave::Shut(motion::Kind::Menu);
            let rows = ghost::leaves_apart(rows, "submenu", sub as u64, shut);
            place = place.beside(opaque(rows), path, lift, SUB_GAP);
        }
        Some(place.into())
    }

    /// A menu row as [`App::menu_item`] draws it, with its submenu's
    /// chevron.
    fn menu_entry(self, entry: &'a MenuRow, slot: bool) -> Item<'a> {
        Item {
            label: entry.label.as_ref().into(),
            icon: entry.icon,
            danger: entry.danger,
            slot,
            disabled: entry.disabled,
            subtitle: entry.subtitle.as_deref().map(Into::into),
            check: if entry.submenu.is_empty() {
                entry.check
            } else {
                crate::controls::Check::Submenu
            },
            picture: entry.picture.as_deref().and_then(|url| {
                let size = 2 * crate::controls::ITEM_ICON;
                self.cx.picture(url, size, size, false)
            }),
        }
    }

    /// The open submenu: its rows, beside the row that opened it.
    fn submenu_view(self, menu: &'a Menu, sub: usize) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let entries = &menu.rows[sub].submenu;
        let slot = ticks(entries);
        let mut rows = column![].padding(PAD);
        for (index, entry) in entries.iter().enumerate() {
            if entry.separated && index > 0 {
                rows = rows.push(crate::controls::menu_separator(theme));
            }
            let light = Light::Lit(menu.sub_lit == Some(index) && !entry.disabled);
            let mut item = mouse_area(self.cx.look.context_item(
                self.menu_entry(entry, slot),
                light,
                Message::Menu(Event::SubChoose(index)),
            ))
            .on_enter(Message::Menu(Event::SubLight(index)));
            if crate::settings::server_plugins::Plugin::ContextMenuSelectFix
                .on(&self.cx.layout.prefs)
            {
                item = item.on_right_release(Message::Menu(Event::RightUp(index, true)));
            }
            rows = rows.push(item);
        }
        // A submenu taller than the window scrolls, as the menu does.
        container(
            scroll_view(backcord_iced_kit::widgets::frost::Frost::new(
                [8.0; 4],
                container(rows)
                    .width(menu.fit(Some(sub)))
                    .style(menu_panel(theme)),
            ))
            .id(SUB_ROWS)
            .height(Length::Shrink)
            .on_scroll(|viewport| Message::Menu(Event::SubScrolled(viewport.absolute_offset().y))),
        )
        .max_height(self.cx.look.window.height - 2.0 * MENU_MARGIN)
        .into()
    }
}

/// Whether a row of `rows` has a tick, so that all leave room for one.
fn ticks(rows: &[MenuRow]) -> bool {
    rows.iter()
        .any(|row| row.check == crate::controls::Check::Current)
}

/// How wide a menu of `rows` has to be to show each whole: a row's padding,
/// its icon or tick's room, its words, and its checkbox or chevron, inside
/// the panel's padding.
pub(crate) fn fit(rows: &[MenuRow], slot: bool) -> f32 {
    width_of(
        rows.iter()
            .map(|row| (row, if row.inside { INDENT } else { 0.0 })),
        slot,
    )
}

/// How far an unfolded section's rows sit in.
const INDENT: f32 = 12.0;

/// [`fit`] of rows, each with how far it sits in.
fn width_of<'r>(rows: impl Iterator<Item = (&'r MenuRow, f32)>, slot: bool) -> f32 {
    use crate::controls::{Check, ITEM_ICON};
    use iced::advanced::{
        graphics::text::Paragraph,
        text::{self, LineHeight, Paragraph as _, Shaping, Wrapping},
    };
    let words = |content: &str, size: f32, font| {
        Paragraph::with_text(text::Text {
            content,
            bounds: iced::Size::INFINITE,
            size: size.into(),
            line_height: LineHeight::default(),
            font,
            align_x: text::Alignment::Default,
            align_y: iced::alignment::Vertical::Top,
            shaping: Shaping::Advanced,
            wrapping: Wrapping::None,
        })
        .min_width()
    };
    rows.map(|(row, indent)| {
        let current = row.check == Check::Current;
        let font = if current {
            crate::fonts::BOLD
        } else {
            crate::fonts::MEDIUM
        };
        let label = words(&row.label, 14.0, font);
        let subtitle = row
            .subtitle
            .as_deref()
            .map_or(0.0, |subtitle| words(subtitle, 12.0, crate::fonts::REGULAR));
        let icon = if slot || row.icon.is_some() || current {
            ITEM_ICON as f32 + ROW_GAP
        } else {
            0.0
        };
        let end = match row.check {
            Check::Box(_) => CHECKBOX + ROW_GAP,
            Check::Fold(_) => crate::controls::SUBMENU_ARROW as f32 + ROW_GAP,
            _ if !row.submenu.is_empty() => crate::controls::SUBMENU_ARROW as f32 + ROW_GAP,
            _ => 0.0,
        };
        2.0 * (ROW_PAD + PAD) + indent + icon + label.max(subtitle) + end
    })
    .fold(MENU_NARROWEST, f32::max)
    .ceil()
}

/// The narrowest a menu is, as Discord's.
const MENU_NARROWEST: f32 = 188.0;

/// A row's padding at each side, the gap between its parts, and its
/// checkbox, as [`App::menu_item`] draws them.
const ROW_PAD: f32 = 8.0;
const ROW_GAP: f32 = 8.0;
const CHECKBOX: f32 = 18.0;

/// The next row the keys can light from `from` on (wrapping), `step` at a
/// time, past greyed ones.
fn step(rows: &[MenuRow], from: usize, step: usize) -> Option<usize> {
    let count = rows.len();
    (0..count)
        .map(|offset| (from + offset * step) % count)
        .find(|&index| !rows[index].disabled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lit_row_is_said_with_what_its_set_to() {
        use crate::controls::Check;
        let row = |check| MenuRow {
            check,
            ..MenuRow::plain(MenuAct::Fold, "Mute")
        };
        assert_eq!(row_words(&row(Check::None)), "Mute");
        assert_eq!(row_words(&row(Check::Box(true))), "Mute, switch, on");
        assert_eq!(row_words(&row(Check::Fold(true))), "Mute, list, open");
        let off = MenuRow {
            subtitle: Some("Until 9:00".into()),
            disabled: true,
            ..row(Check::None)
        };
        assert_eq!(row_words(&off), "Mute. Until 9:00. Not available");
    }

    #[test]
    fn a_menu_taller_than_the_window_scrolls_just_to_the_row_lit() {
        assert_eq!(shown_from(0.0, 200.0, 40.0, 80.0), None, "in view");
        assert_eq!(shown_from(0.0, 200.0, 190.0, 226.0), Some(26.0));
        assert_eq!(shown_from(100.0, 200.0, 60.0, 96.0), Some(60.0));
        assert_eq!(shown_from(100.0, 200.0, 0.0, 45.0), Some(0.0), "the top");
    }
}
