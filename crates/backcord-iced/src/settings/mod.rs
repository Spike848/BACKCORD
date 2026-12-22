//! Settings, with its Discord look: a card over the dimmed window, the
//! sections down its left under the account and a search (Account folding
//! its three pages under it, as Discord's own sidebar does), which build
//! this is at their foot, and the chosen section's page on the right under its
//! title and the close button. Escape, the close button or a click outside
//! closes it.
//!
//! It's a screen on the contract `docs/client/structure.md` describes: its
//! state ([`Settings`]) lives in the app's slot only while it's open, and
//! closing it lets go of the theme editor, the camera being tried, the
//! microphone's gate meter and whatever the pages made. Its updates work
//! through a [`Cx`]: what the pages change is kept at once in
//! `layout.json` and handed to the core; what others show of it is told
//! with [`Request::Changed`]. Its view reads a [`Ctx`]. The window's theme
//! follows [`Settings::preview`] while the editor is open, and its videos
//! the camera being tried. The pages are built of the form kit
//! (`form.rs`); each page's module holds its view and what its controls
//! do.

pub(crate) mod appearance;
pub mod backup;
pub mod keybinds;
mod pages;
mod theme_parts;
mod theme_preview;
pub(crate) use pages::copy_sound;
pub mod updates;

#[cfg(test)]
pub use pages::ClipsEvent;
#[cfg(test)]
pub use pages::ComposingSetting;
#[cfg(test)]
pub use pages::DataEvent;
pub use pages::Extra;
#[cfg(test)]
pub use pages::GameEvent;
#[cfg(test)]
pub(crate) use pages::NotifySetting;
#[cfg(test)]
pub use pages::PluginGroup;
pub(crate) use pages::Pref;
#[cfg(test)]
pub use pages::PrivacyEvent;
#[cfg(test)]
pub use pages::QuestifyChange;
#[cfg(test)]
pub use pages::QuickSetting;
pub use pages::SecurityEvent;
/// What the tests change Translate Messages with.
#[cfg(test)]
pub(crate) use pages::Translation;
pub use pages::apply_av;
pub use pages::apply_local_decoration;
#[cfg(test)]
pub use pages::blocked_matching;
pub use pages::localedit;
pub use pages::look_plugins;
pub use pages::message_size;
pub use pages::mp1_settings;
pub use pages::mp2_plugins;
pub use pages::mp3_plugins;
pub use pages::mp4_plugins;
pub use pages::mp5_plugins;
pub use pages::mp6_plugins;
pub use pages::mq1_plugins;
pub use pages::mq2_plugins;
pub use pages::mq3_plugins;
pub use pages::mq4_plugins;
pub use pages::mq5_plugins;
pub use pages::mq6_plugins;
pub use pages::mq7_plugins;
pub use pages::mq8b_plugins;
pub use pages::mq9_plugins;
pub use pages::mq10_plugins;
pub use pages::mq11_plugins;
pub use pages::mr1_plugins;
pub use pages::mr2_plugins;
pub use pages::mr3_plugins;
pub use pages::mr4_plugins;
pub use pages::mr5_plugins;
pub use pages::people_plus;
#[cfg(test)]
pub use pages::plugin_homes;
pub use pages::presence_plugins;
pub use pages::profile_plugins;
pub use pages::purge_plugins;
pub use pages::risky_plugins::{
    ANCHOR_PERSON, FOLLOW_ME_PEOPLE, Job as RiskyJob, Risky, SHARE_BAN_PEOPLE, is_on as risky_on,
    risky_text, run_job as run_risky_job, set_text as set_risky_text,
};
pub use pages::sendguard_settings;
pub use pages::timed_messages;
pub use pages::tool_plugins::{self, Job as ToolJob, run_job as run_tool_job};
pub(crate) use pages::{People, listed_person, mark_person, notify_menus, notify_rules, quiet_now};
pub(crate) use pages::{Tweak, auto_theme, clean_name};
pub use pages::{
    app_pictures, auto_bump, auto_delete, auto_voice_status, blocked_pictures, custom_activity,
    emulate_platform, fake_nitro, language, network, relationship_notifier,
};
pub use pages::{
    apply_compose_plus, apply_composing, apply_profile_plugins, apply_quick_tools, scheduled_list,
};
pub use pages::{apply_server_plugins, server_plugins};
pub use pages::{ignored_activities, music_presence};
pub mod voice;

use crate::widgets::scroll_view;
use backcord_core::application::{
    Action, AppState, BoostQuestion, DataInput, InventoryInput, LinkedInput, SecurityInput,
};
use backcord_core::new_tags::{self, Page as NewPage};
use iced::{
    Alignment, Color, Element, Length, Task,
    widget::{Space, button, column, container, row, text},
};

use crate::{
    app::Message,
    controls::{self, bar},
    ctx::{self, Ctx, Cx, Focus, Request, Screen},
    fonts::BOLD,
    form,
    pictures::Icon,
    slot::{Closes, Why},
    style::scrollbar,
    theme::Theme,
};

use appearance::Editor;
pub use appearance::Event as ThemeEvent;
#[cfg(test)]
pub use theme_preview::LINGER;

/// Tab on Themes: the next field takes the keys, or with Shift the one
/// before.
pub fn theme_focus(forward: bool) -> Message {
    Message::Settings(Event::Theme(appearance::Event::Focus(forward)))
}

/// A beat while Themes' preview shows: it goes once nothing has changed
/// for a moment.
pub fn theme_linger() -> Message {
    Message::Settings(Event::Theme(appearance::Event::Linger))
}

/// Mic Test Button: Voice & video opened, then its mic test started (or
/// stopped, while it runs).
pub fn mic_test_messages() -> [Message; 2] {
    [
        Message::Settings(Event::Open(Section::Voice)),
        Message::Settings(Event::Voice(voice::Event::MicTest)),
    ]
}

/// A beat while the mic test runs: why it hears nothing, looked at again.
pub fn silence_beat() -> Message {
    Message::Settings(Event::Voice(voice::Event::Silence))
}

/// Whether the mic test runs on Voice & video.
pub fn mic_testing(settings: &Settings) -> bool {
    settings.section() == Section::Voice && settings.voice.testing
}

/// What a theme editor's change sends.
#[cfg(test)]
pub fn appearance_event(event: ThemeEvent) -> Message {
    Message::Settings(Event::Theme(event))
}

/// How far the card sits in from the window's edges, and the sections'
/// column's width.
const MARGIN: f32 = 72.0;
const NAV: f32 = 266.0;
/// A section's row in the column, a folded group's page's, the page's
/// header over it.
const NAV_ROW: f32 = 40.0;
const NAV_LEAF: f32 = 34.0;
const HEADER: f32 = 48.0;
/// The search's field, and the page's scrollable.
pub const SEARCH: &str = "settings-search";
const PAGE: &str = "settings-page";

/// One of Settings' sections.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    /// Account Info: the account's card, username, email, phone, age
    /// group, and disabling or deleting it.
    Account,
    /// The password, two-factor authentication and the devices signed in
    /// to the Discord account.
    PasswordSecurity,
    /// The Discord account's standing and violations.
    AccountStatus,
    Voice,
    Messages,
    Notifications,
    Discord,
    Advanced,
    Security,
    /// Themes: the themes, colours, corners, background and menus.
    Appearance,
    /// What costs drawing: the title bar and profiles' extras.
    Performance,
    Games,
    /// Who can send DMs and friend requests, spam and media filters, and
    /// who sees the full profile.
    Privacy,
    /// Where the activity shows and who can join it.
    ActivityPrivacy,
    /// Clips: saving a stream's last seconds, and the clips saved.
    Clips,
    /// The game overlay, off unless turned on.
    Overlay,
    Keybinds,
    /// The interface's language.
    Language,
    About,
    Extras,
    /// Tools: the plugins that are tools of their own (`plugin_homes.rs`).
    Tools,
    /// Backy's pages under PLUGINS (`backy.rs`), in this order: Backy
    /// Scanner, the scan of the servers chosen for who shares more with
    /// this account (`backy/mutual.rs`); Backy Presence Lab, the people
    /// followed and their sessions (`backy/lab.rs`); Backy Send Trail, what
    /// was sent, its history and purge; and Stalking (`backy/stalking.rs`).
    BackyScanner,
    BackyPresenceLab,
    BackySendTrail,
    Stalking,
    /// The accounts on other services linked to the Discord account.
    Connections,
    /// The applications the Discord account authorized.
    AuthorizedApps,
    /// The account's Server Boosts: where each is, moving and canceling
    /// them.
    ServerBoost,
    /// The gifts the account bought, their links, and redeeming a code.
    GiftInventory,
}

impl Section {
    /// The page as NEW tags name it, for those with tagged settings.
    fn page(self) -> Option<NewPage> {
        match self {
            Section::About => Some(NewPage::About),
            _ => None,
        }
    }

