//! What the window keeps in the data folder's `layout.json`: the theme and
//! the person's own themes (`theme.rs`), the rail's open folders, each
//! server's collapsed channel categories, whether the member list is
//! hidden, whether long messages fold, pinned DMs, the people settings
//! the core is told of as the window opens ([`Layout::actions`]), and what
//! the core counts of this device's use ([`Layout::remember`]). Each
//! change ([`store`]) sets its one key in the file as it's kept in memory,
//! leaving the rest as it was; a thread of its own writes the file once
//! changes have stopped for a second, and reading it, or the window ending,
//! writes what's waiting first. People's files hold these keys already, so
//! a key keeps its name and its meaning.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, OnceLock, PoisonError, mpsc},
    time::Duration,
};

use backcord_core::{
    application::{Application, StickerUse},
    backcord_discord::kept_secrets,
    chat::Sticker,
    keybinds::{Binding, Shortcut},
    theme::Custom,
};
use serde::Deserialize;

pub use backcord_core::layout_file::LAYOUT;

/// A voice channel to join again, and whose.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LastVoice {
    pub user: String,
    pub room: String,
}

/// The call going on as the graphics card was lost for good, whose it is, and
/// when that was, in Unix milliseconds: the start on the CPU that follows
/// joins it again (`App::lost_call_sync`).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LostCall {
    pub user: String,
    pub room: String,
    pub at: u64,
}

/// How an account's microphone and hearing were left: muted by its own mute,
/// and deafened, which leaves that mute as it was beneath. What a file
/// doesn't say counts as muted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Hushed {
    pub muted: bool,
    pub deafened: bool,
}

impl Default for Hushed {
    fn default() -> Self {
        Self {
            muted: true,
            deafened: false,
        }
    }
}

impl Hushed {
    /// As a call going on has it.
    pub fn of(voice: &backcord_core::voice::State) -> Self {
        Self {
            muted: voice.muted && !voice.unmute_on_undeafen,
            deafened: voice.deafened,
        }
    }
}

/// An Activity allowed to be authorized with an account: its name, and the
/// scopes it was allowed.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ActivityGrant {
    pub name: String,
    pub scopes: Vec<String>,
}

/// The inbox Mentions' filters, Discord's: `@everyone` and `@here`, role
/// mentions, and every server's rather than the open one's; all on unless
/// turned off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct MentionFilters {
    pub everyone: bool,
    pub roles: bool,
    pub all_servers: bool,
}

impl Default for MentionFilters {
    fn default() -> Self {
        Self {
            everyone: true,
            roles: true,
            all_servers: true,
        }
    }
}

/// What this client reads of `layout.json`.
#[derive(Default, serde::Deserialize)]
#[serde(default)]
pub struct Layout {
    /// The core's count of changes to Solo media's and Solo testo's chats
    /// when they were last kept (`keep_uses`).
    #[serde(skip)]
    pub auto_purges_kept: u64,
    /// The version whose settings this person counts as having met, and
    /// the NEW settings they have looked at; see `backcord_core::new_tags`.
    pub first_version: Option<String>,
    pub seen_new: Vec<String>,
    pub theme: Option<String>,
    pub custom_themes: Vec<Custom>,
    /// The rail's open folders, by folder id.
    pub open_folders: BTreeSet<String>,
    /// Each server's collapsed categories, by server id: a Discord category
    /// by its room id, any other by its heading.
    pub collapsed: HashMap<String, BTreeSet<String>>,
    pub members_hidden: bool,
    /// Focus Mode, the title bar's button by the Inbox: the server rail
    /// gone, only the server you're in.
    pub focus_view: bool,
    /// Copy ID shows in menus, as Discord's Developer Mode.
    pub developer_mode: bool,
    /// How calls are joined by an account [`Self::hushed`] doesn't have:
    /// unmuted unless turned off, and deafened.
    pub unmute_on_join: Option<bool>,
    pub deafen_on_join: bool,
    /// The Discord server voice channel this account was in when BACKCORD
    /// last closed, crashed or restarted, which it joins again; none once
    /// it was left.
    pub last_voice: Option<LastVoice>,
    /// The call a graphics card lost for good ended, a DM's too, until the
    /// next start takes it.
    pub lost_call: Option<LostCall>,
    /// How each Discord account was last muted and deafened, by user id, as
    /// Discord's client remembers it: its next call starts so, after a
    /// restart, a crash or a kill too ([`Layout::joins`]).
    pub hushed: BTreeMap<String, Hushed>,
    /// Long messages fold to twelve lines, with Show more.
    pub collapse_long: bool,
    /// The sites whose masked links open without asking, by host, as
    /// Discord keeps them on its device: trusted from the question.
    pub trusted_domains: BTreeSet<String>,
    /// The servers whose age-restricted channels open without asking, by
    /// id, as Discord keeps them on its device: agreed to at the gate.
    pub age_restricted_servers: BTreeSet<String>,
    /// The spoiler channels opened from their gate, by room id, which open
    /// without asking from then on.
    pub spoiler_channels: BTreeSet<String>,
    /// The people marked verified in a call's end-to-end encryption, by
    /// Discord user id, with the key they were verified by
    /// ([`backcord_core::voice::PeerCode::key`]), as Discord keeps its
    /// verifications on the device.
    pub dave_verified: std::collections::BTreeMap<String, String>,
    /// "Share with your followers!" under an announcement just written
    /// stays hidden: its Don't show again.
    pub publish_bump_hidden: bool,
    /// DMs pinned to the top of the list, by room id, the first pinned
    /// first.
    pub pinned: Vec<String>,
    /// The channel tabs open, and those closed lately (`tabs.rs`).
    pub channel_tabs: crate::tabs::Tabs,
    /// The inbox Mentions' filters, which Discord keeps on its device.
    pub mention_filters: MentionFilters,
    /// The DM list's folders, in order.
    pub dm_folders: Vec<backcord_core::application::DmFolder>,
    /// Each account's wishlist in the order it was dragged into, by SKU.
    pub wishlist_order: std::collections::BTreeMap<String, Vec<String>>,
    /// The friends list's order, sections folded and friend groups; see
    /// [`crate::friends::sections`].
    pub friends_list: crate::friends::sections::FriendsList,
    /// A one-to-one DM's profile beside it is hidden; messages from people
    /// blocked don't show at all; a call from someone's menu starts without
    /// asking; the member list's Activity shows its header alone.
    pub profile_panel_hidden: bool,
    pub hide_blocked: bool,
    pub skip_call_prompt: bool,
    /// Switching voice channels no longer asks first.
    pub skip_switch_prompt: bool,
    /// Welcome to Stages! was read, the first time in a stage's audience.
    pub stage_welcomed: bool,
    /// The audio devices, by id, whose suggestion said "Don't suggest
    /// again" (`call::new_device`).
    pub ignored_devices: BTreeSet<String>,
    pub activity_cards_hidden: bool,
    /// How wide the sidebar and the member list were dragged; unset, each
    /// has its own width.
    pub sidebar_width: Option<f32>,
    pub members_width: Option<f32>,
    /// How wide the thread beside the channel was dragged.
    pub aside_width: Option<f32>,
    /// How wide the expression picker's edge was dragged; kept as
    /// `gif_picker_width` once, which `Layout::kept` still reads.
    pub picker_width: Option<f32>,
    /// How far the window is zoomed (`zoom::LEVELS`), and whether the
    /// desktop draws its title bar, as Appearance chose; unset, the
    /// desktop's way decides.
    pub zoom: Option<f32>,
    pub system_title_bar: Option<bool>,
    /// The window's size, its place and whether it was maximized, for the
    /// next start.
    pub placement: Option<Placement>,
    /// Each server's channel last open, by server id, which a click on the
    /// server opens again.
    pub channels: HashMap<String, String>,
    /// How often this device added each reaction, for the ones offered
    /// first; the stickers it sent, for Frequently Used, and those it
    /// keeps, for Favorites.
    pub reactions: HashMap<String, u32>,
    pub sticker_uses: Vec<KeptSticker>,
    pub sticker_favorites: Vec<KeptSticker>,
    /// The Keybinds page's keybinds, in its order.
    pub keybinds: Vec<Binding>,
    /// Each place's searches, newest first, by server or DM id, as
    /// Discord's box keeps them (`search_popout::HISTORY`).
    pub search_history: HashMap<String, Vec<String>>,
    /// How loud voice messages and sound files sent play, from 0 to 1
    /// (unset, fully), and whether they're muted; their players share it.
    pub audio_volume: Option<f32>,
    pub audio_muted: bool,
    /// Clipping, as the Clips page keeps it; see [`crate::clips`].
    pub clips: crate::clips::ClipsPrefs,
    /// The game overlay, as the Game Overlay page keeps it; see
    /// [`crate::overlay`].
    pub overlay: crate::overlay::OverlayPrefs,
    /// What calls send and play; see [`Voice`].
    #[serde(flatten)]
    pub voice: Voice,
    /// What Settings' other pages keep; see [`Prefs`].
    #[serde(flatten)]
    pub prefs: Prefs,
}

/// The window's size while it isn't maximized, in the desktop's own units
/// (the zoom multiplies the app's into them), where it was then, and
/// whether it was maximized.
#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct Placement {
    pub width: u32,
    pub height: u32,
    /// The frame's top left corner in the desktop's pixels, where the
    /// desktop says it and puts a window back (`Desktop::window_place`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<[i32; 2]>,
    pub maximized: bool,
}

/// A sticker this device sent or keeps, as `layout.json` holds it.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub struct KeptSticker {
    pub id: String,
    pub name: String,
    /// Discord's `format_type`, which its picture's address takes.
    pub format: u64,
    /// Its picture at the picker's tile size.
    pub picture: String,
    /// How often it was sent; a kept one has no count.
    #[serde(skip_serializing_if = "is_zero")]
    pub uses: u32,
}

fn is_zero(count: &u32) -> bool {
    *count == 0
}

impl KeptSticker {
    fn of(sticker: &Sticker, uses: u32) -> Self {
        Self {
            id: sticker.id.clone(),
            name: sticker.name.clone(),
            format: sticker.format,
            picture: sticker.picture.clone(),
            uses,
        }
    }

    fn is(&self, sticker: &Sticker, uses: u32) -> bool {
        self.uses == uses
            && self.id == sticker.id
            && self.name == sticker.name
            && self.format == sticker.format
            && self.picture == sticker.picture
    }

    fn sticker(&self) -> Sticker {
        Sticker {
            id: self.id.clone(),
            name: self.name.clone(),
            format: self.format,
            picture: self.picture.clone(),
            usable: true,
        }
    }
}

/// Settings' pages besides Voice's, each under its key in `layout.json`:
/// `None` is the default, which for most switches is on.
/// Corners as drawn: [`Prefs::corners`] unless set.
pub const CORNERS: u8 = 100;

/// Modes' mode: a Discord status, a custom status and Focus Mode, set
/// together with a click.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Mode {
    pub label: String,
    /// Discord's key: online, idle, dnd or invisible.
    pub status: String,
    /// The custom status's emoji and words; none clears it.
    pub custom: Option<(Option<String>, String)>,
    pub focus: bool,
}

/// Profile Sets' preset: the profile editor's texts, under a label.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ProfileSet {
    pub label: String,
    pub name: String,
    pub pronouns: String,
    pub bio: String,
    pub colour: String,
    pub theme_top: String,
    pub theme_bottom: String,
    /// Kept from a server's profile, which has no colours, and whose empty
    /// texts are the main profile's.
    pub server: bool,
}

impl ProfileSet {
    /// Whether it keeps the same texts as `other`, whatever its label.
    pub fn same(&self, other: &Self) -> bool {
        Self {
            label: String::new(),
            ..self.clone()
        } == Self {
            label: String::new(),
            ..other.clone()
        }
    }
}

/// Black Glass's blur as kept: a level, or the older switch's on or off.
fn blur_level<'de, D: serde::Deserializer<'de>>(reader: D) -> Result<Option<u8>, D::Error> {
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum Kept {
        Level(u8),
        Switch(bool),
    }
    let kept: Option<Kept> = serde::Deserialize::deserialize(reader)?;
    Ok(kept.map(|kept| match kept {
        Kept::Level(level) => level.min(100),
        Kept::Switch(on) => {
            if on {
                100
            } else {
                0
            }
        }
    }))
}

