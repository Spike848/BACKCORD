//! The window's state and what each message does to it. Its messages are
//! in `message`, what's open over it in `layers`, what it listens to in
//! `subscription`, and the layers the view stacks in `view`.

use std::{sync::Arc, time::Duration};

use backcord_core::application::Action;
use iced::{Point, Size, Task, keyboard, widget::operation};

use crate::{
    after,
    client::Client,
    mfa,
    signin::{self, SignIn},
    theme::Theme,
    themes::Themes,
    video,
};

pub(crate) mod focus;
pub(crate) mod layers;
mod left;
mod message;
mod screens;
mod settle;
mod subscription;
#[cfg(test)]
pub(crate) use subscription::slowmode_over;
pub(crate) mod unhurried;
mod view;
#[cfg(test)]
pub(crate) use view::CHOSEN_FACE;
mod window;

pub use window::{Keep, Window};

pub use self::message::{Message, Messages, batches};

/// What's under the pointer in each part of the window that shows it, by
/// id: set on entering, cleared on leaving ([`point`]).
#[derive(Default)]
pub struct Pointed {
    /// The rail's tile.
    pub rail: Option<String>,
    /// The sidebar's row.
    pub side: Option<String>,
    /// A reaction chip, by its message's item and the reaction's key.
    pub reaction: Option<(String, String)>,
    /// A member list's row.
    pub member: Option<String>,
    /// The timeline's message, by item.
    pub message: Option<Arc<str>>,
    /// A voice message's card, by item.
    pub voice: Option<String>,
    /// A video cell, by `{item}/{index}`.
    pub clip: Option<String>,
    /// Where the Shop's list of cards is scrolled to.
    pub shop: crate::shop::Shelf,
    /// When the Shop's profile effect previews began to play, the cards'
    /// in view and the open details'.
    pub shop_effect: crate::shop::EffectClock,
    /// The full profile's wishlist: where its tiles are scrolled to.
    pub wishlist: crate::profile::wishlist::Shelf,
}

/// How long the backend's events are taken in at a time while something in
/// the window moves: a frame at 240 Hz lasts about 4 ms.
const EVENTS_PART: Duration = Duration::from_millis(2);

/// And while nothing does, as in a start's flood.
const EVENTS_STILL: Duration = Duration::from_millis(50);

/// The wait before the rest are, for the frame between.
const EVENTS_GAP: Duration = Duration::from_millis(1);

/// Nothing has this id: focusing it takes the keys from every field, as a
/// menu or the modal does while it's open.
pub const NOBODY: &str = "nobody";