    /// The name its page's folded sections are kept by.
    fn key(self) -> &'static str {
        match self {
            Section::Account => "account",
            Section::PasswordSecurity => "password-security",
            Section::AccountStatus => "account-status",
            Section::Voice => "voice",
            Section::Messages => "messages",
            Section::Notifications => "notifications",
            Section::Discord => "blocked",
            Section::Advanced => "advanced",
            Section::Security => "security",
            Section::Appearance => "themes",
            Section::Performance => "performance",
            Section::Games => "games",
            Section::Privacy => "privacy",
            Section::ActivityPrivacy => "activity-privacy",
            Section::Clips => "clips",
            Section::Overlay => "overlay",
            Section::Keybinds => "keybinds",
            Section::Language => "language",
            Section::About => "updates",
            Section::Extras => "plugins",
            Section::Tools => "tools",
            Section::BackyScanner => "backy-scanner",
            Section::BackyPresenceLab => "backy-presence-lab",
            Section::BackySendTrail => "backy-send-trail",
            Section::Stalking => "stalking",
            Section::Connections => "connections",
            Section::AuthorizedApps => "authorized-apps",
            Section::ServerBoost => "server-boost",
            Section::GiftInventory => "gift-inventory",
        }
    }

    /// The page's title in the header.
    fn title(self) -> &'static str {
        match self {
            Section::Account => backcord_iced_kit::i18n::tr("Account Info"),
            Section::PasswordSecurity => backcord_iced_kit::i18n::tr("Password & Security"),
            Section::AccountStatus => backcord_iced_kit::i18n::tr("Account Status"),
            Section::Voice => backcord_iced_kit::i18n::tr("Voice & Video"),
            Section::Messages => backcord_iced_kit::i18n::tr("Messages"),
            Section::Notifications => backcord_iced_kit::i18n::tr("Notifications"),
            Section::Discord => backcord_iced_kit::i18n::tr("Blocked accounts"),
            Section::Advanced => backcord_iced_kit::i18n::tr("Advanced"),
            Section::Security => backcord_iced_kit::i18n::tr("Security"),
            Section::Appearance => backcord_iced_kit::i18n::tr("Themes"),
            Section::Performance => backcord_iced_kit::i18n::tr("Performance"),
            Section::Games => backcord_iced_kit::i18n::tr("Game Activity"),
            Section::Privacy => backcord_iced_kit::i18n::tr("Privacy & Safety"),
            Section::ActivityPrivacy => backcord_iced_kit::i18n::tr("Activity Privacy"),
            Section::Clips => backcord_iced_kit::i18n::tr("Clips"),
            Section::Overlay => backcord_iced_kit::i18n::tr("Game Overlay"),
            Section::Keybinds => backcord_iced_kit::i18n::tr("Keybinds"),
            Section::Language => backcord_iced_kit::i18n::tr("Language"),
            Section::About => backcord_iced_kit::i18n::tr("Updates"),
            Section::Extras => backcord_iced_kit::i18n::tr("Plugins"),
            Section::Tools => backcord_iced_kit::i18n::tr("Tools"),
            Section::BackyScanner => backcord_iced_kit::i18n::tr("Backy Scanner"),
            Section::BackyPresenceLab => backcord_iced_kit::i18n::tr("Backy Presence Lab"),
            Section::BackySendTrail => backcord_iced_kit::i18n::tr("Backy Send Trail"),
            Section::Stalking => backcord_iced_kit::i18n::tr("Stalking"),
            Section::Connections => backcord_iced_kit::i18n::tr("Connections"),
            Section::AuthorizedApps => backcord_iced_kit::i18n::tr("Authorized Apps"),
            Section::ServerBoost => backcord_iced_kit::i18n::tr("Server Boost"),
            Section::GiftInventory => backcord_iced_kit::i18n::tr("Gift Inventory"),
        }
    }

    fn icon(self) -> Icon {
        match self {
            Section::Account => Icon::User,
            Section::PasswordSecurity => Icon::Lock,
            Section::AccountStatus => Icon::Verified,
            Section::Voice => Icon::Mic,
            Section::Messages => Icon::MessageCircle,
            Section::Notifications => Icon::Bell,
            Section::Discord => Icon::Ban,
            Section::Advanced => Icon::Settings,
            Section::Security => Icon::Lock,
            Section::Appearance => Icon::Palette,
            Section::Performance => Icon::Settings,
            Section::Games => Icon::Play,
            Section::Privacy => Icon::Shield,
            Section::ActivityPrivacy => Icon::Gamepad,
            Section::Clips => Icon::Clips,
            Section::Overlay => Icon::Monitor,
            Section::Keybinds => Icon::Keyboard,
            Section::Language => Icon::Globe,
            Section::About => Icon::Refresh,
            Section::Extras => Icon::CirclePlus,
            Section::Tools => Icon::Gavel,
            Section::BackyScanner
            | Section::BackyPresenceLab
            | Section::BackySendTrail
            | Section::Stalking => Icon::Backy,
            Section::Connections => Icon::Globe,
            Section::AuthorizedApps => Icon::Verified,
            Section::ServerBoost => Icon::Gem,
            Section::GiftInventory => Icon::Shop,
        }
    }

    /// The settings on its page a search finds it by, besides its title,
    /// in English.
    fn terms(self) -> &'static [&'static str] {
        match self {
            Section::Appearance => &[
                "Phoenix animations",
                "Speaking lights in profile colours",
                "Flaming buttons",
                "Neon icons and text",
                "Avatar neon",
                "Avatar neon colour",
                "Neon icon colour",
            ],
            Section::Privacy => &[
                "Direct Messages",
                "Friend Requests",
                "Spam",
                "Sensitive content filters",
                "Profile Privacy",
                "How Discord Uses My Data",
                "Request all of my data",
            ],
            Section::ActivityPrivacy => &["Activity joining", "Allow friends to join my game"],
            Section::Language => &["Select a Language", "Translate Messages"],
            Section::Clips => &["Enable Clipping", "Clips Gallery", "Clipping Keybind"],
            Section::Overlay => &["Enable Overlay", "Overlay"],
            Section::ServerBoost => &["Transfer Boost", "Active Boosts"],
            Section::GiftInventory => &["Redeem Codes", "Gifts I Purchased"],
            // Its Advanced protection (`hardening.rs`), at its foot.
            Section::Security => &[
                "Hardening",
                "Advanced protection",
                "Warn about suspicious attachments",
                "Block embeds from unknown sites",
                "Allowed embed domains",
                "Don't autoplay GIFs",
                "Request firewall",
                "Security log",
                "Record network requests",
                "Request log",
                "Allow camera",
                "Allow microphone",
                "Allow screen sharing",
                "Push-to-talk time limit",
                "Block unsafe links",
                "Open links in",
            ],
            Section::BackyScanner => &[
                "Mutual Scanner",
                "Scan cached members",
                "Refresh from cache",
            ],
            Section::BackyPresenceLab => &[
                "Presence Lab",
                "Log sessions of the people I follow",
                "People followed",
            ],
            Section::BackySendTrail => &[
                "Send Trail",
                "Record what I send",
                "Selective outbound purge",
            ],
            Section::Stalking => &["Targets", "Stalking log", "Stalk in the user menu"],
            _ => &[],
        }
    }

    /// Whether a search for `query`, lowercase, finds it: by its title,
    /// by a setting named apart from it, or by its group's for Activities
    /// & Authorizations'.
    fn found(self, query: &str) -> bool {
        query.is_empty()
            || self.title().to_lowercase().contains(query)
            || self.terms().iter().any(|term| {
                backcord_iced_kit::i18n::tr(term)
                    .to_lowercase()
                    .contains(query)
            })
            || (LINKED_PAGES.contains(&self)
                && backcord_iced_kit::i18n::tr(LINKED)
                    .to_lowercase()
                    .contains(query))
    }
}

/// The last group, Discord's Connections and Authorized Apps under the name
/// BACKCORD gives them.
const LINKED: &str = "Activities & Authorizations";
const LINKED_PAGES: [Section; 2] = [Section::Connections, Section::AuthorizedApps];

/// The key the column's `group` is kept folded by.
pub fn nav_key(group: &str) -> String {
    crate::form::fold_key("nav", group)
}

/// The pages Account folds under it in the column, as Discord's does.
const ACCOUNT_PAGES: [Section; 3] = [
    Section::Account,
    Section::PasswordSecurity,
    Section::AccountStatus,
];

/// The column's groups and their sections, as Discord's settings group
/// them; the first group's are Account's pages.
const GROUPS: [(&str, &[Section]); 6] = [
    ("User Settings", &ACCOUNT_PAGES),
    (
        "Billing Settings",
        &[Section::ServerBoost, Section::GiftInventory],
    ),
    (
        "Experience",
        &[
            Section::Voice,
            Section::Messages,
            Section::Notifications,
            Section::Appearance,
            Section::Performance,
        ],
    ),
    (
        "App Settings",
        &[
            Section::Discord,
            Section::Privacy,
            Section::Games,
            Section::ActivityPrivacy,
            Section::Clips,
            Section::Overlay,
            Section::Keybinds,
            Section::Language,
            Section::Advanced,
            Section::Security,
            Section::About,
        ],
    ),
    (
        "PLUGINS",
        &[
            Section::Extras,
            Section::Tools,
            Section::BackyScanner,
            Section::BackyPresenceLab,
            Section::BackySendTrail,
            Section::Stalking,
        ],
    ),
    (LINKED, &LINKED_PAGES),
];

/// Which dropdown is open, at most one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drop {
    Microphone,
    Speaker,
    Camera,
    Entrance,
    Start,
    /// Language's languages to translate into: messages, and what's
    /// written.
    TranslateTo,
    TranslateSentTo,
    /// A keybind's action, by its row.
    Keybind(usize),
    /// Keyboard Sounds' switch.
    KeyboardSwitch,
}