#[derive(Default, serde::Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// What the theme shown has for the settings never set here
    /// ([`Prefs::take_theme`]); not kept.
    #[serde(skip)]
    pub defaults: backcord_core::theme::Defaults,
    /// The risky plug-ins (`settings/pages/risky_plugins.rs`): on, and
    /// their settings as written, by key.
    pub risky_on: BTreeMap<String, bool>,
    pub risky_text: BTreeMap<String, String>,
    /// The tools and windows of Testcord's list (`settings/pages/tool_plugins.rs`):
    /// on, and their settings as written, by key.
    pub tools_on: BTreeMap<String, bool>,
    pub tools_text: BTreeMap<String, String>,
    /// The status and rich presence plug-ins
    /// (`settings/pages/presence_plugins.rs`): on, and their settings as
    /// written, by key.
    pub presence_on: BTreeMap<String, bool>,
    pub presence_text: BTreeMap<String, String>,
    /// GIF Collections: on, and the collections, each a name and its
    /// favourite GIFs' pages.
    pub gif_collections_on: Option<bool>,
    pub gif_collections: Vec<(String, Vec<String>)>,
    /// The quests closed on the Quest bar, by id.
    pub quest_bar_closed: Vec<String>,
    /// Media and files plug-ins of the Testcord list (166-196).
    pub office_preview: Option<bool>,
    pub fix_file_extensions: Option<bool>,
    pub copy_file_contents: Option<bool>,
    pub voice_download: Option<bool>,
    pub image_filename: Option<bool>,
    pub no_mosaic: Option<bool>,
    pub gif_transfer: Option<bool>,
    /// Hide Media: on, and the messages whose media it hides, by item.
    pub hide_media: Option<bool>,
    pub hidden_media: Vec<String>,
    /// Sticker Blocker: on, and the stickers it hides, by id as written.
    pub sticker_blocker: Option<bool>,
    pub blocked_stickers: Option<String>,
    /// Trigger Warning: on, and its words as written.
    pub trigger_warning: Option<bool>,
    pub trigger_words: Option<String>,
    /// Modes: on, and the modes kept.
    pub modes_on: Option<bool>,
    pub modes: Vec<Mode>,
    /// Profile Sets: on, and the presets kept.
    pub profile_sets: Option<bool>,
    pub profile_set_list: Vec<ProfileSet>,
    /// Messages: the clock, its seconds, the date's order (an index into
    /// `clock::DateFormat::ALL`, following the clock unless chosen), the
    /// text's size (0 small, 1 default, 2 large), link previews, boost gems,
    /// mentioning those replied to, tracking taken out of links sent,
    /// sharing that this account types, and when animations play.
    pub twelve_hour_clock: bool,
    pub clock_seconds: bool,
    pub date_format: Option<i32>,
    pub text_size: Option<i32>,
    pub link_previews: Option<bool>,
    /// Chat's "Show emoji reactions", and "Show spoiler content": 0 on
    /// click, 1 on servers this account moderates, 2 always, as Discord's
    /// `render_spoilers` keeps them. The switch has a key of its own:
    /// `reactions` is [`Layout::reactions`]'s counts.
    #[serde(rename = "show_reactions")]
    pub reactions: Option<bool>,
    pub spoilers: u8,
    /// Chat's "Official message style": 0 Default, 1 No text color, 2 No
    /// background color, 3 No styling, as Discord's `official_message_style`
    /// keeps it.
    pub official_style: u8,
    /// The emoji picker's skin tone, 0 none then 1 light to 5 dark, as
    /// Discord's `diversity_surrogate` names one.
    pub skin_tone: u8,
    /// Chat Message Display: Compact, each message's time in the gutter and
    /// its author before its text, no avatars, as Discord's
    /// `message_display_compact`; else Default.
    pub compact: bool,
    pub boost_gems: Option<bool>,
    /// Server Boosts' "How do Boosts work?" was put away.
    pub boost_help_hidden: Option<bool>,
    pub reply_ping: Option<bool>,
    pub strip_tracking: Option<bool>,
    pub share_typing: Option<bool>,
    /// The composer's spellcheck (on unless turned off), the languages it
    /// checks by their tags (`en-US`, `it-IT`; unset, English and the
    /// window's language), and the words added to this device's
    /// dictionary, as Discord keeps its `learnedWords`.
    pub spellcheck: Option<bool>,
    pub spellcheck_languages: Option<Vec<String>>,
    pub learned_words: Vec<String>,
    pub animate: Animate,
    /// Appearance's profile switches, and nameplates.
    pub nameplates: Option<bool>,
    pub profile_effects: Option<bool>,
    pub decorations: Option<bool>,
    pub moving_cosmetics: Option<bool>,
    pub name_styles: Option<bool>,
    pub server_tags: Option<bool>,
    pub profile_frames: Option<bool>,
    /// Language: the interface's, by Discord's locale code ("en-US",
    /// "it"); the system's (`i18n::Language::of_system`) unless chosen.
    pub language: Option<String>,
    /// Language's Translate Messages: the service (one past its place in
    /// `translate::SERVICES`; none, and nothing sent anywhere, unless
    /// chosen), LibreTranslate's address and each service's key, the
    /// language messages are translated into (the interface's unless
    /// chosen), and translating what's written before it's sent (off
    /// unless turned on) into its own language (English unless chosen).
    pub translator: Option<usize>,
    pub libretranslate_url: Option<String>,
    pub libretranslate_key: Option<String>,
    pub deepl_key: Option<String>,
    pub google_translate_key: Option<String>,
    pub translate_to: Option<String>,
    pub translate_sent: bool,
    pub translate_sent_to: Option<String>,
    /// Themes' Phoenix animations: the window's animations on the
    /// timings of Discord's Phoenix client (`widgets::motion::Kind`); off
    /// unless set.
    pub phoenix_animations: Option<bool>,
    /// Themes' "Animate menus and pages": menus, dropdowns and Settings'
    /// pages come with a short move (`motion::set_menus`), and tooltips
    /// with Phoenix animations; on unless set.
    pub menu_motion: Option<bool>,
    /// Themes' "Match Windows' light or dark" (`system_theme.rs`): whether
    /// it's on, whether Windows was dark as last seen, and the light and
    /// the dark theme last left for the other, by id.
    pub theme_system: Option<bool>,
    pub theme_system_dark: Option<bool>,
    pub theme_light: Option<String>,
    pub theme_dark: Option<String>,
    /// Reduce Motion: every animation shows at once.
    pub reduce_motion: Option<bool>,
    /// Accessibility (`access.rs`): high contrast (the system's choice
    /// unless set), the colours' saturation in percent, where role colours
    /// show (0 in names, 1 beside them, 2 nowhere), links always
    /// underlined, marks on the switches, and the space between groups of
    /// messages, by its place in `access::GROUP_GAPS`.
    pub high_contrast: Option<bool>,
    pub saturation: Option<u8>,
    pub role_colours: u8,
    pub underline_links: Option<bool>,
    pub switch_marks: Option<bool>,
    pub group_space: Option<u8>,
    /// The lists' density and how long notifications show, by their places
    /// in `access.rs`; messages that notify read aloud; and the places
    /// opened last in the taskbar's menu (`jump_list.rs`), there unless
    /// turned off.
    pub list_space: Option<u8>,
    pub notice_time: Option<u8>,
    pub speak_notifications: bool,
    pub taskbar_places: Option<bool>,
    /// Detailed Logs: BACKCORD's own debug lines in its log.
    pub detailed_logs: Option<bool>,
    /// Themes' Flaming buttons: the call dock's and the account's buttons
    /// in pixel-art fire (`widgets::flames`); off unless set.
    pub flaming_buttons: Option<bool>,
    /// Themes' Neon icons and text: the account card's and the call bar's
    /// icons, and the call's status, in a soft static neon glow of their
    /// own colours (`pictures::neon`); as the theme says unless set
    /// ([`Prefs::neon_icons_on`]).
    pub neon_icons: Option<bool>,
    /// How strong that glow is, 1 to 100; the theme's, else
    /// [`crate::pictures::NEON_ICONS`], unless set.
    pub neon_icons_glow: Option<u8>,
    /// Neon icons and text in one colour rather than each icon's own;
    /// off unless set.
    pub neon_icons_mono: Option<bool>,
    /// That one colour (0xRRGGBB); the theme's accent unless set.
    pub neon_icons_colour: Option<u32>,
    /// Themes' Avatar neon: a soft still halo round the call tiles' round
    /// avatars (`avatar_neon`); off unless set.
    pub avatar_neon: Option<bool>,
    /// Its colour: the theme's accent while true, else the avatar's own
    /// round its edge (unless set).
    pub avatar_neon_mono: Option<bool>,
    /// Its own intensity, 1 to 100; [`crate::avatar_neon::DEFAULT`] unless
    /// set.
    pub avatar_neon_glow: Option<u8>,
    /// Avatar neon's one colour in Monochrome (0xRRGGBB); the theme's
    /// accent unless set.
    pub avatar_neon_colour: Option<u32>,
    /// Appearance's neon glow around speaking rings and tiles, 0 to 100;
    /// the theme's, else [`backcord_iced_kit::style::DEFAULT_GLOW`], unless
    /// set ([`Prefs::ring_glow`]).
    pub neon_glow: Option<u8>,
    /// Black Glass's glass opacity, 5 to 95 %: how solid its grounds are
    /// over the desktop (`look_extras.rs`); [`crate::look_extras::GLASS_OPACITY`]
    /// unless set.
    pub glass_opacity: Option<u8>,
    /// Black Glass's blur, 0 to 100 (`look_extras::glass_veil`); none unless set. An
    /// older layout's switch reads as 100 on, 0 off.
    #[serde(deserialize_with = "blur_level")]
    pub glass_blur: Option<u8>,
    /// Themes' Speaking lights in profile colours: the ring and glow of
    /// those speaking in voice channels and calls in each one's profile
    /// colours rather than green (`call::lights`); off unless set. Kept
    /// under its first name.
    pub avatar_glow: Option<bool>,
    /// Appearance's Dynamic Island (`island.rs`): on (off unless set), its
    /// style (0 glass, 1 OLED), the glass's opacity, the glow's intensity
    /// and speed (0 to 100), the corners' radius and the border's
    /// thickness in pixels, and the glow's and the text's colours as
    /// 0xRRGGBB (the theme's accent and white unless chosen).
    pub island: Option<bool>,
    /// Appearance's performance readout in the title bar: BACKCORD's own
    /// CPU, memory and GPU (`backcord_core::perf`); off unless set.
    pub perf_bar: Option<bool>,
    pub island_style: Option<u8>,
    pub island_opacity: Option<u8>,
    pub island_glow: Option<u8>,
    pub island_speed: Option<u8>,
    pub island_radius: Option<u8>,
    pub island_border: Option<u8>,
    pub island_color: Option<u32>,
    pub island_ink: Option<u32>,
    /// Appearance's corner roundness, in hundredths of how corners are
    /// drawn (0 square, up to 200); [`CORNERS`] unless set.
    pub corners: Option<u8>,
    /// How round circles and pills are (avatars, dots, server icons,
    /// pills), in hundredths: 0 square, 100 round, the default.
    pub round: Option<u8>,
    /// Appearance's custom background (`backdrop.rs`): its file in the
    /// data folder, the point it's cut round (0 to 100 across and down),
    /// its blur and its opacity (0 to 100).
    pub backdrop: Option<String>,
    pub backdrop_x: Option<u8>,
    pub backdrop_y: Option<u8>,
    pub backdrop_blur: Option<u8>,
    pub backdrop_opacity: Option<u8>,
    /// The background was removed: the theme's own stays away too.
    pub backdrop_off: Option<bool>,
    /// Themes' color theme (`colour_theme.rs`): the blend under the whole
    /// window, over the theme chosen; none unless one was chosen.
    pub colour_theme: Option<backcord_core::theme::blend::Blend>,
    /// The background blurred under the window's own panels (the server
    /// and channel lists, the member list) while the chat shows it as it
    /// is: 0, the default, off.
    pub panel_blur: Option<u8>,
    /// The DM home's own picture, in the data folder, in place of the
    /// theme's (`rail::home_face`).
    pub home_icon: Option<String>,
    /// Menus' and dialogs' opacity (0 to 100, 100 the default) and their
    /// frosted background's blur (0, the default, off): `backdrop.rs`.
    pub menu_opacity: Option<u8>,
    pub menu_blur: Option<u8>,
    /// Profile cards' frosted background's blur (0, the default, off),
    /// under grounds as see-through as the menus': `backdrop.rs`.
    pub profile_blur: Option<u8>,
    /// The window's corners on Windows, their radius in pixels (0 square,
    /// up to 16): as Windows draws them unless set
    /// (`window_bar::round_window`).
    pub window_corners: Option<u8>,
    /// Desktop notifications, shown unless turned off.
    pub notifications: Option<bool>,
    /// Friend Gaming Activity: a friend who starts a game notifies. Off
    /// unless turned on, as in Discord.
    pub friend_games: bool,
    /// New Server Settings: what to set in each Discord server this account
    /// joins, nothing unless chosen.
    pub new_servers: backcord_core::extras::NewServerSettings,
    /// Discord's "Disable All Notification Sounds": none of BACKCORD's
    /// sounds play, nor does a call ring, while each sound's own settings
    /// stay as they were.
    pub disable_all_sounds: bool,
    /// In-app notifications: a card in the window's corner for a message
    /// that notifies while BACKCORD is in front on another conversation,
    /// shown unless turned off.
    pub in_app_notifications: Option<bool>,
    /// Discord's "Enable Unread Message Badge" and "Enable Taskbar
    /// Flashing": the count of mentions and unread DMs on BACKCORD's
    /// taskbar or dock icon, and its taskbar button flashing for a message
    /// that notifies while it isn't in front; each on unless turned off.
    pub unread_badge: Option<bool>,
    pub taskbar_flashing: Option<bool>,
    /// Phoenix's Focus Mode: no desktop or in-app notifications and no
    /// message sounds, as Do Not Disturb, whatever the status; off unless
    /// turned on.
    pub focus_mode: bool,
    /// The notification plug-ins (`settings/pages/notify_plugins.rs`),
    /// each off unless turned on, with lists of Discord ids written apart.
    /// Message Notifier and its people, whose every message notifies, even
    /// where muted; Silence Users and its people, whose messages and
    /// mentions neither notify nor show unread.
    pub message_notifier: Option<bool>,
    pub notify_people: Option<String>,
    pub silence_users: Option<bool>,
    pub silenced_people: Option<String>,
    /// One Ping per DM, where it holds (by its place in `ONE_PING_PLACES`,
    /// both DMs and groups unless chosen), whether mentions still notify
    /// (on unless turned off), and the people it leaves out.
    pub one_ping: Option<bool>,
    pub one_ping_places: Option<usize>,
    pub one_ping_mentions: Option<bool>,
    pub one_ping_excluded: Option<String>,
    /// Bypass Do Not Disturb: the people, channels (and DMs) and servers
    /// that notify through Do Not Disturb.
    pub bypass_dnd: Option<bool>,
    pub bypass_dnd_users: Option<String>,
    pub bypass_dnd_channels: Option<String>,
    pub bypass_dnd_servers: Option<String>,
    /// Quiet Hours: from and to, `HH:MM` (23:00 to 08:00 unless chosen),
    /// and whether notifications hide too, not only their sounds.
    pub quiet_hours: Option<bool>,
    pub quiet_from: Option<String>,
    pub quiet_to: Option<String>,
    pub quiet_popups: Option<bool>,
    /// Keyword Notify: its words, written apart by commas, and its regular
    /// expression; matching case (off unless turned on), ignoring bots and
    /// one's own messages (each on unless turned off), and the servers it
    /// leaves out.
    pub keyword_notify: Option<bool>,
    pub keywords: Option<String>,
    pub keyword_pattern: Option<String>,
    pub keyword_case: Option<bool>,
    pub keyword_ignore_bots: Option<bool>,
    pub keyword_ignore_own: Option<bool>,
    pub keyword_excluded: Option<String>,
    /// Anti Ping, and the servers and people whose mentions still ping.
    pub anti_ping: Option<bool>,
    pub anti_ping_servers: Option<String>,
    pub anti_ping_users: Option<String>,
    /// Phoenix's Game Mode: while a detected game runs and BACKCORD isn't
    /// in front, moving pictures show fewer frames and the window redraws
    /// less; on
    /// unless turned off.
    pub game_mode: Option<bool>,
    /// Leave a call after being alone in it for this many minutes; 0, the
    /// default, never.
    pub leave_alone_after: u16,
    /// Advanced: rendering with the GPU from the next start (on unless
    /// turned off, or a GPU that failed twice in a row turned it off),
    /// closing to the tray, starting another BACKCORD rather than showing
    /// this one.
    pub gpu_rendering: Option<bool>,
    /// How many starts in a row the GPU failed (`graphics::plan`).
    pub gpu_failures: Option<u8>,
    /// Prefer the integrated GPU over the fastest one, from the next start;
    /// unset, on a laptop only (`graphics::low_power`).
    pub gpu_low_power: Option<bool>,
    /// Trim Memory When Away: after five quiet minutes, memory goes back.
    pub trim_memory: Option<bool>,
    /// Custom App Icon: the picture's path, from the next start.
    pub custom_icon: Option<String>,
    pub close_to_tray: Option<bool>,
    pub multiple_windows: bool,
    /// Advanced: discord.com's pages may open their links here, through the
    /// local RPC server (on unless turned off).
    pub discord_pages: Option<bool>,
    /// Applications whose programs may send game invites from the account,
    /// each allowed once in BACKCORD: its name, by its id.
    pub rpc_inviters: BTreeMap<String, String>,
    /// The Activities authorized with an account, each allowed once in
    /// BACKCORD, by the account's id and the application's (`1/2`).
    pub activity_grants: BTreeMap<String, ActivityGrant>,
    /// Discord: channels this account can't see listed locked, reading
    /// marked on Discord, idle shown while away.
    pub show_hidden_channels: bool,
    pub sync_discord_reads: Option<bool>,
    /// Kept from when going idle while away was a choice; BACKCORD no
    /// longer shows this account idle on its own.
    pub show_idle: Option<bool>,
    /// Game Activity's own games: an executable and what to show for it.
    pub game_executables: Vec<(String, String)>,
    /// Game Activity's status while playing, off unless turned on, and the
    /// status it sets (`application::STATUSES_WHILE_PLAYING`), Do Not
    /// Disturb unless another is chosen.
    pub status_while_playing: bool,
    pub playing_status: Option<String>,
    /// Ignore Activities: the games and activities kept off the profile by
    /// name, and with `only_allowed_activities` (off unless turned on), the
    /// only ones that show instead.
    pub ignored_activities: Vec<String>,
    pub allowed_activities: Vec<String>,
    pub only_allowed_activities: bool,
    /// About: looking for releases, nightlies among them, the release
    /// skipped, and the last told of in a notification.
    /// On unless turned off: a newer release is told of in a notification.
    pub check_for_updates: Option<bool>,
    pub update_nightlies: bool,
    /// Voice & video's advanced mode: BACKCORD's own audio extras show
    /// beside Discord's settings (off unless turned on); hidden, they
    /// still work as set.
    pub voice_advanced: Option<bool>,
    /// Extra features: hiding others' typing (Silent Typing; one's own is
    /// `share_typing`), and ignoring a channel's push to talk.
    pub hide_others_typing: Option<bool>,
    pub no_push_to_talk: Option<bool>,
    pub message_logger: Option<bool>,
    /// Security: Invisible Characters takes zero-width and direction
    /// characters out of what's sent (off unless turned on).
    pub invisible_chars: Option<bool>,
    /// Security: Suspicious Files warns of attachments that run or hide
    /// what they are (off unless turned on).
    pub suspicious_files: Option<bool>,
    /// Security: Image Metadata takes EXIF, XMP and the like out of the
    /// images sent (off unless turned on).
    pub strip_metadata: Option<bool>,
    /// Security: Anonymous File Names sends files with a random name (off
    /// unless turned on).
    pub anonymous_names: Option<bool>,
    /// Security: Link Scams marks messages with links to listed scam
    /// domains (off unless turned on).
    pub scam_links: Option<bool>,
    /// Security: Encrypted Messages reads and sends chats' encrypted
    /// messages with their passwords (off unless turned on).
    pub encrypted_messages: Option<bool>,
    /// Security: App Lock (off unless turned on), its password salted and
    /// hashed, and how long without use before it locks again, by
    /// `app_lock::AFTER`'s index.
    pub app_lock: Option<bool>,
    /// Security: Private Bookmarks, kept on this computer, encrypted.
    pub private_bookmarks: Option<bool>,
    /// Security: OpSec Autocorrect, for what's sent.
    pub opsec: Option<bool>,
    /// Security: Encrypted Archives, in Modify Attachment.
    pub encrypted_archives: Option<bool>,
    /// Security: Anon.li Drop, its API key, and how long drops last, by
    /// `anonli::EXPIRY_DAYS`'s index.
    pub anonli: Option<bool>,
    /// Security's Clean Delete: one's own messages edited to a dot first.
    pub clean_delete: Option<bool>,
    /// Extra Features' audio and video: Screen Share Alert, Silent Calls,
    /// Stream Bitrate
    /// (Mbit/s, none for Discord's), Custom Stream Preview (the picture's
    /// path) and SoundPad (its sounds' paths), each off unless turned on.
    pub screen_share_alert: Option<bool>,
    pub silent_calls: Option<bool>,
    /// Virtual Camera: a picture or GIF sent instead of the camera; off unless turned on.
    pub virtual_camera: Option<bool>,
    /// Unlock Embeds: linked media shows without an embed; off unless turned on.
    pub unlock_embeds: Option<bool>,
    /// Copy Anything: people's menus copy their name, username and status; off unless turned on.
    pub copy_anything: Option<bool>,
    /// Voice Watch: live streams and a voice log across servers; off unless turned on.
    pub voice_watch: Option<bool>,
    /// Call Timer: the call's length in its dock, and how long each person
    /// has been in a voice channel; on unless turned off.
    pub call_timer: Option<bool>,
    /// Voice Channel Search: `!` in the quick switcher lists every voice
    /// channel with who's in it, and Join; off unless turned on.
    pub voice_channel_search: Option<bool>,
    /// Friends in Voice: the friends list's button listing the friends in
    /// voice, to join; off unless turned on.
    pub friends_in_voice: Option<bool>,
    /// VC Panel Settings: the volumes and devices in the call's dock; off
    /// unless turned on.
    pub vc_panel_settings: Option<bool>,
    /// Video Download: links' menus save their video with yt-dlp; off unless turned on.
    pub video_download: Option<bool>,
    /// New Channel Alerts: a notification for each new server channel; off unless turned on.
    pub new_channel_alerts: Option<bool>,
    /// Hidden Flags: profiles list every account flag; off unless turned on.
    pub hidden_flags: Option<bool>,
    /// Fake Typing: shows as typing in the open channel while on; off unless turned on.
    pub fake_typing: Option<bool>,
    /// Name History: people's names are kept as they change; off unless turned on.
    pub name_history: Option<bool>,
    /// Local Nicknames: people's menus offer a name only this account sees; off unless turned on.
    pub local_nicknames: Option<bool>,
    /// Mark User: people's menus offer to mark them, red in voice with their name held; on unless turned off.
    pub mark_users: Option<bool>,
    /// Soundboard Everywhere: every server's sounds in any call, through the microphone where Discord wouldn't play them; off unless turned on.
    pub soundboard_everywhere: Option<bool>,
    /// Bulk Actions: off unless turned on.
    pub bulk_actions: Option<bool>,
    /// Free Voice Activity: push to talk isn't forced where a channel denies Use Voice Activity; off unless turned on.
    pub free_voice_activity: Option<bool>,
    pub stream_bitrate_on: Option<bool>,
    pub stream_bitrate: Option<u32>,
    pub custom_stream_preview_on: Option<bool>,
    pub custom_stream_preview: Option<String>,
    pub soundpad: Option<bool>,
    pub soundpad_sounds: Option<Vec<String>>,
    /// Status Cycler: on, its statuses, and every how many minutes.
    pub status_cycler: Option<bool>,
    /// Typing Friends: the Friends list shows who's typing to you.
    pub typing_friends: Option<bool>,
    pub status_cycler_statuses: Option<Vec<String>>,
    pub status_cycler_minutes: Option<u64>,
    pub anonli_api_key: Option<String>,
    pub anonli_days: Option<usize>,
    pub app_lock_password_hash: Option<String>,
    pub app_lock_after: Option<usize>,
    /// Split Long Messages: a message over Discord's limit goes in parts
    /// (on unless turned off).
    pub split_long_messages: Option<bool>,
    /// Send Queue: a message Discord holds back waits and goes again by
    /// itself (off unless turned on).
    pub send_queue: Option<bool>,
    /// Plugins: Original Images, Reverse Image Search and Save All
    /// Attachments (each off unless turned on).
    pub original_images: Option<bool>,
    pub reverse_image_search: Option<bool>,
    pub save_all_attachments: Option<bool>,
    /// Plugins: ZIP Preview, Split Large Files, Auto ZIP with its
    /// extensions, External Upload with its host (`file_hosts::HOSTS`).
    pub zip_preview: Option<bool>,
    pub pdf_preview: Option<bool>,
    pub link_check: Option<bool>,
    pub picture_in_picture: Option<bool>,
    pub split_files: Option<bool>,
    /// Compress Large Files: pictures and videos too large for a channel
    /// made smaller before they wait to go; on unless turned off.
    pub shrink_files: Option<bool>,
    pub account_windows: Option<bool>,
    /// Virtual Camera's picture or GIF, by its path.
    pub virtual_camera_file: Option<String>,
    /// Reveal Links: off unless turned on, as Discord shows none.
    pub reveal_links: Option<bool>,
    pub long_as_file: Option<bool>,
    pub stream_peek: Option<bool>,
    /// Hide Servers: on, the servers it hides by id, and the Hidden
    /// servers folder at the rail's end.
    pub hide_servers: Option<bool>,
    pub hidden_servers: Vec<String>,
    pub hidden_servers_folder: Option<bool>,
    /// Server Pinner: on, and the servers at the rail's top by id, the
    /// first pinned first.
    pub server_pinner: Option<bool>,
    pub pinned_servers: Vec<String>,
    /// Plugins' sections folded shut, by [`crate::settings::PluginGroup`] key.
    pub folded_plugin_groups: Vec<String>,
    /// Settings' sections folded shut: the column's groups (`nav/` and the
    /// group) and the pages' sections (the page and the heading).
    pub folded_settings: Vec<String>,
    /// The expression picker's sections folded shut: `emoji/` or
    /// `stickers/`, then `favorites`, `frequent`, the server's or pack's
    /// id, or Unicode's category.
    pub folded_picker: Vec<String>,
    /// Unread Count Badge: on, and counting in muted servers too.
    pub unread_count_badge: Option<bool>,
    pub unread_count_muted: Option<bool>,
    /// Message Peek: a DM's latest message under its name.
    pub message_peek: Option<bool>,
    /// User Voice Show: the member list marks who is in a voice channel.
    pub user_voice_show: Option<bool>,
    /// Channel Gallery: Gallery in conversations' menus.
    pub channel_gallery: Option<bool>,
    /// Auto Translate: on, and the channels and DMs it translates, by room id.
    pub auto_translate: Option<bool>,
    pub auto_translate_rooms: Vec<String>,
    /// Pop Out Chat (`chatwin.rs`): on, its windows opened again at the
    /// start, and new ones staying on top.
    pub chatwin: Option<bool>,
    pub chatwin_restore: Option<bool>,
    pub chatwin_on_top: Option<bool>,
    /// Floating Notes: on, and each conversation's notes by its room id.
    pub floating_notes: Option<bool>,
    pub notes_by_room: std::collections::HashMap<String, String>,
    /// Fun Commands.
    pub fun_commands: Option<bool>,
    /// Sent From My Uname.
    pub sent_from: Option<bool>,
    /// Keyboard Sounds, its switch by its place in
    /// `backcord_core::fun_sounds::Switch::ALL` (Classic unless chosen) and
    /// its volume in percent of the message sound's (100 unless set).
    pub keyboard_sounds: Option<bool>,
    /// Free Layout (`free_layout.rs`): the server list and the channel
    /// list at the window's right, the account panel at the channel list's
    /// top, the voice panel apart; each unset where it always was.
    pub ui_rail_right: Option<bool>,
    pub ui_sidebar_right: Option<bool>,
    pub ui_card_top: Option<bool>,
    pub ui_voice_apart: Option<bool>,
    /// Custom Icons (`icon_skins.rs`): each icon's picture, by the icon's
    /// name, as its file's name in `custom-icons/`.
    pub custom_icons: std::collections::BTreeMap<String, String>,
    /// The preset every icon is drawn from (`icons::Pack`'s key), unset
    /// for the default.
    pub icon_pack: Option<String>,
    pub keyboard_switch: Option<usize>,
    pub keyboard_volume: Option<u8>,
    /// Moyai.
    pub moyai: Option<bool>,
    /// Sound Triggers.
    pub sound_triggers: Option<bool>,
    /// Animalese.
    pub animalese: Option<bool>,
    /// Husk.
    pub husk: Option<bool>,
    /// Snowfall.
    pub snowfall: Option<bool>,
    /// Cursor Buddy.
    pub cursor_buddy: Option<bool>,
    /// Ghosted.
    pub ghosted: Option<bool>,
    /// Sound Triggers' words and emoji, separated by commas.
    pub sound_trigger_words: Option<String>,
    /// Husk's emoji.
    pub husk_emoji: Option<String>,
    /// Punishment Commands.
    pub punishment_commands: Option<bool>,
    /// Better Ban Reasons.
    pub better_ban_reasons: Option<bool>,
    /// Fast Delete Channels.
    pub fast_delete_channels: Option<bool>,
    /// Voice Chat Utilities.
    pub voice_chat_utilities: Option<bool>,
    /// Staff Scanner.
    pub staff_scanner: Option<bool>,
    /// Punishment Commands' prefix.
    pub punish_prefix: Option<String>,
    /// Better Ban Reasons' reasons, separated by semicolons.
    pub ban_reasons: Option<String>,
    /// Client Side Block: on, and the people it hides, by id as written.
    pub client_block: Option<bool>,
    pub client_blocked: Option<String>,
    /// Fast PFP.
    pub fast_pfp: Option<bool>,
    /// The profile and people plug-ins (`settings/pages/profile_plugins.rs`).
    pub always_expand_roles: Option<bool>,
    pub always_expand_profiles: Option<bool>,
    pub better_joined_date: Option<bool>,
    pub friendship_ranks: Option<bool>,
    pub no_profile_themes: Option<bool>,
    pub mutual_group_dms: Option<bool>,
    pub relationship_indicators: Option<bool>,
    pub user_notes: Option<bool>,
    pub user_flags: Option<bool>,
    pub better_role_dot: Option<bool>,
    pub last_online: Option<bool>,
    pub show_connections: Option<bool>,
    /// Blur NSFW.
    pub blur_nsfw: Option<bool>,
    /// Open in App.
    pub open_in_app: Option<bool>,
    /// Force Mono: calls play the same in both ears.
    pub force_mono: Option<bool>,
    /// Solo Audio: on, and the only people heard, by id as written.
    pub solo_audio: Option<bool>,
    pub solo_people: Option<String>,
    /// Universal Volume: on, and everyone's volume on the slider's scale
    /// (100 as they come).
    pub universal_volume: Option<bool>,
    pub universal_volume_level: Option<u32>,
    /// Stereo Guard: those sending stereo sound are silenced here.
    pub stereo_guard: Option<bool>,
    /// Ignore Calls: on, and the people and groups whose calls don't ring.
    pub ignore_calls: Option<bool>,
    pub ignored_callers: Option<String>,
    /// Camera Sounds: a sound as someone's camera turns on or off.
    pub camera_sounds: Option<bool>,
    /// Fake Mute Detector: a mark on those heard while muted.
    pub fake_mute_detector: Option<bool>,
    /// Disable Cameras: others' cameras off until turned on, one by one.
    pub disable_cameras: Option<bool>,
    /// Voice Double Click: a voice channel joins on a double click.
    pub voice_double_click: Option<bool>,
    /// Full Avatar Tiles: a call's tile without a camera filled with the avatar.
    pub full_avatar_tiles: Option<bool>,
    /// Click to Unmute: the mark of someone muted here unmutes them.
    pub click_to_unmute: Option<bool>,
    /// Random Voice: the command palette joins a random voice channel.
    pub random_voice: Option<bool>,
    /// Mic Test Button: the account card starts the mic test.
    pub mic_test_button: Option<bool>,
    /// Record My Mic: the command palette records the microphone to a file.
    pub record_mic: Option<bool>,
    /// Bigger Stream Preview: Stream Peek's preview twice as large.
    pub bigger_stream_preview: Option<bool>,
    /// Voice Buttons: Message and Mute beside someone in a voice channel.
    pub voice_buttons: Option<bool>,
    /// Testcord's small plugins (`backcord_core::tweaks`): on or off by
    /// key, and their texts by key.
    pub tweaks: BTreeMap<String, bool>,
    pub tweak_texts: BTreeMap<String, String>,
    /// The people plug-ins kept on this PC (`settings/pages/people_plus.rs`):
    /// on or off by key.
    pub people_plus: BTreeMap<String, bool>,
    /// Better Image Editor: the last picture and framing of each profile's
    /// avatar and banner (`crop_step.rs`).
    pub image_framings: BTreeMap<String, crate::crop_step::Framing>,
    /// Favorite Media.
    pub favorite_media: Option<bool>,
    /// Collapsible UI: on, and what Focus View hides beside the server list:
    /// the channel list (with the account card), else the account card.
    pub collapsible_ui: Option<bool>,
    pub collapse_channels: Option<bool>,
    pub collapse_card: Option<bool>,
    /// Status Presets: on, and the custom statuses kept, each its emoji and words.
    pub status_presets_on: Option<bool>,
    pub status_presets: Vec<(Option<String>, String)>,
    /// Timezones: on, and its lines of an id and a UTC offset.
    pub timezones: Option<bool>,
    pub user_timezones: Option<String>,
    /// Custom User Colors: on, and its lines of an id and a hex colour.
    pub custom_user_colors: Option<bool>,
    pub user_colors: Option<String>,
    /// Instant Screenshare.
    pub instant_screenshare: Option<bool>,
    /// Embedded URLs.
    pub embedded_urls: Option<bool>,
    /// Testcord 68-124, messages in chat: each plugin's switch, and the
    /// lists some of them keep as written.
    pub no_edited: Option<bool>,
    pub pin_icon: Option<bool>,
    pub word_count: Option<bool>,
    pub reply_timestamp: Option<bool>,
    pub tone_indicators: Option<bool>,
    pub magnet_cards: Option<bool>,
    pub song_link: Option<bool>,
    pub sort_reactions: Option<bool>,
    pub quick_reactions_on: Option<bool>,
    pub quick_reactions: Option<String>,
    pub all_message_buttons: Option<bool>,
    pub quick_mention: Option<bool>,
    pub export_message: Option<bool>,
    /// Silent Edit: its row in one's own messages' menu.
    pub silent_edit: Option<bool>,
    pub find_reply: Option<bool>,
    pub hide_messages: Option<bool>,
    pub last_active: Option<bool>,
    pub content_warning: Option<bool>,
    pub content_warned: Option<String>,
    pub url_highlighter: Option<bool>,
    pub url_patterns: Option<String>,
    pub unindent: Option<bool>,
    pub more_jumbo: Option<bool>,
    pub message_colors: Option<bool>,
    pub floor_relative: Option<bool>,
    pub image_link: Option<bool>,
    pub emoji_whitelist_on: Option<bool>,
    pub emoji_whitelist: Option<String>,
    /// Auto Translate's people, translated wherever they write: ids as written.
    pub auto_translate_people: Option<String>,
    /// Server Info.
    pub server_info: Option<bool>,
    /// Block Keywords: on, and its words as written, separated by commas.
    pub block_keywords: Option<bool>,
    pub blocked_words: Option<String>,
    /// The composer plug-ins (`settings/pages/compose_plus.rs`): each
    /// switch, and the settings of those with some.
    pub custom_commands_on: Option<bool>,
    pub custom_commands: Option<String>,
    pub more_commands: Option<bool>,
    pub auto_vaporwave: Option<bool>,
    pub signature_on: Option<bool>,
    pub signature: Option<String>,
    pub word_guard: Option<bool>,
    pub word_guard_words: Option<String>,
    pub word_guard_blocks: Option<bool>,
    /// Secret Guard, Undo Send and Confirm Mass Mentions
    /// (`settings/pages/sendguard_settings.rs`): each switch and its
    /// settings. Secret Guard's kinds are on unless turned off.
    pub secret_guard: Option<bool>,
    pub secret_guard_tokens: Option<bool>,
    pub secret_guard_keys: Option<bool>,
    pub secret_guard_private_keys: Option<bool>,
    pub secret_guard_cards: Option<bool>,
    pub secret_guard_passwords: Option<bool>,
    pub secret_guard_blocks: Option<bool>,
    pub secret_guard_patterns: Option<String>,
    pub undo_send: Option<bool>,
    pub undo_send_secs: Option<u64>,
    pub undo_send_custom: Option<bool>,
    pub undo_send_written: Option<String>,
    pub confirm_mentions: Option<bool>,
    pub confirm_mentions_always: Option<bool>,
    pub confirm_mentions_roles: Option<bool>,
    /// It asks only for roles with more loaded members than this, as
    /// written.
    pub confirm_mentions_roles_over: Option<String>,
    pub plus_reacts: Option<bool>,
    pub sed_edit: Option<bool>,
    pub message_burst: Option<bool>,
    pub message_burst_secs: Option<u64>,
    pub repeat_message: Option<bool>,
    pub compose_mode: Option<bool>,
    pub gif_paste: Option<bool>,
    pub gif_favorites_first: Option<bool>,
    pub better_upload: Option<bool>,
    pub chat_buttons: Option<bool>,
    pub keep_picker_open: Option<bool>,
    pub favorite_emoji_first: Option<bool>,
    pub no_server_emoji: Option<bool>,
    /// The small plug-ins of `settings/pages/chat_extras_page.rs`: on, and
    /// their settings as written, by key.
    pub mp1_on: BTreeMap<String, bool>,
    pub mp1_text: BTreeMap<String, String>,
    /// New User Indicator.
    pub new_user_indicator: Option<bool>,
    /// Mute All Servers.
    pub mute_all_servers: Option<bool>,
    /// The tweaks of `settings/pages/tweaks.rs`, each off unless turned on:
    /// Channel Badges, Clean Channel Names, Cleaner Channel Groups, No Role
    /// Headers, Member Count, No Pending Count, No DM While Streaming,
    /// XSOverlay, Voice Alerts (with its friends, on unless turned off, and
    /// its people's ids as written), Anti Mod and Typing Alerts (with its
    /// names as written).
    pub channel_badges: Option<bool>,
    pub clean_channel_names: Option<bool>,
    pub cleaner_channel_groups: Option<bool>,
    pub no_role_headers: Option<bool>,
    pub member_count_voice: Option<bool>,
    pub no_pending_count: Option<bool>,
    pub no_dm_while_streaming: Option<bool>,
    pub xs_overlay: Option<bool>,
    pub voice_alerts: Option<bool>,
    pub voice_alerts_friends: Option<bool>,
    pub voice_alert_people: Option<String>,
    pub anti_mod: Option<bool>,
    pub typing_alerts: Option<bool>,
    pub typing_alert_names: Option<String>,
    /// Status Alerts (`settings/pages/localedit.rs`): on, whether every
    /// friend tells and of which events, the people chosen by user id with
    /// their name and events, the cooldown in seconds as written, and
    /// whether it sounds.
    pub status_alerts: Option<bool>,
    pub status_alerts_friends: Option<bool>,
    pub status_alerts_friend_events: Option<u8>,
    pub status_alert_people: BTreeMap<String, (String, u8)>,
    pub status_alerts_cooldown: Option<String>,
    pub status_alerts_sound: Option<bool>,
    /// Status Alerts stay quiet in Do Not Disturb, unless turned off.
    pub status_alerts_dnd: Option<bool>,
    /// Local Edits: on; and what its dialog is editing, which isn't kept.
    pub local_edits: Option<bool>,
    #[serde(skip)]
    pub localedit_target: Option<crate::settings::localedit::Target>,
    /// Invite Defaults, with its time and uses as places in
    /// `INVITE_AGES` and `INVITE_USES`.
    pub invite_defaults: Option<bool>,
    pub invite_default_age: Option<usize>,
    pub invite_default_uses: Option<usize>,
    /// Compact Compose.
    pub compact_compose: Option<bool>,
    /// Auto Theme Switcher, with its day's and night's themes by id and
    /// when the day and the night start, as written (`HH:MM`).
    pub auto_theme: Option<bool>,
    pub day_theme: Option<String>,
    pub night_theme: Option<String>,
    pub day_from: Option<String>,
    pub night_from: Option<String>,
    pub quote_image: Option<bool>,
    pub timed_messages: Option<bool>,
    /// Timed Messages' time, a place in its choices.
    pub timed_after: Option<usize>,
    /// The plug-ins for writing and messages (`settings/pages/composing.rs`),
    /// each off unless turned on: Quick Reply; Message Click Actions, with
    /// its double click and its click with Backspace held (on unless turned
    /// off); Reply Ping Control, with its mode (0 as usual, 1 always, 2
    /// never) and its lists of ids as written; Silent Message Toggle, and
    /// whether its bell stays lit after a message; Text Replace and its
    /// rules; Scheduled Messages.
    pub quick_reply: Option<bool>,
    pub click_actions: Option<bool>,
    pub click_double: Option<bool>,
    pub click_delete: Option<bool>,
    pub reply_ping_control: Option<bool>,
    pub reply_ping_mode: Option<u8>,
    pub reply_ping_always: Option<String>,
    pub reply_ping_never: Option<String>,
    pub silent_toggle: Option<bool>,
    pub silent_toggle_stays: Option<bool>,
    pub text_replace: Option<bool>,
    pub text_replace_rules: Option<Vec<backcord_core::text_replace::Rule>>,
    pub scheduled_messages: Option<bool>,
    /// Quick Delete, Send Timestamps with its key that turns the times
    /// written in the draft into timestamps, and Game Activity Toggle
    /// (`settings/pages/quick_tools.rs`), each off unless turned on.
    pub quick_delete: Option<bool>,
    pub send_timestamps: Option<bool>,
    pub timestamp_keys: Option<bool>,
    pub game_activity_toggle: Option<bool>,
    pub local_decoration_on: Option<bool>,
    /// Local Decoration's SKU.
    pub local_decoration: Option<String>,
    /// LarpCord (on unless turned off) and its pencil on the title bar, by
    /// the Inbox (shown unless turned off); each account's local profile,
    /// by its user id; and the profiles saved, newest first
    /// (`larpcord.rs`).
    pub larpcord: Option<bool>,
    pub larpcord_button: Option<bool>,
    /// Word Suggestions over the composer (`predict.rs`).
    pub word_suggestions: Option<bool>,
    /// Context Larp's joke actions in people's and messages' menus.
    pub context_larp: Option<bool>,
    pub larpcord_profiles: std::collections::BTreeMap<String, crate::larpcord::Larp>,
    pub larpcord_saved: Vec<crate::larpcord::Saved>,
    /// Summon Henchmen: the saved accounts unticked in its button's menu,
    /// left out of the summons, by id.
    pub henchmen_skip: Vec<String>,
    /// Summon Henchmen: they stay in the channel once the person leaves
    /// voice, ticked in its button's menu; off, they leave with them.
    pub henchmen_stay: bool,
    /// Summon Henchmen: they show their camera on, filming nothing.
    pub henchmen_camera: bool,
    /// Summon Henchmen: they go live with a 2 by 2 black picture at one
    /// frame a second.
    pub henchmen_live: bool,
    /// Summon Henchmen: each keeps the Auto Voice Status in a channel of
    /// its own.
    pub henchmen_voice_status: bool,
    /// Backy Scanner's Send Trail (`backy.rs`): Record what I send, off
    /// unless turned on; the purge's target, by its place in
    /// `send_trail::Target::ALL` (all unless chosen); Protect all DMs, off
    /// unless turned on; the DM channels and people protected, ids written
    /// with commas; and Backy activity's clock on the title bar, hidden
    /// unless shown.
    pub send_trail: Option<bool>,
    pub send_trail_target: Option<usize>,
    pub send_trail_protect_dms: Option<bool>,
    pub send_trail_protected_channels: Option<String>,
    pub send_trail_protected_users: Option<String>,
    pub backy_activity_button: Option<bool>,
    /// Backy Scanner's Presence Lab and its Log presence changes; Mutual
    /// Scanner, the servers it scans (the window's server ids), Include
    /// bots and Skip existing friends: each off unless turned on
    /// (`backy/`). The people followed and what's found stay in the core,
    /// sealed for the login.
    pub presence_lab: Option<bool>,
    pub presence_lab_presence: Option<bool>,
    pub mutual_scanner: Option<bool>,
    pub mutual_scanner_servers: Vec<String>,
    pub mutual_scanner_bots: Option<bool>,
    pub mutual_scanner_skip_friends: Option<bool>,
    /// Backy Scanner's Stalking (`backy/stalking.rs`): on (off unless
    /// turned on), its monitoring warning answered once, Stalker's
    /// switches by their own names (each its default until changed), and
    /// the targets, user ids written apart by commas.
    pub stalking: Option<bool>,
    pub stalking_warned: Option<bool>,
    pub stalking_switches: BTreeMap<String, bool>,
    pub stalking_targets: Option<String>,
    pub role_colors_everywhere: Option<bool>,
    /// Messages' Code block colours (on unless turned off) and Markdown
    /// Tables (off unless turned on).
    pub code_colours: Option<bool>,
    pub markdown_tables: Option<bool>,
    /// Show Me Your Name with its format (a place in
    /// `name_tags::NAME_FORMATS`), Show Roles in Chat, and Staff Tags with
    /// the staff it marks (each of those on unless turned off).
    pub show_me_your_name: Option<bool>,
    pub name_format: Option<usize>,
    pub roles_in_chat: Option<bool>,
    pub staff_tags: Option<bool>,
    pub staff_owner: Option<bool>,
    pub staff_admin: Option<bool>,
    pub staff_moderator: Option<bool>,
    pub message_preview: Option<bool>,
    pub voice_narrator: Option<bool>,
    pub voice_stats: Option<bool>,
    pub auto_zip: Option<bool>,
    pub auto_zip_types: Option<String>,
    pub file_hosts: Option<bool>,
    pub file_host: Option<usize>,
    /// External Upload's own host (`file_hosts::CustomHost`): its upload
    /// address, Authorization, file field and link path.
    pub file_host_url: Option<String>,
    pub file_host_token: Option<String>,
    pub file_host_field: Option<String>,
    pub file_host_link: Option<String>,
    /// Message Logger keeps one's own messages too.
    pub message_logger_own: Option<bool>,
    /// Anti Antilog, with Message Logger.
    pub anti_antilog: Option<bool>,
    /// Message Logger's log: kept after a restart, deleted messages' files
    /// kept (both on unless turned off) in so many MB, bots and the people,
    /// channels and servers written by id left out, and ghost pings told
    /// of (on unless turned off).
    pub message_log_keep: Option<bool>,
    pub message_log_files: Option<bool>,
    pub message_log_space: Option<u64>,
    pub message_log_ignore_bots: Option<bool>,
    pub message_log_users: Option<String>,
    pub message_log_channels: Option<String>,
    pub message_log_servers: Option<String>,
    pub ghost_ping_alert: Option<bool>,
    /// What an older BACKCORD kept for where people are online, when one
    /// switch did that and Emulate Platforms: turning Emulate Platforms off
    /// turned the marks off with it, so it's ignored and
    /// `show_platforms` says now.
    pub platform_indicators: Option<bool>,
    /// Platform Indicators: where people are online shows beside their
    /// names (on unless turned off).
    pub show_platforms: Option<bool>,
    /// Emulate Platforms: the platform this account says it is, one past
    /// its index in `Emulated::ALL` (none unless chosen). The
    /// `emulation_depth` an older BACKCORD kept is ignored.
    pub emulated_platform: Option<usize>,
    /// Anti-Disconnect (off unless turned on), and Follow in people's menus
    /// (on unless turned off).
    pub anti_disconnect: Option<bool>,
    /// Rejoin Voice: the voice channel left open at a restart or a crash is
    /// joined again (on unless turned off).
    pub rejoin_voice: Option<bool>,
    pub follow_voice: Option<bool>,
    /// Auto Unmute (off unless turned on).
    pub auto_unmute: Option<bool>,
    /// Auto Voice Status (off unless turned on), and the status it keeps,
    /// as written: Markdown, custom emoji by their `:name:`.
    pub auto_voice_status: Option<bool>,
    pub auto_voice_status_text: Option<String>,
    /// The status for channels without other servers' emoji, Learn Mode,
    /// and the channels left alone, by their ids.
    pub auto_voice_status_plain: Option<String>,
    pub auto_voice_status_learn: Option<bool>,
    pub auto_voice_status_excluded: Option<String>,
    /// Custom Activity (off unless turned on), and what it shows.
    pub custom_activity: Option<bool>,
    pub custom_activity_data: Option<backcord_core::extras::CustomActivity>,
    /// Music Rich Presence (off unless turned on), and its service, name
    /// and key.
    pub music_presence: Option<bool>,
    pub music_presence_data: Option<backcord_core::extras::MusicPresence>,
    /// Anti Nickname Change (off unless turned on).
    pub keep_nickname: Option<bool>,
    /// Anti Group Call (off unless turned on).
    pub anti_group_call: Option<bool>,
    /// Room mode (off unless turned on): people heard from where they're
    /// put around this account, `backcord_core::room`.
    pub room_mode: Option<bool>,
    /// Auto Delete (off unless turned on), and how long after sending, by
    /// its place in the dialog's times (5 minutes unless chosen); and when
    /// it was last turned on or off, in Unix ms: what was sent before stays.
    pub auto_delete: Option<bool>,
    pub auto_delete_after: Option<usize>,
    pub auto_delete_since: Option<u64>,
    /// Auto-bump (off unless turned on): DISBOARD's /bump in the channel
    /// with this id, the Discord account that set it up, which it bumps as
    /// alone, and when it last bumped, in Unix ms, so a restart waits from
    /// it.
    pub auto_bump: Option<bool>,
    pub auto_bump_channel: Option<String>,
    pub auto_bump_user: Option<String>,
    pub auto_bump_last: Option<u64>,
    /// Message Link Previews: a card of each Discord message a message
    /// links to under it (on unless turned off).
    pub message_link_previews: Option<bool>,
    /// Play videos in messages: a YouTube, TikTok or Instagram card's video
    /// plays in its place (on unless turned off).
    pub web_videos: Option<bool>,
    /// Relationship Notifier (on unless turned off), and which removals it
    /// tells of, each on unless turned off: by friends, of friend requests,
    /// from group DMs and servers, and those while BACKCORD was closed.
    pub relationship_notifier: Option<bool>,
    pub relationship_friends: Option<bool>,
    pub relationship_requests: Option<bool>,
    pub relationship_groups: Option<bool>,
    pub relationship_servers: Option<bool>,
    pub relationship_offline: Option<bool>,
    /// Fake Nitro (off unless turned on), the size its emoji links ask for
    /// (`fake_nitro::SIZES` by index), whether its links go masked, and
    /// whether links to emoji that come show as emoji (both on unless
    /// turned off).
    pub fake_nitro: Option<bool>,
    pub fake_nitro_size: Option<usize>,
    pub fake_nitro_masked: Option<bool>,
    pub fake_nitro_received: Option<bool>,
    /// Badge Spoofer (off unless turned on): the badges ticked, a bit each
    /// by their place in `badge_spoofer::BADGES`; the houses, Nitro levels
    /// and boost levels ticked, the same way in their lists; and whether the
    /// real badges show too (on unless turned off). The single house, Nitro
    /// and boost of before (none for 0, else the one after it) are read
    /// while the ticked ones haven't been kept yet.
    pub badge_spoofer: Option<bool>,
    pub badge_spoofer_badges: Option<u32>,
    pub badge_spoofer_houses: Option<u32>,
    pub badge_spoofer_nitros: Option<u32>,
    pub badge_spoofer_boosts: Option<u32>,
    pub badge_spoofer_house: Option<usize>,
    pub badge_spoofer_nitro: Option<usize>,
    pub badge_spoofer_boost: Option<usize>,
    pub badge_spoofer_real: Option<bool>,
    /// Questify (off unless turned on), and its settings.
    pub questify: Option<bool>,
    /// BadgeFarmer (off unless turned on).
    pub badge_farmer: Option<bool>,
    /// Summon Henchmen's button in calls (off unless turned on).
    pub summon_henchmen: Option<bool>,
    pub questify_settings: crate::questify::Settings,
    /// Security: the proxy, whether it's used, and the encrypted DNS
    /// (`pages::security::DNS` by index after the system's, then one's own).
    pub proxy_on: Option<bool>,
    pub proxy: Option<String>,
    pub dns: Option<usize>,
    pub dns_custom: Option<String>,
    pub clickable_roles: Option<bool>,
    /// Permissions Viewer: Permissions in the menus of members, servers,
    /// channels and categories, and on a role's card.
    pub permissions_viewer: Option<bool>,
    /// View Icons, and the format (`icon_viewer::FORMATS`) and size
    /// (`icon_viewer::SIZES`) it asks for, by index.
    pub view_icons: Option<bool>,
    pub icon_format: Option<usize>,
    pub icon_size: Option<usize>,
    /// Stream Proof: its button shown, where (`stream_proof::LOCATIONS`),
    /// Blackout Stream, Local Blur and Auto Stream Proof.
    pub stream_proof: Option<bool>,
    pub stream_proof_location: Option<usize>,
    pub stream_proof_blackout: Option<bool>,
    pub stream_proof_blur: Option<bool>,
    pub stream_proof_auto: Option<bool>,
    /// Stream Proof comes on while OBS or XSplit runs; only when chosen.
    pub stream_proof_programs: Option<bool>,
    /// Stream Proof's personal info (email, phone, sessions, linked
    /// accounts, invite links) and notifications held back while it's on;
    /// both unless turned off.
    pub stream_proof_private: Option<bool>,
    pub stream_proof_quiet: Option<bool>,
    pub skipped_update: Option<String>,
    /// The release whose banner over the conversation was dismissed.
    pub dismissed_update: Option<String>,
    pub announced_update: Option<String>,
    /// The message and server plug-ins (`settings/pages/server_plugins.rs`).
    pub auto_jump_to_message: Option<bool>,
    pub dead_members: Option<bool>,
    pub reaction_tracker: Option<bool>,
    pub show_badges_in_chat: Option<bool>,
    pub time_a_log: Option<bool>,
    pub save_user_gifs: Option<bool>,
    pub better_invites: Option<bool>,
    pub boost_counts: Option<bool>,
    pub mutual_server_members: Option<bool>,
    pub server_pruner: Option<bool>,
    pub context_menu_select_fix: Option<bool>,
    pub who_reacted: Option<bool>,
    /// The look plug-ins (`settings/pages/look_plugins.rs`): on, and their
    /// settings as written, by key.
    pub look_on: BTreeMap<String, bool>,
    pub look_text: BTreeMap<String, String>,
    /// The plug-ins of `settings/pages/view_extras_page.rs`: on, and their
    /// settings as written, by key.
    pub mp3_on: BTreeMap<String, bool>,
    pub mp3_text: BTreeMap<String, String>,
    /// The "mp4" plug-ins (`settings/pages/call_rules_page.rs`): on, and their
    /// settings as written, by key.
    pub mp4_on: BTreeMap<String, bool>,
    pub mp4_text: BTreeMap<String, String>,
    /// Keep Awake in Calls: on, and whether the display stays on too (it
    /// does unless turned off).
    pub sysplus_keep_awake: Option<bool>,
    pub sysplus_awake_display: Option<bool>,
    /// The "text_extras" plug-ins' switches and settings as written, by key
    /// (`settings/pages/text_extras_page.rs`).
    pub mp2_on: BTreeMap<String, bool>,
    pub mp2_text: BTreeMap<String, String>,
    /// The plug-ins of `settings/pages/guard_extras_page.rs`: on, and their
    /// settings as written, by key.
    pub mp5_on: BTreeMap<String, bool>,
    pub mp5_text: BTreeMap<String, String>,
    /// The small tools of `settings/pages/small_tools_page.rs`: on, and their
    /// settings as written, by key.
    pub mp6_on: BTreeMap<String, bool>,
    pub mp6_text: BTreeMap<String, String>,
    /// The plug-ins of `settings/pages/image_extras_page.rs`: on, and their
    /// settings as written, by key.
    pub mq1_on: BTreeMap<String, bool>,
    pub mq1_text: BTreeMap<String, String>,
    /// The plug-ins of `settings/pages/compose_extras_page.rs`: on, and their
    /// settings as written, by key; and Remember Reading Position's places,
    /// a conversation and the message read there, the oldest first.
    pub mq2_on: BTreeMap<String, bool>,
    pub mq2_text: BTreeMap<String, String>,
    pub mq2_places: Vec<(String, String)>,
    /// The plug-ins of `settings/pages/reply_extras_page.rs`: on, and their
    /// settings as written, by key.
    pub mq3_on: BTreeMap<String, bool>,
    pub mq3_text: BTreeMap<String, String>,
    /// The integrations of `settings/pages/outside_services_page.rs`: on, and their
    /// settings as written, by key.
    pub mq4_on: BTreeMap<String, bool>,
    pub mq4_text: BTreeMap<String, String>,
    /// The plug-ins of `settings/pages/inspect_tools_page.rs`: on, and their
    /// settings as written, by key.
    pub mq5_on: BTreeMap<String, bool>,
    pub mq5_text: BTreeMap<String, String>,
    /// The plugins of `settings/pages/call_extras_page.rs`: on, and their
    /// settings as written, by key.
    pub mq6_on: BTreeMap<String, bool>,
    pub mq6_text: BTreeMap<String, String>,
    /// The plug-ins of `settings/pages/sound_extras_page.rs`: on, and their
    /// settings as written, by key.
    pub mq7_on: BTreeMap<String, bool>,
    pub mq7_text: BTreeMap<String, String>,
    /// The plug-ins of `settings/pages/channel_extras_page.rs`: on, and their
    /// settings as written, by key.
    pub mq8b_on: BTreeMap<String, bool>,
    pub mq8b_text: BTreeMap<String, String>,
    /// Solo media and Solo testo (`settings/pages/purge_plugins.rs`):
    /// on, and others' messages too, by key; each one's own time as
    /// written; and the chats they run in, as the core has them.
    pub auto_purge_on: BTreeMap<String, bool>,
    pub auto_purge_text: BTreeMap<String, String>,
    pub auto_purges: Vec<backcord_core::auto_purge::AutoPurgeChat>,
    /// The plugins of `settings/pages/automation_extras_page.rs`: on, and their
    /// settings as written, by key.
    pub mq9_on: BTreeMap<String, bool>,
    pub mq9_text: BTreeMap<String, String>,
    /// The look and access plug-ins of `settings/pages/look_extras_page.rs`:
    /// on, and their settings as written, by key.
    pub mq10_on: BTreeMap<String, bool>,
    pub mq10_text: BTreeMap<String, String>,
    /// The system tools of `settings/pages/system_tools_page.rs`: on, and their
    /// settings as written, by key.
    pub mq11_on: BTreeMap<String, bool>,
    pub mq11_text: BTreeMap<String, String>,
    /// The plugins of `settings/pages/web_extras_page.rs`: on, and their
    /// settings as written, by key.
    pub mr2_on: BTreeMap<String, bool>,
    pub mr2_text: BTreeMap<String, String>,
    /// The call tools of `settings/pages/call_tools_page.rs`: on, and their
    /// settings as written, by key.
    pub mr1_on: BTreeMap<String, bool>,
    pub mr1_text: BTreeMap<String, String>,
    /// The fun and look plug-ins of `settings/pages/fun_extras_page.rs`: on,
    /// and their settings as written, by key.
    pub mr3_on: BTreeMap<String, bool>,
    pub mr3_text: BTreeMap<String, String>,
    /// The developer tools of `settings/pages/developer_tools_page.rs`: on, and
    /// their settings as written, by key.
    pub mr5_on: BTreeMap<String, bool>,
    pub mr5_text: BTreeMap<String, String>,
    /// The ways to run BACKCORD beside its window, of
    /// `settings/pages/outside_window_page.rs`: on, and their settings as
    /// written, by key; the command line and headless mode read them too.
    pub mr4_on: BTreeMap<String, bool>,
    pub mr4_text: BTreeMap<String, String>,
    /// Security's Hardening (`hardening.rs`). Block embeds from unknown
    /// sites (off unless set) and its allowlist, one site a line
    /// (`hardening::EMBED_DOMAINS` unless written).
    pub block_embeds: Option<bool>,
    pub embed_domains: Option<String>,
    /// The request firewall (off unless set), its exact lists (empty unless
    /// written), its wildcard blocklist and patterns (the defaults unless
    /// written), and Record blocked events (on unless set).
    pub firewall: Option<bool>,
    pub firewall_blocked_urls: Option<String>,
    pub firewall_allowed_urls: Option<String>,
    pub firewall_wildcards: Option<String>,
    pub firewall_blocked_patterns: Option<String>,
    pub firewall_allowed_patterns: Option<String>,
    pub firewall_log_blocks: Option<bool>,
    /// Record network requests (off unless set), how long they're kept (by
    /// its place in `hardening::RETENTIONS`, 15 minutes unless chosen) and
    /// how many (2000 unless set).
    pub request_log: Option<bool>,
    pub request_log_retention: Option<usize>,
    pub request_log_limit: Option<usize>,
    /// Allow camera, microphone and screen sharing (each on unless set),
    /// Block the microphone outside calls (off unless set).
    pub allow_camera: Option<bool>,
    pub allow_microphone: Option<bool>,
    pub allow_screen: Option<bool>,
    pub block_mic_outside_calls: Option<bool>,
    /// Release push-to-talk when BACKCORD loses focus (off unless set), and
    /// its time limit in seconds (60 unless set).
    pub ptt_release_on_blur: Option<bool>,
    pub ptt_limit: Option<u32>,
    /// Block unsafe links (on unless set), and the browser links open in,
    /// by its name and program; the system's unless chosen.
    pub block_unsafe_links: Option<bool>,
    pub links_browser: Option<String>,
    pub links_browser_path: Option<String>,
}