pub struct App {
    pub client: Client,
    pub window: Size,
    /// The window itself, the tray and what goes on without the window.
    pub shell: crate::shell::Shell,
    /// The title bar's inbox, while open, and a press on it that may move
    /// the window (`window_bar.rs`).
    pub inbox: Option<crate::window_bar::Inbox>,
    /// The channel tabs' Recently Closed, open under the title bar's +.
    pub tabs_popout: bool,
    pub bar_drag: crate::window_bar::Drag,
    /// A look at the releases nobody asked for is under way, whose newer
    /// release a notification tells of (`settings/updates.rs`).
    pub announce_updates: bool,
    /// An update is ready, and finishes once the call is over
    /// (`updates.rs`).
    pub update_waits: bool,
    /// What lives only as long as the window, torn down with it.
    pub win: Window,
    /// What's under the pointer, part by part.
    pub pointed: Pointed,
    /// What the window keeps in `layout.json`: open folders, collapsed
    /// categories.
    pub layout: crate::layout::Layout,
    /// The thread beside's width as its edge was pressed, while it's dragged.
    pub aside_drag: Option<f32>,
    /// The minute now, as the clocks that show minutes read it, and the
    /// timers to the next minute and the next midnight, while armed.
    pub minute: u64,
    /// What the conversation's header shows of the open room.
    pub header: crate::header::Header,
    /// The channel's timeline: its rows, where it's scrolled, the selection.
    pub timeline: crate::timeline::Timeline,
    /// The server rail, the sidebar beside it and the member list.
    pub rail: crate::rail::Rail,
    pub sidebar: crate::sidebar::Sidebar,
    pub roster: crate::members::Roster,
    pub selected: Option<String>,
    /// What the rail, the sidebar, the header and the history's edge were
    /// made from last ([`crate::sync::lists_key`]); none to make them again.
    pub lists_shown: Option<u64>,
    /// What each of them was made from, part by part (`lists_seen.rs`).
    pub lists_seen: crate::lists_seen::ListsSeen,
    /// A server is open, and the open room is in one.
    pub server: bool,
    pub in_server: bool,
    /// Who wrote the forum post that is open ([`looks::post_author`]),
    /// whom the timeline tags OP.
    pub post_author: Option<String>,
    /// The account's card, and whether the pointer is on its names.
    pub account: crate::account::Account,
    /// The Dynamic Island's tab (`island.rs`).
    pub island: crate::island::Island,
    /// Appearance's custom background as made (`backdrop.rs`).
    pub backdrop: crate::backdrop::Backdrop,
    pub account_pointed: bool,
    /// The composer, the edit in its row and the suggestions over them.
    pub composer: crate::composer::Composer,
    /// Files waiting to go and dragged over the window.
    pub uploads: crate::uploads::Uploads,
    /// The keys held with a click: Shift puts a GIF in the composer.
    pub modifiers: keyboard::Modifiers,
    /// The message added to one being forwarded.
    pub forward: crate::forward::Forward,
    /// The confirmation's focused button: Delete (true) or Cancel.
    pub confirm_focus: bool,
    /// Whether a batch of pictures to ask for is due; what was asked for
    /// is the core's to know (`Application::picture_requested`).
    pub asking: bool,
    /// The report of the rows in view that's due, to call off once one goes
    /// sooner.
    pub reporting: Option<iced::task::Handle>,
    /// The message the keyboard is stepping on (`timeline/keys.rs`), by item.
    pub keyed: Option<String>,
    /// What the timeline's voice messages and videos show of their playing.
    pub playback: crate::playback::Playback,
    /// A masked link clicked, while the question before it shows, and
    /// whether its "Trust ... links from now on" is ticked.
    pub leaving: Option<String>,
    pub trust_leaving: bool,
    /// The text formatting panel, while open.
    pub format: Option<crate::format::Open>,
    /// The profiles on screen.
    pub profiles: crate::profile::Profiles,
    /// Where in the window the last press was, for a menu its button opens.
    pub pressed: std::cell::Cell<Point>,
    /// The header's button last pressed, where it is: what it opens opens
    /// from it.
    pub header_spot: std::cell::Cell<iced::Rectangle>,
    /// Where the link last pressed in text is, or the sticker, from the
    /// press (`App::pressed_spot`): an emoji's or sticker's card opens
    /// under it.
    pub link_spot: std::cell::Cell<iced::Rectangle>,
    /// A role's or a mutual server's card, open where it was clicked.
    pub cards: crate::info_cards::Cards,
    /// The friends list's and the requests' own state, and Active Now's
    /// cards while the friends list shows.
    pub friends: crate::friends::Friends,
    pub active_now: Vec<crate::active_now::Card>,
    /// The core's people and lists changes Active Now's cards were made
    /// at, while they show.
    pub active_now_made: Option<(u64, u64)>,
    /// The Reactions window's scroll and pointer.
    pub reactions: crate::reactions::Reactions,
    /// The person dialog's field and tick.
    pub person: crate::person_menu::Dialog,
    /// Video: what [`video::frames`] looks at, and the newest frame of
    /// each camera (by participant id), of the watched stream ("stream:"
    /// and the streamer's id), of this account's screen and of a message's
    /// video, with its size, which `video::Video` draws.
    pub video: Arc<video::Shared>,
    /// The call's own state: what's large, what's open, the corner.
    pub call: crate::call::Call,
    /// The game overlay's window, while a call has it open (`overlay.rs`).
    pub overlay: crate::overlay::Overlay,
    /// The DevTools panel, F12's (`devtools.rs`).
    pub devtools: crate::devtools::DevTools,
    /// Parla con Loquendo's panel, Ctrl+Shift+L's (`tts_panel.rs`).
    pub tts_panel: crate::tts_panel::Panel,
    /// LarpCord's panel, the title bar's pencil's (`larpcord.rs`).
    pub larpcord: crate::larpcord::Panel,
    /// Identity's dialog, the title bar's incognito button's (`identity.rs`).
    pub identity: crate::identity::Panel,
    /// Backy activity's popout, the title bar's clock's (`backy.rs`).
    pub backy_activity: bool,
    /// Safe Mode, the culprit finder's search and whether Keep Awake in
    /// Calls holds the system awake (`sysplus_safe.rs`).
    pub sysplus: crate::sysplus_safe::State,
    /// What the small tools keep while BACKCORD runs (`small_tools.rs`).
    pub small_tools: crate::small_tools::State,
    /// What the image_extras plug-ins keep while BACKCORD runs (`image_extras.rs`).
    pub image_extras: crate::image_extras::State,
    /// Read Later's chat on screen, and how far it was read (`inbox_to_do.rs`).
    pub reading_later: crate::inbox_to_do::Reading,
    /// The drafts deleted in the inbox's To do since BACKCORD started, each
    /// with its room, until Undo puts them back.
    pub deleted_drafts: Vec<(String, String)>,
    /// What the plug-ins of `compose_extras.rs` keep while BACKCORD runs.
    pub compose_extras: crate::compose_extras::State,
    /// What the plug-ins of `reply_extras.rs` keep while BACKCORD runs.
    pub reply_extras: crate::reply_extras::State,
    /// What the integrations keep while BACKCORD runs (`outside_services.rs`).
    pub outside_services: crate::outside_services::State,
    /// What the inspect_tools plug-ins keep while BACKCORD runs (`inspect_tools.rs`).
    pub inspect_tools: crate::inspect_tools::State,
    /// What Soundboard Log and Voice Priority Ducking keep while BACKCORD
    /// runs (`call_extras.rs`).
    pub call_extras: crate::call_extras::State,
    /// What the plug-ins of `sound_extras.rs` keep while BACKCORD runs.
    pub sound_extras: crate::sound_extras::State,
    /// What Break Timer and Bundle Alerts hold, and the inbox's History
    /// (`alert_extras.rs`).
    pub alert_extras: crate::alert_extras::State,
    /// The room Channel Peek looks into (`ways_around.rs`).
    pub ways: crate::ways_around::State,
    /// What the "channel_extras" plug-ins keep while BACKCORD runs (`channel_extras.rs`).
    pub channel_extras: crate::channel_extras::State,
    /// What the look and access plug-ins keep while BACKCORD runs (`look_extras.rs`).
    pub look_extras: crate::look_extras::State,
    /// What the system tools keep while BACKCORD runs (`system_tools.rs`).
    pub system_tools: crate::system_tools::State,
    /// What the call tools keep while BACKCORD runs (`call_tools.rs`).
    pub call_tools: crate::call_tools::State,
    /// What the "fun_extras" plug-ins keep while BACKCORD runs (`fun_extras.rs`).
    pub fun_extras: crate::fun_extras::State,
    /// What the screens' updates asked of the root, and whether they
    /// changed what the window shows: `settle` takes them after each
    /// message.
    pub requests: Vec<crate::ctx::Request>,
    pub dirty: bool,
    /// Whether the message being handled asked for the keys to go
    /// somewhere, for [`App::focus_backstop`].
    focus_asked: bool,
    /// The popups open, and when each opened, for their motion.
    opening: layers::Opening,
    /// Whether Settings tried a camera, and how many times it started or
    /// stopped, when the videos were last placed for it.
    videos_for: (bool, u32),
    /// A server's settings' own state while they're open.
    pub server_screen: crate::slot::Slot<crate::server_settings::Screen>,
    /// What's chosen or typed in the invite, join and channel dialogs.
    pub server_dialogs: crate::server_dialogs::Dialogs,
    /// What's chosen in an event's, gift's or authorization's dialog.
    pub link_dialogs: crate::link_dialogs::LinkDialogs,
    /// Secret Guard's and Confirm Mass Mentions' question (`sendguard.rs`).
    pub sendguard: crate::sendguard::Sendguard,
    /// What the small plug-ins of `chat_extras.rs` keep.
    pub chat_extras: crate::chat_extras::ChatExtras,
    /// Whether Discord heard nobody is using BACKCORD.
    pub away: crate::away::Away,
    pub channel_screen: crate::slot::Slot<crate::channel_settings::Screen>,
    /// The account's popover, and the custom status's dialog's draft.
    pub status: crate::status::Status,
    /// The quick switcher's places and the one Enter goes to.
    pub quick: crate::switcher::Quick,
    pub build: crate::settings::Build,
    /// The keybinds' watcher, and whether the key being handled ends a
    /// push to talk keybind, which types nothing during a call.
    pub keybinds: crate::keybinds::Keybinds,
    pub talk_pressed: bool,
    /// The size the picture viewer opened at.
    pub viewer: crate::image_viewer::Viewed,
    /// View Icons: an avatar, banner or server icon shown large.
    pub icon: Option<crate::icon_viewer::Shown>,
    /// Folder colour's dialog, while a rail folder's is open.
    pub folder_colour: Option<crate::folder_colour::Shown>,
    /// The Favorites' dialog, while it's open.
    pub favorite_dialog: Option<crate::favorite_dialog::Shown>,
    /// Message Logger's log, while its window is open.
    pub message_log: Option<crate::message_log::Shown>,
    /// Keyboard Combos, Discord's list of the shortcuts, while it's open.
    pub combos: bool,
    /// The first steps, while they show after the first sign-in.
    pub first_steps: Option<crate::first_steps::Shown>,
    /// Send Timestamps' dialog, while it's open (`quick_tools.rs`).
    pub stamp: Option<crate::quick_tools::Stamp>,
    /// The server left last, which Ctrl+Alt+Right goes back to from the
    /// DMs.
    pub last_server: Option<String>,
    /// Modify Attachment's dialog, while a waiting file's is open.
    pub modify_attachment: Option<crate::modify_attachment::Shown>,
    /// Where a message too long is cut, while that's being chosen.
    pub split_cuts: Option<crate::split_cuts::Shown>,
    /// A text file whole, from its card, while it's open.
    pub file_view: Option<crate::file_view::Shown>,
    /// Encrypted Messages' dialog, while a chat's is open.
    pub secret_chat: Option<crate::secret_chat::Shown>,
    /// App Lock: shut, or what's typed to open it.
    pub lock: crate::app_lock::Lock,
    /// Anon.li Drop, while it uploads: the conversation whose draft its
    /// link goes in.
    pub anonli_uploading: Option<String>,
    /// External Upload, while it sends: the conversation whose draft its
    /// link goes in.
    pub file_host_uploading: Option<String>,
    /// How far down the App Directory's results are, where Back from an
    /// app's page returns.
    pub app_directory_at: f32,
    /// Link Check's dialog, while it's open.
    pub link_check: Option<crate::link_check::Shown>,
    /// Move People's dialog, while it's open (`crowd.rs`).
    pub crowd: crate::crowd::State,
    /// The look plug-ins' state (`look_plugins.rs`).
    pub look: crate::look_plugins::State,
    /// The state of the plug-ins of `view_extras.rs`.
    pub view_extras: crate::view_extras::State,
    /// Workspaces' and Server Hours' own.
    pub place_tools: crate::place_tools::State,
    /// View Raw's, Decode Base64's or Unit Converter's dialog, while open.
    pub text_tool: Option<crate::text_tools::Shown>,
    /// The "text_extras" plug-ins' dialog, while open (`writing_extras.rs`).
    pub text_extras: crate::writing_extras::State,
    /// View Icons: the large pictures already downloaded ahead, once each.
    pub icons_ahead: std::collections::HashSet<String>,
    /// Stream Proof, while on.
    pub stream_proof: crate::stream_proof::StreamProof,
    /// Per-game settings: the games running, and what one's rule lent.
    pub game_rules: crate::game_rules::Playing,
    /// Floating Notes' notepad.
    pub notes: crate::floating_notes::Notes,
    /// The fun plug-ins' own (`fun.rs`).
    pub fun: crate::fun::Fun,
    /// Free Layout's Arrange mode, while on (`free_layout.rs`).
    pub arranging: bool,
    /// The panels in windows of their own (`panel_windows.rs`).
    pub panels: crate::panel_windows::Panels,
    /// Staff Scanner's watch (`mod_tools.rs`).
    pub scanner: crate::mod_tools::Scanner,
    /// Channel Gallery: open over the window.
    pub gallery_open: bool,
    /// Media Wall's rows, where it's scrolled and the pictures near.
    pub media_wall: crate::media_wall::Wall,
    /// What did I miss's panel, while it's open.
    pub missed: Option<crate::missed::Missed>,
    /// Record My Mic: the microphone being recorded, until stopped.
    pub mic_recording: Option<backcord_core::recorder::Recording>,
    /// The thread beside the channel, while it shows, the last message it
    /// had read, and the side composers' fields (`thread.rs`).
    pub aside: Option<Box<crate::thread::Aside>>,
    pub seen_aside: Option<String>,
    pub drafts: crate::thread::Drafts,
    pub popovers: crate::header_popovers::Popovers,
    pub modal: crate::bot_modal::Shown,
    pub searching: crate::search::Searching,
    /// The forum's form for a post, as typed (`forum.rs`).
    pub forum_post: crate::forum::Post,
    /// The colours every part of the window paints with, and the themes
    /// the data folder offers.
    pub theme: Theme,
    /// The theme as chosen, before a custom background makes its grounds
    /// see-through; see `crate::backdrop::see_through`.
    pub theme_solid: Theme,
    /// Whether views now take `theme_solid`: set as `view` builds what
    /// opens over the window's own parts.
    pub solid_look: std::cell::Cell<bool>,
    /// The theme what opens over the window draws with: the solid one,
    /// its grounds as see-through as Appearance's menu opacity says.
    pub theme_over: Theme,
    /// The theme's drag under way, if a slider or a pad moves it.
    pub theme_moved: Option<view::ThemeMoved>,
    /// The theme's turn by the hour or with Windows, under its veil.
    pub theme_veil: Option<view::ThemeVeil>,
    /// Reading mode's turn under its veil, and its zoom.
    pub reading: crate::reading::State,
    pub themes: Themes,
    /// The sign-in screen's fields; the listeners of the backend's events
    /// and of linking's progress, which stop when dropped.
    pub sign_in: SignIn,
    pub backend_events: Option<iced::task::Handle>,
    /// Counts the backends followed: a backend's events that end after
    /// another started (switching accounts) don't stop the new one.
    pub backend_generation: u64,
    /// Its account was left (switched, signed out): what it still says of
    /// it isn't taken in (`App::take_in`).
    pub backend_left: bool,
    /// The backend's events not taken in yet, each with which backend it's
    /// from, and whether [`Message::MoreEvents`] is on its way for them.
    pub events_left: std::collections::VecDeque<(u64, backcord_core::chat::Event)>,
    events_due: bool,
    pub linking: Option<iced::task::Handle>,
    /// The QR code's linking's listener, beside the form's.
    pub linking_qr: Option<iced::task::Handle>,
    /// A username check's listener, beside the register form's sending.
    pub username_check: Option<iced::task::Handle>,
    pub mfa: mfa::Mfa,
}