/// Settings while open.
#[derive(Default)]
pub struct Settings {
    pub section: Option<Section>,
    /// How Bulk Actions' last friends list export or import went.
    pub mass_note: Option<String>,
    /// The word typed to confirm Delete all DMs.
    pub wipe_word: String,
    pub query: String,
    pub open: Option<Drop>,
    /// The version was copied a moment ago, which the stamp and About say.
    pub copied: bool,
    /// Appearance's theme editor while it's open, and the theme as edited,
    /// which the window shows meanwhile.
    pub editor: Option<Editor>,
    /// Themes' colours: the one whose palette is open, and its pad.
    pub quick: Option<(usize, crate::widgets::Hsv, String)>,
    /// A neon colour's hex as typed while it isn't one yet: Avatar neon's
    /// (true) or Neon icons and text's.
    pub neon_hex: Option<(bool, String)>,
    /// How the last theme import or export went, under the themes.
    pub theme_note: Option<String>,
    /// Advanced's Settings Backup: how the last export or import went, and
    /// a backup read, waiting for Apply.
    pub backup: backup::State,
    /// Themes' sections whose More options are open, a bit each
    /// (`appearance::MORE_*`).
    pub more: u8,
    /// What Themes' preview shows, over the row being changed, and when
    /// it last changed: it goes once nothing has for
    /// `theme_preview::LINGER`.
    pub glimpse: Option<(theme_preview::Glimpse, std::time::Instant)>,
    preview: Option<Theme>,
    /// Voice's state while it shows: the push-to-talk key being recorded,
    /// the camera being tried, the gate's meter, the entrance sounds.
    pub voice: voice::Voice,
    /// Game Activity's draft of a game.
    pub game: pages::GameDraft,
    /// The Clips Gallery's clips, as last read from their folder.
    pub clip_list: Vec<backcord_core::clips::Saved>,
    /// The clip being edited, in place of the Clips page's list.
    pub clip_editor: Option<pages::ClipEditor>,
    /// Why the last clip chosen to edit couldn't be opened.
    pub clip_note: Option<String>,
    /// Why the last file chosen for a sound wasn't taken.
    pub sound_note: Option<String>,
    /// The keybind being recorded, and the keys pressed so far.
    pub record: Option<keybinds::Recording>,
    /// How many people blocked the Discord page lists, and its search.
    pub blocked_shown: usize,
    pub blocked_search: String,
    /// Security's App Lock: a new password as it's typed.
    pub lock_password: String,
    /// Status Cycler's field for the next status.
    pub status_draft: String,
    /// Text Replace's fields for a new rule and its test.
    pub composing: pages::ComposingDrafts,
    /// Extra Features: the feature whose settings' dialog is open.
    extra: Option<pages::Extra>,
    /// Auto Voice Status's status as it's written in its dialog, and as it
    /// shows: its Markdown laid out, its custom emoji as their pictures.
    pub auto_status: crate::field::Draft,
    auto_status_shown: Option<std::sync::Arc<crate::markdown::Body>>,
    /// Custom Activity's card as it would show, and since when its "since
    /// it's set" time counts.
    activity_preview: Option<crate::profile::look::ActivityLook>,
    activity_since: u64,
    /// What the desktop says of starting at sign-in and Discord's links,
    /// read as Settings opens and after each change.
    pub platform: Platform,
    /// Account's pages are folded away under it in the column.
    pub account_folded: bool,
    /// Privacy & Safety asks whether allowing DMs or not goes for the
    /// servers joined already: what was chosen, while it asks.
    pub dms_question: Option<bool>,
    /// Account Info shows the email and the phone in full, not masked.
    pub reveal_email: bool,
    pub reveal_phone: bool,
    /// The QR code of the authenticator app's secret being set up, made
    /// once for its address.
    qr: std::cell::RefCell<Option<(String, iced::advanced::image::Handle, f32)>>,
    /// Server Boost's search for the server a boost goes to.
    pub boost_search: String,
    /// Plugins' search, by name and what each does.
    pub plugin_search: String,
    /// The plugin whose card shows what it does, by its name.
    pub plugin_info: Option<String>,
    /// Load Plugin's outcome: the plug-in's id, or why it didn't load.
    pub plugin_note: Option<Result<String, String>>,
    /// Gift Inventory's code as typed, and whether Redeem found no code in
    /// it.
    pub redeem: String,
    pub redeem_invalid: bool,
    /// Backy Scanner's history: its search, filters, page and picks.
    pub backy: crate::backy::Scanner,
    /// Security's Advanced protection (`hardening.rs`) while it shows.
    pub hardening: crate::hardening::Page,
}

/// Starting at sign-in, where the build and the desktop can: none where
/// they can't.
#[derive(Clone, Copy, Debug, Default)]
pub struct Platform {
    pub autostart: Option<bool>,
}

impl Settings {
    pub fn section(&self) -> Section {
        self.section.unwrap_or(Section::Account)
    }

    /// The QR code that carries `address`, made the first time it's drawn
    /// and kept while it's the one shown.
    fn qr_code(&self, address: &str) -> Option<(iced::advanced::image::Handle, f32)> {
        let mut kept = self.qr.borrow_mut();
        if kept.as_ref().is_none_or(|(shown, ..)| shown != address) {
            *kept = crate::signin::qr_code(address)
                .map(|(code, side)| (address.to_owned(), code, side));
        }
        kept.as_ref().map(|(_, code, side)| (code.clone(), *side))
    }
}

/// BACKCORD's folders Advanced opens, as Discord's Folders does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Folder {
    /// The data folder: the account, settings and Discord's files.
    Data,
    /// The pictures and previews kept on disk.
    Cache,
    /// Where `backcord.log` is, on Windows; elsewhere the log goes to
    /// standard error, as the journal or a terminal keeps it.
    #[cfg_attr(
        not(windows),
        allow(dead_code, reason = "only Windows writes a log file")
    )]
    Logs,
}