/// When GIFs, animated emoji and stickers play, as Messages' choice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Animate {
    /// While BACKCORD's window has the focus.
    Focused,
    /// Whenever they're in sight, as they do until another is chosen: only
    /// a choice made is written to `layout.json`.
    #[default]
    Always,
    Never,
    /// Only what's in the message under the pointer.
    Pointed,
}

impl Prefs {
    /// Takes what the theme `id` has for the settings never set, as it
    /// becomes the one shown.
    pub fn take_theme(&mut self, id: &str) {
        let defaults = backcord_core::theme::defaults(id);
        if self.defaults != defaults {
            self.defaults = defaults;
            backcord_iced_kit::style::set_glow(self.ring_glow());
        }
    }

    /// The neon rings' intensity, 0 to 100.
    pub fn ring_glow(&self) -> u8 {
        self.neon_glow
            .or(self.defaults.neon_glow)
            .unwrap_or(backcord_iced_kit::style::DEFAULT_GLOW)
    }

    /// Whether Neon icons and text is on.
    pub fn neon_icons_on(&self) -> bool {
        self.neon_icons.unwrap_or(self.defaults.neon_icons)
    }

    /// Neon icons and text's intensity, whether or not it's on.
    pub fn neon_icons_level(&self) -> u8 {
        self.neon_icons_glow
            .or(self.defaults.neon_icons_glow)
            .unwrap_or(crate::pictures::NEON_ICONS)
    }