impl App {
    /// What views read besides their own state.
    /// The theme, icons and room the kit draws with.
    pub fn look(&self) -> crate::look::Look<'_> {
        crate::look::Look {
            theme: if self.solid_look.get() {
                &self.theme_over
            } else {
                &self.theme
            },
            icons: &self.win.icons,
            window: self.window,
            neon: 0,
            neon_tint: None,
        }
    }

    pub fn new(client: Client, size: (u32, u32)) -> (Self, Task<Message>) {
        // No test reaches the speakers or the microphone.
        #[cfg(test)]
        backcord_core::silence_audio();
        let (width, height) = (size.0 as f32, size.1 as f32);
        let mut layout = crate::chatwin::layout(crate::layout::Layout::open(
            client.root(),
            &crate::build().version,
        ));
        // Every label after this reads in the language Language chose.
        crate::settings::show_language(crate::settings::language(&layout.prefs));
        // Before the theme's made: its contrast and saturation are here.
        crate::access::apply(&layout.prefs);
        let themes = Themes::read(&layout);
        let theme = themes.shown();
        backcord_iced_kit::style::set_shade(theme.dim);
        let (fitter, fitted) = crate::pictures::Fitter::new();
        let mut client = client;
        for action in layout.actions() {
            client.dispatch(action);
        }
        layout.remember(&mut client.app);
        // How calls send and play, as Voice's settings keep it; message
        // times on the clock Messages chose; the games named by hand.
        layout.voice.apply();
        // A chat window has no call of its own.
        if !crate::chatwin::is_child() {
            backcord_core::attenuation::keep_in(client.root());
        }
        backcord_core::sounds::silence(layout.prefs.disable_all_sounds);
        layout.clips.apply();
        layout.prefs.apply_clock();
        backcord_iced_kit::style::set_glow(layout.prefs.ring_glow());
        // Corner roundness only when kept: the renderers start at the
        // default, and a window opened beside one drawing at its own (as
        // the tests open them) leaves it be.
        if let Some(corners) = layout.prefs.corners {
            crate::set_corners(u32::from(corners));
        }
        if let Some(round) = layout.prefs.round {
            crate::set_rounds(u32::from(round));
        }
        backcord_iced_kit::widgets::motion::set_phoenix(
            layout.prefs.phoenix_animations.unwrap_or(true),
        );
        backcord_iced_kit::widgets::motion::set_menus(layout.prefs.menu_motion.unwrap_or(true));
        backcord_iced_kit::widgets::motion::set_speed(
            backcord_iced_kit::widgets::motion::Speed::at(layout.prefs.motion_speed),
        );
        backcord_core::backcord_discord::message::set_smaller_previews(
            layout.prefs.smaller_previews.unwrap_or(false),
        );
        if layout.prefs.detailed_logs == Some(true) {
            backcord_core::logging::set_detailed(true);
        }
        backcord_core::discord::set_custom_games(&layout.prefs.game_executables);
        backcord_core::discord::allow_discord_pages(layout.prefs.discord_pages.unwrap_or(true));
        backcord_core::discord::set_inviters(layout.prefs.rpc_inviters.keys().cloned());
        client.share_typing = layout.prefs.share_typing.unwrap_or(false);
        backcord_core::extras::set_message_logger(layout.prefs.message_logger.unwrap_or(true));
        backcord_core::extras::set_split_long(layout.prefs.split_long_messages.unwrap_or(true));
        backcord_core::security::set_strip_invisible(layout.prefs.invisible_chars.unwrap_or(false));
        backcord_core::security::set_file_warnings(layout.prefs.suspicious_files.unwrap_or(true));
        // Before any client is built: the request firewall hooks them as
        // they are.
        crate::hardening::apply(&layout.prefs);
        backcord_core::security::set_strip_metadata(layout.prefs.strip_metadata.unwrap_or(false));
        backcord_core::security::set_anonymous_names(layout.prefs.anonymous_names.unwrap_or(false));
        backcord_core::security::set_scam_links(layout.prefs.scam_links.unwrap_or(true));
        backcord_core::security::set_opsec(layout.prefs.opsec.unwrap_or(false));
        backcord_core::security::set_clean_delete(layout.prefs.clean_delete.unwrap_or(true));
        crate::settings::apply_av(&layout.prefs);
        crate::settings::apply_local_decoration(&layout.prefs);
        crate::larpcord::apply(&layout.prefs, false);
        crate::settings::timed_messages(&layout.prefs);
        crate::settings::apply_composing(&layout.prefs);
        crate::settings::apply_compose_plus(&layout.prefs);
        crate::settings::chat_extras_page::apply(&layout.prefs);
        crate::settings::apply_quick_tools(&layout.prefs);
        crate::settings::apply_profile_plugins(&layout.prefs);
        crate::settings::people_plus::apply(&layout.prefs);
        crate::settings::localedit::apply(&layout.prefs);
        crate::settings::apply_server_plugins(&layout.prefs);
        crate::settings::call_rules_page::apply(&layout.prefs);
        crate::settings::sound_extras_page::apply(&layout.prefs);
        crate::settings::alert_extras_page::apply(&layout.prefs);
        crate::settings::web_extras_page::apply(&mut layout.prefs);
        backcord_core::extras::set_account_windows(layout.prefs.account_windows.unwrap_or(false));
        backcord_core::extras::set_reveal_links(layout.prefs.reveal_links.unwrap_or(false));
        crate::highlight::set_on(layout.prefs.code_colours.unwrap_or(true));
        crate::markdown::set_tables(layout.prefs.markdown_tables.unwrap_or(true));
        backcord_core::extras::set_long_as_file(layout.prefs.long_as_file.unwrap_or(false));
        backcord_core::extras::set_stream_peek(layout.prefs.stream_peek.unwrap_or(false));
        backcord_core::extras::set_quote_image(layout.prefs.quote_image.unwrap_or(false));
        backcord_core::extras::set_search_here(layout.prefs.search_here.unwrap_or(false));
        backcord_core::extras::set_search_files_here(
            layout.prefs.search_files_here.unwrap_or(false),
        );
        backcord_core::extras::set_pin_for_me(layout.prefs.pin_for_me.unwrap_or(false));
        backcord_core::extras::set_bookmark_folders(layout.prefs.bookmark_folders.unwrap_or(false));
        backcord_core::extras::set_role_colors_everywhere(
            layout.prefs.role_colors_everywhere.unwrap_or(false),
        );
        backcord_core::security::set_encrypted_archives(
            layout.prefs.encrypted_archives.unwrap_or(false),
        );
        backcord_core::security::set_private_bookmarks(
            layout.prefs.private_bookmarks.unwrap_or(false),
        );
        backcord_core::security::set_encrypted_messages(
            layout.prefs.encrypted_messages.unwrap_or(false),
        );
        backcord_core::extras::set_send_queue(layout.prefs.send_queue.unwrap_or(true));
        backcord_core::extras::set_original_images(layout.prefs.original_images.unwrap_or(true));
        backcord_core::data_saver::set(layout.prefs.data_saver.unwrap_or(false));
        crate::data_use::start(client.root(), layout.prefs.data_month.clone());
        // One file for the main window alone, and none in the tests, which
        // make many windows in one process.
        if !cfg!(test) && !crate::chatwin::is_child() {
            backcord_core::backcord_discord::changes::start(client.root());
        }
        // Only where `run` said what keeps them.
        backcord_core::slow_frames::set_on(layout.prefs.slow_frames.unwrap_or(false));
        backcord_core::extras::set_reverse_image_search(
            layout.prefs.reverse_image_search.unwrap_or(false),
        );
        backcord_core::extras::set_save_all_attachments(
            layout.prefs.save_all_attachments.unwrap_or(true),
        );
        backcord_core::extras::set_zip_preview(layout.prefs.zip_preview.unwrap_or(true));
        backcord_core::extras::set_pdf_preview(layout.prefs.pdf_preview.unwrap_or(true));
        crate::image_extras::apply(&layout.prefs);
        backcord_core::extras::set_link_check(layout.prefs.link_check.unwrap_or(true));
        backcord_core::extras::set_picture_in_picture(
            layout.prefs.picture_in_picture.unwrap_or(true),
        );
        backcord_core::extras::set_split_files(layout.prefs.split_files.unwrap_or(false));
        backcord_core::extras::set_message_preview(layout.prefs.message_preview.unwrap_or(true));
        backcord_core::extras::set_voice_narrator(layout.prefs.voice_narrator.unwrap_or(false));
        crate::chatwin::start_plugins(client.root());
        backcord_core::extras::hand_timed(crate::chatwin::hand_timed);
        backcord_core::extras::set_voice_stats(layout.prefs.voice_stats.unwrap_or(false));
        backcord_core::extras::set_auto_zip(
            layout.prefs.auto_zip.unwrap_or(false),
            layout
                .prefs
                .auto_zip_types
                .as_deref()
                .unwrap_or(backcord_core::extras::AUTO_ZIP_DEFAULT),
        );
        backcord_core::extras::set_log_own(layout.prefs.message_logger_own.unwrap_or(true));
        backcord_core::extras::set_anti_antilog(layout.prefs.anti_antilog.unwrap_or(false));
        crate::message_log::apply(&layout.prefs);
        crate::backy::apply(&layout.prefs);
        crate::settings::relationship_notifier(&layout.prefs);
        crate::questify::start(&mut client, &layout.prefs);
        if layout.prefs.badge_farmer == Some(true) {
            client.dispatch(backcord_core::application::Action::BadgeFarm(
                backcord_core::application::FarmInput::Enable(true),
            ));
        }
        crate::settings::notify_rules(&layout.prefs);
        crate::mute_topics::apply(&layout.prefs);
        crate::settings::fake_nitro(&layout.prefs);
        backcord_core::extras::set_keep_nickname(layout.prefs.keep_nickname.unwrap_or(false));
        backcord_core::extras::set_new_server_settings(layout.prefs.new_servers);
        backcord_core::room::set_on(layout.prefs.room_mode.unwrap_or(false));
        crate::settings::auto_delete(&layout.prefs);
        crate::settings::auto_bump(&layout.prefs);
        crate::settings::custom_activity(&layout.prefs);
        crate::settings::music_presence(&layout.prefs);
        crate::settings::ignored_activities(&layout.prefs);
        crate::rail::read_home_icon_ahead(&layout.prefs);
        // The proxy, VLESS Tunnel and encrypted DNS, before anything connects.
        let way = crate::tunnel::begin(client.root(), &mut layout.prefs, client.state().preview);
        // Bot Manager's bots that start with BACKCORD (`developer_tools.rs`); with VLESS
        // Tunnel opening, once it has.
        if !way.opens() {
            crate::developer_tools::start(client.root(), &layout.prefs, client.state().preview);
        }
        // Voice Relay and Microphone VST Plugins (`call_tools.rs`).
        crate::call_tools::start(client.root(), &layout.prefs);
        // Share Permissions: the uses its grants had before a restart, and
        // word of those that do nothing (`settings/pages/risky_plugins.rs`).
        if !client.state().preview && !crate::chatwin::is_child() {
            backcord_core::backcord_discord::service::automate::keep_share_uses(
                client.root().join("share-uses.json"),
            );
            if let Some(notice) = crate::settings::idle_shares_notice(&layout.prefs) {
                client.dispatch(backcord_core::application::Action::Notice(
                    notice.to_owned(),
                ));
            }
        }
        backcord_core::push_to_talk::set_ignore_required(
            layout.prefs.no_push_to_talk.unwrap_or(true),
        );
        // The platform Emulate Platforms says, before Discord connects.
        crate::settings::emulate_platform(&layout.prefs);
        // The restored account, being read meanwhile, may connect: with VLESS
        // Tunnel on, once it's open.
        let connects = way.go(client.root(), client.state().preview);
        // Custom Icons: the preset before anything is drawn, and the
        // pictures, read meanwhile.
        crate::icon_skins::apply_pack(&layout.prefs);
        let icons = crate::icon_skins::apply(client.root(), &layout.prefs.custom_icons);
        // The window opens at its size in the desktop's pixels whatever the
        // zoom, and its layout gets fewer.
        // The system's text size until a zoom is chosen here.
        let zoom = layout
            .zoom
            .map_or_else(crate::access::system_zoom, |level| {
                backcord_core::zoom::saved(Some(level))
            });
        let navigation = crate::conversation::navigation(&layout);
        let shell = crate::shell::Shell {
            zoom,
            own_title_bar: crate::window_bar::own(layout.system_title_bar),
            frame: Size::new(width / zoom, height / zoom),
            ..Default::default()
        };
        let mut app = Self {
            client,
            window: Size::new(width, height),
            shell,
            inbox: None,
            tabs_popout: false,
            bar_drag: Default::default(),
            announce_updates: false,
            update_waits: false,
            win: Window::new(crate::pictures::Pictures::new(fitter)),
            pointed: Pointed::default(),
            layout,
            aside_drag: None,
            minute: backcord_core::clock::now_ms() / 1000 / 60 * 60,
            header: Default::default(),
            timeline: crate::timeline::Timeline::new(height, width - navigation),
            rail: crate::rail::Rail::new(height),
            sidebar: crate::sidebar::Sidebar::new(height),
            roster: crate::members::Roster::new(height),
            selected: None,
            lists_shown: None,
            lists_seen: Default::default(),
            server: false,
            in_server: false,
            post_author: None,
            account: Default::default(),
            island: Default::default(),
            backdrop: Default::default(),
            account_pointed: false,
            composer: Default::default(),
            uploads: Default::default(),
            modifiers: keyboard::Modifiers::default(),
            forward: Default::default(),
            confirm_focus: true,
            asking: false,
            reporting: None,
            keyed: None,
            playback: Default::default(),
            leaving: None,
            trust_leaving: false,
            format: None,
            profiles: Default::default(),
            pressed: Default::default(),
            link_spot: Default::default(),
            header_spot: Default::default(),
            cards: Default::default(),
            friends: Default::default(),
            active_now: Vec::new(),
            active_now_made: None,
            reactions: Default::default(),
            person: Default::default(),
            video: Default::default(),
            call: Default::default(),
            overlay: Default::default(),
            devtools: Default::default(),
            tts_panel: Default::default(),
            larpcord: Default::default(),
            identity: Default::default(),
            backy_activity: false,
            sysplus: Default::default(),
            text_extras: Default::default(),
            small_tools: Default::default(),
            image_extras: Default::default(),
            reading_later: Default::default(),
            deleted_drafts: Vec::new(),
            compose_extras: Default::default(),
            reply_extras: Default::default(),
            outside_services: Default::default(),
            inspect_tools: Default::default(),
            call_extras: Default::default(),
            sound_extras: Default::default(),
            alert_extras: Default::default(),
            ways: Default::default(),
            channel_extras: Default::default(),
            look_extras: Default::default(),
            system_tools: Default::default(),
            call_tools: Default::default(),
            fun_extras: Default::default(),
            requests: Vec::new(),
            dirty: false,
            focus_asked: false,
            opening: Default::default(),
            videos_for: (false, 0),
            server_screen: Default::default(),
            server_dialogs: Default::default(),
            link_dialogs: Default::default(),
            sendguard: Default::default(),
            chat_extras: Default::default(),
            away: Default::default(),
            channel_screen: Default::default(),
            status: Default::default(),
            quick: Default::default(),
            build: crate::build(),
            keybinds: Default::default(),
            talk_pressed: false,
            viewer: Default::default(),
            icon: None,
            folder_colour: None,
            favorite_dialog: None,
            message_log: None,
            combos: false,
            first_steps: None,
            stamp: None,
            last_server: None,
            modify_attachment: None,
            split_cuts: None,
            file_view: None,
            secret_chat: None,
            lock: Default::default(),
            anonli_uploading: None,
            file_host_uploading: None,
            app_directory_at: 0.0,
            link_check: None,
            crowd: Default::default(),
            look: Default::default(),
            view_extras: Default::default(),
            place_tools: Default::default(),
            text_tool: None,
            stream_proof: Default::default(),
            game_rules: Default::default(),
            notes: Default::default(),
            fun: Default::default(),
            arranging: false,
            panels: Default::default(),
            scanner: Default::default(),
            gallery_open: false,
            media_wall: crate::media_wall::Wall::default(),
            missed: None,
            mic_recording: None,
            icons_ahead: Default::default(),
            aside: None,
            seen_aside: None,
            drafts: Default::default(),
            popovers: Default::default(),
            modal: Default::default(),
            searching: Default::default(),
            forum_post: Default::default(),
            theme_solid: theme.clone(),
            solid_look: Default::default(),
            theme_over: theme.clone(),
            theme_moved: None,
            theme_veil: None,
            reading: Default::default(),
            theme,
            themes,
            sign_in: SignIn::default(),
            backend_events: None,
            backend_generation: 0,
            backend_left: false,
            events_left: Default::default(),
            events_due: false,
            linking: None,
            linking_qr: None,
            username_check: None,
            mfa: mfa::Mfa::default(),
        };
        app.roster.hidden = app.layout.members_hidden;
        app.take_look();
        crate::window_bar::fit_window(&mut app);
        let _ = app.follow_popups();
        let talk = crate::keybinds::watch_keybinds(&mut app);
        if app.layout.voice.noise_suppression != backcord_core::noise::Suppressor::Off {
            app.call.noise_last = app.layout.voice.noise_suppression;
        }
        // Started on a saved account: see `SignIn::starting`.
        app.sign_in.starting = !crate::signin::workspace(&app) && app.client.state().busy;
        if app.sign_in.starting {
            app.sign_in.tip = crate::loading_tips::seed();
        }
        let frames = Task::batch([
            video::follow(app.video.clone(), Message::Frames),
            crate::call::lights::follow(|| Message::Call(crate::call::Event::Speakers)),
            crate::window_bar::follow_readings(|| Message::Island(crate::island::Event::Tick)),
            Task::run(message::fitted(fitted), Message::Fitted),
        ]);
        crate::colour_theme::start(&mut app);
        // App Lock: with a password, BACKCORD starts locked. Before the first
        // sync, which may open chat windows again: they'd be told it's open.
        // An account's window may go by the main one's.
        crate::account_lock::start(&mut app);
        if !crate::chatwin::is_child() {
            let own = app.client.root().to_owned();
            let main = backcord_core::app_lock_file::main_of(&own)
                .unwrap_or(&own)
                .to_owned();
            backcord_core::backcord_discord::presence_editor::set_folders(own, main);
        }
        let lock = crate::app_lock::shut(&mut app);
        if app.lock.locked {
            crate::account_lock::tell(&app, crate::account_lock::Told::Lock);
        }
        let sync = app.sync();
        // The sign-in screen's first field takes the keys.
        let focus = if crate::signin::workspace(&app) {
            Task::none()
        } else if signin::MATRIX {
            operation::focus(signin::USERNAME)
        } else {
            Task::none()
        };
        let away = crate::away::watch_away();
        let backdrop = crate::backdrop::start(&mut app);
        (
            app,
            Task::batch([
                sync, frames, focus, away, talk, backdrop, lock, icons, connects,
            ]),
        )
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        let (kind, start) = (message.name(), std::time::Instant::now());
        crate::hangs::takes(&message);
        let task = self.take_message(message);
        crate::call::stage::follow_chat(self);
        crate::hangs::follow(self);
        crate::perf::handled(kind, start.elapsed());
        task
    }

    fn take_message(&mut self, message: Message) -> Task<Message> {
        // What's on top, only while the backstop's log is read.
        let top = tracing::enabled!(tracing::Level::DEBUG).then(|| self.layers().next());
        self.focus_asked = false;
        // How far a video got while its bar was hidden, before it's used.
        if let Some(at) = self.video.unsaid() {
            self.playback.clip_time = Some(at);
        }
        crate::timeline::keys::follow_press(self);
        let fits = crate::timeline::scroll::take_fit(self);
        let began = crate::panel_windows::begins(self, &message);
        let task = self.handle_message(message);
        let task = Task::batch([
            fits,
            task,
            self.settle(),
            crate::call::fit_screen(self),
            crate::backdrop::follow_layers(self),
            self.follow_covered(),
        ]);
        let task = crate::panel_windows::ends(self, began, task);
        crate::timeline::selection::forget_gone_bio(self);
        if let Some(top) = top {
            self.focus_backstop(top);
        }
        crate::first_steps::follow(self);
        let popups = self.follow_popups();
        let keys = self.follow_keys(popups);
        crate::web_video::follow(self);
        self.video.show_bar(crate::playback::bar_shown(self));
        let unseen = self.shell.unseen && !self.others_show();
        self.video.set_unseen(unseen);
        crate::call::lights::set_unseen(unseen);
        unhurried::set_seen(
            !unhurried::looked_at(self),
            crate::panel_windows::members_listed(self),
        );
        // The bar comes and goes with full screen, and the room under it
        // with it.
        crate::window_bar::fit_window(self);
        self.follow_shown();
        Task::batch([
            task,
            crate::shop::follow(self),
            crate::profile::wishlist::follow(self),
            crate::profile::resume_effects(self),
            keys,
        ])
    }

    /// Takes in what the `generation`th backend sent. Its answers still on
    /// the way as the account is switched or signed out are the last
    /// account's (its email, how it pays, its people): the next one's
    /// window never shows them.
    pub(crate) fn take_in(&mut self, generation: u64, events: Vec<backcord_core::chat::Event>) {
        self.events_left
            .extend(events.into_iter().map(|event| (generation, event)));
        self.take_left(|| false);
    }

    /// Takes in the events waiting for a small part of a frame while
    /// something moves, and shows them; the rest a frame later.
    fn take_part(&mut self) -> Task<Message> {
        let part = if self.window_shows() && crate::perf::moving() {
            EVENTS_PART
        } else {
            EVENTS_STILL
        };
        let started = std::time::Instant::now();
        self.take_left(|| started.elapsed() >= part);
        let follow = self.follow_stream();
        let mut tasks = vec![self.sync(), follow];
        if !self.events_left.is_empty() && !self.events_due {
            self.events_due = true;
            tasks.push(after(EVENTS_GAP, Message::MoreEvents));
        }
        Task::batch(tasks)
    }

    /// Takes in the events waiting, in the order they came, until `spent`,
    /// asked after each, says to stop.
    pub(crate) fn take_left(&mut self, mut spent: impl FnMut() -> bool) {
        use backcord_core::chat::Event;
        let current = self.backend_generation;
        let coming = self
            .events_left
            .iter()
            .filter(|(generation, event)| {
                *generation == current && matches!(event, Event::Picture { .. })
            })
            .count();
        if coming > 0 && self.client.app.pictures_crowded(coming) {
            let shown = self.pictures_shown(false);
            self.client.app.window_shows(shown);
        }
        while let Some((generation, event)) = self.events_left.pop_front() {
            if generation != current {
                continue;
            }
            // Why it ended, and the logins this device keeps, are nobody's.
            let nobodys = matches!(
                event,
                Event::Error(_) | Event::SavedAccounts(_) | Event::SignedOutAccounts(_)
            );
            if self.backend_left && !nobodys {
                continue;
            }
            // Without Matrix, Discord's account is all the backend had: the
            // next one linked starts another.
            let leaves = matches!(event, Event::AccountSwitched { .. } | Event::LoggedOut)
                || (!cfg!(feature = "matrix") && matches!(event, Event::DiscordUnlinked));
            let signed_out = matches!(event, Event::LoggedOut | Event::DiscordUnlinked);
            let state = self.client.state();
            if signed_out
                && state.sign_out_deletes
                && let Some(id) = state.discord_user.clone()
            {
                crate::voice_note::forget_of(self, &id);
            }
            self.client.apply(event);
            if signed_out {
                // Here too: with Matrix, unlinking Discord isn't leaving.
                backcord_core::gif_files::forget();
                crate::chatwin::signed_out(self.client.root());
            }
            if leaves {
                self.backend_left = true;
                self.account_left();
                // What told of the account left names its people, and its
                // buttons would answer them as the next one.
                self.client.take_alerts();
                self.shell.notified.clear();
                self.shell.rung.clear();
                self.shell.invited = None;
                self.shell.notices.clear();
                if let Some(notifier) = &self.shell.notifier {
                    notifier.clear();
                }
            }
            if spent() {
                break;
            }
        }
    }

    fn handle_message(&mut self, message: Message) -> Task<Message> {
        // App Lock: what a person asks for waits for the password.
        if self.lock.locked && crate::app_lock::refuses(&message) {
            return Task::none();
        }
        crate::timeline::scroll::take_found(self);
        crate::thread::take_aside_found(self);
        match message {
            Message::Events(generation, batch) => {
                let events = std::mem::take(&mut *batch.lock().expect("event batch"));
                self.events_left
                    .extend(events.into_iter().map(|event| (generation, event)));
                self.take_part()
            }
            Message::MoreEvents => {
                self.events_due = false;
                self.take_part()
            }
            Message::Stopped(generation) => {
                // The end of a backend another has replaced since.
                if generation != self.backend_generation {
                    return Task::none();
                }
                // What it said last, if a batch left some.
                self.take_in(generation, Vec::new());
                self.client.stopped();
                self.backend_events = None;
                self.sync()
            }
            Message::Linking(step) => {
                self.client.linking(step);
                self.sync()
            }
            Message::LinkingQr(step) => {
                self.client.linking_qr(step);
                self.sync()
            }
            Message::LinkingEnded { qr, generation } => {
                if self.client.link_generation(qr) != generation {
                    return Task::none();
                }
                self.client
                    .dispatch(backcord_core::application::Action::DiscordLinkEnded { qr });
                self.sync()
            }
            Message::SignIn(event) => {
                let mut cx = crate::ctx::cx!(self);
                self.sign_in.update(event, &mut cx)
            }
            Message::Mfa(event) => {
                let mut cx = crate::ctx::cx!(self);
                self.mfa.update(event, &mut cx)
            }
            Message::Control(command) => crate::control_file::control(self, &command),
            Message::Timeline(event) => crate::timeline::update(self, event),
            Message::DismissNotice => crate::banners::dismiss_notice(self),
            Message::RequiredAction(required) => crate::banners::required_action(self, required),
            Message::StopPaced(kind) => {
                self.client.dispatch(Action::StopPaced(kind));
                self.sync()
            }
            Message::WaitForSpot(wait) => {
                self.client.dispatch(Action::WaitForSpot(wait));
                self.sync()
            }
            Message::AgeGate(event) => crate::age_gate::update(self, event),
            Message::NetworkSignIn => {
                crate::banners::network_sign_in();
                Task::none()
            }
            Message::StopViewingAs => {
                self.client.dispatch(Action::StopViewingAs);
                self.sync()
            }
            Message::DevTools(event) => crate::devtools::update(self, event),
            Message::TtsPanel(event) => crate::tts_panel::update(self, event),
            Message::LarpCord(event) => crate::larpcord::update(self, event),
            Message::Identity(event) => crate::identity::update(self, event),
            Message::HenchProfile(event) => crate::henchman_profile::update(self, event),
            Message::Backy(event) => crate::backy::popout(self, event),
            Message::Hardening(event) => crate::hardening::global(self, event),
            Message::SysplusSafe(event) => crate::sysplus_safe::update(self, event),
            Message::Tunnel(event) => crate::tunnel::update(self, event),
            Message::ChatWin(event) => crate::chatwin::update(self, event),
            // Where the window was pressed: a link in a list knows its place
            // in the list alone, far below the window once it's scrolled.
            Message::Link(link, _) => {
                let at = self.pressed.get();
                crate::links::follow_link(self, &link, at)
            }
            Message::Members(event) => crate::members::update(self, event),
            Message::Rail(event) => crate::rail::update(self, event),
            Message::Questify(event) => crate::questify::update(self, event),
            Message::Side(event) => crate::sidebar::update(self, event),
            Message::Arrange(event) => crate::arrange::update(self, event),
            Message::Account(event) => crate::account::update(self, event),
            Message::Minute => crate::timeline::clocks::minute_turned(self),
            Message::Day => crate::timeline::clocks::day_turned(self),
            Message::Write(event) => crate::composer::update(self, event),
            Message::Sendguard(event) => crate::sendguard::update(self, event),
            Message::ChatExtras(event) => crate::chat_extras::update(self, event),
            Message::Format(event) => crate::format::update(self, event),
            Message::OpenPicker(target, tab) => crate::picker::open_picker(self, target, tab),
            Message::Picker(event) => crate::picker::picker_event(self, event),
            Message::Forward(event) => {
                // Secret Guard looks in the message added before it goes.
                if matches!(event, crate::forward::Event::Send)
                    && let Some(asks) = crate::sendguard::gate(
                        self,
                        crate::sendguard::Target::Forward,
                        Default::default(),
                    )
                {
                    return asks;
                }
                let mut cx = crate::ctx::cx!(self);
                self.forward.update(event, &mut cx)
            }
            Message::Select(select) => {
                crate::timeline::selection::select(self, select);
                Task::none()
            }
            Message::SelectEnd => {
                crate::timeline::selection::select_end(self);
                Task::none()
            }
            Message::SelectClear => {
                self.timeline.selection = None;
                self.timeline.selecting = false;
                Task::none()
            }
            Message::Menu(event) => crate::menus::update(self, event),
            Message::PanelWindow(event) => crate::panel_windows::update(self, event),
            // Its window is noted by now (`panel_windows::begins`).
            Message::InPanel(_, message) => self.handle_message(*message),
            Message::PersonMenu(user, at) => {
                if let Some(task) = crate::picks::open_if_picked(self, &user, at) {
                    return task;
                }
                crate::person_menu::open_person_menu(
                    self,
                    &user,
                    at,
                    crate::person_menu::CONTEXT_MENU,
                )
            }
            Message::Person(event) => {
                let mut cx = crate::ctx::cx!(self);
                self.person.update(event, &mut cx)
            }
            Message::Dialog(event) => crate::dialogs::update(self, event),
            Message::Key(key, modifiers) => self.key(key, modifiers),
            Message::Pressed(key, modifiers, physical, text) => {
                crate::ways_around::pressed(self, &key);
                self.talk_pressed = crate::keybinds::is_talk_key(self, physical);
                // A shortcut's letter, where the layout has no Latin ones
                // (Cyrillic, Greek, Thai), is the key's in a layout that does.
                let key = match key.to_latin(physical) {
                    Some(letter) if modifiers.command() || modifiers.alt() => {
                        keyboard::Key::Character(letter.to_string().into())
                    }
                    _ => key,
                };
                let task = self.key_writing(key, modifiers, text.as_deref());
                self.talk_pressed = false;
                task
            }
            Message::Modifiers(modifiers) => {
                self.modifiers = modifiers;
                crate::ways_around::follow(self)
            }
            Message::FontsLoaded => Task::none(),
            Message::Nothing => Task::none(),
            // The window's next frame, which follows, presses there.
            Message::MenuKey(at) => {
                backcord_iced_kit::widgets::press::ask_menu(at);
                Task::none()
            }
            Message::LinkKey(at) => {
                backcord_iced_kit::widgets::press::ask_press(at);
                Task::none()
            }
            Message::Bell => {
                // Under the bell, 6 px down.
                let at = crate::header_popovers::header_button(self)
                    .map_or(self.pressed.get(), |bell| {
                        Point::new(bell.x, bell.y + bell.height + 6.0)
                    });
                crate::place_menus::open_bell(self, at)
            }
            Message::AskPictures => self.ask_now(),
            Message::Report => {
                self.reporting = None;
                self.report()
            }
            Message::Fitted(copies) => {
                let mut fitter = self.win.pictures.fitter.borrow_mut();
                for fitted in copies {
                    fitter.made(fitted);
                }
                Task::none()
            }
            Message::Poll(event) => crate::polls::update(self, event),
            Message::Translate(event) => crate::translate::update(self, event),
            Message::Voice(event) => crate::playback::voice_event(self, event),
            Message::Clip(clip) => crate::playback::clip_event(self, clip),
            Message::WebVideo(event) => crate::web_video::update(self, event),
            Message::Image(event) => self.image_event(event),
            Message::Icon(event) => self.icon_event(event),
            Message::FolderColour(event) => self.folder_colour_event(event),
            Message::FavoriteDialog(event) => crate::favorite_dialog::update(self, event),
            Message::Logger(event) => crate::message_log::update(self, event),
            Message::Shortcut(shortcut) => self.shortcut(shortcut),
            Message::Combos(open) => {
                self.combos = open;
                Task::none()
            }
            Message::FirstSteps(event) => crate::first_steps::update(self, event),
            Message::ModifyAttachment(event) => crate::modify_attachment::update(self, event),
            Message::SplitCuts(event) => crate::split_cuts::update(self, event),
            Message::Reading(event) => crate::reading::update(self, event),
            Message::FileView(event) => crate::file_view::update(self, event),
            Message::SecretChat(event) => crate::secret_chat::update(self, event),
            Message::AppLock(event) => crate::app_lock::update(self, event),
            Message::AnonLi(event) => crate::anonli::update(self, event),
            Message::FileHost(event) => crate::file_hosts::update(self, event),
            Message::LinkCheck(event) => crate::link_check::update(self, event),
            Message::Crowd(event) => crate::crowd::update(self, event),
            Message::Look(event) => crate::look_plugins::update(self, event),
            Message::TextTool(event) => crate::text_tools::update(self, event),
            Message::StatusCycler(event) => crate::status_cycler::update(self, event),
            Message::RiskyTick => crate::risky_tick::tick(self),
            Message::AutoPurgeTick => crate::auto_purge::tick(self),
            Message::StalkingTick => crate::backy::stalking_tell(self),
            Message::Composing(event) => crate::composing::update(self, event),
            Message::QuickTools(event) => crate::quick_tools::update(self, event),
            Message::StreamProof(event) => self.stream_proof_event(event),
            Message::GameRules(event) => crate::game_rules::update(self, event),
            Message::Notes(event) => self.notes_event(event),
            Message::Fun(event) => crate::fun::update(self, event),
            Message::FreeLayout(event) => crate::free_layout::update(self, event),
            Message::IconSkins(event) => crate::icon_skins::update(self, event),
            Message::Gallery(event) => self.gallery_event(event),
            Message::MediaWall(event) => crate::media_wall::update(self, event),
            Message::Missed(event) => crate::missed::update(self, event),
            Message::RiskyJob(job) => crate::settings::run_risky_job(self, job),
            Message::ToolJob(job) => crate::settings::run_tool_job(self, job),
            message @ plugin_batches!(any_batch messages) => {
                crate::plugin_batches::update(self, message)
            }
            Message::StatusPlugins(event) => crate::status_plugins::update(self, event),
            Message::RiskyNotice(notice) => {
                self.client
                    .dispatch(backcord_core::application::Action::Notice(notice));
                self.sync()
            }
            Message::Quoted(room, path) => crate::quote::quoted(self, room, path),
            Message::Thread(event) => crate::thread::update(self, event),
            Message::Popover(event) => crate::header_popovers::popover_event(self, event),
            Message::Modal(event) => {
                let mut cx = crate::ctx::cx!(self);
                self.modal.update(event, &mut cx)
            }
            Message::Forum(event) => crate::forum::update(self, event),
            Message::BrowseChannels(event) => crate::browse_channels::update(self, event),
            Message::Boosts(event) => crate::boosts_page::update(self, event),
            // Over a file's whole text, Ctrl+F finds in it.
            Message::Search(crate::search::Event::Focus { .. }) if self.file_view.is_some() => {
                crate::file_view::update(self, crate::file_view::Event::Find(true))
            }
            Message::Search(crate::search::Event::Focus { channel }) => {
                crate::search::focus(self, channel)
            }
            Message::Search(crate::search::Event::SortMenu) => {
                let at = self.pressed.get();
                crate::search::open_sort_menu(self, at)
            }
            Message::Search(crate::search::Event::Filters(event)) => {
                crate::search_filters::update(self, event)
            }
            Message::Search(crate::search::Event::Popout(event)) => {
                crate::search_popout::event(self, event)
            }
            Message::Search(crate::search::Event::Field(crate::field::Event::Step(by))) => {
                crate::search_popout::step(self, by)
            }
            Message::Search(crate::search::Event::Field(crate::field::Event::Choose)) => {
                crate::search_popout::choose(self)
            }
            Message::Search(event) => {
                let mut cx = crate::ctx::cx!(self);
                self.searching.update(event, &mut cx)
            }
            Message::Focus(id) => operation::focus(id),
            Message::BotSelect(event) => {
                let mut cx = crate::ctx::cx!(self);
                crate::bot_select::update(event, &mut cx)
            }
            Message::Info(event) => self.info_event(event),
            Message::TagCard(event) => self.tag_card_event(event),
            Message::PopupGone(popup) => {
                self.popup_gone(popup);
                Task::none()
            }
            Message::Profile(event) => self.profile_event(event),
            Message::Friends(event) => crate::friends::update(self, event),
            Message::Reactions(event) => {
                let mut cx = crate::ctx::cx!(self);
                self.reactions.update(event, &mut cx)
            }
            Message::Permissions(event) => {
                let mut cx = crate::ctx::cx!(self);
                crate::permissions::update(event, &mut cx)
            }
            Message::ModView(event) => crate::mod_view::update(self, event),
            Message::Badges(event) => {
                let mut cx = crate::ctx::cx!(self);
                crate::badge_directory::update(event, &mut cx)
            }
            Message::ChatExport(event) => {
                let mut cx = crate::ctx::cx!(self);
                crate::chat_export::update(event, &mut cx)
            }
            Message::ReportDialog(event) => {
                let mut cx = crate::ctx::cx!(self);
                crate::report::update(event, &mut cx)
            }
            // What's in view now is followed after every message.
            Message::Shop(crate::shop::Event::Scrolled(viewport)) => {
                self.pointed
                    .shop
                    .scrolled(crate::sync::Scroll::of(viewport));
                Task::none()
            }
            Message::Shop(crate::shop::Event::EffectTick(generation)) => {
                let plays = crate::pictures::plays(self);
                crate::shop::effect_tick(
                    &mut self.pointed.shop_effect,
                    self.client.state(),
                    plays,
                    generation,
                )
            }
            Message::Shop(crate::shop::Event::Late) => {
                crate::shop::late(self, std::time::Instant::now());
                Task::none()
            }
            Message::Shop(crate::shop::Event::Rested) => {
                self.pointed.shop.rested();
                Task::none()
            }
            Message::Shop(crate::shop::Event::Wishlist) => crate::profile::wishlist::open_own(self),
            Message::Shop(event) => {
                let top = if event.reorders() {
                    crate::shop::to_top(&mut self.pointed.shop)
                } else {
                    Task::none()
                };
                let task = {
                    let mut cx = crate::ctx::cx!(self);
                    crate::shop::update(event, &mut cx)
                };
                let plays = crate::pictures::plays(self);
                let tick = crate::shop::sync_dialog(
                    &mut self.pointed.shop_effect,
                    self.client.state(),
                    plays,
                );
                Task::batch([top, task, tick])
            }
            Message::Launcher(event) => crate::app_launcher::update(self, event),
            Message::AppPurchase(input) => {
                self.client
                    .dispatch(backcord_core::application::Action::AppPurchase(input));
                self.sync()
            }
            Message::AppDirectory(input) => {
                use backcord_core::application::DirectoryInput;
                // Another page of it starts at its top, not where the last
                // one was scrolled.
                let other = matches!(
                    input,
                    DirectoryInput::Page(_) | DirectoryInput::Category(_) | DirectoryInput::Search
                );
                let opened = matches!(input, DirectoryInput::Open(Some(_)));
                // Back from an app's page is where the results were left.
                let back = matches!(input, DirectoryInput::Open(None));
                if other {
                    self.app_directory_at = 0.0;
                }
                let left_at = self.app_directory_at;
                self.client
                    .dispatch(backcord_core::application::Action::AppDirectory(input));
                let synced = self.sync();
                if opened || other {
                    Task::batch([synced, crate::app_directory::to_top()])
                } else if back {
                    Task::batch([synced, crate::app_directory::back_at(left_at)])
                } else {
                    synced
                }
            }
            Message::AppDirectoryScrolled(viewport) => {
                // An app's page over them scrolls by itself.
                if self.client.state().app_directory.app.is_none() {
                    self.app_directory_at = viewport.absolute_offset().y;
                }
                Task::none()
            }
            Message::Frames(clip_time) => crate::call::stage::frames_found(self, clip_time),
            Message::Call(event) => crate::call::update(self, event),
            Message::Clips(event) => crate::clips::update(self, event),
            Message::Overlay(event) => crate::overlay::update(self, event),
            Message::Island(event) => crate::island::update(self, event),
            Message::Backdrop(event) => {
                if let Some(settings) = self.win.settings.get_mut() {
                    settings.backdrop_changed(&event);
                }
                crate::backdrop::update(self, event)
            }
            Message::Settings(event) => self.settings_event(event),
            Message::Updates(event) => crate::updates::update(self, event),
            Message::Keybinds(count, told) => crate::keybinds::keybinds_told(self, count, told),
            Message::ServerSettings(event) => self.server_settings_event(event),
            Message::ServerDialog(crate::server_dialogs::Event::JoinAs(account)) => {
                crate::server_dialogs::join_as(self, account)
            }
            Message::ServerDialog(event) => {
                let mut cx = crate::ctx::cx!(self);
                self.server_dialogs.update(event, &mut cx)
            }
            Message::LinkDialog(event) => {
                let mut cx = crate::ctx::cx!(self);
                self.link_dialogs.update(event, &mut cx)
            }
            Message::Away(event) => crate::away::update(self, event),
            Message::ChannelSettings(event) => self.channel_settings_event(event),
            Message::Status(event) => self.status_event(event),
            Message::Switcher(event) => self.switcher_event(event),
            Message::Shell(event) => self.shell_event(event),
            Message::AutoTheme => {
                // A season that begins or ends comes first.
                let season = crate::seasons::follow(self);
                if let Some(id) = crate::settings::auto_theme(
                    &self.layout.prefs,
                    backcord_core::clock::local_minute(),
                ) && self.themes.chosen_id() != id
                {
                    let id = id.to_owned();
                    return Task::batch([season, self.turn_theme_softly(&id)]);
                }
                season
            }
            Message::Plugins => {
                for (title, body) in backcord_core::plugins::take_alerts() {
                    self.client.notify(backcord_core::chat::Alert {
                        room: String::new(),
                        title,
                        body,
                        picture: None,
                        call: false,
                        mention: false,
                        relationship: false,
                        friend: None,
                        event: true,
                        notice: None,
                        english_body: false,
                    });
                }
                self.shell_sync()
            }
            Message::Bar(event) => crate::window_bar::update(self, event),
        }
    }

    /// The pointer came onto a reaction chip or left it: who reacted is
    /// asked for after half a second on it, as Discord's client waits.
    pub fn point_reaction(&mut self, item: String, key: String, entered: bool) -> Task<Message> {
        if entered {
            self.pointed.reaction = Some((item.clone(), key.clone()));
            let due = crate::timeline::Event::ReactionDue(item, key);
            return after(Duration::from_millis(500), Message::Timeline(due));
        }
        if self
            .pointed
            .reaction
            .as_ref()
            .is_some_and(|(i, k)| *i == item && *k == key)
        {
            self.pointed.reaction = None;
            if self.client.state().hovered_reaction.is_some() {
                self.client.dispatch(Action::HoverReaction(None));
            }
        }
        Task::none()
    }
}

/// Keeps the thing the pointer is on: set on entering, cleared on leaving
/// only if it's still the one left (the next one's entering may come first).
pub fn point<T: PartialEq>(pointed: &mut Option<T>, id: T, entered: bool) {
    if entered {
        *pointed = Some(id);
    } else if pointed.as_ref() == Some(&id) {
        *pointed = None;
    }
}

/// A row's key in a virtualized list, from its id.
pub fn key(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}