impl Folder {
    /// Its path, from the data folder.
    pub fn path(self, root: &std::path::Path) -> std::path::PathBuf {
        match self {
            Self::Data | Self::Logs => root.to_owned(),
            Self::Cache => root.join("discord-media"),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Event {
    Open(Section),
    /// Account's row folds its pages away, or unfolds them and shows Account
    /// Info.
    FoldAccount,
    /// Fold or unfold a section of Settings, by the key it's kept by.
    Fold(String),
    /// Opens them on the section last shown, as the account card's cog
    /// does.
    Reopen,
    Close,
    Search(String),
    /// A dropdown opened or closed.
    Drop(Drop),
    CopyVersion,
    CopiedDone,
    EditProfile,
    /// A preference changed: see [`pages::Pref`].
    Pref(pages::Pref),
    /// Choosing a file for a sound, by its place in `Sound::ALL`, and
    /// the file chosen, copied in (none when the dialog was closed).
    PickSound(usize),
    /// Custom Stream Preview's picture: the file dialog, and what it chose.
    PickStreamPreview,
    /// Custom App Icon's picture: the file dialog, and what it chose.
    PickAppIcon,
    AppIconPicked(Option<std::path::PathBuf>),
    StreamPreviewPicked(Option<std::path::PathBuf>),
    /// SoundPad: the file dialog for sounds and what it chose, a sound
    /// played by its place, and Stop.
    PickSoundPad,
    SoundPadPicked(Vec<std::path::PathBuf>),
    SoundPadPlay(usize),
    /// Something done in Bulk Actions' dialog.
    Mass(backcord_core::application::MassInput),
    /// Delete all DMs, in Bulk Actions: the word typed to confirm it, and
    /// its start or stop.
    WipeWord(String),
    WipeDms(backcord_core::application::WipeInput),
    /// Bulk Actions' friends list: saved to a file, or read from one.
    ExportFriends,
    /// Fake Typing's beat, every few seconds while it's on.
    FakeTypingTick,
    /// A room opened from Plugins, such as Voice Watch's live list.
    OpenRoom(String),
    /// Virtual Camera's file: asked for, then chosen or removed.
    PickVirtualCamera,
    VirtualCameraPicked(Option<std::path::PathBuf>),
    /// Some text copied, such as a found message's link, and the notice
    /// that says what was copied (English; the notice is translated where
    /// it shows).
    CopyText(String, &'static str),
    /// Video Download's end: the file's name, or why not.
    VideoDownloaded(Result<String, String>),
    FriendsSaved(Option<std::path::PathBuf>),
    ImportFriends,
    /// Bulk Actions' data package: picked, then read.
    PickPackage,
    /// The data package's DM channels, read off the window's thread, or
    /// why it couldn't be; none when no file was picked.
    PackageRead(Option<Result<Vec<backcord_core::data_package::PackageDm>, String>>),
    FriendsPicked(Option<std::path::PathBuf>),
    SoundPadStop,
    SoundPicked(usize, Option<Result<crate::layout::ChosenSound, String>>),
    /// My Account's and the Discord page's buttons.
    Account(pages::AccountEvent),
    /// My Account's security, Devices, and their dialogs.
    Security(pages::SecurityEvent),
    Game(pages::GameEvent),
    Clips(pages::ClipsEvent),
    Overlay(pages::OverlayEvent),
    /// Privacy & Safety's and Activity Privacy's choices.
    Privacy(pages::PrivacyEvent),
    /// The data request, consents and email settings.
    Data(pages::DataEvent),
    Voice(voice::Event),
    Theme(appearance::Event),
    /// Recording a keybind starts or stops: push to talk's or a row's.
    Record(keybinds::Target, bool),
    /// A key went down or up, or the window lost the focus, while one is
    /// recorded.
    Heard(keybinds::Heard),
    Keybind(keybinds::Event),
    /// Advanced's Restart BACKCORD, after the GPU setting changed.
    Restart,
    /// Advanced's Folders: one opened in the file manager.
    OpenFolder(Folder),
    /// Advanced's Settings Backup.
    Backup(backup::Event),
    /// Extra Features: a feature's settings' dialog opens, or closes.
    Extra(Option<pages::Extra>),
    /// Auto Voice Status's field: what's typed in it, an emoji's `:name:`
    /// picked into it at its caret, a style from the formatting panel.
    AutoStatus(crate::field::Event),
    AutoStatusInsert(String),
    AutoStatusFormat(crate::format::Style),
    /// Something done on Connections or Authorized Apps.
    Linked(LinkedInput),
    /// Something done on Server Boost or Gift Inventory.
    Inventory(InventoryInput),
    /// Server Boost's search for a server, as typed.
    BoostSearch(String),
    /// Plugins' search typed; a card's info button, by the plugin's name.
    PluginSearch(String),
    PluginInfo(String),
    /// Custom plug-ins: Load Plugin's file, and what came of it; the
    /// folder; looking again; a plug-in on or off, reloaded or removed;
    /// the console cleared.
    PickPlugin,
    PluginPicked(Option<Result<String, String>>),
    PluginFolder,
    PluginsRescan,
    PluginEnable(String, bool),
    PluginReload(String),
    PluginRemove(String),
    PluginConsoleClear,
    /// GIF Transfer: the favourite GIFs saved to a file, or a file's added
    /// to them, and what came of it.
    ExportGifs,
    GifsExported(Option<Result<(), String>>),
    ImportGifs,
    GifsImported(Option<Result<Vec<backcord_core::chat::Gif>, String>>),
    /// Gift Inventory's code as typed, and Redeem, which opens it as a
    /// gift link's dialog.
    RedeemTyped(String),
    Redeem,
    /// A gift link copied, by its code.
    CopyGiftLink(String),
    /// Something done on Backy Scanner's page.
    Backy(crate::backy::Event),
    /// Something done on Hardening's page.
    Hardening(crate::hardening::Event),
}

impl Settings {
    /// Custom Activity's preview, from what's written now.
    fn show_activity(&mut self, cx: &mut Cx<'_>) {
        let data = cx
            .layout
            .prefs
            .custom_activity_data
            .clone()
            .unwrap_or_default();
        self.activity_preview = backcord_core::extras::preview(&data, self.activity_since)
            .map(|activity| crate::profile::look::activity_look(&activity));
        let pictures = self.preview_pictures();
        if !pictures.is_empty() {
            cx.dispatch(Action::LoadPictures(pictures));
        }
    }

    /// The pictures Custom Activity's preview shows.
    pub fn preview_pictures(&self) -> Vec<String> {
        self.activity_preview
            .iter()
            .flat_map(|look| [&look.large, &look.small])
            .flatten()
            .cloned()
            .collect()
    }

    /// The status Auto Voice Status learned in the voice channel, kept as
    /// the one chosen, unless it's the one already.
    pub fn learned_status(&mut self, learned: String, cx: &mut Cx<'_>) {
        if cx.layout.prefs.auto_voice_status_text.as_deref() == Some(learned.as_str()) {
            return;
        }
        self.auto_status.reset(&learned);
        self.auto_status_written(learned, cx);
    }

    /// Auto Voice Status's status written anew: kept, handed the core, and
    /// shown.
    fn auto_status_written(&mut self, written: String, cx: &mut Cx<'_>) {
        self.show_auto_status(&written, cx);
        self.pref(pages::Pref::AutoVoiceStatusText(written), cx);
    }

    /// Lays out how Auto Voice Status's status shows, its custom emoji, by
    /// their `:name:`, as their pictures, which are asked for.
    fn show_auto_status(&mut self, written: &str, cx: &mut Cx<'_>) {
        if written.trim().is_empty() {
            self.auto_status_shown = None;
            return;
        }
        // Emoji in Discord's form, as the field gives them, by their names.
        let (written, tagged) = backcord_core::chat::named_emoji(written);
        let written = written.as_str();
        let mut used: Vec<backcord_core::chat::CustomEmoji> = tagged
            .into_iter()
            .map(|mut emoji| {
                emoji.picture = backcord_core::backcord_discord::ready::custom_emoji(
                    &emoji.id,
                    emoji.animated,
                    backcord_core::chat::EMOJI_PICTURE_SIZE,
                );
                emoji
            })
            .collect();
        if written.contains(':') {
            for emoji in cx
                .client
                .app
                .emoji_sets()
                .into_iter()
                .flat_map(|set| set.emoji)
            {
                if written.contains(emoji.text.as_str())
                    && !used.iter().any(|known| known.text == emoji.text)
                {
                    used.push(emoji);
                }
            }
        }
        let pictures: Vec<String> = used
            .iter()
            .map(|emoji| emoji.picture.clone())
            .filter(|picture| !picture.is_empty())
            .collect();
        if !pictures.is_empty() {
            cx.dispatch(Action::LoadPictures(pictures));
        }
        let link = crate::theme::rgb(cx.theme.link);
        let mut body = crate::markdown::parse(written, &[], link, "auto-status", |_| true);
        crate::markdown::with_emoji(&mut body, &used);
        self.auto_status_shown = Some(std::sync::Arc::new(body));
    }

    /// Settings as they open: the menus and the call's popups close under
    /// them, the keys go nowhere, and what the desktop says of the platform
    /// choices is read. [`Settings::show`] then shows a section.
    pub fn open(cx: &mut Cx<'_>) -> Self {
        cx.request(Request::CloseMenus);
        cx.request(Request::ClosePopups);
        cx.request(Request::Focus(Focus::Nobody));
        let mut settings = Self {
            blocked_shown: pages::BLOCKED_STEP,
            extra: None,
            ..Self::default()
        };
        settings.read_platform_choices();
        settings
    }

    /// Shows a section: leaving Appearance cancels the theme being edited,
    /// leaving Voice stops what it ran; Voice & video also lists the
    /// devices again.
    pub fn show(&mut self, section: Section, cx: &mut Cx<'_>) -> Task<Message> {
        let before = self.section;
        self.section = Some(section);
        self.open = None;
        self.record = None;
        if let Some(before) = before.filter(|before| *before != section) {
            leave_new(cx, before);
        }
        if before == Some(Section::Appearance) && section != Section::Appearance {
            self.cancel_theme(cx);
        }
        if before == Some(Section::Voice) && section != Section::Voice {
            self.end_mic_test(cx);
            self.voice = voice::Voice::default();
        }
        if section == Section::Voice && before != Some(Section::Voice) {
            self.enter_voice(cx);
        }
        // What a page left open goes with it; what Discord says of the
        // account, its devices and its standing are read afresh.
        if before.is_some_and(|before| before != section && ACCOUNT_PAGES.contains(&before)) {
            cx.dispatch(Action::Security(SecurityInput::Edit(None)));
        }
        if before == Some(Section::PasswordSecurity) && section != Section::PasswordSecurity {
            cx.dispatch(Action::Security(SecurityInput::AskLogOut(None)));
        }
        let discord = discord_linked(cx.state()) || cx.state().preview;
        if discord && before != Some(section) {
            match section {
                Section::Account => {
                    cx.dispatch(Action::Security(SecurityInput::LoadAccount));
                }
                Section::PasswordSecurity => {
                    cx.dispatch(Action::Security(SecurityInput::LoadAccount));
                    cx.dispatch(Action::Security(SecurityInput::ListDevices));
                }
                Section::AccountStatus => {
                    cx.dispatch(Action::Security(SecurityInput::LoadStanding));
                    cx.dispatch(Action::Security(SecurityInput::LoadAccount));
                }
                Section::Connections => {
                    cx.dispatch(Action::Linked(LinkedInput::LoadConnections));
                }
                Section::AuthorizedApps => cx.dispatch(Action::Linked(LinkedInput::LoadApps)),
                Section::Privacy => {
                    cx.dispatch(Action::Data(DataInput::LoadPrivacy));
                    cx.dispatch(Action::Security(SecurityInput::LoadAccount));
                }
                Section::Notifications => cx.dispatch(Action::Data(DataInput::LoadEmail)),
                Section::ServerBoost => {
                    cx.dispatch(Action::Inventory(InventoryInput::LoadBoosts));
                }
                Section::GiftInventory => {
                    cx.dispatch(Action::Inventory(InventoryInput::LoadGifts));
                }
                _ => {}
            }
        }
        if section == Section::Clips {
            self.clip_list = pages::clips_list(cx);
        }
        if crate::backy::is_page(section) {
            self.backy.read(section);
        }
        let looked = if section == Section::Security {
            self.hardening.open(&cx.layout.prefs)
        } else {
            Task::none()
        };
        if ACCOUNT_PAGES.contains(&section) {
            self.account_folded = false;
        }
        if !ACCOUNT_PAGES.contains(&section) || before.is_none() {
            self.reveal_email = false;
            self.reveal_phone = false;
        }
        cx.touch();
        // Another page starts at its top.
        Task::batch([
            looked,
            iced::widget::operation::snap_to(
                iced::widget::Id::new(PAGE),
                iced::widget::scrollable::RelativeOffset::START,
            ),
        ])
    }

    pub fn update(&mut self, event: Event, cx: &mut Cx<'_>) -> Task<Message> {
        if let Some(glimpse) = self.glimpse_of(&event) {
            self.glimpse = Some((glimpse, std::time::Instant::now()));
        }
        match event {
            Event::Open(section) => return self.show(section, cx),
            Event::FoldAccount => {
                if self.account_folded || !ACCOUNT_PAGES.contains(&self.section()) {
                    return self.show(Section::Account, cx);
                }
                self.account_folded = true;
            }
            Event::Fold(key) => {
                let folded = &mut cx.layout.prefs.folded_settings;
                if let Some(at) = folded.iter().position(|one| *one == key) {
                    folded.remove(at);
                } else {
                    folded.push(key);
                }
                let folded = folded.clone();
                cx.keep("folded_settings", folded);
            }
            // The root opens them on the section kept, open or not.
            Event::Reopen => {}
            Event::Close => cx.request(Request::Close(Screen::Settings)),
            Event::Search(query) => self.query = query,
            Event::Drop(drop) => {
                self.open = (self.open != Some(drop)).then_some(drop);
                // What opened may show pictures, such as the entrance
                // sounds' soundboard.
                cx.touch();
            }
            Event::CopyVersion => {
                self.copied = true;
                return Task::batch([
                    iced::clipboard::write(cx.build.summary.clone()),
                    crate::after(
                        std::time::Duration::from_secs(2),
                        Message::Settings(Event::CopiedDone),
                    ),
                ]);
            }
            Event::CopiedDone => self.copied = false,
            Event::Extra(extra) => {
                {
                    use backcord_core::application::{Action, MassInput};
                    if extra == Some(pages::Extra::BulkActions) {
                        cx.dispatch(Action::MassActions(MassInput::Open));
                    } else if cx.state().mass_actions.is_some() {
                        cx.dispatch(Action::MassActions(MassInput::Close));
                    }
                }
                if extra == Some(pages::Extra::AutoVoiceStatus) {
                    let written = cx
                        .layout
                        .prefs
                        .auto_voice_status_text
                        .clone()
                        .unwrap_or_default();
                    let known: Vec<backcord_core::chat::CustomEmoji> = cx
                        .client
                        .app
                        .emoji_sets()
                        .into_iter()
                        .flat_map(|set| set.emoji)
                        .collect();
                    let written = backcord_core::chat::wire_emoji(&written, &known);
                    self.auto_status.reset(&written);
                    self.show_auto_status(&written, cx);
                }
                self.extra = extra;
                if extra == Some(pages::Extra::CustomActivity) {
                    self.activity_since = backcord_core::clock::now_ms();
                    self.show_activity(cx);
                }
                cx.touch();
            }
            Event::AutoStatus(event) => {
                if let crate::field::Event::Edited(mut written, caret) = event {
                    if written
                        .get(..caret)
                        .is_some_and(|before| before.ends_with(':'))
                        && let Some((typed, caret)) = backcord_core::emoji::typed(
                            &written,
                            caret,
                            &cx.client.app.usable_emoji(),
                        )
                    {
                        self.auto_status.replace(&typed, caret);
                        written = typed;
                    }
                    self.auto_status_written(written, cx);
                }
            }
            Event::AutoStatusInsert(inserted) => {
                let draft = &self.auto_status;
                let written = draft.text();
                let at = draft.selected().unwrap_or_else(|| {
                    let caret = draft.caret().min(written.len());
                    caret..caret
                });
                let written = format!("{}{inserted}{}", &written[..at.start], &written[at.end..]);
                draft.replace(&written, at.start + inserted.len());
                self.auto_status_written(written, cx);
                return iced::widget::operation::focus(iced::widget::Id::new(
                    pages::AUTO_STATUS_FIELD,
                ));
            }
            Event::AutoStatusFormat(style) => {
                let draft = &self.auto_status;
                let (written, selected) =
                    crate::format::apply(style, &draft.text(), draft.selected(), draft.caret());
                draft.replace_selecting(&written, selected);
                self.auto_status_written(written, cx);
                return iced::widget::operation::focus(iced::widget::Id::new(
                    pages::AUTO_STATUS_FIELD,
                ));
            }
            Event::Linked(input) => {
                cx.dispatch(Action::Linked(input));
                // A dialog, or the apps' icons, may show.
                cx.touch();
            }
            Event::Inventory(input) => {
                let picking =
                    matches!(input, InventoryInput::Ask(Some(BoostQuestion::Pick { .. })));
                cx.dispatch(Action::Inventory(input));
                if picking {
                    self.boost_search.clear();
                    return iced::widget::operation::focus(iced::widget::Id::new(
                        pages::BOOST_SEARCH,
                    ));
                }
            }
            Event::BoostSearch(query) => self.boost_search = query,
            Event::Backy(event) => return crate::backy::update(&mut self.backy, event, cx),
            Event::Hardening(event) => {
                return crate::hardening::update(&mut self.hardening, event, cx);
            }
            Event::PluginSearch(query) => self.plugin_search = query,
            Event::PickPlugin => {
                return Task::perform(
                    async move {
                        let file = rfd::AsyncFileDialog::new()
                            .set_title(backcord_iced_kit::i18n::tr("Load Plugin"))
                            .add_filter("plugin.toml, ZIP", &["toml", "zip"])
                            .pick_file()
                            .await?;
                        let path = file.path().to_owned();
                        Some(
                            tokio::task::spawn_blocking(move || {
                                backcord_core::plugins::install(&path)
                            })
                            .await
                            .unwrap_or_else(|error| Err(error.to_string())),
                        )
                    },
                    |done| Message::Settings(Event::PluginPicked(done)),
                );
            }
            Event::PluginPicked(None) => {}
            Event::PluginPicked(Some(done)) => self.plugin_note = Some(done),
            Event::PluginFolder => {
                if let Some(folder) = backcord_core::plugins::folder() {
                    if let Err(error) = std::fs::create_dir_all(&folder) {
                        tracing::warn!(%error, "could not make the plug-ins' folder");
                    }
                    crate::browser::open_folder(&folder);
                }
            }
            Event::PluginsRescan => backcord_core::plugins::rescan(),
            Event::PluginEnable(id, on) => backcord_core::plugins::set_enabled(&id, on),
            Event::PluginReload(id) => backcord_core::plugins::reload(&id),
            Event::PluginRemove(id) => {
                self.plugin_note = backcord_core::plugins::remove(&id).err().map(Err);
            }
            Event::PluginConsoleClear => backcord_core::plugins::clear_console(),
            Event::ExportGifs => {
                let Some(favorites) = cx.state().favorite_gifs.clone() else {
                    cx.dispatch(Action::LoadFavoriteGifs);
                    cx.client.app.state.notice = Some(
                        backcord_iced_kit::i18n::tr(
                            "Your favourite GIFs are still loading: try again in a moment.",
                        )
                        .to_owned(),
                    );
                    return Task::none();
                };
                let json = backcord_core::application::favorite_gifs_file(&favorites);
                let links = favorites.iter().fold(String::new(), |mut links, favorite| {
                    use std::fmt::Write as _;
                    writeln!(links, "{}", favorite.src).ok();
                    links
                });
                return Task::perform(
                    async move {
                        let file = rfd::AsyncFileDialog::new()
                            .set_title(backcord_iced_kit::i18n::tr("Export Favorites"))
                            .set_file_name("favorite-gifs.json")
                            .add_filter("JSON", &["json"])
                            .add_filter("Text", &["txt"])
                            .save_file()
                            .await?;
                        let path = file.path().to_owned();
                        let text = if path
                            .extension()
                            .is_some_and(|extension| extension.eq_ignore_ascii_case("txt"))
                        {
                            links
                        } else {
                            json
                        };
                        Some(
                            tokio::fs::write(&path, text)
                                .await
                                .map_err(|error| error.to_string()),
                        )
                    },
                    |done| Message::Settings(Event::GifsExported(done)),
                );
            }
            Event::GifsExported(None) | Event::GifsImported(None) => {}
            Event::GifsExported(Some(done)) => {
                cx.client.app.state.notice = Some(match done {
                    Ok(()) => backcord_iced_kit::i18n::tr("Favourite GIFs saved.").to_owned(),
                    Err(why) => {
                        backcord_iced_kit::i18n::t(format!("Couldn't save the file: {why}"))
                    }
                });
                cx.touch();
            }
            Event::ImportGifs => {
                return Task::perform(
                    async {
                        let file = rfd::AsyncFileDialog::new()
                            .set_title(backcord_iced_kit::i18n::tr("Import Favorites"))
                            .add_filter("JSON, Text", &["json", "txt"])
                            .pick_file()
                            .await?;
                        let path = file.path().to_owned();
                        let size = tokio::fs::metadata(&path)
                            .await
                            .map(|meta| meta.len())
                            .unwrap_or(0);
                        if size > 8 * 1024 * 1024 {
                            return Some(Err("The file is too large.".to_owned()));
                        }
                        Some(
                            tokio::fs::read_to_string(&path)
                                .await
                                .map(|text| {
                                    backcord_core::application::read_favorite_gifs_file(&text)
                                })
                                .map_err(|error| error.to_string()),
                        )
                    },
                    |done| Message::Settings(Event::GifsImported(done)),
                );
            }
            Event::GifsImported(Some(done)) => {
                cx.client.app.state.notice = Some(match done {
                    Ok(gifs) if gifs.is_empty() => {
                        backcord_iced_kit::i18n::tr("No GIFs found in that file.").to_owned()
                    }
                    Ok(gifs) => {
                        cx.dispatch(Action::ImportFavoriteGifs(gifs));
                        backcord_iced_kit::i18n::tr("Favourite GIFs added.").to_owned()
                    }
                    Err(why) => {
                        backcord_iced_kit::i18n::t(format!("Couldn't read the file: {why}"))
                    }
                });
                cx.touch();
            }
            Event::PluginInfo(name) => {
                self.plugin_info =
                    (self.plugin_info.as_deref() != Some(name.as_str())).then_some(name);
            }
            Event::RedeemTyped(typed) => {
                self.redeem = typed;
                self.redeem_invalid = false;
            }
            Event::Redeem => match pages::typed_code(&self.redeem) {
                Some(code) => {
                    self.redeem.clear();
                    cx.dispatch(Action::OpenGiftCode(code));
                }
                None => self.redeem_invalid = true,
            },
            Event::CopyGiftLink(code) => return iced::clipboard::write(pages::gift_link(&code)),
            // Settings close as the editor opens (`profile::editor::follow`).
            Event::EditProfile => cx.dispatch(Action::EditProfile),
            Event::Restart => cx.request(Request::Restart),
            Event::OpenFolder(folder) => {
                crate::browser::open_folder(&folder.path(cx.client.root()));
            }
            Event::Pref(pref) => {
                // Local Edits' file dialog, for a server's icon or banner.
                if let pages::Pref::LocalEdit(pages::localedit::Setting::PickFile(field)) = &pref {
                    return pages::localedit::pick_file(*field);
                }
                self.pref(pref, cx);
                if self.extra == Some(pages::Extra::CustomActivity) {
                    self.show_activity(cx);
                    cx.touch();
                }
            }
            Event::PickSound(index) => {
                let root = cx.client.root().to_owned();
                return Task::perform(
                    async move {
                        let file = rfd::AsyncFileDialog::new()
                            .set_title(backcord_iced_kit::i18n::tr("Choose a sound"))
                            .add_filter("MP3, Ogg, WAV", &["mp3", "ogg", "wav"])
                            .pick_file()
                            .await?;
                        let path = file.path().to_owned();
                        Some(
                            tokio::task::spawn_blocking(move || pages::copy_sound(&root, &path))
                                .await
                                .unwrap_or_else(|error| Err(error.to_string())),
                        )
                    },
                    move |picked| Message::Settings(Event::SoundPicked(index, picked)),
                );
            }
            Event::PickStreamPreview => {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .set_title(backcord_iced_kit::i18n::tr("Choose a Picture"))
                            .add_filter(
                                "PNG, JPEG, GIF, WebP",
                                &["png", "jpg", "jpeg", "gif", "webp"],
                            )
                            .pick_file()
                            .await
                            .map(|file| file.path().to_owned())
                    },
                    |path| Message::Settings(Event::StreamPreviewPicked(path)),
                );
            }
            Event::PickAppIcon => {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .set_title(backcord_iced_kit::i18n::tr("Choose a Picture"))
                            .add_filter("PNG, JPEG, WebP", &["png", "jpg", "jpeg", "webp"])
                            .pick_file()
                            .await
                            .map(|file| file.path().to_owned())
                    },
                    |path| Message::Settings(Event::AppIconPicked(path)),
                );
            }
            Event::AppIconPicked(None) => {}
            Event::AppIconPicked(Some(path)) => match crate::custom_icon::read(&path) {
                Ok(_) => self.pref(
                    pages::Pref::CustomIcon(Some(path.to_string_lossy().into_owned())),
                    cx,
                ),
                Err(why) => {
                    cx.client.app.state.notice = Some(backcord_iced_kit::i18n::t(why));
                }
            },
            Event::StreamPreviewPicked(None) => {}
            Event::StreamPreviewPicked(Some(path)) => {
                self.pref(
                    pages::Pref::StreamPreview(Some(path.to_string_lossy().into_owned())),
                    cx,
                );
            }
            Event::PickSoundPad => {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .set_title(backcord_iced_kit::i18n::tr("Add Sounds"))
                            .add_filter("MP3, Ogg, WAV", &["mp3", "ogg", "wav"])
                            .pick_files()
                            .await
                            .map(|files| files.iter().map(|file| file.path().to_owned()).collect())
                            .unwrap_or_default()
                    },
                    |paths| Message::Settings(Event::SoundPadPicked(paths)),
                );
            }
            Event::SoundPadPicked(paths) => {
                if !paths.is_empty() {
                    self.pref(pages::Pref::SoundPadAdd(paths), cx);
                }
            }
            Event::SoundPadPlay(index) => {
                let prefs = &cx.layout.prefs;
                if let Some(path) = prefs
                    .soundpad_sounds
                    .as_ref()
                    .and_then(|sounds| sounds.get(index))
                    .filter(|_| prefs.soundpad.unwrap_or(false))
                {
                    backcord_core::sounds::soundpad(path.into(), 1.0, 0.5, None);
                }
            }
            Event::VideoDownloaded(done) => {
                cx.dispatch(backcord_core::application::Action::Notice(match done {
                    Ok(name) => format!("Saved {name} in Downloads"),
                    Err(why) => format!("Couldn't download the video: {why}"),
                }));
            }
            Event::CopyText(text, notice) => {
                cx.dispatch(backcord_core::application::Action::Notice(
                    notice.to_owned(),
                ));
                return iced::clipboard::write(text);
            }
            Event::PickVirtualCamera => {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .add_filter("Picture or GIF", &["png", "jpg", "jpeg", "gif", "webp"])
                            .pick_file()
                            .await
                            .map(|file| file.path().to_owned())
                    },
                    |path| path,
                )
                .and_then(|path| {
                    Task::done(Message::Settings(Event::VirtualCameraPicked(Some(path))))
                });
            }
            Event::VirtualCameraPicked(path) => {
                let file = path.map(|path| path.display().to_string());
                cx.layout.prefs.virtual_camera_file.clone_from(&file);
                cx.keep("virtual_camera_file", file);
                apply_av(&cx.layout.prefs);
            }
            Event::OpenRoom(room) => {
                cx.dispatch(backcord_core::application::Action::SelectRoom(room));
                return Task::done(Message::Settings(Event::Close));
            }
            Event::FakeTypingTick => {
                if cx.layout.prefs.fake_typing.unwrap_or(false) {
                    cx.dispatch(backcord_core::application::Action::FakeTyping);
                }
            }
            Event::ExportFriends => {
                let name = format!(
                    "discord-friends-{}.csv",
                    chrono::Local::now().format("%Y-%m-%d")
                );
                let folder = backcord_core::chat_export::downloads();
                return Task::perform(
                    async move {
                        let mut asked = rfd::AsyncFileDialog::new().set_file_name(name);
                        if let Some(folder) = folder {
                            asked = asked.set_directory(folder);
                        }
                        asked.save_file().await.map(|file| file.path().to_owned())
                    },
                    |path| Message::Settings(Event::FriendsSaved(path)),
                );
            }
            Event::FriendsSaved(None) | Event::FriendsPicked(None) => {}
            Event::FriendsSaved(Some(path)) => {
                // A cell a spreadsheet would read as a formula (a name
                // such as "=HYPERLINK(...)") starts with ' so it stays text.
                let quote = |text: &str| {
                    let text = text.replace('"', "\"\"");
                    if text.starts_with(['=', '+', '-', '@', '\t', '\r']) {
                        format!("\"'{text}\"")
                    } else {
                        format!("\"{text}\"")
                    }
                };
                let mut csv = String::from("id,name,nickname\n");
                for friend in &cx.state().friends {
                    use std::fmt::Write as _;
                    writeln!(
                        csv,
                        "{},{},{}",
                        friend.id,
                        quote(&friend.name),
                        quote(friend.nickname.as_deref().unwrap_or_default())
                    )
                    .ok();
                }
                self.mass_note = Some(match std::fs::write(&path, csv) {
                    Ok(()) => format!(
                        "Saved {} friends to {}",
                        cx.state().friends.len(),
                        path.display()
                    ),
                    Err(error) => format!("Couldn't save the file: {error}"),
                });
            }
            Event::PickPackage => {
                return Task::perform(
                    async {
                        let path = rfd::AsyncFileDialog::new()
                            .add_filter("Discord data package", &["zip"])
                            .pick_file()
                            .await
                            .map(|file| file.path().to_owned())?;
                        // A package has thousands of channels, each
                        // unpacked: read on a thread of its own, so the
                        // window doesn't stop while it goes.
                        let (sent, read) = iced::futures::channel::oneshot::channel();
                        std::thread::spawn(move || {
                            sent.send(
                                backcord_core::data_package::dm_channels(&path)
                                    .map_err(|error| error.to_string()),
                            )
                            .ok();
                        });
                        read.await.ok()
                    },
                    |read| Message::Settings(Event::PackageRead(read)),
                );
            }
            Event::PackageRead(None) => {}
            Event::PackageRead(Some(read)) => match read {
                Ok(channels) => {
                    cx.dispatch(backcord_core::application::Action::MassActions(
                        backcord_core::application::MassInput::Package(channels),
                    ));
                }
                Err(error) => {
                    self.mass_note = Some(format!("Couldn't read the package: {error}"));
                }
            },
            Event::ImportFriends => {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .add_filter("CSV or text", &["csv", "txt"])
                            .pick_file()
                            .await
                            .map(|file| file.path().to_owned())
                    },
                    |path| Message::Settings(Event::FriendsPicked(path)),
                );
            }
            Event::FriendsPicked(Some(path)) => {
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                let users = backcord_core::application::user_ids_in(&text);
                self.mass_note = Some(format!("{} user ids found in the file.", users.len()));
                if cx.layout.prefs.bulk_actions.unwrap_or(false) {
                    cx.dispatch(backcord_core::application::Action::MassActions(
                        backcord_core::application::MassInput::AddFriends(users),
                    ));
                }
            }
            Event::Mass(input) => {
                use backcord_core::application::MassInput;
                // Only Close and the list's refresh go while it's off.
                let on = cx.layout.prefs.bulk_actions.unwrap_or(false);
                if on || matches!(input, MassInput::Open | MassInput::Close) {
                    cx.dispatch(backcord_core::application::Action::MassActions(input));
                }
            }
            Event::WipeWord(word) => self.wipe_word = word,
            Event::WipeDms(input) => {
                use backcord_core::application::{Action, WipeInput};
                let start = input == WipeInput::Start;
                if start
                    && !(cx.layout.prefs.bulk_actions.unwrap_or(false)
                        && pages::wipe_confirmed(&self.wipe_word))
                {
                    return Task::none();
                }
                self.wipe_word.clear();
                cx.dispatch(Action::WipeDms(input));
            }
            Event::SoundPadStop => backcord_core::backcord_discord::soundpad::stop(),
            Event::SoundPicked(_, None) => {}
            Event::SoundPicked(index, Some(picked)) => self.sound_picked(index, picked, cx),
            Event::Account(event) => self.account_event(event, cx),
            Event::Security(event) => return self.security_event(event, cx),
            Event::Game(event) => self.game_event(event, cx),
            Event::Clips(event) => return self.clips_event(event, cx),
            Event::Overlay(event) => return self.overlay_event(event, cx),
            Event::Privacy(event) => self.privacy_event(event, cx),
            Event::Data(event) => self.data_event(event, cx),
            Event::Voice(event) => self.voice_event(event, cx),
            Event::Theme(event) => return self.theme_event(event, cx),
            Event::Backup(event) => return self.backup_event(event, cx),
            Event::Record(target, on) => self.record(target, on),
            Event::Heard(heard) => self.heard(heard, cx),
            Event::Keybind(event) => self.keybind_event(event, cx),
        }
        Task::none()
    }

    /// Escape closes an open dropdown, a dialog over the page (one Discord
    /// is answering stays), stops recording a key, then closes Settings.
    pub fn escape(&mut self, cx: &mut Cx<'_>) {
        if self.open.take().is_some() {
            return;
        }
        if self.extra.is_some() {
            // As its X closes it, so the core lets go of what it held.
            drop(self.update(Event::Extra(None), cx));
            return;
        }
        let security = &cx.state().security;
        if let Some(editor) = &security.editor {
            if !editor.busy {
                cx.dispatch(Action::Security(SecurityInput::Edit(None)));
            }
            return;
        }
        if security.devices.asking.is_some() {
            if !security.devices.busy {
                cx.dispatch(Action::Security(SecurityInput::AskLogOut(None)));
            }
            return;
        }
        let linked = &cx.state().linked;
        if linked.asking.is_some() {
            if !linked.busy {
                cx.dispatch(Action::Linked(LinkedInput::Ask(None)));
            }
            return;
        }
        let inventory = &cx.state().inventory;
        if inventory.asking.is_some() {
            if !inventory.busy {
                cx.dispatch(Action::Inventory(InventoryInput::Ask(None)));
            }
            return;
        }
        if self.section() == Section::Stalking && self.backy.stalking.asking {
            self.backy.stalking.asking = false;
            return;
        }
        if self.record.take().is_some() {
            return;
        }
        cx.request(Request::Close(Screen::Settings));
    }

    /// A preference others show changed: Voice's gate meter follows the
    /// input mode.
    pub fn changed(&mut self, pref: ctx::Pref, cx: &Cx<'_>) {
        if pref == ctx::Pref::Keybinds {
            self.meter_gate(cx);
        }
    }

    /// The theme the window shows while the editor is open: the theme as
    /// edited, kept nowhere.
    pub fn preview(&self) -> Option<&Theme> {
        self.preview.as_ref()
    }

    /// Reads what the desktop says of starting at sign-in, for Advanced.
    fn read_platform_choices(&mut self) {
        let desktop = crate::desktop::desktop();
        self.platform = Platform {
            autostart: desktop.autostart(),
        };
    }
}