    /// The status a game played sets: none while it's off.
    pub fn status_while_playing(&self) -> Option<String> {
        self.status_while_playing.then(|| {
            self.playing_status
                .clone()
                .filter(|status| {
                    backcord_core::application::STATUSES_WHILE_PLAYING.contains(&status.as_str())
                })
                .unwrap_or_else(|| "dnd".to_owned())
        })
    }

    /// Badge Spoofer's settings, as the core takes them.
    pub fn badge_spoofer(&self) -> backcord_core::badge_spoofer::BadgeSpoofer {
        use backcord_core::badge_spoofer::{BOOSTS, BadgeSpoofer, HOUSES, NITRO};
        // Bits past the list's end are none; without ticked ones kept yet,
        // the single one chosen before.
        let level = |ticked: Option<u32>, before: Option<usize>, list: &[_]| {
            let all = (1u32 << list.len()) - 1;
            let mask = ticked.unwrap_or_else(|| {
                before
                    .filter(|chosen| (1..=list.len()).contains(chosen))
                    .map_or(0, |chosen| 1 << (chosen - 1))
            });
            u16::try_from(mask & all).unwrap_or(0)
        };
        BadgeSpoofer {
            on: self.badge_spoofer.unwrap_or(false),
            badges: self.badge_spoofer_badges.unwrap_or(0),
            house: level(self.badge_spoofer_houses, self.badge_spoofer_house, &HOUSES),
            nitro: level(self.badge_spoofer_nitros, self.badge_spoofer_nitro, &NITRO),
            boost: level(self.badge_spoofer_boosts, self.badge_spoofer_boost, &BOOSTS),
            keep_real: self.badge_spoofer_real.unwrap_or(true),
        }
    }