impl Closes for Settings {
    const LEAVES: bool = true;

    /// What its pages ran stops with it: the theme being edited shows no
    /// more, the mic test ends, the camera being tried, the gate's meter
    /// and the key's recording go with its state, and linking Discord from
    /// its page stops.
    fn close(&mut self, cx: &mut Cx<'_>, why: Why) {
        // The mic test's call hears again, muted as it was.
        self.end_mic_test(cx);
        if let Some(section) = self.section {
            leave_new(cx, section);
        }
        if self.preview.is_some() {
            cx.request(Request::Changed(ctx::Pref::Theme));
        }
        if cx.state().discord_link.is_some() {
            cx.dispatch(Action::CancelDiscordLink);
        }
        if cx.state().discord_qr.is_some() {
            cx.dispatch(Action::StopDiscordQr);
        }
        // What was typed in an account's dialog goes with it.
        cx.dispatch(Action::Security(SecurityInput::Edit(None)));
        cx.dispatch(Action::Security(SecurityInput::AskLogOut(None)));
        cx.dispatch(Action::Linked(LinkedInput::Ask(None)));
        cx.dispatch(Action::Inventory(InventoryInput::Ask(None)));
        self.qr.take();
        // The pictures only its pages showed go with it.
        cx.touch();
        if why != Why::Window {
            cx.request(Request::Focus(Focus::Default));
        }
    }
}

/// Settings left `section`: what was new on it has been seen, kept in
/// `layout.json` so its tags don't come back.
fn leave_new(cx: &mut Cx<'_>, section: Section) {
    let Some(page) = section.page() else {
        return;
    };
    if new_tags::leave(&mut cx.layout.seen_new, page) {
        cx.keep("seen_new", &cx.layout.seen_new);
    }
}

/// Whether this account is linked to Discord, so its pages show.
fn discord_linked(state: &AppState) -> bool {
    state.discord_linked || state.servers.iter().any(|server| server.discord)
}

/// The card over the dimmed window, while Settings is open.
pub fn view<'a>(settings: &'a Settings, cx: Ctx<'a>) -> Element<'a, Message> {
    Page { s: settings, cx }.view()
}

/// Every page of Settings in the column's order, with its title and icon,
/// as the command palette lists them.
pub fn pages() -> impl Iterator<Item = (Section, &'static str, Icon)> {
    GROUPS
        .iter()
        .flat_map(|(_, sections)| sections.iter())
        .map(|&section| (section, section.title(), section.icon()))
}

/// Plugins' switches, as the command palette lists them. Plugins is laid
/// out with a search that finds none, so no card is drawn for it.
/// The plugin cards at home on `section`, as its page shows them.
#[cfg(test)]
pub fn homed_plugins<'a>(
    settings: &'a Settings,
    cx: Ctx<'a>,
    section: Section,
) -> Vec<Element<'a, Message>> {
    Page { s: settings, cx }.homed_plugins(section)
}