    /// Whether Voice & video shows BACKCORD's own audio extras: off unless
    /// turned on.
    pub fn voice_advanced(&self) -> bool {
        self.voice_advanced.unwrap_or(false)
    }

    /// Whether BACKCORD looks for newer releases: on unless turned off.
    pub fn checks_updates(&self) -> bool {
        self.check_for_updates.unwrap_or(true)
    }

    /// The profile switches, each on unless turned off.
    pub fn cosmetics(&self) -> backcord_core::application::Cosmetics {
        let default = backcord_core::application::Cosmetics::default();
        backcord_core::application::Cosmetics {
            effects: self.profile_effects.unwrap_or(default.effects),
            decorations: self.decorations.unwrap_or(default.decorations),
            moving: self.moving_cosmetics.unwrap_or(default.moving),
            name_styles: self.name_styles.unwrap_or(default.name_styles),
            server_tags: self.server_tags.unwrap_or(default.server_tags),
            frames: self.profile_frames.unwrap_or(default.frames),
        }
    }

    /// Hands the date's order and the clock to what formats times.
    pub fn apply_clock(&self) {
        use backcord_core::clock;
        clock::set_date_format(self.date_format.and_then(|index| {
            clock::DateFormat::ALL
                .get(usize::try_from(index).ok()?)
                .copied()
        }));
        // After the date's order, which Discord's timestamps follow.
        clock::set_twelve_hour_clock(self.twelve_hour_clock);
    }
}

/// Voice's settings in `layout.json`, which the core is told of as the
/// window opens ([`Voice::apply`]), and Settings' Voice & video changes.
#[derive(Default, serde::Deserialize)]
#[serde(default)]
pub struct Voice {
    pub noise_suppression: backcord_core::noise::Suppressor,
    pub noise_strength: backcord_core::noise::Strength,
    /// How far calls take the speakers' echo out of the microphone: 0 off,
    /// 1 normal, 2 strong (the default).
    pub echo_reduction: Option<u8>,
    /// Discord calls send the microphone untouched at 320 kbit/s.
    pub studio_voice: bool,
    /// Studio mode's bit rate in kbit/s, 1 to 510; 320 unless chosen.
    pub studio_bitrate: Option<u16>,
    /// Discord calls send the microphone widened: on unless turned off
    /// ([`Voice::microphone_wide`]). Kept under its own key: the old
    /// `microphone_wide`, off by default then, isn't read, so a widener
    /// never touched comes on with the new default.
    pub stereo_widener: Option<bool>,
    /// How wide the widener makes it, in percent; 20 unless set (75, the
    /// old default, was never kept, so it also reads as 20).
    pub microphone_width: Option<u8>,
    /// Where the microphone sounds in the listeners' ears, in percent from
    /// -100 (the left alone) to 100 (the right); the middle unless set.
    pub microphone_pan: Option<i8>,
    /// The bit depth Discord calls send the microphone at, 1 to 32 (float);
    /// 32 unless set.
    pub microphone_bits: Option<u8>,
    /// Streams go out without the computer's sound; with it unless set.
    pub stream_without_sound: bool,
    /// The one application a shared screen's sound comes from, by program
    /// name; every application's unless set.
    #[serde(default)]
    pub stream_app: Option<String>,
    /// The microphone's pitch in Discord calls, in semitones; as it is
    /// unless set.
    pub microphone_pitch: Option<i8>,
    /// The rate Discord calls sample the microphone down to, in Hz; 48 000
    /// unless set.
    pub microphone_rate: Option<u32>,
    /// The quietest speech Discord calls send, in dBFS.
    pub input_sensitivity: Option<i32>,
    /// Calls find that from the room's noise instead: unless chosen, as
    /// long as none was set ([`Voice::finds_sensitivity`]).
    pub automatic_sensitivity: Option<bool>,
    /// The input profile Custom chosen, though its settings may be another
    /// profile's; and Custom's settings while another profile is on.
    pub input_custom: bool,
    pub custom_input: Option<InputSettings>,
    /// Attenuation: how far other applications, and the streams watched,
    /// go down while people in a call talk, in percent; and whether this
    /// account's talking (off unless set) and the others' (on) do it.
    pub attenuation: Option<u8>,
    pub stream_attenuation: Option<u8>,
    pub attenuate_speaking: bool,
    pub attenuate_others: Option<bool>,
    /// The applications attenuation leaves alone, by program name.
    pub attenuation_spares: Vec<String>,
    /// Quality of Service: calls mark their packets as voice.
    pub quality_of_service: bool,
    /// This account's verification codes stay the same from call to call.
    pub persistent_codes: bool,
    /// Push to talk, its keybind and its release delay in ms.
    pub input_mode: InputMode,
    pub push_to_talk_key: Option<Shortcut>,
    pub push_to_talk_release_delay: Option<u32>,
    /// How loud calls send the microphone and play, as sliders'
    /// percentages: the microphone from 0% to 400%, the speakers to 200%;
    /// 100% unless changed.
    pub microphone_volume: Option<u16>,
    pub speaker_volume: Option<u16>,
    /// The voice limiter's ceiling, in dBFS, from -40; off unless set below 0.
    pub voice_limit: Option<i8>,
    /// People's voices in calls are evened out; off unless set.
    pub voice_level: bool,
    /// People's voices go through the voice compressor; off unless set.
    pub voice_compressor: bool,
    /// The compressor's preset: 0 Light, 1 Medium, 2 Strong; Medium unless
    /// set.
    pub voice_compressor_preset: Option<u8>,
    /// People's voices go through the de-esser, after the compressor; off
    /// unless set.
    pub voice_deesser: bool,
    /// People's voices go through noise reduction, before the limiter; off
    /// unless set.
    pub voice_denoise: bool,
    /// That noise reduction is Low latency's RNNoise rather than High
    /// quality's DeepFilterNet; High quality unless set.
    pub voice_denoise_low_latency: bool,
    /// People's voices go through the 100 Hz high-pass; off unless set.
    pub voice_high_pass: bool,
    /// The high-pass's cutoff, in Hz: 100, 150, 200 or 300; 100 unless set.
    pub voice_high_pass_cutoff: Option<u16>,
    /// The level under which the gate silences people's voices, in dBFS,
    /// from -70 to -20; off unless set.
    pub voice_gate: Option<i8>,
    /// The level under which the expander, before the gate, turns people's
    /// voices down, in dBFS, from -70 to -20; off unless set.
    pub voice_expander: Option<i8>,
    /// Those whose voices skip the high-pass, the gate and the compressor.
    pub effects_bypassed_people: BTreeSet<String>,
    /// People's own volumes and their streams', by Discord or Matrix id.
    pub volumes: std::collections::BTreeMap<String, f32>,
    pub stream_volumes: std::collections::BTreeMap<String, f32>,
    /// People's voices' pitch, in semitones, where it isn't 0.
    pub pitches: std::collections::BTreeMap<String, f32>,
    /// Those muted for this account alone, and those whose soundboard
    /// sounds it doesn't hear.
    pub muted_people: BTreeSet<String>,
    pub soundboard_muted_people: BTreeSet<String>,
    /// Those whose cameras this account doesn't show or ask for.
    pub video_off_people: BTreeSet<String>,
    /// Disable Cameras: those whose cameras show anyway.
    pub video_on_people: BTreeSet<String>,
    /// The call's grid: this account's own tile while it films, and those
    /// without a camera showing, each shown unless turned off; the names
    /// on people's tiles, hidden once chosen.
    pub show_self_video: Option<bool>,
    pub show_non_video: Option<bool>,
    pub hide_tile_names: bool,
    /// Turning the camera on in a call asks first, with its preview
    /// (Always preview video); on unless turned off.
    pub camera_preview: Option<bool>,
    /// Those whose streams' sound is muted.
    pub stream_muted_people: BTreeSet<String>,
    /// Encoding a shared screen on the GPU; on unless turned off.
    pub gpu_encoding: Option<bool>,
    /// Decoding watched streams on the GPU, on Windows; as the core has it
    /// unless chosen.
    pub gpu_decoding: Option<bool>,
    /// The limit on the cameras and streams received, from the dock's
    /// button: lines and frames a second, 0 (the default) for none.
    pub receive_height: u32,
    pub receive_fps: u32,
    /// Upscale's Sharpness, in percent of RCAS's most;
    /// `upscale::DEFAULT_SHARPNESS` unless set.
    pub upscale_sharpness: Option<u8>,
    /// AI Upscale's strength, in percent of its network's luma;
    /// `upscale::ai::DEFAULT_STRENGTH` unless set.
    pub ai_upscale_strength: Option<u8>,
    /// Room mode's places, by Discord user id (left -1 to right 1, front -1
    /// to back 1), and its reverb, 0 to 100.
    pub room_places: std::collections::BTreeMap<String, (f32, f32)>,
    pub room_reverb: Option<u8>,
    /// BACKCORD's sounds: how loud as a slider's percentage, each one's own
    /// volume where it isn't 100%, the presets made of files chosen in
    /// place of Discord's, and the preset playing (none: Discord's).
    pub sound_volume: Option<u8>,
    pub each_sound: std::collections::BTreeMap<backcord_core::sounds::Sound, u8>,
    pub sound_presets: Vec<SoundPreset>,
    pub sound_preset: Option<usize>,
}