pub fn plugin_switches(cx: Ctx<'_>) -> Vec<pages::PluginSwitch> {
    let scratch = Settings {
        plugin_search: "\0".to_owned(),
        ..Settings::default()
    };
    pages::list_plugins(|| {
        let _ = Page { s: &scratch, cx }.extras_page();
    })
}

/// Settings' state and what they read, as their pages draw them.
#[derive(Clone, Copy)]
struct Page<'a> {
    s: &'a Settings,
    cx: Ctx<'a>,
}

impl<'a> Page<'a> {
    fn linked(self) -> bool {
        discord_linked(self.cx.state)
    }

    fn view(self) -> Element<'a, Message> {
        let settings = self.s;
        let theme = self.cx.look.theme;
        let section = settings.section();
        // The page's sections fold while it's built, open during a search.
        let folding = crate::form::Folding::begin(
            self.cx.look,
            section.key(),
            &self.cx.layout.prefs.folded_settings,
            !settings.query.trim().is_empty(),
        );
        let page = match section {
            Section::Account => self.account_page(),
            Section::PasswordSecurity => self.password_security_page(),
            Section::AccountStatus => self.account_status_page(),
            Section::Voice => self.voice_page(),
            Section::Messages => self.messages_page(),
            Section::Notifications => self.notifications_page(),
            Section::Discord => self.discord_page(),
            Section::Advanced => self.advanced_page(),
            Section::Security => self.security_page(),
            Section::Appearance => self.appearance_page(),
            Section::Performance => self.performance_page(),
            Section::Games => self.games_page(),
            Section::Privacy => self.privacy_page(),
            Section::ActivityPrivacy => self.activity_privacy_page(),
            Section::Clips => self.clips_page(),
            Section::Overlay => self.overlay_page(),
            Section::Keybinds => self.keybinds_page(),
            Section::Language => self.language_page(),
            Section::About => self.about_page(),
            Section::Extras => self.extras_page(),
            Section::Tools => self.tools_page(),
            Section::BackyScanner
            | Section::BackyPresenceLab
            | Section::BackySendTrail
            | Section::Stalking => self.backy_page(section),
            Section::Connections => self.connections_page(),
            Section::AuthorizedApps => self.authorized_apps_page(),
            Section::ServerBoost => self.server_boost_page(),
            Section::GiftInventory => self.gift_inventory_page(),
        };
        drop(folding);
        let line = bar(theme.line, Length::Fill, 1);
        let header = column![
            row![
                text(section.title())
                    .size(16)
                    .font(BOLD)
                    .color(theme.text)
                    .width(Length::Fill),
                self.cx
                    .look
                    .icon_button(
                        Icon::X,
                        backcord_iced_kit::i18n::tr("Close Settings"),
                        Message::Settings(Event::Close),
                    )
                    .size(32.0, 18)
                    .below()
            ]
            .padding(iced::Padding {
                left: 16.0,
                right: 8.0,
                ..iced::Padding::ZERO
            })
            .height(HEADER - 1.0)
            .align_y(Alignment::Center),
            line
        ];
        let body = scroll_view(
            container(container(page).max_width(form::COLUMN))
                .padding(iced::Padding {
                    top: form::PAGE_TOP,
                    right: form::PAGE_SIDE,
                    bottom: form::PAGE_BOTTOM,
                    left: form::PAGE_SIDE,
                })
                .center_x(Length::Fill),
        )
        .id(iced::widget::Id::new(PAGE))
        .style(scrollbar(theme))
        .height(Length::Fill);
        // Settings Theme's gradient behind the card, its grounds over it.
        let themed = crate::mq10::settings_ground(self.cx);
        let panel = crate::mq10::over_ground(theme.panel, themed.is_some());
        let radius = crate::sheet::RADIUS;
        let content = container(column![header, body])
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| {
                crate::style::rounded(panel, crate::style::corners([0.0, radius, radius, 0.0]))
            });
        let chat = crate::mq10::over_ground(theme.chat, themed.is_some());
        let card = row![
            container(self.nav())
                .width(NAV)
                .height(Length::Fill)
                .style(move |_| {
                    crate::style::rounded(chat, crate::style::corners([radius, 0.0, 0.0, radius]))
                }),
            content
        ];
        // A feature's settings, over the rest.
        // Always a stack, with nothing over the card when no dialog is open:
        // a card that became a stack's would lose its widgets' state, so the
        // page would jump back to its top when a dialog opens or closes.
        let extra: Element<'a, Message> = match settings
            .extra
            .filter(|_| section == Section::Extras || pages::plugin_homes::PAGES.contains(&section))
        {
            Some(extra) => self.extra_dialog(extra),
            None => iced::widget::Space::new().into(),
        };
        let card: Element<'a, Message> = match themed {
            Some(ground) => container(card)
                .style(move |_| container::Style {
                    background: Some(ground),
                    border: iced::Border::default().rounded(radius),
                    ..Default::default()
                })
                .into(),
            None => card.into(),
        };
        let card: Element<'a, Message> = iced::widget::stack![card, extra].into();
        // An account's dialog, or the question before signing out.
        let over = if ACCOUNT_PAGES.contains(&section) {
            self.account_dialog().or_else(|| self.log_out_dialog())
        } else if LINKED_PAGES.contains(&section) {
            self.unlink_dialog()
        } else if section == Section::ServerBoost {
            self.boost_dialog()
        } else if section == Section::Stalking {
            // Stalking's warning, the first time it's turned on.
            crate::backy::stalking_dialog(&settings.backy.stalking, self.cx)
        } else {
            None
        };
        let over: Element<'a, Message> = over.unwrap_or_else(|| iced::widget::Space::new().into());
        let card: Element<'a, Message> = iced::widget::stack![card, over].into();
        crate::sheet::backdrop(theme, card, MARGIN, Message::Settings(Event::Close))
    }

    /// The sections' column: the account with Edit Profile, the search,
    /// the sections under their groups (only those that match a search),
    /// and which build this is.
    fn nav(self) -> Element<'a, Message> {
        let settings = self.s;
        let theme = self.cx.look.theme;
        let account = self.cx.account;
        let linked = self.linked();
        let mut names = column![
            text(account.name.as_str())
                .size(16)
                .font(BOLD)
                .color(theme.text)
                .wrapping(text::Wrapping::None)
        ]
        .spacing(4);
        if linked {
            let (muted, ink) = (theme.muted, theme.text);
            names = names.push(
                button(
                    row![
                        text(backcord_iced_kit::i18n::tr("Edit Profile")).size(14),
                        self.cx.look.glyph(Icon::Pencil, 12, theme.muted)
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center)
                    .height(Length::Fill),
                )
                .padding(0)
                .height(20)
                .on_press(Message::Settings(Event::EditProfile))
                .style(controls::ink_style(muted, ink)),
            );
        }
        let head = row![
            self.cx
                .avatar(account.avatar.as_deref(), &account.name, 48.0, 24.0, 1.0),
            container(names).width(Length::Fill).clip(true)
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .padding(iced::Padding {
            left: 24.0,
            right: 16.0,
            ..iced::Padding::ZERO
        })
        .height(56);
        let search = container(
            controls::field(
                theme,
                SEARCH,
                backcord_iced_kit::i18n::tr("Search settings"),
                &settings.query,
                false,
                true,
            )
            .size(14)
            .padding([11, 12])
            .on_input(|query| Message::Settings(Event::Search(query))),
        )
        .padding([0, 16]);
        // As the page's own search reads it: spaces around it count for none.
        let query = settings.query.trim().to_lowercase();
        let mut entries = column![];
        let folded_groups = &self.cx.layout.prefs.folded_settings;
        for (index, (group, sections)) in GROUPS.iter().enumerate() {
            // A group folds under its name with a click; a search shows
            // every group's sections that match, with no names.
            let key = nav_key(group);
            let folded = query.is_empty() && folded_groups.contains(&key);
            if query.is_empty() {
                let chevron = if folded {
                    Icon::ChevronRight
                } else {
                    Icon::ChevronDown
                };
                let name = button(
                    row![
                        self.cx.look.glyph(chevron, 12, theme.muted),
                        text(backcord_iced_kit::i18n::tr(group))
                            .size(12)
                            .color(theme.muted)
                            .wrapping(text::Wrapping::None),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center)
                    .height(Length::Fill),
                )
                .padding([0, 4])
                .width(Length::Fill)
                .height(24)
                .on_press(Message::Settings(Event::Fold(key)))
                .style(controls::lit_style(None, theme.wash(0.06), 4.0));
                entries = entries.push(
                    container(name)
                        .padding(iced::Padding {
                            top: if index == 0 { 0.0 } else { 16.0 },
                            left: 4.0,
                            ..iced::Padding::ZERO
                        })
                        .height(if index == 0 { 24.0 } else { 40.0 })
                        .align_y(Alignment::Center),
                );
            }
            if folded {
                continue;
            }
            if index == 0 {
                entries = entries.push(self.account_rows(&query));
                continue;
            }
            for &section in *sections {
                // Discord's own sections, outside the preview.
                let discord_only = matches!(
                    section,
                    Section::Discord | Section::Games | Section::Privacy | Section::ActivityPrivacy
                );
                if discord_only && self.cx.state.preview {
                    continue;
                }
                if !section.found(&query) {
                    continue;
                }
                entries = entries.push(self.nav_row(section, settings.section() == section));
            }
        }
        let list = scroll_view(container(entries).padding(iced::Padding {
            left: 16.0,
            right: 16.0,
            bottom: 16.0,
            ..iced::Padding::ZERO
        }))
        .style(scrollbar(theme))
        .height(Length::Fill);
        let mut nav = column![head, search, list];
        if let Some(notice) = self.update_notice() {
            nav = nav.push(notice);
        }
        nav.push(self.build_stamp(settings.copied))
            .spacing(16)
            .padding(iced::Padding {
                top: 16.0,
                ..iced::Padding::ZERO
            })
            .into()
    }

    /// Account's row, and under it while unfolded its pages, indented past
    /// a guide line: Account Info alone for an account not linked to
    /// Discord, which has no others. A search shows the pages that match,
    /// unfolded, and Account itself when its name does.
    fn account_rows(self, query: &str) -> Element<'a, Message> {
        let look = self.cx.look;
        let shown = self.s.section();
        let discord = self.linked() || self.cx.state.preview;
        let account = backcord_iced_kit::i18n::tr("Account");
        let named = !query.is_empty() && account.to_lowercase().contains(query);
        let pages: Vec<Section> = ACCOUNT_PAGES
            .into_iter()
            .filter(|page| discord || *page == Section::Account)
            .filter(|page| query.is_empty() || named || page.title().to_lowercase().contains(query))
            .collect();
        if pages.is_empty() {
            return Space::new().into();
        }
        let open = !query.is_empty() || !self.s.account_folded;
        let mut rows = column![crate::sheet::nav_branch(
            look,
            Icon::User,
            account,
            open,
            ACCOUNT_PAGES.contains(&shown),
            NAV_ROW,
            Message::Settings(Event::FoldAccount),
        )]
        .spacing(2);
        if open {
            let leaves = pages
                .into_iter()
                .map(|page| {
                    crate::sheet::nav_leaf(
                        look,
                        page.title(),
                        shown == page,
                        NAV_LEAF,
                        Message::Settings(Event::Open(page)),
                    )
                })
                .collect();
            rows = rows.push(crate::sheet::nav_leaves(look.theme, leaves));
        }
        rows.into()
    }

    /// A section's row.
    fn nav_row(self, section: Section, selected: bool) -> Element<'a, Message> {
        let fresh = section.page().is_some_and(|page| {
            new_tags::page_new(
                self.cx.layout.first_version.as_deref(),
                &self.cx.layout.seen_new,
                page,
            )
        });
        crate::sheet::nav_row(
            self.cx.look,
            section.icon(),
            section.title(),
            crate::sheet::NavState {
                selected,
                danger: false,
                fresh,
            },
            NAV_ROW,
            Message::Settings(Event::Open(section)),
        )
    }

    /// Which build this is, under the sections: a click copies it as one
    /// line.
    fn build_stamp(self, copied: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let build = self.cx.build;
        if build.headline.is_empty() {
            return Space::new().into();
        }
        let tint = build_tint(theme, build.tone);
        let mut second = row![
            text(if copied {
                backcord_iced_kit::i18n::tr("Copied")
            } else {
                build.channel.as_str()
            })
            .size(12)
            .font(BOLD)
            .color(if copied { theme.text } else { tint })
        ];
        if !copied && !build.details.is_empty() {
            second = second.push(
                text(format!(" · {}", build.details))
                    .size(12)
                    .color(theme.muted)
                    .wrapping(text::Wrapping::None),
            );
        }
        let face = button(
            column![
                text(build.headline.as_str())
                    .size(12)
                    .color(theme.muted)
                    .wrapping(text::Wrapping::None),
                second
            ]
            .spacing(4),
        )
        .padding([4, 8])
        .width(Length::Fill)
        .on_press(Message::Settings(Event::CopyVersion))
        .style(|_, _| button::Style::default());
        let face = iced::widget::tooltip(
            face,
            controls::tip(theme, backcord_iced_kit::i18n::tr("Click to copy")),
            iced::widget::tooltip::Position::Top,
        );
        column![bar(theme.line, Length::Fill, 1), face]
            .spacing(8)
            .padding(iced::Padding {
                left: 16.0,
                right: 16.0,
                bottom: 8.0,
                ..iced::Padding::ZERO
            })
            .height(62)
            .into()
    }
}

/// How loud a build's channel is drawn: a release's in the live colour, a
/// prerelease's in the accent, a development build's red.
fn build_tint(theme: &crate::theme::Theme, tone: i32) -> Color {
    match tone {
        0 => theme.live,
        1 => theme.accent,
        _ => theme.danger_text,
    }
}

/// Which build this is, as the root crate's `build_info` words it.
#[derive(Clone, Debug, Default)]
pub struct Build {
    pub headline: String,
    /// Stable, Nightly, Pre-release or Development build.
    pub channel: String,
    /// The commit and day.
    pub details: String,
    /// 0 a release, 1 a prerelease, 2 a development build.
    pub tone: i32,
    /// Everything on one line, which a click copies.
    pub summary: String,
    /// Its version, such as `0.4.1` or `0.5.0-nightly.20261107.12`.
    pub version: String,
}

impl Settings {
    /// The feature whose settings' dialog is open, if any.
    pub fn extra_open(&self) -> Option<pages::Extra> {
        self.extra
    }
}

impl Settings {
    /// The plugin whose settings' dialog is open (`mq11.rs`'s clock).
    pub fn mq11_extra(&self) -> Option<pages::Extra> {
        self.extra
    }
}