/// A preset of sounds: its name, and the files chosen for some of them,
/// the rest playing Discord's.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SoundPreset {
    pub name: String,
    pub files: std::collections::BTreeMap<backcord_core::sounds::Sound, ChosenSound>,
}

/// A file chosen for a sound: its copy in the data folder's sounds, and
/// the name it had, which Settings shows.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ChosenSound {
    pub file: String,
    pub name: String,
}

/// How calls decide when to send the microphone, as Discord's Input Mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputMode {
    #[default]
    VoiceActivity,
    PushToTalk,
}

/// What an input profile sets: how calls process the microphone.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct InputSettings {
    pub noise_suppression: backcord_core::noise::Suppressor,
    pub noise_strength: backcord_core::noise::Strength,
    pub echo_reduction: Option<u8>,
    pub studio_voice: bool,
}

/// Discord's input profiles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputProfile {
    /// Just the voice: the noise suppression and echo reduction BACKCORD
    /// starts with.
    VoiceIsolation,
    /// The microphone as it is, at studio mode's quality.
    Studio,
    /// The settings chosen one by one.
    Custom,
}

impl InputProfile {
    pub const ALL: [Self; 3] = [Self::VoiceIsolation, Self::Studio, Self::Custom];

    /// What it sets; Custom's are the account's own.
    fn settings(self) -> Option<InputSettings> {
        match self {
            Self::VoiceIsolation => Some(InputSettings::default()),
            Self::Studio => Some(InputSettings {
                noise_suppression: backcord_core::noise::Suppressor::Off,
                echo_reduction: Some(0),
                studio_voice: true,
                ..InputSettings::default()
            }),
            Self::Custom => None,
        }
    }
}

/// The settings Reset Voice Settings puts back as they start, each kept in
/// `layout.json` under its field's name.
macro_rules! resettable {
    ($($field:ident),* $(,)?) => {
        /// The keys [`Voice::reset`] puts back.
        pub const RESET: &'static [&'static str] = &[$(stringify!($field)),*];

        /// Reset Voice Settings: everything Voice & video chooses as it
        /// starts, but the keybinds and what's chosen for each person.
        pub fn reset(&mut self) {
            let fresh = Self::default();
            $(self.$field = fresh.$field;)*
        }
    };
}

impl Voice {
    resettable! {
        noise_suppression,
        noise_strength,
        echo_reduction,
        studio_voice,
        studio_bitrate,
        stereo_widener,
        microphone_width,
        microphone_pan,
        microphone_bits,
        microphone_pitch,
        microphone_rate,
        input_sensitivity,
        automatic_sensitivity,
        input_custom,
        custom_input,
        attenuation,
        stream_attenuation,
        attenuate_speaking,
        attenuate_others,
        attenuation_spares,
        quality_of_service,
        persistent_codes,
        input_mode,
        push_to_talk_release_delay,
        microphone_volume,
        speaker_volume,
        voice_limit,
        voice_level,
        voice_compressor,
        voice_compressor_preset,
        voice_deesser,
        voice_denoise,
        voice_denoise_low_latency,
        voice_high_pass,
        voice_high_pass_cutoff,
        voice_gate,
        voice_expander,
        camera_preview,
    }

    /// Whether calls find the gate's sensitivity from the room's noise.
    pub fn finds_sensitivity(&self) -> bool {
        self.automatic_sensitivity
            .unwrap_or(self.input_sensitivity.is_none())
    }

    /// How calls process the microphone now.
    pub fn input_settings(&self) -> InputSettings {
        InputSettings {
            noise_suppression: self.noise_suppression,
            noise_strength: self.noise_strength,
            // Strong is the default, chosen or not.
            echo_reduction: self.echo_reduction.filter(|level| *level != 2),
            studio_voice: self.studio_voice,
        }
    }

    /// The input profile on: the one whose settings these are, or Custom.
    pub fn input_profile(&self) -> InputProfile {
        let now = self.input_settings();
        InputProfile::ALL
            .into_iter()
            .find(|profile| !self.input_custom && profile.settings() == Some(now))
            .unwrap_or(InputProfile::Custom)
    }

    /// Takes an input profile's settings; Custom's are those it last had.
    pub fn choose_profile(&mut self, profile: InputProfile) {
        let now = self.input_settings();
        if self.input_profile() == InputProfile::Custom {
            self.custom_input = Some(now);
        }
        let settings = profile
            .settings()
            .unwrap_or_else(|| self.custom_input.unwrap_or(now));
        self.input_custom = profile == InputProfile::Custom;
        self.noise_suppression = settings.noise_suppression;
        self.noise_strength = settings.noise_strength;
        self.echo_reduction = settings.echo_reduction;
        self.studio_voice = settings.studio_voice;
    }

    /// Tells the core how far talking turns other sound down.
    pub fn attenuate(&self) {
        backcord_core::attenuation::spare(&self.attenuation_spares);
        backcord_core::attenuation::set(
            self.attenuation.unwrap_or(0),
            self.stream_attenuation.unwrap_or(0),
            self.attenuate_speaking,
            self.attenuate_others.unwrap_or(true),
        );
    }

    /// Tells the core how calls send and play.
    pub fn apply(&self) {
        use backcord_core::{noise, push_to_talk, volume};
        noise::set(self.noise_suppression);
        noise::set_strength(self.noise_strength);
        noise::set_echo(self.echo_reduction.unwrap_or(2));
        backcord_core::studio::set(self.studio_voice);
        backcord_core::studio::set_bitrate(
            self.studio_bitrate
                .unwrap_or(backcord_core::studio::DEFAULT_KBPS),
        );
        // Windows' and the driver's own microphone effects always run.
        backcord_core::set_windows_effects(true);
        let sensitivity = self
            .input_sensitivity
            .unwrap_or(noise::DEFAULT_SENSITIVITY as i32)
            .clamp(-80, 0);
        noise::set_sensitivity(sensitivity as f32);
        noise::set_automatic_sensitivity(self.finds_sensitivity());
        self.attenuate();
        push_to_talk::set_on(self.input_mode == InputMode::PushToTalk);
        push_to_talk::set_release_delay(
            self.push_to_talk_release_delay
                .unwrap_or(push_to_talk::DEFAULT_RELEASE_DELAY)
                .min(push_to_talk::MOST_RELEASE_DELAY),
        );
        self.play_volumes();
        for (person, semitones) in &self.pitches {
            volume::set_pitch(person, *semitones);
        }
        for (person, (x, y)) in &self.room_places {
            backcord_core::room::set_place(person, *x, *y);
        }
        backcord_core::room::set_reverb(f32::from(self.room_reverb.unwrap_or(0).min(100)) / 100.0);
        for (person, gain) in &self.volumes {
            volume::set(volume::Kind::Voice, person, *gain);
        }
        for (person, gain) in &self.stream_volumes {
            volume::set(volume::Kind::Stream, person, *gain);
        }
        for person in &self.muted_people {
            volume::mute(person, true);
        }
        for person in &self.soundboard_muted_people {
            volume::mute_soundboard(person, true);
        }
        for person in &self.effects_bypassed_people {
            volume::bypass_effects(person, true);
        }
        for person in &self.stream_muted_people {
            volume::mute_stream(person, true);
        }
        backcord_core::stream_worker::set_hardware_encoding(self.gpu_encoding.unwrap_or(true));
        backcord_core::stream_worker::set_hardware_decoding(self.gpu_decoding);
        backcord_core::voice::set_receive_limit(self.receive_limit());
        backcord_core::voice::set_quality_of_service(self.quality_of_service);
        backcord_core::voice::set_persistent_codes(self.persistent_codes);
    }

    /// Whether watched streams decode on the GPU, where it can: until it's
    /// chosen, once the graphics card passed BACKCORD's check.
    pub fn decodes_on_gpu(&self) -> bool {
        self.gpu_decoding
            .unwrap_or_else(backcord_core::stream_worker::card_proved)
    }

    /// Whether Discord calls send the microphone widened: on unless turned
    /// off.
    pub fn microphone_wide(&self) -> bool {
        self.stereo_widener.unwrap_or(true) && self.input_profile() != InputProfile::Studio
    }

    /// Tells the core whether calls widen the microphone, after a change to
    /// what the input profile is made of.
    pub fn tell_wide(&self) {
        backcord_core::volume::set_microphone_wide(self.microphone_wide());
    }

    /// The limit on the video received, as kept.
    pub fn receive_limit(&self) -> backcord_core::voice::ReceiveLimit {
        backcord_core::voice::ReceiveLimit {
            height: self.receive_height,
            fps: self.receive_fps,
        }
    }

    /// Calls send the microphone and play at the volume sliders' values,
    /// with voices under the voice limiter's.
    pub fn play_volumes(&self) {
        // The tests make many windows at once, and each plays its volumes
        // as it opens: one checking them holds them meanwhile.
        #[cfg(test)]
        let _held = (!tests::HOLDING.get()).then(tests::lock);
        let gain = |value: Option<u16>| {
            let most = backcord_core::volume::MOST as u16;
            backcord_core::volume::from_slider(f32::from(value.unwrap_or(100).min(most)))
        };
        backcord_core::volume::set_microphone(gain(self.microphone_volume));
        backcord_core::volume::set_speakers(gain(self.speaker_volume));
        crate::upscale::set_sharpness(
            self.upscale_sharpness
                .unwrap_or(crate::upscale::DEFAULT_SHARPNESS),
        );
        crate::upscale::ai::set_strength(
            self.ai_upscale_strength
                .unwrap_or(crate::upscale::ai::DEFAULT_STRENGTH),
        );
        backcord_core::volume::set_voice_limit(f32::from(self.voice_limit.unwrap_or(0)));
        backcord_core::volume::set_voice_level(self.voice_level);
        backcord_core::volume::set_voice_compressor(self.voice_compressor);
        backcord_core::volume::set_voice_deesser(self.voice_deesser);
        backcord_core::volume::set_voice_denoise(self.voice_denoise);
        backcord_core::volume::set_voice_denoise_low_latency(self.voice_denoise_low_latency);
        backcord_core::volume::set_voice_compressor_preset(
            backcord_core::voice_compressor::Preset::ALL
                [usize::from(self.voice_compressor_preset.unwrap_or(1)).min(2)],
        );
        backcord_core::volume::set_microphone_wide(self.microphone_wide());
        backcord_core::volume::set_share_stream_sound(!self.stream_without_sound);
        backcord_core::volume::set_stream_app(self.stream_app.clone());
        backcord_core::volume::set_microphone_pitch(f32::from(self.microphone_pitch.unwrap_or(0)));
        backcord_core::volume::set_microphone_width(
            f32::from(
                self.microphone_width
                    .unwrap_or(crate::settings::voice::DEFAULT_WIDTH)
                    .min(100),
            ) / 100.0,
        );
        backcord_core::volume::set_microphone_bits(u32::from(
            self.microphone_bits
                .unwrap_or(crate::settings::voice::FLOAT_BITS),
        ));
        backcord_core::volume::set_microphone_sample_rate(
            self.microphone_rate
                .unwrap_or(crate::settings::voice::FULL_RATE),
        );
        backcord_core::volume::set_microphone_pan(
            f32::from(self.microphone_pan.unwrap_or(0).clamp(-100, 100)) / 100.0,
        );
        backcord_core::volume::set_voice_high_pass(self.voice_high_pass);
        backcord_core::volume::set_voice_high_pass_cutoff(f32::from(
            self.voice_high_pass_cutoff.unwrap_or(100),
        ));
        backcord_core::volume::set_voice_gate(f32::from(self.voice_gate.unwrap_or(0)));
        backcord_core::volume::set_voice_expander(f32::from(self.voice_expander.unwrap_or(0)));
    }

    /// The volume of one of BACKCORD's sounds, in percent of them all's.
    pub fn sound_percent(&self, sound: backcord_core::sounds::Sound) -> u8 {
        self.each_sound
            .get(&sound)
            .copied()
            .unwrap_or(sound.default_percent())
    }

    /// How loud one of BACKCORD's sounds plays, as a gain.
    pub fn sound_gain(&self, sound: backcord_core::sounds::Sound) -> f32 {
        use backcord_core::sounds::gain;
        gain(self.sound_volume.unwrap_or(100)) * gain(self.sound_percent(sound))
    }

    /// The preset playing, when it's one of those made.
    pub fn preset(&self) -> Option<&SoundPreset> {
        self.sound_presets.get(self.sound_preset?)
    }

    /// The file chosen for `sound` in the preset playing, in the data folder
    /// `root`; none plays Discord's.
    pub fn sound_file(
        &self,
        root: &Path,
        sound: backcord_core::sounds::Sound,
    ) -> Option<std::path::PathBuf> {
        let chosen = self.preset()?.files.get(&sound)?;
        Some(root.join(backcord_core::sounds::FOLDER).join(&chosen.file))
    }
}

impl Layout {
    /// What the core is told of these as the window opens.
    pub fn actions(&self) -> Vec<backcord_core::application::Action> {
        use backcord_core::application::Action;
        vec![
            Action::ShowProfilePanel(!self.profile_panel_hidden),
            Action::HideBlocked(self.hide_blocked),
            Action::SkipCallPrompt(self.skip_call_prompt),
            Action::SkipSwitchPrompt(self.skip_switch_prompt),
            Action::ActivityCardsHidden(self.activity_cards_hidden),
            Action::SetPinned(self.pinned.clone()),
            Action::SetDmFolders(self.dm_folders.clone()),
            Action::ShowHiddenChannels(self.prefs.show_hidden_channels),
            Action::SyncDiscordReads(self.prefs.sync_discord_reads.unwrap_or(true)),
            Action::ReplyPing(self.prefs.reply_ping.unwrap_or(true)),
            Action::SetCosmetics(self.prefs.cosmetics()),
            Action::StripTracking(self.prefs.strip_tracking.unwrap_or(true)),
            Action::StatusWhilePlaying(self.prefs.status_while_playing()),
            Action::HideNameplates(!self.prefs.nameplates.unwrap_or(true)),
            Action::AntiDisconnect(self.prefs.anti_disconnect.unwrap_or(false)),
            Action::AutoUnmute(self.prefs.auto_unmute.unwrap_or(false)),
            Action::AutoVoiceStatus(crate::settings::auto_voice_status(&self.prefs)),
            Action::AntiGroupCall(self.prefs.anti_group_call.unwrap_or(false)),
            Action::HideMessageLinks(!self.prefs.message_link_previews.unwrap_or(true)),
            Action::SpoofBadges(self.prefs.badge_spoofer()),
            Action::VoiceMessageVolume(self.audio_volume.unwrap_or(1.0)),
            Action::MuteVoiceMessages(self.audio_muted),
            Action::AutoPurge(crate::settings::purge_plugins::input(&self.prefs)),
            Action::AutoPurge(backcord_core::application::AutoPurgeInput::Restore(
                self.prefs.auto_purges.clone(),
            )),
        ]
    }
}

impl Layout {
    /// Hands the core what the last start kept of this device's use: each
    /// server's last channel, the reactions' counts, the stickers sent and
    /// kept.
    pub fn remember(&self, app: &mut Application) {
        app.remember_channels(self.channels.clone());
        app.remember_reaction_uses(self.reactions.clone());
        app.remember_sticker_favorites(
            self.sticker_favorites
                .iter()
                .map(KeptSticker::sticker)
                .collect(),
        );
        app.remember_sticker_uses(
            self.sticker_uses
                .iter()
                .map(|kept| StickerUse {
                    sticker: kept.sticker(),
                    uses: kept.uses,
                })
                .collect(),
        );
    }

    /// Keeps what the core changed of those for the next start. This runs
    /// after every event, so each is compared in place and copied only
    /// once it differs; the last channels change only as another room
    /// opens, which `switched` says.
    pub fn keep_uses(&mut self, root: &Path, app: &Application, switched: bool) {
        if app.reaction_uses() != &self.reactions {
            self.reactions.clone_from(app.reaction_uses());
            store(root, "reactions", &self.reactions);
        }
        let uses = app.sticker_uses();
        if uses.len() != self.sticker_uses.len()
            || !uses
                .iter()
                .zip(&self.sticker_uses)
                .all(|(used, kept)| kept.is(&used.sticker, used.uses))
        {
            self.sticker_uses = uses
                .iter()
                .map(|used| KeptSticker::of(&used.sticker, used.uses))
                .collect();
            store(root, "sticker_uses", &self.sticker_uses);
        }
        let favorites = app.sticker_favorites();
        if favorites.len() != self.sticker_favorites.len()
            || !favorites
                .iter()
                .zip(&self.sticker_favorites)
                .all(|(sticker, kept)| kept.is(sticker, 0))
        {
            self.sticker_favorites = favorites
                .iter()
                .map(|sticker| KeptSticker::of(sticker, 0))
                .collect();
            store(root, "sticker_favorites", &self.sticker_favorites);
        }
        // Solo media's and Solo testo's chats, each time they change.
        let purges = &app.state.auto_purge;
        if purges.version != self.auto_purges_kept {
            self.auto_purges_kept = purges.version;
            self.prefs.auto_purges.clone_from(&purges.chats);
            store(root, "auto_purges", &self.prefs.auto_purges);
        }
        // The preview's servers are no account's.
        if switched && !app.state.preview && app.state.account.is_some() {
            let mut changed = false;
            for (server, room) in app.last_channels() {
                if self.channels.get(&server) != Some(&room) {
                    self.channels.insert(server, room);
                    changed = true;
                }
            }
            if changed {
                store(root, "channels", &self.channels);
            }
        }
    }
}

impl Layout {
    /// How `user`'s next call starts: unmuted, and deafened, as the account
    /// was left, in a call or by the card's toggles out of one; one never
    /// left any way starts as those toggles were last set by whoever.
    pub fn joins(&self, user: Option<&str>) -> (bool, bool) {
        match user.and_then(|user| self.hushed.get(user)) {
            Some(left) => (!left.muted, left.deafened),
            None => (self.unmute_on_join.unwrap_or(true), self.deafen_on_join),
        }
    }

    /// Reads `layout.json`; a missing or unreadable file keeps nothing. A
    /// key this client can't read (of the wrong type, or from another
    /// version) loses only itself, not every other setting.
    pub fn read(root: &Path) -> Self {
        let mut layout = Self::kept(root);
        let (id, _) = backcord_core::theme::chosen(layout.theme.as_deref(), &layout.custom_themes);
        layout.prefs.defaults = backcord_core::theme::defaults(id);
        // Kept as whole paths: the data folder may have moved since.
        for file in [&mut layout.prefs.backdrop, &mut layout.prefs.home_icon]
            .into_iter()
            .flatten()
        {
            let here = Path::new(file.as_str())
                .file_name()
                .map(|name| root.join(name))
                .filter(|here| here.is_file());
            if let Some(here) = here {
                *file = here.to_string_lossy().into_owned();
            }
        }
        layout
    }

    /// The layout as `layout.json` has it.
    fn kept(root: &Path) -> Self {
        flush(root);
        // Startup Integrity Check's copy, when the file is missing or broken.
        backcord_core::startup_integrity::restore_if_broken(root, LAYOUT);
        let bytes = match bytes_on_disk(root) {
            Ok(Some(bytes)) => bytes,
            Ok(None) if noted_on_disk(root).is_some() => b"{}".to_vec(),
            Ok(None) => return Self::default(),
            Err(error) => {
                tracing::warn!(%error, "layout.json couldn't be read; starting from nothing");
                return Self::default();
            }
        };
        let Some(mut value) = layout_of(&bytes).or_else(|| recover(root)) else {
            return Self::default();
        };
        put_noted(root, &mut value);
        // The picker's width under its old name, which nothing takes out of
        // the file: it stands only until the picker is dragged again.
        if let Some(keys) = value.as_object_mut()
            && let Some(old) = keys.remove("gif_picker_width")
        {
            keys.entry("picker_width").or_insert(old);
        }
        // The tests keep theirs in the clear, away from the credential store.
        if !cfg!(test) {
            kept_secrets::open(&mut value);
        }
        match Self::deserialize(&value) {
            Ok(layout) => layout,
            Err(error) => {
                tracing::warn!(%error, "layout.json has keys this window can't read");
                Self::lenient(value)
            }
        }
    }

    /// The layout of every key of `value` that reads, one at a time.
    fn lenient(value: serde_json::Value) -> Self {
        let serde_json::Value::Object(keys) = value else {
            return Self::default();
        };
        let mut kept = serde_json::Map::new();
        for (key, value) in keys {
            kept.insert(key.clone(), value);
            if Self::deserialize(&serde_json::Value::Object(kept.clone())).is_err() {
                tracing::warn!(key, "a layout.json key this window can't read is left out");
                kept.remove(&key);
            }
        }
        Self::deserialize(&serde_json::Value::Object(kept)).unwrap_or_default()
    }

    /// Keeps the layout just read from `root` for the window about to
    /// open there, whose [`Layout::open`], on this thread, takes it rather
    /// than read, parse and unseal the file again. Nothing may change the
    /// settings in between.
    pub fn hand_over(self, root: &Path) {
        HANDED.set(Some((root.to_owned(), self)));
    }

    /// Reads `layout.json` as the window opens: a fresh install keeps the
    /// version it has met, so no setting there now is NEW to it, and an
    /// older layout without one has met the release before NEW tags.
    pub fn open(root: &Path, running: &str) -> Self {
        let fresh = !root.join(LAYOUT).exists();
        let mut layout = HANDED
            .take()
            .filter(|(read, _)| read == root)
            .map_or_else(|| Self::read(root), |(_, layout)| layout);
        if layout.first_version.is_none() {
            let first = backcord_core::new_tags::first_version(fresh, running);
            if fresh {
                store(root, "first_version", &first);
            }
            layout.first_version = Some(first);
        }
        // A chat window (Pop Out Chat) leaves the files to the main window.
        if !fresh && !crate::chatwin::is_child() {
            seal_kept(root);
            keep_last(root);
        }
        layout
    }
}

thread_local! {
    /// What [`Layout::hand_over`] left for the window.
    static HANDED: std::cell::RefCell<Option<(PathBuf, Layout)>> =
        const { std::cell::RefCell::new(None) };
}

/// Seals the secrets an earlier version left in the clear in `root`'s
/// `layout.json`, before a copy of it is made.
pub(crate) fn seal_kept(root: &Path) {
    if cfg!(test) || !on_disk(root).is_some_and(|layout| kept_secrets::has_plain(&layout)) {
        return;
    }
    pending()
        .entry(root.to_owned())
        .or_insert_with(|| Waiting::new(root));
    flush(root);
    // Startup Integrity Check's copy had them too.
    if backcord_core::startup_integrity::kept(root, LAYOUT)
        && let Err(error) = backcord_core::startup_integrity::back_up(root, LAYOUT)
    {
        tracing::warn!(%error, "could not copy layout.json again");
    }
}

/// `bytes` as a layout: a JSON object, or none.
fn layout_of(bytes: &[u8]) -> Option<serde_json::Value> {
    serde_json::from_slice::<serde_json::Value>(bytes)
        .ok()
        .filter(serde_json::Value::is_object)
}

/// What became of a `layout.json` that wasn't a layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recovered {
    /// The last start's copy is back.
    Restored,
    /// There was no copy: BACKCORD started with the defaults.
    Reset,
}

impl Recovered {
    /// What its banner says.
    pub fn words(self) -> &'static str {
        match self {
            Self::Restored => {
                "Your settings couldn't be read, so BACKCORD put back the ones from its last start."
            }
            Self::Reset => "Your settings couldn't be read, so BACKCORD started with the defaults.",
        }
    }
}

/// The data folders whose layout was recovered, until the window tells it.
static RECOVERED: Mutex<BTreeMap<PathBuf, Recovered>> = Mutex::new(BTreeMap::new());

/// What became of `root`'s layout if it was recovered, told once.
pub fn take_recovered(root: &Path) -> Option<Recovered> {
    RECOVERED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(root)
}

/// Keeps a copy of `root`'s layout as this start read it, for
/// [`recover`]; one that isn't a layout leaves the earlier copy.
fn keep_last(root: &Path) {
    let Ok(Some(bytes)) = bytes_on_disk(root) else {
        return;
    };
    let last = root.join(LAST);
    // Most starts read the same file as the one before: nothing to parse.
    if std::fs::read(&last).is_ok_and(|kept| kept == bytes) || layout_of(&bytes).is_none() {
        return;
    }
    let beside = root.join("layout.json.last.tmp");
    if let Err(error) =
        std::fs::write(&beside, bytes).and_then(|()| std::fs::rename(&beside, &last))
    {
        tracing::warn!(%error, "could not keep a copy of layout.json");
    }
}

/// Sets aside `root`'s `layout.json`, which isn't a layout, and puts back
/// the last start's copy: that layout, or none without a copy.
fn recover(root: &Path) -> Option<serde_json::Value> {
    tracing::warn!("layout.json isn't a layout; keeping it as {SET_ASIDE}");
    if let Err(error) = std::fs::rename(root.join(LAYOUT), root.join(SET_ASIDE)) {
        tracing::warn!(%error, "could not set layout.json aside");
    }
    let kept = std::fs::read(root.join(LAST))
        .ok()
        .and_then(|bytes| layout_of(&bytes).map(|layout| (bytes, layout)));
    if let Some((bytes, _)) = &kept
        && let Err(error) = backcord_core::layout_file::write(root, bytes)
    {
        tracing::warn!(%error, "could not put layout.json's copy back");
    }
    let became = if kept.is_some() {
        Recovered::Restored
    } else {
        Recovered::Reset
    };
    RECOVERED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(root.to_owned(), became);
    kept.map(|(_, layout)| layout)
}

/// How long a change waits for the next before `layout.json` is written,
/// so changes that come together (a theme's colours, a drag's end, a
/// toggle's two keys) write it once.
const WRITE_AFTER: Duration = Duration::from_millis(1000);

/// The longest a change waits while others keep coming, which a crash
/// would lose with them.
const WRITE_BY: Duration = Duration::from_secs(5);

/// Where a `layout.json` that wasn't one is kept, rather than lost under
/// the one key written next.
const SET_ASIDE: &str = "layout.json.unread";

/// What [`store_now`] keeps, by key, until `layout.json` has it.
const NOTED: &str = "layout.json.now";

/// The copy of `layout.json` each start keeps as it reads it ([`keep_last`]).
const LAST: &str = "layout.json.last";

/// Each data folder's layout with changes not yet written: the whole file
/// as it will be, or the changes alone while the file is there and can't be
/// read, and whether the folder was there (one gone since, as a test's,
/// isn't made again for it).
static PENDING: Mutex<BTreeMap<PathBuf, Waiting>> = Mutex::new(BTreeMap::new());

struct Waiting {
    /// None while the file can't be read: written then, the changes would
    /// take every other setting with them.
    layout: Option<serde_json::Value>,
    /// The changes made meanwhile, by key: a value, or none for one taken
    /// out.
    changes: BTreeMap<String, Option<serde_json::Value>>,
    folder: bool,
    /// How many changes it has had, by which the writer tells whether one
    /// came as it wrote.
    changed: u64,
}

impl Waiting {
    fn new(root: &Path) -> Self {
        Self {
            layout: on_disk(root),
            changes: BTreeMap::new(),
            folder: root.is_dir(),
            changed: 0,
        }
    }

    /// The file as it's to be written; none while it can't be read.
    fn bytes(&mut self, root: &Path) -> Option<Vec<u8>> {
        if self.layout.is_none() {
            self.layout = on_disk(root);
        }
        let layout = self.layout.as_mut()?;
        for (key, value) in std::mem::take(&mut self.changes) {
            set_key(layout, &key, value);
        }
        // What keeps its secrets from a copy of the file (`kept_secrets`).
        if !cfg!(test) {
            kept_secrets::seal(layout);
        }
        Some(serde_json::to_vec(layout).expect("layout serializes"))
    }

    fn set(&mut self, key: &str, value: Option<serde_json::Value>) {
        self.changed += 1;
        match &mut self.layout {
            Some(layout) => set_key(layout, key, value),
            None => {
                self.changes.insert(key.to_owned(), value);
            }
        }
    }
}

/// Puts `value` under `key` of `layout`, or takes the key out.
fn set_key(layout: &mut serde_json::Value, key: &str, value: Option<serde_json::Value>) {
    match value {
        Some(value) => layout[key] = value,
        None => {
            if let Some(keys) = layout.as_object_mut() {
                keys.remove(key);
            }
        }
    }
}

fn pending() -> MutexGuard<'static, BTreeMap<PathBuf, Waiting>> {
    PENDING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Keeps `value` under `key` in `layout.json`, leaving the rest as it is:
/// written a second after the changes stop.
pub fn store(root: &Path, key: &str, value: impl serde::Serialize) {
    keep(root, key, value, false);
}

/// As [`store`], written at once, by the writer's thread: what a crash or a
/// kill straight after mustn't lose. A disk busy with other programs' writes
/// takes seconds to have `layout.json`, and a kill meanwhile lost it: it's noted
/// in [`NOTED`] first, without waiting for the disk.
pub fn store_now(root: &Path, key: &str, value: impl serde::Serialize) {
    keep(root, key, value, true);
}

/// What the thread that notes is to do.
enum Note {
    Keep(PathBuf, String, serde_json::Value),
    /// `layout.json` has all that was noted.
    Written(PathBuf),
}

/// The thread that notes what [`store_now`] keeps: the window's never waits
/// for a disk, and the writer's may be waiting for it.
fn noter() -> &'static mpsc::Sender<Note> {
    static NOTER: OnceLock<mpsc::Sender<Note>> = OnceLock::new();
    NOTER.get_or_init(|| {
        let (sender, notes) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("backcord-layout-now".into())
            .spawn(move || {
                while let Ok(note) = notes.recv() {
                    let noted = match note {
                        Note::Keep(root, key, value) => note_down(&root, &key, value),
                        Note::Written(root) => std::fs::remove_file(root.join(NOTED)),
                    };
                    if let Err(error) = noted
                        && error.kind() != std::io::ErrorKind::NotFound
                    {
                        tracing::warn!(%error, "could not note a change of layout.json");
                    }
                }
            });
        if let Err(error) = spawned {
            tracing::warn!(%error, "no thread to note changes; layout.json alone has them");
        }
        sender
    })
}

/// Puts `key` in [`NOTED`], whole and in its place at once.
fn note_down(root: &Path, key: &str, value: serde_json::Value) -> std::io::Result<()> {
    let mut noted = serde_json::Map::new();
    if let Some(serde_json::Value::Object(before)) = noted_on_disk(root) {
        noted = before;
    }
    noted.insert(key.to_owned(), value);
    let beside = root.join("layout.json.now.tmp");
    std::fs::write(&beside, serde_json::to_vec(&noted)?)?;
    std::fs::rename(&beside, root.join(NOTED))
}

fn noted_on_disk(root: &Path) -> Option<serde_json::Value> {
    layout_of(&std::fs::read(root.join(NOTED)).ok()?)
}

/// Puts what was noted, and `layout.json` may not have, in `layout`.
fn put_noted(root: &Path, layout: &mut serde_json::Value) {
    if let Some(serde_json::Value::Object(noted)) = noted_on_disk(root) {
        for (key, value) in noted {
            set_key(layout, &key, Some(value));
        }
    }
}

fn keep(root: &Path, key: &str, value: impl serde::Serialize, now: bool) {
    // A chat window (Pop Out Chat) leaves the file to the main window.
    if sysplus_held(key) || crate::chatwin::is_child() {
        return;
    }
    let value = serde_json::to_value(value).expect("layout values serialize");
    let mut pending = pending();
    // With the changes held: written meanwhile, one noted after would stay.
    if now {
        noter()
            .send(Note::Keep(root.to_owned(), key.to_owned(), value.clone()))
            .ok();
    }
    pending
        .entry(root.to_owned())
        .or_insert_with(|| Waiting::new(root))
        .set(key, Some(value));
    drop(pending);
    writer().send(now).ok();
}

/// Keeps `value` under `inner` of the map kept under `key`, leaving the
/// map's others as they are, for one who hasn't the map at hand as BACKCORD
/// closes. A file that can't be read now is left alone.
pub fn store_in(root: &Path, key: &str, inner: &str, value: impl serde::Serialize) {
    if sysplus_held(key) || crate::chatwin::is_child() {
        return;
    }
    let value = serde_json::to_value(value).expect("layout values serialize");
    let mut pending = pending();
    let waiting = pending
        .entry(root.to_owned())
        .or_insert_with(|| Waiting::new(root));
    let mut map = waiting
        .layout
        .as_ref()
        .and_then(|layout| layout.get(key))
        .cloned()
        .unwrap_or_else(|| serde_json::Value::Object(Default::default()));
    if waiting.layout.is_none() || !map.is_object() {
        return;
    }
    map[inner] = value;
    waiting.set(key, Some(map));
    drop(pending);
    writer().send(false).ok();
}

/// Takes `key` out of `layout.json`, so it reads as its default: written
/// a second after the changes stop, as [`store`]'s.
pub fn forget(root: &Path, key: &str) {
    if sysplus_held(key) || crate::chatwin::is_child() {
        return;
    }
    pending()
        .entry(root.to_owned())
        .or_insert_with(|| Waiting::new(root))
        .set(key, None);
    writer().send(false).ok();
}

thread_local! {
    /// Safe Mode's hold on `layout.json`: whether it's noting the keys
    /// changed now, and the keys noted, whose changes aren't written.
    static SYSPLUS_HELD: std::cell::RefCell<(bool, BTreeSet<String>)> =
        const { std::cell::RefCell::new((false, BTreeSet::new())) };
}

/// Safe Mode turns the plugins off for the run without keeping that: while
/// `noting`, the keys the window's thread stores or forgets are noted and
/// not written, and afterwards those keys stay unwritten on that thread,
/// so the file keeps the switches it turned off as they were. The other
/// keys are written as ever.
pub fn sysplus_hold(noting: bool) {
    SYSPLUS_HELD.with_borrow_mut(|held| held.0 = noting);
}

/// Runs `change` with nothing held ([`sysplus_hold`]): what it stores is
/// written, and the keys held stay so afterwards.
pub fn sysplus_unheld(change: impl FnOnce()) {
    let held = SYSPLUS_HELD.take();
    change();
    SYSPLUS_HELD.set(held);
}

/// Whether a change to `key` is left out of the file ([`sysplus_hold`]).
fn sysplus_held(key: &str) -> bool {
    SYSPLUS_HELD.with_borrow_mut(|(noting, keys)| {
        if *noting {
            keys.insert(key.to_owned());
        }
        *noting || keys.contains(key)
    })
}

/// The file's bytes, or none when there's no file. Another program, as an
/// antivirus, may hold it for a moment: it's tried again before that's an
/// error.
pub(crate) fn bytes_on_disk(root: &Path) -> std::io::Result<Option<Vec<u8>>> {
    const TRIES: u32 = 5;
    const BETWEEN: Duration = Duration::from_millis(20);
    let path = root.join(LAYOUT);
    let mut tried = 1;
    loop {
        match std::fs::read(&path) {
            Ok(bytes) => return Ok(Some(bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) if tried >= TRIES => return Err(error),
            Err(_) => {
                tried += 1;
                std::thread::sleep(BETWEEN);
            }
        }
    }
}

/// Another data folder's settings, only read: an empty layout for a missing
/// file, and an error for one that isn't a layout, which stays where it is.
pub(crate) fn peek(root: &Path) -> std::io::Result<serde_json::Value> {
    let bytes = bytes_on_disk(root)?.unwrap_or_else(|| b"{}".to_vec());
    let mut layout =
        layout_of(&bytes).ok_or_else(|| std::io::Error::other("layout.json isn't a layout"))?;
    put_noted(root, &mut layout);
    Ok(layout)
}

/// The file as it is: an empty layout for a missing one, one that isn't a
/// layout set aside for its last copy, and none for one that's there and can't be read.
fn on_disk(root: &Path) -> Option<serde_json::Value> {
    let empty = || serde_json::Value::Object(Default::default());
    let bytes = match bytes_on_disk(root) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => b"{}".to_vec(),
        Err(error) => {
            tracing::warn!(%error, "layout.json can't be read; its changes wait");
            return None;
        }
    };
    let mut layout = layout_of(&bytes)
        .or_else(|| recover(root))
        .unwrap_or_else(empty);
    put_noted(root, &mut layout);
    Some(layout)
}

/// The thread that writes the layouts a while after their last change, or
/// at once when told so.
fn writer() -> &'static mpsc::Sender<bool> {
    static WRITER: OnceLock<mpsc::Sender<bool>> = OnceLock::new();
    WRITER.get_or_init(|| {
        let (sender, changes) = mpsc::channel::<bool>();
        let spawned = std::thread::Builder::new()
            .name("backcord-layout".into())
            .spawn(move || {
                while let Ok(mut now) = changes.recv() {
                    // Each change waits out the next, up to a point.
                    let first = std::time::Instant::now();
                    while !now
                        && first.elapsed() < WRITE_BY
                        && let Ok(next) = changes.recv_timeout(WRITE_AFTER)
                    {
                        now = next;
                    }
                    flush_all();
                }
            });
        if let Err(error) = spawned {
            tracing::warn!(%error, "no layout writer; changes are written as they're read");
        }
        sender
    })
}

/// Writes `root`'s waiting changes now; whether none is left waiting, as
/// a full disk leaves them.
pub fn flush(root: &Path) -> bool {
    // One being written stays among those waiting until it's in its place.
    if pending().contains_key(root) {
        write_waiting(Some(root));
    }
    !pending().contains_key(root)
}

/// Writes every waiting change now, as the window ends.
pub fn flush_all() {
    write_waiting(None);
}

/// Held by the one writing `layout.json`, so two don't write one file at once.
static WRITING: Mutex<()> = Mutex::new(());

/// Writes `only`'s waiting changes, or everyone's. The window's thread
/// keeps changes meanwhile without waiting: a disk busy with another
/// program's writes takes seconds to have the file, so nothing it needs is
/// held then. What changed meanwhile, and what a full disk or a scanner
/// holding the file kept from being written, or read first, waits for the
/// next change, or the end.
fn write_waiting(only: Option<&Path>) {
    let _writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    let mut ready = Vec::new();
    pending().retain(|root, waiting| {
        if only.is_some_and(|only| only != root) {
            return true;
        }
        if waiting.folder && !root.is_dir() {
            return false;
        }
        if let Some(bytes) = waiting.bytes(root) {
            ready.push((root.clone(), bytes, waiting.changed));
        }
        true
    });
    for (root, bytes, changed) in ready {
        if let Err(error) = backcord_core::layout_file::write(&root, &bytes) {
            tracing::warn!(%error, "could not keep the window's layout");
            continue;
        }
        let mut pending = pending();
        if pending
            .get(&root)
            .is_some_and(|waiting| waiting.changed == changed)
        {
            pending.remove(&root);
            noter().send(Note::Written(root)).ok();
        }
    }
}

#[cfg(test)]
mod writing {
    use super::*;

    #[test]
    fn changes_together_write_once_and_reading_writes_them_first() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        std::fs::write(root.join(LAYOUT), r#"{"theme": "sakura"}"#).expect("the layout");
        store(root, "members_hidden", true);
        store(root, "zoom", 1.25);
        let on_disk = std::fs::read_to_string(root.join(LAYOUT)).expect("the file");
        assert_eq!(on_disk, r#"{"theme": "sakura"}"#, "not yet written");
        let layout = Layout::read(root);
        assert!(layout.members_hidden);
        assert_eq!(layout.zoom, Some(1.25));
        assert_eq!(layout.theme.as_deref(), Some("sakura"), "the rest kept");
    }

    /// Muted in a call and killed while the disk was busy, BACKCORD started
    /// again with the microphone open.
    #[test]
    fn a_kill_while_the_disk_is_busy_keeps_what_was_stored_now() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        std::fs::write(root.join(LAYOUT), r#"{"theme": "sakura"}"#).expect("the layout");
        let hushed = |muted| {
            let left = Hushed {
                muted,
                deafened: false,
            };
            BTreeMap::from([("20".to_owned(), left)])
        };
        let there = |name: &str, muted: bool| {
            let has = format!(r#""muted":{muted}"#);
            std::fs::read_to_string(root.join(name)).is_ok_and(|file| file.contains(&has))
        };
        let until = |done: &dyn Fn() -> bool| {
            for _ in 0..500 {
                if done() {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            false
        };
        // The disk is busy: nothing gets to write layout.json.
        let busy = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
        store_now(root, "hushed", hushed(false));
        store_now(root, "hushed", hushed(true));
        assert!(until(&|| there(NOTED, true)));
        assert!(!there(LAYOUT, true));
        // Killed here: the next start has what's in the folder.
        let next = tempfile::tempdir().expect("a folder");
        for name in [LAYOUT, NOTED] {
            std::fs::copy(root.join(name), next.path().join(name)).expect("copied");
        }
        drop(busy);
        let layout = Layout::read(next.path());
        assert_eq!(layout.joins(Some("20")), (false, false), "it joins muted");
        assert_eq!(layout.theme.as_deref(), Some("sakura"), "the rest kept");
        // The next change writes it with the others, and the note goes.
        store(next.path(), "members_hidden", true);
        assert!(flush(next.path()));
        assert!(until(&|| !next.path().join(NOTED).exists()));
        assert_eq!(Layout::read(next.path()).joins(Some("20")), (false, false));
        assert!(until(&|| there(LAYOUT, true) && !root.join(NOTED).exists()));
    }

    /// The data folder moved (made portable, say): the pictures kept by
    /// their whole paths are found in it; one that isn't there stays as it
    /// was written.
    #[test]
    fn pictures_are_found_in_a_data_folder_that_moved() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        let old = |name: &str| {
            let path = root.join("before").join(name);
            path.to_string_lossy().into_owned()
        };
        let layout = serde_json::json!({
            "backdrop": old("backdrop.png"),
            "home_icon": old("home-icon.webp"),
        });
        std::fs::write(root.join(LAYOUT), layout.to_string()).expect("the layout");
        std::fs::write(root.join("backdrop.png"), b"picture").expect("the picture");
        let prefs = Layout::read(root).prefs;
        let here = root.join("backdrop.png").to_string_lossy().into_owned();
        assert_eq!(prefs.backdrop, Some(here));
        assert_eq!(prefs.home_icon, Some(old("home-icon.webp")));
    }

    /// Changes made from many threads while others write: the last of each
    /// key is on the disk in the end, none lost to a write under way.
    #[test]
    fn a_change_during_a_write_is_kept() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        std::thread::scope(|threads| {
            threads.spawn(|| {
                for _ in 0..60 {
                    flush(root);
                }
            });
            for step in 1..=200 {
                store(root, "zoom", f64::from(step));
            }
        });
        flush(root);
        assert!(!pending().contains_key(root), "all written");
        let kept = std::fs::read(root.join(LAYOUT)).expect("the file");
        let kept: serde_json::Value = serde_json::from_slice(&kept).expect("a layout");
        assert_eq!(kept["zoom"], 200.0);
    }

    #[test]
    fn a_file_that_isnt_a_layout_is_set_aside_not_overwritten() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        std::fs::write(root.join(LAYOUT), b"{\"theme\": \"sak").expect("the layout");
        store(root, "zoom", 1.25);
        flush(root);
        let aside = std::fs::read(root.join(SET_ASIDE)).expect("set aside");
        assert_eq!(aside, b"{\"theme\": \"sak");
        assert_eq!(Layout::read(root).zoom, Some(1.25));
    }

    #[test]
    fn a_broken_file_comes_back_as_the_last_start_read_it() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        let good = r#"{"theme": "sakura", "first_version": "1.0.0"}"#;
        std::fs::write(root.join(LAYOUT), good).expect("the layout");
        Layout::open(root, "1.0.0");
        assert_eq!(take_recovered(root), None);

        // As a power cut can leave it.
        std::fs::write(root.join(LAYOUT), [0_u8; 64]).expect("the layout");
        let layout = Layout::open(root, "1.0.0");
        assert_eq!(layout.theme.as_deref(), Some("sakura"));
        assert_eq!(
            std::fs::read(root.join(SET_ASIDE)).expect("aside"),
            [0_u8; 64]
        );
        assert_eq!(
            std::fs::read_to_string(root.join(LAYOUT)).expect("back"),
            good
        );
        assert_eq!(take_recovered(root), Some(Recovered::Restored));
        assert_eq!(take_recovered(root), None, "told once");
    }

    #[test]
    fn a_start_reads_its_settings_once() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        let first = r#"{"theme": "sakura", "first_version": "1.0.0"}"#;
        std::fs::write(root.join(LAYOUT), first).expect("the layout");
        Layout::read(root).hand_over(root);
        // Another file, to tell the layout read first from one read again.
        let other = r#"{"theme": "discord", "first_version": "1.0.0"}"#;
        std::fs::write(root.join(LAYOUT), other).expect("the layout");
        let theme = |root: &Path| Layout::open(root, "1.0.0").theme;
        assert_eq!(theme(root).as_deref(), Some("sakura"));
        assert_eq!(theme(root).as_deref(), Some("discord"), "taken once");
        // One read from another folder is no window's here.
        let elsewhere = tempfile::tempdir().expect("a folder");
        Layout::read(elsewhere.path()).hand_over(elsewhere.path());
        assert_eq!(theme(root).as_deref(), Some("discord"));
    }

    #[test]
    fn a_broken_file_without_a_copy_starts_with_the_defaults_and_says_so() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        std::fs::write(root.join(LAYOUT), b"").expect("the layout");
        assert_eq!(Layout::read(root).theme, None);
        assert!(root.join(SET_ASIDE).exists(), "kept");
        assert_eq!(take_recovered(root), Some(Recovered::Reset));
    }

    #[test]
    fn a_change_that_couldnt_be_written_is_written_later() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        // A folder in the file's place: nothing can be written there.
        std::fs::create_dir(root.join(LAYOUT)).expect("in the way");
        store(root, "zoom", 1.25);
        flush(root);
        std::fs::remove_dir(root.join(LAYOUT)).expect("out of the way");
        assert_eq!(Layout::read(root).zoom, Some(1.25));
    }

    /// A file that's there and can't be read isn't taken for an empty one:
    /// the changes wait, and go into what it holds once it reads.
    #[test]
    fn a_change_while_the_file_cant_be_read_keeps_the_other_settings() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        // A folder in the file's place reads as nothing does.
        std::fs::create_dir(root.join(LAYOUT)).expect("in the way");
        store(root, "zoom", 1.25);
        forget(root, "compact");
        flush(root);
        std::fs::remove_dir(root.join(LAYOUT)).expect("out of the way");
        std::fs::write(
            root.join(LAYOUT),
            r#"{"theme": "sakura", "compact": true, "zoom": 2.0}"#,
        )
        .expect("the layout");
        let layout = Layout::read(root);
        assert_eq!(layout.theme.as_deref(), Some("sakura"), "not erased");
        assert_eq!(layout.zoom, Some(1.25));
        assert!(!layout.prefs.compact);
    }

    #[test]
    fn a_new_picker_width_wins_over_the_old_key() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        std::fs::write(root.join(LAYOUT), br#"{"gif_picker_width":500.0}"#).expect("the layout");
        assert_eq!(Layout::read(root).picker_width, Some(500.0));
        store(root, "picker_width", 700.0);
        assert_eq!(Layout::read(root).picker_width, Some(700.0));
    }

    #[test]
    fn show_reactions_and_the_reaction_counts_keep_their_own_keys() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        store(root, "reactions", HashMap::from([("👍".to_owned(), 3_u32)]));
        store(root, "show_reactions", false);
        let layout = Layout::read(root);
        assert_eq!(layout.reactions.get("👍"), Some(&3));
        assert_eq!(layout.prefs.reactions, Some(false));
    }

    #[test]
    fn the_writer_writes_a_while_after_the_last_change() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        store(root, "zoom", 1.25);
        // Other tests' changes wait out theirs too, and go to a disk that
        // may be busy.
        let written = (0..1200).any(|_| {
            std::thread::sleep(WRITE_AFTER / 10);
            std::fs::read_to_string(root.join(LAYOUT)).is_ok_and(|file| file.contains("1.25"))
        });
        assert!(written);
    }
}

/// The process's volumes are one for every window; see [`hold_volumes`].
#[cfg(test)]
pub(crate) mod tests {
    use std::{
        cell::Cell,
        sync::{Mutex, MutexGuard, PoisonError},
    };

    static VOLUMES: Mutex<()> = Mutex::new(());

    thread_local! {
        /// This thread holds [`VOLUMES`].
        pub static HOLDING: Cell<bool> = const { Cell::new(false) };
    }

    pub fn lock() -> MutexGuard<'static, ()> {
        VOLUMES.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Held by a test that sets the volumes and reads them back: until it
    /// drops, no other window plays its own.
    pub struct Held(#[allow(dead_code, reason = "held for its drop")] MutexGuard<'static, ()>);

    impl Drop for Held {
        fn drop(&mut self) {
            HOLDING.set(false);
        }
    }

    pub fn hold_volumes() -> Held {
        let held = Held(lock());
        HOLDING.set(true);
        held
    }
}

#[cfg(test)]
mod voice_tests {
    /// A `layout.json` from before "Even out your voice" and "Take out your
    /// room's echo" went still loads, the rest of its voice kept.
    #[test]
    fn voice_settings_load_with_the_switches_that_went() {
        let voice: super::Voice = serde_json::from_str(
            r#"{"level_voice": false, "reduce_room_echo": true, "studio_voice": true, "echo_reduction": 1}"#,
        )
        .unwrap();
        assert!(voice.studio_voice);
        assert_eq!(voice.echo_reduction, Some(1));
    }

    /// The widener came on by default at 20%: a `layout.json` with the old
    /// `microphone_wide`, off by default then, turns it on, and only the
    /// new key, set since, keeps it off. A width other than the old 75%
    /// stays.
    #[test]
    fn the_widener_comes_on_at_a_fifth_over_the_old_default() {
        let read = |json| serde_json::from_str::<super::Voice>(json).unwrap();
        let untouched = read(r#"{"microphone_wide": false}"#);
        assert!(untouched.microphone_wide());
        assert_eq!(
            crate::settings::voice::width_value(&untouched),
            (20, 4),
            "the old 75% was never kept"
        );
        assert!(!read(r#"{"microphone_wide": true, "stereo_widener": false}"#).microphone_wide());
        assert!(read(r#"{"stereo_widener": true}"#).microphone_wide());
        let set = read(r#"{"microphone_width": 50}"#);
        assert_eq!(crate::settings::voice::width_value(&set), (50, 10));
    }
}
